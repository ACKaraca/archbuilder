//! The heat a building needs and the heat to take away, hour by hour over the year of the
//! project's weather.
//!
//! Every enclosed room is a zone of its own by the simple hourly method of ISO 13790: five ways
//! for the heat between the air, the surfaces and the mass, and one store. The sun on each window
//! is what the weather gives in that hour, less what the neighbors, overhangs and the building
//! itself keep away. Rooms do not pass heat to each other. The results are never stored.

use std::f64::consts::{FRAC_PI_2, TAU};

use arc_doc::Snapshot;

use crate::coordinates::Coordinates;
use crate::loads::{self, Load, Opening};
use crate::performance::{self, Hidden, Settings, Year};
use crate::weather::{HOURS, Weather, month_of};

pub mod comfort;

/// The mass per square meter of floor: its surface and the heat it keeps, in joules per kelvin.
const MASS: (f64, f64) = (2.5, 165_000.0);
/// The surfaces of a room per square meter of floor.
const SURFACES: f64 = 4.5;
/// Between the air and the surfaces, and the surfaces and the mass, in watts per square meter
/// and kelvin.
const TO_AIR: f64 = 3.45;
/// See [`TO_AIR`].
const TO_MASS: f64 = 9.1;
/// The part of the sun on a window that warms the room: the glass at a slant, the frame and the
/// curtains. What stands around is worked out.
const PASSES: f64 = 0.6 * 0.9 * 0.7;
/// The light the ground gives back.
const GROUND: f64 = 0.2;
/// The sun on a window from which its blinds are closed, in watts per square meter.
const GLARE: f64 = 300.0;
/// The size of the steps of the directions the shade is worked out for.
const DIRECTIONS: (usize, usize) = (72, 18);

/// The most a room or the building needs at once.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Peak {
    /// In watts.
    pub power: f64,
    /// The hour of the year from 0.
    pub hour: usize,
}

impl Peak {
    fn meet(&mut self, power: f64, hour: usize) {
        if power > self.power {
            *self = Self { power, hour };
        }
    }
}

/// The year of one room or of the building with its peaks.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Hourly {
    /// The figures by month.
    pub year: Year,
    /// The most heat needed in an hour.
    pub heating: Peak,
    /// The most heat to take away in an hour.
    pub cooling: Peak,
    /// The share of the sun on the windows that what stands around keeps away.
    pub shade: f64,
}

/// The year of the building hour by hour.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Building {
    /// All rooms together.
    pub all: Hourly,
    /// The enclosed rooms.
    pub rooms: Vec<Hourly>,
    /// The heat needed and the heat to take away in each hour, in watts.
    pub load: Vec<[f64; 2]>,
}

/// The way from a window toward the sun at `height` and `azimuth`, in the project.
fn way(north: f64, height: f64, azimuth: f64) -> [f64; 3] {
    let turn = FRAC_PI_2 + north - azimuth;
    [
        height.cos() * turn.cos(),
        height.cos() * turn.sin(),
        height.sin(),
    ]
}

/// The points of `window` that stand for all of it, just outside.
fn points(window: &Opening) -> [[f64; 3]; 5] {
    let along = [-window.normal[1], window.normal[0]];
    [(0.0, 0.5), (-0.3, 0.2), (0.3, 0.2), (-0.3, 0.8), (0.3, 0.8)].map(|(s, up)| {
        let [x, y] = [0, 1].map(|k: usize| {
            window.middle[k] + along[k] * s * window.width + window.normal[k] * 0.02
        });
        [x, y, window.sill + up * window.height]
    })
}

/// What stands around one window: the share of it that sees the sun, by direction, worked out
/// when first asked, and the share of the sky it sees.
struct Surroundings<'a> {
    points: [[f64; 3]; 5],
    normal: [f64; 2],
    azimuth: f64,
    area: f64,
    north: f64,
    hidden: Hidden<'a>,
    free: Vec<Option<f64>>,
    sky: f64,
}

impl<'a> Surroundings<'a> {
    fn new(window: &Opening, north: f64, hidden: Hidden<'a>) -> Self {
        let mut out = Self {
            points: points(window),
            normal: window.normal,
            azimuth: performance::azimuth(north, window.normal),
            area: window.width * window.height,
            north,
            hidden,
            free: vec![None; DIRECTIONS.0 * DIRECTIONS.1],
            sky: 1.0,
        };
        let (mut seen, mut all) = (0.0, 0.0);
        for a in 0..18_u32 {
            for h in 0..6_u32 {
                let height = (f64::from(h) + 0.5) / 6.0 * FRAC_PI_2;
                let azimuth = (f64::from(a) + 0.5) / 18.0 * TAU;
                // What a level piece of the sky gives a wall.
                let weight = out.facing(height, azimuth) * height.cos();
                if weight > 0.0 {
                    all += weight;
                    seen += weight * out.free(height, azimuth);
                }
            }
        }
        if all > 0.0 {
            out.sky = seen / all;
        }
        out
    }

    /// The cosine between the way to the sun and the way the window faces; none from behind.
    fn facing(&self, height: f64, azimuth: f64) -> f64 {
        (height.cos() * (azimuth - self.azimuth).cos()).max(0.0)
    }

