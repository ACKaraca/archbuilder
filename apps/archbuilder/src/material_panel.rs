//! The materials panel: the materials of the active document, one of them in a form. Edits are
//! made in the form and sent together by Apply as one `archbuilder.material.set`, so one undo
//! step; New, Delete and "From types" send their commands. Which material a name in a layer
//! means is decided by the model ([`archbuilder_model::material`]); this panel only shows it.
//! Also the color of a material for the 3D view ([`shade`]) and the elements to draw again when
//! a material changes ([`dependents`]).

use arc_app::shell::{Action, Panel, PanelContext};
use arc_base::{Color, ObjectId};
use arc_doc::Snapshot;
use arc_doc::events::Changes;
use arc_ui::egui::{self, Ui};
use arc_ui::{Intent, Localize};
use archbuilder_commands::material::{
    MATERIAL_CREATE, MATERIAL_CREATE_MISSING, MATERIAL_DELETE, MATERIAL_SET, color_text,
};
use archbuilder_model::element_type::{Layers, TypeKind, type_of};
use archbuilder_model::material::{Class, Library, Material, Pattern};
use archbuilder_model::spatial;
use archbuilder_model::types::{CEILING, FLOOR, MATERIAL, ROOF, WALL};

/// A message of the application.
struct Message {
    message_id: &'static str,
}

const NONE: Message = Message {
    message_id: "ab-materials-none",
};
const ADD: Message = Message {
    message_id: "ab-materials-add",
};
const NEW_NAME: Message = Message {
    message_id: "ab-materials-new-name",
};
const FROM_TYPES: Message = Message {
    message_id: "ab-materials-from-types",
};
const APPLY: Message = Message {
    message_id: "ab-materials-apply",
};
const REVERT: Message = Message {
    message_id: "ab-materials-revert",
};
const DELETE: Message = Message {
    message_id: "ab-materials-delete",
};

const CLASSES: [(Class, Message); 10] = [
    (
        Class::Generic,
        Message {
            message_id: "ab-material-class-generic",
        },
    ),
    (
        Class::Concrete,
        Message {
            message_id: "ab-material-class-concrete",
        },
    ),
    (
        Class::Masonry,
        Message {
            message_id: "ab-material-class-masonry",
        },
    ),
    (
        Class::Metal,
        Message {
            message_id: "ab-material-class-metal",
        },
    ),
    (
        Class::Wood,
        Message {
            message_id: "ab-material-class-wood",
        },
    ),
    (
        Class::Insulation,
        Message {
            message_id: "ab-material-class-insulation",
        },
    ),
    (
        Class::Gypsum,
        Message {
            message_id: "ab-material-class-gypsum",
        },
    ),
    (
        Class::Glass,
        Message {
            message_id: "ab-material-class-glass",
        },
    ),
    (
        Class::Earth,
        Message {
            message_id: "ab-material-class-earth",
        },
    ),
    (
        Class::Finish,
        Message {
            message_id: "ab-material-class-finish",
        },
    ),
];

const PATTERNS: [(Pattern, Message); 13] = [
    (
        Pattern::None,
        Message {
            message_id: "ab-material-pattern-none",
        },
    ),
    (
        Pattern::Solid,
        Message {
            message_id: "ab-material-pattern-solid",
        },
    ),
    (
        Pattern::Concrete,
        Message {
            message_id: "ab-material-pattern-concrete",
        },
    ),
    (
        Pattern::Brick,
        Message {
            message_id: "ab-material-pattern-brick",
        },
    ),
    (
        Pattern::InsulationSoft,
        Message {
            message_id: "ab-material-pattern-insulation-soft",
        },
    ),
    (
        Pattern::InsulationRigid,
        Message {
            message_id: "ab-material-pattern-insulation-rigid",
        },
    ),
    (
        Pattern::Wood,
        Message {
            message_id: "ab-material-pattern-wood",
        },
    ),
    (
        Pattern::Earth,
        Message {
            message_id: "ab-material-pattern-earth",
        },
    ),
    (
        Pattern::Gravel,
        Message {
            message_id: "ab-material-pattern-gravel",
        },
    ),
    (
        Pattern::Gypsum,
        Message {
            message_id: "ab-material-pattern-gypsum",
        },
    ),
    (
        Pattern::Steel,
        Message {
            message_id: "ab-material-pattern-steel",
        },
    ),
    (
        Pattern::Tile,
        Message {
            message_id: "ab-material-pattern-tile",
        },
    ),
    (
        Pattern::Sand,
        Message {
            message_id: "ab-material-pattern-sand",
        },
    ),
];

