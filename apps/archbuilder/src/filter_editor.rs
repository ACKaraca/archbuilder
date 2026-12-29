//! The editor of a view filter in the visibility panel: the name, the categories, and either rows
//! of conditions, joined by all or any and with groups, or a formula.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::egui::Ui;
use arc_ui::{Intent, Localize};
use archbuilder_commands::graphics as commands;
use archbuilder_model::filter_rule::{self, Condition, Conditions, Group, Holds, Test};
use archbuilder_model::graphics::filter_field;
use archbuilder_model::types;
use archbuilder_model::view::Category;
use archbuilder_model::{graphics, spatial, units};
use serde_json::{Value as Json, json};

use crate::graphics_panel::{category_label, say};
use crate::properties::{kit, label_text};

struct Message {
    message_id: &'static str,
}

const NAME: Message = Message {
    message_id: "ab-graphics-filter-name",
};
const RULE: Message = Message {
    message_id: "ab-graphics-filter-rule",
};
const CREATE: Message = Message {
    message_id: "ab-graphics-filter-create",
};
const SAVE: Message = Message {
    message_id: "ab-graphics-filter-save",
};
const CANCEL: Message = Message {
    message_id: "ab-graphics-filter-cancel",
};
const BY_ROWS: Message = Message {
    message_id: "ab-graphics-filter-by-rows",
};
const BY_FORMULA: Message = Message {
    message_id: "ab-graphics-filter-by-formula",
};
const ALL_OF: Message = Message {
    message_id: "ab-graphics-filter-all-of",
};
const ANY_OF: Message = Message {
    message_id: "ab-graphics-filter-any-of",
};
const ADD_ROW: Message = Message {
    message_id: "ab-graphics-filter-add-row",
};
const ADD_GROUP: Message = Message {
    message_id: "ab-graphics-filter-add-group",
};
const REMOVE: Message = Message {
    message_id: "ab-graphics-filter-remove",
};
const FIELD: Message = Message {
    message_id: "ab-graphics-filter-field",
};
const TYPE: Message = Message {
    message_id: "ab-graphics-filter-type",
};
const YES: Message = Message {
    message_id: "ab-graphics-filter-yes",
};
const NO: Message = Message {
    message_id: "ab-graphics-filter-no",
};

const fn test_name(test: Test) -> Message {
    match test {
        Test::Is => Message {
            message_id: "ab-graphics-test-is",
        },
        Test::IsNot => Message {
            message_id: "ab-graphics-test-is-not",
        },
        Test::Contains => Message {
            message_id: "ab-graphics-test-contains",
        },
        Test::Lacks => Message {
            message_id: "ab-graphics-test-lacks",
        },
        Test::Begins => Message {
            message_id: "ab-graphics-test-begins",
        },
        Test::Ends => Message {
            message_id: "ab-graphics-test-ends",
        },
        Test::More => Message {
            message_id: "ab-graphics-test-more",
        },
        Test::AtLeast => Message {
            message_id: "ab-graphics-test-at-least",
        },
        Test::Less => Message {
            message_id: "ab-graphics-test-less",
        },
        Test::AtMost => Message {
            message_id: "ab-graphics-test-at-most",
        },
        Test::Filled => Message {
            message_id: "ab-graphics-test-filled",
        },
        Test::Empty => Message {
            message_id: "ab-graphics-test-empty",
        },
    }
}

/// The filter that is put together, with numbers as they are typed.
#[derive(Default)]
pub struct FilterEditor {
    /// The filter that is changed; `None` for a new one.
    of: Option<ObjectId>,
    name: String,
    categories: Vec<Category>,
    formula: bool,
    rule: String,
    rows: Conditions,
}

/// What the rows are drawn and read with.
struct Rows<'a> {
    localize: &'a dyn Localize,
    units: units::UnitSettings,
    separator: char,
    fields: BTreeMap<String, Holds>,
    /// The fields with their labels, in the order of these.
    names: Vec<(String, String)>,
}

