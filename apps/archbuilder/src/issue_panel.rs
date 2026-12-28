//! The coordination panel: the issues of the model. A double click on one frames its elements;
//! each can be closed, accepted, reopened and deleted, and new ones come from a clash check or the
//! selection. Clashes with one element in common stand together under it.

use arc_app::shell::{Action, Panel, PanelContext};
use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};
use arc_ui::egui::{self, Ui};
use arc_ui::{Intent, Localize};
use archbuilder_io::issue::{ISSUE_CREATE, ISSUE_DELETE, ISSUE_FROM_CLASHES, ISSUE_SET};
use archbuilder_model::spatial;
use archbuilder_model::types::{self, ISSUE, issue as field};
use std::sync::Arc;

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

const ACCEPT: Message = Message {
    message_id: "ab-issues-accept",
};
const ALL: Message = Message {
    message_id: "ab-issues-all",
};
const SETUP: Message = Message {
    message_id: "ab-issues-setup",
};
const BETWEEN: Message = Message {
    message_id: "ab-issues-between",
};
const CLEARANCE: Message = Message {
    message_id: "ab-issues-clearance",
};
const TOUCHING: Message = Message {
    message_id: "ab-issues-overlaps-only",
};

/// What a check looks at: its name and the element kinds of the two sides, all kinds when a side
/// names none.
type Check = (Message, &'static [&'static str], &'static [&'static str]);

const STRUCTURE: &[&str] = &["column", "beam", "foundation", "truss", "beam_system"];
const CHECKS: [Check; 5] = [
    (
        Message {
            message_id: "ab-issues-check-all",
        },
        &[],
        &[],
    ),
    (
        Message {
            message_id: "ab-issues-check-structure",
        },
        &["run"],
        STRUCTURE,
    ),
    (
        Message {
            message_id: "ab-issues-check-building",
        },
        &["run"],
        &[
            "wall", "floor", "roof", "ceiling", "door", "window", "stair",
        ],
    ),
    (
        Message {
            message_id: "ab-issues-check-services",
        },
        &["run"],
        &["run"],
    ),
    (
        Message {
            message_id: "ab-issues-check-links",
        },
        &["link"],
        &[],
    ),
];
/// The clearances to choose from, in centimeters.
const CLEARANCES: [f64; 5] = [0.0, 2.5, 5.0, 10.0, 20.0];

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
    /// The chosen one of [`CHECKS`].
    check: usize,
    /// The chosen one of [`CLEARANCES`].
    clearance: usize,
    /// Whether the closed and accepted issues are listed too.
    all: bool,
    /// The groups as they were last worked out.
    groups: Option<(Snapshot, bool, Vec<Group>)>,
}

/// Issues that go together, under the element they have in common.
type Group = (Option<ObjectId>, Vec<Arc<Object>>);

/// The issues of `snapshot` in their groups; only the open ones unless `all`.
fn grouped(snapshot: &Snapshot, all: bool) -> Vec<Group> {
    let (found, noted): (Vec<_>, Vec<_>) = spatial::objects(snapshot, ISSUE)
        .into_iter()
        .filter(|o| all || is_open(o))
        .partition(|o| {
            types::text(&o.values, field::SOURCE).is_some_and(|s| s.starts_with("clash "))
        });
    let ids: Vec<_> = found
        .iter()
        .map(|o| (o.id, archbuilder_io::issue::elements_of(&o.values)))
        .collect();
    let mut out = vec![(None, noted)];
    for (element, issues) in archbuilder_io::issue::groups(&ids) {
        let issues = issues
            .iter()
            .filter_map(|id| found.iter().find(|o| o.id == *id).cloned())
            .collect();
        out.push((element, issues));
    }
    out.retain(|(_, issues)| !issues.is_empty());
    out
}

fn is_open(o: &Object) -> bool {
    !matches!(
        types::text(&o.values, field::STATUS),
        Some("closed" | "accepted")
    )
}

impl IssuePanel {
    /// The form of the check: what it looks at and how near. Radio buttons, because a list that
    /// drops down closes the form it stands in.
    fn setup(&mut self, ui: &mut Ui, localize: &dyn Localize) {
        kit::muted(ui, say(localize, &BETWEEN));
        for (k, (name, ..)) in CHECKS.iter().enumerate() {
            ui.radio_value(&mut self.check, k, say(localize, name));
        }
        ui.separator();
        kit::muted(ui, say(localize, &CLEARANCE));
        for (k, v) in CLEARANCES.iter().enumerate() {
            let text = if *v > 0.0 {
                format!("{v} cm")
            } else {
                say(localize, &TOUCHING)
            };
            ui.radio_value(&mut self.clearance, k, text);
        }
    }

    /// The check as it is set up.
    fn intent(&self) -> Intent {
        let mut intent = Intent::new(ISSUE_FROM_CLASHES);
        if let Some((_, first, second)) = CHECKS.get(self.check) {
            for (name, kinds) in [("first", first), ("second", second)] {
                if !kinds.is_empty() {
                    intent = intent.with(name, kinds.to_vec());
                }
            }
        }
        match CLEARANCES.get(self.clearance) {
            Some(v) if *v > 0.0 => intent.with("clearance", v / 100.0),
            _ => intent,
        }
    }
}

