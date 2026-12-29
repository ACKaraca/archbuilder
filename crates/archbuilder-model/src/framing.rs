//! Beam systems and trusses: one record each, their members derived each time. A beam system
//! fills a boundary with parallel members by a spacing rule; a truss spans two points with chords,
//! verticals and diagonals.

use arc_base::ObjectId;
use arc_base::math::Point3;
use arc_doc::{Bound, FieldDecl, Object, Snapshot, Value, ValueType};

use crate::structural::{
    self, Body, LENGTH_RANGE, LateralJustification, OFFSET_RANGE, VerticalJustification,
};
use crate::transform::Xform;
use crate::types::{
    self, BEAM_SYSTEM, TRUSS, angle_field, beam_system as b, coded_field, length_field, name_field,
    pinned_field, real, truss as t,
};

/// The most points of a beam system's boundary.
pub const MAX_POINTS: usize = 200;
/// The most members one beam system derives.
pub const MAX_MEMBERS: i64 = 500;
/// The most pieces of the members that run across the first ones.
pub const MAX_CROSS: usize = 5000;
/// The range of a spacing, in meters.
pub const SPACING_RANGE: (f64, f64) = (0.1, 100.0);
/// The range of a truss's height, in meters.
pub const HEIGHT_RANGE: (f64, f64) = (0.1, 30.0);
/// The most panels of a truss.
pub const MAX_PANELS: i64 = 60;

coded! {
    /// How the members of a beam system are spaced.
    SpacingRule {
        /// A fixed distance, the leftover shared by the two edges.
        #[default]
        Distance = 0, "distance";
        /// A fixed number, evenly.
        Number = 1, "number";
        /// Evenly, no farther apart than the spacing.
        MaxSpacing = 2, "max_spacing";
    }
}

coded! {
    /// The web pattern of a truss.
    TrussKind {
        /// Diagonals in tension under gravity: falling toward the middle.
        #[default]
        Pratt = 0, "pratt";
        /// Diagonals rising toward the middle.
        Howe = 1, "howe";
        /// Diagonals only, alternating.
        Warren = 2, "warren";
        /// A parabolic top chord.
        Bowstring = 3, "bowstring";
    }
}

/// What a derived member is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Role {
    /// A member of a beam system.
    Joist,
    /// A top or bottom chord.
    Chord,
    /// A vertical or diagonal.
    Web,
    /// A sloping member under a roof.
    Rafter,
    /// A level member under the rafters.
    Purlin,
    /// The beam under a ridge.
    Ridge,
    /// The beam under a hip or a valley.
    Hip,
    /// A post under a purlin or a ridge beam.
    Post,
    /// An upright member of a wall.
    Stud,
    /// A flat member below or above the studs, or under a window.
    Plate,
    /// A short member between two studs.
    Nogging,
    /// The beam over an opening of a wall, or beside one of a roof.
    Header,
    /// A slab unit laid beside others under a floor.
    Plank,
    /// A profiled sheet under a floor.
    Sheet,
}

impl Role {
    /// Every role.
    pub const ALL: [Self; 14] = [
        Self::Joist,
        Self::Chord,
        Self::Web,
        Self::Rafter,
        Self::Purlin,
        Self::Ridge,
        Self::Hip,
        Self::Post,
        Self::Stud,
        Self::Plate,
        Self::Nogging,
        Self::Header,
        Self::Plank,
        Self::Sheet,
    ];
}

/// One derived member: the ends of its axis, its section and what it is.
#[derive(Debug, Clone, Copy)]
pub struct Piece {
    /// The start.
    pub from: Point3,
    /// The end.
    pub to: Point3,
    /// The section type.
    pub section: ObjectId,
    /// What it is.
    pub role: Role,
    /// How far the section is turned around the axis, in radians.
    pub roll: f64,
}

