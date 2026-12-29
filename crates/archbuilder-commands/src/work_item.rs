//! The bill of quantities: `archbuilder.bill.create` makes work items for what the model holds and
//! the schedule that lists them, `archbuilder.work_item.save` makes or changes one item and
//! `archbuilder.work_item.delete` deletes items ([`archbuilder_model::work_item`]).

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::{FieldPath, Snapshot};
use archbuilder_model::schedule::{self as sched, Category, Schedule};
use archbuilder_model::types::{self, SCHEDULE, WORK_ITEM};
use archbuilder_model::work_item::{self, AMOUNT_RANGE, WorkItem};
use archbuilder_model::{names, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::structure::{create, ensure_valid, expect, language};

/// The identifier of the command that makes the bill of quantities.
pub const BILL_CREATE: &str = "archbuilder.bill.create";
/// The identifier of the command that saves a work item.
pub const WORK_ITEM_SAVE: &str = "archbuilder.work_item.save";
/// The identifier of the command that deletes work items.
pub const WORK_ITEM_DELETE: &str = "archbuilder.work_item.delete";

/// The names of the record's fields, in the order of their positions.
const FIELDS: [&str; 11] = [
    "name",
    "description",
    "unit",
    "price",
    "chapter",
    "source",
    "measure",
    "filter",
    "factor",
    "quantity",
    "analysis",
];

/// Parameters of `archbuilder.bill.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateBill {
    /// The name of its schedule; `Bill of quantities` when absent.
    #[serde(default)]
    #[schemars(length(min = 1, max = 256))]
    pub name: Option<String>,
}

/// What `archbuilder.bill.create` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct BillCreated {
    /// The schedule that lists the work items.
    pub schedule: IdParam,
    /// The work items made.
    pub items: Vec<IdParam>,
}

/// Parameters of `archbuilder.work_item.save`; what is not given stays.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveItem {
    /// The item to change; else the one with this code, else a new one.
    #[serde(default)]
    pub item: Option<IdParam>,
    /// The code in the price list; the next free one for a new item without a code.
    #[serde(default)]
    #[schemars(length(min = 1, max = 256))]
    pub code: Option<String>,
    /// What is done.
    #[serde(default)]
    #[schemars(length(max = 2048))]
    pub description: Option<String>,
    /// The unit it is paid by.
    #[serde(default)]
    #[schemars(length(max = 32))]
    pub unit: Option<String>,
    /// The price of one unit.
    #[serde(default)]
    pub price: Option<f64>,
    /// The chapter of the bill.
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub chapter: Option<String>,
    /// What is measured: a schedule category such as `walls`, or its name; empty for nothing.
    #[serde(default)]
    pub source: Option<String>,
    /// The column that is summed, such as `area`; `count` counts.
    #[serde(default)]
    pub measure: Option<String>,
    /// The formula that chooses the elements: `material == "Concrete"`; empty for all.
    #[serde(default)]
    #[schemars(length(max = 2048))]
    pub filter: Option<String>,
    /// What the sum is multiplied by.
    #[serde(default)]
    pub factor: Option<f64>,
    /// The quantity typed by hand; a negative number goes back to the measured one.
    #[serde(default)]
    pub quantity: Option<f64>,
}

/// The saved work item.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ItemSaved {
    /// The item.
    pub item: IdParam,
}

/// Parameters of `archbuilder.work_item.delete`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteItems {
    /// The items.
    #[schemars(length(min = 1, max = 5000))]
    pub items: Vec<IdParam>,
}

/// What `archbuilder.work_item.delete` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ItemsDeleted {
    /// How many were deleted.
    pub deleted: usize,
}

fn invalid() -> Error {
    Error::new(codes::VALUE_INVALID)
}

fn project(ctx: &Context<'_>) -> Result<ObjectId> {
    spatial::project(ctx.snapshot())
        .map(|p| p.id)
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))
}

