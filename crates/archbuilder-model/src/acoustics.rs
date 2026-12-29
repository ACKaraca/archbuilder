//! How long a sound rings in a room: worked out from its volume and from what covers its floor,
//! walls and ceiling, beside the times DIN 18041 wants for speech, teaching, music and sport and
//! the least absorption it wants where people only pass or work. The coverings are read from the
//! finishes of the room; nothing else is stored.

use std::sync::Arc;

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::finish;
use crate::names::fold;
use crate::room::{self, State};
use crate::spatial;
use crate::types::STOREY;

/// The middles of the octaves, in hertz.
pub const OCTAVES: [u16; 6] = [125, 250, 500, 1000, 2000, 4000];
/// What the air takes for each cubic meter, four times its damping, in 1/m.
const AIR: [f64; 6] = [0.0004, 0.0012, 0.0024, 0.004, 0.0076, 0.0232];
/// What a person on a chair absorbs, in square meters.
const PERSON: [f64; 6] = [0.15, 0.3, 0.4, 0.45, 0.45, 0.45];

coded! {
    /// What covers a surface.
    Cover {
        /// Plaster and paint.
        #[default]
        Plaster = 0, "plaster";
        /// Bare or painted concrete.
        Concrete = 1, "concrete";
        /// Bare brick.
        Brick = 2, "brick";
        /// Tiles and stone.
        Tile = 3, "tile";
        /// Parquet and laminate laid on a slab.
        Parquet = 4, "parquet";
        /// Vinyl, linoleum and rubber.
        Vinyl = 5, "vinyl";
        /// Thin carpet.
        Carpet = 6, "carpet";
        /// Thick carpet on a pad.
        ThickCarpet = 7, "thick_carpet";
        /// Gypsum boards on studs.
        Gypsum = 8, "gypsum";
        /// Wood panels on battens.
        WoodPanel = 9, "wood_panel";
        /// Glass.
        Glass = 10, "glass";
        /// A hung ceiling of mineral fiber.
        MineralCeiling = 11, "mineral_ceiling";
        /// Perforated gypsum boards with a felt behind.
        Perforated = 12, "perforated";
        /// Sound-absorbing panels 5 cm thick.
        Panel = 13, "panel";
        /// A heavy curtain in folds.
        Curtain = 14, "curtain";
    }
}

impl Cover {
    /// The part of the sound it takes in each of [`OCTAVES`]: common values of textbooks.
    #[must_use]
    pub const fn takes(self) -> [f64; 6] {
        match self {
            Self::Plaster => [0.02, 0.02, 0.03, 0.03, 0.04, 0.05],
            Self::Concrete => [0.01, 0.01, 0.02, 0.02, 0.02, 0.03],
            Self::Brick => [0.03, 0.03, 0.03, 0.04, 0.05, 0.07],
            Self::Tile => [0.01, 0.01, 0.01, 0.01, 0.02, 0.02],
            Self::Parquet => [0.04, 0.04, 0.07, 0.06, 0.06, 0.07],
            Self::Vinyl => [0.02, 0.03, 0.03, 0.03, 0.03, 0.02],
            Self::Carpet => [0.02, 0.04, 0.08, 0.2, 0.35, 0.4],
            Self::ThickCarpet => [0.08, 0.24, 0.57, 0.69, 0.71, 0.73],
            Self::Gypsum => [0.29, 0.1, 0.05, 0.04, 0.07, 0.09],
            Self::WoodPanel => [0.28, 0.22, 0.17, 0.09, 0.1, 0.11],
            Self::Glass => [0.18, 0.06, 0.04, 0.03, 0.02, 0.02],
            Self::MineralCeiling => [0.45, 0.7, 0.8, 0.85, 0.9, 0.85],
            Self::Perforated => [0.45, 0.7, 0.8, 0.65, 0.55, 0.45],
            Self::Panel => [0.2, 0.65, 0.95, 0.95, 0.95, 0.95],
            Self::Curtain => [0.07, 0.31, 0.49, 0.75, 0.7, 0.6],
        }
    }

