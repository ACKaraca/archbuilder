//! Two pages of the window of the price library: what the unit prices are made of with what the
//! whole bill needs, and the interim payments with how far each work is done.

use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui};
use archbuilder_commands::payment::{ANALYZE, PAYMENT_DELETE, PAYMENT_SAVE, REPRICE};
use archbuilder_model::payment::{self, Deduction, Payment};
use archbuilder_model::price_analysis::{Analysis, MOST_PROFIT, Need, Part, PartKind, needs};
use archbuilder_model::work_item::{self, AMOUNT_RANGE, Line};
use serde_json::json;

use crate::performance_window::{Message, Say};
use crate::properties::kit;

const NO_BILL: Message = Message {
    message_id: "ab-prices-no-bill",
};
const PICK: Message = Message {
    message_id: "ab-analysis-pick",
};
const WORK_LINE: Message = Message {
    message_id: "ab-analysis-work-line",
};
const KIND: Message = Message {
    message_id: "ab-analysis-kind",
};
const CODE: Message = Message {
    message_id: "ab-prices-code",
};
const WORK: Message = Message {
    message_id: "ab-prices-work",
};
const UNIT: Message = Message {
    message_id: "ab-analysis-unit",
};
const AMOUNT: Message = Message {
    message_id: "ab-analysis-amount",
};
const PRICE: Message = Message {
    message_id: "ab-analysis-price",
};
const COST: Message = Message {
    message_id: "ab-analysis-cost",
};
const REMOVE: Message = Message {
    message_id: "ab-analysis-remove",
};
const PROFIT: Message = Message {
    message_id: "ab-analysis-profit",
};
const RESULT: Message = Message {
    message_id: "ab-analysis-result",
};
const DIFFERS: Message = Message {
    message_id: "ab-analysis-differs",
};
const SAVE: Message = Message {
    message_id: "ab-analysis-save",
};
const CLEAR: Message = Message {
    message_id: "ab-analysis-clear",
};
const ADD_LABOR: Message = Message {
    message_id: "ab-analysis-add-labor",
};
const ADD_MATERIAL: Message = Message {
    message_id: "ab-analysis-add-material",
};
const ADD_MACHINE: Message = Message {
    message_id: "ab-analysis-add-machine",
};
const NEEDS: Message = Message {
    message_id: "ab-analysis-needs",
};
const NEED_LINE: Message = Message {
    message_id: "ab-analysis-need-line",
};
const FROM_LIST: Message = Message {
    message_id: "ab-analysis-from-list",
};
const NEW_PRICE: Message = Message {
    message_id: "ab-analysis-new-price",
};
const SET_PRICE: Message = Message {
    message_id: "ab-analysis-set-price",
};
const PAYMENT_LINE: Message = Message {
    message_id: "ab-payment-line",
};
const NO_PAYMENT: Message = Message {
    message_id: "ab-payment-none",
};
const NEW: Message = Message {
    message_id: "ab-payment-new",
};
const DELETE: Message = Message {
    message_id: "ab-payment-delete",
};
const DATE: Message = Message {
    message_id: "ab-payment-date",
};
const BILL: Message = Message {
    message_id: "ab-payment-bill",
};
const BEFORE: Message = Message {
    message_id: "ab-payment-before",
};
const DONE: Message = Message {
    message_id: "ab-payment-done",
};
const NOW: Message = Message {
    message_id: "ab-payment-now",
};
const VAT: Message = Message {
    message_id: "ab-payment-vat",
};
const DEDUCTION: Message = Message {
    message_id: "ab-payment-deduction",
};
const ADD_DEDUCTION: Message = Message {
    message_id: "ab-payment-add-deduction",
};
const TOTAL: Message = Message {
    message_id: "ab-payment-total",
};
const DUE: Message = Message {
    message_id: "ab-payment-due",
};
const NOTE: Message = Message {
    message_id: "ab-payment-note",
};

/// The most works shown at once.
const SHOWN: usize = 300;

/// What the two pages show, with what is typed and not saved yet.
#[derive(Default)]
pub struct Pages {
    /// The state of the project they are made from.
    of: Option<Snapshot>,
    lines: Vec<Line>,
    needs: Vec<Need>,
    payments: Vec<Payment>,
    /// The work whose analysis is edited.
    item: Option<ObjectId>,
    draft: Analysis,
    /// The place of the thing in `needs` that gets another price.
    need: Option<usize>,
    price: f64,
    /// The place of the payment shown; the last when absent.
    place: Option<usize>,
    /// The payment as it is typed.
    typed: Payment,
}

