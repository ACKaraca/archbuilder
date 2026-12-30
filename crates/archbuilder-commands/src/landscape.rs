//! What stands and lies around a building ([`archbuilder_model::landscape`]):
//! `archbuilder.site.set_works` lays pavers and water pipes on regions of the site,
//! `archbuilder.site.enclose` draws a fence or a garden wall that follows the ground, and
//! `archbuilder.roof.make_green` puts the layers of a green roof on roofs and floors.

use std::sync::Arc;

use arc_base::{Dimension, Error, ObjectId, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use arc_doc::{FieldPath, Value};
use archbuilder_model::element_type::{self as et, Function, Layers, TypeKind};
use archbuilder_model::expr::{Evaluated, Stored};
use archbuilder_model::landscape::{Watering, Way, Works};
use archbuilder_model::site_region::{self, height};
use archbuilder_model::tiling::Tiling;
use archbuilder_model::types::{self, FLOOR, RAILING_TYPE, ROOF, SITE_REGION};
use archbuilder_model::{names, railing::RailingType, spatial, topo};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::circulation::{CreateRailing, DefineRailingType, create_railing, define_railing_type};
use crate::element_type::{DuplicateType, FunctionParam, LayerParam, SetType};
use crate::family_project::{LoadLibrary, load_library};
use crate::points::PointsPrompts;
use crate::site::{checked_corners, in_range};
use crate::structure::ensure_valid;
use crate::tiling::PatternParam;
use crate::wall::{CreateWall, create_wall};

/// Identifier of the command that lays pavers and water pipes on regions.
pub const SET_WORKS: &str = "archbuilder.site.set_works";
/// Identifier of the command that draws fences and garden walls.
pub const ENCLOSE: &str = "archbuilder.site.enclose";
/// Identifier of the command that makes roofs green.
pub const MAKE_GREEN: &str = "archbuilder.roof.make_green";

/// The most pieces of one fence or wall.
const MOST: usize = 1000;
/// How far the ground may rise under one step of a garden wall, in meters.
const STEP: f64 = 0.2;

type P = [f64; 2];

struct Message {
    message_id: &'static str,
}

fn invalid() -> Error {
    Error::new(PARAMS_INVALID)
}

/// Pavers as a command parameter.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PavingParam {
    /// The length of a paver, along the longest side of the region.
    pub length: QuantityParam,
    /// Its width; the length when absent.
    #[serde(default)]
    pub width: Option<QuantityParam>,
    /// The width of the joints; none when absent.
    #[serde(default)]
    pub joint: Option<QuantityParam>,
    /// The turn from the longest side.
    #[serde(default)]
    pub angle: Option<QuantityParam>,
    /// `grid` (default), `half` or `third`: how far each row is moved.
    #[serde(default)]
    pub pattern: PatternParam,
}

/// Watering as a command parameter.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WateringParam {
    /// `sprinkler` (default) or `drip`.
    #[serde(default)]
    pub way: Option<String>,
    /// The distance between two sprinklers (4 m) or two drippers on a line (33 cm).
    #[serde(default)]
    pub spacing: Option<QuantityParam>,
    /// The distance between two drip lines; 50 cm when absent.
    #[serde(default)]
    pub row: Option<QuantityParam>,
    /// What one sprinkler (200) or dripper (2) gives, in liters an hour.
    #[serde(default)]
    pub head: Option<f64>,
    /// What the tap or the pump gives, in liters a minute; 30 when absent.
    #[serde(default)]
    pub source: Option<f64>,
    /// The water wanted, in millimeters a day; 5 when absent.
    #[serde(default)]
    pub need: Option<f64>,
}

/// Parameters of `archbuilder.site.set_works`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetWorks {
    /// The regions; the selected ones when absent.
    #[serde(default)]
    pub regions: Option<Vec<IdParam>>,
    /// The pavers; without them the regions have none.
    #[serde(default)]
    pub paving: Option<PavingParam>,
    /// The watering; without it the regions have none.
    #[serde(default)]
    pub watering: Option<WateringParam>,
}

/// What `archbuilder.site.set_works` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SetWorksResult {
    /// The regions.
    pub regions: usize,
}

fn measured(
    ctx: &Context<'_>,
    given: Option<&QuantityParam>,
    dimension: Dimension,
    usual: f64,
) -> Result<f64> {
    given.map_or(Ok(usual), |q| ctx.quantity(q, dimension).map(|q| q.value()))
}

