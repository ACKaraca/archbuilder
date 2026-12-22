//! The coordination panel: the issues of the model. A double click on one frames its elements;
//! each can be closed, reopened and deleted, and new ones come from a clash check or the selection.

use arc_app::shell::{Action, Panel, PanelContext};
use arc_ui::egui::{self, Ui};
use arc_ui::{Intent, Localize};
use archbuilder_io::issue::{ISSUE_CREATE, ISSUE_DELETE, ISSUE_FROM_CLASHES, ISSUE_SET};
use archbuilder_model::spatial;
use archbuilder_model::types::{self, ISSUE, issue as field};

use crate::properties::kit::{self, Row};
use crate::shortcuts::ui::ZOOM_TO;

/// A message of the application.
struct Message {
    message_id: &'static str,
}

const EMPTY: Message = Message {
    message_id: "ab-issues-empty",
};
const EMPTY_HINT: Message = Message {
    message_id: "ab-issues-empty-hint",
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
    fn flush(&self) -> bool {
        true
    }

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
        let issues = spatial::objects(&snapshot, ISSUE);
        let title = &mut self.title;
        let mut check = false;
        let mut new = false;
        kit::header(
            ui,
            |ui| check = kit::action(ui, "clash", &say(localize, &CHECK), true).clicked(),
            |ui| {
                let wide = ui.available_width() - ui.spacing().interact_size.x * 3.0;
                ui.add(
                    kit::edit(title)
                        .hint_text(say(localize, &NEW_TITLE))
                        .desired_width(wide.clamp(80.0, 320.0)),
                );
                let typed = !title.trim().is_empty();
                new = kit::action(ui, "plus", &say(localize, &NEW), typed).clicked();
            },
        );
        if check {
            run.push(Intent::new(ISSUE_FROM_CLASHES));
        }
        if new {
            run.push(Intent::new(ISSUE_CREATE).with("title", std::mem::take(title)));
        }
        if issues.is_empty() {
            let hint = say(localize, &EMPTY_HINT);
            kit::empty(ui, &say(localize, &EMPTY), &hint, None);
        }
        egui::ScrollArea::vertical()
            .id_salt("ab-issues")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for o in &issues {
                    let id = o.id.to_string();
                    let closed = types::text(&o.values, field::STATUS) == Some("closed");
                    let row = Row {
                        label: types::text(&o.values, field::NAME).unwrap_or_default(),
                        note: types::text(&o.values, field::NOTE).unwrap_or_default(),
                        icon: Some(if closed { "success" } else { "issues" }),
                        tint: (!closed).then_some(cx.colors.warning),
                        faint: closed,
                        ..Row::default()
                    };
                    let response = kit::row(ui, &row, |ui| {
                        if kit::delete(ui, &say(localize, &DELETE), true).clicked() {
                            run.push(Intent::new(ISSUE_DELETE).with("issue", id.clone()));
                        }
                        let (label, icon, to) = if closed {
                            (&REOPEN, "undo", "open")
                        } else {
                            (&CLOSE, "check", "closed")
                        };
                        if kit::tool(ui, icon, &say(localize, label), true).clicked() {
                            run.push(
                                Intent::new(ISSUE_SET)
                                    .with("issue", id.clone())
                                    .with("status", to),
                            );
                        }
                    });
                    if response.double_clicked() {
                        zoom = Some(archbuilder_io::issue::elements_of(&o.values));
                    }
                }
                if !issues.is_empty() {
                    kit::padded(ui, |ui| kit::muted(ui, say(localize, &HINT)));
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
