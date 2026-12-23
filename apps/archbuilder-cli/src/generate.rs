//! `generate <file.archb> [options]`: designs a building from a brief and writes it as a
//! document. The planner is `archbuilder-assist`; the document is changed only by ordinary
//! commands, in one undo step. The result is one JSON line: the completed brief, the figures, the
//! findings, the steps and the files written.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use arc_base::{Error, Limits, Result};
use arc_command::error::codes;
use arc_command::headless::{Exit, Product, report_error};
use arc_command::{Invocation, Invoker, Permission, Roots, Session, Surface};
use arc_doc::package::{self, Contents, Metadata, Mode, Package};
use arc_doc::{Document, DocumentConfig, LoadOptions};
use archbuilder_assist::agent::sentence;
use archbuilder_assist::complete::Part;
use archbuilder_assist::plan::Severity;
use archbuilder_assist::run::{RunOptions, run as run_steps};
use archbuilder_assist::{Brief, BuildingType, Plan, Rules, Shape, Target};
use serde_json::{Value, json};

/// The largest brief or rule file that is read.
const MAX_FILE: u64 = 1 << 20;

/// The help line of the subcommand.
pub const USAGE: &str = "  generate <file.archb> [--type house|apartment|estate|office|school|clinic|public|hotel|dormitory] [--shape automatic|bar|l|u|courtyard|t] [--storeys N] [--area M2] [--units N] [--shops N] [--buildings N] [--bedrooms N] [--rooms N] [--occupants N] [--rules default|tr|<file.toml>] [--brief <file.json>] [--text <sentence>] [--language en|tr] [--seed N] [--options N] [--pdf <out.pdf>] [--ifc <out.ifc>] [--parts site,structure,services,drawings|none] [--dry-run] [--force] [--read-root <dir>]... [--write-root <dir>]...   design a building and write it as a document; every option may be left out";

#[derive(Default)]
struct Args {
    file: PathBuf,
    brief: Brief,
    /// The words of `--text` that say nothing the design could follow.
    not_understood: Vec<String>,
    rules: Option<PathBuf>,
    options: u32,
    pdf: Option<PathBuf>,
    ifc: Option<PathBuf>,
    dry_run: bool,
    force: bool,
    read_roots: Vec<PathBuf>,
    write_roots: Vec<PathBuf>,
}

fn usage(reason: &str) -> Error {
    Error::new(codes::CLI_USAGE).with_detail("reason", reason)
}

fn number<T: std::str::FromStr>(name: &str, text: &str) -> Result<T> {
    text.parse()
        .map_err(|_| usage(&format!("not_a_number:{name}")))
}

fn read(path: &Path) -> Result<String> {
    let io = |e: std::io::Error| Error::new(codes::PATH_IO).with_source(e);
    if std::fs::metadata(path).map_err(io)?.len() > MAX_FILE {
        return Err(usage("file_too_large"));
    }
    std::fs::read_to_string(path).map_err(io)
}

fn parse(args: &[OsString]) -> Result<Args> {
    let mut parsed = Args {
        options: 1,
        ..Args::default()
    };
    // The brief file first: the options win over it.
    let mut words = Vec::new();
    for arg in args {
        let text = arg.to_str().ok_or_else(|| usage("not_utf8"))?;
        match text.split_once('=') {
            Some((name, value)) if name.starts_with("--") => words.extend([name, value]),
            _ => words.push(text),
        }
    }
    if let Some(at) = words.iter().position(|w| *w == "--brief") {
        let path = words
            .get(at + 1)
            .ok_or_else(|| usage("missing_value:--brief"))?;
        parsed.brief =
            serde_json::from_str(&read(Path::new(path))?).map_err(|e| usage(&e.to_string()))?;
    }
    if let Some(at) = words.iter().position(|w| *w == "--text") {
        let text = words
            .get(at + 1)
            .ok_or_else(|| usage("missing_value:--text"))?;
        let reading = sentence::read(text, "en");
        if reading.understood.is_empty() && !reading.ignored.is_empty() {
            return Err(usage(&format!(
                "not_understood:{}",
                reading.ignored.join(", ")
            )));
        }
        parsed.brief = reading.brief;
        parsed.not_understood = reading.ignored;
    }
    let mut files = Vec::new();
    let mut iter = words.into_iter();
    while let Some(word) = iter.next() {
        match word {
            "--dry-run" => parsed.dry_run = true,
            "--force" => parsed.force = true,
            name if name.starts_with("--") => {
                let value = iter
                    .next()
                    .ok_or_else(|| usage(&format!("missing_value:{name}")))?;
                option(&mut parsed, name, value)?;
            }
            file => files.push(PathBuf::from(file)),
        }
    }
    let [file] = files.as_slice() else {
        return Err(usage("expected:<file.archb>"));
    };
    parsed.file.clone_from(file);
    Ok(parsed)
}

