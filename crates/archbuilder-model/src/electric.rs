//! What the electrical figures of a project are made with, and the light of its rooms.
//!
//! - Settings: the share of the connected load of each kind that is drawn at the same time, the
//!   reserve of a board, the boards on one phase and the light wanted in single rooms. They are
//!   kept with the project; what follows from them is derived and never stored.
//! - Light: the lamps of a room on a grid of points at the height of a desk, by the inverse square
//!   law, and one even part for the light the surfaces of the room give back.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;
use std::sync::Arc;

use arc_base::ObjectId;
use arc_doc::Snapshot;
use serde::{Deserialize, Serialize};

use crate::family::def::Category;
use crate::family::library::LIGHT;
use crate::family::loaded::{self, Component};
use crate::floor::inside;
use crate::performance::{cross, grid};
use crate::photometry::Spread;
use crate::protection::Supply;
use crate::room::{self, State};
use crate::types::{self, COMPONENT, PROJECT, STOREY, family_type, project};
use crate::{names, spatial};

/// The most bytes of the settings in the project record.
pub const MAX_BYTES: u64 = 262_144;
/// The most rooms and boards the settings name.
const MAX_NAMED: usize = 4096;
/// The light allowed as a target, in lux.
pub const LUX_RANGE: (f64, f64) = (1.0, 5000.0);
/// The light the surfaces of a room give back, as a mean of ceiling, walls and floor.
const REFLECTED: f64 = 0.5;
/// The distance of the points of a room, and the most of them.
const STEP: f64 = 0.5;
const MOST_POINTS: f64 = 600.0;
/// How far lamps stay below the top of a room without a ceiling: the slab above is there.
const BELOW_TOP: f64 = 0.3;
/// The most lamps a room is laid out with.
pub const MOST_LAMPS: u32 = 400;

/// The kinds of load that are drawn at the same time to a different share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// Lamps.
    Lighting,
    /// Sockets.
    Sockets,
    /// Fans, pumps, heating and cooling.
    Machines,
    /// Everything else.
    Other,
}

impl Class {
    /// Every class, in the order of the figures.
    pub const ALL: [Self; 4] = [Self::Lighting, Self::Sockets, Self::Machines, Self::Other];

    /// The class of the loads of a family of `category`.
    #[must_use]
    pub const fn of(category: Category) -> Self {
        match category {
            Category::LightingFixture | Category::LightingDevice => Self::Lighting,
            Category::ElectricalFixture => Self::Sockets,
            Category::MechanicalEquipment
            | Category::AirTerminal
            | Category::DuctAccessory
            | Category::PipeAccessory => Self::Machines,
            _ => Self::Other,
        }
    }

    /// Its place in the figures.
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// What the electrical figures are made with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// The share of the connected lighting drawn at the same time.
    pub lighting: f64,
    /// The share of the sockets.
    pub sockets: f64,
    /// The share of fans, pumps, heating and cooling.
    pub machines: f64,
    /// The share of everything else.
    pub other: f64,
    /// What a board keeps free, as a share of its demand.
    pub reserve: f64,
    /// What age and dust leave of the light of a lamp.
    pub upkeep: f64,
    /// The height the light is wanted at, over the floor.
    pub desk: f64,
    /// The light wanted in single rooms, in lux, by identifier; others go by their name.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub rooms: BTreeMap<String, f64>,
    /// The boards on one phase, by identifier; others have three.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub single: BTreeSet<String>,
    /// The lamps each switch turns on, by identifier.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub switches: BTreeMap<String, BTreeSet<String>>,
    /// What the building is fed by.
    #[serde(skip_serializing_if = "Supply::is_usual")]
    pub supply: Supply,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lighting: 0.9,
            sockets: 0.4,
            machines: 0.8,
            other: 0.7,
            reserve: 0.2,
            upkeep: 0.8,
            desk: 0.85,
            rooms: BTreeMap::new(),
            single: BTreeSet::new(),
            switches: BTreeMap::new(),
            supply: Supply::default(),
        }
    }
}

impl Settings {
    /// The settings of the project of `snapshot`.
    #[must_use]
    pub fn of(snapshot: &Snapshot) -> Self {
        spatial::objects(snapshot, PROJECT)
            .first()
            .and_then(|p| Self::parse(types::text(&p.values, project::ELECTRIC)?))
            .unwrap_or_default()
    }

