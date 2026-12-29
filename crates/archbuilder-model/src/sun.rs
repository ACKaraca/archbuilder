//! The sun of a plan view: where it stands for a place, date and time, and the shadows the
//! walls, roofs and masses throw on the level of the view's storey. The setting is the view's
//! `sun` setting; nothing else is stored.
//!
//! The position uses the low-precision solar coordinates (about 0.01 degrees between 1950 and
//! 2050), which is finer than a shadow drawn on paper.
//!
//! shortcut: shadows fall on flat ground only, a shadow is the hull of its caster (a concave
//! roof or mass covers slightly more). A 3D view casts its own ([`crate::view_look`]).

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};

use crate::coordinates::Coordinates;
use crate::mass::Mass;
use crate::spatial;
use crate::types::{MASS, ROOF, WALL};
use crate::wall::Wall;

/// The view setting that turns shadows on.
pub const VIEW_SETTING: &str = "sun";
/// The longest shadow as a multiple of the caster's height: a low sun would cover the sheet.
const MAX_REACH: f64 = 30.0;

/// The place and moment a view shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Setting {
    /// Degrees north.
    pub latitude: f64,
    /// Degrees east.
    pub longitude: f64,
    /// Year, month and day.
    pub date: (i32, u32, u32),
    /// Hour and minute of the clock.
    pub time: (u32, u32),
    /// Hours the clock is ahead of universal time.
    pub utc_offset: f64,
}

/// Istanbul at noon on the summer solstice: what a view shows until a value is given.
impl Default for Setting {
    fn default() -> Self {
        Self {
            latitude: 41.0,
            longitude: 29.0,
            date: (2026, 6, 21),
            time: (12, 0),
            utc_offset: 3.0,
        }
    }
}

/// Where the sun stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    /// Radians from true north, clockwise.
    pub azimuth: f64,
    /// Radians above the horizon.
    pub altitude: f64,
}

/// `YYYY-MM-DD` as year, month and day, when the day exists.
#[must_use]
pub fn parse_date(text: &str) -> Option<(i32, u32, u32)> {
    let mut parts = text.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => 28 + u32::from(leap),
        _ => return None,
    };
    (parts.next().is_none() && (1900..=2100).contains(&year) && (1..=days).contains(&day))
        .then_some((year, month, day))
}

/// `HH:MM` as hour and minute.
#[must_use]
pub fn parse_time(text: &str) -> Option<(u32, u32)> {
    let (hour, minute) = text.split_once(':')?;
    let (hour, minute) = (hour.parse().ok()?, minute.parse().ok()?);
    (hour < 24 && minute < 60).then_some((hour, minute))
}

impl Setting {
    /// Whether every number is in range.
    #[must_use]
    pub fn valid(&self) -> bool {
        (-90.0..=90.0).contains(&self.latitude)
            && (-180.0..=180.0).contains(&self.longitude)
            && (-12.0..=14.0).contains(&self.utc_offset)
    }

    /// The text kept in the view.
    #[must_use]
    pub fn to_text(&self) -> String {
        let (y, mo, d) = self.date;
        let (h, mi) = self.time;
        format!(
            "{},{},{y:04}-{mo:02}-{d:02},{h:02}:{mi:02},{}",
            self.latitude, self.longitude, self.utc_offset
        )
    }

