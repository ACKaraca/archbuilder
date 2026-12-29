//! The cables of the project and the trays and conduits they lie in: the way each takes, how
//! full every tray is, and the size it needs.
//!
//! The cables are those of the circuits, of the data and television outlets and of the fire
//! alarm. Each takes the trays and conduits that suit it as far as they lead it on, and the
//! shortest way along the axes between them. Everything is read from the model; nothing is kept.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::circuit;
use crate::low_voltage::{self, Device, Kind};
use crate::network::Network;
use crate::run::{self, Class, Derived, Domain, Shape};

type P = [f64; 3];

/// The share of a tray that cables may fill.
pub const TRAY_FILL: f64 = 0.4;
/// What is left free for later cables, as a share.
pub const RESERVE: f64 = 0.2;
/// How much longer a way outside of trays counts, so that a cable goes to a tray near it.
const OUTSIDE: f64 = 1.5;
/// Shorter pieces of a tray do not count as used, in meters.
const LEAST: f64 = 0.05;
/// What is added to a cable for its bends and ends.
const SPARE: f64 = 1.1;

/// The standard widths of trays, in meters.
pub const WIDTHS: [f64; 9] = [0.05, 0.1, 0.15, 0.2, 0.3, 0.4, 0.5, 0.6, 0.8];
/// The standard diameters of conduits, in meters.
pub const DIAMETERS: [f64; 8] = [0.016, 0.02, 0.025, 0.032, 0.04, 0.05, 0.063, 0.075];

/// What a cable is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Service {
    /// The power of a circuit.
    Power,
    /// Data and television.
    Data,
    /// The fire alarm.
    Alarm,
}

impl Service {
    /// The name in command results.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Power => "power",
            Self::Data => "data",
            Self::Alarm => "alarm",
        }
    }

    /// Whether it may lie in a run of a system of `class`; any run without a system will do.
    fn suits(self, class: Option<Class>) -> bool {
        match class {
            None => true,
            Some(Class::Power | Class::Lighting) => self == Self::Power,
            Some(Class::Data) => self == Self::Data,
            Some(Class::FireAlarm) => self == Self::Alarm,
            Some(_) => false,
        }
    }
}

/// A cable from where it starts through what it feeds.
#[derive(Debug, Clone, PartialEq)]
pub struct Cable {
    /// The circuit, or the device at its end.
    pub id: ObjectId,
    /// Its name.
    pub name: String,
    /// What it comes from.
    pub from: String,
    /// What it is for.
    pub service: Service,
    /// Its conductors, such as `5×2.5 mm²`.
    pub kind: String,
    /// Its outer diameter, in meters.
    pub diameter: f64,
    /// How many of it lie side by side.
    pub count: usize,
    /// The points it leads through.
    pub points: Vec<P>,
    /// Its length on the way it takes, bends and ends included, in meters.
    pub length: f64,
    /// The runs it lies in.
    pub runs: Vec<ObjectId>,
}

/// How full a tray or conduit is.
#[derive(Debug, Clone, PartialEq)]
pub struct Fill {
    /// The run.
    pub run: ObjectId,
    /// Its name.
    pub name: String,
    /// Its size as text.
    pub size: String,
    /// The most cables side by side in it.
    pub cables: usize,
    /// The share they fill where they are the most.
    pub share: f64,
    /// The share they may fill.
    pub allowed: f64,
    /// The standard width or diameter it needs, with the reserve; `None` when the largest is
    /// too small.
    pub needed: Option<f64>,
    /// The width or diameter it has.
    pub has: f64,
    /// Whether it is a conduit.
    pub conduit: bool,
    /// Whether cables of power and of data lie in it together.
    pub mixed: bool,
}

/// The cables and what they lie in.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    /// The cables, by what they are for and name.
    pub cables: Vec<Cable>,
    /// The trays and conduits, the fullest first.
    pub runs: Vec<Fill>,
}

