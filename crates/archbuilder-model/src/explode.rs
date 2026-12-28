//! The elements of an exploded 3D view: how far each is drawn from its place.
//!
//! The storeys move apart, the ceilings and roofs lift off them ([`Explode`], part of the
//! [`crate::view_look::Look`]), and a view moves single elements by hand. Nothing of it changes
//! the model. What a view moves by hand is in its named settings ([`crate::view_settings`]):
//! `display.moved.<n>` is `dx,dy,dz;` and the identifiers of the elements moved so, separated by
//! spaces.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot, Value};

use crate::types::{
    CEILING, DORMER, ELEMENTS, LEVEL, ROOF, ROOF_EDGE, ROOF_EXTRUSION, STOREY, model_view,
};
use crate::{spatial, types, view_settings};

/// The key of the settings of what is moved by hand, before their number.
pub const MOVED: &str = "display.moved.";
/// The most elements one view moves by hand.
pub const MAX_MOVED: usize = GROUP * GROUPS;
/// The farthest an element is moved along one axis, in meters.
pub const MAX_MOVE: f64 = 1000.0;
/// The largest distance between storeys, in meters.
pub const MAX_GAP: f64 = 50.0;

/// The most elements of one setting; their identifiers fit in its value.
const GROUP: usize = 100;
/// The most settings, which leaves room for the other settings of the view.
const GROUPS: usize = 32;

/// How far a 3D view takes the building apart, in meters.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Explode {
    /// The gap opened between a storey and the next.
    pub storeys: f64,
    /// How far ceilings and roofs lift off their storey.
    pub tops: f64,
}

impl Explode {
    /// Whether both distances are in range.
    #[must_use]
    pub fn valid(self) -> bool {
        [self.storeys, self.tops]
            .iter()
            .all(|v| (0.0..=MAX_GAP).contains(v))
    }

    /// Whether it moves something.
    #[must_use]
    pub fn on(self) -> bool {
        self.storeys > 0.0 || self.tops > 0.0
    }
}

fn numbers<const N: usize>(text: &str) -> Option<[f64; N]> {
    let mut out = [0.0; N];
    let mut parts = text.split(',');
    for slot in &mut out {
        *slot = parts
            .next()?
            .trim()
            .parse()
            .ok()
            .filter(|v: &f64| v.is_finite())?;
    }
    parts.next().is_none().then_some(out)
}

/// The distances written as `storeys,tops`.
#[must_use]
pub fn parse(text: &str) -> Option<Explode> {
    let [storeys, tops] = numbers(text)?;
    Some(Explode { storeys, tops }).filter(|e| e.valid())
}

/// What the view record with `values` moves by hand.
#[must_use]
pub fn moved(values: &[Option<Value>]) -> BTreeMap<ObjectId, [f64; 3]> {
    view_settings::all(values, model_view::SETTINGS)
        .filter(|(key, _)| key.starts_with(MOVED))
        .filter_map(|(_, value)| {
            let (by, ids) = value.split_once(';')?;
            let by = numbers::<3>(by).filter(|v| v.iter().all(|c| c.abs() <= MAX_MOVE))?;
            Some(
                ids.split_whitespace()
                    .filter_map(move |id| Some((id.parse().ok()?, by))),
            )
        })
        .flatten()
        .collect()
}

/// The settings of the view record with `values` when it moves `moved` by hand; `None` in the
/// outer option for more than a view can hold.
#[must_use]
pub fn with_moved(
    values: &[Option<Value>],
    moved: &BTreeMap<ObjectId, [f64; 3]>,
) -> Option<Option<Value>> {
    let at = model_view::SETTINGS;
    let mut same: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (id, [x, y, z]) in moved {
        same.entry(format!("{x},{y},{z}"))
            .or_default()
            .push(id.to_string());
    }
    let groups: Vec<String> = same
        .iter()
        .flat_map(|(by, ids)| {
            ids.chunks(GROUP)
                .map(move |ids| format!("{by};{}", ids.join(" ")))
        })
        .collect();
    if groups.len() > GROUPS {
        return None;
    }
    let mut out = vec![None; at + 1];
    if let (Some(slot), Some(old)) = (out.get_mut(at), values.get(at)) {
        slot.clone_from(old);
    }
    let old: Vec<String> = view_settings::all(values, at)
        .map(|(key, _)| key.to_owned())
        .filter(|key| key.starts_with(MOVED))
        .collect();
    let new = groups
        .iter()
        .enumerate()
        .map(|(n, text)| (format!("{MOVED}{n}"), Some(text.as_str())));
    for (key, value) in old.into_iter().map(|key| (key, None)).chain(new) {
        let next = view_settings::with(&out, at, &key, value);
        if let Some(slot) = out.get_mut(at) {
            *slot = next;
        }
    }
    let field = out.pop().flatten();
    (view_settings::all(std::slice::from_ref(&field), 0).count() < view_settings::MAX_SETTINGS)
        .then_some(field)
}

