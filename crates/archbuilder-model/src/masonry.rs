//! A building of masonry walls held against chapter 11 of the Turkish earthquake code of 2018
//! (TBDY 2018): the sizes of its walls and openings, the load from above and the earthquake on
//! them, its height, and where it needs upright ties and bond beams of concrete. Nothing of it is
//! stored, and it does not replace the design of an engineer.
//!
//! The loads of a floor go to the nearest bearing wall; the earthquake is the plateau of the
//! spectrum of [`crate::lateral`] on the weight, shared by the walls of a storey that run its way.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};

use crate::element_type::{self as et, Function, TypeKind, WallType};
use crate::insert::Insert;
use crate::material::{Class, Library, Material};
use crate::rebar_proof::to_line;
use crate::types::{self, BEAM, COLUMN, DOOR, FAMILY_INSERT, FLOOR, WALL, WALL_OPENING, WINDOW};
use crate::wall::Wall;
use crate::{cleanup, floor, lateral, phase, spatial, structural};

type P = [f64; 2];

const GRAVITY: f64 = 9.81;
/// The weight of a cubic meter of reinforced concrete, in newtons.
const CONCRETE: f64 = 25_000.0;
/// The weight of a roof with its covering, in N/m² of plan.
const ROOF: f64 = 1_000.0;
/// The sides of an upright tie and the depth of a bond beam, in meters.
pub const TIE: f64 = 0.3;
/// The farthest upright ties may stand apart, in meters.
const TIES_APART: f64 = 4.0;
/// An opening larger than this has a tie on each side, in square meters.
const LARGE: f64 = 1.5;
/// The squares a storey is divided in to share its load, at most.
const MOST_SQUARES: f64 = 10_000.0;
/// The most bearing walls that are checked.
const MOST_WALLS: usize = 2_000;

coded! {
    /// How the walls are held together.
    Build {
        /// Units and mortar alone.
        Plain = 0, "plain";
        /// With upright and level ties of concrete around the panels.
        #[default]
        Confined = 1, "confined";
        /// With bars in the walls.
        Reinforced = 2, "reinforced";
    }
}

impl Build {
    /// The behavior factor and the overstrength factor.
    const fn factors(self) -> (f64, f64) {
        match self {
            Self::Plain => (2.5, 1.5),
            Self::Confined => (3.0, 2.0),
            Self::Reinforced => (4.0, 2.0),
        }
    }
}

/// What the check goes by; strengths in Pa.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    /// How the walls are held together.
    pub build: Build,
    /// Whether the earthquake design class is 3 or 4 instead of 1 or 2.
    pub mild: bool,
    /// The strength of a unit against pressure.
    pub unit: f64,
    /// The characteristic strength of the wall against pressure.
    pub wall: f64,
    /// Its characteristic strength against shear without a load.
    pub shear: f64,
    /// The material factor: 2, or 1.75 for aerated concrete.
    pub factor: f64,
    /// Whether the walls are of cut stone, which are to be thicker without ties and bars.
    pub stone: bool,
}

coded! {
    /// What the walls are laid of, with the strengths of the tables of the code.
    Unit {
        /// Brick of 10 MPa with at most 35 % of holes in a mortar of 5 MPa.
        #[default]
        Brick = 0, "brick";
        /// The same with 35 to 50 % of holes.
        HollowBrick = 1, "hollow_brick";
        /// Concrete block of 10 MPa in a mortar of 5 MPa.
        Concrete = 2, "concrete";
        /// Aerated concrete of 5 MPa in a thin layer of mortar.
        Aerated = 3, "aerated";
        /// Cut stone of 20 MPa in a mortar of 5 MPa.
        Stone = 4, "stone";
    }
}

impl Options {
    /// These options with the strengths of walls of `unit`.
    #[must_use]
    pub fn laid_of(self, unit: Unit) -> Self {
        let (block, wall, shear, factor) = match unit {
            Unit::Brick => (10.0, 4.25, 0.2, 2.0),
            Unit::HollowBrick => (10.0, 3.55, 0.2, 2.0),
            Unit::Concrete => (10.0, 4.25, 0.15, 2.0),
            Unit::Aerated => (5.0, 3.1, 0.3, 1.75),
            Unit::Stone => (20.0, 5.7, 0.15, 2.0),
        };
        Self {
            unit: block * 1.0e6,
            wall: wall * 1.0e6,
            shear: shear * 1.0e6,
            factor,
            stone: unit == Unit::Stone,
            ..self
        }
    }
}

