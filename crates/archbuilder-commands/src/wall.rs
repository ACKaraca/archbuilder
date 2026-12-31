//! `archbuilder.wall.create`: one wall on a storey, and the prompts that ask for it.
//!
//! The command takes the baseline's two points (meters, project coordinates) and optionally the
//! thickness, height, base offset, location line and storey. Without a storey it uses the storey of
//! the selection (a selected storey, its level, or a wall's storey), else the lowest storey. The
//! height defaults to the distance to the next storey's level, else three meters. One call is one
//! transaction, so one undo step: a chain of walls drawn in a row is one undo step per wall.
//!
//! The prompt machine ([`WallPrompts`]) asks for the start point, then the end point; at either
//! prompt the keywords `thickness`, `height` and `location` ask for a value first and return to
//! the point. `close` (only when the host presets `close_to`, the start of its chain) ends the wall
//! at that point. Typed points are read by the foundation's point entry: `x,y`, relative `@dx,dy`
//! and polar `@length<angle`, in the session's context unit.

use std::collections::BTreeSet;
use std::str::FromStr;
use std::sync::Arc;

use arc_base::{Error, ObjectId, Result};
use arc_command::prompt::{
    Accept, KeywordOption, Point, PointDims, Prompt, PromptInput, PromptMachine, PromptState, Step,
};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use arc_doc::{Object, Snapshot, Value};
use archbuilder_model::element_type::TypeKind;
use archbuilder_model::shape::{self, Segment};
use archbuilder_model::spatial;
use archbuilder_model::types::{
    self, DEFAULT_THICKNESS, FLOOR, HEIGHT_RANGE, LEVEL, MIN_WALL_LENGTH, STOREY, THICKNESS_RANGE,
    WALL, storey,
};
use archbuilder_model::units::{decimal_separator, length_text};
use archbuilder_model::wall::{JoinStyle, LocationLine};
use archbuilder_model::{defaults, names};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

use crate::error::codes;
use crate::structure::{LANGUAGE_SETTING, create, ensure_valid, expect, language, named};

/// The identifier of the create-wall command.
pub const WALL_CREATE: &str = "archbuilder.wall.create";
/// The identifier of the create-wall command that draws arc walls: the same command with the
/// arc switch of its prompts on (the keyword `arc` switches it off).
pub const WALL_CREATE_ARC: &str = "archbuilder.wall.create_arc";
/// The identifier of the delete-wall command.
pub const WALL_DELETE: &str = "archbuilder.wall.delete";
/// The identifier of the command that flips walls to the other side of their location line.
pub const WALL_FLIP: &str = "archbuilder.wall.flip";
/// The identifier of the command that moves one end of a wall.
pub const WALL_MOVE_END: &str = "archbuilder.wall.move_end";
/// The identifier of the command that sets the length of a wall.
pub const WALL_SET_LENGTH: &str = "archbuilder.wall.set_length";
/// The identifier of the command that sets the join style of wall ends.
pub const WALL_JOIN_STYLE: &str = "archbuilder.wall.join_style";
/// The identifier of the command that takes wall ends out of joins.
pub const WALL_DISALLOW_JOIN: &str = "archbuilder.wall.disallow_join";
/// The identifier of the command that puts wall ends back into joins.
pub const WALL_ALLOW_JOIN: &str = "archbuilder.wall.allow_join";
/// The identifier of the command that deletes the selection: its walls, else its storey.
pub const OBJECT_DELETE: &str = "archbuilder.object.delete";

/// The most walls one delete names.
const MAX_DELETED: usize = 100_000;

/// A location line as a command parameter.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LocationLineParam {
    /// The middle of the thickness.
    Center,
    /// The exterior face: the body lies on the right of the baseline's direction.
    Exterior,
    /// The interior face: the body lies on the left of the baseline's direction.
    Interior,
    /// The middle of the core of the wall's type.
    CoreCenter,
    /// The exterior face of the core.
    CoreExterior,
    /// The interior face of the core.
    CoreInterior,
}

impl From<LocationLineParam> for LocationLine {
    fn from(line: LocationLineParam) -> Self {
        match line {
            LocationLineParam::Center => Self::Center,
            LocationLineParam::Exterior => Self::Exterior,
            LocationLineParam::Interior => Self::Interior,
            LocationLineParam::CoreCenter => Self::CoreCenter,
            LocationLineParam::CoreExterior => Self::CoreExterior,
            LocationLineParam::CoreInterior => Self::CoreInterior,
        }
    }
}

impl From<LocationLine> for LocationLineParam {
    fn from(line: LocationLine) -> Self {
        match line {
            LocationLine::Center => Self::Center,
            LocationLine::Exterior => Self::Exterior,
            LocationLine::Interior => Self::Interior,
            LocationLine::CoreCenter => Self::CoreCenter,
            LocationLine::CoreExterior => Self::CoreExterior,
            LocationLine::CoreInterior => Self::CoreInterior,
        }
    }
}

/// Parameters of `archbuilder.wall.create`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateWall {
    /// The baseline's start point `[x, y]` in meters, project coordinates.
    pub start: [f64; 2],
    /// The baseline's end point `[x, y]` in meters.
    pub end: [f64; 2],
    /// The storey; else the storey of the selection, else the lowest storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The wall type: its identifier or name; else the document's first wall type.
    #[serde(default, rename = "type")]
    #[schemars(length(max = 256))]
    pub wall_type: Option<String>,
    /// The thickness, a number in meters or a text with a unit. A thickness other than the
    /// type's gives the wall a type of one layer of that thickness (an existing one, else a new
    /// one).
    #[serde(default)]
    pub thickness: Option<QuantityParam>,
    /// The height above the base, which leaves the wall unconnected at the top; else the wall's
    /// top is constrained to the level above (`top_level`), and without one the height is 3 m.
    #[serde(default)]
    pub height: Option<QuantityParam>,
    /// The level the wall's top is constrained to; else, when no height is given, the level of
    /// the next higher storey. The height then follows the level.
    #[serde(default)]
    pub top_level: Option<IdParam>,
    /// The base's distance above the storey's level; 0 when absent.
    #[serde(default)]
    pub base_offset: Option<QuantityParam>,
    /// Which line of the wall the baseline is; the center when absent.
    #[serde(default)]
    pub location_line: Option<LocationLineParam>,
    /// The wall name; else the first free `Wall <n>` of the storey.
    #[serde(default)]
    pub name: Option<String>,
    /// Whether the wall is flipped: its baseline is stored reversed, so the exterior side and, for
    /// an exterior or interior face on the line, the body swap sides.
    #[serde(default)]
    pub flip: Option<bool>,
    /// A prompt aid: the point the keyword `close` ends the wall at. The command ignores it.
    #[serde(default)]
    pub close_to: Option<[f64; 2]>,
    /// A prompt aid: whether the prompts ask for a point on the arc. The command ignores it.
    #[serde(default)]
    pub arc: Option<bool>,
    /// The bulge of the baseline: the tangent of a quarter of its sweep from the start to the
    /// end, positive counter-clockwise, so the wall is an arc; absent or 0 for a straight wall.
    /// Not together with `through`.
    #[serde(default)]
    pub bulge: Option<f64>,
    /// A point `[x, y]` the baseline passes through between its end points: the wall is the arc
    /// through the three points. Not together with `bulge`.
    #[serde(default)]
    pub through: Option<[f64; 2]>,
    /// Whether the wall joins its neighbors at its ends; true when absent.
    #[serde(default)]
    pub join: Option<bool>,
    /// How far the top stands above (or below) the level that holds it.
    #[serde(default)]
    pub top_offset: Option<QuantityParam>,
    /// Whether the wall bounds rooms, where it differs from its type.
    #[serde(default)]
    pub room_bounding: Option<bool>,
}