fn codes_of(snapshot: &Snapshot) -> Vec<(ObjectId, String)> {
    spatial::objects(snapshot, WORK_ITEM)
        .iter()
        .map(|o| {
            let code = types::text(&o.values, types::work_item::NAME);
            (o.id, code.unwrap_or_default().to_owned())
        })
        .collect()
}

fn create_bill(ctx: &mut Context<'_>, p: CreateBill) -> Result<BillCreated> {
    let owner = project(ctx)?;
    let tongue = language(ctx);
    let turkish = tongue.to_ascii_lowercase().starts_with("tr");
    // The items a person has are left as they are: only a project without any gets them.
    let mut items = Vec::new();
    if codes_of(ctx.snapshot()).is_empty() {
        for item in work_item::starter(ctx.snapshot(), &tongue) {
            items.push(IdParam(create(ctx, WORK_ITEM, Some(owner), item.values())?));
        }
    }
    let bill = sched::all(ctx.snapshot())
        .into_iter()
        .find(|s| s.category == Category::Bill)
        .map(|s| s.id);
    let schedule = match bill {
        Some(id) => id,
        None => {
            let usual = if turkish {
                "Keşif özeti"
            } else {
                "Bill of quantities"
            };
            let name = p.name.as_deref().unwrap_or(usual);
            let mut s = Schedule::new(name, Category::Bill);
            s.group = Some("chapter".to_owned());
            create(ctx, SCHEDULE, Some(owner), s.values())?
        }
    };
    ensure_valid(ctx)?;
    Ok(BillCreated {
        schedule: IdParam(schedule),
        items,
    })
}

/// Takes what `p` gives into `item`.
fn take(item: &mut WorkItem, p: SaveItem) -> Result<()> {
    let amount = |v: f64| {
        (AMOUNT_RANGE.0..=AMOUNT_RANGE.1)
            .contains(&v)
            .then_some(v)
            .ok_or_else(invalid)
    };
    let text = |t: String| t.trim().to_owned();
    if let Some(v) = p.code.map(text) {
        if v.is_empty() {
            return Err(invalid());
        }
        item.code = v;
    }
    if let Some(v) = p.description.map(text) {
        item.description = v;
    }
    if let Some(v) = p.unit.map(text) {
        item.unit = v;
    }
    if let Some(v) = p.chapter.map(text) {
        item.chapter = v;
    }
    if let Some(v) = p.price {
        item.price = amount(v)?;
    }
    if let Some(v) = p.factor {
        item.factor = amount(v)?;
    }
    if let Some(v) = p.quantity {
        item.quantity = if v < 0.0 { None } else { Some(amount(v)?) };
    }
    if let Some(v) = p.source.map(text) {
        let source = if v.is_empty() {
            None
        } else {
            Some(work_item::source_of(&v).ok_or_else(invalid)?)
        };
        if source != item.source {
            // Another source has other columns: what cannot be read any more goes.
            item.source = source;
            item.filter = None;
            if source.is_none_or(|s| sched::column(s, &item.measure).is_none()) {
                sched::COUNT.clone_into(&mut item.measure);
            }
        }
    }
    if let Some(v) = p.measure.map(text) {
        let source = item.source.ok_or_else(invalid)?;
        work_item::measure_of(source, &v)
            .ok_or_else(invalid)?
            .clone_into(&mut item.measure);
    }
    if let Some(v) = p.filter.map(text) {
        item.filter = Some(v).filter(|f| !f.is_empty());
    }
    Ok(())
}

/// Writes what differs of `item` into the record `id`.
pub(crate) fn store(ctx: &mut Context<'_>, id: ObjectId, item: &WorkItem) -> Result<()> {
    let old = expect(ctx.snapshot(), id, WORK_ITEM)?;
    let txn = ctx.txn()?;
    for ((name, value), k) in FIELDS.into_iter().zip(item.values()).zip(0..) {
        if old.values.get(k).unwrap_or(&None) != &value {
            txn.modify(id, FieldPath::new(name), value)?;
        }
    }
    Ok(())
}