impl Pages {
    /// Reads the project again when it is another than before; what was typed goes then.
    fn read(&mut self, snapshot: &Snapshot) {
        if self.of.as_ref().is_some_and(|of| of.ptr_eq(snapshot)) {
            return;
        }
        self.lines = work_item::lines(snapshot);
        self.needs = needs(&self.lines);
        let count = self.payments.len();
        self.payments = payment::all(snapshot);
        if self.payments.len() != count {
            self.place = None;
        }
        self.of = Some(snapshot.clone());
        self.need = None;
        self.choose(self.item);
        self.turn(self.place);
    }

    fn choose(&mut self, item: Option<ObjectId>) {
        let line = self.lines.iter().find(|l| Some(l.id) == item);
        self.item = line.map(|l| l.id);
        self.draft = line
            .and_then(|l| l.item.analysis.clone())
            .unwrap_or_default();
    }

    /// Shows the payment at `place`: every work of the bill has a line then.
    fn turn(&mut self, place: Option<usize>) {
        let last = self.payments.len().saturating_sub(1);
        self.place = place.map(|k| k.min(last));
        let shown = self.place.unwrap_or(last);
        self.typed = self.payments.get(shown).cloned().unwrap_or_default();
    }
}

type Out<'a, 'b> = (&'a Say<'b>, &'a mut Vec<Intent>);

fn money(value: &mut f64) -> egui::DragValue<'_> {
    egui::DragValue::new(value)
        .speed(1.0)
        .range(AMOUNT_RANGE.0..=AMOUNT_RANGE.1)
        .max_decimals(2)
}

fn quantity(value: &mut f64) -> egui::DragValue<'_> {
    egui::DragValue::new(value)
        .speed(0.1)
        .range(AMOUNT_RANGE.0..=AMOUNT_RANGE.1)
        .max_decimals(4)
}

/// The page of the analyses; `list` is the list of prices that is chosen in the window.
pub fn analysis(
    ui: &mut Ui,
    pages: &mut Pages,
    (snapshot, list): (&Snapshot, Option<&str>),
    language: &str,
    (say, started): Out<'_, '_>,
) {
    pages.read(snapshot);
    if pages.lines.is_empty() {
        kit::note(ui, &say.text(&NO_BILL));
        return;
    }
    let row = arc_ui::theme::tokens(ui).metrics.row_height;
    let mut chosen = None;
    egui::ScrollArea::vertical()
        .id_salt("ab-analysis-works")
        .max_height(row * 6.0)
        .show(ui, |ui| {
            for line in pages.lines.iter().take(SHOWN) {
                let label = format!("{}  {}", line.item.code, line.item.description);
                let price = say.number(line.item.price, 2);
                let shown = kit::Row {
                    label: &label,
                    selected: pages.item == Some(line.id),
                    icon: line.item.analysis.is_some().then_some("check"),
                    ..kit::Row::default()
                };
                let clicked = kit::row(ui, &shown, |ui| {
                    ui.label(format!("{price} / {}", line.item.unit));
                })
                .clicked();
                if clicked {
                    chosen = Some(line.id);
                }
            }
        });
    if let Some(id) = chosen {
        pages.choose(Some(id));
    }
    ui.separator();
    let line = pages.lines.iter().find(|l| Some(l.id) == pages.item);
    if let Some(line) = line {
        parts(ui, &mut pages.draft, line, language, (say, started));
    } else {
        kit::note(ui, &say.text(&PICK));
    }
    if pages.needs.is_empty() {
        return;
    }
    kit::section(ui, "ab-analysis-needs", &say.text(&NEEDS), |ui| {
        whole(ui, pages, list, language, (say, started));
    });
}