/// What `archbuilder.wall.create` returns: the wall and the values it was made with, which a
/// host that chains walls carries to the next one.
#[derive(Debug, Serialize, JsonSchema)]
pub struct WallCreated {
    /// The new wall.
    pub wall: IdParam,
    /// Its storey.
    pub storey: IdParam,
    /// The start point `[x, y]`, in meters.
    pub start: [f64; 2],
    /// The end point `[x, y]`, in meters.
    pub end: [f64; 2],
    /// The thickness in meters.
    pub thickness: f64,
    /// The wall type.
    #[serde(rename = "type")]
    pub wall_type: IdParam,
    /// The height in meters.
    pub height: f64,
    /// The level the top is constrained to, when it is.
    pub top_level: Option<IdParam>,
    /// Whether the wall was flipped; `start` and `end` stay the points as given.
    pub flip: bool,
    /// The base offset in meters.
    pub base_offset: f64,
    /// The location line.
    pub location_line: LocationLineParam,
    /// Whether the wall is an arc: a host that chains walls keeps drawing arcs.
    pub arc: bool,
    /// Whether the wall joins at its ends.
    pub join: bool,
    /// A point behind the end, and the end: the direction a tangent arc leaves the wall in.
    pub leaves: [[f64; 2]; 2],
}

/// Parameters of `archbuilder.wall.delete`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteWalls {
    /// The walls; else the walls of the selection.
    #[serde(default)]
    pub walls: Option<Vec<IdParam>>,
}

/// Parameters of `archbuilder.wall.flip`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FlipWalls {
    /// The walls; else the walls of the selection.
    #[serde(default)]
    pub walls: Option<Vec<IdParam>>,
}

/// Which end of a wall a join command changes.
#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WallEnd {
    /// The baseline's start.
    Start,
    /// The baseline's end.
    End,
    /// Both ends.
    #[default]
    Both,
}

/// A join style as a command parameter.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum JoinStyleParam {
    /// Miter at a corner, stop at the face at a T.
    Auto,
    /// This end stops at the other wall's face, which runs through.
    Butt,
    /// Like butt, with the end cut square.
    Square,
    /// The end is not joined.
    Disallowed,
}

impl From<JoinStyleParam> for JoinStyle {
    fn from(style: JoinStyleParam) -> Self {
        match style {
            JoinStyleParam::Auto => Self::Auto,
            JoinStyleParam::Butt => Self::Butt,
            JoinStyleParam::Square => Self::Square,
            JoinStyleParam::Disallowed => Self::Disallowed,
        }
    }
}

/// Parameters of `archbuilder.wall.join_style`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetJoinStyle {
    /// The walls; else the walls of the selection.
    #[serde(default)]
    pub walls: Option<Vec<IdParam>>,
    /// The end; both when absent.
    #[serde(default)]
    pub end: Option<WallEnd>,
    /// The style of that end.
    pub style: JoinStyleParam,
}

/// Parameters of `archbuilder.wall.disallow_join` and `archbuilder.wall.allow_join`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JoinEnds {
    /// The walls; else the walls of the selection.
    #[serde(default)]
    pub walls: Option<Vec<IdParam>>,
    /// The end; both when absent.
    #[serde(default)]
    pub end: Option<WallEnd>,
}

/// Parameters of `archbuilder.object.delete`: none; the selection decides.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteSelection {}

/// The walls of the selection.
fn selected_walls(ctx: &Context<'_>) -> Vec<ObjectId> {
    let snapshot = ctx.snapshot();
    ctx.selection()
        .iter()
        .copied()
        .filter(|id| spatial::type_of(snapshot, *id).as_deref() == Some(WALL))
        .collect()
}

/// What a delete returns: the walls deleted, and the doors and windows deleted with them or by
/// themselves.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct Deleted {
    /// The walls deleted.
    pub walls: usize,
    /// The doors and windows deleted: those of the deleted walls (they go with their host in the
    /// same transaction) and those named themselves.
    pub inserts: usize,
    /// The floors deleted by themselves.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub floors: Option<usize>,
    /// The rooms deleted by themselves.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rooms: Option<usize>,
    /// The stairs deleted by themselves.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stairs: Option<usize>,
    /// The roofs deleted by themselves.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roofs: Option<usize>,
    /// The floor and roof edges that followed a deleted wall and now stay where they were.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frozen_edges: Option<usize>,
    /// The walls whose top was attached to a deleted roof or floor; they keep their own top.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detached_walls: Option<usize>,
}

/// Deletes walls and inserts in one transaction, so one undo step brings them all back. The
/// inserts of a deleted wall go with it by the deletion rules of their host.
fn delete_set(
    ctx: &mut Context<'_>,
    walls: BTreeSet<ObjectId>,
    inserts: BTreeSet<ObjectId>,
    floors: BTreeSet<ObjectId>,
) -> Result<Deleted> {
    if walls.is_empty() && inserts.is_empty() && floors.is_empty() {
        return Err(Error::new(codes::NOTHING_SELECTED));
    }
    for id in &walls {
        expect(ctx.snapshot(), *id, WALL)?;
    }
    // The names of the walls, for a refusal that the deletion causes in another wall.
    let named: Vec<String> = walls
        .iter()
        .filter_map(|id| spatial::get(ctx.snapshot(), *id))
        .filter_map(|o| types::text(&o.values, 0).map(str::to_owned))
        .collect();
    // The third set holds floors, rooms and stairs, which nothing else depends on.
    let mut room_count = 0;
    let mut stair_count = 0;
    let mut roof_count = 0;
    for id in &floors {
        let kind = spatial::type_of(ctx.snapshot(), *id);
        if kind.as_deref() == Some(archbuilder_model::types::ROOM) {
            room_count += 1;
        } else if kind.as_deref() == Some(archbuilder_model::types::STAIR) {
            stair_count += 1;
        } else if kind.as_deref() == Some(archbuilder_model::types::ROOF) {
            roof_count += 1;
        } else if !kind.as_deref().is_some_and(|k| {
            archbuilder_model::types::is_storey_element(k)
                || k == archbuilder_model::types::FOREIGN_ELEMENT
                || archbuilder_model::topo::is_site_key(k)
                || archbuilder_model::types::is_datum(k)
                || is_hosted_cut(k)
        }) {
            expect(ctx.snapshot(), *id, FLOOR)?;
        }
    }
    // Floor edges that follow a deleted wall keep their last position.
    let frozen_edges =
        crate::floor::freeze_edges(ctx, &walls)? + crate::roof::freeze_edges(ctx, &walls)?;
    crate::run_accessory::heal(ctx, &floors)?;
    // Walls attached to a deleted roof or floor go back to their own top.
    let detached = crate::roof::detach_from(ctx, &floors)?;
    // The inserts of a deleted wall go with it; the others named are deleted by themselves.
    let mut cascaded = 0;
    for wall in &walls {
        cascaded += archbuilder_model::insert::hosted(ctx.snapshot(), *wall).len();
    }
    let alone: Vec<ObjectId> = inserts
        .into_iter()
        .filter(|id| {
            !spatial::get(ctx.snapshot(), *id)
                .is_some_and(|o| o.header.owner.is_some_and(|w| walls.contains(&w)))
        })
        .collect();
    let count = cascaded + alone.len();
    let limits = *ctx.limits();
    let txn = ctx.txn()?;
    for id in walls.iter().chain(&alone).chain(&floors) {
        // A vertical opening or floor edge goes with its host when both are named.
        let hosted_in_set = spatial::get(txn.snapshot(), *id)
            .filter(|o| {
                spatial::type_of(txn.snapshot(), o.id)
                    .as_deref()
                    .is_some_and(is_hosted_cut)
            })
            .and_then(|o| o.header.owner)
            .is_some_and(|h| floors.contains(&h));
        if !hosted_in_set {
            txn.delete(*id)?;
        }
    }
    txn.apply_delete_rules(&limits)?;
    ensure_valid(ctx).map_err(|error| because_of_deletion(error, &named))?;
    Ok(Deleted {
        walls: walls.len(),
        inserts: count,
        floors: Some(floors.len() - room_count - stair_count - roof_count).filter(|n| *n > 0),
        rooms: Some(room_count).filter(|n| *n > 0),
        stairs: Some(stair_count).filter(|n| *n > 0),
        roofs: Some(roof_count).filter(|n| *n > 0),
        frozen_edges: Some(frozen_edges).filter(|n| *n > 0),
        detached_walls: Some(detached).filter(|n| *n > 0),
    })
}

