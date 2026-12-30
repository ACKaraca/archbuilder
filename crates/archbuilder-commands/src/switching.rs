//! Switches and their lamps ([`archbuilder_model::switching`]): `archbuilder.switch.link` says
//! which switch turns on which lamps, `archbuilder.switch.lay_out` gives every lamp of a room a
//! switch, and `archbuilder.switch.report` tells what is linked.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::Snapshot;
use archbuilder_model::electric::{self, Settings};
use archbuilder_model::family::loaded::Component;
use archbuilder_model::spatial;
use archbuilder_model::switching::{self, HEIGHT, Plan};
use archbuilder_model::types::STOREY;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::electric::keep;
use crate::error::codes;
use crate::family_project::{LoadLibrary, load_library};
use crate::fire_water::{against, place};
use crate::structure::ensure_valid;

/// The identifier of the query of the switches and their lamps.
pub const SWITCH_REPORT: &str = "archbuilder.switch.report";
/// The identifier of the command that links switches and lamps.
pub const SWITCH_LINK: &str = "archbuilder.switch.link";
/// The identifier of the command that gives every lamp a switch.
pub const SWITCH_LAY_OUT: &str = "archbuilder.switch.lay_out";

/// The width and depth of a switch, in meters.
const SIZE: [f64; 2] = [0.08, 0.04];

/// Parameters of `archbuilder.switch.link`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Link {
    /// The switches and the lamps; else those of the selection.
    pub objects: Option<Vec<IdParam>>,
    /// Frees the switches of their lamps instead.
    pub free: bool,
}

/// Parameters of `archbuilder.switch.lay_out`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct LayOut {
    /// The storeys; all when absent.
    pub storeys: Option<Vec<IdParam>>,
}

/// No parameters.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct NoParams {}

/// What the commands that link return.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct Linked {
    /// The new switches.
    pub components: Vec<IdParam>,
    /// How many switches turn on other lamps than before.
    pub switches: usize,
    /// The rooms with lamps but no door to hang a switch at.
    pub left: Vec<IdParam>,
}

/// A switch.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SwitchReport {
    /// The component.
    pub switch: IdParam,
    /// The letter of its lamps on its storey; empty without lamps.
    pub letter: String,
    /// The lamps it turns on.
    pub lamps: Vec<IdParam>,
}

/// The switches of a storey.
#[derive(Debug, Serialize, JsonSchema)]
pub struct StoreySwitches {
    /// The storey.
    pub storey: IdParam,
    /// Its name.
    pub name: String,
    /// Its switches.
    pub switches: Vec<SwitchReport>,
    /// Its lamps no switch turns on.
    pub dark: Vec<IdParam>,
}

/// What `archbuilder.switch.report` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SwitchesReport {
    /// The storeys with switches or lamps.
    pub storeys: Vec<StoreySwitches>,
}

fn ids(list: impl IntoIterator<Item = ObjectId>) -> Vec<IdParam> {
    list.into_iter().map(IdParam).collect()
}

fn report(snapshot: &Snapshot) -> SwitchesReport {
    let storeys = switching::report(snapshot).into_iter().map(|s| {
        let switches = s.switches.into_iter().map(|w| SwitchReport {
            switch: IdParam(w.id),
            letter: w.letter,
            lamps: ids(w.lamps),
        });
        StoreySwitches {
            storey: IdParam(s.id),
            name: s.name,
            switches: switches.collect(),
            dark: ids(s.dark),
        }
    });
    SwitchesReport {
        storeys: storeys.collect(),
    }
}

/// Adds `lamps` to those of the switch `id`; whether there was a new one.
fn add(settings: &mut Settings, id: ObjectId, lamps: &[ObjectId]) -> bool {
    let mine = settings.switches.entry(id.to_string()).or_default();
    let before = mine.len();
    mine.extend(lamps.iter().map(ToString::to_string));
    mine.len() > before
}