fn works(ctx: &Context<'_>, p: &SetWorks) -> Result<Works> {
    let length = |q, usual| measured(ctx, q, Dimension::LENGTH, usual);
    let paving = match &p.paving {
        None => None,
        Some(t) => {
            let along = length(Some(&t.length), 0.0)?;
            let made = Tiling {
                size: [along, length(t.width.as_ref(), along)?],
                joint: length(t.joint.as_ref(), 0.0)?,
                angle: measured(ctx, t.angle.as_ref(), Dimension::ANGLE, 0.0)?,
                pattern: t.pattern.into(),
                ..Tiling::default()
            };
            Some(made)
                .filter(Tiling::valid)
                .map(Some)
                .ok_or_else(invalid)?
        }
    };
    let watering = match &p.watering {
        None => None,
        Some(w) => {
            let way = match w.way.as_deref() {
                None | Some("sprinkler") => Way::Sprinkler,
                Some("drip") => Way::Drip,
                Some(_) => return Err(invalid()),
            };
            let usual = Watering::of(way);
            let made = Watering {
                way,
                spacing: length(w.spacing.as_ref(), usual.spacing)?,
                row: length(w.row.as_ref(), usual.row)?,
                head: w.head.unwrap_or(usual.head),
                source: w.source.unwrap_or(usual.source),
                need: w.need.unwrap_or(usual.need),
            };
            Some(made)
                .filter(Watering::valid)
                .map(Some)
                .ok_or_else(invalid)?
        }
    };
    Ok(Works { paving, watering })
}

fn set_works(ctx: &mut Context<'_>, p: SetWorks) -> Result<SetWorksResult> {
    let regions = crate::tiling::meant(ctx, p.regions.as_ref(), SITE_REGION)?;
    if regions.is_empty() {
        return Err(invalid());
    }
    let made = works(ctx, &p)?;
    let value = if made == Works::default() {
        None
    } else {
        let text = serde_json::to_string(&made).map_err(|_| invalid())?;
        Some(Value::String(text))
    };
    for id in &regions {
        let kept = spatial::get(ctx.snapshot(), *id)
            .and_then(|o| o.values.get(types::site_region::WORKS).cloned());
        if kept.unwrap_or_default() != value {
            ctx.txn()?
                .modify(*id, FieldPath::new("works"), value.clone())?;
        }
    }
    ensure_valid(ctx)?;
    Ok(SetWorksResult {
        regions: regions.len(),
    })
}

/// What is drawn along a line of the site.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EnclosureParam {
    /// A fence: a railing with a post at even distances.
    #[default]
    Fence,
    /// A wall in level steps.
    Wall,
    /// The fence of a building site, 2 m high when nothing is said.
    Site,
}

/// What closes a gate.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GateParam {
    /// Nothing: a gap.
    #[default]
    Gap,
    /// One leaf on hinges.
    Hinged,
    /// Two leaves on hinges.
    HingedDouble,
    /// One leaf that slides beside the fence.
    Sliding,
}

/// Parameters of `archbuilder.site.enclose`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Enclose {
    /// The line in meters; the points of `property_line` without it.
    #[serde(default)]
    #[schemars(length(max = 500))]
    pub points: Option<Vec<[f64; 2]>>,
    /// Whether the line goes back to its start.
    #[serde(default)]
    pub closed: bool,
    /// The property line to go along.
    #[serde(default)]
    pub property_line: Option<IdParam>,
    /// `fence` (default), `wall` or `site`.
    #[serde(default)]
    pub kind: EnclosureParam,
    /// The height above the ground; 1.5 m when absent, 2 m for a building site.
    #[serde(default)]
    pub height: Option<QuantityParam>,
    /// The distance between two posts of a fence; 2.5 m when absent.
    #[serde(default)]
    pub spacing: Option<QuantityParam>,
    /// The thickness of a wall; 20 cm when absent.
    #[serde(default)]
    pub thickness: Option<QuantityParam>,
    /// How deep a wall goes into the ground; 50 cm when absent.
    #[serde(default)]
    pub depth: Option<QuantityParam>,
    /// Gates left open: how far along the line each begins and how wide it is, in meters.
    #[serde(default)]
    #[schemars(length(max = 50))]
    pub gates: Vec<[f64; 2]>,
    /// `gap` (default), `hinged`, `hinged_double` or `sliding`: the leaves of the gates, which
    /// stand open.
    #[serde(default)]
    pub leaves: GateParam,
    /// Whether the leaves are on the other side: they are inside a closed line, or on the left
    /// of an open one.
    #[serde(default)]
    pub outward: bool,
    /// The storey; else that of the selection, else the lowest.
    #[serde(default)]
    pub storey: Option<IdParam>,
}