    /// The covering a finish is called by, in English or Turkish.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let text = fold(text);
        let has = |words: &[&str]| words.iter().any(|w| text.contains(&fold(w)));
        // From the more special to the more common.
        for (cover, words) in [
            (Self::Panel, &["acoustic panel", "akustik panel"][..]),
            (
                Self::MineralCeiling,
                &["mineral", "taşyünü", "rockwool", "acoustic", "akustik"],
            ),
            (Self::Perforated, &["perforat", "delikli"]),
            (Self::ThickCarpet, &["thick carpet", "kalın halı"]),
            (Self::Carpet, &["carpet", "halı"]),
            (Self::Curtain, &["curtain", "perde"]),
            (
                Self::Gypsum,
                &[
                    "gypsum board",
                    "plasterboard",
                    "drywall",
                    "alçıpan",
                    "alçı levha",
                ],
            ),
            (
                Self::Parquet,
                &[
                    "parquet",
                    "parke",
                    "laminate",
                    "laminat",
                    "wood floor",
                    "ahşap zemin",
                ],
            ),
            (Self::WoodPanel, &["wood", "ahşap", "lambri", "veneer"]),
            (
                Self::Vinyl,
                &[
                    "vinyl", "vinil", "pvc", "linoleum", "lino", "rubber", "kauçuk", "epoxy",
                    "epoksi",
                ],
            ),
            (
                Self::Tile,
                &[
                    "tile",
                    "ceramic",
                    "seramik",
                    "fayans",
                    "marble",
                    "mermer",
                    "granit",
                    "stone",
                    "taş",
                    "porselen",
                    "terrazzo",
                    "karo",
                    "traverten",
                ],
            ),
            (Self::Brick, &["brick", "tuğla"]),
            (Self::Concrete, &["concrete", "beton", "screed", "şap"]),
            (Self::Glass, &["glass", "cam"]),
            (Self::Plaster, &["plaster", "paint", "sıva", "boya", "alçı"]),
        ] {
            if has(words) {
                return Some(cover);
            }
        }
        None
    }
}

coded! {
    /// What a room is for, in the groups of DIN 18041.
    Purpose {
        /// No wanted time: dwellings and storage.
        #[default]
        Free = 0, "free";
        /// Music.
        Music = 1, "music";
        /// Speech to listeners: halls, meetings.
        Speech = 2, "speech";
        /// Teaching and talking.
        Teaching = 3, "teaching";
        /// Teaching with people who hear badly.
        Inclusive = 4, "inclusive";
        /// Sport.
        Sport = 5, "sport";
        /// Corridors and stairs where people pass.
        Passing = 6, "passing";
        /// Rooms for a longer stay: waiting, laboratories.
        Staying = 7, "staying";
        /// Offices, receptions.
        Working = 8, "working";
        /// Loud rooms: canteens, kitchens, nurseries.
        Loud = 9, "loud";
    }
}

/// What is wanted of a room.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Wanted {
    /// Nothing.
    Nothing,
    /// The time in seconds, a fifth less or more.
    Time(f64),
    /// The least absorption for each cubic meter, in 1/m.
    Absorption(f64),
}

impl Purpose {
    /// The purpose a room's name speaks of.
    #[must_use]
    pub fn read(name: &str) -> Self {
        let name = fold(name);
        for (purpose, words) in [
            (
                Self::Music,
                &["music", "müzik", "concert", "konser", "koro"][..],
            ),
            (
                Self::Teaching,
                &["class", "derslik", "sınıf", "etüt", "kütüphane", "library"],
            ),
            (
                Self::Speech,
                &[
                    "konferans",
                    "conference",
                    "toplantı",
                    "meeting",
                    "seminer",
                    "seminar",
                    "lecture",
                    "amfi",
                    "auditor",
                    "oditoryum",
                    "mescit",
                    "cami",
                    "çok amaçlı",
                ],
            ),
            (Self::Sport, &["sport", "spor", "gym", "yüzme", "swimming"]),
            (
                Self::Loud,
                &[
                    "canteen",
                    "cafe",
                    "kafe",
                    "restoran",
                    "restaurant",
                    "yemekhane",
                    "dining hall",
                    "kreş",
                    "anaokulu",
                    "nursery",
                    "kindergarten",
                ],
            ),
            (
                Self::Staying,
                &["waiting", "bekleme", "laborat", "atölye", "workshop"],
            ),
            (
                Self::Working,
                &[
                    "office",
                    "ofis",
                    "büro",
                    "reception",
                    "resepsiyon",
                    "lobby",
                    "lobi",
                ],
            ),
            (
                Self::Passing,
                &[
                    "corridor", "koridor", "stair", "merdiven", "fuaye", "foyer", "hol",
                ],
            ),
        ] {
            if words.iter().any(|w| name.contains(&fold(w))) {
                return purpose;
            }
        }
        Self::Free
    }

