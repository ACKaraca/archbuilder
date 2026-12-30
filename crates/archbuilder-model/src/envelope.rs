//! What layered walls, slabs and roofs do against cold, damp and noise: their U-value, the
//! temperature and vapor in every layer, the water that condenses in winter and whether it dries
//! in summer, the airborne sound they keep out and the footsteps they let through.
//!
//! The damp is worked out month by month as EN ISO 13788 does: vapor flows straight from inside
//! to outside, its pressure stays under saturation, and what cannot flow on condenses. The sound
//! is worked out in third octaves from the masses of the leaves and the cavity between them, and
//! rated as ISO 717 does. Both are estimates to choose a build-up by, not a test report.

use std::sync::Arc;

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};
use serde::{Deserialize, Serialize};

use crate::element_type::{self as et, Exposure, Layers, TypeKind, WallType};
use crate::floor::{self, inside};
use crate::insert::{Insert, Kind};
use crate::material::{Class, Library, Material, Pattern};
use crate::performance::Settings;
use crate::room::{self, Entry, State};
use crate::types::{self, STOREY, project};
use crate::{loads, names, spatial};

/// The longest text the rules are kept as.
pub const MAX_BYTES: u64 = 1024;
/// The relative humidities allowed, 0 to 1.
pub const HUMIDITY_RANGE: (f64, f64) = (0.2, 0.95);
/// The temperatures inside allowed, in degrees Celsius.
pub const INDOOR_RANGE: (f64, f64) = (5.0, 35.0);
/// The sound reductions allowed as a target or of a door or window, in decibels.
pub const SOUND_RANGE: (f64, f64) = (0.0, 90.0);
/// The levels of footsteps allowed as a target, in decibels.
pub const STEPS_RANGE: (f64, f64) = (20.0, 100.0);

/// The heat transfer of a surface inside: at walls, up through a roof, down through a floor.
const INSIDE: [f64; 3] = [0.13, 0.10, 0.17];
/// The heat transfer of a surface outside.
const OUTSIDE: f64 = 0.04;
/// The heat transfer inside where mold is looked for: corners behind furniture.
const CORNER: f64 = 0.25;
/// The vapor permeability of still air, in kilograms per second, meter and pascal.
const AIR: f64 = 2.0e-10;
/// The most water a build-up may gather, in kilograms per square meter.
pub const MOST_WATER: f64 = 0.5;
/// Seconds in a month.
const MONTH: f64 = 2_629_800.0;
/// The thickest slice of a layer that is looked at by itself, in m²K/W.
const SLICE: f64 = 0.25;
/// The distance of studs, in meters.
const STUDS: f64 = 0.6;
/// The third octaves of the rating, in hertz.
const BANDS: [f64; 16] = [
    100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0, 500.0, 630.0, 800.0, 1000.0, 1250.0, 1600.0,
    2000.0, 2500.0, 3150.0,
];
/// The reference curve of ISO 717-1.
const CURVE: [f64; 16] = [
    33.0, 36.0, 39.0, 42.0, 45.0, 48.0, 51.0, 52.0, 53.0, 54.0, 55.0, 56.0, 56.0, 56.0, 56.0, 56.0,
];

/// What the figures are held against.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    /// The temperature inside, in degrees Celsius.
    pub indoor: f64,
    /// The relative humidity inside.
    pub humidity: f64,
    /// The relative humidity outside in January, and in July.
    pub outdoor: [f64; 2],
    /// The sound reduction wanted between dwellings, in decibels.
    pub sound: f64,
    /// The footsteps allowed through a slab, in decibels.
    pub steps: f64,
    /// What sound takes the way around the wall, in decibels.
    pub flanking: f64,
    /// The sound reduction of doors, and of windows.
    pub openings: [f64; 2],
    /// The climate zone of [`crate::insulation`], from 1 to 6; 0 for that of the address.
    pub zone: u8,
    /// The use of the building, a place in [`crate::insulation::USES`].
    pub usage: u8,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            indoor: 20.0,
            humidity: 0.5,
            outdoor: [0.8, 0.65],
            sound: 52.0,
            steps: 58.0,
            flanking: 4.0,
            openings: [27.0, 32.0],
            zone: 0,
            usage: 0,
        }
    }
}

impl Rules {
    /// Whether the project can keep them.
    #[must_use]
    pub fn valid(&self) -> bool {
        let within = |v: f64, (low, high): (f64, f64)| (low..=high).contains(&v);
        within(self.indoor, INDOOR_RANGE)
            && [self.humidity, self.outdoor[0], self.outdoor[1]]
                .iter()
                .all(|v| within(*v, HUMIDITY_RANGE))
            && [self.sound, self.openings[0], self.openings[1]]
                .iter()
                .all(|v| within(*v, SOUND_RANGE))
            && within(self.steps, STEPS_RANGE)
            && within(self.flanking, (0.0, 15.0))
            && usize::from(self.zone) <= crate::insulation::LIMITS.len()
            && usize::from(self.usage) < crate::insulation::USES.len()
    }
}

/// The rules of the project; the usual ones when it has none.
#[must_use]
pub fn of(snapshot: &Snapshot) -> Rules {
    spatial::project(snapshot)
        .and_then(|p| serde_json::from_str(types::text(&p.values, project::ENVELOPE)?).ok())
        .filter(Rules::valid)
        .unwrap_or_default()
}

