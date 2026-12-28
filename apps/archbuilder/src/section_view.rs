//! The datums of a section or elevation, drawn as overlays in the plane of its drawing: each level
//! of its building as a line across the view with its name and elevation at both ends, and each
//! grid that the view's line crosses as an upright line with its head (a ring with the label)
//! above the highest level. They derive each frame from the records, so they follow a level or a
//! grid as it changes. A level's line runs the width of the view (its extent in elevations is not
//! adjustable per view yet).

use arc_base::math::Point3;
use arc_doc::Snapshot;
use arc_ui::{HAlign, LabelSize, OverlayColor, ProductOverlay, VAlign};
use archbuilder_model::datum::Grid;
use archbuilder_model::model_view::ModelView;
use archbuilder_model::section_datums::{crossing, level_text};
use archbuilder_model::spatial;
use archbuilder_model::types::{self, GRID, level};
use std::sync::Mutex;

use crate::datum_view::{HEAD, head_label};

/// How far the grid lines reach past the levels, in meters.
const REACH: f64 = 1.0;
const SEGMENTS: u32 = 24;
const MAX_DATUMS: usize = 2_000;

/// The text height and the gap beside the head, in millimeters on paper (as in the sheet).
const TEXT_MM: f64 = 2.5;
const GAP_MM: f64 = 2.0;

type Bounds = Option<([f64; 2], [f64; 2])>;
// shortcut: one entry, the last view asked; keep a map when several section tabs draw at once.
static DRAWN: Mutex<Option<(arc_base::ObjectId, u64, Bounds)>> = Mutex::new(None);

/// The box the view's drawing fills, cached by revision because building it is not cheap.
fn drawn(snapshot: &Snapshot, view: &std::sync::Arc<arc_doc::Object>) -> Bounds {
    let key = (view.id, snapshot.revision());
    if let Ok(mut cache) = DRAWN.lock() {
        if let Some((id, rev, b)) = *cache
            && (id, rev) == key
        {
            return b;
        }
        // The model only: the drawing also holds the level and grid datums, whose lines and
        // heads already reach past the model, and the heads drawn here go beyond the model.
        let b = archbuilder_model::drawing::view_drawing(snapshot, view, &arc_base::Cancel::new())
            .and_then(|mut d| {
                d.primitives.retain(|p| {
                    !matches!(
                        spatial::type_of(snapshot, p.source).as_deref(),
                        Some(types::LEVEL | GRID)
                    )
                });
                d.bounds()
            });
        *cache = Some((key.0, key.1, b));
        return b;
    }
    None
}

/// Where the lines of the levels start and end along the line of the view.
fn ends(
    snapshot: &Snapshot,
    view: &std::sync::Arc<arc_doc::Object>,
    settings: &ModelView,
) -> (f64, f64) {
    let (gap, width) = (GAP_MM * settings.scale / 1000.0, settings.width());
    drawn(snapshot, view).map_or((-gap, width + gap), |(lo, hi)| {
        (lo[0].min(0.0) - gap, hi[0].max(width) + gap)
    })
}

/// The lines of the levels among `selection` in the section or elevation `view`, if it is one: a level is no
/// part of the drawing, so the viewport cannot show that it is selected.
#[must_use]
pub fn selected_levels(
    snapshot: &Snapshot,
    view: Option<arc_base::ObjectId>,
    selection: &[arc_base::ObjectId],
) -> Vec<ProductOverlay> {
    let levels: Vec<f64> = selection
        .iter()
        .filter(|id| spatial::type_of(snapshot, **id).as_deref() == Some(types::LEVEL))
        .filter_map(|id| types::meters(&spatial::get(snapshot, *id)?.values, level::ELEVATION))
        .collect();
    let found = view.and_then(|id| {
        let settings = archbuilder_model::model_view::settings(snapshot, id)?;
        let line = settings.line?;
        Some((spatial::get(snapshot, id)?, settings, line))
    });
    let Some((view, settings, (a, b))) = found else {
        return Vec::new();
    };
    let width = settings.width();
    if levels.is_empty() || width <= 0.0 {
        return Vec::new();
    }
    let along = [(b[0] - a[0]) / width, (b[1] - a[1]) / width];
    let at = |x: f64, z: f64| Point3::new(a[0] + along[0] * x, a[1] + along[1] * x, z);
    let (left, right) = ends(snapshot, &view, &settings);
    levels
        .into_iter()
        .map(|z| {
            ProductOverlay::Path {
                points: vec![at(left, z), at(right, z)],
                dashed: false,
            }
            .colored(OverlayColor::Selection)
        })
        .collect()
}

