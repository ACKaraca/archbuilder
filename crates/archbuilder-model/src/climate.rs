//! The wind and the damp of a place, summed up from the hours of its weather file: how often the
//! wind comes from where and how fast, by season, and how damp the air is in each month.

use arc_doc::Snapshot;
use serde::{Deserialize, Serialize};

use crate::spatial;
use crate::types::{self, PROJECT, project};

/// The longest text the project record keeps.
pub const MAX_BYTES: u64 = 8192;
/// The directions of the rose, the first from north, then clockwise.
pub const SECTORS: usize = 16;
/// The speeds the classes of the wind end at, in m/s; the last has no end.
pub const SPEEDS: [f64; 5] = [2.0, 4.0, 6.0, 8.0, 11.0];
/// The classes of speed.
pub const CLASSES: usize = SPEEDS.len() + 1;
/// Slower than this there is no wind to speak of, in m/s.
pub const CALM: f64 = 0.5;
/// The seasons, each of three months from December on.
pub const SEASONS: usize = 4;
/// The dampness of the air where nothing is known, in percent.
pub const DAMP: f64 = 50.0;

/// The hours of the wind by direction and class of speed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Rose {
    /// The hours without wind.
    pub calm: u32,
    /// The hours from each direction in each class.
    pub hours: [[u32; CLASSES]; SECTORS],
}

impl Rose {
    /// All hours, those without wind too.
    #[must_use]
    pub fn total(&self) -> u32 {
        self.calm + self.hours.iter().flatten().sum::<u32>()
    }

    /// The hours from the direction `sector`.
    #[must_use]
    pub fn from(&self, sector: usize) -> u32 {
        self.hours.get(sector).map_or(0, |h| h.iter().sum())
    }

    /// The direction the wind comes from most; `None` without wind.
    #[must_use]
    pub fn most(&self) -> Option<usize> {
        (0..SECTORS)
            .filter(|s| self.from(*s) > 0)
            // The first of equals.
            .max_by_key(|s| (self.from(*s), SECTORS - s))
    }
}

/// The wind and the damp of a year at one place.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Air {
    /// The hours without wind in each season, from winter.
    calm: Vec<u32>,
    /// The hours by season, direction and class of speed, one after the other.
    wind: Vec<u32>,
    /// The mean relative humidity of each month, in percent.
    pub damp: [f64; 12],
}

impl Air {
    /// Reads the hours of a weather file (EPW); `None` when more than a tenth of the hours do not
    /// tell the wind.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let mut out = Self {
            calm: vec![0; SEASONS],
            wind: vec![0; SEASONS * SECTORS * CLASSES],
            damp: [DAMP; 12],
        };
        let (mut all, mut told) = (0_u32, 0_u32);
        let mut damp = [(0.0, 0.0); 12];
        for line in text.lines().skip(8).filter(|l| !l.trim().is_empty()) {
            let cells: Vec<&str> = line.split(',').map(str::trim).collect();
            let cell = |k: usize, most: f64| {
                let value = cells.get(k)?.parse::<f64>().ok()?;
                (0.0..=most).contains(&value).then_some(value)
            };
            let month = cells.get(1)?.parse::<usize>().ok()?;
            let sum = damp.get_mut(month.checked_sub(1)?)?;
            all += 1;
            if let Some(humidity) = cell(8, 110.0) {
                *sum = (sum.0 + humidity, sum.1 + 1.0);
            }
            let (Some(from), Some(speed)) = (cell(20, 360.0), cell(21, 40.0)) else {
                continue;
            };
            told += 1;
            // December starts the winter.
            let season = month % 12 / 3;
            let slot = if speed < CALM {
                out.calm.get_mut(season)
            } else {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    clippy::cast_precision_loss,
                    reason = "one of sixteen directions"
                )]
                let sector = (from / 360.0 * SECTORS as f64).round() as usize % SECTORS;
                let class = SPEEDS.iter().filter(|s| speed >= **s).count();
                out.wind
                    .get_mut((season * SECTORS + sector) * CLASSES + class)
            };
            *slot? += 1;
        }
        if all == 0 || told < all - all / 10 {
            return None;
        }
        for (mean, (sum, count)) in out.damp.iter_mut().zip(damp) {
            if count > 0.0 {
                *mean = (sum / count * 10.0_f64).round() / 10.0;
            }
        }
        Some(out)
    }

    /// The text the project record keeps.
    #[must_use]
    pub fn to_text(&self) -> Option<String> {
        serde_json::to_string(self).ok()
    }

    /// The wind and the damp of the project of `snapshot`, when its weather told them.
    #[must_use]
    pub fn of(snapshot: &Snapshot) -> Option<Self> {
        spatial::objects(snapshot, PROJECT)
            .first()
            .and_then(|p| serde_json::from_str::<Self>(types::text(&p.values, project::AIR)?).ok())
            .filter(|a| a.calm.len() == SEASONS && a.wind.len() == SEASONS * SECTORS * CLASSES)
    }

    /// The rose of the season `only` (0 winter, 1 spring, 2 summer, 3 autumn), or of the year.
    #[must_use]
    pub fn rose(&self, only: Option<usize>) -> Rose {
        let mut out = Rose::default();
        for season in (0..SEASONS).filter(|s| only.is_none_or(|o| o == *s)) {
            out.calm += self.calm.get(season).copied().unwrap_or(0);
            for (sector, hours) in out.hours.iter_mut().enumerate() {
                for (class, slot) in hours.iter_mut().enumerate() {
                    let k = (season * SECTORS + sector) * CLASSES + class;
                    *slot += self.wind.get(k).copied().unwrap_or(0);
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rose_counts_the_hours_by_direction_speed_and_season() {
        let line = |month: usize, damp: f64, from: f64, speed: f64| {
            let mut cells = vec!["0".to_owned(); 35];
            cells[1] = month.to_string();
            cells[8] = damp.to_string();
            cells[20] = from.to_string();
            cells[21] = speed.to_string();
            cells.join(",")
        };
        let head = "head\n".repeat(8);
        let hours = [
            line(1, 80.0, 355.0, 3.0),
            line(1, 60.0, 5.0, 12.0),
            line(7, 40.0, 225.0, 5.0),
            line(7, 40.0, 0.0, 0.0),
        ];
        let air = Air::read(&(head.clone() + &hours.join("\n"))).unwrap_or_else(|| Air {
            calm: Vec::new(),
            wind: Vec::new(),
            damp: [0.0; 12],
        });
        let year = air.rose(None);
        assert_eq!((year.total(), year.calm, year.most()), (4, 1, Some(0)));
        assert_eq!((year.hours[0][1], year.hours[0][5]), (1, 1));
        assert_eq!(year.hours[10][2], 1);
        assert_eq!(air.rose(Some(0)).total(), 2);
        assert_eq!(air.rose(Some(2)).most(), Some(10));
        assert!((air.damp[0] - 70.0).abs() < 1.0e-9 && (air.damp[2] - DAMP).abs() < 1.0e-9);
        let text = air.to_text().unwrap_or_default();
        assert_eq!(serde_json::from_str::<Air>(&text).ok(), Some(air));
        // A file that leaves out the wind tells none.
        assert!(Air::read(&(head + &line(1, 80.0, 999.0, 999.0))).is_none());
    }
}
