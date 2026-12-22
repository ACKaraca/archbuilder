//! The visibility panel of the open view: its template, what each category shows and how, and its
//! filters. Every control runs a command, so each change is one undo step.

use arc_app::shell::{Action, Panel, PanelContext};
use arc_base::ObjectId;
use arc_base::error::Value as Arg;
use arc_doc::{Object, Snapshot, Value};
use arc_ui::egui::{self, Ui};
use arc_ui::{Intent, Localize};
use archbuilder_commands::graphics as commands;
use archbuilder_model::graphics::{self, Override};
use archbuilder_model::view::Category;
use archbuilder_model::{spatial, types};

fn say(localize: &dyn Localize, id: &str) -> String {
    localize.message(id, &[]).unwrap_or_else(|| id.to_owned())
}

struct Message {
    message_id: &'static str,
}

/// The label of a category. The match is exhaustive, so a new category cannot go unnamed.
const fn category_label_of(category: Category) -> Message {
    match category {
        Category::Wall => Message {
            message_id: "ab-graphics-cat-wall",
        },
        Category::Floor => Message {
            message_id: "ab-graphics-cat-floor",
        },
        Category::Roof => Message {
            message_id: "ab-graphics-cat-roof",
        },
        Category::Ceiling => Message {
            message_id: "ab-graphics-cat-ceiling",
        },
        Category::Door => Message {
            message_id: "ab-graphics-cat-door",
        },
        Category::Window => Message {
            message_id: "ab-graphics-cat-window",
        },
        Category::Stair => Message {
            message_id: "ab-graphics-cat-stair",
        },
        Category::Room => Message {
            message_id: "ab-graphics-cat-room",
        },
        Category::Opening => Message {
            message_id: "ab-graphics-cat-opening",
        },
        Category::Railing => Message {
            message_id: "ab-graphics-cat-railing",
        },
        Category::Ramp => Message {
            message_id: "ab-graphics-cat-ramp",
        },
        Category::Component => Message {
            message_id: "ab-graphics-cat-component",
        },
        Category::Duct => Message {
            message_id: "ab-graphics-cat-duct",
        },
        Category::Pipe => Message {
            message_id: "ab-graphics-cat-pipe",
        },
        Category::Electrical => Message {
            message_id: "ab-graphics-cat-electrical",
        },
        Category::Column => Message {
            message_id: "ab-graphics-cat-column",
        },
        Category::Framing => Message {
            message_id: "ab-graphics-cat-framing",
        },
        Category::Foundation => Message {
            message_id: "ab-graphics-cat-foundation",
        },
        Category::Rebar => Message {
            message_id: "ab-graphics-cat-rebar",
        },
    }
}

fn category_label(category: Category) -> &'static str {
    category_label_of(category).message_id
}

const NO_VIEW: Message = Message {
    message_id: "ab-graphics-no-view",
};
const VIEW: Message = Message {
    message_id: "ab-graphics-view",
};
const TEMPLATE: Message = Message {
    message_id: "ab-graphics-template",
};
const NONE: Message = Message {
    message_id: "ab-graphics-none",
};
const TEMPLATE_NEW: Message = Message {
    message_id: "ab-graphics-template-new",
};
const TEMPLATE_DELETE: Message = Message {
    message_id: "ab-graphics-template-delete",
};
const EXTRAS: Message = Message {
    message_id: "ab-graphics-extras",
};
const EXTRA_ROOMS: Message = Message {
    message_id: "ab-graphics-extra-rooms",
};
const EXTRA_GRIDS: Message = Message {
    message_id: "ab-graphics-extra-grids",
};
const EXTRA_LEVELS: Message = Message {
    message_id: "ab-graphics-extra-levels",
};
const CONTROLLED: Message = Message {
    message_id: "ab-graphics-controlled",
};
const HEADINGS: [Message; 6] = [
    Message {
        message_id: "ab-graphics-category",
    },
    Message {
        message_id: "ab-graphics-shown",
    },
    Message {
        message_id: "ab-graphics-color",
    },
    Message {
        message_id: "ab-graphics-weight",
    },
    Message {
        message_id: "ab-graphics-halftone",
    },
    Message {
        message_id: "ab-graphics-style",
    },
];
const RESET: Message = Message {
    message_id: "ab-graphics-reset",
};
const FILTERS: Message = Message {
    message_id: "ab-graphics-filters",
};
const FILTER_ADD: Message = Message {
    message_id: "ab-graphics-filter-add",
};
const FILTER_REMOVE: Message = Message {
    message_id: "ab-graphics-filter-remove",
};
const FILTER_NEW: Message = Message {
    message_id: "ab-graphics-filter-new",
};
const FILTER_NAME: Message = Message {
    message_id: "ab-graphics-filter-name",
};
const FILTER_RULE: Message = Message {
    message_id: "ab-graphics-filter-rule",
};
const FILTER_CREATE: Message = Message {
    message_id: "ab-graphics-filter-create",
};

