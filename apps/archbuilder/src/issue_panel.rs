//! The coordination panel: the issues of the model. A double click on one frames its elements;
//! each can be closed, reopened and deleted, and new ones come from a clash check or the selection.

use arc_app::shell::{Action, Panel, PanelContext};
use arc_ui::egui::{self, RichText, Ui};
use arc_ui::{Intent, Localize};
use archbuilder_io::issue::{ISSUE_CREATE, ISSUE_DELETE, ISSUE_FROM_CLASHES, ISSUE_SET};
use archbuilder_model::spatial;
use archbuilder_model::types::{self, ISSUE, issue as field};

use crate::shortcuts::ui::ZOOM_TO;

/// A message of the application.
struct Message {
    message_id: &'static str,
}

const EMPTY: Message = Message {
    message_id: "ab-issues-empty",
};
const HINT: Message = Message {
    message_id: "ab-issues-hint",
};
const CHECK: Message = Message {
    message_id: "ab-issues-check",
};
const NEW: Message = Message {
    message_id: "ab-issues-new",
};
const NEW_TITLE: Message = Message {
    message_id: "ab-issues-new-title",
};
const CLOSE: Message = Message {
    message_id: "ab-issues-close",
};
const REOPEN: Message = Message {
    message_id: "ab-issues-reopen",
};
const DELETE: Message = Message {
    message_id: "ab-issues-delete",
};

fn say(localize: &dyn Localize, message: &Message) -> String {
    localize
        .message(message.message_id, &[])
        .unwrap_or_else(|| message.message_id.to_owned())
}

/// The panel.
#[derive(Default)]
pub struct IssuePanel {
    /// The title typed for a new issue.
    title: String,
}

impl Panel for IssuePanel {
    fn show(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let Some(tab_id) = cx.tab else {
            return;
        };
        let Ok(tab) = cx.app.tab(tab_id) else {
            return;
        };
        let snapshot = tab.document().snapshot();
        let localize = cx.localize;
        let mut run: Vec<Intent> = Vec::new();
        let mut zoom = None;
        ui.horizontal(|ui| {
            if ui.button(say(localize, &CHECK)).clicked() {
                run.push(Intent::new(ISSUE_FROM_CLASHES));
            }
            ui.add(
                egui::TextEdit::singleline(&mut self.title)
                    .hint_text(say(localize, &NEW_TITLE))
                    .desired_width(220.0),
            );
            let typed = !self.title.trim().is_empty();
            if ui
                .add_enabled(typed, egui::Button::new(say(localize, &NEW)))
                .clicked()
            {
                run.push(Intent::new(ISSUE_CREATE).with("title", std::mem::take(&mut self.title)));
            }
        });
        let issues = spatial::objects(&snapshot, ISSUE);
        if issues.is_empty() {
            ui.label(say(localize, &EMPTY));
        } else {
            ui.label(RichText::new(say(localize, &HINT)).weak());
        }
        egui::ScrollArea::vertical()
            .id_salt("ab-issues")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for o in &issues {
                    let id = o.id.to_string();
                    let closed = types::text(&o.values, field::STATUS) == Some("closed");
                    let mut title =
                        RichText::new(types::text(&o.values, field::NAME).unwrap_or_default());
                    if closed {
                        title = title.strikethrough().weak();
                    }
                    ui.horizontal(|ui| {
                        let row = ui.selectable_label(false, title);
                        if row.double_clicked() {
                            zoom = Some(archbuilder_io::issue::elements_of(&o.values));
                        }
                        if let Some(note) =
                            types::text(&o.values, field::NOTE).filter(|n| !n.is_empty())
                        {
                            row.on_hover_text(note);
                        }
                        let (label, to) = if closed {
                            (&REOPEN, "open")
                        } else {
                            (&CLOSE, "closed")
                        };
                        if ui.small_button(say(localize, label)).clicked() {
                            run.push(
                                Intent::new(ISSUE_SET)
                                    .with("issue", id.clone())
                                    .with("status", to),
                            );
                        }
                        if ui.small_button(say(localize, &DELETE)).clicked() {
                            run.push(Intent::new(ISSUE_DELETE).with("issue", id.clone()));
                        }
                    });
                }
            });
        cx.actions.extend(run.into_iter().map(Action::Intent));
        if let Some(objects) = zoom.filter(|o| !o.is_empty()) {
            // Handed to the controller as a toolbar button does it, which the history leaves out.
            cx.actions.push(Action::Line(arc_ui::LineAction::Invoke(
                Intent::new(ZOOM_TO).with(
                    "objects",
                    objects.iter().map(ToString::to_string).collect::<Vec<_>>(),
                ),
            )));
        }
    }
}
