//! Reinforcement where the host is long, curved or sloped, in retaining walls, and its tags.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_model::rebar::{self, Bar, Rebar};
use archbuilder_model::types::PLAN_VIEW;
use archbuilder_model::{annotation, spatial};
use common::Env;
use serde_json::{Value, json};

fn run(env: &Env, command: &str, params: Value) -> Value {
    env.run(command, params).unwrap().value
}

fn id(value: &Value) -> ObjectId {
    value.as_str().unwrap().parse().unwrap()
}

fn bars(env: &Env, set: &Value) -> Vec<Bar> {
    let s = env.snapshot();
    rebar::bars(&s, &spatial::get(&s, id(set)).unwrap())
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1.0e-6
}

#[test]
fn long_bars_are_made_of_pieces_that_overlap() {
    let env = Env::new();
    let beam = run(
        &env,
        "archbuilder.beam.create",
        json!({"start": [0.0, 0.0], "end": [20.0, 0.0], "section": "300x500"}),
    )["member"]
        .clone();
    let made = run(
        &env,
        "archbuilder.rebar.cage",
        json!({"hosts": [beam], "hook": "hook_90"}),
    );
    let set = &made["members"][0];
    let s = env.snapshot();
    let d = Rebar::from_values(&spatial::get(&s, id(set)).unwrap().values).unwrap();
    // 1.5 x 30 diameters of 16 mm in the C30/37 of the section, in whole centimeters; a weaker
    // concrete holds less.
    assert!(near(d.lap(30.0), 0.73), "{}", d.lap(30.0));
    assert!(near(d.lap(25.0), 0.82), "{}", d.lap(25.0));
    let long = bars(&env, set);
    let count = usize::try_from(2 * d.count_x + 2 * (d.count_y - 2)).unwrap();
    assert_eq!(long.len(), 2 * count);
    assert!(long.iter().all(|b| b.length <= 12.0 + 1.0e-6));
    // Two pieces hold the bar with its bends and one lap.
    let one = 19.924 + 2.0 * (0.192 - 0.032);
    assert!(near(long[0].length + long[1].length, one + 0.73));
    assert_eq!((long[0].bend.code, long[1].bend.code), ("11", "11"));
    // The next bar is lapped at the other end.
    assert!(near(long[0].length, 12.0) && near(long[2].length, 12.0));
    assert!(!near(long[0].path[2].x, long[2].path[1].x));

    let column = run(
        &env,
        "archbuilder.column.create",
        json!({"at": [30.0, 0.0], "section": "300x300"}),
    )["member"]
        .clone();
    let made = run(
        &env,
        "archbuilder.rebar.cage",
        json!({"hosts": [column], "starter": true, "grade": "B500C"}),
    );
    let set = spatial::get(&env.snapshot(), id(&made["members"][0])).unwrap();
    let d = Rebar::from_values(&set.values).unwrap();
    assert!(near(d.extension, d.lap(30.0)) && d.lap(30.0) > 0.8);
}