/// What `archbuilder.site.enclose` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Enclosed {
    /// The railings or the walls.
    pub elements: Vec<IdParam>,
    /// Their length together, in meters.
    pub length: f64,
    /// The leaves of the gates.
    pub leaves: Vec<IdParam>,
}

/// The parts of `line` between the gates and outside `roads`, each with points at most `step`
/// apart; the corners of the line stay points.
fn stretches(line: &[P], step: f64, gates: &[[f64; 2]], roads: &[Vec<P>]) -> Result<Vec<Vec<P>>> {
    let mut out: Vec<Vec<P>> = vec![Vec::new()];
    let mut run = 0.0;
    let mut count = 0;
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        if length < 1.0e-3 {
            continue;
        }
        // Where something begins or ends along this side.
        let mut cuts: Vec<f64> = vec![0.0, length];
        for [from, wide] in gates {
            cuts.extend([from - run, from + wide - run]);
        }
        for road in roads {
            for (p, q) in road.iter().zip(road.iter().cycle().skip(1)) {
                let (d, e) = ([b[0] - a[0], b[1] - a[1]], [q[0] - p[0], q[1] - p[1]]);
                let cross = d[0] * e[1] - d[1] * e[0];
                if cross.abs() > 1.0e-12 {
                    let v = [p[0] - a[0], p[1] - a[1]];
                    let t = (v[0] * e[1] - v[1] * e[0]) / cross;
                    let s = (v[0] * d[1] - v[1] * d[0]) / cross;
                    if (0.0..=1.0).contains(&s) {
                        cuts.push(t * length);
                    }
                }
            }
        }
        cuts.retain(|t| (0.0..=length).contains(t));
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() < 1.0e-3);
        let at = |t: f64| {
            let f = t / length;
            [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]
        };
        for c in cuts.windows(2) {
            let middle = f64::midpoint(c[0], c[1]);
            let open = gates
                .iter()
                .any(|[from, wide]| (*from..=from + wide).contains(&(run + middle)))
                || roads.iter().any(|r| topo::contains(r, at(middle)));
            if open {
                if out.last().is_some_and(|l| !l.is_empty()) {
                    out.push(Vec::new());
                }
                continue;
            }
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "cut to a small count"
            )]
            let parts = ((c[1] - c[0]) / step - 1.0e-6).ceil().clamp(1.0, 1.0e6) as u32;
            count += parts as usize;
            if count > MOST {
                return Err(invalid());
            }
            if let Some(last) = out.last_mut() {
                if last.is_empty() {
                    last.push(at(c[0]));
                }
                last.extend(
                    (1..=parts).map(|k| at(c[0] + (c[1] - c[0]) * f64::from(k) / f64::from(parts))),
                );
            }
        }
        run += length;
    }
    out.retain(|l| l.len() > 1);
    Ok(out)
}

/// The line to enclose, its end included when it is closed.
fn line_of(ctx: &Context<'_>, p: &Enclose) -> Result<Vec<P>> {
    if let Some(points) = &p.points {
        checked_corners(points, if p.closed { 3 } else { 2 })?;
        let mut line = points.clone();
        if p.closed {
            line.extend(points.first());
        }
        return Ok(line);
    }
    let of = p.property_line.map(|i| vec![i]);
    let found = crate::tiling::meant(ctx, of.as_ref(), types::PROPERTY_LINE)?;
    (found.first())
        .and_then(|id| spatial::get(ctx.snapshot(), *id))
        .and_then(|o| topo::line_points(&o.values))
        .filter(|l| l.len() > 1)
        .ok_or_else(invalid)
}

