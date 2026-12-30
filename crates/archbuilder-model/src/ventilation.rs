//! Ventilation: the outside air each room needs, the air its terminals bring and take, and where
//! the missing ones hang. Nothing is stored; the flows are those of the components.
//!
//! Rooms people stay in get air for each person and for each square meter (the form of EN
//! 16798-1); kitchens and wet rooms give air away, which reaches them from the other rooms through
//! the doors. What comes in and what goes out is evened out over the building.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::fire_water;
use crate::loads;
use crate::low_voltage::{Use, use_of};
use crate::names;
use crate::network;
use crate::room::{Entry, State};
use crate::spatial;
use crate::types::STOREY;

type P = [f64; 2];

/// Cubic meters an hour in a liter a second.
pub const HOURLY: f64 = 3.6;
/// The most a flow asked for may be, in cubic meters an hour.
pub const MOST: f64 = 1000.0;
/// The least air a room gets a terminal for, in cubic meters an hour.
const LEAST: f64 = 10.0;
/// The most air of a round valve and of a square diffuser.
const VALVE: f64 = 60.0;
const DIFFUSER: f64 = 400.0;
/// The most air a room gets through valves.
const BY_VALVES: f64 = 120.0;
/// The floor area a kitchen or wet room has the plain flow for, in square meters.
const PLAIN_AREA: f64 = 10.0;

/// The air rooms get, in cubic meters an hour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rates {
    /// For each person.
    pub person: f64,
    /// For each square meter of a workroom; homes take a fifth.
    pub area: f64,
    /// Taken from a kitchen.
    pub kitchen: f64,
    /// Taken from a bathroom; a toilet gives two thirds.
    pub wet: f64,
}

impl Default for Rates {
    fn default() -> Self {
        Self {
            person: 25.0,
            area: 2.5,
            kitchen: 72.0,
            wet: 54.0,
        }
    }
}

impl Rates {
    /// Whether every figure can be worked with.
    #[must_use]
    pub fn valid(&self) -> bool {
        [self.person, self.area, self.kitchen, self.wet]
            .iter()
            .all(|v| (0.0..=MOST).contains(v))
    }
}

/// The part a room has in the ventilation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// Outside air comes in; the rest of the building's air may leave here.
    Fresh,
    /// Used air leaves.
    Used,
    /// Air only passes through, as in a corridor.
    Passage,
}

/// The air of a room, in cubic meters an hour.
#[derive(Debug, Clone, PartialEq)]
pub struct RoomAir {
    /// The room.
    pub room: ObjectId,
    /// Its storey.
    pub storey: ObjectId,
    /// Its number and name.
    pub name: String,
    /// Its part.
    pub part: Part,
    /// The people in it.
    pub people: f64,
    /// Its volume in cubic meters.
    pub volume: f64,
    /// What its use asks for before the building is evened out.
    asked: f64,
    /// Its floor area.
    area: f64,
    use_: Use,
    small: bool,
    /// The air to bring in.
    pub supply: f64,
    /// The air to take out.
    pub extract: f64,
    /// The air its terminals bring in.
    pub supplied: f64,
    /// The air its terminals take out.
    pub extracted: f64,
    /// Its terminals.
    pub terminals: Vec<ObjectId>,
    /// How many of them lack a duct.
    pub loose: usize,
}

impl RoomAir {
    /// The air that is still to be brought in and taken out.
    #[must_use]
    pub fn lacks(&self) -> [f64; 2] {
        [(self.supply, self.supplied), (self.extract, self.extracted)].map(|(want, have)| {
            // A twentieth less does.
            if want < LEAST || have >= want * 0.95 {
                0.0
            } else {
                want - have
            }
        })
    }

    /// How often an hour its air is changed.
    #[must_use]
    pub fn changes(&self) -> f64 {
        if self.volume > 0.0 {
            self.supply.max(self.extract) / self.volume
        } else {
            0.0
        }
    }

    fn ask(&mut self, rates: &Rates) {
        let large = (self.area / PLAIN_AREA).max(1.0);
        (self.part, self.asked) = match self.use_ {
            Use::Kitchen => (Part::Used, rates.kitchen * large),
            Use::Wet if self.small => (Part::Used, rates.wet * large * 2.0 / 3.0),
            Use::Wet => (Part::Used, rates.wet * large),
            Use::Living | Use::Bedroom => (
                Part::Fresh,
                rates.person * self.people + rates.area / 5.0 * self.area,
            ),
            Use::Work => (
                Part::Fresh,
                rates.person * self.people + rates.area * self.area,
            ),
            // A garage has fans of its own.
            Use::Garage | Use::Common | Use::Other => (Part::Passage, 0.0),
        };
    }
}

