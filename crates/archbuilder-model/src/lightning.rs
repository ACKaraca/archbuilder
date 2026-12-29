//! Protection against lightning: whether a building needs it, how strong, and where the
//! conductors on its roof, the ones down its sides and the ring in the ground go.
//!
//! The need follows the simplified method of the strikes a year the building takes against those
//! it may take; the sizes of the mesh, the distances and the lengths in the ground are those of the
//! levels of IEC 62305-3. It is a help for the designer and not the risk assessment of
//! IEC 62305-2. Nothing is stored: conductors are runs a command makes.

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::landscape::rows_along;
use crate::site_region::{ground, height, inset};
use crate::{floor, layered, solar, spatial, topo};

type P = [f64; 2];
type P3 = [f64; 3];

/// The range of the strikes on a square kilometer in a year.
pub const STRIKES_RANGE: (f64, f64) = (0.1, 50.0);
/// The range of the resistivity of the ground, in ohm meters.
pub const SOIL_RANGE: (f64, f64) = (5.0, 5000.0);
/// How far the ring lies outside the building, in meters.
const RING_OUT: f64 = 1.0;
/// How deep it lies, in meters.
const RING_DEEP: f64 = 0.5;
/// How high an air terminal stands over the roof, in meters.
const TERMINAL: f64 = 1.0;
/// How long a rod in the ground is, in meters.
const ROD: f64 = 2.5;
/// The diameter of a rod in the ground, in meters.
const ROD_WIDE: f64 = 0.02;
/// The resistance to the ground that is asked for, in ohms.
pub const RESISTANCE: f64 = 10.0;
/// The most conductors of one layout.
const MOST: usize = 4000;

coded! {
    /// How strong the protection is; one is the strongest.
    Level {
        /// Catches 98 of 100 strikes.
        One = 1, "1";
        /// Catches 95.
        Two = 2, "2";
        /// Catches 90.
        #[default]
        Three = 3, "3";
        /// Catches 80.
        Four = 4, "4";
    }
}

impl Level {
    /// The part of the strikes it catches.
    #[must_use]
    pub const fn catches(self) -> f64 {
        match self {
            Self::One => 0.98,
            Self::Two => 0.95,
            Self::Three => 0.9,
            Self::Four => 0.8,
        }
    }

    /// The largest mesh on the roof, in meters.
    #[must_use]
    pub const fn mesh(self) -> f64 {
        match self {
            Self::One => 5.0,
            Self::Two => 10.0,
            Self::Three => 15.0,
            Self::Four => 20.0,
        }
    }

    /// The radius of the rolling sphere, in meters.
    #[must_use]
    pub const fn sphere(self) -> f64 {
        match self {
            Self::One => 20.0,
            Self::Two => 30.0,
            Self::Three => 45.0,
            Self::Four => 60.0,
        }
    }

    /// The distance between two conductors down the sides, in meters.
    #[must_use]
    pub const fn spacing(self) -> f64 {
        match self {
            Self::One | Self::Two => 10.0,
            Self::Three => 15.0,
            Self::Four => 20.0,
        }
    }

    /// The least mean radius of the ring in ground of the resistivity `soil`, in meters.
    #[must_use]
    pub fn reach(self, soil: f64) -> f64 {
        match self {
            Self::One => 5.0_f64.max(0.03 * soil - 10.0),
            Self::Two => 5.0_f64.max(0.02 * soil - 11.0),
            Self::Three | Self::Four => 5.0,
        }
    }

    /// The factor of the distance kept to metal inside.
    const fn apart(self) -> f64 {
        match self {
            Self::One => 0.08,
            Self::Two => 0.06,
            Self::Three | Self::Four => 0.04,
        }
    }
}

/// What the need goes by.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Site {
    /// The strikes on a square kilometer in a year.
    pub strikes: f64,
    /// What stands around: 0.25 among higher buildings, 0.5 among equal ones, 1 alone, 2 on a
    /// hilltop.
    pub around: f64,
    /// How the building and its roof burn: 0.5 metal, 1 usual, 2 wood or thatch.
    pub build: f64,
    /// What is inside: 0.5 little, 1 usual, 2 valuable or burns well, 3 irreplaceable.
    pub inside: f64,
    /// Who is inside: 0.5 nobody, 3 people as usual, 7 a crowd or people hard to bring out.
    pub people: f64,
    /// What a strike leads to: 1 nothing more, 5 a service must go on, 10 harm to the
    /// surroundings.
    pub after: f64,
}

