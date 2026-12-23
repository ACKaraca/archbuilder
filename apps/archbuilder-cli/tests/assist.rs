//! `assist` against a server on this machine that answers like a model: the proposal is printed,
//! the file changes only with `--apply`, and nothing is sent with `--show-request`.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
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
    (exit, serde_json::from_slice(&text).unwrap_or(Value::Null))
}

/// Answers one request with each reply and gives the requests' bodies.
fn serve(replies: Vec<Value>) -> (String, std::thread::JoinHandle<Vec<Value>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/v1", listener.local_addr().unwrap());
    let served = std::thread::spawn(move || {
        let mut bodies = Vec::new();
        for reply in replies {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                if line.trim().is_empty() {
                    break;
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            bodies.push(serde_json::from_slice(&body).unwrap());
            let text = reply.to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}",
                text.len()
            )
            .unwrap();
        }
        bodies
    });
    (address, served)
}

fn calls(name: &str, input: &Value) -> Value {
    json!({ "choices": [{ "finish_reason": "tool_calls", "message": { "content": null, "tool_calls": [
        { "id": "a", "type": "function", "function": { "name": name, "arguments": input.to_string() } }
    ] } }], "usage": { "prompt_tokens": 10, "completion_tokens": 5 } })
}

fn replies() -> Vec<Value> {
    vec![
        calls(
            "run_command",
            &json!({ "command": "archbuilder.storey.add", "params": { "name": "Attic" } }),
        ),
        calls("finish", &json!({ "summary": "Added a storey." })),
    ]
}

