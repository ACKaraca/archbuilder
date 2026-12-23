//! Flows of a services network and the sizes they ask of its runs.
//!
//! Every terminal's rating is added to each run on its way to the source of its connected set:
//! an equipment component, or else the lowest free run end.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::family::def::Category;
use crate::family::loaded::{self, Component};
use crate::mep_calc::{self, AIR, WATER};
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
        _ => None,
    }
}

struct Item {
    category: Category,
    numbers: BTreeMap<String, f64>,
}

/// The components of the network with their category and numbers.
fn items(snapshot: &Snapshot) -> BTreeMap<ObjectId, Item> {
    network::equipment(snapshot)
        .into_iter()
        .filter_map(|(id, _, numbers)| {
            let component = spatial::get(snapshot, id).and_then(|o| Component::of(&o))?;
            let category = loaded::resolve(snapshot, &component)
                .ok()?
                .definition
                .header
                .category;
            Some((id, Item { category, numbers }))
        })
        .collect()
}

/// Elements that touch, per connector domain.
type Graph = BTreeMap<(&'static str, ObjectId), BTreeSet<ObjectId>>;

fn touching(net: &Network) -> Graph {
    // Elements that touch, per connector domain.
    let mut graph = Graph::new();
    let mut touch = |domain: &'static str, a: ObjectId, b: ObjectId| {
        graph.entry((domain, a)).or_default().insert(b);
        graph.entry((domain, b)).or_default().insert(a);
    };
    for (i, j) in &net.links {
        if let (Some(a), Some(b)) = (net.ports.get(*i), net.ports.get(*j)) {
            touch(a.domain, a.element, b.element);
        }
    }
    for (i, main) in &net.tees {
        if let Some(a) = net.ports.get(*i) {
            touch(a.domain, a.element, *main);
        }
    }
    graph
}

/// Per run of the set: the summed rating, the largest one and the largest terminal connector.
fn accumulate(
    net: &Network,
    graph: &Graph,
    runs: &BTreeMap<ObjectId, &Derived>,
    set: &[ObjectId],
    (domain, class, root): (&str, Option<Class>, ObjectId),
    value: &dyn Fn(&ObjectId) -> f64,
) -> BTreeMap<ObjectId, (f64, f64, f64)> {
    // shortcut: a looped network is sized along one tree of it; balance loops when they occur.
    let mut parent: BTreeMap<ObjectId, ObjectId> = BTreeMap::new();
    let mut queue = VecDeque::from([root]);
    while let Some(id) = queue.pop_front() {
        for &next in graph.get(&(domain, id)).into_iter().flatten() {
            if next != root && !parent.contains_key(&next) {
                parent.insert(next, id);
                queue.push_back(next);
            }
        }
    }
    // Per run: the summed rating, the largest one and the largest terminal connector.
    let mut load: BTreeMap<ObjectId, (f64, f64, f64)> = BTreeMap::new();
    for terminal in set.iter().filter(|id| value(id) > 0.0) {
        let connector = net
            .ports
            .iter()
            .filter(|p| p.element == *terminal && p.domain == domain && p.class == class)
            .map(|p| p.size)
            .fold(0.0, f64::max);
        let mut at = *terminal;
        while let Some(&up) = parent.get(&at) {
            if runs.contains_key(&up) {
                let sum = load.entry(up).or_default();
                sum.0 += value(terminal);
                sum.1 = sum.1.max(value(terminal));
                sum.2 = sum.2.max(connector);
            }
            at = up;
        }
    }
    load
}

