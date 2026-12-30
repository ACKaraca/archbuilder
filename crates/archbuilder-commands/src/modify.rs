//! The modify commands: `archbuilder.modify.move`, `copy`, `rotate` and `mirror`, each one
//! transaction and so one undo step, on the objects named or else on the selection.
//!
//! What moves: walls (their baselines), floors (their sketched points and holes), rooms (their
//! points), stairs (their start and direction; a mirrored stair turns the other way) and, with
//! their host wall, doors and windows. Storeys and levels are not movable and are skipped in a selection;
//! a command that names only them is refused (`ab.cmd.not_movable`).
//!
//! - A wall keeps its identifier; its joins are derived, so they re-derive from the new baselines
//!   (the walls that met it stay where they are and no longer meet it). A door or window follows
//!   its host: the distance along the baseline does not change, so it keeps its place in the wall.
//! - A reflection reverses handedness. A mirrored wall is stored with its baseline reversed (and
//!   its two join styles swapped), so its exterior face stays the exterior face; its doors and
//!   windows keep their facing, take the distance from the other end and swap hand.
//! - A floor follows the walls its edges are associated with. When a floor moves, an edge stays
//!   associated only if its wall moves with it (or, in a copy, is copied with it, the edge then
//!   following the new wall); every other edge is dissociated and stays where the motion puts
//!   it. The result reports how many edges were dissociated. Refusing instead would make moving
//!   a slab on its own impossible.
//! - A door or window moved alone slides along its host wall: the displacement is projected onto
//!   the baseline, and the move is refused when the opening would leave the clear span or meet
//!   another opening. Rotating or mirroring an insert alone is refused (`ab.cmd.insert_alone`):
//!   it is turned by turning its wall.
//! - A copy creates new walls, floors and inserts with new identifiers and the next free names;
//!   copying a wall copies its doors and windows. Copied inserts of a wall that is not copied
//!   (an insert alone) go to the same wall at the projected distance.
//!
//! - Paste (`archbuilder.clipboard.paste`, `archbuilder.clipboard.paste_to_storey`) is a copy of the
//!   named objects (the host's clipboard) by the displacement from the clipboard's base point to the
//!   insertion point, or, with `storey`, into another storey at the same plan position. Elevations
//!   belong to the storey, so they follow it. A door or window alone cannot go to another storey
//!   (`ab.cmd.not_movable`).
//!
//! The prompt machine ([`ModifyPrompts`]) asks for the base point and the second point (move and
//! copy; the keyword `displacement` takes the displacement alone), the base point and the angle
//! (rotate, with the keyword `reference`), the two points of the mirror line and whether to erase
//! the originals (mirror). Objects are not asked for here: the host gathers them first and
//! passes them as the preset `objects`, else the selection is used.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use arc_base::{Error, ObjectId, Result};
use arc_command::prompt::{
    Accept, KeywordOption, Point, PointDims, Prompt, PromptInput, PromptMachine, PromptState, Step,
};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use arc_doc::{FieldPath, Snapshot, Value};
use archbuilder_model::floor::{Association, Boundary, Floor, Vertex};
use archbuilder_model::insert::{self, Insert, Kind};
use archbuilder_model::spatial;
use archbuilder_model::stair::Stair;
use archbuilder_model::transform::Xform;
use archbuilder_model::types::{self, DOOR, FLOOR, WALL, WINDOW};
use archbuilder_model::wall::Wall;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

use crate::error::codes;
use crate::meet::{Gesture, Plan, Request};
use crate::structure::{create, language};

/// The identifier of the move command.
pub const MODIFY_MOVE: &str = "archbuilder.modify.move";
/// The identifier of the copy command.
pub const MODIFY_COPY: &str = "archbuilder.modify.copy";
/// The identifier of the rotate command.
pub const MODIFY_ROTATE: &str = "archbuilder.modify.rotate";
/// The identifier of the mirror command.
pub const MODIFY_MIRROR: &str = "archbuilder.modify.mirror";

/// The identifier of the paste command: a copy of the clipboard objects by a displacement.
pub const CLIPBOARD_PASTE: &str = "archbuilder.clipboard.paste";
/// The identifier of the command that pastes the clipboard objects into another storey at the
/// same plan position.
pub const CLIPBOARD_PASTE_TO_STOREY: &str = "archbuilder.clipboard.paste_to_storey";

/// The most objects one modify command takes.
pub const MAX_OBJECTS: usize = 5_000;

/// Parameters of `archbuilder.modify.move` and `archbuilder.modify.copy`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Displace {
    /// The objects; else the selection.
    #[serde(default)]
    pub objects: Option<Vec<IdParam>>,
    /// The displacement `[dx, dy]` in meters.
    pub displacement: [f64; 2],
    /// A prompt aid: the base point the copy prompts measure from. The command ignores it.
    #[serde(default)]
    pub base: Option<[f64; 2]>,
    /// A move only: the walls that meet the moved walls stay as they are and the corners open;
    /// when absent or false they follow along their own lines.
    #[serde(default)]
    pub leave_neighbors: Option<bool>,
    /// A move only: how far the objects go up, in meters. Levels, floors, ceilings, roofs, walls,
    /// columns, beams, components, and doors, windows and openings (their sill) can.
    #[serde(default)]
    pub up: Option<f64>,
}

/// Parameters of `archbuilder.clipboard.paste` and `archbuilder.clipboard.paste_to_storey`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Paste {
    /// The objects to paste; else the selection.
    #[serde(default)]
    pub objects: Option<Vec<IdParam>>,
    /// The displacement `[dx, dy]` in meters; `[0, 0]` (paste in place) when absent.
    #[serde(default)]
    pub displacement: Option<[f64; 2]>,
    /// A prompt aid: the base point of the clipboard. The command ignores it.
    #[serde(default)]
    pub base: Option<[f64; 2]>,
    /// The storey to paste into, at the same plan position; required by `paste_to_storey`.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// Clipboard content made by [`crate::clip::capture`]: when given, new objects are created from
    /// it (in `storey`, which is then required) and `objects` is not read.
    #[serde(default)]
    pub content: Option<Json>,
}

/// Parameters of `archbuilder.modify.rotate`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Rotate {
    /// The objects; else the selection.
    #[serde(default)]
    pub objects: Option<Vec<IdParam>>,
    /// The center `[x, y]` in meters.
    pub base: [f64; 2],
    /// The counterclockwise angle: a JSON number is radians, a text with a unit (`"90 deg"`) says
    /// its own, and a text that is a bare number (`"90"`) is degrees.
    pub angle: QuantityParam,
    /// The walls that meet the turned walls stay as they are and the corners open; when absent or
    /// false they follow along their own lines.
    #[serde(default)]
    pub leave_neighbors: Option<bool>,
}

/// Parameters of `archbuilder.modify.mirror`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Mirror {
    /// The objects; else the selection.
    #[serde(default)]
    pub objects: Option<Vec<IdParam>>,
    /// The two points `[x, y]` of the mirror line, in meters.
    pub axis: [[f64; 2]; 2],
    /// Whether the originals stay (a mirrored copy); true when absent.
    #[serde(default)]
    pub keep: Option<bool>,
    /// Without the originals: the walls that meet the mirrored walls stay as they are and the
    /// corners open; when absent or false they follow along their own lines.
    #[serde(default)]
    pub leave_neighbors: Option<bool>,
}

/// What a modify command returns.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct Modified {
    /// The walls, floors and doors and windows the command worked on, hosted inserts included.
    pub objects: usize,
    /// The new objects of a copy, in creation order; the selection after the command.
    pub created: Vec<IdParam>,
    /// The floor edges that lost their wall association.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dissociated_edges: Option<usize>,
    /// The wall ends of walls outside the selection that followed along their own line to keep a
    /// corner, and the ends of moved walls that slid along a wall they stood on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reconnected: Option<usize>,
    /// The walls whose corner with a moved wall is now open.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unjoined: Vec<String>,
    /// The displacement `[dx, dy]` really made, when the move of one wall that has neighbors was
    /// locked to the normal of the wall.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locked: Option<[f64; 2]>,
    /// Doors and windows that now open into another wall, as `[door or window, wall]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub meets: Vec<[String; 2]>,
    /// The grid edits and panel overrides of curtain walls that a split or merge could not
    /// carry to a resulting wall without guessing, as `[wall, what]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unkept: Vec<[String; 2]>,
}

