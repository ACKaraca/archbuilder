//! The tools of joins, cuts, corners and face regions in the window: the controller's side of
//! [`crate::geometry_tools`]. The tool decides; this passes it the pointer and the typed text,
//! runs the invocation it returns and says its notices.

use arc_app::shell::InteractionContext;
use arc_command::prompt::Prompt;
use arc_ui::egui::PointerButton;
use arc_ui::{PointerEvent, PointerKind};

use super::{PICK_PIXELS, WallInteraction};
use crate::geometry_tools::{Reply, command_of};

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

    /// The prompt of the tool while it runs.
    pub(super) fn geometry_prompt(&self) -> Option<Prompt> {
        self.geometry.prompt()
    }

    /// The pointer while a tool runs: a move shows what a click would take, a click takes it.
    pub(super) fn geometry_pointer(
        &mut self,
        cx: &InteractionContext<'_>,
        event: &PointerEvent,
    ) -> Option<bool> {
        // The overlaps of the document are hatched whether a tool runs or not.
        if let Ok(document) = cx.document() {
            self.geometry.watch(&document.snapshot());
        }
        if !self.geometry.running() {
            return None;
        }
        let (Some(model), Ok(document)) = (event.model, cx.document()) else {
            return Some(false);
        };
        let snapshot = document.snapshot();
        let aperture = event
            .pixels_per_unit
            .filter(|p| *p > 0.0)
            .map_or(0.05, |p| PICK_PIXELS / p);
        match event.kind {
            PointerKind::Move => {
                self.geometry.hover(&snapshot, [model.x, model.y], aperture);
                Some(false)
            }
            PointerKind::Click if event.button == Some(PointerButton::Primary) => {
                let reply = self.geometry.click(&snapshot, [model.x, model.y], aperture);
                self.geometry_reply(cx, reply);
                Some(true)
            }
            _ => Some(false),
        }
    }

    /// A typed line or a chosen option while a tool runs; an empty line is Enter.
    pub(super) fn geometry_text(&mut self, cx: &InteractionContext<'_>, text: &str) {
        if let Ok(document) = cx.document() {
            let reply = self.geometry.text(&document.snapshot(), text);
            self.geometry_reply(cx, reply);
        }
    }

    fn geometry_reply(&mut self, cx: &InteractionContext<'_>, reply: Reply) {
        if let Some(notice) = reply.notice {
            self.say(cx, notice, &[]);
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
