//! Model health: the warnings register with the revision each condition first appeared in, the
//! integrity audit with its repair, and the performance report.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::sync::Arc;

use arc_base::id::Identifier;
use arc_base::{ObjectId, Result};
use arc_command::{Invocation, Invoker, Outcome, Permission, Registry, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot, Value, WorkingSet};
use archbuilder_model::health::Register;
use archbuilder_model::spatial;
use archbuilder_model::types::WALL;
use serde_json::{Value as Json, json};

static SEEDS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(9_700);

/// A document with a project, a storey and the session that commands it.
struct Env {
    seed: u64,
    document: Document,
    session: Session,
    registry: Registry,
}

impl Env {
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
        let env = Self {
            seed: SEEDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            document,
            session: Session::new(Surface::Ui, [Permission::Read, Permission::Edit]),
            registry: archbuilder_commands::registry().unwrap(),
        };
        env.run("archbuilder.project.new", json!({})).unwrap();
        env
    }

    /// The document of `snapshot`, ready for commands.
    fn of(snapshot: Snapshot) -> Self {
        let env = Self {
            seed: SEEDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            document: Document::open(
                snapshot,
                Arc::new(Evaluators::new()),
                DocumentConfig {
                    workers: 0,
                    ..DocumentConfig::default()
                },
            )
            .unwrap(),
            session: Session::new(Surface::Ui, [Permission::Read, Permission::Edit]),
            registry: archbuilder_commands::registry().unwrap(),
        };
        archbuilder_commands::install(&env.document);
        env
    }

    fn run(&self, command: &str, params: Json) -> Result<Outcome> {
        let invocation = Invocation {
            seed: self.seed,
            ..Invocation::new(command, params)
        };
        Invoker::new(&self.registry).invoke(&self.document, &self.session, invocation)
    }

    fn wall(&self, from: [f64; 2], to: [f64; 2]) -> String {
        self.run("archbuilder.wall.create", json!({"start": from, "end": to}))
            .unwrap()
            .value["wall"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn snapshot(&self) -> Snapshot {
        self.document.snapshot()
    }
}

/// The index and name of the first optional reference field of `key`, which a repair may clear.
fn optional_reference(key: &str) -> (usize, String) {
    let registry = archbuilder_commands::types().unwrap();
    let declared = registry.get(key).unwrap();
    let at = declared
        .schema
        .fields
        .iter()
        .position(|field| {
            field.optional && matches!(field.value_type, arc_doc::ValueType::Reference(_))
        })
        .unwrap();
    (at, declared.schema.fields[at].name.clone())
}

#[test]
fn the_audit_of_a_clean_document_reports_nothing_and_changes_nothing() {
    let env = Env::new();
    env.wall([0.0, 0.0], [0.0, 4.0]);
    let revision = env.snapshot().revision();
    let outcome = env.run("archbuilder.model.audit", json!({})).unwrap();
    assert_eq!(outcome.value["clean"], json!(true));
    assert_eq!(outcome.value["findings"], json!([]));
    assert_eq!(outcome.value["repairs"], json!(0));
    assert!(outcome.value["objects"].as_u64().unwrap() > 0);
    assert_eq!(env.snapshot().revision(), revision);
}

#[test]
fn the_audit_finds_a_reference_and_a_repair_makes_the_document_editable() {
    let env = Env::new();
    env.wall([0.0, 0.0], [0.0, 4.0]);
    let base = env.snapshot();
    let wall_object = spatial::objects(&base, WALL).first().cloned().unwrap();
    let (at, field_name) = optional_reference(WALL);
    let missing = ObjectId::from_u128(4_242);
    let mut values = wall_object.values.clone();
    values[at] = Some(Value::Reference(missing));
    let mut set = WorkingSet::new(&base);
    let handle = set.current().resolve(wall_object.id).unwrap();
    set.replace_values(handle, values).unwrap();
    let env = Env::of(set.current().clone());

    let audit = env.run("archbuilder.model.audit", json!({})).unwrap();
    assert_eq!(audit.value["clean"], json!(false));
    let findings = audit.value["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0]["kind"], json!("reference"));
    assert_eq!(findings[0]["objects"][0], json!(wall_object.id.to_string()));
    assert_eq!(audit.value["repairs"], json!(1));
    assert_eq!(audit.value["counts"][0]["kind"], json!("reference"));

    let repair = env
        .run("archbuilder.model.audit.repair", json!({}))
        .unwrap();
    assert_eq!(repair.value["before"], json!(1));
    assert_eq!(repair.value["after"], json!(0));
    assert_eq!(
        repair.value["changes"][0]["object"],
        json!(wall_object.id.to_string())
    );
    let field = repair.value["changes"][0]["field"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(field, field_name);
    let cleared = spatial::get(&env.snapshot(), wall_object.id).unwrap();
    assert_eq!(cleared.values[at], None);
    let again = env.run("archbuilder.model.audit", json!({})).unwrap();
    assert_eq!(again.value["clean"], json!(true));
    // Undoing the repair would bring the dangling reference back, and is refused.
    let undone = env.document.undo().wait();
    assert!(undone.is_err() || undone.is_ok_and(|u| !u.value));
    let kept = spatial::get(&env.snapshot(), wall_object.id).unwrap();
    assert_eq!(kept.values[at], None);

    // A second repair has nothing to clear.
    let nothing = env
        .run("archbuilder.model.audit.repair", json!({}))
        .unwrap();
    assert_eq!(nothing.value["changes"], json!([]));
    assert_eq!(nothing.value["before"], json!(0));

    // A document that holds a dangling reference refuses every commit; the repair is the way
    // out of it, and the document takes an ordinary edit again.
    env.run(
        "archbuilder.object.rename",
        json!({"object": wall_object.id.to_string(), "name": "W9"}),
    )
    .unwrap();
    let renamed = spatial::get(&env.snapshot(), wall_object.id).unwrap();
    assert_eq!(renamed.values[0], Some(Value::String("W9".to_owned())));
}

#[test]
fn the_register_keeps_the_revision_a_condition_first_appeared_in_across_an_undo() {
    let env = Env::new();
    let first: ObjectId = env.wall([0.0, 0.0], [0.0, 4.0]).parse().unwrap();
    let second = env.wall([2.0, 0.0], [2.0, 4.0]);
    let mut register = Register::new();
    register.observe(&env.snapshot());
    assert!(register.is_empty(), "{:?}", register.entries());

    // Moving a wall onto another one warns instead of refusing: the two lie on top of each other.
    env.run(
        "archbuilder.modify.move",
        json!({"objects": [second], "displacement": [-2.0, 0.0]}),
    )
    .unwrap();
    register.observe(&env.snapshot());
    let appeared = register.revision();
    let count = register.entries().len();
    assert!(count > 0, "{:?}", register.entries());
    assert!(
        register
            .entries()
            .iter()
            .all(|entry| entry.first_seen == appeared)
    );
    let second: ObjectId = second.parse().unwrap();
    assert!(
        register
            .entries()
            .iter()
            .any(|entry| entry.objects.contains(&first) && entry.objects.contains(&second)),
        "{:?}",
        register.entries()
    );

    // Moving it back clears the conditions, and the register says how many it dropped.
    env.run(
        "archbuilder.modify.move",
        json!({"objects": [second.to_string()], "displacement": [2.0, 0.0]}),
    )
    .unwrap();
    register.observe(&env.snapshot());
    assert!(register.is_empty(), "{:?}", register.entries());
    assert_eq!(register.cleared(), count);

    // Undo brings the walls back together: the conditions appear again at their first revision.
    env.document.undo().wait().unwrap();
    register.observe(&env.snapshot());
    assert_eq!(register.entries().len(), count, "{:?}", register.entries());
    assert!(
        register
            .entries()
            .iter()
            .all(|entry| entry.first_seen == appeared),
        "appeared {} now {}: {:?}",
        appeared,
        register.revision(),
        register.entries()
    );
    assert_eq!(register.cleared(), 0);
}

#[test]
fn the_performance_report_sizes_the_tables_and_measures_the_derivations() {
    let env = Env::new();
    env.wall([0.0, 0.0], [0.0, 4.0]);
    let revision = env.snapshot().revision();
    let outcome = env.run("archbuilder.model.performance", json!({})).unwrap();
    assert!(outcome.value["objects"].as_u64().unwrap() > 0);
    assert!(outcome.value["bytes"].as_u64().unwrap() > 0);
    let tables = outcome.value["tables"].as_array().unwrap();
    let walls = tables.iter().find(|t| t["kind"] == json!(WALL)).unwrap();
    assert_eq!(walls["objects"], json!(1));
    assert!(walls["bytes"].as_u64().unwrap() > 0);
    assert_eq!(walls["measured"], json!(1));
    let costs = outcome.value["costs"].as_array().unwrap();
    let wall_cost = costs.iter().find(|c| c["kind"] == json!(WALL)).unwrap();
    assert_eq!(wall_cost["objects"], json!(1));
    assert_eq!(wall_cost["measured"], json!(1));
    assert!(outcome.value["views"].as_u64().unwrap() >= 1);
    assert_eq!(env.snapshot().revision(), revision);
}

#[test]
fn the_performance_report_counts_the_members_of_group_definitions() {
    let env = Env::new();
    let wall = env.wall([0.0, 0.0], [0.0, 4.0]);
    env.run(
        "archbuilder.group.create",
        json!({"name": "Unit", "ids": [wall.to_string()]}),
    )
    .unwrap();
    // The definition keeps a copy of the wall that the building does not list.
    assert_eq!(spatial::objects(&env.snapshot(), WALL).len(), 1);
    let outcome = env.run("archbuilder.model.performance", json!({})).unwrap();
    let tables = outcome.value["tables"].as_array().unwrap();
    let walls = tables.iter().find(|t| t["kind"] == json!(WALL)).unwrap();
    assert_eq!(walls["objects"], json!(2));
    let held: u64 = tables.iter().map(|t| t["objects"].as_u64().unwrap()).sum();
    assert_eq!(held, u64::try_from(env.snapshot().len()).unwrap());
}
