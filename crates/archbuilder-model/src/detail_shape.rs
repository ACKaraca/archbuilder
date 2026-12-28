//! The shapes of detail components: small drawings of building parts at their own size, placed
//! once or repeated along a path of a detail. They are drawn from proportions here, so a component
//! stores the key of its shape and a size.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// The range of the size of a component, in meters.
pub const SIZE_RANGE: (f64, f64) = (0.002, 20.0);
/// The most components of one repeat; a longer path keeps wider gaps.
pub const MAX_REPEATS: usize = 1_000;
/// The segments of a full circle.
const ROUND: u32 = 24;

/// What a line of a shape encloses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inside {
    /// Nothing: the line is open or drawn over the rest.
    Open,
    /// Covers what is behind it.
    Cover,
    /// Filled in the color of the line.
    Solid,
}

/// A line of a shape, in meters about its middle.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    /// The points; closed when the line encloses something.
    pub points: Vec<[f64; 2]>,
    /// What it encloses.
    pub inside: Inside,
}

/// A shape of the list.
#[derive(Debug, Clone, Copy)]
pub struct Shape {
    /// The key a component stores.
    pub key: &'static str,
    /// The height it is drawn at when none is given, in meters.
    pub size: f64,
    /// The spacing of a repeat, as a multiple of the size.
    pub spacing: f64,
    /// Whether a repeat stacks it: its height runs along the path and each fills its share.
    pub stacked: bool,
}

const fn shape(key: &'static str, size: f64, spacing: f64, stacked: bool) -> Shape {
    Shape {
        key,
        size,
        spacing,
        stacked,
    }
}

/// The shapes, in the order of the list.
pub const SHAPES: [Shape; 16] = [
    shape("i_section", 0.2, 5.0, false),
    shape("h_section", 0.2, 5.0, false),
    shape("channel", 0.2, 3.0, false),
    shape("angle", 0.08, 5.0, false),
    shape("square_tube", 0.1, 5.0, false),
    shape("round_tube", 0.1, 5.0, false),
    shape("rebar", 0.016, 10.0, false),
    shape("stirrup", 0.4, 2.0, false),
    shape("bolt", 0.1, 2.0, false),
    shape("anchor", 0.3, 2.0, false),
    shape("timber", 0.1, 4.0, false),
    shape("board", 0.02, 5.0, false),
    shape("brick", 0.05, 1.2, true),
    shape("block", 0.19, 1.05, true),
    shape("roof_tile", 0.07, 4.0, false),
    shape("gutter", 0.075, 10.0, false),
];

/// The shape `key` names.
#[must_use]
pub fn of_key(key: &str) -> Option<&'static Shape> {
    SHAPES.iter().find(|s| s.key == key)
}

fn closed(mut points: Vec<[f64; 2]>, inside: Inside) -> Piece {
    points.extend(points.first().copied());
    Piece { points, inside }
}

fn open(points: &[[f64; 2]]) -> Piece {
    Piece {
        points: points.to_vec(),
        inside: Inside::Open,
    }
}

fn rect([x0, y0]: [f64; 2], [x1, y1]: [f64; 2]) -> Vec<[f64; 2]> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

/// The points of an arc about `c` from the angle `from` through `sweep`.
fn arc(c: [f64; 2], r: f64, from: f64, sweep: f64) -> Vec<[f64; 2]> {
    let steps = (1..=ROUND)
        .find(|n| f64::from(*n) >= sweep.abs() / TAU * f64::from(ROUND))
        .unwrap_or(ROUND);
    (0..=steps)
        .map(|k| {
            let a = from + sweep * f64::from(k) / f64::from(steps);
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        })
        .collect()
}

fn circle(r: f64) -> Vec<[f64; 2]> {
    let mut points = arc([0.0, 0.0], r, 0.0, TAU);
    points.pop();
    points
}

/// An I of width `w`, its web and flanges `web` and `flange` thick.
fn i_section(w: f64, web: f64, flange: f64) -> Vec<Piece> {
    let (x, t, y) = (w / 2.0, web / 2.0, 0.5 - flange);
    vec![closed(
        vec![
            [-x, -0.5],
            [x, -0.5],
            [x, -y],
            [t, -y],
            [t, y],
            [x, y],
            [x, 0.5],
            [-x, 0.5],
            [-x, y],
            [-t, y],
            [-t, -y],
            [-x, -y],
        ],
        Inside::Cover,
    )]
}

