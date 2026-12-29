//! `archbuilder.precast.divide`: how walls and floors are divided into precast panels
//! ([`archbuilder_model::precast`]).

use arc_base::{Dimension, Error, ObjectId, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use arc_doc::{FieldPath, Value};
use archbuilder_model::clt::Layup;
use archbuilder_model::precast::{self, Rules};
use archbuilder_model::spatial;
use archbuilder_model::types::{FLOOR, WALL};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::structure::ensure_valid;

/// Divides walls and floors into precast panels.
pub const DIVIDE: &str = "archbuilder.precast.divide";

/// Parameters of [`DIVIDE`].
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Divide {
    /// The walls and floors; the selected ones when absent.
    #[serde(default)]
    pub hosts: Option<Vec<IdParam>>,
    /// The longest panel along a wall, or the width of the strips of a floor; without it the
    /// elements are cast in place again.
    #[serde(default)]
    pub width: Option<QuantityParam>,
    /// The longest strip of a floor; 12 m when absent.
    #[serde(default)]
    pub length: Option<QuantityParam>,
    /// The width of the joints; 2 cm when absent.
    #[serde(default)]
    pub joint: Option<QuantityParam>,
    /// Whether the strips of a floor run over its longer side instead of the shorter.
    #[serde(default)]
    pub turned: bool,
    /// The lamellas of panels of cross-laminated timber in millimeters from face to face, such as
    /// 40, 20, 40; the panels are of the concrete of the element when absent.
    #[serde(default)]
    pub lamellas: Option<Vec<u8>>,
}

/// What [`DIVIDE`] returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Divided {
    /// The walls and floors.
    pub hosts: usize,
    /// How many panels they have.
    pub panels: usize,
    /// The heaviest panel, in kilograms.
    pub heaviest: f64,
    /// The hosts that cannot be divided and stay as they are.
    pub skipped: Vec<IdParam>,
}

fn divide(ctx: &mut Context<'_>, p: Divide) -> Result<Divided> {
    let is = |id: ObjectId| {
        let kind = spatial::type_of(ctx.snapshot(), id);
        matches!(kind.as_deref(), Some(WALL | FLOOR))
    };
    let hosts: Vec<ObjectId> = match &p.hosts {
        Some(ids) if ids.iter().all(|i| is(i.0)) => ids.iter().map(|i| i.0).collect(),
        Some(_) => return Err(Error::new(PARAMS_INVALID)),
        None => ctx.selection().iter().copied().filter(|i| is(*i)).collect(),
    };
    if hosts.is_empty() {
        return Err(Error::new(codes::PRECAST_NO_HOST));
    }
    let of = |q: Option<&QuantityParam>, usual: f64| match q {
        Some(q) => ctx.quantity(q, Dimension::LENGTH).map(|q| q.value()),
        None => Ok(usual),
    };
    let lamellas = match &p.lamellas {
        Some(l) => Layup::new(l).ok_or_else(|| Error::new(PARAMS_INVALID))?,
        None => Layup::default(),
    };
    let text = if p.width.is_some() {
        let rules = Rules {
            width: of(p.width.as_ref(), 0.0)?,
            length: of(p.length.as_ref(), 12.0)?,
            joint: of(p.joint.as_ref(), 0.02)?,
            turned: p.turned,
            lamellas,
        };
        if !rules.valid() {
            return Err(Error::new(PARAMS_INVALID));
        }
        let text = serde_json::to_string(&rules).map_err(|_| Error::new(PARAMS_INVALID))?;
        Some(Value::String(text))
    } else {
        None
    };
    let before: Vec<Option<Value>> = hosts
        .iter()
        .map(|id| {
            let object = spatial::get(ctx.snapshot(), *id)?;
            let kept = precast::of(ctx.snapshot(), &object)?;
            serde_json::to_string(&kept).ok().map(Value::String)
        })
        .collect();
    for id in &hosts {
        ctx.txn()?
            .modify(*id, FieldPath::new("precast"), text.clone())?;
    }
    let mut out = Divided {
        hosts: 0,
        panels: 0,
        heaviest: 0.0,
        skipped: Vec::new(),
    };
    if text.is_none() {
        out.hosts = hosts.len();
    } else {
        // Every panel of a corner depends on what the walls beside it are, so they are marked first.
        let made = ctx.txn()?.snapshot().clone();
        for (id, before) in hosts.into_iter().zip(before) {
            let Some(object) = spatial::get(&made, id) else {
                continue;
            };
            let panels = precast::panels(&made, &object);
            if panels.is_empty() {
                out.skipped.push(IdParam(id));
                ctx.txn()?.modify(id, FieldPath::new("precast"), before)?;
                continue;
            }
            out.hosts += 1;
            out.panels += panels.len();
            out.heaviest = panels.iter().map(|p| p.mass).fold(out.heaviest, f64::max);
        }
        if out.hosts == 0 {
            return Err(Error::new(codes::PRECAST_NO_HOST));
        }
    }
    ensure_valid(ctx)?;
    Ok(out)
}

struct Msg {
    message_id: &'static str,
}

/// Registers the command of this module.
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Msg {
        message_id: "ab-cmd-precast-divide-label",
    };
    let description = Msg {
        message_id: "ab-cmd-precast-divide-description",
    };
    registry.register(CommandSpec::new(
        DIVIDE,
        label.message_id,
        description.message_id,
        divide,
    ))
}
