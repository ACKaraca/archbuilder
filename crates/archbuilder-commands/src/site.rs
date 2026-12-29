//! The commands of the site ([`archbuilder_model::topo`]): `archbuilder.terrain.create`,
//! `import_points` and `edit_points`, `archbuilder.pad.create`,
//! `archbuilder.property_line.create`, `archbuilder.site_region.create`,
//! `archbuilder.parking.create` and the query `archbuilder.site.earthwork`. Site elements
//! belong to the site, not to a storey. Each change is one transaction, so one undo step.

use std::io::Read;
use std::sync::Arc;

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::{FieldPath, Value};
use archbuilder_model::grading;
use archbuilder_model::site_region::{self, Region, Stalls};
use archbuilder_model::topo::{self, MAX_CORNERS, MAX_POINTS, Pad, Terrain};
use archbuilder_model::transform::Xform;
use archbuilder_model::types::{self, PAD, PROPERTY_LINE, SITE_REGION, TERRAIN};
use archbuilder_model::{defaults, names, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::height_file;
use crate::points::PointsPrompts;
use crate::structure::{create, ensure_valid, language};

/// The identifier of the terrain command.
pub const TERRAIN_CREATE: &str = "archbuilder.terrain.create";
/// The identifier of the point file import.
pub const TERRAIN_IMPORT_POINTS: &str = "archbuilder.terrain.import_points";
/// The identifier of the point editing command.
pub const TERRAIN_EDIT_POINTS: &str = "archbuilder.terrain.edit_points";
/// The identifier of the pad command.
pub const PAD_CREATE: &str = "archbuilder.pad.create";
/// The identifier of the property line command.
pub const PROPERTY_LINE_CREATE: &str = "archbuilder.property_line.create";
/// The identifier of the site region command.
pub const REGION_CREATE: &str = "archbuilder.site_region.create";
/// The identifier of the parking row command.
pub const PARKING_CREATE: &str = "archbuilder.parking.create";
/// The identifier of the cut and fill query.
pub const EARTHWORK: &str = "archbuilder.site.earthwork";

/// The most bytes of a point file.
const MAX_FILE: u64 = 4 * 1024 * 1024;

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Parameters of `archbuilder.terrain.create`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateTerrain {
    /// The name.
    #[serde(default)]
    pub name: Option<String>,
    /// The surveyed points in meters, each `[x, y]` or `[x, y, z]`; at least three.
    #[schemars(length(max = 5000))]
    pub points: Vec<Vec<f64>>,
    /// The elevation of points given without one.
    #[serde(default)]
    pub elevation: Option<f64>,
    /// How far the solid reaches below the lowest point.
    #[serde(default)]
    pub depth: Option<f64>,
    /// The contour interval.
    #[serde(default)]
    pub interval: Option<f64>,
    /// The material's name.
    #[serde(default)]
    pub material: Option<String>,
}

/// Parameters of `archbuilder.terrain.import_points`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportPoints {
    /// A text file with one point per line: `x,y,z` in meters, separated by commas,
    /// semicolons, tabs or spaces, where a first line that is not a point is taken as a header; or
    /// a height file, `.asc` (ESRI grid) or `.hgt` (a tile named by its corner).
    pub path: String,
    /// The name of the terrain.
    #[serde(default)]
    pub name: Option<String>,
    /// For a height file (`.asc`, `.hgt`): the latitude and longitude of the survey point, in
    /// degrees. Without it the coordinate system of the project or a linked map says it.
    #[serde(default)]
    pub at: Option<[f64; 2]>,
    /// For a height file: how far around the origin the ground is taken, in meters; 300 without.
    #[serde(default)]
    pub radius: Option<f64>,
}

/// One point moved.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MovePoint {
    /// Its place in the point list, counted from 0.
    pub index: usize,
    /// Where it goes: `[x, y, z]`.
    pub to: [f64; 3],
}

/// Parameters of `archbuilder.terrain.edit_points`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditPoints {
    /// The terrain.
    pub terrain: IdParam,
    /// Points to add.
    #[serde(default)]
    pub add: Vec<[f64; 3]>,
    /// Points to move.
    #[serde(default, rename = "move")]
    pub moves: Vec<MovePoint>,
    /// Places of points to remove, counted from 0 in the list before this command.
    #[serde(default)]
    pub delete: Vec<usize>,
}