/// The refusal of a deletion of the walls `named` as the person meets it. Without a wall at
/// its corner the wall beside it ends otherwise, and a door or window near that end may no
/// longer fit: the rule then names the door and its own wall, and says nothing of the deletion
/// that is the cause. The refusal stays; its text names the deleted wall first.
fn because_of_deletion(error: Error, named: &[String]) -> Error {
    if named.is_empty() || error.code() != archbuilder_model::error::codes::INSERT_OUTSIDE.code {
        return error;
    }
    // Which of several walls is the cause is not known here: all are named, three at most.
    let deleted = match named {
        [first, second, third, _, ..] => format!("{first}, {second}, {third}, …"),
        some => some.join(", "),
    };
    let mut out = Error::new(codes::DELETE_UNFITS).with_arg("deleted", deleted);
    for (name, value) in error.arguments() {
        out = out.with_arg(name, value.clone());
    }
    for (name, value) in error.details() {
        out = out.with_detail(name, value.clone());
    }
    out
}

/// Deletes walls (with their inserts) in one transaction.
fn delete_walls(ctx: &mut Context<'_>, p: DeleteWalls) -> Result<Deleted> {
    let ids: BTreeSet<ObjectId> = match p.walls {
        Some(list) if list.len() > MAX_DELETED => {
            return Err(Error::new(arc_command::error::codes::PARAMS_INVALID));
        }
        Some(list) => list.into_iter().map(|IdParam(id)| id).collect(),
        None => selected_walls(ctx).into_iter().collect(),
    };
    delete_set(ctx, ids, BTreeSet::new(), BTreeSet::new())
}

/// The end of a baseline.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BaselineEnd {
    /// The baseline's start point.
    Start,
    /// The baseline's end point.
    End,
}

/// Parameters of `archbuilder.wall.move_end`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MoveEnd {
    /// The wall.
    pub wall: IdParam,
    /// The end that moves; the other end stays.
    pub end: BaselineEnd,
    /// The new position `[x, y]` of the end, in meters. The end of a curved wall slides along its
    /// circle toward the point.
    pub to: [f64; 2],
    /// Whether the corner is taken along: the walls whose ends met this end shift parallel to
    /// themselves to the new corner. When absent or false they stay and the corner opens.
    #[serde(default)]
    pub take_corner: Option<bool>,
    /// Other walls that are held with this one: their ends at the same corner go to the same
    /// point, and they may turn (the corner handle of two selected walls).
    #[serde(default)]
    pub with: Option<Vec<IdParam>>,
}

impl BaselineEnd {
    pub(crate) fn index(self) -> usize {
        match self {
            Self::Start => 0,
            Self::End => 1,
        }
    }
}

/// Moves one end of a wall to a point, as [`crate::meet::plan`] has it: the other end stays, and
/// so do the walls that met the moved end, whose corner opens, unless the corner is taken along. A
/// wall whose end rests on the body of this wall follows along its own line as far as this wall
/// still reaches. The doors and windows of the wall keep their distance from the end that stays.
/// The command is refused, naming the opening, when one would no longer fit, and naming the other
/// wall when this wall would come to lie on the wall that ran on in its line.
fn move_end(ctx: &mut Context<'_>, p: MoveEnd) -> Result<crate::modify::Modified> {
    let IdParam(id) = p.wall;
    expect(ctx.snapshot(), id, WALL)?;
    if !p.to.iter().all(|v| v.is_finite()) {
        return Err(Error::new(arc_command::error::codes::PARAMS_INVALID));
    }
    let gesture = crate::meet::Gesture::End {
        end: p.end.index(),
        to: p.to,
    };
    let mut held = vec![id];
    for IdParam(other) in p.with.unwrap_or_default() {
        expect(ctx.snapshot(), other, WALL)?;
        if !held.contains(&other) {
            held.push(other);
        }
    }
    crate::modify::run_gesture(ctx, &held, gesture, p.take_corner.unwrap_or(false))
}

/// Parameters of `archbuilder.wall.set_length`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetLength {
    /// The wall.
    pub wall: IdParam,
    /// The new length along the baseline, in meters (a text may carry its unit).
    pub length: QuantityParam,
    /// The end that stays. When absent: the joined end when only one is joined, else the end
    /// farther from `click`, else the start.
    #[serde(default)]
    pub fixed: Option<BaselineEnd>,
    /// The point `[x, y]` of the click that selected the wall.
    #[serde(default)]
    pub click: Option<[f64; 2]>,
}

/// Sets the length of a wall: one end stays and the other goes along the line of the wall, or
/// along its circle for a curved wall, whose center and radius stay. Only this wall changes; the
/// walls that met the moving end stay and the corner opens, as for [`move_end`].
fn set_wall_length(ctx: &mut Context<'_>, p: SetLength) -> Result<crate::modify::Modified> {
    let IdParam(id) = p.wall;
    expect(ctx.snapshot(), id, WALL)?;
    let length = crate::length(ctx, &p.length)?.value();
    let hint = crate::meet::FixedHint {
        pin: p.fixed.map(BaselineEnd::index),
        click: p.click.filter(|c| c.iter().all(|v| v.is_finite())),
        handle: None,
    };
    let fixed = crate::meet::fixed_end(ctx.snapshot(), id, &hint)
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let gesture = crate::meet::Gesture::Length { fixed, length };
    crate::modify::run_gesture(ctx, &[id], gesture, false)
}

