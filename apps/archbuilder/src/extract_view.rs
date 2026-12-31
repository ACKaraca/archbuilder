//! What the viewport draws for a plan view: its display list, built by `arc-view`
//! ([`archbuilder_model::plan`]) and drawn through the shared drafting extraction of `arc-gpu`
//! (strokes as curves with screen lineweights, cut regions as filled meshes). The list is in
//! project coordinates; the extraction puts it at the elevation of the view's level.
//!
//! The overhead lines and those of a line type are dashed here (a drawing from `arc-view` carries
//! only the class and the type): each stroke is cut into dashes whose length is a sheet distance
//! times the view's scale ([`dashed`]).
//! The faint storey below is a second list that is built with its own graphic override and drawn
//! first.
//!
//! Only a view that a tab shows is drawn ([`crate::plan_state::is_open_in`]): any other view
//! extracts to nothing, and the controller asks the shell to extract a view again when it opens
//! or when its temporary filter changes. A commit extracts again only the open views, and only
//! when it changed something other than plan views ([`dependents`]); the work runs on the shell's
//! extraction workers with their cancel token, and a view whose two passes and underlay are the
//! very results of the last extraction reuses that extraction.

use std::sync::{Arc, LazyLock, Mutex};

use arc_base::{Cancel, ObjectId, Result};
use arc_doc::events::Changes;
use arc_doc::{Object, Snapshot};
use arc_draft::display::{Primitive, Shape};
use arc_draft::image::Images;
use arc_gpu::draft::{DraftOptions, DrawnImages};
use arc_gpu::{Extraction, RenderItem};
use arc_view::{ViewResult, VisibilityClass};
use archbuilder_model::drawing::dashed;
use archbuilder_model::ground_map;
use archbuilder_model::plan;
use archbuilder_model::spatial;
use archbuilder_model::types::{PAD, PLAN_VIEW, PROJECT, SITE_REGION, STOREY, TERRAIN};
use archbuilder_model::underlay::Pictures;

/// Pixels per millimeter of lineweight on the screen: a cut line of 0.5 mm is about two pixels
/// wide, so the lines behind the cut, at one pixel, stay clearly lighter. Sheets do not use it.
pub(crate) const PX_PER_MM: f32 = 3.6;

type Memo = (ObjectId, [usize; 8], Vec<Arc<ViewResult>>, Extraction);
static MEMO: Mutex<Vec<Memo>> = Mutex::new(Vec::new());
const MEMO_VIEWS: usize = 32;

struct Generation {
    view: ObjectId,
    project: Arc<Object>,
    requested: u64,
    ready: Option<u64>,
}

static GENERATIONS: Mutex<Vec<Generation>> = Mutex::new(Vec::new());
const MAX_GENERATIONS: usize = 128;

fn project(snapshot: &Snapshot) -> Option<Arc<Object>> {
    spatial::project(snapshot)
}

fn generation(snapshot: &Snapshot) -> Option<(Arc<Object>, u64)> {
    Some((project(snapshot)?, snapshot.revision()))
}

fn same_document(state: &Generation, view: ObjectId, project: &Arc<Object>) -> bool {
    state.view == view && Arc::ptr_eq(&state.project, project)
}

fn request(snapshot: &Snapshot, view: ObjectId) {
    let Some((project, revision)) = generation(snapshot) else {
        return;
    };
    let Ok(mut states) = GENERATIONS.lock() else {
        return;
    };
    if let Some(state) = states
        .iter_mut()
        .find(|state| same_document(state, view, &project))
    {
        state.requested = state.requested.max(revision);
    } else {
        if states.len() >= MAX_GENERATIONS {
            states.remove(0);
        }
        states.push(Generation {
            view,
            project,
            requested: revision,
            ready: None,
        });
    }
}

fn complete(snapshot: &Snapshot, view: ObjectId, source_revision: u64) -> bool {
    let Some((project, revision)) = generation(snapshot) else {
        return false;
    };
    if source_revision != revision {
        return false;
    }
    let Ok(mut states) = GENERATIONS.lock() else {
        return false;
    };
    let Some(state) = states
        .iter_mut()
        .find(|state| same_document(state, view, &project))
    else {
        return false;
    };
    if state.requested > revision {
        return false;
    }
    state.requested = revision;
    state.ready = Some(revision);
    true
}

