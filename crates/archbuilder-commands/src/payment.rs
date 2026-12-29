//! What a unit price is made of and the interim payments: `archbuilder.work_item.analyze` keeps
//! the analysis of a price ([`archbuilder_model::price_analysis`]) and
//! `archbuilder.price_analysis.reprice` changes the price of a thing in all of them;
//! `archbuilder.payment.save` and `archbuilder.payment.delete` keep the payments
//! ([`archbuilder_model::payment`]).

use std::collections::BTreeMap;

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::{FieldPath, Value};
use archbuilder_model::names::{fold, same};
use archbuilder_model::payment::{self, Deduction, Done, Payment};
use archbuilder_model::price_analysis::{Analysis, Part, PartKind, USUAL_PROFIT};
use archbuilder_model::price_list;
use archbuilder_model::spatial;
use archbuilder_model::types::WORK_ITEM;
use archbuilder_model::work_item::{self, Line, WorkItem};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::run::project;
use crate::structure::{ensure_valid, expect};
use crate::work_item::store;

/// The identifier of the command that keeps the analysis of a price.
pub const ANALYZE: &str = "archbuilder.work_item.analyze";
/// The identifier of the command that changes prices in all analyses.
pub const REPRICE: &str = "archbuilder.price_analysis.reprice";
/// The identifier of the command that makes or changes a payment.
pub const PAYMENT_SAVE: &str = "archbuilder.payment.save";
/// The identifier of the command that deletes the last payment.
pub const PAYMENT_DELETE: &str = "archbuilder.payment.delete";

/// What a part of an analysis is.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PartKindParam {
    /// Hours of work.
    Labor,
    /// Something built in or used up.
    Material,
    /// Hours of a machine.
    Machine,
}

/// What one unit of the work takes of one thing.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PartParam {
    /// What it is.
    pub kind: PartKindParam,
    /// Its code in the list of prices.
    #[serde(default)]
    #[schemars(length(max = 512))]
    pub code: String,
    /// Its name.
    #[schemars(length(min = 1, max = 512))]
    pub name: String,
    /// The unit it is counted by.
    #[serde(default)]
    #[schemars(length(max = 32))]
    pub unit: String,
    /// How much of it one unit of the work takes.
    pub amount: f64,
    /// The price of one unit of it.
    pub price: f64,
}

/// Parameters of `archbuilder.work_item.analyze`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Analyze {
    /// The work item.
    pub item: IdParam,
    /// All parts of its price; none takes the analysis away and leaves the price.
    #[schemars(length(max = 200))]
    pub parts: Vec<PartParam>,
    /// What is added for overhead and profit, in percent; as it is when absent, 25 at first.
    #[serde(default)]
    #[schemars(range(min = 0.0, max = 200.0))]
    pub profit: Option<f64>,
}

/// What `archbuilder.work_item.analyze` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Analyzed {
    /// The price of one unit of the work.
    pub price: f64,
}

/// The new price of a thing.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewPrice {
    /// Its code, or its name when it has no code.
    #[schemars(length(min = 1, max = 512))]
    pub code: String,
    /// The price of one unit.
    pub price: f64,
}

/// Parameters of `archbuilder.price_analysis.reprice`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Reprice {
    /// The new prices.
    #[serde(default)]
    #[schemars(length(max = 5000))]
    pub prices: Vec<NewPrice>,
    /// A list of the price library whose prices are taken for the codes it has.
    #[serde(default)]
    pub list: Option<String>,
}

/// What `archbuilder.price_analysis.reprice` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Repriced {
    /// How many analyses have another price in them now.
    pub changed: usize,
}

/// How far a work is done.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkDone {
    /// The work item.
    pub item: IdParam,
    /// What is done since the beginning, in the unit of the work.
    #[serde(default)]
    pub quantity: Option<f64>,
    /// The same as a part of the quantity in the bill, in percent.
    #[serde(default)]
    #[schemars(range(min = 0.0, max = 1000.0))]
    pub percent: Option<f64>,
}

/// Something held back from a payment.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeductionParam {
    /// What it is.
    #[schemars(length(min = 1, max = 256))]
    pub name: String,
    /// How much of the amount of the payment, in percent.
    #[schemars(range(min = 0.0, max = 100.0))]
    pub percent: f64,
}

