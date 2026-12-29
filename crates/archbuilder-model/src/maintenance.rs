//! The upkeep of the equipment: the serial number, the days of installation and of the last
//! service, the end of the warranty and how often a component wants a service. Kept with the
//! component; when the next service is due follows from it.

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};
use serde::{Deserialize, Serialize};

use crate::family::loaded::Component;
use crate::programme::{date_of, day_of, text_of};
use crate::types::{self, COMPONENT, component};
use crate::{room, spatial};

/// The longest text a component keeps.
pub const MAX_BYTES: u64 = 2048;
/// The longest serial number and note, in bytes.
pub const MAX_TEXT: usize = 512;
/// The most months between two services.
pub const MAX_MONTHS: u32 = 600;

/// What is known of the upkeep of a component; dates as `2026-12-31`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Upkeep {
    /// The serial number.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub serial: String,
    /// The day it was installed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installed: Option<String>,
    /// The last day of the warranty.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warranty: Option<String>,
    /// The months between two services; none when it wants none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub months: Option<u32>,
    /// The day of the last service.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<String>,
    /// What to know when serving it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
}

impl Upkeep {
    /// What the component `object` keeps; nothing known without it.
    #[must_use]
    pub fn of(object: &Object) -> Self {
        types::text(&object.values, component::UPKEEP)
            .and_then(|t| serde_json::from_str(t).ok())
            .unwrap_or_default()
    }

    /// The text a component keeps; `None` when nothing is known.
    #[must_use]
    pub fn to_text(&self) -> Option<String> {
        (*self != Self::default())
            .then(|| serde_json::to_string(self).ok())
            .flatten()
    }

    /// Whether every date is one and nothing is too long.
    #[must_use]
    pub fn sound(&self) -> bool {
        [&self.installed, &self.warranty, &self.last]
            .into_iter()
            .flatten()
            .all(|d| day_of(d).is_some())
            && self.serial.len() <= MAX_TEXT
            && self.note.len() <= MAX_TEXT
            && self.months.is_none_or(|m| (1..=MAX_MONTHS).contains(&m))
    }

    /// The day of the next service, counted from 1970: so many months after the last one, or
    /// after the installation.
    #[must_use]
    pub fn next(&self) -> Option<i64> {
        let from = day_of(self.last.as_ref().or(self.installed.as_ref())?)?;
        let (year, month, day) = date_of(from);
        let months = year * 12 + month - 1 + i64::from(self.months?);
        let (year, month) = (months.div_euclid(12), months.rem_euclid(12) + 1);
        // The 31st of a shorter month is its last day.
        (day - 3..=day)
            .rev()
            .find_map(|d| day_of(&format!("{year:04}-{month:02}-{d:02}")))
    }

    /// The day of the next service as a text.
    #[must_use]
    pub fn next_text(&self) -> Option<String> {
        self.next().map(text_of)
    }
}

/// A component with its place and its upkeep.
#[derive(Debug, Clone, PartialEq)]
pub struct Served {
    /// The component.
    pub id: ObjectId,
    /// Its mark.
    pub mark: String,
    /// The name of its type.
    pub kind: String,
    /// The storey it stands on.
    pub storey: Option<ObjectId>,
    /// The number and name of the room it stands in.
    pub room: Option<String>,
    /// Its upkeep.
    pub upkeep: Upkeep,
}

/// The names of a family type and of its family, as `Desk 1600x0800`.
pub(crate) fn full_type(snapshot: &Snapshot, id: ObjectId) -> Option<String> {
    let of_type = spatial::get(snapshot, id)?;
    let name = types::text(&of_type.values, types::family_type::NAME)?;
    let family = match of_type.values.get(types::family_type::FAMILY) {
        Some(Some(arc_doc::Value::Reference(family))) => spatial::get(snapshot, *family),
        _ => None,
    };
    let family =
        family.and_then(|f| types::text(&f.values, types::family::NAME).map(str::to_owned));
    Some(match family {
        Some(family) if family != name => format!("{family} {name}"),
        _ => name.to_owned(),
    })
}

/// The components of `only`, or all whose upkeep is known; those with the next service first.
#[must_use]
pub fn served(snapshot: &Snapshot, only: Option<&[ObjectId]>) -> Vec<Served> {
    let mut rooms = std::collections::BTreeMap::new();
    let mut out: Vec<Served> = spatial::objects(snapshot, COMPONENT)
        .iter()
        .filter(|o| only.is_none_or(|ids| ids.contains(&o.id)))
        .filter_map(|o| {
            let upkeep = Upkeep::of(o);
            if only.is_none() && upkeep == Upkeep::default() {
                return None;
            }
            let at = Component::of(o)?;
            let room = at.storey.and_then(|storey| {
                rooms
                    .entry(storey)
                    .or_insert_with(|| room::of_storey(snapshot, storey))
                    .iter()
                    .find(|r| holds(r, at.origin))
                    .map(|r| crate::targets::room_name(snapshot, r.id))
            });
            Some(Served {
                id: o.id,
                mark: types::text(&o.values, component::NAME)
                    .unwrap_or_default()
                    .to_owned(),
                kind: match o.values.get(component::FAMILY_TYPE) {
                    Some(Some(arc_doc::Value::Reference(id))) => full_type(snapshot, *id),
                    _ => None,
                }
                .unwrap_or_default(),
                storey: at.storey,
                room,
                upkeep,
            })
        })
        .collect();
    out.sort_by_cached_key(|s| {
        let next = s.upkeep.next();
        (next.is_none(), next, s.mark.clone(), s.id)
    });
    out
}

/// Whether the point `at` of the plan is in the room.
#[must_use]
pub fn holds(entry: &room::Entry, at: [f64; 2]) -> bool {
    use crate::wall::inside_outline;
    entry.area().is_some()
        && inside_outline(&entry.footprint.polygon, at)
        && !entry.footprint.holes.iter().any(|h| inside_outline(h, at))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_service_is_months_after_the_last_one() {
        let mut upkeep = Upkeep {
            installed: Some("2026-08-31".to_owned()),
            months: Some(6),
            ..Upkeep::default()
        };
        assert_eq!(upkeep.next_text().as_deref(), Some("2027-02-28"));
        upkeep.last = Some("2027-03-01".to_owned());
        assert_eq!(upkeep.next_text().as_deref(), Some("2027-09-01"));
        assert!(upkeep.sound());
        upkeep.warranty = Some("2027-02-30".to_owned());
        assert!(!upkeep.sound());
        upkeep.months = None;
        assert_eq!(upkeep.next(), None);
        assert_eq!(Upkeep::default().to_text(), None);
    }
}
