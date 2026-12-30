//! The plant room of a building: the store of water and the booster set that lifts it, and the
//! boilers, the hot water store and the expansion vessel of a central heating, sized from the
//! people, the height and the heat the building loses, with the places of the machines in a room.
//! Nothing is stored.

use std::f64::consts::PI;

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::building_code::{Use, use_of};
use crate::room::{self, Entry, State};
use crate::room_layout::{Seat, Thing, along_walls};
use crate::run::Class;
use crate::types::STOREY;
use crate::{elevator_traffic, gas, loads, spatial};

/// The gravity of the earth times the density of water, in N/m³.
const WEIGHT: f64 = 9810.0;
/// The efficiency of a booster pump with its motor.
const EFFICIENCY: f64 = 0.55;
/// The part of the height that the pipes lose besides.
const LOSS: f64 = 1.15;
/// How far the pressure of the set rises before it stops, in meters of water.
const BAND: f64 = 20.0;
/// How often a booster pump may start in an hour.
const STARTS: f64 = 20.0;
/// The heat that warms a liter of water by a kelvin, in kWh.
const WARM: f64 = 0.001_163;
/// Cold and stored hot water, in °C.
const COLD: f64 = 10.0;
const HOT: f64 = 60.0;
/// The part of the hot water of a day that is stored, and the hours it is warmed in.
const STORED: f64 = 0.25;
const HOURS: f64 = 2.0;
/// The water in a heating of radiators for a kilowatt, in liters.
const WATER: f64 = 12.0;
/// How much water swells from 10 to 80 °C.
const SWELL: f64 = 0.029;
/// The most heat one boiler on the wall gives, in kW.
const BOILER: f64 = 100.0;

/// What is asked for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wanted {
    /// The people; those of the rooms when absent.
    pub people: Option<f64>,
    /// The water a person uses in a day, in liters.
    pub liters: f64,
    /// The part of it that is hot, in liters.
    pub hot: f64,
    /// The days the store lasts.
    pub days: f64,
    /// The pressure at the highest tap, in meters of water.
    pub pressure: f64,
    /// The temperature outside in winter, in °C.
    pub winter: f64,
    /// Whether there is a store with a booster set.
    pub water: bool,
    /// Whether there is a central heating.
    pub heating: bool,
}

impl Default for Wanted {
    fn default() -> Self {
        Self {
            people: None,
            liters: 150.0,
            hot: 50.0,
            days: 1.0,
            pressure: 15.0,
            winter: -3.0,
            water: true,
            heating: true,
        }
    }
}

impl Wanted {
    /// Whether the figures can be worked with.
    #[must_use]
    pub fn valid(&self) -> bool {
        self.people.is_none_or(|p| (0.0..=100_000.0).contains(&p))
            && (1.0..=1000.0).contains(&self.liters)
            && (0.0..=self.liters).contains(&self.hot)
            && (0.1..=10.0).contains(&self.days)
            && (5.0..=50.0).contains(&self.pressure)
            && (-50.0..=15.0).contains(&self.winter)
    }
}

/// The water of a building.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Water {
    /// The use of a day, in m³.
    pub daily: f64,
    /// The store, in m³.
    pub store: f64,
    /// The flow of the booster set, in m³/h.
    pub flow: f64,
    /// Its pressure when it starts and when it stops, in meters of water.
    pub head: [f64; 2],
    /// The pumps that run and stand by.
    pub pumps: u32,
    /// The power of the motors that run, in kW.
    pub power: f64,
    /// The vessel of the set, in liters.
    pub vessel: f64,
}

/// The central heating of a building.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Heating {
    /// The heat the rooms lose, in kW.
    pub rooms: f64,
    /// The heat for the hot water, in kW.
    pub water: f64,
    /// The boilers.
    pub boilers: u32,
    /// The hot water store, in liters.
    pub store: f64,
    /// The expansion vessel, in liters, its first pressure and that of the safety valve, in bar.
    pub vessel: f64,
    /// See [`Self::vessel`].
    pub bar: [f64; 2],
    /// The free area of the lower and the upper ventilation opening, in cm².
    pub air: [f64; 2],
}

impl Heating {
    /// The heat of all boilers, in kW.
    #[must_use]
    pub fn power(&self) -> f64 {
        self.rooms + self.water
    }

    /// The gas one boiler burns, in m³/h.
    #[must_use]
    pub fn gas(&self) -> f64 {
        self.power() / f64::from(self.boilers.max(1)) / gas::HEAT
    }
}

/// The diameters of steel chimneys, in meters.
const CHIMNEYS: [f64; 13] = [
    0.08, 0.1, 0.125, 0.15, 0.18, 0.2, 0.25, 0.3, 0.35, 0.4, 0.45, 0.5, 0.6,
];
/// The flue gas of a kilowatt of a gas boiler at 80 °C, in m³/h, and its speed in m/s.
const FLUE_GAS: f64 = 1.7;
const FLUE_SPEED: f64 = 4.0;

