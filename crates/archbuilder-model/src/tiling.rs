//! Tiles laid on the floor and the walls of a room, and the panels of ceilings with a grid: where
//! the joints run, how many tiles are whole, how many are cut and how many have to be bought.
//!
//! A room keeps what is laid in it as text; every tile is worked out from the boundary of the room
//! and the openings in its walls and never stored. The tiles of a floor are laid along the longest
//! walls from the middle of the room, with a joint or a tile in the middle, whichever leaves the
//! wider cut at the walls. Those of a wall start with a whole row at the floor.
//!
//! A cut comes out of a tile, or out of what an earlier cut left of one when it fits there without
//! being turned.

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};
use serde::{Deserialize, Serialize};

use crate::insert::{HOSTED, Insert};
use crate::room::{self, Entry, State};
use crate::types::{self, CEILING, ROOM, STOREY};
use crate::wall::Wall;
use crate::{ceiling, finish, floor, spatial};

type P = [f64; 2];
/// A line in plan or on a wall, unrolled.
pub type Segment = [P; 2];

/// The longest text a room keeps for its tiles, in bytes.
pub const MAX_BYTES: u64 = 4096;
/// The range of the sides of a tile, in meters.
pub const SIZE_RANGE: (f64, f64) = (0.01, 5.0);
/// The range of the width of a joint, in meters.
pub const JOINT_RANGE: (f64, f64) = (0.0, 0.05);
/// The most tiles of one surface; a surface that needs more is not laid.
const MAX_TILES: f64 = 40_000.0;
/// A cut smaller than this share of a tile is filled with the joint.
const LEAST: f64 = 0.002;
/// How far from the wall's middle line the face of a room may be, beyond half its thickness.
const NEAR: f64 = 0.05;

/// How the rows lie to each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pattern {
    /// Joint over joint.
    #[default]
    Grid,
    /// Each row half a tile on.
    Half,
    /// Each row a third of a tile on.
    Third,
}

/// How a surface is tiled.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tiling {
    /// The length and the width of a tile, in meters; along a wall and up it.
    pub size: P,
    /// The width of the joints, in meters.
    pub joint: f64,
    /// The turn from the longest walls, or from the horizontal on a wall, in radians.
    pub angle: f64,
    /// How the rows lie to each other.
    pub pattern: Pattern,
    /// How far the tiles are moved along and across from where they would lie, in meters.
    pub shift: P,
    /// How high a wall is tiled, in meters; up to the ceiling without it.
    pub height: Option<f64>,
}

impl Tiling {
    /// Whether the sizes make sense.
    #[must_use]
    pub fn valid(&self) -> bool {
        let within = |v: f64, r: (f64, f64)| (r.0..=r.1).contains(&v);
        self.size.iter().all(|s| within(*s, SIZE_RANGE))
            && within(self.joint, JOINT_RANGE)
            && self.angle.is_finite()
            && self.shift.iter().all(|s| s.abs() <= SIZE_RANGE.1)
            && self.height.is_none_or(|h| within(h, types::HEIGHT_RANGE))
    }
}

/// The tiles of a room.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tiled {
    /// Those of the floor.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub floor: Option<Tiling>,
    /// Those of the walls.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub walls: Option<Tiling>,
}

/// The tiles of the room `object`.
#[must_use]
pub fn of(object: &Object) -> Tiled {
    let kept: Tiled = types::text(&object.values, types::room::TILING)
        .and_then(|t| serde_json::from_str(t).ok())
        .unwrap_or_default();
    Tiled {
        floor: kept.floor.filter(Tiling::valid),
        walls: kept.walls.filter(Tiling::valid),
    }
}

/// A flat surface that is tiled as one: a floor in plan, or a wall unrolled with its lower left
/// corner, seen from the room, at the origin.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    /// The boundary and what is taken out of it.
    pub loops: Vec<Vec<P>>,
    /// The direction the tiles run in.
    pub angle: f64,
    /// Where a corner of four tiles is; the middle decides without it.
    pub origin: Option<P>,
    /// The foot of a wall: its left end seen from the room, the direction to the right, and the
    /// elevation.
    pub foot: Option<(P, P, f64)>,
    /// The wall behind it; the first one of a face that runs over several.
    pub wall: Option<ObjectId>,
}

