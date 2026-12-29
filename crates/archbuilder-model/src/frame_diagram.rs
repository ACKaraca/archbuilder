//! The results of a frame analysis as lines in space: force diagrams on the members, the bent
//! shape, the stress and the reactions. Everything is derived from a [`Solved`] frame; nothing
//! is stored in the document.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_base::math::{Point3, Vector3};
use arc_doc::Snapshot;

use crate::analytical::{self, Model};
use crate::frame::{self, Along, Solution, Station};

/// What a diagram shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Quantity {
    /// The bending moment, N m, drawn on the side in tension.
    #[default]
    Moment,
    /// The shear force, N.
    Shear,
    /// The axial force, N; positive in tension.
    Axial,
    /// The bent shape, m.
    Deflection,
    /// The largest normal stress of axial force and bending together, Pa.
    Stress,
    /// The forces of the supports, N.
    Reactions,
}

impl Quantity {
    /// All of them, in the order they are offered.
    pub const ALL: [Self; 6] = [
        Self::Moment,
        Self::Shear,
        Self::Axial,
        Self::Deflection,
        Self::Stress,
        Self::Reactions,
    ];
}

/// The length of the largest ordinate, as a part of the size of the frame.
const LARGEST: f64 = 0.06;
/// A diagram in the weaker plane is drawn from this part of the largest value on.
const LEAST: f64 = 0.02;
/// The colors the stress is drawn in.
const LEVELS: u8 = 8;

/// An analyzed frame.
#[derive(Debug, Clone)]
pub struct Solved {
    model: Model,
    solution: Solution,
    /// Loads that found nothing to act on.
    pub idle: Vec<ObjectId>,
    size: f64,
}

/// The color of a line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tone {
    /// The axis of a member.
    Axis,
    /// Positive values.
    Positive,
    /// Negative values.
    Negative,
    /// A part of the largest value, 0 to 1.
    Level(f64),
}

/// A diagram.
#[derive(Debug, Clone, Default)]
pub struct Diagram {
    /// The lines.
    pub lines: Vec<(Vec<Point3>, Tone)>,
    /// The values written at the lines, the largest first, in SI units.
    pub values: Vec<(Point3, f64)>,
    /// The largest size of a value.
    pub peak: f64,
}

/// Analyzes the frame of `snapshot` under one case, a combination, or all cases together; `None`
/// when there is no frame, it is too large or it can move.
#[must_use]
pub fn solve(
    snapshot: &Snapshot,
    case: Option<ObjectId>,
    combination: Option<ObjectId>,
) -> Option<Solved> {
    let (model, frame, idle) = analytical::frame(snapshot, case, combination);
    let solution = frame::solve(&frame)?;
    let bound = |pick: fn(f64, f64) -> f64, from: f64| {
        let first = [from; 3];
        model.nodes.iter().fold(first, |m, p| {
            [pick(m[0], p.x), pick(m[1], p.y), pick(m[2], p.z)]
        })
    };
    let (lo, hi) = (bound(f64::min, f64::MAX), bound(f64::max, f64::MIN));
    let size = Vector3::new(hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]).norm();
    Some(Solved {
        model,
        solution,
        idle,
        size: size.max(1.0),
    })
}

/// The point and value of the largest size for each element.
type Largest = BTreeMap<ObjectId, (Point3, f64)>;

fn keep(largest: &mut Largest, source: ObjectId, at: Point3, value: f64) {
    let slot = largest.entry(source).or_insert((at, value));
    if value.abs() > slot.1.abs() {
        *slot = (at, value);
    }
}

/// The value with the sense of the world: for a plane that stands, positive is a sagging moment
/// and a shear that lifts the start, whichever way the depth points.
fn upright(value: f64, plane: &Vector3) -> f64 {
    if plane.z < -0.5 { -value } else { value }
}

impl Solved {
    /// The members with their ends and what is along them.
    pub(crate) fn members(
        &self,
    ) -> impl Iterator<Item = (&analytical::Element, [Point3; 2], &Along)> {
        let node = |n: usize| self.model.nodes.get(n).copied();
        self.model
            .members
            .iter()
            .zip(&self.solution.along)
            .filter_map(move |(m, along)| Some((m, [node(m.a)?, node(m.b)?], along)))
    }