/// Parameters of `archbuilder.pad.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreatePad {
    /// The name.
    #[serde(default)]
    pub name: Option<String>,
    /// The corners of the boundary in meters.
    #[schemars(length(max = 500))]
    pub points: Vec<[f64; 2]>,
    /// The elevation of the level surface.
    #[serde(default)]
    pub elevation: f64,
    /// How far the level surface goes on around the boundary, in meters.
    #[serde(default)]
    pub space: f64,
    /// The run of the banks around it per meter of height; 0 leaves its edge upright.
    #[serde(default)]
    pub batter: f64,
}

/// One course of a property line.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Course {
    /// The bearing in degrees clockwise from north (+y).
    pub bearing: f64,
    /// The distance in meters.
    pub distance: f64,
}

/// Parameters of `archbuilder.property_line.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateLine {
    /// The name.
    #[serde(default)]
    pub name: Option<String>,
    /// The corners of a sketched line; it closes back to the first.
    #[serde(default)]
    #[schemars(length(max = 500))]
    pub points: Vec<[f64; 2]>,
    /// Where a surveyed line starts.
    #[serde(default)]
    pub start: Option<[f64; 2]>,
    /// The bearings and distances of a surveyed line.
    #[serde(default)]
    #[schemars(length(max = 500))]
    pub courses: Vec<Course>,
    /// How far the building stays inside, in meters: one distance for every side, or one per
    /// side in drawing order parted by semicolons, `5; 3; 3; 3`.
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub setback: Option<String>,
}

/// Parameters of `archbuilder.site_region.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateRegion {
    /// The name.
    #[serde(default)]
    pub name: Option<String>,
    /// The corners of the outline in meters.
    #[schemars(length(max = 500))]
    pub points: Vec<[f64; 2]>,
    /// The material's name: lawn, paving, asphalt.
    #[serde(default)]
    pub material: Option<String>,
}

/// Parameters of `archbuilder.parking.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateParking {
    /// The name; numbered when several rows are made.
    #[serde(default)]
    pub name: Option<String>,
    /// The line the stalls open to, in meters; each of its segments gets a row, on its left.
    #[schemars(length(max = 500))]
    pub points: Vec<[f64; 2]>,
    /// The width of a stall; 2.5 m when absent.
    #[serde(default)]
    pub stall_width: Option<f64>,
    /// The length of a stall; 5 m when absent.
    #[serde(default)]
    pub stall_depth: Option<f64>,
    /// The angle of the stalls to the line in degrees, 30 to 150; 90 when absent.
    #[serde(default)]
    pub stall_angle: Option<f64>,
    /// How many stalls from the start are accessible, with a marked free strip beside each.
    #[serde(default)]
    pub accessible: usize,
    /// The material's name.
    #[serde(default)]
    pub material: Option<String>,
}

/// What `archbuilder.parking.create` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ParkingCreated {
    /// The new rows.
    pub elements: Vec<IdParam>,
    /// The stalls of all of them.
    pub stalls: usize,
}

/// What the create commands return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SiteCreated {
    /// The new element.
    pub element: IdParam,
}

/// What `archbuilder.property_line.create` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LineCreated {
    /// The new line.
    pub element: IdParam,
    /// The length of all its courses.
    pub length: f64,
    /// The closure error: the distance from its end back to its start.
    pub closure: f64,
    /// The enclosed area; absent while it does not close.
    pub area: Option<f64>,
}

/// The earth one pad moves in one terrain.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PadEarthwork {
    /// The terrain.
    pub terrain: IdParam,
    /// The pad, the excavation or the road.
    pub pad: IdParam,
    /// Cubic meters removed.
    pub cut: f64,
    /// Cubic meters added.
    pub fill: f64,
    /// Square meters of the pad over the terrain.
    pub area: f64,
    /// The part of the cubic meters removed that is filled in again.
    pub back: f64,
}

/// What `archbuilder.site.earthwork` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct EarthworkReport {
    /// Per terrain and pad.
    pub pads: Vec<PadEarthwork>,
    /// Cubic meters removed in total.
    pub cut: f64,
    /// Cubic meters added in total.
    pub fill: f64,
    /// The part of the cubic meters removed that is filled in again, in total.
    pub back: f64,
}

