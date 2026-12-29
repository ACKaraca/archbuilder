//! Heat insulation by TS 825 (2024 edition): the six climate zones, the U-values it recommends
//! for walls, roofs, floors on the ground and windows, and the energy a building may need for
//! heating and cooling in a year. The build-ups come from [`crate::envelope`] and the energy from
//! [`crate::performance`]; nothing here is stored but the zone and the use of the building, which
//! are among the rules of the envelope.

use std::collections::BTreeSet;

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::element_type::{self as et, Layers, TypeKind};
use crate::envelope::{self, Figures};
use crate::material::Library;
use crate::performance::{self, Settings};
use crate::{floor, names, spatial, types};

/// The U-values recommended for a wall, a roof and a floor on the ground, by zone.
pub const LIMITS: [[f64; 3]; 6] = [
    [0.45, 0.35, 0.40],
    [0.40, 0.30, 0.35],
    [0.40, 0.30, 0.35],
    [0.35, 0.25, 0.30],
    [0.25, 0.20, 0.25],
    [0.25, 0.20, 0.25],
];
/// The U-value recommended for windows, in every zone.
pub const WINDOW: f64 = 1.8;
/// The glazed share of the facade from which stricter values hold.
pub const GLAZED: f64 = 0.6;
/// The U-value of windows of such a facade.
pub const GLAZED_WINDOW: f64 = 1.6;
/// The conductivity of the insulation that a missing thickness is told in, in W/(mK).
pub const INSULATION: f64 = 0.035;
/// The heat transfer of the surface of a floor inside.
const FLOOR_INSIDE: f64 = 0.17;
/// How far above the lowest floor another still lies on the ground, in meters.
const ON_GROUND: f64 = 1.0;

/// The uses of a building: a key, and the energy for heating and cooling it may need by zone, in
/// kilowatt hours per square meter and year.
pub const USES: [(&str, [f64; 6]); 18] = [
    ("house", [80.0, 80.0, 80.0, 80.0, 85.0, 90.0]),
    ("apartments", [70.0, 70.0, 70.0, 70.0, 75.0, 80.0]),
    ("office", [70.0; 6]),
    ("school", [50.0, 50.0, 50.0, 50.0, 60.0, 70.0]),
    ("hospital", [60.0, 60.0, 60.0, 60.0, 75.0, 90.0]),
    ("restaurant", [70.0; 6]),
    ("hotel", [70.0, 70.0, 70.0, 70.0, 75.0, 80.0]),
    ("shops", [60.0, 60.0, 60.0, 60.0, 65.0, 80.0]),
    ("worship_sports", [50.0, 50.0, 50.0, 50.0, 60.0, 70.0]),
    ("assembly", [70.0, 70.0, 70.0, 70.0, 75.0, 80.0]),
    ("industry", [70.0; 6]),
    ("barracks", [70.0, 70.0, 70.0, 70.0, 75.0, 80.0]),
    ("prison", [70.0, 70.0, 70.0, 70.0, 75.0, 80.0]),
    ("museum", [70.0, 70.0, 70.0, 70.0, 75.0, 80.0]),
    ("airport", [60.0, 60.0, 60.0, 60.0, 65.0, 80.0]),
    ("station", [60.0, 60.0, 60.0, 60.0, 65.0, 80.0]),
    ("pool", [60.0, 60.0, 60.0, 60.0, 75.0, 90.0]),
    ("storage", [60.0, 60.0, 60.0, 60.0, 65.0, 80.0]),
];

/// The provinces of each zone, by the zone of their center.
pub const PROVINCES: [&[&str]; 6] = [
    &["Adana", "Antalya", "Mersin"],
    &[
        "Adıyaman",
        "Aydın",
        "Batman",
        "Denizli",
        "Gaziantep",
        "Hatay",
        "İzmir",
        "Kahramanmaraş",
        "Kilis",
        "Manisa",
        "Mardin",
        "Osmaniye",
        "Siirt",
        "Şanlıurfa",
    ],
    &[
        "Balıkesir",
        "Bursa",
        "Çanakkale",
        "Giresun",
        "İstanbul",
        "Kocaeli",
        "Muğla",
        "Ordu",
        "Rize",
        "Sakarya",
        "Samsun",
        "Sinop",
        "Tekirdağ",
        "Trabzon",
        "Yalova",
        "Zonguldak",
    ],
    &[
        "Afyonkarahisar",
        "Aksaray",
        "Amasya",
        "Ankara",
        "Artvin",
        "Bartın",
        "Bilecik",
        "Bingöl",
        "Bolu",
        "Burdur",
        "Çankırı",
        "Çorum",
        "Diyarbakır",
        "Düzce",
        "Edirne",
        "Elazığ",
        "Erzincan",
        "Eskişehir",
        "Iğdır",
        "Isparta",
        "Karabük",
        "Karaman",
        "Kayseri",
        "Kırıkkale",
        "Kırklareli",
        "Kırşehir",
        "Konya",
        "Kütahya",
        "Malatya",
        "Nevşehir",
        "Niğde",
        "Şırnak",
        "Tokat",
        "Tunceli",
        "Uşak",
    ],
    &[
        "Bayburt",
        "Bitlis",
        "Gümüşhane",
        "Hakkari",
        "Kastamonu",
        "Muş",
        "Sivas",
        "Van",
        "Yozgat",
    ],
    &["Ağrı", "Ardahan", "Erzurum", "Kars"],
];

