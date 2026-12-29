//! Where runs pass through walls and floors, and the openings they need there.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::floor::{self, FLOOR_SLOTS, Floor, VERTICAL_SLOTS};
use crate::insert::Insert;
use crate::run::{self, Derived};
use crate::types::{self, FLOOR, STOREY};
use crate::wall::Wall;
use crate::{spatial, topo};

/// An opening a run needs.
#[derive(Debug, Clone, PartialEq)]
pub enum Penetration {
    /// A rectangle in a wall.
    Wall {
        /// The run.
        run: ObjectId,
        /// The wall.
        wall: ObjectId,
        /// From the wall's start to the middle of the opening.
        distance: f64,
        /// Width.
        width: f64,
        /// Height.
        height: f64,
        /// Above the wall's base.
        sill: f64,
    },
    /// A rectangle in a floor.
    Floor {
        /// The run.
        run: ObjectId,
        /// The floor.
        floor: ObjectId,
        /// The corners.
        points: [[f64; 2]; 4],
    },
}

impl Penetration {
    /// The wall or floor.
    #[must_use]
    pub fn host(&self) -> ObjectId {
        match self {
            Self::Wall { wall, .. } => *wall,
            Self::Floor { floor, .. } => *floor,
        }
    }
}

/// What the runs ask of walls and floors.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plan {
    /// The openings to make.
    pub openings: Vec<Penetration>,
    /// Crossings, as run and wall, where no opening fits: too near an end or the top of the wall,
    /// or across a door, window or another opening.
    pub blocked: Vec<(ObjectId, ObjectId)>,
}

