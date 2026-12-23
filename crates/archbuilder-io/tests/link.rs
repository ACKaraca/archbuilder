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
}

impl Env {
    fn new(dir: &std::path::Path) -> Self {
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
        };
        env.run("archbuilder.project.new", json!({})).unwrap();
        env
    }

    fn run(&self, command: &str, params: Json) -> arc_base::Result<Json> {
        Invoker::new(&self.registry)
            .invoke(
                &self.document,
                &self.session,
                Invocation::new(command, params),
            )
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