impl Default for Site {
    fn default() -> Self {
        Self {
            strikes: 2.0,
            around: 0.5,
            build: 1.0,
            inside: 1.0,
            people: 3.0,
            after: 1.0,
        }
    }
}

/// Whether protection is needed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Need {
    /// The area strikes are drawn from, in square meters.
    pub area: f64,
    /// The strikes the building takes in a year.
    pub takes: f64,
    /// The strikes it may take in a year.
    pub may: f64,
    /// The part that has to be caught; zero when none has to.
    pub catch: f64,
    /// The level that catches them; `None` when no protection is needed. More than the strongest
    /// level catches asks for that one and further measures.
    pub level: Option<Level>,
}

/// A building from outside: the parts of its roof seen from above.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// Its roofs or open slabs.
    pub hosts: Vec<ObjectId>,
    /// The outline from above.
    pub outline: Vec<P>,
    /// The ground at its foot and its highest point, above the project's zero.
    pub foot: f64,
    /// See `foot`.
    pub top: f64,
    /// The faces of its roof: a ring and the height of each of its corners.
    faces: Vec<Vec<P3>>,
}

impl Shape {
    /// Its height, in meters.
    #[must_use]
    pub const fn high(&self) -> f64 {
        self.top - self.foot
    }

    /// What it needs at `site`.
    #[must_use]
    pub fn need(&self, site: &Site) -> Need {
        let reach = 3.0 * self.high();
        let edge = topo::measure(&closed(&self.outline)).length;
        let area =
            topo::area(&self.outline).abs() + edge * reach + std::f64::consts::PI * reach * reach;
        let takes = site.strikes * area * site.around * 1.0e-6;
        let may = 5.5e-3 / (site.build * site.inside * site.people * site.after).max(1.0e-9);
        let catch = (1.0 - may / takes.max(1.0e-12)).max(0.0);
        let level = (catch > 0.0).then(|| {
            // The weakest that is enough.
            [Level::Four, Level::Three, Level::Two]
                .into_iter()
                .find(|l| l.catches() >= catch)
                .unwrap_or(Level::One)
        });
        Need {
            area,
            takes,
            may,
            catch,
            level,
        }
    }
}

fn closed(ring: &[P]) -> Vec<P> {
    ring.iter().chain(ring.first()).copied().collect()
}

/// The buildings of the project by their roofs: roofs that touch are one.
#[must_use]
pub fn shapes(snapshot: &Snapshot) -> Vec<Shape> {
    let land = ground(snapshot);
    let lowest = spatial::buildings(snapshot)
        .iter()
        .filter_map(|b| {
            spatial::storeys(snapshot, b.id)
                .first()
                .map(|s| s.elevation())
        })
        .fold(f64::MAX, f64::min);
    let mut parts: Vec<(ObjectId, Vec<Vec<P3>>)> = Vec::new();
    for host in solar::hosts(snapshot) {
        let faces: Vec<Vec<P3>> = solar::faces(snapshot, host)
            .iter()
            .filter_map(|f| {
                let ring = f.loops.first()?;
                Some(
                    ring.iter()
                        .map(|p| [p[0], p[1], f.plane.z(*p)])
                        .collect::<Vec<P3>>(),
                )
            })
            .filter(|r| r.len() > 2)
            .collect();
        if !faces.is_empty() {
            parts.push((host, faces));
        }
    }
    let flat: Vec<Vec<P>> = (parts.iter())
        .flat_map(|(_, f)| f)
        .map(|r| r.iter().map(|p| [p[0], p[1]]).collect())
        .collect();
    layered::merged(flat.iter().map(Vec::as_slice))
        .into_iter()
        .filter(|outline| topo::area(outline).abs() > 1.0)
        .map(|outline| {
            let mut hosts = Vec::new();
            let mut faces = Vec::new();
            for (host, own) in &parts {
                let within = own.first().is_some_and(|f| {
                    let n = f.iter().map(|_| 1.0).sum::<f64>();
                    let at = [0, 1].map(|k: usize| f.iter().map(|p| p[k]).sum::<f64>() / n);
                    floor::inside(&outline, at)
                });
                if within {
                    hosts.push(*host);
                    faces.extend(own.iter().cloned());
                }
            }
            let foot = if land.is_empty() {
                if lowest < f64::MAX { lowest } else { 0.0 }
            } else {
                (outline.iter())
                    .map(|p| height(&land, *p))
                    .fold(f64::MAX, f64::min)
            };
            let top = (faces.iter().flatten()).map(|p| p[2]).fold(foot, f64::max);
            Shape {
                hosts,
                outline,
                foot,
                top,
                faces,
            }
        })
        .filter(|s| !s.faces.is_empty())
        .collect()
}

