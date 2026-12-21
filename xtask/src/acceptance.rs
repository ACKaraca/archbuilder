//! The headless acceptance scenarios, run with `cargo xtask acceptance`.
//!
//! Each scenario is a step of the M1 exit criteria that a machine can judge: fixture B is built
//! from nothing, the saved document opens unchanged in a later process, and a process killed while
//! it saves leaves a document that still opens at one of the two states. The steps that need a
//! window or a person are not here (the `mvp` scenario, in `mvp.rs`, runs the authoring path of a
//! small house to a published PDF); `docs/engineering/acceptance-runbook.md` names them.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use crate::fixture::{self, Cli, FIXTURE_B};
use crate::workspace::Failure;

/// How long each crash attempt waits before it kills the saving process, in milliseconds.
const KILLS_MS: [u64; 5] = [0, 5, 20, 60, 150];

/// Why a scenario did not pass, with the values it measured.
struct Verdict {
    /// The observations that made it pass.
    notes: Vec<String>,
    /// The differences that made it fail.
    problems: Vec<String>,
}

impl Verdict {
    fn new() -> Self {
        Self {
            notes: Vec::new(),
            problems: Vec::new(),
        }
    }

    fn note(&mut self, note: impl Into<String>) {
        self.notes.push(note.into());
    }

    fn problem(&mut self, problem: impl Into<String>) {
        self.problems.push(problem.into());
    }
}

/// The task `cargo xtask acceptance`: every scenario, or the ones named.
///
/// # Errors
///
/// One message per scenario that did not pass.
pub fn task(args: &[String]) -> Result<(), Failure> {
    let (out, _, named) = fixture::options(args)?;
    let cli = Cli::locate(&out)?;
    let all = ["build", "reopen", "crash", "ifc", "mvp"];
    let chosen: Vec<&str> = if named.is_empty() {
        all.to_vec()
    } else {
        let mut chosen = Vec::new();
        for name in &named {
            if !all.contains(&name.as_str()) {
                return Err(format!(
                    "unknown scenario `{name}`: use one of {}",
                    all.join(", ")
                ));
            }
            chosen.push(all.iter().find(|s| **s == name).copied().unwrap_or(name));
        }
        chosen
    };
    let mut failed = Vec::new();
    for name in chosen {
        let verdict = match name {
            "build" => build(&cli, &out),
            "reopen" => reopen(&cli, &out),
            "ifc" => ifc(&cli, &out),
            "mvp" => mvp(&cli, &out),
            _ => crash(&cli, &out),
        };
        for note in &verdict.notes {
            println!("    {note}");
        }
        if verdict.problems.is_empty() {
            println!("PASS {name}");
        } else {
            for problem in &verdict.problems {
                println!("    {problem}");
            }
            println!("FAIL {name}");
            failed.push(name);
        }
    }
    if failed.is_empty() {
        println!("acceptance: every scenario passed");
        Ok(())
    } else {
        Err(format!(
            "{} scenario(s) did not pass: {}",
            failed.len(),
            failed.join(", ")
        ))
    }
}

