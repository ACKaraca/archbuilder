//! Plot, terrain, access, parking and planting around the buildings.
//!
//! The layout is worked out in a frame whose street is at low `v`; [`Frame`] turns it to the
//! side of the world that most entrances face. What the document has is kept: the property line is
//! the plot, and terrain, pads, paving, parking bays and trees are only added where they lack.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::{ObjectId, Result};
use arc_doc::Snapshot;
use archbuilder_model::element_type::{self, TypeKind};
use archbuilder_model::family::library;
use archbuilder_model::family::loaded::{self, Component};
use archbuilder_model::insert::Insert;
use archbuilder_model::wall::Wall;
use archbuilder_model::{floor::Floor, room, spatial, topo, types};
use serde_json::{Value, json};

use super::{Completion, Scene, read};
use crate::geom::meters;
use crate::outside;
use crate::plan::{Finding, Severity, Use};
use crate::rules::Rules;
use crate::steps::{Step, reference};

/// Bay width, accessible bay width and bay depth, the aisle, and the width of the driveway.
const BAY: f64 = 2.5;
const BAY_ACCESSIBLE: f64 = 3.6;
pub(super) const BAY_DEPTH: f64 = 5.0;
pub(crate) const AISLE: f64 = 6.0;
const DRIVE: f64 = 5.5;
/// Two rows of bays and the aisle between them.
const MODULE: f64 = 2.0 * BAY_DEPTH + AISLE;
/// The width of a path to an entrance.
const PATH: f64 = 1.6;
/// The pavement in front of shops.
const FORECOURT: f64 = 3.0;
/// How far the ground lies under the ground floor, and the pads under the buildings.
const GROUND: f64 = 0.02;
const PAD_DEPTH: f64 = 0.3;
/// The fall of the ground behind the last paved place.
const FALL: f64 = 0.015;
/// The most trees and shrubs.
const MAX_PLANTS: usize = 200;

/// A rectangle in plan, in meters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Rect {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl Rect {
    pub(crate) fn of(points: impl IntoIterator<Item = [f64; 2]>) -> Option<Self> {
        points.into_iter().fold(None, |r, [x, y]| {
            let p = Self {
                x0: x,
                y0: y,
                x1: x,
                y1: y,
            };
            Some(r.map_or(p, |r: Self| r.union(p)))
        })
    }

    pub(crate) fn union(self, o: Self) -> Self {
        Self {
            x0: self.x0.min(o.x0),
            y0: self.y0.min(o.y0),
            x1: self.x1.max(o.x1),
            y1: self.y1.max(o.y1),
        }
    }

    pub(crate) fn grown(self, by: f64) -> Self {
        Self {
            x0: self.x0 - by,
            y0: self.y0 - by,
            x1: self.x1 + by,
            y1: self.y1 + by,
        }
    }

    pub(crate) fn overlaps(self, o: Self) -> bool {
        self.x0 < o.x1 - 1e-6
            && o.x0 < self.x1 - 1e-6
            && self.y0 < o.y1 - 1e-6
            && o.y0 < self.y1 - 1e-6
    }

    pub(crate) fn holds(self, o: Self) -> bool {
        self.x0 <= o.x0 + 1e-6
            && self.y0 <= o.y0 + 1e-6
            && self.x1 >= o.x1 - 1e-6
            && self.y1 >= o.y1 - 1e-6
    }

    pub(crate) fn contains(self, p: [f64; 2]) -> bool {
        p[0] >= self.x0 && p[0] <= self.x1 && p[1] >= self.y0 && p[1] <= self.y1
    }

    pub(crate) fn middle(self) -> [f64; 2] {
        [
            f64::midpoint(self.x0, self.x1),
            f64::midpoint(self.y0, self.y1),
        ]
    }

    pub(crate) fn width(self) -> f64 {
        self.x1 - self.x0
    }

    pub(crate) fn depth(self) -> f64 {
        self.y1 - self.y0
    }

    /// What is left of it without `cut`.
    pub(crate) fn without(self, cut: Self) -> Vec<Self> {
        if !self.overlaps(cut) {
            return vec![self];
        }
        let (y0, y1) = (self.y0.max(cut.y0), self.y1.min(cut.y1));
        [
            Self { y1: y0, ..self },
            Self { y0: y1, ..self },
            Self {
                y0,
                y1,
                x1: cut.x0,
                ..self
            },
            Self {
                y0,
                y1,
                x0: cut.x1,
                ..self
            },
        ]
        .into_iter()
        .filter(|r| r.width() > 1e-6 && r.depth() > 1e-6)
        .collect()
    }

    pub(crate) fn corners(self) -> [[f64; 2]; 4] {
        [
            [self.x0, self.y0],
            [self.x1, self.y0],
            [self.x1, self.y1],
            [self.x0, self.y1],
        ]
    }
}

/// A closed outline and the holes in it.
pub(crate) type Outline = (Vec<[f64; 2]>, Vec<Vec<[f64; 2]>>);

/// Coordinates in order, each once.
fn lines(all: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut all: Vec<f64> = all.collect();
    all.sort_by(f64::total_cmp);
    all.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    all
}

