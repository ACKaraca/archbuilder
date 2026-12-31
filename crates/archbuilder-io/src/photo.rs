//! Photorealistic pictures: the light of the sun, the sky and the lamps followed through the model
//! by path tracing on the processor. The scene is neutral, so whoever has faces, colors and a
//! camera can ask for a picture; no graphics card takes part and equal scenes give equal pictures.
//!
//! Light is in thousands of lux and thousands of candela per square meter. The exposure follows
//! the picture, as a camera does, so a room by night is as visible as a garden at noon.

use std::f64::consts::{PI, TAU};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use arc_base::bitmap::Bitmap;
use arc_base::{Error, Result};
use arc_mesh::TriMesh;
use archbuilder_model::photometry::Spread;

use crate::error::codes;
pub use over::Photograph;
pub use sky::Backdrop;
use tree::Tree;

mod over;
mod sky;
mod tree;

type V = [f64; 3];

/// The most reflections of one path.
const BOUNCES: u32 = 6;
/// The most panes of glass light goes through on its way from a lamp or the sun.
const PANES: usize = 12;
/// How far a ray starts from the face it leaves, in meters.
const LIFT: f64 = 1.0e-4;
/// How deep a lamp may be sunk into its ceiling and still give its light, in meters.
const SUNK: f64 = 0.3;
/// The angle of the disk of the sun, from its middle to its edge, in radians.
const SUN_RADIUS: f64 = 0.0046;
/// The light of the sun on a surface that faces it, high in a clear sky, in thousands of lux.
const SUN: f64 = 95.0;
/// The light of the clear sky by day on level ground, in thousands of lux.
const SKY: f64 = 16.0;
/// The light of the night sky, in thousands of lux.
const NIGHT: f64 = 0.0004;
/// The distance that stands for the sky.
const FAR: f64 = 1.0e6;
/// The difference in brightness that the filter evens out in any case.
const EVEN: f64 = 0.15;
/// The passes of the filter that takes the grain away.
const SMOOTHINGS: u32 = 5;

/// The picture that covers a face.
#[derive(Debug, Clone)]
pub struct Cover {
    /// The pixels, in sRGB.
    pub pixels: Arc<Bitmap>,
    /// The rows of the map from `(along, up, 1)` on the face, from `origin`, to the picture: along
    /// runs level to the right as seen from outside and up runs up the slope; on level faces they
    /// are x and y. One is the width of the picture, or its height downward.
    pub place: [[f64; 3]; 2],
    /// The point the face is measured from.
    pub origin: V,
}

/// What a face is made of.
#[derive(Debug, Clone)]
pub struct Skin {
    /// The color, linear.
    pub color: V,
    /// How much of the light the face stops, from 0 to 1; less than 1 is glass.
    pub opacity: f64,
    /// The picture in place of the color.
    pub cover: Option<Cover>,
    /// Whether the face belongs to a lamp: it glows, and does not stop the light of lamps.
    pub lamp: bool,
    /// How the face takes light; `None` has the dull sheen of paint.
    pub surface: Option<Surface>,
}

/// The surface of a face, each value from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Surface {
    /// From a mirror to fully dull.
    pub roughness: f64,
    /// A metal gives all its light back as a reflection in its own color.
    pub metallic: f64,
    /// The face's own light; 1 is as bright as white in the full sun. Only paths that hit the
    /// face find it.
    pub emission: f64,
}

/// What `color` reflects at the cosine `slope` to the surface, from `level` head on (Schlick).
fn fresnel(level: V, slope: f64) -> V {
    let k = (1.0 - slope.clamp(0.0, 1.0)).powi(5);
    level.map(|v| v + (1.0 - v) * k)
}

/// Smith's measure of how much a rough face hides itself from the way `w`, in its own frame.
fn hidden(alpha: f64, w: V) -> f64 {
    let flat = alpha * alpha * (w[0] * w[0] + w[1] * w[1]) / (w[2] * w[2]);
    0.5 * ((1.0 + flat).sqrt() - 1.0)
}

/// The least roughness whose sheen of the sun and the lamps is added: a smoother one would only
/// throw sparks, and mirrors its surroundings anyway.
const ROUGH: f64 = 0.1;

/// The part of a light from `to` that a rough face with the normal `n` sends back along `d`,
/// against the light it receives (GGX, as [`glossy`] samples it).
fn sheen(n: V, d: V, to: V, roughness: f64, level: V) -> V {
    let alpha = (roughness * roughness).clamp(1.0e-3, 1.0);
    let (a, b) = frame(n);
    let v = [-dot(d, a), -dot(d, b), -dot(d, n)];
    let l = [dot(to, a), dot(to, b), dot(to, n)];
    if l[2] <= 0.0 || v[2] <= 0.0 {
        return [0.0; 3];
    }
    let m = unit(add(v, l));
    let square = alpha * alpha;
    let below = m[2] * m[2] * (square - 1.0) + 1.0;
    let spread = square / (PI * below * below);
    let open = 1.0 / (1.0 + hidden(alpha, v) + hidden(alpha, l));
    mul(
        fresnel(level, dot(v, m)),
        spread * open / (4.0 * v[2] * l[2]),
    )
}

/// A reflection off a rough face with the normal `n` of the light that goes on along `d`: the new
/// way back, and the part of the light it keeps. The normals of the GGX distribution are chosen as
/// seen from the eye (Heitz 2018), so the part is never more than one.
fn glossy(n: V, d: V, roughness: f64, level: V, dice: &mut Dice) -> Option<(V, V)> {
    let alpha = (roughness * roughness).clamp(1.0e-3, 1.0);
    let (a, b) = frame(n);
    let v = [-dot(d, a), -dot(d, b), -dot(d, n)];
    let stretched = unit([alpha * v[0], alpha * v[1], v[2]]);
    let t1 = if stretched[0].hypot(stretched[1]) > 1.0e-9 {
        unit([-stretched[1], stretched[0], 0.0])
    } else {
        [1.0, 0.0, 0.0]
    };
    let t2 = cross(stretched, t1);
    let (r, turn) = (dice.roll().sqrt(), dice.roll() * TAU);
    let x = r * turn.cos();
    let s = 0.5 * (1.0 + stretched[2]);
    let y = (1.0 - s) * (1.0 - x * x).max(0.0).sqrt() + s * r * turn.sin();
    let z = (1.0 - x * x - y * y).max(0.0).sqrt();
    let m = add(add(mul(t1, x), mul(t2, y)), mul(stretched, z));
    let m = unit([alpha * m[0], alpha * m[1], m[2].max(0.0)]);
    let l = sub(mul(m, 2.0 * dot(v, m)), v);
    if l[2] <= 0.0 || v[2] <= 0.0 {
        return None;
    }
    let seen = (1.0 + hidden(alpha, v)) / (1.0 + hidden(alpha, v) + hidden(alpha, l));
    let way = add(add(mul(a, l[0]), mul(b, l[1])), mul(n, l[2]));
    Some((unit(way), mul(fresnel(level, dot(v, m)), seen)))
}

/// A lamp.
#[derive(Debug, Clone, PartialEq)]
pub struct Lamp {
    /// Where its light comes from.
    pub at: V,
    /// Its light, in lumen.
    pub flux: f64,
    /// The color temperature, in kelvin.
    pub kelvin: f64,
    /// The full angle of a beam that points down, in radians; `None` shines to all sides.
    pub beam: Option<f64>,
    /// How it spreads its light by the file of its maker, instead of the beam, and the angle of
    /// the plane C0 of the file in the plan.
    pub spread: Option<(Arc<Spread>, f64)>,
}

/// What a picture shows.
#[derive(Debug, Clone)]
pub struct Scene {
    /// The faces, in meters.
    pub mesh: TriMesh,
    /// The skins.
    pub skins: Vec<Skin>,
    /// The skin of each triangle: its place in `skins`.
    pub skin_of: Vec<u32>,
    /// The lamps that are on.
    pub lamps: Vec<Lamp>,
    /// The unit vector toward the sun; below the horizon it is night.
    pub sun: V,
    /// The box outside which nothing is seen: its lowest and highest corner.
    pub section: Option<[V; 2]>,
    /// Whether the sky is seen behind the model; else the picture is transparent there. The model
    /// has its light either way.
    pub sky: bool,
    /// The clouds and the picture of the sky.
    pub air: Air,
}

