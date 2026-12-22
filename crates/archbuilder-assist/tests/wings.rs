//! Buildings with wings and courts as documents: closed rooms, roofs, and a clean check.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use archbuilder_assist::plan::{DoorKind, StoreyPlan, Use};
use archbuilder_assist::run::{RunOptions, run};
use archbuilder_assist::steps::Step;
use archbuilder_assist::{Brief, Plan, Shape, Target, emit, plan};
use archbuilder_model::element_type::{self, TypeKind};
use archbuilder_model::types::{DOOR, ELEVATOR, ROOF, STAIR, WALL};
use archbuilder_model::validate::attach_problem;
use archbuilder_model::wall::attachment;
use archbuilder_model::{room, spatial};

/// Builds a brief without its drawings and checks the document; the plan and the number of roofs.
fn built(brief: &str, shape: Shape) -> (Plan, common::Env) {
    let env = common::env();
    let brief: Brief = serde_json::from_str(brief).unwrap();
    let plan = plan(&brief).unwrap();
    assert_eq!(plan.buildings[0].shape, shape);
    let drawn = ["annotation.", "sheet.", "schedule.", "view.", "component."];
    let steps: Vec<Step> = emit::steps(&plan, &Target::NewProject)
        .into_iter()
        .filter(|s| {
            let c = s.command.trim_start_matches("archbuilder.");
            !drawn.iter().any(|d| c.starts_with(d))
        })
        .collect();
    let options = RunOptions::new(1, "generate");
    let report = run(&env.registry, &env.document, &env.session, &steps, &options)
        .unwrap_or_else(|e| panic!("{brief:?}: {:?}", e.details()));
    assert_eq!(report.skipped, Vec::new());
    assert_eq!(common::errors(&env), 0, "{brief:?}");
    let snapshot = env.document.snapshot();
    for (k, storey) in plan.buildings[0].storeys.iter().enumerate() {
        let id = report.bound[&emit::storey_name(0, k)].parse().unwrap();
        let rooms = room::of_storey(&snapshot, id);
        let planned: std::collections::BTreeSet<&str> = storey
            .cells
            .iter()
            .filter(|c| !matches!(c.use_, Use::Elevator | Use::AirShaft))
            .map(|c| c.number.as_str())
            .collect();
        assert_eq!(rooms.len(), planned.len());
        for entry in rooms {
            assert!(entry.area().is_some_and(|a| a > 0.5), "{:?}", entry.room);
        }
    }
    let stairs = spatial::objects(&snapshot, STAIR).len();
    assert_eq!(stairs, plan.buildings[0].stairs.len());
    let lifts = spatial::objects(&snapshot, ELEVATOR).len();
    assert_eq!(lifts, plan.buildings[0].elevators.len());
    (plan, env)
}

fn roofs(env: &common::Env) -> usize {
    spatial::objects(&env.document.snapshot(), ROOF).len()
}

#[test]
fn an_apartment_block_in_an_l_is_built() {
    let brief = r#"{"building_type":"apartment","shape":"l","units":12,"storeys":3}"#;
    let (_, env) = built(brief, Shape::L);
    assert_eq!(roofs(&env), 1);
}

#[test]
fn a_school_in_a_u_is_built() {
    let brief = r#"{"building_type":"school","shape":"u","gross_area":2600,"storeys":2}"#;
    let (_, env) = built(brief, Shape::U);
    assert_eq!(roofs(&env), 3);
}

#[test]
fn an_office_around_a_court_is_built_with_a_way_into_the_court() {
    let brief = r#"{"building_type":"office","shape":"courtyard","gross_area":1700,"storeys":2}"#;
    let (plan, env) = built(brief, Shape::Courtyard);
    assert_eq!(roofs(&env), 4);
    let ground = &plan.buildings[0].storeys[0];
    let court = plan.buildings[0].court.unwrap();
    let ways = ground.doors.iter().filter(|d| {
        let edge = ground.cells[d.from].rect.shared_edge(&court);
        d.to.is_none() && edge.is_some_and(|(side, ..)| Some(side) == d.side)
    });
    assert_eq!(ways.count(), 1);
}

#[test]
fn a_house_in_an_l_is_built_under_every_roof() {
    for roof in ["flat", "pitched", "gable"] {
        let brief = format!(r#"{{"shape":"l","gross_area":200,"bedrooms":4,"roof":"{roof}"}}"#);
        let (_, env) = built(&brief, Shape::L);
        assert_eq!(roofs(&env), 1);
    }
    // Pitched roofs of blocks: over a U in one piece, over a ring in two halves.
    for (shape, form, count) in [("u", Shape::U, 1), ("courtyard", Shape::Courtyard, 2)] {
        for roof in ["pitched", "gable"] {
            let brief = format!(
                r#"{{"building_type":"office","shape":"{shape}","gross_area":1300,"storeys":1,"roof":"{roof}"}}"#
            );
            let (_, env) = built(&brief, form);
            assert_eq!(roofs(&env), count, "{shape} {roof}");
            let snapshot = env.document.snapshot();
            let up = spatial::objects(&snapshot, WALL)
                .into_iter()
                .filter(|w| attachment(&w.values).is_some())
                .inspect(|w| assert!(attach_problem(&snapshot, w).is_none()));
            let gables = if (shape, roof) == ("u", "gable") {
                2
            } else {
                0
            };
            assert_eq!(up.count(), gables, "{shape} {roof}");
        }
    }
}

#[test]
fn a_block_of_fourteen_storeys_has_lobbies_with_doors_that_withstand_fire() {
    let brief =
        r#"{"building_type":"apartment","rules":"tr","shape":"bar","units":56,"storeys":14}"#;
    let (plan, env) = built(brief, Shape::Bar);
    let building = &plan.buildings[0];
    assert_eq!(building.stairs_on(1), 2);
    let planned = |s: &StoreyPlan| s.doors.iter().filter(|d| d.kind == DoorKind::Fire).count();
    let planned: usize = building.storeys.iter().map(planned).sum();
    let snapshot = env.document.snapshot();
    let types = element_type::of_kind(&snapshot, TypeKind::Door);
    let fire: Vec<_> = types
        .iter()
        .filter(|t| element_type::name(t) == "Yangın kapısı 90 dk")
        .collect();
    assert_eq!(fire.len(), 1);
    let doors = spatial::objects(&snapshot, DOOR);
    let of_type = doors
        .iter()
        .filter(|d| element_type::type_id(TypeKind::Door, &d.values) == Some(fire[0].id));
    assert_eq!((of_type.count(), planned), (4 * 14, 4 * 14));
}
