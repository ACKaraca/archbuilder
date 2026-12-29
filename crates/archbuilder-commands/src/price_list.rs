//! The price library ([`archbuilder_model::price_list`]): `archbuilder.price_list.use` gives the work
//! items the prices of a list, `archbuilder.price_list.take` makes work items of its works,
//! `archbuilder.price_list.delete` deletes a list, `archbuilder.bill.keep` keeps the bill as it is
//! and `archbuilder.bill.compare` sets it beside the lists.

use std::collections::BTreeMap;

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, Registry, UndoBehavior};
use arc_doc::{FieldPath, Value};
use archbuilder_model::names::{fold, same};
use archbuilder_model::price_list::{self, Price, PriceList};
use archbuilder_model::types::{self, WORK_ITEM};
use archbuilder_model::work_item::WorkItem;
use archbuilder_model::{names, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::run::project;
use crate::structure::{create, ensure_valid};

/// The identifier of the command that gives the work items the prices of a list.
pub const PRICE_LIST_USE: &str = "archbuilder.price_list.use";
/// The identifier of the command that makes work items of the works of a list.
pub const PRICE_LIST_TAKE: &str = "archbuilder.price_list.take";
/// The identifier of the command that deletes a list.
pub const PRICE_LIST_DELETE: &str = "archbuilder.price_list.delete";
/// The identifier of the command that keeps the bill as it is.
pub const BILL_KEEP: &str = "archbuilder.bill.keep";
/// The identifier of the command that sets the bill beside the lists.
pub const BILL_COMPARE: &str = "archbuilder.bill.compare";

/// Parameters of `archbuilder.price_list.use` and `archbuilder.price_list.delete`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NamedList {
    /// The name of the list.
    pub list: String,
}

/// Parameters of `archbuilder.price_list.take`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TakeWorks {
    /// The name of the list.
    pub list: String,
    /// The codes of the works.
    #[schemars(length(min = 1, max = 5000))]
    pub codes: Vec<String>,
}

/// Parameters of `archbuilder.bill.keep`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KeepBill {
    /// The name it is kept under; one of the same name is replaced. The day when absent.
    #[serde(default)]
    #[schemars(length(max = 200))]
    pub name: Option<String>,
}

/// Parameters of `archbuilder.bill.compare`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CompareBill {
    /// The names of the lists; all of them when empty.
    #[serde(default)]
    #[schemars(length(max = 30))]
    pub lists: Vec<String>,
}

/// What the commands that change prices and lists return.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct Priced {
    /// How many work items were made or have another price now.
    pub changed: usize,
    /// The codes of the work items the list has no price for.
    pub missing: Vec<String>,
}

/// One work in the comparison.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ComparedLine {
    /// Its code.
    pub code: String,
    /// What is done.
    pub description: String,
    /// The unit it is paid by.
    pub unit: String,
    /// The quantity and the amount in the bill.
    pub now: Option<(f64, f64)>,
    /// The quantity and the amount in each list.
    pub lists: Vec<Option<(f64, f64)>>,
}

/// The sum of a list.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ListSum {
    /// The name of the list.
    pub list: String,
    /// The sum of its amounts.
    pub total: f64,
    /// How many works of the bill it has no price for.
    pub missing: usize,
}

/// What `archbuilder.bill.compare` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct BillCompared {
    /// The sum of the bill.
    pub total: f64,
    /// The lists.
    pub lists: Vec<ListSum>,
    /// The works by code.
    pub lines: Vec<ComparedLine>,
}

fn invalid() -> Error {
    Error::new(codes::VALUE_INVALID)
}

/// Keeps `lists` with the project.
///
/// # Errors
/// `ab.cmd.value_invalid` when they are too many, too long or have two of one name.
pub fn keep(ctx: &mut Context<'_>, lists: &[PriceList]) -> Result<()> {
    let text = serde_json::to_string(lists)
        .ok()
        .filter(|t| price_list::sound(lists) && t.len() as u64 <= price_list::MAX_BYTES)
        .ok_or_else(invalid)?;
    let id = project(ctx.snapshot())?;
    let value = (!lists.is_empty()).then_some(Value::String(text));
    ctx.txn()?
        .modify(id, FieldPath::new("price_lists"), value)?;
    ensure_valid(ctx)
}

/// Keeps `list` in the place of the one of its name, or as the last.
///
/// # Errors
/// As [`keep`].
pub fn put(ctx: &mut Context<'_>, list: PriceList) -> Result<()> {
    let mut lists = price_list::all(ctx.snapshot());
    match lists.iter_mut().find(|l| same(&l.name, &list.name)) {
        Some(old) => *old = list,
        None => lists.push(list),
    }
    keep(ctx, &lists)
}

fn named(ctx: &Context<'_>, name: &str) -> Result<PriceList> {
    price_list::all(ctx.snapshot())
        .into_iter()
        .find(|l| same(&l.name, name))
        .ok_or_else(|| Error::new(codes::PRICE_LIST_NOT_FOUND).with_arg("name", name))
}

fn by_code(list: &PriceList) -> BTreeMap<String, &Price> {
    list.prices.iter().map(|p| (fold(&p.code), p)).collect()
}