/// The outlines of what `rects` cover together: one per connected part.
pub(crate) fn united(rects: &[Rect]) -> Vec<Outline> {
    let xs = lines(rects.iter().flat_map(|r| [r.x0, r.x1]));
    let ys = lines(rects.iter().flat_map(|r| [r.y0, r.y1]));
    let covered = |i: usize, j: usize| {
        i + 1 < xs.len() && j + 1 < ys.len() && {
            let p = [
                f64::midpoint(xs[i], xs[i + 1]),
                f64::midpoint(ys[j], ys[j + 1]),
            ];
            rects.iter().any(|r| r.contains(p))
        }
    };
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for start in (0..xs.len()).flat_map(|i| (0..ys.len()).map(move |j| (i, j))) {
        if !covered(start.0, start.1) || !seen.insert(start) {
            continue;
        }
        // The edges of the part with its cells on their left, by where they start.
        let mut edges: BTreeMap<[usize; 2], Vec<[usize; 2]>> = BTreeMap::new();
        let mut open = vec![start];
        while let Some((i, j)) = open.pop() {
            for (cell, a, b) in [
                (j.checked_sub(1).map(|j| (i, j)), [i, j], [i + 1, j]),
                (Some((i + 1, j)), [i + 1, j], [i + 1, j + 1]),
                (Some((i, j + 1)), [i + 1, j + 1], [i, j + 1]),
                (i.checked_sub(1).map(|i| (i, j)), [i, j + 1], [i, j]),
            ] {
                match cell.filter(|c| covered(c.0, c.1)) {
                    Some(c) if seen.insert(c) => open.push(c),
                    Some(_) => {}
                    None => edges.entry(a).or_default().push(b),
                }
            }
        }
        let turn = |a: [usize; 2], b: [usize; 2], c: [usize; 2]| {
            let d = |p: [usize; 2], q: [usize; 2]| [xs[q[0]] - xs[p[0]], ys[q[1]] - ys[p[1]]];
            let (u, v) = (d(a, b), d(b, c));
            u[0] * v[1] - u[1] * v[0]
        };
        let mut part: Outline = (Vec::new(), Vec::new());
        while let Some((&first, _)) = edges.iter().find(|e| !e.1.is_empty()) {
            let mut ring = vec![first];
            let mut at = first;
            while let Some(ends) = edges.get_mut(&at).filter(|e| !e.is_empty()) {
                // Where two corners touch, the way that stays at the same cell.
                let k = ring.len().checked_sub(2).map_or(0, |n| {
                    let left = ends.iter().position(|e| turn(ring[n], at, *e) > 0.0);
                    left.unwrap_or(0)
                });
                at = ends.swap_remove(k);
                if at == first {
                    break;
                }
                ring.push(at);
            }
            let n = ring.len();
            let corners: Vec<[f64; 2]> = (0..n)
                .filter(|&k| turn(ring[(k + n - 1) % n], ring[k], ring[(k + 1) % n]).abs() > 1e-9)
                .map(|k| [xs[ring[k][0]], ys[ring[k][1]]])
                .collect();
            let area: f64 = (0..corners.len())
                .map(|k| {
                    let (p, q) = (corners[k], corners[(k + 1) % corners.len()]);
                    p[0] * q[1] - p[1] * q[0]
                })
                .sum();
            if area > 0.0 {
                part.0 = corners;
            } else {
                part.1.push(corners);
            }
        }
        out.push(part);
    }
    out
}

/// Rectangles that cover what the loops enclose, the holes left out.
pub(crate) fn pieces(loops: &[Vec<[f64; 2]>]) -> Vec<Rect> {
    let xs = lines(loops.iter().flatten().map(|p| p[0]));
    let ys = lines(loops.iter().flatten().map(|p| p[1]));
    let inside = |[x, y]: [f64; 2]| {
        let crossed = loops.iter().flat_map(|l| {
            let next = l.iter().cycle().skip(1);
            l.iter().zip(next).filter(move |(a, b)| {
                (a[1] > y) != (b[1] > y) && x < a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
            })
        });
        crossed.count() % 2 == 1
    };
    let mut out: Vec<Rect> = Vec::new();
    for v in ys.windows(2) {
        for u in xs.windows(2) {
            if !inside([f64::midpoint(u[0], u[1]), f64::midpoint(v[0], v[1])]) {
                continue;
            }
            match out.last_mut() {
                Some(r) if (r.x1 - u[0]).abs() < 1e-9 && (r.y0 - v[0]).abs() < 1e-9 => r.x1 = u[1],
                _ => out.push(Rect {
                    x0: u[0],
                    y0: v[0],
                    x1: u[1],
                    y1: v[1],
                }),
            }
        }
    }
    out
}

pub(crate) fn bay_width(accessible: bool) -> f64 {
    if accessible { BAY_ACCESSIBLE } else { BAY }
}

/// The turn between the world and the layout: quarter turns counterclockwise from the layout.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Frame(u8);

impl Frame {
    /// The frame whose street lies toward `out`, a direction of the world.
    fn facing(out: [f64; 2]) -> Self {
        if out[0].abs() > out[1].abs() {
            Self(if out[0] > 0.0 { 1 } else { 3 })
        } else {
            Self(if out[1] > 0.0 { 2 } else { 0 })
        }
    }

    pub(super) fn world(self, [u, v]: [f64; 2]) -> [f64; 2] {
        match self.0 {
            1 => [-v, u],
            2 => [-u, -v],
            3 => [v, -u],
            _ => [u, v],
        }
    }

    fn local(self, p: [f64; 2]) -> [f64; 2] {
        Self((4 - self.0) % 4).world(p)
    }

    fn turned(r: Rect, turn: impl Fn([f64; 2]) -> [f64; 2]) -> Rect {
        let (a, b) = (turn([r.x0, r.y0]), turn([r.x1, r.y1]));
        Rect {
            x0: a[0].min(b[0]),
            y0: a[1].min(b[1]),
            x1: a[0].max(b[0]),
            y1: a[1].max(b[1]),
        }
    }

    fn world_rect(self, r: Rect) -> Rect {
        Self::turned(r, |p| self.world(p))
    }

    fn local_rect(self, r: Rect) -> Rect {
        Self::turned(r, |p| self.local(p))
    }
}

/// The walls of the buildings on a storey, without garages and garden walls beside them.
pub(crate) fn walls_of(snapshot: &Snapshot, storey: ObjectId) -> Vec<(ObjectId, Wall)> {
    let beside = outside::parts(snapshot);
    let mut walls: Vec<_> = spatial::walls(snapshot, storey)
        .iter()
        .filter(|o| !beside.contains(&o.id))
        .filter_map(|o| Some((o.id, Wall::of(snapshot, o)?)))
        .collect();
    read::by_place(&mut walls, |(_, w)| read::ends(w));
    walls
}

/// The box around walls.
pub(crate) fn around(walls: &[(ObjectId, Wall)]) -> Option<Rect> {
    walls
        .iter()
        .filter_map(|(_, w)| Rect::of(w.plain_footprint()))
        .reduce(Rect::union)
}

/// The box around the walls of a building.
pub(crate) fn footprint(snapshot: &Snapshot, building: ObjectId) -> Option<Rect> {
    spatial::storeys(snapshot, building)
        .iter()
        .filter_map(|s| around(&walls_of(snapshot, s.storey.id)))
        .reduce(Rect::union)
}

/// The direction away from the building when `wall` is an outer wall of the storey: a ray from
/// its middle to that side meets no other wall.
pub(crate) fn outward(walls: &[(ObjectId, Wall)], id: ObjectId, wall: &Wall) -> Option<[f64; 2]> {
    let d = [wall.end[0] - wall.start[0], wall.end[1] - wall.start[1]];
    let length = d[0].hypot(d[1]);
    if length < 1e-6 {
        return None;
    }
    let m = [
        f64::midpoint(wall.start[0], wall.end[0]),
        f64::midpoint(wall.start[1], wall.end[1]),
    ];
    let n = [d[1] / length, -d[0] / length];
    [n, [-n[0], -n[1]]].into_iter().find(|r| {
        !walls.iter().any(|(other, o)| {
            let e = [o.end[0] - o.start[0], o.end[1] - o.start[1]];
            let cross = r[0] * e[1] - r[1] * e[0];
            if *other == id || cross.abs() < 1e-9 {
                return false;
            }
            let a = [o.start[0] - m[0], o.start[1] - m[1]];
            let along = (a[0] * e[1] - a[1] * e[0]) / cross;
            let on = (a[0] * r[1] - a[1] * r[0]) / cross;
            along > 1e-3 && (-1e-3..=1.0 + 1e-3).contains(&on)
        })
    })
}