impl Default for Options {
    fn default() -> Self {
        Self {
            build: Build::default(),
            mild: false,
            unit: 0.0,
            wall: 0.0,
            shear: 0.0,
            factor: 2.0,
            stone: false,
        }
        .laid_of(Unit::default())
    }
}

/// What is checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// The height of the building, in meters.
    Height,
    /// The shear of the earthquake along x in a storey, as a part of what its walls take.
    ShearX,
    /// The same along y.
    ShearY,
    /// The load on a wall, as a part of what it takes.
    Load,
    /// The thickness of the masonry, in meters.
    Thickness,
    /// The height of a wall over its thickness.
    Slender,
    /// The length of a wall between the walls that hold it, in meters.
    Free,
    /// The width of an opening, in meters.
    Opening,
    /// The openings between two walls that hold a wall, as a part of the length there.
    Openings,
    /// The wall between a corner of the building and an opening, in meters.
    Corner,
    /// The wall between two openings, in meters.
    Between,
    /// The wall between an opening and a wall that crosses, in meters.
    Crossing,
    /// The upright ties of a wall that are missing.
    Ties,
    /// The part of a wall with a bond beam on it.
    Bond,
    /// The thickness of a floor slab, in meters.
    Slab,
    /// The length of the bearing walls that run along x over the area of the storey, in 1/m.
    RatioX,
    /// The same along y.
    RatioY,
}

impl Kind {
    /// The stable name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Height => "height",
            Self::ShearX => "shear_x",
            Self::ShearY => "shear_y",
            Self::Load => "load",
            Self::Thickness => "thickness",
            Self::Slender => "slender",
            Self::Free => "free_length",
            Self::Opening => "opening",
            Self::Openings => "openings",
            Self::Corner => "corner",
            Self::Between => "between",
            Self::Crossing => "crossing",
            Self::Ties => "ties",
            Self::Bond => "bond_beam",
            Self::Slab => "slab",
            Self::RatioX => "ratio_x",
            Self::RatioY => "ratio_y",
        }
    }

    /// Whether the value is to be at least the limit; else at most.
    #[must_use]
    pub const fn at_least(self) -> bool {
        matches!(
            self,
            Self::Thickness
                | Self::Corner
                | Self::Between
                | Self::Crossing
                | Self::Bond
                | Self::Slab
                | Self::RatioX
                | Self::RatioY
        )
    }
}

/// One line of the check.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The wall, floor or storey.
    pub of: ObjectId,
    /// Its name.
    pub name: String,
    /// What is checked.
    pub kind: Kind,
    /// What there is.
    pub value: f64,
    /// What it is held against.
    pub limit: f64,
    /// Whether it holds.
    pub holds: bool,
}

/// A place where a wall needs an upright tie and has none.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tie {
    /// The storey.
    pub storey: ObjectId,
    /// The wall.
    pub wall: ObjectId,
    /// The middle in plan.
    pub at: P,
    /// The direction of the wall, in radians.
    pub turn: f64,
    /// The thickness of the masonry.
    pub thickness: f64,
    /// Its foot above the storey's level and its height, in meters.
    pub foot: f64,
    /// The height up to the bond beam.
    pub height: f64,
}

/// A wall that needs a bond beam and has none.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bond {
    /// The storey.
    pub storey: ObjectId,
    /// The wall.
    pub wall: ObjectId,
    /// The ends of its middle in plan.
    pub ends: [P; 2],
    /// The thickness of the masonry.
    pub thickness: f64,
    /// The top above the storey's level.
    pub top: f64,
}

/// What the check finds.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    /// The lines, those that do not hold first.
    pub rows: Vec<Row>,
    /// The upright ties that are missing in a confined building.
    pub ties: Vec<Tie>,
    /// The bond beams that are missing.
    pub bonds: Vec<Bond>,
    /// The bearing walls of masonry.
    pub walls: usize,
}

/// An opening along a wall.
#[derive(Debug, Clone, Copy)]
struct Gap {
    from: f64,
    to: f64,
    height: f64,
}

/// A bearing wall of masonry.
struct Pier {
    id: ObjectId,
    name: String,
    ends: [P; 2],
    dir: P,
    length: f64,
    thickness: f64,
    base: f64,
    foot: f64,
    height: f64,
    weight: f64,
    gaps: Vec<Gap>,
    /// Where other bearing walls meet it, along it, and whether both end there.
    meets: Vec<(f64, bool)>,
    /// Whether a slab of concrete holds its top.
    held: bool,
    /// The load at its foot for the design and in an earthquake, in newtons.
    load: P,
}

