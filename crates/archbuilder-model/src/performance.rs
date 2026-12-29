//! What a building uses in a year, what its materials cost the climate, and how much daylight its
//! rooms get.
//!
//! - Energy: a monthly balance of every enclosed room. The losses through the envelope and with
//!   the air are those of [`crate::loads`]; the sun is worked out from the latitude and the share
//!   of it that comes through the sky; the part of the gains that helps against the cold follows
//!   the utilization factor of the monthly method of ISO 13790.
//! - Carbon: the mass of every material times the factor of its record, by material and by kind of
//!   element, for the making of the materials.
//! - Daylight: the daylight factor under the overcast sky of the CIE on a grid of points in every
//!   room: the sky and the neighbors seen through its windows, and an average for the light the
//!   room itself reflects.
//!
//! The settings are kept with the project; the results are derived and never stored.

use std::collections::BTreeMap;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

use arc_base::ObjectId;
use arc_doc::Snapshot;
use serde::{Deserialize, Serialize};

use crate::coordinates::Coordinates;
use crate::floor::inside;
use crate::loads::{self, Design, Load, Opening};
use crate::material::Library;
use crate::profile::Material;
use crate::types::{self, PROJECT, project};
use crate::{quantity, rebar, schedule, spatial, structural};

/// The days of the months.
const DAYS: [f64; 12] = [
    31.0, 28.25, 31.0, 30.0, 31.0, 30.0, 31.0, 31.0, 30.0, 31.0, 30.0, 31.0,
];
/// The sun outside the atmosphere, in kilowatts per square meter.
const SOLAR: f64 = 1.361;
/// The light the ground gives back.
const GROUND: f64 = 0.2;
/// The part of the sun on a window that warms the room: the glass at a slant, the frame, the
/// curtains and the shade of what stands around.
const PASSES: f64 = 0.6 * 0.9 * 0.7 * 0.8;
/// The heat the inside of a building keeps per square meter of floor and kelvin, in watt hours.
const STORAGE: f64 = 165.0 / 3.6;
/// The carbon of a square meter of window and of door, in kilograms; their types hold no layers.
const WINDOW_CARBON: f64 = 60.0;
/// The carbon of a kilogram of the materials of structural sections, for a project whose library
/// has none of that name.
const CONCRETE: f64 = 0.13;
/// See [`CONCRETE`].
const STEEL: f64 = 1.55;
/// See [`CONCRETE`].
const TIMBER: f64 = 0.45;
/// See [`CONCRETE`].
const ALUMINIUM: f64 = 6.7;
/// See [`WINDOW_CARBON`].
const DOOR_CARBON: f64 = 40.0;

/// What the yearly figures are made for.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Degrees north.
    pub latitude: f64,
    /// The mean temperature outside in January.
    pub january: f64,
    /// The mean temperature outside in July.
    pub july: f64,
    /// The share of the sun that comes through the sky in January.
    pub winter_sun: f64,
    /// The share of the sun that comes through the sky in July.
    pub summer_sun: f64,
    /// U-value of windows.
    pub window_u: f64,
    /// U-value of doors.
    pub door_u: f64,
    /// U-value of the roof.
    pub roof_u: f64,
    /// U-value of the lowest floor.
    pub floor_u: f64,
    /// The share of the year the people, lighting and equipment of the rooms are at work.
    pub in_use: f64,
    /// Warm water per person and year, in kilowatt hours.
    pub water: f64,
    /// The heat a unit of energy gives: below one for a boiler, above for a heat pump.
    pub heating_yield: f64,
    /// The cold a unit of electricity gives.
    pub cooling_yield: f64,
    /// Kilograms of carbon dioxide per kilowatt hour of the energy that heats.
    pub heat_carbon: f64,
    /// Kilograms of carbon dioxide per kilowatt hour of electricity.
    pub power_carbon: f64,
    /// Light through the glass of a window.
    pub glass: f64,
    /// The height the daylight is wanted at, over the floor.
    pub desk: f64,
    /// What a meter around a window lets through beside its area, in watts per kelvin.
    pub bridge_window: f64,
    /// What a meter of outside wall lets through where the floors meet it, in watts per kelvin.
    pub bridge_edge: f64,
    /// How much colder the rooms may be at night, in kelvin; the hourly figures only.
    pub night: f64,
    /// The share of the sun the blinds keep out when it is strong; the hourly figures only.
    pub blinds: f64,
    /// The times an hour open windows change the air of a room; the comfort only.
    pub open_air: f64,
    /// What people do, in met; the comfort only.
    pub activity: f64,
    /// What people wear on cold days, in clo; the comfort only.
    pub winter_clothes: f64,
    /// What people wear on warm days, in clo; the comfort only.
    pub summer_clothes: f64,
}

