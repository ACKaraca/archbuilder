//! Thermal bridges: how much more heat a junction lets through than the plain wall beside it, and
//! how cold its inner surface gets. The edges of the floors, balconies that go on through the
//! wall, the corners and the reveals of the windows are drawn as sections from the layers of the
//! types, and the steady flow of heat through each section is worked out on a grid (EN ISO
//! 10211). Lengths are those inside, the thickness of a floor included. Nothing is stored.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::element_type::{self as et, Layers, TypeKind};
use crate::loads::{Load, Stretch};
use crate::material::Library;
use crate::performance::{self, Settings};
use crate::types::FLOOR;
use crate::{envelope, floor, spatial};

type P = [f64; 2];

/// The resistance of the surfaces inside and outside for the flow, and inside behind furniture
/// for the temperature, in m²K/W.
const INSIDE: f64 = 0.13;
const OUTSIDE: f64 = 0.04;
const SHELTERED: f64 = 0.25;
/// How far a section goes on from the junction, in meters.
const REACH: f64 = 1.0;
/// The strip of air that a section shows beside a wall, in meters.
const AIR: f64 = 0.06;
/// The size of a cell of the grid at most, in meters.
const CELL: f64 = 0.02;
/// The frame of a window: its width in the section, its depth and conductivity.
const FRAME: [f64; 3] = [0.08, 0.07, 0.13];
/// A floor is that of a storey when their levels differ by less, in meters.
const NEAR: f64 = 0.35;
/// The step along the walls in which balconies are looked for, in meters.
const STEP: f64 = 0.25;

/// What meets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// The edge of a floor in the wall.
    Slab,
    /// A floor that goes on outside as a balcony.
    Balcony,
    /// An outer corner of the building.
    Corner,
    /// The reveal of a window.
    Window,
}

impl Kind {
    /// The name in command results.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Slab => "floor_edge",
            Self::Balcony => "balcony",
            Self::Corner => "corner",
            Self::Window => "window",
        }
    }
}

/// The temperatures over a section, as shares of the way from outside to inside.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// The cells across.
    pub width: usize,
    /// The width of the section over its height.
    pub ratio: f64,
    /// Row by row from the top; `None` for air.
    pub cells: Vec<Option<f64>>,
}

/// A junction with the length it has in the building.
#[derive(Debug, Clone, PartialEq)]
pub struct Junction {
    /// What meets.
    pub kind: Kind,
    /// The wall type and, for a floor, its type.
    pub types: (String, Option<String>),
    /// One of the walls.
    pub wall: ObjectId,
    /// The length in the building, in meters.
    pub length: f64,
    /// The heat it lets through besides, in W/(mK).
    pub psi: f64,
    /// The share of the way from outside to inside temperature of its coldest inner surface.
    pub surface: f64,
    /// The section.
    pub picture: Picture,
}

impl Junction {
    /// The heat it lets through in the whole building, in W/K.
    #[must_use]
    pub fn loss(&self) -> f64 {
        self.psi * self.length
    }
}

/// The thermal bridges of the building.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    /// The junctions, the largest loss first.
    pub junctions: Vec<Junction>,
    /// The heat the envelope lets through without its bridges, in W/K.
    pub envelope: f64,
    /// The share of the way that keeps mold away in the worst month.
    pub needed: f64,
    /// Whether a wall or floor without known layers was left out.
    pub unknown: bool,
    /// The factors of the energy calculation these junctions make: around windows and along the
    /// outside walls of each storey, in W/(mK).
    pub factors: [Option<f64>; 2],
}

/// What a spot of a section is.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Spot {
    Inside,
    Outside,
    /// A material by its conductivity.
    Solid(f64),
}

/// Where a cell begins and ends.
type Span = (f64, f64);

/// The sizes of cells between `lines`.
fn cells(mut lines: Vec<f64>) -> Vec<(f64, f64)> {
    lines.sort_by(f64::total_cmp);
    lines.dedup_by(|a, b| (*a - *b).abs() < 1.0e-6);
    let mut out = Vec::new();
    for (a, b) in lines.iter().zip(lines.iter().skip(1)) {
        let long = b - a;
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a few hundred cells"
        )]
        let count = ((long / CELL).ceil().clamp(2.0, 400.0)) as u32;
        let each = long / f64::from(count);
        out.extend((0..count).map(|k| (a + each * (f64::from(k) + 0.5), each)));
    }
    out
}

