//! Rain and waste water: gutters, downpipes, drains and stacks.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use archbuilder_model::drain_section::{Node, Section};
use archbuilder_model::drainage::{self, Catchment, Finding};
use archbuilder_model::network::Network;
use archbuilder_model::run::Class;
use archbuilder_model::spatial;
use common::Env;
use serde_json::{Value, json};

#[test]
fn gutters_get_the_downpipes_they_need_and_the_pipes_their_size() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let c = [[0.0, 0.0], [0.0, 6.0], [10.0, 6.0], [10.0, 0.0]];
    for k in 0..4 {
        run(
            "archbuilder.wall.create",
            json!({"start": c[k], "end": c[(k + 1) % 4], "height": 3.0, "thickness": 0.2}),
        );
    }
    let roof = run(
        "archbuilder.roof.create",
        json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]], "gables": [1, 3],
               "slope": "45 deg", "overhang": 0.5, "base_offset": 3.0}),
    )["roof"]
        .clone();
    let rows = drainage::rain(&env.snapshot()).0;
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!((rows[0].kind, rows[0].enough), (Catchment::Eaves, false));

    run(
        "archbuilder.roof_edge.create",
        json!({"roof": roof, "role": "gutter", "edges": [0]}),
    );
    run(
        "archbuilder.roof_edge.create",
        json!({"roof": roof, "role": "gutter", "edges": [2]}),
    );
    let rows = drainage::rain(&env.snapshot()).0;
    assert_eq!(rows.len(), 2);
    // Half of 11 m by 7 m, and half the 3.5 m rise along the 11 m: 57.75 m², 1.73 l/s.
    for r in &rows {
        assert!((r.area - 57.75).abs() < 1.0e-3, "{r:?}");
        assert!((r.flow - 1.7325).abs() < 1.0e-4);
        // The channel of 100 mm by 90 mm carries 2.19 l/s over a short way, less over 11 m.
        assert!(r.capacity > 1.7 && r.capacity < 2.19, "{r:?}");
        assert!(!r.enough && r.pipes.is_empty());
    }

    let made = run("archbuilder.drainage.downpipes", json!({}))["runs"].clone();
    let needed: usize = rows.iter().map(|r| r.needed.unwrap()).sum();
    assert_eq!(made.as_array().unwrap().len(), needed);
    let s = env.snapshot();
    let rows = drainage::rain(&s).0;
    assert!(rows.iter().all(|r| r.enough), "{rows:?}");
    // Each stands on the ground at the wall: 0.1 m of wall, half the pipe and the gap.
    for id in made.as_array().unwrap() {
        let object = spatial::get(&s, id.as_str().unwrap().parse().unwrap()).unwrap();
        let path = archbuilder_model::run::derived(&s, &object)
            .unwrap()
            .world_path();
        let foot = path.last().unwrap();
        let away = if foot[1] < 3.0 {
            -foot[1]
        } else {
            foot[1] - 6.0
        };
        assert!(
            (away - 0.18).abs() < 1.0e-6 && foot[2].abs() < 1.0e-9,
            "{path:?}"
        );
    }
    // They have theirs now.
    assert!(
        env.run("archbuilder.drainage.downpipes", json!({}))
            .is_err()
    );
    // What a pipe has to carry decides its size.
    run("archbuilder.system.size", json!({}));
    let (drains, _) = drainage::drains(&env.snapshot());
    assert_eq!(drains.len(), needed);
    for d in &drains {
        assert!(d.rain && d.findings.is_empty() && d.diameter < 0.1, "{d:?}");
    }
    // Harder rain is too much for the gutters as they are.
    run(
        "archbuilder.drainage.set",
        json!({"intensity": 900, "yearly": 600}),
    );
    let report = run("archbuilder.drainage.report", json!({}));
    assert_eq!(report["rain"][0]["enough"], json!(false));
    // 115.5 m² · 0.6 m · 0.8 · 6 %.
    assert!((report["cistern"].as_f64().unwrap() - 3.3264).abs() < 1.0e-3);
    assert!(
        env.run("archbuilder.drainage.set", json!({"usage": 9}))
            .is_err(),
        "out of range"
    );
}

