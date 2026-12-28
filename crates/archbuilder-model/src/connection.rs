//! Steel connections: base and cap plates of columns, plates, cleats and haunches at beam ends,
//! splices, gussets and stiffeners. One record each; plates and bolts are derived from the host's
//! section and ends.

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
/// The range of the distance a connection runs along its member, in meters.
pub const REACH_RANGE: (f64, f64) = (0.0, 50.0);
/// The range of the throat of a weld, in meters.
pub const WELD_RANGE: (f64, f64) = (0.002, 0.04);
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
        /// An angle on each side of the web, bolted to it and to the support.
        AngleCleat = 3, "angle_cleat";
        /// An end plate with a haunch under the beam.
        Haunch = 4, "haunch";
        /// Plates on the flanges and the web that join two members in one line.
        Splice = 5, "splice";
        /// A plate that takes the end of a brace.
        Gusset = 6, "gusset";
        /// A pair of plates between the flanges, welded to the web.
        Stiffener = 7, "stiffener";
        /// A plate with bolts on the top of a column.
        CapPlate = 8, "cap_plate";
    }
}

impl ConnectionKind {
    /// The types of member that take the connection.
    #[must_use]
    pub const fn hosts(self) -> &'static [&'static str] {
        match self {
            Self::BasePlate | Self::CapPlate => &[COLUMN],
            Self::Splice | Self::Stiffener => &[BEAM, COLUMN],
            _ => &[BEAM],
        }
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
    /// How far it runs along the member: the length of a haunch, each half of a splice, a gusset
    /// beyond the end; for stiffeners the distance from the end. 0 from the section.
    pub reach: f64,
    /// The throat of the welds; `None` when it is not given.
    pub weld: Option<f64>,
}

