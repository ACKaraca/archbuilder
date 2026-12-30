//! Rows of seats: they follow the line, rise on its left and carry their seats.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_draft::display::Shape;
use archbuilder_model::family::loaded::{Component, place};
use archbuilder_model::floor::signed_area;
use archbuilder_model::{plan, spatial, types};
use common::Env;
use serde_json::{Value, json};

fn placed(env: &Env, id: &Value) -> (f64, [f64; 3], [f64; 3]) {
    let id: ObjectId = id.as_str().unwrap().parse().unwrap();
    let snapshot = env.snapshot();
    let component = Component::of(&spatial::get(&snapshot, id).unwrap()).unwrap();
    let made = place(&snapshot, &component).unwrap();
    let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for s in &made.solids {
        let b = s.solid.bounding_box();
        for i in 0..3 {
            low[i] = low[i].min(b.min()[i]);
            high[i] = high[i].max(b.max()[i]);
        }
    }
    let volume = made.solids.iter().map(|s| s.solid.volume()).sum();
    (volume, low, high)
}

#[test]
fn a_hall_rises_on_the_left_of_its_line() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let asked = json!({"rows": 6, "distance": 4.0});
    // The line runs up, so its left is toward smaller x.
    let made = run(
        "archbuilder.seating.place",
        json!({"start": [0.0, 0.0], "end": [0.0, 12.0], "seating": asked}),
    );
    let seats = usize::try_from(made["seats"].as_u64().unwrap()).unwrap();
    assert!(seats > 80);
    assert_eq!(made["placed"].as_array().unwrap().len(), seats + 1);
    let snapshot = env.snapshot();
    let all = spatial::objects(&snapshot, types::COMPONENT);
    let levels = made["levels"].as_array().unwrap();
    let top = levels[5].as_f64().unwrap();
    assert!(top > 0.5);
    let mut highest: f64 = 0.0;
    for object in &all {
        let c = Component::of(object).unwrap();
        assert!(c.origin[0] < 0.01 && c.origin[0] > -6.01, "{:?}", c.origin);
        highest = highest.max(c.offset);
    }
    assert!((highest - top).abs() < 1.0e-9);
    // The body lies under the seats: as wide as the line, five raised rows deep.
    let (_, low, high) = placed(&env, &made["placed"][0]);
    assert!(
        (low[0] + 6.0).abs() < 1.0e-6 && (high[0] + 1.0).abs() < 1.0e-6,
        "{low:?} {high:?}"
    );
    assert!(
        low[1].abs() < 1.0e-6 && (high[1] - 12.0).abs() < 1.0e-6,
        "{low:?} {high:?}"
    );
    assert!((high[2] - top).abs() < 1.0e-6, "{low:?} {high:?}");

    // The other way round, and open below.
    let stand = json!({"kind": "stand", "rows": 8});
    let made = run(
        "archbuilder.seating.place",
        json!({"start": [20.0, 0.0], "end": [40.0, 0.0], "flip": true, "open_below": true,
            "seating": stand}),
    );
    assert!(made["findings"].as_array().unwrap().is_empty(), "{made}");
    env.run(
        "archbuilder.seating.place",
        json!({"start": [0.0, 0.0], "end": [0.5, 0.0]}),
    )
    .unwrap_err();
}

#[test]
fn guards_stand_around_a_raised_stand() {
    let env = Env::new();
    let made = env
        .run(
            "archbuilder.seating.place",
            json!({"start": [0.0, 0.0], "end": [12.0, 0.0], "guards": true,
                "seating": {"kind": "stand", "rows": 5}}),
        )
        .unwrap()
        .value;
    let (_, low, high) = placed(&env, &made["placed"][1]);
    let top = made["levels"][4].as_f64().unwrap();
    assert!((low[0] + 0.05).abs() < 1.0e-6 && (high[0] - 12.05).abs() < 1.0e-6);
    assert!((low[1] + 0.05).abs() < 1.0e-6 && (high[1] - 4.05).abs() < 1.0e-6);
    assert!((high[2] - top - 1.1).abs() < 1.0e-6, "{high:?}");
}

