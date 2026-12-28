//! Bolted steel connections: a base plate under a column, an end plate or a fin plate at the end of
//! a beam. One record each; plate and bolts are derived from the host's section and ends.

use arc_base::ObjectId;
use arc_base::math::{Point3, Vector3};
use arc_doc::{FieldDecl, Object, OnDelete, Snapshot, TypeKey, Value, ValueType};

use crate::profile::{Material, Section, Shape};
use crate::structural::{self, Body, LateralJustification, VerticalJustification};
use crate::types::{
    self, BEAM, COLUMN, coded_field, connection as f, length_field, name_field, pinned_field, real,
    reference_to,
};

/// The range of a plate thickness, in meters.
pub const THICKNESS_RANGE: (f64, f64) = (0.003, 0.15);
/// The range of a plate width or height, in meters; 0 takes it from the section.
pub const PLATE_RANGE: (f64, f64) = (0.0, 3.0);
/// The range of a bolt diameter, in meters.
pub const BOLT_RANGE: (f64, f64) = (0.008, 0.064);
/// The most bolt rows or columns.
pub const MAX_ROWS: i64 = 10;

coded! {
    /// What the connection is.
    ConnectionKind {
        /// A plate with anchor bolts under a column.
        #[default]
        BasePlate = 0, "base_plate";
        /// A plate welded across a beam end and bolted to the support.
        EndPlate = 1, "end_plate";
        /// A plate in the plane of the web, bolted through it.
        FinPlate = 2, "fin_plate";
    }
}

coded! {
    /// The end of a beam.
    BeamEnd {
        /// Where the beam starts.
        #[default]
        Start = 0, "start";
        /// Where it ends.
        End = 1, "end";
    }
}

/// The authored data of a connection, lengths in meters.
#[derive(Debug, Clone, PartialEq)]
pub struct Connection {
    /// The column or beam.
    pub host: ObjectId,
    /// The kind.
    pub kind: ConnectionKind,
    /// The beam end; a base plate is at the column's base.
    pub end: BeamEnd,
    /// The plate thickness.
    pub thickness: f64,
    /// The plate size across (along the beam for a fin plate); 0 from the section.
    pub width: f64,
    /// The plate size the other way; 0 from the section.
    pub height: f64,
    /// The bolt diameter.
    pub bolt: f64,
    /// Bolt rows.
    pub rows: i64,
    /// Bolt columns.
    pub columns: i64,
}

impl Connection {
    /// A connection of `kind` on `host` with usual sizes.
    #[must_use]
    pub fn new(host: ObjectId, kind: ConnectionKind) -> Self {
        let base = kind == ConnectionKind::BasePlate;
        Self {
            host,
            kind,
            end: BeamEnd::default(),
            thickness: if base { 0.02 } else { 0.01 },
            width: 0.0,
            height: 0.0,
            bolt: if base { 0.024 } else { 0.02 },
            rows: if base { 2 } else { 3 },
            columns: if kind == ConnectionKind::FinPlate {
                1
            } else {
                2
            },
        }
    }

