//! The window of the detail components: the shapes with a picture of the chosen one, its size, and
//! whether it repeats along a path; the components the project made itself stand below them.
//! **Place** sends `archbuilder.detail.component` without points,
//! which the drawing area then asks for.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_ui::Intent;
use arc_ui::egui::{self, Color32, Sense, Shape as Paint, Stroke, Ui, Vec2};
use archbuilder_commands::detail::DETAIL_COMPONENT;
use archbuilder_commands::detail_part::COMPONENT_DELETE;
use archbuilder_commands::detail_set::DETAIL_INSERT;
use archbuilder_model::detail_part::{self, Look, Part, look};
use archbuilder_model::detail_shape::{Inside, SHAPES, SIZE_RANGE};

use crate::properties::kit;

pub(crate) struct Message {
    pub(crate) message_id: &'static str,
}

const TITLE: Message = Message {
    message_id: "ab-detail-shape-title",
};
const SIZE: Message = Message {
    message_id: "ab-detail-shape-size",
};
const REPEAT: Message = Message {
    message_id: "ab-detail-shape-repeat",
};
const SPACING: Message = Message {
    message_id: "ab-detail-shape-spacing",
};
const PLACE: Message = Message {
    message_id: "ab-detail-shape-place",
};
const EDIT: Message = Message {
    message_id: "ab-detail-shape-edit",
};
const EDIT_HINT: Message = Message {
    message_id: "ab-detail-shape-edit-hint",
};
const DELETE: Message = Message {
    message_id: "ab-detail-shape-delete",
};
/// The names of the shapes.
const NAMES: [(&str, Message); 16] = [
    (
        "i_section",
        Message {
            message_id: "ab-detail-shape-i-section",
        },
    ),
    (
        "h_section",
        Message {
            message_id: "ab-detail-shape-h-section",
        },
    ),
    (
        "channel",
        Message {
            message_id: "ab-detail-shape-channel",
        },
    ),
    (
        "angle",
        Message {
            message_id: "ab-detail-shape-angle",
        },
    ),
    (
        "square_tube",
        Message {
            message_id: "ab-detail-shape-square-tube",
        },
    ),
    (
        "round_tube",
        Message {
            message_id: "ab-detail-shape-round-tube",
        },
    ),
    (
        "rebar",
        Message {
            message_id: "ab-detail-shape-rebar",
        },
    ),
    (
        "stirrup",
        Message {
            message_id: "ab-detail-shape-stirrup",
        },
    ),
    (
        "bolt",
        Message {
            message_id: "ab-detail-shape-bolt",
        },
    ),
    (
        "anchor",
        Message {
            message_id: "ab-detail-shape-anchor",
        },
    ),
    (
        "timber",
        Message {
            message_id: "ab-detail-shape-timber",
        },
    ),
    (
        "board",
        Message {
            message_id: "ab-detail-shape-board",
        },
    ),
    (
        "brick",
        Message {
            message_id: "ab-detail-shape-brick",
        },
    ),
    (
        "block",
        Message {
            message_id: "ab-detail-shape-block",
        },
    ),
    (
        "roof_tile",
        Message {
            message_id: "ab-detail-shape-roof-tile",
        },
    ),
    (
        "gutter",
        Message {
            message_id: "ab-detail-shape-gutter",
        },
    ),
];
const PREVIEW: f32 = 110.0;

/// The message that names the shape `key`.
pub(crate) fn name_of(key: &str) -> Option<&'static str> {
    let found = NAMES.iter().find(|(k, _)| *k == key)?;
    Some(found.1.message_id)
}

#[derive(Clone, Copy)]
struct Choice {
    open: bool,
    shape: usize,
    /// In millimeters.
    size: f64,
    spacing: f64,
    repeat: bool,
}

impl Choice {
    /// The shape at `at` with its usual size and spacing.
    fn take(&mut self, at: usize, shape: &Look) {
        self.shape = at;
        self.size = shape.size * 1000.0;
        self.spacing = shape.size * shape.spacing * 1000.0;
    }
}

thread_local! {
    static CHOICE: RefCell<Choice> = const {
        RefCell::new(Choice { open: false, shape: 0, size: 200.0, spacing: 1000.0, repeat: false })
    };
}

/// Opens the window.
pub fn open() {
    CHOICE.with_borrow_mut(|c| c.open = true);
}

/// Closes the window.
pub fn close() {
    CHOICE.with_borrow_mut(|c| c.open = false);
}