/// A mild climate by the sea and a gas boiler, until a value is given.
impl Default for Settings {
    fn default() -> Self {
        let design = Design::default();
        Self {
            latitude: 41.0,
            january: 6.0,
            july: 25.0,
            winter_sun: 0.4,
            summer_sun: 0.58,
            window_u: design.window,
            door_u: design.door,
            roof_u: design.roof,
            floor_u: design.floor,
            in_use: 0.3,
            water: 600.0,
            heating_yield: 0.92,
            cooling_yield: 3.0,
            heat_carbon: 0.2,
            power_carbon: 0.42,
            glass: 0.7,
            desk: 0.85,
            bridge_window: 0.05,
            bridge_edge: 0.15,
            night: 0.0,
            blinds: 0.0,
            open_air: 3.0,
            activity: 1.2,
            winter_clothes: 1.0,
            summer_clothes: 0.5,
        }
    }
}

impl Settings {
    /// The settings of the project of `snapshot`.
    #[must_use]
    pub fn of(snapshot: &Snapshot) -> Self {
        spatial::objects(snapshot, PROJECT)
            .first()
            .and_then(|p| Self::parse(types::text(&p.values, project::PERFORMANCE)?))
            .unwrap_or_default()
    }

    /// The settings the text of the project record holds, when they are sound.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        serde_json::from_str::<Self>(text).ok().filter(Self::valid)
    }

    /// The text the project record keeps.
    #[must_use]
    pub fn to_text(&self) -> Option<String> {
        serde_json::to_string(self).ok()
    }

    /// Whether every number is in range.
    #[must_use]
    pub fn valid(&self) -> bool {
        let within = |v: f64, low: f64, high: f64| (low..=high).contains(&v);
        within(self.latitude, -90.0, 90.0)
            && [self.january, self.july]
                .iter()
                .all(|t| within(*t, -60.0, 60.0))
            && [self.winter_sun, self.summer_sun]
                .iter()
                .all(|v| within(*v, 0.05, 0.8))
            && [self.window_u, self.door_u, self.roof_u, self.floor_u]
                .iter()
                .all(|v| within(*v, 0.0, 10.0))
            && [self.in_use, self.glass, self.blinds]
                .iter()
                .all(|v| within(*v, 0.0, 1.0))
            && within(self.water, 0.0, 10_000.0)
            && [self.heating_yield, self.cooling_yield]
                .iter()
                .all(|v| within(*v, 0.1, 20.0))
            && [self.heat_carbon, self.power_carbon]
                .iter()
                .all(|v| within(*v, 0.0, 5.0))
            && within(self.desk, 0.0, 2.0)
            && [self.bridge_window, self.bridge_edge]
                .iter()
                .all(|v| within(*v, 0.0, 2.0))
            && within(self.night, 0.0, 15.0)
            && within(self.open_air, 0.0, 50.0)
            && within(self.activity, 0.8, 4.0)
            && [self.winter_clothes, self.summer_clothes]
                .iter()
                .all(|v| within(*v, 0.0, 2.0))
    }

    /// `low` in January, `high` in July and a wave between them, in month `month` from 0; south of
    /// the equator the same, since both months are given.
    fn wave(low: f64, high: f64, month: u32) -> f64 {
        let angle = TAU * (f64::from(month) - 6.0) / 12.0;
        f64::midpoint(low, high) + (high - low) / 2.0 * angle.cos()
    }

    /// The mean temperature outside in `month`, from 0.
    #[must_use]
    pub fn outside(&self, month: u32) -> f64 {
        Self::wave(self.january, self.july, month)
    }

    /// The sun on a square meter of wall in `month` (from 0), in kilowatt hours; `azimuth` is
    /// where the wall faces, in radians from true north, clockwise.
    ///
    /// The day in the middle of the month stands for all of it. What the sky lets through is split
    /// into sun and sky by the daily correlation of Erbs, the sky is even and the ground gives a
    /// fifth back.
    #[must_use]
    pub fn sun_on_wall(&self, month: u32, azimuth: f64) -> f64 {
        let light = self.sunlight(month);
        let straight: f64 = light
            .beams
            .iter()
            .map(|([height, around], energy)| {
                energy * (height.cos() * (around - azimuth).cos()).max(0.0)
            })
            .sum();
        straight + light.sky / 2.0 + light.level * GROUND / 2.0
    }

    /// The sunlight of `month` (from 0), as [`Self::sun_on_wall`] says.
    pub(crate) fn sunlight(&self, month: u32) -> Sunlight {
        const STEPS: u32 = 96;
        let day = 30.4 * f64::from(month) + 15.0;
        let declination = 23.45_f64.to_radians() * (TAU * (284.0 + day) / 365.0).sin();
        let far = 1.0 + 0.033 * (TAU * day / 365.0).cos();
        let phi = self.latitude.to_radians();
        let mut level = 0.0;
        let mut ways = Vec::new();
        for step in 0..STEPS {
            let hour = TAU * (f64::from(step) + 0.5) / f64::from(STEPS) - PI;
            let up = phi.sin() * declination.sin() + phi.cos() * declination.cos() * hour.cos();
            if up <= 0.0 {
                continue;
            }
            // Toward the sun: east and north.
            let east = -declination.cos() * hour.sin();
            let north = declination.sin() * phi.cos() - declination.cos() * hour.cos() * phi.sin();
            level += up;
            ways.push([up.clamp(-1.0, 1.0).asin(), east.atan2(north)]);
        }
        if level <= 0.0 {
            return Sunlight::default();
        }
        let hours = 24.0 / f64::from(STEPS);
        let k = Self::wave(self.winter_sun, self.summer_sun, month);
        let total = SOLAR * far * level * hours * k;
        let sunset = (-phi.tan() * declination.tan()).clamp(-1.0, 1.0).acos();
        let diffuse = if sunset <= 81.4_f64.to_radians() {
            1.0 - 0.2727 * k + 2.4495 * k.powi(2) - 11.9514 * k.powi(3) + 9.3879 * k.powi(4)
        } else {
            1.0 + 0.2832 * k - 2.5557 * k.powi(2) + 0.8448 * k.powi(3)
        }
        .clamp(0.14, 1.0);
        let whole = total * DAYS.get(month as usize).copied().unwrap_or(30.4);
        let each = whole * (1.0 - diffuse) / level;
        Sunlight {
            beams: ways.into_iter().map(|way| (way, each)).collect(),
            sky: whole * diffuse,
            level: whole,
        }
    }
}

