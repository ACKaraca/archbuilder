//! The window of what the IFC file and the handover say beyond the model: the codes of
//! classification systems for categories, types and elements, the rules the file has to meet with
//! their check and file, and the people of the project.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::classification::{
    CLASSIFICATION_SET, REQUIREMENT_DELETE, REQUIREMENT_SET,
};
use archbuilder_commands::contact::{CONTACT_DELETE, CONTACT_SET};
use archbuilder_io::cobie::EXPORT_COBIE;
use archbuilder_io::ids::EXPORT_IDS;
use archbuilder_io::issue::ISSUE_FROM_REQUIREMENTS;
use archbuilder_model::classification::{self, Code};
use archbuilder_model::contact::{self, Contact};
use archbuilder_model::requirement::{self, Kind, Rule};
use archbuilder_model::view::Category;
use archbuilder_model::{spatial, types, units};

use crate::graphics_panel::category_label;
use crate::performance_window::{Message, Say};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-ifcdata-title",
};
const CODES: Message = Message {
    message_id: "ab-ifcdata-codes",
};
const RULES: Message = Message {
    message_id: "ab-ifcdata-rules",
};
const PEOPLE: Message = Message {
    message_id: "ab-ifcdata-people",
};
const EMAIL: Message = Message {
    message_id: "ab-ifcdata-email",
};
const GIVEN: Message = Message {
    message_id: "ab-ifcdata-given",
};
const FAMILY: Message = Message {
    message_id: "ab-ifcdata-family",
};
const COMPANY: Message = Message {
    message_id: "ab-ifcdata-company",
};
const ROLE: Message = Message {
    message_id: "ab-ifcdata-role",
};
const PHONE: Message = Message {
    message_id: "ab-ifcdata-phone",
};
const NO_PEOPLE: Message = Message {
    message_id: "ab-ifcdata-no-people",
};
const ADD_PERSON: Message = Message {
    message_id: "ab-ifcdata-add-person",
};
const COBIE: Message = Message {
    message_id: "ab-ifcdata-cobie",
};
const PEOPLE_NOTE: Message = Message {
    message_id: "ab-ifcdata-people-note",
};
const SYSTEM: Message = Message {
    message_id: "ab-ifcdata-system",
};
const CODE: Message = Message {
    message_id: "ab-ifcdata-code",
};
const NAME: Message = Message {
    message_id: "ab-ifcdata-name",
};
const FOR: Message = Message {
    message_id: "ab-ifcdata-for",
};
const SELECTION: Message = Message {
    message_id: "ab-ifcdata-selection",
};
const TYPES: Message = Message {
    message_id: "ab-ifcdata-types",
};
const GIVE: Message = Message {
    message_id: "ab-ifcdata-give",
};
const TAKE: Message = Message {
    message_id: "ab-ifcdata-take",
};
const NO_CODES: Message = Message {
    message_id: "ab-ifcdata-no-codes",
};
const CODES_NOTE: Message = Message {
    message_id: "ab-ifcdata-codes-note",
};
const SEVERAL: Message = Message {
    message_id: "ab-ifcdata-several",
};
const CATEGORY: Message = Message {
    message_id: "ab-ifcdata-category",
};
const ASKS: Message = Message {
    message_id: "ab-ifcdata-asks",
};
const SET: Message = Message {
    message_id: "ab-ifcdata-set",
};
const PROPERTY: Message = Message {
    message_id: "ab-ifcdata-property",
};
const ATTRIBUTE: Message = Message {
    message_id: "ab-ifcdata-attribute",
};
const VALUE: Message = Message {
    message_id: "ab-ifcdata-value",
};
const VALUE_HINT: Message = Message {
    message_id: "ab-ifcdata-value-hint",
};
const ADD: Message = Message {
    message_id: "ab-ifcdata-add",
};
const CHANGE: Message = Message {
    message_id: "ab-ifcdata-change",
};
const DELETE: Message = Message {
    message_id: "ab-ifcdata-delete",
};
const NO_RULES: Message = Message {
    message_id: "ab-ifcdata-no-rules",
};
const CHECK: Message = Message {
    message_id: "ab-ifcdata-check",
};
const EXPORT: Message = Message {
    message_id: "ab-ifcdata-export",
};
const RULES_NOTE: Message = Message {
    message_id: "ab-ifcdata-rules-note",
};
/// What a rule can ask for, in the order of the list.
const KINDS: [(Kind, &str, Message); 4] = [
    (
        Kind::Property,
        "property",
        Message {
            message_id: "ab-ifcdata-kind-property",
        },
    ),
    (
        Kind::Attribute,
        "attribute",
        Message {
            message_id: "ab-ifcdata-kind-attribute",
        },
    ),
    (
        Kind::Classification,
        "classification",
        Message {
            message_id: "ab-ifcdata-kind-classification",
        },
    ),
    (
        Kind::Material,
        "material",
        Message {
            message_id: "ab-ifcdata-kind-material",
        },
    ),
];

