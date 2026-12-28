//! The rubber band and the click of the views that show a drawing (plans, sections, elevations).
//! Such a view is one object of the scene, so the viewport cannot tell its elements apart: the
//! controller takes the press and selects from the drawing itself.

use crate::direct::DRAG_PIXELS;
use arc_app::shell::InteractionContext;
use arc_base::ObjectId;
use arc_base::math::Point3;
use arc_ui::egui::PointerButton;
use arc_ui::gesture::DRAG_THRESHOLD;
use arc_ui::{BandKind, Intent, PointerEvent, PointerKind, ProductOverlay};
use archbuilder_commands::structure::OBJECT_SELECT;
use archbuilder_model::{plan, spatial, types};

use super::WallInteraction;

/// A press in a drawing, dragged to a band once it leaves the click distance.
#[derive(Debug, Clone, Copy)]
pub(super) struct Drag {
    from: Point3,
    pixel: [f64; 2],
    to: Option<Point3>,
    kind: BandKind,
    mode: &'static str,
}

impl WallInteraction {
    /// The band while it is dragged.
    pub(super) fn band_overlay(&self) -> Option<ProductOverlay> {
        let drag = self.band?;
        Some(ProductOverlay::Band {
            start: drag.from,
            end: drag.to?,
            kind: drag.kind,
        })
    }

    /// The pointer over a drawing with no tool running. `None` leaves the event to the picking of
    /// the view.
    #[allow(clippy::too_many_lines, reason = "one arm per pointer event")]
    pub(super) fn band_pointer(
        &mut self,
        cx: &InteractionContext<'_>,
        event: &PointerEvent,
    ) -> Option<bool> {
        let view = self.habits.plan.or(self.habits.model)?;
        let primary = event.button == Some(PointerButton::Primary);
        let secondary = event.button == Some(PointerButton::Secondary);
        match event.kind {
            PointerKind::Press if primary => {
                let document = cx.document().ok()?;
                if self.habits.plan.is_none()
                    && !archbuilder_model::drawing::is_drawable(&document.snapshot(), view)
                {
                    return None;
                }
                self.band = Some(Drag {
                    from: self.under(event)?,
                    pixel: event.pixel,
                    to: None,
                    kind: BandKind::Window,
                    mode: self.pick_mode(event),
                });
                Some(true)
            }
            PointerKind::Move => {
                self.band?;
                let at = self.under(event);
                let drag = self.band.as_mut()?;
                let (dx, dy) = (
                    event.pixel[0] - drag.pixel[0],
                    event.pixel[1] - drag.pixel[1],
                );
                if drag.to.is_some() || dx.hypot(dy) > DRAG_PIXELS {
                    drag.to = at.or(drag.to);
                    drag.kind = if dx < 0.0 {
                        BandKind::Crossing
                    } else {
                        BandKind::Window
                    };
                    self.pick_hover.clear();
                }
                Some(true)
            }
            PointerKind::Press if secondary && self.band.is_some() => {
                self.band = None;
                self.no_menu = true;
                Some(true)
            }
            PointerKind::Release if primary => {
                let drag = self.band.take()?;
                let Some(to) = drag.to else {
                    // Short of a band but beyond the viewport's click travel: the click is here.
                    let (dx, dy) = (
                        event.pixel[0] - drag.pixel[0],
                        event.pixel[1] - drag.pixel[1],
                    );
                    if dx.hypot(dy) <= DRAG_THRESHOLD {
                        return None;
                    }
                    let click = PointerEvent {
                        kind: PointerKind::Click,
                        ..*event
                    };
                    return self.band_pointer(cx, &click);
                };
                let found = self.in_drawing(cx, view, [drag.from, to], drag.kind)?;
                // As in the 3D view: an empty band clears, unless it adds.
                if !found.is_empty() || drag.mode == "replace" {
                    let gesture = match drag.kind {
                        BandKind::Window => "window",
                        BandKind::Crossing => "crossing",
                    };
                    cx.ask(select(&found, drag.mode, gesture));
                }
                Some(true)
            }
            // A click in a section takes what its drawing has there; a plan has its own picking.
            // The viewport reports a secondary button by its press alone.
            PointerKind::Click | PointerKind::Press
                if (secondary || primary && event.kind == PointerKind::Click)
                    && self.habits.plan.is_none() =>
            {
                let at = self.under(event)?;
                let mut found = self.drawn_at(cx, view, at)?;
                if found.is_empty() {
                    // Between the lines: the level or the face that shows there.
                    let snapshot = cx.document().ok()?.snapshot();
                    let reach = super::PICK_PIXELS / self.ppu.max(1.0e-6);
                    found.extend(spatial::get(&snapshot, view).and_then(|object| {
                        crate::section_view::pick(&snapshot, &object, at, reach, cx.language())
                    }));
                }
                let mode = self.pick_mode(event);
                let id = found.first();
                if secondary {
                    // The menu that opens is the menu of what is under the pointer.
                    if let Some(id) = id.filter(|id| !cx.selection().contains(id)) {
                        cx.ask(select(&[*id], "replace", "click"));
                    }
                    return Some(false);
                }
                if id.is_some() || mode == "replace" {
                    let ids: Vec<ObjectId> = id.into_iter().copied().collect();
                    cx.ask(select(&ids, mode, "click"));
                }
                Some(true)
            }
            PointerKind::Click if primary => {
                // The press was not the viewport's, so a click beside everything clears here.
                if !self.pick_idle(cx, event) && self.pick_mode(event) == "replace" {
                    cx.ask(select(&[], "replace", "click"));
                }
                Some(true)
            }
            _ => None,
        }
    }