/// The authored data of a beam system.
#[derive(Debug, Clone, PartialEq)]
pub struct BeamSystem {
    /// The boundary.
    pub points: Vec<[f64; 2]>,
    /// The direction the members run, in radians.
    pub direction: f64,
    /// The spacing rule.
    pub rule: SpacingRule,
    /// The spacing, for the distance rules.
    pub spacing: f64,
    /// The number of members, for the number rule.
    pub count: i64,
    /// The top of the members above the storey's level.
    pub z: f64,
    /// The section type.
    pub section: ObjectId,
    /// Whether members run across the first ones as well, cut at them: the ribs of a waffle slab.
    pub both_ways: bool,
}

/// The authored data of a truss.
#[derive(Debug, Clone, PartialEq)]
pub struct Truss {
    /// The start of the plan line.
    pub start: [f64; 2],
    /// The end of the plan line.
    pub end: [f64; 2],
    /// The bottom chord above the storey's level.
    pub z: f64,
    /// The distance between the chord axes (at the middle for a bowstring).
    pub height: f64,
    /// The number of panels.
    pub panels: i64,
    /// The web pattern.
    pub kind: TrussKind,
    /// The section of the chords.
    pub section: ObjectId,
    /// The section of the verticals and diagonals.
    pub web_section: ObjectId,
}

fn reference(values: &[Option<Value>], at: usize) -> Option<ObjectId> {
    match values.get(at) {
        Some(Some(Value::Reference(id))) => Some(*id),
        _ => None,
    }
}

fn integer(values: &[Option<Value>], at: usize, or: i64) -> i64 {
    match values.get(at) {
        Some(Some(Value::I64(n))) => *n,
        _ => or,
    }
}

fn within(v: f64, (lo, hi): (f64, f64)) -> bool {
    v.is_finite() && v >= lo && v <= hi
}

fn coordinates_ok(points: &[[f64; 2]]) -> bool {
    points
        .iter()
        .all(|p| p.iter().all(|v| within(*v, types::COORDINATE_RANGE)))
}

