//! Waste and rain water outside a building: the pipe around it that takes every stack and
//! downpipe, its manholes, and the way to the sewer, with the fall and the size each part needs.
//!
//! The pipe runs along the hull of the building, each way from the place farthest from the sewer.
//! Rain and waste have pipes of their own; the waste lies deeper and nearer to the building.

use std::collections::BTreeSet;

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::drainage::{self, Drain, capacity, waste_flow};
use crate::network::Network;
use crate::run::Class;
use crate::{cleanup, site_region, spatial, structural};

type P = [f64; 2];

/// The least and the greatest cover over the pipes, in meters.
pub const COVER_RANGE: (f64, f64) = (0.2, 5.0);
/// The least and the greatest distance of the pipes from the building, in meters.
pub const OFFSET_RANGE: (f64, f64) = (0.5, 20.0);
/// How far the rain pipe lies outside the waste pipe, and how much higher, in meters.
const APART: (f64, f64) = (0.8, 0.4);
/// The farthest two manholes may be from each other, in meters.
const SPACING: f64 = 50.0;
/// Closer places share one manhole, in meters.
const NEAR: f64 = 1.0;
/// How far outside the walls a pipe may end and still be one of the building, in meters.
const REACH: f64 = 0.45;
/// How high above the ground the end of a stack may be, in meters.
const HIGH: f64 = 1.0;
/// The most outlets of a building.
const MAX_OUTLETS: usize = 500;
/// The sizes of pipes in the ground, in meters.
const PIPES: [f64; 9] = [0.15, 0.2, 0.25, 0.3, 0.4, 0.5, 0.6, 0.8, 1.0];
/// The room under and over the pipe in a manhole, in meters.
const BENCH: f64 = 0.15;

/// What is asked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wanted {
    /// Where the waste pipe meets the sewer; the rain pipe ends beside it.
    pub to: P,
    /// Whether waste water is led away.
    pub soil: bool,
    /// Whether rain is led away.
    pub rain: bool,
    /// The distance of the waste pipe from the building.
    pub offset: f64,
    /// The least cover over a pipe.
    pub cover: f64,
}

/// A pipe of the plan, falling along its path.
#[derive(Debug, Clone, PartialEq)]
pub struct Pipe {
    /// Rain or waste.
    pub class: Class,
    /// Its middle line, in project coordinates.
    pub path: Vec<[f64; 3]>,
    /// Its diameter.
    pub diameter: f64,
    /// Its flow, in litres per second.
    pub flow: f64,
}

/// A manhole of the plan.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Manhole {
    /// Its middle.
    pub at: P,
    /// Its bottom.
    pub bottom: f64,
    /// The ground at it.
    pub top: f64,
}

impl Manhole {
    /// Its diameter: one a person can climb into when it is deep.
    #[must_use]
    pub fn diameter(&self) -> f64 {
        if self.top - self.bottom > 1.2 {
            1.0
        } else {
            0.6
        }
    }
}

/// The pipes and manholes of one building.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    /// The pipes.
    pub pipes: Vec<Pipe>,
    /// The manholes.
    pub manholes: Vec<Manhole>,
    /// How many stacks and downpipes are led away.
    pub outlets: usize,
    /// The middle of the waste pipe and of the rain pipe where they meet the sewer.
    pub ends: [Option<f64>; 2],
}

/// The free lower end of a stack or downpipe.
#[derive(Debug, Clone, Copy)]
struct Outlet {
    at: [f64; 3],
    diameter: f64,
    units: f64,
    flow: f64,
}

/// What runs together.
#[derive(Debug, Clone, Copy, Default)]
struct Sum {
    units: f64,
    flow: f64,
    largest: f64,
}

impl Sum {
    fn add(&mut self, other: &Self) {
        self.units += other.units;
        self.flow += other.flow;
        self.largest = self.largest.max(other.largest);
    }

    /// Rain comes all at once, the fixtures do not.
    fn of(&self, rain: bool, usage: f64) -> f64 {
        if rain {
            self.flow
        } else {
            waste_flow(usage, self.units, 0.0).max(self.largest)
        }
    }
}

/// A place on the way: where it is, and the outlets that come in there.
#[derive(Debug, Clone, Default)]
struct Stop {
    at: P,
    from: Vec<Outlet>,
}

