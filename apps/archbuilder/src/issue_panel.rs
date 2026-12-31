//! The coordination panel: the issues of the model. A double click on one frames its elements;
//! each can be closed, accepted, reopened and deleted, and new ones come from a clash check or the
//! selection. Clashes with one element in common stand together under it.

use arc_app::shell::{Action, Panel, PanelContext};
use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};
use arc_ui::egui::{self, Ui};
use arc_ui::{Intent, Localize};
use archbuilder_io::issue::{ISSUE_CREATE, ISSUE_DELETE, ISSUE_FROM_CLASHES, ISSUE_SET};
use archbuilder_model::coordination;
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

const EDIT: Message = Message {
    message_id: "ab-issues-edit",
};
const TITLE: Message = Message {
    message_id: "ab-issues-title",
};
const NOTE: Message = Message {
    message_id: "ab-issues-note",
};
const ASSIGNEE: Message = Message {
    message_id: "ab-issues-assignee",
};
const DUE: Message = Message {
    message_id: "ab-issues-due",
};
const SAVE: Message = Message {
    message_id: "ab-issues-save",
};
const REMARK: Message = Message {
    message_id: "ab-issues-remark",
};
const AUTHOR: Message = Message {
    message_id: "ab-issues-author",
};
const ADD_REMARK: Message = Message {
    message_id: "ab-issues-add-remark",
};
const DROP_REMARK: Message = Message {
    message_id: "ab-issues-drop-remark",
};
const LATE: Message = Message {
    message_id: "ab-issues-late",
};
const OWN: Message = Message {
    message_id: "ab-issues-own",
};
const OWN_ALL: Message = Message {
    message_id: "ab-issues-own-all",
};
const OWN_EDIT: Message = Message {
    message_id: "ab-issues-own-edit",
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

/// The check that is made.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Chosen {
    /// One of [`CHECKS`].
    Usual(usize),
    /// The rule of the project of this name.
    Rule(String),
    /// Every rule of the project.
    Rules,
}

/// The issue whose form is open, as it is typed.
struct Open {
    id: ObjectId,
    /// The title, the note, the assignee and the due date as the record has them, and as typed.
    kept: [String; 4],
    typed: [String; 4],
    remark: String,
}

fn texts(o: &Object) -> [String; 4] {
    [field::NAME, field::NOTE, field::ASSIGNEE, field::DUE]
        .map(|at| types::text(&o.values, at).unwrap_or_default().to_owned())
}

/// The panel.
pub struct IssuePanel {
    /// The title typed for a new issue.
    title: String,
    check: Chosen,
    /// The chosen one of [`CLEARANCES`].
    clearance: usize,
    /// Whether the closed and accepted issues are listed too.
    all: bool,
    form: Option<Open>,
    /// Who writes the remarks; the author of the project until it is typed.
    author: Option<String>,
    /// The groups as they were last worked out.
    groups: Option<(Snapshot, bool, Vec<Group>)>,
}

