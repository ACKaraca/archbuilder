//! The heights of roads: `archbuilder.road.level` gives a road a height at a point of its axis and
//! `archbuilder.road.mark_heights` writes the heights of roads and their crossings into a plan.

use arc_base::{ObjectId, Result};
use arc_command::prompt::{Accept, PointDims, PromptSequence, PromptStep};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use arc_doc::FieldPath;
use archbuilder_model::annotation::{self, Anchor, Annotation, Hold, Kind, Style, TagShape};
use archbuilder_model::road::{self, Road};
use archbuilder_model::site_region::Region;
use archbuilder_model::{spatial, topo, types};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::earth::road_of;
use crate::site::{in_range, invalid};
use crate::structure::ensure_valid;

/// The identifier of the command that gives a road a height.
pub const ROAD_LEVEL: &str = "archbuilder.road.level";
/// The identifier of the command that writes the heights of roads.
pub const ROAD_MARK_HEIGHTS: &str = "archbuilder.road.mark_heights";

/// A height this close to another along the axis takes its place, in meters.
const SAME: f64 = 3.0;
/// The most heights written at once.
const MOST_MARKS: usize = 500;

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Parameters of `archbuilder.road.level`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LevelRoad {
    /// The road; else the selected one, else the first.
    #[serde(default)]
    pub road: Option<IdParam>,
    /// The point `[x, y]` in meters; the place of the axis next to it counts.
    #[serde(default)]
    pub at: Option<[f64; 2]>,
    /// The height of the road there, as the heights of the ground. The road runs straight from
    /// height to height, and from the ground at an end that has none.
    #[serde(default)]
    pub height: Option<QuantityParam>,
    /// The radius of the vertical curves in meters; 0 for none, unchanged when absent.
    #[serde(default)]
    pub curve_radius: Option<f64>,
    /// Takes the height next to `at` away, or every height without `at`.
    #[serde(default)]
    pub remove: Option<bool>,
}

/// What `archbuilder.road.level` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RoadLeveled {
    /// The road.
    pub element: IdParam,
    /// Its heights: how far along the axis, and the height, in meters.
    pub heights: Vec<[f64; 2]>,
    /// Cubic meters removed.
    pub cut: f64,
    /// Cubic meters added.
    pub fill: f64,
}

/// How far along the line `axis` the point next to `p` lies.
fn way(axis: &[[f64; 2]], p: [f64; 2]) -> f64 {
    let (mut run, mut best) = (0.0, (f64::INFINITY, 0.0));
    for w in axis.windows(2) {
        let (a, b) = (w[0], w[1]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let l = d[0].hypot(d[1]);
        if l < 1.0e-9 {
            continue;
        }
        let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l).clamp(0.0, l);
        let off = (a[0] + d[0] / l * t - p[0]).hypot(a[1] + d[1] / l * t - p[1]);
        if off < best.0 {
            best = (off, run + t);
        }
        run += l;
    }
    best.1
}

fn level(ctx: &mut Context<'_>, p: LevelRoad) -> Result<RoadLeveled> {
    let id = road_of(ctx, p.road)?;
    let region = spatial::get(ctx.snapshot(), id)
        .and_then(|o| Region::from_values(&o.values))
        .ok_or_else(invalid)?;
    let road = region.road.ok_or_else(invalid)?;
    if !p.at.iter().flatten().all(|v| v.is_finite()) {
        return Err(invalid());
    }
    let at = p.at.map(|at| way(&road.axis(&region.points), at));
    let mut heights = region.heights;
    match (at, p.height, p.remove == Some(true)) {
        (None, None, true) => heights.clear(),
        (Some(at), None, true) => {
            let next = heights
                .iter()
                .enumerate()
                .min_by(|a, b| (a.1[0] - at).abs().total_cmp(&(b.1[0] - at).abs()))
                .map(|(k, _)| k)
                .ok_or_else(invalid)?;
            heights.remove(next);
        }
        (Some(at), Some(height), false) => {
            let height = crate::length(ctx, &height)?.value();
            if !height.is_finite() {
                return Err(invalid());
            }
            heights.retain(|h| (h[0] - at).abs() >= SAME);
            heights.push([at, height]);
            heights.sort_by(|a, b| a[0].total_cmp(&b[0]));
        }
        (None, None, false) if p.curve_radius.is_some() => {}
        _ => return Err(invalid()),
    }
    if heights.len() > road::MAX_HEIGHTS {
        return Err(invalid());
    }
    let value = (!heights.is_empty()).then(|| topo::list(&heights));
    ctx.txn()?
        .modify(id, FieldPath::new("road_heights"), value)?;
    if let Some(radius) = p.curve_radius {
        in_range(radius, road::CURVE_RANGE)?;
        let value = (radius > 0.0).then(|| types::length(radius));
        ctx.txn()?
            .modify(id, FieldPath::new("curve_radius"), value)?;
    }
    ensure_valid(ctx)?;
    let work = crate::earth::moved(ctx, &[id])?;
    Ok(RoadLeveled {
        element: IdParam(id),
        heights,
        cut: work.cut,
        fill: work.fill,
    })
}