/// The numbers of the form: parameter name, label, upper bound and the value of a material.
type Number = (
    &'static str,
    Message,
    (f64, f64),
    fn(&mut Material) -> &mut f64,
);

const NUMBERS: [Number; 7] = [
    (
        "transparency",
        Message {
            message_id: "ab-materials-transparency",
        },
        archbuilder_model::material::UNIT_RANGE,
        |m| &mut m.transparency,
    ),
    (
        "density",
        Message {
            message_id: "ab-materials-density",
        },
        archbuilder_model::material::DENSITY_RANGE,
        |m| &mut m.density,
    ),
    (
        "conductivity",
        Message {
            message_id: "ab-materials-conductivity",
        },
        archbuilder_model::material::CONDUCTIVITY_RANGE,
        |m| &mut m.conductivity,
    ),
    (
        "heat_capacity",
        Message {
            message_id: "ab-materials-heat-capacity",
        },
        archbuilder_model::material::HEAT_CAPACITY_RANGE,
        |m| &mut m.heat_capacity,
    ),
    (
        "carbon_factor",
        Message {
            message_id: "ab-materials-carbon",
        },
        archbuilder_model::material::CARBON_RANGE,
        |m| &mut m.carbon_factor,
    ),
    (
        "unit_cost",
        Message {
            message_id: "ab-materials-cost",
        },
        archbuilder_model::material::COST_RANGE,
        |m| &mut m.unit_cost,
    ),
    (
        "roughness",
        Message {
            message_id: "ab-materials-roughness",
        },
        archbuilder_model::material::UNIT_RANGE,
        |m| &mut m.roughness,
    ),
];

const NAME: Message = Message {
    message_id: "ab-materials-name",
};
const CLASS: Message = Message {
    message_id: "ab-materials-class",
};
const PATTERN: Message = Message {
    message_id: "ab-materials-pattern",
};
const COLOR: Message = Message {
    message_id: "ab-materials-color",
};
const CUT_COLOR: Message = Message {
    message_id: "ab-materials-cut-color",
};
const KEYNOTE: Message = Message {
    message_id: "ab-materials-keynote",
};
const DESCRIPTION: Message = Message {
    message_id: "ab-materials-description",
};

fn say(localize: &dyn Localize, message: &Message) -> String {
    localize
        .message(message.message_id, &[])
        .unwrap_or_else(|| message.message_id.to_owned())
}

/// The 3D color of the material named `name`, or `fallback` when there is no such material.
#[must_use]
pub fn shade(library: &Library, name: &str, fallback: Color) -> Color {
    library.get(name).map_or(fallback, Material::shade)
}

/// The material name of the first layer of the type of `object` that has a thickness: the top of
/// a floor, the outside of a roof. Empty without one.
#[must_use]
pub fn face_material(
    snapshot: &Snapshot,
    kind: TypeKind,
    values: &[Option<arc_doc::Value>],
) -> String {
    type_of(snapshot, kind, values)
        .and_then(|t| Layers::from_values(&t.values))
        .and_then(|l| l.layers.into_iter().find(|l| l.thickness > 1.0e-9))
        .map(|l| l.material)
        .unwrap_or_default()
}

/// The elements to draw again after a commit that changed a material: every layered element.
#[must_use]
pub fn dependents(snapshot: &Snapshot, changes: &Changes) -> Vec<ObjectId> {
    let Changes::Listed(by_type) = changes else {
        return Vec::new();
    };
    if !by_type.keys().any(|k| k.as_str() == MATERIAL) {
        return Vec::new();
    }
    [WALL, FLOOR, ROOF, CEILING]
        .into_iter()
        .flat_map(|key| spatial::objects(snapshot, key))
        .map(|o| o.id)
        .collect()
}

