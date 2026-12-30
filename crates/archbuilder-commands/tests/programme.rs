//! The construction programme: a first one from the model, its days and what stands on a day.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use archbuilder_model::programme::{self, day_of, waiting};
use archbuilder_model::spatial;
use archbuilder_model::types::{DOOR, FLOOR, WALL};
use common::Env;
use serde_json::{Value, json};

#[test]
fn a_programme_from_the_model_raises_it_storey_by_storey() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let start = json!({"start": "2027-03-01"});
    let nothing = env.run("archbuilder.programme.draft", start.clone());
    assert_eq!(nothing.unwrap_err().code(), "ab.cmd.programme_empty");
    let building = spatial::buildings(&env.snapshot())[0].id;
    let ground = spatial::storeys(&env.snapshot(), building)[0].storey.id;
    let c = [[0.0, 0.0], [8.0, 0.0], [8.0, 6.0], [0.0, 6.0]];
    let mut wall = Value::Null;
    for k in 0..4 {
        wall = run(
            "archbuilder.wall.create",
            json!({"start": c[k], "end": c[(k + 1) % 4], "thickness": 0.2}),
        )["wall"]
            .clone();
    }
    run(
        "archbuilder.door.place",
        json!({"wall": wall, "distance": 3.0, "width": 1.0, "height": 2.0}),
    );
    run("archbuilder.floor.create", json!({"points": c}));
    run(
        "archbuilder.storey.add_typical",
        json!({"storey": ground.to_string(), "count": 1}),
    );

    let report = run("archbuilder.programme.draft", start.clone());
    // Structure, walls and doors on two storeys.
    let tasks = report["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 6, "{report}");
    assert_eq!(report["without_task"], 0);
    assert_eq!(tasks[0]["start"], "2027-03-01");
    let again = env.run("archbuilder.programme.draft", start).unwrap_err();
    assert_eq!(again.code(), "ab.cmd.programme_there");

    let s = env.snapshot();
    let kept = programme::of(&s);
    let (builds, spans) = (kept.builds(&s), kept.spans());
    let there = |day: &str, key: &str| {
        let hidden = waiting(&builds, &spans, day_of(day).unwrap());
        let all = spatial::objects(&s, key);
        all.iter().filter(|o| !hidden.contains(&o.id)).count()
    };
    assert_eq!(there("2027-02-28", FLOOR), 0);
    assert_eq!(
        (there("2027-03-01", FLOOR), there("2027-03-01", WALL)),
        (1, 0)
    );
    let last = tasks.iter().map(|t| t["finish"].as_str().unwrap()).max();
    assert_eq!(report["finish"].as_str(), last);
    assert_eq!(
        (there(last.unwrap(), WALL), there(last.unwrap(), DOOR)),
        (8, 2)
    );

    // Two days without work move the end, and the chart on the sheet follows.
    let chart = || programme::chart(&env.snapshot(), 0.0);
    let before = chart();
    assert!(before.height > 30.0 && before.lines.len() > 20);
    let sheet = run("archbuilder.programme.draw", json!({}))["sheet"].clone();
    let sheet = sheet.as_str().unwrap().parse().unwrap();
    assert_eq!(
        archbuilder_model::sheet::items(&env.snapshot(), sheet).len(),
        1
    );
    let with_holidays = json!({"start": "2027-03-01",
        "holidays": ["2027-03-02..2027-03-03"],
        "tasks": [{"id": 1, "name": "A", "days": 2}]});
    let moved = run("archbuilder.programme.set", with_holidays);
    assert_eq!(moved["finish"], "2027-03-04");
    assert_ne!(chart(), before);

    let circle = json!({"start": "2027-03-01", "tasks": [
        {"id": 1, "name": "A", "days": 1, "after": [2]},
        {"id": 2, "name": "B", "days": 1, "after": [1]},
    ]});
    let refused = env.run("archbuilder.programme.set", circle).unwrap_err();
    assert_eq!(refused.code(), "ab.cmd.programme_unsound");
    run(
        "archbuilder.programme.set",
        json!({"start": "2027-03-01", "tasks": []}),
    );
    assert!(programme::of(&env.snapshot()).tasks.is_empty());
}
