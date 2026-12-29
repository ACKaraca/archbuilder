//! The window of the second language of the sheets: which one, beside the first or in its place,
//! and the texts of the sheets with their translations.

use std::cell::RefCell;
use std::collections::BTreeMap;

use arc_app::shell::{Action, PanelContext};
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_io::bilingual::{SECOND_LANGUAGE, SheetText, read};
use archbuilder_model::bilingual::Second;
use archbuilder_model::{spatial, units};

use crate::performance_window::{Message, Say};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-bilingual-title",
};
const LANGUAGE: Message = Message {
    message_id: "ab-bilingual-language",
};
const NONE: Message = Message {
    message_id: "ab-bilingual-none",
};
const ENGLISH: Message = Message {
    message_id: "ab-bilingual-english",
};
const TURKISH: Message = Message {
    message_id: "ab-bilingual-turkish",
};
const OTHER: Message = Message {
    message_id: "ab-bilingual-other",
};
const CODE: Message = Message {
    message_id: "ab-bilingual-code",
};
const BESIDE: Message = Message {
    message_id: "ab-bilingual-beside",
};
const ALONE: Message = Message {
    message_id: "ab-bilingual-alone",
};
const SAME: Message = Message {
    message_id: "ab-bilingual-same",
};
const READ: Message = Message {
    message_id: "ab-bilingual-read",
};
const COUNT: Message = Message {
    message_id: "ab-bilingual-count",
};
const MISSING: Message = Message {
    message_id: "ab-bilingual-missing",
};
const SAVE: Message = Message {
    message_id: "ab-bilingual-save",
};
const HINT: Message = Message {
    message_id: "ab-bilingual-hint",
};
const FAILED: Message = Message {
    message_id: "ab-bilingual-failed",
};

/// The code a language other than the known ones starts with.
const ANOTHER: &str = "de";

struct Window {
    open: bool,
    /// The texts of the sheets as read last, for the language they were read for.
    texts: Option<(String, Vec<SheetText>)>,
    failed: bool,
    /// The translations typed and not saved yet.
    typed: BTreeMap<String, String>,
    /// The code of another language while it is typed.
    code: Option<String>,
    only_missing: bool,
}

impl Window {
    const fn new() -> Self {
        Self {
            open: false,
            texts: None,
            failed: false,
            typed: BTreeMap::new(),
            code: None,
            only_missing: true,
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
        let first = spatial::language(&snapshot).unwrap_or(cx.language);
        let mut stays = true;
        let mut made = None;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-bilingual"))
            .open(&mut stays)
            .collapsible(true)
            .default_size([row * 24.0, row * 16.0])
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                let second = Second::of(&snapshot);
                made = language(ui, w, &second, first, &say);
                if !second.language.is_empty() {
                    ui.separator();
                    let saved = texts(ui, w, &snapshot, (&second, first), &say);
                    made = made.take().or(saved);
                }
            });
        if !stays {
            *w = Window::new();
        }
        cx.actions.extend(made.map(Action::Intent));
    });
}

/// The choice of the language and of its place.
fn language(
    ui: &mut Ui,
    w: &mut Window,
    second: &Second,
    first: &str,
    say: &Say<'_>,
) -> Option<Intent> {
    let mut chosen = None;
    let name = match second.language.as_str() {
        "" => &NONE,
        "en" => &ENGLISH,
        "tr" => &TURKISH,
        _ => &OTHER,
    };
    kit::field(ui, &say.text(&LANGUAGE), |ui, _| {
        kit::combo("bilingual-language")
            .selected_text(say.text(name))
            .show_ui(ui, |ui| {
                for (code, message) in [
                    ("", &NONE),
                    ("en", &ENGLISH),
                    ("tr", &TURKISH),
                    (ANOTHER, &OTHER),
                ] {
                    let on = message.message_id == name.message_id;
                    if ui.selectable_label(on, say.text(message)).clicked() && !on {
                        chosen = Some(code.to_owned());
                    }
                }
            });
    });
    if name.message_id == OTHER.message_id {
        let code = w.code.get_or_insert_with(|| second.language.clone());
        kit::field(ui, &say.text(&CODE), |ui, label| {
            let edit = ui.add(kit::edit(code).char_limit(16)).labelled_by(label);
            if edit.lost_focus() && !code.trim().is_empty() && *code != second.language {
                chosen = Some(code.trim().to_owned());
            }
        });
    }
    let made = chosen.map(|code| {
        w.texts = None;
        w.code = None;
        Intent::new(SECOND_LANGUAGE).with("language", code)
    });
    if second.language.is_empty() {
        return made;
    }
    let mut alone = second.alone;
    ui.horizontal(|ui| {
        ui.radio_value(&mut alone, false, say.text(&BESIDE));
        ui.radio_value(&mut alone, true, say.text(&ALONE));
    });
    if first.get(..2) == second.language.get(..2) {
        kit::note(ui, &say.text(&SAME));
    }
    made.or_else(|| {
        (alone != second.alone).then(|| Intent::new(SECOND_LANGUAGE).with("alone", alone))
    })
}

