//! The daylight of the rooms, with what stands around the windows in its way:
//! `archbuilder.analysis.daylight`.

use arc_base::{Limits, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::Snapshot;
use arc_mesh::{MeshBvh, Ray, TriMesh};
use archbuilder_commands::loads::quoted;
use archbuilder_commands::performance::ReportParams;
use archbuilder_model::performance::{self, Daylight, Hidden, Settings};
use schemars::JsonSchema;
use serde::Serialize;

/// The identifier of the daylight report.
pub const ANALYSIS_DAYLIGHT: &str = "archbuilder.analysis.daylight";

/// Runs `work` with what says whether anything of the model stands in the way from a point in a
/// direction; `around` is in the way too.
///
/// # Errors
/// The limits of the mesh of the model.
pub(crate) fn among<T>(
    snapshot: &Snapshot,
    around: &[TriMesh],
    work: impl FnOnce(Hidden<'_>) -> T,
) -> Result<T> {
    let limits = Limits::DEFAULT;
    let model = crate::mesh::model_mesh(snapshot, &limits)?;
    let meshes: Vec<&TriMesh> = std::iter::once(&model).chain(around).collect();
    let mesh = crate::mesh::join(&meshes, &limits)?;
    let tree = if mesh.triangle_count() > 0 {
        Some(MeshBvh::build(&mesh, &limits)?)
    } else {
        None
    };
    Ok(work(&|from, way| {
        tree.as_ref().is_some_and(|t| {
            Ray::new(from.into(), way.into())
                .and_then(|ray| t.first_hit(&ray))
                .is_ok_and(|hit| hit.is_some())
        })
    }))
}

/// The daylight of every enclosed room of `snapshot`, with everything that has a shape in its
/// way. `go_on` is asked between rooms and ends the work when it says no.
///
/// # Errors
/// The limits of the mesh of the model.
pub fn daylight(
    snapshot: &Snapshot,
    settings: &Settings,
    go_on: &dyn Fn() -> bool,
) -> Result<Vec<Daylight>> {
    among(snapshot, &[], |hidden| {
        performance::daylight(snapshot, settings, hidden, go_on)
    })
}

/// The daylight of one room.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RoomDaylight {
    /// The room.
    pub room: IdParam,
    /// Its number and name.
    pub name: String,
    /// The mean daylight factor, in percent.
    pub average: f64,
    /// The share of the room with a daylight factor of at least two percent.
    pub lit: f64,
}

/// What `archbuilder.analysis.daylight` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct DaylightReport {
    /// The rooms by storey.
    pub rooms: Vec<RoomDaylight>,
    /// The rooms as CSV.
    pub csv: String,
}

fn report(ctx: &Context<'_>) -> Result<DaylightReport> {
    let settings = Settings::of(ctx.snapshot());
    let mut csv = String::from("room,daylight_factor_percent,lit_share\n");
    let rooms = daylight(ctx.snapshot(), &settings, &|| true)?
        .into_iter()
        .map(|d| {
            csv.push_str(&format!(
                "{},{:.2},{:.2}\n",
                quoted(&d.name),
                d.average,
                d.lit
            ));
            RoomDaylight {
                room: IdParam(d.room),
                name: d.name,
                average: d.average,
                lit: d.lit,
            }
        })
        .collect();
    Ok(DaylightReport { rooms, csv })
}

/// Registers `archbuilder.analysis.daylight` (reads only).
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            ANALYSIS_DAYLIGHT,
            crate::issue::Msg {
                message_id: "ab-cmd-analysis-daylight-label",
            }
            .message_id,
            crate::issue::Msg {
                message_id: "ab-cmd-analysis-daylight-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, _: ReportParams| report(ctx),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
