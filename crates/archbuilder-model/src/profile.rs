//! Cross sections of structural members: named shapes with their outline, section properties and
//! the body swept along a straight axis.
//!
//! A section lies in its own plane with `u` across its width and `v` up its depth, centred on the
//! middle of its bounding box. Outer loops run counterclockwise and holes clockwise. Properties
//! are computed from the outline, so they agree with the body that is drawn and measured.

use arc_base::math::{Point3, Vector3};
use arc_base::{Limits, Result, Tolerance};
use arc_doc::Value;
use arc_geom::{FaceTag, PolyFace, Polyhedron};

use crate::types::{self, section_type};

/// The range of a section's depth and width, in meters.
pub const SIZE_RANGE: (f64, f64) = (0.01, 10.0);
/// The range of a web, flange or wall thickness, in meters.
pub const PLATE_RANGE: (f64, f64) = (0.001, 2.0);
/// The range of a root radius, in meters; 0 is a sharp corner.
pub const RADIUS_RANGE: (f64, f64) = (0.0, 0.5);
/// The longest material name, in bytes.
pub const MAX_MATERIAL: usize = 128;
/// The thickness of a profiled sheet, in meters.
pub const SHEET_RANGE: (f64, f64) = (0.000_4, 0.01);
/// Segments of a full circle in a round or circular hollow section.
const CIRCLE: u32 = 32;
/// Segments of a root fillet.
const FILLET: u32 = 8;

coded! {
    /// The shape of a section.
    Shape {
        /// A solid rectangle.
        #[default]
        Rect = 0, "rect";
        /// A solid circle of the depth's diameter.
        Round = 1, "round";
        /// An I or H section with equal flanges.
        I = 2, "i";
        /// A channel with the web on the left.
        Channel = 3, "channel";
        /// An angle of the web's thickness.
        Angle = 4, "angle";
        /// A tee with the flange on top.
        Tee = 5, "tee";
        /// A rectangular hollow section.
        Rhs = 6, "rhs";
        /// A circular hollow section.
        Chs = 7, "chs";
        /// A profiled sheet of the web's thickness with ribs the flange apart.
        Deck = 8, "deck";
        /// A slab unit with round holes along it, the web between them and the flange over them.
        Cored = 9, "cored";
    }
}

coded! {
    /// What a section is made of, which gives its density and its place in quantities.
    Material {
        /// Reinforced concrete.
        #[default]
        Concrete = 0, "concrete";
        /// Structural steel.
        Steel = 1, "steel";
        /// Sawn or glued timber.
        Timber = 2, "timber";
        /// Aluminium.
        Aluminium = 3, "aluminium";
    }
}

impl Material {
    /// The density, in kilograms per cubic meter.
    #[must_use]
    pub const fn density(self) -> f64 {
        match self {
            Self::Concrete => 2500.0,
            Self::Steel => 7850.0,
            Self::Timber => 450.0,
            Self::Aluminium => 2700.0,
        }
    }

    /// The modulus of elasticity used by the analysis, in pascals.
    #[must_use]
    pub const fn elastic_modulus(self) -> f64 {
        match self {
            Self::Concrete => 31.0e9,
            Self::Steel => 210.0e9,
            Self::Timber => 11.0e9,
            Self::Aluminium => 70.0e9,
        }
    }
}

/// A section: authored data only, lengths in meters.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    /// The name, such as a standard designation.
    pub name: String,
    /// The shape.
    pub shape: Shape,
    /// The overall depth (along `v`).
    pub depth: f64,
    /// The overall width (along `u`).
    pub width: f64,
    /// The web thickness; the wall thickness of a hollow section and the leg of an angle.
    pub web: f64,
    /// The flange thickness.
    pub flange: f64,
    /// The root radius of an I section.
    pub radius: f64,
    /// The material's name, such as a grade.
    pub material: String,
    /// The material class.
    pub class: Material,
}

