//! Columns, beams and braces through the registry: placing, editing, moving, undo and refusals.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use arc_command::{Invocation, Invoker};
use archbuilder_model::analytical;
use archbuilder_model::frame_diagram::{self, Quantity};
use archbuilder_model::rebar;
use archbuilder_model::structural::{self, Beam, Column};
use archbuilder_model::types::{self, BEAM, COLUMN, CONNECTION, LEVEL, REBAR, SECTION_TYPE};
use archbuilder_model::{quantity, spatial};
use common::Env;
use serde_json::{Value as Json, json};

fn run(env: &Env, command: &str, params: Json) -> Json {
    env.run(command, params).unwrap().value
}

fn id(v: &Json) -> ObjectId {
    v.as_str().unwrap().parse().unwrap()
}

fn body(env: &Env, id: ObjectId) -> structural::Body {
    let s = env.snapshot();
    let object = spatial::get(&s, id).unwrap();
    structural::body(&s, &object).unwrap()
}

fn beam_of(env: &Env, id: ObjectId) -> Beam {
    Beam::from_values(&spatial::get(&env.snapshot(), id).unwrap().values).unwrap()
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} != {b}");
}

fn grids(env: &Env) {
    for x in [0.0, 5.0, 10.0] {
        run(
            env,
            "archbuilder.grid.create",
            json!({"start": [x, -1.0], "end": [x, 7.0]}),
        );
    }
    for (label, y) in [("A", 0.0), ("B", 6.0)] {
        run(
            env,
            "archbuilder.grid.create",
            json!({"start": [-1.0, y], "end": [11.0, y], "label": label}),
        );
    }
}

#[test]
fn a_column_takes_its_section_from_a_designation_and_reaches_the_level_above() {
    let env = Env::new();
    run(&env, "archbuilder.storey.add", json!({}));
    let lowest = spatial::lowest_storey(&env.snapshot()).unwrap().id;
    let made = run(
        &env,
        "archbuilder.column.create",
        json!({"at": [2.0, 3.0], "section": "HEB200", "storey": lowest.to_string()}),
    );
    let column = id(&made["member"]);
    let b = body(&env, column);
    close(b.z.0, 0.0);
    close(b.z.1, 3.0);
    assert!((b.area - 0.00781).abs() < 0.0001, "{}", b.area);
    assert!((b.mass() - 61.3 * 3.0).abs() < 2.0, "{}", b.mass());
    let q = quantity::of(
        &env.snapshot(),
        &spatial::get(&env.snapshot(), column).unwrap(),
    )
    .unwrap();
    close(q.length.unwrap(), 3.0);
    // The same designation is one section; another column shares it.
    run(
        &env,
        "archbuilder.column.create",
        json!({"at": [4.0, 3.0], "section": "heb200"}),
    );
    assert_eq!(spatial::objects(&env.snapshot(), SECTION_TYPE).len(), 1);
    // Editing the section changes every column that uses it, and undo restores it.
    let dump = env.dump();
    run(
        &env,
        "archbuilder.section_type.define",
        json!({"type": "HEB200", "depth": 0.3}),
    );
    assert!(body(&env, column).area > b.area);
    assert!(env.document.undo().wait().unwrap().value);
    assert_eq!(env.dump(), dump);
    // Editing a column: rotation and height through the generic set command.
    run(
        &env,
        "archbuilder.property.set",
        json!({"objects": [column.to_string()], "field": "section", "value": "IPE300"}),
    );
    // Refusals leave the document alone.
    let dump = env.dump();
    for bad in [
        json!({"at": [0.0, 0.0], "section": "no such thing"}),
        json!({"at": [0.0, 0.0], "height": 0.0}),
        json!({"at": [0.0, 0.0], "top_offset": -50.0}),
        json!({"at": [0.0, 0.0], "justification": "nowhere"}),
    ] {
        assert!(
            env.run("archbuilder.column.create", bad.clone()).is_err(),
            "{bad}"
        );
    }
    assert!(
        env.run(
            "archbuilder.section_type.define",
            json!({"type": "HEB200", "web": 0.9})
        )
        .is_err()
    );
    assert_eq!(env.dump(), dump);
}

#[test]
fn columns_and_beams_fill_a_grid_and_beams_stop_at_column_faces() {
    let env = Env::new();
    grids(&env);
    let made = run(
        &env,
        "archbuilder.column.at_grids",
        json!({"section": "40x40"}),
    );
    assert_eq!(made["members"].as_array().unwrap().len(), 6);
    // A second run finds every crossing taken.
    assert!(env.run("archbuilder.column.at_grids", json!({})).is_err());
    let beams = run(&env, "archbuilder.beam.on_grids", json!({}));
    let beams = beams["members"].as_array().unwrap();
    // Two spans on each of the two long grids, one on each of the three short ones.
    assert_eq!(beams.len(), 7);
    let mut lengths: Vec<f64> = beams.iter().map(|b| body(&env, id(b)).length).collect();
    lengths.sort_by(f64::total_cmp);
    close(lengths[0], 4.6);
    close(lengths[6], 5.6);
    assert!(env.document.undo().wait().unwrap().value);
    assert!(spatial::objects(&env.snapshot(), BEAM).is_empty());
}

#[test]
fn a_brace_rises_and_mirroring_and_storey_copies_keep_the_frame() {
    let env = Env::new();
    let made = run(
        &env,
        "archbuilder.brace.create",
        json!({"start": [0.0, 0.0], "end": [4.0, 0.0]}),
    );
    let brace = id(&made["member"]);
    close(made["length"].as_f64().unwrap(), 5.0);
    let column = id(&run(
        &env,
        "archbuilder.column.create",
        json!({"at": [1.0, 2.0], "section": "20x40", "justification": "front_left", "rotation": "90"}),
    )["member"]);
    let outline = body(&env, column).outlines.remove(0);
    let dump = env.dump();
    let ids = json!([brace.to_string(), column.to_string()]);
    run(
        &env,
        "archbuilder.modify.mirror",
        json!({"objects": ids, "axis": [[0.0, 0.0], [0.0, 1.0]], "keep": false}),
    );
    // The mirrored column covers the mirrored outline.
    let mirrored = body(&env, column).outlines.remove(0);
    for p in &outline {
        assert!(
            mirrored
                .iter()
                .any(|q| (q[0] + p[0]).abs() < 1e-6 && (q[1] - p[1]).abs() < 1e-6),
            "{p:?} {mirrored:?}"
        );
    }
    assert!(env.document.undo().wait().unwrap().value);
    assert_eq!(env.dump(), dump);
    run(
        &env,
        "archbuilder.modify.move",
        json!({"objects": ids, "displacement": [1.0, 1.0]}),
    );
    let s = env.snapshot();
    let moved = Beam::from_values(&spatial::get(&s, brace).unwrap().values).unwrap();
    close(moved.start[0], 1.0);
    let moved = Column::from_values(&spatial::get(&s, column).unwrap().values).unwrap();
    close(moved.at[1], 3.0);
    // A copy of the storey takes the structure along.
    let storey = spatial::lowest_storey(&s).unwrap().id;
    let above = run(&env, "archbuilder.storey.add", json!({}));
    let ids = json!([brace.to_string(), column.to_string()]);
    run(
        &env,
        "archbuilder.clipboard.paste_to_storey",
        json!({"objects": ids, "storey": above["storey"]}),
    );
    assert_ne!(above["storey"].as_str().unwrap(), storey.to_string());
    let s = env.snapshot();
    let target = id(&above["storey"]);
    assert_eq!(spatial::children(&s, COLUMN, target).len(), 1);
    assert_eq!(spatial::children(&s, BEAM, target).len(), 1);
    assert_eq!(spatial::objects(&s, COLUMN).len(), 2);
    assert!(
        env.run(
            "archbuilder.beam.create",
            json!({"start": [0.0, 0.0], "end": [0.0, 0.0], "start_z": 1.0, "end_z": 1.0})
        )
        .is_err()
    );
}

