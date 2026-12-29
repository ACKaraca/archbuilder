//! Where rain and waste water go: the roof area each gutter drains and what it carries, the
//! downpipes it needs, the water of open slabs, and the drains and stacks of the sanitary parts
//! with their fall and their vent.
//!
//! The figures follow the methods of EN 12056: rain falls on the plan of a slope and half its
//! rise, a gutter fills to its rim, a downpipe runs a third full and a stack or drain half full.
//! Everything is read from the model; only [`Rules`] are kept.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::math::Point2;
use arc_base::{Limits, ObjectId, Tolerance};
use arc_doc::{Object, Snapshot};
use arc_geom::{BooleanOp, Containment, Region};
use serde::{Deserialize, Serialize};

use crate::floor_edge::Chain;
use crate::run::{Class, Derived as Run, Domain};
use crate::sizing::{Services, Set};
use crate::types::{self, FLOOR, ROOF, ROOF_EDGE, project};
use crate::{bodies, floor, mep_calc, roof, roof_edge, spatial};

/// The longest text the rules are kept as.
pub const MAX_BYTES: u64 = 1024;
/// The intensities of rain allowed, in litres per second and hectare.
pub const INTENSITY_RANGE: (f64, f64) = (10.0, 2000.0);
/// The factors allowed for how often fixtures are used at once.
pub const USAGE_RANGE: (f64, f64) = (0.1, 2.0);
/// The least falls of a drain allowed, as rise over run.
pub const FALL_RANGE: (f64, f64) = (0.001, 0.1);
/// The rain of a year allowed, in millimeters.
pub const YEARLY_RANGE: (f64, f64) = (0.0, 15_000.0);
/// The diameters allowed for new downpipes, in meters.
pub const PIPE_RANGE: (f64, f64) = (0.05, 0.3);

/// The most downpipes given to one gutter.
const MAX_PIPES: usize = 50;
/// How far a downpipe may start from the line of its gutter and from its height, in meters.
const NEAR: (f64, f64) = (0.3, 0.5);
/// How far the inlet of a drain may lie above and below the top of its slab, in meters.
const INLET: (f64, f64) = (0.3, 1.0);
/// The smallest open area of a slab that is looked at, in square meters.
const LEAST_AREA: f64 = 1.0;
/// The plan length up to which a pipe counts as vertical, in meters.
const UPRIGHT: f64 = 0.3;
/// The longest branch without a vent, in meters: of small pipes, and with one of 80 mm or more.
const UNVENTED: (f64, f64) = (4.0, 10.0);
/// The share of a year's rain a cistern holds.
const CISTERN: f64 = 0.06;
/// The share of the rain on a roof that reaches the cistern.
const CAUGHT: f64 = 0.8;
/// The gap between a wall and a downpipe on it, in meters.
const GAP: f64 = 0.03;
/// How far a gutter's downpipe goes back to find a wall, in meters.
const BACK: f64 = 2.5;

/// What the calculation goes by.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    /// The rain, in litres per second and hectare.
    pub intensity: f64,
    /// How often the sanitary fixtures are used at once: 0.5 in homes, 0.7 in hotels and schools,
    /// 1.0 in public buildings.
    pub usage: f64,
    /// The least fall of a drain, as rise over run.
    pub fall: f64,
    /// The rain of a year, in millimeters; 0 when it is not known.
    pub yearly: f64,
    /// The diameter of new downpipes, in meters.
    pub pipe: f64,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            intensity: 300.0,
            usage: 0.5,
            fall: 0.01,
            yearly: 0.0,
            pipe: 0.1,
        }
    }
}

impl Rules {
    /// Whether the project can keep them.
    #[must_use]
    pub fn valid(&self) -> bool {
        [
            (self.intensity, INTENSITY_RANGE),
            (self.usage, USAGE_RANGE),
            (self.fall, FALL_RANGE),
            (self.yearly, YEARLY_RANGE),
            (self.pipe, PIPE_RANGE),
        ]
        .into_iter()
        .all(|(v, (low, high))| (low..=high).contains(&v))
    }

    /// The rain on `area` square meters, in litres per second.
    #[must_use]
    pub fn rain(&self, area: f64) -> f64 {
        area * self.intensity / 10_000.0
    }
}

/// The rules of the project; the usual ones when it has none.
#[must_use]
pub fn of(snapshot: &Snapshot) -> Rules {
    spatial::project(snapshot)
        .and_then(|p| serde_json::from_str(types::text(&p.values, project::DRAINAGE)?).ok())
        .filter(Rules::valid)
        .unwrap_or_default()
}