/// One tile, or what is left of it, and how it is counted.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Piece {
    size: P,
    whole: bool,
}

/// What a sheet takes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Laid {
    /// The tiles that are not cut.
    pub whole: usize,
    /// The tiles that are cut.
    pub cut: usize,
    /// The tiles to buy, without waste for breakage.
    pub needed: usize,
    /// The narrowest cut, in meters; `None` without one.
    pub least: Option<f64>,
    /// The tiled area, in square meters.
    pub area: f64,
    /// The length of the joints, in meters.
    pub joints: f64,
}

/// The place of the tiles on a sheet: a frame along them.
struct Frame {
    turn: (f64, f64),
    loops: Vec<Vec<P>>,
    origin: P,
    pitch: P,
    lo: P,
    hi: P,
    pattern: Pattern,
}

impl Frame {
    fn new(sheet: &Sheet, t: &Tiling) -> Option<Self> {
        let turn = (sheet.angle + t.angle).sin_cos();
        let into = |p: P| [p[0] * turn.1 + p[1] * turn.0, p[1] * turn.1 - p[0] * turn.0];
        let loops: Vec<Vec<P>> = sheet
            .loops
            .iter()
            .map(|l| l.iter().map(|p| into(*p)).collect())
            .collect();
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in loops.first()? {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let pitch = [t.size[0] + t.joint, t.size[1] + t.joint];
        let count = (hi[0] - lo[0]) / pitch[0] * ((hi[1] - lo[1]) / pitch[1]);
        if !count.is_finite() || count > MAX_TILES || pitch.iter().any(|p| *p <= 0.0) {
            return None;
        }
        // A joint in the middle or a tile in the middle: whichever leaves more at the edge.
        let middle = |k: usize| {
            let half = (hi[k] - lo[k]) / 2.0;
            let rest = |from: f64| {
                let r = from.rem_euclid(pitch[k]);
                if r < 1.0e-6 { pitch[k] } else { r }
            };
            let at = f64::midpoint(lo[k], hi[k]);
            if rest(half) >= rest(half - pitch[k] / 2.0) {
                at
            } else {
                at + pitch[k] / 2.0
            }
        };
        let mut origin = match sheet.origin {
            Some(p) => into(p),
            None if sheet.foot.is_some() && t.angle == 0.0 => [middle(0), lo[1] - t.joint / 2.0],
            None => [middle(0), middle(1)],
        };
        origin[0] += t.shift[0];
        origin[1] += t.shift[1];
        Some(Self {
            turn,
            loops,
            origin,
            pitch,
            lo,
            hi,
            pattern: t.pattern,
        })
    }

    fn back(&self, p: P) -> P {
        let (s, c) = self.turn;
        [p[0] * c - p[1] * s, p[0] * s + p[1] * c]
    }

    /// The numbers of the tiles from `lo` to `hi` along the axis `k`, moved by `shift`.
    fn range(&self, k: usize, shift: f64) -> impl Iterator<Item = f64> + use<> {
        let at = self.origin[k] + shift;
        let first = ((self.lo[k] - at) / self.pitch[k] + 1.0e-9).floor();
        let last = ((self.hi[k] - at) / self.pitch[k] - 1.0e-9).floor();
        let pitch = self.pitch[k];
        std::iter::successors(Some(first), move |n| (*n < last).then_some(n + 1.0))
            .map(move |n| at + n * pitch)
    }

    /// How far the tiles of the row at `v` are moved along it.
    fn shift(&self, v: f64) -> f64 {
        let row = ((v - self.origin[1]) / self.pitch[1]).round();
        match self.pattern {
            Pattern::Grid => 0.0,
            Pattern::Half => row.rem_euclid(2.0) / 2.0 * self.pitch[0],
            Pattern::Third => row.rem_euclid(3.0) / 3.0 * self.pitch[0],
        }
    }

    /// The parts of the line from `a` to `b` on the sheet.
    fn clipped(&self, a: P, b: P, out: &mut Vec<Segment>) {
        let d = [b[0] - a[0], b[1] - a[1]];
        let mut at = vec![0.0, 1.0];
        for ring in &self.loops {
            for (p, q) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                let e = [q[0] - p[0], q[1] - p[1]];
                let cross = d[0] * e[1] - d[1] * e[0];
                if cross == 0.0 {
                    continue;
                }
                let w = [p[0] - a[0], p[1] - a[1]];
                let t = (w[0] * e[1] - w[1] * e[0]) / cross;
                let s = (w[0] * d[1] - w[1] * d[0]) / cross;
                if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&s) {
                    at.push(t);
                }
            }
        }
        at.sort_by(f64::total_cmp);
        let point = |t: f64| [a[0] + d[0] * t, a[1] + d[1] * t];
        for w in at.windows(2) {
            if (w[1] - w[0]) * d[0].hypot(d[1]) < 1.0e-4 {
                continue;
            }
            let middle = point(f64::midpoint(w[0], w[1]));
            let mut inside = false;
            for ring in &self.loops {
                inside ^= floor::inside(ring, middle);
            }
            if inside {
                out.push([self.back(point(w[0])), self.back(point(w[1]))]);
            }
        }
    }

    fn joints(&self) -> Vec<Segment> {
        let mut out = Vec::new();
        for v in self.range(1, 0.0) {
            if v > self.lo[1] {
                self.clipped([self.lo[0], v], [self.hi[0], v], &mut out);
            }
        }
        let mut upright = |from: f64, to: f64, shift: f64| {
            for u in self.range(0, shift).filter(|u| *u > self.lo[0]) {
                self.clipped([u, from], [u, to], &mut out);
            }
        };
        if self.pattern == Pattern::Grid {
            upright(self.lo[1], self.hi[1], 0.0);
        } else {
            for v in self.range(1, 0.0) {
                let top = (v + self.pitch[1]).min(self.hi[1]);
                upright(v.max(self.lo[1]), top, self.shift(v));
            }
        }
        out
    }

    fn pieces(&self, t: &Tiling) -> (Vec<Piece>, f64) {
        let mut out = Vec::new();
        let mut area = 0.0;
        let full = t.size[0] * t.size[1];
        let gap = t.joint / 2.0;
        for v in self.range(1, 0.0) {
            for u in self.range(0, self.shift(v)) {
                let lo = [u + gap, v + gap];
                let hi = [lo[0] + t.size[0], lo[1] + t.size[1]];
                let mut covered = 0.0;
                let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
                for (k, ring) in self.loops.iter().enumerate() {
                    let part = in_box(ring, lo, hi);
                    let of = crate::floor::signed_area(&part).abs();
                    if k > 0 {
                        covered -= of;
                        continue;
                    }
                    covered = of;
                    for p in &part {
                        for k in 0..2 {
                            low[k] = low[k].min(p[k]);
                            high[k] = high[k].max(p[k]);
                        }
                    }
                }
                if covered <= full * LEAST {
                    continue;
                }
                area += covered;
                out.push(Piece {
                    size: [high[0] - low[0], high[1] - low[1]],
                    whole: covered >= full * (1.0 - LEAST),
                });
            }
        }
        (out, area)
    }
}

