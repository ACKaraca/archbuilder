//! Structural elements: columns and beams, and the one derived form every structural kind gives
//! the views, the picking, the exports and the quantities ([`body`]).
//!
//! A column stands on its storey's level at a plan point, up to a named level, to the underside of
//! a floor, or to a height. A beam runs between two plan points at heights above its storey's
//! level. Both take their cross section from an `archbuilder.section_type`
//! ([`crate::profile`]). Nothing derived is stored: the body, the cut of a beam end against the
//! column it lands on, lengths, volumes and masses follow from the records each time.

use arc_base::ObjectId;
use arc_base::math::{Point3, Vector3};
use arc_doc::{Bound, Cardinality, FieldDecl, Object, OnDelete, Snapshot, Value, ValueType};
use arc_geom::Polyhedron;

use crate::foundation::Foundation;
use crate::framing::{BeamSystem, Truss};
use crate::profile::{self, Section, Shape};
use crate::spatial;
use crate::transform::{Xform, sin_cos};
use crate::types::{
    self, BEAM, BEAM_SYSTEM, COLUMN, CONNECTION, FLOOR, FOUNDATION, REBAR, SECTION_TYPE, TRUSS,
    angle_field, beam, coded_field, column, length_field, name_field, optional_level, pinned_field,
    real, reference_to,
};

/// The structural element kinds: what [`body`] reads.
pub const KINDS: [&str; 7] = [
    COLUMN,
    BEAM,
    FOUNDATION,
    BEAM_SYSTEM,
    TRUSS,
    REBAR,
    CONNECTION,
];

/// The range of a column's height and of a beam's length, in meters.
pub const LENGTH_RANGE: (f64, f64) = (0.01, 1000.0);
/// The range of the offsets of bases, tops and beam ends from a level, in meters.
pub const OFFSET_RANGE: (f64, f64) = (-1000.0, 1000.0);
/// The range of an end extension of a beam, in meters.
pub const EXTENSION_RANGE: (f64, f64) = (-10.0, 10.0);
/// The range of how far the top of a column stands from its base along x or y.
pub const LEAN_RANGE: (f64, f64) = (-1000.0, 1000.0);
/// The farthest the top of a column stands from its base in plan, as a multiple of its height.
pub const MAX_LEAN: f64 = 2.0;
/// The range of how far the middle of a beam lies from the line between its ends.
pub const BEND_RANGE: (f64, f64) = (-500.0, 500.0);
/// The range of the size and the depth of a capital or a drop panel, in meters.
pub const CAPITAL_RANGE: (f64, f64) = (0.01, 20.0);
/// The range of the width and the height of a hole through a beam, in meters.
pub const HOLE_RANGE: (f64, f64) = (0.01, 20.0);
/// The range of the height of a hole from the middle of the section, in meters.
const HOLE_RANGE_UP: (f64, f64) = (-HOLE_RANGE.1, HOLE_RANGE.1);
/// The most holes through one beam.
pub const MAX_HOLES: usize = 100;
/// The most kinks of one beam.
pub const MAX_KINKS: usize = 20;
/// Where a kink can be, as a part of the plan line.
pub const KINK_PARTS: (f64, f64) = (0.01, 0.99);
/// The sides of the polygon a round hole is made of.
const HOLE_SIDES: u32 = 24;
/// A column that leans, or a beam that bends, by less than this is straight.
const STRAIGHT: f64 = 1.0e-6;
/// The farthest a chord may lie from the arc of a bent beam.
const CHORD: f64 = 0.01;
/// The height of a column without a level above and without a height, in meters.
pub const DEFAULT_HEIGHT: f64 = 3.0;
/// The most columns a beam end is checked against.
const MAX_SUPPORTS: usize = 20_000;

coded! {
    /// What a column carries.
    ColumnUsage {
        /// Gravity loads only.
        #[default]
        Gravity = 0, "gravity";
        /// Part of the lateral system.
        Lateral = 1, "lateral";
    }
}

coded! {
    /// Which point of the section's bounding box stands on the insertion point of a column.
    Justification {
        /// The middle.
        #[default]
        Center = 0, "center";
        /// The middle of the left face.
        Left = 1, "left";
        /// The middle of the right face.
        Right = 2, "right";
        /// The middle of the front face.
        Front = 3, "front";
        /// The middle of the back face.
        Back = 4, "back";
        /// The front left corner.
        FrontLeft = 5, "front_left";
        /// The front right corner.
        FrontRight = 6, "front_right";
        /// The back left corner.
        BackLeft = 7, "back_left";
        /// The back right corner.
        BackRight = 8, "back_right";
    }
}

impl Justification {
    /// The named point as a fraction of the half width and half depth.
    const fn sides(self) -> (f64, f64) {
        match self {
            Self::Center => (0.0, 0.0),
            Self::Left => (-1.0, 0.0),
            Self::Right => (1.0, 0.0),
            Self::Front => (0.0, -1.0),
            Self::Back => (0.0, 1.0),
            Self::FrontLeft => (-1.0, -1.0),
            Self::FrontRight => (1.0, -1.0),
            Self::BackLeft => (-1.0, 1.0),
            Self::BackRight => (1.0, 1.0),
        }
    }
}

coded! {
    /// What a beam does.
    BeamUsage {
        /// A main beam on columns or walls.
        #[default]
        Girder = 0, "girder";
        /// A secondary beam.
        Joist = 1, "joist";
        /// A roof member carrying the covering.
        Purlin = 2, "purlin";
        /// A tie.
        Tie = 3, "tie";
        /// A beam at foundation level that ties footings.
        Grade = 4, "grade";
        /// A diagonal member that braces the frame.
        Brace = 5, "brace";
        /// A beam over a door, a window or another opening of a wall.
        Lintel = 6, "lintel";
        /// A member that holds back the sides of a pit: an anchor or a beam on its piles. It is no
        /// part of the frame of the building.
        Shoring = 7, "shoring";
    }
}

coded! {
    /// Which height of the section a beam's end heights name.
    VerticalJustification {
        /// The top of the section.
        #[default]
        Top = 0, "top";
        /// The middle of the section.
        Center = 1, "center";
        /// The bottom of the section.
        Bottom = 2, "bottom";
    }
}

coded! {
    /// Which side of the section a beam's plan line runs along, looking from start to end.
    LateralJustification {
        /// The middle.
        #[default]
        Center = 0, "center";
        /// The left face.
        Left = 1, "left";
        /// The right face.
        Right = 2, "right";
    }
}

/// How a column widens under the slab it carries: a capital, a drop panel over it, or both. A size
/// of 0 leaves the part out.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Capital {
    /// The larger side of the capital at its top: the section, scaled.
    pub size: f64,
    /// Its height.
    pub depth: f64,
    /// The side of the square drop panel.
    pub drop_size: f64,
    /// Its thickness.
    pub drop_depth: f64,
}

impl Capital {
    /// The capital and the drop panel, each `None` when it has no size.
    fn parts(self) -> [Option<(f64, f64)>; 2] {
        [(self.size, self.depth), (self.drop_size, self.drop_depth)]
            .map(|(size, depth)| (size > 0.0 && depth > 0.0).then_some((size, depth)))
    }

    /// The height of both parts.
    #[must_use]
    pub fn height(self) -> f64 {
        self.parts().iter().flatten().map(|p| p.1).sum()
    }
}

/// A hole through a beam from side to side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hole {
    /// The distance of its middle from the beam's start point.
    pub along: f64,
    /// The height of its middle above the middle of the section.
    pub up: f64,
    /// Its width; the diameter of a round one.
    pub width: f64,
    /// Its height; not read for a round one.
    pub height: f64,
    /// Whether it is round.
    pub round: bool,
}

/// The authored data of a column, lengths in meters.
#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    /// The insertion point.
    pub at: [f64; 2],
    /// The rotation of the section, in radians from the x axis.
    pub rotation: f64,
    /// The base above the storey's level.
    pub base_offset: f64,
    /// The level the column goes up to.
    pub top_level: Option<ObjectId>,
    /// The top above that level.
    pub top_offset: f64,
    /// The height when there is no top level and no floor above.
    pub height: f64,
    /// The section type.
    pub section: ObjectId,
    /// Which point of the section stands on `at`.
    pub justification: Justification,
    /// The usage.
    pub usage: ColumnUsage,
    /// The floor whose underside the column reaches.
    pub top_host: Option<ObjectId>,
    /// How far the top stands from the base in plan; zero for an upright column.
    pub lean: [f64; 2],
    /// Its widening at the top.
    pub capital: Capital,
}