    /// The settings the text of the project record holds, when they are sound.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        serde_json::from_str::<Self>(text).ok().filter(Self::valid)
    }

    /// The text the project record keeps, when it fits.
    #[must_use]
    pub fn to_text(&self) -> Option<String> {
        serde_json::to_string(self)
            .ok()
            .filter(|t| t.len() as u64 <= MAX_BYTES)
    }

    /// Whether every number is in range.
    #[must_use]
    pub fn valid(&self) -> bool {
        self.shares().iter().all(|v| (0.0..=1.0).contains(v))
            && (0.0..=1.0).contains(&self.reserve)
            && (0.1..=1.0).contains(&self.upkeep)
            && (0.0..=2.0).contains(&self.desk)
            && self.supply.valid()
            && self.rooms.len() <= MAX_NAMED
            && self.single.len() <= MAX_NAMED
            && self.switches.len() <= MAX_NAMED
            && self
                .rooms
                .values()
                .all(|v| (LUX_RANGE.0..=LUX_RANGE.1).contains(v))
    }

    /// The share of each class, in the order of [`Class::ALL`].
    #[must_use]
    pub const fn shares(&self) -> [f64; 4] {
        [self.lighting, self.sockets, self.machines, self.other]
    }

    /// Whether the board `id` has three phases.
    #[must_use]
    pub fn three_phase(&self, id: ObjectId) -> bool {
        self.single.is_empty() || !self.single.contains(&id.to_string())
    }

    /// The lamps the switch `id` turns on, whether they still exist or not.
    pub fn lamps_of(&self, id: ObjectId) -> impl Iterator<Item = ObjectId> + '_ {
        self.switches
            .get(&id.to_string())
            .into_iter()
            .flatten()
            .filter_map(|l| l.parse().ok())
    }

    /// The lamps that have a switch.
    #[must_use]
    pub fn switched(&self) -> BTreeSet<ObjectId> {
        let lamps = self.switches.values().flatten();
        lamps.filter_map(|l| l.parse().ok()).collect()
    }

    /// The light wanted in the room `id` called `name`, in lux.
    #[must_use]
    pub fn wanted(&self, id: ObjectId, name: &str) -> f64 {
        self.rooms
            .get(&id.to_string())
            .copied()
            .unwrap_or_else(|| usual(name))
    }
}

/// Parts of room names, folded, with the light usual there in lux: the values of EN 12464-1 for
/// work places, and a common practice for homes. The first part found counts.
const USUAL: [(&str, f64); 47] = [
    ("stair", 150.0),
    ("merdiven", 150.0),
    ("corridor", 100.0),
    ("koridor", 100.0),
    ("hallway", 100.0),
    ("lobby", 200.0),
    ("lobi", 200.0),
    ("garage", 75.0),
    ("garaj", 75.0),
    ("parking", 75.0),
    ("otopark", 75.0),
    ("storage", 100.0),
    ("store", 100.0),
    ("depo", 100.0),
    ("kiler", 100.0),
    ("pantry", 100.0),
    ("technical", 200.0),
    ("teknik", 200.0),
    ("kitchen", 300.0),
    ("mutfak", 300.0),
    ("bath", 200.0),
    ("banyo", 200.0),
    ("toilet", 200.0),
    ("tuvalet", 200.0),
    ("wc", 200.0),
    ("laundry", 200.0),
    ("çamaşir", 200.0),
    ("class", 500.0),
    ("derslik", 500.0),
    ("sinif", 500.0),
    ("meeting", 500.0),
    ("toplanti", 500.0),
    ("study", 500.0),
    ("office", 500.0),
    ("ofis", 500.0),
    ("büro", 500.0),
    ("çalişma", 500.0),
    ("shop", 300.0),
    ("mağaza", 300.0),
    ("dükkan", 300.0),
    ("bedroom", 100.0),
    ("yatak", 100.0),
    ("living", 150.0),
    ("salon", 150.0),
    ("oturma", 150.0),
    ("hol", 100.0),
    ("antre", 100.0),
];

/// The light usual in a room called `name`.
#[must_use]
pub fn usual(name: &str) -> f64 {
    let name = names::fold(name);
    USUAL
        .iter()
        .find(|(part, _)| name.contains(part))
        .map_or(200.0, |(_, lux)| *lux)
}

