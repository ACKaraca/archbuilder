//! Whether concrete has enough reinforcement, and whether a retaining wall stands: the area of
//! the bars of every column, beam, slab, wall and foundation beside the least and the most that
//! EN 1992-1-1 asks for and beside what the forces of the analyzed frame need, and the safety of
//! retaining walls against tipping over, sliding and pressing into the ground. Nothing of it is
//! stored. It helps to find what was forgotten; it does not replace the design of an engineer.

use std::collections::BTreeMap;
use std::sync::Arc;

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};

use crate::foundation::{Foundation, FoundationKind};
use crate::frame_diagram::Solved;
use crate::profile::{Material, Section, Shape};
use crate::rebar::{self, BarLayout, MeshFace, Rebar};
use crate::types::{self, BEAM, COLUMN, FLOOR, FOUNDATION, REBAR, STAIR, WALL};
use crate::{material, spatial, structural};

/// The partial factors of concrete and steel, and the elastic modulus of steel in MPa.
const CONCRETE_FACTOR: f64 = 1.5;
const STEEL_FACTOR: f64 = 1.15;
pub(crate) const STEEL_MODULUS: f64 = 200_000.0;
/// The strain of concrete at its edge when it fails.
const CRUSHED: f64 = 0.0035;
/// The largest moment of a section without bars in compression, as a part of `b d² fcd`.
const MOST_MOMENT: f64 = 0.295;
/// The most steel in a section, as a part of its area.
const MOST: f64 = 0.04;
/// The weight of a cubic meter of reinforced concrete, in newtons.
pub(crate) const CONCRETE_WEIGHT: f64 = 25_000.0;

/// What is checked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    /// The least steel along a column, as a part of its section.
    pub column_least: f64,
    /// The soil behind retaining walls.
    pub soil: Soil,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            column_least: 0.01,
            soil: Soil::default(),
        }
    }
}

/// The ground behind and under a retaining wall, in N, m and radians.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Soil {
    /// The weight of a cubic meter.
    pub weight: f64,
    /// The angle of friction.
    pub friction: f64,
    /// The friction under the base, as a part of the weight on it.
    pub base_friction: f64,
    /// The load on the ground behind the wall, for a square meter.
    pub surcharge: f64,
    /// The pressure the ground under the base takes, for a square meter.
    pub bearing: f64,
    /// The safety asked for against tipping over and sliding.
    pub safety: f64,
}

impl Default for Soil {
    fn default() -> Self {
        Self {
            weight: 18_000.0,
            friction: 30.0_f64.to_radians(),
            base_friction: 0.5,
            surcharge: 5_000.0,
            bearing: 200_000.0,
            safety: 1.5,
        }
    }
}

/// Which bars a row is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Place {
    /// The bars along a column.
    Column,
    /// The bars at the underside of a beam.
    Bottom,
    /// The bars at the top of a beam.
    Top,
    /// The ties of a column or beam, for a meter of its length.
    Ties,
    /// The mesh of a slab or a foundation in its weaker direction, for a meter of width.
    Mesh,
    /// The upright bars of a wall, both faces, for a meter of its length.
    Upright,
    /// The level bars of a wall, both faces, for a meter of its height.
    Level,
    /// The upright bars at the back of the stem of a retaining wall, for a meter of its length.
    Stem,
}

impl Place {
    /// The stable name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Column => "column",
            Self::Bottom => "bottom",
            Self::Top => "top",
            Self::Ties => "ties",
            Self::Mesh => "mesh",
            Self::Upright => "upright",
            Self::Level => "level",
            Self::Stem => "stem",
        }
    }
}

/// What a row says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    /// There are no such bars.
    Missing,
    /// The concrete itself is too small for the forces.
    Section,
    /// Less than the forces need.
    Forces,
    /// Less than the least.
    Least,
    /// More than the most.
    Most,
    /// Enough.
    Enough,
}

impl Verdict {
    /// The stable name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Section => "section",
            Self::Forces => "forces",
            Self::Least => "least",
            Self::Most => "most",
            Self::Enough => "enough",
        }
    }
}