/// The part of `ring` in the box from `lo` to `hi`. A ring that leaves the box and comes back
/// keeps edges along the box, which hold no area.
fn in_box(ring: &[P], lo: P, hi: P) -> Vec<P> {
    let mut out = ring.to_vec();
    for (k, bound, keep_above) in [
        (0, lo[0], true),
        (0, hi[0], false),
        (1, lo[1], true),
        (1, hi[1], false),
    ] {
        let from = std::mem::take(&mut out);
        let inside = |p: P| {
            if keep_above {
                p[k] >= bound
            } else {
                p[k] <= bound
            }
        };
        for (a, b) in from.iter().zip(from.iter().cycle().skip(1)) {
            if inside(*a) {
                out.push(*a);
            }
            if inside(*a) != inside(*b) {
                let t = (bound - a[k]) / (b[k] - a[k]);
                out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            }
        }
    }
    out
}

/// How many tiles of `size` the cuts `pieces` come out of.
fn bought(mut pieces: Vec<P>, size: P) -> usize {
    pieces.sort_by(|a, b| (b[0] * b[1]).total_cmp(&(a[0] * a[1])));
    let fits = |piece: P, rest: P| (0..2).all(|k| piece[k] <= rest[k] + 1.0e-6);
    let mut tiles = 0;
    let mut left: Vec<P> = Vec::new();
    for piece in pieces {
        let from = left.iter().position(|r| fits(piece, *r)).map_or_else(
            || {
                tiles += 1;
                size
            },
            |at| left.swap_remove(at),
        );
        // Two straight cuts: beside the piece over the whole height, and above it.
        for rest in [
            [from[0] - piece[0], from[1]],
            [piece[0], from[1] - piece[1]],
        ] {
            if rest.iter().all(|r| *r > SIZE_RANGE.0) && left.len() < 1000 {
                left.push(rest);
            }
        }
    }
    tiles
}