/// The railing type of a fence, made once for each height and distance of posts.
fn fence_type(ctx: &mut Context<'_>, height: f64, spacing: f64, site: bool) -> Result<ObjectId> {
    let wanted = RailingType {
        height,
        post_size: 0.06,
        // A site fence is denser, which also keeps its type apart.
        baluster_spacing: if site { 0.1 } else { 0.12 },
        post_spacing: Some(spacing),
        ..RailingType::default()
    };
    let found = spatial::objects(ctx.snapshot(), RAILING_TYPE)
        .into_iter()
        .find(|t| RailingType::from_values(&t.values).as_ref() == Some(&wanted));
    if let Some(found) = found {
        return Ok(found.id);
    }
    let turkish = spatial::language(ctx.snapshot()) == Some("tr");
    let words = if site {
        archbuilder_model::site_works::FENCE
    } else {
        ["Fence", "Çit"]
    };
    let word = words[usize::from(turkish)];
    let si = |v: f64| Some(QuantityParam::Si(v));
    let made = define_railing_type(
        ctx,
        DefineRailingType {
            name: Some(format!("{word} {:.0}", height * 1000.0)),
            height: si(height),
            post_size: si(wanted.post_size),
            baluster_spacing: si(wanted.baluster_spacing),
            post_spacing: si(spacing),
            ..DefineRailingType::default()
        },
    )?;
    Ok(made.type_id.0)
}

fn enclose(ctx: &mut Context<'_>, p: Enclose) -> Result<Enclosed> {
    let line = line_of(ctx, &p)?;
    let length =
        |q: &Option<QuantityParam>, usual| measured(ctx, q.as_ref(), Dimension::LENGTH, usual);
    let site = p.kind == EnclosureParam::Site;
    let high = length(&p.height, if site { 2.0 } else { 1.5 })?;
    let spacing = length(&p.spacing, 2.5)?;
    let thick = length(&p.thickness, 0.2)?;
    let depth = length(&p.depth, 0.5)?;
    in_range(high, archbuilder_model::railing::HEIGHT_LIMITS)?;
    in_range(spacing, archbuilder_model::railing::POST_SPACING_RANGE)?;
    in_range(depth, (0.0, 5.0))?;
    if !p.gates.iter().flatten().all(|v| v.is_finite() && *v >= 0.0) {
        return Err(invalid());
    }
    let fence = p.kind != EnclosureParam::Wall;
    let roads: Vec<Vec<P>> = site_region::regions(ctx.snapshot())
        .into_iter()
        .filter(|(_, r)| r.road.is_some())
        .map(|(_, r)| r.outline())
        .collect();
    let step = if fence { spacing } else { 1.0 };
    let parts = stretches(&line, step, &p.gates, &roads)?;
    let storey = crate::wall::storey_for(ctx, p.storey)?;
    let floor = spatial::storey_elevation(ctx.snapshot(), &storey);
    let ground = site_region::ground(ctx.snapshot());
    // Without a terrain it stands on the storey.
    let z = |p: P| {
        if ground.is_empty() {
            0.0
        } else {
            height(&ground, p) - floor
        }
    };
    let mut out = Enclosed {
        elements: Vec::new(),
        length: 0.0,
        leaves: Vec::new(),
    };
    let kind = if fence {
        Some(fence_type(ctx, high, spacing, site)?.to_string())
    } else {
        None
    };
    for part in &parts {
        out.length += topo::measure(part).length;
        if fence {
            let made = create_railing(
                ctx,
                CreateRailing {
                    storey: Some(IdParam(storey.id)),
                    points: Some(part.iter().map(|q| vec![q[0], q[1], z(*q)]).collect()),
                    railing_type: kind.clone(),
                    ..CreateRailing::default()
                },
            )?;
            out.elements.push(made.railing);
            continue;
        }
        for [a, b, foot, top] in steps(part, &z) {
            let made = create_wall(
                ctx,
                CreateWall {
                    start: [a[0], a[1]],
                    end: [b[0], b[1]],
                    storey: Some(IdParam(storey.id)),
                    thickness: Some(QuantityParam::Si(thick)),
                    height: Some(QuantityParam::Si(top[0] - foot[0] + high + depth)),
                    base_offset: Some(QuantityParam::Si(foot[0] - depth)),
                    ..CreateWall::default()
                },
            )?;
            out.elements.push(made.wall);
        }
    }
    if out.elements.is_empty() {
        return Err(invalid());
    }
    if p.leaves != GateParam::Gap {
        out.leaves = leaves(ctx, &line, &p, (storey.id, high), &z)?;
        ensure_valid(ctx)?;
    }
    ctx.set_selection_after(out.elements.iter().map(|IdParam(id)| *id).collect());
    Ok(out)
}

