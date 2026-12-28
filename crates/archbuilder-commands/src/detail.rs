//! Commands for the detail items of a plan or drafting view: detail lines, filled and masking
//! regions, insulation and break lines, and for the plan regions and matchlines of a plan. They are annotations of free points, so they select,
//! move, delete, print and export like the others.

use std::sync::Arc;

use arc_base::{Error, Result};
use arc_command::{
    Accept, CommandSpec, Context, IdParam, KeywordOption, PointDims, Prompt, PromptInput,
    PromptMachine, PromptState, Registry, Step,
};
use archbuilder_model::annotation::{self as model, Anchor, Annotation, Kind, Style};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

use crate::annotation::{make, view_of};
use crate::error::codes;
use crate::structure::language;

/// The identifier of the detail-line command.
pub const DETAIL_LINE: &str = "archbuilder.detail.line";
/// The identifier of the filled-region command.
pub const DETAIL_REGION: &str = "archbuilder.detail.region";
/// The identifier of the masking-region command.
pub const DETAIL_MASK: &str = "archbuilder.detail.mask";
/// The identifier of the insulation command.
pub const DETAIL_INSULATION: &str = "archbuilder.detail.insulation";
/// The identifier of the break-line command.
pub const DETAIL_BREAK: &str = "archbuilder.detail.break_line";

/// The identifier of the plan-region command.
pub const PLAN_REGION: &str = "archbuilder.view.plan_region";
/// The identifier of the matchline command.
pub const MATCHLINE: &str = "archbuilder.view.matchline";

/// The identifiers of the legend commands, with the category each lists.
pub const LEGENDS: [(&str, &str); 3] = [
    ("archbuilder.detail.wall_legend", "walls"),
    ("archbuilder.detail.door_legend", "doors"),
    ("archbuilder.detail.window_legend", "windows"),
];

/// The fill patterns of a region.
pub const PATTERNS: [&str; 4] = ["solid", "diagonal", "cross", "none"];
/// The width of insulation when none is given, in meters.
const DEFAULT_WIDTH: f64 = 0.1;
/// The cut of a new plan region above the level, in meters: over most window sills and heads of
/// low windows, and above the usual cut of a plan.
const DEFAULT_CUT: f64 = 2.0;

/// Whether `name` is a fill pattern.
#[must_use]
pub fn is_pattern(name: &str) -> bool {
    PATTERNS.contains(&name)
}

/// Parameters of the detail commands: the points of the item, in the view's coordinates.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MakeDetail {
    /// The view; else the open one.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// The points: the vertices of a line or region, the two ends of insulation or a break line.
    #[schemars(length(min = 2, max = 64))]
    pub points: Vec<[f64; 2]>,
    /// A filled region's pattern: `solid`, `diagonal` (default), `cross` or `none`.
    #[serde(default)]
    pub pattern: Option<String>,
    /// The width of insulation, in meters (0.01 to 2; 0.1 by default).
    #[serde(default)]
    pub width: Option<f64>,
    /// The height of a plan region's cut above the level, in meters; 2 m by default.
    #[serde(default)]
    pub cut: Option<f64>,
    /// How far below its cut a plan region looks, in meters; as far as the view when absent.
    #[serde(default)]
    pub below: Option<f64>,
    /// A matchline's text.
    #[serde(default)]
    #[schemars(length(min = 1, max = 256))]
    pub text: Option<String>,
}

/// What a detail command returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct DetailMade {
    /// The item.
    pub annotation: IdParam,
}