/// A door in an outer wall of the lowest storey: its middle on the outer face and the way out.
pub(crate) struct Entrance {
    pub at: [f64; 2],
    pub out: [f64; 2],
    /// Whether it leads into a shop, which looks to the street.
    pub shop: bool,
    /// Whether it leads into a hall or a lobby, not only to a corridor or a stair.
    pub main: bool,
}

/// The names of rooms an entrance opens into.
const LOBBIES: [&str; 8] = [
    "hall", "lobby", "entrance", "hol", "giriş", "lobi", "corridor", "koridor",
];

pub(crate) fn entrances(snapshot: &Snapshot, building: ObjectId) -> Vec<Entrance> {
    let storeys = spatial::storeys(snapshot, building);
    let Some(ground) = storeys.first() else {
        return Vec::new();
    };
    let walls = walls_of(snapshot, ground.storey.id);
    let rooms = room::of_storey(snapshot, ground.storey.id);
    let mut all = Vec::new();
    for (id, wall) in &walls {
        let Some(out) = outward(&walls, *id, wall) else {
            continue;
        };
        for door in spatial::children(snapshot, types::DOOR, *id) {
            let Some(insert) = Insert::of(snapshot, &door) else {
                continue;
            };
            let c = wall.point_at(insert.distance);
            // To the outer face, wherever the location line of the wall is.
            let over = |p: [f64; 2]| (p[0] - c[0]) * out[0] + (p[1] - c[1]) * out[1];
            let faces = wall.plain_footprint().map(over);
            let half = faces.into_iter().fold(0.0, f64::max);
            let at = [c[0] + out[0] * half, c[1] + out[1] * half];
            let inside = [c[0] - out[0] * 0.6, c[1] - out[1] * 0.6];
            let behind = |r: &&room::Entry| {
                Rect::of(r.footprint.polygon.iter().copied()).is_some_and(|b| b.contains(inside))
            };
            let shop = rooms
                .iter()
                .filter(behind)
                .any(|r| read::use_of(&r.room.name) == Use::Shop);
            let named = |names: &[&str]| {
                rooms.iter().filter(behind).any(|r| {
                    let name = r.room.name.to_lowercase();
                    names.iter().any(|l| name.contains(l))
                })
            };
            let lobby = shop || named(&LOBBIES);
            let main = named(&LOBBIES[..LOBBIES.len() - 2]);
            all.push((
                lobby,
                Entrance {
                    at,
                    out,
                    shop,
                    main,
                },
            ));
        }
    }
    read::by_place(&mut all, |e| e.1.at);
    // Balcony and garden doors are not entrances when the building has a hall door.
    let lobby = all.iter().any(|e| e.0);
    all.into_iter()
        .filter(|e| e.0 || !lobby)
        .map(|e| e.1)
        .collect()
}

/// The entrances of the buildings.
fn doors_of(snapshot: &Snapshot, buildings: &[ObjectId]) -> Vec<(ObjectId, Entrance)> {
    buildings
        .iter()
        .flat_map(|&b| entrances(snapshot, b).into_iter().map(move |e| (b, e)))
        .collect()
}

/// The direction of the street from the buildings of the document, along an axis.
pub(crate) fn toward_street(snapshot: &Snapshot, rules: &Rules) -> [f64; 2] {
    let all: Vec<ObjectId> = spatial::buildings(snapshot).iter().map(|b| b.id).collect();
    let built = all.iter().filter_map(|&b| footprint(snapshot, b));
    let frame = street(&doors_of(snapshot, &all));
    let frame = match (drawn_plot(snapshot), built.reduce(Rect::union)) {
        (Some(plot), Some(built)) => {
            paved_to(snapshot, plot).unwrap_or_else(|| away_from_near(plot, built, frame, rules))
        }
        _ => frame,
    };
    frame.world([0.0, -1.0])
}

/// The side of the plot that the most paving reaches: its ways lead to the street.
fn paved_to(snapshot: &Snapshot, plot: Rect) -> Option<Frame> {
    let mut reach = [0.0; 4];
    // The drive of a garage at the edge of the plot runs along it.
    let beside = outside::parts(snapshot);
    let floors = spatial::objects(snapshot, types::FLOOR);
    for floor in floors.iter().filter(|f| !beside.contains(&f.id)) {
        let paving = is_paving(snapshot, floor).then(|| Floor::from_values(&floor.values));
        let outline = paving.flatten().and_then(|f| f.boundary_in(snapshot));
        let outline = outline.and_then(|b| b.loops.into_iter().next());
        let Some(r) = outline.and_then(Rect::of) else {
            continue;
        };
        for (sum, (gap, long)) in reach.iter_mut().zip([
            (r.y0 - plot.y0, r.width()),
            (plot.x1 - r.x1, r.depth()),
            (plot.y1 - r.y1, r.width()),
            (r.x0 - plot.x0, r.depth()),
        ]) {
            if gap < 0.05 {
                *sum += long;
            }
        }
    }
    let (at, most) = (0..).zip(reach).max_by(|a, b| a.1.total_cmp(&b.1))?;
    (most > 0.5).then_some(Frame(at))
}

/// The plot that is drawn already.
fn drawn_plot(snapshot: &Snapshot) -> Option<Rect> {
    spatial::objects(snapshot, types::PROPERTY_LINE)
        .iter()
        .filter_map(|o| topo::line_points(&o.values))
        .filter_map(Rect::of)
        .reduce(Rect::union)
}

fn count(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

/// The number of parking spaces the rules ask of the buildings: by dwelling where there are
/// bedrooms, with the area of the shops below them, else by gross area.
fn parking_needed(scene: &Scene<'_>, buildings: &[ObjectId]) -> usize {
    let snapshot = scene.snapshot;
    let mut units = 0.0;
    let mut area = 0.0;
    for &b in buildings {
        let mut homes = BTreeSet::new();
        let mut shops = BTreeSet::new();
        let mut residential = false;
        let mut gross = 0.0;
        for s in spatial::storeys(snapshot, b) {
            let Some(r) = around(&walls_of(snapshot, s.storey.id)) else {
                continue;
            };
            gross += r.width() * r.depth();
            for entry in room::of_storey(snapshot, s.storey.id) {
                let name = entry.room.name.to_lowercase();
                residential |= name.contains("bedroom") || name.contains("yatak");
                if read::use_of(&entry.room.name) == Use::Shop {
                    area += entry.area().unwrap_or(0.0);
                    shops.extend(entry.room.department.clone());
                }
                homes.extend(entry.room.department);
            }
        }
        if residential {
            units += count(homes.difference(&shops).count().max(1));
        } else {
            area += gross;
        }
    }
    let needed = units * scene.rules.num("parking.residential.per_unit")
        + area / scene.rules.num("parking.office.per_area").max(1.0);
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped first"
    )]
    let whole = (needed - 1e-9).ceil().clamp(0.0, 2000.0) as usize;
    whole
}