/// How far each element of `snapshot`, and each level of a storey, is drawn from its place in a
/// view that takes the building apart by `explode`; `view` is its record. What stays is left out.
///
/// The lowest storey that is not below the ground stays; those under it move down. What belongs to
/// a storey, a wall or a roof moves with it, so a terrain and what stands on no storey stay.
#[must_use]
pub fn offsets(
    snapshot: &Snapshot,
    view: Option<&Object>,
    explode: Explode,
) -> BTreeMap<ObjectId, [f64; 3]> {
    let moved = view.map(|v| moved(&v.values)).unwrap_or_default();
    let mut out = BTreeMap::new();
    if !explode.on() && moved.is_empty() {
        return out;
    }
    let mut lifts: BTreeMap<ObjectId, f64> = BTreeMap::new();
    for building in spatial::buildings(snapshot) {
        let storeys = spatial::storeys(snapshot, building.id);
        let ground = storeys
            .iter()
            .position(|s| s.elevation() > -types::HEIGHT_RANGE.0)
            .unwrap_or(0);
        for (n, storey) in storeys.iter().enumerate() {
            #[allow(clippy::cast_precision_loss, reason = "a count of storeys")]
            let lift = (n as f64 - ground as f64) * explode.storeys;
            lifts.insert(storey.storey.id, lift);
            if let Some(level) = &storey.level {
                out.insert(level.id, [0.0, 0.0, lift]);
            }
        }
    }
    for key in ELEMENTS {
        for object in spatial::objects(snapshot, key) {
            out.insert(
                object.id,
                offset(snapshot, &object, &lifts, &moved, explode.tops),
            );
        }
    }
    out.retain(|_, by| by.iter().any(|v| *v != 0.0));
    out
}

fn offset(
    snapshot: &Snapshot,
    object: &Object,
    lifts: &BTreeMap<ObjectId, f64>,
    moved: &BTreeMap<ObjectId, [f64; 3]>,
    tops: f64,
) -> [f64; 3] {
    let (mut by, mut lift, mut top) = (None, 0.0, 0.0);
    let mut at = object.id;
    // An insert in a dormer of a roof of a storey is the longest chain.
    for _ in 0..6 {
        by = by.or_else(|| moved.get(&at).copied());
        match spatial::type_of(snapshot, at).as_deref() {
            Some(STOREY) => {
                lift = lifts.get(&at).copied().unwrap_or(0.0);
                break;
            }
            Some(CEILING | ROOF | ROOF_EXTRUSION | ROOF_EDGE | DORMER) => top = tops,
            Some(LEVEL) | None => break,
            Some(_) => {}
        }
        let Some(owner) = spatial::get(snapshot, at).and_then(|o| o.header.owner) else {
            break;
        };
        at = owner;
    }
    let [x, y, z] = by.unwrap_or_default();
    [x, y, z + lift + top]
}

#[cfg(test)]
mod tests {
    use super::*;
    use arc_base::id::Identifier as _;

    #[test]
    fn what_is_moved_by_hand_reads_back() {
        let id = |n: u128| ObjectId::from_u128(n);
        let all: BTreeMap<_, _> = (1..=250)
            .map(|n| {
                (
                    id(n),
                    if n > 240 {
                        [0.0, -1.5, 2.0]
                    } else {
                        [3.0, 0.0, 0.0]
                    },
                )
            })
            .collect();
        let field = with_moved(&[], &all).flatten();
        assert_eq!(
            view_settings::all(std::slice::from_ref(&field), 0).count(),
            4
        );
        let mut values = vec![None; model_view::SETTINGS];
        values.push(field);
        assert_eq!(moved(&values), all);
        assert_eq!(with_moved(&values, &BTreeMap::new()), Some(None));
        let apart: BTreeMap<_, _> = (1..=40).map(|n| (id(n), [n as f64, 0.0, 0.0])).collect();
        assert_eq!(with_moved(&values, &apart), None, "more than fits");
    }

    #[test]
    fn distances_out_of_range_are_not_read() {
        assert_eq!(
            parse("3,1.5"),
            Some(Explode {
                storeys: 3.0,
                tops: 1.5
            })
        );
        for bad in ["", "3", "-1,0", "3,51", "3,1,1", "NaN,0"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }
}