#[test]
fn bars_follow_a_curved_wall_a_slope_and_a_retaining_wall() {
    let env = Env::new();
    // A half circle of 3 m, turning left.
    let wall = run(
        &env,
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [6.0, 0.0], "bulge": 1.0, "thickness": 0.3,
               "height": 3.0}),
    )["wall"]
        .clone();
    let made = run(&env, "archbuilder.rebar.area", json!({"hosts": [wall]}));
    let radii: Vec<f64> = (0..2)
        .map(|k| {
            let all = bars(&env, &made["members"][k]);
            let level = all.iter().find(|b| b.bend.code == "67").unwrap();
            for p in &level.path {
                let r = (p.x - 3.0).hypot(p.y);
                assert!((r - level.bend.sizes[1].unwrap()).abs() < 1.0e-6, "{r}");
            }
            assert!(all.iter().any(|b| b.bend.code == "00"));
            level.bend.sizes[1].unwrap()
        })
        .collect();
    assert!(
        near((radii[0] - radii[1]).abs(), 0.3 - 2.0 * 0.035),
        "{radii:?}"
    );

    let made = run(
        &env,
        "archbuilder.retaining_wall.create",
        json!({"start": [0.0, 20.0], "end": [10.0, 20.0], "height": 4.0, "width": 2.4,
               "thickness": 0.4, "stem_top": 0.2, "stem_bottom": 0.4, "toe": 0.6}),
    );
    let sets = run(
        &env,
        "archbuilder.rebar.area",
        json!({"hosts": [made["members"][0]]}),
    );
    assert_eq!(sets["members"].as_array().unwrap().len(), 4);
    // The front stands upright at y = 20.6, the back leans from 20.2 to 20.4.
    let front = bars(&env, &sets["members"][2]);
    let back = bars(&env, &sets["members"][3]);
    assert!(
        front
            .iter()
            .flat_map(|b| &b.path)
            .all(|p| p.y < 20.57 && p.y > 20.54)
    );
    let upright = back
        .iter()
        .find(|b| (b.path[0].z - b.path[1].z).abs() > 1.0)
        .unwrap();
    let (low, high) = (upright.path[0], upright.path[1]);
    assert!(near(low.z, -0.37) && near(high.z, 3.97), "{low:?} {high:?}");
    assert!(near((high.y - low.y) / (high.z - low.z), 0.05));
    // Bars along the wall stand on the base only.
    let level = |b: &&Bar| (b.path[0].z - b.path[1].z).abs() < 1.0e-6;
    assert!(back.iter().filter(level).all(|b| b.path[0].z > 0.0));
}

#[test]
fn a_mesh_follows_the_slope_of_its_slab() {
    let env = Env::new();
    let floor = run(
        &env,
        "archbuilder.floor.create",
        json!({"points": [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0]]}),
    )["floor"]
        .clone();
    let made = run(&env, "archbuilder.rebar.area", json!({"hosts": [floor]}));
    let level = bars(&env, &made["members"][0]);
    run(
        &env,
        "archbuilder.floor.set_slope",
        json!({"floor": floor, "from": [0.0, 0.0], "to": [4.0, 0.0],
               "end_height": 3.0}),
    );
    let sloped = bars(&env, &made["members"][0]);
    let rise = |b: &Bar| (b.path[1].z - b.path[0].z).abs() / (b.path[1].x - b.path[0].x).abs();
    assert!(near(rise(&sloped[0]), 0.75), "{:?}", sloped[0]);
    assert!(near(sloped[0].length, 1.25 * level[0].length));
}

#[test]
fn a_tag_gives_the_positions_of_a_set() {
    let env = Env::new();
    let beam = run(
        &env,
        "archbuilder.beam.create",
        json!({"start": [0.0, 0.0], "end": [5.0, 0.0], "section": "300x500"}),
    )["member"]
        .clone();
    let made = run(&env, "archbuilder.rebar.cage", json!({"hosts": [beam]}));
    let s = env.snapshot();
    let text = |k: usize| annotation::tag_text(&s, id(&made["members"][k]), None, ',').unwrap();
    assert_eq!(text(0), "2: 6ø16 L=4,92");
    assert!(
        text(1).starts_with("1: ") && text(1).contains("ø8/10/20 L="),
        "{}",
        text(1)
    );
    let view = spatial::objects(&s, PLAN_VIEW)[0].id;
    run(
        &env,
        "archbuilder.annotation.tag",
        json!({"view": view.to_string(), "element": made["members"][0]}),
    );
}

