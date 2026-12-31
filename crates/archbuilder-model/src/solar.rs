//! Solar panels: where they fit on the slopes of a roof or in rows on a flat one, and the
//! electricity they make in a year against what the building uses.
//!
//! A panel is a component of the library family `solar_panel`, so nothing but components is
//! stored: the layout is made once by a command and the figures are read from the model. The
//! figures know the sun and the shade of the model, not the wiring: panels in one string that
//! drag each other down are not taken into account.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::coordinates::Coordinates;
use crate::family::library;
use crate::family::library::solar::{KEY, PARAMETERS};
use crate::family::loaded::{self, Component};
use crate::framing::scan;
use crate::performance::{Hidden, Settings, Sunlight, azimuth};
use crate::terrain::Plane;
use crate::types::{FLOOR, ROOF};
use crate::weather::{HOURS, Weather, month_of};
use crate::{drainage, floor, roof, spatial};

/// The most panels one layout makes.
pub const MAX_PANELS: usize = 2000;
/// The range of the lean of panels on a flat roof, in radians.
pub const TILT_RANGE: (f64, f64) = (0.0, FRAC_PI_2);
/// The range of the clear edge around panels and of the gaps between them, in meters.
pub const GAP_RANGE: (f64, f64) = (0.0, 20.0);
/// How far a panel lies over the roof, in meters: the rails under it.
const LIFT: f64 = 0.08;
/// The slope below which a roof counts as flat, as rise over run.
const FLAT: f64 = 0.08;
/// The chord of curved edges, in meters.
const CHORD: f64 = 0.02;
/// The steps of the directions the shade is worked out for, around and up.
const DIRECTIONS: (usize, usize) = (72, 18);
/// The light the ground gives back.
const GROUND: f64 = 0.2;

type P = [f64; 2];

/// How panels are laid out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    /// The width and the length of a panel.
    pub size: P,
    /// The clear edge around the panels.
    pub margin: f64,
    /// The gap between panels.
    pub gap: f64,
    /// A flat roof: how the panels lean, in radians from level.
    pub tilt: f64,
    /// A flat roof: where they face, clockwise from true north; toward the equator along the
    /// building without it.
    pub azimuth: Option<f64>,
    /// A flat roof: the clear way between rows; as wide as the shade of a row at noon on the
    /// shortest day without it.
    pub rows: Option<f64>,
    /// The least a slope must get from the sun, as a share of the best lean.
    pub least: f64,
}

impl Layout {
    /// Whether every value is in its range.
    #[must_use]
    pub fn valid(&self) -> bool {
        let within = |v: f64, (lo, hi): (f64, f64)| (lo..=hi).contains(&v);
        self.size.iter().all(|v| within(*v, (0.1, 10.0)))
            && within(self.margin, GAP_RANGE)
            && within(self.gap, GAP_RANGE)
            && within(self.tilt, TILT_RANGE)
            && self.azimuth.is_none_or(f64::is_finite)
            && self.rows.is_none_or(|v| within(v, GAP_RANGE))
            && within(self.least, (0.0, 1.0))
    }
}

/// A place for a panel: its lower front corner, the rotation of the component and its lean.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seat {
    /// The corner in project coordinates.
    pub at: [f64; 3],
    /// The rotation about the vertical axis.
    pub rotation: f64,
    /// The lean from level.
    pub tilt: f64,
}

/// A plane face panels can lie on.
pub(crate) struct Face {
    pub(crate) loops: Vec<Vec<P>>,
    /// Openings in it.
    cuts: Vec<Vec<P>>,
    pub(crate) plane: Plane,
}

