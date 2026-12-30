//! The way of a pipe or duct from a connector of a device to the run that serves it, or to a
//! device of the same class: straight pieces along the main or across it, clear of columns and of
//! other runs where there is a way around them. Nothing is stored.

use std::collections::BTreeSet;

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::gas::segments;
use crate::network::{self, Network};
use crate::run::{self, Class, Derived, Domain};
use crate::spatial;
use crate::types::{COLUMN, STOREY};

type P = [f64; 2];
type P3 = [f64; 3];

/// The farthest a device is joined to a run, in meters along the way.
pub const FARTHEST: f64 = 60.0;
/// The shortest piece of a way, in meters.
const SHORTEST: f64 = 0.03;
/// What crossing a column adds to the length of a way, and what crossing another run does.
const COLUMN_COST: f64 = 20.0;
const RUN_COST: f64 = 6.0;
/// What each bend adds.
const BEND_COST: f64 = 0.15;
/// The fall of a drain for each meter.
const FALL: f64 = 0.02;
/// The heights over the floor at which heating pipes run when they have no main yet.
const ON_FLOOR: f64 = 0.05;

/// A connector of a device with nothing on it.
#[derive(Debug, Clone, PartialEq)]
pub struct Lead {
    /// The device.
    pub device: ObjectId,
    /// Which of its connectors it is.
    pub index: usize,
    /// What it takes.
    pub domain: Domain,
    /// The class of the system it wants.
    pub class: Class,
    /// Where it is.
    pub point: P3,
    /// The direction out of the device.
    pub direction: P3,
    /// Its diameter.
    pub size: f64,
}

/// What a lead is joined to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goal {
    /// A run.
    Run(ObjectId),
    /// A connector of a device.
    Device(ObjectId, usize),
}

/// A way to a goal, in project coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct Way {
    /// What it ends on.
    pub goal: Goal,
    /// The points.
    pub path: Vec<P3>,
    /// How many columns and runs it goes through.
    pub clashes: usize,
}

/// A run that ways end on or keep clear of.
struct Main {
    id: ObjectId,
    domain: Domain,
    class: Option<Class>,
    path: Vec<P3>,
    half: f64,
}

/// A column or a machine: its outlines, and its lowest and highest point.
struct Column {
    outlines: Vec<Vec<P>>,
    z: (f64, f64),
}

/// The runs, columns and floors that ways are found among.
pub struct Router {
    mains: Vec<Main>,
    columns: Vec<Column>,
    /// The elevations of the storeys, from the lowest.
    levels: Vec<f64>,
}

fn is_drain(class: Class) -> bool {
    matches!(class, Class::Soil | Class::Rain)
}

fn is_heating(class: Class) -> bool {
    matches!(class, Class::HeatingSupply | Class::HeatingReturn)
}

/// The free pipe and duct connectors of the devices of `snapshot`; of `only` when it is not empty.
#[must_use]
pub fn free(snapshot: &Snapshot, net: &Network, only: &[ObjectId]) -> Vec<Lead> {
    let used: BTreeSet<(ObjectId, usize)> = net
        .links
        .iter()
        .flat_map(|(a, b)| [*a, *b])
        .filter_map(|i| net.ports.get(i))
        .filter(|p| p.connector)
        .map(|p| (p.element, p.index))
        .collect();
    network::equipment(snapshot)
        .into_iter()
        .filter(|(id, ..)| only.is_empty() || only.contains(id))
        .flat_map(|(id, connectors, _)| {
            connectors
                .into_iter()
                .enumerate()
                .map(move |(index, c)| (id, index, c))
        })
        .filter(|(id, index, _)| !used.contains(&(*id, *index)))
        .filter_map(|(device, index, c)| {
            let domain = Domain::parse(&c.domain)?;
            let class = Class::parse(&c.class).filter(|k| k.carries(domain))?;
            Some(Lead {
                device,
                index,
                domain,
                class,
                point: c.point,
                direction: c.direction,
                size: c.size,
            })
        })
        .collect()
}

impl Router {
    /// The router among the runs of `net`.
    #[must_use]
    pub fn new(snapshot: &Snapshot, net: &Network) -> Self {
        let mut columns = Vec::new();
        let mut levels = Vec::new();
        for storey in spatial::objects(snapshot, STOREY) {
            levels.push(spatial::storey_elevation(snapshot, &storey));
            for object in spatial::children(snapshot, COLUMN, storey.id) {
                if let Some(body) = crate::structural::body(snapshot, &object) {
                    columns.push(Column {
                        z: body.z,
                        outlines: body.outlines,
                    });
                }
            }
        }
        levels.sort_by(f64::total_cmp);
        let mut out = Self {
            mains: Vec::new(),
            columns,
            levels,
        };
        for d in &net.runs {
            out.add(d);
        }
        out
    }

