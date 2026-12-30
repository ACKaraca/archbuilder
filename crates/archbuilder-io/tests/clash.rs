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

#[test]
fn a_check_keeps_up_the_issues_it_made() {
    let dir = std::env::temp_dir().join(format!("archbuilder-track-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let env = Env::new(&dir);
    let column = |x: f64| {
        env.run(
            "archbuilder.column.create",
            json!({"at": [x, 0.0], "section": "40x40", "height": 3.0}),
        )
        .unwrap()["member"]
            .clone()
    };
    let (a, b) = (column(0.0), column(0.2));
    let check = || {
        env.run("archbuilder.issue.from_clashes", json!({}))
            .unwrap()
    };
    let shift = |x: f64| {
        env.run(
            "archbuilder.modify.move",
            json!({"objects": [b], "displacement": [x, 0.0]}),
        )
        .unwrap();
    };
    let len = |v: &Json, key: &str| v[key].as_array().unwrap().len();
    let made = check();
    assert_eq!(len(&made, "issues"), 1);
    let issue = made["issues"][0].clone();
    shift(5.0);
    assert_eq!(len(&check(), "closed"), 1);
    shift(-5.0);
    assert_eq!(len(&check(), "reopened"), 1);
    // An accepted one stays so while the clash is there.
    let set = |params: Json| env.run("archbuilder.issue.set", params);
    set(json!({"issues": [issue], "status": "accepted"})).unwrap();
    let again = check();
    assert_eq!(
        ["issues", "reopened", "closed"].map(|k| len(&again, k)),
        [0; 3]
    );
    assert!(set(json!({"status": "closed"})).is_err());
    assert!(set(json!({"issue": issue, "status": "maybe"})).is_err());

    // Clashes with one element in common stand together.
    let id = |v: &Json| v.as_str().unwrap().parse::<arc_base::ObjectId>().unwrap();
    let mut ids = [id(&a), id(&b), id(&column(9.0))];
    ids.sort();
    let [a, b, c] = ids;
    let groups = archbuilder_io::issue::groups(&[
        (c, vec![a, b]),
        (b, vec![a, c]),
        (
            a,
            vec![
                b,
                archbuilder_model::spatial::project(&env.document.snapshot())
                    .unwrap()
                    .id,
            ],
        ),
    ]);
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0], (Some(a), vec![c, b]));
    assert_eq!(groups[1], (None, vec![a]));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_rules_of_the_project_become_a_file_and_find_what_is_missing() {
    let dir = std::env::temp_dir().join(format!("archbuilder-rules-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let env = Env::new(&dir);
    env.wall([0.0, 0.0], [6.0, 0.0]);
    env.wall([0.0, 3.0], [6.0, 3.0]);
    let check = || env.run("archbuilder.issue.from_requirements", json!({}));
    let file = dir.join("own.ids");
    let path = json!({"path": file.to_str().unwrap()});
    // There is nothing to check or write before the first rule.
    assert!(check().is_err());
    assert!(
        env.run("archbuilder.file.export_ids", path.clone())
            .is_err()
    );
    for rule in [
        json!({"category": "wall", "kind": "classification", "set": "Our Codes", "value": "21.1|21.2"}),
        json!({"category": "wall", "kind": "attribute", "name": "Name"}),
        json!({"category": "wall", "set": "Pset_WallCommon", "name": "IsExternal"}),
    ] {
        env.run("archbuilder.requirement.set", rule).unwrap();
    }
    let written = env
        .run("archbuilder.file.export_ids", path.clone())
        .unwrap();
    assert_eq!(written["specifications"], json!(3));
    // Only the codes are missing.
    check().unwrap();
    assert_eq!(env.issues(), 1);
    let walls = spatial::objects(&env.document.snapshot(), types::WALL);
    let give = |holder: &str, code: &str| {
        let params = json!({"holders": [holder], "system": "Our Codes", "code": code});
        env.run("archbuilder.classification.set", params).unwrap()
    };
    // The code of a wall goes before that of all walls, and it is one that is not allowed.
    give("wall", "21.1");
    give(&walls[0].id.to_string(), "99");
    let failed = env
        .run("archbuilder.model.check_ids", path.clone())
        .unwrap();
    let missing: Vec<_> = failed["specifications"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|s| s["failures"].as_array().unwrap())
        .map(|f| f["element"].clone())
        .collect();
    assert_eq!(missing, [json!(walls[0].id.to_string())], "{failed}");
    give(&walls[0].id.to_string(), "21.2");
    let passed = env.run("archbuilder.model.check_ids", path).unwrap();
    assert_eq!(passed["passed"], json!(true), "{passed}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_dwelling_is_held_against_the_building_code_and_a_finding_is_recorded_once() {
    let dir = std::env::temp_dir();
    let env = Env::new(&dir);
    // A bedroom 2 m wide without a window, a hall of about 1 m and a living room.
    for (a, b) in [
        ([0.0, 0.0], [9.0, 0.0]),
        ([9.0, 0.0], [9.0, 4.0]),
        ([9.0, 4.0], [0.0, 4.0]),
        ([0.0, 4.0], [0.0, 0.0]),
        ([3.3, 0.0], [3.3, 4.0]),
    ] {
        env.wall(a, b);
    }
    let made = env
        .run(
            "archbuilder.wall.create",
            json!({"start": [2.2, 0.0], "end": [2.2, 4.0]}),
        )
        .unwrap();
    env.run(
        "archbuilder.door.place",
        json!({"wall": made["wall"], "distance": 2.0, "width": 0.8, "height": 2.0}),
    )
    .unwrap();
    for (name, at) in [
        ("Yatak Odası", [1.0, 2.0]),
        ("Hol", [2.75, 2.0]),
        ("Salon", [6.0, 2.0]),
    ] {
        let room = env
            .run("archbuilder.room.place", json!({"points": [at]}))
            .unwrap()["rooms"][0]
            .clone();
        env.run(
            "archbuilder.object.rename",
            json!({"object": room, "name": name}),
        )
        .unwrap();
    }
    let found = || {
        use archbuilder_model::building_code::{Rules, Topic, check};
        let s = env.document.snapshot();
        check(&s, &Rules::default())
            .into_iter()
            .map(|f| (f.topic, f.name))
            .collect::<Vec<(Topic, String)>>()
    };
    use archbuilder_model::building_code::Topic;
    let all = found();
    for (topic, name) in [
        (Topic::Area, "Yatak Odası"),
        (Topic::Side, "Yatak Odası"),
        (Topic::Light, "Yatak Odası"),
        (Topic::Light, "Salon"),
        (Topic::Hall, "Hol"),
        (Topic::Missing, "kitchen"),
        (Topic::Missing, "bath"),
    ] {
        assert!(
            all.contains(&(topic, name.to_owned())),
            "{topic:?} {name}: {all:?}"
        );
    }
    let count = |t: Topic| all.iter().filter(|f| f.0 == t).count();
    assert_eq!((count(Topic::Door), count(Topic::DoorHeight)), (1, 1));
    // The living room is large, wide and high enough, and one dwelling needs no elevator.
    assert!(!all.contains(&(Topic::Area, "Salon".to_owned())), "{all:?}");
    assert_eq!((count(Topic::Height), count(Topic::Elevator)), (0, 0));
    let issues = |params: Json| {
        let made = env.run("archbuilder.issue.from_code", params).unwrap();
        made["issues"].as_array().unwrap().len()
    };
    assert_eq!(issues(json!({})), all.len());
    assert_eq!(issues(json!({})), 0);
    assert!(
        env.run("archbuilder.issue.from_code", json!({"window": 2.0}))
            .is_err()
    );
}

#[test]
fn own_rules_take_filters_and_an_issue_keeps_its_remarks_in_a_file() {
    let dir = std::env::temp_dir().join(format!("archbuilder-own-rules-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let env = Env::new(&dir);
    let named = |name: &str, y: f64| {
        env.run(
            "archbuilder.wall.create",
            json!({"start": [0.0, y], "end": [6.0, y], "name": name}),
        )
        .unwrap();
        env.run("archbuilder.column.create", json!({"at": [4.0, y]}))
            .unwrap();
    };
    named("Outer", 0.0);
    named("Inner", 3.0);
    env.run(
        "archbuilder.view_filter.create",
        json!({"name": "Outer walls", "categories": ["wall"], "rule": "name == \"Outer\""}),
    )
    .unwrap();
    let save = |params: Json| env.run("archbuilder.clash_rule.save", params);
    save(
        json!({"name": "Outer and columns", "first": ["wall"], "first_filter": "Outer walls",
        "second": ["column"]}),
    )
    .unwrap();
    save(json!({"name": "Far", "first": ["wall"], "second": ["wall"], "clearance": 4.0})).unwrap();
    assert!(save(json!({"name": "Lost", "first_filter": "No such filter"})).is_err());
    assert_eq!(env.count(json!({"rules": ["outer and columns"]})), 1);
    assert_eq!(env.count(json!({"rules": ["Far"]})), 1);
    assert_eq!(env.count(json!({"rules": ["Far", "Outer and columns"]})), 2);
    let find = |params: Json| env.run("archbuilder.issue.from_clashes", params);
    assert!(find(json!({"rules": ["Far"], "clearance": 1.0})).is_err());
    let made = find(json!({"rules": ["Outer and columns", "Far"]})).unwrap();
    assert_eq!(made["issues"].as_array().unwrap().len(), 2);
    let issue = made["issues"][0].clone();
    let set = |params: Json| env.run("archbuilder.issue.set", params);
    set(
        json!({"issue": issue, "assignee": "Site <1>", "due": "2027-02-01",
        "remark": "Move it & check", "author": "A"}),
    )
    .unwrap();
    set(json!({"issue": issue, "remark": "Moved", "author": "B"})).unwrap();
    assert!(set(json!({"issue": issue, "due": "2027-02-30"})).is_err());
    let read = || {
        let s = env.document.snapshot();
        let id = issue.as_str().unwrap().parse().unwrap();
        let o = spatial::get(&s, id).unwrap();
        let text = |at| types::text(&o.values, at).map(str::to_owned);
        let remarks = archbuilder_model::coordination::remarks(
            &text(types::issue::REMARKS).unwrap_or_default(),
        );
        let said: Vec<_> = remarks.into_iter().map(|r| (r.author, r.text)).collect();
        (text(types::issue::ASSIGNEE), text(types::issue::DUE), said)
    };
    let before = read();
    assert_eq!(before.2.len(), 2);
    let file = dir.join("issues.bcf");
    let path = json!({"path": file.to_str().unwrap()});
    env.run("archbuilder.file.export_bcf", path.clone())
        .unwrap();
    set(json!({"issue": issue, "assignee": "", "due": "", "drop_remark": 0})).unwrap();
    assert_eq!(
        read(),
        (None, None, vec![("B".to_owned(), "Moved".to_owned())])
    );
    env.run("archbuilder.file.import_bcf", path).unwrap();
    assert_eq!(read(), before);
    // Every issue has its picture in the file.
    let bytes = std::fs::read(&file).unwrap();
    let mut archive =
        arc_io_common::zip::ZipArchive::open(&bytes, &arc_io_common::ReadOptions::default())
            .unwrap();
    let pictures: Vec<usize> = (0..archive.entries().len())
        .filter(|i| archive.entries()[*i].name.ends_with("snapshot.png"))
        .collect();
    assert_eq!(pictures.len(), 2);
    let png = archive.read_entry(pictures[0]).unwrap();
    assert!(png.starts_with(b"\x89PNG"));
    std::fs::remove_dir_all(&dir).unwrap();
}