fn set_price(ctx: &mut Context<'_>, id: arc_base::ObjectId, price: f64) -> Result<()> {
    ctx.txn()?
        .modify(id, FieldPath::new("price"), Some(Value::F64(price)))
}

/// Gives the work items the prices the list `name` has for their codes.
///
/// # Errors
/// `ab.cmd.price_list_not_found` when there is no such list.
pub fn use_list(ctx: &mut Context<'_>, name: &str) -> Result<Priced> {
    let list = named(ctx, name)?;
    let prices = by_code(&list);
    let mut done = Priced::default();
    for object in spatial::objects(ctx.snapshot(), WORK_ITEM) {
        let item = WorkItem::from_values(&object.values);
        match prices.get(&fold(&item.code)) {
            Some(p) if (p.price - item.price).abs() > 1.0e-9 => {
                set_price(ctx, object.id, p.price)?;
                done.changed += 1;
            }
            Some(_) => {}
            None => done.missing.push(item.code),
        }
    }
    ensure_valid(ctx)?;
    Ok(done)
}

fn take(ctx: &mut Context<'_>, p: TakeWorks) -> Result<Priced> {
    let list = named(ctx, &p.list)?;
    let prices = by_code(&list);
    let owner = project(ctx.snapshot())?;
    let mut there: Vec<String> = spatial::objects(ctx.snapshot(), WORK_ITEM)
        .iter()
        .filter_map(|o| types::text(&o.values, types::work_item::NAME).map(str::to_owned))
        .collect();
    let mut done = Priced::default();
    for code in p.codes {
        let Some(price) = prices.get(&fold(&code)) else {
            done.missing.push(code);
            continue;
        };
        if there.iter().any(|c| names::same(c, &price.code)) {
            continue;
        }
        let item = WorkItem {
            code: price.code.clone(),
            description: price.text.clone(),
            unit: price.unit.chars().take(32).collect(),
            price: price.price,
            quantity: price.quantity,
            ..WorkItem::default()
        };
        create(ctx, WORK_ITEM, Some(owner), item.values())?;
        there.push(price.code.clone());
        done.changed += 1;
    }
    ensure_valid(ctx)?;
    Ok(done)
}

fn delete(ctx: &mut Context<'_>, p: &NamedList) -> Result<Priced> {
    let gone = named(ctx, &p.list)?;
    let mut lists = price_list::all(ctx.snapshot());
    lists.retain(|l| l.name != gone.name);
    keep(ctx, &lists)?;
    Ok(Priced::default())
}

fn keep_bill(ctx: &mut Context<'_>, p: KeepBill) -> Result<Priced> {
    let prices = price_list::of_bill(ctx.snapshot());
    if prices.is_empty() {
        return Err(Error::new(codes::NO_BILL));
    }
    let mut date = archbuilder_model::time::iso8601(ctx.now_unix_millis());
    date.truncate(10);
    let changed = prices.len();
    let name = p
        .name
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| date.clone());
    put(ctx, PriceList { name, date, prices })?;
    Ok(Priced {
        changed,
        missing: Vec::new(),
    })
}

fn compare(ctx: &mut Context<'_>, p: &CompareBill) -> Result<BillCompared> {
    ctx.checkpoint()?;
    let mut lists = price_list::all(ctx.snapshot());
    if !p.lists.is_empty() {
        lists = p
            .lists
            .iter()
            .map(|name| named(ctx, name))
            .collect::<Result<_>>()?;
    }
    let chosen: Vec<&PriceList> = lists.iter().collect();
    let lines = price_list::compare(ctx.snapshot(), &chosen);
    let (total, sums) = price_list::sums(&lines, chosen.len());
    Ok(BillCompared {
        total,
        lists: chosen
            .iter()
            .zip(sums)
            .map(|(l, (total, missing))| ListSum {
                list: l.name.clone(),
                total,
                missing,
            })
            .collect(),
        lines: lines
            .into_iter()
            .map(|l| ComparedLine {
                code: l.code,
                description: l.text,
                unit: l.unit,
                now: l.now,
                lists: l.lists,
            })
            .collect(),
    })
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
        PRICE_LIST_USE,
        Msg {
            message_id: "ab-cmd-price-list-use-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-price-list-use-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, p: NamedList| use_list(ctx, &p.list),
    ))?;
    registry.register(CommandSpec::new(
        PRICE_LIST_TAKE,
        Msg {
            message_id: "ab-cmd-price-list-take-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-price-list-take-description",
        }
        .message_id,
        take,
    ))?;
    registry.register(CommandSpec::new(
        PRICE_LIST_DELETE,
        Msg {
            message_id: "ab-cmd-price-list-delete-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-price-list-delete-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, p: NamedList| delete(ctx, &p),
    ))?;
    registry.register(CommandSpec::new(
        BILL_KEEP,
        Msg {
            message_id: "ab-cmd-bill-keep-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-bill-keep-description",
        }
        .message_id,
        keep_bill,
    ))?;
    registry.register(
        CommandSpec::new(
            BILL_COMPARE,
            Msg {
                message_id: "ab-cmd-bill-compare-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-bill-compare-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, p: CompareBill| compare(ctx, &p),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([arc_command::Permission::Read]),
    )
}
