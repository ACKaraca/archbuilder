//! Every kind and form of building: no column left out, no span too wide, and no run outside the
//! walls.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use std::collections::BTreeSet;

use arc_base::ObjectId;
use arc_doc::Snapshot;
use archbuilder_assist::brief::{BuildingType, Shape, SiteBrief};
use archbuilder_assist::complete::{Part, Scene, complete};
use archbuilder_assist::run::{RunOptions, run};
use archbuilder_assist::{Brief, Rules, Target, emit, plan};
use archbuilder_model::datum::Grid;
use archbuilder_model::model_view::{ModelView, ViewKind};
use archbuilder_model::structural::{self, Beam, Column};
use archbuilder_model::view::{self, PlanView};
use archbuilder_model::wall::Wall;
use archbuilder_model::{elevator, insert, opening, room, spatial, stair, types};
use common::*;

/// The building of a brief as far as the structure reads it; `None` when it cannot be planned.
fn shell(brief: &Brief) -> Option<Env> {
    const NEEDED: [&str; 14] = [
        "building",
        "storey",
        "project",
        "level",
        "grid",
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

fn in_ring(polygon: &[[f64; 2]], p: [f64; 2]) -> bool {
    let next = polygon.iter().cycle().skip(1);
    let crossed = polygon.iter().zip(next).filter(|(a, b)| {
        (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
    });
    crossed.count() % 2 == 1
}

/// Whether `p` is in a room of the storey or in one of its walls.
fn indoors(rooms: &[room::Entry], walls: &[Wall], shafts: &[Vec<[f64; 2]>], p: [f64; 2]) -> bool {
    let near = |w: &Wall| {
        let (dx, dy) = (w.end[0] - w.start[0], w.end[1] - w.start[1]);
        let t = ((p[0] - w.start[0]) * dx + (p[1] - w.start[1]) * dy) / (dx * dx + dy * dy);
        let t = t.clamp(0.0, 1.0);
        (p[0] - w.start[0] - t * dx).hypot(p[1] - w.start[1] - t * dy) < 0.5
    };
    let inside = |polygon: &[[f64; 2]]| in_ring(polygon, p);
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

/// A box in the plan: the lower left and the upper right corner.
type Box2 = [[f64; 2]; 2];

fn meet(a: &Box2, b: &Box2) -> bool {
    (0..2).all(|i| a[0][i] < b[1][i] - 0.01 && a[1][i] > b[0][i] + 0.01)
}

/// The box around some points.
fn around(points: &[[f64; 2]]) -> Box2 {
    let mut out = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
    for p in points {
        for a in 0..2 {
            out[0][a] = out[0][a].min(p[a]);
            out[1][a] = out[1][a].max(p[a]);
        }
    }
    out
}

/// A wall's footprint between `from` and `to` along it, `reach` wider on both sides.
fn piece(w: &Wall, [from, to]: [f64; 2], reach: f64) -> Box2 {
    let length = (w.end[0] - w.start[0]).hypot(w.end[1] - w.start[1]);
    let d = [0, 1].map(|a| (w.end[a] - w.start[a]) / length);
    let mut out = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
    for c in w.facets()[0].plain_footprint() {
        let rel = [c[0] - w.start[0], c[1] - w.start[1]];
        let across = rel[1] * d[0] - rel[0] * d[1];
        for t in [from, to] {
            for r in [-reach, reach] {
                let p = [
                    w.start[0] + d[0] * t - d[1] * (across + r),
                    w.start[1] + d[1] * t + d[0] * (across + r),
                ];
                for a in 0..2 {
                    out[0][a] = out[0][a].min(p[a]);
                    out[1][a] = out[1][a].max(p[a]);
                }
            }
        }
    }
    out
}

/// Beams of a storey off the axes, too long or too shallow.
fn beam_faults(
    s: &Snapshot,
    storey: ObjectId,
    grids: &[(String, [[f64; 2]; 2])],
    widest: f64,
) -> Vec<String> {
    let mut out = Vec::new();
    let beams: Vec<_> = spatial::children(s, types::BEAM, storey)
        .into_iter()
        .map(|o| (Beam::from_values(&o.values).unwrap(), o))
        .collect();
    for (b, o) in &beams {
        let a = usize::from((b.start[1] - b.end[1]).abs() < (b.start[0] - b.end[0]).abs());
        let on = grids.iter().any(|(_, g)| {
            (g[0][a] - g[1][a]).abs() < 0.001
                && (g[0][a] - b.start[a]).abs() < 0.001
                && (g[0][a] - b.end[a]).abs() < 0.001
        });
        let mark = types::text(&o.values, 0).unwrap();
        if !on {
            out.push(format!(
                "beam {mark} {:.2?} {:.2?} is off the axes",
                b.start, b.end
            ));
        }
        let span = (b.start[0] - b.end[0]).hypot(b.start[1] - b.end[1]);
        // Only the last beam of a row at an end or a corner of the building may be longer.
        let goes_on = |p: [f64; 2]| {
            beams.iter().any(|(other, x)| {
                x.id != o.id
                    && (other.start[a] - other.end[a]).abs() < 0.001
                    && [other.start, other.end]
                        .iter()
                        .any(|q| (q[0] - p[0]).hypot(q[1] - p[1]) < 0.01)
            })
        };
        let limit = if goes_on(b.start) && goes_on(b.end) {
            widest
        } else {
            10.0
        };
        let depth = structural::section(s, b.section).unwrap().depth;
        if depth < span / 12.6 {
            out.push(format!("beam {mark} spans {span:.2}, only {depth:.2} deep"));
        }
        if span > limit + 0.01 {
            out.push(format!(
                "beam {mark} {:.2?} {:.2?} spans {span:.2}",
                b.start, b.end
            ));
        }
    }
    out
}

/// Heads of axes that lie on each other or on the mark of a section, on a plan at `scale`.
fn heads(s: &Snapshot, building: ObjectId, scale: f64) -> Vec<String> {
    let radius = 0.004 * scale;
    let grids = spatial::children(s, types::GRID, building);
    let mut marks: Vec<(String, [f64; 2])> = Vec::new();
    for grid in grids.iter().filter_map(|o| Grid::from_values(&o.values)) {
        let d = [grid.end[0] - grid.start[0], grid.end[1] - grid.start[1]];
        let out = |k: f64| k * radius / d[0].hypot(d[1]);
        for (p, k) in [(grid.start, out(-1.0)), (grid.end, out(1.0))] {
            marks.push((grid.label.clone(), [p[0] + d[0] * k, p[1] + d[1] * k]));
        }
    }
    let axes = marks.len();
    for view in spatial::children(s, types::MODEL_VIEW, building) {
        let view = ModelView::from_values(&view.values).unwrap();
        if let Some((a, b)) = view.line.filter(|_| view.kind == ViewKind::Section) {
            marks.extend([a, b].map(|p| ("a section".to_owned(), p)));
        }
    }
    let mut out = Vec::new();
    for (i, (name, p)) in marks.iter().take(axes).enumerate() {
        for (other, q) in &marks[i + 1..] {
            if (p[0] - q[0]).hypot(p[1] - q[1]) < 2.0 * radius {
                out.push(format!(
                    "the head of axis {name} lies on {other} at {p:.2?}"
                ));
            }
        }
    }
    out
}

/// What an architect would send back: columns free in rooms, before windows and doors or off the
/// axes, axes without columns, skewed beams and spans that are too wide.
#[allow(clippy::too_many_lines, reason = "one walk over the storeys")]
fn faults(env: &Env, widest: f64) -> Vec<String> {
    let s = env.document.snapshot();
    let mut out = Vec::new();
    let building = spatial::buildings(&s)[0].id;
    let grids: Vec<(String, [[f64; 2]; 2])> = spatial::children(&s, types::GRID, building)
        .iter()
        .map(|o| Grid::from_values(&o.values).unwrap())
        .map(|g| (g.label, [g.start, g.end]))
        .collect();
    let mut used = BTreeSet::new();
    let storeys = spatial::storeys(&s, building);
    for (k, storey) in storeys.iter().enumerate() {
        let storey = storey.storey.id;
        let objects = spatial::walls(&s, storey);
        let walls: Vec<(ObjectId, Wall)> = objects
            .iter()
            .filter_map(|o| Some((o.id, Wall::of(&s, o)?)))
            .filter(|(_, w)| w.height > 1.8)
            .collect();
        // Where two walls meet around a corner that points inside, the square between them is solid.
        let ended = |w: &Wall| {
            let length = (w.end[0] - w.start[0]).hypot(w.end[1] - w.start[1]);
            piece(w, [-w.thickness, length + w.thickness], 0.0)
        };
        let mut corners: Vec<Box2> = Vec::new();
        for (i, (_, v)) in walls.iter().enumerate() {
            for (_, w) in walls.iter().skip(i + 1) {
                let near = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]) < 0.01;
                if near(v.end, w.start) || near(v.start, w.end) {
                    let [a, b] = [ended(v), ended(w)];
                    corners.push([
                        [a[0][0].max(b[0][0]), a[0][1].max(b[0][1])],
                        [a[1][0].min(b[1][0]), a[1][1].min(b[1][1])],
                    ]);
                }
            }
        }
        let rooms = room::of_storey(&s, storey);
        let mut voids: Vec<Box2> = Vec::new();
        for o in spatial::objects(&s, types::ELEVATOR) {
            let e = elevator::Elevator::from_values(&o.values).unwrap();
            voids.push(around(&e.shaft_outline()));
        }
        for o in spatial::children(&s, types::STAIR, storey) {
            let st = stair::Stair::from_values(&o.values).unwrap();
            let height = storeys[k + 1].elevation() - storeys[k].elevation();
            let layout = stair::Layout::new(&st, height).unwrap();
            voids.push(around(&layout.footprint()));
        }
        let mut marks = BTreeSet::new();
        for o in spatial::children(&s, types::COLUMN, storey) {
            let mark = types::text(&o.values, 0).unwrap().to_owned();
            let c = Column::from_values(&o.values).unwrap();
            let section = structural::section(&s, c.section).unwrap();
            let mut half = [section.width / 2.0, section.depth / 2.0];
            if c.rotation.sin().abs() > 0.7 {
                half.reverse();
            }
            let at = c.center(&section);
            let column = [
                [at[0] - half[0], at[1] - half[1]],
                [at[0] + half[0], at[1] + half[1]],
            ];
            for a in 0..2 {
                let on = grids.iter().find(|(_, g)| {
                    (g[0][a] - g[1][a]).abs() < 0.001
                        && g[0][a] > column[0][a]
                        && g[0][a] < column[1][a]
                        && at[1 - a] > g[0][1 - a].min(g[1][1 - a])
                        && at[1 - a] < g[0][1 - a].max(g[1][1 - a])
                });
                match on {
                    Some((label, _)) => _ = used.insert(label.clone()),
                    None => out.push(format!("{mark} at {at:.2?} is on no axis across {a}")),
                }
            }
            let mut solid = corners.clone();
            for (id, w) in &walls {
                let length = (w.end[0] - w.start[0]).hypot(w.end[1] - w.start[1]);
                solid.push(piece(w, [0.0, length], 0.0));
                for (hole, item) in insert::hosted(&s, *id) {
                    let (from, to) = item.extent();
                    let door = spatial::type_of(&s, hole.id).as_deref() == Some(types::DOOR);
                    let reach = if door { (to - from).min(0.9) } else { 0.5 };
                    if meet(&column, &piece(w, [from, to], reach)) {
                        let what = if door { "door" } else { "window" };
                        out.push(format!("{mark} at {at:.2?} is before a {what}"));
                    }
                }
            }
            if voids.iter().any(|v| meet(&column, v)) {
                out.push(format!("{mark} at {at:.2?} is in a shaft or a stair"));
            }
            // How far it stands out of the walls.
            let mut proud = 0.0_f64;
            let mut into = String::new();
            for i in 0..=20 {
                for j in 0..=20 {
                    let [u, v] = [i, j].map(|n| f64::from(n) / 10.0 - 1.0);
                    let p = [at[0] + half[0] * u, at[1] + half[1] * v];
                    let gap = solid
                        .iter()
                        .map(|b| {
                            let d = [0, 1].map(|a| (b[0][a] - p[a]).max(p[a] - b[1][a]).max(0.0));
                            d[0].hypot(d[1])
                        })
                        .fold(f64::INFINITY, f64::min);
                    if gap > proud {
                        proud = gap;
                        into = rooms
                            .iter()
                            .find(|r| in_ring(&r.footprint.polygon, p))
                            .map_or_else(|| "nothing".to_owned(), |r| r.room.name.clone());
                    }
                }
            }
            let hall = ["Shop", "Lobby", "hall", "Hall", "Waiting", "Canteen"];
            if proud > 0.11 && !(k == 0 && hall.iter().any(|h| into.contains(h))) {
                out.push(format!(
                    "{mark} at {at:.2?} stands {proud:.2} m out in {into}"
                ));
            }
            if !marks.insert(mark.clone()) || !mark.starts_with(&format!("C{}", k + 1)) {
                out.push(format!("the mark {mark} on storey {k}"));
            }
        }
        out.extend(beam_faults(&s, storey, &grids, widest));
    }
    for (label, g) in &grids {
        if !used.contains(label) {
            out.push(format!("axis {label} {g:.2?} has no column"));
        }
    }
    if used.is_empty() {
        out.push("no columns".to_owned());
    }
    out
}

fn sound(brief: Brief) {
    let widest = if brief.building_type == BuildingType::Apartment {
        8.0
    } else {
        9.0
    };
    let env = shell(&brief).unwrap();
    let report = env.add(&[Part::Structure]);
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    let mut found = faults(&env, widest);
    let s = env.document.snapshot();
    let building = spatial::buildings(&s)[0].id;
    let ground = spatial::storeys(&s, building)[0].storey.id;
    let scale = PlanView::from_values(&view::of_storey(&s, ground)[0].values).map(|v| v.scale);
    found.extend(heads(&s, building, scale.unwrap()));
    assert!(
        found.is_empty(),
        "{} faults\n{}",
        found.len(),
        found.join("\n")
    );
    let again = env.add(&[Part::Structure]);
    assert_eq!(again.steps, 0, "a second run adds: {:?}", again.parts);
}

fn brief(building_type: BuildingType, storeys: u32) -> Brief {
    Brief {
        building_type,
        storeys: Some(storeys),
        parts: Some(Vec::new()),
        ..Brief::default()
    }
}

#[test]
fn an_apartment_block_with_shops_is_sound() {
    sound(Brief {
        units: Some(12),
        shops: Some(true),
        ..brief(BuildingType::Apartment, 4)
    });
}

#[test]
fn a_hotel_is_sound() {
    sound(Brief {
        gross_area: Some(3000.0),
        ..brief(BuildingType::Hotel, 5)
    });
}

#[test]
fn a_school_is_sound() {
    sound(Brief {
        gross_area: Some(3000.0),
        ..brief(BuildingType::School, 3)
    });
}

#[test]
fn an_office_with_two_wings_is_sound() {
    sound(Brief {
        gross_area: Some(3200.0),
        shape: Shape::L,
        ..brief(BuildingType::Office, 4)
    });
}

#[test]
fn a_public_building_is_sound() {
    sound(Brief {
        gross_area: Some(1500.0),
        ..brief(BuildingType::Public, 2)
    });
}

#[test]
fn an_office_around_a_court_is_sound() {
    sound(Brief {
        shape: Shape::Courtyard,
        ..brief(BuildingType::Office, 3)
    });
}

#[test]
fn an_apartment_block_with_two_wings_is_sound() {
    sound(Brief {
        shape: Shape::L,
        ..brief(BuildingType::Apartment, 4)
    });
}

fn on_plot(brief: Brief, width: f64, depth: f64) -> Brief {
    Brief {
        site: Some(SiteBrief { width, depth }),
        ..brief
    }
}

#[test]
fn a_point_block_is_sound() {
    sound(on_plot(
        Brief {
            units: Some(8),
            ..brief(BuildingType::Apartment, 4)
        },
        15.0,
        25.0,
    ));
}

#[test]
fn a_compact_office_is_sound() {
    sound(on_plot(
        Brief {
            gross_area: Some(900.0),
            ..brief(BuildingType::Office, 4)
        },
        20.0,
        25.0,
    ));
}
