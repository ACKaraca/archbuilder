//! The window of the made-to-measure cabinets: the sizes, a front whose compartments are chosen by a
//! click, and the cut list of the cabinets of the project with the boards they are cut from.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use archbuilder_commands::casework::{
    self as commands, CABINET_CHANGE, CABINET_EXPORT, CABINET_PLACE, Cuts,
};
use archbuilder_model::casework::{
    self, BOARD_RANGE, Board, Cabinet, Cell, Column, DEPTH_RANGE, HEIGHT_RANGE, Inside, Kind,
    MOST_COLUMNS, MOST_IN_CELL, PLINTH_RANGE, WIDTH_RANGE,
};
use archbuilder_model::units;

use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;
use crate::worked::Worked;

const TITLE: Message = Message {
    message_id: "ab-cabinets-title",
};
const WIDTH: Message = Message {
    message_id: "ab-cabinets-width",
};
const DEPTH: Message = Message {
    message_id: "ab-cabinets-depth",
};
const HEIGHT: Message = Message {
    message_id: "ab-cabinets-height",
};
const PLINTH: Message = Message {
    message_id: "ab-cabinets-plinth",
};
const BOARD: Message = Message {
    message_id: "ab-cabinets-board",
};
const CELL: Message = Message {
    message_id: "ab-cabinets-cell",
};
const COLUMN_SHARE: Message = Message {
    message_id: "ab-cabinets-column-share",
};
const CELL_SHARE: Message = Message {
    message_id: "ab-cabinets-cell-share",
};
const INSIDE: Message = Message {
    message_id: "ab-cabinets-inside",
};
const SHELVES: Message = Message {
    message_id: "ab-cabinets-shelves",
};
const DRAWERS: Message = Message {
    message_id: "ab-cabinets-drawers",
};
const RAIL: Message = Message {
    message_id: "ab-cabinets-rail",
};
const COUNT: Message = Message {
    message_id: "ab-cabinets-count",
};
const DOORS: Message = Message {
    message_id: "ab-cabinets-doors",
};
const ADD_COLUMN: Message = Message {
    message_id: "ab-cabinets-add-column",
};
const DROP_COLUMN: Message = Message {
    message_id: "ab-cabinets-drop-column",
};
const SPLIT: Message = Message {
    message_id: "ab-cabinets-split",
};
const JOIN: Message = Message {
    message_id: "ab-cabinets-join",
};
const BAD: Message = Message {
    message_id: "ab-cabinets-bad",
};
const PLACE: Message = Message {
    message_id: "ab-cabinets-place",
};
const PLACE_HINT: Message = Message {
    message_id: "ab-cabinets-place-hint",
};
const TAKE: Message = Message {
    message_id: "ab-cabinets-take",
};
const TAKE_HINT: Message = Message {
    message_id: "ab-cabinets-take-hint",
};
const CHANGE: Message = Message {
    message_id: "ab-cabinets-change",
};
const CHANGE_HINT: Message = Message {
    message_id: "ab-cabinets-change-hint",
};
const CUTS: Message = Message {
    message_id: "ab-cabinets-cuts",
};
const NONE: Message = Message {
    message_id: "ab-cabinets-none",
};
const RUNNING: Message = Message {
    message_id: "ab-cabinets-running",
};
const FAILED: Message = Message {
    message_id: "ab-cabinets-failed",
};
const LENGTH: Message = Message {
    message_id: "ab-cabinets-length",
};
const ACROSS: Message = Message {
    message_id: "ab-cabinets-across",
};
const SAW: Message = Message {
    message_id: "ab-cabinets-saw",
};
const GRAIN: Message = Message {
    message_id: "ab-cabinets-grain",
};
const SUM: Message = Message {
    message_id: "ab-cabinets-sum",
};
const FITTINGS: Message = Message {
    message_id: "ab-cabinets-fittings",
};
const LARGE: Message = Message {
    message_id: "ab-cabinets-large",
};
const PIECE: Message = Message {
    message_id: "ab-cabinets-piece",
};
const SHEET: Message = Message {
    message_id: "ab-cabinets-sheet",
};
const EXPORT: Message = Message {
    message_id: "ab-cabinets-export",
};
const EXPORT_HINT: Message = Message {
    message_id: "ab-cabinets-export-hint",
};
const PART_SIDE: Message = Message {
    message_id: "ab-cabinets-part-side",
};
const PART_TOP: Message = Message {
    message_id: "ab-cabinets-part-top",
};
const PART_BOTTOM: Message = Message {
    message_id: "ab-cabinets-part-bottom",
};
const PART_DIVIDER: Message = Message {
    message_id: "ab-cabinets-part-divider",
};
const PART_FIXED: Message = Message {
    message_id: "ab-cabinets-part-fixed",
};
const PART_SHELF: Message = Message {
    message_id: "ab-cabinets-part-shelf",
};
const PART_BACK: Message = Message {
    message_id: "ab-cabinets-part-back",
};
const PART_PLINTH: Message = Message {
    message_id: "ab-cabinets-part-plinth",
};
const PART_DOOR: Message = Message {
    message_id: "ab-cabinets-part-door",
};
const PART_DRAWER_FRONT: Message = Message {
    message_id: "ab-cabinets-part-drawer-front",
};
const PART_DRAWER_SIDE: Message = Message {
    message_id: "ab-cabinets-part-drawer-side",
};
const PART_DRAWER_END: Message = Message {
    message_id: "ab-cabinets-part-drawer-end",
};
const PART_DRAWER_BOTTOM: Message = Message {
    message_id: "ab-cabinets-part-drawer-bottom",
};