#[test]
fn the_bars_of_a_cast_stair_run_into_its_landing_and_stay_inside_it() {
    let env = Env::new();
    let stair = run(
        &env,
        "archbuilder.stair.create",
        json!({"start": [0.0, 0.0], "to": [1.0, 0.0], "shape": "u_turn"}),
    )["stair"]
        .clone();
    let made = run(
        &env,
        "archbuilder.rebar.area",
        json!({"hosts": [stair], "bar": 0.012, "spacing": 0.15, "face": "both"}),
    );
    let s = env.snapshot();
    let object = spatial::get(&s, id(&stair)).unwrap();
    let placed = archbuilder_model::stair::Placed::of(&s, &object).unwrap();
    let layout = placed.layout.clone().unwrap();
    let solids = layout.solids(placed.base).unwrap();
    for set in made["members"].as_array().unwrap() {
        let all = bars(&env, set);
        assert!(all.len() > 40, "{}", all.len());
        // Every bar lies in the concrete all along: of the runs or of the landing.
        for bar in &all {
            for pair in bar.path.windows(2) {
                for k in 0..=20 {
                    let p = pair[0] + (pair[1] - pair[0]) * (f64::from(k) / 20.0);
                    let near = |s: &arc_geom::Polyhedron| {
                        let m = s.vertices();
                        let of = |f: fn(&arc_base::math::Point3) -> f64| {
                            m.iter()
                                .map(f)
                                .fold((f64::MAX, f64::MIN), |r, v| (r.0.min(v), r.1.max(v)))
                        };
                        let inside = |v: f64, r: (f64, f64)| v > r.0 - 1e-6 && v < r.1 + 1e-6;
                        inside(p.x, of(|p| p.x))
                            && inside(p.y, of(|p| p.y))
                            && inside(p.z, of(|p| p.z))
                    };
                    assert!(solids.iter().any(near), "{p:?} {:?}", bar.path);
                }
            }
        }
        // Some run from the lower flight to the far part of the landing.
        let landing = layout.runs[0].length;
        let far = |b: &&Bar| b.path[0].x < 0.5 && b.path[b.path.len() - 1].x > landing + 0.1;
        assert!(all.iter().filter(far).count() >= 6);
    }
    let check = run(&env, "archbuilder.rebar.check", json!({}));
    let rows = check["rows"].as_array().unwrap();
    let own: Vec<&Value> = rows.iter().filter(|r| r["element"] == stair).collect();
    assert_eq!(own.len(), 1, "{check}");
    assert_eq!(own[0]["verdict"], "enough", "{check}");
    // A stair of members takes no bars.
    env.run(
        "archbuilder.property.set",
        json!({"objects": [stair], "field": "carriage", "value": "cheeks"}),
    )
    .unwrap();
    assert!(bars(&env, &made["members"][0]).is_empty());
}

#[test]
fn a_stair_is_built_of_steel_beams_and_boards_and_told_when_it_is_too_weak() {
    use archbuilder_model::stair_check::{self, Load, Made};
    let env = Env::new();
    let params = json!({"start": [0.0, 0.0], "to": [1.0, 0.0], "shape": "u_turn"});
    let stair = run(&env, "archbuilder.stair.create", params)["stair"].clone();
    let build = |depth: f64| {
        run(
            &env,
            "archbuilder.stair.build",
            json!({"stairs": [stair], "carriage": "two_beams", "beam_width": 0.012,
                   "beam_depth": depth, "plate": 0.04, "open": true, "material": "Steel",
                   "tread_material": "Oak"}),
        )
    };
    assert_eq!(build(0.05)["weak"], json!([stair]));
    assert_eq!(build(0.25)["weak"], json!([]));
    let s = env.snapshot();
    let object = spatial::get(&s, id(&stair)).unwrap();
    let checked = stair_check::check(&s, &object, &Load::default()).unwrap();
    assert_eq!(checked.made, Made::Steel);
    let names = archbuilder_model::material::used_names(&s);
    assert!(names.iter().any(|n| n == "Oak"), "{names:?}");
    // A cast slab again, which has no bars yet.
    let cast = json!({"stairs": [stair], "carriage": "slab"});
    assert_eq!(
        run(&env, "archbuilder.stair.build", cast)["weak"],
        json!([stair])
    );
}

fn proofs<'a>(report: &'a Value, element: &Value, kind: &str) -> Vec<&'a Value> {
    let all = report["proofs"].as_array().unwrap().iter();
    all.filter(|p| p["element"] == *element && p["kind"] == kind)
        .collect()
}