/// The faces of the roof or slab `host` that are open to the sky.
pub(crate) fn faces(snapshot: &Snapshot, host: ObjectId) -> Vec<Face> {
    let Some(object) = spatial::get(snapshot, host) else {
        return Vec::new();
    };
    match spatial::type_of(snapshot, host).as_deref() {
        Some(ROOF) => {
            let Ok(roof) = roof::Derived::of(snapshot, &object) else {
                return Vec::new();
            };
            let mut cuts = roof.cuts.clone();
            cuts.extend(
                spatial::objects(snapshot, crate::types::DORMER)
                    .iter()
                    .filter(|d| d.header.owner == Some(host))
                    .filter_map(|d| crate::dormer::Dormer::from_values(&d.values))
                    .map(|d| d.opening()),
            );
            roof.surface
                .slopes()
                .into_iter()
                .filter_map(|(points, plane)| {
                    let middle = middle(&points)?;
                    let z = roof.surface.top_at(middle)?;
                    Some(Face {
                        loops: vec![points],
                        cuts: cuts.clone(),
                        plane: Plane {
                            at: middle,
                            z,
                            grad: plane.grad,
                        },
                    })
                })
                .collect()
        }
        Some(FLOOR) => {
            let Some(slab) = floor::Derived::of(snapshot, &object) else {
                return Vec::new();
            };
            drainage::open_slabs(snapshot)
                .into_iter()
                .filter(|(id, ..)| *id == host)
                .filter_map(|(.., region)| floor::Boundary::of_region(&region))
                .map(|b| Face {
                    loops: b.flattened(CHORD),
                    cuts: Vec::new(),
                    plane: slab.plane,
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

/// The middle of the box around the convex-ish loop, when it lies in it; else a corner drawn in.
fn middle(points: &[P]) -> Option<P> {
    let n = points.len();
    #[expect(clippy::cast_precision_loss, reason = "a small count")]
    let sum = points.iter().fold([0.0, 0.0], |s, p| {
        [s[0] + p[0] / n as f64, s[1] + p[1] / n as f64]
    });
    (n > 2).then_some(sum)
}

/// The roofs of the project, or its open slabs when there is none.
#[must_use]
pub fn hosts(snapshot: &Snapshot) -> Vec<ObjectId> {
    let roofs: Vec<ObjectId> = spatial::objects(snapshot, ROOF)
        .iter()
        .map(|o| o.id)
        .collect();
    if roofs.is_empty() {
        return drainage::open_slabs(snapshot)
            .into_iter()
            .map(|s| s.0)
            .collect();
    }
    roofs
}

/// The plan direction of the azimuth `a` in a project whose north stands at `north`.
fn toward(north: f64, a: f64) -> P {
    let angle = FRAC_PI_2 + north - a;
    [angle.cos(), angle.sin()]
}

/// Where panels on the flat `face` face: toward the equator, square to the longest edge that lets
/// them.
fn along_building(face: &Face, north: f64, latitude: f64) -> f64 {
    let equator = if latitude < 0.0 { 0.0 } else { PI };
    let turned = |a: f64| (a - equator + PI).rem_euclid(TAU) - PI;
    face.loops
        .iter()
        .flat_map(|l| l.iter().zip(l.iter().cycle().skip(1)))
        .map(|(a, b)| [b[0] - a[0], b[1] - a[1]])
        .max_by(|a, b| a[0].hypot(a[1]).total_cmp(&b[0].hypot(b[1])))
        .and_then(|d| {
            (0..4)
                .map(|k| azimuth(north, d) + f64::from(k) * FRAC_PI_2)
                .min_by(|a, b| turned(*a).abs().total_cmp(&turned(*b).abs()))
        })
        .unwrap_or(equator)
        .rem_euclid(TAU)
}

/// The places for panels on `host`, face by face.
#[must_use]
pub fn seats(
    snapshot: &Snapshot,
    host: ObjectId,
    layout: &Layout,
    year: &[Sunlight],
    latitude: f64,
) -> Vec<Seat> {
    let north = Coordinates::of(snapshot).true_north;
    let best = (0..=14)
        .map(|k| {
            yearly(
                year,
                if latitude < 0.0 { 0.0 } else { PI },
                5.0_f64.to_radians() * f64::from(k),
            )
        })
        .fold(0.0, f64::max);
    let mut out = Vec::new();
    for face in faces(snapshot, host) {
        let steep = face.plane.grad[0].hypot(face.plane.grad[1]);
        let flat = steep < FLAT;
        // Up the panel in plan, and the lean.
        let (up, tilt) = if flat {
            let a = layout
                .azimuth
                .unwrap_or_else(|| along_building(&face, north, latitude));
            (toward(north, a).map(|v| -v), layout.tilt)
        } else {
            (face.plane.grad.map(|g| g / steep), steep.atan())
        };
        let faces = azimuth(north, up.map(|v| -v)).rem_euclid(TAU);
        if yearly(year, faces, tilt) < layout.least * best {
            continue;
        }
        let depth = layout.size[1] * tilt.cos();
        let way = if flat {
            layout.rows.unwrap_or_else(|| {
                let noon = (90.0 - latitude.abs() - 23.45).max(10.0).to_radians();
                (layout.size[1] * tilt.sin() / noon.tan()).max(layout.gap)
            })
        } else {
            layout.gap * tilt.cos()
        };
        for [u, v] in grid(
            &face,
            up,
            [layout.size[0], depth],
            [layout.gap, way],
            [
                layout.margin,
                layout.margin * if flat { 1.0 } else { tilt.cos() },
            ],
        ) {
            let p = [up[1] * u + up[0] * v, -up[0] * u + up[1] * v];
            out.push(Seat {
                at: [p[0], p[1], face.plane.z(p) + LIFT],
                rotation: (-up[0]).atan2(up[1]),
                tilt,
            });
            if out.len() >= MAX_PANELS {
                return out;
            }
        }
    }
    out
}

/// The corners, along the face and up it in plan, of the cells `size` apart by `gap` that lie in
/// `face` with `margin` around them.
fn grid(face: &Face, up: P, size: P, gap: P, margin: P) -> Vec<P> {
    let turn = |l: &Vec<P>| -> Vec<P> {
        l.iter()
            .map(|p| [p[0] * up[1] - p[1] * up[0], p[0] * up[0] + p[1] * up[1]])
            .collect()
    };
    let loops: Vec<Vec<P>> = face.loops.iter().map(turn).collect();
    let boxes: Vec<[P; 2]> = face.cuts.iter().map(|c| bounds(&turn(c))).collect();
    let heights: Vec<f64> = loops.iter().flatten().map(|p| p[1]).collect();
    let low = heights.iter().copied().fold(f64::MAX, f64::min) + margin[1];
    let high = heights.iter().copied().fold(f64::MIN, f64::max) - margin[1];
    let (deep, pitch) = (size[1].max(1.0e-3), (size[1] + gap[1]).max(1.0e-3));
    let count = ((high - low + gap[1] + 1.0e-6) / pitch).floor();
    if count < 1.0 {
        return Vec::new();
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a small count"
    )]
    let count = (count as usize).min(MAX_PANELS);
    #[expect(clippy::cast_precision_loss, reason = "a small count")]
    let nth = |k: usize| k as f64;
    // Rows in the middle of what is left over.
    let first = low + (high - low - (nth(count) * pitch - gap[1])) / 2.0;
    let rows: Vec<(f64, Vec<P>)> = (0..count)
        .map(|k| {
            let v = first + nth(k) * pitch;
            (v, clear(&loops, &boxes, [v, v + deep], margin, &heights))
        })
        .collect();
    let step = size[0] + gap[0];
    // The columns run through all rows, in the middle of the widest stretch.
    let Some(widest) = rows
        .iter()
        .flat_map(|(_, spans)| spans)
        .copied()
        .max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])))
    else {
        return Vec::new();
    };
    let fits = ((widest[1] - widest[0] + gap[0] + 1.0e-6) / step).floor();
    let anchor = widest[0] + (widest[1] - widest[0] - (fits * step - gap[0])) / 2.0;
    let mut out = Vec::new();
    for (v, spans) in rows {
        for [a, z] in spans {
            let mut u = anchor + ((a - anchor - 1.0e-6) / step).ceil() * step;
            while u + size[0] <= z + 1.0e-6 && out.len() < MAX_PANELS {
                out.push([u, v]);
                u += step;
            }
        }
    }
    out
}

