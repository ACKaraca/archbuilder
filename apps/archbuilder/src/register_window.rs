//! The measurement book in the window of the price library: how the quantity of a work comes out of
//! the elements. A click on an entry selects its elements.

use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui};
use archbuilder_io::register_book::REGISTER_EXPORT;
use archbuilder_model::register::{self, Entry, Kind, Page};

use crate::interaction::select_intent;
use crate::performance_window::{Message, Say};
use crate::properties::kit;

const NO_BILL: Message = Message {
    message_id: "ab-prices-no-bill",
};
const PICK: Message = Message {
    message_id: "ab-register-pick",
};
const QUANTITY: Message = Message {
    message_id: "ab-register-quantity",
};
const TYPED: Message = Message {
    message_id: "ab-register-typed",
};
const NOTHING: Message = Message {
    message_id: "ab-register-nothing",
};
const OPENING: Message = Message {
    message_id: "ab-register-opening",
};
const SHAPE: Message = Message {
    message_id: "ab-register-shape",
};
const TOTAL: Message = Message {
    message_id: "ab-register-total",
};
const SAVE: Message = Message {
    message_id: "ab-register-save",
};

/// The most works shown at once.
const SHOWN: usize = 300;

/// The book as it was read last.
#[derive(Default)]
pub struct Register {
    of: Option<Snapshot>,
    pages: Vec<Page>,
    /// The work whose entries are shown.
    item: Option<ObjectId>,
}

/// The page of the book.
pub fn show(
    ui: &mut Ui,
    book: &mut Register,
    snapshot: &Snapshot,
    (say, started): (&Say<'_>, &mut Vec<Intent>),
) {
    if book.of.as_ref().is_none_or(|of| !of.ptr_eq(snapshot)) {
        book.pages = register::pages(snapshot);
        book.of = Some(snapshot.clone());
    }
    if book.pages.is_empty() {
        kit::note(ui, &say.text(&NO_BILL));
        return;
    }
    let row = arc_ui::theme::tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("ab-register-works")
        .max_height(row * 6.0)
        .show(ui, |ui| {
            for page in book.pages.iter().take(SHOWN) {
                let item = &page.line.item;
                let label = format!("{}  {}", item.code, item.description);
                let quantity = page.line.quantity.map_or_else(String::new, |q| {
                    let numbers = [("quantity", say.number(q, 2)), ("unit", item.unit.clone())];
                    say.with(&QUANTITY, &numbers)
                });
                let shown = kit::Row {
                    label: label.trim(),
                    selected: book.item == Some(page.line.id),
                    ..kit::Row::default()
                };
                if kit::row(ui, &shown, |ui| {
                    ui.label(quantity);
                })
                .clicked()
                {
                    book.item = Some(page.line.id);
                }
            }
        });
    ui.separator();
    match book.pages.iter().find(|p| Some(p.line.id) == book.item) {
        Some(page) => entries(ui, page, (say, started)),
        None => drop(kit::note(ui, &say.text(&PICK))),
    }
    if ui.button(say.text(&SAVE)).clicked() {
        started.push(Intent::new(REGISTER_EXPORT));
    }
}

/// `2 × 4,00 × 2,80`, or nothing for one measured on its solid.
fn worked(entry: &Entry, say: &Say<'_>) -> String {
    let count = (entry.count > 1.0).then(|| say.number(entry.count, 0));
    let sizes = entry.sizes.iter().map(|s| say.number(*s, 2));
    count
        .into_iter()
        .chain(sizes)
        .collect::<Vec<_>>()
        .join(" × ")
}

fn entries(ui: &mut Ui, page: &Page, (say, started): (&Say<'_>, &mut Vec<Intent>)) {
    let item = &page.line.item;
    if page.entries.is_empty() {
        let message = if item.quantity.is_some() {
            &TYPED
        } else {
            &NOTHING
        };
        kit::note(ui, &say.text(message));
        return;
    }
    let row = arc_ui::theme::tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("ab-register-entries")
        .max_height(row * 10.0)
        .show_rows(ui, row, page.entries.len(), |ui, rows| {
            for entry in page.entries.get(rows).unwrap_or_default() {
                let label = match entry.kind {
                    Kind::Element if entry.storey.is_empty() => entry.name.clone(),
                    Kind::Element => format!("{} – {}", entry.storey, entry.name),
                    Kind::Opening => say.text(&OPENING),
                    Kind::Shape => say.text(&SHAPE),
                };
                let shown = kit::Row {
                    label: &label,
                    depth: u8::from(entry.kind != Kind::Element),
                    ..kit::Row::default()
                };
                let (worked, amount) = (worked(entry, say), say.number(entry.amount, 2));
                let line = if worked.is_empty() {
                    amount
                } else {
                    format!("{worked} = {amount}")
                };
                if kit::row(ui, &shown, |ui| {
                    ui.label(line);
                })
                .clicked()
                {
                    started.push(select_intent(&entry.elements, "replace"));
                }
            }
        });
    let numbers = [
        ("sum", say.number(page.sum(), 2)),
        ("factor", say.number(item.factor, 2)),
        (
            "quantity",
            say.number(page.line.quantity.unwrap_or_default(), 2),
        ),
        ("unit", item.unit.clone()),
    ];
    ui.strong(say.with(&TOTAL, &numbers));
}
