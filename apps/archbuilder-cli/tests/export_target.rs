//! No export replaces a project: neither the open document nor another package, whatever name
//! leads to it.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arc_command::FixedClock;
use arc_command::headless::Exit;
use arc_doc::package::LockOwner;
use serde_json::{Value, json};

fn cli(args: &[&str]) -> (Exit, String) {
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
    (exit, String::from_utf8([out, err].concat()).unwrap())
}

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
#[allow(clippy::too_many_lines, reason = "every export against every name")]
fn no_export_replaces_a_project() {
    let folder =
        Folder(std::env::temp_dir().join(format!("archbuilder-cli-target-{}", std::process::id())));
    let dir = &folder.0;
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join("p.archb");
    let file = path.to_str().unwrap();
    let command = |name: &str, params: &Value| {
        let params = params.to_string();
        let mut args = vec![
            "run",
            file,
            "--save",
            "--allow-edit",
            "--write-root",
            dir.to_str().unwrap(),
            "--command",
            name,
            "--params",
            &params,
        ];
        if !path.exists() {
            args.push("--create");
        }
        cli(&args)
    };
    let run = |name: &str, params: Value| {
        let (exit, text) = command(name, &params);
        assert_eq!(exit, Exit::Success, "{name}: {text}");
    };
    run("archbuilder.project.new", json!({}));
    run(
        "archbuilder.wall.create",
        json!({ "start": [0.0, 0.0], "end": [5.0, 0.0] }),
    );
    run(
        "archbuilder.sheet.create",
        json!({ "number": "A-101", "name": "Plans" }),
    );
    run(
        "archbuilder.schedule.create",
        json!({ "name": "Walls", "category": "walls" }),
    );
    let before = std::fs::read(&path).unwrap();

    // The document itself, another name of the same extension, and names that lead to the document.
    let mut targets = vec![path.clone(), dir.join("P.ARCHB")];
    let hard = dir.join("hard.ifc");
    std::fs::hard_link(&path, &hard).unwrap();
    targets.push(hard);
    #[cfg(unix)]
    {
        let link = dir.join("link.ifc");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        targets.push(link);
    }
    let refused = |what: &str, (exit, text): (Exit, String)| {
        assert_ne!(exit, Exit::Success, "{what}");
        assert!(
            text.contains("ab.cmd.export_over_project"),
            "{what}: {text}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), before, "{what}");
    };
    // A schedule is refused by its extension first, so the names that lead to the document end in it.
    for name in ["hard.csv", "hard.xlsx"] {
        let hard = dir.join(name);
        std::fs::hard_link(&path, &hard).unwrap();
        let args = ["schedule", file, "Walls", "--out", hard.to_str().unwrap()];
        refused(name, cli(&args));
    }
    let (exit, _) = cli(&["schedule", file, "Walls", "--out", file]);
    assert_ne!(exit, Exit::Success);
    assert_eq!(std::fs::read(&path).unwrap(), before);
    for target in &targets {
        let out = target.to_str().unwrap();
        for args in [
            vec!["export-ifc", file, out],
            vec!["publish-pdf", file, out],
            vec!["publish-dxf", file, out, "--sheet", "A-101"],
            vec!["export-mesh", file, out, "--format", "stl"],
        ] {
            refused(&format!("{args:?}"), cli(&args));
        }
        for (name, params) in [
            ("archbuilder.file.export_ifc", json!({ "path": out })),
            ("archbuilder.file.publish_pdf", json!({ "path": out })),
            (
                "archbuilder.file.export_mesh",
                json!({ "path": out, "format": "stl" }),
            ),
            (
                "archbuilder.schedule.export_csv",
                json!({ "schedule": "Walls", "path": out }),
            ),
            (
                "archbuilder.shortcuts.export",
                json!({ "path": out, "text": "" }),
            ),
        ] {
            refused(name, command(name, &params));
        }
    }

    // An ordinary file is still replaced.
    let ifc = dir.join("p.ifc");
    std::fs::write(&ifc, "old").unwrap();
    let (exit, text) = cli(&["export-ifc", file, ifc.to_str().unwrap()]);
    assert_eq!(exit, Exit::Success, "{text}");
    assert!(std::fs::read(&ifc).unwrap().starts_with(b"ISO-10303-21"));
}

/// Every writer of the workspace goes through `export_file`, which is what refuses a project.
#[test]
fn only_the_shared_helper_writes_files() {
    fn walk(dir: &Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|e| e == "rs")
                && path.file_name().is_some_and(|n| n != "export_file.rs")
            {
                let text = std::fs::read_to_string(&path).unwrap();
                let code = text.split("#[cfg(test)]").next().unwrap();
                for call in [".create_write(", "fs::write(", "File::create("] {
                    if code.contains(call) {
                        found.push(format!("{}: {call}", path.display()));
                    }
                }
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = Vec::new();
    for group in ["apps", "crates"] {
        for entry in std::fs::read_dir(root.join(group)).unwrap() {
            let source = entry.unwrap().path().join("src");
            if source.is_dir() {
                walk(&source, &mut found);
            }
        }
    }
    assert!(found.is_empty(), "write through export_file: {found:#?}");
}
