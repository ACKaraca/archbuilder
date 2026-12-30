//! The window of the switches: which switch turns on which lamps, and the buttons that link them.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::structure::OBJECT_SELECT;
use archbuilder_commands::switching::{SWITCH_LAY_OUT, SWITCH_LINK};
use archbuilder_model::switching::{self, Storey};
use archbuilder_model::units;

use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;
use crate::worked::Worked;

const TITLE: Message = Message {
    message_id: "ab-switches-title",
};
const RUNNING: Message = Message {
    message_id: "ab-switches-running",
};
const FAILED: Message = Message {
    message_id: "ab-switches-failed",
};
const NONE: Message = Message {
    message_id: "ab-switches-none",
};
const STOREY: Message = Message {
    message_id: "ab-switches-storey",
};
const SWITCH: Message = Message {
    message_id: "ab-switches-switch",
};
const LAMPS: Message = Message {
    message_id: "ab-switches-lamps",
};
const FREE: Message = Message {
    message_id: "ab-switches-free",
};
const DARK: Message = Message {
    message_id: "ab-switches-dark",
};
const DARK_HINT: Message = Message {
    message_id: "ab-switches-dark-hint",
};
const LINK: Message = Message {
    message_id: "ab-switches-link",
};
const LINK_HINT: Message = Message {
    message_id: "ab-switches-link-hint",
};
const UNLINK: Message = Message {
    message_id: "ab-switches-unlink",
};
const UNLINK_HINT: Message = Message {
    message_id: "ab-switches-unlink-hint",
};
const ALL: Message = Message {
    message_id: "ab-switches-all",
};
const ALL_HINT: Message = Message {
    message_id: "ab-switches-all-hint",
};
const NOTE: Message = Message {
    message_id: "ab-switches-note",
};

struct Window {
    open: bool,
    worked: Worked<Vec<Storey>>,
}

thread_local! {
    static WINDOW: RefCell<Window> = const {
        RefCell::new(Window {
            open: false,
            worked: Worked::new(),
        })
    };
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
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
        let mut done = Vec::new();
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-switches"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 16.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                let Some(found) = w.worked.follow(&snapshot, ui.ctx(), switching::report) else {
                    kit::note(ui, &say.text(&RUNNING));
                    return;
                };
                let Some(report) = found else {
                    kit::note(ui, &say.text(&FAILED));
                    return;
                };
                tall(ui, |ui| body(ui, report, &selected, &say, &mut done));
            });
        w.open = stays;
        cx.actions.extend(done.into_iter().map(Action::Intent));
    });
}

/// A row that selects `ids`.
fn row<'a>(
    ui: &mut Ui,
    (label, note): (&str, &str),
    icon: Option<&'static str>,
    ids: impl Iterator<Item = &'a ObjectId>,
    selected: &[ObjectId],
) -> Option<Intent> {
    let ids: Vec<&ObjectId> = ids.collect();
    let row = kit::Row {
        label,
        icon,
        note,
        selected: !ids.is_empty() && ids.iter().all(|id| selected.contains(id)),
        ..kit::Row::default()
    };
    kit::row(ui, &row, |_| {})
        .on_hover_text(note)
        .clicked()
        .then(|| {
            let ids: Vec<String> = ids.iter().map(ToString::to_string).collect();
            Intent::new(OBJECT_SELECT).with("objects", ids)
        })
}

fn body(
    ui: &mut Ui,
    storeys: &[Storey],
    selected: &[ObjectId],
    say: &Say<'_>,
    done: &mut Vec<Intent>,
) {
    if storeys.is_empty() {
        kit::note(ui, &say.text(&NONE));
        return;
    }
    for s in storeys {
        let words = [
            ("name", s.name.clone()),
            ("switches", s.switches.len().to_string()),
            ("lamps", s.lamps.to_string()),
        ];
        kit::muted(ui, say.with(&STOREY, &words));
        if !s.dark.is_empty() {
            let label = say.with(&DARK, &[("count", s.dark.len().to_string())]);
            let words = (label.as_str(), &*say.text(&DARK_HINT));
            done.extend(row(ui, words, Some("warnings"), s.dark.iter(), selected));
        }
        for w in &s.switches {
            let (label, note) = if w.lamps.is_empty() {
                (say.text(&FREE), String::new())
            } else {
                (
                    say.with(&SWITCH, &[("letter", w.letter.clone())]),
                    say.with(&LAMPS, &[("count", w.lamps.len().to_string())]),
                )
            };
            let ids = w.lamps.iter().chain([&w.id]);
            done.extend(row(ui, (&label, &note), None, ids, selected));
        }
    }
    ui.separator();
    let switch = storeys
        .iter()
        .flat_map(|s| &s.switches)
        .any(|w| selected.contains(&w.id));
    for (text, hint, on, intent) in [
        (&LINK, &LINK_HINT, switch, Intent::new(SWITCH_LINK)),
        (
            &UNLINK,
            &UNLINK_HINT,
            switch,
            Intent::new(SWITCH_LINK).with("free", true),
        ),
        (
            &ALL,
            &ALL_HINT,
            storeys.iter().any(|s| !s.dark.is_empty()),
            Intent::new(SWITCH_LAY_OUT),
        ),
    ] {
        if kit::primary(ui, &say.text(text), on)
            .on_hover_text(say.text(hint))
            .clicked()
        {
            done.push(intent);
        }
    }
    kit::note(ui, &say.text(&NOTE));
}
