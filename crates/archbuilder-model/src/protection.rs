//! Whether the breakers of the panels protect their circuits: the current of a short circuit at
//! every panel and at the end of every circuit, from the transformer through the service cable;
//! whether a breaker opens on it before the conductor is harmed; which breaker of two in a row
//! opens first; and where a circuit needs protection against residual current. All of it is
//! derived from the circuits.
//!
//! The currents follow IEC 60909-0 with copper conductors, no part of the network before the
//! transformer and no motors; the disconnection follows IEC 60364-4-41, the drop of the voltage
//! IEC 60364-5-52, and the energy a small breaker lets through class 3 of EN 60898-1.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_doc::Snapshot;
use serde::{Deserialize, Serialize};

use crate::circuit::{self, Board, Circuit, Totals};
use crate::electric::{self, Class, Settings};
use crate::mep_calc::{self, COPPER};
use crate::{floor::inside, names};

/// The factors of the voltage for the largest and the smallest current (IEC 60909-0, table 1).
const MOST: f64 = 1.1;
const LEAST: f64 = 0.95;
/// What a conductor at 70 degrees resists more than at 20.
const HOT: f64 = 1.2;
/// The reactance of a meter of cable, in ohms.
const REACTANCE: f64 = 0.08e-3;
/// The energy copper with PVC insulation bears, as amperes, seconds and square millimeters.
const BEARS: f64 = 115.0;
/// The current of an ordinary residual current device for people, in milliamperes.
pub const PEOPLE: f64 = 30.0;
/// The sockets up to this breaker need it, in amperes.
const SOCKETS: f64 = 32.0;
/// The voltage a body may touch, in volts.
const TOUCH: f64 = 50.0;
/// The current of a breaker over that of the one behind it from which the first stays closed.
const APART: f64 = 1.6;
/// The largest drop of the voltage from the service to the end, in percent: lamps and the rest.
const DROPS: (f64, f64) = (3.0, 5.0);
/// The breaking capacities breakers are sold with, in kiloamperes.
const BREAKING: [f64; 8] = [6.0, 10.0, 15.0, 25.0, 36.0, 50.0, 70.0, 100.0];
/// The residual currents allowed, in milliamperes.
pub const RESIDUAL_RANGE: (f64, f64) = (0.0, 1000.0);

/// The curve of a breaker: how many times its current opens it at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Curve {
    /// 3 to 5 times.
    B,
    /// 5 to 10 times.
    #[default]
    C,
    /// 10 to 20 times.
    D,
}

impl Curve {
    /// Every curve.
    pub const ALL: [Self; 3] = [Self::B, Self::C, Self::D];

    /// Its letter.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::B => "B",
            Self::C => "C",
            Self::D => "D",
        }
    }

    /// The curve called `text`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|c| c.name().eq_ignore_ascii_case(text.trim()))
    }

    /// The multiples between which it opens at once.
    const fn opens(self) -> (f64, f64) {
        match self {
            Self::B => (3.0, 5.0),
            Self::C => (5.0, 10.0),
            Self::D => (10.0, 20.0),
        }
    }
}

/// What the building is fed by.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Supply {
    /// The power of the transformer in kVA.
    pub transformer: f64,
    /// Its short circuit voltage in percent.
    pub impedance: f64,
    /// The length of the cable from it to the main panel, in meters.
    pub length: f64,
    /// The cross section of that cable in square millimeters.
    pub wire: f64,
    /// Whether the building has an earth of its own (TT) instead of that of the network (TN).
    pub own_earth: bool,
    /// The resistance of that earth, in ohms.
    pub earth: f64,
}

impl Default for Supply {
    fn default() -> Self {
        Self {
            transformer: 630.0,
            impedance: 4.0,
            length: 50.0,
            wire: 25.0,
            own_earth: false,
            earth: 10.0,
        }
    }
}

impl Supply {
    /// The range of each number, in the order of the fields.
    pub const RANGES: [(f64, f64); 5] = [
        (10.0, 5000.0),
        (1.0, 20.0),
        (0.0, 5000.0),
        (1.5, 1000.0),
        (0.1, 2000.0),
    ];

