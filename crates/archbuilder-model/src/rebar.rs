//! Reinforcement: one record per set of like bars in a column, beam, floor or wall. The bars are
//! derived from the host each time, so they follow a resized or moved host and leave with it.
//! [`positions`] gathers equal bars of all sets into the lines of a bending schedule.

use arc_base::ObjectId;
use arc_base::math::{Point3, Vector3};
use arc_doc::{FieldDecl, Object, OnDelete, Snapshot, TypeKey, Value, ValueType};

use crate::profile::{Material, Section, Shape};
use crate::structural::{self, Body, LateralJustification, VerticalJustification};
use crate::types::{
    self, BEAM, COLUMN, FLOOR, FOUNDATION, WALL, coded_field, length_field, name_field,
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
        /// Two crossing layers in a floor, wall or foundation.
        Mesh = 2, "mesh";
    }
}

coded! {
    /// The face of a floor, wall or foundation a mesh lies at.
    MeshFace {
        /// The bottom of a floor or foundation, the first face of a wall.
        #[default]
        First = 0, "first_face";
        /// The top of a floor or foundation, the other face of a wall.
        Second = 1, "second_face";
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

/// The authored data of a set, lengths in meters.
#[derive(Debug, Clone, PartialEq)]
pub struct Rebar {
    /// The column, beam, floor, wall or foundation the bars are in.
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
        ]);
        out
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

    /// The bar from `a` to `b` with the bends of the set at its ends, toward `inward`, which has
    /// `room` meters to the far cover.
    fn bent(&self, a: Point3, b: Point3, inward: Vector3, room: f64) -> Bar {
        let d = self.diameter;
        let straight = (b - a).norm();
        let along = (b - a) / straight.max(f64::MIN_POSITIVE);
        // The inside of a half circle is four diameters wide.
        let turn = 5.0 * d;
        let legs = self.hooks.map(|h| self.leg(h, room));
        let bend = |hook: Hook, leg: f64, at: Point3, back: Vector3| -> Vec<Point3> {
            match hook {
                Hook::None => Vec::new(),
                Hook::Right => vec![at + inward * leg],
                Hook::Acute => {
                    vec![at + (inward + back) * (leg * std::f64::consts::FRAC_1_SQRT_2)]
                }
                Hook::Half => vec![at + inward * turn, at + inward * turn + back * leg],
            }
        };
        let mut path = bend(self.hooks[0], legs[0], a, along);
        path.reverse();
        path.extend([a, b]);
        path.extend(bend(self.hooks[1], legs[1], b, -along));
        // A square or acute bend saves two diameters; a half circle is its arc.
        let extra = |hook: Hook, leg: f64| match hook {
            Hook::None => 0.0,
            Hook::Right | Hook::Acute => leg - 2.0 * d,
            Hook::Half => leg + std::f64::consts::PI * turn / 2.0 - turn,
        };
        let length = straight + extra(self.hooks[0], legs[0]) + extra(self.hooks[1], legs[1]);
        // The outside of the bar at a bent end.
        let half = |h: Hook| if h == Hook::None { 0.0 } else { d / 2.0 };
        let long = straight + half(self.hooks[0]) + half(self.hooks[1]);
        let one = legs[0].max(legs[1]) + d / 2.0;
        let (code, sizes) = match self.hooks {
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
            && (2..=MAX_PER_FACE).contains(&self.count_x)
            && (2..=MAX_PER_FACE).contains(&self.count_y)
    }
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
    // shortcut: no bars along a bent axis; bend them along `path` when bent beams are detailed.
    if !matches!(s.shape, Shape::Rect | Shape::Round)
        || s.class != Material::Concrete
        || body.path.len() > 2
    {
        return Vec::new();
    }
    let round = s.shape == Shape::Round;
    let (from, to, u) = body.frame;
    let length = (to - from).norm();
    let w: Vector3 = (to - from) / length;
    let v = w.cross(&u);
    let half = |size: f64| size / 2.0 - d.cover - d.diameter / 2.0;
    let hu = half(s.width);
    let hv = if round { hu } else { half(s.depth) };
    if hu <= 0.0 || hv <= 0.0 || length <= 2.0 * d.cover {
        return Vec::new();
    }
    let at = |x: f64, y: f64, z: f64| from + u * x + v * y + w * z;
    if d.layout == BarLayout::Longitudinal {
        let end = if d.extension > 0.0 {
            length + d.extension
        } else {
            length - d.cover
        };
        let spots: Vec<(f64, f64)> = if round {
            circle(hu, 2 * d.count_x + 2 * (d.count_y - 2))
        } else {
            let sides = across(hv, d.count_y)
                .skip(1)
                .take(usize::try_from(d.count_y - 2).unwrap_or(0))
                .flat_map(|y| [(-hu, y), (hu, y)]);
            across(hu, d.count_x)
                .flat_map(|x| [(x, -hv), (x, hv)])
                .chain(sides)
                .collect()
        };
        return spots
            .into_iter()
            .map(|(x, y)| {
                // The bars at a face bend away from it, those of a circle to its middle.
                let (inward, room) = if round {
                    ((u * -x + v * -y) / hu, 2.0 * hu)
                } else if (y.abs() - hv).abs() < 1.0e-9 {
                    (v * -y.signum(), 2.0 * hv)
                } else {
                    (u * -x.signum(), 2.0 * hu)
                };
                d.bent(at(x, y, d.cover), at(x, y, end), inward, room)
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
    let mut out = Vec::new();
    let inset = d.cover + d.diameter / 2.0;
    for axis in 0..2 {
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
        let bays = (span / d.spacing + 1.0e-9).floor();
        let mut at = lo + inset + (span - bays * d.spacing) / 2.0;
        while at <= hi - inset + 1.0e-9 && out.len() < MAX_BARS {
            for [a, z] in crate::framing::scan(&flipped, at) {
                let (a, z) = (a + d.cover, z - d.cover);
                if z - a >= structural::LENGTH_RANGE.0 {
                    let point = |x: f64| if axis == 0 { [x, at] } else { [at, x] };
                    out.push(([point(a), point(z)], u8::from(axis == 1)));
                }
            }
            at += d.spacing;
        }
    }
    out.truncate(MAX_BARS);
    out
}

/// The height of a layer above the face the mesh lies at.
fn depth_of(d: &Rebar, layer: u8) -> f64 {
    d.cover + d.diameter * (0.5 + f64::from(layer))
}

/// The mesh in a foundation: in the pad of a footing or cap, in each run of a strip, in a raft.
fn foundation_mesh(snapshot: &Snapshot, d: &Rebar, host: &Object) -> Vec<Bar> {
    use crate::foundation::{Foundation, FoundationKind};
    let Some((footing, body)) =
        Foundation::from_values(&host.values).zip(structural::body(snapshot, host))
    else {
        return Vec::new();
    };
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
    let (top, room) = (
        body.z.1 - stem,
        footing.thickness - 2.0 * d.cover - 2.0 * d.diameter,
    );
    if room <= 0.0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for ring in body.outlines.iter().take(rings) {
        let &[a, b, ..] = ring.as_slice() else {
            continue;
        };
        // The bars run along and across the first side.
        let side = (b[0] - a[0]).hypot(b[1] - a[1]);
        if side <= 0.0 {
            continue;
        }
        let (c, s) = ((b[0] - a[0]) / side, (b[1] - a[1]) / side);
        let local: Vec<[f64; 2]> = ring
            .iter()
            .map(|p| {
                let (x, y) = (p[0] - a[0], p[1] - a[1]);
                [c * x + s * y, c * y - s * x]
            })
            .collect();
        for ([p, q], layer) in grid(d, &[local]) {
            let (z, inward) = match d.face {
                MeshFace::First => (top - footing.thickness + depth_of(d, layer), Vector3::z()),
                MeshFace::Second => (top - depth_of(d, layer), -Vector3::z()),
            };
            let point = |p: [f64; 2]| {
                Point3::new(a[0] + c * p[0] - s * p[1], a[1] + s * p[0] + c * p[1], z)
            };
            out.push(d.bent(point(p), point(q), inward, room));
        }
    }
    out
}

fn mesh(snapshot: &Snapshot, d: &Rebar, host: &Object) -> Vec<Bar> {
    if crate::spatial::type_of(snapshot, host.id).as_deref() == Some(FLOOR) {
        // shortcut: level floors only; follow the slope plane when sloped slabs are reinforced.
        let Some(floor) = crate::floor::Derived::of(snapshot, host).filter(|f| f.arrow.is_none())
        else {
            return Vec::new();
        };
        let thickness = floor.floor.thickness;
        let room = thickness - 2.0 * d.cover - 2.0 * d.diameter;
        return grid(d, &floor.boundary.loops)
            .into_iter()
            .map(|([a, b], layer)| {
                let (z, inward) = match d.face {
                    MeshFace::First => (floor.top - thickness + depth_of(d, layer), Vector3::z()),
                    MeshFace::Second => (floor.top - depth_of(d, layer), -Vector3::z()),
                };
                let at = |p: [f64; 2]| Point3::new(p[0], p[1], z);
                d.bent(at(a), at(b), inward, room.max(0.0))
            })
            .collect();
    }
    // shortcut: straight walls only; bend the bars when curved walls are reinforced.
    let Some(wall) = crate::wall::Wall::of(snapshot, host).filter(|w| !w.is_arc()) else {
        return Vec::new();
    };
    let length = wall.length();
    let base = structural::level_of(snapshot, host).unwrap_or(0.0) + wall.base_offset;
    let along = [
        (wall.end[0] - wall.start[0]) / length,
        (wall.end[1] - wall.start[1]) / length,
    ];
    let (first, last) = wall.extent();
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
    grid(d, &loops)
        .into_iter()
        .map(|([a, b], layer)| {
            let offset = match d.face {
                MeshFace::First => first + depth_of(d, layer),
                MeshFace::Second => last - depth_of(d, layer),
            };
            let point = |p: [f64; 2]| {
                Point3::new(
                    wall.start[0] + along[0] * p[0] - along[1] * offset,
                    wall.start[1] + along[1] * p[0] + along[0] * offset,
                    base + p[1],
                )
            };
            let across = Vector3::new(-along[1], along[0], 0.0);
            let inward = match d.face {
                MeshFace::First => across,
                MeshFace::Second => -across,
            };
            let room = last - first - 2.0 * d.cover - 2.0 * d.diameter;
            d.bent(point(a), point(b), inward, room.max(0.0))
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
    let mut out = match (d.layout, kind.as_deref()) {
        (BarLayout::Longitudinal | BarLayout::Ties, Some(COLUMN | BEAM)) => {
            cage(snapshot, &d, &host)
        }
        (BarLayout::Mesh, Some(FLOOR | WALL)) => mesh(snapshot, &d, &host),
        (BarLayout::Mesh, Some(FOUNDATION)) => foundation_mesh(snapshot, &d, &host),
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
    host.targets = [COLUMN, BEAM, FLOOR, WALL, FOUNDATION]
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

/// The fields a set got later: its bends, how far its bars run past the host, and the spiral.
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
                hosts: Vec::new(),
            });
            line.bars += 1;
            if line.sets.last() != Some(&object.id) {
                line.sets.push(object.id);
                if !line.hosts.contains(&d.host) {
                    line.hosts.push(d.host);
                }
            }
        }
    }
    let mut out: Vec<Position> = found.into_values().collect();
    for (number, line) in (1..).zip(&mut out) {
        line.number = number;
    }
    out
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