fn steel(key: &str) -> Option<Vec<Piece>> {
    Some(match key {
        "i_section" => i_section(0.5, 0.03, 0.045),
        "h_section" => i_section(1.0, 0.045, 0.075),
        "channel" => vec![closed(
            vec![
                [-0.19, -0.5],
                [0.19, -0.5],
                [0.19, -0.44],
                [-0.15, -0.44],
                [-0.15, 0.44],
                [0.19, 0.44],
                [0.19, 0.5],
                [-0.19, 0.5],
            ],
            Inside::Cover,
        )],
        "angle" => vec![closed(
            vec![
                [-0.5, -0.5],
                [0.5, -0.5],
                [0.5, -0.4],
                [-0.4, -0.4],
                [-0.4, 0.5],
                [-0.5, 0.5],
            ],
            Inside::Cover,
        )],
        "square_tube" => vec![
            closed(rect([-0.5, -0.5], [0.5, 0.5]), Inside::Cover),
            closed(rect([-0.44, -0.44], [0.44, 0.44]), Inside::Open),
        ],
        "round_tube" => vec![
            closed(circle(0.5), Inside::Cover),
            closed(circle(0.44), Inside::Open),
        ],
        "rebar" => vec![closed(circle(0.5), Inside::Solid)],
        "stirrup" => {
            // The bends, and the two hooks turned into the core at the upper left corner.
            let (x, y, r) = (0.3, 0.5, 0.05);
            let mut bar = Vec::new();
            for (c, from) in [
                ([-x + r, y - r], FRAC_PI_2),
                ([-x + r, -y + r], PI),
                ([x - r, -y + r], 1.5 * PI),
                ([x - r, y - r], 0.0),
            ] {
                bar.extend(arc(c, r, from, FRAC_PI_2));
            }
            vec![
                closed(bar, Inside::Open),
                open(&[[-x + r, y], [-x + 0.17, y - 0.17]]),
                open(&[[-x, y - r], [-x + 0.12, y - 0.22]]),
            ]
        }
        _ => return None,
    })
}

fn fixing(key: &str) -> Option<Vec<Piece>> {
    Some(match key {
        "bolt" => vec![
            closed(rect([-0.1, -0.5], [0.1, 0.37]), Inside::Cover),
            closed(rect([-0.18, 0.37], [0.18, 0.5]), Inside::Cover),
            open(&[[-0.08, 0.37], [-0.08, 0.5]]),
            open(&[[0.08, 0.37], [0.08, 0.5]]),
            closed(rect([-0.18, -0.42], [0.18, -0.26]), Inside::Cover),
            open(&[[-0.08, -0.42], [-0.08, -0.26]]),
            open(&[[0.08, -0.42], [0.08, -0.26]]),
        ],
        "anchor" => vec![
            // A bar hooked at its foot, with a washer and a nut at its head.
            closed(
                vec![
                    [-0.03, 0.5],
                    [-0.03, -0.5],
                    [0.2, -0.5],
                    [0.2, -0.44],
                    [0.03, -0.44],
                    [0.03, 0.5],
                ],
                Inside::Cover,
            ),
            closed(rect([-0.1, 0.34], [0.1, 0.36]), Inside::Cover),
            closed(rect([-0.06, 0.36], [0.06, 0.42]), Inside::Cover),
        ],
        _ => return None,
    })
}

fn fabric(key: &str) -> Option<Vec<Piece>> {
    Some(match key {
        "timber" => vec![
            closed(rect([-0.25, -0.5], [0.25, 0.5]), Inside::Cover),
            open(&[[-0.25, -0.5], [0.25, 0.5]]),
            open(&[[-0.25, 0.5], [0.25, -0.5]]),
        ],
        "board" => vec![closed(
            vec![
                [-2.5, -0.5],
                [2.5, -0.5],
                [2.5, -0.17],
                [2.85, -0.17],
                [2.85, 0.17],
                [2.5, 0.17],
                [2.5, 0.5],
                [-2.5, 0.5],
                [-2.5, 0.2],
                [-2.12, 0.2],
                [-2.12, -0.2],
                [-2.5, -0.2],
            ],
            Inside::Cover,
        )],
        "brick" => {
            let mut brick = vec![closed(rect([-1.9, -0.5], [1.9, 0.5]), Inside::Cover)];
            brick.extend([-1.9, -1.1, -0.3, 0.5].map(|x| open(&[[x, -0.5], [x + 1.0, 0.5]])));
            brick
        }
        "block" => vec![
            closed(rect([-0.5, -0.5], [0.5, 0.5]), Inside::Cover),
            closed(rect([-0.34, -0.5], [-0.07, 0.4]), Inside::Open),
            closed(rect([0.07, -0.5], [0.34, 0.4]), Inside::Open),
        ],
        "roof_tile" => {
            // A roll and a pan, one thickness.
            let line = |lift: f64| -> Vec<[f64; 2]> {
                (0..=ROUND)
                    .map(|k| {
                        let t = f64::from(k) / f64::from(ROUND);
                        [
                            4.4 * t - 2.2,
                            -0.4 + lift + 0.7 * (0.5 - 0.5 * (TAU * t).cos()),
                        ]
                    })
                    .collect()
            };
            let mut ring = line(0.0);
            ring.extend(line(0.2).into_iter().rev());
            vec![closed(ring, Inside::Cover)]
        }
        "gutter" => {
            let mut ring = arc([0.0, 0.5], 1.0, PI, PI);
            ring.extend(arc([0.0, 0.5], 0.95, TAU, -PI));
            vec![
                closed(ring, Inside::Cover),
                closed(arc([-1.05, 0.52], 0.08, 0.0, TAU * 0.95), Inside::Cover),
            ]
        }
        _ => return None,
    })
}

