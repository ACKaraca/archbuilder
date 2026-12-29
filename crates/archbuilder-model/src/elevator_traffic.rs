//! How well elevators serve a building: the round trip of a car that leaves the entrance full in
//! the morning, the share of the people carried in five minutes and the interval between cars, as
//! the classic up-peak calculation has them, with the rated load by the area of the car, the motor
//! and the loads on the floor of the pit as EN 81-20 counts them.
//!
//! Nothing here is stored: it is worked out from the storeys, their rooms and the elevators.
//!
//! shortcut: the storeys under the entrance and traffic between storeys are left out; add a
//! simulation when towers with sky lobbies or groups of zones are designed.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::building_code::{Use, use_of};
use crate::types::{self, ELEVATOR};
use crate::{elevator, loads, room, spatial};

/// The weight of a kilogram, in newtons.
const GRAVITY: f64 = 9.81;
/// What a person weighs, in kilograms.
const PERSON: f64 = 75.0;
/// How full a car leaves the entrance.
const FILLED: f64 = 0.8;

/// The rated loads in kilograms and the largest area of a car for each (EN 81-20, table 6).
const LOADS: [(f64, f64); 27] = [
    (180.0, 0.58),
    (225.0, 0.70),
    (300.0, 0.90),
    (375.0, 1.10),
    (400.0, 1.17),
    (450.0, 1.30),
    (525.0, 1.45),
    (600.0, 1.60),
    (630.0, 1.66),
    (675.0, 1.75),
    (750.0, 1.90),
    (800.0, 2.00),
    (825.0, 2.05),
    (900.0, 2.20),
    (975.0, 2.35),
    (1000.0, 2.40),
    (1050.0, 2.50),
    (1125.0, 2.65),
    (1200.0, 2.80),
    (1250.0, 2.90),
    (1275.0, 2.95),
    (1350.0, 3.10),
    (1425.0, 3.25),
    (1500.0, 3.40),
    (1600.0, 3.56),
    (2000.0, 4.20),
    (2500.0, 5.00),
];

/// The least rated load of a car of `area` square meters, in kilograms.
#[must_use]
pub fn rated_load(area: f64) -> f64 {
    LOADS
        .iter()
        .find(|(_, most)| area <= most + 1.0e-6)
        .map_or_else(
            || 2500.0 + ((area - 5.0) / 0.16 - 1.0e-6).ceil() * 100.0,
            |(load, _)| *load,
        )
}

/// The people a car of the rated load `load` takes.
#[must_use]
pub fn persons(load: f64) -> f64 {
    (load / PERSON).floor()
}

/// What the building is used as; it decides how much its elevators have to carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Purpose {
    /// Dwellings.
    #[default]
    Dwellings,
    /// Offices.
    Offices,
    /// A hotel.
    Hotel,
    /// A hospital.
    Hospital,
}

impl Purpose {
    /// The least share of the people carried in five minutes and the longest interval in seconds.
    #[must_use]
    pub fn wanted(self) -> (f64, f64) {
        match self {
            Self::Dwellings => (0.06, 80.0),
            Self::Offices => (0.12, 30.0),
            Self::Hotel => (0.12, 40.0),
            Self::Hospital => (0.10, 45.0),
        }
    }
}

/// How the cars move.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drive {
    /// The speed, in meters a second.
    pub speed: f64,
    /// The acceleration, in meters a second squared.
    pub acceleration: f64,
    /// The time the doors take to open and close at a stop, in seconds.
    pub doors: f64,
    /// The time a person takes to get in or out.
    pub person: f64,
}

impl Default for Drive {
    fn default() -> Self {
        Self {
            speed: 1.0,
            acceleration: 0.7,
            doors: 6.0,
            person: 1.2,
        }
    }
}

/// A storey over the entrance that is served.
#[derive(Debug, Clone, PartialEq)]
pub struct Served {
    /// The storey.
    pub storey: ObjectId,
    /// Its name.
    pub name: String,
    /// Its elevation, in meters.
    pub elevation: f64,
    /// The people on it.
    pub people: f64,
}

/// An elevator of the building.
#[derive(Debug, Clone, PartialEq)]
pub struct Car {
    /// Its record.
    pub id: ObjectId,
    /// Its name.
    pub name: String,
    /// The rated load by the area of its car, in kilograms.
    pub load: f64,
    /// The elevations of its stops.
    pub stops: Vec<f64>,
}

/// What a building has: the elevation of its entrance, the storeys over it and the elevators that
/// stop there.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Building {
    /// The entrance storey.
    pub entrance: Option<Served>,
    /// The storeys over it from the bottom up.
    pub storeys: Vec<Served>,
    /// The elevators.
    pub cars: Vec<Car>,
}

