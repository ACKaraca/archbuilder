//! The crop of a plan view and the views made from a part of another one.
//!
//! A plan view may carry a crop rectangle: only what lies inside it is drawn. A **callout** is a
//! plan view with a `parent` and its own crop and scale; the parent shows its rectangle. A
//! **dependent view** is a plan view with a `parent` that takes every setting from it and shows
//! its annotations, through a crop of its own.

use std::borrow::Cow;
use std::sync::Arc;

use arc_base::math::Point2;
use arc_base::{ObjectId, Tolerance};
use arc_doc::{Object, Snapshot, Value};
use arc_geom::Region;

use crate::spatial;
use crate::types::{self, PLAN_VIEW, plan_view as f};

/// The smallest side of a crop rectangle, in meters.
pub const MIN_SIDE: f64 = 0.1;

/// A crop rectangle in plan coordinates, in meters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Crop {
    /// The lower left corner.
    pub min: [f64; 2],
    /// The upper right corner.
    pub max: [f64; 2],
}

impl Crop {
    /// The rectangle with the opposite corners `a` and `b`; `None` when a coordinate is out of
    /// range or a side is shorter than [`MIN_SIDE`].
    #[must_use]
    pub fn new(a: [f64; 2], b: [f64; 2]) -> Option<Self> {
        let (lo, hi) = types::COORDINATE_RANGE;
        if ![a, b].iter().flatten().all(|v| (lo..=hi).contains(v)) {
            return None;
        }
        let min = [a[0].min(b[0]), a[1].min(b[1])];
        let max = [a[0].max(b[0]), a[1].max(b[1])];
        (max[0] - min[0] >= MIN_SIDE && max[1] - min[1] >= MIN_SIDE).then_some(Self { min, max })
    }

    /// Whether `p` lies in the rectangle.
    #[must_use]
    pub fn contains(&self, p: [f64; 2]) -> bool {
        (self.min[0]..=self.max[0]).contains(&p[0]) && (self.min[1]..=self.max[1]).contains(&p[1])
    }

    /// The rectangle as a region.
    #[must_use]
    pub fn region(&self) -> Option<Region> {
        arc_view::crop_rectangle(
            Point2::new(self.min[0], self.min[1]),
            Point2::new(self.max[0], self.max[1]),
            &Tolerance::DEFAULT,
        )
        .ok()
    }

    /// The four lengths of a record value.
    fn lengths(&self) -> Vec<Option<Value>> {
        [self.min[0], self.min[1], self.max[0], self.max[1]]
            .into_iter()
            .map(|v| Some(types::length(v)))
            .collect()
    }

    /// The value of a crop field.
    #[must_use]
    pub fn value(&self) -> Value {
        Value::Record(self.lengths())
    }

    fn read(record: &[Option<Value>]) -> Option<Self> {
        let at = |k| types::meters(record, k);
        Self::new([at(0)?, at(1)?], [at(2)?, at(3)?])
    }
}

/// The crop of the plan view record `values`, when it has one.
#[must_use]
pub fn of(values: &[Option<Value>]) -> Option<Crop> {
    match values.get(f::CROP) {
        Some(Some(Value::Record(r))) => Crop::read(r),
        _ => None,
    }
}

/// The plan view that `view` was made from, when it still exists.
#[must_use]
pub fn parent(snapshot: &Snapshot, view: &Object) -> Option<Arc<Object>> {
    let Some(Some(Value::Reference(id))) = view.values.get(f::PARENT) else {
        return None;
    };
    (spatial::type_of(snapshot, view.id).as_deref() == Some(PLAN_VIEW) && *id != view.id)
        .then(|| spatial::get(snapshot, *id))
        .flatten()
}

/// Whether the plan view record `values` follows its parent.
#[must_use]
pub fn is_dependent(values: &[Option<Value>]) -> bool {
    matches!(values.get(f::DEPENDENT), Some(Some(Value::Bool(true))))
}

/// Whether `view` is a drafting view: a sheet of detail items and annotations without the model.
#[must_use]
pub fn is_drafting(snapshot: &Snapshot, view: ObjectId) -> bool {
    spatial::get(snapshot, view).is_some_and(|v| {
        spatial::type_of(snapshot, view).as_deref() == Some(PLAN_VIEW)
            && matches!(v.values.get(f::DRAFTING), Some(Some(Value::Bool(true))))
    })
}

/// `view` with the settings it shows: its own, or for a dependent view those of its parent with
/// its own name and crop.
#[must_use]
pub fn effective<'a>(snapshot: &Snapshot, view: &'a Object) -> Cow<'a, Object> {
    if spatial::type_of(snapshot, view.id).as_deref() != Some(PLAN_VIEW)
        || !is_dependent(&view.values)
    {
        return Cow::Borrowed(view);
    }
    let Some(parent) = parent(snapshot, view) else {
        return Cow::Borrowed(view);
    };
    let own = [f::NAME, f::CROP, f::PARENT, f::DEPENDENT];
    let mut values = parent.values.clone();
    let len = values.len().max(view.values.len());
    values.resize(len, None);
    for at in own {
        if let Some(slot) = values.get_mut(at) {
            *slot = view.values.get(at).cloned().flatten();
        }
    }
    let mut out = view.clone();
    out.values = values;
    Cow::Owned(out)
}

/// The views made from the plan view `of`: its dependent views, or its callouts.
#[must_use]
pub fn children(snapshot: &Snapshot, of: ObjectId, dependent: bool) -> Vec<Arc<Object>> {
    spatial::objects(snapshot, PLAN_VIEW)
        .into_iter()
        .filter(|v| {
            matches!(v.values.get(f::PARENT), Some(Some(Value::Reference(p))) if *p == of)
                && v.id != of
                && is_dependent(&v.values) == dependent
        })
        .collect()
}

/// The view and the views that share their annotations with it: the primary view and its
/// dependents.
#[must_use]
pub fn family(snapshot: &Snapshot, view: ObjectId) -> Vec<ObjectId> {
    let primary = spatial::get(snapshot, view)
        .filter(|v| is_dependent(&v.values))
        .and_then(|v| parent(snapshot, &v))
        .map_or(view, |p| p.id);
    std::iter::once(primary)
        .chain(children(snapshot, primary, true).iter().map(|v| v.id))
        .collect()
}
