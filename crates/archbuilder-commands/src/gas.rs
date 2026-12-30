//! The gas installation ([`archbuilder_model::gas`]): `archbuilder.gas.check` compares the
//! appliances, flues, ventilation openings, meters and pipes with the rules, and
//! `archbuilder.gas.complete` places the ventilation openings, detectors and flues that are
//! missing.

use std::collections::BTreeMap;

use arc_base::{Error, ObjectId, Result};
use arc_command::{
    CommandSpec, Context, IdParam, Permission, QuantityParam, Registry, UndoBehavior,
};
use arc_doc::Snapshot;
use archbuilder_model::expr::{Evaluated, Stored};
use archbuilder_model::gas::{self, DETECTOR_AT, Flue, Seat, TERMINAL_IN, VENT_AT};
use archbuilder_model::run::{Class, Domain, System};
use archbuilder_model::spatial;
use archbuilder_model::types::SYSTEM;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::family_project::{LoadLibrary, load_library};
use crate::fire_water::{against, place};
use crate::run::{CreateRun, CreateSystem, create_run, create_system};
use crate::structure::ensure_valid;

/// The identifier of the query that checks the installation.
pub const GAS_CHECK: &str = "archbuilder.gas.check";
/// The identifier of the command that places what is missing.
pub const GAS_COMPLETE: &str = "archbuilder.gas.complete";

/// How far a flue terminal stands out of the wall, in meters.
const OUT: f64 = 0.15;
/// The diameter of a terminal and its pipe, in meters.
const FLUE: f64 = 0.1;
/// The names of the system of the flues, in English and Turkish.
const FLUES: [&str; 2] = ["Flues", "Atık gaz"];

/// No parameters.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct NoParams {}

/// A gas appliance.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ApplianceReport {
    /// The component.
    pub component: IdParam,
    /// Its name.
    pub name: String,
    /// `A` without a flue, `B` with an open flue, `C` sealed from the room.
    pub kind: &'static str,
    /// The room it stands in.
    pub room: Option<String>,
    /// The gas it burns, in m³/h.
    pub flow: f64,
    /// The heat it burns, in kW.
    pub power: f64,
    /// Its meter.
    pub meter: Option<IdParam>,
}

/// A gas meter.
#[derive(Debug, Serialize, JsonSchema)]
pub struct MeterReport {
    /// The component.
    pub component: IdParam,
    /// Its name.
    pub name: String,
    /// The flow of the appliances behind it, in m³/h.
    pub flow: f64,
    /// The greatest flow it measures, in m³/h.
    pub most: f64,
}

/// Something against the rules.
#[derive(Debug, Serialize, JsonSchema)]
pub struct GasFinding {
    /// `place`, `small_room`, `air`, `vent`, `detector`, `flue`, `terminal_opening`,
    /// `terminal_ground`, `terminals`, `no_meter`, `meter_size`, `quake_valve` or `gap`.
    pub finding: &'static str,
    /// The element.
    pub element: IdParam,
    /// Its name.
    pub name: String,
    /// What there is: m³, cm², m³/h or meters.
    pub value: Option<f64>,
    /// What is wanted, in the same unit (kW for `air`).
    pub limit: Option<f64>,
}

/// What `archbuilder.gas.check` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct GasReport {
    /// The appliances.
    pub appliances: Vec<ApplianceReport>,
    /// The meters.
    pub meters: Vec<MeterReport>,
    /// What is wrong.
    pub findings: Vec<GasFinding>,
}

/// What `archbuilder.gas.complete` returns.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct GasCompleted {
    /// The new ventilation openings.
    pub vents: Vec<IdParam>,
    /// The new carbon monoxide detectors.
    pub detectors: Vec<IdParam>,
    /// The new flue terminals.
    pub terminals: Vec<IdParam>,
    /// The new flue pipes.
    pub flues: Vec<IdParam>,
}

fn check(snapshot: &Snapshot) -> GasReport {
    let found = gas::check(snapshot);
    GasReport {
        appliances: found
            .appliances
            .into_iter()
            .map(|a| ApplianceReport {
                component: IdParam(a.id),
                kind: a.kind.letter(),
                power: a.power(),
                flow: a.flow,
                meter: a.meter.map(IdParam),
                room: a.room.map(|(_, name)| name),
                name: a.name,
            })
            .collect(),
        meters: found
            .meters
            .into_iter()
            .map(|m| MeterReport {
                component: IdParam(m.id),
                name: m.name,
                flow: m.flow,
                most: m.most,
            })
            .collect(),
        findings: found
            .findings
            .into_iter()
            .map(|f| GasFinding {
                finding: f.issue.name(),
                element: IdParam(f.element),
                name: f.name,
                value: f.figures.map(|v| v[0]),
                limit: f.figures.map(|v| v[1]),
            })
            .collect(),
    }
}

/// The system of the flues: the one there is, else a new one.
pub(crate) fn flue_system(ctx: &mut Context<'_>) -> Result<String> {
    exhaust_system(ctx, FLUES)
}

