//! `archbuilder.site.plant` sets plants at even distances along a line or all over an area, each on
//! the ground as it lies there and none on a road or a parking space.

use std::sync::Arc;

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use arc_doc::Snapshot;
use archbuilder_model::family::loaded::{self, Component};
use archbuilder_model::site_region;
use archbuilder_model::{spatial, topo};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::family_project::{self, LoadLibrary, PlaceComponent};
use crate::points::PointsPrompts;
use crate::site::{checked_corners, in_range, invalid};

/// The identifier of the command.
pub const PLANT: &str = "archbuilder.site.plant";

/// The range of the distance between two plants, in meters.
const SPACING: (f64, f64) = (0.2, 100.0);
/// The most plants set at once.
const MOST: usize = 2000;
/// The turn from one plant to the next, in radians, so that no two look alike side by side.
const TURN: f64 = 2.4;

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Parameters of `archbuilder.site.plant`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Plant {
    /// The line or outline in meters.
    #[schemars(length(max = 500))]
    pub points: Vec<[f64; 2]>,
    /// Whether the points are the outline of an area; its plants stand in rows all over it.
    #[serde(default)]
    pub closed: bool,
    /// Whether the plants of an outline stand along its edge only, like a hedge.
    #[serde(default)]
    pub edge: bool,
    /// The distance between two plants in meters; 5 when absent.
    #[serde(default)]
    pub spacing: Option<f64>,
    /// The family type, by identifier or name; else that of the selected component,
    /// else a broadleaf tree.
    #[serde(default, rename = "type")]
    #[schemars(length(max = 600))]
    pub family_type: Option<String>,
    /// The storey the plants belong to; else that of the selection, else the lowest.
    #[serde(default)]
    pub storey: Option<IdParam>,
}

/// What `archbuilder.site.plant` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Planted {
    /// The new plants.
    pub elements: Vec<IdParam>,
}

/// The points at even distances along `line`, from its start to its end.
fn along(line: &[[f64; 2]], spacing: f64) -> Vec<[f64; 2]> {
    let length = topo::measure(line).length;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "cut to a small count"
    )]
    let parts = (length / spacing)
        .round()
        .clamp(1.0, f64::from(u32::MAX >> 8)) as usize;
    #[expect(clippy::cast_precision_loss, reason = "a small count")]
    let step = length / parts as f64;
    let mut out = Vec::new();
    let (mut run, mut next) = (0.0, 0.0);
    for w in line.windows(2) {
        let l = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        while next < run + l && out.len() <= MOST {
            let f = (next - run) / l;
            out.push([0, 1].map(|k: usize| w[0][k] + (w[1][k] - w[0][k]) * f));
            next += step;
        }
        run += l;
    }
    out.extend(line.last().filter(|_| out.len() <= parts));
    out
}

/// The points in rows all over `outline`, every other row shifted by half a step.
fn over(outline: &[[f64; 2]], spacing: f64) -> Result<Vec<[f64; 2]>> {
    let low = [0, 1].map(|k: usize| outline.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min));
    let high = [0, 1].map(|k: usize| {
        outline
            .iter()
            .map(|p| p[k])
            .fold(f64::NEG_INFINITY, f64::max)
    });
    let rise = spacing * 0.75_f64.sqrt();
    let counts = [(high[0] - low[0]) / spacing, (high[1] - low[1]) / rise];
    if counts[0] * counts[1] > 100_000.0 {
        return Err(invalid());
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "checked above"
    )]
    let [columns, rows] = counts.map(|c| c.min(100_000.0) as u32 + 1);
    let mut out = Vec::new();
    for row in 0..rows {
        for column in 0..columns {
            let shift = if row % 2 == 0 { 0.25 } else { 0.75 };
            let p = [
                low[0] + (f64::from(column) + shift) * spacing,
                low[1] + (f64::from(row) + 0.5) * rise,
            ];
            if topo::contains(outline, p) {
                out.push(p);
            }
        }
    }
    Ok(out)
}

