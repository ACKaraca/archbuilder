//! `assist <file.archb> --prompt "…" [options]`: a request to the assistant about a document. It
//! works on a copy; without `--apply` the proposal is printed and the file stays as it is. The
//! result is one JSON line: the answer, the assumptions, the cited objects, the proposal with its
//! findings, and the tokens used. Several `--prompt` are one conversation: each request knows the
//! ones before, and the line holds the `turns`; with `--apply` each is applied before the next, and
//! a request can take back what an earlier one applied (`undone`).
//!
//! The provider comes from `--provider`, `--url`, `--model`, `--key-env` and `--effort`, or from the
//! variables `ARCHBUILDER_ASSIST_PROVIDER`, `_URL`, `_MODEL`, `_KEY_ENV` and `_EFFORT`. The key is read from the
//! variable that `--key-env` names and appears nowhere else. `--show-request` prints what would be
//! sent and sends nothing. Without a provider the common edits and questions are read without a
//! model, and a description of a building is designed.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arc_base::{Cancel, Error, Limits, Result};
use arc_command::error::codes;
use arc_command::headless::{Exit, Product, report_error};
use arc_command::{Permission, Session, Surface};
use arc_doc::package::{Mode, Package};
use arc_doc::{Document, DocumentConfig, LoadOptions};
use archbuilder_assist::agent::design::from_brief;
use archbuilder_assist::agent::log::{Decision, Entry};
use archbuilder_assist::agent::offline::{asks_for_an_edit, edit_without_model, what_can_be_asked};
use archbuilder_assist::agent::sentence::{brief_from_text, names_a_building};
use archbuilder_assist::agent::{
    Agent, Applied, ApplyOptions, Budget, Conversation, Outcome, Proposal, Reach, Task, apply,
    run_tools,
};
use archbuilder_assist::provider::http::{Http, Timeouts};
use archbuilder_assist::provider::{Client, Kind, Provider, ProviderConfig};
use archbuilder_model::{spatial, types};
use serde_json::{Value, json};

/// The help line of the subcommand.
pub const USAGE: &str = "  assist <file.archb> (--prompt <text> [--prompt <next text>]… | --calls <[{\"name\":…,\"input\":{…}}] or @file.json>) [--provider chat|messages] [--url U] [--model M] [--key-env NAME] [--effort LEVEL] [--language en|tr] [--seed N] [--log <file.jsonl>] [--apply] [--show-request]   ask the assistant about a document or for changes; prints the answer and the proposal, and applies it only with --apply; without a provider common edits and questions work as well; --calls runs the tools of the assistant without a model";

#[derive(Default)]
struct Args {
    file: PathBuf,
    /// The requests of a conversation, in order.
    prompts: Vec<String>,
    provider: Option<String>,
    url: Option<String>,
    model: Option<String>,
    key_env: Option<String>,
    effort: Option<String>,
    language: Option<String>,
    seed: Option<u64>,
    log: Option<PathBuf>,
    apply: bool,
    show: bool,
    /// Tools to run without a model.
    calls: Vec<(String, Value)>,
}

fn usage(reason: &str) -> Error {
    Error::new(codes::CLI_USAGE).with_detail("reason", reason)
}

fn parse(args: &[OsString]) -> Result<Args> {
    let mut parsed = Args::default();
    let mut files = Vec::new();
    let mut words = args.iter();
    while let Some(word) = words.next() {
        let word = word.to_str().ok_or_else(|| usage("not_utf8"))?;
        match word {
            "--apply" => parsed.apply = true,
            "--show-request" => parsed.show = true,
            name if name.starts_with("--") => {
                let value = words
                    .next()
                    .and_then(|v| v.to_str())
                    .ok_or_else(|| usage(&format!("missing_value:{name}")))?
                    .to_owned();
                match name {
                    "--prompt" => parsed.prompts.push(value),
                    "--calls" => parsed.calls = calls(&value)?,
                    "--provider" => parsed.provider = Some(value),
                    "--url" => parsed.url = Some(value),
                    "--model" => parsed.model = Some(value),
                    "--key-env" => parsed.key_env = Some(value),
                    "--effort" => parsed.effort = Some(value),
                    "--language" => parsed.language = Some(value),
                    "--log" => parsed.log = Some(value.into()),
                    "--seed" => {
                        parsed.seed =
                            Some(value.parse().map_err(|_| usage("not_a_number:--seed"))?);
                    }
                    _ => return Err(usage(&format!("unknown_option:{name}"))),
                }
            }
            file => files.push(PathBuf::from(file)),
        }
    }
    let [file] = files.as_slice() else {
        return Err(usage("expected:<file.archb>"));
    };
    parsed.file.clone_from(file);
    let empty = parsed.prompts.iter().any(|p| p.trim().is_empty());
    if empty || parsed.prompts.is_empty() == parsed.calls.is_empty() {
        return Err(usage("missing_value:--prompt"));
    }
    Ok(parsed)
}