/// The inner diameter of a chimney for `power` kW of gas boilers with fans.
#[must_use]
pub fn chimney(power: f64) -> f64 {
    let area = power * FLUE_GAS / 3600.0 / FLUE_SPEED;
    let least = (4.0 * area / PI).sqrt();
    CHIMNEYS
        .into_iter()
        .find(|d| *d >= least)
        .unwrap_or(CHIMNEYS[CHIMNEYS.len() - 1])
}

/// The insulation of a pipe of the diameter `d`, in meters: for heat 20 and 30 mm for small ones
/// and as much as the pipe is wide from 35 mm on, against sweat 13 mm for cold water.
#[must_use]
pub fn insulation(class: Class, d: f64) -> f64 {
    match class {
        Class::HeatingSupply | Class::HeatingReturn | Class::HotWater => {
            if d <= 0.0221 {
                0.02
            } else if d <= 0.0351 {
                0.03
            } else {
                d.min(0.1)
            }
        }
        Class::ColdWater => 0.013,
        _ => 0.0,
    }
}

/// What the building needs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plant {
    /// The people counted.
    pub people: f64,
    /// The dwellings counted by their kitchens.
    pub dwellings: usize,
    /// How high the highest tap lies over the plant, in meters.
    pub height: f64,
    /// The water.
    pub water: Option<Water>,
    /// The heating.
    pub heating: Option<Heating>,
}

/// The part of the use of a day that flows in the busiest hour, by the number of dwellings.
fn at_once(dwellings: usize) -> f64 {
    match dwellings {
        1..=5 => 0.66,
        6..=10 => 0.45,
        11..=20 => 0.40,
        21..=50 => 0.35,
        51..=100 => 0.30,
        _ => 0.25,
    }
}

fn water(people: f64, dwellings: usize, height: f64, wanted: &Wanted) -> Water {
    let daily = people * wanted.liters / 1000.0;
    let flow = daily * at_once(dwellings);
    let low = height.max(0.0) * LOSS + wanted.pressure;
    let high = low + BAND;
    // Starts and stops of a pump: the volume between both pressures lasts for its rest.
    let vessel = 0.33 * flow * 1000.0 * (high + 10.0) / (BAND * STARTS);
    Water {
        daily,
        store: daily * wanted.days,
        flow,
        head: [low, high],
        pumps: match flow {
            f if f > 20.0 => 3,
            f if f > 3.0 || dwellings > 10 => 2,
            _ => 1,
        },
        power: flow / 3600.0 * WEIGHT * f64::midpoint(low, high) / EFFICIENCY / 1000.0,
        vessel,
    }
}

fn heating(rooms: f64, people: f64, height: f64, wanted: &Wanted) -> Heating {
    let store = people * wanted.hot * STORED;
    let hot = store * WARM * (HOT - COLD) / HOURS;
    let power = rooms + hot;
    let holds = power * WATER;
    let first = (height / 10.0 + 0.3).max(1.0);
    let valve = (first + 1.5).max(3.0);
    let last = valve - (valve * 0.1).max(0.5);
    let grows = holds * SWELL + (holds * 0.005).max(3.0);
    // The rule for boiler rooms with openings straight to the outside: a grille takes a fifth more.
    let lower = 1.2 * 2.25 * (power + 70.0);
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "between one and a hundred"
    )]
    let boilers = (power / BOILER).ceil().clamp(1.0, 100.0) as u32;
    Heating {
        rooms,
        water: hot,
        boilers,
        store,
        vessel: grows * (last + 1.0) / (last - first),
        bar: [first, valve],
        air: [lower, lower * 0.6],
    }
}

/// What the building says about its plant, whatever is asked for.
#[derive(Debug, Clone)]
pub struct Basis {
    /// The people the rooms tell.
    people: f64,
    /// The dwellings, by their kitchens.
    dwellings: usize,
    /// The levels of the lowest storey and of the highest tap; `None` without rooms or taps.
    levels: (Option<f64>, Option<f64>),
    /// The heat the rooms lose at 0 and at -10 °C outside, in kW.
    lost: [f64; 2],
    /// The rooms the plant may stand in, each with its storey ([`rooms`]).
    pub rooms: Vec<(ObjectId, Entry)>,
}

