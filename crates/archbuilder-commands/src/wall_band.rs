//! `archbuilder.wall.add_band`: a plinth, a cornice, a string course or a groove along the faces
//! of walls, or none of them any more.
//!
//! Each kind adds bands ([`Band`]) to those the walls have, with sizes that are usual for it where
//! none are given: a plinth stands on the base, a cornice hangs from the top in three steps, a
//! string course and a groove lie at a height. The walls are those named, else those selected.

use arc_base::{Error, Result};
use arc_command::prompt::{
    Accept, KeywordOption, Prompt, PromptInput, PromptMachine, PromptState, Step,
};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use arc_doc::{FieldPath, Value};
use archbuilder_model::spatial;
use archbuilder_model::wall::{Band, BandFace, MAX_BAND_DEPTH, MAX_BANDS};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

use crate::structure::ensure_valid;
use crate::wall_shape::{BandSide, Shaped, walls_of};

/// The identifier of the command that adds a band to walls.
pub const WALL_ADD_BAND: &str = "archbuilder.wall.add_band";

/// The steps a cornice is made of.
const STEPS: u8 = 3;

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// What runs along the wall.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BandKind {
    /// A thicker foot of the wall, or a skirting on its interior face.
    Plinth,
    /// A stepped molding under the top of the wall.
    Cornice,
    /// A string course: a flat strip at a height.
    Course,
    /// A groove cut into the face at a height.
    Groove,
    /// Takes every band off the face.
    Remove,
}

impl BandKind {
    fn of_keyword(word: &str) -> Option<Self> {
        Some(match word {
            "plinth" => Self::Plinth,
            "cornice" => Self::Cornice,
            "course" => Self::Course,
            "groove" => Self::Groove,
            "remove" => Self::Remove,
            _ => return None,
        })
    }

    /// The usual position, height and depth, in meters.
    fn sizes(self) -> [f64; 3] {
        match self {
            Self::Plinth => [0.0, 0.3, 0.03],
            Self::Cornice => [0.0, 0.18, 0.15],
            Self::Course | Self::Remove => [1.0, 0.15, 0.04],
            Self::Groove => [1.0, 0.05, 0.02],
        }
    }
}

/// Parameters of `archbuilder.wall.add_band`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddBand {
    /// The walls; else the walls of the selection.
    #[serde(default)]
    pub walls: Option<Vec<IdParam>>,
    /// What to add; `remove` takes every band off the face.
    pub kind: BandKind,
    /// The face; the exterior one when absent.
    #[serde(default)]
    pub face: Option<BandSide>,
    /// The distance of the lower edge from the base of the wall, for a cornice of the upper edge
    /// from its top; 1 m for a string course and a groove, else 0 when absent.
    #[serde(default)]
    pub position: Option<QuantityParam>,
    /// The height; 0.3 m for a plinth, 0.18 m for a cornice, 0.15 m for a string course and
    /// 0.05 m for a groove when absent.
    #[serde(default)]
    pub height: Option<QuantityParam>,
    /// How far it stands out of the face, or how deep a groove is; 0.03 m, 0.15 m, 0.04 m and
    /// 0.02 m when absent.
    #[serde(default)]
    pub depth: Option<QuantityParam>,
}

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

fn add_band(ctx: &mut Context<'_>, p: AddBand) -> Result<Shaped> {
    let ids = walls_of(ctx, p.walls)?;
    let face = match p.face.unwrap_or(BandSide::Exterior) {
        BandSide::Exterior => BandFace::Exterior,
        BandSide::Interior => BandFace::Interior,
    };
    let mut sizes = p.kind.sizes();
    for (size, given) in sizes.iter_mut().zip([&p.position, &p.height, &p.depth]) {
        if let Some(given) = given {
            *size = crate::length(ctx, given)?.value();
        }
    }
    let [position, width, depth] = sizes;
    if position < 0.0 || width <= 0.0 || depth <= 0.0 {
        return Err(invalid());
    }
    let band = |from_top: bool, position: f64, width: f64, depth: f64| Band {
        face,
        vertical: false,
        from_top,
        position,
        width,
        depth,
    };
    let added: Vec<Band> = match p.kind {
        BandKind::Plinth | BandKind::Course => vec![band(false, position, width, depth)],
        BandKind::Groove => vec![band(false, position, width, -depth)],
        // The widest step is the uppermost one.
        BandKind::Cornice => (0..STEPS)
            .map(|k| {
                let step = width / f64::from(STEPS);
                band(
                    true,
                    position + step * f64::from(k),
                    step,
                    depth * f64::from(STEPS - k) / f64::from(STEPS),
                )
            })
            .collect(),
        BandKind::Remove => Vec::new(),
    };
    for id in &ids {
        let mut bands = spatial::get(ctx.snapshot(), *id)
            .map(|o| Band::of(&o.values))
            .unwrap_or_default();
        if p.kind == BandKind::Remove {
            bands.retain(|b| b.face != face);
        }
        bands.extend(&added);
        if bands.len() > MAX_BANDS {
            return Err(invalid());
        }
        let value =
            (!bands.is_empty()).then(|| Value::List(bands.iter().map(Band::record).collect()));
        ctx.txn()?.modify(*id, FieldPath::new("bands"), value)?;
    }
    ensure_valid(ctx)?;
    Ok(Shaped {
        walls: ids.len(),
        ..Shaped::default()
    })
}