/// Draws the shape as large as the space takes.
fn draw(ui: &mut Ui, shape: &Look) {
    let t = arc_ui::theme::tokens(ui);
    let size = Vec2::new(ui.available_width(), PREVIEW + t.metrics.margin);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let ground = t.colors.viewport;
    ui.painter()
        .rect_filled(area, t.metrics.radius_control, ground);
    let lines = shape.at(1.0);
    let reach = lines
        .iter()
        .flat_map(|p| p.points.iter())
        .fold([0.5_f64, 0.5], |m, p| {
            [m[0].max(p[0].abs()), m[1].max(p[1].abs())]
        });
    let scale =
        (f64::from(area.width() - 24.0) / reach[0]).min(f64::from(PREVIEW - 8.0) / reach[1]) / 2.0;
    let color = t.colors.text;
    let stroke = Stroke::new(t.metrics.stroke, color);
    for piece in lines {
        #[allow(clippy::cast_possible_truncation, reason = "screen points")]
        let points: Vec<_> = piece
            .points
            .iter()
            .map(|p| area.center() + Vec2::new((p[0] * scale) as f32, (-p[1] * scale) as f32))
            .collect();
        ui.painter().add(match piece.inside {
            Inside::Solid => {
                Paint::convex_polygon(points, color, Stroke::new(0.0, Color32::TRANSPARENT))
            }
            _ => Paint::line(points, stroke),
        });
    }
}

/// A number of millimeters.
fn length(ui: &mut Ui, name: &str, value: &mut f64, range: (f64, f64)) {
    kit::field(ui, name, |ui, label| {
        ui.add(
            egui::DragValue::new(value)
                .range(range.0 * 1000.0..=range.1 * 1000.0)
                .speed(1.0)
                .max_decimals(1),
        )
        .labelled_by(label);
    });
}

/// The buttons that place the lines of a component of the project to be changed, and delete it.
fn change(ui: &mut Ui, part: &Part, say: &dyn Fn(&str) -> String) -> Option<Action> {
    ui.horizontal(|ui| {
        if ui
            .button(say(EDIT.message_id))
            .on_hover_text(say(EDIT_HINT.message_id))
            .clicked()
        {
            let items = serde_json::to_value(part.items()).ok()?;
            return Some(Action::Start(
                Intent::new(DETAIL_INSERT).with("items", items),
            ));
        }
        kit::danger(ui, &say(DELETE.message_id))
            .clicked()
            .then(|| Action::Intent(Intent::new(COMPONENT_DELETE).with("name", part.name.as_str())))
    })
    .inner
}

/// Draws the window while it is open.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    CHOICE.with_borrow_mut(|choice| {
        if !choice.open {
            return;
        }
        let localize = cx.localize;
        let say = |id: &str| localize.message(id, &[]).unwrap_or_else(|| id.to_owned());
        let Some(tab) = cx.tab.and_then(|t| cx.app.tab(t).ok()) else {
            return;
        };
        let snapshot = tab.document().snapshot();
        let own = detail_part::all(&snapshot);
        let count = SHAPES.len() + own.len();
        if choice.shape >= count {
            choice.shape = 0;
        }
        let key = |at: usize| {
            SHAPES.get(at).map_or_else(
                || {
                    own.get(at - SHAPES.len())
                        .map_or_else(String::new, |p| detail_part::key_of(&p.name))
                },
                |s| s.key.to_owned(),
            )
        };
        let mut stays = true;
        let mut place = false;
        let mut edited = None;
        egui::Window::new(say(TITLE.message_id))
            .id(egui::Id::unique("ab-detail-shapes"))
            .open(&mut stays)
            .collapsible(false)
            .resizable(false)
            .default_width(280.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("ab-detail-shapes-list")
                    .max_height(200.0)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for at in 0..count {
                            let key = key(at);
                            let label = detail_part::name_of(&key).map_or_else(
                                || say(name_of(&key).unwrap_or_default()),
                                str::to_owned,
                            );
                            let row = kit::Row {
                                label: &label,
                                icon: Some("detail-component"),
                                selected: at == choice.shape,
                                ..kit::Row::default()
                            };
                            if kit::row(ui, &row, |_| {}).clicked()
                                && let Some(shape) = look(&snapshot, &key)
                            {
                                choice.take(at, &shape);
                            }
                        }
                    });
                if let Some(shape) = look(&snapshot, &key(choice.shape)) {
                    draw(ui, &shape);
                }
                edited = choice
                    .shape
                    .checked_sub(SHAPES.len())
                    .and_then(|k| own.get(k))
                    .and_then(|part| change(ui, part, &say));
                length(ui, &say(SIZE.message_id), &mut choice.size, SIZE_RANGE);
                ui.checkbox(&mut choice.repeat, say(REPEAT.message_id));
                if choice.repeat {
                    length(
                        ui,
                        &say(SPACING.message_id),
                        &mut choice.spacing,
                        (0.01, 1000.0),
                    );
                }
                place = kit::primary(ui, &say(PLACE.message_id), true).clicked();
            });
        cx.actions.extend(edited);
        if place {
            let mut intent = Intent::new(DETAIL_COMPONENT)
                .with("shape", key(choice.shape))
                .with("size", choice.size / 1000.0)
                .with("repeat", choice.repeat);
            if choice.repeat {
                intent = intent.with("spacing", choice.spacing / 1000.0);
            }
            cx.actions.push(Action::Start(intent));
        }
        choice.open = stays && !place;
    });
}
