//! The window that finds a tool: the buttons of the command panel by a word of their name, of
//! what they do or of their command, with the tab each one stands in.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext, ToolItem};
use arc_ui::LineAction;
use arc_ui::egui::{self, Key, Modifiers, Ui, Vec2};
use archbuilder_model::{names, units};

use crate::performance_window::{Message, Say};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-find-title",
};
const SEARCH: Message = Message {
    message_id: "ab-find-search",
};
const NONE: Message = Message {
    message_id: "ab-find-none",
};
const MORE: Message = Message {
    message_id: "ab-find-more",
};
const KEYS: Message = Message {
    message_id: "ab-find-keys",
};

/// The most tools listed at once.
const SHOWN: usize = 12;

/// A button of the command panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tool {
    /// Its name in the language of the interface.
    pub label: String,
    /// What it does.
    pub hint: String,
    /// The tab and the group it stands in.
    pub place: String,
    /// The text it submits to the command line.
    pub line: String,
    /// Its icon.
    pub icon: String,
}

/// The tools of the command panel, each once, in the order of the tabs.
pub fn tools(message: &dyn Fn(&str) -> String) -> Vec<Tool> {
    let mut out: Vec<Tool> = Vec::new();
    for tab in crate::chrome::command_tabs() {
        if tab.context.is_some() {
            continue;
        }
        for group in tab.groups {
            for item in group.items {
                let ToolItem::IconButton {
                    label,
                    hint,
                    line,
                    icon,
                    ..
                } = item
                else {
                    continue;
                };
                if out.iter().any(|t| t.line == line) {
                    continue;
                }
                out.push(Tool {
                    label: message(&label),
                    hint: hint.map(|h| message(&h)).unwrap_or_default(),
                    place: format!("{} › {}", message(&tab.label), message(&group.label)),
                    line,
                    icon,
                });
            }
        }
    }
    out
}

/// `text` for comparison: case folded, and the letters of Turkish without their marks, so that a
/// word typed without them is found.
fn plain(text: &str) -> String {
    names::fold(text)
        .chars()
        .filter(|c| *c != '\u{307}')
        .map(|c| match c {
            'ş' => 's',
            'ç' => 'c',
            'ğ' => 'g',
            'ü' | 'û' => 'u',
            'ö' => 'o',
            'â' => 'a',
            'î' => 'i',
            _ => c,
        })
        .collect()
}

/// The places in `tools` of those that have every word of `text`, the best first: a name that
/// starts with the text, a name with a word that starts so, a name that has it, then the rest.
pub fn find(tools: &[Tool], text: &str) -> Vec<usize> {
    let text = plain(text);
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<(u8, usize)> = tools
        .iter()
        .enumerate()
        .filter_map(|(k, tool)| {
            let name = plain(&tool.label);
            let all = format!(
                "{name} {} {} {}",
                plain(&tool.hint),
                plain(&tool.place),
                plain(&tool.line)
            );
            if !words.iter().all(|w| all.contains(w)) {
                return None;
            }
            let rank = if name.starts_with(&text) {
                0
            } else if words
                .iter()
                .all(|w| name.split_whitespace().any(|n| n.starts_with(w)))
            {
                1
            } else if words.iter().all(|w| name.contains(w)) {
                2
            } else {
                3
            };
            Some((rank, k))
        })
        .collect();
    out.sort_unstable();
    out.into_iter().map(|(_, k)| k).collect()
}

struct Window {
    open: bool,
    /// Whether the search field takes the keyboard in the next frame.
    focus: bool,
    text: String,
    mark: usize,
    /// The tools, and the language they are named in.
    tools: (String, Vec<Tool>),
}

thread_local! {
    static WINDOW: RefCell<Window> = const {
        RefCell::new(Window {
            open: false,
            focus: false,
            text: String::new(),
            mark: 0,
            tools: (String::new(), Vec::new()),
        })
    };
}