/// The people that live or work on `storey`: one more than the bedrooms for every kitchen, or
/// what the rooms say, or one on every ten square meters.
pub(crate) fn people(
    snapshot: &Snapshot,
    storey: ObjectId,
    spaces: &BTreeMap<ObjectId, (ObjectId, loads::Space)>,
) -> f64 {
    let (mut said, mut area) = (0.0, 0.0);
    let (mut bedrooms, mut kitchens) = (0.0, 0.0_f64);
    for entry in room::of_storey(snapshot, storey) {
        let written = spaces.get(&entry.id).and_then(|(_, s)| s.people);
        #[allow(clippy::cast_precision_loss, reason = "people of a room")]
        if let Some(count) = written {
            said += count as f64;
        }
        match use_of(&entry.room.name) {
            Use::Bedroom => bedrooms += 1.0,
            Use::Kitchen => kitchens += 1.0,
            Use::Other if written.is_none() => area += entry.area().unwrap_or(0.0),
            _ => {}
        }
    }
    if bedrooms > 0.0 {
        bedrooms + kitchens.max(1.0)
    } else if said > 0.0 {
        said
    } else {
        (area / 10.0).round()
    }
}

/// The building with the most elevators as the model has it.
#[must_use]
pub fn of(snapshot: &Snapshot) -> Building {
    let spaces = loads::spaces(snapshot);
    let mut best = Building::default();
    for building in spatial::buildings(snapshot) {
        let served = |s: &spatial::StoreyLevel| Served {
            storey: s.storey.id,
            name: types::text(&s.storey.values, types::storey::NAME)
                .unwrap_or_default()
                .to_owned(),
            elevation: s.elevation(),
            people: people(snapshot, s.storey.id, &spaces),
        };
        let all = spatial::storeys(snapshot, building.id);
        let own: Vec<ObjectId> = all.iter().map(|s| s.storey.id).collect();
        let mut storeys: Vec<Served> = all
            .iter()
            .filter(|s| s.elevation() > -0.5)
            .map(served)
            .collect();
        storeys.sort_by(|a, b| a.elevation.total_cmp(&b.elevation));
        let cars: Vec<Car> = spatial::objects(snapshot, ELEVATOR)
            .iter()
            .filter(|o| o.header.owner.is_some_and(|s| own.contains(&s)))
            .filter_map(|o| {
                let d = elevator::derived(snapshot, o)?;
                d.elevator.conveyor.is_none().then(|| Car {
                    id: o.id,
                    name: types::text(&o.values, types::elevator::NAME)
                        .unwrap_or_default()
                        .to_owned(),
                    load: rated_load(d.elevator.car[0] * d.elevator.car[1]),
                    stops: d.stops.iter().map(|s| s.elevation).collect(),
                })
            })
            .collect();
        if best.entrance.is_none() || cars.len() > best.cars.len() {
            let entrance = (!storeys.is_empty()).then(|| storeys.remove(0));
            // A roof nobody stops at is no storey to serve.
            storeys.retain(|s| {
                s.people > 0.0
                    || cars
                        .iter()
                        .any(|c| c.stops.iter().any(|e| (e - s.elevation).abs() < 0.01))
            });
            best = Building {
                entrance,
                storeys,
                cars,
            };
        }
    }
    best
}

/// How a group of cars serves a building.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Traffic {
    /// The people over the entrance.
    pub people: f64,
    /// The people in a car that leaves the entrance.
    pub filled: f64,
    /// The stops it is likely to make.
    pub stops: f64,
    /// The storey it is likely to turn at, counted from the entrance.
    pub highest: f64,
    /// The time until it is back, in seconds.
    pub round_trip: f64,
    /// The time between two cars.
    pub interval: f64,
    /// The share of the people carried in five minutes.
    pub carried: f64,
    /// The time from the entrance to the top without a stop.
    pub to_top: f64,
}

/// The time to go `far` meters from stop to stop, in seconds.
fn flight(far: f64, drive: &Drive) -> f64 {
    let (v, a) = (drive.speed, drive.acceleration);
    if far >= v * v / a {
        far / v + v / a
    } else {
        2.0 * (far / a).sqrt()
    }
}

/// The traffic of cars for the rated loads `cars`, in kilograms, that go from the elevation
/// `entrance` to `storeys` (elevation and people, from the bottom up); `None` when there is
/// nobody to carry or nothing to carry them.
#[must_use]
pub fn traffic(
    entrance: f64,
    storeys: &[(f64, f64)],
    cars: &[f64],
    drive: &Drive,
) -> Option<Traffic> {
    let people: f64 = storeys.iter().map(|s| s.1.max(0.0)).sum();
    let top = storeys.last()?.0 - entrance;
    let sound = [drive.speed, drive.acceleration]
        .iter()
        .all(|v| v.is_finite() && *v > 0.0);
    if people <= 0.0 || top <= 0.0 || cars.is_empty() || !sound {
        return None;
    }
    let number = |n: usize| f64::from(u32::try_from(n).unwrap_or(u32::MAX));
    let count = number(cars.len());
    let filled = FILLED * cars.iter().map(|l| persons(*l)).sum::<f64>() / count;
    let floors = number(storeys.len());
    let missed = |share: f64| (1.0 - share).max(0.0).powf(filled);
    let stops = floors
        - storeys
            .iter()
            .map(|s| missed(s.1.max(0.0) / people))
            .sum::<f64>();
    // The chance that nobody goes over a storey is that everybody goes up to it.
    let mut below = 0.0;
    let mut highest = floors;
    for s in &storeys[..storeys.len() - 1] {
        below += s.1.max(0.0) / people;
        highest -= below.min(1.0).powf(filled);
    }
    let storey = top / floors;
    let passing = storey / drive.speed;
    // Each stop costs a flight of one storey and the doors, less the time to pass by.
    let stopping = flight(storey, drive) + drive.doors - passing;
    let round_trip =
        2.0 * highest * passing + (stops + 1.0) * stopping + 2.0 * filled * drive.person;
    Some(Traffic {
        people,
        filled,
        stops,
        highest,
        round_trip,
        interval: round_trip / count,
        carried: 300.0 * count * filled / round_trip / people,
        to_top: flight(top, drive),
    })
}