    /// The forces along the members made of the element `source`, each with the value that says
    /// whether its depth points up (1) or down (-1), by which a moment in it sags.
    pub fn along_of(&self, source: ObjectId) -> impl Iterator<Item = (&Station, f64)> {
        self.members()
            .filter(move |(m, ..)| m.source == source)
            .flat_map(|(_, _, along)| {
                let sense = upright(1.0, &along.planes[1]);
                along.stations.iter().map(move |s| (s, sense))
            })
    }

    /// The diagram of `quantity`, its ordinates `scale` times their usual size.
    #[must_use]
    pub fn diagram(&self, quantity: Quantity, scale: f64) -> Diagram {
        let mut out = match quantity {
            Quantity::Moment => self.forces(scale, |s, k| (s.moment[k], -1.0)),
            Quantity::Shear => self.forces(scale, |s, k| (s.shear[k], 1.0)),
            // Along the depth only.
            Quantity::Axial => self.forces(scale, |s, k| (if k == 1 { s.axial } else { 0.0 }, 0.0)),
            Quantity::Deflection => self.bent(scale),
            Quantity::Stress => self.stress(),
            Quantity::Reactions => self.reactions(scale),
        };
        out.values.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
        out
    }

    /// Combs on the members: `value` gives a value in the plane of the width (0) or the depth (1)
    /// and the side it is drawn on; side 0 is a value without a sense in the plane.
    fn forces(&self, scale: f64, value: impl Fn(&Station, usize) -> (f64, f64)) -> Diagram {
        let mut out = Diagram::default();
        for (_, _, along) in self.members() {
            for s in &along.stations {
                out.peak = out.peak.max(value(s, 0).0.abs()).max(value(s, 1).0.abs());
            }
        }
        let long = LARGEST * self.size * scale / out.peak.max(1.0e-9);
        let mut largest = Largest::new();
        for (m, [a, b], along) in self.members() {
            out.lines.push((vec![a, b], Tone::Axis));
            for (k, plane) in along.planes.iter().enumerate() {
                let points: Vec<(Point3, Point3, f64)> = stations(a, b, along)
                    .map(|(p, s)| {
                        let (v, side) = value(s, k);
                        let (offset, shown) = if side == 0.0 {
                            (v, v)
                        } else {
                            (v * side, upright(v, plane))
                        };
                        (p, p + plane * (offset * long), shown)
                    })
                    .collect();
                if points.iter().all(|p| p.2.abs() < LEAST * out.peak) {
                    continue;
                }
                for (_, end, shown) in &points {
                    keep(&mut largest, m.source, *end, *shown);
                }
                for (tone, sense) in [(Tone::Positive, 1.0), (Tone::Negative, -1.0)] {
                    comb(&mut out.lines, &points, tone, sense);
                }
            }
        }
        out.values = largest.into_values().collect();
        out
    }

    fn bent(&self, scale: f64) -> Diagram {
        let mut out = Diagram::default();
        for (_, _, along) in self.members() {
            for s in &along.stations {
                out.peak = out.peak.max(s.moved.norm());
            }
        }
        let long = LARGEST * self.size * scale / out.peak.max(1.0e-9);
        let mut largest = Largest::new();
        for (m, [a, b], along) in self.members() {
            out.lines.push((vec![a, b], Tone::Axis));
            let line: Vec<Point3> = stations(a, b, along)
                .map(|(p, s)| {
                    let at = p + s.moved * long;
                    keep(&mut largest, m.source, at, s.moved.norm());
                    at
                })
                .collect();
            out.lines.push((line, Tone::Positive));
        }
        out.values = largest.into_values().collect();
        out
    }