    /// Keeps ways clear of a thing with the plan `outline` between two heights.
    pub fn block(&mut self, outline: Vec<P>, z: (f64, f64)) {
        self.columns.push(Column {
            outlines: vec![outline],
            z,
        });
    }

    /// Takes in a run.
    pub fn add(&mut self, d: &Derived) {
        let (w, h) = d.run.outer();
        self.mains.push(Main {
            id: d.id,
            domain: d.run.domain,
            class: d.system.as_ref().map(|s| s.class),
            path: d.world_path(),
            half: w.max(h) / 2.0,
        });
    }

    /// The level under the height `z`.
    fn level(&self, z: f64) -> f64 {
        let below = self.levels.iter().rev().find(|l| **l <= z + 0.3);
        below.or(self.levels.first()).copied().unwrap_or(0.0)
    }

    /// The best way from `lead` to a run of its class or a lead of `others`; to `only` when
    /// given. `None` when nothing is within [`FARTHEST`].
    #[must_use]
    pub fn way(&self, lead: &Lead, others: &[Lead], only: Option<ObjectId>) -> Option<Way> {
        let wanted = |id: ObjectId| only.is_none_or(|o| o == id);
        let mut tried: Vec<(Goal, Vec<P3>)> = Vec::new();
        for main in &self.mains {
            let fits = main.domain == lead.domain && main.class == Some(lead.class);
            if fits && wanted(main.id) {
                for path in self.to_main(lead, main) {
                    tried.push((Goal::Run(main.id), path));
                }
            }
        }
        // A run there is comes before a way to another device.
        if tried.is_empty() {
            for other in others.iter().filter(|o| {
                o.device != lead.device
                    && o.domain == lead.domain
                    && o.class == lead.class
                    && wanted(o.device)
            }) {
                for path in self.to_lead(lead, other) {
                    tried.push((Goal::Device(other.device, other.index), path));
                }
            }
        }
        let mut ways: Vec<(f64, Goal, Vec<P3>)> = tried
            .into_iter()
            .filter_map(|(goal, path)| {
                let path = run::simplified(&path);
                let least = SHORTEST.max(lead.size * 0.5) - 1.0e-9;
                let sound = path.len() >= 2
                    && path.windows(2).all(|w| run::distance(w[0], w[1]) >= least)
                    && path.windows(3).all(|w| run::turn(w[0], w[1], w[2]) < 2.0);
                let long: f64 = path.windows(2).map(|w| run::distance(w[0], w[1])).sum();
                #[allow(clippy::cast_precision_loss, reason = "a handful of points")]
                let cost = long + BEND_COST * path.len() as f64;
                (sound && long <= FARTHEST).then_some((cost, goal, path))
            })
            .collect();
        ways.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut best: Option<(f64, Way)> = None;
        for (cost, goal, path) in ways {
            if best.as_ref().is_some_and(|(least, _)| cost >= *least) {
                break;
            }
            let (columns, runs) = self.clashes(lead, others, goal, &path);
            #[allow(clippy::cast_precision_loss, reason = "a handful of columns and runs")]
            let cost = cost + COLUMN_COST * columns as f64 + RUN_COST * runs as f64;
            if best.as_ref().is_none_or(|(least, _)| cost < *least) {
                let way = Way {
                    goal,
                    path,
                    clashes: columns + runs,
                };
                best = Some((cost, way));
            }
        }
        best.map(|(_, way)| way)
    }