/// The bars at one place of one element, areas in square meters (for a meter where the place says
/// so).
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The element.
    pub host: ObjectId,
    /// Its name.
    pub name: String,
    /// Which bars.
    pub place: Place,
    /// What is there.
    pub given: f64,
    /// The least the code asks for.
    pub least: f64,
    /// The most it allows; `None` where it names none.
    pub most: Option<f64>,
    /// What the forces need; `None` without an analyzed frame. For the bars of a column the part
    /// of its strength that is used, times what is there.
    pub needed: Option<f64>,
    /// What it comes to.
    pub verdict: Verdict,
}

/// A row with its verdict; `small` says that the concrete is too small.
fn row(
    host: (&Object, &str),
    place: Place,
    given: f64,
    (least, most): (f64, Option<f64>),
    (needed, small): (Option<f64>, bool),
) -> Row {
    // A tenth of a percent is no lack.
    let short = |of: f64| given < of * 0.999;
    let verdict = if given <= 0.0 {
        Verdict::Missing
    } else if small {
        Verdict::Section
    } else if needed.is_some_and(short) {
        Verdict::Forces
    } else if short(least) {
        Verdict::Least
    } else if most.is_some_and(|m| given > m * 1.001) {
        Verdict::Most
    } else {
        Verdict::Enough
    };
    Row {
        host: host.0.id,
        name: host.1.to_owned(),
        place,
        given,
        least,
        most,
        needed,
        verdict,
    }
}

fn bar_area(diameter: f64) -> f64 {
    std::f64::consts::PI * diameter * diameter / 4.0
}

/// The design strengths of the concrete and of the steel of a set, in Pa.
#[derive(Clone, Copy)]
pub(crate) struct Strengths {
    pub(crate) concrete: f64,
    pub(crate) characteristic: f64,
    pub(crate) steel: f64,
    yields: f64,
}

impl Strengths {
    pub(crate) fn of(snapshot: &Snapshot, host: &Object, set: Option<&Rebar>) -> Self {
        let characteristic = rebar::strength_of(snapshot, host);
        let yields = set
            .map_or(rebar::Grade::default(), |s| s.grade)
            .yield_strength();
        Self {
            concrete: characteristic / CONCRETE_FACTOR * 1.0e6,
            characteristic,
            steel: yields / STEEL_FACTOR * 1.0e6,
            yields,
        }
    }

    /// The least steel in tension of a section `b` wide with the bars `d` below its edge.
    fn least_in_tension(self, b: f64, d: f64) -> f64 {
        let part = 0.26 * rebar::tensile_strength(self.characteristic) / self.yields;
        part.max(0.0013) * b * d
    }

    /// The steel in tension a moment `m` needs in a section `b` wide with the bars `d` below its
    /// edge; and whether the concrete is too small for it.
    fn for_moment(self, m: f64, b: f64, d: f64) -> (f64, bool) {
        let part = m / (b * d * d * self.concrete);
        if part > MOST_MOMENT {
            return (m / (0.8 * d * self.steel), true);
        }
        let area = b * d * self.concrete / self.steel * (1.0 - (1.0 - 2.0 * part).sqrt());
        (area, false)
    }
}

pub(crate) type Sets = Vec<(Rebar, Arc<Object>)>;

/// The sets of bars of every element that holds some.
pub(crate) fn sets_of(snapshot: &Snapshot) -> BTreeMap<ObjectId, Sets> {
    let mut sets: BTreeMap<ObjectId, Sets> = BTreeMap::new();
    for object in spatial::objects(snapshot, REBAR) {
        if let Some(set) = Rebar::from_values(&object.values) {
            sets.entry(set.host).or_default().push((set, object));
        }
    }
    sets
}

/// Checks the bars of every concrete column and beam and of every element that holds a set.
/// `frame` gives the forces.
#[must_use]
pub fn check(snapshot: &Snapshot, frame: Option<&Solved>, options: &Options) -> Vec<Row> {
    let sets = sets_of(snapshot);
    let mut out = Vec::new();
    for key in [COLUMN, BEAM, FLOOR, WALL, FOUNDATION, STAIR] {
        for host in spatial::objects(snapshot, key) {
            let own = sets.get(&host.id).map_or(&[][..], Vec::as_slice);
            let name = types::text(&host.values, 0).unwrap_or_default();
            let host = (&*host, name);
            match key {
                COLUMN | BEAM => out.extend(member(snapshot, key, host, own, frame, options)),
                // Whether a slab, a wall or a footing is to be reinforced is not known from it.
                _ if own.is_empty() && !is_retaining(host.0) => {}
                FLOOR => out.extend(slab(snapshot, host, own)),
                STAIR => out.extend(stair(snapshot, host)),
                WALL => out.extend(wall(snapshot, host, own).into_iter().flatten()),
                _ => out.extend(footing(snapshot, host, own, options)),
            }
        }
    }
    out.sort_by(|a, b| a.verdict.cmp(&b.verdict).then(a.name.cmp(&b.name)));
    out
}