impl Pier {
    fn at(&self, along: f64) -> P {
        [
            self.ends[0][0] + self.dir[0] * along,
            self.ends[0][1] + self.dir[1] * along,
        ]
    }

    /// The pieces between the openings.
    fn pieces(&self) -> Vec<P> {
        let mut out = Vec::new();
        let mut last = 0.0;
        for g in &self.gaps {
            if g.from > last {
                out.push([last, g.from]);
            }
            last = g.to.max(last);
        }
        if self.length > last {
            out.push([last, self.length]);
        }
        out
    }

    /// The length that carries: pieces shorter than two thicknesses do not.
    fn carries(&self) -> f64 {
        (self.pieces().iter().map(|p| p[1] - p[0]))
            .filter(|l| *l >= 2.0 * self.thickness)
            .sum()
    }

    fn slender(&self) -> f64 {
        self.height * if self.held { 0.75 } else { 1.0 } / self.thickness
    }

    /// The places that hold it, with its ends.
    fn holds(&self) -> Vec<f64> {
        let mut at: Vec<f64> = self.meets.iter().map(|m| m.0).collect();
        at.extend([0.0, self.length]);
        at.sort_by(f64::total_cmp);
        at.dedup_by(|a, b| (*a - *b).abs() < 0.3);
        at
    }

    /// Where it needs upright ties.
    fn ties(&self) -> Vec<f64> {
        let half = TIE / 2.0;
        let mut at: Vec<f64> = self.meets.iter().map(|m| m.0).collect();
        let free = |end: f64| !self.meets.iter().any(|m| (m.0 - end).abs() < 0.5);
        if free(0.0) {
            at.push(half);
        }
        if free(self.length) {
            at.push(self.length - half);
        }
        for g in self
            .gaps
            .iter()
            .filter(|g| (g.to - g.from) * g.height > LARGE)
        {
            for p in [g.from - half, g.to + half] {
                let near = at.iter().any(|a| (a - p).abs() < 2.0 * TIE);
                if p > 0.0 && p < self.length && !near {
                    at.push(p);
                }
            }
        }
        at.sort_by(f64::total_cmp);
        let mut more = Vec::new();
        for pair in at.windows(2) {
            let &[a, b] = pair else { continue };
            let parts = ((b - a) / TIES_APART - 1.0e-6).ceil().max(1.0);
            let mut k = 1.0;
            while k < parts {
                let mut p = a + (b - a) * k / parts;
                // Beside an opening, not in it.
                if let Some(g) = self
                    .gaps
                    .iter()
                    .find(|g| p > g.from - half && p < g.to + half)
                {
                    let sides = [g.from - half, g.to + half];
                    p = if p - sides[0] < sides[1] - p {
                        sides[0]
                    } else {
                        sides[1]
                    };
                }
                more.push(p);
                k += 1.0;
            }
        }
        at.extend(more);
        at.sort_by(f64::total_cmp);
        at
    }
}

fn class(library: &Library, name: &str) -> Class {
    (library.get(name)).map_or_else(|| Material::guess(name).class, |m| m.class)
}

fn density(library: &Library, name: &str) -> f64 {
    (library.get(name)).map_or_else(|| Material::guess(name).density, |m| m.density)
}

/// The bearing walls of masonry of every storey, from the lowest.
fn read(snapshot: &Snapshot) -> Vec<(ObjectId, Vec<Pier>)> {
    let library = Library::of(snapshot);
    let mut gaps: BTreeMap<ObjectId, Vec<(f64, f64, f64)>> = BTreeMap::new();
    for key in [DOOR, WINDOW, WALL_OPENING, FAMILY_INSERT] {
        for object in spatial::objects(snapshot, key) {
            if let Some(i) = Insert::of(snapshot, &object)
                && let Some(host) = object.header.owner
            {
                let one = (i.distance, i.width, i.height);
                gaps.entry(host).or_default().push(one);
            }
        }
    }
    let mut storeys: BTreeMap<ObjectId, Vec<Pier>> = BTreeMap::new();
    let mut count = 0;
    for object in spatial::objects(snapshot, WALL) {
        let Some(storey) = object.header.owner else {
            continue;
        };
        if let Some(pier) = pier(snapshot, &library, &object, gaps.get(&object.id))
            && count < MOST_WALLS
        {
            count += 1;
            storeys.entry(storey).or_default().push(pier);
        }
    }
    let mut out: Vec<(ObjectId, Vec<Pier>)> = storeys.into_iter().collect();
    let lowest = |p: &[Pier]| p.iter().map(|p| p.base).fold(f64::MAX, f64::min);
    out.sort_by(|a, b| lowest(&a.1).total_cmp(&lowest(&b.1)));
    for (_, piers) in &mut out {
        let all: Vec<([P; 2], f64)> = piers.iter().map(|p| (p.ends, p.thickness)).collect();
        for (k, pier) in piers.iter_mut().enumerate() {
            pier.meets = meets(k, pier, &all);
        }
    }
    out
}

