//! `archbuilder.room.set_heating` lays warm water pipes in the floors of rooms
//! ([`archbuilder_model::floor_heating`]) or takes them out.

use arc_base::{Dimension, Error, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use arc_doc::{FieldPath, Value};
use archbuilder_model::floor_heating::Heating;
use archbuilder_model::spatial;
use archbuilder_model::types::{self, ROOM};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::structure::ensure_valid;

/// Identifier of the command.
pub const SET_HEATING: &str = "archbuilder.room.set_heating";

struct Message {
    message_id: &'static str,
}

/// Parameters of `archbuilder.room.set_heating`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetHeating {
    /// The rooms; the selected ones when absent.
    #[serde(default)]
    pub rooms: Option<Vec<IdParam>>,
    /// The distance between pipes; without it the floors have none.
    #[serde(default)]
    pub spacing: Option<QuantityParam>,
    /// The distance of the outer pipes from the walls; 10 cm when absent.
    #[serde(default)]
    pub margin: Option<QuantityParam>,
    /// The outer diameter of the pipe; 16 mm when absent.
    #[serde(default)]
    pub pipe: Option<QuantityParam>,
    /// The temperature of the water on its way out, in °C; 40 when absent.
    #[serde(default)]
    pub water: Option<f64>,
    /// How much colder it comes back, in kelvin; 5 when absent.
    #[serde(default)]
    pub drop: Option<f64>,
    /// The resistance of the covering on the floor, in m²K/W; 0.05 when absent.
    #[serde(default)]
    pub cover: Option<f64>,
    /// The longest a circuit may be; 100 m when absent.
    #[serde(default)]
    pub longest: Option<QuantityParam>,
    /// Where the manifold is in the plan.
    #[serde(default)]
    pub manifold: Option<[f64; 2]>,
}

/// What `archbuilder.room.set_heating` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SetHeatingResult {
    /// The rooms.
    pub rooms: usize,
}

fn invalid() -> Error {
    Error::new(PARAMS_INVALID)
}

fn set_heating(ctx: &mut Context<'_>, p: SetHeating) -> Result<SetHeatingResult> {
    let rooms = crate::tiling::meant(ctx, p.rooms.as_ref(), ROOM)?;
    if rooms.is_empty() {
        return Err(invalid());
    }
    let length = |q: Option<&QuantityParam>, usual: f64| {
        q.map_or(Ok(usual), |q| {
            ctx.quantity(q, Dimension::LENGTH).map(|q| q.value())
        })
    };
    let value = match &p.spacing {
        Some(spacing) => {
            let usual = Heating::default();
            let made = Heating {
                spacing: length(Some(spacing), usual.spacing)?,
                margin: length(p.margin.as_ref(), usual.margin)?,
                pipe: length(p.pipe.as_ref(), usual.pipe)?,
                water: p.water.unwrap_or(usual.water),
                drop: p.drop.unwrap_or(usual.drop),
                cover: p.cover.unwrap_or(usual.cover),
                longest: length(p.longest.as_ref(), usual.longest)?,
                manifold: p.manifold,
            };
            if !made.valid() {
                return Err(invalid());
            }
            let text = serde_json::to_string(&made).map_err(|_| invalid())?;
            Some(Value::String(text))
        }
        None => None,
    };
    for id in &rooms {
        let kept = spatial::get(ctx.snapshot(), *id)
            .and_then(|o| o.values.get(types::room::HEATING).cloned());
        if kept.as_ref() != Some(&value) {
            ctx.txn()?
                .modify(*id, FieldPath::new("heating"), value.clone())?;
        }
    }
    ensure_valid(ctx)?;
    Ok(SetHeatingResult { rooms: rooms.len() })
}

/// Registers the command.
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Message {
        message_id: "ab-cmd-room-set-heating-label",
    };
    let description = Message {
        message_id: "ab-cmd-room-set-heating-description",
    };
    registry.register(CommandSpec::new(
        SET_HEATING,
        label.message_id,
        description.message_id,
        set_heating,
    ))
}