/// What the rain of one gutter or open slab needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Rain {
    /// The gutter, slab, or roof whose eaves have no gutter.
    pub element: ObjectId,
    /// Its name.
    pub name: String,
    /// What it is.
    pub kind: Catchment,
    /// The area that catches rain, in square meters.
    pub area: f64,
    /// Its flow, in litres per second.
    pub flow: f64,
    /// The length of the gutter, in meters; 0 for a slab.
    pub length: f64,
    /// What the gutter carries to one outlet, in litres per second; 0 for a slab.
    pub capacity: f64,
    /// The most that flows to one outlet from one side now, in litres per second.
    pub reach: f64,
    /// The rain pipes that take its water.
    pub pipes: Vec<ObjectId>,
    /// How many of the diameter in the rules it needs; `None` when no number is enough.
    pub needed: Option<usize>,
    /// Whether the pipes it has carry the flow where they are.
    pub enough: bool,
}

/// What catches rain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Catchment {
    /// A gutter along eaves.
    Gutter,
    /// The part of a slab with nothing above it.
    Slab,
    /// Eaves without a gutter.
    Eaves,
}

/// A gutter read for its water.
struct Gutter {
    id: ObjectId,
    name: String,
    chain: Chain,
    /// The plan area of its slopes and half their rise.
    area: f64,
    /// The width and depth of the water, and its cross section in square meters.
    water: Water,
}

/// The water a channel holds.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Water {
    area: f64,
    depth: f64,
    /// Its middle, and the height of the bottom, in the profile.
    middle: f64,
    bottom: f64,
}

/// The water the channel `profile` holds up to its lower rim.
fn water(profile: &[[f64; 2]]) -> Option<Water> {
    const SLICES: usize = 400;
    let (low, high) = profile
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[0]), b.max(p[0])));
    let step = (high - low) / SLICES as f64;
    if step.is_nan() || step <= 0.0 {
        return None;
    }
    let at = |k: usize| low + (k as f64 + 0.5) * step;
    // The highest solid on each upright line across the channel.
    let tops: Vec<f64> = (0..SLICES)
        .map(|k| {
            let u = at(k);
            (0..profile.len())
                .filter_map(|i| {
                    let (a, b) = (profile[i], profile[(i + 1) % profile.len()]);
                    ((a[0] < u) != (b[0] < u))
                        .then(|| a[1] + (b[1] - a[1]) * (u - a[0]) / (b[0] - a[0]))
                })
                .fold(f64::MIN, f64::max)
        })
        .collect();
    let deepest = (0..SLICES).min_by(|a, b| tops[*a].total_cmp(&tops[*b]))?;
    let highest =
        |range: std::ops::Range<usize>| range.max_by(|a, b| tops[*a].total_cmp(&tops[*b]));
    let (left, right) = (highest(0..deepest + 1)?, highest(deepest..SLICES)?);
    let rim = tops[left].min(tops[right]);
    let (mut area, mut moment) = (0.0, 0.0);
    for (k, top) in tops.iter().enumerate().take(right + 1).skip(left) {
        let d = (rim - top).max(0.0) * step;
        area += d;
        moment += d * at(k);
    }
    (area > 0.0).then(|| Water {
        area,
        depth: rim - tops[deepest],
        middle: moment / area,
        bottom: tops[deepest],
    })
}

/// How much less a gutter carries when it is `ratio` times as long as its water is deep.
fn length_factor(ratio: f64) -> f64 {
    const TABLE: [(f64, f64); 12] = [
        (50.0, 1.0),
        (75.0, 0.97),
        (100.0, 0.93),
        (125.0, 0.90),
        (150.0, 0.86),
        (175.0, 0.83),
        (200.0, 0.80),
        (225.0, 0.78),
        (250.0, 0.77),
        (275.0, 0.75),
        (300.0, 0.73),
        (500.0, 0.60),
    ];
    if ratio <= TABLE[0].0 {
        return 1.0;
    }
    TABLE
        .windows(2)
        .find(|w| ratio <= w[1].0)
        .map_or(0.60, |w| {
            w[0].1 + (w[1].1 - w[0].1) * (ratio - w[0].0) / (w[1].0 - w[0].0)
        })
}

/// What a level gutter with `water` carries over `length` meters to an outlet, in litres per
/// second.
fn gutter_capacity(water: &Water, length: f64) -> f64 {
    let area = water.area * 1.0e6;
    0.9 * 2.78e-5 * area.powf(1.25) * length_factor(length / water.depth.max(0.01))
}

