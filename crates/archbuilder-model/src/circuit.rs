//! Electrical circuits: a panel, a slot, a breaker, a wire and the devices it feeds. The load,
//! current, length and voltage drop are derived from the devices where they stand. A circuit may
//! feed another panel: it then carries what that panel draws at the same time.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot, Value};

use crate::electric::{Class, Settings};
use crate::family::def::Category;
use crate::family::loaded::{self, Component};
use crate::protection::Curve;
use crate::types::{self, CIRCUIT, circuit as slot};
use crate::{mep_calc, selection, spatial};

/// The most slots of a panel.
pub const SLOTS: u32 = 84;
/// The breaker ratings allowed, in amperes.
pub const BREAKER_RANGE: (f64, f64) = (1.0, 6300.0);
/// The conductor cross sections allowed, in square millimeters.
pub const WIRE_RANGE: (f64, f64) = (0.5, 1000.0);

/// The authored circuit.
#[derive(Debug, Clone, PartialEq)]
pub struct Circuit {
    /// The record.
    pub id: ObjectId,
    /// The name.
    pub name: String,
    /// The panel component.
    pub panel: Option<ObjectId>,
    /// The first slot it takes in the panel.
    pub slot: u32,
    /// The breaker in amperes.
    pub breaker: f64,
    /// The conductor cross section in square millimeters.
    pub wire: f64,
    /// The device components.
    pub loads: Vec<ObjectId>,
    /// The curve of the breaker.
    pub curve: Curve,
    /// The current of its device for residual current in milliamperes; 0 without one.
    pub residual: f64,
}

impl Circuit {
    /// The record of `object`.
    #[must_use]
    pub fn of(object: &Object) -> Option<Self> {
        let v = &object.values;
        let number = |at: usize, default: f64| match v.get(at) {
            Some(Some(Value::F64(n))) => *n,
            _ => default,
        };
        Some(Self {
            id: object.id,
            name: types::text(v, slot::NAME)?.to_owned(),
            panel: match v.get(slot::PANEL) {
                Some(Some(Value::Reference(id))) => Some(*id),
                _ => None,
            },
            slot: match v.get(slot::SLOT) {
                Some(Some(Value::I64(n))) => u32::try_from(*n).unwrap_or(1),
                _ => 1,
            },
            breaker: number(slot::BREAKER, 16.0),
            wire: number(slot::WIRE, 2.5),
            loads: match v.get(slot::LOADS) {
                Some(Some(Value::List(items))) => items
                    .iter()
                    .filter_map(|item| match item {
                        Value::Record(fields) => match fields.first() {
                            Some(Some(Value::Reference(id))) => Some(*id),
                            _ => None,
                        },
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            },
            curve: types::text(v, slot::CURVE)
                .and_then(Curve::parse)
                .unwrap_or_default(),
            residual: number(slot::RESIDUAL, 0.0),
        })
    }

    /// The record's values, in field order.
    #[must_use]
    pub fn values(&self) -> Vec<Option<Value>> {
        vec![
            Some(Value::String(self.name.clone())),
            self.panel.map(Value::Reference),
            Some(Value::I64(i64::from(self.slot))),
            Some(Value::F64(self.breaker)),
            Some(Value::F64(self.wire)),
            selection::members_value(&self.loads),
            (self.curve != Curve::default()).then(|| Value::String(self.curve.name().to_owned())),
            (self.residual > 0.0).then_some(Value::F64(self.residual)),
        ]
    }
}

/// What follows from a circuit and its devices.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Totals {
    /// The connected load in volt-amperes, with that of the panels it feeds.
    pub va: f64,
    /// The load drawn at the same time, in volt-amperes.
    pub demand: f64,
    /// The phase it is on, or all three.
    pub phase: &'static str,
    /// The panels it feeds.
    pub feeds: Vec<ObjectId>,
    /// The highest voltage of the devices.
    pub volts: f64,
    /// The most poles of the devices.
    pub poles: u32,
    /// The current in amperes: of the devices all at work, and of the panels at their demand.
    pub amperes: f64,
    /// The length of the run from the panel through the devices, along the axes.
    pub length: f64,
    /// The voltage drop as a part of the voltage, in percent.
    pub drop_percent: f64,
    /// The devices that still exist.
    pub devices: usize,
    /// The points from the panel through the devices, each the nearest to the one before.
    pub path: Vec<[f64; 3]>,
}

/// Where a device or panel stands, with its evaluated numbers and its category.
pub(crate) struct Placed {
    pub(crate) point: [f64; 3],
    numbers: BTreeMap<String, f64>,
    pub(crate) category: Category,
}

pub(crate) fn placed(snapshot: &Snapshot, id: ObjectId) -> Option<Placed> {
    let object =
        spatial::get(snapshot, id).filter(|_| !crate::phase::is_demolished(snapshot, id))?;
    let component = Component::of(&object)?;
    let (connectors, numbers) = loaded::connectors(snapshot, &component);
    let level = component
        .storey
        .and_then(|s| spatial::get(snapshot, s))
        .map_or(0.0, |s| spatial::storey_elevation(snapshot, &s));
    let point = connectors.iter().find(|c| c.domain == "cable").map_or_else(
        || {
            [
                component.origin[0],
                component.origin[1],
                level + loaded::height_above_storey(snapshot, &component),
            ]
        },
        |c| c.point,
    );
    Some(Placed {
        point,
        numbers,
        category: loaded::resolve(snapshot, &component)
            .map(|r| r.definition.header.category)
            .unwrap_or_default(),
    })
}

/// The voltage of one phase where no device names one.
const VOLTS: f64 = 230.0;

/// What a panel draws.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Board {
    /// The panel.
    pub id: Option<ObjectId>,
    /// Its name on the drawings.
    pub name: String,
    /// The circuit that feeds it, when another panel does.
    pub fed_by: Option<ObjectId>,
    /// Whether it has three phases.
    pub three: bool,
    /// The connected load of each [`Class`] in volt-amperes, with that of the panels it feeds.
    pub connected: [f64; 4],
    /// The load drawn at the same time, in volt-amperes.
    pub demand: f64,
    /// The demand on L1, L2 and L3; all on the first with one phase.
    pub phases: [f64; 3],
    /// The voltage of a phase.
    pub volts: f64,
    /// The current of the phase that carries the most, in amperes.
    pub amperes: f64,
    /// The smallest standard main breaker for the demand and the reserve.
    pub main: Option<f64>,
    /// How many circuits it has.
    pub circuits: usize,
}