impl<'a> Rows<'a> {
    fn new(
        snapshot: &Snapshot,
        localize: &'a dyn Localize,
        separator: char,
        categories: &[Category],
    ) -> Self {
        let fields = filter_rule::fields(snapshot, categories);
        let parameters = archbuilder_model::parameter::all(snapshot);
        let label = |name: &String| {
            if name == "type" {
                return say(localize, TYPE.message_id);
            }
            parameters
                .iter()
                .find(|p| p.identifier == *name)
                .map_or_else(|| label_text(localize, name), |p| p.name.clone())
        };
        let mut names: Vec<(String, String)> = fields
            .keys()
            .map(|name| (name.clone(), label(name)))
            // A field without a label is kept by the program and means nothing to a person.
            .filter(|(name, label)| {
                name != label || parameters.iter().any(|p| p.identifier == *name)
            })
            .collect();
        names.sort_by_key(|(_, label)| archbuilder_model::names::fold(label));
        Self {
            localize,
            units: spatial::unit_settings(snapshot),
            separator,
            fields,
            names,
        }
    }

    /// The conditions with their numbers in SI units; `None` when one cannot be read.
    fn stored(&self, rows: &Conditions) -> Option<Conditions> {
        self.each(rows, &|unit, text| {
            let value = match unit {
                Some(unit) => self.units.parse(unit, text, self.separator)?,
                None => text
                    .trim()
                    .replace(self.separator, ".")
                    .parse::<f64>()
                    .ok()?,
            };
            value
                .is_finite()
                .then(|| archbuilder_model::schedule::plain(value))
        })
        .filter(Conditions::sound)
    }

    /// Stored conditions with their numbers as they are typed.
    fn typed(&self, rows: &Conditions) -> Conditions {
        self.each(rows, &|unit, text| {
            let value = text.parse::<f64>().ok()?;
            Some(match unit {
                Some(unit) => self.units.text(unit, value, self.separator),
                None => text.replace('.', &self.separator.to_string()),
            })
        })
        .unwrap_or_else(|| rows.clone())
    }

    fn each(
        &self,
        rows: &Conditions,
        number: &dyn Fn(Option<units::UnitKind>, &str) -> Option<String>,
    ) -> Option<Conditions> {
        let one = |c: &Condition| {
            let mut out = c.clone();
            if !c.test.takes_value() {
                out.value = String::new();
            } else if let Some(Holds::Number(unit)) = self.fields.get(&c.field) {
                out.value = number(*unit, &c.value)?;
            }
            Some(out)
        };
        let all = |list: &[Condition]| list.iter().map(one).collect::<Option<Vec<_>>>();
        Some(Conditions {
            any: rows.any,
            conditions: all(&rows.conditions)?,
            groups: rows
                .groups
                .iter()
                .map(|g| {
                    Some(Group {
                        any: g.any,
                        conditions: all(&g.conditions)?,
                    })
                })
                .collect::<Option<Vec<_>>>()?,
        })
    }

