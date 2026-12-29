//! Reinforcement: one record per set of like bars in a column, beam, floor, wall or
//! stair. The bars are
//! derived from the host each time, so they follow a resized or moved host and leave with it.
//! [`positions`] gathers equal bars of all sets into the lines of a bending schedule.

use arc_base::ObjectId;
use arc_base::math::{Point3, Vector3};
use arc_doc::{FieldDecl, Object, OnDelete, Snapshot, TypeKey, Value, ValueType};

use crate::profile::{Material, Section, Shape};
use crate::structural::{self, Body, LateralJustification, VerticalJustification};
use crate::types::{
    self, BEAM, COLUMN, FLOOR, FOUNDATION, STAIR, WALL, coded_field, length_field, name_field,
    pinned_field, real, rebar as f, reference_to,
};

/// The range of a bar diameter, in meters.
pub const DIAMETER_RANGE: (f64, f64) = (0.006, 0.05);
/// The range of the concrete cover, in meters.
pub const COVER_RANGE: (f64, f64) = (0.01, 0.2);
/// The range of a bar spacing, in meters.
pub const SPACING_RANGE: (f64, f64) = (0.05, 1.0);
/// The range of the length of a confinement zone, in meters.
pub const END_LENGTH_RANGE: (f64, f64) = (0.0, 10.0);
/// The range of the length of a bent leg, in meters.
pub const HOOK_LENGTH_RANGE: (f64, f64) = (0.04, 3.0);
/// The range of the length bars run past their host, in meters.
pub const EXTENSION_RANGE: (f64, f64) = (0.0, 5.0);
/// The range of the length bars are delivered in, in meters.
pub const STOCK_RANGE: (f64, f64) = (2.0, 30.0);
/// The length bars are delivered in when a set names none, in meters.
pub const STOCK_LENGTH: f64 = 12.0;
/// The range of a lap, in meters.
pub const LAP_RANGE: (f64, f64) = (0.1, 5.0);
/// The step in which a curved bar is drawn, in radians.
const CURVE_STEP: f64 = 0.1;
/// The most longitudinal bars on one face.
pub const MAX_PER_FACE: i64 = 12;
/// The bars a set stays under: one that reaches this is refused, as bars would be missing.
pub const MAX_BARS: usize = 5000;
/// The density of reinforcing steel, in kilograms per cubic meter.
pub const DENSITY: f64 = 7850.0;

coded! {
    /// How the bars of a set are laid out.
    BarLayout {
        /// Bars along a column or beam.
        #[default]
        Longitudinal = 0, "longitudinal";
        /// Closed ties around a column or beam.
        Ties = 1, "ties";
        /// Two crossing layers in a floor, wall, foundation or stair.
        Mesh = 2, "mesh";
    }
}

coded! {
    /// The face of a floor, wall, foundation or stair a mesh lies at.
    MeshFace {
        /// The bottom of a floor or foundation, the first face of a wall.
        #[default]
        First = 0, "first_face";
        /// The top of a floor or foundation, the other face of a wall.
        Second = 1, "second_face";
        /// The front of the stem of a retaining wall.
        StemFront = 2, "stem_front";
        /// The back of the stem of a retaining wall, toward the ground it holds.
        StemBack = 3, "stem_back";
    }
}

coded! {
    /// The steel grade.
    Grade {
        /// B420C.
        #[default]
        B420c = 0, "b420c";
        /// B500B.
        B500b = 1, "b500b";
        /// B500C.
        B500c = 2, "b500c";
    }
}

coded! {
    /// The bend at an end of a bar, toward the inside of its host.
    Hook {
        /// The bar ends straight.
        #[default]
        None = 0, "no_hook";
        /// A leg square to the bar.
        Right = 1, "hook_90";
        /// A leg that leans back over the bar.
        Acute = 2, "hook_135";
        /// A half circle with a leg along the bar.
        Half = 3, "hook_180";
    }
}

impl Grade {
    /// The characteristic yield strength, in MPa.
    #[must_use]
    pub const fn yield_strength(self) -> f64 {
        match self {
            Self::B420c => 420.0,
            Self::B500b | Self::B500c => 500.0,
        }
    }
}

/// The cylinder strength of concrete whose material names none, in MPa.
pub const USUAL_CONCRETE: f64 = 25.0;

/// The cylinder strength in MPa that the name of a material tells: the number behind the letter
/// C, as in `C30/37` or `Beton C25`. `None` for a name without a class between C8 and C100.
#[must_use]
pub fn concrete_strength(name: &str) -> Option<f64> {
    name.split(|c: char| !(c.is_ascii_alphanumeric() || c == '/'))
        .filter_map(|word| word.strip_prefix(['C', 'c']))
        .filter_map(|rest| rest.split('/').next()?.parse::<f64>().ok())
        .find(|v| (8.0..=100.0).contains(v))
}

/// The cylinder strength in MPa of the concrete of the element `host`; that of [`USUAL_CONCRETE`]
/// when its material names no class.
#[must_use]
pub fn strength_of(snapshot: &Snapshot, host: &Object) -> f64 {
    let key = crate::spatial::type_of(snapshot, host.id).unwrap_or_default();
    let own = concrete_strength(&crate::material::element_material(snapshot, &key, host));
    let layered = || {
        let (_, of_type) = crate::element_type::type_of_object(snapshot, host)?;
        crate::element_type::Layers::from_values(&of_type.values)?
            .layers
            .iter()
            .find_map(|l| concrete_strength(&l.material))
    };
    own.or_else(layered).unwrap_or(USUAL_CONCRETE)
}

/// The mean tensile strength in MPa of concrete of the cylinder strength `f`, EN 1992-1-1, table
/// 3.1.
#[must_use]
pub fn tensile_strength(f: f64) -> f64 {
    if f <= 50.0 {
        0.3 * f.powf(2.0 / 3.0)
    } else {
        2.12 * (1.0 + (f + 8.0) / 10.0).ln()
    }
}

/// The authored data of a set, lengths in meters.
#[derive(Debug, Clone, PartialEq)]
pub struct Rebar {
    /// The column, beam, floor, wall, foundation or stair the bars are in.
    pub host: ObjectId,
    /// The layout.
    pub layout: BarLayout,
    /// The bar diameter.
    pub diameter: f64,
    /// The concrete cover to the surface of these bars.
    pub cover: f64,
    /// The spacing of ties and mesh bars.
    pub spacing: f64,
    /// The tie spacing in the confinement zones.
    pub end_spacing: f64,
    /// The length of the confinement zone at each end; 0 for none.
    pub end_length: f64,
    /// Longitudinal bars on the faces along the width.
    pub count_x: i64,
    /// Longitudinal bars on the faces along the depth, corners included.
    pub count_y: i64,
    /// The steel grade.
    pub grade: Grade,
    /// The face of a mesh.
    pub face: MeshFace,
    /// The bends at the start and at the end of longitudinal and mesh bars.
    pub hooks: [Hook; 2],
    /// The length of the bent leg; `None` takes it from the diameter.
    pub hook_length: Option<f64>,
    /// How far longitudinal bars run past the top of a column or the end of a beam.
    pub extension: f64,
    /// Whether the ties are one winding bar.
    pub spiral: bool,
    /// The length bars are delivered in: longer ones are made of pieces; `None` for 12 m.
    pub stock_length: Option<f64>,
    /// How far two pieces overlap; `None` takes it from the diameter and the grade.
    pub lap_length: Option<f64>,
}