fn apart(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The corners of the convex counterclockwise `hull`, `by` farther out.
fn widened(hull: &[P], by: f64) -> Vec<P> {
    let n = hull.len();
    let edge = |i: usize| {
        let (a, b) = (hull.get(i % n)?, hull.get((i + 1) % n)?);
        let length = apart(*a, *b);
        (length > 1.0e-9).then(|| [(b[0] - a[0]) / length, (b[1] - a[1]) / length])
    };
    let mut out = Vec::new();
    for (i, p) in hull.iter().enumerate() {
        let (Some(before), Some(after)) = (edge(i + n - 1), edge(i)) else {
            continue;
        };
        let normals = [[before[1], -before[0]], [after[1], -after[0]]];
        let cos = normals[0][0] * normals[1][0] + normals[0][1] * normals[1][1];
        // A sharp corner is cut, so that the pipe does not run far away from it.
        if cos > 0.0 - 1.0e-6 {
            let k = by / (1.0 + cos);
            out.push([
                p[0] + k * (normals[0][0] + normals[1][0]),
                p[1] + k * (normals[0][1] + normals[1][1]),
            ]);
        } else {
            out.extend(normals.map(|m| [p[0] + by * m[0], p[1] + by * m[1]]));
        }
    }
    out
}

/// A closed line measured along its way.
struct Ring {
    points: Vec<P>,
    /// The way to each corner, and all the way around at the end.
    at: Vec<f64>,
}

impl Ring {
    fn new(points: Vec<P>) -> Option<Self> {
        let mut at = vec![0.0];
        let mut sum = 0.0;
        for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
            sum += apart(*a, *b);
            at.push(sum);
        }
        (points.len() >= 3 && sum > 1.0).then_some(Self { points, at })
    }

    fn length(&self) -> f64 {
        self.at.last().copied().unwrap_or(0.0)
    }

    fn edges(&self) -> impl Iterator<Item = (P, P, f64)> + '_ {
        self.points
            .iter()
            .zip(self.points.iter().cycle().skip(1))
            .zip(&self.at)
            .map(|((a, b), s)| (*a, *b, *s))
    }

    /// The way to the place nearest to `p`.
    fn nearest(&self, p: P) -> f64 {
        self.edges()
            .map(|(a, b, s)| {
                let d = [b[0] - a[0], b[1] - a[1]];
                let l2 = (d[0] * d[0] + d[1] * d[1]).max(1.0e-12);
                let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0);
                let q = [a[0] + t * d[0], a[1] + t * d[1]];
                (apart(p, q), s + t * l2.sqrt())
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(0.0, |(_, s)| s)
    }

    fn point(&self, s: f64) -> P {
        let s = s.rem_euclid(self.length());
        self.edges()
            .take_while(|(_, _, from)| *from <= s)
            .last()
            .map_or([0.0, 0.0], |(a, b, from)| {
                let t = ((s - from) / apart(a, b).max(1.0e-12)).min(1.0);
                [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]
            })
    }
}

/// The stops of one way around the ring to the exit at 0, the farthest first and the exit last.
/// `sign` tells the way, and `taken` holds each outlet with its place in that way.
fn stops(ring: &Ring, exit: f64, sign: f64, taken: &[(f64, Outlet)]) -> Vec<Stop> {
    let Some(far) = taken.iter().map(|(s, _)| *s).max_by(f64::total_cmp) else {
        return Vec::new();
    };
    let around = ring.length();
    let mut places: Vec<(f64, Vec<Outlet>)> = vec![(0.0, Vec::new())];
    places.extend(
        ring.at
            .iter()
            .take(ring.points.len())
            .map(|s| (sign * (s - exit)).rem_euclid(around))
            .filter(|s| *s < far - NEAR && *s > 1.0e-6)
            .map(|s| (s, Vec::new())),
    );
    for (s, outlet) in taken {
        let near = places
            .iter_mut()
            .filter(|(at, _)| (at - s).abs() <= NEAR)
            .min_by(|a, b| (a.0 - s).abs().total_cmp(&(b.0 - s).abs()));
        match near {
            Some((_, there)) => there.push(*outlet),
            None => places.push((*s, vec![*outlet])),
        }
    }
    places.sort_by(|a, b| b.0.total_cmp(&a.0));
    places
        .into_iter()
        .map(|(s, from)| Stop {
            at: ring.point(exit + sign * s),
            from,
        })
        .collect()
}