/// The family type of the plants, loaded from the library when the project has none.
fn type_of(ctx: &mut Context<'_>, given: Option<String>) -> Result<String> {
    if let Some(given) = given.filter(|g| !g.trim().is_empty()) {
        return Ok(given);
    }
    let snapshot = ctx.snapshot();
    let selected = ctx.selection().iter().find_map(|id| {
        Component::of(&*spatial::get(snapshot, *id)?).map(|c| c.family_type.to_string())
    });
    if let Some(selected) = selected {
        return Ok(selected);
    }
    let library = family_project::load_library(
        ctx,
        LoadLibrary {
            category: None,
            families: vec!["tree_broadleaf".to_owned()],
        },
    )?;
    library
        .families
        .first()
        .and_then(|f| f.types.first())
        .map(|t| t.id.0.to_string())
        .ok_or_else(invalid)
}

/// Where the middle of a component of `family_type` lies from its insertion point, which may be at
/// a corner of it.
fn middle(snapshot: &Snapshot, family_type: ObjectId) -> [f64; 2] {
    let component = Component {
        work_plane: None,
        id: family_type,
        storey: None,
        name: String::new(),
        family_type,
        offset: 0.0,
        origin: [0.0; 2],
        rotation: 0.0,
        mirror: false,
        values: std::collections::BTreeMap::new(),
    };
    match loaded::outline(snapshot, &component).as_slice() {
        [a, _, b, _] => [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])],
        _ => [0.0; 2],
    }
}

fn plant(ctx: &mut Context<'_>, p: Plant) -> Result<Planted> {
    checked_corners(&p.points, if p.closed { 3 } else { 2 })?;
    let spacing = p.spacing.unwrap_or(5.0);
    in_range(spacing, SPACING)?;
    let points = if p.closed && !p.edge {
        over(&p.points, spacing)?
    } else {
        let mut line = p.points;
        if p.closed {
            line.extend(line.first().copied());
        }
        let mut points = along(&line, spacing);
        if p.closed {
            points.pop();
        }
        points
    };
    // Where cars drive and stand nothing grows.
    let kept: Vec<Vec<[f64; 2]>> = site_region::regions(ctx.snapshot())
        .into_iter()
        .filter(|(_, r)| r.road.is_some() || r.stalls.is_some())
        .map(|(_, r)| r.outline())
        .collect();
    let points: Vec<[f64; 2]> = points
        .into_iter()
        .filter(|p| !kept.iter().any(|o| topo::contains(o, *p)))
        .collect();
    if points.is_empty() || points.len() > MOST {
        return Err(Error::new(codes::PLANT_COUNT)
            .with_arg("count", i64::try_from(points.len()).unwrap_or(i64::MAX)));
    }
    let storey = crate::wall::storey_for(ctx, p.storey)?;
    let family_type = type_of(ctx, p.family_type)?;
    let kind = family_project::resolve_type(ctx.snapshot(), &family_type)?;
    let middle = middle(ctx.snapshot(), kind.id);
    let floor = spatial::storey_elevation(ctx.snapshot(), &storey);
    let ground = site_region::ground(ctx.snapshot());
    let mut elements = Vec::new();
    let mut turn = 0.0;
    for point in points {
        // Without a terrain they stand on the storey.
        let offset = if ground.is_empty() {
            0.0
        } else {
            site_region::height(&ground, point) - floor
        };
        let (sin, cos) = f64::sin_cos(turn);
        let origin = [
            point[0] - middle[0] * cos + middle[1] * sin,
            point[1] - middle[0] * sin - middle[1] * cos,
        ];
        let placed = family_project::place(
            ctx,
            PlaceComponent {
                work_plane: None,
                storey: Some(IdParam(storey.id)),
                family_type: family_type.clone(),
                point: origin,
                rotation: Some(QuantityParam::Si(turn)),
                mirror: false,
                offset: Some(QuantityParam::Si(offset)),
                name: None,
                values: std::collections::BTreeMap::new(),
            },
        )?;
        elements.push(placed.component);
        turn = (turn + TURN) % std::f64::consts::TAU;
    }
    ctx.set_selection_after(elements.iter().map(|IdParam(id)| *id).collect());
    Ok(Planted { elements })
}

/// Registers the command of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            PLANT,
            Msg {
                message_id: "ab-cmd-plant-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-plant-description",
            }
            .message_id,
            plant,
        )
        .with_prompt(Arc::new(PointsPrompts {
            first: Msg {
                message_id: "ab-prompt-plant-first",
            }
            .message_id,
            next: Msg {
                message_id: "ab-prompt-plant-next",
            }
            .message_id,
            least: 2,
            keep: &["edge", "spacing", "type", "storey"],
            shapes: true,
        })),
    )
}