    /// What it wants of a room of `volume` m³ and `height` m.
    #[must_use]
    pub fn wants(self, volume: f64, height: f64) -> Wanted {
        let v = volume.max(1.0).log10();
        let time = |a: f64, b: f64| Wanted::Time((a * v + b).max(0.2));
        let least = |low: f64, high: f64| {
            Wanted::Absorption(if height <= 2.5 {
                low
            } else {
                1.0 / (high + 4.69 * height.log10())
            })
        };
        match self {
            Self::Free => Wanted::Nothing,
            Self::Music => time(0.45, 0.07),
            Self::Speech => time(0.37, -0.14),
            Self::Teaching => time(0.32, -0.17),
            Self::Inclusive => time(0.26, -0.14),
            Self::Sport if volume > 10_000.0 => Wanted::Time(2.0),
            Self::Sport => time(0.75, -1.0),
            Self::Passing => least(0.15, 4.8),
            Self::Staying => least(0.2, 3.13),
            Self::Working => least(0.25, 2.13),
            Self::Loud => least(0.3, 1.47),
        }
    }
}

/// A room as far as its sound goes.
#[derive(Debug, Clone, PartialEq)]
pub struct Room {
    /// The room.
    pub id: ObjectId,
    /// Its name with its number.
    pub name: String,
    /// The volume, in cubic meters.
    pub volume: f64,
    /// The mean height, in meters.
    pub height: f64,
    /// The areas of the floor, the walls, the ceiling and the openings, in square meters.
    pub areas: [f64; 4],
    /// What covers them.
    pub covers: [Cover; 4],
    /// Which of them were read from the finishes of the room.
    pub read: [bool; 3],
    /// What it is for.
    pub purpose: Purpose,
    /// The people in it.
    pub people: f64,
    /// Panels added to it, in square meters.
    pub panels: f64,
}

/// The enclosed rooms of the document in the order of their names.
#[must_use]
pub fn rooms(snapshot: &Snapshot) -> Vec<Room> {
    let mut out = Vec::new();
    for storey in spatial::objects(snapshot, STOREY) {
        let sizes = finish::of_storey(snapshot, storey.id);
        for entry in room::of_storey(snapshot, storey.id) {
            let Some(size) = sizes.get(&entry.id) else {
                continue;
            };
            let volume = room::net_volume(snapshot, &entry)
                .or_else(|| entry.volume())
                .unwrap_or(0.0);
            if entry.state() != State::Enclosed || volume <= 0.0 || size.floor <= 0.0 {
                continue;
            }
            let read = [0, 1, 2].map(|k| {
                (entry.room.finishes.get(k))
                    .and_then(|f| f.as_deref())
                    .and_then(Cover::read)
            });
            let [floor, walls, ceiling] = read;
            let name = match &entry.room.number {
                Some(n) => format!("{n} {}", entry.room.name),
                None => entry.room.name.clone(),
            };
            out.push(Room {
                id: entry.id,
                purpose: Purpose::read(&entry.room.name),
                name,
                volume,
                height: volume / size.floor,
                areas: [size.floor, size.walls, size.floor, size.openings],
                covers: [
                    floor.unwrap_or(Cover::Tile),
                    walls.unwrap_or_default(),
                    ceiling.unwrap_or_default(),
                    Cover::Glass,
                ],
                read: read.map(|c| c.is_some()),
                people: 0.0,
                panels: 0.0,
            });
        }
    }
    out.sort_by_cached_key(|r| Arc::<str>::from(room::number_key(&r.name)));
    out
}

/// The sound of a room.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sound {
    /// The time in each of [`OCTAVES`] until it is a millionth, in seconds.
    pub times: [f64; 6],
    /// The mean of the times at 500 and 1000 hertz.
    pub middle: f64,
    /// The mean absorption from 250 to 2000 hertz, in square meters.
    pub absorption: f64,
    /// What is wanted.
    pub wanted: Wanted,
    /// Whether it is so.
    pub good: bool,
    /// The area of panels still missing, in square meters.
    pub missing: f64,
}

