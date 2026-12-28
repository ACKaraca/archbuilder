//! `archbuilder.title_block.set_logo`: gives a title block type a PNG or JPEG file as its logo. The
//! document keeps the file, so it opens without it.

use arc_base::Result;
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry};
use arc_doc::{FieldPath, GeometryBytes, Value};
use archbuilder_model::title_block::MAX_LOGO;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The identifier of the command.
pub const TITLE_BLOCK_SET_LOGO: &str = "archbuilder.title_block.set_logo";

/// Parameters of `archbuilder.title_block.set_logo`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetLogo {
    /// The title block type: its identifier or its name.
    #[schemars(length(min = 1, max = 256))]
    pub title_block: String,
    /// The picture (`.png` or `.jpg`).
    pub path: String,
}

/// The title block type that got a logo.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LogoSet {
    /// The type.
    pub title_block: IdParam,
}

fn set(ctx: &mut Context<'_>, p: SetLogo) -> Result<LogoSet> {
    let id = archbuilder_commands::title_block::find(ctx.snapshot(), &p.title_block)?;
    let file = crate::material::picture_file(ctx, &p.path, MAX_LOGO)?;
    let logo = Value::Geometry(GeometryBytes(file));
    ctx.txn()?.modify(id, FieldPath::new("logo"), Some(logo))?;
    Ok(LogoSet {
        title_block: IdParam(id),
    })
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
            TITLE_BLOCK_SET_LOGO,
            Msg {
                message_id: "ab-cmd-title-block-set-logo-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-title-block-set-logo-description",
            }
            .message_id,
            set,
        )
        .with_permissions([Permission::Read, Permission::Edit, Permission::FileRead]),
    )
}