/// Parameters of `archbuilder.road.mark_heights`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkHeights {
    /// The plan view; the one the application shows when absent.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// The roads; every road when absent.
    #[serde(default)]
    #[schemars(length(max = 1000))]
    pub roads: Option<Vec<IdParam>>,
    /// Marks the axis every so many meters too; only the ends and the crossings when absent.
    #[serde(default)]
    pub every: Option<f64>,
}

/// What `archbuilder.road.mark_heights` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct HeightsMarked {
    /// The new annotations; places that had one keep it.
    pub annotations: Vec<IdParam>,
    /// The view.
    pub view: IdParam,
}

/// The points of the roads `list` to mark: the ends, the crossings with their corners, and points
/// `every` so many meters.
fn points(
    snapshot: &arc_doc::Snapshot,
    list: &[(ObjectId, Road, Vec<[f64; 2]>)],
    every: Option<f64>,
) -> Vec<[f64; 2]> {
    let is = |id: &ObjectId| list.iter().any(|(r, ..)| r == id);
    let crossings = road::crossings(snapshot);
    let mut out: Vec<[f64; 2]> = crossings
        .iter()
        .filter(|c| c.roads.iter().any(is))
        .flat_map(|c| std::iter::once(c.center).chain(c.corners.iter().copied()))
        .collect();
    for (_, road, given) in list {
        let axis = road.axis(given);
        out.extend(axis.first());
        if let Some(every) = every {
            // The way still to go to the next mark.
            let mut left = every;
            for w in axis.windows(2) {
                let (a, b) = (w[0], w[1]);
                let l = (b[0] - a[0]).hypot(b[1] - a[1]);
                let mut t = left;
                while t < l && out.len() <= MOST_MARKS {
                    out.push([a[0] + (b[0] - a[0]) * t / l, a[1] + (b[1] - a[1]) * t / l]);
                    t += every;
                }
                left = t - l;
            }
        }
        out.extend(axis.last());
    }
    out
}

fn mark_heights(ctx: &mut Context<'_>, p: MarkHeights) -> Result<HeightsMarked> {
    let view = crate::annotation::view_of(ctx, p.view)?;
    if let Some(every) = p.every {
        in_range(every, (1.0, 10_000.0))?;
    }
    let snapshot = ctx.txn()?.snapshot().clone();
    let wanted: Option<Vec<ObjectId>> = p
        .roads
        .map(|list| list.into_iter().map(|IdParam(id)| id).collect());
    let roads: Vec<(ObjectId, Road, Vec<[f64; 2]>)> = road::all(&snapshot)
        .into_iter()
        .filter(|(id, _)| wanted.as_ref().is_none_or(|w| w.contains(id)))
        .filter_map(|(id, r)| Some((id, r.road?, r.points)))
        .collect();
    if roads.is_empty() {
        return Err(arc_base::Error::new(crate::error::codes::NOTHING_SELECTED));
    }
    let mut taken: Vec<[f64; 2]> = annotation::of_view(&snapshot, view)
        .iter()
        .filter(|e| e.annotation.kind == Kind::SpotElevation)
        .filter_map(|e| e.annotation.anchors.first())
        .map(|a| a.at)
        .collect();
    let mut made = Vec::new();
    for at in points(&snapshot, &roads, p.every) {
        if taken
            .iter()
            .any(|t| (t[0] - at[0]).hypot(t[1] - at[1]) < 0.5)
        {
            continue;
        }
        if made.len() == MOST_MARKS {
            break;
        }
        taken.push(at);
        let mark = Annotation {
            kind: Kind::SpotElevation,
            anchors: vec![Anchor::free(at)],
            style: Style::Aligned,
            rotation: 0.0,
            offset: 0.0,
            text: None,
            wrap: None,
            position: None,
            leader: false,
            shape: TagShape::Box,
            hold: Hold::Free,
            held: Vec::new(),
        };
        made.push(IdParam(crate::annotation::make(ctx, view, &mark)?));
    }
    Ok(HeightsMarked {
        annotations: made,
        view: IdParam(view),
    })
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let place = PromptStep::new(
        "at",
        Msg {
            message_id: "ab-prompt-road-level-at",
        }
        .message_id,
        Accept::Point {
            dims: PointDims::Two,
        },
    );
    let height = PromptStep::new(
        "height",
        Msg {
            message_id: "ab-prompt-road-level-height",
        }
        .message_id,
        Accept::Distance {
            min: Some(types::COORDINATE_RANGE.0),
            max: Some(types::COORDINATE_RANGE.1),
        },
    );
    registry.register(
        CommandSpec::new(
            ROAD_LEVEL,
            Msg {
                message_id: "ab-cmd-road-level-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-road-level-description",
            }
            .message_id,
            level,
        )
        .with_prompts(PromptSequence::new().step(place).step(height)),
    )?;
    registry.register(CommandSpec::new(
        ROAD_MARK_HEIGHTS,
        Msg {
            message_id: "ab-cmd-road-mark-heights-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-road-mark-heights-description",
        }
        .message_id,
        mark_heights,
    ))
}
