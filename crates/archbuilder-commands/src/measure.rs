//! Measuring without creating elements: `archbuilder.measure.points` reports the lengths between picked
//! points, the angles at them and, from three points on, the area they enclose (AB-DATUM-042).

use std::sync::Arc;

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, Permission, Registry, UndoBehavior};
use archbuilder_model::types;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::points::PointsPrompts;

/// The command that measures between points.
pub const MEASURE: &str = "archbuilder.measure.points";

/// The most points of one measurement.
const MAX_POINTS: usize = 1000;

/// Parameters of `archbuilder.measure.points`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Measure {
    /// The points `[x, y]` or `[x, y, z]` in meters, in order; z is 0 when absent.
    #[schemars(length(min = 2, max = 1000))]
    pub points: Vec<Vec<f64>>,
}

/// One stretch between two points.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Stretch {
    /// The distance in meters.
    pub length: f64,
    /// Its X, Y and Z components in meters.
    pub delta: [f64; 3],
}

/// What `archbuilder.measure.points` returns, in meters, square meters and radians.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Measured {
    /// The stretches between the points, in order.
    pub stretches: Vec<Stretch>,
    /// The length of the chain.
    pub length: f64,
    /// The angle between the stretches at each inner point, from 0 to pi; absent where two points
    /// coincide.
    pub angles: Vec<Option<f64>>,
    /// The area the points enclose; absent below three points.
    pub area: Option<f64>,
    /// The length of the chain closed back to its first point; absent below three points.
    pub perimeter: Option<f64>,
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm(a: [f64; 3]) -> f64 {
    a[0].hypot(a[1]).hypot(a[2])
}

impl Measured {
    /// Measures the chain `points`.
    #[must_use]
    pub fn of(points: &[[f64; 3]]) -> Self {
        let stretches: Vec<Stretch> = points
            .windows(2)
            .map(|w| {
                let delta = sub(w[1], w[0]);
                Stretch {
                    length: norm(delta),
                    delta,
                }
            })
            .collect();
        let angles = points
            .windows(3)
            .map(|w| {
                let (a, b) = (sub(w[0], w[1]), sub(w[2], w[1]));
                let dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
                let least = arc_base::Tolerance::DEFAULT.linear;
                (norm(a) > least && norm(b) > least).then(|| norm(cross(a, b)).atan2(dot))
            })
            .collect();
        let length = stretches.iter().map(|s| s.length).sum::<f64>();
        let ring = match points {
            [first, .., last] if points.len() > 2 => {
                // Twice the area as a vector, about the first point.
                let twice = points.windows(2).fold([0.0; 3], |sum, w| {
                    let c = cross(sub(w[0], *first), sub(w[1], *first));
                    [sum[0] + c[0], sum[1] + c[1], sum[2] + c[2]]
                });
                Some((norm(twice) / 2.0, length + norm(sub(*first, *last))))
            }
            _ => None,
        };
        Self {
            stretches,
            length,
            angles,
            area: ring.map(|r| r.0),
            perimeter: ring.map(|r| r.1),
        }
    }
}

fn measure(p: &Measure) -> Result<Measured> {
    let invalid = || Error::new(codes::VALUE_INVALID);
    if p.points.len() < 2 || p.points.len() > MAX_POINTS {
        return Err(invalid());
    }
    let (lo, hi) = types::COORDINATE_RANGE;
    let points = p
        .points
        .iter()
        .map(|point| match point.as_slice() {
            [x, y] => Ok([*x, *y, 0.0]),
            [x, y, z] => Ok([*x, *y, *z]),
            _ => Err(invalid()),
        })
        .collect::<Result<Vec<_>>>()?;
    if points.iter().flatten().any(|v| !(lo..=hi).contains(v)) {
        return Err(invalid());
    }
    Ok(Measured::of(&points))
}

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the command of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            MEASURE,
            Msg {
                message_id: "ab-cmd-measure-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-measure-description",
            }
            .message_id,
            |_: &mut Context<'_>, p: Measure| measure(&p),
        )
        .with_prompt(Arc::new(PointsPrompts {
            first: Msg {
                message_id: "ab-prompt-measure-first",
            }
            .message_id,
            next: Msg {
                message_id: "ab-prompt-measure-next",
            }
            .message_id,
            least: 2,
            keep: &[],
            shapes: false,
        }))
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chain_has_lengths_angles_and_from_three_points_an_area() {
        let two = Measured::of(&[[1.0, 1.0, 0.0], [4.0, 5.0, 12.0]]);
        assert_eq!(two.stretches[0].delta, [3.0, 4.0, 12.0]);
        assert!((two.length - 13.0).abs() < 1e-9);
        assert_eq!((two.area, two.perimeter), (None, None));
        let l = Measured::of(&[[0.0; 3], [4.0, 0.0, 0.0], [4.0, 3.0, 0.0]]);
        assert!((l.length - 7.0).abs() < 1e-9);
        assert!((l.angles[0].unwrap() - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
        assert!((l.area.unwrap() - 6.0).abs() < 1e-9);
        assert!((l.perimeter.unwrap() - 12.0).abs() < 1e-9);
        // The same ring standing upright, and a point picked twice.
        let wall = [[0.0; 3], [4.0, 0.0, 0.0], [4.0, 0.0, 3.0], [0.0, 0.0, 3.0]];
        assert!((Measured::of(&wall).area.unwrap() - 12.0).abs() < 1e-9);
        assert_eq!(Measured::of(&[[0.0; 3], [0.0; 3], wall[1]]).angles, [None]);
    }

    #[test]
    fn a_chain_out_of_range_is_refused() {
        for points in [
            vec![vec![0.0, 0.0]],
            vec![vec![0.0], vec![1.0, 1.0]],
            vec![vec![0.0, 0.0], vec![f64::NAN, 1.0]],
        ] {
            assert!(measure(&Measure { points }).is_err());
        }
    }
}