/// The properties of a section about its centroid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Properties {
    /// The area, in square meters.
    pub area: f64,
    /// The second moment of area about the axis across the width (bending in the depth), in m^4.
    pub iy: f64,
    /// The second moment of area about the axis up the depth, in m^4.
    pub iz: f64,
    /// The torsion constant, in m^4.
    pub torsion: f64,
    /// The centroid in section coordinates.
    pub centroid: [f64; 2],
}

/// The points of an arc about `c` from `from` turning by `turn` radians in `steps` segments.
fn arc(c: [f64; 2], radius: f64, from: f64, turn: f64, steps: u32) -> Vec<[f64; 2]> {
    (0..=steps)
        .map(|k| {
            let t = from + turn * f64::from(k) / f64::from(steps);
            [c[0] + radius * t.cos(), c[1] + radius * t.sin()]
        })
        .collect()
}

fn circle(radius: f64) -> Vec<[f64; 2]> {
    let mut out = arc([0.0, 0.0], radius, 0.0, std::f64::consts::TAU, CIRCLE);
    out.pop();
    out
}

fn rect(w: f64, h: f64) -> Vec<[f64; 2]> {
    let (w, h) = (w / 2.0, h / 2.0);
    vec![[-w, -h], [w, -h], [w, h], [-w, h]]
}

impl Section {
    /// A solid rectangle `width` x `depth` of concrete.
    #[must_use]
    pub fn rectangle(name: &str, width: f64, depth: f64) -> Self {
        Self {
            name: name.to_owned(),
            shape: Shape::Rect,
            depth,
            width,
            web: 0.0,
            flange: 0.0,
            radius: 0.0,
            material: "C30/37".to_owned(),
            class: Material::Concrete,
        }
    }