/// The side of the street: where the shops look, else the main doors, else most doors; a
/// balanced count takes the first door's side.
pub(super) fn street(doors: &[(ObjectId, Entrance)]) -> Frame {
    let shops = doors.iter().any(|d| d.1.shop);
    let main = doors.iter().any(|d| d.1.main);
    let doors = || {
        let fit = move |d: &&(ObjectId, Entrance)| if shops { d.1.shop } else { d.1.main || !main };
        doors.iter().filter(fit)
    };
    let sum = doors().fold([0.0, 0.0], |s, (_, e)| [s[0] + e.out[0], s[1] + e.out[1]]);
    let first = doors().next().map_or([0.0, -1.0], |d| d.1.out);
    Frame::facing(if sum[0].hypot(sum[1]) > 0.5 {
        sum
    } else {
        first
    })
}

/// The family key of a component of the starter library.
pub(crate) fn family_key(snapshot: &Snapshot, component: &Component) -> Option<&'static str> {
    let family = loaded::family_types(snapshot)
        .into_iter()
        .find(|t| t.id == component.family_type)?
        .family;
    let id = loaded::families(snapshot)
        .into_iter()
        .find(|f| f.record == family)?
        .family;
    library::FAMILIES
        .iter()
        .find(|f| library::family_id(f.0) == id)
        .map(|f| f.0)
}

/// The name of the paving's floor type.
pub(crate) fn paving_name(turkish: bool) -> &'static str {
    if turkish { "Kaplama" } else { "Paving" }
}

/// What of a ground storey belongs to the site rather than the house: paving, and what stands
/// outside the walls, such as trees and cars.
pub(crate) fn yard(snapshot: &Snapshot, storey: ObjectId) -> BTreeSet<ObjectId> {
    let Some(print) = around(&walls_of(snapshot, storey)) else {
        return BTreeSet::new();
    };
    let paving = spatial::children(snapshot, types::FLOOR, storey)
        .iter()
        .filter(|f| is_paving(snapshot, f))
        .map(|f| f.id)
        .collect::<Vec<_>>();
    spatial::children(snapshot, types::COMPONENT, storey)
        .iter()
        .filter_map(|o| Component::of(o))
        .filter(|c| !print.contains(c.origin))
        .map(|c| c.id)
        .chain(paving)
        .collect()
}

/// Whether `floor` is of a paving type.
pub(crate) fn is_paving(snapshot: &Snapshot, floor: &arc_doc::Object) -> bool {
    let kind = match floor.values.get(types::floor::FLOOR_TYPE) {
        Some(Some(arc_doc::Value::Reference(id))) => spatial::get(snapshot, *id),
        _ => None,
    };
    kind.and_then(|t| types::text(&t.values, 0).map(str::to_owned))
        .is_some_and(|n| n == paving_name(true) || n == paving_name(false))
}

/// A parking bay of the layout.
#[derive(Debug, Clone, Copy)]
struct Bay {
    rect: Rect,
    accessible: bool,
    /// Its aisle is at the higher `v`.
    up: bool,
}

/// What is laid out in the layout frame.
struct Layout {
    plot: Rect,
    /// The buildings.
    houses: Vec<Rect>,
    /// What no bay may stand on: buildings, paths, bays and paving that are there.
    taken: Vec<Rect>,
    bays: Vec<Bay>,
}

impl Layout {
    fn clear(&self, r: Rect, of: &[Rect]) -> bool {
        self.plot.holds(r) && !of.iter().any(|o| o.overlaps(r))
    }

    /// The path from a door to the street: straight down, else along the building and down
    /// beside it or another one.
    fn path(&self, door: [f64; 2], out: [f64; 2]) -> Option<Vec<Rect>> {
        let half = PATH / 2.0;
        let step = [door[0] + out[0] * 1.2, door[1] + out[1] * 1.2];
        let mut ways: Vec<f64> = vec![step[0]];
        ways.extend(
            self.houses
                .iter()
                .flat_map(|h| [h.x0 - half - 0.2, h.x1 + half + 0.2]),
        );
        ways.sort_by(|a, b| (a - step[0]).abs().total_cmp(&(b - step[0]).abs()));
        let bar = |a: [f64; 2], b: [f64; 2]| Rect::of([a, b]).map(|r| r.grown(half));
        let inner: Vec<Rect> = self.houses.iter().map(|h| h.grown(-0.05)).collect();
        ways.into_iter().find_map(|u| {
            let straight = (u - step[0]).abs() <= 1e-6;
            let mut legs = Vec::new();
            if !(straight && out[1] < -0.5) {
                // Out of the door, no wider than the path.
                let mut lead = Rect::of([door, step])?;
                if out[0].abs() > out[1].abs() {
                    (lead.y0, lead.y1) = (lead.y0 - half, lead.y1 + half);
                } else {
                    (lead.x0, lead.x1) = (lead.x0 - half, lead.x1 + half);
                }
                legs.push(lead);
            }
            if !straight {
                legs.push(bar(step, [u, step[1]])?);
            }
            let from = if straight && out[1] < -0.5 {
                door
            } else {
                [u, step[1]]
            };
            let down = Rect {
                x0: u - half,
                y0: self.plot.y0,
                x1: u + half,
                y1: from[1],
            };
            legs.push(down);
            legs.iter().all(|l| self.clear(*l, &inner)).then_some(legs)
        })
    }

