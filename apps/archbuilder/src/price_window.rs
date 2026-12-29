//! The window of the price library: the lists of prices read from files and the bills kept, with
//! their works to add to the bill, and the bill set beside any of them.

use std::cell::RefCell;
use std::collections::BTreeSet;

use arc_app::shell::{Action, PanelContext};
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::price_list::{
    BILL_KEEP, PRICE_LIST_DELETE, PRICE_LIST_TAKE, PRICE_LIST_USE,
};
use archbuilder_io::price_list::PRICE_LIST_IMPORT;
use archbuilder_model::names::fold;
use archbuilder_model::price_list::{self, Compared, PriceList};
use archbuilder_model::units;

use crate::payment_window::{self, Pages};
use crate::performance_window::{Message, Say};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-prices-title",
};
const PRICES: Message = Message {
    message_id: "ab-prices-tab",
};
const COMPARE: Message = Message {
    message_id: "ab-prices-compare",
};
const ANALYSIS: Message = Message {
    message_id: "ab-analysis-tab",
};
const REGISTER: Message = Message {
    message_id: "ab-register-tab",
};
const PAYMENTS: Message = Message {
    message_id: "ab-payment-tab",
};
const NONE: Message = Message {
    message_id: "ab-prices-none",
};
const IMPORT: Message = Message {
    message_id: "ab-prices-import",
};
const KEEP: Message = Message {
    message_id: "ab-prices-keep",
};
const USE: Message = Message {
    message_id: "ab-prices-use",
};
const DELETE: Message = Message {
    message_id: "ab-prices-delete",
};
const LIST_ROW: Message = Message {
    message_id: "ab-prices-list-row",
};
const NAME: Message = Message {
    message_id: "ab-prices-name",
};
const FIND: Message = Message {
    message_id: "ab-prices-find",
};
const TAKE: Message = Message {
    message_id: "ab-prices-take",
};
const MORE: Message = Message {
    message_id: "ab-prices-more",
};
const CODE: Message = Message {
    message_id: "ab-prices-code",
};
const WORK: Message = Message {
    message_id: "ab-prices-work",
};
const QUANTITY: Message = Message {
    message_id: "ab-prices-quantity",
};
const NOW: Message = Message {
    message_id: "ab-prices-now",
};
const TOTAL: Message = Message {
    message_id: "ab-prices-total",
};
const MISSING: Message = Message {
    message_id: "ab-prices-missing",
};
const NO_BILL: Message = Message {
    message_id: "ab-prices-no-bill",
};
const COPY: Message = Message {
    message_id: "ab-prices-copy",
};
const NOTE: Message = Message {
    message_id: "ab-prices-note",
};

/// The most works shown at once.
const SHOWN: usize = 100;
/// The most lists set beside the bill at once.
const BESIDE: usize = 5;

/// What the window shows, read from one state of the project.
struct Read {
    of: Snapshot,
    lists: Vec<PriceList>,
    /// The comparison with the lists whose places these are.
    compared: Option<(Vec<usize>, Vec<Compared>)>,
}

/// What the window shows.
#[derive(Clone, Copy, PartialEq, Default)]
enum Page {
    #[default]
    Prices,
    Compared,
    Analysis,
    Register,
    Payments,
}

#[derive(Default)]
struct Window {
    open: bool,
    page: Page,
    pages: Pages,
    register: crate::register_window::Register,
    /// The place of the list whose works are shown.
    list: usize,
    /// The names of the lists that are left out of the comparison.
    hidden: BTreeSet<String>,
    name: String,
    find: String,
    chosen: BTreeSet<String>,
    read: Option<Read>,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window::default());
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| {
        w.open = !w.open;
        w.read = None;
    });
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
            w.read = None;
            return;
        };
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        if w.read.as_ref().is_none_or(|r| !r.of.ptr_eq(&snapshot)) {
            w.read = Some(Read {
                lists: price_list::all(&snapshot),
                of: snapshot,
                compared: None,
            });
        }
        let Some(mut read) = w.read.take() else {
            return;
        };
        let (mut started, mut stays) = (Vec::new(), true);
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-prices"))
            .open(&mut stays)
            .collapsible(true)
            .default_width(row * 24.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                ui.horizontal(|ui| {
                    for (page, name) in [
                        (Page::Prices, &PRICES),
                        (Page::Compared, &COMPARE),
                        (Page::Analysis, &ANALYSIS),
                        (Page::Register, &REGISTER),
                        (Page::Payments, &PAYMENTS),
                    ] {
                        ui.selectable_value(&mut w.page, page, say.text(name));
                    }
                });
                let out = (&say, &mut started);
                match w.page {
                    Page::Prices => library(ui, w, &read, out),
                    Page::Compared => comparison(ui, w, &mut read, &say),
                    Page::Analysis => {
                        let list = read.lists.get(w.list).map(|l| l.name.as_str());
                        let of = (&read.of, list);
                        payment_window::analysis(ui, &mut w.pages, of, cx.language, out);
                    }
                    Page::Register => {
                        crate::register_window::show(ui, &mut w.register, &read.of, out);
                    }
                    Page::Payments => {
                        payment_window::payments(ui, &mut w.pages, &read.of, out);
                    }
                }
            });
        w.open = stays;
        w.read = stays.then_some(read);
        cx.actions.extend(started.into_iter().map(Action::Start));
    });
}

