//! `archbuilder.vault.create` and `archbuilder.dome.create`: a barrel vault over a rectangle and a
//! dome over a circle.
//!
//! Both make a roof by extrusion ([`archbuilder_model::roof_extrusion`]) whose profile is an arch:
//! the vault extrudes it along its length, the dome turns half of it about its axis. The arch
//! springs at `height` above the storey's level and rises by `rise`: a segment of a circle up to
//! a half circle, a half ellipse above that. The sizes are those of the outer surface.

use arc_base::{Error, Result};
use arc_command::prompt::{
    Accept, PointDims, Prompt, PromptInput, PromptMachine, PromptState, Step,
};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use arc_doc::{FieldPath, Value};
use archbuilder_model::roof_extrusion::arc_profile;
use archbuilder_model::types::MIN_WALL_LENGTH;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value as Json};

use crate::roof_extrusion::{CreateRoofExtrusion, RoofExtrusionMade, create_roof, made};
use crate::structure::ensure_valid;

/// The identifier of the command that makes a barrel vault.
pub const VAULT_CREATE: &str = "archbuilder.vault.create";
/// The identifier of the command that makes a dome.
pub const DOME_CREATE: &str = "archbuilder.dome.create";

/// The height of the springing above the level where none is given, in meters.
const DEFAULT_HEIGHT: f64 = 3.0;

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Parameters of `archbuilder.vault.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateVault {
    /// The storey; else the storey of the selection, else the lowest storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The two ends `[x, y]` of the arch, in meters: the width the vault spans.
    pub span: [[f64; 2]; 2],
    /// A point `[x, y]` on the far end: how far it lies from the line of `span` is the length.
    pub to: [f64; 2],
    /// The height of the springing above the storey's level; 3 m when absent.
    #[serde(default)]
    pub height: Option<QuantityParam>,
    /// The rise of the arch above the springing; half the span, a half circle, when absent.
    #[serde(default)]
    pub rise: Option<QuantityParam>,
    /// The roof type: its identifier or name; else the document's default roof type.
    #[serde(default, rename = "type")]
    #[schemars(length(max = 256))]
    pub roof_type: Option<String>,
    /// The name; else the next free one of a roof by extrusion.
    #[serde(default)]
    pub name: Option<String>,
}

/// Parameters of `archbuilder.dome.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateDome {
    /// The storey; else the storey of the selection, else the lowest storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The middle `[x, y]`, in meters.
    pub center: [f64; 2],
    /// The radius of the outer surface at the springing.
    pub radius: QuantityParam,
    /// The height of the springing above the storey's level; 3 m when absent.
    #[serde(default)]
    pub height: Option<QuantityParam>,
    /// The rise above the springing; the radius, a half sphere, when absent.
    #[serde(default)]
    pub rise: Option<QuantityParam>,
    /// The roof type: its identifier or name; else the document's default roof type.
    #[serde(default, rename = "type")]
    #[schemars(length(max = 256))]
    pub roof_type: Option<String>,
    /// The name; else the next free one of a roof by extrusion.
    #[serde(default)]
    pub name: Option<String>,
}

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

/// The length `param` in meters, `usual` when absent.
fn meters(ctx: &Context<'_>, param: Option<&QuantityParam>, usual: f64) -> Result<f64> {
    param.map_or(Ok(usual), |p| Ok(crate::length(ctx, p)?.value()))
}

/// The half arch of a vault or dome of the half width `half`, from the springing to the crown.
fn half_arch(
    ctx: &Context<'_>,
    half: f64,
    height: Option<&QuantityParam>,
    rise: Option<&QuantityParam>,
) -> Result<Vec<[f64; 2]>> {
    let height = meters(ctx, height, DEFAULT_HEIGHT)?;
    let rise = meters(ctx, rise, half)?;
    // A flatter arch than this is no arch: its circle would not fit in the model.
    let ok = half.is_finite()
        && rise.is_finite()
        && height.is_finite()
        && half >= MIN_WALL_LENGTH
        && rise >= half * 0.01;
    ok.then(|| arc_profile(half, rise, height))
        .ok_or_else(invalid)
}

/// How far `to` lies from the line of `span`, positive on its left.
fn beside(span: &[[f64; 2]; 2], to: [f64; 2]) -> f64 {
    let (dx, dy) = (span[1][0] - span[0][0], span[1][1] - span[0][1]);
    let length = dx.hypot(dy).max(f64::MIN_POSITIVE);
    (dx * (to[1] - span[0][1]) - dy * (to[0] - span[0][0])) / length
}

fn create_vault(ctx: &mut Context<'_>, p: CreateVault) -> Result<RoofExtrusionMade> {
    let [a, b] = p.span;
    let half = (b[0] - a[0]).hypot(b[1] - a[1]) / 2.0;
    let crown = half_arch(ctx, half, p.height.as_ref(), p.rise.as_ref())?;
    // `u` runs from the first end: the left half, the crown, and the mirrored half.
    let mut profile: Vec<[f64; 2]> = crown.iter().map(|q| [half - q[0], q[1]]).collect();
    profile.extend(crown.iter().rev().skip(1).map(|q| [half + q[0], q[1]]));
    let far = beside(&p.span, p.to);
    create_roof(
        ctx,
        CreateRoofExtrusion {
            work_plane: None,
            storey: p.storey,
            plane: Some(p.span),
            profile,
            start: Some(QuantityParam::Si(far.min(0.0))),
            end: QuantityParam::Si(far.max(0.0)),
            roof_type: p.roof_type,
            name: p.name,
        },
    )
}