fn is_retaining(object: &Object) -> bool {
    Foundation::from_values(&object.values).is_some_and(|f| f.kind == FoundationKind::RetainingWall)
}

/// The section of the column or beam `host` when it is a rectangle or a circle of concrete.
pub(crate) fn concrete_section(snapshot: &Snapshot, key: &str, host: &Object) -> Option<Section> {
    let id = host.values.get(if key == COLUMN {
        types::column::SECTION
    } else {
        types::beam::SECTION
    });
    let Some(Some(arc_doc::Value::Reference(id))) = id else {
        return None;
    };
    let section = structural::section(snapshot, *id).filter(|s| {
        s.class == Material::Concrete && matches!(s.shape, Shape::Rect | Shape::Round)
    })?;
    // A member of another material than its section says is not concrete.
    let made_of = material::element_material(snapshot, key, host);
    (made_of == section.material || rebar::concrete_strength(&made_of).is_some()).then_some(section)
}

/// The rows of the column or beam `host`.
fn member(
    snapshot: &Snapshot,
    key: &str,
    host: (&Object, &str),
    sets: &[(Rebar, Arc<Object>)],
    frame: Option<&Solved>,
    options: &Options,
) -> Vec<Row> {
    let Some(section) = concrete_section(snapshot, key, host.0) else {
        return Vec::new();
    };
    let long: Vec<&Rebar> = sets
        .iter()
        .map(|(s, _)| s)
        .filter(|s| s.layout == BarLayout::Longitudinal)
        .collect();
    let strengths = Strengths::of(snapshot, host.0, long.first().copied());
    let forces: Vec<_> = frame.iter().flat_map(|f| f.along_of(host.0.id)).collect();
    let mut out = Vec::new();
    if key == COLUMN {
        out.push(column(host, &section, &long, strengths, &forces, options));
    } else {
        out.extend(beam(host, &section, &long, strengths, &forces));
    }
    let ties: Vec<&Rebar> = sets
        .iter()
        .map(|(s, _)| s)
        .filter(|s| s.layout == BarLayout::Ties)
        .collect();
    // Two legs of every tie, where they are farthest apart.
    let given: f64 = ties
        .iter()
        .map(|t| 2.0 * bar_area(t.diameter) / t.spacing)
        .sum();
    let own = Strengths::of(snapshot, host.0, ties.first().copied());
    let deep = 0.9 * section.depth;
    let shear = forces
        .iter()
        .map(|(s, _)| {
            s.shear[1]
                .abs()
                .max(if key == COLUMN { s.shear[0].abs() } else { 0.0 })
        })
        .fold(0.0, f64::max);
    let needed = (!forces.is_empty()).then(|| shear / (0.9 * deep * own.steel));
    // The struts at 45 degrees take what the concrete holds, less for a stronger one.
    let strut = 0.6 * (1.0 - own.characteristic / 250.0);
    let small = shear > section.width * 0.9 * deep * strut * own.concrete / 2.0;
    let least = if key == BEAM {
        0.08 * own.characteristic.sqrt() / own.yields * section.width
    } else {
        0.0
    };
    out.push(row(
        host,
        Place::Ties,
        given,
        (least, None),
        (needed, small),
    ));
    out
}

/// The spots of the bars of a set in its section, from the center, with the area of a bar.
fn spots(section: &Section, set: &Rebar) -> Vec<([f64; 2], f64)> {
    let half = |size: f64| size / 2.0 - set.cover - set.diameter / 2.0;
    let area = bar_area(set.diameter);
    rebar::spots(
        section.shape == Shape::Round,
        [half(section.width), half(section.depth)],
        [set.count_x, set.count_y],
    )
    .into_iter()
    .map(|p| (p, area))
    .collect()
}

