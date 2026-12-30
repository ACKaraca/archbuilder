//! The air of closed car parks: what they need every day and to clear smoke, the fans that take
//! the used air at one end and bring fresh air at the other, the jet fans that push it along under
//! the ceiling, and the carbon monoxide detectors. Nothing is stored.
//!
//! The smoke figures are those of the Turkish rules for the fire safety of buildings of 2007 and
//! of 2026; the latter apply from 2028.

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::family::loaded::{self, Component};
use crate::fire_water::{self, spread, wall_places};
use crate::gas::ifc_of;
use crate::low_voltage::{Use, use_of};
use crate::room::{Entry, State};
use crate::spatial;
use crate::types::{COMPONENT, STOREY};
use crate::ventilation::HOURLY;

type P = [f64; 2];

/// How often an hour the air is changed every day.
pub const CHANGES: f64 = 6.0;
/// The least and the greatest number of changes asked for.
pub const CHANGES_RANGE: (f64, f64) = (1.0, 30.0);
/// The most air of a fan, in cubic meters an hour.
const FAN: f64 = 36_000.0;
/// The floor a jet fan pushes the air over, in square meters, and the farthest it reaches, in
/// meters.
const JET: (f64, f64) = (300.0, 25.0);
/// The floor a detector watches, in square meters.
const DETECTOR: f64 = 300.0;

/// Whose figures the smoke is cleared by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Rule {
    /// The rules of 2007: ten changes an hour above 2000 square meters.
    #[default]
    Of2007,
    /// The rules of 2026, in force from 2028: 300 liters a minute for each square meter above
    /// 1000 square meters.
    Of2026,
}

impl Rule {
    /// The floor of all car parks above which smoke is cleared by fans, in square meters.
    #[must_use]
    pub const fn threshold(self) -> f64 {
        match self {
            Self::Of2007 => 2000.0,
            Self::Of2026 => 1000.0,
        }
    }

    /// The air that clears a floor of `area` and `volume`, in cubic meters an hour.
    fn smoke(self, area: f64, volume: f64) -> f64 {
        match self {
            Self::Of2007 => 10.0 * volume,
            Self::Of2026 => 0.3 * 60.0 * area,
        }
    }
}

/// The air of a car park, in cubic meters an hour.
#[derive(Debug, Clone, PartialEq)]
pub struct Garage {
    /// The room.
    pub room: ObjectId,
    /// Its storey.
    pub storey: ObjectId,
    /// Its number and name.
    pub name: String,
    /// Its floor area.
    pub area: f64,
    /// Its volume.
    pub volume: f64,
    /// The air for every day.
    pub daily: f64,
    /// The air to clear smoke; absent when the car parks are too small to need it.
    pub smoke: Option<f64>,
    /// What its fans take out.
    pub extracted: f64,
    /// What its fans bring in.
    pub supplied: f64,
    /// Its jet fans.
    pub jets: usize,
    /// Its detectors of carbon monoxide.
    pub detectors: usize,
}

impl Garage {
    /// The larger of the two flows.
    #[must_use]
    pub fn needs(&self) -> f64 {
        self.daily.max(self.smoke.unwrap_or(0.0))
    }

    /// What is still to be taken out and brought in; a twentieth less does.
    #[must_use]
    pub fn lacks(&self) -> [f64; 2] {
        [self.extracted, self.supplied].map(|have| {
            if have >= self.needs() * 0.95 {
                0.0
            } else {
                self.needs() - have
            }
        })
    }

    /// Whether anything is missing.
    #[must_use]
    pub fn lacking(&self) -> bool {
        self.lacks().iter().any(|v| *v > 0.0)
            || self.detectors == 0
            || (self.jets == 0 && self.area > JET.0)
    }
}

/// What a thing to place is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// A fan that takes this much air out, in cubic meters an hour.
    Extract(f64),
    /// A fan that brings this much air in.
    Supply(f64),
    /// A jet fan.
    Jet,
    /// A detector of carbon monoxide.
    Detector,
}

/// A thing to place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placing {
    /// What it is.
    pub kind: Kind,
    /// Its storey.
    pub storey: ObjectId,
    /// Its middle in plan, or its place on the wall.
    pub at: P,
    /// The way it blows, or the direction into the room at a wall.
    pub way: P,
}

/// The car parks of the project with what they have.
fn read(snapshot: &Snapshot) -> Vec<(Garage, Entry)> {
    let mut out = Vec::new();
    for storey in spatial::objects(snapshot, STOREY) {
        let rooms = crate::room::of_storey(snapshot, storey.id);
        let garages: Vec<Entry> = rooms
            .into_iter()
            .filter(|e| e.state() == State::Enclosed && use_of(e) == Use::Garage)
            .collect();
        if garages.is_empty() {
            continue;
        }
        let there: Vec<(P, String, f64)> = spatial::children(snapshot, COMPONENT, storey.id)
            .iter()
            .filter_map(|o| Component::of(o))
            .filter(|c| !crate::phase::is_demolished(snapshot, c.id))
            .filter_map(|c| {
                let named = ifc_of(snapshot, &c)?;
                let (_, numbers) = loaded::connectors(snapshot, &c);
                let flow = numbers.get("flow").copied().unwrap_or(0.0) * HOURLY;
                let half = |key: &str| numbers.get(key).copied().unwrap_or(0.0) / 2.0;
                let (w, d) = (half("Width"), half("Depth"));
                let (s, k) = c.rotation.sin_cos();
                let middle = [c.origin[0] + k * w - s * d, c.origin[1] + s * w + k * d];
                Some((middle, named, flow))
            })
            .collect();
        for entry in garages {
            let (Some(area), Some(volume)) = (entry.area(), entry.volume()) else {
                continue;
            };
            let boundary = entry.footprint.boundary();
            let mine = |kind: &str| {
                there
                    .iter()
                    .filter(|(at, named, _)| named == kind && boundary.contains(*at))
                    .map(|(.., flow)| *flow)
                    .collect::<Vec<f64>>()
            };
            let garage = Garage {
                room: entry.id,
                storey: storey.id,
                name: [entry.room.number.as_deref().unwrap_or(""), &entry.room.name]
                    .join(" ")
                    .trim()
                    .to_owned(),
                area,
                volume,
                daily: 0.0,
                smoke: None,
                extracted: mine("GARAGEEXTRACT").iter().sum(),
                supplied: mine("GARAGESUPPLY").iter().sum(),
                jets: mine("JETFAN").len(),
                detectors: mine("COSENSOR").len(),
            };
            out.push((garage, entry));
        }
    }
    out
}