    /// One condition; true when its button to remove it was pressed.
    fn row(&self, ui: &mut Ui, salt: (usize, usize), c: &mut Condition) -> bool {
        let shown = self
            .names
            .iter()
            .find(|(name, _)| *name == c.field)
            .map_or_else(|| say(self.localize, FIELD.message_id), |(_, l)| l.clone());
        let mut remove = false;
        ui.horizontal_wrapped(|ui| {
            kit::combo(("ab-filter-field", salt))
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    for (name, label) in &self.names {
                        if ui.selectable_label(*name == c.field, label).clicked() {
                            c.field.clone_from(name);
                            c.value = String::new();
                            c.test = Test::Is;
                        }
                    }
                });
            let holds = self.fields.get(&c.field).cloned().unwrap_or(Holds::Text);
            let fits = |t: Test| {
                let (text, number, flag) = t.works_on();
                match &holds {
                    Holds::Text => text,
                    Holds::Number(_) => number,
                    Holds::Flag | Holds::Choice(_) => flag,
                }
            };
            kit::combo(("ab-filter-test", salt))
                .selected_text(say(self.localize, test_name(c.test).message_id))
                .show_ui(ui, |ui| {
                    for test in Test::ALL.into_iter().filter(|t| fits(*t)) {
                        let label = say(self.localize, test_name(test).message_id);
                        ui.selectable_value(&mut c.test, test, label);
                    }
                });
            if c.test.takes_value() {
                self.value(ui, salt, &holds, &mut c.value);
            }
            remove = kit::delete(ui, &say(self.localize, REMOVE.message_id), true).clicked();
        });
        remove
    }

    fn value(&self, ui: &mut Ui, salt: (usize, usize), holds: &Holds, value: &mut String) {
        let choices: Vec<(String, String)> = match holds {
            Holds::Text | Holds::Number(_) => {
                let width = arc_ui::theme::tokens(ui).metrics.row_height * 5.0;
                ui.add(kit::edit(value).desired_width(width));
                return;
            }
            Holds::Flag => vec![
                ("true".to_owned(), say(self.localize, YES.message_id)),
                ("false".to_owned(), say(self.localize, NO.message_id)),
            ],
            Holds::Choice(names) => names
                .iter()
                .map(|n| (n.clone(), label_text(self.localize, n)))
                .collect(),
        };
        if !choices.iter().any(|(v, _)| v == value)
            && let Some((first, _)) = choices.first()
        {
            value.clone_from(first);
        }
        let shown = choices.iter().find(|(v, _)| v == value);
        kit::combo(("ab-filter-value", salt))
            .selected_text(shown.map_or("", |(_, l)| l.as_str()))
            .show_ui(ui, |ui| {
                for (v, label) in &choices {
                    ui.selectable_value(value, v.clone(), label);
                }
            });
    }

    /// The choice between all and any.
    fn joined(&self, ui: &mut Ui, any: &mut bool) {
        ui.radio_value(any, false, say(self.localize, ALL_OF.message_id));
        ui.radio_value(any, true, say(self.localize, ANY_OF.message_id));
    }

    fn show(&self, ui: &mut Ui, rows: &mut Conditions) {
        let list = |ui: &mut Ui, group: usize, list: &mut Vec<Condition>| {
            let mut gone = None;
            for (k, c) in list.iter_mut().enumerate() {
                if self.row(ui, (group, k), c) {
                    gone = Some(k);
                }
            }
            if let Some(k) = gone {
                list.remove(k);
            }
        };
        let blank = || Condition {
            field: "name".to_owned(),
            ..Condition::default()
        };
        ui.horizontal_wrapped(|ui| self.joined(ui, &mut rows.any));
        list(ui, 0, &mut rows.conditions);
        for (k, group) in rows.groups.iter_mut().enumerate() {
            ui.indent(("ab-filter-group", k), |ui| {
                ui.horizontal_wrapped(|ui| self.joined(ui, &mut group.any));
                list(ui, k + 1, &mut group.conditions);
                let add = say(self.localize, ADD_ROW.message_id);
                if kit::action(ui, "plus", &add, true).clicked() {
                    group.conditions.push(blank());
                }
            });
        }
        // A group goes with its last condition.
        rows.groups.retain(|g| !g.conditions.is_empty());
        ui.horizontal_wrapped(|ui| {
            if kit::action(ui, "plus", &say(self.localize, ADD_ROW.message_id), true).clicked() {
                rows.conditions.push(blank());
            }
            if kit::action(
                ui,
                "group-create",
                &say(self.localize, ADD_GROUP.message_id),
                true,
            )
            .clicked()
            {
                rows.groups.push(Group {
                    any: !rows.any,
                    conditions: vec![blank()],
                });
            }
        });
    }
}

impl FilterEditor {
    /// The filter that is changed.
    #[must_use]
    pub fn of(&self) -> Option<ObjectId> {
        self.of
    }

    /// Starts to change the filter `id`.
    pub fn open(
        &mut self,
        snapshot: &Snapshot,
        localize: &dyn Localize,
        id: ObjectId,
        separator: char,
    ) {
        let Some(filter) = spatial::get(snapshot, id) else {
            return;
        };
        let text = |at| types::text(&filter.values, at).unwrap_or_default();
        let categories = graphics::categories_of(text(filter_field::CATEGORIES));
        let kept = Conditions::read(text(filter_field::CONDITIONS));
        let rows = Rows::new(snapshot, localize, separator, &categories);
        *self = Self {
            of: Some(id),
            name: text(filter_field::NAME).to_owned(),
            formula: kept.is_none(),
            rule: if kept.is_none() {
                text(filter_field::RULE).to_owned()
            } else {
                String::new()
            },
            rows: kept.map(|k| rows.typed(&k)).unwrap_or_default(),
            categories,
        };
    }