    /// The way out of a building that stands at an angle: square to its wall until it is clear of
    /// the box around the building, and from there as [`Layout::path`]. The first part is no
    /// rectangle of the layout.
    fn slanting(
        &self,
        door: [f64; 2],
        out: [f64; 2],
        house: Rect,
    ) -> Option<([[f64; 2]; 4], Vec<Rect>)> {
        let half = PATH / 2.0;
        let clear = house.grown(half + 0.1);
        let far = (0..2)
            .filter(|k| out[*k].abs() > 1.0e-3)
            .map(|k| {
                let edge = if out[k] > 0.0 {
                    [clear.x1, clear.y1][k]
                } else {
                    [clear.x0, clear.y0][k]
                };
                (edge - door[k]) / out[k]
            })
            .fold(f64::INFINITY, f64::min);
        if !far.is_finite() || far <= 0.0 {
            return None;
        }
        let end = [door[0] + out[0] * far, door[1] + out[1] * far];
        // Straight on from there along the nearer axis.
        let on = if out[1] < -0.5 {
            [0.0, -1.0]
        } else if out[0].abs() > out[1].abs() {
            [out[0].signum(), 0.0]
        } else {
            [0.0, out[1].signum()]
        };
        let legs = self.path(end, on)?;
        let side = [-out[1] * half, out[0] * half];
        let corner = |p: [f64; 2], s: f64| [p[0] + side[0] * s, p[1] + side[1] * s];
        let lead = [
            corner(door, 1.0),
            corner(door, -1.0),
            corner(end, -1.0),
            corner(end, 1.0),
        ];
        Some((lead, legs))
    }

    /// Lays bays in rows on both sides of aisles that the driveway reaches, the accessible ones
    /// nearest to `near`. Returns the paving of the driveway and the aisles.
    #[allow(clippy::too_many_lines, reason = "one pass over the rows")]
    fn parking(&mut self, wanted: usize, accessible: usize, near: [f64; 2]) -> Vec<Rect> {
        if wanted == 0 {
            return Vec::new();
        }
        let p = self.plot;
        let left = Rect {
            x0: p.x0 + 0.5,
            y0: p.y0,
            x1: p.x0 + 0.5 + DRIVE,
            y1: p.y0,
        };
        let right = Rect {
            x0: p.x1 - 0.5 - DRIVE,
            x1: p.x1 - 0.5,
            ..left
        };
        let houses: Vec<Rect> = self.houses.iter().map(|h| h.grown(0.5)).collect();
        let mut best: (Vec<Bay>, Vec<Rect>) = (Vec::new(), Vec::new());
        for (side, from_left) in [(left, true), (right, false)] {
            let (lo, hi) = if from_left {
                (side.x1, p.x1 - 0.5)
            } else {
                (p.x0 + 0.5, side.x0)
            };
            // The rows the driveway reaches: where its bays stand, its aisle, and which side.
            let mut rows: Vec<(f64, f64, bool)> = Vec::new();
            let mut v = p.y0 + 1.0;
            while v + BAY_DEPTH + AISLE <= p.y1 {
                let aisle = v + BAY_DEPTH;
                let way = Rect {
                    y1: aisle + AISLE,
                    ..side
                };
                if !self.clear(way, &houses) {
                    break;
                }
                rows.push((v, aisle, true));
                rows.push((aisle + AISLE, aisle, false));
                v += MODULE;
            }
            rows.sort_by(|a, b| (a.0 - near[1]).abs().total_cmp(&(b.0 - near[1]).abs()));
            let mut bays: Vec<Bay> = Vec::new();
            // The aisles that are used and how far along each.
            let mut aisles: Vec<(f64, f64)> = Vec::new();
            for n in 0..wanted {
                let special = n < accessible;
                let width = bay_width(special);
                let spot = rows.iter().find_map(|&(v, aisle, up)| {
                    // From the driveway outward.
                    let mut off = 0.0;
                    while off + width <= hi - lo + 1e-6 {
                        let x0 = if from_left {
                            lo + off
                        } else {
                            hi - off - width
                        };
                        let rect = Rect {
                            x0,
                            y0: v,
                            x1: x0 + width,
                            y1: v + BAY_DEPTH,
                        };
                        let way = Rect {
                            x0: if from_left { lo } else { rect.x0 },
                            y0: aisle,
                            x1: if from_left { rect.x1 } else { hi },
                            y1: aisle + AISLE,
                        };
                        if self.clear(rect, &self.taken)
                            && self.clear(way, &houses)
                            && !bays.iter().any(|b| b.rect.overlaps(rect))
                        {
                            return Some((rect, aisle, up));
                        }
                        off += 0.1;
                    }
                    None
                });
                let Some((rect, aisle, up)) = spot else {
                    break;
                };
                bays.push(Bay {
                    rect,
                    accessible: special,
                    up,
                });
                let reach = if from_left { rect.x1 } else { rect.x0 };
                match aisles.iter_mut().find(|a| (a.0 - aisle).abs() < 1e-6) {
                    Some(a) if from_left => a.1 = a.1.max(reach),
                    Some(a) => a.1 = a.1.min(reach),
                    None => aisles.push((aisle, reach)),
                }
            }
            if bays.len() > best.0.len() {
                let top = aisles.iter().map(|a| a.0 + AISLE).fold(p.y0, f64::max);
                let mut paved = vec![Rect { y1: top, ..side }];
                paved.extend(aisles.iter().map(|&(aisle, reach)| Rect {
                    x0: if from_left { side.x1 } else { reach },
                    y0: aisle,
                    x1: if from_left { reach } else { side.x0 },
                    y1: aisle + AISLE,
                }));
                best = (bays, paved);
            }
            if best.0.len() == wanted {
                break;
            }
        }
        self.bays = best.0;
        best.1
    }
}

/// The depth of ground in front of the buildings that the rows of bays take on a plot `width` wide.
fn front_depth(wanted: usize, width: f64) -> f64 {
    let in_row = ((width - DRIVE - 1.0) / (BAY + 0.1)).floor().max(1.0);
    let rows = (count(wanted) / in_row).ceil();
    let full = (rows / 2.0).floor();
    let rest = if rows % 2.0 > 0.5 {
        BAY_DEPTH + AISLE
    } else {
        0.0
    };
    3.0 + full * MODULE + rest
}

/// The side of the street on a plot that is drawn: where the doors look, unless a building
/// stands nearer to that border than the street allows and another side has the distance.
fn away_from_near(plot: Rect, built: Rect, frame: Frame, rules: &Rules) -> Frame {
    let sides = [
        ([0.0, -1.0], built.y0 - plot.y0),
        ([0.0, 1.0], plot.y1 - built.y1),
        ([-1.0, 0.0], built.x0 - plot.x0),
        ([1.0, 0.0], plot.x1 - built.x1),
    ]
    .map(|(out, yard)| (Frame::facing(out), yard));
    let front = rules.num("setback.front") - 1e-6;
    if !sides.iter().any(|(f, yard)| *f == frame && *yard < front) {
        return frame;
    }
    let other = sides.iter().find(|(_, yard)| *yard >= front);
    other.map_or(frame, |(f, _)| *f)
}

/// The plot alone, when none is drawn, without anything on it.
///
/// # Errors
/// The errors of reading the document.
pub fn plot_line(scene: &Scene<'_>) -> Result<Vec<Step>> {
    let mut steps = complete(scene)?.steps;
    steps.retain(|s| s.command == "archbuilder.property_line.create");
    Ok(steps)
}