/// The exhaust system with one of `names`, in English and Turkish: the one there is, else a new one.
pub(crate) fn exhaust_system(ctx: &mut Context<'_>, names: [&str; 2]) -> Result<String> {
    let there = spatial::objects(ctx.snapshot(), SYSTEM)
        .iter()
        .filter_map(|o| System::of(o))
        .find(|s| s.class == Class::Exhaust && names.contains(&s.name.as_str()));
    if let Some(system) = there {
        return Ok(system.id.to_string());
    }
    let turkish = spatial::language(ctx.snapshot()) == Some("tr");
    let made = create_system(
        ctx,
        CreateSystem {
            class: Some(Class::Exhaust.name().to_owned()),
            name: Some(names[usize::from(turkish)].to_owned()),
            objects: Some(Vec::new()),
        },
    )?;
    made.system
        .map(|id| id.0.to_string())
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))
}

fn complete(ctx: &mut Context<'_>, _: NoParams) -> Result<GasCompleted> {
    let plan = gas::plan(ctx.snapshot());
    if plan.is_empty() {
        return Err(Error::new(codes::GAS_NOTHING));
    }
    let mut keys = Vec::new();
    for (key, wanted) in [
        ("vent_grille", !plan.vents.is_empty()),
        ("co_detector", !plan.detectors.is_empty()),
        ("wall_flue", !plan.flues.is_empty()),
    ] {
        if wanted {
            keys.push(key.to_owned());
        }
    }
    let library = LoadLibrary {
        category: None,
        families: keys,
    };
    let types: BTreeMap<String, ObjectId> = load_library(ctx, library)?
        .families
        .into_iter()
        .filter_map(|f| Some((f.key, f.types.first()?.id.0)))
        .collect();
    let of = |key: &str| {
        let found = types.get(key).copied();
        found.ok_or_else(|| Error::new(codes::KIND_MISMATCH))
    };
    let mut out = GasCompleted::default();
    let on_wall = |ctx: &mut Context<'_>, seat: &Seat, kind, [w, d, h]: [f64; 3], z: f64| {
        let (at, turn) = against(seat.at, seat.inward, d);
        let to = (at, turn, z - h / 2.0);
        place(ctx, seat.storey, kind, to, [w, d], BTreeMap::new()).map(IdParam)
    };
    for seat in &plan.vents {
        let kind = of("vent_grille")?;
        out.vents
            .push(on_wall(ctx, seat, kind, [0.2, 0.03, 0.15], VENT_AT)?);
    }
    for seat in &plan.detectors {
        let kind = of("co_detector")?;
        out.detectors
            .push(on_wall(ctx, seat, kind, [0.1, 0.05, 0.1], DETECTOR_AT)?);
    }
    if !plan.flues.is_empty() {
        let (kind, system) = (of("wall_flue")?, flue_system(ctx)?);
        for flue in &plan.flues {
            let (terminal, pipe) = lay_flue(ctx, flue, kind, &system)?;
            out.terminals.push(terminal);
            out.flues.push(pipe);
        }
    }
    ensure_valid(ctx)?;
    Ok(out)
}

/// The terminal through the wall and the pipe to it.
fn lay_flue(
    ctx: &mut Context<'_>,
    flue: &Flue,
    kind: ObjectId,
    system: &str,
) -> Result<(IdParam, IdParam)> {
    let (at, n) = (flue.seat.at, flue.seat.inward);
    let level = spatial::get(ctx.snapshot(), flue.seat.storey)
        .map_or(0.0, |s| spatial::storey_elevation(ctx.snapshot(), &s));
    let long = TERMINAL_IN + flue.thick + OUT;
    // Its joint looks into the room.
    let end = [at[0] + n[0] * TERMINAL_IN, at[1] + n[1] * TERMINAL_IN];
    let (middle, turn) = against(end, [-n[0], -n[1]], long);
    let depth = Stored::Literal(Evaluated::Number(long));
    let terminal = place(
        ctx,
        flue.seat.storey,
        kind,
        (middle, turn, flue.z - level - FLUE / 2.0),
        [FLUE, long],
        BTreeMap::from([("Depth".to_owned(), depth)]),
    )?;
    let pipe = create_run(
        ctx,
        CreateRun {
            storey: Some(IdParam(flue.seat.storey)),
            points: flue
                .path
                .iter()
                .map(|p| vec![p[0], p[1], p[2] - level])
                .collect(),
            shape: Some("round".to_owned()),
            diameter: Some(QuantityParam::Si(FLUE)),
            system: Some(system.to_owned()),
            ..CreateRun::default()
        },
        Domain::Duct,
    )?;
    Ok((IdParam(terminal), pipe.run))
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
    let label = Msg {
        message_id: "ab-cmd-gas-check-label",
    };
    let description = Msg {
        message_id: "ab-cmd-gas-check-description",
    };
    registry.register(
        CommandSpec::new(
            GAS_CHECK,
            label.message_id,
            description.message_id,
            |ctx: &mut Context<'_>, _: NoParams| Ok(check(ctx.snapshot())),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    let label = Msg {
        message_id: "ab-cmd-gas-complete-label",
    };
    let description = Msg {
        message_id: "ab-cmd-gas-complete-description",
    };
    registry.register(CommandSpec::new(
        GAS_COMPLETE,
        label.message_id,
        description.message_id,
        complete,
    ))
}