/// The parts of the price of one work, to be changed and saved.
#[allow(clippy::too_many_lines, reason = "one step after the other")]
fn parts(
    ui: &mut Ui,
    draft: &mut Analysis,
    line: &Line,
    language: &str,
    (say, started): Out<'_, '_>,
) {
    let unit = [
        ("code", line.item.code.clone()),
        ("unit", line.item.unit.clone()),
    ];
    kit::muted(ui, say.with(&WORK_LINE, &unit));
    let mut gone = None;
    if !draft.parts.is_empty() {
        egui::ScrollArea::horizontal()
            .id_salt("ab-analysis-parts")
            .show(ui, |ui| {
                egui::Grid::new("ab-analysis-grid").show(ui, |ui| {
                    for head in [&KIND, &CODE, &WORK, &UNIT, &AMOUNT, &PRICE, &COST] {
                        ui.strong(say.text(head));
                    }
                    ui.end_row();
                    for (k, part) in draft.parts.iter_mut().enumerate() {
                        ui.label(part.kind.label(language));
                        for (text, wide, most, name) in [
                            (&mut part.code, 80.0, 512, &CODE),
                            (&mut part.name, 180.0, 512, &WORK),
                            (&mut part.unit, 40.0, 32, &UNIT),
                        ] {
                            ui.add(
                                egui::TextEdit::singleline(text)
                                    .char_limit(most)
                                    // A grid gives a new column too little room by itself.
                                    .min_size(egui::vec2(wide, 0.0)),
                            )
                            .on_hover_text(say.text(name));
                        }
                        ui.add(quantity(&mut part.amount))
                            .on_hover_text(say.text(&AMOUNT));
                        ui.add(money(&mut part.price))
                            .on_hover_text(say.text(&PRICE));
                        ui.label(say.number(part.cost(), 2));
                        if kit::delete(ui, &say.text(&REMOVE), true).clicked() {
                            gone = Some(k);
                        }
                        ui.end_row();
                    }
                });
            });
    }
    if let Some(k) = gone {
        draft.parts.remove(k);
    }
    ui.horizontal_wrapped(|ui| {
        for (name, kind) in [
            (&ADD_LABOR, PartKind::Labor),
            (&ADD_MATERIAL, PartKind::Material),
            (&ADD_MACHINE, PartKind::Machine),
        ] {
            if ui.button(say.text(name)).clicked() {
                let unit = match (kind, language.starts_with("tr")) {
                    (PartKind::Material, _) => "",
                    (_, true) => "sa",
                    (_, false) => "h",
                };
                draft.parts.push(Part {
                    kind,
                    unit: unit.to_owned(),
                    amount: 1.0,
                    ..Part::default()
                });
            }
        }
    });
    kit::field(ui, &say.text(&PROFIT), |ui, label| {
        ui.add(
            egui::DragValue::new(&mut draft.profit)
                .range(0.0..=MOST_PROFIT)
                .max_decimals(2)
                .suffix(" %"),
        )
        .labelled_by(label);
    });
    let result = [
        ("direct", say.number(draft.direct(), 2)),
        ("price", say.number(draft.price(), 2)),
        ("unit", line.item.unit.clone()),
    ];
    if !draft.parts.is_empty() {
        ui.strong(say.with(&RESULT, &result));
    }
    let kept = line.item.analysis.as_ref();
    if kept.is_some_and(|a| (a.price() - line.item.price).abs() >= 0.005) {
        kit::note(ui, &say.text(&DIFFERS));
    }
    ui.horizontal(|ui| {
        let ready = !draft.parts.is_empty() && draft.sound();
        if kit::primary(ui, &say.text(&SAVE), ready).clicked() {
            started.push(
                Intent::new(ANALYZE)
                    .with("item", line.id.to_string())
                    .with("parts", json!(draft.parts))
                    .with("profit", draft.profit),
            );
        }
        if kept.is_some() && kit::danger(ui, &say.text(&CLEAR)).clicked() {
            started.push(
                Intent::new(ANALYZE)
                    .with("item", line.id.to_string())
                    .with("parts", json!([])),
            );
        }
    });
}