/// What a rain pipe `diameter` meters wide carries upright, in litres per second.
#[must_use]
pub fn downpipe_capacity(diameter: f64) -> f64 {
    let d = diameter * 1000.0;
    2.5e-4 * 0.25_f64.powf(-0.167) * d.powf(2.667) * 0.33_f64.powf(1.667)
}

/// What a waste stack `diameter` meters wide with an open top carries, in litres per second.
#[must_use]
pub fn stack_capacity(diameter: f64) -> f64 {
    const STACKS: [(f64, f64); 8] = [
        (0.06, 0.5),
        (0.07, 1.5),
        (0.08, 2.0),
        (0.09, 2.7),
        (0.1, 4.0),
        (0.125, 5.8),
        (0.15, 9.5),
        (0.2, 16.0),
    ];
    STACKS
        .iter()
        .rev()
        .find(|(d, _)| diameter + 1.0e-6 >= *d)
        .map_or(0.25, |(_, q)| *q)
}

fn length_of(chain: &Chain) -> f64 {
    chain
        .points
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum()
}

/// The point `s` meters along `chain` and the outward normal there.
fn along(chain: &Chain, s: f64) -> Option<([f64; 3], [f64; 2])> {
    let mut left = s.max(0.0);
    let last = chain.normals.len().checked_sub(1)?;
    for (k, w) in chain.points.windows(2).enumerate() {
        let l = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        if left <= l || k == last {
            let t = if l > 0.0 { (left / l).min(1.0) } else { 0.0 };
            let p = std::array::from_fn(|i| w[0][i] + (w[1][i] - w[0][i]) * t);
            return Some((p, *chain.normals.get(k)?));
        }
        left -= l;
    }
    None
}

/// How far `p` is from `chain` in plan, and how far along it that is.
fn beside(chain: &Chain, p: [f64; 2]) -> (f64, f64) {
    let mut best = (f64::MAX, 0.0);
    let mut before = 0.0;
    for w in chain.points.windows(2) {
        let d = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
        let l = d[0].hypot(d[1]);
        if l <= 0.0 {
            continue;
        }
        let t = (((p[0] - w[0][0]) * d[0] + (p[1] - w[0][1]) * d[1]) / (l * l)).clamp(0.0, 1.0);
        let away = (p[0] - w[0][0] - d[0] * t).hypot(p[1] - w[0][1] - d[1] * t);
        if away < best.0 {
            best = (away, before + l * t);
        }
        before += l;
    }
    best
}

/// The longest stretch of `chain` that runs to one outlet from one side, with outlets at `places`.
fn longest_reach(chain: &Chain, places: &[f64]) -> f64 {
    let whole = length_of(chain);
    let mut at = places.to_vec();
    at.sort_by(f64::total_cmp);
    let (Some(first), Some(last)) = (at.first(), at.last()) else {
        return whole;
    };
    let between = at.windows(2).map(|w| (w[1] - w[0]) / 2.0);
    let ends = if chain.closed {
        let round = (whole - last + first) / 2.0;
        [round, round]
    } else {
        [*first, whole - last]
    };
    between.chain(ends).fold(0.0, f64::max)
}

/// Where `n` outlets stand on `chain`: at both ends and evenly between them.
fn places(chain: &Chain, n: usize) -> Vec<f64> {
    let whole = length_of(chain);
    let parts = if chain.closed {
        n
    } else {
        n.saturating_sub(1).max(1)
    };
    (0..n).map(|k| whole * k as f64 / parts as f64).collect()
}

/// The slopes of the roof over its edges `edges`: their plan area and half their rise.
fn caught(roof: &roof::Derived, edges: &BTreeSet<usize>) -> f64 {
    let outline = &roof.surface.outline;
    let mut areas: BTreeMap<usize, (f64, f64, f64)> = BTreeMap::new();
    for (k, points, plane) in roof.surface.falls() {
        if !edges.contains(&k) {
            continue;
        }
        let e = areas.entry(k).or_insert((0.0, f64::MAX, f64::MIN));
        e.0 += floor::signed_area(&points).abs();
        for p in &points {
            let z = plane.grad[0] * p[0] + plane.grad[1] * p[1];
            e.1 = e.1.min(z);
            e.2 = e.2.max(z);
        }
    }
    areas
        .into_iter()
        .map(|(k, (area, low, high))| {
            let width = match (outline.get(k), outline.get((k + 1) % outline.len().max(1))) {
                (Some(a), Some(b)) => (b[0] - a[0]).hypot(b[1] - a[1]),
                _ => 0.0,
            };
            // Slanting rain meets the slope too: half its rise over its mean width.
            area + width * (high - low).max(0.0) / 2.0
        })
        .sum()
}