/// One derived bar: its center line and its cut length with hooks and bends.
#[derive(Debug, Clone)]
pub struct Bar {
    /// The corners of the center line.
    pub path: Vec<Point3>,
    /// The cut length.
    pub length: f64,
    /// Its shape as a bending schedule gives it.
    pub bend: Bend,
}

/// The shape of a bar as a bending schedule gives it: a shape code and its outer dimensions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bend {
    /// The shape code of BS 8666; `99` for a shape without one.
    pub code: &'static str,
    /// The outer dimensions a, b and c in meters, in the order the bar is bent.
    pub sizes: [Option<f64>; 3],
}

/// The sides of the polygon a circular tie is drawn as.
const ROUND_SIDES: usize = 16;

/// The straight length after the bend of a tie.
fn tie_leg(diameter: f64) -> f64 {
    (10.0 * diameter).max(0.075)
}

fn within(v: f64, (lo, hi): (f64, f64)) -> bool {
    v.is_finite() && v >= lo && v <= hi
}

impl Rebar {
    /// A set of `layout` in `host` with common sizes.
    #[must_use]
    pub fn new(host: ObjectId, layout: BarLayout) -> Self {
        Self {
            host,
            layout,
            diameter: if layout == BarLayout::Ties {
                0.008
            } else {
                0.016
            },
            cover: 0.03,
            spacing: 0.2,
            end_spacing: 0.1,
            end_length: 0.6,
            count_x: 3,
            count_y: 3,
            grade: Grade::default(),
            face: MeshFace::default(),
            hooks: [Hook::None; 2],
            hook_length: None,
            extension: 0.0,
            spiral: false,
            stock_length: None,
            lap_length: None,
        }
    }

    /// The set of a record's field values.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        let Some(Some(Value::Reference(host))) = values.get(f::HOST) else {
            return None;
        };
        let m = |at, or| types::meters(values, at).unwrap_or(or);
        let n = |at| match values.get(at) {
            Some(Some(Value::I64(n))) => *n,
            _ => 3,
        };
        Some(Self {
            host: *host,
            layout: BarLayout::of_field(values, f::LAYOUT),
            diameter: m(f::DIAMETER, 0.016),
            cover: m(f::COVER, 0.03),
            spacing: m(f::SPACING, 0.2),
            end_spacing: m(f::END_SPACING, 0.1),
            end_length: m(f::END_LENGTH, 0.0),
            count_x: n(f::COUNT_X),
            count_y: n(f::COUNT_Y),
            grade: Grade::of_field(values, f::GRADE),
            face: MeshFace::of_field(values, f::FACE),
            hooks: [f::START_HOOK, f::END_HOOK].map(|at| Hook::of_field(values, at)),
            hook_length: types::meters(values, f::HOOK_LENGTH),
            extension: m(f::EXTENSION, 0.0),
            spiral: values.get(f::SPIRAL) == Some(&Some(Value::Bool(true))),
            stock_length: types::meters(values, f::STOCK_LENGTH),
            lap_length: types::meters(values, f::LAP_LENGTH),
        })
    }

    /// The field values of a record of this set named `name`.
    #[must_use]
    pub fn values(&self, name: &str) -> Vec<Option<Value>> {
        let l = |v| Some(types::length(v));
        let hook = |h: Hook| (h != Hook::None).then(|| Value::Enum(h.code()));
        let mut out = vec![
            Some(Value::String(name.to_owned())),
            Some(Value::Reference(self.host)),
            Some(Value::Enum(self.layout.code())),
            l(self.diameter),
            l(self.cover),
            l(self.spacing),
            l(self.end_spacing),
            l(self.end_length),
            Some(Value::I64(self.count_x)),
            Some(Value::I64(self.count_y)),
            Some(Value::Enum(self.grade.code())),
            Some(Value::Enum(self.face.code())),
        ];
        // The pinned flag and the fields every element has stay as they are for a new record.
        out.resize(f::START_HOOK, None);
        out.extend([
            hook(self.hooks[0]),
            hook(self.hooks[1]),
            self.hook_length.map(types::length),
            (self.extension > 0.0).then(|| types::length(self.extension)),
            self.spiral.then_some(Value::Bool(true)),
            self.stock_length.map(types::length),
            self.lap_length.map(types::length),
        ]);
        out
    }

    /// How far two bars overlap where one carries on the other: the lap of the set, else one and a
    /// half times the anchorage length of a ribbed bar with good bond in concrete of the cylinder
    /// strength `concrete` (MPa), as in EN 1992-1-1, 8.4 and 8.7, with all bars lapped at one
    /// place; in whole centimeters.
    #[must_use]
    pub fn lap(&self, concrete: f64) -> f64 {
        self.lap_length.unwrap_or_else(|| {
            // The design bond strength is 2.25 times the design tensile strength, which counts up
            // to C60; thicker bars than 32 mm hold less.
            let bond = 2.25 * 0.7 * tensile_strength(concrete.min(60.0)) / 1.5;
            let thick = ((132.0 - self.diameter * 1000.0) / 100.0).min(1.0);
            let anchorage =
                self.diameter / 4.0 * (self.grade.yield_strength() / 1.15) / (bond * thick);
            let least = (15.0 * self.diameter).max(0.2);
            ((1.5 * anchorage).max(least) * 100.0 - 1.0e-6).ceil() / 100.0
        })
    }

    /// The stretches a bar of the length `straight` between bends that take `ends` is made of;
    /// the pieces of a `flipped` bar are counted from its end, so that laps do not line up.
    fn pieces(&self, straight: f64, ends: [f64; 2], flipped: bool) -> Vec<[f64; 2]> {
        let stock = self.stock_length.unwrap_or(STOCK_LENGTH);
        // `bars` has set the lap by the concrete of the host.
        let lap = self.lap(USUAL_CONCRETE);
        let [first, last] = if flipped { [ends[1], ends[0]] } else { ends };
        let mut out = Vec::new();
        let (mut from, mut room) = (0.0, stock - first);
        // A piece that holds little more than its lap would not end.
        while from + room < straight + last - 1.0e-6 && room > 1.5 * lap && out.len() < MAX_BARS {
            let to = (from + room).min(straight);
            out.push([from, to]);
            from = to - lap;
            room = stock;
        }
        out.push([from, straight]);
        if flipped {
            for p in &mut out {
                *p = [straight - p[1], straight - p[0]];
            }
        }
        out
    }

    /// The bars along `line`, which has a radius when it is curved, with the bends of the set at
    /// its ends: one, or the pieces of a longer one than bars are delivered in.
    fn laid(&self, line: &[Point3], curve: Option<f64>, bends: &Bends, flipped: bool) -> Vec<Bar> {
        let straight: f64 = line.windows(2).map(|w| (w[1] - w[0]).norm()).sum();
        let extra = [0, 1].map(|k| self.extra(self.hooks[k], self.leg(self.hooks[k], bends.room)));
        let pieces = self.pieces(straight, extra, flipped);
        if pieces.len() == 1 {
            return vec![self.bent(line, curve, self.hooks, bends)];
        }
        pieces
            .into_iter()
            .map(|[a, b]| {
                let ends = [a <= 1.0e-9, b >= straight - 1.0e-9];
                let hooks = [0, 1].map(|k| if ends[k] { self.hooks[k] } else { Hook::None });
                self.bent(&stretch(line, a, b), curve, hooks, bends)
            })
            .collect()
    }

    /// What a bend adds to the length of the straight part: a square or acute one saves two
    /// diameters, a half circle is its arc.
    fn extra(&self, hook: Hook, leg: f64) -> f64 {
        let turn = 5.0 * self.diameter;
        match hook {
            Hook::None => 0.0,
            Hook::Right | Hook::Acute => leg - 2.0 * self.diameter,
            Hook::Half => leg + std::f64::consts::PI * turn / 2.0 - turn,
        }
    }

    /// The length of the bent leg of `hook`, at most `room`.
    fn leg(&self, hook: Hook, room: f64) -> f64 {
        let usual = match hook {
            Hook::None => return 0.0,
            Hook::Right => 12.0 * self.diameter,
            Hook::Acute => 10.0 * self.diameter,
            Hook::Half => (4.0 * self.diameter).max(0.06),
        };
        let leg = self.hook_length.unwrap_or(usual);
        // Only a square leg reaches across the host.
        if hook == Hook::Right {
            leg.min(room)
        } else {
            leg
        }
    }

    /// The bar along `line` with `hooks` at its ends.
    fn bent(&self, line: &[Point3], curve: Option<f64>, hooks: [Hook; 2], bends: &Bends) -> Bar {
        let d = self.diameter;
        let straight: f64 = line.windows(2).map(|w| (w[1] - w[0]).norm()).sum();
        let unit = |v: Vector3| v / v.norm().max(f64::MIN_POSITIVE);
        // The inside of a half circle is four diameters wide.
        let turn = 5.0 * d;
        let legs = hooks.map(|h| self.leg(h, bends.room));
        let bend = |hook: Hook, leg: f64, at: Point3, back: Vector3, inward: Vector3| match hook {
            Hook::None => Vec::new(),
            Hook::Right => vec![at + inward * leg],
            Hook::Acute => {
                vec![at + (inward + back) * (leg * std::f64::consts::FRAC_1_SQRT_2)]
            }
            Hook::Half => vec![at + inward * turn, at + inward * turn + back * leg],
        };
        let mut path = Vec::with_capacity(line.len() + 4);
        if let [a, next, ..] = line {
            path.extend(bend(hooks[0], legs[0], *a, unit(next - a), bends.inward[0]));
            path.reverse();
        }
        path.extend_from_slice(line);
        if let [.., before, b] = line {
            path.extend(bend(
                hooks[1],
                legs[1],
                *b,
                unit(before - b),
                bends.inward[1],
            ));
        }
        let length = straight + self.extra(hooks[0], legs[0]) + self.extra(hooks[1], legs[1]);
        // The outside of the bar at a bent end.
        let half = |h: Hook| if h == Hook::None { 0.0 } else { d / 2.0 };
        let long = straight + half(hooks[0]) + half(hooks[1]);
        let one = legs[0].max(legs[1]) + d / 2.0;
        let (code, sizes) = match hooks {
            [Hook::None, Hook::None] if curve.is_some() => ("67", [Some(long), curve, None]),
            _ if curve.is_some() => ("99", [Some(long), curve, Some(legs[0].max(legs[1]))]),
            [Hook::None, Hook::None] => ("00", [Some(long), None, None]),
            [Hook::Right, Hook::None] | [Hook::None, Hook::Right] => {
                ("11", [Some(one), Some(long), None])
            }
            [Hook::Right, Hook::Right] => (
                "21",
                [Some(legs[0] + d / 2.0), Some(long), Some(legs[1] + d / 2.0)],
            ),
            [Hook::Half, Hook::None] | [Hook::None, Hook::Half] => (
                "13",
                [Some(long), Some(turn + d), Some(legs[0].max(legs[1]))],
            ),
            [first, second] => (
                "99",
                [
                    (first != Hook::None).then_some(legs[0]),
                    Some(long),
                    (second != Hook::None).then_some(legs[1]),
                ],
            ),
        };
        Bar {
            path,
            length,
            bend: Bend { code, sizes },
        }
    }

    /// Whether every size is in its range.
    #[must_use]
    pub fn sizes_ok(&self) -> bool {
        within(self.diameter, DIAMETER_RANGE)
            && within(self.cover, COVER_RANGE)
            && within(self.spacing, SPACING_RANGE)
            && within(self.end_spacing, SPACING_RANGE)
            && within(self.end_length, END_LENGTH_RANGE)
            && within(self.extension, EXTENSION_RANGE)
            && self
                .hook_length
                .is_none_or(|l| within(l, HOOK_LENGTH_RANGE))
            && self.stock_length.is_none_or(|l| within(l, STOCK_RANGE))
            && self.lap_length.is_none_or(|l| within(l, LAP_RANGE))
            && (2..=MAX_PER_FACE).contains(&self.count_x)
            && (2..=MAX_PER_FACE).contains(&self.count_y)
    }
}

