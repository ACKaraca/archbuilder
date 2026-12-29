//! How the ground is shaped by what is laid into it: a level pad, the pit of an excavation and the
//! bed of a road. Each is a ring with a height at every corner, faces inside the ring, a working
//! space around it and a bank that rises or falls from there to the ground as it is.

use arc_base::{Error, ObjectId, Result};
use arc_doc::{Object, Snapshot};

use crate::error::codes;
use crate::terrain::{Piece, Plane};
use crate::topo::{self, Earthwork, MAX_PIECES, SLIVER, above, area, clip, split, through};
use crate::types::{FLOOR, FOUNDATION, TERRAIN, WALL};
use crate::{bodies, foundation, layered, spatial, structural};

type P = [f64; 2];

/// The range of the working space around a pit, in meters.
pub const SPACE_RANGE: (f64, f64) = (0.0, 20.0);
/// The range of the run of a bank per meter of its height; 0 is upright.
pub const BATTER_RANGE: (f64, f64) = (0.0, 10.0);
/// The range of the height of one step of a bank, in meters; 0 for a bank without steps.
pub const BENCH_HEIGHT_RANGE: (f64, f64) = (0.0, 20.0);
/// The lowest step of a bank that has steps, in meters.
pub const LEAST_BENCH: f64 = 0.3;
/// The range of the width of the level part of a step, in meters.
pub const BENCH_WIDTH_RANGE: (f64, f64) = (0.0, 20.0);
/// The range of the width of a ramp into a pit, in meters; 0 for none.
pub const RAMP_WIDTH_RANGE: (f64, f64) = (0.0, 30.0);
/// The range of the slope of a ramp into a pit, as rise over run.
pub const RAMP_GRADE_RANGE: (f64, f64) = (0.02, 0.5);
/// The farthest a bank reaches from its foot, in meters.
const MAX_REACH: f64 = 80.0;
/// The turn of one facet of the bank around a corner, in radians.
const FACET: f64 = std::f64::consts::FRAC_PI_8;

/// What is laid into the ground.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// The outline with the height of each corner, counterclockwise.
    pub ring: Vec<[f64; 3]>,
    /// The convex pieces inside the ring, with the plane of each.
    pub faces: Vec<(Vec<P>, Plane)>,
    /// How far the foot of the bank stands off the ring, at the height of the ring.
    pub space: f64,
    /// The run of the bank per meter of height; 0 leaves the edge upright.
    pub batter: f64,
    /// The height of each step of the bank and the width of its level part; `None` for a bank
    /// without steps.
    pub bench: Option<[f64; 2]>,
}

/// One band around the ring: how far its two edges stand off it, and how far the bank has risen
/// at each; no rise for the level working space.
type Band = ((f64, f64), Option<(f64, f64)>);

/// A convex part of the ground beside the ring: level with it, or a bank of which the ground
/// keeps what lies between the plane that rises and the one that falls.
struct Side {
    points: Vec<P>,
    kind: Kind,
}

enum Kind {
    Flat(Plane),
    Bank { up: Plane, down: Plane },
}

fn bounds(points: &[P]) -> [f64; 4] {
    points.iter().fold(
        [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ],
        |b, p| {
            [
                b[0].min(p[0]),
                b[1].min(p[1]),
                b[2].max(p[0]),
                b[3].max(p[1]),
            ]
        },
    )
}

fn apart(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a[0] > b[2] || b[0] > a[2] || a[1] > b[3] || b[1] > a[3]
}

