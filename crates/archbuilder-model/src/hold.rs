//! What a dimension keeps: its lengths when it is locked, or equal distances between its points.
//! The elements it measures follow a move ([`moves`]); where that is not possible the dimension
//! says that it is broken.

use std::collections::BTreeSet;

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::annotation::{self, Annotation, Entry, Hold, Kind, Style};
use crate::spatial;
use crate::types::{self, ANNOTATION};

/// How far a length may be from what a dimension keeps, in meters: below what a drawing shows.
const TOLERANCE: f64 = 1.0e-5;

/// Whether `annotation` can keep something: a dimension measured along a line.
#[must_use]
pub fn can_hold(annotation: &Annotation) -> bool {
    annotation.kind == Kind::Dimension && matches!(annotation.style, Style::Aligned | Style::Linear)
}

/// Whether `annotation` keeps something its elements no longer have. An orphaned dimension is not
/// broken: it measures nothing.
#[must_use]
pub fn is_broken(snapshot: &Snapshot, annotation: &Annotation) -> bool {
    if annotation.hold == Hold::Free || !can_hold(annotation) {
        return false;
    }
    let now = annotation::measured(snapshot, annotation);
    if now.is_empty() {
        return false;
    }
    let off = |a: &f64, b: &f64| (a - b).abs() > TOLERANCE;
    match annotation.hold {
        Hold::Free => false,
        Hold::Locked => {
            now.len() != annotation.held.len()
                || now.iter().zip(&annotation.held).any(|(a, b)| off(a, b))
        }
        Hold::Equal => now.windows(2).any(|w| off(&w[0], &w[1])),
    }
}

/// The dimensions of the document that keep something.
#[must_use]
pub fn holding(snapshot: &Snapshot) -> Vec<Entry> {
    spatial::objects(snapshot, ANNOTATION)
        .into_iter()
        .filter(|o| Hold::of_field(&o.values, types::annotation::HOLD) != Hold::Free)
        .filter_map(|o| {
            Some(Entry {
                id: o.id,
                view: o.header.owner?,
                annotation: Annotation::from_values(&o.values)?,
            })
        })
        .collect()
}

/// The dimensions of the document that no longer measure what they keep.
#[must_use]
pub fn broken(snapshot: &Snapshot) -> Vec<Entry> {
    let mut out = holding(snapshot);
    out.retain(|e| is_broken(snapshot, &e.annotation));
    out
}

/// How the elements of `annotation` have to move for it to measure again what it keeps. The
/// elements `still` stay: a locked dimension is measured from the first of them, or from its first
/// point. An element with two points in the dimension moves as the first of them needs.
#[must_use]
pub fn moves(
    snapshot: &Snapshot,
    annotation: &Annotation,
    still: &BTreeSet<ObjectId>,
) -> Vec<(ObjectId, [f64; 2])> {
    let anchors = &annotation.anchors;
    let points: Option<Vec<[f64; 2]>> = anchors
        .iter()
        .map(|a| annotation::resolve(snapshot, a))
        .collect();
    let Some(points) = points.filter(|p| p.len() > 1 && can_hold(annotation)) else {
        return Vec::new();
    };
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return Vec::new();
    };
    let angle = if annotation.style == Style::Linear {
        annotation.rotation
    } else {
        (last[1] - first[1]).atan2(last[0] - first[0])
    };
    let u = [angle.cos(), angle.sin()];
    let now: Vec<f64> = points.iter().map(|p| p[0] * u[0] + p[1] * u[1]).collect();
    let ends = now.last().zip(now.first()).map_or(0.0, |(b, a)| b - a);
    let wanted: Vec<f64> = match annotation.hold {
        Hold::Free => return Vec::new(),
        Hold::Equal => {
            let segments = f64::from(u32::try_from(now.len() - 1).unwrap_or(u32::MAX));
            let start = now.first().copied().unwrap_or_default();
            (0_u32..)
                .zip(&now)
                .map(|(k, _)| start + ends * f64::from(k) / segments)
                .collect()
        }
        Hold::Locked => {
            if annotation.held.len() + 1 != now.len() {
                return Vec::new();
            }
            // Where each point lies from the first one; a segment keeps the side it is on.
            let mut along = vec![0.0];
            let mut at = 0.0;
            for (w, length) in now.windows(2).zip(&annotation.held) {
                let step = w[1] - w[0];
                let side = if step.abs() > TOLERANCE { step } else { ends };
                at += length.copysign(side);
                along.push(at);
            }
            let from = anchors
                .iter()
                .position(|a| a.object.is_some_and(|o| still.contains(&o)))
                .unwrap_or(0);
            let shift = now
                .get(from)
                .zip(along.get(from))
                .map_or(0.0, |(n, a)| n - a);
            along.iter().map(|a| a + shift).collect()
        }
    };
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for (anchor, (now, wanted)) in anchors.iter().zip(now.iter().zip(&wanted)) {
        let Some(object) = anchor.object.filter(|_| !anchor.role.is_side()) else {
            continue;
        };
        let by = wanted - now;
        if seen.insert(object) && !still.contains(&object) && by.abs() > TOLERANCE {
            out.push((object, [u[0] * by, u[1] * by]));
        }
    }
    out
}
