//! Flows of a services network and the sizes they ask of its runs.
//!
//! Every terminal's rating is added to each run on its way to the source of its connected set:
//! an equipment component, or else the lowest free run end.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::drainage::{self, Rules};
use crate::family::def::Category;
use crate::family::loaded::{self, Component};
use crate::mep_calc::{self, AIR, GAS, WATER};
use crate::network::{self, Network};
use crate::run::{Class, Derived, Domain, Shape};
use crate::spatial;

/// The standard round duct diameters in meters.
const DUCTS: [f64; 22] = [
    0.08, 0.1, 0.125, 0.16, 0.2, 0.25, 0.315, 0.355, 0.4, 0.45, 0.5, 0.56, 0.63, 0.71, 0.8, 0.9,
    1.0, 1.12, 1.25, 1.4, 1.6, 2.0,
];
/// The nominal pipe diameters in meters.
const PIPES: [f64; 14] = [
    0.015, 0.02, 0.025, 0.032, 0.04, 0.05, 0.065, 0.08, 0.1, 0.125, 0.15, 0.2, 0.25, 0.3,
];

/// The least diameter of a pipe of fire water, in meters.
const LEAST_FIRE_PIPE: f64 = 0.025;

/// What a gas pipe at mains pressure of a building may lose from the meter to the last appliance,
/// in pascals: one millibar.
const GAS_LOSS: f64 = 100.0;
/// The share of the fittings: half as much as the pipe loses.
const GAS_FITTINGS: f64 = 1.5;
/// The fastest gas in a building, in meters per second.
const GAS_SPEED: f64 = 6.0;

/// The roughness of sheet metal ducts and of steel pipes, in meters.
pub(crate) const fn roughness(domain: Domain) -> f64 {
    if matches!(domain, Domain::Duct) {
        9.0e-5
    } else {
        4.5e-5
    }
}

/// How duct and pipe sizes are chosen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Method {
    /// Lose no more than these pascals per meter.
    Friction(Option<f64>),
    /// Run no faster than these meters per second.
    Velocity(Option<f64>),
}

/// The flow of one run and the size it asks for.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The run.
    pub run: ObjectId,
    /// Its name.
    pub name: String,
    /// The design flow in litres per second.
    pub flow: f64,
    /// The diameter or width now.
    pub size: f64,
    /// The diameter or width chosen.
    pub new_size: f64,
    /// The record field that holds it: `diameter` or `width`.
    pub field: &'static str,
    /// The velocity in the chosen size in meters per second; 0 for drains.
    pub velocity: f64,
}

/// What a terminal of a `domain` set of `class` is rated by.
fn rating(domain: &str, class: Option<Class>) -> Option<&'static str> {
    match (domain, class) {
        ("duct", _) => Some("flow"),
        ("pipe", Some(Class::ColdWater | Class::HotWater | Class::Circulation)) => {
            Some("loading_units")
        }
        ("pipe", Some(Class::Soil)) => Some("drainage_units"),
        (
            "pipe",
            Some(
                Class::HeatingSupply
                | Class::HeatingReturn
                | Class::ChilledSupply
                | Class::ChilledReturn
                | Class::Fire,
            ),
        ) => Some("water_flow"),
        ("pipe", Some(Class::Gas)) => Some("gas_flow"),
        _ => None,
    }
}

struct Item {
    category: Category,
    /// Whether it is a hose reel.
    hose: bool,
    numbers: BTreeMap<String, f64>,
}

/// The components of the network with their category and numbers.
fn items(snapshot: &Snapshot) -> BTreeMap<ObjectId, Item> {
    network::equipment(snapshot)
        .into_iter()
        .filter_map(|(id, _, numbers)| {
            let component = spatial::get(snapshot, id).and_then(|o| Component::of(&o))?;
            let resolved = loaded::resolve(snapshot, &component).ok()?;
            let header = &resolved.definition.header;
            let drop = numbers.get(crate::pressure::PRESSURE_DROP).copied();
            let item = Item {
                category: header.category,
                hose: crate::fire_water::is_hose(&header.ifc_type, drop),
                numbers,
            };
            Some((id, item))
        })
        .collect()
}

/// Where an element meets another.
pub(crate) struct Edge {
    /// The other element.
    pub to: ObjectId,
    /// The point they meet at.
    pub point: [f64; 3],
    /// The class of the end or connector on this element.
    mine: Option<Class>,
    /// The class of the one on the other element.
    theirs: Option<Class>,
}

/// Runs and components joined for one class, with the way of each to the source.
pub(crate) struct Set {
    /// `duct` or `pipe`.
    pub domain: &'static str,
    /// The class.
    pub class: Option<Class>,
    /// The source: equipment, or the run with the free end the medium comes from.
    pub root: ObjectId,
    /// The next element toward the source and the point it is met at.
    pub parent: BTreeMap<ObjectId, (ObjectId, [f64; 3])>,
    /// The terminals with their rating.
    pub terminals: BTreeMap<ObjectId, f64>,
    /// The most the terminals take at once, however many there are.
    pub at_once: f64,
}

