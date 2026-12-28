//! Key tables ([`archbuilder_model::key_table`]): `archbuilder.key_table.save` keeps one,
//! `archbuilder.key_table.delete` takes it away and `archbuilder.key_table.apply` gives the elements
//! the values of their keys.

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, Registry};
use arc_doc::{FieldPath, Value};
use archbuilder_model::key_table::{self, KeyTable, Row};
use archbuilder_model::names::same;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::run::project;
use crate::schedules;
use crate::structure::ensure_valid;

/// The identifier of the command that keeps a table.
pub const KEY_TABLE_SAVE: &str = "archbuilder.key_table.save";
/// The identifier of the command that deletes a table.
pub const KEY_TABLE_DELETE: &str = "archbuilder.key_table.delete";
/// The identifier of the command that gives the elements the values of their keys.
pub const KEY_TABLE_APPLY: &str = "archbuilder.key_table.apply";

/// One key with its values.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KeyRow {
    /// The key.
    pub key: String,
    /// A value for each column: a text, a number in meters, or null to leave the elements alone.
    pub values: Vec<serde_json::Value>,
}

/// Parameters of `archbuilder.key_table.save`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveKeyTable {
    /// The name.
    pub name: String,
    /// The name of the table this one takes the place of; that of the same name when absent.
    #[serde(default)]
    pub replaces: Option<String>,
    /// The category of a schedule: `rooms`, `doors`, `walls` and so on.
    pub category: String,
    /// The column of the category the keys are looked up in, such as `name`.
    pub by: String,
    /// The columns that are set, such as `floor_finish`.
    pub columns: Vec<String>,
    /// The keys.
    pub rows: Vec<KeyRow>,
    /// Whether the elements get the values at once.
    #[serde(default)]
    pub apply: bool,
}

/// Parameters of `archbuilder.key_table.delete` and `archbuilder.key_table.apply`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NamedKeyTable {
    /// The name of the table.
    pub name: String,
}

/// What the commands return.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct KeyTableDone {
    /// The values set in the model.
    pub changed: usize,
}

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

fn keep(ctx: &mut Context<'_>, tables: &[KeyTable]) -> Result<()> {
    let text = serde_json::to_string(tables)
        .ok()
        .filter(|t| key_table::sound(tables) && t.len() as u64 <= key_table::MAX_BYTES)
        .ok_or_else(invalid)?;
    let id = project(ctx.snapshot())?;
    let value = (!tables.is_empty()).then_some(Value::String(text));
    ctx.txn()?.modify(id, FieldPath::new("key_tables"), value)?;
    ensure_valid(ctx)
}

fn give(ctx: &mut Context<'_>, table: &KeyTable) -> Result<KeyTableDone> {
    let category = table.category().ok_or_else(invalid)?;
    let differences = table.differences(ctx.snapshot())?;
    for d in &differences {
        let (row, column) = d.at;
        let value = table.rows.get(row).and_then(|r| r.values.get(column));
        if let (Some(key), Some(value)) = (table.columns.get(column), value) {
            schedules::set_values(ctx, category, &[d.element], key, value)?;
        }
    }
    ensure_valid(ctx)?;
    Ok(KeyTableDone {
        changed: differences.len(),
    })
}

fn save(ctx: &mut Context<'_>, p: SaveKeyTable) -> Result<KeyTableDone> {
    let table = KeyTable {
        name: p.name.trim().to_owned(),
        category: p.category,
        by: p.by,
        columns: p.columns,
        rows: p
            .rows
            .into_iter()
            .map(|r| Row {
                key: r.key.trim().to_owned(),
                values: r.values,
            })
            .collect(),
    };
    let mut tables = key_table::all(ctx.snapshot());
    let before = p.replaces.as_deref().unwrap_or(&table.name);
    match tables.iter_mut().find(|t| same(&t.name, before)) {
        Some(old) => *old = table.clone(),
        None => tables.push(table.clone()),
    }
    keep(ctx, &tables)?;
    if p.apply {
        return give(ctx, &table);
    }
    Ok(KeyTableDone::default())
}

fn named(ctx: &Context<'_>, name: &str) -> Result<KeyTable> {
    key_table::all(ctx.snapshot())
        .into_iter()
        .find(|t| same(&t.name, name))
        .ok_or_else(|| Error::new(crate::error::codes::KEY_TABLE_NOT_FOUND).with_arg("name", name))
}

fn delete(ctx: &mut Context<'_>, p: NamedKeyTable) -> Result<KeyTableDone> {
    let gone = named(ctx, &p.name)?;
    let mut tables = key_table::all(ctx.snapshot());
    tables.retain(|t| t.name != gone.name);
    keep(ctx, &tables)?;
    Ok(KeyTableDone::default())
}

/// A message identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        KEY_TABLE_SAVE,
        Msg {
            message_id: "ab-cmd-key-table-save-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-key-table-save-description",
        }
        .message_id,
        save,
    ))?;
    registry.register(CommandSpec::new(
        KEY_TABLE_DELETE,
        Msg {
            message_id: "ab-cmd-key-table-delete-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-key-table-delete-description",
        }
        .message_id,
        delete,
    ))?;
    registry.register(CommandSpec::new(
        KEY_TABLE_APPLY,
        Msg {
            message_id: "ab-cmd-key-table-apply-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-key-table-apply-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, p: NamedKeyTable| {
            let table = named(ctx, &p.name)?;
            give(ctx, &table)
        },
    ))
}