/// The movable objects a command works on.
#[derive(Debug, Default)]
pub(crate) struct Set {
    /// The design option whose elements they are, and the one their copies go to.
    pub(crate) option: Option<(ObjectId, ObjectId)>,
    /// The walls.
    pub(crate) walls: Vec<ObjectId>,
    /// The floors.
    pub(crate) floors: Vec<ObjectId>,
    /// The rooms (their placement points move).
    pub(crate) rooms: Vec<ObjectId>,
    /// The stairs (their start and direction move).
    pub(crate) stairs: Vec<ObjectId>,
    /// The ramps (their foot and direction move).
    pub(crate) ramps: Vec<ObjectId>,
    /// The railings by path (the points move); a hosted railing goes with its host.
    pub(crate) railings: Vec<ObjectId>,
    /// The roofs (their sketched footprint points move).
    pub(crate) roofs: Vec<ObjectId>,
    /// The doors, windows and wall openings whose wall is not in the set.
    pub(crate) inserts: Vec<ObjectId>,
    /// The ceilings (their boundary, slope arrow and grid origin move).
    pub(crate) ceilings: Vec<ObjectId>,
    /// The shafts (their footprint moves).
    pub(crate) shafts: Vec<ObjectId>,
    /// The vertical openings, and those of the floors, roofs and ceilings in the set.
    pub(crate) cuts: Vec<ObjectId>,
    /// The grids and reference planes.
    pub(crate) datums: Vec<ObjectId>,
    /// The roofs by extrusion (their plane moves).
    pub(crate) extruded: Vec<ObjectId>,
    /// The ducts, pipes, trays and conduits (their points move).
    pub(crate) runs: Vec<ObjectId>,
    /// The room separation lines and areas (their points move).
    pub(crate) marks: Vec<ObjectId>,
    /// The terrains, pads and property lines (their points move).
    pub(crate) site: Vec<ObjectId>,
    /// The elevators (their middle and direction move).
    pub(crate) elevators: Vec<ObjectId>,
    /// The dormers, and those of the roofs in the set (their middle and direction move).
    pub(crate) dormers: Vec<ObjectId>,
    /// The family components (their insertion point and heading move).
    pub(crate) components: Vec<ObjectId>,
    /// The foreign elements (their mesh moves; they cannot be mirrored).
    pub(crate) foreign: Vec<ObjectId>,
    /// The columns and beams (their plan points move).
    pub(crate) structural: Vec<ObjectId>,
    /// The group instances, each moved as one thing.
    pub(crate) groups: Vec<ObjectId>,
}

impl Set {
    /// The elements a dimension can measure from.
    fn measured(&self) -> Vec<ObjectId> {
        [&self.walls, &self.inserts, &self.datums]
            .into_iter()
            .flatten()
            .copied()
            .collect()
    }

    pub(crate) fn len(&self) -> usize {
        self.walls.len()
            + self.floors.len()
            + self.rooms.len()
            + self.stairs.len()
            + self.ramps.len()
            + self.railings.len()
            + self.roofs.len()
            + self.inserts.len()
            + self.ceilings.len()
            + self.shafts.len()
            + self.cuts.len()
            + self.datums.len()
            + self.extruded.len()
            + self.marks.len()
            + self.site.len()
            + self.elevators.len()
            + self.dormers.len()
            + self.components.len()
            + self.foreign.len()
            + self.structural.len()
            + self.runs.len()
            + self.groups.len()
    }
}

pub(crate) fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

/// Whether the move, copy, rotate and mirror commands take an element of `kind`: naming any other
/// refuses the whole command.
#[must_use]
pub fn takes(kind: &str) -> bool {
    matches!(
        kind,
        WALL | FLOOR
            | DOOR
            | WINDOW
            | types::ROOM
            | types::STAIR
            | types::RAMP
            | types::RAILING
            | types::ROOF
            | types::CEILING
            | types::SHAFT
            | types::VERTICAL_OPENING
            | types::GRID
            | types::REFERENCE_PLANE
            | types::ROOF_EXTRUSION
            | types::SEPARATION
            | types::AREA
            | types::MASS
            | types::TERRAIN
            | types::PAD
            | types::PROPERTY_LINE
            | types::SITE_REGION
            | types::LINK
            | types::UNDERLAY
            | types::ELEVATOR
            | types::RUN
            | types::DORMER
            | types::COMPONENT
            | types::FOREIGN_ELEMENT
            | types::WALL_OPENING
            | types::FAMILY_INSERT
            | types::GROUP_INSTANCE
    ) || archbuilder_model::structural::KINDS.contains(&kind)
}

/// The fields that hold how high an element of `kind` stands; none when it cannot be raised.
#[must_use]
pub fn heights(kind: &str) -> &'static [&'static str] {
    match kind {
        types::LEVEL => &["elevation"],
        FLOOR => &["top_offset"],
        types::CEILING => &["height_offset"],
        types::ROOF => &["base_offset"],
        // A top that is tied to a level goes along.
        WALL | types::COLUMN => &["base_offset", "top_offset"],
        types::BEAM => &["start_z", "end_z"],
        types::COMPONENT | types::FAMILY_INSERT => &["offset"],
        DOOR | WINDOW | types::WALL_OPENING => &["sill"],
        _ => &[],
    }
}

/// Raises the named objects, or else the selection, by `up`; gives their number.
fn raise(ctx: &mut Context<'_>, objects: Option<&[IdParam]>, up: f64) -> Result<usize> {
    if !up.is_finite() {
        return Err(invalid());
    }
    let ids: Vec<ObjectId> = match objects {
        Some(ids) => ids.iter().map(|IdParam(id)| *id).collect(),
        None => ctx.selection().to_vec(),
    };
    if ids.is_empty() {
        return Err(Error::new(codes::NOTHING_SELECTED));
    }
    if ids.len() > MAX_OBJECTS {
        return Err(invalid());
    }
    for id in &ids {
        let object = spatial::get(ctx.snapshot(), *id);
        let kind = spatial::type_of(ctx.snapshot(), *id).unwrap_or_default();
        let fields = heights(&kind);
        let tied = object.is_some_and(|o| match kind.as_str() {
            WALL => matches!(o.values.get(types::wall::TOP_LEVEL), Some(Some(_))),
            types::COLUMN => matches!(o.values.get(types::column::TOP_LEVEL), Some(Some(_))),
            _ => true,
        });
        if fields.is_empty() {
            return Err(Error::new(codes::NOT_MOVABLE));
        }
        let taken = if tied { fields } else { &fields[..1] };
        // The leading end first, so that nothing gets shorter than it may be.
        let order: Vec<&&str> = if up > 0.0 {
            taken.iter().rev().collect()
        } else {
            taken.iter().collect()
        };
        for field in order {
            crate::structure::set_property(
                ctx,
                crate::structure::SetProperty {
                    objects: vec![IdParam(*id)],
                    field: (*field).to_owned(),
                    value: Json::Null,
                    change: Some(up),
                },
            )?;
        }
    }
    Ok(ids.len())
}