/// The row of one issue with its buttons.
fn issue_row(
    ui: &mut Ui,
    o: &Object,
    depth: u8,
    warning: egui::Color32,
    localize: &dyn Localize,
    run: &mut Vec<Intent>,
) -> egui::Response {
    let id = o.id.to_string();
    let status = types::text(&o.values, field::STATUS).unwrap_or_default();
    let open = is_open(o);
    let row = Row {
        label: types::text(&o.values, field::NAME).unwrap_or_default(),
        note: types::text(&o.values, field::NOTE).unwrap_or_default(),
        icon: Some(match status {
            "closed" => "success",
            "accepted" => "pin",
            _ => "issues",
        }),
        tint: open.then_some(warning),
        faint: !open,
        depth,
        ..Row::default()
    };
    let set = |to: &str| {
        Intent::new(ISSUE_SET)
            .with("issue", id.clone())
            .with("status", to)
    };
    ui.push_id(o.id, |ui| {
        kit::row(ui, &row, |ui| {
            if kit::delete(ui, &say(localize, &DELETE), true).clicked() {
                run.push(Intent::new(ISSUE_DELETE).with("issue", id.clone()));
            }
            if open {
                if kit::tool(ui, "check", &say(localize, &CLOSE), true).clicked() {
                    run.push(set("closed"));
                }
                if kit::tool(ui, "pin", &say(localize, &ACCEPT), true).clicked() {
                    run.push(set("accepted"));
                }
            } else if kit::tool(ui, "undo", &say(localize, &REOPEN), true).clicked() {
                run.push(set("open"));
            }
        })
    })
    .inner
}

/// The row over the issues that have `element` in common; whether it is open.
fn group_row(
    ui: &mut Ui,
    snapshot: &Snapshot,
    element: ObjectId,
    issues: &[Arc<Object>],
    localize: &dyn Localize,
    run: &mut Vec<Intent>,
) -> (bool, egui::Response) {
    let object = spatial::get(snapshot, element);
    let kind = spatial::type_of(snapshot, element).unwrap_or_default();
    let name = object
        .as_ref()
        .and_then(|o| types::text(&o.values, 0))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| kind.trim_start_matches("archbuilder."));
    let head = Row {
        label: name,
        icon: Some(kit::element_icon(&kind)),
        note: &issues.len().to_string(),
        strong: true,
        ..Row::default()
    };
    let open: Vec<String> = issues
        .iter()
        .filter(|o| is_open(o))
        .map(|o| o.id.to_string())
        .collect();
    kit::group(ui, &element.to_string(), head, false, |ui| {
        if !open.is_empty() && kit::tool(ui, "pin", &say(localize, &ACCEPT), true).clicked() {
            run.push(
                Intent::new(ISSUE_SET)
                    .with("issues", open)
                    .with("status", "accepted"),
            );
        }
    })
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
        let any = !spatial::objects(&snapshot, ISSUE).is_empty();
        let mut title = std::mem::take(&mut self.title);
        let mut check = false;
        let mut new = false;
        kit::header(
            ui,
            |ui| {
                check = kit::action(ui, "clash", &say(localize, &CHECK), true).clicked();
                kit::popup(ui, "settings", &say(localize, &SETUP), |ui| {
                    self.setup(ui, localize);
                });
                let on = self.all;
                if kit::toggle(ui, "eye", &say(localize, &ALL), any, on).clicked() {
                    self.all = !on;
                }
            },
            |ui| {
                let wide = ui.available_width() - ui.spacing().interact_size.x * 3.0;
                ui.add(
                    kit::edit(&mut title)
                        .hint_text(say(localize, &NEW_TITLE))
                        .desired_width(wide.clamp(80.0, 320.0)),
                );
                let typed = !title.trim().is_empty();
                new = kit::action(ui, "plus", &say(localize, &NEW), typed).clicked();
            },
        );
        if check {
            run.push(self.intent());
        }
        if new {
            run.push(Intent::new(ISSUE_CREATE).with("title", std::mem::take(&mut title)));
        }
        self.title = title;
        let all = self.all;
        if !self
            .groups
            .as_ref()
            .is_some_and(|(s, a, _)| *a == all && s.ptr_eq(&snapshot))
        {
            self.groups = Some((snapshot.clone(), all, grouped(&snapshot, all)));
        }
        let groups = self.groups.as_ref().map_or(&[][..], |(.., g)| g);
        if groups.is_empty() {
            let hint = say(localize, &EMPTY_HINT);
            kit::empty(ui, &say(localize, &EMPTY), &hint, None);
        }
        egui::ScrollArea::vertical()
            .id_salt("ab-issues")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (element, issues) in groups {
                    let mut depth = 0;
                    if let Some(element) = element {
                        let (open, head) =
                            group_row(ui, &snapshot, *element, issues, localize, &mut run);
                        if head.double_clicked() {
                            zoom = Some(vec![*element]);
                        }
                        if !open {
                            continue;
                        }
                        depth = 1;
                    }
                    for o in issues {
                        let response =
                            issue_row(ui, o, depth, cx.colors.warning, localize, &mut run);
                        if response.double_clicked() {
                            zoom = Some(archbuilder_io::issue::elements_of(&o.values));
                        }
                    }
                }
                if !groups.is_empty() {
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