    /// The share of the window that sees the sky in a direction.
    fn free(&mut self, height: f64, azimuth: f64) -> f64 {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss,
            reason = "a small count"
        )]
        let step = |value: f64, whole: f64, count: usize| {
            ((value / whole * count as f64) as usize).min(count - 1)
        };
        let (a, h) = (
            step(azimuth, TAU, DIRECTIONS.0),
            step(height, FRAC_PI_2, DIRECTIONS.1),
        );
        let Some(slot) = self.free.get_mut(a * DIRECTIONS.1 + h) else {
            return 1.0;
        };
        *slot.get_or_insert_with(|| {
            #[expect(clippy::cast_precision_loss, reason = "a small count")]
            let middle =
                |k: usize, count: usize, whole: f64| (k as f64 + 0.5) / count as f64 * whole;
            let toward = way(
                self.north,
                middle(h, DIRECTIONS.1, FRAC_PI_2),
                middle(a, DIRECTIONS.0, TAU),
            );
            if toward[0] * self.normal[0] + toward[1] * self.normal[1] <= 0.0 {
                return 0.0;
            }
            let free: f64 = self
                .points
                .iter()
                .map(|p| if (self.hidden)(*p, toward) { 0.0 } else { 1.0 })
                .sum();
            free / 5.0
        })
    }
}

/// The sun of one hour: how high, where, straight on, from the sky, and on the level ground.
struct Sun {
    height: f64,
    azimuth: f64,
    straight: f64,
    sky: f64,
    level: f64,
}

impl Sun {
    /// The heat through `window` in watts, and what it would be with nothing around.
    fn through(&self, window: &mut Surroundings<'_>, blinds: f64) -> (f64, f64) {
        let facing = window.facing(self.height, self.azimuth);
        let (free, straight) = if self.straight > 0.0 && self.height > 0.0 && facing > 0.0 {
            (
                window.free(self.height, self.azimuth),
                self.straight * facing,
            )
        } else {
            (1.0, 0.0)
        };
        let ground = self.level * GROUND / 2.0;
        let mut on = straight * free + self.sky / 2.0 * window.sky + ground;
        if on > GLARE {
            on *= 1.0 - blinds;
        }
        let open = straight + self.sky / 2.0 + ground;
        (on * window.area * PASSES, open * window.area * PASSES)
    }
}

/// The sun of every hour of `weather`.
fn suns(weather: &Weather) -> Vec<Sun> {
    weather
        .hours
        .iter()
        .enumerate()
        .map(|(k, h)| {
            let (height, azimuth) = weather.sun_at(k);
            Sun {
                height,
                azimuth,
                straight: h.sun,
                sky: h.sky,
                level: h.sun * height.sin().max(0.0) + h.sky,
            }
        })
        .collect()
}

/// A room after an hour.
#[derive(Debug, Clone, Copy)]
struct State {
    air: f64,
    /// The mean of its surfaces.
    surface: f64,
    mass: f64,
    /// The heat given, below zero when taken away, in watts.
    power: f64,
}

impl State {
    /// What people feel, between the air and the surfaces.
    fn felt(&self) -> f64 {
        0.3 * self.air + 0.7 * self.surface
    }
}

/// The five ways of the heat of one room.
#[derive(Debug, Clone, Copy)]
struct Room {
    area: f64,
    /// The mass that takes part, as a share of the surfaces.
    share: f64,
    air: f64,
    glass: f64,
    to_air: f64,
    to_mass: f64,
    outside: f64,
    store: f64,
}

impl Room {
    fn new(load: &Load, glass: f64) -> Self {
        let (mass, surfaces) = (MASS.0 * load.area, SURFACES * load.area);
        let (to_mass, to_air) = (TO_MASS * mass, TO_AIR * surfaces);
        // The U-values count from the air to the air, so what lies between the air and the
        // surfaces comes off the ways out, and what lies between them and the mass off the walls'.
        let less = |way: f64, by: f64| {
            if way > 0.0 && way < 0.9 * by {
                1.0 / (1.0 / way - 1.0 / by)
            } else {
                way
            }
        };
        let more = if load.conductance > 0.0 {
            less(load.conductance, to_air) / load.conductance
        } else {
            1.0
        };
        let solid = (load.conductance - glass).max(0.0) * more;
        let glass = glass * more;
        Self {
            area: load.area,
            share: mass / surfaces,
            air: load.air.max(1.0e-3),
            glass,
            to_air,
            to_mass,
            outside: less(solid, to_mass),
            store: MASS.1 * load.area / 3600.0,
        }
    }

