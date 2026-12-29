//! The weather of a place over the 8,760 hours of a typical year, read from a weather file (EPW)
//! and kept with the project: the temperature, the sun straight on and the light of the sky.

use std::f64::consts::{PI, TAU};

use arc_doc::Snapshot;

use crate::spatial;
use crate::types::{self, PROJECT, project};

/// The hours of a year without a leap day.
pub const HOURS: usize = 8760;
/// The longest text the project record keeps.
pub const MAX_BYTES: u64 = 60_000;
/// The largest weather file that is read.
pub const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
/// The days before each month.
const BEFORE: [usize; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
/// The digits of the numbers in the text.
const DIGITS: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz+/";
/// The lowest temperature the text can hold; it counts tenths of a degree from there.
const COLDEST: f64 = -100.0;

/// The weather of one hour.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Hour {
    /// The temperature outside in degrees Celsius.
    pub temperature: f64,
    /// The sun on a surface that faces it, in watts per square meter.
    pub sun: f64,
    /// The light of the sky on a level surface, in watts per square meter.
    pub sky: f64,
}

/// The weather of a year at one place.
#[derive(Debug, Clone, PartialEq)]
pub struct Weather {
    /// The place, as the file names it.
    pub place: String,
    /// Degrees north.
    pub latitude: f64,
    /// Degrees east.
    pub longitude: f64,
    /// The hours the local time is ahead of universal time.
    pub zone: f64,
    /// The hours of the year from the first of January, [`HOURS`] of them.
    pub hours: Vec<Hour>,
}

/// The month from 0 of the day `day` of the year from 0.
#[must_use]
pub fn month_of(day: usize) -> usize {
    BEFORE
        .iter()
        .filter(|b| **b <= day)
        .count()
        .saturating_sub(1)
}

/// The day of the month from 1 and the month from 1 of the hour `hour` of the year.
#[must_use]
pub fn date_of(hour: usize) -> (usize, usize) {
    let day = hour / 24;
    let month = month_of(day);
    let first = BEFORE.get(month).copied().unwrap_or(0);
    (day - first + 1, month + 1)
}