/// A section with its flow solved.
struct Solved {
    /// The flow from inside to outside for one kelvin, in W/(mK).
    flow: f64,
    /// The lowest temperature of a surface inside.
    surface: f64,
    picture: Picture,
}

/// The grid of a section: what each cell is, the links between its solid cells and to the air.
struct Grid {
    across: usize,
    /// To the next cell to the right and below, in W/(mK).
    next: Vec<[f64; 2]>,
    /// To the air inside and outside.
    air: Vec<[f64; 2]>,
    /// The length of its surface inside.
    face: Vec<f64>,
    solid: Vec<bool>,
}

impl Grid {
    fn new(
        xs: &[(f64, f64)],
        ys: &[(f64, f64)],
        inside: f64,
        spot: &impl Fn(f64, f64) -> Spot,
    ) -> Self {
        let across = xs.len();
        let spots: Vec<Spot> = ys
            .iter()
            .flat_map(|(y, _)| xs.iter().map(move |(x, _)| spot(*x, *y)))
            .collect();
        let mut out = Self {
            across,
            next: vec![[0.0; 2]; spots.len()],
            air: vec![[0.0; 2]; spots.len()],
            face: vec![0.0; spots.len()],
            solid: spots.iter().map(|s| matches!(s, Spot::Solid(_))).collect(),
        };
        let mut link = |i: usize, j: usize, way: usize, (di, dj, wide): (f64, f64, f64)| {
            let (Some(a), Some(b)) = (spots.get(i), spots.get(j)) else {
                return;
            };
            let surface = |s: Spot| match s {
                Spot::Inside => (0, inside),
                _ => (1, OUTSIDE),
            };
            match (*a, *b) {
                (Spot::Solid(p), Spot::Solid(q)) => {
                    if let Some(n) = out.next.get_mut(i) {
                        n[way] = wide / (di / 2.0 / p + dj / 2.0 / q);
                    }
                }
                (Spot::Solid(p), air) => {
                    let (side, r) = surface(air);
                    if let (Some(n), Some(face)) = (out.air.get_mut(i), out.face.get_mut(i)) {
                        n[side] += wide / (di / 2.0 / p + r);
                        if side == 0 {
                            *face += wide;
                        }
                    }
                }
                (air, Spot::Solid(q)) => {
                    let (side, r) = surface(air);
                    if let (Some(n), Some(face)) = (out.air.get_mut(j), out.face.get_mut(j)) {
                        n[side] += wide / (dj / 2.0 / q + r);
                        if side == 0 {
                            *face += wide;
                        }
                    }
                }
                _ => {}
            }
        };
        for (r, (_, dy)) in ys.iter().enumerate() {
            for (c, (_, dx)) in xs.iter().enumerate() {
                let i = r * across + c;
                if let Some((_, right)) = xs.get(c + 1) {
                    link(i, i + 1, 0, (*dx, *right, *dy));
                }
                if let Some((_, below)) = ys.get(r + 1) {
                    link(i, i + across, 1, (*dy, *below, *dx));
                }
            }
        }
        out
    }

    /// What flows out of every cell at the temperatures `t`, the air outside and inside at zero.
    fn apply(&self, t: &[f64], out: &mut [f64]) {
        for ((o, a), v) in out.iter_mut().zip(&self.air).zip(t) {
            *o = (a[0] + a[1]) * v;
        }
        for (i, n) in self.next.iter().enumerate() {
            for (way, j) in [(0, i + 1), (1, i + self.across)] {
                if n[way] > 0.0
                    && let (Some(a), Some(b)) = (t.get(i).copied(), t.get(j).copied())
                {
                    let flow = n[way] * (a - b);
                    if let Some(o) = out.get_mut(i) {
                        *o += flow;
                    }
                    if let Some(o) = out.get_mut(j) {
                        *o -= flow;
                    }
                }
            }
        }
    }

