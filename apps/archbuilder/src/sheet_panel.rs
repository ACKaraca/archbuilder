//! The Sheets branch of the project browser and the sheet window (AB-SHEET-001, -002, -011): the
//! sheets of the project by number with their viewports numbered by detail, a menu on each (show,
//! publish as PDF, delete, remove a viewport), and a window that shows a sheet as the publication
//! draws it ([`archbuilder_io::publish::preview`]; outline text and fills are left out of the
//! window, the file has them). The window is read-only: every change is a command.

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::egui::{self, Color32, Pos2, Sense, Stroke, Ui, Vec2};
use arc_ui::{Intent, Localize};
use archbuilder_commands::sheet as commands;
use archbuilder_io::sheet_items::default_position;
use archbuilder_model::sheet::{self, ItemKind};

/// A message of the application.
struct Message {
    message_id: &'static str,
}

const SHEETS: Message = Message {
    message_id: "ab-outliner-sheets",
};
const SHEET_NEW: Message = Message {
    message_id: "ab-sheet-new",
};
const SHEET_SHOW: Message = Message {
    message_id: "ab-sheet-show",
};
const SHEET_PUBLISH: Message = Message {
    message_id: "ab-sheet-publish",
};
const SHEET_PUBLISH_DXF: Message = Message {
    message_id: "ab-sheet-publish-dxf",
};
const SHEET_DELETE: Message = Message {
    message_id: "ab-sheet-delete",
};
const SHEET_REMOVE_VIEW: Message = Message {
    message_id: "ab-sheet-remove-view",
};
const SHEET_PLACE_SCHEDULE: Message = Message {
    message_id: "ab-sheet-place-schedule",
};
const SHEET_NO_SCHEDULES: Message = Message {
    message_id: "ab-sheet-no-schedules",
};
const SHEET_NORTH_ARROW: Message = Message {
    message_id: "ab-sheet-add-north-arrow",
};
const SHEET_SCALE_BAR: Message = Message {
    message_id: "ab-sheet-add-scale-bar",
};
const SHEET_REMOVE_ITEM: Message = Message {
    message_id: "ab-sheet-remove-item",
};
const SHEET_EMPTY: Message = Message {
    message_id: "ab-sheet-empty",
};

fn say(localize: &dyn Localize, message: &Message) -> String {
    localize
        .message(message.message_id, &[])
        .unwrap_or_else(|| message.message_id.to_owned())
}

/// The preview of a sheet, kept for the revision it was drawn from.
struct Shown {
    sheet: ObjectId,
    revision: u64,
    data: Option<archbuilder_io::publish::Preview>,
}

/// The state of the branch: the sheet whose window is open.
#[derive(Default)]
pub struct SheetsBranch {
    shown: Option<Shown>,
}

/// The number the next new sheet takes: `A-101`, `A-102`, the first not in use.
#[must_use]
pub fn next_number(snapshot: &Snapshot) -> String {
    let taken = |n: &str| {
        sheet::sheets(snapshot).iter().any(|s| {
            archbuilder_model::names::same(
                archbuilder_model::types::text(&s.values, 0).unwrap_or_default(),
                n,
            )
        })
    };
    (101..)
        .map(|n| format!("A-{n}"))
        .find(|n| !taken(n))
        .unwrap_or_default()
}

/// The title of a viewport row: its own title, else the name of its view.
fn viewport_title(snapshot: &Snapshot, placed: &sheet::Placed) -> String {
    if placed.viewport.title.is_empty() {
        archbuilder_model::spatial::get(snapshot, placed.viewport.view)
            .and_then(|v| archbuilder_model::types::text(&v.values, 0).map(str::to_owned))
            .unwrap_or_default()
    } else {
        placed.viewport.title.clone()
    }
}

