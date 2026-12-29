//! What air and water lose on their way through ducts and pipes: friction, bends, branches, parts
//! and terminals, the machine that has to make up for it, and what must be throttled where the way
//! is easier than the worst one.
//!
//! The coefficients are usual ones for bends and branches, not those of a maker.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::mep_calc::{self, AIR, Fluid, GAS, WATER};
use crate::run::{Class, Derived, Domain, Shape};
use crate::sizing::{self, Services, Set};
use crate::{spatial, types};

/// The loss coefficient of a bend of 90 degrees in a duct and in a pipe.
const BEND: (f64, f64) = (0.25, 0.5);
/// The coefficient of a branch, taken with the speed in the branch.
const BRANCH: f64 = 1.0;
/// The coefficient of passing a branch, taken with the speed after it.
const PASSING: f64 = 0.2;
/// The coefficient of a valve, damper or other part on the way that names none.
const PART: f64 = 1.5;
/// The number of a family that replaces it.
pub const LOSS_FACTOR: &str = "loss_factor";
/// The number of a family for the pressure its terminal needs, in pascals.
pub const PRESSURE_DROP: &str = "pressure_drop";
/// Gravity, in meters per second squared.
const G: f64 = 9.81;
/// The rated powers of standard motors, in watts.
const MOTORS: [f64; 27] = [
    60.0, 90.0, 120.0, 180.0, 250.0, 370.0, 550.0, 750.0, 1100.0, 1500.0, 2200.0, 3000.0, 4000.0,
    5500.0, 7500.0, 11000.0, 15000.0, 18500.0, 22000.0, 30000.0, 37000.0, 45000.0, 55000.0,
    75000.0, 90000.0, 110_000.0, 132_000.0,
];
/// How much larger than the power at the shaft a motor is.
const MOTOR_RESERVE: f64 = 1.15;

/// What the calculation takes when the model does not say.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    /// The pressure every terminal needs, in pascals, in place of the usual one of its class.
    pub terminal: Option<f64>,
    /// The share added to the pressure of the machine.
    pub margin: f64,
    /// The efficiency of the fan or pump.
    pub efficiency: f64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            terminal: None,
            margin: 0.1,
            efficiency: 0.6,
        }
    }
}

/// The way of the medium between a terminal and its source; pressures in pascals.
#[derive(Debug, Clone, PartialEq)]
pub struct Way {
    /// The terminal.
    pub terminal: ObjectId,
    /// Its name.
    pub name: String,
    /// Its flow in litres per second.
    pub flow: f64,
    /// The length of duct or pipe, there and back in a closed system, in meters.
    pub length: f64,
    /// Lost to friction.
    pub friction: f64,
    /// Lost in bends, branches and parts.
    pub fittings: f64,
    /// Needed by the terminal.
    pub needed: f64,
    /// The height the water is lifted by, as pressure; less than zero downward.
    pub lift: f64,
    /// All of them.
    pub total: f64,
    /// How much less than the worst way: what a damper or valve has to take away.
    pub excess: f64,
}

/// Everything one fan or pump moves.
#[derive(Debug, Clone, PartialEq)]
pub struct Circuit {
    /// The machine or the run with the free end.
    pub source: ObjectId,
    /// Its name.
    pub name: String,
    /// What it carries; the supply of a closed system stands for its return as well.
    pub class: Option<Class>,
    /// The flow at the source in litres per second.
    pub flow: f64,
    /// The pressure of the worst way, with the margin.
    pub pressure: f64,
    /// The power at the shaft of the fan or pump in watts; 0 for gas.
    pub power: f64,
    /// The next standard motor in watts; 0 for gas and when there is none that large.
    pub motor: f64,
    /// The ways, the worst first.
    pub ways: Vec<Way>,
}

/// The class a return is counted with.
fn together(class: Option<Class>) -> Option<Class> {
    match class {
        Some(Class::HeatingReturn) => Some(Class::HeatingSupply),
        Some(Class::ChilledReturn) => Some(Class::ChilledSupply),
        other => other,
    }
}