/// What the sky is like.
#[derive(Debug, Clone, Default)]
pub struct Air {
    /// The part of the sky that clouds cover, 0 to 1. They take the light of the sun as well.
    pub clouds: f64,
    /// A picture of the sky in place of the one that is worked out.
    pub picture: Option<Arc<Backdrop>>,
    /// How far the picture is turned to the left from where its sun stands under the sun, in
    /// radians.
    pub turn: f64,
}

/// Where a picture is taken from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// The eye.
    pub eye: V,
    /// The unit vectors forward, to the right and up.
    pub axes: [V; 3],
    /// Half the height of the picture one meter ahead of the eye, or, without perspective, of what
    /// it shows, in meters.
    pub half: f64,
    /// Whether what is farther is smaller.
    pub perspective: bool,
    /// Whether the picture shows everything around the eye: the way ahead in the middle, straight
    /// up and down along the edges (equirectangular).
    pub around: bool,
}

/// The way from the eye at a part `x` from the left and `y` from the top of a picture all around
/// that has the way `ahead` in the middle.
fn all_around(ahead: V, x: f64, y: f64) -> V {
    let turn = ahead[1].atan2(ahead[0]) - (x - 0.5) * TAU;
    let (up, level) = ((0.5 - y) * PI).sin_cos();
    [level * turn.cos(), level * turn.sin(), up]
}

/// How much work a picture is worth: the paths of each pixel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Paths(pub u32);

/// How far a picture is, and whether it is still wanted.
#[derive(Debug, Default)]
pub struct Progress {
    /// The rows done.
    pub rows: AtomicUsize,
    /// Set to end the work.
    pub stop: AtomicBool,
}

fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V, s: f64) -> V {
    a.map(|v| v * s)
}
fn by(a: V, b: V) -> V {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(a: V) -> V {
    mul(a, 1.0 / dot(a, a).sqrt().max(1.0e-30))
}
fn bright(a: V) -> f64 {
    0.2126 * a[0] + 0.7152 * a[1] + 0.0722 * a[2]
}
fn mix(a: V, b: V, k: f64) -> V {
    add(mul(a, 1.0 - k), mul(b, k))
}

/// The numbers a path takes: evenly spread over the paths of a pixel, different for each pixel.
struct Dice {
    seed: u64,
    path: f64,
    turn: u32,
}

impl Dice {
    fn new(pixel: u64, path: u32) -> Self {
        Self {
            seed: pixel.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x5851_F42D_4C95_7F2D,
            path: f64::from(path),
            turn: 0,
        }
    }

    /// The next number from 0 to 1.
    fn roll(&mut self) -> f64 {
        /// Fractions of square roots of primes: their multiples fill the range evenly.
        const STEPS: [f64; 12] = [
            0.618_033_988_749_895,
            0.414_213_562_373_095,
            0.732_050_807_568_877,
            0.236_067_977_499_790,
            0.645_751_311_064_591,
            0.316_624_790_355_400,
            0.605_551_275_463_989,
            0.123_105_625_617_661,
            0.358_898_943_540_674,
            0.795_831_523_312_720,
            0.385_164_807_134_504,
            0.567_764_362_830_022,
        ];
        self.turn += 1;
        let mut z = self
            .seed
            .wrapping_add(u64::from(self.turn).wrapping_mul(0xD1B5_4A32_D192_ED03));
        let place = usize::try_from(self.turn - 1).unwrap_or(usize::MAX);
        let step = STEPS.get(place).copied();
        if step.is_none() {
            // Late choices matter little: plain chance.
            z = z.wrapping_add((self.path + 1.0).to_bits());
        }
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        #[allow(clippy::cast_precision_loss, reason = "53 bits")]
        let start = (z >> 11) as f64 / 9_007_199_254_740_992.0;
        (start + step.unwrap_or(0.0) * self.path).fract()
    }

    /// A direction about `n`, more often near it: the way a dull face gives light back.
    fn about(&mut self, n: V) -> V {
        let (u, v) = (self.roll(), self.roll() * TAU);
        let r = u.sqrt();
        let (a, b) = frame(n);
        unit(add(
            add(mul(a, r * v.cos()), mul(b, r * v.sin())),
            mul(n, (1.0 - u).max(0.0).sqrt()),
        ))
    }
}

/// Two unit vectors square to `n` and to each other.
fn frame(n: V) -> (V, V) {
    let other = if n[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let a = unit(cross(other, n));
    (a, cross(n, a))
}

/// The color of light of a temperature in kelvin, linear, as bright as white: a fit of the black
/// body in sRGB.
fn glow(kelvin: f64) -> V {
    let t = kelvin.clamp(1500.0, 15_000.0) / 100.0;
    let red = if t <= 66.0 {
        255.0
    } else {
        329.7 * (t - 60.0).powf(-0.1332)
    };
    let green = if t <= 66.0 {
        99.47 * t.ln() - 161.12
    } else {
        288.12 * (t - 60.0).powf(-0.0755)
    };
    let blue = if t >= 66.0 {
        255.0
    } else {
        138.52 * (t - 10.0).max(1.0).ln() - 305.04
    };
    let c = [red, green, blue].map(|v| linear(v.clamp(0.0, 255.0) / 255.0));
    mul(c, 1.0 / bright(c).max(1.0e-6))
}

/// The linear value of an sRGB component.
fn linear(v: f64) -> f64 {
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// The light of sun and sky for a place of the sun.
struct Heaven {
    sun: V,
    /// The light of the sun on a face toward it, by color.
    shine: V,
    /// The brightness of the sky at the horizon and overhead, by color.
    low: V,
    high: V,
    /// The light of the sky on level ground.
    level: f64,
    air: Air,
}

impl Heaven {
    fn new(sun: V, over: &Air) -> Self {
        let clouds = over.clouds.clamp(0.0, 1.0);
        let up = sun[2];
        // The share of the day: full above five degrees, none eight degrees under the horizon.
        let k = ((up + 0.14) / 0.23).clamp(0.0, 1.0);
        let day = k * k * (3.0 - 2.0 * k);
        // A low sun goes through more air: weaker and warmer.
        let air = 1.0 / up.max(0.02);
        let shine = if up > 0.0 {
            [0.09, 0.14, 0.26].map(|t: f64| SUN * 1.15 * (-t * air).exp() * (up / 0.03).min(1.0))
        } else {
            [0.0; 3]
        };
        let warm = (1.0 - up / 0.35).clamp(0.0, 1.0) * day;
        let sky = SKY / PI * day + NIGHT / PI;
        Self {
            sun,
            shine: mul(shine, sky::left(clouds)),
            level: sky * PI,
            air: Air {
                clouds,
                ..over.clone()
            },
            low: mul(mix([1.0, 1.05, 1.12], [1.5, 1.0, 0.62], warm * 0.8), sky),
            high: mul([0.45, 0.72, 1.25], sky),
        }
    }

    /// Whether the sky has something in it whose edges are kept sharp.
    fn drawn(&self) -> bool {
        self.air.picture.is_some() || self.air.clouds > 0.0
    }

    /// The light that comes from the direction `d`, without the disk of the sun.
    fn from(&self, d: V) -> V {
        if let Some(picture) = &self.air.picture {
            return mul(picture.from(d, self.sun, self.air.turn), self.level);
        }
        if d[2] >= 0.0 {
            let clear = mix(self.low, self.high, d[2].powf(0.6));
            let thick = sky::thick(d, self.air.clouds);
            if thick <= 0.0 {
                return clear;
            }
            let shine = (self.sun, self.shine);
            mix(clear, sky::cloud(d, thick, self.low, shine), thick)
        } else {
            // Open ground around the model.
            let ground = add(self.low, mul(self.shine, 0.25 * self.sun[2].max(0.0) / PI));
            mix(
                self.low,
                by(ground, [0.33, 0.31, 0.26]),
                (-d[2] * 12.0).min(1.0),
            )
        }
    }
}

/// Where a ray meets the model.
struct Hit<'a> {
    at: V,
    /// The normal, on the side the ray comes from.
    n: V,
    distance: f64,
    skin: &'a Skin,
    color: V,
    /// Twice the vector area of the triangle, and its middle.
    broad: V,
    middle: V,
}

/// A triangle of glass: a corner, the edges from it, its area and its middle.
struct Pane {
    corner: V,
    edges: [V; 2],
    area: f64,
    middle: V,
}

/// The panes of a scene as openings to the sky, which a room gets its daylight from.
struct Panes {
    all: Vec<Pane>,
    /// The area of all, for a scene with too many to weigh one against another at every face.
    area: Option<f64>,
}

impl Panes {
    /// The most panes that are weighed by their distance.
    const FEW: usize = 512;
    /// The least area of a triangle that counts as an opening; the edges of panes are none.
    const LEAST: f64 = 0.05;

    fn new(scene: &Scene) -> Self {
        let positions = scene.mesh.positions();
        let corner = |i: u32| {
            let p = positions.get(usize::try_from(i).ok()?)?;
            Some([p.x, p.y, p.z])
        };
        let all: Vec<Pane> = scene
            .mesh
            .triangles()
            .iter()
            .zip(&scene.skin_of)
            .filter(|(_, skin)| {
                usize::try_from(**skin)
                    .ok()
                    .and_then(|s| scene.skins.get(s))
                    .is_some_and(|s| s.opacity < 1.0)
            })
            .filter_map(|(t, _)| {
                let (a, b, c) = (corner(t[0])?, corner(t[1])?, corner(t[2])?);
                let edges = [sub(b, a), sub(c, a)];
                let broad = cross(edges[0], edges[1]);
                Some(Pane {
                    corner: a,
                    edges,
                    area: dot(broad, broad).sqrt() / 2.0,
                    middle: middle(a, b, c),
                })
            })
            .filter(|p: &Pane| p.area >= Self::LEAST)
            .collect();
        let area = (all.len() > Self::FEW).then(|| all.iter().map(|p| p.area).sum());
        Self { all, area }
    }

    /// How often a pane is chosen from `at`, beside the others.
    fn weight(&self, area: f64, middle: V, at: V) -> f64 {
        let way = sub(middle, at);
        if self.area.is_some() {
            area
        } else {
            area / (dot(way, way) + 0.1)
        }
    }

    /// The weight of all panes from `at`.
    fn whole(&self, at: V) -> f64 {
        let weights = || self.all.iter().map(|p| self.weight(p.area, p.middle, at));
        self.area.unwrap_or_else(|| weights().sum())
    }

    /// How likely, in each unit of solid angle, a choice among the panes from `at` goes along the
    /// unit vector `d` through the pane met at `hit`, `far` meters away.
    fn chance(&self, hit: &Hit<'_>, (at, whole): (V, f64), d: V, far: f64) -> f64 {
        let area = dot(hit.broad, hit.broad).sqrt() / 2.0;
        if area < Self::LEAST {
            return 0.0;
        }
        // The area as seen along the way: the triangle over its own area is one.
        let seen = dot(hit.broad, d).abs() / 2.0;
        self.weight(area, hit.middle, at) / whole.max(1.0e-30) * far * far / seen.max(1.0e-12)
    }
}

fn middle(a: V, b: V, c: V) -> V {
    mul(add(add(a, b), c), 1.0 / 3.0)
}

struct Tracer<'a> {
    scene: &'a Scene,
    tree: Tree,
    panes: Panes,
    heaven: Heaven,
}

/// What a pixel saw first, for the filter: the color of the face, its normal and its distance.
#[derive(Debug, Clone, Copy, Default)]
struct First {
    color: V,
    n: V,
    distance: f64,
    /// 1 where there is something to see.
    cover: f64,
}

impl<'a> Tracer<'a> {
    fn inside(&self, p: V) -> bool {
        self.scene
            .section
            .is_none_or(|[lo, hi]| (0..3).all(|k| p[k] >= lo[k] - 1.0e-6 && p[k] <= hi[k] + 1.0e-6))
    }

    /// The nearest face from `from` along `d`, no farther than `most`.
    fn hit(&self, mut from: V, d: V, most: f64) -> Option<Hit<'a>> {
        let mut gone = 0.0;
        // Faces outside the section box are not there.
        for _ in 0..64 {
            let (triangle, distance) = self.tree.first(from, d, most - gone)?;
            let at = add(from, mul(d, distance));
            gone += distance;
            if self.inside(at) {
                return self.face(triangle, at, d, gone);
            }
            from = add(at, mul(d, LIFT));
            gone += LIFT;
        }
        None
    }

    fn face(&self, place: usize, at: V, d: V, distance: f64) -> Option<Hit<'a>> {
        let corners = self.scene.mesh.triangles().get(place)?;
        let positions = self.scene.mesh.positions();
        let corner = |k: usize| {
            let p = positions.get(usize::try_from(*corners.get(k)?).ok()?)?;
            Some([p.x, p.y, p.z])
        };
        let (a, b, c) = (corner(0)?, corner(1)?, corner(2)?);
        let broad = cross(sub(b, a), sub(c, a));
        let out = unit(broad);
        let skin = self
            .scene
            .skins
            .get(usize::try_from(*self.scene.skin_of.get(place)?).ok()?)?;
        let color = skin
            .cover
            .as_ref()
            .map_or(skin.color, |cover| cover.color(at, out));
        Some(Hit {
            at,
            n: if dot(out, d) > 0.0 {
                mul(out, -1.0)
            } else {
                out
            },
            distance,
            skin,
            color,
            broad,
            middle: middle(a, b, c),
        })
    }

    /// The part of the light, by color, that comes from `d` to `from` within `most` meters. Glass
    /// takes its color; for the light of lamps their own faces are not in the way.
    fn passes(&self, mut from: V, d: V, mut most: f64, lamps: bool) -> V {
        let mut light = [1.0; 3];
        if most <= 0.0 {
            return light;
        }
        for _ in 0..PANES {
            let Some(hit) = self.hit(from, d, most) else {
                return light;
            };
            if !(lamps && hit.skin.lamp) {
                if hit.skin.opacity >= 1.0 {
                    return [0.0; 3];
                }
                light = by(light, through(&hit, d));
            }
            from = add(hit.at, mul(d, LIFT));
            most -= hit.distance + LIFT;
            if most <= 0.0 {
                return light;
            }
        }
        [0.0; 3]
    }

    /// The light of the sun and of one lamp on the face at `hit`, and what of them `gloss` sends
    /// on to the eye by the way they come.
    fn direct(&self, hit: &Hit<'_>, dice: &mut Dice, gloss: impl Fn(V) -> V) -> (V, V) {
        let from = add(hit.at, mul(hit.n, LIFT));
        let (mut light, mut glint) = ([0.0; 3], [0.0; 3]);
        let (a, b) = frame(self.heaven.sun);
        let (r, turn) = (SUN_RADIUS * dice.roll().sqrt(), dice.roll() * TAU);
        let to = unit(add(
            self.heaven.sun,
            add(mul(a, r * turn.cos()), mul(b, r * turn.sin())),
        ));
        let slope = dot(hit.n, to);
        if slope > 0.0 && bright(self.heaven.shine) > 0.0 {
            let shine = by(
                self.heaven.shine,
                self.passes(from, to, f64::INFINITY, false),
            );
            light = mul(shine, slope);
            glint = by(light, gloss(to));
        }
        light = add(light, self.daylight(from, hit.n, dice));
        // A lamp by chance, the more often the more it gives here.
        let share = |lamp: &Lamp| falls(lamp, from, hit.n);
        let all: f64 = self.scene.lamps.iter().map(share).sum();
        let mut left = dice.roll() * all;
        if all > 0.0 {
            for lamp in &self.scene.lamps {
                let share = share(lamp);
                left -= share;
                if left <= 0.0 && share > 0.0 {
                    let way = sub(lamp.at, from);
                    let long = dot(way, way).sqrt();
                    let seen = self.passes(from, unit(way), long - SUNK, true);
                    // Its light over its chance.
                    let cast = mul(by(glow(lamp.kelvin), seen), all);
                    light = add(light, cast);
                    glint = add(glint, by(cast, gloss(unit(way))));
                    break;
                }
            }
        }
        (light, glint)
    }

    /// The light of the sky that falls through one of the panes on a face at `at` with the normal
    /// `n`, shared with the paths that find their way out by themselves.
    fn daylight(&self, at: V, n: V, dice: &mut Dice) -> V {
        let whole = self.panes.whole(at);
        if whole <= 0.0 {
            return [0.0; 3];
        }
        let (mut left, u, v) = (dice.roll() * whole, dice.roll(), dice.roll());
        let chosen = self.panes.all.iter().find(|p| {
            left -= self.panes.weight(p.area, p.middle, at);
            left <= 0.0
        });
        let Some(pane) = chosen.or(self.panes.all.last()) else {
            return [0.0; 3];
        };
        let (u, v) = if u + v > 1.0 {
            (1.0 - u, 1.0 - v)
        } else {
            (u, v)
        };
        let aim = add(
            pane.corner,
            add(mul(pane.edges[0], u), mul(pane.edges[1], v)),
        );
        let d = unit(sub(aim, at));
        let slope = dot(n, d);
        if slope <= 0.0 || !self.inside(aim) {
            return [0.0; 3];
        }
        let (mut from, mut gone, mut chance, mut light) = (at, 0.0, 0.0, [1.0; 3]);
        for _ in 0..PANES {
            let Some(hit) = self.hit(from, d, f64::INFINITY) else {
                let share = slope / (chance + slope / PI);
                return if chance > 0.0 {
                    mul(by(self.heaven.from(d), light), share)
                } else {
                    [0.0; 3]
                };
            };
            if hit.skin.opacity >= 1.0 {
                break;
            }
            gone += hit.distance;
            chance += self.panes.chance(&hit, (at, whole), d, gone);
            light = by(light, through(&hit, d));
            from = add(hit.at, mul(d, LIFT));
            gone += LIFT;
        }
        [0.0; 3]
    }

    /// The light one path brings to the eye, and what it saw first. `behind` is where the sky is
    /// looked at behind the model when not straight on.
    #[allow(clippy::too_many_lines, reason = "one path, one loop")]
    fn path(&self, mut from: V, mut d: V, behind: Option<V>, dice: &mut Dice) -> (V, First) {
        let mut light = [0.0; 3];
        let mut kept = [1.0; 3];
        let mut first = First::default();
        let (mut bounces, mut panes, mut mirrored) = (0, 0, true);
        // The face a dull reflection left, the weight of all panes there and how likely its way
        // was; how likely a choice among the panes was to go the same way, and the way behind.
        let mut left: Option<(V, f64, f64)> = None;
        let (mut chance, mut gone) = (0.0, 0.0);
        while bounces < BOUNCES {
            let Some(hit) = self.hit(from, d, f64::INFINITY) else {
                let to = behind.filter(|_| bounces == 0 && panes == 0).unwrap_or(d);
                if bounces == 0 {
                    first.color = if self.heaven.drawn() {
                        // As a face with the colors of the sky, which the filter leaves alone.
                        let seen = mul(self.heaven.from(to), PI / self.heaven.level.max(1.0e-9));
                        seen.map(|c| c.max(0.02))
                    } else {
                        [1.0; 3]
                    };
                    first.distance = FAR;
                    if !self.scene.sky && panes == 0 {
                        break;
                    }
                    first.cover = 1.0;
                }
                // What `daylight` counted already is not counted again.
                let share = left.map_or(1.0, |(_, _, own)| own / (own + chance));
                light = add(light, mul(by(kept, self.heaven.from(to)), share));
                break;
            };
            let slope = -dot(hit.n, d);
            // The gloss of a painted or glazed face, stronger at a flat angle.
            let gloss = 0.04 + 0.96 * (1.0 - slope.clamp(0.0, 1.0)).powi(5);
            let mirror = || add(d, mul(hit.n, 2.0 * slope));
            if hit.skin.opacity < 1.0 {
                panes += 1;
                if panes > PANES {
                    break;
                }
                // Both sides of a pane reflect.
                if dice.roll() < (1.8 * gloss).min(1.0) {
                    d = unit(mirror());
                    from = add(hit.at, mul(hit.n, LIFT));
                    left = None;
                } else {
                    gone += hit.distance;
                    if let Some((at, whole, _)) = left {
                        chance += self.panes.chance(&hit, (at, whole), d, gone);
                    }
                    gone += LIFT;
                    kept = by(kept, tint(&hit));
                    from = add(hit.at, mul(d, LIFT));
                }
                continue;
            }
            if bounces == 0 {
                first = First {
                    color: hit.color.map(|c| c.max(0.02)),
                    n: hit.n,
                    distance: hit.distance,
                    cover: 1.0,
                };
            }
            if hit.skin.lamp && mirrored {
                light = add(light, by(kept, self.shade(hit.at)));
            }
            from = add(hit.at, mul(hit.n, LIFT));
            bounces += 1;
            if let Some(surface) = hit.skin.surface {
                let own = mul(hit.color, surface.emission * SUN / PI);
                let own = by(kept, own);
                light = add(light, if bounces > 1 { calm(own) } else { own });
                let metal = surface.metallic.clamp(0.0, 1.0);
                let level = mix([0.04; 3], hit.color, metal);
                let mirrors = fresnel(level, slope);
                // What is not reflected at the surface gets in and comes out in the color.
                let color = hit.color.map(|c| c.min(0.9));
                let dull = [0, 1, 2].map(|k| color[k] * (1.0 - metal) * (1.0 - mirrors[k]));
                let often = if metal >= 1.0 {
                    1.0
                } else {
                    bright(mirrors).clamp(0.1, 0.9)
                };
                let rough = metal > 0.0 && surface.roughness >= ROUGH;
                if metal < 1.0 || rough {
                    let (cast, glint) = self.direct(&hit, dice, |to| {
                        if rough {
                            sheen(hit.n, d, to, surface.roughness, level)
                        } else {
                            [0.0; 3]
                        }
                    });
                    let shone = by(kept, add(by(dull, mul(cast, 1.0 / PI)), glint));
                    light = add(light, if bounces > 1 { calm(shone) } else { shone });
                }
                mirrored = dice.roll() < often;
                (left, chance, gone) = (None, 0.0, 0.0);
                if mirrored {
                    let Some((way, part)) = glossy(hit.n, d, surface.roughness, level, dice) else {
                        break;
                    };
                    (d, kept) = (way, mul(by(kept, part), 1.0 / often));
                } else {
                    kept = mul(by(kept, dull), 1.0 / (1.0 - often));
                    d = dice.about(hit.n);
                    left = Some((from, self.panes.whole(from), dot(d, hit.n).max(1.0e-9) / PI));
                }
                if bounces > 2 {
                    let lives = bright(kept).clamp(0.05, 0.95);
                    if dice.roll() > lives {
                        break;
                    }
                    kept = mul(kept, 1.0 / lives);
                }
                continue;
            }
            // A dull sheen: seldom a blurred mirror, else the color of the face.
            mirrored = dice.roll() < 0.35 * gloss;
            (left, chance, gone) = (None, 0.0, 0.0);
            if mirrored {
                let blur = dice.about(hit.n);
                d = unit(add(unit(mirror()), mul(blur, 0.12)));
                if dot(d, hit.n) <= 0.0 {
                    break;
                }
                continue;
            }
            kept = by(kept, hit.color.map(|c| c.min(0.9)));
            let (cast, _) = self.direct(&hit, dice, |_| [0.0; 3]);
            let shone = by(kept, mul(cast, 1.0 / PI));
            light = add(light, if bounces > 1 { calm(shone) } else { shone });
            if bounces > 2 {
                let lives = bright(kept).clamp(0.05, 0.95);
                if dice.roll() > lives {
                    break;
                }
                kept = mul(kept, 1.0 / lives);
            }
            d = dice.about(hit.n);
            left = Some((from, self.panes.whole(from), dot(d, hit.n).max(1.0e-9) / PI));
        }
        (light, first)
    }

    /// The color of the pixel whose ray goes from `from` along `d`, for [`shaded`].
    fn plain(&self, mut from: V, d: V, shading: Shading) -> [u8; 4] {
        let (mut color, mut left) = ([0.0; 3], 1.0);
        for layer in 0..PANES {
            let Some(hit) = self.hit(from, d, f64::INFINITY) else {
                break;
            };
            let opacity = hit.skin.opacity.clamp(0.0, 1.0);
            // The first face seen from behind belongs to a body the section box cut open.
            let cut = layer == 0
                && opacity >= 1.0
                && self.scene.section.is_some()
                && dot(hit.broad, d) > 0.0;
            let light = if cut {
                0.75
            } else {
                self.lit(&hit, d, shading)
            };
            color = add(color, mul(hit.color, light * opacity * left));
            left *= 1.0 - opacity;
            if left < 0.02 {
                break;
            }
            from = add(hit.at, mul(d, LIFT));
        }
        let cover = 1.0 - left;
        let out = color.map(|v| {
            let v = v / cover.max(1.0e-6);
            byte(if v <= 0.003_130_8 {
                12.92 * v
            } else {
                1.055 * v.powf(1.0 / 2.4) - 0.055
            })
        });
        [out[0], out[1], out[2], byte(cover)]
    }

    /// The part of its color the face at `hit` shows.
    fn lit(&self, hit: &Hit<'_>, d: V, shading: Shading) -> f64 {
        let sun = self.heaven.sun;
        let slope = dot(hit.n, sun).max(0.0);
        let open = || {
            let from = add(hit.at, mul(hit.n, 10.0 * LIFT));
            shading.shadow <= 0.0
                || slope <= 0.0
                || bright(self.passes(from, sun, f64::INFINITY, false)) > 0.0
        };
        match shading.sky {
            Some([direct, around]) => {
                // Faces that look up see more of the sky.
                let sky = around * (0.45 + 0.1 * hit.n[2]);
                let shade = if open() { 1.0 } else { 1.0 - shading.shadow };
                sky + 0.6 * direct * slope * shade
            }
            None => {
                let eye = 0.55 + 0.45 * dot(hit.n, d).abs();
                eye * if open() {
                    1.0
                } else {
                    1.0 - 0.6 * shading.shadow
                }
            }
        }
    }

    /// The glow of the shade of a lamp at `at`: that of the nearest lamp.
    fn shade(&self, at: V) -> V {
        self.scene
            .lamps
            .iter()
            .map(|l| (dot(sub(l.at, at), sub(l.at, at)), l))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .filter(|(square, _)| *square < 4.0)
            // As if its light came from a shade of a tenth of a square meter.
            .map_or([0.0; 3], |(_, l)| {
                mul(glow(l.kelvin), l.flux / 1000.0 / (PI * 0.1))
            })
    }
}