/// The command that places an item of `kind` on `sheet` at its default position.
fn place_intent(
    snapshot: &Snapshot,
    sheet: ObjectId,
    kind: ItemKind,
    schedule: Option<ObjectId>,
    viewport: Option<ObjectId>,
) -> Intent {
    let (x, y) = default_position(snapshot, sheet, kind, viewport);
    let mut intent = Intent::new(commands::SHEET_PLACE_ITEM)
        .with("sheet", sheet.to_string())
        .with("kind", kind.name())
        .with("x", x)
        .with("y", y);
    if let Some(s) = schedule {
        intent = intent.with("schedule", s.to_string());
    }
    if let Some(v) = viewport {
        intent = intent.with("viewport", v.to_string());
    }
    intent
}

impl SheetsBranch {
    /// Draws the branch and, when a sheet is open, its window.
    #[allow(clippy::too_many_lines, reason = "one menu per kind of row")]
    pub fn show(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>, snapshot: &Snapshot) {
        let sheets = sheet::sheets(snapshot);
        egui::CollapsingHeader::new(say(cx.localize, &SHEETS))
            .default_open(true)
            .show(ui, |ui| {
                if ui.button(say(cx.localize, &SHEET_NEW)).clicked() {
                    cx.actions.push(Action::Intent(
                        Intent::new(commands::SHEET_CREATE).with("number", next_number(snapshot)),
                    ));
                }
                if sheets.is_empty() {
                    ui.weak(say(cx.localize, &SHEET_EMPTY));
                }
                for object in &sheets {
                    let Some(paper) = sheet::Sheet::from_values(&object.values) else {
                        continue;
                    };
                    let r = ui.selectable_label(
                        self.shown.as_ref().is_some_and(|s| s.sheet == object.id),
                        paper.label(),
                    );
                    if r.double_clicked() {
                        self.shown = Some(Shown {
                            sheet: object.id,
                            revision: 0,
                            data: None,
                        });
                    }
                    r.context_menu(|ui| {
                        if ui.button(say(cx.localize, &SHEET_SHOW)).clicked() {
                            self.shown = Some(Shown {
                                sheet: object.id,
                                revision: 0,
                                data: None,
                            });
                            ui.close();
                        }
                        if ui.button(say(cx.localize, &SHEET_PUBLISH)).clicked() {
                            cx.actions.push(Action::Intent(
                                Intent::new(archbuilder_io::publish::PUBLISH_PDF)
                                    .with("sheets", arc_ui::object_list(&[object.id])),
                            ));
                            ui.close();
                        }
                        ui.menu_button(say(cx.localize, &SHEET_PLACE_SCHEDULE), |ui| {
                            let schedules = archbuilder_model::schedule::all(snapshot);
                            if schedules.is_empty() {
                                ui.weak(say(cx.localize, &SHEET_NO_SCHEDULES));
                            }
                            for schedule in schedules {
                                if ui.button(&schedule.name).clicked() {
                                    cx.actions.push(Action::Intent(place_intent(
                                        snapshot,
                                        object.id,
                                        ItemKind::Schedule,
                                        Some(schedule.id),
                                        None,
                                    )));
                                    ui.close();
                                }
                            }
                        });
                        if ui.button(say(cx.localize, &SHEET_NORTH_ARROW)).clicked() {
                            cx.actions.push(Action::Intent(place_intent(
                                snapshot,
                                object.id,
                                ItemKind::NorthArrow,
                                None,
                                None,
                            )));
                            ui.close();
                        }
                        ui.menu_button(say(cx.localize, &SHEET_SCALE_BAR), |ui| {
                            for placed in sheet::viewports(snapshot, object.id) {
                                let label = format!(
                                    "{}  {}",
                                    placed.detail,
                                    viewport_title(snapshot, &placed)
                                );
                                if ui.button(label).clicked() {
                                    cx.actions.push(Action::Intent(place_intent(
                                        snapshot,
                                        object.id,
                                        ItemKind::ScaleBar,
                                        None,
                                        Some(placed.object.id),
                                    )));
                                    ui.close();
                                }
                            }
                        });
                        if ui.button(say(cx.localize, &SHEET_PUBLISH_DXF)).clicked() {
                            cx.actions.push(Action::Intent(
                                Intent::new(archbuilder_io::publish_dxf::PUBLISH_DXF)
                                    .with("sheet", object.id.to_string()),
                            ));
                            ui.close();
                        }
                        if ui.button(say(cx.localize, &SHEET_DELETE)).clicked() {
                            cx.actions.push(Action::Intent(
                                Intent::new(commands::SHEET_DELETE)
                                    .with("sheet", object.id.to_string()),
                            ));
                            ui.close();
                        }
                    });
                    for placed in sheet::viewports(snapshot, object.id) {
                        let title = viewport_title(snapshot, &placed);
                        let row = ui.label(format!("    {}  {title}", placed.detail));
                        row.context_menu(|ui| {
                            if ui.button(say(cx.localize, &SHEET_REMOVE_VIEW)).clicked() {
                                cx.actions.push(Action::Intent(
                                    Intent::new(commands::SHEET_REMOVE_VIEW)
                                        .with("viewport", placed.object.id.to_string()),
                                ));
                                ui.close();
                            }
                        });
                    }
                    for (record, item) in sheet::items(snapshot, object.id) {
                        let name = match item.kind {
                            ItemKind::Schedule => item
                                .schedule
                                .and_then(|s| archbuilder_model::spatial::get(snapshot, s))
                                .and_then(|s| {
                                    archbuilder_model::types::text(&s.values, 0).map(str::to_owned)
                                })
                                .unwrap_or_default(),
                            ItemKind::NorthArrow => say(cx.localize, &SHEET_NORTH_ARROW),
                            ItemKind::ScaleBar => say(cx.localize, &SHEET_SCALE_BAR),
                        };
                        let row = ui.label(format!("    · {name}"));
                        row.context_menu(|ui| {
                            if ui.button(say(cx.localize, &SHEET_REMOVE_ITEM)).clicked() {
                                cx.actions.push(Action::Intent(
                                    Intent::new(commands::SHEET_REMOVE_ITEM)
                                        .with("item", record.id.to_string()),
                                ));
                                ui.close();
                            }
                        });
                    }
                }
            });
        self.window(ui, snapshot, cx.language);
    }