/// The pressure of saturated vapor at `t` degrees Celsius, in pascals.
#[must_use]
pub fn saturation(t: f64) -> f64 {
    let (a, b) = if t >= 0.0 {
        (17.269, 237.3)
    } else {
        (21.875, 265.5)
    };
    610.5 * (a * t / (b + t)).exp()
}

/// How many times more a material holds vapor back than still air, from its class and name when
/// the material says none.
#[must_use]
pub fn vapor_factor(material: &Material) -> f64 {
    if material.vapor_resistance > 0.0 {
        return material.vapor_resistance;
    }
    let folded = names::fold(&material.name);
    let has = |words: &[&str]| words.iter().any(|w| folded.contains(&names::fold(w)));
    if has(&["xps", "ekstrüde"]) {
        return 100.0;
    }
    match material.class {
        Class::Generic if has(&["barrier", "kesici", "membrane", "membran", "bitüm"]) => 50_000.0,
        Class::Generic => 1.0,
        Class::Concrete => 100.0,
        Class::Masonry | Class::Gypsum => 10.0,
        Class::Metal if material.density < 1000.0 => 1.0,
        Class::Metal | Class::Glass => 1_000_000.0,
        Class::Wood => 50.0,
        Class::Insulation if material.cut_pattern == Pattern::InsulationRigid => 60.0,
        Class::Insulation => 1.0,
        Class::Earth => 50.0,
        Class::Finish if material.cut_pattern == Pattern::Tile => 200.0,
        Class::Finish | Class::Plaster => 15.0,
        Class::Membrane => 50_000.0,
        Class::Tile | Class::Ceramic => 200.0,
        Class::Stone => 100.0,
        Class::Paint => 1000.0,
        Class::Plastic => 100_000.0,
        Class::Textile | Class::Gas | Class::Ceiling => 1.0,
        Class::Flooring => 1000.0,
        Class::Liquid | Class::Misc => 50.0,
    }
}

/// One layer from the inside out, as heat and vapor meet it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Slab {
    /// Its place among the layers of the type.
    layer: usize,
    /// Its thermal resistance, in m²K/W.
    heat: f64,
    /// The thickness of still air that holds back as much vapor, in meters.
    vapor: f64,
}

/// Water at the boundary between two layers.
#[derive(Debug, Clone, PartialEq)]
pub struct Damp {
    /// The most there is in the year, in kilograms per square meter.
    pub most: f64,
    /// What is left after the summer.
    pub left: f64,
    /// The layer of the type that it gathers in or outside of.
    pub layer: usize,
    /// The months in which water gathers, from 1 for January.
    pub months: Vec<usize>,
}

/// The temperature and pressures at a depth of a build-up in January.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// The depth from the inside, in meters of the layers.
    pub depth: f64,
    /// The temperature in degrees Celsius.
    pub temperature: f64,
    /// The pressure of the vapor, in pascals.
    pub vapor: f64,
    /// The pressure at which it condenses.
    pub saturation: f64,
}

/// What a build-up does.
#[derive(Debug, Clone, PartialEq)]
pub struct Figures {
    /// The type.
    pub id: ObjectId,
    /// Its kind: wall, floor or roof.
    pub kind: TypeKind,
    /// Its name.
    pub name: String,
    /// Whether it stands between inside and outside.
    pub outside: bool,
    /// The mass, in kilograms per square meter.
    pub mass: f64,
    /// The U-value; `None` when a material is unknown.
    pub u: Option<f64>,
    /// The share of the way from outside to inside temperature that the inner surface has.
    pub surface: Option<f64>,
    /// The lowest such share that keeps mold away in the worst month.
    pub needed: f64,
    /// The water that condenses in it; `None` without any, or for a build-up inside.
    pub damp: Option<Damp>,
    /// January through the build-up, from the inside; empty for a build-up inside.
    pub january: Vec<Point>,
    /// The weighted sound reduction, in decibels.
    pub sound: Option<f64>,
    /// The weighted level of footsteps under a bare slab with its floating screed.
    pub steps: Option<f64>,
}

impl Figures {
    /// Whether the water it gathers dries and stays little.
    #[must_use]
    pub fn dries(&self) -> bool {
        self.damp
            .as_ref()
            .is_none_or(|d| d.most <= MOST_WATER && d.left < 1.0e-3)
    }

    /// Whether its inner surface stays free of mold.
    #[must_use]
    pub fn clean(&self) -> bool {
        !self.outside || self.surface.is_none_or(|s| s + 1.0e-9 >= self.needed)
    }
}

/// The conditions of a month: outside temperature, vapor pressure outside and inside.
fn month(settings: &Settings, rules: &Rules, m: usize) -> (f64, f64, f64) {
    #[expect(clippy::cast_possible_truncation, reason = "a month")]
    let outside = settings.outside(m as u32);
    let warm = if (settings.july - settings.january).abs() > 0.1 {
        ((outside - settings.january) / (settings.july - settings.january)).clamp(0.0, 1.0)
    } else {
        0.5
    };
    let humidity = rules.outdoor[0] + (rules.outdoor[1] - rules.outdoor[0]) * warm;
    let there = humidity * saturation(outside);
    // Summer air is no drier inside than outside.
    let here = (rules.humidity * saturation(rules.indoor)).max(there);
    (outside, there, here)
}