/// What the whole bill needs, with a new price for one thing in all analyses.
fn whole(
    ui: &mut Ui,
    pages: &mut Pages,
    list: Option<&str>,
    language: &str,
    (say, started): Out<'_, '_>,
) {
    for (k, need) in pages.needs.iter().enumerate().take(SHOWN) {
        let part = &need.part;
        let label = format!("{}: {}", part.kind.label(language), part.name);
        let numbers = [
            ("quantity", say.number(part.amount, 2)),
            ("unit", part.unit.clone()),
            ("cost", say.number(need.cost, 2)),
        ];
        let note = say.with(&NEED_LINE, &numbers);
        let row = kit::Row {
            label: &label,
            selected: pages.need == Some(k),
            ..kit::Row::default()
        };
        if kit::row(ui, &row, |ui| {
            ui.label(note);
        })
        .clicked()
        {
            pages.need = Some(k);
            pages.price = part.price;
        }
    }
    if let Some(need) = pages.need.and_then(|k| pages.needs.get(k)) {
        kit::field(ui, &say.text(&NEW_PRICE), |ui, label| {
            ui.add(money(&mut pages.price)).labelled_by(label);
            if ui.button(say.text(&SET_PRICE)).clicked() {
                let word = if need.part.code.is_empty() {
                    &need.part.name
                } else {
                    &need.part.code
                };
                started.push(
                    Intent::new(REPRICE)
                        .with("prices", json!([{"code": word, "price": pages.price}])),
                );
            }
        });
    }
    if let Some(list) = list {
        let label = say.with(&FROM_LIST, &[("name", list.to_owned())]);
        if ui.button(label).clicked() {
            started.push(Intent::new(REPRICE).with("list", list.to_owned()));
        }
    }
}

/// The page of the interim payments.
pub fn payments(ui: &mut Ui, pages: &mut Pages, snapshot: &Snapshot, (say, started): Out<'_, '_>) {
    pages.read(snapshot);
    if pages.lines.is_empty() {
        kit::note(ui, &say.text(&NO_BILL));
        return;
    }
    let last = pages.payments.len().saturating_sub(1);
    let shown = pages.place.unwrap_or(last);
    if pages.payments.is_empty() {
        kit::note(ui, &say.text(&NO_PAYMENT));
    }
    let mut to = None;
    for (k, payment) in pages.payments.iter().enumerate() {
        let sums = payment::sums(&pages.payments, k);
        let label = say.with(
            &PAYMENT_LINE,
            &[
                ("number", (k + 1).to_string()),
                ("date", payment.date.clone()),
                ("due", say.number(sums.due, 2)),
            ],
        );
        if ui.radio(shown == k, label).clicked() && shown != k {
            to = Some(k);
        }
    }
    if to.is_some() {
        pages.turn(to);
    }
    ui.horizontal(|ui| {
        if ui.button(say.text(&NEW)).clicked() {
            started.push(Intent::new(PAYMENT_SAVE));
        }
        if !pages.payments.is_empty() && kit::danger(ui, &say.text(&DELETE)).clicked() {
            started.push(Intent::new(PAYMENT_DELETE));
        }
    });
    if pages.payments.is_empty() {
        return;
    }
    let shown = pages.place.unwrap_or(last);
    ui.separator();
    works(ui, pages, shown, say);
    terms(ui, &mut pages.typed, say);
    outcome(ui, pages, shown, (say, started));
}

/// The works with how far they are done.
fn works(ui: &mut Ui, pages: &mut Pages, shown: usize, say: &Say<'_>) {
    let row = arc_ui::theme::tokens(ui).metrics.row_height;
    let earlier = shown
        .checked_sub(1)
        .and_then(|k| pages.payments.get(k))
        .map_or(&[][..], |p| &p.works);
    let typed = &mut pages.typed.works;
    // A work that is not begun has a line too, so that it can be.
    for line in pages.lines.iter().take(SHOWN) {
        if !typed.iter().any(|w| w.item == line.id) {
            typed.push(payment::Done {
                item: line.id,
                code: line.item.code.clone(),
                text: line.item.description.clone(),
                unit: line.item.unit.clone(),
                price: line.item.price,
                bill: line.quantity.unwrap_or(0.0),
                quantity: 0.0,
            });
        }
    }
    egui::ScrollArea::both()
        .id_salt("ab-payment-works")
        .max_height(row * 10.0)
        .show(ui, |ui| {
            egui::Grid::new("ab-payment-grid")
                .striped(true)
                .show(ui, |ui| {
                    for head in [&CODE, &WORK, &BILL, &BEFORE, &DONE] {
                        ui.strong(say.text(head));
                    }
                    ui.strong("%");
                    ui.strong(say.text(&NOW));
                    ui.end_row();
                    for work in typed {
                        let old = earlier.iter().find(|w| w.item == work.item);
                        ui.label(&work.code);
                        let short: String = work.text.chars().take(36).collect();
                        ui.label(short).on_hover_text(&work.text);
                        ui.label(format!("{} {}", say.number(work.bill, 2), work.unit));
                        ui.label(say.number(old.map_or(0.0, |o| o.quantity), 2));
                        ui.add(quantity(&mut work.quantity))
                            .on_hover_text(say.text(&DONE));
                        let mut share = if work.bill > 0.0 {
                            work.quantity / work.bill * 100.0
                        } else {
                            0.0
                        };
                        let part = egui::DragValue::new(&mut share)
                            .range(0.0..=1000.0)
                            .max_decimals(1);
                        if ui.add_enabled(work.bill > 0.0, part).changed() {
                            work.quantity = work.bill * share / 100.0;
                        }
                        let now = work.amount() - old.map_or(0.0, payment::Done::amount);
                        ui.label(say.number(now, 2));
                        ui.end_row();
                    }
                });
        });
}