const INSIDES: [(Inside, &Message); 3] = [
    (Inside::Shelves, &SHELVES),
    (Inside::Drawers, &DRAWERS),
    (Inside::Rail, &RAIL),
];

const fn part(kind: Kind) -> &'static Message {
    match kind {
        Kind::Side => &PART_SIDE,
        Kind::Top => &PART_TOP,
        Kind::Bottom => &PART_BOTTOM,
        Kind::Divider => &PART_DIVIDER,
        Kind::Fixed => &PART_FIXED,
        Kind::Shelf => &PART_SHELF,
        Kind::Back => &PART_BACK,
        Kind::Plinth => &PART_PLINTH,
        Kind::Door => &PART_DOOR,
        Kind::DrawerFront => &PART_DRAWER_FRONT,
        Kind::DrawerSide => &PART_DRAWER_SIDE,
        Kind::DrawerEnd => &PART_DRAWER_END,
        Kind::DrawerBottom => &PART_DRAWER_BOTTOM,
    }
}

struct Window {
    open: bool,
    design: Option<Cabinet>,
    /// The column and the compartment from the top that are chosen.
    at: (usize, usize),
    board: Option<Board>,
    worked: Worked<Vec<(ObjectId, Cabinet)>>,
    /// The last cut list with what it was made for.
    cuts: Option<(Vec<Cabinet>, Board, Cuts)>,
}

thread_local! {
    static WINDOW: RefCell<Window> = const {
        RefCell::new(Window {
            open: false,
            design: None,
            at: (0, 0),
            board: None,
            worked: Worked::new(),
            cuts: None,
        })
    };
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
}

fn placed(snapshot: &Snapshot) -> Vec<(ObjectId, Cabinet)> {
    commands::cabinets(snapshot, &[])
}

/// Draws the window while it is open.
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
        let mut made = Vec::new();
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-cabinets"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 18.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                let found = w.worked.follow(&snapshot, ui.ctx(), placed);
                let placed = found.map(|f| f.map(Vec::as_slice));
                tall(ui, |ui| {
                    let design = w.design.get_or_insert_with(Cabinet::default);
                    let known = placed.flatten().unwrap_or(&[]);
                    let one = known.iter().find(|(id, _)| selected.contains(id));
                    editor(ui, design, &mut w.at, one, &say, &mut made);
                    kit::fold(ui, "ab-cabinets-cuts", &say.text(&CUTS), true, |ui| {
                        let note = match placed {
                            None => Some(&RUNNING),
                            Some(None) => Some(&FAILED),
                            Some(Some([])) => Some(&NONE),
                            Some(Some(_)) => None,
                        };
                        if let Some(note) = note {
                            kit::note(ui, &say.text(note));
                            return;
                        }
                        let board = w.board.get_or_insert_with(Board::default);
                        list(ui, known, &selected, board, &mut w.cuts, &say, &mut made);
                    });
                });
            });
        w.open = stays;
        cx.actions.extend(made);
    });
}

