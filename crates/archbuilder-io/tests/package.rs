//! Handing a project over in one go: a saved set of files, the names of its files and a password.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_command::{Invocation, Invoker, Permission, Roots, Session, Surface};
use archbuilder_io::package::{PUBLISH_PACKAGE, SETUP_DELETE, SETUP_SAVE};
use archbuilder_io::pdf_lock::protect_next;
use archbuilder_model::types::PLAN_VIEW;
use archbuilder_model::{publish_setup, sheet, spatial};
use common::Env;
use serde_json::{Value as Json, json};

#[test]
fn a_set_writes_every_file_beside_the_others_and_locks_its_pdf_files() {
    let env = Env::new();
    env.wall(json!({"start": [0.0, 0.0], "end": [10.0, 0.0], "thickness": 0.2, "height": 3.0}));
    let view = spatial::objects(&env.document.snapshot(), PLAN_VIEW)[0].id;
    for number in ["A-101", "A-102"] {
        let made = env.run(
            "archbuilder.sheet.create",
            json!({"number": number, "name": "Zemin"}),
        );
        if number == "A-101" {
            env.run(
                "archbuilder.sheet.place_view",
                json!({"sheet": made["sheet"], "view": view.to_string()}),
            );
        }
    }
    env.run(
        "archbuilder.schedule.create",
        json!({"name": "Duvarlar", "category": "walls"}),
    );
    let dir = std::env::temp_dir().join(format!("abpack-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut session = Session::new(
        Surface::Ui,
        [Permission::Read, Permission::Edit, Permission::FileWrite],
    );
    session.roots = Roots::new([&dir], [&dir]).unwrap();
    let mut registry = archbuilder_commands::registry().unwrap();
    archbuilder_io::register(&mut registry).unwrap();
    let run = |command: &str, params: Json| {
        Invoker::new(&registry)
            .invoke(&env.document, &session, Invocation::new(command, params))
            .map(|done| done.value)
    };

    run(
        SETUP_SAVE,
        json!({
            "name": "Ruhsat", "pdf": "each", "dwg": true, "ifc": true, "model": true,
            "schedules": true, "pattern": "{number} {name}",
        }),
    )
    .unwrap();
    // The sheets would write one file.
    let one = run(
        SETUP_SAVE,
        json!({"name": "x", "dxf": true, "pattern": "{file}"}),
    );
    assert!(one.is_err());
    let path = dir.join("Villa.pdf").display().to_string();
    let send = || run(PUBLISH_PACKAGE, json!({"path": path, "setup": "ruhsat"}));
    protect_next(Some("gizli".to_owned()));
    let done = send().unwrap();
    assert_eq!(
        done["files"],
        json!([
            "A-101 Zemin.pdf",
            "A-101 Zemin.dwg",
            "A-102 Zemin.pdf",
            "A-102 Zemin.dwg",
            "Villa.ifc",
            "Villa.glb",
            "Villa-Duvarlar.xlsx",
        ])
    );
    assert_eq!(done["protected"], true);
    let read = |name: &str| std::fs::read(dir.join(name)).unwrap();
    let locked = |name: &str| read(name).windows(8).any(|w| w == b"/Encrypt");
    assert!(locked("A-101 Zemin.pdf") && locked("A-102 Zemin.pdf"));
    let total: usize = done["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| read(f.as_str().unwrap()).len())
        .sum();
    assert_eq!(done["bytes"], total);
    if let Ok(keep) = std::env::var("KEEP") {
        std::fs::copy(dir.join("A-101 Zemin.pdf"), keep).unwrap();
    }
    // The password held once, and the whole is one publication.
    assert_eq!(send().unwrap()["protected"], false);
    assert!(!locked("A-101 Zemin.pdf"));
    let records = sheet::publications(&env.document.snapshot());
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].1.sheets, ["A-101", "A-102"]);

    // One drawing for all sheets needs no names for single sheets.
    run(
        SETUP_SAVE,
        json!({"name": "Tek", "pdf": "none", "dxf": true, "one_drawing": true, "pattern": "x"}),
    )
    .unwrap();
    let path = dir.join("Hepsi.pdf").display().to_string();
    let done = run(PUBLISH_PACKAGE, json!({"path": path, "setup": "tek"})).unwrap();
    assert_eq!(done["files"], json!(["Hepsi.dxf"]));
    assert_eq!(done["sheets"], json!(["A-101", "A-102"]));
    run(SETUP_DELETE, json!({"name": "Tek"})).unwrap();

    run(SETUP_DELETE, json!({"name": "Ruhsat"})).unwrap();
    assert!(publish_setup::setups(&env.document.snapshot()).is_empty());
    assert_eq!(send().unwrap_err().code(), "ab.io.publish_setup_unknown");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_price_file_in_turkish_letters_is_read_and_brought_up_to_date() {
    let env = Env::new();
    let dir = std::env::temp_dir().join(format!("abprice-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut session = Session::new(
        Surface::Ui,
        [Permission::Read, Permission::Edit, Permission::FileRead],
    );
    session.roots = Roots::new([&dir], [&dir]).unwrap();
    let mut registry = archbuilder_commands::registry().unwrap();
    archbuilder_io::register(&mut registry).unwrap();
    let run = |command: &str, params: Json| {
        Invoker::new(&registry)
            .invoke(&env.document, &session, Invocation::new(command, params))
            .map(|done| done.value)
    };
    let path = dir.join("Fiyatlar 2027.csv");
    // "Sıva işi" and "Çatı" in the Turkish code page.
    let write = |rows: &[&[u8]]| std::fs::write(&path, rows.concat()).unwrap();
    write(&[
        b"Poz No;Tan\xFDm;Birim;Birim Fiyat\n",
        b"15.1;S\xFDva i\xFEi;m2;1.250,50\n",
        b"15.2;\"\xC7at\xFD; kiremit\";m2;980,00\n",
    ]);
    let file = json!({"path": path.display().to_string()});
    let read = run("archbuilder.price_list.import", file.clone()).unwrap();
    assert_eq!(read["list"], json!("Fiyatlar 2027"));
    let list = archbuilder_model::price_list::all(&env.document.snapshot()).remove(0);
    let told: Vec<_> = list
        .prices
        .iter()
        .map(|p| (p.text.as_str(), p.unit.as_str(), p.price))
        .collect();
    assert_eq!(
        told,
        [("Sıva işi", "m2", 1250.5), ("Çatı; kiremit", "m2", 980.0)]
    );
    env.run(
        "archbuilder.work_item.save",
        json!({"code": "15.1", "description": "", "unit": "m2", "price": 1, "quantity": 2}),
    );
    write(&[
        b"Poz No;Tan\xFDm;Birim;Birim Fiyat\n",
        b"15.1;S\xFDva i\xFEi;m2;1.300,00\n15.3;Boya;m2;90,00\n",
    ]);
    let mut again = file.clone();
    again["apply"] = json!(true);
    let read = run("archbuilder.price_list.import", again).unwrap();
    for (key, count) in [
        ("prices", 2),
        ("new", 1),
        ("changed", 1),
        ("gone", 1),
        ("items", 1),
    ] {
        assert_eq!(read[key], json!(count), "{key}");
    }
    write(&[b"nothing here"]);
    assert!(run("archbuilder.price_list.import", file).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}
