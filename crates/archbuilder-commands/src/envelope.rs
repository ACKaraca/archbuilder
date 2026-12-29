//! Cold, damp and noise ([`archbuilder_model::envelope`]): `archbuilder.envelope.set` keeps what
//! the figures are held against and `archbuilder.envelope.report` tells what every build-up does
//! and what the walls and slabs between rooms keep out.

use arc_base::{Error, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::{FieldPath, Snapshot, Value};
use archbuilder_model::envelope::{self, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::run::project;
use crate::structure::ensure_valid;

/// The identifier of the command that keeps the rules.
pub const ENVELOPE_SET: &str = "archbuilder.envelope.set";
/// The identifier of the query of the figures.
pub const ENVELOPE_REPORT: &str = "archbuilder.envelope.report";

/// Parameters of `archbuilder.envelope.set`; what is absent stays.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SetEnvelope {
    /// The temperature inside, in degrees Celsius; 20 at first.
    pub indoor: Option<f64>,
    /// The relative humidity inside, in percent; 50 at first.
    pub humidity: Option<f64>,
    /// The relative humidity outside in January, in percent; 80 at first.
    pub winter: Option<f64>,
    /// The relative humidity outside in July, in percent; 65 at first.
    pub summer: Option<f64>,
    /// The sound reduction wanted between dwellings, in decibels; 52 at first.
    pub sound: Option<f64>,
    /// The level of footsteps allowed through a slab between dwellings, in decibels; 58 at first.
    pub steps: Option<f64>,
    /// What the ways around a wall take from its sound reduction, in decibels; 4 at first.
    pub flanking: Option<f64>,
    /// The sound reduction of doors, in decibels; 27 at first.
    pub door: Option<f64>,
    /// The sound reduction of windows, in decibels; 32 at first.
    pub window: Option<f64>,
}

/// What `archbuilder.envelope.set` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct EnvelopeSet {
    /// Whether anything changed.
    pub changed: bool,
}

/// No parameters.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct NoParams {}

/// A build-up.
#[derive(Debug, Serialize, JsonSchema)]
pub struct BuildUp {
    /// The type.
    pub element_type: IdParam,
    /// Its name.
    pub name: String,
    /// Whether it stands between inside and outside.
    pub outside: bool,
    /// The mass, in kilograms per square meter.
    pub mass: f64,
    /// The U-value in W/(m²K); absent when a material is unknown.
    pub u: Option<f64>,
    /// The temperature factor of the inner surface.
    pub surface_factor: Option<f64>,
    /// The least factor that keeps mold away.
    pub needed_factor: f64,
    /// The most water that condenses in it, in kilograms per square meter.
    pub water: Option<f64>,
    /// What does not dry in summer.
    pub water_left: Option<f64>,
    /// The layer the water gathers at, from 0 at the exterior or the top.
    pub water_layer: Option<usize>,
    /// Whether the water stays little and dries.
    pub dries: bool,
    /// Whether the inner surface stays free of mold.
    pub clean: bool,
    /// The weighted sound reduction Rw, in decibels.
    pub sound: Option<f64>,
    /// The weighted level of footsteps under a slab, in decibels.
    pub steps: Option<f64>,
}

/// A wall or slab between two rooms.
#[derive(Debug, Serialize, JsonSchema)]
pub struct BetweenRooms {
    /// The wall or slab.
    pub element: IdParam,
    /// The rooms, by number and name.
    pub rooms: [String; 2],
    /// Whether their departments differ: different dwellings.
    pub apart: bool,
    /// The sound reduction as built, in decibels.
    pub sound: Option<f64>,
    /// The level of footsteps, in decibels.
    pub steps: Option<f64>,
    /// Whether it is good enough.
    pub enough: bool,
}

/// What `archbuilder.envelope.report` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct EnvelopeReport {
    /// The build-ups in use.
    pub types: Vec<BuildUp>,
    /// The walls and slabs between rooms, the worst between dwellings first.
    pub between: Vec<BetweenRooms>,
}

fn set(ctx: &mut Context<'_>, p: SetEnvelope) -> Result<EnvelopeSet> {
    let old = envelope::of(ctx.snapshot());
    let share = |v: Option<f64>, old: f64| v.map_or(old, |v| v / 100.0);
    let rules = Rules {
        indoor: p.indoor.unwrap_or(old.indoor),
        humidity: share(p.humidity, old.humidity),
        outdoor: [
            share(p.winter, old.outdoor[0]),
            share(p.summer, old.outdoor[1]),
        ],
        sound: p.sound.unwrap_or(old.sound),
        steps: p.steps.unwrap_or(old.steps),
        flanking: p.flanking.unwrap_or(old.flanking),
        openings: [
            p.door.unwrap_or(old.openings[0]),
            p.window.unwrap_or(old.openings[1]),
        ],
    };
    if !rules.valid() {
        return Err(Error::new(PARAMS_INVALID));
    }
    if rules == old {
        return Ok(EnvelopeSet { changed: false });
    }
    let text = serde_json::to_string(&rules).map_err(|_| Error::new(PARAMS_INVALID))?;
    let id = project(ctx.snapshot())?;
    ctx.txn()?
        .modify(id, FieldPath::new("envelope"), Some(Value::String(text)))?;
    ensure_valid(ctx)?;
    Ok(EnvelopeSet { changed: true })
}

fn report(snapshot: &Snapshot) -> EnvelopeReport {
    EnvelopeReport {
        types: envelope::types(snapshot)
            .into_iter()
            .map(|f| BuildUp {
                element_type: IdParam(f.id),
                dries: f.dries(),
                clean: f.clean(),
                name: f.name,
                outside: f.outside,
                mass: f.mass,
                u: f.u,
                surface_factor: f.surface,
                needed_factor: f.needed,
                water: f.damp.as_ref().map(|d| d.most),
                water_left: f.damp.as_ref().map(|d| d.left),
                water_layer: f.damp.as_ref().map(|d| d.layer),
                sound: f.sound,
                steps: f.steps,
            })
            .collect(),
        between: envelope::between(snapshot)
            .into_iter()
            .map(|b| BetweenRooms {
                element: IdParam(b.element),
                rooms: b.rooms,
                apart: b.apart,
                sound: b.sound,
                steps: b.steps,
                enough: b.enough,
            })
            .collect(),
    }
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
        message_id: "ab-cmd-envelope-set-label",
    };
    let description = Msg {
        message_id: "ab-cmd-envelope-set-description",
    };
    registry.register(CommandSpec::new(
        ENVELOPE_SET,
        label.message_id,
        description.message_id,
        set,
    ))?;
    let label = Msg {
        message_id: "ab-cmd-envelope-report-label",
    };
    let description = Msg {
        message_id: "ab-cmd-envelope-report-description",
    };
    registry.register(
        CommandSpec::new(
            ENVELOPE_REPORT,
            label.message_id,
            description.message_id,
            |ctx: &mut Context<'_>, _: NoParams| Ok(report(ctx.snapshot())),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