    /// The temperatures with one degree inside and zero outside, by conjugate gradients.
    fn solve(&self) -> Vec<f64> {
        let n = self.next.len();
        let mut diagonal: Vec<f64> = self.air.iter().map(|a| a[0] + a[1]).collect();
        for (i, next) in self.next.iter().enumerate() {
            for (way, j) in [(0, i + 1), (1, i + self.across)] {
                for k in [i, j] {
                    if let Some(d) = diagonal.get_mut(k) {
                        *d += next[way];
                    }
                }
            }
        }
        let ready = |r: &[f64]| -> Vec<f64> {
            let each = r.iter().zip(&diagonal);
            each.map(|(r, d)| if *d > 0.0 { r / d } else { 0.0 })
                .collect()
        };
        let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
        let mut t = vec![0.0; n];
        let mut r: Vec<f64> = self.air.iter().map(|a| a[0]).collect();
        let mut z = ready(&r);
        let mut p = z.clone();
        let mut rz = dot(&r, &z);
        let aim = rz * 1.0e-16;
        let mut flow = vec![0.0; n];
        for _ in 0..4000 {
            if rz <= aim || rz <= 0.0 {
                break;
            }
            self.apply(&p, &mut flow);
            let step = rz / dot(&p, &flow).max(1.0e-300);
            for ((t, r), (p, f)) in t.iter_mut().zip(&mut r).zip(p.iter().zip(&flow)) {
                *t += step * p;
                *r -= step * f;
            }
            z = ready(&r);
            let new = dot(&r, &z);
            let keep = new / rz;
            rz = new;
            for (p, z) in p.iter_mut().zip(&z) {
                *p = z + keep * *p;
            }
        }
        t
    }
}

/// Solves the section that `spot` tells, between the lines `xs` and `ys`.
fn solve(xs: Vec<f64>, ys: Vec<f64>, spot: impl Fn(f64, f64) -> Spot) -> Solved {
    let (xs, ys) = (cells(xs), cells(ys));
    let grid = Grid::new(&xs, &ys, INSIDE, &spot);
    let t = grid.solve();
    let flow = grid.air.iter().zip(&t).map(|(a, t)| a[1] * t).sum();
    let grid = Grid::new(&xs, &ys, SHELTERED, &spot);
    let cold = grid.solve();
    // The surface itself lies between the middle of its cell and the air.
    let surface = grid
        .air
        .iter()
        .zip(&cold)
        .zip(&grid.face)
        .filter(|(_, face)| **face > 0.0)
        .map(|((a, t), face)| 1.0 - a[0] * (1.0 - t) * SHELTERED / face)
        .fold(1.0, f64::min);
    let size = |of: &[(f64, f64)]| of.iter().map(|c| c.1).sum::<f64>();
    let (wide, high) = (size(&xs), size(&ys));
    Solved {
        flow,
        surface,
        picture: picture(&grid, &cold, (&xs, &ys), wide / high),
    }
}

/// The temperatures on even steps, 120 along the longer side.
fn picture(grid: &Grid, t: &[f64], (xs, ys): (&[Span], &[Span]), ratio: f64) -> Picture {
    const LONG: f64 = 120.0;
    let sizes = [LONG * ratio.min(1.0), LONG / ratio.max(1.0)];
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "between one and the longer side"
    )]
    let [w, h] = sizes.map(|v| v.round().clamp(1.0, LONG) as u32);
    let at = |cells: &[(f64, f64)], k: u32, of: u32| {
        let first = cells.first().map_or(0.0, |c| c.0 - c.1 / 2.0);
        let last = cells.last().map_or(0.0, |c| c.0 + c.1 / 2.0);
        let v = first + (last - first) * (f64::from(k) + 0.5) / f64::from(of);
        cells
            .partition_point(|c| c.0 + c.1 / 2.0 < v)
            .min(cells.len().saturating_sub(1))
    };
    let mut out = Vec::new();
    for r in 0..h {
        for c in 0..w {
            let i = at(ys, r, h) * grid.across + at(xs, c, w);
            let solid = grid.solid.get(i).copied().unwrap_or(false);
            out.push(t.get(i).copied().filter(|_| solid));
        }
    }
    Picture {
        width: w as usize,
        ratio,
        cells: out,
    }
}

/// Layers as sheets of a conductivity, with their core.
#[derive(Debug, Clone, PartialEq)]
struct Build {
    /// From the outside or the top: the thickness and the conductivity.
    sheets: Vec<(f64, f64)>,
    /// Where the core begins and ends.
    core: (f64, f64),
}

impl Build {
    fn of(library: &Library, layers: &Layers) -> Option<Self> {
        let sheets = layers
            .layers
            .iter()
            .filter(|l| l.thickness > 0.0)
            .map(|l| {
                let k = library.get(&l.material)?.conductivity;
                (k > 0.0).then_some((l.thickness, k))
            })
            .collect::<Option<Vec<_>>>()?;
        let thick: f64 = sheets.iter().map(|s| s.0).sum();
        let [before, after] = layers.core_offsets();
        (thick > 0.0).then_some(Self {
            sheets,
            core: (before, thick - after),
        })
    }

