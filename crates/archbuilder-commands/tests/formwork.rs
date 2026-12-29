//! The formwork of a frame, by hand: what touches concrete has none and a shared face counts once.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use archbuilder_model::formwork::{self, Kind};
use archbuilder_model::schedule::Category;
use archbuilder_model::work_item;
use common::Env;
use serde_json::{Value, json};

#[test]
fn a_frame_is_formed_where_no_concrete_touches_it() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let c = [[0.0, 0.0], [6.0, 0.0], [6.0, 4.0], [0.0, 4.0]];
    for top in [0.0, 3.0] {
        run(
            "archbuilder.floor.create",
            json!({"points": c, "thickness": 0.2, "offset": top}),
        );
    }
    for at in [[0.2, 0.2], [5.8, 0.2], [5.8, 3.8], [0.2, 3.8]] {
        run(
            "archbuilder.column.create",
            json!({"at": at, "section": "40x40", "height": 3.0}),
        );
    }
    run(
        "archbuilder.beam.create",
        json!({"start": [0.2, 0.2], "end": [5.8, 0.2], "z": 3.0, "section": "30x60"}),
    );
    let i = [[0.1, 0.1], [5.9, 0.1], [5.9, 3.9], [0.1, 3.9]];
    for k in 0..4 {
        run(
            "archbuilder.wall.create",
            json!({"start": i[k], "end": i[(k + 1) % 4], "thickness": 0.2, "height": 3.0}),
        );
    }

    let lines = formwork::lines(&env.snapshot());
    let sum = |kind: Kind, of: fn(&formwork::Line) -> f64| -> f64 {
        lines.iter().filter(|l| l.kind == kind).map(of).sum()
    };
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1.0e-6, "{a} is not {b}: {lines:#?}");
    // The slab and the ends of the beam touch the columns.
    near(sum(Kind::Column, |l| l.sides), 19.2 - 0.64 - 0.24);
    near(sum(Kind::Column, |l| l.soffit), 0.0);
    near(sum(Kind::Beam, |l| l.sides), 2.0 * 5.2 * 0.4);
    near(sum(Kind::Beam, |l| l.soffit), 5.2 * 0.3);
    // The slab on the ground has its edge only; the edge of the other is broken by the columns.
    near(sum(Kind::Floor, |l| l.sides), 4.0 + 4.0 - 0.64);
    let under = 24.0 - 0.64 - 1.56;
    near(sum(Kind::Floor, |l| l.soffit), under);
    near(sum(Kind::Floor, |l| l.falsework), under * 2.8);
    // The walls are of no concrete, and the facade is around them.
    near(sum(Kind::Wall, |l| l.sides), 0.0);
    near(sum(Kind::Facade, |l| l.scaffold), 60.0);

    let source = Category::Formwork.name();
    run(
        "archbuilder.work_item.save",
        json!({"code": "F1", "description": "Formwork", "unit": "m2", "price": 10.0,
               "source": source, "measure": "formwork"}),
    );
    let bill = work_item::lines(&env.snapshot());
    near(bill[0].quantity.unwrap(), 18.32 + 5.72 + 7.36 + under);
}