#[test]
fn curved_rows_stand_around_the_stage() {
    let env = Env::new();
    let made = env
        .run(
            "archbuilder.seating.place",
            json!({"start": [-10.0, 0.0], "end": [10.0, 0.0], "guards": true, "open_below": true,
                "seating": {"kind": "stand", "rows": 8, "curve": 12.0}}),
        )
        .unwrap()
        .value;
    // The middle of the circle lies before the line; the last row ends 6.4 m behind the first.
    let middle = -(144.0_f64 - 100.0).sqrt();
    let (_, low, high) = placed(&env, &made["placed"][0]);
    assert!((high[1] - (middle + 18.4)).abs() < 0.02, "{high:?}");
    assert!(low[0] < -15.0 && (low[0] + high[0]).abs() < 0.01, "{low:?}");
    // Every seat faces the middle.
    let snapshot = env.snapshot();
    let all = made["placed"].as_array().unwrap();
    let seats = usize::try_from(made["seats"].as_u64().unwrap()).unwrap();
    assert!(all.len() > seats + 2, "the steps of the aisles are missing");
    // The plan has the outline of the rows, a piece of a ring, and that of a turned seat.
    let outline = |snapshot: &Snapshot, id: &Value| {
        let id: ObjectId = id.as_str().unwrap().parse().unwrap();
        let view = spatial::objects(snapshot, types::PLAN_VIEW).remove(0);
        let (filter, cancel) = (plan::Filter::default(), arc_base::Cancel::new());
        let built = plan::build(snapshot, &view, &filter, &cancel).unwrap();
        let drawn = &built.geometry;
        let mut own = drawn.primitives_of(id).into_iter();
        let k = own
            .find(|k| drawn.links[*k].sub_key == plan::AREA_KEY)
            .unwrap();
        match &drawn.list.primitives[k].shape {
            Shape::Stroke { curve, .. } => signed_area(&plan::flatten(curve)),
            _ => 0.0,
        }
    };
    let (rows, seat) = (
        outline(&snapshot, &all[0]),
        outline(&snapshot, &all[all.len() - 1]),
    );
    let ring = (10.0_f64 / 12.0).asin() * (18.4 * 18.4 - 144.0);
    assert!((rows - ring).abs() < ring * 0.03, "{rows} {ring}");
    let [w, d] = archbuilder_model::seating::Kind::Stand.seat();
    assert!(seat > w * d * 0.8 && seat < w * d * 1.001, "{seat} {w} {d}");
    for id in all.iter().rev().take(seats) {
        let id: ObjectId = id.as_str().unwrap().parse().unwrap();
        let c = Component::of(&spatial::get(&snapshot, id).unwrap()).unwrap();
        let away = c.origin[0].hypot(c.origin[1] - middle);
        assert!(away > 12.0 && away < 18.4, "{:?}", c.origin);
        let front = [c.rotation.sin(), -c.rotation.cos()];
        let to = [-c.origin[0] / away, (middle - c.origin[1]) / away];
        assert!(
            front[0] * to[0] + front[1] * to[1] > 0.999,
            "{:?}",
            c.origin
        );
    }
    // Rows whose first one lies on the floor, at another place.
    let hall = env
        .run(
            "archbuilder.seating.place",
            json!({"start": [0.0, -40.0], "end": [20.0, -40.0],
                "seating": {"kind": "hall", "rows": 10, "curve": 14.0}}),
        )
        .unwrap()
        .value;
    let (half, depth) = ((10.0_f64 / 14.0).asin(), 1.0);
    let ring = half * ((14.0_f64 + 10.0 * depth).powi(2) - (14.0_f64 + depth).powi(2));
    let rows = outline(&env.snapshot(), &hall["placed"][0]);
    assert!((rows - ring).abs() < ring * 0.03, "{rows} {ring}");
    env.run(
        "archbuilder.seating.place",
        json!({"start": [0.0, 0.0], "end": [30.0, 0.0], "seating": {"curve": 12.0}}),
    )
    .unwrap_err();
}

#[test]
fn a_tunnel_leads_through_a_stand() {
    let env = Env::new();
    for (y, curve) in [(0.0, 0.0), (60.0, 30.0)] {
        for open_below in [false, true] {
            let y = if open_below { -y - 60.0 } else { y };
            let make = |tunnels: usize| {
                let made = env
                    .run(
                        "archbuilder.seating.place",
                        json!({"start": [0.0, y], "end": [30.0, y], "open_below": open_below,
                            "seating": {"kind": "stand", "rows": 18, "curve": curve,
                                "tunnels": tunnels, "tunnel_row": 5}}),
                    )
                    .unwrap()
                    .value;
                assert_eq!(made["tunnels"], tunnels, "{made}");
                (placed(&env, &made["placed"][0]), made)
            };
            let ((with, low, high), made) = make(1);
            let ((without, ..), bare) = make(0);
            assert!(made["seats"].as_u64() < bare["seats"].as_u64());
            assert!(open_below || with < without - 20.0, "{with} {without}");
            // The guard over the opening stays below that of the last row.
            assert!(low[2].abs() < 1.0e-6 || open_below, "{low:?}");
            let top = made["levels"][17].as_f64().unwrap();
            assert!((high[2] - top).abs() < 1.0e-6, "{high:?} {top}");
        }
    }
}