/// The part of the ground around one corner or beside one edge between the distances `from` and
/// `to`: `at` gives the point at a distance on the first and on the second bounding line, with
/// the height of the ring there; a bank rises or falls between the two heights `rise`.
fn strip(
    at: &dyn Fn(f64, bool) -> [f64; 3],
    (from, to): (f64, f64),
    rise: Option<(f64, f64)>,
) -> Option<Side> {
    let corner = |d: f64, second: bool, sign: f64| {
        let p = at(d, second);
        let up = rise.map_or(0.0, |(low, high)| {
            low + (high - low) * (d - from) / (to - from)
        });
        [p[0], p[1], p[2] + sign * up]
    };
    let far = |sign| {
        (
            corner(to, false, sign),
            corner(to, true, sign),
            corner(from, false, sign),
            corner(from, true, sign),
        )
    };
    let plan = |p: [f64; 3]| [p[0], p[1]];
    let (a, b, c, d) = far(1.0);
    let mut points = vec![plan(c), plan(a), plan(b), plan(d)];
    points.dedup_by(|p, q| (p[0] - q[0]).hypot(p[1] - q[1]) < 1.0e-6);
    if from <= 1.0e-6 && plan(c) == plan(d) && points.len() > 3 {
        points.pop();
    }
    if points.len() < 3 || area(&points).abs() <= SLIVER {
        return None;
    }
    if area(&points) < 0.0 {
        points.reverse();
    }
    let plane = |sign| {
        let (a, b, c, _) = far(sign);
        through(a, b, c)
    };
    Some(Side {
        points,
        kind: if rise.is_some() {
            Kind::Bank {
                up: plane(1.0),
                down: plane(-1.0),
            }
        } else {
            Kind::Flat(plane(0.0))
        },
    })
}

impl Shape {
    /// The bands around the ring for a bank as `high` as that.
    fn bands(&self, high: f64) -> Vec<Band> {
        let mut out: Vec<Band> = Vec::new();
        if self.space > 0.0 {
            out.push(((0.0, self.space), None));
        }
        let Some([height, width]) = self.bench.filter(|b| b[0] >= LEAST_BENCH) else {
            let reach = (high * self.batter).min(MAX_REACH);
            if reach > 0.0 {
                let rise = reach / self.batter;
                out.push(((self.space, self.space + reach), Some((0.0, rise))));
            }
            return out;
        };
        let (mut at, mut risen) = (self.space, 0.0);
        while risen < high && at < self.space + MAX_REACH {
            let foot = at + height * self.batter;
            if foot > at {
                out.push(((at, foot), Some((risen, risen + height))));
            }
            risen += height;
            at = foot + width;
            if at > foot {
                out.push(((foot, at), Some((risen, risen))));
            }
        }
        out
    }

    /// What lies beside the ring up to the end of a bank as `high` as that.
    fn sides(&self, high: f64) -> Vec<Side> {
        let n = self.ring.len();
        let edge = |k: usize| -> Option<([f64; 3], [f64; 3], P)> {
            let (a, b) = (*self.ring.get(k % n)?, *self.ring.get((k + 1) % n)?);
            let length = (b[0] - a[0]).hypot(b[1] - a[1]);
            // Counterclockwise, the outside is on the right.
            (length > 1.0e-9).then(|| (a, b, [(b[1] - a[1]) / length, (a[0] - b[0]) / length]))
        };
        let edges: Vec<_> = (0..n).filter_map(edge).collect();
        let bands = self.bands(high);
        let mut out = Vec::new();
        for (k, (a, b, normal)) in edges.iter().enumerate() {
            let beside = |d: f64, second: bool| {
                let p = if second { b } else { a };
                [p[0] + normal[0] * d, p[1] + normal[1] * d, p[2]]
            };
            out.extend(
                bands
                    .iter()
                    .filter_map(|(band, rise)| strip(&beside, *band, *rise)),
            );
            let Some((_, _, next)) = edges.get((k + 1) % edges.len()) else {
                continue;
            };
            let turn = (normal[0] * next[1] - normal[1] * next[0])
                .atan2(normal[0] * next[0] + normal[1] * next[1]);
            if turn < 1.0e-6 {
                continue;
            }
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "at most 8 facets of half a turn"
            )]
            let facets = (turn / FACET).ceil().clamp(1.0, 8.0) as u32;
            for i in 0..facets {
                let around = |d: f64, second: bool| {
                    let angle = turn * f64::from(i + u32::from(second)) / f64::from(facets);
                    let (sin, cos) = angle.sin_cos();
                    let r = [
                        normal[0] * cos - normal[1] * sin,
                        normal[0] * sin + normal[1] * cos,
                    ];
                    [b[0] + r[0] * d, b[1] + r[1] * d, b[2]]
                };
                out.extend(
                    bands
                        .iter()
                        .filter_map(|(band, rise)| strip(&around, *band, *rise)),
                );
            }
        }
        out
    }

    /// Lays the shape into the ground `rest` and moves what it makes final to `done`, which
    /// nothing laid later changes.
    ///
    /// # Errors
    /// `ab.model.terrain_invalid` when the ground falls into too many pieces.
    pub(crate) fn lay(&self, rest: &mut Vec<Piece>, done: &mut Vec<Piece>) -> Result<Earthwork> {
        let mut work = Earthwork::default();
        let heights = |z: &mut dyn Iterator<Item = f64>| {
            z.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| {
                (lo.min(z), hi.max(z))
            })
        };
        let ground = heights(
            &mut rest
                .iter()
                .flat_map(|p| p.points.iter().map(|&q| p.plane.z(q))),
        );
        let own = heights(&mut self.ring.iter().map(|p| p[2]));
        let high = (ground.1 - own.0).max(own.1 - ground.0).max(0.0);
        // The banks first: where one lies over the shape itself, its own faces count.
        let (flats, banks): (Vec<_>, Vec<_>) = self
            .sides(high)
            .into_iter()
            .partition(|s| matches!(s.kind, Kind::Flat(_)));
        for side in &banks {
            if let Kind::Bank { up, down } = &side.kind {
                bank(rest, &side.points, (up, down), &mut work);
                full(rest, done)?;
            }
        }
        for (cutter, plane) in &self.faces {
            face(rest, done, (cutter, plane), &mut work);
            full(rest, done)?;
        }
        for side in &flats {
            if let Kind::Flat(plane) = &side.kind {
                face(rest, done, (&side.points, plane), &mut work);
                full(rest, done)?;
            }
        }
        Ok(work)
    }
}