/// What a conductor is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    /// On the roof.
    Roof,
    /// An air terminal.
    Terminal,
    /// Down a side.
    Down,
    /// The ring in the ground.
    Ring,
    /// A rod in the ground.
    Rod,
}

/// The conductors of a building.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Layout {
    /// What each is for and its ends or corners, above the project's zero.
    pub parts: Vec<(Part, Vec<P3>)>,
    /// The resistance of the ring and the rods to the ground, in ohms.
    pub resistance: f64,
    /// The mean radius of the ring, in meters.
    pub radius: f64,
    /// The mean radius it should have.
    pub reach: f64,
    /// The distance to keep to metal inside at the height of the roof, in meters.
    pub apart: f64,
}

impl Layout {
    /// Whether the ring is large enough, or the rods make up for what it lacks: a rod for each
    /// conductor that goes down is half as long as the mean radius is short.
    #[must_use]
    pub fn reaches(&self) -> bool {
        self.radius + 2.0 * ROD >= self.reach
    }

    /// The length of the conductors for `part`, in meters.
    #[must_use]
    pub fn length(&self, part: Part) -> f64 {
        (self.parts.iter().filter(|p| p.0 == part))
            .flat_map(|p| p.1.windows(2))
            .map(|w| distance(w[0], w[1]))
            .sum()
    }

    /// How many conductors there are for `part`.
    #[must_use]
    pub fn count(&self, part: Part) -> usize {
        self.parts.iter().filter(|p| p.0 == part).count()
    }
}

fn distance(a: P3, b: P3) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1]).hypot(b[2] - a[2])
}

/// The height of the ring `face` over `p`, taken from three corners that span its plane.
fn plane_z(face: &[P3], p: P) -> Option<f64> {
    let a = face.first()?;
    let (b, c, det) = (face.iter().skip(1))
        .zip(face.iter().skip(2))
        .map(|(b, c)| {
            let det = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
            (b, c, det)
        })
        .max_by(|x, y| x.2.abs().total_cmp(&y.2.abs()))?;
    if det.abs() < 1.0e-9 {
        return None;
    }
    let d = [p[0] - a[0], p[1] - a[1]];
    let s = (d[0] * (c[1] - a[1]) - (c[0] - a[0]) * d[1]) / det;
    let t = ((b[0] - a[0]) * d[1] - d[0] * (b[1] - a[1])) / det;
    Some(a[2] + s * (b[2] - a[2]) + t * (c[2] - a[2]))
}

/// The highest face of `shape` at `p`, looked for a hand's breadth around it at its edge.
fn roof_z(shape: &Shape, p: P) -> f64 {
    (shape.faces.iter())
        .filter(|f| {
            let ring: Vec<P> = f.iter().map(|q| [q[0], q[1]]).collect();
            floor::inside(&ring, p)
                || (ring.iter().zip(ring.iter().cycle().skip(1)))
                    .any(|(a, b)| crate::pick::segment_distance(*a, *b, p) < 0.05)
        })
        .filter_map(|f| plane_z(f, p))
        .fold(f64::NEG_INFINITY, f64::max)
        .max(shape.foot)
}

