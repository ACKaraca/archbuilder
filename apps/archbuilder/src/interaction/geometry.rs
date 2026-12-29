//! The tools of joins, cuts, corners and face regions in the window: the controller's side of
//! [`crate::geometry_tools`]. The tool decides; this passes it the pointer and the typed text,
//! runs the invocation it returns and says its notices.

use arc_app::shell::InteractionContext;
use arc_command::prompt::Prompt;
use arc_ui::egui::PointerButton;
use arc_ui::{PointerEvent, PointerKind};

use super::{PICK_PIXELS, WallInteraction};
use crate::geometry_tools::{Reply, Scene, command_of};
use crate::line_tool::Drawn;

impl WallInteraction {
    /// Starts the tool of `command` when it is one of joins, cuts, corners or face regions.
    pub(super) fn geometry_start(&mut self, cx: &InteractionContext<'_>, command: &str) -> bool {
        let (Some(command), Ok(document)) = (command_of(command), cx.document()) else {
            return false;
        };
        self.stop_all();
        let reply = self
            .geometry
            .start(command, &document.snapshot(), cx.selection());
        self.geometry_reply(cx, reply);
        true
    }

    /// Each frame: the tool looks again at what was picked when the document or the view is
    /// another, so that after an undo its prompt never names a body that is gone, also while
    /// the pointer rests.
    pub(super) fn geometry_frame(&mut self, cx: &InteractionContext<'_>) {
        let Ok(document) = cx.document() else {
            return;
        };
        let snapshot = document.snapshot();
        // The overlaps of the document are hatched whether a tool runs or not, where the open
        // view shows both bodies: in a plan what its drawing has, and nothing hidden for the
        // moment.
        let plan = self.habits.plan;
        let built = plan.and_then(|view| crate::plan_state::peek(&snapshot, view));
        let drawn = plan.map(|_| self.geometry.drawn(built.as_ref()));
        let vis = &self.habits.vis;
        let shown =
            |id| vis.shows(&snapshot, id) && drawn.as_ref().is_none_or(|set| set.contains(&id));
        self.geometry.see(&snapshot, &shown);
        if !self.geometry.running() {
            return;
        }
        let scene = Scene {
            view: plan,
            storey: None,
            under: None,
            shown: &|id| vis.shows(&snapshot, id),
        };
        self.geometry.watch(&snapshot, &scene);
    }

    /// The prompt of the tool while it runs.
    pub(super) fn geometry_prompt(&self) -> Option<Prompt> {
        self.geometry.prompt()
    }

