//! Direct manipulation: dragging the selection, the handles of a selected wall, door, window or
//! group, and the temporary dimensions that can be typed over. The engine is headless: it reads
//! the document and pointer input in the shape the controller has it, keeps the state of one
//! gesture and answers with the commands to run and the overlays to draw. The controller
//! ([`crate::interaction`]) feeds it and runs what it returns, so one gesture is one command and
//! one undo step.
//!
//! # Rules
//!
//! All pixel sizes are logical: the controller divides pointer positions and the camera scale by
//! the display scale before they arrive here.
//!
//! - A press is claimed when it lands on a handle, a temporary dimension's value, or a selected
//!   element ([`grabbed`]); otherwise the viewport's rubber band or click takes it, also on an
//!   element that is not selected. Shift on the press leaves it to the viewport (add to the
//!   selection, or a box that starts anywhere).
//! - A press and release no farther apart than [`DRAG_PIXELS`] is a click.
//! - **Move.** A press-drag on a selected element moves the whole selection; the move command
//!   decides which kinds it takes. The displacement snaps like the Move tool (end points, wall
//!   bodies, tracking lines, directions from the press point, the grid); the dragged walls' own
//!   ends do not attract. Shift during the drag keeps the direction of that moment. With Ctrl the
//!   release copies. A door or window dragged alone slides along its wall and stops at the clear
//!   span and the neighboring openings. A selection of rooms only does not move by dragging: a
//!   room is where its walls are.
//! - **Preview.** The element is drawn where it would be, its present place is tinted, and the
//!   distances to the nearest wall faces are written. The controller runs the release's command as
//!   a dry run ([`Direct::command`], [`Direct::judge`]): a refused result is drawn in the warning
//!   color with the reason, and releasing it changes nothing.
//! - **End handles** of a selected wall move one end; the end snaps like a wall end of the wall
//!   tool.
//! - **Top handle** of a selected wall (views that are not from above): the height, in steps of
//!   [`HEIGHT_STEP`], shown as a dimension while dragging.
//! - **Rotation handle** of a selection with walls, floors or stairs: the selection turns about the
//!   center of its bounds in steps of 15 degrees (free with Shift).
//! - **Flip handles** of a selected door or window flip its hand and its facing on a click.
//! - **Edge handles** of a selected door, window or opening: a square at each jamb moves the jamb
//!   (the width), and beside the plan a diamond at the head moves the head (the height) and one at
//!   the bottom of a window or opening moves its sill; the edge across stays. Steps of
//!   [`EDGE_STEP`], fine with Shift (Alt in the plan).
//! - **Ramp handles** of a selected ramp: a square at the foot moves the foot (the end of the first
//!   run stays, so the run turns and changes length), a square at the end of the first sloped run
//!   moves that end (the foot stays), a diamond at the middle of the left edge sets the width.
//! - **Railing handles** of a selected railing by path: a square at each point of the path moves
//!   the point in plan; a railing on a stair, ramp or floor follows its host and has none.
//! - **Roof handles** of a selected roof: a square at each footprint point moves the point (the
//!   two edges at it stop following walls), a diamond at the middle of each edge moves the edge
//!   across itself (an edge that follows a wall keeps following it at a new offset).
//! - **Temporary dimensions** ([`dims`]). One selected element shows its own: a wall its length
//!   and the clear distances to the parallel walls beside it, a curved wall radius, angle, arc
//!   length and the distances from its center, an opening the distances to the next opening or
//!   wall face and its width, a column or furniture the nearest faces along its own axes, anything
//!   else the nearest parallel reference on each side. A click on a value opens an input; an
//!   untouched value changes nothing. An end dot steps through near face, center line and far
//!   face on a click and is dragged to any other reference; the pin and arrow of a wall's length
//!   say which end stays; the mark beside a value keeps the dimension in the plan view.

mod dims;

pub(crate) use dims::edge_gaps;
pub use dims::{Dim, Measure};

use std::collections::BTreeMap;
use std::f64::consts::PI;

use arc_base::math::Point3;
use arc_base::{Dimension, ObjectId, Quantity};
use arc_doc::Snapshot;
use arc_ui::egui::CursorIcon;
use arc_ui::{
    DynamicEvent, DynamicField, HAlign, LabelSize, Localize, OverlayColor, ProductOverlay,
    QuantityField, VAlign,
};
use archbuilder_commands::insert::{
    INSERT_FLIP_FACING, INSERT_FLIP_HAND, INSERT_MOVE_EDGE, INSERT_REHOST,
};
use archbuilder_commands::meet::{FixedHint, Gesture, Plan, Request};
use archbuilder_commands::modify::{MODIFY_COPY, MODIFY_MOVE, MODIFY_ROTATE};
use archbuilder_commands::structure::PROPERTY_SET;
use archbuilder_commands::wall::WALL_MOVE_END;
use archbuilder_commands::wall_shape::WALL_SET_ARC;
use archbuilder_model::datum::{Grid, RefPlane};
use archbuilder_model::floor::Floor;
use archbuilder_model::insert::{self, Edge, Insert};
use archbuilder_model::model_view::Grip;
use archbuilder_model::spatial;
use archbuilder_model::transform::Xform;
use archbuilder_model::types::{
    self, CEILING, DOOR, FLOOR, RAILING, RAMP, ROOF, ROOM, STAIR, WALL, WINDOW,
};
use archbuilder_model::units::{UnitKind, UnitSettings, length_text};
use archbuilder_model::wall::Wall;
use serde_json::json;

use crate::snap;
use crate::wall_tool::storey_for;

/// A message of the application, named by identifier.
pub struct Message {
    /// The identifier in the catalogs.
    pub message_id: &'static str,
}

/// The title of the dimension input.
pub const EDIT_PROMPT: Message = Message {
    message_id: "ab-dim-edit-prompt",
};

// One name per measure for the dimension input's field.
const EDIT_LABEL: Message = Message {
    message_id: "ab-dim-edit-label",
};
const EDIT_CLEAR_LABEL: Message = Message {
    message_id: "ab-dim-edit-clear-label",
};
const EDIT_CENTER_LABEL: Message = Message {
    message_id: "ab-dim-edit-center-label",
};
const EDIT_RADIUS_LABEL: Message = Message {
    message_id: "ab-dim-edit-radius-label",
};
const EDIT_ARC_LABEL: Message = Message {
    message_id: "ab-dim-edit-arc-label",
};
const EDIT_ANGLE_LABEL: Message = Message {
    message_id: "ab-dim-edit-angle-label",
};
/// A typed value or change that would leave less than nothing.
const EDIT_NEGATIVE: Message = Message {
    message_id: "ab-dim-edit-negative",
};
/// How many wall corners the typed value opens.
const EDIT_OPENS: Message = Message {
    message_id: "ab-dim-edit-opens",
};

/// How far below the pointer the chip of a wall gesture stands, in logical points.
const CHIP_PIXELS: f64 = 24.0;
/// How near an end, corner or face a press takes hold of it, in logical points.
const GRAB_PIXELS: f64 = 12.0;
/// A pointer travel in pixels beyond which a press is a drag.
pub const DRAG_PIXELS: f64 = 6.0;
/// How far from a handle's center a press still takes it, in pixels.
pub const HIT_PIXELS: f64 = 7.0;
/// Half the size of a handle on the screen, in pixels.
const HANDLE_HALF: f64 = 4.5;
/// How far right of a value's plate the mark that keeps its dimension stands.
const KEEP_PIXELS: f64 = 10.0;
/// How far the rotation handle stands from the center of the selection, in pixels.
const ROTATE_ARM: f64 = 34.0;
/// The step of an edge of a door, window or opening being dragged.
pub const EDGE_STEP: f64 = 0.05;
/// The steps of a dragged wall height, in meters.
pub const HEIGHT_STEP: f64 = 0.05;
/// The angular step of a dragged rotation, in degrees.
pub const ROTATE_STEP: f64 = 15.0;
/// Walls closer to parallel than this (the sine of the angle) get a dimension.
const PARALLEL: f64 = 0.008;
/// The least overlap, in meters, along a wall for a parallel wall to get a dimension.
const MIN_OVERLAP: f64 = 0.05;
/// The most walls looked at for dimensions and picks.
const MAX_WALLS: usize = 20_000;
/// The most elements a preview draws.
/// How far from its host a dragged door or window takes another wall: meters and points.
const REHOST_METERS: f64 = 0.30;
const REHOST_PIXELS: f64 = 20.0;
const MAX_GHOSTS: usize = 2000;
/// The most elements a drag draws one by one.
const MAX_DRAWN: usize = 300;
/// The most held walls a preview plans while the pointer moves.
pub(crate) const PLAN_WALLS: usize = 100;
/// The travel up to which the viewport itself reports a click after a press.
const VIEWPORT_CLICK_PIXELS: f64 = arc_ui::gesture::DRAG_THRESHOLD;

/// A view ray: the origin and the direction.
pub type Ray = ([f64; 3], [f64; 3]);

type V2 = [f64; 2];
type V3 = [f64; 3];

fn sub3(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot3(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn dist2(a: V2, b: V2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn p3(p: V2, z: f64) -> Point3 {
    Point3::new(p[0], p[1], z)
}

/// What the engine needs to know of the camera.
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    /// The pixels that span one model unit on the plane through the camera target.
    pub ppu: f64,
    /// The screen's right direction.
    pub right: V3,
    /// The screen's up direction.
    pub up: V3,
    /// The viewing direction.
    pub forward: V3,
    /// The eye of a perspective camera; `None` for an orthographic one.
    pub eye: Option<V3>,
    /// The distance from the eye to the camera target, for a perspective camera.
    pub target_depth: f64,
    /// Whether the camera looks (nearly) straight down.
    pub top: bool,
}

impl Frame {
    /// The model length of one pixel at `p`.
    fn px(&self, p: V3) -> f64 {
        let ppu = match self.eye {
            Some(eye) => {
                let depth = dot3(sub3(p, eye), self.forward).max(1.0e-6);
                self.ppu * self.target_depth / depth
            }
            None => self.ppu,
        };
        1.0 / ppu.max(1.0e-9)
    }

    /// Where `p` shows on the screen, in pixels from the middle of the view (x right, y down).
    fn screen(&self, p: V3) -> V2 {
        let w = sub3(p, self.eye.unwrap_or([0.0; 3]));
        let k = 1.0 / self.px(p);
        [dot3(w, self.right) * k, -dot3(w, self.up) * k]
    }

    /// The screen offset in pixels (x right, y down) from `p` to where `ray` passes it.
    pub(crate) fn offset(&self, ray: &Ray, p: V3) -> V2 {
        let (o, d) = *ray;
        let along = dot3(d, self.forward);
        if along.abs() < 1.0e-12 {
            return [f64::INFINITY, f64::INFINITY];
        }
        let t = dot3(sub3(p, o), self.forward) / along;
        let m = [o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t];
        let w = sub3(m, p);
        let k = 1.0 / self.px(p);
        [dot3(w, self.right) * k, -dot3(w, self.up) * k]
    }

    /// `p` moved by `x` pixels to the right and `y` pixels up on the screen.
    fn shifted(&self, p: V3, x: f64, y: f64) -> Point3 {
        let k = self.px(p);
        Point3::new(
            p[0] + (self.right[0] * x + self.up[0] * y) * k,
            p[1] + (self.right[1] * x + self.up[1] * y) * k,
            p[2] + (self.right[2] * x + self.up[2] * y) * k,
        )
    }
}

/// The kind of a handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandleKind {
    /// One end of a wall's baseline: 0 the start, 1 the end.
    End {
        /// The wall.
        wall: ObjectId,
        /// The end.
        end: usize,
    },
    /// The middle of a curved wall: its radius, both ends staying.
    ArcMiddle(ObjectId),
    /// The center of a curved wall: the whole wall.
    ArcCenter(ObjectId),
    /// The top of a wall.
    Top {
        /// The wall.
        wall: ObjectId,
    },
    /// An end of a column (0 its base, 1 its top) or of a beam (0 the start, 1 the end).
    MemberEnd {
        /// The member.
        member: ObjectId,
        /// The end.
        end: usize,
    },
    /// The rotation of the selection.
    Rotate,
    /// The hand of a door or window.
    FlipHand(ObjectId),
    /// The facing of a door or window.
    FlipFacing(ObjectId),
    /// An edge of the opening of a door, window or wall opening.
    Edge {
        /// The door, window or opening.
        insert: ObjectId,
        /// The edge.
        edge: Edge,
    },
    /// The foot of a ramp.
    RampStart(ObjectId),
    /// The end of the first sloped run of a ramp.
    RampEnd(ObjectId),
    /// The width of a ramp.
    RampWidth(ObjectId),
    /// A point of the path of a railing.
    RailingPoint {
        /// The railing.
        railing: ObjectId,
        /// The point.
        vertex: usize,
    },
    /// A place of the cut of a section or elevation.
    Cut {
        /// The view.
        view: ObjectId,
        /// The place.
        grip: Grip,
    },
    /// A point of a roof's footprint.
    RoofVertex {
        /// The roof.
        roof: ObjectId,
        /// The point (the start of the edge of that number).
        vertex: usize,
    },
    /// A place of a mass it is pulled at, by its number in the mass's own list.
    Pull {
        /// The mass.
        mass: ObjectId,
        /// The place.
        grip: usize,
    },
    /// An edge of a roof's footprint.
    RoofEdge {
        /// The roof.
        roof: ObjectId,
        /// The edge.
        edge: usize,
    },
}

/// A handle: its kind and its place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Handle {
    /// The kind.
    pub kind: HandleKind,
    /// The model point.
    pub at: V3,
}

/// A command to run.
#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    /// The command identifier.
    pub name: &'static str,
    /// Its parameters.
    pub params: serde_json::Value,
}

/// What a finished gesture asks for.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Done {
    /// The commands to run, in order.
    pub commands: Vec<Command>,
}

/// What the engine reads with each pointer event.
pub struct Input<'a> {
    /// The document.
    pub snapshot: &'a Snapshot,
    /// The tab's selection.
    pub selection: &'a [ObjectId],
    /// The camera.
    pub frame: Frame,
    /// The view ray through the pointer.
    pub ray: Option<Ray>,
    /// The pixel.
    pub pixel: V2,
    /// The point of the work plane under the pointer.
    pub at: Option<V2>,
    /// Whether Shift is held.
    pub shift: bool,
    /// Whether Ctrl is held.
    pub ctrl: bool,
    /// Whether snapping is off for this event (Alt held).
    pub free: bool,
    /// The snap settings and memory.
    pub session: snap::Session<'a>,
    /// In a section or elevation, the elevation of the pointer on its plane.
    pub side: Option<f64>,
    /// The project's length unit.
    pub unit: UnitSettings,
    /// The decimal separator of the interface language.
    pub separator: char,
    /// In a plan view, the objects its drawing has under the pointer, in picking order (the
    /// candidates a click or a hover there takes); `None` in the 3D view, where the view ray
    /// picks. A plan view's ray goes straight down through every storey, so it cannot tell a wall
    /// of this storey from one above it.
    pub plan: Option<&'a [ObjectId]>,
}

/// What the pointer is over.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Hit {
    Handle(HandleKind),
    Dim(usize),
    /// The dot or mark at the fixed (0) or the moving (1) end of a dimension.
    Dot(usize, usize),
    /// The mark that makes a dimension permanent.
    Keep(usize),
    Body(ObjectId),
}

#[derive(Debug, Clone)]
enum What {
    Move {
        objects: Vec<ObjectId>,
    },
    /// In a section or elevation: up and down, and along the view where the kinds allow it.
    Lift {
        objects: Vec<ObjectId>,
        /// Whether they go along the view too.
        along: Along,
        /// The elevation of the press.
        from: f64,
        /// How high the first one stands: what is put on whole steps.
        stands: f64,
    },
    /// A press on a selection of rooms only: claimed, so no box starts. In a plan view the drag
    /// moves the pressed room's label, from the place it is drawn at.
    Label(Option<(ObjectId, V2, String)>),
    /// The end of a temporary dimension being put on another reference.
    DimEnd {
        slot: dims::Slot,
        end: usize,
        before: Option<dims::Pick>,
    },
    End {
        wall: ObjectId,
        end: usize,
        /// The other walls of the corner, held with it.
        with: Vec<ObjectId>,
        /// The selected wall and its end that run straight on from here, as the other half of
        /// a split: no corner, so the drag moves only the wall it goes into.
        run_on: Option<(ObjectId, usize)>,
    },
    /// The middle handle of a curved wall.
    Bulge {
        wall: ObjectId,
    },
    Top {
        wall: ObjectId,
    },
    /// An edge of a door, window or opening.
    Edge {
        insert: ObjectId,
        edge: Edge,
    },
    MemberEnd {
        member: ObjectId,
        end: usize,
        /// Whether the end goes up and down: that of a column.
        upright: bool,
    },
    Rotate {
        objects: Vec<ObjectId>,
        center: V2,
    },
    RoofVertex {
        roof: ObjectId,
        vertex: usize,
    },
    RoofEdge {
        roof: ObjectId,
        edge: usize,
    },
    /// A place of a mass on its way out, or up with Ctrl.
    Pull {
        mass: ObjectId,
        grip: usize,
    },
    RampEnd {
        ramp: ObjectId,
        end: bool,
    },
    RampWidth {
        ramp: ObjectId,
    },
    Cut {
        view: ObjectId,
        grip: Grip,
    },
    RailingPoint {
        railing: ObjectId,
        vertex: usize,
    },
    Click(Hit),
}

/// What a drag in progress would do on release.
#[derive(Debug, Clone, Default)]
struct Out {
    delta: V2,
    to: V2,
    height: f64,
    /// The corners a dragged section line gets.
    path: Vec<V2>,
    angle: f64,
    copy: bool,
    ghost: Vec<ProductOverlay>,
    guides: Vec<[V2; 2]>,
    snap: Option<(snap::Kind, V2)>,
    /// The part of what is moved that was grabbed, and where the move puts it.
    grab: Option<(Grab, V2)>,
    label: Option<(Point3, String)>,
    /// The place and the way of a pulled mass, as its command takes them.
    pull: Option<[V3; 2]>,
    valid: bool,
    /// The present place of what is dragged, tinted so the preview stands out.
    origin: Vec<ProductOverlay>,
    /// The reason the command of the release refuses, shown instead of running it.
    refused: Option<String>,
    /// Why the plan of a wall gesture cannot be made: the command refuses it for the same reason.
    unplanned: Option<std::sync::Arc<arc_base::Error>>,
    /// The other wall a dragged door or window goes to, and its center's distance on it.
    rehost: Option<(ObjectId, f64)>,
    /// What the gesture does to the walls around the held ones, for the chip at the pointer.
    chip: Option<Chip>,
    /// The radius, angle (radians) and arc length of a curved wall being shaped, in meters.
    arc: Option<[f64; 3]>,
}

/// What the chip at the pointer says of a wall gesture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Chip {
    /// Walls not held that follow.
    pub follows: usize,
    /// Corners that open.
    pub opens: usize,
    /// Whether a corner opens because its other wall is pinned.
    pub pinned: bool,
    /// Whether it is an end drag; else a whole move.
    pub end_drag: bool,
    /// Whether Space switched the attachment.
    pub toggled: bool,
    /// Where the chip goes.
    pub at: Point3,
}