/// Where the bends at the ends of a bar go: toward the inside at each end, with `room` meters to
/// the far cover.
struct Bends {
    inward: [Vector3; 2],
    room: f64,
}

impl Bends {
    /// The same direction at both ends.
    fn to(inward: Vector3, room: f64) -> Self {
        Self {
            inward: [inward; 2],
            room: room.max(0.0),
        }
    }
}

/// The part of `line` from `from` to `to` meters along it.
fn stretch(line: &[Point3], from: f64, to: f64) -> Vec<Point3> {
    let mut out = Vec::new();
    let mut at = 0.0;
    for pair in line.windows(2) {
        let &[a, b] = pair else { continue };
        let length = (b - a).norm();
        let (low, high) = (from.max(at), to.min(at + length));
        if high - low > 1.0e-9 {
            let point = |s: f64| a + (b - a) * ((s - at) / length);
            if out.is_empty() {
                out.push(point(low));
            }
            out.push(point(high));
        }
        at += length;
    }
    out
}

/// `n` positions from `-half` to `half`.
#[allow(clippy::cast_precision_loss, reason = "at most twelve bars")]
fn across(half: f64, n: i64) -> impl Iterator<Item = f64> {
    (0..n).map(move |k| -half + 2.0 * half * k as f64 / (n - 1) as f64)
}

/// The stations of the ties on an axis of `length`, closer in the end zones.
fn stations(d: &Rebar, length: f64) -> Vec<f64> {
    let (first, last) = (d.cover, length - d.cover);
    let zone = d.end_length.min((last - first) / 2.0);
    let mut out = Vec::new();
    let mut s = first;
    while s <= last + 1.0e-9 && out.len() < MAX_BARS {
        out.push(s);
        let confined = s < first + zone - 1.0e-9 || s >= last - zone - 1.0e-9;
        s += if confined { d.end_spacing } else { d.spacing };
    }
    if out.last().is_some_and(|s| last - s > 1.0e-3) {
        out.push(last);
    }
    out
}