/// The districts whose zone is not that of their province: district, province and zone.
const DISTRICTS: [(&str, &str, u8); 65] = [
    ("Datça", "Muğla", 1),
    ("Bodrum", "Muğla", 1),
    ("Dalaman", "Muğla", 1),
    ("Marmaris", "Muğla", 1),
    ("Milas", "Muğla", 1),
    ("Dörtyol", "Hatay", 1),
    ("Samandağ", "Hatay", 1),
    ("İskenderun", "Hatay", 1),
    ("Ceyhan", "Adana", 2),
    ("Edremit", "Balıkesir", 2),
    ("Çermik", "Diyarbakır", 2),
    ("Ergani", "Diyarbakır", 2),
    ("Mut", "Mersin", 2),
    ("Köyceğiz", "Muğla", 2),
    ("Fethiye", "Muğla", 2),
    ("Yatağan", "Muğla", 2),
    ("Cizre", "Şırnak", 2),
    ("Hopa", "Artvin", 3),
    ("Kuşadası", "Aydın", 3),
    ("Amasra", "Bartın", 3),
    ("Akçakoca", "Düzce", 3),
    ("İpsala", "Edirne", 3),
    ("Bergama", "İzmir", 3),
    ("Seferihisar", "İzmir", 3),
    ("Selçuk", "İzmir", 3),
    ("Çeşme", "İzmir", 3),
    ("Dikili", "İzmir", 3),
    ("Bozkurt", "Kastamonu", 3),
    ("Cide", "Kastamonu", 3),
    ("İnebolu", "Kastamonu", 3),
    ("Elmalı", "Antalya", 4),
    ("Korkuteli", "Antalya", 4),
    ("Dursunbey", "Balıkesir", 4),
    ("Güney", "Denizli", 4),
    ("Acıpayam", "Denizli", 4),
    ("Afşin", "Kahramanmaraş", 4),
    ("Elbistan", "Kahramanmaraş", 4),
    ("Boyabat", "Sinop", 4),
    ("Divriği", "Sivas", 4),
    ("Suşehri", "Sivas", 4),
    ("Malkara", "Tekirdağ", 4),
    ("Çorlu", "Tekirdağ", 4),
    ("Tosya", "Kastamonu", 4),
    ("Doğubeyazıt", "Ağrı", 5),
    ("Kızılcahamam", "Ankara", 5),
    ("Solhan", "Bingöl", 5),
    ("Çerkeş", "Çankırı", 5),
    ("Karakoçan", "Elazığ", 5),
    ("Tercan", "Erzincan", 5),
    ("Oltu", "Erzurum", 5),
    ("Tortum", "Erzurum", 5),
    ("İspir", "Erzurum", 5),
    ("Şebinkarahisar", "Giresun", 5),
    ("Pınarbaşı", "Kayseri", 5),
    ("Sarız", "Kayseri", 5),
    ("Tomarza", "Kayseri", 5),
    ("Keles", "Bursa", 5),
    ("Göksun", "Kahramanmaraş", 5),
    ("Ulukışla", "Niğde", 5),
    ("Uludağ", "Bursa", 6),
    ("Başkale", "Van", 6),
    ("Özalp", "Van", 6),
    // Names people write for a province.
    ("İçel", "İçel", 1),
    ("Afyon", "Afyon", 4),
    ("Urfa", "Urfa", 2),
];

/// `text` in small letters without the marks of Turkish letters.
fn plain(text: &str) -> String {
    names::fold(text)
        .chars()
        .filter_map(|c| match c {
            'ç' => Some('c'),
            'ğ' => Some('g'),
            'ö' => Some('o'),
            'ş' => Some('s'),
            'ü' => Some('u'),
            'â' => Some('a'),
            // The dot a capital İ may leave behind.
            '\u{307}' => None,
            c => Some(c),
        })
        .collect()
}