fn bounds(points: &[P]) -> [P; 2] {
    points
        .iter()
        .fold([[f64::MAX; 2], [f64::MIN; 2]], |[lo, hi], p| {
            [
                [lo[0].min(p[0]), lo[1].min(p[1])],
                [hi[0].max(p[0]), hi[1].max(p[1])],
            ]
        })
}

/// The stretches free over the whole band `rows` with `margin` around, clear of `boxes`.
fn clear(loops: &[Vec<P>], boxes: &[[P; 2]], rows: P, margin: P, heights: &[f64]) -> Vec<P> {
    const NEAR: f64 = 1.0e-6;
    let (low, high) = (rows[0] - margin[1] + NEAR, rows[1] + margin[1] - NEAR);
    let lines = heights
        .iter()
        .filter(|h| **h > low && **h < high)
        .flat_map(|h| [h - NEAR, h + NEAR])
        .chain([low, high]);
    let mut spans = vec![[f64::MIN, f64::MAX]];
    for v in lines {
        let here = scan(loops, v);
        spans = spans
            .iter()
            .flat_map(|a| {
                here.iter()
                    .map(|b| [a[0].max(b[0]), a[1].min(b[1])])
                    .filter(|s| s[1] > s[0])
            })
            .collect();
    }
    for [lo, hi] in boxes {
        if hi[1] < low || lo[1] > high {
            continue;
        }
        spans = spans
            .iter()
            .flat_map(|[a, z]| [[*a, z.min(lo[0])], [a.max(hi[0]), *z]])
            .filter(|s| s[1] > s[0])
            .collect();
    }
    spans
        .into_iter()
        .map(|[a, z]| [a + margin[0], z - margin[0]])
        .collect()
}