/// The day, the tax and what is held back.
fn terms(ui: &mut Ui, typed: &mut Payment, say: &Say<'_>) {
    let percent = |value| {
        egui::DragValue::new(value)
            .range(0.0..=100.0)
            .max_decimals(3)
            .suffix(" %")
    };
    kit::field(ui, &say.text(&DATE), |ui, label| {
        ui.add(
            egui::TextEdit::singleline(&mut typed.date)
                .char_limit(32)
                .desired_width(100.0),
        )
        .labelled_by(label);
    });
    kit::field(ui, &say.text(&VAT), |ui, label| {
        ui.add(percent(&mut typed.vat)).labelled_by(label);
    });
    let mut gone = None;
    for (k, deduction) in typed.deductions.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut deduction.name)
                    .char_limit(256)
                    .desired_width(180.0),
            )
            .on_hover_text(say.text(&DEDUCTION));
            ui.add(percent(&mut deduction.percent))
                .on_hover_text(say.text(&DEDUCTION));
            if kit::delete(ui, &say.text(&REMOVE), true).clicked() {
                gone = Some(k);
            }
        });
    }
    if let Some(k) = gone {
        typed.deductions.remove(k);
    }
    if typed.deductions.len() < payment::MOST.1 && ui.button(say.text(&ADD_DEDUCTION)).clicked() {
        typed.deductions.push(Deduction {
            name: say.text(&DEDUCTION),
            percent: 0.0,
        });
    }
}

/// The sums of what is typed, and the button that keeps it.
fn outcome(ui: &mut Ui, pages: &Pages, shown: usize, (say, started): Out<'_, '_>) {
    let mut all = pages.payments.clone();
    let Some(slot) = all.get_mut(shown) else {
        return;
    };
    slot.clone_from(&pages.typed);
    slot.works.retain(|w| w.quantity > 0.0);
    let changed = pages.payments.get(shown) != all.get(shown);
    let sums = payment::sums(&all, shown);
    for (name, value) in [
        (&TOTAL, sums.total),
        (&BEFORE, sums.before),
        (&NOW, sums.now),
        (&VAT, sums.vat),
    ] {
        let text = say.number(value, 2);
        kit::field(ui, &say.text(name), |ui, _| ui.label(text));
    }
    for (d, held) in pages.typed.deductions.iter().zip(&sums.deducted) {
        let text = say.number(-held, 2);
        kit::field(ui, &d.name, |ui, _| ui.label(text));
    }
    let due = say.number(sums.due, 2);
    kit::field(ui, &say.text(&DUE), |ui, _| ui.strong(due));
    let ready = changed && payment::sound(&all);
    if kit::primary(ui, &say.text(&SAVE), ready).clicked() {
        let before = pages.payments.get(shown).map_or(&[][..], |p| &p.works);
        let works: Vec<_> = pages
            .typed
            .works
            .iter()
            .filter(|w| {
                let old = before.iter().find(|o| o.item == w.item);
                (old.map_or(0.0, |o| o.quantity) - w.quantity).abs() > 0.0
            })
            .map(|w| json!({"item": w.item.to_string(), "quantity": w.quantity}))
            .collect();
        started.push(
            Intent::new(PAYMENT_SAVE)
                .with("payment", shown + 1)
                .with("date", pages.typed.date.trim())
                .with("vat", pages.typed.vat)
                .with("deductions", json!(pages.typed.deductions))
                .with("works", json!(works)),
        );
    }
    kit::note(ui, &say.text(&NOTE));
}