/// The prompts of `archbuilder.wall.add_band`: what, on which face, and its sizes with the usual
/// ones as the answer of Enter.
#[derive(Debug)]
pub struct BandPrompts;

impl PromptMachine for BandPrompts {
    fn next(&self, state: &PromptState<'_>) -> Result<Step> {
        let mut words = state.answers.iter().filter_map(|a| match &a.input {
            PromptInput::Keyword(k) => Some(k.as_str()),
            _ => None,
        });
        let Some(kind) = words.next().and_then(BandKind::of_keyword) else {
            return Ok(Step::Ask(kind_prompt()));
        };
        let Some(face) = words.next() else {
            return Ok(Step::Ask(face_prompt()));
        };
        let sizes: Vec<f64> = state
            .answers
            .iter()
            .filter_map(|a| match a.input {
                PromptInput::Distance(d) => Some(d),
                _ => None,
            })
            .collect();
        // Only what lies at a height of its own is asked for one.
        let floating = matches!(kind, BandKind::Course | BandKind::Groove);
        let [position, height, depth] = kind.sizes();
        let mut asked = Vec::new();
        if floating {
            asked.push((
                "position",
                Msg {
                    message_id: "ab-prompt-wall-band-position",
                },
                position,
            ));
        }
        if kind != BandKind::Remove {
            asked.push((
                "height",
                Msg {
                    message_id: "ab-prompt-wall-band-height",
                },
                height,
            ));
            asked.push((
                "depth",
                Msg {
                    message_id: "ab-prompt-wall-band-depth",
                },
                depth,
            ));
        }
        if let Some((key, message, usual)) = asked.get(sizes.len()) {
            let max = if *key == "depth" {
                MAX_BAND_DEPTH
            } else {
                100.0
            };
            return Ok(Step::Ask(
                Prompt::new(
                    *key,
                    message.message_id,
                    Accept::Distance {
                        min: Some(0.0),
                        max: Some(max),
                    },
                )
                .with_default(PromptInput::Distance(*usual)),
            ));
        }
        let mut params = Map::new();
        params.insert("kind".into(), serde_json::json!(kind));
        params.insert("face".into(), Json::from(face));
        for ((key, ..), size) in asked.iter().zip(sizes) {
            params.insert((*key).into(), Json::from(size));
        }
        Ok(Step::Done(params))
    }
}

fn kind_prompt() -> Prompt {
    let option = |word: &str, message: Msg, key: char| {
        KeywordOption::new(word, message.message_id).with_shortcut(key)
    };
    Prompt::new(
        "kind",
        Msg {
            message_id: "ab-prompt-wall-band-kind",
        }
        .message_id,
        Accept::keywords([
            option(
                "plinth",
                Msg {
                    message_id: "ab-keyword-wall-band-plinth",
                },
                'p',
            ),
            option(
                "cornice",
                Msg {
                    message_id: "ab-keyword-wall-band-cornice",
                },
                'c',
            ),
            option(
                "course",
                Msg {
                    message_id: "ab-keyword-wall-band-course",
                },
                's',
            ),
            option(
                "groove",
                Msg {
                    message_id: "ab-keyword-wall-band-groove",
                },
                'g',
            ),
            option(
                "remove",
                Msg {
                    message_id: "ab-keyword-wall-band-remove",
                },
                'r',
            ),
        ]),
    )
    .with_default(PromptInput::Keyword("plinth".to_owned()))
}

fn face_prompt() -> Prompt {
    Prompt::new(
        "face",
        Msg {
            message_id: "ab-prompt-wall-band-face",
        }
        .message_id,
        Accept::keywords([
            KeywordOption::new(
                "exterior",
                Msg {
                    message_id: "ab-keyword-wall-band-exterior",
                }
                .message_id,
            )
            .with_shortcut('e'),
            KeywordOption::new(
                "interior",
                Msg {
                    message_id: "ab-keyword-wall-band-interior",
                }
                .message_id,
            )
            .with_shortcut('i'),
        ]),
    )
    .with_default(PromptInput::Keyword("exterior".to_owned()))
}

/// Registers the command of this module.
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            WALL_ADD_BAND,
            Msg {
                message_id: "ab-cmd-wall-add-band-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-wall-add-band-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, p: AddBand| add_band(ctx, p),
        )
        .with_prompt(std::sync::Arc::new(BandPrompts)),
    )
}
