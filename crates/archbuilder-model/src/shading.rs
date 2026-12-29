//! What throws a shadow on a building without closing a room of it: the parts of slabs and roofs
//! that reach past the walls, walls no room stands behind, and the masses around it. An energy
//! analysis takes them as plane faces.

use arc_base::{Limits, ObjectId, Tolerance};
use arc_doc::Snapshot;
use arc_geom::{BooleanOp, Region};

use crate::floor::{self, Boundary};
use crate::loads;
use crate::mass::{self, Mass};
use crate::terrain::Plane;
use crate::{bodies, cleanup, phase, roof, room, spatial, types};

/// The smallest part of a slab or roof that counts, in square meters: less is the joint between
/// a slab's edge and the face of a wall.
const LEAST: f64 = 0.1;

/// What throws the shadow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A slab that reaches past the walls, such as a balcony.
    Slab,
    /// The overhang of a roof.
    Eave,
    /// A wall without a room behind it.
    Wall,
    /// A mass beside the building.
    Mass,
}

/// One plane face that throws a shadow.
#[derive(Debug, Clone, PartialEq)]
pub struct Shade {
    /// What it is.
    pub kind: Kind,
    /// The element it is of.
    pub element: ObjectId,
    /// The corners.
    pub points: Vec<[f64; 3]>,
}

fn combined(a: Region, b: &Region, op: BooleanOp) -> Option<Region> {
    match arc_geom::boolean(&a, b, op, &Tolerance::DEFAULT, &Limits::DEFAULT) {
        Ok(found) => found,
        // Better a part that is too large than one that is lost.
        Err(_) => Some(a),
    }
}

fn united(all: impl IntoIterator<Item = Region>) -> Option<Region> {
    all.into_iter().fold(None, |whole, one| match whole {
        Some(whole) => combined(whole, &one, BooleanOp::Union),
        None => Some(one),
    })
}

/// The rooms and the walls around them on `storey`, in plan.
fn shell(snapshot: &Snapshot, storey: ObjectId) -> Option<Region> {
    let rooms = room::of_storey(snapshot, storey);
    let rooms = rooms
        .iter()
        .filter(|e| e.area().is_some())
        .filter_map(|e| bodies::region(&e.footprint.polygon));
    let walls = spatial::walls(snapshot, storey);
    let walls = walls
        .iter()
        .flat_map(|w| cleanup::wall_outline(snapshot, w))
        .filter_map(|l| bodies::region(&l));
    united(rooms.chain(walls))
}

/// The faces of `region` on `plane`: one for each part without holes, triangles for the others.
fn faces(region: &Region, plane: Plane) -> Vec<Vec<[f64; 3]>> {
    let mut out = Vec::new();
    for part in region.parts() {
        let Some(boundary) = Region::new(vec![part.clone()])
            .ok()
            .and_then(|r| Boundary::of_region(&r))
            .filter(|b| b.area() >= LEAST)
        else {
            continue;
        };
        let flat = boundary.flattened(0.01);
        let plain = match flat.as_slice() {
            [one] => vec![one.clone()],
            _ => boundary
                .pieces(plane)
                .into_iter()
                .map(|p| p.points)
                .collect(),
        };
        out.extend(
            plain
                .into_iter()
                .map(|l| l.iter().map(|p| [p[0], p[1], plane.z(*p)]).collect()),
        );
    }
    out
}

/// The parts of `region` past every one of `shells`.
fn past(region: Region, shells: &[Option<&Region>]) -> Option<Region> {
    shells
        .iter()
        .flatten()
        .try_fold(region, |rest, s| combined(rest, s, BooleanOp::Difference))
}

/// The slopes of a roof as regions with their planes.
fn slopes(surface: &roof::Surface) -> Vec<(Plane, Region)> {
    let near = |a: f64, b: f64| (a - b).abs() < 1.0e-6;
    let mut out: Vec<(Plane, Region)> = Vec::new();
    for piece in surface.pieces() {
        let Some(region) = bodies::region(&piece.points) else {
            continue;
        };
        let same = |p: &Plane| {
            near(p.grad[0], piece.plane.grad[0])
                && near(p.grad[1], piece.plane.grad[1])
                && near(p.z([0.0; 2]), piece.plane.z([0.0; 2]))
        };
        if let Some(slope) = out.iter_mut().find(|(p, _)| same(p)) {
            if let Some(whole) = combined(slope.1.clone(), &region, BooleanOp::Union) {
                slope.1 = whole;
            }
        } else {
            out.push((piece.plane, region));
        }
    }
    out
}

