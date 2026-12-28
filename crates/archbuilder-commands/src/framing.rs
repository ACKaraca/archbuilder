//! `archbuilder.beam_system.create` fills a boundary with beams by a spacing rule;
//! `archbuilder.truss.create` places a truss between two points. Edits go through
//! `archbuilder.property.set` and the modify commands.

use arc_base::{Dimension, Error, Result};
use arc_command::prompt::{Accept, PointDims, PromptSequence, PromptStep};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use archbuilder_model::framing::{BeamSystem, SpacingRule, Truss, TrussKind};
use archbuilder_model::spatial;
use archbuilder_model::structural::DEFAULT_HEIGHT;
use archbuilder_model::types::{self, BEAM_SYSTEM, FLOOR, TRUSS};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::structural::{MemberCreated, ensure_section, made, next_name};
use crate::structure::{create, ensure_valid, language};
use crate::wall::storey_for;

/// The identifier of the create-beam-system command.
pub const BEAM_SYSTEM_CREATE: &str = "archbuilder.beam_system.create";
/// The identifier of the create-truss command.
pub const TRUSS_CREATE: &str = "archbuilder.truss.create";

/// The section of a beam system's members without one.
pub const DEFAULT_JOIST_SECTION: &str = "IPE200";
/// The section of a truss's chords without one.
pub const DEFAULT_CHORD_SECTION: &str = "SHS100x5";
/// The section of a truss's web members without one.
pub const DEFAULT_WEB_SECTION: &str = "SHS60x4";

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

fn meters(ctx: &Context<'_>, q: Option<&QuantityParam>, default: f64) -> Result<f64> {
    q.map_or(Ok(default), |q| crate::length(ctx, q).map(|q| q.value()))
}

/// The storey and the height the members stand at without one: the level above, else 3 m.
fn storey_and_height(
    ctx: &Context<'_>,
    storey: Option<IdParam>,
) -> Result<(arc_base::ObjectId, f64)> {
    let storey = storey_for(ctx, storey)?;
    let level = spatial::storey_elevation(ctx.snapshot(), &storey);
    let above = spatial::level_above(ctx.snapshot(), &storey)
        .and_then(|l| types::meters(&l.values, types::level::ELEVATION))
        .map_or(DEFAULT_HEIGHT, |e| e - level);
    Ok((storey.id, above))
}

/// Parameters of `archbuilder.beam_system.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BeamSystemParams {
    /// The boundary; else the outer boundary of the selected floor.
    #[serde(default)]
    pub points: Option<Vec<[f64; 2]>>,
    /// The direction the members run; else along the longer side of the boundary's box.
    #[serde(default)]
    pub direction: Option<QuantityParam>,
    /// `distance` (default), `number` or `max_spacing`.
    #[serde(default)]
    pub rule: Option<String>,
    /// The spacing.
    #[serde(default)]
    pub spacing: Option<QuantityParam>,
    /// The number of members, for the `number` rule.
    #[serde(default)]
    pub count: Option<i64>,
    /// The top of the members above the level.
    #[serde(default)]
    pub z: Option<QuantityParam>,
    /// The section: identifier, name or designation.
    #[serde(default)]
    pub section: Option<String>,
    /// The storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
}

/// Parameters of `archbuilder.truss.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrussParams {
    /// The start, `[x, y]` in meters.
    pub start: [f64; 2],
    /// The end.
    pub end: [f64; 2],
    /// The bottom chord above the level.
    #[serde(default)]
    pub z: Option<QuantityParam>,
    /// The height between the chord axes; else a tenth of the span.
    #[serde(default)]
    pub height: Option<QuantityParam>,
    /// The number of panels.
    #[serde(default)]
    pub panels: Option<i64>,
    /// `pratt` (default), `howe`, `warren` or `bowstring`.
    #[serde(default)]
    pub kind: Option<String>,
    /// The section of the chords.
    #[serde(default)]
    pub section: Option<String>,
    /// The section of the verticals and diagonals.
    #[serde(default)]
    pub web_section: Option<String>,
    /// The storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
}

