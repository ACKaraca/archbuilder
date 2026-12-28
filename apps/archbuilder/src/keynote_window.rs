//! The window of the keynotes: the list of the project with its texts, a form that adds or
//! changes one, a file to and from, and a button that places a key in the open view.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::detail_set::DETAIL_INSERT;
use archbuilder_commands::keynote::{KEYNOTE_DELETE, KEYNOTE_SET};
use archbuilder_io::keynote::{KEYNOTE_EXPORT, KEYNOTE_IMPORT};
use archbuilder_model::keynote::{self, Keynote};
use archbuilder_model::units;

use crate::performance_window::{Message, Say};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-keynotes-title",
};
const NONE: Message = Message {
    message_id: "ab-keynotes-none",
};
const SEARCH: Message = Message {
    message_id: "ab-keynotes-search",
};
const KEY: Message = Message {
    message_id: "ab-keynotes-key",
};
const TEXT: Message = Message {
    message_id: "ab-keynotes-text",
};
const GROUP: Message = Message {
    message_id: "ab-keynotes-group",
};
const NEW: Message = Message {
    message_id: "ab-keynotes-new",
};
const SAVE: Message = Message {
    message_id: "ab-keynotes-save",
};
const DELETE: Message = Message {
    message_id: "ab-keynotes-delete",
};
const PLACE: Message = Message {
    message_id: "ab-keynotes-place",
};
const IMPORT: Message = Message {
    message_id: "ab-keynotes-import",
};
const EXPORT: Message = Message {
    message_id: "ab-keynotes-export",
};
const HINT: Message = Message {
    message_id: "ab-keynotes-hint",
};

struct Window {
    open: bool,
    filter: String,
    /// The key of the keynote in the form; none for a new one.
    chosen: Option<String>,
    form: Keynote,
}

thread_local! {
    static WINDOW: RefCell<Window> = const { RefCell::new(Window {
        open: false,
        filter: String::new(),
        chosen: None,
        form: Keynote { key: String::new(), text: String::new(), parent: String::new() },
    }) };
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
}

/// Draws the window while it is open and a project is shown.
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
        let notes = keynote::all(&snapshot);
        let (mut started, mut stays) = (Vec::new(), true);
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-keynotes"))
            .open(&mut stays)
            .collapsible(true)
            .default_size([row * 17.0, row * 18.0])
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                list(ui, w, &notes, &say);
                form(ui, w, &notes, &say, &mut started);
                ui.horizontal(|ui| {
                    for (label, command) in [(&IMPORT, KEYNOTE_IMPORT), (&EXPORT, KEYNOTE_EXPORT)] {
                        if ui.button(say.text(label)).clicked() {
                            started.push(Intent::new(command));
                        }
                    }
                });
                kit::note(ui, &say.text(&HINT));
            });
        w.open = stays;
        cx.actions.extend(started.into_iter().map(Action::Start));
    });
}

fn list(ui: &mut Ui, w: &mut Window, notes: &[Keynote], say: &Say<'_>) {
    if notes.is_empty() {
        kit::note(ui, &say.text(&NONE));
        return;
    }
    kit::search_field(ui, &mut w.filter, &say.text(&SEARCH));
    let wanted = w.filter.trim().to_lowercase();
    let shown: Vec<&Keynote> = notes
        .iter()
        .filter(|n| {
            wanted.is_empty()
                || n.key.to_lowercase().contains(&wanted)
                || n.text.to_lowercase().contains(&wanted)
        })
        .collect();
    let row = arc_ui::theme::tokens(ui).metrics.row_height;
    let mut chosen = None;
    egui::ScrollArea::vertical()
        .id_salt("ab-keynotes-list")
        .max_height(row * 8.0)
        .show_rows(ui, row, shown.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for n in shown.get(range).unwrap_or_default() {
                let label = format!("{}  {}", n.key, n.text);
                let line = kit::Row {
                    label: &label,
                    depth: u8::from(!n.parent.is_empty()),
                    selected: w.chosen.as_ref() == Some(&n.key),
                    ..kit::Row::default()
                };
                if kit::row(ui, &line, |_| {}).clicked() {
                    chosen = Some((*n).clone());
                }
            }
        });
    if let Some(n) = chosen {
        w.chosen = Some(n.key.clone());
        w.form = n;
    }
}

fn form(ui: &mut Ui, w: &mut Window, notes: &[Keynote], say: &Say<'_>, started: &mut Vec<Intent>) {
    ui.separator();
    for (label, text, most) in [
        (&KEY, &mut w.form.key, 64),
        (&TEXT, &mut w.form.text, 2000),
        (&GROUP, &mut w.form.parent, 64),
    ] {
        kit::field(ui, &say.text(label), |ui, id| {
            ui.add(kit::edit(text).char_limit(most)).labelled_by(id);
        });
    }
    let kept = w
        .chosen
        .as_ref()
        .and_then(|key| notes.iter().find(|n| n.key == *key));
    ui.horizontal(|ui| {
        let ready = !w.form.key.trim().is_empty() && kept != Some(&w.form);
        if kit::primary(ui, &say.text(&SAVE), ready).clicked() {
            let mut intent = Intent::new(KEYNOTE_SET)
                .with("key", w.form.key.trim())
                .with("text", w.form.text.trim())
                .with("parent", w.form.parent.trim());
            if let Some(old) = kept {
                intent = intent.with("replaces", old.key.as_str());
            }
            w.chosen = Some(w.form.key.trim().to_owned());
            started.push(intent);
        }
        if ui.button(say.text(&NEW)).clicked() {
            w.chosen = None;
            w.form = Keynote::default();
        }
        if let Some(old) = kept {
            if ui.button(say.text(&PLACE)).clicked() {
                let note = serde_json::json!([{
                    "kind": "text", "position": [0.0, 0.0], "text": format!("{{key:{}}}", old.key),
                }]);
                started.push(Intent::new(DETAIL_INSERT).with("items", note));
            }
            if kit::danger(ui, &say.text(&DELETE)).clicked() {
                started.push(
                    Intent::new(KEYNOTE_DELETE).with("keys", serde_json::json!([old.key.clone()])),
                );
            }
        }
    });
}
