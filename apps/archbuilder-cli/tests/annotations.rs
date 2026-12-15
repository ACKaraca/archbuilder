//! `inspect` lists the annotations of a saved file with their state and measured lengths, and an
//! annotation whose wall was deleted shows as orphaned at its last position.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::ffi::OsString;
use std::sync::Arc;

use arc_command::FixedClock;
use arc_command::headless::Exit;
use arc_doc::package::LockOwner;
use serde_json::{Value, json};

fn cli(args: &[&str]) -> (Exit, Value) {
    let owner = LockOwner {
        user: "test".into(),
        host: "test".into(),
        application: "archbuilder-cli tests".into(),
        time_unix_ms: 0,
    };
    let product = archbuilder_cli::product(Arc::new(FixedClock(0)), owner).unwrap();
    let args: Vec<OsString> = args.iter().map(OsString::from).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let exit = archbuilder_cli::run(args, &product, &b""[..], &mut out, &mut err);
    let text = if out.is_empty() { err } else { out };
    (
        exit,
        serde_json::from_slice(text.split(|b| *b == b'\n').next().unwrap()).unwrap_or(Value::Null),
    )
}

#[test]
fn inspect_lists_annotations_and_shows_an_orphan_at_its_last_position() {
    let dir = std::env::temp_dir().join(format!("archbuilder-cli-anno-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("plan.archb");
    let (file, dir_text) = (file.to_str().unwrap(), dir.to_str().unwrap());
    let run = |create: bool, command: &str, params: &Value| {
        let params = params.to_string();
        let mut args = vec![
            "run",
            file,
            "--save",
            "--allow-edit",
            "--write-root",
            dir_text,
        ];
        if create {
            args.push("--create");
        }
        args.extend(["--command", command, "--params", &params]);
        assert_eq!(cli(&args).0, Exit::Success, "{command}");
    };
    run(true, "archbuilder.project.new", &json!({}));
    run(
        false,
        "archbuilder.wall.create",
        &json!({"start": [0.0, 0.0], "end": [4.0, 0.0]}),
    );
    let (_, dump) = cli(&["inspect", file]);
    let wall = dump["walls"][0]["id"].clone();
    run(
        false,
        "archbuilder.annotation.wall_dimension",
        &json!({"wall": wall}),
    );
    let (_, dump) = cli(&["inspect", file]);
    let list = dump["annotations"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["state"], "resolved");
    assert_eq!(list[0]["kind"], "dimension");
    assert!((list[0]["measured"][0].as_f64().unwrap() - 4.0).abs() < 1e-9);
    run(false, "archbuilder.wall.delete", &json!({"walls": [wall]}));
    let (_, dump) = cli(&["inspect", file]);
    let list = dump["annotations"].as_array().unwrap();
    assert_eq!(list[0]["state"], "orphaned");
    assert_eq!(list[0]["anchors"][1]["at"], json!([4.0, 0.0]));
    let _ = std::fs::remove_dir_all(&dir);
}
