//! The commands that shape the ground around a building: `archbuilder.site.excavate` digs the
//! pits of its foundations and basement walls, `archbuilder.road.create` lays a road and
//! `archbuilder.view.map_ground` colors it by its slope, its height or its direction.

use std::sync::Arc;

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use archbuilder_model::ground_map::{self, By, GroundMap};
use archbuilder_model::road::{self, Road};
use archbuilder_model::site_region::Region;
use archbuilder_model::topo::{self, Earthwork, Pad, PitRamp};
use archbuilder_model::types::{PAD, SITE_REGION, TERRAIN};
use archbuilder_model::{defaults, grading, phase, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::points::PointsPrompts;
use crate::site::{checked_corners, in_range, invalid, site};
use crate::structure::{create, ensure_valid, language};

/// The identifier of the excavation command.
pub const EXCAVATE: &str = "archbuilder.site.excavate";
/// The identifier of the road command.
pub const ROAD_CREATE: &str = "archbuilder.road.create";
/// The identifier of the command that colors the ground of a view.
pub const MAP_GROUND: &str = "archbuilder.view.map_ground";

/// The range of the depth of a pit under the lowest body in it, in meters.
const UNDER_RANGE: (f64, f64) = (0.0, 10.0);

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Parameters of `archbuilder.site.excavate`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Excavate {
    /// The foundations, walls and floors to dig for; else those selected, else all that stand in
    /// the ground.
    #[serde(default)]
    #[schemars(length(max = 10_000))]
    pub objects: Option<Vec<IdParam>>,
    /// The working space around them at the bottom, in meters; 0.6 when absent.
    #[serde(default)]
    pub space: Option<f64>,
    /// The run of the banks per meter of height; 0.5 when absent, 0 for upright sides.
    #[serde(default)]
    pub batter: Option<f64>,
    /// How far the pit reaches under the lowest of them, for the blinding, in meters; 0.1 when
    /// absent.
    #[serde(default)]
    pub under: Option<f64>,
    /// Whether the ground around the building is filled up again afterwards, so that it shows as
    /// it was and the pit counts only in the earthwork; it is when absent.
    #[serde(default)]
    pub filled: Option<bool>,
    /// The height of each step of a stepped bank in meters, at least 0.3; no steps when absent.
    #[serde(default)]
    pub bench_height: Option<f64>,
    /// The width of the level part of each step in meters; 1 when absent.
    #[serde(default)]
    pub bench_width: Option<f64>,
    /// The width of a ramp down to the bottom of the largest pit in meters; no ramp when absent.
    #[serde(default)]
    pub ramp_width: Option<f64>,
    /// The slope of the ramp in percent; 15 when absent.
    #[serde(default)]
    pub ramp_grade: Option<f64>,
    /// The number of the side of the pit the ramp comes down at, from 1; the longest when absent.
    #[serde(default)]
    pub ramp_side: Option<usize>,
    /// The name; numbered when several pits are made.
    #[serde(default)]
    pub name: Option<String>,
}

/// What `archbuilder.site.excavate` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Excavated {
    /// The new pits.
    pub elements: Vec<IdParam>,
    /// Cubic meters removed.
    pub cut: f64,
    /// Cubic meters added under the building where the ground lies below it.
    pub fill: f64,
    /// The part of the cubic meters removed that is filled in again.
    pub back: f64,
}

