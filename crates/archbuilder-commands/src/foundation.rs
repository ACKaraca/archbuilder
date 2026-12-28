//! Foundations: `archbuilder.footing.create` and `.strip` place a pad or a strip,
//! `.under_columns` and `.under_walls` found what stands on a storey, `archbuilder.raft.create`
//! makes a raft, `archbuilder.pile.create` and `archbuilder.pile_cap.create` piles. Edits go
//! through `archbuilder.property.set` and the modify commands.

use arc_base::{Error, ObjectId, Result};
use arc_command::prompt::{Accept, PointDims, PromptSequence, PromptStep};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use archbuilder_model::foundation::{Foundation, FoundationKind};
use archbuilder_model::spatial;
use archbuilder_model::structural::{self, Column};
use archbuilder_model::types::{COLUMN, FLOOR, FOUNDATION, WALL};
use archbuilder_model::wall::Wall;
use schemars::JsonSchema;
use serde::Deserialize;

use crate::structural::{MembersCreated, next_name};
use crate::structure::{create, ensure_valid, language};
use crate::wall::storey_for;

/// The identifier of the create-footing command.
pub const FOOTING_CREATE: &str = "archbuilder.footing.create";
/// The identifier of the strip-footing command.
pub const FOOTING_STRIP: &str = "archbuilder.footing.strip";
/// The identifier of the command that puts footings under columns.
pub const FOOTING_UNDER_COLUMNS: &str = "archbuilder.footing.under_columns";
/// The identifier of the command that puts strips under walls.
pub const FOOTING_UNDER_WALLS: &str = "archbuilder.footing.under_walls";
/// The identifier of the create-raft command.
pub const RAFT_CREATE: &str = "archbuilder.raft.create";
/// The identifier of the create-pile command.
pub const PILE_CREATE: &str = "archbuilder.pile.create";
/// The identifier of the create-pile-cap command.
pub const PILE_CAP_CREATE: &str = "archbuilder.pile_cap.create";

/// The most foundations one call places.
const MAX_MADE: usize = 2000;
/// How far a generated pile cap reaches past its outer piles.
const CAP_EDGE: f64 = 0.15;

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

/// Parameters of the foundation commands; each reads the ones that concern it.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FoundationParams {
    /// The middle of a footing, pile or cap, `[x, y]` in meters.
    #[serde(default)]
    pub at: Option<[f64; 2]>,
    /// The start of a strip.
    #[serde(default)]
    pub start: Option<[f64; 2]>,
    /// The end of a strip.
    #[serde(default)]
    pub end: Option<[f64; 2]>,
    /// The path of a strip or the boundary of a raft.
    #[serde(default)]
    pub points: Option<Vec<[f64; 2]>>,
    /// `under_columns` and `under_walls`: the columns or walls; else the selected ones, else all of
    /// the storey.
    #[serde(default)]
    pub hosts: Option<Vec<IdParam>>,
    /// The storey; else the storey of the selection, else the lowest storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The x size of a pad or cap, the width of a strip, the diameter of a pile.
    #[serde(default)]
    pub width: Option<QuantityParam>,
    /// The y size of a pad or cap, the length of a pile.
    #[serde(default)]
    pub length: Option<QuantityParam>,
    /// The thickness.
    #[serde(default)]
    pub thickness: Option<QuantityParam>,
    /// The top above the level, or above the base of the column or wall.
    #[serde(default)]
    pub top_offset: Option<QuantityParam>,
    /// Piles along the cap's x.
    #[serde(default)]
    pub piles_x: Option<i64>,
    /// Piles along the cap's y.
    #[serde(default)]
    pub piles_y: Option<i64>,
    /// The distance between pile centers.
    #[serde(default)]
    pub spacing: Option<QuantityParam>,
    /// The diameter of the cap's piles.
    #[serde(default)]
    pub pile_diameter: Option<QuantityParam>,
    /// The length of the cap's piles.
    #[serde(default)]
    pub pile_length: Option<QuantityParam>,
}

