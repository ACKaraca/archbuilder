//! What the viewport draws for the annotations of a plan view: the strokes of its dimensions,
//! leaders and tag frames as paths, and their texts as labels, all from
//! [`archbuilder_model::annotation::drawing`]. An annotation that replaces its measured value is
//! drawn in amber, an orphaned one in red.

use arc_base::math::Point3;
use arc_doc::Snapshot;
use arc_ui::{HAlign, LabelSize, OverlayColor, ProductOverlay, VAlign};
use archbuilder_model::annotation::{self, Align, Drawing};
use archbuilder_model::plan;
use archbuilder_model::spatial;

/// What is filled in the color of its line: a gray that stands out on a light and a dark ground.
const SOLID: [u8; 4] = [150, 155, 162, 255];

thread_local! {
    static GROUND: std::cell::Cell<[u8; 4]> = const { std::cell::Cell::new([255; 4]) };
}

/// Says the color of the ground of the drawing area, which masks are drawn in.
pub fn set_ground(color: [u8; 4]) {
    GROUND.set(color);
}

/// How far above the level the annotations are drawn, in meters.
const RISE: f64 = 3.06;
const INK: OverlayColor = OverlayColor::Ink;
const MUTED: OverlayColor = OverlayColor::Muted;
const OVERRIDDEN: OverlayColor = OverlayColor::Warning;
const ORPHANED: OverlayColor = OverlayColor::Error;

/// The overlays of an annotation drawing at the height `z`.
#[must_use]
pub fn of_drawing(drawing: &Drawing, z: f64) -> Vec<ProductOverlay> {
    placed(drawing, &|p| Point3::new(p[0], p[1], z), None)
}

/// A section or elevation in the model: the start of its line and the direction along it. A point
/// of its drawing is `[along the line, up]`.
#[derive(Clone, Copy, Debug)]
pub struct Side {
    start: [f64; 2],
    along: [f64; 2],
}

impl Side {
    /// The frame of the model view `view`; `None` for a plan view or one without a line.
    #[must_use]
    pub fn of(snapshot: &Snapshot, view: arc_base::ObjectId) -> Option<Self> {
        let settings = archbuilder_model::model_view::settings(snapshot, view)?;
        let (a, b) = settings.line.filter(|_| settings.is_drawing())?;
        let width = settings.width();
        (width > 0.0).then(|| Self {
            start: a,
            along: [(b[0] - a[0]) / width, (b[1] - a[1]) / width],
        })
    }

    /// The model point of a point of the drawing.
    #[must_use]
    pub fn model(&self, p: [f64; 2]) -> Point3 {
        Point3::new(
            self.start[0] + self.along[0] * p[0],
            self.start[1] + self.along[1] * p[0],
            p[1],
        )
    }

    /// The point of the drawing at a model point.
    #[must_use]
    pub fn drawn(&self, p: Point3) -> [f64; 2] {
        [
            (p.x - self.start[0]) * self.along[0] + (p.y - self.start[1]) * self.along[1],
            p.z,
        ]
    }

    /// The overlays of an annotation drawing of the view.
    #[must_use]
    pub fn overlays(&self, drawing: &Drawing) -> Vec<ProductOverlay> {
        let turn = self.along[1].atan2(self.along[0]);
        placed(drawing, &|p| self.model(p), Some(turn))
    }
}

