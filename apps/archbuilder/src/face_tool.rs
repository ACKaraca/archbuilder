//! Setting the work plane by clicking: a face of an element, highlighted under the pointer, or
//! an element for the plane it keeps.

use std::cell::RefCell;
use std::rc::Rc;

use arc_base::ObjectId;
use arc_base::math::Point3;
use arc_doc::Snapshot;
use arc_geom::Polyhedron;
use arc_ui::{Intent, OverlayColor, PointerEvent, PointerKind, ProductOverlay};
use archbuilder_commands::datum::WORK_PLANE_SET;
use archbuilder_model::datum::{self, FaceSide};
use archbuilder_model::face_pick::{self, FaceHit};
use archbuilder_model::{plan, spatial, types};

/// What a click takes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Take {
    /// The plane of the face under the pointer.
    Face,
    /// The plane the clicked element keeps.
    Element,
}

type Solids = Rc<Vec<(ObjectId, Polyhedron)>>;

#[derive(Default)]
struct Tool {
    take: Option<Take>,
    /// The solids of the document at a revision.
    solids: Option<(u64, Solids)>,
    hover: Option<Vec<[f64; 3]>>,
    /// A click that hit no solid: the element it selects is taken.
    waiting: bool,
}

thread_local! {
    static TOOL: RefCell<Tool> = RefCell::new(Tool::default());
}

/// Waits for a click.
pub fn start(take: Take) {
    TOOL.with_borrow_mut(|t| {
        t.take = Some(take);
        t.hover = None;
        t.waiting = false;
    });
}

/// Ends the tool; whether it was running.
pub fn stop() -> bool {
    TOOL.with_borrow_mut(|t| {
        t.hover = None;
        t.waiting = false;
        t.take.take().is_some()
    })
}

/// Whether a click is awaited.
pub fn active() -> bool {
    TOOL.with_borrow(|t| t.take.is_some())
}

/// The outline of the face under the pointer.
pub fn overlays() -> Option<ProductOverlay> {
    TOOL.with_borrow(|t| {
        let ring = t.hover.as_ref()?;
        let points = ring
            .iter()
            .chain(ring.first())
            .map(|p| Point3::new(p[0], p[1], p[2]))
            .collect();
        Some(
            ProductOverlay::Path {
                points,
                dashed: false,
            }
            .colored(OverlayColor::Accent),
        )
    })
}

/// The set command of a hit face. A wall clicked from above in a plan gives the side face the
/// pointer is nearer to.
fn face_intent(snapshot: &Snapshot, hit: &FaceHit, at: Point3, in_plan: bool) -> Option<Intent> {
    let set = Intent::new(WORK_PLANE_SET);
    let element = hit.element.to_string();
    if let Some(side) = face_pick::side_of(snapshot, hit) {
        return Some(set.with("element", element).with("face", side.name()));
    }
    if in_plan
        && hit.normal[2] > 0.9
        && spatial::type_of(snapshot, hit.element).as_deref() == Some(types::WALL)
    {
        let wall = spatial::get(snapshot, hit.element)?;
        let away = |side| {
            datum::face_plane(snapshot, &wall, side).map_or(f64::INFINITY, |p| {
                ((at.x - p.origin[0]) * p.normal[0] + (at.y - p.origin[1]) * p.normal[1]).abs()
            })
        };
        let side = if away(FaceSide::Exterior) <= away(FaceSide::Interior) {
            FaceSide::Exterior
        } else {
            FaceSide::Interior
        };
        return Some(set.with("element", element).with("face", side.name()));
    }
    let points = face_pick::three_points(&hit.outline)?;
    Some(set.with("points", serde_json::json!(points)))
}

fn element_intent(snapshot: &Snapshot, element: ObjectId) -> Option<Intent> {
    let plane = face_pick::plane_of_element(snapshot, element)?;
    Some(Intent::new(WORK_PLANE_SET).with("target", plane.to_string()))
}

/// Handles a pointer event while the tool runs: whether it is taken, and the command of a click.
pub fn pointer(
    snapshot: &Snapshot,
    event: &PointerEvent,
    ray: Option<([f64; 3], [f64; 3])>,
    selected: Option<ObjectId>,
    in_plan: bool,
    hidden: &[ObjectId],
) -> Option<(bool, Option<Intent>)> {
    TOOL.with_borrow_mut(|t| {
        let take = t.take?;
        if t.waiting
            && event.kind == PointerKind::Move
            && let Some(made) = selected.and_then(|id| element_intent(snapshot, id))
        {
            (t.take, t.waiting) = (None, false);
            return Some((true, Some(made)));
        }
        let revision = snapshot.revision();
        let solids = match &t.solids {
            Some((at, solids)) if *at == revision => Rc::clone(solids),
            _ => {
                let solids = Rc::new(plan::element_solids(snapshot));
                t.solids = Some((revision, Rc::clone(&solids)));
                solids
            }
        };
        let hit = ray.and_then(|(o, d)| {
            let seen = solids.iter().filter(|s| !hidden.contains(&s.0));
            face_pick::ray_face(seen, o, d)
        });
        if event.kind == PointerKind::Move {
            t.hover = hit.map(|h| h.outline);
            return Some((true, None));
        }
        let primary = event.button == Some(arc_ui::egui::PointerButton::Primary);
        if event.kind != PointerKind::Click || !primary {
            return Some((false, None));
        }
        let made = match take {
            Take::Face => hit
                .zip(event.model)
                .and_then(|(h, at)| face_intent(snapshot, &h, at, in_plan)),
            Take::Element => hit.and_then(|h| element_intent(snapshot, h.element)),
        };
        if made.is_some() {
            (t.take, t.hover) = (None, None);
        } else if take == Take::Element {
            // A line has no solid: the click selects it, and the next move takes it.
            t.waiting = true;
            return Some((false, None));
        }
        Some((true, made))
    })
}