/// The parts named in a list, or none of them for `none`.
pub fn parts(text: &str) -> Result<Vec<Part>> {
    let word = |w: &str| {
        Part::ALL
            .into_iter()
            .find(|p| p.key() == w)
            .ok_or_else(|| usage(&format!("unknown_part:{w}")))
    };
    match text {
        "none" => Ok(Vec::new()),
        _ => text.split(',').map(|w| word(w.trim())).collect(),
    }
}

fn option(parsed: &mut Args, name: &str, value: &str) -> Result<()> {
    let brief = &mut parsed.brief;
    match name {
        "--brief" | "--text" => {}
        "--type" => {
            brief.building_type = BuildingType::parse(value)
                .ok_or_else(|| usage(&format!("unknown_type:{value}")))?;
        }
        "--shape" => {
            brief.shape =
                Shape::parse(value).ok_or_else(|| usage(&format!("unknown_shape:{value}")))?;
        }
        "--name" => brief.name = Some(value.to_owned()),
        "--storeys" => brief.storeys = Some(number(name, value)?),
        "--area" => brief.gross_area = Some(number(name, value)?),
        "--units" => brief.units = Some(number(name, value)?),
        "--shops" => brief.shop_count = Some(number(name, value)?),
        "--buildings" => brief.buildings = Some(number(name, value)?),
        "--bedrooms" => brief.bedrooms = Some(number(name, value)?),
        "--rooms" => brief.main_rooms = Some(number(name, value)?),
        "--occupants" => brief.occupants = Some(number(name, value)?),
        "--language" => brief.language = Some(value.to_owned()),
        "--seed" => brief.seed = Some(number(name, value)?),
        "--options" => parsed.options = number(name, value)?,
        "--pdf" => parsed.pdf = Some(value.into()),
        "--read-root" => parsed.read_roots.push(value.into()),
        "--write-root" => parsed.write_roots.push(value.into()),
        "--ifc" => parsed.ifc = Some(value.into()),
        "--parts" => brief.parts = Some(parts(value)?),
        "--rules" if Rules::NAMES.contains(&value) => brief.rules = Some(value.to_owned()),
        "--rules" => parsed.rules = Some(value.into()),
        _ => return Err(usage(&format!("unknown_option:{name}"))),
    }
    Ok(())
}

/// Runs the subcommand with the arguments after its name.
pub fn run<W: Write, E: Write>(
    args: &[OsString],
    product: &Product,
    mut stdout: W,
    mut stderr: E,
) -> Exit {
    match parse(args).and_then(|a| generate(&a, product)) {
        Ok(line) => {
            let _ = writeln!(stdout, "{line}");
            Exit::Success
        }
        Err(error) => report_error(error, &mut stderr),
    }
}