/// The parameters of `archbuilder.material.set` for the values of `draft` that differ from
/// `saved`; `None` when nothing differs.
#[must_use]
pub fn changes(id: ObjectId, saved: &Material, draft: &Material) -> Option<Intent> {
    if saved == draft {
        return None;
    }
    let mut intent = Intent::new(MATERIAL_SET).with("material", id.to_string());
    let mut text = |name: &str, old: &str, new: &str| {
        if old != new {
            intent = std::mem::replace(&mut intent, Intent::new(MATERIAL_SET)).with(name, new);
        }
    };
    text("name", &saved.name, &draft.name);
    text("class", saved.class.name(), draft.class.name());
    text(
        "cut_pattern",
        saved.cut_pattern.name(),
        draft.cut_pattern.name(),
    );
    text("color", &color_text(saved.color), &color_text(draft.color));
    let cut = |m: &Material| m.cut_color.map(color_text).unwrap_or_default();
    text("cut_color", &cut(saved), &cut(draft));
    text("keynote", &saved.keynote, &draft.keynote);
    text("description", &saved.description, &draft.description);
    let (mut a, mut b) = (saved.clone(), draft.clone());
    for (name, _, _, value) in &NUMBERS {
        let new = *value(&mut b);
        if (*value(&mut a) - new).abs() > f64::EPSILON {
            intent = intent.with(*name, new);
        }
    }
    Some(intent)
}

/// An sRGB color button over a linear color.
fn color_button(ui: &mut Ui, color: &mut Color) {
    let hex = color_text(*color);
    let byte = |at: usize| {
        hex.get(at..at + 2)
            .and_then(|h| u8::from_str_radix(h, 16).ok())
            .unwrap_or(0)
    };
    let mut srgb = [byte(1), byte(3), byte(5)];
    if ui.color_edit_button_srgb(&mut srgb).changed() {
        let [r, g, b] = srgb.map(|c| {
            let s = f32::from(c) / 255.0;
            if s <= 0.040_45 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        });
        *color = Color::new(r, g, b, 1.0);
    }
}

/// The panel.
#[derive(Default)]
pub struct MaterialPanel {
    /// The material in the form.
    chosen: Option<ObjectId>,
    /// The material as read when the form was filled, and the form.
    form: Option<(ObjectId, Material, Material)>,
    /// The name typed for a new material.
    new_name: String,
}

impl MaterialPanel {
    fn form(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let localize = cx.localize;
        let separator = archbuilder_model::units::decimal_separator(cx.language);
        let Some((id, saved, draft)) = self.form.as_mut() else {
            return;
        };
        egui::Grid::new("ab-materials-form")
            .num_columns(2)
            .show(ui, |ui| {
                ui.label(say(localize, &NAME));
                ui.text_edit_singleline(&mut draft.name);
                ui.end_row();
                ui.label(say(localize, &CLASS));
                let label = |class: Class| {
                    CLASSES
                        .iter()
                        .find(|(c, _)| *c == class)
                        .map(|(_, m)| say(localize, m))
                        .unwrap_or_default()
                };
                egui::ComboBox::from_id_salt("ab-materials-class")
                    .selected_text(label(draft.class))
                    .show_ui(ui, |ui| {
                        for (class, _) in &CLASSES {
                            ui.selectable_value(&mut draft.class, *class, label(*class));
                        }
                    });
                ui.end_row();
                ui.label(say(localize, &PATTERN));
                let label = |pattern: Pattern| {
                    PATTERNS
                        .iter()
                        .find(|(p, _)| *p == pattern)
                        .map(|(_, m)| say(localize, m))
                        .unwrap_or_default()
                };
                egui::ComboBox::from_id_salt("ab-materials-pattern")
                    .selected_text(label(draft.cut_pattern))
                    .show_ui(ui, |ui| {
                        for (pattern, _) in &PATTERNS {
                            ui.selectable_value(&mut draft.cut_pattern, *pattern, label(*pattern));
                        }
                    });
                ui.end_row();
                ui.label(say(localize, &COLOR));
                color_button(ui, &mut draft.color);
                ui.end_row();
                ui.label(say(localize, &CUT_COLOR));
                ui.horizontal(|ui| {
                    let mut own = draft.cut_color.is_some();
                    if ui.checkbox(&mut own, "").changed() {
                        draft.cut_color = own.then_some(draft.color);
                    }
                    if let Some(color) = draft.cut_color.as_mut() {
                        color_button(ui, color);
                    }
                });
                ui.end_row();
                for (_, message, (low, high), value) in &NUMBERS {
                    ui.label(say(localize, message));
                    let step = ((high - low) / 1.0e4).clamp(0.01, 10.0);
                    ui.add(
                        egui::DragValue::new(value(draft))
                            .range(*low..=*high)
                            .speed(step)
                            .custom_formatter(move |v, _| {
                                archbuilder_model::schedule::plain(v)
                                    .replace('.', &separator.to_string())
                            })
                            .custom_parser(|t| t.trim().replace(',', ".").parse().ok()),
                    );
                    ui.end_row();
                }
                ui.label(say(localize, &KEYNOTE));
                ui.text_edit_singleline(&mut draft.keynote);
                ui.end_row();
                ui.label(say(localize, &DESCRIPTION));
                ui.text_edit_singleline(&mut draft.description);
                ui.end_row();
            });
        let pending = changes(*id, saved, draft);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(pending.is_some(), egui::Button::new(say(localize, &APPLY)))
                .clicked()
                && let Some(intent) = pending
            {
                cx.actions.push(Action::Intent(intent));
            }
            if ui.button(say(localize, &REVERT)).clicked() {
                *draft = saved.clone();
            }
            if ui.button(say(localize, &DELETE)).clicked() {
                cx.actions.push(Action::Intent(
                    Intent::new(MATERIAL_DELETE).with("material", id.to_string()),
                ));
            }
        });
    }
}