pub(crate) fn save(ctx: &mut Context<'_>, p: SaveItem) -> Result<ItemSaved> {
    let known = codes_of(ctx.snapshot());
    let id = match (&p.item, &p.code) {
        (Some(IdParam(id)), _) => Some(expect(ctx.snapshot(), *id, WORK_ITEM)?.id),
        (None, Some(code)) => known
            .iter()
            .find(|(_, c)| names::same(c, code))
            .map(|(id, _)| *id),
        (None, None) => None,
    };
    let taken = |code: &str| {
        known
            .iter()
            .any(|(i, c)| Some(*i) != id && names::same(c, code))
    };
    let mut item = match id {
        Some(id) => WorkItem::from_values(&expect(ctx.snapshot(), id, WORK_ITEM)?.values),
        None => WorkItem {
            code: (known.len() + 1..)
                .map(|n| format!("P-{n:03}"))
                .find(|c| !taken(c))
                .unwrap_or_default(),
            ..WorkItem::default()
        },
    };
    take(&mut item, p)?;
    if taken(&item.code) {
        return Err(invalid());
    }
    let id = if let Some(id) = id {
        store(ctx, id, &item)?;
        id
    } else {
        let owner = project(ctx)?;
        create(ctx, WORK_ITEM, Some(owner), item.values())?
    };
    ensure_valid(ctx)?;
    Ok(ItemSaved { item: IdParam(id) })
}

/// Sets the cell of the field `name` of an item to what was typed in the schedule: an emptied
/// quantity is measured again.
pub(crate) fn set_cell(
    ctx: &mut Context<'_>,
    id: ObjectId,
    name: &str,
    value: &serde_json::Value,
) -> Result<()> {
    let text = value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned);
    let number = |empty: f64| {
        let t = text.trim().replace(',', ".");
        if t.is_empty() {
            Ok(Some(empty))
        } else {
            t.parse::<f64>().map(Some).map_err(|_| invalid())
        }
    };
    let mut p = SaveItem {
        item: Some(IdParam(id)),
        ..SaveItem::default()
    };
    match name {
        "price" => p.price = number(0.0)?,
        "factor" => p.factor = number(1.0)?,
        "quantity" => p.quantity = number(-1.0)?,
        "name" => p.code = Some(text),
        "description" => p.description = Some(text),
        "unit" => p.unit = Some(text),
        "chapter" => p.chapter = Some(text),
        "source" => p.source = Some(text),
        "measure" => p.measure = Some(text),
        "filter" => p.filter = Some(text),
        _ => return Err(invalid()),
    }
    save(ctx, p).map(|_| ())
}

fn delete(ctx: &mut Context<'_>, p: DeleteItems) -> Result<ItemsDeleted> {
    let mut deleted = 0;
    for IdParam(id) in p.items {
        expect(ctx.snapshot(), id, WORK_ITEM)?;
        ctx.txn()?.delete(id)?;
        deleted += 1;
    }
    ensure_valid(ctx)?;
    Ok(ItemsDeleted { deleted })
}

struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let bill = (
        Msg {
            message_id: "ab-cmd-bill-create-label",
        },
        Msg {
            message_id: "ab-cmd-bill-create-description",
        },
    );
    let item = (
        Msg {
            message_id: "ab-cmd-work-item-save-label",
        },
        Msg {
            message_id: "ab-cmd-work-item-save-description",
        },
    );
    let gone = (
        Msg {
            message_id: "ab-cmd-work-item-delete-label",
        },
        Msg {
            message_id: "ab-cmd-work-item-delete-description",
        },
    );
    registry.register(CommandSpec::new(
        BILL_CREATE,
        bill.0.message_id,
        bill.1.message_id,
        create_bill,
    ))?;
    registry.register(CommandSpec::new(
        WORK_ITEM_SAVE,
        item.0.message_id,
        item.1.message_id,
        save,
    ))?;
    registry.register(CommandSpec::new(
        WORK_ITEM_DELETE,
        gone.0.message_id,
        gone.1.message_id,
        delete,
    ))
}
