//! The settings window of a schedule: its columns, the filter, the order, the group and the color
//! rules. **Apply** sends `archbuilder.schedule.update` with what changed.

use arc_app::shell::{Action, PanelContext};
use arc_base::Color;
use arc_ui::egui::{self, Ui, Vec2};
use arc_ui::{Intent, Localize};
use archbuilder_commands::material::color_text;
use archbuilder_commands::schedules::SCHEDULE_UPDATE;
use archbuilder_model::expr::DataType;
use archbuilder_model::schedule::{self as sched, Field, Look, MAX_RULES, Measure, Rule, Schedule};
use archbuilder_model::units::{UnitKind, UnitSettings};
use serde_json::{Value as Json, json};

use crate::material_panel::color_button;
use crate::properties::kit;
use crate::schedule_panel::{Message, column_name, say};

pub(crate) const TITLE: Message = Message {
    message_id: "ab-schedule-settings-title",
};
const COLUMNS: Message = Message {
    message_id: "ab-schedule-settings-columns",
};
const ADD_COLUMN: Message = Message {
    message_id: "ab-schedule-settings-add-column",
};
const UP: Message = Message {
    message_id: "ab-schedule-settings-up",
};
const REMOVE: Message = Message {
    message_id: "ab-schedule-settings-remove",
};
const FORMULA_COLUMN: Message = Message {
    message_id: "ab-schedule-settings-formula-column",
};
const ROWS: Message = Message {
    message_id: "ab-schedule-settings-rows",
};
const FILTER: Message = Message {
    message_id: "ab-schedule-settings-filter",
};
const SORT: Message = Message {
    message_id: "ab-schedule-settings-sort",
};
const DESCENDING: Message = Message {
    message_id: "ab-schedule-settings-descending",
};
const GROUP: Message = Message {
    message_id: "ab-schedule-settings-group",
};
const ACROSS: Message = Message {
    message_id: "ab-schedule-settings-across",
};
const ACROSS_SUM: Message = Message {
    message_id: "ab-schedule-settings-across-sum",
};
const COUNTED: Message = Message {
    message_id: "ab-schedule-settings-counted",
};
const NOTHING: Message = Message {
    message_id: "ab-schedule-settings-nothing",
};
const ITEMIZED: Message = Message {
    message_id: "ab-schedule-settings-itemized",
};
const RULES: Message = Message {
    message_id: "ab-schedule-settings-rules",
};
const RULES_HINT: Message = Message {
    message_id: "ab-schedule-settings-rules-hint",
};
const CONDITION: Message = Message {
    message_id: "ab-schedule-settings-condition",
};
const ADD_RULE: Message = Message {
    message_id: "ab-schedule-settings-add-rule",
};
const AS_FILTER: Message = Message {
    message_id: "ab-schedule-settings-as-filter",
};
const WHOLE_ROW: Message = Message {
    message_id: "ab-schedule-settings-whole-row",
};
const TEXT_COLOR: Message = Message {
    message_id: "ab-schedule-settings-text-color",
};
const BACKGROUND: Message = Message {
    message_id: "ab-schedule-settings-background",
};
const BOLD: Message = Message {
    message_id: "ab-schedule-settings-bold",
};
const APPLY: Message = Message {
    message_id: "ab-schedule-settings-apply",
};

/// The comparisons of a condition.
const OPERATORS: [&str; 6] = ["==", "!=", "<", "<=", ">", ">="];

/// The open window.
pub struct Settings {
    /// The schedule as the document has it and as edited.
    saved: Schedule,
    draft: Schedule,
    /// The condition being put together: the key, the comparison and the value.
    key: String,
    operator: usize,
    value: String,
}

/// What a column of `schedule` measures.
fn measure(schedule: &Schedule, key: &str) -> Measure {
    sched::column(schedule.category, key).map_or_else(
        || {
            schedule
                .fields
                .iter()
                .find(|f| f.key == key)
                .and_then(|f| f.calculated.as_ref())
                .map_or(Measure::Text, |c| match c.data {
                    DataType::Text => Measure::Text,
                    DataType::Boolean => Measure::Bool,
                    _ => Measure::Number,
                })
        },
        |c| c.measure,
    )
}

/// The formula that compares the field `key` with `value`, typed in the units of the project; a
/// number that cannot be read makes none.
fn condition(
    units: &UnitSettings,
    (key, measure): (&str, Measure),
    operator: &str,
    value: &str,
    separator: char,
) -> Option<String> {
    let kind = match measure {
        Measure::Text => {
            let quoted = value.trim().replace(['\\', '"'], "");
            return Some(format!("{key} {operator} \"{quoted}\""));
        }
        Measure::Bool => return Some(key.to_owned()),
        Measure::Length => Some(UnitKind::Length),
        Measure::Area => Some(UnitKind::Area),
        Measure::Volume => Some(UnitKind::Volume),
        Measure::Count | Measure::Number => None,
    };
    let number = match kind {
        Some(kind) => units.parse(kind, value, separator)?,
        None => value.trim().replace(separator, ".").parse().ok()?,
    };
    number
        .is_finite()
        .then(|| format!("{key} {operator} {}", sched::plain(number)))
}