/// The joints on `sheet`, clipped to it.
#[must_use]
pub fn joints(sheet: &Sheet, t: &Tiling) -> Vec<Segment> {
    Frame::new(sheet, t).map_or_else(Vec::new, |f| f.joints())
}

/// What `sheets` take together; `None` when one has more tiles than are counted.
#[must_use]
pub fn laid(sheets: &[Sheet], t: &Tiling) -> Option<Laid> {
    let mut out = Laid::default();
    let mut cuts = Vec::new();
    for sheet in sheets {
        let frame = Frame::new(sheet, t)?;
        let (pieces, area) = frame.pieces(t);
        out.area += area;
        out.joints += frame
            .joints()
            .iter()
            .map(|[a, b]| (b[0] - a[0]).hypot(b[1] - a[1]))
            .sum::<f64>();
        for piece in pieces {
            if piece.whole {
                out.whole += 1;
            } else {
                out.cut += 1;
                let narrow = piece.size[0].min(piece.size[1]);
                out.least = Some(out.least.map_or(narrow, |l: f64| l.min(narrow)));
                cuts.push(piece.size);
            }
        }
    }
    out.needed = out.whole + bought(cuts, t.size);
    Some(out)
}

/// The floor of `entry` as a sheet; `None` for a room that is not enclosed.
#[must_use]
pub fn floor_sheet(entry: &Entry) -> Option<Sheet> {
    let loops = entry.footprint.loops();
    if entry.state() != State::Enclosed || loops.is_empty() {
        return None;
    }
    let along = finish::direction(&loops);
    Some(Sheet {
        angle: along[1].atan2(along[0]),
        loops,
        origin: None,
        foot: None,
        wall: None,
    })
}

/// `ring` without the corners its edges go straight through.
fn straightened(ring: &[P]) -> Vec<P> {
    let n = ring.len();
    (0..n)
        .filter(|k| {
            let (a, p, b) = (ring[(k + n - 1) % n], ring[*k], ring[(k + 1) % n]);
            let (d, e) = ([p[0] - a[0], p[1] - a[1]], [b[0] - p[0], b[1] - p[1]]);
            let size = d[0].hypot(d[1]) * e[0].hypot(e[1]);
            size > 0.0 && (d[0] * e[1] - d[1] * e[0]).abs() > size * 1.0e-6
        })
        .map(|k| ring[k])
        .collect()
}

/// Whether `wall` stands behind a face through `at` that runs along `u`.
fn behind(wall: &Wall, at: P, u: P) -> bool {
    let length = wall.length();
    let v = [
        (wall.end[0] - wall.start[0]) / length,
        (wall.end[1] - wall.start[1]) / length,
    ];
    let d = [at[0] - wall.start[0], at[1] - wall.start[1]];
    let along = d[0] * v[0] + d[1] * v[1];
    (u[0] * v[1] - u[1] * v[0]).abs() < 1.0e-3
        && (-NEAR..=length + NEAR).contains(&along)
        && (d[1] * v[0] - d[0] * v[1]).abs() <= wall.thickness + NEAR
}