/// The sunlight of a month, in kilowatt hours per square meter.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sunlight {
    /// The sun straight on, by the way to it: its height and its azimuth from true north.
    pub beams: Vec<([f64; 2], f64)>,
    /// The light of the sky on level ground.
    pub sky: f64,
    /// All the light on level ground.
    pub level: f64,
}

/// The azimuth from true north, clockwise, of the direction `normal` in the project.
pub(crate) fn azimuth(true_north: f64, normal: [f64; 2]) -> f64 {
    FRAC_PI_2 + true_north - normal[1].atan2(normal[0])
}

/// The year of one room or of all, in kilowatt hours.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Year {
    /// The room; `None` for the building.
    pub room: Option<ObjectId>,
    /// Its number and name.
    pub name: String,
    /// The floor area in square meters.
    pub area: f64,
    /// The heat needed in each month.
    pub heating: [f64; 12],
    /// The heat to take away in each month.
    pub cooling: [f64; 12],
    /// The electricity of the lighting.
    pub lighting: f64,
    /// The electricity of the equipment.
    pub equipment: f64,
    /// The heat of the warm water.
    pub water: f64,
    /// Whether a wall without known materials took an assumed U-value.
    pub assumed: bool,
}

impl Year {
    /// The energy bought for heating and warm water, for cooling, lighting and equipment.
    #[must_use]
    pub fn bought(&self, settings: &Settings) -> [f64; 4] {
        let heat = self.heating.iter().sum::<f64>() + self.water;
        [
            heat / settings.heating_yield,
            self.cooling.iter().sum::<f64>() / settings.cooling_yield,
            self.lighting,
            self.equipment,
        ]
    }

    /// The carbon dioxide of the energy bought, in kilograms.
    #[must_use]
    pub fn carbon(&self, settings: &Settings) -> f64 {
        let [heat, power @ ..] = self.bought(settings);
        heat * settings.heat_carbon + power.iter().sum::<f64>() * settings.power_carbon
    }

