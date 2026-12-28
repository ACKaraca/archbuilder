//! Layered walls and floors become their core and one element for each layer outside it.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_doc::Snapshot;
use archbuilder_model::element_type::{Layers, TypeKind, of_kind};
use archbuilder_model::schedule::{Category, Cell, Field, Schedule, table};
use archbuilder_model::{cleanup, leaves, spatial, types};
use common::Env;
use serde_json::{Value, json};

fn volume(snapshot: &Snapshot) -> f64 {
    spatial::objects(snapshot, types::WALL)
        .iter()
        .map(|w| cleanup::wall_net_volume(snapshot, w).unwrap())
        .sum()
}

/// The first type of `kind` with layers on `sides` sides of its core.
fn layered(snapshot: &Snapshot, kind: TypeKind, sides: usize) -> (String, Layers) {
    of_kind(snapshot, kind)
        .iter()
        .find_map(|t| {
            let layers = Layers::from_values(&t.values)?;
            let around = layers.core_offsets().iter().filter(|o| **o > 0.0).count();
            let name = types::text(&t.values, 0)?.to_owned();
            (around == sides).then_some((name, layers))
        })
        .unwrap()
}

#[test]
fn the_walls_of_a_room_become_their_layers_where_they_are() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let (name, layers) = layered(&env.document.snapshot(), TypeKind::Wall, 2);
    let c = [[0.0, 0.0], [0.0, 6.0], [8.0, 6.0], [8.0, 0.0]];
    let walls: Vec<Value> = (0..4)
        .map(|k| {
            run(
                "archbuilder.wall.create",
                json!({"start": c[k], "end": c[(k + 1) % 4], "type": name}),
            )["wall"]
                .clone()
        })
        .collect();
    let door = run(
        "archbuilder.door.place",
        json!({"wall": walls[1], "distance": 3.0, "width": 1.0, "height": 2.0}),
    )["insert"]
        .clone();
    run(
        "archbuilder.room.place",
        json!({"points": [[4.0, 3.0]], "name": "Room"}),
    );
    let area = || {
        let mut schedule = Schedule::new("Rooms", Category::Rooms);
        schedule.fields = vec![Field::built_in("area")];
        let rows = table(&env.document.snapshot(), &schedule).unwrap().rows;
        let Cell::Number(area) = rows[0].cells[0] else {
            panic!("{rows:?}")
        };
        area
    };
    let whole = volume(&env.document.snapshot());
    let inside = area();
    let before = env.dump();
    let each = leaves::of_layers(&layers, types::MIN_WALL_THICKNESS).len();
    assert!(each >= 3, "{layers:?}");
    let done = run(
        "archbuilder.element.split_layers",
        json!({"objects": walls}),
    );
    assert_eq!(done["split"], json!(4));
    assert_eq!(done["created"].as_array().unwrap().len(), 4 * (each - 1));
    let snapshot = env.document.snapshot();
    let after = volume(&snapshot);
    assert!((after - whole).abs() < 0.002 * whole, "{after} for {whole}");
    assert!((area() - inside).abs() < 0.01, "{} for {inside}", area());
    let found = archbuilder_model::validate::register(&snapshot);
    assert!(found.is_empty(), "{found:?}");
    // The door stays in the core, the other layers have a hole there.
    let door = spatial::get(&snapshot, door.as_str().unwrap().parse().unwrap()).unwrap();
    assert_eq!(
        door.header.owner.map(|o| json!(o.to_string())),
        Some(walls[1].clone())
    );
    assert_eq!(
        spatial::objects(&snapshot, types::WALL_OPENING).len(),
        each - 1
    );
    // Walls of the same layer share a type.
    let made: std::collections::BTreeSet<_> = spatial::objects(&snapshot, types::WALL)
        .iter()
        .map(|w| archbuilder_model::element_type::type_id(TypeKind::Wall, &w.values))
        .collect();
    assert!(made.len() <= each, "{made:?}");
    assert!(
        env.run(
            "archbuilder.element.split_layers",
            json!({"objects": walls})
        )
        .is_err(),
        "only the core is left"
    );
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);
}

#[test]
fn a_floor_becomes_slabs_on_top_of_each_other() {
    let env = Env::new();
    let (name, layers) = layered(&env.document.snapshot(), TypeKind::Floor, 1);
    let floor = env
        .run(
            "archbuilder.floor.create",
            json!({"points": [[0.0, 0.0], [5.0, 0.0], [5.0, 4.0], [0.0, 4.0]], "type": name}),
        )
        .unwrap()
        .value["floor"]
        .clone();
    env.run(
        "archbuilder.element.split_layers",
        json!({"objects": [floor]}),
    )
    .unwrap();
    let snapshot = env.document.snapshot();
    let mut slabs: Vec<(f64, f64)> = spatial::objects(&snapshot, types::FLOOR)
        .iter()
        .map(|f| {
            (
                types::meters(&f.values, types::floor::TOP_OFFSET).unwrap_or(0.0),
                types::meters(&f.values, types::floor::THICKNESS).unwrap(),
            )
        })
        .collect();
    slabs.sort_by(|a, b| b.0.total_cmp(&a.0));
    assert!(slabs.len() > 1);
    let mut top = 0.0;
    for (at, thickness) in &slabs {
        assert!((at - top).abs() < 1e-9, "{slabs:?}");
        top -= thickness;
    }
    assert!((top + layers.total()).abs() < 1e-9);
}