/// Parameters of `archbuilder.site.earthwork`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EarthworkQuery {}

pub(crate) fn invalid() -> Error {
    Error::new(codes::VALUE_INVALID)
}

pub(crate) fn site(ctx: &Context<'_>) -> Result<ObjectId> {
    spatial::site(ctx.snapshot())
        .map(|s| s.id)
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))
}

/// The first default name of a `key` element no other one has.
fn next_name(ctx: &Context<'_>, key: &str) -> String {
    let language = language(ctx);
    let used = spatial::objects(ctx.snapshot(), key);
    (used.len() + 1..)
        .map(|n| defaults::site(&language, key, n))
        .find(|name| {
            !used
                .iter()
                .any(|o| types::text(&o.values, 0).is_some_and(|other| names::same(other, name)))
        })
        .unwrap_or_default()
}

pub(crate) fn name_of(ctx: &Context<'_>, key: &str, name: Option<String>) -> String {
    name.map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| next_name(ctx, key))
}

pub(crate) fn add(
    ctx: &mut Context<'_>,
    key: &str,
    values: Vec<Option<Value>>,
) -> Result<ObjectId> {
    let site = site(ctx)?;
    let id = create(ctx, key, Some(site), values)?;
    ensure_valid(ctx)?;
    ctx.set_selection_after(vec![id]);
    Ok(id)
}

/// Refuses two heights for one place in plan: the surface would keep only one of them.
fn one_height(points: &[[f64; 3]]) -> Result<()> {
    let mut sorted: Vec<&[f64; 3]> = points.iter().collect();
    sorted.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    for (i, p) in sorted.iter().enumerate() {
        let clash = sorted[..i].iter().rev().take(16).any(|q| {
            (q[0] - p[0]).abs() < 1e-4 && (q[1] - p[1]).abs() < 1e-4 && (q[2] - p[2]).abs() > 1e-4
        });
        if clash {
            return Err(Error::new(codes::TERRAIN_TWO_HEIGHTS)
                .with_arg("x", format!("{}", p[0]))
                .with_arg("y", format!("{}", p[1])));
        }
    }
    Ok(())
}

/// Adds the terrain and selects it.
///
/// # Errors
/// `ab.model.terrain_invalid` for points that give no surface, and the errors of the edit.
pub fn add_terrain(
    ctx: &mut Context<'_>,
    name: Option<String>,
    terrain: &Terrain,
) -> Result<ObjectId> {
    if !(3..=MAX_POINTS).contains(&terrain.points.len())
        || !terrain.points.iter().flatten().all(|v| v.is_finite())
    {
        return Err(Error::new(archbuilder_model::error::codes::TERRAIN_INVALID));
    }
    terrain.surface()?;
    one_height(&terrain.points)?;
    let name = name_of(ctx, TERRAIN, name);
    add(ctx, TERRAIN, terrain.values(&name))
}

fn create_terrain(ctx: &mut Context<'_>, p: CreateTerrain) -> Result<SiteCreated> {
    let level = p.elevation.unwrap_or(0.0);
    let points = p
        .points
        .iter()
        .map(|point| match point[..] {
            [x, y] => Ok([x, y, level]),
            [x, y, z] => Ok([x, y, z]),
            _ => Err(invalid()),
        })
        .collect::<Result<Vec<_>>>()?;
    let terrain = Terrain {
        points,
        depth: p.depth.unwrap_or(topo::DEFAULT_DEPTH),
        interval: p.interval.unwrap_or(topo::DEFAULT_INTERVAL),
        material: p.material.unwrap_or_default(),
    };
    add_terrain(ctx, p.name, &terrain).map(|id| SiteCreated {
        element: IdParam(id),
    })
}

