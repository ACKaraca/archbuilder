//! The viewport panel, whose tab names what it shows: the 3D view, or the plan view with
//! its scale and detail level, or the saved 3D view, section or elevation with its scale. The viewport itself is the shell's.

use arc_app::shell::{Panel, PanelContext, ViewportPanel};
use arc_ui::egui::Ui;

/// A message of the application.
struct Message {
    message_id: &'static str,
}

const HEADER_3D: Message = Message {
    message_id: "ab-viewport-3d",
};
const HEADER_MODEL: Message = Message {
    message_id: "ab-viewport-model",
};
const HEADER_PLAN: Message = Message {
    message_id: "ab-viewport-plan",
};
const DETAILS: [(&str, Message); 3] = [
    (
        "coarse",
        Message {
            message_id: "ab-detail-level-coarse",
        },
    ),
    (
        "medium",
        Message {
            message_id: "ab-detail-level-medium",
        },
    ),
    (
        "fine",
        Message {
            message_id: "ab-detail-level-fine",
        },
    ),
];
const HEADER_UPDATING: Message = Message {
    message_id: "ab-viewport-updating",
};

/// The viewport with the name of its view.
pub struct HeaderViewport {
    inner: ViewportPanel,
    title: Option<String>,
}

impl HeaderViewport {
    /// A viewport whose clicks select through `select`.
    #[must_use]
    pub fn new(select: &str) -> Self {
        let mut inner = ViewportPanel::new();
        inner.commands.select = select.into();
        Self { inner, title: None }
    }
}

impl Panel for HeaderViewport {
    fn flush(&self) -> bool {
        true
    }

    fn title(&self) -> Option<String> {
        self.title.clone()
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        // The viewport's pointer events carry neither; the tab's controller reads them here.
        crate::interaction::note_window(
            f64::from(ui.ctx().pixels_per_point()),
            ui.input(|i| i.modifiers),
        );
        crate::component_picker::show(ui, cx);
        crate::color_legend::show(ui, cx);
        let text = cx.tab.and_then(|tab| {
            let snapshot = cx.app.tab(tab).ok()?.document().snapshot();
            let id = crate::plan_state::current_in(tab, &snapshot)?;
            let settings = archbuilder_model::view::settings_of(
                &snapshot,
                archbuilder_model::spatial::get(&snapshot, id)?.as_ref(),
            )?;
            let args = [
                ("name", arc_base::error::Value::Text(settings.name)),
                (
                    "scale",
                    arc_base::error::Value::Text(format!("{:.0}", settings.scale)),
                ),
                (
                    "detail",
                    arc_base::error::Value::Text(
                        DETAILS
                            .iter()
                            .find(|(name, _)| *name == settings.detail.name())
                            .and_then(|(_, m)| cx.localize.message(m.message_id, &[]))
                            .unwrap_or_else(|| settings.detail.name().to_owned()),
                    ),
                ),
            ];
            let title = cx.localize.message(HEADER_PLAN.message_id, &args)?;
            if crate::extract_view::is_regenerating(&snapshot, id) {
                let updating = cx.localize.message(HEADER_UPDATING.message_id, &[])?;
                Some(format!("{title} — {updating}"))
            } else {
                Some(title)
            }
        });
        // A saved 3D view, section or elevation is named with its scale.
        let text = text.or_else(|| {
            let tab = cx.tab?;
            let snapshot = cx.app.tab(tab).ok()?.document().snapshot();
            let id = crate::plan_state::model_in(tab, &snapshot)?;
            let settings = archbuilder_model::model_view::settings(&snapshot, id)?;
            let args = [
                ("name", arc_base::error::Value::Text(settings.name)),
                (
                    "scale",
                    arc_base::error::Value::Text(format!("{:.0}", settings.scale)),
                ),
            ];
            cx.localize.message(HEADER_MODEL.message_id, &args)
        });
        let text = text.unwrap_or_else(|| {
            cx.localize
                .message(HEADER_3D.message_id, &[])
                .unwrap_or_else(|| HEADER_3D.message_id.to_owned())
        });
        if self.title.as_deref() != Some(text.as_str()) {
            // The tab was drawn before the panel: it says so in the next frame.
            self.title = Some(text);
            ui.ctx().request_repaint();
        }
        self.inner.show(ui, cx);
    }
}