/// Flips walls: the baseline is reversed (start and end swap) and the location line stays. The
/// exterior side swaps; the body of a wall on its center line stays where it is, and the body of
/// a wall on a face moves to the other side of the line, the face on the line keeping its kind.
fn flip_walls(ctx: &mut Context<'_>, p: FlipWalls) -> Result<()> {
    let ids: BTreeSet<ObjectId> = match p.walls {
        Some(list) if list.len() > MAX_DELETED => {
            return Err(Error::new(arc_command::error::codes::PARAMS_INVALID));
        }
        Some(list) => list.into_iter().map(|IdParam(id)| id).collect(),
        None => selected_walls(ctx).into_iter().collect(),
    };
    if ids.is_empty() {
        return Err(Error::new(codes::NOTHING_SELECTED));
    }
    for id in &ids {
        expect(ctx.snapshot(), *id, WALL)?;
    }
    // Floors keep their edges where they are: the left of a reversed baseline is the other side.
    let flips: Vec<(
        ObjectId,
        archbuilder_model::wall::Wall,
        archbuilder_model::wall::Wall,
    )> = ids
        .iter()
        .filter_map(|id| {
            let w = spatial::get(ctx.snapshot(), *id)
                .and_then(|o| archbuilder_model::wall::Wall::from_values(&o.values))?;
            let new = archbuilder_model::wall::Wall {
                start: w.end,
                end: w.start,
                start_join: w.end_join,
                end_join: w.start_join,
                // The same arc seen from the other end bulges the other way.
                bulge: -w.bulge,
                ..w
            };
            Some((*id, w, new))
        })
        .collect();
    let mut retargeted = Vec::new();
    for object in spatial::objects(ctx.snapshot(), FLOOR) {
        if let Some(vertices) = archbuilder_model::floor::Floor::from_values(&object.values)
            .and_then(|f| f.flipped(&flips))
        {
            retargeted.push((
                object.id,
                archbuilder_model::floor::Floor::vertex_values(&vertices),
            ));
        }
    }
    for (floor, vertices) in retargeted {
        ctx.txn()?
            .modify(floor, arc_doc::FieldPath::new("vertices"), Some(vertices))?;
    }
    for id in ids {
        let Some(wall) = spatial::get(ctx.snapshot(), id)
            .and_then(|w| archbuilder_model::wall::Wall::from_values(&w.values))
        else {
            continue;
        };
        // The inserts keep their place and swing: distance from the new start, the other facing.
        let hosted = archbuilder_model::insert::hosted(ctx.snapshot(), id);
        let txn = ctx.txn()?;
        // The regions of the faces go with their sides, measured from the new start.
        crate::face::keep_place(txn, id, 0.0, Some(wall.length()))?;
        for (object, item) in hosted {
            txn.modify(
                object.id,
                arc_doc::FieldPath::new("distance"),
                Some(types::length((wall.length() - item.distance).max(0.0))),
            )?;
            txn.modify(
                object.id,
                arc_doc::FieldPath::new("facing"),
                Some(Value::Enum(item.facing.flipped().code())),
            )?;
        }
        if wall.is_arc() {
            txn.modify(
                id,
                arc_doc::FieldPath::new("bulge"),
                Some(Value::F64(-wall.bulge)),
            )?;
        }
        // The ends swap with the baseline, and so do their join styles.
        for (field, style) in [("start_join", wall.end_join), ("end_join", wall.start_join)] {
            txn.modify(
                id,
                arc_doc::FieldPath::new(field),
                Some(Value::Enum(style.code())),
            )?;
        }
        for (field, value) in [
            ("start_x", wall.end[0]),
            ("start_y", wall.end[1]),
            ("end_x", wall.start[0]),
            ("end_y", wall.start[1]),
        ] {
            txn.modify(
                id,
                arc_doc::FieldPath::new(field),
                Some(types::length(value)),
            )?;
        }
    }
    ensure_valid(ctx)
}

/// Sets the join style of the chosen ends of walls, in one transaction.
fn set_join(
    ctx: &mut Context<'_>,
    walls: Option<Vec<IdParam>>,
    end: Option<WallEnd>,
    style: JoinStyle,
) -> Result<()> {
    let ids: BTreeSet<ObjectId> = match walls {
        Some(list) if list.len() > MAX_DELETED => {
            return Err(Error::new(arc_command::error::codes::PARAMS_INVALID));
        }
        Some(list) => list.into_iter().map(|IdParam(id)| id).collect(),
        None => selected_walls(ctx).into_iter().collect(),
    };
    if ids.is_empty() {
        return Err(Error::new(codes::NOTHING_SELECTED));
    }
    for id in &ids {
        expect(ctx.snapshot(), *id, WALL)?;
    }
    let fields: &[&str] = match end.unwrap_or_default() {
        WallEnd::Start => &["start_join"],
        WallEnd::End => &["end_join"],
        WallEnd::Both => &["start_join", "end_join"],
    };
    let txn = ctx.txn()?;
    for id in ids {
        for field in fields {
            txn.modify(
                id,
                arc_doc::FieldPath::new(*field),
                Some(Value::Enum(style.code())),
            )?;
        }
    }
    ensure_valid(ctx)
}

/// Deletes the selected walls and inserts; with neither selected, the selected storey.
/// The elements a floor, roof or ceiling hosts that are deleted by themselves: vertical openings
/// floor edges, dormers and roof edge elements.
fn is_hosted_cut(key: &str) -> bool {
    use archbuilder_model::types as t;
    [t::VERTICAL_OPENING, t::FLOOR_EDGE, t::DORMER, t::ROOF_EDGE].contains(&key)
}

fn delete_selection(ctx: &mut Context<'_>, _: DeleteSelection) -> Result<Deleted> {
    // Annotations belong to a view: a selection of them only deletes them, a mix is refused.
    let selected = ctx.selection().to_vec();
    crate::annotation::reject_mixed(ctx.snapshot(), &selected)?;
    if !selected.is_empty()
        && archbuilder_model::annotation::split(ctx.snapshot(), &selected)
            .1
            .is_empty()
    {
        crate::annotation::delete_selected(ctx)?;
        return Ok(Deleted::default());
    }
    // Group instances go with the elements they generated, before anything else is considered.
    let instances: Vec<ObjectId> = ctx
        .selection()
        .iter()
        .copied()
        .filter(|id| {
            spatial::type_of(ctx.snapshot(), *id).as_deref() == Some(types::GROUP_INSTANCE)
        })
        .collect();
    if !instances.is_empty() {
        crate::group::delete_instances(ctx, &instances)?;
        let others = ctx.selection().iter().any(|id| {
            spatial::type_of(ctx.snapshot(), *id).is_some_and(|k| k != types::GROUP_INSTANCE)
        });
        if !others {
            return Ok(Deleted::default());
        }
    }
    let walls: BTreeSet<ObjectId> = selected_walls(ctx).into_iter().collect();
    let snapshot = ctx.snapshot();
    let inserts: BTreeSet<ObjectId> = ctx
        .selection()
        .iter()
        .copied()
        .filter(|id| crate::insert::is_insert(snapshot, *id))
        .collect();
    let floors: BTreeSet<ObjectId> = ctx
        .selection()
        .iter()
        .copied()
        .filter(|id| {
            // The storey's own elements other than walls, which nothing else depends on.
            spatial::type_of(ctx.snapshot(), *id).is_some_and(|k| {
                (k != WALL && archbuilder_model::types::is_storey_element(&k))
                    || k == archbuilder_model::types::FOREIGN_ELEMENT
                    || archbuilder_model::topo::is_site_key(&k)
                    || archbuilder_model::types::is_datum(&k)
                    || is_hosted_cut(&k)
            })
        })
        .collect();
    if walls.is_empty() && inserts.is_empty() && floors.is_empty() {
        crate::structure::delete_storey(ctx, crate::structure::DeleteStorey::default())
            .map(|()| Deleted::default())
    } else {
        delete_set(ctx, walls, inserts, floors)
    }
}