    /// Draws the editor; the command that keeps the filter goes to `actions`.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        localize: &dyn Localize,
        snapshot: &Snapshot,
        separator: char,
        actions: &mut Vec<Intent>,
    ) {
        kit::field(ui, &say(localize, NAME.message_id), |ui, label| {
            let wide = ui.available_width();
            ui.add(kit::edit(&mut self.name).desired_width(wide))
                .labelled_by(label);
        });
        ui.horizontal_wrapped(|ui| {
            for category in Category::ALL.into_iter().chain(Category::STRUCTURAL) {
                let mut on = self.categories.contains(&category);
                if ui
                    .checkbox(&mut on, say(localize, category_label(category)))
                    .changed()
                {
                    self.categories.retain(|c| *c != category);
                    if on {
                        self.categories.push(category);
                    }
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut self.formula, false, say(localize, BY_ROWS.message_id));
            ui.radio_value(
                &mut self.formula,
                true,
                say(localize, BY_FORMULA.message_id),
            );
        });
        let mut stored = None;
        if self.formula {
            kit::field(ui, &say(localize, RULE.message_id), |ui, label| {
                let wide = ui.available_width();
                ui.add(kit::edit(&mut self.rule).desired_width(wide))
                    .labelled_by(label);
            });
        } else {
            let rows = Rows::new(snapshot, localize, separator, &self.categories);
            rows.show(ui, &mut self.rows);
            stored = rows.stored(&self.rows);
        }
        let says = if self.formula {
            !self.rule.trim().is_empty()
        } else {
            stored.is_some()
        };
        let ready = says && !self.name.trim().is_empty() && !self.categories.is_empty();
        ui.horizontal(|ui| {
            let label = if self.of.is_some() { SAVE } else { CREATE };
            if kit::primary(ui, &say(localize, label.message_id), ready).clicked() {
                actions.push(self.intent(stored.as_ref()));
                *self = Self::default();
            }
            if self.of.is_some() && ui.button(say(localize, CANCEL.message_id)).clicked() {
                *self = Self::default();
            }
        });
    }

    fn intent(&self, rows: Option<&Conditions>) -> Intent {
        let keys: Vec<&str> = self.categories.iter().map(|c| c.key()).collect();
        let out = match self.of {
            Some(id) => Intent::new(commands::FILTER_SET).with("filter", id.to_string()),
            None => Intent::new(commands::FILTER_CREATE),
        }
        .with("name", self.name.trim())
        .with("categories", keys);
        match rows {
            Some(rows) => out.with("conditions", rows_json(rows)),
            None => out.with("rule", self.rule.trim()),
        }
    }
}

/// The conditions as the command takes them.
fn rows_json(rows: &Conditions) -> Json {
    serde_json::to_value(rows).unwrap_or_else(|_| json!({}))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]
    use super::*;

    struct Plain;
    impl Localize for Plain {
        fn message(&self, _: &str, _: &[(&str, arc_base::error::Value)]) -> Option<String> {
            None
        }
    }

    #[test]
    fn numbers_are_typed_in_the_units_of_the_project_and_kept_in_meters() {
        let rows = Rows {
            localize: &Plain,
            units: units::UnitSettings::default(),
            separator: ',',
            fields: BTreeMap::from([
                (
                    "height".to_owned(),
                    Holds::Number(Some(units::UnitKind::Length)),
                ),
                ("name".to_owned(), Holds::Text),
            ]),
            names: Vec::new(),
        };
        let of = |field: &str, value: &str| Condition {
            field: field.to_owned(),
            test: Test::Is,
            value: value.to_owned(),
        };
        let typed = Conditions {
            conditions: vec![of("height", "280 cm"), of("name", "1,5")],
            ..Conditions::default()
        };
        let kept = rows.stored(&typed).unwrap();
        let values: Vec<_> = kept.conditions.iter().map(|c| c.value.as_str()).collect();
        assert_eq!(values, ["2.8", "1,5"]);
        assert_eq!(rows.stored(&rows.typed(&kept)).unwrap(), kept);
        let bad = Conditions {
            conditions: vec![of("height", "tall")],
            ..Conditions::default()
        };
        assert!(rows.stored(&bad).is_none());
    }
}