fn detail(ctx: &mut Context<'_>, kind: Kind, mut p: MakeDetail) -> Result<DetailMade> {
    let same = |a: &[f64; 2], b: &[f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1.0e-6;
    let region = matches!(kind, Kind::Region | Kind::Mask | Kind::PlanRegion);
    // Clicking the first point again closes a region; it is not a corner of its own.
    if region && p.points.len() > 3 && same(&p.points[0], &p.points[p.points.len() - 1]) {
        p.points.pop();
    }
    let invalid = || Error::new(arc_command::error::codes::PARAMS_INVALID);
    let count = p.points.len();
    let enough = match kind {
        Kind::Line | Kind::Matchline => (2..=model::MAX_ANCHORS).contains(&count),
        Kind::Region | Kind::Mask | Kind::PlanRegion => (3..=model::MAX_ANCHORS).contains(&count),
        _ => count == 2,
    };
    if !enough
        || !p
            .points
            .iter()
            .flatten()
            .all(|v| v.is_finite() && v.abs() <= model::COORDINATE_RANGE.1)
    {
        return Err(invalid());
    }
    if p.points.windows(2).any(|w| same(&w[0], &w[1])) {
        return Err(Error::new(codes::DETAIL_POINTS_COINCIDE));
    }
    if region && archbuilder_model::floor::loop_crosses(&p.points) {
        return Err(Error::new(codes::DETAIL_SELF_CROSSING));
    }
    if kind != Kind::PlanRegion && (p.cut.is_some() || p.below.is_some())
        || kind != Kind::Matchline && p.text.is_some()
    {
        return Err(invalid());
    }
    let pattern = match (kind, p.pattern) {
        (Kind::Matchline, None) => Some(match p.text.map(|t| t.trim().to_owned()) {
            Some(text) if text.is_empty() => return Err(invalid()),
            Some(text) => text,
            None => archbuilder_model::defaults::matchline(&language(ctx)).to_owned(),
        }),
        (Kind::Region, pattern) => {
            let pattern = pattern.unwrap_or_else(|| "diagonal".to_owned());
            if !is_pattern(&pattern) {
                return Err(invalid());
            }
            Some(pattern)
        }
        (_, None) => None,
        _ => return Err(invalid()),
    };
    let width = match (kind, p.width) {
        (Kind::Insulation, width) => width.unwrap_or(DEFAULT_WIDTH),
        (Kind::PlanRegion, None) => p.cut.unwrap_or(DEFAULT_CUT),
        (_, None) => 0.0,
        _ => return Err(invalid()),
    };
    if kind == Kind::Insulation && !(0.01..=2.0).contains(&width) {
        return Err(invalid());
    }
    if !(model::OFFSET_RANGE.0..=model::OFFSET_RANGE.1).contains(&width)
        || p.below
            .is_some_and(|b| !(model::WRAP_RANGE.0..=model::WRAP_RANGE.1).contains(&b))
    {
        return Err(invalid());
    }
    let view = view_of(ctx, p.view)?;
    // A drafting view has no model to cut or to divide.
    if matches!(kind, Kind::PlanRegion | Kind::Matchline)
        && archbuilder_model::crop::is_drafting(ctx.snapshot(), view)
    {
        return Err(Error::new(codes::KIND_MISMATCH));
    }
    let a = Annotation {
        kind,
        anchors: p.points.into_iter().map(Anchor::free).collect(),
        style: Style::Aligned,
        rotation: 0.0,
        offset: width,
        text: pattern,
        wrap: p.below,
        position: None,
        leader: false,
    };
    Ok(DetailMade {
        annotation: IdParam(make(ctx, view, &a)?),
    })
}

/// Parameters of the legend commands.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MakeLegend {
    /// The view; else the open one.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// The upper left corner of the legend: one point.
    #[schemars(length(min = 1, max = 1))]
    pub points: Vec<[f64; 2]>,
}

fn legend(ctx: &mut Context<'_>, category: &str, p: MakeLegend) -> Result<DetailMade> {
    let at = p
        .points
        .first()
        .copied()
        .filter(|at| {
            p.points.len() == 1
                && at
                    .iter()
                    .all(|v| v.is_finite() && v.abs() <= model::COORDINATE_RANGE.1)
        })
        .ok_or_else(|| Error::new(arc_command::error::codes::PARAMS_INVALID))?;
    let view = view_of(ctx, p.view)?;
    let a = Annotation {
        kind: Kind::Legend,
        anchors: vec![Anchor::free(at)],
        style: Style::Aligned,
        rotation: 0.0,
        offset: 0.0,
        text: Some(category.to_owned()),
        wrap: None,
        position: None,
        leader: false,
    };
    Ok(DetailMade {
        annotation: IdParam(make(ctx, view, &a)?),
    })
}

struct Msg {
    message_id: &'static str,
}

const FIRST: Msg = Msg {
    message_id: "ab-prompt-detail-first",
};
const NEXT: Msg = Msg {
    message_id: "ab-prompt-detail-next",
};
const DONE: Msg = Msg {
    message_id: "ab-prompt-detail-done",
};

/// Points until `most`, or until Done after at least `least`.
#[derive(Debug)]
pub(crate) struct PathPrompt {
    pub(crate) least: usize,
    pub(crate) most: usize,
}