fn create_dome(ctx: &mut Context<'_>, p: CreateDome) -> Result<RoofExtrusionMade> {
    let radius = crate::length(ctx, &p.radius)?.value();
    let profile = half_arch(ctx, radius, p.height.as_ref(), p.rise.as_ref())?;
    let [x, y] = p.center;
    let roof = create_roof(
        ctx,
        CreateRoofExtrusion {
            work_plane: None,
            storey: p.storey,
            plane: Some([[x, y], [x + 1.0, y]]),
            profile,
            start: None,
            end: QuantityParam::Si(1.0),
            roof_type: p.roof_type,
            name: p.name,
        },
    )?
    .roof
    .0;
    ctx.txn()?
        .modify(roof, FieldPath::new("revolved"), Some(Value::Bool(true)))?;
    ensure_valid(ctx)?;
    made(ctx, roof)
}

/// The prompts of a vault (the two ends of its arch and its far end) or, when `dome`, of a dome
/// (its middle and a point of its edge), then of the height and the rise.
#[derive(Debug)]
pub struct VaultPrompts {
    /// Whether they are those of a dome.
    pub dome: bool,
}

impl PromptMachine for VaultPrompts {
    fn next(&self, state: &PromptState<'_>) -> Result<Step> {
        let mut points: Vec<[f64; 2]> = Vec::new();
        let mut sizes: Vec<f64> = Vec::new();
        for answer in state.answers {
            match &answer.input {
                PromptInput::Point(p) => points.push([p.x, p.y]),
                PromptInput::Distance(d) => sizes.push(*d),
                _ => {}
            }
        }
        let wanted: &[(&str, Msg)] = if self.dome {
            &[
                (
                    "center",
                    Msg {
                        message_id: "ab-prompt-dome-center",
                    },
                ),
                (
                    "edge",
                    Msg {
                        message_id: "ab-prompt-dome-edge",
                    },
                ),
            ]
        } else {
            &[
                (
                    "from",
                    Msg {
                        message_id: "ab-prompt-vault-from",
                    },
                ),
                (
                    "across",
                    Msg {
                        message_id: "ab-prompt-vault-across",
                    },
                ),
                (
                    "to",
                    Msg {
                        message_id: "ab-prompt-vault-to",
                    },
                ),
            ]
        };
        if let Some((key, message)) = wanted.get(points.len()) {
            return Ok(Step::Ask(Prompt::new(
                *key,
                message.message_id,
                Accept::Point {
                    dims: PointDims::Two,
                },
            )));
        }
        let wide = (points[1][0] - points[0][0]).hypot(points[1][1] - points[0][1]);
        let half = if self.dome { wide } else { wide / 2.0 };
        let sizes_wanted = [
            (
                "height",
                Msg {
                    message_id: "ab-prompt-vault-height",
                },
                None,
                DEFAULT_HEIGHT,
            ),
            (
                "rise",
                Msg {
                    message_id: "ab-prompt-vault-rise",
                },
                Some(0.0),
                half,
            ),
        ];
        if let Some((key, message, min, usual)) = sizes_wanted.get(sizes.len()) {
            return Ok(Step::Ask(
                Prompt::new(
                    *key,
                    message.message_id,
                    Accept::Distance {
                        min: *min,
                        max: Some(100.0),
                    },
                )
                .with_default(PromptInput::Distance(*usual)),
            ));
        }
        let mut params = Map::new();
        if self.dome {
            params.insert("center".into(), serde_json::json!(points[0]));
            params.insert("radius".into(), Json::from(wide));
        } else {
            params.insert("span".into(), serde_json::json!(points[..2]));
            params.insert("to".into(), serde_json::json!(points[2]));
        }
        params.insert("height".into(), Json::from(sizes[0]));
        params.insert("rise".into(), Json::from(sizes[1]));
        Ok(Step::Done(params))
    }

    fn check(&self, state: &PromptState<'_>, _: &Prompt, input: &PromptInput) -> Result<()> {
        let points: Vec<[f64; 2]> = state
            .answers
            .iter()
            .filter_map(|a| match &a.input {
                PromptInput::Point(p) => Some([p.x, p.y]),
                _ => None,
            })
            .collect();
        let short = match (input, points.as_slice()) {
            (PromptInput::Point(p), [a]) => (p.x - a[0]).hypot(p.y - a[1]) < MIN_WALL_LENGTH,
            (PromptInput::Point(p), [a, b]) => {
                beside(&[*a, *b], [p.x, p.y]).abs() < MIN_WALL_LENGTH
            }
            _ => false,
        };
        if short { Err(invalid()) } else { Ok(()) }
    }
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            VAULT_CREATE,
            Msg {
                message_id: "ab-cmd-vault-create-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-vault-create-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, p: CreateVault| create_vault(ctx, p),
        )
        .with_prompt(std::sync::Arc::new(VaultPrompts { dome: false })),
    )?;
    registry.register(
        CommandSpec::new(
            DOME_CREATE,
            Msg {
                message_id: "ab-cmd-dome-create-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-dome-create-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, p: CreateDome| create_dome(ctx, p),
        )
        .with_prompt(std::sync::Arc::new(VaultPrompts { dome: true })),
    )
}