impl Connection {
    /// A connection of `kind` on `host` with usual sizes.
    #[must_use]
    pub fn new(host: ObjectId, kind: ConnectionKind) -> Self {
        let base = matches!(kind, ConnectionKind::BasePlate | ConnectionKind::CapPlate);
        Self {
            host,
            kind,
            end: BeamEnd::default(),
            thickness: if base { 0.02 } else { 0.01 },
            width: 0.0,
            height: 0.0,
            bolt: if base { 0.024 } else { 0.02 },
            rows: match kind {
                _ if base => 2,
                ConnectionKind::Gusset => 2,
                ConnectionKind::Haunch => 4,
                _ => 3,
            },
            columns: match kind {
                ConnectionKind::FinPlate | ConnectionKind::AngleCleat | ConnectionKind::Splice => 1,
                _ => 2,
            },
            reach: 0.0,
            weld: None,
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
            reach: m(f::REACH),
            weld: types::meters(values, f::WELD),
        })
    }

    /// The field values of a record of this connection named `name`.
    #[must_use]
    pub fn values(&self, name: &str) -> Vec<Option<Value>> {
        let l = |v| Some(types::length(v));
        let mut out = vec![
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
        ];
        // The pinned flag and the fields every element has stay as they are for a new record.
        out.resize(f::REACH, None);
        out.extend([
            (self.reach > 0.0).then(|| types::length(self.reach)),
            self.weld.map(types::length),
        ]);
        out
    }

    /// Whether every size is in its range.
    #[must_use]
    pub fn sizes_ok(&self) -> bool {
        let within = |v: f64, (lo, hi): (f64, f64)| v.is_finite() && v >= lo && v <= hi;
        within(self.thickness, THICKNESS_RANGE)
            && within(self.width, PLATE_RANGE)
            && within(self.height, PLATE_RANGE)
            && within(self.bolt, BOLT_RANGE)
            && within(self.reach, REACH_RANGE)
            && self.weld.is_none_or(|w| within(w, WELD_RANGE))
            && (1..=MAX_ROWS).contains(&self.rows)
            && (1..=MAX_ROWS).contains(&self.columns)
    }

    /// The plate sizes on a host of `section`: across and the other way.
    #[must_use]
    pub fn plate(&self, section: &Section) -> (f64, f64) {
        let (w, h) = match self.kind {
            ConnectionKind::BasePlate => (section.width + 0.2, section.depth + 0.2),
            ConnectionKind::CapPlate => (section.width + 0.04, section.depth + 0.04),
            // The legs of the angles.
            ConnectionKind::AngleCleat => (0.09, 0.65 * section.depth),
            // The depth of the haunch under the beam.
            ConnectionKind::Haunch => (section.width + 0.02, 0.6 * section.depth),
            ConnectionKind::Splice => (section.width, 0.65 * section.depth),
            ConnectionKind::Gusset => (0.2, section.depth + 0.1),
            ConnectionKind::Stiffener => (
                (section.width - section.web) / 2.0,
                section.depth - 2.0 * section.flange,
            ),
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

/// The plates and the bolts of a connection.
#[derive(Debug, Clone)]
pub struct Parts {
    /// The plates; the first is the one the connection is named after.
    pub plates: Vec<Body>,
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

/// A connected end of a member: its point and axes, and the sizes of the connection.
struct Joint<'a> {
    d: &'a Connection,
    section: &'a Section,
    /// The end of the member's axis.
    end: Point3,
    /// From the end into the member.
    inward: Vector3,
    /// Across the member, along its flanges.
    u: Vector3,
    /// Up the depth of the member.
    v: Vector3,
}

impl Joint<'_> {
    /// The point `x` across, `y` up and `z` into the member from its end.
    fn at(&self, x: f64, y: f64, z: f64) -> Point3 {
        self.end + self.u * x + self.v * y + self.inward * z
    }

    /// The box between `x`, `y` and `z` ranges, extruded along its longest side: a thickness can
    /// be under the shortest member.
    fn plate(&self, x: (f64, f64), y: (f64, f64), z: (f64, f64)) -> Option<Body> {
        let mid = |r: (f64, f64)| f64::midpoint(r.0, r.1);
        let size = |r: (f64, f64)| (r.1 - r.0).abs();
        let (w, h, l) = (size(x), size(y), size(z));
        if w >= h && w >= l {
            let end = |x| self.at(x, mid(y), mid(z));
            prism(end(x.0), end(x.1), self.v, h, l)
        } else if h >= l {
            let end = |y| self.at(mid(x), y, mid(z));
            prism(end(y.0), end(y.1), self.u, w, l)
        } else {
            let end = |z| self.at(mid(x), mid(y), z);
            prism(end(z.0), end(z.1), self.u, w, h)
        }
    }

    /// A bolt from `a` to `b`, square in section.
    fn bolt(&self, a: Point3, b: Point3, u: Vector3) -> Option<Body> {
        prism(a, b, u, self.d.bolt, self.d.bolt)
    }

    /// Bolts in the direction of the member through a plate of `width` by `height` centered `y`
    /// up, from `from` to `to`.
    fn end_bolts(&self, width: f64, (y, height): (f64, f64), z: (f64, f64)) -> Vec<Body> {
        spread(width, self.d.columns)
            .flat_map(|x| spread(height, self.d.rows).map(move |r| (x, y + r)))
            .filter_map(|(x, y)| self.bolt(self.at(x, y, z.0), self.at(x, y, z.1), self.u))
            .collect()
    }

    /// Bolts across the member through a plate of `height` over the range `z`, from `x.0` to
    /// `x.1`.
    fn web_bolts(&self, z: (f64, f64), height: f64, x: (f64, f64)) -> Vec<Body> {
        let middle = f64::midpoint(z.0, z.1);
        spread(z.1 - z.0, self.d.columns)
            .flat_map(|c| spread(height, self.d.rows).map(move |y| (middle + c, y)))
            .filter_map(|(z, y)| self.bolt(self.at(x.0, y, z), self.at(x.1, y, z), self.inward))
            .collect()
    }

    /// The thickness of the web, or of the whole section when it has none.
    fn web(&self) -> f64 {
        match self.section.shape {
            Shape::I | Shape::Tee => self.section.web,
            _ => self.section.width,
        }
    }

    /// The thickness of the flanges of a section that has them.
    fn flange(&self) -> f64 {
        match self.section.shape {
            Shape::I | Shape::Tee | Shape::Rhs => self.section.flange,
            _ => 0.0,
        }
    }

    /// A plate across the end `lift` away from it, with bolts of `reach` beyond both sides.
    fn across(&self, z: (f64, f64), reach: (f64, f64)) -> Option<Parts> {
        let (width, height) = self.d.plate(self.section);
        let half = |v: f64| (-v / 2.0, v / 2.0);
        Some(Parts {
            plates: vec![self.plate(half(width), half(height), z)?],
            bolts: self.end_bolts(width, (0.0, height), (z.0 - reach.0, z.1 + reach.1)),
        })
    }

    /// A plate beside the web, the bolts through both.
    fn fin(&self) -> Option<Parts> {
        let (width, height) = self.d.plate(self.section);
        let (web, t) = (self.web() / 2.0, self.d.thickness);
        Some(Parts {
            plates: vec![self.plate(
                (web, web + t),
                (-height / 2.0, height / 2.0),
                (0.0, width),
            )?],
            bolts: self.web_bolts((0.0, width), height, (-web - 0.01, web + t + 0.01)),
        })
    }

    /// An angle on each side of the web, bolted to it and to the support.
    fn cleats(&self) -> Option<Parts> {
        let (width, height) = self.d.plate(self.section);
        let (web, t) = (self.web() / 2.0, self.d.thickness);
        let half = (-height / 2.0, height / 2.0);
        let mut plates = Vec::new();
        let mut bolts = self.web_bolts((t, width), height, (-web - t - 0.01, web + t + 0.01));
        for side in [1.0, -1.0] {
            plates.push(self.plate((side * web, side * (web + t)), half, (0.0, width))?);
            plates.push(self.plate((side * (web + t), side * (web + width)), half, (0.0, t))?);
            let x = side * (web + (t + width) / 2.0);
            bolts.extend(
                spread(height, self.d.rows).filter_map(|y| {
                    self.bolt(self.at(x, y, -0.03), self.at(x, y, t + 0.01), self.u)
                }),
            );
        }
        Some(Parts { plates, bolts })
    }

    /// An end plate over the beam and a haunch under it, which tapers to nothing.
    fn haunch(&self) -> Option<Parts> {
        let (width, deep) = self.d.plate(self.section);
        let (t, half) = (self.d.thickness, self.section.depth / 2.0);
        let long = self.reach();
        // Under the member, whichever way its depth runs.
        let down = if self.v.z > 0.0 { -1.0 } else { 1.0 };
        let plate = (-down * (half + 0.02), down * (half + deep + 0.02));
        let web = (self.web() / 2.0).min(0.02);
        let flange = self.flange().max(0.008);
        let toe = self.at(0.0, down * half, t + long);
        let heel = self.at(0.0, down * (half + deep), t);
        let corners = [self.at(0.0, down * half, t), toe, heel];
        Some(Parts {
            plates: vec![
                self.plate((-width / 2.0, width / 2.0), plate, (0.0, t))?,
                wedge(corners, self.u, 2.0 * web)?,
                prism(heel, toe, self.u, self.section.width, flange)?,
            ],
            bolts: self.end_bolts(
                width,
                (f64::midpoint(plate.0, plate.1), (plate.1 - plate.0).abs()),
                (-0.03, t + 0.01),
            ),
        })
    }

    /// Plates over both flanges and beside the web that join the member to the next in its line.
    fn splice(&self) -> Option<Parts> {
        let (width, height) = self.d.plate(self.section);
        let (t, half, long) = (self.d.thickness, self.section.depth / 2.0, self.reach());
        let web = self.web() / 2.0;
        let mut plates = Vec::new();
        let mut bolts = Vec::new();
        for side in [1.0, -1.0] {
            let y = (side * half, side * (half + t));
            plates.push(self.plate((-width / 2.0, width / 2.0), y, (-long, long))?);
            let x = (side * web, side * (web + t));
            plates.push(self.plate(x, (-height / 2.0, height / 2.0), (-long, long))?);
            let through = (
                side * (half - self.flange() - 0.01),
                side * (half + t + 0.01),
            );
            for z in [1.0, -1.0] {
                bolts.extend(
                    spread(width, 2)
                        .flat_map(|x| {
                            spread(long, self.d.rows).map(move |r| (x, z * long / 2.0 + r))
                        })
                        .filter_map(|(x, z)| {
                            let at = |y| self.at(x, y, z);
                            self.bolt(at(through.0), at(through.1), self.u)
                        }),
                );
            }
        }
        for z in [(0.0, long), (-long, 0.0)] {
            bolts.extend(self.web_bolts(z, height, (-web - t - 0.01, web + t + 0.01)));
        }
        Some(Parts { plates, bolts })
    }

    /// A plate in the plane of a brace that takes its end: in the slot of a hollow section, else
    /// beside the web.
    fn gusset(&self) -> Option<Parts> {
        let (width, height) = self.d.plate(self.section);
        let t = self.d.thickness;
        let web = self.web() / 2.0;
        let (x, through) = if matches!(self.section.shape, Shape::Rhs | Shape::Chs) {
            ((-t / 2.0, t / 2.0), (-web - 0.01, web + 0.01))
        } else {
            ((web, web + t), (-web - 0.01, web + t + 0.01))
        };
        let y = (-height / 2.0, height / 2.0);
        // The bolts stay inside the member's own depth.
        let grip = (0.0, width);
        Some(Parts {
            plates: vec![self.plate(x, y, (-self.reach(), width))?],
            bolts: self.web_bolts(grip, height.min(self.section.depth), through),
        })
    }

    /// A pair of plates between the flanges.
    fn stiffener(&self) -> Option<Parts> {
        if !matches!(self.section.shape, Shape::I) {
            return None;
        }
        let (width, height) = self.d.plate(self.section);
        let web = self.web() / 2.0;
        let (z, y) = (self.d.reach, (-height / 2.0, height / 2.0));
        let along = (z - self.d.thickness / 2.0, z + self.d.thickness / 2.0);
        let plates = [1.0, -1.0]
            .into_iter()
            .map(|side| self.plate((side * web, side * (web + width)), y, along))
            .collect::<Option<_>>()?;
        Some(Parts {
            plates,
            bolts: Vec::new(),
        })
    }

    /// How far the connection runs along the member.
    fn reach(&self) -> f64 {
        let usual = match self.d.kind {
            ConnectionKind::Haunch => 1.2 * self.section.depth,
            ConnectionKind::Splice => (self.section.depth / 2.0).max(0.15),
            _ => 0.1,
        };
        if self.d.reach > 0.0 {
            self.d.reach
        } else {
            usual
        }
    }
}

/// The triangle `corners`, `thickness` thick along `u`.
fn wedge(corners: [Point3; 3], u: Vector3, thickness: f64) -> Option<Body> {
    let [a, b, c] = corners;
    // The frame and the outline come from a bar along the first side.
    let mut out = prism(a, b, u, thickness, thickness)?;
    let x = (b - a).try_normalize(1.0e-12)?;
    let y = u.cross(&x);
    let flat = |p: Point3| [(p - a).dot(&x), (p - a).dot(&y)];
    let mut ring = vec![flat(a), flat(b), flat(c)];
    let twice = (b - a).cross(&(c - a)).norm();
    if (c - a).dot(&y) < 0.0 {
        ring.reverse();
    }
    let half = u * (thickness / 2.0);
    let solid = crate::profile::sweep(&[ring], a - half, a + half, x, y).ok()?;
    let bounds = solid.bounding_box();
    out.z = (bounds.min().z, bounds.max().z);
    out.volume = twice / 2.0 * thickness;
    out.solids = vec![solid];
    Some(out)
}

/// The parts of the connection `object`; `None` when its host cannot take it.
#[must_use]
pub fn parts(snapshot: &Snapshot, object: &Object) -> Option<Parts> {
    let d = Connection::from_values(&object.values).filter(Connection::sizes_ok)?;
    let host = crate::spatial::get(snapshot, d.host)?;
    let kind = crate::spatial::type_of(snapshot, d.host)?;
    if !d.kind.hosts().contains(&kind.as_str()) {
        return None;
    }
    let body = structural::body(snapshot, &host)?;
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
    let end = match d.kind {
        ConnectionKind::BasePlate => BeamEnd::Start,
        ConnectionKind::CapPlate => BeamEnd::End,
        _ => d.end,
    };
    let (end, inward) = match end {
        BeamEnd::Start => (from, axis),
        BeamEnd::End => (to, -axis),
    };
    let joint = Joint {
        d: &d,
        section: &body.section,
        end,
        inward,
        u,
        v: axis.cross(&u),
    };
    let t = d.thickness;
    match d.kind {
        // Under the column's foot, the anchors down into the concrete.
        ConnectionKind::BasePlate => joint.across((-t, 0.0), (0.3, 0.03)),
        ConnectionKind::CapPlate => joint.across((-t, 0.0), (0.03, 0.01)),
        ConnectionKind::EndPlate => joint.across((0.0, t), (0.03, 0.01)),
        ConnectionKind::FinPlate => joint.fin(),
        ConnectionKind::AngleCleat => joint.cleats(),
        ConnectionKind::Haunch => joint.haunch(),
        ConnectionKind::Splice => joint.splice(),
        ConnectionKind::Gusset => joint.gusset(),
        ConnectionKind::Stiffener => joint.stiffener(),
    }
}

/// Plates and bolts as one body; the section and frame are those of the first plate.
pub(crate) fn body(snapshot: &Snapshot, object: &Object) -> Option<Body> {
    let parts = parts(snapshot, object)?;
    let mut all = parts.plates.into_iter().chain(parts.bolts);
    let mut out = all.next()?;
    for b in all {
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

/// The fields a connection got later.
pub(crate) fn late_fields() -> Vec<FieldDecl> {
    let size = types::optional_length;
    vec![size("reach", REACH_RANGE), size("weld", WELD_RANGE)]
}

const _: () = assert!(f::PINNED == 10 && f::HOST == 1);