/// The bars of a column or beam.
fn cage(snapshot: &Snapshot, d: &Rebar, host: &Object) -> Vec<Bar> {
    let Some(body) = structural::body(snapshot, host) else {
        return Vec::new();
    };
    let s = &body.section;
    if !matches!(s.shape, Shape::Rect | Shape::Round) || s.class != Material::Concrete {
        return Vec::new();
    }
    let round = s.shape == Shape::Round;
    let (from, to, u) = body.frame;
    // The axis: straight, or the points of a beam on an arc or with kinks.
    let beam = structural::Beam::from_values(&host.values).filter(|_| body.path.len() > 2);
    let axis: Vec<Point3> = if beam.is_some() {
        body.path.clone()
    } else {
        vec![from, to]
    };
    let length: f64 = axis.windows(2).map(|p| (p[1] - p[0]).norm()).sum();
    let ways: Vec<[Vector3; 3]> = axis
        .windows(2)
        .map(|p| {
            let w = (p[1] - p[0]) / (p[1] - p[0]).norm().max(f64::MIN_POSITIVE);
            let u = beam
                .as_ref()
                .map_or(u, |b| structural::section_axes(w, b.rotation)[0]);
            [u, w.cross(&u), w]
        })
        .collect();
    let Some(&[u, v, _]) = ways.first() else {
        return Vec::new();
    };
    let half = |size: f64| size / 2.0 - d.cover - d.diameter / 2.0;
    let hu = half(s.width);
    let hv = if round { hu } else { half(s.depth) };
    if hu <= 0.0 || hv <= 0.0 || length <= 2.0 * d.cover {
        return Vec::new();
    }
    // The point `(x, y)` of the section `z` along the axis, square to its part of the axis.
    let at = |x: f64, y: f64, z: f64| {
        let (mut k, mut rest) = (0, z);
        while k + 1 < ways.len() && rest > (axis[k + 1] - axis[k]).norm() {
            rest -= (axis[k + 1] - axis[k]).norm();
            k += 1;
        }
        let [u, v, w] = ways[k];
        axis[k] + u * x + v * y + w * rest
    };
    // Where the line through `(x, y)` of the section turns, in the planes that halve the corners.
    let turns = |x: f64, y: f64| -> Vec<Point3> {
        ways.windows(2)
            .zip(axis.iter().skip(1))
            .map(|(pair, corner)| {
                let ([u, v, w], n) = (pair[0], pair[0][2] + pair[1][2]);
                let d = u * x + v * y;
                corner + d - w * (d.dot(&n) / w.dot(&n))
            })
            .collect()
    };
    // The radius of a beam on an arc.
    let radius = beam
        .as_ref()
        .filter(|b| b.kinks.is_empty())
        .map(|b| (b.plan_length().powi(2) / 4.0 + b.bend * b.bend) / (2.0 * b.bend.abs()));
    if d.layout == BarLayout::Longitudinal {
        let end = if d.extension > 0.0 {
            length + d.extension
        } else {
            length - d.cover
        };
        return spots(round, [hu, hv], [d.count_x, d.count_y])
            .into_iter()
            .enumerate()
            .flat_map(|(k, [x, y])| {
                // The bars at a face bend away from it, those of a circle to its middle.
                let (inward, room) = if round {
                    ((u * -x + v * -y) / hu, 2.0 * hu)
                } else if (y.abs() - hv).abs() < 1.0e-9 {
                    (v * -y.signum(), 2.0 * hv)
                } else {
                    (u * -x.signum(), 2.0 * hu)
                };
                let mut line = vec![at(x, y, d.cover)];
                line.extend(turns(x, y));
                line.push(at(x, y, end));
                let curve = radius.map(|r| {
                    // The left of an arc that bends to the right of its chord is its inside.
                    let left = beam.as_ref().map_or(0.0, |b| b.bend.signum());
                    (r - x * left).abs()
                });
                let mut bars = d.laid(&line, curve, &Bends::to(inward, room), k % 2 == 1);
                for bar in &mut bars {
                    // A bar that is bent on its way has a shape of its own.
                    if curve.is_none() && ways.len() > 1 && bar.path.len() > 2 {
                        bar.bend.code = "99";
                    }
                }
                bars
            })
            .collect();
    }
    let corners: Vec<(f64, f64)> = if round {
        circle(hu, i64::try_from(ROUND_SIDES).unwrap_or(16))
    } else {
        vec![(-hu, -hv), (hu, -hv), (hu, hv), (-hu, hv)]
    };
    ties(d, &corners, round, &stations(d, length), at)
}

/// Where the bars along a member stand in its section, from the center: `half` from it along the
/// width and the depth, on a circle or on the faces of a rectangle with `count` bars each.
pub(crate) fn spots(round: bool, [hu, hv]: [f64; 2], [nx, ny]: [i64; 2]) -> Vec<[f64; 2]> {
    if round {
        return circle(hu, 2 * nx + 2 * (ny - 2))
            .into_iter()
            .map(|(x, y)| [x, y])
            .collect();
    }
    let sides = across(hv, ny)
        .skip(1)
        .take(usize::try_from(ny - 2).unwrap_or(0))
        .flat_map(|y| [[-hu, y], [hu, y]]);
    across(hu, nx)
        .flat_map(|x| [[x, -hv], [x, hv]])
        .chain(sides)
        .collect()
}

/// `n` points evenly on a circle of `radius`.
#[allow(clippy::cast_precision_loss, reason = "at most 44 bars")]
fn circle(radius: f64, n: i64) -> Vec<(f64, f64)> {
    (0..n)
        .map(|k| {
            let (s, c) = (std::f64::consts::TAU * k as f64 / n as f64).sin_cos();
            (radius * c, radius * s)
        })
        .collect()
}

/// The ties around `corners` at each of `stations`, or the one bar that winds through them.
#[allow(clippy::cast_precision_loss, reason = "a few sides and stations")]
fn ties(
    d: &Rebar,
    corners: &[(f64, f64)],
    round: bool,
    stations: &[f64],
    at: impl Fn(f64, f64, f64) -> Point3,
) -> Vec<Bar> {
    let leg = tie_leg(d.diameter);
    let (x, y) = corners
        .iter()
        .fold((0.0_f64, 0.0_f64), |(x, y), c| (x.max(c.0), y.max(c.1)));
    let outer = |half: f64| Some(2.0 * half + d.diameter);
    // Once around the center line; three bends between the sides save two diameters each.
    let around = if round {
        std::f64::consts::TAU * x
    } else {
        4.0 * (x + y)
    };
    if d.spiral {
        let mut path = Vec::new();
        let mut length = 2.0 * leg;
        for pair in stations.windows(2) {
            let &[low, high] = pair else { continue };
            let n = corners.len() as f64;
            path.extend(
                corners
                    .iter()
                    .enumerate()
                    .map(|(k, (x, y))| at(*x, *y, low + (high - low) * k as f64 / n)),
            );
            length += around.hypot(high - low);
        }
        let (Some(first), Some(last), Some((x0, y0))) =
            (stations.first(), stations.last(), corners.first())
        else {
            return Vec::new();
        };
        path.push(at(*x0, *y0, *last));
        return vec![Bar {
            path,
            length,
            bend: Bend {
                code: if round { "77" } else { "99" },
                sizes: [outer(x), outer(y), Some(last - first)],
            },
        }];
    }
    let (length, bend) = if round {
        // The ends lap.
        let lap = (40.0 * d.diameter).max(0.15);
        let sizes = [outer(x), Some(lap), None];
        (around + lap, Bend { code: "75", sizes })
    } else {
        let sizes = [outer(x), outer(y), Some(leg)];
        let cut = around + 2.0 * leg - 6.0 * d.diameter;
        (cut, Bend { code: "51", sizes })
    };
    stations
        .iter()
        .map(|z| Bar {
            path: corners
                .iter()
                .chain(corners.first())
                .map(|(x, y)| at(*x, *y, *z))
                .collect(),
            length,
            bend,
        })
        .collect()
}

/// The straight bars of two crossing layers filling `loops` (even-odd), in the plane of the loops:
/// each bar as its ends and the layer, 0 along x and 1 along y.
fn grid(d: &Rebar, loops: &[Vec<[f64; 2]>]) -> Vec<([[f64; 2]; 2], u8)> {
    spaced(d, loops, [d.spacing; 2])
}

