//! Service runs: ducts, pipes, cable trays and conduits are one element with a domain.
//!
//! A run record holds what was authored: the domain, the cross section and its size, the path as
//! points with a height above the storey's level, insulation and lining, the system and type it
//! belongs to and the spacing of its hangers. Everything else is derived each time: the swept
//! solids with mitered joints, the plan outline, the length and the surface area. Nothing of that
//! is stored.

use arc_base::math::Point3;
use arc_base::{Color, Limits, ObjectId, Result, Tolerance};
use arc_doc::{Object, Snapshot, Value};
use arc_geom::{PolyFace, Polyhedron};

use crate::spatial;
use crate::types::{self, run, run_type, system};

/// The most points of a path.
pub const MAX_POINTS: usize = 512;
/// The range of a width, height or diameter, in meters.
pub const SIZE_RANGE: (f64, f64) = (0.01, 5.0);
/// The range of insulation and lining thickness, in meters.
pub const COATING_RANGE: (f64, f64) = (0.0, 0.5);
/// The range of a height above the storey's level, in meters.
pub const Z_RANGE: (f64, f64) = (-100.0, 500.0);
/// The range of the hanger spacing, in meters; zero places none.
pub const HANGER_RANGE: (f64, f64) = (0.0, 20.0);
/// The range of a pipe or duct roughness, in meters.
pub const ROUGHNESS_RANGE: (f64, f64) = (0.000_000_1, 0.05);
/// The shortest segment of a path, in meters.
pub const MIN_SEGMENT: f64 = 0.01;
/// The sharpest turn between two segments, in radians (135 degrees).
pub const MAX_TURN: f64 = 2.356_194_490_192_345;
/// The wall of a cable tray as drawn, in meters.
const TRAY_WALL: f64 = 0.004;
/// The sides of a round section.
const SIDES: u32 = 16;

coded! {
    /// What a run carries.
    Domain {
        /// Air.
        #[default]
        Duct = 0, "duct";
        /// Water, drainage, gas.
        Pipe = 1, "pipe";
        /// An open tray for cables.
        Tray = 2, "tray";
        /// A closed tube for cables.
        Conduit = 3, "conduit";
    }
}

coded! {
    /// The cross section of a run.
    Shape {
        /// A rectangle.
        #[default]
        Rect = 0, "rect";
        /// A circle.
        Round = 1, "round";
        /// A rectangle with rounded sides.
        Oval = 2, "oval";
        /// Two side rails with rungs.
        Ladder = 3, "ladder";
    }
}

coded! {
    /// What a system is for.
    Class {
        /// Supply air.
        #[default]
        Supply = 0, "supply";
        /// Return air.
        Return = 1, "return";
        /// Exhaust air.
        Exhaust = 2, "exhaust";
        /// Outside air.
        Outside = 3, "outside";
        /// Domestic cold water.
        ColdWater = 4, "cold_water";
        /// Domestic hot water.
        HotWater = 5, "hot_water";
        /// Hot water circulation.
        Circulation = 6, "circulation";
        /// Heating flow.
        HeatingSupply = 7, "heating_supply";
        /// Heating return.
        HeatingReturn = 8, "heating_return";
        /// Chilled water flow.
        ChilledSupply = 9, "chilled_supply";
        /// Chilled water return.
        ChilledReturn = 10, "chilled_return";
        /// Soil and waste drainage.
        Soil = 11, "soil";
        /// Rainwater drainage.
        Rain = 12, "rain";
        /// Drainage vent.
        Vent = 13, "vent";
        /// Gas.
        Gas = 14, "gas";
        /// Fire protection.
        Fire = 15, "fire";
        /// Power.
        Power = 16, "power";
        /// Lighting circuits.
        Lighting = 17, "lighting";
        /// Data and communication.
        Data = 18, "data";
        /// Fire alarm.
        FireAlarm = 19, "fire_alarm";
    }
}

impl Domain {
    /// The variant named `name`.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.name() == name)
    }

    /// The cross sections a run of this domain may have; the first is the default.
    #[must_use]
    pub const fn shapes(self) -> &'static [Shape] {
        match self {
            Self::Duct => &[Shape::Rect, Shape::Round, Shape::Oval],
            Self::Pipe | Self::Conduit => &[Shape::Round],
            Self::Tray => &[Shape::Rect, Shape::Ladder],
        }
    }

    /// The height above the level a run is drawn at without one, in meters.
    #[must_use]
    pub const fn default_z(self) -> f64 {
        match self {
            Self::Duct => 2.8,
            Self::Pipe => 2.6,
            Self::Tray => 2.7,
            Self::Conduit => 2.5,
        }
    }

    /// The default width, height and diameter, in meters.
    #[must_use]
    pub const fn default_size(self) -> (f64, f64, f64) {
        match self {
            Self::Duct => (0.4, 0.25, 0.25),
            Self::Pipe => (0.05, 0.05, 0.028),
            Self::Tray => (0.3, 0.06, 0.1),
            Self::Conduit => (0.025, 0.025, 0.025),
        }
    }
}