#[test]
fn an_open_slab_needs_drains() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let floor = |z: f64, x: f64| {
        run(
            "archbuilder.floor.create",
            json!({"points": [[0.0, 0.0], [x, 0.0], [x, 10.0], [0.0, 10.0]], "offset": z}),
        )
    };
    floor(0.0, 20.0);
    floor(3.0, 12.0);
    let rows = drainage::rain(&env.snapshot()).0;
    // The lower slab is open where the upper one ends.
    let mut areas: Vec<f64> = rows.iter().map(|r| r.area.round()).collect();
    areas.sort_by(f64::total_cmp);
    assert_eq!(areas, [80.0, 120.0]);
    let system = run("archbuilder.system.create", json!({"class": "rain"}))["system"].clone();
    run(
        "archbuilder.pipe.create",
        json!({"points": [[6.0, 5.0, 2.95], [6.0, 5.0, 0.1]], "diameter": 0.1, "system": system}),
    );
    let rows = drainage::rain(&env.snapshot()).0;
    let upper = rows.iter().find(|r| r.area > 100.0).unwrap();
    assert!(upper.enough && upper.pipes.len() == 1, "{rows:?}");
}

#[test]
fn drains_are_told_when_they_are_flat_small_or_without_a_vent() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let loaded = run("archbuilder.family.load_services", json!({}));
    let family = loaded["families"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["key"] == "floor_drain")
        .unwrap()["types"][0]["id"]
        .clone();
    run(
        "archbuilder.component.place",
        json!({"type": family, "point": [0.0, 0.0], "offset": 3.0}),
    );
    let at = Network::of(&env.snapshot())
        .ports
        .into_iter()
        .find(|p| p.connector)
        .unwrap()
        .point;
    let system = run("archbuilder.system.create", json!({"class": "soil"}))["system"].clone();
    let pipe = |points: Value, diameter: f64| {
        run(
            "archbuilder.pipe.create",
            json!({"points": points, "diameter": diameter, "system": system}),
        )["run"]
            .clone()
    };
    let z = at[2] - 0.3;
    // Five meters without a fall, to a stack that ends under the drain.
    let branch = pipe(
        json!([at, [at[0], at[1], z], [at[0] + 5.0, at[1], z]]),
        0.05,
    );
    let stack = pipe(
        json!([[at[0] + 5.0, at[1], z + 0.1], [at[0] + 5.0, at[1], 0.0]]),
        0.05,
    );
    let read = || drainage::drains(&env.snapshot());
    let of = |id: &Value| {
        let found = read().0;
        found
            .into_iter()
            .find(|d| Some(d.run.to_string().as_str()) == id.as_str())
            .unwrap()
    };
    assert_eq!(of(&branch).findings, [Finding::Flat]);
    assert!((of(&branch).units - 0.8).abs() < 1.0e-9);
    // The root of the set tells of the vent, and a 50 mm stack is less than the table begins with.
    let told = of(&stack);
    assert!(told.fall.is_none());
    assert_eq!(told.findings, [Finding::Small, Finding::NoVent]);
    let far = read().1;
    assert_eq!(far.len(), 1);
    assert!((far[0].2 - 5.0).abs() < 1.0e-6);

    run(
        "archbuilder.run.slope",
        json!({"run": branch, "percent": 2.0}),
    );
    assert!((of(&branch).fall.unwrap() - 0.02).abs() < 1.0e-6);
    assert!(of(&branch).findings.is_empty(), "{:?}", of(&branch));
    run("archbuilder.system.size", json!({}));
    // The connector of the drain is 70 mm wide.
    assert!(of(&branch).diameter >= 0.07 && of(&stack).diameter >= 0.07);
    assert_eq!(of(&stack).findings, [Finding::NoVent]);
}