fn reference(values: &[Option<Value>], at: usize) -> Option<ObjectId> {
    match values.get(at) {
        Some(Some(Value::Reference(id))) => Some(*id),
        _ => None,
    }
}

pub(crate) fn radians(values: &[Option<Value>], at: usize) -> f64 {
    match values.get(at) {
        Some(Some(Value::Quantity(q))) => q.value(),
        _ => 0.0,
    }
}

fn within(v: f64, (lo, hi): (f64, f64)) -> bool {
    v.is_finite() && v >= lo && v <= hi
}

/// A point where the axis of a beam breaks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kink {
    /// Where it is, as a part of the plan line from the start to the end.
    pub part: f64,
    /// How far the axis lies above the line between the ends there.
    pub up: f64,
    /// How far it lies to the left of that line in plan, seen from the start.
    pub side: f64,
}

/// The kinks of a beam's record, in the order of their places.
fn kinks_of(values: &[Option<Value>]) -> Vec<Kink> {
    let Some(Some(Value::List(items))) = values.get(beam::KINKS) else {
        return Vec::new();
    };
    let mut out: Vec<Kink> = items
        .iter()
        .take(MAX_KINKS)
        .filter_map(|item| {
            let Value::Record(r) = item else { return None };
            let Some(Some(Value::F64(part))) = r.first() else {
                return None;
            };
            Some(Kink {
                part: *part,
                up: types::meters(r, 1)?,
                side: types::meters(r, 2)?,
            })
        })
        .collect();
    out.sort_by(|a, b| a.part.total_cmp(&b.part));
    out
}

/// The value of the field that keeps `kinks`; `None` without any.
#[must_use]
pub fn kinks_value(kinks: &[Kink]) -> Option<Value> {
    (!kinks.is_empty()).then(|| {
        Value::List(
            kinks
                .iter()
                .map(|k| {
                    Value::Record(vec![
                        Some(Value::F64(k.part)),
                        Some(types::length(k.up)),
                        Some(types::length(k.side)),
                    ])
                })
                .collect(),
        )
    })
}

/// The holes of a beam's record.
fn holes_of(values: &[Option<Value>]) -> Vec<Hole> {
    let Some(Some(Value::List(items))) = values.get(beam::HOLES) else {
        return Vec::new();
    };
    items
        .iter()
        .take(MAX_HOLES)
        .filter_map(|item| {
            let Value::Record(r) = item else { return None };
            Some(Hole {
                along: types::meters(r, 0)?,
                up: types::meters(r, 1)?,
                width: types::meters(r, 2)?,
                height: types::meters(r, 3)?,
                round: matches!(r.get(4), Some(Some(Value::Bool(true)))),
            })
        })
        .collect()
}

/// The value of the field that keeps `holes`; `None` without any.
#[must_use]
pub fn holes_value(holes: &[Hole]) -> Option<Value> {
    let l = |v| Some(types::length(v));
    (!holes.is_empty()).then(|| {
        Value::List(
            holes
                .iter()
                .map(|h| {
                    Value::Record(vec![
                        l(h.along),
                        l(h.up),
                        l(h.width),
                        l(h.height),
                        Some(Value::Bool(h.round)),
                    ])
                })
                .collect(),
        )
    })
}

impl Column {
    /// The column of a record's field values.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        let m = |at| types::meters(values, at);
        Some(Self {
            at: [m(column::X)?, m(column::Y)?],
            rotation: radians(values, column::ROTATION),
            base_offset: m(column::BASE_OFFSET).unwrap_or(0.0),
            top_level: reference(values, column::TOP_LEVEL),
            top_offset: m(column::TOP_OFFSET).unwrap_or(0.0),
            height: m(column::HEIGHT).unwrap_or(DEFAULT_HEIGHT),
            section: reference(values, column::SECTION)?,
            justification: Justification::of_field(values, column::JUSTIFICATION),
            usage: ColumnUsage::of_field(values, column::USAGE),
            top_host: reference(values, column::TOP_HOST),
            lean: [column::LEAN_X, column::LEAN_Y].map(|k| m(k).unwrap_or(0.0)),
            capital: Capital {
                size: m(column::CAPITAL_SIZE).unwrap_or(0.0),
                depth: m(column::CAPITAL_DEPTH).unwrap_or(0.0),
                drop_size: m(column::DROP_SIZE).unwrap_or(0.0),
                drop_depth: m(column::DROP_DEPTH).unwrap_or(0.0),
            },
        })
    }

    /// The field values of a record of this column named `name`.
    #[must_use]
    pub fn values(&self, name: &str) -> Vec<Option<Value>> {
        let l = |v| Some(types::length(v));
        vec![
            Some(Value::String(name.to_owned())),
            l(self.at[0]),
            l(self.at[1]),
            Some(types::angle(self.rotation)),
            l(self.base_offset),
            self.top_level.map(Value::Reference),
            l(self.top_offset),
            l(self.height),
            Some(Value::Reference(self.section)),
            Some(Value::Enum(self.justification.code())),
            Some(Value::Enum(self.usage.code())),
            self.top_host.map(Value::Reference),
        ]
    }

    /// Whether every size is finite and in its range.
    #[must_use]
    pub fn sizes_ok(&self) -> bool {
        self.at.iter().all(|v| within(*v, types::COORDINATE_RANGE))
            && self.rotation.is_finite()
            && within(self.base_offset, OFFSET_RANGE)
            && within(self.top_offset, OFFSET_RANGE)
            && within(self.height, LENGTH_RANGE)
            && self.lean.iter().all(|v| within(*v, LEAN_RANGE))
    }

    /// Whether the column stands out of plumb.
    #[must_use]
    pub fn leans(&self) -> bool {
        self.lean[0].hypot(self.lean[1]) > STRAIGHT
    }

    /// The column under the plane motion `xf`.
    #[must_use]
    pub fn moved(&self, xf: &Xform) -> Self {
        let (s, c) = sin_cos(self.rotation);
        let at = xf.point(self.at);
        let ahead = xf.point([self.at[0] + c, self.at[1] + s]);
        let justification = if xf.reflects() {
            use Justification as J;
            match self.justification {
                J::Left => J::Right,
                J::Right => J::Left,
                J::FrontLeft => J::FrontRight,
                J::FrontRight => J::FrontLeft,
                J::BackLeft => J::BackRight,
                J::BackRight => J::BackLeft,
                other => other,
            }
        } else {
            self.justification
        };
        // A reflection turns the section's width axis the other way: keep the depth axis.
        let turned = (ahead[1] - at[1]).atan2(ahead[0] - at[0]);
        let rotation = if xf.reflects() {
            turned + std::f64::consts::PI
        } else {
            turned
        };
        Self {
            at,
            rotation: rotation.sin().atan2(rotation.cos()),
            justification,
            lean: {
                let top = xf.point([self.at[0] + self.lean[0], self.at[1] + self.lean[1]]);
                [top[0] - at[0], top[1] - at[1]]
            },
            ..self.clone()
        }
    }

    /// The axes of the section in plan: across its width and along its depth.
    fn axes(&self) -> ([f64; 2], [f64; 2]) {
        let (s, c) = sin_cos(self.rotation);
        ([c, s], [-s, c])
    }

    /// The middle of the section in plan.
    #[must_use]
    pub fn center(&self, section: &Section) -> [f64; 2] {
        let (u, v) = self.axes();
        let (jx, jy) = self.justification.sides();
        let (a, b) = (jx * section.width / 2.0, jy * section.depth / 2.0);
        [
            self.at[0] - u[0] * a - v[0] * b,
            self.at[1] - u[1] * a - v[1] * b,
        ]
    }

    /// The plan outline of the section's loops.
    pub(crate) fn plan_loops(&self, section: &Section) -> Vec<Vec<[f64; 2]>> {
        let (u, v) = self.axes();
        let c = self.center(section);
        section
            .loops()
            .into_iter()
            .map(|ring| {
                ring.into_iter()
                    .map(|p| {
                        [
                            c[0] + u[0] * p[0] + v[0] * p[1],
                            c[1] + u[1] * p[0] + v[1] * p[1],
                        ]
                    })
                    .collect()
            })
            .collect()
    }

    /// The base and top elevations of the column standing on the storey at `level`; `None` when
    /// the top is not above the base.
    #[must_use]
    pub fn span(&self, snapshot: &Snapshot, level: f64) -> Option<(f64, f64)> {
        let base = level + self.base_offset;
        let floor = self
            .top_host
            .and_then(|id| spatial::get(snapshot, id))
            .filter(|o| spatial::type_of(snapshot, o.id).as_deref() == Some(FLOOR))
            .and_then(|o| crate::floor::Derived::of(snapshot, &o))
            .map(|f| f.z_range().0);
        let named = self
            .top_level
            .and_then(|id| spatial::get(snapshot, id))
            .and_then(|o| types::meters(&o.values, types::level::ELEVATION))
            .map(|e| e + self.top_offset);
        let top = floor.or(named).unwrap_or(base + self.height);
        (top >= base + LENGTH_RANGE.0).then_some((base, top))
    }
}

