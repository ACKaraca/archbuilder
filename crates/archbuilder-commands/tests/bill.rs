//! The bill of quantities and schedules with a field spread over columns.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use archbuilder_model::schedule::{self as sched, Cell};
use common::Env;
use serde_json::json;

fn cell(table: &sched::Table, row: usize, key: &str) -> Cell {
    let at = table.columns.iter().position(|c| c.key == key).unwrap();
    table.rows[row].cells[at].clone()
}

fn number(cell: &Cell) -> f64 {
    let Cell::Number(v) = cell else {
        panic!("{cell:?}")
    };
    *v
}

#[test]
fn a_bill_measures_the_model_and_multiplies_by_the_price() {
    let env = Env::new();
    let wall = |y: f64| {
        env.run(
            "archbuilder.wall.create",
            json!({"start": [0.0, y], "end": [10.0, y]}),
        )
        .unwrap();
    };
    wall(0.0);
    wall(5.0);
    let bill = env.run("archbuilder.bill.create", json!({})).unwrap();
    assert!(!bill.value["items"].as_array().unwrap().is_empty());
    // Asked again it is the same bill.
    let again = env.run("archbuilder.bill.create", json!({})).unwrap();
    assert_eq!(again.value["schedule"], bill.value["schedule"]);
    assert!(again.value["items"].as_array().unwrap().is_empty());

    env.run(
        "archbuilder.work_item.save",
        json!({"code": "15.1", "description": "Painting", "unit": "m", "price": 2.5,
               "source": "Duvarlar", "measure": "length", "factor": 1.1,
               "filter": "length > 5"}),
    )
    .unwrap();
    let table = || {
        let s = env.snapshot();
        let schedule = sched::all(&s).remove(0);
        let table = sched::table(&s, &schedule).unwrap();
        let row = table
            .rows
            .iter()
            .position(|r| r.cells.contains(&Cell::Text("15.1".into())))
            .unwrap();
        (table, row)
    };
    let (t, row) = table();
    assert!((number(&cell(&t, row, "quantity")) - 22.0).abs() < 1.0e-9);
    assert!((number(&cell(&t, row, "amount")) - 55.0).abs() < 1.0e-9);
    wall(9.0);
    let (t, row) = table();
    assert!((number(&cell(&t, row, "quantity")) - 33.0).abs() < 1.0e-9);

    // A typed quantity wins until it is emptied; the price takes a decimal comma.
    let set = |column: &str, value: &str| {
        let (t, row) = table();
        env.run(
            "archbuilder.schedule.set_cell",
            json!({"schedule": bill.value["schedule"], "column": column, "value": value,
                   "elements": [t.rows[row].elements[0].to_string()]}),
        )
        .map(|_| ())
    };
    set("quantity", "7").unwrap();
    set("unit_price", "3,5").unwrap();
    let (t, row) = table();
    assert!((number(&cell(&t, row, "amount")) - 24.5).abs() < 1.0e-9);
    set("quantity", "").unwrap();
    let (t, row) = table();
    assert!((number(&cell(&t, row, "quantity")) - 33.0).abs() < 1.0e-9);
    assert!(set("measure", "nonsense").is_err());
    assert!(set("filter", "length >").is_err());
}

#[test]
fn a_field_spread_over_columns_sums_under_each_value() {
    let env = Env::new();
    for (y, length) in [(0.0, 4.0), (3.0, 6.0), (6.0, 6.0)] {
        env.run(
            "archbuilder.wall.create",
            json!({"start": [0.0, y], "end": [length, y]}),
        )
        .unwrap();
    }
    let made = env
        .run(
            "archbuilder.schedule.create",
            json!({"name": "Walls", "category": "walls", "fields": ["type", "length"],
                   "across": "storey", "across_sum": "length"}),
        )
        .unwrap();
    let table = || {
        let s = env.snapshot();
        sched::table(&s, &sched::all(&s)[0]).unwrap()
    };
    let t = table();
    // The type, the one storey and the total.
    assert_eq!((t.columns.len(), t.rows.len()), (3, 1), "{t:?}");
    assert!(t.columns[1].title.is_some());
    assert!((number(&t.rows[0].cells[1]) - 16.0).abs() < 1.0e-9);
    assert!((t.total.sums[2].unwrap() - 16.0).abs() < 1.0e-9);
    assert_eq!((t.rows[0].elements.len(), t.total.count), (3, 3));
    env.run(
        "archbuilder.schedule.update",
        json!({"schedule": made.value["schedule"], "across": "length", "across_sum": ""}),
    )
    .unwrap();
    let t = table();
    // Two lengths: one wall and two walls.
    let counts: Vec<f64> = t.rows[0].cells[1..].iter().map(number).collect();
    assert_eq!(counts, [1.0, 2.0, 3.0]);
}