    /// The sheet window: the preview, drawn again when the document changed.
    fn window(&mut self, ui: &Ui, snapshot: &Snapshot, language: &str) {
        let Some(shown) = self.shown.as_mut() else {
            return;
        };
        let revision = snapshot.revision();
        if shown.data.is_none() || shown.revision != revision {
            shown.revision = revision;
            shown.data = archbuilder_io::publish::preview(snapshot, shown.sheet, language).ok();
        }
        let title = sheet::sheets(snapshot)
            .iter()
            .find(|s| s.id == shown.sheet)
            .and_then(|s| sheet::Sheet::from_values(&s.values))
            .map(|s| s.label());
        let Some((title, data)) = title.zip(shown.data.as_ref()) else {
            // The sheet is gone, or cannot be drawn.
            self.shown = None;
            return;
        };
        let mut open = true;
        egui::Window::new(title)
            .open(&mut open)
            .show(ui.ctx(), |ui| {
                let width = f64::from(ui.available_width().clamp(300.0, 900.0));
                let k = width / data.width.max(1.0);
                #[expect(clippy::cast_possible_truncation, reason = "screen points")]
                let size = Vec2::new(width as f32, (data.height * k) as f32);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                let painter = ui.painter_at(rect);
                painter.rect_filled(rect, 0.0, Color32::WHITE);
                #[expect(clippy::cast_possible_truncation, reason = "screen points")]
                let point = |p: &[f64; 2]| {
                    Pos2::new(
                        rect.left() + (p[0] * k) as f32,
                        rect.bottom() - (p[1] * k) as f32,
                    )
                };
                for (points, gray, line_width) in &data.lines {
                    let level = (gray.clamp(0.0, 1.0) * 255.0).round();
                    #[expect(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        reason = "0..=255"
                    )]
                    let color = Color32::from_gray(level as u8);
                    #[expect(clippy::cast_possible_truncation, reason = "screen points")]
                    let stroke = Stroke::new(((line_width * k) as f32).max(0.6), color);
                    let path: Vec<Pos2> = points.iter().map(point).collect();
                    painter.add(egui::Shape::line(path, stroke));
                }
            });
        if !open {
            self.shown = None;
        }
    }
}