/// The tool calls of a JSON list, or of the file named after `@`.
fn calls(text: &str) -> Result<Vec<(String, Value)>> {
    let list = match text.strip_prefix('@') {
        Some(path) => {
            std::fs::read_to_string(path).map_err(|e| Error::new(codes::PATH_IO).with_source(e))?
        }
        None => text.to_owned(),
    };
    let list: Vec<Value> = serde_json::from_str(&list).map_err(|e| usage(&e.to_string()))?;
    list.into_iter()
        .map(|call| {
            let name = call["name"].as_str().ok_or_else(|| usage("calls:name"))?;
            let input = call.get("input").cloned().unwrap_or_else(|| json!({}));
            Ok((name.to_owned(), input))
        })
        .collect()
}

/// The provider of the options, else of the environment.
fn provider(args: &Args) -> Result<ProviderConfig> {
    let mut config = match &args.provider {
        Some(kind) => ProviderConfig::new(Kind::parse(kind)?),
        None => ProviderConfig::from_env()?.ok_or_else(|| usage("missing_value:--provider"))?,
    };
    if let Some(url) = &args.url {
        config.base_url.clone_from(url);
        // The usual key belongs to the usual address: another one gets a key only by name.
        config.key_env = None;
    }
    if let Some(model) = &args.model {
        config.model.clone_from(model);
    }
    if args.key_env.is_some() {
        config.key_env.clone_from(&args.key_env);
    }
    if args.effort.is_some() {
        config.effort.clone_from(&args.effort);
    }
    Ok(config)
}

/// Runs the subcommand with the arguments after its name.
pub fn run<W: Write, E: Write>(
    args: &[OsString],
    product: &Product,
    mut stdout: W,
    mut stderr: E,
) -> Exit {
    match parse(args).and_then(|a| assist(&a, product)) {
        Ok(line) => {
            let _ = writeln!(stdout, "{line}");
            Exit::Success
        }
        Err(error) => report_error(error, &mut stderr),
    }
}

fn open(package: &Package, product: &Product) -> Result<Document> {
    let document = package.open_document(
        Arc::clone(&product.types),
        Arc::clone(&product.evaluators),
        &LoadOptions {
            limits: Limits::DEFAULT,
            ..LoadOptions::default()
        },
        DocumentConfig::default(),
    )?;
    archbuilder_commands::install(&document);
    Ok(document)
}