/// The car parks of the project with what they have, storey by storey; [`asked`] tells what they
/// need.
#[must_use]
pub fn garages(snapshot: &Snapshot) -> Vec<Garage> {
    read(snapshot).into_iter().map(|(g, _)| g).collect()
}

/// `garages` with the air they need for `changes` an hour and by `rule`.
#[must_use]
pub fn asked(mut garages: Vec<Garage>, changes: f64, rule: Rule) -> Vec<Garage> {
    let all: f64 = garages.iter().map(|g| g.area).sum();
    for g in &mut garages {
        g.daily = changes * g.volume;
        g.smoke = (all > rule.threshold()).then(|| rule.smoke(g.area, g.volume));
    }
    garages
}

/// `count` of `places`, each as far as possible from the ones before it.
fn scattered(places: &[(P, P)], count: usize) -> Vec<(P, P)> {
    let mut out: Vec<(P, P)> = places.first().copied().into_iter().collect();
    while out.len() < count.min(places.len()) {
        let near = |p: P| {
            out.iter()
                .map(|(q, _)| (p[0] - q[0]).hypot(p[1] - q[1]))
                .fold(f64::INFINITY, f64::min)
        };
        let next = places
            .iter()
            .max_by(|a, b| near(a.0).total_cmp(&near(b.0)))
            .copied();
        let Some(next) = next else { break };
        out.push(next);
    }
    out
}

/// What the car parks lack.
#[must_use]
pub fn plan(snapshot: &Snapshot, changes: f64, rule: Rule) -> Vec<Placing> {
    let (garages, entries): (Vec<Garage>, Vec<Entry>) = read(snapshot).into_iter().unzip();
    asked(garages, changes, rule)
        .iter()
        .zip(&entries)
        .flat_map(|(garage, entry)| {
            let taken = fire_water::taken(snapshot, garage.storey);
            missing(garage, entry, &taken)
        })
        .collect()
}

fn missing(garage: &Garage, entry: &Entry, taken: &[(P, f64)]) -> Vec<Placing> {
    let boundary = entry.footprint.boundary();
    let ring = &entry.footprint.polygon;
    // The air goes along the longer side of the room.
    let turn = fire_water::longest_edge(ring);
    let (s, c) = turn.sin_cos();
    let side = |d: P| {
        let along = ring.iter().map(|p| p[0] * d[0] + p[1] * d[1]);
        along.clone().fold(f64::NEG_INFINITY, f64::max) - along.fold(f64::INFINITY, f64::min)
    };
    let way = if side([c, s]) >= side([-s, c]) {
        [c, s]
    } else {
        [-s, c]
    };
    let mut walls = wall_places(entry, taken);
    // Along the way of the air; a place on the end wall before one beside it.
    let along =
        |(p, n): &(P, P)| p[0] * way[0] + p[1] * way[1] - 0.5 * (n[0] * way[0] + n[1] * way[1]);
    walls.sort_by(|a, b| along(b).total_cmp(&along(a)));
    let mut out = Vec::new();
    let mut put = |kind: Kind, at: P, way: P| {
        out.push(Placing {
            kind,
            storey: garage.storey,
            at,
            way,
        });
    };
    let [extract, supply] = garage.lacks();
    for (flow, out_of) in [(extract, true), (supply, false)] {
        if flow <= 0.0 || walls.is_empty() {
            continue;
        }
        let mut count = 1;
        let mut each = flow;
        while each > FAN && count < (walls.len() / 2).max(1) {
            count += 1;
            #[allow(clippy::cast_precision_loss, reason = "the fans of a room")]
            let n = count as f64;
            each = flow / n;
        }
        for _ in 0..count {
            let (at, inward) = if out_of {
                walls.remove(0)
            } else if let Some(last) = walls.pop() {
                last
            } else {
                break;
            };
            let kind = if out_of {
                Kind::Extract(each)
            } else {
                Kind::Supply(each)
            };
            put(kind, at, inward);
        }
    }
    if garage.jets == 0 && garage.area > JET.0 {
        for at in spread(&boundary, JET.1, JET.0) {
            put(Kind::Jet, at, way);
        }
    }
    if garage.detectors == 0 {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the detectors of a room"
        )]
        let count = (garage.area / DETECTOR).ceil().clamp(1.0, 200.0) as usize;
        for (at, inward) in scattered(&walls, count) {
            put(Kind::Detector, at, inward);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke_is_cleared_by_the_rule_that_is_asked_for() {
        // 1500 square meters, 3 m high.
        assert!((Rule::Of2007.smoke(1500.0, 4500.0) - 45_000.0).abs() < 1.0e-9);
        assert!((Rule::Of2026.smoke(1500.0, 4500.0) - 27_000.0).abs() < 1.0e-9);
        assert!(Rule::Of2007.threshold() > Rule::Of2026.threshold());
    }
}