impl Board {
    /// The whole connected load in volt-amperes.
    #[must_use]
    pub fn va(&self) -> f64 {
        self.connected.iter().sum()
    }

    /// How far the phases are from the mean, as a share of it; 0 with one phase.
    #[must_use]
    pub fn uneven(&self) -> f64 {
        let mean = self.demand / 3.0;
        if !self.three || mean <= 0.0 {
            return 0.0;
        }
        self.phases
            .iter()
            .fold(0.0, |most: f64, p| most.max((p - mean).abs()))
            / mean
    }
}

/// The panels and circuits of a model, each panel worked out once.
struct Net<'a> {
    snapshot: &'a Snapshot,
    settings: Settings,
    by_panel: BTreeMap<ObjectId, Vec<Circuit>>,
    /// The panels done; empty for one being worked out, so a ring of panels ends.
    done: BTreeMap<ObjectId, Board>,
}

impl<'a> Net<'a> {
    fn new(snapshot: &'a Snapshot) -> Self {
        let mut by_panel: BTreeMap<ObjectId, Vec<Circuit>> = BTreeMap::new();
        for c in all(snapshot) {
            if let Some(panel) = c.panel {
                by_panel.entry(panel).or_default().push(c);
            }
        }
        Self {
            snapshot,
            settings: Settings::of(snapshot),
            by_panel,
            done: BTreeMap::new(),
        }
    }

