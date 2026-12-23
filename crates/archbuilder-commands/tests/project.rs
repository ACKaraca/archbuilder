//! The project record: display units, project information, templates, purge and standards
//! transfer.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::sync::Arc;

use arc_base::ObjectId;
use arc_command::{Invocation, Invoker, Outcome, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_model::spatial;
use serde_json::{Value as Json, json};

/// Every environment draws its identifiers from its own seed: the derived caches are keyed by
/// identifier, and tests that run side by side must not share them.
static SEEDS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

struct Env {
    seed: u64,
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
            seed: SEEDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            document,
            session: Session::new(Surface::Ui, [Permission::Read, Permission::Edit]),
            registry: archbuilder_commands::registry().unwrap(),
        };
        env.run("archbuilder.project.new", json!({})).unwrap();
        env
    }

    fn run(&self, command: &str, params: Json) -> arc_base::Result<Outcome> {
        let invocation = Invocation {
            seed: self.seed,
            ..Invocation::new(command, params)
        };
        Invoker::new(&self.registry).invoke(&self.document, &self.session, invocation)
    }

    fn snapshot(&self) -> Snapshot {
        self.document.snapshot()
    }

    #[allow(dead_code, reason = "shared with the other tests of this file")]
    fn storeys(&self) -> Vec<ObjectId> {
        let s = self.snapshot();
        let mut found: Vec<_> = spatial::objects(&s, archbuilder_model::types::STOREY)
            .iter()
            .map(|o| (spatial::storey_elevation(&s, o), o.id))
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found.into_iter().map(|(_, id)| id).collect()
    }
}

fn run_ok(env: &Env, command: &str, params: Json) -> Outcome {
    env.run(command, params).unwrap()
}

#[test]
fn display_units_change_text_and_typed_values_never_stored_values_and_undo() {
    let env = Env::new();
    let before = spatial::unit_settings(&env.snapshot());
    assert_eq!(before.area_text(12.3456, '.'), "12.35 m²");
    run_ok(
        &env,
        "archbuilder.project.set_units",
        json!({"area_unit": "square_foot", "angle_unit": "gradian", "area_precision": 1,
               "length_rounding": 0.05, "slope_unit": "percent"}),
    );
    let u = spatial::unit_settings(&env.snapshot());
    assert_eq!(u.area_text(1.0, '.'), "10.8 ft²");
    assert_eq!(u.length_text(1.234, '.'), "1.25 m");
    // A bare angle is read in the project's angle unit; a unit says its own.
    run_ok(
        &env,
        "archbuilder.coordinates.set",
        json!({"true_north": "100"}),
    );
    let north = archbuilder_model::coordinates::Coordinates::of(&env.snapshot()).true_north;
    assert!(
        (north - std::f64::consts::FRAC_PI_2).abs() < 1e-9,
        "{north}"
    );
    run_ok(
        &env,
        "archbuilder.coordinates.set",
        json!({"true_north": "45 deg"}),
    );
    // Reset puts the defaults back; one undo step per command.
    run_ok(
        &env,
        "archbuilder.project.set_units",
        json!({"reset": true}),
    );
    assert_eq!(
        spatial::unit_settings(&env.snapshot()).length_text(1.234, '.'),
        "1.234 m"
    );
    env.document.undo().wait().unwrap();
    assert_eq!(
        spatial::unit_settings(&env.snapshot()).length_text(1.234, '.'),
        "1.25 m"
    );
    // A bad unit, a precision over 8 and a non-positive rounding are refused, nothing changes.
    for bad in [
        json!({"area_unit": "furlong"}),
        json!({"length_precision": 9}),
        json!({"angle_rounding": 0.0}),
        json!({"volume_unit": "square_foot"}),
    ] {
        assert!(env.run("archbuilder.project.set_units", bad).is_err());
    }
    let stats = archbuilder_commands::stats::statistics(&env.snapshot());
    assert_eq!(stats.display_units["area"], "square_foot");
    assert_eq!(stats.display_units["angle"], "gradian");
    // The property command takes the same fields.
    let project = spatial::project(&env.snapshot()).unwrap().id.to_string();
    run_ok(
        &env,
        "archbuilder.property.set",
        json!({"objects": [project], "field": "volume_unit", "value": "liter"}),
    );
    assert_eq!(
        spatial::unit_settings(&env.snapshot()).volume_text(0.5, '.'),
        "500 L"
    );
}

fn info(env: &Env, at: usize) -> Option<String> {
    let project = spatial::project(&env.snapshot()).unwrap();
    archbuilder_model::types::text(&project.values, at).map(str::to_owned)
}

