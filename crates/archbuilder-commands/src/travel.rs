//! `archbuilder.travel.path`, the shortest walk between two points of a plan, and
//! `archbuilder.travel.escape`, the way out of every room of a storey
//! ([`archbuilder_model::travel`]). Both draw annotations that find their way again when the model
//! changes; the lengths are a help for the designer, not a statement of compliance.

use std::sync::Arc;

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use archbuilder_model::annotation::{
    Anchor, Annotation, COORDINATE_RANGE, Hold, Kind, Style, TagShape,
};
use archbuilder_model::travel::{self, DEFAULT_WIDTH, WIDTH_RANGE};
use archbuilder_model::{spatial, types, view};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::annotation::{make, view_of};
use crate::detail::PathPrompt;
use crate::error::codes;

/// The identifier of the travel path command.
pub const TRAVEL_PATH: &str = "archbuilder.travel.path";
/// The identifier of the escape route command.
pub const TRAVEL_ESCAPE: &str = "archbuilder.travel.escape";
/// The range of the limit of an escape route, in meters.
const LIMIT_RANGE: (f64, f64) = (1.0, 1000.0);
/// The most routes one call draws.
const MAX_DRAWN: usize = 50;

/// Parameters of `archbuilder.travel.path`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MakePath {
    /// The plan view; else the open one.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// The start and the end, in meters.
    #[schemars(length(min = 2, max = 2))]
    pub points: Vec<[f64; 2]>,
    /// The clear width of the way, in meters (0.2 to 3); 0.6 when absent.
    #[serde(default)]
    pub width: Option<f64>,
}

/// What `archbuilder.travel.path` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PathMade {
    /// The annotation.
    pub annotation: IdParam,
    /// The length of the way, in meters.
    pub length: f64,
}

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

fn width_of(given: Option<f64>) -> Result<f64> {
    given
        .or(Some(DEFAULT_WIDTH))
        .filter(|w| (WIDTH_RANGE.0..=WIDTH_RANGE.1).contains(w))
        .ok_or_else(invalid)
}

/// The storey a plan view shows.
fn storey_of(ctx: &Context<'_>, view: ObjectId) -> Result<ObjectId> {
    spatial::get(ctx.snapshot(), view)
        .and_then(|v| view::levels_of(ctx.snapshot(), &v))
        .map(|(storey, ..)| storey)
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))
}

fn annotation(points: [[f64; 2]; 2], width: f64) -> Annotation {
    Annotation {
        kind: Kind::TravelPath,
        anchors: points.into_iter().map(Anchor::free).collect(),
        style: Style::Aligned,
        rotation: 0.0,
        offset: width,
        text: None,
        wrap: None,
        position: None,
        leader: false,
        shape: TagShape::Box,
        hold: Hold::Free,
        held: Vec::new(),
    }
}

fn path(ctx: &mut Context<'_>, p: MakePath) -> Result<PathMade> {
    let width = width_of(p.width)?;
    let &[from, to] = p.points.as_slice() else {
        return Err(invalid());
    };
    let inside = |v: &f64| v.is_finite() && v.abs() <= COORDINATE_RANGE.1;
    if !from.iter().chain(&to).all(inside) {
        return Err(invalid());
    }
    let view = view_of(ctx, p.view)?;
    let storey = storey_of(ctx, view)?;
    let found = travel::path(ctx.snapshot(), storey, from, to, width)
        .ok_or_else(|| Error::new(codes::TRAVEL_NO_WAY))?;
    let id = make(ctx, view, &annotation([from, to], width))?;
    Ok(PathMade {
        annotation: IdParam(id),
        length: found.length,
    })
}

/// Parameters of `archbuilder.travel.escape`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MakeEscape {
    /// The plan view; else the open one.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// The clear width of the way, in meters (0.2 to 3); 0.6 when absent.
    #[serde(default)]
    pub width: Option<f64>,
    /// The longest way out a room may have, in meters. The rooms over it are drawn and listed;
    /// without a limit only the longest way of the storey is drawn.
    #[serde(default)]
    pub limit: Option<f64>,
}

/// The way out of one room.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RoomEscape {
    /// The room.
    pub room: IdParam,
    /// Its number and name.
    pub name: String,
    /// The length from its farthest point to the nearest exit, in meters; absent without a way.
    pub length: Option<f64>,
}

/// What `archbuilder.travel.escape` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Escapes {
    /// Every enclosed room of the storey, the longest way first.
    pub rooms: Vec<RoomEscape>,
    /// The rooms over the limit or without a way.
    pub over: Vec<IdParam>,
    /// The paths drawn.
    pub annotations: Vec<IdParam>,
}

fn escape(ctx: &mut Context<'_>, p: MakeEscape) -> Result<Escapes> {
    let width = width_of(p.width)?;
    if p.limit
        .is_some_and(|l| !(LIMIT_RANGE.0..=LIMIT_RANGE.1).contains(&l))
    {
        return Err(invalid());
    }
    let view = view_of(ctx, p.view)?;
    let storey = storey_of(ctx, view)?;
    if travel::exits(ctx.snapshot(), storey).is_empty() {
        return Err(Error::new(codes::TRAVEL_NO_EXIT));
    }
    let found = travel::escapes(ctx.snapshot(), storey, width);
    let is_over = |e: &travel::Escape| {
        e.path
            .as_ref()
            .is_none_or(|p2| p.limit.is_some_and(|l| p2.length > l))
    };
    // Drawn again rather than once more beside the old ones.
    let old: Vec<ObjectId> = spatial::children(ctx.snapshot(), types::ANNOTATION, view)
        .iter()
        .filter(|o| {
            Annotation::from_values(&o.values)
                .is_some_and(|a| a.kind == Kind::TravelPath && a.leader)
        })
        .map(|o| o.id)
        .collect();
    for id in old {
        ctx.txn()?.delete(id)?;
    }
    let longest = found.iter().position(|e| e.path.is_some());
    let mut annotations = Vec::new();
    for (k, e) in found.iter().enumerate() {
        if let Some([first, .., last]) = e.path.as_ref().map(|p| p.points.as_slice())
            && (is_over(e) || Some(k) == longest)
            && annotations.len() < MAX_DRAWN
        {
            // The mark of a path this command drew, by which the next call finds it.
            let a = Annotation {
                leader: true,
                ..annotation([*first, *last], width)
            };
            annotations.push(make(ctx, view, &a)?);
        }
    }
    ctx.set_selection_after(annotations.clone());
    Ok(Escapes {
        over: found
            .iter()
            .filter(|e| is_over(e))
            .map(|e| IdParam(e.room))
            .collect(),
        rooms: found
            .into_iter()
            .map(|e| RoomEscape {
                room: IdParam(e.room),
                name: e.name,
                length: e.path.map(|p| p.length),
            })
            .collect(),
        annotations: annotations.into_iter().map(IdParam).collect(),
    })
}

struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            TRAVEL_PATH,
            Msg {
                message_id: "ab-cmd-travel-path-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-travel-path-description",
            }
            .message_id,
            path,
        )
        .with_prompt(Arc::new(PathPrompt { least: 2, most: 2 })),
    )?;
    registry.register(CommandSpec::new(
        TRAVEL_ESCAPE,
        Msg {
            message_id: "ab-cmd-travel-escape-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-travel-escape-description",
        }
        .message_id,
        escape,
    ))
}