fn number(ui: &mut Ui, title: &str, value: &mut f64, range: (f64, f64), speed: f64) {
    kit::field(ui, title, |ui, label| {
        let field = kit::number(value).range(range.0..=range.1).speed(speed);
        ui.add(field.max_decimals(3)).labelled_by(label);
    });
}

fn editor(
    ui: &mut Ui,
    design: &mut Cabinet,
    at: &mut (usize, usize),
    one: Option<&(ObjectId, Cabinet)>,
    say: &Say<'_>,
    made: &mut Vec<Action>,
) {
    for (title, value, range, speed) in [
        (&WIDTH, &mut design.width, WIDTH_RANGE, 0.01),
        (&DEPTH, &mut design.depth, DEPTH_RANGE, 0.01),
        (&HEIGHT, &mut design.height, HEIGHT_RANGE, 0.01),
        (&PLINTH, &mut design.plinth, PLINTH_RANGE, 0.01),
        (&BOARD, &mut design.board, BOARD_RANGE, 0.001),
    ] {
        number(ui, &say.text(title), value, range, speed);
    }
    front(ui, design, at, say);
    cell(ui, design, at, say);
    let good = design.valid();
    if !good {
        let error = arc_ui::theme::tokens(ui).colors.error;
        ui.colored_label(error, say.text(&BAD));
    }
    if kit::primary(ui, &say.text(&PLACE), good)
        .on_hover_text(say.text(&PLACE_HINT))
        .clicked()
    {
        made.push(Action::Start(
            Intent::new(CABINET_PLACE).with("design", sent(design)),
        ));
    }
    ui.horizontal_wrapped(|ui| {
        let take = egui::Button::new(say.text(&TAKE));
        if ui
            .add_enabled(one.is_some(), take)
            .on_hover_text(say.text(&TAKE_HINT))
            .clicked()
            && let Some((_, of)) = one
        {
            *design = of.clone();
            *at = (0, 0);
        }
        let change = egui::Button::new(say.text(&CHANGE));
        let other = one.is_some_and(|(_, of)| of != design);
        if ui
            .add_enabled(good && other, change)
            .on_hover_text(say.text(&CHANGE_HINT))
            .clicked()
            && let Some((id, _)) = one
        {
            made.push(Action::Intent(
                Intent::new(CABINET_CHANGE)
                    .with("component", id.to_string())
                    .with("design", sent(design)),
            ));
        }
    });
}

/// The design as the commands take it.
fn sent(c: &Cabinet) -> serde_json::Value {
    let columns: Vec<serde_json::Value> = c
        .columns
        .iter()
        .map(|column| {
            let cells: Vec<serde_json::Value> = column
                .cells
                .iter()
                .map(|c| {
                    serde_json::json!({
                        "share": c.share, "inside": c.inside, "count": c.count, "doors": c.doors,
                    })
                })
                .collect();
            serde_json::json!({"share": column.share, "cells": cells})
        })
        .collect();
    serde_json::json!({
        "width": c.width, "depth": c.depth, "height": c.height, "plinth": c.plinth,
        "board": c.board, "columns": columns,
    })
}

