//! `schedule <file.archb> [<name or id>] [--out <file.csv>]`: without a schedule name, the saved
//! schedules of the file, one JSON line each (name, category, columns); with one, that schedule
//! as CSV on standard output or in the `--out` file. The file is opened read only.

use std::ffi::OsString;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use arc_base::{Error, Limits, Result};
use arc_command::error::codes;
use arc_command::headless::{Exit, Product, report_error};
use arc_doc::package::{Mode, Package};
use arc_doc::{DocumentConfig, LoadOptions};
use archbuilder_commands::export_file;
use archbuilder_model::names;
use archbuilder_model::schedule::{self, Schedule};
use serde_json::json;

fn usage(reason: &str) -> Error {
    Error::new(codes::CLI_USAGE).with_detail("reason", reason)
}

/// What the subcommand prints: the CSV text, or the listing.
fn produce<'a>(args: &'a [OsString], product: &Product) -> Result<(String, Option<&'a Path>)> {
    let (mut positional, mut out) = (Vec::new(), None);
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.to_str() {
            Some("--out") => {
                out = Some(Path::new(
                    iter.next().ok_or_else(|| usage("missing_value:--out"))?,
                ));
            }
            Some(t) if t.starts_with("--") => return Err(usage(&format!("unknown_option:{t}"))),
            _ => positional.push(arg),
        }
    }
    let (file, name) = match positional[..] {
        [file] => (file, None),
        [file, name] => (file, name.to_str()),
        _ => {
            return Err(usage(
                "expected:<file.archb> [<schedule>] [--out <file.csv>]",
            ));
        }
    };
    let limits = Limits::DEFAULT;
    let package = Package::open(Path::new(file), Mode::ReadOnly, &limits)?;
    let document = package.open_document(
        Arc::clone(&product.types),
        Arc::clone(&product.evaluators),
        &LoadOptions {
            limits,
            ..LoadOptions::default()
        },
        DocumentConfig::default(),
    )?;
    let snapshot = document.snapshot();
    let all = schedule::all(&snapshot);
    let Some(name) = name else {
        let lines: Vec<String> = all
            .iter()
            .map(|s: &Schedule| {
                json!({
                    "id": s.id.to_string(),
                    "name": s.name,
                    "category": s.category.name(),
                    "columns": s.fields.iter().map(|f| f.key.as_str()).collect::<Vec<_>>(),
                })
                .to_string()
            })
            .collect();
        return Ok((lines.join("\n") + "\n", None));
    };
    let found = all
        .iter()
        .find(|s| s.id.to_string() == name || names::same(&s.name, name))
        .ok_or_else(|| usage(&format!("unknown_schedule:{name}")))?;
    let units = archbuilder_model::spatial::unit_settings(&snapshot);
    Ok((
        schedule::csv(&schedule::table(&snapshot, found)?, &units),
        out,
    ))
}

/// Runs the subcommand with the arguments after its name.
pub fn run<W: Write, E: Write>(
    args: &[OsString],
    product: &Product,
    mut stdout: W,
    mut stderr: E,
) -> Exit {
    match produce(args, product) {
        Ok((text, Some(out))) => match export_file::write_path(out, text.as_bytes()) {
            Ok(()) => Exit::Success,
            Err(error) => report_error(error, &mut stderr),
        },
        Ok((text, None)) => {
            let _ = stdout.write_all(text.as_bytes());
            Exit::Success
        }
        Err(error) => report_error(error, &mut stderr),
    }
}
