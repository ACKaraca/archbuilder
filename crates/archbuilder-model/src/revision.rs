//! Revisions of the drawing set: a number, date and description, and the revision clouds that
//! mark what changed. A sheet's title block lists the revisions that have a cloud on it.

use std::collections::BTreeSet;

use arc_base::ObjectId;
use arc_doc::{Snapshot, Value};

use crate::annotation::{self, Kind};
use crate::types::{self, REVISION, revision as f};
use crate::{crop, sheet, spatial};

/// One revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revision {
    /// The record.
    pub id: ObjectId,
    /// Its number or letter.
    pub number: String,
    /// Its date, `YYYY-MM-DD` or empty.
    pub date: String,
    /// What changed.
    pub description: String,
    /// Whether it has been issued, which locks it and its clouds.
    pub issued: bool,
}

/// The revision `id`.
#[must_use]
pub fn get(snapshot: &Snapshot, id: ObjectId) -> Option<Revision> {
    let object = spatial::get(snapshot, id)
        .filter(|_| spatial::type_of(snapshot, id).as_deref() == Some(REVISION))?;
    let text = |at| {
        types::text(&object.values, at)
            .unwrap_or_default()
            .to_owned()
    };
    Some(Revision {
        id,
        number: text(f::NUMBER),
        date: text(f::DATE),
        description: text(f::DESCRIPTION),
        issued: matches!(object.values.get(f::ISSUED), Some(Some(Value::Bool(true)))),
    })
}

/// Every revision, in the order they were made.
#[must_use]
pub fn all(snapshot: &Snapshot) -> Vec<Revision> {
    let mut out: Vec<Revision> = spatial::objects(snapshot, REVISION)
        .iter()
        .filter_map(|o| get(snapshot, o.id))
        .collect();
    out.sort_by_key(|r| r.id);
    out
}

/// The revision a cloud's text names.
#[must_use]
pub fn of_cloud(snapshot: &Snapshot, text: Option<&str>) -> Option<Revision> {
    get(snapshot, text?.parse().ok()?)
}

/// The revisions with a cloud in a view placed on `sheet`.
#[must_use]
pub fn on_sheet(snapshot: &Snapshot, sheet: ObjectId) -> Vec<Revision> {
    let mut ids = BTreeSet::new();
    for placed in sheet::viewports(snapshot, sheet) {
        for view in crop::family(snapshot, placed.viewport.view) {
            ids.extend(
                annotation::of_view(snapshot, view)
                    .iter()
                    .filter(|e| e.annotation.kind == Kind::RevisionCloud)
                    .filter_map(|e| of_cloud(snapshot, e.annotation.text.as_deref()))
                    .map(|r| r.id),
            );
        }
    }
    ids.into_iter().filter_map(|id| get(snapshot, id)).collect()
}
