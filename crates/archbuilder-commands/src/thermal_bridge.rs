//! `archbuilder.analysis.bridges`: the thermal bridges of the building
//! ([`archbuilder_model::thermal_bridge`]) with their loss and their coldest surface.

use arc_base::Result;
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::Snapshot;
use archbuilder_model::thermal_bridge;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The identifier of the query of the thermal bridges.
pub const ANALYSIS_BRIDGES: &str = "archbuilder.analysis.bridges";

/// No parameters.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct NoParams {}

/// A kind of junction.
#[derive(Debug, Serialize, JsonSchema)]
pub struct JunctionReport {
    /// `floor_edge`, `balcony`, `corner` or `window`.
    pub kind: &'static str,
    /// The wall type.
    pub wall_type: String,
    /// The floor type, or the other wall type of a corner.
    pub other_type: Option<String>,
    /// One of the walls.
    pub wall: IdParam,
    /// Its length in the building, in meters.
    pub length: f64,
    /// The heat it lets through besides the plain wall, in W/(mK).
    pub psi: f64,
    /// The same for the whole length, in W/K.
    pub loss: f64,
    /// The share of the way from outside to inside temperature of its coldest inner surface.
    pub surface: f64,
    /// Whether mold may grow there in the worst month.
    pub mold: bool,
}

/// What the query returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct BridgesReport {
    /// The junctions, the largest loss first.
    pub junctions: Vec<JunctionReport>,
    /// The heat the envelope lets through without them, in W/K.
    pub envelope: f64,
    /// The share of the way that keeps mold away in the worst month.
    pub needed: f64,
    /// Whether walls or floors without known layers were left out.
    pub unknown: bool,
    /// The factor around windows for the energy calculation, in W/(mK).
    pub bridge_window: Option<f64>,
    /// The factor along the outside walls of each storey, in W/(mK).
    pub bridge_edge: Option<f64>,
}

fn report(snapshot: &Snapshot) -> BridgesReport {
    let found = thermal_bridge::report(snapshot);
    BridgesReport {
        junctions: found
            .junctions
            .iter()
            .map(|j| JunctionReport {
                kind: j.kind.name(),
                wall_type: j.types.0.clone(),
                other_type: j.types.1.clone(),
                wall: IdParam(j.wall),
                length: j.length,
                psi: j.psi,
                loss: j.loss(),
                surface: j.surface,
                mold: j.surface < found.needed,
            })
            .collect(),
        envelope: found.envelope,
        needed: found.needed,
        unknown: found.unknown,
        bridge_window: found.factors[0],
        bridge_edge: found.factors[1],
    }
}

struct Msg {
    message_id: &'static str,
}

/// Registers the query of this module.
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Msg {
        message_id: "ab-cmd-analysis-bridges-label",
    };
    let description = Msg {
        message_id: "ab-cmd-analysis-bridges-description",
    };
    registry.register(
        CommandSpec::new(
            ANALYSIS_BRIDGES,
            label.message_id,
            description.message_id,
            |ctx: &mut Context<'_>, _: NoParams| Ok(report(ctx.snapshot())),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