/// The commands of this part.
///
/// # Errors
/// The errors of reading the document.
#[allow(clippy::unnecessary_wraps, reason = "every part has the same form")]
#[allow(clippy::too_many_lines, reason = "one stretch per thing of the site")]
#[allow(
    clippy::cognitive_complexity,
    reason = "one block per part of the site, in order"
)]
pub fn complete(scene: &Scene<'_>) -> Result<Completion> {
    let snapshot = scene.snapshot;
    // Every building is in the way, not only those that are completed.
    let all: Vec<ObjectId> = read::buildings(snapshot).iter().map(|b| b.id).collect();
    let prints: Vec<(ObjectId, Rect)> = all
        .iter()
        .filter_map(|&b| Some((b, footprint(snapshot, b)?)))
        .collect();
    let Some(union) = prints.iter().map(|p| p.1).reduce(Rect::union) else {
        return Ok(Completion::default());
    };
    let Some(ground) = prints
        .first()
        .and_then(|p| spatial::storeys(snapshot, p.0).into_iter().next())
    else {
        return Ok(Completion::default());
    };
    let level = ground.elevation();
    let doors = doors_of(snapshot, &all);
    let property = spatial::objects(snapshot, types::PROPERTY_LINE);
    let drawn = drawn_plot(snapshot);
    let frame = if let Some(side) = scene.street {
        let [x, y] = side.unit();
        Frame::facing([meters(x * 1000), meters(y * 1000)])
    } else {
        let frame = street(&doors);
        drawn.map_or(frame, |plot| {
            away_from_near(plot, union, frame, scene.rules)
        })
    };
    let needed = parking_needed(scene, &all);
    let local = frame.local_rect(union);
    let houses: Vec<Rect> = prints.iter().map(|p| frame.local_rect(p.1)).collect();

    // The shops of a building on the street: a pavement along its front.
    let forecourts: BTreeMap<ObjectId, Rect> = prints
        .iter()
        .zip(&houses)
        .filter(|((b, _), h)| {
            doors.iter().any(|(of, d)| {
                let at = frame.local(d.at);
                of == b && d.shop && frame.local(d.out)[1] < -0.5 && at[1] < h.y0 + 1.0
            })
        })
        .map(|((b, _), h)| {
            let strip = Rect {
                y0: h.y0 - FORECOURT,
                y1: h.y0,
                ..*h
            };
            (*b, strip)
        })
        .collect();

    let plot = if let Some(plot) = drawn {
        frame.local_rect(plot)
    } else {
        let beside = scene.rules.num("setback.side").max(3.0);
        let behind = scene.rules.num("setback.rear").max(3.0);
        let least = DRIVE + 2.0 + (BAY + 0.1) * count(needed.min(8));
        let size = scene.site.map(|[w, d]| {
            if frame.0.is_multiple_of(2) {
                [w, d]
            } else {
                [d, w]
            }
        });
        // Each more way in from the street cuts into two bays of every row; shops share one.
        let ways = doors
            .iter()
            .filter(|d| !d.1.shop && frame.local(d.1.out)[1] < -0.5);
        let ways = 2 * (ways.count() + forecourts.len()).saturating_sub(all.len());
        let before = if forecourts.is_empty() {
            0.0
        } else {
            FORECOURT - 1.0
        };
        let front_at = |width: f64| {
            let parking = front_depth(needed + ways, width) + before;
            scene.rules.num("setback.front").max(parking)
        };
        let width = size.map_or_else(
            || {
                // Many bays make the plot wider, not only deeper.
                let least = (local.width() + 2.0 * beside).max(least);
                let depth = |w: f64| front_at(w) + local.depth() + behind;
                std::iter::successors(Some(least), |w| Some(w + BAY))
                    .find(|w| depth(*w) <= 1.5 * w || front_at(*w) <= MODULE + 3.0 + before)
                    .unwrap_or(least)
            },
            |s| s[0],
        );
        let front = front_at(width);
        let depth = size.map_or_else(|| front + local.depth() + behind, |s| s[1]);
        // What a given depth leaves goes to the front first, for the bays.
        let spare = depth - local.depth();
        let front = front.min((spare - behind).max(spare / 2.0));
        let x0 = local.middle()[0] - width / 2.0;
        let y0 = local.y0 - front;
        Rect {
            x0,
            y0,
            x1: x0 + width,
            y1: y0 + depth,
        }
    };

    let mut out = Vec::new();
    let mut findings = Vec::new();
    let mut finding = |rule: &str, value: f64, limit: f64| {
        findings.push(Finding {
            rule: rule.to_owned(),
            severity: Severity::Warning,
            value,
            limit,
            building: 0,
            storey: 0,
            cell: None,
            room: None,
            verified: false,
        });
    };
    if !plot.holds(local) {
        finding(
            "site.plot_area",
            plot.width() * plot.depth(),
            local.width() * local.depth(),
        );
    }
    let world = |r: Rect| frame.world_rect(r).corners();
    if property.is_empty() {
        out.push(
            Step::new(
                "archbuilder.property_line.create",
                json!({"points": world(plot)}),
            )
            .optional(),
        );
    }

    // What stands on the ground already.
    let paving: Vec<Rect> = all
        .iter()
        .filter_map(|&b| Some(spatial::storeys(snapshot, b).first()?.storey.id))
        .flat_map(|s| spatial::children(snapshot, types::FLOOR, s))
        .filter(|f| is_paving(snapshot, f))
        .filter_map(|f| Floor::from_values(&f.values)?.boundary_in(snapshot))
        .flat_map(|b| pieces(&b.loops))
        .map(|r| frame.local_rect(r))
        .collect();
    let mut bays_there = Vec::new();
    let mut plants_there = false;
    for object in spatial::objects(snapshot, types::COMPONENT) {
        let Some(c) = Component::of(&object) else {
            continue;
        };
        match family_key(snapshot, &c) {
            Some(key @ ("parking_bay" | "parking_bay_accessible")) => {
                let width = bay_width(key != "parking_bay");
                let (sin, cos) = c.rotation.sin_cos();
                let corner = |x: f64, y: f64| {
                    frame.local([
                        c.origin[0] + x * cos - y * sin,
                        c.origin[1] + x * sin + y * cos,
                    ])
                };
                bays_there.extend(Rect::of([corner(0.0, 0.0), corner(width, BAY_DEPTH)]));
            }
            Some("tree_broadleaf" | "tree_conifer" | "shrub") => plants_there = true,
            _ => {}
        }
    }

    let mut layout = Layout {
        plot,
        houses: houses.clone(),
        taken: houses.iter().map(|h| h.grown(1.0)).collect(),
        bays: Vec::new(),
    };
    layout.taken.extend(bays_there.iter().copied());
    layout.taken.extend(paving.iter().copied());
    let mut paths = Vec::new();
    let mut leads: Vec<[[f64; 2]; 4]> = Vec::new();
    let mut reached: Vec<ObjectId> = Vec::new();
    let mut shut = Vec::new();
    for (i, (building, door)) in doors.iter().enumerate() {
        if !scene.buildings.is_empty() && !scene.buildings.contains(building) {
            continue;
        }
        let (at, turned) = (frame.local(door.at), frame.local(door.out));
        let just_out = [at[0] + turned[0] * 0.4, at[1] + turned[1] * 0.4];
        if paving.iter().chain(&paths).any(|p| p.contains(just_out)) {
            continue;
        }
        // One way leads from the street to the pavement of all shops.
        let (at, turned) = match forecourts.get(building) {
            Some(strip) if door.shop && strip.contains(just_out) => {
                paths.push(Rect {
                    y0: strip.y0.max(plot.y0),
                    ..*strip
                });
                ([strip.middle()[0], strip.y0], turned)
            }
            _ => (at, turned),
        };
        let house = prints.iter().zip(&houses).find(|(p, _)| p.0 == *building);
        let found = match house {
            Some((_, house)) if turned[0].abs().min(turned[1].abs()) > 0.01 => {
                layout.slanting(at, turned, *house).map(|(lead, legs)| {
                    layout.taken.extend(Rect::of(lead));
                    leads.push(lead);
                    legs
                })
            }
            _ => layout.path(at, turned),
        };
        match found {
            Some(legs) => {
                paths.extend(legs);
                reached.push(*building);
            }
            None => shut.push((i, *building)),
        }
    }
    for (i, building) in shut {
        // Built up to both borders, the yard behind is reached through the house.
        let through = local.x0 - plot.x0 < 1.0 && plot.x1 - local.x1 < 1.0;
        if !(through && reached.contains(&building)) {
            finding("site.entrance_path", count(i), 0.0);
        }
    }
    layout.taken.extend(paths.iter().copied());
    let there = bays_there.len() + outside::car_places(snapshot);
    let lacking = needed.saturating_sub(there);
    let accessible = if bays_there.is_empty() && lacking >= 5 {
        1 + (lacking - 1) / 25
    } else {
        0
    };
    let near = doors
        .iter()
        .map(|d| frame.local(d.1.at))
        .min_by(|a, b| a[1].total_cmp(&b[1]))
        .unwrap_or_else(|| [local.middle()[0], local.y0]);
    let mut paved = layout.parking(lacking, accessible, near);
    paved.extend(layout.bays.iter().map(|b| b.rect));
    if layout.bays.len() < lacking {
        finding(
            "site.parking_spaces",
            count(there + layout.bays.len()),
            count(needed),
        );
    }
    paved.extend(paths);

    // The ground: level up to the last paved place, falling behind it.
    if spatial::objects(snapshot, types::TERRAIN).is_empty() {
        let flat = paved
            .iter()
            .chain(&layout.taken)
            .map(|r| r.y1)
            .fold(local.y1, f64::max);
        let flat = (flat + 1.0).min(plot.y1);
        let ground = level - GROUND;
        let at = |u: f64, v: f64, z: f64| {
            let [x, y] = frame.world([u, v]);
            json!([x, y, z])
        };
        let mut points = vec![
            at(plot.x0, plot.y0, ground),
            at(plot.x1, plot.y0, ground),
            at(plot.x0, flat, ground),
            at(plot.x1, flat, ground),
        ];
        if plot.y1 - flat > 0.5 {
            let low = ground - FALL * (plot.y1 - flat);
            points.push(at(plot.x0, plot.y1, low));
            points.push(at(plot.x1, plot.y1, low));
        }
        let grass = if scene.turkish { "Çim" } else { "Grass" };
        out.extend(material(snapshot, grass, "earth", "#b9c9a3"));
        out.push(
            Step::new(
                "archbuilder.terrain.create",
                json!({"points": points, "material": grass, "interval": 0.25}),
            )
            .optional(),
        );
    }
    let pads = spatial::objects(snapshot, types::PAD);
    for (id, print) in &prints {
        let flat = pads.iter().any(|p| {
            Rect::of(topo::plan_points(types::PAD, p)).is_some_and(|r| r.contains(print.middle()))
        });
        let wanted = scene.buildings.is_empty() || scene.buildings.contains(id);
        if wanted && !flat {
            out.push(
                Step::new(
                    "archbuilder.pad.create",
                    json!({"points": print.corners(), "elevation": level - PAD_DEPTH}),
                )
                .optional(),
            );
        }
    }

    let storey = ground.storey.id.to_string();
    if !paved.is_empty() {
        out.extend(paving_type(snapshot, scene.turkish));
        let turned = |l: &[[f64; 2]]| l.iter().map(|p| frame.world(*p)).collect::<Vec<_>>();
        let slanting = leads.iter().map(|l| (l.to_vec(), Vec::new()));
        for (outline, holes) in united(&paved).into_iter().chain(slanting) {
            let holes: Vec<_> = holes.iter().map(|h| turned(h)).collect();
            out.push(
                Step::new(
                    "archbuilder.floor.create",
                    json!({
                        "storey": storey,
                        "points": turned(&outline),
                        "holes": holes,
                        "type": paving_name(scene.turkish),
                        "offset": -GROUND,
                    }),
                )
                .optional(),
            );
        }
    }

    // Trees along the back and the sides, shrubs along the street.
    let mut trees = Vec::new();
    let mut shrubs = Vec::new();
    if !plants_there {
        let mut blocked: Vec<Rect> = layout.taken.iter().chain(&paved).copied().collect();
        blocked.extend(layout.bays.iter().map(|b| b.rect));
        let free = |p: [f64; 2], room: f64| {
            let r = Rect::of([p]).map(|r| r.grown(room));
            r.is_some_and(|r| plot.holds(r) && !blocked.iter().any(|b| b.overlaps(r)))
        };
        let steps = |from: f64, to: f64, every: f64| {
            std::iter::successors(Some(from), move |v| Some(v + every))
                .take_while(move |v| *v <= to)
        };
        for u in steps(plot.x0 + 1.6, plot.x1 - 1.6, 6.0) {
            trees.push([u, plot.y1 - 1.6]);
        }
        for v in steps(plot.y0 + 4.0, plot.y1 - 7.0, 7.0) {
            trees.extend([[plot.x0 + 1.6, v], [plot.x1 - 1.6, v]]);
        }
        trees.retain(|p| free(*p, 1.4));
        // More trees on the lawns that are left.
        for v in steps(plot.y0 + 4.0, plot.y1 - 2.0, 1.0) {
            for u in steps(plot.x0 + 2.0, plot.x1 - 2.0, 1.0) {
                let apart = |t: &[f64; 2]| (t[0] - u).hypot(t[1] - v) >= 6.0;
                if trees.iter().all(apart) && free([u, v], 1.7) {
                    trees.push([u, v]);
                }
            }
        }
        // A hedge along the street and, where the ground is narrow, along the other sides.
        for u in steps(plot.x0 + 0.6, plot.x1 - 0.6, 1.2) {
            shrubs.extend([[u, plot.y0 + 0.6], [u, plot.y1 - 0.6]]);
        }
        for v in steps(plot.y0 + 1.8, plot.y1 - 1.8, 1.2) {
            shrubs.extend([[plot.x0 + 0.6, v], [plot.x1 - 0.6, v]]);
        }
        let near_tree = |p: &[f64; 2]| {
            let close = |t: &[f64; 2]| (t[0] - p[0]).hypot(t[1] - p[1]) < 1.8;
            trees.iter().any(close)
        };
        shrubs.retain(|p| free(*p, 0.5) && !near_tree(p));
        trees.truncate(MAX_PLANTS);
        shrubs.truncate(MAX_PLANTS - trees.len());
    }

    let mut places: Vec<(&str, [f64; 2], f64)> = Vec::new();
    let turn = f64::from(frame.0) * std::f64::consts::FRAC_PI_2;
    for &Bay {
        rect: r,
        accessible,
        up,
    } in &layout.bays
    {
        let key = if accessible {
            "parking_bay_accessible"
        } else {
            "parking_bay"
        };
        // The closed end of a bay is away from the aisle.
        let (corner, angle) = if up {
            ([r.x1, r.y1], turn + std::f64::consts::PI)
        } else {
            ([r.x0, r.y0], turn)
        };
        places.push((key, frame.world(corner), angle));
    }
    for (key, list, size) in [("tree_broadleaf", &trees, 3.0), ("shrub", &shrubs, 0.9)] {
        for &[u, v] in list {
            let p = frame.world([u, v]);
            places.push((key, [p[0] - size / 2.0, p[1] - size / 2.0], 0.0));
        }
    }
    out.extend(components(&storey, &places));

    let size = frame.world_rect(plot);
    Ok(Completion {
        steps: out,
        report: json!({
            "plot_m": [size.width(), size.depth()],
            "parking_needed": needed,
            "parking_added": layout.bays.len(),
            "parking_accessible_added": layout.bays.iter().filter(|b| b.accessible).count(),
            "entrances": doors.len(),
            "trees_added": trees.len(),
            "shrubs_added": shrubs.len(),
        }),
        findings,
    })
}

