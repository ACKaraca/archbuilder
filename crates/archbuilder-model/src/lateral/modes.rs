//! The vibration modes of the building, every floor with three ways to move, and the response of
//! the design spectrum: the modes combined as they correlate (complete quadratic combination at
//! five percent damping) and raised to the least part of the equivalent static force.

use std::f64::consts::TAU;

use super::{Answers, Finding, GRAVITY, Level, P, Rules};

/// The damping of the modes.
const DAMPING: f64 = 0.05;
/// The least part of the equivalent static force, for a regular and an irregular building.
const LEAST: [f64; 2] = [0.8, 0.9];
/// The most sweeps over the matrix; a handful is enough for any.
const SWEEPS: usize = 60;

/// A vibration mode.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mode {
    /// The period, in seconds.
    pub period: f64,
    /// The part of the mass that moves along x, along y and turns with it.
    pub mass: [f64; 3],
}

/// A mode with what the response needs of it.
pub(super) struct Found {
    pub mode: Mode,
    /// How the floors move, each along x, along y and turning, for a generalized mass of one.
    shape: Vec<[f64; 3]>,
    /// The mass of each floor in the three ways.
    mass: Vec<[f64; 3]>,
    /// The part the mode takes in a motion of the ground along x and along y.
    part: P,
    /// Where the floors turn about.
    middle: Vec<P>,
}

/// The modes from the slowest.
pub(super) fn of(answers: &Answers, weights: &[f64], bounds: &[[P; 2]]) -> Vec<Found> {
    let mass: Vec<[f64; 3]> = weights
        .iter()
        .zip(bounds)
        .map(|(w, [lo, hi])| {
            let m = w / GRAVITY;
            let (a, b) = (hi[0] - lo[0], hi[1] - lo[1]);
            [m, m, m * (a * a + b * b) / 12.0]
        })
        .collect();
    let roots: Vec<f64> = mass.iter().flatten().map(|m| m.sqrt()).collect();
    let n = roots.len();
    let moved = |case: usize, at: usize| {
        let m = &answers.0[case][at / 3];
        [m.moved[0], m.moved[1], m.turn][at % 3]
    };
    let matrix: Vec<Vec<f64>> = (0..n)
        .map(|i| {
            (0..n)
                .map(|j| f64::midpoint(moved(i, j), moved(j, i)) * roots[i] * roots[j])
                .collect()
        })
        .collect();
    let mut pairs = eigen(matrix);
    pairs.sort_by(|a, b| b.0.total_cmp(&a.0));
    let largest = pairs.first().map_or(0.0, |p| p.0);
    let middle: Vec<P> = answers.0[0].iter().map(|m| m.at).collect();
    let total = [0, 1, 2].map(|i| mass.iter().map(|m| m[i]).sum::<f64>().max(1.0e-9));
    pairs
        .into_iter()
        .filter(|(value, _)| *value > largest * 1.0e-9)
        .map(|(value, vector)| {
            let part = [0, 1, 2].map(|way| -> f64 {
                vector
                    .iter()
                    .zip(&roots)
                    .skip(way)
                    .step_by(3)
                    .map(|(v, root)| v * root)
                    .sum()
            });
            Found {
                mode: Mode {
                    period: TAU * value.sqrt(),
                    mass: [0, 1, 2].map(|i| part[i] * part[i] / total[i]),
                },
                shape: vector
                    .chunks_exact(3)
                    .zip(roots.chunks_exact(3))
                    .map(|(v, r)| [0, 1, 2].map(|i| v[i] / r[i].max(1.0e-9)))
                    .collect(),
                mass: mass.clone(),
                part: [part[0], part[1]],
                middle: middle.clone(),
            }
        })
        .collect()
}

/// The eigenvalues of the symmetric matrix `a`, each with its unit eigenvector, by the rotations
/// of Jacobi.
fn eigen(mut a: Vec<Vec<f64>>) -> Vec<(f64, Vec<f64>)> {
    let n = a.len();
    // The eigenvectors, as rows.
    let mut v: Vec<Vec<f64>> = (0..n)
        .map(|i| (0..n).map(|j| f64::from(u8::from(i == j))).collect())
        .collect();
    let whole: f64 = a.iter().flatten().map(|x| x * x).sum();
    for _ in 0..SWEEPS {
        let off: f64 = (0..n)
            .flat_map(|i| (0..i).map(move |j| (i, j)))
            .map(|(i, j)| a[i][j] * a[i][j])
            .sum();
        if off <= whole * 1.0e-24 {
            break;
        }
        for p in 0..n {
            for q in p + 1..n {
                if a[p][q] == 0.0 {
                    continue;
                }
                let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let t = theta.signum() / (theta.abs() + theta.hypot(1.0));
                let c = 1.0 / t.hypot(1.0);
                let s = t * c;
                for row in &mut a {
                    (row[p], row[q]) = (c * row[p] - s * row[q], s * row[p] + c * row[q]);
                }
                turn(&mut a, p, q, c, s);
                turn(&mut v, p, q, c, s);
            }
        }
    }
    v.into_iter()
        .enumerate()
        .map(|(i, vector)| (a[i][i], vector))
        .collect()
}