/// The storey and the foundation of `kind` the parameters describe, without its place.
fn template(
    ctx: &Context<'_>,
    p: &FoundationParams,
    kind: FoundationKind,
) -> Result<(ObjectId, Foundation)> {
    let storey = storey_for(ctx, p.storey)?;
    let meters = |q: &Option<QuantityParam>, default: f64| -> Result<f64> {
        q.as_ref()
            .map_or(Ok(default), |q| crate::length(ctx, q).map(|q| q.value()))
    };
    let d = Foundation::default();
    let (width, length, thickness) = match kind {
        FoundationKind::Strip => (0.6, d.length, 0.4),
        FoundationKind::Raft => (d.width, d.length, 0.4),
        FoundationKind::Pile => (0.4, 10.0, d.thickness),
        FoundationKind::PileCap => (0.0, 0.0, 0.8),
        FoundationKind::Isolated | FoundationKind::RetainingWall => {
            (d.width, d.length, d.thickness)
        }
    };
    let piles_x = p.piles_x.unwrap_or(d.piles_x);
    let piles_y = p.piles_y.unwrap_or(d.piles_y);
    let spacing = meters(&p.spacing, d.spacing)?;
    let pile_diameter = meters(&p.pile_diameter, d.pile_diameter)?;
    // A cap without a size is sized to its piles.
    #[allow(clippy::cast_precision_loss, reason = "a pile count")]
    let cap = |n: i64| (n.max(1) - 1) as f64 * spacing + pile_diameter + 2.0 * CAP_EDGE;
    let auto = |size: f64, n: i64| if size > 0.0 { size } else { cap(n) };
    Ok((
        storey.id,
        Foundation {
            kind,
            width: meters(&p.width, auto(width, piles_x))?,
            length: meters(&p.length, auto(length, piles_y))?,
            thickness: meters(&p.thickness, thickness)?,
            top_offset: meters(&p.top_offset, 0.0)?,
            piles_x,
            piles_y,
            spacing,
            pile_diameter,
            pile_length: meters(&p.pile_length, d.pile_length)?,
            ..d
        },
    ))
}

