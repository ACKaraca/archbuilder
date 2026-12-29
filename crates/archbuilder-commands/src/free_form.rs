//! Free forms: a mass is pulled out or pushed in at places on its body, and panels cover it.
//!
//! `archbuilder.mass.pull` moves one place and bends the body around it along;
//! `archbuilder.mass.panels` lays, changes or takes off the panels. Both change the mass only: the
//! panels, floors and members that lie on it follow.

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use arc_doc::{FieldPath, Object};
use archbuilder_model::mass::{self, MAX_PULLS, Mass, Pull};
use archbuilder_model::panels::{self, Panels, Pattern};
use archbuilder_model::spatial;
use archbuilder_model::types::MASS;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::structure::{ensure_valid, expect};

/// The identifier of the command that pulls a mass at a place.
pub const MASS_PULL: &str = "archbuilder.mass.pull";
/// The identifier of the command that lays panels on a mass.
pub const MASS_PANELS: &str = "archbuilder.mass.panels";

/// Two pulls nearer than this take the same place, in meters.
const SAME: f64 = 0.01;

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Parameters of `archbuilder.mass.pull`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PullMass {
    /// The mass.
    pub mass: IdParam,
    /// The place `[x, y, z]` in meters on the body as it is without pulls. A pull already there is
    /// replaced. With `clear` it may be left out.
    #[serde(default)]
    pub at: Option<[f64; 3]>,
    /// How far it is moved, `[x, y, z]` in meters; nothing takes the pull at the place off.
    #[serde(default)]
    pub by: Option<[f64; 3]>,
    /// How far around the place the body bends along (a bare number is meters); half of the
    /// largest size of the mass when absent.
    #[serde(default)]
    pub reach: Option<QuantityParam>,
    /// Whether every pull there was is taken off first.
    #[serde(default)]
    pub clear: bool,
}

/// What `archbuilder.mass.pull` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct MassPulled {
    /// The mass.
    pub mass: IdParam,
    /// How many places are pulled now.
    pub pulls: usize,
    /// The volume of the body, in cubic meters.
    pub volume: f64,
    /// The highest place of the body, in meters above the project's zero.
    pub top: f64,
}

fn mass_of(ctx: &Context<'_>, id: &IdParam) -> Result<(Object, Mass)> {
    let object = expect(ctx.snapshot(), id.0, MASS)?;
    let mass = Mass::from_values(&object.values).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    Ok((object, mass))
}

fn pull_mass(ctx: &mut Context<'_>, p: PullMass) -> Result<MassPulled> {
    let invalid = || Error::new(codes::VALUE_INVALID);
    let (object, mut mass) = mass_of(ctx, &p.mass)?;
    if p.clear {
        mass.pulls.clear();
    }
    if let Some([x, y, z]) = p.at {
        let at = [x, y, z - mass::base(ctx.snapshot(), &object, &mass)];
        let by = p.by.unwrap_or_default();
        let there = |pull: &Pull| {
            let d2: f64 = (0..3).map(|k| (pull.at[k] - at[k]).powi(2)).sum();
            d2 < SAME * SAME
        };
        let before = mass.pulls.iter().position(there);
        let reach = match &p.reach {
            Some(q) => crate::length(ctx, q)?.value(),
            None => before.map_or_else(|| mass.usual_reach(), |k| mass.pulls[k].reach),
        };
        let pull = Pull { at, by, reach };
        if !pull.valid() {
            return Err(invalid());
        }
        match (before, by == [0.0; 3]) {
            (Some(k), true) => {
                mass.pulls.remove(k);
            }
            (Some(k), false) => mass.pulls[k] = pull,
            (None, true) => {}
            (None, false) => mass.pulls.push(pull),
        }
        if mass.pulls.len() > MAX_PULLS {
            return Err(invalid());
        }
    } else if !p.clear {
        return Err(invalid());
    }
    ctx.txn()?.modify(
        object.id,
        FieldPath::new("pulls"),
        mass::pulls_value(&mass.pulls),
    )?;
    ensure_valid(ctx)?;
    let snapshot = ctx.txn()?.snapshot();
    let volume = spatial::get(snapshot, object.id)
        .and_then(|o| mass::volume(snapshot, &o))
        .unwrap_or(0.0);
    let top = mass::base(snapshot, &object, &mass) + mass.extent().1;
    Ok(MassPulled {
        mass: p.mass,
        pulls: mass.pulls.len(),
        volume,
        top,
    })
}