/// The sunlight of every month: of the weather file when the project has one, else of the figures
/// the energy of the building goes by.
#[must_use]
pub fn year(settings: &Settings, weather: Option<&Weather>) -> Vec<Sunlight> {
    let Some(weather) = weather else {
        return (0..12).map(|m| settings.sunlight(m)).collect();
    };
    let mut out = vec![Sunlight::default(); 12];
    for (k, hour) in weather.hours.iter().enumerate().take(HOURS) {
        let Some(month) = out.get_mut(month_of(k / 24)) else {
            continue;
        };
        let (height, azimuth) = weather.sun_at(k);
        month.sky += hour.sky / 1000.0;
        month.level += hour.sky / 1000.0;
        if height > 0.0 && hour.sun > 0.0 {
            month.level += hour.sun * height.sin() / 1000.0;
            month.beams.push(([height, azimuth], hour.sun / 1000.0));
        }
    }
    out
}

/// The cosine between the way to the sun and the way a plane faces; none from behind.
fn facing([height, around]: P, azimuth: f64, tilt: f64) -> f64 {
    (height.sin() * tilt.cos() + height.cos() * tilt.sin() * (around - azimuth).cos()).max(0.0)
}

/// The sun on a square meter of a plane in `month`, in kilowatt hours; `free` says how much of it
/// sees the sun in a direction.
fn on_plane(
    month: &Sunlight,
    azimuth: f64,
    tilt: f64,
    mut free: impl FnMut(P) -> f64,
    sky: f64,
) -> f64 {
    let straight: f64 = month
        .beams
        .iter()
        .map(|(way, energy)| {
            let on = energy * facing(*way, azimuth, tilt);
            if on > 0.0 { on * free(*way) } else { 0.0 }
        })
        .sum();
    straight
        + month.sky * (1.0 + tilt.cos()) / 2.0 * sky
        + month.level * GROUND * (1.0 - tilt.cos()) / 2.0
}

/// The sun of a year on a square meter of a plane with nothing around, in kilowatt hours.
#[must_use]
pub fn yearly(year: &[Sunlight], azimuth: f64, tilt: f64) -> f64 {
    year.iter()
        .map(|m| on_plane(m, azimuth, tilt, |_| 1.0, 1.0))
        .sum()
}

/// A panel of the model.
#[derive(Debug, Clone, PartialEq)]
pub struct Panel {
    /// The component.
    pub id: ObjectId,
    /// Its peak power in watts.
    pub power: f64,
    /// Its area in square meters.
    pub area: f64,
    /// Where it faces, clockwise from true north.
    pub azimuth: f64,
    /// Its lean from level.
    pub tilt: f64,
    /// Five points of its face: the middle and near the corners.
    pub points: [[f64; 3]; 5],
    /// The direction it faces, a unit vector.
    normal: [f64; 3],
}

/// The solar panels of the model.
#[must_use]
pub fn panels(snapshot: &Snapshot) -> Vec<Panel> {
    let north = Coordinates::of(snapshot).true_north;
    records(snapshot)
        .into_iter()
        .flat_map(|record| loaded::components_of(snapshot, record))
        .filter_map(|c| read(snapshot, &c, north))
        .collect()
}