/// The gutters of the project and the eaves without one: the roof, its name and the area.
fn gutters(snapshot: &Snapshot) -> (Vec<Gutter>, Vec<(ObjectId, String, f64)>) {
    let mut found = Vec::new();
    let mut open = Vec::new();
    let edges = spatial::objects(snapshot, ROOF_EDGE);
    for object in spatial::objects(snapshot, ROOF) {
        let Ok(roof) = roof::Derived::of(snapshot, &object) else {
            continue;
        };
        let mut left: BTreeSet<usize> = (0..roof.roof.edges.len())
            .filter(|k| roof.roof.edges[*k].slope.is_some())
            .collect();
        for edge in edges.iter().filter(|e| e.header.owner == Some(object.id)) {
            let Some(d) = roof_edge::Derived::of(snapshot, edge) else {
                continue;
            };
            let Some(water) = (d.element.role == roof_edge::Role::Gutter)
                .then(|| water(&d.element.profile))
                .flatten()
            else {
                continue;
            };
            for chain in d.chains {
                let on: BTreeSet<usize> = d
                    .element
                    .edges
                    .iter()
                    .copied()
                    .filter(|k| {
                        roof.surface.outline.get(*k).is_some_and(|p| {
                            let starts = chain.points.iter().take(chain.normals.len());
                            starts
                                .into_iter()
                                .any(|q| (p[0] - q[0]).hypot(p[1] - q[1]) < 1.0e-6)
                        })
                    })
                    .collect();
                left.retain(|k| !on.contains(k));
                found.push(Gutter {
                    id: edge.id,
                    name: types::text(&edge.values, 0).unwrap_or_default().to_owned(),
                    area: caught(&roof, &on),
                    chain,
                    water,
                });
            }
        }
        let area = caught(&roof, &left);
        if area >= LEAST_AREA {
            let name = types::text(&object.values, 0).unwrap_or_default();
            open.push((object.id, name.to_owned(), area));
        }
    }
    (found, open)
}

/// The parts of the slabs with nothing above them: the slab, its name, its top and the part.
pub(crate) fn open_slabs(snapshot: &Snapshot) -> Vec<(ObjectId, String, f64, Region)> {
    let slabs: Vec<(std::sync::Arc<Object>, f64, Region)> = spatial::objects(snapshot, FLOOR)
        .into_iter()
        .filter_map(|o| {
            let d = floor::Derived::of(snapshot, &o)?;
            Some((o, d.top, d.boundary.region().ok()?))
        })
        .collect();
    let mut covers: Vec<(f64, Region)> = slabs.iter().map(|s| (s.1, s.2.clone())).collect();
    for object in spatial::objects(snapshot, ROOF) {
        if let Ok(roof) = roof::Derived::of(snapshot, &object)
            && let Some(region) = bodies::region(&roof.surface.outline)
        {
            covers.push((roof.surface.top(), region));
        }
    }
    slabs
        .iter()
        .filter_map(|(object, top, region)| {
            let rest = covers.iter().filter(|(z, _)| *z > top + 0.5).try_fold(
                region.clone(),
                |rest, (_, over)| {
                    let (t, l) = (&Tolerance::DEFAULT, &Limits::DEFAULT);
                    arc_geom::boolean(&rest, over, BooleanOp::Difference, t, l)
                        .unwrap_or(Some(rest))
                },
            )?;
            (bodies::area(&rest) >= LEAST_AREA).then(|| {
                let name = types::text(&object.values, 0).unwrap_or_default();
                (object.id, name.to_owned(), *top, rest)
            })
        })
        .collect()
}

fn within(region: &Region, p: [f64; 2]) -> bool {
    region
        .classify(Point2::new(p[0], p[1]), &Tolerance::DEFAULT)
        .is_ok_and(|c| c != Containment::Outside)
}

/// The upper end of the rain pipe `run`.
fn inlet(run: &Run) -> Option<[f64; 3]> {
    let path = run.world_path();
    let (a, b) = (*path.first()?, *path.last()?);
    Some(if a[2] >= b[2] { a } else { b })
}

fn rain_pipes(snapshot: &Snapshot) -> Vec<Run> {
    crate::run::all(snapshot)
        .into_iter()
        .filter(|d| {
            d.run.domain == Domain::Pipe
                && d.system.as_ref().is_some_and(|s| s.class == Class::Rain)
        })
        .collect()
}