/// A build-up cut into slices: the resistance to heat and vapor up to each boundary from the
/// inside, without the surfaces, and the layer before each.
struct Cut {
    heat: Vec<f64>,
    vapor: Vec<f64>,
    layer: Vec<usize>,
}

fn cut(slabs: &[Slab]) -> Cut {
    let mut out = Cut {
        heat: vec![0.0],
        vapor: vec![0.0],
        layer: vec![slabs.first().map_or(0, |s| s.layer)],
    };
    let (mut heat, mut vapor) = (0.0, 0.0);
    for s in slabs {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a small count"
        )]
        let n = (s.heat / SLICE).ceil().clamp(1.0, 64.0) as usize;
        for _ in 0..n {
            heat += s.heat / n as f64;
            vapor += s.vapor / n as f64;
            out.heat.push(heat);
            out.vapor.push(vapor);
            out.layer.push(s.layer);
        }
    }
    out
}

/// The vapor pressure at each boundary of `cut` between `inside` and `outside`: the shortest line
/// that stays under `most` and passes through the boundaries `wet`, which hold water already.
/// Returns the pressures and the boundaries the line is held at.
fn line(
    cut: &Cut,
    inside: f64,
    outside: f64,
    most: &[f64],
    wet: &[bool],
) -> (Vec<f64>, Vec<usize>) {
    let last = cut.vapor.len() - 1;
    let mut held = vec![0, last];
    held.extend((1..last).filter(|k| wet[*k]));
    held.sort_unstable();
    held.dedup();
    let at = |k: usize| match k {
        0 => inside,
        k if k == last => outside,
        k => most[k],
    };
    // Between the fixed places the line is the lower hull of the saturation: water gathers where
    // it bends.
    let mut bent: Vec<usize> = vec![0];
    for w in held.windows(2) {
        let start = bent.len() - 1;
        for k in w[0] + 1..=w[1] {
            while bent.len() > start + 1 {
                let (a, b) = (bent[bent.len() - 2], bent[bent.len() - 1]);
                let turn = (cut.vapor[b] - cut.vapor[a]) * (at(k) - at(a))
                    - (at(b) - at(a)) * (cut.vapor[k] - cut.vapor[a]);
                if turn > 0.0 {
                    break;
                }
                bent.pop();
            }
            bent.push(k);
        }
    }
    let held = bent;
    let mut out = vec![0.0; last + 1];
    for w in held.windows(2) {
        let (a, b) = (w[0], w[1]);
        let run = cut.vapor[b] - cut.vapor[a];
        for (k, p) in out.iter_mut().enumerate().take(b + 1).skip(a) {
            let t = if run > 0.0 {
                (cut.vapor[k] - cut.vapor[a]) / run
            } else {
                0.0
            };
            *p = at(a) + (at(b) - at(a)) * t;
        }
    }
    (out, held)
}

/// Lets a month pass over the `water` in `cut` between the pressures `ends`: each time a place has
/// dried the pressures are found again, so that no more leaves it than it held. Returns the
/// pressures at the start of the month.
fn pass(cut: &Cut, ends: [f64; 2], limit: &[f64], water: &mut [f64]) -> Vec<f64> {
    let mut first = Vec::new();
    let mut rest = MONTH;
    for _ in 0..=2 * water.len() {
        let wet: Vec<bool> = water.iter().map(|w| *w > 0.0).collect();
        let (p, held) = line(cut, ends[0], ends[1], limit, &wet);
        let flow = |from: usize, to: usize| {
            AIR * (p[from] - p[to]) / (cut.vapor[to] - cut.vapor[from]).max(1.0e-6)
        };
        let rates: Vec<(usize, f64)> = held
            .windows(3)
            .map(|w| (w[1], flow(w[0], w[1]) - flow(w[1], w[2])))
            .collect();
        let step = rates
            .iter()
            .filter(|(k, rate)| *rate < 0.0 && water[*k] > 0.0)
            .map(|(k, rate)| water[*k] / -rate)
            .fold(rest, f64::min);
        for (k, rate) in rates {
            let now = water[k] + rate * step;
            water[k] = if now > 1.0e-9 { now } else { 0.0 };
        }
        if first.is_empty() {
            first = p;
        }
        rest -= step;
        if rest <= 0.0 {
            break;
        }
    }
    first
}

