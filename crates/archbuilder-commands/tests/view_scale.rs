//! The scale of a view and the scales a project keeps.

#![allow(clippy::unwrap_used, reason = "test code")]

use std::sync::Arc;

use arc_command::{Invocation, Invoker, Permission, Session, Surface};
use arc_doc::LoadOptions;
use arc_doc::graph::Evaluators;
use arc_doc::package::{LockOwner, Metadata, Mode, Package};
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_model::view::{custom_scales, settings_of};
use archbuilder_model::{spatial, types};
use serde_json::json;

#[test]
fn a_scale_of_its_own_is_kept_in_one_step_and_in_the_file() {
    let config = DocumentConfig {
        workers: 0,
        ..DocumentConfig::default()
    };
    let document = Document::open(
        Snapshot::empty(Arc::new(archbuilder_commands::types().unwrap())),
        Arc::new(Evaluators::new()),
        config,
    )
    .unwrap();
    archbuilder_commands::install(&document);
    let session = Session::new(Surface::Ui, [Permission::Read, Permission::Edit]);
    let registry = archbuilder_commands::registry().unwrap();
    let run = |command: &str, params: serde_json::Value| {
        Invoker::new(&registry).invoke(&document, &session, Invocation::new(command, params))
    };
    run("archbuilder.project.new", json!({})).unwrap();
    let view = spatial::objects(&document.snapshot(), types::PLAN_VIEW)[0].id;
    let scale = |s: &Snapshot| {
        settings_of(s, &spatial::get(s, view).unwrap())
            .unwrap()
            .scale
    };
    let before = scale(&document.snapshot());
    let set = |value: f64| {
        run(
            "archbuilder.view.set_scale",
            json!({"view": view.to_string(), "scale": value}),
        )
    };

    set(150.0).unwrap();
    assert_eq!(custom_scales(&document.snapshot()), [150.0]);
    assert!(document.undo().wait().unwrap().value);
    assert_eq!(scale(&document.snapshot()), before, "one step for both");
    assert!(custom_scales(&document.snapshot()).is_empty());

    set(150.0).unwrap();
    set(30.0).unwrap();
    set(30.0).unwrap();
    set(50.0).unwrap();
    assert_eq!(custom_scales(&document.snapshot()), [30.0, 150.0]);
    assert!(set(0.0).is_err() && set(f64::NAN).is_err());
    run("archbuilder.view.forget_scale", json!({"scale": 150.0})).unwrap();
    assert_eq!(custom_scales(&document.snapshot()), [30.0]);
    assert!(run("archbuilder.view.forget_scale", json!({"scale": 150.0})).is_err());

    let file = std::env::temp_dir().join(format!("view-scale-{}.archb", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let owner = LockOwner {
        user: "test".into(),
        host: "test".into(),
        application: "view scale tests".into(),
        time_unix_ms: 0,
    };
    let mut package = Package::create(&file, &Metadata::default(), &owner).unwrap();
    package
        .save_document(&document, &[], None, &mut |_| Ok(()))
        .unwrap();
    drop(package);
    let reopened = Package::open(&file, Mode::ReadOnly, &arc_base::Limits::DEFAULT)
        .unwrap()
        .open_document(
            Arc::new(archbuilder_commands::types().unwrap()),
            Arc::new(Evaluators::new()),
            &LoadOptions::default(),
            DocumentConfig::default(),
        )
        .unwrap();
    assert_eq!(custom_scales(&reopened.snapshot()), [30.0]);
    assert_eq!(scale(&reopened.snapshot()), 50.0);
    std::fs::remove_file(&file).unwrap();
}
