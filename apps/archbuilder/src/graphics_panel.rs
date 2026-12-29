//! The visibility panel of the open view: its template, what each category shows and how, and its
//! filters. Every control runs a command, so each change is one undo step.

use arc_app::shell::{Action, Panel, PanelContext};
use arc_base::ObjectId;
use arc_base::error::Value as Arg;
use arc_doc::{Object, Snapshot, Value};
use arc_ui::egui::{self, Ui};
use arc_ui::{Intent, Localize};
use archbuilder_commands::graphics as commands;
use archbuilder_model::graphics::{self, LineType, Override};
use archbuilder_model::view::Category;
use archbuilder_model::{spatial, types};

fn say(localize: &dyn Localize, id: &str) -> String {
    localize.message(id, &[]).unwrap_or_else(|| id.to_owned())
}

use crate::properties::kit;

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

pub(crate) fn category_label(category: Category) -> &'static str {
    category_label_of(category).message_id
}

const NO_VIEW: Message = Message {
    message_id: "ab-graphics-no-view",
};
const NO_VIEW_TITLE: Message = Message {
    message_id: "ab-graphics-no-view-title",
};
const KINDS: Message = Message {
    message_id: "ab-graphics-categories",
};
/// The width of the table of categories, in row heights.
const TABLE: f32 = 32.0;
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
const HEADINGS: [Message; 7] = [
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
        message_id: "ab-graphics-line",
    },
    Message {
        message_id: "ab-graphics-halftone",
    },
    Message {
        message_id: "ab-graphics-style",
    },
];
/// The name of a line type.
const fn line_name(line: LineType) -> Message {
    match line {
        LineType::Usual => Message {
            message_id: "ab-graphics-line-usual",
        },
        LineType::Dashed => Message {
            message_id: "ab-graphics-line-dashed",
        },
        LineType::Dotted => Message {
            message_id: "ab-graphics-line-dotted",
        },
        LineType::DashDot => Message {
            message_id: "ab-graphics-line-dash-dot",
        },
    }
}