/// The overlays of the section or elevation `view` (its settings `settings`), in `language`.
#[must_use]
#[allow(clippy::too_many_lines, reason = "one block per kind of overlay")]
pub fn overlays(
    snapshot: &Snapshot,
    view: &std::sync::Arc<arc_doc::Object>,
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
    let building = view.header.owner;
    // Heads sit beyond the drawn extents (as `section_datums` puts them), never over the model.
    let m = settings.scale / 1000.0;
    let (left, right) = ends(snapshot, view, settings);
    let along = [(b[0] - a[0]) / width, (b[1] - a[1]) / width];
    let at = |x: f64, z: f64| Point3::new(a[0] + along[0] * x, a[1] + along[1] * x, z);
    // Texts run along the line of the view, which is to the right on the screen.
    let turn = along[1].atan2(along[0]);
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
                points: vec![at(left, z), at(right, z)],
                dashed: true,
            }
            .colored(OverlayColor::Datum),
        );
        // At both ends of the view, so the datum reads on either side.
        let text = level_text(
            types::text(&l.values, level::NAME).unwrap_or_default(),
            z,
            unit,
            separator,
        );
        for (x, horizontal) in [(left, HAlign::Right), (right, HAlign::Left)] {
            out.push(
                ProductOverlay::AnchoredLabel {
                    at: at(x, z),
                    text: text.clone(),
                    horizontal,
                    vertical: VAlign::Bottom,
                    rotation: turn,
                    size: LabelSize::World(TEXT_MM * m),
                    plate: false,
                }
                .colored(OverlayColor::Datum),
            );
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
            .colored(OverlayColor::Datum),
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
            .colored(OverlayColor::Datum),
        );
        let label = head_label(at(x, center), grid.label.clone(), turn, true);
        out.push(label);
    }
    out
}

/// What a click at `model` in the section or elevation `view` takes where no line of its drawing
/// lies: the level whose line or name is there, or else the element whose face shows there.
#[must_use]
pub fn pick(
    snapshot: &Snapshot,
    view: &std::sync::Arc<arc_doc::Object>,
    model: Point3,
    aperture: f64,
    language: &str,
) -> Option<arc_base::ObjectId> {
    let settings = archbuilder_model::model_view::settings(snapshot, view.id)?;
    let (a, b) = settings.line?;
    let width = settings.width();
    if width <= 0.0 {
        return None;
    }
    let along = [(b[0] - a[0]) / width, (b[1] - a[1]) / width];
    let x = (model.x - a[0]) * along[0] + (model.y - a[1]) * along[1];
    let drawing = archbuilder_model::plan::build_vertical(
        snapshot,
        view,
        &crate::plan_state::filter(view.id),
        &arc_base::Cancel::new(),
    )?;
    if let Some(level) = level_under(snapshot, view, &settings, [x, model.z], aperture, language) {
        return Some(level);
    }
    // Only what the drawing holds can be taken, so nothing hidden or beyond the view's depth is.
    let mut shown: Vec<arc_base::ObjectId> = drawing
        .links
        .iter()
        .flat_map(|l| std::iter::once(l.source).chain(l.joined.iter().map(|j| j.0)))
        .collect();
    shown.sort_unstable();
    shown.dedup();
    let depth = settings
        .stretches()
        .into_iter()
        .find(|(from, to, _)| (*from..=*to).contains(&x))
        .map_or(0.0, |(_, _, depth)| depth);
    let look = settings.looking();
    let origin = [
        a[0] + along[0] * x + look[0] * depth,
        a[1] + along[1] * x + look[1] * depth,
        model.z,
    ];
    archbuilder_io::mesh::first_hit(snapshot, &shown, origin, [look[0], look[1], 0.0])
        .map(|(id, _)| id)
}

/// The level whose line, or whose name at either end of it, lies under `at` (along the line of the
/// view, elevation).
fn level_under(
    snapshot: &Snapshot,
    view: &std::sync::Arc<arc_doc::Object>,
    settings: &ModelView,
    at: [f64; 2],
    aperture: f64,
    language: &str,
) -> Option<arc_base::ObjectId> {
    let m = settings.scale / 1000.0;
    let (left, right) = ends(snapshot, view, settings);
    let unit = spatial::unit_settings(snapshot);
    let separator = archbuilder_model::units::decimal_separator(language);
    spatial::levels(snapshot, view.header.owner?)
        .into_iter()
        .take(MAX_DATUMS)
        .find(|l| {
            let z = types::meters(&l.values, level::ELEVATION).unwrap_or(0.0);
            let over = at[1] - z;
            if (left..=right).contains(&at[0]) {
                return over.abs() <= aperture;
            }
            let name = types::text(&l.values, level::NAME).unwrap_or_default();
            let text = level_text(name, z, unit, separator);
            // A letter is about 0.6 of its height wide.
            let long = text.chars().count() as f64 * TEXT_MM * m * 0.6;
            let beside = (left - at[0]).max(at[0] - right);
            beside <= long + aperture && (-aperture..=TEXT_MM * m * 1.3 + aperture).contains(&over)
        })
        .map(|l| l.id)
}
