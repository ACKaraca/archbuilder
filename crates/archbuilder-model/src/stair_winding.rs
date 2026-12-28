//! The treads of a stair that turn while they climb: the winders of an L or U turn and the steps
//! of a spiral, in the plan frame of the stair (`a` along the first run from the start, `c`
//! across it toward the turn).
//!
//! Winders divide the square corner between two runs evenly by angle around its inner corner. A
//! spiral turns around a center beside the start; its treads are as deep as asked on the middle
//! of its width.

use std::f64::consts::{FRAC_PI_2, TAU};

use crate::stair::{OPENING_CLEARANCE, U_GAP};

type P = [f64; 2];

/// The winders of one quarter turn.
pub(crate) const QUARTER: usize = 3;
/// The largest angle between two points of an arc.
const FACET: f64 = 0.13;
/// Up to this inner radius a spiral turns around a column that fills it.
pub(crate) const COLUMN_RADIUS: f64 = 0.3;
/// Up to this inner radius the opening above a spiral reaches its center.
const CORE_RADIUS: f64 = 0.6;
/// The angle at the arrival that the floor above keeps closed over a spiral of a full turn.
const ARRIVAL: f64 = 1.05;

/// A turning tread.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tread {
    /// Its corners, counterclockwise in the frame.
    pub corners: Vec<P>,
    /// The line of the riser at its front, from the inner side to the outer.
    pub front: [P; 2],
}

/// The winders of a quarter turn on a square of side `w` around the inner corner `pivot`, which
/// the stair enters along `along` and leaves along `aside`.
fn quarter(pivot: P, along: P, aside: P, w: f64) -> Vec<Tread> {
    let point = |x: f64, y: f64| {
        [
            pivot[0] + along[0] * x - aside[0] * y,
            pivot[1] + along[1] * x - aside[1] * y,
        ]
    };
    // Where the ray at the angle `t` from the front of the turn leaves the square.
    let edge = |t: f64| {
        let (s, c) = t.sin_cos();
        let k = w / s.max(c);
        point(s * k, c * k)
    };
    let step = FRAC_PI_2 / QUARTER as f64;
    (0..QUARTER)
        .map(|k| {
            let (from, to) = (k as f64 * step, (k + 1) as f64 * step);
            let mut corners = vec![pivot, edge(from)];
            if from < FRAC_PI_2 / 2.0 && FRAC_PI_2 / 2.0 < to {
                corners.push(point(w, w));
            }
            corners.push(edge(to));
            Tread {
                corners,
                front: [pivot, edge(from)],
            }
        })
        .collect()
}

/// The winders of an L turn after a first run of the length `l`.
pub(crate) fn l_turn(l: f64, w: f64) -> Vec<Tread> {
    quarter([l, w / 2.0], [1.0, 0.0], [0.0, 1.0], w)
}

/// The winders of a U turn after a first run of the length `l`: two quarters, whose middle treads
/// share the gap between the runs.
pub(crate) fn u_turn(l: f64, w: f64) -> Vec<Tread> {
    let (h, far) = (w / 2.0, l + w);
    let middle = h + U_GAP / 2.0;
    let mut out = quarter([l, h], [1.0, 0.0], [0.0, 1.0], w);
    if let Some(last) = out.last_mut() {
        last.corners.extend([[far, middle], [l, middle]]);
    }
    let mut second = quarter([l, h + U_GAP], [0.0, 1.0], [-1.0, 0.0], w);
    if let Some(first) = second.first_mut() {
        let pivot = first.corners.remove(0);
        first
            .corners
            .splice(0..0, [pivot, [l, middle], [far, middle]]);
        first.front = [[l, middle], [far, middle]];
    }
    out.extend(second);
    out
}

/// A spiral of `treads` steps.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Spiral {
    /// The radius of the inner edge.
    pub inner: f64,
    /// The width of the steps.
    pub width: f64,
    /// The angle of one step.
    pub step: f64,
    /// How many treads it has.
    pub treads: usize,
}

impl Spiral {
    pub(crate) fn new(inner: f64, width: f64, tread: f64, treads: usize) -> Self {
        Self {
            inner,
            width,
            step: tread / (inner + width / 2.0),
            treads,
        }
    }

    /// The radius of the walking line.
    pub(crate) fn walking(&self) -> f64 {
        self.inner + self.width / 2.0
    }

    /// The angle from the first riser to the last.
    pub(crate) fn sweep(&self) -> f64 {
        self.treads as f64 * self.step
    }

