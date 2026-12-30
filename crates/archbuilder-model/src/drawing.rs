//! The 2D drawing of a plan, section or elevation view as one pure function: model and view in,
//! primitives out ([`view_drawing`]). The sheets of [`crate::sheet`] place this drawing at the
//! view's scale; every other consumer of a view's drawing (a window that shows it, a file that
//! prints it) reads it through the same function, so what a view draws is defined once.
//!
//! Coordinates are the view's own, in meters: a plan view in project coordinates, a section or
//! elevation along its line (x) and elevation (y). Overhead lines are dashed with the dash length
//! of a sheet distance times the view's scale.

use std::borrow::Cow;
use std::sync::Arc;

use arc_base::math::{Matrix3, Transform2};
use arc_base::{Cancel, ObjectId};
use arc_doc::{Object, Snapshot};
use arc_draft::display::{Primitive, Shape, transform_shape};
use arc_draft::linetype::{DashOptions, Dashes, Element, Pattern, dashes};
use arc_draft::types::ElementKind;
use arc_geom::Aabb2;
use arc_view::{ViewResult, VisibilityClass};

use crate::graphics::LineType;
use crate::model_view::ModelView;
use crate::plan::{self, Filter};
use crate::section_datums::{self, DatumText};
use crate::types::{MODEL_VIEW, PLAN_VIEW};

/// The most dashes one stroke is cut into.
const MAX_DASHES: usize = 2_000;

/// The turn by `turn` radians about the origin, counterclockwise.
#[must_use]
pub fn turning(turn: f64) -> Transform2 {
    let (sin, cos) = turn.sin_cos();
    Transform2::from_matrix_unchecked(Matrix3::new(cos, -sin, 0.0, sin, cos, 0.0, 0.0, 0.0, 1.0))
}

/// What a view draws.
#[derive(Debug, Clone)]
pub struct ViewDrawing {
    /// The document revision the drawing was resolved against.
    pub source_revision: u64,
    /// The scale denominator of the view (100 for 1:100).
    pub scale: f64,
    /// The primitives in draw order, in the view's coordinates in meters.
    pub primitives: Vec<Primitive>,
    /// The texts of the view's datums (grid labels, a section's or elevation's level heads);
    /// annotations are read from [`crate::annotation`].
    pub texts: Vec<DatumText>,
}

impl ViewDrawing {
    /// The box that holds everything drawn, in meters; `None` for an empty drawing.
    #[must_use]
    pub fn bounds(&self) -> Option<([f64; 2], [f64; 2])> {
        self.bounds_turned(0.0)
    }

    /// The box that holds everything drawn when the drawing is turned by `turn` about its origin,
    /// counterclockwise in radians.
    #[must_use]
    pub fn bounds_turned(&self, turn: f64) -> Option<([f64; 2], [f64; 2])> {
        let turned = (turn != 0.0).then(|| turning(turn));
        let mut boxed = Aabb2::EMPTY;
        for p in &self.primitives {
            // A translucent tint (a shadow, a room colour) takes no room on a sheet.
            let tint = matches!(p.shape, Shape::Fill(_) | Shape::Region(_))
                && (p.color.as_ref().is_some_and(|c| c.value.rgba.a < 1.0)
                    || p.transparency.as_ref().is_some_and(|t| t.value > 0.0));
            if tint {
                continue;
            }
            let shape = match &turned {
                Some(by) => {
                    let Ok(shape) = transform_shape(&p.shape, by, &arc_base::Tolerance::DEFAULT)
                    else {
                        continue;
                    };
                    Cow::Owned(shape)
                }
                None => Cow::Borrowed(&p.shape),
            };
            match &*shape {
                Shape::Point(q) => boxed = boxed.union(&Aabb2::from_points([q])),
                Shape::Stroke { curve, .. } => {
                    if let Some(b) = curve.bounding_box() {
                        boxed = boxed.union(&b);
                    }
                }
                Shape::Fill(polyline) => boxed = boxed.union(&polyline.bounding_box()),
                Shape::Region(region) => {
                    for part in region.parts() {
                        boxed = boxed.union(&part.outer().bounding_box());
                    }
                }
                Shape::Image(image) => boxed = boxed.union(&image.boundary.bounding_box()),
                Shape::Mask(_) | Shape::Glyphs { .. } => {}
            }
        }
        (!boxed.is_empty()).then(|| {
            let (lo, hi) = (boxed.min(), boxed.max());
            ([lo.x, lo.y], [hi.x, hi.y])
        })
    }
}

