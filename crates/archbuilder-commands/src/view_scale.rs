//! The scale of a view and the scales a project keeps: `archbuilder.view.set_scale` sets the scale
//! of a view and keeps one the project does not offer, in one step, and
//! `archbuilder.view.forget_scale` takes a kept one off the list.

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::{FieldPath, Value};
use archbuilder_model::types::VIEW_SCALE_RANGE;
use archbuilder_model::view::{MAX_CUSTOM_SCALES, SCALES, custom_scales};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::error::codes;
use crate::structure::ensure_valid;
use crate::view::ViewMade;

/// The identifier of the set-scale command.
pub const VIEW_SET_SCALE: &str = "archbuilder.view.set_scale";
/// The identifier of the forget-scale command.
pub const VIEW_FORGET_SCALE: &str = "archbuilder.view.forget_scale";

/// Parameters of `archbuilder.view.set_scale`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetScale {
    /// The view, or a storey for its default view.
    pub view: IdParam,
    /// The scale denominator (100 is 1:100), kept to three decimals.
    #[schemars(range(min = 1.0, max = 10000.0))]
    pub scale: f64,
}

/// Parameters of `archbuilder.view.forget_scale`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ForgetScale {
    /// The kept scale denominator.
    pub scale: f64,
}

fn write(ctx: &mut Context<'_>, scales: &[f64]) -> Result<()> {
    let project = crate::project::project_of(ctx.snapshot())?;
    let text: Vec<String> = scales.iter().map(ToString::to_string).collect();
    let value = (!text.is_empty()).then(|| Value::String(text.join(";")));
    ctx.txn()?
        .modify(project, FieldPath::new("view_scales"), value)?;
    Ok(())
}

fn set_scale(ctx: &mut Context<'_>, p: SetScale) -> Result<ViewMade> {
    let scale = (p.scale * 1000.0).round() / 1000.0;
    if !(VIEW_SCALE_RANGE.0..=VIEW_SCALE_RANGE.1).contains(&scale) {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    let view = crate::view::real_view(ctx, p.view.0)?;
    crate::structure::set_property(
        ctx,
        crate::structure::SetProperty {
            objects: vec![IdParam(view)],
            field: "scale".to_owned(),
            value: scale.into(),
            change: None,
        },
    )?;
    let mut kept = custom_scales(ctx.snapshot());
    // A full list keeps what it has; the view still takes the scale.
    if !SCALES.contains(&scale) && !kept.contains(&scale) && kept.len() < MAX_CUSTOM_SCALES {
        kept.push(scale);
        kept.sort_by(f64::total_cmp);
        write(ctx, &kept)?;
    }
    ensure_valid(ctx)?;
    Ok(ViewMade {
        view: IdParam(view),
    })
}

fn forget_scale(ctx: &mut Context<'_>, p: ForgetScale) -> Result<()> {
    let mut kept = custom_scales(ctx.snapshot());
    let before = kept.len();
    kept.retain(|s| (s - p.scale).abs() > 1.0e-9);
    if kept.len() == before {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    write(ctx, &kept)?;
    ensure_valid(ctx)
}

/// A message of the catalog, named by identifier.
struct Message {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        VIEW_SET_SCALE,
        Message {
            message_id: "ab-cmd-view-set-scale-label",
        }
        .message_id,
        Message {
            message_id: "ab-cmd-view-set-scale-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, p: SetScale| set_scale(ctx, p),
    ))?;
    registry.register(CommandSpec::new(
        VIEW_FORGET_SCALE,
        Message {
            message_id: "ab-cmd-view-forget-scale-label",
        }
        .message_id,
        Message {
            message_id: "ab-cmd-view-forget-scale-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, p: ForgetScale| forget_scale(ctx, p),
    ))
}