/// [`grid`] with the spacing of the bars along x and of those along y.
fn spaced(d: &Rebar, loops: &[Vec<[f64; 2]>], spacing: [f64; 2]) -> Vec<([[f64; 2]; 2], u8)> {
    let mut out = Vec::new();
    let inset = d.cover + d.diameter / 2.0;
    for (axis, spacing) in spacing.into_iter().enumerate() {
        let flipped: Vec<Vec<[f64; 2]>> = loops
            .iter()
            .map(|l| l.iter().map(|p| [p[axis], p[1 - axis]]).collect())
            .collect();
        let (lo, hi) = flipped
            .iter()
            .flatten()
            .fold((f64::MAX, f64::MIN), |(lo, hi), p| {
                (lo.min(p[1]), hi.max(p[1]))
            });
        let span = hi - lo - 2.0 * inset;
        if !span.is_finite() || span < 0.0 {
            continue;
        }
        let bays = (span / spacing + 1.0e-9).floor();
        let mut at = lo + inset + (span - bays * spacing) / 2.0;
        while at <= hi - inset + 1.0e-9 && out.len() < MAX_BARS {
            for [a, z] in crate::framing::scan(&flipped, at) {
                let (a, z) = (a + d.cover, z - d.cover);
                if z - a >= structural::LENGTH_RANGE.0 {
                    let point = |x: f64| if axis == 0 { [x, at] } else { [at, x] };
                    out.push(([point(a), point(z)], u8::from(axis == 1)));
                }
            }
            at += spacing;
        }
    }
    out.truncate(MAX_BARS);
    out
}

/// The height of a layer above the face the mesh lies at.
fn depth_of(d: &Rebar, layer: u8) -> f64 {
    d.cover + d.diameter * (0.5 + f64::from(layer))
}

/// The mesh at the underside or the top of the level plate over `ring`, along and across its first
/// side; the top of the plate is at `top`.
fn plate(d: &Rebar, ring: &[[f64; 2]], top: f64, thickness: f64, under: bool) -> Vec<Bar> {
    let room = thickness - 2.0 * d.cover - 2.0 * d.diameter;
    let &[a, b, ..] = ring else {
        return Vec::new();
    };
    let side = (b[0] - a[0]).hypot(b[1] - a[1]);
    if side <= 0.0 || room <= 0.0 {
        return Vec::new();
    }
    let (c, s) = ((b[0] - a[0]) / side, (b[1] - a[1]) / side);
    let local: Vec<[f64; 2]> = ring
        .iter()
        .map(|p| {
            let (x, y) = (p[0] - a[0], p[1] - a[1]);
            [c * x + s * y, c * y - s * x]
        })
        .collect();
    let mut out = Vec::new();
    for (k, ([p, q], layer)) in grid(d, &[local]).into_iter().enumerate() {
        let (z, inward) = if under {
            (top - thickness + depth_of(d, layer), Vector3::z())
        } else {
            (top - depth_of(d, layer), -Vector3::z())
        };
        let point =
            |p: [f64; 2]| Point3::new(a[0] + c * p[0] - s * p[1], a[1] + s * p[0] + c * p[1], z);
        let line = [point(p), point(q)];
        out.extend(d.laid(&line, None, &Bends::to(inward, room), k % 2 == 1));
    }
    out
}

/// How far the line from `p` along `dir` stays over the convex `ring`; 0 beside it.
fn reach(ring: &[[f64; 2]], p: [f64; 2], dir: [f64; 2]) -> f64 {
    ring.iter()
        .zip(ring.iter().cycle().skip(1))
        .filter_map(|(a, b)| {
            let e = [b[0] - a[0], b[1] - a[1]];
            let w = [a[0] - p[0], a[1] - p[1]];
            let cross = dir[0] * e[1] - dir[1] * e[0];
            let (t, u) = (
                (w[0] * e[1] - w[1] * e[0]) / cross,
                (w[0] * dir[1] - w[1] * dir[0]) / cross,
            );
            (cross.abs() > 1.0e-9 && (-1.0e-9..=1.0 + 1.0e-9).contains(&u)).then_some(t)
        })
        .fold(0.0, f64::max)
}

/// The mesh of a cast stair at its underside or its top: bars along every run, in one piece into
/// the landings at its ends, bars across them, and a mesh in each landing. Turning treads have
/// none.
fn stair_mesh(snapshot: &Snapshot, d: &Rebar, host: &Object) -> Vec<Bar> {
    let under = match d.face {
        MeshFace::First => true,
        MeshFace::Second => false,
        MeshFace::StemFront | MeshFace::StemBack => return Vec::new(),
    };
    let Some(placed) = crate::stair::Placed::of(snapshot, host) else {
        return Vec::new();
    };
    let Ok(l) = &placed.layout else {
        return Vec::new();
    };
    let room = l.stair.waist - 2.0 * d.cover - 2.0 * d.diameter;
    if l.stair.build.framed() || room <= 0.0 {
        return Vec::new();
    }
    let landings: Vec<(&[[f64; 2]], f64)> = if l.landing.is_empty() && !l.winds() {
        let each = l.landings.iter();
        each.map(|(c, top)| (c.as_slice(), *top)).collect()
    } else if l.winds() {
        Vec::new()
    } else {
        vec![(l.landing.as_slice(), l.landing_top)]
    };
    let mut out = Vec::new();
    for (k, run) in l.runs.iter().enumerate() {
        let before = k.checked_sub(1).and_then(|k| landings.get(k));
        let ends = [before, landings.get(k)].map(|e| e.map(|(ring, _)| *ring));
        out.extend(run_bars(d, l, run, ends, placed.base, under));
    }
    for (ring, top) in landings {
        let top = placed.base + top;
        out.extend(plate(d, ring, top, l.landing_thickness(), under));
    }
    out
}