const PARTS: Message = Message {
    message_id: "ab-graphics-parts",
};
const PARTS_HINT: Message = Message {
    message_id: "ab-graphics-parts-hint",
};
const CROP: Message = Message {
    message_id: "ab-graphics-crop",
};
const CROP_REMOVE: Message = Message {
    message_id: "ab-graphics-crop-remove",
};
const CALLOUT: Message = Message {
    message_id: "ab-graphics-callout",
};
const DEPENDENT: Message = Message {
    message_id: "ab-graphics-dependent",
};
const FAINT: Message = Message {
    message_id: "ab-graphics-element-halftone",
};
const HIGHLIGHT: Message = Message {
    message_id: "ab-graphics-element-color",
};
const ELEMENTS_RESET: Message = Message {
    message_id: "ab-graphics-element-clear",
};
const INTERIOR: Message = Message {
    message_id: "ab-graphics-interior",
};

/// The panel.
#[derive(Default)]
pub struct GraphicsPanel {
    name: String,
    rule: String,
    categories: Vec<Category>,
}

/// The view shown in the tab: its plan view or model view record.
fn open_view(cx: &PanelContext<'_>, snapshot: &Snapshot) -> Option<std::sync::Arc<Object>> {
    let tab = cx.tab?;
    let id = crate::plan_state::current_in(tab, snapshot)
        .or_else(|| crate::plan_state::model_in(tab, snapshot))?;
    spatial::get(snapshot, id)
}

fn named(snapshot: &Snapshot, key: &str) -> Vec<(ObjectId, String)> {
    let mut out: Vec<(ObjectId, String)> = spatial::objects(snapshot, key)
        .iter()
        .map(|o| {
            let name = types::text(&o.values, 0).unwrap_or_default();
            (o.id, name.to_owned())
        })
        .collect();
    out.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
    out
}

/// The intent of a graphics command on `view` with the whole override `o`.
fn set(command: &str, view: ObjectId, o: &Override) -> Intent {
    let mut intent = Intent::new(command).with("view", view.to_string());
    if let Some(v) = o.visible {
        intent = intent.with("visible", v);
    }
    if let Some(c) = &o.color {
        intent = intent.with("color", c.as_str());
    }
    if let Some(w) = o.weight {
        intent = intent.with("weight", w);
    }
    if let Some(h) = o.halftone {
        intent = intent.with("halftone", h);
    }
    intent
}

/// A color button for `#rrggbb`; the new color when the user chose one.
fn color_button(ui: &mut Ui, color: Option<&str>) -> Option<String> {
    let mut rgb = color
        .and_then(graphics::parse_color)
        .unwrap_or([128, 128, 128]);
    let response = ui.color_edit_button_srgb(&mut rgb);
    // The picker reports every step of a drag; the command runs when the pointer is let go.
    let [r, g, b] = rgb;
    let id = response.id.with("ab-color");
    if response.changed() {
        ui.data_mut(|d| d.insert_temp(id, [r, g, b]));
    }
    if ui.input(|i| i.pointer.any_down()) {
        return None;
    }
    ui.data_mut(|d| d.remove_temp::<[u8; 3]>(id))
        .map(|[r, g, b]| format!("#{r:02x}{g:02x}{b:02x}"))
}