#[test]
fn the_file_changes_only_when_the_proposal_is_applied() {
    let dir = std::env::temp_dir().join(format!("archbuilder-cli-assist-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let (file, log) = (path("house.archb"), path("log.jsonl"));
    let (exit, _) = cli(&[
        "run",
        &file,
        "--create",
        "--save",
        "--allow-edit",
        "--write-root",
        dir.to_str().unwrap(),
        "--command",
        "archbuilder.project.new",
    ]);
    assert_eq!(exit, Exit::Success);
    let ask = |url: &str, more: &[&str]| {
        let mut args = vec![
            "assist",
            &file,
            "--prompt",
            "Add a storey",
            "--provider",
            "chat",
            "--url",
            url,
            "--model",
            "m",
            "--log",
            &log,
        ];
        args.extend(more);
        cli(&args)
    };
    let storeys = || {
        let (_, inspected) = cli(&["inspect", &file]);
        inspected.to_string().matches("archbuilder.storey").count()
    };
    let before = std::fs::read(&file).unwrap();

    // Nothing listens on this port, so sending would fail.
    let (exit, shown) = ask("http://127.0.0.1:9/v1", &["--show-request"]);
    assert_eq!(exit, Exit::Success, "{shown}");
    assert_eq!(shown["url"], "http://127.0.0.1:9/v1/chat/completions");
    assert_eq!(shown["body"]["model"], "m");

    let (url, served) = serve(replies());
    let (exit, report) = ask(&url, &[]);
    assert_eq!(exit, Exit::Success, "{report}");
    assert_eq!(report["outcome"]["answer"], "Added a storey.");
    assert_eq!(
        report["outcome"]["proposal"]["items"][0]["command"],
        "archbuilder.storey.add"
    );
    assert_eq!(report["outcome"]["trace"]["usage"]["input"], 20);
    assert!(report["applied"].is_null());
    assert_eq!(std::fs::read(&file).unwrap(), before);
    let bodies = served.join().unwrap();
    assert_eq!(bodies.len(), 2);
    assert!(!bodies[0].to_string().contains("house.archb"));

    let count = storeys();
    let (url, served) = serve(replies());
    let (exit, report) = ask(&url, &["--apply"]);
    assert_eq!(exit, Exit::Success, "{report}");
    assert_eq!(report["applied"]["items"], 1);
    served.join().unwrap();
    assert!(storeys() > count);
    let lines = std::fs::read_to_string(&log).unwrap();
    assert_eq!(lines.lines().count(), 3, "{lines}");

    let (exit, _) = cli(&["assist", &file, "--provider", "chat"]);
    assert_eq!(exit, Exit::Usage);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn without_a_provider_common_requests_are_read_by_rules() {
    let dir = std::env::temp_dir().join(format!("archbuilder-cli-rules-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("house.archb").to_str().unwrap().to_owned();
    let ask = |text: &str, more: &[&str]| {
        let mut args = vec!["assist", &file, "--language", "tr", "--prompt", text];
        args.extend(more);
        cli(&args)
    };
    let (exit, _) = cli(&[
        "run",
        &file,
        "--create",
        "--save",
        "--allow-edit",
        "--write-root",
        dir.to_str().unwrap(),
        "--command",
        "archbuilder.project.new",
    ]);
    assert_eq!(exit, Exit::Success);

    let (exit, report) = ask("120 m2 iki katlı ev tasarla", &["--apply"]);
    assert_eq!(exit, Exit::Success, "{report}");
    let before = std::fs::read(&file).unwrap();
    let (exit, report) = ask("çatıyı düz yap", &[]);
    assert_eq!(exit, Exit::Success, "{report}");
    assert!(report["outcome"]["proposal"].is_object(), "{report}");
    assert_eq!(std::fs::read(&file).unwrap(), before);
    let (exit, report) = ask("çatıyı düz yap", &["--apply"]);
    assert_eq!(exit, Exit::Success, "{report}");
    let before_kitchen = dir.join("before.archb").to_str().unwrap().to_owned();
    std::fs::copy(&file, &before_kitchen).unwrap();
    let (_, report) = ask("çatının eğimi kaç derece", &[]);
    let answer = report["outcome"]["answer"].as_str().unwrap();
    assert!(answer.contains("düz"), "{answer}");

    // A request takes back what the one before it applied, in the file as well.
    let more = ["--prompt", "geri al, eskisi daha iyiydi", "--apply"];
    let (exit, report) = ask("mutfağı 1 m2 büyüt", &more);
    assert_eq!(exit, Exit::Success, "{report}");
    assert!(report["turns"][0]["applied"].is_object(), "{report}");
    assert_eq!(report["turns"][1]["outcome"]["undone"]["steps"], 1);
    let (_, grown) = ask("mutfak kaç m2", &[]);
    let (_, same) = cli(&[
        "assist",
        &before_kitchen,
        "--language",
        "tr",
        "--prompt",
        "mutfak kaç m2",
    ]);
    assert_eq!(grown["outcome"]["answer"], same["outcome"]["answer"]);

    // No second building beside the one that is to be changed.
    let (exit, report) = ask("Bu evi iki daireye çevir", &["--apply"]);
    assert_eq!(exit, Exit::Success, "{report}");
    assert!(report["applied"].is_null(), "{report}");
    let answer = report["outcome"]["answer"].as_str().unwrap();
    assert!(answer.contains("iki daireli bir ev tasarla"), "{answer}");

    // Nothing to do with the project: a kind answer, not an error.
    let (exit, report) = ask("bana bir şiir yaz", &["--apply"]);
    assert_eq!(exit, Exit::Success, "{report}");
    assert!(report["applied"].is_null(), "{report}");
    let answer = report["outcome"]["answer"].as_str().unwrap();
    assert!(answer.contains("mutfağı 3 metrekare büyüt"), "{answer}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn several_requests_are_one_conversation() {
    let dir = std::env::temp_dir().join(format!("archbuilder-cli-talk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("house.archb").to_str().unwrap().to_owned();
    let (exit, _) = cli(&["generate", &file, "--type", "house", "--parts", "none"]);
    assert_eq!(exit, Exit::Success);
    let next = json!({ "command": "archbuilder.storey.add", "params": { "name": "Second attic" } });
    let more = vec![calls("run_command", &next), replies().remove(1)];
    let (url, served) = serve([replies(), more].concat());
    let (exit, report) = cli(&[
        "assist",
        &file,
        "--prompt",
        "Add a storey",
        "--prompt",
        "One more",
        "--provider",
        "chat",
        "--url",
        &url,
        "--model",
        "m",
        "--apply",
    ]);
    assert_eq!(exit, Exit::Success, "{report}");
    let turns = report["turns"].as_array().unwrap();
    assert!(
        turns.len() == 2 && turns.iter().all(|t| t["applied"].is_object()),
        "{report}"
    );
    let bodies = served.join().unwrap();
    let last = bodies.last().unwrap().to_string();
    assert!(last.contains("Add a storey") && last.contains("applied the last proposal"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The interface is in English: the design asked for in Turkish, a later edit in English and the
/// publication without a language all give Turkish sheets.
#[test]
fn the_texts_of_a_sheet_are_in_the_language_of_the_project() {
    let dir = std::env::temp_dir().join("archbuilder-cli-sheet-language");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let file = path("house.archb");
    let run = |args: &[&str]| {
        let (exit, value) = cli(args);
        assert_eq!(exit, Exit::Success, "{value}");
    };
    run(&[
        "run",
        &file,
        "--create",
        "--save",
        "--allow-edit",
        "--write-root",
        dir.to_str().unwrap(),
        "--command",
        "archbuilder.project.new",
    ]);
    let design = json!([{
        "name": "design_building",
        "input": {"building_type": "house", "storeys": 1, "gross_area": 90, "language": "tr"},
    }]);
    let design = design.to_string();
    run(&["assist", &file, "--apply", "--calls", &design]);
    run(&["assist", &file, "--apply", "--prompt", "Add a storey"]);
    let mut texts = String::new();
    for sheet in ["A-1", "A-101", "A-601"] {
        let out = path(&format!("{sheet}.dxf"));
        run(&["publish-dxf", &file, &out, "--sheet", sheet]);
        texts += &std::fs::read_to_string(&out).unwrap();
    }
    for word in ["Pafta no", "Vaziyet planı", "2 kat", "Tek kanat 900"] {
        assert!(texts.contains(word), "{word}");
    }
    for word in ["Sheet", "Site plan", "storeys", "Single", "Schedule"] {
        assert!(!texts.contains(word), "{word}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
