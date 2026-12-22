//! The lock a killed program leaves does not keep the next run from saving; the lock of a
//! program that runs does, and the refusal names it.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::ffi::OsString;
use std::sync::Arc;

use arc_base::Limits;
use arc_command::FixedClock;
use arc_command::headless::Exit;
use arc_doc::package::{LockOwner, Mode, Package, lock_path};

fn owner() -> LockOwner {
    LockOwner {
        user: "test".into(),
        host: "test".into(),
        application: "archbuilder-cli tests".into(),
        time_unix_ms: 0,
    }
}

fn cli(args: &[&str]) -> (Exit, String) {
    let product = archbuilder_cli::product(Arc::new(FixedClock(0)), owner()).unwrap();
    let args: Vec<OsString> = args.iter().map(OsString::from).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let exit = archbuilder_cli::run(args, &product, &b""[..], &mut out, &mut err);
    (exit, String::from_utf8([out, err].concat()).unwrap())
}

#[test]
fn an_abandoned_lock_is_cleared_and_a_held_one_is_named() {
    let folder = std::env::temp_dir().join(format!("archbuilder-cli-locks-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let root = folder.to_str().unwrap().to_owned();
    let path = folder.join("house.archb");
    let file = path.to_str().unwrap();
    let run = |command: &str, extra: &[&str]| {
        let mut args = vec![
            "run",
            file,
            "--command",
            command,
            "--params",
            "{}",
            "--write-root",
            &root,
            "--allow-edit",
            "--save",
        ];
        args.extend(extra);
        cli(&args)
    };
    let (exit, said) = run("archbuilder.project.new", &["--create"]);
    assert_eq!(exit, Exit::Success, "{said}");

    // Held: refused, with the holder.
    let held = Package::open(&path, Mode::Edit(&owner()), &Limits::DEFAULT).unwrap();
    let content = std::fs::read(lock_path(&path)).unwrap();
    let (exit, said) = run("archbuilder.project.purge", &[]);
    assert_eq!(exit, Exit::Failed);
    let process = format!("\"process\":{}", std::process::id());
    for part in ["doc.package.locked", "archbuilder-cli tests", &process] {
        assert!(said.contains(part), "{part} in {said}");
    }
    drop(held);

    // Left behind by a program that was killed: the file is there, nobody holds it.
    std::fs::write(lock_path(&path), content).unwrap();
    let (exit, said) = run("archbuilder.project.purge", &[]);
    assert_eq!(exit, Exit::Success, "{said}");
    assert!(!lock_path(&path).exists());
    let _ = std::fs::remove_dir_all(&folder);
}