const fn fluid(domain: Domain, class: Option<Class>) -> Fluid {
    match (domain, class) {
        (Domain::Duct, _) => AIR,
        (_, Some(Class::Gas)) => GAS,
        _ => WATER,
    }
}

/// The clear area of a run and the round diameter that has its friction.
fn bore(d: &Derived) -> (f64, f64) {
    let inner = |v: f64| (v - 2.0 * d.run.lining).max(1.0e-3);
    let pi = std::f64::consts::PI;
    match d.run.shape {
        Shape::Round => {
            let bore = inner(d.run.diameter);
            (pi * bore * bore / 4.0, bore)
        }
        Shape::Oval => {
            let (a, b) = (inner(d.run.width), inner(d.run.height));
            let (long, short) = (a.max(b), a.min(b));
            let area = pi * short * short / 4.0 + (long - short) * short;
            let around = pi * short + 2.0 * (long - short);
            (area, 1.55 * area.powf(0.625) / around.powf(0.25))
        }
        _ => {
            let (a, b) = (inner(d.run.width), inner(d.run.height));
            (a * b, mep_calc::equivalent_diameter(a, b))
        }
    }
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// How far along `path` the point nearest to `p` is.
fn station(path: &[[f64; 3]], p: [f64; 3]) -> f64 {
    let (mut best, mut at, mut before) = (f64::INFINITY, 0.0, 0.0);
    for w in path.windows(2) {
        let &[a, b] = w else { continue };
        let length = distance(a, b);
        if length <= 0.0 {
            continue;
        }
        let dot: f64 = (0..3).map(|k| (p[k] - a[k]) * (b[k] - a[k])).sum();
        let t = (dot / (length * length)).clamp(0.0, 1.0);
        let gap = distance(p, [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t));
        if gap < best {
            (best, at) = (gap, before + t * length);
        }
        before += length;
    }
    at
}

/// The unit direction of `path` at `s`, toward its end.
fn direction(path: &[[f64; 3]], s: f64) -> [f64; 3] {
    let mut before = 0.0;
    let mut found = [0.0; 3];
    for w in path.windows(2) {
        let &[a, b] = w else { continue };
        let length = distance(a, b);
        if length <= 0.0 {
            continue;
        }
        found = [0, 1, 2].map(|k| (b[k] - a[k]) / length);
        before += length;
        if s <= before {
            break;
        }
    }
    found
}

/// The part of a run the medium passes on its way.
struct Leg<'a> {
    run: &'a Derived,
    path: Vec<[f64; 3]>,
    /// Where it comes in, from the terminal, and where it goes on to the source.
    from: f64,
    to: f64,
    /// The element before it, toward the terminal.
    child: ObjectId,
}

/// The runs between `terminal` and the source, and the parts it passes with the run before each.
fn legs<'a>(
    services: &'a Services,
    set: &Set,
    terminal: ObjectId,
) -> Vec<Result<Leg<'a>, ObjectId>> {
    let mut out = Vec::new();
    let mut child = terminal;
    while let Some((id, point)) = set.parent.get(&child) {
        if let Some(run) = services.run(*id) {
            let path = run.world_path();
            let from = station(&path, *point);
            let to = match set.parent.get(id) {
                Some((_, next)) => station(&path, *next),
                // The free end the medium comes from: the one farther from here.
                None => {
                    let length: f64 = path.windows(2).map(|w| distance(w[0], w[1])).sum();
                    if from > length / 2.0 { 0.0 } else { length }
                }
            };
            out.push(Ok(Leg {
                run,
                path,
                from,
                to,
                child,
            }));
        } else if *id != set.root {
            out.push(Err(*id));
        }
        child = *id;
    }
    out
}

/// The longest way of `set`, in meters.
pub(crate) fn longest(services: &Services, set: &Set) -> f64 {
    set.terminals
        .keys()
        .map(|t| {
            legs(services, set, *t)
                .iter()
                .flatten()
                .map(|l| (l.to - l.from).abs())
                .sum()
        })
        .fold(0.0, f64::max)
}