/// The storey a wall goes on: the given one, the selection's, else the lowest.
pub(crate) fn storey_for(ctx: &Context<'_>, given: Option<IdParam>) -> Result<Object> {
    let snapshot = ctx.snapshot();
    if let Some(IdParam(id)) = given {
        return expect(snapshot, id, STOREY);
    }
    // The storey of the plan the application shows, as its own tools take it.
    let shown = ctx
        .setting(crate::annotation::VIEW_SETTING)
        .and_then(|v| v.as_str().and_then(|s| s.parse::<ObjectId>().ok()))
        .filter(|id| {
            spatial::type_of(snapshot, *id).as_deref() == Some(archbuilder_model::types::PLAN_VIEW)
        })
        .and_then(|id| spatial::get(snapshot, spatial::get(snapshot, id)?.header.owner?));
    if let Some(storey) = shown {
        return expect(snapshot, storey.id, STOREY);
    }
    for id in ctx.selection() {
        let found = match spatial::type_of(snapshot, *id).as_deref() {
            Some(STOREY) => spatial::get(snapshot, *id),
            Some(k) if archbuilder_model::types::is_storey_element(k) => {
                spatial::get(snapshot, *id)
                    .and_then(|w| w.header.owner)
                    .and_then(|owner| spatial::get(snapshot, owner))
            }
            Some(LEVEL) => spatial::objects(snapshot, STOREY)
                .into_iter()
                .find(|s| spatial::level_of(snapshot, s).is_some_and(|l| l.id == *id)),
            _ => None,
        };
        if let Some(found) = found {
            return Ok((*found).clone());
        }
    }
    spatial::lowest_storey(snapshot)
        .map(|s| (*s).clone())
        .ok_or_else(|| Error::new(codes::NO_BUILDING))
}

/// The type of `kind` a new instance gets: the one `given` names, else the document's default,
/// else a new generic one.
pub(crate) fn choose_type(
    ctx: &mut Context<'_>,
    kind: TypeKind,
    given: Option<&str>,
) -> Result<ObjectId> {
    let snapshot = ctx.txn()?.snapshot().clone();
    if let Some(text) = given.filter(|t| !t.trim().is_empty()) {
        return crate::element_type::resolve(&snapshot, kind, text);
    }
    if let Some(id) = crate::element_type::default_of(&snapshot, kind) {
        return Ok(id);
    }
    crate::element_type::ensure(ctx, kind, &crate::element_type::generic(kind))
}

pub(crate) fn next_wall_name(snapshot: &Snapshot, storey: ObjectId, language: &str) -> String {
    let used = spatial::walls(snapshot, storey);
    let taken = |name: &str| {
        used.iter().any(|w| {
            types::text(&w.values, types::wall::NAME).is_some_and(|n| names::same(n, name))
        })
    };
    (used.len() + 1..)
        .map(|n| defaults::wall(language, n))
        .find(|name| !taken(name))
        .unwrap_or_default()
}

#[allow(
    clippy::too_many_lines,
    reason = "the storey, type, height, baseline and the record"
)]
pub(crate) fn create_wall(ctx: &mut Context<'_>, p: CreateWall) -> Result<WallCreated> {
    let storey = storey_for(ctx, p.storey)?;
    let meters = |ctx: &Context<'_>, param: &Option<QuantityParam>, default: f64| match param {
        Some(param) => crate::length(ctx, param).map(|q| q.value()),
        None => Ok(default),
    };
    let wall_type = crate::element_type::layered_for(
        ctx,
        TypeKind::Wall,
        p.wall_type.as_deref(),
        p.thickness.as_ref(),
    )?;
    let base_offset = meters(ctx, &p.base_offset, 0.0)?;
    // A given height leaves the top unconnected; else the top follows the level above.
    let top_level = match (&p.height, p.top_level) {
        (Some(_), None) => None,
        (_, Some(IdParam(id))) => Some(expect(ctx.snapshot(), id, LEVEL)?.id),
        (None, None) => spatial::level_above(ctx.snapshot(), &storey)
            // A base at or above the level above leaves the wall unconnected.
            .filter(|l| {
                types::meters(&l.values, types::level::ELEVATION).is_some_and(|e| {
                    e - (spatial::storey_elevation(ctx.snapshot(), &storey) + base_offset)
                        >= types::HEIGHT_RANGE.0
                })
            })
            .map(|l| l.id),
    };
    let default_height = spatial::default_wall_height(ctx.snapshot(), &storey);
    let own = spatial::storey_elevation(ctx.snapshot(), &storey) + base_offset;
    let height = match (&p.height, top_level) {
        (Some(_), _) => meters(ctx, &p.height, default_height)?,
        (None, Some(level)) => spatial::get(ctx.snapshot(), level)
            .and_then(|l| types::meters(&l.values, types::level::ELEVATION))
            .map_or(default_height, |e| e - own),
        (None, None) => default_height,
    };
    let location = p.location_line.map_or(LocationLine::Center, Into::into);
    let name = match p.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        Some(name) => name.to_owned(),
        None => next_wall_name(ctx.snapshot(), storey.id, &language(ctx)),
    };
    // A flipped wall stores its baseline reversed.
    let flip = p.flip.unwrap_or(false);
    let baseline = if flip {
        [p.end, p.start]
    } else {
        [p.start, p.end]
    };
    // The bulge of the arc as stored (the baseline may be reversed).
    let bulge = match (p.bulge, p.through) {
        (Some(_), Some(_)) => return Err(Error::new(arc_command::error::codes::PARAMS_INVALID)),
        (Some(b), None) if b.is_finite() && b.abs() <= archbuilder_model::floor::MAX_BULGE => b,
        (Some(_), None) => return Err(Error::new(arc_command::error::codes::PARAMS_INVALID)),
        (None, Some(via)) => archbuilder_model::sketch::bulge_through(p.start, via, p.end)
            .ok_or_else(|| Error::new(arc_command::error::codes::PARAMS_INVALID))?,
        (None, None) => 0.0,
    };
    let leaves = leaves(p.start, p.end, bulge);
    let join = p.join.unwrap_or(true);
    let style = Some(Value::Enum(if join {
        JoinStyle::Auto.code()
    } else {
        JoinStyle::Disallowed.code()
    }));
    let bulge = if flip { -bulge } else { bulge };
    let id = create(
        ctx,
        WALL,
        Some(storey.id),
        vec![
            Some(named(&name)),
            Some(types::length(baseline[0][0])),
            Some(types::length(baseline[0][1])),
            Some(types::length(baseline[1][0])),
            Some(types::length(baseline[1][1])),
            Some(types::length(DEFAULT_THICKNESS)),
            Some(types::length(height)),
            Some(types::length(base_offset)),
            Some(Value::Enum(location.code())),
            top_level.map(Value::Reference),
            style.clone(),
            style,
            None,
            Some(types::length(0.0)),
            Some(types::length(0.0)),
        ],
    )?;
    if bulge.abs() >= archbuilder_model::floor::MIN_BULGE {
        ctx.txn()?.modify(
            id,
            arc_doc::FieldPath::new("bulge"),
            Some(Value::F64(bulge)),
        )?;
    }
    if let Some(offset) = &p.top_offset {
        let offset = crate::length(ctx, offset)?;
        ctx.txn()?.modify(
            id,
            arc_doc::FieldPath::new("top_offset"),
            Some(Value::Quantity(offset)),
        )?;
    }
    if let Some(bounds) = p.room_bounding {
        ctx.txn()?.modify(
            id,
            arc_doc::FieldPath::new("room_bounding"),
            Some(Value::Bool(bounds)),
        )?;
    }
    crate::element_type::assign(ctx, id, TypeKind::Wall, wall_type)?;
    ensure_valid(ctx)?;
    let thickness = spatial::get(ctx.txn()?.snapshot(), id)
        .and_then(|w| types::meters(&w.values, types::wall::THICKNESS))
        .unwrap_or(DEFAULT_THICKNESS);
    Ok(WallCreated {
        wall: IdParam(id),
        storey: IdParam(storey.id),
        start: p.start,
        end: p.end,
        thickness,
        wall_type: IdParam(wall_type),
        height,
        top_level: top_level.map(IdParam),
        flip,
        base_offset,
        location_line: location.into(),
        arc: bulge.abs() >= archbuilder_model::floor::MIN_BULGE,
        join,
        leaves,
    })
}