    /// The section of a record's field values.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        let m = |at| types::meters(values, at);
        Some(Self {
            name: types::text(values, section_type::NAME)?.to_owned(),
            shape: Shape::of_field(values, section_type::SHAPE),
            depth: m(section_type::DEPTH)?,
            width: m(section_type::WIDTH)?,
            web: m(section_type::WEB).unwrap_or(0.0),
            flange: m(section_type::FLANGE).unwrap_or(0.0),
            radius: m(section_type::RADIUS).unwrap_or(0.0),
            material: types::text(values, section_type::MATERIAL)
                .unwrap_or_default()
                .to_owned(),
            class: Material::of_field(values, section_type::CLASS),
        })
    }

    /// The field values of a record of this section.
    #[must_use]
    pub fn values(&self) -> Vec<Option<Value>> {
        let l = |v| Some(types::length(v));
        vec![
            Some(Value::String(self.name.clone())),
            Some(Value::Enum(self.shape.code())),
            l(self.depth),
            l(self.width),
            l(self.web),
            l(self.flange),
            l(self.radius),
            Some(Value::String(self.material.clone())),
            Some(Value::Enum(self.class.code())),
        ]
    }

    /// Whether every size is finite, in range, and the plates fit inside the section.
    #[must_use]
    pub fn sizes_ok(&self) -> bool {
        let within = |v: f64, (lo, hi): (f64, f64)| v.is_finite() && v >= lo && v <= hi;
        let outline = within(self.depth, SIZE_RANGE) && within(self.width, SIZE_RANGE);
        let plate = |v: f64| within(v, PLATE_RANGE);
        outline
            && within(self.radius, RADIUS_RANGE)
            && match self.shape {
                Shape::Rect => true,
                Shape::Round => (self.width - self.depth).abs() < 1.0e-9,
                Shape::I => {
                    plate(self.web)
                        && plate(self.flange)
                        && self.web + 2.0 * self.radius < self.width - 1.0e-4
                        && 2.0 * (self.flange + self.radius) < self.depth - 1.0e-4
                }
                Shape::Channel | Shape::Tee => {
                    plate(self.web)
                        && plate(self.flange)
                        && self.web < self.width - 1.0e-4
                        && 2.0 * self.flange < self.depth - 1.0e-4
                }
                Shape::Angle => plate(self.web) && self.web < self.width.min(self.depth) - 1.0e-4,
                Shape::Rhs => {
                    plate(self.web) && 2.0 * self.web < self.width.min(self.depth) - 1.0e-4
                }
                Shape::Deck => {
                    within(self.web, SHEET_RANGE)
                        && self.flange >= 2.0 * self.depth.min(0.02)
                        && self.flange <= self.width
                        && self.web * 4.0 < self.depth
                        && self.width / self.flange < 40.0
                }
                Shape::Cored => {
                    let hole = self.depth - 2.0 * self.flange;
                    plate(self.web)
                        && plate(self.flange)
                        && hole > 0.01
                        && self.width > hole + 2.0 * self.web
                        && self.width / hole < 60.0
                }
                Shape::Chs => {
                    plate(self.web)
                        && (self.width - self.depth).abs() < 1.0e-9
                        && 2.0 * self.web < self.depth - 1.0e-4
                }
            }
    }

    /// The loops of the section: the outer one counterclockwise, then the holes clockwise.
    #[must_use]
    pub fn loops(&self) -> Vec<Vec<[f64; 2]>> {
        let (b, h) = (self.width / 2.0, self.depth / 2.0);
        let (tw, tf, r) = (self.web, self.flange, self.radius);
        match self.shape {
            Shape::Rect => vec![rect(self.width, self.depth)],
            Shape::Round => vec![circle(h)],
            Shape::I => vec![i_outline(b, h, tw / 2.0, tf, r)],
            Shape::Channel => vec![vec![
                [-b, -h],
                [b, -h],
                [b, -h + tf],
                [-b + tw, -h + tf],
                [-b + tw, h - tf],
                [b, h - tf],
                [b, h],
                [-b, h],
            ]],
            Shape::Angle => vec![vec![
                [-b, -h],
                [b, -h],
                [b, -h + tw],
                [-b + tw, -h + tw],
                [-b + tw, h],
                [-b, h],
            ]],
            Shape::Tee => {
                let s = tw / 2.0;
                vec![vec![
                    [-s, -h],
                    [s, -h],
                    [s, h - tf],
                    [b, h - tf],
                    [b, h],
                    [-b, h],
                    [-b, h - tf],
                    [-s, h - tf],
                ]]
            }
            Shape::Rhs => {
                let mut hole = rect(self.width - 2.0 * tw, self.depth - 2.0 * tw);
                hole.reverse();
                vec![rect(self.width, self.depth), hole]
            }
            Shape::Chs => {
                let mut hole = circle(h - tw);
                hole.reverse();
                vec![circle(h), hole]
            }
            Shape::Deck => vec![deck_outline(self.width, h, tw, tf)],
            Shape::Cored => {
                let hole = self.depth - 2.0 * tf;
                let n = ((self.width - tw) / (hole + tw) + 1.0e-6).floor().max(1.0);
                let step = (self.width - tw) / n;
                #[allow(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "at most sixty holes"
                )]
                let holes = (0..n as u32).map(|k| {
                    let x = -b + tw / 2.0 + step * (f64::from(k) + 0.5);
                    circle(hole / 2.0)
                        .iter()
                        .rev()
                        .map(|p| [p[0] + x, p[1]])
                        .collect()
                });
                std::iter::once(rect(self.width, self.depth))
                    .chain(holes)
                    .collect()
            }
        }
    }

    /// The area, centroid, second moments and torsion constant.
    #[must_use]
    pub fn properties(&self) -> Properties {
        let loops = self.loops();
        let (mut a, mut sx, mut sy, mut ixx, mut iyy) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for ring in &loops {
            for (p, q) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                let cross = p[0] * q[1] - q[0] * p[1];
                a += cross / 2.0;
                sx += (p[0] + q[0]) * cross / 6.0;
                sy += (p[1] + q[1]) * cross / 6.0;
                ixx += (p[1] * p[1] + p[1] * q[1] + q[1] * q[1]) * cross / 12.0;
                iyy += (p[0] * p[0] + p[0] * q[0] + q[0] * q[0]) * cross / 12.0;
            }
        }
        let centroid = if a > 0.0 {
            [sx / a, sy / a]
        } else {
            [0.0, 0.0]
        };
        let iy = ixx - a * centroid[1] * centroid[1];
        let iz = iyy - a * centroid[0] * centroid[0];
        Properties {
            area: a,
            iy,
            iz,
            torsion: self.torsion(a, iy, iz),
            centroid,
        }
    }

    /// Thin-wall estimates for open and closed sections, the classical formulas for solid ones.
    fn torsion(&self, area: f64, iy: f64, iz: f64) -> f64 {
        let (b, h, tw, tf) = (self.width, self.depth, self.web, self.flange);
        match self.shape {
            Shape::Round | Shape::Chs => iy + iz,
            Shape::Rect | Shape::Cored => {
                let (long, short) = (b.max(h), b.min(h));
                let k = short / long;
                long * short.powi(3) * (1.0 / 3.0 - 0.21 * k * (1.0 - k.powi(4) / 12.0))
            }
            Shape::I | Shape::Channel => (2.0 * b * tf.powi(3) + (h - 2.0 * tf) * tw.powi(3)) / 3.0,
            Shape::Tee => (b * tf.powi(3) + (h - tf) * tw.powi(3)) / 3.0,
            Shape::Angle | Shape::Deck => area * tw * tw / 3.0,
            Shape::Rhs => {
                let (bm, hm) = (b - tw, h - tw);
                2.0 * tw * bm * bm * hm * hm / (bm + hm)
            }
        }
    }

    /// The mass of one meter of the section, in kilograms.
    #[must_use]
    pub fn mass_per_meter(&self) -> f64 {
        self.properties().area * self.class.density()
    }
}

