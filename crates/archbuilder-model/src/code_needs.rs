//! What the regulations of Türkiye ask a building to have for the people and the cars it brings:
//! parking stalls by the use and the area of its units (Otopark Yönetmeliği, Ek-1), and a shelter
//! by its people (Sığınak Yönetmeliği, as changed on 7 November 2025). Beside it stands what the
//! model has. A unit is the rooms of one department, as for the shares of the plot; the use of a
//! unit is written down there or told from its name.
//!
//! The authority may ask for more parking, and the floor area it counts decides.

use std::collections::BTreeMap;

use arc_doc::Snapshot;
use serde::{Deserialize, Serialize};

use crate::building_code::{Use as Room, use_of};
use crate::land_shares::{self, Land};
use crate::names::plain;
use crate::targets::{self, Ratios, Unit};
use crate::{room, spatial, types};

/// The net shelter area for one person, in square meters.
const PER_PERSON: f64 = 1.0;
/// The smallest shelter, in square meters.
const SMALLEST: f64 = 20.0;
/// The floor area of one person outside dwellings, in square meters.
const PERSON_AREA: f64 = 20.0;
/// The least clear height of a shelter, in meters.
pub const SHELTER_HEIGHT: f64 = 2.4;
/// The area of a stall with the room to turn, in square meters.
const STALL_AREA: f64 = 20.0;

/// What a unit is used for, as far as the table of the regulation tells uses apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Usage {
    /// Told from the name of the unit.
    #[default]
    Auto,
    /// A dwelling.
    Dwelling,
    /// A shop or a bank.
    Shop,
    /// A food market.
    Market,
    /// An office.
    Office,
    /// A restaurant, a bakery or a coffee house.
    Restaurant,
    /// A hall for weddings or a club.
    Hall,
    /// A school.
    School,
    /// A dormitory or a nursery.
    Dormitory,
    /// A hospital.
    Hospital,
    /// A practice or a health center.
    Health,
    /// A place of worship.
    Worship,
    /// A public office.
    Public,
    /// A workshop or a store of goods.
    Industry,
}

impl Usage {
    /// Every use a unit can be given.
    pub const ALL: [Self; 14] = [
        Self::Auto,
        Self::Dwelling,
        Self::Shop,
        Self::Market,
        Self::Office,
        Self::Restaurant,
        Self::Hall,
        Self::School,
        Self::Dormitory,
        Self::Hospital,
        Self::Health,
        Self::Worship,
        Self::Public,
        Self::Industry,
    ];

    /// Whether nothing is written down.
    #[allow(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde passes a reference"
    )]
    #[must_use]
    pub fn is_auto(&self) -> bool {
        *self == Self::Auto
    }

    /// What it is called on a sheet.
    #[must_use]
    pub fn name(self, turkish: bool) -> &'static str {
        let (en, tr) = match self {
            Self::Auto => ("From its name", "Adından"),
            Self::Dwelling => ("Dwelling", "Konut"),
            Self::Shop => ("Shop or bank", "Dükkân, mağaza, banka"),
            Self::Market => ("Food market", "Market"),
            Self::Office => ("Office", "Büro"),
            Self::Restaurant => ("Restaurant", "Lokanta, kafe"),
            Self::Hall => ("Wedding hall or club", "Düğün salonu, kulüp"),
            Self::School => ("School", "Okul, kurs"),
            Self::Dormitory => ("Dormitory or nursery", "Yurt, kreş"),
            Self::Hospital => ("Hospital", "Hastane"),
            Self::Health => ("Health center", "Sağlık ocağı, muayenehane"),
            Self::Worship => ("Place of worship", "İbadet yeri"),
            Self::Public => ("Public office", "Kamu kurumu"),
            Self::Industry => ("Workshop or warehouse", "Atölye, depo"),
        };
        if turkish { tr } else { en }
    }

    /// The use told from `words`, a dwelling when they say nothing.
    fn told(words: &str) -> Self {
        let words = plain(words);
        [
            (Self::Market, &["market"][..]),
            (Self::Shop, &["shop", "dukkan", "magaza", "bank"]),
            (Self::Office, &["office", "ofis", "buro"]),
            (
                Self::Restaurant,
                &["restaurant", "lokanta", "restoran", "kafe", "cafe", "firin"],
            ),
            (Self::Hall, &["dugun", "wedding", "club", "kulub"]),
            (Self::School, &["school", "okul", "kurs"]),
            (Self::Dormitory, &["dormitory", "yurt", "kres", "nursery"]),
            (Self::Hospital, &["hospital", "hastane"]),
            (Self::Health, &["clinic", "klinik", "muayene", "saglik"]),
            (Self::Worship, &["mosque", "cami", "mescit", "church"]),
            (
                Self::Industry,
                &["workshop", "atolye", "imalat", "depo", "warehouse"],
            ),
        ]
        .into_iter()
        .find(|(_, of)| of.iter().any(|w| words.contains(w)))
        .map_or(Self::Dwelling, |(u, _)| u)
    }

    /// The square meters one stall is for, and whether every unit has one of its own at least.
    fn stall(self) -> (f64, bool) {
        match self {
            Self::Market => (40.0, false),
            Self::Restaurant => (30.0, false),
            Self::Hall => (20.0, false),
            Self::School => (300.0, false),
            Self::Dormitory => (400.0, false),
            Self::Hospital => (85.0, false),
            Self::Health => (125.0, false),
            Self::Worship => (100.0, false),
            Self::Public => (75.0, false),
            Self::Industry => (200.0, true),
            Self::Auto | Self::Dwelling | Self::Shop | Self::Office => (50.0, true),
        }
    }

    /// The stalls a unit of `gross` square meters brings, not yet rounded up.
    fn stalls(self, gross: f64) -> f64 {
        if self == Self::Dwelling {
            return match gross {
                g if g < 80.0 => 1.0 / 3.0,
                g if g < 120.0 => 0.5,
                g if g < 180.0 => 1.0,
                _ => 2.0,
            };
        }
        let (each, own) = self.stall();
        let stalls = gross / each;
        if own { stalls.max(1.0) } else { stalls }
    }
}

