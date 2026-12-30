//! The shares of the plot that go with the separately owned units of a building. A unit is the
//! rooms of one department; its share follows from its value, which is its gross area times a
//! factor for where and what it is. The shares are whole numbers out of one whole and add up to
//! it.

use std::collections::BTreeMap;

use arc_doc::Snapshot;
use serde::{Deserialize, Serialize};

use crate::code_needs::Usage;
use crate::names::fold;
use crate::targets::{self, MAX_LINES, Unit};
use crate::{spatial, types};

/// The whole the shares are out of when none is given.
pub const USUAL_WHOLE: u32 = 1000;
/// The largest whole.
pub const MAX_WHOLE: u32 = 10_000_000;
/// The factors a unit may have.
pub const FACTOR_RANGE: (f64, f64) = (0.01, 100.0);
const MAX_TEXT: usize = 100;

/// What is written down for a unit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Entry {
    /// The department its rooms are in.
    pub department: String,
    /// Its number; empty for its place in the list.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub number: String,
    /// What it is, such as a dwelling or a shop.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// What a square meter of it is worth beside the others.
    pub factor: f64,
    /// What belongs to it elsewhere, such as a cellar.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub extras: String,
    /// Whether it belongs to all owners together and has no share.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub common: bool,
    /// What it is used for, for the parking and the shelter it asks for.
    #[serde(skip_serializing_if = "Usage::is_auto")]
    pub usage: Usage,
}

impl Default for Entry {
    fn default() -> Self {
        Self {
            department: String::new(),
            number: String::new(),
            kind: String::new(),
            factor: 1.0,
            extras: String::new(),
            common: false,
            usage: Usage::Auto,
        }
    }
}

/// The settings of the shares, kept with the targets of the project.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Land {
    /// The whole the shares are out of; zero for [`USUAL_WHOLE`].
    pub whole: u32,
    /// The units something is written down for.
    pub units: Vec<Entry>,
}

impl Land {
    /// Whether nothing is set.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Whether every number is in range and nothing is too long.
    #[must_use]
    pub fn valid(&self) -> bool {
        self.whole <= MAX_WHOLE
            && self.units.len() <= MAX_LINES
            && self.units.iter().all(|u| {
                (FACTOR_RANGE.0..=FACTOR_RANGE.1).contains(&u.factor)
                    && [&u.department, &u.number, &u.kind, &u.extras]
                        .into_iter()
                        .all(|t| t.chars().count() <= MAX_TEXT)
            })
    }

    /// What is written down for `department`, or what is usual.
    #[must_use]
    pub fn entry(&self, department: &str) -> Entry {
        let key = fold(department);
        let found = self.units.iter().find(|u| fold(&u.department) == key);
        found.cloned().unwrap_or_else(|| Entry {
            department: department.to_owned(),
            common: ["ortak", "common", "shared"]
                .iter()
                .any(|w| key.contains(w)),
            ..Entry::default()
        })
    }

    /// Writes `entry` down in place of the one before.
    pub fn keep(&mut self, entry: Entry) {
        let key = fold(&entry.department);
        match self.units.iter_mut().find(|u| fold(&u.department) == key) {
            Some(before) => *before = entry,
            None => self.units.push(entry),
        }
    }
}

/// A unit with its share.
#[derive(Debug, Clone, PartialEq)]
pub struct Share {
    /// What is written down for it, its number filled in.
    pub entry: Entry,
    /// The names of its storeys from the lowest up.
    pub storeys: String,
    /// Its area inside its walls, in square meters.
    pub net: f64,
    /// Its area to the center lines of its walls.
    pub gross: f64,
    /// Its share out of the whole; 0 for what is common.
    pub part: u32,
}

/// The units of `snapshot` with their shares, and the whole these are out of.
#[must_use]
pub fn shares(snapshot: &Snapshot, land: &Land) -> (Vec<Share>, u32) {
    let units = targets::units(snapshot);
    of(snapshot, &units, land)
}