/// `p` of a drawing at 1:`scale` with the dashes of its line type, or of an `overhead` line.
#[must_use]
pub fn dashed(p: &Primitive, overhead: bool, scale: f64) -> Primitive {
    let lengths = LineType::of_primitive(p, overhead);
    let Shape::Stroke { curve, .. } = &p.shape else {
        return p.clone();
    };
    if lengths.is_empty() {
        return p.clone();
    }
    let elements = lengths.iter().enumerate().map(|(k, length)| Element {
        kind: if k % 2 == 0 {
            ElementKind::Dash
        } else {
            ElementKind::Gap
        },
        length: length * scale,
    });
    let Ok(pattern) = Pattern::new(elements.collect()) else {
        return p.clone();
    };
    let options = DashOptions {
        max_dashes: MAX_DASHES,
        ..DashOptions::default()
    };
    match dashes(curve, &pattern, &options, &arc_base::Tolerance::DEFAULT) {
        Ok(Dashes::Pieces(pieces)) => {
            let drawn = pieces
                .iter()
                .filter_map(|d| arc_draft::clip::piece(curve, d.t0, d.t1).ok())
                .collect();
            let mut out = p.clone();
            out.shape = Shape::Stroke {
                curve: curve.clone(),
                drawn: Some(drawn),
            };
            out
        }
        _ => p.clone(),
    }
}

fn collect(into: &mut Vec<Primitive>, result: &ViewResult, scale: f64) {
    into.extend(crate::underlay::laid_pictures(result).iter().cloned());
    for (p, link) in result.list.primitives.iter().zip(&result.links) {
        into.push(dashed(p, link.class == VisibilityClass::Overhead, scale));
    }
}

/// The stack of a thread that draws views.
const DRAWING_STACK: usize = 16 * 1024 * 1024;

/// Draws the views `views` on all cores, so that [`view_drawing`] finds what it needs of them: a
/// sheet set asks for tens of drawings one after the other.
pub fn prepare(snapshot: &Snapshot, views: &[ObjectId], cancel: &Cancel) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let next = AtomicUsize::new(0);
    let draw = || {
        while let Some(id) = views.get(next.fetch_add(1, Ordering::Relaxed)) {
            if cancel.is_cancelled() {
                break;
            }
            if let Some(view) = crate::spatial::get(snapshot, *id) {
                let _ = view_drawing(snapshot, &view, cancel);
            }
        }
    };
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let helpers = threads.min(views.len()).saturating_sub(1);
    std::thread::scope(|scope| {
        for _ in 0..helpers {
            // Without a helper the others draw its share.
            let _ = std::thread::Builder::new()
                .stack_size(DRAWING_STACK)
                .spawn_scoped(scope, draw);
        }
        draw();
    });
}