/// The bars of one run between the landings `ends`.
fn run_bars(
    d: &Rebar,
    l: &crate::stair::Layout,
    run: &crate::stair::Run,
    ends: [Option<&[[f64; 2]]>; 2],
    base: f64,
    under: bool,
) -> Vec<Bar> {
    let (tread, riser) = (l.stair.tread, l.riser);
    let (slope, slant) = (riser / tread, tread.hypot(riser) / tread);
    let (half, slab) = (l.stair.width / 2.0, l.landing_thickness());
    // How far a layer is below the roots of the steps, upright.
    let below = |layer: u8| {
        let depth = depth_of(d, layer);
        slant * if under { l.stair.waist - depth } else { depth }
    };
    let edge = d.cover + d.diameter / 2.0;
    let plan = |a: f64, c: f64| {
        [
            run.start[0] + run.dir[0] * a - run.dir[1] * c,
            run.start[1] + run.dir[1] * a + run.dir[0] * c,
        ]
    };
    let at = |a: f64, c: f64, z: f64| {
        let p = plan(a, c);
        Point3::new(p[0], p[1], base + run.base + z)
    };
    let back = [-run.dir[0], -run.dir[1]];
    let lap = d.lap(USUAL_CONCRETE);
    let mut out = Vec::new();
    let steps = |span: f64, spacing: f64| {
        let n = (span / spacing + 1.0e-9).floor().max(0.0);
        let first = (span - n * spacing) / 2.0;
        std::iter::successors(Some(0.0), move |k| (*k < n).then_some(k + 1.0))
            .map(move |k| first + k * spacing)
    };
    let sunk = below(0);
    for c in steps(2.0 * (half - edge), d.spacing) {
        let c = half - edge - c;
        // Where the bar is at the height `z`.
        let to = |z: f64| (z + sunk) / slope;
        let mut line = Vec::new();
        if let Some(ring) = ends[0] {
            let room = (reach(ring, plan(0.0, c), back) - d.cover).max(0.0);
            if under {
                // Level at the underside of the landing, then up the run.
                let z = edge - slab;
                let knee = to(z).max(0.0);
                line.push(at(-lap.min(room), c, z));
                line.push(at(knee, c, z.max(slope * knee - sunk)));
            } else {
                let a = to(edge - slab).max(-room);
                line.push(at(a, c, slope * a - sunk));
            }
        } else {
            let a = to(edge).max(d.cover);
            line.push(at(a, c, slope * a - sunk));
        }
        let end = ends[1].map_or(run.length - d.cover, |ring| {
            let room = reach(ring, plan(run.length, c), run.dir) - d.cover;
            let top = f64::from(u32::try_from(run.risers).unwrap_or(0)) * riser - edge;
            to(top).clamp(run.length, run.length + room.max(0.0))
        });
        line.push(at(end, c, slope * end - sunk));
        let length: f64 = line.windows(2).map(|w| (w[1] - w[0]).norm()).sum();
        let bend = if let [a, b, z] = line.as_slice() {
            Bend {
                code: "99",
                sizes: [Some((b - a).norm()), Some((z - b).norm()), None],
            }
        } else {
            Bend {
                code: "00",
                sizes: [Some(length), None, None],
            }
        };
        out.push(Bar {
            path: line,
            length,
            bend,
        });
    }
    // The bars across lie inside those.
    let sunk = below(1);
    let first = if ends[0].is_some() {
        d.cover
    } else {
        ((edge + sunk) / slope).max(d.cover)
    };
    let across = (run.length - d.cover - first).max(0.0);
    for a in steps(across * slant, d.spacing) {
        let a = first + a / slant;
        let line = [half - d.cover, d.cover - half].map(|c| at(a, c, slope * a - sunk));
        let length = (line[1] - line[0]).norm();
        out.push(Bar {
            path: line.to_vec(),
            length,
            bend: Bend {
                code: "00",
                sizes: [Some(length), None, None],
            },
        });
    }
    out
}

/// The mesh in a foundation: in the pad of a footing or cap, in each run of a strip, in a raft.
fn foundation_mesh(snapshot: &Snapshot, d: &Rebar, host: &Object) -> Vec<Bar> {
    use crate::foundation::{Foundation, FoundationKind};
    let Some((footing, body)) =
        Foundation::from_values(&host.values).zip(structural::body(snapshot, host))
    else {
        return Vec::new();
    };
    if matches!(d.face, MeshFace::StemFront | MeshFace::StemBack) {
        return stem_mesh(snapshot, d, host, &footing);
    }
    let rings = match footing.kind {
        FoundationKind::Pile => 0,
        // The rings behind the first of a cap are its piles.
        FoundationKind::PileCap => 1,
        _ => body.outlines.len(),
    };
    // The mesh of a retaining wall lies in its base.
    let stem = if footing.kind == FoundationKind::RetainingWall {
        footing.length
    } else {
        0.0
    };
    let top = body.z.1 - stem;
    let mut out = Vec::new();
    for ring in body.outlines.iter().take(rings) {
        let bars = plate(d, ring, top, footing.thickness, d.face == MeshFace::First);
        out.extend(bars);
    }
    out
}

/// The mesh at one face of the stem of a retaining wall. Its upright bars start in the base.
fn stem_mesh(
    snapshot: &Snapshot,
    d: &Rebar,
    host: &Object,
    footing: &crate::foundation::Foundation,
) -> Vec<Bar> {
    let front = d.face == MeshFace::StemFront;
    let room = footing.stem_top - 2.0 * d.cover - 2.0 * d.diameter;
    if footing.kind != crate::foundation::FoundationKind::RetainingWall || room <= 0.0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    // Each layer lies deeper than the one before.
    for layer in 0..2_u8 {
        for face in
            crate::foundation::stem_faces(snapshot, host, footing, front, depth_of(d, layer))
        {
            let [[a, b], [c, e]] = face.lines;
            let side = [b[0] - a[0], b[1] - a[1]];
            let length = side[0].hypot(side[1]);
            if length <= 0.0 {
                continue;
            }
            let (u, height) = ([side[0] / length, side[1] / length], footing.length);
            let along = |p: [f64; 2]| (p[0] - a[0]) * u[0] + (p[1] - a[1]) * u[1];
            // The back leans, so its line at the top is another one than at the base.
            let across = (c[0] - a[0]) * -u[1] + (c[1] - a[1]) * u[0];
            let (low, high) = (along(c).max(0.0), along(e).min(length));
            let foot = -footing.thickness;
            let ring = vec![[low, foot], [high, foot], [high, height], [low, height]];
            let inward = Vector3::new(-u[1], u[0], 0.0) * if front { -1.0 } else { 1.0 };
            let bars = grid(d, &[ring]).into_iter().filter(|(ends, l)| {
                // The bars along the wall start above the base.
                *l == layer && (*l == 1 || ends[0][1] >= d.cover)
            });
            for (k, (ends, _)) in bars.enumerate() {
                let line = ends.map(|p| {
                    let off = across * p[1] / height;
                    Point3::new(
                        a[0] + u[0] * p[0] - u[1] * off,
                        a[1] + u[1] * p[0] + u[0] * off,
                        face.top + p[1],
                    )
                });
                out.extend(d.laid(&line, None, &Bends::to(inward, room), k % 2 == 1));
            }
        }
    }
    out
}

fn mesh(snapshot: &Snapshot, d: &Rebar, host: &Object) -> Vec<Bar> {
    let near = match d.face {
        MeshFace::First => true,
        MeshFace::Second => false,
        MeshFace::StemFront | MeshFace::StemBack => return Vec::new(),
    };
    if crate::spatial::type_of(snapshot, host.id).as_deref() == Some(FLOOR) {
        return floor_mesh(snapshot, d, host, near);
    }
    let Some(wall) = crate::wall::Wall::of(snapshot, host) else {
        return Vec::new();
    };
    let length = wall.length();
    let base = structural::level_of(snapshot, host).unwrap_or(0.0) + wall.base_offset;
    let (first, last) = wall.extent();
    let arc = wall.arc();
    // The face in elevation: along the wall and up, with the openings as holes.
    let rect = |a: f64, b: f64, lo: f64, hi: f64| vec![[a, lo], [b, lo], [b, hi], [a, hi]];
    let mut loops = vec![rect(0.0, length, 0.0, wall.height)];
    loops.extend(
        crate::insert::openings_of(snapshot, host.id)
            .iter()
            .map(|i| {
                rect(
                    i.distance - i.width / 2.0,
                    i.distance + i.width / 2.0,
                    i.sill.max(0.0),
                    (i.sill + i.height).min(wall.height),
                )
            }),
    );
    let across = |s: f64| {
        let t = wall.tangent_at(s);
        Vector3::new(-t[1], t[0], 0.0)
    };
    let room = last - first - 2.0 * d.cover - 2.0 * d.diameter;
    grid(d, &loops)
        .into_iter()
        .enumerate()
        .flat_map(|(k, ([a, b], layer))| {
            let offset = if near {
                first + depth_of(d, layer)
            } else {
                last - depth_of(d, layer)
            };
            let point = |s: f64, z: f64| {
                let p = wall.point_at(s);
                Point3::new(p[0], p[1], base + z) + across(s) * offset
            };
            // A level bar in a curved wall runs around its middle.
            let curve = arc.as_ref().filter(|_| layer == 0).map(|c| {
                // The left of an arc that turns left is its inside.
                (c.radius - offset * c.sweep.signum()).abs()
            });
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a full turn at most"
            )]
            let steps = arc.as_ref().filter(|_| layer == 0).map_or(1, |c| {
                ((b[0] - a[0]) / c.radius / CURVE_STEP).ceil().max(1.0) as u32
            });
            let line: Vec<Point3> = (0..=steps)
                .map(|n| f64::from(n) / f64::from(steps))
                .map(|t| point(a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t))
                .collect();
            let side = if near { 1.0 } else { -1.0 };
            let bends = Bends {
                inward: [across(a[0]) * side, across(b[0]) * side],
                room: room.max(0.0),
            };
            d.laid(&line, curve, &bends, k % 2 == 1)
        })
        .collect()
}