/// The records of the panel family in the document.
fn records(snapshot: &Snapshot) -> Vec<ObjectId> {
    let family = library::family_id(KEY);
    loaded::families(snapshot)
        .iter()
        .filter(|f| f.family == family)
        .map(|f| f.record)
        .collect()
}

/// The sizes and the peak power in watts of the types of the panel family in the document.
#[must_use]
pub fn types(snapshot: &Snapshot) -> Vec<(ObjectId, P, f64)> {
    let records = records(snapshot);
    loaded::family_types(snapshot)
        .into_iter()
        .filter(|t| records.contains(&t.family))
        .filter_map(|t| {
            let c = Component {
                work_plane: None,
                id: t.id,
                storey: None,
                name: String::new(),
                family_type: t.id,
                offset: 0.0,
                origin: [0.0, 0.0],
                rotation: 0.0,
                mirror: false,
                values: std::collections::BTreeMap::new(),
            };
            let [width, length, _, power, _] = figures(snapshot, &c)?;
            Some((t.id, [width, length], power))
        })
        .collect()
}

/// The values of [`PARAMETERS`] of a panel.
fn figures(snapshot: &Snapshot, c: &Component) -> Option<[f64; 5]> {
    let resolved = loaded::resolve(snapshot, c).ok()?;
    let evaluation = loaded::evaluation(snapshot, &resolved, &c.values).ok()?;
    let mut out = [0.0; 5];
    for (slot, key) in out.iter_mut().zip(PARAMETERS) {
        *slot = match evaluation.values.get(key) {
            Some(crate::expr::Evaluated::Number(v)) if v.is_finite() => *v,
            _ => return None,
        };
    }
    Some(out)
}

fn read(snapshot: &Snapshot, c: &Component, north: f64) -> Option<Panel> {
    let [width, length, thickness, power, tilt] = figures(snapshot, c)?;
    let power = power.max(0.0);
    let level = c
        .storey
        .and_then(|s| spatial::get(snapshot, s))
        .map_or(0.0, |s| spatial::storey_elevation(snapshot, &s));
    let (sin, cos) = c.rotation.sin_cos();
    let side = if c.mirror { -1.0 } else { 1.0 };
    let (lean, flat) = tilt.sin_cos();
    let turned = |x: f64, y: f64| [side * cos * x - sin * y, side * sin * x + cos * y];
    let n = turned(0.0, -lean);
    let point = |[a, b]: P| {
        // Just over the face, so that the panel itself is never in the way.
        let up = thickness + 0.005;
        let q = turned(width * a, length * b * flat - up * lean);
        [
            c.origin[0] + q[0],
            c.origin[1] + q[1],
            level + c.offset + length * b * lean + up * flat,
        ]
    };
    Some(Panel {
        id: c.id,
        power,
        area: width * length,
        azimuth: azimuth(north, turned(0.0, -1.0)).rem_euclid(TAU),
        tilt,
        points: [
            [0.5, 0.5],
            [0.05, 0.05],
            [0.95, 0.05],
            [0.95, 0.95],
            [0.05, 0.95],
        ]
        .map(point),
        normal: [n[0], n[1], flat],
    })
}

/// What the panels that face one way make.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Field {
    /// The panels.
    pub panels: Vec<ObjectId>,
    /// Their peak power in kilowatts.
    pub power: f64,
    /// Where they face, clockwise from true north.
    pub azimuth: f64,
    /// Their lean from level.
    pub tilt: f64,
    /// The electricity in each month, in kilowatt hours.
    pub made: [f64; 12],
    /// The share of the year's sun on them that the model around keeps away.
    pub shade: f64,
}

impl Field {
    /// The electricity of the year, in kilowatt hours.
    #[must_use]
    pub fn yearly(&self) -> f64 {
        self.made.iter().sum()
    }
}