/// The lines of the shape `key`, `size` high, about its middle.
#[must_use]
pub fn pieces(key: &str, size: f64) -> Vec<Piece> {
    let mut out = steel(key)
        .or_else(|| fixing(key))
        .or_else(|| fabric(key))
        .unwrap_or_default();
    for p in out.iter_mut().flat_map(|p| p.points.iter_mut()) {
        *p = p.map(|v| v * size);
    }
    out
}

/// Where the components of a repeat along `path` stand, and which way: at both ends and evenly
/// between them, or side by side when they are stacked, at the whole spacing nearest to `spacing`.
#[must_use]
pub fn along(path: &[[f64; 2]], spacing: f64, stacked: bool) -> Vec<([f64; 2], f64)> {
    let lengths: Vec<f64> = path
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .collect();
    let total: f64 = lengths.iter().sum();
    if !(total > 0.0 && total.is_finite() && spacing > 0.0) {
        return Vec::new();
    }
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "bounded by MAX_REPEATS"
    )]
    let gaps = ((total / spacing).round().max(1.0) as usize).min(MAX_REPEATS);
    #[allow(clippy::cast_precision_loss, reason = "at most MAX_REPEATS")]
    let step = total / gaps as f64;
    let count = if stacked { gaps } else { gaps + 1 };
    (0..count)
        .filter_map(|k| {
            #[allow(clippy::cast_precision_loss, reason = "at most MAX_REPEATS")]
            let mut s = step * (k as f64 + if stacked { 0.5 } else { 0.0 });
            let last = lengths.iter().rposition(|l| *l > 0.0)?;
            for (i, (w, l)) in path.windows(2).zip(&lengths).enumerate() {
                if *l > 0.0 && (s <= *l || i == last) {
                    let t = (s / l).min(1.0);
                    let d = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
                    let turn = if stacked { -FRAC_PI_2 } else { 0.0 };
                    return Some((
                        [w[0][0] + d[0] * t, w[0][1] + d[1] * t],
                        d[1].atan2(d[0]) + turn,
                    ));
                }
                s -= l;
            }
            None
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_is_drawn_at_its_size_and_closed_where_it_covers() {
        for s in SHAPES {
            let made = pieces(s.key, 2.0);
            assert!(!made.is_empty(), "{}", s.key);
            let ys = || made.iter().flat_map(|p| p.points.iter().map(|p| p[1]));
            let height = ys().fold(f64::MIN, f64::max) - ys().fold(f64::MAX, f64::min);
            assert!((1.6..=2.4).contains(&height), "{} {height}", s.key);
            for p in made.iter().filter(|p| p.inside != Inside::Open) {
                assert_eq!(p.points.first(), p.points.last(), "{}", s.key);
            }
        }
        assert!(pieces("nothing", 1.0).is_empty());
    }

    #[test]
    fn a_repeat_fits_whole_gaps_and_turns_with_the_path() {
        let path = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]];
        let bars = along(&path, 0.45, false);
        // Two meters at 45 cm: four gaps of 50 cm, a bar at both ends.
        assert_eq!(bars.len(), 5);
        assert_eq!(bars[1].0, [0.5, 0.0]);
        assert_eq!(bars[4].0, [1.0, 1.0]);
        assert!((bars[4].1 - FRAC_PI_2).abs() < 1e-12);
        // Bricks up a wall lie level, half a course from either end.
        let bricks = along(&[[0.0, 0.0], [0.0, 1.0]], 0.25, true);
        assert_eq!(bricks.len(), 4);
        assert!((bricks[0].0[1] - 0.125).abs() < 1e-12 && bricks[0].1.abs() < 1e-12);
        assert_eq!(
            along(&[[0.0, 0.0], [1.0e5, 0.0]], 0.01, true).len(),
            MAX_REPEATS
        );
        assert!(along(&[[1.0, 1.0], [1.0, 1.0]], 0.1, false).is_empty());
    }
}
