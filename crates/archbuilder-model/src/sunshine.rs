//! The hours of sun on the facades and the windows on one day, with everything that stands around
//! in the way. A room is well placed when one of its windows gets an hour and a half on a day
//! between February and the start of spring (EN 17037).

use std::collections::BTreeMap;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::coordinates::Coordinates;
use crate::loads::{Opening, Stretch};
use crate::performance::{self, Hidden, Settings};
use crate::{spatial, types};

/// The least hours of sun of a room.
pub const LEAST: f64 = 1.5;
/// The steps of an hour.
const STEPS: u32 = 4;
/// The hours each direction of [`ways`] stands for.
pub(crate) const HOURS_OF_A_WAY: f64 = 0.25;
/// The sun this low is behind the horizon of most places, in degrees.
const LOWEST: f64 = 5.0;
/// The largest distance of two points on a facade.
const STEP: f64 = 1.0;

/// A point of a facade with its hours of sun.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    /// The middle of the piece of the facade it stands for, on its outside.
    pub at: [f64; 3],
    /// The direction to the outside.
    pub normal: [f64; 2],
    /// The width of the piece.
    pub width: f64,
    /// Whether it is the lowest piece of its stretch of wall.
    pub foot: bool,
    /// The area of the piece.
    pub area: f64,
    /// The hours of sun.
    pub hours: f64,
}

/// The sun of one room.
#[derive(Debug, Clone, PartialEq)]
pub struct Sunny {
    /// The room.
    pub room: Option<ObjectId>,
    /// Its storey.
    pub storey: Option<ObjectId>,
    /// Its number and name.
    pub name: String,
    /// The hours of sun on the window that gets the most; `None` without a window.
    pub hours: Option<f64>,
    /// The outside walls around it.
    pub spots: Vec<Spot>,
}

/// The sun on a day over the year: its ways through the sky, a quarter of an hour each.
pub(crate) fn ways(latitude: f64, north: f64, month: u32, day: u32) -> Vec<[f64; 3]> {
    let before: u32 = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
        .iter()
        .take(month.saturating_sub(1) as usize)
        .sum();
    let day = f64::from(before + day);
    let declination = 23.45_f64.to_radians() * (TAU * (284.0 + day) / 365.0).sin();
    let phi = latitude.to_radians();
    (0..24 * STEPS)
        .filter_map(|k| {
            let turn = ((f64::from(k) + 0.5) / f64::from(STEPS) - 12.0) * PI / 12.0;
            let up = phi.sin() * declination.sin() + phi.cos() * declination.cos() * turn.cos();
            let height = up.clamp(-1.0, 1.0).asin();
            let east = -declination.cos() * turn.sin();
            let ahead = declination.sin() * phi.cos() - declination.cos() * turn.cos() * phi.sin();
            let azimuth = east.atan2(ahead);
            let around = FRAC_PI_2 + north - azimuth;
            (height > LOWEST.to_radians()).then(|| {
                [
                    height.cos() * around.cos(),
                    height.cos() * around.sin(),
                    height.sin(),
                ]
            })
        })
        .collect()
}

/// The hours of sun at `at` on a face toward `normal`.
fn hours(at: [f64; 3], normal: [f64; 2], ways: &[[f64; 3]], hidden: Hidden<'_>) -> f64 {
    ways.iter()
        .filter(|w| w[0] * normal[0] + w[1] * normal[1] > 1.0e-3 && !hidden(at, **w))
        .map(|_| 1.0 / f64::from(STEPS))
        .sum()
}

fn on_window(w: &Opening, ways: &[[f64; 3]], hidden: Hidden<'_>) -> f64 {
    let at = [
        w.middle[0] + w.normal[0] * 0.02,
        w.middle[1] + w.normal[1] * 0.02,
        w.sill + w.height / 2.0,
    ];
    hours(at, w.normal, ways, hidden)
}

