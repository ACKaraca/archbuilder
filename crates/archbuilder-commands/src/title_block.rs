//! The commands of title block types (AB-SHEET-001): `archbuilder.title_block.save` makes or
//! changes one, `archbuilder.title_block.delete` deletes it, and `archbuilder.sheet.set_title_block`
//! gives it to sheets. The logo comes from a file: `archbuilder.title_block.set_logo` of
//! `archbuilder-io`.

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::{FieldPath, Snapshot, Value};
use archbuilder_model::title_block::{self, Place};
use archbuilder_model::types::{self, TITLE_BLOCK};
use archbuilder_model::{names, sheet, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::structure::{create, ensure_valid};

/// The identifier of the save command.
pub const TITLE_BLOCK_SAVE: &str = "archbuilder.title_block.save";
/// The identifier of the delete command.
pub const TITLE_BLOCK_DELETE: &str = "archbuilder.title_block.delete";
/// The identifier of the command that gives sheets a title block.
pub const SHEET_SET_TITLE_BLOCK: &str = "archbuilder.sheet.set_title_block";

struct Msg {
    message_id: &'static str,
}

/// Where a title block stands.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlaceParam {
    /// In the lower right corner.
    Corner,
    /// Along the right side.
    Side,
    /// Along the bottom.
    Bottom,
}

/// Parameters of `archbuilder.title_block.save`; what is not given stays.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Save {
    /// The name. Without `title_block`, a type of this name is changed, or a new one is made.
    #[schemars(length(min = 1, max = 256))]
    pub name: String,
    /// The type to change, by identifier or name; `name` is its new name.
    #[serde(default)]
    pub title_block: Option<String>,
    /// Where it stands (in the corner by default).
    #[serde(default)]
    pub place: Option<PlaceParam>,
    /// Rows of your own, one per line, each `label: value` or a value alone. `{project}`,
    /// `{project_number}`, `{client}`, `{address}`, `{author}`, `{organization}`, `{sheet}`,
    /// `{sheet_number}`, `{date}`, `{scale}` and `{sheet_count}` are replaced on each sheet.
    #[serde(default)]
    #[schemars(length(max = 8192))]
    pub rows: Option<String>,
    /// Takes the logo away.
    #[serde(default)]
    pub without_logo: bool,
}

/// The saved title block type.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Saved {
    /// The type.
    pub title_block: IdParam,
}

/// Parameters of `archbuilder.title_block.delete`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Delete {
    /// The type, by identifier or name. Its sheets get the built-in title block.
    #[schemars(length(min = 1, max = 256))]
    pub title_block: String,
}

/// Parameters of `archbuilder.sheet.set_title_block`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Use {
    /// The type, by identifier or name; the built-in title block by default.
    #[serde(default)]
    pub title_block: Option<String>,
    /// The sheets, each by number, name or identifier; all sheets by default.
    #[serde(default)]
    #[schemars(length(max = 10000))]
    pub sheets: Option<Vec<String>>,
}

/// The title block type with the identifier or the name `reference`.
///
/// # Errors
/// `ab.cmd.value_invalid` when there is none.
pub fn find(snapshot: &Snapshot, reference: &str) -> Result<ObjectId> {
    let all = title_block::all(snapshot);
    let id = reference.trim().parse::<ObjectId>().ok();
    all.iter()
        .find(|o| Some(o.id) == id)
        .or_else(|| {
            all.iter().find(|o| {
                types::text(&o.values, types::title_block::NAME)
                    .is_some_and(|name| names::same(name, reference.trim()))
            })
        })
        .map(|o| o.id)
        .ok_or_else(|| Error::new(codes::VALUE_INVALID))
}

fn save(ctx: &mut Context<'_>, p: Save) -> Result<Saved> {
    let name = p.name.trim();
    if name.is_empty() {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    let named = find(ctx.snapshot(), name).ok();
    let id = match p.title_block {
        Some(reference) => {
            let id = find(ctx.snapshot(), &reference)?;
            if named.is_some_and(|other| other != id) {
                return Err(Error::new(codes::VALUE_INVALID));
            }
            Some(id)
        }
        None => named,
    };
    let place = p.place.map(|place| {
        Value::Enum(
            match place {
                PlaceParam::Corner => Place::Corner,
                PlaceParam::Side => Place::Side,
                PlaceParam::Bottom => Place::Bottom,
            }
            .code(),
        )
    });
    let name = Value::String(name.to_owned());
    let id = if let Some(id) = id {
        ctx.txn()?.modify(id, FieldPath::new("name"), Some(name))?;
        id
    } else {
        let project =
            spatial::project(ctx.snapshot()).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let corner = Value::Enum(Place::Corner.code());
        create(
            ctx,
            TITLE_BLOCK,
            Some(project.id),
            vec![Some(name), Some(corner)],
        )?
    };
    let txn = ctx.txn()?;
    if place.is_some() {
        txn.modify(id, FieldPath::new("place"), place)?;
    }
    if let Some(rows) = p.rows {
        let rows = (!rows.trim().is_empty()).then(|| Value::String(rows.trim_end().to_owned()));
        txn.modify(id, FieldPath::new("rows"), rows)?;
    }
    if p.without_logo {
        txn.modify(id, FieldPath::new("logo"), None)?;
    }
    ensure_valid(ctx)?;
    Ok(Saved {
        title_block: IdParam(id),
    })
}

fn delete(ctx: &mut Context<'_>, p: Delete) -> Result<()> {
    let id = find(ctx.snapshot(), &p.title_block)?;
    let limits = *ctx.limits();
    let txn = ctx.txn()?;
    txn.delete(id)?;
    txn.apply_delete_rules(&limits)?;
    ensure_valid(ctx)
}

fn give(ctx: &mut Context<'_>, p: Use) -> Result<()> {
    let block = p
        .title_block
        .map(|reference| find(ctx.snapshot(), &reference))
        .transpose()?;
    let sheets = match p.sheets {
        Some(sheets) => sheets
            .iter()
            .map(|s| sheet::find(ctx.snapshot(), s).ok_or_else(|| Error::new(codes::VALUE_INVALID)))
            .collect::<Result<Vec<_>>>()?,
        None => sheet::sheets(ctx.snapshot()).iter().map(|s| s.id).collect(),
    };
    let txn = ctx.txn()?;
    for id in sheets {
        txn.modify(
            id,
            FieldPath::new("title_block"),
            block.map(Value::Reference),
        )?;
    }
    ensure_valid(ctx)
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        TITLE_BLOCK_SAVE,
        Msg {
            message_id: "ab-cmd-title-block-save-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-title-block-save-description",
        }
        .message_id,
        save,
    ))?;
    registry.register(CommandSpec::new(
        TITLE_BLOCK_DELETE,
        Msg {
            message_id: "ab-cmd-title-block-delete-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-title-block-delete-description",
        }
        .message_id,
        delete,
    ))?;
    registry.register(CommandSpec::new(
        SHEET_SET_TITLE_BLOCK,
        Msg {
            message_id: "ab-cmd-sheet-set-title-block-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-sheet-set-title-block-description",
        }
        .message_id,
        give,
    ))
}