/// The water that gathers in `slabs` over the year, and January from the inside out.
fn damp(
    slabs: &[Slab],
    surface: f64,
    rules: &Rules,
    settings: &Settings,
) -> (Option<Damp>, Vec<(f64, f64, f64)>) {
    let cut = cut(slabs);
    let n = cut.heat.len();
    let whole = surface + cut.heat[n - 1] + OUTSIDE;
    let temperatures = |outside: f64| -> Vec<f64> {
        cut.heat
            .iter()
            .map(|r| rules.indoor - (rules.indoor - outside) * (surface + r) / whole)
            .collect()
    };
    let mut water = vec![0.0_f64; n];
    let (mut most, mut place) = (0.0, 0);
    let mut months = Vec::new();
    let mut left = 0.0;
    let mut january = Vec::new();
    // From autumn on, twice, so that what stays from one year is met in the next.
    for turn in 0..24 {
        let m = (turn + 8) % 12;
        let (outside, there, here) = month(settings, rules, m);
        let t = temperatures(outside);
        let limit: Vec<f64> = t.iter().map(|t| saturation(*t)).collect();
        let before: f64 = water.iter().sum();
        let p = pass(&cut, [here, there], &limit, &mut water);
        if water.iter().sum::<f64>() > before + 1.0e-6 && turn >= 12 {
            months.push(m + 1);
        }
        let sum: f64 = water.iter().sum();
        if sum > most {
            most = sum;
            place = (0..n)
                .max_by(|a, b| water[*a].total_cmp(&water[*b]))
                .unwrap_or(0);
        }
        // The driest month end of the last year is what never leaves.
        if turn == 12 {
            left = sum;
        } else if turn > 12 {
            left = sum.min(left);
        }
        if m == 0 {
            january = (0..n).map(|k| (t[k], p[k], limit[k])).collect();
        }
    }
    let found = (most > 1.0e-3).then(|| Damp {
        most,
        left,
        layer: cut.layer[place],
        months,
    });
    (found, january)
}

/// The least share of the temperature the inner surface needs against mold in the worst month:
/// where the air at it would be four fifths saturated.
pub(crate) fn mold(rules: &Rules, settings: &Settings) -> f64 {
    (0..12)
        .filter_map(|m| {
            let (outside, _, here) = month(settings, rules, m);
            let limit = here / 0.8;
            // The temperature at which `limit` saturates.
            let l = (limit / 610.5).ln();
            let surface = if limit >= 610.5 {
                237.3 * l / (17.269 - l)
            } else {
                265.5 * l / (21.875 - l)
            };
            (rules.indoor - outside > 2.0).then(|| (surface - outside) / (rules.indoor - outside))
        })
        .fold(0.0, f64::max)
}

/// A plate that swings as one: its mass, and the frequency above which it lets sound through
/// more easily.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Leaf {
    mass: f64,
    critical: f64,
}

/// How fast bending waves run in a material of `class`, in meters per second.
const fn stiffness(class: Class) -> f64 {
    match class {
        Class::Concrete => 3400.0,
        Class::Masonry => 2500.0,
        Class::Metal => 5100.0,
        Class::Glass => 5200.0,
        Class::Wood => 2700.0,
        Class::Gypsum | Class::Finish | Class::Plaster | Class::Ceiling => 1700.0,
        Class::Stone => 3500.0,
        Class::Ceramic | Class::Tile => 3000.0,
        Class::Plastic => 2200.0,
        Class::Generic
        | Class::Insulation
        | Class::Earth
        | Class::Textile
        | Class::Flooring
        | Class::Gas
        | Class::Liquid
        | Class::Misc
        | Class::Paint
        | Class::Membrane => 1000.0,
    }
}

/// The sound a leaf keeps out at `f` hertz.
fn single(leaf: Leaf, f: f64) -> f64 {
    let mass_law = |f: f64| 20.0 * (leaf.mass * f).log10() - 47.0;
    let over = |f: f64| {
        // What the material and its edges take from the swinging.
        let loss = 0.01 + leaf.mass / (485.0 * f.sqrt());
        20.0_f64.mul_add((leaf.mass * f).log10(), -47.0)
            + 10.0 * (2.0 * loss * f / (std::f64::consts::PI * leaf.critical)).log10()
    };
    let half = leaf.critical / 2.0;
    if f <= half {
        mass_law(f)
    } else if f >= leaf.critical {
        over(f).min(mass_law(f))
    } else {
        let t = (f / half).log2();
        let end = over(leaf.critical).min(mass_law(leaf.critical));
        mass_law(half) + (end - mass_law(half)) * t
    }
}

/// A leaf of masonry or concrete is heavier than this, in kilograms per square meter.
const HEAVY: f64 = 60.0;
/// The most two such leaves keep out over one of their mass, in decibels.
const TIED: f64 = 8.0;

/// How two leaves are held apart.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Cavity {
    depth: f64,
    /// Whether something soft fills it.
    filled: bool,
    /// Whether studs join the leaves.
    studs: bool,
}

/// The sound two leaves with a cavity keep out at `f` hertz.
fn double(a: Leaf, b: Leaf, cavity: Cavity, f: f64) -> f64 {
    let whole = Leaf {
        mass: a.mass + b.mass,
        critical: a.critical.min(b.critical),
    };
    let together = single(whole, f);
    let depth = cavity.depth.max(0.005);
    // The air between the leaves is a spring.
    let stiffness = 0.111 / depth;
    let resonance = 160.0 * (stiffness * (1.0 / a.mass + 1.0 / b.mass)).sqrt();
    if f < resonance {
        return together;
    }
    let limit = 55.0 / depth;
    let apart = if f < limit {
        single(a, f) + single(b, f) + 20.0 * (f * depth).log10() - 29.0
    } else {
        single(a, f) + single(b, f) + 6.0
    };
    // Sound rings in a hollow cavity.
    let mut best = if cavity.filled { apart } else { apart - 6.0 };
    if cavity.studs {
        let critical = a.critical.max(b.critical);
        let heavy = a.mass.max(b.mass);
        let gain = 10.0 * (STUDS * critical).log10() + 20.0 * (heavy / whole.mass).log10() - 18.0;
        let bridged = 20.0 * (whole.mass * f).log10() - 47.0 + gain.max(0.0);
        best = best.min(bridged);
    }
    if a.mass.min(b.mass) > HEAVY {
        // Ties, slabs and foundations join leaves of masonry whatever lies between them.
        best = best.min(together + TIED);
    }
    best.max(together)
}