    /// Whether every number is in range.
    #[must_use]
    pub fn valid(&self) -> bool {
        [
            self.transformer,
            self.impedance,
            self.length,
            self.wire,
            self.earth,
        ]
        .iter()
        .zip(Self::RANGES)
        .all(|(v, (low, high))| (low..=high).contains(v))
    }

    /// Whether it is what a project without one has.
    #[must_use]
    pub fn is_usual(&self) -> bool {
        *self == Self::default()
    }
}

/// A resistance and a reactance, in ohms.
#[derive(Debug, Clone, Copy, Default)]
struct Path {
    r: f64,
    x: f64,
}

impl Path {
    /// A conductor of copper of `area` square millimeters.
    fn cable(length: f64, area: f64) -> Self {
        Self {
            r: COPPER * length / area.max(0.1),
            x: REACTANCE * length,
        }
    }

    fn and(self, other: Self) -> Self {
        Self {
            r: self.r + other.r,
            x: self.x + other.x,
        }
    }

    fn size(self) -> f64 {
        self.r.hypot(self.x)
    }
}

/// The way to a panel: the transformer, and the phase and protective conductors.
#[derive(Debug, Clone, Copy, Default)]
struct Way {
    source: Path,
    phase: Path,
    back: Path,
}

/// The protective conductor that goes with a phase conductor of `area` (IEC 60364-5-54).
fn protective(area: f64) -> f64 {
    if area <= 16.0 {
        area
    } else if area <= 35.0 {
        16.0
    } else {
        area / 2.0
    }
}

impl Way {
    fn of(supply: &Supply) -> Self {
        let z = supply.impedance / 100.0 * 400.0 * 400.0 / (supply.transformer * 1000.0);
        let source = Path {
            r: 0.3 * z,
            x: 0.954 * z,
        };
        Self {
            source,
            ..Self::default()
        }
        .further(supply.length, supply.wire)
    }

    fn further(self, length: f64, area: f64) -> Self {
        Self {
            source: self.source,
            phase: self.phase.and(Path::cable(length, area)),
            back: self.back.and(Path::cable(length, protective(area))),
        }
    }

    /// The largest current of a short circuit: of three phases, or of a phase and the neutral.
    fn most(self, volts: f64, three: bool) -> f64 {
        let there = self.source.and(self.phase);
        let whole = if three { there } else { there.and(self.phase) };
        MOST * volts / whole.size().max(1.0e-6)
    }

    /// The smallest: of a phase and the protective conductor, both warm.
    fn least(self, volts: f64) -> f64 {
        let cables = self.phase.and(self.back);
        let warm = Path {
            r: HOT * cables.r,
            x: cables.x,
        };
        LEAST * volts / self.source.and(warm).size().max(1.0e-6)
    }
}

/// What is wrong with a circuit or a panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Finding {
    /// The load is more than the breaker lets pass.
    Overload,
    /// The conductor carries less than the breaker lets pass.
    Conductor,
    /// The breaker does not open at once on a short circuit at the end.
    Disconnection,
    /// The breaker lets more energy pass than the conductor bears.
    Energy,
    /// The circuit needs protection against residual current.
    Residual,
    /// The breaker in front opens together with this one.
    Selectivity,
    /// The device for residual current in front opens together with this one.
    ResidualSelectivity,
    /// The voltage drops too far.
    Drop,
    /// The cable that feeds the building carries less than the main breaker lets pass.
    Service,
    /// No standard main breaker carries the demand.
    Main,
}

impl Finding {
    /// Its name in command results.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Overload => "overload",
            Self::Conductor => "conductor",
            Self::Disconnection => "disconnection",
            Self::Energy => "energy",
            Self::Residual => "residual",
            Self::Selectivity => "selectivity",
            Self::ResidualSelectivity => "residual_selectivity",
            Self::Drop => "drop",
            Self::Service => "service",
            Self::Main => "main",
        }
    }
}

