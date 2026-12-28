//! The site: terrain from points and files, pads with exact cut and fill, property lines, and
//! their editing, copying, drawing and undo.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::{Cancel, ObjectId};
use arc_command::roots::Roots;
use arc_command::{Invocation, Invoker, Permission, Session, Surface};
use archbuilder_model::plan::{self, Filter};
use archbuilder_model::spatial;
use archbuilder_model::topo::{self, Terrain};
use archbuilder_model::types::{PAD, PLAN_VIEW, PROPERTY_LINE, TERRAIN};
use common::Env;
use serde_json::{Value as Json, json};

fn id(value: &Json) -> ObjectId {
    value.as_str().unwrap().parse().unwrap()
}

/// A 20 by 20 m plane rising 0.1 m per meter along x, from 0 to 2 m.
fn slope(env: &Env) -> ObjectId {
    let made = env
        .run(
            "archbuilder.terrain.create",
            json!({"points": [[0, 0, 0], [20, 0, 2], [20, 20, 2], [0, 20, 0], [10, 10, 1]]}),
        )
        .unwrap();
    id(&made.value["element"])
}

fn volume(env: &Env, terrain: ObjectId) -> f64 {
    let s = env.snapshot();
    let object = spatial::get(&s, terrain).unwrap();
    topo::solid(&s, &object).unwrap().volume()
}

#[test]
fn a_pad_cuts_and_fills_the_analytic_volume() {
    let env = Env::new();
    let terrain = slope(&env);
    // The base is 3 m below the lowest point: 20 x 20 x (3 + mean height 1).
    assert!((volume(&env, terrain) - 1600.0).abs() < 1e-6);
    env.run(
        "archbuilder.pad.create",
        json!({"points": [[5, 5], [15, 5], [15, 15], [5, 15]], "elevation": 1.0}),
    )
    .unwrap();
    let report = env.run("archbuilder.site.earthwork", json!({})).unwrap();
    // Above 1 m between x = 10 and 15: a wedge of 0.1 * 5^2 / 2 per meter of width.
    for key in ["cut", "fill"] {
        assert!(
            (report.value[key].as_f64().unwrap() - 12.5).abs() < 1e-6,
            "{key}"
        );
    }
    assert!((report.value["pads"][0]["area"].as_f64().unwrap() - 100.0).abs() < 1e-6);
    // Equal cut and fill leave the volume of the solid as it was.
    assert!((volume(&env, terrain) - 1600.0).abs() < 1e-6);
    let s = env.snapshot();
    let object = spatial::get(&s, terrain).unwrap();
    let graded = topo::graded(&s, &object).unwrap();
    let lines = topo::contours(&graded.pieces, 0.5);
    assert!(lines.iter().any(|c| (c.z - 0.5).abs() < 1e-9));
    // No contour crosses the level pad.
    assert!(lines.iter().all(|c| {
        let middle = [
            (c.ends[0][0] + c.ends[1][0]) / 2.0,
            (c.ends[0][1] + c.ends[1][1]) / 2.0,
        ];
        !(middle[0] > 5.01 && middle[0] < 14.99 && middle[1] > 5.01 && middle[1] < 14.99)
    }));
}