/// The summed and the greatest rating that pass each element, and where each run takes them in.
struct Loads {
    sums: BTreeMap<ObjectId, (f64, f64)>,
    children: BTreeMap<ObjectId, Vec<(ObjectId, [f64; 3])>>,
}

impl Loads {
    fn of(set: &Set) -> Self {
        let mut sums: BTreeMap<ObjectId, (f64, f64)> = BTreeMap::new();
        for (terminal, value) in &set.terminals {
            let mut at = Some(*terminal);
            while let Some(id) = at {
                let sum = sums.entry(id).or_default();
                *sum = (sum.0 + value, sum.1.max(*value));
                at = set.parent.get(&id).map(|(up, _)| *up);
            }
        }
        for sum in sums.values_mut() {
            sum.0 = sum.0.min(set.at_once);
        }
        let mut children: BTreeMap<ObjectId, Vec<(ObjectId, [f64; 3])>> = BTreeMap::new();
        for (id, (up, point)) in &set.parent {
            if sums.contains_key(id) {
                children.entry(*up).or_default().push((*id, *point));
            }
        }
        Self { sums, children }
    }
}

/// The friction and the loss in bends, branches and parts from `terminal` to the source of `set`,
/// and the length.
fn losses(services: &Services, set: &Set, loads: &Loads, terminal: ObjectId) -> [f64; 3] {
    let [mut friction, mut fittings, mut length] = [0.0; 3];
    // Pressure of the speed of a flow in litres per second.
    let dynamic = |run: &Derived, litres: f64| {
        let speed = litres / 1000.0 / bore(run).0;
        fluid(run.run.domain, set.class).density * speed * speed / 2.0
    };
    let flow = |(sum, largest): (f64, f64)| sizing::litres(set.class, sum, largest);
    let mut last: Option<&Derived> = None;
    let ways = legs(services, set, terminal);
    for (k, leg) in ways.iter().enumerate() {
        let leg = match leg {
            Ok(leg) => leg,
            Err(part) => {
                // A pump on the way adds pressure; it loses none.
                let factor = if services.machine(*part) {
                    0.0
                } else {
                    services.number(*part, LOSS_FACTOR).unwrap_or(PART)
                };
                let beside = last.or_else(|| ways.get(k + 1)?.as_ref().ok().map(|l| l.run));
                if let Some((run, sum)) = beside.zip(loads.sums.get(part)) {
                    fittings += factor * dynamic(run, flow(*sum));
                }
                continue;
            }
        };
        let inlets: Vec<(f64, (f64, f64))> = loads
            .children
            .get(&leg.run.id)
            .into_iter()
            .flatten()
            .filter_map(|(id, point)| Some((station(&leg.path, *point), *loads.sums.get(id)?)))
            .collect();
        let forward = leg.to >= leg.from;
        // What flows at `s` came in farther from the source.
        let at = |s: f64| {
            let before = inlets
                .iter()
                .filter(|(p, _)| if forward { *p <= s } else { *p >= s });
            flow(before.fold((0.0, 0.0), |a, (_, b)| (a.0 + b.0, f64::max(a.1, b.1))))
        };
        let (low, high) = (leg.from.min(leg.to), leg.from.max(leg.to));
        let mut stops: Vec<f64> = inlets.iter().map(|(s, _)| *s).collect();
        stops.retain(|s| *s > low + 1.0e-6 && *s < high - 1.0e-6);
        stops.extend([low, high]);
        stops.sort_by(f64::total_cmp);
        stops.dedup_by(|a, b| (*a - *b).abs() < 1.0e-6);
        let (_, round) = bore(leg.run);
        for pair in stops.windows(2) {
            let &[a, b] = pair else { continue };
            friction += (b - a)
                * mep_calc::pressure_gradient(
                    at(f64::midpoint(a, b)) / 1000.0,
                    round,
                    sizing::roughness(leg.run.run.domain),
                    fluid(leg.run.run.domain, set.class),
                );
        }
        let step = if forward { 1.0e-4 } else { -1.0e-4 };
        for s in stops.iter().filter(|s| **s > low && **s < high) {
            fittings += PASSING * dynamic(leg.run, at(s + step));
        }
        length += high - low;
        fittings += bends(leg, low, high, &|s| dynamic(leg.run, at(s)));
        if let Some((child, sum)) = services.run(leg.child).zip(loads.sums.get(&leg.child)) {
            let whole: f64 = leg.path.windows(2).map(|w| distance(w[0], w[1])).sum();
            let end = leg.from < 0.05 || leg.from > whole - 0.05;
            let factor = if end { corner(child, leg) } else { BRANCH };
            fittings += factor * dynamic(child, flow(*sum));
        }
        last = Some(leg.run);
    }
    [friction, fittings, length]
}