/// The cabinet from the front; a click chooses a compartment.
fn front(ui: &mut Ui, design: &Cabinet, at: &mut (usize, usize), say: &Say<'_>) {
    let tokens = arc_ui::theme::tokens(ui);
    let (thin, strong) = (tokens.colors.text_muted, tokens.colors.accent);
    let row = tokens.metrics.row_height;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), row * 9.0), Sense::hover());
    let room = rect.shrink(4.0);
    #[allow(clippy::cast_possible_truncation, reason = "sizes on the screen")]
    let (wide, high) = (design.width as f32, design.height as f32);
    let scale = (room.width() / wide).min(room.height() / high);
    let corner = pos2(
        room.center().x - wide * scale / 2.0,
        room.center().y + high * scale / 2.0,
    );
    #[allow(clippy::cast_possible_truncation, reason = "sizes on the screen")]
    let spot = |x: f64, z: f64| pos2(corner.x + x as f32 * scale, corner.y - z as f32 * scale);
    let area = |x: (f64, f64), z: (f64, f64)| Rect::from_two_pos(spot(x.0, z.0), spot(x.1, z.1));
    let line = Stroke::new(1.0, thin);
    let whole = area((0.0, design.width), (design.plinth, design.height));
    ui.painter()
        .rect_stroke(whole, 0.0, line, StrokeKind::Inside);
    if design.plinth > 0.0 {
        let plinth = area((0.02, design.width - 0.02), (0.0, design.plinth));
        ui.painter()
            .rect_stroke(plinth, 0.0, line, StrokeKind::Inside);
    }
    let order: Vec<(usize, usize)> = design
        .columns
        .iter()
        .enumerate()
        .flat_map(|(c, column)| (0..column.cells.len()).rev().map(move |k| (c, k)))
        .collect();
    for ((cell, [x, z]), key) in design.places().into_iter().zip(order) {
        let rect = area(x, z);
        if !rect.is_positive() {
            continue;
        }
        let id = ui.scope_id().with(("ab-cabinet-cell", key));
        let response = ui.interact(rect, id, Sense::click());
        let words = [
            ("column", (key.0 + 1).to_string()),
            ("cell", (key.1 + 1).to_string()),
        ];
        let (name, chosen) = (say.with(&CELL, &words), *at == key);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, true, chosen, &name)
        });
        if response.clicked() {
            *at = key;
        }
        inside(ui.painter(), rect, &cell, line);
        if chosen || response.hovered() || response.has_focus() {
            let width = if chosen { 2.0 } else { 1.0 };
            let edge = Stroke::new(width, strong);
            ui.painter()
                .rect_stroke(rect, 0.0, edge, StrokeKind::Inside);
        }
    }
}

/// What a compartment holds, and its doors with lines to their hinges.
fn inside(painter: &egui::Painter, rect: Rect, cell: &Cell, line: Stroke) {
    painter.rect_stroke(rect, 0.0, line, StrokeKind::Inside);
    let level = |share: f32| rect.top() + rect.height() * share;
    #[allow(clippy::cast_precision_loss, reason = "at most twelve")]
    let part = |k: u32, of: u32| k as f32 / of as f32;
    match cell.inside {
        Inside::Shelves => {
            for k in 1..=cell.count {
                painter.hline(rect.x_range(), level(part(k, cell.count + 1)), line);
            }
        }
        Inside::Drawers => {
            for k in 0..cell.count {
                if k > 0 {
                    painter.hline(rect.x_range(), level(part(k, cell.count)), line);
                }
                let y = level(part(2 * k + 1, 2 * cell.count));
                let middle = rect.center().x;
                let half = rect.width() * 0.12;
                painter.hline(middle - half..=middle + half, y, line);
            }
        }
        Inside::Rail => {
            let y = rect.top() + (rect.height() * 0.15).min(8.0);
            painter.hline(rect.x_range(), y, Stroke::new(2.0, line.color));
        }
    }
    let middle = rect.center();
    let doors = match cell.doors {
        0 => vec![],
        // The hinges are where the lines meet.
        1 => vec![(rect.left(), rect.right())],
        _ => vec![(rect.left(), middle.x), (rect.right(), middle.x)],
    };
    for (hinge, handle) in doors {
        let points = vec![
            pos2(handle, rect.top()),
            pos2(hinge, middle.y),
            pos2(handle, rect.bottom()),
        ];
        painter.extend(Shape::dashed_line(&points, line, 4.0, 3.0));
    }
    if cell.doors > 1 {
        painter.vline(middle.x, rect.y_range(), line);
    }
}

