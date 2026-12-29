//! How the rooms feel over the year of the weather: how often they are too warm in summer with
//! open windows and no cooling, by the adaptive limits of EN 16798-1, and what people say of them
//! while heating and cooling hold the temperatures of the room, by ISO 7730.

use arc_base::ObjectId;
use arc_doc::Snapshot;

use super::{Peak, Room, Sun, Surroundings, at_night, suns};
use crate::climate::{Air, DAMP};
use crate::coordinates::Coordinates;
use crate::loads;
use crate::performance::{self, Hidden, Settings};
use crate::weather::{HOURS, Weather, month_of};

/// The heat the air takes along, in watt hours per cubic meter and kelvin.
const AIR: f64 = 0.34;
/// Inside warmer than this the windows are opened, in degrees Celsius.
const OPENED: f64 = 22.0;
/// The most hours over the limit, as a share of all hours of the warm days.
pub const MOST_OVER: f64 = 0.03;
/// Nights over this are too warm to sleep, in degrees Celsius.
const SLEEP: f64 = 26.0;
/// The mean of the days before from which on people live with the weather, and up to which the
/// limits are known.
const ADAPTED: (f64, f64) = (10.0, 30.0);
/// From this mean of the days before on people wear summer clothes.
const SUMMER_CLOTHES: f64 = 15.0;
/// The most the mean vote may differ from neutral in the second category.
pub const VOTE: f64 = 0.5;
/// How fast the air moves in a room, in m/s.
const DRAFT: f64 = 0.1;

/// How one room feels.
#[derive(Debug, Clone, PartialEq)]
pub struct Comfort {
    /// The room.
    pub room: Option<ObjectId>,
    /// Its number and name.
    pub name: String,
    /// The floor area in square meters.
    pub area: f64,
    /// Without cooling: the hours over the adaptive limit, as a share of those of warm days.
    pub over: f64,
    /// Without cooling: by how much and how long it is over, in kelvin hours.
    pub excess: f64,
    /// Without cooling: the hours over 26 °C between 23 and 6 o'clock.
    pub nights: u32,
    /// Without cooling: the highest temperature felt, in degrees Celsius, and its hour.
    pub warmest: Peak,
    /// Heated and cooled: the share of the hours of the day in which the mean vote is within half
    /// a point of neutral.
    pub within: f64,
    /// The mean vote farthest from neutral, from -3 (cold) to 3 (hot).
    pub vote: f64,
    /// The share of people it does not please then, in percent.
    pub displeased: f64,
}

impl Comfort {
    /// Whether it gets too warm without cooling.
    #[must_use]
    pub fn overheats(&self) -> bool {
        self.over > MOST_OVER
    }
}

/// The mean vote of people on a room by ISO 7730: `air` and `radiant` in degrees Celsius, the
/// relative humidity `damp` in percent, `activity` in met and `clothing` in clo.
#[must_use]
pub fn mean_vote(air: f64, radiant: f64, damp: f64, activity: f64, clothing: f64) -> f64 {
    let vapor = damp * 10.0 * (16.6536 - 4030.183 / (air + 235.0)).exp();
    let insulation = 0.155 * clothing;
    let heat = activity * 58.15;
    let covered = if insulation <= 0.078 {
        1.0 + 1.29 * insulation
    } else {
        1.05 + 0.645 * insulation
    };
    let forced = 12.1 * DRAFT.sqrt();
    let (air_k, radiant_k) = (air + 273.0, radiant + 273.0);
    // The surface of the clothes, where what comes through them leaves them.
    let skin = 35.7 - 0.028 * heat;
    let mut clothes = air_k + (35.5 - air) / (3.5 * (6.45 * insulation + 0.1));
    let mut convection = forced;
    for _ in 0..150 {
        convection = forced.max(2.38 * (clothes - air_k).abs().powf(0.25));
        let away = 3.96e-8 * covered * (clothes.powi(4) - radiant_k.powi(4))
            + covered * convection * (clothes - air_k);
        let next = f64::midpoint(clothes, skin - insulation * away + 273.0);
        let moved = (next - clothes).abs();
        clothes = next;
        if moved < 1.0e-4 {
            break;
        }
    }
    let skin_loss = 3.05e-3 * (5733.0 - 6.99 * heat - vapor);
    let sweat = (0.42 * (heat - 58.15)).max(0.0);
    let breath = 1.7e-5 * heat * (5867.0 - vapor) + 0.0014 * heat * (34.0 - air);
    let radiation = 3.96e-8 * covered * (clothes.powi(4) - radiant_k.powi(4));
    let carried = covered * convection * (clothes - air_k);
    (0.303 * (-0.036 * heat).exp() + 0.028)
        * (heat - skin_loss - sweat - breath - radiation - carried)
}

/// The share of people the mean vote `vote` does not please, in percent.
#[must_use]
pub fn displeased(vote: f64) -> f64 {
    100.0 - 95.0 * (-0.03353 * vote.powi(4) - 0.2179 * vote * vote).exp()
}

/// The mean of the days before each day, the later ones counting more.
fn running(weather: &Weather) -> Vec<f64> {
    let days: Vec<f64> = weather
        .hours
        .chunks(24)
        .map(|d| d.iter().map(|h| h.temperature).sum::<f64>() / 24.0)
        .collect();
    let mut mean = days.last().copied().unwrap_or(0.0);
    let mut out = Vec::with_capacity(days.len());
    // The last month runs ahead of the year.
    for k in (days.len().saturating_sub(30)..days.len()).chain(0..days.len()) {
        if out.len() == 30 {
            out.clear();
        }
        out.push(mean);
        mean = 0.2 * days[k] + 0.8 * mean;
    }
    out
}