impl PromptMachine for PathPrompt {
    fn next(&self, state: &PromptState<'_>) -> Result<Step> {
        let mut points: Vec<Json> = Vec::new();
        let mut done = false;
        for answer in state.answers {
            match &answer.input {
                PromptInput::Point(p) => points.push(Json::from(vec![p.x, p.y])),
                PromptInput::Keyword(k) if k == "done" => done = true,
                _ => {}
            }
        }
        if (done && points.len() >= self.least) || points.len() >= self.most {
            let mut params = Map::new();
            params.insert("points".into(), Json::Array(points));
            for key in [
                "view", "pattern", "width", "revision", "cut", "below", "text", "depth", "storey",
            ] {
                if let Some(v) = state.preset.get(key) {
                    params.insert(key.into(), v.clone());
                }
            }
            return Ok(Step::Done(params));
        }
        let message = if points.is_empty() { FIRST } else { NEXT };
        let mut prompt = Prompt::new(
            format!("point-{}", state.answers.len()),
            message.message_id,
            Accept::Point {
                dims: PointDims::Two,
            },
        );
        if points.len() >= self.least {
            prompt = prompt
                .or(Accept::keywords([KeywordOption::new(
                    "done",
                    DONE.message_id,
                )
                .with_shortcut('d')]))
                .with_default(PromptInput::Keyword("done".to_owned()));
        }
        Ok(Step::Ask(prompt))
    }
}

fn register_legends(registry: &mut Registry) -> Result<()> {
    let legends = [
        (
            LEGENDS[0],
            (
                Msg {
                    message_id: "ab-cmd-detail-wall-legend-label",
                },
                Msg {
                    message_id: "ab-cmd-detail-wall-legend-description",
                },
            ),
        ),
        (
            LEGENDS[1],
            (
                Msg {
                    message_id: "ab-cmd-detail-door-legend-label",
                },
                Msg {
                    message_id: "ab-cmd-detail-door-legend-description",
                },
            ),
        ),
        (
            LEGENDS[2],
            (
                Msg {
                    message_id: "ab-cmd-detail-window-legend-label",
                },
                Msg {
                    message_id: "ab-cmd-detail-window-legend-description",
                },
            ),
        ),
    ];
    for ((id, category), (label, description)) in legends {
        registry.register(
            CommandSpec::new(
                id,
                label.message_id,
                description.message_id,
                move |ctx: &mut Context<'_>, p: MakeLegend| legend(ctx, category, p),
            )
            .with_prompt(Arc::new(PathPrompt { least: 1, most: 1 })),
        )?;
    }
    Ok(())
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    register_legends(registry)?;
    let commands = [
        (
            DETAIL_LINE,
            Kind::Line,
            (
                Msg {
                    message_id: "ab-cmd-detail-line-label",
                },
                Msg {
                    message_id: "ab-cmd-detail-line-description",
                },
            ),
            (2, model::MAX_ANCHORS),
        ),
        (
            DETAIL_REGION,
            Kind::Region,
            (
                Msg {
                    message_id: "ab-cmd-detail-region-label",
                },
                Msg {
                    message_id: "ab-cmd-detail-region-description",
                },
            ),
            (3, model::MAX_ANCHORS),
        ),
        (
            DETAIL_MASK,
            Kind::Mask,
            (
                Msg {
                    message_id: "ab-cmd-detail-mask-label",
                },
                Msg {
                    message_id: "ab-cmd-detail-mask-description",
                },
            ),
            (3, model::MAX_ANCHORS),
        ),
        (
            DETAIL_INSULATION,
            Kind::Insulation,
            (
                Msg {
                    message_id: "ab-cmd-detail-insulation-label",
                },
                Msg {
                    message_id: "ab-cmd-detail-insulation-description",
                },
            ),
            (2, 2),
        ),
        (
            DETAIL_BREAK,
            Kind::BreakLine,
            (
                Msg {
                    message_id: "ab-cmd-detail-break-label",
                },
                Msg {
                    message_id: "ab-cmd-detail-break-description",
                },
            ),
            (2, 2),
        ),
    ];
    add(registry, commands)?;
    add(
        registry,
        [
            (
                PLAN_REGION,
                Kind::PlanRegion,
                (
                    Msg {
                        message_id: "ab-cmd-view-plan-region-label",
                    },
                    Msg {
                        message_id: "ab-cmd-view-plan-region-description",
                    },
                ),
                (3, model::MAX_ANCHORS),
            ),
            (
                MATCHLINE,
                Kind::Matchline,
                (
                    Msg {
                        message_id: "ab-cmd-view-matchline-label",
                    },
                    Msg {
                        message_id: "ab-cmd-view-matchline-description",
                    },
                ),
                (2, model::MAX_ANCHORS),
            ),
        ],
    )
}

/// A command that makes an annotation of a kind through points: its label and description, and
/// the least and most points.
type Item = (&'static str, Kind, (Msg, Msg), (usize, usize));

fn add<const N: usize>(registry: &mut Registry, commands: [Item; N]) -> Result<()> {
    for (id, kind, (label, description), (least, most)) in commands {
        registry.register(
            CommandSpec::new(
                id,
                label.message_id,
                description.message_id,
                move |ctx: &mut Context<'_>, p: MakeDetail| detail(ctx, kind, p),
            )
            .with_prompt(Arc::new(PathPrompt { least, most })),
        )?;
    }
    Ok(())
}
