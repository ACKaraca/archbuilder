//! `generate` designs a house and writes it as a document that can be opened again.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::ffi::OsString;
use std::sync::Arc;

use arc_command::FixedClock;
use arc_command::headless::Exit;
use arc_doc::package::LockOwner;
use serde_json::Value;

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
    (exit, serde_json::from_slice(&text).unwrap_or(Value::Null))
}

#[test]
fn a_house_is_generated_published_and_reopened() {
    let dir = std::env::temp_dir().join(format!("archbuilder-generate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let (file, pdf) = (path("house.archb"), path("house.pdf"));
    let (exit, report) = cli(&["generate", &file, "--rules", "tr", "--pdf", &pdf]);
    assert_eq!(exit, Exit::Success, "{report}");
    assert!(report["skipped"].as_array().unwrap().is_empty(), "{report}");
    assert!(
        report["pdf"]["sheets"].as_array().unwrap().len() >= 5,
        "{report}"
    );
    assert!(std::fs::metadata(&pdf).unwrap().len() > 10_000);
    let (exit, found) = cli(&["inspect", &file, "--check"]);
    assert_eq!(exit, Exit::Success, "{found}");
    // A second time only with --force; a dry run writes nothing.
    let (exit, _) = cli(&["generate", &file]);
    assert_ne!(exit, Exit::Success);
    let seed = report["seed"].to_string();
    for _ in 0..2 {
        let (exit, again) = cli(&[
            "generate", &file, "--rules", "tr", "--seed", &seed, "--force",
        ]);
        assert_eq!(exit, Exit::Success, "{again}");
        assert_eq!(again["steps"], report["steps"]);
    }
    let left = std::fs::read_dir(&dir).unwrap().count();
    assert_eq!(left, 2, "the work folder is gone");
    let other = path("other.archb");
    let (exit, report) = cli(&["generate", &other, "--type", "apartment", "--dry-run"]);
    assert_eq!(exit, Exit::Success);
    assert_eq!(report["metrics"]["units"], 20);
    assert!(!std::path::Path::new(&other).exists());
    // Words that say nothing to the design are named; a sentence of only such words is refused.
    let text = "3+1 dairelerden oluşan 4 katlı 12 daireli bir apartman, havuzlu";
    let (exit, report) = cli(&["generate", &other, "--text", text, "--dry-run"]);
    assert_eq!(exit, Exit::Success, "{report}");
    assert_eq!(report["metrics"]["units"], 12);
    assert_eq!(report["not_understood"], serde_json::json!(["havuzlu"]));
    let (exit, _) = cli(&["generate", &other, "--text", "asdf qwerty", "--dry-run"]);
    assert_ne!(exit, Exit::Success);
    let (exit, error) = cli(&["generate", &other, "--storeys", "90"]);
    assert_ne!(exit, Exit::Success);
    assert!(
        error.to_string().contains("ab.assist.brief_invalid"),
        "{error}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