/// Turns the rows `p` and `q` of `m`.
fn turn(m: &mut [Vec<f64>], p: usize, q: usize, c: f64, s: f64) {
    let (low, high) = m.split_at_mut(q);
    for (x, y) in low[p].iter_mut().zip(&mut high[0]) {
        (*x, *y) = (c * *x - s * *y, s * *x + c * *y);
    }
}

/// How much the modes with the periods `a` and `b` swing together.
fn together(a: f64, b: f64) -> f64 {
    let r = a.min(b) / a.max(b).max(1.0e-12);
    let d = 4.0 * DAMPING * DAMPING;
    2.0 * d * (1.0 + r) * r.powf(1.5) / ((1.0 - r * r).powi(2) + d * r * (1.0 + r).powi(2))
}

/// Puts the response of the spectrum along x and along y into `levels` and gives the force at the
/// ground and what it was raised by; `still` is the equivalent static force.
pub(super) fn respond(
    found: &[Found],
    rules: &Rules,
    still: P,
    bounds: &[[P; 2]],
    levels: &mut [Level],
) -> (P, P) {
    let joined: Vec<Vec<f64>> = found
        .iter()
        .map(|a| {
            found
                .iter()
                .map(|b| together(a.mode.period, b.mode.period))
                .collect()
        })
        .collect();
    let combined = |each: &[f64]| -> f64 {
        each.iter()
            .zip(&joined)
            .map(|(a, row)| a * each.iter().zip(row).map(|(b, r)| b * r).sum::<f64>())
            .sum::<f64>()
            .max(0.0)
            .sqrt()
    };
    let irregular = levels.iter().any(|l| {
        [Finding::Torsion, Finding::Soft, Finding::Hanging]
            .iter()
            .any(|f| l.findings.contains(f))
    });
    let least = LEAST[usize::from(irregular)];
    let (mut response, mut raised) = ([0.0; 2], [1.0; 2]);
    for axis in 0..2 {
        // What the ground gives each mode, as a displacement for its shape.
        let given: Vec<f64> = found
            .iter()
            .map(|f| {
                let slow = f.mode.period / TAU;
                f.part[axis] * rules.reduced(f.mode.period) * GRAVITY * slow * slow
            })
            .collect();
        let shears: Vec<f64> = (0..levels.len())
            .map(|k| {
                let each: Vec<f64> = found
                    .iter()
                    .zip(&given)
                    .map(|(f, q)| {
                        let fast = (TAU / f.mode.period).powi(2);
                        let over = f.shape[k..].iter().zip(&f.mass[k..]);
                        q * fast * over.map(|(s, m)| s[axis] * m[axis]).sum::<f64>()
                    })
                    .collect();
                combined(&each)
            })
            .collect();
        let Some(base) = shears.first().copied().filter(|b| *b > 0.0) else {
            continue;
        };
        let by = (least * still[axis] / base).max(1.0);
        (response[axis], raised[axis]) = (base * by, by);
        let grown = by * rules.behavior / rules.importance;
        for (k, level) in levels.iter_mut().enumerate() {
            level.shear[axis] = shears[k] * by;
            let [lo, hi] = bounds[k];
            for p in [lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]] {
                let at = |f: &Found, k: usize| {
                    let (s, m) = (f.shape[k], f.middle[k]);
                    [s[0] - s[2] * (p[1] - m[1]), s[1] + s[2] * (p[0] - m[0])][axis]
                };
                let each: Vec<f64> = found
                    .iter()
                    .zip(&given)
                    .map(|(f, q)| q * (at(f, k) - if k == 0 { 0.0 } else { at(f, k - 1) }))
                    .collect();
                level.swing[axis] = level.swing[axis].max(combined(&each) * grown / level.height);
            }
            if level.swing[axis] > rules.drift && !level.findings.contains(&Finding::Drift) {
                level.findings.insert(0, Finding::Drift);
            }
        }
    }
    (response, raised)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_equal_storeys_have_the_modes_of_the_textbook() {
        // Two floors of one mass on springs of one: 1/ω² are the eigenvalues of [1 1; 1 2].
        let pairs = eigen(vec![vec![1.0, 1.0], vec![1.0, 2.0]]);
        let mut values: Vec<f64> = pairs.iter().map(|p| p.0).collect();
        values.sort_by(f64::total_cmp);
        let root = 5.0_f64.sqrt();
        assert!((values[0] - (3.0 - root) / 2.0).abs() < 1.0e-12);
        assert!((values[1] - (3.0 + root) / 2.0).abs() < 1.0e-12);
        for (_, v) in &pairs {
            assert!((v.iter().map(|x| x * x).sum::<f64>() - 1.0).abs() < 1.0e-12);
        }
    }

    #[test]
    fn modes_of_one_period_add_up_and_far_ones_do_not() {
        assert!((together(0.5, 0.5) - 1.0).abs() < 1.0e-12);
        assert!(together(1.0, 0.2) < 0.01);
    }
}
