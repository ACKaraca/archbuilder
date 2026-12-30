//! Arcades: a row of columns with arches between them, straight or along a part of a circle, and a
//! flat roof behind it for a portico.
//! Its width runs along x, its front lies at y = 0 and it is built in meters.

use serde::{Deserialize, Serialize};

use crate::bend::Bend;

/// The lengths between the middles of the outer columns.
pub const LENGTH_RANGE: (f64, f64) = (1.0, 200.0);
/// The most arches.
pub const MOST_BAYS: usize = 40;
/// The widths of the columns.
pub const SIZE_RANGE: (f64, f64) = (0.12, 2.0);
/// The heights at which the arches begin.
pub const SPRING_RANGE: (f64, f64) = (0.5, 12.0);
/// The masonry over the tops of the arches.
pub const CROWN_RANGE: (f64, f64) = (0.05, 4.0);
/// The depths of the roof behind it.
pub const COVER_RANGE: (f64, f64) = (0.0, 12.0);
/// The thickness of the roof.
pub const SLAB: f64 = 0.15;
/// The pieces a half of an arch is drawn with.
const STEPS: u32 = 12;
/// The sides of a round column.
const SIDES: u32 = 24;
/// The least clear width of an arch.
const LEAST: f64 = 0.3;

type P = [f64; 2];

/// How the arches are formed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Arch {
    /// A half circle.
    #[default]
    Round,
    /// A flat part of a circle.
    Segment,
    /// Two parts of a circle that meet in a point.
    Pointed,
    /// A straight beam.
    Flat,
}

/// An arcade, lengths in meters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arcade {
    /// Between the middles of the outer columns.
    pub length: f64,
    /// The arches.
    pub bays: usize,
    /// How the arches are formed.
    pub arch: Arch,
    /// Whether the columns are round, with a base and a capital.
    pub round: bool,
    /// The width of the columns, which is the depth of the arches.
    pub size: f64,
    /// The height at which the arches begin.
    pub spring: f64,
    /// The masonry over the tops of the arches.
    pub crown: f64,
    /// The depth of the roof behind it; 0 for none.
    pub cover: f64,
    /// The radius of the circle the middles of the columns lie on, whose own middle is before the
    /// arcade, or behind it when negative; 0 for a straight one.
    #[serde(default)]
    pub curve: f64,
}

impl Default for Arcade {
    fn default() -> Self {
        Self {
            length: 9.0,
            bays: 3,
            arch: Arch::Round,
            round: true,
            size: 0.4,
            spring: 2.2,
            crown: 0.4,
            cover: 0.0,
            curve: 0.0,
        }
    }
}

/// What a body belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// A column with its base and its capital.
    Column,
    /// The masonry with the arches.
    Wall,
    /// The roof.
    Roof,
}

/// A body: an outline moved along a line.
#[derive(Debug, Clone, PartialEq)]
pub struct Body {
    /// What it belongs to.
    pub part: Part,
    /// `None` for an outline that lies flat, as x and y, and rises; else it stands, as the way
    /// along the direction from the point, and z, and goes back to the left of it.
    pub stands: Option<(P, P)>,
    /// The outline.
    pub outline: Vec<P>,
    /// From where to where it goes.
    pub span: P,
}

impl Arcade {
    /// Between the middles of two columns.
    #[must_use]
    pub fn bay(&self) -> f64 {
        #[allow(clippy::cast_precision_loss, reason = "at most forty")]
        let bays = self.bays.max(1) as f64;
        if self.curve == 0.0 {
            return self.length / bays;
        }
        let half = (self.length / 2.0 / self.curve.abs()).min(1.0).asin();
        2.0 * self.curve.abs() * (half / bays).sin()
    }

    /// The line of the middles of the columns; `None` when the radius is too small.
    fn line(&self) -> Option<Bend> {
        let s = self.size / 2.0;
        Bend::new([s, s], [s + self.length, s], self.curve)
    }

    /// The clear width of an arch.
    #[must_use]
    pub fn clear(&self) -> f64 {
        self.bay() - self.size
    }