    /// The point at `radius` after the angle `turned`.
    pub(crate) fn at(&self, radius: f64, turned: f64) -> P {
        let (s, c) = turned.sin_cos();
        [radius * s, self.walking() - radius * c]
    }

    /// The points of the arc at `radius` between two angles, both ends included.
    pub(crate) fn arc(&self, radius: f64, from: f64, to: f64) -> Vec<P> {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a small whole number"
        )]
        let n = (((to - from).abs() / FACET).ceil() as usize).clamp(1, 1000);
        (0..=n)
            .map(|k| self.at(radius, from + (to - from) * k as f64 / n as f64))
            .collect()
    }

    /// The riser line after the angle `turned`, from the inner side to the outer.
    pub(crate) fn riser(&self, turned: f64) -> [P; 2] {
        [
            self.at(self.inner, turned),
            self.at(self.inner + self.width, turned),
        ]
    }

    pub(crate) fn steps(&self) -> Vec<Tread> {
        (0..self.treads)
            .map(|k| {
                let (from, to) = (k as f64 * self.step, (k + 1) as f64 * self.step);
                Tread {
                    corners: self.ring(self.inner, self.inner + self.width, from, to),
                    front: self.riser(from),
                }
            })
            .collect()
    }

    /// The part of a ring between two angles, counterclockwise.
    fn ring(&self, inner: f64, outer: f64, from: f64, to: f64) -> Vec<P> {
        let mut out = self.arc(outer, from, to);
        out.extend(self.arc(inner, to, from));
        out
    }

    /// The outline: the steps seen from above, the whole disk after a full turn.
    pub(crate) fn outline(&self) -> Vec<P> {
        let outer = self.inner + self.width;
        if self.sweep() < TAU - 1.0e-6 {
            return self.ring(self.inner, outer, 0.0, self.sweep());
        }
        let mut out = self.arc(outer, 0.0, TAU);
        out.pop();
        out
    }

    /// The opening of the floor above: the last turn below the arrival, up to the last riser.
    pub(crate) fn opening(&self) -> Vec<P> {
        let end = self.sweep();
        let slack = OPENING_CLEARANCE / self.walking();
        let from = (-slack).max(end - TAU + ARRIVAL);
        let outer = self.inner + self.width + OPENING_CLEARANCE;
        if self.inner > CORE_RADIUS {
            return self.ring(self.inner - OPENING_CLEARANCE, outer, from, end);
        }
        let mut out = self.arc(outer, from, end);
        out.push([0.0, self.walking()]);
        out
    }

    /// The column in the middle, when the steps leave room for one only.
    pub(crate) fn column(&self) -> Option<Vec<P>> {
        (self.inner <= COLUMN_RADIUS).then(|| {
            let mut out = self.arc(self.inner, 0.0, TAU);
            out.pop();
            out
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(p: &[P]) -> f64 {
        crate::floor::signed_area(p)
    }

    #[test]
    fn winders_fill_the_corner_and_run_counterclockwise() {
        let l: f64 = l_turn(2.0, 1.0).iter().map(|t| area(&t.corners)).sum();
        assert!((l - 1.0).abs() < 1.0e-9, "{l}");
        let u = u_turn(2.0, 1.0);
        assert!(u.len() == 6 && u.iter().all(|t| area(&t.corners) > 0.0));
        let u: f64 = u.iter().map(|t| area(&t.corners)).sum();
        assert!((u - (2.0 + U_GAP)).abs() < 1.0e-9, "{u}");
    }

    #[test]
    fn a_spiral_has_the_tread_on_its_walking_line_and_keeps_the_floor_at_its_arrival() {
        let s = Spiral::new(0.2, 1.0, 0.28, 16);
        let on = |k: f64| s.at(s.walking(), k * s.step);
        assert!((s.step * s.walking() - 0.28).abs() < 1.0e-12);
        assert!(on(0.0)[0].abs() < 1.0e-12 && on(0.0)[1].abs() < 1.0e-12);
        assert!(s.steps().iter().all(|t| area(&t.corners) > 0.0));
        assert!(area(&s.outline()) > 0.0 && area(&s.opening()) > 0.0);
        // The floor beyond the last riser is not cut.
        let beyond = s.at(s.walking(), s.sweep() + 0.3);
        assert!(!crate::floor::inside(&s.opening(), beyond));
        assert!(crate::floor::inside(
            &s.opening(),
            s.at(s.walking(), s.sweep() - 0.3)
        ));
    }
}
