//! What the viewport draws for a level: the outline of a horizontal reference plane at the level's
//! elevation. Seen from the front or the side the plane is a horizontal line at its elevation,
//! as an architect expects of a level. The level's name and elevation are a label that faces the
//! screen (see [`crate::labels`]). Level objects are the only objects of the structure that have a
//! place in space; changing an elevation re-extracts the level, so the plane moves with it.

use arc_base::math::Point3;
use arc_base::{Cancel, Color, Result};
use arc_doc::events::Changes;
use arc_doc::{Object, Snapshot};
use arc_gpu::{Extraction, LineItem, LinePath, LineStyle, LineWidth, RenderItem};
use archbuilder_model::pick::level_plane;
use archbuilder_model::types::{self, LEVEL, STOREY, WALL, level};

fn point(x: f64, y: f64) -> [f32; 3] {
    // Display coordinates are single precision relative to the item origin.
    #[expect(clippy::cast_possible_truncation, reason = "display precision")]
    [x as f32, y as f32, 0.0]
}

/// The extraction of a level: the outline, around the walls of the model so that a view that
/// frames the scene frames the model.
///
/// # Errors
/// None for this extraction; the extractor interface returns a result.
pub fn extract_level(snapshot: &Snapshot, object: &Object, _cancel: &Cancel) -> Result<Extraction> {
    let elevation = types::meters(&object.values, level::ELEVATION).unwrap_or(0.0);
    let (lo, hi) = level_plane(snapshot);
    let outline = LinePath {
        points: vec![
            point(lo[0], lo[1]),
            point(hi[0], lo[1]),
            point(hi[0], hi[1]),
            point(lo[0], hi[1]),
        ],
        closed: true,
    };
    Ok(Extraction {
        items: vec![RenderItem::Lines(LineItem {
            origin: Point3::new(0.0, 0.0, elevation),
            paths: vec![outline],
            style: LineStyle::round(LineWidth::Screen(2.0)),
            color: Color::new(0.25, 0.62, 0.95, 1.0),
        })],
        ..Extraction::default()
    })
}

/// The levels to extract again after a change: all of them when a wall, a storey or a level
/// changed, since the outline follows the walls.
#[must_use]
pub fn dependents(snapshot: &Snapshot, changes: &Changes) -> Vec<arc_base::ObjectId> {
    let Changes::Listed(by_type) = changes else {
        return Vec::new();
    };
    let moved = by_type.iter().any(|(key, g)| {
        matches!(key.as_str(), WALL | STOREY)
            && !(g.created.is_empty()
                && g.modified.is_empty()
                && g.recreated.is_empty()
                && g.deleted.is_empty())
    });
    if moved {
        archbuilder_model::spatial::objects(snapshot, LEVEL)
            .iter()
            .map(|o| o.id)
            .collect()
    } else {
        Vec::new()
    }
}