fn on_wall(s: &Stretch, ways: &[[f64; 3]], hidden: Hidden<'_>, out: &mut Vec<Spot>) {
    let length = (s.to[0] - s.from[0]).hypot(s.to[1] - s.from[1]);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the length of a wall"
    )]
    let count = |size: f64, step: f64| (size / step).ceil().clamp(1.0, 1000.0) as u32;
    let (along, up) = (count(length, STEP), count(s.height, 2.0 * STEP));
    for i in 0..along {
        for j in 0..up {
            let (t, rise) = (
                (f64::from(i) + 0.5) / f64::from(along),
                (f64::from(j) + 0.5) / f64::from(up),
            );
            let [x, y] =
                [0, 1].map(|k: usize| s.from[k] + (s.to[k] - s.from[k]) * t + s.normal[k] * 0.02);
            let at = [x, y, s.base + rise * s.height];
            out.push(Spot {
                at,
                normal: s.normal,
                foot: j == 0,
                width: length / f64::from(along),
                area: length * s.height / f64::from(along * up),
                hours: hours(at, s.normal, ways, hidden),
            });
        }
    }
}

/// The sun on the outside walls and the windows of every enclosed room at `latitude`, on the day
/// given by its month, from one, and its day. `hidden` says what stands in the way, and `go_on`
/// is asked between rooms and ends the work when it says no.
#[must_use]
pub fn of(
    snapshot: &Snapshot,
    latitude: f64,
    (month, day): (u32, u32),
    hidden: Hidden<'_>,
    go_on: &dyn Fn() -> bool,
) -> Option<Vec<Sunny>> {
    let ways = ways(latitude, Coordinates::of(snapshot).true_north, month, day);
    let storeys: BTreeMap<ObjectId, ObjectId> = spatial::objects(snapshot, types::STOREY)
        .iter()
        .flat_map(|s| {
            crate::room::of_storey(snapshot, s.id)
                .into_iter()
                .map(|r| (r.id, s.id))
        })
        .collect();
    performance::rooms(snapshot, &Settings::of(snapshot))
        .into_iter()
        .map(|load| {
            go_on().then(|| {
                let mut spots = Vec::new();
                for stretch in &load.facade {
                    on_wall(stretch, &ways, hidden, &mut spots);
                }
                Sunny {
                    hours: load
                        .windows
                        .iter()
                        .map(|w| on_window(w, &ways, hidden))
                        .reduce(f64::max),
                    storey: load.room.and_then(|r| storeys.get(&r).copied()),
                    room: load.room,
                    name: load.name,
                    spots,
                }
            })
        })
        .collect()
}

/// The mean hours of sun of the walls that face north, east, south and west with their areas, in
/// that order; `north` is the direction of true north in the project.
#[must_use]
pub fn by_side(rooms: &[Sunny], north: f64) -> [(f64, f64); 4] {
    let mut out = [(0.0, 0.0); 4];
    for spot in rooms.iter().flat_map(|r| &r.spots) {
        let azimuth = performance::azimuth(north, spot.normal);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "one of four"
        )]
        let side = (azimuth / FRAC_PI_2).round() as usize % 4;
        out[side].0 += spot.hours * spot.area;
        out[side].1 += spot.area;
    }
    out.map(|(sum, area): (f64, f64)| (if area > 0.0 { sum / area } else { 0.0 }, area))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sun_stands_twelve_hours_at_the_start_of_spring() {
        let ways = ways(41.0, 0.0, 3, 21);
        let free = |_: [f64; 3], _: [f64; 3]| false;
        let on = |normal: [f64; 2]| hours([0.0; 3], normal, &ways, &free);
        // All day but the low sun on the south, half of it east and west, none north.
        assert!(
            (10.5..11.6).contains(&on([0.0, -1.0])),
            "{}",
            on([0.0, -1.0])
        );
        assert!((on([1.0, 0.0]) - on([-1.0, 0.0])).abs() < 0.26);
        assert!((5.0..6.0).contains(&on([1.0, 0.0])));
        assert!(on([0.0, 1.0]) < 0.3);
        let behind = |_: [f64; 3], way: [f64; 3]| way[0] > 0.0;
        assert!(hours([0.0; 3], [0.0, -1.0], &ways, &behind) < 6.0);
    }
}
