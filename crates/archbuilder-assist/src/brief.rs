//! The brief: what to design. Every field may be left out; [`complete`] fills the open ones.

use arc_base::{Error, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::geom::Side;
use crate::program;
use crate::rules::Rules;

/// What kind of building to design.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum BuildingType {
    /// A detached house for one family.
    #[default]
    House,
    /// A block of dwellings around stair cores.
    Apartment,
    /// Several apartment blocks on one site.
    Estate,
    /// Office floors.
    Office,
    /// A school with classrooms.
    School,
    /// A health centre with consulting rooms.
    Clinic,
    /// An administration building with public halls.
    Public,
    /// A hotel with guest rooms.
    Hotel,
    /// Student or staff housing with shared rooms.
    Dormitory,
}

impl BuildingType {
    /// Every type, in the order lists show them.
    pub const ALL: &'static [Self] = &[
        Self::House,
        Self::Apartment,
        Self::Estate,
        Self::Office,
        Self::School,
        Self::Clinic,
        Self::Public,
        Self::Hotel,
        Self::Dormitory,
    ];

    /// The name used in briefs and on the command line.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::House => "house",
            Self::Apartment => "apartment",
            Self::Estate => "estate",
            Self::Office => "office",
            Self::School => "school",
            Self::Clinic => "clinic",
            Self::Public => "public",
            Self::Hotel => "hotel",
            Self::Dormitory => "dormitory",
        }
    }

    /// The type with this [`BuildingType::key`].
    #[must_use]
    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|t| t.key() == key.trim().to_ascii_lowercase())
    }

    /// Whether the building is made of dwellings.
    #[must_use]
    pub fn residential(self) -> bool {
        matches!(self, Self::House | Self::Apartment | Self::Estate)
    }
}

/// The form of the roof.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RoofKind {
    /// A flat roof (drawn with the smallest slope the model has).
    Flat,
    /// A hipped roof.
    Pitched,
    /// A roof with gables at the ends of the wings.
    Gable,
}

impl RoofKind {
    /// Whether the roof has a slope that is seen.
    #[must_use]
    pub fn sloped(self) -> bool {
        self != Self::Flat
    }
}

/// The form of the plan of a building.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    /// The form that suits the size and the site.
    #[default]
    Automatic,
    /// A straight bar.
    Bar,
    /// Two wings that meet at a corner.
    L,
    /// Three wings around an open court.
    U,
    /// Four wings around a closed court.
    Courtyard,
    /// A bar with a wing in its middle.
    T,
}

impl Shape {
    /// Every form, in the order lists show them.
    pub const ALL: [Self; 6] = [
        Self::Automatic,
        Self::Bar,
        Self::L,
        Self::U,
        Self::Courtyard,
        Self::T,
    ];

    /// The name used in briefs and on the command line.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Automatic => "automatic",
            Self::Bar => "bar",
            Self::L => "l",
            Self::U => "u",
            Self::Courtyard => "courtyard",
            Self::T => "t",
        }
    }

    /// The form with this [`Shape::key`].
    #[must_use]
    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|s| s.key() == key.trim().to_ascii_lowercase())
    }
}

/// Where a wished room should be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StoreyWish {
    /// The ground storey.
    Ground,
    /// A storey above the ground.
    Upper,
    /// Every storey.
    All,
    /// Any storey.
    #[default]
    Any,
}

/// The share of dwellings with a number of bedrooms.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UnitShare {
    /// Bedrooms, 0 (a studio) to 4.
    pub bedrooms: u32,
    /// The share of all dwellings, above 0 to 1. The shares are scaled to a sum of 1.
    pub share: f64,
}

/// How the houses of a site stand beside each other, or how one building stands on its plot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Attached {
    /// Free on all sides.
    #[default]
    Detached,
    /// In pairs with a wall in common; one building: built up to one side border of its plot
    /// (Turkish: ikiz nizam).
    Twin,
    /// In rows; one building: between two neighbors, built up to both side borders of its plot
    /// (Turkish: bitişik nizam).
    Row,
}

/// How several buildings, or groups of attached houses, are laid out on their site.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    /// In straight rows.
    #[default]
    Rows,
    /// In rows, turned to the left and to the right in turn.
    Zigzag,
    /// Around an open court that the entrances look to.
    Court,
    /// Along an arc whose middle the entrances look to.
    Arc,
}

/// The size of the site.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SiteBrief {
    /// The size along x in meters.
    pub width: f64,
    /// The size along y in meters.
    pub depth: f64,
}