/// Fixture B exported to IFC and imported into a new document: the walls, doors, windows and
/// floors come back under their identifiers, and the rooms of the ground floor with their areas.
fn ifc(cli: &Cli, out: &Path) -> Verdict {
    let mut verdict = Verdict::new();
    let back = out.join(format!("{FIXTURE_B}-back.archb"));
    let _ = fs::remove_file(&back);
    let dumps = fixture_document(cli, out).and_then(|file| {
        cli.export_ifc(&file)?;
        cli.import_ifc(&file, &back)?;
        Ok((cli.inspect(&file)?, cli.inspect(&back)?))
    });
    let (before, after) = match dumps {
        Ok(pair) => pair,
        Err(failure) => {
            verdict.problem(failure);
            return verdict;
        }
    };
    let rows = |dump: &Value, key: &str| dump.get(key).and_then(Value::as_array).cloned();
    let ids = |dump: &Value, key: &str| -> BTreeSet<String> {
        rows(dump, key)
            .unwrap_or_default()
            .iter()
            .filter_map(|r| r.get("id").and_then(Value::as_str).map(str::to_owned))
            .collect()
    };
    let curtain = ids(&before, "curtain_walls");
    for key in ["walls", "doors", "windows", "floors"] {
        let mine: BTreeSet<_> = ids(&before, key).difference(&curtain).cloned().collect();
        let theirs = ids(&after, key);
        if mine.is_empty() || mine != theirs {
            verdict.problem(format!("{key}: {} became {}", mine.len(), theirs.len()));
        } else {
            verdict.note(format!("{key}: {}", mine.len()));
        }
    }
    // The rooms upstairs are bounded by the curtain wall, which comes back as a foreign element.
    let areas = |dump: &Value| -> Vec<f64> {
        rows(dump, "rooms")
            .unwrap_or_default()
            .iter()
            .filter(|r| r.get("storey").and_then(Value::as_str) == Some("Ground Floor"))
            .filter_map(|r| r.get("area").and_then(Value::as_f64))
            .collect()
    };
    let (mine, theirs) = (areas(&before), areas(&after));
    if mine.is_empty()
        || mine.len() != theirs.len()
        || mine.iter().zip(&theirs).any(|(a, b)| (a - b).abs() > 1e-3)
    {
        verdict.problem(format!("room areas: {mine:?} became {theirs:?}"));
    }
    verdict
}

/// The path of the fixture in `out`, built first when it is not there.
fn fixture_document(cli: &Cli, out: &Path) -> Result<std::path::PathBuf, Failure> {
    let file = out.join(format!("{FIXTURE_B}.archb"));
    if !file.is_file() {
        println!("    building {FIXTURE_B} first");
        fixture::build_b(cli, &file)?;
    }
    Ok(file)
}

/// `build`: fixture B is produced from nothing and matches its expectations.
fn build(cli: &Cli, out: &Path) -> Verdict {
    let mut verdict = Verdict::new();
    let file = out.join(format!("{FIXTURE_B}.archb"));
    let _ = fs::remove_file(&file);
    let started = std::time::Instant::now();
    if let Err(failure) = fixture::build_b(cli, &file) {
        verdict.problem(failure);
        return verdict;
    }
    let dump = match cli.inspect(&file) {
        Ok(dump) => dump,
        Err(failure) => {
            verdict.problem(failure);
            return verdict;
        }
    };
    verdict.note(format!("built in {:.1} s", started.elapsed().as_secs_f64()));
    match fixture::expectations(FIXTURE_B) {
        Ok(expected) => {
            for problem in fixture::differences(&dump, &expected) {
                verdict.problem(problem);
            }
            verdict.note(format!(
                "{} objects, {} walls, {} rooms",
                dump.get("objects")
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len),
                count(&dump, "walls"),
                count(&dump, "rooms")
            ));
        }
        Err(failure) => verdict.problem(failure),
    }
    verdict
}

/// `reopen`: a document saved by one process opens unchanged in the next.
fn reopen(cli: &Cli, out: &Path) -> Verdict {
    let mut verdict = Verdict::new();
    let file = match fixture_document(cli, out) {
        Ok(file) => file,
        Err(failure) => {
            verdict.problem(failure);
            return verdict;
        }
    };
    let saved = match cli.inspect(&file) {
        Ok(dump) => dump,
        Err(failure) => {
            verdict.problem(failure);
            return verdict;
        }
    };
    // The second read is a second process: the same file, nothing kept in memory.
    let reopened = match cli.inspect(&file) {
        Ok(dump) => dump,
        Err(failure) => {
            verdict.problem(failure);
            return verdict;
        }
    };
    let counter = |dump: &Value| {
        dump.pointer("/metadata/save_counter")
            .and_then(Value::as_u64)
            .unwrap_or(0)
    };
    if counter(&saved) != counter(&reopened) {
        verdict.problem(format!(
            "save counter moved from {} to {} on reopening",
            counter(&saved),
            counter(&reopened)
        ));
    }
    for list in [
        "walls",
        "doors",
        "windows",
        "floors",
        "rooms",
        "stairs",
        "curtain_walls",
    ] {
        let (before, after) = (count(&saved, list), count(&reopened, list));
        if before != after {
            verdict.problem(format!("{list}: {before} before, {after} after reopening"));
        }
    }
    let ids = |dump: &Value| {
        dump.get("objects")
            .and_then(Value::as_array)
            .map(|objects| {
                objects
                    .iter()
                    .filter_map(|o| o.get("id").and_then(Value::as_str).map(str::to_owned))
                    .collect::<Vec<String>>()
            })
            .unwrap_or_default()
    };
    if ids(&saved) != ids(&reopened) {
        verdict.problem("the object identifiers differ after reopening");
    }
    match cli.validate(&file) {
        Ok(()) => verdict.note(format!("save counter {} unchanged", counter(&saved))),
        Err(failure) => verdict.problem(failure),
    }
    verdict
}

