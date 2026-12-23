//! Integer geometry in millimetres, and the repeatable random numbers of the planner.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Millimetres. Plan edges compare exactly.
pub type Mm = i64;

/// An axis-aligned rectangle with `x0 < x1` and `y0 < y1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Rect {
    /// West edge.
    pub x0: Mm,
    /// South edge.
    pub y0: Mm,
    /// East edge.
    pub x1: Mm,
    /// North edge.
    pub y1: Mm,
}

impl Rect {
    /// The rectangle between two corners, in any order.
    #[must_use]
    pub fn new(xa: Mm, ya: Mm, xb: Mm, yb: Mm) -> Self {
        Self {
            x0: xa.min(xb),
            y0: ya.min(yb),
            x1: xa.max(xb),
            y1: ya.max(yb),
        }
    }

    /// The size along x.
    #[must_use]
    pub fn width(&self) -> Mm {
        self.x1 - self.x0
    }

    /// The size along y.
    #[must_use]
    pub fn depth(&self) -> Mm {
        self.y1 - self.y0
    }

    /// The area in square millimetres.
    #[must_use]
    pub fn area(&self) -> Mm {
        self.width() * self.depth()
    }

    /// The middle, rounded down to a millimetre.
    #[must_use]
    pub fn center(&self) -> [Mm; 2] {
        [self.x0 + self.width() / 2, self.y0 + self.depth() / 2]
    }

    /// Whether the interiors of two rectangles meet.
    #[must_use]
    pub fn overlaps(&self, other: &Self) -> bool {
        self.x0 < other.x1 && other.x0 < self.x1 && self.y0 < other.y1 && other.y0 < self.y1
    }

    /// Whether `point` is inside or on the edge.
    #[must_use]
    pub fn contains(&self, point: [Mm; 2]) -> bool {
        (self.x0..=self.x1).contains(&point[0]) && (self.y0..=self.y1).contains(&point[1])
    }

    /// The rectangle made smaller by `by` on every side; `None` when nothing is left.
    #[must_use]
    pub fn inset(&self, by: Mm) -> Option<Self> {
        let r = Self {
            x0: self.x0 + by,
            y0: self.y0 + by,
            x1: self.x1 - by,
            y1: self.y1 - by,
        };
        (r.x0 < r.x1 && r.y0 < r.y1).then_some(r)
    }

    /// The edge the two rectangles share, as the side of `self` and the common interval.
    #[must_use]
    pub fn shared_edge(&self, other: &Self) -> Option<(Side, Mm, Mm)> {
        let ys = (self.y0.max(other.y0), self.y1.min(other.y1));
        let xs = (self.x0.max(other.x0), self.x1.min(other.x1));
        if ys.0 < ys.1 && self.x1 == other.x0 {
            Some((Side::East, ys.0, ys.1))
        } else if ys.0 < ys.1 && self.x0 == other.x1 {
            Some((Side::West, ys.0, ys.1))
        } else if xs.0 < xs.1 && self.y1 == other.y0 {
            Some((Side::North, xs.0, xs.1))
        } else if xs.0 < xs.1 && self.y0 == other.y1 {
            Some((Side::South, xs.0, xs.1))
        } else {
            None
        }
    }

    /// The fixed coordinate and the interval of one side.
    #[must_use]
    pub fn side(&self, side: Side) -> (Mm, Mm, Mm) {
        match side {
            Side::West => (self.x0, self.y0, self.y1),
            Side::East => (self.x1, self.y0, self.y1),
            Side::South => (self.y0, self.x0, self.x1),
            Side::North => (self.y1, self.x0, self.x1),
        }
    }
}

/// A side of a rectangle.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// Toward smaller x.
    West,
    /// Toward larger y.
    North,
    /// Toward larger x.
    East,
    /// Toward smaller y.
    South,
}

impl Side {
    /// The four sides.
    pub const ALL: [Self; 4] = [Self::West, Self::North, Self::East, Self::South];

    /// Whether a wall on this side runs along y.
    #[must_use]
    pub fn vertical(self) -> bool {
        matches!(self, Self::West | Self::East)
    }

    /// The side it becomes when x and y change places.
    #[must_use]
    pub fn turned(self) -> Self {
        match self {
            Self::West => Self::South,
            Self::South => Self::West,
            Self::East => Self::North,
            Self::North => Self::East,
        }
    }

    /// A step of one toward the side.
    #[must_use]
    pub fn unit(self) -> [Mm; 2] {
        match self {
            Self::West => [-1, 0],
            Self::East => [1, 0],
            Self::South => [0, -1],
            Self::North => [0, 1],
        }
    }

    /// Whether the coordinate grows toward the side.
    #[must_use]
    pub fn upward(self) -> bool {
        matches!(self, Self::East | Self::North)
    }