/// The walls of `storey` that no enclosed room has a side on, as faces on their base lines.
fn free_walls(snapshot: &Snapshot, storey: ObjectId, level: f64) -> Vec<Shade> {
    let walls = floor::storey_walls(snapshot, storey);
    let mut used = std::collections::BTreeSet::new();
    for entry in room::of_storey(snapshot, storey) {
        if entry.area().is_none() {
            continue;
        }
        for line in std::iter::once(&entry.footprint.polygon).chain(&entry.footprint.holes) {
            for (a, b) in line.iter().zip(line.iter().cycle().skip(1)) {
                used.extend(loads::wall_along(*a, *b, &walls));
            }
        }
    }
    walls
        .iter()
        .filter(|(id, _)| !used.contains(id) && !phase::is_demolished(snapshot, *id))
        .map(|(id, w)| {
            let (low, high) = (level + w.base_offset, level + w.base_offset + w.height);
            let at = |p: [f64; 2], z: f64| [p[0], p[1], z];
            Shade {
                kind: Kind::Wall,
                element: *id,
                points: vec![
                    at(w.start, low),
                    at(w.end, low),
                    at(w.end, high),
                    at(w.start, high),
                ],
            }
        })
        .collect()
}

/// The sides and the top of a mass that stands clear of `shells`.
fn neighbor(snapshot: &Snapshot, object: &arc_doc::Object, shells: &[Region]) -> Vec<Shade> {
    let Some(mass) = Mass::from_values(&object.values) else {
        return Vec::new();
    };
    let over = |s: &Region| {
        bodies::region(&mass.points)
            .and_then(|m| combined(m, s, BooleanOp::Intersection))
            .is_some()
    };
    // A mass over the rooms is the study the building was drawn from.
    if shells.iter().any(over) {
        return Vec::new();
    }
    let base = mass::base(snapshot, object, &mass);
    let ring = |t: f64| -> Vec<[f64; 3]> {
        mass.ring(t)
            .into_iter()
            .map(|p| [p[0], p[1], base + mass.height * t])
            .collect()
    };
    let rings: Vec<Vec<[f64; 3]>> = mass.levels().into_iter().map(ring).collect();
    let mut faces: Vec<Vec<[f64; 3]>> = Vec::new();
    for (low, high) in rings.iter().zip(rings.iter().skip(1)) {
        let low = low.iter().zip(low.iter().cycle().skip(1));
        let high = high.iter().zip(high.iter().cycle().skip(1));
        faces.extend(low.zip(high).map(|((a, b), (d, c))| vec![*a, *b, *c, *d]));
    }
    // A mass that ends in a point has no top.
    faces.extend(rings.last().filter(|_| mass.top > 1.0e-6).cloned());
    faces
        .into_iter()
        .map(|points| Shade {
            kind: Kind::Mass,
            element: object.id,
            points,
        })
        .collect()
}

/// Everything of the project that throws a shadow without closing a room.
#[must_use]
pub fn of(snapshot: &Snapshot) -> Vec<Shade> {
    let mut out = Vec::new();
    let mut shells: Vec<Region> = Vec::new();
    let standing = |key: &str| -> Vec<_> {
        spatial::objects(snapshot, key)
            .into_iter()
            .filter(|o| !phase::is_demolished(snapshot, o.id))
            .collect()
    };
    let (floors, roofs) = (standing(types::FLOOR), standing(types::ROOF));
    for building in spatial::buildings(snapshot) {
        let mut below: Option<Region> = None;
        for (k, entry) in spatial::storeys(snapshot, building.id).iter().enumerate() {
            let id = entry.storey.id;
            let here = shell(snapshot, id);
            let owned = |o: &&std::sync::Arc<arc_doc::Object>| o.header.owner == Some(id);
            let around = [here.as_ref(), below.as_ref()];
            // The slab of the lowest storey lies on the ground.
            for object in floors.iter().filter(owned).filter(|_| k > 0) {
                let found = floor::Derived::of(snapshot, object).and_then(|d| {
                    let rest = past(d.boundary.region().ok()?, &around)?;
                    Some(faces(&rest, d.plane))
                });
                out.extend(found.into_iter().flatten().map(|points| Shade {
                    kind: Kind::Slab,
                    element: object.id,
                    points,
                }));
            }
            for object in roofs.iter().filter(owned) {
                let Ok(derived) = roof::Derived::of(snapshot, object) else {
                    continue;
                };
                for (plane, region) in slopes(&derived.surface) {
                    let rest = past(region, &around);
                    let found = rest.map(|r| faces(&r, plane)).unwrap_or_default();
                    out.extend(found.into_iter().map(|points| Shade {
                        kind: Kind::Eave,
                        element: object.id,
                        points,
                    }));
                }
            }
            out.extend(free_walls(snapshot, id, entry.elevation()));
            shells.extend(here.clone());
            below = here;
        }
    }
    for object in standing(types::MASS) {
        out.extend(neighbor(snapshot, &object, &shells));
    }
    out
}