/// What a car asks of the building.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Forces {
    /// The motor of a car with a counterweight, in kilowatts.
    pub motor: f64,
    /// The load of the buffers of the car on the floor of the pit, in kilonewtons.
    pub car: f64,
    /// The load of the buffers of the counterweight.
    pub counterweight: f64,
}

/// What a car of the rated load `load` that weighs `own` kilograms asks at `speed`: half the load
/// is balanced, 60 % of the motor's work lifts it, and the buffers take four times the weight.
#[must_use]
pub fn forces(load: f64, own: f64, speed: f64) -> Forces {
    let kilo = GRAVITY / 1000.0;
    Forces {
        motor: 0.5 * load * kilo * speed / 0.6,
        car: 4.0 * kilo * (own + load),
        counterweight: 4.0 * kilo * (own + 0.5 * load),
    }
}

/// The usual weight of an empty car with its frame and doors for the rated load `load`, in
/// kilograms.
#[must_use]
pub fn usual_weight(load: f64) -> f64 {
    ((0.8 * load + 300.0) / 50.0).round() * 50.0
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "test code")]
mod tests {
    use super::*;

    #[test]
    fn a_car_is_rated_by_its_area() {
        // The usual cars: 1.1 x 1.4 m for 630 kg and 1.1 x 2.1 m for 1000 kg.
        assert!((rated_load(1.1 * 1.4) - 600.0).abs() < 31.0);
        assert!((rated_load(1.1 * 2.1) - 975.0).abs() < 1e-9);
        assert!((persons(630.0) - 8.0).abs() < 1e-9);
        assert!((rated_load(5.16) - 2600.0).abs() < 1e-9);
    }

    #[test]
    fn ten_equal_storeys_take_the_stops_and_the_turn_of_the_formulas() {
        let storeys: Vec<(f64, f64)> = (1..=10).map(|k| (3.3 * f64::from(k), 60.0)).collect();
        let drive = Drive {
            speed: 1.6,
            acceleration: 0.8,
            ..Drive::default()
        };
        // Four cars for 13 people, 80 % full: 10.4 people.
        let t = traffic(0.0, &storeys, &[1000.0; 4], &drive).unwrap();
        let stops = 10.0 * (1.0 - 0.9_f64.powf(10.4));
        let highest = 10.0
            - (1..10)
                .map(|k| (f64::from(k) / 10.0).powf(10.4))
                .sum::<f64>();
        assert!((t.stops - stops).abs() < 1e-9 && (t.highest - highest).abs() < 1e-9);
        assert!((6.6..6.8).contains(&t.stops) && (9.4..9.6).contains(&t.highest));
        assert!((t.interval - t.round_trip / 4.0).abs() < 1e-9);
        // The people in a car, four cars, by the round trips in five minutes.
        let expected = 300.0 / t.round_trip * 4.0 * 10.4 / 600.0;
        assert!((t.carried - expected).abs() < 1e-9);
        assert!((110.0..140.0).contains(&t.round_trip), "{}", t.round_trip);
        assert_eq!(traffic(0.0, &storeys, &[], &drive), None);
        assert_eq!(traffic(0.0, &[(3.0, 0.0)], &[630.0], &drive), None);
    }

    #[test]
    fn people_high_up_make_the_car_turn_later() {
        let low = traffic(
            0.0,
            &[(3.0, 90.0), (6.0, 10.0)],
            &[630.0],
            &Drive::default(),
        )
        .unwrap();
        let high = traffic(
            0.0,
            &[(3.0, 10.0), (6.0, 90.0)],
            &[630.0],
            &Drive::default(),
        )
        .unwrap();
        assert!(low.highest < high.highest);
        assert!((flight(0.5, &Drive::default()) - 2.0 * (0.5_f64 / 0.7).sqrt()).abs() < 1e-9);
        let f = forces(630.0, usual_weight(630.0), 1.0);
        assert!((4.0..6.5).contains(&f.motor) && f.car > f.counterweight);
    }
}