/// The places of the conductors down the sides: even along the outline and at a corner where one
/// is near.
fn downs(outline: &[P], spacing: f64) -> Vec<P> {
    let line = closed(outline);
    let length = topo::measure(&line).length;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "cut to a small count"
    )]
    let count = (length / spacing - 1.0e-6).ceil().clamp(2.0, 1000.0) as u32;
    let step = length / f64::from(count);
    (0..count)
        .filter_map(|k| {
            let mut left = f64::from(k) * step;
            let (a, b, side) = line.windows(2).find_map(|w| {
                let side = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
                if left <= side {
                    return Some((w[0], w[1], side));
                }
                left -= side;
                None
            })?;
            let near = step / 4.0;
            Some(if left < near {
                a
            } else if side - left < near {
                b
            } else {
                let t = left / side;
                [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
            })
        })
        .collect()
}

/// Lays the conductors of `level` on `shape` in ground of the resistivity `soil`; `None` when it
/// takes too many. The mesh is measured in plan, and a conductor goes down at the edge of the roof.
#[must_use]
pub fn lay(snapshot: &Snapshot, shape: &Shape, level: Level, soil: f64) -> Option<Layout> {
    let mut out = Layout::default();
    let edge = topo::measure(&closed(&shape.outline)).length;
    if edge > 5000.0 || shape.faces.len() > 1000 {
        return None;
    }
    let mut seen: Vec<[P3; 2]> = Vec::new();
    let same = |a: P3, b: P3| distance(a, b) < 0.05;
    for face in &shape.faces {
        // Ridges, hips and eaves, each once.
        for (a, b) in face.iter().zip(face.iter().cycle().skip(1)) {
            let known = (seen.iter())
                .any(|[p, q]| (same(*p, *a) && same(*q, *b)) || (same(*p, *b) && same(*q, *a)));
            if !known && distance(*a, *b) > 0.1 {
                seen.push([*a, *b]);
                out.parts.push((Part::Roof, vec![*a, *b]));
            }
        }
        let ring: Vec<P> = face.iter().map(|p| [p[0], p[1]]).collect();
        let Some(u) = longest(&ring) else {
            continue;
        };
        for u in [u, [-u[1], u[0]]] {
            let across = ring.iter().map(|p| p[1] * u[0] - p[0] * u[1]);
            let (lo, hi) = across.fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(v), h.max(v)));
            let step = (hi - lo) / ((hi - lo) / level.mesh() - 1.0e-6).ceil().max(1.0);
            for [a, b] in rows_along(&ring, u, step, step) {
                if let (Some(za), Some(zb)) = (plane_z(face, a), plane_z(face, b))
                    && (b[0] - a[0]).hypot(b[1] - a[1]) > 0.3
                {
                    let ends = vec![[a[0], a[1], za], [b[0], b[1], zb]];
                    out.parts.push((Part::Roof, ends));
                }
            }
        }
        if out.parts.len() > MOST {
            return None;
        }
    }
    terminals(shape, &mut out);
    earth(snapshot, shape, level, soil, &mut out)?;
    Some(out)
}

/// The direction of the longest side of `ring`.
fn longest(ring: &[P]) -> Option<P> {
    (ring.iter().zip(ring.iter().cycle().skip(1)))
        .map(|(a, b)| [b[0] - a[0], b[1] - a[1]])
        .max_by(|a, b| a[0].hypot(a[1]).total_cmp(&b[0].hypot(b[1])))
        .map(|d| {
            let l = d[0].hypot(d[1]).max(1.0e-9);
            [d[0] / l, d[1] / l]
        })
}

/// Air terminals at the corners of the outline and at the ends of ridges.
fn terminals(shape: &Shape, out: &mut Layout) {
    let mut feet: Vec<P3> = Vec::new();
    for p in shape.faces.iter().flatten() {
        let corner = (shape.outline.iter()).any(|q| (q[0] - p[0]).hypot(q[1] - p[1]) < 0.05);
        let ridge = shape.top - p[2] < 0.05;
        if (corner || ridge) && !feet.iter().any(|q| distance(*q, *p) < 0.5) {
            feet.push(*p);
        }
    }
    for f in feet.into_iter().take(200) {
        let head = [f[0], f[1], f[2] + TERMINAL];
        out.parts.push((Part::Terminal, vec![f, head]));
    }
}

