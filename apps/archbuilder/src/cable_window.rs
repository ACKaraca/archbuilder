//! The window of the cables: how full the trays and conduits are, and the buttons that size them
//! and write the list of cables.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::cable::{CABLE_SIZE_TRAYS, EXPORT_CABLES};
use archbuilder_commands::structure::OBJECT_SELECT;
use archbuilder_model::cable::{self, Fill, Report};
use archbuilder_model::units;

use crate::performance_window::{Message, Say};
use crate::properties::kit;
use crate::worked::Worked;

const TITLE: Message = Message {
    message_id: "ab-cables-title",
};
const RUNNING: Message = Message {
    message_id: "ab-cables-running",
};
const FAILED: Message = Message {
    message_id: "ab-cables-failed",
};
const NONE: Message = Message {
    message_id: "ab-cables-none",
};
const NO_TRAYS: Message = Message {
    message_id: "ab-cables-no-trays",
};
const SUM: Message = Message {
    message_id: "ab-cables-sum",
};
const TRAY: Message = Message {
    message_id: "ab-cables-tray",
};
const EMPTY: Message = Message {
    message_id: "ab-cables-empty",
};
const FULL: Message = Message {
    message_id: "ab-cables-full",
};
const TOO_FULL: Message = Message {
    message_id: "ab-cables-too-full",
};
const MIXED: Message = Message {
    message_id: "ab-cables-mixed",
};
const SIZE: Message = Message {
    message_id: "ab-cables-size",
};
const SIZE_HINT: Message = Message {
    message_id: "ab-cables-size-hint",
};
const EXPORT: Message = Message {
    message_id: "ab-cables-export",
};
const LIMITS: Message = Message {
    message_id: "ab-cables-limits",
};

struct Window {
    open: bool,
    worked: Worked<Report>,
}

impl Window {
    const fn new() -> Self {
        Self {
            open: false,
            worked: Worked::new(),
        }
    }
}

thread_local! {
    static WINDOW: RefCell<Window> = const { RefCell::new(Window::new()) };
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
}

/// Draws the window while it is open and the tab shows a plan or a 3D view.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    WINDOW.with_borrow_mut(|w| {
        if !w.open {
            return;
        }
        let snapshot = cx
            .tab
            .and_then(|tab| Some(cx.app.tab(tab).ok()?.document().snapshot()));
        let Some(snapshot) = snapshot else {
            *w = Window::new();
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
        let mut started = Vec::new();
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-cables"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 16.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                let Some(done) = w.worked.follow(&snapshot, ui.ctx(), cable::report) else {
                    kit::note(ui, &say.text(&RUNNING));
                    return;
                };
                let Some(report) = done else {
                    kit::note(ui, &say.text(&FAILED));
                    return;
                };
                if report.cables.is_empty() {
                    kit::note(ui, &say.text(&NONE));
                } else {
                    let length = report.cables.iter().map(|c| c.length).sum();
                    let sum = [
                        ("count", report.cables.len().to_string()),
                        ("length", say.number(length, 0)),
                    ];
                    kit::muted(ui, say.with(&SUM, &sum));
                }
                trays(ui, report, &selected, &say, &mut started);
                ui.separator();
                let used = report.runs.iter().any(|r| r.cables > 0);
                if kit::primary(ui, &say.text(&SIZE), used)
                    .on_hover_text(say.text(&SIZE_HINT))
                    .clicked()
                {
                    started.push(Intent::new(CABLE_SIZE_TRAYS));
                }
                let listed = !report.cables.is_empty();
                if ui
                    .add_enabled(listed, egui::Button::new(say.text(&EXPORT)))
                    .clicked()
                {
                    started.push(Intent::new(EXPORT_CABLES));
                }
                kit::note(ui, &say.text(&LIMITS));
            });
        if !stays {
            *w = Window::new();
        }
        cx.actions.extend(started.into_iter().map(Action::Start));
    });
}

fn trays(
    ui: &mut Ui,
    report: &Report,
    selected: &[ObjectId],
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) {
    if report.runs.is_empty() {
        kit::note(ui, &say.text(&NO_TRAYS));
        return;
    }
    let height = arc_ui::theme::tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("cable-trays")
        .max_height(height * 8.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for run in &report.runs {
                let (note, trouble) = line(run, say);
                let row = kit::Row {
                    label: &run.name,
                    icon: trouble.is_some().then_some("warnings"),
                    note: &note,
                    selected: selected.contains(&run.run),
                    ..kit::Row::default()
                };
                let hover = trouble.as_deref().unwrap_or(&note);
                if kit::row(ui, &row, |_| {}).on_hover_text(hover).clicked() {
                    let ids = vec![run.run.to_string()];
                    started.push(Intent::new(OBJECT_SELECT).with("objects", ids));
                }
            }
        });
}

/// What the row of a tray says, and what is wrong with it.
fn line(run: &Fill, say: &Say<'_>) -> (String, Option<String>) {
    let size = ("size", run.size.clone());
    if run.cables == 0 {
        return (say.with(&EMPTY, &[size]), None);
    }
    let note = say.with(
        &TRAY,
        &[
            size,
            ("cables", run.cables.to_string()),
            ("fill", say.number(run.share * 100.0, 0)),
            ("allowed", say.number(run.allowed * 100.0, 0)),
        ],
    );
    let trouble = if run.share > run.allowed {
        Some(run.needed.map_or_else(
            || say.text(&TOO_FULL),
            |n| say.with(&FULL, &[("needed", say.number(n * 1000.0, 0))]),
        ))
    } else if run.mixed {
        Some(say.text(&MIXED))
    } else {
        None
    };
    (note, trouble)
}