/// Sets what every room of `rooms` gets by `rates`, as much in as out over the building.
#[must_use]
pub fn balanced(mut rooms: Vec<RoomAir>, rates: &Rates) -> Vec<RoomAir> {
    rooms.iter_mut().for_each(|r| r.ask(rates));
    let sum = |part: Part| -> f64 {
        rooms
            .iter()
            .filter(|r| r.part == part)
            .map(|r| r.asked)
            .sum()
    };
    let (fresh, used) = (sum(Part::Fresh), sum(Part::Used));
    // More goes out than people need: all of it comes in through their rooms.
    let up = if fresh > 0.0 {
        (used / fresh).max(1.0)
    } else {
        1.0
    };
    // More comes in than the wet rooms take: the rest leaves where it came in.
    let back = if fresh > 0.0 {
        ((fresh - used) / fresh).max(0.0)
    } else {
        0.0
    };
    for r in &mut rooms {
        [r.supply, r.extract] = match r.part {
            Part::Fresh => [r.asked * up, r.asked * back],
            Part::Used => [0.0, r.asked],
            Part::Passage => [0.0, 0.0],
        };
    }
    rooms
}

/// A terminal there is.
struct Terminal {
    id: ObjectId,
    at: [f64; 3],
    supply: bool,
    /// In cubic meters an hour.
    flow: f64,
    joined: bool,
}

/// The components with one duct connector and a flow.
fn terminals(snapshot: &Snapshot) -> Vec<Terminal> {
    let net = network::Network::of(snapshot);
    let used: BTreeSet<ObjectId> = net
        .links
        .iter()
        .flat_map(|(a, b)| [*a, *b])
        .filter_map(|i| net.ports.get(i))
        .filter(|p| p.connector)
        .map(|p| p.element)
        .collect();
    network::equipment(snapshot)
        .into_iter()
        .filter_map(|(id, connectors, numbers)| {
            let [c] = connectors.as_slice() else {
                return None;
            };
            let supply = match (c.domain.as_str(), c.class.as_str()) {
                ("duct", "supply") => true,
                ("duct", "return" | "exhaust") => false,
                _ => return None,
            };
            Some(Terminal {
                id,
                at: c.point,
                supply,
                flow: numbers.get("flow").copied().unwrap_or(0.0) * HOURLY,
                joined: used.contains(&id),
            })
        })
        .collect()
}

fn read(snapshot: &Snapshot) -> Vec<(RoomAir, Entry)> {
    let people: BTreeMap<ObjectId, f64> = loads::spaces(snapshot)
        .into_iter()
        .filter_map(|(room, (_, s))| {
            #[allow(clippy::cast_precision_loss, reason = "the people in a room")]
            let n = s.people? as f64;
            Some((room, n))
        })
        .collect();
    let there = terminals(snapshot);
    let mut out = Vec::new();
    for storey in spatial::objects(snapshot, STOREY) {
        for entry in crate::room::of_storey(snapshot, storey.id) {
            let (State::Enclosed, Some(area)) = (entry.state(), entry.area()) else {
                continue;
            };
            let boundary = entry.footprint.boundary();
            let mine: Vec<&Terminal> = there
                .iter()
                .filter(|t| {
                    (entry.base..entry.top + 0.5).contains(&t.at[2])
                        && boundary.contains([t.at[0], t.at[1]])
                })
                .collect();
            let flow = |supply: bool| -> f64 {
                mine.iter()
                    .filter(|t| t.supply == supply)
                    .map(|t| t.flow)
                    .sum()
            };
            let plain = names::plain(&entry.room.name);
            let use_ = use_of(&entry);
            let default = if use_ == Use::Bedroom {
                (area / 8.0).round().clamp(1.0, 2.0)
            } else {
                (area / 10.0).ceil()
            };
            let air = RoomAir {
                room: entry.id,
                storey: storey.id,
                name: [entry.room.number.as_deref().unwrap_or(""), &entry.room.name]
                    .join(" ")
                    .trim()
                    .to_owned(),
                part: Part::Passage,
                people: people.get(&entry.id).copied().unwrap_or(default),
                volume: entry.volume().unwrap_or(0.0),
                asked: 0.0,
                area,
                use_,
                small: ["wc", "toilet", "tuvalet"]
                    .iter()
                    .any(|w| plain.contains(w)),
                supply: 0.0,
                extract: 0.0,
                supplied: flow(true),
                extracted: flow(false),
                terminals: mine.iter().map(|t| t.id).collect(),
                loose: mine.iter().filter(|t| !t.joined).count(),
            };
            out.push((air, entry));
        }
    }
    out
}