impl Weather {
    /// Reads the text of a weather file; `None` when it is not one, when it does not hold every
    /// hour of a year, or when more than a tenth of its values are missing.
    ///
    /// The format is the one the EnergyPlus documentation describes: eight lines of heading, the
    /// first with the place, then a line for each hour. The leap day is left out.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let mut lines = text.trim_start_matches('\u{feff}').lines();
        let head: Vec<&str> = lines.next()?.split(',').map(str::trim).collect();
        if !head.first()?.eq_ignore_ascii_case("LOCATION") {
            return None;
        }
        let number = |k: usize| head.get(k)?.parse::<f64>().ok();
        let within = |v: f64, most: f64| (-most..=most).contains(&v).then_some(v);
        let name = |k: usize| head.get(k).copied().filter(|w| !w.is_empty() && *w != "-");
        let place: Vec<&str> = [1, 3].into_iter().filter_map(name).collect();
        let mut hours = Vec::with_capacity(HOURS);
        let mut last = Hour::default();
        let mut missing = 0_usize;
        for line in lines.skip(7).filter(|l| !l.trim().is_empty()) {
            let cells: Vec<&str> = line.split(',').map(str::trim).collect();
            let cell = |k: usize| cells.get(k)?.parse::<f64>().ok();
            let (month, day) = (cell(1)?, cell(2)?);
            if (month - 2.0).abs() < 0.5 && day > 28.5 {
                continue;
            }
            if hours.len() == HOURS {
                return None;
            }
            // A value beyond what is possible stands for a missing one: the hour before counts.
            let mut take = |k: usize, low: f64, high: f64, before: f64| {
                cell(k)
                    .filter(|v| (low..=high).contains(v))
                    .unwrap_or_else(|| {
                        missing += 1;
                        before
                    })
            };
            last = Hour {
                temperature: take(6, -90.0, 70.0, last.temperature),
                sun: take(14, 0.0, 1500.0, last.sun),
                sky: take(15, 0.0, 1500.0, last.sky),
            };
            hours.push(last);
        }
        if hours.len() != HOURS || missing > HOURS * 3 / 10 {
            return None;
        }
        Some(Self {
            place: place
                .join(", ")
                .chars()
                .filter(|c| !c.is_control())
                .take(100)
                .collect(),
            latitude: within(number(6)?, 90.0)?,
            longitude: within(number(7)?, 180.0)?,
            zone: within(number(8)?, 14.0)?,
            hours,
        })
    }

    /// The text the project record keeps: a line with the place, a line with six digits for each
    /// hour.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut out = format!(
            "{}|{}|{}|{}\n",
            self.place.replace(['|', '\n'], " "),
            self.latitude,
            self.longitude,
            self.zone
        );
        let mut put = |value: f64| {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "clamped to two digits"
            )]
            let n = value.round().clamp(0.0, 4095.0) as usize;
            for digit in [n / 64, n % 64] {
                out.push(char::from(DIGITS.get(digit).copied().unwrap_or(b'0')));
            }
        };
        for hour in &self.hours {
            put((hour.temperature - COLDEST) * 10.0);
            put(hour.sun);
            put(hour.sky);
        }
        out
    }

    /// The weather of [`Self::to_text`].
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let (head, body) = text.split_once('\n')?;
        let mut parts = head.split('|');
        let place = parts.next()?.to_owned();
        let mut number = |most: f64| {
            let value = parts.next()?.parse::<f64>().ok()?;
            (-most..=most).contains(&value).then_some(value)
        };
        let (latitude, longitude, zone) = (number(90.0)?, number(180.0)?, number(14.0)?);
        let digit = |b: u8| DIGITS.iter().position(|d| *d == b);
        #[expect(clippy::cast_precision_loss, reason = "two digits")]
        let hours: Vec<Hour> = body
            .trim_end()
            .as_bytes()
            .chunks(6)
            .map(|c| {
                let value =
                    |k: usize| Some((digit(*c.get(k)?)? * 64 + digit(*c.get(k + 1)?)?) as f64);
                Some(Hour {
                    temperature: value(0)? / 10.0 + COLDEST,
                    sun: value(2)?,
                    sky: value(4)?,
                })
            })
            .collect::<Option<_>>()?;
        (hours.len() == HOURS).then_some(Self {
            place,
            latitude,
            longitude,
            zone,
            hours,
        })
    }

    /// The weather of the project of `snapshot`, when it has one.
    #[must_use]
    pub fn of(snapshot: &Snapshot) -> Option<Self> {
        spatial::objects(snapshot, PROJECT)
            .first()
            .and_then(|p| Self::parse(types::text(&p.values, project::WEATHER)?))
    }

    /// The sun in the middle of the hour `hour` of the year: its height over the horizon and its
    /// azimuth from true north, clockwise, in radians.
    #[must_use]
    pub fn sun_at(&self, hour: usize) -> (f64, f64) {
        #[expect(clippy::cast_precision_loss, reason = "an hour of the year")]
        let (day, clock) = ((hour / 24) as f64 + 1.0, (hour % 24) as f64 + 0.5);
        let b = TAU * (day - 81.0) / 365.0;
        // The clock against the sun, in hours: the equation of time and the place in its zone.
        let ahead = (9.87 * (2.0 * b).sin() - 7.53 * b.cos() - 1.5 * b.sin()) / 60.0
            + (self.longitude - 15.0 * self.zone) / 15.0;
        let turn = (clock + ahead - 12.0) * PI / 12.0;
        let declination = 23.45_f64.to_radians() * (TAU * (284.0 + day) / 365.0).sin();
        let phi = self.latitude.to_radians();
        let up = phi.sin() * declination.sin() + phi.cos() * declination.cos() * turn.cos();
        let east = -declination.cos() * turn.sin();
        let north = declination.sin() * phi.cos() - declination.cos() * turn.cos() * phi.sin();
        (
            up.clamp(-1.0, 1.0).asin(),
            east.atan2(north).rem_euclid(TAU),
        )
    }
}
