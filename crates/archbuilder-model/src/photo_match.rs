//! Where a photograph was taken: the camera whose picture shows known points of the model where
//! they are in the photograph. Two points are enough for a guess with the camera at the height of
//! an eye; each more makes it surer, and from four on the lens follows too.

use crate::frame::Skyline;
use crate::model_view::Camera;

type V = [f64; 3];

/// A point of the model and where the photograph shows it: across from the middle, to the right,
/// and up, both in halves of the height of the photograph.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seen {
    /// The point of the model, in meters.
    pub at: V,
    /// Its place in the photograph.
    pub shown: [f64; 2],
}

/// The most points a camera is worked out from.
pub const MOST: usize = 32;
/// The height of an eye over the ground, in meters.
const EYE: f64 = 1.6;
/// The tangent of half the height a phone sees when it is held level.
const USUAL: f64 = 0.45;
const COUNT: usize = 6;

/// The place, the turn, the tilt and the logarithm of the tangent of half the field of view.
type Pose = [f64; COUNT];

/// A camera found.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Found {
    /// The camera.
    pub camera: Camera,
    /// How far the points are off on average, in halves of the height of the photograph.
    pub off: f64,
}

fn axes(pose: &Pose) -> [V; 3] {
    let ((sin, cos), (up, along)) = (pose[3].sin_cos(), pose[4].sin_cos());
    [
        [cos * along, sin * along, up],
        [sin, -cos, 0.0],
        [-cos * up, -sin * up, along],
    ]
}

/// Where `pose` shows `at`; `None` behind the camera.
fn shown(pose: &Pose, at: V) -> Option<[f64; 2]> {
    let d = [0, 1, 2].map(|k| at[k] - pose[k]);
    let [ahead, right, up] = axes(pose).map(|a| a[0] * d[0] + a[1] * d[1] + a[2] * d[2]);
    let half = pose[5].exp();
    (ahead > 0.05).then(|| [right / ahead / half, up / ahead / half])
}

/// Where `camera` shows `at` in a photograph, as in [`Seen::shown`]; `None` behind it.
#[must_use]
pub fn place(camera: &Camera, at: V) -> Option<[f64; 2]> {
    let d = [0, 1, 2].map(|k| camera.target[k] - camera.eye[k]);
    let pose = [
        camera.eye[0],
        camera.eye[1],
        camera.eye[2],
        d[1].atan2(d[0]),
        d[2].atan2(d[0].hypot(d[1])),
        (camera.fov / 2.0).tan().ln(),
    ];
    shown(&pose, at)
}

/// What `pose` misses: the points, and a little for a height, a tilt and a lens that are unusual,
/// which decides where the points leave a choice.
fn misses(pose: &Pose, points: &[Seen], ground: f64) -> Vec<f64> {
    let mut out: Vec<f64> = points
        .iter()
        .flat_map(|p| match shown(pose, p.at) {
            Some(s) => [s[0] - p.shown[0], s[1] - p.shown[1]].map(|v| v.clamp(-20.0, 20.0)),
            None => [20.0; 2],
        })
        .collect();
    out.push(0.003 * (pose[2] - ground - EYE));
    out.push(0.003 * pose[4]);
    out.push(0.01 * (pose[5] - USUAL.ln()));
    out
}

fn sum(v: &[f64]) -> f64 {
    v.iter().map(|x| x * x).sum()
}

/// `pose` brought to the points by damped least squares.
fn settled(mut pose: Pose, points: &[Seen], ground: f64) -> (Pose, f64) {
    let mut now = misses(&pose, points, ground);
    let mut damping = 1.0e-2;
    for _ in 0..60 {
        let slopes: Vec<Vec<f64>> = (0..COUNT)
            .map(|k| {
                let mut near = pose;
                near[k] += 1.0e-6;
                let there = misses(&near, points, ground);
                there
                    .iter()
                    .zip(&now)
                    .map(|(a, b)| (a - b) / 1.0e-6)
                    .collect()
            })
            .collect();
        let product = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
        let rows: Vec<Vec<f64>> = (0..COUNT)
            .map(|i| {
                (0..COUNT)
                    .map(|j| {
                        let v = product(&slopes[i], &slopes[j]);
                        if i == j {
                            v * (1.0 + damping) + 1.0e-12
                        } else {
                            v
                        }
                    })
                    .collect()
            })
            .collect();
        let right = slopes.iter().map(|s| -product(s, &now)).collect();
        let Some(step) = Skyline::full(rows).factored().map(|f| f.solve(right)) else {
            break;
        };
        let mut next = pose;
        for (v, s) in next.iter_mut().zip(&step) {
            *v += s;
        }
        next[4] = next[4].clamp(-1.4, 1.4);
        next[5] = next[5].clamp(-2.5, 0.7);
        let there = misses(&next, points, ground);
        if next.iter().all(|v| v.is_finite()) && sum(&there) < sum(&now) {
            let gained = sum(&now) - sum(&there);
            (pose, now) = (next, there);
            damping = (damping * 0.3).max(1.0e-9);
            if gained < 1.0e-14 {
                break;
            }
        } else {
            damping *= 8.0;
            if damping > 1.0e9 {
                break;
            }
        }
    }
    (pose, sum(&now))
}