impl BeamSystem {
    /// The beam system of a record's field values.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        let m = |at| types::meters(values, at);
        let points = match values.get(b::BOUNDARY) {
            Some(Some(Value::List(items))) => items
                .iter()
                .take(MAX_POINTS)
                .filter_map(|v| match v {
                    Value::Record(r) => Some([types::meters(r, 0)?, types::meters(r, 1)?]),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        Some(Self {
            points,
            direction: match values.get(b::DIRECTION) {
                Some(Some(Value::Quantity(q))) => q.value(),
                _ => 0.0,
            },
            rule: SpacingRule::of_field(values, b::RULE),
            spacing: m(b::SPACING).unwrap_or(1.0),
            count: integer(values, b::COUNT, 3),
            z: m(b::Z).unwrap_or(0.0),
            section: reference(values, b::SECTION)?,
            both_ways: matches!(values.get(b::BOTH_WAYS), Some(Some(Value::Bool(true)))),
        })
    }

    /// The field values of a record of this beam system named `name`.
    #[must_use]
    pub fn values(&self, name: &str) -> Vec<Option<Value>> {
        let l = |v| Some(types::length(v));
        let points = self
            .points
            .iter()
            .map(|p| Value::Record(vec![l(p[0]), l(p[1])]))
            .collect();
        vec![
            Some(Value::String(name.to_owned())),
            Some(Value::List(points)),
            Some(types::angle(self.direction)),
            Some(Value::Enum(self.rule.code())),
            l(self.spacing),
            Some(Value::I64(self.count)),
            l(self.z),
            Some(Value::Reference(self.section)),
        ]
    }

    /// Whether every size is in its range.
    #[must_use]
    pub fn sizes_ok(&self) -> bool {
        (3..=MAX_POINTS).contains(&self.points.len())
            && coordinates_ok(&self.points)
            && self.direction.is_finite()
            && within(self.spacing, SPACING_RANGE)
            && (1..=MAX_MEMBERS).contains(&self.count)
            && within(self.z, OFFSET_RANGE)
    }

    /// The plan segments of the members.
    #[must_use]
    pub fn lines(&self) -> Vec<[[f64; 2]; 2]> {
        let (s, c) = self.direction.sin_cos();
        // Along the members and across them.
        let local: Vec<[f64; 2]> = self
            .points
            .iter()
            .map(|p| [p[0] * c + p[1] * s, p[1] * c - p[0] * s])
            .collect();
        let (lo, hi) = local.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| {
            (lo.min(p[1]), hi.max(p[1]))
        });
        let width = hi - lo;
        if !width.is_finite() || width <= 0.0 || self.spacing <= 0.0 {
            return Vec::new();
        }
        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            reason = "clamped to at most five hundred members"
        )]
        let (n, step) = {
            let bays = (width / self.spacing - 1.0e-9).ceil().max(1.0) as i64;
            match self.rule {
                SpacingRule::Distance => ((bays - 1).min(MAX_MEMBERS), self.spacing),
                SpacingRule::Number => {
                    let n = self.count.clamp(1, MAX_MEMBERS);
                    (n, width / (n + 1) as f64)
                }
                SpacingRule::MaxSpacing => ((bays - 1).min(MAX_MEMBERS), width / bays as f64),
            }
        };
        let mut out = Vec::new();
        for k in 0..n {
            #[allow(clippy::cast_precision_loss, reason = "at most five hundred members")]
            let v = lo + (width - (n - 1) as f64 * step) / 2.0 + k as f64 * step;
            for [a, z] in scan(std::slice::from_ref(&local), v) {
                if z - a >= LENGTH_RANGE.0 {
                    let back = |u: f64| [u * c - v * s, u * s + v * c];
                    out.push([back(a), back(z)]);
                }
            }
        }
        out
    }

    /// The plan segments of the members `width` wide: those of [`Self::lines`], then, for a system
    /// of both ways, the pieces between them of the members that run across.
    #[must_use]
    pub fn all_lines(&self, width: f64) -> Vec<[[f64; 2]; 2]> {
        let mut out = self.lines();
        if !self.both_ways {
            return out;
        }
        let across = Self {
            direction: self.direction + std::f64::consts::FRAC_PI_2,
            ..self.clone()
        };
        let (s, c) = across.direction.sin_cos();
        let along = |p: [f64; 2]| p[0] * c + p[1] * s;
        let side = |p: [f64; 2]| p[1] * c - p[0] * s;
        // The first members stand square to these: each is one place along them.
        let first: Vec<(f64, [f64; 2])> = out
            .iter()
            .map(|[a, z]| {
                let (p, q) = (side(*a), side(*z));
                (along(*a), [p.min(q), p.max(q)])
            })
            .collect();
        for [a, z] in across.lines() {
            let v = side(a);
            let mut stops: Vec<f64> = first
                .iter()
                .filter(|(_, [lo, hi])| (*lo..=*hi).contains(&v))
                .map(|(u, _)| *u)
                .collect();
            stops.sort_by(f64::total_cmp);
            let mut from = along(a);
            let ends = stops
                .iter()
                .map(|u| (u - width / 2.0, u + width / 2.0))
                .chain([(along(z), f64::MAX)]);
            for (to, next) in ends {
                if to - from >= LENGTH_RANGE.0 {
                    let back = |u: f64| [u * c - v * s, u * s + v * c];
                    out.push([back(from), back(to)]);
                    if out.len() >= MAX_CROSS {
                        return out;
                    }
                }
                from = from.max(next);
            }
        }
        out
    }

    /// The beam system under the plane motion `xf`.
    #[must_use]
    pub fn moved(&self, xf: &Xform) -> Self {
        let (s, c) = self.direction.sin_cos();
        let origin = xf.point([0.0, 0.0]);
        let ahead = xf.point([c, s]);
        Self {
            points: self.points.iter().map(|p| xf.point(*p)).collect(),
            direction: (ahead[1] - origin[1]).atan2(ahead[0] - origin[0]),
            ..self.clone()
        }
    }
}

