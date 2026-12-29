//! What a unit price is made of, what the bill needs, and the interim payments.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "test code")]

mod common;

use archbuilder_model::schedule::{Category, Cell, Schedule, table};
use archbuilder_model::{payment, price_analysis, work_item};
use common::Env;
use serde_json::{Value as Json, json};

fn near(value: &Json, wanted: f64) {
    let value = value.as_f64().unwrap();
    assert!((value - wanted).abs() < 0.001, "{value} is not {wanted}");
}

fn run(env: &Env, command: &str, params: Json) -> Json {
    env.run(command, params).unwrap().value
}

/// Two works: 10 m³ of concrete and 200 kg of steel.
fn works(env: &Env) -> [String; 2] {
    [
        ("C-1", "Concrete", "m³", 10.0),
        ("C-2", "Steel", "kg", 200.0),
    ]
    .map(|(code, text, unit, quantity)| {
        let item = json!({
            "code": code, "description": text, "unit": unit, "quantity": quantity, "price": 1.0,
        });
        let made = run(env, "archbuilder.work_item.save", item);
        made["item"].as_str().unwrap().to_owned()
    })
}

fn mason(amount: f64) -> Json {
    json!({"kind": "labor", "code": "L.1", "name": "Mason", "unit": "h", "amount": amount, "price": 20.0})
}

#[test]
fn an_analysis_makes_the_price_and_the_bill_says_what_it_needs() {
    let env = Env::new();
    let [concrete, steel] = works(&env);
    let parts = json!([
        mason(2.0),
        {"kind": "material", "name": "Ready concrete", "unit": "m³", "amount": 1.05, "price": 100.0},
        {"kind": "machine", "name": "Pump", "unit": "h", "amount": 0.1, "price": 50.0},
    ]);
    let made = run(
        &env,
        "archbuilder.work_item.analyze",
        json!({"item": concrete, "parts": parts}),
    );
    // 40 + 105 + 5, and a quarter on top.
    near(&made["price"], 187.5);
    run(
        &env,
        "archbuilder.work_item.analyze",
        json!({"item": steel, "parts": [mason(0.05)], "profit": 0.0}),
    );

    let lines = work_item::lines(&env.document.snapshot());
    let needs = price_analysis::needs(&lines);
    assert_eq!(needs.len(), 3);
    // 10 m³ of 2 h and 200 kg of 0.05 h.
    assert!((needs[0].part.amount - 30.0).abs() < 1.0e-9);
    assert_eq!(needs[0].items.len(), 2);
    assert!((needs[0].cost - 600.0).abs() < 1.0e-9);

    // The parts of a work and what is added make its price in the schedule.
    let snapshot = env.document.snapshot();
    let shown = table(&snapshot, &Schedule::new("A", Category::PriceAnalysis)).unwrap();
    let sum: f64 = shown
        .rows
        .iter()
        .filter_map(|r| match r.cells.last() {
            Some(Cell::Number(v)) => Some(*v),
            _ => None,
        })
        .sum();
    assert!((sum - 188.5).abs() < 1.0e-6, "{sum}");

    // One new wage reaches both; a price typed over the analysis stays.
    run(
        &env,
        "archbuilder.work_item.save",
        json!({"item": steel, "price": 3.0}),
    );
    let before = env.dump();
    let done = run(
        &env,
        "archbuilder.price_analysis.reprice",
        json!({"prices": [{"code": "l.1", "price": 30.0}]}),
    );
    assert_eq!(done["changed"], 2);
    let lines = work_item::lines(&env.document.snapshot());
    assert!((lines[0].item.price - 212.5).abs() < 1.0e-9);
    assert!((lines[1].item.price - 3.0).abs() < 1.0e-9);
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);

    // Without parts the analysis goes and the price stays; a nameless part is refused.
    run(
        &env,
        "archbuilder.work_item.analyze",
        json!({"item": concrete, "parts": []}),
    );
    let lines = work_item::lines(&env.document.snapshot());
    assert!(lines[0].item.analysis.is_none());
    assert!((lines[0].item.price - 187.5).abs() < 1.0e-9);
    let nameless = json!({"item": concrete, "parts": [
        {"kind": "labor", "name": " ", "amount": 1.0, "price": 1.0},
    ]});
    assert!(env.run("archbuilder.work_item.analyze", nameless).is_err());
}

#[test]
fn a_payment_goes_on_from_the_last_and_keeps_its_prices() {
    let env = Env::new();
    let save = |params: Json| run(&env, "archbuilder.payment.save", params);
    assert!(env.run("archbuilder.payment.save", json!({})).is_err());
    let [concrete, steel] = works(&env);
    let price = |item: &str, price: f64| {
        let item = json!({"item": item, "price": price});
        run(&env, "archbuilder.work_item.save", item)
    };
    price(&concrete, 100.0);
    price(&steel, 2.0);

    let first = save(json!({
        "date": "2026-05-31", "vat": 20.0,
        "works": [{"item": concrete, "percent": 40.0}],
        "deductions": [{"name": "Retention", "percent": 5.0}],
    }));
    near(&first["now"], 400.0);
    // 400 + 80 - 20.
    near(&first["due"], 460.0);

    // The price goes up: what is done already is paid at the new price in the second payment,
    // and the first one stays as it was.
    price(&concrete, 110.0);
    let second = save(json!({
        "works": [{"item": concrete, "quantity": 10.0}, {"item": steel, "percent": 50.0}],
    }));
    assert_eq!(second["payment"], 2);
    near(&second["total"], 1300.0);
    near(&second["before"], 400.0);
    near(&second["due"], 900.0 * 1.15);
    let payments = payment::all(&env.document.snapshot());
    assert!((payments[0].works[0].price - 100.0).abs() < 1.0e-9);
    assert_eq!(payments[1].deductions.len(), 1);

    // Less than before is a negative line, and a work can be taken out.
    let less = save(json!({"payment": 2, "works": [{"item": concrete, "quantity": 0.0}]}));
    near(&less["now"], 200.0 - 400.0);

    let snapshot = env.document.snapshot();
    let mut schedule = Schedule::new("P", Category::Payments);
    schedule.filter = Some("payment == 2".to_owned());
    let rows = table(&snapshot, &schedule).unwrap().rows;
    assert_eq!(rows.len(), 2);
    let drawn = payment::table(&snapshot, 0.0, "tr");
    assert!(drawn.texts.iter().any(|(_, _, t, _)| t == "-200,00"));

    let left = run(&env, "archbuilder.payment.delete", json!({}));
    assert_eq!(left["payment"], 1);
    for wrong in [
        json!({"payment": 5}),
        json!({"payment": 1, "vat": 120.0}),
        json!({"payment": 1, "works": [{"item": concrete, "quantity": -1.0}]}),
    ] {
        assert!(env.run("archbuilder.payment.save", wrong).is_err());
    }
}