/// The mesh in the slab `host`, which may slope, at its underside or its top.
fn floor_mesh(snapshot: &Snapshot, d: &Rebar, host: &Object, under: bool) -> Vec<Bar> {
    let Some(floor) = crate::floor::Derived::of(snapshot, host) else {
        return Vec::new();
    };
    let [gx, gy] = floor.plane.grad;
    // The slab is as thick upright as its record says; cover counts square to its faces.
    let slant = 1.0_f64.hypot(gx.hypot(gy));
    let thickness = floor.floor.thickness;
    let room = thickness / slant - 2.0 * d.cover - 2.0 * d.diameter;
    let normal = Vector3::new(-gx, -gy, 1.0) / slant;
    // Bars stand as far apart on the slope as the set says.
    let spacing = [d.spacing / 1.0_f64.hypot(gy), d.spacing / 1.0_f64.hypot(gx)];
    spaced(d, &floor.boundary.loops, spacing)
        .into_iter()
        .enumerate()
        .flat_map(|(k, (ends, layer))| {
            let depth = depth_of(d, layer) * slant;
            let line = ends.map(|p| {
                let top = floor.plane.z(p);
                let z = if under {
                    top - thickness + depth
                } else {
                    top - depth
                };
                Point3::new(p[0], p[1], z)
            });
            let inward = if under { normal } else { -normal };
            d.laid(&line, None, &Bends::to(inward, room), k % 2 == 1)
        })
        .collect()
}

/// The bars of the set `object`; none when its host cannot take them.
#[must_use]
pub fn bars(snapshot: &Snapshot, object: &Object) -> Vec<Bar> {
    let Some(d) = Rebar::from_values(&object.values).filter(Rebar::sizes_ok) else {
        return Vec::new();
    };
    let Some(host) = crate::spatial::get(snapshot, d.host) else {
        return Vec::new();
    };
    let kind = crate::spatial::type_of(snapshot, d.host);
    let d = Rebar {
        lap_length: Some(d.lap(strength_of(snapshot, &host))),
        ..d
    };
    let mut out = match (d.layout, kind.as_deref()) {
        (BarLayout::Longitudinal | BarLayout::Ties, Some(COLUMN | BEAM)) => {
            cage(snapshot, &d, &host)
        }
        (BarLayout::Mesh, Some(FLOOR | WALL)) => mesh(snapshot, &d, &host),
        (BarLayout::Mesh, Some(FOUNDATION)) => foundation_mesh(snapshot, &d, &host),
        (BarLayout::Mesh, Some(STAIR)) => stair_mesh(snapshot, &d, &host),
        _ => Vec::new(),
    };
    out.truncate(MAX_BARS);
    out
}

/// The solids of one bar of diameter `diameter`, square in section.
#[must_use]
pub fn bar_solids(bar: &Bar, diameter: f64) -> Vec<Body> {
    let section = Section::rectangle("bar", diameter, diameter);
    bar.path
        .windows(2)
        .filter_map(|p| match p {
            [a, b] => structural::member(
                &section,
                *a,
                *b,
                0.0,
                (VerticalJustification::Center, LateralJustification::Center),
            ),
            _ => None,
        })
        .collect()
}

/// The bars of a set as one body; its length is the total cut length and its volume the steel's.
pub(crate) fn body(snapshot: &Snapshot, object: &Object) -> Option<Body> {
    let d = Rebar::from_values(&object.values)?;
    let bars = bars(snapshot, object);
    let total: f64 = bars.iter().map(|b| b.length).sum();
    let mut segments = bars.iter().flat_map(|b| bar_solids(b, d.diameter));
    let mut out = segments.next()?;
    for s in segments {
        out.solids.extend(s.solids);
        out.outlines.extend(s.outlines);
        out.lines.extend(s.lines);
        out.z = (out.z.0.min(s.z.0), out.z.1.max(s.z.1));
    }
    out.area = std::f64::consts::PI * d.diameter * d.diameter / 4.0;
    out.length = total;
    out.volume = total * out.area;
    out.section = Section::rectangle("bar", d.diameter, d.diameter);
    Some(out)
}

/// The fields of `archbuilder.rebar`, in the order of [`types::rebar`].
pub(crate) fn fields() -> Vec<FieldDecl> {
    let mut host = reference_to(COLUMN);
    host.targets = [COLUMN, BEAM, FLOOR, WALL, FOUNDATION, STAIR]
        .iter()
        .filter_map(|k| TypeKey::new(*k).ok())
        .collect();
    host.rule.on_delete = OnDelete::Cascade;
    let size = |name: &str, range: (f64, f64), default: f64| {
        length_field(name, Some(real(range))).with_default(types::length(default))
    };
    let count = |name: &str| {
        FieldDecl::new(name, ValueType::I64)
            .with_default(Value::I64(3))
            .in_aspect("geometry")
    };
    vec![
        name_field("identity"),
        FieldDecl::new("host", ValueType::Reference(host)).in_aspect("geometry"),
        coded_field("layout", BarLayout::ALL.map(|v| (v.name(), v.code())), 0),
        size("diameter", DIAMETER_RANGE, 0.016),
        size("cover", COVER_RANGE, 0.03),
        size("spacing", SPACING_RANGE, 0.2),
        size("end_spacing", SPACING_RANGE, 0.1),
        size("end_length", END_LENGTH_RANGE, 0.6),
        count("count_x"),
        count("count_y"),
        coded_field("grade", Grade::ALL.map(|v| (v.name(), v.code())), 0),
        coded_field("face", MeshFace::ALL.map(|v| (v.name(), v.code())), 0),
        pinned_field(0),
    ]
}

/// The fields a set got later: its bends, how far its bars run past the host, the spiral, the length
/// bars are delivered in and their lap.
pub(crate) fn late_fields() -> Vec<FieldDecl> {
    let hook = |name: &str| {
        coded_field(name, Hook::ALL.map(|v| (v.name(), v.code())), 0)
            .optional()
            .in_aspect("geometry")
    };
    let size = types::optional_length;
    vec![
        hook("start_hook"),
        hook("end_hook"),
        size("hook_length", HOOK_LENGTH_RANGE),
        size("extension", EXTENSION_RANGE),
        FieldDecl::new("spiral", ValueType::Bool)
            .optional()
            .in_aspect("geometry"),
        size("stock_length", STOCK_RANGE),
        size("lap_length", LAP_RANGE),
    ]
}

