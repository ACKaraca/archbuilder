//! Panels that feed panels, the demand and the phases, and the lamps that light a room.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test code"
)]

mod common;

use arc_base::ObjectId;
use archbuilder_model::circuit;
use archbuilder_model::family::loaded::Component;
use archbuilder_model::spatial;
use common::Env;
use serde_json::{Value as Json, json};

struct House {
    env: Env,
    loaded: Json,
}

impl House {
    fn new() -> Self {
        let env = Env::new();
        let loaded = env
            .run("archbuilder.family.load_services", json!({}))
            .unwrap()
            .value;
        Self { env, loaded }
    }

    fn run(&self, command: &str, params: Json) -> Json {
        self.env
            .run(command, params)
            .unwrap_or_else(|e| panic!("{command}: {e:?}"))
            .value
    }

    fn place(&self, key: &str, at: [f64; 2], values: Json) -> String {
        let family = self.loaded["families"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["key"] == key)
            .unwrap();
        let made = self.run(
            "archbuilder.component.place",
            json!({"type": family["types"][0]["id"], "point": at, "offset": 1.0, "values": values}),
        );
        made["component"].as_str().unwrap().to_owned()
    }

    fn circuit(&self, panel: &str, loads: &[&str]) -> String {
        let made = self.run(
            "archbuilder.circuit.create",
            json!({"panel": panel, "objects": loads}),
        );
        made["circuit"].as_str().unwrap().to_owned()
    }

    fn report(&self, panel: &str) -> Json {
        self.run("archbuilder.panel.report", json!({}))["panels"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["panel"] == panel)
            .unwrap()
            .clone()
    }
}

fn near(value: &Json, wanted: f64) {
    let value = value.as_f64().unwrap();
    assert!((value - wanted).abs() < 0.01, "{value} is not {wanted}");
}

#[test]
fn a_panel_carries_the_demand_of_the_one_it_feeds_and_no_ring_closes() {
    let house = House::new();
    let load = |va: f64| json!({ "apparent_load": va });
    let main = house.place("panel_board", [0.0, 0.0], json!({}));
    let sub = house.place("panel_board", [10.0, 0.0], json!({}));
    let lamp = house.place("luminaire", [12.0, 0.0], load(1000.0));
    let sockets = house.place("socket", [14.0, 0.0], load(3000.0));
    house.circuit(&sub, &[&lamp]);
    house.circuit(&sub, &[&sockets]);
    let feeder = house.circuit(&main, &[&sub]);

    let under = house.report(&sub);
    near(&under["demand"], 0.9 * 1000.0 + 0.4 * 3000.0);
    assert_eq!(under["fed_by"], feeder);
    let over = house.report(&main);
    near(&over["demand"], 2100.0);
    near(&over["connected"][0], 1000.0);
    near(&over["connected"][1], 3000.0);
    // Both circuits of the panel stand in the first two slots: on L1 alone.
    near(&over["phase_demand"][0], 2100.0);
    near(&over["current"], 2100.0 / 230.0);
    near(&over["main_breaker"], 16.0);

    // The panel it feeds cannot feed it back.
    let ring = json!({"panel": sub, "objects": [main]});
    assert!(house.env.run("archbuilder.circuit.create", ring).is_err());

    // One circuit goes to another phase, and an even panel stays as it is.
    let balance = |n: u64| {
        let done = house.run("archbuilder.panel.balance", json!({"panel": sub}));
        assert_eq!(done["changed"], n);
    };
    balance(1);
    near(&house.report(&main)["phase_demand"][0], 1200.0);
    near(&house.report(&main)["phase_demand"][1], 900.0);
    balance(0);

    // On one phase the feeder takes one slot and the phase it is in.
    house.run(
        "archbuilder.electric.settings",
        json!({"panels": [sub], "phases": 1, "sockets": 0.5}),
    );
    near(&house.report(&main)["phase_demand"][0], 2400.0);
    let diagram = circuit::diagram(&house.env.snapshot());
    assert!(diagram.texts.iter().any(|(_, t)| t.contains("1~")));
    // The panel below hangs on a line from the circuit that feeds it.
    let titles: Vec<_> = diagram
        .texts
        .iter()
        .filter(|(_, t)| t.contains(" VA > "))
        .collect();
    assert_eq!(titles.len(), 2);
    assert!(titles[1].0[1] < titles[0].0[1] && titles[1].0[0] > titles[0].0[0]);
    for wrong in [
        json!({"sockets": 1.5}),
        json!({"phases": 1}),
        json!({"panels": [sub], "phases": 2}),
    ] {
        assert!(
            house
                .env
                .run("archbuilder.electric.settings", wrong)
                .is_err()
        );
    }
}