    /// The columns and the runs that `path` goes through.
    fn clashes(&self, lead: &Lead, others: &[Lead], goal: Goal, path: &[P3]) -> (usize, usize) {
        let half = lead.size / 2.0;
        let columns = self
            .columns
            .iter()
            .filter(|c| {
                path.windows(2).any(|w| {
                    w[0][2].max(w[1][2]) > c.z.0
                        && w[0][2].min(w[1][2]) < c.z.1
                        && c.outlines.iter().any(|o| hits(o, w[0], w[1], half))
                })
            })
            .count();
        let near = |a: [P3; 2], gap: f64| {
            path.windows(2)
                .any(|w| segments([w[0], w[1]], a) < gap - 1.0e-6)
        };
        let runs: usize = self
            .mains
            .iter()
            .filter(|m| goal != Goal::Run(m.id))
            .filter(|m| {
                m.path
                    .windows(2)
                    .any(|w| near([w[0], w[1]], half + m.half + 0.005))
            })
            .map(|m| 1 + metres_inside(path, &m.path, half + m.half))
            .sum();
        // The other free connectors need a little room for their own pipes.
        let beside = others
            .iter()
            .filter(|o| (o.device, o.index) != (lead.device, lead.index))
            .filter(|o| goal != Goal::Device(o.device, o.index))
            .filter(|o| near([o.point, out_of(o, step(o))], half + o.size / 2.0 + 0.005))
            .count();
        (columns, runs + beside)
    }

    /// The ways to the pieces of `main`.
    fn to_main(&self, lead: &Lead, main: &Main) -> Vec<Vec<P3>> {
        let level = self.level(lead.point[2]);
        let mut out = Vec::new();
        for w in main.path.windows(2) {
            let (a, b) = (w[0], w[1]);
            let flat = (b[0] - a[0]).hypot(b[1] - a[1]);
            if flat < 0.01 {
                self.to_riser(lead, a, b, level, &mut out);
                continue;
            }
            // Only the pieces of this storey.
            if a[2].max(b[2]) < level - 0.8 || a[2].min(b[2]) > level + 6.0 {
                continue;
            }
            let u = [(b[0] - a[0]) / flat, (b[1] - a[1]) / flat];
            for n in 1..=3 {
                let q = out_of(lead, f64::from(n) * step(lead));
                let margin = (main.half + lead.size).min(flat / 2.0);
                let along = (q[0] - a[0]) * u[0] + (q[1] - a[1]) * u[1];
                let foot = along.clamp(margin, flat - margin);
                let end = [
                    a[0] + u[0] * foot,
                    a[1] + u[1] * foot,
                    a[2] + (b[2] - a[2]) * foot / flat,
                ];
                let corner = [q[0] + u[0] * (foot - along), q[1] + u[1] * (foot - along)];
                // At its own height to over the main and down on it: from the top of a device.
                if q[2] > end[2] + SHORTEST && !is_drain(lead.class) {
                    let [over, there] = [corner, [end[0], end[1]]].map(|p| [p[0], p[1], q[2]]);
                    out.push(vec![lead.point, q, over, there, end]);
                }
                let over = main.half + lead.size / 2.0 + 0.03;
                let raised: &[f64] = if is_drain(lead.class) {
                    &[0.0]
                } else {
                    &[0.0, over, -over]
                };
                for by in raised {
                    let z = end[2] + by;
                    let mut path = vec![lead.point, q];
                    path.extend([[q[0], q[1], z], [corner[0], corner[1], z]]);
                    path.push([end[0], end[1], z]);
                    if *by != 0.0 {
                        path.push(end);
                    }
                    if is_drain(lead.class) && !fall(&mut path) {
                        continue;
                    }
                    out.push(path);
                }
            }
        }
        out
    }

    /// The ways to the upright piece from `a` to `b` of a main.
    fn to_riser(&self, lead: &Lead, a: P3, b: P3, level: f64, out: &mut Vec<Vec<P3>>) {
        let (low, high) = (a[2].min(b[2]), a[2].max(b[2]));
        for n in 1..=3 {
            let q = out_of(lead, f64::from(n) * step(lead));
            // As high as it goes up by itself, under the ceiling, needs no further bend.
            let own = Some(q[2]).filter(|z| *z <= level + lead.domain.default_z() + 0.2);
            for z in self.heights(lead, level).into_iter().chain(own) {
                if z < low + 0.02 || z > high - 0.02 {
                    continue;
                }
                for corner in corners(lead, q, a) {
                    let mut path = vec![lead.point, q, [q[0], q[1], z]];
                    path.push([corner[0], corner[1], z]);
                    path.push([a[0], a[1], z]);
                    if is_drain(lead.class) && !fall(&mut path) {
                        continue;
                    }
                    out.push(path);
                }
            }
        }
    }