impl Basis {
    /// Reads the building.
    #[must_use]
    pub fn of(snapshot: &Snapshot) -> Self {
        let spaces = loads::spaces(snapshot);
        let lost = |winter: f64| {
            let design = loads::Design {
                winter,
                ..loads::Design::default()
            };
            let all = loads::of(snapshot, &design);
            all.iter().map(|l| l.heating).sum::<f64>() / 1000.0
        };
        let mut out = Self {
            people: 0.0,
            dwellings: 0,
            levels: (None, None),
            lost: [lost(0.0), lost(-10.0)],
            rooms: rooms(snapshot),
        };
        for storey in spatial::objects(snapshot, STOREY) {
            let entries = room::of_storey(snapshot, storey.id);
            if entries.is_empty() {
                continue;
            }
            let level = spatial::storey_elevation(snapshot, &storey);
            let (lowest, highest) = &mut out.levels;
            *lowest = Some(lowest.map_or(level, |l: f64| l.min(level)));
            let uses = |wet: &[Use]| {
                let of = entries.iter().map(|e| use_of(&e.room.name));
                of.filter(|u| wet.contains(u)).count()
            };
            if uses(&[Use::Kitchen, Use::Bath, Use::Wc]) > 0 {
                let tap = level + 1.0;
                *highest = Some(highest.map_or(tap, |h: f64| h.max(tap)));
            }
            out.dwellings += uses(&[Use::Kitchen]);
            // Nobody lives in a basement of stores and machines.
            if level > -0.5 {
                out.people += elevator_traffic::people(snapshot, storey.id, &spaces);
            }
        }
        out
    }

    /// What the building needs with its plant in `room`, or on the lowest storey.
    #[must_use]
    pub fn plant(&self, room: Option<&Entry>, wanted: &Wanted) -> Plant {
        let people = wanted.people.unwrap_or(self.people);
        let base = room.map(|r| r.base).or(self.levels.0);
        let height = match (base, self.levels.1) {
            (Some(base), Some(tap)) => (tap - base).max(0.0),
            _ => 0.0,
        };
        // The heat grows evenly with the cold.
        let [mild, cold] = self.lost;
        let lost = mild + (cold - mild) * -wanted.winter / 10.0;
        Plant {
            people,
            dwellings: self.dwellings,
            height,
            water: (wanted.water && people > 0.0)
                .then(|| water(people, self.dwellings, height, wanted)),
            heating: (wanted.heating && lost > 0.0).then(|| heating(lost, people, height, wanted)),
        }
    }
}

/// A machine with its size: width, depth and height, in meters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Machine {
    /// The library family.
    pub family: &'static str,
    /// Its size.
    pub size: [f64; 3],
    /// Where it stands; `None` when the room has no place for it.
    pub seat: Option<Seat>,
}

/// The diameter of an upright vessel of `liters` and `height`, in steps of five centimeters.
fn round(liters: f64, height: f64) -> f64 {
    ((4.0 * liters / 1000.0 / (PI * height)).sqrt() * 20.0).ceil() / 20.0
}

/// Equal upright vessels for `liters`, none wider than `widest`.
fn vessels(
    family: &'static str,
    liters: f64,
    height: f64,
    (least, widest): (f64, f64),
) -> Vec<Machine> {
    let count = (1..=20_u32)
        .find(|n| round(liters / f64::from(*n), height) <= widest)
        .unwrap_or(20);
    let across = round(liters / f64::from(count), height).clamp(least, widest);
    let one = Machine {
        family,
        size: [across, across, height],
        seat: None,
    };
    vec![one; count as usize]
}

/// The tanks for `store` m³ that may stand in a room `high` meters high, from few large ones to
/// many small ones.
fn tanks(store: f64, high: f64) -> Vec<Vec<Machine>> {
    // Sixty centimeters over a tank to get in, and a tenth of its height for the air and the feet.
    let height = ((high - 0.6) * 4.0).floor() / 4.0;
    let height = height.clamp(1.0, 2.5);
    let area = store / (height * 0.9);
    let mut out = Vec::new();
    for count in 1..=6_u32 {
        for depth in [1.0, 1.5, 2.0] {
            let width = (area / f64::from(count) / depth * 10.0).ceil() / 10.0;
            // Not deeper than wide, unless it is the least there is.
            if width > 3.0 || (width < depth && depth > 1.0) {
                continue;
            }
            let one = Machine {
                family: "water_tank",
                size: [width.max(1.0), depth, height],
                seat: None,
            };
            out.push(vec![one; count as usize]);
        }
    }
    out
}

/// The space beside a boiler and a hot water store, in meters: for the valves, the strainer and the pump in the pipes to
/// the next machine, and where that does not fit just enough to stand.
const BESIDE_BOILER: [f64; 2] = [0.8, 0.1];

