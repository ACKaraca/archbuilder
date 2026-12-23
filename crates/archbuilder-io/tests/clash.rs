//! The interference check, the issues it records and their BCF round trip.

#![allow(clippy::unwrap_used, reason = "test code")]

use std::sync::Arc;

use arc_command::roots::Roots;
use arc_command::{Invocation, Invoker, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_model::spatial;
use archbuilder_model::types::{self, ISSUE};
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

    fn wall(&self, start: [f64; 2], end: [f64; 2]) {
        self.run(
            "archbuilder.wall.create",
            json!({"start": start, "end": end}),
        )
        .unwrap();
    }

    fn count(&self, params: Json) -> u64 {
        self.run("archbuilder.model.interference", params).unwrap()["count"]
            .as_u64()
            .unwrap()
    }

    fn issues(&self) -> usize {
        spatial::objects(&self.document.snapshot(), ISSUE).len()
    }
}

#[test]
fn walls_that_cross_clash_walls_apart_do_not_and_issues_round_trip_as_bcf() {
    let dir = std::env::temp_dir().join(format!("archbuilder-clash-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let env = Env::new(&dir);
    env.wall([0.0, 0.0], [6.0, 0.0]);
    env.wall([0.0, 3.0], [6.0, 3.0]);
    assert_eq!(env.count(json!({})), 0);
    // A door in its wall is no clash.
    let wall = spatial::objects(&env.document.snapshot(), types::WALL)[0].id;
    env.run(
        "archbuilder.door.place",
        json!({"wall": wall.to_string(), "distance": 1.5}),
    )
    .unwrap();
    assert_eq!(env.count(json!({})), 0);
    // Two walls a meter apart are a clearance clash only.
    assert_eq!(env.count(json!({"clearance": 0.5})), 0);
    assert!(env.count(json!({"clearance": 4.0, "first": ["wall"], "second": ["wall"]})) > 0);
    // A column through each wall overlaps it.
    for y in [0.0, 3.0] {
        env.run("archbuilder.column.create", json!({"at": [4.0, y]}))
            .unwrap();
    }
    assert_eq!(env.count(json!({})), 2);
    assert_eq!(env.count(json!({"first": ["door"]})), 0);
    assert!(
        env.run("archbuilder.model.interference", json!({"tolerance": -1.0}))
            .is_err()
    );
    assert!(
        env.run(
            "archbuilder.model.interference",
            json!({"first": ["nothing"]})
        )
        .is_err()
    );

    env.run("archbuilder.issue.from_clashes", json!({}))
        .unwrap();
    env.run("archbuilder.issue.from_clashes", json!({}))
        .unwrap();
    assert_eq!(env.issues(), 2);
    let first = spatial::objects(&env.document.snapshot(), ISSUE)[0].id;
    env.run(
        "archbuilder.issue.set",
        json!({"issue": first.to_string(), "status": "closed", "note": "moved <x> & y"}),
    )
    .unwrap();
    assert!(
        env.run(
            "archbuilder.issue.set",
            json!({"issue": first.to_string(), "status": "perhaps"})
        )
        .is_err()
    );
    let file = dir.join("issues.bcf");
    let path = json!({"path": file.to_str().unwrap()});
    env.run("archbuilder.file.export_bcf", path.clone())
        .unwrap();
    // Reading the file back changes nothing; after a delete it restores the issue.
    env.run("archbuilder.file.import_bcf", path.clone())
        .unwrap();
    assert_eq!(env.issues(), 2);
    env.run(
        "archbuilder.issue.delete",
        json!({"issue": first.to_string()}),
    )
    .unwrap();
    assert_eq!(env.issues(), 1);
    env.run("archbuilder.file.import_bcf", path).unwrap();
    let s = env.document.snapshot();
    let back = spatial::objects(&s, ISSUE)
        .into_iter()
        .find(|o| types::text(&o.values, types::issue::STATUS) == Some("closed"))
        .unwrap();
    assert_eq!(
        types::text(&back.values, types::issue::NOTE),
        Some("moved <x> & y")
    );
    assert_eq!(archbuilder_io::issue::elements_of(&back.values).len(), 2);
    assert!(types::meters(&back.values, types::issue::X).is_some());
    env.run("archbuilder.history.undo", json!({})).ok();
    std::fs::write(&file, b"not a zip").unwrap();
    assert!(
        env.run(
            "archbuilder.file.import_bcf",
            json!({"path": file.to_str().unwrap()})
        )
        .is_err()
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_requirements_file_names_the_walls_that_fail_it() {
    let dir = std::env::temp_dir().join(format!("archbuilder-ids-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let env = Env::new(&dir);
    env.wall([0.0, 0.0], [6.0, 0.0]);
    let spec = |name: &str| {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<ids xmlns="http://standards.buildingsmart.org/IDS" xmlns:xs="http://www.w3.org/2001/XMLSchema">
  <info><title>Walls</title></info>
  <specifications>
    <specification name="{name}" ifcVersion="IFC4">
      <applicability minOccurs="0" maxOccurs="unbounded">
        <entity><name><simpleValue>IFCWALL</simpleValue></name></entity>
      </applicability>
      <requirements>
        <attribute cardinality="required"><name><simpleValue>{name}</simpleValue></name></attribute>
      </requirements>
    </specification>
  </specifications>
</ids>"#
        )
    };
    let file = dir.join("walls.ids");
    let path = json!({"path": file.to_str().unwrap()});
    std::fs::write(&file, spec("Name")).unwrap();
    let passed = env
        .run("archbuilder.model.check_ids", path.clone())
        .unwrap();
    assert_eq!(passed["passed"], json!(true), "{passed}");
    std::fs::write(&file, spec("Description")).unwrap();
    let failed = env
        .run("archbuilder.model.check_ids", path.clone())
        .unwrap();
    assert_eq!(failed["passed"], json!(false), "{failed}");
    let wall = spatial::objects(&env.document.snapshot(), types::WALL)[0].id;
    assert_eq!(
        failed["specifications"][0]["failures"][0]["element"],
        json!(wall.to_string())
    );
    env.run("archbuilder.issue.from_ids", path.clone()).unwrap();
    env.run("archbuilder.issue.from_ids", path.clone()).unwrap();
    assert_eq!(env.issues(), 1);
    std::fs::write(&file, "nonsense").unwrap();
    assert!(env.run("archbuilder.model.check_ids", path).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}
