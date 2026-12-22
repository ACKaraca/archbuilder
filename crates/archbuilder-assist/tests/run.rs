//! A plan becomes a document in one undo step, and a refused step takes everything back.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::sync::Arc;

use arc_base::Cancel;
use arc_command::{Permission, Registry, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_assist::run::{RunOptions, preview, run};
use archbuilder_assist::steps::Step;
use archbuilder_assist::{Brief, Target, emit, plan};
use archbuilder_model::types::{DOOR, ROOM, STAIR, STOREY, WALL, WINDOW};
use archbuilder_model::{room, spatial};
use serde_json::json;

struct Env {
    document: Document,
    session: Session,
    registry: Registry,
}

fn env() -> Env {
    let document = Document::open(
        Snapshot::empty(Arc::new(archbuilder_commands::types().unwrap())),
        Arc::new(Evaluators::new()),
        DocumentConfig {
            workers: 0,
            ..DocumentConfig::default()
        },
    )
    .unwrap();
    archbuilder_commands::install(&document);
    Env {
        document,
        session: Session::new(Surface::Automation, [Permission::Read, Permission::Edit]),
        registry: archbuilder_commands::registry().unwrap(),
    }
}

/// The steps of a small house without its drawings, which only cost time here.
fn house_steps() -> Vec<Step> {
    let plan = plan(&Brief::default()).unwrap();
    emit::steps(&plan, &Target::NewProject)
        .into_iter()
        .take_while(|s| !s.command.starts_with("archbuilder.view.create"))
        .collect()
}

#[test]
fn a_house_is_built_in_one_undo_step() {
    let env = env();
    let steps = house_steps();
    let options = RunOptions::new(1, "generate");
    let report = run(&env.registry, &env.document, &env.session, &steps, &options).unwrap();
    assert_eq!((report.steps, report.skipped.len()), (steps.len(), 0));
    let snapshot = env.document.snapshot();
    let count = |key: &str| spatial::objects(&snapshot, key).len();
    assert_eq!((count(STOREY), count(STAIR)), (3, 1));
    assert!(count(WALL) >= 16 && count(DOOR) >= 10 && count(WINDOW) >= 12);
    // Every room is closed by walls: it has an area.
    let rooms: Vec<_> = spatial::objects(&snapshot, STOREY)
        .iter()
        .flat_map(|s| room::of_storey(&snapshot, s.id))
        .collect();
    assert_eq!(rooms.len(), 11);
    for entry in rooms {
        assert!(entry.area().is_some_and(|a| a > 1.5), "{:?}", entry.room);
    }
    env.document.undo().wait().unwrap();
    let undone = env.document.snapshot();
    assert_eq!(spatial::objects(&undone, WALL).len(), 0);
    assert_eq!(spatial::objects(&undone, ROOM).len(), 0);
}

#[test]
fn a_refused_step_takes_everything_back_and_a_preview_leaves_the_document() {
    let env = env();
    let mut steps = house_steps();
    let options = RunOptions::new(1, "generate");
    let (report, copy) =
        preview(&env.registry, &env.document, &env.session, &steps, &options).unwrap();
    assert_eq!(report.steps, steps.len());
    assert!(!spatial::objects(&copy, WALL).is_empty());
    assert_eq!(env.document.snapshot().iter().count(), 0);
    let bad = json!({"start": [0.0, 0.0], "end": [0.0, 0.0]});
    steps.push(Step::new("archbuilder.wall.create", bad));
    let error = run(&env.registry, &env.document, &env.session, &steps, &options).unwrap_err();
    assert_eq!(error.code(), "ab.assist.step_failed");
    assert_eq!(spatial::objects(&env.document.snapshot(), WALL).len(), 0);
}

#[test]
fn a_cancelled_run_leaves_nothing() {
    let env = env();
    let cancel = Cancel::new();
    let stop = |done: usize, _: usize| {
        if done == 20 {
            cancel.cancel();
        }
    };
    let options = RunOptions {
        cancel: cancel.clone(),
        progress: Some(&stop),
        ..RunOptions::new(1, "generate")
    };
    let steps = house_steps();
    assert!(run(&env.registry, &env.document, &env.session, &steps, &options).is_err());
    assert_eq!(spatial::objects(&env.document.snapshot(), WALL).len(), 0);
}