#[test]
fn pasted_members_bring_their_section_into_another_document() {
    let env = Env::new();
    let column = id(&run(
        &env,
        "archbuilder.column.create",
        json!({"at": [1.0, 1.0], "section": "IPE200"}),
    )["member"]);
    let content = archbuilder_commands::clip::capture(&env.snapshot(), &[column]).unwrap();
    let other = Env::new();
    let storey = spatial::lowest_storey(&other.snapshot()).unwrap().id;
    run(
        &other,
        "archbuilder.clipboard.paste_to_storey",
        json!({"content": content, "storey": storey.to_string()}),
    );
    let s = other.snapshot();
    let pasted = spatial::objects(&s, COLUMN).remove(0);
    close(body(&other, pasted.id).length, 3.0);
    assert_eq!(body(&other, pasted.id).section.name, "IPE200");
}

#[test]
fn footings_follow_their_columns_and_walls_and_a_copy_stands_alone() {
    let env = Env::new();
    let column = id(&run(&env, "archbuilder.column.create", json!({"at": [2.0, 2.0]}))["member"]);
    let wall = json!({"start": [0.0, 6.0], "end": [5.0, 6.0]});
    let wall = id(&run(&env, "archbuilder.wall.create", wall)["wall"]);
    let footing = id(&run(&env, "archbuilder.footing.under_columns", json!({}))["members"][0]);
    let strip = id(&run(&env, "archbuilder.footing.under_walls", json!({}))["members"][0]);
    close(body(&env, footing).volume, 1.5 * 1.5 * 0.5);
    close(body(&env, footing).z.1, 0.0);
    close(body(&env, strip).length, 5.0);
    assert!(
        env.run("archbuilder.footing.under_columns", json!({}))
            .is_err()
    );
    run(
        &env,
        "archbuilder.modify.move",
        json!({"objects": [column.to_string()], "displacement": [3.0, 0.0]}),
    );
    close(body(&env, footing).outlines[0][0][0], 5.0 - 0.75);
    let copy = run(
        &env,
        "archbuilder.modify.copy",
        json!({"objects": [footing.to_string()], "displacement": [0.0, 10.0]}),
    );
    close(
        body(&env, id(&copy["created"][0])).outlines[0][0][1],
        12.0 - 0.75,
    );
    // Deleting the wall leaves the strip where it was.
    // Delete acts on the selection.
    let delete = Invocation {
        selection: vec![wall],
        ..Invocation::new("archbuilder.object.delete", json!({}))
    };
    Invoker::new(&env.registry)
        .invoke(&env.document, &env.session, delete)
        .unwrap();
    close(body(&env, strip).length, 5.0);
    let dump = env.dump();
    let boundary = json!({"points": [[0.0, 0.0], [8.0, 0.0], [8.0, 6.0], [0.0, 6.0]]});
    let raft = id(&run(&env, "archbuilder.raft.create", boundary)["members"][0]);
    close(body(&env, raft).volume, 48.0 * 0.4);
    assert!(env.document.undo().wait().unwrap().value);
    assert_eq!(env.dump(), dump);
    let cap = run(
        &env,
        "archbuilder.pile_cap.create",
        json!({"at": [20.0, 0.0]}),
    );
    assert_eq!(body(&env, id(&cap["members"][0])).solids.len(), 5);
    for bad in [
        json!({"at": [0.0, 0.0], "thickness": 0.0}),
        json!({"at": [0.0, 0.0], "piles_x": 99}),
        json!({}),
    ] {
        assert!(
            env.run("archbuilder.pile_cap.create", bad.clone()).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn beam_systems_and_trusses_regenerate_their_members() {
    let env = Env::new();
    let system = id(&run(
        &env,
        "archbuilder.beam_system.create",
        json!({"points": [[0.0, 0.0], [6.0, 0.0], [6.0, 4.0], [0.0, 4.0]], "spacing": 1.0}),
    )["member"]);
    close(body(&env, system).length, 3.0 * 6.0);
    let dump = env.dump();
    run(
        &env,
        "archbuilder.property.set",
        json!({"objects": [system.to_string()], "field": "spacing", "value": 2.0}),
    );
    close(body(&env, system).length, 6.0);
    assert!(env.document.undo().wait().unwrap().value);
    assert_eq!(env.dump(), dump);
    // Too many members or bars to show are refused, not cut off.
    let huge = json!({"points": [[0.0, 0.0], [99.0, 0.0], [99.0, 99.0], [0.0, 99.0]],
        "spacing": 0.1});
    assert!(env.run("archbuilder.beam_system.create", huge).is_err());
    let truss = id(&run(
        &env,
        "archbuilder.truss.create",
        json!({"start": [0.0, 8.0], "end": [12.0, 8.0], "height": 1.5}),
    )["member"]);
    assert_eq!(body(&env, truss).solids.len(), 21);
    // Their three sections travel with a paste into another document.
    let content = archbuilder_commands::clip::capture(&env.snapshot(), &[truss, system]).unwrap();
    let other = Env::new();
    let storey = spatial::lowest_storey(&other.snapshot()).unwrap().id;
    run(
        &other,
        "archbuilder.clipboard.paste_to_storey",
        json!({"content": content, "storey": storey.to_string()}),
    );
    let names = |e: &Env| -> std::collections::BTreeSet<String> {
        let all = spatial::objects(&e.snapshot(), SECTION_TYPE);
        all.iter()
            .filter_map(|o| types::text(&o.values, 0).map(str::to_owned))
            .collect()
    };
    assert_eq!(names(&other), names(&env));
    for bad in [
        json!({"start": [0.0, 0.0], "end": [0.0, 0.0]}),
        json!({"start": [0.0, 0.0], "end": [5.0, 0.0], "panels": 1}),
        json!({"start": [0.0, 0.0], "end": [5.0, 0.0], "kind": "nothing"}),
    ] {
        assert!(
            env.run("archbuilder.truss.create", bad.clone()).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn a_beam_cage_matches_the_hand_calculation_follows_and_leaves_with_its_beam() {
    let env = Env::new();
    let beam = id(&run(
        &env,
        "archbuilder.beam.create",
        json!({"start": [0.0, 0.0], "end": [5.0, 0.0], "section": "300x500"}),
    )["member"]);
    let made = run(
        &env,
        "archbuilder.rebar.cage",
        json!({"hosts": [beam.to_string()]}),
    );
    let (long, ties) = (id(&made["members"][0]), id(&made["members"][1]));
    let bars = |set| {
        let s = env.snapshot();
        rebar::bars(&s, &spatial::get(&s, set).unwrap())
    };
    // Six bars, 30 mm cover and 8 mm tie at each end.
    assert_eq!(bars(long).len(), 6);
    close(body(&env, long).length, 6.0 * (5.0 - 2.0 * 0.038));
    let mass = body(&env, long).volume * rebar::DENSITY;
    assert!((mass - 46.62).abs() < 0.05, "{mass}");
    // Sides 232 and 432 mm, two 80 mm hooks, less three bends of 16 mm.
    close(bars(ties)[0].length, 2.0 * (0.232 + 0.432) + 0.16 - 0.048);
    let before = bars(ties).len();
    run(
        &env,
        "archbuilder.property.set",
        json!({"objects": [ties.to_string()], "field": "spacing", "value": 0.4}),
    );
    assert!(bars(ties).len() < before);
    run(
        &env,
        "archbuilder.modify.move",
        json!({"objects": [beam.to_string()], "displacement": [0.0, 7.0]}),
    );
    assert!((bars(long)[0].path[0].y - 7.0).abs() < 0.15);
    let copy = run(
        &env,
        "archbuilder.modify.copy",
        json!({"objects": [beam.to_string()], "displacement": [0.0, 3.0]}),
    );
    assert_eq!(copy["created"].as_array().unwrap().len(), 1);
    let beam_copy = id(&copy["created"][0]);
    assert_eq!(spatial::objects(&env.snapshot(), REBAR).len(), 4);
    let delete = Invocation {
        selection: vec![beam],
        ..Invocation::new("archbuilder.object.delete", json!({}))
    };
    Invoker::new(&env.registry)
        .invoke(&env.document, &env.session, delete)
        .unwrap();
    assert_eq!(spatial::objects(&env.snapshot(), REBAR).len(), 2);
    // The sets travel with a paste into another document.
    let content = archbuilder_commands::clip::capture(&env.snapshot(), &[beam_copy]).unwrap();
    let other = Env::new();
    let storey = spatial::lowest_storey(&other.snapshot()).unwrap().id;
    run(
        &other,
        "archbuilder.clipboard.paste_to_storey",
        json!({"content": content, "storey": storey.to_string()}),
    );
    assert_eq!(spatial::objects(&other.snapshot(), REBAR).len(), 2);
    for bad in [
        json!({"hosts": []}),
        json!({"hosts": [beam_copy.to_string()], "cover": 0.2}),
    ] {
        assert!(
            env.run("archbuilder.rebar.cage", bad.clone()).is_err(),
            "{bad}"
        );
    }
}

/// Every diagram of all cases together has lines and values, the moments those of `solved`.
fn diagrams_agree(env: &Env, solved: &Json) {
    let frame = frame_diagram::solve(&env.snapshot(), None, None).unwrap();
    for q in Quantity::ALL {
        let drawn = frame.diagram(q, 1.0);
        assert!(drawn.peak > 0.0 && !drawn.lines.is_empty(), "{q:?}");
        assert!((drawn.values[0].1.abs() - drawn.peak).abs() < 1.0e-6 * drawn.peak);
    }
    let members = solved["members"].as_array().unwrap().iter();
    let largest = members
        .map(|m| m["moment"].as_f64().unwrap())
        .fold(0.0, f64::max);
    let drawn = frame.diagram(Quantity::Moment, 1.0).peak;
    // The command gives both planes together, the diagram the stronger one.
    assert!(drawn <= largest * 1.000_001 && drawn > 0.7 * largest);
}

#[test]
fn a_two_bay_frame_has_its_nodes_reports_a_floating_end_and_carries_its_loads() {
    let env = Env::new();
    for x in [0.0, 5.0, 10.0] {
        for y in [0.0, 4.0] {
            run(&env, "archbuilder.column.create", json!({"at": [x, y]}));
        }
    }
    let mut beams = Vec::new();
    for (a, b) in [
        ([0.0, 0.0], [5.0, 0.0]),
        ([5.0, 0.0], [10.0, 0.0]),
        ([0.0, 4.0], [5.0, 4.0]),
        ([5.0, 4.0], [10.0, 4.0]),
        ([0.0, 0.0], [0.0, 4.0]),
        ([5.0, 0.0], [5.0, 4.0]),
        ([10.0, 0.0], [10.0, 4.0]),
    ] {
        let made = run(
            &env,
            "archbuilder.beam.create",
            json!({"start": a, "end": b}),
        );
        beams.push(id(&made["member"]).to_string());
    }
    let checked = run(&env, "archbuilder.analytical.check", json!({}));
    assert_eq!(checked["nodes"], 12);
    assert_eq!(checked["members"], 13);
    assert_eq!(checked["supports"], 6);
    assert_eq!(checked["floating"], json!([]));
    run(&env, "archbuilder.load_case.create", json!({"name": "G"}));
    let dump = env.dump();
    run(
        &env,
        "archbuilder.load.create",
        json!({"case": "G", "hosts": beams, "fz": -10000.0}),
    );
    let solved = run(&env, "archbuilder.analytical.solve", json!({"case": "G"}));
    // 32 m of beams at 10 kN/m reach the ground.
    let total: f64 = solved["reactions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["force"][2].as_f64().unwrap())
        .sum();
    assert!((total - 320_000.0).abs() < 1.0, "{total}");
    assert!(solved["max_displacement"].as_f64().unwrap() > 0.0);
    run(
        &env,
        "archbuilder.load_combination.create",
        json!({"name": "ULS", "dead": 1.4}),
    );
    let ultimate = run(
        &env,
        "archbuilder.analytical.solve",
        json!({"combination": "ULS"}),
    );
    let ratio = ultimate["max_displacement"].as_f64().unwrap()
        / solved["max_displacement"].as_f64().unwrap();
    assert!((ratio - 1.4).abs() < 1.0e-6);
    diagrams_agree(&env, &solved);
    // The two changes since: the loads and the combination.
    for _ in 0..2 {
        assert!(env.document.undo().wait().unwrap().value);
    }
    assert_eq!(env.dump(), dump);
    let stray = run(
        &env,
        "archbuilder.beam.create",
        json!({"start": [10.0, 4.0], "end": [13.0, 4.0]}),
    );
    let checked = run(&env, "archbuilder.analytical.check", json!({}));
    assert_eq!(checked["floating"], json!([stray["member"]]));
    let exported = run(&env, "archbuilder.analytical.export", json!({}));
    assert!(exported["json"].as_str().unwrap().contains("\"floating\""));
    for bad in [
        json!({"case": "G", "hosts": [], "fz": -1.0}),
        json!({"case": "nothing", "hosts": [stray["member"]], "fz": -1.0}),
        json!({"case": "G", "hosts": [stray["member"]]}),
        json!({"case": "G", "hosts": [stray["member"]], "fz": -1.0, "kind": "area"}),
        json!({"category": "rain", "hosts": [stray["member"]], "fz": -1.0}),
    ] {
        assert!(
            env.run("archbuilder.load.create", bad.clone()).is_err(),
            "{bad}"
        );
    }
    // A category finds its case, and makes one only once.
    for _ in 0..2 {
        let load = json!({"category": "live", "hosts": [stray["member"]], "fz": -1.0});
        run(&env, "archbuilder.load.create", load);
    }
    assert_eq!(spatial::objects(&env.snapshot(), types::LOAD_CASE).len(), 2);
}

#[test]
fn levels_keep_columns_piles_stay_under_their_cap_and_doubles_warn() {
    let env = Env::new();
    let levels = spatial::objects(&env.snapshot(), LEVEL);
    let upper = levels
        .iter()
        .find(|l| {
            let at = types::meters(&l.values, types::level::ELEVATION);
            at.is_some_and(|e| (e - 3.0).abs() < 1.0e-9)
        })
        .unwrap()
        .id
        .to_string();
    let at = json!({"at": [0.0, 0.0], "top_level": upper});
    let first = run(&env, "archbuilder.column.create", at.clone())["member"].clone();
    let dump = env.dump();
    let below = json!({"level": upper, "elevation": -2.0});
    assert!(env.run("archbuilder.level.set_elevation", below).is_err());
    assert_eq!(env.dump(), dump);
    let cap = json!({"at": [9.0, 0.0], "width": 1.0, "length": 1.0,
        "piles_x": 3, "piles_y": 3, "spacing": 1.0});
    let refused = env.run("archbuilder.pile_cap.create", cap);
    assert_eq!(refused.unwrap_err().code(), "ab.model.piles_outside_cap");
    // A second column is not placed on the first; a copy left in place is listed.
    let refused = env.run("archbuilder.column.create", at);
    assert_eq!(refused.unwrap_err().code(), "ab.model.column_exists");
    let copy = json!({"objects": [first], "displacement": [0.0, 0.0]});
    run(&env, "archbuilder.modify.copy", copy);
    let listed = archbuilder_model::validate::register(&env.snapshot());
    assert!(
        listed
            .iter()
            .any(|w| w.error.code() == "ab.model.element_overlap"),
        "no overlap listed"
    );
}

#[test]
fn column_and_bending_schedules_list_sections_lengths_and_masses() {
    let env = Env::new();
    let made = run(
        &env,
        "archbuilder.column.create",
        json!({"at": [0.0, 0.0], "section": "300x300"}),
    );
    run(
        &env,
        "archbuilder.rebar.cage",
        json!({"hosts": [made["member"]]}),
    );
    for (name, category) in [("K", "structural_columns"), ("D", "rebar")] {
        run(
            &env,
            "archbuilder.schedule.create",
            json!({"name": name, "category": category}),
        );
    }
    let csv = |name: &str| {
        use archbuilder_model::schedule as sched;
        let s = env.snapshot();
        let found = spatial::objects(&s, archbuilder_model::types::SCHEDULE)
            .iter()
            .map(|o| sched::Schedule::of(o))
            .find(|x| x.name == name)
            .unwrap();
        let units = archbuilder_model::units::UnitSettings::default();
        sched::csv(&sched::table(&s, &found).unwrap(), &units, "en")
    };
    // 0.3 x 0.3 x 3 m of concrete.
    let columns = csv("K");
    assert!(
        columns.contains("300x300") && columns.contains("675"),
        "{columns}"
    );
    let bending = csv("D");
    assert!(
        bending.lines().count() >= 3 && bending.contains('8'),
        "{bending}"
    );
}

#[test]
fn steel_connections_follow_their_member_and_are_copied_with_it() {
    let env = Env::new();
    let beam = json!({"start": [0.0, 0.0], "end": [6.0, 0.0], "section": "IPE300"});
    let beam = id(&run(&env, "archbuilder.beam.create", beam)["member"]);
    let hosts = json!({"hosts": [beam.to_string()]});
    let made = run(&env, "archbuilder.connection.end_plate", hosts.clone());
    // A plate and six bolts.
    assert_eq!(body(&env, id(&made["members"][0])).solids.len(), 7);
    let fin = run(
        &env,
        "archbuilder.connection.fin_plate",
        json!({"hosts": [beam.to_string()], "at_end": "end"}),
    );
    assert_eq!(body(&env, id(&fin["members"][0])).solids.len(), 4);
    let copy = run(
        &env,
        "archbuilder.modify.copy",
        json!({"objects": [beam.to_string()], "displacement": [0.0, 3.0]}),
    );
    assert_eq!(spatial::objects(&env.snapshot(), CONNECTION).len(), 6);
    let concrete = run(&env, "archbuilder.column.create", json!({"at": [9.0, 0.0]}));
    let concrete = json!({"hosts": [concrete["member"]]});
    for bad in [concrete, hosts] {
        let refused = env.run("archbuilder.connection.base_plate", bad.clone());
        assert!(refused.is_err(), "{bad}");
    }
    let thin = json!({"hosts": [id(&copy["created"][0]).to_string()], "thickness": 0.0});
    assert!(env.run("archbuilder.connection.end_plate", thin).is_err());
    // A member takes its connections with it.
    let delete = Invocation {
        selection: vec![beam],
        ..Invocation::new("archbuilder.object.delete", json!({}))
    };
    Invoker::new(&env.registry)
        .invoke(&env.document, &env.session, delete)
        .unwrap();
    assert_eq!(spatial::objects(&env.snapshot(), CONNECTION).len(), 3);
}

#[test]
fn structure_survives_rotate_mirror_array_storey_delete_and_undo() {
    let env = Env::new();
    let column = json!({"at": [2.0, 1.0], "section": "HEB200"});
    let column = id(&run(&env, "archbuilder.column.create", column)["member"]);
    let beam = json!({"start": [2.0, 1.0], "end": [7.0, 1.0], "section": "IPE300"});
    let beam = id(&run(&env, "archbuilder.beam.create", beam)["member"]);
    let hosts = json!({"hosts": [column.to_string()]});
    run(&env, "archbuilder.connection.base_plate", hosts);
    let footing = run(&env, "archbuilder.footing.under_columns", json!({}));
    let footing = id(&footing["members"][0]);
    let truss = json!({"start": [0.0, 8.0], "end": [12.0, 8.0]});
    let truss = id(&run(&env, "archbuilder.truss.create", truss)["member"]);
    let all = json!([
        column.to_string(),
        beam.to_string(),
        footing.to_string(),
        truss.to_string()
    ]);
    let dump = env.dump();
    let steps = [
        (
            "archbuilder.modify.rotate",
            json!({"objects": all, "base": [0.0, 0.0], "angle": "90 deg"}),
        ),
        (
            "archbuilder.modify.mirror",
            json!({"objects": all, "axis": [[0.0, 0.0], [0.0, 1.0]], "keep": true}),
        ),
        (
            "archbuilder.modify.array",
            json!({"objects": all, "count": 3, "displacement": [0.0, 20.0]}),
        ),
    ];
    for (command, params) in steps {
        run(&env, command, params);
        let s = env.snapshot();
        for key in structural::KINDS {
            for object in spatial::objects(&s, key) {
                assert!(structural::body(&s, &object).is_some(), "{command}: {key}");
            }
        }
        assert!(env.document.undo().wait().unwrap().value);
        assert_eq!(env.dump(), dump, "{command}");
    }
    // Deleting the storey takes its structure or is refused; either way undo restores.
    let storey = spatial::lowest_storey(&env.snapshot()).unwrap().id;
    let params = json!({"storey": storey.to_string()});
    if env.run("archbuilder.storey.delete", params).is_ok() {
        for key in structural::KINDS {
            assert!(spatial::children(&env.snapshot(), key, storey).is_empty());
        }
        assert!(env.document.undo().wait().unwrap().value);
    }
    assert_eq!(env.dump(), dump);
}

#[test]
fn structure_is_grouped_placed_captured_and_separated() {
    let env = Env::new();
    let column = json!({"at": [2.0, 1.0], "section": "HEB200"});
    let column = id(&run(&env, "archbuilder.column.create", column)["member"]);
    let hosts = json!({"hosts": [column.to_string()]});
    run(&env, "archbuilder.connection.base_plate", hosts.clone());
    let concrete = json!({"at": [8.0, 1.0]});
    let concrete = id(&run(&env, "archbuilder.column.create", concrete)["member"]);
    let hosts = json!({"hosts": [concrete.to_string()]});
    run(&env, "archbuilder.rebar.cage", hosts);
    let footing = run(&env, "archbuilder.footing.under_columns", json!({}));
    let footing = id(&footing["members"][0]);
    let truss = json!({"start": [0.0, 8.0], "end": [12.0, 8.0]});
    let truss = id(&run(&env, "archbuilder.truss.create", truss)["member"]);
    let count = |env: &Env| {
        structural::KINDS
            .map(|key| spatial::objects(&env.snapshot(), key).len())
            .to_vec()
    };
    let before = count(&env);
    // A column brings its plate or bars, a footing its column.
    let ids = json!({"ids": [footing.to_string(), column.to_string(), concrete.to_string(),
        truss.to_string()]});
    let group = run(&env, "archbuilder.group.create", ids);
    assert_eq!(group["members"], 7);
    assert_eq!(count(&env), before);
    let grouped = env.dump();
    let storey = spatial::lowest_storey(&env.snapshot()).unwrap().id;
    let place = json!({"group": group["group"], "storey": storey.to_string(),
        "origin": [20.0, 0.0], "rotation": std::f64::consts::FRAC_PI_2, "mirror": true});
    run(&env, "archbuilder.group.place", place);
    let after = count(&env);
    // The footing left unchosen is not repeated.
    assert_eq!(
        after.iter().sum::<usize>(),
        before.iter().sum::<usize>() + 7,
        "{after:?}"
    );
    let s = env.snapshot();
    for key in structural::KINDS {
        for object in spatial::objects(&s, key) {
            assert!(structural::body(&s, &object).is_some(), "{key}");
        }
    }
    assert!(env.document.undo().wait().unwrap().value);
    assert_eq!(env.dump(), grouped);

    // An instance is edited, captured into the definition and separated.
    let place = json!({"group": group["group"], "storey": storey.to_string(),
        "origin": [20.0, 0.0]});
    let placed = run(&env, "archbuilder.group.place", place);
    let instance = placed["instance"].clone();
    let copy = spatial::objects(&env.snapshot(), COLUMN)
        .into_iter()
        .find(|c| c.id != column && body(&env, c.id).section.name == "HEB200")
        .unwrap()
        .id;
    let moved = json!({"objects": [copy.to_string()], "displacement": [0.0, 1.0]});
    run(&env, "archbuilder.modify.move", moved);
    run(
        &env,
        "archbuilder.group.edit",
        json!({"instance": instance}),
    );
    run(
        &env,
        "archbuilder.group.separate",
        json!({"instance": instance}),
    );
    let s = env.snapshot();
    for key in structural::KINDS {
        for object in spatial::objects(&s, key) {
            assert!(structural::body(&s, &object).is_some(), "{key}");
        }
    }
    assert_eq!(
        count(&env).iter().sum::<usize>(),
        before.iter().sum::<usize>() + 7
    );

    // A demolished member leaves the analytical model.
    let members = |env: &Env| analytical::model(&env.snapshot()).members.len();
    let standing = members(&env);
    run(&env, "archbuilder.phase.create", json!({}));
    let demolish = json!({"elements": [column.to_string()]});
    run(&env, "archbuilder.element.demolish", demolish);
    assert!(members(&env) < standing, "{standing}");
}

fn post(env: &Env, at: [f64; 2]) -> ObjectId {
    id(&run(
        env,
        "archbuilder.column.create",
        json!({"at": at, "section": "30x40", "height": 4.0, "rotation": "20"}),
    )["member"])
}

#[test]
fn a_leaning_column_keeps_its_height() {
    let env = Env::new();
    let column = post(&env, [2.0, 0.0]);
    let dump = env.dump();
    run(
        &env,
        "archbuilder.column.lean",
        json!({"columns": [column.to_string()], "top": [5.0, 0.0]}),
    );
    let b = body(&env, column);
    // 3 m over 4 m: an axis of 5 m between two level ends.
    close(b.length, 5.0);
    close(b.z.0, 0.0);
    close(b.z.1, 4.0);
    close(b.volume, 0.3 * 0.4 * 5.0);
    close(b.solids[0].volume(), b.volume);
    let level_corners = |z: f64| {
        let v = b.solids[0].vertices();
        v.iter().filter(|p| (p.z - z).abs() < 1e-9).count()
    };
    assert_eq!((level_corners(0.0), level_corners(4.0)), (4, 4));
    // It turns, mirrors and goes to the clipboard with its lean and its height.
    run(
        &env,
        "archbuilder.modify.rotate",
        json!({"objects": [column.to_string()], "base": [2.0, 0.0], "angle": "90"}),
    );
    let column_of = |id: ObjectId| {
        Column::from_values(&spatial::get(&env.snapshot(), id).unwrap().values).unwrap()
    };
    let lean = column_of(column).lean;
    close(lean[0], 0.0);
    close(lean[1], 3.0);
    assert!(env.document.undo().wait().unwrap().value);
    // Leaning too far is refused; upright again is the record it was.
    assert!(
        env.run(
            "archbuilder.column.lean",
            json!({"columns": [column.to_string()], "by": [9.0, 0.0]})
        )
        .is_err()
    );
    run(
        &env,
        "archbuilder.column.lean",
        json!({"columns": [column.to_string()], "by": [0.0, 0.0]}),
    );
    assert_eq!(env.dump(), dump);
}

#[test]
fn a_bent_beam_follows_its_arc() {
    let env = Env::new();
    // A half circle of 8 m: the chain of chords is a little shorter than the arc.
    let beam = id(&run(
        &env,
        "archbuilder.beam.create",
        json!({"start": [20.0, 0.0], "end": [28.0, 0.0], "z": 3.0, "section": "30x50"}),
    )["member"]);
    let bend = |params: Json| {
        let mut p = params;
        p["beams"] = json!([beam.to_string()]);
        env.run("archbuilder.beam.bend", p)
    };
    bend(json!({"through": [24.0, 4.0]})).unwrap();
    let b = body(&env, beam);
    let arc = std::f64::consts::PI * 4.0;
    assert!(b.length < arc && b.length > arc * 0.99, "{}", b.length);
    close(b.solids[0].volume(), b.volume);
    close(b.z.1, 3.0);
    // It rises to the left of its direction, as it was clicked.
    let top = b.outlines[0].iter().map(|p| p[1]).fold(f64::MIN, f64::max);
    assert!((top - 4.15).abs() < 0.02, "{top}");
    // A column at its end takes the length to its face; the frame has the chords of the arc.
    let before = b.length;
    let end = post(&env, [20.0, 0.0]);
    assert!(body(&env, beam).length < before - 0.1);
    let model = analytical::model(&env.snapshot());
    assert!(model.members.iter().filter(|m| m.source == beam).count() > 8);
    assert!(model.floating.iter().filter(|f| f.1 == beam).count() <= 1);
    assert!(spatial::get(&env.snapshot(), end).is_some());
    assert!(env.document.undo().wait().unwrap().value);
    // Mirrored, it bends to the other side of its line.
    run(
        &env,
        "archbuilder.modify.mirror",
        json!({"objects": [beam.to_string()], "axis": [[0.0, 0.0], [1.0, 0.0]], "keep": false}),
    );
    let low = body(&env, beam).outlines[0]
        .iter()
        .map(|p| p[1])
        .fold(f64::MAX, f64::min);
    assert!((low + 4.15).abs() < 0.02, "{low}");
    // A bend is a property; more than a half circle or a fold in the section is refused.
    run(
        &env,
        "archbuilder.property.set",
        json!({"objects": [beam.to_string()], "field": "bend", "value": 1.0}),
    );
    assert!(bend(json!({"rise": 5.0})).is_err());
    assert!(bend(json!({"through": [24.0, 1.0], "rise": 1.0})).is_err());
    // An I section bent and sloped is still a closed solid.
    run(
        &env,
        "archbuilder.property.set",
        json!({"objects": [beam.to_string()], "field": "section", "value": "IPE300"}),
    );
    run(
        &env,
        "archbuilder.property.set",
        json!({"objects": [beam.to_string()], "field": "end_z", "value": 5.0}),
    );
    let share = |b: &structural::Body| b.solids[0].volume() / b.volume;
    let bent = share(&body(&env, beam));
    bend(json!({"rise": 0.0})).unwrap();
    let straight = body(&env, beam);
    assert!(straight.path.is_empty());
    let straight = share(&straight);
    assert!((bent - straight).abs() < 0.01, "{bent} {straight}");
}

#[test]
fn hooks_spirals_and_footing_meshes_make_a_bending_schedule() {
    use archbuilder_model::schedule as sched;
    let env = Env::new();
    let beam = json!({"start": [0.0, 0.0], "end": [5.0, 0.0], "section": "300x500"});
    let beam = run(&env, "archbuilder.beam.create", beam)["member"].clone();
    let made = run(
        &env,
        "archbuilder.rebar.cage",
        json!({"hosts": [beam], "hook": "hook_90"}),
    );
    let bars = |set| {
        let s = env.snapshot();
        rebar::bars(&s, &spatial::get(&s, set).unwrap())
    };
    // Two legs of twelve diameters, less a bend of two diameters each.
    let long = bars(id(&made["members"][0]));
    close(long[0].length, 4.924 + 2.0 * (0.192 - 0.032));
    assert_eq!((long[0].path.len(), long[0].bend.code), (4, "21"));
    let column = json!({"at": [9.0, 0.0], "section": "D400"});
    let column = run(&env, "archbuilder.column.create", column)["member"].clone();
    let made = run(
        &env,
        "archbuilder.rebar.cage",
        json!({"hosts": [column], "spiral": true, "extension": 0.8}),
    );
    let spiral = bars(id(&made["members"][1]));
    assert_eq!((spiral.len(), spiral[0].bend.code), (1, "77"));
    // A turn is 1 m around; the column is 3 m high with 0.1 m turns at its ends.
    assert!(
        spiral[0].length > 15.0 && spiral[0].length < 35.0,
        "{}",
        spiral[0].length
    );
    let pad = run(
        &env,
        "archbuilder.footing.create",
        json!({"at": [20.0, 0.0], "width": 2.0, "length": 2.0, "thickness": 0.5}),
    )["members"][0]
        .clone();
    let made = run(
        &env,
        "archbuilder.rebar.area",
        json!({"hosts": [pad], "hook": "hook_180"}),
    );
    let mesh = bars(id(&made["members"][0]));
    assert_eq!((mesh.len(), mesh[0].path.len()), (20, 6));

    let table = |s: &arc_doc::Snapshot| {
        sched::table(s, &sched::Schedule::new("B", sched::Category::BarList)).unwrap()
    };
    let s = env.snapshot();
    let t = table(&s);
    let at = |key: &str| t.columns.iter().position(|c| c.key == key).unwrap();
    let codes: Vec<String> = t
        .rows
        .iter()
        .map(|r| r.cells[at("shape_code")].display())
        .collect();
    for code in ["21", "51", "00", "77", "99"] {
        assert!(codes.iter().any(|c| c == code), "{code}: {codes:?}");
    }
    let total: usize = spatial::objects(&s, REBAR)
        .iter()
        .map(|o| rebar::bars(&s, o).len())
        .sum();
    #[allow(clippy::cast_precision_loss, reason = "a small count")]
    let total = total as f64;
    assert_eq!(t.total.sums[at("bars")], Some(total));
    assert!(matches!(&t.rows[0].cells[at("shape")], sched::Cell::Shape(p) if p.len() > 1));
}

#[test]
fn the_connection_library_puts_its_plates_where_the_member_is() {
    use archbuilder_model::connection::parts;
    let env = Env::new();
    let beam = json!({"start": [0.0, 0.0], "end": [6.0, 0.0], "section": "IPE300"});
    let beam = run(&env, "archbuilder.beam.create", beam)["member"].clone();
    let column = json!({"at": [20.0, 0.0], "section": "HEB200"});
    let column = run(&env, "archbuilder.column.create", column)["member"].clone();
    let place = |kind: &str, params: serde_json::Value| {
        let made = run(&env, &format!("archbuilder.connection.{kind}"), params);
        let s = env.snapshot();
        let of = |m| parts(&s, &spatial::get(&s, id(m)).unwrap()).unwrap();
        let list: Vec<_> = made["members"].as_array().unwrap().iter().map(of).collect();
        list
    };
    let axis = body(&env, id(&beam)).frame.0.z;
    // Kind, plates and bolts of one connection.
    for (kind, plates, bolts) in [
        ("angle_cleat", 4, 9),
        ("haunch", 3, 8),
        ("splice", 4, 30),
        ("gusset", 1, 4),
        ("stiffener", 2, 0),
    ] {
        let made = place(kind, json!({"hosts": [beam], "weld": 0.005}));
        for p in &made {
            assert_eq!((p.plates.len(), p.bolts.len()), (plates, bolts), "{kind}");
            for solid in p.plates.iter().flat_map(|b| &b.solids) {
                assert!(solid.volume() > 1.0e-5, "{kind}: {}", solid.volume());
            }
        }
        // The end at x = 6 has its parts there.
        let last = made.last().unwrap().plates[0].solids[0].bounding_box();
        assert!(last.max().x > 5.7 && last.max().x < 6.3, "{kind}: {last:?}");
        if kind == "haunch" {
            // The haunch hangs under the beam and ends where it says.
            let web = made[0].plates[1].solids[0].bounding_box();
            assert!(web.max().z < axis - 0.14 && web.min().z < axis - 0.3);
            assert!((web.max().x - 0.36).abs() < 0.03, "{web:?}");
        }
    }
    let far = json!({"hosts": [beam], "at_end": "start", "reach": 2.0});
    let far = place("stiffener", far);
    let there = far[0].plates[0].solids[0].bounding_box();
    assert!((there.min().x - 2.0).abs() < 0.02, "{there:?}");
    let cap = place("cap_plate", json!({"hosts": [column]}));
    let top = body(&env, id(&column)).z.1;
    let plate = cap[0].plates[0].solids[0].bounding_box();
    assert!((plate.min().z - top).abs() < 1.0e-6, "{plate:?} {top}");
    let refused = env.run("archbuilder.connection.gusset", json!({"hosts": [column]}));
    assert!(refused.is_err());

    let s = env.snapshot();
    let schedule = archbuilder_model::schedule::Schedule::new(
        "C",
        archbuilder_model::schedule::Category::Connections,
    );
    let t = archbuilder_model::schedule::table(&s, &schedule).unwrap();
    assert_eq!(t.rows.len(), 11);
    assert!(t.rows.iter().all(|r| r.cells.len() == 8));
}

#[test]
fn an_end_of_a_member_moves_and_the_other_stays() {
    let env = Env::new();
    let column = run(
        &env,
        "archbuilder.column.create",
        json!({"at": [0.0, 0.0], "section": "300x300", "height": 3.0}),
    )["member"]
        .clone();
    let span = |env: &Env| {
        let s = env.snapshot();
        let object = spatial::get(&s, id(&column)).unwrap();
        let c = Column::from_values(&object.values).unwrap();
        c.span(&s, 0.0).unwrap()
    };
    let end = "archbuilder.member.move_end";
    run(&env, end, json!({"member": column, "end": "end", "z": 4.0}));
    assert_eq!(span(&env), (0.0, 4.0));
    run(
        &env,
        end,
        json!({"member": column, "end": "start", "z": -0.5}),
    );
    let (base, top) = span(&env);
    close(base, -0.5);
    close(top, 4.0);
    // The base does not pass the top, and a column has no end in plan.
    for params in [
        json!({"member": column, "end": "start", "z": 4.5}),
        json!({"member": column, "end": "end", "to": [1.0, 0.0]}),
        json!({"member": column, "end": "middle", "z": 2.0}),
    ] {
        assert!(env.run(end, params).is_err());
    }
    let beam = run(
        &env,
        "archbuilder.beam.create",
        json!({"start": [0.0, 5.0], "end": [4.0, 5.0], "section": "300x500"}),
    )["member"]
        .clone();
    let before = beam_of(&env, id(&beam));
    run(
        &env,
        end,
        json!({"member": beam, "end": "end", "to": [6.0, 5.0], "z": 5.0}),
    );
    let after = beam_of(&env, id(&beam));
    assert_eq!((after.start, after.end), (before.start, [6.0, 5.0]));
    close(after.start_z, before.start_z);
    close(after.end_z, 5.0);
    assert!(
        env.run(
            end,
            json!({"member": beam, "end": "start", "to": [6.0, 5.0]})
        )
        .is_err()
    );
}

#[test]
fn the_setting_out_puts_alike_columns_together_and_says_how_the_grid_divides_them() {
    use archbuilder_model::column_details::table;
    let env = Env::new();
    grids(&env);
    let texts = |env: &Env| -> Vec<String> {
        table(&env.snapshot(), 0.0, "en")
            .texts
            .into_iter()
            .map(|(_, _, text, _)| text)
            .collect()
    };
    // Without a column there is the title only.
    assert_eq!(texts(&env).len(), 1);
    // Two columns 5 cm off the axis to the right, and one on its axis.
    let mut made = Vec::new();
    for at in [[0.05, 0.0], [5.05, 0.0], [10.0, 6.0]] {
        made.push(
            run(
                &env,
                "archbuilder.column.create",
                json!({"at": at, "section": "300x600"}),
            )["member"]
                .clone(),
        );
    }
    let now = texts(&env);
    let has = |list: &[String], what: &str| list.iter().filter(|t| t.as_str() == what).count();
    assert_eq!(has(&now, "1-A, 2-A"), 1, "{now:?}");
    assert_eq!(has(&now, "3-B"), 1, "{now:?}");
    // 10 and 20 cm on either side of the axis; 15 and 15 for the one on it.
    assert_eq!((has(&now, "10"), has(&now, "20")), (1, 1), "{now:?}");
    assert_eq!((has(&now, "15"), has(&now, "30")), (2, 4), "{now:?}");
    // Bars in one of the two make them different; they are named with their ties.
    run(
        &env,
        "archbuilder.rebar.cage",
        json!({"hosts": [made[0]], "count_x": 3, "count_y": 3}),
    );
    let now = texts(&env);
    assert_eq!((has(&now, "1-A"), has(&now, "2-A")), (1, 1), "{now:?}");
    assert!(now.iter().any(|t| t.starts_with("8ø")), "{now:?}");
    let drawn = table(&env.snapshot(), 120.0, "tr");
    assert!(drawn.width <= 120.0 && drawn.height > 0.0);
    for (points, _) in &drawn.lines {
        for p in points {
            assert!((-1.0e-6..=drawn.width + 1.0e-6).contains(&p[0]));
            assert!((-drawn.height - 1.0e-6..=0.0).contains(&p[1]));
        }
    }
}

#[test]
fn a_beam_with_a_kink_carries_its_section_and_its_bars_around_the_corner() {
    let env = Env::new();
    let beam = run(
        &env,
        "archbuilder.beam.create",
        json!({"start": [0.0, 0.0], "end": [6.0, 0.0], "section": "300x500"}),
    )["member"]
        .clone();
    let level = body(&env, id(&beam));
    let crank = "archbuilder.beam.crank";
    run(
        &env,
        crank,
        json!({"beams": [beam], "at": [3.0, 0.2], "up": 1.5}),
    );
    let bent = body(&env, id(&beam));
    let two = 2.0 * 3.0_f64.hypot(1.5);
    assert!((bent.length - two).abs() < 0.3, "{} {two}", bent.length);
    assert!(bent.z.1 > level.z.1 + 1.0 && bent.solids.len() == 1);
    close(bent.solids[0].volume(), bent.volume);
    // The bars turn with it, and the ties stand square to the part they are in.
    let made = run(&env, "archbuilder.rebar.cage", json!({"hosts": [beam]}));
    let s = env.snapshot();
    let sets = made["members"].as_array().unwrap();
    let long = rebar::bars(&s, &spatial::get(&s, id(&sets[0])).unwrap());
    assert!(
        long.iter()
            .all(|b| b.path.len() == 3 && b.bend.code == "99")
    );
    let ties = rebar::bars(&s, &spatial::get(&s, id(&sets[1])).unwrap());
    let inside = bent.solids[0].bounding_box();
    for p in long.iter().chain(&ties).flat_map(|b| &b.path) {
        assert!(p.z > inside.min().z && p.z < inside.max().z);
    }
    // Mirrored in plan it keeps its height; a kink to the side changes sides.
    run(
        &env,
        crank,
        json!({"beams": [beam], "at": [3.0, 0.0], "up": 0.0, "side": 1.0}),
    );
    assert_eq!(beam_of(&env, id(&beam)).kinks.len(), 1);
    run(
        &env,
        "archbuilder.modify.mirror",
        json!({"objects": [beam], "axis": [[0.0, 0.0], [1.0, 0.0]], "keep": false}),
    );
    close(beam_of(&env, id(&beam)).kinks[0].side, -1.0);
    // Two kinks a hand apart on a steep peak would fold the section over; the end is no place for
    // one.
    run(
        &env,
        crank,
        json!({"beams": [beam], "at": [3.0, 0.0], "up": 3.0}),
    );
    for at in [[3.1, 0.0], [6.0, 0.0]] {
        assert!(
            env.run(crank, json!({"beams": [beam], "at": at, "up": 3.0}))
                .is_err()
        );
    }
    run(&env, crank, json!({"beams": [beam], "remove": true}));
    close(body(&env, id(&beam)).volume, level.volume);
}

#[test]
fn the_check_names_missing_bars_and_what_the_forces_need() {
    let env = Env::new();
    let mut columns = Vec::new();
    for x in [0.0, 6.0] {
        columns.push(
            run(
                &env,
                "archbuilder.column.create",
                json!({"at": [x, 0.0], "section": "300x300", "height": 3.0}),
            )["member"]
                .clone(),
        );
    }
    let beam = run(
        &env,
        "archbuilder.beam.create",
        json!({"start": [0.0, 0.0], "end": [6.0, 0.0], "section": "300x500",
               "start_z": 3.0, "end_z": 3.0}),
    )["member"]
        .clone();
    let check = "archbuilder.rebar.check";
    let row = |report: &Json, element: &Json, place: &str| -> Json {
        report["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["element"] == *element && r["place"] == place)
            .unwrap()
            .clone()
    };
    let report = run(&env, check, json!({}));
    assert_eq!(report["forces"], false);
    assert_eq!(row(&report, &beam, "bottom")["verdict"], "missing");
    run(
        &env,
        "archbuilder.rebar.cage",
        json!({"hosts": [beam, columns[0], columns[1]]}),
    );
    let report = run(&env, check, json!({}));
    // Three bars of 16 mm at the underside.
    let bottom = row(&report, &beam, "bottom");
    close(bottom["given"].as_f64().unwrap(), 3.0 * 2.010_619_298);
    assert_eq!(bottom["verdict"], "enough", "{bottom}");
    assert!(bottom["needed"].is_null());
    // A heavy load asks for more than there is.
    run(
        &env,
        "archbuilder.load.create",
        json!({"hosts": [beam], "fz": -80.0e3, "kind": "line", "category": "dead"}),
    );
    let report = run(&env, check, json!({}));
    assert_eq!(report["forces"], true);
    let bottom = row(&report, &beam, "bottom");
    assert_eq!(bottom["verdict"], "forces", "{bottom}");
    let needed = bottom["needed"].as_f64().unwrap();
    assert!((8.0..40.0).contains(&needed), "{bottom}");
    // A thin base slides.
    let wall = run(
        &env,
        "archbuilder.retaining_wall.create",
        json!({"points": [[0.0, 10.0], [5.0, 10.0]], "height": 3.0, "width": 1.0, "toe": 0.2}),
    );
    let report = run(&env, check, json!({}));
    assert_eq!(report["walls"][0]["stands"], false, "{wall}");
}