    /// The heights at which a run from `lead` may go without a main to follow.
    fn heights(&self, lead: &Lead, level: f64) -> Vec<f64> {
        let z = lead.point[2];
        let mut out = vec![z];
        if is_heating(lead.class) && z < level + 1.5 {
            // The flow over the return, so that they pass each other.
            let up = f64::from(u8::from(lead.class == Class::HeatingSupply)) * 0.06;
            out = vec![level + ON_FLOOR + up, level + ON_FLOOR + 0.12 + up];
        } else if is_drain(lead.class) {
            out = vec![z - 0.1, z - 0.2, level - 0.15];
        } else {
            out.extend([level + lead.domain.default_z(), z + 0.2, z + 0.4]);
        }
        out
    }

    /// The ways to the connector `other`.
    fn to_lead(&self, lead: &Lead, other: &Lead) -> Vec<Vec<P3>> {
        let level = self.level(lead.point[2]);
        let mut out = Vec::new();
        if (self.level(other.point[2]) - level).abs() > 0.01 || is_drain(lead.class) {
            return out;
        }
        let mut heights = self.heights(lead, level);
        heights.push(other.point[2]);
        for (n, m) in [(1, 1), (2, 1), (1, 2), (2, 2), (3, 1), (1, 3)] {
            let q = out_of(lead, f64::from(n) * step(lead));
            let r = out_of(other, f64::from(m) * step(other));
            // As high as it goes up by itself, over the device, needs no further bend.
            let own = Some(q[2]).filter(|z| *z > lead.point[2] + SHORTEST);
            for z in heights.iter().copied().chain(own) {
                for corner in corners(lead, q, r) {
                    let mut path = vec![lead.point, q, [q[0], q[1], z]];
                    path.push([corner[0], corner[1], z]);
                    path.extend([[r[0], r[1], z], r, other.point]);
                    out.push(path);
                }
            }
        }
        out
    }
}

/// The whole meters, up from the first quarter, that `path` lies in a run along `main` and not only
/// across it, where their axes are nearer than `gap`.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a length no longer than the farthest way"
)]
fn metres_inside(path: &[P3], main: &[P3], gap: f64) -> usize {
    let mut long = 0.0;
    for (a, b) in path
        .windows(2)
        .flat_map(|v| main.windows(2).map(move |w| (v, w)))
    {
        let whole = run::distance(a[0], a[1]);
        if whole < SHORTEST || segments([a[0], a[1]], [b[0], b[1]]) >= gap {
            continue;
        }
        let u = [0, 1, 2].map(|i| (a[1][i] - a[0][i]) / whole);
        let along = |p: P3| -> f64 { (0..3).map(|i| (p[i] - a[0][i]) * u[i]).sum() };
        let (s, e) = (along(b[0]), along(b[1]));
        if (e - s).abs() > 0.99 * run::distance(b[0], b[1]) {
            long += (s.max(e).min(whole) - s.min(e).max(0.0)).max(0.0);
        }
    }
    if long < 0.25 {
        0
    } else {
        long.min(FARTHEST).ceil() as usize
    }
}

/// How far a pipe goes straight out of a connector at least.
fn step(lead: &Lead) -> f64 {
    (lead.size * 1.2).max(0.06)
}

fn out_of(lead: &Lead, by: f64) -> P3 {
    let (p, d) = (lead.point, lead.direction);
    [p[0] + d[0] * by, p[1] + d[1] * by, p[2] + d[2] * by]
}

/// The two corners of a way at right angles from `q` to `r`, along the front of the device of
/// `lead` or first away from it.
fn corners(lead: &Lead, q: P3, r: P3) -> [P; 2] {
    let d = lead.direction;
    let flat = d[0].hypot(d[1]);
    let u = if flat > 0.5 {
        [d[0] / flat, d[1] / flat]
    } else {
        [1.0, 0.0]
    };
    let along = (r[0] - q[0]) * u[0] + (r[1] - q[1]) * u[1];
    [
        [q[0] + u[0] * along, q[1] + u[1] * along],
        [r[0] - u[0] * along, r[1] - u[1] * along],
    ]
}

/// Lets the way of a drain fall to its end; `false` when it would have to rise.
fn fall(path: &mut [P3]) -> bool {
    let Some(end) = path.last().copied() else {
        return false;
    };
    let mut z = end[2];
    let mut next = end;
    for p in path.iter_mut().skip(2).rev() {
        z += (next[0] - p[0]).hypot(next[1] - p[1]) * FALL;
        next = *p;
        p[2] = z;
    }
    path.get(1).is_some_and(|q| q[2] > z + SHORTEST)
}