    /// The connection of a record's field values.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        let Some(Some(Value::Reference(host))) = values.get(f::HOST) else {
            return None;
        };
        let m = |at| types::meters(values, at).unwrap_or(0.0);
        let n = |at| match values.get(at) {
            Some(Some(Value::I64(n))) => *n,
            _ => 2,
        };
        Some(Self {
            host: *host,
            kind: ConnectionKind::of_field(values, f::KIND),
            end: BeamEnd::of_field(values, f::END),
            thickness: m(f::THICKNESS),
            width: m(f::WIDTH),
            height: m(f::HEIGHT),
            bolt: m(f::BOLT),
            rows: n(f::ROWS),
            columns: n(f::COLUMNS),
        })
    }

    /// The field values of a record of this connection named `name`.
    #[must_use]
    pub fn values(&self, name: &str) -> Vec<Option<Value>> {
        let l = |v| Some(types::length(v));
        vec![
            Some(Value::String(name.to_owned())),
            Some(Value::Reference(self.host)),
            Some(Value::Enum(self.kind.code())),
            Some(Value::Enum(self.end.code())),
            l(self.thickness),
            l(self.width),
            l(self.height),
            l(self.bolt),
            Some(Value::I64(self.rows)),
            Some(Value::I64(self.columns)),
        ]
    }

    /// Whether every size is in its range.
    #[must_use]
    pub fn sizes_ok(&self) -> bool {
        let within = |v: f64, (lo, hi): (f64, f64)| v.is_finite() && v >= lo && v <= hi;
        within(self.thickness, THICKNESS_RANGE)
            && within(self.width, PLATE_RANGE)
            && within(self.height, PLATE_RANGE)
            && within(self.bolt, BOLT_RANGE)
            && (1..=MAX_ROWS).contains(&self.rows)
            && (1..=MAX_ROWS).contains(&self.columns)
    }

    /// The plate sizes on a host of `section`: across and the other way.
    #[must_use]
    pub fn plate(&self, section: &Section) -> (f64, f64) {
        let (w, h) = match self.kind {
            ConnectionKind::BasePlate => (section.width + 0.2, section.depth + 0.2),
            ConnectionKind::EndPlate => (section.width + 0.02, section.depth + 0.04),
            // Three pitches of bolts from the beam end.
            ConnectionKind::FinPlate => (6.0 * self.bolt, 0.65 * section.depth),
        };
        (
            if self.width > 0.0 { self.width } else { w },
            if self.height > 0.0 { self.height } else { h },
        )
    }
}

/// The plate and the bolts of a connection.
#[derive(Debug, Clone)]
pub struct Parts {
    /// The plate.
    pub plate: Body,
    /// The bolts.
    pub bolts: Vec<Body>,
}

/// A steel bar of `width` along `u` and `depth` across it, from `from` to `to`.
fn prism(from: Point3, to: Point3, u: Vector3, width: f64, depth: f64) -> Option<Body> {
    let w = (to - from).try_normalize(1.0e-12)?;
    let up = if w.z.abs() > 0.999 {
        Vector3::y()
    } else {
        Vector3::z()
    };
    let v0 = (up - w * w.dot(&up)).normalize();
    let u0 = v0.cross(&w);
    let mut section = Section::rectangle("plate", width, depth);
    section.class = Material::Steel;
    structural::member(
        &section,
        from,
        to,
        u.dot(&v0).atan2(u.dot(&u0)),
        (VerticalJustification::Center, LateralJustification::Center),
    )
}

/// `n` positions spread over the middle of a length, a sixth kept at each edge.
#[allow(clippy::cast_precision_loss, reason = "at most ten bolts")]
fn spread(length: f64, n: i64) -> impl Iterator<Item = f64> {
    let inner = length * 2.0 / 3.0;
    (0..n).map(move |k| {
        if n == 1 {
            0.0
        } else {
            inner * (k as f64 / (n - 1) as f64 - 0.5)
        }
    })
}