/// The protection of a panel.
#[derive(Debug, Clone, PartialEq)]
pub struct Panel {
    /// The panel.
    pub id: ObjectId,
    /// Its name.
    pub name: String,
    /// The breaker in front of it, in amperes: that of the circuit that feeds it, or its main one.
    pub front: Option<f64>,
    /// The largest current of a short circuit at it, in amperes.
    pub most: f64,
    /// The breaking capacity its breakers need, in kiloamperes; `None` above 100.
    pub breaking: Option<f64>,
    /// The drop of the voltage up to it, in percent.
    pub drop: f64,
    /// The cross section that the service cable needs for the main breaker of the main panel.
    pub service: Option<f64>,
    /// What is wrong.
    pub findings: Vec<Finding>,
}

/// The protection of a circuit.
#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    /// The circuit.
    pub id: ObjectId,
    /// Its name.
    pub name: String,
    /// The panel it is in.
    pub panel: ObjectId,
    /// Its breaker as written: `C16`.
    pub breaker: String,
    /// Its residual current device in milliamperes; 0 without one.
    pub residual: f64,
    /// The smallest current of a short circuit at its end, in amperes.
    pub least: f64,
    /// The current that surely opens its breaker at once, in amperes.
    pub opens: f64,
    /// The drop of the voltage from the service to its end, in percent.
    pub drop: f64,
    /// Up to which current the breaker in front stays closed, in amperes; `None` for all of them.
    pub selective: Option<f64>,
    /// The cross section that would pass every check of the conductor.
    pub wire: Option<f64>,
    /// What is wrong.
    pub findings: Vec<Finding>,
}

/// The protection of every panel and circuit.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Protection {
    /// The panels, those no other panel feeds first.
    pub panels: Vec<Panel>,
    /// The circuits by panel and slot.
    pub circuits: Vec<Check>,
}

/// The energy a breaker of `amperes` lets pass on a short circuit of `current`, in A2s: class 3 up
/// to 32 A, half a wave above.
fn let_through(curve: Curve, amperes: f64, current: f64) -> f64 {
    let wave = current * current * 0.01;
    if amperes > 32.0 {
        return wave;
    }
    let small = amperes <= 16.0;
    let limited = match (curve, current <= 6000.0, small) {
        (Curve::B, true, true) => 35_000.0,
        (Curve::B, true, false) => 45_000.0,
        (Curve::B, false, true) => 70_000.0,
        (Curve::B, false, false) => 90_000.0,
        (_, true, true) => 42_000.0,
        (_, true, false) => 55_000.0,
        (_, false, true) => 84_000.0,
        (_, false, false) => 110_000.0,
    };
    wave.min(limited)
}

/// A breaker in front of a panel.
#[derive(Debug, Clone, Copy)]
struct Front {
    amperes: f64,
    curve: Curve,
    residual: f64,
}

/// What a circuit is checked with.
struct Place<'a> {
    supply: &'a Supply,
    way: Way,
    volts: f64,
    most: f64,
    drop: f64,
    front: Option<Front>,
}

