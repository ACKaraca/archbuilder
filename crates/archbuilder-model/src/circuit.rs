//! Electrical circuits: a panel, a slot, a breaker, a wire and the devices it feeds. The load,
//! current, length and voltage drop are derived from the devices where they stand.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot, Value};

use crate::family::loaded::{self, Component};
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
        ]
    }
}

/// What follows from a circuit and its devices.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Totals {
    /// The connected load in volt-amperes.
    pub va: f64,
    /// The highest voltage of the devices.
    pub volts: f64,
    /// The most poles of the devices.
    pub poles: u32,
    /// The current in amperes.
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

/// Where a device or panel stands, with its evaluated numbers.
fn placed(
    snapshot: &Snapshot,
    id: ObjectId,
) -> Option<([f64; 3], std::collections::BTreeMap<String, f64>)> {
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
                level + component.offset,
            ]
        },
        |c| c.point,
    );
    Some((point, numbers))
}

/// The totals of `circuit`.
#[must_use]
pub fn totals(snapshot: &Snapshot, circuit: &Circuit) -> Totals {
    let mut out = Totals {
        poles: 1,
        ..Totals::default()
    };
    let mut open = Vec::new();
    for id in &circuit.loads {
        if let Some((point, numbers)) = placed(snapshot, *id) {
            let get = |key: &str| numbers.get(key).copied().unwrap_or(0.0);
            out.va += get("apparent_load").max(0.0);
            out.volts = out.volts.max(get("voltage"));
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "poles are one to three"
            )]
            let poles = get("poles").clamp(1.0, 3.0) as u32;
            out.poles = out.poles.max(poles);
            out.devices += 1;
            open.push(point);
        }
    }
    out.amperes = mep_calc::current(out.va, out.volts, out.poles);
    if let Some((mut at, _)) = circuit.panel.and_then(|id| placed(snapshot, id)) {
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
    }
    if out.volts > 0.0 {
        out.drop_percent = 100.0
            * mep_calc::voltage_drop(out.amperes, out.length, circuit.wire, out.poles)
            / out.volts;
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

/// The diagram: per panel a busbar fed from the left, per circuit in slot order a breaker, the
/// conductor and its load.
#[must_use]
pub fn diagram(snapshot: &Snapshot) -> Diagram {
    let mut panels: Vec<(ObjectId, Vec<Circuit>)> = Vec::new();
    for c in all(snapshot) {
        let Some(panel) = c.panel else {
            continue;
        };
        match panels.last_mut() {
            Some((id, list)) if *id == panel => list.push(c),
            _ => panels.push((panel, vec![c])),
        }
    }
    let mut out = Diagram::default();
    let names = board_names(snapshot);
    let mut top = 0.0;
    for (panel, circuits) in panels {
        let name = names.get(&panel).cloned().unwrap_or_default();
        let totals: Vec<Totals> = circuits.iter().map(|c| totals(snapshot, c)).collect();
        let sum: f64 = totals.iter().map(|t| t.va).sum();
        out.texts
            .push(([0.0, top - 4.0], format!("{name}  {sum:.0} VA")));
        let bus = top - 12.0;
        let mut x = 15.0;
        let end = x + FEEDER
            * f64::from(u32::try_from(circuits.len().saturating_sub(1)).unwrap_or(u32::MAX));
        out.lines.push([[0.0, bus], [end + 5.0, bus]]);
        for (c, t) in circuits.iter().zip(&totals) {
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
                format!("{} A  {}", c.breaker, phase(c.slot, t.poles)),
                format!("{} mm2", c.wire),
                format!("{:.0} VA", t.va),
            ]
            .into_iter()
            .enumerate()
            {
                let row = f64::from(u32::try_from(k).unwrap_or(0));
                out.texts.push(([x - 3.0, bus - 30.0 - row * 4.0], text));
            }
            x += FEEDER;
        }
        out.width = out.width.max(end + FEEDER);
        top -= BOARD;
    }
    out.height = -top;
    out
}