/// The objects a command works on: `given`, else the selection; each once, sorted into kinds.
#[allow(
    clippy::too_many_lines,
    reason = "one step per kind of element that goes along"
)]
pub(crate) fn gather(ctx: &Context<'_>, given: Option<Vec<IdParam>>) -> Result<Set> {
    let explicit = given.is_some();
    let ids: Vec<ObjectId> = match given {
        Some(list) if list.len() > MAX_OBJECTS => return Err(invalid()),
        Some(list) => list.into_iter().map(|IdParam(id)| id).collect(),
        None => ctx
            .selection()
            .iter()
            .take(MAX_OBJECTS + 1)
            .copied()
            .collect(),
    };
    if ids.len() > MAX_OBJECTS {
        return Err(invalid());
    }
    let snapshot = ctx.snapshot();
    crate::annotation::reject_mixed(snapshot, &ids)?;
    let mut set = Set::default();
    let mut skipped = false;
    let mut seen = BTreeSet::new();
    let mut inserts = Vec::new();
    // An instance of a group of which every element is named is taken as one thing.
    for (instance, elements) in
        archbuilder_model::group::whole_instances(snapshot, &ids.iter().copied().collect())
    {
        seen.insert(instance);
        seen.extend(elements);
        set.groups.push(instance);
    }
    for id in ids {
        if !seen.insert(id) {
            continue;
        }
        match spatial::type_of(snapshot, id).as_deref() {
            Some(WALL) => set.walls.push(id),
            Some(FLOOR) => set.floors.push(id),
            Some(types::ROOM) => set.rooms.push(id),
            Some(types::STAIR) => set.stairs.push(id),
            Some(types::RAMP) => set.ramps.push(id),
            Some(types::RAILING) => {
                // A hosted railing follows its host and is not moved by itself.
                let hosted = spatial::get(snapshot, id).is_some_and(|o| {
                    archbuilder_model::railing::Railing::from_values(&o.values)
                        .is_none_or(|r| r.host.is_some())
                });
                if !hosted {
                    set.railings.push(id);
                }
            }
            Some(types::ROOF) => set.roofs.push(id),
            Some(types::CEILING) => set.ceilings.push(id),
            Some(types::SHAFT) => set.shafts.push(id),
            Some(types::VERTICAL_OPENING) => set.cuts.push(id),
            Some(types::GRID | types::REFERENCE_PLANE) => set.datums.push(id),
            Some(types::ROOF_EXTRUSION) => set.extruded.push(id),
            Some(types::SEPARATION | types::AREA | types::MASS) => set.marks.push(id),
            Some(
                types::TERRAIN
                | types::PAD
                | types::PROPERTY_LINE
                | types::SITE_REGION
                | types::LINK
                | types::UNDERLAY,
            ) => {
                set.site.push(id);
            }
            Some(types::GROUP_INSTANCE) => set.groups.push(id),
            Some(types::ELEVATOR) => set.elevators.push(id),
            Some(types::RUN) => set.runs.push(id),
            Some(types::DORMER) => set.dormers.push(id),
            Some(types::COMPONENT) => set.components.push(id),
            Some(types::FOREIGN_ELEMENT) => set.foreign.push(id),
            Some(k) if archbuilder_model::structural::KINDS.contains(&k) => {
                set.structural.push(id);
            }
            Some(DOOR | WINDOW | types::WALL_OPENING | types::FAMILY_INSERT) => inserts.push(id),
            // Storeys and levels are skipped in a selection; naming one is an error.
            Some(_) if !explicit => skipped = true,
            _ => return Err(Error::new(codes::NOT_MOVABLE)),
        }
    }
    for id in inserts {
        let host = spatial::get(snapshot, id).and_then(|o| o.header.owner);
        if !host.is_some_and(|w| set.walls.contains(&w)) {
            set.inserts.push(id);
        }
    }
    // The vertical openings of a floor, roof or ceiling go where it goes.
    for host in set.floors.iter().chain(&set.roofs).chain(&set.ceilings) {
        for cut in spatial::children(snapshot, types::VERTICAL_OPENING, *host) {
            if !set.cuts.contains(&cut.id) {
                set.cuts.push(cut.id);
            }
        }
    }
    // The dormers of a roof go where it goes.
    for roof in &set.roofs {
        for dormer in spatial::children(snapshot, types::DORMER, *roof) {
            if !set.dormers.contains(&dormer.id) {
                set.dormers.push(dormer.id);
            }
        }
    }
    if set.len() == 0 {
        return Err(Error::new(if skipped {
            codes::NOT_MOVABLE
        } else {
            codes::NOTHING_SELECTED
        }));
    }
    Ok(set)
}

/// The motion of a translation, for an insert alone: the displacement projected onto its wall.
fn slide(snapshot: &Snapshot, id: ObjectId, xf: &Xform) -> Result<(Insert, f64)> {
    let object = spatial::get(snapshot, id).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let item = Insert::of(snapshot, &object).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let Xform::Translate(d) = *xf else {
        return Err(Error::new(codes::INSERT_ALONE));
    };
    let wall = object
        .header
        .owner
        .and_then(|w| spatial::get(snapshot, w))
        .and_then(|w| Wall::from_values(&w.values))
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let length = wall.length();
    let along = if length > 0.0 {
        ((wall.end[0] - wall.start[0]) * d[0] + (wall.end[1] - wall.start[1]) * d[1]) / length
    } else {
        0.0
    };
    Ok((item, item.distance + along))
}

/// The vertices of `floor` under `xf`. The authored points are replaced by the boundary as
/// derived (`boundary`), so a vertex of an edge that follows a wall keeps where it is. An edge
/// stays associated only to the wall `keep` returns for its wall; the others are dissociated.
/// Returns the vertices and the number of edges dissociated.
pub(crate) fn floor_vertices(
    floor: &Floor,
    boundary: Option<&Boundary>,
    xf: &Xform,
    keep: &dyn Fn(ObjectId) -> Option<ObjectId>,
) -> (Vec<Vertex>, usize) {
    let mut lost = 0;
    let mut out = Vec::with_capacity(floor.vertices.len());
    let (mut current, mut k) = (0_u32, 0_usize);
    for v in &floor.vertices {
        if v.loop_index != current {
            current = v.loop_index;
            k = 0;
        }
        let at = boundary
            .and_then(|b| b.loops.get(v.loop_index as usize))
            .and_then(|l| l.get(k))
            .copied()
            .unwrap_or(v.point);
        k += 1;
        let edge = v.edge.and_then(|a| {
            let kept = keep(a.wall);
            if kept.is_none() {
                lost += 1;
            }
            kept.map(|wall| Association { wall, ..a })
        });
        out.push(Vertex {
            loop_index: v.loop_index,
            point: xf.point(at),
            edge,
            // A reflection turns an arc the other way round.
            bulge: if xf.reflects() { -v.bulge } else { v.bulge },
        });
    }
    (out, lost)
}

/// The wall `wall` under `xf`: its baseline moved, reversed under a reflection (the join styles
/// swap with the ends).
pub(crate) fn moved_wall(wall: &Wall, xf: &Xform) -> Wall {
    let (a, b) = (xf.point(wall.start), xf.point(wall.end));
    if xf.reflects() {
        Wall {
            start: b,
            end: a,
            start_join: wall.end_join,
            end_join: wall.start_join,
            ..*wall
        }
    } else {
        Wall {
            start: a,
            end: b,
            ..*wall
        }
    }
}

/// The distance and hand of an insert of a wall under `xf`.
fn moved_insert(item: &Insert, length: f64, xf: &Xform) -> (f64, u32) {
    if xf.reflects() {
        (
            (length - item.distance).max(0.0),
            item.hand.flipped().code(),
        )
    } else {
        (item.distance, item.hand.code())
    }
}

pub(crate) fn set_length(
    ctx: &mut Context<'_>,
    id: ObjectId,
    field: &str,
    value: f64,
) -> Result<()> {
    ctx.txn()?
        .modify(id, FieldPath::new(field), Some(types::length(value)))
}

/// The distance along the baseline of `wall` from `old.start` to `new.start`, for a start that
/// moved along the line.
pub(crate) fn start_shift(old: &Wall, new: &Wall) -> f64 {
    let length = old.length();
    if length <= 0.0 {
        return 0.0;
    }
    ((new.start[0] - old.start[0]) * (old.end[0] - old.start[0])
        + (new.start[1] - old.start[1]) * (old.end[1] - old.start[1]))
        / length
}

/// The walls a move, rotate or mirror of `objects` would change, as they would stand: the moved
/// walls and the neighbors that follow. Empty when the motion is impossible or `objects` hold no
/// wall. [`crate::meet::plan`] gives the same with the corners and the reason.
#[must_use]
pub fn preview(snapshot: &Snapshot, objects: &[ObjectId], xf: &Xform) -> Vec<Wall> {
    let request = Request {
        held: objects,
        gesture: Gesture::Move(*xf),
        toggled: false,
    };
    crate::meet::plan(snapshot, &request)
        .map(|plan| plan.changes.into_iter().map(|c| c.new).collect())
        .unwrap_or_default()
}

/// The walls moving one end of wall `id` to `to` would leave: the wall and the walls that
/// follow. Empty when the wall is unknown or the result is impossible. [`crate::meet::plan`] gives
/// the same with the corners and the reason.
#[must_use]
pub fn preview_end(snapshot: &Snapshot, id: ObjectId, end: usize, to: [f64; 2]) -> Vec<Wall> {
    let request = Request {
        held: &[id],
        gesture: Gesture::End { end, to },
        toggled: false,
    };
    crate::meet::plan(snapshot, &request)
        .map(|plan| plan.changes.into_iter().map(|c| c.new).collect())
        .unwrap_or_default()
}

/// Runs the gesture `gesture` on the held walls (the first is the one the gesture names) as
/// [`crate::meet::plan`] has it and writes the result; the rules run on the transaction.
pub(crate) fn run_gesture(
    ctx: &mut Context<'_>,
    held: &[ObjectId],
    gesture: Gesture,
    toggled: bool,
) -> Result<Modified> {
    let snapshot = ctx.snapshot().clone();
    let request = Request {
        held,
        gesture,
        toggled,
    };
    let plan = crate::meet::plan_with(&snapshot, &request, false, false)?;
    crate::meet::write(ctx.txn()?, &plan.changes)?;
    // A door that now opens into the wall is said, not refused, as a trim says it.
    let meets = ensure_valid_lenient(ctx)?;
    Ok(Modified {
        objects: plan.changes.len().max(1),
        meets,
        ..Modified::of_plan(&snapshot, &plan)
    })
}

