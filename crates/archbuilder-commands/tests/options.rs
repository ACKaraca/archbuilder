//! Design options: two alternatives of a wall, shown one at a time, and accepting the primary.

#![allow(clippy::unwrap_used, reason = "test code")]

use std::sync::Arc;

use arc_command::{Invocation, Invoker, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_model::spatial;
use archbuilder_model::types::{DOOR, OPTION, OPTION_SET, WALL};
use serde_json::{Value as Json, json};

struct Env {
    document: Document,
    session: Session,
    registry: arc_command::Registry,
}

impl Env {
    fn new() -> Self {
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
        let env = Self {
            document,
            session: Session::new(Surface::Ui, [Permission::Read, Permission::Edit]),
            registry: archbuilder_commands::registry().unwrap(),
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

    fn count(&self, key: &str) -> usize {
        spatial::objects(&self.document.snapshot(), key).len()
    }

    fn all(&self, key: &str) -> usize {
        spatial::objects_raw(&self.document.snapshot(), key).len()
    }

    fn wall(&self, y: f64) {
        self.run(
            "archbuilder.wall.create",
            json!({"start": [0.0, y], "end": [6.0, y]}),
        )
        .unwrap();
    }
}

#[test]
fn the_model_shows_one_option_of_a_set_and_accept_keeps_the_primary() {
    let env = Env::new();
    env.wall(0.0);
    let made = env
        .run("archbuilder.design_option.create_set", json!({}))
        .unwrap();
    let (set, one) = (made["set"].clone(), made["option"].clone());
    let two = env
        .run("archbuilder.design_option.create", json!({"set": set}))
        .unwrap()["option"]
        .clone();

    env.run("archbuilder.design_option.edit", json!({"option": one}))
        .unwrap();
    env.wall(3.0);
    env.run("archbuilder.design_option.edit", json!({"option": two}))
        .unwrap();
    env.wall(5.0);
    let second = spatial::objects(&env.document.snapshot(), WALL)
        .into_iter()
        .max_by_key(|o| o.id)
        .unwrap()
        .id;
    env.run(
        "archbuilder.door.place",
        json!({"wall": second.to_string(), "distance": 2.0}),
    )
    .unwrap();
    // The main wall and the edited option's wall, with its door.
    assert_eq!((env.count(WALL), env.all(WALL), env.count(DOOR)), (2, 3, 1));

    env.run("archbuilder.design_option.show", json!({"option": one}))
        .unwrap();
    assert_eq!((env.count(WALL), env.count(DOOR), env.all(DOOR)), (2, 0, 1));
    // Editing stopped with it: a new wall is in the main model, visible under both.
    env.wall(8.0);
    env.run("archbuilder.design_option.show", json!({"option": two}))
        .unwrap();
    assert_eq!(env.count(WALL), 3);

    assert!(
        env.run("archbuilder.design_option.delete", json!({"option": one}))
            .is_err()
    );
    env.run(
        "archbuilder.design_option.make_primary",
        json!({"option": two}),
    )
    .unwrap();
    env.run("archbuilder.design_option.accept", json!({"set": set}))
        .unwrap();
    assert_eq!((env.count(WALL), env.all(WALL), env.count(DOOR)), (3, 3, 1));
    assert_eq!((env.all(OPTION), env.all(OPTION_SET)), (0, 0));
    env.run("archbuilder.history.undo", json!({}))
        .or_else(|_| env.run("arc.edit.undo", json!({})))
        .ok();
}

#[test]
fn an_option_is_duplicated_with_its_elements_and_a_view_shows_its_own() {
    let env = Env::new();
    env.wall(0.0);
    let made = env
        .run("archbuilder.design_option.create_set", json!({}))
        .unwrap();
    let (set, one) = (made["set"].clone(), made["option"].clone());
    env.run("archbuilder.design_option.edit", json!({"option": one}))
        .unwrap();
    env.wall(3.0);
    let snapshot = env.document.snapshot();
    let second = spatial::objects(&snapshot, WALL)
        .into_iter()
        .max_by_key(|o| o.id)
        .unwrap()
        .id;
    env.run(
        "archbuilder.door.place",
        json!({"wall": second.to_string(), "distance": 2.0}),
    )
    .unwrap();
    env.run("archbuilder.design_option.edit", json!({}))
        .unwrap();
    let copy = env
        .run(
            "archbuilder.design_option.create",
            json!({"set": set, "copy_of": one}),
        )
        .unwrap();
    assert_eq!(copy["elements"], json!(2));
    // Only the first option is shown: its wall and door and the wall of the main model.
    assert_eq!((env.count(WALL), env.all(WALL)), (2, 3));
    assert_eq!((env.count(DOOR), env.all(DOOR)), (1, 2));
    // A third option without elements, shown in one plan only.
    let empty = env
        .run("archbuilder.design_option.create", json!({"set": set}))
        .unwrap()["option"]
        .clone();
    let snapshot = env.document.snapshot();
    let view = spatial::objects(&snapshot, archbuilder_model::types::PLAN_VIEW)[0].id;
    let plan = json!(view.to_string());
    let drawn = || {
        let snapshot = env.document.snapshot();
        let record = spatial::get(&snapshot, view).unwrap();
        let cancel = arc_base::Cancel::new();
        let made = archbuilder_model::drawing::view_drawing(&snapshot, &record, &cancel).unwrap();
        assert_eq!(made.source_revision, snapshot.revision());
        made.primitives.len()
    };
    let both = drawn();
    env.run(
        "archbuilder.design_option.show_in_view",
        json!({"view": plan, "set": set, "option": empty}),
    )
    .unwrap();
    let less = drawn();
    assert!(less < both, "{less} {both}");
    // The model itself still shows the first option.
    assert_eq!(env.count(WALL), 2);
    env.run(
        "archbuilder.design_option.show_in_view",
        json!({"view": plan, "set": set}),
    )
    .unwrap();
    assert_eq!(drawn(), both);
}