/// The authored data of a beam, lengths in meters.
#[derive(Debug, Clone, PartialEq)]
pub struct Beam {
    /// The start of the plan line.
    pub start: [f64; 2],
    /// The end of the plan line.
    pub end: [f64; 2],
    /// The height of the start above the storey's level.
    pub start_z: f64,
    /// The height of the end above the storey's level.
    pub end_z: f64,
    /// The roll of the section about the axis, in radians.
    pub rotation: f64,
    /// Which height of the section the end heights name.
    pub justify_z: VerticalJustification,
    /// Which side of the section runs on the plan line.
    pub justify_y: LateralJustification,
    /// How far the start reaches past its point (negative: stops short).
    pub start_extension: f64,
    /// How far the end reaches past its point.
    pub end_extension: f64,
    /// The usage.
    pub usage: BeamUsage,
    /// The section type.
    pub section: ObjectId,
    /// Whether an end that lands on a column is cut back to the column's face.
    pub cut_back: bool,
    /// How far the middle of the axis lies from the line between its ends in plan, on an arc;
    /// positive to the left of the direction from start to end, zero for a straight beam.
    pub bend: f64,
    /// The holes through a straight beam.
    pub holes: Vec<Hole>,
    /// The points where a beam that is not on an arc breaks, from the start.
    pub kinks: Vec<Kink>,
}

impl Beam {
    /// The beam of a record's field values.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        let m = |at| types::meters(values, at);
        Some(Self {
            start: [m(beam::START_X)?, m(beam::START_Y)?],
            end: [m(beam::END_X)?, m(beam::END_Y)?],
            start_z: m(beam::START_Z).unwrap_or(0.0),
            end_z: m(beam::END_Z).unwrap_or(0.0),
            rotation: radians(values, beam::ROTATION),
            justify_z: VerticalJustification::of_field(values, beam::JUSTIFY_Z),
            justify_y: LateralJustification::of_field(values, beam::JUSTIFY_Y),
            start_extension: m(beam::START_EXTENSION).unwrap_or(0.0),
            end_extension: m(beam::END_EXTENSION).unwrap_or(0.0),
            usage: BeamUsage::of_field(values, beam::USAGE),
            section: reference(values, beam::SECTION)?,
            cut_back: !matches!(values.get(beam::CUT_BACK), Some(Some(Value::Bool(false)))),
            bend: m(beam::BEND).unwrap_or(0.0),
            holes: holes_of(values),
            kinks: kinks_of(values),
        })
    }

    /// The field values of a record of this beam named `name`.
    #[must_use]
    pub fn values(&self, name: &str) -> Vec<Option<Value>> {
        let l = |v| Some(types::length(v));
        vec![
            Some(Value::String(name.to_owned())),
            l(self.start[0]),
            l(self.start[1]),
            l(self.end[0]),
            l(self.end[1]),
            l(self.start_z),
            l(self.end_z),
            Some(types::angle(self.rotation)),
            Some(Value::Enum(self.justify_z.code())),
            Some(Value::Enum(self.justify_y.code())),
            l(self.start_extension),
            l(self.end_extension),
            Some(Value::Enum(self.usage.code())),
            Some(Value::Reference(self.section)),
            Some(Value::Bool(self.cut_back)),
        ]
    }

    /// The length of the axis from point to point, before cuts and extensions.
    #[must_use]
    pub fn axis_length(&self) -> f64 {
        (self.end[0] - self.start[0])
            .hypot(self.end[1] - self.start[1])
            .hypot(self.end_z - self.start_z)
    }

    /// Whether every size is finite and in its range.
    #[must_use]
    pub fn sizes_ok(&self) -> bool {
        self.start
            .iter()
            .chain(&self.end)
            .all(|v| within(*v, types::COORDINATE_RANGE))
            && within(self.start_z, OFFSET_RANGE)
            && within(self.end_z, OFFSET_RANGE)
            && self.rotation.is_finite()
            && within(self.start_extension, EXTENSION_RANGE)
            && within(self.end_extension, EXTENSION_RANGE)
            && within(self.axis_length(), LENGTH_RANGE)
            && self.bend.abs() <= self.plan_length() / 2.0 + STRAIGHT
            && self.kinks.iter().all(|k| {
                within(k.part, KINK_PARTS)
                    && within(k.up, OFFSET_RANGE)
                    && within(k.side, BEND_RANGE)
            })
            && self
                .kinks
                .windows(2)
                .all(|k| k[1].part - k[0].part >= KINK_PARTS.0 - 1.0e-9)
    }

    /// Whether the axis is one straight line.
    #[must_use]
    pub fn is_straight(&self) -> bool {
        self.bend.abs() <= STRAIGHT && self.kinks.is_empty()
    }

    /// The distance between the ends in plan.
    #[must_use]
    pub fn plan_length(&self) -> f64 {
        (self.end[0] - self.start[0]).hypot(self.end[1] - self.start[1])
    }

    /// The axis from point to point on the storey at `level`, before cuts and extensions: the two
    /// ends, or the points of the arc, no chord of it farther than [`CHORD`] from the curve.
    #[must_use]
    pub fn axis(&self, level: f64) -> Vec<Point3> {
        if self.bend.abs() <= STRAIGHT && !self.kinks.is_empty() {
            let run = [self.end[0] - self.start[0], self.end[1] - self.start[1]];
            let long = self.plan_length().max(STRAIGHT);
            let at = |part: f64, up: f64, side: f64| {
                Point3::new(
                    self.start[0] + run[0] * part - run[1] / long * side,
                    self.start[1] + run[1] * part + run[0] / long * side,
                    level + self.start_z + (self.end_z - self.start_z) * part + up,
                )
            };
            return std::iter::once(at(0.0, 0.0, 0.0))
                .chain(self.kinks.iter().map(|k| at(k.part, k.up, k.side)))
                .chain([at(1.0, 0.0, 0.0)])
                .collect();
        }
        let mut plan = if self.bend.abs() > STRAIGHT {
            let bulge = -2.0 * self.bend / self.plan_length().max(STRAIGHT);
            crate::floor::flatten_edge(self.start, self.end, bulge, CHORD)
        } else {
            vec![self.start]
        };
        plan.push(self.end);
        #[allow(clippy::cast_precision_loss, reason = "a small count")]
        let last = (plan.len() - 1) as f64;
        plan.iter()
            .enumerate()
            .map(|(k, p)| {
                #[allow(clippy::cast_precision_loss, reason = "a small count")]
                let t = k as f64 / last;
                let z = self.start_z + (self.end_z - self.start_z) * t;
                Point3::new(p[0], p[1], level + z)
            })
            .collect()
    }

    /// The beam under the plane motion `xf`.
    #[must_use]
    pub fn moved(&self, xf: &Xform) -> Self {
        let mut kinks = self.kinks.clone();
        let (rotation, justify_y, bend) = if xf.reflects() {
            for k in &mut kinks {
                k.side = -k.side;
            }
            use LateralJustification as J;
            let other = match self.justify_y {
                J::Left => J::Right,
                J::Right => J::Left,
                J::Center => J::Center,
            };
            (-self.rotation, other, -self.bend)
        } else {
            (self.rotation, self.justify_y, self.bend)
        };
        Self {
            start: xf.point(self.start),
            end: xf.point(self.end),
            rotation,
            justify_y,
            bend,
            kinks,
            ..self.clone()
        }
    }
}

