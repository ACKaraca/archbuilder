//! Earthquake and wind ([`archbuilder_model::lateral`]): `archbuilder.lateral.set` keeps what the
//! check goes by and `archbuilder.lateral.report` works it out.

use arc_base::{Error, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::{FieldPath, Snapshot, Value};
use archbuilder_model::lateral::{self, Finding, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::run::project;
use crate::structure::ensure_valid;

/// The identifier of the command that keeps the rules.
pub const LATERAL_SET: &str = "archbuilder.lateral.set";
/// The identifier of the query of the check.
pub const LATERAL_REPORT: &str = "archbuilder.lateral.report";

/// Parameters of `archbuilder.lateral.set`; what is absent stays.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SetLateral {
    /// The design acceleration of the spectrum at short periods, in g.
    pub short: Option<f64>,
    /// The design acceleration of the spectrum at one second, in g.
    pub long: Option<f64>,
    /// The behavior factor R: how much the frame may yield.
    pub behavior: Option<f64>,
    /// The overstrength factor D.
    pub overstrength: Option<f64>,
    /// The importance factor I.
    pub importance: Option<f64>,
    /// The live load, in kN/m².
    pub live: Option<f64>,
    /// The share of the live load that swings with the building, from 0 to 1.
    pub share: Option<f64>,
    /// Finishes and partitions on the slabs, in kN/m².
    pub finishes: Option<f64>,
    /// The most a floor may move against the one below, as a share of the height between them.
    pub drift: Option<f64>,
    /// The basic wind speed, in m/s.
    pub wind: Option<f64>,
    /// The snow on the ground, in kN/m².
    pub snow: Option<f64>,
    /// The pressure the ground takes from the standing loads, in kN/m².
    pub bearing: Option<f64>,
    /// The same with an earthquake.
    pub bearing_quake: Option<f64>,
    /// The terrain: 0 open sea, 1 lakes, 2 open country, 3 suburbs, 4 city.
    pub terrain: Option<u8>,
    /// Whether concrete counts as cracked.
    pub cracked: Option<bool>,
}

/// What `archbuilder.lateral.set` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LateralSet {
    /// Whether anything changed.
    pub changed: bool,
}

/// No parameters.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct NoParams {}

/// A floor; pairs are along x and along y.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LevelReport {
    /// The storey, empty when none is near.
    pub storey: String,
    /// The elevation, in meters.
    pub elevation: f64,
    /// The height from the floor below, in meters.
    pub height: f64,
    /// The weight that swings with it, in kN.
    pub weight: f64,
    /// The force of the earthquake, in kN.
    pub quake: [f64; 2],
    /// The force of the wind, in kN.
    pub wind: [f64; 2],
    /// How far it moves against the floor below in an earthquake, over the height.
    pub drift: [f64; 2],
    /// The same in the wind.
    pub sway: [f64; 2],
    /// The most over the mean movement.
    pub torsion: [f64; 2],
    /// `drift`, `torsion`, `soft_storey`, `weak_storey`, `openings`, `projections`,
    /// `discontinuous`.
    pub findings: Vec<&'static str>,
    /// The force that passes to the floor below in the response of the modes, in kN.
    pub shear: [f64; 2],
    /// How far it moves against the floor below in that response, over the height.
    pub swing: [f64; 2],
    /// The columns and walls that begin here with nothing under them.
    pub hanging: Vec<IdParam>,
}

/// A vibration mode.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ModeReport {
    /// The period, in seconds.
    pub period: f64,
    /// The part of the mass that moves along x, along y and turns with it.
    pub mass: [f64; 3],
}

/// A foundation and the ground under it.
#[derive(Debug, Serialize, JsonSchema)]
pub struct BearingReport {
    /// The foundation.
    pub foundation: IdParam,
    /// Its name.
    pub name: String,
    /// The area on the ground, in m².
    pub area: f64,
    /// The dead load with its own weight, the live load and the snow, in kN.
    pub load: [f64; 3],
    /// The most pressure of the standing loads, in kN/m².
    pub pressure: f64,
    /// The most pressure with the earthquake, in kN/m².
    pub quake: f64,
    /// `good`, `pressed`, `tips` or `piles` (only the load is told).
    pub verdict: &'static str,
}