impl Panel for MaterialPanel {
    fn show(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let Some(tab) = cx.tab.and_then(|t| cx.app.tab(t).ok()) else {
            return;
        };
        let snapshot = tab.document().snapshot();
        let library = Library::of(&snapshot);
        let all: Vec<(ObjectId, &Material)> = library.iter().collect();
        if !self
            .chosen
            .is_some_and(|c| all.iter().any(|(i, _)| *i == c))
        {
            self.chosen = all.first().map(|(i, _)| *i);
        }
        ui.horizontal(|ui| {
            let name = all
                .iter()
                .find(|(i, _)| Some(*i) == self.chosen)
                .map_or_else(|| say(cx.localize, &NONE), |(_, m)| m.name.clone());
            egui::ComboBox::from_id_salt("ab-materials-choose")
                .selected_text(name)
                .show_ui(ui, |ui| {
                    for (id, m) in &all {
                        ui.selectable_value(&mut self.chosen, Some(*id), &m.name);
                    }
                });
            ui.add(
                egui::TextEdit::singleline(&mut self.new_name)
                    .hint_text(say(cx.localize, &NEW_NAME))
                    .desired_width(140.0),
            );
            let name = self.new_name.trim();
            if ui
                .add_enabled(!name.is_empty(), egui::Button::new(say(cx.localize, &ADD)))
                .clicked()
            {
                cx.actions.push(Action::Intent(
                    Intent::new(MATERIAL_CREATE).with("name", name),
                ));
                self.new_name.clear();
            }
            if ui.button(say(cx.localize, &FROM_TYPES)).clicked() {
                cx.actions
                    .push(Action::Intent(Intent::new(MATERIAL_CREATE_MISSING)));
            }
        });
        // The form follows the choice and the document: an applied, undone or foreign change
        // fills it again.
        let current = all
            .iter()
            .find(|(i, _)| Some(*i) == self.chosen)
            .map(|(i, m)| (*i, (*m).clone()));
        match current {
            Some((id, material)) => {
                if !self
                    .form
                    .as_ref()
                    .is_some_and(|(i, saved, _)| *i == id && *saved == material)
                {
                    self.form = Some((id, material.clone(), material));
                }
            }
            None => self.form = None,
        }
        egui::ScrollArea::vertical().show(ui, |ui| self.form(ui, cx));
    }
}

#[cfg(test)]
mod tests {
    use arc_base::id::Identifier;

    use super::*;

    #[test]
    fn apply_sends_only_what_changed() {
        let id = ObjectId::from_u128(3);
        let saved = Material::of_class("Brick", Class::Masonry);
        assert!(changes(id, &saved, &saved).is_none());
        let mut draft = saved.clone();
        draft.density = 1700.0;
        draft.cut_pattern = Pattern::Solid;
        let intent = changes(id, &saved, &draft).unwrap();
        assert_eq!(intent.command, MATERIAL_SET);
        let mut keys: Vec<&str> = intent.params.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["cut_pattern", "density", "material"]);
    }
}