/// The points of a point file; refused with the number of the first line that is not one.
fn parse_points(text: &str) -> Result<Vec<[f64; 3]>> {
    let mut out = Vec::new();
    for (k, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        // Commas separate unless semicolons do (a file with decimal commas).
        let split: &[char] = if line.contains(';') {
            &[';', '\t']
        } else {
            &[',', '\t', ' ']
        };
        let numbers: Vec<Option<f64>> = line
            .split(split)
            .filter(|s| !s.trim().is_empty())
            .map(|s| {
                let s = s.trim().replace(',', ".");
                s.parse().ok().filter(|v: &f64| v.is_finite())
            })
            .collect();
        match numbers[..] {
            [Some(x), Some(y), Some(z)] => out.push([x, y, z]),
            _ if out.is_empty() && k == 0 => {}
            _ => {
                return Err(Error::new(codes::POINT_FILE)
                    .with_arg("line", i64::try_from(k + 1).unwrap_or(i64::MAX)));
            }
        }
        if out.len() > MAX_POINTS {
            return Err(Error::new(codes::POINT_FILE)
                .with_arg("line", i64::try_from(k + 1).unwrap_or(i64::MAX)));
        }
    }
    Ok(out)
}

fn import_points(ctx: &mut Context<'_>, p: ImportPoints) -> Result<SiteCreated> {
    let path = std::path::Path::new(&p.path);
    let heights = height_file::is_height_file(path);
    let limit = if heights {
        height_file::MAX_BYTES
    } else {
        MAX_FILE
    };
    let mut bytes = Vec::new();
    ctx.open_read(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| Error::new(arc_command::error::codes::PATH_IO).with_source(e))?;
    let refused = || Error::new(codes::POINT_FILE).with_arg("line", 0_i64);
    if bytes.len() as u64 > limit {
        return Err(refused());
    }
    let points = if heights {
        height_file::points(ctx.snapshot(), path, &bytes, p.at, p.radius)?
    } else {
        parse_points(std::str::from_utf8(&bytes).map_err(|_| refused())?)?
    };
    let terrain = Terrain {
        points,
        depth: topo::DEFAULT_DEPTH,
        interval: topo::DEFAULT_INTERVAL,
        material: String::new(),
    };
    add_terrain(ctx, p.name, &terrain).map(|id| SiteCreated {
        element: IdParam(id),
    })
}

fn edit_points(ctx: &mut Context<'_>, p: EditPoints) -> Result<SiteCreated> {
    let id = p.terrain.0;
    let object = crate::structure::expect(ctx.snapshot(), id, TERRAIN)?;
    let mut terrain = Terrain::from_values(&object.values).ok_or_else(invalid)?;
    for m in &p.moves {
        *terrain.points.get_mut(m.index).ok_or_else(invalid)? = m.to;
    }
    let gone: std::collections::BTreeSet<usize> = p.delete.iter().copied().collect();
    if gone.iter().any(|&i| i >= terrain.points.len()) {
        return Err(invalid());
    }
    let mut index = 0;
    terrain.points.retain(|_| {
        index += 1;
        !gone.contains(&(index - 1))
    });
    terrain.points.extend(p.add);
    if !(3..=MAX_POINTS).contains(&terrain.points.len())
        || !terrain.points.iter().flatten().all(|v| v.is_finite())
    {
        return Err(Error::new(archbuilder_model::error::codes::TERRAIN_INVALID));
    }
    terrain.surface()?;
    one_height(&terrain.points)?;
    ctx.txn()?.modify(
        id,
        FieldPath::new("points"),
        Some(topo::list(&terrain.points)),
    )?;
    ensure_valid(ctx)?;
    Ok(SiteCreated {
        element: IdParam(id),
    })
}

/// Refuses a value outside the range `(lo, hi)`.
pub(crate) fn in_range(v: f64, (lo, hi): (f64, f64)) -> Result<()> {
    if (lo - 1.0e-9..=hi + 1.0e-9).contains(&v) {
        Ok(())
    } else {
        Err(invalid())
    }
}

pub(crate) fn checked_corners(points: &[[f64; 2]], least: usize) -> Result<()> {
    if !(least..=MAX_CORNERS).contains(&points.len())
        || !points.iter().flatten().all(|v| v.is_finite())
    {
        return Err(Error::new(
            archbuilder_model::error::codes::BOUNDARY_INVALID,
        ));
    }
    Ok(())
}

