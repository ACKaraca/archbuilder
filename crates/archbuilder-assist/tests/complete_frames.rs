//! The frame of every kind and form of building: no column left out and no span too wide.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_assist::brief::{BuildingType, Shape};
use archbuilder_assist::complete::{Part, Scene, complete};
use archbuilder_assist::run::{RunOptions, run};
use archbuilder_assist::{Brief, Rules, Target, emit, plan};
use archbuilder_model::spatial;
use common::*;

/// The building of a brief as far as the structure reads it; `None` when it cannot be planned.
fn shell(brief: &Brief) -> Option<Env> {
    const NEEDED: [&str; 11] = [
        "building", "storey", "project", "level", "wall", "door", "window", "room", "stair",
        "elevator", "shaft",
    ];
    let env = env();
    let steps: Vec<_> = emit::steps(&plan(brief).ok()?, &Target::NewProject)
        .into_iter()
        .filter(|s| {
            NEEDED
                .iter()
                .any(|n| s.command.split('.').nth(1).unwrap().starts_with(n))
        })
        .collect();
    run(
        &env.registry,
        &env.document,
        &env.session,
        &steps,
        &RunOptions::new(1, "frame"),
    )
    .unwrap();
    Some(env)
}

/// What is wrong with the frame of a building of `building_type`, over every form and two seeds.
fn frames(building_type: BuildingType) {
    let rules = Rules::named("default").unwrap();
    let mut wrong = Vec::new();
    for shape in [Shape::Bar, Shape::L, Shape::U, Shape::Courtyard] {
        for seed in [1, 3] {
            let brief = Brief {
                building_type,
                shape,
                seed: Some(seed),
                storeys: Some(2),
                parts: Some(Vec::new()),
                ..Brief::default()
            };
            let Some(env) = shell(&brief) else {
                continue;
            };
            let snapshot = env.document.snapshot();
            let buildings: Vec<ObjectId> =
                spatial::buildings(&snapshot).iter().map(|b| b.id).collect();
            let scene = Scene {
                snapshot: &snapshot,
                buildings: &buildings,
                rules: &rules,
                turkish: false,
                site: None,
            };
            let done = complete(Part::Structure, &scene).unwrap();
            for b in done.report["buildings"].as_array().unwrap() {
                let columns = b["column_sections"].as_array().map_or(0, Vec::len);
                let beams = b["beam_sections"].as_array().map_or(0, Vec::len);
                if columns > 4 || beams > 3 {
                    wrong.push(format!("{shape:?} {seed}: {columns} {beams} sections"));
                }
            }
            for f in &done.findings {
                wrong.push(format!("{shape:?} {seed}: {} {:.1}", f.rule, f.value));
            }
        }
    }
    assert!(wrong.is_empty(), "{building_type:?}\n{}", wrong.join("\n"));
}

macro_rules! table {
    ($($name:ident: $kind:ident,)*) => {
        $(#[test]
        fn $name() {
            frames(BuildingType::$kind);
        })*
    };
}

table! {
    frames_of_houses: House,
    frames_of_apartment_blocks: Apartment,
    frames_of_offices: Office,
    frames_of_schools: School,
    frames_of_clinics: Clinic,
    frames_of_public_buildings: Public,
    frames_of_hotels: Hotel,
    frames_of_dormitories: Dormitory,
}