/// A point behind `end` on the tangent there of the baseline drawn from `start`, and `end`.
pub(crate) fn leaves(start: [f64; 2], end: [f64; 2], bulge: f64) -> [[f64; 2]; 2] {
    let way = shape::heading(&Segment { start, end, bulge }, true);
    let length = way[0].hypot(way[1]).max(f64::MIN_POSITIVE);
    [[end[0] - way[0] / length, end[1] - way[1] / length], end]
}

/// Where the keyword `top` moves the top of the walls to: the next level up from `current`, then
/// unconnected (`None`) after the highest, then the lowest again.
pub(crate) fn next_top(
    snapshot: &Snapshot,
    storey: &Object,
    current: Option<ObjectId>,
) -> Option<ObjectId> {
    let own = spatial::storey_elevation(snapshot, storey);
    let above: Vec<ObjectId> = spatial::levels(snapshot, storey.header.owner?)
        .iter()
        .filter(|l| {
            types::meters(&l.values, types::level::ELEVATION)
                .is_some_and(|e| e - own >= HEIGHT_RANGE.0)
        })
        .map(|l| l.id)
        .collect();
    match current.and_then(|c| above.iter().position(|l| *l == c)) {
        Some(at) => above.get(at + 1).copied(),
        None => above.first().copied(),
    }
}

/// The keywords that change a value at once, without asking for one.
fn take_switch(
    state: &PromptState<'_>,
    over: &mut Map<String, Json>,
    shown: &Shown,
    keyword: &str,
) {
    let (name, now) = match keyword {
        // The other side of the location line.
        "flip" => ("flip", shown.flip),
        "arc" => ("arc", shown.arc),
        "join" => ("join", shown.join),
        _ => return take_top(state, over, shown),
    };
    over.insert(name.to_owned(), Json::from(!now));
}

/// Moves the top of the walls on: the answer to the keyword `top`.
pub(crate) fn take_top(state: &PromptState<'_>, over: &mut Map<String, Json>, shown: &Shown) {
    let Some(storey) = shown.object.as_deref() else {
        return;
    };
    if let Some(level) = next_top(state.snapshot, storey, shown.top) {
        over.insert("top_level".to_owned(), Json::from(level.to_string()));
        over.insert("height".to_owned(), Json::Null);
    } else {
        over.insert("top_level".to_owned(), Json::Null);
        over.insert("height".to_owned(), Json::from(shown.meters.1));
    }
}

/// A message of the catalog, named by identifier.
pub(crate) struct Msg {
    pub(crate) message_id: &'static str,
}

const PROMPT_START: Msg = Msg {
    message_id: "ab-prompt-wall-start",
};
const PROMPT_END: Msg = Msg {
    message_id: "ab-prompt-wall-end",
};
pub(crate) const PROMPT_THICKNESS: Msg = Msg {
    message_id: "ab-prompt-wall-thickness",
};
pub(crate) const PROMPT_HEIGHT: Msg = Msg {
    message_id: "ab-prompt-wall-height",
};
const PROMPT_LOCATION: Msg = Msg {
    message_id: "ab-prompt-wall-location",
};
pub(crate) const KEY_THICKNESS: Msg = Msg {
    message_id: "ab-keyword-wall-thickness",
};
pub(crate) const KEY_HEIGHT: Msg = Msg {
    message_id: "ab-keyword-wall-height",
};
pub(crate) const KEY_LOCATION: Msg = Msg {
    message_id: "ab-keyword-wall-location",
};
pub(crate) const KEY_FLIP: Msg = Msg {
    message_id: "ab-keyword-wall-flip",
};
const KEY_ARC: Msg = Msg {
    message_id: "ab-keyword-wall-arc",
};
const PROMPT_THROUGH: Msg = Msg {
    message_id: "ab-prompt-wall-through",
};
pub(crate) const KEY_TOP: Msg = Msg {
    message_id: "ab-keyword-wall-top",
};
pub(crate) const KEY_JOIN: Msg = Msg {
    message_id: "ab-keyword-wall-join",
};
const KEY_CLOSE: Msg = Msg {
    message_id: "ab-keyword-wall-close",
};
const KEY_CORE_CENTER: Msg = Msg {
    message_id: "ab-keyword-wall-core-center",
};
const KEY_CORE_EXTERIOR: Msg = Msg {
    message_id: "ab-keyword-wall-core-exterior",
};
const KEY_CORE_INTERIOR: Msg = Msg {
    message_id: "ab-keyword-wall-core-interior",
};
const KEY_CENTER: Msg = Msg {
    message_id: "ab-keyword-wall-center",
};
const KEY_EXTERIOR: Msg = Msg {
    message_id: "ab-keyword-wall-exterior",
};
const KEY_INTERIOR: Msg = Msg {
    message_id: "ab-keyword-wall-interior",
};

/// The prompts of `archbuilder.wall.create`; see the module documentation.
#[derive(Debug)]
pub struct WallPrompts;

/// The point of a JSON `[x, y]`.
pub fn point_of(value: Option<&Json>) -> Option<[f64; 2]> {
    let items = value?.as_array()?;
    match items.as_slice() {
        [x, y] => Some([x.as_f64()?, y.as_f64()?]),
        _ => None,
    }
}

/// What the prompts show: the storey and the options in effect.
pub(crate) struct Shown {
    storey: String,
    thickness: String,
    height: String,
    location: &'static str,
    /// The thickness and the height in meters, the defaults of their prompts.
    pub(crate) meters: (f64, f64),
    /// Whether the interface language is Turkish: its keywords have their own shortcut letters.
    pub(crate) turkish: bool,
    /// Whether the wall being placed is flipped.
    pub(crate) flip: bool,
    /// Whether the wall being placed is an arc: a third point on it is asked for.
    arc: bool,
    /// Whether the wall being placed joins at its ends.
    pub(crate) join: bool,
    /// The level the top is constrained to, and its name; `None` when unconnected.
    top: Option<ObjectId>,
    top_name: String,
    object: Option<Arc<Object>>,
}