/// What a structural element is in space, derived each time.
#[derive(Debug, Clone)]
pub struct Body {
    /// The solids.
    pub solids: Vec<Polyhedron>,
    /// The closed plan outlines, by which the element is picked.
    pub outlines: Vec<Vec<[f64; 2]>>,
    /// The axis lines drawn in plan.
    pub lines: Vec<[[f64; 2]; 2]>,
    /// The lowest and highest elevation.
    pub z: (f64, f64),
    /// The length along the axis, in meters.
    pub length: f64,
    /// The area of the cross section, in square meters.
    pub area: f64,
    /// The volume of material, in cubic meters.
    pub volume: f64,
    /// The section.
    pub section: Section,
    /// The ends of the axis the section is swept along, and the direction of its width.
    pub frame: (Point3, Point3, Vector3),
    /// The axis of a body that is not its section extruded square to it: the points of a bent
    /// beam, the two ends of a leaning column, whose foot and head are level. Empty for others.
    pub path: Vec<Point3>,
    /// Whether the solids are more or less than the section along the axis: a capital, a hole.
    pub shaped: bool,
}

/// A direction of the section of a leaning column, slid along its axis `w` into the level plane.
fn level(d: Vector3, w: Vector3) -> Vector3 {
    d - w * (d.z / w.z)
}

impl Body {
    /// The outlines of the foot and the head of a leaning column; `None` for another body.
    #[must_use]
    pub fn foot_and_head(&self) -> Option<[Vec<[f64; 2]>; 2]> {
        let (&[from, to], u) = (self.path.as_slice(), self.frame.2) else {
            return None;
        };
        let w = (to - from).try_normalize(1.0e-12)?;
        let (a, b) = (level(u, w), level(w.cross(&u), w));
        let outer = self.section.loops().into_iter().next()?;
        Some([from, to].map(|at| {
            outer
                .iter()
                .map(|p| at + a * p[0] + b * p[1])
                .map(|p| [p.x, p.y])
                .collect()
        }))
    }

    /// The mass, in kilograms.
    #[must_use]
    pub fn mass(&self) -> f64 {
        self.volume * self.section.class.density()
    }
}

/// The section of the section type `id`.
#[must_use]
pub fn section(snapshot: &Snapshot, id: ObjectId) -> Option<Section> {
    if spatial::type_of(snapshot, id).as_deref() != Some(SECTION_TYPE) {
        return None;
    }
    let object = spatial::get(snapshot, id)?;
    Section::from_values(&object.values).filter(Section::sizes_ok)
}

/// The elevation of the level of the storey that owns `object`.
#[must_use]
pub fn level_of(snapshot: &Snapshot, object: &Object) -> Option<f64> {
    let storey = object
        .header
        .owner
        .and_then(|s| spatial::get(snapshot, s))?;
    Some(spatial::storey_elevation(snapshot, &storey))
}

/// The corners of the convex hull of `points`, counterclockwise.
#[must_use]
pub fn convex_hull(mut points: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let cross = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| {
        (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
    };
    let half = |it: &mut dyn Iterator<Item = [f64; 2]>| {
        let mut out: Vec<[f64; 2]> = Vec::new();
        for p in it {
            while let [.., a, b] = out.as_slice()
                && cross(*a, *b, p) <= 1.0e-12
            {
                out.pop();
            }
            out.push(p);
        }
        out.pop();
        out
    };
    let mut hull = half(&mut points.iter().copied());
    hull.extend(half(&mut points.iter().rev().copied()));
    hull
}

/// How far the ray from `from` along the unit `dir` runs until it leaves the convex polygon
/// `ring` that holds `from`; `None` when `from` is outside it.
fn exit_distance(ring: &[[f64; 2]], from: [f64; 2], dir: [f64; 2]) -> Option<f64> {
    let mut far = f64::INFINITY;
    for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        let edge = [b[0] - a[0], b[1] - a[1]];
        let len = edge[0].hypot(edge[1]);
        if len < 1.0e-9 {
            continue;
        }
        // The outward normal of a counterclockwise ring.
        let n = [edge[1] / len, -edge[0] / len];
        let inside = n[0] * (a[0] - from[0]) + n[1] * (a[1] - from[1]);
        if inside < -0.01 {
            return None;
        }
        let toward = n[0] * dir[0] + n[1] * dir[1];
        if toward > 1.0e-9 {
            far = far.min(inside.max(0.0) / toward);
        }
    }
    far.is_finite().then_some(far)
}

/// How far a beam end at `at`, at elevation `z`, running toward `dir`, lies inside a column.
fn support_depth(snapshot: &Snapshot, at: [f64; 2], z: f64, dir: [f64; 2]) -> f64 {
    let mut depth = 0.0_f64;
    for object in spatial::objects(snapshot, COLUMN).iter().take(MAX_SUPPORTS) {
        let Some(c) = Column::from_values(&object.values) else {
            continue;
        };
        // Cheap rejection before the section is read.
        if (c.at[0] - at[0]).hypot(c.at[1] - at[1]) > 2.0 * profile::SIZE_RANGE.1 {
            continue;
        }
        let Some(s) = section(snapshot, c.section) else {
            continue;
        };
        if (c.at[0] - at[0]).hypot(c.at[1] - at[1]) > s.width + s.depth {
            continue;
        }
        let Some(level) = level_of(snapshot, object) else {
            continue;
        };
        let Some((base, top)) = c.span(snapshot, level) else {
            continue;
        };
        if z < base - 0.01 || z > top + 0.01 {
            continue;
        }
        let mut outer = c.plan_loops(&s).into_iter().next().unwrap_or_default();
        let share = ((z - base) / (top - base)).clamp(0.0, 1.0);
        for p in &mut outer {
            *p = [p[0] + c.lean[0] * share, p[1] + c.lean[1] * share];
        }
        if let Some(d) = exit_distance(&convex_hull(outer), at, dir) {
            depth = depth.max(d);
        }
    }
    depth
}

fn column_body(snapshot: &Snapshot, object: &Object) -> Option<Body> {
    let c = Column::from_values(&object.values)?;
    let s = section(snapshot, c.section)?;
    let (base, top) = c.span(snapshot, level_of(snapshot, object)?)?;
    let center = c.center(&s);
    let (u, v) = c.axes();
    let from = Point3::new(center[0], center[1], base);
    let to = Point3::new(center[0], center[1], top);
    let across = Vector3::new(u[0], u[1], 0.0);
    if c.leans() {
        return leaning(
            s,
            from,
            to + Vector3::new(c.lean[0], c.lean[1], 0.0),
            across,
        );
    }
    let along = Vector3::new(v[0], v[1], 0.0);
    // A column too short for its capital has none.
    let widened = Some(c.capital.height()).filter(|h| *h > 0.0 && top - base - h > LENGTH_RANGE.0);
    let neck = top - widened.unwrap_or(0.0);
    let area = s.properties().area;
    let shaft = profile::sweep(
        &s.loops(),
        from,
        Point3::new(center[0], center[1], neck),
        across,
        along,
    );
    let mut body = Body {
        solids: vec![shaft.ok()?],
        outlines: c.plan_loops(&s),
        lines: Vec::new(),
        z: (base, top),
        length: top - base,
        area,
        volume: area * (neck - base),
        section: s,
        frame: (from, to, across),
        path: Vec::new(),
        shaped: widened.is_some(),
    };
    if widened.is_some() {
        widen(&mut body, c.capital, neck, (across, along))?;
    }
    Some(body)
}

/// Adds the capital and the drop panel over the neck at the elevation `neck` to an upright column;
/// the widest outline is drawn in plan.
fn widen(
    body: &mut Body,
    capital: Capital,
    mut neck: f64,
    (u, v): (Vector3, Vector3),
) -> Option<()> {
    let [head, drop] = capital.parts();
    let section = &body.section;
    let outer = section.loops().into_iter().next()?;
    let middle = body.frame.0;
    let ring = |outline: &[[f64; 2]], scale: f64, z: f64| -> Vec<Point3> {
        let at = Point3::new(middle.x, middle.y, z);
        outline
            .iter()
            .map(|p| at + u * (p[0] * scale) + v * (p[1] * scale))
            .collect()
    };
    let mut parts = Vec::new();
    if let Some((size, depth)) = head {
        let scale = (size / section.width.max(section.depth)).max(1.0);
        parts.push([ring(&outer, 1.0, neck), ring(&outer, scale, neck + depth)]);
        neck += depth;
    }
    if let Some((size, depth)) = drop {
        let half = size / 2.0;
        let square = [[-half, -half], [half, -half], [half, half], [-half, half]];
        parts.push([ring(&square, 1.0, neck), ring(&square, 1.0, neck + depth)]);
    }
    if let Some([_, top]) = parts.last() {
        let edges = top.iter().zip(top.iter().cycle().skip(1));
        body.lines = edges.map(|(a, b)| [[a.x, a.y], [b.x, b.y]]).collect();
    }
    for [low, high] in parts {
        let solid = profile::through(&[vec![low], vec![high]]).ok()?;
        body.volume += solid.volume();
        body.solids.push(solid);
    }
    Some(())
}