/// The kinds of element an excavation is made for.
pub const DUG: [&str; 3] = [FOUNDATION, WALL, FLOOR];
/// How far a body stands in the ground at least, to be dug for, in meters.
const SUNK: f64 = 0.05;

/// The outlines of `object` in plan with the elevation of its underside. Piles are bored, not dug
/// for: a pile has none and a cap has only its own.
fn feet(snapshot: &Snapshot, object: &Object) -> Vec<(Vec<P>, f64)> {
    if spatial::type_of(snapshot, object.id).as_deref() != Some(FOUNDATION) {
        return bodies::prisms(snapshot, object)
            .unwrap_or_default()
            .into_iter()
            .map(|p| (p.outline, p.z.0))
            .collect();
    }
    let (Some(data), Some(body)) = (
        foundation::Foundation::from_values(&object.values),
        structural::plain_body(snapshot, object),
    ) else {
        return Vec::new();
    };
    match data.kind {
        foundation::FoundationKind::Pile => Vec::new(),
        foundation::FoundationKind::PileCap => body
            .outlines
            .into_iter()
            .take(1)
            .map(|o| (o, body.z.0 + data.pile_length))
            .collect(),
        _ => body.outlines.into_iter().map(|o| (o, body.z.0)).collect(),
    }
}

/// The pits for the bodies of `ids` that stand in the ground: the outlines around those that
/// touch, each with the elevation of its lowest underside less `under`.
#[must_use]
pub fn pits(snapshot: &Snapshot, ids: &[ObjectId], under: f64) -> Vec<(Vec<P>, f64)> {
    let ground: Vec<Vec<Piece>> = spatial::objects(snapshot, TERRAIN)
        .iter()
        .filter_map(|t| topo::Terrain::from_values(&t.values)?.surface().ok())
        .collect();
    let ground: Vec<&[Piece]> = ground.iter().map(Vec::as_slice).collect();
    let sunk: Vec<(Vec<P>, f64)> = ids
        .iter()
        .filter_map(|id| spatial::get(snapshot, *id))
        .flat_map(|o| feet(snapshot, &o))
        .filter(|(outline, z)| {
            heights(&ground, outline).is_some_and(|h| h.iter().any(|g| g - z > SUNK))
        })
        .collect();
    layered::merged(sunk.iter().map(|(outline, _)| outline.as_slice()))
        .into_iter()
        .map(|pit| {
            let lowest = sunk
                .iter()
                .filter(|(outline, _)| middle(outline).is_some_and(|m| topo::contains(&pit, m)))
                .map(|(_, z)| *z)
                .fold(f64::INFINITY, f64::min);
            (pit, lowest - under)
        })
        .filter(|(_, z)| z.is_finite())
        .collect()
}

