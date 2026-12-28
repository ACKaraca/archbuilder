//! Reinforcement: one record per set of like bars in a column, beam, floor or wall. The bars are
//! derived from the host each time, so they follow a resized or moved host and leave with it.

use arc_base::ObjectId;
use arc_base::math::{Point3, Vector3};
use arc_doc::{FieldDecl, Object, OnDelete, Snapshot, TypeKey, Value, ValueType};

use crate::profile::{Material, Section, Shape};
use crate::structural::{self, Body, LateralJustification, VerticalJustification};
use crate::types::{
    self, BEAM, COLUMN, FLOOR, WALL, coded_field, length_field, name_field, pinned_field, real,
    rebar as f, reference_to,
};

/// The range of a bar diameter, in meters.
pub const DIAMETER_RANGE: (f64, f64) = (0.006, 0.05);
/// The range of the concrete cover, in meters.
pub const COVER_RANGE: (f64, f64) = (0.01, 0.2);
/// The range of a bar spacing, in meters.
pub const SPACING_RANGE: (f64, f64) = (0.05, 1.0);
/// The range of the length of a confinement zone, in meters.
pub const END_LENGTH_RANGE: (f64, f64) = (0.0, 10.0);
/// The most longitudinal bars on one face.
pub const MAX_PER_FACE: i64 = 12;
/// The bars a set stays under: one that reaches this is refused, as bars would be missing.
pub const MAX_BARS: usize = 5000;
/// The density of reinforcing steel, in kilograms per cubic meter.
pub const DENSITY: f64 = 7850.0;

coded! {
    /// How the bars of a set are laid out.
    BarLayout {
        /// Straight bars along a column or beam.
        #[default]
        Longitudinal = 0, "longitudinal";
        /// Closed ties around a column or beam.
        Ties = 1, "ties";
        /// Two crossing layers in a floor or wall.
        Mesh = 2, "mesh";
    }
}

coded! {
    /// The face of a floor or wall a mesh lies at.
    MeshFace {
        /// The bottom of a floor, the first face of a wall.
        #[default]
        First = 0, "first_face";
        /// The top of a floor, the other face of a wall.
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

/// The authored data of a set, lengths in meters.
#[derive(Debug, Clone, PartialEq)]
pub struct Rebar {
    /// The column, beam, floor or wall the bars are in.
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
}

/// One derived bar: its center line and its cut length with hooks and bends.
#[derive(Debug, Clone)]
pub struct Bar {
    /// The corners of the center line.
    pub path: Vec<Point3>,
    /// The cut length.
    pub length: f64,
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
        })
    }

    /// The field values of a record of this set named `name`.
    #[must_use]
    pub fn values(&self, name: &str) -> Vec<Option<Value>> {
        let l = |v| Some(types::length(v));
        vec![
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
        ]
    }

    /// Whether every size is in its range.
    #[must_use]
    pub fn sizes_ok(&self) -> bool {
        within(self.diameter, DIAMETER_RANGE)
            && within(self.cover, COVER_RANGE)
            && within(self.spacing, SPACING_RANGE)
            && within(self.end_spacing, SPACING_RANGE)
            && within(self.end_length, END_LENGTH_RANGE)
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
    // shortcut: rectangular concrete sections only; circular cages when a circular tie is drawn.
    let s = &body.section;
    // shortcut: no bars along a bent axis; bend them along `path` when bent beams are detailed.
    if s.shape != Shape::Rect || s.class != Material::Concrete || body.path.len() > 2 {
        return Vec::new();
    }
    let (from, to, u) = body.frame;
    let length = (to - from).norm();
    let w: Vector3 = (to - from) / length;
    let v = w.cross(&u);
    let half = |size: f64| size / 2.0 - d.cover - d.diameter / 2.0;
    let (hu, hv) = (half(s.width), half(s.depth));
    if hu <= 0.0 || hv <= 0.0 || length <= 2.0 * d.cover {
        return Vec::new();
    }
    let at = |x: f64, y: f64, z: f64| from + u * x + v * y + w * z;
    if d.layout == BarLayout::Longitudinal {
        let sides = across(hv, d.count_y)
            .skip(1)
            .take(usize::try_from(d.count_y - 2).unwrap_or(0))
            .flat_map(|y| [(-hu, y), (hu, y)]);
        return across(hu, d.count_x)
            .flat_map(|x| [(x, -hv), (x, hv)])
            .chain(sides)
            .map(|(x, y)| Bar {
                path: vec![at(x, y, d.cover), at(x, y, length - d.cover)],
                length: length - 2.0 * d.cover,
            })
            .collect();
    }
    // Two hooks, less two diameters for each of the three bends between the sides.
    let cut = 4.0 * (hu + hv) + 2.0 * (10.0 * d.diameter).max(0.075) - 6.0 * d.diameter;
    stations(d, length)
        .into_iter()
        .map(|z| Bar {
            path: [(-hu, -hv), (hu, -hv), (hu, hv), (-hu, hv), (-hu, -hv)]
                .iter()
                .map(|(x, y)| at(*x, *y, z))
                .collect(),
            length: cut,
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

fn straight(from: Point3, to: Point3) -> Bar {
    Bar {
        length: (to - from).norm(),
        path: vec![from, to],
    }
}

fn mesh(snapshot: &Snapshot, d: &Rebar, host: &Object) -> Vec<Bar> {
    if crate::spatial::type_of(snapshot, host.id).as_deref() == Some(FLOOR) {
        // shortcut: level floors only; follow the slope plane when sloped slabs are reinforced.
        let Some(floor) = crate::floor::Derived::of(snapshot, host).filter(|f| f.arrow.is_none())
        else {
            return Vec::new();
        };
        let thickness = floor.floor.thickness;
        return grid(d, &floor.boundary.loops)
            .into_iter()
            .map(|([a, b], layer)| {
                let z = match d.face {
                    MeshFace::First => floor.top - thickness + depth_of(d, layer),
                    MeshFace::Second => floor.top - depth_of(d, layer),
                };
                straight(Point3::new(a[0], a[1], z), Point3::new(b[0], b[1], z))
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
            straight(point(a), point(b))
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
    host.targets = [COLUMN, BEAM, FLOOR, WALL]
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