/// [`shares`] of `units` that are known already.
#[must_use]
pub fn of(snapshot: &Snapshot, units: &[Unit], land: &Land) -> (Vec<Share>, u32) {
    let storeys = |unit: &Unit| {
        let mut found = BTreeMap::new();
        for id in &unit.rooms {
            let storey = spatial::get(snapshot, *id)
                .and_then(|r| r.header.owner)
                .and_then(|owner| spatial::get(snapshot, owner));
            if let Some(storey) = storey {
                let level = spatial::level_of(snapshot, &storey)
                    .and_then(|l| types::meters(&l.values, types::level::ELEVATION))
                    .unwrap_or(0.0);
                let name = types::text(&storey.values, types::storey::NAME).unwrap_or_default();
                #[allow(clippy::cast_possible_truncation, reason = "whole millimeters")]
                found.insert((level * 1000.0).round() as i64, name.to_owned());
            }
        }
        found.into_values().collect::<Vec<_>>().join(", ")
    };
    let mut out: Vec<Share> = units
        .iter()
        .filter(|u| !u.name.is_empty())
        .map(|u| Share {
            entry: land.entry(&u.name),
            storeys: storeys(u),
            net: u.net,
            gross: u.gross,
            part: 0,
        })
        .collect();
    let own = out.iter_mut().filter(|s| !s.entry.common);
    for (k, share) in (1..).zip(own) {
        if share.entry.number.is_empty() {
            share.entry.number = k.to_string();
        }
    }
    let values: Vec<f64> = out
        .iter()
        .map(|s| {
            if s.entry.common {
                0.0
            } else {
                s.gross * s.entry.factor
            }
        })
        .collect();
    let whole = if land.whole == 0 {
        USUAL_WHOLE
    } else {
        land.whole
    };
    for (share, part) in out.iter_mut().zip(parts(&values, whole)) {
        share.part = part;
    }
    (out, whole)
}

/// Whole numbers in the ratio of `values` that add up to `whole`: what rounding down leaves goes
/// to the largest remainders. All are 0 when nothing has a value.
fn parts(values: &[f64], whole: u32) -> Vec<u32> {
    let sum: f64 = values.iter().sum();
    if sum <= 0.0 || !sum.is_finite() {
        return vec![0; values.len()];
    }
    let exact: Vec<f64> = values.iter().map(|v| v / sum * f64::from(whole)).collect();
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "from 0 to the whole"
    )]
    let mut out: Vec<u32> = exact.iter().map(|v| v.floor() as u32).collect();
    let mut order: Vec<usize> = (0..values.len()).filter(|i| values[*i] > 0.0).collect();
    order.sort_by(|a, b| exact[*b].fract().total_cmp(&exact[*a].fract()));
    let left = whole.saturating_sub(out.iter().sum());
    for (i, _) in order.iter().cycle().zip(0..left) {
        out[*i] += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shares_add_up_to_the_whole_and_common_parts_have_none() {
        assert_eq!(parts(&[100.0, 100.0, 100.0], 1000), [334, 333, 333]);
        assert_eq!(parts(&[120.0, 0.0, 80.0], 200), [120, 0, 80]);
        assert_eq!(parts(&[0.0, 0.0], 1000), [0, 0]);
        let uneven = [81.3, 97.4, 64.2, 120.9, 0.0, 33.3];
        assert_eq!(parts(&uneven, 2400).iter().sum::<u32>(), 2400);
        // A shop worth twice as much a square meter.
        assert_eq!(parts(&[50.0 * 2.0, 100.0], 100), [50, 50]);
    }

    #[test]
    fn a_unit_nobody_wrote_down_counts_once_and_what_is_shared_not_at_all() {
        let mut land = Land::default();
        assert!(land.entry("Ortak alanlar").common);
        assert!(!land.entry("Daire 1").common);
        land.keep(Entry {
            department: "Daire 1".to_owned(),
            factor: 1.2,
            ..Entry::default()
        });
        assert!((land.entry("daire 1").factor - 1.2).abs() < 1e-9);
        assert!(land.valid());
        land.units[0].factor = 0.0;
        assert!(!land.valid());
    }
}
