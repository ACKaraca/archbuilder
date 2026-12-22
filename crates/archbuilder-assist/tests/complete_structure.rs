//! The structure added to buildings that stand: aligned columns out of openings and rooms,
//! supported beams and foundations, and nothing twice.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use archbuilder_assist::Brief;
use archbuilder_assist::brief::BuildingType;
use archbuilder_assist::complete::Part;
use archbuilder_model::foundation::{Foundation, FoundationKind};
use archbuilder_model::structural::{self, Beam, Column};
use archbuilder_model::types::{BEAM, COLUMN, DOOR, FOUNDATION};
use archbuilder_model::wall::Wall;
use archbuilder_model::{insert, room, spatial};
use common::*;

type P = [f64; 2];

fn gap(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Along and across a wall's line.
fn project(w: &Wall, p: P) -> (f64, f64) {
    let l = w.length();
    let d = [(w.end[0] - w.start[0]) / l, (w.end[1] - w.start[1]) / l];
    let v = [p[0] - w.start[0], p[1] - w.start[1]];
    (v[0] * d[0] + v[1] * d[1], (v[0] * d[1] - v[1] * d[0]).abs())
}

#[allow(clippy::too_many_lines, reason = "one walk over the storeys")]
fn check(env: &Env) -> usize {
    let s = env.document.snapshot();
    let mut all = 0;
    for building in spatial::buildings(&s) {
        let mut below: Vec<P> = Vec::new();
        for (k, storey) in spatial::storeys(&s, building.id).iter().enumerate() {
            // Each column's middle and half sizes.
            let columns: Vec<(P, P)> = spatial::children(&s, COLUMN, storey.storey.id)
                .iter()
                .map(|o| {
                    let c = Column::from_values(&o.values).unwrap();
                    let section = structural::section(&s, c.section).unwrap();
                    (
                        c.center(&section),
                        [section.width / 2.0, section.depth / 2.0],
                    )
                })
                .collect();
            let walls: Vec<(_, Wall)> = spatial::walls(&s, storey.storey.id)
                .iter()
                .map(|o| (o.id, Wall::of(&s, o).unwrap()))
                .filter(|(_, w)| w.height > 1.8)
                .collect();
            let rooms = room::of_storey(&s, storey.storey.id);
            for &(at, half) in &columns {
                if k > 0 {
                    assert!(
                        below.iter().any(|b| gap(*b, at) < 0.01),
                        "not aligned: {at:?} {k}"
                    );
                }
                let mut nearest = f64::INFINITY;
                for (id, w) in &walls {
                    let (along, across) = project(w, at);
                    let beside = (along.clamp(0.0, w.length()) - along).hypot(across);
                    nearest = nearest.min(beside);
                    let x = (w.end[0] - w.start[0]).abs() > (w.end[1] - w.start[1]).abs();
                    let (long, short) = if x {
                        (half[0], half[1])
                    } else {
                        (half[1], half[0])
                    };
                    for (hole, item) in insert::hosted(&s, *id) {
                        let (from, to) = item.extent();
                        // A door also keeps the floor before and behind it.
                        let door = spatial::type_of(&s, hole.id).as_deref() == Some(DOOR);
                        let reach = if door { 0.7 } else { 0.0 };
                        // The wall's line is its outer face on the facade.
                        assert!(
                            across > w.thickness + short + reach - 0.02
                                || along < from - long + 0.02
                                || along > to + long - 0.02,
                            "column in an opening: {at:?} {across} {along} {from} {to} storey {k}"
                        );
                    }
                }
                let in_room = rooms.iter().any(|r| inside(&r.footprint.polygon, at));
                assert!(
                    !(in_room && nearest > 0.5 && nearest < 1.2),
                    "column in a room near a wall: {at:?} {nearest} storey {k}"
                );
            }
            for o in spatial::children(&s, BEAM, storey.storey.id) {
                let b = Beam::from_values(&o.values).unwrap();
                assert!(
                    (b.start[0] - b.end[0]).abs() < 0.001 || (b.start[1] - b.end[1]).abs() < 0.001,
                    "a skewed beam: {:?} {:?}",
                    b.start,
                    b.end
                );
                for end in [b.start, b.end] {
                    let on_column = columns.iter().any(|c| gap(c.0, end) < 0.05);
                    let on_wall = walls.iter().any(|(_, w)| {
                        let (along, across) = project(w, end);
                        across < w.thickness && along > -0.4 && along < w.length() + 0.4
                    });
                    assert!(on_column || on_wall, "beam end on nothing: {end:?}");
                }
            }
            let foundations: Vec<Foundation> = spatial::children(&s, FOUNDATION, storey.storey.id)
                .iter()
                .map(|o| Foundation::from_values(&o.values).unwrap())
                .collect();
            if k == 0 {
                let raft = foundations.iter().any(|f| f.kind == FoundationKind::Raft);
                for &(at, _) in &columns {
                    assert!(
                        raft || foundations.iter().any(|f| gap(f.at, at) < 0.05),
                        "column without a footing: {at:?}"
                    );
                }
                assert!(!foundations.is_empty(), "no foundation");
                for f in &foundations {
                    let held = match f.kind {
                        FoundationKind::Strip => f.wall.is_some(),
                        FoundationKind::Raft => !columns.is_empty(),
                        _ => columns.iter().any(|c| gap(c.0, f.at) < 0.05),
                    };
                    assert!(held, "footing under nothing: {f:?}");
                }
            }
            all += columns.len() + foundations.len();
            all += spatial::children(&s, BEAM, storey.storey.id).len();
            below = columns.iter().map(|c| c.0).collect();
        }
    }
    all
}

fn inside(polygon: &[P], p: P) -> bool {
    let mut hit = false;
    let Some(mut last) = polygon.last().copied() else {
        return false;
    };
    for &q in polygon {
        if (q[1] > p[1]) != (last[1] > p[1])
            && p[0] < (last[0] - q[0]) * (p[1] - q[1]) / (last[1] - q[1]) + q[0]
        {
            hit = !hit;
        }
        last = q;
    }
    hit
}

fn structure(env: &Env) {
    let before = errors(env);
    let report = env.add(&[Part::Structure]);
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    let made = check(env);
    assert!(made > 0);
    assert_eq!(errors(env), before);
    let again = env.add(&[Part::Structure]);
    assert_eq!(again.steps, 0, "{:?}", again.parts);
    assert_eq!(check(env), made);
}

#[test]
fn a_house_stands_on_its_walls_or_a_frame() {
    structure(&built(&Brief {
        storeys: Some(2),
        ..Brief::default()
    }));
}

#[test]
fn an_apartment_block_gets_an_aligned_frame() {
    structure(&built(&Brief {
        building_type: BuildingType::Apartment,
        storeys: Some(5),
        ..Brief::default()
    }));
}

#[test]
fn an_office_gets_an_aligned_frame() {
    structure(&built(&Brief {
        building_type: BuildingType::Office,
        storeys: Some(6),
        ..Brief::default()
    }));
}

#[test]
fn a_school_gets_an_aligned_frame() {
    structure(&built(&Brief {
        building_type: BuildingType::School,
        storeys: Some(3),
        ..Brief::default()
    }));
}

#[test]
fn two_rooms_drawn_by_hand() {
    structure(&drawn());
}