/// Parameters of `archbuilder.road.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateRoad {
    /// The name.
    #[serde(default)]
    pub name: Option<String>,
    /// The axis in meters.
    #[schemars(length(max = 500))]
    pub points: Vec<[f64; 2]>,
    /// The width of the carriageway in meters; 6 when absent.
    #[serde(default)]
    pub width: Option<f64>,
    /// The width of the sidewalk on each side in meters; none when absent.
    #[serde(default)]
    pub walk_width: Option<f64>,
    /// The radius of the axis in its corners in meters; 8 when absent.
    #[serde(default)]
    pub radius: Option<f64>,
    /// The steepest slope along the road in percent; 8 when absent.
    #[serde(default)]
    pub grade: Option<f64>,
    /// The run of the banks beside the road per meter of height; 1.5 when absent.
    #[serde(default)]
    pub batter: Option<f64>,
    /// The fall across the road in percent, from the axis to both sides; level when absent.
    #[serde(default)]
    pub cross_slope: Option<f64>,
    /// Whether it falls to the right side of the axis only.
    #[serde(default)]
    pub one_sided: Option<bool>,
    /// The radius of the vertical curves where its slope changes, in meters: the road then runs
    /// straight between them. None when absent: it follows the ground.
    #[serde(default)]
    pub curve_radius: Option<f64>,
    /// Heights on the way, `[along the axis, height]` in meters: the road runs straight between
    /// them, from the ground at an end without one.
    #[serde(default)]
    #[schemars(length(max = 200))]
    pub heights: Option<Vec<[f64; 2]>>,
    /// The material's name.
    #[serde(default)]
    pub material: Option<String>,
}

/// What `archbuilder.road.create` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RoadCreated {
    /// The new road.
    pub element: IdParam,
    /// The length of its axis in meters.
    pub length: f64,
    /// Cubic meters removed.
    pub cut: f64,
    /// Cubic meters added.
    pub fill: f64,
}

/// Parameters of `archbuilder.view.map_ground`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MapGround {
    /// The plan or 3D view; else the one shown, else the plan of the storey.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// `slope`, `height`, `direction` or `none`; absent steps through them in this order, or keeps
    /// the map when `bands` are given.
    #[serde(default)]
    #[schemars(length(max = 16))]
    pub by: Option<String>,
    /// The numbers between two classes, rising: percent of slope or meters of height; an empty
    /// list for classes by themselves.
    #[serde(default)]
    #[schemars(length(max = 20))]
    pub bands: Option<Vec<f64>>,
}

/// One line of the legend of a map of the ground.
#[derive(Debug, Serialize, JsonSchema)]
pub struct GroundClass {
    /// What the ground has in common.
    pub value: String,
    /// Its color as red, green and blue from 0 to 1.
    pub color: [f32; 3],
    /// Square meters in plan.
    pub area: f64,
}

/// What `archbuilder.view.map_ground` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct GroundMapped {
    /// The view written.
    pub view: IdParam,
    /// The map now shown, as the parameter `by`.
    pub by: String,
    /// The legend; empty where the view draws no terrain.
    pub legend: Vec<GroundClass>,
}

/// What the elements `ids` move in all terrains.
pub(crate) fn moved(ctx: &Context<'_>, ids: &[ObjectId]) -> Result<Earthwork> {
    let mut sum = Earthwork::default();
    let snapshot = ctx.snapshot();
    for terrain in spatial::objects(snapshot, TERRAIN) {
        for (id, work) in topo::graded(snapshot, &terrain)?.earthwork {
            if ids.contains(&id) {
                sum.cut += work.cut;
                sum.fill += work.fill;
                sum.back += work.back;
                sum.area += work.area;
            }
        }
    }
    Ok(sum)
}