/// The chosen compartment and its column.
fn cell(ui: &mut Ui, design: &mut Cabinet, at: &mut (usize, usize), say: &Say<'_>) {
    let words = [
        ("column", (at.0 + 1).to_string()),
        ("cell", (at.1 + 1).to_string()),
    ];
    let columns = design.columns.len();
    let mut dropped = false;
    let mut added = false;
    if let Some(column) = design.columns.get_mut(at.0) {
        ui.strong(say.with(&CELL, &words));
        number(
            ui,
            &say.text(&COLUMN_SHARE),
            &mut column.share,
            (0.1, 20.0),
            0.05,
        );
        let cells = column.cells.len();
        if let Some(cell) = column.cells.get_mut(at.1) {
            number(
                ui,
                &say.text(&CELL_SHARE),
                &mut cell.share,
                (0.1, 20.0),
                0.05,
            );
            holds(ui, cell, say);
        }
        ui.horizontal_wrapped(|ui| {
            added = ui
                .add_enabled(
                    columns < MOST_COLUMNS,
                    egui::Button::new(say.text(&ADD_COLUMN)),
                )
                .clicked();
            dropped = ui
                .add_enabled(columns > 1, egui::Button::new(say.text(&DROP_COLUMN)))
                .clicked();
            if ui.button(say.text(&SPLIT)).clicked()
                && let Some(cell) = column.cells.get_mut(at.1)
            {
                cell.share /= 2.0;
                let half = *cell;
                column.cells.insert(at.1 + 1, half);
            }
            let join = egui::Button::new(say.text(&JOIN));
            if ui.add_enabled(cells > 1, join).clicked() {
                column.cells.remove(at.1);
                at.1 = at.1.saturating_sub(1);
            }
        });
    }
    if added {
        let cells = vec![Cell {
            share: 1.0,
            inside: Inside::Shelves,
            count: 3,
            doors: 0,
        }];
        design
            .columns
            .insert(at.0 + 1, Column { share: 1.0, cells });
        *at = (at.0 + 1, 0);
    } else if dropped {
        design.columns.remove(at.0);
        *at = (at.0.saturating_sub(1), 0);
    }
}

fn holds(ui: &mut Ui, cell: &mut Cell, say: &Say<'_>) {
    kit::field(ui, &say.text(&INSIDE), |ui, label| {
        let now = INSIDES.iter().find(|i| i.0 == cell.inside);
        kit::combo("ab-cabinets-inside")
            .selected_text(now.map_or_else(String::new, |i| say.text(i.1)))
            .show_ui(ui, |ui| {
                for (inside, name) in INSIDES {
                    ui.selectable_value(&mut cell.inside, inside, say.text(name));
                }
            })
            .response
            .labelled_by(label);
    });
    if cell.inside == Inside::Rail {
        cell.count = 0;
    } else {
        let least = u32::from(cell.inside == Inside::Drawers);
        cell.count = cell.count.max(least);
        kit::field(ui, &say.text(&COUNT), |ui, label| {
            ui.add(kit::number(&mut cell.count).range(least..=MOST_IN_CELL))
                .labelled_by(label);
        });
    }
    if cell.inside == Inside::Drawers {
        cell.doors = 0;
    } else {
        kit::field(ui, &say.text(&DOORS), |ui, label| {
            ui.add(kit::number(&mut cell.doors).range(0..=2))
                .labelled_by(label);
        });
    }
}