fn pier(
    snapshot: &Snapshot,
    library: &Library,
    object: &Object,
    gaps: Option<&Vec<(f64, f64, f64)>>,
) -> Option<Pier> {
    if phase::is_demolished(snapshot, object.id) {
        return None;
    }
    let w = Wall::of(snapshot, object).filter(|w| !w.is_arc())?;
    let ty = et::type_of(snapshot, TypeKind::Wall, &object.values)
        .and_then(|t| WallType::from_values(&t.values))
        .filter(|t| t.load_bearing)?;
    let layers = &ty.layers.layers;
    let thickness: f64 = (layers.iter())
        .filter(|l| l.function == Function::Structure)
        .filter(|l| class(library, &l.material) == Class::Masonry)
        .map(|l| l.thickness)
        .sum();
    let concrete: f64 = (layers.iter())
        .filter(|l| class(library, &l.material) == Class::Concrete)
        .map(|l| l.thickness)
        .sum();
    let level = structural::level_of(snapshot, object)?;
    let d = [w.end[0] - w.start[0], w.end[1] - w.start[1]];
    let length = d[0].hypot(d[1]);
    if thickness <= 0.0 || concrete > 0.09 || length < 0.3 || w.height < 1.5 {
        return None;
    }
    let dir = d.map(|v| v / length);
    let (low, high) = w.core_extent();
    let aside = f64::midpoint(low, high);
    let moved = |p: P| [p[0] - dir[1] * aside, p[1] + dir[0] * aside];
    let mut gaps: Vec<Gap> = (gaps.into_iter().flatten())
        .map(|(at, width, height)| Gap {
            from: (at - width / 2.0).max(0.0),
            to: (at + width / 2.0).min(length),
            height: *height,
        })
        .filter(|g| g.to > g.from)
        .collect();
    gaps.sort_by(|a, b| a.from.total_cmp(&b.from));
    let open: f64 = gaps.iter().map(|g| (g.to - g.from) * g.height).sum();
    let heavy: f64 = (layers.iter())
        .map(|l| l.thickness * density(library, &l.material))
        .sum();
    Some(Pier {
        id: object.id,
        name: types::text(&object.values, 0)
            .unwrap_or_default()
            .to_owned(),
        ends: [moved(w.start), moved(w.end)],
        dir,
        length,
        thickness,
        base: level + w.base_offset,
        foot: w.base_offset,
        height: w.height,
        weight: heavy * GRAVITY * (length * w.height - open).max(0.0),
        gaps,
        meets: Vec::new(),
        held: false,
        load: [0.0; 2],
    })
}