/// Where the segments `a` to `b` and `c` to `d` cross: the parts of each.
fn crossing(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> Option<(f64, f64)> {
    let r = [b[0] - a[0], b[1] - a[1]];
    let s = [d[0] - c[0], d[1] - c[1]];
    let den = r[0] * s[1] - r[1] * s[0];
    if den.abs() < 1.0e-9 {
        return None;
    }
    let q = [c[0] - a[0], c[1] - a[1]];
    let t = (q[0] * s[1] - q[1] * s[0]) / den;
    let u = (q[0] * r[1] - q[1] * r[0]) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some((t, u))
}

/// The openings the runs of `only` (all runs when empty) need and do not have yet, `clearance`
/// meters wider than the run on every side.
#[must_use]
pub fn needed(snapshot: &Snapshot, only: &[ObjectId], clearance: f64) -> Plan {
    let runs: Vec<_> = run::all(snapshot)
        .into_iter()
        .filter(|d| only.is_empty() || only.contains(&d.id))
        .filter(|d| !crate::phase::is_demolished(snapshot, d.id))
        .collect();
    let mut out = Plan::default();
    let shell = Shell {
        walls: walls(snapshot),
        holes: holes(snapshot),
        floors: floors(snapshot),
    };
    for d in &runs {
        for segment in d.world_path().windows(2) {
            let &[p, q] = segment else {
                continue;
            };
            if is_riser(p, q) {
                shell.through_floors(d, [p, q], clearance, &mut out);
            } else {
                shell.through_walls(d, [p, q], clearance, &mut out);
            }
        }
    }
    out
}

/// Every wall and floor the run `run` passes, in its order, with the size of the run itself: also
/// where there is an opening, and where none fits.
#[must_use]
pub fn crossed(snapshot: &Snapshot, run: ObjectId) -> Vec<Penetration> {
    let derived = spatial::get(snapshot, run).and_then(|o| run::derived(snapshot, &o));
    let Some(d) = derived else {
        return Vec::new();
    };
    let shell = Shell {
        walls: walls(snapshot),
        holes: Vec::new(),
        floors: floors(snapshot)
            .into_iter()
            .map(|(id, top, outer, _)| (id, top, outer, Vec::new()))
            .collect(),
    };
    let mut out = Plan::default();
    for segment in d.world_path().windows(2) {
        let &[p, q] = segment else {
            continue;
        };
        if is_riser(p, q) {
            shell.through_floors(&d, [p, q], 0.0, &mut out);
        } else {
            let high = d.run.outer().1;
            for (wall, w, level) in &shell.walls {
                for [distance, width, z] in passes(&d, [p, q], w, *level) {
                    out.openings.push(Penetration::Wall {
                        run,
                        wall: *wall,
                        distance,
                        width,
                        height: high,
                        sill: z - high / 2.0,
                    });
                }
            }
        }
    }
    out.openings
}

/// Whether the segment from `p` to `q` of a run goes straight up.
fn is_riser(p: [f64; 3], q: [f64; 3]) -> bool {
    (q[0] - p[0]).hypot(q[1] - p[1]) <= 1.0e-6
}

/// Where the segment from `p` to `q` of the run `d` passes the wall `w` of a storey at `level`: the
/// distance from the wall's start, the width it takes along the wall and its height above the
/// wall's base.
/// An arc wall is passed facet by facet, so a run can pass it twice.
fn passes(d: &Derived, segment: [[f64; 3]; 2], w: &Wall, level: f64) -> Vec<[f64; 3]> {
    if !w.is_arc() {
        return pass(d, segment, w, level).into_iter().collect();
    }
    let facets = w.facets();
    let step = w.length() / facets.len().max(1) as f64;
    let mut out: Vec<[f64; 3]> = Vec::new();
    for (k, facet) in facets.iter().enumerate() {
        if let Some([at, width, z]) = pass(d, segment, facet, level) {
            let distance = step * (k as f64 + at / facet.length().max(f64::MIN_POSITIVE));
            // Through the edge of two facets it passes once.
            if out.last().is_none_or(|o| (o[0] - distance).abs() > 1.0e-6) {
                out.push([distance, width, z]);
            }
        }
    }
    out
}

/// [`passes`] for one straight wall.
fn pass(d: &Derived, [p, q]: [[f64; 3]; 2], w: &Wall, level: f64) -> Option<[f64; 3]> {
    let (t, u) = crossing([p[0], p[1]], [q[0], q[1]], w.start, w.end)?;
    let z = p[2] + t * (q[2] - p[2]) - level - w.base_offset;
    if z < 0.0 || z > w.height {
        return None;
    }
    // A run that meets the wall at an angle cuts a wider slot.
    let along = [w.end[0] - w.start[0], w.end[1] - w.start[1]];
    let length = along[0].hypot(along[1]);
    let flat = (q[0] - p[0]).hypot(q[1] - p[1]);
    let sine = ((q[0] - p[0]) * along[1] - (q[1] - p[1]) * along[0]).abs() / (flat * length);
    Some([u * length, d.run.outer().0 / sine.max(0.2), z])
}

/// A floor with its top, outline and openings.
type Slab = (ObjectId, f64, Vec<[f64; 2]>, Vec<Vec<[f64; 2]>>);

/// What runs may have to pass.
struct Shell {
    /// Walls with their storey's elevation.
    walls: Vec<(ObjectId, Wall, f64)>,
    /// Doors, windows and openings with their walls.
    holes: Vec<(ObjectId, Insert, ObjectId)>,
    floors: Vec<Slab>,
}

/// The walls of every storey with their elevation; a run may rise through several.
fn walls(snapshot: &Snapshot) -> Vec<(ObjectId, Wall, f64)> {
    let mut walls = Vec::new();
    for storey in spatial::objects(snapshot, STOREY) {
        let level = spatial::storey_elevation(snapshot, &storey);
        let found = floor::storey_walls(snapshot, storey.id);
        let mut facets: BTreeMap<ObjectId, usize> = BTreeMap::new();
        for (id, _) in &found {
            *facets.entry(*id).or_default() += 1;
        }
        // An arc wall comes as its facets and is taken whole, once.
        for (id, w) in found {
            let whole = match facets.remove(&id) {
                None => continue,
                Some(1) => Some(w),
                Some(_) => spatial::get(snapshot, id)
                    .and_then(|o| Wall::of(snapshot, &o))
                    .filter(Wall::is_arc),
            };
            if let Some(whole) = whole
                && !crate::phase::is_demolished(snapshot, id)
            {
                walls.push((id, whole, level));
            }
        }
    }
    walls
}

fn holes(snapshot: &Snapshot) -> Vec<(ObjectId, Insert, ObjectId)> {
    [types::DOOR, types::WINDOW, types::WALL_OPENING]
        .iter()
        .flat_map(|key| spatial::objects(snapshot, key))
        .filter_map(|o| Some((o.header.owner?, Insert::of(snapshot, &o)?, o.id)))
        .collect()
}

fn floors(snapshot: &Snapshot) -> Vec<Slab> {
    spatial::objects(snapshot, FLOOR)
        .into_iter()
        .filter_map(|o| {
            let owner = spatial::get(snapshot, o.header.owner?)?;
            let floor = Floor::read(&o.values, FLOOR_SLOTS)?;
            let top = spatial::storey_elevation(snapshot, &owner) + floor.top_offset;
            let outer = floor.boundary_in(snapshot)?.loops.first()?.clone();
            let cuts: Vec<Vec<[f64; 2]>> =
                spatial::children(snapshot, types::VERTICAL_OPENING, o.id)
                    .iter()
                    .filter_map(|c| {
                        Floor::read(&c.values, VERTICAL_SLOTS)?
                            .boundary_in(snapshot)?
                            .loops
                            .first()
                            .cloned()
                    })
                    .collect();
            Some((o.id, top, outer, cuts))
        })
        .collect()
}

impl Shell {
    fn through_walls(&self, d: &Derived, [p, q]: [[f64; 3]; 2], clearance: f64, out: &mut Plan) {
        let high = d.run.outer().1;
        let holes = &self.holes;
        for (id, w, level) in &self.walls {
            for [distance, width, z] in passes(d, [p, q], w, *level) {
                let width = width + 2.0 * clearance;
                let height = high + 2.0 * clearance;
                let sill = z - high / 2.0 - clearance;
                let length = w.length();
                let open = holes.iter().any(|(host, i, _)| {
                    host == id
                        && (i.distance - distance).abs() <= i.width / 2.0
                        && i.sill <= z
                        && i.sill + i.height >= z
                });
                if open {
                    continue;
                }
                let (left, right) = (distance - width / 2.0, distance + width / 2.0);
                let across = holes.iter().any(|(host, i, _)| {
                    host == id && (i.distance - distance).abs() < (i.width + width) / 2.0
                });
                if across || left < 0.0 || right > length || sill + height > w.height {
                    out.blocked.push((d.id, *id));
                    continue;
                }
                add_wall(
                    &mut out.openings,
                    d.id,
                    *id,
                    [left, right],
                    [sill.max(0.0), sill + height],
                );
            }
        }
    }

    fn through_floors(&self, d: &Derived, [p, q]: [[f64; 3]; 2], clearance: f64, out: &mut Plan) {
        let (wide, high) = d.run.outer();
        let (low, top) = (p[2].min(q[2]), p[2].max(q[2]));
        for (id, z, outer, cuts) in &self.floors {
            let at = [p[0], p[1]];
            if low < *z - 1.0e-6
                && top > *z + 1.0e-6
                && topo::contains(outer, at)
                && !cuts.iter().any(|c| topo::contains(c, at))
            {
                let (x, y) = (wide / 2.0 + clearance, high / 2.0 + clearance);
                out.openings.push(Penetration::Floor {
                    run: d.id,
                    floor: *id,
                    points: [
                        [at[0] - x, at[1] - y],
                        [at[0] + x, at[1] - y],
                        [at[0] + x, at[1] + y],
                        [at[0] - x, at[1] + y],
                    ],
                });
            }
        }
    }
}

/// Adds an opening of `across` by `up` to `wall`, or widens one of that wall that it overlaps.
fn add_wall(
    out: &mut Vec<Penetration>,
    run: ObjectId,
    wall: ObjectId,
    across: [f64; 2],
    up: [f64; 2],
) {
    for other in out.iter_mut() {
        if let Penetration::Wall {
            wall: host,
            distance,
            width,
            height,
            sill,
            ..
        } = other
            && *host == wall
            && across[0] < *distance + *width / 2.0
            && across[1] > *distance - *width / 2.0
        {
            let left = across[0].min(*distance - *width / 2.0);
            let right = across[1].max(*distance + *width / 2.0);
            let bottom = up[0].min(*sill);
            let top = up[1].max(*sill + *height);
            (*distance, *width) = ((left + right) / 2.0, right - left);
            (*sill, *height) = (bottom, top - bottom);
            return;
        }
    }
    out.push(Penetration::Wall {
        run,
        wall,
        distance: (across[0] + across[1]) / 2.0,
        width: across[1] - across[0],
        height: up[1] - up[0],
        sill: up[0],
    });
}
