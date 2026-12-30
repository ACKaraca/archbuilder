//! Radiators: the heat each room loses against the heat its radiators give at the temperatures of
//! the water, and where the missing ones go. Nothing is stored; the sizes are those of the
//! components.
//!
//! The heat of a panel radiator is taken from round figures for one, two and three plates, at a
//! mean water temperature 50 K over the room (the basis of EN 442), and falls with the power 1.3
//! of that difference. The maker's figures decide.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::fire_water;
use crate::floor_heating::Heating;
use crate::loads::{self, Design, Load};
use crate::network;
use crate::room::{self, Entry, State};
use crate::room_layout::{Seat, Thing, along_walls};
use crate::spatial;
use crate::types::STOREY;

type P = [f64; 2];

/// The temperatures the water may leave the boiler with, in °C.
pub const FLOW_RANGE: (f64, f64) = (35.0, 90.0);
/// How much colder it may come back, in kelvin.
pub const DROP_RANGE: (f64, f64) = (3.0, 30.0);
/// The winter temperatures outside.
pub const WINTER_RANGE: (f64, f64) = (-45.0, 15.0);
/// The gap under a radiator, in meters.
pub const OVER_FLOOR: f64 = 0.12;
/// The gap a window sill keeps over it.
const UNDER_SILL: f64 = 0.08;
/// The least heat a room gets a radiator for, in watts.
const LEAST: f64 = 80.0;
/// The widths of a radiator.
const WIDTHS: (f64, f64) = (0.5, 2.0);
/// The heights tried, the first that fits.
const HEIGHTS: [f64; 3] = [0.6, 0.5, 0.4];
/// The depths of one, two and three plates, and the watts a meter gives 0.6 m high at 50 K.
const PLATES: [(f64, f64); 3] = [(0.06, 950.0), (0.1, 1650.0), (0.16, 2350.0)];

/// What the radiators are sized for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Water {
    /// The temperature of the water that comes, in °C.
    pub flow: f64,
    /// How much colder it goes back, in kelvin.
    pub drop: f64,
    /// The temperature outside in winter.
    pub winter: f64,
}

impl Default for Water {
    fn default() -> Self {
        Self {
            flow: 60.0,
            drop: 15.0,
            winter: Design::default().winter,
        }
    }
}

impl Water {
    /// Whether every figure is in its range.
    #[must_use]
    pub fn valid(&self) -> bool {
        [
            (self.flow, FLOW_RANGE),
            (self.drop, DROP_RANGE),
            (self.winter, WINTER_RANGE),
        ]
        .iter()
        .all(|(v, (low, high))| (*low..=*high).contains(v))
    }

    /// The share of its heat at 50 K that a radiator gives in a room of `warm` °C.
    #[must_use]
    pub fn share(&self, warm: f64) -> f64 {
        let over = self.flow - self.drop / 2.0 - warm;
        (over.max(0.0) / 50.0).powf(1.3)
    }

    /// The liters of water a second that bring `watts`.
    #[must_use]
    pub fn liters(&self, watts: f64) -> f64 {
        watts / (4186.0 * self.drop)
    }
}

/// The watts a radiator of `[width, depth, height]` gives at 50 K.
#[must_use]
pub fn output([width, depth, height]: [f64; 3]) -> f64 {
    let meter = PLATES
        .iter()
        .find(|(d, _)| depth <= d + 0.02)
        .or(PLATES.last())
        .map_or(0.0, |(_, w)| *w);
    meter * width.max(0.0) * (height.max(0.0) / 0.6).powf(0.85)
}

/// A radiator there is.
#[derive(Debug, Clone, PartialEq)]
pub struct Radiator {
    /// The component.
    pub id: ObjectId,
    /// Its middle in plan.
    pub at: P,
    /// Its elevation.
    pub z: f64,
    /// Its width, depth and height.
    pub size: [f64; 3],
    /// Whether both of its connectors have a pipe.
    pub joined: bool,
}

/// The heating of a room.
#[derive(Debug, Clone, PartialEq)]
pub struct RoomHeat {
    /// The room.
    pub room: ObjectId,
    /// Its storey.
    pub storey: ObjectId,
    /// Its number and name.
    pub name: String,
    /// The heat it loses, in watts.
    pub need: f64,
    /// The temperature it is kept at.
    pub warm: f64,
    /// The heat its radiators give, in watts.
    pub have: f64,
    /// The heat it loses for each kelvin, in watts.
    pub kelvin: f64,
    /// The heat its radiators give at 50 K, in watts.
    pub rated: f64,
    /// Its radiators.
    pub radiators: Vec<ObjectId>,
    /// How many of them lack a pipe.
    pub loose: usize,
    /// Whether pipes in its floor heat it.
    pub floor: bool,
    /// Whether it is a room that is usually not heated.
    pub cold: bool,
}