    /// The pointer while a tool runs: a move shows what a click would take, a click takes it, a
    /// right click steps back once and opens no menu.
    pub(super) fn geometry_pointer(
        &mut self,
        cx: &InteractionContext<'_>,
        event: &PointerEvent,
    ) -> Option<bool> {
        if !self.geometry.running() {
            return None;
        }
        if event.kind == PointerKind::Press && event.button == Some(PointerButton::Secondary) {
            return Some(self.geometry.right_click());
        }
        let (Some(model), Ok(document)) = (event.model, cx.document()) else {
            return Some(false);
        };
        let snapshot = document.snapshot();
        let aperture = event
            .pixels_per_unit
            .filter(|p| *p > 0.0)
            .map_or(0.05, |p| PICK_PIXELS / p);
        if self.geometry.on_lines() {
            return Some(self.line_pointer(cx, event, model, aperture));
        }
        let plan = self.habits.plan;
        // In a 3D view the element the view ray meets, at the point it meets it.
        let drawing = self
            .habits
            .model
            .is_some_and(|view| archbuilder_model::drawing::is_drawable(&snapshot, view));
        let solid = plan.is_none() && !drawing;
        let seen = solid
            .then(|| self.first_seen(cx, &snapshot, model))
            .flatten();
        let at = seen.map_or([model.x, model.y], |(_, p)| [p[0], p[1]]);
        let hit = seen.and_then(|(id, _)| archbuilder_model::spatial::get(&snapshot, id));
        // A corner is picked by a point near it, and a face lies beside its line.
        let aperture = aperture
            + hit
                .as_ref()
                .and_then(|o| archbuilder_model::wall::Wall::from_values(&o.values))
                .map_or(0.0, |w| w.thickness / 2.0);
        // Only what the open view shows: in a plan view what its drawing has under the pointer.
        let under = match plan {
            Some(view) => Some(super::plan_candidates(&snapshot, view, at, aperture, &[])),
            None => solid.then(|| seen.map(|(id, _)| id).into_iter().collect()),
        };
        let vis = &self.habits.vis;
        let shown = |id| vis.shows(&snapshot, id);
        let scene = Scene {
            view: plan,
            storey: plan
                .and_then(|view| crate::plan_state::storey_of(&snapshot, view))
                .map(|(storey, _)| storey)
                .or_else(|| hit.as_ref().and_then(|o| o.header.owner)),
            under: under.as_deref(),
            shown: &shown,
        };
        match event.kind {
            PointerKind::Move => {
                self.geometry.hover(&snapshot, at, aperture, &scene);
                // The reason of a refusal is written at the pointer, in one line.
                if self.geometry.refused().is_some() {
                    let _loaded = self.localizer(cx.language()).is_some();
                }
                let messages = self.messages.as_ref().map(|(_, l)| l);
                let reason = self.geometry.refused().map(|(error, _)| {
                    messages.map_or_else(|| error.code().to_owned(), |l| l.format_error(error).text)
                });
                if let Some(text) = reason {
                    self.geometry.say_at(at, text);
                }
                Some(false)
            }
            PointerKind::Click if event.button == Some(PointerButton::Primary) => {
                let reply = self.geometry.click(&snapshot, at, aperture, &scene);
                self.geometry_reply(cx, reply);
                Some(true)
            }
            _ => Some(false),
        }
    }

    /// The pointer of the tool of single lines at the model point `model`; true for a click.
    fn line_pointer(
        &mut self,
        cx: &InteractionContext<'_>,
        event: &PointerEvent,
        model: arc_base::math::Point3,
        aperture: f64,
    ) -> bool {
        let click = event.kind == PointerKind::Click;
        if !(event.kind == PointerKind::Move
            || (click && event.button == Some(PointerButton::Primary)))
        {
            return false;
        }
        let Ok(document) = cx.document() else {
            return false;
        };
        let snapshot = document.snapshot();
        let drawn = self
            .habits
            .plan
            .or(self.habits.model)
            .and_then(|view| Drawn::of(&snapshot, view, self.habits.plan.is_some()));
        let at = drawn.as_ref().map_or([model.x, model.y], |d| d.at(model));
        let vis = &self.habits.vis;
        let shown = |id| vis.shows(&snapshot, id);
        let reply = self
            .geometry
            .line_pointer(drawn.as_ref(), (at, aperture), &shown, click);
        self.geometry_reply(cx, reply);
        click
    }

    /// A typed line or a chosen option while a tool runs; an empty line is Enter.
    pub(super) fn geometry_text(&mut self, cx: &InteractionContext<'_>, text: &str) {
        if let Ok(document) = cx.document() {
            let snapshot = document.snapshot();
            let plan = self.habits.plan;
            let vis = &self.habits.vis;
            let shown = |id| vis.shows(&snapshot, id);
            let scene = Scene {
                view: plan,
                storey: None,
                under: None,
                shown: &shown,
            };
            let reply = self.geometry.text(&snapshot, text, &scene);
            self.geometry_reply(cx, reply);
        }
    }

    fn geometry_reply(&mut self, cx: &InteractionContext<'_>, reply: Reply) {
        if let Some(notice) = reply.notice {
            self.say(cx, notice, &[]);
        }
        if let Some(error) = reply.refused {
            self.notice_error(cx, &error);
        }
        if let Some(mut invocation) = reply.run {
            invocation.seed = self.next_seed();
            match cx.invoke(invocation) {
                Ok(_) => self.after_command(cx),
                Err(error) => self.notice_error(cx, &error),
            }
        }
    }
}
