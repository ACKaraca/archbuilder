//! The loads that come down to the foundations and the pressure under them. Every piece of a floor
//! or a roof goes to the nearest column or wall that holds the level, down to the foundation it
//! stands on; the earthquake adds what the feet of the frame give. The pressure is linear under a
//! stiff footing, and what lifts leaves the rest to the part that stays.

use arc_base::ObjectId;
use arc_base::math::Vector3;
use arc_doc::Snapshot;

use super::{
    Building, GRAVITY, Load, NEAR, P, ROOF_WEIGHT, Rules, SNOW_SHARE, Slab, Swaying, Upright,
};
use crate::foundation::{self, Foundation, FoundationKind};
use crate::profile::Material as Grade;
use crate::types::{self, FOUNDATION};
use crate::{frame, phase, roof, spatial};

/// The least side of the pieces a floor is cut in, in meters, and the most pieces of one floor.
const PIECE: f64 = 0.5;
const PIECES: f64 = 10_000.0;
/// How far off the edge of a foundation something may still stand on it, in plan and in height.
const SLACK: P = [0.3, 1.5];
/// The two ways of the earthquake together: all of one and a part of the other.
const BOTH: [P; 8] = [
    [1.0, 0.3],
    [1.0, -0.3],
    [-1.0, 0.3],
    [-1.0, -0.3],
    [0.3, 1.0],
    [0.3, -1.0],
    [-0.3, 1.0],
    [-0.3, -1.0],
];

/// How a foundation does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// The ground takes it.
    Good,
    /// It presses more than the ground takes.
    Pressed,
    /// The earthquake would tip it over.
    Tips,
    /// It stands on piles: only the load is told.
    Piles,
}

impl Verdict {
    /// The name in command results.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Good => "good",
            Self::Pressed => "pressed",
            Self::Tips => "tips",
            Self::Piles => "piles",
        }
    }
}

/// A foundation and the ground under it.
#[derive(Debug, Clone, PartialEq)]
pub struct Bearing {
    /// The foundation.
    pub foundation: ObjectId,
    /// Its name.
    pub name: String,
    /// The area on the ground, in m².
    pub area: f64,
    /// The dead load with its own weight, the live load and the snow, in newtons.
    pub load: [f64; 3],
    /// The most pressure of the standing loads, in N/m².
    pub pressure: f64,
    /// The most pressure with the earthquake, in N/m²; 0 when it tips over.
    pub quake: f64,
    /// How it does.
    pub verdict: Verdict,
}

/// Whether `p` lies in the loops, those of openings being cut out.
fn inside(loops: &[Vec<P>], p: P) -> bool {
    loops
        .iter()
        .flat_map(|l| l.iter().zip(l.iter().cycle().skip(1)))
        .filter(|(a, b)| {
            (a[1] > p[1]) != (b[1] > p[1])
                && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        })
        .count()
        % 2
        == 1
}

/// The middles of the pieces of the loops and the area of one.
fn pieces(loops: &[Vec<P>]) -> (Vec<P>, f64) {
    let area = |l: &Vec<P>| crate::floor::signed_area(l).abs();
    let whole = loops.first().map_or(0.0, area) - loops.iter().skip(1).map(area).sum::<f64>();
    let points = || loops.iter().flatten();
    let [lo, hi] = points().fold([[f64::MAX; 2], [f64::MIN; 2]], |[lo, hi], p| {
        [
            [lo[0].min(p[0]), lo[1].min(p[1])],
            [hi[0].max(p[0]), hi[1].max(p[1])],
        ]
    });
    if whole <= 0.0 || whole.is_nan() {
        return (Vec::new(), 0.0);
    }
    let box_area = (hi[0] - lo[0]) * (hi[1] - lo[1]);
    // A narrow strip gets smaller pieces, so that some lie in it.
    let side = PIECE
        .min((whole / 16.0).sqrt())
        .max((box_area / PIECES).sqrt());
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "at most the number of pieces"
    )]
    let count = [0, 1].map(|i| ((hi[i] - lo[i]) / side).ceil().clamp(1.0, PIECES) as u32);
    let step = [0, 1].map(|i| (hi[i] - lo[i]) / f64::from(count[i]));
    let mut out = Vec::new();
    for i in 0..count[0] {
        for j in 0..count[1] {
            let p = [
                lo[0] + (f64::from(i) + 0.5) * step[0],
                lo[1] + (f64::from(j) + 0.5) * step[1],
            ];
            if inside(loops, p) {
                out.push(p);
            }
        }
    }
    #[expect(clippy::cast_precision_loss, reason = "at most the number of pieces")]
    let each = whole / (out.len() as f64).max(1.0);
    (out, each)
}