/// `crash`: a process killed while it saves leaves a document that opens before or after the save.
fn crash(cli: &Cli, out: &Path) -> Verdict {
    let mut verdict = Verdict::new();
    let source = match fixture_document(cli, out) {
        Ok(file) => file,
        Err(failure) => {
            verdict.problem(failure);
            return verdict;
        }
    };
    let work = out.join("crash");
    if let Err(e) = fs::create_dir_all(&work) {
        verdict.problem(format!("{}: {e}", work.display()));
        return verdict;
    }
    for wait in KILLS_MS {
        let file = work.join(format!("killed-{wait}.archb"));
        if let Err(failure) = fs::copy(&source, &file) {
            verdict.problem(format!("{}: {failure}", file.display()));
            continue;
        }
        let before = match cli.inspect(&file) {
            Ok(dump) => dump,
            Err(failure) => {
                verdict.problem(failure);
                continue;
            }
        };
        let walls = count(&before, "walls");
        let mut child = match cli.spawn_run(
            &file,
            "archbuilder.wall.create",
            &json!({"start": [0.0, 7.5], "end": [3.0, 7.5], "height": 2.0}),
        ) {
            Ok(child) => child,
            Err(failure) => {
                verdict.problem(failure);
                continue;
            }
        };
        thread::sleep(Duration::from_millis(wait));
        let killed = child.kill().is_ok();
        let _ = child.wait();
        if let Err(failure) = cli.validate(&file) {
            verdict.problem(format!("after a kill at {wait} ms: {failure}"));
            continue;
        }
        let after = match cli.inspect(&file) {
            Ok(dump) => dump,
            Err(failure) => {
                verdict.problem(format!("after a kill at {wait} ms: {failure}"));
                continue;
            }
        };
        let now = count(&after, "walls");
        if now != walls && now != walls + 1 {
            verdict.problem(format!(
                "after a kill at {wait} ms: {now} walls, expected {walls} or {}",
                walls + 1
            ));
        } else {
            verdict.note(format!(
                "kill at {wait} ms{}: {now} walls, opens and validates",
                if killed { "" } else { " (already exited)" }
            ));
        }
    }
    verdict
}

/// `mvp`: a house drawn from an empty project to a published PDF set, saved and reopened.
fn mvp(cli: &Cli, out: &Path) -> Verdict {
    let mut verdict = Verdict::new();
    let started = std::time::Instant::now();
    let built = match crate::mvp::build(cli, out) {
        Ok(built) => built,
        Err(failure) => {
            verdict.problem(failure);
            return verdict;
        }
    };
    verdict.note(format!("built in {:.1} s", started.elapsed().as_secs_f64()));
    match crate::mvp::check(cli, &built, &mut verdict.notes) {
        Ok(problems) => problems.into_iter().for_each(|p| verdict.problem(p)),
        Err(failure) => verdict.problem(failure),
    }
    match crate::mvp::reopened(cli, &built, out) {
        Ok(problems) => problems.into_iter().for_each(|p| verdict.problem(p)),
        Err(failure) => verdict.problem(failure),
    }
    verdict
}

/// The number of rows of one of the dump's lists.
fn count(dump: &Value, list: &str) -> usize {
    dump.get(list).and_then(Value::as_array).map_or(0, Vec::len)
}