/// Whether `view` has no completed drawing for the current document revision yet.
#[must_use]
pub fn is_regenerating(snapshot: &Snapshot, view: ObjectId) -> bool {
    let Some((project, revision)) = generation(snapshot) else {
        return true;
    };
    GENERATIONS
        .lock()
        .ok()
        .and_then(|states| {
            states
                .iter()
                .find(|state| same_document(state, view, &project))
                .map(|state| state.ready != Some(revision))
        })
        .unwrap_or(true)
}

/// Adds the primitives of `result` to `into`, and the color tints of rooms to `tints`.
fn collect(into: &mut Vec<Primitive>, tints: &mut Vec<Primitive>, result: &ViewResult, scale: f64) {
    let faded = crate::view_tint::faded();
    for (p, link) in result.list.primitives.iter().zip(&result.links) {
        let mut p = dashed(p, link.class == VisibilityClass::Overhead, scale);
        if let Some(color) = p.color.as_mut().filter(|_| faded) {
            // The model steps back behind the element being modeled in place.
            let c = color.value.rgba;
            let [r, g, b] = BACKGROUND;
            let back = |v: f32, b: f32| v * 0.3 + b * 0.7;
            color.value.rgba = arc_base::Color::new(back(c.r, r), back(c.g, g), back(c.b, b), c.a);
        }
        let mut tint = false;
        if !matches!(p.shape, Shape::Stroke { .. })
            && let Some(color) = &mut p.color
        {
            let c = color.value.rgba;
            tint = c.a < 1.0 && !is_gray(c);
            color.value.rgba = over_background(c);
        }
        if tint {
            tints.push(p);
        } else {
            into.push(p);
        }
    }
}

/// The background of the dark viewport, linear. Drawings are made for it; on a light one the
/// renderer turns their lightness over.
const BACKGROUND: [f32; 3] = [0.016, 0.020, 0.024];

fn is_gray(c: arc_base::Color) -> bool {
    c.r.max(c.g).max(c.b) - c.r.min(c.g).min(c.b) < 0.15
}

/// A translucent fill as the opaque color it has over the background: the viewport draws faces
/// opaque and would leave the alpha in the image, which then shows much too light.
fn over_background(c: arc_base::Color) -> arc_base::Color {
    // The gray tints of floors and shadows are made for paper; on the screen half of them is enough
    // to set a floor off, and the lines on it keep their contrast.
    let a = if is_gray(c) && c.a < 1.0 {
        c.a * 0.5
    } else {
        c.a
    };
    let mix = |v: f32, b: f32| v * a + b * (1.0 - a);
    let [r, g, b] = BACKGROUND;
    arc_base::Color::new(mix(c.r, r), mix(c.g, g), mix(c.b, b), 1.0)
}

/// The pictures as they are drawn, kept so an edit of the plan does not send them to the graphics
/// card again.
static DRAWN: LazyLock<DrawnImages> = LazyLock::new(DrawnImages::default);

/// A number that changes with the map of the ground of `view` and with the ground; 0 without one.
fn ground_key(snapshot: &Snapshot, view: ObjectId) -> usize {
    use std::hash::{Hash as _, Hasher as _};
    let Some(map) = ground_map::of_view(snapshot, view) else {
        return 0;
    };
    let mut hash = std::hash::DefaultHasher::new();
    map.text().hash(&mut hash);
    for key in [TERRAIN, PAD, SITE_REGION, PROJECT] {
        for object in spatial::objects(snapshot, key) {
            (Arc::as_ptr(&object) as usize).hash(&mut hash);
        }
    }
    #[expect(clippy::cast_possible_truncation, reason = "a key")]
    let key = hash.finish() as usize;
    key
}