/// The glare usual as the limit in rooms by a part of their name, by EN 12464-1; the first that
/// fits counts.
const GLARE: [(&str, f64); 24] = [
    ("corridor", 28.0),
    ("koridor", 28.0),
    ("hol", 28.0),
    ("hallway", 28.0),
    ("stair", 25.0),
    ("merdiven", 25.0),
    ("storage", 25.0),
    ("depo", 25.0),
    ("garage", 25.0),
    ("garaj", 25.0),
    ("parking", 25.0),
    ("otopark", 25.0),
    ("technical", 25.0),
    ("teknik", 25.0),
    ("class", 19.0),
    ("derslik", 19.0),
    ("sinif", 19.0),
    ("meeting", 19.0),
    ("toplanti", 19.0),
    ("study", 19.0),
    ("office", 19.0),
    ("ofis", 19.0),
    ("büro", 19.0),
    ("çalişma", 19.0),
];

/// The highest glare usual in a room called `name`, as a unified glare rating.
#[must_use]
pub fn usual_glare(name: &str) -> f64 {
    let name = names::fold(name);
    GLARE
        .iter()
        .find(|(part, _)| name.contains(part))
        .map_or(22.0, |(_, rating)| *rating)
}

/// The height of the eyes of a person who sits, over the floor.
const EYES: f64 = 1.2;
/// The most points a room is looked at from.
const MOST_SEATS: f64 = 200.0;
/// The least area that glows, in square meters: a point would dazzle without end.
const LEAST_GLOW: f64 = 0.005;

/// The light a lamp gives.
#[derive(Debug, Clone, PartialEq)]
pub struct Light {
    /// Lumen.
    pub flux: f64,
    /// Its color in kelvin.
    pub kelvin: f64,
    /// The full angle of the beam downward in radians; `None` to all sides.
    pub beam: Option<f64>,
    /// The load in volt-amperes.
    pub load: f64,
    /// How it spreads by the file of its maker, instead of the beam.
    pub spread: Option<Arc<Spread>>,
    /// What glows: its size along the lamp's own x and y and its height, in meters.
    pub size: [f64; 3],
}

/// Whether `component` is a lamp.
#[must_use]
pub fn is_lamp(snapshot: &Snapshot, component: &Component) -> bool {
    loaded::resolve(snapshot, component)
        .is_ok_and(|r| r.definition.header.category == Category::LightingFixture)
}

/// The light of `component`; `None` for what is no lamp.
#[must_use]
pub fn light(snapshot: &Snapshot, component: &Component) -> Option<Light> {
    if !is_lamp(snapshot, component) {
        return None;
    }
    let (_, numbers) = loaded::connectors(snapshot, component);
    let [flux, kelvin, beam] = LIGHT.map(|key| numbers.get(key).copied());
    // A lamp of a project made before lamps had light: that of its load. Signs have little.
    let load = numbers
        .get("apparent_load")
        .copied()
        .unwrap_or(0.0)
        .max(0.0);
    let spread = spatial::get(snapshot, component.family_type)
        .and_then(|o| Spread::parse(types::text(&o.values, family_type::PHOTOMETRY)?))
        .map(Arc::new);
    let flux = spread
        .as_ref()
        .map(|s| s.flux)
        .or(flux)
        .unwrap_or(if load >= 10.0 { 90.0 * load } else { 0.0 });
    let beam = Some(beam.unwrap_or(120.0))
        .filter(|b| *b > 0.0)
        .map(|b| b.min(180.0).to_radians());
    (flux > 0.0).then(|| Light {
        flux,
        kelvin: kelvin.unwrap_or(4000.0),
        beam: match &spread {
            Some(s) => s.points_down().then_some(PI),
            None => beam,
        },
        load,
        spread,
        size: size(snapshot, component).unwrap_or([0.1, 0.1, 0.0]),
    })
}

/// The size of the body of `component` along its own axes and upward.
fn size(snapshot: &Snapshot, component: &Component) -> Option<[f64; 3]> {
    let (corners, (low, high)) = loaded::standing(snapshot, component)?;
    let [a, b, _, d] = corners.as_slice() else {
        return None;
    };
    let long = |p: &[f64; 2], q: &[f64; 2]| (q[0] - p[0]).hypot(q[1] - p[1]);
    Some([long(a, b), long(a, d), high - low])
}