/// What the panels of `snapshot` make, by where they face; `losses` is the share lost to heat,
/// dirt, cables and the inverter. `go_on` is asked between panels and ends the work when it says
/// no.
#[must_use]
pub fn fields(
    snapshot: &Snapshot,
    settings: &Settings,
    losses: f64,
    hidden: Hidden<'_>,
    go_on: &dyn Fn() -> bool,
) -> Vec<Field> {
    let year = year(settings, Weather::of(snapshot).as_ref());
    let north = Coordinates::of(snapshot).true_north;
    let mut out: Vec<(Field, f64)> = Vec::new();
    for panel in panels(snapshot) {
        if !go_on() {
            return Vec::new();
        }
        let mut free = vec![None; DIRECTIONS.0 * DIRECTIONS.1];
        let sky = sky(&panel, north, hidden);
        let mut made = [0.0; 12];
        let (mut got, mut open) = (0.0, 0.0);
        for (month, m) in year.iter().zip(&mut made) {
            let on = on_plane(
                month,
                panel.azimuth,
                panel.tilt,
                |way| shade(&panel, north, hidden, &mut free, way),
                sky,
            );
            got += on;
            open += on_plane(month, panel.azimuth, panel.tilt, |_| 1.0, 1.0);
            // A panel gives its peak power at one kilowatt per square meter.
            *m = on * panel.power / 1000.0 * (1.0 - losses);
        }
        let same = |a: f64, b: f64| ((a - b + PI).rem_euclid(TAU) - PI).abs() < 0.02;
        let at = out.iter().position(|(f, _)| {
            (f.tilt - panel.tilt).abs() < 0.02 && (same(f.azimuth, panel.azimuth) || f.tilt < 0.01)
        });
        let at = at.unwrap_or_else(|| {
            out.push((
                Field {
                    azimuth: panel.azimuth,
                    tilt: panel.tilt,
                    ..Field::default()
                },
                0.0,
            ));
            out.len() - 1
        });
        if let Some((field, whole)) = out.get_mut(at) {
            field.panels.push(panel.id);
            field.power += panel.power / 1000.0;
            field.shade += open - got;
            *whole += open;
            for (sum, m) in field.made.iter_mut().zip(made) {
                *sum += m;
            }
        }
    }
    let mut out: Vec<Field> = out
        .into_iter()
        .map(|(mut f, whole)| {
            f.shade = if whole > 0.0 { f.shade / whole } else { 0.0 };
            f
        })
        .collect();
    out.sort_by(|a, b| b.yearly().total_cmp(&a.yearly()));
    out
}

/// The direction toward a height and an azimuth.
fn way(north: f64, [height, around]: P) -> [f64; 3] {
    let flat = toward(north, around);
    [flat[0] * height.cos(), flat[1] * height.cos(), height.sin()]
}

/// The share of `panel` that sees the sky in a direction.
fn seen(panel: &Panel, north: f64, hidden: Hidden<'_>, at: P) -> f64 {
    let d = way(north, at);
    if d.iter().zip(panel.normal).map(|(a, b)| a * b).sum::<f64>() <= 0.0 {
        return 0.0;
    }
    let free = panel.points.iter().filter(|p| !hidden(**p, d)).count();
    #[expect(clippy::cast_precision_loss, reason = "five at most")]
    let free = free as f64;
    free / 5.0
}

/// [`seen`] for the middle of the step the direction falls in, worked out once.
fn shade(
    panel: &Panel,
    north: f64,
    hidden: Hidden<'_>,
    kept: &mut [Option<f64>],
    [height, around]: P,
) -> f64 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "a small count"
    )]
    let step = |value: f64, whole: f64, count: usize| {
        ((value.max(0.0) / whole * count as f64) as usize).min(count - 1)
    };
    #[expect(clippy::cast_precision_loss, reason = "a small count")]
    let middle = |k: usize, whole: f64, count: usize| (k as f64 + 0.5) / count as f64 * whole;
    let (a, h) = (
        step(around.rem_euclid(TAU), TAU, DIRECTIONS.0),
        step(height, FRAC_PI_2, DIRECTIONS.1),
    );
    let at = [
        middle(h, FRAC_PI_2, DIRECTIONS.1),
        middle(a, TAU, DIRECTIONS.0),
    ];
    kept.get_mut(a * DIRECTIONS.1 + h).map_or(1.0, |slot| {
        *slot.get_or_insert_with(|| seen(panel, north, hidden, at))
    })
}

