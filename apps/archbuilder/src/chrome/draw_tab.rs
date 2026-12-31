//! The contextual ribbon tab of each tool that draws outlines: the shapes as icons, the options,
//! the height, the location line, and finishing or cancelling. A button submits the word the
//! command line takes; a field changes the options of the tool.

use std::sync::Arc;

use arc_app::application::TabId;
use arc_app::shell::{CommandGroup, CommandTab, ContextProbe, CustomItem, ToolItem, ToolReply};
use arc_ui::egui::{self, Color32, Ui, Vec2};
use arc_ui::theme::tokens;

use super::Message;
use crate::properties::kit;
use crate::running::{self, Change, Drawing, Entry, Strip};

/// The icon of each word that chooses a shape.
const SHAPE_ICONS: [(&str, &str); 13] = [
    ("line", "draw-line"),
    ("single", "draw-single"),
    ("run", "draw-run"),
    ("rectangle", "draw-rectangle"),
    ("polygon", "draw-polygon"),
    ("outer_polygon", "draw-polygon-outside"),
    ("circle", "draw-circle"),
    ("center_arc", "draw-arc-center"),
    ("end_arc", "draw-arc-ends"),
    ("tangent_arc", "draw-arc-tangent"),
    ("fillet", "draw-fillet"),
    ("pick_line", "draw-pick-line"),
    ("pick_face", "draw-pick-face"),
];
/// The keywords of a prompt that a field of the tab stands for.
const FIELDS: [&str; 6] = ["offset", "radius", "join", "location", "top", "height"];
/// The shapes in one row of the grid.
const COLUMNS: usize = 7;

const TABS: [(Drawing, Message); 7] = [
    (
        Drawing::Railing,
        Message {
            message_id: "ab-tab-place-railing",
        },
    ),
    (
        Drawing::Beam,
        Message {
            message_id: "ab-tab-place-beam",
        },
    ),
    (
        Drawing::Wall,
        Message {
            message_id: "ab-tab-place-wall",
        },
    ),
    (
        Drawing::Floor,
        Message {
            message_id: "ab-tab-place-floor",
        },
    ),
    (
        Drawing::Roof,
        Message {
            message_id: "ab-tab-place-roof",
        },
    ),
    (
        Drawing::Ceiling,
        Message {
            message_id: "ab-tab-place-ceiling",
        },
    ),
    (
        Drawing::Separation,
        Message {
            message_id: "ab-tab-place-separation",
        },
    ),
];

/// The fixed messages the tab shows, which the controller resolves with the prompt's.
pub(crate) const WORDS: [Message; 20] = [
    Message {
        message_id: "ab-draw-close",
    },
    Message {
        message_id: "ab-group-draw-options",
    },
    Message {
        message_id: "ab-group-draw-height",
    },
    Message {
        message_id: "ab-group-draw-levels",
    },
    Message {
        message_id: "ab-group-draw",
    },
    Message {
        message_id: "ab-group-draw-end",
    },
    Message {
        message_id: "ab-draw-offset",
    },
    Message {
        message_id: "ab-draw-radius",
    },
    Message {
        message_id: "ab-draw-join",
    },
    Message {
        message_id: "ab-draw-finish",
    },
    Message {
        message_id: "ab-draw-cancel",
    },
    Message {
        message_id: "ab-new-unconnected",
    },
    Message {
        message_id: "ab-prop-location-line",
    },
    Message {
        message_id: "ab-prop-top-constraint",
    },
    Message {
        message_id: "ab-location-center",
    },
    Message {
        message_id: "ab-location-exterior",
    },
    Message {
        message_id: "ab-location-interior",
    },
    Message {
        message_id: "ab-location-core-center",
    },
    Message {
        message_id: "ab-location-core-exterior",
    },
    Message {
        message_id: "ab-location-core-interior",
    },
];

/// The contextual tabs, one for each drawing tool.
pub(super) fn tabs() -> Vec<CommandTab> {
    TABS.iter()
        .map(|(drawing, label)| {
            let drawing = *drawing;
            CommandTab {
                label: label.message_id.to_owned(),
                groups: vec![CommandGroup {
                    // Each part of the panel has its own name.
                    label: String::new(),
                    items: vec![ToolItem::Custom(CustomItem {
                        draw: Arc::new(panel),
                        replaces_options: true,
                    })],
                }],
                context: Some(ContextProbe(Arc::new(move |_, tab| {
                    running::strip(tab).is_some_and(|s| s.tool == drawing)
                }))),
            }
        })
        .collect()
}

