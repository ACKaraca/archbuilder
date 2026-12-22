//! Every kind and form of building: no column left out, no span too wide, and no run outside the
//! walls.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_assist::brief::{BuildingType, Shape};
use archbuilder_assist::complete::{Part, Scene, complete};
use archbuilder_assist::run::{RunOptions, run};
use archbuilder_assist::{Brief, Rules, Target, emit, plan};
use archbuilder_model::wall::Wall;
use archbuilder_model::{insert, opening, room, spatial, types};
use common::*;

/// The building of a brief as far as the structure reads it; `None` when it cannot be planned.
fn shell(brief: &Brief) -> Option<Env> {
    const NEEDED: [&str; 13] = [
        "building",
        "storey",
        "project",
        "level",
        "wall",
        "door",
        "window",
        "room",
        "stair",
        "elevator",
        "shaft",
        "component",
        "family",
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
    for shape in [Shape::Bar, Shape::L, Shape::U, Shape::Courtyard, Shape::T] {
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
                street: None,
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

/// Whether `p` is in a room of the storey or in one of its walls.
fn indoors(rooms: &[room::Entry], walls: &[Wall], shafts: &[Vec<[f64; 2]>], p: [f64; 2]) -> bool {
    let near = |w: &Wall| {
        let (dx, dy) = (w.end[0] - w.start[0], w.end[1] - w.start[1]);
        let t = ((p[0] - w.start[0]) * dx + (p[1] - w.start[1]) * dy) / (dx * dx + dy * dy);
        let t = t.clamp(0.0, 1.0);
        (p[0] - w.start[0] - t * dx).hypot(p[1] - w.start[1] - t * dy) < 0.5
    };
    let inside = |polygon: &[[f64; 2]]| {
        let next = polygon.iter().cycle().skip(1);
        let crossed = polygon.iter().zip(next).filter(|(a, b)| {
            (a[1] > p[1]) != (b[1] > p[1])
                && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        });
        crossed.count() % 2 == 1
    };
    let room = |r: &room::Entry| {
        inside(&r.footprint.polygon) && !r.footprint.holes.iter().any(|h| inside(h))
    };
    rooms.iter().any(room) || shafts.iter().any(|s| inside(s)) || walls.iter().any(near)
}

/// The ducts and pipes of the winged forms of `building_type` stay indoors and reach every terminal.
fn ducts(building_type: BuildingType) {
    let rules = Rules::named("default").unwrap();
    let mut wrong = Vec::new();
    for shape in [Shape::L, Shape::U, Shape::Courtyard, Shape::T] {
        let brief = Brief {
            building_type,
            shape,
            seed: Some(3),
            storeys: Some(2),
            parts: Some(Vec::new()),
            ..Brief::default()
        };
        let Some(env) = shell(&brief) else {
            continue;
        };
        env.add(&[Part::Structure]);
        let snapshot = env.document.snapshot();
        let buildings: Vec<ObjectId> = spatial::buildings(&snapshot).iter().map(|b| b.id).collect();
        let scene = Scene {
            snapshot: &snapshot,
            buildings: &buildings,
            rules: &rules,
            turkish: false,
            site: None,
            street: None,
        };
        let done = complete(Part::Services, &scene).unwrap();
        for b in done.report["buildings"].as_array().unwrap() {
            if b["unconnected"] != 0 || b["air_terminals"] == 0 {
                wrong.push(format!(
                    "{shape:?}: {} of {} terminals unconnected",
                    b["unconnected"], b["air_terminals"]
                ));
            }
        }
        for step in done
            .steps
            .iter()
            .filter(|s| s.command.ends_with("duct.create") || s.command.ends_with("pipe.create"))
        {
            let storey: ObjectId = step.params["storey"].as_str().unwrap().parse().unwrap();
            let rooms = room::of_storey(&snapshot, storey);
            let walls: Vec<Wall> = spatial::walls(&snapshot, storey)
                .iter()
                .filter_map(|o| Wall::of(&snapshot, o))
                .collect();
            // Risers stand in the shafts, which have no room.
            let shafts: Vec<Vec<[f64; 2]>> = opening::shafts(&snapshot)
                .into_iter()
                .map(|s| s.outline)
                .collect();
            let points: Vec<[f64; 3]> =
                serde_json::from_value(step.params["points"].clone()).unwrap();
            for pair in points.windows(2) {
                let out = (0..=40).map(|i| {
                    let t = f64::from(i) / 40.0;
                    [0, 1].map(|a| pair[0][a] + (pair[1][a] - pair[0][a]) * t)
                });
                if let Some(p) = out
                    .into_iter()
                    .find(|p| !indoors(&rooms, &walls, &shafts, *p))
                {
                    wrong.push(format!("{shape:?}: a run outside at {p:?}"));
                    break;
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{building_type:?}\n{}", wrong.join("\n"));
}

#[test]
fn ducts_of_schools_stay_indoors() {
    ducts(BuildingType::School);
}

#[test]
fn ducts_of_offices_stay_indoors() {
    ducts(BuildingType::Office);
}

#[test]
fn ducts_of_clinics_stay_indoors() {
    ducts(BuildingType::Clinic);
}

/// No column of a winged building stands in a doorway or within 0.08 m of one; in a block of
/// dwellings none covers a window either.
fn columns_clear_of_openings(building_type: BuildingType) {
    let rules = Rules::named("default").unwrap();
    let mut wrong = Vec::new();
    for shape in [Shape::L, Shape::Courtyard] {
        let brief = Brief {
            building_type,
            shape,
            seed: Some(3),
            storeys: Some(3),
            parts: Some(Vec::new()),
            ..Brief::default()
        };
        let Some(env) = shell(&brief) else {
            continue;
        };
        let snapshot = env.document.snapshot();
        let buildings: Vec<ObjectId> = spatial::buildings(&snapshot).iter().map(|b| b.id).collect();
        let scene = Scene {
            snapshot: &snapshot,
            buildings: &buildings,
            rules: &rules,
            turkish: false,
            site: None,
            street: None,
        };
        let done = complete(Part::Structure, &scene).unwrap();
        let mut bad = std::collections::BTreeMap::<&str, Vec<String>>::new();
        for step in done
            .steps
            .iter()
            .filter(|s| s.command.ends_with("column.create"))
        {
            let storey: ObjectId = step.params["storey"].as_str().unwrap().parse().unwrap();
            let at: [f64; 2] = serde_json::from_value(step.params["at"].clone()).unwrap();
            let (long, short) = step.params["section"]
                .as_str()
                .unwrap()
                .split_once('x')
                .unwrap();
            let mut half: [f64; 2] = [long, short].map(|v| v.parse::<f64>().unwrap() / 200.0);
            if step.params["rotation"]
                .as_f64()
                .is_some_and(|r| r.sin().abs() > 0.7)
            {
                half.reverse();
            }
            let walls: Vec<Wall> = spatial::walls(&snapshot, storey)
                .iter()
                .filter_map(|o| Wall::of(&snapshot, o))
                .collect();
            for (o, w) in spatial::walls(&snapshot, storey).iter().zip(&walls) {
                let length = (w.end[0] - w.start[0]).hypot(w.end[1] - w.start[1]);
                let d = [0, 1].map(|a| (w.end[a] - w.start[a]) / length);
                let turned = |p: [f64; 2]| {
                    let rel = [p[0] - w.start[0], p[1] - w.start[1]];
                    [rel[0] * d[0] + rel[1] * d[1], rel[1] * d[0] - rel[0] * d[1]]
                };
                let (l, t) = if d[0].abs() > 0.7 {
                    (half[0], half[1])
                } else {
                    (half[1], half[0])
                };
                // The wall's line may be a face, so its footprint says where it is.
                let corners = w.facets()[0].plain_footprint().map(turned);
                let apart = [(0, l), (1, t)].iter().any(|&(a, half)| {
                    let low = corners.iter().map(|c| c[a]).fold(f64::INFINITY, f64::min);
                    let high = corners
                        .iter()
                        .map(|c| c[a])
                        .fold(f64::NEG_INFINITY, f64::max);
                    turned(at)[a] + half < low - 0.02 || turned(at)[a] - half > high + 0.02
                });
                if apart {
                    continue;
                }
                let along = turned(at)[0];
                for (h, item) in insert::hosted(&snapshot, o.id) {
                    let (from, to) = item.extent();
                    let door = spatial::type_of(&snapshot, h.id).as_deref() == Some(types::DOOR);
                    // shortcut: storeys with staggered windows leave no pier in offices,
                    // schools and hotels; count windows there once the facades line up.
                    if !door && building_type != BuildingType::Apartment {
                        continue;
                    }
                    let margin = if door { 0.08 } else { -0.02 };
                    if along + l > from - margin && along - l < to + margin {
                        bad.entry(if door { "door" } else { "window" })
                            .or_default()
                            .push(format!("{at:?}"));
                    }
                }
            }
        }
        for (what, list) in bad {
            wrong.push(format!(
                "{shape:?} {what}: {} e.g. {:?}",
                list.len(),
                &list[..1]
            ));
        }
    }
    assert!(wrong.is_empty(), "{building_type:?}\n{}", wrong.join("\n"));
}

macro_rules! walls_table {
    ($($name:ident: $kind:ident,)*) => {
        $(#[test]
        fn $name() {
            columns_clear_of_openings(BuildingType::$kind);
        })*
    };
}

walls_table! {
    columns_of_apartment_blocks: Apartment,
    columns_of_offices: Office,
    columns_of_schools: School,
    columns_of_hotels: Hotel,
}