/// Opens the window with an empty search, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| {
        w.open = !w.open;
        w.focus = w.open;
        w.text.clear();
        w.mark = 0;
    });
}

/// Draws the window while it is open.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    WINDOW.with_borrow_mut(|w| {
        if !w.open {
            return;
        }
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        if w.tools.1.is_empty() || w.tools.0 != cx.language {
            let message = |id: &str| localize.message(id, &[]).unwrap_or_else(|| id.to_owned());
            w.tools = (cx.language.to_owned(), tools(&message));
        }
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        let mut stays = true;
        let mut chosen = None;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-find-tool"))
            .open(&mut stays)
            .collapsible(false)
            .resizable(false)
            .default_width(row * 22.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                chosen = body(ui, w, &say);
            });
        w.open = stays && chosen.is_none();
        if let Some(Some(line)) = chosen {
            cx.actions.push(Action::Line(LineAction::Submit(line)));
        }
    });
}

/// The search and what it finds; the line of the tool that was chosen, or `Some(None)` when the
/// window is to close.
fn body(ui: &mut Ui, w: &mut Window, say: &Say<'_>) -> Option<Option<String>> {
    // Read before the field, which would take the keys.
    let (down, up, enter, escape) = ui.input_mut(|i| {
        let mut key = |k| i.consume_key(Modifiers::NONE, k);
        (
            key(Key::ArrowDown),
            key(Key::ArrowUp),
            key(Key::Enter),
            key(Key::Escape),
        )
    });
    if escape {
        return Some(None);
    }
    let field = kit::search_field(ui, &mut w.text, &say.text(&SEARCH));
    if std::mem::take(&mut w.focus) {
        field.request_focus();
    }
    if field.changed() {
        w.mark = 0;
    }
    let found = find(&w.tools.1, &w.text);
    let shown = found.len().min(SHOWN);
    if down {
        w.mark += 1;
    }
    if up {
        w.mark = w.mark.saturating_sub(1);
    }
    w.mark = w.mark.min(shown.saturating_sub(1));
    let mut chosen = None;
    for (k, tool) in found
        .iter()
        .take(SHOWN)
        .filter_map(|k| w.tools.1.get(*k))
        .enumerate()
    {
        let line = kit::Row {
            label: &tool.label,
            icon: Some(&tool.icon),
            note: &tool.place,
            selected: k == w.mark,
            ..kit::Row::default()
        };
        let clicked = kit::row(ui, &line, |_| {})
            .on_hover_text(&tool.hint)
            .clicked();
        if clicked || (enter && k == w.mark) {
            chosen = Some(Some(tool.line.clone()));
        }
    }
    if found.is_empty() && !w.text.trim().is_empty() {
        kit::note(ui, &say.text(&NONE));
    }
    if found.len() > SHOWN {
        let more = (found.len() - SHOWN).to_string();
        kit::muted(ui, say.with(&MORE, &[("count", more)]));
    }
    kit::note(ui, &say.text(&KEYS));
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(label: &str, hint: &str, line: &str) -> Tool {
        Tool {
            label: label.into(),
            hint: hint.into(),
            place: String::new(),
            line: line.into(),
            icon: String::new(),
        }
    }

    #[test]
    fn the_name_comes_before_what_a_tool_does_and_marks_are_not_needed() {
        let all = [
            tool("Yağmur suyu", "Çatının suyunu hesaplar", "drainage"),
            tool("Çatı kenarı", "Kenar çizer", "roof_edge"),
            tool("Çatı", "Çatı çizer", "roof"),
            tool("Işık", "Odayı aydınlatır", "light"),
        ];
        assert_eq!(find(&all, "cati"), [1, 2, 0]);
        assert_eq!(find(&all, "KENAR"), [1]);
        assert_eq!(find(&all, "isik"), [3]);
        assert_eq!(find(&all, "ışık oda"), [3]);
        assert!(find(&all, "  ").is_empty());
        assert!(find(&all, "kapı").is_empty());
    }
}