/// How many outlets a gutter needs for pipes of the rules; `None` when no number is enough.
fn outlets(gutter: &Gutter, rules: &Rules) -> Option<usize> {
    let whole = length_of(&gutter.chain);
    let rate = rules.rain(gutter.area) / whole.max(1.0e-6);
    let pipe = downpipe_capacity(rules.pipe);
    (1..=MAX_PIPES).find(|n| {
        let at = places(&gutter.chain, *n);
        let reach = longest_reach(&gutter.chain, &at);
        // A pipe between two others takes the water of both sides.
        let sides = if *n > 2 || gutter.chain.closed {
            2.0
        } else {
            1.0
        };
        rate * reach <= gutter_capacity(&gutter.water, reach) && rate * reach * sides <= pipe
    })
}

/// What takes the rain of the project, and the flow each rain pipe takes in at its upper end, in
/// litres per second.
#[must_use]
pub fn rain(snapshot: &Snapshot) -> (Vec<Rain>, BTreeMap<ObjectId, f64>) {
    let rules = of(snapshot);
    let pipes = rain_pipes(snapshot);
    let mut flows: BTreeMap<ObjectId, f64> = BTreeMap::new();
    let (gutters, open) = gutters(snapshot);
    let mut out = Vec::new();
    for g in &gutters {
        let whole = length_of(&g.chain);
        let flow = rules.rain(g.area);
        let z = g.chain.points.first().map_or(0.0, |p| p[2]) + g.water.bottom;
        let mut on: Vec<(f64, &Run)> = pipes
            .iter()
            .filter_map(|r| {
                let p = inlet(r)?;
                let (away, s) = beside(&g.chain, [p[0], p[1]]);
                (away <= NEAR.0 && (p[2] - z).abs() <= NEAR.1).then_some((s, r))
            })
            .collect();
        on.sort_by(|a, b| a.0.total_cmp(&b.0));
        let at: Vec<f64> = on.iter().map(|(s, _)| *s).collect();
        let reach = longest_reach(&g.chain, &at);
        let mut enough = !on.is_empty();
        for (k, (s, r)) in on.iter().enumerate() {
            // The stretch of the gutter between the middles to its neighbors.
            let side = |next: Option<&f64>, end: f64, round: f64| match next {
                Some(n) => (n - s).abs() / 2.0,
                None if g.chain.closed => round,
                None => end,
            };
            let round = (whole - at[at.len() - 1] + at[0]) / 2.0;
            let before = side(k.checked_sub(1).and_then(|k| at.get(k)), *s, round);
            let after = side(at.get(k + 1), whole - s, round);
            let share = flow * (before + after) / whole.max(1.0e-6);
            *flows.entry(r.id).or_default() += share;
            enough &= share <= downpipe_capacity(r.run.diameter) + 1.0e-9;
        }
        let capacity = gutter_capacity(&g.water, reach);
        let to_one = flow * reach / whole.max(1.0e-6);
        out.push(Rain {
            element: g.id,
            name: g.name.clone(),
            kind: Catchment::Gutter,
            area: g.area,
            flow,
            length: whole,
            capacity,
            reach: to_one,
            pipes: on.iter().map(|(_, r)| r.id).collect(),
            needed: outlets(g, &rules),
            enough: enough && to_one <= capacity + 1.0e-9,
        });
    }
    for (id, name, top, part) in open_slabs(snapshot) {
        let area = bodies::area(&part);
        let flow = rules.rain(area);
        let on: Vec<&Run> = pipes
            .iter()
            .filter(|r| {
                inlet(r).is_some_and(|p| {
                    p[2] <= top + INLET.0
                        && p[2] >= top - INLET.1
                        && !flows.contains_key(&r.id)
                        && within(&part, [p[0], p[1]])
                })
            })
            .collect();
        let each = flow / on.len().max(1) as f64;
        out.push(Rain {
            element: id,
            name,
            kind: Catchment::Slab,
            area,
            flow,
            length: 0.0,
            capacity: 0.0,
            reach: each,
            needed: (1..=MAX_PIPES).find(|n| flow / *n as f64 <= downpipe_capacity(rules.pipe)),
            enough: !on.is_empty() && on.iter().all(|r| each <= downpipe_capacity(r.run.diameter)),
            pipes: on.iter().map(|r| r.id).collect(),
        });
        flows.extend(on.iter().map(|r| (r.id, each)));
    }
    for (id, name, area) in open {
        let flow = rules.rain(area);
        out.push(Rain {
            element: id,
            name,
            kind: Catchment::Eaves,
            area,
            flow,
            length: 0.0,
            capacity: 0.0,
            reach: flow,
            pipes: Vec::new(),
            needed: None,
            enough: false,
        });
    }
    (out, flows)
}