    fn stress(&self) -> Diagram {
        let mut out = Diagram::default();
        let mut largest = Largest::new();
        let mut members = Vec::new();
        for (m, [a, b], along) in self.members() {
            let p = m.section.properties();
            let far = m
                .section
                .loops()
                .iter()
                .flatten()
                .fold([0.0_f64; 2], |far, q| {
                    [
                        far[0].max((q[0] - p.centroid[0]).abs()),
                        far[1].max((q[1] - p.centroid[1]).abs()),
                    ]
                });
            let part = |load: f64, over: f64| if over > 0.0 { load.abs() / over } else { 0.0 };
            let line: Vec<(Point3, f64)> = stations(a, b, along)
                .map(|(at, s)| {
                    let stress = part(s.axial, p.area)
                        + part(s.moment[0] * far[0], p.iz)
                        + part(s.moment[1] * far[1], p.iy);
                    keep(&mut largest, m.source, at, stress);
                    out.peak = out.peak.max(stress);
                    (at, stress)
                })
                .collect();
            members.push(line);
        }
        let level = |v: f64| {
            let steps = f64::from(LEVELS);
            (v / out.peak.max(1.0e-9) * steps).round() / steps
        };
        let mut lines: Vec<(Vec<Point3>, Tone)> = Vec::new();
        for line in members {
            let mut last = None;
            for (p, q) in line.iter().zip(line.iter().skip(1)) {
                let tone = level(f64::midpoint(p.1, q.1));
                match lines.last_mut().filter(|_| last == Some(tone)) {
                    Some(run) => run.0.push(q.0),
                    None => lines.push((vec![p.0, q.0], Tone::Level(tone))),
                }
                last = Some(tone);
            }
        }
        out.lines = lines;
        out.values = largest.into_values().collect();
        out
    }

    fn reactions(&self, scale: f64) -> Diagram {
        let mut out = Diagram::default();
        let supports = || self.model.supports.iter().zip(&self.solution.reactions);
        out.peak = supports().map(|(_, f)| f.norm()).fold(0.0, f64::max);
        let long = 1.5 * LARGEST * self.size * scale / out.peak.max(1.0e-9);
        for (_, ends, _) in self.members() {
            out.lines.push((ends.to_vec(), Tone::Axis));
        }
        for (support, force) in supports() {
            let Some(to) = self.model.nodes.get(support.node) else {
                continue;
            };
            if force.norm() < LEAST * out.peak {
                continue;
            }
            let from = to - force * long;
            let back = (from - to) * 0.2;
            let aside = Vector3::new(back.z, back.x, back.y).cross(&back);
            let aside = aside.try_normalize(1.0e-12).unwrap_or_default() * (0.4 * back.norm());
            let tone = if force.z < 0.0 {
                Tone::Negative
            } else {
                Tone::Positive
            };
            out.lines.push((
                vec![from, *to, to + back + aside, to + back - aside, *to],
                tone,
            ));
            out.values.push((from, force.norm()));
        }
        out
    }
}

/// The stations of a member with their places on its axis.
fn stations(a: Point3, b: Point3, along: &Along) -> impl Iterator<Item = (Point3, &Station)> {
    (0_u8..).zip(&along.stations).map(move |(k, s)| {
        let t = f64::from(k) / f64::from(frame::PARTS);
        (a + (b - a) * t, s)
    })
}

/// The runs of `points` with values of one sense, each as one line: along the ends and down to
/// the axis at every station.
fn comb(
    lines: &mut Vec<(Vec<Point3>, Tone)>,
    points: &[(Point3, Point3, f64)],
    tone: Tone,
    sense: f64,
) {
    let has = |p: &(Point3, Point3, f64)| p.2 * sense > 0.0;
    for run in points.chunk_by(|p, q| has(p) == has(q)) {
        if !run.first().is_some_and(has) {
            continue;
        }
        let mut line: Vec<Point3> = Vec::with_capacity(4 * run.len());
        for (foot, end, _) in run {
            line.extend([*end, *foot, *end]);
        }
        lines.push((line, tone));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comb_is_cut_where_the_value_changes_its_sense() {
        let at = |x: f64, v: f64| (Point3::new(x, 0.0, 0.0), Point3::new(x, 0.0, v), v);
        let points = [at(0.0, -2.0), at(1.0, 1.0), at(2.0, 3.0), at(3.0, -1.0)];
        let mut lines = Vec::new();
        comb(&mut lines, &points, Tone::Positive, 1.0);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].0.len(), 6);
        lines.clear();
        comb(&mut lines, &points, Tone::Negative, -1.0);
        assert_eq!(lines.len(), 2);
    }
}