    /// How high an arch rises.
    #[must_use]
    pub fn rise(&self) -> f64 {
        self.clear()
            * match self.arch {
                Arch::Round => 0.5,
                Arch::Segment => 0.2,
                Arch::Pointed => 0.75_f64.sqrt(),
                Arch::Flat => 0.0,
            }
    }

    /// Its height without the roof.
    #[must_use]
    pub fn height(&self) -> f64 {
        self.spring + self.rise() + self.crown
    }

    /// Its width and its depth, of a straight one of its length.
    #[must_use]
    pub fn plan(&self) -> P {
        [self.length + self.size, self.size + self.cover]
    }

    /// Whether it can be built.
    #[must_use]
    pub fn valid(&self) -> bool {
        let within = |v: f64, r: (f64, f64)| (r.0..=r.1).contains(&v);
        within(self.length, LENGTH_RANGE)
            && (1..=MOST_BAYS).contains(&self.bays)
            && within(self.size, SIZE_RANGE)
            && within(self.spring, SPRING_RANGE)
            && within(self.crown, CROWN_RANGE)
            && within(self.cover, COVER_RANGE)
            && self.clear() >= LEAST
            && self.line().is_some()
            // Something is left of the circle inside the arcade.
            && (self.curve == 0.0
                || self.curve.abs() - self.size / 2.0 - if self.curve < 0.0 { self.cover } else { 0.0 }
                    >= LEAST)
    }

    /// The under side of an arch over `clear`, from its left end to its right one.
    fn arch_line(&self) -> Vec<P> {
        let (c, rise) = (self.clear(), self.rise());
        // The middle and the radius of the circle its left half is a part of.
        let (middle, down, radius) = match self.arch {
            Arch::Round => (c / 2.0, 0.0, c / 2.0),
            Arch::Segment => {
                let radius = (c * c / 4.0 + rise * rise) / (2.0 * rise);
                (c / 2.0, radius - rise, radius)
            }
            Arch::Pointed => (c, 0.0, c),
            Arch::Flat => return vec![[0.0, 0.0], [c, 0.0]],
        };
        let from = down.atan2(-middle);
        let to = (down + rise).atan2(c / 2.0 - middle);
        let half: Vec<P> = (0..=STEPS)
            .map(|k| {
                let t = from + (to - from) * f64::from(k) / f64::from(STEPS);
                [middle + radius * t.cos(), radius * t.sin() - down]
            })
            .collect();
        let other = half.iter().rev().skip(1).map(|p| [c - p[0], p[1]]);
        half.iter().copied().chain(other).collect()
    }