/// The volume of a cistern for the rain of the gutters and open slabs of `rows`, in cubic meters;
/// `None` when the rain of a year is not known.
#[must_use]
pub fn cistern(rules: &Rules, rows: &[Rain]) -> Option<f64> {
    let caught: f64 = rows
        .iter()
        .filter(|r| r.kind != Catchment::Eaves)
        .map(|r| r.area)
        .sum();
    (rules.yearly > 0.0).then(|| caught * rules.yearly / 1000.0 * CAUGHT * CISTERN)
}

/// A downpipe to make: its way in project coordinates, from the gutter down.
#[derive(Debug, Clone, PartialEq)]
pub struct Downpipe {
    /// The gutter it drains.
    pub gutter: ObjectId,
    /// Its way.
    pub path: Vec<[f64; 3]>,
}

/// The outlines of the walls in plan with the heights they stand between.
fn wall_faces(snapshot: &Snapshot) -> Vec<Vec<[f64; 2]>> {
    spatial::objects(snapshot, types::WALL)
        .iter()
        .flat_map(|o| crate::cleanup::wall_outline(snapshot, o))
        .collect()
}

/// How far from `p` in the direction `d` the first of `walls` begins, no farther than [`BACK`].
fn wall_behind(walls: &[Vec<[f64; 2]>], p: [f64; 2], d: [f64; 2]) -> Option<f64> {
    walls
        .iter()
        .flat_map(|w| (0..w.len()).map(move |k| (w[k], w[(k + 1) % w.len()])))
        .filter_map(|(a, b)| {
            let e = [b[0] - a[0], b[1] - a[1]];
            let cross = d[0] * e[1] - d[1] * e[0];
            if cross.abs() < 1.0e-9 {
                return None;
            }
            let q = [a[0] - p[0], a[1] - p[1]];
            let t = (q[0] * e[1] - q[1] * e[0]) / cross;
            let s = (q[0] * d[1] - q[1] * d[0]) / cross;
            ((0.0..=1.0).contains(&s) && (0.0..=BACK).contains(&t)).then_some(t)
        })
        .min_by(f64::total_cmp)
}

/// The downpipes the gutters without any still need, each from its gutter back to the wall under
/// it and down to the elevation 0.
#[must_use]
pub fn downpipes(snapshot: &Snapshot) -> Vec<Downpipe> {
    /// How far from the end of a gutter a wall is looked for, in meters.
    const ASIDE: usize = 20;
    let rules = of(snapshot);
    let walls = wall_faces(snapshot);
    let done: BTreeSet<ObjectId> = rain(snapshot)
        .0
        .into_iter()
        .filter(|r| r.kind == Catchment::Gutter && !r.pipes.is_empty())
        .map(|r| r.element)
        .collect();
    let mut out = Vec::new();
    for g in gutters(snapshot).0 {
        let Some(n) = outlets(&g, &rules).filter(|_| !done.contains(&g.id)) else {
            continue;
        };
        let whole = length_of(&g.chain);
        for s in places(&g.chain, n) {
            // A corner of the eaves stands out over both walls: go in along the gutter until one
            // is behind the pipe.
            let inward = if s > whole / 2.0 { -0.1 } else { 0.1 };
            let found = (0..=ASIDE).find_map(|k| {
                let (p, n) = along(&g.chain, s + inward * k as f64)?;
                let behind = wall_behind(&walls, [p[0], p[1]], [-n[0], -n[1]])?;
                Some((p, n, Some(behind)))
            });
            let Some((p, normal, behind)) =
                found.or_else(|| along(&g.chain, s).map(|(p, n)| (p, n, None)))
            else {
                continue;
            };
            let u = g.water.middle;
            let out_at = |u: f64, z: f64| [p[0] + normal[0] * u, p[1] + normal[1] * u, z];
            let top = p[2] + g.water.bottom;
            let mut path = vec![out_at(u, top)];
            if let Some(face) = behind {
                let back = rules.pipe / 2.0 + GAP - face;
                let across = (u - back).abs();
                if across > 0.02 {
                    path.push(out_at(u, top - 0.1));
                    path.push(out_at(back, top - 0.1 - across.min(1.0)));
                }
            }
            let end = path.last().copied().unwrap_or([p[0], p[1], top]);
            if end[2] > 0.1 {
                path.push([end[0], end[1], 0.0]);
                out.push(Downpipe { gutter: g.id, path });
            }
        }
    }
    out
}