impl RoomHeat {
    /// The same room with `water`.
    #[must_use]
    pub fn with(mut self, water: &Water) -> Self {
        self.need = (self.kelvin * (self.warm - water.winter)).max(0.0);
        self.have = self.rated * water.share(self.warm);
        self
    }

    /// The watts that are missing.
    #[must_use]
    pub fn lacks(&self) -> f64 {
        if self.floor || self.cold || self.need < LEAST {
            return 0.0;
        }
        // A radiator a twentieth too small does.
        if self.have >= self.need * 0.95 {
            0.0
        } else {
            self.need - self.have
        }
    }
}

/// The radiators of the document: thin devices that take heating water and give nothing else.
#[must_use]
pub fn all(snapshot: &Snapshot) -> Vec<Radiator> {
    let net = network::Network::of(snapshot);
    let used: BTreeSet<(ObjectId, usize)> = net
        .links
        .iter()
        .flat_map(|(a, b)| [*a, *b])
        .filter_map(|i| net.ports.get(i))
        .filter(|p| p.connector)
        .map(|p| (p.element, p.index))
        .collect();
    network::equipment(snapshot)
        .into_iter()
        .filter_map(|(id, connectors, numbers)| {
            let [first, _] = connectors.as_slice() else {
                return None;
            };
            let heats = |class: &str, flow: &str| {
                connectors
                    .iter()
                    .any(|c| c.class == class && c.flow == flow)
            };
            let size = ["Width", "Depth", "Height"].map(|k| numbers.get(k).copied());
            let [Some(width), Some(depth), Some(height)] = size else {
                return None;
            };
            let thin = depth <= 0.25 && numbers.contains_key("water_flow");
            if !(thin && heats("heating_supply", "in") && heats("heating_return", "out")) {
                return None;
            }
            let back = [first.direction[0], first.direction[1]].map(|d| -d * width / 2.0);
            Some(Radiator {
                id,
                at: [first.point[0] + back[0], first.point[1] + back[1]],
                z: first.point[2],
                size: [width, depth, height],
                joined: (0..2).all(|i| used.contains(&(id, i))),
            })
        })
        .collect()
}

/// Whether a room of this name is usually left cold.
fn is_cold(name: &str) -> bool {
    const WORDS: [&str; 14] = [
        "balkon", "balcony", "teras", "terrace", "garaj", "garage", "otopark", "parking", "şaft",
        "shaft", "asansör", "elevator", "merdiven", "stair",
    ];
    let name = crate::names::fold(name);
    WORDS.iter().any(|w| name.contains(w))
}

/// The rooms with what heats them.
struct Read {
    rooms: Vec<(RoomHeat, Load, Entry)>,
}

fn read(snapshot: &Snapshot, water: &Water) -> Read {
    let design = Design {
        winter: water.winter,
        ..Design::default()
    };
    let mut loads: BTreeMap<ObjectId, Load> = loads::of(snapshot, &design)
        .into_iter()
        .filter_map(|l| Some((l.room?, l)))
        .collect();
    let spaces = loads::spaces(snapshot);
    let there = all(snapshot);
    let mut rooms = Vec::new();
    for storey in spatial::objects(snapshot, STOREY) {
        for entry in room::of_storey(snapshot, storey.id) {
            let Some(load) = loads.remove(&entry.id) else {
                continue;
            };
            if entry.state() != State::Enclosed {
                continue;
            }
            let warm = spaces
                .get(&entry.id)
                .map_or(loads::Space::default().heating, |(_, s)| s.heating);
            let boundary = entry.footprint.boundary();
            let mine: Vec<&Radiator> = there
                .iter()
                .filter(|r| (entry.base - 0.2..entry.top).contains(&r.z) && boundary.contains(r.at))
                .collect();
            let floor = spatial::get(snapshot, entry.id).is_some_and(|o| Heating::of(&o).is_some());
            let heat = RoomHeat {
                room: entry.id,
                storey: storey.id,
                name: load.name.clone(),
                need: 0.0,
                warm,
                have: 0.0,
                kelvin: load.conductance + load.air,
                rated: mine.iter().map(|r| output(r.size)).sum::<f64>(),
                radiators: mine.iter().map(|r| r.id).collect(),
                loose: mine.iter().filter(|r| !r.joined).count(),
                floor,
                cold: is_cold(&entry.room.name),
            };
            rooms.push((heat.with(water), load, entry));
        }
    }
    Read { rooms }
}