fn create_pad(ctx: &mut Context<'_>, p: CreatePad) -> Result<SiteCreated> {
    checked_corners(&p.points, 3)?;
    let pad = Pad {
        boundary: p.points,
        elevation: p.elevation,
        space: p.space,
        batter: p.batter,
        filled: false,
        bench: [0.0; 2],
        ramp: None,
    };
    in_range(pad.space, grading::SPACE_RANGE)?;
    in_range(pad.batter, grading::BATTER_RANGE)?;
    pad.triangles()?;
    let name = name_of(ctx, PAD, p.name);
    add(ctx, PAD, pad.values(&name)).map(|id| SiteCreated {
        element: IdParam(id),
    })
}

fn create_line(ctx: &mut Context<'_>, p: CreateLine) -> Result<LineCreated> {
    let points = if p.courses.is_empty() {
        checked_corners(&p.points, 3)?;
        let mut points = p.points;
        points.extend(points.first().copied());
        points
    } else {
        if !p.points.is_empty() || p.courses.len() > MAX_CORNERS {
            return Err(invalid());
        }
        let mut at = p.start.unwrap_or([0.0, 0.0]);
        let mut points = vec![at];
        for c in &p.courses {
            if !(c.distance.is_finite() && c.distance > 0.0 && c.bearing.is_finite()) {
                return Err(invalid());
            }
            let angle = c.bearing.to_radians();
            at = [
                at[0] + c.distance * angle.sin(),
                at[1] + c.distance * angle.cos(),
            ];
            points.push(at);
        }
        points
    };
    let measured = topo::measure(&points);
    let name = name_of(ctx, PROPERTY_LINE, p.name);
    let mut values = topo::line_values(&name, &points);
    if let Some(setback) = p.setback.filter(|s| !s.trim().is_empty()) {
        site_region::setbacks(&setback).ok_or_else(invalid)?;
        values.resize(types::property_line::SETBACK + 1, None);
        if let Some(slot) = values.get_mut(types::property_line::SETBACK) {
            *slot = Some(Value::String(setback));
        }
    }
    let id = add(ctx, PROPERTY_LINE, values)?;
    Ok(LineCreated {
        element: IdParam(id),
        length: measured.length,
        closure: measured.closure,
        area: measured.area,
    })
}

fn create_region(ctx: &mut Context<'_>, p: CreateRegion) -> Result<SiteCreated> {
    checked_corners(&p.points, 3)?;
    let region = Region {
        points: p.points,
        material: p.material.unwrap_or_default(),
        stalls: None,
        road: None,
        heights: Vec::new(),
        works: archbuilder_model::landscape::Works::default(),
    };
    let name = name_of(ctx, SITE_REGION, p.name);
    add(ctx, SITE_REGION, region.values(&name)).map(|id| SiteCreated {
        element: IdParam(id),
    })
}

fn create_parking(ctx: &mut Context<'_>, p: CreateParking) -> Result<ParkingCreated> {
    checked_corners(&p.points, 2)?;
    let stalls = Stalls {
        width: p.stall_width.unwrap_or(2.5),
        depth: p.stall_depth.unwrap_or(5.0),
        angle: p.stall_angle.unwrap_or(90.0).to_radians(),
        accessible: p.accessible.min(site_region::MAX_STALLS),
    };
    in_range(stalls.width, site_region::STALL_RANGE)?;
    in_range(stalls.depth, site_region::STALL_RANGE)?;
    in_range(stalls.angle, site_region::ANGLE_RANGE)?;
    let site = site(ctx)?;
    let language = language(ctx);
    let first = p
        .name
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty());
    let taken = spatial::objects(ctx.snapshot(), SITE_REGION).len();
    let (mut ids, mut count) = (Vec::new(), 0);
    for (k, segment) in p.points.windows(2).enumerate() {
        let row = Region {
            points: segment.to_vec(),
            material: p.material.clone().unwrap_or_default(),
            stalls: Some(stalls),
            road: None,
            heights: Vec::new(),
            works: archbuilder_model::landscape::Works::default(),
        };
        // A short segment has no room for a stall.
        if !row.is_valid() {
            continue;
        }
        let name = match &first {
            Some(name) if k == 0 => name.clone(),
            Some(name) => format!("{name} {}", k + 1),
            None => defaults::parking(&language, taken + ids.len() + 1),
        };
        count += row.stall_count();
        ids.push(create(ctx, SITE_REGION, Some(site), row.values(&name))?);
    }
    if ids.is_empty() {
        return Err(Error::new(codes::PARKING_SHORT));
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(ids.clone());
    Ok(ParkingCreated {
        elements: ids.into_iter().map(IdParam).collect(),
        stalls: count,
    })
}