    /// The setting written by [`Self::to_text`].
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split(',');
        let out = Self {
            latitude: parts.next()?.parse().ok()?,
            longitude: parts.next()?.parse().ok()?,
            date: parse_date(parts.next()?)?,
            time: parse_time(parts.next()?)?,
            utc_offset: parts.next()?.parse().ok()?,
        };
        (parts.next().is_none() && out.valid()).then_some(out)
    }

    /// Where the sun stands.
    #[must_use]
    pub fn position(&self) -> Position {
        let (y, m, d) = self.date;
        let shift = (14 - i64::from(m)) / 12;
        let years = i64::from(y) + 4800 - shift;
        let months = i64::from(m) + 12 * shift - 3;
        let day_number = i64::from(d) + (153 * months + 2) / 5 + 365 * years + years / 4
            - years / 100
            + years / 400
            - 32045;
        let hour = f64::from(self.time.0) + f64::from(self.time.1) / 60.0 - self.utc_offset;
        // Days since 2000-01-01 12:00 universal time.
        #[allow(clippy::cast_precision_loss, reason = "a day number of this era")]
        let n = (day_number - 2_451_545) as f64 - 0.5 + hour / 24.0;
        let mean = 280.460 + 0.985_647_4 * n;
        let anomaly = (357.528 + 0.985_600_3 * n).to_radians();
        let ecliptic = (mean + 1.915 * anomaly.sin() + 0.020 * (2.0 * anomaly).sin()).to_radians();
        let tilt = (23.439 - 0.000_000_4 * n).to_radians();
        let ascension = (tilt.cos() * ecliptic.sin()).atan2(ecliptic.cos());
        let declination = (tilt.sin() * ecliptic.sin()).asin();
        let sidereal = (18.697_374_558 + 24.065_709_824_419_08 * n) * 15.0 + self.longitude;
        let hour_angle = sidereal.to_radians() - ascension;
        let phi = self.latitude.to_radians();
        let altitude = (phi.sin() * declination.sin()
            + phi.cos() * declination.cos() * hour_angle.cos())
        .asin();
        let azimuth = (-declination.cos() * hour_angle.sin())
            .atan2(declination.sin() * phi.cos() - declination.cos() * hour_angle.cos() * phi.sin())
            .rem_euclid(std::f64::consts::TAU);
        Position { azimuth, altitude }
    }
}

/// The sun setting of the plan view `view`, when it shows shadows.
#[must_use]
pub fn of_view(snapshot: &Snapshot, view: ObjectId) -> Option<Setting> {
    Setting::parse(&crate::view_settings::of_view(
        snapshot,
        view,
        VIEW_SETTING,
    )?)
}

/// The direction toward the sun in project coordinates, for a project whose north stands at
/// `true_north`; its height is negative while the sun is down.
#[must_use]
pub fn toward(true_north: f64, setting: &Setting) -> [f64; 3] {
    let sun = setting.position();
    let around = std::f64::consts::FRAC_PI_2 + true_north - sun.azimuth;
    let flat = sun.altitude.cos();
    [around.cos() * flat, around.sin() * flat, sun.altitude.sin()]
}

/// The way of the sun on the day of `setting`: the direction toward it at every ten minutes it is
/// up, with the minute of the day.
#[must_use]
pub fn day(true_north: f64, setting: &Setting) -> Vec<(u32, [f64; 3])> {
    (0..24 * 60)
        .step_by(10)
        .map(|minute| {
            let time = (minute / 60, minute % 60);
            (minute, toward(true_north, &Setting { time, ..*setting }))
        })
        .filter(|(_, d)| d[2] > 0.0)
        .collect()
}

/// The horizontal move of a shadow per meter of height, in project coordinates; `None` while the
/// sun is down.
#[must_use]
pub fn throw(snapshot: &Snapshot, setting: &Setting) -> Option<[f64; 2]> {
    let sun = setting.position();
    if sun.altitude <= 0.5_f64.to_radians() {
        return None;
    }
    let reach = sun.altitude.tan().recip().min(MAX_REACH);
    let around = std::f64::consts::FRAC_PI_2 + Coordinates::of(snapshot).true_north - sun.azimuth;
    Some([-around.cos() * reach, -around.sin() * reach])
}

/// The convex hull of `points`, counter-clockwise.
fn hull(mut points: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let half = |points: &mut dyn Iterator<Item = [f64; 2]>| {
        let mut out: Vec<[f64; 2]> = Vec::new();
        for p in points {
            while let [.., a, b] = out[..] {
                if (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) > 1.0e-9 {
                    break;
                }
                out.pop();
            }
            out.push(p);
        }
        out.pop();
        out
    };
    let mut lower = half(&mut points.iter().copied());
    lower.extend(half(&mut points.iter().rev().copied()));
    lower
}

/// The casters of shadows: walls, roofs and masses.
#[must_use]
pub fn casters(snapshot: &Snapshot) -> Vec<ObjectId> {
    [WALL, ROOF, MASS]
        .into_iter()
        .flat_map(|key| spatial::objects(snapshot, key))
        .map(|o| o.id)
        .collect()
}

