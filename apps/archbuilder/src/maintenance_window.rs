//! The window of the maintenance: what is known of the selected equipment, the services of the
//! project by the day they are due, the labels with QR codes and the data sheets of the rooms.

use std::cell::RefCell;
use std::time::{SystemTime, UNIX_EPOCH};

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::maintenance::MAINTENANCE_SET;
use archbuilder_commands::room_sheet::ROOM_DRAW_SHEET;
use archbuilder_commands::structure::OBJECT_SELECT;
use archbuilder_io::labels::EXPORT_LABELS;
use archbuilder_model::maintenance::{MAX_MONTHS, MAX_TEXT, Served, Upkeep, served};
use archbuilder_model::programme::day_of;
use archbuilder_model::types::{COMPONENT, ROOM};
use archbuilder_model::{spatial, units};

use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;
use crate::worked::Worked;

const TITLE: Message = Message {
    message_id: "ab-maintenance-title",
};
const SELECT: Message = Message {
    message_id: "ab-maintenance-select",
};
const SERIAL: Message = Message {
    message_id: "ab-maintenance-serial",
};
const INSTALLED: Message = Message {
    message_id: "ab-maintenance-installed",
};
const WARRANTY: Message = Message {
    message_id: "ab-maintenance-warranty",
};
const LAST: Message = Message {
    message_id: "ab-maintenance-last",
};
const MONTHS: Message = Message {
    message_id: "ab-maintenance-months",
};
const NOTE: Message = Message {
    message_id: "ab-maintenance-note",
};
const NOT_A_DAY: Message = Message {
    message_id: "ab-maintenance-not-a-day",
};
const KEEP: Message = Message {
    message_id: "ab-maintenance-keep",
};
const SERVED_TODAY: Message = Message {
    message_id: "ab-maintenance-served-today",
};
const RUNNING: Message = Message {
    message_id: "ab-maintenance-running",
};
const EMPTY: Message = Message {
    message_id: "ab-maintenance-empty",
};
const SUM: Message = Message {
    message_id: "ab-maintenance-sum",
};
const NO_SERVICE: Message = Message {
    message_id: "ab-maintenance-no-service",
};
const ADDRESS: Message = Message {
    message_id: "ab-maintenance-address",
};
const ADDRESS_HINT: Message = Message {
    message_id: "ab-maintenance-address-hint",
};
const LABELS: Message = Message {
    message_id: "ab-maintenance-labels",
};
const ROOM_SHEET: Message = Message {
    message_id: "ab-maintenance-room-sheet",
};
const ROOM_SHEET_HINT: Message = Message {
    message_id: "ab-maintenance-room-sheet-hint",
};

struct Window {
    open: bool,
    /// The components selected the last time and what the first of them kept.
    selected: Vec<ObjectId>,
    kept: Upkeep,
    edited: Upkeep,
    address: String,
    worked: Worked<Vec<Served>>,
}

impl Window {
    fn new() -> Self {
        Self {
            open: false,
            selected: Vec::new(),
            kept: Upkeep::default(),
            edited: Upkeep::default(),
            address: String::new(),
            worked: Worked::new(),
        }
    }
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window::new());
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
}

/// Today, counted in days from 1970.
pub(crate) fn today() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_secs() / 86_400).ok())
        .unwrap_or(0)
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
            *w = Window::new();
            return;
        };
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let of_kind = |kind: &str| -> Vec<ObjectId> {
            cx.view.as_ref().map_or_else(Vec::new, |v| {
                let is = |id: &ObjectId| spatial::type_of(&snapshot, *id).as_deref() == Some(kind);
                v.selection().iter().copied().filter(is).collect()
            })
        };
        let (parts, rooms) = (of_kind(COMPONENT), of_kind(ROOM));
        let kept = parts
            .first()
            .and_then(|id| spatial::get(&snapshot, *id))
            .map(|o| Upkeep::of(&o))
            .unwrap_or_default();
        if parts != w.selected || kept != w.kept {
            w.selected = parts;
            w.edited = kept.clone();
            w.kept = kept;
        }
        let (mut made, mut started) = (None, Vec::new());
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-maintenance"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 18.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                tall(ui, |ui| {
                    if w.selected.is_empty() {
                        kit::note(ui, &say.text(&SELECT));
                    } else {
                        made = form(ui, w, &say);
                    }
                    ui.separator();
                    match w.worked.follow(&snapshot, ui.ctx(), |s| served(s, None)) {
                        Some(Some(found)) => services(ui, found, &w.selected, &say, &mut started),
                        Some(None) => {}
                        None => drop(kit::note(ui, &say.text(&RUNNING))),
                    }
                    ui.separator();
                    papers(ui, w, &rooms, &say, &mut started);
                })
            });
        if !stays {
            *w = Window::new();
        }
        cx.actions.extend(made.map(Action::Intent));
        cx.actions.extend(started.into_iter().map(Action::Start));
    });
}