fn word<'a>(strip: &'a Strip, id: &'a str) -> &'a str {
    strip.words.get(id).map_or(id, String::as_str)
}

/// Gives a combo box its name; what it shows is its value.
fn named(response: &egui::Response, name: &str, value: &str) {
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::Role::ComboBox, true, name);
        info.current_text_value = Some(value.to_owned());
        info
    });
}

/// A group of controls, two rows high, over its name: the names of all groups stand on one line.
fn column(ui: &mut Ui, strip: &Strip, name: &str, add: impl FnOnce(&mut Ui)) {
    let row = tokens(ui).metrics.row_height;
    ui.vertical(|ui| {
        let gap = ui.spacing().item_spacing.y;
        let used = ui
            .vertical(|ui| {
                ui.set_min_height(row * 2.0 + gap);
                add(ui);
            })
            .response
            .rect;
        ui.add_space(gap);
        ui.allocate_ui_with_layout(
            Vec2::new(used.width(), row * 0.75),
            egui::Layout::top_down(egui::Align::Center),
            |ui| {
                // A name on two lines would make the ribbon taller and move the drawing.
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                kit::muted(ui, word(strip, name))
            },
        );
    });
}

/// A length field that asks for a change when Enter or leaving it ends an edit.
fn length(ui: &mut Ui, tab: TabId, strip: &Strip, name: &str, entry: Entry, value: &str, on: bool) {
    ui.horizontal(|ui| {
        // The fields under each other start at one line.
        let row = tokens(ui).metrics.row_height;
        let size = Vec2::new(row * 2.25, row);
        let label = ui
            .allocate_ui_with_layout(
                size,
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_width(size.x);
                    ui.label(word(strip, name)).id
                },
            )
            .inner;
        let id = ui.make_persistent_id(("archbuilder-draw", name));
        let held = ui.data_mut(|d| d.get_temp::<String>(id));
        let mut text = held.unwrap_or_else(|| value.to_owned());
        let width = ui.spacing().interact_size.x * 2.0;
        let response = ui
            .add_enabled(on, kit::edit(&mut text).desired_width(width))
            .labelled_by(label);
        if response.has_focus() {
            ui.data_mut(|d| d.insert_temp(id, text));
        } else {
            ui.data_mut(|d| d.remove::<String>(id));
            if response.lost_focus() && text != value {
                running::change(tab, Change::Typed(entry, text));
                ui.ctx().request_repaint();
            }
        }
    });
}