fn earthwork(ctx: &mut Context<'_>, _: EarthworkQuery) -> Result<EarthworkReport> {
    let snapshot = ctx.snapshot();
    let mut report = EarthworkReport {
        pads: Vec::new(),
        cut: 0.0,
        fill: 0.0,
        back: 0.0,
    };
    for terrain in spatial::objects(snapshot, TERRAIN) {
        for (pad, work) in topo::graded(snapshot, &terrain)?.earthwork {
            report.cut += work.cut;
            report.fill += work.fill;
            report.back += work.back;
            report.pads.push(PadEarthwork {
                terrain: IdParam(terrain.id),
                pad: IdParam(pad),
                cut: work.cut,
                fill: work.fill,
                area: work.area,
                back: work.back,
            });
        }
    }
    Ok(report)
}

/// Moves the site elements `ids` by `xf`.
pub(crate) fn move_site(
    ctx: &mut Context<'_>,
    snapshot: &arc_doc::Snapshot,
    ids: &[ObjectId],
    xf: &Xform,
) -> Result<()> {
    for &id in ids {
        let (key, object) = element(snapshot, id)?;
        let name = types::text(&object.values, 0).unwrap_or_default();
        let values = moved_values(&key, &object.values, name, xf)?;
        crate::circulation::write_changes(ctx, &key, &object, values)?;
    }
    Ok(())
}

/// Copies the site elements `ids`, moved by `xf`.
pub(crate) fn copy_site(
    ctx: &mut Context<'_>,
    snapshot: &arc_doc::Snapshot,
    ids: &[ObjectId],
    xf: &Xform,
) -> Result<Vec<ObjectId>> {
    let mut out = Vec::new();
    for &id in ids {
        let (key, object) = element(snapshot, id)?;
        out.push(paste(ctx, &key, &object.values, xf)?);
    }
    Ok(out)
}

/// A new site element from the stored `values`, moved by `xf`.
pub(crate) fn paste(
    ctx: &mut Context<'_>,
    key: &str,
    values: &[Option<Value>],
    xf: &Xform,
) -> Result<ObjectId> {
    let name = next_name(ctx, key);
    let moved = moved_values(key, values, &name, xf)?;
    let site = site(ctx)?;
    create(ctx, key, Some(site), moved)
}

fn element(snapshot: &arc_doc::Snapshot, id: ObjectId) -> Result<(String, Arc<arc_doc::Object>)> {
    spatial::type_of(snapshot, id)
        .zip(spatial::get(snapshot, id))
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))
}