#[test]
fn a_flat_slab_is_punched_by_its_columns_and_a_wider_one_holds() {
    let env = Env::new();
    // Nine columns six meters apart under one slab, its top at the level.
    let mut columns = Vec::new();
    for k in 0..9 {
        let at = [f64::from(k % 3) * 6.0 + 0.5, f64::from(k / 3) * 6.0 + 0.5];
        columns.push(
            run(
                &env,
                "archbuilder.column.create",
                json!({"at": at, "section": "40x40", "base_offset": -3.0, "height": 3.0}),
            )["member"]
                .clone(),
        );
    }
    let slab = run(
        &env,
        "archbuilder.floor.create",
        json!({"points": [[0.0, 0.0], [13.0, 0.0], [13.0, 13.0], [0.0, 13.0]]}),
    )["floor"]
        .clone();
    let report = run(&env, "archbuilder.rebar.check", json!({}));
    let middle = proofs(&report, &columns[4], "punching");
    let corner = proofs(&report, &columns[0], "punching");
    assert_eq!((middle.len(), corner.len()), (1, 1), "{report}");
    let s = env.snapshot();
    let object = spatial::get(&s, id(&slab)).unwrap();
    let thick = archbuilder_model::floor::Derived::of(&s, &object)
        .unwrap()
        .floor
        .thickness;
    // 36 m² on the middle column, the line two depths of the bars outside it.
    let d = thick - 0.035;
    let line = 1.6 + std::f64::consts::TAU * 2.0 * d;
    let stress = 1.15 * 36.0 * (1.35 * 25.0 * thick + 6.0) / (line * d) / 1.0e3;
    let found = middle[0]["value"].as_f64().unwrap();
    assert!((found - stress).abs() < stress * 0.03, "{found} {stress}");
    assert_eq!(
        middle[0]["holds"],
        json!(found <= middle[0]["limit"].as_f64().unwrap())
    );
    let light = run(&env, "archbuilder.rebar.check", json!({"slab_load": 0.0}));
    let less = proofs(&light, &columns[4], "punching")[0]["value"]
        .as_f64()
        .unwrap();
    assert!(less < found);
    // A beam over the column takes the slab's load.
    run(
        &env,
        "archbuilder.beam.create",
        json!({"start": [0.5, 6.5], "end": [12.5, 6.5], "section": "300x500", "z": 0.0}),
    );
    let report = run(&env, "archbuilder.rebar.check", json!({}));
    assert!(
        proofs(&report, &columns[4], "punching").is_empty(),
        "{report}"
    );
    assert_eq!(proofs(&report, &columns[1], "punching").len(), 1);
}

#[test]
fn a_joint_wants_strong_columns_and_a_fire_covered_bars() {
    let env = Env::new();
    let column = |at: [f64; 2], base: f64| {
        run(
            &env,
            "archbuilder.column.create",
            json!({"at": at, "section": "30x30", "base_offset": base, "height": 3.0}),
        )["member"]
            .clone()
    };
    let mut hosts = Vec::new();
    for x in [0.0, 5.0] {
        hosts.push(column([x, 0.0], -3.0));
        hosts.push(column([x, 0.0], 0.0));
    }
    let beam = run(
        &env,
        "archbuilder.beam.create",
        json!({"start": [0.0, 0.0], "end": [5.0, 0.0], "section": "300x500",
               "z": 0.0, "justify_z": "center"}),
    )["member"]
        .clone();
    hosts.push(beam.clone());
    run(&env, "archbuilder.rebar.cage", json!({"hosts": hosts}));
    let report = run(&env, "archbuilder.rebar.check", json!({}));
    let joint = proofs(&report, &hosts[0], "joint");
    assert_eq!(joint.len(), 1, "{report}");
    let part = joint[0]["value"].as_f64().unwrap();
    assert!(part > 0.1 && part < 20.0, "{part}");
    let more = run(&env, "archbuilder.rebar.check", json!({"joint": 5.0}));
    assert_eq!(
        proofs(&more, &hosts[0], "joint")[0]["holds"],
        json!(part >= 4.995)
    );
    // The upper columns end the frame.
    assert!(proofs(&report, &hosts[1], "joint").is_empty());
    let long = run(&env, "archbuilder.rebar.check", json!({"fire": 180}));
    let size = proofs(&long, &hosts[0], "fire_size");
    assert_eq!(size[0]["limit"], json!(450.0));
    assert_eq!(size[0]["holds"], json!(false));
    let depth = proofs(&report, &beam, "fire_depth");
    assert_eq!(depth[0]["limit"], json!(25.0), "{report}");
    let none = run(&env, "archbuilder.rebar.check", json!({"fire": 0}));
    assert!(proofs(&none, &beam, "fire_depth").is_empty());
    assert!(
        env.run("archbuilder.rebar.check", json!({"fire": 45}))
            .is_err()
    );
}
