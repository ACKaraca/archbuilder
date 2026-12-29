//! The pieces that join runs: couplings where two runs go straight on, elbows where they turn,
//! tapers between sizes and collars where a branch leaves another run. A joint between two
//! storeys is one like any other. All of it is derived from the runs.

use std::sync::{Arc, Mutex};

use arc_base::{ObjectId, Result};
use arc_doc::Snapshot;
use arc_geom::Polyhedron;

use crate::network::Network;
use crate::run::{self, Derived, Domain, EndFrame};

/// The least turn between two runs that asks for an elbow, in radians.
const LEAST_TURN: f64 = 0.02;
/// The least difference of two sizes that asks for a taper, in meters.
const LEAST_STEP: f64 = 5.0e-4;

/// What joins two runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JointKind {
    /// Two runs of one size, straight on.
    Coupling,
    /// Two runs of one size at an angle.
    Elbow,
    /// Two runs of different sizes.
    Transition,
    /// A run that ends on the body of another.
    Tee,
}

/// A piece between two runs.
#[derive(Debug, Clone)]
pub struct Joint {
    /// What it is.
    pub kind: JointKind,
    /// The run it belongs to: the branch of a tee, the smaller run of a transition.
    pub run: Derived,
    /// The end of that run it is at (0 start, 1 end).
    pub end: usize,
    /// The other run.
    pub other: Derived,
    /// The end of the other run; `None` for a tee.
    pub other_end: Option<usize>,
    /// The direction of the other run where a tee stands on it.
    along: [f64; 3],
    /// The number of the fitting of the network it is ([`crate::network::Fitting::index`]) and
    /// the run that fitting is of; `None` for a coupling.
    pub fitting: Option<(ObjectId, usize)>,
    /// The turn, in radians.
    pub angle: f64,
    /// The length along its run, in meters.
    pub length: f64,
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn on(p: [f64; 3], d: [f64; 3], s: f64) -> [f64; 3] {
    std::array::from_fn(|k| p[k] + d[k] * s)
}

/// The distance from the center of the convex or star-shaped `outline` to its edge at `angle`.
fn reach(outline: &[[f64; 2]], angle: f64) -> f64 {
    let (s, c) = angle.sin_cos();
    let mut best: f64 = 0.0;
    for (k, a) in outline.iter().enumerate() {
        let Some(b) = outline.get((k + 1) % outline.len()) else {
            continue;
        };
        // The place on the edge that lies on the ray.
        let (da, db) = (a[1] * c - a[0] * s, b[1] * c - b[0] * s);
        if (da > 0.0) == (db > 0.0) {
            continue;
        }
        let t = da / (da - db);
        let far = (a[0] + (b[0] - a[0]) * t) * c + (a[1] + (b[1] - a[1]) * t) * s;
        best = best.max(far);
    }
    best
}

/// The angles at which the corners of `a` and `b` are seen from their centers.
fn angles(a: &[[f64; 2]], b: &[[f64; 2]]) -> Vec<f64> {
    let mut out: Vec<f64> = a.iter().chain(b).map(|p| p[1].atan2(p[0])).collect();
    out.sort_by(f64::total_cmp);
    out.dedup_by(|x, y| (*x - *y).abs() < 1.0e-3);
    out
}

impl Joint {
    fn frame(&self) -> Option<EndFrame> {
        self.run.run.end_frame(self.run.base, self.end)
    }

    /// The length of its run that the piece takes the place of, in meters.
    #[must_use]
    pub fn takes(&self) -> f64 {
        match self.kind {
            JointKind::Coupling | JointKind::Elbow => 0.0,
            JointKind::Transition => self.length,
            JointKind::Tee => self
                .frame()
                .map_or(0.0, |f| self.half_of_other(f.inward).min(self.room())),
        }
    }

    /// The most a piece takes of its run.
    fn room(&self) -> f64 {
        self.run.run.length() / 2.0
    }

    /// The distance from the centerline of the other run to its surface in the direction `to`.
    fn half_of_other(&self, to: [f64; 3]) -> f64 {
        let (across, up) = run::frame(self.along);
        let (x, y) = (dot(to, across), dot(to, up));
        let level = x.hypot(y);
        if level < 0.2 {
            return 0.0;
        }
        reach(&self.other.run.outline(0.0), y.atan2(x)) / level
    }