    /// What the panel `id` draws.
    // shortcut: panels in a row are followed by recursion; `circuit.create` refuses rings, and
    // `feeds_back` bounds their number at MOST_DEEP.
    fn board(&mut self, id: ObjectId, deep: usize) -> Board {
        if let Some(done) = self.done.get(&id) {
            return done.clone();
        }
        let mut out = Board {
            id: Some(id),
            three: self.settings.three_phase(id),
            ..Board::default()
        };
        self.done.insert(id, out.clone());
        if deep > MOST_DEEP {
            return out;
        }
        let circuits = self.by_panel.get(&id).cloned().unwrap_or_default();
        out.circuits = circuits.len();
        for c in &circuits {
            let (t, sums) = self.sums(c, deep + 1);
            for (total, part) in out.connected.iter_mut().zip(sums.connected) {
                *total += part;
            }
            out.demand += t.demand;
            for (total, part) in out.phases.iter_mut().zip(sums.phases) {
                *total += part;
            }
            let volts = if t.poles >= 3 {
                t.volts / 3.0_f64.sqrt()
            } else {
                t.volts
            };
            out.volts = out.volts.max(volts);
        }
        if out.volts <= 0.0 {
            out.volts = VOLTS;
        }
        if !out.three {
            out.phases = [out.demand, 0.0, 0.0];
        }
        out.amperes = out.phases.iter().fold(0.0, |a: f64, b| a.max(*b)) / out.volts;
        out.main = mep_calc::breaker_for(out.amperes * (1.0 + self.settings.reserve));
        self.done.insert(id, out.clone());
        out
    }

    /// The totals of `circuit` without its run, and its part of what its panel draws.
    fn sums(&mut self, circuit: &Circuit, deep: usize) -> (Totals, Sums) {
        let mut out = Totals {
            poles: 1,
            ..Totals::default()
        };
        let mut sums = Sums::default();
        // The demand on L1, L2 and L3 of what has three phases, and of the rest.
        let (mut whole, mut single) = (sums.phases, 0.0);
        let (mut va, mut fed) = (0.0, 0.0);
        let shares = self.settings.shares();
        for id in &circuit.loads {
            let Some(at) = placed(self.snapshot, *id) else {
                continue;
            };
            out.devices += 1;
            if self.by_panel.contains_key(id) && Some(*id) != circuit.panel {
                let board = self.board(*id, deep);
                for (total, part) in sums.connected.iter_mut().zip(board.connected) {
                    *total += part;
                }
                out.demand += board.demand;
                fed += board.amperes;
                if board.three {
                    out.poles = 3;
                    out.volts = out.volts.max(board.volts * 3.0_f64.sqrt());
                    for (total, part) in whole.iter_mut().zip(board.phases) {
                        *total += part;
                    }
                } else {
                    out.volts = out.volts.max(board.volts);
                    single += board.demand;
                }
                out.feeds.push(*id);
                continue;
            }
            let get = |key: &str| at.numbers.get(key).copied().unwrap_or(0.0);
            let load = get("apparent_load").max(0.0);
            let class = Class::of(at.category).index();
            if let Some(total) = sums.connected.get_mut(class) {
                *total += load;
            }
            let drawn = load * shares.get(class).copied().unwrap_or(1.0);
            va += load;
            out.demand += drawn;
            out.volts = out.volts.max(get("voltage"));
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "poles are one to three"
            )]
            let poles = get("poles").clamp(1.0, 3.0) as u32;
            out.poles = out.poles.max(poles);
            if poles >= 3 {
                for total in &mut whole {
                    *total += drawn / 3.0;
                }
            } else {
                single += drawn;
            }
        }
        out.va = sums.connected.iter().sum();
        out.amperes = mep_calc::current(va, out.volts, out.poles) + fed;
        out.phase = if circuit.panel.is_some_and(|p| !self.settings.three_phase(p)) {
            "L1"
        } else {
            phase(circuit.slot, out.poles)
        };
        sums.phases = whole;
        match out.phase {
            "L1" => sums.phases[0] += single,
            "L2" => sums.phases[1] += single,
            "L3" => sums.phases[2] += single,
            _ => sums.phases = sums.phases.map(|p| p + single / 3.0),
        }
        (out, sums)
    }

    /// The totals of `circuit`.
    fn totals(&mut self, circuit: &Circuit) -> Totals {
        let (mut out, _) = self.sums(circuit, 0);
        let Some(panel) = circuit.panel.and_then(|id| placed(self.snapshot, id)) else {
            return out;
        };
        let mut open: Vec<[f64; 3]> = circuit
            .loads
            .iter()
            .filter_map(|id| placed(self.snapshot, *id).map(|p| p.point))
            .collect();
        let mut at = panel.point;
        out.path.push(at);
        let manhattan = |a: [f64; 3], b: [f64; 3]| {
            (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs()
        };
        while let Some(next) = (0..open.len()).min_by(|a, b| {
            let d = |i: &usize| open.get(*i).map_or(f64::INFINITY, |p| manhattan(at, *p));
            d(a).total_cmp(&d(b))
        }) {
            let p = open.swap_remove(next);
            out.length += manhattan(at, p);
            out.path.push(p);
            at = p;
        }
        if out.volts > 0.0 {
            out.drop_percent = 100.0
                * mep_calc::voltage_drop(out.amperes, out.length, circuit.wire, out.poles)
                / out.volts;
        }
        out
    }
}