/// The fields of the selected equipment; what was changed goes to all of it.
fn form(ui: &mut Ui, w: &mut Window, say: &Say<'_>) -> Option<Intent> {
    let line = |ui: &mut Ui, name: &Message, text: &mut String, hint: &str| {
        kit::field(ui, &say.text(name), |ui, label| {
            let edit = kit::edit(text).hint_text(hint).char_limit(MAX_TEXT / 4);
            ui.add(edit.desired_width(f32::INFINITY)).labelled_by(label);
        });
    };
    let mut sound = true;
    line(ui, &SERIAL, &mut w.edited.serial, "");
    for (name, slot) in [
        (&INSTALLED, &mut w.edited.installed),
        (&WARRANTY, &mut w.edited.warranty),
        (&LAST, &mut w.edited.last),
    ] {
        let mut text = slot.clone().unwrap_or_default();
        line(ui, name, &mut text, "2026-12-31");
        sound &= text.trim().is_empty() || day_of(&text).is_some();
        *slot = Some(text).filter(|t| !t.is_empty());
    }
    kit::field(ui, &say.text(&MONTHS), |ui, label| {
        let mut months = w.edited.months.unwrap_or(0);
        ui.add(kit::number(&mut months).range(0..=MAX_MONTHS))
            .labelled_by(label);
        w.edited.months = Some(months).filter(|m| *m > 0);
    });
    line(ui, &NOTE, &mut w.edited.note, "");
    if !sound {
        kit::note(ui, &say.text(&NOT_A_DAY));
    }
    let intent = || {
        let ids: Vec<String> = w.selected.iter().map(ToString::to_string).collect();
        Intent::new(MAINTENANCE_SET).with("components", ids)
    };
    let mut made = None;
    ui.horizontal(|ui| {
        let changed = w.edited != w.kept;
        if kit::primary(ui, &say.text(&KEEP), sound && changed).clicked() {
            let (new, old) = (&w.edited, &w.kept);
            let mut set = intent();
            for (key, new, old) in [
                ("serial", Some(&new.serial), Some(&old.serial)),
                ("note", Some(&new.note), Some(&old.note)),
                ("installed", new.installed.as_ref(), old.installed.as_ref()),
                ("warranty", new.warranty.as_ref(), old.warranty.as_ref()),
                ("last", new.last.as_ref(), old.last.as_ref()),
            ] {
                if new != old {
                    set = set.with(key, new.cloned().unwrap_or_default());
                }
            }
            if new.months != old.months {
                set = set.with("months", new.months.unwrap_or(0));
            }
            made = Some(set);
        }
        if ui.button(say.text(&SERVED_TODAY)).clicked() {
            made = Some(intent().with("last", archbuilder_model::programme::text_of(today())));
        }
    });
    made
}

/// The equipment with known upkeep, the next service first.
fn services(
    ui: &mut Ui,
    found: &[Served],
    selected: &[ObjectId],
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) {
    if found.is_empty() {
        kit::note(ui, &say.text(&EMPTY));
        return;
    }
    let today = today();
    let late = |s: &Served| s.upkeep.next().is_some_and(|n| n <= today);
    let sum = [
        ("count", found.len().to_string()),
        ("due", found.iter().filter(|s| late(s)).count().to_string()),
    ];
    kit::muted(ui, say.with(&SUM, &sum));
    let height = arc_ui::theme::tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("maintenance-services")
        .max_height(height * 8.0)
        .auto_shrink([false, true])
        .show_rows(ui, height, found.len(), |ui, rows| {
            for part in found.get(rows).unwrap_or_default() {
                let next = part.upkeep.next_text();
                let note = next.unwrap_or_else(|| say.text(&NO_SERVICE));
                let label = if part.mark.is_empty() {
                    &part.kind
                } else {
                    &part.mark
                };
                let row = kit::Row {
                    label,
                    icon: late(part).then_some("warnings"),
                    note: &note,
                    selected: selected.contains(&part.id),
                    ..kit::Row::default()
                };
                let hover: Vec<&str> = [
                    part.kind.as_str(),
                    part.room.as_deref().unwrap_or_default(),
                    &part.upkeep.serial,
                    &part.upkeep.note,
                ]
                .into_iter()
                .filter(|t| !t.is_empty())
                .collect();
                let shown = kit::row(ui, &row, |_| {}).on_hover_text(hover.join("\n"));
                if shown.clicked() {
                    let ids = vec![part.id.to_string()];
                    started.push(Intent::new(OBJECT_SELECT).with("objects", ids));
                }
            }
        });
}

/// The labels and the data sheets of the rooms.
fn papers(
    ui: &mut Ui,
    w: &mut Window,
    rooms: &[ObjectId],
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) {
    kit::field(ui, &say.text(&ADDRESS), |ui, label| {
        let edit = kit::edit(&mut w.address)
            .hint_text("https://")
            .char_limit(MAX_TEXT / 4);
        ui.add(edit.desired_width(f32::INFINITY))
            .on_hover_text(say.text(&ADDRESS_HINT))
            .labelled_by(label);
    });
    ui.horizontal(|ui| {
        if ui.button(say.text(&LABELS)).clicked() {
            let mut labels = Intent::new(EXPORT_LABELS);
            if !w.selected.is_empty() {
                let ids: Vec<String> = w.selected.iter().map(ToString::to_string).collect();
                labels = labels.with("components", ids);
            }
            if !w.address.trim().is_empty() {
                labels = labels.with("address", w.address.trim());
            }
            started.push(labels);
        }
        let sheet = egui::Button::new(say.text(&ROOM_SHEET));
        if ui
            .add_enabled(!rooms.is_empty(), sheet)
            .on_hover_text(say.text(&ROOM_SHEET_HINT))
            .on_disabled_hover_text(say.text(&ROOM_SHEET_HINT))
            .clicked()
        {
            let ids: Vec<String> = rooms.iter().map(ToString::to_string).collect();
            started.push(Intent::new(ROOM_DRAW_SHEET).with("rooms", ids));
        }
    });
}