/// The spots of all bars along a column, each with its area.
pub(crate) fn column_bars(section: &Section, sets: &[&Rebar]) -> Vec<([f64; 2], f64)> {
    sets.iter().flat_map(|s| spots(section, s)).collect()
}

fn column(
    host: (&Object, &str),
    section: &Section,
    sets: &[&Rebar],
    strengths: Strengths,
    forces: &[(&crate::frame::Station, f64)],
    options: &Options,
) -> Row {
    let area = section.properties().area;
    let bars = column_bars(section, sets);
    let given: f64 = bars.iter().map(|b| b.1).sum();
    let press = forces.iter().map(|(s, _)| -s.axial).fold(0.0, f64::max);
    let least = (options.column_least * area)
        .max(0.1 * press / strengths.steel)
        .max(0.002 * area);
    let used = forces
        .iter()
        .map(|(s, _)| {
            // Of the two bendings together the parts used add up, on the safe side.
            let parts = [0, 1].map(|k| {
                let most = moment_with(section, &bars, k, -s.axial, strengths);
                let moment = s.moment[k].abs();
                if moment < 1.0 && most > 0.0 {
                    0.0
                } else {
                    moment / most.max(1.0e-9)
                }
            });
            let alone = -s.axial / (area * strengths.concrete + given * strengths.steel);
            (parts[0] + parts[1]).max(alone)
        })
        .fold(0.0, f64::max);
    let needed = (!forces.is_empty() && given > 0.0).then(|| used.min(100.0) * given);
    let limits = (least, Some(MOST * area));
    row(host, Place::Column, given, limits, (needed, false))
}

/// The moment a column takes in the plane of its width (`axis` 0) or its depth (1) while the force
/// `axial` presses on it; 0 when that alone is too much.
pub(crate) fn moment_with(
    section: &Section,
    bars: &[([f64; 2], f64)],
    axis: usize,
    axial: f64,
    strengths: Strengths,
) -> f64 {
    let (deep, wide) = if axis == 0 {
        (section.width, section.depth)
    } else {
        (section.depth, section.width)
    };
    // A round section counts as the rectangle of its area as deep as the circle's nine tenths.
    let (deep, wide) = if section.shape == Shape::Round {
        let deep = 0.9 * section.width;
        (deep, section.properties().area / deep)
    } else {
        (deep, wide)
    };
    // The force and the moment with the edge of the pressed part `x` deep.
    let at = |x: f64| {
        let pressed = (0.8 * x).min(deep);
        let force = pressed * wide * strengths.concrete;
        let mut sum = (force, force * (deep - pressed) / 2.0);
        for (p, area) in bars {
            let strain = CRUSHED * (x - (deep / 2.0 - p[axis])) / x;
            let stress = (strain * STEEL_MODULUS * 1.0e6).clamp(-strengths.steel, strengths.steel);
            sum.0 += stress * area;
            sum.1 += stress * area * p[axis];
        }
        sum
    };
    let (mut low, mut high) = (deep * 1.0e-4, deep * 50.0);
    if at(low).0 > axial || at(high).0 < axial {
        return 0.0;
    }
    for _ in 0..60 {
        let middle = f64::midpoint(low, high);
        if at(middle).0 < axial {
            low = middle;
        } else {
            high = middle;
        }
    }
    at(high).1.max(0.0)
}

/// The steel at the underside and at the top of a beam, and the depth of its bars.
pub(crate) fn halves(section: &Section, sets: &[&Rebar]) -> ([f64; 2], f64) {
    // The bars of the lower and of the upper half count as those of the underside and the top.
    let mut given = [0.0_f64; 2];
    let mut d = section.depth * 0.9;
    for set in sets {
        d = section.depth - set.cover - set.diameter / 2.0;
        for (p, one) in spots(section, set) {
            if p[1] < -section.depth * 0.25 {
                given[0] += one;
            } else if p[1] > section.depth * 0.25 {
                given[1] += one;
            }
        }
    }
    (given, d)
}