/// What is wrong with a drain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Finding {
    /// It carries less than flows in.
    Small,
    /// It falls less than the rules ask for.
    Flat,
    /// It rises toward the outlet.
    Rising,
    /// The water of a part goes too far to a stack without a vent.
    Unvented,
    /// The set has no pipe open at the top and no vent.
    NoVent,
}

impl Finding {
    /// The name in command results.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Flat => "flat",
            Self::Rising => "rising",
            Self::Unvented => "unvented",
            Self::NoVent => "no_vent",
        }
    }
}

/// A waste or rain pipe and what flows in it.
#[derive(Debug, Clone, PartialEq)]
pub struct Drain {
    /// The pipe.
    pub run: ObjectId,
    /// Its name.
    pub name: String,
    /// Whether it carries rain.
    pub rain: bool,
    /// The drainage units of the parts before it; 0 for rain.
    pub units: f64,
    /// The flow, in litres per second.
    pub flow: f64,
    /// Its diameter, in meters.
    pub diameter: f64,
    /// What it carries, in litres per second.
    pub capacity: f64,
    /// Its fall toward the outlet as rise over run; `None` for an upright pipe.
    pub fall: Option<f64>,
    /// What is wrong with it.
    pub findings: Vec<Finding>,
}

/// The flow of `units` drainage units, of which the largest part has `largest`.
pub(crate) fn waste_flow(usage: f64, units: f64, largest: f64) -> f64 {
    (usage * units.max(0.0).sqrt()).max(0.5 * largest.max(0.0).sqrt())
}

/// The plan length of `run`.
fn plan_length(run: &Run) -> f64 {
    run.run
        .path
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum()
}

/// Whether `run` counts as upright.
pub(crate) fn upright(run: &Run) -> bool {
    let rise = run
        .run
        .path
        .first()
        .zip(run.run.path.last())
        .map_or(0.0, |(a, b)| (a[2] - b[2]).abs());
    let plan = plan_length(run);
    plan <= UPRIGHT || rise > 2.0 * plan
}

/// What a pipe `diameter` wide carries, in litres per second: upright, or falling `fall`.
pub(crate) fn capacity(diameter: f64, fall: Option<f64>, rain: bool) -> f64 {
    match fall {
        None if rain => downpipe_capacity(diameter),
        None => stack_capacity(diameter),
        Some(fall) => {
            let filling = if rain { 0.7 } else { 0.5 };
            1000.0 * mep_calc::drain_capacity(diameter, fall, filling, mep_calc::DRAIN_ROUGHNESS)
        }
    }
}

/// The least fall of `run` toward the end nearest to `exit`, or to its lower end.
fn fall(run: &Run, exit: Option<[f64; 3]>) -> Option<f64> {
    if upright(run) {
        return None;
    }
    let path = run.world_path();
    let (a, b) = (*path.first()?, *path.last()?);
    let far = |p: [f64; 3], q: [f64; 3]| (p[0] - q[0]).hypot(p[1] - q[1]).hypot(p[2] - q[2]);
    let back = match exit {
        Some(e) => far(a, e) < far(b, e),
        None => a[2] < b[2],
    };
    // The flattest part counts: a drop at the drain does not help the way after it.
    path.windows(2)
        .filter_map(|w| {
            let plan = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
            let down = if back {
                w[1][2] - w[0][2]
            } else {
                w[0][2] - w[1][2]
            };
            (plan > UPRIGHT).then(|| down / plan)
        })
        .min_by(f64::total_cmp)
}

/// The way of `terminal` along the drains to the first upright pipe, and whether a pipe of 80 mm
/// or more is on it.
fn branch(services: &Services, set: &Set, terminal: ObjectId) -> (f64, bool) {
    let (mut length, mut wide) = (0.0, false);
    let mut at = terminal;
    let mut entry: Option<[f64; 3]> = None;
    let mut seen = BTreeSet::new();
    while let Some((up, point)) = set.parent.get(&at) {
        if !seen.insert(*up) {
            break;
        }
        if let Some(run) = services.run(at) {
            if upright(run) {
                return (length, wide);
            }
            wide |= run.run.diameter >= 0.08 - 1.0e-6;
            if let Some(e) = entry {
                length += (point[0] - e[0]).hypot(point[1] - e[1]);
            }
        }
        entry = Some(*point);
        at = *up;
    }
    (length, wide)
}