/// The point `way` meters along `line`; its end beyond it.
fn point_at(line: &[P], way: f64) -> Option<P> {
    let mut left = way;
    for w in line.windows(2) {
        let long = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        if left <= long && long > 0.0 {
            return Some([0, 1].map(|k| w[0][k] + (w[1][k] - w[0][k]) * left / long));
        }
        left -= long;
    }
    line.last().copied()
}

/// The open leaves of the gates along `line`: hinged ones stand across it, a sliding one beside
/// what it slides along.
fn leaves(
    ctx: &mut Context<'_>,
    line: &[P],
    p: &Enclose,
    (storey, high): (ObjectId, f64),
    z: &impl Fn(P) -> f64,
) -> Result<Vec<IdParam>> {
    /// The depth of the post of a leaf, and how far a sliding leaf stands from the fence.
    const POST: f64 = 0.1;
    const BESIDE: f64 = 0.12;
    let library = load_library(
        ctx,
        LoadLibrary {
            category: None,
            families: vec!["gate_leaf".to_owned()],
        },
    )?;
    let kind = library.families.first().and_then(|f| f.types.first());
    let kind = kind.map(|t| t.id.0).ok_or_else(invalid)?;
    let closed = line.len() > 3 && line.first() == line.last();
    // A closed line that runs clockwise has its inside on the right.
    let left = (!closed || topo::area(line) > 0.0) != p.outward;
    let side = if left { 1.0 } else { -1.0 };
    let mut out = Vec::new();
    for [from, wide] in &p.gates {
        let (Some(a), Some(b)) = (point_at(line, *from), point_at(line, from + wide)) else {
            continue;
        };
        let long = (b[0] - a[0]).hypot(b[1] - a[1]);
        if long < 0.7 {
            return Err(invalid());
        }
        let u = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
        let n = [-u[1] * side, u[0] * side];
        // Where each leaf begins, where it points and how long it is.
        let made: Vec<(P, P, f64)> = match p.leaves {
            GateParam::Gap => Vec::new(),
            GateParam::Hinged => vec![(a, n, long)],
            GateParam::HingedDouble => vec![(a, n, long / 2.0), (b, n, long / 2.0)],
            GateParam::Sliding => {
                let start = [0, 1].map(|k| b[k] + n[k] * BESIDE);
                vec![(start, u, long)]
            }
        };
        for (at, along, length) in made {
            // The post of the hinges stands in the gap, not in the fence.
            let into = match p.leaves {
                GateParam::Sliding => 0.0,
                _ if at == a => POST / 2.0,
                _ => -POST / 2.0,
            };
            let middle = [0, 1].map(|k| at[k] + u[k] * into + along[k] * length / 2.0);
            let sizes = [("Width", length), ("Height", high)];
            let id = crate::fire_water::place(
                ctx,
                storey,
                kind,
                (middle, along[1].atan2(along[0]), z(at)),
                [length, POST],
                sizes
                    .map(|(k, v)| (k.to_owned(), Stored::Literal(Evaluated::Number(v))))
                    .into(),
            )?;
            out.push(IdParam(id));
        }
    }
    Ok(out)
}

/// The level steps of a wall along `line`: the ends of each, and the lowest and the highest
/// ground under it. A step ends at a corner and where the ground has risen by [`STEP`].
fn steps(line: &[P], z: &impl Fn(P) -> f64) -> Vec<[[f64; 2]; 4]> {
    let mut out: Vec<[[f64; 2]; 4]> = Vec::new();
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (za, zb) = (z(a), z(b));
        if let Some([from, to, low, high]) = out.last_mut() {
            let (d, e) = (
                [to[0] - from[0], to[1] - from[1]],
                [b[0] - a[0], b[1] - a[1]],
            );
            let straight = (d[0] * e[1] - d[1] * e[0]).abs()
                < 1.0e-6 * d[0].hypot(d[1]) * e[0].hypot(e[1])
                && d[0] * e[0] + d[1] * e[1] > 0.0;
            let (l, h) = (low[0].min(zb), high[0].max(zb));
            if straight && h - l <= STEP {
                *to = b;
                (low[0], high[0]) = (l, h);
                continue;
            }
        }
        out.push([a, b, [za.min(zb), 0.0], [za.max(zb), 0.0]]);
    }
    out
}