/// The most panels in a row, each fed by the one before.
const MOST_DEEP: usize = 16;

/// What a circuit adds to its panel.
#[derive(Debug, Clone, Copy, Default)]
struct Sums {
    connected: [f64; 4],
    phases: [f64; 3],
}

/// The totals of `circuit`.
#[must_use]
pub fn totals(snapshot: &Snapshot, circuit: &Circuit) -> Totals {
    Net::new(snapshot).totals(circuit)
}

/// The totals of the circuit `id` of the document: those of all circuits are worked out once for
/// the snapshot, for a table that asks for each of them in each of its cells.
pub(crate) fn listed(snapshot: &Snapshot, id: ObjectId) -> Option<Totals> {
    crate::made::Made::of(snapshot)
        .circuits
        .get_or_init(|| {
            every(snapshot)
                .into_iter()
                .map(|(c, t)| (c.id, t))
                .collect()
        })
        .get(&id)
        .cloned()
}

/// Every circuit with its totals, by panel and slot.
#[must_use]
pub fn every(snapshot: &Snapshot) -> Vec<(Circuit, Totals)> {
    let mut net = Net::new(snapshot);
    all(snapshot)
        .into_iter()
        .map(|c| {
            let totals = net.totals(&c);
            (c, totals)
        })
        .collect()
}

/// Every panel with circuits and what it draws: those no other panel feeds first, by name.
#[must_use]
pub fn boards(snapshot: &Snapshot) -> Vec<Board> {
    let mut net = Net::new(snapshot);
    let names = board_names(snapshot);
    let feeders: BTreeMap<ObjectId, ObjectId> = net
        .by_panel
        .values()
        .flatten()
        .flat_map(|c| c.loads.iter().map(|l| (*l, c.id)))
        .collect();
    let ids: Vec<ObjectId> = net.by_panel.keys().copied().collect();
    let mut out: Vec<Board> = ids
        .into_iter()
        .map(|id| Board {
            name: names.get(&id).cloned().unwrap_or_default(),
            fed_by: feeders.get(&id).copied(),
            ..net.board(id, 0)
        })
        .collect();
    out.sort_by(|a, b| {
        (a.fed_by.is_some(), &a.name, a.id).cmp(&(b.fed_by.is_some(), &b.name, b.id))
    });
    out
}

/// Whether feeding `loads` from `panel` would close a ring of panels, or make a row of more than
/// a person can follow.
#[must_use]
pub fn feeds_back(snapshot: &Snapshot, panel: ObjectId, loads: &[ObjectId]) -> bool {
    let mut fed: BTreeMap<ObjectId, Vec<ObjectId>> = BTreeMap::new();
    for c in all(snapshot) {
        if let Some(from) = c.panel {
            fed.entry(from).or_default().extend(c.loads);
        }
    }
    let mut seen = BTreeSet::new();
    let mut now: Vec<ObjectId> = loads.to_vec();
    for _ in 0..MOST_DEEP / 2 {
        now = now
            .into_iter()
            .filter(|id| seen.insert(*id))
            .filter_map(|id| fed.get(&id))
            .flatten()
            .copied()
            .collect();
        if seen.contains(&panel) {
            return true;
        }
        if now.is_empty() {
            return false;
        }
    }
    true
}

