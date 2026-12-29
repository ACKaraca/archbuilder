//! `archbuilder.cad_layers.set`: the layers of the project's DXF and DWG files.

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, Registry};
use arc_doc::{FieldPath, Value};
use archbuilder_commands::run::project;
use archbuilder_commands::structure::ensure_valid;
use archbuilder_model::cad_layers::{Layers, USUAL};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::issue::Msg;

/// The identifier of the command that puts a part of the drawings on a layer.
pub const CAD_LAYERS_SET: &str = "archbuilder.cad_layers.set";

/// Parameters of `archbuilder.cad_layers.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetLayer {
    /// The part of the drawings: `wall`, `floor`, `roof`, `ceiling`, `door`, `window`, `stair`,
    /// `ramp`, `railing`, `opening`, `room`, `component`, `column`, `framing`, `connection`,
    /// `foundation`, `rebar`, `duct`, `pipe`, `electrical`, `site`, `grid`, `annotation`, `sheet`
    /// or `other`; every part without one.
    #[serde(default)]
    pub part: Option<String>,
    /// The name of the layer; the usual one without it.
    #[serde(default)]
    #[schemars(length(min = 1, max = 100))]
    pub layer: Option<String>,
    /// The color of the layer as an index of the color table of the format, 1 to 255; the usual
    /// one without it.
    #[serde(default)]
    #[schemars(range(min = 1, max = 255))]
    pub color: Option<i16>,
}

/// One layer of the files.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PartLayer {
    /// The part of the drawings.
    pub part: String,
    /// The layer it goes to.
    pub layer: String,
    /// The color of the layer.
    pub color: i16,
}

fn set(ctx: &mut Context<'_>, p: SetLayer) -> Result<Vec<PartLayer>> {
    let invalid = || Error::new(arc_command::error::codes::PARAMS_INVALID);
    let mut layers = Layers::of(ctx.snapshot());
    match &p.part {
        Some(part) => {
            let (key, usual, color) = USUAL
                .iter()
                .find(|(key, ..)| key == part)
                .ok_or_else(invalid)?;
            let name = p
                .layer
                .map_or_else(|| (*usual).to_owned(), |l| l.trim().to_owned());
            if !layers.set(key, name, p.color.unwrap_or(*color)) {
                return Err(invalid());
            }
        }
        None if p.layer.is_none() && p.color.is_none() => layers = Layers::default(),
        None => return Err(invalid()),
    }
    let id = project(ctx.snapshot())?;
    let text = layers.to_text().map(Value::String);
    ctx.txn()?.modify(id, FieldPath::new("cad_layers"), text)?;
    ensure_valid(ctx)?;
    Ok(USUAL
        .iter()
        .map(|(key, ..)| {
            let (layer, color) = layers.get(key);
            PartLayer {
                part: (*key).to_owned(),
                layer: layer.to_owned(),
                color,
            }
        })
        .collect())
}

/// Registers the command of this module.
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        CAD_LAYERS_SET,
        Msg {
            message_id: "ab-io-command-cad-layers-label",
        }
        .message_id,
        Msg {
            message_id: "ab-io-command-cad-layers-description",
        }
        .message_id,
        set,
    ))
}