    fn thick(&self) -> f64 {
        self.sheets.iter().map(|s| s.0).sum()
    }

    /// The flow through a square meter of it.
    fn u(&self) -> f64 {
        1.0 / (INSIDE + OUTSIDE + self.sheets.iter().map(|(t, k)| t / k).sum::<f64>())
    }

    /// The conductivity at a depth.
    fn at(&self, depth: f64) -> f64 {
        let mut end = 0.0;
        for (t, k) in &self.sheets {
            end += t;
            if depth <= end {
                return *k;
            }
        }
        self.sheets.last().map_or(1.0, |s| s.1)
    }

    fn lines(&self) -> Vec<f64> {
        let mut out = vec![0.0];
        let mut end = 0.0;
        for (t, _) in &self.sheets {
            end += t;
            out.push(end);
        }
        out
    }
}

/// The edge of the floor `slab` in the wall `wall`, going on outside for a balcony.
fn floor_edge(wall: &Build, slab: &Build, balcony: bool) -> (f64, Solved) {
    let (thick, deep) = (wall.thick(), slab.thick());
    // The slab ends where the core of the wall begins; what lies outside of it goes past.
    let from = if balcony { -REACH } else { wall.core.0 };
    let mut xs = wall.lines();
    xs.extend([from, from.min(0.0) - AIR, thick + REACH]);
    let mut ys: Vec<f64> = slab.lines().iter().map(|y| y + REACH).collect();
    ys.extend([0.0, deep + 2.0 * REACH]);
    let solved = solve(xs, ys, |x, y| {
        let down = y - REACH;
        let level = (0.0..deep).contains(&down);
        let core = (slab.core.0..slab.core.1).contains(&down);
        if x > thick {
            return if level {
                Spot::Solid(slab.at(down))
            } else {
                Spot::Inside
            };
        }
        if x > from && core {
            return Spot::Solid(slab.at(down));
        }
        if x < 0.0 {
            Spot::Outside
        } else {
            Spot::Solid(wall.at(x))
        }
    });
    (solved.flow - wall.u() * (2.0 * REACH + deep), solved)
}

/// An outer corner of two walls `a` and `b`.
fn corner(a: &Build, b: &Build) -> (f64, Solved) {
    let (ta, tb) = (a.thick(), b.thick());
    let mut xs = a.lines();
    xs.extend([-AIR, ta + REACH]);
    let mut ys = b.lines();
    ys.extend([-AIR, tb + REACH]);
    let solved = solve(xs, ys, |x, y| {
        if x < 0.0 || y < 0.0 {
            Spot::Outside
        } else if x > ta && y > tb {
            Spot::Inside
        // Each layer goes around the corner.
        } else if x / ta < y / tb {
            Spot::Solid(a.at(x))
        } else {
            Spot::Solid(b.at(y))
        }
    });
    (solved.flow - (a.u() + b.u()) * REACH, solved)
}

/// The reveal of a window whose frame stands in the middle of the wall.
fn reveal(wall: &Build) -> (f64, Solved) {
    let thick = wall.thick();
    let [wide, deep, k] = FRAME;
    let deep = deep.min(thick);
    let near = (thick - deep) / 2.0;
    let mut xs = wall.lines();
    xs.extend([-AIR, near, near + deep, thick + AIR]);
    let solved = solve(xs, vec![0.0, REACH, REACH + wide], |x, y| {
        if y < REACH && (0.0..thick).contains(&x) {
            Spot::Solid(wall.at(x))
        } else if x < near {
            Spot::Outside
        } else if x > near + deep {
            Spot::Inside
        } else {
            Spot::Solid(k)
        }
    });
    let frame = 1.0 / (INSIDE + OUTSIDE + deep / k);
    (solved.flow - wall.u() * REACH - frame * wide, solved)
}

/// The types and lengths of the junctions of a building.
struct Survey<'a> {
    snapshot: &'a Snapshot,
    /// The floors with their type.
    floors: Vec<(floor::Derived, Option<ObjectId>)>,
    lengths: BTreeMap<(Kind, ObjectId, Option<ObjectId>), (ObjectId, f64)>,
    /// The length of outside wall, with the storey on the ground.
    edge: f64,
    unknown: bool,
}