/// The slots that spread the circuits of the three-phase panel `id` over its phases: those with
/// the largest demand first, each on the phase that has the least yet. Only the circuits that
/// move are given; none when the panel has one phase or no room.
#[must_use]
pub fn balanced(snapshot: &Snapshot, id: ObjectId) -> Vec<(ObjectId, u32)> {
    let mut net = Net::new(snapshot);
    if !net.settings.three_phase(id) {
        return Vec::new();
    }
    let circuits = net.by_panel.get(&id).cloned().unwrap_or_default();
    let mut loads = [0.0; 3];
    let mut used = BTreeSet::new();
    let mut free = Vec::new();
    for c in &circuits {
        let (t, sums) = net.sums(c, 0);
        if t.poles == 1 {
            free.push((t.demand, c.id, c.slot));
        } else {
            // What takes more slots than one stays.
            used.extend((0..t.poles).map(|k| c.slot + 2 * k));
            for (total, part) in loads.iter_mut().zip(sums.phases) {
                *total += part;
            }
        }
    }
    free.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.2.cmp(&b.2)));
    let mut out = Vec::new();
    for (demand, circuit, slot) in free {
        let of = |s: u32| usize::try_from((s.saturating_sub(1) / 2) % 3).unwrap_or(0);
        let load = |s: u32| loads.get(of(s)).copied().unwrap_or(0.0);
        // The first free slot of the phase with the least; its own slot when that is as good.
        let Some(best) = (1..=SLOTS).filter(|s| !used.contains(s)).min_by(|a, b| {
            load(*a)
                .total_cmp(&load(*b))
                .then((*b == slot).cmp(&(*a == slot)))
                .then(a.cmp(b))
        }) else {
            return Vec::new();
        };
        used.insert(best);
        if let Some(total) = loads.get_mut(of(best)) {
            *total += demand;
        }
        if best != slot {
            out.push((circuit, best));
        }
    }
    // Nothing moves when the panel is as even as before.
    let most = |v: [f64; 3]| v.iter().fold(0.0, |a: f64, b| a.max(*b));
    if most(loads) >= most(net.board(id, 0).phases) - 0.5 {
        return Vec::new();
    }
    out
}

/// Every circuit, by panel and slot.
#[must_use]
pub fn all(snapshot: &Snapshot) -> Vec<Circuit> {
    let mut found: Vec<Circuit> = spatial::objects(snapshot, CIRCUIT)
        .iter()
        .filter_map(|o| Circuit::of(o))
        .collect();
    found.sort_by_key(|c| (c.panel, c.slot, c.id));
    found
}

/// The name of each board on the drawings: its own, else `P` and its number by storey.
#[must_use]
pub fn board_names(snapshot: &Snapshot) -> BTreeMap<ObjectId, String> {
    let mut boards: Vec<(f64, ObjectId, String)> = all(snapshot)
        .iter()
        .filter_map(|c| c.panel)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter_map(|id| {
            let component = Component::of(&*spatial::get(snapshot, id)?)?;
            let z = component
                .storey
                .and_then(|s| spatial::get(snapshot, s))
                .map_or(0.0, |s| spatial::storey_elevation(snapshot, &s));
            Some((z, id, component.name))
        })
        .collect();
    boards.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    (1..)
        .zip(boards)
        .map(|(n, (_, id, name))| {
            let name = if name.trim().is_empty() {
                format!("P{n}")
            } else {
                name
            };
            (id, name)
        })
        .collect()
}

/// The phase of `slot` in a three-phase panel: the rows of a two-column panel take L1, L2 and L3
/// in turn.
#[must_use]
pub fn phase(slot: u32, poles: u32) -> &'static str {
    if poles >= 3 {
        return "L1 L2 L3";
    }
    match (slot.saturating_sub(1) / 2) % 3 {
        0 => "L1",
        1 => "L2",
        _ => "L3",
    }
}

/// The width of one circuit and the height of one panel of a single-line diagram, in millimeters.
const FEEDER: f64 = 30.0;
const BOARD: f64 = 60.0;

/// The single-line diagram of every panel with circuits, in millimeters from its top left corner
/// with y up, so everything lies at y 0 or below.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Diagram {
    /// Straight lines.
    pub lines: Vec<[[f64; 2]; 2]>,
    /// Texts by their left middle point.
    pub texts: Vec<([f64; 2], String)>,
    /// The width taken.
    pub width: f64,
    /// The height taken.
    pub height: f64,
}