/// The share of the sky in front of `panel` that it sees.
fn sky(panel: &Panel, north: f64, hidden: Hidden<'_>) -> f64 {
    let (mut free, mut all) = (0.0, 0.0);
    for a in 0..18_u32 {
        for h in 0..6_u32 {
            let at = [
                (f64::from(h) + 0.5) / 6.0 * FRAC_PI_2,
                (f64::from(a) + 0.5) / 18.0 * TAU,
            ];
            let weight = facing(at, panel.azimuth, panel.tilt) * at[0].cos();
            if weight > 0.0 {
                all += weight;
                free += weight * seen(panel, north, hidden, at);
            }
        }
    }
    if all > 0.0 { free / all } else { 1.0 }
}

/// The panels that stand on `host`.
#[must_use]
pub fn standing_on(snapshot: &Snapshot, host: ObjectId) -> Vec<ObjectId> {
    let faces = faces(snapshot, host);
    panels(snapshot)
        .iter()
        .filter(|p| {
            let [x, y, z] = p.points[0];
            faces.iter().any(|f| {
                (z - f.plane.z([x, y])).abs() < 2.0
                    && scan(&f.loops, y).iter().any(|s| s[0] <= x && x <= s[1])
            })
        })
        .map(|p| p.id)
        .collect()
}

/// The electricity the building uses in a year, in kilowatt hours: cooling, lighting and
/// equipment, and heating and warm water too when a heat pump makes them.
#[must_use]
pub fn used(snapshot: &Snapshot, settings: &Settings) -> f64 {
    let [heat, power @ ..] = crate::performance::energy(snapshot, settings)
        .0
        .bought(settings);
    let heat = if settings.heating_yield > 1.0 {
        heat
    } else {
        0.0
    };
    heat + power.iter().sum::<f64>()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "test code")]
mod tests {
    use super::*;

    #[test]
    fn the_sun_on_planes_agrees_with_the_walls_and_favors_the_equator() {
        let settings = Settings::default();
        let year = year(&settings, None);
        let wall: f64 = (0..12).map(|m| settings.sun_on_wall(m, PI)).sum();
        assert!((yearly(&year, PI, FRAC_PI_2) - wall).abs() < 1.0e-6 * wall);
        let south = yearly(&year, PI, 30.0_f64.to_radians());
        let level = yearly(&year, PI, 0.0);
        let north = yearly(&year, 0.0, 30.0_f64.to_radians());
        // About 1500 kWh/m² level at 41° in a clear climate; a little more on a good lean, a fifth less away from it.
        assert!((1200.0..1700.0).contains(&level), "{level}");
        assert!(south > level && north < 0.85 * south, "{south} {north}");
    }

    #[test]
    fn panels_fill_a_face_around_its_openings() {
        let face = |cuts| Face {
            loops: vec![vec![[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]]],
            cuts,
            plane: Plane::level(0.0),
        };
        let lay = |f: &Face| grid(f, [0.0, 1.0], [1.0, 2.0], [0.0, 0.0], [0.5, 0.5]);
        // Nine by five meters are left: nine columns, two rows.
        assert_eq!(lay(&face(Vec::new())).len(), 18);
        let hole = vec![[4.6, 4.0], [5.4, 4.0], [5.4, 5.0], [4.6, 5.0]];
        let left = lay(&face(vec![hole]));
        assert!(left.len() < 18 && left.len() >= 14, "{left:?}");
        assert!(left.iter().all(|[u, v]| *v + 2.0 + 0.5 <= 4.0 + 1.0e-6
            || u + 1.5 <= 4.6 + 1.0e-6
            || *u >= 5.9 - 1.0e-6));
        // A gable narrows upward.
        let gable = Face {
            loops: vec![vec![[0.0, 0.0], [10.0, 0.0], [5.0, 5.0]]],
            cuts: Vec::new(),
            plane: Plane::level(0.0),
        };
        let rows = grid(&gable, [0.0, 1.0], [1.0, 1.0], [0.0, 0.0], [0.0, 0.0]);
        for [u, v] in rows {
            assert!(u >= v + 1.0 - 1.0e-5 && u + 1.0 <= 9.0 - v + 1.0e-5);
        }
    }
}