/// The overlays of `drawing` with its points at `at`; `turn` is the direction of a level text in
/// a section or elevation.
fn placed(
    drawing: &Drawing,
    at: &dyn Fn([f64; 2]) -> Point3,
    turn: Option<f64>,
) -> Vec<ProductOverlay> {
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
        // A mask covers the drawing under it with the ground of the view, as paper does in print.
        let inside = match fill.background {
            Some(b) if b >= 1.0 => arc_ui::OverlayColor::Rgba(GROUND.get()),
            Some(_) => arc_ui::OverlayColor::Ink,
            None => arc_ui::OverlayColor::Rgba(SOLID),
        };
        if points.len() >= 3 {
            out.push(
                ProductOverlay::Fill {
                    rings: vec![points.iter().copied().map(at).collect()],
                }
                .colored(inside),
            );
        }
        // A region has its own lines around it, or none.
        if points.len() >= 2 && fill.background.is_none() {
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
        // The same alignment, angle and height as the published sheet (`publish.rs`): the
        // dimension text is already centered above its line and readable (never upside down).
        let (horizontal, vertical) = match text.align {
            Align::Center => (HAlign::Center, VAlign::Middle),
            Align::TopLeft => (HAlign::Left, VAlign::Top),
        };
        // shortcut: a window label turns in plan only, so an upright text of a section is drawn
        // level and ends at its dimension line; sheets, PDF and DXF draw it upright.
        let (horizontal, rotation) = match turn {
            Some(_) if text.rotation.sin().abs() > 0.7 => (HAlign::Right, turn.unwrap_or(0.0)),
            Some(turn) => (horizontal, turn),
            None => (horizontal, text.rotation),
        };
        out.push(
            ProductOverlay::AnchoredLabel {
                at: at(text.at),
                text: text.text.clone(),
                horizontal,
                vertical,
                rotation,
                size: LabelSize::World(text.height),
                plate: false,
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

/// The room labels of the plan view `view`: the text, point and height of
/// [`archbuilder_model::room_labels`] centered exactly as the published sheet prints them. Rooms
/// `hidden` by a temporary hide are left out; none while the rooms are not derived yet (the
/// next frame looks again).
#[must_use]
pub fn room_labels(
    snapshot: &Snapshot,
    view: arc_base::ObjectId,
    language: &str,
    hidden: &dyn Fn(arc_base::ObjectId) -> bool,
) -> Vec<ProductOverlay> {
    let (Some(labels), Some(z)) = (
        archbuilder_model::room_labels::labels_ready(snapshot, view),
        height_of(snapshot, view),
    ) else {
        return Vec::new();
    };
    let unit = spatial::unit_settings(snapshot);
    let separator = archbuilder_model::units::decimal_separator(language);
    let state = crate::room_view::state_words(language);
    labels
        .iter()
        .filter(|l| !hidden(l.room))
        .flat_map(|l| {
            // A label beside its room has a thin leader to it, as the sheet prints it.
            let leader = l.leader.map(|(from, to)| {
                ProductOverlay::Path {
                    points: vec![
                        Point3::new(from[0], from[1], z),
                        Point3::new(to[0], to[1], z),
                    ],
                    dashed: false,
                }
                .colored(INK)
            });
            let text = ProductOverlay::AnchoredLabel {
                at: Point3::new(l.at[0], l.at[1], z),
                text: l.text(&unit, separator, &state),
                horizontal: HAlign::Center,
                vertical: VAlign::Middle,
                rotation: 0.0,
                size: LabelSize::World(l.height),
                plate: false,
            }
            .colored(INK);
            leader.into_iter().chain([text])
        })
        .collect()
}

/// The circuit numbers and sizes of a mechanical or electrical plan view, or the heights of the
/// contour lines on any other
/// ([`plan::service_labels`]), as the published sheet prints them.
#[must_use]
pub fn service_labels(
    snapshot: &Snapshot,
    view: arc_base::ObjectId,
    separator: char,
) -> Vec<ProductOverlay> {
    let (Some(object), Some(z)) = (spatial::get(snapshot, view), height_of(snapshot, view)) else {
        return Vec::new();
    };
    let unit = spatial::unit_settings(snapshot);
    plan::service_labels(snapshot, &object)
        .iter()
        .map(|t| {
            ProductOverlay::AnchoredLabel {
                at: Point3::new(t.at[0], t.at[1], z),
                text: t.text(unit, separator),
                horizontal: HAlign::Center,
                vertical: VAlign::Middle,
                rotation: t.rotation,
                size: LabelSize::World(t.height),
                plate: false,
            }
            .colored(if t.muted { MUTED } else { INK })
        })
        .collect()
}

/// The annotations of `view` as drawn, kept while the document stays as it is.
#[must_use]
pub fn drawing(
    snapshot: &Snapshot,
    view: arc_base::ObjectId,
    separator: char,
) -> std::sync::Arc<annotation::Drawing> {
    static DRAWN: crate::kept::Kept<(arc_base::ObjectId, char), annotation::Drawing> =
        crate::kept::Kept::new();
    let make = || std::sync::Arc::new(annotation::drawing(snapshot, view, separator));
    DRAWN
        .get(snapshot, (view, separator), || Some(make()))
        .unwrap_or_else(make)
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
    of_drawing(&drawing(snapshot, view, separator), level + RISE)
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
    crate::annotation_tool::dragged(snapshot, id, from, to).map_or_else(Vec::new, |moved| {
        changed_overlays(snapshot, view, id, moved, separator)
    })
}

/// The overlays of annotation `id` of `view` as it would be drawn once it is `moved`.
#[must_use]
pub fn changed_overlays(
    snapshot: &Snapshot,
    view: arc_base::ObjectId,
    id: arc_base::ObjectId,
    moved: annotation::Annotation,
    separator: char,
) -> Vec<ProductOverlay> {
    let drawing = annotation::preview(snapshot, view, separator, id, moved);
    match (Side::of(snapshot, view), height_of(snapshot, view)) {
        (Some(side), _) => side.overlays(&drawing),
        (None, Some(z)) => of_drawing(&drawing, z),
        (None, None) => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arc_base::id::Identifier;
    use archbuilder_model::annotation::Text;

    fn label(o: &ProductOverlay) -> Option<&ProductOverlay> {
        match o {
            ProductOverlay::Styled { item, .. } => Some(item.as_ref()),
            _ => None,
        }
    }

    fn text(align: Align, at: [f64; 2], rotation: f64) -> Text {
        Text {
            annotation: arc_base::ObjectId::from_u128(1),
            text: "3.20".to_owned(),
            at,
            align,
            rotation,
            height: 0.25,
            overridden: false,
            orphaned: false,
        }
    }

    #[test]
    fn a_note_is_anchored_at_its_top_left() {
        let drawing = Drawing {
            texts: vec![text(Align::TopLeft, [2.0, 3.0], 0.0)],
            ..Drawing::default()
        };
        let overlays = of_drawing(&drawing, 3.06);
        assert!(
            matches!(
                overlays.first().and_then(label),
                Some(ProductOverlay::AnchoredLabel {
                    at,
                    horizontal: HAlign::Left,
                    vertical: VAlign::Top,
                    size: LabelSize::World(h),
                    ..
                }) if (at.x - 2.0).abs() < 1e-12 && (at.y - 3.0).abs() < 1e-12 && (h - 0.25).abs() < 1e-12
            ),
            "{overlays:?}"
        );
    }

    #[test]
    fn a_dimension_text_is_centered_on_its_point_with_the_line_angle() {
        let drawing = Drawing {
            texts: vec![text(Align::Center, [1.5, 0.2], 0.5)],
            ..Drawing::default()
        };
        let overlays = of_drawing(&drawing, 3.06);
        assert!(
            matches!(
                overlays.first().and_then(label),
                Some(ProductOverlay::AnchoredLabel {
                    at,
                    horizontal: HAlign::Center,
                    vertical: VAlign::Middle,
                    rotation,
                    ..
                }) if (at.x - 1.5).abs() < 1e-12 && (at.y - 0.2).abs() < 1e-12 && (rotation - 0.5).abs() < 1e-12
            ),
            "{overlays:?}"
        );
    }
}