fn field_json(field: &Field) -> Json {
    field.calculated.as_ref().map_or_else(
        || json!(field.key),
        |c| json!({"key": c.key, "formula": c.formula, "result": c.data.name()}),
    )
}

fn rule_json(rule: &Rule) -> Json {
    let color = |c: Option<Color>| c.map(color_text);
    json!({
        "when": rule.when,
        "column": rule.column,
        "text": color(rule.look.text),
        "background": color(rule.look.background),
        "bold": rule.look.bold,
    })
}

/// The command that turns `saved` into `draft`; only what differs is sent.
fn intent(saved: &Schedule, draft: &Schedule) -> Intent {
    let mut out = Intent::new(SCHEDULE_UPDATE).with("schedule", saved.id.to_string());
    if draft.fields != saved.fields {
        let fields: Vec<Json> = draft.fields.iter().map(field_json).collect();
        out = out.with("fields", fields);
    }
    if draft.filter != saved.filter {
        out = out.with("filter", draft.filter.clone().unwrap_or_default());
    }
    if draft.sort != saved.sort {
        out = out.with("sort", draft.sort.clone());
    }
    if draft.group != saved.group {
        out = out.with("group", draft.group.clone().unwrap_or_default());
    }
    if draft.across != saved.across {
        out = out.with("across", draft.across.clone().unwrap_or_default());
    }
    if draft.across_sum != saved.across_sum {
        out = out.with("across_sum", draft.across_sum.clone().unwrap_or_default());
    }
    if draft.itemized != saved.itemized {
        out = out.with("itemized", draft.itemized);
    }
    if draft.rules != saved.rules {
        let rules: Vec<Json> = draft.rules.iter().map(rule_json).collect();
        out = out.with("rules", rules);
    }
    out
}

/// A choice of one of `keys`, or none of them, which is named `none`.
fn key_combo(
    ui: &mut Ui,
    localize: &dyn Localize,
    salt: impl egui::AsIdSalt,
    none: Option<&str>,
    keys: &[String],
    value: &mut Option<String>,
) -> egui::Response {
    let shown = value.as_deref().map_or_else(
        || none.unwrap_or_default().to_owned(),
        |k| column_name(localize, k),
    );
    kit::combo(salt)
        .selected_text(shown)
        .show_ui(ui, |ui| {
            if let Some(none) = none {
                ui.selectable_value(value, None, none);
            }
            for key in keys {
                ui.selectable_value(value, Some(key.clone()), column_name(localize, key));
            }
        })
        .response
}

/// A color that may be left out.
fn optional_color(ui: &mut Ui, label: &str, color: &mut Option<Color>, usual: Color) {
    let mut own = color.is_some();
    if ui.checkbox(&mut own, label).changed() {
        *color = own.then_some(usual);
    }
    if let Some(color) = color {
        color_button(ui, color);
    }
}

impl Settings {
    /// The window for `schedule`.
    #[must_use]
    pub fn new(schedule: &Schedule) -> Self {
        Self {
            key: schedule
                .category
                .columns()
                .first()
                .map(|c| c.key.to_owned())
                .unwrap_or_default(),
            saved: schedule.clone(),
            draft: schedule.clone(),
            operator: 0,
            value: String::new(),
        }
    }

    /// Draws the window for `schedule`; whether it stays open.
    pub fn show(
        &mut self,
        ui: &Ui,
        cx: &mut PanelContext<'_>,
        units: &UnitSettings,
        schedule: &Schedule,
    ) -> bool {
        // Another schedule, or one changed elsewhere, starts the window again.
        if *schedule != self.saved {
            *self = Self::new(schedule);
        }
        let localize = cx.localize;
        let separator = archbuilder_model::units::decimal_separator(cx.language);
        let mut open = true;
        let mut apply = false;
        let title = say(localize, TITLE.message_id);
        egui::Window::new(format!("{title}: {}", schedule.name))
            .id(egui::Id::unique("ab-schedule-settings"))
            .open(&mut open)
            .collapsible(false)
            .default_width(420.0)
            .default_pos(ui.ctx().content_rect().left_top() + Vec2::splat(120.0))
            .show(ui.ctx(), |ui| {
                egui::ScrollArea::vertical()
                    .max_height(520.0)
                    .show(ui, |ui| {
                        self.columns(ui, localize);
                        self.rows(ui, localize);
                        self.rules(ui, localize, units, separator);
                    });
                ui.separator();
                let ready = self.draft != self.saved;
                apply = kit::primary(ui, &say(localize, APPLY.message_id), ready).clicked();
            });
        if apply {
            cx.actions
                .push(Action::Intent(intent(&self.saved, &self.draft)));
        }
        open
    }