impl Place<'_> {
    /// Up to which current the breaker in front stays closed; zero when it never surely does.
    fn selective(&self, amperes: f64) -> Option<f64> {
        let front = self.front?;
        if front.amperes < APART * amperes {
            return Some(0.0);
        }
        let holds = front.curve.opens().0 * front.amperes;
        (holds < self.most).then_some(holds)
    }

    fn check(&self, c: &Circuit, t: &Totals, kind: &Kind) -> Check {
        let end = |area: f64| self.way.further(t.length, area).least(self.volts);
        let opens = c.curve.opens().1 * c.breaker;
        let energy = let_through(c.curve, c.breaker, self.most);
        let bears = |area: f64| (BEARS * area).powi(2) >= energy;
        let drop = |area: f64| {
            let volts = t.volts.max(1.0);
            self.drop + 100.0 * mep_calc::voltage_drop(t.amperes, t.length, area, t.poles) / volts
        };
        let most_drop = if kind.lamps { DROPS.0 } else { DROPS.1 };
        let carries = |area: f64| mep_calc::capacity(area, t.poles) >= c.breaker;
        // A device for residual current opens on the fault to earth in the breaker's place.
        let guarded = c.residual > 0.0;
        let disconnects = |area: f64| guarded || (!self.supply.own_earth && end(area) >= opens);
        let mut findings = Vec::new();
        let mut add = |wrong: bool, finding: Finding| {
            if wrong {
                findings.push(finding);
            }
        };
        add(t.amperes > c.breaker, Finding::Overload);
        add(!carries(c.wire), Finding::Conductor);
        add(
            !self.supply.own_earth && !disconnects(c.wire),
            Finding::Disconnection,
        );
        add(!bears(c.wire), Finding::Energy);
        let people = (kind.sockets && c.breaker <= SOCKETS) || kind.bath;
        let needed = if people {
            Some(PEOPLE)
        } else if self.supply.own_earth {
            Some(TOUCH / self.supply.earth * 1000.0)
        } else {
            None
        };
        // The panels behind a feeder have their own.
        let feeds = !t.feeds.is_empty() && !people;
        add(
            !feeds && needed.is_some_and(|n| !guarded || c.residual > n),
            Finding::Residual,
        );
        let selective = self.selective(c.breaker);
        add(selective.is_some_and(|s| s <= 0.0), Finding::Selectivity);
        let front = self.front.map_or(0.0, |f| f.residual);
        add(
            front > 0.0 && guarded && front < 3.0 * c.residual,
            Finding::ResidualSelectivity,
        );
        add(t.devices > 0 && drop(c.wire) > most_drop, Finding::Drop);
        let fits = |a: &f64| {
            carries(*a)
                && bears(*a)
                && (self.supply.own_earth || disconnects(*a))
                && drop(*a) <= most_drop
        };
        Check {
            id: c.id,
            name: c.name.clone(),
            panel: c.panel.unwrap_or(c.id),
            breaker: format!("{}{}", c.curve.name(), c.breaker),
            residual: c.residual,
            least: end(c.wire),
            opens,
            drop: drop(c.wire),
            selective,
            wire: mep_calc::wires().find(fits),
            findings,
        }
    }
}

/// What a circuit feeds.
#[derive(Debug, Clone, Copy, Default)]
struct Kind {
    sockets: bool,
    /// Lamps and nothing else.
    lamps: bool,
    /// Something in a room with a bath or a shower.
    bath: bool,
}

/// The rooms with a bath or a shower: their outlines and heights.
type Wet = Vec<(Vec<[f64; 2]>, (f64, f64))>;

fn wet(snapshot: &Snapshot, settings: &Settings) -> Wet {
    electric::places(snapshot, settings)
        .into_iter()
        .filter(|p| {
            let name = names::fold(&p.name);
            ["bath", "shower", "banyo", "duş"]
                .iter()
                .any(|w| name.contains(w))
        })
        .map(|p| (p.outer, (p.base, p.top)))
        .collect()
}

fn kind(snapshot: &Snapshot, c: &Circuit, wet: &Wet) -> Kind {
    let devices: Vec<_> = c
        .loads
        .iter()
        .filter_map(|id| circuit::placed(snapshot, *id))
        .collect();
    let class = |d: &circuit::Placed| Class::of(d.category);
    Kind {
        sockets: devices.iter().any(|d| class(d) == Class::Sockets),
        lamps: !devices.is_empty() && devices.iter().all(|d| class(d) == Class::Lighting),
        bath: devices.iter().any(|d| {
            let [x, y, z] = d.point;
            // What hangs on a wall is on the edge of the room.
            let near = [
                [0.0, 0.0],
                [0.05, 0.0],
                [-0.05, 0.0],
                [0.0, 0.05],
                [0.0, -0.05],
            ];
            wet.iter().any(|(outer, (low, high))| {
                z >= *low && z <= *high && near.iter().any(|o| inside(outer, [x + o[0], y + o[1]]))
            })
        }),
    }
}