fn excavate(ctx: &mut Context<'_>, p: Excavate) -> Result<Excavated> {
    let space = p.space.unwrap_or(0.6);
    let batter = p.batter.unwrap_or(0.5);
    let under = p.under.unwrap_or(0.1);
    in_range(space, grading::SPACE_RANGE)?;
    in_range(batter, grading::BATTER_RANGE)?;
    in_range(under, UNDER_RANGE)?;
    let bench = match p.bench_height.filter(|h| *h > 0.0) {
        Some(height) => [height, p.bench_width.unwrap_or(1.0)],
        None => [0.0; 2],
    };
    if bench[0] > 0.0 {
        in_range(
            bench[0],
            (grading::LEAST_BENCH, grading::BENCH_HEIGHT_RANGE.1),
        )?;
        in_range(bench[1], grading::BENCH_WIDTH_RANGE)?;
    }
    let ramp = p.ramp_width.filter(|w| *w > 0.0).map(|width| PitRamp {
        width,
        grade: p.ramp_grade.map_or(topo::RAMP_GRADE, |g| g / 100.0),
        side: p.ramp_side.unwrap_or(0),
    });
    if let Some(ramp) = &ramp {
        in_range(ramp.width, grading::RAMP_WIDTH_RANGE)?;
        in_range(ramp.grade, grading::RAMP_GRADE_RANGE)?;
    }
    let snapshot = ctx.snapshot();
    let dug = |id: &ObjectId| {
        spatial::type_of(snapshot, *id).is_some_and(|k| grading::DUG.contains(&k.as_str()))
    };
    let mut ids: Vec<ObjectId> = match p.objects {
        Some(list) => list.into_iter().map(|IdParam(id)| id).collect(),
        None => ctx.selection().iter().copied().filter(dug).collect(),
    };
    if !ids.iter().all(dug) {
        return Err(Error::new(codes::KIND_MISMATCH));
    }
    if ids.is_empty() {
        ids = grading::DUG
            .iter()
            .flat_map(|key| spatial::objects(snapshot, key))
            .map(|o| o.id)
            .filter(|id| !phase::is_demolished(snapshot, *id))
            .collect();
    }
    let pits = grading::pits(snapshot, &ids, under);
    if pits.is_empty() {
        return Err(Error::new(codes::NOTHING_SUNK));
    }
    let (site, language) = (site(ctx)?, language(ctx));
    let taken = spatial::objects(ctx.snapshot(), PAD).len();
    let first = p
        .name
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty());
    let size = |points: &[[f64; 2]]| topo::area(points).abs();
    let largest = pits.iter().map(|p| size(&p.0)).fold(0.0, f64::max);
    let mut ramp = ramp;
    let mut made = Vec::new();
    for (k, (boundary, elevation)) in pits.into_iter().enumerate() {
        checked_corners(&boundary, 3)?;
        let deep = size(&boundary) >= largest;
        let pad = Pad {
            boundary,
            elevation,
            space,
            batter,
            filled: p.filled.unwrap_or(true),
            bench,
            ramp: if deep { ramp.take() } else { None },
        };
        let name = match &first {
            Some(name) if k == 0 => name.clone(),
            Some(name) => format!("{name} {}", k + 1),
            None => defaults::excavation(&language, taken + k + 1),
        };
        made.push(create(ctx, PAD, Some(site), pad.values(&name))?);
    }
    ensure_valid(ctx)?;
    let work = moved(ctx, &made)?;
    ctx.set_selection_after(made.clone());
    Ok(Excavated {
        elements: made.into_iter().map(IdParam).collect(),
        cut: work.cut,
        fill: work.fill,
        back: work.back,
    })
}

fn create_road(ctx: &mut Context<'_>, p: CreateRoad) -> Result<RoadCreated> {
    checked_corners(&p.points, 2)?;
    let default = Road::default();
    let road = Road {
        width: p.width.unwrap_or(default.width),
        walk: p.walk_width.unwrap_or(default.walk),
        radius: p.radius.unwrap_or(default.radius),
        grade: p.grade.map_or(default.grade, |g| g / 100.0),
        batter: p.batter.unwrap_or(default.batter),
        cross: p.cross_slope.map_or(default.cross, |c| c / 100.0),
        one_sided: p.one_sided.unwrap_or(default.one_sided),
        curve: p.curve_radius.unwrap_or(default.curve),
    };
    road.is_valid().then_some(()).ok_or_else(invalid)?;
    let length = topo::measure(&road.axis(&p.points)).length;
    let heights = p.heights.unwrap_or_default();
    if heights.len() > road::MAX_HEIGHTS || !heights.iter().flatten().all(|v| v.is_finite()) {
        return Err(invalid());
    }
    let region = Region {
        points: p.points,
        material: p.material.unwrap_or_default(),
        stalls: None,
        road: Some(road),
        heights,
        works: archbuilder_model::landscape::Works::default(),
    };
    let name = p
        .name
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| defaults::road(&language(ctx), road::all(ctx.snapshot()).len() + 1));
    let id = crate::site::add(ctx, SITE_REGION, region.values(&name))?;
    let work = moved(ctx, &[id])?;
    Ok(RoadCreated {
        element: IdParam(id),
        length,
        cut: work.cut,
        fill: work.fill,
    })
}