/// Light that came around a corner, held to that of a white wall in the sun: a rare path with more
/// would be a spark in the picture.
fn calm(light: V) -> V {
    let much = bright(light) * PI / SUN;
    mul(light, 1.0 / much.max(1.0))
}

/// The light of `lamp` on a face at `at` with the normal `n` when nothing is between them.
fn falls(lamp: &Lamp, at: V, n: V) -> f64 {
    let way = sub(lamp.at, at);
    let square = dot(way, way).max(0.01);
    let d = mul(way, 1.0 / square.sqrt());
    if let Some((spread, turn)) = &lamp.spread {
        let candela = spread.strength(d[2].clamp(-1.0, 1.0).acos(), (-d[1]).atan2(-d[0]) - turn);
        return candela / 1000.0 * dot(n, d).max(0.0) / square;
    }
    let candela = lamp.flux
        / 1000.0
        / match lamp.beam {
            None => 4.0 * PI,
            Some(beam) => {
                let edge = (beam / 2.0).cos();
                if d[2] < edge {
                    return 0.0;
                }
                TAU * (1.0 - edge).max(1.0e-3)
            }
        };
    candela * dot(n, d).max(0.0) / square
}

/// The color light takes in a pane of glass.
fn tint(hit: &Hit<'_>) -> V {
    // The color of glass on the screen is far stronger than the tint light takes in it.
    let color = mix([1.0; 3], hit.color, 0.25 * hit.skin.opacity);
    mul(color, 1.0 - 0.15 * hit.skin.opacity)
}