impl Shown {
    pub(crate) fn of(state: &PromptState<'_>, over: &Map<String, Json>) -> Self {
        let snapshot = state.snapshot;
        let storey = state
            .preset
            .get("storey")
            .and_then(Json::as_str)
            .and_then(|s| ObjectId::from_str(s).ok())
            .and_then(|id| spatial::get(snapshot, id))
            .or_else(|| spatial::lowest_storey(snapshot));
        let number = |key: &str| {
            over.get(key)
                .or_else(|| state.preset.get(key))
                .and_then(Json::as_f64)
        };
        let unit = spatial::unit_settings(snapshot);
        let language = state
            .setting(LANGUAGE_SETTING)
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        let text = |meters| length_text(meters, unit, decimal_separator(&language));
        let value = |key: &str| over.get(key).or_else(|| state.preset.get(key));
        // A given height leaves the top unconnected; else the chosen or the next level holds it.
        let top = match value("height").filter(|h| !h.is_null()) {
            Some(_) => None,
            None => match value("top_level").and_then(Json::as_str) {
                Some(id) => ObjectId::from_str(id).ok(),
                None => storey
                    .as_ref()
                    .and_then(|s| spatial::level_above(snapshot, s))
                    .map(|l| l.id),
            },
        };
        let level = top.and_then(|id| spatial::get(snapshot, id));
        let height = number("height")
            .or_else(|| {
                let own = spatial::storey_elevation(snapshot, storey.as_deref()?);
                let at = types::meters(&level.as_ref()?.values, types::level::ELEVATION)?;
                Some(at - own)
            })
            .or_else(|| {
                storey
                    .as_ref()
                    .map(|s| spatial::default_wall_height(snapshot, s))
            });
        let location = match over
            .get("location_line")
            .or_else(|| state.preset.get("location_line"))
            .and_then(Json::as_str)
        {
            Some(name) => LocationLine::ALL
                .into_iter()
                .find(|l| l.name() == name)
                .map_or("center", LocationLine::name),
            None => "center",
        };
        Self {
            join: value("join").and_then(Json::as_bool).unwrap_or(true),
            top,
            top_name: level
                .and_then(|l| types::text(&l.values, types::level::NAME).map(str::to_owned))
                .unwrap_or_default(),
            object: storey.clone(),
            storey: storey
                .and_then(|s| types::text(&s.values, storey::NAME).map(str::to_owned))
                .unwrap_or_default(),
            thickness: text(number("thickness").unwrap_or(DEFAULT_THICKNESS)),
            height: text(height.unwrap_or(defaults::STOREY_HEIGHT)),
            location,
            meters: (
                number("thickness").unwrap_or(DEFAULT_THICKNESS),
                height.unwrap_or(defaults::STOREY_HEIGHT),
            ),
            turkish: language.starts_with("tr"),
            flip: over
                .get("flip")
                .or_else(|| state.preset.get("flip"))
                .and_then(Json::as_bool)
                .unwrap_or(false),
            arc: over
                .get("arc")
                .or_else(|| state.preset.get("arc"))
                .and_then(Json::as_bool)
                .unwrap_or(false),
        }
    }

    pub(crate) fn arg(&self, prompt: Prompt) -> Prompt {
        prompt
            .with_arg("storey", self.storey.as_str())
            .with_arg("thickness", self.thickness.as_str())
            .with_arg("height", self.height.as_str())
            .with_arg("location", self.location)
            // The values in effect as plain numbers and words, for a host that draws a preview.
            .with_arg("thickness_m", self.meters.0.to_string())
            .with_arg("height_m", self.meters.1.to_string())
            .with_arg(
                "top_level",
                self.top.map(|l| l.to_string()).unwrap_or_default(),
            )
            .with_arg("flip", self.flip.to_string())
            .with_arg("arc", self.arc.to_string())
            .with_arg("join", self.join.to_string())
            .with_arg("bound", if self.top.is_some() { "level" } else { "free" })
            .with_arg("top", self.top_name.as_str())
    }
}

pub(crate) fn distance(min_max: (f64, f64)) -> Accept {
    Accept::Distance {
        min: Some(min_max.0),
        max: Some(min_max.1),
    }
}

/// The shortcut letter of a keyword: the English one, or the letter the Turkish label gives.
pub(crate) fn shortcut(shown: &Shown, english: char, turkish: char) -> char {
    if shown.turkish { turkish } else { english }
}

fn point_prompt(key: String, message: &Msg, close: bool, options: bool, shown: &Shown) -> Prompt {
    let mut keywords = vec![
        KeywordOption::new("thickness", KEY_THICKNESS.message_id)
            .with_shortcut(shortcut(shown, 't', 'k')),
        KeywordOption::new("height", KEY_HEIGHT.message_id)
            .with_shortcut(shortcut(shown, 'h', 'y')),
        KeywordOption::new("location", KEY_LOCATION.message_id)
            .with_shortcut(shortcut(shown, 'l', 'o')),
        KeywordOption::new("flip", KEY_FLIP.message_id).with_shortcut(shortcut(shown, 'f', 'ç')),
        KeywordOption::new("arc", KEY_ARC.message_id).with_shortcut(shortcut(shown, 'a', 'a')),
        KeywordOption::new("top", KEY_TOP.message_id).with_shortcut(shortcut(shown, 'u', 'ü')),
        KeywordOption::new("join", KEY_JOIN.message_id).with_shortcut(shortcut(shown, 'j', 'b')),
    ];
    if close {
        keywords.push(
            KeywordOption::new("close", KEY_CLOSE.message_id)
                .with_shortcut(shortcut(shown, 'c', 'p')),
        );
    }
    let prompt = Prompt::new(
        key,
        message.message_id,
        Accept::Point {
            dims: PointDims::Two,
        },
    );
    // The point on the arc takes no options: it only places the point.
    if options {
        prompt.or(Accept::keywords(keywords))
    } else {
        prompt
    }
}

pub(crate) fn location_prompt(key: String, shown: &Shown) -> Prompt {
    Prompt::new(
        key,
        PROMPT_LOCATION.message_id,
        Accept::keywords([
            KeywordOption::new("center", KEY_CENTER.message_id)
                .with_shortcut(shortcut(shown, 'c', 'e')),
            KeywordOption::new("exterior", KEY_EXTERIOR.message_id)
                .with_shortcut(shortcut(shown, 'e', 'd')),
            KeywordOption::new("interior", KEY_INTERIOR.message_id)
                .with_shortcut(shortcut(shown, 'i', 'i')),
            KeywordOption::new("core_center", KEY_CORE_CENTER.message_id)
                .with_shortcut(shortcut(shown, 'o', 'k')),
            KeywordOption::new("core_exterior", KEY_CORE_EXTERIOR.message_id)
                .with_shortcut(shortcut(shown, 'x', 'r')),
            KeywordOption::new("core_interior", KEY_CORE_INTERIOR.message_id)
                .with_shortcut(shortcut(shown, 'n', 'n')),
        ]),
    )
    .with_default(PromptInput::Keyword(shown.location.to_owned()))
}

