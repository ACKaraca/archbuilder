//! What is extracted again when a join or a cut is made, and when a partner changes
//! (`archbuilder_model::bodies`): a body that gives way to another is derived from it.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::sync::Arc;

use arc_base::ObjectId;
use arc_command::{Invocation, Invoker, Permission, Session, Surface};
use arc_doc::events::{ChangeGroups, Changes};
use arc_doc::graph::Evaluators;
use arc_doc::schema::TypeKey;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder::{extract_structure, extract_wall};
use archbuilder_model::types::{BEAM, BODY_CUT, BODY_JOIN, COLUMN};
use serde_json::{Value as Json, json};

struct Rig {
    document: Document,
    registry: arc_command::Registry,
    session: Session,
}

impl Rig {
    fn new() -> Self {
        let document = Document::open(
            Snapshot::empty(Arc::new(archbuilder_commands::types().unwrap())),
            Arc::new(Evaluators::new()),
            DocumentConfig {
                workers: 0,
                ..DocumentConfig::default()
            },
        )
        .unwrap();
        archbuilder_commands::install(&document);
        let rig = Self {
            document,
            registry: archbuilder_commands::registry().unwrap(),
            session: Session::new(Surface::CommandLine, [Permission::Read, Permission::Edit]),
        };
        rig.run("archbuilder.project.new", json!({}));
        rig
    }

    fn run(&self, command: &str, params: Json) -> Json {
        Invoker::new(&self.registry)
            .invoke(
                &self.document,
                &self.session,
                Invocation {
                    seed: 99,
                    ..Invocation::new(command, params)
                },
            )
            .unwrap()
            .value
    }

    fn made(&self, command: &str, params: Json, field: &str) -> ObjectId {
        self.run(command, params)[field]
            .as_str()
            .unwrap()
            .parse()
            .unwrap()
    }
}

fn changed(key: &str, group: ChangeGroups) -> Changes {
    Changes::Listed([(TypeKey::new(key).unwrap(), group)].into())
}

fn created(key: &str, id: ObjectId) -> Changes {
    changed(
        key,
        ChangeGroups {
            created: [id].into(),
            ..ChangeGroups::default()
        },
    )
}

fn modified(key: &str, id: ObjectId) -> Changes {
    changed(
        key,
        ChangeGroups {
            modified: [id].into(),
            ..ChangeGroups::default()
        },
    )
}

fn deleted(key: &str, id: ObjectId) -> Changes {
    changed(
        key,
        ChangeGroups {
            deleted: [id].into(),
            ..ChangeGroups::default()
        },
    )
}

#[test]
fn a_join_a_cut_and_a_changed_partner_extract_the_bodies_that_give_way_again() {
    let rig = Rig::new();
    let wall = rig.made(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [5.0, 0.0], "thickness": 0.2, "height": 3.0}),
        "wall",
    );
    let column = rig.made(
        "archbuilder.column.create",
        json!({"at": [2.5, 0.0], "section": "40x40", "height": 3.0}),
        "member",
    );
    let other = rig.made(
        "archbuilder.column.create",
        json!({"at": [4.0, 0.0], "section": "40x40", "height": 3.0}),
        "member",
    );
    let beam = rig.made(
        "archbuilder.beam.create",
        json!({"start": [4.0, -2.0], "end": [4.0, 2.0], "section": "30x50"}),
        "member",
    );
    let pair = |a: ObjectId, b: ObjectId| json!({"first": a, "second": b});
    rig.run("archbuilder.body.join", pair(wall, column));
    rig.run("archbuilder.body.cut", pair(other, beam));
    let s = rig.document.snapshot();
    let record = |key: &str| archbuilder_model::spatial::objects(&s, key)[0].id;
    // A record made, changed (a swap) or deleted: no wall changed, and the wall and the columns
    // are extracted again.
    for change in [
        created(BODY_JOIN, record(BODY_JOIN)),
        modified(BODY_JOIN, record(BODY_JOIN)),
        deleted(BODY_JOIN, record(BODY_JOIN)),
        created(BODY_CUT, record(BODY_CUT)),
        deleted(BODY_CUT, record(BODY_CUT)),
    ] {
        assert!(
            extract_wall::dependents(&s, &change).contains(&wall),
            "{change:?}"
        );
        let members = extract_structure::dependents(&s, &change);
        assert!(
            members.contains(&column) && members.contains(&other),
            "{change:?}"
        );
    }
    // A partner moved: the wall follows its column, the column its beam.
    assert!(extract_wall::dependents(&s, &modified(COLUMN, column)).contains(&wall));
    assert!(extract_structure::dependents(&s, &modified(BEAM, beam)).contains(&other));
    // A column that no wall gives way to extracts no wall.
    rig.run("archbuilder.body.separate", pair(wall, column));
    rig.run("archbuilder.body.remove_cut", pair(other, beam));
    let s = rig.document.snapshot();
    let left: Vec<ObjectId> = archbuilder_model::bodies::joins(&s)
        .iter()
        .filter(|j| archbuilder_model::bodies::is_active(&s, j))
        .map(|j| j.id)
        .collect();
    assert!(left.is_empty());
}