/// What gets a code.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Holder {
    #[default]
    Selection,
    Types,
    Category(Category),
}

/// What the window shows.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Page {
    #[default]
    Codes,
    Rules,
    People,
}

#[derive(Default)]
struct Window {
    open: bool,
    page: Page,
    person: Contact,
    /// The address of the person in the form; none for a new one.
    known: Option<String>,
    code: Code,
    holder: Holder,
    rule: Rule,
    /// The number of the rule in the form, from 0; none for a new one.
    chosen: Option<usize>,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window {
        rule: Rule { category: Category::Wall.key().to_owned(), ..Rule::default() },
        ..Window::default()
    });
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
}

/// Draws the window while it is open and a project is shown.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    WINDOW.with_borrow_mut(|w| {
        if !w.open {
            return;
        }
        let snapshot = cx
            .tab
            .and_then(|tab| Some(cx.app.tab(tab).ok()?.document().snapshot()));
        let Some(snapshot) = snapshot else {
            w.open = false;
            return;
        };
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let selected: Vec<ObjectId> = cx
            .view
            .as_ref()
            .map_or_else(Vec::new, |v| v.selection().to_vec());
        let (mut started, mut stays) = (Vec::new(), true);
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-ifcdata"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 16.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                ui.horizontal(|ui| {
                    for (page, name) in [
                        (Page::Codes, &CODES),
                        (Page::Rules, &RULES),
                        (Page::People, &PEOPLE),
                    ] {
                        ui.selectable_value(&mut w.page, page, say.text(name));
                    }
                });
                match w.page {
                    Page::Codes => codes(ui, w, (&snapshot, &selected), (&say, &mut started)),
                    Page::Rules => rules(ui, w, &snapshot, (&say, &mut started)),
                    Page::People => people(ui, w, &snapshot, (&say, &mut started)),
                }
            });
        w.open = stays;
        cx.actions.extend(started.into_iter().map(Action::Start));
    });
}

fn categories() -> impl Iterator<Item = Category> {
    Category::ALL.into_iter().chain(Category::STRUCTURAL)
}

fn text(ui: &mut Ui, label: String, value: &mut String) -> egui::Response {
    kit::field(ui, &label, |ui, id| {
        ui.add(kit::edit(value).char_limit(200)).labelled_by(id)
    })
}

/// The holders with the same code in one line: their names, or how many they are.
fn holder_name(snapshot: &Snapshot, of: &str, say: &Say<'_>) -> String {
    if let Some(category) = classification::category(of) {
        return (say.message)(category_label(category), &[]);
    }
    of.parse::<ObjectId>()
        .ok()
        .and_then(|id| {
            let object = spatial::get(snapshot, id)?;
            types::text(&object.values, 0).map(str::to_owned)
        })
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| of.chars().take(8).collect())
}

