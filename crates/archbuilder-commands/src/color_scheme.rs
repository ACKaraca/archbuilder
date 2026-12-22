//! `archbuilder.view.color_rooms`: colours the rooms of a plan view by name or department.

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use archbuilder_model::color_scheme::{self, By};
use archbuilder_model::{spatial, view};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;

/// The identifier of the colour scheme command.
pub const VIEW_COLOR_ROOMS: &str = "archbuilder.view.color_rooms";

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Parameters of `archbuilder.view.color_rooms`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ColorRooms {
    /// The plan view; else the one shown, else the plan of the storey.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// `name`, `department` or `none`; absent steps through none, name and department.
    #[serde(default)]
    #[schemars(length(max = 16))]
    pub by: Option<String>,
}

/// One line of the legend.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LegendLine {
    /// The value the rooms share.
    pub value: String,
    /// Their colour as red, green and blue from 0 to 1.
    pub color: [f32; 3],
    /// How many rooms have it.
    pub rooms: usize,
}

/// What `archbuilder.view.color_rooms` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Colored {
    /// The view written.
    pub view: IdParam,
    /// The scheme now shown: `name`, `department` or `none`.
    pub by: String,
    /// The legend of the view's storey.
    pub legend: Vec<LegendLine>,
}

fn color_rooms(ctx: &mut Context<'_>, p: ColorRooms) -> Result<Colored> {
    let id = crate::sun::view_of(ctx, p.view)?;
    let old = color_scheme::of_view(ctx.txn()?.snapshot(), id);
    let by = match p.by.as_deref() {
        None => match old {
            None => Some(By::Name),
            Some(By::Name) => Some(By::Department),
            Some(By::Department) => None,
        },
        Some("none") => None,
        Some(word) => Some(By::parse(word).ok_or_else(|| Error::new(codes::VALUE_INVALID))?),
    };
    crate::view::set_setting(ctx, id, color_scheme::VIEW_SETTING, by.map(By::word))?;
    let snapshot = ctx.txn()?.snapshot();
    let storey = spatial::get(snapshot, id)
        .and_then(|o| view::levels_of(snapshot, &o))
        .map(|(storey, _, _)| storey);
    let legend = by
        .zip(storey)
        .map(|(by, storey)| color_scheme::legend(snapshot, storey, by))
        .unwrap_or_default();
    Ok(Colored {
        view: IdParam(id),
        by: by.map_or("none", By::word).to_owned(),
        legend: legend
            .into_iter()
            .map(|e| LegendLine {
                value: e.value,
                color: [e.color.r, e.color.g, e.color.b],
                rooms: e.rooms.len(),
            })
            .collect(),
    })
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        VIEW_COLOR_ROOMS,
        Msg {
            message_id: "ab-cmd-view-color-rooms-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-view-color-rooms-description",
        }
        .message_id,
        color_rooms,
    ))
}