/// A point inside the polygon.
fn middle(outline: &[P]) -> Option<P> {
    let pad = topo::Pad::flat(outline.to_vec(), 0.0);
    let t = pad.triangles().ok()?.into_iter().next()?;
    Some([0, 1].map(|k| t.iter().map(|p| p[k]).sum::<f64>() / 3.0))
}

/// Whether the boxes around two outlines meet.
pub(crate) fn near(a: &[P], b: &[P]) -> bool {
    !apart(&bounds(a), &bounds(b))
}

fn full(rest: &[Piece], done: &[Piece]) -> Result<()> {
    if rest.len() + done.len() > MAX_PIECES {
        return Err(Error::new(codes::TERRAIN_INVALID));
    }
    Ok(())
}

const fn piece(points: Vec<P>, plane: Plane) -> Piece {
    Piece {
        points,
        plane,
        upper: None,
    }
}

/// Puts the plane over the ground inside `cutter`.
fn face(
    rest: &mut Vec<Piece>,
    done: &mut Vec<Piece>,
    (cutter, plane): (&[P], &Plane),
    work: &mut Earthwork,
) {
    let near = bounds(cutter);
    let mut next = Vec::with_capacity(rest.len());
    for old in rest.drain(..) {
        if apart(&bounds(&old.points), &near) {
            next.push(old);
            continue;
        }
        let (outside, inside) = split(&old.points, cutter);
        if inside.is_empty() {
            next.push(old);
            continue;
        }
        let over = |p: P| old.plane.z(p) - plane.z(p);
        work.cut += above(&inside, over);
        work.fill += above(&inside, |p| -over(p));
        work.area += area(&inside);
        done.push(piece(inside, *plane));
        next.extend(outside.into_iter().map(|points| piece(points, old.plane)));
    }
    *rest = next;
}

/// Cuts the ground inside `cutter` down to the plane that rises and fills it up to the one that
/// falls; the ground between them stays.
fn bank(rest: &mut Vec<Piece>, cutter: &[P], (up, down): (&Plane, &Plane), work: &mut Earthwork) {
    let near = bounds(cutter);
    let mut next = Vec::with_capacity(rest.len());
    for old in rest.drain(..) {
        if apart(&bounds(&old.points), &near) {
            next.push(old);
            continue;
        }
        let (outside, inside) = split(&old.points, cutter);
        let over = |p: P| old.plane.z(p) - up.z(p);
        let under = |p: P| down.z(p) - old.plane.z(p);
        let cut = clip(&inside, over);
        let fill = clip(&inside, under);
        // Ground the bank does not reach stays in one piece.
        if cut.is_empty() && fill.is_empty() {
            next.push(old);
            continue;
        }
        work.cut += above(&cut, over);
        work.fill += above(&fill, under);
        let kept = clip(&clip(&inside, |p| -over(p)), |p| -under(p));
        for (points, plane) in [(cut, *up), (fill, *down), (kept, old.plane)] {
            if !points.is_empty() {
                next.push(piece(points, plane));
            }
        }
        next.extend(outside.into_iter().map(|points| piece(points, old.plane)));
    }
    *rest = next;
}

/// The heights of `pieces` at `points`; a point off the ground takes that of the nearest one on
/// it. `None` when all are off it.
pub(crate) fn heights(pieces: &[&[Piece]], points: &[P]) -> Option<Vec<f64>> {
    let found: Vec<Option<f64>> = points
        .iter()
        .map(|&p| {
            pieces
                .iter()
                .flat_map(|g| g.iter())
                .find(|g| topo::contains(&g.points, p))
                .map(|g| g.plane.z(p))
        })
        .collect();
    let known = |k: usize| found.get(k).copied().flatten();
    (0..found.len())
        .map(|k| (0..found.len()).find_map(|d| known(k + d).or_else(|| known(k.checked_sub(d)?))))
        .collect()
}