/// The usual outer diameter in millimeters of a cable with three or five conductors of
/// `section` square millimeters, and how many cables that takes.
fn power_cable(section: f64, five: bool) -> (f64, usize) {
    const TABLE: [(f64, f64, f64); 17] = [
        (1.5, 12.0, 14.0),
        (2.5, 13.0, 15.0),
        (4.0, 15.0, 17.0),
        (6.0, 16.0, 18.5),
        (10.0, 18.0, 21.0),
        (16.0, 20.5, 24.0),
        (25.0, 25.0, 29.0),
        (35.0, 27.0, 32.0),
        (50.0, 31.0, 36.0),
        (70.0, 35.0, 41.0),
        (95.0, 40.0, 47.0),
        (120.0, 43.0, 51.0),
        (150.0, 48.0, 56.0),
        (185.0, 53.0, 62.0),
        (240.0, 59.0, 70.0),
        (300.0, 65.0, 77.0),
        (f64::INFINITY, 65.0, 77.0),
    ];
    // Above 300 square millimeters several cables share the current.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a wire is 1000 square millimeters at most"
    )]
    let count = (section / 300.0).ceil().clamp(1.0, 10.0) as usize;
    #[expect(clippy::cast_precision_loss, reason = "ten at most")]
    let each = section / count as f64;
    let row = TABLE.iter().find(|r| r.0 >= each - 1.0e-9);
    let d = row.map_or(77.0, |r| if five { r.2 } else { r.1 });
    (d, count)
}

fn manhattan(a: P, b: P) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).abs()).sum()
}

/// A place on a run where a cable can change to another run.
struct Node {
    run: usize,
    /// How far along the run.
    at: f64,
    /// The nodes of other runs at the same place.
    joined: Vec<usize>,
}

/// The trays and conduits as a net of ways.
struct Ways {
    runs: Vec<Derived>,
    paths: Vec<Vec<P>>,
    nodes: Vec<Node>,
    /// The nodes of each run.
    on: Vec<Vec<usize>>,
}

/// The nearest point of `path` to `p`: how far along it, and how far off by the axes.
fn onto(path: &[P], p: P) -> (f64, f64) {
    let mut best = (0.0, f64::INFINITY);
    let mut done = 0.0;
    for (a, b) in path.iter().zip(path.iter().skip(1)) {
        let (q, _) = run::nearest_on_segment(p, *a, *b);
        let off = manhattan(p, q);
        if off < best.1 {
            best = (done + run::distance(*a, q), off);
        }
        done += run::distance(*a, *b);
    }
    best
}

/// A cost for the queue: a length in micrometers.
fn cost(v: f64) -> u64 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a length in a building, never negative"
    )]
    let out = (v * 1.0e6) as u64;
    out
}

/// The way of one leg: its length, and each stretch of a run it takes.
type Leg = (f64, Vec<(usize, f64, f64)>);

impl Ways {
    fn of(snapshot: &Snapshot) -> Self {
        let net = Network::of(snapshot);
        let runs: Vec<Derived> = net
            .runs
            .iter()
            .filter(|d| matches!(d.run.domain, Domain::Tray | Domain::Conduit))
            .cloned()
            .collect();
        let paths: Vec<Vec<P>> = runs.iter().map(Derived::world_path).collect();
        let mut out = Self {
            on: vec![Vec::new(); runs.len()],
            nodes: Vec::new(),
            runs,
            paths,
        };
        let index = |id: ObjectId| out.runs.iter().position(|d| d.id == id);
        let mut pairs: Vec<((usize, P), (usize, P))> = Vec::new();
        for (i, j) in &net.links {
            let (Some(a), Some(b)) = (net.ports.get(*i), net.ports.get(*j)) else {
                continue;
            };
            if let (Some(first), Some(second)) = (index(a.element), index(b.element)) {
                pairs.push(((first, a.point), (second, b.point)));
            }
        }
        for (i, main) in &net.tees {
            let Some(p) = net.ports.get(*i) else {
                continue;
            };
            if let (Some(first), Some(second)) = (index(p.element), index(*main)) {
                pairs.push(((first, p.point), (second, p.point)));
            }
        }
        for (a, b) in pairs {
            let first = out.node(a);
            let second = out.node(b);
            for (from, to) in [(first, second), (second, first)] {
                if let Some(node) = out.nodes.get_mut(from) {
                    node.joined.push(to);
                }
            }
        }
        out
    }