/// The outline of a profiled sheet `width` wide between the heights `-h` and `h`, `t` thick, with
/// ribs `pitch` apart, counterclockwise.
fn deck_outline(width: f64, h: f64, t: f64, pitch: f64) -> Vec<[f64; 2]> {
    let n = (width / pitch).round().max(1.0);
    let step = width / n;
    let mut line = Vec::new();
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "at most forty ribs"
    )]
    for k in 0..n as u32 {
        let x = -width / 2.0 + step * f64::from(k);
        // The flat on top, down the side, the rib and up again.
        for (along, z) in [(0.0, h), (0.45, h), (0.55, -h), (0.9, -h)] {
            line.push([x + step * along, z]);
        }
    }
    line.push([width / 2.0, h]);
    // The sheet is as thick measured straight up; its top and underside keep to the depth.
    let side =
        |up: f64| move |p: &[f64; 2]| [p[0], if p[1] > 0.0 { p[1] - t + up } else { p[1] + up }];
    let mut out: Vec<[f64; 2]> = line.iter().map(side(0.0)).collect();
    out.extend(line.iter().rev().map(side(t)));
    out
}

/// The outline of an I section with half width `b`, half depth `h`, half web `s`, flange `tf` and
/// root radius `r`, counterclockwise from the lower left corner.
fn i_outline(b: f64, h: f64, s: f64, tf: f64, r: f64) -> Vec<[f64; 2]> {
    let quarter = -std::f64::consts::FRAC_PI_2;
    let steps = if r > 0.0 { FILLET } else { 0 };
    let fillet = |c: [f64; 2], from: f64| {
        if steps == 0 {
            vec![c]
        } else {
            arc(c, r, from, quarter, steps)
        }
    };
    let (web, inner) = (s + r, h - tf - r);
    let mut out = vec![[-b, -h], [b, -h], [b, -h + tf]];
    out.extend(fillet([web, -inner], -std::f64::consts::FRAC_PI_2));
    out.extend(fillet([web, inner], std::f64::consts::PI));
    out.extend([[b, h - tf], [b, h], [-b, h], [-b, h - tf]]);
    out.extend(fillet([-web, inner], std::f64::consts::FRAC_PI_2));
    out.extend(fillet([-web, -inner], 0.0));
    out.push([-b, -h + tf]);
    out
}