/// The footprint of a caster with the elevations of its base and top.
fn prism(snapshot: &Snapshot, object: &Object) -> Option<(Vec<[f64; 2]>, f64, f64)> {
    match spatial::type_of(snapshot, object.id)?.as_str() {
        WALL => {
            let wall = Wall::of(snapshot, object)?;
            let storey = object
                .header
                .owner
                .and_then(|id| spatial::get(snapshot, id))?;
            let base = spatial::storey_elevation(snapshot, &storey) + wall.base_offset;
            Some((wall.plain_outline(), base, base + wall.height))
        }
        ROOF => {
            let roof = crate::roof::Derived::of(snapshot, object).ok()?;
            let top = roof.surface.top();
            Some((roof.surface.outline.clone(), top, top))
        }
        MASS => {
            let mass = Mass::from_values(&object.values)?;
            let base = crate::mass::base(snapshot, object, &mass);
            if mass.void {
                return None;
            }
            // Around every level of it: the shadow is a hull anyway.
            let around = mass
                .levels()
                .iter()
                .flat_map(|t| mass.bent_ring(*t))
                .map(|p| [p[0], p[1]])
                .collect();
            let (_, high) = mass.extent();
            Some((around, base, base + high))
        }
        _ => None,
    }
}

/// The outline of the shadow `object` throws on the level `ground`, for the move `throw` per
/// meter of height. Empty when the object does not rise above the ground.
#[must_use]
pub fn shadow(snapshot: &Snapshot, object: &Object, ground: f64, throw: [f64; 2]) -> Vec<[f64; 2]> {
    let Some((footprint, bottom, top)) = prism(snapshot, object) else {
        return Vec::new();
    };
    if top <= ground + 1.0e-6 {
        return Vec::new();
    }
    let mut thrown = Vec::with_capacity(2 * footprint.len());
    for z in [bottom, top] {
        let rise = (z - ground).max(0.0);
        thrown.extend(
            footprint
                .iter()
                .map(|p| [p[0] + throw[0] * rise, p[1] + throw[1] * rise]),
        );
    }
    hull(thrown)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(latitude: f64, date: &str, time: &str) -> Position {
        Setting {
            latitude,
            longitude: 0.0,
            date: parse_date(date).unwrap_or_default(),
            time: parse_time(time).unwrap_or_default(),
            utc_offset: 0.0,
        }
        .position()
    }

    #[test]
    fn noon_altitudes_match_the_declination() {
        // At solar noon the altitude is 90 degrees less the latitude plus the declination.
        let summer = at(41.0, "2026-06-21", "12:00");
        assert!((summer.altitude.to_degrees() - 72.44).abs() < 0.1);
        assert!((summer.azimuth.to_degrees() - 180.0).abs() < 2.0);
        let winter = at(41.0, "2026-12-21", "12:00");
        assert!((winter.altitude.to_degrees() - 25.56).abs() < 0.1);
        let morning = at(41.0, "2026-06-21", "06:00");
        assert!((60.0..90.0).contains(&morning.azimuth.to_degrees()));
        assert!(at(41.0, "2026-06-21", "00:00").altitude < 0.0);
        assert!(parse_date("2026-02-29").is_none());
    }

    #[test]
    fn the_sun_stands_in_the_south_at_noon_and_turns_with_true_north() {
        let noon = Setting {
            longitude: 0.0,
            utc_offset: 0.0,
            ..Setting::default()
        };
        let [x, y, z] = toward(0.0, &noon);
        assert!(x.abs() < 0.05 && y < -0.2 && z > 0.9, "{x} {y} {z}");
        let [x, y, _] = toward(std::f64::consts::FRAC_PI_2, &noon);
        assert!(x > 0.2 && y.abs() < 0.05, "{x} {y}");
        let night = Setting {
            time: (0, 0),
            ..noon
        };
        assert!(toward(0.0, &night)[2] < 0.0);
    }

    #[test]
    fn the_hull_drops_inner_points() {
        let h = hull(vec![
            [0.0, 0.0],
            [2.0, 0.0],
            [1.0, 1.0],
            [2.0, 2.0],
            [0.0, 2.0],
        ]);
        assert_eq!(h.len(), 4);
    }
}
