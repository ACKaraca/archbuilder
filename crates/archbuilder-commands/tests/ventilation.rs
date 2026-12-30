//! Ventilation: the air a small office of two storeys lacks, its terminals and their ducts.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use archbuilder_model::spatial;
use archbuilder_model::types::STOREY;
use common::Env;
use serde_json::{Value, json};

fn len(v: &Value) -> usize {
    v.as_array().unwrap().len()
}

/// An office and a toilet between walls of 10 by 6 m.
fn floor(env: &Env, storey: &Value) {
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    for [a, b] in [
        [[0.0, 0.0], [0.0, 6.0]],
        [[0.0, 6.0], [10.0, 6.0]],
        [[10.0, 6.0], [10.0, 0.0]],
        [[10.0, 0.0], [0.0, 0.0]],
        [[8.0, 0.0], [8.0, 6.0]],
    ] {
        let wall = json!({"start": a, "end": b, "height": 3.0, "thickness": 0.2, "storey": storey});
        run("archbuilder.wall.create", wall);
    }
    let rooms = json!({"points": [[4.0, 3.0], [9.0, 3.0]], "storey": storey});
    let rooms = run("archbuilder.room.place", rooms)["rooms"].clone();
    for (room, name) in rooms.as_array().unwrap().iter().zip(["Ofis", "Duş"]) {
        run(
            "archbuilder.property.set",
            json!({"objects": [room], "field": "name", "value": name}),
        );
    }
}

#[test]
fn an_office_gets_as_much_air_as_leaves_it() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let first = json!(spatial::objects(&env.snapshot(), STOREY)[0].id.to_string());
    floor(&env, &first);
    let above = run("archbuilder.storey.add", json!({}))["storey"].clone();
    floor(&env, &above);

    let report = |p: Value| run("archbuilder.ventilation.report", p)["rooms"].clone();
    let sum = |rooms: &Value, key: &str| -> f64 {
        let rooms = rooms.as_array().unwrap();
        rooms.iter().map(|r| r[key].as_f64().unwrap()).sum()
    };
    let before = report(json!({}));
    assert_eq!(len(&before), 4);
    assert!(sum(&before, "supply") > 450.0, "{before}");
    assert!((sum(&before, "supply") - sum(&before, "extract")).abs() < 1.0e-6);
    // Fewer people, less air.
    assert!(sum(&report(json!({"person": 10.0})), "supply") < sum(&before, "supply"));

    let made = run("archbuilder.ventilation.lay_out", json!({}));
    assert!(len(&made["terminals"]) >= 6, "{made}");
    let after = report(json!({}));
    assert!((sum(&after, "supplied") - sum(&after, "supply")).abs() < 1.0e-6);
    assert!((sum(&after, "extracted") - sum(&after, "extract")).abs() < 1.0e-6);
    let again = env.run("archbuilder.ventilation.lay_out", json!({}));
    assert!(format!("{:?}", again.unwrap_err()).contains("ventilation_nothing"));

    let none = env.run("archbuilder.ventilation.connect", json!({}));
    assert!(format!("{:?}", none.unwrap_err()).contains("ventilation_no_unit"));
    let loaded = run("archbuilder.family.load_services", json!({}));
    let families = loaded["families"].as_array().unwrap();
    let unit = families
        .iter()
        .find(|f| f["key"] == "air_handling_unit")
        .unwrap();
    run(
        "archbuilder.component.place",
        json!({"type": unit["types"][0]["id"], "point": [3.0, 9.0], "offset": 1.0, "storey": first}),
    );
    let joined = run("archbuilder.ventilation.connect", json!({}));
    assert_eq!(len(&joined["left"]), 0, "{joined}");
    assert_eq!(len(&joined["crossing"]), 0, "{joined}");
    for room in report(json!({})).as_array().unwrap() {
        assert_eq!(room["loose"], 0, "{room}");
    }
    let check = run("archbuilder.system.check", json!({}));
    assert_eq!(check["class_conflicts"], 0, "{check}");
}

#[test]
fn a_car_park_gets_fans_at_both_ends_jet_fans_and_detectors() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let c = [[0.0, 0.0], [0.0, 30.0], [50.0, 30.0], [50.0, 0.0]];
    for k in 0..4 {
        let wall = json!({"start": c[k], "end": c[(k + 1) % 4], "height": 3.0, "thickness": 0.2});
        run("archbuilder.wall.create", wall);
    }
    let room = run("archbuilder.room.place", json!({"points": [[25.0, 15.0]]}))["rooms"][0].clone();
    assert!(
        env.run("archbuilder.ventilation.garage_lay_out", json!({}))
            .is_err(),
        "no car park"
    );
    run(
        "archbuilder.property.set",
        json!({"objects": [room], "field": "name", "value": "Kapalı otopark"}),
    );
    let report = |rule: &str| {
        run(
            "archbuilder.ventilation.garage_report",
            json!({"rule": rule}),
        )["garages"][0]
            .clone()
    };
    // 49.8 by 29.8 m: below 2000 and above 1000 square meters.
    let (old, new) = (report("2007"), report("2026"));
    let of = |v: &Value, key: &str| v[key].as_f64().unwrap();
    assert!(old["smoke"].is_null());
    assert!(
        (of(&new, "smoke") - 18.0 * of(&new, "area")).abs() < 1.0e-6,
        "{new}"
    );

    let made = run(
        "archbuilder.ventilation.garage_lay_out",
        json!({"rule": "2026"}),
    );
    assert_eq!(
        (len(&made["fans"]), len(&made["detectors"])),
        (2, 5),
        "{made}"
    );
    assert!(len(&made["jets"]) >= 5, "{made}");
    let after = report("2026");
    let need = of(&after, "smoke").max(of(&after, "daily"));
    for key in ["extracted", "supplied"] {
        assert!((of(&after, key) - need).abs() < 1.0e-6, "{after}");
    }
    assert!(
        env.run(
            "archbuilder.ventilation.garage_lay_out",
            json!({"rule": "2026"})
        )
        .is_err(),
        "nothing is missing any more"
    );
}