#[derive(Debug, Clone)]
struct Drag {
    what: What,
    start_px: V2,
    start_at: V2,
    z: f64,
    live: bool,
    /// The direction a whole move keeps while Shift is held.
    lock: Option<V2>,
    /// The part of the moved elements the press took hold of, which is what snaps.
    grab: Option<(Grab, V2)>,
    /// The end dot the press is on over the element: a click there acts on the dot, a drag
    /// moves the element under it.
    dot: Option<(usize, usize)>,
    /// Whether Space switched the attachment of walls: the corner taken along, neighbors left.
    toggled: bool,
    /// Whether the pointer rests: what is too slow for every frame is worked out then.
    resting: bool,
    out: Out,
}

/// The input of a temporary dimension being edited.
#[derive(Debug)]
struct Edit {
    /// Why Enter could not read the text.
    error: Option<arc_base::Error>,
    /// The dimension as the document has it now.
    dim: Dim,
    text: String,
    /// The user has typed: Enter then takes the text, even the one the input opened with.
    typed: bool,
    field: QuantityField,
    at: V2,
    /// What the typed value would leave, and how many corners it opens.
    ghost: Vec<ProductOverlay>,
    opens: usize,
    /// The command last asked whether it would run, on which revision, and what it answered.
    judged: Option<(serde_json::Value, u64)>,
    refused: Option<String>,
}

impl Edit {
    fn current(&self) -> Quantity {
        Quantity::new(self.dim.value(), self.field.dimension)
    }

    /// The value the typed text reads as.
    fn value(&self) -> Option<f64> {
        let read = || self.field.read(&self.text, Some(self.current())).ok();
        self.typed.then(read).flatten().map(|q| q.value())
    }
}

/// The state of direct manipulation of one tab.
#[derive(Debug, Default)]
pub struct Direct {
    drag: Option<Drag>,
    hover: Option<Hit>,
    swallow: bool,
    edit: Option<Edit>,
    click: bool,
    chosen: Chosen,
    /// Where the last press off the selection was: the click that selected an element.
    clicked: Option<V2>,
    /// Whether a section or elevation is shown.
    side: bool,
    /// The plan view shown, and what the view hides (sorted), which is not measured.
    view: Option<ObjectId>,
    unseen: Vec<ObjectId>,
}

/// What the user chose on the temporary dimensions, kept while the selection stays.
#[derive(Debug, Default)]
struct Chosen {
    selection: Vec<ObjectId>,
    picks: BTreeMap<(dims::Slot, usize), dims::Pick>,
    /// The end of a wall whose pin keeps it, and the end whose handle was last taken.
    pin: Option<usize>,
    handle: Option<usize>,
}

// -- Reading the document -------------------------------------------------------------------

fn kind_of(snapshot: &Snapshot, id: ObjectId) -> Option<String> {
    spatial::type_of(snapshot, id)
}

fn is_insert(snapshot: &Snapshot, id: ObjectId) -> bool {
    matches!(
        kind_of(snapshot, id).as_deref(),
        Some(DOOR | WINDOW | types::WALL_OPENING)
    )
}

/// A wall with the elevation of its base.
struct W {
    wall: Wall,
    base: f64,
}

fn wall_of(snapshot: &Snapshot, id: ObjectId) -> Option<W> {
    let object = spatial::get(snapshot, id)?;
    let wall = Wall::of(snapshot, &object)?;
    let level = object
        .header
        .owner
        .and_then(|s| spatial::get(snapshot, s))
        .map_or(0.0, |s| spatial::storey_elevation(snapshot, &s));
    Some(W {
        wall,
        base: level + wall.base_offset,
    })
}

/// The unit direction along a wall and its left normal; `None` for a wall with no length.
fn axes(wall: &Wall) -> Option<(V2, V2)> {
    let length = wall.length();
    (length > 0.0).then(|| {
        let u = [
            (wall.end[0] - wall.start[0]) / length,
            (wall.end[1] - wall.start[1]) / length,
        ];
        (u, [-u[1], u[0]])
    })
}

/// The point of a wall at `along` from its start and `across` to the left.
fn at_wall(wall: &Wall, along: f64, across: f64) -> V2 {
    let (u, n) = axes(wall).unwrap_or(([1.0, 0.0], [0.0, 1.0]));
    [
        wall.start[0] + u[0] * along + n[0] * across,
        wall.start[1] + u[1] * along + n[1] * across,
    ]
}

/// Where the middle of the wall's thickness lies, as a distance to the left of the baseline.
fn middle(wall: &Wall) -> f64 {
    let (low, high) = wall.extent();
    (low + high) / 2.0
}

/// The kinds a move works on.
fn movable(snapshot: &Snapshot, ids: &[ObjectId]) -> Vec<ObjectId> {
    ids.iter()
        .copied()
        .filter(|id| {
            kind_of(snapshot, *id).is_some_and(|k| archbuilder_commands::modify::takes(&k))
        })
        .take(archbuilder_commands::modify::MAX_OBJECTS)
        .collect()
}

/// Whether elements dragged in a section or elevation go along the view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Along {
    /// Up and down only.
    Never,
    /// Along the view or up and down, whichever the drag is more of: a slab is not pushed aside
    /// while it is raised.
    Either,
    /// Both in one drag.
    Both,
}

/// The level of a storey, which its line in a section is drawn at; every other object itself.
fn leveled(snapshot: &Snapshot, id: ObjectId) -> ObjectId {
    spatial::get(snapshot, id)
        .filter(|_| kind_of(snapshot, id).as_deref() == Some(types::STOREY))
        .and_then(|storey| spatial::level_of(snapshot, &storey))
        .map_or(id, |level| level.id)
}

/// What a drag in a section or elevation raises of the selection: everything, when every element
/// of it can go up and down there and none is a wall or column, which go along the view.
fn lift(snapshot: &Snapshot, ids: &[ObjectId], from: f64) -> Option<What> {
    let ids: Vec<ObjectId> = ids.iter().map(|id| leveled(snapshot, *id)).collect();
    let mut along = Along::Both;
    for id in &ids {
        match kind_of(snapshot, *id)?.as_str() {
            types::LEVEL => along = Along::Never,
            FLOOR | CEILING | ROOF if along == Along::Both => along = Along::Either,
            FLOOR | CEILING | ROOF => {}
            WALL | types::COLUMN => return None,
            k if archbuilder_commands::modify::heights(k).is_empty() => return None,
            _ => {}
        }
    }
    let first = spatial::get(snapshot, *ids.first()?)?;
    let key = kind_of(snapshot, first.id)?;
    let field = archbuilder_commands::modify::heights(&key).first()?;
    let fields = &snapshot.registry().get(&key)?.schema.fields;
    let at = fields.iter().position(|f| f.name == *field)?;
    Some(What::Lift {
        objects: ids,
        along,
        from,
        stands: types::meters(&first.values, at).unwrap_or(0.0),
    })
}

/// `objects` without the rooms whose walls stay: a room's point goes along with other elements
/// only when the walls around it are held as well.
fn with_rooms_held(snapshot: &Snapshot, objects: &[ObjectId]) -> Vec<ObjectId> {
    let around = |id: ObjectId| {
        let object = spatial::get(snapshot, id)?;
        let room = archbuilder_model::room::Room::from_values(&object.values)?;
        let all = archbuilder_model::floor::room_walls(snapshot, object.header.owner?);
        let held: Vec<_> = all
            .iter()
            .copied()
            .filter(|(wall, _)| objects.contains(wall))
            .collect();
        let area = |walls| {
            archbuilder_model::room::footprints(walls, &[room.point])
                .first()
                .and_then(archbuilder_model::room::Footprint::gross_area)
        };
        Some((area(&held)? - area(&all)?).abs() < 1.0e-6)
    };
    objects
        .iter()
        .copied()
        .filter(|id| {
            kind_of(snapshot, *id).as_deref() != Some(ROOM) || around(*id).unwrap_or(false)
        })
        .collect()
}

/// What a drag or an arrow key moves of the selection `ids`: nothing when only rooms are
/// selected, since a room goes along only with the walls around it.
pub(crate) fn movers(snapshot: &Snapshot, ids: &[ObjectId]) -> Vec<ObjectId> {
    let objects = movable(snapshot, ids);
    if objects
        .iter()
        .all(|id| kind_of(snapshot, *id).as_deref() == Some(ROOM))
    {
        return Vec::new();
    }
    with_rooms_held(snapshot, &objects)
}

/// Kinds that are picked after everything else: areas, and the datum lines over them.
fn picked_last(snapshot: &Snapshot, id: ObjectId) -> bool {
    kind_of(snapshot, id)
        .is_some_and(|k| matches!(k.as_str(), ROOM | FLOOR | CEILING | ROOF) || types::is_datum(&k))
}

/// The box around what is drawn of an element, for the view ray.
fn drawn_box(snapshot: &Snapshot, id: ObjectId) -> Option<(V3, V3)> {
    let lines = archbuilder_model::pick::outline(snapshot, &[], id);
    // The outline lies at the base: what stands above it is added.
    let above = spatial::get(snapshot, id).map_or_else(Vec::new, |object| {
        use archbuilder_model::{railing, ramp, roof, stair};
        let raised = |top: f64| lines.iter().flatten().map(|p| [p[0], p[1], top]).collect();
        match kind_of(snapshot, id).as_deref() {
            // The rail's heights are above the level.
            Some(RAILING) => railing::Derived::of(snapshot, &object).map_or_else(
                |_| Vec::new(),
                |d| d.rail.iter().map(|p| [p[0], p[1], d.base + p[2]]).collect(),
            ),
            Some(STAIR) => stair::Placed::of(snapshot, &object)
                .and_then(|p| Some(raised(p.base + p.layout.ok()?.height)))
                .unwrap_or_default(),
            Some(RAMP) => ramp::Placed::of(snapshot, &object)
                .and_then(|p| Some(raised(p.base + p.layout.ok()?.height)))
                .unwrap_or_default(),
            Some(ROOF) => roof::Derived::of(snapshot, &object)
                .map_or_else(|_| Vec::new(), |d| raised(d.surface.top())),
            _ => Vec::new(),
        }
    });
    let mut points = lines.iter().flatten().chain(&above);
    let first = *points.next()?;
    Some(points.fold((first, first), |(mut lo, mut hi), p| {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
        (lo, hi)
    }))
}

/// The points of an object, for the center of a turn.
fn points_of(snapshot: &Snapshot, id: ObjectId) -> Vec<V2> {
    let Some(object) = spatial::get(snapshot, id) else {
        return Vec::new();
    };
    if let Some(wall) = Wall::from_values(&object.values) {
        return vec![wall.start, wall.end];
    }
    if let Some(boundary) = Floor::from_values(&object.values).and_then(|f| f.boundary_in(snapshot))
    {
        return boundary.loops.iter().flatten().copied().collect();
    }
    if kind_of(snapshot, id).as_deref() == Some(STAIR) {
        return archbuilder_model::stair::Placed::of(snapshot, &object)
            .map(|p| p.outline())
            .unwrap_or_default();
    }
    if kind_of(snapshot, id).as_deref() == Some(ROOF) {
        return archbuilder_model::roof::Derived::of(snapshot, &object)
            .map(|d| d.surface.footprint)
            .unwrap_or_default();
    }
    if kind_of(snapshot, id).as_deref() == Some(RAMP) {
        return archbuilder_model::ramp::Placed::of(snapshot, &object)
            .map(|p| p.outline())
            .unwrap_or_default();
    }
    if kind_of(snapshot, id).as_deref() == Some(RAILING) {
        return archbuilder_model::railing::Railing::from_values(&object.values)
            .map(|r| r.path.iter().map(|v| [v.point[0], v.point[1]]).collect())
            .unwrap_or_default();
    }
    archbuilder_model::room::Room::from_values(&object.values)
        .map(|r| vec![r.point])
        .unwrap_or_default()
}