/// The parts of the connection `object`; `None` when its host cannot take it.
#[must_use]
pub fn parts(snapshot: &Snapshot, object: &Object) -> Option<Parts> {
    let d = Connection::from_values(&object.values).filter(Connection::sizes_ok)?;
    let host = crate::spatial::get(snapshot, d.host)?;
    let kind = crate::spatial::type_of(snapshot, d.host)?;
    let column = d.kind == ConnectionKind::BasePlate;
    if kind.as_str() != if column { COLUMN } else { BEAM } {
        return None;
    }
    let body = structural::body(snapshot, &host)?;
    let section = &body.section;
    let (mut from, mut to, mut u) = body.frame;
    // The end of a bent beam is that of its first or last segment.
    if let [a, b, .., y, z] = *body.path.as_slice() {
        (from, to) = if d.end == BeamEnd::Start {
            (a, b)
        } else {
            (y, z)
        };
        let roll = structural::Beam::from_values(&host.values)?.rotation;
        u = structural::section_axes((to - from).try_normalize(1.0e-12)?, roll)[0];
    }
    let axis = (to - from).try_normalize(1.0e-12)?;
    let (width, height) = d.plate(section);
    let v = axis.cross(&u);
    let t = d.thickness;
    let shank =
        |at: Point3, along: Vector3, length: f64| prism(at, at + along * length, u, d.bolt, d.bolt);
    if column {
        // Under the column's foot, the anchors down into the concrete.
        // Extruded along the longer side: a thickness can be under the shortest member.
        let middle = from - axis * (t / 2.0);
        let side = u * (width / 2.0);
        let plate = prism(middle - side, middle + side, v, height, t)?;
        let bolts = spread(width, d.columns)
            .flat_map(|x| spread(height, d.rows).map(move |y| (x, y)))
            .filter_map(|(x, y)| shank(from + u * x + v * y + axis * 0.03, -axis, 0.03 + t + 0.3))
            .collect();
        return Some(Parts { plate, bolts });
    }
    // From the beam end into the beam.
    let (end, inward) = match d.end {
        BeamEnd::Start => (from, axis),
        BeamEnd::End => (to, -axis),
    };
    // `v` of the section: its depth.
    let down = v;
    if d.kind == ConnectionKind::EndPlate {
        let middle = end + inward * (t / 2.0);
        let side = down * (height / 2.0);
        let plate = prism(middle - side, middle + side, u, width, t)?;
        let bolts = spread(width, d.columns)
            .flat_map(|x| spread(height, d.rows).map(move |y| (x, y)))
            .filter_map(|(x, y)| {
                shank(
                    end + u * x + down * y - inward * 0.03,
                    inward,
                    0.03 + t + 0.01,
                )
            })
            .collect();
        return Some(Parts { plate, bolts });
    }
    // Beside the web, the bolts through both.
    let web = match section.shape {
        Shape::I | Shape::Tee => section.web,
        _ => section.width,
    };
    let beside = u * (web / 2.0 + t / 2.0);
    let middle = end + beside + inward * (width / 2.0);
    let side = inward * (width / 2.0);
    let plate = prism(middle - side, middle + side, u, t, height)?;
    let bolts = spread(width, d.columns)
        .flat_map(|x| spread(height, d.rows).map(move |y| (x, y)))
        .filter_map(|(x, y)| {
            let at = end + inward * (width / 2.0 + x) + down * y;
            prism(
                at - u * (web / 2.0 + 0.01),
                at + u * (web / 2.0 + t + 0.01),
                inward,
                d.bolt,
                d.bolt,
            )
        })
        .collect();
    Some(Parts { plate, bolts })
}

/// Plate and bolts as one body; the section and frame are the plate's.
pub(crate) fn body(snapshot: &Snapshot, object: &Object) -> Option<Body> {
    let parts = parts(snapshot, object)?;
    let mut out = parts.plate;
    for b in parts.bolts {
        out.solids.extend(b.solids);
        out.outlines.extend(b.outlines);
        out.z = (out.z.0.min(b.z.0), out.z.1.max(b.z.1));
        out.volume += b.volume;
    }
    out.lines.clear();
    Some(out)
}

/// The fields of `archbuilder.connection`, in the order of [`types::connection`].
pub(crate) fn fields() -> Vec<FieldDecl> {
    let mut host = reference_to(COLUMN);
    host.targets = [COLUMN, BEAM]
        .iter()
        .filter_map(|k| TypeKey::new(*k).ok())
        .collect();
    host.rule.on_delete = OnDelete::Cascade;
    let size = |name: &str, range: (f64, f64), default: f64| {
        length_field(name, Some(real(range))).with_default(types::length(default))
    };
    let count = |name: &str| {
        FieldDecl::new(name, ValueType::I64)
            .with_default(Value::I64(2))
            .in_aspect("geometry")
    };
    vec![
        name_field("identity"),
        FieldDecl::new("host", ValueType::Reference(host)).in_aspect("geometry"),
        coded_field("kind", ConnectionKind::ALL.map(|v| (v.name(), v.code())), 0),
        coded_field("at_end", BeamEnd::ALL.map(|v| (v.name(), v.code())), 0),
        size("thickness", THICKNESS_RANGE, 0.01),
        size("width", PLATE_RANGE, 0.0),
        size("height", PLATE_RANGE, 0.0),
        size("bolt_diameter", BOLT_RANGE, 0.02),
        count("rows"),
        count("columns"),
        pinned_field(0),
    ]
}

const _: () = assert!(f::PINNED == 10 && f::HOST == 1);