impl Default for IssuePanel {
    fn default() -> Self {
        Self {
            title: String::new(),
            check: Chosen::Usual(0),
            clearance: 0,
            all: false,
            form: None,
            author: None,
            groups: None,
        }
    }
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
    fn setup(&mut self, ui: &mut Ui, rules: &[String], localize: &dyn Localize) -> bool {
        kit::muted(ui, say(localize, &BETWEEN));
        for (k, (name, ..)) in CHECKS.iter().enumerate() {
            ui.radio_value(&mut self.check, Chosen::Usual(k), say(localize, name));
        }
        ui.separator();
        kit::muted(ui, say(localize, &OWN));
        if !rules.is_empty() {
            ui.radio_value(&mut self.check, Chosen::Rules, say(localize, &OWN_ALL));
        }
        for name in rules {
            ui.radio_value(&mut self.check, Chosen::Rule(name.clone()), name);
        }
        let edit = ui.button(say(localize, &OWN_EDIT)).clicked();
        // A rule says itself how near is too near.
        if !matches!(self.check, Chosen::Usual(_)) {
            return edit;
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
        edit
    }

    /// The check as it is set up.
    fn intent(&self, rules: &[String]) -> Intent {
        let mut intent = Intent::new(ISSUE_FROM_CLASHES);
        let chosen = match &self.check {
            Chosen::Rules => return intent.with("rules", rules.to_vec()),
            Chosen::Rule(name) => return intent.with("rules", vec![name.clone()]),
            Chosen::Usual(at) => CHECKS.get(*at),
        };
        if let Some((_, first, second)) = chosen {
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

impl Open {
    /// The form of the issue `o`: what it says, who takes care of it until when, and the remarks.
    fn show(
        &mut self,
        ui: &mut Ui,
        o: &Object,
        author: &mut String,
        localize: &dyn Localize,
    ) -> Option<Intent> {
        let now = texts(o);
        if now != self.kept {
            self.kept.clone_from(&now);
            self.typed = now;
        }
        let set = || Intent::new(ISSUE_SET).with("issue", o.id.to_string());
        let mut made = None;
        for (at, message) in [TITLE, NOTE, ASSIGNEE, DUE].iter().enumerate() {
            let Some(text) = self.typed.get_mut(at) else {
                continue;
            };
            kit::field(ui, &say(localize, message), |ui, label| {
                let field = if at == 1 {
                    egui::TextEdit::multiline(text).desired_rows(2)
                } else {
                    kit::edit(text)
                };
                let hint = if at == 3 { "2026-12-31" } else { "" };
                ui.add(field.hint_text(hint)).labelled_by(label);
            });
        }
        let [title, _, _, due] = &self.typed;
        let day = due.is_empty() || archbuilder_model::sun::parse_date(due).is_some();
        let ready = self.typed != self.kept && !title.trim().is_empty() && day;
        if kit::primary(ui, &say(localize, &SAVE), ready).clicked() {
            let mut intent = set();
            for ((name, typed), kept) in ["title", "note", "assignee", "due"]
                .iter()
                .zip(&self.typed)
                .zip(&self.kept)
            {
                if typed != kept {
                    intent = intent.with(name, typed.trim());
                }
            }
            made = Some(intent);
        }
        ui.separator();
        let remarks = types::text(&o.values, field::REMARKS).unwrap_or_default();
        for (at, r) in coordination::remarks(remarks).iter().enumerate() {
            let day = r.date.get(..10).unwrap_or(&r.date);
            kit::line_with(
                ui,
                |ui| {
                    if kit::delete(ui, &say(localize, &DROP_REMARK), true).clicked() {
                        made = Some(set().with("drop_remark", at));
                    }
                },
                |ui| {
                    kit::muted(ui, format!("{} · {day}", r.author));
                },
            );
            ui.add(egui::Label::new(&r.text).wrap());
        }
        kit::field(ui, &say(localize, &AUTHOR), |ui, label| {
            ui.add(kit::edit(author)).labelled_by(label);
        });
        kit::field(ui, &say(localize, &REMARK), |ui, label| {
            ui.add(egui::TextEdit::multiline(&mut self.remark).desired_rows(2))
                .labelled_by(label);
        });
        let typed = !self.remark.trim().is_empty();
        if ui
            .add_enabled(typed, egui::Button::new(say(localize, &ADD_REMARK)))
            .clicked()
        {
            let mut intent = set().with("remark", std::mem::take(&mut self.remark));
            if !author.trim().is_empty() {
                intent = intent.with("author", author.trim());
            }
            made = Some(intent);
        }
        made
    }
}

/// The row of one issue with its buttons; whether its form is asked for.
fn issue_row(
    ui: &mut Ui,
    o: &Object,
    depth: u8,
    (warning, today): (egui::Color32, &str),
    localize: &dyn Localize,
    run: &mut Vec<Intent>,
) -> (egui::Response, bool) {
    let id = o.id.to_string();
    let mut edit = false;
    let status = types::text(&o.values, field::STATUS).unwrap_or_default();
    let open = is_open(o);
    let text = |at| types::text(&o.values, at).unwrap_or_default();
    let due = text(field::DUE);
    let late = if open && !due.is_empty() && due < today {
        say(localize, &LATE)
    } else {
        String::new()
    };
    let note: Vec<&str> = [late.as_str(), due, text(field::ASSIGNEE), text(field::NOTE)]
        .into_iter()
        .filter(|t| !t.is_empty())
        .collect();
    let note = note.join(" · ");
    let row = Row {
        label: text(field::NAME),
        note: &note,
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
    let response = ui.push_id(o.id, |ui| {
        kit::row(ui, &row, |ui| {
            if kit::delete(ui, &say(localize, &DELETE), true).clicked() {
                run.push(Intent::new(ISSUE_DELETE).with("issue", id.clone()));
            }
            edit = kit::tool(ui, "edit", &say(localize, &EDIT), true).clicked();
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
    });
    (response.inner, edit)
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

    #[allow(clippy::too_many_lines, reason = "one step after the other")]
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
        let mut rules_asked = false;
        let rules: Vec<String> = coordination::rules(&snapshot)
            .into_iter()
            .map(|r| r.name)
            .collect();
        let gone = match &self.check {
            Chosen::Usual(_) => false,
            Chosen::Rule(name) => !rules.contains(name),
            Chosen::Rules => rules.is_empty(),
        };
        if gone {
            self.check = Chosen::Usual(0);
        }
        kit::header(
            ui,
            |ui| {
                check = kit::action(ui, "clash", &say(localize, &CHECK), true).clicked();
                kit::popup(ui, "settings", &say(localize, &SETUP), |ui| {
                    rules_asked = self.setup(ui, &rules, localize);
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
            run.push(self.intent(&rules));
        }
        if rules_asked {
            run.push(Intent::new(crate::shortcuts::ui::CLASH_RULES));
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
        let today = archbuilder_model::programme::text_of(crate::maintenance_window::today());
        let mut author = self.author.take().unwrap_or_else(|| {
            spatial::project(&snapshot)
                .and_then(|p| types::text(&p.values, types::project::AUTHOR).map(str::to_owned))
                .unwrap_or_default()
        });
        let form = &mut self.form;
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
                        let look = (cx.colors.warning, today.as_str());
                        let (response, edit) = issue_row(ui, o, depth, look, localize, &mut run);
                        if response.double_clicked() {
                            zoom = Some(archbuilder_io::issue::elements_of(&o.values));
                        }
                        let shown = form.as_ref().is_some_and(|f| f.id == o.id);
                        if edit {
                            *form = (!shown).then(|| Open {
                                id: o.id,
                                kept: texts(o),
                                typed: texts(o),
                                remark: String::new(),
                            });
                        }
                        if let Some(open) = form.as_mut().filter(|f| f.id == o.id) {
                            kit::padded(ui, |ui| {
                                run.extend(open.show(ui, o, &mut author, localize));
                            });
                        }
                    }
                }
                if !groups.is_empty() {
                    kit::padded(ui, |ui| kit::muted(ui, say(localize, &HINT)));
                }
            });
        self.author = Some(author);
        cx.actions
            .extend(run.into_iter().map(crate::shortcuts::action));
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