/// The single number of the third octaves `values`, as ISO 717-1 rates them.
fn rated(values: &[f64; 16]) -> f64 {
    let mut best = 0.0;
    for whole in 0..=100 {
        let shift = f64::from(whole) - 52.0;
        let short: f64 = CURVE
            .iter()
            .zip(values)
            .map(|(c, v)| (c + shift - v).max(0.0))
            .sum();
        if short <= 32.0 {
            best = f64::from(whole);
        }
    }
    best
}

/// The leaves of `layers` and the cavities between them.
fn leaves(library: &Library, layers: &Layers) -> Option<(Vec<Leaf>, Vec<Cavity>)> {
    let mut leaves: Vec<Leaf> = Vec::new();
    let mut cavities: Vec<Cavity> = Vec::new();
    let mut open: Option<Cavity> = None;
    // The mass of the plate being read and the stiffest layer in it.
    let mut plate: Option<(f64, f64)> = None;
    for layer in layers.layers.iter().filter(|l| l.thickness > 0.0) {
        let m = library.get(&layer.material)?;
        let folded = names::fold(&m.name);
        let studs = m.density > 0.0
            && m.density < 1000.0
            && (folded.contains("stud") || folded.contains("dikme"));
        let soft = studs
            || (m.class == Class::Insulation && m.cut_pattern != Pattern::InsulationRigid)
            || (m.class == Class::Generic && m.density < 10.0);
        if soft {
            if let Some((mass, critical)) = plate.take() {
                leaves.push(Leaf { mass, critical });
            }
            let cavity = open.get_or_insert(Cavity {
                depth: 0.0,
                filled: false,
                studs: false,
            });
            cavity.depth += layer.thickness;
            cavity.filled |= m.class == Class::Insulation || studs;
            cavity.studs |= studs;
            continue;
        }
        if m.density <= 0.0 {
            return None;
        }
        if let Some(cavity) = open.take()
            && !leaves.is_empty()
        {
            cavities.push(cavity);
        }
        let mass = m.density * layer.thickness;
        let critical = 64_900.0 / (stiffness(m.class) * layer.thickness);
        plate = Some(plate.map_or((mass, critical), |(sum, c)| (sum + mass, c.min(critical))));
    }
    if let Some((mass, critical)) = plate {
        leaves.push(Leaf { mass, critical });
    }
    (!leaves.is_empty()).then_some((leaves, cavities))
}

/// The weighted sound reduction of `layers`, in decibels; `None` when a material is unknown.
#[must_use]
pub fn sound(library: &Library, layers: &Layers) -> Option<f64> {
    let (leaves, cavities) = leaves(library, layers)?;
    let values = BANDS.map(|f| {
        // The best pair of leaves counts, with all others at rest.
        // shortcut: three leaves are taken as their best pair; add them up when a build-up needs it.
        let alone = leaves
            .iter()
            .map(|l| single(*l, f))
            .fold(f64::MIN, f64::max);
        leaves
            .iter()
            .zip(leaves.iter().skip(1))
            .zip(&cavities)
            .map(|((a, b), cavity)| double(*a, *b, *cavity, f))
            .fold(alone, f64::max)
    });
    Some(rated(&values))
}

/// The weighted level of footsteps under the slab `layers`, from the top down; `None` when it has
/// no heavy leaf or a material is unknown.
fn steps(library: &Library, layers: &Layers) -> Option<f64> {
    let (mut above, mut soft, mut slab) = (0.0, 0.0, 0.0_f64);
    let mut over = 0.0;
    for layer in layers.layers.iter().filter(|l| l.thickness > 0.0) {
        let m = library.get(&layer.material)?;
        let mass = m.density * layer.thickness;
        if m.class == Class::Insulation {
            soft += layer.thickness;
            above += over;
            over = 0.0;
        } else {
            over += mass;
        }
    }
    slab = slab.max(over);
    if slab < 100.0 {
        return None;
    }
    let bare = 164.0 - 35.0 * slab.log10();
    // A screed that floats on something soft.
    let gain = if soft > 0.0 && above >= 20.0 {
        // The stiffness of a layer under a screed, in meganewtons per cubic meter.
        let stiffness: f64 = (0.3 / soft).clamp(5.0, 50.0);
        (13.0 * above.log10() - 14.2 * stiffness.log10() + 20.8).max(0.0)
    } else {
        0.0
    };
    Some((bare - gain).round())
}