/// The cut list of the selected cabinets, else of all.
fn list(
    ui: &mut Ui,
    known: &[(ObjectId, Cabinet)],
    selected: &[ObjectId],
    board: &mut Board,
    kept: &mut Option<(Vec<Cabinet>, Board, Cuts)>,
    say: &Say<'_>,
    made: &mut Vec<Action>,
) {
    number(ui, &say.text(&LENGTH), &mut board.length, (0.3, 6.0), 0.01);
    number(ui, &say.text(&ACROSS), &mut board.width, (0.3, 3.0), 0.01);
    number(ui, &say.text(&SAW), &mut board.saw, (0.0, 0.02), 0.001);
    let mut grain = !board.turn;
    ui.checkbox(&mut grain, say.text(&GRAIN));
    board.turn = !grain;
    let chosen: Vec<&(ObjectId, Cabinet)> = known
        .iter()
        .filter(|(id, _)| selected.contains(id))
        .collect();
    let of: Vec<&(ObjectId, Cabinet)> = if chosen.is_empty() {
        known.iter().collect()
    } else {
        chosen
    };
    let same = kept.as_ref().is_some_and(|(cabinets, b, _)| {
        b == board && cabinets.len() == of.len() && cabinets.iter().zip(&of).all(|(a, b)| *a == b.1)
    });
    if !same {
        let cabinets: Vec<Cabinet> = of.iter().map(|(_, c)| c.clone()).collect();
        let cuts = commands::cuts(&cabinets, board);
        *kept = Some((cabinets, *board, cuts));
    }
    let Some((_, _, cuts)) = kept else { return };
    let count: usize = cuts.pieces.iter().map(|p| p.count).sum();
    ui.strong(say.with(
        &SUM,
        &[
            ("cabinets", cuts.cabinets.to_string()),
            ("panels", count.to_string()),
            ("boards", cuts.sheets.len().to_string()),
        ],
    ));
    let meters = |v: f64| format!("{} m", say.number(v, 1));
    let f = &cuts.fittings;
    kit::note(
        ui,
        &say.with(
            &FITTINGS,
            &[
                ("hinges", f.hinges.to_string()),
                ("handles", f.handles.to_string()),
                ("runners", f.runners.to_string()),
                ("pins", f.pins.to_string()),
                ("rail", meters(f.rail)),
                ("band", meters(cuts.band)),
            ],
        ),
    );
    if !cuts.too_large.is_empty() {
        let error = arc_ui::theme::tokens(ui).colors.error;
        let words = [("count", cuts.too_large.len().to_string())];
        ui.colored_label(error, say.with(&LARGE, &words));
    }
    if kit::primary(ui, &say.text(&EXPORT), true)
        .on_hover_text(say.text(&EXPORT_HINT))
        .clicked()
    {
        let ids: Vec<String> = of.iter().map(|(id, _)| id.to_string()).collect();
        made.push(Action::Start(
            Intent::new(CABINET_EXPORT)
                .with("objects", ids)
                .with("length", board.length)
                .with("width", board.width)
                .with("saw", board.saw)
                .with("grain", grain),
        ));
    }
    let mm = |v: f64| say.number(v * 1000.0, 0);
    for (k, p) in cuts.pieces.iter().enumerate() {
        let words = [
            ("number", (k + 1).to_string()),
            ("part", say.text(part(p.kind))),
            ("count", p.count.to_string()),
            ("length", mm(p.cut[0])),
            ("width", mm(p.cut[1])),
            ("thick", mm(p.thick)),
        ];
        kit::line(ui, say.with(&PIECE, &words));
    }
    for (k, sheet) in cuts.sheets.iter().enumerate() {
        let words = [("number", (k + 1).to_string()), ("thick", mm(sheet.thick))];
        kit::muted(ui, say.with(&SHEET, &words));
        drawn(ui, sheet, board);
    }
}

/// A board with its pieces and their numbers.
#[allow(clippy::cast_possible_truncation, reason = "sizes on the screen")]
fn drawn(ui: &mut Ui, sheet: &casework::Sheet, board: &Board) {
    let wide = ui.available_width() - 4.0;
    let scale = wide / board.length as f32;
    let size = vec2(wide, board.width as f32 * scale);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let tokens = arc_ui::theme::tokens(ui);
    let line = Stroke::new(1.0, tokens.colors.text_muted);
    let font = egui::TextStyle::Small.resolve(ui.style());
    let painter = ui.painter_at(rect);
    painter.rect_stroke(rect, 0.0, line, StrokeKind::Inside);
    for laid in &sheet.laid {
        let from = rect.min + vec2(laid.at[0] as f32, laid.at[1] as f32) * scale;
        let part =
            Rect::from_min_size(from, vec2(laid.size[0] as f32, laid.size[1] as f32) * scale);
        painter.rect(
            part,
            0.0,
            tokens.colors.accent.gamma_multiply(0.15),
            line,
            StrokeKind::Inside,
        );
        if part.width() > font.size && part.height() > font.size {
            painter.text(
                part.center(),
                egui::Align2::CENTER_CENTER,
                (laid.piece + 1).to_string(),
                font.clone(),
                tokens.colors.text,
            );
        }
    }
}