fn link(ctx: &mut Context<'_>, p: Link) -> Result<Linked> {
    let snapshot = ctx.snapshot().clone();
    let given: Vec<ObjectId> = match p.objects {
        Some(list) => list.into_iter().map(|i| i.0).collect(),
        None => ctx.selection().to_vec(),
    };
    let (mut switches, mut lamps) = (Vec::new(), BTreeSet::new());
    for id in given.into_iter().take(crate::modify::MAX_OBJECTS) {
        let Some(c) = spatial::get(&snapshot, id).and_then(|o| Component::of(&o)) else {
            continue;
        };
        if switching::is_switch(&snapshot, &c) {
            switches.push(id);
        } else if electric::is_lamp(&snapshot, &c) {
            lamps.insert(id.to_string());
        }
    }
    if switches.is_empty() || (lamps.is_empty() && !p.free) {
        return Err(Error::new(codes::SWITCH_CHOOSE));
    }
    let before = Settings::of(&snapshot);
    let mut new = before.clone();
    for id in &switches {
        if p.free {
            new.switches.remove(&id.to_string());
        } else {
            new.switches.insert(id.to_string(), lamps.clone());
        }
    }
    let changed = keep(ctx, &before, new)?;
    ensure_valid(ctx)?;
    Ok(Linked {
        switches: if changed { switches.len() } else { 0 },
        ..Linked::default()
    })
}

fn lay_out(ctx: &mut Context<'_>, p: LayOut) -> Result<Linked> {
    let snapshot = ctx.snapshot().clone();
    let asked: Vec<ObjectId> = p.storeys.iter().flatten().map(|id| id.0).collect();
    let plans: Vec<Plan> = spatial::objects(&snapshot, STOREY)
        .iter()
        .filter(|s| asked.is_empty() || asked.contains(&s.id))
        .map(|s| switching::plan(&snapshot, s.id))
        .collect();
    let mut out = Linked {
        left: ids(plans.iter().flat_map(|p| p.left.clone())),
        ..Linked::default()
    };
    if plans
        .iter()
        .all(|p| p.seats.is_empty() && p.links.is_empty())
    {
        return Err(Error::new(codes::SWITCH_NOTHING));
    }
    let before = Settings::of(&snapshot);
    let mut new = before.clone();
    if plans.iter().any(|p| !p.seats.is_empty()) {
        let library = LoadLibrary {
            category: None,
            families: vec!["light_switch".to_owned()],
        };
        let kind = load_library(ctx, library)?
            .families
            .iter()
            .find_map(|f| f.types.first().map(|t| t.id.0))
            .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        for seat in plans.iter().flat_map(|p| &p.seats) {
            ctx.checkpoint()?;
            let (at, turn) = against(seat.at, seat.inward, SIZE[1]);
            let to = (at, turn, HEIGHT);
            let id = place(ctx, seat.storey, kind, to, SIZE, BTreeMap::new())?;
            add(&mut new, id, &seat.lamps);
            out.components.push(IdParam(id));
        }
        out.switches = out.components.len();
    }
    for (id, lamps) in plans.iter().flat_map(|p| &p.links) {
        out.switches += usize::from(add(&mut new, *id, lamps));
    }
    keep(ctx, &before, new)?;
    ensure_valid(ctx)?;
    Ok(out)
}

struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Msg {
        message_id: "ab-cmd-switch-report-label",
    };
    let description = Msg {
        message_id: "ab-cmd-switch-report-description",
    };
    registry.register(
        CommandSpec::new(
            SWITCH_REPORT,
            label.message_id,
            description.message_id,
            |ctx: &mut Context<'_>, _: NoParams| Ok(report(ctx.snapshot())),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    let label = Msg {
        message_id: "ab-cmd-switch-link-label",
    };
    let description = Msg {
        message_id: "ab-cmd-switch-link-description",
    };
    registry.register(CommandSpec::new(
        SWITCH_LINK,
        label.message_id,
        description.message_id,
        link,
    ))?;
    let label = Msg {
        message_id: "ab-cmd-switch-lay-out-label",
    };
    let description = Msg {
        message_id: "ab-cmd-switch-lay-out-description",
    };
    registry.register(CommandSpec::new(
        SWITCH_LAY_OUT,
        label.message_id,
        description.message_id,
        lay_out,
    ))
}