/// `way` with a stop at least every [`SPACING`] meters.
fn spaced(way: Vec<Stop>) -> Vec<Stop> {
    let mut out: Vec<Stop> = Vec::new();
    for stop in way {
        if let Some(last) = out.last().map(|s| s.at) {
            let length = apart(last, stop.at);
            let mut parts = 1.0;
            while length / parts > SPACING {
                parts += 1.0;
            }
            let mut k = 1.0;
            while k < parts {
                let at = |i: usize| last[i] + (stop.at[i] - last[i]) * k / parts;
                out.push(Stop {
                    at: [at(0), at(1)],
                    from: Vec::new(),
                });
                k += 1.0;
            }
        }
        out.push(stop);
    }
    out
}

/// The levels of the stops of a way, and the size and flow of the pipe after each.
#[derive(Debug, Default)]
struct Laid {
    levels: Vec<f64>,
    pipes: Vec<(f64, f64)>,
    sum: Sum,
}

struct Layer<'a> {
    class: Class,
    ground: &'a dyn Fn(P) -> f64,
    cover: f64,
    fall: f64,
    usage: f64,
}

impl Layer<'_> {
    fn rain(&self) -> bool {
        self.class == Class::Rain
    }

    /// The smallest pipe that carries `flow`, `least` wide or wider.
    fn size(&self, flow: f64, least: f64) -> f64 {
        PIPES
            .into_iter()
            .find(|d| *d >= least - 1.0e-6 && capacity(*d, Some(self.fall), self.rain()) >= flow)
            .unwrap_or(PIPES[PIPES.len() - 1])
    }

    /// The levels of `way`, falling from its first stop, where `sum` comes in at `level` in a pipe
    /// `diameter` wide.
    fn levels(&self, way: &[Stop], mut sum: Sum, mut level: f64, mut diameter: f64) -> Laid {
        let mut laid = Laid::default();
        for (k, stop) in way.iter().enumerate() {
            for o in &stop.from {
                let reach = apart([o.at[0], o.at[1]], stop.at);
                level = level.min(o.at[2] - self.fall * reach);
                sum.units += o.units;
                sum.flow += o.flow;
                sum.largest = sum.largest.max(o.flow);
            }
            if k + 1 < way.len() || way.len() == 1 {
                let flow = sum.of(self.rain(), self.usage);
                diameter = self.size(flow, diameter);
                laid.pipes.push((diameter, flow));
            }
            level = level.min((self.ground)(stop.at) - self.cover - diameter / 2.0);
            laid.levels.push(level);
            if let Some(next) = way.get(k + 1) {
                level -= self.fall * apart(stop.at, next.at);
            }
        }
        laid.sum = sum;
        laid
    }

    /// Puts the pipes of `way` and the outlets that come in on `plan`, with a manhole at each stop
    /// but, when `open`, the last.
    fn put(&self, plan: &mut Plan, way: &[Stop], laid: &Laid, open: bool) {
        let mut wide = laid.pipes.first().map_or(PIPES[0], |p| p.0);
        for (k, (stop, level)) in way.iter().zip(&laid.levels).enumerate() {
            let next = way.get(k + 1).zip(laid.levels.get(k + 1));
            if let Some(((next, below), (diameter, flow))) = next.zip(laid.pipes.get(k)) {
                wide = *diameter;
                plan.pipes.push(Pipe {
                    class: self.class,
                    path: vec![
                        [stop.at[0], stop.at[1], *level],
                        [next.at[0], next.at[1], *below],
                    ],
                    diameter: *diameter,
                    flow: *flow,
                });
            } else if open {
                return;
            }
            self.side(plan, stop, *level);
            plan.manholes.push(Manhole {
                at: stop.at,
                bottom: level - wide / 2.0 - BENCH,
                top: (self.ground)(stop.at),
            });
        }
    }

    /// The pipes from the outlets of `stop` to it: down below the outlet, then falling.
    fn side(&self, plan: &mut Plan, stop: &Stop, level: f64) {
        for o in &stop.from {
            let foot = [o.at[0], o.at[1]];
            let low = level + self.fall * apart(foot, stop.at);
            let own = o.diameter.max(0.1);
            let diameter = if capacity(own, Some(self.fall), self.rain()) >= o.flow {
                own
            } else {
                self.size(o.flow, own)
            };
            let end = [stop.at[0], stop.at[1], level];
            let bend = [foot[0], foot[1], low];
            let paths = if o.at[2] - low > 0.02 {
                vec![vec![o.at, bend], vec![bend, end]]
            } else {
                vec![vec![o.at, end]]
            };
            plan.pipes.extend(paths.into_iter().map(|path| Pipe {
                class: self.class,
                path,
                diameter,
                flow: o.flow,
            }));
            plan.outlets += 1;
        }
    }

    /// Leads `found` around the building on `ring` and on `to`; returns the level there.
    fn lead(&self, plan: &mut Plan, ring: &Ring, found: Vec<Outlet>, to: P) -> f64 {
        let exit = ring.nearest(to);
        let around = ring.length();
        let mut ways: [Vec<(f64, Outlet)>; 2] = [Vec::new(), Vec::new()];
        for o in found {
            let s = (ring.nearest([o.at[0], o.at[1]]) - exit).rem_euclid(around);
            if s <= around / 2.0 {
                ways[0].push((s, o));
            } else {
                ways[1].push((around - s, o));
            }
        }
        let mut start = Stop {
            at: ring.point(exit),
            from: Vec::new(),
        };
        let (mut sum, mut level, mut diameter) = (Sum::default(), f64::INFINITY, 0.0_f64);
        let mut arms = Vec::new();
        for (taken, sign) in ways.iter().zip([1.0, -1.0]) {
            let mut way = stops(ring, exit, sign, taken);
            if let Some(last) = way.last_mut() {
                start.from.append(&mut last.from);
            }
            if way.len() < 2 {
                continue;
            }
            let way = spaced(way);
            let laid = self.levels(&way, Sum::default(), f64::INFINITY, 0.0);
            sum.add(&laid.sum);
            level = level.min(laid.levels.last().copied().unwrap_or(level));
            diameter = laid.pipes.last().map_or(diameter, |p| diameter.max(p.0));
            arms.push((way, laid));
        }
        let end = Stop {
            at: to,
            from: Vec::new(),
        };
        let way = if apart(start.at, to) > NEAR {
            spaced(vec![start, end])
        } else {
            vec![start]
        };
        let laid = self.levels(&way, sum, level, diameter);
        for (arm, mut its) in arms {
            // Both ways end at the level the pipe goes on with.
            if let Some((last, first)) = its.levels.last_mut().zip(laid.levels.first()) {
                *last = *first;
            }
            self.put(plan, &arm, &its, true);
        }
        self.put(plan, &way, &laid, false);
        laid.levels.last().copied().unwrap_or(level)
    }
}