fn beam(
    host: (&Object, &str),
    section: &Section,
    sets: &[&Rebar],
    strengths: Strengths,
    forces: &[(&crate::frame::Station, f64)],
) -> [Row; 2] {
    let area = section.properties().area;
    let (given, d) = halves(section, sets);
    let least = strengths.least_in_tension(section.width, d);
    // A moment that sags pulls at the underside.
    let mut largest = [0.0_f64; 2];
    for (s, sense) in forces {
        let sag = s.moment[1] * sense;
        largest[0] = largest[0].max(sag);
        largest[1] = largest[1].max(-sag);
    }
    [(Place::Bottom, 0), (Place::Top, 1)].map(|(place, k)| {
        let (needed, small) = strengths.for_moment(largest[k], section.width, d);
        let needs = if forces.is_empty() {
            (None, false)
        } else {
            (Some(needed), small)
        };
        // The bars at the top hold the ties; the least is for the side the loads pull at.
        let least = if k == 0 || largest[1] > 0.0 {
            least
        } else {
            0.0
        };
        row(host, place, given[k], (least, Some(MOST * area)), needs)
    })
}

/// The steel of the meshes among `sets` for a meter, at `faces`.
pub(crate) fn mesh(sets: &[(Rebar, Arc<Object>)], faces: &[MeshFace]) -> f64 {
    sets.iter()
        .filter(|(s, _)| s.layout == BarLayout::Mesh && faces.contains(&s.face))
        .map(|(s, _)| bar_area(s.diameter) / s.spacing)
        .sum()
}

fn slab(snapshot: &Snapshot, host: (&Object, &str), sets: &[(Rebar, Arc<Object>)]) -> Option<Row> {
    let floor = crate::floor::Derived::of(snapshot, host.0)?;
    let first = &sets.first()?.0;
    let d = floor.floor.thickness - first.cover - first.diameter * 1.5;
    let strengths = Strengths::of(snapshot, host.0, Some(first));
    let least = strengths.least_in_tension(1.0, d.max(0.0));
    let given = mesh(sets, &[MeshFace::First]);
    let most = Some(MOST * floor.floor.thickness);
    Some(row(host, Place::Mesh, given, (least, most), (None, false)))
}

/// The bars at the underside of a cast stair, for a meter of its width.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slab {
    /// The steel that is there, in square meters.
    pub given: f64,
    /// What the moment needs.
    pub needed: f64,
    /// The least.
    pub least: f64,
    /// The depth of the bars below the roots of the steps, in meters.
    pub depth: f64,
    /// Whether the slab is too thin for the moment.
    pub small: bool,
}

/// The bars of the stair `host` with a slab of `waist` for the moment `moment` on a meter.
pub(crate) fn stair_slab(snapshot: &Snapshot, host: &Object, waist: f64, moment: f64) -> Slab {
    let sets: Sets = spatial::objects(snapshot, REBAR)
        .into_iter()
        .filter_map(|o| Some((Rebar::from_values(&o.values)?, o)))
        .filter(|(s, _)| s.host == host.id && s.face == MeshFace::First)
        .collect();
    let first = sets.first().map(|s| &s.0);
    let depth = (waist - first.map_or(0.035, |s| s.cover + s.diameter / 2.0)).max(0.01);
    let strengths = Strengths::of(snapshot, host, first);
    let (needed, small) = strengths.for_moment(moment, 1.0, depth);
    Slab {
        given: mesh(&sets, &[MeshFace::First]),
        needed,
        least: strengths.least_in_tension(1.0, depth),
        depth,
        small,
    }
}

fn stair(snapshot: &Snapshot, host: (&Object, &str)) -> Option<Row> {
    let load = crate::stair_check::Load::default();
    let slab = crate::stair_check::check(snapshot, host.0, &load)?.slab?;
    let needed = (Some(slab.needed), slab.small);
    Some(row(
        host,
        Place::Mesh,
        slab.given,
        (slab.least, None),
        needed,
    ))
}

fn wall(
    snapshot: &Snapshot,
    host: (&Object, &str),
    sets: &[(Rebar, Arc<Object>)],
) -> Option<[Row; 2]> {
    let wall = crate::wall::Wall::of(snapshot, host.0)?;
    let given = mesh(sets, &[MeshFace::First, MeshFace::Second]);
    let upright = 0.002 * wall.thickness;
    let level = (0.25 * given).max(0.001 * wall.thickness);
    let most = Some(MOST * wall.thickness);
    Some([
        row(host, Place::Upright, given, (upright, most), (None, false)),
        row(host, Place::Level, given, (level, None), (None, false)),
    ])
}