/// The air of the rooms, in the order of the storeys, by `rates`.
#[must_use]
pub fn report(snapshot: &Snapshot, rates: &Rates) -> Vec<RoomAir> {
    let rooms = read(snapshot).into_iter().map(|(air, _)| air).collect();
    balanced(rooms, rates)
}

/// The terminals without a duct.
#[must_use]
pub fn loose(snapshot: &Snapshot) -> Vec<ObjectId> {
    let all = terminals(snapshot).into_iter();
    all.filter(|t| !t.joined).map(|t| t.id).collect()
}

/// A terminal to hang.
#[derive(Debug, Clone, PartialEq)]
pub struct Placing {
    /// The room.
    pub room: ObjectId,
    /// Its storey.
    pub storey: ObjectId,
    /// Its middle.
    pub at: P,
    /// The direction of the longest wall of the room.
    pub turn: f64,
    /// Whether it brings air in.
    pub supply: bool,
    /// Whether it is a round valve.
    pub valve: bool,
    /// Its air, in cubic meters an hour.
    pub flow: f64,
}

/// The terminals that are missing.
#[must_use]
pub fn plan(snapshot: &Snapshot, rates: &Rates, only: &[ObjectId]) -> Vec<Placing> {
    let (airs, entries): (Vec<RoomAir>, Vec<Entry>) = read(snapshot).into_iter().unzip();
    let mut hanging: BTreeMap<ObjectId, Vec<P>> = BTreeMap::new();
    let mut out = Vec::new();
    for (air, entry) in balanced(airs, rates).into_iter().zip(entries) {
        if !(only.is_empty() || only.contains(&air.room)) {
            continue;
        }
        let taken = hanging
            .entry(air.storey)
            .or_insert_with(|| fire_water::components(snapshot, air.storey));
        let boundary = entry.footprint.boundary();
        let turn = fire_water::longest_edge(&entry.footprint.polygon);
        let (s, c) = turn.sin_cos();
        for (flow, supply) in air.lacks().into_iter().zip([true, false]) {
            if flow <= 0.0 {
                continue;
            }
            let valve = flow <= BY_VALVES;
            let count = (flow / if valve { VALVE } else { DIFFUSER } - 1.0e-6).ceil();
            let field = air.area / count;
            let mut points = fire_water::spread(&boundary, field.sqrt() * 4.0, field * 1.001);
            if points.is_empty() {
                points.push(entry.room.point);
            }
            #[allow(clippy::cast_precision_loss, reason = "the terminals of a room")]
            let each = flow / points.len() as f64;
            for p in points {
                let at = fire_water::beside(&boundary, taken, p, [c, s]);
                taken.push(at);
                out.push(Placing {
                    room: air.room,
                    storey: air.storey,
                    at,
                    turn,
                    supply,
                    valve,
                    flow: each,
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use arc_base::id::Identifier;

    fn room(use_: Use, people: f64, area: f64) -> RoomAir {
        let id = ObjectId::from_u128(1);
        RoomAir {
            room: id,
            storey: id,
            name: String::new(),
            part: Part::Passage,
            people,
            volume: area * 2.5,
            asked: 0.0,
            area,
            use_,
            small: false,
            supply: 0.0,
            extract: 0.0,
            supplied: 0.0,
            extracted: 0.0,
            terminals: Vec::new(),
            loose: 0,
        }
    }

    #[test]
    fn as_much_air_comes_in_as_goes_out() {
        let rates = Rates::default();
        let sums = |rooms: &[RoomAir]| {
            [
                rooms.iter().map(|r| r.supply).sum::<f64>(),
                rooms.iter().map(|r| r.extract).sum::<f64>(),
            ]
        };
        // A flat: the kitchen and the bath take more than two people need.
        let flat = balanced(
            vec![
                room(Use::Bedroom, 2.0, 14.0),
                room(Use::Kitchen, 0.0, 8.0),
                room(Use::Wet, 0.0, 5.0),
                room(Use::Common, 0.0, 6.0),
            ],
            &rates,
        );
        let [supply, extract] = sums(&flat);
        assert!((supply - 126.0).abs() < 1.0e-9 && (extract - 126.0).abs() < 1.0e-9);
        assert!(flat.iter().all(|r| r.supply * r.extract == 0.0));
        // An office of 100 square meters: 10 people and the floor, less the bath.
        let office = balanced(
            vec![room(Use::Work, 10.0, 100.0), room(Use::Wet, 0.0, 5.0)],
            &rates,
        );
        let [supply, extract] = sums(&office);
        assert!((supply - 500.0).abs() < 1.0e-9 && (extract - 500.0).abs() < 1.0e-9);
        assert!(office.iter().any(|r| (r.extract - 446.0).abs() < 1.0e-9));
    }
}