#[test]
fn the_site_is_drawn_in_the_lowest_plan_and_edited_copied_and_undone() {
    let env = Env::new();
    env.run(
        "archbuilder.wall.create",
        json!({"start": [1.0, 1.0], "end": [5.0, 1.0]}),
    )
    .unwrap();
    let terrain = slope(&env);
    let line = env
        .run(
            "archbuilder.property_line.create",
            json!({"courses": [
                {"bearing": 90, "distance": 30}, {"bearing": 0, "distance": 20},
                {"bearing": 270, "distance": 30}, {"bearing": 180, "distance": 20}
            ]}),
        )
        .unwrap();
    assert!((line.value["area"].as_f64().unwrap() - 600.0).abs() < 1e-6);
    assert!(line.value["closure"].as_f64().unwrap() < 1e-6);
    let open = env
        .run(
            "archbuilder.property_line.create",
            json!({"courses": [{"bearing": 0, "distance": 10}, {"bearing": 90, "distance": 10}]}),
        )
        .unwrap();
    assert!(open.value["area"].is_null());

    let s = env.snapshot();
    let wall = spatial::objects(&s, archbuilder_model::types::WALL)[0].clone();
    let storey = wall.header.owner.unwrap();
    let view = spatial::children(&s, PLAN_VIEW, storey)[0].clone();
    let built = plan::build(&s, &view, &Filter::default(), &Cancel::new()).unwrap();
    assert!(!built.geometry.primitives_of(terrain).is_empty());
    assert!(
        !built
            .geometry
            .primitives_of(id(&line.value["element"]))
            .is_empty()
    );

    let before = env.dump();
    env.run(
        "archbuilder.terrain.edit_points",
        json!({"terrain": terrain.to_string(), "add": [[25, 10, 3]],
               "move": [{"index": 4, "to": [10, 10, 2]}], "delete": [0]}),
    )
    .unwrap();
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);

    env.run(
        "archbuilder.modify.move",
        json!({"objects": [terrain.to_string()], "displacement": [3, 4]}),
    )
    .unwrap();
    let s = env.snapshot();
    let moved = Terrain::from_values(&spatial::get(&s, terrain).unwrap().values).unwrap();
    assert!(moved.points.contains(&[3.0, 4.0, 0.0]));
    env.run(
        "archbuilder.modify.copy",
        json!({"objects": [terrain.to_string()], "displacement": [40, 0]}),
    )
    .unwrap();
    assert_eq!(spatial::objects(&env.snapshot(), TERRAIN).len(), 2);
}

#[test]
fn bad_input_changes_nothing() {
    let env = Env::new();
    let before = env.dump();
    for (command, params, code) in [
        (
            "archbuilder.terrain.create",
            json!({"points": [[0, 0], [1, 1], [2, 2]]}),
            "ab.model.terrain_invalid",
        ),
        (
            "archbuilder.terrain.create",
            json!({"points": [[0, 0, 0], [4, 0, 0], [0, 4, 0], [4, 0, 1]]}),
            "ab.site.two_heights",
        ),
        (
            "archbuilder.pad.create",
            json!({"points": [[0, 0], [4, 4], [4, 0], [0, 4]]}),
            "ab.model.boundary_invalid",
        ),
        (
            "archbuilder.property_line.create",
            json!({"courses": [{"bearing": 0, "distance": -1}]}),
            "ab.cmd.value_invalid",
        ),
    ] {
        assert_eq!(
            env.run(command, params).unwrap_err().code(),
            code,
            "{command}"
        );
        assert_eq!(env.dump(), before);
    }
    assert!(spatial::objects(&env.snapshot(), PAD).is_empty());
    assert!(spatial::objects(&env.snapshot(), PROPERTY_LINE).is_empty());
}