/// The color a category has in every view, with its reset button.
fn style_cell(
    ui: &mut Ui,
    localize: &dyn Localize,
    category: Category,
    style: Option<&Override>,
    actions: &mut Vec<Intent>,
) {
    ui.horizontal(|ui| {
        let style_intent = || Intent::new(commands::STYLE_SET).with("category", category.key());
        if let Some(new) = color_button(ui, style.and_then(|s| s.color.as_deref())) {
            let mut intent = style_intent().with("color", new);
            if let Some(w) = style.and_then(|s| s.weight) {
                intent = intent.with("weight", w);
            }
            actions.push(intent);
        }
        if style.is_some() && ui.button(say(localize, RESET.message_id)).clicked() {
            actions.push(style_intent());
        }
    });
}

impl GraphicsPanel {
    fn template(
        ui: &mut Ui,
        localize: &dyn Localize,
        snapshot: &Snapshot,
        view: &Object,
        actions: &mut Vec<Intent>,
    ) {
        let templates = named(snapshot, types::VIEW_TEMPLATE);
        let key = spatial::type_of(snapshot, view.id).unwrap_or_default();
        let current = graphics::slots(&key).and_then(|[at, ..]| match view.values.get(at) {
            Some(Some(Value::Reference(id))) => templates.iter().find(|(t, _)| t == id),
            _ => None,
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(say(localize, TEMPLATE.message_id));
            egui::ComboBox::from_id_salt("ab-graphics-template")
                .selected_text(
                    current.map_or_else(|| say(localize, NONE.message_id), |(_, n)| n.clone()),
                )
                .show_ui(ui, |ui| {
                    let apply = || {
                        Intent::new(commands::TEMPLATE_APPLY)
                            .with("views", vec![view.id.to_string()])
                    };
                    if ui
                        .selectable_label(current.is_none(), say(localize, NONE.message_id))
                        .clicked()
                    {
                        actions.push(apply());
                    }
                    for (id, name) in &templates {
                        let on = current.is_some_and(|(c, _)| c == id);
                        if ui.selectable_label(on, name).clicked() {
                            actions.push(apply().with("template", id.to_string()));
                        }
                    }
                });
            if ui.button(say(localize, TEMPLATE_NEW.message_id)).clicked() {
                let base = types::text(&view.values, 0).unwrap_or_default();
                let free = std::iter::once(base.to_owned())
                    .chain((2..).map(|n| format!("{base} {n}")))
                    .find(|n| !templates.iter().any(|(_, t)| t == n))
                    .unwrap_or_default();
                actions.push(
                    Intent::new(commands::TEMPLATE_CREATE)
                        .with("name", free)
                        .with("view", view.id.to_string()),
                );
            }
            if let Some((id, _)) = current
                && ui
                    .button(say(localize, TEMPLATE_DELETE.message_id))
                    .clicked()
            {
                actions
                    .push(Intent::new(commands::TEMPLATE_DELETE).with("template", id.to_string()));
            }
        });
    }