/// A lamp where it hangs.
#[derive(Debug, Clone, PartialEq)]
pub struct Lamp {
    /// Where its light comes from.
    pub at: [f64; 3],
    /// The angle of its own x axis in the plan, in radians.
    pub turn: f64,
    /// Its light.
    pub light: Light,
}

/// The lamp `component`, on a storey at `level`.
fn lamp(snapshot: &Snapshot, component: &Component, level: f64) -> Option<Lamp> {
    let light = light(snapshot, component)?;
    let (corners, (low, high)) = loaded::standing(snapshot, component)?;
    let mean = |k: usize| corners.iter().filter_map(|c| c.get(k)).sum::<f64>() / 4.0;
    let z = if light.beam.is_some() {
        low
    } else {
        f64::midpoint(low, high)
    };
    let turn = match corners.as_slice() {
        [a, b, ..] => (b[1] - a[1]).atan2(b[0] - a[0]),
        _ => 0.0,
    };
    Some(Lamp {
        at: [mean(0), mean(1), level + z],
        turn,
        light,
    })
}

impl Lamp {
    /// The light on a level surface at `p` straight from the lamp, in lux.
    fn on(&self, p: [f64; 3]) -> f64 {
        let d = [0, 1, 2].map(|k: usize| self.at[k] - p[k]);
        let square = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        if d[2] <= 0.0 || square < 1.0e-6 {
            return 0.0;
        }
        self.toward(p) * d[2] / square.sqrt() / square
    }

    /// Straight down and about the vertical axis, in radians: the angles of the way from the lamp
    /// to `p`. The second counts from the plane C0 of its file, whose longer side lies along the
    /// longer side of the lamp.
    fn angles(&self, p: [f64; 3]) -> (f64, f64) {
        let d = [0, 1, 2].map(|k: usize| p[k] - self.at[k]);
        let level = d[0].hypot(d[1]);
        let around = d[1].atan2(d[0]) - self.turn - self.light.across();
        (level.atan2(-d[2]), around)
    }

    /// The strength of the lamp toward `p`, in candela.
    #[must_use]
    pub fn toward(&self, p: [f64; 3]) -> f64 {
        let (down, around) = self.angles(p);
        self.light.strength(down, around)
    }

    /// The area that glows as seen from `p`, in square meters.
    fn glowing(&self, p: [f64; 3]) -> f64 {
        let (down, around) = self.angles(p);
        let size = match &self.light.spread {
            Some(s) if s.size[0] * s.size[1] > 0.0 => s.size,
            // A lamp that shines down glows below only.
            _ if self.light.beam.is_some() => [self.light.size[0], self.light.size[1], 0.0],
            _ => self.light.size,
        };
        Spread::seen_area(size, down, around).max(LEAST_GLOW)
    }
}

impl Light {
    /// The angle from the lamp's own x axis to the plane C0 of its file: a quarter turn when the
    /// longer side of what glows would lie across the lamp else.
    #[must_use]
    pub fn across(&self) -> f64 {
        let crossed = self.spread.as_ref().is_some_and(|spread| {
            let (own, told) = (self.size, spread.size);
            (own[0] - own[1]) * (told[0] - told[1]) < -1.0e-9
        });
        if crossed { PI / 2.0 } else { 0.0 }
    }

    /// The strength in candela at `down` from straight down and `around` from C0, in radians.
    #[must_use]
    pub fn strength(&self, down: f64, around: f64) -> f64 {
        if let Some(spread) = &self.spread {
            return spread.strength(down, around);
        }
        self.beam.map_or(self.flux / (4.0 * PI), |b| {
            let slope = down.cos();
            if slope <= 0.0 {
                return 0.0;
            }
            // Half the strength at the edge of the beam.
            let edge = (b / 2.0).cos();
            let power = if edge > 1.0e-6 {
                0.5_f64.ln() / edge.ln()
            } else {
                0.0
            };
            self.flux * (power + 1.0) / (2.0 * PI) * slope.powf(power)
        })
    }
}

/// A room as the light sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    /// The room.
    pub room: ObjectId,
    /// Its number and name.
    pub name: String,
    /// The storey that owns it.
    pub storey: ObjectId,
    /// The elevation of its floor.
    pub base: f64,
    /// The elevation of its top.
    pub top: f64,
    /// The outline.
    pub outer: Vec<[f64; 2]>,
    /// The holes in it.
    pub holes: Vec<Vec<[f64; 2]>>,
    /// The light wanted, in lux.
    pub wanted: f64,
    /// The highest glare that is usual.
    pub bearable: f64,
    /// The floor area.
    pub area: f64,
    /// The lamps in it, with their components.
    pub lamps: Vec<(ObjectId, Lamp)>,
}