/// The steps that place the library families `places` names, each at its point and turn.
fn components(storey: &str, places: &[(&str, [f64; 2], f64)]) -> Vec<Step> {
    let families: BTreeSet<&str> = places.iter().map(|p| p.0).collect();
    if families.is_empty() {
        return Vec::new();
    }
    // The result lists the families in the order of the library.
    let load = library::FAMILIES
        .iter()
        .filter(|f| families.contains(f.0))
        .enumerate()
        .fold(
            Step::new(
                "archbuilder.family.load_library",
                json!({ "families": families }),
            )
            .optional(),
            |step, (i, f)| step.bind(format!("site.{}", f.0), &format!("families/{i}/types/0/id")),
        );
    let mut out = vec![load];
    out.extend(places.iter().map(|&(key, point, rotation)| {
        let params: Value = json!({
            "storey": storey,
            "type": reference(format!("site.{key}")),
            "point": point,
            "rotation": rotation,
            "offset": -GROUND,
        });
        Step::new("archbuilder.component.place", params).optional()
    }));
    out
}

/// The step that makes a material the document lacks.
fn material(snapshot: &Snapshot, name: &str, class: &str, color: &str) -> Option<Step> {
    spatial::objects(snapshot, types::MATERIAL)
        .iter()
        .all(|m| types::text(&m.values, 0) != Some(name))
        .then(|| {
            Step::new(
                "archbuilder.material.create",
                json!({"name": name, "class": class, "color": color}),
            )
            .optional()
        })
}