/// A column from `from` to `to`, which is not above it, cut level at both ends. Its section is
/// square to the axis, its width as near to `across` as that allows.
fn leaning(s: Section, from: Point3, to: Point3, across: Vector3) -> Option<Body> {
    let axis = to - from;
    let w = axis.try_normalize(1.0e-12).filter(|w| w.z > 0.01)?;
    let u = (across - w * across.dot(&w)).try_normalize(1.0e-12)?;
    let v = w.cross(&u);
    let solid = profile::sweep(&s.loops(), from, to, level(u, w), level(v, w)).ok()?;
    let (area, length) = (s.properties().area, axis.norm());
    let mut body = Body {
        solids: vec![solid],
        outlines: Vec::new(),
        lines: vec![[[from.x, from.y], [to.x, to.y]]],
        z: (from.z, to.z),
        length,
        area,
        volume: area * length,
        section: s,
        frame: (from, to, u),
        path: vec![from, to],
        shaped: false,
    };
    body.outlines = vec![convex_hull(body.foot_and_head()?.concat())];
    Some(body)
}

/// The directions of the width and the depth of a section on an axis along `w`: rolled by `roll`,
/// then as they are without the roll.
pub(crate) fn section_axes(w: Vector3, roll: f64) -> [Vector3; 4] {
    let up = if w.z.abs() > 0.999 {
        Vector3::y()
    } else {
        Vector3::z()
    };
    let v0 = (up - w * w.dot(&up)).normalize();
    let u0 = v0.cross(&w);
    let (sn, cs) = sin_cos(roll);
    [u0 * cs + v0 * sn, v0 * cs - u0 * sn, u0, v0]
}

/// Where the axis of the section lies from the line its justifications name, along the width and
/// the depth of a section that is not rolled.
fn justified(s: &Section, justify: (VerticalJustification, LateralJustification)) -> [f64; 2] {
    let dz = match justify.0 {
        VerticalJustification::Top => -s.depth / 2.0,
        VerticalJustification::Center => 0.0,
        VerticalJustification::Bottom => s.depth / 2.0,
    };
    // Looking from start to end, `u` points to the right.
    let dy = match justify.1 {
        LateralJustification::Center => 0.0,
        LateralJustification::Left => s.width / 2.0,
        LateralJustification::Right => -s.width / 2.0,
    };
    [dy, dz]
}

/// A member along the points `path` with mitered corners; the other arguments are those of
/// [`member`].
fn bent(
    s: &Section,
    path: &[Point3],
    roll: f64,
    justify: (VerticalJustification, LateralJustification),
) -> Option<Body> {
    let ways: Vec<Vector3> = path
        .windows(2)
        .map(|p| (p[1] - p[0]).try_normalize(1.0e-9))
        .collect::<Option<_>>()?;
    let [dy, dz] = justified(s, justify);
    // The point of the section `(x, y)`, or of the width without the roll, at each corner: moved
    // along the segment before it into the plane that halves the corner.
    let corner = |k: usize, x: f64, y: f64, rolled: bool| {
        let before = *ways.get(k.saturating_sub(1))?;
        let after = *ways.get(k).unwrap_or(&before);
        let [u, v, u0, v0] = section_axes(before, roll);
        let (u, v) = if rolled { (u, v) } else { (u0, v0) };
        let d = u0 * dy + v0 * dz + u * x + v * y;
        let n = before + if k == 0 { before } else { after };
        Some(*path.get(k)? + d - before * (d.dot(&n) / before.dot(&n)))
    };
    let along = |x: f64, y: f64, rolled: bool| -> Option<Vec<Point3>> {
        let line: Vec<Point3> = (0..path.len())
            .map(|k| corner(k, x, y, rolled))
            .collect::<Option<_>>()?;
        // A part shorter than its miters would run backward.
        line.windows(2)
            .zip(&ways)
            .all(|(p, w)| (p[1] - p[0]).dot(w) > 0.0)
            .then_some(line)
    };
    let axis = along(0.0, 0.0, true)?;
    for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        along(x * s.width / 2.0, y * s.depth / 2.0, true)?;
    }
    let rings: Vec<Vec<Vec<Point3>>> = (0..path.len())
        .map(|k| {
            s.loops()
                .iter()
                .map(|ring| ring.iter().map(|p| corner(k, p[0], p[1], true)).collect())
                .collect::<Option<_>>()
        })
        .collect::<Option<_>>()?;
    let solid = profile::through(&rings).ok()?;
    let plan = |p: &Point3| [p.x, p.y];
    let half = s.width / 2.0;
    let mut outline: Vec<[f64; 2]> = along(half, 0.0, false)?.iter().map(plan).collect();
    outline.extend(along(-half, 0.0, false)?.iter().rev().map(plan));
    let length = axis.windows(2).map(|p| (p[1] - p[0]).norm()).sum();
    let area = s.properties().area;
    let bounds = solid.bounding_box();
    Some(Body {
        z: (bounds.min().z, bounds.max().z),
        solids: vec![solid],
        outlines: vec![outline],
        lines: axis
            .windows(2)
            .map(|p| [plan(&p[0]), plan(&p[1])])
            .collect(),
        length,
        area,
        volume: area * length,
        section: s.clone(),
        frame: (
            *axis.first()?,
            *axis.last()?,
            section_axes(ways[0], roll)[0],
        ),
        path: axis,
        shaped: false,
    })
}

/// A straight member from `p0` to `p1` with the section `s` rolled by `roll`, `p0`-`p1` naming
/// the height and side of the section its justifications say.
#[must_use]
pub fn member(
    s: &Section,
    p0: Point3,
    p1: Point3,
    roll: f64,
    justify: (VerticalJustification, LateralJustification),
) -> Option<Body> {
    let axis = p1 - p0;
    let length = axis.norm();
    if !(length >= LENGTH_RANGE.0 && length.is_finite()) {
        return None;
    }
    let w = axis / length;
    let [u, v, u0, v0] = section_axes(w, roll);
    let [dy, dz] = justified(s, justify);
    let shift = v0 * dz + u0 * dy;
    let (a, b) = (p0 + shift, p1 + shift);
    let solid = profile::sweep(&s.loops(), a, b, u, v).ok()?;
    // Turned about its axis, a section covers more of the plan than its width.
    let (sn, cs) = sin_cos(roll);
    let half = u0 * ((s.width * cs.abs() + s.depth * sn.abs()) / 2.0);
    let plan = |p: Point3| [p.x, p.y];
    let bounds = solid.bounding_box();
    let outline = if w.z.abs() > 0.999 {
        convex_hull(solid.vertices().iter().map(|p| [p.x, p.y]).collect())
    } else {
        vec![
            plan(a + half),
            plan(b + half),
            plan(b - half),
            plan(a - half),
        ]
    };
    let area = s.properties().area;
    Some(Body {
        z: (bounds.min().z, bounds.max().z),
        solids: vec![solid],
        outlines: vec![outline],
        lines: vec![[plan(a), plan(b)]],
        length,
        area,
        volume: area * length,
        section: s.clone(),
        frame: (a, b, u),
        path: Vec::new(),
        shaped: false,
    })
}

impl Body {
    /// Whether the body is the prism over its one plan outline between its lowest and its
    /// highest elevation: an upright column, and a level beam of a rectangular section that
    /// is not turned about its axis. Such a body gives way to others by its plan.
    #[must_use]
    pub fn is_prism(&self) -> bool {
        let [outline] = self.outlines.as_slice() else {
            return false;
        };
        let plan = crate::floor::signed_area(outline).abs();
        let prism = plan * (self.z.1 - self.z.0);
        self.solids.len() == 1 && (prism - self.volume).abs() <= 1.0e-6 * prism.max(1.0e-9)
    }