/// A room wished for in a building that is designed from a room list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RoomWish {
    /// What the room is for.
    #[serde(rename = "use")]
    pub use_: crate::plan::Use,
    /// The name on the drawings.
    #[serde(default)]
    pub name: Option<String>,
    /// How many of them, 1 to 200.
    #[serde(default)]
    pub count: Option<u32>,
    /// The area of one in square meters.
    #[serde(default)]
    pub area: Option<f64>,
    /// Which storeys may take it.
    #[serde(default)]
    pub storey: StoreyWish,
    /// In a house, for a bathroom or a dressing room (`storage`): the name of the bedroom it
    /// belongs to and is entered from.
    #[serde(default)]
    pub of: Option<String>,
    /// In a house: the side the room should look to; north is up on the plan.
    #[serde(default)]
    pub side: Option<Side>,
}

/// What to design. Every field is optional; an empty brief is a two storey family house.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Brief {
    /// The kind of building.
    pub building_type: BuildingType,
    /// The name of the project.
    pub name: Option<String>,
    /// Storeys above the ground, 1 to 40.
    pub storeys: Option<u32>,
    /// The gross area of one building over all storeys, in square meters.
    pub gross_area: Option<f64>,
    /// Dwellings in one building.
    pub units: Option<u32>,
    /// Whether an apartment block has shops on its ground storey, in the place of the dwellings
    /// toward the street: each with its own entrance from there, wide shop windows and a toilet.
    pub shops: Option<bool>,
    /// How many shops, 1 to 40; without it each of those dwellings makes one.
    pub shop_count: Option<u32>,
    /// The mix of dwelling sizes.
    pub unit_mix: Vec<UnitShare>,
    /// Buildings of an estate, or houses on a site, 1 to 40.
    pub buildings: Option<u32>,
    /// How several houses stand beside each other, or how one building stands on its plot.
    pub attached: Option<Attached>,
    /// How several buildings are laid out; in rows when it is left out.
    pub layout: Option<Layout>,
    /// How far the buildings are turned from the axes of the plan, in whole degrees
    /// counterclockwise, -90 to 90.
    pub turn: Option<i32>,
    /// How many of the rooms the building is for, 1 to 400: classrooms of a school, guest rooms
    /// of a hotel or a student residence, consulting rooms of a clinic, single offices of an
    /// office or public building.
    pub main_rooms: Option<u32>,
    /// Bedrooms of a house, 1 to 8.
    pub bedrooms: Option<u32>,
    /// Pupils of a school, staff of an office, beds of a hotel or a dormitory.
    pub occupants: Option<u32>,
    /// Floor to floor height in meters, 2.6 to 6.
    pub storey_height: Option<f64>,
    /// The form of the plan.
    pub shape: Shape,
    /// Whether the stairs are protected against fire also where the rules do not ask for it.
    pub protected_stairs: Option<bool>,
    /// The form of the roof.
    pub roof: Option<RoofKind>,
    /// Whether dwellings get balconies.
    pub balconies: Option<bool>,
    /// Whether the rooms get furniture; they do when it is left open.
    pub furnished: Option<bool>,
    /// The size of the site.
    pub site: Option<SiteBrief>,
    /// The side of one building where the street and the entrance are; the south when it is left
    /// out. North is up on the plan, and the plot keeps its width along x.
    pub street: Option<Side>,
    /// The parts added to the bare building: site, structure, services and drawings. All of them
    /// when it is left out; an empty list for none.
    pub parts: Option<Vec<crate::complete::Part>>,
    /// Rooms of a house, office, school, clinic, public building, hotel or student residence. One
    /// with the name or the use of a usual room takes its place; others are added. A house has a
    /// living room, a kitchen, `bedrooms`, a bathroom and a toilet without being asked.
    pub rooms: Vec<RoomWish>,
    /// Whether `rooms` is the whole room list. Only an entrance hall, corridors, stairs and
    /// toilets are added then, and the size of the building follows from the rooms.
    pub only_these_rooms: Option<bool>,
    /// The rule set: `default` or `tr`.
    pub rules: Option<String>,
    /// The language of names on the drawings: `en` or `tr`.
    pub language: Option<String>,
    /// The seed of the variations.
    pub seed: Option<u64>,
}