/// The objects a turn works on and the center of their bounds; `None` unless a wall or floor is
/// among them.
fn rotation_of(snapshot: &Snapshot, selection: &[ObjectId]) -> Option<(Vec<ObjectId>, V2, f64)> {
    let objects: Vec<ObjectId> = selection
        .iter()
        .copied()
        .filter(|id| kind_of(snapshot, *id).is_some_and(|k| types::is_storey_element(&k)))
        .take(archbuilder_commands::modify::MAX_OBJECTS)
        .collect();
    if !objects
        .iter()
        .any(|id| match kind_of(snapshot, *id).as_deref() {
            Some(WALL | FLOOR | STAIR | ROOF | RAMP) => true,
            // A railing on a host follows it and does not turn by itself.
            Some(RAILING) => spatial::get(snapshot, *id)
                .and_then(|o| archbuilder_model::railing::Railing::from_values(&o.values))
                .is_some_and(|r| r.host.is_none()),
            _ => false,
        })
    {
        return None;
    }
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    for p in objects.iter().flat_map(|id| points_of(snapshot, *id)) {
        for k in 0..2 {
            min[k] = min[k].min(p[k]);
            max[k] = max[k].max(p[k]);
        }
    }
    let center = [(min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0];
    if !center.iter().all(|v| v.is_finite()) {
        return None;
    }
    let (_, z) = storey_for(snapshot, &objects)?;
    Some((objects, center, z))
}

/// The ramp `id` as authored.
fn ramp_of(snapshot: &Snapshot, id: ObjectId) -> Option<archbuilder_model::ramp::Ramp> {
    archbuilder_model::ramp::Ramp::from_values(&spatial::get(snapshot, id)?.values)
}

/// The handles of a ramp: its foot, the end of its first sloped run and, for a ramp of runs, the
/// middle of the left edge of that run (the width).
fn ramp_handles(snapshot: &Snapshot, id: ObjectId) -> Vec<Handle> {
    let Some(placed) =
        spatial::get(snapshot, id).and_then(|o| archbuilder_model::ramp::Placed::of(snapshot, &o))
    else {
        return Vec::new();
    };
    let Ok(layout) = &placed.layout else {
        return Vec::new();
    };
    let r = &layout.ramp;
    let (s, c) = r.direction.sin_cos();
    let at = |a: f64, side: f64| [r.start[0] + c * a - s * side, r.start[1] + s * a + c * side];
    let (z0, z1) = layout.elevations().first().copied().unwrap_or((0.0, 0.0));
    let mut out = Vec::new();
    let foot = at(0.0, 0.0);
    out.push(Handle {
        kind: HandleKind::RampStart(id),
        at: [foot[0], foot[1], placed.base],
    });
    let end = at(r.landing_start + r.length, 0.0);
    out.push(Handle {
        kind: HandleKind::RampEnd(id),
        at: [end[0], end[1], placed.base + z1],
    });
    if r.boundary.is_empty() {
        let m = at(r.landing_start + r.length / 2.0, r.width / 2.0);
        out.push(Handle {
            kind: HandleKind::RampWidth(id),
            at: [m[0], m[1], placed.base + (z0 + z1) / 2.0],
        });
    }
    out
}

/// A ramp as it would be, dashed: its outline and its walking line.
fn ramp_ghost(ramp: &archbuilder_model::ramp::Ramp, z: f64) -> Vec<ProductOverlay> {
    // Only the plan is drawn, so any height that makes a layout will do.
    let Ok(layout) = archbuilder_model::ramp::Layout::new(ramp, Some(1.0), 1.0) else {
        return Vec::new();
    };
    let plan = layout.plan();
    let path = |points: &[V2], closed: bool| ProductOverlay::Path {
        points: points
            .iter()
            .chain(points.first().filter(|_| closed))
            .map(|p| p3(*p, z))
            .collect(),
        dashed: true,
    };
    vec![path(&plan.outline, true), path(&plan.walk, false)]
}

/// A path as it would be, dashed.
fn path_ghost(points: &[V2], z: f64) -> ProductOverlay {
    ProductOverlay::Path {
        points: points.iter().map(|p| p3(*p, z)).collect(),
        dashed: true,
    }
}

/// The ends of a column or of a beam in the model, and whether it is a column.
fn member_ends(snapshot: &Snapshot, id: ObjectId) -> Option<([V3; 2], bool)> {
    use archbuilder_model::structural::{Beam, Column};
    let object = spatial::get(snapshot, id)?;
    let storey = spatial::get(snapshot, object.header.owner?)?;
    let level = spatial::storey_elevation(snapshot, &storey);
    if kind_of(snapshot, id).as_deref() == Some(types::COLUMN) {
        let c = Column::from_values(&object.values)?;
        let (base, top) = c.span(snapshot, level)?;
        let [x, y] = c.at;
        return Some(([[x, y, base], [x + c.lean[0], y + c.lean[1], top]], true));
    }
    let b = Beam::from_values(&object.values)?;
    Some((
        [
            [b.start[0], b.start[1], level + b.start_z],
            [b.end[0], b.end[1], level + b.end_z],
        ],
        false,
    ))
}

/// A mass that has a body of its own, and the elevation of its base.
fn mass_of(snapshot: &Snapshot, id: ObjectId) -> Option<(archbuilder_model::mass::Mass, f64)> {
    let object = spatial::get(snapshot, id)?;
    let mass = archbuilder_model::mass::Mass::from_values(&object.values)?;
    let base = archbuilder_model::mass::base(snapshot, &object, &mass);
    Some((mass, base))
}

/// How far along `way` from `p` the line there comes closest to the view ray.
fn along_way(p: V3, way: V3, (o, d): Ray) -> Option<f64> {
    let w = sub3(p, o);
    let (b, c, e, f) = (dot3(way, d), dot3(d, d), dot3(d, w), dot3(way, w));
    let denom = dot3(way, way) * c - b * b;
    (denom.abs() >= 1.0e-9).then(|| (b * e - c * f) / denom)
}

/// A place of a mass on its way: out of the body, or up and down with Ctrl. The new pull takes in
/// the one that was there.
fn drag_pull(i: &Input<'_>, id: ObjectId, grip: usize) -> Option<Out> {
    let (mut mass, base) = mass_of(i.snapshot, id)?;
    let (at, out_of) = *mass.grips().get(grip)?;
    let way = if i.ctrl { [0.0, 0.0, 1.0] } else { out_of };
    let [x, y, z] = mass.bent(at);
    let from = [x, y, z + base];
    let step = if i.free { 0.001 } else { HEIGHT_STEP };
    let far = (along_way(from, way, i.ray?)? / step).round() * step;
    let near = |p: &archbuilder_model::mass::Pull| (0..3).all(|k| (p.at[k] - at[k]).abs() < 0.005);
    let before = mass.pulls.iter().position(near);
    let mut by = before.map_or([0.0; 3], |k| mass.pulls[k].by);
    for (v, w) in by.iter_mut().zip(way) {
        *v += w * far;
    }
    let reach = before.map_or_else(|| mass.usual_reach(), |k| mass.pulls[k].reach);
    let pull = archbuilder_model::mass::Pull { at, by, reach };
    match before {
        Some(k) => mass.pulls[k] = pull,
        None => mass.pulls.push(pull),
    }
    let mut out = Out {
        pull: Some([[at[0], at[1], at[2] + base], by]),
        valid: far.abs() > 1.0e-9,
        ..Out::default()
    };
    let place = |[x, y, z]: [f64; 3]| Point3::new(x, y, z + base);
    let levels = mass.levels();
    // A bent body has many levels: a few of them show its form.
    let few = levels.len().div_ceil(6).max(1);
    let last = levels.len().saturating_sub(1);
    for (_, t) in levels
        .iter()
        .enumerate()
        .filter(|(k, _)| k % few == 0 || *k == last)
    {
        let ring = mass.bent_outline(*t);
        out.ghost.push(ProductOverlay::Path {
            points: ring.iter().chain(ring.first()).map(|p| place(*p)).collect(),
            dashed: true,
        });
    }
    let to = [0, 1, 2].map(|k| from[k] + way[k] * far);
    out.ghost.push(ProductOverlay::Line {
        from: Point3::new(from[0], from[1], from[2]),
        to: Point3::new(to[0], to[1], to[2]),
    });
    out.label = Some((
        Point3::new(to[0], to[1], to[2]),
        length_text(far, i.unit, i.separator),
    ));
    Some(out)
}

/// The elevation at which the upright line through `m` comes closest to the view ray.
fn height_on([x, y]: V2, (o, d): Ray) -> Option<f64> {
    let w = sub3([x, y, 0.0], o);
    let (b, c, e, dd) = (d[2], dot3(d, d), dot3(d, w), w[2]);
    let denom = c - b * b;
    (denom.abs() >= 1.0e-12).then(|| (b * e - c * dd) / denom)
}

/// The handles of the selection.
#[must_use]
#[allow(clippy::too_many_lines, reason = "one arm per kind of object")]
pub fn handles(snapshot: &Snapshot, selection: &[ObjectId], frame: &Frame) -> Vec<Handle> {
    let mut out = Vec::new();
    if let [id] = selection {
        match kind_of(snapshot, *id).as_deref() {
            Some(WALL) => {
                if let Some(w) = wall_of(snapshot, *id) {
                    for (end, p) in [w.wall.start, w.wall.end].into_iter().enumerate() {
                        out.push(Handle {
                            kind: HandleKind::End { wall: *id, end },
                            at: [p[0], p[1], w.base],
                        });
                    }
                    if let Some(arc) = w.wall.arc() {
                        let m = w.wall.point_at(w.wall.length() / 2.0);
                        for (kind, p) in [
                            (HandleKind::ArcMiddle(*id), m),
                            (HandleKind::ArcCenter(*id), arc.center),
                        ] {
                            out.push(Handle {
                                kind,
                                at: [p[0], p[1], w.base],
                            });
                        }
                    }
                    if !frame.top {
                        let m = at_wall(&w.wall, w.wall.length() / 2.0, middle(&w.wall));
                        out.push(Handle {
                            kind: HandleKind::Top { wall: *id },
                            at: [m[0], m[1], w.base + w.wall.height],
                        });
                    }
                }
            }
            Some(DOOR | WINDOW | types::WALL_OPENING) => {
                let parts = spatial::get(snapshot, *id).and_then(|o| {
                    let item = Insert::of(snapshot, &o)?;
                    let host = o.header.owner?;
                    Some((item, wall_of(snapshot, host)?))
                });
                if let Some((item, w)) = parts {
                    let (low, high) = w.wall.extent();
                    let z = w.base + item.sill + item.height / 2.0;
                    let side = if item.facing == insert::Facing::Exterior {
                        high + 0.25
                    } else {
                        low - 0.25
                    };
                    let hand = at_wall(&w.wall, item.distance + item.width / 2.0 + 0.2, 0.0);
                    let facing = at_wall(&w.wall, item.distance, side);
                    out.push(Handle {
                        kind: HandleKind::FlipHand(*id),
                        at: [hand[0], hand[1], z],
                    });
                    out.push(Handle {
                        kind: HandleKind::FlipFacing(*id),
                        at: [facing[0], facing[1], z],
                    });
                    out.extend(edge_handles(*id, &item, &w, frame));
                }
            }
            Some(RAMP) => out.extend(ramp_handles(snapshot, *id)),
            // Beside the plan only: there most places lie on each other.
            Some(types::MASS) if !frame.top => {
                if let Some((mass, base)) = mass_of(snapshot, *id) {
                    let grips = mass.grips();
                    out.extend(grips.iter().enumerate().map(|(grip, (p, _))| {
                        let [x, y, z] = mass.bent(*p);
                        Handle {
                            kind: HandleKind::Pull { mass: *id, grip },
                            at: [x, y, z + base],
                        }
                    }));
                }
            }
            Some(types::COLUMN | types::BEAM) => {
                if let Some((ends, upright)) = member_ends(snapshot, *id)
                    && !(upright && frame.top)
                {
                    out.extend(ends.into_iter().enumerate().map(|(end, at)| Handle {
                        kind: HandleKind::MemberEnd { member: *id, end },
                        at,
                    }));
                }
            }
            // The line of a section is drawn in the plans only.
            Some(types::MODEL_VIEW) if frame.top => {
                let cut = archbuilder_model::model_view::settings(snapshot, *id)
                    .filter(archbuilder_model::model_view::ModelView::is_drawing);
                out.extend(cut.iter().flat_map(|v| v.grips()).map(|(grip, p)| Handle {
                    kind: HandleKind::Cut { view: *id, grip },
                    at: [p[0], p[1], 0.0],
                }));
            }
            Some(RAILING) => {
                let derived = spatial::get(snapshot, *id)
                    .and_then(|o| archbuilder_model::railing::Derived::of(snapshot, &o).ok());
                if let Some(d) = derived.filter(|d| d.railing.host.is_none()) {
                    for (k, v) in d.railing.path.iter().enumerate() {
                        out.push(Handle {
                            kind: HandleKind::RailingPoint {
                                railing: *id,
                                vertex: k,
                            },
                            at: [v.point[0], v.point[1], d.base + v.point[2]],
                        });
                    }
                }
            }
            Some(ROOF) => {
                let derived = spatial::get(snapshot, *id)
                    .and_then(|o| archbuilder_model::roof::Derived::of(snapshot, &o).ok());
                if let Some(d) = derived {
                    let f = &d.surface.footprint;
                    let z = d.surface.base;
                    for (k, p) in f.iter().enumerate() {
                        out.push(Handle {
                            kind: HandleKind::RoofVertex {
                                roof: *id,
                                vertex: k,
                            },
                            at: [p[0], p[1], z],
                        });
                        if let Some(q) = f.get((k + 1) % f.len()) {
                            out.push(Handle {
                                kind: HandleKind::RoofEdge { roof: *id, edge: k },
                                at: [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0, z],
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    } else if selection.len() <= PLAN_WALLS
        && selection
            .iter()
            .all(|id| kind_of(snapshot, *id).as_deref() == Some(WALL))
    {
        // The end handles of every wall; walls that meet in a corner share its handle.
        for (id, w) in selection
            .iter()
            .filter_map(|id| Some((*id, wall_of(snapshot, *id)?)))
        {
            for (end, p) in [w.wall.start, w.wall.end].into_iter().enumerate() {
                let at = [p[0], p[1], w.base];
                if !out.iter().any(|h| same_corner(h.at, at)) {
                    out.push(Handle {
                        kind: HandleKind::End { wall: id, end },
                        at,
                    });
                }
            }
        }
    }
    if let Some((_, center, z)) = rotation_of(snapshot, selection) {
        let up = [frame.up[0], frame.up[1]];
        let n = up[0].hypot(up[1]);
        let up = if n > 1.0e-6 {
            [up[0] / n, up[1] / n]
        } else {
            [0.0, 1.0]
        };
        let arm = ROTATE_ARM * frame.px([center[0], center[1], z]);
        out.push(Handle {
            kind: HandleKind::Rotate,
            at: [center[0] + up[0] * arm, center[1] + up[1] * arm, z],
        });
    }
    out
}

/// The places the edges of an opening are held at.
fn edge_handles(id: ObjectId, item: &Insert, w: &W, frame: &Frame) -> Vec<Handle> {
    let (from, to) = item.extent();
    let z = f64::midpoint(item.sill, item.top());
    let mut edges = Vec::new();
    // A wall seen from its end shows both jambs in one place; along an arc they do not go straight.
    let seen =
        axes(&w.wall).is_some_and(|(u, _)| dot3([u[0], u[1], 0.0], frame.forward).abs() < 0.95);
    if seen && !w.wall.is_arc() && item.profile.is_none() {
        edges.extend([(Edge::Start, from, z), (Edge::End, to, z)]);
    }
    if !frame.top && item.profile.is_none() {
        edges.push((Edge::Head, item.distance, item.top()));
        if item.kind != insert::Kind::Door {
            edges.push((Edge::Sill, item.distance, item.sill));
        }
    }
    let place = |(edge, along, up): (Edge, f64, f64)| {
        let p = w.wall.point_at(along);
        let (_, n) = axes(&w.wall).unwrap_or(([1.0, 0.0], [0.0, 1.0]));
        let across = if w.wall.is_arc() {
            0.0
        } else {
            middle(&w.wall)
        };
        Handle {
            kind: HandleKind::Edge { insert: id, edge },
            at: [p[0] + n[0] * across, p[1] + n[1] * across, w.base + up],
        }
    };
    edges.into_iter().map(place).collect()
}

/// An edge of an opening on its way: where it goes, the outline as the ghost and the new size.
fn drag_edge(i: &Input<'_>, at: V2, id: ObjectId, edge: Edge) -> Option<Out> {
    let slide = slide_of(i.snapshot, id)?;
    let host = spatial::get(i.snapshot, id)?.header.owner?;
    let w = wall_of(i.snapshot, host)?;
    let handle = edge_handles(id, &slide.item, &w, &i.frame)
        .into_iter()
        .find(|h| h.kind == HandleKind::Edge { insert: id, edge })?;
    let fine = if i.side.is_some() { i.shift } else { i.free };
    let step = if fine { 0.001 } else { EDGE_STEP };
    let item = &slide.item;
    let (from, to) = item.extent();
    let least = step.max(0.05);
    let (put, size) = if edge.is_jamb() {
        let (u, _) = axes(&w.wall)?;
        let along = match i.ray {
            Some(ray) => {
                let start = if edge == Edge::Start { from } else { to };
                start + along_way(handle.at, [u[0], u[1], 0.0], ray)?
            }
            None => (at[0] - w.wall.start[0]) * u[0] + (at[1] - w.wall.start[1]) * u[1],
        };
        // The width goes in whole steps, not the place of the jamb.
        let wide = if edge == Edge::Start {
            to - along
        } else {
            along - from
        };
        let wide = (wide / step).round().max(1.0) * step;
        let wide = wide.max(least);
        (
            if edge == Edge::Start {
                to - wide
            } else {
                from + wide
            },
            wide,
        )
    } else {
        let z = i
            .side
            .or_else(|| height_on([handle.at[0], handle.at[1]], i.ray?))?
            - w.base;
        let z = (z / step).round() * step;
        if edge == Edge::Head {
            let z = z.max(item.sill + least);
            (z, z - item.sill)
        } else {
            let z = z.clamp(0.0, (item.top() - least).max(0.0));
            (z, z)
        }
    };
    let moved = item.with_edge(edge, put);
    let changed = |a: f64, b: f64| (a - b).abs() > 1.0e-9;
    let ghost = Slide {
        item: moved,
        ..slide.clone()
    };
    let mut label = handle.at;
    if edge.is_jamb() {
        let p = at_wall(&w.wall, put, middle(&w.wall));
        (label[0], label[1]) = (p[0], p[1]);
    } else {
        label[2] = w.base + put;
    }
    Some(Out {
        height: put,
        valid: changed(moved.width, item.width)
            || changed(moved.height, item.height)
            || changed(moved.sill, item.sill),
        ghost: ghost.outline(moved.distance),
        label: Some((
            Point3::new(label[0], label[1], label[2]),
            length_text(size, i.unit, i.separator),
        )),
        ..Out::default()
    })
}

/// The handles that can be taken in a section or elevation: the tops of walls and the edges of
/// doors, windows and openings.
fn side_handles(snapshot: &Snapshot, selection: &[ObjectId], frame: &Frame) -> Vec<Handle> {
    let mut found = handles(snapshot, selection, frame);
    found.retain(|h| matches!(h.kind, HandleKind::Top { .. } | HandleKind::Edge { .. }));
    found
}

fn same_corner(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 1.0e-6)
}

/// The other selected walls with an end at the corner `end` of `wall`.
fn corner_mates(
    snapshot: &Snapshot,
    selection: &[ObjectId],
    wall: ObjectId,
    end: usize,
) -> Vec<ObjectId> {
    let ends = |id: ObjectId| {
        wall_of(snapshot, id).map(|w| [w.wall.start, w.wall.end].map(|p| [p[0], p[1], w.base]))
    };
    let Some(at) = ends(wall).map(|e| e[end.min(1)]) else {
        return Vec::new();
    };
    let meets = |id| ends(id).is_some_and(|e| e.iter().any(|p| same_corner(*p, at)));
    selection
        .iter()
        .copied()
        .filter(|id| *id != wall && meets(*id))
        .collect()
}

/// The marker of what a drag snapped to, where its name says all there is to say. Beside the
/// grabbed part of a move the application's label names both.
fn drag_marker(d: &Drag) -> Option<ProductOverlay> {
    let (kind, at) = d
        .out
        .snap
        .filter(|(kind, _)| d.out.grab.is_none() && kind.said_by_marker())?;
    Some(ProductOverlay::Snap {
        kind: kind.marker()?,
        at: p3(at, d.z),
    })
}

/// `text` in lines of about 45 characters, so that a reason at the pointer stays in the view.
pub(crate) fn wrapped(text: &str) -> String {
    let mut out = String::new();
    let mut line = 0;
    for word in text.split(' ') {
        let n = word.chars().count();
        if line > 0 && line + 1 + n > 45 {
            out.push('\n');
            line = 0;
        } else if !out.is_empty() {
            out.push(' ');
            line += 1;
        }
        out.push_str(word);
        line += n;
    }
    out
}

/// A drag of the end handle `end` of `wall`, with the other selected walls of its corner.
fn end_drag(i: &Input<'_>, wall: ObjectId, end: usize) -> What {
    let mut with = corner_mates(i.snapshot, i.selection, wall, end);
    let run_on = run_on(i.snapshot, wall, end, &with);
    if run_on.is_some() {
        with.clear();
    }
    What::End {
        wall,
        end,
        with,
        run_on,
    }
}

/// The one other wall at the corner `end` of `wall` (`mates`) when both are straight and run on
/// in one line, with its end there.
fn run_on(
    snapshot: &Snapshot,
    wall: ObjectId,
    end: usize,
    mates: &[ObjectId],
) -> Option<(ObjectId, usize)> {
    let [other] = mates else { return None };
    let straight = |id| wall_of(snapshot, id).filter(|w| !w.wall.is_arc());
    let (a, b) = (straight(wall)?.wall, straight(*other)?.wall);
    let at = [a.start, a.end][end.min(1)];
    let k = usize::from(dist2(b.end, at) < dist2(b.start, at));
    let u = [a.start, a.end][1 - end.min(1)];
    let v = [b.start, b.end][1 - k];
    let (u, v) = ([u[0] - at[0], u[1] - at[1]], [v[0] - at[0], v[1] - at[1]]);
    // Opposite ways from the shared point, within what a split leaves of rounding.
    let straight_on = u[0] * v[0] + u[1] * v[1] < 0.0
        && (u[0] * v[1] - u[1] * v[0]).abs() < 1.0e-6 * u[0].hypot(u[1]) * v[0].hypot(v[1]);
    straight_on.then_some((*other, k))
}

/// Whether `at` lies from the end `end` of a straight wall toward its other end.
fn goes_into(snapshot: &Snapshot, (wall, end): (ObjectId, usize), at: V2) -> bool {
    wall_of(snapshot, wall).is_some_and(|w| {
        let p = [w.wall.start, w.wall.end];
        let (from, far) = (p[end.min(1)], p[1 - end.min(1)]);
        (at[0] - from[0]) * (far[0] - from[0]) + (at[1] - from[1]) * (far[1] - from[1]) > 0.0
    })
}

/// The elements under the pointer, topmost first. In the 3D view walls, doors, windows, columns
/// and furniture are met by the view ray; of the other kinds only the selected ones are looked
/// for, since the viewport picks the rest itself.
fn under(i: &Input<'_>) -> Vec<ObjectId> {
    let mut found = elements_under(i);
    // Datum lines are overlays or bare planes: neither the drawing nor the meshes meet them.
    for id in i.selection.iter().copied().take(MAX_WALLS) {
        if (datum_under(i, id) || area_under(i, id)) && !found.contains(&id) {
            found.push(id);
        }
    }
    found
}

/// `selection` without what the view does not show (`unseen`, sorted): nothing of that is
/// measured, has a handle or is grabbed there.
fn shown(selection: &[ObjectId], unseen: &[ObjectId]) -> Vec<ObjectId> {
    selection
        .iter()
        .copied()
        .filter(|id| unseen.binary_search(id).is_err())
        .collect()
}

/// The turn by the rotation handle of the `seen` part of `selection`: around that handle's center,
/// of the whole selection.
fn turning(snapshot: &Snapshot, selection: &[ObjectId], seen: &[ObjectId]) -> Option<What> {
    let (_, center, _) = rotation_of(snapshot, seen)?;
    let (objects, ..) = rotation_of(snapshot, selection)?;
    Some(What::Rotate { objects, center })
}

/// Whether the pointer is inside the outline of the area element `id` in a plan view: its drawing
/// may hold only the edges, or, for a ceiling over the cut plane, nothing.
fn area_under(i: &Input<'_>, id: ObjectId) -> bool {
    let Some(at) = i.at.filter(|_| i.plan.is_some() && i.ray.is_some()) else {
        return false;
    };
    if !picked_last(i.snapshot, id) || kind_of(i.snapshot, id).as_deref() == Some(ROOM) {
        return false;
    }
    let lines = archbuilder_model::pick::outline(i.snapshot, &[], id);
    lines.iter().any(|ring| {
        let points: Vec<V2> = ring.iter().map(|p| [p[0], p[1]]).collect();
        ring.len() > 3
            && ring.first() == ring.last()
            && archbuilder_model::floor::Boundary::polygons(vec![points]).contains(at)
    })
}

/// Whether the pointer is on the line of the datum `id`, or in a model view on the outline of its
/// plane.
fn datum_under(i: &Input<'_>, id: ObjectId) -> bool {
    let datum = |k: &str| k == types::GRID || k == types::REFERENCE_PLANE;
    let Some(object) =
        spatial::get(i.snapshot, id).filter(|_| kind_of(i.snapshot, id).is_some_and(|k| datum(&k)))
    else {
        return false;
    };
    let line = Grid::from_values(&object.values)
        .map(|g| g.polyline())
        .or_else(|| RefPlane::from_values(&object.values).map(|r| r.line().to_vec()));
    let (Some(line), Some(at)) = (line, i.at) else {
        return false;
    };
    let reach = (HIT_PIXELS * i.frame.px([at[0], at[1], 0.0])).min(0.5);
    let segments = || {
        line.windows(2)
            .filter_map(|w| Some((*w.first()?, *w.get(1)?)))
    };
    if segments().any(|(a, b)| {
        let (v, p) = ([b[0] - a[0], b[1] - a[1]], [at[0] - a[0], at[1] - a[1]]);
        let t = ((p[0] * v[0] + p[1] * v[1]) / (v[0] * v[0] + v[1] * v[1])).clamp(0.0, 1.0);
        (p[0] - v[0] * t).hypot(p[1] - v[1] * t) <= reach
    }) {
        return true;
    }
    let Some(ray) = i.ray.filter(|_| i.plan.is_none()) else {
        return false;
    };
    let (low, high) = archbuilder_model::datum::grid_extent(i.snapshot, &object);
    segments().any(|(a, b)| {
        [low, high]
            .into_iter()
            .any(|z| ray_distance(ray, [a[0], a[1], z], [b[0], b[1], z]) <= reach)
    })
}

/// The distance between the view ray and the segment from `a` to `b`.
fn ray_distance((o, d): (V3, V3), a: V3, b: V3) -> f64 {
    let (e, r) = (sub3(b, a), sub3(a, o));
    let (dd, de, ee) = (dot3(d, d), dot3(d, e), dot3(e, e));
    let denominator = dd * ee - de * de;
    // Where on the segment the two come closest; its start when they are parallel.
    let s = if denominator > 1.0e-12 {
        ((de * dot3(d, r) - dd * dot3(e, r)) / denominator).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let p = [a[0] + e[0] * s, a[1] + e[1] * s, a[2] + e[2] * s];
    let t = dot3(d, sub3(p, o)) / dd.max(1.0e-12);
    let gap = sub3(p, [o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t]);
    dot3(gap, gap).sqrt()
}

/// What the drawing or the view ray meets under the pointer, topmost first.
fn elements_under(i: &Input<'_>) -> Vec<ObjectId> {
    if let Some(candidates) = i.plan {
        return candidates
            .iter()
            .copied()
            .filter(|id| kind_of(i.snapshot, *id).is_some_and(|k| types::is_element(&k)))
            .collect();
    }
    let Some(ray) = i.ray else {
        return Vec::new();
    };
    let (o, d) = ray;
    let aperture =
        i.at.map_or(0.0, |a| HIT_PIXELS * i.frame.px([a[0], a[1], 0.0]));
    let a = aperture.min(0.5);
    let mut hits: Vec<(f64, ObjectId)> = Vec::new();
    for object in spatial::objects(i.snapshot, WALL).iter().take(MAX_WALLS) {
        let Some(w) = wall_of(i.snapshot, object.id) else {
            continue;
        };
        let Some((u, n)) = axes(&w.wall) else {
            continue;
        };
        let rel = sub3(o, [w.wall.start[0], w.wall.start[1], 0.0]);
        let local_o = [
            dot3(rel, [u[0], u[1], 0.0]),
            dot3(rel, [n[0], n[1], 0.0]),
            o[2],
        ];
        let local_d = [dot3(d, [u[0], u[1], 0.0]), dot3(d, [n[0], n[1], 0.0]), d[2]];
        let (low, high) = w.wall.extent();
        let min = [-a, low - a, w.base];
        let max = [w.wall.length() + a, high + a, w.base + w.wall.height];
        if let Some(t) = insert::enters(local_o, local_d, min, max) {
            hits.push((t, object.id));
        }
    }
    // shortcut: a selected element of another kind is met by the box around its outline; pick its
    // mesh when the viewport offers that to a product.
    let selected = i.selection.iter().copied().filter(|id| {
        kind_of(i.snapshot, *id).is_some_and(|k| types::is_element(&k) && k != WALL && k != ROOM)
    });
    // Compact kinds hide what is behind them whether selected or not.
    let compact = [types::COLUMN, types::FAMILY_INSERT]
        .into_iter()
        .flat_map(|key| spatial::objects(i.snapshot, key))
        .map(|object| object.id);
    for id in selected.take(MAX_WALLS).chain(compact.take(MAX_WALLS)) {
        if let Some((lo, hi)) = drawn_box(i.snapshot, id)
            && let Some(t) = insert::enters(o, d, lo.map(|v| v - a), hi.map(|v| v + a))
        {
            hits.push((t, id));
        }
    }
    // An opening lies where its wall is met: just before it, behind what stands in front.
    if let Some(id) = insert::pick(i.snapshot, ray) {
        let host = spatial::get(i.snapshot, id).and_then(|o| o.header.owner);
        let t = hits
            .iter()
            .find(|(_, hit)| Some(*hit) == host)
            .map_or(0.0, |(t, _)| *t);
        hits.push((t - 1.0e-9, id));
    }
    hits.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut found: Vec<ObjectId> = hits.into_iter().map(|(_, id)| id).collect();
    if let Some(at) = i.at {
        let selected = i.selection.iter().copied().collect();
        found.extend(archbuilder_model::pick::stack_of(
            i.snapshot,
            &[],
            at,
            aperture,
            Some(ray),
            Some(&selected),
        ));
    }
    found
}

/// The selected element a press-drag takes hold of: the topmost element when it is selected.
/// In a drawing areas are picked last, so where only areas lie, any selected one counts; in the 3D
/// view the nearest on the view ray is the topmost. `None` leaves the press to the rubber band.
#[must_use]
pub fn grabbed(i: &Input<'_>) -> Option<ObjectId> {
    if i.selection.is_empty() {
        return None;
    }
    let found = under(i);
    let selected = |id: &ObjectId| i.selection.contains(id);
    let topmost = |id: &&ObjectId| i.plan.is_none() || !picked_last(i.snapshot, **id);
    match found.iter().find(topmost) {
        Some(top) => selected(top).then_some(*top),
        None => found.into_iter().find(selected),
    }
}

/// The preview of `objects` dragged in a section or elevation, from the press at `start` and the
/// elevation `from` to `at` and `z`: up and down in whole steps of where the first one `stands`,
/// and along the view when they go `along`. A drag that is nearly level or upright is made so.
fn lift_drag(
    i: &Input<'_>,
    start: V2,
    (at, z): (V2, f64),
    (objects, along, from, stands): (&[ObjectId], Along, f64, f64),
    out: &mut Out,
) {
    let step = if i.shift { 0.001 } else { HEIGHT_STEP };
    let (mut far, mut up) = ([at[0] - start[0], at[1] - start[1]], z - from);
    let level = far[0].hypot(far[1]);
    // How much more of the one way than of the other leaves the other out.
    let share = if along == Along::Both { 0.25 } else { 1.0 };
    if along == Along::Never || level < share * up.abs() {
        far = [0.0, 0.0];
    } else if up.abs() <= share * level {
        up = 0.0;
    }
    if up != 0.0 {
        up = ((stands + up) / step).round() * step - stands;
    }
    let single = match objects {
        [one] if is_insert(i.snapshot, *one) => slide_of(i.snapshot, *one),
        _ => None,
    };
    if let Some(mut slide) = single {
        let distance = if far == [0.0, 0.0] {
            slide.item.distance
        } else {
            slide.distance_after(far)
        };
        out.delta = slide.displacement_to(distance);
        slide.item.sill += up;
        out.ghost = slide.outline(distance);
    } else {
        let long = far[0].hypot(far[1]);
        let whole = (long / step).round() * step;
        out.delta = far.map(|v| if long > 0.0 { v / long * whole } else { 0.0 });
        let right = i.frame.right;
        for id in objects.iter().take(MAX_DRAWN) {
            let level = spatial::get(i.snapshot, *id)
                .filter(|_| kind_of(i.snapshot, *id).as_deref() == Some(types::LEVEL))
                .and_then(|o| types::meters(&o.values, types::level::ELEVATION));
            let (lo, hi) = match (level, drawn_box(i.snapshot, *id)) {
                // A level runs across the whole view.
                (Some(z), _) => (
                    [start[0] - 500.0 * right[0], start[1] - 500.0 * right[1], z],
                    [start[0] + 500.0 * right[0], start[1] + 500.0 * right[1], z],
                ),
                (None, Some(found)) => found,
                (None, None) => continue,
            };
            let [x, y] = out.delta;
            let corner = |p: V3, z: f64| Point3::new(p[0] + x, p[1] + y, z + up);
            out.ghost.push(ProductOverlay::Path {
                points: vec![
                    corner(lo, lo[2]),
                    corner(hi, lo[2]),
                    corner(hi, hi[2]),
                    corner(lo, hi[2]),
                    corner(lo, lo[2]),
                ],
                dashed: true,
            });
        }
    }
    out.height = up;
    let moved = out.delta[0].hypot(out.delta[1]);
    out.valid = moved > 1.0e-9 || up.abs() > 1.0e-9;
    let said = |v: f64| length_text(v, i.unit, i.separator);
    let text = if moved > 1.0e-9 && up != 0.0 {
        format!("↔ {}  ↕ {}", said(moved), said(up))
    } else if up == 0.0 {
        said(moved)
    } else {
        said(up)
    };
    out.label = Some((p3(at, z), text));
}

/// The preview of a dragged wall end: what the plan of the gesture leaves.
fn drag_wall_end(drag: &Drag, i: &Input<'_>, at: V2, held: &[ObjectId], end: usize) -> Option<Out> {
    let snapshot = i.snapshot;
    let wall = *held.first()?;
    let mut out = Out::default();
    let w = wall_of(snapshot, wall)?;
    let scene = level_scene(i, held, held, at);
    let fixed = if end == 0 { w.wall.end } else { w.wall.start };
    // Shift keeps the direction the preview has.
    let keep = (i.shift && drag.out.valid).then_some(drag.out.to);
    let hit = land(i, &scene, at, Some(fixed), keep, true);
    let to = hit.as_ref().map_or(at, |h| h.point);
    out.to = to;
    out.guides = hit.as_ref().map_or_else(Vec::new, |h| h.guides.clone());
    out.snap = hit.as_ref().map(|h| (h.kind, h.point));
    out.valid = dist2(to, fixed) > types::MIN_WALL_LENGTH;
    let plan = archbuilder_commands::meet::plan(
        snapshot,
        &Request {
            held,
            gesture: Gesture::End { end, to },
            toggled: drag.toggled,
        },
    );
    let planned = plan
        .as_ref()
        .ok()
        .and_then(|p| p.changes.iter().find(|c| c.wall == wall).map(|c| c.new));
    // Where it cannot be done, the wall is still drawn where it was asked to be.
    let moved = planned.unwrap_or_else(|| {
        w.wall.end_slid(end, to).unwrap_or(if end == 0 {
            Wall {
                start: to,
                ..w.wall
            }
        } else {
            Wall { end: to, ..w.wall }
        })
    });
    let mut walls = vec![moved];
    if let Ok(plan) = &plan {
        walls.extend(
            plan.changes
                .iter()
                .filter(|c| c.wall != wall)
                .map(|c| c.new),
        );
        let mut tinted = followers(plan);
        tinted.extend_from_slice(held);
        out.origin = originals(snapshot, &tinted, drag.z);
        out.chip = chip(plan, true, drag.toggled, p3(at, drag.z), &i.frame);
    }
    out.ghost = walls
        .iter()
        .map(|wall| {
            let f = wall.plain_outline();
            ProductOverlay::Path {
                points: f.iter().chain(f.first()).map(|p| p3(*p, w.base)).collect(),
                dashed: true,
            }
        })
        .collect();
    if let Ok(plan) = &plan {
        out.ghost.extend(corner_marks(plan, drag.z, &i.frame));
    }
    out.unplanned = plan.err().map(|e| std::sync::Arc::new(e.into()));
    if let Some(arc) = moved.arc() {
        out.arc = Some([arc.radius, arc.sweep.abs(), moved.length()]);
        out.label = Some((p3(to, drag.z), String::new()));
    } else {
        let (dx, dy) = (to[0] - fixed[0], to[1] - fixed[1]);
        out.label = Some((
            p3(to, drag.z),
            format!(
                "{}  {}",
                length_text(dist2(to, fixed), i.unit, i.separator),
                i.unit.angle_text(dy.atan2(dx), i.separator)
            ),
        ));
    }
    Some(out)
}

/// The preview of a dragged middle handle: the arc through both ends and the pointer.
fn drag_bulge(drag: &Drag, i: &Input<'_>, at: V2, wall: ObjectId) -> Option<Out> {
    let snapshot = i.snapshot;
    let mut out = Out::default();
    let w = wall_of(snapshot, wall)?;
    let scene = level_scene(i, &[wall], &[wall], at);
    let hit = land(i, &scene, at, None, None, false);
    let to = hit.as_ref().map_or(at, |h| h.point);
    out.to = to;
    out.snap = hit.as_ref().map(|h| (h.kind, h.point));
    let mut tinted = vec![wall];
    let bulge = archbuilder_model::sketch::bulge_through(w.wall.start, to, w.wall.end);
    out.valid = bulge.is_some();
    if let Some(bulge) = bulge {
        let moved = Wall { bulge, ..w.wall };
        let plan = archbuilder_commands::meet::plan(
            snapshot,
            &Request {
                held: &[wall],
                gesture: Gesture::Bulge(bulge),
                toggled: false,
            },
        );
        // Where it cannot be done, the wall is still drawn where it was asked to be.
        let mut walls = vec![moved];
        if let Ok(plan) = &plan {
            let follow = plan.changes.iter().filter(|c| c.wall != wall);
            walls.extend(follow.map(|c| c.new));
            tinted.extend(followers(plan));
        }
        out.ghost = walls
            .iter()
            .map(|wall| {
                let f = wall.plain_outline();
                ProductOverlay::Path {
                    points: f.iter().chain(f.first()).map(|p| p3(*p, w.base)).collect(),
                    dashed: true,
                }
            })
            .collect();
        if let Ok(plan) = &plan {
            out.ghost.extend(corner_marks(plan, drag.z, &i.frame));
        }
        out.unplanned = plan.err().map(|e| std::sync::Arc::new(e.into()));
        out.arc = moved
            .arc()
            .map(|arc| [arc.radius, arc.sweep.abs(), moved.length()]);
        out.label = Some((p3(to, drag.z), String::new()));
    }
    out.origin = originals(snapshot, &tinted, drag.z);
    Some(out)
}

/// The walls a plan changes that are not held.
fn followers(plan: &Plan) -> Vec<ObjectId> {
    plan.changes
        .iter()
        .filter(|c| !c.held)
        .map(|c| c.wall)
        .collect()
}

/// A square at each corner the gesture opens (warning) or closes.
fn corner_marks(plan: &Plan, z: f64, frame: &Frame) -> Vec<ProductOverlay> {
    let r = HANDLE_HALF + 2.0;
    plan.corners
        .iter()
        .map(|corner| {
            let points = [[-r, -r], [r, -r], [r, r], [-r, r], [-r, -r]]
                .iter()
                .map(|[x, y]| frame.shifted([corner.at[0], corner.at[1], z], *x, *y))
                .collect();
            let color = if corner.opens {
                OverlayColor::Warning
            } else {
                OverlayColor::Accent
            };
            ProductOverlay::Path {
                points,
                dashed: false,
            }
            .colored(color)
        })
        .collect()
}

/// The chip of a gesture: none while nothing is attached.
fn chip(plan: &Plan, end_drag: bool, toggled: bool, at: Point3, frame: &Frame) -> Option<Chip> {
    (toggled || plan.follows() > 0 || !plan.corners.is_empty()).then(|| Chip {
        follows: plan.follows(),
        opens: plan.opens(),
        pinned: plan
            .corners
            .iter()
            .any(|c| c.kept == Some(archbuilder_commands::meet::Kept::Pinned)),
        end_drag,
        toggled,
        // Below the pointer, clear of the distance beside it.
        at: frame.shifted([at.x, at.y, at.z], 0.0, -CHIP_PIXELS),
    })
}

/// The scene of the storey `objects` are on, without `exclude`, what is moved and what the view
/// does not show.
fn level_scene(i: &Input<'_>, objects: &[ObjectId], exclude: &[ObjectId], at: V2) -> snap::Scene {
    let snapshot = i.snapshot;
    // What is moved does not attract itself.
    let mut unseen: Vec<ObjectId> = [objects, exclude, i.session.unseen].concat();
    unseen.sort_unstable();
    let mut scene = storey_for(snapshot, objects)
        .map(|(storey, _)| snap::Scene::of_storey(snapshot, storey, &unseen, at, Some(i.frame.ppu)))
        .unwrap_or_default();
    scene.ends.push([0.0, 0.0]);
    scene
}

/// `z` at the elevation of a storey or a level close to it, else in steps of [`HEIGHT_STEP`].
fn near_level(snapshot: &Snapshot, z: f64) -> f64 {
    const NEAR: f64 = 0.15;
    let storeys = spatial::objects(snapshot, types::STOREY);
    let levels = spatial::objects(snapshot, types::LEVEL);
    storeys
        .iter()
        .map(|s| spatial::storey_elevation(snapshot, s))
        .chain(
            levels
                .iter()
                .filter_map(|l| types::meters(&l.values, types::level::ELEVATION)),
        )
        .filter(|e| (e - z).abs() < NEAR)
        .min_by(|a, b| (a - z).abs().total_cmp(&(b - z).abs()))
        .unwrap_or_else(|| (z / HEIGHT_STEP).round() * HEIGHT_STEP)
}

/// Where a dragged point lands on `scene`; none while snapping is off.
fn land(
    i: &Input<'_>,
    scene: &snap::Scene,
    at: V2,
    from: Option<V2>,
    keep: Option<V2>,
    axis_end: bool,
) -> Option<snap::Snapped> {
    if i.free {
        return None;
    }
    let tracked: Vec<V2> = from
        .into_iter()
        .chain(i.session.rested.iter().copied())
        .collect();
    let mut input = scene.input(at, Some(i.frame.ppu), from);
    i.session.apply(&mut input);
    input.tracked = &tracked;
    input.keep = keep;
    input.axis_end = axis_end;
    snap::snap(&input)
}

/// The part of a moved element that a press takes hold of: what snaps during the move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grab {
    /// A wall's end.
    End,
    /// A corner.
    Corner,
    /// A face or an edge.
    Face,
    /// A wall's center line.
    Line,
    /// The center of what is dragged.
    Center,
}

impl Grab {
    /// The message of its short name.
    #[must_use]
    pub fn name(self) -> snap::Name {
        match self {
            Self::End => snap::Name {
                message_id: "ab-snap-end",
            },
            Self::Corner => snap::Name {
                message_id: "ab-snap-corner",
            },
            Self::Face => snap::Name {
                message_id: "ab-grab-face",
            },
            Self::Line => snap::Name {
                message_id: "ab-grab-line",
            },
            Self::Center => snap::Name {
                message_id: "ab-snap-center",
            },
        }
    }
}

/// The nearest end or corner within `reach` of the press, else the nearest face, else the center
/// line, else the center.
fn grabbed_part(snapshot: &Snapshot, objects: &[ObjectId], at: V2, reach: f64) -> (Grab, V2) {
    let (mut points, mut faces, mut axes) = (Vec::new(), Vec::new(), Vec::new());
    for id in objects.iter().take(MAX_GHOSTS) {
        if let Some(wall) = spatial::get(snapshot, *id).and_then(|o| Wall::from_values(&o.values)) {
            points.extend([wall.start, wall.end].map(|p| (Grab::End, p)));
            let ring = wall.plain_outline();
            points.extend(ring.iter().map(|p| (Grab::Corner, *p)));
            faces.extend(
                ring.iter()
                    .zip(ring.iter().cycle().skip(1))
                    .map(|(a, b)| [*a, *b]),
            );
            axes.push(wall);
        } else {
            for line in archbuilder_model::pick::outline(snapshot, &[], *id) {
                points.extend(line.iter().map(|p| (Grab::Corner, [p[0], p[1]])));
                faces.extend(line.windows(2).filter_map(|w| match w {
                    [a, b] => Some([[a[0], a[1]], [b[0], b[1]]]),
                    _ => None,
                }));
            }
        }
    }
    let nearest = |of: Vec<(Grab, V2)>| {
        of.into_iter()
            .filter(|(_, p)| dist2(*p, at) <= reach)
            .min_by(|a, b| dist2(a.1, at).total_cmp(&dist2(b.1, at)))
    };
    let on_segment = |[a, b]: [V2; 2]| {
        let d = [b[0] - a[0], b[1] - a[1]];
        let len2 = d[0] * d[0] + d[1] * d[1];
        let t = ((at[0] - a[0]) * d[0] + (at[1] - a[1]) * d[1]) / len2;
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        [a[0] + d[0] * t, a[1] + d[1] * t]
    };
    // The middle of the plan box: outlines repeat points, so an average would lean.
    let center = || {
        let first = points.first()?.1;
        let (low, high) = points.iter().fold((first, first), |(low, high), (_, p)| {
            (
                [low[0].min(p[0]), low[1].min(p[1])],
                [high[0].max(p[0]), high[1].max(p[1])],
            )
        });
        Some((
            Grab::Center,
            [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0],
        ))
    };
    nearest(points.clone())
        .or_else(|| nearest(faces.iter().map(|s| (Grab::Face, on_segment(*s))).collect()))
        .or_else(|| {
            nearest(
                axes.iter()
                    .map(|w| (Grab::Line, w.point_at(w.distance_of(at))))
                    .collect(),
            )
        })
        .or_else(center)
        .unwrap_or((Grab::Center, at))
}

/// The outlines of what a motion would leave, dashed: the walls as they would stand (neighbors
/// that keep a join included) and every other element moved, the doors and windows of a moved
/// wall with it.
fn ghost(
    snapshot: &Snapshot,
    objects: &[ObjectId],
    xf: &Xform,
    z: f64,
    // The walls as the command leaves them; none for a copy, whose walls only move.
    planned: Option<&[Wall]>,
) -> Vec<ProductOverlay> {
    let dashed = |points: Vec<Point3>| ProductOverlay::Path {
        points,
        dashed: true,
    };
    let moved = |id: ObjectId| {
        archbuilder_model::pick::outline(snapshot, &[], id)
            .into_iter()
            .map(|line| {
                dashed(
                    line.iter()
                        .map(|p| p3(xf.point([p[0], p[1]]), p[2]))
                        .collect(),
                )
            })
            .collect::<Vec<_>>()
    };
    let closed = |points: &[V2]| {
        dashed(
            points
                .iter()
                .chain(points.first())
                .map(|p| p3(*p, z))
                .collect(),
        )
    };
    let mut out = Vec::new();
    for wall in planned.unwrap_or_default().iter().take(MAX_DRAWN) {
        out.push(closed(&wall.plain_outline()));
    }
    // Dashes are costly to draw: past the cap, one box stands for the whole selection.
    if objects.len() > MAX_DRAWN
        && let Some((lo, hi)) = plan_box(snapshot, objects)
    {
        let corners = [lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]].map(|p| xf.point(p));
        out.push(closed(&corners));
    }
    for id in objects.iter().take(MAX_DRAWN) {
        let Some(object) = spatial::get(snapshot, *id) else {
            continue;
        };
        if let Some(wall) = Wall::from_values(&object.values) {
            if planned.is_none() {
                let points: Vec<V2> = wall.plain_outline().iter().map(|p| xf.point(*p)).collect();
                out.push(closed(&points));
            }
            for (insert, _) in insert::hosted(snapshot, *id) {
                out.extend(moved(insert.id));
            }
        } else if !hosted_railing(snapshot, &object) {
            out.extend(moved(*id));
        }
    }
    out
}

/// Whether `object` is a railing that follows a stair, ramp or floor and does not move alone.
fn hosted_railing(snapshot: &Snapshot, object: &arc_doc::Object) -> bool {
    kind_of(snapshot, object.id).as_deref() == Some(RAILING)
        && archbuilder_model::railing::Railing::from_values(&object.values)
            .is_some_and(|r| r.host.is_some())
}

/// The present outlines of `objects`, tinted.
fn originals(snapshot: &Snapshot, objects: &[ObjectId], z: f64) -> Vec<ProductOverlay> {
    let mut out = Vec::new();
    for id in objects.iter().take(MAX_DRAWN) {
        let wall = spatial::get(snapshot, *id).and_then(|o| Wall::from_values(&o.values));
        let rings: Vec<Vec<Point3>> = match wall {
            Some(w) => vec![w.plain_outline().iter().map(|p| p3(*p, z)).collect()],
            None => archbuilder_model::pick::outline(snapshot, &[], *id)
                .into_iter()
                .map(|l| l.iter().map(|p| Point3::new(p[0], p[1], p[2])).collect())
                .collect(),
        };
        for ring in rings {
            if ring.len() > 2 {
                out.push(ProductOverlay::Fill { rings: vec![ring] }.colored(OverlayColor::Muted));
            }
        }
    }
    out
}

/// The plan box of a set of elements.
fn plan_box(snapshot: &Snapshot, ids: &[ObjectId]) -> Option<(V2, V2)> {
    let mut all: Option<(V2, V2)> = None;
    for id in ids.iter().take(MAX_GHOSTS) {
        let wall = spatial::get(snapshot, *id).and_then(|o| Wall::from_values(&o.values));
        let points: Vec<V2> = match wall {
            Some(w) => w.plain_outline(),
            None => archbuilder_model::pick::outline(snapshot, &[], *id)
                .into_iter()
                .flatten()
                .map(|p| [p[0], p[1]])
                .collect(),
        };
        for p in points {
            let (lo, hi) = all.get_or_insert((p, p));
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    all
}

/// The nearest wall face beyond the box `lo`–`hi` in each plan axis: the two ends of the gap,
/// for the walls square to the axes that overlap the box sideways.
#[must_use]
pub fn clearances(lo: [f64; 2], hi: [f64; 2], walls: &[Vec<[f64; 2]>]) -> Vec<[[f64; 2]; 2]> {
    let mut out = Vec::new();
    for axis in 0..2 {
        let other = 1 - axis;
        let mut best: Option<(f64, f64, f64)> = None;
        for outline in walls.iter().take(MAX_WALLS) {
            // A face is an edge that runs across the axis and beside the box.
            for (p, q) in outline.iter().zip(outline.iter().cycle().skip(1)) {
                if (p[axis] - q[axis]).abs() > PARALLEL * (p[other] - q[other]).abs() {
                    continue;
                }
                let (from, to) = (p[other].min(q[other]), p[other].max(q[other]));
                let (from, to) = (from.max(lo[other]), to.min(hi[other]));
                if to - from < MIN_OVERLAP {
                    continue;
                }
                let face = (p[axis] + q[axis]) / 2.0;
                for (edge, gap) in [(lo[axis], lo[axis] - face), (hi[axis], face - hi[axis])] {
                    if gap > 1.0e-6 && best.is_none_or(|(g, _, _)| gap < g) {
                        best = Some((gap, edge, face));
                    }
                }
            }
        }
        if let Some((_, edge, face)) = best {
            let across = (lo[other] + hi[other]) / 2.0;
            let mut a = [across; 2];
            let mut b = [across; 2];
            a[axis] = edge;
            b[axis] = face;
            out.push([a, b]);
        }
    }
    out
}

/// The derived footprint of a roof.
fn roof_footprint(snapshot: &Snapshot, roof: ObjectId) -> Option<Vec<V2>> {
    let object = spatial::get(snapshot, roof)?;
    archbuilder_model::roof::Roof::from_values(&object.values)?.footprint_in(snapshot)
}

/// A footprint as it would be, dashed.
fn roof_ghost(points: &[V2], z: f64) -> ProductOverlay {
    ProductOverlay::Path {
        points: points
            .iter()
            .chain(points.first())
            .map(|p| p3(*p, z))
            .collect(),
        dashed: true,
    }
}

/// The section line `view` with its place `grip` dragged to `at`.
fn cut_drag(i: &Input<'_>, z: f64, (view, grip): (ObjectId, Grip), at: V2, out: &mut Out) {
    let snapshot = i.snapshot;
    let Some(old) = archbuilder_model::model_view::settings(snapshot, view) else {
        return;
    };
    let free = matches!(grip, Grip::Start | Grip::End);
    let scene = level_scene(i, &[], &[], at);
    let hit = land(i, &scene, at, None, None, false).filter(|_| free);
    let to = hit.as_ref().map_or(at, |h| h.point);
    out.to = to;
    out.snap = hit.as_ref().map(|h| (h.kind, h.point));
    let new = old.regripped(grip, to);
    out.valid = new.is_some();
    if let Some((points, depth)) = new {
        out.height = depth;
        if grip == Grip::Depth {
            let text = length_text(depth, i.unit, i.separator);
            out.label = Some((p3(to, z), text));
        }
        out.ghost = vec![path_ghost(&points, z)];
        out.path = points;
    }
}

/// The distances from what is dragged, at its new place, to the nearest faces of the walls that
/// do not follow it.
fn live_distances(
    snapshot: &Snapshot,
    objects: &[ObjectId],
    follow: &[ObjectId],
    delta: V2,
    z: f64,
    i: &Input<'_>,
) -> Vec<ProductOverlay> {
    let Some((lo, hi)) = plan_box(snapshot, objects) else {
        return Vec::new();
    };
    let Some((storey, _)) = storey_for(snapshot, objects) else {
        return Vec::new();
    };
    let walls: Vec<Vec<V2>> = spatial::walls(snapshot, storey)
        .iter()
        .take(MAX_WALLS)
        .filter(|o| !objects.contains(&o.id) && !follow.contains(&o.id))
        .filter_map(|o| Wall::from_values(&o.values))
        .map(|w| w.plain_outline())
        .collect();
    let moved = |p: V2| [p[0] + delta[0], p[1] + delta[1]];
    let mut out = Vec::new();
    for [a, b] in clearances(moved(lo), moved(hi), &walls) {
        out.push(
            ProductOverlay::Line {
                from: p3(a, z),
                to: p3(b, z),
            }
            .colored(OverlayColor::Muted),
        );
        out.push(
            ProductOverlay::Label {
                at: p3([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0], z),
                text: length_text(dist2(a, b), i.unit, i.separator),
            }
            .colored(OverlayColor::Accent),
        );
    }
    out
}

/// A door or window sliding along its wall: the range its center may take.
#[derive(Clone)]
struct Slide {
    item: Insert,
    wall: Wall,
    lo: f64,
    hi: f64,
    level: f64,
}

fn slide_of(snapshot: &Snapshot, id: ObjectId) -> Option<Slide> {
    let object = spatial::get(snapshot, id)?;
    let item = Insert::of(snapshot, &object)?;
    let host = spatial::get(snapshot, object.header.owner?)?;
    let wall = Wall::of(snapshot, &host)?;
    let (low, high) = insert::clear_span_of(snapshot, &host)?;
    let level = host
        .header
        .owner
        .and_then(|s| spatial::get(snapshot, s))
        .map_or(0.0, |s| spatial::storey_elevation(snapshot, &s));
    let eps = 1.0e-6;
    let half = item.width / 2.0;
    let mut lo = low + insert::SIDE_CLEARANCE + half + eps;
    let mut hi = high - insert::SIDE_CLEARANCE - half - eps;
    for (other, theirs) in insert::hosted(snapshot, host.id) {
        // An opening at another height does not stop the drag.
        if other.id == id || item.sill >= theirs.top() || theirs.sill >= item.top() {
            continue;
        }
        let (from, to) = theirs.extent();
        if theirs.distance <= item.distance {
            lo = lo.max(to + insert::MIN_GAP + half + eps);
        } else {
            hi = hi.min(from - insert::MIN_GAP - half - eps);
        }
    }
    Some(Slide {
        item,
        wall,
        lo,
        hi,
        level,
    })
}

impl Slide {
    /// The distance after a displacement, within the range (the old one when the range is empty).
    fn distance_after(&self, delta: V2) -> f64 {
        let Some((u, _)) = axes(&self.wall) else {
            return self.item.distance;
        };
        let wanted = self.item.distance + delta[0] * u[0] + delta[1] * u[1];
        if self.lo > self.hi {
            return self.item.distance;
        }
        // Whole centimeters when they stay in range, else the edge of the range itself.
        let rounded = (wanted * 100.0).round() / 100.0;
        if (self.lo..=self.hi).contains(&rounded) {
            rounded
        } else {
            wanted.clamp(self.lo, self.hi)
        }
    }

    /// The displacement along the baseline that gives `distance`.
    fn displacement_to(&self, distance: f64) -> V2 {
        let Some((u, _)) = axes(&self.wall) else {
            return [0.0, 0.0];
        };
        let d = distance - self.item.distance;
        [u[0] * d, u[1] * d]
    }

    /// Another wall of the storey that the pointer at `at` is inside, well away from the host,
    /// with the distance along it that the center would take.
    fn other_host(
        &self,
        snapshot: &Snapshot,
        id: ObjectId,
        at: V2,
        ppu: f64,
    ) -> Option<(ObjectId, Wall, f64)> {
        let host = spatial::get(snapshot, id)?.header.owner?;
        let storey = spatial::get(snapshot, host)?.header.owner?;
        let away = archbuilder_model::join::baseline_distance(&self.wall, at);
        if away <= REHOST_METERS || away * ppu <= REHOST_PIXELS {
            return None;
        }
        spatial::walls(snapshot, storey)
            .iter()
            .take(MAX_WALLS)
            .filter(|o| o.id != host)
            .filter_map(|o| Some((o.id, Wall::from_values(&o.values)?)))
            .find(|(_, w)| archbuilder_model::wall::inside_outline(&w.plain_outline(), at))
            .and_then(|(wall, target)| {
                let (u, _) = axes(&target)?;
                let along = (at[0] - target.start[0]) * u[0] + (at[1] - target.start[1]) * u[1];
                let half = self.item.width / 2.0 + insert::SIDE_CLEARANCE;
                let room = target.length() - half;
                let along = if room >= half {
                    along.clamp(half, room)
                } else {
                    along
                };
                Some((wall, target, along))
            })
    }

    fn outline(&self, distance: f64) -> Vec<ProductOverlay> {
        self.on_wall(&self.wall, distance)
    }

    /// The insert as it would stand `distance` along `wall`, dashed.
    fn on_wall(&self, wall: &Wall, distance: f64) -> Vec<ProductOverlay> {
        let moved = Insert {
            distance,
            ..self.item
        };
        insert::outline(wall, self.level, &moved)
            .unwrap_or_default()
            .into_iter()
            .map(|line| ProductOverlay::Path {
                points: line.iter().map(|p| Point3::new(p[0], p[1], p[2])).collect(),
                dashed: true,
            })
            .collect()
    }
}

fn ids_of(objects: &[ObjectId]) -> Vec<String> {
    objects.iter().map(ToString::to_string).collect()
}

/// The reader of the value box for what `measure` is: the box holds the number only, in the
/// project's unit; a leading sign changes the value.
fn value_field(measure: Measure, units: UnitSettings, separator: char) -> QuantityField {
    let (dimension, kind) = if measure == Measure::Angle {
        (Dimension::ANGLE, UnitKind::Angle)
    } else {
        (Dimension::LENGTH, UnitKind::Length)
    };
    QuantityField {
        decimal_separator: separator,
        range: Some((0.0, f64::MAX)),
        ..QuantityField::new(dimension, units.format(kind))
    }
}

impl Direct {
    /// A new engine.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether a gesture or an input is in progress.
    #[must_use]
    pub fn active(&self) -> bool {
        self.drag.is_some() || self.edit.is_some()
    }

    /// Whether a drag moved beyond the click distance.
    #[must_use]
    pub fn dragging(&self) -> bool {
        self.drag.as_ref().is_some_and(|d| d.live)
    }

    /// Whether a release ended a click on an element that the viewport will not report, being
    /// farther than its click travel but short of a drag: the controller selects. Taken once.
    pub fn take_click(&mut self) -> bool {
        std::mem::take(&mut self.click)
    }

    /// Whether the click that follows a claimed press is the engine's: the controller leaves it
    /// alone. Taken once.
    pub fn take_swallow(&mut self) -> bool {
        std::mem::take(&mut self.swallow)
    }

    /// Takes the plan view shown, if one is, and the elements the view hides.
    pub fn set_references(&mut self, view: Option<ObjectId>, side: bool, unseen: &[ObjectId]) {
        self.view = view;
        self.side = side;
        if self.unseen != unseen {
            self.unseen = unseen.to_vec();
        }
    }

    /// Forgets the choices on the dimensions when the selection is another.
    pub(crate) fn note_selection(&mut self, selection: &[ObjectId]) {
        if self.chosen.selection != selection {
            self.chosen = Chosen {
                selection: selection.to_vec(),
                ..Chosen::default()
            };
        }
    }

    /// The temporary dimensions as drawn: with the chosen ends and clear of the handles.
    #[must_use]
    pub fn measured(
        &self,
        snapshot: &Snapshot,
        selection: &[ObjectId],
        frame: &Frame,
        unit: UnitSettings,
        separator: char,
    ) -> Vec<Dim> {
        let chosen = Some(&self.chosen).filter(|c| c.selection == selection);
        let hint = FixedHint {
            handle: chosen.and_then(|c| c.handle),
            pin: chosen.and_then(|c| c.pin),
            click: self.clicked,
        };
        // They lie in plan and would be seen on edge.
        if self.side {
            return Vec::new();
        }
        let selection = &shown(selection, &self.unseen)[..];
        let mut found = dims::dims_with(snapshot, selection, &hint, &self.unseen);
        if let (Some(chosen), [id]) = (chosen.filter(|c| !c.picks.is_empty()), selection) {
            let references = dims::references(snapshot, *id, &self.unseen);
            for ((slot, end), pick) in &chosen.picks {
                if let Some(dim) = found.iter_mut().find(|d| d.slot == *slot) {
                    dim.stand(*end, *pick, &references);
                }
            }
        }
        dims::keep_clear(&mut found, snapshot, selection, frame, unit, separator);
        found
    }

    /// Ends a gesture or an input (Escape). Whether there was one.
    pub fn cancel(&mut self) -> bool {
        let had = self.drag.is_some() || self.edit.is_some();
        if let Some(Drag {
            what: What::DimEnd { slot, end, before },
            ..
        }) = self.drag.take()
        {
            match before {
                Some(pick) => self.chosen.picks.insert((slot, end), pick),
                None => self.chosen.picks.remove(&(slot, end)),
            };
        }
        self.edit = None;
        had
    }

    /// The mouse pointer to show.
    #[must_use]
    pub fn icon(&self, selection: &[ObjectId]) -> Option<CursorIcon> {
        if let Some(d) = self.drag.as_ref().filter(|d| d.live) {
            return Some(match d.what {
                _ if d.out.refused.is_some() => CursorIcon::NotAllowed,
                What::Top { .. } => CursorIcon::ResizeVertical,
                What::Edge { edge, .. } if !edge.is_jamb() => CursorIcon::ResizeVertical,
                What::Move { .. } if d.out.copy => CursorIcon::Copy,
                What::Move { .. } | What::Lift { .. } | What::Label(Some(_)) => {
                    CursorIcon::Grabbing
                }
                _ => CursorIcon::Crosshair,
            });
        }
        match self.hover? {
            Hit::Handle(HandleKind::Top { .. }) => Some(CursorIcon::ResizeVertical),
            Hit::Handle(HandleKind::FlipHand(_) | HandleKind::FlipFacing(_))
            | Hit::Dim(_)
            | Hit::Dot(..)
            | Hit::Keep(_) => Some(CursorIcon::PointingHand),
            Hit::Handle(_) => Some(CursorIcon::Grab),
            Hit::Body(id) => selection.contains(&id).then_some(CursorIcon::Move),
        }
    }

    fn hit(&self, i: &Input<'_>) -> Option<Hit> {
        // A section or elevation gives no ray: there the elements themselves are held, the tops
        // of walls and the lines of levels.
        let Some(ray) = i.ray else {
            let (Some(at), Some(z)) = (i.at, i.side) else {
                return grabbed(i).map(Hit::Body);
            };
            let here = i.frame.screen([at[0], at[1], z]);
            let top = side_handles(i.snapshot, &shown(i.selection, &self.unseen), &i.frame);
            if let Some(h) = top
                .iter()
                .find(|h| dist2(i.frame.screen(h.at), here) <= HIT_PIXELS)
            {
                return Some(Hit::Handle(h.kind));
            }
            let reach = HIT_PIXELS * i.frame.px([at[0], at[1], z]);
            let level = i.selection.iter().copied().find(|id| {
                let id = leveled(i.snapshot, *id);
                kind_of(i.snapshot, id).as_deref() == Some(types::LEVEL)
                    && spatial::get(i.snapshot, id)
                        .and_then(|o| types::meters(&o.values, types::level::ELEVATION))
                        .is_some_and(|e| (e - z).abs() <= reach)
            });
            return level.or_else(|| grabbed(i)).map(Hit::Body);
        };
        let selection = shown(i.selection, &self.unseen);
        for h in handles(i.snapshot, &selection, &i.frame) {
            let [x, y] = i.frame.offset(&ray, h.at);
            if x.hypot(y) <= HIT_PIXELS {
                return Some(Hit::Handle(h.kind));
            }
        }
        let found = self.measured(i.snapshot, i.selection, &i.frame, i.unit, i.separator);
        let near = |at: V3, x: f64, y: f64| {
            let [dx, dy] = i.frame.offset(&ray, at);
            (dx - x).hypot(dy - y) <= HIT_PIXELS
        };
        for (k, d) in found.iter().enumerate() {
            if let Some((a, b)) = d.marks(&i.frame) {
                // The moving end first: it lies on the element the user works on.
                for (end, p) in [(1, b), (0, a)] {
                    if near([p[0], p[1], d.z], 0.0, 0.0) {
                        return Some(Hit::Dot(k, end));
                    }
                }
            }
        }
        for (k, d) in found.iter().enumerate() {
            let anchor = d.anchor(&i.frame);
            let (low, high) = d.plate(i.unit, i.separator);
            if self.kept(i.snapshot, d, &i.frame).is_some()
                && near(anchor, high[0] + KEEP_PIXELS, -15.0)
            {
                return Some(Hit::Keep(k));
            }
            let [x, y] = i.frame.offset(&ray, anchor);
            if (low[0]..=high[0]).contains(&x) && (low[1]..=high[1]).contains(&y) {
                return Some(Hit::Dim(k));
            }
        }
        grabbed(i)
            .filter(|id| self.unseen.binary_search(id).is_err())
            .map(Hit::Body)
    }

    /// The hover under the pointer, without a button. Whether the pointer is over a handle or a
    /// dimension, which the controller then takes the move for.
    pub fn hover(&mut self, i: &Input<'_>) -> bool {
        self.hover = self.hit(i);
        matches!(
            self.hover,
            Some(Hit::Handle(_) | Hit::Dim(_) | Hit::Dot(..) | Hit::Keep(_))
        )
    }

    /// Whether the pointer was last over a handle, a value or a keep mark.
    #[must_use]
    pub fn on_control(&self) -> bool {
        matches!(
            self.hover,
            Some(Hit::Handle(_) | Hit::Dim(_) | Hit::Dot(..) | Hit::Keep(_))
        )
    }

    /// A press of the primary button. Whether the engine claims it.
    #[allow(clippy::too_many_lines, reason = "one step after the other")]
    pub fn press(&mut self, i: &Input<'_>) -> bool {
        self.drag = None;
        self.edit = None;
        self.swallow = false;
        self.click = false;
        self.note_selection(i.selection);
        if i.shift {
            return false;
        }
        let Some(at) = i.at else {
            return false;
        };
        let Some(hit) = self.hit(i) else {
            self.clicked = Some(at);
            return false;
        };
        if let Hit::Handle(HandleKind::End { end, .. }) = hit {
            self.chosen.handle = Some(end);
        }
        let seen = shown(i.selection, &self.unseen);
        let z = storey_for(i.snapshot, &seen).map_or(0.0, |(_, z)| z);
        // A dot over the selected element does not keep it from being dragged.
        let mut dot = None;
        let hit = match hit {
            Hit::Dot(k, end) => grabbed(i).map_or(hit, |id| {
                dot = Some((k, end));
                Hit::Body(id)
            }),
            _ => hit,
        };
        let what = match hit {
            Hit::Handle(HandleKind::End { wall, end }) => end_drag(i, wall, end),
            Hit::Handle(HandleKind::Top { wall }) => What::Top { wall },
            Hit::Handle(HandleKind::Edge { insert, edge }) => What::Edge { insert, edge },
            Hit::Handle(HandleKind::Pull { mass, grip }) => What::Pull { mass, grip },
            Hit::Handle(HandleKind::MemberEnd { member, end }) => What::MemberEnd {
                member,
                end,
                upright: kind_of(i.snapshot, member).as_deref() == Some(types::COLUMN),
            },
            Hit::Handle(HandleKind::ArcMiddle(wall)) => What::Bulge { wall },
            Hit::Handle(HandleKind::ArcCenter(wall)) => What::Move {
                objects: vec![wall],
            },
            Hit::Handle(HandleKind::RoofVertex { roof, vertex }) => {
                What::RoofVertex { roof, vertex }
            }
            Hit::Handle(HandleKind::RoofEdge { roof, edge }) => What::RoofEdge { roof, edge },
            Hit::Handle(HandleKind::RampStart(ramp)) => What::RampEnd { ramp, end: false },
            Hit::Handle(HandleKind::RampEnd(ramp)) => What::RampEnd { ramp, end: true },
            Hit::Handle(HandleKind::RampWidth(ramp)) => What::RampWidth { ramp },
            Hit::Handle(HandleKind::Cut { view, grip }) => What::Cut { view, grip },
            Hit::Handle(HandleKind::RailingPoint { railing, vertex }) => {
                What::RailingPoint { railing, vertex }
            }
            Hit::Handle(HandleKind::Rotate) => {
                let Some(what) = turning(i.snapshot, i.selection, &seen) else {
                    return false;
                };
                what
            }
            Hit::Handle(kind) => What::Click(Hit::Handle(kind)),
            Hit::Dim(k) => What::Click(Hit::Dim(k)),
            Hit::Keep(k) => What::Click(Hit::Keep(k)),
            Hit::Dot(k, end) => self.dot_press(i, k, end),
            Hit::Body(_)
                if i.side
                    .is_some_and(|z| lift(i.snapshot, i.selection, z).is_some()) =>
            {
                match i.side.and_then(|z| lift(i.snapshot, i.selection, z)) {
                    Some(what) => what,
                    None => return false,
                }
            }
            Hit::Body(body) => {
                if movable(i.snapshot, i.selection).is_empty() {
                    return false;
                }
                let objects = movers(i.snapshot, i.selection);
                if objects.is_empty() {
                    What::Label(self.label_of(i.snapshot, body))
                } else {
                    What::Move { objects }
                }
            }
        };
        let grab = match &what {
            // A curved wall taken by its center snaps by its center.
            What::Move { objects } if matches!(hit, Hit::Handle(HandleKind::ArcCenter(_))) => {
                objects
                    .first()
                    .and_then(|id| wall_of(i.snapshot, *id)?.wall.arc())
                    .map(|arc| (Grab::Center, arc.center))
            }
            What::Move { objects } => Some(grabbed_part(
                i.snapshot,
                &shown(objects, &self.unseen),
                at,
                GRAB_PIXELS / i.frame.ppu.max(1.0e-6),
            )),
            _ => None,
        };
        self.drag = Some(Drag {
            what,
            start_px: i.pixel,
            start_at: at,
            z,
            live: false,
            lock: None,
            grab,
            dot,
            toggled: false,
            resting: false,
            out: Out::default(),
        });
        true
    }

    /// The label of `room` in the plan view shown: the room, the place it is drawn at, its name.
    fn label_of(&self, snapshot: &Snapshot, room: ObjectId) -> Option<(ObjectId, V2, String)> {
        archbuilder_model::room_labels::labels(snapshot, self.view?)
            .into_iter()
            .find(|l| l.room == room)
            .map(|l| (l.room, l.at, l.name))
    }

    /// A move of the pointer. Whether the engine takes it.
    pub fn moved(&mut self, i: &Input<'_>) -> bool {
        let Some(mut drag) = self.drag.take() else {
            return self.hover(i);
        };
        if !drag.live && dist2(i.pixel, drag.start_px) > DRAG_PIXELS {
            drag.live = true;
        }
        if drag.live {
            Self::update(&mut drag, i);
            if let (What::DimEnd { slot, end, .. }, [id]) = (&drag.what, i.selection) {
                let (slot, end) = (*slot, *end);
                let found = self.measured(i.snapshot, i.selection, &i.frame, i.unit, i.separator);
                if let Some(dim) = found.iter().find(|d| d.slot == slot) {
                    let references = dims::references(i.snapshot, *id, &self.unseen);
                    let pick = dim.pick_at(drag.out.to, &references);
                    self.chosen.picks.insert((slot, end), pick);
                }
            }
        }
        self.drag = Some(drag);
        true
    }

    #[allow(clippy::too_many_lines, reason = "one arm per kind of drag")]
    #[allow(clippy::cognitive_complexity, reason = "one step after the other")]
    fn update(drag: &mut Drag, i: &Input<'_>) {
        let Some(at) = i.at else {
            return;
        };
        let snapshot = i.snapshot;
        let mut out = Out::default();
        // The half the drag goes into gets shorter and is the one held; the other stays.
        if let What::End {
            wall,
            end,
            run_on: Some(other),
            ..
        } = &mut drag.what
            && goes_into(snapshot, *other, at)
        {
            std::mem::swap(wall, &mut other.0);
            std::mem::swap(end, &mut other.1);
        }
        match &drag.what {
            What::Move { objects } => {
                let single = match objects.as_slice() {
                    [one] if is_insert(snapshot, *one) => {
                        slide_of(snapshot, *one).map(|s| (*one, s))
                    }
                    _ => None,
                };
                if let Some((id, slide)) = single {
                    let other = (!i.ctrl)
                        .then(|| slide.other_host(snapshot, id, at, i.frame.ppu))
                        .flatten();
                    if let Some((wall, host, distance)) = other {
                        out.rehost = Some((wall, distance));
                        out.ghost = slide.on_wall(&host, distance);
                        // The new host is marked.
                        out.ghost.push(
                            ProductOverlay::Path {
                                points: host
                                    .plain_outline()
                                    .iter()
                                    .chain(host.plain_outline().first())
                                    .map(|p| p3(*p, slide.level))
                                    .collect(),
                                dashed: false,
                            }
                            .colored(OverlayColor::Accent),
                        );
                        out.valid = true;
                    } else {
                        let raw = [at[0] - drag.start_at[0], at[1] - drag.start_at[1]];
                        let distance = slide.distance_after(raw);
                        out.delta = slide.displacement_to(distance);
                        out.ghost = slide.outline(distance);
                        out.valid = (distance - slide.item.distance).abs() > 1.0e-9;
                    }
                } else {
                    let walls: Vec<ObjectId> = objects
                        .iter()
                        .copied()
                        .filter(|id| kind_of(snapshot, *id).as_deref() == Some(WALL))
                        .collect();
                    let (grab, base) = drag.grab.unwrap_or((Grab::Center, drag.start_at));
                    // What snaps is the grabbed part, not the pointer.
                    let pointer = [
                        base[0] + at[0] - drag.start_at[0],
                        base[1] + at[1] - drag.start_at[1],
                    ];
                    let scene = level_scene(i, objects, &walls, pointer);
                    let hit = land(i, &scene, pointer, Some(base), None, grab == Grab::End);
                    let mut to = hit.as_ref().map_or(pointer, |h| h.point);
                    // With nothing but the grid to meet, what is grabbed moves by grid steps: it
                    // need not lie on the grid itself. The steps are counted from the pointer,
                    // which a grid line has not pulled.
                    if let Some(h) = hit.as_ref().filter(|h| {
                        h.kind == snap::Kind::Grid || h.degrees.is_some_and(|d| d % 90 == 0)
                    }) {
                        let grid = i.session.grid.max(1.0e-4);
                        // Across a level or an upright direction nothing moves.
                        let held = [
                            h.degrees.map(|d| d % 180 == 90),
                            h.degrees.map(|d| d % 180 == 0),
                        ];
                        to = [0, 1].map(|k| {
                            if held[k] == Some(true) {
                                base[k]
                            } else {
                                base[k] + ((pointer[k] - base[k]) / grid).round() * grid
                            }
                        });
                    }
                    // On a diagonal both axes move by the same number of steps.
                    if hit
                        .as_ref()
                        .is_some_and(|h| h.degrees.is_some_and(|d| d % 90 == 45))
                    {
                        let grid = i.session.grid.max(1.0e-4);
                        let by = [to[0] - base[0], to[1] - base[1]];
                        let step = ((by[0].abs() + by[1].abs()) / 2.0 / grid).round() * grid;
                        to = [0, 1].map(|k| base[k] + step.copysign(by[k]));
                    }
                    out.guides = hit.as_ref().map_or_else(Vec::new, |h| h.guides.clone());
                    out.snap = hit.as_ref().map(|h| (h.kind, h.point));
                    // Shift keeps the direction the move has when it is pressed.
                    if !i.shift {
                        drag.lock = None;
                    } else if drag.lock.is_none() {
                        let v = [to[0] - base[0], to[1] - base[1]];
                        let n = v[0].hypot(v[1]);
                        drag.lock = (n > 1.0e-6).then(|| [v[0] / n, v[1] / n]);
                    }
                    if let Some(dir) = drag.lock {
                        let t = (to[0] - base[0]) * dir[0] + (to[1] - base[1]) * dir[1];
                        to = [base[0] + dir[0] * t, base[1] + dir[1] * t];
                        out.guides = vec![[base, to]];
                        out.snap = None;
                    }
                    out.delta = [to[0] - base[0], to[1] - base[1]];
                    out.valid = dist2(to, base) > 1.0e-9;
                    // shortcut: a large selection gets plain outlines while it moves and its
                    // plan when the pointer rests; lift this when a plan costs a few ms.
                    let light = drag.resting || walls.len() <= PLAN_WALLS;
                    let plan = (!i.ctrl && light).then(|| {
                        archbuilder_commands::meet::plan(
                            snapshot,
                            &Request {
                                held: objects,
                                gesture: Gesture::Move(Xform::Translate(out.delta)),
                                toggled: drag.toggled,
                            },
                        )
                    });
                    // Walls that follow are where they were in the document, not where they go.
                    let follow = match &plan {
                        Some(Ok(plan)) => followers(plan),
                        _ => Vec::new(),
                    };
                    // A wall with neighbors is locked to its normal: what is drawn and measured
                    // is the displacement the plan really makes.
                    let real = plan
                        .as_ref()
                        .and_then(|p| p.as_ref().ok()?.offset)
                        .unwrap_or(out.delta);
                    let to = [base[0] + real[0], base[1] + real[1]];
                    out.grab = Some((grab, to));
                    let xf = Xform::Translate(real);
                    out.ghost = match &plan {
                        Some(Ok(plan)) => {
                            let walls: Vec<Wall> = plan.changes.iter().map(|c| c.new).collect();
                            ghost(snapshot, objects, &xf, drag.z, Some(&walls))
                        }
                        // A copy, or a move that cannot be: the held walls where they would be.
                        _ => ghost(snapshot, objects, &xf, drag.z, None),
                    };
                    let reason = plan.as_ref().and_then(|p| p.as_ref().err());
                    if reason.is_some() {
                        out.unplanned = plan
                            .and_then(Result::err)
                            .map(|e| std::sync::Arc::new(e.into()));
                    } else if let Some(Ok(plan)) = &plan {
                        // Walls locked against the way they are pulled: nothing to run.
                        out.valid &= !(plan.changes.is_empty() && walls.len() == objects.len());
                        out.origin = originals(snapshot, &followers(plan), drag.z);
                        out.ghost.extend(corner_marks(plan, drag.z, &i.frame));
                        out.chip = chip(plan, false, drag.toggled, p3(at, drag.z), &i.frame)
                            .filter(|_| !walls.is_empty());
                    }
                    out.ghost.push(ProductOverlay::Line {
                        from: p3(base, drag.z),
                        to: p3(to, drag.z),
                    });
                    out.ghost
                        .extend(live_distances(snapshot, objects, &follow, real, drag.z, i));
                }
                out.copy = i.ctrl;
                if !out.copy {
                    out.origin.extend(originals(snapshot, objects, drag.z));
                }
                let real = out.grab.map_or(out.delta, |(_, to)| {
                    let (_, base) = drag.grab.unwrap_or((Grab::Center, drag.start_at));
                    [to[0] - base[0], to[1] - base[1]]
                });
                let shown = length_text(real[0].hypot(real[1]), i.unit, i.separator);
                out.label = Some((p3(at, drag.z), shown));
            }
            What::Lift {
                objects,
                along,
                from,
                stands,
            } => {
                let Some(z) = i.side else {
                    return;
                };
                lift_drag(
                    i,
                    drag.start_at,
                    (at, z),
                    (objects, *along, *from, *stands),
                    &mut out,
                );
            }
            What::End {
                wall, end, with, ..
            } => {
                let held = [&[*wall], with.as_slice()].concat();
                let Some(dragged) = drag_wall_end(drag, i, at, &held, *end) else {
                    return;
                };
                out = dragged;
            }
            What::Bulge { wall } => {
                let Some(dragged) = drag_bulge(drag, i, at, *wall) else {
                    return;
                };
                out = dragged;
            }
            What::Edge { insert, edge } => {
                let Some(dragged) = drag_edge(i, at, *insert, *edge) else {
                    return;
                };
                out = dragged;
            }
            What::Top { wall } => {
                let Some(w) = wall_of(snapshot, *wall) else {
                    return;
                };
                let m = at_wall(&w.wall, w.wall.length() / 2.0, middle(&w.wall));
                let Some(z) = i.side.or_else(|| height_on(m, i.ray?)) else {
                    return;
                };
                // Snapping is always off beside the plan; there Shift asks for fine steps.
                let fine = if i.side.is_some() { i.shift } else { i.free };
                let step = if fine { 0.001 } else { HEIGHT_STEP };
                let height = (((z - w.base) / step).round() * step)
                    .clamp(types::HEIGHT_RANGE.0, types::HEIGHT_RANGE.1);
                out.height = height;
                out.valid = (height - w.wall.height).abs() > 1.0e-9;
                out.label = Some((
                    Point3::new(m[0], m[1], w.base + height),
                    length_text(height, i.unit, i.separator),
                ));
                let top = w.base + height;
                // The wall as a ghost box at the new height: the footprint at the base and the top,
                // and the four edges between them.
                let f = w.wall.plain_footprint();
                for z in [w.base, top] {
                    out.ghost.push(ProductOverlay::Path {
                        points: f.iter().chain(f.first()).map(|p| p3(*p, z)).collect(),
                        dashed: true,
                    });
                }
                for p in f {
                    out.ghost.push(ProductOverlay::Line {
                        from: p3(p, w.base),
                        to: p3(p, top),
                    });
                }
            }
            What::Rotate { objects, center } => {
                let first = (drag.start_at[1] - center[1]).atan2(drag.start_at[0] - center[0]);
                let now = (at[1] - center[1]).atan2(at[0] - center[0]);
                let mut degrees = (now - first).to_degrees();
                degrees = (degrees + 180.0).rem_euclid(360.0) - 180.0;
                if !i.free {
                    degrees = (degrees / ROTATE_STEP).round() * ROTATE_STEP;
                }
                out.angle = degrees.to_radians();
                out.valid = degrees.abs() > 1.0e-9;
                let xf = Xform::Rotate {
                    base: *center,
                    angle: out.angle,
                };
                let walls = (objects.len() <= PLAN_WALLS)
                    .then(|| archbuilder_commands::modify::preview(snapshot, objects, &xf));
                out.ghost = ghost(snapshot, objects, &xf, drag.z, walls.as_deref());
                out.ghost.push(ProductOverlay::Line {
                    from: p3(*center, drag.z),
                    to: p3(at, drag.z),
                });
                out.label = Some((
                    p3(at, drag.z),
                    i.unit.angle_text(degrees.to_radians(), i.separator),
                ));
            }
            What::RoofVertex { roof, vertex } => {
                let Some(f) = roof_footprint(snapshot, *roof) else {
                    return;
                };
                let mut scene = level_scene(i, &[*roof], &[], at);
                scene.ends.extend(f.iter().copied());
                let hit = land(i, &scene, at, None, None, false);
                let to = hit.as_ref().map_or(at, |h| h.point);
                out.to = to;
                out.snap = hit.as_ref().map(|h| (h.kind, h.point));
                out.valid = f.get(*vertex).is_some_and(|p| dist2(*p, to) > 1.0e-9);
                let mut moved = f.clone();
                if let Some(p) = moved.get_mut(*vertex) {
                    *p = to;
                }
                out.ghost = vec![roof_ghost(&moved, drag.z)];
            }
            What::RoofEdge { roof, edge } => {
                let Some(f) = roof_footprint(snapshot, *roof) else {
                    return;
                };
                let n = f.len();
                let (Some(a), Some(b)) = (f.get(*edge).copied(), f.get((edge + 1) % n).copied())
                else {
                    return;
                };
                let d = [b[0] - a[0], b[1] - a[1]];
                let length = d[0].hypot(d[1]);
                if length <= 0.0 {
                    return;
                }
                let ccw = archbuilder_model::floor::signed_area(&f) > 0.0;
                let outward = if ccw {
                    [d[1] / length, -d[0] / length]
                } else {
                    [-d[1] / length, d[0] / length]
                };
                let raw = (at[0] - drag.start_at[0]) * outward[0]
                    + (at[1] - drag.start_at[1]) * outward[1];
                let step = if i.free { 0.001 } else { 0.01 };
                let distance = (raw / step).round() * step;
                out.height = distance;
                out.valid = distance.abs() > 1.0e-9;
                let mut moved = f.clone();
                for k in [*edge, (edge + 1) % n] {
                    if let Some(p) = moved.get_mut(k) {
                        *p = [p[0] + outward[0] * distance, p[1] + outward[1] * distance];
                    }
                }
                out.ghost = vec![roof_ghost(&moved, drag.z)];
                out.label = Some((p3(at, drag.z), length_text(distance, i.unit, i.separator)));
            }
            What::Pull { mass, grip } => {
                let Some(dragged) = drag_pull(i, *mass, *grip) else {
                    return;
                };
                out = dragged;
            }
            What::MemberEnd { member, end, .. } => {
                let Some((ends, upright)) = member_ends(snapshot, *member) else {
                    return;
                };
                let (from, other) = (ends[(*end).min(1)], ends[1 - (*end).min(1)]);
                let place = if upright {
                    let Some(z) = i.ray.and_then(|ray| height_on([from[0], from[1]], ray)) else {
                        return;
                    };
                    let z = if i.free {
                        (z / 0.001).round() * 0.001
                    } else {
                        near_level(snapshot, z)
                    };
                    out.height = z;
                    [from[0], from[1], z]
                } else {
                    let scene = level_scene(i, &[*member], &[], at);
                    let hit = land(i, &scene, at, Some([other[0], other[1]]), None, false);
                    out.to = hit.as_ref().map_or(at, |h| h.point);
                    out.snap = hit.as_ref().map(|h| (h.kind, h.point));
                    [out.to[0], out.to[1], from[2]]
                };
                let length = dot3(sub3(place, other), sub3(place, other)).sqrt();
                let moved = sub3(place, from);
                out.valid = dot3(moved, moved) > 1.0e-18
                    && length >= archbuilder_model::structural::LENGTH_RANGE.0;
                let point = |p: V3| Point3::new(p[0], p[1], p[2]);
                out.ghost.push(ProductOverlay::Line {
                    from: point(other),
                    to: point(place),
                });
                out.label = Some((point(place), length_text(length, i.unit, i.separator)));
            }
            What::RampEnd { ramp, end } => {
                let Some(r) = ramp_of(snapshot, *ramp) else {
                    return;
                };
                let scene = level_scene(i, &[*ramp], &[], at);
                let hit = land(i, &scene, at, None, None, false);
                let to = hit.as_ref().map_or(at, |h| h.point);
                out.to = to;
                out.snap = hit.as_ref().map(|h| (h.kind, h.point));
                let moved = r.with_end_moved(*end, to);
                out.valid = moved.is_some();
                if let Some(m) = &moved {
                    out.ghost = ramp_ghost(m, drag.z);
                    out.label = Some((p3(to, drag.z), length_text(m.length, i.unit, i.separator)));
                }
            }
            What::RampWidth { ramp } => {
                let Some(r) = ramp_of(snapshot, *ramp) else {
                    return;
                };
                let (s, c) = r.direction.sin_cos();
                let across = -(at[0] - r.start[0]) * s + (at[1] - r.start[1]) * c;
                let step = if i.free { 0.005 } else { 0.05 };
                let width = (2.0 * across.abs() / step).round() * step;
                out.height = width;
                out.valid = (archbuilder_model::ramp::WIDTH_RANGE.0
                    ..=archbuilder_model::ramp::WIDTH_RANGE.1)
                    .contains(&width)
                    && (width - r.width).abs() > 1.0e-9;
                out.ghost = ramp_ghost(
                    &archbuilder_model::ramp::Ramp {
                        width: width.max(0.01),
                        ..r
                    },
                    drag.z,
                );
                out.label = Some((p3(at, drag.z), length_text(width, i.unit, i.separator)));
            }
            What::Cut { view, grip } => cut_drag(i, drag.z, (*view, *grip), at, &mut out),
            What::RailingPoint { railing, vertex } => {
                let Some(d) = spatial::get(snapshot, *railing)
                    .and_then(|o| archbuilder_model::railing::Derived::of(snapshot, &o).ok())
                else {
                    return;
                };
                let path: Vec<V2> = d
                    .railing
                    .path
                    .iter()
                    .map(|v| [v.point[0], v.point[1]])
                    .collect();
                let scene = level_scene(i, &[*railing], &[], at);
                let hit = land(i, &scene, at, None, None, false);
                let to = hit.as_ref().map_or(at, |h| h.point);
                out.to = to;
                out.snap = hit.as_ref().map(|h| (h.kind, h.point));
                let n = path.len();
                // A point on a neighbor would make an edge of no length.
                out.valid = path.get(*vertex).is_some_and(|p| dist2(*p, to) > 1.0e-9)
                    && [vertex.checked_sub(1), Some(vertex + 1).filter(|k| *k < n)]
                        .into_iter()
                        .flatten()
                        .all(|k| path.get(k).is_none_or(|p| dist2(*p, to) > 1.0e-3));
                let mut moved = path;
                if let Some(p) = moved.get_mut(*vertex) {
                    *p = to;
                }
                out.ghost = vec![path_ghost(&moved, drag.z)];
            }
            What::DimEnd { .. } => {
                // Any face, axis, center or corner the snap knows.
                // What is measured does not attract its own reference.
                let scene = level_scene(i, i.selection, &[], at);
                let hit = land(i, &scene, at, None, None, false);
                out.to = hit.as_ref().map_or(at, |h| h.point);
                out.snap = hit.as_ref().map(|h| (h.kind, h.point));
            }
            What::Label(Some((_, from, name))) => {
                let to = [0, 1].map(|k| from[k] + at[k] - drag.start_at[k]);
                out.to = to;
                out.valid = dist2(*from, to) > 1.0e-3;
                out.label = Some((p3(to, drag.z), name.clone()));
            }
            What::Click(_) | What::Label(None) => {}
        }
        drag.out = out;
    }

    /// A press on an end dot or mark: the fixed end of a distance is dragged to another
    /// reference; the others act on a click.
    fn dot_press(&self, i: &Input<'_>, k: usize, end: usize) -> What {
        let found = self.measured(i.snapshot, i.selection, &i.frame, i.unit, i.separator);
        match found.get(k) {
            Some(d) if end == 0 && d.measure == Measure::Gap => What::DimEnd {
                slot: d.slot,
                end,
                before: self.chosen.picks.get(&(d.slot, end)).copied(),
            },
            _ => What::Click(Hit::Dot(k, end)),
        }
    }

    /// A click on an end dot or mark: the arrow of a wall's length or arc makes its end the one
    /// that stays; a dot of a distance steps to the next of near face, center line and far face.
    fn click_dot(&mut self, i: &Input<'_>, k: usize, end: usize) {
        let found = self.measured(i.snapshot, i.selection, &i.frame, i.unit, i.separator);
        let Some(dim) = found.get(k) else {
            return;
        };
        match dim.stays() {
            Some(fixed) if end == 1 => {
                self.chosen.pin = Some(1 - fixed);
                self.chosen.handle = None;
            }
            None if dim.measure == Measure::Gap => {
                let before = self.chosen.picks.get(&(dim.slot, end)).copied();
                self.step_dot(i, dim.slot, end, before);
            }
            _ => {}
        }
    }

    /// Puts `end` of the dimension `slot` on the place after `before`.
    fn step_dot(
        &mut self,
        i: &Input<'_>,
        slot: dims::Slot,
        end: usize,
        before: Option<dims::Pick>,
    ) {
        let found = dims::dims_with(i.snapshot, i.selection, &FixedHint::default(), &self.unseen);
        if let Some(dim) = found.iter().find(|d| d.slot == slot) {
            self.chosen.picks.insert((slot, end), dim.step(end, before));
        }
    }

    /// The command of the keep mark of `dim`, where it has one.
    fn kept(&self, snapshot: &Snapshot, dim: &Dim, frame: &Frame) -> Option<Command> {
        dim.keep(snapshot, self.view?, frame)
    }

    /// A release of the primary button: the commands the gesture ends in, if any.
    #[allow(clippy::too_many_lines, reason = "one arm per kind of drag")]
    pub fn release(&mut self, i: &Input<'_>) -> Option<Done> {
        let drag = self.drag.take()?;
        if !drag.live {
            // A click on a handle or a value acts; a click on an object is the viewport's.
            return match drag.what {
                What::Click(Hit::Handle(HandleKind::FlipHand(id))) => {
                    self.swallow = true;
                    Some(Done {
                        commands: vec![Command {
                            name: INSERT_FLIP_HAND,
                            params: json!({"inserts": [id.to_string()]}),
                        }],
                    })
                }
                What::Click(Hit::Handle(HandleKind::FlipFacing(id))) => {
                    self.swallow = true;
                    Some(Done {
                        commands: vec![Command {
                            name: INSERT_FLIP_FACING,
                            params: json!({"inserts": [id.to_string()]}),
                        }],
                    })
                }
                What::Click(Hit::Dim(k)) => {
                    self.swallow = true;
                    let found =
                        self.measured(i.snapshot, i.selection, &i.frame, i.unit, i.separator);
                    if let Some(dim) = found
                        .into_iter()
                        .nth(k)
                        .filter(|d| d.measure != Measure::Width)
                    {
                        let field = value_field(dim.measure, i.unit, i.separator);
                        let text = field.number(Quantity::new(dim.value(), field.dimension));
                        self.edit = Some(Edit {
                            error: None,
                            at: i.at.unwrap_or(dim.moving),
                            dim,
                            typed: false,
                            text,
                            field,
                            ghost: Vec::new(),
                            opens: 0,
                            judged: None,
                            refused: None,
                        });
                    }
                    None
                }
                What::Click(Hit::Keep(k)) => {
                    self.swallow = true;
                    let found =
                        self.measured(i.snapshot, i.selection, &i.frame, i.unit, i.separator);
                    found
                        .get(k)
                        .and_then(|dim| self.kept(i.snapshot, dim, &i.frame))
                        .map(|command| Done {
                            commands: vec![command],
                        })
                }
                What::Click(Hit::Dot(k, end)) => {
                    self.swallow = true;
                    self.click_dot(i, k, end);
                    None
                }
                What::DimEnd { slot, end, before } => {
                    self.swallow = true;
                    self.step_dot(i, slot, end, before);
                    None
                }
                What::Move { .. } if drag.dot.is_some() => {
                    self.swallow = true;
                    if let Some((k, end)) = drag.dot {
                        self.click_dot(i, k, end);
                    }
                    None
                }
                What::Move { .. } | What::Lift { .. } | What::Label(_) => {
                    self.click = dist2(i.pixel, drag.start_px) > VIEWPORT_CLICK_PIXELS;
                    None
                }
                _ => {
                    self.swallow = true;
                    None
                }
            };
        }
        self.swallow = true;
        Self::command_of(&drag).map(|command| Done {
            commands: vec![command],
        })
    }

    /// The command a release now would run: what the preview shows.
    #[must_use]
    pub fn command(&self) -> Option<Command> {
        self.drag.as_ref().filter(|d| d.live).and_then(|d| {
            let mut d = d.clone();
            d.out.refused = None;
            Self::command_of(&d)
        })
    }

    /// Says whether the pointer rests; the next move then works out everything.
    pub fn at_rest(&mut self, resting: bool) {
        if let Some(drag) = self.drag.as_mut() {
            drag.resting = resting;
        }
    }

    /// Takes the verdict of a dry run of [`Self::command`]: the reason it is refused, if it is.
    pub fn judge(&mut self, refused: Option<String>) {
        if let Some(d) = self.drag.as_mut() {
            d.out.refused = refused;
        }
    }

    #[allow(clippy::too_many_lines, reason = "one arm per kind of drag")]
    fn command_of(drag: &Drag) -> Option<Command> {
        let out = &drag.out;
        if !out.valid || out.refused.is_some() {
            return None;
        }
        Some(match &drag.what {
            What::Move { objects } if out.rehost.is_some() => {
                let (wall, distance) = out.rehost?;
                Command {
                    name: INSERT_REHOST,
                    params: json!({
                        "inserts": ids_of(objects), "wall": wall.to_string(), "distance": distance
                    }),
                }
            }
            What::Move { objects } => {
                let name = if out.copy { MODIFY_COPY } else { MODIFY_MOVE };
                // What was held, not what is selected by now.
                let mut params = json!({"displacement": out.delta, "objects": ids_of(objects)});
                if drag.toggled
                    && !out.copy
                    && let Some(map) = params.as_object_mut()
                {
                    map.insert("leave_neighbors".to_owned(), json!(true));
                }
                Command { name, params }
            }
            What::Lift { objects, .. } => Command {
                name: MODIFY_MOVE,
                params: json!({
                    "displacement": out.delta, "up": out.height, "objects": ids_of(objects)
                }),
            },
            What::End {
                wall, end, with, ..
            } => {
                let mut params = json!({
                    "wall": wall.to_string(),
                    "end": if *end == 0 { "start" } else { "end" },
                    "to": out.to,
                });
                if drag.toggled
                    && let Some(map) = params.as_object_mut()
                {
                    map.insert("take_corner".to_owned(), json!(true));
                }
                if !with.is_empty()
                    && let Some(map) = params.as_object_mut()
                {
                    map.insert("with".to_owned(), json!(ids_of(with)));
                }
                Command {
                    name: WALL_MOVE_END,
                    params,
                }
            }
            What::Bulge { wall } => Command {
                name: WALL_SET_ARC,
                params: json!({"walls": [wall.to_string()], "through": out.to}),
            },
            What::Pull { mass, .. } => {
                let [at, by] = out.pull?;
                Command {
                    name: archbuilder_commands::free_form::MASS_PULL,
                    params: json!({"mass": mass.to_string(), "at": at, "by": by}),
                }
            }
            What::Edge { insert, edge } => Command {
                name: INSERT_MOVE_EDGE,
                params: json!({
                    "insert": insert.to_string(), "edge": edge.name(), "to": out.height
                }),
            },
            What::Top { wall } => Command {
                name: PROPERTY_SET,
                params: json!({
                    "objects": [wall.to_string()], "field": "height", "value": out.height
                }),
            },
            What::MemberEnd {
                member,
                end,
                upright,
            } => {
                let end = if *end == 0 { "start" } else { "end" };
                Command {
                    name: archbuilder_commands::member_shape::MEMBER_MOVE_END,
                    params: if *upright {
                        json!({"member": member.to_string(), "end": end, "z": out.height})
                    } else {
                        json!({"member": member.to_string(), "end": end, "to": out.to})
                    },
                }
            }
            What::RampEnd { ramp, end } => Command {
                name: archbuilder_commands::circulation::RAMP_MOVE_END,
                params: json!({
                    "ramp": ramp.to_string(), "end": if *end { "end" } else { "start" },
                    "to": out.to,
                }),
            },
            What::RampWidth { ramp } => Command {
                name: PROPERTY_SET,
                params: json!({
                    "objects": [ramp.to_string()], "field": "width", "value": out.height
                }),
            },
            What::Cut { view, .. } => Command {
                name: archbuilder_commands::model_view::VIEW_SET_LINE,
                params: json!({
                    "view": view.to_string(), "points": out.path, "depth": out.height
                }),
            },
            What::RailingPoint { railing, vertex } => Command {
                name: archbuilder_commands::circulation::RAILING_MOVE_POINT,
                params: json!({"railing": railing.to_string(), "vertex": vertex, "to": out.to}),
            },
            What::Rotate { objects, center } => Command {
                name: MODIFY_ROTATE,
                params: json!({
                    "objects": ids_of(objects), "base": center, "angle": out.angle
                }),
            },
            What::RoofVertex { roof, vertex } => Command {
                name: archbuilder_commands::roof::ROOF_MOVE_VERTEX,
                params: json!({"roof": roof.to_string(), "vertex": vertex, "to": out.to}),
            },
            What::RoofEdge { roof, edge } => Command {
                name: archbuilder_commands::roof::ROOF_MOVE_EDGE,
                params: json!({"roof": roof.to_string(), "edge": edge, "distance": out.height}),
            },
            What::Label(Some((room, ..))) => Command {
                name: archbuilder_commands::room::ROOM_MOVE_LABEL,
                params: json!({"room": room.to_string(), "to": out.to}),
            },
            What::Click(_) | What::Label(None) | What::DimEnd { .. } => return None,
        })
    }

    /// An edit of the dimension input. A line committed with Enter gives the move that makes the
    /// dimension the typed value; a refused one stays in the box.
    pub fn edited(&mut self, event: &DynamicEvent) -> Option<Done> {
        let edit = self.edit.as_mut()?;
        match event {
            DynamicEvent::Edited { text, .. } => {
                edit.text.clone_from(text);
                edit.typed = true;
                edit.error = None;
                None
            }
            DynamicEvent::Enter { .. } => {
                if !edit.typed {
                    self.edit = None;
                    return None;
                }
                let value = match edit.field.read(&edit.text, Some(edit.current())) {
                    Ok(q) => q.value(),
                    // The box stays open and says why.
                    Err(error) => {
                        edit.error = Some(error);
                        return None;
                    }
                };
                if edit.refused.is_some() {
                    return None;
                }
                let edit = self.edit.take()?;
                edit.dim.command(value).map(|command| Done {
                    commands: vec![command],
                })
            }
            DynamicEvent::Cancel { .. } => {
                self.edit = None;
                None
            }
            DynamicEvent::Tab { .. } => None,
        }
    }

    /// Takes the dimension of the input from the document as it is now, so that a change while
    /// the box is open does not change what a typed value means, and previews the typed value.
    /// The box closes when its dimension is gone.
    pub fn refresh_input(
        &mut self,
        snapshot: &Snapshot,
        selection: &[ObjectId],
        frame: &Frame,
        unit: UnitSettings,
        separator: char,
    ) {
        let Some((slot, target)) = self.edit.as_ref().map(|e| (e.dim.slot, e.dim.target)) else {
            return;
        };
        let found = self
            .measured(snapshot, selection, frame, unit, separator)
            .into_iter()
            .find(|d| d.slot == slot && d.target == target);
        let Some(dim) = found else {
            self.edit = None;
            return;
        };
        let Some(edit) = self.edit.as_mut() else {
            return;
        };
        edit.dim = dim;
        if !edit.typed {
            edit.text = edit.field.number(edit.current());
        }
        let (ghost, opens) = edit
            .value()
            .map_or_else(Default::default, |v| edit.dim.preview(snapshot, v, frame));
        (edit.ghost, edit.opens) = (ghost, opens);
    }

    /// The command of the typed value, when it has not been asked yet on this revision whether
    /// it would run; [`Self::judge_input`] takes the answer.
    pub fn unjudged_input(&mut self, revision: u64) -> Option<Command> {
        let edit = self.edit.as_mut()?;
        let Some(command) = edit.value().and_then(|v| edit.dim.command(v)) else {
            (edit.judged, edit.refused) = (None, None);
            return None;
        };
        let asked = Some((command.params.clone(), revision));
        if edit.judged == asked {
            return None;
        }
        edit.judged = asked;
        Some(command)
    }

    /// Why the command of the typed value would not run, if it would not.
    pub fn judge_input(&mut self, refused: Option<String>) {
        if let Some(edit) = self.edit.as_mut() {
            edit.refused = refused;
        }
    }

    /// The line under the value box: what the text reads as, or why it would be refused.
    pub fn explain(&self, field: &mut DynamicField, localize: &dyn Localize) {
        let Some(e) = self.edit.as_ref().filter(|e| e.typed) else {
            return;
        };
        let unread = e.field.read(&e.text, Some(e.current())).err();
        // Every text is read against zero and up; a longer bound would not help anyone.
        let negative = unread
            .as_ref()
            .is_some_and(|u| u.code() == "ui.quantity.out_of_range");
        if negative {
            field.note = arc_ui::resolve(localize, EDIT_NEGATIVE.message_id, &[]);
            field.warning = true;
        } else if let Some(error) = &e.error {
            field.note = e.field.error_message(error, "", localize);
            field.warning = true;
        } else if let Some(reason) = &e.refused {
            field.note.clone_from(reason);
            field.warning = true;
        } else if let Some(echo) = e.field.echo(&e.text, Some(e.current()), localize) {
            field.note = echo.text;
            field.warning = echo.warning;
            if e.opens > 0 {
                let count = i64::try_from(e.opens).unwrap_or(i64::MAX);
                let opens = arc_ui::resolve(
                    localize,
                    EDIT_OPENS.message_id,
                    &[("count", arc_base::error::Value::Int(count))],
                );
                field.note = format!("{} · {opens}", field.note);
                field.warning = true;
            }
        }
    }

    /// The input panel of a dimension being edited: its position and its field.
    #[must_use]
    pub fn input(&self) -> Option<(V2, DynamicField)> {
        self.edit.as_ref().map(|e| {
            let label = match e.dim.measure {
                Measure::Gap if e.dim.is_from_center() => EDIT_CENTER_LABEL,
                Measure::Gap => EDIT_CLEAR_LABEL,
                Measure::Radius => EDIT_RADIUS_LABEL,
                Measure::Angle => EDIT_ANGLE_LABEL,
                Measure::ArcLength => EDIT_ARC_LABEL,
                Measure::Length { .. } | Measure::Width => EDIT_LABEL,
            };
            (
                e.at,
                DynamicField {
                    label: label.message_id.to_owned(),
                    text: e.text.clone(),
                    unit: e.field.unit_symbol().to_owned(),
                    locked: true,
                    focused: true,
                    select_all: true,
                    escape_cancels: true,
                    ..DynamicField::default()
                },
            )
        })
    }

    /// Space: switches the attachment of the walls of the live drag. Whether the drag has one.
    pub fn toggle(&mut self) -> bool {
        let Some(drag) = self.drag.as_mut().filter(|d| d.live) else {
            return false;
        };
        let walls = matches!(drag.what, What::End { .. } | What::Move { .. }) && !drag.out.copy;
        drag.toggled ^= walls;
        walls
    }

    /// Why a release of the live drag would do nothing.
    #[must_use]
    pub fn refused(&self) -> Option<String> {
        self.drag.as_ref().filter(|d| d.live)?.out.refused.clone()
    }

    /// What keeps the plan of the live gesture from being made, when something does.
    #[must_use]
    pub fn plan_error(&self) -> Option<std::sync::Arc<arc_base::Error>> {
        self.drag.as_ref().filter(|d| d.live)?.out.unplanned.clone()
    }

    /// Whether something the live drag holds is no longer in `snapshot`.
    #[must_use]
    pub fn held_gone(&self, snapshot: &Snapshot) -> bool {
        let held: &[ObjectId] = match self.drag.as_ref().map(|d| &d.what) {
            Some(What::Move { objects } | What::Rotate { objects, .. }) => objects,
            Some(
                What::End { wall, .. }
                | What::Bulge { wall }
                | What::Pull { mass: wall, .. }
                | What::Top { wall }
                | What::Edge { insert: wall, .. }
                | What::RoofVertex { roof: wall, .. }
                | What::RoofEdge { roof: wall, .. }
                | What::RampEnd { ramp: wall, .. }
                | What::MemberEnd { member: wall, .. }
                | What::RampWidth { ramp: wall }
                | What::Cut { view: wall, .. }
                | What::RailingPoint { railing: wall, .. },
            ) => std::slice::from_ref(wall),
            _ => &[],
        };
        held.iter().any(|id| spatial::get(snapshot, *id).is_none())
    }

    /// The chip of the live wall gesture.
    #[must_use]
    pub fn chip(&self) -> Option<Chip> {
        self.drag.as_ref().filter(|d| d.live)?.out.chip
    }

    /// The radius, angle and arc length of the curved wall being shaped, and where to say them.
    #[must_use]
    pub fn arc_readout(&self) -> Option<([f64; 3], Point3)> {
        let d = self
            .drag
            .as_ref()
            .filter(|d| d.live && d.out.refused.is_none())?;
        Some((d.out.arc?, d.out.label.as_ref()?.0))
    }

    /// What the live drag snapped to: the grabbed part of a move, the kind and the place.
    #[must_use]
    pub fn snapped(&self) -> Option<(Option<Grab>, snap::Kind, Point3)> {
        let d = self.drag.as_ref().filter(|d| d.live)?;
        let (kind, at) = d.out.snap?;
        Some((d.out.grab.map(|(g, _)| g), kind, p3(at, d.z)))
    }

    /// The grabbed part of a live move that snapped to nothing, and where the move puts it.
    #[must_use]
    pub fn held_part(&self) -> Option<(Grab, Point3)> {
        let d = self
            .drag
            .as_ref()
            .filter(|d| d.live && d.out.snap.is_none())?;
        d.out.grab.map(|(grab, at)| (grab, p3(at, d.z)))
    }

    /// The overlays: the preview of a drag, else the handles and the temporary dimensions of the
    /// selection.
    #[must_use]
    #[allow(
        clippy::too_many_lines,
        reason = "dimensions, then handles, as one list"
    )]
    pub fn overlays(
        &self,
        snapshot: &Snapshot,
        selection: &[ObjectId],
        frame: &Frame,
        unit: UnitSettings,
        separator: char,
    ) -> Vec<ProductOverlay> {
        let mut out = Vec::new();
        if let Some(d) = self
            .drag
            .as_ref()
            .filter(|d| d.live && !matches!(d.what, What::DimEnd { .. }))
        {
            out.extend(d.out.origin.iter().cloned());
            if d.out.refused.is_some() {
                out.extend(
                    d.out
                        .ghost
                        .iter()
                        .map(|o| o.clone().colored(OverlayColor::Warning)),
                );
            } else {
                out.extend(d.out.ghost.iter().cloned());
            }
            for [a, b] in &d.out.guides {
                out.push(
                    ProductOverlay::Line {
                        from: p3(*a, d.z),
                        to: p3(*b, d.z),
                    }
                    .colored(OverlayColor::Muted),
                );
            }
            out.extend(drag_marker(d));
            // A curved wall says its values by the pointer and leaves this label empty.
            if let Some((at, text)) = &d.out.label
                && (d.out.refused.is_some() || !text.is_empty())
            {
                let label = |text: &String| ProductOverlay::Label {
                    at: *at,
                    text: text.clone(),
                };
                out.push(match &d.out.refused {
                    Some(reason) => label(&wrapped(reason)).colored(OverlayColor::Warning),
                    None => label(text),
                });
            }
            return out;
        }
        for dim in self.measured(snapshot, selection, frame, unit, separator) {
            let keep = self.kept(snapshot, &dim, frame).is_some();
            draw_dim(&mut out, &dim, frame, unit, separator, keep);
        }
        if let Some(edit) = &self.edit {
            let refused = edit.refused.is_some();
            out.extend(edit.ghost.iter().cloned().map(|o| match o {
                ProductOverlay::Styled { .. } => o,
                o if refused => o.colored(OverlayColor::Warning),
                o => o,
            }));
        }
        if let Some(d) = self.drag.as_ref().filter(|d| d.live) {
            out.extend(drag_marker(d));
        }
        let seen = shown(selection, &self.unseen);
        let handles = if self.side {
            side_handles(snapshot, &seen, frame)
        } else {
            handles(snapshot, &seen, frame)
        };
        for h in handles {
            let hovered = self.hover == Some(Hit::Handle(h.kind));
            let color = if hovered {
                OverlayColor::Warning
            } else {
                OverlayColor::Accent
            };
            let ring = shape(frame, &h);
            if let HandleKind::Rotate = h.kind
                && let Some((_, center, z)) = rotation_of(snapshot, &seen)
            {
                out.push(
                    ProductOverlay::Line {
                        from: p3(center, z),
                        to: Point3::new(h.at[0], h.at[1], h.at[2]),
                    }
                    .colored(OverlayColor::Muted),
                );
            }
            out.push(
                ProductOverlay::Fill {
                    rings: vec![ring.clone()],
                }
                .colored(color),
            );
            let mut closed = ring.clone();
            closed.extend(ring.first().copied());
            out.push(
                ProductOverlay::Path {
                    points: closed,
                    dashed: false,
                }
                .colored(color),
            );
        }
        out
    }
}

/// One temporary dimension: its lines, value, end dots or fixed-end marks and the keep mark.
fn draw_dim(
    out: &mut Vec<ProductOverlay>,
    dim: &Dim,
    frame: &Frame,
    unit: UnitSettings,
    separator: char,
    keep: bool,
) {
    let z = dim.z;
    let muted = |from: V2, to: V2| {
        ProductOverlay::Line {
            from: p3(from, z),
            to: p3(to, z),
        }
        .colored(OverlayColor::Muted)
    };
    let (a, b) = dim.drawn(frame);
    let anchor = dim.anchor(frame);
    let px = frame.px(anchor);
    if dim.has_line() {
        let path = dim.path(frame);
        out.extend(path.windows(2).map(|w| muted(w[0], w[1])));
        let ticks = [
            path.first().zip(path.get(1)),
            path.last().zip(path.iter().rev().nth(1)),
        ];
        for (end, next) in ticks.into_iter().flatten() {
            let along = [next[0] - end[0], next[1] - end[1]];
            let t = 6.0 * px / along[0].hypot(along[1]).max(1.0e-9);
            out.push(muted(
                [end[0] - along[1] * t, end[1] + along[0] * t],
                [end[0] + along[1] * t, end[1] - along[0] * t],
            ));
        }
        for (from, to) in [(dim.fixed, a), (dim.moving, b)] {
            if dist2(from, to) > 1.0e-9 {
                out.push(muted(from, to));
            }
        }
    }
    out.extend(dim.extra().iter().map(|[from, to]| muted(*from, *to)));
    let mut mark = |at: V3, offsets: &[[f64; 2]]| {
        let ring: Vec<Point3> = offsets
            .iter()
            .map(|[x, y]| frame.shifted(at, *x, *y))
            .collect();
        out.push(ProductOverlay::Fill { rings: vec![ring] }.colored(OverlayColor::Accent));
    };
    let square = |r: f64| [[-r, -r], [r, -r], [r, r], [-r, r]];
    if dim.measure == Measure::Gap {
        for end in [a, b] {
            mark([end[0], end[1], z], &square(3.0));
        }
    } else if let (Some(_), Some((a, b))) = (dim.stays(), dim.marks(frame)) {
        // A pin on the end that stays, an arrow on the one that moves.
        mark([a[0], a[1], z], &square(4.5));
        let [from, to] = [a, b].map(|p| frame.screen([p[0], p[1], z]));
        let n = (to[0] - from[0]).hypot(to[1] - from[1]).max(1.0e-9);
        let (x, y) = ((to[0] - from[0]) / n, (from[1] - to[1]) / n);
        mark(
            [b[0], b[1], z],
            &[
                [x * 8.0, y * 8.0],
                [-y * 5.0 - x * 2.0, x * 5.0 - y * 2.0],
                [y * 5.0 - x * 2.0, -x * 5.0 - y * 2.0],
            ],
        );
    }
    // Placed exactly where it is clicked: `keep_clear` has already set the labels apart.
    let label = ProductOverlay::AnchoredLabel {
        at: frame.shifted(anchor, 8.0, 8.0),
        text: dim.text(unit, separator),
        horizontal: HAlign::Left,
        vertical: VAlign::Bottom,
        rotation: frame.right[1].atan2(frame.right[0]),
        size: LabelSize::Points(13.0),
        plate: true,
    };
    out.push(label.colored(if dim.measure == Measure::Width {
        OverlayColor::Muted
    } else {
        OverlayColor::Accent
    }));
    if keep {
        let (_, high) = dim.plate(unit, separator);
        let (x, y) = (high[0] + KEEP_PIXELS, 15.0);
        for (from, to) in [([-4.0, 0.0], [4.0, 0.0]), ([0.0, -4.0], [0.0, 4.0])] {
            out.push(
                ProductOverlay::Line {
                    from: frame.shifted(anchor, x + from[0], y + from[1]),
                    to: frame.shifted(anchor, x + to[0], y + to[1]),
                }
                .colored(OverlayColor::Accent),
            );
        }
    }
}

/// The outline of a handle on the screen.
fn shape(frame: &Frame, h: &Handle) -> Vec<Point3> {
    let r = HANDLE_HALF;
    let offsets: Vec<[f64; 2]> = match h.kind {
        HandleKind::End { .. }
        | HandleKind::Edge {
            edge: Edge::Start | Edge::End,
            ..
        } => vec![[-r, -r], [r, -r], [r, r], [-r, r]],
        HandleKind::ArcMiddle(_) => vec![
            [0.0, -r - 1.0],
            [r + 1.0, 0.0],
            [0.0, r + 1.0],
            [-r - 1.0, 0.0],
        ],
        HandleKind::ArcCenter(_) => vec![[-r, 0.0], [0.0, r], [r, 0.0], [0.0, -r]],
        HandleKind::Top { .. } | HandleKind::Edge { .. } => vec![
            [0.0, -r - 2.0],
            [r + 2.0, 0.0],
            [0.0, r + 2.0],
            [-r - 2.0, 0.0],
        ],
        HandleKind::Rotate => (0..10)
            .map(|k| {
                let a = f64::from(k) * PI / 5.0;
                [(r + 1.0) * a.cos(), (r + 1.0) * a.sin()]
            })
            .collect(),
        HandleKind::FlipHand(_) => vec![[-r, -r], [r + 1.0, 0.0], [-r, r]],
        HandleKind::FlipFacing(_) => vec![[-r, -r], [r, -r], [0.0, r + 1.0]],
        HandleKind::RoofVertex { .. }
        | HandleKind::RampStart(_)
        | HandleKind::RampEnd(_)
        | HandleKind::MemberEnd { .. }
        | HandleKind::Pull { .. }
        | HandleKind::RailingPoint { .. } => vec![[-r, -r], [r, -r], [r, r], [-r, r]],
        HandleKind::Cut {
            grip: Grip::Start | Grip::End,
            ..
        } => vec![[-r, -r], [r, -r], [r, r], [-r, r]],
        HandleKind::RampWidth(_) | HandleKind::Cut { .. } => {
            vec![[0.0, -r], [r, 0.0], [0.0, r], [-r, 0.0]]
        }
        HandleKind::RoofEdge { .. } => vec![[0.0, -r], [r, 0.0], [0.0, r], [-r, 0.0]],
    };
    offsets
        .into_iter()
        .map(|[x, y]| frame.shifted(h.at, x, y))
        .collect()
}