/// The walls of `entry` as sheets up to `height`, with the openings in them taken out.
#[must_use]
pub fn wall_sheets(snapshot: &Snapshot, entry: &Entry, height: Option<f64>) -> Vec<Sheet> {
    if entry.state() != State::Enclosed {
        return Vec::new();
    }
    let mean = entry.top - entry.base;
    let high = height.map_or(mean, |h| h.min(mean));
    let storey = spatial::get(snapshot, entry.id).and_then(|r| r.header.owner);
    let (Some(storey), true) = (storey, high > 0.0) else {
        return Vec::new();
    };
    let level =
        spatial::get(snapshot, storey).map_or(0.0, |s| spatial::storey_elevation(snapshot, &s));
    let mut openings: Vec<(P, f64, f64, f64, f64)> = Vec::new();
    let mut walls: Vec<(ObjectId, Wall)> = Vec::new();
    for host in spatial::walls(snapshot, storey) {
        let Some(wall) = Wall::of(snapshot, &host) else {
            continue;
        };
        for key in HOSTED {
            for object in spatial::children(snapshot, key, host.id) {
                if let Some(item) = Insert::of(snapshot, &object) {
                    let low = level + wall.base_offset + item.sill - entry.base;
                    openings.push((
                        wall.point_at(item.distance),
                        wall.thickness,
                        item.width,
                        low,
                        low + item.height,
                    ));
                }
            }
        }
        walls.push((host.id, wall));
    }
    let mut out = Vec::new();
    for (k, ring) in entry.footprint.loops().iter().enumerate() {
        let mut ring = straightened(ring);
        // From left to right seen from the room: clockwise around it, the other way around a hole.
        if (floor::signed_area(&ring) > 0.0) == (k == 0) {
            ring.reverse();
        }
        for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            let length = (b[0] - a[0]).hypot(b[1] - a[1]);
            if length < SIZE_RANGE.0 {
                continue;
            }
            let u = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
            let mut loops = vec![vec![[0.0, 0.0], [length, 0.0], [length, high], [0.0, high]]];
            for (at, thickness, width, low, top) in &openings {
                let d = [at[0] - a[0], at[1] - a[1]];
                let along = d[0] * u[0] + d[1] * u[1];
                let beside = d[1] * u[0] - d[0] * u[1];
                // The wall is on the left of the line, away from the room.
                if beside < -NEAR || beside > thickness + NEAR {
                    continue;
                }
                let (left, right) = (
                    (along - width / 2.0).max(0.0),
                    (along + width / 2.0).min(length),
                );
                let (low, top) = (low.max(0.0), top.min(high));
                if right > left && top > low {
                    loops.push(vec![[left, low], [right, low], [right, top], [left, top]]);
                }
            }
            out.push(Sheet {
                loops,
                angle: 0.0,
                origin: None,
                foot: Some((*a, u, entry.base)),
                wall: {
                    let at = [a[0] + (b[0] - a[0]) / 2.0, a[1] + (b[1] - a[1]) / 2.0];
                    walls
                        .iter()
                        .find(|(_, w)| behind(w, at, u))
                        .map(|(id, _)| *id)
                },
            });
        }
    }
    out
}

/// What is tiled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Surface {
    /// The floor of a room.
    Floor,
    /// The walls of a room.
    Walls,
    /// A ceiling with a grid.
    Ceiling,
}

/// The tiles of one room or ceiling.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The room or the ceiling.
    pub id: ObjectId,
    /// Its storey.
    pub storey: Option<ObjectId>,
    /// What is tiled.
    pub surface: Surface,
    /// How.
    pub tiling: Tiling,
    /// What it takes; `None` when it has more tiles than are counted or the room is not enclosed.
    pub laid: Option<Laid>,
}

