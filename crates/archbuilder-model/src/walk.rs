//! A walk through the building: the cameras a 3D view passes one after the other, kept as a named
//! setting of the view ([`WALK_SETTING`]). The camera moves on a smooth curve through them at an
//! even speed, whatever the distances between them.

/// The key of the view setting: the seconds the walk takes, then for each camera the eye and the
/// target as `x,y,z,x,y,z`, joined by `;`.
pub const WALK_SETTING: &str = "walk";
/// The most cameras of a walk.
pub const MAX_CAMERAS: usize = 60;
/// The range of the time a walk takes, in seconds.
pub const SECONDS_RANGE: (f64, f64) = (1.0, 600.0);
/// The height of the eyes of a standing person above the floor, in meters.
pub const EYE_HEIGHT: f64 = 1.65;
/// The range of the height of the eyes, in meters.
pub const EYE_RANGE: (f64, f64) = (0.1, 100.0);
/// The speed of a new walk, in meters per second.
const SPEED: f64 = 1.2;
/// How far ahead a walking camera looks, in meters.
const AHEAD: f64 = 3.0;
/// The steps the curve between two cameras is measured in.
const STEPS: usize = 24;
/// Cameras nearer to each other than this are one, in meters.
const SAME: f64 = 0.01;

/// Where the camera is and what it looks at, in project coordinates (meters).
pub type Station = ([f64; 3], [f64; 3]);

/// The cameras of a walk in order, and the time it takes.
#[derive(Debug, Clone, PartialEq)]
pub struct Walk {
    /// The time from the first camera to the last, in seconds.
    pub seconds: f64,
    /// The cameras.
    pub cameras: Vec<Station>,
}