/// How much grows on a green roof.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GreenParam {
    /// Sedum and herbs on 10 cm of substrate.
    #[default]
    Extensive,
    /// Grasses and small shrubs on 20 cm.
    SemiIntensive,
    /// A garden on 40 cm.
    Intensive,
}

/// Parameters of `archbuilder.roof.make_green`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MakeGreen {
    /// The roofs and floors; the selected ones when absent.
    #[serde(default)]
    pub objects: Option<Vec<IdParam>>,
    /// `extensive` (default), `semi_intensive` or `intensive`.
    #[serde(default)]
    pub kind: GreenParam,
    /// The thickness of the substrate, in place of that of `kind`.
    #[serde(default)]
    pub substrate: Option<QuantityParam>,
}

/// What `archbuilder.roof.make_green` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct MadeGreen {
    /// The roofs and floors.
    pub elements: Vec<IdParam>,
    /// The load of the new layers full of water, in kN/m².
    pub load: f64,
}

/// The layers of a green roof from the top: the function, the name in English and Turkish, the
/// thickness and the density full of water in kg/m³. The substrate has its own thickness.
const GREEN: [(FunctionParam, &str, &str, f64, f64); 6] = [
    (
        FunctionParam::Finish,
        "Planting, grass",
        "Bitki örtüsü, çim",
        0.03,
        400.0,
    ),
    (
        FunctionParam::Substrate,
        "Soil substrate",
        "Bitki toprağı",
        0.0,
        1500.0,
    ),
    (
        FunctionParam::Membrane,
        "Filter fleece membrane",
        "Filtre keçesi örtü",
        0.0,
        0.0,
    ),
    (
        FunctionParam::Substrate,
        "Drainage gravel",
        "Drenaj çakılı",
        0.05,
        1800.0,
    ),
    (
        FunctionParam::Membrane,
        "Protection mat membrane",
        "Koruma keçesi örtü",
        0.0,
        0.0,
    ),
    (
        FunctionParam::Membrane,
        "Root barrier membrane",
        "Kök tutucu örtü",
        0.0,
        0.0,
    ),
];

/// The load of the layers of a green roof with `soil` meters of substrate, full of water, in kN/m².
#[must_use]
pub fn green_load(soil: f64) -> f64 {
    (GREEN.iter().enumerate())
        .map(|(k, l)| if k == 1 { soil } else { l.3 } * l.4 * 9.81 / 1000.0)
        .sum()
}

const fn param_of(f: Function) -> FunctionParam {
    match f {
        Function::Structure => FunctionParam::Structure,
        Function::Substrate => FunctionParam::Substrate,
        Function::Thermal => FunctionParam::Thermal,
        Function::Membrane => FunctionParam::Membrane,
        Function::Finish => FunctionParam::Finish,
    }
}

