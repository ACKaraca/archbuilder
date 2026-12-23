//! Buildings for the tests of the parts: designed from a brief, and drawn by hand.

#![allow(dead_code, clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::sync::Arc;

use arc_base::ObjectId;
use arc_command::{Invocation, Invoker, Permission, Registry, Session, Surface};
use arc_doc::Severity;
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_assist::complete::{Finish, Part};
use archbuilder_assist::run::{RunOptions, RunReport, run};
use archbuilder_assist::{Brief, Rules, Target, emit, plan};
use archbuilder_model::spatial;
use archbuilder_model::validate::register_of_model;
use serde_json::{Value, json};

pub struct Env {
    pub document: Document,
    pub session: Session,
    pub registry: Registry,
}

pub fn env() -> Env {
    open(Snapshot::empty(Arc::new(
        archbuilder_commands::types().unwrap(),
    )))
}

pub fn open(snapshot: Snapshot) -> Env {
    let document = Document::open(
        snapshot,
        Arc::new(Evaluators::new()),
        DocumentConfig {
            workers: 0,
            ..DocumentConfig::default()
        },
    )
    .unwrap();
    archbuilder_commands::install(&document);
    Env {
        document,
        session: Session::new(Surface::Automation, [Permission::Read, Permission::Edit]),
        registry: archbuilder_commands::registry().unwrap(),
    }
}

impl Env {
    pub fn call(&self, command: &str, params: Value) -> Value {
        Invoker::new(&self.registry)
            .invoke(
                &self.document,
                &self.session,
                Invocation::new(command.to_owned(), params),
            )
            .unwrap_or_else(|e| panic!("{command}: {e:?}"))
            .value
    }

    /// Adds `parts` to every building.
    pub fn add(&self, parts: &[Part]) -> RunReport {
        let rules = Rules::named("default").unwrap();
        let buildings: Vec<ObjectId> = spatial::buildings(&self.document.snapshot())
            .iter()
            .map(|b| b.id)
            .collect();
        let mut options = RunOptions::new(7, "parts");
        options.finish = Some(Finish {
            parts,
            rules: &rules,
            turkish: false,
            site: None,
            street: None,
            buildings: Some(&buildings),
        });
        run(&self.registry, &self.document, &self.session, &[], &options).unwrap()
    }
}

/// The errors of the document check.
pub fn errors(env: &Env) -> usize {
    register_of_model(&env.document.snapshot())
        .iter()
        .filter(|w| w.severity == Severity::Error)
        .count()
}

/// The building of a brief, without its drawings and other parts.
pub fn built(brief: &Brief) -> Env {
    let env = env();
    let brief = Brief {
        parts: Some(Vec::new()),
        ..brief.clone()
    };
    let steps: Vec<_> = emit::steps(&plan(&brief).unwrap(), &Target::NewProject)
        .into_iter()
        .take_while(|s| !s.command.starts_with("archbuilder.view.create"))
        .collect();
    run(
        &env.registry,
        &env.document,
        &env.session,
        &steps,
        &RunOptions::new(1, "generate"),
    )
    .unwrap();
    env
}

/// Two rooms side by side, drawn wall by wall on one storey.
pub fn drawn() -> Env {
    let env = env();
    env.call("archbuilder.project.new", json!({"name": "Drawn"}));
    let storey = spatial::storeys(
        &env.document.snapshot(),
        spatial::buildings(&env.document.snapshot())[0].id,
    )[0]
    .storey
    .id
    .to_string();
    let lines = [
        ([0.0, 0.0], [9.0, 0.0]),
        ([9.0, 0.0], [9.0, 4.0]),
        ([9.0, 4.0], [0.0, 4.0]),
        ([0.0, 4.0], [0.0, 0.0]),
        ([4.5, 0.0], [4.5, 4.0]),
    ];
    let walls: Vec<Value> = lines
        .iter()
        .map(|(a, b)| {
            env.call(
                "archbuilder.wall.create",
                json!({"storey": storey, "start": a, "end": b}),
            )["wall"]
                .clone()
        })
        .collect();
    env.call(
        "archbuilder.door.place",
        json!({"wall": walls[4], "distance": 2.0, "width": 0.9, "height": 2.1}),
    );
    env.call(
        "archbuilder.window.place",
        json!({"wall": walls[0], "distance": 2.2, "width": 1.5, "height": 1.2, "sill": 0.9}),
    );
    for (point, name) in [([2.2, 2.0], "Living room"), ([6.8, 2.0], "Bedroom")] {
        env.call(
            "archbuilder.room.place",
            json!({"storey": storey, "points": [point], "name": name}),
        );
    }
    env
}