    /// The energy bought per square meter of floor.
    #[must_use]
    pub fn intensity(&self, settings: &Settings) -> f64 {
        if self.area > 0.0 {
            self.bought(settings).iter().sum::<f64>() / self.area
        } else {
            0.0
        }
    }
}

/// The part of `gains` over `losses` (their ratio) that is of use, for a building whose heat
/// lasts `lasts` hours: the utilization factor of the monthly method.
fn of_use(ratio: f64, lasts: f64) -> f64 {
    let a = 1.0 + lasts / 15.0;
    if ratio <= 0.0 {
        1.0
    } else if (ratio - 1.0).abs() < 1.0e-6 {
        a / (a + 1.0)
    } else {
        (1.0 - ratio.powf(a)) / (1.0 - ratio.powf(a + 1.0))
    }
}

/// What the year of the room of `load` has in common in every month: its area, its lighting,
/// equipment and warm water.
pub(crate) fn same_all_year(load: &Load, space: &loads::Space, settings: &Settings) -> Year {
    let mut out = Year {
        room: load.room,
        name: load.name.clone(),
        area: load.area,
        assumed: load.assumed,
        ..Year::default()
    };
    let hours = 8766.0;
    let lighting = load.area * space.lighting * settings.in_use / 1000.0;
    let equipment = load.area * space.equipment * settings.in_use / 1000.0;
    out.lighting = lighting * hours;
    out.equipment = equipment * hours;
    // The use of a room says how many are in it at once, and most rooms of a home share theirs:
    // the water goes by the area, one person for every 30 square meters at most.
    out.water = load.people.min(load.area / 30.0) * settings.water;
    out
}

/// The year of the room of `load`.
fn year_of(load: &Load, space: &loads::Space, settings: &Settings, north: f64) -> Year {
    let mut out = same_all_year(load, space, settings);
    let lighting = load.area * space.lighting * settings.in_use / 1000.0;
    let equipment = load.area * space.equipment * settings.in_use / 1000.0;
    let people = load.people * loads::PERSON * settings.in_use / 1000.0;
    let loss = load.conductance + load.air;
    if loss <= 0.0 {
        return out;
    }
    let lasts = STORAGE * load.area / loss;
    for month in 0..12_u32 {
        let time = DAYS.get(month as usize).copied().unwrap_or(30.4) * 24.0;
        let sun: f64 = load
            .windows
            .iter()
            .map(|w| {
                w.width * w.height * PASSES * settings.sun_on_wall(month, azimuth(north, w.normal))
            })
            .sum();
        let gains = sun + (lighting + equipment + people) * time;
        let lost = |inside: f64| loss * (inside - settings.outside(month)) * time / 1000.0;
        let cold = lost(space.heating);
        let warm = lost(space.cooling);
        let heating = if cold <= 0.0 {
            0.0
        } else {
            cold - of_use(gains / cold, lasts) * gains
        };
        let cooling = if warm <= 0.0 {
            gains - warm
        } else {
            gains - of_use(warm / gains.max(1.0e-9), lasts) * warm
        };
        if let (Some(h), Some(c)) = (
            out.heating.get_mut(month as usize),
            out.cooling.get_mut(month as usize),
        ) {
            *h = heating.max(0.0);
            *c = cooling.max(0.0);
        }
    }
    out
}

/// The loads of the enclosed rooms by the U-values of `settings`, with the thermal bridges
/// around the windows and along the floors.
pub(crate) fn rooms(snapshot: &Snapshot, settings: &Settings) -> Vec<Load> {
    let design = Design {
        window: settings.window_u,
        door: settings.door_u,
        roof: settings.roof_u,
        floor: settings.floor_u,
        ..Design::default()
    };
    let mut out = loads::of(snapshot, &design);
    for load in &mut out {
        let around: f64 = load
            .windows
            .iter()
            .map(|w| 2.0 * (w.width + w.height))
            .sum();
        load.conductance += around * settings.bridge_window + load.edge * settings.bridge_edge;
    }
    out
}