impl Survey<'_> {
    fn type_of(&self, wall: ObjectId) -> Option<ObjectId> {
        let object = spatial::get(self.snapshot, wall)?;
        Some(et::type_of(self.snapshot, TypeKind::Wall, &object.values)?.id)
    }

    fn add(&mut self, kind: Kind, wall: ObjectId, other: Option<ObjectId>, length: f64) {
        let Some(of) = self.type_of(wall) else {
            self.unknown = true;
            return;
        };
        let found = self.lengths.entry((kind, of, other));
        found.or_insert((wall, 0.0)).1 += length;
    }

    fn floor_at(&self, p: P, level: f64) -> Option<&(floor::Derived, Option<ObjectId>)> {
        self.floors
            .iter()
            .find(|(f, _)| (f.top - level).abs() < NEAR && f.boundary.contains(p))
    }

    /// The floor under the stretch `s`: its edge in the wall, or a balcony.
    fn floors_along(&mut self, s: &Stretch) {
        let long = (s.to[0] - s.from[0]).hypot(s.to[1] - s.from[1]);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a wall of some meters"
        )]
        let count = (long / STEP).ceil().clamp(1.0, 4000.0) as u32;
        let part = long / f64::from(count);
        for k in 0..count {
            let t = (f64::from(k) + 0.5) / f64::from(count);
            let at = |out: f64| {
                [0, 1].map(|i| s.from[i] + (s.to[i] - s.from[i]) * t + s.normal[i] * out)
            };
            let Some(kind) = self.floor_at(at(-s.depth - 0.4), s.base).map(|f| f.1) else {
                continue;
            };
            let beyond = self.floor_at(at(0.4), s.base).is_some();
            match kind {
                Some(_) if beyond => self.add(Kind::Balcony, s.wall, kind, part),
                Some(_) => self.add(Kind::Slab, s.wall, kind, part),
                None => self.unknown = true,
            }
        }
    }

    /// The outer corners of the room of `load`.
    fn corners(&mut self, load: &Load) {
        for (k, a) in load.facade.iter().enumerate() {
            for b in load.facade.iter().skip(k + 1) {
                let turned = a.normal[0] * b.normal[0] + a.normal[1] * b.normal[1];
                if turned.abs() > 0.3 {
                    continue;
                }
                let inner = |s: &Stretch, p: P| [0, 1].map(|i| p[i] - s.normal[i] * s.depth);
                let ends = |s: &Stretch| [(s.from, s.to), (s.to, s.from)];
                let meets = ends(a).into_iter().any(|(p, other)| {
                    ends(b).into_iter().any(|(q, _)| {
                        let (p, q) = (inner(a, p), inner(b, q));
                        let near = (p[0] - q[0]).hypot(p[1] - q[1]) < 0.02;
                        // The room lies behind both walls.
                        let far = inner(a, other);
                        let out = (far[0] - p[0]) * b.normal[0] + (far[1] - p[1]) * b.normal[1];
                        near && out < 0.0
                    })
                });
                if meets {
                    let other = self.type_of(b.wall);
                    self.add(Kind::Corner, a.wall, other, a.height);
                }
            }
        }
    }
}