/// Whether the piece from `a` to `b` comes within `half` of the area of `outline` in plan.
fn hits(outline: &[P], a: P3, b: P3, half: f64) -> bool {
    let inside = |p: P3| crate::wall::inside_outline(outline, [p[0], p[1]]);
    inside(a)
        || inside(b)
        || outline
            .iter()
            .zip(outline.iter().cycle().skip(1))
            .any(|(c, d)| {
                let edge = [[c[0], c[1], 0.0], [d[0], d[1], 0.0]];
                segments([[a[0], a[1], 0.0], [b[0], b[1], 0.0]], edge) < half
            })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::*;

    use arc_base::id::Identifier;

    fn id(n: u128) -> ObjectId {
        ObjectId::from_u128(n)
    }

    fn lead(index: usize, class: Class, z: f64) -> Lead {
        Lead {
            device: id(1),
            index,
            domain: Domain::Pipe,
            class,
            point: [0.0, 0.0, z],
            direction: [-1.0, 0.0, 0.0],
            size: 0.015,
        }
    }

    fn main(n: u128, class: Class, path: &[P3]) -> Main {
        Main {
            id: id(n),
            domain: Domain::Pipe,
            class: Some(class),
            path: path.to_vec(),
            half: 0.014,
        }
    }

    fn router(mains: Vec<Main>, columns: Vec<Column>) -> Router {
        Router {
            mains,
            columns,
            levels: vec![0.0],
        }
    }

    #[test]
    fn a_flow_and_a_return_reach_their_mains_without_touching() {
        let mains = vec![
            main(
                2,
                Class::HeatingSupply,
                &[[-3.0, 2.0, 0.05], [5.0, 2.0, 0.05]],
            ),
            main(
                3,
                Class::HeatingReturn,
                &[[-3.0, 2.1, 0.05], [5.0, 2.1, 0.05]],
            ),
        ];
        let mut router = router(mains, Vec::new());
        let leads = [
            lead(0, Class::HeatingSupply, 0.6),
            lead(1, Class::HeatingReturn, 0.3),
        ];
        for (l, goal) in leads.iter().zip([2, 3]) {
            let way = router.way(l, &leads, None).unwrap();
            assert_eq!(way.goal, Goal::Run(id(goal)));
            assert_eq!(way.clashes, 0, "{:?}", way.path);
            let end = way.path.last().unwrap();
            assert!((end[1] - [2.0, 2.1][l.index]).abs() < 1.0e-9);
            router.mains.push(main(9, l.class, &way.path));
        }
    }

    #[test]
    fn lying_in_a_run_is_worse_than_crossing_it() {
        let main = [[0.0, 0.0, 1.0], [5.0, 0.0, 1.0]];
        let across = [[2.0, -1.0, 1.0], [2.0, 1.0, 1.0]];
        assert_eq!(metres_inside(&across, &main, 0.03), 0);
        let along = [[4.5, 0.0, 1.0], [2.0, 0.0, 1.0], [2.0, 1.0, 1.0]];
        assert_eq!(metres_inside(&along, &main, 0.03), 3);
    }

    #[test]
    fn a_way_goes_around_a_column_when_it_can() {
        let square = vec![[-0.3, 0.9], [0.2, 0.9], [0.2, 1.2], [-0.3, 1.2]];
        let column = Column {
            outlines: vec![square],
            z: (0.0, 3.0),
        };
        // The riser is behind the column.
        let riser = main(2, Class::ColdWater, &[[-1.0, 2.0, -1.0], [-1.0, 2.0, 3.0]]);
        let router = router(vec![riser], vec![column]);
        let l = lead(0, Class::ColdWater, 0.6);
        let way = router.way(&l, std::slice::from_ref(&l), None).unwrap();
        assert_eq!(way.clashes, 0, "{:?}", way.path);
        assert!(router.way(&l, &[], Some(id(7))).is_none());
    }

    #[test]
    fn a_drain_falls_to_its_end() {
        let main = main(2, Class::Soil, &[[-3.0, 3.0, -0.3], [5.0, 3.0, -0.3]]);
        let router = router(vec![main], Vec::new());
        let l = lead(0, Class::Soil, 0.1);
        let way = router.way(&l, &[], None).unwrap();
        assert!(way.path.windows(2).all(|w| w[1][2] <= w[0][2] + 1.0e-9));
        assert!((way.path.last().unwrap()[2] + 0.3).abs() < 1.0e-9);
    }
}