    fn node(&mut self, (run, p): (usize, P)) -> usize {
        let at = self.paths.get(run).map_or(0.0, |path| onto(path, p).0);
        self.nodes.push(Node {
            run,
            at,
            joined: Vec::new(),
        });
        let i = self.nodes.len() - 1;
        if let Some(on) = self.on.get_mut(run) {
            on.push(i);
        }
        i
    }

    /// The cheapest way from `a` to `b` for a cable of `service`.
    fn leg(&self, a: P, b: P, service: Service) -> Leg {
        let straight = manhattan(a, b);
        let usable: Vec<bool> = self
            .runs
            .iter()
            .map(|d| service.suits(d.system.as_ref().map(|s| s.class)))
            .collect();
        // Where the cable would come onto each run and leave it, and how far off that is.
        let ends: Vec<[(f64, f64); 2]> = self
            .paths
            .iter()
            .map(|path| [onto(path, a), onto(path, b)])
            .collect();
        let mut best = (straight * OUTSIDE, None);
        // The cost to each node and the node before it.
        let mut to: Vec<(u64, Option<usize>)> = vec![(u64::MAX, None); self.nodes.len()];
        let mut queue = BinaryHeap::new();
        for (r, [on, off]) in ends.iter().enumerate() {
            if usable.get(r) != Some(&true) {
                continue;
            }
            let through = (on.1 + off.1) * OUTSIDE + (on.0 - off.0).abs();
            if through < best.0 {
                best = (through, Some((r, None)));
            }
            for n in self.on.get(r).into_iter().flatten() {
                if let (Some(node), Some(slot)) = (self.nodes.get(*n), to.get_mut(*n)) {
                    let c = cost(on.1 * OUTSIDE + (node.at - on.0).abs());
                    *slot = (c, None);
                    queue.push(Reverse((c, *n)));
                }
            }
        }
        while let Some(Reverse((c, n))) = queue.pop() {
            let Some(node) = self.nodes.get(n) else {
                continue;
            };
            if to.get(n).is_none_or(|t| t.0 < c) || c >= cost(best.0) {
                continue;
            }
            if let Some([_, off]) = ends.get(node.run) {
                #[expect(clippy::cast_precision_loss, reason = "a length in a building")]
                let whole = c as f64 / 1.0e6 + (node.at - off.0).abs() + off.1 * OUTSIDE;
                if whole < best.0 {
                    best = (whole, Some((node.run, Some(n))));
                }
            }
            let along = self.on.get(node.run).into_iter().flatten().filter_map(|m| {
                let other = self.nodes.get(*m)?;
                Some((*m, c + cost((other.at - node.at).abs())))
            });
            let across = node.joined.iter().map(|m| (*m, c));
            for (m, next) in along.chain(across) {
                let run = self.nodes.get(m).map_or(usize::MAX, |o| o.run);
                if usable.get(run) != Some(&true) {
                    continue;
                }
                if let Some(slot) = to.get_mut(m).filter(|s| next < s.0) {
                    *slot = (next, Some(n));
                    queue.push(Reverse((next, m)));
                }
            }
        }
        let Some((last, mut at)) = best.1 else {
            return (straight, Vec::new());
        };
        // Back from the end over the nodes.
        let mut stretches = Vec::new();
        let mut leaves = ends.get(last).map_or(0.0, |e| e[1].0);
        let mut length = ends.get(last).map_or(0.0, |e| e[1].1);
        let mut on = last;
        while let Some(node) = at.and_then(|n| self.nodes.get(n)) {
            if node.run == on {
                stretches.push((on, node.at, leaves));
            }
            on = node.run;
            leaves = node.at;
            at = at.and_then(|n| to.get(n)).and_then(|t| t.1);
        }
        let first = ends.get(on).map_or((0.0, 0.0), |e| e[0]);
        stretches.push((on, first.0, leaves));
        length += first.1;
        length += stretches.iter().map(|s| (s.1 - s.2).abs()).sum::<f64>();
        (length, stretches)
    }
}