fn footing(
    snapshot: &Snapshot,
    host: (&Object, &str),
    sets: &[(Rebar, Arc<Object>)],
    options: &Options,
) -> Vec<Row> {
    let Some(f) = Foundation::from_values(&host.0.values) else {
        return Vec::new();
    };
    let first = sets.first().map(|s| &s.0);
    let strengths = Strengths::of(snapshot, host.0, first);
    let inset = first.map_or(0.05, |s| s.cover + s.diameter * 1.5);
    let least = strengths.least_in_tension(1.0, (f.thickness - inset).max(0.0));
    let given = mesh(sets, &[MeshFace::First]);
    let mut out = vec![row(host, Place::Mesh, given, (least, None), (None, false))];
    if f.kind == FoundationKind::RetainingWall {
        let d = (f.stem_bottom - inset).max(0.01);
        let given = mesh(sets, &[MeshFace::StemBack]);
        // The pressure of the ground is multiplied by 1.35, the load on it by 1.5.
        let (soil, k) = (&options.soil, active(options.soil.friction));
        let moment = 1.35 * k * soil.weight * f.length.powi(3) / 6.0
            + 1.5 * k * soil.surcharge * f.length.powi(2) / 2.0;
        let (needed, small) = strengths.for_moment(moment, 1.0, d);
        let least = strengths.least_in_tension(1.0, d);
        out.push(row(
            host,
            Place::Stem,
            given,
            (least, None),
            (Some(needed), small),
        ));
    }
    out
}

/// The pressure of ground at rest behind a wall that gives a little, as a part of its weight.
fn active(friction: f64) -> f64 {
    let t = (std::f64::consts::FRAC_PI_4 - friction / 2.0).tan();
    t * t
}

/// How safe a retaining wall stands, for a meter of its length.
#[derive(Debug, Clone, PartialEq)]
pub struct Stand {
    /// The wall.
    pub wall: ObjectId,
    /// Its name.
    pub name: String,
    /// The safety against tipping over the front edge of the base.
    pub tipping: f64,
    /// The safety against sliding, without the ground in front.
    pub sliding: f64,
    /// The pressure under the base, for a square meter.
    pub pressure: f64,
    /// How far the weight stands from the middle of the base, toward the front.
    pub off_center: f64,
    /// The width of the base.
    pub width: f64,
    /// Whether all of it holds.
    pub stands: bool,
}

/// The stand of the retaining wall `wall` with the data `f` in `soil`; `None` for another
/// foundation.
#[must_use]
pub fn stand(wall: ObjectId, f: &Foundation, soil: &Soil) -> Option<Stand> {
    if f.kind != FoundationKind::RetainingWall {
        return None;
    }
    let (b, t, h) = (f.width, f.thickness, f.length);
    // The weights with their distances from the front edge. The front of the stem is upright.
    let thin = f.stem_top.min(f.stem_bottom);
    let wedge = f.stem_bottom - thin;
    let heel = (b - f.toe - f.stem_bottom).max(0.0);
    let parts = [
        (b * t * CONCRETE_WEIGHT, b / 2.0),
        (thin * h * CONCRETE_WEIGHT, f.toe + thin / 2.0),
        (
            wedge * h / 2.0 * CONCRETE_WEIGHT,
            f.toe + thin + wedge / 3.0,
        ),
        // The ground on the slope of the back and on the heel.
        (
            wedge * h / 2.0 * soil.weight,
            f.toe + thin + wedge * 2.0 / 3.0,
        ),
        (heel * h * soil.weight, b - heel / 2.0),
    ];
    let weight: f64 = parts.iter().map(|p| p.0).sum();
    let held: f64 = parts.iter().map(|p| p.0 * p.1).sum();
    let (k, tall) = (active(soil.friction), h + t);
    let earth = k * soil.weight * tall * tall / 2.0;
    let load = k * soil.surcharge * tall;
    let (push, turning) = (earth + load, earth * tall / 3.0 + load * tall / 2.0);
    let from_front = (held - turning) / weight;
    // The load on the heel helps to stand but presses on the ground.
    let on_heel = heel * soil.surcharge;
    let pressed = weight + on_heel;
    let middle = (held + on_heel * (b - heel / 2.0) - turning) / pressed;
    let pressure = if middle > 0.0 {
        pressed / (2.0 * middle.min(b - middle)).max(1.0e-3)
    } else {
        f64::INFINITY
    };
    let ratio = |over: f64, under: f64| {
        if under > 0.0 {
            over / under
        } else {
            f64::INFINITY
        }
    };
    let (tipping, sliding) = (
        ratio(held, turning),
        ratio(weight * soil.base_friction, push),
    );
    Some(Stand {
        wall,
        name: String::new(),
        tipping,
        sliding,
        pressure,
        off_center: b / 2.0 - from_front,
        width: b,
        stands: tipping >= soil.safety && sliding >= soil.safety && pressure <= soil.bearing,
    })
}