impl Modified {
    /// What a plan says of the walls: the corners kept, and the walls whose corner opened.
    fn of_plan(snapshot: &Snapshot, plan: &Plan) -> Self {
        let held: BTreeSet<ObjectId> = plan
            .changes
            .iter()
            .filter(|c| c.held)
            .map(|c| c.wall)
            .collect();
        let mut unjoined = Vec::new();
        for corner in plan.corners.iter().filter(|c| c.opens) {
            for id in corner.walls.iter().filter(|id| !held.contains(id)) {
                let name = spatial::get(snapshot, *id)
                    .and_then(|o| types::text(&o.values, 0).map(str::to_owned))
                    .unwrap_or_default();
                if !unjoined.contains(&name) {
                    unjoined.push(name);
                }
            }
        }
        Self {
            reconnected: Some(plan.kept).filter(|n| *n > 0),
            unjoined,
            locked: plan.offset.filter(|_| plan.locked),
            ..Self::default()
        }
    }
}

/// The doors and windows of `wall` with their distance after the wall's start moved by `shift`
/// along its line (and the extra change a reflection makes), keeping them where they are.
pub(crate) fn shifted_inserts(
    snapshot: &Snapshot,
    id: ObjectId,
    wall: &Wall,
    shift: f64,
    reflect: Option<&Xform>,
) -> Result<Vec<(ObjectId, f64, u32)>> {
    let mut out = Vec::new();
    for (object, item) in insert::hosted(snapshot, id) {
        let (distance, hand) = match reflect {
            Some(xf) => moved_insert(&item, wall.length(), xf),
            None => (item.distance, item.hand.code()),
        };
        let distance = distance - shift;
        if distance < 0.0 {
            let host = spatial::get(snapshot, id)
                .and_then(|o| types::text(&o.values, 0).map(str::to_owned))
                .unwrap_or_default();
            return Err(Error::new(archbuilder_model::error::codes::INSERT_OUTSIDE)
                .with_arg(
                    "name",
                    types::text(&object.values, 0)
                        .unwrap_or_default()
                        .to_owned(),
                )
                .with_arg("wall", host)
                .with_arg("from", 0.0)
                .with_arg("to", archbuilder_model::insert::rounded(wall.length(), 2)));
        }
        out.push((
            object.id,
            Insert::stored_distance(snapshot, &object, distance),
            hand,
        ));
    }
    Ok(out)
}

/// Runs the model's rules on the open transaction; what is only a warning (a door or window that
/// now opens into another wall) is returned as `[name, other]` pairs instead of refusing.
pub(crate) fn ensure_valid_lenient(ctx: &mut Context<'_>) -> Result<Vec<[String; 2]>> {
    crate::room::keep(ctx)?;
    crate::followers::follow(ctx)?;
    crate::typical::follow(ctx)?;
    crate::annotation::refresh_anchors(ctx)?;
    rules_of(ctx.txn()?)
}

/// The rules of [`ensure_valid_lenient`] on a transaction: the command's own, and the one a plan
/// is checked on before it is shown ([`crate::meet::plan`]).
pub(crate) fn rules_of(txn: &arc_doc::Txn) -> Result<Vec<[String; 2]>> {
    if let Some(error) =
        archbuilder_model::validate::pin_refusal(txn.base(), txn.snapshot(), txn.touched())
    {
        return Err(error);
    }
    crate::element_type::refuse_thin_walls(txn)?;
    let mut meets = Vec::new();
    for error in
        archbuilder_model::validate::check_from(Some(txn.base()), txn.snapshot(), txn.touched())
    {
        if !archbuilder_model::validate::is_warning(&error)
            || crate::structure::refuses_always(txn, &error)
        {
            return Err(error);
        }
        // A warning this command did not cause is the register's, not this command's.
        if !crate::structure::caused(txn, &error) {
            continue;
        }
        let arg = |k: &str| {
            error
                .arguments()
                .get(k)
                .map(|v| match v {
                    arc_base::error::Value::Text(t) => t.clone(),
                    other => format!("{other:?}"),
                })
                .unwrap_or_default()
        };
        meets.push([arg("name"), arg("other")]);
    }
    Ok(meets)
}

/// Writes the fields of the stairs `stairs` that `xf` changes: the start, the direction and, under
/// a reflection, the turn and the railing sides.
fn move_stairs(
    ctx: &mut Context<'_>,
    snapshot: &Snapshot,
    stairs: &[ObjectId],
    xf: &Xform,
) -> Result<()> {
    for id in stairs {
        let object = spatial::get(snapshot, *id).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let name = types::text(&object.values, 0)
            .unwrap_or_default()
            .to_owned();
        let values = Stair::moved_values(&object.values, &name, xf, false)
            .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let txn = ctx.txn()?;
        for (k, value) in values.into_iter().enumerate().skip(1) {
            if let Some(decl) = snapshot
                .registry()
                .get(types::STAIR)
                .and_then(|d| d.schema.fields.get(k))
                && object.values.get(k) != Some(&value)
            {
                txn.modify(*id, FieldPath::new(decl.name.as_str()), value)?;
            }
        }
    }
    Ok(())
}

/// Applies `xf` to the objects of `set` in place.
#[allow(
    clippy::too_many_lines,
    reason = "one block for each kind of element moved"
)]
pub(crate) fn transform_in_place(
    ctx: &mut Context<'_>,
    set: &Set,
    xf: &Xform,
    leave: bool,
) -> Result<Modified> {
    // The transaction's view: a command may move walls after it changed others.
    let snapshot = ctx.txn()?.snapshot().clone();
    let walls: BTreeSet<ObjectId> = set.walls.iter().copied().collect();
    let mut count = set.len();
    // Everything is read before the first write. The walls go as the plan has them; its rules
    // run at the end, on everything this command moves.
    let request = Request {
        held: &set.walls,
        gesture: Gesture::Move(*xf),
        toggled: leave,
    };
    let joined = crate::meet::plan_with(&snapshot, &request, false, set.len() > set.walls.len())?;
    // One wall with neighbors moves along its normal only; nothing else is in the set then.
    let xf = &joined.offset.map_or(*xf, Xform::Translate);
    for id in &set.walls {
        count += insert::hosted(&snapshot, *id).len();
    }
    let mut floor_changes = Vec::new();
    let mut dissociated = 0;
    for id in &set.floors {
        let object =
            spatial::get(&snapshot, *id).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let floor =
            Floor::from_values(&object.values).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let boundary = floor.boundary_in(&snapshot);
        let (vertices, lost) = floor_vertices(&floor, boundary.as_ref(), xf, &|w| {
            walls.contains(&w).then_some(w)
        });
        dissociated += lost;
        let mut moved = object.values.clone();
        archbuilder_model::floor::moved_slope(&mut moved, xf);
        floor_changes.push((*id, vertices, moved, object.values.clone()));
    }
    let mut slides = Vec::new();
    for id in &set.inserts {
        let (item, distance) = slide(&snapshot, *id, xf)?;
        let object =
            spatial::get(&snapshot, *id).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        slides.push((*id, Insert::stored_distance(&snapshot, &object, distance)));
        let _ = item;
    }
    crate::meet::write(ctx.txn()?, &joined.changes)?;
    for (id, vertices, moved, old) in floor_changes {
        crate::floor::set_vertices(ctx, id, &vertices)?;
        let txn = ctx.txn()?;
        for (field, at) in [
            ("slope_x", types::floor::SLOPE_X),
            ("slope_y", types::floor::SLOPE_Y),
            ("slope_direction", types::floor::SLOPE_DIRECTION),
        ] {
            if moved.get(at) != old.get(at) {
                txn.modify(id, FieldPath::new(field), moved.get(at).cloned().flatten())?;
            }
        }
    }
    for (id, distance) in slides {
        set_length(ctx, id, "distance", distance)?;
    }
    for id in &set.rooms {
        let room = spatial::get(&snapshot, *id)
            .and_then(|o| archbuilder_model::room::Room::from_values(&o.values))
            .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let at = xf.point(room.point);
        set_length(ctx, *id, "x", at[0])?;
        set_length(ctx, *id, "y", at[1])?;
        // A label that was put somewhere goes with its room.
        if let Some(label) = room.label {
            let label = xf.point(label);
            set_length(ctx, *id, "label_x", label[0])?;
            set_length(ctx, *id, "label_y", label[1])?;
        }
    }
    move_stairs(ctx, &snapshot, &set.stairs, xf)?;
    crate::run::move_runs(ctx, &snapshot, &set.runs, xf)?;
    crate::roof_parts::move_parts(ctx, &snapshot, &set.elevators, &set.dormers, xf)?;
    crate::spaces::move_marks(ctx, &snapshot, &set.marks, xf)?;
    crate::site::move_site(ctx, &snapshot, &set.site, xf)?;
    crate::family_project::move_components(ctx, &snapshot, &set.components, xf)?;
    crate::foreign::move_foreign(ctx, &snapshot, &set.foreign, xf)?;
    crate::structural::move_elements(ctx, &snapshot, &set.structural, xf)?;
    crate::circulation::move_circulation(ctx, &snapshot, &set.ramps, &set.railings, xf)?;
    dissociated += crate::roof::move_roofs(ctx, &snapshot, &set.roofs, xf, &walls)?;
    dissociated += crate::ceiling::move_ceilings(ctx, &snapshot, &set.ceilings, xf, &walls)?;
    crate::opening::move_cuts(
        ctx,
        &snapshot,
        &set.shafts,
        archbuilder_model::floor::SHAFT_SLOTS,
        xf,
    )?;
    crate::opening::move_cuts(
        ctx,
        &snapshot,
        &set.cuts,
        archbuilder_model::floor::VERTICAL_SLOTS,
        xf,
    )?;
    crate::datum::move_datums(ctx, &snapshot, &set.datums, xf)?;
    crate::roof_extrusion::move_roofs(ctx, &snapshot, &set.extruded, xf)?;
    crate::group::move_instances(ctx, &set.groups, xf)?;
    let meets = ensure_valid_lenient(ctx)?;
    Ok(Modified {
        objects: count,
        dissociated_edges: Some(dissociated).filter(|n| *n > 0),
        meets,
        ..Modified::of_plan(&snapshot, &joined)
    })
}