/// What a room is reckoned with in an hour.
struct Now {
    outside: f64,
    /// The mean of the days before.
    before: f64,
    gains: f64,
    sun: f64,
    damp: f64,
}

/// A room over the year, once left alone and once held.
struct Follow<'a> {
    settings: &'a Settings,
    space: &'a loads::Space,
    /// The room with its windows shut and open.
    shut: Room,
    open: Room,
    /// The mass left alone and held.
    alone: f64,
    held: f64,
    felt: f64,
    warm: u32,
    over: u32,
    day: u32,
    within: u32,
    found: Comfort,
}

impl Follow<'_> {
    fn hour(&mut self, k: usize, now: &Now, counts: bool) {
        let Now {
            outside,
            before,
            gains,
            sun,
            damp,
        } = *now;
        let low = self.space.heating
            - if at_night(k) {
                self.settings.night
            } else {
                0.0
            };
        // Left alone: heated only, the windows open while that cools.
        let aired = self.felt > OPENED && outside < self.felt;
        let room = if aired { &self.open } else { &self.shut };
        let state = room.settle(self.alone, outside, (gains, sun), (low, f64::INFINITY));
        self.alone = state.mass;
        self.felt = state.felt();
        // Held: heated and cooled.
        let wanted = (low, self.space.cooling.max(low));
        let held = self.shut.settle(self.held, outside, (gains, sun), wanted);
        self.held = held.mass;
        if !counts {
            return;
        }
        let found = &mut self.found;
        found.warmest.meet(self.felt, k);
        if before >= ADAPTED.0 {
            self.warm += 1;
            let limit = 0.33 * before.min(ADAPTED.1) + 18.8 + 3.0;
            if self.felt > limit {
                self.over += 1;
                found.excess += self.felt - limit;
            }
            if at_night(k) && self.felt > SLEEP {
                found.nights += 1;
            }
        }
        if !at_night(k) {
            let clothing = if before >= SUMMER_CLOTHES {
                self.settings.summer_clothes
            } else {
                self.settings.winter_clothes
            };
            let vote = mean_vote(
                held.air,
                held.surface,
                damp,
                self.settings.activity,
                clothing,
            );
            self.day += 1;
            self.within += u32::from(vote.abs() <= VOTE);
            if vote.abs() > found.vote.abs() {
                found.vote = vote;
            }
        }
    }
}

/// How the rooms of `snapshot` feel under `weather`; `hidden` and `go_on` as for
/// [`super::building`].
#[must_use]
pub fn of(
    snapshot: &Snapshot,
    settings: &Settings,
    weather: &Weather,
    hidden: Hidden<'_>,
    go_on: &dyn Fn() -> bool,
) -> Option<Vec<Comfort>> {
    let north = Coordinates::of(snapshot).true_north;
    let spaces = loads::spaces(snapshot);
    let suns: Vec<Sun> = suns(weather);
    let damp = Air::of(snapshot).map_or([DAMP; 12], |a| a.damp);
    let before = running(weather);
    let mut out = Vec::new();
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
        let shut = Room::new(&load, glass);
        let mut open = shut;
        if !load.windows.is_empty() {
            open.air += AIR * settings.open_air * load.volume;
        }
        let gains = (load.area * (space.lighting + space.equipment) + load.people * loads::PERSON)
            * settings.in_use;
        let mut follow = Follow {
            settings,
            shut,
            open,
            alone: space.heating,
            held: space.heating,
            felt: space.heating,
            space: &space,
            warm: 0,
            over: 0,
            day: 0,
            within: 0,
            found: Comfort {
                room: load.room,
                name: load.name.clone(),
                area: load.area,
                over: 0.0,
                excess: 0.0,
                nights: 0,
                warmest: Peak {
                    power: f64::MIN,
                    hour: 0,
                },
                within: 1.0,
                vote: 0.0,
                displeased: 0.0,
            },
        };
        for step in (HOURS - 744..HOURS).chain(HOURS..2 * HOURS) {
            let k = step % HOURS;
            let (Some(hour), Some(sun)) = (weather.hours.get(k), suns.get(k)) else {
                continue;
            };
            let through = windows
                .iter_mut()
                .map(|w| sun.through(w, settings.blinds).0)
                .sum();
            let now = Now {
                outside: hour.temperature,
                before: before.get(k / 24).copied().unwrap_or(hour.temperature),
                gains,
                sun: through,
                damp: damp.get(month_of(k / 24)).copied().unwrap_or(DAMP),
            };
            follow.hour(k, &now, step >= HOURS);
        }
        let mut found = follow.found;
        found.over = f64::from(follow.over) / f64::from(follow.warm.max(1));
        found.within = f64::from(follow.within) / f64::from(follow.day.max(1));
        found.displeased = displeased(found.vote);
        out.push(found);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mean_vote_is_that_of_the_examples_of_the_standard() {
        // ISO 7730, table D.1: air, radiant, humidity, met, clo at 0.1 m/s.
        for (air, radiant, damp, met, clo, vote, unhappy) in [
            (22.0, 22.0, 60.0, 1.2, 0.5, -0.75, 17.0),
            (27.0, 27.0, 60.0, 1.2, 0.5, 0.77, 17.0),
            (23.5, 25.5, 60.0, 1.2, 0.5, -0.01, 5.0),
        ] {
            let got = mean_vote(air, radiant, damp, met, clo);
            assert!((got - vote).abs() < 0.03, "{got} {vote}");
            assert!((displeased(got) - unhappy).abs() < 1.0, "{got}");
        }
    }
}
