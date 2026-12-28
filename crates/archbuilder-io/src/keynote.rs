//! The keynotes of the project as a text file, a line for each with its key, text and group
//! parted by tabs: `archbuilder.keynote.import` and `archbuilder.keynote.export`.

use std::io::Read as _;
use std::path::Path;

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, Permission, Registry, UndoBehavior};
use archbuilder_commands::export_file;
use archbuilder_commands::keynote::{KeynotesKept, keep};
use archbuilder_model::keynote::{self, MAX_BYTES};
use schemars::JsonSchema;
use serde::Deserialize;

/// The identifier of the command that reads keynotes from a file.
pub const KEYNOTE_IMPORT: &str = "archbuilder.keynote.import";
/// The identifier of the command that writes the keynotes to a file.
pub const KEYNOTE_EXPORT: &str = "archbuilder.keynote.export";

/// Parameters of both commands.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KeynoteFile {
    /// The text file.
    pub path: String,
}

fn import(ctx: &mut Context<'_>, p: KeynoteFile) -> Result<KeynotesKept> {
    ctx.checkpoint()?;
    let mut text = String::new();
    ctx.open_read(Path::new(&p.path))?
        .take(MAX_BYTES)
        .read_to_string(&mut text)
        .map_err(|e| Error::new(arc_command::error::codes::PATH_IO).with_source(e))?;
    let read = keynote::read(&text);
    if read.is_empty() || !keynote::sound(&read) {
        return Err(Error::new(crate::error::codes::KEYNOTE_FILE));
    }
    // A keynote the file does not have stays: drawings may show its key.
    let mut notes = keynote::all(ctx.snapshot());
    notes.retain(|n| read.iter().all(|r| r.key != n.key));
    notes.extend(read);
    keep(ctx, notes)
}

fn export(ctx: &mut Context<'_>, p: KeynoteFile) -> Result<KeynotesKept> {
    ctx.checkpoint()?;
    let notes = keynote::all(ctx.snapshot());
    export_file::write(ctx, Path::new(&p.path), keynote::write(&notes).as_bytes())?;
    Ok(KeynotesKept { notes: notes.len() })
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
    registry.register(
        CommandSpec::new(
            KEYNOTE_IMPORT,
            Msg {
                message_id: "ab-cmd-keynote-import-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-keynote-import-description",
            }
            .message_id,
            import,
        )
        .with_permissions([Permission::Read, Permission::Edit, Permission::FileRead]),
    )?;
    registry.register(
        CommandSpec::new(
            KEYNOTE_EXPORT,
            Msg {
                message_id: "ab-cmd-keynote-export-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-keynote-export-description",
            }
            .message_id,
            export,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileWrite]),
    )
}