fn apart(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

/// How far the view moves between two cameras: a camera that only turns moves too.
fn moved(a: Station, b: Station) -> f64 {
    apart(a.0, b.0).max(apart(a.1, b.1) / 2.0)
}

/// The point at `u` (0 to 1) between `p[1]` and `p[2]` on the centripetal Catmull-Rom curve
/// through the four points, which makes no loops.
fn curve(p: [[f64; 3]; 4], u: f64) -> [f64; 3] {
    let knot = |t: f64, a, b| t + apart(a, b).sqrt().max(1e-4);
    let t0 = 0.0;
    let t1 = knot(t0, p[0], p[1]);
    let t2 = knot(t1, p[1], p[2]);
    let t3 = knot(t2, p[2], p[3]);
    let t = t1 + u * (t2 - t1);
    let mix = |a: [f64; 3], b: [f64; 3], from: f64, to: f64| {
        let k = (t - from) / (to - from);
        [0, 1, 2].map(|i| a[i] * (1.0 - k) + b[i] * k)
    };
    let a = [
        mix(p[0], p[1], t0, t1),
        mix(p[1], p[2], t1, t2),
        mix(p[2], p[3], t2, t3),
    ];
    let b = [mix(a[0], a[1], t0, t2), mix(a[1], a[2], t1, t3)];
    mix(b[0], b[1], t1, t2)
}

impl Walk {
    /// A walk along `points` in plan with the eyes at the height `z`, looking ahead; `None` with
    /// fewer than two points apart. Without `seconds` it goes at the speed of a person.
    #[must_use]
    pub fn along(points: &[[f64; 2]], z: f64, seconds: Option<f64>) -> Option<Self> {
        let mut path: Vec<[f64; 2]> = Vec::new();
        for p in points {
            if path
                .last()
                .is_none_or(|q| (q[0] - p[0]).hypot(q[1] - p[1]) >= SAME)
            {
                path.push(*p);
            }
        }
        if path.len() < 2 {
            return None;
        }
        let legs: Vec<([f64; 2], f64)> = path
            .windows(2)
            .map(|w| {
                let d = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
                let length = d[0].hypot(d[1]);
                ([d[0] / length, d[1] / length], length)
            })
            .collect();
        let cameras = path
            .iter()
            .enumerate()
            .map(|(i, p)| {
                // At a corner halfway between the two directions; back where it turns round.
                let after = legs.get(i).or(legs.last()).map_or([1.0, 0.0], |l| l.0);
                let before = i.checked_sub(1).and_then(|i| legs.get(i));
                let sum = before.map_or(after, |(b, _)| [b[0] + after[0], b[1] + after[1]]);
                let length = sum[0].hypot(sum[1]);
                let d = if length < 1e-6 {
                    after
                } else {
                    [sum[0] / length, sum[1] / length]
                };
                (
                    [p[0], p[1], z],
                    [p[0] + d[0] * AHEAD, p[1] + d[1] * AHEAD, z],
                )
            })
            .collect();
        let length: f64 = legs.iter().map(|l| l.1).sum();
        Some(Self {
            seconds: seconds
                .unwrap_or_else(|| (length / SPEED).round())
                .clamp(SECONDS_RANGE.0, SECONDS_RANGE.1),
            cameras,
        })
    }

    /// The camera at `t` of the way, from 0 to 1; `None` for a walk of fewer than two cameras.
    #[must_use]
    pub fn at(&self, t: f64) -> Option<Station> {
        let n = self.cameras.len();
        if n < 2 {
            return self.cameras.first().copied();
        }
        let camera = |i: usize| self.cameras[i.min(n - 1)];
        let between = |i: usize, u: f64| {
            let four = [
                camera(i.saturating_sub(1)),
                camera(i),
                camera(i + 1),
                camera(i + 2),
            ];
            (curve(four.map(|c| c.0), u), curve(four.map(|c| c.1), u))
        };
        #[allow(clippy::cast_precision_loss, reason = "at most 1440 steps")]
        let part = |k: usize| k as f64 / STEPS as f64;
        // The way so far at the end of each step.
        let mut way = Vec::with_capacity((n - 1) * STEPS);
        let (mut total, mut last) = (0.0, camera(0));
        for i in 0..n - 1 {
            for k in 1..=STEPS {
                let next = between(i, part(k));
                total += moved(last, next);
                last = next;
                way.push(total);
            }
        }
        let wanted = t.clamp(0.0, 1.0) * total;
        let step = way.partition_point(|w| *w < wanted).min(way.len() - 1);
        let from = step.checked_sub(1).map_or(0.0, |s| way[s]);
        let span = way[step] - from;
        let u = if span > 0.0 {
            (wanted - from) / span
        } else {
            0.0
        };
        Some(between(step / STEPS, part(step % STEPS) + u * part(1)))
    }

    /// The value of [`WALK_SETTING`], in millimeters' precision.
    #[must_use]
    pub fn text(&self) -> String {
        let round = |v: f64| (v * 1000.0).round() / 1000.0;
        let mut out = round(self.seconds).to_string();
        for (eye, target) in &self.cameras {
            let numbers: Vec<String> = eye
                .iter()
                .chain(target)
                .map(|v| round(*v).to_string())
                .collect();
            out.push(';');
            out.push_str(&numbers.join(","));
        }
        out
    }

    /// The walk the text of [`WALK_SETTING`] gives; `None` when it cannot be read.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let mut parts = text.split(';');
        let seconds = parts.next()?.parse::<f64>().ok()?;
        let cameras = parts
            .take(MAX_CAMERAS)
            .map(|part| {
                let v: Vec<f64> = part
                    .split(',')
                    .take(7)
                    .map(|n| n.parse::<f64>().ok().filter(|n| n.is_finite()))
                    .collect::<Option<_>>()?;
                let [a, b, c, d, e, f] = v.try_into().ok()?;
                Some(([a, b, c], [d, e, f]))
            })
            .collect::<Option<Vec<Station>>>()?;
        (seconds.is_finite() && !cameras.is_empty()).then(|| Self {
            seconds: seconds.clamp(SECONDS_RANGE.0, SECONDS_RANGE.1),
            cameras,
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;

    #[test]
    fn a_walk_passes_its_cameras_at_an_even_speed_and_reads_back() {
        let walk = Walk::along(
            &[[0.0, 0.0], [10.0, 0.0], [10.0, 0.0], [10.0, 2.0]],
            1.65,
            None,
        )
        .unwrap();
        assert_eq!(walk.cameras.len(), 3);
        assert!((walk.seconds - 10.0).abs() < 1e-9);
        let near = |t: f64, p: [f64; 3]| {
            let (eye, _) = walk.at(t).unwrap();
            assert!(apart(eye, p) < 1e-6, "{t}: {eye:?}");
        };
        near(0.0, [0.0, 0.0, 1.65]);
        near(1.0, [10.0, 2.0, 1.65]);
        // It starts looking along the first leg and ends looking along the last.
        let (eye, target) = walk.at(1.0).unwrap();
        assert!((target[1] - eye[1] - 3.0).abs() < 1e-6, "{target:?}");
        let steps: Vec<f64> = (0..100)
            .map(|i| {
                let t = f64::from(i) / 100.0;
                moved(walk.at(t).unwrap(), walk.at(t + 0.01).unwrap())
            })
            .collect();
        let mean = steps.iter().sum::<f64>() / 100.0;
        assert!(
            steps.iter().all(|s| (s - mean).abs() < mean * 0.35),
            "{steps:?}"
        );
        assert_eq!(Walk::read(&walk.text()).unwrap().cameras.len(), 3);
        assert_eq!(Walk::read(&walk.text()).unwrap().text(), walk.text());
        for bad in ["", "5", "5;1,2,3", "x;1,2,3,4,5,6", "5;1,2,3,4,5,nan"] {
            assert!(Walk::read(bad).is_none(), "{bad}");
        }
        assert!(Walk::along(&[[1.0, 1.0], [1.0, 1.0]], 1.0, None).is_none());
    }
}