/// The road `given`, else the selected one, else the first.
pub(crate) fn road_of(ctx: &Context<'_>, given: Option<IdParam>) -> Result<ObjectId> {
    let roads = road::all(ctx.snapshot());
    let is = |id: &ObjectId| roads.iter().any(|(r, _)| r == id);
    match given {
        Some(IdParam(id)) => Some(id).filter(is),
        None => ctx
            .selection()
            .iter()
            .copied()
            .find(is)
            .or_else(|| roads.first().map(|(id, _)| *id)),
    }
    .ok_or_else(|| Error::new(codes::KIND_MISMATCH))
}

fn map_ground(ctx: &mut Context<'_>, p: MapGround) -> Result<GroundMapped> {
    let shown = ctx
        .setting(crate::annotation::VIEW_SETTING)
        .and_then(|v| v.as_str().and_then(|s| s.parse::<ObjectId>().ok()))
        .filter(|id| spatial::get(ctx.snapshot(), *id).is_some());
    let id = match p.view.map(|p| p.0).or(shown) {
        Some(id) => id,
        None => crate::wall::storey_for(ctx, None)?.id,
    };
    let id = crate::view::real_view(ctx, id)?;
    let old = ground_map::of_view(ctx.txn()?.snapshot(), id);
    let bad = |what: &str| Error::new(codes::VALUE_INVALID).with_arg("field", what.to_owned());
    let by = match p.by.as_deref() {
        None if p.bands.is_some() => Some(old.as_ref().map_or(By::Slope, |m| m.by)),
        None => GroundMap::next(old.as_ref()).map(|m| m.by),
        Some("none") => None,
        Some(word) => Some(By::parse(word).ok_or_else(|| bad("by"))?),
    };
    let map = by.map(|by| GroundMap {
        by,
        bands: match p.bands {
            Some(bands) => bands,
            // Another map has other numbers.
            None => old
                .filter(|m| m.by == by)
                .map_or_else(Vec::new, |m| m.bands),
        },
    });
    let text = map.as_ref().map(GroundMap::text);
    if text
        .as_deref()
        .is_some_and(|t| GroundMap::parse(t).is_none())
    {
        return Err(bad("bands"));
    }
    crate::view::set_setting(ctx, id, ground_map::VIEW_SETTING, text.as_deref())?;
    let snapshot = ctx.txn()?.snapshot();
    let classes = map
        .as_ref()
        .zip(spatial::get(snapshot, id))
        .map(|(map, view)| {
            let terrains = ground_map::terrains(snapshot, &view);
            ground_map::classes(snapshot, &terrains, map, '.')
        })
        .unwrap_or_default();
    Ok(GroundMapped {
        view: IdParam(id),
        by: by.map_or("none", By::word).to_owned(),
        legend: classes
            .into_iter()
            .map(|c| GroundClass {
                value: c.value,
                color: [c.color.r, c.color.g, c.color.b],
                area: c.area,
            })
            .collect(),
    })
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        EXCAVATE,
        Msg {
            message_id: "ab-cmd-excavate-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-excavate-description",
        }
        .message_id,
        excavate,
    ))?;
    registry.register(CommandSpec::new(
        MAP_GROUND,
        Msg {
            message_id: "ab-cmd-map-ground-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-map-ground-description",
        }
        .message_id,
        map_ground,
    ))?;
    registry.register(
        CommandSpec::new(
            ROAD_CREATE,
            Msg {
                message_id: "ab-cmd-road-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-road-description",
            }
            .message_id,
            create_road,
        )
        .with_prompt(Arc::new(PointsPrompts {
            first: Msg {
                message_id: "ab-prompt-road-first",
            }
            .message_id,
            next: Msg {
                message_id: "ab-prompt-road-next",
            }
            .message_id,
            least: 2,
            keep: &[
                "width",
                "walk_width",
                "radius",
                "grade",
                "batter",
                "cross_slope",
                "one_sided",
                "curve_radius",
                "heights",
                "material",
            ],
            shapes: false,
        })),
    )
}