#[allow(
    clippy::too_many_lines,
    reason = "the groups of the tab, left to right"
)]
fn panel(ui: &mut Ui, tab: Option<TabId>) -> Option<ToolReply> {
    let tab = tab?;
    let strip = running::strip(tab)?;
    let mut reply = None;
    let line = |id: &str| Some(ToolReply::Line(id.to_owned()));
    let side = tokens(ui).metrics.row_height;
    let icon_color: Color32 = tokens(ui).colors.text;
    // Two rows of controls and their caption stay within the ribbon.
    let gap = tokens(ui).metrics.margin * 0.5;
    ui.spacing_mut().item_spacing = Vec2::new(gap * 2.0, gap);
    ui.horizontal(|ui| {
        // The shapes, each an icon; the one in use is pressed.
        column(ui, &strip, "ab-group-draw", |ui| {
            egui::Grid::new("archbuilder-draw-shapes")
                .min_col_width(side)
                .spacing(Vec2::splat(gap))
                .show(ui, |ui| {
                    let shapes = strip.options.options.iter().filter_map(|o| {
                        let (_, icon) = SHAPE_ICONS.iter().find(|(w, _)| *w == o.id)?;
                        Some((o, *icon))
                    });
                    for (at, (option, icon)) in shapes.enumerate() {
                        let name = word(&strip, &option.label);
                        let tip = option.tooltip.as_deref().map(|t| word(&strip, t));
                        let label =
                            tip.map_or_else(|| name.to_owned(), |tip| format!("{name}: {tip}"));
                        let button = match kit::icon(ui, icon, side * 0.75, icon_color) {
                            Some(image) => egui::Button::image(image),
                            None => egui::Button::new(word(&strip, &option.label)),
                        };
                        let response = ui
                            .add(button.selected(option.selected).min_size(Vec2::splat(side)))
                            .on_hover_text(label);
                        response.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::Role::Button,
                                true,
                                option.selected,
                                name,
                            )
                        });
                        if response.clicked() {
                            reply = line(&option.id);
                        }
                        if (at + 1) % COLUMNS == 0 {
                            ui.end_row();
                        }
                    }
                });
        });
        if !strip.tops.is_empty() {
            ui.separator();
            column(ui, &strip, "ab-group-draw-levels", |ui| {
                let name = |id: Option<arc_base::ObjectId>, shown: &str| match id {
                    Some(_) => shown.to_owned(),
                    None => word(&strip, "ab-new-unconnected").to_owned(),
                };
                let current = strip.tops.iter().find(|(id, _)| *id == strip.top);
                let shown_top = current.map_or_else(String::new, |(id, n)| name(*id, n));
                let top = kit::combo("archbuilder-draw-top")
                    .selected_text(shown_top.clone())
                    .show_ui(ui, |ui| {
                        for (id, n) in &strip.tops {
                            if ui
                                .selectable_label(*id == strip.top, name(*id, n))
                                .clicked()
                                && *id != strip.top
                            {
                                running::change(tab, Change::TopLevel(*id));
                                ui.ctx().request_repaint();
                            }
                        }
                    });
                named(
                    &top.response,
                    word(&strip, "ab-prop-top-constraint"),
                    &shown_top,
                );
                if let Some(height) = &strip.height {
                    let label = "ab-group-draw-height";
                    length(ui, tab, &strip, label, Entry::Height, height, true);
                }
            });
        }
        if let Some(current) = &strip.location {
            ui.separator();
            column(ui, &strip, "ab-prop-location-line", |ui| {
                let shown = |name: &str| {
                    word(&strip, &format!("ab-location-{}", name.replace('_', "-"))).to_owned()
                };
                let combo = kit::combo("archbuilder-draw-location")
                    .selected_text(shown(current))
                    .show_ui(ui, |ui| {
                        for l in archbuilder_model::wall::LocationLine::ALL {
                            let on = l.name() == current;
                            if ui.selectable_label(on, shown(l.name())).clicked() && !on {
                                running::change(tab, Change::Location(l.name()));
                                ui.ctx().request_repaint();
                            }
                        }
                    });
                named(
                    &combo.response,
                    word(&strip, "ab-prop-location-line"),
                    &shown(current),
                );
            });
        }
        // The words of the prompt come and go: after the controls that keep their places.
        ui.separator();
        column(ui, &strip, "ab-group-draw-options", |ui| {
            ui.horizontal(|ui| {
                if let Some([offset, radius]) = &strip.lengths {
                    ui.vertical(|ui| {
                        let on = strip.rounds;
                        let entries = [
                            ("ab-draw-offset", Entry::Offset, offset),
                            ("ab-draw-radius", Entry::Radius, radius),
                        ];
                        for (name, entry, value) in entries {
                            length(ui, tab, &strip, name, entry, value, on);
                        }
                    });
                }
                ui.vertical(|ui| {
                    if let Some(mut join) = strip.join
                        && ui
                            .checkbox(&mut join, word(&strip, "ab-draw-join"))
                            .changed()
                    {
                        running::change(tab, Change::Join(join));
                        ui.ctx().request_repaint();
                    }
                    ui.horizontal(|ui| {
                        // The other words of the prompt, such as flip.
                        let other = strip.options.options.iter().filter(|o| {
                            !FIELDS.contains(&o.id.as_str())
                                && o.id != "done"
                                && o.id != "close"
                                && !SHAPE_ICONS.iter().any(|(w, _)| *w == o.id)
                        });
                        for option in other {
                            let tip = option.tooltip.as_deref().map(|t| word(&strip, t));
                            let mut button = ui.small_button(word(&strip, &option.label));
                            if let Some(tip) = tip {
                                button = button.on_hover_text(tip);
                            }
                            if button.clicked() {
                                reply = line(&option.id);
                            }
                        }
                    });
                });
            });
        });
        ui.separator();
        column(ui, &strip, "ab-group-draw-end", |ui| {
            ui.horizontal(|ui| {
                if kit::primary(ui, word(&strip, "ab-draw-finish"), true).clicked() {
                    if strip.options.options.iter().any(|o| o.id == "done") {
                        reply = line("done");
                    } else {
                        running::change(tab, Change::Stop);
                        ui.ctx().request_repaint();
                    }
                }
                if ui.button(word(&strip, "ab-draw-cancel")).clicked() {
                    running::change(tab, Change::Stop);
                    ui.ctx().request_repaint();
                }
            });
            if strip.options.options.iter().any(|o| o.id == "close")
                && ui.button(word(&strip, "ab-draw-close")).clicked()
            {
                reply = line("close");
            }
        });
    });
    reply
}