/// The figures of the type `object` of `kind`.
/// The U-value (W/m²K, with the surfaces), the resistance of the layers (m²K/W) and the heat
/// they store (kJ/m²K); `None` when a material or its thermal values are unknown.
#[must_use]
pub fn thermal(
    library: &Library,
    layers: &Layers,
    kind: TypeKind,
    outside: bool,
) -> Option<[f64; 3]> {
    let surface = match kind {
        TypeKind::Roof => INSIDE[1],
        TypeKind::Floor => INSIDE[2],
        _ => INSIDE[0],
    };
    let (mut heat, mut stored) = (0.0, 0.0);
    for layer in &layers.layers {
        let m = library.get(&layer.material)?;
        if layer.thickness <= 0.0 {
            continue;
        }
        if m.conductivity <= 0.0 {
            return None;
        }
        heat += layer.thickness / m.conductivity;
        stored += layer.thickness * m.density * m.heat_capacity / 1000.0;
    }
    let beyond = if outside { OUTSIDE } else { surface };
    (heat > 0.0).then(|| [1.0 / (surface + heat + beyond), heat, stored])
}

fn figures(
    kind: TypeKind,
    object: &Object,
    library: &Library,
    rules: &Rules,
    settings: &Settings,
) -> Option<Figures> {
    let layers = Layers::from_values(&object.values)?;
    let outside = match kind {
        TypeKind::Wall => {
            WallType::from_values(&object.values).is_some_and(|w| w.exposure == Exposure::Exterior)
        }
        TypeKind::Roof => true,
        _ => false,
    };
    let surface = match kind {
        TypeKind::Roof => INSIDE[1],
        TypeKind::Floor => INSIDE[2],
        _ => INSIDE[0],
    };
    let mut slabs = Vec::new();
    let mut mass = 0.0;
    let mut known = true;
    // Types begin at the exterior or the top; heat and vapor start inside.
    for (k, layer) in layers.layers.iter().enumerate().rev() {
        let Some(m) = library.get(&layer.material) else {
            known = false;
            continue;
        };
        mass += m.density * layer.thickness;
        // A membrane has no thickness here: half a millimeter.
        let membrane = layer.thickness <= 0.0;
        let thickness = if membrane { 0.0005 } else { layer.thickness };
        known &= membrane || m.conductivity > 0.0;
        slabs.push(Slab {
            layer: k,
            heat: if membrane || m.conductivity <= 0.0 {
                0.0
            } else {
                thickness / m.conductivity
            },
            vapor: thickness * vapor_factor(m),
        });
    }
    let heat: f64 = slabs.iter().map(|s| s.heat).sum();
    known &= heat > 0.0;
    let u = known.then(|| {
        let beyond = if outside { OUTSIDE } else { surface };
        1.0 / (surface + heat + beyond)
    });
    let (damp, points) = if outside && known {
        damp(&slabs, surface, rules, settings)
    } else {
        (None, Vec::new())
    };
    Some(Figures {
        id: object.id,
        kind,
        name: et::name(object).to_owned(),
        outside,
        mass,
        surface: known.then(|| 1.0 - CORNER / (CORNER + heat + OUTSIDE)),
        needed: mold(rules, settings),
        january: depths(&slabs, &layers, &points),
        u,
        damp,
        sound: sound(library, &layers),
        steps: (kind == TypeKind::Floor)
            .then(|| steps(library, &layers))
            .flatten(),
    })
}

/// `points`, one for each slice of `slabs`, with their depth in the layers.
fn depths(slabs: &[Slab], layers: &Layers, points: &[(f64, f64, f64)]) -> Vec<Point> {
    if points.is_empty() {
        return Vec::new();
    }
    let cut = cut(slabs);
    let thick = |k: usize| layers.layers.get(k).map_or(0.0, |l| l.thickness);
    let mut depth = 0.0;
    let mut before = 0.0;
    let mut out = Vec::with_capacity(points.len());
    for (k, (t, p, s)) in points.iter().enumerate() {
        if k > 0 {
            let same = cut.layer.iter().skip(1).filter(|l| **l == cut.layer[k]);
            before = thick(cut.layer[k]) / same.count().max(1) as f64;
        }
        depth += before;
        out.push(Point {
            depth,
            temperature: *t,
            vapor: *p,
            saturation: *s,
        });
    }
    out
}

/// The figures of every wall, floor and roof type with layers that something is made of.
#[must_use]
pub fn types(snapshot: &Snapshot) -> Vec<Figures> {
    let library = Library::of(snapshot);
    let (rules, settings) = (of(snapshot), Settings::of(snapshot));
    [TypeKind::Wall, TypeKind::Floor, TypeKind::Roof]
        .into_iter()
        .flat_map(|kind| {
            et::of_kind(snapshot, kind)
                .into_iter()
                .map(move |o| (kind, o))
        })
        .filter(|(kind, o)| !et::instances(snapshot, *kind, o.id).is_empty())
        .filter_map(|(kind, o)| figures(kind, &o, &library, &rules, &settings))
        .collect()
}

/// The sound a wall or slab keeps out between two rooms.
#[derive(Debug, Clone, PartialEq)]
pub struct Between {
    /// The wall or slab.
    pub element: ObjectId,
    /// The rooms, by number and name.
    pub rooms: [String; 2],
    /// Whether the rooms are of different dwellings: their departments differ.
    pub apart: bool,
    /// The sound reduction with its doors and windows and the ways around it, in decibels.
    pub sound: Option<f64>,
    /// The footsteps through a slab.
    pub steps: Option<f64>,
    /// Whether it is good enough; true between rooms of one dwelling.
    pub enough: bool,
}