    /// Whether the body stands or lies at an angle: a leaning column, and a straight beam that is
    /// sloped or turned about its axis. Its plan over its heights says more than its body, so it
    /// takes space from others by its [`Self::block`].
    #[must_use]
    pub fn is_slanted(&self) -> bool {
        const LEVEL: f64 = 1.0e-6;
        let (a, b, u) = self.frame;
        if self.path.len() > 2 {
            return false;
        }
        let Some(w) = (b - a).try_normalize(1.0e-12) else {
            return false;
        };
        let upright = w.z.abs() > 1.0 - LEVEL;
        let flat = w.z.abs() < LEVEL && (u.z.abs() < LEVEL || u.z.abs() > 1.0 - LEVEL);
        !upright && !flat
    }

    /// Whether other bodies can take space from the body: one straight piece.
    #[must_use]
    pub fn can_give(&self) -> bool {
        self.path.len() <= 2 && self.solids.len() == 1
    }

    /// The convex body around a straight member: the hull of its section along its axis, with the
    /// ends of the member. `None` for a member on an arc.
    #[must_use]
    pub fn block(&self) -> Option<crate::bodies::Block> {
        let (a, b, u) = self.frame;
        let w = (b - a)
            .try_normalize(1.0e-12)
            .filter(|_| self.path.len() <= 2)?;
        let v = w.cross(&u);
        // A leaning column is cut level at its ends, a beam square to its axis.
        let end = if self.path.len() == 2 {
            Vector3::z()
        } else {
            w
        };
        let hull = convex_hull(self.section.loops().into_iter().next()?);
        let mut planes = vec![(a, -end), (b, end)];
        // The hull runs counterclockwise: outside is to the right of each side.
        for (p, q) in hull.iter().zip(hull.iter().cycle().skip(1)) {
            let normal = u * (q[1] - p[1]) - v * (q[0] - p[0]);
            planes.push((a + u * p[0] + v * p[1], normal));
        }
        Some(crate::bodies::Block { planes })
    }
}

/// The ends of a beam after the cuts against columns and the extensions, in model coordinates, on
/// the storey at `level`.
#[must_use]
pub fn beam_ends(snapshot: &Snapshot, b: &Beam, level: f64) -> Option<(Point3, Point3)> {
    let p0 = Point3::new(b.start[0], b.start[1], level + b.start_z);
    let p1 = Point3::new(b.end[0], b.end[1], level + b.end_z);
    let axis = p1 - p0;
    let length = axis.norm();
    if length < LENGTH_RANGE.0 {
        return None;
    }
    let w = axis / length;
    let plan = axis.x.hypot(axis.y);
    let (mut c0, mut c1) = (0.0, 0.0);
    if b.cut_back && plan > 1.0e-6 {
        let dir = [axis.x / plan, axis.y / plan];
        let slope = length / plan;
        c0 = support_depth(snapshot, b.start, p0.z, dir) * slope;
        c1 = support_depth(snapshot, b.end, p1.z, [-dir[0], -dir[1]]) * slope;
    }
    let (t0, t1) = (c0 - b.start_extension, length - c1 + b.end_extension);
    (t1 - t0 >= LENGTH_RANGE.0).then(|| (p0 + w * t0, p0 + w * t1))
}

/// The path `path` without the length `cut` at its start, or longer by it where it is negative.
fn shortened(mut path: Vec<Point3>, mut cut: f64) -> Option<Vec<Point3>> {
    while let [a, b, ..] = *path.as_slice() {
        let d = b - a;
        let length = d.norm();
        if cut < length - LENGTH_RANGE.0 {
            path[0] = a + d * (cut / length);
            return Some(path);
        }
        cut -= length;
        path.remove(0);
    }
    None
}

/// The body of a beam on an arc or with kinks, with the cuts against columns and the extensions of
/// [`beam_ends`] measured along it.
fn arched(snapshot: &Snapshot, b: &Beam, s: &Section, level: f64) -> Option<Body> {
    // The radius of the axis; a section as wide as it would fold over at the middle.
    let half = b.plan_length() / 2.0;
    if b.bend.abs() > STRAIGHT
        && (half * half + b.bend * b.bend) / (2.0 * b.bend.abs()) <= s.width.max(s.depth)
    {
        return None;
    }
    let mut path = b.axis(level);
    for extension in [b.start_extension, b.end_extension] {
        let (p, q) = (*path.first()?, *path.get(1)?);
        let run = (q.x - p.x).hypot(q.y - p.y);
        let inside = if b.cut_back {
            let dir = [(q.x - p.x) / run, (q.y - p.y) / run];
            support_depth(snapshot, [p.x, p.y], p.z, dir) * (q - p).norm() / run
        } else {
            0.0
        };
        // The second turn is that of the other end, and turns the path back.
        path = shortened(path, inside - extension)?;
        path.reverse();
    }
    bent(s, &path, b.rotation, (b.justify_z, b.justify_y))
}

fn beam_body(snapshot: &Snapshot, object: &Object) -> Option<Body> {
    let b = Beam::from_values(&object.values)?;
    let s = section(snapshot, b.section)?;
    if !b.is_straight() {
        return arched(snapshot, &b, &s, level_of(snapshot, object)?);
    }
    let level = level_of(snapshot, object)?;
    let (p0, p1) = beam_ends(snapshot, &b, level)?;
    let mut body = member(&s, p0, p1, b.rotation, (b.justify_z, b.justify_y))?;
    let start = Point3::new(b.start[0], b.start[1], level + b.start_z);
    for hole in &b.holes {
        // A hole that no longer lies in the beam is left out.
        pierce(&mut body, start, hole);
    }
    Some(body)
}

/// Takes `hole` out of the straight beam `body`, the start point of which is `start`; says whether
/// it could.
fn pierce(body: &mut Body, start: Point3, hole: &Hole) -> bool {
    let (a, b, u) = body.frame;
    let Some(w) = (b - a).try_normalize(1.0e-12) else {
        return false;
    };
    let along = hole.along + (start - a).dot(&w);
    let half = [
        hole.width / 2.0,
        if hole.round { hole.width } else { hole.height } / 2.0,
    ];
    let reach = body.section.width / 2.0;
    let inside = along - half[0] > 0.0
        && along + half[0] < (b - a).norm()
        && hole.up.abs() + half[1] < body.section.depth / 2.0;
    if !inside {
        return false;
    }
    let outline: Vec<[f64; 2]> = if hole.round {
        (0..HOLE_SIDES)
            .map(|k| {
                let t = std::f64::consts::TAU * f64::from(k) / f64::from(HOLE_SIDES);
                [along + half[0] * t.cos(), hole.up + half[1] * t.sin()]
            })
            .collect()
    } else {
        [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]]
            .map(|[x, y]| [along + half[0] * x, hole.up + half[1] * y])
            .to_vec()
    };
    let [whole] = body.solids.as_slice() else {
        return false;
    };
    let tolerance = arc_base::Tolerance::DEFAULT;
    let cut = || -> arc_base::Result<Polyhedron> {
        let profile = crate::floor::Boundary::polygons(vec![outline]).region()?;
        let tool = arc_geom::PrismTool {
            profile: &profile,
            frame: arc_geom::PlaneFrame::new(a, w, w.cross(&u) * -1.0, &tolerance)?,
            start: -reach - 0.1,
            end: reach + 0.1,
            chord: 0.01,
            opening: 0,
            allow_split: false,
        };
        whole.subtract_prism(&tool, &tolerance, &arc_base::Limits::DEFAULT)
    };
    let Ok(solid) = cut() else {
        return false;
    };
    body.volume -= whole.volume() - solid.volume();
    body.solids = vec![solid];
    body.shaped = true;
    true
}

/// Whether `hole` can be made in the beam `object`.
#[must_use]
pub fn takes_hole(snapshot: &Snapshot, object: &Object, hole: &Hole) -> bool {
    let read = || {
        let b = Beam::from_values(&object.values).filter(Beam::is_straight)?;
        let level = level_of(snapshot, object)?;
        let start = Point3::new(b.start[0], b.start[1], level + b.start_z);
        Some((beam_body(snapshot, object)?, start))
    };
    read().is_some_and(|(mut body, start)| pierce(&mut body, start, hole))
}