/// The services network with the ratings of its components.
pub(crate) struct Services {
    pub net: Network,
    /// The rain each rain pipe takes in at its upper end, in litres per second.
    rain: BTreeMap<ObjectId, f64>,
    items: BTreeMap<ObjectId, Item>,
    fire: crate::fire_water::Rules,
    edges: BTreeMap<(&'static str, ObjectId), Vec<Edge>>,
}

impl Services {
    pub fn of(snapshot: &Snapshot) -> Self {
        let net = Network::of(snapshot);
        let raining = |d: &Derived| d.system.as_ref().is_some_and(|s| s.class == Class::Rain);
        let rain = if net.runs.iter().any(raining) {
            crate::drainage::rain(snapshot).1
        } else {
            BTreeMap::new()
        };
        let mut edges: BTreeMap<(&'static str, ObjectId), Vec<Edge>> = BTreeMap::new();
        let mut touch = |a: &network::Port, to: ObjectId, theirs: Option<Class>| {
            for (from, to, mine, theirs) in [
                (a.element, to, a.class, theirs),
                (to, a.element, theirs, a.class),
            ] {
                edges.entry((a.domain, from)).or_default().push(Edge {
                    to,
                    point: a.point,
                    mine,
                    theirs,
                });
            }
        };
        for (i, j) in &net.links {
            if let (Some(a), Some(b)) = (net.ports.get(*i), net.ports.get(*j)) {
                touch(a, b.element, b.class);
            }
        }
        for (i, main) in &net.tees {
            if let Some(a) = net.ports.get(*i) {
                touch(a, *main, None);
            }
        }
        Self {
            items: items(snapshot),
            fire: crate::fire_water::of(snapshot),
            rain,
            net,
            edges,
        }
    }

    /// The run `id`.
    pub fn run(&self, id: ObjectId) -> Option<&Derived> {
        self.net.runs.iter().find(|d| d.id == id)
    }

    /// The number `key` of the component `id`.
    pub fn number(&self, id: ObjectId, key: &str) -> Option<f64> {
        self.items.get(&id)?.numbers.get(key).copied()
    }

    /// Whether `id` is a machine: it moves or makes the medium.
    pub fn machine(&self, id: ObjectId) -> bool {
        self.items
            .get(&id)
            .is_some_and(|i| i.category == Category::MechanicalEquipment)
    }

    /// Where the medium can go on from `id`, reached through an end of the class `entered`: a run
    /// joins all it touches, a component only its connectors of that class, so that a supply and
    /// a return through one radiator stay two.
    fn onward(
        &self,
        domain: &'static str,
        id: ObjectId,
        entered: Option<Class>,
    ) -> impl Iterator<Item = &Edge> {
        let run = !self.items.contains_key(&id);
        self.edges
            .get(&(domain, id))
            .into_iter()
            .flatten()
            .filter(move |e| run || e.mine == entered)
    }

    /// The elements joined to the run `start`.
    fn joined(&self, domain: &'static str, start: ObjectId) -> BTreeMap<ObjectId, Option<Class>> {
        let mut set = BTreeMap::from([(start, None)]);
        let mut queue = VecDeque::from([(start, None)]);
        while let Some((id, entered)) = queue.pop_front() {
            for e in self.onward(domain, id, entered) {
                if let std::collections::btree_map::Entry::Vacant(free) = set.entry(e.to) {
                    free.insert(e.theirs);
                    queue.push_back((e.to, e.theirs));
                }
            }
        }
        set
    }

    /// The sets that have ratings and a source.
    pub fn sets(&self) -> Vec<Set> {
        let used: BTreeSet<usize> = self
            .net
            .links
            .iter()
            .flat_map(|(i, j)| [*i, *j])
            .chain(self.net.tees.iter().map(|(i, _)| *i))
            .collect();
        let mut done: BTreeSet<ObjectId> = BTreeSet::new();
        let mut out = Vec::new();
        for start in &self.net.runs {
            let domain = network::connector_domain(start.run.domain);
            if !done.insert(start.id) {
                continue;
            }
            let joined = self.joined(domain, start.id);
            done.extend(joined.keys());
            let class = joined
                .keys()
                .filter_map(|id| self.run(*id))
                .find_map(|d| d.system.as_ref().map(|s| s.class))
                .or_else(|| joined.values().find_map(|c| *c));
            let raining = domain == "pipe" && class == Some(Class::Rain);
            let key = rating(domain, class);
            if key.is_none() && !raining {
                continue;
            }
            let terminals: BTreeMap<ObjectId, f64> = joined
                .keys()
                .filter_map(|id| {
                    if raining {
                        return self.rain.get(id).map(|flow| (*id, *flow));
                    }
                    let item = self.items.get(id)?;
                    let air = domain != "duct" || item.category == Category::AirTerminal;
                    let value = item
                        .numbers
                        .get(key?)
                        .copied()
                        .filter(|v| air && *v > 0.0)?;
                    Some((*id, value))
                })
                .collect();
            // A pump or valve that the medium passes through is on the way, not its source.
            let passed = |id: ObjectId| {
                self.edges.get(&(domain, id)).is_some_and(|e| {
                    e.iter()
                        .filter(|e| Some(&e.mine) == joined.get(&id))
                        .count()
                        > 1
                })
            };
            let machine = || {
                joined
                    .keys()
                    .copied()
                    .find(|id| self.machine(*id) && !terminals.contains_key(id) && !passed(*id))
            };
            let free = || {
                self.net
                    .ports
                    .iter()
                    .enumerate()
                    .filter(|(i, p)| {
                        !p.connector
                            && p.domain == domain
                            && !used.contains(i)
                            && joined.contains_key(&p.element)
                    })
                    .min_by(|a, b| a.1.point[2].total_cmp(&b.1.point[2]))
                    .map(|(_, p)| p.element)
            };
            // Mains water, gas and fire water come from outside.
            let mains = matches!(class, Some(Class::ColdWater | Class::Gas | Class::Fire));
            let root = if mains {
                free().or_else(machine)
            } else {
                machine().or_else(free)
            };
            if let Some(root) = root {
                let entered = joined.get(&root).copied().flatten();
                let at_once = if class == Some(Class::Fire) {
                    let sum = |hose: bool| {
                        let of = |id: &ObjectId| self.items.get(id).is_some_and(|i| i.hose);
                        let some = terminals.iter().filter(|(id, _)| of(id) == hose);
                        some.map(|(_, flow)| flow).sum::<f64>()
                    };
                    self.fire.at_once(sum(false), sum(true))
                } else {
                    f64::INFINITY
                };
                out.push(Set {
                    domain,
                    class,
                    root,
                    parent: self.tree(domain, root, entered),
                    terminals,
                    at_once,
                });
            }
        }
        out
    }

    // shortcut: a looped network is taken along one tree of it; balance loops when they occur.
    fn tree(
        &self,
        domain: &'static str,
        root: ObjectId,
        entered: Option<Class>,
    ) -> BTreeMap<ObjectId, (ObjectId, [f64; 3])> {
        let mut parent = BTreeMap::new();
        let mut queue = VecDeque::from([(root, entered)]);
        while let Some((id, entered)) = queue.pop_front() {
            for e in self.onward(domain, id, entered) {
                if e.to != root && !parent.contains_key(&e.to) {
                    parent.insert(e.to, (id, e.point));
                    queue.push_back((e.to, e.theirs));
                }
            }
        }
        parent
    }

    /// Per run of `set`: the summed rating, the largest one and the largest terminal connector.
    pub fn accumulate(&self, set: &Set) -> BTreeMap<ObjectId, (f64, f64, f64)> {
        let mut load: BTreeMap<ObjectId, (f64, f64, f64)> = BTreeMap::new();
        for (terminal, value) in &set.terminals {
            let connector = self
                .net
                .ports
                .iter()
                .filter(|p| {
                    p.element == *terminal && p.domain == set.domain && p.class == set.class
                })
                .map(|p| p.size)
                .fold(0.0, f64::max);
            let mut at = *terminal;
            // A rain pipe takes its water in itself.
            if set.class == Some(Class::Rain) {
                let own = load.entry(at).or_default();
                own.0 += value;
                own.1 = own.1.max(*value);
            }
            while let Some((up, _)) = set.parent.get(&at) {
                let sum = load.entry(*up).or_default();
                sum.0 += value;
                sum.1 = sum.1.max(*value);
                sum.2 = sum.2.max(connector);
                at = *up;
            }
        }
        for sum in load.values_mut() {
            sum.0 = sum.0.min(set.at_once);
        }
        load
    }
}

/// The flow in litres per second that a summed rating of `class` asks for; `largest` is the
/// greatest single one.
pub(crate) fn litres(class: Option<Class>, sum: f64, largest: f64) -> f64 {
    match class {
        Some(Class::ColdWater | Class::HotWater | Class::Circulation) => mep_calc::supply_flow(sum),
        Some(Class::Soil) => drainage::waste_flow(0.5, sum, largest),
        // Cubic meters per hour.
        Some(Class::Gas) => sum / 3.6,
        _ => sum,
    }
}

/// The sizes of the runs of the connected sets; with `only`, of the runs of that system.
#[must_use]
pub fn size(snapshot: &Snapshot, only: Option<ObjectId>, method: Method) -> Vec<Row> {
    let services = Services::of(snapshot);
    let rules = crate::drainage::of(snapshot);
    let mut out = Vec::new();
    for set in services.sets() {
        let gas = if set.class == Some(Class::Gas) {
            let longest = crate::pressure::longest(&services, &set);
            Some(GAS_LOSS / (longest * GAS_FITTINGS).max(1.0))
        } else {
            None
        };
        for (id, load) in services.accumulate(&set) {
            let Some(d) = services.run(id) else {
                continue;
            };
            if only.is_some() && d.system.as_ref().map(|s| s.id) != only {
                continue;
            }
            if let Some(row) = choose(d, set.class, load, gas, method, &rules) {
                out.push(row);
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name).then(a.run.cmp(&b.run)));
    out
}

fn next_of(sizes: &[f64], at_least: f64) -> f64 {
    sizes
        .iter()
        .copied()
        .find(|s| *s + 1.0e-9 >= at_least)
        .or_else(|| sizes.last().copied())
        .unwrap_or(at_least)
}

/// The fall per meter of plan length of a run, at least 1 cm/m.
fn fall(d: &Derived) -> f64 {
    let path = &d.run.path;
    let plan: f64 = path
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum();
    let drop = path
        .first()
        .zip(path.last())
        .map_or(0.0, |(a, b)| (a[2] - b[2]).abs());
    if plan > 0.0 {
        (drop / plan).clamp(0.01, 0.05)
    } else {
        0.01
    }
}

/// The size of one run for a summed rating.
fn choose(
    d: &Derived,
    class: Option<Class>,
    (sum, largest, connector): (f64, f64, f64),
    gas: Option<f64>,
    method: Method,
    rules: &Rules,
) -> Option<Row> {
    let litres = match class {
        Some(Class::Soil) => drainage::waste_flow(rules.usage, sum, largest),
        _ => litres(class, sum, largest),
    };
    let (fluid, friction, speed) = match (d.run.domain, gas) {
        (Domain::Duct, _) => (AIR, 1.0, 5.0),
        (Domain::Pipe, Some(gradient)) => (GAS, gradient, GAS_SPEED),
        // Fire water runs only when it burns: the loss and speed of it may be greater.
        (Domain::Pipe, None) if class == Some(Class::Fire) => (WATER, 2500.0, 5.0),
        (Domain::Pipe, None) => (WATER, 200.0, 1.5),
        _ => return None,
    };
    let flow = litres / 1000.0;
    let round = d.run.shape == Shape::Round;
    let (size, field) = if round {
        (d.run.diameter, "diameter")
    } else {
        (d.run.width, "width")
    };
    let roughness = roughness(d.run.domain);
    let drain = matches!(class, Some(Class::Soil | Class::Rain)) && d.run.domain == Domain::Pipe;
    let (new_size, velocity) = if drain {
        let rain = class == Some(Class::Rain);
        let fitting = next_of(&PIPES, connector.max(if rain { 0.05 } else { 0.0 }));
        let fall = (!drainage::upright(d)).then(|| fall(d).max(rules.fall));
        let diameter = PIPES
            .into_iter()
            .find(|n| *n >= fitting && drainage::capacity(*n, fall, rain) >= litres)
            .unwrap_or(0.3);
        (diameter, 0.0)
    } else {
        let exact = match method {
            Method::Friction(limit) => {
                mep_calc::diameter_for_gradient(flow, limit.unwrap_or(friction), roughness, fluid)
            }
            Method::Velocity(limit) => {
                mep_calc::diameter_for_velocity(flow, limit.unwrap_or(speed))
            }
        };
        // Gas is never faster than this, whatever its pipe may lose.
        let exact = if gas.is_some() {
            exact.max(mep_calc::diameter_for_velocity(flow, GAS_SPEED))
        } else {
            exact
        };
        let exact = if class == Some(Class::Fire) {
            exact.max(LEAST_FIRE_PIPE)
        } else {
            exact
        };
        if round {
            let sizes: &[f64] = if d.run.domain == Domain::Duct {
                &DUCTS
            } else {
                &PIPES
            };
            let diameter = next_of(sizes, exact);
            (diameter, mep_calc::velocity(flow, diameter))
        } else {
            // The height stays; the width is rounded up to 50 mm.
            let width = mep_calc::rectangle_width(exact, d.run.height);
            let width = ((width / 0.05).ceil() * 0.05).clamp(0.1, 5.0);
            (width, flow / (width * d.run.height))
        }
    };
    Some(Row {
        run: d.id,
        name: d.name.clone(),
        flow: litres,
        size,
        new_size,
        field,
        velocity,
    })
}
