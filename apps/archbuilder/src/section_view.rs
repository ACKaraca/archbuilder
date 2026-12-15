//! The datums of a section or elevation, drawn as overlays in the plane of its drawing: each level
//! of its building as a line across the view with its name and elevation at both ends, and each
//! grid that the view's line crosses as an upright line with its head (a ring with the label)
//! above the highest level. They derive each frame from the records, so they follow a level or a
//! grid as it changes. A level's line runs the width of the view (its extent in elevations is not
//! adjustable per view yet).

use arc_base::math::Point3;
use arc_doc::Snapshot;
use arc_ui::{OverlayColor, ProductOverlay};
use archbuilder_model::datum::Grid;
use archbuilder_model::model_view::ModelView;
use archbuilder_model::section_datums::{crossing, level_text};
use archbuilder_model::spatial;
use archbuilder_model::types::{self, GRID, level};

use crate::datum_view::HEAD;

const LEVEL_RGBA: OverlayColor = OverlayColor::Rgba([90, 150, 230, 255]);
const GRID_RGBA: OverlayColor = OverlayColor::Rgba([217, 89, 166, 255]);
/// How far a level line reaches past the view's sides, in meters.
const REACH: f64 = 1.0;
const SEGMENTS: u32 = 24;
const MAX_DATUMS: usize = 2_000;

/// The overlays of the section or elevation `view` (its settings `settings`), in `language`.
#[must_use]
pub fn overlays(
    snapshot: &Snapshot,
    building: Option<arc_base::ObjectId>,
    settings: &ModelView,
    language: &str,
) -> Vec<ProductOverlay> {
    let Some((a, b)) = settings.line else {
        return Vec::new();
    };
    let width = settings.width();
    if width <= 0.0 {
        return Vec::new();
    }
    let along = [(b[0] - a[0]) / width, (b[1] - a[1]) / width];
    let at = |x: f64, z: f64| Point3::new(a[0] + along[0] * x, a[1] + along[1] * x, z);
    let unit = spatial::unit_settings(snapshot);
    let separator = archbuilder_model::units::decimal_separator(language);
    let levels: Vec<_> = building
        .map(|b| spatial::levels(snapshot, b))
        .unwrap_or_default()
        .into_iter()
        .take(MAX_DATUMS)
        .collect();
    let elevation = |l: &arc_doc::Object| types::meters(&l.values, level::ELEVATION).unwrap_or(0.0);
    let mut out = Vec::new();
    for l in &levels {
        let z = elevation(l);
        out.push(
            ProductOverlay::Path {
                points: vec![at(-REACH, z), at(width + REACH, z)],
                dashed: true,
            }
            .colored(LEVEL_RGBA),
        );
        // At both ends of the view, so the datum reads on either side.
        let text = level_text(
            types::text(&l.values, level::NAME).unwrap_or_default(),
            z,
            unit,
            separator,
        );
        for x in [0.0, width] {
            out.push(ProductOverlay::Label {
                at: at(x, z),
                text: text.clone(),
            });
        }
    }
    let (low, high) = levels
        .iter()
        .map(|l| elevation(l))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| {
            (lo.min(z), hi.max(z))
        });
    let (low, high) = if low.is_finite() {
        (low - REACH, high + 2.0 * REACH)
    } else {
        (-REACH, 3.0)
    };
    for object in spatial::objects(snapshot, GRID).iter().take(MAX_DATUMS) {
        let Some(grid) = Grid::from_values(&object.values) else {
            continue;
        };
        let line = grid.polyline();
        let Some(x) = line
            .windows(2)
            .find_map(|w| crossing(a, b, *w.first()?, *w.get(1)?))
        else {
            continue;
        };
        out.push(
            ProductOverlay::Path {
                points: vec![at(x, low), at(x, high)],
                dashed: true,
            }
            .colored(GRID_RGBA),
        );
        let center = high + HEAD;
        let ring: Vec<Point3> = (0..=SEGMENTS)
            .map(|k| {
                let t = std::f64::consts::TAU * f64::from(k) / f64::from(SEGMENTS);
                at(x + HEAD * t.cos(), center + HEAD * t.sin())
            })
            .collect();
        out.push(
            ProductOverlay::Path {
                points: ring,
                dashed: false,
            }
            .colored(GRID_RGBA),
        );
        out.push(ProductOverlay::Label {
            at: at(x, center),
            text: grid.label.clone(),
        });
    }
    out
}