impl Place {
    /// Whether `p` is in the room.
    #[must_use]
    pub fn holds(&self, p: [f64; 2]) -> bool {
        inside(&self.outer, p) && !self.holes.iter().any(|h| inside(h, p))
    }

    /// The underside of the ceiling over `p`, else a slab below the top of the room.
    #[must_use]
    pub fn under(&self, ceilings: &[std::sync::Arc<crate::ceiling::Derived>], p: [f64; 2]) -> f64 {
        ceilings
            .iter()
            .filter(|c| c.pieces().iter().any(|piece| inside(&piece.points, p)))
            .map(|c| c.underside_at(p))
            .filter(|z| *z > self.base + 1.0 && *z < self.top)
            .reduce(f64::min)
            .unwrap_or(self.top - BELOW_TOP)
    }

    fn edges(&self) -> Vec<[[f64; 2]; 2]> {
        std::iter::once(&self.outer)
            .chain(&self.holes)
            .flat_map(|l| {
                l.iter()
                    .zip(l.iter().cycle().skip(1))
                    .map(|(a, b)| [*a, *b])
            })
            .collect()
    }

    /// The light of `lamps` in the room.
    #[must_use]
    pub fn lit(&self, settings: &Settings, lamps: &[Lamp]) -> Lit {
        let step = STEP.max((self.area / MOST_POINTS).sqrt());
        let edges = self.edges();
        let around: f64 = edges
            .iter()
            .map(|[a, b]| (b[0] - a[0]).hypot(b[1] - a[1]))
            .sum();
        let surface = 2.0 * self.area + around * (self.top - self.base).max(0.0);
        let flux: f64 = lamps.iter().map(|l| l.light.flux).sum();
        let even = if surface > 0.0 {
            flux * REFLECTED / (surface * (1.0 - REFLECTED))
        } else {
            0.0
        };
        let z = self.base + settings.desk;
        let points: Vec<([f64; 2], f64)> = grid(&self.outer, step)
            .into_iter()
            .filter(|p| self.holds(*p))
            .map(|p| {
                let direct: f64 = lamps
                    .iter()
                    .filter(|l| {
                        let from = [l.at[0], l.at[1]];
                        !edges.iter().any(|[a, b]| cross(p, from, *a, *b))
                    })
                    .map(|l| l.on([p[0], p[1], z]))
                    .sum();
                (p, (direct + even) * settings.upkeep)
            })
            .collect();
        #[expect(clippy::cast_precision_loss, reason = "a small count")]
        let count = points.len().max(1) as f64;
        Lit {
            room: self.room,
            name: self.name.clone(),
            storey: self.storey,
            level: self.base,
            step,
            wanted: self.wanted,
            glare: self.glare(lamps, &edges, even),
            bearable: self.bearable,
            average: points.iter().map(|p| p.1).sum::<f64>() / count,
            least: points
                .iter()
                .map(|p| p.1)
                .reduce(f64::min)
                .unwrap_or_default(),
            lamps: lamps.len(),
            load: lamps.iter().map(|l| l.light.load).sum(),
            area: self.area,
            points,
        }
    }