#[test]
fn a_dark_room_gets_even_rows_on_the_circuit_of_its_old_lamp() {
    let house = House::new();
    let corners = [[0.0, 0.0], [8.0, 0.0], [8.0, 5.0], [0.0, 5.0]];
    for (k, start) in corners.iter().enumerate() {
        house.run(
            "archbuilder.wall.create",
            json!({"start": start, "end": corners[(k + 1) % 4], "height": 3.0}),
        );
    }
    let room = house.run(
        "archbuilder.room.place",
        json!({"points": [[4.0, 2.5]], "name": "Ofis"}),
    )["rooms"][0]
        .clone();
    let lamp = house.place("luminaire", [4.0, 2.5], json!({}));
    let panel = house.place("panel_board", [0.5, 1.0], json!({}));
    house.circuit(&panel, &[&lamp]);
    let light = || house.run("archbuilder.light.report", json!({}))["rooms"][0].clone();
    let before = light();
    near(&before["wanted"], 500.0);
    assert_eq!(before["lamps"], 1);
    assert_eq!(before["enough"], false);

    let laid = house.run("archbuilder.light.layout", json!({"rooms": [room]}));
    let lamps = laid["lamps"].as_array().unwrap().len();
    assert!((7..=16).contains(&lamps), "{lamps} lamps");
    let after = light();
    assert_eq!(after["enough"], true);
    assert_eq!(after["lamps"], lamps);
    let snapshot = house.env.snapshot();
    let old: ObjectId = lamp.parse().unwrap();
    assert!(spatial::get(&snapshot, old).is_none());
    let on = circuit::all(&snapshot).remove(0);
    assert_eq!(on.loads.len(), lamps);
    // They hang below the slab, and the room has enough light now.
    let first = spatial::get(&snapshot, on.loads[0])
        .and_then(|o| Component::of(&o))
        .unwrap();
    assert!((2.3..2.75).contains(&first.offset), "{}", first.offset);
    let again = house.run("archbuilder.light.layout", json!({"rooms": [room]}));
    assert_eq!(again["enough"], 1);

    // Another target for this room only.
    let lux = |lux: f64| {
        house.run(
            "archbuilder.electric.settings",
            json!({"rooms": [room], "lux": lux}),
        );
        light()["wanted"].clone()
    };
    near(&lux(300.0), 300.0);
    near(&lux(0.0), 500.0);
}

#[test]
fn a_project_without_a_lamp_gets_the_one_of_the_library() {
    let env = Env::new();
    let corners = [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0]];
    for (k, start) in corners.iter().enumerate() {
        env.run(
            "archbuilder.wall.create",
            json!({"start": start, "end": corners[(k + 1) % 4], "height": 3.0}),
        )
        .unwrap();
    }
    let room = env
        .run("archbuilder.room.place", json!({"points": [[2.0, 1.5]]}))
        .unwrap()
        .value["rooms"][0]
        .clone();
    let made = env
        .run("archbuilder.light.layout", json!({"rooms": [room]}))
        .unwrap()
        .value;
    assert!(!made["lamps"].as_array().unwrap().is_empty());
}

#[test]
fn breakers_are_checked_from_the_transformer_to_the_last_socket() {
    let house = House::new();
    let load = |va: f64| json!({ "apparent_load": va });
    let main = house.place("panel_board", [0.0, 0.0], json!({}));
    let sub = house.place("panel_board", [10.0, 0.0], json!({}));
    let lamp = house.place("luminaire", [12.0, 0.0], load(500.0));
    let far = house.place("socket", [90.0, 0.0], load(1000.0));
    let lamps = house.circuit(&sub, &[&lamp]);
    let sockets = house.circuit(&sub, &[&far]);
    let feeder = house.circuit(&main, &[&sub]);
    let check = |id: &str| {
        house.run("archbuilder.panel.protection", json!({}))["circuits"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["circuit"] == id)
            .unwrap()
            .clone()
    };
    let has = |c: &Json, what: &str| c["findings"].as_array().unwrap().contains(&json!(what));

    let first = check(&sockets);
    // 80 m of 2.5 mm2 there and back give less than the 160 A that open a C16.
    assert_eq!(first["breaker"], "C16");
    near(&first["opens"], 160.0);
    assert!(first["short_circuit"].as_f64().unwrap() < 160.0, "{first}");
    assert!(has(&first, "disconnection") && has(&first, "residual"));
    // The feeder has the same breaker.
    assert!(has(&first, "selectivity"));
    assert!(!has(&check(&lamps), "residual"));

    // A steeper breaker opens on half the current; one of 32 A in front stays closed longer.
    house.run(
        "archbuilder.circuit.set",
        json!({"circuit": sockets, "curve": "B"}),
    );
    near(&check(&sockets)["opens"], 80.0);
    house.run(
        "archbuilder.circuit.set",
        json!({"circuit": feeder, "breaker": 32.0, "wire_size": 6.0}),
    );
    assert!(!has(&check(&sockets), "selectivity"));
    near(&check(&sockets)["selective_to"], 160.0);

    let before = house.env.dump();
    let done = house.run(
        "archbuilder.panel.protect",
        json!({"residual": true, "wires": true}),
    );
    assert!(done["changed"].as_u64().unwrap() >= 1, "{done}");
    let after = check(&sockets);
    near(&after["residual"], 30.0);
    for what in ["residual", "disconnection", "conductor", "energy", "drop"] {
        assert!(!has(&after, what), "{what}: {after}");
    }
    house.env.document.undo().wait().unwrap();
    assert_eq!(house.env.dump(), before);

    // With an earth of its own every circuit needs a device.
    house.run(
        "archbuilder.electric.settings",
        json!({"own_earth": true, "earth": 20.0}),
    );
    assert!(has(&check(&lamps), "residual"));
    let wrong = json!({"circuit": lamps, "curve": "Z"});
    assert!(house.env.run("archbuilder.circuit.set", wrong).is_err());
}
