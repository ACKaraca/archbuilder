//! A line in plan that may be bent to a part of a circle: the front of curved rows of seats and
//! the row of columns of a curved arcade.

type P = [f64; 2];

/// The radii a line is bent with.
pub const RADIUS_RANGE: (f64, f64) = (1.0, 500.0);
/// The farthest a straight piece lies from the circle.
const SAG: f64 = 0.005;

/// A line from one point to another, at most half a circle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bend {
    middle: P,
    along: P,
    /// The signed radius: the middle of the circle lies on the right of the way when positive.
    /// Straight when 0.
    radius: f64,
    chord: f64,
}

impl Bend {
    /// The line between two points with a signed radius; `None` when they are too far apart for it.
    #[must_use]
    pub fn new(from: P, to: P, radius: f64) -> Option<Self> {
        let way = [to[0] - from[0], to[1] - from[1]];
        let chord = way[0].hypot(way[1]);
        let bent = radius == 0.0
            || ((RADIUS_RANGE.0..=RADIUS_RANGE.1).contains(&radius.abs())
                && chord <= 2.0 * radius.abs());
        (chord.is_finite() && chord > 1.0e-6 && bent).then(|| Self {
            middle: [f64::midpoint(from[0], to[0]), f64::midpoint(from[1], to[1])],
            along: way.map(|v| v / chord),
            radius,
            chord,
        })
    }

    /// Half the angle it turns, with the sign of the radius.
    fn half(&self) -> f64 {
        (self.chord / 2.0 / self.radius).clamp(-1.0, 1.0).asin()
    }

    /// Its length.
    #[must_use]
    pub fn length(&self) -> f64 {
        if self.radius == 0.0 {
            self.chord
        } else {
            2.0 * self.radius * self.half()
        }
    }

    /// The point at `u` from its beginning, and the direction there.
    #[must_use]
    pub fn at(&self, u: f64) -> (P, P) {
        let (m, a) = (self.middle, self.along);
        if self.radius == 0.0 {
            let by = u - self.chord / 2.0;
            return ([m[0] + a[0] * by, m[1] + a[1] * by], a);
        }
        let (r, half) = (self.radius, self.half());
        let (s, c) = (u / r - half).sin_cos();
        let up = r * (c - half.cos());
        // The left of the way is [-a.y, a.x].
        (
            [
                m[0] + a[0] * r * s - a[1] * up,
                m[1] + a[1] * r * s + a[0] * up,
            ],
            [a[0] * c + a[1] * s, a[1] * c - a[0] * s],
        )
    }

    /// The straight pieces from `u` to `u`, moved `off` to the left.
    #[must_use]
    pub fn way(&self, from: f64, to: f64, off: f64) -> Vec<P> {
        let pieces = if self.radius == 0.0 {
            1
        } else {
            let r = self.radius.abs();
            let each = (2.0 * (1.0 - SAG / r).acos()).min(0.06);
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "at most a few hundred"
            )]
            let n = ((to - from).abs() / r / each).ceil().clamp(1.0, 400.0) as u32;
            n
        };
        (0..=pieces)
            .map(|k| {
                let u = from + (to - from) * f64::from(k) / f64::from(pieces);
                let (p, a) = self.at(u);
                [p[0] - a[1] * off, p[1] + a[0] * off]
            })
            .collect()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::*;

    #[test]
    fn a_bent_line_keeps_its_ends_and_its_radius() {
        for radius in [0.0, 5.0, -5.0, 60.0] {
            let b = Bend::new([1.0, 2.0], [1.0, 10.0], radius).unwrap();
            let long = b.length();
            let near = |p: P, q: P| {
                assert!(
                    (p[0] - q[0]).abs() < 1.0e-9 && (p[1] - q[1]).abs() < 1.0e-9,
                    "{p:?} {q:?}"
                );
            };
            near(b.at(0.0).0, [1.0, 2.0]);
            near(b.at(long).0, [1.0, 10.0]);
            let (top, a) = b.at(long / 2.0);
            near(a, [0.0, 1.0]);
            // The left of the way up is toward -x: there it bulges with its middle on the right.
            assert!((1.0 - top[0]) * radius >= 0.0);
            let way = b.way(0.0, long, 0.0);
            let sum: f64 = way
                .windows(2)
                .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                .sum();
            assert!(sum <= long + 1.0e-9 && sum > long * 0.999);
        }
        assert!(Bend::new([0.0, 0.0], [11.0, 0.0], 5.0).is_none());
    }
}