const fn bend_of(domain: Domain) -> f64 {
    if matches!(domain, Domain::Duct) {
        BEND.0
    } else {
        BEND.1
    }
}

/// The loss in the bends of a leg between two stations.
fn bends(leg: &Leg<'_>, low: f64, high: f64, dynamic: &dyn Fn(f64) -> f64) -> f64 {
    let mut s = 0.0;
    leg.path
        .windows(3)
        .map(|w| {
            s += distance(w[0], w[1]);
            if s <= low || s >= high {
                return 0.0;
            }
            let angle = crate::run::turn(w[0], w[1], w[2]);
            bend_of(leg.run.run.domain) * angle / std::f64::consts::FRAC_PI_2 * dynamic(s)
        })
        .sum()
}

/// The coefficient of the joint between the end of `child` and the end of the run of `leg`.
fn corner(child: &Derived, leg: &Leg<'_>) -> f64 {
    let path = child.world_path();
    let Some(joint) = leg
        .path
        .first()
        .zip(leg.path.last())
        .map(|(a, b)| if leg.from < 0.05 { *a } else { *b })
    else {
        return 0.0;
    };
    let along = direction(&path, station(&path, joint));
    let onward = direction(&leg.path, leg.from);
    // Either may be drawn the other way round; a bend is at most a right angle here.
    let dot: f64 = (0..3).map(|k| along[k] * onward[k]).sum();
    bend_of(child.run.domain) * dot.abs().min(1.0).acos() / std::f64::consts::FRAC_PI_2
}

/// What a terminal of `class` needs when neither it nor the caller says, in pascals.
fn usual(class: Option<Class>, domain: &str) -> f64 {
    match class {
        Some(
            Class::HeatingSupply
            | Class::HeatingReturn
            | Class::ChilledSupply
            | Class::ChilledReturn,
        ) => 10_000.0,
        Some(Class::ColdWater | Class::HotWater | Class::Circulation | Class::Fire) => 100_000.0,
        Some(Class::Gas) => 0.0,
        _ if domain == "duct" => 30.0,
        _ => 0.0,
    }
}

/// The name of an element; of a component without one that of its family.
pub(crate) fn name_of(snapshot: &Snapshot, id: ObjectId) -> String {
    let own = |id| {
        let object = spatial::get(snapshot, id)?;
        types::text(&object.values, 0).map(str::to_owned)
    };
    let family = || {
        let component = crate::family::loaded::Component::of(&*spatial::get(snapshot, id)?)?;
        let family_type = spatial::get(snapshot, component.family_type)?;
        own(crate::family::loaded::FamilyType::of(&family_type)?.family)
    };
    own(id)
        .filter(|n| !n.is_empty())
        .or_else(family)
        .unwrap_or_default()
}