fn assist(args: &Args, product: &Product) -> Result<Value> {
    let mode = if args.apply {
        Mode::Edit(&product.owner)
    } else {
        Mode::ReadOnly
    };
    let mut package = Package::open(&args.file, mode, &Limits::DEFAULT)?;
    let document = open(&package, product)?;
    let snapshot = document.snapshot();
    let first = Task {
        text: args.prompts.first().map_or("", String::as_str),
        snapshot: &snapshot,
        selection: &[],
        reach: Reach::default(),
        language: args.language.as_deref().unwrap_or("en"),
        seed: args.seed.unwrap_or_else(crate::os_seed),
        earlier: None,
    };
    if !args.calls.is_empty() {
        let (answers, outcome) = run_tools(&product.registry, &first, &args.calls, &Cancel::new())?;
        let answers: Vec<Value> = answers
            .into_iter()
            .map(|a| a.map_or_else(|e| json!({ "refused": e }), |v| json!({ "ok": v })))
            .collect();
        let report = json!({ "answers": answers, "outcome": outcome });
        return Ok(settle(args, product, &mut package, &document, &outcome, report)?.0);
    }
    let asks_model =
        args.provider.is_some() || args.url.is_some() || args.model.is_some() || args.show;
    let client = if asks_model || ProviderConfig::from_env()?.is_some() {
        Some(Client::new(
            provider(args)?,
            Http::new(Timeouts::default()),
        )?)
    } else {
        None
    };
    let mut conversation = Conversation::default();
    let mut turns = Vec::new();
    let mut open: Option<Proposal> = None;
    for (turn, text) in (0..).zip(&args.prompts) {
        conversation.look_at(&document);
        let snapshot = document.snapshot();
        let task = Task {
            text,
            snapshot: &snapshot,
            seed: first.seed.wrapping_add(turn),
            earlier: open.as_ref(),
            reach: Reach::default(),
            ..first
        };
        let mut outcome = match &client {
            Some(client) => {
                let agent = Agent {
                    provider: client,
                    registry: &product.registry,
                    budget: Budget::default(),
                };
                if args.show {
                    let (url, body) = client.show(&agent.request(&conversation, &task));
                    return Ok(json!({ "url": url, "body": body }));
                }
                let done = agent.run(&mut conversation, &task, &Cancel::new(), &mut |_| {});
                let now = product.clock.now_unix_millis();
                let entry = match &done {
                    Ok(outcome) => Entry::of(now, client.name(), outcome, None),
                    Err(error) => Entry::failed(now, client.name(), &conversation.last, error),
                };
                log(args.log.as_deref(), &entry)?;
                done?
            }
            None => without_model(product, &mut conversation, &task)?,
        };
        let undone = conversation.take_back(&document, &mut outcome)?;
        conversation.designed(&outcome);
        // A new building that could not be designed leaves the old one.
        if undone > 0 && outcome.proposal.is_none() && conversation.give_back(&document)? == 0 {
            package.save_document(&document, &[], None, &mut |_| Ok(()))?;
        }
        let report = json!({ "outcome": outcome });
        let (report, applied) = settle(args, product, &mut package, &document, &outcome, report)?;
        if let (Some(applied), Some(proposal)) = (applied, &outcome.proposal) {
            let note = "The person applied the last proposal.";
            conversation.applied(proposal, applied.undo.as_ref(), note);
        }
        // As in the application: an answer without changes leaves the open proposal as it is.
        open = outcome.proposal.or(open).filter(|_| !args.apply);
        turns.push(report);
    }
    Ok(if turns.len() == 1 {
        turns.remove(0)
    } else {
        json!({ "turns": turns })
    })
}

/// The answer to a request nobody but the program itself reads.
fn without_model(
    product: &Product,
    conversation: &mut Conversation,
    task: &Task<'_>,
) -> Result<Outcome> {
    let cancel = Cancel::new();
    // As in the application: without a building there is nothing to change.
    let first = names_a_building(task.text)
        && spatial::objects(task.snapshot, types::WALL).is_empty()
        && conversation.design_again(task.text).is_none();
    let done = if first {
        None
    } else {
        edit_without_model(&product.registry, conversation, task, &cancel, &mut |_| {})?
    };
    // "make two flats of this house" is no design of another building.
    let changes =
        asks_for_an_edit(task.text) && !spatial::objects(task.snapshot, types::ROOM).is_empty();
    match done {
        Some(outcome) => Ok(outcome),
        None if names_a_building(task.text) && !changes => from_brief(
            &product.registry,
            task.snapshot,
            &brief_from_text(task.text, task.language),
            task.language,
            task.seed,
            &cancel,
            None,
        ),
        None => Ok(what_can_be_asked(task.text, task.language)),
    }
}

/// Applies the proposal when that was asked for, and gives the report and what was applied.
fn settle(
    args: &Args,
    product: &Product,
    package: &mut Package,
    document: &Document,
    outcome: &Outcome,
    mut report: Value,
) -> Result<(Value, Option<Applied>)> {
    let mut done = None;
    if let (true, Some(proposal)) = (args.apply, &outcome.proposal) {
        let mut session = Session::new(Surface::Automation, [Permission::Read, Permission::Edit]);
        session.clock = Arc::clone(&product.clock);
        let options = ApplyOptions {
            group: "assist",
            only: None,
            review_set: Some("Assistant changes"),
            cancel: Cancel::new(),
        };
        let applied = apply(&product.registry, document, &session, proposal, &options)?;
        package.save_document(document, &[], None, &mut |_| Ok(()))?;
        let entry = Entry::Decision {
            time: product.clock.now_unix_millis(),
            proposal: proposal.id.clone(),
            decision: Decision::Applied,
            items: applied.items,
        };
        log(args.log.as_deref(), &entry)?;
        report["applied"] = json!(applied);
        done = Some(applied);
    }
    Ok((report, done))
}

fn log(path: Option<&Path>, entry: &Entry) -> Result<()> {
    match path {
        Some(path) => entry
            .append(path)
            .map_err(|e| Error::new(codes::PATH_IO).with_source(e)),
        None => Ok(()),
    }
}
