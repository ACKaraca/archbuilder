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