/// The record `values` of a site element named `name` and moved by `xf`; parameters and phases
/// stay.
fn moved_values(
    key: &str,
    values: &[Option<Value>],
    name: &str,
    xf: &Xform,
) -> Result<Vec<Option<Value>>> {
    let bad = || Error::new(codes::KIND_MISMATCH);
    if matches!(key, types::LINK | types::UNDERLAY) {
        let moved = if key == types::LINK {
            archbuilder_model::link::moved(values, xf)
        } else {
            archbuilder_model::underlay::moved(values, xf)
        };
        let mut out = moved.ok_or_else(|| Error::new(codes::FOREIGN_MIRROR))?;
        if let Some(slot) = out.first_mut() {
            *slot = Some(Value::String(name.to_owned()));
        }
        return Ok(out);
    }
    let (at, list) = match key {
        TERRAIN => (
            types::terrain::POINTS,
            topo::list(
                &Terrain::from_values(values)
                    .ok_or_else(bad)?
                    .moved(xf)
                    .points,
            ),
        ),
        PAD => (
            types::pad::BOUNDARY,
            topo::list(&Pad::from_values(values).ok_or_else(bad)?.moved(xf).boundary),
        ),
        SITE_REGION => (
            types::site_region::POINTS,
            topo::list(
                &Region::from_values(values)
                    .ok_or_else(bad)?
                    .moved(xf)
                    .points,
            ),
        ),
        _ => {
            let points = topo::line_points(values).ok_or_else(bad)?;
            let points: Vec<[f64; 2]> = points.into_iter().map(|p| xf.point(p)).collect();
            (types::property_line::POINTS, topo::list(&points))
        }
    };
    let mut out = values.to_vec();
    *out.get_mut(at).ok_or_else(bad)? = Some(list);
    if let Some(slot) = out.first_mut() {
        *slot = Some(Value::String(name.to_owned()));
    }
    Ok(out)
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
#[allow(clippy::too_many_lines, reason = "one registration per command")]
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            TERRAIN_CREATE,
            Msg {
                message_id: "ab-cmd-terrain-create-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-terrain-create-description",
            }
            .message_id,
            create_terrain,
        )
        .with_prompt(Arc::new(PointsPrompts {
            first: Msg {
                message_id: "ab-prompt-terrain-first",
            }
            .message_id,
            next: Msg {
                message_id: "ab-prompt-terrain-next",
            }
            .message_id,
            least: 3,
            keep: &[],
            shapes: false,
        })),
    )?;
    registry.register(
        CommandSpec::new(
            TERRAIN_IMPORT_POINTS,
            Msg {
                message_id: "ab-cmd-terrain-import-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-terrain-import-description",
            }
            .message_id,
            import_points,
        )
        .with_permissions([Permission::Read, Permission::Edit, Permission::FileRead]),
    )?;
    registry.register(CommandSpec::new(
        TERRAIN_EDIT_POINTS,
        Msg {
            message_id: "ab-cmd-terrain-edit-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-terrain-edit-description",
        }
        .message_id,
        edit_points,
    ))?;
    registry.register(
        CommandSpec::new(
            PAD_CREATE,
            Msg {
                message_id: "ab-cmd-pad-create-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-pad-create-description",
            }
            .message_id,
            create_pad,
        )
        .with_prompt(Arc::new(PointsPrompts {
            first: Msg {
                message_id: "ab-prompt-pad-first",
            }
            .message_id,
            next: Msg {
                message_id: "ab-prompt-pad-next",
            }
            .message_id,
            least: 3,
            keep: &["elevation", "space", "batter"],
            shapes: false,
        })),
    )?;
    registry.register(
        CommandSpec::new(
            PROPERTY_LINE_CREATE,
            Msg {
                message_id: "ab-cmd-property-line-create-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-property-line-create-description",
            }
            .message_id,
            create_line,
        )
        .with_prompt(Arc::new(PointsPrompts {
            first: Msg {
                message_id: "ab-prompt-property-line-first",
            }
            .message_id,
            next: Msg {
                message_id: "ab-prompt-property-line-next",
            }
            .message_id,
            least: 3,
            keep: &["setback"],
            shapes: false,
        })),
    )?;
    registry.register(
        CommandSpec::new(
            REGION_CREATE,
            Msg {
                message_id: "ab-cmd-site-region-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-site-region-description",
            }
            .message_id,
            create_region,
        )
        .with_prompt(Arc::new(PointsPrompts {
            first: Msg {
                message_id: "ab-prompt-site-region-first",
            }
            .message_id,
            next: Msg {
                message_id: "ab-prompt-property-line-next",
            }
            .message_id,
            least: 3,
            keep: &["material"],
            shapes: false,
        })),
    )?;
    registry.register(
        CommandSpec::new(
            PARKING_CREATE,
            Msg {
                message_id: "ab-cmd-parking-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-parking-description",
            }
            .message_id,
            create_parking,
        )
        .with_prompt(Arc::new(PointsPrompts {
            first: Msg {
                message_id: "ab-prompt-parking-first",
            }
            .message_id,
            next: Msg {
                message_id: "ab-prompt-parking-next",
            }
            .message_id,
            least: 2,
            keep: &[
                "stall_width",
                "stall_depth",
                "stall_angle",
                "accessible",
                "material",
            ],
            shapes: false,
        })),
    )?;
    registry.register(
        CommandSpec::new(
            EARTHWORK,
            Msg {
                message_id: "ab-cmd-earthwork-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-earthwork-description",
            }
            .message_id,
            earthwork,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
