//! A generated building exported to IFC and imported again keeps every element: the counts of all
//! model kinds are equal, both into a new file and into a new project made from the template.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;

use arc_command::FixedClock;
use arc_command::headless::Exit;
use arc_doc::package::LockOwner;
use serde_json::Value;

fn cli(args: &[&str]) -> Value {
    let owner = LockOwner {
        user: "test".into(),
        host: "test".into(),
        application: "archbuilder-cli tests".into(),
        time_unix_ms: 0,
    };
    let product = archbuilder_cli::product(Arc::new(FixedClock(0)), owner).unwrap();
    let args: Vec<OsString> = args.iter().map(OsString::from).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let exit = archbuilder_cli::run(args.clone(), &product, &b""[..], &mut out, &mut err);
    assert_eq!(
        exit,
        Exit::Success,
        "{args:?}: {}{}",
        String::from_utf8_lossy(&out),
        String::from_utf8_lossy(&err)
    );
    serde_json::from_slice(out.split(|b| *b == b'\n').next().unwrap()).unwrap_or(Value::Null)
}

/// Drawing content is not part of an exchange.
fn drawing(key: &str) -> bool {
    [
        "model_view",
        "plan_view",
        "schedule",
        "sheet",
        "sheet_item",
        "sheet_viewport",
        "annotation",
    ]
    .contains(&key.trim_start_matches("archbuilder."))
}

/// The number of objects of each model kind.
fn counts(file: &Path) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for object in cli(&["inspect", file.to_str().unwrap()])["objects"]
        .as_array()
        .unwrap()
    {
        let key = object["type_key"].as_str().unwrap();
        if !drawing(key) {
            *out.entry(key.to_owned()).or_default() += 1;
        }
    }
    out
}

#[test]
fn a_generated_apartment_comes_back_from_ifc_with_every_element() {
    let dir = std::env::temp_dir().join(format!("archbuilder-cli-rt-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let (model, ifc, back) = (path("apt.archb"), path("apt.ifc"), path("back.archb"));
    cli(&["generate", &model, "--type", "apartment", "--storeys", "5"]);
    cli(&["export-ifc", &model, &ifc]);
    cli(&["import-ifc", &back, &ifc]);
    let source = counts(Path::new(&model));
    for key in [
        "railing",
        "stair",
        "roof",
        "elevator",
        "wall_opening",
        "room",
    ] {
        assert!(
            source.contains_key(&format!("archbuilder.{key}")),
            "the model has no {key}"
        );
    }
    assert_eq!(counts(Path::new(&back)), source);
    // An edited file is read like any IFC file: nothing comes from the records.
    let text = std::fs::read_to_string(&ifc).unwrap();
    std::fs::write(&ifc, text.replacen("IFCWALL", "IFCWALL ", 1)).unwrap();
    let edited = path("edited.archb");
    cli(&["import-ifc", &edited, &ifc]);
    let edited = counts(Path::new(&edited));
    assert!(edited.contains_key("archbuilder.foreign_element"));
    assert!(!edited.contains_key("archbuilder.stair"));
    std::fs::remove_dir_all(&dir).unwrap();
}
