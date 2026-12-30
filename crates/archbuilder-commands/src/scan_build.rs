//! `archbuilder.scan.build`: makes walls, columns and floors out of what was found in a scan, on
//! the storeys at their heights. A storey the building does not have yet is added.

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use archbuilder_model::spatial;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::floor::{CreateFloor, create_floor};
use crate::structural::{ColumnParams, create_column};
use crate::structure::{
    building_for, create_storey, elevation_free, ensure_valid, language, next_free_name,
};
use crate::wall::{CreateWall, create_wall};

/// The identifier of the command.
pub const SCAN_BUILD: &str = "archbuilder.scan.build";

/// How far a storey of the building may be from the height found, in meters.
const SAME_STOREY: f64 = 0.5;
/// The shortest wall the command makes, in meters.
const SHORTEST: f64 = 0.05;

/// A wall to make; lengths in meters.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScannedWall {
    /// The height of the floor it stands on.
    pub elevation: f64,
    /// The start of its center line.
    pub start: [f64; 2],
    /// The end of its center line.
    pub end: [f64; 2],
    /// Its thickness.
    pub thickness: f64,
    /// Its height.
    pub height: f64,
}

/// A column to make; lengths in meters.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScannedColumn {
    /// The height of the floor it stands on.
    pub elevation: f64,
    /// Its middle.
    pub at: [f64; 2],
    /// Its width and depth.
    pub size: [f64; 2],
    /// How far its width is turned from the x axis, in radians.
    #[serde(default)]
    pub rotation: f64,
    /// Whether it is round; its width is the diameter then.
    #[serde(default)]
    pub round: bool,
    /// Its height.
    pub height: f64,
}

/// A floor to make; lengths in meters.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScannedFloor {
    /// The height of its top.
    pub elevation: f64,
    /// Its outline.
    #[schemars(length(max = 10000))]
    pub points: Vec<[f64; 2]>,
    /// The thickness of the slab.
    pub thickness: f64,
}

/// Parameters of `archbuilder.scan.build`.
#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct BuildScan {
    /// The building; else that of the selection, else the first.
    pub building: Option<IdParam>,
    /// The walls.
    #[schemars(length(max = 5000))]
    pub walls: Vec<ScannedWall>,
    /// The columns.
    #[schemars(length(max = 5000))]
    pub columns: Vec<ScannedColumn>,
    /// The floors.
    #[schemars(length(max = 1000))]
    pub floors: Vec<ScannedFloor>,
}

/// What `archbuilder.scan.build` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ScanBuilt {
    /// The storeys that were added.
    pub storeys: usize,
    /// The new walls, columns and floors.
    pub elements: Vec<IdParam>,
}

/// The storey of `building` at the height `elevation`: one close to it, else a new one.
pub(crate) fn storey_at(
    ctx: &mut Context<'_>,
    building: ObjectId,
    elevation: f64,
    added: &mut usize,
) -> Result<(IdParam, f64)> {
    let storeys = spatial::storeys(ctx.txn()?.snapshot(), building);
    let nearest = storeys
        .iter()
        .map(|s| (s.storey.id, s.elevation()))
        .min_by(|a, b| {
            let far = |v: &(ObjectId, f64)| (v.1 - elevation).abs();
            far(a).total_cmp(&far(b))
        })
        .filter(|s| (s.1 - elevation).abs() <= SAME_STOREY);
    if let Some((id, at)) = nearest {
        return Ok((IdParam(id), elevation - at));
    }
    // A height such as 2.997 is that of a level at 3 m.
    let elevation_of = (elevation * 100.0).round() / 100.0;
    elevation_free(ctx.txn()?.snapshot(), building, None, elevation_of)?;
    let name = next_free_name(&storeys, &language(ctx));
    let (id, _) = create_storey(ctx, building, &name, elevation_of)?;
    *added += 1;
    Ok((IdParam(id), elevation - elevation_of))
}

