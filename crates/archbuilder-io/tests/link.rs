//! Linking a project file and an IFC file: placed, drawn in plan, moved, reloaded, and refused
//! when unreadable.

#![allow(clippy::unwrap_used, reason = "test code")]

use std::sync::Arc;

use arc_base::{Cancel, ObjectId};
use arc_command::roots::Roots;
use arc_command::{Invocation, Invoker, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_model::plan::{self, Filter};
use archbuilder_model::types::{LINK, PLAN_VIEW};
use archbuilder_model::{link, spatial};
use serde_json::{Value as Json, json};

struct Env {
    document: Document,
    session: Session,
    registry: arc_command::Registry,
    seed: u64,
}

impl Env {
    fn new(dir: &std::path::Path) -> Self {
        // Identifiers of its own for every model, as in the application.
        static SEED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let seed = SEED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let config = DocumentConfig {
            workers: 0,
            ..DocumentConfig::default()
        };
        let document = Document::open(
            Snapshot::empty(Arc::new(archbuilder_commands::types().unwrap())),
            Arc::new(Evaluators::new()),
            config,
        )
        .unwrap();
        archbuilder_commands::install(&document);
        let mut registry = archbuilder_commands::registry().unwrap();
        archbuilder_io::register(&mut registry).unwrap();
        let mut session = Session::new(
            Surface::Ui,
            [
                Permission::Read,
                Permission::Edit,
                Permission::FileRead,
                Permission::FileWrite,
            ],
        );
        session.roots = Roots::new([dir], [dir]).unwrap();
        let env = Self {
            document,
            session,
            registry,
            seed,
        };
        env.run("archbuilder.project.new", json!({})).unwrap();
        env
    }

    fn run(&self, command: &str, params: Json) -> arc_base::Result<Json> {
        let mut invocation = Invocation::new(command, params);
        invocation.seed = self.seed;
        Invoker::new(&self.registry)
            .invoke(&self.document, &self.session, invocation)
            .map(|o| o.value)
    }
}

#[test]
fn an_ifc_file_is_linked_drawn_moved_and_reloaded() {
    let dir = std::env::temp_dir().join(format!("archbuilder-link-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("neighbor.ifc");
    let source = Env::new(&dir);
    source
        .run(
            "archbuilder.wall.create",
            json!({"start": [0.0, 0.0], "end": [6.0, 0.0]}),
        )
        .unwrap();
    let export = |env: &Env| {
        env.run(
            "archbuilder.file.export_ifc",
            json!({"path": file.to_str().unwrap()}),
        )
        .unwrap();
    };
    export(&source);

    let host = Env::new(&dir);
    let made = host
        .run(
            "archbuilder.link.add",
            json!({"path": file.to_str().unwrap(), "position": [10.0, 0.0, 0.0]}),
        )
        .unwrap();
    let id: ObjectId = made["link"].as_str().unwrap().parse().unwrap();
    // A second link of the same file gets its own name.
    host.run(
        "archbuilder.link.add",
        json!({"path": file.to_str().unwrap()}),
    )
    .unwrap();
    host.run("arc.edit.undo", json!({}))
        .or_else(|_| host.run("archbuilder.history.undo", json!({})))
        .ok();
    let bounds = |env: &Env| {
        let s = env.document.snapshot();
        link::bounds(&spatial::get(&s, id).unwrap().values).unwrap()
    };
    let (lo, hi) = bounds(&host);
    assert!((lo[0] - 10.0).abs() < 1e-3 && (hi[0] - 16.0).abs() < 1e-3);

    let s = host.document.snapshot();
    let view = spatial::objects(&s, PLAN_VIEW)[0].clone();
    let built = plan::build(&s, &view, &Filter::default(), &Cancel::new()).unwrap();
    assert!(!built.geometry.primitives_of(id).is_empty());

    host.run(
        "archbuilder.modify.move",
        json!({"objects": [id.to_string()], "displacement": [0.0, 5.0]}),
    )
    .unwrap();
    assert!((bounds(&host).0[1] - lo[1] - 5.0).abs() < 1e-3);

    // The same file reads back unchanged; a changed one is picked up, at the same place.
    let same = host
        .run("archbuilder.link.reload", json!({"link": id.to_string()}))
        .unwrap();
    assert_eq!(same["changed"], json!(false));
    source
        .run(
            "archbuilder.wall.create",
            json!({"start": [0.0, 3.0], "end": [8.0, 3.0]}),
        )
        .unwrap();
    export(&source);
    let again = host
        .run("archbuilder.link.reload", json!({"link": id.to_string()}))
        .unwrap();
    assert_eq!(again["changed"], json!(true));
    assert!((bounds(&host).1[0] - 18.0).abs() < 1e-3);

    // The open model itself is refused.
    let own = dir.join("host.archb");
    let owner = arc_doc::package::LockOwner {
        user: "t".into(),
        host: "t".into(),
        application: "t".into(),
        time_unix_ms: 0,
    };
    let mut package =
        arc_doc::package::Package::create(&own, &arc_doc::package::Metadata::default(), &owner)
            .unwrap();
    package
        .save_document(&host.document, &[], None, &mut |_| Ok(()))
        .unwrap();
    drop(package);
    let refused = host
        .run(
            "archbuilder.link.add",
            json!({"path": own.to_str().unwrap()}),
        )
        .unwrap_err();
    assert_eq!(refused.code(), "ab.io.link_self", "{refused:?}");
    // A missing file refuses and keeps what was read.
    std::fs::remove_file(&file).unwrap();
    assert!(
        host.run("archbuilder.link.reload", json!({"link": id.to_string()}))
            .is_err()
    );
    assert!(spatial::get(&host.document.snapshot(), id).is_some());
    host.run("archbuilder.object.delete", json!({})).ok();
    assert!(!spatial::objects(&host.document.snapshot(), LINK).is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_saved_state_is_compared_and_the_differences_become_issues() {
    let dir = std::env::temp_dir().join(format!("archbuilder-compare-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let env = Env::new(&dir);
    let wall = |y: f64| {
        env.run(
            "archbuilder.wall.create",
            json!({"start": [0.0, y], "end": [6.0, y]}),
        )
        .unwrap();
    };
    wall(0.0);
    let old = dir.join("old.archb");
    let _ = std::fs::remove_file(&old);
    let owner = arc_doc::package::LockOwner {
        user: "t".into(),
        host: "t".into(),
        application: "t".into(),
        time_unix_ms: 0,
    };
    let mut package =
        arc_doc::package::Package::create(&old, &arc_doc::package::Metadata::default(), &owner)
            .unwrap();
    package
        .save_document(&env.document, &[], None, &mut |_| Ok(()))
        .unwrap();
    drop(package);
    let path = json!({"path": old.to_str().unwrap()});
    let same = env.run("archbuilder.model.compare", path.clone()).unwrap();
    assert_eq!(same["added"], json!([]));
    assert_eq!(same["changed"], json!([]));
    wall(4.0);
    let found = env.run("archbuilder.model.compare", path.clone()).unwrap();
    assert!(
        found["added"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["kind"] == "archbuilder.wall"),
        "{found}"
    );
    assert_eq!(found["removed"], json!([]));
    let made = env
        .run("archbuilder.issue.from_compare", path.clone())
        .unwrap();
    assert!(!made["issues"].as_array().unwrap().is_empty());
    let refused = env
        .run(
            "archbuilder.model.compare",
            json!({"path": dir.join("none.archb").to_str().unwrap()}),
        )
        .unwrap_err();
    assert_eq!(refused.code(), "cmd.path.not_found", "{refused:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_handover_sheets_name_floors_spaces_types_and_components() {
    let dir = std::env::temp_dir().join(format!("archbuilder-cobie-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let env = Env::new(&dir);
    for (start, end) in [
        ([0.0, 0.0], [6.0, 0.0]),
        ([6.0, 0.0], [6.0, 4.0]),
        ([6.0, 4.0], [0.0, 4.0]),
        ([0.0, 4.0], [0.0, 0.0]),
    ] {
        env.run(
            "archbuilder.wall.create",
            json!({"start": start, "end": end}),
        )
        .unwrap();
    }
    env.run("archbuilder.room.place", json!({"points": [[3.0, 2.0]]}))
        .unwrap();
    let file = dir.join("handover.xlsx");
    let out = env
        .run(
            "archbuilder.file.export_cobie",
            json!({"path": file.to_str().unwrap()}),
        )
        .unwrap();
    assert_eq!(out["spaces"], 1, "{out}");
    assert!(out["floors"].as_u64().unwrap() >= 1);
    // No author yet: the report says so.
    assert!(
        out["missing"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m == "project: author"),
        "{out}"
    );
    assert!(std::fs::read(&file).unwrap().starts_with(b"PK"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The text of the sheet `name` of the workbook `file`.
fn sheet(file: &std::path::Path, name: &str) -> String {
    let bytes = std::fs::read(file).unwrap();
    let options = arc_io_common::ReadOptions::default();
    let mut archive = arc_io_common::zip::ZipArchive::open(&bytes, &options).unwrap();
    let mut part = |wanted: &str| {
        let at = archive.entries().iter().position(|e| e.name == wanted);
        String::from_utf8(archive.read_entry(at.unwrap()).unwrap()).unwrap()
    };
    let book = part("xl/workbook.xml");
    let place = book.find(&format!("name=\"{name}\"")).unwrap();
    let number = book[..place].matches("<sheet ").count();
    part(&format!("xl/worksheets/sheet{number}.xml"))
}

#[test]
fn the_handover_names_people_zones_circuits_and_drawings() {
    let dir = std::env::temp_dir().join(format!("archbuilder-cobie-2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let env = Env::new(&dir);
    let mut walls = Vec::new();
    for (start, end) in [
        ([0.0, 0.0], [6.0, 0.0]),
        ([6.0, 0.0], [6.0, 4.0]),
        ([6.0, 4.0], [0.0, 4.0]),
        ([0.0, 4.0], [0.0, 0.0]),
        ([3.0, 0.0], [3.0, 4.0]),
    ] {
        let made = env.run(
            "archbuilder.wall.create",
            json!({"start": start, "end": end}),
        );
        walls.push(made.unwrap());
    }
    env.run(
        "archbuilder.door.place",
        json!({"wall": walls[4]["wall"], "distance": 2.0}),
    )
    .unwrap();
    let rooms = env
        .run(
            "archbuilder.room.place",
            json!({"points": [[1.5, 2.0], [4.5, 2.0]], "department": "Sales"}),
        )
        .unwrap();
    env.run(
        "archbuilder.space.set",
        json!({"rooms": [rooms["rooms"][0]], "zone": "North"}),
    )
    .unwrap();
    env.run(
        "archbuilder.sheet.create",
        json!({"number": "A-101", "name": "Plans"}),
    )
    .unwrap();
    let person = json!({"email": "ada@office.example", "given": "Ada", "family": "Stone"});
    env.run("archbuilder.contact.set", person).unwrap();
    // An address without a name of a server is refused, and so is one that is not there.
    assert!(
        env.run("archbuilder.contact.set", json!({"email": "ada@"}))
            .is_err()
    );
    let gone = json!({"email": "bob@office.example"});
    assert!(env.run("archbuilder.contact.delete", gone).is_err());
    let changed = json!({
        "email": "ada@studio.example", "replaces": "ADA@office.example", "given": "Ada",
        "family": "Stone", "company": "Studio", "role": "Architect",
    });
    let kept = env.run("archbuilder.contact.set", changed).unwrap();
    assert_eq!(kept["contacts"], 1);

    let file = dir.join("handover.xlsx");
    let params = json!({"path": file.to_str().unwrap()});
    let out = env.run("archbuilder.file.export_cobie", params).unwrap();
    assert_eq!(out["contacts"], 1, "{out}");
    assert_eq!(out["zones"], 2, "{out}");
    assert_eq!(out["documents"], 1, "{out}");
    assert!(sheet(&file, "Contact").contains("ada@studio.example"));
    let zones = sheet(&file, "Zone");
    assert!(zones.contains("North") && zones.matches("Sales").count() == 2);
    assert!(sheet(&file, "Document").contains("Plans"));
    // The door between the rooms serves both.
    let numbers = rooms["numbers"].as_array().unwrap();
    let both = |a: usize, b: usize| {
        let name = |k: usize| numbers[k].as_str().unwrap();
        format!("{},{}", name(a), name(b))
    };
    let components = sheet(&file, "Component");
    assert!(
        components.contains(&both(0, 1)) || components.contains(&both(1, 0)),
        "{components}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn layers_and_what_throws_a_shadow_are_written() {
    let dir = std::env::temp_dir().join(format!("archbuilder-gbxml-2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let env = Env::new(&dir);
    let storeys: Vec<ObjectId> = {
        let snapshot = env.document.snapshot();
        let building = spatial::buildings(&snapshot)[0].id;
        let all = spatial::storeys(&snapshot, building);
        all.iter().map(|s| s.storey.id).collect()
    };
    let storey = |k: usize| storeys[k].to_string();
    for (start, end) in [
        ([0.0, 0.0], [6.0, 0.0]),
        ([6.0, 0.0], [6.0, 4.0]),
        ([6.0, 4.0], [0.0, 4.0]),
        ([0.0, 4.0], [0.0, 0.0]),
        // It stands in the garden.
        ([20.0, 0.0], [25.0, 0.0]),
    ] {
        let params = json!({"start": start, "end": end, "storey": storey(0)});
        env.run("archbuilder.wall.create", params).unwrap();
    }
    env.run(
        "archbuilder.room.place",
        json!({"points": [[3.0, 2.0]], "storey": storey(0)}),
    )
    .unwrap();
    // The slab over the room reaches two meters past the wall at the right.
    env.run(
        "archbuilder.floor.create",
        json!({
            "points": [[0.0, 0.0], [8.0, 0.0], [8.0, 4.0], [0.0, 4.0]],
            "storey": storey(1),
        }),
    )
    .unwrap();
    env.run(
        "archbuilder.mass.create",
        json!({"points": [[0.0, 20.0], [10.0, 20.0], [10.0, 30.0], [0.0, 30.0]]}),
    )
    .unwrap();
    // The study the building was drawn from throws none.
    env.run(
        "archbuilder.mass.create",
        json!({"points": [[0.0, 0.0], [6.0, 0.0], [6.0, 4.0], [0.0, 4.0]]}),
    )
    .unwrap();
    let file = dir.join("energy.xml");
    let params = json!({"path": file.to_str().unwrap()});
    // The usual type is of a material that says nothing of heat.
    let bare = env
        .run("archbuilder.file.export_gbxml", params.clone())
        .unwrap();
    assert_eq!(bare["incomplete"], json!(["Generic"]), "{bare}");
    env.run(
        "archbuilder.material.set",
        json!({"material": "Generic", "conductivity": 0.5}),
    )
    .unwrap();
    let out = env.run("archbuilder.file.export_gbxml", params).unwrap();
    // The balcony, the wall in the garden, and four sides and the top of the neighbor.
    assert_eq!(out["shades"], 7, "{out}");
    assert_eq!(out["surfaces"], 6, "{out}");
    // The wall type and the floor type.
    assert_eq!(out["constructions"], 2, "{out}");
    let text = std::fs::read_to_string(&file).unwrap();
    assert_eq!(text.matches("surfaceType=\"Shade\"").count(), 7);
    assert_eq!(text.matches("constructionIdRef").count(), 5, "{text}");
    assert!(
        text.contains("<Conductivity unit=\"WPerMeterK\">"),
        "{text}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_room_is_written_as_a_space_with_its_surfaces_and_window() {
    let dir = std::env::temp_dir().join(format!("archbuilder-gbxml-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let env = Env::new(&dir);
    let mut walls = Vec::new();
    for (start, end) in [
        ([0.0, 0.0], [6.0, 0.0]),
        ([6.0, 0.0], [6.0, 4.0]),
        ([6.0, 4.0], [0.0, 4.0]),
        ([0.0, 4.0], [0.0, 0.0]),
    ] {
        walls.push(
            env.run(
                "archbuilder.wall.create",
                json!({"start": start, "end": end}),
            )
            .unwrap(),
        );
    }
    env.run(
        "archbuilder.window.place",
        json!({"wall": walls[0]["wall"], "distance": 3.0}),
    )
    .unwrap();
    env.run("archbuilder.room.place", json!({"points": [[3.0, 2.0]]}))
        .unwrap();
    let file = dir.join("energy.xml");
    let out = env
        .run(
            "archbuilder.file.export_gbxml",
            json!({"path": file.to_str().unwrap()}),
        )
        .unwrap();
    assert_eq!(out["spaces"], 1, "{out}");
    assert_eq!(out["surfaces"], 6, "{out}");
    assert_eq!(out["openings"], 1, "{out}");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("surfaceType=\"ExteriorWall\""));
    assert!(text.contains("openingType=\"FixedWindow\""));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn every_building_is_exported_and_comes_back() {
    let dir = std::env::temp_dir().join(format!("archbuilder-buildings-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let env = Env::new(&dir);
    let second = env
        .run("archbuilder.building.add", json!({"name": "Blok B"}))
        .unwrap();
    let first = {
        let snapshot = env.document.snapshot();
        let buildings = spatial::buildings(&snapshot);
        let original = buildings
            .iter()
            .find(|b| archbuilder_model::types::text(&b.values, 0) != Some("Blok B"))
            .unwrap();
        spatial::storeys(&snapshot, original.id)[0].storey.id
    };
    env.run(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [6.0, 0.0], "storey": first.to_string()}),
    )
    .unwrap();
    for y in [10.0, 14.0] {
        env.run(
            "archbuilder.wall.create",
            json!({"start": [0.0, y], "end": [6.0, y], "storey": second["storey"]}),
        )
        .unwrap();
    }
    // Walls per building, by the building's name.
    let walls = |env: &Env| {
        let snapshot = env.document.snapshot();
        let mut out: Vec<(String, usize)> = spatial::buildings(&snapshot)
            .iter()
            .map(|b| {
                let n = spatial::storeys(&snapshot, b.id)
                    .iter()
                    .map(|s| spatial::walls(&snapshot, s.storey.id).len())
                    .sum();
                let name = archbuilder_model::types::text(&b.values, 0).unwrap_or_default();
                (name.to_owned(), n)
            })
            .filter(|(_, n)| *n > 0)
            .collect();
        out.sort();
        out
    };
    let source = walls(&env);
    assert_eq!(source.len(), 2, "{source:?}");
    let file = dir.join("two.ifc");
    env.run(
        "archbuilder.file.export_ifc",
        json!({"path": file.to_str().unwrap()}),
    )
    .unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    assert_eq!(text.matches("=IFCBUILDING(").count(), 2);
    let read = || {
        let other = Env::new(&dir);
        other
            .run(
                "archbuilder.file.import_ifc",
                json!({"path": file.to_str().unwrap()}),
            )
            .unwrap();
        walls(&other)
    };
    let counts = |w: &[(String, usize)]| {
        let mut n: Vec<usize> = w.iter().map(|(_, n)| *n).collect();
        n.sort_unstable();
        n
    };
    // The records of the file, into a new project.
    assert_eq!(counts(&read()), counts(&source));
    // The same file as any IFC file: the records no longer match it.
    std::fs::write(&file, text.replacen("IFCWALL", "IFCWALL ", 1)).unwrap();
    assert_eq!(counts(&read()), counts(&source));
    std::fs::remove_dir_all(&dir).unwrap();
}

fn save(env: &Env, file: &std::path::Path) {
    let _ = std::fs::remove_file(file);
    let owner = arc_doc::package::LockOwner {
        user: "t".into(),
        host: "t".into(),
        application: "t".into(),
        time_unix_ms: 0,
    };
    arc_doc::package::Package::create(file, &arc_doc::package::Metadata::default(), &owner)
        .unwrap()
        .save_document(&env.document, &[], None, &mut |_| Ok(()))
        .unwrap();
}

/// The state of each issue of `env`, with how many elements it names.
fn issues(env: &Env) -> Vec<String> {
    use archbuilder_model::types::{self, ISSUE, issue};
    spatial::objects(&env.document.snapshot(), ISSUE)
        .iter()
        .map(|o| types::text(&o.values, issue::STATUS).unwrap().to_owned())
        .collect()
}

/// Follows a model saved by `write` through a move, taking it over and a column that goes.
fn follows(name: &str, write: impl Fn(&Env, &std::path::Path)) {
    use archbuilder_model::structural::Column;
    use archbuilder_model::types::{COLUMN, GRID, STOREY};
    let dir = std::env::temp_dir().join(format!("archbuilder-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(name);
    let source = Env::new(&dir);
    let make = |env: &Env, command: &str, params| env.run(command, params).unwrap();
    make(
        &source,
        "archbuilder.grid.create",
        json!({"start": [0.0, -1.0], "end": [0.0, 9.0], "label": "K1"}),
    );
    let mut columns = Vec::new();
    for x in [0.0, 5.0] {
        let made = make(
            &source,
            "archbuilder.column.create",
            json!({"at": [x, 0.0], "section": "40x40", "height": 3.0}),
        );
        columns.push(made["member"].as_str().unwrap().to_owned());
    }
    write(&source, &file);

    let host = Env::new(&dir);
    let link = make(
        &host,
        "archbuilder.link.add",
        json!({"path": file.to_str().unwrap(), "position": [10.0, 0.0, 0.0]}),
    )["link"]
        .clone();
    let count = |key: &str| spatial::objects(&host.document.snapshot(), key).len();
    let storeys = count(STOREY);
    assert!(
        host.run("archbuilder.link.take_over", json!({"link": link}))
            .is_err()
    );
    let made = make(&host, "archbuilder.link.follow", json!({"link": link}));
    // The storeys that stand here already are followed as they are.
    assert_eq!((count(GRID), count(COLUMN), count(STOREY)), (1, 2, storeys));
    assert_eq!(made["created"].as_array().unwrap().len(), 3);
    let at = || {
        let mut at: Vec<f64> = spatial::objects(&host.document.snapshot(), COLUMN)
            .iter()
            .map(|o| Column::from_values(&o.values).unwrap().at[0])
            .collect();
        at.sort_by(f64::total_cmp);
        at
    };
    let near = |a: Vec<f64>, b: [f64; 2]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 2e-3);
    assert!(near(at(), [10.0, 15.0]), "{:?}", at());
    assert!(issues(&host).is_empty());

    // What moves there is an issue here until it is taken over.
    make(
        &source,
        "archbuilder.modify.move",
        json!({"objects": [columns[1]], "displacement": [0.5, 0.0]}),
    );
    write(&source, &file);
    let read = make(&host, "archbuilder.link.reload", json!({"link": link}));
    assert_eq!(issues(&host), ["open"], "{read}");
    assert!(near(at(), [10.0, 15.0]));
    make(&host, "archbuilder.link.take_over", json!({"link": link}));
    assert!(near(at(), [10.0, 15.5]), "{:?}", at());
    assert_eq!(issues(&host), ["closed"]);

    // What goes there stays here, with an issue.
    let mut delete = Invocation::new("archbuilder.object.delete", json!({}));
    delete.selection = vec![columns[1].parse().unwrap()];
    Invoker::new(&source.registry)
        .invoke(&source.document, &source.session, delete)
        .unwrap();
    write(&source, &file);
    make(&host, "archbuilder.link.reload", json!({"link": link}));
    assert_eq!(count(COLUMN), 2);
    assert_eq!(issues(&host), ["open"]);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_linked_project_is_followed() {
    follows("followed.archb", save);
}

#[test]
fn a_linked_ifc_file_is_followed() {
    follows("followed.ifc", |env, file| {
        env.run(
            "archbuilder.file.export_ifc",
            json!({"path": file.to_str().unwrap()}),
        )
        .unwrap();
    });
}

#[test]
fn a_mesh_file_is_placed_with_its_colors_unit_and_upward_axis() {
    let dir = std::env::temp_dir().join(format!("archbuilder-model-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let close = |a: [f64; 3], b: [f64; 3]| {
        assert!((0..3).all(|k| (a[k] - b[k]).abs() < 1e-3), "{a:?} {b:?}");
    };
    // Two triangles in centimeters, 100 wide, 60 deep and 80 high with the second axis up.
    let chair = dir.join("chair.obj");
    std::fs::write(
        &chair,
        "mtllib chair.mtl\nv 0 0 0\nv 100 0 0\nv 100 80 0\nv 0 0 -60\n\
         usemtl wood\nf 1 2 3\nusemtl glass\nf 1 4 2\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("chair.mtl"),
        "newmtl wood\nKd 0.5 0.25 0\nnewmtl glass\nKd 0 0 1\nd 0.5\n",
    )
    .unwrap();
    let env = Env::new(&dir);
    let add = |path: &std::path::Path| -> ObjectId {
        let made = env.run(
            "archbuilder.link.add",
            json!({"path": path.to_str().unwrap()}),
        );
        made.unwrap()["link"].as_str().unwrap().parse().unwrap()
    };
    let id = add(&chair);
    let values = |id| {
        let snapshot = env.document.snapshot();
        spatial::get(&snapshot, id).unwrap().values.clone()
    };
    let (lo, hi) = link::bounds(&values(id)).unwrap();
    close(lo, [0.0, 0.0, 0.0]);
    close(hi, [1.0, 0.6, 0.8]);
    let parts = link::by_color(&link::placed(&values(id)).unwrap());
    let colors: Vec<_> = parts.iter().map(|(c, _)| c.unwrap()).collect();
    for (at, expected) in [[0.5, 0.25, 0.0, 1.0], [0.0, 0.0, 1.0, 0.5]]
        .iter()
        .enumerate()
    {
        assert!((0..4).all(|k| (colors[at][k] - expected[k]).abs() < 0.01));
    }
    // It goes into a mesh file of the project again, with its materials.
    let out = dir.join("out.obj");
    env.run(
        "archbuilder.file.export_mesh",
        json!({"path": out.to_str().unwrap()}),
    )
    .unwrap();
    assert!(
        std::fs::read_to_string(&out)
            .unwrap()
            .contains("model-804000ff")
    );

    // glTF is in meters with the second axis up; a node moves and doubles its mesh.
    let lamp = dir.join("lamp.gltf");
    let mut buffer = Vec::new();
    for v in [0.0_f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
        buffer.extend(v.to_le_bytes());
    }
    std::fs::write(dir.join("lamp data.bin"), &buffer).unwrap();
    let text = json!({
        "asset": {"version": "2.0"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0, "translation": [3.0, 0.0, 0.0], "scale": [2.0, 2.0, 2.0]}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3",
            "min": [0, 0, 0], "max": [1, 1, 0]}],
        "bufferViews": [{"buffer": 0, "byteLength": 36}],
        "buffers": [{"uri": "lamp%20data.bin", "byteLength": 36}],
    });
    std::fs::write(&lamp, text.to_string()).unwrap();
    let id = add(&lamp);
    let (lo, hi) = link::bounds(&values(id)).unwrap();
    close(lo, [3.0, 0.0, 0.0]);
    close(hi, [5.0, 0.0, 2.0]);
    // A file that is no model is refused.
    let bad = dir.join("bad.glb");
    std::fs::write(&bad, b"nothing").unwrap();
    let error = env
        .run(
            "archbuilder.link.add",
            json!({"path": bad.to_str().unwrap()}),
        )
        .unwrap_err();
    assert_eq!(error.code(), "ab.io.link_unreadable");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_map_file_puts_the_neighbors_around_the_project() {
    let dir = std::env::temp_dir().join(format!("archbuilder-map-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Three houses of 0.0001 degrees, the middle one where the project stands, and a street.
    let house = |west: f64, tags: Json| {
        let (e, s, n) = (west + 1.0e-4, 41.0100, 41.0101);
        json!({"type": "Feature", "properties": tags, "geometry": {"type": "Polygon",
            "coordinates": [[[west, s], [e, s], [e, n], [west, n], [west, s]]]}})
    };
    let map = json!({"type": "FeatureCollection", "features": [
        house(28.9698, json!({"building": "yes", "building:levels": "5"})),
        house(28.96995, json!({"building": "house", "height": 40})),
        house(28.9701, json!({"building": "yes", "height": "9 m"})),
        {"type": "Feature", "properties": {"highway": "residential"}, "geometry":
            {"type": "LineString", "coordinates": [[28.9698, 41.0099], [28.9702, 41.0099]]}},
        {"type": "Feature", "properties": null, "geometry": null},
    ]});
    let file = dir.join("site.geojson");
    std::fs::write(&file, map.to_string()).unwrap();
    let env = Env::new(&dir);
    for (a, b) in [([-3.0, 2.0], [3.0, 2.0]), ([-3.0, 8.0], [3.0, 8.0])] {
        env.run("archbuilder.wall.create", json!({"start": a, "end": b}))
            .unwrap();
    }
    let path = file.to_str().unwrap();
    let made = env
        .run("archbuilder.link.add", json!({"path": path}))
        .unwrap();
    let id: ObjectId = made["link"].as_str().unwrap().parse().unwrap();
    let values = || {
        let snapshot = env.document.snapshot();
        spatial::get(&snapshot, id).unwrap().values.clone()
    };
    // 0.0004 degrees of longitude are 33.7 m here; the house of the project itself is left out.
    let (lo, hi) = link::bounds(&values()).unwrap();
    assert!((hi[0] - lo[0] - 39.7).abs() < 0.5, "{lo:?} {hi:?}");
    assert!((lo[0] + hi[0]).abs() < 0.5, "{lo:?} {hi:?}");
    assert!((hi[2] - 15.0).abs() < 0.01, "{hi:?}");
    let place = link::map_place(&values()).unwrap();
    assert!((place[0] - 28.97).abs() < 0.01 && (place[1] - 41.01).abs() < 0.01);
    env.run(
        "archbuilder.link.reload",
        json!({"link": made["link"], "path": path}),
    )
    .unwrap();
    assert_eq!(link::bounds(&values()).unwrap(), (lo, hi));

    // The linked map says which part of a height file is the ground of the project.
    let step = 0.001;
    let rows: Vec<String> = (0..21)
        .map(|row| {
            let row: Vec<String> = (0..21).map(|c| format!("{}", 100 + row + c)).collect();
            row.join(" ")
        })
        .collect();
    let heights = dir.join("ground.asc");
    std::fs::write(
        &heights,
        format!(
            "ncols 21\nnrows 21\nxllcenter 28.96\nyllcenter 41.0\ncellsize {step}\n{}\n",
            rows.join("\n")
        ),
    )
    .unwrap();
    let ground = env
        .run(
            "archbuilder.terrain.import_points",
            json!({"path": heights.to_str().unwrap(), "radius": 250}),
        )
        .unwrap();
    let ground: ObjectId = ground["element"].as_str().unwrap().parse().unwrap();
    let snapshot = env.document.snapshot();
    let terrain = archbuilder_model::topo::Terrain::from_values(
        &spatial::get(&snapshot, ground).unwrap().values,
    )
    .unwrap();
    // Six by five steps of 84 by 111 m lie within the radius; the ground at the origin is zero.
    assert!((20..=30).contains(&terrain.points.len()), "{terrain:?}");
    let origin = terrain
        .points
        .iter()
        .min_by(|a, b| a[0].hypot(a[1]).total_cmp(&b[0].hypot(b[1])));
    assert!(origin.unwrap()[2].abs() < 1e-9);

    let out = dir.join("points.csv");
    let written = env
        .run(
            "archbuilder.file.export_setout",
            json!({"path": out.to_str().unwrap()}),
        )
        .unwrap();
    assert_eq!(written["points"], 4);
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.contains(";-3.000;2.000;0.000\r\n"), "{text}");
    std::fs::remove_dir_all(&dir).unwrap();
}