impl Truss {
    /// The truss of a record's field values.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        let m = |at| types::meters(values, at);
        Some(Self {
            start: [m(t::START_X)?, m(t::START_Y)?],
            end: [m(t::END_X)?, m(t::END_Y)?],
            z: m(t::Z).unwrap_or(0.0),
            height: m(t::HEIGHT).unwrap_or(1.0),
            panels: integer(values, t::PANELS, 6),
            kind: TrussKind::of_field(values, t::KIND),
            section: reference(values, t::SECTION)?,
            web_section: reference(values, t::WEB_SECTION)?,
        })
    }

    /// The field values of a record of this truss named `name`.
    #[must_use]
    pub fn values(&self, name: &str) -> Vec<Option<Value>> {
        let l = |v| Some(types::length(v));
        vec![
            Some(Value::String(name.to_owned())),
            l(self.start[0]),
            l(self.start[1]),
            l(self.end[0]),
            l(self.end[1]),
            l(self.z),
            l(self.height),
            Some(Value::I64(self.panels)),
            Some(Value::Enum(self.kind.code())),
            Some(Value::Reference(self.section)),
            Some(Value::Reference(self.web_section)),
        ]
    }

    /// Whether every size is in its range.
    #[must_use]
    pub fn sizes_ok(&self) -> bool {
        coordinates_ok(&[self.start, self.end])
            && within(
                (self.end[0] - self.start[0]).hypot(self.end[1] - self.start[1]),
                LENGTH_RANGE,
            )
            && within(self.z, OFFSET_RANGE)
            && within(self.height, HEIGHT_RANGE)
            && (2..=MAX_PANELS).contains(&self.panels)
    }

    /// The members, the bottom chord on the elevation `bottom`.
    #[must_use]
    pub fn pieces(&self, bottom: f64) -> Vec<Piece> {
        let n = self.panels.clamp(2, MAX_PANELS);
        #[allow(clippy::cast_precision_loss, reason = "at most sixty panels")]
        let at = |i: f64, up: f64| {
            let f = i / n as f64;
            Point3::new(
                self.start[0] + (self.end[0] - self.start[0]) * f,
                self.start[1] + (self.end[1] - self.start[1]) * f,
                bottom + up,
            )
        };
        #[allow(clippy::cast_precision_loss, reason = "at most sixty panels")]
        let low = |i: i64| at(i as f64, 0.0);
        #[allow(clippy::cast_precision_loss, reason = "at most sixty panels")]
        let high = |i: i64| {
            let f = i as f64 / n as f64;
            let up = if self.kind == TrussKind::Bowstring {
                self.height * 4.0 * f * (1.0 - f)
            } else {
                self.height
            };
            at(i as f64, up)
        };
        #[allow(clippy::cast_precision_loss, reason = "at most sixty panels")]
        let middle = |i: i64| at(i as f64 + 0.5, self.height);
        let chord = |from, to| Piece {
            from,
            to,
            section: self.section,
            role: Role::Chord,
            roll: 0.0,
        };
        let web = |from, to| Piece {
            from,
            to,
            section: self.web_section,
            role: Role::Web,
            roll: 0.0,
        };
        let mut out: Vec<Piece> = (0..n).map(|i| chord(low(i), low(i + 1))).collect();
        if self.kind == TrussKind::Warren {
            out.extend((0..n - 1).map(|i| chord(middle(i), middle(i + 1))));
            for i in 0..n {
                out.push(web(low(i), middle(i)));
                out.push(web(middle(i), low(i + 1)));
            }
            return out;
        }
        if self.kind == TrussKind::Bowstring {
            out.extend((0..n).map(|i| chord(high(i), high(i + 1))));
        } else {
            out.extend((1..n - 1).map(|i| chord(high(i), high(i + 1))));
            // The inclined end posts.
            out.push(chord(low(0), high(1)));
            out.push(chord(high(n - 1), low(n)));
        }
        out.extend((1..n).map(|i| web(low(i), high(i))));
        for i in 1..n - 1 {
            let falls = (2 * i + 1 < n) != (self.kind == TrussKind::Howe);
            out.push(if falls {
                web(high(i), low(i + 1))
            } else {
                web(low(i), high(i + 1))
            });
        }
        out
    }

    /// The truss under the plane motion `xf`.
    #[must_use]
    pub fn moved(&self, xf: &Xform) -> Self {
        Self {
            start: xf.point(self.start),
            end: xf.point(self.end),
            ..self.clone()
        }
    }
}