/// A brief without open fields.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FullBrief {
    /// The kind of building.
    pub building_type: BuildingType,
    /// The name of the project.
    pub name: String,
    /// Storeys above the ground.
    pub storeys: u32,
    /// The gross area of one building in square meters; for dwellings 0, their size follows from
    /// the number of units.
    pub gross_area: f64,
    /// Whether the brief asks for this area, or it follows from the rest.
    pub area_asked: bool,
    /// Dwellings in one building.
    pub units: u32,
    /// Whether the brief gives their number.
    pub units_asked: bool,
    /// Whether a block has shops on its ground storey.
    pub shops: bool,
    /// How many shops; 0 when it follows from the dwellings they replace.
    pub shop_count: u32,
    /// The mix of dwelling sizes, with a sum of 1.
    pub unit_mix: Vec<UnitShare>,
    /// The number of buildings.
    pub buildings: u32,
    /// How several houses stand beside each other, or how one building stands on its plot.
    pub attached: Attached,
    /// How several buildings are laid out.
    pub layout: Layout,
    /// How far they are turned, in degrees counterclockwise.
    pub turn: i32,
    /// How many of the main rooms the building has; 0 when it follows from the area.
    pub main_rooms: u32,
    /// Bedrooms of a house.
    pub bedrooms: u32,
    /// Pupils, staff or beds; 0 when it follows from the area.
    pub occupants: u32,
    /// Floor to floor height in meters.
    pub storey_height: f64,
    /// The form of the plan.
    pub shape: Shape,
    /// Whether the stairs are protected also where the rules do not ask for it.
    pub protected_stairs: bool,
    /// The form of the roof.
    pub roof: RoofKind,
    /// Whether dwellings get balconies.
    pub balconies: bool,
    /// Whether the rooms get furniture.
    pub furnished: bool,
    /// The size of the site, when the brief gives one.
    pub site: Option<SiteBrief>,
    /// The side where the street is.
    pub street: Side,
    /// Whether the brief gives it.
    pub street_asked: bool,
    /// The parts added to the bare building.
    pub parts: Vec<crate::complete::Part>,
    /// Extra rooms.
    pub rooms: Vec<RoomWish>,
    /// Whether `rooms` is the whole room list.
    pub only_these_rooms: bool,
    /// The rule set.
    pub rules: String,
    /// Whether names are Turkish; English otherwise.
    pub turkish: bool,
    /// The seed.
    pub seed: u64,
}

impl FullBrief {
    /// The parts to add after the building stands.
    #[must_use]
    pub fn finish<'a>(&'a self, rules: &'a Rules) -> crate::complete::Finish<'a> {
        crate::complete::Finish {
            parts: &self.parts,
            rules,
            turkish: self.turkish,
            site: self.site.map(|s| [s.width, s.depth]),
            street: self.street_asked.then_some(self.street),
            buildings: None,
        }
    }

    /// At how many sides one building is built up to the border of its plot. For several houses
    /// the brief says how they stand beside each other.
    #[must_use]
    pub fn borders(&self) -> usize {
        match self.attached {
            _ if self.buildings > 1 => 0,
            Attached::Detached => 0,
            Attached::Twin => 1,
            Attached::Row => 2,
        }
    }

    /// A side of the site as it is in a plan that is drawn with its street to the south.
    #[must_use]
    pub fn toward_street(&self, side: Side) -> Side {
        match self.street {
            Side::South => side,
            Side::North if side.vertical() => side,
            Side::North => side.opposite(),
            Side::West => side.turned(),
            Side::East if side.vertical() => side.opposite().turned(),
            Side::East => side.turned(),
        }
    }

    /// The width of the site along its street, and its depth.
    #[must_use]
    pub fn plot(&self) -> Option<[f64; 2]> {
        let SiteBrief { width, depth } = self.site?;
        Some(if self.street.vertical() {
            [depth, width]
        } else {
            [width, depth]
        })
    }

    /// The text of the brief's language.
    #[must_use]
    pub fn text<'a>(&self, english: &'a str, turkish: &'a str) -> &'a str {
        if self.turkish { turkish } else { english }
    }
}

struct Defaults {
    storeys: u32,
    area: f64,
    height: f64,
    roof: RoofKind,
    units: u32,
    name: (&'static str, &'static str),
}

fn defaults(kind: BuildingType) -> Defaults {
    use BuildingType as T;
    let d = |storeys, area, height, name| Defaults {
        storeys,
        area,
        height,
        roof: RoofKind::Flat,
        units: 0,
        name,
    };
    match kind {
        T::House => Defaults {
            roof: RoofKind::Pitched,
            units: 1,
            ..d(2, 0.0, 3.0, ("House", "Konut"))
        },
        T::Apartment => Defaults {
            units: 20,
            ..d(5, 0.0, 3.0, ("Apartment building", "Apartman"))
        },
        T::Estate => Defaults {
            units: 20,
            ..d(5, 0.0, 3.0, ("Housing estate", "Konut sitesi"))
        },
        T::Office => d(4, 2400.0, 3.6, ("Office building", "Ofis binası")),
        T::School => d(3, 3600.0, 3.6, ("School", "Okul")),
        T::Clinic => d(2, 1600.0, 3.6, ("Health centre", "Sağlık merkezi")),
        T::Public => d(3, 2400.0, 3.9, ("Public building", "Kamu binası")),
        T::Hotel => d(5, 3000.0, 3.2, ("Hotel", "Otel")),
        T::Dormitory => d(4, 2400.0, 3.0, ("Student residence", "Öğrenci yurdu")),
    }
}

