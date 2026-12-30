//! Design options: an option set holds alternatives of one part of the design, one of them
//! primary. An element belongs to the main model or to one option. The model shows one option of
//! each set; elements of the others are left out of [`spatial::objects`], so drawing, joins,
//! rooms, quantities and exports all follow the shown alternative.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot, Value, WorkingSet};

use crate::spatial;
use crate::types::{MASS, OPTION, OPTION_SET, PARAMETER_HOSTS, design_option as field, option_set};

/// The name of the element field.
pub const FIELD: &str = "option";

/// The named setting of a view with the options it shows in place of those the model shows.
pub const VIEW_KEY: &str = "options";

/// The snapshots kept with other options shown.
const SEEN: usize = 6;
type Seen = (Snapshot, Vec<ObjectId>, Snapshot);
static SEEN_BY: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

fn reference(values: &[Option<Value>], at: usize) -> Option<ObjectId> {
    match values.get(at) {
        Some(Some(Value::Reference(id))) => Some(*id),
        _ => None,
    }
}

fn flag(values: &[Option<Value>], at: usize) -> bool {
    matches!(values.get(at), Some(Some(Value::Bool(true))))
}

/// The option sets, in identifier order.
#[must_use]
pub fn sets(snapshot: &Snapshot) -> Vec<Arc<Object>> {
    spatial::objects_raw(snapshot, OPTION_SET)
}

/// The options of `set`, in identifier order.
#[must_use]
pub fn of_set(snapshot: &Snapshot, set: ObjectId) -> Vec<Arc<Object>> {
    spatial::objects_raw(snapshot, OPTION)
        .into_iter()
        .filter(|o| reference(&o.values, field::SET) == Some(set))
        .collect()
}

/// The set of `option`.
#[must_use]
pub fn set_of(option: &Object) -> Option<ObjectId> {
    reference(&option.values, field::SET)
}

/// Whether `option` is the primary one of its set.
#[must_use]
pub fn is_primary(option: &Object) -> bool {
    flag(&option.values, field::PRIMARY)
}

/// The option the model shows for `set`: the one chosen, else the primary one.
#[must_use]
pub fn shown(snapshot: &Snapshot, set: &Object) -> Option<ObjectId> {
    let options = of_set(snapshot, set.id);
    reference(&set.values, option_set::SHOWN)
        .filter(|c| options.iter().any(|o| o.id == *c))
        .or_else(|| options.iter().find(|o| is_primary(o)).map(|o| o.id))
}

/// The option new elements go into; `None` is the main model.
#[must_use]
pub fn editing(snapshot: &Snapshot) -> Option<ObjectId> {
    spatial::objects_raw(snapshot, OPTION)
        .iter()
        .find(|o| flag(&o.values, field::EDITING))
        .map(|o| o.id)
}

/// The types whose elements belong to an option.
pub fn hosts() -> impl Iterator<Item = &'static str> {
    PARAMETER_HOSTS.into_iter().chain([MASS])
}

/// The field position of the option of elements of type `key`.
#[must_use]
pub fn slot(snapshot: &Snapshot, key: &str) -> Option<usize> {
    hosts()
        .any(|k| k == key)
        .then(|| crate::phase::field_at(snapshot, key, FIELD))
        .flatten()
}

/// The option `object` names itself.
#[must_use]
pub fn own(snapshot: &Snapshot, object: &Object) -> Option<ObjectId> {
    let at = slot(snapshot, &spatial::type_of(snapshot, object.id)?)?;
    reference(&object.values, at)
}

/// The options the model shows.
#[must_use]
pub fn visible(snapshot: &Snapshot) -> BTreeSet<ObjectId> {
    sets(snapshot)
        .iter()
        .filter_map(|s| shown(snapshot, s))
        .collect()
}