/// The choice of the line type of `category` in `view`.
fn line_cell(
    ui: &mut Ui,
    localize: &dyn Localize,
    (snapshot, view): (&Snapshot, &Object),
    category: Category,
    actions: &mut Vec<Intent>,
) {
    let current = LineType::of(snapshot, view, category);
    kit::combo(("ab-graphics-line", category.key()))
        .selected_text(say(localize, line_name(current).message_id))
        .show_ui(ui, |ui| {
            for line in LineType::ALL {
                let name = say(localize, line_name(line).message_id);
                if ui.selectable_label(line == current, name).clicked() && line != current {
                    let set = Intent::new(archbuilder_commands::view::VIEW_SET_SETTING)
                        .with("view", view.id.to_string())
                        .with("key", LineType::setting(category));
                    actions.push(if line == LineType::Usual {
                        set
                    } else {
                        set.with("value", line.name())
                    });
                }
            }
        });
}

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
const PARTS_SIDE: Message = Message {
    message_id: "ab-graphics-parts-side",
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
pub(crate) fn color_button(ui: &mut Ui, color: Option<&str>) -> Option<String> {
    let mut rgb = color
        .and_then(graphics::parse_color)
        .unwrap_or([128, 128, 128]);
    let response = ui.color_edit_button_srgb(&mut rgb);
    if color.is_none() {
        // No color of its own: an empty field with a dash instead of a gray that looks chosen.
        let t = arc_ui::theme::tokens(ui);
        let (rect, radius) = (response.rect, t.metrics.radius_control);
        let line = arc_ui::controls::hairline(&t);
        ui.painter().rect_filled(rect, radius, t.colors.field);
        ui.painter()
            .rect_stroke(rect, radius, line, egui::StrokeKind::Inside);
        let dash =
            egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(t.metrics.spacing));
        let stroke = egui::Stroke::new(t.metrics.stroke, t.colors.text_muted);
        ui.painter().hline(dash.x_range(), rect.center().y, stroke);
        arc_ui::controls::focus_ring(ui.painter(), &response, rect, &t);
    }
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
        if style.is_some()
            && kit::tool(ui, "undo", &say(localize, RESET.message_id), true).clicked()
        {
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
        let name = types::text(&view.values, 0).unwrap_or_default().to_owned();
        let heading = localize
            .message(VIEW.message_id, &[("name", Arg::Text(name.clone()))])
            .unwrap_or(name);
        kit::header(
            ui,
            |ui| {
                let label = say(localize, TEMPLATE_DELETE.message_id);
                if kit::delete(ui, &label, current.is_some()).clicked()
                    && let Some((id, _)) = current
                {
                    actions.push(
                        Intent::new(commands::TEMPLATE_DELETE).with("template", id.to_string()),
                    );
                }
                let label = say(localize, TEMPLATE_NEW.message_id);
                if kit::tool(ui, "plus", &label, true).clicked() {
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
                let chosen = kit::combo("ab-graphics-template")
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
                ui.add_space(arc_ui::theme::tokens(ui).metrics.spacing);
                let label = kit::muted(ui, say(localize, TEMPLATE.message_id));
                let _ = chosen.response.labelled_by(label.id);
            },
            |ui| {
                kit::line(ui, arc_ui::fonts::title(heading));
            },
        );
    }

    #[allow(clippy::too_many_lines, reason = "the cells of one row per category")]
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
        let m = arc_ui::theme::tokens(ui).metrics;
        egui::Grid::new("ab-graphics-categories")
            .spacing(egui::vec2(m.margin * 2.0, m.spacing * 0.5))
            .min_row_height(m.row_height)
            .show(ui, |ui| {
                for heading in &HEADINGS {
                    kit::muted(ui, say(localize, heading.message_id));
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
                                    if v < graphics::WEIGHT_RANGE.0 {
                                        // The weight of the kind, not one of this view.
                                        return "\u{2013}".to_owned();
                                    }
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
                    line_cell(ui, localize, (snapshot, view), category, actions);
                    ui.add_enabled_ui(!overrides_locked, |ui| {
                        let mut faint = current.halftone == Some(true);
                        if ui.checkbox(&mut faint, "").changed() {
                            change = Some(Override {
                                halftone: faint.then_some(true),
                                ..current.clone()
                            });
                        }
                        if !current.is_empty()
                            && kit::tool(ui, "undo", &say(localize, RESET.message_id), true)
                                .clicked()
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

    #[allow(
        clippy::too_many_lines,
        reason = "one row per filter and the form of a new one"
    )]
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
        ui.add_enabled_ui(!locked, |ui| {
            for (id, current) in &used {
                let name = all
                    .iter()
                    .find(|(f, _)| f == id)
                    .map_or("", |(_, n)| n.as_str());
                ui.horizontal(|ui| {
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
                        .checkbox(&mut visible, name)
                        .on_hover_text(say(localize, HEADINGS[1].message_id))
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
                    if kit::delete(ui, &say(localize, FILTER_REMOVE.message_id), true).clicked() {
                        actions.push(
                            Intent::new(commands::SET_FILTER)
                                .with("view", view.id.to_string())
                                .with("filter", id.to_string())
                                .with("remove", true),
                        );
                    }
                });
            }
            let add = kit::action(ui, "plus", &say(localize, FILTER_ADD.message_id), true);
            egui::Popup::menu(&add).show(|ui| {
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
        let title = say(localize, FILTER_NEW.message_id);
        kit::fold(ui, "graphics-filter-new", &title, false, |ui| {
            for (message, text) in [
                (&FILTER_NAME, &mut self.name),
                (&FILTER_RULE, &mut self.rule),
            ] {
                kit::field(ui, &say(localize, message.message_id), |ui, label| {
                    let wide = ui.available_width();
                    ui.add(kit::edit(text).desired_width(wide))
                        .labelled_by(label);
                });
            }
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
            if kit::primary(ui, &say(localize, FILTER_CREATE.message_id), ready).clicked() {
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
    // A section or elevation has callouts, made around the elements like those of a plan.
    if archbuilder_model::model_view::is_model_view(snapshot, view.id) {
        kit::note(ui, &say(localize, PARTS_SIDE.message_id));
        let label = say(localize, CALLOUT.message_id);
        if kit::action(ui, "search", &label, !elements.is_empty()).clicked() {
            actions.push(fitted(archbuilder_commands::crop::VIEW_CREATE_CALLOUT));
        }
        return;
    }
    let room = selection
        .iter()
        .find(|id| spatial::type_of(snapshot, **id).as_deref() == Some(types::ROOM));
    kit::note(ui, &say(localize, PARTS_HINT.message_id));
    ui.horizontal_wrapped(|ui| {
        let some = !elements.is_empty();
        let button = |ui: &mut Ui, on: bool, icon: &str, label: &Message| {
            kit::action(ui, icon, &say(localize, label.message_id), on).clicked()
        };
        let element = |ids: Vec<String>| {
            Intent::new(archbuilder_commands::graphics::OVERRIDE_ELEMENTS)
                .with("view", view.id.to_string())
                .with("elements", ids)
        };
        if button(ui, some, "eye-off", &FAINT) {
            actions.push(element(elements.clone()).with("halftone", true));
        }
        if button(ui, some, "color-rooms", &HIGHLIGHT) {
            actions.push(element(elements.clone()).with("color", "#cc0000"));
        }
        let overridden = !archbuilder_model::graphics::read_elements(&view.values).is_empty();
        if button(ui, overridden, "undo", &ELEMENTS_RESET) {
            actions.push(element(Vec::new()).with("clear", true));
        }
        if button(ui, some, "isolate", &CROP) {
            actions.push(fitted(archbuilder_commands::crop::VIEW_SET_CROP));
        }
        let cropped = archbuilder_model::crop::of(&view.values).is_some();
        if button(ui, cropped, "close", &CROP_REMOVE) {
            actions.push(
                Intent::new(archbuilder_commands::crop::VIEW_SET_CROP)
                    .with("view", view.id.to_string())
                    .with("remove", true),
            );
        }
        if button(ui, some, "search", &CALLOUT) {
            actions.push(fitted(archbuilder_commands::crop::VIEW_CREATE_CALLOUT));
        }
        if button(
            ui,
            !archbuilder_model::crop::is_dependent(&view.values),
            "copy",
            &DEPENDENT,
        ) {
            actions.push(if some {
                fitted(archbuilder_commands::crop::VIEW_CREATE_DEPENDENT)
            } else {
                Intent::new(archbuilder_commands::crop::VIEW_CREATE_DEPENDENT)
                    .with("view", view.id.to_string())
            });
        }
        if button(ui, room.is_some(), "elevation", &INTERIOR)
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
        kit::muted(ui, say(localize, EXTRAS.message_id));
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
    fn flush(&self) -> bool {
        true
    }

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
            kit::padded(ui, |ui| extras(ui, cx.localize, tab));
        }
        let Some(view) = view else {
            let title = say(cx.localize, NO_VIEW_TITLE.message_id);
            kit::empty(ui, &title, &say(cx.localize, NO_VIEW.message_id), None);
            return;
        };
        let mut actions = Vec::new();
        let localize = cx.localize;
        let selection = cx
            .view
            .as_deref()
            .map(|v| v.selection().to_vec())
            .unwrap_or_default();
        Self::template(ui, localize, &snapshot, &view, &mut actions);
        let separator = archbuilder_model::units::decimal_separator(cx.language);
        let plan = spatial::type_of(&snapshot, view.id).as_deref() == Some(types::PLAN_VIEW);
        egui::ScrollArea::vertical()
            .id_salt("ab-graphics")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                kit::spread(ui, 2, TABLE, |ui, part| {
                    if part == 0 {
                        let title = say(localize, KINDS.message_id);
                        kit::section(ui, "graphics-table", &title, |ui| {
                            egui::ScrollArea::horizontal()
                                .id_salt("ab-graphics-table")
                                .show(ui, |ui| {
                                    let out = &mut actions;
                                    Self::categories(
                                        ui, localize, &snapshot, &view, out, separator,
                                    );
                                });
                        });
                        return;
                    }
                    let drawing = archbuilder_model::drawing::is_drawable(&snapshot, view.id);
                    if plan || drawing {
                        kit::section(
                            ui,
                            "graphics-parts",
                            &say(localize, PARTS.message_id),
                            |ui| {
                                parts(ui, localize, &snapshot, &view, &selection, &mut actions);
                            },
                        );
                    }
                    kit::section(
                        ui,
                        "graphics-filters",
                        &say(localize, FILTERS.message_id),
                        |ui| {
                            self.filters(ui, localize, &snapshot, &view, &mut actions);
                        },
                    );
                });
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
