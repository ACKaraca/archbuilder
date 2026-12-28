//! `archbuilder.material.set_picture`: gives a material a PNG or JPEG file as its texture. The
//! document keeps the file, so it opens without it.

use std::path::Path;

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry};
use arc_doc::{FieldPath, GeometryBytes, Value};
use archbuilder_model::texture::{MAX_FILE, Texture};
use archbuilder_model::underlay;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;

/// The identifier of the command.
pub const MATERIAL_SET_PICTURE: &str = "archbuilder.material.set_picture";

/// Parameters of `archbuilder.material.set_picture`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetPicture {
    /// The material: its identifier or its name.
    #[schemars(length(min = 1, max = 256))]
    pub material: String,
    /// The picture (`.png` or `.jpg`).
    pub path: String,
}

/// The material that got a picture.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PictureSet {
    /// The material.
    pub material: IdParam,
}

fn set(ctx: &mut Context<'_>, p: SetPicture) -> Result<PictureSet> {
    let id = archbuilder_commands::material::find(ctx.snapshot(), &p.material)?;
    let file = picture_file(ctx, &p.path, MAX_FILE)?;
    let txn = ctx.txn()?;
    let picture = Value::Geometry(GeometryBytes(file));
    txn.modify(id, FieldPath::new("picture"), Some(picture))?;
    let texture = Value::Enum(Texture::Picture.code());
    txn.modify(id, FieldPath::new("texture"), Some(texture))?;
    Ok(PictureSet {
        material: IdParam(id),
    })
}

/// The bytes of a file that is a picture of at most `most` bytes.
pub(crate) fn picture_file(ctx: &Context<'_>, path: &str, most: usize) -> Result<Vec<u8>> {
    let file = crate::underlay::content(ctx, Path::new(path))?;
    if file.len() > most || underlay::pixels(&file).is_none() {
        return Err(Error::new(codes::PICTURE_UNREADABLE));
    }
    Ok(file)
}

/// Registers the command.
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    struct Msg {
        message_id: &'static str,
    }
    registry.register(
        CommandSpec::new(
            MATERIAL_SET_PICTURE,
            Msg {
                message_id: "ab-cmd-material-set-picture-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-material-set-picture-description",
            }
            .message_id,
            set,
        )
        .with_permissions([Permission::Read, Permission::Edit, Permission::FileRead]),
    )
}