/// `whole` square meters that keep out `r` decibels, with `parts` of other reductions in it.
fn mixed(r: f64, whole: f64, parts: &[(f64, f64)]) -> f64 {
    let through = |r: f64| 10.0_f64.powf(-r / 10.0);
    let taken: f64 = parts.iter().map(|p| p.0).sum::<f64>().min(whole);
    let sum = (whole - taken) * through(r) + parts.iter().map(|p| p.0 * through(p.1)).sum::<f64>();
    -10.0 * (sum / whole.max(1.0e-6)).log10()
}

fn called(entry: &Entry) -> String {
    entry.room.number.as_ref().map_or_else(
        || entry.room.name.clone(),
        |n| format!("{n} {}", entry.room.name),
    )
}

/// The dwelling of a room: its department.
fn dwelling(entry: &Entry) -> Option<String> {
    entry
        .room
        .department
        .as_deref()
        .map(names::fold)
        .filter(|d| !d.trim().is_empty())
}

/// Whether two rooms are of different dwellings; a room without a department says nothing.
fn apart(a: &Entry, b: &Entry) -> bool {
    matches!((dwelling(a), dwelling(b)), (Some(a), Some(b)) if a != b)
}

/// The walls and slabs between enclosed rooms, those of different dwellings and the worst first.
#[must_use]
pub fn between(snapshot: &Snapshot) -> Vec<Between> {
    let library = Library::of(snapshot);
    let rules = of(snapshot);
    let mut storeys: Vec<(f64, ObjectId, Vec<Entry>)> = spatial::objects(snapshot, STOREY)
        .iter()
        .map(|s| {
            let rooms = room::of_storey(snapshot, s.id)
                .into_iter()
                .filter(|e| e.state() == State::Enclosed)
                .collect();
            (spatial::storey_elevation(snapshot, s), s.id, rooms)
        })
        .collect();
    storeys.sort_by(|a, b| a.0.total_cmp(&b.0));
    let inserts: Vec<(Option<ObjectId>, Insert)> = [types::DOOR, types::WINDOW]
        .iter()
        .flat_map(|key| spatial::objects(snapshot, key))
        .filter_map(|o| Insert::of(snapshot, &o).map(|i| (o.header.owner, i)))
        .collect();
    let layers_of = |kind: TypeKind, object: &Object| {
        et::type_of(snapshot, kind, &object.values).and_then(|t| Layers::from_values(&t.values))
    };
    let mut out: Vec<Between> = Vec::new();
    for (_, storey, entries) in &storeys {
        let walls = floor::room_walls(snapshot, *storey);
        for (i, entry) in entries.iter().enumerate() {
            for (id, length, beyond) in loads::beyond(&entry.footprint, &walls) {
                let other = entries.iter().enumerate().find(|(_, e)| holds(e, beyond));
                let Some((_, other)) = other.filter(|(j, _)| *j > i) else {
                    continue;
                };
                let Some(object) = spatial::get(snapshot, id) else {
                    continue;
                };
                let rooms = [called(entry), called(other)];
                if out.iter().any(|b| b.element == id && b.rooms == rooms) {
                    continue;
                }
                let area = length
                    * (entry.top - entry.base)
                        .min(other.top - other.base)
                        .max(0.1);
                let parts: Vec<(f64, f64)> = inserts
                    .iter()
                    .filter(|(host, _)| *host == Some(id))
                    .map(|(_, i)| {
                        let r = rules.openings[usize::from(i.kind == Kind::Window)];
                        (i.area(), r)
                    })
                    .collect();
                let sound = layers_of(TypeKind::Wall, &object)
                    .and_then(|l| sound(&library, &l))
                    .map(|r| (mixed(r, area, &parts) - rules.flanking).round());
                let apart = apart(entry, other);
                out.push(Between {
                    element: id,
                    rooms,
                    apart,
                    sound,
                    steps: None,
                    enough: !apart || sound.is_none_or(|r| r >= rules.sound),
                });
            }
        }
    }
    slabs(snapshot, &library, &rules, &storeys, &mut out);
    out.sort_by(|a, b| {
        (!a.apart, a.enough)
            .cmp(&(!b.apart, b.enough))
            .then(a.sound.unwrap_or(0.0).total_cmp(&b.sound.unwrap_or(0.0)))
            .then_with(|| a.rooms.cmp(&b.rooms))
    });
    out
}

fn holds(entry: &Entry, p: [f64; 2]) -> bool {
    inside(&entry.footprint.polygon, p) && !entry.footprint.holes.iter().any(|h| inside(h, p))
}

