//! The bill of quantities and schedules with a field spread over columns.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use archbuilder_model::schedule::{self as sched, Cell};
use archbuilder_model::spatial;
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

#[test]
fn a_bill_takes_prices_from_a_list_and_is_set_beside_the_kept_one() {
    use archbuilder_model::price_list::{Price, PriceList, all};
    let env = Env::new();
    let item = json!({"code": "15.1", "description": "Painting", "unit": "m²", "price": 2.5,
                      "quantity": 10});
    env.run("archbuilder.work_item.save", item).unwrap();
    env.run("archbuilder.bill.keep", json!({"name": "Offer"}))
        .unwrap();
    // A list with another price, and a work the bill does not have.
    let mut lists = all(&env.snapshot());
    let price = |code: &str, price: f64| Price {
        code: code.into(),
        text: "Work".into(),
        unit: "m²".into(),
        price,
        quantity: None,
    };
    lists.push(PriceList {
        name: "2027".into(),
        date: String::new(),
        prices: vec![price("15.1", 4.0), price("15.2", 7.0)],
    });
    let project = spatial::project(&env.snapshot()).unwrap().id;
    let text = serde_json::to_string(&lists).unwrap();
    env.run(
        "archbuilder.property.set",
        json!({"objects": [project], "field": "price_lists", "value": text}),
    )
    .unwrap();
    let used = env.run("archbuilder.price_list.use", json!({"list": "2027"}));
    assert_eq!(used.unwrap().value["changed"], json!(1));
    let taken = json!({"list": "2027", "codes": ["15.1", "15.2", "15.3"]});
    let taken = env.run("archbuilder.price_list.take", taken).unwrap().value;
    assert_eq!(
        (&taken["changed"], &taken["missing"]),
        (&json!(1), &json!(["15.3"]))
    );
    let compared = env.run("archbuilder.bill.compare", json!({})).unwrap();
    let compared = compared.value;
    assert_eq!(compared["total"], json!(40.0));
    assert_eq!(
        compared["lists"][0],
        json!({"list": "Offer", "total": 25.0, "missing": 1})
    );
    assert_eq!(
        compared["lists"][1],
        json!({"list": "2027", "total": 40.0, "missing": 0})
    );
    env.run("archbuilder.price_list.delete", json!({"list": "Offer"}))
        .unwrap();
    assert_eq!(all(&env.snapshot()).len(), 1);
    assert!(
        env.run("archbuilder.price_list.use", json!({"list": "Offer"}))
            .is_err()
    );
}

/// The entries of the measurement book add up to the quantity of the bill, and say which door was
/// taken off which wall.
#[test]
fn the_book_shows_how_every_quantity_was_measured() {
    use archbuilder_model::register::{self, Kind};

    let env = Env::new();
    let c = [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];
    let mut walls = Vec::new();
    for (a, b) in [(0, 1), (1, 2), (2, 3), (3, 0)] {
        let made = env
            .run(
                "archbuilder.wall.create",
                json!({"start": c[a], "end": c[b]}),
            )
            .unwrap();
        walls.push(made.value["wall"].clone());
    }
    for distance in [2.0, 5.0] {
        env.run(
            "archbuilder.door.place",
            json!({"wall": walls[0], "distance": distance}),
        )
        .unwrap();
    }
    for (code, source, measure) in [
        ("1", "Duvarlar", "side_area"),
        ("2", "Duvarlar", "volume"),
        ("3", "Malzemeler", "volume"),
        ("4", "Kapılar", "count"),
    ] {
        env.run(
            "archbuilder.work_item.save",
            json!({"code": code, "description": code, "unit": "m", "price": 1.0,
                   "source": source, "measure": measure}),
        )
        .unwrap();
    }
    let pages = register::pages(&env.snapshot());
    assert_eq!(pages.len(), 4);
    for page in &pages {
        let quantity = page.line.quantity.unwrap();
        assert!(quantity > 0.0, "{}", page.line.item.code);
        assert!(
            (page.sum() - quantity).abs() < 0.01,
            "{}: {} is not {quantity}",
            page.line.item.code,
            page.sum()
        );
    }
    let [_, volume, material, doors] = &pages[..] else {
        panic!("{pages:?}");
    };
    // The side area of a wall has its openings in; its volume and its layers do not.
    for page in [volume, material] {
        let taken: Vec<_> = page
            .entries
            .iter()
            .filter(|e| e.kind == Kind::Opening)
            .collect();
        assert!(!taken.is_empty() && taken.iter().all(|e| e.amount < 0.0));
        assert!((taken.iter().map(|e| e.count).sum::<f64>() - 2.0).abs() < 1e-9);
    }
    // Two doors alike are one entry.
    assert_eq!(doors.entries.len(), 1);
    assert_eq!(doors.entries[0].elements.len(), 2);
}