/// The height of `id`: where its first run meets it, or the free end of a run.
fn height(services: &Services, set: &Set, id: ObjectId) -> f64 {
    let end = || {
        let path = services.run(id)?.world_path();
        path.iter().map(|p| p[2]).reduce(f64::min)
    };
    set.parent
        .get(&id)
        .map(|(_, p)| p[2])
        .or_else(end)
        .or_else(|| {
            set.parent
                .values()
                .find(|(up, _)| *up == id)
                .map(|(_, p)| p[2])
        })
        .unwrap_or(0.0)
}

/// The circuits of the project's ducts and pressure pipes; with `only`, those a run of that system
/// is in.
#[must_use]
pub fn circuits(snapshot: &Snapshot, only: Option<ObjectId>, options: &Options) -> Vec<Circuit> {
    let services = Services::of(snapshot);
    let mut found: BTreeMap<(ObjectId, Option<u32>), Circuit> = BTreeMap::new();
    for set in services.sets() {
        let of_system = |id: &ObjectId| {
            services
                .run(*id)
                .is_some_and(|d| d.system.as_ref().map(|s| s.id) == only)
        };
        if matches!(set.class, Some(Class::Soil | Class::Rain))
            || (only.is_some() && !of_system(&set.root) && !set.parent.keys().any(of_system))
        {
            continue;
        }
        let loads = Loads::of(&set);
        let class = together(set.class);
        let open = matches!(
            class,
            Some(Class::ColdWater | Class::HotWater | Class::Fire)
        );
        let circuit = found
            .entry((set.root, class.map(Class::code)))
            .or_insert_with(|| Circuit {
                source: set.root,
                name: name_of(snapshot, set.root),
                class,
                flow: 0.0,
                pressure: 0.0,
                power: 0.0,
                motor: 0.0,
                ways: Vec::new(),
            });
        let whole = loads.sums.get(&set.root).map_or(0.0, |(sum, largest)| {
            sizing::litres(set.class, *sum, *largest)
        });
        circuit.flow = circuit.flow.max(whole);
        for (terminal, value) in &set.terminals {
            if !set.parent.contains_key(terminal) {
                continue;
            }
            let [friction, fittings, length] = losses(&services, &set, &loads, *terminal);
            if let Some(way) = circuit.ways.iter_mut().find(|w| w.terminal == *terminal) {
                // The other half of a closed circuit.
                way.friction += friction;
                way.fittings += fittings;
                way.length += length;
                continue;
            }
            let needed = services
                .number(*terminal, PRESSURE_DROP)
                .filter(|v| *v >= 0.0)
                .or(options.terminal)
                .unwrap_or_else(|| usual(set.class, set.domain));
            circuit.ways.push(Way {
                terminal: *terminal,
                name: name_of(snapshot, *terminal),
                flow: sizing::litres(set.class, *value, *value),
                length,
                friction,
                fittings,
                needed,
                lift: if open {
                    let rise =
                        height(&services, &set, *terminal) - height(&services, &set, set.root);
                    WATER.density * G * rise
                } else {
                    0.0
                },
                total: 0.0,
                excess: 0.0,
            });
        }
    }
    let mut out: Vec<Circuit> = found.into_values().filter(|c| !c.ways.is_empty()).collect();
    for c in &mut out {
        finish(c, options);
    }
    out
}

/// The sums of a circuit whose ways are complete.
fn finish(c: &mut Circuit, options: &Options) {
    for way in &mut c.ways {
        way.total = way.friction + way.fittings + way.needed + way.lift;
    }
    c.ways.sort_by(|a, b| {
        b.total
            .total_cmp(&a.total)
            .then_with(|| a.name.cmp(&b.name))
    });
    let worst = c.ways.first().map_or(0.0, |w| w.total.max(0.0));
    for way in &mut c.ways {
        way.excess = worst - way.total;
    }
    if c.class == Some(Class::Gas) {
        c.pressure = worst;
        return;
    }
    c.pressure = worst * (1.0 + options.margin);
    c.power = c.flow / 1000.0 * c.pressure / options.efficiency;
    c.motor = MOTORS
        .into_iter()
        .find(|m| *m >= c.power * MOTOR_RESERVE)
        .unwrap_or(0.0);
}