/// The stretches of the line `y = v` inside `loops`, even-odd, as pairs of `x`.
pub(crate) fn scan(loops: &[Vec<[f64; 2]>], v: f64) -> Vec<[f64; 2]> {
    let mut cuts: Vec<f64> = loops
        .iter()
        .flat_map(|l| l.iter().zip(l.iter().cycle().skip(1)))
        .filter(|(p, q)| (p[1] > v) != (q[1] > v))
        .map(|(p, q)| p[0] + (q[0] - p[0]) * (v - p[1]) / (q[1] - p[1]))
        .collect();
    cuts.sort_by(f64::total_cmp);
    cuts.chunks_exact(2)
        .filter_map(|c| match c {
            [a, z] => Some([*a, *z]),
            _ => None,
        })
        .collect()
}

/// The derived members of the beam system, frame or truss `object`.
#[must_use]
pub fn pieces(snapshot: &Snapshot, object: &Object) -> Vec<Piece> {
    let Some(level) = structural::level_of(snapshot, object) else {
        return Vec::new();
    };
    if let Some(d) = (crate::spatial::type_of(snapshot, object.id).as_deref() == Some(TRUSS))
        .then(|| Truss::from_values(&object.values))
        .flatten()
    {
        return if d.sizes_ok() {
            d.pieces(level + d.z)
        } else {
            Vec::new()
        };
    }
    if crate::timber::of(&object.values).is_some() {
        return crate::timber::pieces(snapshot, object);
    }
    BeamSystem::from_values(&object.values)
        .filter(BeamSystem::sizes_ok)
        .map(|d| {
            let width = structural::section(snapshot, d.section).map_or(0.0, |s| s.width);
            d.all_lines(width)
                .into_iter()
                .map(|[a, z]| Piece {
                    from: Point3::new(a[0], a[1], level + d.z),
                    to: Point3::new(z[0], z[1], level + d.z),
                    section: d.section,
                    role: Role::Joist,
                    roll: 0.0,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The body of one derived member: the heights of a beam system name its top, a truss's the axes.
#[must_use]
pub fn piece_body(snapshot: &Snapshot, piece: &Piece) -> Option<Body> {
    let section = structural::section(snapshot, piece.section)?;
    let vertical = if piece.role == Role::Joist {
        VerticalJustification::Top
    } else {
        VerticalJustification::Center
    };
    structural::member(
        &section,
        piece.from,
        piece.to,
        piece.roll,
        (vertical, LateralJustification::Center),
    )
}

/// The members of `object` as one body; the section, area and frame are the first member's.
pub(crate) fn body(snapshot: &Snapshot, object: &Object) -> Option<Body> {
    let mut members = pieces(snapshot, object)
        .into_iter()
        .filter_map(|p| piece_body(snapshot, &p));
    let mut out = members.next()?;
    for m in members {
        out.solids.extend(m.solids);
        out.outlines.extend(m.outlines);
        out.lines.extend(m.lines);
        out.z = (out.z.0.min(m.z.0), out.z.1.max(m.z.1));
        out.length += m.length;
        out.volume += m.volume;
    }
    // The direction of a beam system, at the middle of its boundary.
    if let Some(d) = (crate::spatial::type_of(snapshot, object.id).as_deref() == Some(BEAM_SYSTEM)
        && crate::timber::of(&object.values).is_none())
    .then(|| BeamSystem::from_values(&object.values))
    .flatten()
    {
        #[allow(clippy::cast_precision_loss, reason = "at most two hundred points")]
        let n = d.points.len().max(1) as f64;
        let c = d
            .points
            .iter()
            .fold([0.0, 0.0], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
        let (s, k) = d.direction.sin_cos();
        out.lines.push([c, [c[0] + k, c[1] + s]]);
        out.lines.push([
            [c[0] + k, c[1] + s],
            [c[0] + 0.7 * k - 0.15 * s, c[1] + 0.7 * s + 0.15 * k],
        ]);
    }
    Some(out)
}

fn size(name: &str, range: (f64, f64), default: f64) -> FieldDecl {
    length_field(name, Some(real(range))).with_default(types::length(default))
}

fn integer_field(name: &str, default: i64) -> FieldDecl {
    FieldDecl::new(name, ValueType::I64)
        .with_default(Value::I64(default))
        .in_aspect("geometry")
}

/// The fields of `archbuilder.beam_system`, in the order of [`types::beam_system`].
pub(crate) fn beam_system_fields() -> Vec<FieldDecl> {
    let coordinate = |name: &str| length_field(name, Some(real(types::COORDINATE_RANGE)));
    vec![
        name_field("identity"),
        FieldDecl::new(
            "boundary",
            ValueType::List(Box::new(ValueType::Record(vec![
                coordinate("x"),
                coordinate("y"),
            ]))),
        )
        .with_bound(Bound::Length {
            max: MAX_POINTS as u64,
        })
        .in_aspect("geometry"),
        angle_field("direction"),
        coded_field("rule", SpacingRule::ALL.map(|r| (r.name(), r.code())), 0),
        size("spacing", SPACING_RANGE, 1.0),
        integer_field("count", 3),
        length_field("z", Some(real(OFFSET_RANGE))),
        structural::section_field("section"),
        pinned_field(0),
    ]
}

/// The fields of `archbuilder.truss`, in the order of [`types::truss`].
pub(crate) fn truss_fields() -> Vec<FieldDecl> {
    let coordinate = |name: &str| length_field(name, Some(real(types::COORDINATE_RANGE)));
    vec![
        name_field("identity"),
        coordinate("start_x"),
        coordinate("start_y"),
        coordinate("end_x"),
        coordinate("end_y"),
        length_field("z", Some(real(OFFSET_RANGE))),
        size("height", HEIGHT_RANGE, 1.0),
        integer_field("panels", 6),
        coded_field("kind", TrussKind::ALL.map(|k| (k.name(), k.code())), 0),
        structural::section_field("section"),
        structural::section_field("web_section"),
        pinned_field(0),
    ]
}

#[cfg(test)]
mod tests {
    use arc_base::id::Identifier;

    use super::*;

    #[test]
    fn spacing_rules_and_truss_webs_count_right() {
        let id = ObjectId::from_u128(1);
        let mut system = BeamSystem {
            points: vec![[0.0, 0.0], [6.0, 0.0], [6.0, 4.0], [0.0, 4.0]],
            direction: 0.0,
            rule: SpacingRule::Distance,
            spacing: 1.5,
            count: 3,
            z: 3.0,
            section: id,
            both_ways: false,
        };
        let ys = |d: &BeamSystem| d.lines().iter().map(|l| l[0][1]).collect::<Vec<_>>();
        assert_eq!(ys(&system), [1.25, 2.75]);
        system.rule = SpacingRule::Number;
        assert_eq!(ys(&system), [1.0, 2.0, 3.0]);
        system.rule = SpacingRule::MaxSpacing;
        assert_eq!(ys(&system).len(), 2);
        assert_eq!(beam_system_fields().len(), b::PINNED + 1);
        assert_eq!(truss_fields().len(), t::PINNED + 1);
        let mut truss = Truss {
            start: [0.0, 0.0],
            end: [12.0, 0.0],
            z: 3.0,
            height: 1.5,
            panels: 6,
            kind: TrussKind::Pratt,
            section: id,
            web_section: id,
        };
        // A simple truss is statically determinate: members = 2 joints - 3.
        for kind in TrussKind::ALL {
            truss.kind = kind;
            let pieces = truss.pieces(0.0);
            let mut joints: Vec<[i64; 2]> = Vec::new();
            for p in pieces.iter().flat_map(|p| [p.from, p.to]) {
                #[allow(clippy::cast_possible_truncation, reason = "test values")]
                let key = [(p.x * 1000.0) as i64, (p.z * 1000.0) as i64];
                if !joints.contains(&key) {
                    joints.push(key);
                }
            }
            assert_eq!(pieces.len(), 2 * joints.len() - 3, "{kind:?}");
        }
    }
}