/// How panels lie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PatternParam {
    /// One over the other.
    Grid,
    /// Every second row moved by half a panel.
    Shifted,
    /// Standing on their corners.
    Diamond,
    /// Each cell cut into two triangles, which are always flat.
    Triangle,
}

impl From<PatternParam> for Pattern {
    fn from(p: PatternParam) -> Self {
        match p {
            PatternParam::Grid => Self::Grid,
            PatternParam::Shifted => Self::Shifted,
            PatternParam::Diamond => Self::Diamond,
            PatternParam::Triangle => Self::Triangle,
        }
    }
}

/// Parameters of `archbuilder.mass.panels`. What is left out stays as it is.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PanelMass {
    /// The mass.
    pub mass: IdParam,
    /// The most a panel is wide (a bare number is meters).
    #[serde(default)]
    pub width: Option<QuantityParam>,
    /// The most a panel is high.
    #[serde(default)]
    pub height: Option<QuantityParam>,
    /// How the panels lie.
    #[serde(default)]
    pub pattern: Option<PatternParam>,
    /// The joint between two panels.
    #[serde(default)]
    pub joint: Option<QuantityParam>,
    /// How thick a panel is.
    #[serde(default)]
    pub depth: Option<QuantityParam>,
    /// The name of the material.
    #[serde(default)]
    #[schemars(length(max = 128))]
    pub material: Option<String>,
    /// Whether the top has panels too.
    #[serde(default)]
    pub top: Option<bool>,
    /// Takes the panels off.
    #[serde(default)]
    pub remove: bool,
}

/// What `archbuilder.mass.panels` returns.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct MassPaneled {
    /// How many panels there are.
    pub panels: usize,
    /// Of how many kinds with the same sides.
    pub kinds: usize,
    /// Their area without the joints, in square meters.
    pub area: f64,
    /// How far the corners of the most warped one are off its plane, in meters.
    pub warp: f64,
}

fn panel_mass(ctx: &mut Context<'_>, p: PanelMass) -> Result<MassPaneled> {
    let (object, mass) = mass_of(ctx, &p.mass)?;
    if mass.void {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    let panels = if p.remove {
        None
    } else {
        let mut panels = mass.panels.clone().unwrap_or_default();
        for (value, to) in [
            (&p.width, &mut panels.width),
            (&p.height, &mut panels.height),
            (&p.joint, &mut panels.joint),
            (&p.depth, &mut panels.depth),
        ] {
            if let Some(q) = value {
                *to = crate::length(ctx, q)?.value();
            }
        }
        if let Some(pattern) = p.pattern {
            panels.pattern = pattern.into();
        }
        if let Some(material) = p.material {
            panels.material = material;
        }
        panels.top = p.top.unwrap_or(panels.top);
        // A cut off grid would leave part of the body bare without a word.
        if !panels.valid() || panels::cells(&mass, 0.0, &panels).len() >= panels::MAX_PANELS {
            return Err(Error::new(codes::VALUE_INVALID));
        }
        Some(panels)
    };
    ctx.txn()?.modify(
        object.id,
        FieldPath::new("panels"),
        panels.as_ref().and_then(Panels::value),
    )?;
    ensure_valid(ctx)?;
    let snapshot = ctx.txn()?.snapshot();
    let Some(object) = spatial::get(snapshot, object.id) else {
        return Ok(MassPaneled::default());
    };
    let kinds = panels::kinds(snapshot, &object);
    let made = panels::of(snapshot, &object);
    Ok(MassPaneled {
        panels: made.len(),
        kinds: kinds.len(),
        area: made.iter().map(panels::Cell::area).sum(),
        warp: kinds.iter().map(|k| k.warp).fold(0.0, f64::max),
    })
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        MASS_PULL,
        Msg {
            message_id: "ab-cmd-mass-pull-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-mass-pull-description",
        }
        .message_id,
        pull_mass,
    ))?;
    registry.register(CommandSpec::new(
        MASS_PANELS,
        Msg {
            message_id: "ab-cmd-mass-panels-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-mass-panels-description",
        }
        .message_id,
        panel_mass,
    ))
}
