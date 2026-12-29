//! The window of the precast panels: how the selected walls and floors are divided, the panels of
//! the project with their masses, and the files for the factory.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::precast::DIVIDE;
use archbuilder_commands::structure::OBJECT_SELECT;
use archbuilder_io::precast_file::EXPORT_PRECAST;
use archbuilder_model::precast::{self, JOINT_RANGE, Piece, Precast, Rules, SIZE_RANGE};
use archbuilder_model::types::{FLOOR, WALL};
use archbuilder_model::{spatial, units};

use crate::performance_window::{Message, Say};
use crate::properties::kit;
use crate::worked::Worked;

const TITLE: Message = Message {
    message_id: "ab-precast-title",
};
const SELECT: Message = Message {
    message_id: "ab-precast-select",
};
const WIDTH: Message = Message {
    message_id: "ab-precast-width",
};
const LENGTH: Message = Message {
    message_id: "ab-precast-length",
};
const JOINT: Message = Message {
    message_id: "ab-precast-joint",
};
const TURNED: Message = Message {
    message_id: "ab-precast-turned",
};
const APPLY: Message = Message {
    message_id: "ab-precast-apply",
};
const REMOVE: Message = Message {
    message_id: "ab-precast-remove",
};
const RUNNING: Message = Message {
    message_id: "ab-precast-running",
};
const FAILED: Message = Message {
    message_id: "ab-precast-failed",
};
const SUM: Message = Message {
    message_id: "ab-precast-sum",
};
const PIECE: Message = Message {
    message_id: "ab-precast-piece",
};
const TOO_HEAVY: Message = Message {
    message_id: "ab-precast-too-heavy",
};
const SKIPPED: Message = Message {
    message_id: "ab-precast-skipped",
};
const EXPORT: Message = Message {
    message_id: "ab-precast-export",
};

/// How a wall or floor is divided until something else is typed.
const USUAL: Rules = Rules {
    width: 3.0,
    length: 12.0,
    joint: 0.02,
    turned: false,
};

struct Window {
    open: bool,
    rules: Rules,
    /// The hosts selected the last time, whose rules were taken over.
    selected: Vec<ObjectId>,
    worked: Worked<Precast>,
}

impl Window {
    const fn new() -> Self {
        Self {
            open: false,
            rules: USUAL,
            selected: Vec::new(),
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
        let hosts: Vec<ObjectId> = cx.view.as_ref().map_or_else(Vec::new, |v| {
            let is = |id: &ObjectId| {
                let kind = spatial::type_of(&snapshot, *id);
                matches!(kind.as_deref(), Some(WALL | FLOOR))
            };
            v.selection().iter().copied().filter(is).collect()
        });
        if hosts != w.selected {
            let kept = hosts
                .iter()
                .filter_map(|id| spatial::get(&snapshot, *id))
                .find_map(|o| precast::of(&snapshot, &o));
            if let Some(kept) = kept {
                w.rules = kept;
            }
            w.selected.clone_from(&hosts);
        }
        let (mut made, mut started) = (None, Vec::new());
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-precast"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 16.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                made = form(ui, w, &say);
                ui.separator();
                match w.worked.follow(&snapshot, ui.ctx(), precast::of_project) {
                    None => drop(kit::note(ui, &say.text(&RUNNING))),
                    Some(None) => drop(kit::note(ui, &say.text(&FAILED))),
                    Some(Some(found)) => pieces(ui, found, &hosts, &say, &mut started),
                }
            });
        if !stays {
            *w = Window::new();
        }
        cx.actions.extend(made.map(Action::Intent));
        cx.actions.extend(started.into_iter().map(Action::Start));
    });
}