/// The free lower ends of the pipes of `class` within `hull`.
fn outlets(
    net: &Network,
    carried: &[Drain],
    class: Class,
    hull: &[P],
    ground: &dyn Fn(P) -> f64,
) -> Vec<Outlet> {
    let joined: BTreeSet<usize> = net
        .links
        .iter()
        .flat_map(|(i, j)| [*i, *j])
        .chain(net.tees.iter().map(|(i, _)| *i))
        .collect();
    let mut out = Vec::new();
    for (i, port) in net.ports.iter().enumerate() {
        if port.connector || port.class != Some(class) || joined.contains(&i) {
            continue;
        }
        let Some(run) = net.runs.iter().find(|r| r.id == port.element) else {
            continue;
        };
        let [x, y, z] = port.point;
        let lowest = run.world_path().iter().all(|p| p[2] >= z - 1.0e-6);
        if lowest && z < ground([x, y]) + HIGH && crate::topo::contains(hull, [x, y]) {
            let drain = carried.iter().find(|d| d.run == port.element);
            out.push(Outlet {
                at: port.point,
                diameter: run.run.diameter,
                units: drain.map_or(0.0, |d| d.units),
                flow: drain.map_or(0.0, |d| d.flow),
            });
        }
        if out.len() >= MAX_OUTLETS {
            break;
        }
    }
    out
}