/// The zone of the place an address names, from 1 to 6: the last province in it, and its district
/// where that has another zone.
#[must_use]
pub fn zone_of(address: &str) -> Option<u8> {
    let address = plain(address);
    let words: Vec<&str> = address
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let place = |name: &str| words.iter().rposition(|w| *w == plain(name));
    let district = DISTRICTS
        .iter()
        .filter(|(d, p, _)| place(d).is_some() && place(p).is_some())
        .map(|(_, p, zone)| (place(p), true, *zone));
    let provinces = (1..).zip(PROVINCES).flat_map(|(zone, names)| {
        names
            .iter()
            .filter_map(move |n| place(n).map(|at| (Some(at), false, zone)))
    });
    district.chain(provinces).max().map(|(_, _, zone)| zone)
}

/// The part of the building a build-up belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// A wall to the outside.
    Wall,
    /// A roof.
    Roof,
    /// A floor on the ground.
    Ground,
}

/// A layer of a build-up.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    /// Its material.
    pub material: String,
    /// Its thickness in meters; zero for a membrane.
    pub thickness: f64,
    /// The conductivity in W/(mK); `None` when the material is unknown.
    pub conductivity: Option<f64>,
}

impl Sheet {
    /// The resistance in m²K/W.
    #[must_use]
    pub fn resistance(&self) -> Option<f64> {
        self.conductivity.map(|c| self.thickness / c)
    }
}

/// A build-up held against the value of its zone.
#[derive(Debug, Clone, PartialEq)]
pub struct Held {
    /// The part of the building.
    pub part: Part,
    /// Its figures: name, damp and mold.
    pub figures: Figures,
    /// The layers from the inside to the outside.
    pub layers: Vec<Sheet>,
    /// The resistance of the surface inside and outside.
    pub surfaces: [f64; 2],
    /// The U-value; `None` when a material is unknown.
    pub u: Option<f64>,
    /// The highest U-value recommended.
    pub limit: f64,
}

impl Held {
    /// Whether the U-value is low enough.
    #[must_use]
    pub fn enough(&self) -> bool {
        self.u.is_some_and(|u| round(u) <= self.limit)
    }

    /// The insulation that is missing, in meters of [`INSULATION`].
    #[must_use]
    pub fn missing(&self) -> Option<f64> {
        let u = self.u.filter(|_| !self.enough())?;
        Some(INSULATION * (1.0 / self.limit - 1.0 / u))
    }
}

/// A value as the standard writes it: two decimals.
fn round(u: f64) -> f64 {
    (u * 100.0).round() / 100.0
}

/// The building held against the standard.
#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    /// The zone, from 1 to 6.
    pub zone: u8,
    /// Whether the zone was read from the address, not chosen.
    pub from_address: bool,
    /// The use, a place in [`USES`].
    pub usage: usize,
    /// The build-ups.
    pub parts: Vec<Held>,
    /// The glazed share of the facade.
    pub glazed: f64,
    /// The U-value of the windows and the highest recommended.
    pub window: (f64, f64),
    /// The heated floor area in square meters.
    pub area: f64,
    /// The energy for heating and for cooling, in kilowatt hours per square meter and year.
    pub energy: [f64; 2],
    /// The most both may be together.
    pub most: f64,
    /// Whether a wall without known materials took an assumed U-value.
    pub assumed: bool,
}

impl Check {
    /// Whether the windows are good enough.
    #[must_use]
    pub fn window_enough(&self) -> bool {
        round(self.window.0) <= self.window.1
    }

    /// Whether the energy stays under the limit; not without rooms.
    #[must_use]
    pub fn energy_enough(&self) -> bool {
        self.area > 0.0 && self.energy.iter().sum::<f64>() <= self.most
    }

    /// Whether everything the check looks at is good enough.
    #[must_use]
    pub fn passes(&self) -> bool {
        !self.parts.is_empty()
            && self.window_enough()
            && self.energy_enough()
            && self
                .parts
                .iter()
                .all(|p| p.enough() && p.figures.dries() && p.figures.clean())
    }
}

/// The types of the floors that lie on the ground: those at the height of the lowest.
fn on_ground(snapshot: &Snapshot) -> BTreeSet<ObjectId> {
    let tops: Vec<(f64, ObjectId)> = spatial::objects(snapshot, types::FLOOR)
        .into_iter()
        .filter_map(|o| {
            let top = floor::Derived::of(snapshot, &o)?.top;
            Some((top, et::type_of(snapshot, TypeKind::Floor, &o.values)?.id))
        })
        .collect();
    let lowest = tops.iter().map(|t| t.0).fold(f64::INFINITY, f64::min);
    tops.into_iter()
        .filter(|(top, _)| *top < lowest + ON_GROUND)
        .map(|(_, id)| id)
        .collect()
}