    /// The point under the pointer: in a view from the side on the plane of its line, which the
    /// tools never see because they place on levels.
    fn under(&self, event: &PointerEvent) -> Option<Point3> {
        event.model.or(self.side_point)
    }

    /// What the drawing of `view` has at `at`, a door or window before the wall whose edge it
    /// shares.
    pub(super) fn drawn_at(
        &self,
        cx: &InteractionContext<'_>,
        view: ObjectId,
        at: Point3,
    ) -> Option<Vec<ObjectId>> {
        let reach = super::PICK_PIXELS / self.ppu.max(1.0e-6);
        let camera = cx.camera();
        let off = (camera.right() + camera.up()) * reach;
        let mut found = self.in_drawing(cx, view, [at - off, at + off], BandKind::Crossing)?;
        let snapshot = cx.document().ok()?.snapshot();
        found.sort_by_key(|id| {
            let kind = spatial::type_of(&snapshot, *id);
            !matches!(kind.as_deref(), Some(types::DOOR | types::WINDOW))
        });
        Some(found)
    }

    /// The objects between two corners, given in the world, of the drawing of `view`: elements,
    /// or annotations where no element is taken (one edit never changes both).
    fn in_drawing(
        &self,
        cx: &InteractionContext<'_>,
        view: ObjectId,
        corners: [Point3; 2],
        kind: BandKind,
    ) -> Option<Vec<ObjectId>> {
        let snapshot = cx.document().ok()?.snapshot();
        let (right, up) = (cx.camera().right(), cx.camera().up());
        let flat = |p: Point3| [p.coords.dot(&right), p.coords.dot(&up)];
        let [a, b] = corners.map(flat);
        let band = (
            [a[0].min(b[0]), a[1].min(b[1])],
            [a[0].max(b[0]), a[1].max(b[1])],
        );
        let crossing = kind == BandKind::Crossing;
        if self.habits.plan.is_some() {
            let built = crate::plan_state::peek(&snapshot, view)?;
            let to = |p: [f64; 2]| flat(Point3::new(p[0], p[1], built.level));
            let mut found = plan::in_band(&built.model_results(), &to, band, crossing);
            // The outline of a room is the faces of its walls: a band over a wall takes the wall.
            let room =
                |id: &ObjectId| spatial::type_of(&snapshot, *id).as_deref() == Some(types::ROOM);
            if crossing && !found.iter().all(room) {
                found.retain(|id| !room(id));
            }
            if found.is_empty() {
                found =
                    crate::annotation_tool::annotations_in(&snapshot, view, &to, band, crossing);
            }
            return Some(found);
        }
        let object = spatial::get(&snapshot, view)?;
        let settings = archbuilder_model::model_view::ModelView::from_values(&object.values)?;
        let world = crate::extract_model_view::world_of(&settings)?;
        let drawing = plan::build_vertical(
            &snapshot,
            &object,
            &crate::plan_state::filter(view),
            &arc_base::Cancel::new(),
        )?;
        Some(plan::in_band(
            &[drawing.as_ref()],
            &|p| flat(world(p)),
            band,
            crossing,
        ))
    }
}

pub(super) fn select(ids: &[ObjectId], mode: &str, gesture: &str) -> Intent {
    Intent::new(OBJECT_SELECT)
        .with(
            "objects",
            ids.iter().map(ToString::to_string).collect::<Vec<_>>(),
        )
        .with("mode", mode)
        .with("gesture", gesture)
}
