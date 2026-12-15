//! What the viewport draws for the annotations of a plan view: the strokes of its dimensions,
//! leaders and tag frames as paths, and their texts as labels, all from
//! [`archbuilder_model::annotation::drawing`]. An annotation that replaces its measured value is
//! drawn in amber, an orphaned one in red.

use arc_base::math::Point3;
use arc_doc::Snapshot;
use arc_ui::{OverlayColor, ProductOverlay};
use archbuilder_model::annotation::{self, Drawing};
use archbuilder_model::plan;
use archbuilder_model::spatial;

/// How far above the level the annotations are drawn, in meters.
const RISE: f64 = 3.06;
const INK: OverlayColor = OverlayColor::Rgba([236, 236, 236, 255]);
const OVERRIDDEN: OverlayColor = OverlayColor::Rgba([255, 176, 0, 255]);
const ORPHANED: OverlayColor = OverlayColor::Rgba([240, 80, 80, 255]);

/// The overlays of an annotation drawing at the height `z`.
#[must_use]
pub fn of_drawing(drawing: &Drawing, z: f64) -> Vec<ProductOverlay> {
    let at = |p: [f64; 2]| Point3::new(p[0], p[1], z);
    let overridden: std::collections::BTreeSet<_> = drawing
        .texts
        .iter()
        .filter(|t| t.overridden)
        .map(|t| t.annotation)
        .collect();
    let color = |id, orphaned: bool| {
        if orphaned {
            ORPHANED
        } else if overridden.contains(&id) {
            OVERRIDDEN
        } else {
            INK
        }
    };
    let mut out = Vec::new();
    for stroke in &drawing.strokes {
        let points = plan::flatten(&stroke.curve);
        if points.len() >= 2 {
            out.push(
                ProductOverlay::Path {
                    points: points.into_iter().map(at).collect(),
                    dashed: false,
                }
                .colored(color(stroke.annotation, stroke.orphaned)),
            );
        }
    }
    for fill in &drawing.fills {
        let points = plan::flatten(&arc_geom::Curve2::Polyline(fill.outline.clone()));
        if points.len() >= 2 {
            out.push(
                ProductOverlay::Path {
                    points: points.into_iter().map(at).collect(),
                    dashed: false,
                }
                .colored(color(fill.annotation, fill.orphaned)),
            );
        }
    }
    for text in &drawing.texts {
        // The viewport's label is not centered on its point: it sits just above and to the right
        // of it, so a note's top left and a dimension's or tag's middle both use the point itself.
        out.push(
            ProductOverlay::Label {
                at: at(text.at),
                text: text.text.clone(),
            }
            .colored(color(text.annotation, text.orphaned)),
        );
    }
    out
}

/// The height the annotations of the plan view `view` are drawn at.
#[must_use]
pub fn height_of(snapshot: &Snapshot, view: arc_base::ObjectId) -> Option<f64> {
    let object = spatial::get(snapshot, view)?;
    let (_, level, _) = archbuilder_model::view::levels_of(snapshot, &object)?;
    Some(level + RISE)
}

/// The overlays of the annotations of the plan view `view` of `snapshot`; none for a storey
/// without a view record or for anything that is not a plan view.
#[must_use]
pub fn overlays(
    snapshot: &Snapshot,
    view: arc_base::ObjectId,
    separator: char,
) -> Vec<ProductOverlay> {
    let Some(object) = spatial::get(snapshot, view) else {
        return Vec::new();
    };
    let Some((_, level, _)) = archbuilder_model::view::levels_of(snapshot, &object) else {
        return Vec::new();
    };
    of_drawing(
        &annotation::drawing(snapshot, view, separator),
        level + RISE,
    )
}

/// The overlays of annotation `id` of the plan view `view` while it is dragged from `from` to
/// `to`: where it would be drawn after the release; empty for something that cannot be dragged.
#[must_use]
pub fn drag_overlays(
    snapshot: &Snapshot,
    view: arc_base::ObjectId,
    id: arc_base::ObjectId,
    from: [f64; 2],
    to: [f64; 2],
    separator: char,
) -> Vec<ProductOverlay> {
    let (Some(moved), Some(z)) = (
        crate::annotation_tool::dragged(snapshot, id, from, to),
        height_of(snapshot, view),
    ) else {
        return Vec::new();
    };
    of_drawing(
        &annotation::preview(snapshot, view, separator, id, moved),
        z,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use arc_base::id::Identifier;
    use archbuilder_model::annotation::{Align, Text};

    #[test]
    fn a_note_is_labeled_at_its_own_point() {
        let drawing = Drawing {
            texts: vec![Text {
                annotation: arc_base::ObjectId::from_u128(1),
                text: "A long note on two lines\nof text".to_owned(),
                at: [2.0, 3.0],
                align: Align::TopLeft,
                rotation: 0.0,
                height: 0.25,
                overridden: false,
                orphaned: false,
            }],
            ..Drawing::default()
        };
        let overlays = of_drawing(&drawing, 3.06);
        assert!(
            matches!(
                overlays.as_slice(),
                [ProductOverlay::Styled { item, .. }] if matches!(
                    item.as_ref(),
                    ProductOverlay::Label { at, .. } if (at.x - 2.0).abs() < 1e-12 && (at.y - 3.0).abs() < 1e-12
                )
            ),
            "{overlays:?}"
        );
    }
}