fn codes(
    ui: &mut Ui,
    w: &mut Window,
    (snapshot, selected): (&Snapshot, &[ObjectId]),
    (say, started): (&Say<'_>, &mut Vec<Intent>),
) {
    let kept = classification::all(snapshot);
    let mut groups: Vec<(&Code, Vec<&str>)> = Vec::new();
    for code in &kept {
        let same = |g: &&mut (&Code, Vec<&str>)| {
            g.0.system == code.system && g.0.code == code.code && g.0.name == code.name
        };
        match groups.iter_mut().find(same) {
            Some(group) => group.1.push(&code.of),
            None => groups.push((code, vec![&code.of])),
        }
    }
    if groups.is_empty() {
        kit::note(ui, &say.text(&NO_CODES));
    }
    let row = arc_ui::theme::tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("ab-ifcdata-codes")
        .max_height(row * 8.0)
        .show(ui, |ui| {
            for (code, holders) in &groups {
                let who = match holders.as_slice() {
                    [one] => holder_name(snapshot, one, say),
                    many => say.with(&SEVERAL, &[("count", many.len().to_string())]),
                };
                let label = format!("{} {} {}  {who}", code.system, code.code, code.name);
                let line = kit::Row {
                    label: &label,
                    selected: w.code == **code,
                    ..kit::Row::default()
                };
                if kit::row(ui, &line, |_| {}).clicked() {
                    w.code = (*code).clone();
                    if let Some(category) = classification::category(&code.of) {
                        w.holder = Holder::Category(category);
                    }
                }
            }
        });
    ui.separator();
    text(ui, say.text(&SYSTEM), &mut w.code.system);
    text(ui, say.text(&CODE), &mut w.code.code);
    text(ui, say.text(&NAME), &mut w.code.name);
    let holder_text = |holder: Holder| match holder {
        Holder::Selection => say.text(&SELECTION),
        Holder::Types => say.text(&TYPES),
        Holder::Category(c) => (say.message)(category_label(c), &[]),
    };
    kit::field(ui, &say.text(&FOR), |ui, label| {
        kit::combo("ab-ifcdata-for")
            .selected_text(holder_text(w.holder))
            .show_ui(ui, |ui| {
                let all = [Holder::Selection, Holder::Types]
                    .into_iter()
                    .chain(categories().map(Holder::Category));
                for holder in all {
                    ui.selectable_value(&mut w.holder, holder, holder_text(holder));
                }
            })
            .response
            .labelled_by(label);
    });
    let holders: Vec<String> = match w.holder {
        Holder::Selection => selected.iter().map(ToString::to_string).collect(),
        Holder::Types => {
            let mut ids: Vec<String> = selected
                .iter()
                .filter_map(|id| {
                    let object = spatial::get(snapshot, *id)?;
                    classification::type_id(snapshot, &object).map(|t| t.to_string())
                })
                .collect();
            ids.sort_unstable();
            ids.dedup();
            ids
        }
        Holder::Category(c) => vec![c.key().to_owned()],
    };
    let system = w.code.system.trim();
    let ready = !system.is_empty() && !holders.is_empty();
    ui.horizontal(|ui| {
        let give = ready && !w.code.code.trim().is_empty();
        let intent = Intent::new(CLASSIFICATION_SET)
            .with("holders", serde_json::json!(holders))
            .with("system", system);
        if kit::primary(ui, &say.text(&GIVE), give).clicked() {
            started.push(
                intent
                    .clone()
                    .with("code", w.code.code.trim())
                    .with("title", w.code.name.trim()),
            );
        }
        let take = egui::Button::new(say.text(&TAKE));
        if ui.add_enabled(ready, take).clicked() {
            started.push(intent);
        }
    });
    kit::note(ui, &say.text(&CODES_NOTE));
}

/// What a rule asks for, in the words of the person.
fn rule_text(rule: &Rule, say: &Say<'_>) -> String {
    let category = classification::category(&rule.category)
        .map_or_else(String::new, |c| (say.message)(category_label(c), &[]));
    let what = match rule.kind {
        Kind::Property => format!("{}.{}", rule.set, rule.name),
        Kind::Attribute => rule.name.clone(),
        Kind::Classification => rule.set.clone(),
        Kind::Material => KINDS
            .iter()
            .find(|k| k.0 == rule.kind)
            .map(|k| say.text(&k.2))
            .unwrap_or_default(),
    };
    if rule.value.is_empty() {
        format!("{category}: {what}")
    } else {
        format!("{category}: {what} = {}", rule.value)
    }
}

fn rules(
    ui: &mut Ui,
    w: &mut Window,
    snapshot: &Snapshot,
    (say, started): (&Say<'_>, &mut Vec<Intent>),
) {
    let kept = requirement::all(snapshot);
    if w.chosen.is_some_and(|at| at >= kept.len()) {
        w.chosen = None;
    }
    if kept.is_empty() {
        kit::note(ui, &say.text(&NO_RULES));
    }
    let row = arc_ui::theme::tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("ab-ifcdata-rules")
        .max_height(row * 8.0)
        .show(ui, |ui| {
            for (at, rule) in kept.iter().enumerate() {
                let label = rule_text(rule, say);
                let line = kit::Row {
                    label: &label,
                    selected: w.chosen == Some(at),
                    ..kit::Row::default()
                };
                if kit::row(ui, &line, |_| {}).clicked() {
                    w.chosen = Some(at);
                    w.rule = rule.clone();
                }
            }
        });
    ui.separator();
    rule_form(ui, &mut w.rule, say);
    let intent = |kind: &str, r: &Rule| {
        Intent::new(REQUIREMENT_SET)
            .with("category", r.category.clone())
            .with("kind", kind)
            .with("set", r.set.trim())
            .with("name", r.name.trim())
            .with("value", r.value.trim())
    };
    let kind = KINDS
        .iter()
        .find(|k| k.0 == w.rule.kind)
        .map_or("property", |k| k.1);
    ui.horizontal(|ui| {
        let sound = w.rule.sound();
        let new = sound && !kept.contains(&w.rule);
        if kit::primary(ui, &say.text(&ADD), new).clicked() {
            started.push(intent(kind, &w.rule));
        }
        if let Some(at) = w.chosen {
            let change = egui::Button::new(say.text(&CHANGE));
            if ui.add_enabled(new, change).clicked() {
                started.push(intent(kind, &w.rule).with("replaces", at + 1));
            }
            if kit::danger(ui, &say.text(&DELETE)).clicked() {
                started.push(
                    Intent::new(REQUIREMENT_DELETE).with("rules", serde_json::json!([at + 1])),
                );
                w.chosen = None;
            }
        }
    });
    ui.separator();
    ui.horizontal(|ui| {
        for (label, command) in [(&CHECK, ISSUE_FROM_REQUIREMENTS), (&EXPORT, EXPORT_IDS)] {
            let button = egui::Button::new(say.text(label));
            if ui.add_enabled(!kept.is_empty(), button).clicked() {
                started.push(Intent::new(command));
            }
        }
    });
    kit::note(ui, &say.text(&RULES_NOTE));
}

fn people(
    ui: &mut Ui,
    w: &mut Window,
    snapshot: &Snapshot,
    (say, started): (&Say<'_>, &mut Vec<Intent>),
) {
    let kept = contact::all(snapshot);
    if w.known
        .as_ref()
        .is_some_and(|k| !kept.iter().any(|c| c.email == *k))
    {
        w.known = None;
    }
    if kept.is_empty() {
        kit::note(ui, &say.text(&NO_PEOPLE));
    }
    let row = arc_ui::theme::tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("ab-ifcdata-people")
        .max_height(row * 8.0)
        .show(ui, |ui| {
            for person in &kept {
                let label = format!("{}  {}  {}", person.name(), person.company, person.email);
                let line = kit::Row {
                    label: label.trim(),
                    selected: w.known.as_ref() == Some(&person.email),
                    ..kit::Row::default()
                };
                if kit::row(ui, &line, |_| {}).clicked() {
                    w.known = Some(person.email.clone());
                    w.person = person.clone();
                }
            }
        });
    ui.separator();
    let p = &mut w.person;
    for (label, value) in [
        (&EMAIL, &mut p.email),
        (&GIVEN, &mut p.given),
        (&FAMILY, &mut p.family),
        (&COMPANY, &mut p.company),
        (&ROLE, &mut p.role),
        (&PHONE, &mut p.phone),
    ] {
        text(ui, say.text(label), value);
    }
    let person = Contact {
        email: w.person.email.trim().to_owned(),
        ..w.person.clone()
    };
    let taken = |but: Option<&str>| {
        kept.iter().any(|c| {
            but != Some(c.email.as_str()) && archbuilder_model::names::same(&c.email, &person.email)
        })
    };
    let intent = Intent::new(CONTACT_SET)
        .with("email", person.email.clone())
        .with("given", person.given.trim())
        .with("family", person.family.trim())
        .with("company", person.company.trim())
        .with("role", person.role.trim())
        .with("phone", person.phone.trim());
    ui.horizontal(|ui| {
        let new = person.sound() && !taken(None);
        if kit::primary(ui, &say.text(&ADD_PERSON), new).clicked() {
            started.push(intent.clone());
        }
        if let Some(known) = w.known.clone() {
            let changed = person.sound() && !taken(Some(&known)) && !kept.contains(&person);
            let change = egui::Button::new(say.text(&CHANGE));
            if ui.add_enabled(changed, change).clicked() {
                started.push(intent.with("replaces", known.clone()));
                w.known = Some(person.email.clone());
            }
            if kit::danger(ui, &say.text(&DELETE)).clicked() {
                started.push(Intent::new(CONTACT_DELETE).with("email", known));
                w.known = None;
            }
        }
    });
    ui.separator();
    if ui.button(say.text(&COBIE)).clicked() {
        started.push(Intent::new(EXPORT_COBIE));
    }
    kit::note(ui, &say.text(&PEOPLE_NOTE));
}

fn rule_form(ui: &mut Ui, rule: &mut Rule, say: &Say<'_>) {
    let name_of = |key: &str| {
        classification::category(key)
            .map_or_else(String::new, |c| (say.message)(category_label(c), &[]))
    };
    kit::field(ui, &say.text(&CATEGORY), |ui, label| {
        kit::combo("ab-ifcdata-category")
            .selected_text(name_of(&rule.category))
            .show_ui(ui, |ui| {
                for c in categories() {
                    let key = c.key().to_owned();
                    let name = name_of(&key);
                    ui.selectable_value(&mut rule.category, key, name);
                }
            })
            .response
            .labelled_by(label);
    });
    kit::field(ui, &say.text(&ASKS), |ui, label| {
        let shown = KINDS.iter().find(|k| k.0 == rule.kind);
        kit::combo("ab-ifcdata-kind")
            .selected_text(shown.map(|k| say.text(&k.2)).unwrap_or_default())
            .show_ui(ui, |ui| {
                for (kind, _, name) in &KINDS {
                    ui.selectable_value(&mut rule.kind, *kind, say.text(name));
                }
            })
            .response
            .labelled_by(label);
    });
    match rule.kind {
        Kind::Property => {
            text(ui, say.text(&SET), &mut rule.set);
            text(ui, say.text(&PROPERTY), &mut rule.name);
        }
        Kind::Attribute => {
            text(ui, say.text(&ATTRIBUTE), &mut rule.name);
        }
        Kind::Classification => {
            text(ui, say.text(&SYSTEM), &mut rule.set);
        }
        Kind::Material => {}
    }
    text(ui, say.text(&VALUE), &mut rule.value).on_hover_text(say.text(&VALUE_HINT));
}