/// The loads of the floors and the roofs, with the snow where nothing is over them.
pub(super) fn loads(
    levels: &[f64],
    slabs: &[Slab],
    roofs: &[roof::Derived],
    rules: &Rules,
) -> Vec<Load> {
    let mut out = Vec::new();
    for slab in slabs {
        let covered = |p: P| {
            slabs
                .iter()
                .any(|s| s.level > slab.level && inside(&s.loops, p))
                || roofs.iter().any(|r| {
                    r.surface.top() > levels[slab.level]
                        && inside(std::slice::from_ref(&r.surface.outline), p)
                })
        };
        let (points, area) = pieces(&slab.loops);
        out.extend(points.into_iter().map(|at| Load {
            at,
            level: slab.level,
            dead: slab.dead * area,
            live: rules.live * area,
            snow: if covered(at) {
                0.0
            } else {
                super::snow_shape(0.0) * rules.snow * area
            },
        }));
    }
    for r in roofs {
        let Some(level) = super::nearest(levels, r.surface.base) else {
            continue;
        };
        for (slope, plane) in r.surface.slopes() {
            let lies = super::snow_shape(plane.grad[0].hypot(plane.grad[1])) * rules.snow;
            let (points, area) = pieces(&[slope]);
            out.extend(points.into_iter().map(|at| Load {
                at,
                level,
                dead: ROOF_WEIGHT * area,
                live: 0.0,
                snow: lies * area,
            }));
        }
    }
    out
}

/// What each column and wall brings down to its foot: dead, live and snow.
fn feet(b: &Building, uprights: &[Upright]) -> Vec<[f64; 3]> {
    let mut brought: Vec<[f64; 3]> = uprights.iter().map(|u| [u.weight, 0.0, 0.0]).collect();
    for (k, z) in b.levels.iter().enumerate().rev() {
        let under: Vec<usize> = (0..uprights.len())
            .filter(|i| uprights[*i].z[0] < z - 1.0 && uprights[*i].z[1] > z - NEAR)
            .collect();
        // What stands on this level has all of its own load by now.
        let standing = uprights
            .iter()
            .zip(&brought)
            .filter(|(u, _)| super::level_at(&b.levels, u.z[0]) == Some(k))
            .map(|(u, load)| (super::middle_of(u.ends), *load));
        let own = b
            .loads
            .iter()
            .filter(|l| l.level == k)
            .map(|l| (l.at, [l.dead, l.live, l.snow]));
        let all: Vec<(P, [f64; 3])> = own.chain(standing).collect();
        for (at, load) in all {
            let to = under.iter().copied().min_by(|i, j| {
                super::away(at, uprights[*i].ends).total_cmp(&super::away(at, uprights[*j].ends))
            });
            if let Some(slot) = to.and_then(|i| brought.get_mut(i)) {
                *slot = [0, 1, 2].map(|i| slot[i] + load[i]);
            }
        }
    }
    brought
}

/// A foundation as the ground sees it.
struct Base {
    id: ObjectId,
    name: String,
    piles: bool,
    rings: Vec<Vec<P>>,
    /// Bottom and top.
    z: P,
    weight: f64,
    area: f64,
    middle: P,
    /// The second moments of the area about its middle: of x, of y and of both.
    inertia: [f64; 3],
}