/// The plan of `building`: `None` when nothing ends at the ground.
#[must_use]
pub fn plan(snapshot: &Snapshot, building: ObjectId, wanted: &Wanted) -> Option<Plan> {
    let corners: Vec<P> = spatial::storeys(snapshot, building)
        .iter()
        .flat_map(|s| cleanup::storey_footprint(snapshot, s.storey.id))
        .flatten()
        .collect();
    let hull = structural::convex_hull(corners);
    if hull.len() < 3 {
        return None;
    }
    let pieces = site_region::ground(snapshot);
    let ground = |p: P| site_region::height(&pieces, p);
    let rules = drainage::of(snapshot);
    let net = Network::of(snapshot);
    let (carried, _) = drainage::drains(snapshot);
    let near = widened(&hull, REACH);
    let mut plan = Plan::default();
    // The rain pipe ends beside the waste pipe.
    let beside = Ring::new(widened(&hull, wanted.offset)).map_or(wanted.to, |ring| {
        let from = ring.point(ring.nearest(wanted.to));
        let length = apart(from, wanted.to);
        if length < 1.0e-6 {
            return wanted.to;
        }
        let way = |i: usize| (wanted.to[i] - from[i]) / length * APART.0;
        [wanted.to[0] - way(1), wanted.to[1] + way(0)]
    });
    let layers = [
        (Class::Soil, wanted.soil, wanted.to, 0.0, APART.1),
        (Class::Rain, wanted.rain, beside, APART.0, 0.0),
    ];
    for (slot, (class, asked, to, out, deeper)) in layers.into_iter().enumerate() {
        let found = if asked {
            outlets(&net, &carried, class, &near, &ground)
        } else {
            Vec::new()
        };
        let Some(ring) = Ring::new(widened(&hull, wanted.offset + out)) else {
            continue;
        };
        if found.is_empty() {
            continue;
        }
        let layer = Layer {
            class,
            ground: &ground,
            cover: wanted.cover + deeper,
            fall: rules.fall,
            usage: rules.usage,
        };
        let level = layer.lead(&mut plan, &ring, found, to);
        if let Some(end) = plan.ends.get_mut(slot) {
            *end = Some(level);
        }
    }
    (plan.outlets > 0).then_some(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HULL: [P; 4] = [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];

    fn outlet(x: f64, y: f64, flow: f64) -> Outlet {
        Outlet {
            at: [x, y, 0.0],
            diameter: 0.1,
            units: 0.0,
            flow,
        }
    }

    #[test]
    fn the_pipes_fall_all_the_way_to_the_sewer_and_grow() {
        let ring = Ring::new(widened(&HULL, 1.5)).unwrap_or(Ring {
            points: Vec::new(),
            at: Vec::new(),
        });
        assert!((ring.length() - 44.0).abs() < 1.0e-9);
        let layer = Layer {
            class: Class::Rain,
            ground: &|_| 0.0,
            cover: 0.8,
            fall: 0.01,
            usage: 0.5,
        };
        let found = vec![
            outlet(-0.2, 5.8, 8.0),
            outlet(9.8, 6.2, 8.0),
            outlet(5.0, -0.2, 8.0),
        ];
        let mut plan = Plan::default();
        let end = layer.lead(&mut plan, &ring, found, [5.0, -61.5]);
        assert_eq!(plan.outlets, 3);
        for p in &plan.pipes {
            let (a, b) = (p.path[0], p.path[1]);
            let way = apart([a[0], a[1]], [b[0], b[1]]);
            assert!(a[2] - b[2] >= 0.01 * way - 1.0e-9, "{p:?}");
        }
        // Both ways and the last outlet meet: 24 l/s, 60 m to go with one more manhole between.
        let main: Vec<&Pipe> = plan.pipes.iter().filter(|p| p.flow > 20.0).collect();
        assert_eq!(main.len(), 2);
        assert!((main[0].flow - 24.0).abs() < 1.0e-9 && main[0].diameter > 0.15);
        assert!((main[1].path[1][2] - end).abs() < 1.0e-12);
        // Every pipe ends where another begins, or at the sewer.
        for p in &plan.pipes {
            let at = p.path[1];
            assert!(
                at[1] < -61.0 || plan.pipes.iter().any(|q| q.path[0] == at),
                "{p:?}"
            );
        }
        // The places: two outlets, three corners, the exit, one on the way and the sewer.
        assert_eq!(plan.manholes.len(), 8, "{:?}", plan.manholes);
        assert!(plan.manholes.iter().all(|m| m.top - m.bottom > 0.9));
    }
}
