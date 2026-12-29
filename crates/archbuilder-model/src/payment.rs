//! Interim payments: how much of each work of the bill is done at a day, what that is worth, what
//! was paid before and what is due now. A payment keeps the works with the prices they had, so
//! that it stays as it was signed when the bill changes later. Only its quantities are kept; the
//! sums are worked out.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_doc::Snapshot;
use serde::{Deserialize, Serialize};

use crate::defaults::turkish;
use crate::figures::{Drawn, width};
use crate::price_analysis::cents;
use crate::schedule::Cell;
use crate::spatial;
use crate::types::{self, project};
use crate::work_item::{AMOUNT_RANGE, MAX_ITEMS};

/// The longest text of all payments.
pub const MAX_BYTES: u64 = 8 * 1024 * 1024;
/// The most payments of a project and the most deductions of one.
pub const MOST: (usize, usize) = (200, 12);
/// The longest text in a payment, in characters.
const LONGEST: usize = 2048;

/// A work as far as it is done.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Done {
    /// The work item.
    #[serde(rename = "i")]
    pub item: ObjectId,
    /// Its code.
    #[serde(rename = "c")]
    pub code: String,
    /// What is done.
    #[serde(rename = "t", default)]
    pub text: String,
    /// The unit it is paid by.
    #[serde(rename = "u", default)]
    pub unit: String,
    /// The price of one unit.
    #[serde(rename = "p")]
    pub price: f64,
    /// The quantity of the bill on that day.
    #[serde(rename = "b")]
    pub bill: f64,
    /// What is done of it since the beginning.
    #[serde(rename = "q")]
    pub quantity: f64,
}

impl Done {
    /// What the part done is worth, to the cent.
    #[must_use]
    pub fn amount(&self) -> f64 {
        cents(self.quantity * self.price)
    }
}

/// Something held back from a payment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deduction {
    /// What it is.
    pub name: String,
    /// How much of the amount of this payment, in percent.
    pub percent: f64,
}

/// An interim payment. Its number is its place in the list.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Payment {
    /// The day up to which work is counted, as year-month-day.
    pub date: String,
    /// The works.
    pub works: Vec<Done>,
    /// The value added tax, in percent.
    pub vat: f64,
    /// What is held back.
    pub deductions: Vec<Deduction>,
}

/// The payments of the project from the first on.
#[must_use]
pub fn all(snapshot: &Snapshot) -> Vec<Payment> {
    spatial::project(snapshot)
        .and_then(|p| {
            let text = types::text(&p.values, project::PAYMENTS)?.to_owned();
            serde_json::from_str::<Vec<Payment>>(&text).ok()
        })
        .unwrap_or_default()
}

/// Whether the project can keep `payments`.
#[must_use]
pub fn sound(payments: &[Payment]) -> bool {
    let text = |t: &str| t.chars().count() <= LONGEST && !t.contains(char::is_control);
    let amount = |v: f64| (AMOUNT_RANGE.0..=AMOUNT_RANGE.1).contains(&v);
    let percent = |v: f64| (0.0..=100.0).contains(&v);
    payments.len() <= MOST.0
        && payments.iter().all(|p| {
            text(&p.date)
                && percent(p.vat)
                && p.works.len() <= MAX_ITEMS
                && p.deductions.len() <= MOST.1
                && p.deductions
                    .iter()
                    .all(|d| !d.name.trim().is_empty() && text(&d.name) && percent(d.percent))
                && p.works.iter().all(|w| {
                    text(&w.code)
                        && text(&w.text)
                        && text(&w.unit)
                        && [w.price, w.bill, w.quantity].into_iter().all(amount)
                })
        })
}

/// A line of a payment with what was done before.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The work.
    pub done: Done,
    /// The quantity of the payment before.
    pub before: f64,
    /// What was paid for before.
    pub paid: f64,
}

impl Row {
    /// What this payment is for, which is negative when less is counted than before.
    #[must_use]
    pub fn now(&self) -> f64 {
        cents(self.done.amount() - self.paid)
    }
}

/// The sums of a payment.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sums {
    /// All that is done so far.
    pub total: f64,
    /// What the payment before counted.
    pub before: f64,
    /// What is counted now.
    pub now: f64,
    /// What each deduction holds back.
    pub deducted: Vec<f64>,
    /// The value added tax of what is counted now.
    pub vat: f64,
    /// What is to be paid.
    pub due: f64,
}