/// Where the walls `all` meet the wall `k`, along it.
fn meets(k: usize, pier: &Pier, all: &[([P; 2], f64)]) -> Vec<(f64, bool)> {
    let mut out: Vec<(f64, bool)> = Vec::new();
    for (n, (ends, thickness)) in all.iter().enumerate() {
        let d = [ends[1][0] - ends[0][0], ends[1][1] - ends[0][1]];
        let length = d[0].hypot(d[1]);
        let cross = (pier.dir[0] * d[1] - pier.dir[1] * d[0]) / length;
        // A wall that goes on in the same line holds nothing.
        if n == k || cross.abs() < 0.3 {
            continue;
        }
        let q = [ends[0][0] - pier.ends[0][0], ends[0][1] - pier.ends[0][1]];
        let along = (q[0] * d[1] - q[1] * d[0]) / length / cross;
        let over = (q[0] * pier.dir[1] - q[1] * pier.dir[0]) / cross;
        let (near, far) = (pier.thickness / 2.0 + 0.1, thickness / 2.0 + 0.1);
        if along < -far || along > pier.length + far || over < -near || over > length + near {
            continue;
        }
        let ends_here = along < 2.0 * far || along > pier.length - 2.0 * far;
        let ends_there = over < 2.0 * near || over > length - 2.0 * near;
        let at = along.clamp(0.0, pier.length);
        if let Some(same) = out.iter_mut().find(|m| (m.0 - at).abs() < 0.3) {
            // A third wall there: no corner any more.
            same.1 = false;
        } else {
            out.push((at, ends_here && ends_there));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// A slab with the loads of a square meter of it, for the design and in an earthquake.
struct Slab {
    of: floor::Derived,
    load: P,
}

/// A storey of the building: its area, its weight, its top and the walls.
struct Storey {
    id: ObjectId,
    piers: Vec<Pier>,
    area: f64,
    weight: f64,
    top: f64,
}

/// Shares the loads between the walls, storey by storey from the top.
fn loaded(snapshot: &Snapshot, rules: &lateral::Rules, slabs: &[Slab]) -> Vec<Storey> {
    let mut out: Vec<Storey> = Vec::new();
    for (id, mut piers) in read(snapshot).into_iter().rev() {
        let highest = |p: &Pier| p.base + p.height;
        let top = piers.iter().map(highest).fold(f64::MIN, f64::max);
        let last = out.is_empty();
        let mut storey = Storey {
            id,
            area: 0.0,
            weight: piers.iter().map(|p| p.weight).sum(),
            top,
            piers: Vec::new(),
        };
        for p in &mut piers {
            p.load = [1.35 * p.weight, p.weight];
        }
        let roof = [1.35 * ROOF + 1.5 * rules.snow, ROOF + 0.3 * rules.snow];
        let rings = cleanup::storey_footprint(snapshot, id);
        let over: Vec<&Slab> = (slabs.iter())
            .filter(|s| {
                (s.of.top - s.of.floor.thickness - top).abs() < 0.6 || (s.of.top - top).abs() < 0.1
            })
            .collect();
        squares(&rings, |at, size| {
            storey.area += size;
            let slab = over.iter().find(|s| s.of.boundary.contains(at));
            let mut load = slab.map_or([0.0; 2], |s| s.load);
            if last {
                load = [load[0] + roof[0], load[1] + roof[1]];
            }
            storey.weight += load[1] * size;
            let nearest = (piers.iter_mut())
                .map(|p| (to_line(at, p.ends[0], p.ends[1]), p))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, p)) = nearest {
                p.load = [p.load[0] + load[0] * size, p.load[1] + load[1] * size];
                p.held |= slab.is_some();
            }
        });
        if let Some(above) = out.last() {
            for p in &above.piers {
                let at = p.at(p.length / 2.0);
                let below = piers.iter_mut().min_by(|a, b| {
                    let far = |w: &Pier| to_line(at, w.ends[0], w.ends[1]);
                    far(a).total_cmp(&far(b))
                });
                if let Some(b) = below {
                    b.load = [b.load[0] + p.load[0], b.load[1] + p.load[1]];
                }
            }
        }
        storey.piers = piers;
        out.push(storey);
    }
    out.reverse();
    out
}

/// Calls `each` with the middle and the area of the squares inside `rings`.
fn squares(rings: &[Vec<P>], mut each: impl FnMut(P, f64)) {
    let mut bound = [[f64::MAX, f64::MIN]; 2];
    for p in rings.iter().flatten() {
        for k in 0..2 {
            bound[k] = [bound[k][0].min(p[k]), bound[k][1].max(p[k])];
        }
    }
    let area = (bound[0][1] - bound[0][0]) * (bound[1][1] - bound[1][0]);
    if area.is_nan() || area <= 0.0 || area > 1.0e8 {
        return;
    }
    let step = (area / MOST_SQUARES).sqrt().max(0.1);
    let mut p = [bound[0][0] + step / 2.0, 0.0];
    while p[0] < bound[0][1] {
        p[1] = bound[1][0] + step / 2.0;
        while p[1] < bound[1][1] {
            if rings.iter().any(|r| floor::inside(r, p)) {
                each(p, step * step);
            }
            p[1] += step;
        }
        p[0] += step;
    }
}

/// The shear a piece of wall takes, in newtons, under the load `press` on it.
fn takes(o: &Options, thickness: f64, piece: f64, height: f64, press: f64) -> f64 {
    let area = thickness * piece;
    let start = o.shear / o.factor;
    let sliding = ((o.shear + 0.4 * press / area).min(0.1 * o.unit.min(25.0e6))) / o.factor;
    let shape = (height / piece).clamp(1.0, 1.5);
    let cracking = 1.5 * start / shape * (1.0 + press / (1.5 * area * start)).max(0.0).sqrt();
    area * sliding.min(cracking)
}

struct Rows(Vec<Row>);

impl Rows {
    fn add(&mut self, of: ObjectId, name: &str, kind: Kind, value: f64, limit: f64) {
        // A tenth of a percent is no lack.
        let holds = if kind.at_least() {
            value >= limit * 0.999
        } else {
            value <= limit * 1.001
        };
        self.0.push(Row {
            of,
            name: name.to_owned(),
            kind,
            value,
            limit,
            holds,
        });
    }
}

/// Checks the building.
#[must_use]
pub fn check(snapshot: &Snapshot, o: &Options) -> Report {
    let rules = lateral::of(snapshot);
    let slabs: Vec<Slab> = spatial::objects(snapshot, FLOOR)
        .iter()
        .filter(|f| !phase::is_demolished(snapshot, f.id))
        .filter_map(|f| {
            let of = floor::Derived::of(snapshot, f)?;
            let dead = of.floor.thickness * CONCRETE + rules.finishes;
            let load = [
                1.35 * dead + 1.5 * rules.live,
                dead + rules.share * rules.live,
            ];
            Some(Slab { of, load })
        })
        .collect();
    let storeys = loaded(snapshot, &rules, &slabs);
    let mut rows = Rows(Vec::new());
    let (Some(first), Some(last)) = (storeys.first(), storeys.last()) else {
        return Report::default();
    };
    let name = |id: ObjectId| {
        (spatial::get(snapshot, id))
            .and_then(|s| types::text(&s.values, 0).map(str::to_owned))
            .unwrap_or_default()
    };
    let base = first.piers.iter().map(|p| p.base).fold(f64::MAX, f64::min);
    let tallest = match (o.build, o.mild) {
        (Build::Reinforced, false) => 10.5,
        (Build::Reinforced, true) => 17.5,
        (_, false) => 7.0,
        (_, true) => 10.5,
    };
    rows.add(
        first.id,
        &name(first.id),
        Kind::Height,
        last.top - base,
        tallest,
    );
    quake(&storeys, &rules, o, base, &mut |s, kind, value, limit| {
        rows.add(s, &name(s), kind, value, limit);
    });
    for f in spatial::objects(snapshot, FLOOR) {
        if let Some(s) = floor::Derived::of(snapshot, &f) {
            let under = s.top - s.floor.thickness;
            let on_walls = storeys.iter().any(|t| (t.top - under).abs() < 0.6);
            if on_walls {
                let name = types::text(&f.values, 0).unwrap_or_default();
                rows.add(f.id, name, Kind::Slab, s.floor.thickness, 0.1);
            }
        }
    }
    let mut out = Report::default();
    let there = Concrete::of(snapshot);
    for storey in &storeys {
        for p in &storey.piers {
            out.walls += 1;
            geometry(p, o, &mut rows);
            let part = {
                let slender = p.slender();
                let weaker = if slender < 6.0 {
                    1.0
                } else if slender <= 10.0 {
                    0.8
                } else {
                    0.7
                };
                p.load[0] / (weaker * p.carries() * p.thickness * o.wall / o.factor).max(1.0)
            };
            rows.add(p.id, &p.name, Kind::Load, part.min(100.0), 1.0);
            let bond = there.bonded(p);
            rows.add(p.id, &p.name, Kind::Bond, bond, 0.95);
            if bond < 0.95 {
                out.bonds.push(Bond {
                    storey: storey.id,
                    wall: p.id,
                    ends: p.ends,
                    thickness: p.thickness,
                    top: p.foot + p.height,
                });
            }
            if o.build == Build::Confined {
                missing(storey.id, p, &there, &mut out.ties, &mut rows);
            }
        }
    }
    out.rows = rows.0;
    out.rows.sort_by(|a, b| {
        (a.holds.cmp(&b.holds))
            .then(a.kind.cmp(&b.kind))
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

/// The shear of the earthquake in every storey, and the length of its walls over its area.
fn quake(
    storeys: &[Storey],
    rules: &lateral::Rules,
    o: &Options,
    base: f64,
    add: &mut impl FnMut(ObjectId, Kind, f64, f64),
) {
    let (behavior, over) = o.build.factors();
    let weight: f64 = storeys.iter().map(|s| s.weight).sum();
    let moment: f64 = storeys.iter().map(|s| s.weight * (s.top - base)).sum();
    // The walls are to take the force with the overstrength.
    let whole = rules.short * rules.importance / behavior * over * weight;
    let mut shear = 0.0;
    let mut found = Vec::new();
    for s in storeys.iter().rev() {
        shear += whole * s.weight * (s.top - base) / moment.max(1.0);
        for (axis, kinds) in [
            (0, [Kind::ShearX, Kind::RatioX]),
            (1, [Kind::ShearY, Kind::RatioY]),
        ] {
            let (mut strength, mut length) = (0.0, 0.0);
            for p in s.piers.iter().filter(|p| p.dir[axis].abs() > 0.7) {
                let carries = p.carries();
                length += carries;
                for [a, b] in p.pieces() {
                    let piece = b - a;
                    if piece >= 2.0 * p.thickness {
                        let press = p.load[1] * piece / carries;
                        strength += takes(o, p.thickness, piece, p.height, press);
                    }
                }
            }
            found.push((s.id, kinds[0], (shear / strength.max(1.0)).min(100.0), 1.0));
            if s.area > 0.0 {
                found.push((s.id, kinds[1], length / s.area, 0.2 * rules.importance));
            }
        }
    }
    for (id, kind, value, limit) in found {
        add(id, kind, value, limit);
    }
}

/// The sizes of a wall and of what is between its openings.
fn geometry(p: &Pier, o: &Options, rows: &mut Rows) {
    let mut add = |kind, value, limit| rows.add(p.id, &p.name, kind, value, limit);
    let (thick, slender) = match (o.build, o.stone) {
        (Build::Plain, true) => (0.35, 9.0),
        (Build::Plain, false) => (0.24, 12.0),
        _ => (0.24, 15.0),
    };
    add(Kind::Thickness, p.thickness, thick);
    add(Kind::Slender, p.slender(), slender);
    let holds = p.holds();
    let free = holds.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max);
    let more = if o.build == Build::Reinforced {
        1.2
    } else {
        1.0
    };
    add(Kind::Free, free, if o.mild { 7.5 } else { 5.5 } * more);
    let widest = p.gaps.iter().map(|g| g.to - g.from).reduce(f64::max);
    let Some(widest) = widest else { return };
    add(Kind::Opening, widest, 3.0);
    let open = holds.windows(2).map(|w| {
        let inside = |g: &Gap| (g.to.min(w[1]) - g.from.max(w[0])).max(0.0);
        p.gaps.iter().map(inside).sum::<f64>() / (w[1] - w[0]).max(0.01)
    });
    add(Kind::Openings, open.fold(0.0, f64::max), 0.4);
    let between = (p.gaps.windows(2).map(|w| w[1].from - w[0].to)).reduce(f64::min);
    if let Some(b) = between {
        add(Kind::Between, b.max(0.0), if o.mild { 0.8 } else { 1.0 });
    }
    // The distance of the nearest opening from a place along the wall.
    let near = |at: f64| {
        (p.gaps.iter())
            .map(|g| (g.from - at).max(at - g.to).max(0.0))
            .fold(f64::MAX, f64::min)
    };
    let met = |end: f64| p.meets.iter().any(|m| (m.0 - end).abs() < 0.3);
    let corners = (p.meets.iter().filter(|m| m.1).map(|m| m.0))
        .chain([0.0, p.length].into_iter().filter(|e| !met(*e)));
    if let Some(c) = corners.map(near).reduce(f64::min) {
        add(Kind::Corner, c, if o.mild { 1.0 } else { 1.5 });
    }
    let crossings = p.meets.iter().filter(|m| !m.1).map(|m| near(m.0));
    if let Some(c) = crossings.reduce(f64::min) {
        add(Kind::Crossing, c, 0.5);
    }
}

/// The columns and beams that are there already.
struct Concrete {
    columns: Vec<(P, P)>,
    beams: Vec<([P; 2], f64)>,
}

impl Concrete {
    fn of(snapshot: &Snapshot) -> Self {
        let columns = spatial::objects(snapshot, COLUMN)
            .iter()
            .filter_map(|o| structural::body(snapshot, o))
            .map(|b| ([b.frame.0.x, b.frame.0.y], [b.z.0, b.z.1]))
            .collect();
        let beams = spatial::objects(snapshot, BEAM)
            .iter()
            .filter_map(|o| structural::body(snapshot, o))
            .map(|b| {
                let ends = [b.frame.0, b.frame.1].map(|p| [p.x, p.y]);
                (ends, b.z.1)
            })
            .collect();
        Self { columns, beams }
    }

    /// The part of the wall with a beam on it.
    fn bonded(&self, p: &Pier) -> f64 {
        let top = p.base + p.height;
        let covered: f64 = (self.beams.iter())
            .filter(|(ends, z)| {
                let far = |q: P| to_line(q, p.ends[0], p.ends[1]);
                let middle = [0, 1].map(|k| f64::midpoint(ends[0][k], ends[1][k]));
                let d = [ends[1][0] - ends[0][0], ends[1][1] - ends[0][1]];
                let same = (d[0] * p.dir[1] - d[1] * p.dir[0]).abs() < 0.05 * d[0].hypot(d[1]);
                same && far(middle) < p.thickness && (*z - top).abs() < 0.6
            })
            .map(|(ends, _)| {
                let along = |q: P| {
                    let v = [q[0] - p.ends[0][0], q[1] - p.ends[0][1]];
                    (v[0] * p.dir[0] + v[1] * p.dir[1]).clamp(0.0, p.length)
                };
                (along(ends[0]) - along(ends[1])).abs()
            })
            .sum();
        // The beams end at the faces of the columns.
        ((covered + p.thickness) / p.length).min(1.0)
    }
}

/// Adds the ties the wall `p` needs and has not.
fn missing(storey: ObjectId, p: &Pier, there: &Concrete, ties: &mut Vec<Tie>, rows: &mut Rows) {
    let close = |a: P, b: P| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.35;
    let middle = p.base + p.height / 2.0;
    let mut lacking = 0.0;
    for along in p.ties() {
        let at = p.at(along);
        let stands = |c: &(P, P)| close(c.0, at) && c.1[0] < middle && c.1[1] > middle;
        if there.columns.iter().any(stands) {
            continue;
        }
        lacking += 1.0;
        // Where walls meet one tie is for all.
        if !ties.iter().any(|t| t.storey == storey && close(t.at, at)) {
            ties.push(Tie {
                storey,
                wall: p.id,
                at,
                turn: p.dir[1].atan2(p.dir[0]),
                thickness: p.thickness,
                foot: p.foot,
                height: p.height - TIE,
            });
        }
    }
    rows.add(p.id, &p.name, Kind::Ties, lacking, 0.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() <= b.abs() * 0.01, "{a} != {b}");
    }

    fn pier(length: f64, gaps: &[(f64, f64)]) -> Pier {
        Pier {
            id: "016f5e66-e800-7113-9710-bab11d8c2704".parse().unwrap(),
            name: String::new(),
            ends: [[0.0, 0.0], [length, 0.0]],
            dir: [1.0, 0.0],
            length,
            thickness: 0.24,
            base: 0.0,
            foot: 0.0,
            height: 2.8,
            weight: 0.0,
            gaps: (gaps.iter())
                .map(|(from, to)| Gap {
                    from: *from,
                    to: *to,
                    height: 1.4,
                })
                .collect(),
            meets: vec![(0.0, true), (length, true)],
            held: true,
            load: [0.0; 2],
        }
    }

    #[test]
    fn a_piece_of_wall_takes_what_the_formulas_give() {
        let o = Options::default();
        // 2 m by 24 cm under 100 kN: 0.208 MPa. Sliding (0.2 + 0.083) / 2 = 0.142 MPa; cracking
        // 1.5 * 0.1 / 1.4 * (1 + 0.208 / 0.15)^0.5 = 0.166 MPa.
        close(takes(&o, 0.24, 2.0, 2.8, 100.0e3), 0.48 * 0.1417e6);
        // A short one cracks first.
        close(takes(&o, 0.24, 1.0, 2.8, 0.0), 0.24 * 0.1e6);
    }

    #[test]
    fn ties_stand_at_the_ends_beside_large_openings_and_four_meters_apart() {
        assert_eq!(pier(4.0, &[]).ties(), [0.0, 4.0]);
        assert_eq!(pier(7.0, &[]).ties(), [0.0, 3.5, 7.0]);
        let wide = pier(7.0, &[(3.0, 4.5)]).ties();
        assert_eq!(wide.len(), 4, "{wide:?}");
        close(wide[1], 2.85);
        close(wide[2], 4.65);
        // A small window has none, but the tie between keeps out of it.
        let small = pier(7.0, &[(3.2, 4.0)]).ties();
        assert_eq!(small.len(), 3, "{small:?}");
        close(small[1], 3.05);
        assert_eq!(pier(7.0, &[(3.0, 4.5)]).pieces(), [[0.0, 3.0], [4.5, 7.0]]);
        close(pier(7.0, &[(0.3, 4.5)]).carries(), 2.5);
    }
}