fn place(ctx: &mut Context<'_>, storey: ObjectId, list: Vec<Foundation>) -> Result<MembersCreated> {
    if list.is_empty() {
        return Err(Error::new(crate::error::codes::NOTHING_SELECTED));
    }
    let tongue = language(ctx);
    let mut members = Vec::with_capacity(list.len());
    for foundation in list {
        if !foundation.sizes_ok() {
            return Err(invalid());
        }
        let name = next_name(ctx.txn()?.snapshot(), FOUNDATION, storey, &tongue);
        members.push(create(
            ctx,
            FOUNDATION,
            Some(storey),
            foundation.values(&name),
        )?);
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(members.clone());
    Ok(MembersCreated {
        members: members.into_iter().map(IdParam).collect(),
    })
}

fn single(
    ctx: &mut Context<'_>,
    p: &FoundationParams,
    kind: FoundationKind,
) -> Result<MembersCreated> {
    let at = p.at.ok_or_else(invalid)?;
    let (storey, foundation) = template(ctx, p, kind)?;
    place(ctx, storey, vec![Foundation { at, ..foundation }])
}

fn strip(ctx: &mut Context<'_>, p: &FoundationParams) -> Result<MembersCreated> {
    let path = match (&p.points, p.start, p.end) {
        (Some(points), None, None) => points.clone(),
        (None, Some(start), Some(end)) => vec![start, end],
        _ => return Err(invalid()),
    };
    let (storey, foundation) = template(ctx, p, FoundationKind::Strip)?;
    let at = path.first().copied().ok_or_else(invalid)?;
    place(
        ctx,
        storey,
        vec![Foundation {
            at,
            path,
            ..foundation
        }],
    )
}

fn raft(ctx: &mut Context<'_>, p: &FoundationParams) -> Result<MembersCreated> {
    let snapshot = ctx.snapshot();
    let path = match &p.points {
        Some(points) => points.clone(),
        // The outer boundary of the selected floor.
        None => ctx
            .selection()
            .iter()
            .filter(|id| spatial::type_of(snapshot, **id).as_deref() == Some(FLOOR))
            .find_map(|id| spatial::get(snapshot, *id))
            .and_then(|o| archbuilder_model::floor::Derived::of(snapshot, &o))
            .and_then(|f| f.boundary.loops.first().cloned())
            .ok_or_else(|| Error::new(crate::error::codes::NOTHING_SELECTED))?,
    };
    let (storey, foundation) = template(ctx, p, FoundationKind::Raft)?;
    let at = path.first().copied().ok_or_else(invalid)?;
    place(
        ctx,
        storey,
        vec![Foundation {
            at,
            path,
            ..foundation
        }],
    )
}

/// The named hosts, else the selected ones of type `key`, else every one of the storey.
fn hosts(
    ctx: &Context<'_>,
    given: Option<&[IdParam]>,
    key: &str,
    storey: ObjectId,
) -> Vec<ObjectId> {
    let snapshot = ctx.snapshot();
    let is = |id: &ObjectId| spatial::type_of(snapshot, *id).as_deref() == Some(key);
    let mut ids: Vec<ObjectId> = match given {
        Some(list) => list.iter().map(|IdParam(id)| *id).filter(is).collect(),
        None => ctx.selection().iter().copied().filter(is).collect(),
    };
    if ids.is_empty() && given.is_none() {
        ids = spatial::children(snapshot, key, storey)
            .iter()
            .map(|o| o.id)
            .collect();
    }
    ids.truncate(MAX_MADE);
    ids
}

fn under(ctx: &mut Context<'_>, p: &FoundationParams, walls: bool) -> Result<MembersCreated> {
    let kind = if walls {
        FoundationKind::Strip
    } else {
        FoundationKind::Isolated
    };
    let (storey, foundation) = template(ctx, p, kind)?;
    let ids = hosts(
        ctx,
        p.hosts.as_deref(),
        if walls { WALL } else { COLUMN },
        storey,
    );
    let snapshot = ctx.snapshot();
    let founded: Vec<ObjectId> = spatial::objects(snapshot, FOUNDATION)
        .iter()
        .filter_map(|o| Foundation::from_values(&o.values))
        .filter_map(|f| f.column.or(f.wall))
        .collect();
    let mut list = Vec::new();
    for id in ids.into_iter().filter(|id| !founded.contains(id)) {
        let Some(object) = spatial::get(snapshot, id) else {
            continue;
        };
        // The stored place stays should the column or wall be deleted.
        if walls {
            // shortcut: curved walls get no strip; follow the arc when strips take bulges.
            if let Some(w) = Wall::from_values(&object.values).filter(|w| w.bulge == 0.0) {
                list.push(Foundation {
                    at: w.start,
                    path: vec![w.start, w.end],
                    wall: Some(id),
                    ..foundation.clone()
                });
            }
        } else if let Some(c) = Column::from_values(&object.values)
            && let Some(section) = structural::section(snapshot, c.section)
        {
            list.push(Foundation {
                at: c.center(&section),
                column: Some(id),
                ..foundation.clone()
            });
        }
    }
    place(ctx, storey, list)
}

fn spec(
    id: &'static str,
    label: &'static str,
    description: &'static str,
    run: fn(&mut Context<'_>, FoundationParams) -> Result<MembersCreated>,
) -> CommandSpec {
    CommandSpec::new(id, label, description, run)
}

fn point(param: &'static str, message_id: &'static str) -> PromptStep {
    PromptStep::new(
        param,
        message_id,
        Accept::Point {
            dims: PointDims::Two,
        },
    )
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
    let at = |message: &'static str| PromptSequence::new().step(point("at", message));
    registry.register(
        spec(
            FOOTING_CREATE,
            text(Msg {
                message_id: "ab-cmd-footing-create-label",
            }),
            text(Msg {
                message_id: "ab-cmd-footing-create-description",
            }),
            |ctx, p| single(ctx, &p, FoundationKind::Isolated),
        )
        .with_prompts(at(text(Msg {
            message_id: "ab-prompt-footing-at",
        }))),
    )?;
    registry.register(
        spec(
            FOOTING_STRIP,
            text(Msg {
                message_id: "ab-cmd-footing-strip-label",
            }),
            text(Msg {
                message_id: "ab-cmd-footing-strip-description",
            }),
            |ctx, p| strip(ctx, &p),
        )
        .with_prompts(
            PromptSequence::new()
                .step(point(
                    "start",
                    text(Msg {
                        message_id: "ab-prompt-strip-start",
                    }),
                ))
                .step(point(
                    "end",
                    text(Msg {
                        message_id: "ab-prompt-strip-end",
                    }),
                )),
        ),
    )?;
    registry.register(spec(
        FOOTING_UNDER_COLUMNS,
        text(Msg {
            message_id: "ab-cmd-footing-under-columns-label",
        }),
        text(Msg {
            message_id: "ab-cmd-footing-under-columns-description",
        }),
        |ctx, p| under(ctx, &p, false),
    ))?;
    registry.register(spec(
        FOOTING_UNDER_WALLS,
        text(Msg {
            message_id: "ab-cmd-footing-under-walls-label",
        }),
        text(Msg {
            message_id: "ab-cmd-footing-under-walls-description",
        }),
        |ctx, p| under(ctx, &p, true),
    ))?;
    register_raft_and_piles(registry)
}

/// The raft, pile and pile cap commands.
fn register_raft_and_piles(registry: &mut Registry) -> Result<()> {
    let text = |m: Msg| m.message_id;
    let at = |message: &'static str| PromptSequence::new().step(point("at", message));
    registry.register(spec(
        RAFT_CREATE,
        text(Msg {
            message_id: "ab-cmd-raft-create-label",
        }),
        text(Msg {
            message_id: "ab-cmd-raft-create-description",
        }),
        |ctx, p| raft(ctx, &p),
    ))?;
    registry.register(
        spec(
            PILE_CREATE,
            text(Msg {
                message_id: "ab-cmd-pile-create-label",
            }),
            text(Msg {
                message_id: "ab-cmd-pile-create-description",
            }),
            |ctx, p| single(ctx, &p, FoundationKind::Pile),
        )
        .with_prompts(at(text(Msg {
            message_id: "ab-prompt-pile-at",
        }))),
    )?;
    registry.register(
        spec(
            PILE_CAP_CREATE,
            text(Msg {
                message_id: "ab-cmd-pile-cap-create-label",
            }),
            text(Msg {
                message_id: "ab-cmd-pile-cap-create-description",
            }),
            |ctx, p| single(ctx, &p, FoundationKind::PileCap),
        )
        .with_prompts(at(text(Msg {
            message_id: "ab-prompt-pile-cap-at",
        }))),
    )
}
