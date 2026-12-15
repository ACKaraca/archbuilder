//! What the viewport draws for the annotations of a plan view: the strokes of its dimensions,
//! leaders and tag frames as paths, and their texts as labels, all from
//! [`archbuilder_model::annotation::drawing`]. An annotation that replaces its measured value is
//! drawn in amber, an orphaned one in red.

use arc_base::math::Point3;
use arc_doc::Snapshot;
use arc_ui::{OverlayColor, ProductOverlay};
use archbuilder_model::annotation::{self, Align, Drawing};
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
        let lines: Vec<&str> = text.text.lines().collect();
        let width =
            lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as f64 * 0.6 * text.height;
        // A label is centered on its point: a note's top left is moved to its middle.
        let center = match text.align {
            Align::Center => text.at,
            Align::TopLeft => [
                text.at[0] + width / 2.0,
                text.at[1] - text.height * lines.len().max(1) as f64 / 2.0,
            ],
        };
        out.push(
            ProductOverlay::Label {
                at: at(center),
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