/// The sizes of the runs of the connected sets; with `only`, of the runs of that system.
#[must_use]
pub fn size(snapshot: &Snapshot, only: Option<ObjectId>, method: Method) -> Vec<Row> {
    let net = Network::of(snapshot);
    let items = items(snapshot);
    let runs: BTreeMap<ObjectId, &Derived> = net.runs.iter().map(|d| (d.id, d)).collect();
    let graph = touching(&net);
    let used: BTreeSet<usize> = net
        .links
        .iter()
        .flat_map(|(i, j)| [*i, *j])
        .chain(net.tees.iter().map(|(i, _)| *i))
        .collect();

    let mut done: BTreeSet<(&str, ObjectId)> = BTreeSet::new();
    let mut out = Vec::new();
    for &(domain, start) in graph.keys() {
        if done.contains(&(domain, start)) {
            continue;
        }
        let mut set = vec![start];
        done.insert((domain, start));
        let mut at = 0;
        while let Some(&id) = set.get(at) {
            for &next in graph.get(&(domain, id)).into_iter().flatten() {
                if done.insert((domain, next)) {
                    set.push(next);
                }
            }
            at += 1;
        }
        let class = set
            .iter()
            .filter_map(|id| runs.get(id))
            .find_map(|d| d.system.as_ref().map(|s| s.class))
            .or_else(|| {
                net.ports
                    .iter()
                    .find(|p| p.domain == domain && set.contains(&p.element))
                    .and_then(|p| p.class)
            });
        let Some(key) = rating(domain, class) else {
            continue;
        };
        let value = |id: &ObjectId| {
            items
                .get(id)
                .filter(|i| domain != "duct" || i.category == Category::AirTerminal)
                .and_then(|i| i.numbers.get(key))
                .copied()
                .unwrap_or(0.0)
                .max(0.0)
        };
        let root = set
            .iter()
            .copied()
            .find(|id| {
                value(id) <= 0.0
                    && items
                        .get(id)
                        .is_some_and(|i| i.category == Category::MechanicalEquipment)
            })
            .or_else(|| {
                net.ports
                    .iter()
                    .enumerate()
                    .filter(|(i, p)| {
                        !p.connector
                            && p.domain == domain
                            && !used.contains(i)
                            && set.contains(&p.element)
                    })
                    .min_by(|a, b| a.1.point[2].total_cmp(&b.1.point[2]))
                    .map(|(_, p)| p.element)
            });
        let Some(root) = root else {
            continue;
        };
        let loads = accumulate(&net, &graph, &runs, &set, (domain, class, root), &value);
        for (id, (sum, largest, connector)) in loads {
            let Some(d) = runs.get(&id) else {
                continue;
            };
            if only.is_some() && d.system.as_ref().map(|s| s.id) != only {
                continue;
            }
            if let Some(row) = choose(d, class, sum, largest, connector, method) {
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
    sum: f64,
    largest: f64,
    connector: f64,
    method: Method,
) -> Option<Row> {
    let (fluid, litres, friction, speed) = match (d.run.domain, class) {
        (Domain::Duct, _) => (AIR, sum, 1.0, 5.0),
        (Domain::Pipe, Some(Class::ColdWater | Class::HotWater | Class::Circulation)) => {
            (WATER, mep_calc::supply_flow(sum), 200.0, 1.5)
        }
        (Domain::Pipe, Some(Class::Soil)) => (
            WATER,
            mep_calc::drainage_flow(sum, 0.5 * largest.sqrt()),
            0.0,
            0.0,
        ),
        (Domain::Pipe, _) => (WATER, sum, 200.0, 1.5),
        _ => return None,
    };
    let flow = litres / 1000.0;
    let round = d.run.shape == Shape::Round;
    let (size, field) = if round {
        (d.run.diameter, "diameter")
    } else {
        (d.run.width, "width")
    };
    let roughness = if d.run.domain == Domain::Duct {
        9.0e-5
    } else {
        4.5e-5
    };
    let (new_size, velocity) = if class == Some(Class::Soil) && d.run.domain == Domain::Pipe {
        let fitting = next_of(&PIPES, connector);
        let diameter = PIPES
            .into_iter()
            .find(|n| {
                *n >= fitting
                    && mep_calc::drain_capacity(*n, fall(d), 0.5, mep_calc::DRAIN_ROUGHNESS) >= flow
            })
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