/// Finds the junctions of `snapshot` and works each kind out once.
#[must_use]
pub fn report(snapshot: &Snapshot) -> Report {
    let settings = Settings::of(snapshot);
    let plain = Settings {
        bridge_window: 0.0,
        bridge_edge: 0.0,
        ..settings
    };
    let loads = performance::rooms(snapshot, &plain);
    let mut survey = Survey {
        snapshot,
        floors: spatial::objects(snapshot, FLOOR)
            .iter()
            .filter_map(|o| {
                let of = et::type_of(snapshot, TypeKind::Floor, &o.values);
                Some((floor::Derived::of(snapshot, o)?, of.map(|t| t.id)))
            })
            .collect(),
        lengths: BTreeMap::new(),
        edge: 0.0,
        unknown: false,
    };
    let stretches = || loads.iter().flat_map(|l| &l.facade);
    let lowest = stretches().map(|s| s.base).fold(f64::INFINITY, f64::min);
    for s in stretches() {
        survey.edge += (s.to[0] - s.from[0]).hypot(s.to[1] - s.from[1]);
        // The floor on the ground loses its heat in another way.
        if s.base > lowest + 1.0 {
            survey.floors_along(s);
        }
    }
    let mut around = 0.0;
    for load in &loads {
        survey.corners(load);
        for w in &load.windows {
            let long = 2.0 * (w.width + w.height);
            around += long;
            survey.add(Kind::Window, w.wall, None, long);
        }
    }
    let library = Library::of(snapshot);
    let build = |id: ObjectId| {
        let object = spatial::get(snapshot, id)?;
        let layers = Layers::from_values(&object.values)?;
        Some((et::name(&object).to_owned(), Build::of(&library, &layers)?))
    };
    let mut unknown = survey.unknown;
    let mut junctions = Vec::new();
    for ((kind, wall, other), (at, length)) in &survey.lengths {
        let (Some((name, wall)), other) = (build(*wall), other.map(&build)) else {
            unknown = true;
            continue;
        };
        let ((psi, solved), second) = match (kind, other) {
            (Kind::Window, _) => (reveal(&wall), None),
            (Kind::Corner, Some(Some((second, b)))) => (corner(&wall, &b), Some(second)),
            (Kind::Slab | Kind::Balcony, Some(Some((second, slab)))) => {
                let balcony = *kind == Kind::Balcony;
                (floor_edge(&wall, &slab, balcony), Some(second))
            }
            _ => {
                unknown = true;
                continue;
            }
        };
        junctions.push(Junction {
            kind: *kind,
            types: (name, second),
            wall: *at,
            length: *length,
            psi,
            surface: solved.surface,
            picture: solved.picture,
        });
    }
    junctions.sort_by(|a, b| b.loss().total_cmp(&a.loss()));
    let sum = |window: bool| {
        let of = junctions
            .iter()
            .filter(|j| (j.kind == Kind::Window) == window);
        of.map(Junction::loss).sum::<f64>()
    };
    let factor = |loss: f64, long: f64| (long > 0.0).then(|| (loss / long).clamp(0.0, 2.0));
    Report {
        factors: [factor(sum(true), around), factor(sum(false), survey.edge)],
        envelope: loads.iter().map(|l| l.conductance).sum(),
        needed: envelope::mold(&envelope::of(snapshot), &settings),
        junctions,
        unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wall(insulated: bool) -> Build {
        // Render, insulation, brick and plaster.
        let mut sheets = vec![(0.2, 0.45), (0.02, 0.7)];
        let mut core = (0.0, 0.2);
        if insulated {
            sheets.insert(0, (0.08, 0.035));
            core = (0.08, 0.28);
        }
        Build { sheets, core }
    }

    fn slab() -> Build {
        Build {
            sheets: vec![(0.05, 1.4), (0.15, 2.3)],
            core: (0.05, 0.2),
        }
    }

    #[test]
    fn a_plain_wall_has_no_bridge() {
        let wall = wall(true);
        let mut xs = wall.lines();
        xs.extend([-AIR, wall.thick() + AIR]);
        let solved = solve(xs, vec![0.0, 1.0], |x, _| {
            if x < 0.0 {
                Spot::Outside
            } else if x > wall.thick() {
                Spot::Inside
            } else {
                Spot::Solid(wall.at(x))
            }
        });
        assert!((solved.flow - wall.u()).abs() < 1.0e-6);
        let r: f64 = wall.sheets.iter().map(|(t, k)| t / k).sum();
        let wanted = 1.0 - SHELTERED / (SHELTERED + r + OUTSIDE);
        assert!((solved.surface - wanted).abs() < 1.0e-6);
    }

    #[test]
    fn insulation_outside_covers_the_floor_but_not_the_balcony() {
        let (covered, a) = floor_edge(&wall(true), &slab(), false);
        let (balcony, b) = floor_edge(&wall(true), &slab(), true);
        let (bare, c) = floor_edge(&wall(false), &slab(), false);
        // Usual values: near 0.05 behind insulation, 0.6 to 1 for a balcony.
        assert!((0.0..0.15).contains(&covered), "{covered}");
        assert!((0.5..1.1).contains(&balcony), "{balcony}");
        assert!(bare > 0.3, "{bare}");
        assert!(a.surface > b.surface && a.surface > c.surface);
    }

    #[test]
    fn a_corner_and_a_reveal_are_usual() {
        let (corner, solved) = corner(&wall(true), &wall(true));
        // By inner lengths a corner lets through a little more.
        assert!((0.0..0.2).contains(&corner), "{corner}");
        assert!((0.7..0.95).contains(&solved.surface), "{}", solved.surface);
        let (reveal, solved) = reveal(&wall(true));
        assert!((0.0..0.5).contains(&reveal), "{reveal}");
        assert!(solved.picture.cells.len() % solved.picture.width == 0);
    }
}
