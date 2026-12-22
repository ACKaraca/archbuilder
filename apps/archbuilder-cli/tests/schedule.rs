//! `inspect` prints the quantity schedule of a saved file: one row per element with the base
//! quantities of the quantity rules.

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

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1.0e-9
}

#[test]
fn inspect_prints_the_schedule_rows_of_a_saved_file() {
    let dir = std::env::temp_dir().join(format!("archbuilder-cli-schedule-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("house.archb");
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
        let (exit, out) = cli(&args);
        assert_eq!(exit, Exit::Success, "{command}");
        out
    };
    run(true, "archbuilder.project.new", &json!({}));
    let c = [[0.0, 0.0], [0.0, 6.0], [10.0, 6.0], [10.0, 0.0]];
    for k in 0..4 {
        run(
            false,
            "archbuilder.wall.create",
            &json!({ "start": c[k], "end": c[(k + 1) % 4] }),
        );
    }
    run(
        false,
        "archbuilder.floor.create",
        &json!({ "picks": [[5.0, 3.0]] }),
    );
    run(false, "archbuilder.room.place_all", &json!({}));
    let (exit, dump) = cli(&["inspect", file]);
    assert_eq!(exit, Exit::Success);
    let rows = dump["schedule"].as_array().unwrap();
    // Four walls, a floor and a room, the kinds in the schedule's fixed order.
    let kinds: Vec<&str> = rows.iter().map(|r| r["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds.len(), 6, "{kinds:?}");
    assert_eq!(kinds[0], "archbuilder.wall");
    assert_eq!(kinds[4], "archbuilder.floor");
    assert_eq!(kinds[5], "archbuilder.room");
    // The 10 m walls: 0.2 x 3, so a 2 m2 footprint and a 30 m2 side face.
    let long = rows
        .iter()
        .find(|r| r["kind"] == "archbuilder.wall" && close(r["length"].as_f64().unwrap(), 10.0))
        .unwrap();
    assert!(close(long["width"].as_f64().unwrap(), 0.2));
    assert!(close(long["height"].as_f64().unwrap(), 3.0));
    assert!(close(long["net_area"].as_f64().unwrap(), 2.0));
    assert!(close(long["side_area"].as_f64().unwrap(), 30.0));
    // A measure the kind does not have is null.
    assert!(long["perimeter"].is_null() && long["projected_area"].is_null());
    // The floor: 9.8 x 5.8 between the wall faces, 0.2 m thick.
    let floor = &rows[4];
    assert!(close(
        floor["perimeter"].as_f64().unwrap(),
        2.0 * (9.8 + 5.8)
    ));
    assert!(close(floor["net_area"].as_f64().unwrap(), 9.8 * 5.8));
    assert!(close(
        floor["net_volume"].as_f64().unwrap(),
        9.8 * 5.8 * 0.2
    ));
    // The room: 9.8 x 5.8 clear, 10 x 6 to the wall center lines, 3 m high.
    let room = &rows[5];
    assert!(close(room["net_area"].as_f64().unwrap(), 9.8 * 5.8));
    assert!(close(room["gross_area"].as_f64().unwrap(), 10.0 * 6.0));
    assert!(close(room["height"].as_f64().unwrap(), 3.0));
    assert!(close(room["net_volume"].as_f64().unwrap(), 9.8 * 5.8 * 3.0));
    let _ = std::fs::remove_dir_all(&dir);
}

/// `schedule` lists the saved schedules of a file and writes one as CSV.
#[test]
fn the_schedule_subcommand_lists_and_exports_csv() {
    let dir = std::env::temp_dir().join(format!("archbuilder-cli-csv-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (file, csv) = (dir.join("house.archb"), dir.join("rooms.csv"));
    let (file, csv, dir_text) = (
        file.to_str().unwrap(),
        csv.to_str().unwrap(),
        dir.to_str().unwrap(),
    );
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
    let c = [[0.0, 0.0], [0.0, 6.0], [10.0, 6.0], [10.0, 0.0]];
    for k in 0..4 {
        run(
            false,
            "archbuilder.wall.create",
            &json!({"start": c[k], "end": c[(k + 1) % 4]}),
        );
    }
    run(
        false,
        "archbuilder.floor.create",
        &json!({"picks": [[5.0, 3.0]]}),
    );
    run(false, "archbuilder.room.place_all", &json!({}));
    run(
        false,
        "archbuilder.schedule.create",
        &json!({"name": "Rooms", "category": "rooms", "fields": ["number", "area"]}),
    );
    let (exit, listed) = cli(&["schedule", file]);
    assert_eq!(exit, Exit::Success);
    assert_eq!(listed["name"], json!("Rooms"));
    assert_eq!(
        cli(&["schedule", file, "Rooms", "--out", csv]).0,
        Exit::Success
    );
    let text = std::fs::read_to_string(csv).unwrap();
    // A byte order mark for spreadsheet programs, and the unit in the header.
    assert!(
        text.starts_with("\u{feff}Number,Area (m\u{b2})\r\n101,56.84\r\nTotal,56.84\r\n"),
        "{text}"
    );
    // Turkish names as on the sheet; a real workbook for .xlsx; nothing for another extension.
    assert_eq!(
        cli(&["schedule", file, "Rooms", "--out", csv, "--language", "tr"]).0,
        Exit::Success
    );
    let text = std::fs::read_to_string(csv).unwrap();
    assert!(
        text.contains("Toplam,56.84") && !text.contains("Area"),
        "{text}"
    );
    let xlsx = dir.join("rooms.xlsx");
    assert_eq!(
        cli(&["schedule", file, "Rooms", "--out", xlsx.to_str().unwrap()]).0,
        Exit::Success
    );
    assert!(std::fs::read(&xlsx).unwrap().starts_with(b"PK"));
    let other = dir.join("rooms.txt");
    assert_eq!(
        cli(&["schedule", file, "Rooms", "--out", other.to_str().unwrap()]).0,
        Exit::Usage
    );
    assert!(!other.exists());
    assert_eq!(cli(&["schedule", file, "Nope"]).0, Exit::Usage);
    let _ = std::fs::remove_dir_all(&dir);
}