/// One line of the bending schedule: every bar of the project of one diameter, grade and shape.
#[derive(Debug, Clone)]
pub struct Position {
    /// The number of the line, from 1.
    pub number: usize,
    /// The bar diameter.
    pub diameter: f64,
    /// The steel grade.
    pub grade: Grade,
    /// The cut length of one bar, in whole centimeters.
    pub length: f64,
    /// The shape.
    pub bend: Bend,
    /// How many bars.
    pub bars: usize,
    /// The sets the bars belong to.
    pub sets: Vec<ObjectId>,
    /// How many of the bars are in each of `sets`.
    pub counts: Vec<usize>,
    /// The elements the bars are in.
    pub hosts: Vec<ObjectId>,
}

/// The bending schedule: equal bars of all sets under one number, thin bars and simple shapes
/// first.
#[must_use]
pub fn positions(snapshot: &Snapshot) -> Vec<Position> {
    #[allow(clippy::cast_possible_truncation, reason = "sizes are a few meters")]
    let mm = |v: f64| (v * 1000.0).round() as i64;
    let mut found = std::collections::BTreeMap::new();
    for object in crate::spatial::objects(snapshot, types::REBAR) {
        let Some(d) = Rebar::from_values(&object.values) else {
            continue;
        };
        for bar in bars(snapshot, &object) {
            let length = (bar.length * 100.0).round() / 100.0;
            let key = (
                mm(d.diameter * 10.0),
                bar.bend.code,
                d.grade.code(),
                mm(length),
                bar.bend.sizes.map(|s| s.map(|s| mm(s / 10.0))),
            );
            let line = found.entry(key).or_insert_with(|| Position {
                number: 0,
                diameter: d.diameter,
                grade: d.grade,
                length,
                bend: bar.bend,
                bars: 0,
                sets: Vec::new(),
                counts: Vec::new(),
                hosts: Vec::new(),
            });
            line.bars += 1;
            if line.sets.last() != Some(&object.id) {
                line.sets.push(object.id);
                line.counts.push(0);
                if !line.hosts.contains(&d.host) {
                    line.hosts.push(d.host);
                }
            }
            if let Some(count) = line.counts.last_mut() {
                *count += 1;
            }
        }
    }
    let mut out: Vec<Position> = found.into_values().collect();
    for (number, line) in (1..).zip(&mut out) {
        line.number = number;
    }
    out
}

/// The most positions a label names one by one.
const MAX_NAMED: usize = 3;

/// What the tag of the set `object` says: for each position in it the number, how many bars, their
/// diameter in millimeters, the spacing in centimeters and the cut length in meters. A set of
/// many lengths, like a mesh around openings, has the range of its numbers in one line.
#[must_use]
pub fn label_of(snapshot: &Snapshot, object: &Object, separator: char) -> Option<String> {
    if crate::spatial::type_of(snapshot, object.id).as_deref() != Some(types::REBAR) {
        return None;
    }
    let d = Rebar::from_values(&object.values)?;
    let made = crate::made::Made::of(snapshot);
    let all = made.bar_list.get_or_init(|| positions(snapshot));
    let own: Vec<(&Position, usize)> = all
        .iter()
        .filter_map(|p| {
            let at = p.sets.iter().position(|s| *s == object.id)?;
            Some((p, *p.counts.get(at)?))
        })
        .collect();
    let decimal = |v: f64, digits: usize| {
        format!("{v:.digits$}").replace('.', separator.encode_utf8(&mut [0; 4]))
    };
    let whole = |v: f64| (v * 1000.0).round() / 10.0;
    let spacing = match d.layout {
        BarLayout::Longitudinal => String::new(),
        BarLayout::Ties if d.end_length > 0.0 && d.end_spacing != d.spacing => {
            format!("/{}/{}", whole(d.end_spacing), whole(d.spacing))
        }
        BarLayout::Ties | BarLayout::Mesh => format!("/{}", whole(d.spacing)),
    };
    let bars = |count: usize| format!("{count}ø{}{spacing}", (d.diameter * 1000.0).round());
    let (first, last) = (own.first()?.0.number, own.last()?.0.number);
    if own.len() > MAX_NAMED {
        let count = own.iter().map(|(_, n)| n).sum();
        return Some(format!("{first}…{last}: {}", bars(count)));
    }
    let lines: Vec<String> = own
        .iter()
        .map(|(p, n)| format!("{}: {} L={}", p.number, bars(*n), decimal(p.length, 2)))
        .collect();
    Some(lines.join("\n"))
}

impl Bend {
    /// The shape as a sketch: a line in a box three wide and one high, from its lower left.
    #[must_use]
    pub fn sketch(&self) -> Vec<[f64; 2]> {
        match self.code {
            "00" => vec![[0.0, 0.5], [3.0, 0.5]],
            "11" => vec![[0.0, 1.0], [0.0, 0.0], [3.0, 0.0]],
            "21" => vec![[0.0, 1.0], [0.0, 0.0], [3.0, 0.0], [3.0, 1.0]],
            "13" => vec![[3.0, 0.0], [0.2, 0.0], [0.0, 0.35], [0.2, 0.7], [1.0, 0.7]],
            "51" => vec![
                [0.95, 0.65],
                [0.6, 1.0],
                [0.6, 0.0],
                [2.4, 0.0],
                [2.4, 1.0],
                [0.6, 1.0],
                [0.95, 0.8],
            ],
            "75" => circle(0.5, 24)
                .into_iter()
                .chain([(0.5, 0.0), (0.42, 0.2)])
                .map(|(x, y)| [1.5 + x, 0.5 + y])
                .collect(),
            // Curved over its whole length.
            "67" => vec![
                [0.0, 0.2],
                [0.75, 0.65],
                [1.5, 0.8],
                [2.25, 0.65],
                [3.0, 0.2],
            ],
            "77" => (0..=8_u8)
                .map(|k| [f64::from(k) * 0.375, f64::from(k % 2)])
                .collect(),
            // Hooks that lean back at one or both ends.
            _ => {
                let mut line = vec![[0.0, 0.0], [3.0, 0.0]];
                if self.sizes[0].is_some() {
                    line.insert(0, [0.6, 0.8]);
                }
                if self.sizes[2].is_some() {
                    line.push([2.4, 0.8]);
                }
                line
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use arc_base::id::Identifier;

    use super::*;

    #[test]
    fn ties_close_up_at_the_ends_and_a_mesh_leaves_its_hole_free() {
        let mut d = Rebar::new(ObjectId::from_u128(1), BarLayout::Ties);
        (d.end_length, d.cover) = (0.6, 0.05);
        let s = stations(&d, 3.1);
        assert!(
            (s[1] - s[0] - 0.1).abs() < 1e-9
                && (s[s.len() / 2 + 1] - s[s.len() / 2] - 0.2).abs() < 1e-9
        );
        assert!((s.last().copied().unwrap_or_default() - 3.05).abs() < 1e-9);
        assert_eq!(fields().len(), f::PINNED + 1);
        let square = |a: f64, b: f64| vec![[a, a], [b, a], [b, b], [a, b]];
        d.layout = BarLayout::Mesh;
        let bars = grid(&d, &[square(0.0, 4.0), square(1.0, 3.0)]);
        assert!(!bars.is_empty());
        for ([a, b], _) in bars {
            let middle = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            assert!(
                !(middle.iter().all(|c| *c > 1.0 && *c < 3.0)),
                "{a:?} {b:?}"
            );
        }
    }
}