/// The year of all of `rooms` together.
pub(crate) fn total<'a>(rooms: impl Iterator<Item = &'a Year>) -> Year {
    let mut all = Year::default();
    for room in rooms {
        all.area += room.area;
        all.lighting += room.lighting;
        all.equipment += room.equipment;
        all.water += room.water;
        all.assumed |= room.assumed;
        for (sum, v) in all.heating.iter_mut().zip(room.heating) {
            *sum += v;
        }
        for (sum, v) in all.cooling.iter_mut().zip(room.cooling) {
            *sum += v;
        }
    }
    all
}

/// The year of the building and of every enclosed room.
#[must_use]
pub fn energy(snapshot: &Snapshot, settings: &Settings) -> (Year, Vec<Year>) {
    let north = Coordinates::of(snapshot).true_north;
    let spaces = loads::spaces(snapshot);
    let years: Vec<Year> = rooms(snapshot, settings)
        .iter()
        .map(|load| {
            let space = load
                .room
                .and_then(|r| spaces.get(&r))
                .map_or_else(loads::Space::default, |(_, s)| s.clone());
            year_of(load, &space, settings, north)
        })
        .collect();
    (total(years.iter()), years)
}

/// What one material, or the windows or the doors, cost the climate.
#[derive(Debug, Clone, PartialEq)]
pub struct Footprint {
    /// The material; the type key for windows and doors.
    pub material: String,
    /// The number of elements.
    pub elements: usize,
    /// The mass in kilograms; 0 for windows and doors, which go by their area.
    pub mass: f64,
    /// The carbon dioxide equivalent in kilograms.
    pub carbon: f64,
    /// Whether the material has no factor or no density, so nothing is counted for it.
    pub unknown: bool,
}

/// The carbon of the materials, largest first.
///
/// Counted are the layers of walls, floors, ceilings and roofs, the columns, beams and
/// foundations, the reinforcement, and the windows and doors by their area.
#[must_use]
pub fn carbon(snapshot: &Snapshot) -> Vec<Footprint> {
    let library = Library::of(snapshot);
    let mut out: BTreeMap<String, Footprint> = BTreeMap::new();
    let mut add = |name: &str, elements: usize, mass: f64, carbon: f64, unknown: bool| {
        let row = out
            .entry(crate::names::fold(name))
            .or_insert_with(|| Footprint {
                material: name.to_owned(),
                elements: 0,
                mass: 0.0,
                carbon: 0.0,
                unknown: false,
            });
        row.elements += elements;
        row.mass += mass;
        row.carbon += carbon;
        row.unknown |= unknown;
    };
    for row in schedule::takeoff(snapshot) {
        let mass = row.volume * row.record.density;
        let unknown = row.record.density <= 0.0;
        add(
            &row.material,
            row.elements.len(),
            mass,
            mass * row.record.carbon_factor,
            unknown,
        );
    }
    let steel = library.get("Steel").map_or(STEEL, |m| m.carbon_factor);
    for key in structural::KINDS {
        for object in spatial::objects(snapshot, key) {
            let Some(body) = structural::body(snapshot, &object) else {
                continue;
            };
            let (name, usual) = match body.section.class {
                Material::Concrete => ("Concrete", CONCRETE),
                Material::Steel => ("Steel", STEEL),
                Material::Timber => ("Timber", TIMBER),
                Material::Aluminium => ("Aluminium", ALUMINIUM),
            };
            let factor = library.get(name).map_or(usual, |m| m.carbon_factor);
            add(name, 1, body.mass(), body.mass() * factor, factor == 0.0);
        }
    }
    let bars: f64 = rebar::positions(snapshot)
        .iter()
        .map(|p| {
            #[expect(clippy::cast_precision_loss, reason = "a small count")]
            let bars = p.bars as f64;
            PI * p.diameter.powi(2) / 4.0 * p.length * bars * Material::Steel.density()
        })
        .sum();
    if bars > 0.0 {
        let count = spatial::objects(snapshot, types::REBAR).len();
        add("Steel", count, bars, bars * steel, false);
    }
    for (key, factor) in [(types::WINDOW, WINDOW_CARBON), (types::DOOR, DOOR_CARBON)] {
        for object in spatial::objects(snapshot, key) {
            let area = quantity::insert(snapshot, &object)
                .and_then(|q| q.gross_area.or(q.net_area))
                .unwrap_or(0.0);
            add(key, 1, 0.0, area * factor, false);
        }
    }
    let mut rows: Vec<Footprint> = out.into_values().collect();
    rows.sort_by(|a, b| b.carbon.total_cmp(&a.carbon));
    rows
}

