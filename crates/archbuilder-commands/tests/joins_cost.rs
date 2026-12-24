//! The cost of joins on a large storey: a measurement, ignored by default. It stands in a file
//! of its own so that the tests of joins and cuts can grow without it.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_model::{bodies, spatial, structural};
use common::Env;
use serde_json::{Value as Json, json};

fn id(v: &Json) -> ObjectId {
    v.as_str().unwrap().parse().unwrap()
}

fn run(env: &Env, command: &str, params: Json) -> Json {
    env.run(command, params).unwrap().value
}

fn pair(a: ObjectId, b: ObjectId) -> Json {
    json!({"first": a, "second": b})
}

#[test]
#[ignore = "a measurement"]
#[allow(clippy::print_stdout, reason = "a measurement")]
fn the_cost_of_joins_on_a_storey_of_840_walls_and_100_columns() {
    // A 20 by 20 grid of rooms in wall pieces of one meter, a column joined into every eighth
    // wall. Run in release:
    // `cargo test --release -p archbuilder-commands --test bodies -- --ignored --nocapture`.
    let env = Env::new();
    let mut walls = Vec::new();
    for i in 0..=20 {
        for k in 0..20 {
            let (a, b, c) = (f64::from(k), f64::from(k + 1), f64::from(i));
            for (start, end) in [([a, c], [b, c]), ([c, a], [c, b])] {
                walls.push(id(&run(
                    &env,
                    "archbuilder.wall.create",
                    json!({"start": start, "end": end, "thickness": 0.2, "height": 3.0}),
                )["wall"]));
            }
        }
    }
    let mut joined = Vec::new();
    for wall in walls.iter().step_by(8).take(100) {
        let s = env.snapshot();
        let line =
            archbuilder_model::wall::Wall::from_values(&spatial::get(&s, *wall).unwrap().values)
                .unwrap();
        let column = id(&run(
            &env,
            "archbuilder.column.create",
            json!({"at": line.middle(), "section": "40x40", "height": 3.0}),
        )["member"]);
        run(&env, "archbuilder.body.join", pair(*wall, column));
        joined.push((*wall, column));
    }
    let s = env.snapshot();
    let timed = |name: &str, rounds: u32, f: &dyn Fn()| {
        let started = std::time::Instant::now();
        for _ in 0..rounds {
            f();
        }
        println!("{name}: {:?}", started.elapsed() / rounds);
    };
    let (wall, column) = joined[50];
    timed("takers of one joined wall", 200, &|| {
        assert!(!bodies::takers(&s, wall).is_empty());
    });
    timed("takers of a wall without a join", 200, &|| {
        assert!(bodies::takers(&s, walls[1]).is_empty());
    });
    timed("resolved body of one joined column", 200, &|| {
        let _ = structural::body(&s, &spatial::get(&s, column).unwrap());
    });
    timed(
        "the pieces of one joined wall, layers of the storey known",
        50,
        &|| {
            let object = spatial::get(&s, wall).unwrap();
            let _ = archbuilder_model::cleanup::wall_pieces_whole(&s, &object);
        },
    );
    timed("the list of joins, cuts and overlaps", 5, &|| {
        let _ = bodies::overlaps(&s);
    });
    // A join made or undone: the command, with its rules.
    let started = std::time::Instant::now();
    run(&env, "archbuilder.body.separate", pair(wall, column));
    println!("one separate command: {:?}", started.elapsed());
}

#[test]
#[ignore = "a measurement"]
#[allow(clippy::print_stdout, reason = "a measurement")]
fn the_cost_of_an_edit_beside_four_slabs_with_45_columns_through_each() {
    let env = Env::new();
    for slab in 0..4 {
        let x = 30.0 * f64::from(slab);
        let floor = id(&run(
            &env,
            "archbuilder.floor.create",
            json!({"points": [[x, 0.0], [x + 20.0, 0.0], [x + 20.0, 20.0], [x, 20.0]],
                   "thickness": 0.2}),
        )["floor"]);
        for k in 0..45 {
            let at = [
                x + 2.0 + 2.0 * f64::from(k % 9),
                2.0 + 4.0 * f64::from(k / 9),
            ];
            let column = id(&run(
                &env,
                "archbuilder.column.create",
                json!({"at": at, "section": "40x40", "height": 3.0, "base_offset": -1.0}),
            )["member"]);
            run(&env, "archbuilder.body.cut", pair(floor, column));
        }
    }
    // An edit that touches none of them, and its undo: each makes a snapshot in which the
    // slabs are derived again when they are asked for.
    let mut times = Vec::new();
    for k in 0..10 {
        let started = std::time::Instant::now();
        run(
            &env,
            "archbuilder.wall.create",
            json!({"start": [0.0, 100.0 + f64::from(k)], "end": [5.0, 100.0 + f64::from(k)]}),
        );
        let s = env.snapshot();
        let area: f64 = spatial::objects(&s, "archbuilder.floor")
            .iter()
            .filter_map(|f| archbuilder_model::floor::Derived::of(&s, f))
            .map(|d| d.area())
            .sum();
        assert!((area - 4.0 * (400.0 - 45.0 * 0.16)).abs() < 1e-6, "{area}");
        times.push(started.elapsed());
    }
    times.sort();
    println!(
        "an edit with the four slabs derived again: {:?} (median of 10)",
        times[5]
    );
}