impl Shape {
    /// The variant named `name`.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.name() == name)
    }
}

impl Class {
    /// The variant named `name`.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.name() == name)
    }

    /// Whether a run of `domain` may belong to a system of this class.
    #[must_use]
    pub const fn carries(self, domain: Domain) -> bool {
        match self {
            Self::Supply | Self::Return | Self::Exhaust | Self::Outside => {
                matches!(domain, Domain::Duct)
            }
            Self::Power | Self::Lighting | Self::Data | Self::FireAlarm => {
                matches!(domain, Domain::Tray | Domain::Conduit)
            }
            _ => matches!(domain, Domain::Pipe),
        }
    }

    /// The color the class is drawn in.
    #[must_use]
    pub const fn color(self) -> Color {
        let (r, g, b) = match self {
            Self::Supply => (0.10, 0.45, 0.85),
            Self::Return => (0.70, 0.20, 0.65),
            Self::Exhaust => (0.15, 0.60, 0.25),
            Self::Outside => (0.05, 0.65, 0.70),
            Self::ColdWater => (0.10, 0.30, 0.90),
            Self::HotWater => (0.85, 0.15, 0.10),
            Self::Circulation => (0.92, 0.50, 0.10),
            Self::HeatingSupply => (0.80, 0.25, 0.30),
            Self::HeatingReturn => (0.55, 0.25, 0.50),
            Self::ChilledSupply => (0.20, 0.65, 0.90),
            Self::ChilledReturn => (0.35, 0.45, 0.75),
            Self::Soil => (0.45, 0.28, 0.12),
            Self::Rain => (0.10, 0.45, 0.45),
            Self::Vent => (0.55, 0.60, 0.20),
            Self::Gas => (0.85, 0.70, 0.05),
            Self::Fire => (0.90, 0.05, 0.05),
            Self::Power => (0.50, 0.15, 0.80),
            Self::Lighting => (0.60, 0.55, 0.10),
            Self::Data => (0.35, 0.35, 0.40),
            Self::FireAlarm => (0.75, 0.10, 0.30),
        };
        Color { r, g, b, a: 1.0 }
    }
}

/// The color of a run without a system.
#[must_use]
pub const fn domain_color(domain: Domain) -> Color {
    let (r, g, b) = match domain {
        Domain::Duct => (0.45, 0.55, 0.65),
        Domain::Pipe => (0.40, 0.45, 0.50),
        Domain::Tray => (0.55, 0.50, 0.40),
        Domain::Conduit => (0.50, 0.50, 0.55),
    };
    Color { r, g, b, a: 1.0 }
}

/// The authored data of a run, lengths in meters.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// What it carries.
    pub domain: Domain,
    /// The cross section.
    pub shape: Shape,
    /// The path: plan position and height above the storey's level of the centerline.
    pub path: Vec<[f64; 3]>,
    /// The width of a rectangular, oval, tray or ladder section.
    pub width: f64,
    /// The height of such a section.
    pub height: f64,
    /// The outer diameter of a round section.
    pub diameter: f64,
    /// The insulation thickness outside.
    pub insulation: f64,
    /// The lining thickness inside.
    pub lining: f64,
    /// The system it belongs to.
    pub system: Option<ObjectId>,
    /// Its type.
    pub run_type: Option<ObjectId>,
    /// The spacing of hangers along it; zero places none.
    pub hanger_spacing: f64,
    /// The name its hangers share with other runs beside it.
    pub hanger_group: Option<String>,
}

/// An end of a run: where it is, which way the body lies and how its section stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EndFrame {
    /// The end of the centerline.
    pub point: [f64; 3],
    /// The direction from the end into the body.
    pub inward: [f64; 3],
    /// The direction of the width of the section.
    pub across: [f64; 3],
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn mul(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(crate) fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: [f64; 3]) -> [f64; 3] {
    let n = norm(a);
    if n < 1.0e-12 { a } else { mul(a, 1.0 / n) }
}

/// The distance between two points of a path.
#[must_use]
pub fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    norm(sub(a, b))
}