    fn categories(
        ui: &mut Ui,
        localize: &dyn Localize,
        snapshot: &Snapshot,
        view: &Object,
        actions: &mut Vec<Intent>,
        separator: char,
    ) {
        let key = spatial::type_of(snapshot, view.id).unwrap_or_default();
        let shown = |category: Category| -> bool {
            if key == types::PLAN_VIEW {
                archbuilder_model::view::settings_of(snapshot, view)
                    .is_none_or(|v| v.shows(category))
            } else {
                archbuilder_model::model_view::effective(snapshot, view)
                    .is_none_or(|v| v.shows(category))
            }
        };
        let own = graphics::of_view(snapshot, view).categories;
        let styles = graphics::object_styles(snapshot);
        let overrides_locked = graphics::controls(snapshot, view, "overrides");
        egui::Grid::new("ab-graphics-categories")
            .striped(true)
            .show(ui, |ui| {
                for heading in &HEADINGS {
                    ui.strong(say(localize, heading.message_id));
                }
                ui.end_row();
                for category in Category::ALL {
                    ui.label(say(localize, category_label(category)));
                    let mut on = shown(category);
                    let locked = graphics::controls(snapshot, view, category.field());
                    let response = ui.add_enabled(!locked, egui::Checkbox::without_text(&mut on));
                    if response
                        .on_disabled_hover_text(say(localize, CONTROLLED.message_id))
                        .changed()
                    {
                        actions.push(
                            Intent::new(archbuilder_commands::view::VIEW_SET)
                                .with("view", view.id.to_string())
                                .with("field", category.field())
                                .with("value", on),
                        );
                    }
                    let current = own
                        .iter()
                        .find(|(c, _)| *c == category)
                        .map(|(_, o)| o.clone())
                        .unwrap_or_default();
                    let mut change = None;
                    ui.add_enabled_ui(!overrides_locked, |ui| {
                        if let Some(color) = color_button(ui, current.color.as_deref()) {
                            change = Some(Override {
                                color: Some(color),
                                ..current.clone()
                            });
                        }
                    });
                    ui.add_enabled_ui(!overrides_locked, |ui| {
                        let mut weight = current.weight.unwrap_or(0.0);
                        let response = ui.add(
                            egui::DragValue::new(&mut weight)
                                .range(0.0..=graphics::WEIGHT_RANGE.1)
                                .speed(0.01)
                                .update_while_editing(false)
                                .custom_formatter(move |v, _| {
                                    format!("{v:.2}").replace('.', &separator.to_string())
                                })
                                .custom_parser(|t| t.trim().replace(',', ".").parse().ok()),
                        );
                        if response.drag_stopped() || response.lost_focus() {
                            let weight = (weight >= graphics::WEIGHT_RANGE.0).then_some(weight);
                            if weight != current.weight {
                                change = Some(Override {
                                    weight,
                                    ..current.clone()
                                });
                            }
                        }
                    });
                    ui.add_enabled_ui(!overrides_locked, |ui| {
                        let mut faint = current.halftone == Some(true);
                        if ui.checkbox(&mut faint, "").changed() {
                            change = Some(Override {
                                halftone: faint.then_some(true),
                                ..current.clone()
                            });
                        }
                        if !current.is_empty()
                            && ui.button(say(localize, RESET.message_id)).clicked()
                        {
                            change = Some(Override::default());
                        }
                    });
                    if let Some(o) = change {
                        actions.push(
                            set(commands::SET_OVERRIDE, view.id, &o)
                                .with("category", category.key()),
                        );
                    }
                    style_cell(ui, localize, category, styles.get(&category), actions);
                    ui.end_row();
                }
            });
    }