/// What `archbuilder.lateral.report` returns; pairs are along x and along y.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LateralReport {
    /// The floors from the lowest.
    pub levels: Vec<LevelReport>,
    /// The first period, in seconds.
    pub period: [f64; 2],
    /// The weight that swings, in kN.
    pub weight: f64,
    /// The force of the earthquake at the ground, in kN.
    pub quake: [f64; 2],
    /// The force of the wind at the ground, in kN.
    pub wind: [f64; 2],
    /// The walls that stand in the frame.
    pub walls: usize,
    /// The vibration modes from the slowest, until they hold 95 percent of the mass.
    pub modes: Vec<ModeReport>,
    /// The force at the ground in the response of all modes, in kN.
    pub response: [f64; 2],
    /// What that response was multiplied by to reach the least of the code.
    pub raised: [f64; 2],
    /// The snow on the roofs and the open floors, in kN.
    pub snow: f64,
    /// The foundations that carry the building.
    pub ground: Vec<BearingReport>,
}

fn set(ctx: &mut Context<'_>, p: SetLateral) -> Result<LateralSet> {
    let old = lateral::of(ctx.snapshot());
    let loaded = |v: Option<f64>, old: f64| v.map_or(old, |v| v * 1000.0);
    let rules = Rules {
        short: p.short.unwrap_or(old.short),
        long: p.long.unwrap_or(old.long),
        behavior: p.behavior.unwrap_or(old.behavior),
        overstrength: p.overstrength.unwrap_or(old.overstrength),
        importance: p.importance.unwrap_or(old.importance),
        live: loaded(p.live, old.live),
        share: p.share.unwrap_or(old.share),
        finishes: loaded(p.finishes, old.finishes),
        drift: p.drift.unwrap_or(old.drift),
        wind: p.wind.unwrap_or(old.wind),
        snow: loaded(p.snow, old.snow),
        bearing: loaded(p.bearing, old.bearing),
        bearing_quake: loaded(p.bearing_quake, old.bearing_quake),
        terrain: p.terrain.unwrap_or(old.terrain),
        cracked: p.cracked.unwrap_or(old.cracked),
    };
    if !rules.valid() {
        return Err(Error::new(PARAMS_INVALID));
    }
    if rules == old {
        return Ok(LateralSet { changed: false });
    }
    let text = serde_json::to_string(&rules).map_err(|_| Error::new(PARAMS_INVALID))?;
    let id = project(ctx.snapshot())?;
    ctx.txn()?
        .modify(id, FieldPath::new("lateral"), Some(Value::String(text)))?;
    ensure_valid(ctx)?;
    Ok(LateralSet { changed: true })
}

fn report(snapshot: &Snapshot) -> Result<LateralReport> {
    let check = lateral::check(snapshot).ok_or_else(|| Error::new(codes::NO_LATERAL_FRAME))?;
    let kilo = |v: [f64; 2]| v.map(|v| v / 1000.0);
    Ok(LateralReport {
        period: check.period,
        weight: check.weight() / 1000.0,
        quake: kilo(check.quake),
        wind: kilo(check.wind),
        walls: check.walls,
        modes: check
            .main_modes()
            .iter()
            .map(|m| ModeReport {
                period: m.period,
                mass: m.mass,
            })
            .collect(),
        response: kilo(check.response),
        raised: check.raised,
        snow: check.snow / 1000.0,
        ground: check
            .ground
            .into_iter()
            .map(|b| BearingReport {
                foundation: IdParam(b.foundation),
                name: b.name,
                area: b.area,
                load: b.load.map(|v| v / 1000.0),
                pressure: b.pressure / 1000.0,
                quake: b.quake / 1000.0,
                verdict: b.verdict.name(),
            })
            .collect(),
        levels: check
            .levels
            .into_iter()
            .map(|l| LevelReport {
                storey: l.name,
                elevation: l.z,
                height: l.height,
                weight: l.weight / 1000.0,
                quake: kilo(l.quake),
                wind: kilo(l.wind),
                drift: l.drift,
                sway: l.sway,
                torsion: l.torsion,
                shear: kilo(l.shear),
                swing: l.swing,
                findings: l.findings.into_iter().map(Finding::name).collect(),
                hanging: l.hanging.into_iter().map(IdParam).collect(),
            })
            .collect(),
    })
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
        message_id: "ab-cmd-lateral-set-label",
    };
    let description = Msg {
        message_id: "ab-cmd-lateral-set-description",
    };
    registry.register(CommandSpec::new(
        LATERAL_SET,
        label.message_id,
        description.message_id,
        set,
    ))?;
    let label = Msg {
        message_id: "ab-cmd-lateral-report-label",
    };
    let description = Msg {
        message_id: "ab-cmd-lateral-report-description",
    };
    registry.register(
        CommandSpec::new(
            LATERAL_REPORT,
            label.message_id,
            description.message_id,
            |ctx: &mut Context<'_>, _: NoParams| report(ctx.snapshot()),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