fn beam_system(ctx: &mut Context<'_>, p: BeamSystemParams) -> Result<MemberCreated> {
    let snapshot = ctx.snapshot();
    let points = match p.points {
        Some(points) => points,
        None => ctx
            .selection()
            .iter()
            .filter(|id| spatial::type_of(snapshot, **id).as_deref() == Some(FLOOR))
            .find_map(|id| spatial::get(snapshot, *id))
            .and_then(|o| archbuilder_model::floor::Derived::of(snapshot, &o))
            .and_then(|f| f.boundary.loops.first().cloned())
            .ok_or_else(|| Error::new(crate::error::codes::NOTHING_SELECTED))?,
    };
    let (storey, above) = storey_and_height(ctx, p.storey)?;
    let span = |k: usize| {
        let (lo, hi) = points.iter().fold((f64::MAX, f64::MIN), |(lo, hi), q| {
            (lo.min(q[k]), hi.max(q[k]))
        });
        hi - lo
    };
    let direction = match &p.direction {
        Some(q) => ctx.quantity(q, Dimension::ANGLE)?.value(),
        None if span(1) > span(0) => std::f64::consts::FRAC_PI_2,
        None => 0.0,
    };
    let rule = match p.rule.as_deref() {
        None => SpacingRule::Distance,
        Some(t) => *SpacingRule::ALL
            .iter()
            .find(|r| r.name() == t)
            .ok_or_else(invalid)?,
    };
    let spacing = meters(ctx, p.spacing.as_ref(), 1.0)?;
    let z = meters(ctx, p.z.as_ref(), above)?;
    let section = ensure_section(ctx, p.section.as_deref().unwrap_or(DEFAULT_JOIST_SECTION))?;
    let system = BeamSystem {
        points,
        direction,
        rule,
        spacing,
        count: p.count.unwrap_or(3),
        z,
        section,
        both_ways: false,
    };
    if !system.sizes_ok() {
        return Err(invalid());
    }
    let name = next_name(ctx.snapshot(), BEAM_SYSTEM, storey, &language(ctx));
    let id = create(ctx, BEAM_SYSTEM, Some(storey), system.values(&name))?;
    ensure_valid(ctx)?;
    ctx.set_selection_after(vec![id]);
    made(ctx, id)
}

fn truss(ctx: &mut Context<'_>, p: TrussParams) -> Result<MemberCreated> {
    let (storey, above) = storey_and_height(ctx, p.storey)?;
    let span = (p.end[0] - p.start[0]).hypot(p.end[1] - p.start[1]);
    let kind = match p.kind.as_deref() {
        None => TrussKind::Pratt,
        Some(t) => *TrussKind::ALL
            .iter()
            .find(|k| k.name() == t)
            .ok_or_else(invalid)?,
    };
    let z = meters(ctx, p.z.as_ref(), above)?;
    let height = meters(ctx, p.height.as_ref(), (span / 10.0).clamp(0.5, 30.0))?;
    let chords = p.section.as_deref().unwrap_or(DEFAULT_CHORD_SECTION);
    let section = ensure_section(ctx, chords)?;
    let web = p.web_section.as_deref().unwrap_or(DEFAULT_WEB_SECTION);
    let web_section = ensure_section(ctx, web)?;
    let truss = Truss {
        start: p.start,
        end: p.end,
        z,
        height,
        panels: p.panels.unwrap_or(6),
        kind,
        section,
        web_section,
    };
    if !truss.sizes_ok() {
        return Err(invalid());
    }
    let name = next_name(ctx.snapshot(), TRUSS, storey, &language(ctx));
    let id = create(ctx, TRUSS, Some(storey), truss.values(&name))?;
    ensure_valid(ctx)?;
    ctx.set_selection_after(vec![id]);
    made(ctx, id)
}

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let text = |m: Msg| m.message_id;
    let point = |param: &'static str, message_id: &'static str| {
        PromptStep::new(
            param,
            message_id,
            Accept::Point {
                dims: PointDims::Two,
            },
        )
    };
    registry.register(CommandSpec::new(
        BEAM_SYSTEM_CREATE,
        text(Msg {
            message_id: "ab-cmd-beam-system-create-label",
        }),
        text(Msg {
            message_id: "ab-cmd-beam-system-create-description",
        }),
        |ctx: &mut Context<'_>, p: BeamSystemParams| beam_system(ctx, p),
    ))?;
    registry.register(
        CommandSpec::new(
            TRUSS_CREATE,
            text(Msg {
                message_id: "ab-cmd-truss-create-label",
            }),
            text(Msg {
                message_id: "ab-cmd-truss-create-description",
            }),
            |ctx: &mut Context<'_>, p: TrussParams| truss(ctx, p),
        )
        .with_prompts(
            PromptSequence::new()
                .step(point(
                    "start",
                    text(Msg {
                        message_id: "ab-prompt-truss-start",
                    }),
                ))
                .step(point(
                    "end",
                    text(Msg {
                        message_id: "ab-prompt-truss-end",
                    }),
                )),
        ),
    )
}