/// The cables of the project without their ways.
fn cables(snapshot: &Snapshot) -> Vec<Cable> {
    let names = circuit::board_names(snapshot);
    let mut out = Vec::new();
    for (c, totals) in circuit::every(snapshot) {
        if totals.path.len() < 2 {
            continue;
        }
        let five = totals.poles >= 3;
        let (d, count) = power_cable(c.wire, five);
        let cores = if five { 5 } else { 3 };
        let many = if count > 1 {
            format!("{count}×")
        } else {
            String::new()
        };
        #[expect(clippy::cast_precision_loss, reason = "ten at most")]
        let section = c.wire / count as f64;
        out.push(Cable {
            id: c.id,
            name: c.name.clone(),
            from: c
                .panel
                .and_then(|p| names.get(&p).cloned())
                .unwrap_or_default(),
            service: Service::Power,
            kind: format!("{many}{cores}×{} mm²", (section * 10.0).round() / 10.0),
            diameter: d / 1000.0,
            count,
            points: totals.path,
            length: 0.0,
            runs: Vec::new(),
        });
    }
    let storey = |d: &Device| {
        crate::spatial::get(snapshot, d.storey)
            .and_then(|s| {
                crate::types::text(&s.values, crate::types::storey::NAME).map(str::to_owned)
            })
            .unwrap_or_default()
    };
    let named = |d: &Device| {
        if d.name.is_empty() {
            storey(d)
        } else {
            d.name.clone()
        }
    };
    for (center, list) in low_voltage::leads(snapshot) {
        let from = named(&center);
        if center.kind == Kind::Panel {
            if list.is_empty() {
                continue;
            }
            let points = list.iter().map(|d| d.at).collect();
            out.push(Cable {
                id: center.id,
                name: from.clone(),
                from,
                service: Service::Alarm,
                kind: "2×1.5 mm²".to_owned(),
                diameter: 0.008,
                count: 1,
                points: low_voltage::loop_of(center.at, points),
                length: 0.0,
                runs: Vec::new(),
            });
            continue;
        }
        for (i, d) in list.iter().enumerate() {
            let coax = d.kind == Kind::Television;
            out.push(Cable {
                id: d.id,
                name: format!("{} {}", named(d), i + 1),
                from: from.clone(),
                service: Service::Data,
                kind: if coax { "RG6" } else { "4×2 Cat 6A" }.to_owned(),
                diameter: if coax { 0.007 } else { 0.0075 },
                count: 1,
                points: vec![center.at, d.at],
                length: 0.0,
                runs: Vec::new(),
            });
        }
    }
    out
}

/// A stretch of a run with a cable in it.
struct Lies {
    from: f64,
    to: f64,
    cable: usize,
}

/// The share `count` cables may fill of `run`.
fn allowed(run: &run::Run, count: usize) -> f64 {
    if run.domain == Domain::Conduit || run.shape == Shape::Round {
        match count {
            0 | 1 => 0.53,
            2 => 0.31,
            _ => 0.4,
        }
    } else {
        TRAY_FILL
    }
}