    /// The side across.
    #[must_use]
    pub fn opposite(self) -> Self {
        match self {
            Self::West => Self::East,
            Self::East => Self::West,
            Self::North => Self::South,
            Self::South => Self::North,
        }
    }
}

/// The axes of a row of rooms: `u` runs along the corridor, `v` from the corridor to the facade.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Axes {
    /// The point `u` = `v` = 0.
    pub at: [Mm; 2],
    /// Where `u` grows to.
    pub along: Side,
    /// Where `v` grows to.
    pub facade: Side,
}

impl Axes {
    /// The point at `u` and `v`.
    #[must_use]
    pub fn point(&self, u: Mm, v: Mm) -> [Mm; 2] {
        let ([ax, ay], [fx, fy]) = (self.along.unit(), self.facade.unit());
        [self.at[0] + ax * u + fx * v, self.at[1] + ay * u + fy * v]
    }

    /// The rectangle between two values of `u` and of `v`.
    #[must_use]
    pub fn rect(&self, u: [Mm; 2], v: [Mm; 2]) -> Rect {
        let (a, b) = (self.point(u[0], v[0]), self.point(u[1], v[1]));
        Rect::new(a[0], a[1], b[0], b[1])
    }

    /// The same axes with their origin moved along the corridor.
    #[must_use]
    pub fn moved(&self, u: Mm) -> Self {
        Self {
            at: self.point(u, 0),
            ..*self
        }
    }

    /// The same row from its other end, `length` away.
    #[must_use]
    pub fn reversed(&self, length: Mm) -> Self {
        Self {
            at: self.point(length, 0),
            along: self.along.opposite(),
            facade: self.facade,
        }
    }

    /// Whether `v` is to the left of `u`, as y is to the left of x.
    #[must_use]
    pub fn left_handed(&self) -> bool {
        let ([ax, ay], [fx, fy]) = (self.along.unit(), self.facade.unit());
        ax * fy - ay * fx < 0
    }
}

/// A repeatable random number generator (`SplitMix64`).
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    /// A generator that gives the same numbers for the same seed.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// The next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A number below `n`; 0 when `n` is 0.
    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.next_u64() % n }
    }

    /// True half of the time.
    pub fn flip(&mut self) -> bool {
        self.below(2) == 1
    }

    /// One of `values`; the default value for an empty list.
    pub fn pick<T: Copy + Default>(&mut self, values: &[T]) -> T {
        let n = u64::try_from(values.len()).unwrap_or(0);
        let i = usize::try_from(self.below(n)).unwrap_or(0);
        values.get(i).copied().unwrap_or_default()
    }
}

/// `value` rounded up to a multiple of `step`.
#[must_use]
pub fn round_up(value: Mm, step: Mm) -> Mm {
    if step <= 0 {
        value
    } else {
        -(-value).div_euclid(step) * step
    }
}

/// Meters to millimetres.
#[must_use]
pub fn mm(meters: f64) -> Mm {
    let v = (meters * 1000.0).round();
    if v.is_finite() && v.abs() < 1e15 {
        #[allow(clippy::cast_possible_truncation, reason = "bounded just above")]
        let v = v as Mm;
        v
    } else {
        0
    }
}

/// Millimetres to meters.
#[must_use]
pub fn meters(value: Mm) -> f64 {
    #[allow(
        clippy::cast_precision_loss,
        reason = "plan sizes are far below 2^52 mm"
    )]
    let v = value as f64;
    v / 1000.0
}

/// Meters to whole millimetres.
#[must_use]
pub fn millimetres(value: f64) -> Mm {
    #[allow(
        clippy::cast_possible_truncation,
        reason = "clamped to a range that a whole number holds"
    )]
    let v = (value * 1000.0).round().clamp(-1e12, 1e12) as Mm;
    v
}

/// Square millimetres to square meters.
#[must_use]
pub fn square_meters(value: Mm) -> f64 {
    meters(value) / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding_goes_up() {
        assert_eq!(round_up(101, 100), 200);
        assert_eq!(round_up(200, 100), 200);
        assert_eq!(round_up(-150, 100), -100);
    }

    #[test]
    fn shared_edges_and_random_numbers_repeat() {
        let a = Rect::new(0, 0, 10, 10);
        assert_eq!(
            a.shared_edge(&Rect::new(10, 5, 20, 30)),
            Some((Side::East, 5, 10))
        );
        assert_eq!(a.shared_edge(&Rect::new(10, 10, 20, 30)), None);
        let (mut p, mut q) = (Rng::new(3), Rng::new(3));
        assert_eq!(p.next_u64(), q.next_u64());
    }
}