    /// The unified glare rating (CIE 117) of `lamps` from the worst seat of the room: someone who
    /// sits at a point of a grid and looks along or across the room, against the light `even` that
    /// the surfaces give back. `None` where no lamp is in sight.
    fn glare(&self, lamps: &[Lamp], edges: &[[[f64; 2]; 2]], even: f64) -> Option<f64> {
        let turn = self.turn()?;
        let step = 1.0_f64.max((self.area / MOST_SEATS).sqrt());
        let back = (even / PI).max(1.0e-3);
        let mut worst = 0.0_f64;
        for p in grid(&self.outer, step)
            .into_iter()
            .filter(|p| self.holds(*p))
        {
            let eye = [p[0], p[1], self.base + EYES];
            let mut sums = [0.0; 4];
            for lamp in lamps {
                let d = [0, 1, 2].map(|k: usize| lamp.at[k] - eye[k]);
                let from = [lamp.at[0], lamp.at[1]];
                if d[2] <= 0.0 || edges.iter().any(|[a, b]| cross(p, from, *a, *b)) {
                    continue;
                }
                let square = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
                let strength = lamp.toward(eye);
                let bright = strength * strength / (lamp.glowing(eye) * square);
                let mut way = turn;
                for sum in &mut sums {
                    let ahead = d[0] * way.cos() + d[1] * way.sin();
                    let aside = d[1] * way.cos() - d[0] * way.sin();
                    way += PI / 2.0;
                    if ahead <= 0.0 {
                        continue;
                    }
                    // The position index of Guth, by its usual formula in degrees.
                    let tilt = aside.abs().atan2(d[2]).to_degrees();
                    let off = (ahead / square.sqrt()).clamp(-1.0, 1.0).acos().to_degrees();
                    let place = ((35.2 - 0.31889 * tilt - 1.22 * (-2.0 * tilt / 9.0).exp())
                        * 1.0e-3
                        * off
                        + (21.0 + 0.26667 * tilt - 0.002963 * tilt * tilt) * 1.0e-5 * off * off)
                        .exp();
                    *sum += bright / (place * place);
                }
            }
            worst = sums.into_iter().fold(worst, f64::max);
        }
        (worst > 0.0).then(|| (8.0 * (0.25 / back * worst).log10()).max(0.0))
    }

    /// The angle of the longest side.
    fn turn(&self) -> Option<f64> {
        let long = |[a, b]: &[[f64; 2]; 2]| (b[0] - a[0]).hypot(b[1] - a[1]);
        let [a, b] = self
            .edges()
            .into_iter()
            .max_by(|a, b| long(a).total_cmp(&long(b)))?;
        Some((b[1] - a[1]).atan2(b[0] - a[0]).rem_euclid(PI))
    }

    /// Where the fewest lamps with `light` at the elevation `z` go in even rows along the longest
    /// side so that the room gets the light it wants, with the angle of the rows; `None` when
    /// [`MOST_LAMPS`] are not enough.
    #[must_use]
    pub fn rows(&self, settings: &Settings, light: &Light, z: f64) -> Option<(Vec<[f64; 2]>, f64)> {
        let turn = self.turn()?;
        let (sin, cos) = turn.sin_cos();
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in &self.outer {
            let q = [p[0] * cos + p[1] * sin, p[1] * cos - p[0] * sin];
            for k in 0..2 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
        }
        let size = [hi[0] - lo[0], hi[1] - lo[1]];
        if !(size[0] > 0.0 && size[1] > 0.0) {
            return None;
        }
        let laid = |n: [u32; 2]| -> Vec<[f64; 2]> {
            (0..n[1])
                .flat_map(|j| (0..n[0]).map(move |i| [i, j]))
                .map(|at| {
                    let q = [0, 1].map(|k: usize| {
                        lo[k] + (f64::from(at[k]) + 0.5) / f64::from(n[k]) * size[k]
                    });
                    [q[0] * cos - q[1] * sin, q[0] * sin + q[1] * cos]
                })
                .filter(|p| self.holds(*p))
                .collect()
        };
        let mut n = [1_u32, 1];
        while n[0] * n[1] <= MOST_LAMPS {
            let places = laid(n);
            let lamps: Vec<Lamp> = places
                .iter()
                .map(|p| Lamp {
                    at: [p[0], p[1], z],
                    turn,
                    light: light.clone(),
                })
                .collect();
            let average = self.lit(settings, &lamps).average;
            if average >= self.wanted && !places.is_empty() {
                return Some((places, turn));
            }
            // One more row the way the lamps are farther apart; many at once while far too dark.
            let far = average > 0.0 && average * 4.0 < self.wanted && !places.is_empty();
            let more = |k: usize| if far { n[k] * 3 / 2 + 1 } else { n[k] + 1 };
            n = if size[0] / f64::from(n[0]) >= size[1] / f64::from(n[1]) {
                [more(0), n[1]]
            } else {
                [n[0], more(1)]
            };
        }
        None
    }
}

