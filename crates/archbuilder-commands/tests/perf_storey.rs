//! The cost of one wall moved on a storey of about 1000 walls, in what a user waits for: the
//! commit, then the plan of the storey and the bodies of its walls drawn again. Run in release:
//! `cargo test --release -p archbuilder-commands --test perf_storey -- --ignored --nocapture`.

#![allow(clippy::unwrap_used, clippy::print_stdout, reason = "a measurement")]

use std::sync::Arc;
use std::time::{Duration, Instant};

use arc_base::Cancel;
use arc_command::{Invocation, Invoker, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_model::types::{PLAN_VIEW, WALL};
use archbuilder_model::{cleanup, drawing, spatial};
use serde_json::json;

/// What the window draws of `snapshot`: the plans, and the bodies of the walls.
fn draw(snapshot: &Snapshot) -> (Duration, Duration) {
    let t = Instant::now();
    for view in spatial::objects(snapshot, PLAN_VIEW) {
        std::hint::black_box(drawing::view_drawing(snapshot, &view, &Cancel::new()));
    }
    let plans = t.elapsed();
    let t = Instant::now();
    for wall in spatial::objects(snapshot, WALL) {
        std::hint::black_box(cleanup::wall_pieces(snapshot, &wall).unwrap().unwrap());
    }
    (plans, t.elapsed())
}

#[test]
#[ignore = "a measurement"]
fn the_cost_of_a_wall_moved_among_1000_walls() {
    let document = Document::open(
        Snapshot::empty(Arc::new(archbuilder_commands::types().unwrap())),
        Arc::new(Evaluators::new()),
        DocumentConfig {
            workers: 0,
            ..DocumentConfig::default()
        },
    )
    .unwrap();
    archbuilder_commands::install(&document);
    let session = Session::new(Surface::CommandLine, [Permission::Read, Permission::Edit]);
    let registry = archbuilder_commands::registry().unwrap();
    let run = |c: &str, p: serde_json::Value| {
        let invocation = Invocation {
            seed: 99,
            ..Invocation::new(c, p)
        };
        Invoker::new(&registry)
            .invoke(&document, &session, invocation)
            .unwrap()
            .value
    };
    run("archbuilder.project.new", json!({}));
    // A grid of 22 by 22 rooms of 3 m: 1012 walls, every one from crossing to crossing.
    let t = Instant::now();
    for row in 0..=22 {
        for k in 0..22 {
            let (y, x) = (f64::from(row) * 3.0, f64::from(k) * 3.0);
            for (start, end) in [([x, y], [x + 3.0, y]), ([y, x], [y, x + 3.0])] {
                run(
                    "archbuilder.wall.create",
                    json!({"start": start, "end": end, "type": "Exterior masonry cavity"}),
                );
            }
        }
    }
    let snapshot = document.snapshot();
    let walls = spatial::objects(&snapshot, WALL);
    println!("{} walls built in {:?}", walls.len(), t.elapsed());
    let (plans, bodies) = draw(&snapshot);
    println!("first draw: plans {plans:?}, bodies {bodies:?}");
    // One wall in the middle of the storey is moved by 0.4 m, five times; the middle one counts.
    let wall = walls[walls.len() / 2].id;
    let mut rows: Vec<(Duration, Duration, Duration)> = (0..5)
        .map(|k| {
            let by = if k % 2 == 0 { 0.4 } else { -0.4 };
            let t = Instant::now();
            run(
                "archbuilder.modify.move",
                json!({"objects": [wall], "displacement": [by, by]}),
            );
            let commit = t.elapsed();
            let (plans, bodies) = draw(&document.snapshot());
            (commit, plans, bodies)
        })
        .collect();
    rows.sort_by_key(|(commit, plans, bodies)| *commit + *plans + *bodies);
    let (commit, plans, bodies) = rows[2];
    println!(
        "a wall moved: commit {commit:?}, plans {plans:?}, bodies {bodies:?}, together {:?}",
        commit + plans + bodies
    );
}