/// The texts of the sheets with a field for the translation of each.
fn texts(
    ui: &mut Ui,
    w: &mut Window,
    snapshot: &Snapshot,
    (second, first): (&Second, &str),
    say: &Say<'_>,
) -> Option<Intent> {
    if ui.button(say.text(&READ)).clicked() {
        // Drawing every sheet takes a while, so it is done when asked for only.
        let read = read(snapshot, first);
        w.failed = read.is_err();
        w.texts = read.ok().map(|t| (second.language.clone(), t.texts));
        w.typed.clear();
    }
    if w.failed {
        kit::note(ui, &say.text(&FAILED));
    }
    let Some((language, texts)) = &mut w.texts else {
        kit::note(ui, &say.text(&HINT));
        return None;
    };
    if *language != second.language {
        w.texts = None;
        return None;
    }
    let lacking = texts.iter().filter(|t| t.second.is_none()).count();
    let numbers = [
        ("count", texts.len().to_string()),
        ("missing", lacking.to_string()),
    ];
    kit::note(ui, &say.with(&COUNT, &numbers));
    ui.checkbox(&mut w.only_missing, say.text(&MISSING));
    let shown: Vec<&SheetText> = texts
        .iter()
        .filter(|t| !w.only_missing || t.second.is_none())
        .collect();
    let height = arc_ui::theme::tokens(ui).metrics.row_height * 1.2;
    egui::ScrollArea::vertical()
        .id_salt("ab-bilingual-texts")
        .max_height(height * 10.0)
        .auto_shrink([false, true])
        .show_rows(ui, height, shown.len(), |ui, rows| {
            for text in shown.get(rows).unwrap_or_default() {
                ui.horizontal(|ui| {
                    let half = ui.available_width() / 2.0 - 8.0;
                    let label = ui
                        .add_sized(
                            [half, height],
                            egui::Label::new(&text.text)
                                .truncate()
                                .halign(egui::Align::LEFT),
                        )
                        .on_hover_text(&text.sheet);
                    let typed = w
                        .typed
                        .entry(text.text.clone())
                        .or_insert_with(|| text.second.clone().unwrap_or_default());
                    ui.add_sized([half, height], kit::edit(typed).char_limit(400))
                        .labelled_by(label.id);
                });
            }
        });
    let changed: BTreeMap<&String, &String> = w
        .typed
        .iter()
        .filter(|(text, typed)| {
            let had = texts.iter().find(|t| t.text == **text);
            had.is_some_and(|t| t.second.as_deref().unwrap_or_default() != typed.trim())
        })
        .collect();
    if !kit::primary(ui, &say.text(&SAVE), !changed.is_empty()).clicked() {
        return None;
    }
    let words = serde_json::to_value(&changed).ok()?;
    for text in texts.iter_mut() {
        if let Some(typed) = w.typed.get(&text.text) {
            let typed = typed.trim();
            text.second = (!typed.is_empty()).then(|| typed.to_owned());
        }
    }
    Some(Intent::new(SECOND_LANGUAGE).with("words", words))
}