#[test]
fn an_overlap_is_hatched_on_screen_until_it_is_joined_or_left() {
    use archbuilder::geometry_tools::GeometryTools;
    use archbuilder::overlap_view::{hatches, shown};
    let rig = Rig::new();
    let wall = rig.made(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [5.0, 0.0], "thickness": 0.2, "height": 3.0}),
        "wall",
    );
    assert!(hatches(&rig.document.snapshot()).is_empty());
    let column = rig.made(
        "archbuilder.column.create",
        json!({"at": [2.5, 0.0], "section": "40x40", "height": 3.0}),
        "member",
    );
    // One hatch for the pair: the outline of the shared space, 0.4 by 0.2, and the lines
    // across it.
    let made = hatches(&rig.document.snapshot());
    assert_eq!(made.len(), 1);
    assert!(made[0].bodies.contains(&wall) && made[0].bodies.contains(&column));
    let drawn = shown(&made, &|_| true);
    assert!(drawn.len() > 5, "{}", drawn.len());
    for overlay in &drawn {
        let arc_ui::ProductOverlay::Path { points, dashed } = overlay else {
            panic!("{overlay:?}");
        };
        assert!(!dashed);
        for p in points {
            assert!((2.3 - 1e-9..=2.7 + 1e-9).contains(&p.x), "{p:?}");
            assert!((-0.1 - 1e-9..=0.1 + 1e-9).contains(&p.y), "{p:?}");
        }
    }
    // A view that does not show one of the two bodies has no hatch of the pair.
    assert!(shown(&made, &|id| id != column).is_empty());
    assert!(shown(&made, &|id| id != wall).is_empty());
    // The tools keep the hatch of the revision and of what the view shows: hidden for the
    // moment it goes, shown again it is back, without a move of the pointer.
    let mut tools = GeometryTools::new();
    let s = rig.document.snapshot();
    tools.see(&s, &|_| true);
    assert_eq!(tools.hatch().len(), drawn.len());
    tools.see(&s, &|id| id != column);
    assert!(tools.hatch().is_empty());
    tools.see(&s, &|_| true);
    assert_eq!(tools.hatch().len(), drawn.len());
    // Left apart or joined, the pair has no hatch; after an undo it has one again.
    let pair = json!({"first": wall, "second": column});
    rig.run("archbuilder.body.leave", pair.clone());
    tools.see(&rig.document.snapshot(), &|_| true);
    assert!(tools.hatch().is_empty());
    rig.document.undo().wait().unwrap();
    tools.see(&rig.document.snapshot(), &|_| true);
    assert_eq!(tools.hatch().len(), drawn.len());
    rig.run("archbuilder.body.join", pair);
    assert!(hatches(&rig.document.snapshot()).is_empty());
}

#[test]
fn a_painted_region_is_a_surface_of_its_own_in_3d_and_extracts_its_wall_again() {
    use archbuilder_model::types::FACE_REGION;
    let rig = Rig::new();
    let wall = rig.made(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [5.0, 0.0], "thickness": 0.2, "height": 3.0}),
        "wall",
    );
    let meshes = |rig: &Rig| {
        let s = rig.document.snapshot();
        let object = archbuilder_model::spatial::get(&s, wall).unwrap();
        extract_wall::extract_wall(&s, &object, &arc_base::Cancel::new())
            .unwrap()
            .items
            .len()
    };
    let plain = meshes(&rig);
    let made = rig.run(
        "archbuilder.face.region",
        json!({"host": wall, "face": "exterior", "material": "Tile",
               "outline": [[1.0, 0.0], [3.0, 0.0], [3.0, 1.0], [1.0, 1.0]]}),
    );
    // One mesh more: the band, which is drawn in the color of its material.
    assert_eq!(meshes(&rig), plain + 1);
    // A region made, changed or deleted extracts the wall again.
    let region: ObjectId = made["regions"][0].as_str().unwrap().parse().unwrap();
    let s = rig.document.snapshot();
    for change in [
        created(FACE_REGION, region),
        modified(FACE_REGION, region),
        deleted(FACE_REGION, region),
    ] {
        assert!(
            extract_wall::dependents(&s, &change).contains(&wall),
            "{change:?}"
        );
    }
}
