//! The family editor (ADR 0009, unit 12): the definition of the family of the selected component,
//! hosted instance or family type, as its canonical text, edited in place. Preview reports what a
//! commit changes (the next version, the types and instances it affects, the parameters that need
//! a mapping, the instances that would fail) without changing anything. Commit publishes the text
//! through `archbuilder.family.commit`, one undo step; cancel drops the edit. A starter text per
//! category opens a new family.

use arc_app::shell::{Action, Panel, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::egui::{self, ScrollArea, TextEdit, Ui};
use arc_ui::{Intent, Localize};
use archbuilder_commands::family_project::{
    CommitFamily, FAMILY_COMMIT, UpdateReport, preview_commit,
};
use archbuilder_model::family::def::{Category, Definition};
use archbuilder_model::family::loaded::{Component, FamilyInsert, FamilyType, Loaded};
use archbuilder_model::family::templates::{STARTER_CATEGORIES, starter};
use archbuilder_model::spatial;
use archbuilder_model::types::{self, COMPONENT, FAMILY, FAMILY_INSERT};

use arc_ui::theme::tokens;

use crate::properties::kit;

/// A message of the catalog, named by identifier.
struct Message {
    message_id: &'static str,
}

const NONE_TITLE: Message = Message {
    message_id: "ab-family-editor-none-title",
};
const NONE: Message = Message {
    message_id: "ab-family-editor-none",
};
const UNSAVED: Message = Message {
    message_id: "ab-family-editor-unsaved",
};
const PREVIEW: Message = Message {
    message_id: "ab-family-editor-preview",
};
const COMMIT: Message = Message {
    message_id: "ab-family-editor-commit",
};
const CANCEL: Message = Message {
    message_id: "ab-family-editor-cancel",
};
const FROM_STARTER: Message = Message {
    message_id: "ab-family-editor-from-starter",
};
const NEW_FAMILY: Message = Message {
    message_id: "ab-family-editor-new",
};
const REPORT: Message = Message {
    message_id: "ab-family-editor-report",
};
const MAJOR: Message = Message {
    message_id: "ab-family-editor-major",
};
const NEEDS_MAPPING: Message = Message {
    message_id: "ab-family-editor-needs-mapping",
};
const FAILING: Message = Message {
    message_id: "ab-family-editor-failing",
};
const CHANGES: Message = Message {
    message_id: "ab-family-editor-changes",
};

fn say(
    localize: &dyn Localize,
    message: &Message,
    args: &[(&str, arc_base::error::Value)],
) -> String {
    localize
        .message(message.message_id, args)
        .unwrap_or_else(|| message.message_id.to_owned())
}

/// The name of a starter category in the catalog.
fn category_name(category: Category) -> Message {
    match category {
        Category::Door => Message {
            message_id: "ab-family-category-door",
        },
        Category::Window => Message {
            message_id: "ab-family-category-window",
        },
        Category::Furniture => Message {
            message_id: "ab-family-category-furniture",
        },
        Category::Casework => Message {
            message_id: "ab-family-category-casework",
        },
        _ => Message {
            message_id: "ab-family-category-generic",
        },
    }
}

/// The family record of the selection's first component, hosted instance or family type; the
/// family itself when it is selected.
fn family_of_selection(snapshot: &Snapshot, selection: &[ObjectId]) -> Option<ObjectId> {
    selection.iter().find_map(|id| {
        let object = spatial::get(snapshot, *id)?;
        let ty = match spatial::type_of(snapshot, *id)?.as_str() {
            COMPONENT => Component::of(&object)?.family_type,
            FAMILY_INSERT => FamilyInsert::of(&object)?.family_type,
            types::FAMILY_TYPE => return FamilyType::of(&object).map(|t| t.family),
            FAMILY => return Some(*id),
            _ => return None,
        };
        spatial::get(snapshot, ty)
            .and_then(|o| FamilyType::of(&o))
            .map(|t| t.family)
    })
}

/// The family editor panel. It keeps the text being edited; the family is the one of the
/// selection, followed while there are no unsaved changes.
#[derive(Debug)]
pub struct FamilyEditorPanel {
    /// The family record being edited; `None` for a new family from a starter.
    family: Option<ObjectId>,
    /// The text the family has in the project (empty for a new family).
    loaded: String,
    /// The text being edited.
    buffer: String,
    /// The starter category a new family takes.
    starter: Category,
    /// A commit was sent, with the version the family had then (empty for a new family); the
    /// family is looked at again on the next frame, and taken over only when its version moved.
    committing: Option<String>,
    /// The last preview: what the commit would report.
    preview: Option<UpdateReport>,
}

impl Default for FamilyEditorPanel {
    fn default() -> Self {
        Self {
            family: None,
            loaded: String::new(),
            buffer: String::new(),
            starter: Category::Door,
            committing: None,
            preview: None,
        }
    }
}

impl FamilyEditorPanel {
    fn dirty(&self) -> bool {
        self.buffer != self.loaded
    }

    /// Opens the text of `family` (the loaded family record) unless the person has unsaved edits.
    fn open(&mut self, snapshot: &Snapshot, family: ObjectId) {
        if self.family == Some(family) || self.dirty() {
            return;
        }
        if let Some(loaded) = spatial::get(snapshot, family).and_then(|o| Loaded::of(&o)) {
            self.family = Some(family);
            self.loaded.clone_from(&loaded.text);
            self.buffer = loaded.text;
            self.preview = None;
        }
    }

    /// After a commit: the family's text in the project is the buffer, or a new family with the
    /// buffer's identifier has been loaded.
    fn settle(&mut self, snapshot: &Snapshot) {
        let Some(before) = self.committing.take() else {
            return;
        };
        let Ok(definition) = Definition::from_text(&self.buffer) else {
            return;
        };
        let found = spatial::objects(snapshot, FAMILY)
            .into_iter()
            .filter_map(|o| Loaded::of(&o))
            .find(|f| f.family == definition.header.id);
        // A refused commit leaves the version as it was, and the edit stays as it is.
        if let Some(loaded) = found
            && loaded.version.to_string() != before
        {
            self.family = Some(loaded.record);
            self.loaded.clone_from(&loaded.text);
            self.buffer = loaded.text;
            self.preview = None;
        }
    }

    fn body(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let Some(tab) = cx.tab.and_then(|t| cx.app.tab(t).ok()) else {
            return;
        };
        let snapshot = tab.document().snapshot();
        let localize = cx.localize;
        self.settle(&snapshot);
        if let Some(view) = cx.view.as_deref()
            && let Some(family) = family_of_selection(&snapshot, view.selection())
        {
            self.open(&snapshot, family);
        }
        let current = self
            .family
            .and_then(|f| spatial::get(&snapshot, f))
            .and_then(|o| Loaded::of(&o));
        let title = match &current {
            Some(loaded) => format!("{} {}", loaded.name, loaded.version),
            None => say(localize, &NEW_FAMILY, &[]),
        };
        kit::header(
            ui,
            |ui| self.starter_row(ui, localize),
            |ui| {
                kit::line(ui, arc_ui::fonts::title(title));
            },
        );
        if current.is_none() && !self.dirty() && self.buffer.is_empty() {
            let title = say(localize, &NONE_TITLE, &[]);
            kit::empty(ui, &title, &say(localize, &NONE, &[]), None);
            return;
        }
        egui::Panel::bottom("archbuilder-family-decision")
            .resizable(false)
            .frame(egui::Frame::new().inner_margin(tokens(ui).metrics.padding_x))
            .show(ui, |ui| {
                if let Some(report) = &self.preview {
                    self.report(ui, localize, report);
                }
                if self.dirty() {
                    kit::note(ui, &say(localize, &UNSAVED, &[]));
                }
                self.buttons(ui, cx, &snapshot, current.as_ref(), localize);
            });
        ScrollArea::vertical()
            .id_salt("archbuilder-family-text")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add(
                    TextEdit::multiline(&mut self.buffer)
                        .code_editor()
                        .desired_rows(18)
                        .desired_width(f32::INFINITY),
                );
            });
    }

    fn starter_row(&mut self, ui: &mut Ui, localize: &dyn Localize) {
        if kit::action(ui, "plus", &say(localize, &FROM_STARTER, &[]), true).clicked()
            && let Some(text) = starter(self.starter)
        {
            self.family = None;
            self.loaded.clear();
            self.buffer = text.to_owned();
            self.preview = None;
        }
        kit::combo("archbuilder-family-starter")
            .selected_text(say(localize, &category_name(self.starter), &[]))
            .show_ui(ui, |ui| {
                for category in STARTER_CATEGORIES {
                    let label = say(localize, &category_name(category), &[]);
                    if ui
                        .selectable_label(self.starter == category, label)
                        .clicked()
                    {
                        self.starter = category;
                    }
                }
            });
    }

    fn buttons(
        &mut self,
        ui: &mut Ui,
        cx: &mut PanelContext<'_>,
        snapshot: &Snapshot,
        current: Option<&Loaded>,
        localize: &dyn Localize,
    ) {
        let editing = self.family.is_some() || !self.buffer.trim().is_empty();
        let dirty = self.dirty();
        let (mut preview, mut commit, mut cancel) = (false, false, false);
        kit::line_with(
            ui,
            |ui| {
                ui.spacing_mut().item_spacing.x = tokens(ui).metrics.margin;
                let ready = editing && dirty;
                commit = kit::primary(ui, &say(localize, &COMMIT, &[]), ready).clicked();
                let button = egui::Button::new(say(localize, &CANCEL, &[]));
                cancel = ui.add_enabled(dirty, button).clicked();
            },
            |ui| preview = kit::action(ui, "eye", &say(localize, &PREVIEW, &[]), editing).clicked(),
        );
        if preview {
            let request = CommitFamily {
                family: self.family.map(|f| f.to_string()),
                text: self.buffer.clone(),
                mapping: Default::default(),
                preview: true,
            };
            match preview_commit(snapshot, &request) {
                Ok(report) => self.preview = Some(report),
                Err(error) => {
                    self.preview = None;
                    cx.actions.push(Action::Error(error));
                }
            }
        }
        if commit {
            let mut intent = Intent::new(FAMILY_COMMIT).with("text", self.buffer.clone());
            if let Some(family) = self.family {
                intent = intent.with("family", family.to_string());
            }
            cx.actions.push(Action::Intent(intent));
            self.committing = Some(current.map(|l| l.version.to_string()).unwrap_or_default());
        }
        if cancel {
            self.buffer.clone_from(&self.loaded);
            self.preview = None;
        }
    }

    fn report(&self, ui: &mut Ui, localize: &dyn Localize, report: &UpdateReport) {
        let count = |n: usize| arc_base::error::Value::Int(i64::try_from(n).unwrap_or(i64::MAX));
        ui.label(say(
            localize,
            &REPORT,
            &[
                ("version", arc_base::error::Value::from(report.to.as_str())),
                ("types", count(report.types)),
                ("instances", count(report.instances)),
            ],
        ));
        if report.major {
            kit::remark(
                ui,
                "warning",
                tokens(ui).colors.warning,
                say(localize, &MAJOR, &[]),
            );
        }
        if !report.needs_mapping.is_empty() {
            let color = tokens(ui).colors.warning;
            kit::remark(
                ui,
                "warning",
                color,
                say(
                    localize,
                    &NEEDS_MAPPING,
                    &[(
                        "parameters",
                        arc_base::error::Value::from(report.needs_mapping.join(", ")),
                    )],
                ),
            );
        }
        if !report.failing.is_empty() {
            let color = tokens(ui).colors.error;
            kit::remark(
                ui,
                "error",
                color,
                say(
                    localize,
                    &FAILING,
                    &[("count", count(report.failing.len()))],
                ),
            );
        }
        ui.label(say(
            localize,
            &CHANGES,
            &[("count", count(report.changes.len()))],
        ));
    }
}

impl Panel for FamilyEditorPanel {
    fn flush(&self) -> bool {
        true
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        self.body(ui, cx);
    }
}