/// What of the light a pane of glass lets through, by color.
fn through(hit: &Hit<'_>, d: V) -> V {
    let slope = dot(hit.n, d).abs().clamp(0.0, 1.0);
    let gloss = 0.04 + 0.96 * (1.0 - slope).powi(5);
    mul(tint(hit), (1.0 - 1.8 * gloss).max(0.0))
}

/// The place of `p` along and up a face with the normal `n`, as [`Cover::place`] reads it.
pub(crate) fn on_face(p: V, n: V) -> [f64; 2] {
    let level = n[0].hypot(n[1]);
    if level > 0.03 {
        let along = [-n[1] / level, n[0] / level, 0.0];
        [dot(p, along), dot(p, cross(n, along))]
    } else {
        [p[0], p[1]]
    }
}

impl Cover {
    /// The color of the picture at `at` on a face with the normal `n`.
    fn color(&self, at: V, n: V) -> V {
        let [x, y] = on_face(sub(at, self.origin), n);
        let [u, v] = self
            .place
            .map(|r| (r[0] * x + r[1] * y + r[2]).rem_euclid(1.0));
        let (w, h) = (self.pixels.width(), self.pixels.height());
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "within the picture"
        )]
        let pixel = |s: f64, n: u32| ((s * f64::from(n)) as u32).min(n.saturating_sub(1));
        let place = (u64::from(pixel(v, h)) * u64::from(w) + u64::from(pixel(u, w))) * 4;
        let found = usize::try_from(place)
            .ok()
            .and_then(|p| self.pixels.rgba().get(p..p + 3));
        match found {
            Some([r, g, b]) => [*r, *g, *b].map(|c| linear(f64::from(c) / 255.0)),
            _ => [0.5; 3],
        }
    }
}

/// One pixel before the exposure: its light without the color of the first face, and that face.
#[derive(Debug, Clone, Copy, Default)]
struct Pixel {
    light: V,
    /// How sure the light is: the variance of its mean.
    spread: f64,
    first: First,
}