fn generate(args: &Args, product: &Product) -> Result<Value> {
    let rules = match &args.rules {
        Some(path) => Rules::parse(&read(path)?)?,
        None => Rules::named(args.brief.rules.as_deref().unwrap_or("default"))?,
    };
    // The best of the options that were asked for.
    let clock = Instant::now();
    let mut options = if args.options > 1 {
        archbuilder_assist::options(&args.brief, &rules, args.options)?
    } else {
        vec![archbuilder_assist::plan_with(&args.brief, &rules)?]
    };
    let figures: Vec<Value> = options
        .iter()
        .map(|p| {
            let score = archbuilder_assist::check::score(p).total;
            json!({ "seed": p.seed, "score": score, "metrics": p.metrics })
        })
        .collect();
    let plan = options.swap_remove(0);
    let planned = clock.elapsed().as_secs_f64();
    let mut report = json!({
        "brief": plan.brief,
        "rules": plan.rules,
        "seed": plan.seed,
        "metrics": plan.metrics,
        "findings": plan.findings,
        "not_understood": args.not_understood,
        "unverified_rules": rules.unverified(),
        "options": figures,
    });
    if args.dry_run {
        if let Some(map) = report.as_object_mut() {
            map.insert("buildings".into(), json!(plan.buildings));
        }
        return Ok(report);
    }
    if !args.force && plan.findings.iter().any(|f| f.severity == Severity::Error) {
        return Err(Error::new(archbuilder_assist::error::codes::PLAN_REFUSED));
    }
    let built = build(args, product, &plan, &rules)?;
    if let (Some(report), Value::Object(built)) = (report.as_object_mut(), built) {
        report.extend(built);
        if let Some(Value::Object(seconds)) = report.get_mut("seconds") {
            seconds.insert("plan".into(), json!(planned));
        }
    }
    Ok(report)
}

/// Builds the plan in the file, and the exports that were asked for.
fn build(args: &Args, product: &Product, plan: &Plan, rules: &Rules) -> Result<Value> {
    if args.file.exists() && !args.force {
        return Err(Error::new(codes::PATH_IO).with_detail("reason", "exists"));
    }
    let io = |e: std::io::Error| Error::new(codes::PATH_IO).with_source(e);
    // The document is made beside its place and moved there when it is whole, so an older file
    // stays as it is until then.
    let folder = work_folder(&args.file)?;
    let file = folder.join(args.file.file_name().ok_or_else(|| usage("path"))?);
    let result = write_empty(&file, product)
        .and_then(|()| build_in(args, &file, product, plan, rules))
        .and_then(|built| {
            std::fs::rename(&file, &args.file).map_err(io)?;
            Ok(built)
        });
    let _ = std::fs::remove_dir_all(&folder);
    result
}

/// A new folder of this run beside `file`.
fn work_folder(file: &Path) -> Result<PathBuf> {
    let path = folder(file)?.join(format!(".generate-{}", std::process::id()));
    std::fs::create_dir(&path).map_err(|e| Error::new(codes::PATH_IO).with_source(e))?;
    Ok(path)
}