/// The units of one use together.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The use.
    pub usage: Usage,
    /// How many units.
    pub units: usize,
    /// Their gross area in square meters.
    pub gross: f64,
    /// The stalls they need, rounded up.
    pub stalls: usize,
    /// The people the shelter counts for them.
    pub people: usize,
}

/// The shelter a building needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Shelter {
    /// The people it is for.
    pub people: usize,
    /// The net area without toilets and kitchen, in square meters.
    pub area: f64,
    /// The toilets, half of them for women.
    pub toilets: usize,
    /// Whether it needs a kitchen niche of 2.30 square meters and a second way out.
    pub large: bool,
    /// The outside air of the filtered ventilation, in cubic meters an hour.
    pub air: f64,
}

/// What the building needs and what the model has.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Needs {
    /// The units by use.
    pub rows: Vec<Row>,
    /// The stalls all uses need together.
    pub stalls: usize,
    /// How many of these have a charging point.
    pub charging: usize,
    /// The floor area for the stalls with the room to turn, in square meters.
    pub parking_area: f64,
    /// The stalls of the model.
    pub has_stalls: usize,
    /// The shelter; `None` when the building needs none.
    pub shelter: Option<Shelter>,
    /// The net area of the rooms of the model that are called a shelter, in square meters.
    pub has_shelter: f64,
    /// The lowest clear height of these rooms that is below what a shelter needs.
    pub low: Option<f64>,
}

/// The least whole number that is not below `value`, forgiving the error of sums of thirds.
fn up(value: f64) -> usize {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a small positive number"
    )]
    let whole = (value - 1e-6).ceil().max(0.0) as usize;
    whole
}

/// The people of a dwelling with `rooms` rooms beside the living room.
fn people_of(rooms: usize) -> usize {
    match rooms {
        0 | 1 => 2,
        2 => 3,
        _ => 4,
    }
}

/// The shelter for `people`.
#[allow(clippy::cast_precision_loss, reason = "a number of people")]
fn shelter(people: usize) -> Shelter {
    let area = (people as f64 * PER_PERSON).max(SMALLEST);
    let pairs = (people / 100 + usize::from(people % 100 > 50)).max(1);
    let air = match people {
        0..=50 => 1.8,
        51..=150 => 3.0,
        _ => 4.5,
    };
    Shelter {
        people,
        area,
        toilets: pairs * 2,
        large: area > 100.0,
        air: air * people as f64,
    }
}

/// Whether a building of `dwellings` and `other` units with `floor` square meters needs a shelter.
fn needs_shelter(dwellings: usize, other: usize, floor: f64) -> bool {
    dwellings >= 10 || (other > 0 && floor >= 1500.0)
}

/// What the model needs, from its `units` and `ratios`.
#[must_use]
pub fn of(snapshot: &Snapshot, units: &[Unit], ratios: &Ratios, land: &Land) -> Needs {
    let mut found: BTreeMap<Usage, (usize, f64, f64, f64)> = BTreeMap::new();
    for unit in units.iter().filter(|u| !u.name.is_empty()) {
        let entry = land.entry(&unit.name);
        if entry.common || is_shelter(&unit.name) {
            continue;
        }
        let usage = match entry.usage {
            Usage::Auto => Usage::told(&format!("{} {}", unit.name, entry.kind)),
            given => given,
        };
        let row = found.entry(usage).or_default();
        row.0 += 1;
        row.1 += unit.gross;
        row.2 += usage.stalls(unit.gross);
        #[allow(clippy::cast_precision_loss, reason = "a number of people")]
        let people = if usage == Usage::Dwelling {
            people_of(living_rooms(snapshot, unit)) as f64
        } else {
            unit.gross / PERSON_AREA
        };
        row.3 += people;
    }
    let rows: Vec<Row> = found
        .into_iter()
        .map(|(usage, (units, gross, stalls, people))| Row {
            usage,
            units,
            gross,
            stalls: up(stalls),
            people: up(people),
        })
        .collect();
    let stalls: usize = rows.iter().map(|r| r.stalls).sum();
    let dwellings = rows
        .iter()
        .filter(|r| r.usage == Usage::Dwelling)
        .map(|r| r.units)
        .sum();
    let units: usize = rows.iter().map(|r| r.units).sum();
    let people = rows.iter().map(|r| r.people).sum();
    let (has_shelter, low) = shelters(snapshot);
    #[allow(clippy::cast_precision_loss, reason = "a number of stalls")]
    let area = stalls as f64 * STALL_AREA;
    Needs {
        stalls,
        charging: if stalls >= 20 { stalls.div_ceil(20) } else { 0 },
        parking_area: area,
        has_stalls: ratios.stalls,
        shelter: needs_shelter(dwellings, units - dwellings, ratios.counted())
            .then(|| shelter(people)),
        has_shelter,
        low,
        rows,
    }
}