/// The camera that shows `points` where the photograph does, with the ground at the elevation
/// `ground`; `None` for fewer than two points or when none fits.
#[must_use]
pub fn camera(points: &[Seen], ground: f64) -> Option<Found> {
    let sound = |p: &Seen| {
        p.at.iter().all(|v| v.is_finite() && v.abs() < 1.0e6)
            && p.shown.iter().all(|v| v.is_finite() && v.abs() < 20.0)
    };
    let points = &points[..points.len().min(MOST)];
    if points.len() < 2 || !points.iter().all(sound) {
        return None;
    }
    let number = f64::from(u32::try_from(points.len()).ok()?);
    let middle = [0, 1, 2].map(|k| points.iter().map(|p| p.at[k]).sum::<f64>() / number);
    let far = |a: V, b: V| (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2]);
    let mut wide = (0.0_f64, 0.0_f64);
    for a in points {
        for b in points {
            wide.0 = wide.0.max(far(a.at, b.at));
            wide.1 = wide
                .1
                .max((a.shown[0] - b.shown[0]).hypot(a.shown[1] - b.shown[1]));
        }
    }
    if wide.0 < 0.1 || wide.1 < 0.01 {
        return None;
    }
    let away = wide.0 / (wide.1 * USUAL);
    let mut best: Option<(Pose, f64)> = None;
    for turn in 0..16 {
        for part in [0.4, 0.8, 1.3] {
            let yaw = f64::from(turn) * std::f64::consts::PI / 8.0;
            let start = [
                middle[0] - yaw.cos() * away * part,
                middle[1] - yaw.sin() * away * part,
                ground + EYE,
                yaw,
                ((middle[2] - ground - EYE) / (away * part)).atan(),
                USUAL.ln(),
            ];
            let found = settled(start, points, ground);
            if best.is_none_or(|b| found.1 < b.1) {
                best = Some(found);
            }
        }
    }
    let (pose, _) = best?;
    let off = points
        .iter()
        .map(|p| shown(&pose, p.at).map(|s| (s[0] - p.shown[0]).hypot(s[1] - p.shown[1])))
        .sum::<Option<f64>>()?
        / number;
    let ahead = axes(&pose)[0];
    let depth = away.max(1.0);
    Some(Found {
        camera: Camera {
            eye: [pose[0], pose[1], pose[2]],
            target: [0, 1, 2].map(|k| pose[k] + ahead[k] * depth),
            perspective: true,
            fov: 2.0 * pose[5].exp().atan(),
        },
        off,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "test code")]
mod tests {
    use super::*;

    fn taken(camera: &Camera, points: &[V]) -> Vec<Seen> {
        points
            .iter()
            .map(|at| Seen {
                at: *at,
                shown: place(camera, *at).unwrap(),
            })
            .collect()
    }

    #[test]
    fn a_photograph_of_a_box_gives_its_camera_back() {
        let camera = Camera {
            eye: [-12.0, -9.0, 1.7],
            target: [4.0, 3.0, 3.0],
            perspective: true,
            fov: 0.9,
        };
        let corners = [
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [0.0, 8.0, 0.0],
            [0.0, 0.0, 6.0],
            [10.0, 0.0, 6.0],
            [0.0, 8.0, 6.0],
        ];
        let found = self::camera(&taken(&camera, &corners), 0.0).unwrap();
        for k in 0..3 {
            assert!(
                (found.camera.eye[k] - camera.eye[k]).abs() < 0.1,
                "{found:?}"
            );
        }
        assert!((found.camera.fov - camera.fov).abs() < 0.02 && found.off < 2e-3);
        // Two marks on the ground, with the usual lens held at the height of an eye.
        let level = Camera {
            fov: 2.0 * USUAL.atan(),
            eye: [-12.0, -9.0, EYE],
            ..camera
        };
        let two = taken(&level, &corners[..2]);
        let found = self::camera(&two, 0.0).unwrap();
        assert!(found.off < 0.02, "{found:?}");
        assert!((found.camera.eye[2] - EYE).abs() < 0.5);
        assert_eq!(self::camera(&two[..1], 0.0), None);
    }
}