#[test]
fn project_information_is_validated_cleared_edited_by_the_property_command_and_undone() {
    use archbuilder_model::types::project as p;
    let env = Env::new();
    run_ok(
        &env,
        "archbuilder.project.set_info",
        json!({"number": "P-1", "status": "Design", "issue_date": "2028-02-29",
               "year_of_construction": "2030", "author": " Ada Lovelace "}),
    );
    assert_eq!(info(&env, p::NUMBER).as_deref(), Some("P-1"));
    assert_eq!(info(&env, p::AUTHOR).as_deref(), Some("Ada Lovelace"));
    // A date that is not on the calendar, a year that is not four digits and an empty name are
    // refused and leave the record as it was.
    for bad in [
        json!({"issue_date": "2027-02-29"}),
        json!({"issue_date": "27.11.2026"}),
        json!({"year_of_construction": "28"}),
        json!({"name": "  "}),
    ] {
        assert!(env.run("archbuilder.project.set_info", bad).is_err());
    }
    assert_eq!(info(&env, p::ISSUE_DATE).as_deref(), Some("2028-02-29"));
    // The property grid edits the same fields; an empty text clears one.
    let project = spatial::project(&env.snapshot()).unwrap().id.to_string();
    run_ok(
        &env,
        "archbuilder.property.set",
        json!({"objects": [project], "field": "organization", "value": "Arc Studio"}),
    );
    assert!(
        env.run(
            "archbuilder.property.set",
            json!({"objects": [project], "field": "issue_date", "value": "tomorrow"}),
        )
        .is_err()
    );
    run_ok(&env, "archbuilder.project.set_info", json!({"status": ""}));
    assert_eq!(info(&env, p::STATUS), None);
    env.document.undo().wait().unwrap();
    assert_eq!(info(&env, p::STATUS).as_deref(), Some("Design"));
    env.document.undo().wait().unwrap();
    assert_eq!(info(&env, p::ORGANIZATION), None);
    // Nothing to set selects the project.
    run_ok(&env, "archbuilder.project.set_info", json!({}));
}

#[test]
fn purge_lists_unused_types_with_a_reason_and_removes_them_in_one_undo_step() {
    use archbuilder_model::types::WALL_TYPE;
    let env = Env::new();
    let count = |env: &Env| spatial::objects(&env.snapshot(), WALL_TYPE).len();
    let storey = env.storeys()[0].to_string();
    let wall = run_ok(
        &env,
        "archbuilder.wall.create",
        json!({"storey": storey, "start": [0.0, 0.0], "end": [4.0, 0.0]}),
    );
    let used = archbuilder_model::element_type::type_id(
        archbuilder_model::element_type::TypeKind::Wall,
        &spatial::get(
            &env.snapshot(),
            wall.value["wall"].as_str().unwrap().parse().unwrap(),
        )
        .unwrap()
        .values,
    );
    let before = count(&env);
    let present: Vec<&str> = archbuilder_commands::transfer::TYPE_KINDS
        .into_iter()
        .filter(|k| !spatial::objects(&env.snapshot(), k).is_empty())
        .collect();
    let preview = run_ok(&env, "archbuilder.project.purge", json!({"preview": true}));
    let listed = preview.value["items"].as_array().unwrap();
    assert!(!listed.is_empty());
    // The materials that only the unused types name go with them.
    assert!(listed.iter().all(|i| {
        i["reason"] == "unused"
            || (i["kind"] == "archbuilder.material" && i["reason"] == "used_only_by_unused")
    }));
    assert_eq!(count(&env), before, "a preview changes nothing");
    // The type the wall uses is never offered, nor refused silently when asked for.
    let used = used.unwrap().to_string();
    assert!(listed.iter().all(|i| i["id"] != used.as_str()));
    assert!(
        env.run("archbuilder.project.purge", json!({"items": [used]}),)
            .is_err()
    );
    // One item, then everything else, each one undo step.
    let first = listed[0]["id"].as_str().unwrap().to_owned();
    let done = run_ok(&env, "archbuilder.project.purge", json!({"items": [first]}));
    assert_eq!(done.value["removed"], 1);
    let rest = run_ok(&env, "archbuilder.project.purge", json!({}));
    assert!(rest.value["removed"].as_u64().unwrap() >= 1);
    // What is left: every type in use, and the last type of each kind.
    assert!(spatial::get(&env.snapshot(), used.parse().unwrap()).is_some());
    for key in present {
        assert!(!spatial::objects(&env.snapshot(), key).is_empty(), "{key}");
    }
    let again = run_ok(&env, "archbuilder.project.purge", json!({"preview": true}));
    assert!(again.value["items"].as_array().unwrap().is_empty());
    env.document.undo().wait().unwrap();
    env.document.undo().wait().unwrap();
    assert_eq!(count(&env), before);
}