/// Adds the slabs between rooms over each other.
fn slabs(
    snapshot: &Snapshot,
    library: &Library,
    rules: &Rules,
    storeys: &[(f64, ObjectId, Vec<Entry>)],
    out: &mut Vec<Between>,
) {
    let floors: Vec<(Arc<Object>, floor::Derived)> = spatial::objects(snapshot, types::FLOOR)
        .into_iter()
        .filter_map(|o| floor::Derived::of(snapshot, &o).map(|d| (o, d)))
        .collect();
    for pair in storeys.windows(2) {
        let (below, above) = (&pair[0], &pair[1]);
        for upper in &above.2 {
            let Some(p) = room::pole(&upper.footprint.polygon) else {
                continue;
            };
            let Some(lower) = below.2.iter().find(|e| holds(e, p)) else {
                continue;
            };
            let slab = floors
                .iter()
                .find(|(_, d)| (d.top - above.0).abs() < 0.5 && d.boundary.contains(p));
            let Some((object, _)) = slab else { continue };
            let layers = et::type_of(snapshot, TypeKind::Floor, &object.values)
                .and_then(|t| Layers::from_values(&t.values));
            let sound = layers
                .as_ref()
                .and_then(|l| sound(library, l))
                .map(|r| (r - rules.flanking).round());
            let steps = layers.as_ref().and_then(|l| steps(library, l));
            let apart = apart(lower, upper);
            out.push(Between {
                element: object.id,
                rooms: [called(lower), called(upper)],
                apart,
                sound,
                steps,
                enough: !apart
                    || (sound.is_none_or(|r| r >= rules.sound)
                        && steps.is_none_or(|l| l <= rules.steps)),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element_type::{Function, Layer};

    fn library(names: &[&str]) -> Library {
        Library::with(names.iter().map(|n| Material::guess(n)))
    }

    fn wall(parts: &[(&str, f64)]) -> Layers {
        Layers {
            layers: parts
                .iter()
                .map(|(m, t)| Layer::new(Function::Structure, m, *t))
                .collect(),
            core: (0, parts.len()),
        }
    }

    #[test]
    fn heavy_walls_and_double_walls_keep_sound_out() {
        let lib = library(&[
            "Concrete",
            "Gypsum board",
            "Metal studs",
            "Brick",
            "Mineral wool",
        ]);
        let of = |parts: &[(&str, f64)]| sound(&lib, &wall(parts)).unwrap_or_default();
        // 480 kg/m²: 57 to 60 dB by the usual tables.
        let concrete = of(&[("Concrete", 0.2)]);
        assert!((55.0..=61.0).contains(&concrete), "{concrete}");
        // A single board: about 28 dB; boards on studs with wool: about 40 dB.
        let board = of(&[("Gypsum board", 0.0125)]);
        assert!((25.0..=31.0).contains(&board), "{board}");
        let studs = of(&[
            ("Gypsum board", 0.0125),
            ("Metal studs", 0.075),
            ("Gypsum board", 0.0125),
        ]);
        assert!((36.0..=46.0).contains(&studs), "{studs}");
        let twice = of(&[
            ("Gypsum board", 0.025),
            ("Metal studs", 0.075),
            ("Gypsum board", 0.025),
        ]);
        assert!(twice > studs + 3.0 && twice < 56.0, "{twice}");
        // Two leaves of brick are tied: better than one wall of their mass, but not by much.
        let one = of(&[("Brick", 0.2)]);
        let cavity = of(&[("Brick", 0.1), ("Mineral wool", 0.08), ("Brick", 0.1)]);
        assert!(cavity > one + 2.0 && cavity <= one + 9.0, "{one} {cavity}");
        // A door in it lets most of the sound through.
        assert!((mixed(55.0, 10.0, &[(2.0, 27.0)]) - 33.96).abs() < 0.05);
    }

    #[test]
    fn insulation_inside_gathers_water_and_a_barrier_keeps_it_out() {
        let lib = library(&["Concrete", "Mineral wool", "Gypsum board", "Vapor barrier"]);
        let settings = Settings {
            january: -5.0,
            july: 22.0,
            ..Settings::default()
        };
        let rules = Rules::default();
        let of = |parts: &[(&str, f64)]| {
            let layers = wall(parts);
            let slabs: Vec<Slab> = layers
                .layers
                .iter()
                .enumerate()
                .rev()
                .filter_map(|(k, l)| {
                    let m = lib.get(&l.material)?;
                    let t = if l.thickness > 0.0 {
                        l.thickness
                    } else {
                        0.0005
                    };
                    Some(Slab {
                        layer: k,
                        heat: if l.thickness > 0.0 {
                            t / m.conductivity
                        } else {
                            0.0
                        },
                        vapor: t * vapor_factor(m),
                    })
                })
                .collect();
            damp(&slabs, INSIDE[0], &rules, &settings).0
        };
        let inside = of(&[
            ("Concrete", 0.2),
            ("Mineral wool", 0.1),
            ("Gypsum board", 0.0125),
        ]);
        let inside = inside.unwrap_or(Damp {
            most: 0.0,
            left: 0.0,
            layer: 9,
            months: Vec::new(),
        });
        // At the cold side of the wool, in the winter months.
        assert_eq!(inside.layer, 1, "{inside:?}");
        assert!(inside.most > MOST_WATER && inside.months.contains(&1));
        assert!(!inside.months.contains(&7));
        let outside = of(&[
            ("Mineral wool", 0.1),
            ("Concrete", 0.2),
            ("Gypsum board", 0.0125),
        ]);
        assert_eq!(outside, None);
        let barrier = of(&[
            ("Concrete", 0.2),
            ("Mineral wool", 0.1),
            ("Vapor barrier", 0.0),
            ("Gypsum board", 0.0125),
        ]);
        // A tenth of the water, and the summer takes it out.
        let little = |d: &Damp| d.most < inside.most / 10.0 && d.left < 1.0e-3;
        assert!(
            barrier.as_ref().is_none_or(little),
            "{barrier:?} {inside:?}"
        );
        // Saturation at 20 °C.
        assert!((saturation(20.0) - 2337.0).abs() < 2.0);
    }
}
