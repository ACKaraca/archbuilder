//! How a lamp spreads its light, from the file of its maker (IES LM-63 or EULUMDAT):
//! `archbuilder.light.read_file` and `archbuilder.light.clear_file`.

use std::collections::BTreeSet;
use std::io::Read as _;
use std::path::Path;

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry};
use arc_doc::{FieldPath, Value};
use archbuilder_commands::structure::ensure_valid;
use archbuilder_model::family::loaded::Component;
use archbuilder_model::photometry::{MAX_FILE_BYTES, Spread};
use archbuilder_model::{electric, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::issue::Msg;

/// The identifier of the command that gives lamps the file of their maker.
pub const LIGHT_READ_FILE: &str = "archbuilder.light.read_file";
/// The identifier of the command that takes the file from lamps.
pub const LIGHT_CLEAR_FILE: &str = "archbuilder.light.clear_file";

/// Parameters of `archbuilder.light.read_file`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadLightFile {
    /// The file (IES or LDT).
    pub path: String,
    /// Lamps of the types that get it; else the selected ones. Every lamp of such a type gets
    /// the light of the file.
    #[serde(default)]
    #[schemars(length(max = 10_000))]
    pub objects: Vec<IdParam>,
}

/// Parameters of `archbuilder.light.clear_file`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClearLightFile {
    /// Lamps of the types that lose it; else the selected ones.
    #[serde(default)]
    #[schemars(length(max = 10_000))]
    pub objects: Vec<IdParam>,
}

/// What the commands return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LampsLit {
    /// The types that were changed.
    pub types: Vec<IdParam>,
    /// The name of the lamp in the file.
    pub name: Option<String>,
    /// Its light in lumen.
    pub flux: Option<f64>,
}

/// The types of the lamps among `objects`, else among the selected ones.
fn types_of(ctx: &Context<'_>, objects: &[IdParam]) -> Result<BTreeSet<ObjectId>> {
    let snapshot = ctx.snapshot();
    let ids: Vec<ObjectId> = if objects.is_empty() {
        ctx.selection().to_vec()
    } else {
        objects.iter().map(|o| o.0).collect()
    };
    let found: BTreeSet<ObjectId> = ids
        .into_iter()
        .filter_map(|id| Component::of(&*spatial::get(snapshot, id)?))
        .filter(|c| electric::is_lamp(snapshot, c))
        .map(|c| c.family_type)
        .collect();
    if found.is_empty() {
        return Err(Error::new(crate::error::codes::PICK_LAMP));
    }
    Ok(found)
}

fn keep(ctx: &mut Context<'_>, objects: &[IdParam], spread: Option<&Spread>) -> Result<LampsLit> {
    let types = types_of(ctx, objects)?;
    let text = spread.map(Spread::to_text);
    for id in &types {
        ctx.txn()?.modify(
            *id,
            FieldPath::new("photometry"),
            text.clone().map(Value::String),
        )?;
    }
    ensure_valid(ctx)?;
    Ok(LampsLit {
        types: types.into_iter().map(IdParam).collect(),
        name: spread.map(|s| s.name.clone()),
        flux: spread.map(|s| s.flux),
    })
}

fn read_file(ctx: &mut Context<'_>, p: &ReadLightFile) -> Result<LampsLit> {
    ctx.checkpoint()?;
    let mut bytes = Vec::new();
    ctx.open_read(Path::new(&p.path))?
        .take(MAX_FILE_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|e| Error::new(arc_command::error::codes::PATH_IO).with_source(e))?;
    let spread = Spread::read(&String::from_utf8_lossy(&bytes))
        .ok_or_else(|| Error::new(crate::error::codes::LIGHT_FILE))?;
    keep(ctx, &p.objects, Some(&spread))
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            LIGHT_READ_FILE,
            Msg {
                message_id: "ab-cmd-light-read-file-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-light-read-file-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, p: ReadLightFile| read_file(ctx, &p),
        )
        .with_permissions([Permission::Read, Permission::Edit, Permission::FileRead]),
    )?;
    registry.register(CommandSpec::new(
        LIGHT_CLEAR_FILE,
        Msg {
            message_id: "ab-cmd-light-clear-file-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-light-clear-file-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, p: ClearLightFile| keep(ctx, &p.objects, None),
    ))
}