/// The protection of the panels and circuits of `snapshot`.
#[must_use]
pub fn of(snapshot: &Snapshot) -> Protection {
    let settings = Settings::of(snapshot);
    let supply = settings.supply;
    let boards = circuit::boards(snapshot);
    if boards.is_empty() {
        return Protection::default();
    }
    let wet = wet(snapshot, &settings);
    let every = circuit::every(snapshot);
    let mut by_panel: BTreeMap<ObjectId, Vec<&(Circuit, Totals)>> = BTreeMap::new();
    for one in &every {
        if let Some(panel) = one.0.panel {
            by_panel.entry(panel).or_default().push(one);
        }
    }
    let mut out = Protection::default();
    // The panels in the order the current reaches them; one in a ring is never reached.
    let mut next: Vec<(&Board, Way, f64, Option<Front>)> = Vec::new();
    for b in boards.iter().filter(|b| b.fed_by.is_none()) {
        let poles = if b.three { 3 } else { 1 };
        let volts = if b.three {
            b.volts * 3.0_f64.sqrt()
        } else {
            b.volts
        };
        let lost = mep_calc::voltage_drop(b.amperes, supply.length, supply.wire, poles);
        let front = b.main.map(|amperes| Front {
            amperes,
            curve: Curve::C,
            residual: 0.0,
        });
        next.push((b, Way::of(&supply), 100.0 * lost / volts, front));
    }
    next.reverse();
    while let Some((board, way, drop, front)) = next.pop() {
        let Some(id) = board.id else { continue };
        if out.panels.iter().any(|p| p.id == id) {
            continue;
        }
        let most = way.most(board.volts, board.three);
        let mut findings = Vec::new();
        let mut service = None;
        if board.fed_by.is_none() {
            let poles = if board.three { 3 } else { 1 };
            match board.main {
                Some(main) => {
                    service = mep_calc::wires().find(|a| mep_calc::capacity(*a, poles) >= main);
                    if mep_calc::capacity(supply.wire, poles) < main {
                        findings.push(Finding::Service);
                    }
                }
                None => findings.push(Finding::Main),
            }
        }
        out.panels.push(Panel {
            id,
            name: board.name.clone(),
            front: front.map(|f| f.amperes),
            most,
            breaking: BREAKING.into_iter().find(|k| k * 1000.0 >= most),
            drop,
            service,
            findings,
        });
        let place = Place {
            supply: &supply,
            way,
            volts: board.volts,
            most,
            drop,
            front,
        };
        for (c, t) in by_panel.get(&id).into_iter().flatten() {
            let check = place.check(c, t, &kind(snapshot, c, &wet));
            for fed in &t.feeds {
                if let Some(b) = boards.iter().find(|b| b.id == Some(*fed)) {
                    let front = Front {
                        amperes: c.breaker,
                        curve: c.curve,
                        residual: c.residual,
                    };
                    next.push((b, way.further(t.length, c.wire), check.drop, Some(front)));
                }
            }
            out.circuits.push(check);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_circuit_at_the_transformer_is_its_current_over_its_impedance() {
        let supply = Supply {
            length: 0.0,
            ..Supply::default()
        };
        let way = Way::of(&supply);
        // 630 kVA at 400 V: 909 A; over 4 % and with the factor 1.1: 25 kA.
        let most = way.most(400.0 / 3.0_f64.sqrt(), true);
        assert!((most - 25_005.0).abs() < 50.0, "{most}");
    }

    #[test]
    fn the_current_at_the_end_of_a_cable_by_hand() {
        // 20 m of 2.5 mm2 there and back, warm: 2 * 20 * 0.0175 / 2.5 * 1.2 = 0.336 ohm.
        let way = Way::default().further(20.0, 2.5);
        let least = way.least(230.0);
        assert!((least - 0.95 * 230.0 / 0.336).abs() < 1.0, "{least}");
        assert!((protective(25.0) - 16.0).abs() < 1.0e-9);
    }

    #[test]
    fn a_breaker_stays_closed_below_its_curve() {
        let supply = Supply::default();
        let place = |amperes: f64, most: f64| Place {
            supply: &supply,
            way: Way::default(),
            volts: 230.0,
            most,
            drop: 0.0,
            front: Some(Front {
                amperes,
                curve: Curve::C,
                residual: 0.0,
            }),
        };
        assert_eq!(place(20.0, 3000.0).selective(16.0), Some(0.0));
        assert_eq!(place(63.0, 3000.0).selective(16.0), Some(315.0));
        assert_eq!(place(63.0, 300.0).selective(16.0), None);
        assert!((let_through(Curve::B, 16.0, 6000.0) - 35_000.0).abs() < 1.0e-9);
        assert!((let_through(Curve::B, 16.0, 1000.0) - 10_000.0).abs() < 1.0e-9);
    }
}