/// The drawing of the plan view, section, elevation or 3D view record `view` with nothing hidden
/// beyond the view's own settings; a 3D view gives its lines in parallel projection. `None` for a
/// record that is not one of those or a cancelled build; a build that fails gives an empty drawing.
#[must_use]
pub fn view_drawing(
    snapshot: &Snapshot,
    view: &Arc<Object>,
    cancel: &Cancel,
) -> Option<ViewDrawing> {
    if let Some(seen) = crate::design_option::seen_by(snapshot, view.id) {
        let mut drawing = view_drawing(&seen, view, cancel)?;
        drawing.source_revision = snapshot.revision();
        return Some(drawing);
    }
    let filter = Filter::default();
    let mut primitives = Vec::new();
    match crate::spatial::type_of(snapshot, view.id).as_deref() {
        Some(PLAN_VIEW) => {
            let settings = crate::view::settings_of(snapshot, view)?;
            let built = plan::build(snapshot, view, &filter, cancel)?;
            primitives = crate::ground_map::fills(snapshot, view, crate::ground_map::on_paper);
            if settings.underlay
                && let Some(under) = plan::underlay(snapshot, view, cancel)
            {
                collect(&mut primitives, &under, built.scale);
            }
            for result in built.results() {
                collect(&mut primitives, result, built.scale);
            }
            crate::tidy::lines(snapshot, &mut primitives, built.scale);
            let grids = section_datums::plan_grids(snapshot, view, &settings, built.level);
            primitives.extend(grids.primitives);
            Some(ViewDrawing {
                source_revision: built.source_revision,
                scale: built.scale,
                primitives,
                texts: grids
                    .texts
                    .into_iter()
                    .chain(plan::service_labels(snapshot, view).iter().cloned())
                    .collect(),
            })
        }
        Some(MODEL_VIEW) => {
            let settings = crate::model_view::effective(snapshot, view)?;
            if !settings.is_drawing() {
                let result = plan::pictorial::build_pictorial(snapshot, view, cancel)?;
                collect(&mut primitives, &result, settings.scale);
                return Some(ViewDrawing {
                    source_revision: snapshot.revision(),
                    scale: settings.scale,
                    primitives,
                    texts: Vec::new(),
                });
            }
            let result = plan::build_vertical(snapshot, view, &filter, cancel)?;
            collect(&mut primitives, &result, settings.scale);
            crate::tidy::lines(snapshot, &mut primitives, settings.scale);
            let mut drawing = ViewDrawing {
                source_revision: snapshot.revision(),
                scale: settings.scale,
                primitives,
                texts: Vec::new(),
            };
            let datums = section_datums::datums(snapshot, view, &settings, drawing.bounds());
            drawing.primitives.extend(datums.primitives);
            drawing.texts = datums.texts;
            Some(drawing)
        }
        _ => None,
    }
}

/// Whether `view` is a view with a 2D drawing: a plan view, a section or an elevation.
#[must_use]
pub fn is_drawable(snapshot: &Snapshot, view: ObjectId) -> bool {
    match crate::spatial::type_of(snapshot, view).as_deref() {
        Some(PLAN_VIEW) => true,
        Some(MODEL_VIEW) => crate::spatial::get(snapshot, view)
            .and_then(|o| ModelView::from_values(&o.values))
            .is_some_and(|v| v.is_drawing()),
        _ => false,
    }
}

/// Whether `view` can be placed on a sheet: a view with a 2D drawing, or a 3D view, which a sheet
/// shows as a line drawing.
#[must_use]
pub fn is_placeable(snapshot: &Snapshot, view: ObjectId) -> bool {
    matches!(
        crate::spatial::type_of(snapshot, view).as_deref(),
        Some(PLAN_VIEW | MODEL_VIEW)
    )
}

/// The scale denominator of `view` (100 for 1:100) without building its drawing; `None` for a
/// record that is no view.
#[must_use]
pub fn view_scale(snapshot: &arc_doc::Snapshot, view: ObjectId) -> Option<f64> {
    let object = crate::spatial::get(snapshot, view)?;
    let scale = match crate::spatial::type_of(snapshot, view).as_deref() {
        Some(PLAN_VIEW) => crate::view::settings_of(snapshot, &object)?.scale,
        Some(MODEL_VIEW) => crate::model_view::effective(snapshot, &object)?.scale,
        _ => return None,
    };
    (scale.is_finite() && scale > 0.0).then_some(scale)
}