/// The sheet of the grid of a ceiling with its panels.
#[must_use]
pub fn ceiling_sheet(derived: &ceiling::Derived) -> Option<(Sheet, Tiling)> {
    let grid = derived.grid?;
    let sheet = Sheet {
        loops: derived.boundary.flattened(floor::FLAT_CHORD),
        angle: grid.angle,
        origin: Some(derived.ceiling.grid_origin),
        foot: None,
        wall: None,
    };
    let tiling = Tiling {
        size: grid.spacing,
        ..Tiling::default()
    };
    Some((sheet, tiling))
}

/// Everything that is tiled, storey by storey.
#[must_use]
pub fn rows(snapshot: &Snapshot) -> Vec<Row> {
    let mut out = Vec::new();
    for storey in spatial::objects(snapshot, STOREY) {
        let tiled: Vec<(ObjectId, Tiled)> = spatial::children(snapshot, ROOM, storey.id)
            .iter()
            .map(|o| (o.id, of(o)))
            .filter(|(_, t)| *t != Tiled::default())
            .collect();
        let entries = if tiled.is_empty() {
            Vec::new()
        } else {
            room::of_storey(snapshot, storey.id)
        };
        for (id, tiled) in tiled {
            let Some(entry) = entries.iter().find(|e| e.id == id) else {
                continue;
            };
            let mut add = |surface, tiling: Tiling, sheets: Vec<Sheet>| {
                out.push(Row {
                    id,
                    storey: Some(storey.id),
                    surface,
                    laid: laid(&sheets, &tiling).filter(|_| !sheets.is_empty()),
                    tiling,
                });
            };
            if let Some(t) = tiled.floor {
                add(Surface::Floor, t, floor_sheet(entry).into_iter().collect());
            }
            if let Some(t) = tiled.walls {
                let sheets = wall_sheets(snapshot, entry, t.height);
                add(Surface::Walls, t, sheets);
            }
        }
        for object in spatial::children(snapshot, CEILING, storey.id) {
            let sheet = ceiling::derived(snapshot, &object).and_then(|d| ceiling_sheet(&d));
            if let Some((sheet, tiling)) = sheet {
                out.push(Row {
                    id: object.id,
                    storey: Some(storey.id),
                    surface: Surface::Ceiling,
                    laid: laid(&[sheet], &tiling),
                    tiling,
                });
            }
        }
    }
    out
}

/// A joint on a wall: its ends, and the direction out of the wall in plan.
pub(crate) type WallJoint = ([[f64; 3]; 2], P);

/// The joints of the tiles and of the precast panels on every wall of the storeys of `buildings`.
pub(crate) fn wall_joints(
    snapshot: &Snapshot,
    buildings: &[ObjectId],
) -> std::collections::BTreeMap<ObjectId, Vec<WallJoint>> {
    let mut out: std::collections::BTreeMap<ObjectId, Vec<WallJoint>> =
        std::collections::BTreeMap::new();
    let storeys = buildings
        .iter()
        .flat_map(|b| spatial::storeys(snapshot, *b));
    for level in storeys {
        let storey = level.storey.id;
        for (wall, lines) in crate::precast::wall_joints(snapshot, storey) {
            out.entry(wall).or_default().extend(lines);
        }
        let tiled: Vec<(ObjectId, Tiling)> = spatial::children(snapshot, ROOM, storey)
            .iter()
            .filter_map(|o| Some((o.id, of(o).walls?)))
            .collect();
        if tiled.is_empty() {
            continue;
        }
        let entries = room::of_storey(snapshot, storey);
        for (id, t) in tiled {
            let Some(entry) = entries.iter().find(|e| e.id == id) else {
                continue;
            };
            for sheet in wall_sheets(snapshot, entry, t.height) {
                let (Some((a, u, base)), Some(wall)) = (sheet.foot, sheet.wall) else {
                    continue;
                };
                let place = |p: P| [a[0] + u[0] * p[0], a[1] + u[1] * p[0], base + p[1]];
                let lines = joints(&sheet, &t).into_iter();
                out.entry(wall)
                    .or_default()
                    .extend(lines.map(|l| (l.map(place), [u[1], -u[0]])));
            }
        }
    }
    out
}