/// The drains of the project, and the parts whose water goes too far without a vent.
#[must_use]
pub fn drains(snapshot: &Snapshot) -> (Vec<Drain>, Vec<(ObjectId, String, f64)>) {
    let rules = of(snapshot);
    let services = Services::of(snapshot);
    let joined: BTreeSet<usize> = services
        .net
        .links
        .iter()
        .flat_map(|(i, j)| [*i, *j])
        .chain(services.net.tees.iter().map(|(i, _)| *i))
        .collect();
    let mut out = Vec::new();
    let mut far = Vec::new();
    for set in services.sets() {
        let rain = match set.class {
            Some(Class::Rain) => true,
            Some(Class::Soil) => false,
            _ => continue,
        };
        let runs = || {
            set.parent
                .keys()
                .chain([&set.root])
                .filter_map(|id| services.run(*id))
        };
        let highest = set
            .terminals
            .keys()
            .filter_map(|t| set.parent.get(t).map(|(_, p)| p[2]))
            .fold(f64::MIN, f64::max);
        let vented = rain
            || runs().any(|r| r.system.as_ref().is_some_and(|s| s.class == Class::Vent))
            || services.net.ports.iter().enumerate().any(|(i, p)| {
                !p.connector
                    && !joined.contains(&i)
                    && p.point[2] > highest
                    && runs().any(|r| r.id == p.element && upright(r))
            });
        for (id, (sum, largest, _)) in services.accumulate(&set) {
            let Some(run) = services.run(id) else {
                continue;
            };
            let exit = set.parent.get(&id).map(|(_, p)| *p);
            let fall = fall(run, exit);
            let flow = if rain {
                sum
            } else {
                waste_flow(rules.usage, sum, largest)
            };
            let carries = capacity(run.run.diameter, fall.map(|f| f.max(0.0)), rain);
            let mut findings = Vec::new();
            match fall {
                Some(f) if f < -1.0e-6 => findings.push(Finding::Rising),
                Some(f) if f < rules.fall - 1.0e-6 => findings.push(Finding::Flat),
                _ => {}
            }
            // A pipe that does not fall is told as such, not as too small.
            if carries < flow - 1.0e-9 && fall.is_none_or(|f| f > 1.0e-6) {
                findings.push(Finding::Small);
            }
            if id == set.root && !vented {
                findings.push(Finding::NoVent);
            }
            out.push(Drain {
                run: id,
                name: run.name.clone(),
                rain,
                units: if rain { 0.0 } else { sum },
                flow,
                diameter: run.run.diameter,
                capacity: carries,
                fall,
                findings,
            });
        }
        if !rain {
            for terminal in set.terminals.keys() {
                let (length, wide) = branch(&services, &set, *terminal);
                if length > if wide { UNVENTED.1 } else { UNVENTED.0 } {
                    let name = crate::pressure::name_of(snapshot, *terminal);
                    far.push((*terminal, name, length));
                }
            }
        }
    }
    out.sort_by(|a, b| {
        (a.findings.is_empty(), a.rain, &a.name).cmp(&(b.findings.is_empty(), b.rain, &b.name))
    });
    (out, far)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    #[test]
    fn capacities_follow_the_published_tables() {
        // A 100 mm downpipe a third full carries 10.7 l/s.
        assert!((downpipe_capacity(0.1) - 10.7).abs() < 0.1);
        assert!((stack_capacity(0.1) - 4.0).abs() < 1.0e-9);
        // A half round gutter, 150 mm wide: 8836 mm² and 0.9 · 2.38 l/s.
        let half: Vec<[f64; 2]> = (0..=32)
            .map(|k| PI * f64::from(k) / 32.0)
            .map(|a| [-0.075 * a.cos(), -0.075 * a.sin()])
            .chain((0..=32).rev().map(|k| {
                let a = PI * f64::from(k) / 32.0;
                [-0.076 * a.cos(), -0.076 * a.sin()]
            }))
            .collect();
        let water = water(&half).unwrap_or_default();
        assert!((water.area * 1.0e6 - 8836.0).abs() < 60.0, "{water:?}");
        assert!((gutter_capacity(&water, 3.0) - 2.14).abs() < 0.03);
        // 200 times as long as deep: a fifth less.
        assert!((gutter_capacity(&water, 15.0) / gutter_capacity(&water, 3.0) - 0.8).abs() < 0.01);
    }
}
