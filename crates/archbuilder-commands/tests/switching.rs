//! Switches and lamps: hung beside the doors, linked by hand, and gone with what is deleted.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use arc_command::{Invocation, Invoker};
use archbuilder_model::spatial;
use archbuilder_model::switching;
use archbuilder_model::types::STOREY;
use common::Env;
use serde_json::{Value, json};

fn len(v: &Value) -> usize {
    v.as_array().unwrap().len()
}

#[test]
fn lamps_get_a_switch_beside_the_door() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let storey = spatial::objects(&env.snapshot(), STOREY)[0].id;
    let mut walls = Vec::new();
    for [a, b] in [
        [[0.0, 0.0], [0.0, 4.0]],
        [[0.0, 4.0], [12.0, 4.0]],
        [[12.0, 4.0], [12.0, 0.0]],
        [[12.0, 0.0], [0.0, 0.0]],
        [[4.0, 0.0], [4.0, 4.0]],
    ] {
        let wall = json!({"start": a, "end": b, "height": 3.0, "thickness": 0.2});
        walls.push(run("archbuilder.wall.create", wall)["wall"].clone());
    }
    // A room with one door to the outside, and a long one with a door at either end.
    for (wall, at) in [(3, 10.0), (3, 1.0), (4, 2.0)] {
        run(
            "archbuilder.door.place",
            json!({"wall": walls[wall], "distance": at}),
        );
    }
    run(
        "archbuilder.room.place",
        json!({"points": [[2.0, 2.0], [8.0, 2.0]]}),
    );
    let loaded = run("archbuilder.family.load_services", json!({}));
    let families = loaded["families"].as_array().unwrap();
    let kind = |key: &str| {
        let family = families.iter().find(|f| f["key"] == key).unwrap();
        family["types"][0]["id"].clone()
    };
    let put = |key: &str, at: [f64; 2]| {
        let p = json!({"type": kind(key), "point": at, "offset": 2.5});
        run("archbuilder.component.place", p)["component"].clone()
    };
    let lamps = [[2.0, 2.0], [6.0, 2.0], [10.0, 2.0]].map(|at| put("luminaire", at));
    let report = || run("archbuilder.switch.report", json!({}))["storeys"][0].clone();
    assert_eq!(len(&report()["dark"]), 3);

    let made = run("archbuilder.switch.lay_out", json!({}));
    let after = report();
    assert_eq!(len(&after["dark"]), 0, "{after}");
    // The long room is switched from both of its doors: one letter for two switches.
    assert_eq!(len(&made["components"]), 3, "{made}");
    let letters = |of: &Value| {
        let mut all: Vec<String> = of["switches"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["letter"].as_str().unwrap().to_owned())
            .collect();
        all.sort();
        all.join(",")
    };
    // Which of the two rooms comes first is open.
    assert!(["a,a,b", "a,b,b"].contains(&letters(&after).as_str()));
    assert_eq!(switching::letters(&env.snapshot(), storey).len(), 6);
    let again = env.run("archbuilder.switch.lay_out", json!({}));
    assert!(format!("{:?}", again.unwrap_err()).contains("switch_nothing"));

    // By hand: a switch for one lamp of the other room.
    let own = put("light_switch", [6.0, 1.0]);
    let none = env.run("archbuilder.switch.link", json!({"objects": [own]}));
    assert!(format!("{:?}", none.unwrap_err()).contains("switch_choose"));
    run(
        "archbuilder.switch.link",
        json!({"objects": [own, lamps[1]]}),
    );
    assert!(["a,a,b,c", "a,b,b,c", "a,b,c,c"].contains(&letters(&report()).as_str()));
    run(
        "archbuilder.switch.link",
        json!({"objects": [own], "free": true}),
    );
    assert!([",a,a,b", ",a,b,b"].contains(&letters(&report()).as_str()));
    // A lamp that is gone is no one's.
    let invocation = Invocation {
        selection: vec![lamps[0].as_str().unwrap().parse().unwrap()],
        ..Invocation::new("archbuilder.object.delete", json!({}))
    };
    Invoker::new(&env.registry)
        .invoke(&env.document, &env.session, invocation)
        .unwrap();
    assert!(letters(&report()).starts_with(",,"));
}