impl Base {
    fn of(snapshot: &Snapshot, object: &arc_doc::Object) -> Option<Self> {
        let d = Foundation::from_values(&object.values)?;
        // A retaining wall has a check of its own.
        if d.kind == FoundationKind::RetainingWall || phase::is_demolished(snapshot, object.id) {
            return None;
        }
        let body = foundation::body(snapshot, object)?;
        let piles = matches!(d.kind, FoundationKind::Pile | FoundationKind::PileCap);
        let mut rings = body.outlines;
        if d.kind == FoundationKind::PileCap {
            rings.truncate(1);
        }
        // About the origin first, then about the middle.
        let (mut area, mut first, mut second) = (0.0, [0.0; 2], [0.0; 3]);
        let near = *rings.first()?.first()?;
        for ring in &rings {
            let sign = crate::floor::signed_area(ring).signum();
            for (p, q) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                let (p, q) = (
                    [p[0] - near[0], p[1] - near[1]],
                    [q[0] - near[0], q[1] - near[1]],
                );
                let w = (p[0] * q[1] - q[0] * p[1]) * sign;
                area += w / 2.0;
                for i in 0..2 {
                    first[i] += w * (p[i] + q[i]) / 6.0;
                    second[i] += w * (p[i] * p[i] + p[i] * q[i] + q[i] * q[i]) / 12.0;
                }
                second[2] +=
                    w * (p[0] * q[1] + 2.0 * p[0] * p[1] + 2.0 * q[0] * q[1] + q[0] * p[1]) / 24.0;
            }
        }
        if area <= 0.0 || area.is_nan() {
            return None;
        }
        let c = first.map(|v| v / area);
        Some(Self {
            id: object.id,
            name: types::text(&object.values, types::foundation::NAME)
                .unwrap_or_default()
                .to_owned(),
            piles,
            rings,
            z: [body.z.0, body.z.1],
            weight: body.volume * Grade::Concrete.density() * GRAVITY,
            area,
            middle: [near[0] + c[0], near[1] + c[1]],
            inertia: [
                second[0] - area * c[0] * c[0],
                second[1] - area * c[1] * c[1],
                second[2] - area * c[0] * c[1],
            ],
        })
    }

    /// Whether something with its foot at `p` and the height `z` stands on it.
    fn holds(&self, p: P, z: f64) -> bool {
        (z - self.z[1]).abs() < SLACK[1]
            && self.rings.iter().any(|ring| {
                inside(std::slice::from_ref(ring), p)
                    || ring
                        .iter()
                        .zip(ring.iter().cycle().skip(1))
                        .any(|(a, b)| super::away(p, [*a, *b]) < SLACK[0])
            })
    }

    /// The most pressure of the force `down` with the moments about the middle that press on the
    /// sides of larger x and larger y; `None` when it tips over.
    fn pressure(&self, down: f64, moment: P) -> Option<f64> {
        let [xx, yy, xy] = self.inertia;
        let whole = xx * yy - xy * xy;
        if down <= 0.0 || whole <= 0.0 {
            return None;
        }
        let rise = [
            (moment[0] * yy - moment[1] * xy) / whole,
            (moment[1] * xx - moment[0] * xy) / whole,
        ];
        let even = down / self.area;
        let (mut least, mut most) = (even, even);
        // How far the area reaches from its middle toward the force.
        let off = moment.map(|m| m / down);
        let far = off[0].hypot(off[1]);
        let mut reach = 0.0_f64;
        for p in self.rings.iter().flatten() {
            let d = [p[0] - self.middle[0], p[1] - self.middle[1]];
            let here = even + rise[0] * d[0] + rise[1] * d[1];
            (least, most) = (least.min(here), most.max(here));
            if far > 0.0 {
                reach = reach.max((d[0] * off[0] + d[1] * off[1]) / far);
            }
        }
        if least >= 0.0 {
            return Some(most);
        }
        // An edge lifts: a triangle of pressure three times as long as the force is from the edge.
        let left = reach - far;
        (left > 0.01 * reach).then(|| most.max(2.0 * down * 2.0 * reach / (3.0 * left * self.area)))
    }
}

/// What the earthquake along x and along y puts on each foundation: the force and the moments
/// about the middle of its underside.
fn shaken(s: &Swaying, bases: &[Base], pushes: &[P]) -> Option<Vec<[(f64, P); 2]>> {
    let mut out = vec![[(0.0, [0.0; 2]); 2]; bases.len()];
    let still = vec![0.0; pushes.len()];
    #[expect(clippy::needless_range_loop, reason = "x and y, not the foundations")]
    for axis in 0..2 {
        let push: Vec<P> = pushes
            .iter()
            .map(|p| [0, 1].map(|i| if i == axis { p[i] } else { 0.0 }))
            .collect();
        let mut frame = s.frame.clone();
        frame.forces = s.forces(&push, &still)?;
        let solution = frame::solve(&frame)?;
        for (k, (node, _)) in frame.supports.iter().enumerate() {
            let foot = frame.nodes[*node];
            let Some(i) = under(bases, [foot.x, foot.y], foot.z) else {
                continue;
            };
            let base = &bases[i];
            let (force, own) = (-solution.reactions[k], -solution.moments[k]);
            let arm = Vector3::new(
                foot.x - base.middle[0],
                foot.y - base.middle[1],
                (foot.z - base.z[0]).max(0.0),
            );
            let moment = own + arm.cross(&force);
            let slot = &mut out[i][axis];
            slot.0 -= force.z;
            slot.1 = [slot.1[0] + moment.y, slot.1[1] - moment.x];
        }
    }
    Some(out)
}

/// The smallest foundation under a foot at `p` and the height `z`.
fn under(bases: &[Base], p: P, z: f64) -> Option<usize> {
    (0..bases.len())
        .filter(|i| bases[*i].holds(p, z))
        .min_by(|a, b| bases[*a].area.total_cmp(&bases[*b].area))
}