    /// The solids of the piece in project coordinates; none for a tray that meets another, or
    /// where the run is too short for it.
    ///
    /// # Errors
    /// The solid kernel's errors.
    pub fn solids(&self) -> Result<Vec<Polyhedron>> {
        let Some(f) = self.frame() else {
            return Ok(Vec::new());
        };
        let own = &self.run.run;
        let large = matches!(own.domain, Domain::Duct | Domain::Tray);
        let mut out = Vec::new();
        match self.kind {
            JointKind::Coupling | JointKind::Elbow => {
                let Some(g) = self
                    .other_end
                    .and_then(|end| self.other.run.end_frame(self.other.base, end))
                else {
                    return Ok(out);
                };
                let grow = if large { 0.02 } else { 0.004 };
                let path = [
                    on(f.point, f.inward, self.length / 2.0),
                    f.point,
                    on(f.point, g.inward, self.length / 2.0),
                ];
                // The run comes to the joint against the direction into its body.
                let path = if self.kind == JointKind::Coupling {
                    vec![path[0], path[2]]
                } else {
                    path.to_vec()
                };
                if let Some(solid) = run::sweep_from(&path, &own.outline(grow), Some(f.across)) {
                    out.push(solid?);
                }
            }
            JointKind::Transition => {
                let from = self.other.run.outline(0.0);
                let to = own.outline(0.002);
                let g = self
                    .other_end
                    .and_then(|end| self.other.run.end_frame(self.other.base, end));
                let across = g.map_or(f.across, |g| g.across);
                let far = on(f.point, f.inward, self.length);
                out.push(taper(
                    (f.point, across, &from),
                    (far, f.across, &to),
                    f.inward,
                )?);
            }
            JointKind::Tee if own.domain == Domain::Tray => {}
            JointKind::Tee => {
                let half = self.half_of_other(f.inward);
                if half + self.length > own.length() {
                    return Ok(out);
                }
                let foot = on(f.point, f.inward, half);
                let head = on(foot, f.inward, self.length);
                if own.domain == Domain::Duct {
                    let (from, to) = (own.outline(self.length / 2.0), own.outline(0.002));
                    out.push(taper(
                        (foot, f.across, &from),
                        (head, f.across, &to),
                        f.inward,
                    )?);
                    return Ok(out);
                }
                let body = [
                    on(f.point, self.along, -self.length),
                    on(f.point, self.along, self.length),
                ];
                for (path, outline, across) in [
                    ([f.point, head], own.outline(0.004), Some(f.across)),
                    (body, self.other.run.outline(0.004), None),
                ] {
                    if let Some(solid) = run::sweep_from(&path, &outline, across) {
                        out.push(solid?);
                    }
                }
            }
        }
        Ok(out)
    }
}

/// A cross section of a taper: its center, its direction across and its outline.
type Section<'a> = ([f64; 3], [f64; 3], &'a [[f64; 2]]);

/// The solid between two outlines that both stand across `along`.
fn taper(a: Section<'_>, b: Section<'_>, along: [f64; 3]) -> Result<Polyhedron> {
    let turns = angles(a.2, b.2);
    let ring = |(center, across, outline): Section<'_>| {
        // Square to the direction, whatever the frame of the other run is.
        let across = run::square_to(across, along);
        let up = run::cross(along, across);
        turns
            .iter()
            .map(|t| {
                let r = reach(outline, *t);
                on(on(center, across, r * t.cos()), up, r * t.sin())
            })
            .collect::<Vec<_>>()
    };
    let (low, high) = (ring(a), ring(b));
    let n = low.len();
    let vertices: Vec<[f64; 3]> = low.into_iter().chain(high).collect();
    let mut loops = vec![(0..n).rev().collect::<Vec<_>>(), (n..2 * n).collect()];
    for k in 0..n {
        let next = (k + 1) % n;
        loops.push(vec![k, next, n + next]);
        loops.push(vec![k, n + next, n + k]);
    }
    run::solid(&vertices, &loops)
}

/// The length of the piece of `kind` on `own`, beside `other`.
fn length(kind: JointKind, own: &Derived, other: &Derived) -> f64 {
    let ((w, h), (ow, oh)) = (own.run.outer(), other.run.outer());
    let large = matches!(own.run.domain, Domain::Duct | Domain::Tray);
    match kind {
        JointKind::Coupling if large => 0.06,
        JointKind::Coupling => w.clamp(0.04, 0.3),
        JointKind::Elbow => 1.5 * w.max(h),
        // The sides of a taper lean by about 15 degrees.
        JointKind::Transition => {
            let step = (ow - w).abs().max((oh - h).abs()) / 2.0;
            let wished = if large { 4.0 * step } else { 2.0 * step };
            wished
                .max(if large { 0.1 } else { 0.03 })
                .min(own.run.length() / 2.0)
        }
        JointKind::Tee if large => 0.1,
        JointKind::Tee => (0.75 * w).max(0.02),
    }
}