/// The diagram: per panel a busbar, per circuit in slot order a breaker, the conductor and its
/// load. A panel that another feeds hangs below it, on a line from the load of its circuit.
#[must_use]
pub fn diagram(snapshot: &Snapshot) -> Diagram {
    let mut net = Net::new(snapshot);
    let boards = boards(snapshot);
    let mut drawing = Drawing {
        out: Diagram::default(),
        top: 0.0,
        left: boards,
    };
    // Those another feeds come with it; what is left after them is a ring, and starts anywhere.
    while let Some(first) = drawing
        .left
        .iter()
        .find(|b| b.fed_by.is_none())
        .or_else(|| drawing.left.first())
        .and_then(|b| b.id)
    {
        drawing.board(&mut net, first, 0.0, None);
    }
    drawing.out.height = -drawing.top;
    drawing.out
}

struct Drawing {
    out: Diagram,
    /// The top of the next panel.
    top: f64,
    /// The panels not drawn yet.
    left: Vec<Board>,
}

impl Drawing {
    /// Draws the panel `id` from `x0` on, and below it those it feeds. `from` is where the line
    /// that feeds it begins.
    fn board(&mut self, net: &mut Net<'_>, id: ObjectId, x0: f64, from: Option<[f64; 2]>) {
        let Some(at) = self.left.iter().position(|b| b.id == Some(id)) else {
            return;
        };
        let board = self.left.remove(at);
        let circuits = net.by_panel.get(&id).cloned().unwrap_or_default();
        let totals: Vec<Totals> = circuits.iter().map(|c| net.totals(c)).collect();
        let main = board
            .main
            .map_or_else(String::new, |a| format!("  {a:.0} A"));
        let phases = if board.three { "3~" } else { "1~" };
        self.out.texts.push((
            [x0 + 2.0, self.top - 4.0],
            format!(
                "{}  {:.0} VA > {:.0} VA  {phases}{main}",
                board.name,
                board.va(),
                board.demand
            ),
        ));
        let bus = self.top - 12.0;
        if let Some(from) = from {
            self.out.lines.push([from, [x0, bus]]);
        }
        let mut x = x0 + 15.0;
        let last = u32::try_from(circuits.len().saturating_sub(1)).unwrap_or(u32::MAX);
        let end = x + FEEDER * f64::from(last);
        self.out.lines.push([[x0, bus], [end + 5.0, bus]]);
        let mut fed = Vec::new();
        for (c, t) in circuits.iter().zip(&totals) {
            self.feeder([x, bus], c, t);
            fed.extend(t.feeds.iter().map(|b| (x, *b)));
            x += FEEDER;
        }
        self.out.width = self.out.width.max(end + FEEDER);
        self.top -= BOARD;
        // From the right to the left, so that no line crosses a panel already drawn.
        for (x, sub) in fed.into_iter().rev() {
            let corner = [x - 5.0, bus - 23.0];
            if self.left.iter().any(|b| b.id == Some(sub)) {
                self.out.lines.push([[x - 3.0, bus - 23.0], corner]);
                self.board(net, sub, corner[0], Some(corner));
            }
        }
    }

    /// One circuit at `at` on the busbar.
    fn feeder(&mut self, [x, bus]: [f64; 2], c: &Circuit, t: &Totals) {
        let out = &mut self.out;
        // The conductor, broken by the breaker: a gap with a slanted blade.
        out.lines.push([[x, bus], [x, bus - 6.0]]);
        out.lines.push([[x - 3.0, bus - 7.0], [x, bus - 12.0]]);
        out.lines.push([[x, bus - 12.0], [x, bus - 20.0]]);
        // The load.
        let corners = [
            [x - 3.0, bus - 20.0],
            [x + 3.0, bus - 20.0],
            [x + 3.0, bus - 26.0],
            [x - 3.0, bus - 26.0],
        ];
        for k in 0..4 {
            if let (Some(&a), Some(&b)) = (corners.get(k), corners.get((k + 1) % 4)) {
                out.lines.push([a, b]);
            }
        }
        for (k, text) in [
            c.name.clone(),
            format!("{}{} A  {}", c.curve.name(), c.breaker, t.phase),
            if c.residual > 0.0 {
                format!("{} mm2  {} mA", c.wire, c.residual)
            } else {
                format!("{} mm2", c.wire)
            },
            format!("{:.0} VA", t.va),
        ]
        .into_iter()
        .enumerate()
        {
            let row = f64::from(u32::try_from(k).unwrap_or(0));
            out.texts.push(([x - 3.0, bus - 30.0 - row * 4.0], text));
        }
    }
}