impl WallPrompts {
    /// Reads the answers: the start point (when not preset) and the end point, with the options
    /// set on the way. Returns the start point and the next step.
    fn scan(state: &PromptState<'_>) -> (Option<[f64; 2]>, Step) {
        let close_to = point_of(state.preset.get("close_to"));
        let mut over = Map::new();
        let mut start = point_of(state.preset.get("start"));
        let mut end = None;
        let mut through = None;
        let mut at = 0;
        for stage in [0, 1, 2] {
            if stage == 0 && start.is_some() {
                continue;
            }
            // The third point is asked for only when the wall is an arc, which a keyword at the
            // first two prompts switches on and off.
            if stage == 2 && !Shown::of(state, &over).arc {
                continue;
            }
            loop {
                let shown = Shown::of(state, &over);
                let message = match stage {
                    0 => &PROMPT_START,
                    1 => &PROMPT_END,
                    _ => &PROMPT_THROUGH,
                };
                let Some(answer) = state.answers.get(at) else {
                    let prompt = point_prompt(
                        format!("point-{at}"),
                        message,
                        stage == 1 && close_to.is_some(),
                        stage < 2,
                        &shown,
                    );
                    return (start, Step::Ask(shown.arg(prompt)));
                };
                at += 1;
                match &answer.input {
                    PromptInput::Point(p) => {
                        match stage {
                            0 => start = Some([p.x, p.y]),
                            1 => end = Some([p.x, p.y]),
                            _ => through = Some([p.x, p.y]),
                        }
                        break;
                    }
                    PromptInput::Keyword(k) if k == "close" && stage == 1 && close_to.is_some() => {
                        end = close_to;
                        break;
                    }
                    PromptInput::Keyword(k)
                        if matches!(k.as_str(), "flip" | "arc" | "join" | "top") =>
                    {
                        take_switch(state, &mut over, &shown, k);
                    }
                    PromptInput::Keyword(k) => {
                        let ask = match k.as_str() {
                            "thickness" => Prompt::new(
                                format!("value-{at}"),
                                PROMPT_THICKNESS.message_id,
                                distance((types::MIN_WALL_THICKNESS, THICKNESS_RANGE.1)),
                            )
                            .with_default(PromptInput::Distance(shown.meters.0)),
                            "height" => Prompt::new(
                                format!("value-{at}"),
                                PROMPT_HEIGHT.message_id,
                                distance(HEIGHT_RANGE),
                            )
                            .with_default(PromptInput::Distance(shown.meters.1)),
                            _ => location_prompt(format!("value-{at}"), &shown),
                        };
                        let Some(value) = state.answers.get(at) else {
                            return (start, Step::Ask(shown.arg(ask)));
                        };
                        at += 1;
                        match (k.as_str(), &value.input) {
                            ("thickness" | "height", PromptInput::Distance(d)) => {
                                over.insert(k.clone(), Json::from(*d));
                            }
                            ("location", PromptInput::Keyword(l)) => {
                                over.insert("location_line".to_owned(), Json::from(l.as_str()));
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut params = over;
        if let Some(via) = through {
            params.insert("through".to_owned(), Json::from(via.to_vec()));
        }
        if params.get("height").is_some_and(|h| !h.is_null()) {
            // A typed height leaves the top unconnected.
            params.insert("top_level".to_owned(), Json::Null);
        }
        for (key, point) in [("start", start), ("end", end)] {
            params.insert(
                key.to_owned(),
                point.map_or(Json::Null, |p| Json::from(p.to_vec())),
            );
        }
        (start, Step::Done(params))
    }
}

impl PromptMachine for WallPrompts {
    fn next(&self, state: &PromptState<'_>) -> Result<Step> {
        Ok(Self::scan(state).1)
    }

    fn check(&self, state: &PromptState<'_>, prompt: &Prompt, input: &PromptInput) -> Result<()> {
        // Only the end point can repeat the start point; it is the second point prompt of the path.
        if let (PromptInput::Point(Point { x, y, .. }), (Some(start), true)) = (
            input,
            (
                Self::scan(state).0,
                prompt.message.id == PROMPT_END.message_id,
            ),
        ) && (x - start[0]).hypot(y - start[1]) < MIN_WALL_LENGTH
        {
            return Err(Error::new(codes::WALL_END_SAME));
        }
        Ok(())
    }
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
#[allow(clippy::too_many_lines, reason = "one registration per command")]
pub fn register(registry: &mut Registry) -> Result<()> {
    const LABEL: Msg = Msg {
        message_id: "ab-cmd-wall-create-label",
    };
    const DESCRIPTION: Msg = Msg {
        message_id: "ab-cmd-wall-create-description",
    };
    registry.register(
        CommandSpec::new(
            WALL_CREATE,
            LABEL.message_id,
            DESCRIPTION.message_id,
            |ctx: &mut Context<'_>, p: CreateWall| create_wall(ctx, p),
        )
        .with_prompt(Arc::new(WallPrompts)),
    )?;
    const ARC_LABEL: Msg = Msg {
        message_id: "ab-cmd-wall-create-arc-label",
    };
    const ARC_DESCRIPTION: Msg = Msg {
        message_id: "ab-cmd-wall-create-arc-description",
    };
    registry.register(
        CommandSpec::new(
            WALL_CREATE_ARC,
            ARC_LABEL.message_id,
            ARC_DESCRIPTION.message_id,
            |ctx: &mut Context<'_>, p: CreateWall| create_wall(ctx, p),
        )
        .with_prompt(Arc::new(WallPrompts)),
    )?;
    const WALL_DELETE_LABEL: Msg = Msg {
        message_id: "ab-cmd-wall-delete-label",
    };
    const WALL_DELETE_DESCRIPTION: Msg = Msg {
        message_id: "ab-cmd-wall-delete-description",
    };
    const OBJECT_DELETE_LABEL: Msg = Msg {
        message_id: "ab-cmd-object-delete-label",
    };
    const OBJECT_DELETE_DESCRIPTION: Msg = Msg {
        message_id: "ab-cmd-object-delete-description",
    };
    registry.register(CommandSpec::new(
        WALL_DELETE,
        WALL_DELETE_LABEL.message_id,
        WALL_DELETE_DESCRIPTION.message_id,
        delete_walls,
    ))?;
    const WALL_FLIP_LABEL: Msg = Msg {
        message_id: "ab-cmd-wall-flip-label",
    };
    const WALL_FLIP_DESCRIPTION: Msg = Msg {
        message_id: "ab-cmd-wall-flip-description",
    };
    registry.register(CommandSpec::new(
        WALL_FLIP,
        WALL_FLIP_LABEL.message_id,
        WALL_FLIP_DESCRIPTION.message_id,
        flip_walls,
    ))?;
    const MOVE_END_LABEL: Msg = Msg {
        message_id: "ab-cmd-wall-move-end-label",
    };
    const MOVE_END_DESCRIPTION: Msg = Msg {
        message_id: "ab-cmd-wall-move-end-description",
    };
    registry.register(CommandSpec::new(
        WALL_MOVE_END,
        MOVE_END_LABEL.message_id,
        MOVE_END_DESCRIPTION.message_id,
        move_end,
    ))?;
    const SET_LENGTH_LABEL: Msg = Msg {
        message_id: "ab-cmd-wall-set-length-label",
    };
    const SET_LENGTH_DESCRIPTION: Msg = Msg {
        message_id: "ab-cmd-wall-set-length-description",
    };
    registry.register(CommandSpec::new(
        WALL_SET_LENGTH,
        SET_LENGTH_LABEL.message_id,
        SET_LENGTH_DESCRIPTION.message_id,
        set_wall_length,
    ))?;
    const JOIN_STYLE_LABEL: Msg = Msg {
        message_id: "ab-cmd-wall-join-style-label",
    };
    const JOIN_STYLE_DESCRIPTION: Msg = Msg {
        message_id: "ab-cmd-wall-join-style-description",
    };
    const DISALLOW_LABEL: Msg = Msg {
        message_id: "ab-cmd-wall-disallow-join-label",
    };
    const DISALLOW_DESCRIPTION: Msg = Msg {
        message_id: "ab-cmd-wall-disallow-join-description",
    };
    const ALLOW_LABEL: Msg = Msg {
        message_id: "ab-cmd-wall-allow-join-label",
    };
    const ALLOW_DESCRIPTION: Msg = Msg {
        message_id: "ab-cmd-wall-allow-join-description",
    };
    registry.register(CommandSpec::new(
        WALL_JOIN_STYLE,
        JOIN_STYLE_LABEL.message_id,
        JOIN_STYLE_DESCRIPTION.message_id,
        |ctx: &mut Context<'_>, p: SetJoinStyle| set_join(ctx, p.walls, p.end, p.style.into()),
    ))?;
    registry.register(CommandSpec::new(
        WALL_DISALLOW_JOIN,
        DISALLOW_LABEL.message_id,
        DISALLOW_DESCRIPTION.message_id,
        |ctx: &mut Context<'_>, p: JoinEnds| set_join(ctx, p.walls, p.end, JoinStyle::Disallowed),
    ))?;
    registry.register(CommandSpec::new(
        WALL_ALLOW_JOIN,
        ALLOW_LABEL.message_id,
        ALLOW_DESCRIPTION.message_id,
        |ctx: &mut Context<'_>, p: JoinEnds| set_join(ctx, p.walls, p.end, JoinStyle::Auto),
    ))?;
    registry.register(CommandSpec::new(
        OBJECT_DELETE,
        OBJECT_DELETE_LABEL.message_id,
        OBJECT_DELETE_DESCRIPTION.message_id,
        delete_selection,
    ))
}