/// The daylight of one room.
#[derive(Debug, Clone, PartialEq)]
pub struct Daylight {
    /// The room.
    pub room: ObjectId,
    /// Its number and name.
    pub name: String,
    /// The storey that owns it.
    pub storey: Option<ObjectId>,
    /// The elevation of its floor.
    pub level: f64,
    /// The distance of the points.
    pub step: f64,
    /// The points in plan, each with its daylight factor in percent.
    pub points: Vec<([f64; 2], f64)>,
    /// The mean of the points.
    pub average: f64,
    /// The share of the points with at least two percent.
    pub lit: f64,
}

/// The daylight factor that makes a point lit, in percent.
pub const LIT: f64 = 2.0;
/// The usual distance of the points, in meters.
const STEP: f64 = 0.5;
/// The most points in a room; a larger room gets them farther apart.
const MOST_POINTS: f64 = 600.0;
/// The size of the pieces a window is cut into.
const PIECE: f64 = 0.3;
/// The mean light the surfaces of a room give back, and those below and above the middle of its
/// windows.
const REFLECT: (f64, f64, f64) = (0.5, 0.35, 0.6);
/// What dirt and the frame leave of a window.
const CLEAN: f64 = 0.8;
/// The light of a neighbor against the mean of the sky it hides.
const NEIGHBOR: f64 = 0.2;

/// Whether the segments `a` to `b` and `c` to `d` cross.
pub(crate) fn cross(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let side = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
    };
    side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}

/// A piece of a window.
struct Piece {
    at: [f64; 3],
    window: Opening,
    area: f64,
}

fn pieces(window: &Opening) -> Vec<Piece> {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to a small count"
    )]
    let parts = |size: f64| (size / PIECE).ceil().clamp(2.0, 12.0) as u32;
    let (across, up) = (parts(window.width), parts(window.height));
    let along = [-window.normal[1], window.normal[0]];
    let mut out = Vec::new();
    for i in 0..across {
        for j in 0..up {
            let s = ((f64::from(i) + 0.5) / f64::from(across) - 0.5) * window.width;
            let z = window.sill + (f64::from(j) + 0.5) / f64::from(up) * window.height;
            out.push(Piece {
                at: [
                    window.middle[0] + along[0] * s,
                    window.middle[1] + along[1] * s,
                    z,
                ],
                window: window.clone(),
                area: window.width * window.height / f64::from(across * up),
            });
        }
    }
    out
}

/// What stands in the way of the light from a point outside in a direction.
pub type Hidden<'a> = &'a dyn Fn([f64; 3], [f64; 3]) -> bool;

/// The daylight factor at `at` from the sky and the neighbors seen through `pieces`, as a share.
///
/// `edges` are the sides of the room: the line of sight crosses the one the window is in, and a
/// second one hides the window.
fn seen(at: [f64; 3], pieces: &[Piece], edges: &[[[f64; 2]; 2]], hidden: Hidden<'_>) -> f64 {
    let mut sum = 0.0;
    for piece in pieces {
        let d = [
            piece.at[0] - at[0],
            piece.at[1] - at[1],
            piece.at[2] - at[2],
        ];
        let square = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        let long = square.sqrt();
        let up = d[2] / long;
        let through = (d[0] * piece.window.normal[0] + d[1] * piece.window.normal[1]) / long;
        if up <= 0.0 || through <= 0.0 {
            continue;
        }
        let (from, to) = ([at[0], at[1]], [piece.at[0], piece.at[1]]);
        if edges
            .iter()
            .filter(|[a, b]| cross(from, to, *a, *b))
            .count()
            > 1
        {
            continue;
        }
        let way = [d[0] / long, d[1] / long, up];
        // The sky of the CIE under clouds, against the light it gives an open level surface.
        let sky = (1.0 + 2.0 * up) / 3.0 / (7.0 * PI / 9.0);
        // The reveal: where the line enters the wall it has to be within the opening too.
        let back = piece.window.depth / through;
        let enters = [0, 1, 2].map(|k: usize| piece.at[k] - way[k] * back);
        let aside = (enters[1] - piece.window.middle[1]) * piece.window.normal[0]
            - (enters[0] - piece.window.middle[0]) * piece.window.normal[1];
        if aside.abs() > piece.window.width / 2.0 || enters[2] < piece.window.sill || back > long {
            continue;
        }
        let start = [0, 1, 2].map(|k: usize| piece.at[k] + way[k] * 0.02);
        let light = if hidden(start, way) {
            NEIGHBOR / PI
        } else {
            sky
        };
        sum += light * up * through * piece.area / square;
    }
    sum
}