impl Room {
    /// What the room absorbs in octave `k`, and the mean part its surfaces take.
    fn absorbs(&self, k: usize) -> f64 {
        let at = |c: Cover| c.takes().get(k).copied().unwrap_or(0.0);
        let all: f64 = self.areas.iter().sum();
        // The panels hide a part of the ceiling.
        let panels = self.panels.min(self.areas[2]);
        let extra = self.panels * at(Cover::Panel) - panels * at(self.covers[2]);
        let sum: f64 = (self.areas.iter().zip(self.covers))
            .map(|(area, cover)| area * at(cover))
            .sum::<f64>()
            + extra;
        let mean = (sum / all.max(1.0e-6)).clamp(0.0, 0.95);
        // Eyring's formula once much is absorbed; Sabine's is the same below that.
        let surfaces = if mean > 0.2 {
            -all * (1.0 - mean).ln()
        } else {
            sum
        };
        let people = self.people * PERSON.get(k).copied().unwrap_or(0.0);
        surfaces + people + AIR.get(k).copied().unwrap_or(0.0) * self.volume
    }

    /// Works out its sound.
    #[must_use]
    pub fn sound(&self) -> Sound {
        let absorbs = [0, 1, 2, 3, 4, 5].map(|k| self.absorbs(k).max(1.0e-3));
        let times = absorbs.map(|a| 0.161 * self.volume / a);
        let middle = f64::midpoint(times[2], times[3]);
        let absorption = absorbs[1..5].iter().sum::<f64>() / 4.0;
        let wanted = self.purpose.wants(self.volume, self.height);
        let at_middle = f64::midpoint(absorbs[2], absorbs[3]);
        let (good, lacks) = match wanted {
            Wanted::Nothing => (true, 0.0),
            Wanted::Time(t) => (
                times[1..5].iter().all(|v| (0.8 * t..=1.2 * t).contains(v)),
                0.161 * self.volume / t - at_middle,
            ),
            Wanted::Absorption(least) => (
                absorption >= least * self.volume * 0.999,
                least * self.volume - absorption,
            ),
        };
        let missing = if good { 0.0 } else { (lacks / 0.9).max(0.0) };
        Sound {
            times,
            middle,
            absorption,
            wanted,
            good,
            missing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classroom() -> Room {
        Room {
            id: "016f5e66-e800-7113-9710-bab11d8c2704".parse().unwrap(),
            name: String::new(),
            volume: 180.0,
            height: 3.0,
            areas: [60.0, 80.0, 60.0, 16.0],
            covers: [Cover::Vinyl, Cover::Plaster, Cover::Plaster, Cover::Glass],
            read: [true; 3],
            purpose: Purpose::Teaching,
            people: 0.0,
            panels: 0.0,
        }
    }

    #[test]
    fn a_bare_classroom_rings_and_panels_make_it_good() {
        let mut room = classroom();
        let bare = room.sound();
        // 60 * 0.03 + 140 * 0.03 + 16 * 0.04 + 0.0024 * 180 = 7.07 m² at 500 Hz.
        assert!(
            (bare.times[2] - 0.161 * 180.0 / 7.072).abs() < 0.01,
            "{bare:?}"
        );
        assert!(!bare.good);
        let Wanted::Time(t) = bare.wanted else {
            panic!("{bare:?}");
        };
        assert!((t - 0.552).abs() < 0.002, "{t}");
        // About the missing area brings the middle of it there.
        room.panels = bare.missing;
        let better = room.sound();
        assert!((better.middle - t).abs() < 0.2 * t, "{better:?}");
        assert!(better.missing < 0.2 * bare.missing);
        room.people = 25.0;
        assert!(room.sound().middle < better.middle);
    }

    #[test]
    fn finishes_and_names_are_read_in_both_languages() {
        assert_eq!(Cover::read("Seramik 60x60"), Some(Cover::Tile));
        assert_eq!(Cover::read("Oak parquet"), Some(Cover::Parquet));
        assert_eq!(
            Cover::read("Taşyünü asma tavan"),
            Some(Cover::MineralCeiling)
        );
        assert_eq!(Cover::read("Plastik boya"), Some(Cover::Plaster));
        assert_eq!(Cover::read(""), None);
        assert_eq!(Purpose::read("Derslik 3"), Purpose::Teaching);
        assert_eq!(Purpose::read("Toplantı Odası"), Purpose::Speech);
        assert_eq!(Purpose::read("Yatak odası"), Purpose::Free);
        assert_eq!(Purpose::Passing.wants(50.0, 2.4), Wanted::Absorption(0.15));
    }
}