#[allow(clippy::too_many_lines, reason = "one block for each kind of element")]
fn build(ctx: &mut Context<'_>, p: BuildScan) -> Result<ScanBuilt> {
    let numbers = p
        .walls
        .iter()
        .flat_map(|w| [w.elevation, w.thickness, w.height])
        .chain(
            p.columns
                .iter()
                .flat_map(|c| [c.elevation, c.rotation, c.height]),
        )
        .chain(p.floors.iter().flat_map(|f| [f.elevation, f.thickness]));
    if !numbers.into_iter().all(|v| v.is_finite() && v.abs() < 1e5) {
        return Err(Error::new(codes::VALUE_INVALID).with_arg("field", "elevation"));
    }
    if p.walls.is_empty() && p.columns.is_empty() && p.floors.is_empty() {
        return Err(Error::new(codes::NOTHING_SELECTED));
    }
    let building = building_for(ctx, p.building)?;
    let mut added = 0;
    // From the lowest storey up, so that new ones are numbered in their order.
    let mut heights: Vec<f64> = p.walls.iter().map(|w| w.elevation).collect();
    heights.extend(p.columns.iter().map(|c| c.elevation));
    heights.extend(p.floors.iter().map(|f| f.elevation));
    heights.sort_by(f64::total_cmp);
    heights.dedup();
    for height in heights {
        storey_at(ctx, building, height, &mut added)?;
    }
    let si = |v: f64| Some(QuantityParam::Si(v));
    // A step of a few millimeters is the noise of the scan.
    let offset = |v: f64| si(if v.abs() < 0.02 { 0.0 } else { v });
    let mut elements = Vec::new();
    for wall in p.walls {
        ctx.checkpoint()?;
        let (a, b) = (wall.start, wall.end);
        if (b[0] - a[0]).hypot(b[1] - a[1]) < SHORTEST {
            continue;
        }
        let (storey, off) = storey_at(ctx, building, wall.elevation, &mut added)?;
        let made = create_wall(
            ctx,
            CreateWall {
                start: a,
                end: b,
                storey: Some(storey),
                wall_type: None,
                thickness: si(wall.thickness),
                height: si(wall.height),
                top_level: None,
                base_offset: offset(off),
                location_line: None,
                name: None,
                flip: None,
                close_to: None,
                arc: None,
                bulge: None,
                through: None,
                join: None,
                top_offset: None,
                room_bounding: None,
            },
        )?;
        elements.push(made.wall);
    }
    for column in p.columns {
        ctx.checkpoint()?;
        let (storey, off) = storey_at(ctx, building, column.elevation, &mut added)?;
        let mm = |v: f64| (v * 1000.0).round();
        let section = if column.round {
            format!("D{}", mm(column.size[0]))
        } else {
            format!("{}x{}", mm(column.size[0]), mm(column.size[1]))
        };
        let made = create_column(
            ctx,
            ColumnParams {
                at: Some(column.at),
                storey: Some(storey),
                section: Some(section),
                rotation: si(column.rotation),
                base_offset: offset(off),
                height: si(column.height),
                ..ColumnParams::default()
            },
        )?;
        elements.push(made.member);
    }
    for floor in p.floors {
        ctx.checkpoint()?;
        let (storey, off) = storey_at(ctx, building, floor.elevation, &mut added)?;
        let made = create_floor(
            ctx,
            CreateFloor {
                storey: Some(storey),
                points: Some(floor.points),
                thickness: si(floor.thickness),
                offset: offset(off),
                ..CreateFloor::default()
            },
        )?;
        elements.push(made.floor);
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(elements.iter().map(|e| e.0).collect());
    Ok(ScanBuilt {
        storeys: added,
        elements,
    })
}

/// Registers the command of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    struct Msg {
        message_id: &'static str,
    }
    registry.register(CommandSpec::new(
        SCAN_BUILD,
        Msg {
            message_id: "ab-cmd-scan-build-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-scan-build-description",
        }
        .message_id,
        build,
    ))
}
