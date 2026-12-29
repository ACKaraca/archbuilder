//! `archbuilder.scan.find`: the storeys, walls, columns and floors in the points of a linked scan
//! ([`archbuilder_model::scan_build`]), in the form `archbuilder.scan.build` makes them from.

use arc_base::Result;
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use archbuilder_commands::scan_build::{BuildScan, ScannedColumn, ScannedFloor, ScannedWall};
use archbuilder_model::scan_build::{Found, find};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::issue::Msg;
use crate::scan_terrain::points_of;

/// Looks for a building in a scan.
pub const SCAN_FIND: &str = "archbuilder.scan.find";

/// Parameters of [`SCAN_FIND`].
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FindInScan {
    /// The linked scan; the selected one, or the only one, when absent.
    #[serde(default)]
    pub link: Option<IdParam>,
    /// Where its file is now; the place the link names when absent.
    #[serde(default)]
    #[schemars(length(max = 4096))]
    pub path: Option<String>,
}

/// What was found.
#[derive(Debug, Serialize, JsonSchema)]
pub struct InScan {
    /// The heights of the floors, in meters.
    pub storeys: Vec<f64>,
    /// How many walls were seen from one side only, so that their thickness is assumed.
    pub assumed: usize,
    /// The parameters of `archbuilder.scan.build` that make all of it.
    pub build: BuildScan,
}

/// `found` as the parameters of the command that makes it.
#[must_use]
pub fn to_build(found: &Found) -> BuildScan {
    let storey = |k: usize| {
        let storey = found.storeys.get(k);
        storey.map_or((0.0, 0.0), |s| (s.elevation, s.height))
    };
    BuildScan {
        building: None,
        walls: found
            .walls
            .iter()
            .map(|w| ScannedWall {
                elevation: storey(w.storey).0,
                start: w.start,
                end: w.end,
                thickness: w.thickness,
                height: storey(w.storey).1,
            })
            .collect(),
        columns: found
            .columns
            .iter()
            .map(|c| ScannedColumn {
                elevation: storey(c.storey).0,
                at: c.at,
                size: c.size,
                rotation: c.rotation,
                round: c.round,
                height: storey(c.storey).1,
            })
            .collect(),
        floors: found
            .floors
            .iter()
            .map(|f| ScannedFloor {
                elevation: storey(f.storey).0,
                points: f.outline.clone(),
                thickness: f.thickness,
            })
            .collect(),
    }
}

fn look(ctx: &mut Context<'_>, p: FindInScan) -> Result<InScan> {
    let points = points_of(ctx, p.link, p.path)?;
    let found = find(&points, &|| ctx.checkpoint().is_ok());
    // Stopped: the checkpoint says why.
    ctx.checkpoint()?;
    let found = found.unwrap_or_default();
    Ok(InScan {
        storeys: found.storeys.iter().map(|s| s.elevation).collect(),
        assumed: found.walls.iter().filter(|w| w.assumed).count(),
        build: to_build(&found),
    })
}

pub(crate) fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            SCAN_FIND,
            Msg {
                message_id: "ab-cmd-scan-find-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-scan-find-description",
            }
            .message_id,
            look,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileRead]),
    )
}