fn library(ui: &mut Ui, w: &mut Window, read: &Read, (say, started): (&Say<'_>, &mut Vec<Intent>)) {
    if read.lists.is_empty() {
        kit::note(ui, &say.text(&NONE));
    }
    w.list = w.list.min(read.lists.len().saturating_sub(1));
    for (k, list) in read.lists.iter().enumerate() {
        let label = say.with(
            &LIST_ROW,
            &[
                ("name", list.name.clone()),
                ("date", list.date.clone()),
                ("count", list.prices.len().to_string()),
            ],
        );
        if ui.radio(w.list == k, label).clicked() && w.list != k {
            w.list = k;
            w.chosen.clear();
        }
    }
    let list = read.lists.get(w.list);
    ui.horizontal(|ui| {
        if ui.button(say.text(&IMPORT)).clicked() {
            started.push(Intent::new(PRICE_LIST_IMPORT));
        }
        if let Some(list) = list {
            if ui.button(say.text(&USE)).clicked() {
                started.push(Intent::new(PRICE_LIST_USE).with("list", list.name.clone()));
            }
            if kit::danger(ui, &say.text(&DELETE)).clicked() {
                started.push(Intent::new(PRICE_LIST_DELETE).with("list", list.name.clone()));
            }
        }
    });
    ui.horizontal(|ui| {
        let label = ui.label(say.text(&NAME));
        ui.add(
            egui::TextEdit::singleline(&mut w.name)
                .char_limit(200)
                .desired_width(160.0),
        )
        .labelled_by(label.id);
        if ui.button(say.text(&KEEP)).clicked() {
            started.push(Intent::new(BILL_KEEP).with("name", w.name.trim()));
            w.name.clear();
        }
    });
    if let Some(list) = list {
        works(ui, w, list, (say, started));
    }
}

/// The works of `list` that the search finds, to be added to the bill.
fn works(
    ui: &mut Ui,
    w: &mut Window,
    list: &PriceList,
    (say, started): (&Say<'_>, &mut Vec<Intent>),
) {
    ui.separator();
    ui.horizontal(|ui| {
        let label = ui.label(say.text(&FIND));
        ui.add(egui::TextEdit::singleline(&mut w.find).desired_width(240.0))
            .labelled_by(label.id);
    });
    let wanted = fold(&w.find);
    let words: Vec<&str> = wanted.split_whitespace().collect();
    let found: Vec<_> = list
        .prices
        .iter()
        .filter(|p| {
            words.is_empty() || {
                let text = fold(&format!("{} {}", p.code, p.text));
                words.iter().all(|word| text.contains(word))
            }
        })
        .collect();
    let row = arc_ui::theme::tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("ab-prices-works")
        .max_height(row * 10.0)
        .show(ui, |ui| {
            for price in found.iter().take(SHOWN) {
                let label = format!("{}  {}", price.code, price.text);
                let amount = format!("{} / {}", say.number(price.price, 2), price.unit);
                let line = kit::Row {
                    label: &label,
                    selected: w.chosen.contains(&price.code),
                    ..kit::Row::default()
                };
                let clicked = kit::row(ui, &line, |ui| {
                    ui.label(amount);
                })
                .on_hover_text(&price.text)
                .clicked();
                if clicked && !w.chosen.remove(&price.code) {
                    w.chosen.insert(price.code.clone());
                }
            }
        });
    if found.len() > SHOWN {
        let more = (found.len() - SHOWN).to_string();
        kit::note(ui, &say.with(&MORE, &[("count", more)]));
    }
    if kit::primary(ui, &say.text(&TAKE), !w.chosen.is_empty()).clicked() {
        let codes: Vec<String> = std::mem::take(&mut w.chosen).into_iter().collect();
        started.push(
            Intent::new(PRICE_LIST_TAKE)
                .with("list", list.name.clone())
                .with("codes", serde_json::json!(codes)),
        );
    }
}

fn comparison(ui: &mut Ui, w: &mut Window, read: &mut Read, say: &Say<'_>) {
    for list in &read.lists {
        let mut shown = !w.hidden.contains(&list.name);
        if ui.checkbox(&mut shown, &list.name).changed() {
            if shown {
                w.hidden.remove(&list.name);
            } else {
                w.hidden.insert(list.name.clone());
            }
        }
    }
    let places: Vec<usize> = (0..read.lists.len())
        .filter(|k| {
            !read
                .lists
                .get(*k)
                .is_some_and(|l| w.hidden.contains(&l.name))
        })
        .take(BESIDE)
        .collect();
    let chosen: Vec<&PriceList> = places.iter().filter_map(|k| read.lists.get(*k)).collect();
    if read.compared.as_ref().is_none_or(|(of, _)| *of != places) {
        read.compared = Some((places, price_list::compare(&read.of, &chosen)));
    }
    let Some((_, lines)) = &read.compared else {
        return;
    };
    if lines.is_empty() {
        kit::note(ui, &say.text(&NO_BILL));
        return;
    }
    table(ui, lines, &chosen, say);
    if ui.button(say.text(&COPY)).clicked() {
        ui.ctx().copy_text(copied(lines, &chosen, say));
    }
    kit::note(ui, &say.text(&NOTE));
}

/// An amount with how much it is over or under that of the bill.
fn beside(amount: Option<f64>, now: Option<f64>, say: &Say<'_>) -> String {
    let Some(amount) = amount else {
        return "–".to_owned();
    };
    let text = say.number(amount, 2);
    match now {
        Some(now) if now > 0.0 && (amount - now).abs() >= 0.005 => {
            let part = (amount - now) / now * 100.0;
            let sign = if part > 0.0 { "+" } else { "−" };
            format!("{text} ({sign}{} %)", say.number(part.abs(), 1))
        }
        _ => text,
    }
}

fn table(ui: &mut Ui, lines: &[Compared], lists: &[&PriceList], say: &Say<'_>) {
    let row = arc_ui::theme::tokens(ui).metrics.row_height;
    let (now, sums) = price_list::sums(lines, lists.len());
    egui::ScrollArea::both()
        .id_salt("ab-prices-compared")
        .max_height(row * 14.0)
        .show(ui, |ui| {
            egui::Grid::new("ab-prices-grid")
                .striped(true)
                .show(ui, |ui| {
                    for head in [&CODE, &WORK, &QUANTITY, &NOW] {
                        ui.strong(say.text(head));
                    }
                    for list in lists {
                        ui.strong(&list.name);
                    }
                    ui.end_row();
                    for line in lines {
                        ui.label(&line.code);
                        let short: String = line.text.chars().take(40).collect();
                        ui.label(short).on_hover_text(&line.text);
                        let quantity = line.now.map_or(0.0, |n| n.0);
                        ui.label(format!("{} {}", say.number(quantity, 2), line.unit));
                        ui.label(beside(line.now.map(|n| n.1), None, say));
                        for cell in &line.lists {
                            let label =
                                ui.label(beside(cell.map(|c| c.1), line.now.map(|n| n.1), say));
                            // A kept bill has quantities of its own.
                            if let Some((q, _)) = cell.filter(|c| (c.0 - quantity).abs() > 1.0e-6) {
                                label.on_hover_text(format!("{} {}", say.number(q, 2), line.unit));
                            }
                        }
                        ui.end_row();
                    }
                    ui.strong(say.text(&TOTAL));
                    ui.label("");
                    ui.label("");
                    ui.strong(say.number(now, 2));
                    for (sum, missing) in &sums {
                        ui.vertical(|ui| {
                            ui.strong(beside(Some(*sum), Some(now), say));
                            if *missing > 0 {
                                ui.weak(say.with(&MISSING, &[("count", missing.to_string())]));
                            }
                        });
                    }
                    ui.end_row();
                });
        });
}

/// The comparison as a table for a spreadsheet: quantity and amount of the bill and each list.
fn copied(lines: &[Compared], lists: &[&PriceList], say: &Say<'_>) -> String {
    let clean = |t: &str| t.replace(['\t', '\n', '\r'], " ");
    let pair = |at: Option<(f64, f64)>| {
        at.map_or_else(
            || "\t".to_owned(),
            |(q, a)| format!("{}\t{}", say.number(q, 3), say.number(a, 2)),
        )
    };
    let mut head = vec![say.text(&CODE), say.text(&WORK), say.text(&QUANTITY)];
    head.push(say.text(&NOW));
    for list in lists {
        head.extend([say.text(&QUANTITY), clean(&list.name)]);
    }
    let mut out = vec![head.join("\t")];
    for line in lines {
        let mut cells = vec![clean(&line.code), clean(&line.text), pair(line.now)];
        cells.extend(line.lists.iter().map(|c| pair(*c)));
        out.push(cells.join("\t"));
    }
    out.join("\n")
}