    /// The keys a sort, a group and a condition can read.
    fn keys(&self) -> Vec<String> {
        let built_in = self.draft.category.columns().iter().map(|c| c.key);
        let own = self.draft.fields.iter().filter(|f| f.calculated.is_some());
        built_in
            .chain(own.map(|f| f.key.as_str()))
            .map(str::to_owned)
            .collect()
    }

    fn columns(&mut self, ui: &mut Ui, localize: &dyn Localize) {
        let say = |m: &Message| say(localize, m.message_id);
        let category = self.draft.category;
        let fields = &mut self.draft.fields;
        kit::section(ui, "schedule-columns", &say(&COLUMNS), |ui| {
            let (mut up, mut remove) = (None, None);
            for (at, field) in fields.iter_mut().enumerate() {
                ui.push_id(at, |ui| {
                    ui.horizontal(|ui| {
                        if kit::tool(ui, "up", &say(&UP), at > 0).clicked() {
                            up = Some(at);
                        }
                        if kit::delete(ui, &say(&REMOVE), true).clicked() {
                            remove = Some(at);
                        }
                        if let Some(own) = &mut field.calculated {
                            if ui
                                .add(kit::edit(&mut own.key).desired_width(100.0))
                                .changed()
                            {
                                field.key.clone_from(&own.key);
                            }
                            ui.add(kit::edit(&mut own.formula));
                        } else {
                            ui.label(column_name(localize, &field.key));
                        }
                    });
                });
            }
            if let Some(at) = up {
                fields.swap(at - 1, at);
            }
            if let Some(at) = remove {
                fields.remove(at);
            }
            kit::menu(ui, "plus", &say(&ADD_COLUMN), |ui| {
                for column in category.columns() {
                    if fields.iter().any(|f| f.key == column.key) {
                        continue;
                    }
                    if ui.button(column_name(localize, column.key)).clicked() {
                        fields.push(Field::built_in(column.key));
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button(say(&FORMULA_COLUMN)).clicked() {
                    let free = |k: &String| fields.iter().all(|f| f.key != *k);
                    let key = (1..).map(|n| format!("field_{n}")).find(free);
                    let key = key.unwrap_or_default();
                    fields.push(Field::calculated(&key, "0", DataType::Number));
                    ui.close();
                }
            });
        });
    }

    fn rows(&mut self, ui: &mut Ui, localize: &dyn Localize) {
        let say = |m: &Message| say(localize, m.message_id);
        let keys = self.keys();
        let nothing = say(&NOTHING);
        let draft = &mut self.draft;
        kit::section(ui, "schedule-rows", &say(&ROWS), |ui| {
            kit::field(ui, &say(&FILTER), |ui, label| {
                let mut text = draft.filter.clone().unwrap_or_default();
                if ui.add(kit::edit(&mut text)).labelled_by(label).changed() {
                    draft.filter = (!text.trim().is_empty()).then_some(text);
                }
            });
            let first = draft.sort.first().cloned().unwrap_or_default();
            let mut down = first.starts_with('-');
            let mut sort = Some(first.trim_start_matches('-').to_owned()).filter(|k| !k.is_empty());
            kit::field(ui, &say(&SORT), |ui, label| {
                key_combo(
                    ui,
                    localize,
                    "ab-schedule-sort",
                    Some(&nothing),
                    &keys,
                    &mut sort,
                )
                .labelled_by(label);
            });
            ui.add_enabled_ui(sort.is_some(), |ui| {
                ui.checkbox(&mut down, say(&DESCENDING));
            });
            let sort = sort.map(|k| if down { format!("-{k}") } else { k });
            if sort != draft.sort.first().cloned() {
                // The first key changes; the others, which only a command sets, stay.
                draft.sort.drain(..draft.sort.len().min(1));
                if let Some(sort) = sort {
                    draft.sort.insert(0, sort);
                }
            }
            kit::field(ui, &say(&GROUP), |ui, label| {
                key_combo(
                    ui,
                    localize,
                    "ab-schedule-group",
                    Some(&nothing),
                    &keys,
                    &mut draft.group,
                )
                .labelled_by(label);
            });
            // A field spread over columns makes a table of two directions.
            kit::field(ui, &say(&ACROSS), |ui, label| {
                key_combo(
                    ui,
                    localize,
                    "ab-schedule-across",
                    Some(&nothing),
                    &keys,
                    &mut draft.across,
                )
                .labelled_by(label);
            });
            if draft.across.is_some() {
                kit::field(ui, &say(&ACROSS_SUM), |ui, label| {
                    key_combo(
                        ui,
                        localize,
                        "ab-schedule-across-sum",
                        Some(&say(&COUNTED)),
                        &keys,
                        &mut draft.across_sum,
                    )
                    .labelled_by(label);
                });
            }
            ui.checkbox(&mut draft.itemized, say(&ITEMIZED));
        });
    }

    fn rules(
        &mut self,
        ui: &mut Ui,
        localize: &dyn Localize,
        units: &UnitSettings,
        separator: char,
    ) {
        let say = |m: &Message| say(localize, m.message_id);
        let keys = self.keys();
        kit::section(ui, "schedule-rules", &say(&RULES), |ui| {
            let whole = say(&WHOLE_ROW);
            let mut remove = None;
            for (at, rule) in self.draft.rules.iter_mut().enumerate() {
                ui.push_id(at, |ui| {
                    ui.horizontal(|ui| {
                        if kit::delete(ui, &say(&REMOVE), true).clicked() {
                            remove = Some(at);
                        }
                        ui.add(kit::edit(&mut rule.when).desired_width(f32::INFINITY));
                    });
                    ui.horizontal_wrapped(|ui| {
                        let salt = ("ab-schedule-rule", at);
                        key_combo(ui, localize, salt, Some(&whole), &keys, &mut rule.column);
                        let look = &mut rule.look;
                        optional_color(
                            ui,
                            &say(&BACKGROUND),
                            &mut look.background,
                            Color::from_srgb8([255, 200, 200, 255]),
                        );
                        optional_color(
                            ui,
                            &say(&TEXT_COLOR),
                            &mut look.text,
                            Color::from_srgb8([200, 0, 0, 255]),
                        );
                        ui.checkbox(&mut look.bold, say(&BOLD));
                    });
                });
            }
            if let Some(at) = remove {
                self.draft.rules.remove(at);
            }
            kit::muted(ui, say(&RULES_HINT));
            ui.label(say(&CONDITION));
            ui.horizontal(|ui| {
                let mut key = Some(self.key.clone());
                key_combo(ui, localize, "ab-schedule-condition", None, &keys, &mut key);
                self.key = key.unwrap_or_default();
                let sign = OPERATORS.get(self.operator).copied().unwrap_or("==");
                kit::combo("ab-schedule-operator")
                    .width(56.0)
                    .selected_text(sign)
                    .show_ui(ui, |ui| {
                        for (at, sign) in OPERATORS.iter().enumerate() {
                            ui.selectable_value(&mut self.operator, at, *sign);
                        }
                    });
                ui.add(kit::edit(&mut self.value).desired_width(90.0));
            });
            let sign = OPERATORS.get(self.operator).copied().unwrap_or("==");
            let field = (self.key.as_str(), measure(&self.draft, &self.key));
            let made = condition(units, field, sign, &self.value, separator);
            ui.horizontal(|ui| {
                let room = self.draft.rules.len() < MAX_RULES;
                let rule = egui::Button::new(say(&ADD_RULE));
                if ui.add_enabled(made.is_some() && room, rule).clicked()
                    && let Some(when) = made.clone()
                {
                    self.draft.rules.push(Rule {
                        when,
                        column: None,
                        look: Look {
                            background: Some(Color::from_srgb8([255, 200, 200, 255])),
                            ..Look::default()
                        },
                    });
                }
                let filter = egui::Button::new(say(&AS_FILTER));
                if ui.add_enabled(made.is_some(), filter).clicked() {
                    self.draft.filter = made;
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use archbuilder_model::schedule::Category;

    use super::*;

    #[test]
    fn a_condition_reads_the_units_and_the_language_of_the_project() {
        let units = UnitSettings::default();
        let of = |key, measure, value| condition(&units, (key, measure), "<", value, ',');
        assert_eq!(
            of("width", Measure::Length, "0,9").as_deref(),
            Some("width < 0.9")
        );
        assert_eq!(of("area", Measure::Area, "x"), None);
        assert_eq!(
            of("count", Measure::Count, "3").as_deref(),
            Some("count < 3")
        );
        assert_eq!(
            condition(&units, ("name", Measure::Text), "==", " Sa\"lon ", ',').as_deref(),
            Some("name == \"Salon\"")
        );
    }

    #[test]
    fn only_what_changed_is_sent() {
        let saved = Schedule::new("Doors", Category::Doors);
        let mut draft = saved.clone();
        draft.group = Some("storey".into());
        let intent = intent(&saved, &draft);
        assert_eq!(intent.params.len(), 2, "{:?}", intent.params);
        assert_eq!(intent.params.get("group"), Some(&json!("storey")));
    }
}