/// Moves the walls `walls` by `d` and keeps their joins as a move does: neighbors whose ends met
/// them stretch along their own lines to the moved walls, and the moved walls' ends go to the same
/// corner points.
///
/// # Errors
/// The errors of a move.
pub(crate) fn translate_walls(
    ctx: &mut Context<'_>,
    walls: &[ObjectId],
    d: [f64; 2],
) -> Result<Modified> {
    let set = Set {
        walls: walls.to_vec(),
        ..Set::default()
    };
    transform_in_place(ctx, &set, &Xform::Translate(d), false)
}

/// The storey an object belongs to.
fn storey_of_source(object: &arc_doc::Object) -> Option<ObjectId> {
    object.header.owner
}

/// The field values of the copy of the wall `object` under `xf`, named `name`. When the copy goes
/// to another storey (`elsewhere`) a top constrained to a level keeps its height and becomes
/// unconnected: the level may be the new storey's own.
fn copied_wall_values(
    snapshot: &Snapshot,
    object: &arc_doc::Object,
    wall: &Wall,
    xf: &Xform,
    name: String,
    elsewhere: bool,
) -> Vec<Option<Value>> {
    let moved = moved_wall(wall, xf);
    let mut values = object.values.clone();
    let mut put = |at: usize, value: Value| {
        if let Some(slot) = values.get_mut(at) {
            *slot = Some(value);
        }
    };
    put(types::wall::NAME, Value::String(name));
    if elsewhere {
        let height = Wall::of(snapshot, object).map_or(wall.height, |w| w.height);
        put(types::wall::HEIGHT, types::length(height));
    }
    for (at, v) in [
        (types::wall::START_X, moved.start[0]),
        (types::wall::START_Y, moved.start[1]),
        (types::wall::END_X, moved.end[0]),
        (types::wall::END_Y, moved.end[1]),
    ] {
        put(at, types::length(v));
    }
    put(
        types::wall::START_JOIN,
        Value::Enum(moved.start_join.code()),
    );
    put(types::wall::END_JOIN, Value::Enum(moved.end_join.code()));
    if elsewhere && let Some(slot) = values.get_mut(types::wall::TOP_LEVEL) {
        *slot = None;
    }
    values
}