#[test]
fn a_point_file_makes_a_terrain_and_names_its_bad_line() {
    let env = Env::new();
    let dir = std::env::temp_dir().join(format!("archbuilder-site-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let good = dir.join("points.csv");
    std::fs::write(&good, "x,y,z\n0,0,1\n10,0,2\n0,10,3\n\n10,10,2.5\n").unwrap();
    let bad = dir.join("bad.csv");
    std::fs::write(&bad, "0,0,1\n10,0\n").unwrap();
    let mut session = Session::new(
        Surface::Ui,
        [Permission::Read, Permission::Edit, Permission::FileRead],
    );
    session.roots = Roots::new([&dir], [&dir]).unwrap();
    let run = |path: &std::path::Path| {
        let params = json!({"path": path.to_str().unwrap()});
        Invoker::new(&env.registry).invoke(
            &env.document,
            &session,
            Invocation::new("archbuilder.terrain.import_points", params),
        )
    };
    let made = run(&good).unwrap();
    let s = env.snapshot();
    let terrain = spatial::get(&s, id(&made.value["element"])).unwrap();
    assert_eq!(
        Terrain::from_values(&terrain.values).unwrap().points.len(),
        4
    );
    let error = run(&bad).unwrap_err();
    assert_eq!(error.code(), "ab.cmd.point_file");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn regions_parking_and_setbacks_lie_on_the_site() {
    use archbuilder_model::site_region::{self, Region};
    use archbuilder_model::types::SITE_REGION;
    let env = Env::new();
    env.run(
        "archbuilder.wall.create",
        json!({"start": [2.0, 10.0], "end": [12.0, 10.0]}),
    )
    .unwrap();
    let terrain = slope(&env);
    let lawn = env
        .run(
            "archbuilder.site_region.create",
            json!({"points": [[0, 0], [10, 0], [10, 4], [0, 4]]}),
        )
        .unwrap();
    let parking = env
        .run(
            "archbuilder.parking.create",
            json!({"points": [[0, 14], [10, 14]], "accessible": 1}),
        )
        .unwrap();
    // 10 m: an accessible stall with its strip (3.7 m) and two more.
    assert_eq!(parking.value["stalls"], 3);
    let short = env.run(
        "archbuilder.parking.create",
        json!({"points": [[0, 0], [2, 0]]}),
    );
    assert_eq!(short.unwrap_err().code(), "ab.cmd.parking_short");

    let s = env.snapshot();
    let lawn = id(&lawn.value["element"]);
    let region = Region::from_values(&spatial::get(&s, lawn).unwrap().values).unwrap();
    let laid = site_region::laid(&site_region::ground(&s), &region.outline());
    let area: f64 = laid.iter().map(|p| topo::area(&p.points)).sum();
    assert!((area - 40.0).abs() < 1e-6);
    // It follows the slope of 0.1 m per meter.
    assert!(
        laid.iter()
            .all(|p| (p.plane.z([10.0, 2.0]) - 1.0).abs() < 1e-9)
    );

    // A mirrored row keeps its stalls on their side of the line.
    let row = id(&parking.value["elements"][0]);
    let before = Region::from_values(&spatial::get(&s, row).unwrap().values).unwrap();
    env.run(
        "archbuilder.modify.mirror",
        json!({"objects": [row.to_string()], "axis": [[20.0, 0.0], [20.0, 1.0]]}),
    )
    .unwrap();
    let s = env.snapshot();
    let other = spatial::objects(&s, SITE_REGION)
        .iter()
        .filter_map(|o| Region::from_values(&o.values))
        .find(|r| r.points[0][0] > 20.0)
        .unwrap();
    assert!(other.outline().iter().all(|p| p[1] > 13.99 && p[1] < 19.01));
    assert_eq!(other.stall_count(), before.stall_count());

    // The wall ends 2 m from the left side of the parcel, where 3 m have to stay free.
    let warned = |setback: &str| {
        let line = env.run(
            "archbuilder.property_line.create",
            json!({"points": [[0, 0], [20, 0], [20, 20], [0, 20]], "setback": setback}),
        )?;
        let s = env.snapshot();
        let line = spatial::get(&s, id(&line.value["element"])).unwrap();
        Ok::<_, arc_base::Error>(site_region::over_setback(&s, &line).len())
    };
    assert_eq!(warned("5; 3").unwrap(), 1);
    assert_eq!(warned("5; 3; 3; 1,5").unwrap(), 0);
    assert!(warned("five").is_err());

    let s = env.snapshot();
    let wall = spatial::objects(&s, archbuilder_model::types::WALL)[0].clone();
    let view = spatial::children(&s, PLAN_VIEW, wall.header.owner.unwrap())[0].clone();
    let built = plan::build(&s, &view, &Filter::default(), &Cancel::new()).unwrap();
    assert!(!built.geometry.primitives_of(lawn).is_empty());
    assert!(!built.geometry.primitives_of(row).is_empty());
    // The terrain rises from 0 to 2 m, over one main line: every line has its height.
    let heights: Vec<f64> = plan::service_labels(&s, &view)
        .iter()
        .filter(|t| t.source == terrain)
        .filter_map(|t| t.elevation)
        .collect();
    assert!(heights.contains(&1.0), "{heights:?}");
}