    /// The room after an hour that starts with the mass at `mass`, with `power` from
    /// the heating (or taken by the cooling), `gains` from inside and `sun`.
    fn after(&self, mass: f64, outside: f64, gains: f64, sun: f64, power: f64) -> State {
        let free = 0.5 * gains;
        let into_mass = self.share * (free + sun);
        let rest = (1.0 - self.share - self.glass / (TO_MASS * SURFACES * self.area)).max(0.0);
        let into_surface = rest * (free + sun);
        let h1 = 1.0 / (1.0 / self.air + 1.0 / self.to_air);
        let h2 = h1 + self.glass;
        let h3 = 1.0 / (1.0 / h2 + 1.0 / self.to_mass);
        let fresh = (free + power) / self.air + outside;
        let total = into_mass
            + self.outside * outside
            + h3 * (into_surface + self.glass * outside + h1 * fresh) / h2;
        let half = 0.5 * (h3 + self.outside);
        let next = (mass * (self.store - half) + total) / (self.store + half);
        let mean = f64::midpoint(mass, next);
        let surface = (self.to_mass * mean + into_surface + self.glass * outside + h1 * fresh)
            / (self.to_mass + self.glass + h1);
        let air =
            (self.to_air * surface + self.air * outside + free + power) / (self.to_air + self.air);
        State {
            air,
            surface,
            mass: next,
            power,
        }
    }

    /// The room after an hour in which heating and cooling keep the air between the two of
    /// `wanted`.
    fn settle(&self, mass: f64, outside: f64, inner: (f64, f64), wanted: (f64, f64)) -> State {
        let (gains, sun) = inner;
        let idle = self.after(mass, outside, gains, sun, 0.0);
        let goal = if idle.air < wanted.0 {
            wanted.0
        } else if idle.air > wanted.1 {
            wanted.1
        } else {
            return idle;
        };
        let probe = 10.0 * self.area;
        let moved = self.after(mass, outside, gains, sun, probe);
        let power = probe * (goal - idle.air) / (moved.air - idle.air);
        self.after(mass, outside, gains, sun, power)
    }
}

/// The hours of the night, when the heating is turned down.
const fn at_night(hour: usize) -> bool {
    let clock = hour % 24;
    clock >= 23 || clock < 6
}

/// The year of the building under `weather`. `hidden` says what stands in the way of the sun;
/// `go_on` is asked between rooms and ends the work when it says no.
#[must_use]
pub fn building(
    snapshot: &Snapshot,
    settings: &Settings,
    weather: &Weather,
    hidden: Hidden<'_>,
    go_on: &dyn Fn() -> bool,
) -> Option<Building> {
    let north = Coordinates::of(snapshot).true_north;
    let spaces = loads::spaces(snapshot);
    let suns = suns(weather);
    let mut out = Building {
        load: vec![[0.0; 2]; HOURS],
        ..Building::default()
    };
    for load in performance::rooms(snapshot, settings) {
        if !go_on() {
            return None;
        }
        if load.area <= 0.0 {
            continue;
        }
        let space = load
            .room
            .and_then(|r| spaces.get(&r))
            .map_or_else(loads::Space::default, |(_, s)| s.clone());
        let mut windows: Vec<Surroundings<'_>> = load
            .windows
            .iter()
            .map(|w| Surroundings::new(w, north, hidden))
            .collect();
        let glass = (load.window_area * settings.window_u).min(load.conductance);
        let room = Room::new(&load, glass);
        let mut found = Hourly {
            year: performance::same_all_year(&load, &space, settings),
            ..Hourly::default()
        };
        let gains = (load.area * (space.lighting + space.equipment) + load.people * loads::PERSON)
            * settings.in_use;
        let (mut kept, mut open) = (0.0, 0.0);
        let mut mass = space.heating;
        // The last month runs ahead of the year, so that it starts warm.
        for step in (HOURS - 744..HOURS).chain(HOURS..2 * HOURS) {
            let k = step % HOURS;
            let (Some(hour), Some(sun)) = (weather.hours.get(k), suns.get(k)) else {
                continue;
            };
            let mut in_room = (gains, 0.0);
            for window in &mut windows {
                let (got, all) = sun.through(window, settings.blinds);
                in_room.1 += got;
                if step >= HOURS {
                    kept += all - got;
                    open += all;
                }
            }
            let low = space.heating - if at_night(k) { settings.night } else { 0.0 };
            let wanted = (low, space.cooling.max(low));
            let State {
                power, mass: next, ..
            } = room.settle(mass, hour.temperature, in_room, wanted);
            mass = next;
            if step < HOURS {
                continue;
            }
            let month = month_of(k / 24);
            let sides = [power.max(0.0), (-power).max(0.0)];
            found.heating.meet(sides[0], k);
            found.cooling.meet(sides[1], k);
            if let Some(v) = found.year.heating.get_mut(month) {
                *v += sides[0] / 1000.0;
            }
            if let Some(v) = found.year.cooling.get_mut(month) {
                *v += sides[1] / 1000.0;
            }
            if let Some(both) = out.load.get_mut(k) {
                both[0] += sides[0];
                both[1] += sides[1];
            }
        }
        found.shade = if open > 0.0 { kept / open } else { 0.0 };
        out.rooms.push(found);
    }
    for (k, [heating, cooling]) in out.load.iter().enumerate() {
        out.all.heating.meet(*heating, k);
        out.all.cooling.meet(*cooling, k);
    }
    out.all.year = performance::total(out.rooms.iter().map(|r| &r.year));
    Some(out)
}