/// The body of the structural element `object` without the space other bodies take from it by a
/// join or a cut (see [`crate::bodies`]); `None` for another kind or a record that cannot be read.
/// The views, the quantities and the exchange files read this one.
#[must_use]
pub fn body(snapshot: &Snapshot, object: &Object) -> Option<Body> {
    let body = plain_body(snapshot, object)?;
    Some(resolved(snapshot, object, body))
}

/// `body` without the space its takers take.
fn resolved(snapshot: &Snapshot, object: &Object, mut body: Body) -> Body {
    let prism = match spatial::type_of(snapshot, object.id).as_deref() {
        Some(COLUMN) => body.path.is_empty() && !body.shaped,
        Some(BEAM) => body.is_prism(),
        _ => return body,
    };
    let blocks = crate::bodies::blocks(snapshot, object.id);
    if !prism {
        if !body.can_give() {
            return body;
        }
        // A body that is no prism is cut by the takers as convex blocks.
        let blocks: Vec<_> = crate::bodies::takers(snapshot, object.id)
            .iter()
            .filter(|t| t.takes_from(0))
            .flat_map(crate::bodies::Taker::blocks)
            .chain(blocks)
            .collect();
        return without_blocks(body, &blocks);
    }
    let takers: Vec<crate::bodies::Taker> = crate::bodies::takers(snapshot, object.id)
        .into_iter()
        .filter(|t| t.takes_from(0))
        .collect();
    let [outline] = body.outlines.as_slice() else {
        return body;
    };
    let Some(region) = crate::bodies::region(outline).filter(|_| !takers.is_empty()) else {
        return without_blocks(body, &blocks);
    };
    let whole = body.z.1 - body.z.0;
    let plan = |r: &arc_geom::Region| {
        r.measure(&arc_base::Tolerance::DEFAULT)
            .map_or(0.0, |m| m.area)
    };
    let full = plan(&region) * whole;
    let mut parts = vec![(region, body.z.0, body.z.1)];
    for taker in &takers {
        parts = parts
            .into_iter()
            .flat_map(|(r, z0, z1)| crate::bodies::without(r, z0, z1, taker))
            .collect();
    }
    let mut solids = Vec::with_capacity(parts.len());
    let mut kept = 0.0;
    for (region, z0, z1) in &parts {
        let Ok(solid) = arc_geom::prism(
            region,
            *z0,
            z1 - z0,
            0.01,
            &arc_base::Tolerance::DEFAULT,
            &arc_base::Limits::DEFAULT,
        ) else {
            return body;
        };
        kept += plan(region) * (z1 - z0);
        solids.push(solid);
    }
    if full > 0.0 {
        // The section may be finer than its plan outline: the volume keeps its share.
        body.volume *= kept / full;
    }
    body.solids = solids;
    without_blocks(body, &blocks)
}

/// `body` without the space of `blocks`; the volume keeps the share of the solids that is left.
fn without_blocks(mut body: Body, blocks: &[crate::bodies::Block]) -> Body {
    if blocks.is_empty() {
        return body;
    }
    let total = |solids: &[Polyhedron]| solids.iter().map(Polyhedron::volume).sum::<f64>();
    let whole = total(&body.solids);
    for block in blocks {
        body.solids = body.solids.iter().flat_map(|s| block.cut_from(s)).collect();
    }
    if whole > 0.0 {
        body.volume *= total(&body.solids) / whole;
    }
    body
}

/// The body of the structural element `object` as its record alone makes it, before joins and
/// cuts; `None` for another kind or a record that cannot be read.
#[must_use]
pub fn plain_body(snapshot: &Snapshot, object: &Object) -> Option<Body> {
    match spatial::type_of(snapshot, object.id)?.as_str() {
        COLUMN => column_body(snapshot, object),
        BEAM => beam_body(snapshot, object),
        FOUNDATION => crate::foundation::body(snapshot, object),
        BEAM_SYSTEM | TRUSS => crate::framing::body(snapshot, object),
        REBAR => crate::rebar::body(snapshot, object),
        CONNECTION => crate::connection::body(snapshot, object),
        _ => None,
    }
}

/// The authored plan points of a structural record of type `key`.
#[must_use]
pub fn anchors(key: &str, values: &[Option<Value>]) -> Vec<[f64; 2]> {
    match key {
        COLUMN => Column::from_values(values).map(|c| vec![c.at]),
        BEAM_SYSTEM => BeamSystem::from_values(values).map(|d| d.points),
        TRUSS => Truss::from_values(values).map(|d| vec![d.start, d.end]),
        BEAM => Beam::from_values(values).map(|b| vec![b.start, b.end]),
        // One that stands under a column or wall goes where that goes: it has no own place.
        FOUNDATION => Foundation::from_values(values)
            .filter(|f| f.column.is_none() && f.wall.is_none())
            .map(|f| {
                if f.path.is_empty() {
                    vec![f.at]
                } else {
                    f.path
                }
            }),
        _ => None,
    }
    .unwrap_or_default()
}

/// The values of a record of type `key` after the plane motion `xf`, with the name and every
/// field the motion does not touch kept.
#[must_use]
pub fn moved_values(key: &str, values: &[Option<Value>], xf: &Xform) -> Option<Vec<Option<Value>>> {
    let name = types::text(values, 0)?;
    let mut out = match key {
        COLUMN => Column::from_values(values)?.moved(xf).values(name),
        BEAM => Beam::from_values(values)?.moved(xf).values(name),
        FOUNDATION => Foundation::from_values(values)?.moved(xf).values(name),
        BEAM_SYSTEM => BeamSystem::from_values(values)?.moved(xf).values(name),
        TRUSS => Truss::from_values(values)?.moved(xf).values(name),
        // The bars follow their host.
        REBAR | CONNECTION => return Some(values.to_vec()),
        _ => return None,
    };
    // The pinned flag, the parameters and what comes after them.
    out.extend(values.iter().skip(out.len()).cloned());
    // Of those, what the motion turns.
    let late = match key {
        COLUMN => {
            let [x, y] = Column::from_values(values)?.moved(xf).lean;
            vec![(column::LEAN_X, x), (column::LEAN_Y, y)]
        }
        BEAM => vec![(beam::BEND, Beam::from_values(values)?.moved(xf).bend)],
        _ => Vec::new(),
    };
    if key == BEAM
        && let Some(slot @ Some(_)) = out.get_mut(beam::KINKS)
    {
        *slot = kinks_value(&Beam::from_values(values)?.moved(xf).kinks);
    }
    for (at, length) in late {
        if let Some(slot @ Some(_)) = out.get_mut(at) {
            *slot = Some(types::length(length));
        }
    }
    Some(out)
}

/// Whether the record `object` of type `key` holds readable values in range and its section
/// resolves.
#[must_use]
pub fn valid(snapshot: &Snapshot, key: &str, object: &Object) -> bool {
    match key {
        SECTION_TYPE => Section::from_values(&object.values).is_some_and(|s| s.sizes_ok()),
        COLUMN => Column::from_values(&object.values).is_some_and(|c| {
            c.sizes_ok()
                && section(snapshot, c.section).is_some()
                && level_of(snapshot, object).is_some_and(|l| {
                    c.span(snapshot, l).is_some_and(|(base, top)| {
                        c.lean[0].hypot(c.lean[1]) <= MAX_LEAN * (top - base)
                    })
                })
        }),
        // A frame whose roof or wall takes no members for now stays, to be laid out again.
        BEAM_SYSTEM if crate::timber::of(&object.values).is_some() => {
            crate::framing::pieces(snapshot, object).len() < crate::framing::MAX_CROSS
        }
        // A beam system at its cap would be missing members.
        BEAM_SYSTEM => {
            let both = matches!(
                object.values.get(types::beam_system::BOTH_WAYS),
                Some(Some(Value::Bool(true)))
            );
            let most = if both {
                crate::framing::MAX_CROSS
            } else {
                usize::try_from(crate::framing::MAX_MEMBERS).unwrap_or(usize::MAX)
            };
            body(snapshot, object).is_some()
                && crate::framing::pieces(snapshot, object).len() < most
        }
        FOUNDATION | TRUSS => body(snapshot, object).is_some(),
        // A set whose host no longer takes bars stays, to be edited or deleted.
        REBAR => {
            crate::rebar::Rebar::from_values(&object.values).is_some()
                && crate::rebar::bars(snapshot, object).len() < crate::rebar::MAX_BARS
        }
        CONNECTION => {
            crate::connection::Connection::from_values(&object.values).is_some_and(|c| c.sizes_ok())
        }
        BEAM => Beam::from_values(&object.values).is_some_and(|b| {
            b.sizes_ok()
                && section(snapshot, b.section).is_some()
                && (b.is_straight() || plain_body(snapshot, object).is_some())
        }),
        _ => true,
    }
}