/// The steps that make the floor type of the paving when the document has none.
fn paving_type(snapshot: &Snapshot, turkish: bool) -> Vec<Step> {
    let name = paving_name(turkish);
    let floors = element_type::of_kind(snapshot, TypeKind::Floor);
    if floors
        .iter()
        .any(|t| types::text(&t.values, 0) == Some(name))
    {
        return Vec::new();
    }
    let Some(base) = floors.first() else {
        return Vec::new();
    };
    let material_name = if turkish {
        "Beton parke"
    } else {
        "Concrete paving"
    };
    let mut out: Vec<Step> = material(snapshot, material_name, "concrete", "#a8a69f")
        .into_iter()
        .collect();
    out.push(
        Step::new(
            "archbuilder.type.duplicate",
            json!({"type": base.id.to_string(), "name": name}),
        )
        .bind("site.paving", "type")
        .optional(),
    );
    out.push(
        Step::new(
            "archbuilder.type.set",
            json!({
                "type": reference("site.paving"),
                "layers": [{"function": "finish", "material": material_name, "thickness": 0.1}],
                "core": [0, 1],
            }),
        )
        .optional(),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paving_is_one_surface_with_its_lawns_left_out() {
        let r = |x0: f64, y0: f64, x1: f64, y1: f64| Rect { x0, y0, x1, y1 };
        // A ring of four bars, one that crosses them and one on its own.
        let bars = [
            r(0.0, 0.0, 10.0, 1.0),
            r(0.0, 5.0, 10.0, 6.0),
            r(0.0, 0.0, 1.0, 6.0),
            r(9.0, 0.0, 10.0, 6.0),
            r(4.0, -2.0, 5.0, 6.0),
            r(20.0, 0.0, 22.0, 2.0),
        ];
        let all = united(&bars);
        let shape: Vec<_> = all.iter().map(|(o, h)| (o.len(), h.len())).collect();
        assert_eq!(shape, [(8, 2), (4, 0)]);
        let loops: Vec<_> = all
            .into_iter()
            .flat_map(|(o, h)| [vec![o], h].concat())
            .collect();
        let back = pieces(&loops);
        let area: f64 = back.iter().map(|p| p.width() * p.depth()).sum();
        assert!((area - 38.0).abs() < 1e-9, "{area}");
        assert!(
            !back.iter().any(|p| p.contains([2.0, 3.0])),
            "a lawn is paved"
        );
        assert!(back.iter().any(|p| p.contains([4.5, -1.0])));
    }
}
