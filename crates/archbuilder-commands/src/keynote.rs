//! The keynotes of the project ([`archbuilder_model::keynote`]): `archbuilder.keynote.set` adds
//! or changes one and `archbuilder.keynote.delete` takes some away.

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, Registry};
use arc_doc::{FieldPath, Value};
use archbuilder_model::keynote::{self, Keynote};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::run::project;
use crate::structure::ensure_valid;

/// The identifier of the command that adds or changes a keynote.
pub const KEYNOTE_SET: &str = "archbuilder.keynote.set";
/// The identifier of the command that deletes keynotes.
pub const KEYNOTE_DELETE: &str = "archbuilder.keynote.delete";

/// Parameters of `archbuilder.keynote.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetKeynote {
    /// The key, such as `07.21`.
    #[schemars(length(min = 1, max = 64))]
    pub key: String,
    /// The text.
    #[schemars(length(max = 2000))]
    pub text: String,
    /// The key of the group it stands in.
    #[serde(default)]
    pub parent: Option<String>,
    /// The key of the keynote it takes the place of; that of the same key when absent.
    #[serde(default)]
    pub replaces: Option<String>,
}

/// Parameters of `archbuilder.keynote.delete`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteKeynotes {
    /// The keys.
    #[schemars(length(min = 1, max = 5000))]
    pub keys: Vec<String>,
}

/// What the commands return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct KeynotesKept {
    /// How many keynotes the project has.
    pub notes: usize,
}

/// Keeps `notes` with the project, by key.
///
/// # Errors
/// `cmd.params_invalid` for a key that is empty, too long or there twice.
pub fn keep(ctx: &mut Context<'_>, mut notes: Vec<Keynote>) -> Result<KeynotesKept> {
    notes.sort_by(|a, b| a.key.cmp(&b.key));
    let text = serde_json::to_string(&notes)
        .ok()
        .filter(|t| keynote::sound(&notes) && t.len() as u64 <= keynote::MAX_BYTES)
        .ok_or_else(|| Error::new(arc_command::error::codes::PARAMS_INVALID))?;
    let id = project(ctx.snapshot())?;
    let value = (!notes.is_empty()).then_some(Value::String(text));
    ctx.txn()?.modify(id, FieldPath::new("keynotes"), value)?;
    ensure_valid(ctx)?;
    Ok(KeynotesKept { notes: notes.len() })
}

fn set(ctx: &mut Context<'_>, p: SetKeynote) -> Result<KeynotesKept> {
    let new = Keynote {
        key: p.key.trim().to_owned(),
        text: p.text.trim().to_owned(),
        parent: p.parent.unwrap_or_default().trim().to_owned(),
    };
    let mut notes = keynote::all(ctx.snapshot());
    let before = p.replaces.unwrap_or_else(|| new.key.clone());
    match notes.iter_mut().find(|n| n.key == before) {
        Some(old) => *old = new,
        None => notes.push(new),
    }
    keep(ctx, notes)
}

fn delete(ctx: &mut Context<'_>, p: DeleteKeynotes) -> Result<KeynotesKept> {
    let mut notes = keynote::all(ctx.snapshot());
    let before = notes.len();
    notes.retain(|n| !p.keys.contains(&n.key));
    if notes.len() == before {
        return Err(Error::new(crate::error::codes::KEYNOTE_NOT_FOUND));
    }
    keep(ctx, notes)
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
        KEYNOTE_SET,
        Msg {
            message_id: "ab-cmd-keynote-set-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-keynote-set-description",
        }
        .message_id,
        set,
    ))?;
    registry.register(CommandSpec::new(
        KEYNOTE_DELETE,
        Msg {
            message_id: "ab-cmd-keynote-delete-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-keynote-delete-description",
        }
        .message_id,
        delete,
    ))
}