/// Creates copies of the objects of `set` under `xf`, and selects them after the command.
#[allow(
    clippy::too_many_lines,
    reason = "one block per kind of element copied"
)]
pub(crate) fn copy_set(
    ctx: &mut Context<'_>,
    set: &Set,
    xf: &Xform,
    target: Option<ObjectId>,
) -> Result<Modified> {
    let snapshot = ctx.snapshot().clone();
    // A door or window alone has no wall in another storey.
    if target.is_some() && !set.inserts.is_empty() {
        return Err(Error::new(codes::NOT_MOVABLE));
    }
    let tongue = language(ctx);
    let mut created: Vec<ObjectId> = Vec::new();
    let mut map: BTreeMap<ObjectId, ObjectId> = BTreeMap::new();
    let mut count = set.len();
    for id in &set.walls {
        let object =
            spatial::get(&snapshot, *id).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let wall =
            Wall::from_values(&object.values).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let storey = target.or(object.header.owner);
        let name = match storey {
            Some(s) => {
                let seen = ctx.txn()?.snapshot().clone();
                crate::wall::next_wall_name(&seen, s, &tongue)
            }
            None => return Err(Error::new(codes::KIND_MISMATCH)),
        };
        let elsewhere = target.is_some_and(|t| Some(t) != storey_of_source(&object));
        let values = copied_wall_values(&snapshot, &object, &wall, xf, name, elsewhere);
        let new = create(ctx, WALL, storey, values)?;
        map.insert(*id, new);
        created.push(new);
        // Copying a wall copies its doors and windows.
        for (host, item) in insert::hosted(&snapshot, *id) {
            let (distance, hand) = moved_insert(&item, wall.length(), xf);
            count += 1;
            created.push(copy_insert(ctx, &host, new, distance, Some(hand), &tongue)?);
        }
    }
    for id in &set.inserts {
        let (item, distance) = slide(&snapshot, *id, xf)?;
        let object =
            spatial::get(&snapshot, *id).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let host = object
            .header
            .owner
            .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let _ = item;
        created.push(copy_insert(ctx, &object, host, distance, None, &tongue)?);
    }
    let mut dissociated = 0;
    // The copies of floors, roofs and ceilings, by original: their vertical openings follow.
    let mut hosts: BTreeMap<ObjectId, ObjectId> = BTreeMap::new();
    for id in &set.floors {
        let object =
            spatial::get(&snapshot, *id).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let floor =
            Floor::from_values(&object.values).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let boundary = floor.boundary_in(&snapshot);
        let (vertices, lost) =
            floor_vertices(&floor, boundary.as_ref(), xf, &|w| map.get(&w).copied());
        dissociated += lost;
        let storey = target.or(object.header.owner);
        let name = match storey {
            Some(s) => {
                let seen = ctx.txn()?.snapshot().clone();
                crate::floor::next_floor_name(&seen, s, &tongue)
            }
            None => return Err(Error::new(codes::KIND_MISMATCH)),
        };
        let mut values = object.values.clone();
        archbuilder_model::floor::moved_slope(&mut values, xf);
        if let Some(slot) = values.get_mut(types::floor::NAME) {
            *slot = Some(Value::String(name));
        }
        if let Some(slot) = values.get_mut(types::floor::VERTICES) {
            *slot = Some(Floor::vertex_values(&vertices));
        }
        if let Some(slot) = values.get_mut(types::floor::ARCS) {
            *slot = Floor::arc_values(&vertices);
        }
        let new = create(ctx, FLOOR, storey, values)?;
        hosts.insert(*id, new);
        created.push(new);
    }
    for id in &set.rooms {
        created.push(copy_room(ctx, &snapshot, *id, xf, target)?);
    }
    for id in &set.stairs {
        let object =
            spatial::get(&snapshot, *id).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let storey = target.or(object.header.owner);
        let Some(s) = storey else {
            return Err(Error::new(codes::KIND_MISMATCH));
        };
        let seen = ctx.txn()?.snapshot().clone();
        let name = crate::stair::next_stair_name(&seen, s, &tongue);
        // In another storey the top is that storey's level above.
        let other = target.is_some_and(|t| Some(t) != object.header.owner);
        let values = Stair::moved_values(&object.values, &name, xf, other)
            .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let new = create(ctx, types::STAIR, storey, values)?;
        created.push(new);
        // The railings hosted on the stair go with it.
        created.extend(crate::circulation::copy_hosted_railings(
            ctx,
            crate::circulation::hosted_railings(&snapshot, *id),
            new,
            s,
            xf.reflects(),
            &tongue,
        )?);
    }
    created.extend(crate::circulation::copy_circulation(
        ctx,
        &snapshot,
        (&set.ramps, &set.railings),
        xf,
        target,
        &tongue,
    )?);
    let (roofs, lost) = crate::roof::copy_roofs(
        ctx,
        &snapshot,
        &set.roofs,
        xf,
        &|w| map.get(&w).copied(),
        target,
    )?;
    hosts.extend(set.roofs.iter().copied().zip(roofs.iter().copied()));
    created.extend(roofs);
    dissociated += lost;
    let (ceilings, lost) = crate::ceiling::copy_ceilings(
        ctx,
        &snapshot,
        &set.ceilings,
        xf,
        &|w| map.get(&w).copied(),
        target,
    )?;
    hosts.extend(ceilings.iter().copied());
    created.extend(ceilings.into_iter().map(|(_, new)| new));
    dissociated += lost;
    // The edge elements of the floors copied go with them: they follow the new floor's edges.
    created.extend(crate::floor_edge::copy_for(ctx, &snapshot, &hosts)?);
    // The dormers and roof edge elements of the roofs copied go with them; a dormer copied alone
    // stays on its own roof.
    created.extend(crate::roof_parts::copy_for(ctx, &snapshot, &hosts, xf)?);
    let alone: Vec<ObjectId> = set
        .dormers
        .iter()
        .copied()
        .filter(|d| {
            spatial::get(&snapshot, *d)
                .and_then(|o| o.header.owner)
                .is_none_or(|r| !set.roofs.contains(&r))
        })
        .collect();
    created.extend(crate::spaces::copy_marks(
        ctx, &snapshot, &set.marks, xf, target,
    )?);
    created.extend(crate::site::copy_site(ctx, &snapshot, &set.site, xf)?);
    created.extend(crate::roof_parts::copy_parts(
        ctx,
        &snapshot,
        &set.elevators,
        &alone,
        xf,
        target,
    )?);
    created.extend(crate::family_project::copy_components(
        ctx,
        &snapshot,
        &set.components,
        xf,
        target,
    )?);
    let members = crate::structural::copy_elements(ctx, &snapshot, &set.structural, xf, target)?;
    // The copies of the columns and beams, by original, when each one was copied.
    let originals: Vec<ObjectId> = set
        .structural
        .iter()
        .copied()
        .filter(|id| {
            spatial::type_of(&snapshot, *id)
                .is_some_and(|k| !crate::structural::HOSTED.contains(&k.as_str()))
        })
        .collect();
    let copied_members: BTreeMap<ObjectId, ObjectId> = if originals.len() == members.len() {
        originals.into_iter().zip(members.iter().copied()).collect()
    } else {
        BTreeMap::new()
    };
    created.extend(members);
    created.extend(crate::run::copy_runs(
        ctx, &snapshot, &set.runs, xf, target,
    )?);
    created.extend(crate::foreign::copy_foreign(
        ctx,
        &snapshot,
        &set.foreign,
        xf,
        target,
    )?);
    created.extend(crate::opening::copy_cuts(
        ctx,
        &snapshot,
        &set.shafts,
        xf,
        &|_| None,
        target,
    )?);
    created.extend(crate::opening::copy_cuts(
        ctx,
        &snapshot,
        &set.cuts,
        xf,
        &|host| hosts.get(&host).copied(),
        target,
    )?);
    created.extend(crate::datum::copy_datums(ctx, &snapshot, &set.datums, xf)?);
    let extruded = set
        .extruded
        .iter()
        .map(|id| {
            spatial::get(&snapshot, *id)
                .map(|o| (o.header.owner, o.values.clone()))
                .ok_or_else(|| Error::new(codes::KIND_MISMATCH))
        })
        .collect::<Result<Vec<_>>>()?;
    created.extend(crate::roof_extrusion::copy_roofs(
        ctx, extruded, xf, target,
    )?);
    created.extend(crate::group::copy_instances(ctx, &set.groups, xf, target)?);
    // A join or a cut whose two bodies were both copied is copied with them.
    let copy_of = |id: ObjectId| {
        map.get(&id)
            .or_else(|| hosts.get(&id))
            .or_else(|| copied_members.get(&id))
            .copied()
    };
    for join in archbuilder_model::bodies::joins(&snapshot) {
        if let (Some(a), Some(b)) = (copy_of(join.first), copy_of(join.second)) {
            let values = archbuilder_model::bodies::Join::values(a, b, join.state, join.through);
            create(ctx, types::BODY_JOIN, None, values)?;
        }
    }
    for cut in archbuilder_model::bodies::cuts(&snapshot) {
        if let (Some(a), Some(b)) = (copy_of(cut.target), copy_of(cut.cutter)) {
            let values = archbuilder_model::bodies::Cut::values(a, b);
            create(ctx, types::BODY_CUT, None, values)?;
        }
    }
    // The regions of the faces of a copied element are copied with it.
    crate::face::copy_regions(ctx, &snapshot, &copy_of, xf.reflects(), None)?;
    if let Some((from, to)) = set.option {
        crate::options::retag(ctx, &created, from, to)?;
    }
    let meets = ensure_valid_lenient(ctx)?;
    ctx.set_selection_after(created.clone());
    Ok(Modified {
        objects: count,
        created: created.into_iter().map(IdParam).collect(),
        dissociated_edges: Some(dissociated).filter(|n| *n > 0),
        meets,
        ..Modified::default()
    })
}

/// A copy of the room `id` with its point under `xf` and the next free number of its storey.
fn copy_room(
    ctx: &mut Context<'_>,
    snapshot: &Snapshot,
    id: ObjectId,
    xf: &Xform,
    target: Option<ObjectId>,
) -> Result<ObjectId> {
    let object = spatial::get(snapshot, id).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let room = archbuilder_model::room::Room::from_values(&object.values)
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let storey = target.or(object.header.owner);
    let at = xf.point(room.point);
    let mut values = object.values.clone();
    let number = {
        let seen = ctx.txn()?.snapshot().clone();
        storey.map_or_else(
            || archbuilder_model::room::next_number([]),
            |s| archbuilder_model::room::next_number_on(&seen, s),
        )
    };
    let label = crate::room::moved_label(&values, xf);
    for (slot, value) in [
        (types::room::NUMBER, Value::String(number)),
        (types::room::X, types::length(at[0])),
        (types::room::Y, types::length(at[1])),
    ]
    .into_iter()
    .chain(label)
    {
        if let Some(v) = values.get_mut(slot) {
            *v = Some(value);
        }
    }
    create(ctx, types::ROOM, storey, values)
}

/// A copy of the insert `source` on the wall `host` at `distance`, with the next free name and,
/// when given, the hand `hand`.
pub(crate) fn copy_insert(
    ctx: &mut Context<'_>,
    source: &arc_doc::Object,
    host: ObjectId,
    distance: f64,
    hand: Option<u32>,
    tongue: &str,
) -> Result<ObjectId> {
    let key = spatial::type_of(ctx.snapshot(), source.id)
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let distance = Insert::stored_distance(ctx.snapshot(), source, distance);
    let mut values = source.values.clone();
    if key == types::FAMILY_INSERT {
        // A family instance keeps its mark; its positions are the family record's.
        let mut put = |at: usize, value: Value| {
            if let Some(slot) = values.get_mut(at) {
                *slot = Some(value);
            }
        };
        put(types::family_insert::DISTANCE, types::length(distance));
        if let Some(code) = hand {
            put(types::family_insert::HAND, Value::Enum(code));
        }
        return create(ctx, &key, Some(host), values);
    }
    let kind = Kind::of_key(&key).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let seen = ctx.txn()?.snapshot().clone();
    let name = crate::insert::next_name(&seen, kind, host, tongue);
    let mut put = |at: usize, value: Value| {
        if let Some(slot) = values.get_mut(at) {
            *slot = Some(value);
        }
    };
    put(types::insert::NAME, Value::String(name));
    put(types::insert::DISTANCE, types::length(distance));
    // A wall opening has no hand.
    if let Some(code) = hand.filter(|_| kind != Kind::Opening) {
        put(types::insert::HAND, Value::Enum(code));
    }
    create(ctx, &key, Some(host), values)
}

fn run(
    ctx: &mut Context<'_>,
    objects: Option<Vec<IdParam>>,
    xf: Xform,
    copy: bool,
    leave: bool,
) -> Result<Modified> {
    if !xf.is_finite() {
        return Err(invalid());
    }
    let set = gather(ctx, objects)?;
    if !set.foreign.is_empty() && !archbuilder_model::foreign::can_move(&xf) {
        return Err(Error::new(codes::FOREIGN_MIRROR));
    }
    if copy {
        copy_set(ctx, &set, &xf, None)
    } else {
        let done = transform_in_place(ctx, &set, &xf, leave)?;
        crate::hold::follow(ctx, &set.measured())?;
        Ok(done)
    }
}