/// The conductors down the sides, the ring and the rods.
fn earth(
    snapshot: &Snapshot,
    shape: &Shape,
    level: Level,
    soil: f64,
    out: &mut Layout,
) -> Option<()> {
    let land = ground(snapshot);
    let foot = |p: P| {
        if land.is_empty() {
            shape.foot
        } else {
            height(&land, p)
        }
    };
    let ring = inset(&shape.outline, &[-RING_OUT])
        .filter(|r| r.len() > 2)
        .unwrap_or_else(|| shape.outline.clone());
    let places = downs(&shape.outline, level.spacing());
    let near = |p: P| {
        (ring.iter().zip(ring.iter().cycle().skip(1)))
            .map(|(a, b)| {
                let d = [b[0] - a[0], b[1] - a[1]];
                let l = (d[0] * d[0] + d[1] * d[1]).max(1.0e-12);
                let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l).clamp(0.0, 1.0);
                [a[0] + d[0] * t, a[1] + d[1] * t]
            })
            .min_by(|a, b| {
                let of = |q: &P| (q[0] - p[0]).hypot(q[1] - p[1]);
                of(a).total_cmp(&of(b))
            })
            .unwrap_or(p)
    };
    let mut rods = Vec::new();
    for p in &places {
        let low = near(*p);
        let z = foot(*p) - RING_DEEP;
        let end = [low[0], low[1], foot(low) - RING_DEEP];
        out.parts.push((
            Part::Down,
            vec![[p[0], p[1], roof_z(shape, *p)], [p[0], p[1], z], end],
        ));
        rods.push((Part::Rod, vec![end, [end[0], end[1], end[2] - ROD]]));
    }
    let around: Vec<P3> = (closed(&ring).iter())
        .map(|p| [p[0], p[1], foot(*p) - RING_DEEP])
        .collect();
    out.parts.push((Part::Ring, around));
    out.parts.append(&mut rods);
    let area = topo::area(&ring).abs();
    // A ring of the same area; a rod; rods near each other help each other less.
    let of_ring = 2.0 * soil / (3.0 * 1.13 * area.sqrt()).max(1.0e-9);
    let of_rod = soil / (std::f64::consts::TAU * ROD) * ((8.0 * ROD / ROD_WIDE).ln() - 1.0);
    let count = places.iter().map(|_| 1.0).sum::<f64>();
    out.resistance = 1.0 / (1.0 / of_ring + 0.6 * count / of_rod);
    out.radius = (area / std::f64::consts::PI).sqrt();
    out.reach = level.reach(soil);
    let share = match places.len() {
        0 | 1 => 1.0,
        2 => 0.66,
        _ => 0.44,
    };
    out.apart = level.apart() * share * shape.high();
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block() -> Shape {
        let outline = vec![[0.0, 0.0], [20.0, 0.0], [20.0, 12.0], [0.0, 12.0]];
        Shape {
            hosts: Vec::new(),
            faces: vec![outline.iter().map(|p| [p[0], p[1], 15.0]).collect()],
            outline,
            foot: 0.0,
            top: 15.0,
        }
    }

    #[test]
    fn a_block_of_flats_needs_the_level_that_catches_its_strikes() {
        let need = block().need(&Site::default());
        // 240 + 64 * 45 + pi * 45².
        assert!((need.area - 9481.7).abs() < 0.1, "{need:?}");
        assert!((need.takes - 0.009_48).abs() < 1.0e-5);
        assert!((need.may - 5.5e-3 / 3.0).abs() < 1.0e-9);
        assert_eq!(need.level, Some(Level::Three));
        let low = Site {
            strikes: 0.2,
            people: 0.5,
            ..Site::default()
        };
        assert_eq!(block().need(&low).level, None);
    }

    #[test]
    fn conductors_go_down_evenly_and_at_the_corners() {
        let places = downs(&block().outline, 15.0);
        assert_eq!(places.len(), 5);
        assert_eq!(places[0], [0.0, 0.0]);
        for p in &places {
            assert!((roof_z(&block(), *p) - 15.0).abs() < 1.0e-9);
        }
    }
}