    fn filters(
        &mut self,
        ui: &mut Ui,
        localize: &dyn Localize,
        snapshot: &Snapshot,
        view: &Object,
        actions: &mut Vec<Intent>,
    ) {
        let all = named(snapshot, types::VIEW_FILTER);
        let used = graphics::of_view(snapshot, view).filters;
        let locked = graphics::controls(snapshot, view, "filters");
        ui.strong(say(localize, FILTERS.message_id));
        ui.add_enabled_ui(!locked, |ui| {
            for (id, current) in &used {
                let name = all
                    .iter()
                    .find(|(f, _)| f == id)
                    .map_or("", |(_, n)| n.as_str());
                ui.horizontal(|ui| {
                    ui.label(name);
                    if let Some(color) = color_button(ui, current.color.as_deref()) {
                        let o = Override {
                            color: Some(color),
                            ..current.clone()
                        };
                        actions.push(
                            set(commands::SET_FILTER, view.id, &o).with("filter", id.to_string()),
                        );
                    }
                    let mut visible = current.visible != Some(false);
                    if ui
                        .checkbox(&mut visible, say(localize, HEADINGS[1].message_id))
                        .changed()
                    {
                        let o = Override {
                            visible: (!visible).then_some(false),
                            ..current.clone()
                        };
                        actions.push(
                            set(commands::SET_FILTER, view.id, &o).with("filter", id.to_string()),
                        );
                    }
                    if ui.button(say(localize, FILTER_REMOVE.message_id)).clicked() {
                        actions.push(
                            Intent::new(commands::SET_FILTER)
                                .with("view", view.id.to_string())
                                .with("filter", id.to_string())
                                .with("remove", true),
                        );
                    }
                });
            }
            egui::ComboBox::from_id_salt("ab-graphics-filter-add")
                .selected_text(say(localize, FILTER_ADD.message_id))
                .show_ui(ui, |ui| {
                    for (id, name) in &all {
                        if !used.iter().any(|(u, _)| u == id)
                            && ui.selectable_label(false, name).clicked()
                        {
                            actions.push(
                                Intent::new(commands::SET_FILTER)
                                    .with("view", view.id.to_string())
                                    .with("filter", id.to_string()),
                            );
                        }
                    }
                });
        });
        ui.collapsing(say(localize, FILTER_NEW.message_id), |ui| {
            ui.label(say(localize, FILTER_NAME.message_id));
            ui.text_edit_singleline(&mut self.name);
            ui.label(say(localize, FILTER_RULE.message_id));
            ui.text_edit_singleline(&mut self.rule);
            ui.horizontal_wrapped(|ui| {
                for category in Category::ALL {
                    let mut on = self.categories.contains(&category);
                    let label = say(localize, category_label(category));
                    if ui.checkbox(&mut on, label).changed() {
                        self.categories.retain(|c| *c != category);
                        if on {
                            self.categories.push(category);
                        }
                    }
                }
            });
            let ready = !self.name.trim().is_empty()
                && !self.rule.trim().is_empty()
                && !self.categories.is_empty();
            if ui
                .add_enabled(
                    ready,
                    egui::Button::new(say(localize, FILTER_CREATE.message_id)),
                )
                .clicked()
            {
                let keys: Vec<&str> = self.categories.iter().map(|c| c.key()).collect();
                actions.push(
                    Intent::new(commands::FILTER_CREATE)
                        .with("name", self.name.trim())
                        .with("categories", keys)
                        .with("rule", self.rule.trim()),
                );
            }
        });
    }
}

/// The crop of a plan view and the views made from it, each from the selected elements.
fn parts(
    ui: &mut Ui,
    localize: &dyn Localize,
    snapshot: &Snapshot,
    view: &Object,
    selection: &[ObjectId],
    actions: &mut Vec<Intent>,
) {
    if spatial::type_of(snapshot, view.id).as_deref() != Some(types::PLAN_VIEW) {
        return;
    }
    let elements: Vec<String> = selection
        .iter()
        .filter(|id| {
            spatial::type_of(snapshot, **id).is_some_and(|k| types::ELEMENTS.contains(&k.as_str()))
        })
        .map(ToString::to_string)
        .collect();
    let fitted = |command: &str| {
        Intent::new(command)
            .with("view", view.id.to_string())
            .with("elements", elements.clone())
    };
    let room = selection
        .iter()
        .find(|id| spatial::type_of(snapshot, **id).as_deref() == Some(types::ROOM));
    ui.separator();
    ui.strong(say(localize, PARTS.message_id));
    ui.label(say(localize, PARTS_HINT.message_id));
    ui.horizontal_wrapped(|ui| {
        let some = !elements.is_empty();
        let button = |ui: &mut Ui, on: bool, label: &Message| {
            ui.add_enabled(on, egui::Button::new(say(localize, label.message_id)))
                .clicked()
        };
        let element = |ids: Vec<String>| {
            Intent::new(archbuilder_commands::graphics::OVERRIDE_ELEMENTS)
                .with("view", view.id.to_string())
                .with("elements", ids)
        };
        if button(ui, some, &FAINT) {
            actions.push(element(elements.clone()).with("halftone", true));
        }
        if button(ui, some, &HIGHLIGHT) {
            actions.push(element(elements.clone()).with("color", "#cc0000"));
        }
        let overridden = !archbuilder_model::graphics::read_elements(&view.values).is_empty();
        if button(ui, overridden, &ELEMENTS_RESET) {
            actions.push(element(Vec::new()).with("clear", true));
        }
        if button(ui, some, &CROP) {
            actions.push(fitted(archbuilder_commands::crop::VIEW_SET_CROP));
        }
        let cropped = archbuilder_model::crop::of(&view.values).is_some();
        if button(ui, cropped, &CROP_REMOVE) {
            actions.push(
                Intent::new(archbuilder_commands::crop::VIEW_SET_CROP)
                    .with("view", view.id.to_string())
                    .with("remove", true),
            );
        }
        if button(ui, some, &CALLOUT) {
            actions.push(fitted(archbuilder_commands::crop::VIEW_CREATE_CALLOUT));
        }
        if button(
            ui,
            !archbuilder_model::crop::is_dependent(&view.values),
            &DEPENDENT,
        ) {
            actions.push(if some {
                fitted(archbuilder_commands::crop::VIEW_CREATE_DEPENDENT)
            } else {
                Intent::new(archbuilder_commands::crop::VIEW_CREATE_DEPENDENT)
                    .with("view", view.id.to_string())
            });
        }
        if button(ui, room.is_some(), &INTERIOR)
            && let Some(room) = room
        {
            actions.push(
                Intent::new(archbuilder_commands::crop::VIEW_CREATE_INTERIOR)
                    .with("room", room.to_string()),
            );
        }
    });
}