/// Whether `object`, or the element it is part of, belongs to an option that is not in `visible`.
#[must_use]
pub fn hidden(snapshot: &Snapshot, object: &Object, visible: &BTreeSet<ObjectId>) -> bool {
    let away = |o: &Object| own(snapshot, o).is_some_and(|id| !visible.contains(&id));
    away(object)
        || object
            .header
            .owner
            .and_then(|id| spatial::get(snapshot, id))
            .is_some_and(|owner| away(&owner))
}

/// Every element the model does not show because of its option.
#[must_use]
pub fn hidden_elements(snapshot: &Snapshot) -> BTreeSet<ObjectId> {
    if spatial::objects_raw(snapshot, OPTION).is_empty() {
        return BTreeSet::new();
    }
    let visible = visible(snapshot);
    hosts()
        .flat_map(|k| spatial::objects_raw(snapshot, k))
        .filter(|o| hidden(snapshot, o, &visible))
        .map(|o| o.id)
        .collect()
}

/// The options the view `view` chooses for itself, one of a set at most; the other sets follow the
/// model.
#[must_use]
pub fn of_view(snapshot: &Snapshot, view: ObjectId) -> Vec<ObjectId> {
    let Some(text) = crate::view_settings::of_view(snapshot, view, VIEW_KEY) else {
        return Vec::new();
    };
    let mut found: Vec<ObjectId> = text
        .split(',')
        .filter_map(|id| id.parse().ok())
        .filter(|id| spatial::type_of(snapshot, *id).as_deref() == Some(OPTION))
        .collect();
    found.sort_unstable();
    found.dedup();
    found
}

/// The model as `view` sees it, when the view shows other options or another phase than the model:
/// a copy that lives beside the document. `None` when both show the same.
#[must_use]
pub fn seen_by(snapshot: &Snapshot, view: ObjectId) -> Option<Snapshot> {
    let chosen = by_options(snapshot, view);
    crate::phase::seen_at(chosen.as_ref().unwrap_or(snapshot), view).or(chosen)
}

/// Which copy of [`seen_by`] `snapshot` is, other than 0; 0 for the model itself. Results that are
/// kept by storey or room are kept under it, so that a view of another phase or option and the
/// model do not take each other's away.
pub(crate) fn copy_key(snapshot: &Snapshot) -> u64 {
    let phase = crate::phase::copy_key(snapshot);
    if phase != 0 {
        return phase;
    }
    let Ok(kept) = SEEN_BY.lock() else {
        return 0;
    };
    kept.iter()
        .find(|(_, _, seen)| seen.ptr_eq(snapshot))
        .map_or(0, |(_, ids, _)| {
            use std::hash::{Hash as _, Hasher as _};
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            ids.hash(&mut hash);
            hash.finish() | 1
        })
}

/// The copy that shows the options `view` chooses, with the revision after the model.
fn by_options(snapshot: &Snapshot, view: ObjectId) -> Option<Snapshot> {
    let mut chosen = of_view(snapshot, view);
    if chosen.is_empty() {
        return None;
    }
    let visible = visible(snapshot);
    chosen.retain(|id| !visible.contains(id));
    if chosen.is_empty() {
        return None;
    }
    if let Ok(kept) = SEEN_BY.lock()
        && let Some((_, _, seen)) = kept
            .iter()
            .find(|(of, ids, _)| of.ptr_eq(snapshot) && *ids == chosen)
    {
        return Some(seen.clone());
    }
    let mut work = WorkingSet::new(snapshot);
    for id in &chosen {
        let set = set_of(spatial::get(snapshot, *id)?.as_ref())?;
        let handle = snapshot.resolve(set).ok()?;
        let mut values = snapshot.get(handle).ok()?.values.clone();
        *values.get_mut(option_set::SHOWN)? = Some(Value::Reference(*id));
        work.replace_values(handle, values).ok()?;
    }
    let seen = work.current().clone();
    if let Ok(mut kept) = SEEN_BY.lock() {
        if kept.len() >= SEEN {
            kept.remove(0);
        }
        kept.push((snapshot.clone(), chosen, seen.clone()));
    }
    Some(seen)
}