/// The body of the section `loops` swept from `a` to `b`, with section axes `u` and `v`, which
/// must make a right-handed frame with the axis.
///
/// # Errors
/// The solid kernel's errors for a body too thin or too short to be a solid.
pub fn sweep(
    loops: &[Vec<[f64; 2]>],
    a: Point3,
    b: Point3,
    u: Vector3,
    v: Vector3,
) -> Result<Polyhedron> {
    through(&[a, b].map(|base| {
        loops
            .iter()
            .map(|ring| ring.iter().map(|p| base + u * p[0] + v * p[1]).collect())
            .collect()
    }))
}

/// Whether the four corners `side` lie in one plane: those of a member that turns as it rises
/// do not.
fn flat(vertices: &[Point3], side: &[u32]) -> bool {
    let at = |k: usize| {
        side.get(k)
            .and_then(|i| usize::try_from(*i).ok())
            .and_then(|i| vertices.get(i))
    };
    let (Some(a), Some(b), Some(c), Some(d)) = (at(0), at(1), at(2), at(3)) else {
        return true;
    };
    (b - a)
        .cross(&(c - a))
        .try_normalize(1.0e-12)
        .is_none_or(|n| n.dot(&(d - a)).abs() < 1.0e-7)
}

/// Whether the edge from the vertex `a` to `b` runs along a fixed oblique direction: the two sides
/// of a plate, whose edges run opposite ways, are split along the same diagonal and keep its
/// thickness.
fn ahead(vertices: &[Point3], a: u32, b: u32) -> bool {
    let at = |i: u32| usize::try_from(i).ok().and_then(|i| vertices.get(i));
    at(a)
        .zip(at(b))
        .is_some_and(|(a, b)| (b - a).dot(&Vector3::new(0.61, 0.53, 0.59)) > 0.0)
}

/// The body through the loops of a section at each of its `stations`, which have the same loops
/// with the same number of points. A side that is not flat is two triangles.
///
/// # Errors
/// The solid kernel's errors for a body too thin or too short to be a solid.
pub(crate) fn through(stations: &[Vec<Vec<Point3>>]) -> Result<Polyhedron> {
    let mut vertices: Vec<Point3> = Vec::new();
    let mut faces: Vec<PolyFace> = Vec::new();
    // The first vertex of each loop at the station before.
    let mut before: Vec<Vec<u32>> = Vec::new();
    let mut start: Vec<Vec<u32>> = Vec::new();
    for loops in stations {
        let mut here: Vec<Vec<u32>> = Vec::with_capacity(loops.len());
        for ring in loops {
            let first = u32::try_from(vertices.len()).unwrap_or(u32::MAX);
            let count = u32::try_from(ring.len()).unwrap_or(u32::MAX);
            vertices.extend(ring.iter().copied());
            here.push((first..first.saturating_add(count)).collect());
        }
        for (a, b) in before.iter().zip(&here) {
            let sides = a.iter().zip(b);
            for ((a0, b0), (a1, b1)) in sides.clone().zip(sides.cycle().skip(1)) {
                let side = vec![*a0, *a1, *b1, *b0];
                if flat(&vertices, &side) {
                    faces.push(PolyFace::new(side));
                } else if ahead(&vertices, *a0, *a1) {
                    faces.push(PolyFace::new(vec![*a0, *a1, *b0]));
                    faces.push(PolyFace::new(vec![*a1, *b1, *b0]));
                } else {
                    faces.push(PolyFace::new(vec![*a0, *a1, *b1]));
                    faces.push(PolyFace::new(vec![*a0, *b1, *b0]));
                }
            }
        }
        if before.is_empty() {
            start = here
                .iter()
                .map(|r| r.iter().rev().copied().collect())
                .collect();
        }
        before = here;
    }
    for (rings, tag) in [(start, FaceTag::Bottom), (before, FaceTag::Top)] {
        let mut rings = rings.into_iter();
        if let Some(outer) = rings.next() {
            faces.push(PolyFace {
                outer,
                holes: rings.collect(),
                tag,
            });
        }
    }
    Polyhedron::new(vertices, faces, &Tolerance::DEFAULT, &Limits::DEFAULT)
}