/// The boxes for what a 3D view draws beside the elements. They belong to the tab, not to the
/// document.
fn extras(ui: &mut Ui, localize: &dyn Localize, tab: arc_app::application::TabId) {
    let before = crate::plan_state::extras(tab);
    let mut now = before;
    ui.horizontal_wrapped(|ui| {
        ui.strong(say(localize, EXTRAS.message_id));
        ui.checkbox(&mut now.rooms, say(localize, EXTRA_ROOMS.message_id));
        ui.checkbox(&mut now.grids, say(localize, EXTRA_GRIDS.message_id));
        ui.checkbox(&mut now.levels, say(localize, EXTRA_LEVELS.message_id));
    });
    if now != before {
        crate::plan_state::set_extras(tab, now);
        ui.ctx().request_repaint();
    }
}

impl Panel for GraphicsPanel {
    fn show(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let Some(tab) = cx.tab.and_then(|t| cx.app.tab(t).ok()) else {
            return;
        };
        let snapshot = tab.document().snapshot();
        let view = open_view(cx, &snapshot);
        if let Some(tab) = cx.tab
            && view.as_ref().is_none_or(|v| {
                archbuilder_model::model_view::settings(&snapshot, v.id)
                    .is_some_and(|s| !s.is_drawing())
            })
        {
            extras(ui, cx.localize, tab);
        }
        let Some(view) = view else {
            ui.label(say(cx.localize, NO_VIEW.message_id));
            return;
        };
        let mut actions = Vec::new();
        let localize = cx.localize;
        let selection = cx
            .view
            .as_deref()
            .map(|v| v.selection().to_vec())
            .unwrap_or_default();
        egui::ScrollArea::both()
            .id_salt("ab-graphics")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let name = types::text(&view.values, 0).unwrap_or_default().to_owned();
                let heading = localize
                    .message(VIEW.message_id, &[("name", Arg::Text(name.clone()))])
                    .unwrap_or(name);
                ui.strong(heading);
                Self::template(ui, localize, &snapshot, &view, &mut actions);
                parts(ui, localize, &snapshot, &view, &selection, &mut actions);
                let separator = archbuilder_model::units::decimal_separator(cx.language);
                Self::categories(ui, localize, &snapshot, &view, &mut actions, separator);
                ui.separator();
                self.filters(ui, localize, &snapshot, &view, &mut actions);
            });
        cx.actions.extend(actions.into_iter().map(Action::Intent));
    }
}

#[cfg(test)]
mod category_tests {
    use arc_ui::Localize;

    use super::*;

    #[test]
    fn every_category_has_a_name_in_both_languages() {
        for language in ["en-US", "tr-TR"] {
            let localizer = crate::localizer(&[language.to_owned()]).ok();
            for category in Category::ALL {
                let id = category_label(category);
                let name = localizer.as_ref().and_then(|l| l.message(id, &[]));
                assert!(name.is_some_and(|n| !n.is_empty()), "{language} {id}");
            }
        }
    }
}