/// The layers of the type `id` from the inside to the outside.
fn sheets(snapshot: &Snapshot, library: &Library, id: ObjectId) -> Vec<Sheet> {
    let layers = spatial::get(snapshot, id).and_then(|o| Layers::from_values(&o.values));
    layers
        .into_iter()
        .flat_map(|l| l.layers.into_iter().rev())
        .map(|l| Sheet {
            conductivity: library
                .get(&l.material)
                .map(|m| m.conductivity)
                .filter(|c| *c > 0.0),
            material: l.material,
            thickness: l.thickness,
        })
        .collect()
}

/// The building of `snapshot` held against the standard; `None` while neither the rules nor the
/// address tell the zone.
#[must_use]
pub fn check(snapshot: &Snapshot) -> Option<Check> {
    let rules = envelope::of(snapshot);
    let address = || {
        let project = spatial::project(snapshot)?;
        zone_of(types::text(&project.values, types::project::ADDRESS)?)
    };
    let from_address = rules.zone == 0;
    let zone = if from_address { address()? } else { rules.zone };
    let limits = LIMITS.get(usize::from(zone).checked_sub(1)?)?;
    let usage = usize::from(rules.usage).min(USES.len() - 1);
    let most = *USES[usage].1.get(usize::from(zone) - 1)?;

    let settings = Settings::of(snapshot);
    let loads = performance::rooms(snapshot, &settings);
    let sum = |of: fn(&crate::loads::Load) -> f64| loads.iter().map(of).sum::<f64>();
    let (glass, facade) = (sum(|l| l.window_area), sum(|l| l.wall_area));
    let glazed = if facade > 0.0 { glass / facade } else { 0.0 };
    let strict = glazed >= GLAZED;

    let (library, ground) = (Library::of(snapshot), on_ground(snapshot));
    let parts = envelope::types(snapshot)
        .into_iter()
        .filter_map(|figures| {
            let part = match figures.kind {
                TypeKind::Wall if figures.outside => Part::Wall,
                TypeKind::Roof => Part::Roof,
                TypeKind::Floor if ground.contains(&figures.id) => Part::Ground,
                _ => return None,
            };
            let (at, surfaces) = match part {
                Part::Wall => (0, [0.13, 0.04]),
                Part::Roof => (1, [0.10, 0.04]),
                Part::Ground => (2, [FLOOR_INSIDE, 0.0]),
            };
            // A floor of a storey has air on both sides; one on the ground only above.
            let u = figures.u.map(|u| match part {
                Part::Ground => 1.0 / (1.0 / u - FLOOR_INSIDE),
                _ => u,
            });
            let limit = limits[at] * if strict { 0.75 } else { 1.0 };
            Some(Held {
                part,
                layers: sheets(snapshot, &library, figures.id),
                surfaces,
                u,
                limit: round(limit),
                figures,
            })
        })
        .collect();

    let (year, _) = performance::energy(snapshot, &settings);
    let per_area = |months: [f64; 12]| {
        if year.area > 0.0 {
            months.iter().sum::<f64>() / year.area
        } else {
            0.0
        }
    };
    Some(Check {
        zone,
        from_address,
        usage,
        parts,
        glazed,
        window: (
            settings.window_u,
            if strict { GLAZED_WINDOW } else { WINDOW },
        ),
        area: year.area,
        energy: [per_area(year.heating), per_area(year.cooling)],
        most,
        assumed: year.assumed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_tells_the_zone_by_its_province_or_district() {
        assert_eq!(zone_of("Atatürk Cad. 5, Kadıköy / İSTANBUL"), Some(3));
        assert_eq!(zone_of("Çankaya, Ankara"), Some(4));
        assert_eq!(zone_of("Ankara Kizilcahamam"), Some(5));
        assert_eq!(zone_of("Bodrum, Muğla"), Some(1));
        // A street named after another city does not count before the city itself.
        assert_eq!(zone_of("Erzurum Sok. 3, Konak, İzmir"), Some(2));
        assert_eq!(zone_of("Güney Mah., Kars"), Some(6));
        assert_eq!(zone_of("Main Street 4"), None);
        assert_eq!(PROVINCES.iter().map(|p| p.len()).sum::<usize>(), 81);
    }
}