/// Depth, width, web, flange and root radius in millimeters of the European I and H series.
type Row = (u32, f64, f64, f64, f64, f64);

const IPE: [Row; 18] = [
    (80, 80.0, 46.0, 3.8, 5.2, 5.0),
    (100, 100.0, 55.0, 4.1, 5.7, 7.0),
    (120, 120.0, 64.0, 4.4, 6.3, 7.0),
    (140, 140.0, 73.0, 4.7, 6.9, 7.0),
    (160, 160.0, 82.0, 5.0, 7.4, 9.0),
    (180, 180.0, 91.0, 5.3, 8.0, 9.0),
    (200, 200.0, 100.0, 5.6, 8.5, 12.0),
    (220, 220.0, 110.0, 5.9, 9.2, 12.0),
    (240, 240.0, 120.0, 6.2, 9.8, 15.0),
    (270, 270.0, 135.0, 6.6, 10.2, 15.0),
    (300, 300.0, 150.0, 7.1, 10.7, 15.0),
    (330, 330.0, 160.0, 7.5, 11.5, 18.0),
    (360, 360.0, 170.0, 8.0, 12.7, 18.0),
    (400, 400.0, 180.0, 8.6, 13.5, 21.0),
    (450, 450.0, 190.0, 9.4, 14.6, 21.0),
    (500, 500.0, 200.0, 10.2, 16.0, 21.0),
    (550, 550.0, 210.0, 11.1, 17.2, 24.0),
    (600, 600.0, 220.0, 12.0, 19.0, 24.0),
];

const HEA: [Row; 15] = [
    (100, 96.0, 100.0, 5.0, 8.0, 12.0),
    (120, 114.0, 120.0, 5.0, 8.0, 12.0),
    (140, 133.0, 140.0, 5.5, 8.5, 12.0),
    (160, 152.0, 160.0, 6.0, 9.0, 15.0),
    (180, 171.0, 180.0, 6.0, 9.5, 15.0),
    (200, 190.0, 200.0, 6.5, 10.0, 18.0),
    (220, 210.0, 220.0, 7.0, 11.0, 18.0),
    (240, 230.0, 240.0, 7.5, 12.0, 21.0),
    (260, 250.0, 260.0, 7.5, 12.5, 24.0),
    (280, 270.0, 280.0, 8.0, 13.0, 24.0),
    (300, 290.0, 300.0, 8.5, 14.0, 27.0),
    (320, 310.0, 300.0, 9.0, 15.5, 27.0),
    (340, 330.0, 300.0, 9.5, 16.5, 27.0),
    (360, 350.0, 300.0, 10.0, 17.5, 27.0),
    (400, 390.0, 300.0, 11.0, 19.0, 27.0),
];

const HEB: [Row; 15] = [
    (100, 100.0, 100.0, 6.0, 10.0, 12.0),
    (120, 120.0, 120.0, 6.5, 11.0, 12.0),
    (140, 140.0, 140.0, 7.0, 12.0, 12.0),
    (160, 160.0, 160.0, 8.0, 13.0, 15.0),
    (180, 180.0, 180.0, 8.5, 14.0, 15.0),
    (200, 200.0, 200.0, 9.0, 15.0, 18.0),
    (220, 220.0, 220.0, 9.5, 16.0, 18.0),
    (240, 240.0, 240.0, 10.0, 17.0, 21.0),
    (260, 260.0, 260.0, 10.0, 17.5, 24.0),
    (280, 280.0, 280.0, 10.5, 18.0, 24.0),
    (300, 300.0, 300.0, 11.0, 19.0, 27.0),
    (320, 320.0, 300.0, 11.5, 20.5, 27.0),
    (340, 340.0, 300.0, 12.0, 21.5, 27.0),
    (360, 360.0, 300.0, 12.5, 22.5, 27.0),
    (400, 400.0, 300.0, 13.5, 24.0, 27.0),
];

