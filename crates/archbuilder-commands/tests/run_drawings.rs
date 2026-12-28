//! The shop drawings of runs: parts, flat patterns and cut list, all derived from the runs.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use archbuilder_model::fabrication::{self, PartKind};
use archbuilder_model::schedule::{Category, Cell, Schedule, table};
use common::Env;
use serde_json::json;

#[test]
fn runs_are_drawn_as_parts_that_follow_them() {
    let env = Env::new();
    assert!(env.run("archbuilder.run.draw_parts", json!({})).is_err());
    env.run(
        "archbuilder.duct.create",
        json!({"points": [[0.0, 0.0], [4.4, 0.0], [4.4, 3.4]], "elevation": 2.6,
                   "width": 0.4, "height": 0.2}),
    )
    .unwrap();
    env.run(
        "archbuilder.pipe.create",
        json!({"points": [[0.0, 5.0], [8.0, 5.0]], "elevation": 2.5, "diameter": 0.1}),
    )
    .unwrap();
    let before = env.dump();
    let made = env
        .run("archbuilder.run.draw_parts", json!({}))
        .unwrap()
        .value;
    // The runs, the flat patterns and the cut list.
    assert_eq!(made["sheets"].as_array().unwrap().len(), 3, "{made}");
    assert!(made["without_pattern"].as_array().unwrap().is_empty());
    let snapshot = env.document.snapshot();
    let parts = fabrication::parts(&snapshot, None);
    // 4 m and 3 m less the elbow's 0.4 m each: 1.5 + 1.5 + 1.0 and 1.5 + 1.5; the pipe 6 + 2.
    let said: Vec<(String, f64, usize)> = parts
        .iter()
        .map(|p| (p.mark.clone(), (p.length * 1000.0).round(), p.count))
        .collect();
    assert_eq!(
        said,
        [
            ("D1".to_owned(), 1500.0, 4),
            ("D2".to_owned(), 1000.0, 1),
            ("D3".to_owned(), 628.0, 1),
            ("P1".to_owned(), 6000.0, 1),
            ("P2".to_owned(), 2000.0, 1),
        ]
    );
    assert!(matches!(parts[2].kind, PartKind::Elbow { radius, .. } if (radius - 0.4).abs() < 1e-9));
    let rows = |category| {
        table(&snapshot, &Schedule::new("T", category))
            .unwrap()
            .rows
    };
    assert_eq!(rows(Category::RunParts).len(), 5);
    let cuts = rows(Category::CutList);
    assert_eq!(cuts.len(), 2);
    assert!(
        cuts[1]
            .cells
            .contains(&Cell::Text("P2 (2000 mm)".to_owned()))
    );

    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);
}