#[test]
fn a_riser_diagram_shows_what_a_stack_serves_on_its_storey() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    assert!(
        env.run("archbuilder.run.draw_risers", json!({})).is_err(),
        "nothing goes up"
    );
    let loaded = run("archbuilder.family.load_services", json!({}));
    let family = loaded["families"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["key"] == "floor_drain")
        .unwrap()["types"][0]["id"]
        .clone();
    run(
        "archbuilder.component.place",
        json!({"type": family, "point": [0.0, 0.0], "offset": 2.9}),
    );
    let at = Network::of(&env.snapshot())
        .ports
        .into_iter()
        .find(|p| p.connector)
        .unwrap()
        .point;
    let system = run("archbuilder.system.create", json!({"class": "soil"}))["system"].clone();
    let z = at[2] - 0.3;
    for points in [
        json!([at, [at[0], at[1], z], [at[0] + 5.0, at[1], z]]),
        json!([[at[0] + 5.0, at[1], z + 0.1], [at[0] + 5.0, at[1], 0.0]]),
    ] {
        run(
            "archbuilder.pipe.create",
            json!({"points": points, "diameter": 0.1, "system": system}),
        );
    }
    let risers = archbuilder_model::riser::risers(&env.snapshot());
    assert_eq!(risers.len(), 1);
    let served: Vec<usize> = risers[0]
        .serves
        .values()
        .flat_map(|kinds| kinds.values().copied())
        .collect();
    assert_eq!(served, [1]);
    let drawn = run("archbuilder.run.draw_risers", json!({}));
    let diagram = archbuilder_model::riser::diagram(&env.snapshot());
    assert!(diagram.texts.iter().any(|(_, t)| t.starts_with("1 x ")));
    assert!(diagram.texts.iter().any(|(_, t)| t == "Ø100"));
    let sheet = drawn["sheet"].as_str().unwrap().parse().unwrap();
    assert_eq!(
        archbuilder_model::sheet::items(&env.snapshot(), sheet).len(),
        1
    );
}

#[test]
fn stacks_and_downpipes_are_led_around_the_building_to_the_sewer() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let c = [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];
    for k in 0..4 {
        run(
            "archbuilder.wall.create",
            json!({"start": c[k], "end": c[(k + 1) % 4], "height": 3.0, "thickness": 0.2}),
        );
    }
    let to = json!({"to": [5.0, -20.0]});
    assert!(env.run("archbuilder.drainage.site", to.clone()).is_err());
    for (class, x, y) in [
        ("soil", 1.0, 5.0),
        ("soil", 9.0, 5.0),
        ("rain", -0.18, 6.0),
        ("rain", 10.18, 6.0),
    ] {
        let system = run("archbuilder.system.create", json!({"class": class}))["system"].clone();
        run(
            "archbuilder.pipe.create",
            json!({"points": [[x, y, 3.0], [x, y, 0.0]], "diameter": 0.1, "system": system}),
        );
    }
    let done = run("archbuilder.drainage.site", to);
    assert_eq!(done["outlets"], 4);
    let level = |key: &str| done[key].as_f64().unwrap();
    assert!(
        level("soil_level") < level("rain_level") && level("rain_level") < -0.9,
        "{done}"
    );
    // Every stack belongs to one of two networks, one for each kind of water.
    let net = Network::of(&env.snapshot());
    let sets = net.connected();
    let with_pipes = sets
        .iter()
        .filter(|s| net.runs.iter().any(|r| s.contains(&r.id)))
        .count();
    assert_eq!(with_pipes, 2, "{sets:?}");
    let s = env.snapshot();
    for id in done["manholes"].as_array().unwrap() {
        let id = id.as_str().unwrap().parse().unwrap();
        assert!(spatial::get(&s, id).is_some());
    }
    // Each kind of water has its long section from the first manhole to the sewer, falling.
    let found = archbuilder_model::drain_section::sections(&s);
    let of = |class| found.iter().filter(|f| f.class == class).count();
    assert!(of(Class::Soil) >= 1 && of(Class::Rain) >= 1, "{found:?}");
    for f in &found {
        assert!(f.stretches.iter().all(|p| p.fall() > 0.005), "{f:?}");
        let whole = |n: &Node| n.top > n.bottom && !n.name.is_empty();
        assert!(f.nodes.iter().all(whole), "{f:?}");
    }
    let laid: f64 = found.iter().map(Section::length).sum();
    assert!(laid > 40.0, "{laid}");
    let drawn = archbuilder_model::drain_section::drawing(&s, 0.0, "tr");
    assert!(drawn.texts.iter().any(|t| t.2 == "Akar kotu"));
    let whole = |l: &[[f64; 2]]| l.windows(2).all(|w| w[0] != w[1]);
    assert!(drawn.lines.iter().all(|(l, _)| l.len() > 1 && whole(l)));
    // They are led away now: nothing is left to do.
    assert!(
        env.run("archbuilder.drainage.site", json!({"to": [5.0, -20.0]}))
            .is_err()
    );
}