/// The section a designation names, or `None`:
///
/// - `IPE300`, `HEA200`, `HEB160`: the European rolled series, steel;
/// - `30x50`, `300x500`: a concrete rectangle, width by depth (both below 100 are centimeters,
///   else millimeters); `D40`, `D400`: a concrete circle of that diameter;
/// - `RHS100x50x5`, `SHS100x5`, `CHS114x5`, `L100x10`, `C100x50x1.5`: steel, in millimeters;
/// - `T50x150`: a timber rectangle, width by depth in millimeters;
/// - `TR55x915x0.8x183`: a profiled steel sheet, depth by width by thickness by distance of ribs;
/// - `HC200x1200`: a concrete slab unit with holes, depth by width.
#[must_use]
pub fn designation(text: &str) -> Option<Section> {
    let name: String = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .take(32)
        .collect::<String>()
        .to_ascii_uppercase()
        .replace(['×', '*'], "X");
    let steel = |shape, depth: f64, width: f64, web: f64, flange: f64, radius: f64| Section {
        name: name.clone(),
        shape,
        depth: depth / 1000.0,
        width: width / 1000.0,
        web: web / 1000.0,
        flange: flange / 1000.0,
        radius: radius / 1000.0,
        material: "S275".to_owned(),
        class: Material::Steel,
    };
    let numbers = |rest: &str| -> Option<Vec<f64>> {
        rest.split('X')
            .map(|p| p.parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0))
            .collect()
    };
    let found = if let Some((rows, rest)) =
        [("IPE", &IPE[..]), ("HEA", &HEA[..]), ("HEB", &HEB[..])]
            .into_iter()
            .find_map(|(p, rows)| name.strip_prefix(p).map(|rest| (rows, rest)))
    {
        let size: u32 = rest.parse().ok()?;
        let row = rows.iter().find(|r| r.0 == size)?;
        steel(Shape::I, row.1, row.2, row.3, row.4, row.5)
    } else if let Some(rest) = name.strip_prefix("RHS") {
        let n = numbers(rest)?;
        let [d, b, t] = n.as_slice() else {
            return None;
        };
        steel(Shape::Rhs, *d, *b, *t, *t, 0.0)
    } else if let Some(rest) = name.strip_prefix("SHS") {
        let n = numbers(rest)?;
        let [d, t] = n.as_slice() else { return None };
        steel(Shape::Rhs, *d, *d, *t, *t, 0.0)
    } else if let Some(rest) = name.strip_prefix("CHS") {
        let n = numbers(rest)?;
        let [d, t] = n.as_slice() else { return None };
        steel(Shape::Chs, *d, *d, *t, *t, 0.0)
    } else if let Some(rest) = name.strip_prefix('L') {
        let n = numbers(rest)?;
        let [d, t] = n.as_slice() else { return None };
        steel(Shape::Angle, *d, *d, *t, *t, 0.0)
    } else if let Some(rest) = name.strip_prefix('C') {
        let n = numbers(rest)?;
        let [d, b, t] = n.as_slice() else {
            return None;
        };
        steel(Shape::Channel, *d, *b, *t, *t, 0.0)
    } else if let Some(rest) = name.strip_prefix("TR") {
        let n = numbers(rest)?;
        let [d, b, t, pitch] = n.as_slice() else {
            return None;
        };
        Section {
            material: "S320GD".to_owned(),
            ..steel(Shape::Deck, *d, *b, *t, *pitch, 0.0)
        }
    } else if let Some(rest) = name.strip_prefix("HC") {
        let n = numbers(rest)?;
        let [d, b] = n.as_slice() else { return None };
        Section {
            shape: Shape::Cored,
            web: 0.04,
            flange: 0.03,
            material: "C40/50".to_owned(),
            ..Section::rectangle(&name.replace('X', "x"), b / 1000.0, d / 1000.0)
        }
    } else if let Some(rest) = name.strip_prefix('T') {
        let n = numbers(rest)?;
        let [b, d] = n.as_slice() else { return None };
        Section {
            material: "C24".to_owned(),
            class: Material::Timber,
            ..Section::rectangle(&name.replace('X', "x"), b / 1000.0, d / 1000.0)
        }
    } else if let Some(rest) = name.strip_prefix('D') {
        let n = numbers(rest)?;
        let [d] = n.as_slice() else { return None };
        let d = if *d < 100.0 { *d / 100.0 } else { *d / 1000.0 };
        Section {
            shape: Shape::Round,
            ..Section::rectangle(&name, d, d)
        }
    } else {
        let n = numbers(&name)?;
        let [b, d] = n.as_slice() else { return None };
        let unit = if b.max(*d) < 100.0 { 100.0 } else { 1000.0 };
        Section::rectangle(&name.replace('X', "x"), b / unit, d / unit)
    };
    found.sizes_ok().then_some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolled_sections_have_their_published_area_and_second_moment() {
        // HEB200: 78.1 cm2, Iy 5696 cm4, Iz 2003 cm4, 61.3 kg/m.
        let s = designation("HEB 200").unwrap_or_else(|| Section::rectangle("", 0.1, 0.1));
        let p = s.properties();
        assert!((p.area * 1e4 - 78.1).abs() < 0.2, "{}", p.area * 1e4);
        assert!((p.iy * 1e8 - 5696.0).abs() < 25.0, "{}", p.iy * 1e8);
        assert!((p.iz * 1e8 - 2003.0).abs() < 10.0, "{}", p.iz * 1e8);
        assert!((s.mass_per_meter() - 61.3).abs() < 0.2);
    }

    #[test]
    fn every_shape_sweeps_into_a_solid_of_area_times_length() {
        let base = |shape, web, flange| Section {
            shape,
            web,
            flange,
            radius: 0.0,
            ..Section::rectangle("s", 0.2, 0.3)
        };
        let round = |shape| Section {
            width: 0.3,
            ..base(shape, 0.01, 0.0)
        };
        for s in [
            base(Shape::Rect, 0.0, 0.0),
            base(Shape::I, 0.01, 0.015),
            base(Shape::Channel, 0.01, 0.015),
            base(Shape::Angle, 0.01, 0.0),
            base(Shape::Tee, 0.01, 0.015),
            base(Shape::Rhs, 0.01, 0.0),
            round(Shape::Round),
            round(Shape::Chs),
        ] {
            assert!(s.sizes_ok(), "{:?}", s.shape);
            let solid = sweep(
                &s.loops(),
                Point3::new(1.0, 2.0, 3.0),
                Point3::new(5.0, 2.0, 3.0),
                Vector3::y(),
                Vector3::z(),
            )
            .map(|p| p.volume());
            let area = s.properties().area;
            assert!(
                solid.is_ok_and(|v| (v - 4.0 * area).abs() < 1e-9),
                "{:?}",
                s.shape
            );
        }
    }

    #[test]
    fn designations_read_concrete_in_centimeters_and_millimeters() {
        let a = designation("30x50");
        assert!(a.is_some_and(|s| (s.width - 0.3).abs() < 1e-12 && (s.depth - 0.5).abs() < 1e-12));
        let b = designation("300x500");
        assert!(b.is_some_and(|s| (s.depth - 0.5).abs() < 1e-12));
        assert!(designation("HEB999").is_none());
        assert!(designation("x").is_none());
        assert!(designation("SHS100x5").is_some());
    }
}