/// The foundations with what they carry; `pushes` are the forces of the earthquake on the floors.
pub(super) fn check(
    snapshot: &Snapshot,
    b: &Building,
    s: &Swaying,
    rules: &Rules,
    pushes: &[P],
) -> Vec<Bearing> {
    let bases: Vec<Base> = spatial::objects(snapshot, FOUNDATION)
        .iter()
        .filter_map(|o| Base::of(snapshot, o))
        .collect();
    if bases.is_empty() {
        return Vec::new();
    }
    let uprights = super::uprights(snapshot, b);
    // The loads and the moments of dead, live and snow about the middle.
    let mut stands: Vec<[(f64, P); 3]> = bases
        .iter()
        .map(|b| [(b.weight, [0.0; 2]), (0.0, [0.0; 2]), (0.0, [0.0; 2])])
        .collect();
    let mut put = |at: P, z: f64, load: [f64; 3]| {
        if let Some(i) = under(&bases, at, z) {
            let c = bases[i].middle;
            for (slot, v) in stands[i].iter_mut().zip(load) {
                slot.0 += v;
                slot.1 = [0, 1].map(|k| slot.1[k] + v * (at[k] - c[k]));
            }
        }
    };
    for (u, load) in uprights.iter().zip(feet(b, &uprights)) {
        if super::level_at(&b.levels, u.z[0]).is_none() {
            put(super::middle_of(u.ends), u.z[0], load);
        }
    }
    for (at, z, weight) in &b.resting {
        put(*at, *z, [*weight, 0.0, 0.0]);
    }
    let quake = shaken(s, &bases, pushes).unwrap_or_else(|| vec![Default::default(); bases.len()]);
    let sum = |parts: &[((f64, P), f64)]| {
        parts.iter().fold((0.0, [0.0; 2]), |(f, m), (one, by)| {
            (f + one.0 * by, [0, 1].map(|i| m[i] + one.1[i] * by))
        })
    };
    bases
        .iter()
        .zip(stands)
        .zip(quake)
        // One that carries nothing of the building is not of this check.
        .filter(|((base, stands), _)| stands[0].0 > base.weight * 1.000_001)
        .map(|((base, [dead, live, snow]), [x, y])| {
            let (down, moment) = sum(&[(dead, 1.0), (live, 1.0), (snow, 1.0)]);
            let pressure = base.pressure(down, moment);
            let shaken = BOTH
                .iter()
                .map(|[a, b]| {
                    let (down, moment) = sum(&[
                        (dead, 1.0),
                        (live, rules.share),
                        (snow, SNOW_SHARE),
                        (x, *a),
                        (y, *b),
                    ]);
                    base.pressure(down, moment)
                })
                .try_fold(0.0_f64, |most, p| Some(most.max(p?)));
            let verdict = match (pressure, shaken) {
                _ if base.piles => Verdict::Piles,
                (Some(p), Some(q)) if p <= rules.bearing && q <= rules.bearing_quake => {
                    Verdict::Good
                }
                (Some(_), Some(_)) => Verdict::Pressed,
                _ => Verdict::Tips,
            };
            Bearing {
                foundation: base.id,
                name: base.name.clone(),
                area: base.area,
                load: [dead.0, live.0, snow.0],
                pressure: pressure.unwrap_or(0.0),
                quake: shaken.unwrap_or(0.0),
                verdict,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use arc_base::id::Identifier;

    #[test]
    fn a_footing_presses_as_the_textbook_says() {
        let base = Base {
            id: ObjectId::from_u128(1),
            name: String::new(),
            piles: false,
            rings: vec![vec![[-1.0, -1.5], [1.0, -1.5], [1.0, 1.5], [-1.0, 1.5]]],
            z: [-0.5, 0.0],
            weight: 0.0,
            area: 6.0,
            middle: [0.0, 0.0],
            inertia: [3.0 * 8.0 / 12.0, 2.0 * 27.0 / 12.0, 0.0],
        };
        let close =
            |a: Option<f64>, b: f64| assert!((a.unwrap_or(0.0) - b).abs() < 1.0e-9, "{a:?}");
        close(base.pressure(600.0, [0.0, 0.0]), 100.0);
        // N/A + 6 M / (L B²).
        close(base.pressure(600.0, [100.0, 0.0]), 150.0);
        // The force at half a meter of the edge: 2 N / (3 · 0.5 · L).
        close(base.pressure(600.0, [300.0, 0.0]), 1200.0 / 4.5);
        assert!(base.pressure(600.0, [700.0, 0.0]).is_none());
        let (points, area) = pieces(&[vec![[0.0, 0.0], [4.0, 0.0], [4.0, 2.0], [0.0, 2.0]]]);
        assert_eq!((points.len(), area), (32, 0.25));
    }
}