/// Parameters of `archbuilder.payment.save`; what is not given stays.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SavePayment {
    /// The number of the payment to change; a new one, which starts from the last, when absent.
    #[serde(default)]
    #[schemars(range(min = 1, max = 200))]
    pub payment: Option<u32>,
    /// The day up to which work is counted, as year-month-day; today for a new one.
    #[serde(default)]
    #[schemars(length(max = 32))]
    pub date: Option<String>,
    /// How far every work of the bill is done, in percent; before `works`.
    #[serde(default)]
    #[schemars(range(min = 0.0, max = 100.0))]
    pub percent: Option<f64>,
    /// How far single works are done.
    #[serde(default)]
    #[schemars(length(max = 5000))]
    pub works: Vec<WorkDone>,
    /// The value added tax, in percent.
    #[serde(default)]
    #[schemars(range(min = 0.0, max = 100.0))]
    pub vat: Option<f64>,
    /// All that is held back.
    #[serde(default)]
    #[schemars(length(max = 12))]
    pub deductions: Option<Vec<DeductionParam>>,
}

/// Parameters of `archbuilder.payment.delete`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeletePayment {}

/// The sums of a payment.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PaymentSums {
    /// Its number; zero when no payment is left.
    pub payment: usize,
    /// All that is done so far.
    pub total: f64,
    /// What was counted before.
    pub before: f64,
    /// What is counted now.
    pub now: f64,
    /// The value added tax.
    pub vat: f64,
    /// What is to be paid.
    pub due: f64,
}

fn invalid() -> Error {
    Error::new(codes::VALUE_INVALID)
}

fn analyze(ctx: &mut Context<'_>, p: Analyze) -> Result<Analyzed> {
    let IdParam(id) = p.item;
    let mut item = WorkItem::from_values(&expect(ctx.snapshot(), id, WORK_ITEM)?.values);
    if p.parts.is_empty() {
        item.analysis = None;
    } else {
        let kept = item.analysis.as_ref().map_or(USUAL_PROFIT, |a| a.profit);
        let analysis = Analysis {
            parts: p.parts.into_iter().map(part).collect(),
            profit: p.profit.unwrap_or(kept),
        };
        analysis.write().ok_or_else(invalid)?;
        item.price = analysis.price();
        item.analysis = Some(analysis);
    }
    store(ctx, id, &item)?;
    ensure_valid(ctx)?;
    Ok(Analyzed { price: item.price })
}

fn part(p: PartParam) -> Part {
    let kind = match p.kind {
        PartKindParam::Labor => PartKind::Labor,
        PartKindParam::Material => PartKind::Material,
        PartKindParam::Machine => PartKind::Machine,
    };
    let trim = |t: String| t.trim().to_owned();
    Part {
        kind,
        code: trim(p.code),
        name: trim(p.name),
        unit: trim(p.unit),
        amount: p.amount,
        price: p.price,
    }
}

fn reprice(ctx: &mut Context<'_>, p: Reprice) -> Result<Repriced> {
    let mut prices: BTreeMap<String, f64> = BTreeMap::new();
    if let Some(name) = &p.list {
        let lists = price_list::all(ctx.snapshot());
        let list = lists.iter().find(|l| same(&l.name, name));
        let list = list.ok_or_else(|| {
            Error::new(codes::PRICE_LIST_NOT_FOUND).with_arg("name", name.clone())
        })?;
        prices.extend(list.prices.iter().map(|p| (fold(&p.code), p.price)));
    }
    prices.extend(p.prices.iter().map(|p| (fold(p.code.trim()), p.price)));
    let mut changed = 0;
    for object in spatial::objects(ctx.snapshot(), WORK_ITEM) {
        let mut item = WorkItem::from_values(&object.values);
        let Some(analysis) = &mut item.analysis else {
            continue;
        };
        let old = analysis.price();
        let mut touched = false;
        for part in &mut analysis.parts {
            if let Some(price) = prices.get(&part.key().1)
                && (price - part.price).abs() > 1.0e-9
            {
                part.price = *price;
                touched = true;
            }
        }
        if !touched {
            continue;
        }
        analysis.write().ok_or_else(invalid)?;
        // A price somebody typed over the analysis stays.
        if (item.price - old).abs() < 0.005 {
            item.price = analysis.price();
        }
        store(ctx, object.id, &item)?;
        changed += 1;
    }
    ensure_valid(ctx)?;
    Ok(Repriced { changed })
}

fn keep(ctx: &mut Context<'_>, payments: &[Payment]) -> Result<()> {
    let text = serde_json::to_string(payments)
        .ok()
        .filter(|t| payment::sound(payments) && t.len() as u64 <= payment::MAX_BYTES)
        .ok_or_else(invalid)?;
    let id = project(ctx.snapshot())?;
    let value = (!payments.is_empty()).then_some(Value::String(text));
    ctx.txn()?.modify(id, FieldPath::new("payments"), value)?;
    ensure_valid(ctx)
}