/// The lines of the payment at `place` of `payments`. A work the payment before has and this one
/// has not stands with nothing done.
#[must_use]
pub fn rows(payments: &[Payment], place: usize) -> Vec<Row> {
    let Some(payment) = payments.get(place) else {
        return Vec::new();
    };
    let last = place.checked_sub(1).and_then(|k| payments.get(k));
    let mut earlier: BTreeMap<ObjectId, &Done> = last
        .into_iter()
        .flat_map(|p| &p.works)
        .map(|w| (w.item, w))
        .collect();
    let mut out: Vec<Row> = payment
        .works
        .iter()
        .map(|w| {
            let old = earlier.remove(&w.item);
            Row {
                done: w.clone(),
                before: old.map_or(0.0, |o| o.quantity),
                paid: old.map_or(0.0, Done::amount),
            }
        })
        .collect();
    out.extend(earlier.into_values().map(|old| Row {
        done: Done {
            quantity: 0.0,
            ..old.clone()
        },
        before: old.quantity,
        paid: old.amount(),
    }));
    out
}

/// The sums of the payment at `place` of `payments`.
#[must_use]
pub fn sums(payments: &[Payment], place: usize) -> Sums {
    let lines = rows(payments, place);
    let Some(payment) = payments.get(place) else {
        return Sums::default();
    };
    let total = cents(lines.iter().map(|r| r.done.amount()).sum());
    let before = cents(lines.iter().map(|r| r.paid).sum());
    let now = cents(total - before);
    let part = |percent: f64| cents(now * percent / 100.0);
    let deducted: Vec<f64> = payment.deductions.iter().map(|d| part(d.percent)).collect();
    let vat = part(payment.vat);
    Sums {
        due: cents(now + vat - deducted.iter().sum::<f64>()),
        total,
        before,
        now,
        deducted,
        vat,
    }
}

/// The rows of all payments for a schedule, which a filter by number makes one of.
pub(crate) fn cells(snapshot: &Snapshot) -> Vec<(BTreeMap<&'static str, Cell>, Vec<ObjectId>)> {
    let payments = all(snapshot);
    let text = |t: &str| {
        if t.is_empty() {
            Cell::Empty
        } else {
            Cell::Text(t.to_owned())
        }
    };
    let mut out = Vec::new();
    for (place, number) in (0..payments.len()).zip(1_u32..) {
        let date = payments.get(place).map_or("", |p| p.date.as_str());
        for row in rows(&payments, place) {
            let w = &row.done;
            let share = (w.bill > 0.0).then(|| w.quantity / w.bill * 100.0);
            let cells = BTreeMap::from([
                ("payment", Cell::Number(f64::from(number))),
                ("date", text(date)),
                ("code", text(&w.code)),
                ("description", text(&w.text)),
                ("unit", text(&w.unit)),
                ("unit_price", Cell::Number(w.price)),
                ("quantity", Cell::Number(w.bill)),
                ("done_before", Cell::Number(row.before)),
                ("done_now", Cell::Number(w.quantity - row.before)),
                ("done", Cell::Number(w.quantity)),
                ("done_share", share.map_or(Cell::Empty, Cell::Number)),
                ("amount_now", Cell::Number(row.now())),
                ("amount", Cell::Number(w.amount())),
            ]);
            out.push((cells, vec![w.item]));
        }
    }
    out
}

/// The certificate of the last payment as a table on a sheet, as wide as [`width`] says.
#[must_use]
pub fn table(snapshot: &Snapshot, size: f64, language: &str) -> Drawn {
    let turkish = turkish(language);
    let t = |en: &'static str, tr: &'static str| if turkish { tr } else { en };
    let mut out = Drawn {
        width: width(size),
        ..Drawn::default()
    };
    let payments = all(snapshot);
    let Some(place) = payments.len().checked_sub(1) else {
        return out;
    };
    let Some(payment) = payments.get(place) else {
        return out;
    };
    let s = sums(&payments, place);
    let number = |v: f64| {
        let text = format!("{v:.2}");
        if turkish {
            text.replace('.', ",")
        } else {
            text
        }
    };
    let row = |name: &str, part: String, v: f64| [name.to_owned(), String::new(), part, number(v)];
    let percent = |v: f64| format!("% {}", number(v));
    let mut lines = vec![
        row(
            t("Work done so far", "Yapılan işler toplamı"),
            String::new(),
            s.total,
        ),
        row(
            t("Counted before", "Önceki hakedişler"),
            String::new(),
            s.before,
        ),
        row(t("This payment", "Bu hakediş"), String::new(), s.now),
        row(t("Value added tax", "KDV"), percent(payment.vat), s.vat),
    ];
    for (d, v) in payment.deductions.iter().zip(&s.deducted) {
        lines.push(row(&d.name, percent(d.percent), -v));
    }
    lines.push(row(t("To be paid", "Ödenecek"), String::new(), s.due));
    let title = format!(
        "{} {}  {}",
        t("Interim payment", "Hakediş"),
        place + 1,
        payment.date
    );
    out.part(title.trim(), [""; 4], &lines);
    out.close();
    out
}