/// The daylight of every enclosed room with windows in an outside wall; rooms without get a grid
/// of zeros. `go_on` is asked between rooms and ends the work when it says no.
#[must_use]
pub fn daylight(
    snapshot: &Snapshot,
    settings: &Settings,
    hidden: Hidden<'_>,
    go_on: &dyn Fn() -> bool,
) -> Vec<Daylight> {
    let loads: BTreeMap<ObjectId, Load> = loads::of(snapshot, &Design::default())
        .into_iter()
        .filter_map(|l| l.room.map(|r| (r, l)))
        .collect();
    let mut out = Vec::new();
    for storey in spatial::objects(snapshot, types::STOREY) {
        for entry in crate::room::of_storey(snapshot, storey.id) {
            if !go_on() {
                return out;
            }
            let Some(load) = loads.get(&entry.id) else {
                continue;
            };
            let outer = &entry.footprint.polygon;
            let holes = &entry.footprint.holes;
            let edges: Vec<[[f64; 2]; 2]> = std::iter::once(outer)
                .chain(holes)
                .flat_map(|l| {
                    l.iter()
                        .zip(l.iter().cycle().skip(1))
                        .map(|(a, b)| [*a, *b])
                })
                .collect();
            let pieces: Vec<Piece> = load.windows.iter().flat_map(pieces).collect();
            let height = (entry.top - entry.base).max(0.0);
            let glazed: f64 = load.windows.iter().map(|w| w.width * w.height).sum();
            let around: f64 = edges
                .iter()
                .map(|[a, b]| (b[0] - a[0]).hypot(b[1] - a[1]))
                .sum();
            let surface = 2.0 * load.area + around * height;
            // The light the room reflects, by the formula of split flux for an open view.
            let reflected = if surface > 0.0 {
                glazed / (surface * (1.0 - REFLECT.0)) * (39.0 * REFLECT.1 + 5.0 * REFLECT.2)
            } else {
                0.0
            };
            let passes = settings.glass * CLEAN;
            let step = STEP.max((load.area / MOST_POINTS).sqrt());
            let z = entry.base + settings.desk;
            let mut points = Vec::new();
            for at in grid(outer, step) {
                if !inside(outer, at) || holes.iter().any(|h| inside(h, at)) {
                    continue;
                }
                let direct = seen([at[0], at[1], z], &pieces, &edges, hidden) * 100.0;
                points.push((at, (direct + reflected) * passes));
            }
            if points.is_empty() {
                continue;
            }
            #[expect(clippy::cast_precision_loss, reason = "a small count")]
            let count = points.len() as f64;
            #[expect(clippy::cast_precision_loss, reason = "a small count")]
            let lit = points.iter().filter(|p| p.1 >= LIT).count() as f64;
            out.push(Daylight {
                room: entry.id,
                name: load.name.clone(),
                storey: Some(storey.id),
                level: entry.base,
                step,
                average: points.iter().map(|p| p.1).sum::<f64>() / count,
                lit: lit / count,
                points,
            });
        }
    }
    out
}

/// The middles of the squares of `step` that cover `polygon`.
pub(crate) fn grid(polygon: &[[f64; 2]], step: f64) -> Vec<[f64; 2]> {
    let span = |i: usize| {
        polygon
            .iter()
            .filter_map(|p| p.get(i))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| {
                (l.min(*v), h.max(*v))
            })
    };
    let ((x0, x1), (y0, y1)) = (span(0), span(1));
    if !(x0.is_finite() && y0.is_finite()) {
        return Vec::new();
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to a small count"
    )]
    let count = |size: f64| (size / step).ceil().clamp(1.0, 500.0) as u32;
    let (nx, ny) = (count(x1 - x0), count(y1 - y0));
    // The squares sit in the middle of the room, so both sides have the same margin.
    let from = |low: f64, high: f64, n: u32| {
        f64::midpoint(low, high) - f64::from(n) * step / 2.0 + step / 2.0
    };
    let (sx, sy) = (from(x0, x1, nx), from(y0, y1, ny));
    (0..ny)
        .flat_map(|j| (0..nx).map(move |i| [sx + f64::from(i) * step, sy + f64::from(j) * step]))
        .collect()
}