fn derive(snapshot: &Snapshot) -> Vec<Joint> {
    let net = Network::of(snapshot);
    let run_of = |id: ObjectId| net.runs.iter().find(|d| d.id == id);
    let mut out = Vec::new();
    for (i, j) in &net.links {
        let (Some(a), Some(b)) = (net.ports.get(*i), net.ports.get(*j)) else {
            continue;
        };
        if a.connector || b.connector {
            continue;
        }
        let (Some(first), Some(second)) = (run_of(a.element), run_of(b.element)) else {
            continue;
        };
        let (Some(f), Some(g)) = (
            first.run.end_frame(first.base, a.index),
            second.run.end_frame(second.base, b.index),
        ) else {
            continue;
        };
        let angle = (-dot(f.inward, g.inward)).clamp(-1.0, 1.0).acos();
        let kind = if steps(first, second) {
            JointKind::Transition
        } else if angle > LEAST_TURN {
            JointKind::Elbow
        } else {
            JointKind::Coupling
        };
        let fitting =
            (kind != JointKind::Coupling).then(|| (first.id, first.run.path.len() + a.index));
        let area = |d: &Derived| d.run.outer().0 * d.run.outer().1;
        let (own, other) = if kind == JointKind::Transition && area(first) > area(second) {
            ((second, b.index), (first, a.index))
        } else {
            ((first, a.index), (second, b.index))
        };
        out.push(Joint {
            kind,
            length: length(kind, own.0, other.0),
            run: own.0.clone(),
            end: own.1,
            other: other.0.clone(),
            other_end: Some(other.1),
            along: f.inward,
            fitting,
            angle,
        });
    }
    for (i, main) in &net.tees {
        let Some(port) = net.ports.get(*i) else {
            continue;
        };
        let (Some(own), Some(other)) = (run_of(port.element), run_of(*main)) else {
            continue;
        };
        // The segment of the other run it stands on.
        let nearest = other
            .world_path()
            .windows(2)
            .filter_map(|w| {
                let (_, gap) = run::nearest_on_segment(port.point, w[0], w[1]);
                let length = run::distance(w[0], w[1]);
                (length > 0.0).then(|| (gap, std::array::from_fn(|k| (w[1][k] - w[0][k]) / length)))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, along)) = nearest else {
            continue;
        };
        out.push(Joint {
            kind: JointKind::Tee,
            length: length(JointKind::Tee, own, other),
            run: own.clone(),
            end: port.index,
            other: other.clone(),
            other_end: None,
            along,
            fitting: Some((own.id, own.run.path.len() + 2 + port.index)),
            angle: std::f64::consts::FRAC_PI_2,
        });
    }
    out
}

/// Whether the sections of two runs differ.
pub(crate) fn steps(a: &Derived, b: &Derived) -> bool {
    let ((w, h), (ow, oh)) = (a.run.outer(), b.run.outer());
    (w - ow).abs() > LEAST_STEP || (h - oh).abs() > LEAST_STEP || a.run.shape != b.run.shape
}

/// The joints of the last snapshot asked about.
static CACHE: Mutex<Option<(Snapshot, Arc<Vec<Joint>>)>> = Mutex::new(None);

/// Every piece between runs of the document.
#[must_use]
pub fn joints(snapshot: &Snapshot) -> Arc<Vec<Joint>> {
    if let Ok(guard) = CACHE.lock()
        && let Some((cached, found)) = guard.as_ref()
        && cached.ptr_eq(snapshot)
    {
        return Arc::clone(found);
    }
    let found = Arc::new(derive(snapshot));
    if let Ok(mut guard) = CACHE.lock() {
        *guard = Some((snapshot.clone(), Arc::clone(&found)));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ray_ends_on_the_outline() {
        let rect = [[-0.2, -0.1], [0.2, -0.1], [0.2, 0.1], [-0.2, 0.1]];
        assert!((reach(&rect, 0.0) - 0.2).abs() < 1.0e-9);
        assert!((reach(&rect, std::f64::consts::FRAC_PI_2) - 0.1).abs() < 1.0e-9);
    }

    #[test]
    fn a_taper_between_rectangles_has_the_volume_of_its_frustum() {
        let square = |h: f64| [[-h, -h], [h, -h], [h, h], [-h, h]];
        let (a, b) = (square(0.2), square(0.1));
        let along = [1.0, 0.0, 0.0];
        let solid = taper(
            ([0.0; 3], [0.0, 1.0, 0.0], &a),
            ([0.3, 0.0, 0.0], [0.0, 1.0, 0.0], &b),
            along,
        )
        .unwrap();
        // h / 3 * (A + B + sqrt(A B))
        let volume = 0.1 * (0.16 + 0.04 + 0.08);
        assert!((solid.volume() - volume).abs() < 1.0e-9);
    }
}