fn fill(d: &Derived, lies: &[Lies], cables: &[Cable]) -> Fill {
    // The most is where a stretch begins.
    let at = |s: f64| -> (f64, usize) {
        let mut seen = std::collections::BTreeSet::new();
        lies.iter()
            .filter(|l| l.from <= s && s < l.to && seen.insert(l.cable))
            .filter_map(|l| cables.get(l.cable))
            .fold((0.0, 0), |(area, n), c| {
                #[expect(clippy::cast_precision_loss, reason = "ten at most")]
                let each = std::f64::consts::PI * c.diameter.powi(2) / 4.0 * c.count as f64;
                (area + each, n + c.count)
            })
    };
    let (area, count) = lies
        .iter()
        .map(|l| at(l.from))
        .fold((0.0, 0), |a, b| if b.0 > a.0 { b } else { a });
    let limit = allowed(&d.run, count);
    let conduit = d.run.shape == Shape::Round;
    let (width, height) = d.run.clear();
    let wanted = area / limit / (1.0 - RESERVE);
    let fits = |size: &f64| {
        let has = if conduit {
            std::f64::consts::PI * size * size / 4.0
        } else {
            size * height
        };
        has >= wanted
    };
    let sizes: &[f64] = if conduit { &DIAMETERS } else { &WIDTHS };
    let services = |s: Service| {
        lies.iter()
            .any(|l| cables.get(l.cable).is_some_and(|c| c.service == s))
    };
    Fill {
        run: d.id,
        name: d.name.clone(),
        size: d.run.size_text(),
        cables: count,
        share: area / d.run.section_area().max(1.0e-9),
        allowed: limit,
        needed: sizes.iter().copied().find(fits),
        has: width,
        conduit,
        mixed: services(Service::Power) && services(Service::Data),
    }
}

/// The cables, their ways and how full the trays and conduits are.
#[must_use]
pub fn report(snapshot: &Snapshot) -> Report {
    let ways = Ways::of(snapshot);
    let mut cables = cables(snapshot);
    let mut lies: BTreeMap<usize, Vec<Lies>> = BTreeMap::new();
    for (i, cable) in cables.iter_mut().enumerate() {
        for (a, b) in cable.points.iter().zip(cable.points.iter().skip(1)) {
            let (length, stretches) = ways.leg(*a, *b, cable.service);
            cable.length += length * SPARE;
            for (run, from, to) in stretches {
                let (from, to) = (f64::min(from, to), f64::max(from, to));
                if to - from < LEAST {
                    continue;
                }
                lies.entry(run)
                    .or_default()
                    .push(Lies { from, to, cable: i });
                if let Some(d) = ways.runs.get(run)
                    && !cable.runs.contains(&d.id)
                {
                    cable.runs.push(d.id);
                }
            }
        }
    }
    let mut runs: Vec<Fill> = ways
        .runs
        .iter()
        .enumerate()
        .map(|(i, d)| fill(d, lies.get(&i).map_or(&[], Vec::as_slice), &cables))
        .collect();
    runs.sort_by(|a, b| (b.share / b.allowed).total_cmp(&(a.share / a.allowed)));
    cables.sort_by(|a, b| {
        (a.service, &a.from, &a.name, a.id).cmp(&(b.service, &b.from, &b.name, b.id))
    });
    Report { cables, runs }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_circuit_takes_cables_side_by_side() {
        assert_eq!(power_cable(2.5, false), (13.0, 1));
        assert_eq!(power_cable(3.0, true), (17.0, 1));
        // Two of 250 square millimeters each: the next larger is 300.
        assert_eq!(power_cable(500.0, true), (77.0, 2));
    }

    #[test]
    fn a_point_beside_a_bend_goes_to_the_nearer_leg() {
        let path = [[0.0, 0.0, 3.0], [10.0, 0.0, 3.0], [10.0, 5.0, 3.0]];
        let (at, off) = onto(&path, [9.0, 4.0, 2.0]);
        assert!((at - 14.0).abs() < 1e-9 && (off - 2.0).abs() < 1e-9);
    }
}