/// The point of the segment `a`-`b` nearest to `p`, with its distance.
#[must_use]
pub fn nearest_on_segment(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> ([f64; 3], f64) {
    let d = sub(b, a);
    let l2 = dot(d, d);
    let t = if l2 < 1.0e-18 {
        0.0
    } else {
        (dot(sub(p, a), d) / l2).clamp(0.0, 1.0)
    };
    let q = add(a, mul(d, t));
    (q, distance(p, q))
}

/// The turn between the segments meeting at `b`, in radians (zero is straight on).
#[must_use]
pub fn turn(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    dot(unit(sub(b, a)), unit(sub(c, b)))
        .clamp(-1.0, 1.0)
        .acos()
}

/// `path` without points that repeat or lie straight between their neighbours.
#[must_use]
pub fn simplified(path: &[[f64; 3]]) -> Vec<[f64; 3]> {
    let mut out: Vec<[f64; 3]> = Vec::with_capacity(path.len());
    for p in path {
        if out.last().is_some_and(|q| distance(*p, *q) < 1.0e-6) {
            continue;
        }
        if let [.., a, b] = out[..]
            && turn(a, b, *p) < 1.0e-6
        {
            out.pop();
        }
        out.push(*p);
    }
    out
}

impl Run {
    /// The run of a record's field values; `None` when a field is missing or malformed.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        let m = |at| types::meters(values, at);
        let code = |at| match values.get(at) {
            Some(Some(Value::Enum(c))) => Some(*c),
            _ => None,
        };
        let reference = |at| match values.get(at) {
            Some(Some(Value::Reference(id))) => Some(*id),
            _ => None,
        };
        let path = match values.get(run::PATH) {
            Some(Some(Value::List(items))) => items
                .iter()
                .take(MAX_POINTS)
                .map(|item| match item {
                    Value::Record(f) => Some([
                        types::meters(f, 0)?,
                        types::meters(f, 1)?,
                        types::meters(f, 2)?,
                    ]),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()?,
            _ => return None,
        };
        Some(Self {
            domain: Domain::from_code(code(run::DOMAIN)?),
            shape: Shape::from_code(code(run::SHAPE)?),
            path,
            width: m(run::WIDTH)?,
            height: m(run::HEIGHT)?,
            diameter: m(run::DIAMETER)?,
            insulation: m(run::INSULATION).unwrap_or(0.0),
            lining: m(run::LINING).unwrap_or(0.0),
            system: reference(run::SYSTEM),
            run_type: reference(run::RUN_TYPE),
            hanger_spacing: m(run::HANGER_SPACING).unwrap_or(0.0),
            hanger_group: types::text(values, run::HANGER_GROUP)
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_owned),
        })
    }

    /// The record's value of a path.
    #[must_use]
    pub fn path_value(path: &[[f64; 3]]) -> Value {
        Value::List(
            path.iter()
                .map(|p| {
                    Value::Record(vec![
                        Some(types::length(p[0])),
                        Some(types::length(p[1])),
                        Some(types::length(p[2])),
                    ])
                })
                .collect(),
        )
    }

    /// The field values of a record of this run named `name`.
    #[must_use]
    pub fn values(&self, name: &str) -> Vec<Option<Value>> {
        let mut values: Vec<Option<Value>> = vec![None; run::HANGER_GROUP + 1];
        values[run::NAME] = Some(Value::String(name.to_owned()));
        values[run::DOMAIN] = Some(Value::Enum(self.domain.code()));
        values[run::SHAPE] = Some(Value::Enum(self.shape.code()));
        values[run::PATH] = Some(Self::path_value(&self.path));
        values[run::WIDTH] = Some(types::length(self.width));
        values[run::HEIGHT] = Some(types::length(self.height));
        values[run::DIAMETER] = Some(types::length(self.diameter));
        values[run::INSULATION] = Some(types::length(self.insulation));
        values[run::LINING] = Some(types::length(self.lining));
        values[run::SYSTEM] = self.system.map(Value::Reference);
        values[run::RUN_TYPE] = self.run_type.map(Value::Reference);
        values[run::HANGER_SPACING] = Some(types::length(self.hanger_spacing));
        values[run::HANGER_GROUP] = self.hanger_group.clone().map(Value::String);
        values
    }

    /// Whether every size is in range, the section suits the domain and the path can be swept.
    #[must_use]
    pub fn sizes_ok(&self) -> bool {
        let within = |v: f64, (lo, hi): (f64, f64)| v.is_finite() && v >= lo && v <= hi;
        self.domain.shapes().contains(&self.shape)
            && within(self.width, SIZE_RANGE)
            && within(self.height, SIZE_RANGE)
            && within(self.diameter, SIZE_RANGE)
            && within(self.insulation, COATING_RANGE)
            && within(self.lining, COATING_RANGE)
            && within(self.hanger_spacing, HANGER_RANGE)
            && self.lining * 2.0 < self.inner_least()
            && self.path_ok()
    }

    fn inner_least(&self) -> f64 {
        if self.shape == Shape::Round {
            self.diameter
        } else {
            self.width.min(self.height)
        }
    }

    fn path_ok(&self) -> bool {
        (2..=MAX_POINTS).contains(&self.path.len())
            && self.path.iter().all(|p| {
                p[0].is_finite()
                    && p[1].is_finite()
                    && p[0].abs() <= types::COORDINATE_RANGE.1
                    && p[1].abs() <= types::COORDINATE_RANGE.1
                    && p[2] >= Z_RANGE.0
                    && p[2] <= Z_RANGE.1
            })
            && self
                .path
                .windows(2)
                .all(|w| distance(w[0], w[1]) >= MIN_SEGMENT - 1.0e-9)
            && self
                .path
                .windows(3)
                .all(|w| turn(w[0], w[1], w[2]) <= MAX_TURN)
    }

    /// The run under the plane motion `xf`: the plan positions moved, the heights kept.
    #[must_use]
    pub fn moved(&self, xf: &crate::transform::Xform) -> Self {
        Self {
            path: self
                .path
                .iter()
                .map(|p| {
                    let q = xf.point([p[0], p[1]]);
                    [q[0], q[1], p[2]]
                })
                .collect(),
            ..self.clone()
        }
    }

    /// The length along the centerline.
    #[must_use]
    pub fn length(&self) -> f64 {
        self.path.windows(2).map(|w| distance(w[0], w[1])).sum()
    }

    /// The width and height the run occupies, insulation included.
    #[must_use]
    pub fn outer(&self) -> (f64, f64) {
        let t = 2.0 * self.insulation;
        if self.shape == Shape::Round {
            (self.diameter + t, self.diameter + t)
        } else {
            (self.width + t, self.height + t)
        }
    }

    /// The inside width and height, lining excluded from the clear section.
    #[must_use]
    pub fn clear(&self) -> (f64, f64) {
        let t = 2.0 * self.lining;
        if self.shape == Shape::Round {
            (self.diameter - t, self.diameter - t)
        } else {
            (self.width - t, self.height - t)
        }
    }

    /// The clear cross section area, in square meters.
    #[must_use]
    pub fn section_area(&self) -> f64 {
        let (w, h) = self.clear();
        match self.shape {
            Shape::Round => std::f64::consts::PI * w * w / 4.0,
            Shape::Oval => {
                let h = h.min(w);
                (w - h) * h + std::f64::consts::PI * h * h / 4.0
            }
            Shape::Rect | Shape::Ladder => w * h,
        }
    }

    /// The perimeter of the clear section, in meters.
    #[must_use]
    pub fn section_perimeter(&self) -> f64 {
        let (w, h) = self.clear();
        match self.shape {
            Shape::Round => std::f64::consts::PI * w,
            Shape::Oval => {
                let h = h.min(w);
                2.0 * (w - h) + std::f64::consts::PI * h
            }
            Shape::Rect | Shape::Ladder => 2.0 * (w + h),
        }
    }

    /// The outside surface of the straight run (sheet metal or insulation), in square meters.
    #[must_use]
    pub fn surface_area(&self) -> f64 {
        let (w, h) = self.outer();
        let around = match self.shape {
            Shape::Round => std::f64::consts::PI * w,
            Shape::Oval => 2.0 * (w - h.min(w)) + std::f64::consts::PI * h.min(w),
            Shape::Rect => 2.0 * (w + h),
            // An open tray: bottom and two sides.
            Shape::Ladder => 2.0 * h,
        };
        let around = if self.domain == Domain::Tray && self.shape == Shape::Rect {
            w + 2.0 * h
        } else {
            around
        };
        around * self.length()
    }

    /// The size as written in schedules and tags: `400x250`, `Ø28` (millimeters).
    #[must_use]
    pub fn size_text(&self) -> String {
        let mm = |v: f64| (v * 1000.0).round();
        if self.shape == Shape::Round {
            format!("Ø{}", mm(self.diameter))
        } else {
            format!("{}x{}", mm(self.width), mm(self.height))
        }
    }

    /// The cross sections swept along the path, each a loop of `[across, up]` points.
    fn profiles(&self) -> Vec<Vec<[f64; 2]>> {
        let (w, h) = self.outer();
        let rect =
            |x0: f64, x1: f64, y0: f64, y1: f64| vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        let circle = |r: f64, cx: f64, from: u32, to: u32| {
            (from..to).map(move |k| {
                let a = f64::from(k) * std::f64::consts::TAU / f64::from(SIDES);
                [cx + r * a.cos(), r * a.sin()]
            })
        };
        let (hw, hh) = (w / 2.0, h / 2.0);
        match self.shape {
            Shape::Round => vec![circle(hw, 0.0, 0, SIDES).collect()],
            Shape::Oval => {
                let r = hh.min(hw);
                let c = hw - r;
                let quarter = SIDES / 4;
                let mut points: Vec<[f64; 2]> = (0..=2 * quarter)
                    .map(|k| {
                        let a =
                            (f64::from(k) / f64::from(2 * quarter) - 0.5) * std::f64::consts::PI;
                        [c + r * a.cos(), r * a.sin()]
                    })
                    .collect();
                points.extend(points.clone().iter().map(|p| [-p[0], -p[1]]));
                vec![points]
            }
            Shape::Ladder => vec![
                rect(-hw, -hw + 2.0 * TRAY_WALL, -hh, hh),
                rect(hw - 2.0 * TRAY_WALL, hw, -hh, hh),
            ],
            Shape::Rect if self.domain == Domain::Tray => {
                let t = TRAY_WALL.min(hw / 2.0).min(hh / 2.0);
                vec![vec![
                    [-hw, -hh],
                    [hw, -hh],
                    [hw, hh],
                    [hw - t, hh],
                    [hw - t, -hh + t],
                    [-hw + t, -hh + t],
                    [-hw + t, hh],
                    [-hw, hh],
                ]]
            }
            Shape::Rect => vec![rect(-hw, hw, -hh, hh)],
        }
    }

    /// The outline of the section `grow` meters outside its outer surface; a tray's is its box.
    #[must_use]
    pub fn outline(&self, grow: f64) -> Vec<[f64; 2]> {
        let mut around = self.clone();
        around.insulation += grow;
        if self.domain == Domain::Tray || self.shape == Shape::Ladder {
            (around.domain, around.shape) = (Domain::Duct, Shape::Rect);
        }
        around.profiles().into_iter().next().unwrap_or_default()
    }

    /// The start (0) or the end (1) of the run, its path lifted by `base`.
    #[must_use]
    pub fn end_frame(&self, base: f64, end: usize) -> Option<EndFrame> {
        let dirs: Vec<[f64; 3]> = self
            .path
            .windows(2)
            .map(|w| unit(sub(w[1], w[0])))
            .collect();
        let (first, last) = (*dirs.first()?, *dirs.last()?);
        let (mut across, mut up) = frame(first);
        let (point, inward) = if end == 0 {
            (*self.path.first()?, first)
        } else {
            for w in dirs.windows(2) {
                (across, up) = carried(across, up, w[0], w[1]);
            }
            (*self.path.last()?, mul(last, -1.0))
        };
        Some(EndFrame {
            point: add(point, [0.0, 0.0, base]),
            inward,
            across,
        })
    }

    /// The solids of the run with its path lifted by `base`: each profile swept along the path,
    /// mitered at the bends; the rungs of a ladder.
    ///
    /// # Errors
    /// The solid kernel's errors.
    pub fn solids(&self, base: f64) -> Result<Vec<Polyhedron>> {
        let path: Vec<[f64; 3]> = self
            .path
            .iter()
            .map(|p| [p[0], p[1], p[2] + base])
            .collect();
        let mut out = Vec::new();
        for profile in self.profiles() {
            match sweep(&path, &profile) {
                Some(solid) => out.push(solid?),
                // The miters of a short segment would cross: sweep each segment by itself.
                None => {
                    for pair in path.windows(2) {
                        if let Some(solid) = sweep(pair, &profile) {
                            out.push(solid?);
                        }
                    }
                }
            }
        }
        if self.shape == Shape::Ladder {
            self.rungs(&path, &mut out)?;
        }
        Ok(out)
    }

    fn rungs(&self, path: &[[f64; 3]], out: &mut Vec<Polyhedron>) -> Result<()> {
        let (w, h) = self.outer();
        for pair in path.windows(2) {
            let length = distance(pair[0], pair[1]);
            let d = unit(sub(pair[1], pair[0]));
            let side = unit(cross([0.0, 0.0, 1.0], d));
            if norm(side) < 0.5 {
                continue;
            }
            let mut at = 0.15;
            while at < length && out.len() < MAX_POINTS * 8 {
                let c = add(add(pair[0], mul(d, at)), [0.0, 0.0, -h / 2.0 + 0.01]);
                let ends = [
                    add(c, mul(side, -w / 2.0 + TRAY_WALL)),
                    add(c, mul(side, w / 2.0 - TRAY_WALL)),
                ];
                if let Some(solid) = sweep(
                    &ends,
                    &[[-0.01, -0.01], [0.01, -0.01], [0.01, 0.01], [-0.01, 0.01]],
                ) {
                    out.push(solid?);
                }
                at += 0.3;
            }
        }
        Ok(())
    }

    /// The plan positions of the path with consecutive repeats (risers) removed.
    #[must_use]
    pub fn plan_path(&self) -> Vec<[f64; 2]> {
        let mut out: Vec<[f64; 2]> = Vec::new();
        for p in &self.path {
            if out
                .last()
                .is_none_or(|q| (q[0] - p[0]).hypot(q[1] - p[1]) > 1.0e-4)
            {
                out.push([p[0], p[1]]);
            }
        }
        out
    }

    /// The outline of the run in plan: both edges at half the outer width, closed at the ends. A
    /// run that only rises gives its section.
    #[must_use]
    pub fn plan_outline(&self) -> Vec<[f64; 2]> {
        let half = self.outer().0 / 2.0;
        let path = self.plan_path();
        match path[..] {
            [] => Vec::new(),
            [p] => riser_outline(p, half, self.shape == Shape::Round),
            _ => {
                let mut left = offset(&path, half);
                let right = offset(&path, -half);
                left.extend(right.into_iter().rev());
                left
            }
        }
    }

    /// The plan positions where the run rises or falls.
    #[must_use]
    pub fn risers(&self) -> Vec<[f64; 2]> {
        self.path
            .windows(2)
            .filter(|w| (w[0][0] - w[1][0]).hypot(w[0][1] - w[1][1]) <= 1.0e-4)
            .map(|w| [w[0][0], w[0][1]])
            .collect()
    }

    /// The places of the hangers on the centerline: a point every [`Run::hanger_spacing`] along
    /// each segment that is not steep, the first half a spacing in. Each with its distance along
    /// the path and the segment it is on.
    #[must_use]
    pub fn hangers(&self) -> Vec<([f64; 3], f64, usize)> {
        let mut out = Vec::new();
        let mut before = 0.0;
        if self.hanger_spacing < 0.1 {
            return out;
        }
        for (k, w) in self.path.windows(2).enumerate() {
            let length = distance(w[0], w[1]);
            let d = unit(sub(w[1], w[0]));
            let start = before;
            before += length;
            if d[2].abs() > STEEP {
                continue;
            }
            let mut at = (self.hanger_spacing / 2.0).min(length / 2.0);
            while at < length && out.len() < 10_000 {
                out.push((add(w[0], mul(d, at)), start + at, k));
                at += self.hanger_spacing;
            }
        }
        out
    }
}

/// A square or a circle around `p` of half size `half`.
#[must_use]
pub fn riser_outline(p: [f64; 2], half: f64, round: bool) -> Vec<[f64; 2]> {
    let n: u32 = if round { SIDES } else { 4 };
    let r = if round {
        half
    } else {
        half * std::f64::consts::SQRT_2
    };
    (0..n)
        .map(|k| {
            let a = (f64::from(k) + 0.5) * std::f64::consts::TAU / f64::from(n);
            [p[0] + r * a.cos(), p[1] + r * a.sin()]
        })
        .collect()
}

/// The polyline `path` moved `d` to its left, the corners mitered.
#[must_use]
pub fn offset(path: &[[f64; 2]], d: f64) -> Vec<[f64; 2]> {
    let normals: Vec<[f64; 2]> = path
        .windows(2)
        .map(|w| {
            let v = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
            let l = v[0].hypot(v[1]).max(1.0e-12);
            [-v[1] / l, v[0] / l]
        })
        .collect();
    path.iter()
        .enumerate()
        .map(|(i, p)| {
            let a = normals.get(i.wrapping_sub(1)).or(normals.first());
            let b = normals.get(i).or(normals.last());
            let (Some(a), Some(b)) = (a, b) else {
                return *p;
            };
            let k = 1.0 + a[0] * b[0] + a[1] * b[1];
            // A reversal has no miter; use the incoming normal.
            let m = if k < 0.2 {
                *a
            } else {
                [(a[0] + b[0]) / k, (a[1] + b[1]) / k]
            };
            [p[0] + m[0] * d, p[1] + m[1] * d]
        })
        .collect()
}

/// The rise per length from which a segment is a riser.
pub(crate) const STEEP: f64 = 0.7;

/// The directions across and up of a section that is swept along `dir`.
pub(crate) fn frame(dir: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let mut across = unit(cross([0.0, 0.0, 1.0], dir));
    if norm(across) < 0.5 {
        across = [1.0, 0.0, 0.0];
    }
    (across, unit(cross(dir, across)))
}

/// `v` turned as little as needed to stand square to `dir`.
pub(crate) fn square_to(v: [f64; 3], dir: [f64; 3]) -> [f64; 3] {
    let flat = sub(v, mul(dir, dot(v, dir)));
    if norm(flat) < 1.0e-6 {
        frame(dir).0
    } else {
        unit(flat)
    }
}

/// The frame of a section carried around the bend from `incoming` to `outgoing`.
fn carried(
    across: [f64; 3],
    up: [f64; 3],
    incoming: [f64; 3],
    outgoing: [f64; 3],
) -> ([f64; 3], [f64; 3]) {
    let axis = cross(incoming, outgoing);
    let s = norm(axis);
    if s <= 1.0e-9 {
        return (across, up);
    }
    let k = mul(axis, 1.0 / s);
    let c = dot(incoming, outgoing);
    let rotate = |v: [f64; 3]| {
        unit(add(
            add(mul(v, c), mul(cross(k, v), s)),
            mul(k, dot(k, v) * (1.0 - c)),
        ))
    };
    (rotate(across), rotate(up))
}

/// The solid of `profile` (`[across, up]` points) swept along `path`, mitered at its bends.
/// `None` when the path is too short for its miters or has fewer than two points.
#[must_use]
pub fn sweep(path: &[[f64; 3]], profile: &[[f64; 2]]) -> Option<Result<Polyhedron>> {
    sweep_from(path, profile, None)
}

/// [`sweep`] with the section standing with its width toward `across` at the start.
pub(crate) fn sweep_from(
    path: &[[f64; 3]],
    profile: &[[f64; 2]],
    across: Option<[f64; 3]>,
) -> Option<Result<Polyhedron>> {
    let n = path.len();
    let m = profile.len();
    if n < 2 || m < 3 {
        return None;
    }
    let dirs: Vec<[f64; 3]> = path.windows(2).map(|w| unit(sub(w[1], w[0]))).collect();
    let first = dirs[0];
    let (mut across, mut up) = match across {
        Some(v) => {
            let v = square_to(v, first);
            (v, unit(cross(first, v)))
        }
        None => frame(first),
    };
    let mut rings: Vec<Vec<[f64; 3]>> = Vec::with_capacity(n);
    for i in 0..n {
        let incoming = dirs[i.saturating_sub(1)];
        let outgoing = *dirs.get(i).unwrap_or(&incoming);
        let normal = unit(add(incoming, outgoing));
        let ring = profile
            .iter()
            .map(|p| {
                let q = add(mul(across, p[0]), mul(up, p[1]));
                let along = dot(incoming, normal);
                let t = if along.abs() < 1.0e-9 {
                    0.0
                } else {
                    -dot(q, normal) / along
                };
                add(add(path[i], q), mul(incoming, t))
            })
            .collect();
        rings.push(ring);
        (across, up) = carried(across, up, incoming, outgoing);
    }
    let crossed = (0..n - 1)
        .any(|k| (0..m).any(|j| dot(sub(rings[k + 1][j], rings[k][j]), dirs[k]) <= 1.0e-6));
    if crossed {
        return None;
    }
    let vertices: Vec<[f64; 3]> = rings.into_iter().flatten().collect();
    let at = |ring: usize, j: usize| ring * m + j % m;
    let mut loops: Vec<Vec<usize>> = Vec::with_capacity((n - 1) * m + 2);
    for k in 0..n - 1 {
        for j in 0..m {
            loops.push(vec![at(k, j), at(k, j + 1), at(k + 1, j + 1), at(k + 1, j)]);
        }
    }
    loops.push((0..m).rev().map(|j| at(0, j)).collect());
    loops.push((0..m).map(|j| at(n - 1, j)).collect());
    Some(solid(&vertices, &loops))
}

/// The solid with the faces `loops`, all of them turned when they look inward.
pub(crate) fn solid(vertices: &[[f64; 3]], loops: &[Vec<usize>]) -> Result<Polyhedron> {
    let points: Vec<Point3> = vertices
        .iter()
        .map(|p| Point3::new(p[0], p[1], p[2]))
        .collect();
    let build = |flip: bool| {
        let faces = loops
            .iter()
            .map(|l| {
                let mut l: Vec<u32> = l
                    .iter()
                    .map(|i| u32::try_from(*i).unwrap_or(u32::MAX))
                    .collect();
                if flip {
                    l.reverse();
                }
                PolyFace::new(l)
            })
            .collect();
        Polyhedron::new(points.clone(), faces, &Tolerance::DEFAULT, &Limits::DEFAULT)
    };
    build(false).or_else(|_| build(true))
}

/// A system: a named group of runs and equipment of one class.
#[derive(Debug, Clone, PartialEq)]
pub struct System {
    /// The record.
    pub id: ObjectId,
    /// Its name.
    pub name: String,
    /// Its class.
    pub class: Class,
}

impl System {
    /// The system stored in `object`.
    #[must_use]
    pub fn of(object: &Object) -> Option<Self> {
        let Some(Some(Value::Enum(code))) = object.values.get(system::CLASS) else {
            return None;
        };
        Some(Self {
            id: object.id,
            name: types::text(&object.values, system::NAME)?.to_owned(),
            class: Class::from_code(*code),
        })
    }
}

/// A run type: what runs of one kind are made of.
#[derive(Debug, Clone, PartialEq)]
pub struct RunType {
    /// What it is for.
    pub domain: Domain,
    /// The material.
    pub material: String,
    /// The absolute roughness of the inside, in meters.
    pub roughness: f64,
    /// The bend radius of elbows as a multiple of the width or diameter.
    pub elbow_factor: f64,
}

impl RunType {
    /// The type stored in `object`.
    #[must_use]
    pub fn of(object: &Object) -> Option<Self> {
        let v = &object.values;
        let Some(Some(Value::Enum(code))) = v.get(run_type::DOMAIN) else {
            return None;
        };
        Some(Self {
            domain: Domain::from_code(*code),
            material: types::text(v, run_type::MATERIAL)
                .unwrap_or_default()
                .to_owned(),
            roughness: types::meters(v, run_type::ROUGHNESS)?,
            elbow_factor: match v.get(run_type::ELBOW_FACTOR) {
                Some(Some(Value::F64(f))) => *f,
                _ => 1.0,
            },
        })
    }
}

/// The runs that changed (all of them when a system changed) need sizes in their ranges, a path
/// that can be swept and a system that carries their domain.
pub(crate) fn check(
    candidate: &Snapshot,
    touched: &std::collections::BTreeMap<ObjectId, arc_doc::Change>,
    out: &mut Vec<arc_base::Error>,
) {
    let systems = touched.iter().any(|(id, change)| {
        *change != arc_doc::Change::Deleted
            && spatial::type_of(candidate, *id).as_deref() == Some(types::SYSTEM)
    });
    let ids: Vec<ObjectId> = if systems {
        spatial::objects(candidate, types::RUN)
            .iter()
            .map(|o| o.id)
            .collect()
    } else {
        touched
            .iter()
            .filter(|(_, change)| **change != arc_doc::Change::Deleted)
            .map(|(id, _)| *id)
            .filter(|id| spatial::type_of(candidate, *id).as_deref() == Some(types::RUN))
            .collect()
    };
    for id in ids {
        let Some(object) = spatial::get(candidate, id) else {
            continue;
        };
        let ok = Run::from_values(&object.values).is_some_and(|r| {
            r.sizes_ok()
                && r.system
                    .and_then(|s| spatial::get(candidate, s))
                    .and_then(|o| System::of(&o))
                    .is_none_or(|s| s.class.carries(r.domain))
        });
        if !ok {
            let name = types::text(&object.values, run::NAME).unwrap_or_default();
            out.push(arc_base::Error::new(crate::error::codes::RUN_INVALID).with_arg("name", name));
        }
    }
}

/// What a run reads from a snapshot.
#[derive(Debug, Clone)]
pub struct Derived {
    /// The run.
    pub id: ObjectId,
    /// Its name.
    pub name: String,
    /// The authored data.
    pub run: Run,
    /// The storey that owns it.
    pub storey: Option<ObjectId>,
    /// The elevation of the storey's level.
    pub base: f64,
    /// Its system.
    pub system: Option<System>,
}

impl Derived {
    /// The path at its elevations.
    #[must_use]
    pub fn world_path(&self) -> Vec<[f64; 3]> {
        self.run
            .path
            .iter()
            .map(|p| [p[0], p[1], p[2] + self.base])
            .collect()
    }

    /// The lowest and highest elevation the run reaches.
    #[must_use]
    pub fn z(&self) -> (f64, f64) {
        let half = self.run.outer().1 / 2.0;
        let (lo, hi) = self
            .run
            .path
            .iter()
            .fold((f64::MAX, f64::MIN), |(lo, hi), p| {
                (lo.min(p[2]), hi.max(p[2]))
            });
        (lo + self.base - half, hi + self.base + half)
    }

    /// The color it is drawn in: its system's, else its domain's.
    #[must_use]
    pub fn color(&self) -> Color {
        self.system
            .as_ref()
            .map_or_else(|| domain_color(self.run.domain), |s| s.class.color())
    }
}

/// Reads the run `object` of `snapshot`; `None` when its record or sizes cannot be read.
#[must_use]
pub fn derived(snapshot: &Snapshot, object: &Object) -> Option<Derived> {
    let run = Run::from_values(&object.values)?;
    if !run.sizes_ok() {
        return None;
    }
    let storey = object
        .header
        .owner
        .and_then(|s| spatial::get(snapshot, s))?;
    Some(Derived {
        id: object.id,
        name: types::text(&object.values, run::NAME)
            .unwrap_or_default()
            .to_owned(),
        base: spatial::storey_elevation(snapshot, &storey),
        storey: Some(storey.id),
        system: run
            .system
            .and_then(|s| spatial::get(snapshot, s))
            .and_then(|o| System::of(&o)),
        run,
    })
}

/// Every readable run of the document.
#[must_use]
pub fn all(snapshot: &Snapshot) -> Vec<Derived> {
    spatial::objects(snapshot, types::RUN)
        .iter()
        .filter_map(|o| derived(snapshot, o))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn duct(path: &[[f64; 3]]) -> Run {
        Run {
            domain: Domain::Duct,
            shape: Shape::Rect,
            path: path.to_vec(),
            width: 0.4,
            height: 0.25,
            diameter: 0.25,
            insulation: 0.0,
            lining: 0.0,
            system: None,
            run_type: None,
            hanger_spacing: 0.0,
            hanger_group: None,
        }
    }

    #[test]
    fn an_l_run_with_a_riser_is_one_solid_of_area_times_length() {
        let run = duct(&[
            [0.0, 0.0, 2.8],
            [4.0, 0.0, 2.8],
            [4.0, 3.0, 2.8],
            [4.0, 3.0, 5.8],
        ]);
        assert!(run.sizes_ok());
        assert!((run.length() - 10.0).abs() < 1.0e-9);
        let solids = run.solids(0.0).unwrap();
        assert_eq!(solids.len(), 1);
        // A mitered sweep keeps the volume of section times centerline length.
        assert!((solids[0].volume() - 0.4 * 0.25 * 10.0).abs() < 1.0e-6);
    }

    #[test]
    fn every_section_sweeps_and_a_reversal_is_refused() {
        for domain in Domain::ALL {
            for &shape in domain.shapes() {
                let mut run = duct(&[[0.0, 0.0, 2.0], [3.0, 0.0, 2.0], [3.0, 2.0, 2.5]]);
                run.domain = domain;
                run.shape = shape;
                run.insulation = 0.02;
                assert!(run.sizes_ok());
                assert!(!run.solids(3.0).unwrap().is_empty(), "{domain:?} {shape:?}");
                assert_eq!(Run::from_values(&run.values("R")), Some(run.clone()));
            }
        }
        let back = duct(&[[0.0, 0.0, 2.0], [3.0, 0.0, 2.0], [1.0, 0.0, 2.0]]);
        assert!(!back.sizes_ok());
    }

    #[test]
    fn the_plan_outline_is_the_width_around_the_path_and_hangers_follow_the_spacing() {
        let mut run = duct(&[[0.0, 0.0, 2.8], [4.0, 0.0, 2.8]]);
        let outline = run.plan_outline();
        assert!((crate::floor::signed_area(&outline).abs() - 1.6).abs() < 1.0e-9);
        run.hanger_spacing = 1.5;
        assert_eq!(run.hangers().len(), 3);
        assert_eq!(
            simplified(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]]).len(),
            2
        );
    }
}