    /// Its bodies.
    #[must_use]
    pub fn bodies(&self) -> Vec<Body> {
        let (s, spring, top) = (self.size, self.spring, self.height());
        let mut out = Vec::new();
        let Some(line) = self.line() else {
            return out;
        };
        let mut flat = |part, outline, span| {
            out.push(Body {
                part,
                stands: None,
                outline,
                span,
            });
        };
        #[allow(clippy::cast_precision_loss, reason = "at most forty")]
        let middles: Vec<(P, P)> = (0..=self.bays)
            .map(|k| line.at(line.length() * k as f64 / self.bays.max(1) as f64))
            .collect();
        for (m, a) in &middles {
            let h = s / 2.0;
            let whole: Vec<P> = [[-h, -h], [h, -h], [h, h], [-h, h]]
                .map(|[x, y]| [m[0] + a[0] * x - a[1] * y, m[1] + a[1] * x + a[0] * y])
                .to_vec();
            if self.round {
                let foot = (s * 0.4).min(spring * 0.2);
                let r = s * 0.42;
                let ring = (0..SIDES).map(|k| {
                    let t = std::f64::consts::TAU * f64::from(k) / f64::from(SIDES);
                    [m[0] + r * t.cos(), m[1] + r * t.sin()]
                });
                flat(Part::Column, whole.clone(), [0.0, foot]);
                flat(Part::Column, ring.collect(), [foot, spring - foot]);
                flat(Part::Column, whole, [spring - foot, spring]);
            } else {
                flat(Part::Column, whole, [0.0, spring]);
            }
        }
        if self.cover > 0.0 {
            let (from, to) = (-s / 2.0, line.length() + s / 2.0);
            let mut outline = line.way(from, to, -s / 2.0);
            outline.extend(line.way(to, from, s / 2.0 + self.cover));
            flat(Part::Roof, outline, [top, top + SLAB]);
        }
        let last = self.bays.saturating_sub(1);
        let bay = self.bay();
        for (k, pair) in middles.windows(2).enumerate() {
            let (m, n) = (pair[0].0, pair[1].0);
            let a = [(n[0] - m[0]) / bay, (n[1] - m[1]) / bay];
            // The outer arches reach to the ends of the outer columns, the others until their
            // outer edges meet over a column.
            let turn = a[0] * pair[0].1[0] + a[1] * pair[0].1[1];
            let meet = s / 2.0 * (1.0 - turn * turn).max(0.0).sqrt() / turn.max(0.1);
            let left = if k == 0 { -s / 2.0 } else { -meet };
            let right = bay + if k == last { s / 2.0 } else { meet };
            let mut outline = vec![[left, spring]];
            let arch = self.arch_line().into_iter();
            outline.extend(arch.map(|p| [s / 2.0 + p[0], spring + p[1]]));
            outline.extend([[right, spring], [right, top], [left, top]]);
            // It begins at the front.
            let foot = [m[0] + a[1] * s / 2.0, m[1] - a[0] * s / 2.0];
            out.push(Body {
                part: Part::Wall,
                stands: Some((foot, a)),
                outline,
                span: [0.0, s],
            });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arches_rise_between_the_columns() {
        for arch in [Arch::Round, Arch::Segment, Arch::Pointed, Arch::Flat] {
            let a = Arcade {
                arch,
                cover: 3.0,
                ..Arcade::default()
            };
            assert!(a.valid());
            let curve = a.arch_line();
            let near = |p: P, q: P| {
                assert!(
                    (p[0] - q[0]).abs() < 1.0e-9 && (p[1] - q[1]).abs() < 1.0e-9,
                    "{p:?}"
                );
            };
            near(curve[0], [0.0, 0.0]);
            near(curve[curve.len() - 1], [a.clear(), 0.0]);
            let peak = curve.iter().map(|p| p[1]).fold(0.0, f64::max);
            assert!((peak - a.rise()).abs() < 1.0e-9);
            assert!(curve.windows(2).all(|w| w[0][0] < w[1][0]));
            let bodies = a.bodies();
            let count = |part| bodies.iter().filter(|b| b.part == part).count();
            assert_eq!(
                (count(Part::Column), count(Part::Wall), count(Part::Roof)),
                (12, 3, 1)
            );
        }
        let tight = Arcade {
            bays: 20,
            ..Arcade::default()
        };
        assert!(!tight.valid());
    }

    #[test]
    fn a_curved_arcade_keeps_its_ends() {
        for curve in [6.0, -6.0] {
            let a = Arcade {
                curve,
                bays: 6,
                cover: 2.0,
                ..Arcade::default()
            };
            assert!(a.valid());
            let bodies = a.bodies();
            // The first and the last column stand where those of a straight one do.
            let middle = |b: &Body| {
                let n = f64::from(u32::try_from(b.outline.len()).unwrap_or(1));
                [0, 1].map(|i| b.outline.iter().map(|p| p[i]).sum::<f64>() / n)
            };
            let columns: Vec<P> = bodies
                .iter()
                .filter(|b| b.part == Part::Column)
                .map(middle)
                .collect();
            let ends = [columns[0], columns[columns.len() - 1]];
            for (got, x) in ends.iter().zip([0.2, 9.2]) {
                assert!((got[0] - x).abs() < 1.0e-9 && (got[1] - 0.2).abs() < 1.0e-9);
            }
            // It bulges back with the middle of the circle before it, and forth otherwise.
            assert!((columns[9][1] - 0.2) * curve > 0.0);
            let walls = bodies.iter().filter(|b| b.stands.is_some()).count();
            assert_eq!(walls, 6);
        }
        let deep = Arcade {
            curve: -5.0,
            cover: 5.0,
            ..Arcade::default()
        };
        assert!(!deep.valid());
    }
}