fn make_green(ctx: &mut Context<'_>, p: MakeGreen) -> Result<MadeGreen> {
    let mut objects = crate::tiling::meant(ctx, p.objects.as_ref(), ROOF).unwrap_or_default();
    let floors = match &p.objects {
        // Both kinds may be given together.
        Some(all) => {
            let of = |key: &str| -> Vec<ObjectId> {
                (all.iter().map(|i| i.0))
                    .filter(|i| spatial::type_of(ctx.snapshot(), *i).as_deref() == Some(key))
                    .collect()
            };
            objects = of(ROOF);
            of(FLOOR)
        }
        None => crate::tiling::meant(ctx, None, FLOOR)?,
    };
    if objects.is_empty() && floors.is_empty() {
        return Err(invalid());
    }
    let usual = match p.kind {
        GreenParam::Extensive => 0.1,
        GreenParam::SemiIntensive => 0.2,
        GreenParam::Intensive => 0.4,
    };
    let soil = measured(ctx, p.substrate.as_ref(), Dimension::LENGTH, usual)?;
    in_range(soil, (0.03, 2.0))?;
    let turkish = spatial::language(ctx.snapshot()) == Some("tr");
    let mut out = MadeGreen {
        elements: Vec::new(),
        load: green_load(soil),
    };
    for (kind, ids) in [(TypeKind::Roof, objects), (TypeKind::Floor, floors)] {
        for id in ids {
            let object = spatial::get(ctx.snapshot(), id).ok_or_else(invalid)?;
            let old = et::type_of(ctx.snapshot(), kind, &object.values).ok_or_else(invalid)?;
            let layers = Layers::from_values(&old.values).ok_or_else(invalid)?;
            // One that is green already stays as it is.
            if (layers.layers.iter()).any(|l| {
                names::same(&l.material, GREEN[5].1) || names::same(&l.material, GREEN[5].2)
            }) {
                continue;
            }
            let word = if turkish {
                "yeşil çatı"
            } else {
                "green roof"
            };
            let name = format!("{}, {word} {:.0}", et::name(&old), soil * 1000.0);
            let made = spatial::objects(ctx.snapshot(), kind.key())
                .into_iter()
                .find(|t| names::same(et::name(t), &name));
            let new = if let Some(made) = made {
                made.id
            } else {
                green_type(ctx, old.id, name, &layers, soil, turkish)?
            };
            crate::element_type::assign(ctx, id, kind, new)?;
            if kind == TypeKind::Floor {
                // A floor hangs from its top: it goes up by what lies on it now.
                let rise = GREEN.iter().map(|l| l.3).sum::<f64>() + soil;
                for (at, field) in [
                    (types::floor::TOP_OFFSET, "top_offset"),
                    (types::floor::END_HEIGHT, "end_height"),
                ] {
                    if let Some(v) = types::meters(&object.values, at) {
                        ctx.txn()?.modify(
                            id,
                            FieldPath::new(field),
                            Some(types::length(v + rise)),
                        )?;
                    }
                }
            }
            out.elements.push(IdParam(id));
        }
    }
    ensure_valid(ctx)?;
    Ok(out)
}

/// A copy of the type `old` with the green layers over its `layers`.
fn green_type(
    ctx: &mut Context<'_>,
    old: ObjectId,
    name: String,
    layers: &Layers,
    soil: f64,
    turkish: bool,
) -> Result<ObjectId> {
    let copy = crate::element_type::duplicate_type(
        ctx,
        DuplicateType {
            element_type: IdParam(old),
            name: Some(name),
        },
    )?
    .element_type
    .ok_or_else(invalid)?;
    let green = GREEN.iter().enumerate().map(|(k, l)| LayerParam {
        function: l.0,
        material: if turkish { l.2 } else { l.1 }.to_owned(),
        thickness: QuantityParam::Si(if k == 1 { soil } else { l.3 }),
    });
    let below = layers.layers.iter().map(|l| LayerParam {
        function: param_of(l.function),
        material: l.material.clone(),
        thickness: QuantityParam::Si(l.thickness),
    });
    crate::element_type::set_type(
        ctx,
        SetType {
            layers: Some(green.chain(below).collect()),
            core: Some([layers.core.0 + GREEN.len(), layers.core.1 + GREEN.len()]),
            ..SetType::of(copy)
        },
    )?;
    Ok(copy.0)
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let messages = [
        Message {
            message_id: "ab-cmd-site-set-works-label",
        },
        Message {
            message_id: "ab-cmd-site-set-works-description",
        },
        Message {
            message_id: "ab-cmd-site-enclose-label",
        },
        Message {
            message_id: "ab-cmd-site-enclose-description",
        },
        Message {
            message_id: "ab-cmd-roof-make-green-label",
        },
        Message {
            message_id: "ab-cmd-roof-make-green-description",
        },
    ];
    let m = |k: usize| messages[k].message_id;
    registry.register(CommandSpec::new(SET_WORKS, m(0), m(1), set_works))?;
    registry.register(
        CommandSpec::new(ENCLOSE, m(2), m(3), enclose).with_prompt(Arc::new(PointsPrompts {
            first: Message {
                message_id: "ab-prompt-enclose-first",
            }
            .message_id,
            next: Message {
                message_id: "ab-prompt-enclose-next",
            }
            .message_id,
            least: 2,
            keep: &[
                "kind",
                "height",
                "spacing",
                "thickness",
                "depth",
                "gates",
                "storey",
            ],
            shapes: true,
        })),
    )?;
    registry.register(CommandSpec::new(MAKE_GREEN, m(4), m(5), make_green))
}