fn ranged(field: &'static str, value: f64, low: f64, high: f64) -> Result<()> {
    if value.is_finite() && (low..=high).contains(&value) {
        Ok(())
    } else {
        Err(Error::new(codes::BRIEF_INVALID)
            .with_arg("field", field)
            .with_arg("low", low)
            .with_arg("high", high))
    }
}

fn mix(shares: &[UnitShare]) -> Result<Vec<UnitShare>> {
    if shares.is_empty() {
        return Ok([(1, 0.3), (2, 0.5), (3, 0.2)]
            .map(|(bedrooms, share)| UnitShare { bedrooms, share })
            .to_vec());
    }
    ranged("unit_mix", meters_len(shares.len()), 1.0, 5.0)?;
    for s in shares {
        ranged("unit_mix.bedrooms", f64::from(s.bedrooms), 0.0, 4.0)?;
        ranged("unit_mix.share", s.share, 0.001, 100.0)?;
    }
    let sum: f64 = shares.iter().map(|s| s.share).sum();
    Ok(shares
        .iter()
        .map(|s| UnitShare {
            bedrooms: s.bedrooms,
            share: s.share / sum,
        })
        .collect())
}

fn meters_len(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

/// How many shops the brief asks for, 0 when that is open; `None` without shops.
fn shops(brief: &Brief, storeys: u32) -> Result<Option<u32>> {
    let count = brief.shop_count.unwrap_or(1);
    ranged("shop_count", f64::from(count), 1.0, 40.0)?;
    if !brief.shops.unwrap_or(brief.shop_count.is_some()) {
        return Ok(None);
    }
    if matches!(
        brief.building_type,
        BuildingType::Apartment | BuildingType::Estate
    ) {
        // The dwellings stand above them.
        ranged("storeys", f64::from(storeys), 2.0, 40.0)?;
    }
    Ok(Some(brief.shop_count.unwrap_or(0)))
}

fn is_turkish(brief: &Brief, rules: &Rules) -> Result<bool> {
    match brief.language.as_deref() {
        None => Ok(rules.id == "tr"),
        Some("tr" | "tr-TR") => Ok(true),
        Some("en" | "en-US") => Ok(false),
        Some(_) => Err(Error::new(codes::BRIEF_INVALID)
            .with_arg("field", "language")
            .with_arg("low", "en")
            .with_arg("high", "tr")),
    }
}

/// Fills every open field from the defaults of the building type.
///
/// # Errors
/// `ab.assist.brief_invalid` with the field and its range when a value is out of range.
#[allow(clippy::too_many_lines, reason = "one line per field of the brief")]
pub fn complete(brief: &Brief, rules: &Rules) -> Result<FullBrief> {
    let kind = brief.building_type;
    let d = defaults(kind);
    let storeys = brief.storeys.unwrap_or(d.storeys);
    ranged("storeys", f64::from(storeys), 1.0, 40.0)?;
    let bedrooms = brief.bedrooms.unwrap_or(3);
    ranged("bedrooms", f64::from(bedrooms), 1.0, 8.0)?;
    let units = brief.units.unwrap_or(d.units);
    ranged("units", f64::from(units), 0.0, 400.0)?;
    let shops = shops(brief, storeys)?;
    let buildings = brief
        .buildings
        .unwrap_or(if kind == BuildingType::Estate { 4 } else { 1 });
    ranged("buildings", f64::from(buildings), 1.0, 40.0)?;
    let turn = brief.turn.unwrap_or(0);
    ranged("turn", f64::from(turn), -90.0, 90.0)?;
    let street = brief.street.unwrap_or(Side::South);
    if street != Side::South && (buildings > 1 || kind == BuildingType::Estate) {
        // Several buildings are laid out along a street in the south.
        return Err(Error::new(codes::BRIEF_INVALID)
            .with_arg("field", "street")
            .with_arg("low", "south")
            .with_arg("high", "south"));
    }
    let occupants = brief.occupants.unwrap_or(0);
    ranged("occupants", f64::from(occupants), 0.0, 5000.0)?;
    let only = brief.only_these_rooms.unwrap_or(false) && !brief.rooms.is_empty();
    let mut main_rooms = brief.main_rooms.unwrap_or(0);
    ranged("main_rooms", f64::from(main_rooms), 0.0, 400.0)?;
    if only {
        main_rooms = 0;
    } else if main_rooms == 0 {
        main_rooms = program::people_in_a_room(kind).map_or(0, |n| occupants.div_ceil(n));
    }
    let rooms = program::with_desks(kind, &brief.rooms, occupants);
    let area = match (brief.gross_area, kind) {
        _ if only && !kind.residential() => program::area_of(kind, &rooms, storeys),
        (Some(a), _) => a,
        (None, BuildingType::House) => 60.0 + 30.0 * f64::from(bedrooms),
        (None, BuildingType::Apartment | BuildingType::Estate) => d.area,
        (None, BuildingType::Office) if occupants > 0 => 16.0 * f64::from(occupants),
        (None, _) if main_rooms > 0 => program::area_for(kind, main_rooms, storeys),
        // As much on a storey as the usual building has.
        (None, _) => d.area / f64::from(d.storeys) * f64::from(storeys),
    };
    ranged("gross_area", area, 0.0, 60_000.0)?;
    let names = if kind == BuildingType::House && buildings > 1 {
        ("Houses", "Konutlar")
    } else {
        d.name
    };
    if brief.gross_area.is_some() {
        ranged("gross_area", area, 40.0, 60_000.0)?;
    }
    let height = brief.storey_height.unwrap_or(d.height);
    ranged("storey_height", height, 2.6, 6.0)?;
    if let Some(site) = brief.site {
        ranged("site.width", site.width, 5.0, 2000.0)?;
        ranged("site.depth", site.depth, 5.0, 2000.0)?;
    }
    for wish in &brief.rooms {
        ranged(
            "rooms.count",
            f64::from(wish.count.unwrap_or(1)),
            1.0,
            200.0,
        )?;
        ranged("rooms.area", wish.area.unwrap_or(20.0), 2.0, 600.0)?;
    }
    let turkish = is_turkish(brief, rules)?;
    Ok(FullBrief {
        building_type: kind,
        name: brief
            .name
            .clone()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| (if turkish { names.1 } else { names.0 }).to_owned()),
        storeys,
        gross_area: area,
        area_asked: brief.gross_area.is_some() && !only,
        units: units.max(u32::from(kind.residential())),
        units_asked: brief.units.is_some(),
        shops: shops.is_some(),
        shop_count: shops.unwrap_or(0),
        unit_mix: mix(&brief.unit_mix)?,
        buildings,
        attached: brief.attached.unwrap_or_default(),
        layout: brief.layout.unwrap_or_default(),
        turn,
        main_rooms,
        bedrooms,
        occupants,
        storey_height: height,
        shape: brief.shape,
        protected_stairs: brief.protected_stairs.unwrap_or(false),
        roof: brief.roof.unwrap_or(d.roof),
        balconies: brief.balconies.unwrap_or(matches!(
            kind,
            BuildingType::Apartment | BuildingType::Estate
        )),
        furnished: brief.furnished.unwrap_or(true),
        site: brief.site,
        street,
        street_asked: brief.street.is_some(),
        parts: crate::complete::Part::ALL
            .into_iter()
            .filter(|p| brief.parts.as_ref().is_none_or(|parts| parts.contains(p)))
            .collect(),
        rooms,
        only_these_rooms: only,
        rules: rules.id.clone(),
        turkish,
        seed: brief.seed.unwrap_or(1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_brief_of_each_type_is_complete() {
        for name in ["default", "tr"] {
            let rules = Rules::named(name).unwrap();
            for &building_type in BuildingType::ALL {
                let brief = Brief {
                    building_type,
                    ..Brief::default()
                };
                let full = complete(&brief, &rules).unwrap();
                assert!(full.storeys >= 1 && !full.name.is_empty());
                assert!(full.gross_area > 0.0 || full.units > 0);
                assert_eq!(
                    BuildingType::parse(building_type.key()),
                    Some(building_type)
                );
            }
        }
    }

    #[test]
    fn a_value_out_of_range_names_its_field() {
        let rules = Rules::named("default").unwrap();
        let brief: Brief = serde_json::from_str(r#"{"storeys": 41}"#).unwrap();
        let error = complete(&brief, &rules).unwrap_err();
        assert_eq!(error.code(), "ab.assist.brief_invalid");
        assert!(serde_json::from_str::<Brief>(r#"{"storey": 4}"#).is_err());
    }
}