/// What heats the rooms, in the order of the storeys.
#[must_use]
pub fn report(snapshot: &Snapshot, water: &Water) -> Vec<RoomHeat> {
    let read = read(snapshot, water);
    read.rooms.into_iter().map(|(heat, ..)| heat).collect()
}

/// A radiator to place.
#[derive(Debug, Clone, PartialEq)]
pub struct Placing {
    /// The room.
    pub room: ObjectId,
    /// Its storey.
    pub storey: ObjectId,
    /// The point on the wall behind its middle.
    pub at: P,
    /// The direction into the room.
    pub inward: P,
    /// The elevation of the floor of the room.
    pub base: f64,
    /// Its width, depth and height.
    pub size: [f64; 3],
    /// The heat it gives, in watts.
    pub watts: f64,
}

/// The radiators that are missing, and the rooms that have no place for them.
#[must_use]
pub fn plan(
    snapshot: &Snapshot,
    water: &Water,
    only: &[ObjectId],
) -> (Vec<Placing>, Vec<ObjectId>) {
    let mut out = Vec::new();
    let mut left = Vec::new();
    for (heat, load, entry) in read(snapshot, water).rooms {
        let lacks = heat.lacks();
        if lacks <= 0.0 || !(only.is_empty() || only.contains(&heat.room)) {
            continue;
        }
        let share = water.share(heat.warm);
        if share <= 0.0 {
            left.push(heat.room);
            continue;
        }
        let things = fire_water::components(snapshot, heat.storey);
        let mut seats = under_windows(&load, &entry, &things);
        let mut wanted = lacks / share;
        let sizes = fit(&seats, wanted);
        seats.truncate(sizes.len());
        let mut placed: Vec<(P, P, [f64; 3])> = seats
            .iter()
            .zip(sizes)
            .map(|(s, size)| (s.at, s.inward, size))
            .collect();
        wanted -= placed.iter().map(|(.., s)| output(*s)).sum::<f64>();
        if wanted * share > LEAST.min(heat.need * 0.05) {
            placed.extend(on_walls(snapshot, heat.storey, &entry, wanted, &placed));
        }
        if placed.is_empty() {
            left.push(heat.room);
        }
        out.extend(placed.into_iter().map(|(at, inward, size)| Placing {
            room: heat.room,
            storey: heat.storey,
            at,
            inward,
            base: entry.base,
            size,
            watts: output(size) * share,
        }));
    }
    (out, left)
}

/// A place under a window: the widest and highest radiator it takes.
struct Under {
    at: P,
    inward: P,
    width: f64,
    height: f64,
}

fn under_windows(load: &Load, entry: &Entry, things: &[P]) -> Vec<Under> {
    let boundary = entry.footprint.boundary();
    let mut out: Vec<Under> = Vec::new();
    for w in &load.windows {
        let inward = [-w.normal[0], -w.normal[1]];
        let at = [
            w.middle[0] + inward[0] * w.depth,
            w.middle[1] + inward[1] * w.depth,
        ];
        let room = w.sill - entry.base - OVER_FLOOR - UNDER_SILL;
        let Some(height) = HEIGHTS.into_iter().find(|h| *h <= room + 1.0e-6) else {
            continue;
        };
        let width = ((w.width * 10.0 + 1.0e-6).floor() / 10.0).clamp(WIDTHS.0, WIDTHS.1);
        // Its ends, with the pipes beside it, stay in the room.
        let along = [-inward[1], inward[0]];
        let stands = [-width / 2.0 - 0.15, width / 2.0 + 0.15].iter().all(|t| {
            boundary.contains([
                at[0] + along[0] * t + inward[0] * 0.05,
                at[1] + along[1] * t + inward[1] * 0.05,
            ])
        });
        let free = things
            .iter()
            .all(|t| (t[0] - at[0]).hypot(t[1] - at[1]) > width / 2.0 + 0.1);
        let twice = out
            .iter()
            .any(|o| (o.at[0] - at[0]).hypot(o.at[1] - at[1]) < 0.1);
        if stands && free && !twice {
            out.push(Under {
                at,
                inward,
                width,
                height,
            });
        }
    }
    out.sort_by(|a, b| b.width.total_cmp(&a.width));
    out
}