fn move_objects(ctx: &mut Context<'_>, p: Displace) -> Result<Modified> {
    let leave = p.leave_neighbors.unwrap_or(false);
    if let Some(up) = p.up.filter(|up| *up != 0.0) {
        let objects = raise(ctx, p.objects.as_deref(), up)?;
        if p.displacement == [0.0, 0.0] {
            return Ok(Modified {
                objects,
                ..Modified::default()
            });
        }
    }
    run(
        ctx,
        p.objects,
        Xform::Translate(p.displacement),
        false,
        leave,
    )
}

fn copy_objects(ctx: &mut Context<'_>, p: Displace) -> Result<Modified> {
    if p.up.is_some_and(|up| up != 0.0) {
        return Err(invalid());
    }
    run(
        ctx,
        p.objects,
        Xform::Translate(p.displacement),
        true,
        false,
    )
}

/// Pastes `p.objects` as a copy by the displacement, into the storey `p.storey` when named.
fn paste_objects(ctx: &mut Context<'_>, p: Paste, into_storey: bool) -> Result<Modified> {
    if let Some(content) = &p.content {
        let IdParam(storey) = p.storey.ok_or_else(invalid)?;
        if spatial::type_of(ctx.snapshot(), storey).as_deref() != Some(types::STOREY) {
            return Err(invalid());
        }
        return crate::clip::paste_content(
            ctx,
            content,
            p.displacement.unwrap_or([0.0, 0.0]),
            storey,
        );
    }
    let storey = match p.storey {
        Some(IdParam(id)) => {
            if spatial::type_of(ctx.snapshot(), id).as_deref() != Some(types::STOREY) {
                return Err(invalid());
            }
            Some(id)
        }
        None if into_storey => return Err(invalid()),
        None => None,
    };
    let displacement = p.displacement.unwrap_or([0.0, 0.0]);
    let xf = Xform::Translate(displacement);
    if !xf.is_finite() {
        return Err(invalid());
    }
    let set = gather(ctx, p.objects)?;
    copy_set(ctx, &set, &xf, storey)
}

fn rotate_objects(ctx: &mut Context<'_>, p: Rotate) -> Result<Modified> {
    // A bare text number is in the project's angle unit (degrees by default); a JSON number is
    // radians; a text with a unit says its own.
    let angle = crate::angle(ctx, &p.angle)?;
    run(
        ctx,
        p.objects,
        Xform::Rotate {
            base: p.base,
            angle,
        },
        false,
        p.leave_neighbors.unwrap_or(false),
    )
}

fn mirror_objects(ctx: &mut Context<'_>, p: Mirror) -> Result<Modified> {
    let xf = Xform::mirror(p.axis[0], p.axis[1]).ok_or_else(|| Error::new(codes::MIRROR_AXIS))?;
    let leave = p.leave_neighbors.unwrap_or(false);
    run(ctx, p.objects, xf, p.keep.unwrap_or(true), leave)
}

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

const PROMPT_BASE: Msg = Msg {
    message_id: "ab-prompt-modify-base",
};
const PROMPT_SECOND_MOVE: Msg = Msg {
    message_id: "ab-prompt-modify-second-move",
};
const PROMPT_SECOND_COPY: Msg = Msg {
    message_id: "ab-prompt-modify-second-copy",
};
const PROMPT_PASTE_POINT: Msg = Msg {
    message_id: "ab-prompt-paste-point",
};
const PROMPT_DISPLACEMENT: Msg = Msg {
    message_id: "ab-prompt-modify-displacement",
};
const PROMPT_ROTATE_BASE: Msg = Msg {
    message_id: "ab-prompt-rotate-base",
};
const PROMPT_ROTATE_ANGLE: Msg = Msg {
    message_id: "ab-prompt-rotate-angle",
};
const PROMPT_ROTATE_REFERENCE: Msg = Msg {
    message_id: "ab-prompt-rotate-reference",
};
const PROMPT_ROTATE_NEW: Msg = Msg {
    message_id: "ab-prompt-rotate-new",
};
const PROMPT_MIRROR_FIRST: Msg = Msg {
    message_id: "ab-prompt-mirror-first",
};
const PROMPT_MIRROR_SECOND: Msg = Msg {
    message_id: "ab-prompt-mirror-second",
};
const PROMPT_MIRROR_ERASE: Msg = Msg {
    message_id: "ab-prompt-mirror-erase",
};
const PROMPT_SELECT: Msg = Msg {
    message_id: "ab-prompt-modify-select",
};
const KEY_DISPLACEMENT: Msg = Msg {
    message_id: "ab-keyword-modify-displacement",
};
const KEY_REFERENCE: Msg = Msg {
    message_id: "ab-keyword-rotate-reference",
};
const KEY_YES: Msg = Msg {
    message_id: "ab-keyword-yes",
};
const KEY_NO: Msg = Msg {
    message_id: "ab-keyword-no",
};

/// Which command a prompt machine asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    Move,
    Copy,
    Rotate,
    Mirror,
    Paste,
}

/// The prompts of the modify commands; see the module documentation.
#[derive(Debug)]
pub struct ModifyPrompts {
    which: Which,
}

fn point_of(value: Option<&Json>) -> Option<[f64; 2]> {
    match value?.as_array()?.as_slice() {
        [x, y] => Some([x.as_f64()?, y.as_f64()?]),
        _ => None,
    }
}

fn point_prompt(key: String, message: &Msg, keywords: Vec<KeywordOption>) -> Prompt {
    let prompt = Prompt::new(
        key,
        message.message_id,
        Accept::Point {
            dims: PointDims::Two,
        },
    );
    if keywords.is_empty() {
        prompt
    } else {
        prompt.or(Accept::keywords(keywords))
    }
}

fn angle_prompt(key: String, message: &Msg, keywords: Vec<KeywordOption>) -> Prompt {
    // The angle first, so a typed number is an angle; a point gives the direction from the base.
    let prompt = Prompt::new(key, message.message_id, Accept::angle()).or(Accept::Point {
        dims: PointDims::Two,
    });
    if keywords.is_empty() {
        prompt
    } else {
        prompt.or(Accept::keywords(keywords))
    }
}

/// The direction of the point `p` seen from `base`, in radians.
fn direction(base: [f64; 2], p: &Point) -> f64 {
    (p.y - base[1]).atan2(p.x - base[0])
}

impl ModifyPrompts {
    fn displace(&self, state: &PromptState<'_>) -> Step {
        let mut base = point_of(state.preset.get("base"));
        let mut at = 0;
        if base.is_none() {
            let Some(answer) = state.answers.first() else {
                let key = "base-0".to_owned();
                return Step::Ask(point_prompt(
                    key,
                    &PROMPT_BASE,
                    vec![
                        KeywordOption::new("displacement", KEY_DISPLACEMENT.message_id)
                            .with_shortcut('d'),
                    ],
                ));
            };
            at = 1;
            match &answer.input {
                PromptInput::Point(p) => base = Some([p.x, p.y]),
                PromptInput::Keyword(_) => {
                    return match state.answers.get(1).map(|a| &a.input) {
                        Some(PromptInput::Point(p)) => Step::Done(displacement([p.x, p.y])),
                        _ => Step::Ask(point_prompt(
                            "displacement-1".to_owned(),
                            &PROMPT_DISPLACEMENT,
                            Vec::new(),
                        )),
                    };
                }
                _ => {}
            }
        }
        let Some(base) = base else {
            return Step::Ask(point_prompt("base-0".to_owned(), &PROMPT_BASE, Vec::new()));
        };
        let message = match self.which {
            Which::Copy => &PROMPT_SECOND_COPY,
            Which::Paste => &PROMPT_PASTE_POINT,
            _ => &PROMPT_SECOND_MOVE,
        };
        match state.answers.get(at).map(|a| &a.input) {
            Some(PromptInput::Point(p)) => Step::Done(displacement([p.x - base[0], p.y - base[1]])),
            _ => Step::Ask(point_prompt(format!("second-{at}"), message, Vec::new())),
        }
    }