/// The place of a body under a ceiling grid nearest to `p`: the middle of a panel, or along an
/// axis on which it covers an even number of panels (`even`) the joint between them.
#[must_use]
pub fn panel_middle(derived: &ceiling::Derived, p: P, even: [bool; 2]) -> Option<P> {
    let grid = derived.grid?;
    let (s, c) = grid.angle.sin_cos();
    let o = derived.ceiling.grid_origin;
    let d = [p[0] - o[0], p[1] - o[1]];
    let middle = |v: f64, k: usize| {
        let n = v / grid.spacing[k];
        let n = if even[k] { n.round() } else { n.floor() + 0.5 };
        n * grid.spacing[k]
    };
    let u = middle(d[0] * c + d[1] * s, 0);
    let v = middle(d[1] * c - d[0] * s, 1);
    let at = [o[0] + u * c - v * s, o[1] + u * s + v * c];
    at.iter().all(|x| x.is_finite()).then_some(at)
}

/// Where the grid of a ceiling starts so that its cuts at the walls are even.
#[must_use]
pub fn even_origin(derived: &ceiling::Derived) -> Option<P> {
    let (sheet, tiling) = ceiling_sheet(derived)?;
    let frame = Frame::new(
        &Sheet {
            origin: None,
            ..sheet
        },
        &tiling,
    )?;
    Some(frame.back(frame.origin))
}

/// The name of `surface` in the language of the project.
#[must_use]
pub fn surface_name(snapshot: &Snapshot, surface: Surface) -> String {
    let (english, turkish) = match surface {
        Surface::Floor => ("Floor", "Zemin"),
        Surface::Walls => ("Walls", "Duvarlar"),
        Surface::Ceiling => ("Ceiling", "Tavan"),
    };
    crate::schedule_docs::word(snapshot, english, turkish)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]
    use super::*;

    fn sheet(w: f64, h: f64) -> Sheet {
        Sheet {
            loops: vec![vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]]],
            angle: 0.0,
            origin: None,
            foot: None,
            wall: None,
        }
    }

    fn tiles(size: P) -> Tiling {
        Tiling {
            size,
            ..Tiling::default()
        }
    }

    #[test]
    fn cuts_are_even_and_come_out_of_shared_tiles() {
        // Nine tiles along; across, a joint in the middle leaves 0.45 at both walls, a tile 0.15.
        let l = laid(&[sheet(5.4, 3.3)], &tiles([0.6, 0.6])).unwrap();
        assert_eq!((l.whole, l.cut), (9 * 4, 18), "{l:?}");
        assert!((l.least.unwrap() - 0.45).abs() < 1.0e-9);
        assert_eq!(l.needed, 36 + 18);
        assert!((l.area - 5.4 * 3.3).abs() < 1.0e-9);
        // Halves share a tile.
        let l = laid(&[sheet(1.2, 0.3)], &tiles([0.6, 0.6])).unwrap();
        assert_eq!((l.whole, l.cut, l.needed), (0, 2, 1), "{l:?}");
    }

    #[test]
    fn rows_that_are_moved_have_cuts_of_their_own() {
        let mut t = tiles([0.6, 0.3]);
        t.pattern = Pattern::Half;
        let l = laid(&[sheet(6.0, 1.2)], &t).unwrap();
        // Two rows of ten and two of nine with a half at each end.
        assert_eq!((l.whole, l.cut, l.needed), (38, 4, 40), "{l:?}");
        // A joint is no tile.
        t.pattern = Pattern::Grid;
        t.joint = 0.01;
        let l = laid(&[sheet(6.0, 1.2)], &t).unwrap();
        assert!(l.area < 7.0, "{l:?}");
        // What is taken out is not tiled: a door of 1 by 0.9 over the lowest rows.
        let mut s = sheet(6.0, 1.2);
        s.loops
            .push(vec![[0.0, 0.0], [1.2, 0.0], [1.2, 0.9], [0.0, 0.9]]);
        let l = laid(&[s], &tiles([0.6, 0.3])).unwrap();
        assert_eq!((l.whole, l.cut), (40 - 6, 0));
    }
}
