//! The crop of a plan view and the views made from a part of another one.
//!
//! A plan view may carry a crop: only what lies inside it is drawn. It is a rectangle, or the polygon
//! of the view setting [`OUTLINE_SETTING`] with that rectangle around it. A **callout** is a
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
/// The key of the view setting with the corners of a crop that is a polygon: `x,y` pairs joined by
/// `;`. It counts only while the crop rectangle is the box around it.
pub const OUTLINE_SETTING: &str = "crop.outline";
/// The most corners of a crop.
pub const MAX_CORNERS: usize = 64;

/// A crop in plan coordinates, in meters: a rectangle, or a polygon with the box around it.
#[derive(Debug, Clone, PartialEq)]
pub struct Crop {
    /// The lower left corner.
    pub min: [f64; 2],
    /// The upper right corner.
    pub max: [f64; 2],
    /// The corners of a crop that is a polygon; empty for a rectangle.
    pub outline: Vec<[f64; 2]>,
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
        (max[0] - min[0] >= MIN_SIDE && max[1] - min[1] >= MIN_SIDE).then_some(Self {
            min,
            max,
            outline: Vec::new(),
        })
    }

    /// The crop with the corners `points`, to the micrometer; `None` for fewer than three corners
    /// or more than [`MAX_CORNERS`], edges that cross, or a box [`Crop::new`] refuses.
    #[must_use]
    pub fn polygon(points: &[[f64; 2]]) -> Option<Self> {
        let outline: Vec<[f64; 2]> = points
            .iter()
            .map(|p| p.map(|v| (v * 1.0e6).round() / 1.0e6))
            .collect();
        if !(3..=MAX_CORNERS).contains(&outline.len()) || !crate::wall::simple(&outline) {
            return None;
        }
        let edge = |by: fn(f64, f64) -> f64, start: f64| {
            [0, 1].map(|k| outline.iter().map(|p| p[k]).fold(start, by))
        };
        let bounds = Self::new(
            edge(f64::min, f64::INFINITY),
            edge(f64::max, f64::NEG_INFINITY),
        )?;
        let crop = Self { outline, ..bounds };
        crop.region().is_some().then_some(crop)
    }

    /// Its corners, in order.
    #[must_use]
    pub fn corners(&self) -> Vec<[f64; 2]> {
        if self.outline.is_empty() {
            let (a, b) = (self.min, self.max);
            vec![a, [b[0], a[1]], b, [a[0], b[1]]]
        } else {
            self.outline.clone()
        }
    }

    /// The value of [`OUTLINE_SETTING`]; `None` for a rectangle.
    #[must_use]
    pub fn outline_text(&self) -> Option<String> {
        let pairs: Vec<String> = self
            .outline
            .iter()
            .map(|p| format!("{},{}", p[0], p[1]))
            .collect();
        (!pairs.is_empty()).then(|| pairs.join(";"))
    }

    /// Whether `p` lies in the crop.
    #[must_use]
    pub fn contains(&self, p: [f64; 2]) -> bool {
        (self.min[0]..=self.max[0]).contains(&p[0])
            && (self.min[1]..=self.max[1]).contains(&p[1])
            && (self.outline.is_empty() || crate::floor::inside(&self.outline, p))
    }

    /// The crop as a region.
    #[must_use]
    pub fn region(&self) -> Option<Region> {
        if !self.outline.is_empty() {
            return crate::floor::Boundary::polygons(vec![self.outline.clone()])
                .region()
                .ok();
        }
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
    let Some(Some(Value::Record(r))) = values.get(f::CROP) else {
        return None;
    };
    let rectangle = Crop::read(r)?;
    let near = |a: [f64; 2], b: [f64; 2]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1.0e-6);
    let outline = crate::view_settings::get(values, f::SETTINGS, OUTLINE_SETTING)
        .and_then(outline_of)
        .filter(|o| near(o.min, rectangle.min) && near(o.max, rectangle.max));
    Some(outline.unwrap_or(rectangle))
}

/// The crop the text of [`OUTLINE_SETTING`] gives.
fn outline_of(text: &str) -> Option<Crop> {
    let points = text
        .split(';')
        .take(MAX_CORNERS + 1)
        .map(|pair| {
            let (x, y) = pair.split_once(',')?;
            Some([x.parse().ok()?, y.parse().ok()?])
        })
        .collect::<Option<Vec<[f64; 2]>>>()?;
    Crop::polygon(&points)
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
    // Its crop is its own, and so is the outline of it.
    let outline = crate::view_settings::get(&view.values, f::SETTINGS, OUTLINE_SETTING);
    let settings = crate::view_settings::with(&values, f::SETTINGS, OUTLINE_SETTING, outline);
    if let Some(slot) = values.get_mut(f::SETTINGS) {
        *slot = settings;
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
