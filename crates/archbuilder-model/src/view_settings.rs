//! Named settings of a view: the optional `settings` field of `archbuilder.plan_view` and
//! `archbuilder.model_view`.
//!
//! A feature that needs one more choice per view (which phase it shows, which design option, which
//! colour scheme) stores it here under its own key instead of appending a field to the view
//! records. Keys are lower-case words joined by dots and owned by the feature (`phase`,
//! `option.kitchen`); values are text, an object identifier written as text included. Nothing
//! here is a tracked reference: a feature that stores an identifier must treat one that no longer
//! resolves as not set. A key that is not set takes the feature's default, so files written before
//! the field open unchanged, and duplicating or renaming a view keeps its settings.
//!
//! Read with [`get`] (or [`of_view`]); write the whole field with [`with`] through a command, or
//! use `archbuilder.view.set_setting`.

use arc_base::ObjectId;
use arc_doc::{Snapshot, Value};

use crate::spatial;
use crate::types::{MODEL_VIEW, PLAN_VIEW, model_view, plan_view};

/// The most settings of one view.
pub const MAX_SETTINGS: usize = 64;
/// The longest key, in bytes.
pub const MAX_KEY: usize = 64;
/// The longest value, in bytes.
pub const MAX_VALUE: usize = 4096;
/// The name of the field in both view records.
pub const FIELD: &str = "settings";

/// The position of the field in the record of a view of type `type_key`.
#[must_use]
pub fn slot(type_key: &str) -> Option<usize> {
    match type_key {
        PLAN_VIEW => Some(plan_view::SETTINGS),
        MODEL_VIEW => Some(model_view::SETTINGS),
        _ => None,
    }
}

/// The key and value of one stored entry.
fn entry(item: &Value) -> Option<(&str, &str)> {
    match item {
        Value::Record(r) => match (r.first(), r.get(1)) {
            (Some(Some(Value::String(k))), Some(Some(Value::String(v)))) => Some((k, v)),
            _ => None,
        },
        _ => None,
    }
}

/// Every setting of the field value `values[at]`, in stored order.
pub fn all(values: &[Option<Value>], at: usize) -> impl Iterator<Item = (&str, &str)> {
    let items = match values.get(at) {
        Some(Some(Value::List(items))) => items.as_slice(),
        _ => &[],
    };
    items.iter().take(MAX_SETTINGS).filter_map(entry)
}

/// The value of `key`, when it is set.
#[must_use]
pub fn get<'a>(values: &'a [Option<Value>], at: usize, key: &str) -> Option<&'a str> {
    all(values, at).find(|(k, _)| *k == key).map(|(_, v)| v)
}

/// The value of `key` in the view record `view`, when `view` is a view that sets it.
#[must_use]
pub fn of_view(snapshot: &Snapshot, view: ObjectId, key: &str) -> Option<String> {
    let at = slot(spatial::type_of(snapshot, view)?.as_str())?;
    let object = spatial::get(snapshot, view)?;
    get(&object.values, at, key).map(str::to_owned)
}

/// The field value with `key` set to `value`, or unset for `None`; `None` when nothing is left.
/// The caller checks the lengths and the count (the record's bounds refuse what is too long).
#[must_use]
pub fn with(values: &[Option<Value>], at: usize, key: &str, value: Option<&str>) -> Option<Value> {
    let mut list: Vec<(String, String)> = all(values, at)
        .filter(|(k, _)| *k != key)
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
    if let Some(value) = value {
        list.push((key.to_owned(), value.to_owned()));
        list.sort();
    }
    (!list.is_empty()).then(|| {
        Value::List(
            list.into_iter()
                .map(|(k, v)| {
                    Value::Record(vec![Some(Value::String(k)), Some(Value::String(v))])
                })
                .collect(),
        )
    })
}