/// [`of`] the whole model.
#[must_use]
pub fn needs(snapshot: &Snapshot) -> Needs {
    let wanted = targets::Targets::of(snapshot);
    let ratios = targets::ratios(snapshot, &wanted);
    of(snapshot, &targets::units(snapshot), &ratios, &wanted.land)
}

fn is_shelter(name: &str) -> bool {
    let name = plain(name);
    ["siginak", "shelter"].iter().any(|w| name.contains(w))
}

/// The rooms of a dwelling beside its living room, its kitchen and what nobody stays in.
fn living_rooms(snapshot: &Snapshot, unit: &Unit) -> usize {
    unit.rooms
        .iter()
        .filter_map(|id| spatial::get(snapshot, *id))
        .filter(|o| {
            let name = types::text(&o.values, types::room::NAME).unwrap_or_default();
            match use_of(name) {
                Room::Bedroom => true,
                Room::Other => {
                    let name = plain(name);
                    ["oda", "room", "study", "calisma"]
                        .iter()
                        .any(|w| name.contains(w))
                }
                _ => false,
            }
        })
        .count()
}

/// The net area of the rooms called a shelter, and the lowest height that is too low.
fn shelters(snapshot: &Snapshot) -> (f64, Option<f64>) {
    let mut area = 0.0;
    let mut low: Option<f64> = None;
    for storey in spatial::objects(snapshot, types::STOREY) {
        for entry in room::of_storey(snapshot, storey.id) {
            if !is_shelter(&entry.room.name) {
                continue;
            }
            area += room::net_area(snapshot, &entry).unwrap_or(0.0);
            let clear = room::shape(snapshot, &entry).and_then(|s| Some(s.flat_top()? - s.base));
            if let Some(clear) = clear.filter(|h| *h < SHELTER_HEIGHT - 1e-6) {
                low = Some(low.map_or(clear, |l| l.min(clear)));
            }
        }
    }
    (area, low)
}

/// The use written down for `department` in `land`, or the one told from its name.
#[must_use]
pub fn usage_of(land: &Land, department: &str) -> (Usage, Usage) {
    let entry: land_shares::Entry = land.entry(department);
    let told = Usage::told(&format!("{department} {}", entry.kind));
    (entry.usage, told)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stalls_follow_the_table_of_the_regulation() {
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} {b}");
        near(Usage::Dwelling.stalls(79.0), 1.0 / 3.0);
        near(Usage::Dwelling.stalls(80.0), 0.5);
        near(Usage::Dwelling.stalls(120.0), 1.0);
        near(Usage::Dwelling.stalls(180.0), 2.0);
        near(Usage::Shop.stalls(30.0), 1.0);
        near(Usage::Office.stalls(120.0), 2.4);
        near(Usage::Market.stalls(100.0), 2.5);
        // Three small dwellings share one stall; a fourth asks for a second one.
        assert_eq!(up(3.0 * (1.0 / 3.0)), 1);
        assert_eq!(up(4.0 / 3.0), 2);
    }

    #[test]
    fn a_shelter_is_asked_for_from_ten_dwellings_or_by_the_floor_area() {
        assert!(!needs_shelter(9, 0, 5000.0));
        assert!(needs_shelter(10, 0, 800.0));
        assert!(!needs_shelter(9, 2, 1499.0));
        assert!(needs_shelter(0, 1, 1500.0));
        let small = shelter(12);
        assert_eq!((small.area, small.toilets, small.large), (20.0, 2, false));
        let large = shelter(160);
        assert_eq!((large.area, large.toilets, large.large), (160.0, 4, true));
        assert_eq!(shelter(150).toilets, 2);
        assert_eq!((people_of(1), people_of(2), people_of(5)), (2, 3, 4));
    }

    #[test]
    fn the_use_is_told_from_the_name() {
        assert_eq!(Usage::told("Daire 3"), Usage::Dwelling);
        assert_eq!(Usage::told("Dükkân 1"), Usage::Shop);
        assert_eq!(Usage::told("Z1 Ofis"), Usage::Office);
        assert_eq!(Usage::told("Süpermarket"), Usage::Market);
    }
}