fn sums(payments: &[Payment], place: usize) -> PaymentSums {
    let s = payment::sums(payments, place);
    PaymentSums {
        payment: if payments.is_empty() { 0 } else { place + 1 },
        total: s.total,
        before: s.before,
        now: s.now,
        vat: s.vat,
        due: s.due,
    }
}

/// The work of `line` with `quantity` of it done.
fn done(line: &Line, quantity: f64) -> Done {
    Done {
        item: line.id,
        code: line.item.code.clone(),
        text: line.item.description.clone(),
        unit: line.item.unit.clone(),
        price: line.item.price,
        bill: line.quantity.unwrap_or(0.0),
        quantity,
    }
}

fn save(ctx: &mut Context<'_>, p: SavePayment) -> Result<PaymentSums> {
    let lines = work_item::lines(ctx.snapshot());
    let mut payments = payment::all(ctx.snapshot());
    let place = match p.payment {
        Some(number) => (number as usize)
            .checked_sub(1)
            .filter(|k| *k < payments.len())
            .ok_or_else(invalid)?,
        None => {
            if lines.is_empty() {
                return Err(Error::new(codes::NO_BILL));
            }
            // The new one goes on from the last, with the prices and quantities of today.
            let mut next = payments.last().cloned().unwrap_or_default();
            for work in &mut next.works {
                if let Some(line) = lines.iter().find(|l| l.id == work.item) {
                    *work = done(line, work.quantity);
                }
            }
            next.date = archbuilder_model::time::iso8601(ctx.now_unix_millis());
            next.date.truncate(10);
            payments.push(next);
            payments.len() - 1
        }
    };
    let payment = payments.get_mut(place).ok_or_else(invalid)?;
    if let Some(date) = p.date {
        date.trim().clone_into(&mut payment.date);
    }
    if let Some(vat) = p.vat {
        payment.vat = vat;
    }
    if let Some(all) = p.deductions {
        payment.deductions = all
            .into_iter()
            .map(|d| Deduction {
                name: d.name.trim().to_owned(),
                percent: d.percent,
            })
            .collect();
    }
    let mut set = |id: ObjectId, quantity: Option<f64>, percent: Option<f64>| {
        let line = lines.iter().find(|l| l.id == id);
        let known = payment.works.iter().position(|w| w.item == id);
        let mut work = match (known.and_then(|k| payment.works.get(k)), line) {
            (Some(work), _) => work.clone(),
            (None, Some(line)) => done(line, 0.0),
            (None, None) => return Err(invalid()),
        };
        work.quantity = match (quantity, percent) {
            (Some(q), _) => q,
            (None, Some(part)) => work.bill * part / 100.0,
            (None, None) => work.quantity,
        };
        match known {
            Some(k) if work.quantity == 0.0 => {
                payment.works.remove(k);
            }
            Some(k) => {
                if let Some(slot) = payment.works.get_mut(k) {
                    *slot = work;
                }
            }
            None if work.quantity == 0.0 => {}
            None => payment.works.push(work),
        }
        Ok(())
    };
    if p.percent.is_some() {
        for line in &lines {
            set(line.id, None, p.percent)?;
        }
    }
    for work in p.works {
        set(work.item.0, work.quantity, work.percent)?;
    }
    payment
        .works
        .sort_by(|a, b| archbuilder_model::schedule::natural(&a.code, &b.code));
    keep(ctx, &payments)?;
    Ok(sums(&payments, place))
}

fn delete(ctx: &mut Context<'_>) -> Result<PaymentSums> {
    let mut payments = payment::all(ctx.snapshot());
    if payments.pop().is_none() {
        return Err(invalid());
    }
    keep(ctx, &payments)?;
    Ok(sums(&payments, payments.len().saturating_sub(1)))
}

struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        ANALYZE,
        Msg {
            message_id: "ab-cmd-work-item-analyze-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-work-item-analyze-description",
        }
        .message_id,
        analyze,
    ))?;
    registry.register(CommandSpec::new(
        REPRICE,
        Msg {
            message_id: "ab-cmd-reprice-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-reprice-description",
        }
        .message_id,
        reprice,
    ))?;
    registry.register(CommandSpec::new(
        PAYMENT_SAVE,
        Msg {
            message_id: "ab-cmd-payment-save-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-payment-save-description",
        }
        .message_id,
        save,
    ))?;
    registry.register(CommandSpec::new(
        PAYMENT_DELETE,
        Msg {
            message_id: "ab-cmd-payment-delete-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-payment-delete-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, _: DeletePayment| delete(ctx),
    ))
}