fn build_in(
    args: &Args,
    file: &Path,
    product: &Product,
    plan: &Plan,
    rules: &Rules,
) -> Result<Value> {
    let limits = Limits::DEFAULT;
    let mut package = Package::open(file, Mode::Edit(&product.owner), &limits)?;
    let document = package.open_document(
        Arc::clone(&product.types),
        Arc::clone(&product.evaluators),
        &LoadOptions {
            limits,
            ..LoadOptions::default()
        },
        DocumentConfig::default(),
    )?;
    archbuilder_commands::install(&document);
    let session = session(args, product, plan)?;
    let target = Target::of(&document.snapshot());
    let steps = archbuilder_assist::emit::steps(plan, &target);
    let options = RunOptions {
        bound: target.bound(),
        finish: Some(plan.brief.finish(rules)),
        // The design follows the plan's seed; the identifiers are this run's own unless a seed
        // was named, so two projects never share them.
        ..RunOptions::new(args.brief.seed.unwrap_or_else(crate::os_seed), "generate")
    };
    // The time each command takes in all, for the report.
    let clock = Instant::now();
    let spent = RefCell::new((clock, BTreeMap::<&str, f64>::new()));
    let watch = |done: usize, _: usize| {
        let (last, spent) = &mut *spent.borrow_mut();
        let command = steps.get(done.saturating_sub(1)).map_or("", |s| &s.command);
        *spent.entry(command).or_default() += last.elapsed().as_secs_f64();
        *last = Instant::now();
    };
    let options = RunOptions {
        progress: Some(&watch),
        ..options
    };
    let done = run_steps(&product.registry, &document, &session, &steps, &options)?;
    let mut seconds = json!({
        "build": clock.elapsed().as_secs_f64(),
        "commands": spent.borrow().1,
    });
    let mut files = json!({ "file": args.file.display().to_string() });
    for (key, path, command) in [
        ("pdf", &args.pdf, "archbuilder.file.publish_pdf"),
        ("ifc", &args.ifc, "archbuilder.file.export_ifc"),
    ] {
        let Some(path) = path else { continue };
        let clock = Instant::now();
        let result = export(product, &document, &session, command, path)?;
        if let Some(map) = files.as_object_mut() {
            map.insert(key.to_owned(), result);
        }
        if let Some(map) = seconds.as_object_mut() {
            map.insert(key.to_owned(), json!(clock.elapsed().as_secs_f64()));
        }
    }
    package.save_document(&document, &[], None, &mut |_| Ok(()))?;
    if let Some(map) = files.as_object_mut() {
        map.insert("seconds".into(), seconds);
        map.insert("steps".into(), json!(done.steps));
        map.insert("skipped".into(), json!(done.skipped));
        map.insert("parts".into(), json!(done.parts));
    }
    Ok(files)
}

fn write_empty(path: &Path, product: &Product) -> Result<()> {
    let metadata = Metadata {
        created_by: Some(format!("{} {}", product.name, product.version)),
        ..Metadata::default()
    };
    let contents = Contents {
        metadata: &metadata,
        types: &[],
        objects: &[],
        previews: &[],
        snapshot: None,
    };
    package::write(path, &contents, &mut |_| Ok(()))
}

/// The folder of `path`, for the session's write roots.
fn folder(path: &Path) -> Result<PathBuf> {
    let io = |e: std::io::Error| Error::new(codes::PATH_IO).with_source(e);
    let full = std::path::absolute(path).map_err(io)?;
    full.parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| usage("path"))
}

fn session(args: &Args, product: &Product, plan: &Plan) -> Result<Session> {
    let mut session = Session::new(
        Surface::Automation,
        [Permission::Read, Permission::Edit, Permission::FileWrite],
    );
    session.clock = Arc::clone(&product.clock);
    // The folders of the exports, unless the folders that may be written are given.
    let folders = [&args.pdf, &args.ifc]
        .into_iter()
        .flatten()
        .map(|p| folder(p))
        .collect::<Result<Vec<_>>>()?;
    let writable = if args.write_roots.is_empty() {
        folders
    } else {
        args.write_roots.clone()
    };
    session.roots = Roots::new(args.read_roots.clone(), writable)?;
    let language = plan.brief.text("en-US", "tr-TR");
    session.set_setting(
        archbuilder_commands::structure::LANGUAGE_SETTING,
        json!(language),
    )?;
    Ok(session)
}

fn export(
    product: &Product,
    document: &Document,
    session: &Session,
    command: &str,
    path: &Path,
) -> Result<Value> {
    let io = |e: std::io::Error| Error::new(codes::PATH_IO).with_source(e);
    let full = std::path::absolute(path).map_err(io)?;
    let invocation = Invocation::new(command, json!({ "path": full.display().to_string() }));
    let outcome = Invoker::new(&product.registry).invoke(document, session, invocation)?;
    let mut value = outcome.value;
    if let Some(map) = value.as_object_mut() {
        // The full loss report belongs to `export-ifc`.
        map.remove("report");
    }
    Ok(value)
}