/// The sizes of the radiators under `seats` that give `wanted` watts at 50 K together: as few
/// plates as do, all the windows when they are not too many for the smallest.
fn fit(seats: &[Under], wanted: f64) -> Vec<[f64; 3]> {
    if seats.is_empty() {
        return Vec::new();
    }
    let most = |depth: f64, seats: &[Under]| -> f64 {
        seats
            .iter()
            .map(|s| output([s.width, depth, s.height]))
            .sum()
    };
    let depth = PLATES
        .iter()
        .map(|(d, _)| *d)
        .find(|d| most(*d, seats) >= wanted)
        .or(PLATES.last().map(|(d, _)| *d))
        .unwrap_or(0.1);
    // A small loss is not spread over many windows.
    let mut count = seats.len();
    while count > 1 {
        let smallest: f64 = seats
            .iter()
            .take(count)
            .map(|s| output([WIDTHS.0, depth, s.height]))
            .sum();
        let fewer = seats.get(..count - 1).unwrap_or_default();
        if smallest <= wanted || most(depth, fewer) < wanted {
            break;
        }
        count -= 1;
    }
    let seats = seats.get(..count).unwrap_or_default();
    let share = (wanted / most(depth, seats).max(1.0)).min(1.0);
    seats
        .iter()
        .map(|s| {
            let width = ((s.width * share * 10.0 - 1.0e-6).ceil() / 10.0).clamp(WIDTHS.0, s.width);
            [width, depth, s.height]
        })
        .collect()
}

/// Radiators along the walls of a room for `wanted` watts at 50 K, clear of those in `placed`.
fn on_walls(
    snapshot: &Snapshot,
    storey: ObjectId,
    entry: &Entry,
    wanted: f64,
    placed: &[(P, P, [f64; 3])],
) -> Vec<(P, P, [f64; 3])> {
    let height = HEIGHTS[0];
    for (count, depth) in [(1, 0.1), (1, 0.16), (2, 0.1), (2, 0.16), (3, 0.16)] {
        let each = wanted / f64::from(count);
        let width = (each / output([1.0, depth, height]) * 10.0 - 1.0e-6).ceil() / 10.0;
        if width > WIDTHS.1 && count < 3 {
            continue;
        }
        let width = width.clamp(WIDTHS.0, WIDTHS.1);
        let thing = Thing {
            width: width + 0.3,
            depth,
            front: 0.4,
            side: 0.05,
        };
        let number = usize::try_from(count).unwrap_or(1);
        // One more is asked for each radiator there is, for it may take its place.
        let things = vec![thing; number + placed.len()];
        let seats: Vec<Seat> = along_walls(snapshot, storey, entry, &things)
            .into_iter()
            .flatten()
            .filter(|(at, _)| {
                placed.iter().all(|(p, _, s)| {
                    (p[0] - at[0]).hypot(p[1] - at[1]) > (s[0] + width) / 2.0 + 0.3
                })
            })
            .take(number)
            .collect();
        if seats.len() == number {
            return seats
                .into_iter()
                .map(|(at, inward)| (at, inward, [width, depth, height]))
                .collect();
        }
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colder_water_gives_less_and_more_plates_give_more() {
        let hot = Water {
            flow: 75.0,
            drop: 10.0,
            winter: -3.0,
        };
        assert!((hot.share(20.0) - 1.0).abs() < 1.0e-9);
        let mild = Water { flow: 50.0, ..hot };
        assert!((mild.share(20.0) - 0.5_f64.powf(1.3)).abs() < 1.0e-9);
        assert!((output([1.0, 0.1, 0.6]) - 1650.0).abs() < 1.0e-9);
        assert!(output([1.0, 0.16, 0.6]) > output([1.0, 0.1, 0.6]));
        assert!((hot.liters(4186.0) - 0.1).abs() < 1.0e-9);
    }

    #[test]
    fn windows_share_the_heat_with_as_few_plates_as_do() {
        let seat = |width: f64| Under {
            at: [0.0; 2],
            inward: [0.0, 1.0],
            width,
            height: 0.6,
        };
        let two = [seat(1.6), seat(1.2)];
        let sizes = fit(&two, 2000.0);
        assert_eq!(sizes.len(), 2);
        assert!(
            sizes.iter().all(|s| (s[1] - 0.06).abs() < 1.0e-9),
            "{sizes:?}"
        );
        assert!(sizes.iter().map(|s| output(*s)).sum::<f64>() >= 2000.0);
        // A little heat goes under one window.
        assert_eq!(fit(&two, 500.0).len(), 1);
        // Too much takes three plates and all of the width.
        assert_eq!(fit(&two, 9000.0), [[1.6, 0.16, 0.6], [1.2, 0.16, 0.6]]);
    }
}