    fn rotate(&self, state: &PromptState<'_>) -> Step {
        let mut at = 0;
        let mut base = point_of(state.preset.get("base"));
        if base.is_none() {
            match state.answers.first().map(|a| &a.input) {
                Some(PromptInput::Point(p)) => {
                    base = Some([p.x, p.y]);
                    at = 1;
                }
                _ => {
                    return Step::Ask(point_prompt(
                        "base-0".to_owned(),
                        &PROMPT_ROTATE_BASE,
                        Vec::new(),
                    ));
                }
            }
        }
        let Some(base) = base else {
            return Step::Ask(point_prompt(
                "base-0".to_owned(),
                &PROMPT_ROTATE_BASE,
                Vec::new(),
            ));
        };
        let angle_of = |input: &PromptInput| match input {
            PromptInput::Angle(a) => Some(*a),
            PromptInput::Point(p) => Some(direction(base, p)),
            _ => None,
        };
        let done = |angle: f64| {
            let mut out = Map::new();
            out.insert("base".to_owned(), Json::from(base.to_vec()));
            out.insert("angle".to_owned(), Json::from(angle));
            Step::Done(out)
        };
        match state.answers.get(at).map(|a| &a.input) {
            Some(PromptInput::Keyword(_)) => {
                // Reference: the angle now, then the angle it should become.
                let Some(reference) = state.answers.get(at + 1).and_then(|a| angle_of(&a.input))
                else {
                    return Step::Ask(angle_prompt(
                        format!("reference-{at}"),
                        &PROMPT_ROTATE_REFERENCE,
                        Vec::new(),
                    ));
                };
                match state.answers.get(at + 2).and_then(|a| angle_of(&a.input)) {
                    Some(new) => done(new - reference),
                    None => Step::Ask(angle_prompt(
                        format!("new-{at}"),
                        &PROMPT_ROTATE_NEW,
                        Vec::new(),
                    )),
                }
            }
            Some(input) => match angle_of(input) {
                Some(angle) => done(angle),
                None => Step::Ask(angle_prompt(
                    format!("angle-{at}"),
                    &PROMPT_ROTATE_ANGLE,
                    Vec::new(),
                )),
            },
            None => Step::Ask(angle_prompt(
                format!("angle-{at}"),
                &PROMPT_ROTATE_ANGLE,
                vec![KeywordOption::new("reference", KEY_REFERENCE.message_id).with_shortcut('r')],
            )),
        }
    }

    fn mirror(state: &PromptState<'_>) -> Step {
        let points: Vec<[f64; 2]> = state
            .answers
            .iter()
            .filter_map(|a| match &a.input {
                PromptInput::Point(p) => Some([p.x, p.y]),
                _ => None,
            })
            .collect();
        match points.as_slice() {
            [] => Step::Ask(point_prompt(
                "first-0".to_owned(),
                &PROMPT_MIRROR_FIRST,
                Vec::new(),
            )),
            [_] => Step::Ask(point_prompt(
                "second-1".to_owned(),
                &PROMPT_MIRROR_SECOND,
                Vec::new(),
            )),
            [a, b, ..] => match state.answers.get(2).map(|x| &x.input) {
                Some(PromptInput::Keyword(k)) => {
                    let mut out = Map::new();
                    out.insert("axis".to_owned(), Json::from(vec![a.to_vec(), b.to_vec()]));
                    out.insert("keep".to_owned(), Json::from(k != "yes"));
                    Step::Done(out)
                }
                _ => Step::Ask(
                    Prompt::new(
                        "erase-2",
                        PROMPT_MIRROR_ERASE.message_id,
                        Accept::keywords([
                            KeywordOption::new("yes", KEY_YES.message_id).with_shortcut('y'),
                            KeywordOption::new("no", KEY_NO.message_id).with_shortcut('n'),
                        ]),
                    )
                    .with_default(PromptInput::Keyword("no".to_owned())),
                ),
            },
        }
    }
}

fn displacement(d: [f64; 2]) -> Map<String, Json> {
    let mut out = Map::new();
    out.insert("displacement".to_owned(), Json::from(d.to_vec()));
    out
}

impl PromptMachine for ModifyPrompts {
    fn next(&self, state: &PromptState<'_>) -> Result<Step> {
        Ok(match self.which {
            Which::Move | Which::Copy | Which::Paste => self.displace(state),
            Which::Rotate => self.rotate(state),
            Which::Mirror => Self::mirror(state),
        })
    }

    fn check(&self, state: &PromptState<'_>, prompt: &Prompt, input: &PromptInput) -> Result<()> {
        // The second point of the mirror line must differ from the first.
        if let (Which::Mirror, PromptInput::Point(p), Some(PromptInput::Point(first))) =
            (self.which, input, state.answers.first().map(|a| &a.input))
            && prompt.key.starts_with("second")
            && (p.x - first.x).hypot(p.y - first.y) < 1.0e-9
        {
            return Err(Error::new(codes::MIRROR_AXIS));
        }
        Ok(())
    }
}

fn spec(id: &str, label: Msg, description: Msg, which: Which) -> CommandSpec {
    match which {
        Which::Move | Which::Copy => {
            let copy = which == Which::Copy;
            CommandSpec::new(
                id,
                label.message_id,
                description.message_id,
                move |ctx: &mut Context<'_>, p: Displace| {
                    if copy {
                        copy_objects(ctx, p)
                    } else {
                        move_objects(ctx, p)
                    }
                },
            )
            .with_prompt(Arc::new(ModifyPrompts { which }))
        }
        Which::Rotate => {
            CommandSpec::new(id, label.message_id, description.message_id, rotate_objects)
                .with_prompt(Arc::new(ModifyPrompts { which }))
        }
        Which::Mirror => {
            CommandSpec::new(id, label.message_id, description.message_id, mirror_objects)
                .with_prompt(Arc::new(ModifyPrompts { which }))
        }
        Which::Paste => CommandSpec::new(
            id,
            label.message_id,
            description.message_id,
            |ctx: &mut Context<'_>, p: Paste| paste_objects(ctx, p, false),
        )
        .with_prompt(Arc::new(ModifyPrompts { which })),
    }
}

/// The prompt a host shows while it waits for the objects of a modify command to be selected.
#[must_use]
pub fn select_prompt() -> Prompt {
    Prompt::new(
        "select-0",
        PROMPT_SELECT.message_id,
        Accept::Selection {
            min: 1,
            max: None,
            types: Vec::new(),
        },
    )
}

/// Registers the commands of this module and their typed names: `m`, `co`, `ro`, `mi`.
///
/// # Errors
/// `cmd.duplicate` when an identifier or a name is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(spec(
        MODIFY_MOVE,
        Msg {
            message_id: "ab-cmd-modify-move-label",
        },
        Msg {
            message_id: "ab-cmd-modify-move-description",
        },
        Which::Move,
    ))?;
    registry.register(spec(
        MODIFY_COPY,
        Msg {
            message_id: "ab-cmd-modify-copy-label",
        },
        Msg {
            message_id: "ab-cmd-modify-copy-description",
        },
        Which::Copy,
    ))?;
    registry.register(spec(
        MODIFY_ROTATE,
        Msg {
            message_id: "ab-cmd-modify-rotate-label",
        },
        Msg {
            message_id: "ab-cmd-modify-rotate-description",
        },
        Which::Rotate,
    ))?;
    registry.register(spec(
        MODIFY_MIRROR,
        Msg {
            message_id: "ab-cmd-modify-mirror-label",
        },
        Msg {
            message_id: "ab-cmd-modify-mirror-description",
        },
        Which::Mirror,
    ))?;
    registry.register(spec(
        CLIPBOARD_PASTE,
        Msg {
            message_id: "ab-cmd-clipboard-paste-label",
        },
        Msg {
            message_id: "ab-cmd-clipboard-paste-description",
        },
        Which::Paste,
    ))?;
    let (storey_label, storey_description) = (
        Msg {
            message_id: "ab-cmd-clipboard-paste-storey-label",
        },
        Msg {
            message_id: "ab-cmd-clipboard-paste-storey-description",
        },
    );
    registry.register(CommandSpec::new(
        CLIPBOARD_PASTE_TO_STOREY,
        storey_label.message_id,
        storey_description.message_id,
        |ctx: &mut Context<'_>, p: Paste| paste_objects(ctx, p, true),
    ))?;
    for (alias, id) in [
        ("m", MODIFY_MOVE),
        ("move", MODIFY_MOVE),
        ("co", MODIFY_COPY),
        ("copy", MODIFY_COPY),
        ("ro", MODIFY_ROTATE),
        ("rotate", MODIFY_ROTATE),
        ("mi", MODIFY_MIRROR),
        ("mirror", MODIFY_MIRROR),
    ] {
        registry.add_user_alias(alias, id)?;
    }
    Ok(())
}