/// The extraction of a plan view.
///
/// # Errors
/// The errors of the drafting extraction for a list it cannot draw.
#[allow(
    clippy::too_many_lines,
    reason = "one layer of the drawing after the other, in the order they cover each other"
)]
pub fn extract_view(snapshot: &Snapshot, object: &Object, cancel: &Cancel) -> Result<Extraction> {
    let Some(shared) = spatial::get(snapshot, object.id) else {
        return Ok(Extraction::default());
    };
    let Some(settings) = archbuilder_model::view::settings_of(snapshot, object) else {
        return Ok(Extraction::default());
    };
    // A storey's extraction derives its rooms here, on the workers, so the interface finds them
    // ready (room tags, areas) instead of deriving them on its own thread.
    if spatial::type_of(snapshot, object.id).as_deref() == Some(STOREY) {
        let seen = archbuilder_model::design_option::seen_by(snapshot, object.id);
        warm_rooms(seen.as_ref().unwrap_or(snapshot), object.id, cancel);
    }
    if !crate::plan_state::is_open_in(snapshot, object.id) {
        return Ok(Extraction::default());
    }
    // A view of another phase or option has rooms of its own.
    if let Some(seen) = archbuilder_model::design_option::seen_by(snapshot, object.id)
        && let Some((storey, _)) = crate::plan_state::storey_of(snapshot, object.id)
    {
        warm_rooms(&seen, storey, cancel);
    }
    request(snapshot, object.id);
    let filter = crate::plan_state::filter(object.id);
    let Some(built) = plan::build(snapshot, &shared, &filter, cancel) else {
        return Ok(Extraction::default());
    };
    // A storey nothing stands on yet shows the one under it, to draw on.
    let empty = || {
        crate::plan_state::storey_of(snapshot, object.id).is_some_and(|(storey, _)| {
            archbuilder_model::types::ELEMENTS
                .iter()
                .all(|key| spatial::children(snapshot, key, storey).is_empty())
        })
    };
    let under = (settings.underlay || empty())
        .then(|| plan::underlay(snapshot, &shared, cancel))
        .flatten();
    let held: Vec<Arc<ViewResult>> = under
        .iter()
        .cloned()
        .chain([
            Arc::clone(&built.floors),
            Arc::clone(&built.sheets),
            Arc::clone(&built.geometry),
            Arc::clone(&built.notes),
        ])
        .collect();
    let scans = crate::cloud_view::of_plan(snapshot, &built);
    let key = [
        Arc::as_ptr(&built.floors) as usize,
        Arc::as_ptr(&built.sheets) as usize,
        Arc::as_ptr(&built.geometry) as usize,
        Arc::as_ptr(&built.notes) as usize,
        under.as_ref().map_or(0, |u| Arc::as_ptr(u) as usize),
        scans
            .iter()
            .fold(0, |h: usize, (_, k)| h.rotate_left(9) ^ k),
        ground_key(snapshot, object.id),
        crate::versions::key(snapshot),
    ];
    if let Ok(memo) = MEMO.lock()
        && let Some((_, _, _, hit)) = memo
            .iter()
            .find(|(id, k, _, _)| *id == object.id && *k == key)
    {
        return Ok(if complete(snapshot, object.id, built.source_revision) {
            hit.clone()
        } else {
            Extraction::default()
        });
    }
    // Fills are opaque and lie in one plane, where the first one drawn stays: the color of a room
    // comes before the tint of the floor under it.
    // A picture under the plan comes before both: it is there to be traced.
    let mut primitives = archbuilder_model::underlay::laid_pictures(&built.sheets).to_vec();
    for primitive in &mut primitives {
        if let Shape::Image(placed) = &mut primitive.shape {
            placed.adjust.transparent = true;
        }
    }
    // The fill of a cut wall comes before that of the floor that runs under the wall.
    let (mut cut, mut rest) = (Vec::new(), Vec::new());
    for result in &held {
        let first = rest.len();
        collect(&mut rest, &mut primitives, result, built.scale);
        if Arc::ptr_eq(result, &built.geometry) {
            let (lines, fills): (Vec<_>, Vec<_>) = rest
                .drain(first..)
                .partition(|p| !matches!(p.shape, Shape::Fill(_) | Shape::Region(_)));
            rest.extend(lines);
            cut.extend(fills);
        }
    }
    primitives.append(&mut cut);
    primitives.append(&mut rest);
    // The map of the ground shows where nothing else is filled.
    primitives.extend(ground_map::fills(snapshot, object, |c| {
        over_background(arc_base::Color { a: 0.6, ..c })
    }));
    let options = DraftOptions {
        lineweight_px_per_mm: PX_PER_MM,
        images: Some(Images(Arc::new(Pictures {
            snapshot: snapshot.clone(),
            lines_only: true,
        }))),
        drawn_images: DRAWN.clone(),
        ..DraftOptions::default()
    };
    let mut extraction =
        crate::extract_model_view::extract_tolerant(snapshot, &primitives, &options)?;
    lift(&mut extraction, built.level);
    crate::cloud_view::draw_slice(&scans, &built, &mut extraction);
    crate::versions::draw_plan(snapshot, &built, &mut extraction);
    if !complete(snapshot, object.id, built.source_revision) {
        return Ok(Extraction::default());
    }
    if let Ok(mut memo) = MEMO.lock() {
        memo.retain(|(id, ..)| *id != object.id);
        if memo.len() >= MEMO_VIEWS {
            memo.remove(0);
        }
        memo.push((object.id, key, held, extraction.clone()));
    }
    Ok(extraction)
}