/// The machines of `plant` with their places in `room` on `storey`: the first set of tanks that
/// fits with all the rest, else the set that leaves the least out.
#[must_use]
pub fn lay(snapshot: &Snapshot, storey: ObjectId, room: &Entry, plant: &Plant) -> Vec<Machine> {
    let high = (room.top - room.base).max(0.0);
    let mut rest = Vec::new();
    if let Some(water) = &plant.water {
        rest.push(Machine {
            family: "booster_set",
            size: [0.6 + 0.3 * f64::from(water.pumps + 1), 0.7, 1.2],
            seat: None,
        });
    }
    if let Some(heating) = &plant.heating {
        let boiler = Machine {
            family: "boiler",
            size: [0.6, 0.45, 0.85],
            seat: None,
        };
        rest.extend(vec![boiler; heating.boilers as usize]);
        let tall = (high - 0.4).clamp(1.0, 1.8);
        rest.extend(vessels("hot_water_store", heating.store, tall, (0.5, 1.5)));
        rest.extend(vessels("expansion_vessel", heating.vessel, 1.0, (0.3, 1.0)));
    }
    let sets = plant.water.map_or_else(Vec::new, |w| tanks(w.store, high));
    let sets = if sets.is_empty() {
        vec![Vec::new()]
    } else {
        sets
    };
    let mut best: Option<(usize, Vec<Machine>)> = None;
    let tries = BESIDE_BOILER
        .iter()
        .flat_map(|beside| sets.iter().map(move |tanks| (*beside, tanks.clone())));
    for (beside, tanks) in tries {
        let mut all: Vec<Machine> = tanks.into_iter().chain(rest.iter().copied()).collect();
        let things: Vec<Thing> = all
            .iter()
            .map(|m| Thing {
                width: m.size[0],
                depth: m.size[1],
                front: if m.family == "boiler" { 0.8 } else { 0.6 },
                side: match m.family {
                    "water_tank" => 0.3,
                    "boiler" | "hot_water_store" => beside,
                    _ => 0.1,
                },
            })
            .collect();
        let seats = along_walls(snapshot, storey, room, &things);
        let left = seats.iter().filter(|s| s.is_none()).count();
        for (machine, seat) in all.iter_mut().zip(seats) {
            machine.seat = seat;
        }
        if best.as_ref().is_none_or(|(least, _)| left < *least) {
            best = Some((left, all));
        }
        if left == 0 {
            break;
        }
    }
    best.map_or_else(Vec::new, |(_, all)| all)
}

/// The rooms a plant may stand in: those named for it first, else those nobody stays in, each
/// with its storey.
#[must_use]
pub fn rooms(snapshot: &Snapshot) -> Vec<(ObjectId, Entry)> {
    const WORDS: [&str; 9] = [
        "kazan",
        "boiler",
        "hidrofor",
        "booster",
        "su deposu",
        "water tank",
        "plant",
        "tesisat",
        "pump",
    ];
    let mut found: Vec<(bool, f64, ObjectId, Entry)> = spatial::objects(snapshot, STOREY)
        .iter()
        .flat_map(|s| {
            let level = spatial::storey_elevation(snapshot, s);
            room::of_storey(snapshot, s.id)
                .into_iter()
                .map(move |e| (level, s.id, e))
        })
        .filter(|(.., e)| e.state() == State::Enclosed)
        .filter_map(|(level, storey, e)| {
            let name = crate::names::fold(&e.room.name);
            let named = WORDS.iter().any(|w| name.contains(w));
            let idle = matches!(use_of(&e.room.name), Use::Low | Use::Other);
            (named || idle).then_some((!named, level, storey, e))
        })
        .collect();
    found.sort_by(|a, b| (a.0).cmp(&b.0).then(a.1.total_cmp(&b.1)));
    found.into_iter().map(|(.., s, e)| (s, e)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_of_twenty_dwellings_gets_its_store_and_booster() {
        // 80 people, 150 liters a day, taps 18 m over the plant.
        let w = water(80.0, 20, 18.0, &Wanted::default());
        assert!((w.store - 12.0).abs() < 1.0e-9);
        assert!((w.flow - 4.8).abs() < 1.0e-9);
        assert!((w.head[0] - 35.7).abs() < 1.0e-9 && w.pumps == 2);
        // 4.8 m³/h by 45.7 m at 55 percent.
        assert!((w.power - 1.087).abs() < 0.01);
    }

    #[test]
    fn a_boiler_room_of_two_hundred_kilowatts() {
        let h = heating(180.0, 80.0, 18.0, &Wanted::default());
        // 1000 liters by 50 K in two hours.
        assert!((h.store - 1000.0).abs() < 1.0e-9 && (h.water - 29.075).abs() < 1.0e-9);
        assert_eq!(h.boilers, 3);
        // 2509 liters swell by 85 between 2.1 and 3.1 bar of a valve of 3.6 bar.
        assert!((h.bar[0] - 2.1).abs() < 1.0e-9 && (h.bar[1] - 3.6).abs() < 1.0e-9);
        assert!((345.0..355.0).contains(&h.vessel), "{}", h.vessel);
        assert!((h.air[0] - 753.5).abs() < 1.0);
    }
}