/// The late fields of a column's capital and drop panel.
pub(crate) fn capital_fields() -> Vec<FieldDecl> {
    ["capital_size", "capital_depth", "drop_size", "drop_depth"]
        .map(|name| types::optional_length(name, CAPITAL_RANGE))
        .to_vec()
}

/// The late field of a beam's kinks.
pub(crate) fn kinks_field() -> FieldDecl {
    FieldDecl::new(
        "kinks",
        ValueType::List(Box::new(ValueType::Record(vec![
            FieldDecl::new("part", ValueType::F64).with_bound(real(KINK_PARTS)),
            length_field("up", Some(real(OFFSET_RANGE))),
            length_field("side", Some(real(BEND_RANGE))),
        ]))),
    )
    .with_bound(Bound::Length {
        max: MAX_KINKS as u64,
    })
    .optional()
    .in_aspect("geometry")
}

/// The late field of a beam's holes.
pub(crate) fn holes_field() -> FieldDecl {
    FieldDecl::new(
        "holes",
        ValueType::List(Box::new(ValueType::Record(vec![
            length_field("along", Some(real((-LENGTH_RANGE.1, LENGTH_RANGE.1)))),
            length_field("up", Some(real(HOLE_RANGE_UP))),
            size("width", HOLE_RANGE, 0.1),
            size("height", HOLE_RANGE, 0.1),
            FieldDecl::new("round", ValueType::Bool).with_default(Value::Bool(false)),
        ]))),
    )
    .with_bound(Bound::Length {
        max: MAX_HOLES as u64,
    })
    .optional()
    .in_aspect("geometry")
}

// ----- declarations ----------------------------------------------------------------------------

pub(crate) fn optional_reference(name: &str, target: &str) -> FieldDecl {
    let mut spec = reference_to(target);
    spec.rule.on_delete = OnDelete::Clear;
    spec.rule.cardinality = Cardinality::Optional;
    FieldDecl::new(name, ValueType::Reference(spec))
        .optional()
        .in_aspect("geometry")
}

/// A required reference to a section type.
pub(crate) fn section_field(name: &str) -> FieldDecl {
    FieldDecl::new(name, ValueType::Reference(reference_to(SECTION_TYPE))).in_aspect("identity")
}

fn options<const N: usize>(name: &str, variants: [(&'static str, u32); N]) -> FieldDecl {
    let default = variants.first().map_or(0, |v| v.1);
    coded_field(name, variants, default)
}

fn size(name: &str, range: (f64, f64), default: f64) -> FieldDecl {
    length_field(name, Some(real(range))).with_default(types::length(default))
}

/// The fields of `archbuilder.section_type`, in the order of [`types::section_type`].
pub(crate) fn section_type_fields() -> Vec<FieldDecl> {
    let plate = |name: &str| length_field(name, Some(real((0.0, profile::PLATE_RANGE.1))));
    vec![
        name_field("identity"),
        options("shape", Shape::ALL.map(|s| (s.name(), s.code()))),
        size("depth", profile::SIZE_RANGE, 0.3),
        size("width", profile::SIZE_RANGE, 0.3),
        plate("web"),
        plate("flange"),
        length_field("radius", Some(real(profile::RADIUS_RANGE))),
        FieldDecl::new("material", ValueType::String)
            .with_default(Value::String(String::new()))
            .with_bound(Bound::Length {
                max: profile::MAX_MATERIAL as u64,
            })
            .in_aspect("identity"),
        options(
            "class",
            profile::Material::ALL.map(|m| (m.name(), m.code())),
        ),
    ]
}

/// The fields of `archbuilder.column`, in the order of [`types::column`].
pub(crate) fn column_fields() -> Vec<FieldDecl> {
    vec![
        name_field("identity"),
        length_field("x", Some(real(types::COORDINATE_RANGE))),
        length_field("y", Some(real(types::COORDINATE_RANGE))),
        angle_field("rotation"),
        length_field("base_offset", Some(real(OFFSET_RANGE))),
        FieldDecl::new("top_level", ValueType::Reference(optional_level()))
            .optional()
            .in_aspect("geometry"),
        length_field("top_offset", Some(real(OFFSET_RANGE))),
        size("height", LENGTH_RANGE, DEFAULT_HEIGHT),
        section_field("section"),
        options(
            "justification",
            Justification::ALL.map(|j| (j.name(), j.code())),
        ),
        options("usage", ColumnUsage::ALL.map(|u| (u.name(), u.code()))),
        optional_reference("top_host", FLOOR),
        pinned_field(0),
    ]
}

/// The fields of `archbuilder.beam`, in the order of [`types::beam`].
pub(crate) fn beam_fields() -> Vec<FieldDecl> {
    let coordinate = |name: &str| length_field(name, Some(real(types::COORDINATE_RANGE)));
    vec![
        name_field("identity"),
        coordinate("start_x"),
        coordinate("start_y"),
        coordinate("end_x"),
        coordinate("end_y"),
        length_field("start_z", Some(real(OFFSET_RANGE))),
        length_field("end_z", Some(real(OFFSET_RANGE))),
        angle_field("rotation"),
        options(
            "justify_z",
            VerticalJustification::ALL.map(|j| (j.name(), j.code())),
        ),
        options(
            "justify_y",
            LateralJustification::ALL.map(|j| (j.name(), j.code())),
        ),
        length_field("start_extension", Some(real(EXTENSION_RANGE))),
        length_field("end_extension", Some(real(EXTENSION_RANGE))),
        options("usage", BeamUsage::ALL.map(|u| (u.name(), u.code()))),
        section_field("section"),
        FieldDecl::new("cut_back", ValueType::Bool)
            .with_default(Value::Bool(true))
            .in_aspect("geometry"),
        pinned_field(0),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_field_positions_match_the_declarations() {
        let check = |fields: Vec<FieldDecl>, expect: &[usize]| {
            assert_eq!(fields.len(), expect.len());
            for (k, at) in expect.iter().enumerate() {
                assert_eq!(k, *at);
            }
        };
        use crate::types::section_type as s;
        check(
            section_type_fields(),
            &[
                s::NAME,
                s::SHAPE,
                s::DEPTH,
                s::WIDTH,
                s::WEB,
                s::FLANGE,
                s::RADIUS,
                s::MATERIAL,
                s::CLASS,
            ],
        );
        use column as c;
        check(
            column_fields(),
            &[
                c::NAME,
                c::X,
                c::Y,
                c::ROTATION,
                c::BASE_OFFSET,
                c::TOP_LEVEL,
                c::TOP_OFFSET,
                c::HEIGHT,
                c::SECTION,
                c::JUSTIFICATION,
                c::USAGE,
                c::TOP_HOST,
                c::PINNED,
            ],
        );
        use beam as b;
        check(
            beam_fields(),
            &[
                b::NAME,
                b::START_X,
                b::START_Y,
                b::END_X,
                b::END_Y,
                b::START_Z,
                b::END_Z,
                b::ROTATION,
                b::JUSTIFY_Z,
                b::JUSTIFY_Y,
                b::START_EXTENSION,
                b::END_EXTENSION,
                b::USAGE,
                b::SECTION,
                b::CUT_BACK,
                b::PINNED,
            ],
        );
    }

    #[test]
    fn a_beam_end_inside_a_column_is_cut_at_its_face() {
        let ring = [[-0.2, -0.15], [0.2, -0.15], [0.2, 0.15], [-0.2, 0.15]];
        let d = exit_distance(&ring, [0.0, 0.0], [1.0, 0.0]);
        assert!(d.is_some_and(|d| (d - 0.2).abs() < 1e-12));
        assert!(exit_distance(&ring, [1.0, 0.0], [1.0, 0.0]).is_none());
        let hull = convex_hull(vec![
            [0.0, 0.0],
            [1.0, 0.0],
            [0.5, 0.2],
            [1.0, 1.0],
            [0.0, 1.0],
        ]);
        assert_eq!(hull.len(), 4);
    }
}