/// Moves what is drawn at the height 0 up by `level`.
fn lift(extraction: &mut Extraction, level: f64) {
    for item in &mut extraction.items {
        match item {
            RenderItem::Mesh(m) => m.origin.z += level,
            RenderItem::Lines(l) => l.origin.z += level,
            RenderItem::Curves(c) => c.origin.z += level,
            RenderItem::Image(i) | RenderItem::Surface(i) => i.mesh.origin.z += level,
        }
    }
}

/// Derives the rooms of `storey` and their solids, which the caches keep.
fn warm_rooms(snapshot: &Snapshot, storey: ObjectId, cancel: &Cancel) {
    for entry in archbuilder_model::room::of_storey(snapshot, storey) {
        if cancel.is_cancelled() {
            return;
        }
        let _ = archbuilder_model::room::shape(snapshot, &entry);
    }
}

/// The objects to extract again after a commit that changed anything but views (a view record
/// that changed is extracted as a changed object): the open views of the document, and every
/// storey, whose extraction derives its rooms on the workers. Their caches make a view or a
/// storey that nothing it reads changed cheap.
#[must_use]
pub fn dependents(snapshot: &Snapshot, changes: &Changes) -> Vec<ObjectId> {
    let Changes::Listed(by_type) = changes else {
        return Vec::new();
    };
    let other = by_type.iter().any(|(k, g)| {
        k.as_str() != PLAN_VIEW
            && (!g.created.is_empty()
                || !g.modified.is_empty()
                || !g.deleted.is_empty()
                || !g.recreated.is_empty())
    });
    if !other {
        // A change of view records alone still moves the revision: the open plan views extract
        // again, from the memo, so they are not left marked as updating.
        return crate::plan_state::open()
            .into_iter()
            .filter_map(|id| crate::plan_state::resolve(snapshot, id))
            .collect();
    }
    // The open sections and elevations are drawn from the model too.
    let mut out: Vec<ObjectId> = crate::plan_state::open()
        .into_iter()
        .filter_map(|id| {
            crate::plan_state::resolve(snapshot, id).or_else(|| {
                archbuilder_model::model_view::is_model_view(snapshot, id).then_some(id)
            })
        })
        .collect();
    out.extend(spatial::objects(snapshot, STOREY).iter().map(|s| s.id));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_translucent_fill_is_drawn_opaque_and_near_the_background() {
        let c = over_background(arc_base::Color::new(0.3, 0.3, 0.3, 0.22));
        assert!((c.a - 1.0).abs() < 1e-6 && c.r > BACKGROUND[0] && c.r < 0.1);
        let solid = arc_base::Color::new(0.5, 0.4, 0.3, 1.0);
        assert_eq!(over_background(solid), solid);
    }
}