fn form(ui: &mut Ui, w: &mut Window, say: &Say<'_>) -> Option<Intent> {
    for (label, value, range, per) in [
        (&WIDTH, &mut w.rules.width, SIZE_RANGE, 1.0),
        (&LENGTH, &mut w.rules.length, SIZE_RANGE, 1.0),
        (&JOINT, &mut w.rules.joint, JOINT_RANGE, 1000.0),
    ] {
        kit::field(ui, &say.text(label), |ui, label| {
            let mut shown = *value * per;
            let typed = ui
                .add(
                    kit::number(&mut shown)
                        .range(range.0 * per..=range.1 * per)
                        .max_decimals(2)
                        .speed(0.05 * per.sqrt()),
                )
                .labelled_by(label);
            if typed.changed() {
                *value = shown / per;
            }
        });
    }
    ui.checkbox(&mut w.rules.turned, say.text(&TURNED));
    let any = !w.selected.is_empty();
    if !any {
        kit::note(ui, &say.text(&SELECT));
    }
    let hosts = || -> Vec<String> { w.selected.iter().map(ToString::to_string).collect() };
    let mut made = None;
    ui.horizontal(|ui| {
        if kit::primary(ui, &say.text(&APPLY), any).clicked() {
            made = Some(
                Intent::new(DIVIDE)
                    .with("hosts", hosts())
                    .with("width", w.rules.width)
                    .with("length", w.rules.length)
                    .with("joint", w.rules.joint)
                    .with("turned", w.rules.turned),
            );
        }
        let remove = egui::Button::new(say.text(&REMOVE));
        if ui.add_enabled(any, remove).clicked() {
            made = Some(Intent::new(DIVIDE).with("hosts", hosts()));
        }
    });
    made
}

fn pieces(
    ui: &mut Ui,
    found: &Precast,
    selected: &[ObjectId],
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) {
    if !found.skipped.is_empty() {
        let count = [("count", found.skipped.len().to_string())];
        kit::note(ui, &say.with(&SKIPPED, &count));
    }
    if found.pieces.is_empty() {
        return;
    }
    let panels = || found.pieces.iter().flat_map(|p| &p.panels);
    let sum = [
        ("marks", found.pieces.len().to_string()),
        ("panels", panels().count().to_string()),
        (
            "mass",
            say.number(panels().map(|p| p.mass).sum::<f64>() / 1000.0, 1),
        ),
    ];
    kit::muted(ui, say.with(&SUM, &sum));
    let height = arc_ui::theme::tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("precast-pieces")
        .max_height(height * 8.0)
        .auto_shrink([false, true])
        .show_rows(ui, height, found.pieces.len(), |ui, rows| {
            for piece in found.pieces.get(rows).unwrap_or_default() {
                line(ui, piece, selected, say, started);
            }
        });
    if ui.button(say.text(&EXPORT)).clicked() {
        started.push(Intent::new(EXPORT_PRECAST));
    }
}

fn line(
    ui: &mut Ui,
    piece: &Piece,
    selected: &[ObjectId],
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) {
    let Some(panel) = piece.panels.first() else {
        return;
    };
    let note = say.with(
        &PIECE,
        &[
            ("count", piece.panels.len().to_string()),
            ("length", say.number(panel.size[0], 2)),
            ("width", say.number(panel.size[1], 2)),
            ("mass", say.number(panel.mass / 1000.0, 2)),
        ],
    );
    let heavy = panel.anchor().is_none();
    let row = kit::Row {
        label: &piece.mark,
        icon: heavy.then_some("warnings"),
        note: &note,
        selected: piece.panels.iter().any(|p| selected.contains(&p.host)),
        ..kit::Row::default()
    };
    let hover = if heavy {
        say.text(&TOO_HEAVY)
    } else {
        note.clone()
    };
    if kit::row(ui, &row, |_| {}).on_hover_text(hover).clicked() {
        let mut hosts: Vec<String> = piece.panels.iter().map(|p| p.host.to_string()).collect();
        hosts.dedup();
        started.push(Intent::new(OBJECT_SELECT).with("objects", hosts));
    }
}