/// The light of one room.
#[derive(Debug, Clone, PartialEq)]
pub struct Lit {
    /// The room.
    pub room: ObjectId,
    /// Its number and name.
    pub name: String,
    /// The storey that owns it.
    pub storey: ObjectId,
    /// The elevation of its floor.
    pub level: f64,
    /// The distance of the points.
    pub step: f64,
    /// The points in plan, each with its light in lux.
    pub points: Vec<([f64; 2], f64)>,
    /// The light wanted.
    pub wanted: f64,
    /// The mean of the points.
    pub average: f64,
    /// The darkest point.
    pub least: f64,
    /// The unified glare rating from the worst seat; `None` where no lamp dazzles.
    pub glare: Option<f64>,
    /// The highest rating that is usual.
    pub bearable: f64,
    /// How many lamps it has.
    pub lamps: usize,
    /// Their load in volt-amperes.
    pub load: f64,
    /// The floor area.
    pub area: f64,
}

impl Lit {
    /// Whether the room has the light it wants, within one part in a hundred.
    #[must_use]
    pub fn enough(&self) -> bool {
        self.average >= self.wanted * 0.99
    }

    /// Whether the lamps dazzle more than is usual in such a room.
    #[must_use]
    pub fn dazzles(&self) -> bool {
        self.glare.is_some_and(|g| g > self.bearable + 0.05)
    }

    /// How even the light is: the darkest point against the mean.
    #[must_use]
    pub fn evenness(&self) -> f64 {
        if self.average > 0.0 {
            self.least / self.average
        } else {
            0.0
        }
    }
}

/// Every enclosed room with its lamps, by storey.
#[must_use]
pub fn places(snapshot: &Snapshot, settings: &Settings) -> Vec<Place> {
    let mut out = Vec::new();
    for storey in spatial::objects(snapshot, STOREY) {
        let level = spatial::storey_elevation(snapshot, &storey);
        let mut lamps: Vec<(ObjectId, Lamp)> = spatial::children(snapshot, COMPONENT, storey.id)
            .iter()
            .filter(|o| !crate::phase::is_demolished(snapshot, o.id))
            .filter_map(|o| Some((o.id, lamp(snapshot, &Component::of(o)?, level)?)))
            .collect();
        for entry in room::of_storey(snapshot, storey.id) {
            if entry.state() != State::Enclosed {
                continue;
            }
            let mut place = Place {
                room: entry.id,
                name: entry.room.number.as_ref().map_or_else(
                    || entry.room.name.clone(),
                    |n| format!("{n} {}", entry.room.name),
                ),
                storey: storey.id,
                base: entry.base,
                top: entry.top,
                wanted: settings.wanted(entry.id, &entry.room.name),
                bearable: usual_glare(&entry.room.name),
                area: room::net_area(snapshot, &entry).unwrap_or(0.0),
                outer: entry.footprint.polygon.clone(),
                holes: entry.footprint.holes.clone(),
                lamps: Vec::new(),
            };
            let (here, others) = lamps
                .into_iter()
                .partition(|(_, l)| place.holds([l.at[0], l.at[1]]));
            place.lamps = here;
            lamps = others;
            out.push(place);
        }
    }
    out
}