/// The picture of `scene` from `view`, `width` by `height` pixels, as plain RGBA in sRGB.
///
/// # Errors
/// `base.cancelled` when `progress` was stopped, `ab.io.picture_invalid` for a picture without
/// pixels.
pub fn render(
    scene: &Scene,
    view: &View,
    (width, height): (u32, u32),
    paths: Paths,
    progress: &Progress,
) -> Result<Vec<u8>> {
    if width == 0 || height == 0 {
        return Err(Error::new(codes::PICTURE_INVALID));
    }
    let tracer = Tracer {
        scene,
        tree: Tree::new(&scene.mesh),
        panes: Panes::new(scene),
        heaven: Heaven::new(unit(scene.sun), &scene.air),
    };
    let rows: Vec<Mutex<Vec<Pixel>>> = (0..height).map(|_| Mutex::default()).collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|threads| {
        // One processor stays free for the window.
        let workers = std::thread::available_parallelism().map_or(2, usize::from);
        for _ in 0..workers.saturating_sub(1).max(1) {
            threads.spawn(|| {
                while !progress.stop.load(Ordering::Relaxed) {
                    let y = next.fetch_add(1, Ordering::Relaxed);
                    let Some((row, y)) = rows.get(y).zip(u32::try_from(y).ok()) else {
                        break;
                    };
                    let done = trace_row(&tracer, view, (width, height), y, paths);
                    if let Ok(mut row) = row.lock() {
                        *row = done;
                    }
                    progress.rows.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
    if progress.stop.load(Ordering::Relaxed) {
        return Err(Error::new(arc_base::error::codes::CANCELLED));
    }
    let pixels: Vec<Pixel> = rows
        .into_iter()
        .flat_map(|r| r.into_inner().unwrap_or_default())
        .collect();
    let smooth = smoothed(pixels, usize::try_from(width).unwrap_or(1));
    Ok(developed(&smooth))
}

fn trace_row(
    tracer: &Tracer<'_>,
    view: &View,
    (width, height): (u32, u32),
    y: u32,
    paths: Paths,
) -> Vec<Pixel> {
    let count = paths.0.max(1);
    let [forward, right, up] = view.axes;
    (0..width)
        .map(|x| {
            let pixel = u64::from(y) * u64::from(width) + u64::from(x);
            let mut out = Pixel::default();
            let mut squares = 0.0;
            for path in 0..count {
                let mut dice = Dice::new(pixel, path);
                let shift = |v: u32, roll: f64| 2.0 * (f64::from(v) + roll);
                let across = (shift(x, dice.roll()) - f64::from(width)) / f64::from(height);
                let down = 1.0 - shift(y, dice.roll()) / f64::from(height);
                let aside = add(mul(right, across * view.half), mul(up, down * view.half));
                let (from, d) = if view.around {
                    let part = |v: f64, of: u32| v / f64::from(of);
                    let x = part(
                        f64::midpoint(across * f64::from(height), f64::from(width)),
                        width,
                    );
                    (view.eye, all_around(forward, x, f64::midpoint(1.0, -down)))
                } else if view.perspective {
                    (view.eye, unit(add(forward, aside)))
                } else {
                    (add(view.eye, aside), forward)
                };
                // Without perspective the sky runs over the picture from the horizon up, as wide
                // as an eye would see it.
                let rise = 0.35 * (down + 1.0).clamp(0.0, 2.0);
                let behind = (!view.perspective && !view.around).then(|| {
                    let ahead = [-right[1], right[0], 0.0];
                    unit(add(add(ahead, mul(right, 0.7 * across)), [0.0, 0.0, rise]))
                });
                let (light, first) = tracer.path(from, d, behind, &mut dice);
                // Without the color of the face the filter keeps its texture sharp.
                let bare = [0, 1, 2].map(|k: usize| light[k] / first.color[k].max(0.02));
                let share = 1.0 / f64::from(count);
                out.light = add(out.light, mul(bare, share));
                squares += bright(bare).powi(2) * share;
                out.first.color = add(out.first.color, mul(first.color, share));
                out.first.n = add(out.first.n, mul(first.n, share));
                out.first.distance += first.distance * share;
                out.first.cover += first.cover * share;
            }
            out.spread = (squares - bright(out.light).powi(2)).max(0.0) / f64::from(count);
            out
        })
        .collect()
}

/// How the faces of a plain picture are lit.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Shading {
    /// The parts of the light that come from the sun and from everywhere; without them the light
    /// comes from the eye.
    pub sky: Option<[f64; 2]>,
    /// How dark the shadow of the sun is, 0 to 1; 0 casts none.
    pub shadow: f64,
}

/// The picture of `scene` without reflected light: each pixel follows one ray, given by its column
/// and row, and takes the color of the first face as `shading` lights it. RGBA in sRGB,
/// transparent where nothing is; what the section box cuts through is drawn solid.
pub(crate) fn shaded(
    scene: &Scene,
    shading: Shading,
    (width, height): (u32, u32),
    ray: impl Fn(u32, u32) -> (V, V) + Sync,
) -> Vec<u8> {
    let tracer = Tracer {
        scene,
        tree: Tree::new(&scene.mesh),
        panes: Panes {
            all: Vec::new(),
            area: None,
        },
        heaven: Heaven::new(unit(scene.sun), &scene.air),
    };
    let row = |y: u32| -> Vec<u8> {
        (0..width)
            .flat_map(|x| {
                let (from, d) = ray(x, y);
                tracer.plain(from, d, shading)
            })
            .collect()
    };
    let rows: Vec<Mutex<Vec<u8>>> = (0..height).map(|_| Mutex::default()).collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|threads| {
        for _ in 0..std::thread::available_parallelism().map_or(2, usize::from) {
            threads.spawn(|| {
                loop {
                    let y = next.fetch_add(1, Ordering::Relaxed);
                    let Some((slot, y)) = rows.get(y).zip(u32::try_from(y).ok()) else {
                        break;
                    };
                    let done = row(y);
                    if let Ok(mut slot) = slot.lock() {
                        *slot = done;
                    }
                }
            });
        }
    });
    rows.into_iter()
        .flat_map(|r| r.into_inner().unwrap_or_default())
        .collect()
}

/// The mean spread of the pixels at most `reach` rows and columns away.
fn blurred(pixels: &[Pixel], width: usize, reach: usize) -> Vec<f64> {
    let line = |values: &[f64], count: usize, step: usize, first: usize| -> Vec<f64> {
        (0..count)
            .map(|k| {
                let range = k.saturating_sub(reach)..(k + reach + 1).min(count);
                let n = range.len();
                #[allow(clippy::cast_precision_loss, reason = "a few pixels")]
                let mean = range
                    .filter_map(|j| values.get(first + j * step))
                    .sum::<f64>()
                    / n as f64;
                mean
            })
            .collect()
    };
    let height = pixels.len() / width.max(1);
    let spreads: Vec<f64> = pixels.iter().map(|p| p.spread).collect();
    let rows: Vec<f64> = (0..height)
        .flat_map(|y| line(&spreads, width, 1, y * width))
        .collect();
    let columns: Vec<Vec<f64>> = (0..width).map(|x| line(&rows, height, width, x)).collect();
    (0..height)
        .flat_map(|y| {
            columns
                .iter()
                .map(move |c| c.get(y).copied().unwrap_or(0.0))
        })
        .collect()
}

/// Takes the grain out of the light: each pixel becomes the mean of its neighbors on the same
/// face that are as bright as its own uncertainty allows, farther away in every pass.
fn smoothed(mut pixels: Vec<Pixel>, width: usize) -> Vec<Pixel> {
    const KERNEL: [f64; 3] = [0.375, 0.25, 0.0625];
    let height = pixels.len() / width.max(1);
    // A small picture is not smeared from one side to the other.
    let reach = |pass: &u32| *pass == 0 || (60_usize << pass) <= width.max(height);
    for pass in (0..SMOOTHINGS).take_while(reach) {
        // A pixel whose few paths all found the dark believes it is surely dark: how unsure the
        // light is, is asked of the neighborhood.
        let unsure = blurred(&pixels, width, if pass == 0 { 3 } else { 1 });
        let step = 1_isize << pass;
        let near = |x: usize, dx: isize, most: usize| {
            x.checked_add_signed(dx * step).filter(|v| *v < most)
        };
        let next: Vec<Pixel> = (0..pixels.len())
            .map(|i| {
                let Some(p) = pixels.get(i).copied() else {
                    return Pixel::default();
                };
                let (x, y) = (i % width, i / width);
                let spread = unsure.get(i).copied().unwrap_or(p.spread);
                let (own, room) = (
                    bright(p.light),
                    4.0 * spread.sqrt() + EVEN * bright(p.light) + 1.0e-9,
                );
                let (mut light, mut spread, mut all) = ([0.0; 3], 0.0, 0.0);
                for dy in -2..=2_isize {
                    for dx in -2..=2_isize {
                        let Some(q) = near(x, dx, width)
                            .zip(near(y, dy, height))
                            .and_then(|(x, y)| pixels.get(y * width + x))
                        else {
                            continue;
                        };
                        let kernel =
                            |d: isize| KERNEL.get(d.unsigned_abs()).copied().unwrap_or(0.0);
                        let turn = dot(p.first.n, q.first.n).max(0.0).powi(32);
                        let sky = p.first.distance > 1.0e5 && q.first.distance > 1.0e5;
                        let apart = (p.first.distance - q.first.distance).abs()
                            / (0.02 * p.first.distance * f64::from(1_u32 << pass) + 1.0e-6);
                        let differs = if pass == 0 {
                            0.0
                        } else {
                            (bright(q.light) - own).abs() / room
                        };
                        let weight = kernel(dx)
                            * kernel(dy)
                            * if sky { 1.0 } else { turn }
                            * (-apart - differs).exp();
                        light = add(light, mul(q.light, weight));
                        spread += q.spread * weight * weight;
                        all += weight;
                    }
                }
                if all <= 0.0 {
                    return p;
                }
                Pixel {
                    light: mul(light, 1.0 / all),
                    spread: spread / (all * all),
                    ..p
                }
            })
            .collect();
        pixels = next;
    }
    pixels
}

/// The light `v` as sRGB writes it, from 0 to 1.
fn curved(v: f64) -> f64 {
    if v <= 0.003_130_8 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

fn byte(v: f64) -> u8 {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to a byte"
    )]
    let byte = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    byte
}

/// The picture as a camera develops it: exposed for its middle brightness, with soft highlights.
fn developed(pixels: &[Pixel]) -> Vec<u8> {
    let colors: Vec<V> = pixels
        .iter()
        .map(|p| mul(by(p.light, p.first.color), 1.0 / p.first.cover.max(1.0e-3)))
        .collect();
    let count = pixels.iter().map(|p| p.first.cover).sum::<f64>().max(1.0);
    // What shows nothing of the model does not count.
    let mean = (colors
        .iter()
        .zip(pixels)
        .map(|(c, p)| p.first.cover * (bright(*c) + 1.0e-6).ln())
        .sum::<f64>()
        / count)
        .exp();
    // Night stays darker than day.
    let exposure = 0.2 / mean.max(2.0e-4) * (mean / 1.0).clamp(1.0e-3, 1.0).powf(0.08);
    colors
        .iter()
        .zip(pixels)
        .flat_map(|(c, p)| {
            let out = c.map(|v| {
                let v = v * exposure;
                // A curve with a short toe and a long shoulder.
                let v = (v * (2.51 * v + 0.03)) / (v * (2.43 * v + 0.59) + 0.14);
                let v = v.clamp(0.0, 1.0);
                byte(curved(v))
            });
            [out[0], out[1], out[2], byte(p.first.cover)]
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "test code")]
mod tests {
    use arc_base::Limits;
    use arc_base::math::Point3;

    use super::*;

    /// A room of 4 by 4 by 3 m without a front wall, lit through nothing but `lamps` and the sky.
    fn room(lamps: Vec<Lamp>, sun: V) -> Scene {
        let c = |x: f64, y: f64, z: f64| Point3::new(x, y, z);
        let (w, h) = (4.0, 3.0);
        let quads = [
            [
                c(0.0, 0.0, 0.0),
                c(w, 0.0, 0.0),
                c(w, w, 0.0),
                c(0.0, w, 0.0),
            ],
            [c(0.0, 0.0, h), c(0.0, w, h), c(w, w, h), c(w, 0.0, h)],
            [c(0.0, w, 0.0), c(w, w, 0.0), c(w, w, h), c(0.0, w, h)],
            [
                c(0.0, 0.0, 0.0),
                c(0.0, w, 0.0),
                c(0.0, w, h),
                c(0.0, 0.0, h),
            ],
            [c(w, 0.0, 0.0), c(w, 0.0, h), c(w, w, h), c(w, w, 0.0)],
        ];
        let positions = quads.iter().flatten().copied().collect();
        let triangles = (0..5_u32)
            .flat_map(|q| [[4 * q, 4 * q + 1, 4 * q + 2], [4 * q, 4 * q + 2, 4 * q + 3]])
            .collect();
        let skin = |color| Skin {
            color,
            opacity: 1.0,
            cover: None,
            lamp: false,
            surface: None,
        };
        Scene {
            mesh: TriMesh::new(positions, triangles, &Limits::DEFAULT).unwrap(),
            skins: vec![skin([0.7; 3]), skin([0.7, 0.05, 0.05])],
            // The wall on the left is red.
            skin_of: vec![0, 0, 0, 0, 0, 0, 1, 1, 0, 0],
            lamps,
            sun,
            section: None,
            sky: true,
            air: Air::default(),
        }
    }

    #[test]
    fn a_picture_all_around_has_the_way_ahead_in_the_middle() {
        let close = |a: V, b: V| (0..3).all(|k| (a[k] - b[k]).abs() < 1.0e-9);
        let ahead = [0.0, 1.0, 0.0];
        assert!(close(all_around(ahead, 0.5, 0.5), ahead));
        // To the right of north is east.
        assert!(close(all_around(ahead, 0.75, 0.5), [1.0, 0.0, 0.0]));
        assert!(close(all_around(ahead, 0.5, 0.0), [0.0, 0.0, 1.0]));
    }

    const FRONT: View = View {
        around: false,
        eye: [2.0, -3.5, 1.5],
        axes: [[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
        half: 0.6,
        perspective: true,
    };

    #[test]
    fn a_photograph_takes_the_shadow_of_the_model_and_shows_beside_it() {
        // The sun is behind the room, low enough for its back wall.
        let scene = room(Vec::new(), [0.0, 1.0, 0.5]);
        let photograph = Photograph {
            width: 9,
            height: 9,
            rgba: [200, 200, 200, 255].repeat(81),
        };
        let mut drawn = vec![0; 81 * 4];
        drawn[40 * 4..41 * 4].copy_from_slice(&[255, 0, 0, 255]);
        let made = photograph.behind(&drawn, &scene, &FRONT, 0.0);
        let red = |x: usize, y: usize| made[(y * 9 + x) * 4];
        assert_eq!(made[40 * 4..41 * 4], [255, 0, 0, 255]);
        assert!(red(4, 0).abs_diff(200) < 2, "the sky stays: {}", red(4, 0));
        assert!(
            red(4, 8) < 160,
            "the ground is in the shadow: {}",
            red(4, 8)
        );

        // Read from a file it is no longer than asked, and what is no picture is refused.
        let folder = std::env::temp_dir().join(format!("ab-photograph-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("a.png");
        image::save_buffer(&path, &photograph.rgba, 9, 9, image::ColorType::Rgba8).unwrap();
        assert_eq!(Photograph::read(&path, 100).unwrap(), photograph);
        assert_eq!(Photograph::read(&path, 3).unwrap().width, 3);
        std::fs::write(&path, b"no picture").unwrap();
        assert!(Photograph::read(&path, 100).is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    fn picture(scene: &Scene) -> Vec<u8> {
        render(scene, &FRONT, (40, 40), Paths(32), &Progress::default()).unwrap()
    }

    fn at(rgba: &[u8], x: usize, y: usize) -> [i32; 3] {
        let p = (y * 40 + x) * 4;
        [0, 1, 2].map(|k| i32::from(rgba[p + k]))
    }

    #[test]
    fn light_comes_from_lamps_and_bounces_with_the_color_of_a_wall() {
        let lamp = Lamp {
            at: [2.0, 2.0, 2.9],
            flux: 3000.0,
            kelvin: 4000.0,
            beam: Some(2.0),
            spread: None,
        };
        let lit = picture(&room(vec![lamp.clone()], [0.0, 0.0, -1.0]));
        // The floor under the lamp is brighter than the ceiling, which the beam does not reach.
        let (floor, ceiling) = (at(&lit, 20, 32), at(&lit, 20, 8));
        assert!(floor[1] > ceiling[1] + 20, "{floor:?} {ceiling:?}");
        // The floor beside the red wall is redder than beside the other one.
        let red = |p: [i32; 3]| p[0] - p[1];
        let (near, far) = (at(&lit, 9, 32), at(&lit, 31, 32));
        assert!(red(near) > red(far) + 3, "{near:?} {far:?}");
        // Equal scenes give equal pictures, whatever thread drew a row.
        let again = picture(&room(vec![lamp], [0.0, 0.0, -1.0]));
        assert_eq!(lit, again);
    }

    #[test]
    fn the_sun_throws_a_shadow_and_the_section_takes_the_roof_away() {
        // From behind the camera, high: the roof keeps it from the back of the floor.
        let mut scene = room(Vec::new(), [0.0, -0.5, 0.866]);
        let shaded = picture(&scene);
        let (front, back) = (at(&shaded, 20, 36), at(&shaded, 20, 27));
        assert!(front[1] > back[1] + 30, "{front:?} {back:?}");
        scene.section = Some([[-1.0, -1.0, -1.0], [5.0, 5.0, 2.8]]);
        let open = picture(&scene);
        assert!(at(&open, 20, 27)[1] > back[1] + 30);
    }

    #[test]
    fn daylight_through_clear_glass_is_that_of_an_open_side() {
        let light = |scene: &Scene| {
            let tracer = Tracer {
                scene,
                tree: Tree::new(&scene.mesh),
                panes: Panes::new(scene),
                heaven: Heaven::new(unit(scene.sun), &scene.air),
            };
            let rows = (0..16).flat_map(|y| trace_row(&tracer, &FRONT, (16, 16), y, Paths(400)));
            rows.map(|p| bright(p.light)).sum::<f64>()
        };
        // The sun is behind the room: only the sky lights it.
        let open = room(Vec::new(), [0.0, 0.8, 0.6]);
        let mut glazed = open.clone();
        let mut positions = open.mesh.positions().to_vec();
        let mut triangles = open.mesh.triangles().to_vec();
        for (x, z) in [(0.0, 0.0), (4.0, 0.0), (4.0, 3.0), (0.0, 3.0)] {
            positions.push(Point3::new(x, 0.0, z));
        }
        triangles.extend([[20, 21, 22], [20, 22, 23]]);
        glazed.mesh = TriMesh::new(positions, triangles, &Limits::DEFAULT).unwrap();
        glazed.skin_of.extend([2, 2]);
        glazed.skins.push(Skin {
            color: [1.0; 3],
            opacity: 0.0,
            cover: None,
            lamp: false,
            surface: None,
        });
        let share = light(&glazed) / light(&open);
        // Counted twice, the light of the sky would nearly double.
        assert!((0.9..1.05).contains(&share), "{share}");
    }

    #[test]
    fn a_picture_of_the_sky_lights_the_model() {
        let mut scene = room(Vec::new(), [0.0, -0.5, 0.866]);
        // A green sky of one color colors the floor too.
        let file = std::env::temp_dir().join(format!("archbuilder-sky-{}.png", std::process::id()));
        let green = image::RgbImage::from_pixel(64, 32, image::Rgb([40, 200, 40]));
        green.save(&file).unwrap();
        scene.air.picture = Some(Arc::new(Backdrop::read(&file).unwrap()));
        std::fs::remove_file(&file).unwrap();
        let floor = at(&picture(&scene), 20, 36);
        assert!(floor[1] > floor[0] + 40, "{floor:?}");
        assert!(Backdrop::read(&file).is_err());
    }

    /// The mean light of many paths along one ray.
    fn seen(scene: &Scene, from: V, to: V) -> V {
        let tracer = Tracer {
            scene,
            tree: Tree::new(&scene.mesh),
            panes: Panes::new(scene),
            heaven: Heaven::new(unit(scene.sun), &scene.air),
        };
        (0..4000).fold([0.0; 3], |sum, path| {
            let (light, _) = tracer.path(from, unit(sub(to, from)), None, &mut Dice::new(1, path));
            add(sum, mul(light, 1.0 / 4000.0))
        })
    }

    fn surface(roughness: f64, metallic: f64) -> Option<Surface> {
        Some(Surface {
            roughness,
            metallic,
            emission: 0.0,
        })
    }

    #[test]
    fn a_smooth_metal_mirrors_a_bright_patch_where_plaster_does_not() {
        // Night, and a glowing back wall; the eye looks down at the floor in front of it.
        let mut scene = room(Vec::new(), [0.0, 0.0, -1.0]);
        let mut glowing = scene.skins[0].clone();
        glowing.surface = Some(Surface {
            roughness: 1.0,
            metallic: 0.0,
            emission: 1.0,
        });
        scene.skins.push(glowing);
        scene.skin_of[4..6].fill(2);
        let floor = |scene: &mut Scene, skin| {
            scene.skins.push(scene.skins[0].clone());
            let own = scene.skins.len() - 1;
            scene.skins[own].surface = skin;
            scene.skin_of[0..2].fill(u32::try_from(own).unwrap());
            bright(seen(scene, [2.0, 0.5, 1.5], [2.0, 2.5, 0.0]))
        };
        let metal = floor(&mut scene, surface(0.05, 1.0));
        let plaster = floor(&mut scene, surface(0.9, 0.0));
        assert!(metal > 2.0 * plaster, "{metal} {plaster}");
    }

    #[test]
    fn a_rough_metal_is_brighter_in_the_sun_than_in_its_shade() {
        let mut scene = room(Vec::new(), [0.0, -0.5, 0.866]);
        scene.skins[0].surface = surface(0.5, 1.0);
        let look = |scene: &Scene| bright(seen(scene, [2.0, -2.0, 2.5], [2.0, 0.5, 0.0]));
        // The floor by the open front, with the sun over the eye and then behind the back wall.
        let lit = look(&scene);
        scene.sun = [0.0, 0.894, 0.447];
        let shade = look(&scene);
        assert!(lit > 1.3 * shade, "{lit} {shade}");
    }

    #[test]
    fn a_white_face_in_even_light_gives_back_no_more_than_it_gets() {
        let c = Point3::new;
        let floor = [
            c(-9.0, -9.0, 0.0),
            c(9.0, -9.0, 0.0),
            c(9.0, 9.0, 0.0),
            c(-9.0, 9.0, 0.0),
        ];
        let mut scene = room(Vec::new(), [0.0, 0.0, -1.0]);
        scene.mesh =
            TriMesh::new(floor.to_vec(), vec![[0, 1, 2], [0, 2, 3]], &Limits::DEFAULT).unwrap();
        scene.skin_of = vec![0, 0];
        scene.skins[0].color = [1.0; 3];
        let file = std::env::temp_dir().join(format!("ab-furnace-{}.png", std::process::id()));
        let even = image::RgbImage::from_pixel(64, 32, image::Rgb([180, 180, 180]));
        even.save(&file).unwrap();
        scene.air.picture = Some(Arc::new(Backdrop::read(&file).unwrap()));
        std::fs::remove_file(&file).unwrap();
        let sky = bright(Heaven::new(unit(scene.sun), &scene.air).from([0.0, 0.0, 1.0]));
        for (roughness, metallic) in [(0.05, 0.0), (0.9, 0.0), (0.05, 1.0), (0.9, 1.0)] {
            scene.skins[0].surface = surface(roughness, metallic);
            // Looked at from above and at a flat angle.
            for to in [[0.1, 0.0, 0.0], [5.0, 0.0, 0.0]] {
                let back = bright(seen(&scene, [0.0, 0.0, 1.0], to)) / sky;
                assert!(
                    (0.3..1.02).contains(&back),
                    "{roughness} {metallic} {to:?} {back}"
                );
            }
        }
    }

    #[test]
    fn a_picture_without_sky_is_transparent_beside_the_model_and_a_stop_ends_it() {
        let mut scene = room(Vec::new(), [0.0, -0.5, 0.866]);
        scene.sky = false;
        let rgba = picture(&scene);
        assert_eq!(rgba[3], 0);
        assert_eq!(rgba[(20 * 40 + 20) * 4 + 3], 255);
        let progress = Progress::default();
        progress.stop.store(true, Ordering::Relaxed);
        assert!(render(&scene, &FRONT, (40, 40), Paths(1), &progress).is_err());
    }
}