/// The stands of all retaining walls, those that do not hold first.
#[must_use]
pub fn stands(snapshot: &Snapshot, soil: &Soil) -> Vec<Stand> {
    let mut out: Vec<Stand> = spatial::objects(snapshot, FOUNDATION)
        .iter()
        .filter_map(|o| {
            let f = Foundation::from_values(&o.values)?;
            Some(Stand {
                name: types::text(&o.values, 0).unwrap_or_default().to_owned(),
                ..stand(o.id, &f, soil)?
            })
        })
        .collect();
    out.sort_by(|a, b| a.stands.cmp(&b.stands).then(a.name.cmp(&b.name)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, part: f64) {
        assert!((a - b).abs() <= b.abs() * part, "{a} != {b}");
    }

    #[test]
    fn a_moment_and_a_wall_give_what_a_hand_calculation_gives() {
        // C25, B420: b 30, d 46 cm, 100 kNm. K = 0.0945, z = 0.437 m, As = 6.26 cm2.
        let s = Strengths {
            concrete: 25.0e6 / 1.5,
            characteristic: 25.0,
            steel: 420.0e6 / 1.15,
            yields: 420.0,
        };
        let (area, small) = s.for_moment(100.0e3, 0.3, 0.46);
        assert!(!small);
        close(area, 6.26e-4, 0.01);
        assert!(s.for_moment(400.0e3, 0.3, 0.46).1);
        // The base 3 m wide and 0.4 m thick, the stem 0.3 m thick and 3 m high, toe 0.7 m.
        let f = Foundation {
            kind: FoundationKind::RetainingWall,
            width: 3.0,
            thickness: 0.4,
            length: 3.0,
            stem_top: 0.3,
            stem_bottom: 0.3,
            toe: 0.7,
            ..Foundation::default()
        };
        let soil = Soil {
            surcharge: 0.0,
            ..Soil::default()
        };
        let id: ObjectId = "016f5e66-e800-7113-9710-bab11d8c2704".parse().unwrap();
        let stand = stand(id, &f, &soil).unwrap();
        // 30 + 22.5 + 108 kN; 45 + 19.1 + 216 kNm; the push 34.7 kN at 1.13 m.
        close(stand.tipping, 280.1 / 39.3, 0.01);
        close(stand.sliding, 80.25 / 34.68, 0.01);
        assert!(stand.off_center.abs() < 0.01, "{}", stand.off_center);
        assert!(stand.stands);
        let steep = Soil {
            friction: 0.2,
            base_friction: 0.3,
            ..soil
        };
        assert!(!super::stand(id, &f, &steep).unwrap().stands);
    }

    #[test]
    fn a_column_takes_more_bending_under_some_pressure_and_none_under_too_much() {
        let section = Section::rectangle("40x40", 0.4, 0.4);
        let s = Strengths {
            concrete: 25.0e6 / 1.5,
            characteristic: 25.0,
            steel: 420.0e6 / 1.15,
            yields: 420.0,
        };
        let a = bar_area(0.02);
        let bars: Vec<([f64; 2], f64)> =
            [[-0.15, -0.15], [0.15, -0.15], [0.15, 0.15], [-0.15, 0.15]]
                .into_iter()
                .map(|p| (p, a))
                .collect();
        let bare = moment_with(&section, &bars, 1, 0.0, s);
        // The two bars in tension 35 cm deep, less half of the 3.4 cm of concrete they press.
        close(bare, 2.0 * a * s.steel * 0.333, 0.02);
        let pressed = moment_with(&section, &bars, 1, 800.0e3, s);
        assert!(pressed > bare * 1.5, "{pressed} {bare}");
        assert!(moment_with(&section, &bars, 1, 4.0e6, s).abs() < 1.0);
    }
}