/// The light of every enclosed room. `go_on` is asked between rooms and ends the work when it
/// says no.
#[must_use]
pub fn rooms(snapshot: &Snapshot, settings: &Settings, go_on: &dyn Fn() -> bool) -> Vec<Lit> {
    places(snapshot, settings)
        .iter()
        .take_while(|_| go_on())
        .map(|place| {
            let lamps: Vec<Lamp> = place.lamps.iter().map(|(_, l)| l.clone()).collect();
            place.lit(settings, &lamps)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use arc_base::id::Identifier;

    fn hall(wanted: f64) -> Place {
        Place {
            room: Identifier::from_u128(1),
            name: String::new(),
            storey: Identifier::from_u128(2),
            base: 0.0,
            top: 3.0,
            outer: vec![[0.0, 0.0], [8.0, 0.0], [8.0, 5.0], [0.0, 5.0]],
            holes: Vec::new(),
            wanted,
            bearable: 19.0,
            area: 40.0,
            lamps: Vec::new(),
        }
    }

    const PANEL: Light = Light {
        flux: 3600.0,
        kelvin: 4000.0,
        beam: Some(2.0 * PI / 3.0),
        load: 40.0,
        spread: None,
        size: [0.6, 0.6, 0.0],
    };

    #[test]
    fn straight_under_a_lamp_the_light_is_its_strength_over_the_square() {
        let lamp = Lamp {
            at: [0.0, 0.0, 2.0],
            turn: 0.0,
            light: PANEL,
        };
        // A beam of 120 degrees is a surface that gives light by the cosine: flux over pi.
        assert!((lamp.on([0.0; 3]) - 3600.0 / PI / 4.0).abs() < 1.0e-6);
        assert!(lamp.on([0.0, 0.0, 2.5]).abs() < 1.0e-12);
        // Two meters aside: the cosine to the fourth.
        assert!((lamp.on([2.0, 0.0, 0.0]) - 3600.0 / PI / 4.0 / 4.0).abs() < 1.0e-6);
    }

    #[test]
    fn a_room_gets_the_rows_that_light_it_and_no_more_than_needed() {
        let settings = Settings::default();
        let place = hall(500.0);
        let (at, turn) = place.rows(&settings, &PANEL, 2.7).unwrap_or_default();
        let lamps: Vec<Lamp> = at
            .iter()
            .map(|p| Lamp {
                at: [p[0], p[1], 2.7],
                turn: 0.0,
                light: PANEL,
            })
            .collect();
        let lit = place.lit(&settings, &lamps);
        assert!(lit.enough(), "{} lux", lit.average);
        // The lumen method, with half to nine tenths of the light on the desks: 8 to 14 lamps.
        assert!((8..=14).contains(&at.len()), "{} lamps", at.len());
        assert!(turn.abs() < 1.0e-9);
        assert!(lit.average < 700.0);
        // Panels of 0.36 square meters that shine evenly dazzle a little in a room of this size;
        // the same light from a tenth of the area dazzles by 8 more.
        let glare = lit.glare.unwrap_or_default();
        assert!((15.0..24.0).contains(&glare), "{glare}");
        let small: Vec<Lamp> = lamps
            .iter()
            .map(|l| Lamp {
                light: Light {
                    size: [0.6, 0.06, 0.0],
                    ..l.light.clone()
                },
                ..l.clone()
            })
            .collect();
        let more = place.lit(&settings, &small).glare.unwrap_or_default();
        assert!((more - glare - 8.0).abs() < 1.5, "{more} {glare}");
        assert!(
            place
                .rows(&settings, &Light { flux: 0.1, ..PANEL }, 2.7)
                .is_none()
        );
    }

    #[test]
    fn a_wall_between_lamp_and_point_leaves_the_even_part() {
        let mut place = hall(200.0);
        // An L: the lamp in one arm is not seen from the end of the other.
        place.outer = vec![
            [0.0, 0.0],
            [8.0, 0.0],
            [8.0, 1.0],
            [1.0, 1.0],
            [1.0, 8.0],
            [0.0, 8.0],
        ];
        place.area = 15.0;
        let lamp = Lamp {
            at: [7.5, 0.5, 2.7],
            turn: 0.0,
            light: PANEL,
        };
        let lit = place.lit(&Settings::default(), &[lamp]);
        let at = |p: [f64; 2]| {
            lit.points
                .iter()
                .find(|(q, _)| (q[0] - p[0]).hypot(q[1] - p[1]) < 0.4)
                .map_or(0.0, |(_, v)| *v)
        };
        assert!((at([0.25, 7.75]) - lit.least).abs() < 1.0e-9);
        assert!(at([7.25, 0.75]) > 5.0 * lit.least);
    }

    #[test]
    fn settings_come_back_from_their_text_and_names_give_the_usual_light() {
        let id: ObjectId = Identifier::from_u128(7);
        let mut settings = Settings::default();
        settings.rooms.insert(id.to_string(), 750.0);
        settings.single.insert(id.to_string());
        let text = settings.to_text().unwrap_or_default();
        assert_eq!(Settings::parse(&text), Some(settings.clone()));
        assert!((settings.wanted(id, "Ofis") - 750.0).abs() < 1.0e-9);
        assert!(!settings.three_phase(id));
        settings.sockets = 1.2;
        assert_eq!(
            Settings::parse(&settings.to_text().unwrap_or_default()),
            None
        );
        assert!((usual("Çalışma Odası 2") - 500.0).abs() < 1.0e-9);
        assert!((usual("MUTFAK") - 300.0).abs() < 1.0e-9);
        assert!((usual("Yatak Odası") - 100.0).abs() < 1.0e-9);
        assert!((usual("Oda") - 200.0).abs() < 1.0e-9);
    }
}
