//! The interaction of one tab: the wall tool behind the viewport's pointer, the command panel and
//! the toolbar. It translates the shell's events for [`crate::wall_tool::Tool`] and its state into
//! what the shell shows (the prompt, the option bar, the rubber band and the cursor).
//!
//! A click on the viewport answers the tool's point prompt at the point the shell resolved on the
//! plane of the storey's level ([`work_plane`]); cursor positions snap to a 10 mm grid. With no
//! prompt active the click is left to the viewport, which selects. The shell carries out its own
//! commands (file, undo, selection) itself; every other command a menu item, a key or a toolbar
//! button starts arrives as an invoked intent, and the wall command starts the tool.
//!
//! Typed numbers follow the interface language: where the prompt cannot take a point, a decimal
//! comma is read as the decimal point in a language that writes one. A point's coordinates are
//! separated by a comma in the foundation's point entry, so a point is typed `3.5,2` in every
//! language.

mod attach;
mod band;
mod corners;
mod film;
mod geometry;
mod habits;
mod in_place;
pub(crate) use habits::select_intent;
mod outcome;
mod sketch;
mod types;
mod views;

pub use types::upgrade_invocation;

pub use habits::{GRID_SETTING, SNAP_SETTING};

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

use arc_app::application::{Application, TabId};
use arc_app::shell::{
    ContextEntry, Interaction, InteractionContext, InteractionOutput, KeyInput, KeyReply,
    ViewRequest,
};
use arc_app::telemetry;
use arc_base::math::{Point3, Vector3};
use arc_base::{Error, ObjectId, Result};
use arc_command::prompt::{Accept, Prompt};
use arc_command::{Invocation, Invoker, Registry, Roots, Session};
use arc_ui::egui::PointerButton;
use arc_ui::{
    DynamicEvent, Intent, LineAction, LineStatus, Localize, OptionControl, PointerEvent,
    PointerKind, ProductOverlay, PromptControls, WorkPlane,
};
use archbuilder_commands::annotation::REATTACH;
use archbuilder_commands::coordinates::COORDINATES_QUERY;
use archbuilder_commands::floor::{FLOOR_ADD_HOLE, FLOOR_CREATE};
use archbuilder_commands::floor_slope::FLOOR_SET_SLOPE;
use archbuilder_commands::measure::MEASURE;
use archbuilder_commands::member_shape::{BEAM_BEND, BEAM_CRANK, COLUMN_LEAN};
use archbuilder_commands::modify::MODIFY_MOVE;
use archbuilder_commands::outline;
use archbuilder_commands::roof::ROOF_CREATE;
use archbuilder_commands::roof_extrusion::ROOF_EXTRUSION_CREATE;
use archbuilder_commands::room::ROOM_PLACE;
use archbuilder_commands::selection::{SET_CREATE, SET_SELECT};
use archbuilder_commands::stair::STAIR_CREATE;
use archbuilder_commands::stats::STATISTICS;
use archbuilder_commands::structure::LANGUAGE_SETTING;
use archbuilder_commands::wall::{OBJECT_DELETE, WALL_CREATE, WALL_DELETE};
use archbuilder_io::command::EXPORT_IFC;
use archbuilder_model::floor::flatten_edge;
use archbuilder_model::spatial;
use archbuilder_model::wall::LocationLine;
use std::path::{Path, PathBuf};

use crate::display_dialog::Shown;
use crate::floor_tool::{FloorTool, OutlineBox};
use crate::insert_tool::{Hover, InsertTool, command as insert_command, kind_named};
use crate::modify_tool::{ModifyTool, command_named};
use crate::picker::Picker;
use crate::room_tool::RoomTool;
use crate::stair_tool::StairTool;
use crate::wall_tool::{Env, Tool, ValueBox, storey_for};

/// The seed of an invocation from the controller's counter `state`: the SplitMix64 output, not
/// the counter. The command context mixes the snapshot revision in as a multiple of the same
/// constant the counter steps by, so raw counter values `a` and `b` met at revisions `b` and `a`
/// would give two invocations one stream of identifiers ("already exists").
fn mixed(state: u64) -> u64 {
    let mut z = state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The commands whose button starts their prompts once, on the stair tool's machinery.
const PROMPTED: [&str; 25] = [
    archbuilder_commands::road_levels::ROAD_LEVEL,
    archbuilder_commands::walk::VIEW_CREATE_WALK,
    COLUMN_LEAN,
    BEAM_BEND,
    BEAM_CRANK,
    archbuilder_commands::vault::VAULT_CREATE,
    archbuilder_commands::vault::DOME_CREATE,
    archbuilder_commands::wall_band::WALL_ADD_BAND,
    archbuilder_io::underlay::UNDERLAY_ALIGN,
    archbuilder_commands::annotation::REPLACE_TEXT,
    archbuilder_commands::run::DUCT_CREATE,
    archbuilder_commands::run::PIPE_CREATE,
    archbuilder_commands::run::TRAY_CREATE,
    archbuilder_commands::run::CONDUIT_CREATE,
    archbuilder_commands::run::SYSTEM_CREATE,
    archbuilder_commands::run::SYSTEM_ASSIGN,
    archbuilder_commands::family_project::COMPONENT_PLACE,
    FLOOR_SET_SLOPE,
    ROOF_EXTRUSION_CREATE,
    archbuilder_commands::roof_parts::DORMER_CREATE,
    archbuilder_commands::roof_parts::SKYLIGHT_CREATE,
    archbuilder_commands::stair::STAIR_CREATE_SKETCH,
    SET_CREATE,
    SET_SELECT,
    COORDINATES_QUERY,
];

/// The commands whose button starts a tool that asks again after each element it made.
const REPEATED: [&str; 36] = [
    archbuilder_commands::in_place::FAMILY_DRAW,
    archbuilder_commands::in_place::FAMILY_TURN,
    archbuilder_commands::in_place::FAMILY_SWEEP,
    archbuilder_commands::in_place::FAMILY_DRAW_ADD,
    archbuilder_commands::in_place::FAMILY_DRAW_CUT,
    archbuilder_commands::in_place::COMPONENT_SPAN,
    archbuilder_commands::concrete::RETAINING_WALL_CREATE,
    archbuilder_commands::concrete::BEAM_HOLE,
    MEASURE,
    archbuilder_commands::framing::TRUSS_CREATE,
    archbuilder_commands::foundation::FOOTING_CREATE,
    archbuilder_commands::foundation::FOOTING_STRIP,
    archbuilder_commands::foundation::PILE_CREATE,
    archbuilder_commands::foundation::PILE_CAP_CREATE,
    archbuilder_commands::structural::COLUMN_CREATE,
    archbuilder_commands::structural::BEAM_CREATE,
    archbuilder_commands::structural::BRACE_CREATE,
    STAIR_CREATE,
    archbuilder_commands::circulation::RAILING_CREATE,
    archbuilder_commands::circulation::RAMP_CREATE,
    archbuilder_commands::elevator::ELEVATOR_CREATE,
    archbuilder_commands::elevator::ESCALATOR_CREATE,
    archbuilder_commands::elevator::MOVING_WALK_CREATE,
    archbuilder_commands::spaces::SEPARATION_CREATE,
    archbuilder_commands::mass::MASS_CREATE,
    archbuilder_commands::mass::MASS_PUSH,
    archbuilder_commands::mass::MASS_WALL,
    archbuilder_commands::mass::MASS_CURTAIN,
    archbuilder_commands::spaces::AREA_CREATE,
    archbuilder_commands::site::TERRAIN_CREATE,
    archbuilder_commands::site::PAD_CREATE,
    archbuilder_commands::site::PROPERTY_LINE_CREATE,
    archbuilder_commands::site::REGION_CREATE,
    archbuilder_commands::site::PARKING_CREATE,
    archbuilder_commands::earth::ROAD_CREATE,
    archbuilder_commands::planting::PLANT,
];

/// The commands whose window sends what was set there and leaves the parameter named here to be
/// asked in the view.
const PLACED: [(&str, &str); 9] = [
    (archbuilder_commands::drainage::DRAINAGE_SITE, "to"),
    (archbuilder_commands::arcades::ARCADE_CREATE, "start"),
    (archbuilder_commands::casework::CABINET_PLACE, "point"),
    (archbuilder_commands::numbering::RENUMBER_ALONG, "points"),
    (archbuilder_commands::landscape::ENCLOSE, "points"),
    (archbuilder_commands::seating::SEATING_PLACE, "start"),
    (archbuilder_commands::lettering::LETTERING_PLACE, "point"),
    (archbuilder_commands::hearth::FIREPLACE_PLACE, "point"),
    (archbuilder_commands::hearth::POOL_CREATE, "points"),
];

/// The commands that read the file of a record again, each with the kind of the record.
const RELOADS: [(&str, &str); 6] = [
    (
        archbuilder_io::underlay::UNDERLAY_TRACE,
        archbuilder_model::types::UNDERLAY,
    ),
    (
        archbuilder_io::follow::FOLLOW,
        archbuilder_model::types::LINK,
    ),
    (
        archbuilder_io::follow::TAKE_OVER,
        archbuilder_model::types::LINK,
    ),
    (
        archbuilder_io::scan_terrain::FROM_SCAN,
        archbuilder_model::types::LINK,
    ),
    (
        archbuilder_io::underlay::UNDERLAY_RELOAD,
        archbuilder_model::types::UNDERLAY,
    ),
    (
        archbuilder_io::link::LINK_RELOAD,
        archbuilder_model::types::LINK,
    ),
];
/// How often the window looks for the points of a scan that is being read.
const SCAN_REST: std::time::Duration = std::time::Duration::from_millis(250);

/// The commands of [`REPEATED`] that take no storey: their elements belong to the site, or they
/// change the selected body.
pub(crate) const NO_STOREY: [&str; 8] = [
    archbuilder_commands::in_place::FAMILY_DRAW_ADD,
    archbuilder_commands::in_place::FAMILY_DRAW_CUT,
    archbuilder_commands::site::TERRAIN_CREATE,
    archbuilder_commands::site::PAD_CREATE,
    archbuilder_commands::site::PROPERTY_LINE_CREATE,
    archbuilder_commands::site::REGION_CREATE,
    archbuilder_commands::site::PARKING_CREATE,
    archbuilder_commands::earth::ROAD_CREATE,
];

/// The detail commands and those that draw a path of clicked points in the plan.
pub(crate) const DETAILS: [&str; 16] = [
    archbuilder_commands::crop::VIEW_DRAW_CROP,
    archbuilder_commands::detail_set::DETAIL_INSERT,
    archbuilder_commands::travel::TRAVEL_PATH,
    archbuilder_commands::detail::DETAIL_COMPONENT,
    archbuilder_commands::detail::PLAN_REGION,
    archbuilder_commands::detail::MATCHLINE,
    archbuilder_commands::model_view::VIEW_CREATE_STEPPED,
    archbuilder_commands::detail::LEGENDS[0].0,
    archbuilder_commands::detail::LEGENDS[1].0,
    archbuilder_commands::detail::LEGENDS[2].0,
    archbuilder_commands::revision::REVISION_CLOUD,
    archbuilder_commands::detail::DETAIL_LINE,
    archbuilder_commands::detail::DETAIL_REGION,
    archbuilder_commands::detail::DETAIL_MASK,
    archbuilder_commands::detail::DETAIL_INSULATION,
    archbuilder_commands::detail::DETAIL_BREAK,
];

/// The commands of the path tool that also take their points in a section or elevation.
const SIDE_PATHS: [&str; 8] = [
    archbuilder_commands::measure::MEASURE,
    archbuilder_commands::detail_set::DETAIL_INSERT,
    archbuilder_commands::detail::DETAIL_COMPONENT,
    archbuilder_commands::detail::DETAIL_LINE,
    archbuilder_commands::detail::DETAIL_REGION,
    archbuilder_commands::detail::DETAIL_MASK,
    archbuilder_commands::detail::DETAIL_INSULATION,
    archbuilder_commands::detail::DETAIL_BREAK,
];

/// The commands whose button starts the datum tool: its points are clicked in the plan.
const DATUM_COMMANDS: [&str; 3] = [
    archbuilder_commands::datum::GRID_CREATE,
    archbuilder_commands::datum::REFERENCE_PLANE_CREATE,
    archbuilder_commands::model_view::VIEW_CREATE_SECTION,
];

const ESCAPE_SAID: Message = Message {
    message_id: "ab-escape-said",
};
const CODE_SAID: Message = Message {
    message_id: "ab-code-said",
};
const ACCESS_SAID: Message = Message {
    message_id: "ab-access-said",
};
const HANGERS_SAID: Message = Message {
    message_id: "ab-hangers-said",
};
const OPENINGS_SAID: Message = Message {
    message_id: "ab-openings-said",
};
const LOADS_SAID: Message = Message {
    message_id: "ab-loads-said",
};
const SYSTEMS_SIZED: Message = Message {
    message_id: "ab-systems-sized",
};
const FRAME_SOLVED: Message = Message {
    message_id: "ab-frame-solved",
};

/// The rows of the report of a solved frame that are listed.
const FRAME_ROWS: usize = 20;

/// One line per element of a solved frame, the largest values of its pieces, the most bent first.
fn frame_table(value: &serde_json::Value) -> Vec<String> {
    let mut rows: std::collections::BTreeMap<(&str, &str), [f64; 4]> =
        std::collections::BTreeMap::new();
    let members = value.get("members").and_then(serde_json::Value::as_array);
    for m in members.into_iter().flatten() {
        let text = |key| m.get(key).and_then(serde_json::Value::as_str);
        let row = rows
            .entry((
                text("name").unwrap_or_default(),
                text("element").unwrap_or_default(),
            ))
            .or_default();
        for (slot, key) in row
            .iter_mut()
            .zip(["moment", "shear", "axial", "deflection"])
        {
            let n = m
                .get(key)
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(0.0);
            if n.abs() >= slot.abs() {
                *slot = n;
            }
        }
    }
    let mut rows: Vec<_> = rows.into_iter().collect();
    rows.sort_by(|a, b| b.1[0].total_cmp(&a.1[0]));
    let more = rows.len().saturating_sub(FRAME_ROWS);
    let mut out: Vec<String> = rows
        .into_iter()
        .take(FRAME_ROWS)
        .map(|((name, _), [moment, shear, axial, sag])| {
            format!(
                "{name}: M {:.1} kNm, V {:.1} kN, N {:.1} kN, f {:.1} mm",
                moment / 1000.0,
                shear / 1000.0,
                axial / 1000.0,
                sag * 1000.0
            )
        })
        .collect();
    if more > 0 {
        out.push(format!("+{more}"));
    }
    out
}

const SYSTEMS_CHECKED: Message = Message {
    message_id: "ab-systems-checked",
};

/// The report of `archbuilder.model.statistics` as one line: the elements by kind, then the
/// types, views and selection sets.
fn statistics_text(localizer: &arc_app::locale::Localizer, value: &serde_json::Value) -> String {
    let count = |key: &str| {
        arc_base::error::Value::Int(
            value
                .get(key)
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0),
        )
    };
    let kinds: Vec<String> = value
        .get("by_kind")
        .and_then(serde_json::Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|k| {
            let key = k.get("kind")?.as_str()?;
            let n = k.get("count")?.as_i64()?;
            let name = crate::properties::kind_message(key)
                .map_or_else(|| key.to_owned(), |id| localizer.format(id, &[]).text);
            Some(format!("{name} {n}"))
        })
        .collect();
    localizer
        .format(
            STATISTICS_REPORT.message_id,
            &[
                ("elements", count("elements")),
                ("kinds", arc_base::error::Value::Text(kinds.join(", "))),
                ("types", count("element_types")),
                ("views", count("views")),
                ("sets", count("selection_sets")),
            ],
        )
        .text
}

const PURGED: Message = Message {
    message_id: "ab-notice-purged",
};
const PURGE_NOTHING: Message = Message {
    message_id: "ab-notice-purge-nothing",
};
const STANDARDS_DONE: Message = Message {
    message_id: "ab-notice-standards",
};

const STATISTICS_REPORT: Message = Message {
    message_id: "ab-statistics-report",
};

/// A message of the application, named by identifier.
struct Message {
    message_id: &'static str,
}
/// The question of a tab whose session of in-place modeling would be lost.
const DRAFT_LOST: Message = Message {
    message_id: "ab-dialog-in-place-unfinished",
};

const MOVED: Message = Message {
    message_id: "ab-notice-moved",
};
const END_MOVED: Message = Message {
    message_id: "ab-notice-end-moved",
};
const ELEMENTS: Message = Message {
    message_id: "ab-notice-elements",
};
const FOLLOW: Message = Message {
    message_id: "ab-notice-follow",
};
const ROOM_SEATED: Message = Message {
    message_id: "ab-notice-room-seated",
};
const ROOM_LEFT: Message = Message {
    message_id: "ab-notice-room-left",
};
const UNDONE: Message = Message {
    message_id: "ab-notice-undone",
};
const PROPOSAL: Message = Message {
    message_id: "ab-notice-proposal",
};
const REDONE: Message = Message {
    message_id: "ab-notice-redone",
};
const CORNER_OPEN: Message = Message {
    message_id: "ab-corner-open",
};
const OFFER_JOIN: Message = Message {
    message_id: "ab-offer-join",
};
const OFFER_LEAVE: Message = Message {
    message_id: "ab-offer-leave",
};
thread_local! {
    /// Escape was pressed since the canvas last looked: it closes the offer. The keymap passes no
    /// Escape on while nothing runs and nothing is selected, so it is read from the input.
    static ESCAPED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
const OUT_OF_RANGE: Message = Message {
    message_id: "ab-edit-too-far",
};
const DRAG_GONE: Message = Message {
    message_id: "ab-drag-gone",
};
const CHIP: Message = Message {
    message_id: "ab-gesture-chip",
};
const CHIP_PINNED: Message = Message {
    message_id: "ab-gesture-pinned",
};
const CHIP_TAKE_CORNER: Message = Message {
    message_id: "ab-gesture-take-corner",
};
const CHIP_LEAVE_CORNER: Message = Message {
    message_id: "ab-gesture-leave-corner",
};
const CHIP_LEAVE_NEIGHBORS: Message = Message {
    message_id: "ab-gesture-leave-neighbors",
};
const CHIP_TAKE_NEIGHBORS: Message = Message {
    message_id: "ab-gesture-take-neighbors",
};
const ARC_READOUT: Message = Message {
    message_id: "ab-gesture-arc",
};
const SNAP_PAIR: Message = Message {
    message_id: "ab-snap-pair",
};

/// What a delete says when doors and windows went with their wall.
const INSERTS_DELETED: Message = Message {
    message_id: "ab-notice-inserts-deleted",
};

/// What a modify command says of the walls it could not reconnect.
const MODIFY_UNJOINED: Message = Message {
    message_id: "ab-notice-modify-unjoined",
};

/// What a modify command says of a door or window that now opens into another wall.
const MODIFY_MEETS: Message = Message {
    message_id: "ab-notice-modify-meets",
};

/// The readout of a measurement, and what three points and more add.
const MEASURED: Message = Message {
    message_id: "ab-notice-measured",
};
const MEASURED_ANGLE: Message = Message {
    message_id: "ab-notice-measured-angle",
};
const MEASURED_AREA: Message = Message {
    message_id: "ab-notice-measured-area",
};

/// The readout of a coordinate query, and its map part.
const COORDINATES_READOUT: Message = Message {
    message_id: "ab-notice-coordinates",
};
const COORDINATES_MAP: Message = Message {
    message_id: "ab-notice-coordinates-map",
};

/// The point a click picked, echoed in the history.
const PICKED_POINT: Message = Message {
    message_id: "ab-notice-picked-point",
};

/// What a move or copy says when floor edges stopped following a wall.
const MODIFY_DISSOCIATED: Message = Message {
    message_id: "ab-notice-modify-dissociated",
};

/// What an export says when it wrote the file.
const IFC_EXPORTED: Message = Message {
    message_id: "ab-notice-ifc-exported",
};

/// What an export says when its loss report is not empty.
const IFC_LOSS: Message = Message {
    message_id: "ab-notice-ifc-loss",
};

/// What a mesh export says when it wrote the file.
const MESH_EXPORTED: Message = Message {
    message_id: "ab-notice-mesh-exported",
};

/// What a mesh export says when its loss report is not empty.
const MESH_LOSS: Message = Message {
    message_id: "ab-notice-mesh-loss",
};

/// What a publication says when it wrote the file.
const PUBLISHED: Message = Message {
    message_id: "ab-notice-published",
};

/// What a typed command with a file says when it ran.
const FILE_COMMAND_DONE: Message = Message {
    message_id: "ab-notice-file-command-done",
};

/// What a delete says when walls lost the roof or floor their top was attached to.
const WALLS_DETACHED: Message = Message {
    message_id: "ab-notice-walls-detached",
};

/// What a delete says when floor edges lost their wall.
const FLOOR_EDGES_FROZEN: Message = Message {
    message_id: "ab-notice-floor-edges-frozen",
};

/// What `place_all` says of the slivers it skipped.
const ROOM_SLIVERS: Message = Message {
    message_id: "ab-notice-room-slivers",
};

/// What a paste says when the new objects lie exactly on others.
const PASTE_ON_TOP: Message = Message {
    message_id: "ab-notice-paste-on-top",
};

/// Whether a wall among `created` (identifiers as text) has the same baseline as another wall of its
/// storey.
fn pasted_on_top(snapshot: &arc_doc::Snapshot, created: &[String]) -> bool {
    let walls: Vec<(String, Option<ObjectId>, archbuilder_model::wall::Wall)> =
        spatial::objects(snapshot, archbuilder_model::types::WALL)
            .iter()
            .filter_map(|o| {
                archbuilder_model::wall::Wall::from_values(&o.values)
                    .map(|w| (o.id.to_string(), o.header.owner, w))
            })
            .collect();
    walls
        .iter()
        .filter(|(id, ..)| created.contains(id))
        .any(|(id, storey, a)| {
            walls.iter().any(|(other, on, b)| {
                other != id && on == storey && a.start == b.start && a.end == b.end
            })
        })
}

/// The view ray through the pointer, given the point it has on the level plane: from the eye
/// through that point, or along the view direction in an orthographic view.
fn view_ray(cx: &InteractionContext<'_>, m: Point3) -> Option<crate::insert_tool::Ray> {
    let camera = cx.camera();
    Some(match camera.projection() {
        arc_geom::Projection::Perspective { .. } => {
            let eye = camera.eye();
            (
                [eye.x, eye.y, eye.z],
                [m.x - eye.x, m.y - eye.y, m.z - eye.z],
            )
        }
        arc_geom::Projection::Orthographic { .. } => {
            let f = camera.forward();
            (
                [m.x - f.x * 1.0e4, m.y - f.y * 1.0e4, m.z - f.z * 1.0e4],
                [f.x, f.y, f.z],
            )
        }
    })
}

/// How far from the top right corner of the viewport the view cube reaches, in pixels.
const CUBE_CLEARANCE: f64 = 150.0;
/// How far a label near the view cube moves to the left of the cursor, in pixels.
const CUBE_LABEL_SHIFT: f64 = 140.0;

/// How far from an object a point of a plan view still picks it, in pixels.
const PICK_PIXELS: f64 = 5.0;
/// How long after a typed shortcut an empty Enter still counts as confirming it.
/// The shell's line for a command ended without finishing (`*Cancel*`).
const CANCELLED: &str = "app-history-cancel";

/// The snap step of the cursor on the level plane, in meters.
pub const GRID: f64 = 0.01;

/// The height the camera shows, at its target for a perspective one, in meters.
fn visible_height(camera: &arc_geom::view::ViewFrame) -> f64 {
    match camera.projection() {
        arc_geom::view::Projection::Orthographic { height } => height,
        arc_geom::view::Projection::Perspective { vertical_fov } => {
            2.0 * (camera.target() - camera.eye()).norm() * (vertical_fov / 2.0).tan()
        }
    }
}

/// The outlines and tints that mark elements in the open plan view: their own lines and the
/// boundaries of their own cut regions, from the drawing's back-links. A fill joined with other
/// elements (one region of a material across several walls) is not outlined: it is not the
/// element's alone, and the element's own cut lines mark it.
fn plan_highlight(
    snapshot: &arc_doc::Snapshot,
    view: ObjectId,
    selection: &[ObjectId],
) -> Vec<ProductOverlay> {
    use arc_draft::display::Shape;
    let Some(built) = crate::plan_state::peek(snapshot, view) else {
        return Vec::new();
    };
    let z = built.level + 0.02;
    let mut out = Vec::new();
    let path = |points: &[[f64; 2]], closed: bool| ProductOverlay::Path {
        points: points
            .iter()
            .chain(closed.then(|| points.first()).flatten())
            .map(|p| Point3::new(p[0], p[1], z))
            .collect(),
        dashed: false,
    };
    let rooms = |id: &ObjectId| -> Vec<Vec<[f64; 2]>> {
        archbuilder_model::room::of_storey(snapshot, built.storey)
            .iter()
            .find(|e| e.id == *id)
            .map(|e| e.footprint.loops())
            .unwrap_or_default()
    };
    let fill = |rings: &[Vec<[f64; 2]>]| ProductOverlay::Fill {
        rings: rings
            .iter()
            .map(|r| r.iter().map(|p| Point3::new(p[0], p[1], z)).collect())
            .collect(),
    };
    for id in selection.iter().take(1000) {
        let kind = spatial::type_of(snapshot, *id);
        // A room is a region of the plan, whether or not the drawing colors it.
        if kind.as_deref() == Some(archbuilder_model::types::ROOM) {
            let loops = rooms(id);
            out.extend(loops.iter().map(|l| path(l, true)));
            out.push(fill(&loops));
            continue;
        }
        // The tint of a floor is its area; any other tint, such as a shadow, is not the body.
        let area = matches!(
            kind.as_deref(),
            Some(archbuilder_model::types::FLOOR | archbuilder_model::types::AREA)
        );
        for (pass, index) in built.primitives_of(*id).into_iter().take(4000) {
            let Some(result) = built.results().get(pass).copied() else {
                continue;
            };
            let (Some(primitive), Some(link)) =
                (result.list.primitives.get(index), result.links.get(index))
            else {
                continue;
            };
            if link.source != *id || !link.joined.is_empty() {
                continue;
            }
            match &primitive.shape {
                Shape::Stroke { curve, .. } => {
                    out.push(path(&archbuilder_model::plan::flatten(curve), false));
                }
                Shape::Region(region)
                    if area
                        || primitive
                            .color
                            .as_ref()
                            .is_none_or(|c| c.value.rgba.a >= 1.0) =>
                {
                    for (outer, holes) in archbuilder_model::cleanup::flatten_parts(region) {
                        out.push(path(&outer, true));
                        out.extend(holes.iter().map(|h| path(h, true)));
                        let rings: Vec<_> = std::iter::once(outer).chain(holes).collect();
                        out.push(fill(&rings));
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// The objects the drawing of the plan view `view` has under `at` (within `aperture`), in the
/// picking order of the model: what a click, a hover and a drag in a plan view take. While the
/// drawing is not built, only the selected ones, so that they can still be held.
fn plan_candidates(
    snapshot: &arc_doc::Snapshot,
    view: ObjectId,
    at: [f64; 2],
    aperture: f64,
    selection: &[ObjectId],
) -> Vec<ObjectId> {
    let stack = |only: &std::collections::BTreeSet<ObjectId>| {
        archbuilder_model::pick::stack_of(snapshot, &[], at, aperture, None, Some(only))
    };
    match crate::plan_state::hits(snapshot, view, at, aperture) {
        Some(hits) => {
            let under = stack(&hits.all());
            hits.filter(under)
        }
        None if selection.is_empty() => Vec::new(),
        None => {
            let shown = in_plan(snapshot, view);
            stack(&selection.iter().copied().collect())
                .into_iter()
                .filter(|id| shown(*id))
                .collect()
        }
    }
}

/// Whether the plan view `view` shows an element, as far as its storey and its temporary hides
/// tell: for while its drawing cannot say.
fn in_plan(snapshot: &arc_doc::Snapshot, view: ObjectId) -> impl Fn(ObjectId) -> bool + '_ {
    let filter = crate::plan_state::filter(view);
    let storey = crate::plan_state::storey_of(snapshot, view).map(|(s, _)| s);
    move |id| {
        filter.shows(id)
            && storey.is_none_or(|s| storey_above(snapshot, id).is_none_or(|of| of == s))
    }
}

/// What the elements of `selection` are; none when it holds no element, only records of the
/// project's structure or nothing.
fn picked(snapshot: &arc_doc::Snapshot, selection: &[ObjectId]) -> Option<crate::chrome::Picked> {
    use crate::chrome::Picked;
    use archbuilder_model::types;
    let mut kinds = selection
        .iter()
        .filter_map(|id| spatial::type_of(snapshot, *id))
        .filter(|k| {
            ![
                types::PROJECT,
                types::SITE,
                types::BUILDING,
                types::STOREY,
                types::LEVEL,
                types::PLAN_VIEW,
                types::MODEL_VIEW,
                types::SHEET,
                types::SCHEDULE,
            ]
            .contains(&k.as_str())
                // A type chosen in the browser is no element of the drawing.
                && !k.ends_with("_type")
        })
        .map(|k| match k.as_str() {
            types::WALL => Picked::Walls,
            types::DOOR | types::WINDOW => Picked::Openings,
            types::FLOOR | types::CEILING | types::SHAFT | types::VERTICAL_OPENING => {
                Picked::Floors
            }
            _ => Picked::Other,
        });
    let first = kinds.next()?;
    Some(if kinds.all(|k| k == first) {
        first
    } else {
        Picked::Other
    })
}

/// The plane point input lands on: the level plane of the storey the wall tool draws on (the
/// selection's storey, else the lowest), for [`arc_app::shell::ShellConfig::work_plane`].
#[must_use]
pub fn work_plane(app: &Application, tab: TabId, selection: &[ObjectId]) -> Option<WorkPlane> {
    let snapshot = app.tab(tab).ok()?.document().snapshot();
    // In a plan view the tools work on the view's storey.
    let planned = crate::plan_state::current_in(tab, &snapshot);
    let found = planned
        .and_then(|v| crate::plan_state::storey_of(&snapshot, v))
        .or_else(|| storey_for(&snapshot, selection));
    // The command tabs and the status bar learn the selection and the storey from here.
    crate::chrome::publish(
        tab,
        selection.len(),
        picked(&snapshot, selection),
        found
            .and_then(|(id, _)| spatial::get(&snapshot, id))
            .and_then(|o| archbuilder_model::types::text(&o.values, 0).map(str::to_owned)),
    );
    let (storey, elevation) = found?;
    // The room drawing follows the storey the viewport works on and the selection.
    let rooms = crate::room_view::shared();
    rooms.set_active(Some(storey));
    rooms.set_selection(selection);
    // A view that keeps its own work plane takes points there; a plan view only on a plane it
    // does not see edge on.
    let kept = planned
        .or_else(|| crate::plan_state::model_in(tab, &snapshot))
        .and_then(|v| archbuilder_model::datum::of_view(&snapshot, v))
        .filter(|(_, p)| planned.is_none() || p.normal[2].abs() > 0.1);
    if let Some((_, p)) = kept {
        return Some(WorkPlane {
            origin: Point3::new(p.origin[0], p.origin[1], p.origin[2]),
            normal: Vector3::new(p.normal[0], p.normal[1], p.normal[2]),
        });
    }
    // In a 3D view the active work plane of the storey's building is where points land (a plan
    // view looks straight down and keeps the storey's plane).
    let active = planned.is_none().then(|| {
        spatial::get(&snapshot, storey)
            .and_then(|s| s.header.owner)
            .and_then(|b| archbuilder_model::datum::active(&snapshot, b))
            .and_then(|(_, plane)| plane)
    });
    if let Some(Some(p)) = active {
        return Some(WorkPlane {
            origin: Point3::new(p.origin[0], p.origin[1], p.origin[2]),
            normal: Vector3::new(p.normal[0], p.normal[1], p.normal[2]),
        });
    }
    // Seen from the side the level is a line: points land on the plane of the view.
    if let Some(plane) = side_plane(tab, &snapshot) {
        return Some(plane);
    }
    Some(WorkPlane {
        origin: Point3::new(0.0, 0.0, elevation),
        normal: Vector3::z(),
    })
}

/// The upright plane through the line of the section or elevation shown in `tab`.
pub(crate) fn side_plane(tab: TabId, snapshot: &arc_doc::Snapshot) -> Option<WorkPlane> {
    let view = crate::plan_state::model_in(tab, snapshot)?;
    let object = spatial::get(snapshot, view)?;
    let settings = archbuilder_model::model_view::ModelView::from_values(&object.values)
        .filter(archbuilder_model::model_view::ModelView::is_drawing)?;
    let ((a, b), width) = (settings.line?, settings.width());
    (width > 0.0).then(|| WorkPlane {
        origin: Point3::new(a[0], a[1], 0.0),
        normal: Vector3::new((b[1] - a[1]) / width, (a[0] - b[0]) / width, 0.0),
    })
}

/// How far from a 15 degree step the pointer direction snaps, in degrees.
const ANGLE_WINDOW: f64 = crate::snap::ANGLE_WINDOW;

/// `to` moved onto the nearest 15 degree direction from `from` when the pointer is within the
/// window of one (exactly horizontal or vertical for the four right angles), with the length
/// snapped to the grid; the angle in degrees when it snapped.
#[must_use]
pub fn snap_direction(from: [f64; 2], to: [f64; 2]) -> Option<([f64; 2], i32)> {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let length = dx.hypot(dy);
    if length < GRID {
        return None;
    }
    let degrees = dy.atan2(dx).to_degrees();
    let step = (degrees / 15.0).round();
    if (degrees - step * 15.0).abs() > ANGLE_WINDOW {
        return None;
    }
    // `step` is a whole number from -12 to 12, so the conversion is exact.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a whole number from -12 to 12"
    )]
    let k = (step as i32).rem_euclid(24);
    let (c, s) = match k {
        0 => (1.0, 0.0),
        6 => (0.0, 1.0),
        12 => (-1.0, 0.0),
        18 => (0.0, -1.0),
        _ => {
            let r = (f64::from(k) * 15.0).to_radians();
            (r.cos(), r.sin())
        }
    };
    let length = (length / GRID).round() * GRID;
    Some(([from[0] + c * length, from[1] + s * length], k * 15))
}

/// The scene of `storey` around the pointer of `event` (see [`crate::snap::Scene::of_storey`]).
fn scene_at(
    snapshot: &arc_doc::Snapshot,
    storey: ObjectId,
    unseen: &[ObjectId],
    event: &PointerEvent,
) -> crate::snap::Scene {
    let at = event.model.map_or([0.0; 2], |m| [m.x, m.y]);
    crate::snap::Scene::of_storey(snapshot, storey, unseen, at, event.pixels_per_unit)
}

/// What the snaps of `storey` look at: the elements the view shows as they are drawn, and in a
/// plan view the other cut lines of its drawing (jambs, cut bodies).
fn snap_scene(
    cx: &InteractionContext<'_>,
    storey: ObjectId,
    unseen: &[ObjectId],
    event: &PointerEvent,
) -> crate::snap::Scene {
    let Ok(document) = cx.document() else {
        return crate::snap::Scene::default();
    };
    let snapshot = document.snapshot();
    let mut scene = scene_at(&snapshot, storey, unseen, event);
    let on_arc = |p: [f64; 2]| {
        scene.arcs.iter().any(|wall| {
            let q = wall.point_at(wall.distance_of(p));
            (p[0] - q[0]).hypot(p[1] - q[1]) <= wall.thickness
        })
    };
    // A cut line on a face is that face, which the scene has with its wall's baseline. A curved
    // wall is met on its arc instead.
    let on_face = |source: ObjectId, line: [[f64; 2]; 2]| {
        spatial::get(&snapshot, source)
            .and_then(|o| archbuilder_model::wall::Wall::from_values(&o.values))
            .is_some_and(|w| crate::snap::face_of(&w, line).is_some())
    };
    let cuts: Vec<_> = cut_segments(&snapshot, cx.tab(), storey)
        .into_iter()
        .filter(|(source, s)| !(on_face(*source, *s) || on_arc(s[0]) && on_arc(s[1])))
        .map(|(_, s)| s)
        .collect();
    scene.ends.extend(cuts.iter().flatten().copied());
    scene.edges.extend(cuts);
    scene
}

/// The most cut-line segments the snaps look at.
const MAX_CUT_SEGMENTS: usize = 4_000;

/// The segments of the cut lines of the open plan view of `storey`, each with the object it draws;
/// none without one.
fn cut_segments(
    snapshot: &arc_doc::Snapshot,
    tab: TabId,
    storey: ObjectId,
) -> Vec<(ObjectId, [[f64; 2]; 2])> {
    use arc_view::{PrimitiveKind, VisibilityClass};
    let Some(built) = crate::plan_state::current_in(tab, snapshot)
        .and_then(|v| crate::plan_state::peek(snapshot, v))
        .filter(|b| b.storey == storey)
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (p, link) in built
        .geometry
        .list
        .primitives
        .iter()
        .zip(&built.geometry.links)
    {
        if link.class != VisibilityClass::Cut || link.kind != PrimitiveKind::Line {
            continue;
        }
        if let arc_draft::display::Shape::Stroke { curve, .. } = &p.shape {
            let points = archbuilder_model::plan::flatten(curve);
            out.extend(
                points
                    .windows(2)
                    .filter_map(|w| Some((link.source, [*w.first()?, *w.get(1)?]))),
            );
        }
        if out.len() >= MAX_CUT_SEGMENTS {
            out.truncate(MAX_CUT_SEGMENTS);
            break;
        }
    }
    out
}

/// The folder a relative export path is taken in: the folder of the document's file when it was
/// saved, else the user's documents folder, else the home folder, else the working directory.
fn export_base(saved: Option<&Path>) -> PathBuf {
    if let Some(folder) = saved
        .and_then(Path::parent)
        .filter(|f| !f.as_os_str().is_empty())
    {
        return folder.to_path_buf();
    }
    let home = ["HOME", "USERPROFILE"]
        .iter()
        .find_map(|n| std::env::var_os(n).filter(|v| !v.is_empty()))
        .map(PathBuf::from);
    home.map_or_else(PathBuf::new, |h| {
        let documents = h.join("Documents");
        if documents.is_dir() { documents } else { h }
    })
}

/// The path a typed `<command> path=<file>` line names: `Some(None)` for the command without a
/// path, `None` when the line is another command.
fn command_path(text: &str, command: &str) -> Option<Option<String>> {
    let rest = text.trim().strip_prefix(command)?;
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let path = rest
        .trim()
        .strip_prefix("path=")
        .map(|p| p.trim().trim_matches('"'));
    Some(path.filter(|p| !p.is_empty()).map(str::to_owned))
}

/// The path a typed `archbuilder.file.export_ifc path=<file>` line names (see [`command_path`]).
fn export_line(text: &str) -> Option<Option<String>> {
    command_path(text, EXPORT_IFC)
}

/// The path a typed `archbuilder.file.export_mesh path=<file>` line names (see [`command_path`]).
fn mesh_line(text: &str) -> Option<Option<String>> {
    command_path(text, archbuilder_io::command::EXPORT_MESH)
}

/// The publication a typed `archbuilder.file.publish_pdf path=<file>` (or `publish_dxf`, `publish_dwg`,
/// `publish_package`) line
/// names, with its file; `None` for any other line and for a publication without a file, which
/// asks for one in a dialog.
fn publish_line(text: &str) -> Option<(&'static str, String)> {
    [
        archbuilder_io::publish::PUBLISH_PDF,
        archbuilder_io::publish_dxf::PUBLISH_DXF,
        archbuilder_io::publish_dxf::PUBLISH_DWG,
        archbuilder_io::package::PUBLISH_PACKAGE,
    ]
    .into_iter()
    .find_map(|command| Some((command, command_path(text, command)??)))
}

/// The picture or video a typed `archbuilder.view.save_image [width=1280 …] path=<file>` line asks
/// the window for; the file is the rest of the line.
fn picture_line(text: &str) -> Option<Intent> {
    let (head, path) = text.trim().split_once(" path=")?;
    let mut words = head.split_whitespace();
    let command = words.next().filter(|c| {
        [
            archbuilder_io::picture::SAVE_IMAGE,
            archbuilder_io::picture::SAVE_VIDEO,
            archbuilder_io::picture::SAVE_PRESENTATION,
        ]
        .contains(c)
    })?;
    let path = path.trim().trim_matches('"');
    let mut intent = Intent::new(command).with("path", path);
    for word in words {
        let (key, value) = word.split_once('=')?;
        intent = match (value, value.parse::<u32>()) {
            (_, Ok(number)) => intent.with(key, number),
            ("true" | "false", _) => intent.with(key, value == "true"),
            _ => intent.with(key, value),
        };
    }
    (!path.is_empty()).then_some(intent)
}

/// The most notices the history keeps.
const MAX_NOTICES: usize = 500;

/// Appends `text`, dropping the oldest notices beyond [`MAX_NOTICES`] and counting them.
fn push_bounded(notices: &mut Vec<String>, first: &mut u64, text: String) {
    notices.push(text);
    if notices.len() > MAX_NOTICES {
        notices.remove(0);
        *first += 1;
    }
}

/// Whether `text` asks to delete the selection.
fn is_erase_word(text: &str) -> bool {
    ["erase", "delete", "sil"]
        .iter()
        .any(|w| text.eq_ignore_ascii_case(w))
}

/// A tool drawing an outline, for the shape buttons.
struct OutlineRun {
    /// The shape in use; none while walls are picked.
    chosen: Option<&'static str>,
    /// Whether its edges may be arcs.
    circle: bool,
    /// Whether the prompt takes a shape now.
    ready: bool,
    /// Whether it picks walls and offers the sketch.
    walls: bool,
}

/// The keyword options of `prompt` as buttons.
fn keyword_controls(prompt: Option<&arc_command::Prompt>) -> PromptControls {
    prompt.map_or_else(PromptControls::default, |p| PromptControls {
        options: p
            .keyword_options()
            .map(|o| OptionControl {
                id: o.id.clone(),
                label: o.label.clone(),
                shortcut: o.shortcut,
                tooltip: None,
                selected: false,
            })
            .collect(),
        parameters: Vec::new(),
    })
}

/// The controller of a tab.
pub struct WallInteraction {
    tool: Tool,
    /// The insert tool: doors and windows placed in walls.
    inserts: InsertTool,
    /// The floor tool: floors made from picked walls or a sketch, and their holes.
    floors: FloorTool,
    /// The value box of an outline shape, for the floor and separation tools.
    outline_box: OutlineBox,
    /// The boundary sketch of a floor while it is open.
    sketching: Option<crate::floor_sketch::FloorSketch>,
    /// What is shown of the session of an element modeled in place.
    in_place: in_place::InPlace,
    /// Whether the sketch passes the checks of a floor, for its color.
    sketch_valid: bool,
    /// The modify tool: move, copy, rotate and mirror.
    modify: ModifyTool,
    /// The room tool: rooms placed by clicking inside regions closed by walls.
    rooms: RoomTool,
    /// The annotation tool: dimensions, wall dimensions, tags and notes picked in a plan view.
    annotate: crate::annotation_tool::AnnotationTool,
    /// What the annotation tool would take at the pointer, and its rubber band.
    annotate_hover: Vec<ProductOverlay>,
    /// The press in a drawing that may become a rubber band.
    band: Option<band::Drag>,
    /// The point under the pointer in a section or elevation, on the plane of its line.
    side_point: Option<Point3>,
    /// The crossing of the shown plane's grid near the pointer of the last event.
    crossing: Option<[f64; 2]>,
    /// An annotation being dragged: it, where the drag started and where the pointer is.
    annotate_drag: Option<(ObjectId, [f64; 2], Option<[f64; 2]>)>,
    /// The end of the dragged dimension that goes to another reference; none moves the whole.
    annotate_end: Option<usize>,
    /// An end was taken: a click that follows keeps the selection.
    annotate_clicked: bool,
    /// The stair tool: stairs from a start and a direction.
    stairs: StairTool,
    /// The datum tool: grids and reference planes from two points.
    datums: crate::datum_tool::DatumTool,
    /// The segments and the ends and crossings of the datum lines for snapping, with the
    /// snapshot they were made from.
    datum_snap: (Vec<[[f64; 2]; 2]>, Vec<[f64; 2]>),
    datum_snap_of: Option<arc_doc::Snapshot>,
    /// The ghost of the stair the stair tool would make.
    stair_ghost: Vec<ProductOverlay>,
    /// The line the datum tool would make: from its first point to the pointer.
    datum_ghost: Vec<ProductOverlay>,
    /// The stair and ceiling range warnings the history last showed, and the snapshot they were
    /// found in, so each change (a stair made, an edit of the grid, a paste, a typed command, a
    /// level moved, an undo) says only what is new.
    stair_warnings: (Option<arc_doc::Snapshot>, Vec<String>),
    /// The size of the viewport's image in pixels, once a pointer event has shown it.
    view_size: Option<[f64; 2]>,
    /// What a click in a plan view picks, shared by the hover and the click.
    picker: Picker,
    /// The outline of what a click would pick, in a plan view.
    pick_hover: Vec<ProductOverlay>,
    /// The outline of the region under the pointer while the room tool runs.
    room_hover: Vec<ProductOverlay>,
    /// The grid and fill of the work plane the open view shows.
    plane_overlays: Vec<ProductOverlay>,
    /// The walls the wall chain had when it last changed, to say once when it ends.
    chain_walls: usize,
    /// Whether the last call said a chain ended: the shell then adds no line of its own for the
    /// command that closed it.
    just_reported: bool,
    /// The copies the copy command had when it last changed, to say once when it ends.
    copy_count: usize,
    /// The label of the repeating command those runs belong to (copy, align, trim to, split).
    copy_label: String,
    /// What the pointer would pick for a floor, outlined while the floor tool runs.
    floor_hover: Vec<ProductOverlay>,
    /// The wall under the pointer and the opening that follows it, while the insert tool runs.
    hover: Option<Hover>,
    /// The outlines of the selected doors and windows.
    highlight: Vec<ProductOverlay>,
    /// The plan symbols of the doors and windows, while the camera looks (nearly) straight down,
    /// with the snapshot they were made from.
    symbols: Option<(arc_doc::Snapshot, Vec<ProductOverlay>)>,
    /// The room warnings the history last showed, so a command says only what changed.
    room_warnings: Vec<String>,
    /// Lines the interface shows above the command line: refusals of clicks and what a delete took.
    notices: Vec<String>,
    /// The number of notices dropped from the front of `notices`: the sequence number of its
    /// first line, which the shell places its own lines by.
    notices_first: u64,
    registry: Option<Registry>,
    /// The seed of the next invocation, advanced with each one so a reopened document does not
    /// repeat the identifiers of an earlier run.
    seed: u64,
    /// The pointer on the level plane, for the rubber band and the status bar.
    cursor: Option<[f64; 2]>,
    /// The end point the pointer snapped to, for its marker.
    snap: Option<(arc_ui::SnapKind, [f64; 2])>,
    /// The short name shown at the marker.
    snap_name: Option<(String, [f64; 2])>,
    /// The point snapped to last, which holds on to the pointer.
    held_snap: Option<[f64; 2]>,
    /// Where a tool's pointer last landed, whose direction Shift keeps.
    last_point: Option<[f64; 2]>,
    /// The candidates stepped past with the next and previous keys, and the pixel where.
    snap_skip: i32,
    skip_at: [f64; 2],
    /// The points the pointer rested on while a tool asks for points.
    rested: crate::snap::Rested,
    /// The tracking lines to draw, each from the end point that tracks to the cursor.
    guides: Vec<[[f64; 2]; 2]>,
    /// The point and the direction in degrees when the pointer snapped to a 15 degree direction.
    angle: Option<([f64; 2], i32)>,
    /// The ghost of what the modify tool would leave.
    ghost: Vec<ProductOverlay>,
    /// The elevation of the modify tool's plane, while it runs.
    plane: Option<f64>,
    /// The messages of the interface language, for the keywords typed in it.
    messages: Option<(String, arc_app::locale::Localizer)>,
    /// Direct manipulation: dragging, handles and temporary dimensions.
    direct: crate::direct::Direct,
    /// The last pointer move of a drag, to update the preview when only a modifier changes.
    dragged: Option<PointerEvent>,
    /// The latest move of a live drag, not yet previewed: one preview a frame.
    pending: Option<PointerEvent>,
    /// When the preview last changed, until the command was asked whether it would run.
    unjudged: Option<std::time::Instant>,
    /// How long the last dry run of a drag took.
    dry_run_cost: std::time::Duration,
    /// The plan and model view shown, and the document's revision, as of the last frame.
    shown: (Option<ObjectId>, Option<ObjectId>),
    followed: Option<u64>,
    nudged: Option<Nudged>,
    /// A right click that cancelled a gesture opens no menu.
    no_menu: bool,
    /// The handles, dimensions and drag preview of the selection, refreshed each frame.
    direct_overlays: Vec<ProductOverlay>,
    /// What the last command changed, its flash and arrow, and whether the press on the arrow
    /// still owes its release.
    outcomes: outcome::Outcomes,
    corners: corners::Corners,
    outcome_overlays: Vec<ProductOverlay>,
    arrow_pressed: bool,
    /// The mouse pointer direct manipulation asks for.
    direct_icon: Option<arc_ui::egui::CursorIcon>,
    /// Whether the pointer is over the view cube's corner of the viewport.
    near_cube: bool,
    /// The screen's right direction on the plan, for placing labels.
    right_xy: [f64; 2],
    /// The pixels per meter of the last pointer event, which sizes the handles.
    ppu: f64,
    /// The height of the viewport's image in pixels, as the last pointer event told it.
    image_height: f64,
    /// The project's length unit and the language's decimal separator, for the live labels.
    label_units: (archbuilder_model::units::UnitSettings, char),
    /// Tab, the context menu, the clipboard, shortcuts, hide and isolate (see [`habits`]).
    habits: habits::Habits,
    /// The commands of the selection the options strip offers while no tool runs.
    quick: Vec<(String, String, Option<String>)>,
    /// Match type while it runs: the source once picked.
    matching: Option<Option<ObjectId>>,
    /// Attach top in progress: waiting for walls, or for the roof or floor.
    attaching: Option<attach::Attach>,
    /// The tools of joins, cuts, corners and face regions.
    geometry: crate::geometry_tools::GeometryTools,
    /// The name of the source's type, for the match prompt.
    match_type_name: String,
    /// Whether the tab's document was checked for types once (see [`upgrade_invocation`]).
    upgrade_tried: bool,
    /// Frames still to ask for after a click was refused, so its message shows at once.
    wake: u8,
    /// The generation of scan points the drawings were last asked for.
    scans_seen: u64,
}

/// The frames a refused click asks for: a click is no action of the shell, so nothing else would
/// draw the message (and scroll the history to it) before the next input.
const WAKE_FRAMES: u8 = 3;

impl WallInteraction {
    /// The interaction of a new tab.
    #[must_use]
    pub fn new(seed: &AtomicU64) -> Self {
        Self {
            tool: Tool::new(),
            inserts: InsertTool::new(),
            floors: FloorTool::new(),
            outline_box: OutlineBox::default(),
            sketching: None,
            in_place: in_place::InPlace::default(),
            sketch_valid: true,
            modify: ModifyTool::new(),
            rooms: RoomTool::new(),
            annotate: crate::annotation_tool::AnnotationTool::new(),
            annotate_hover: Vec::new(),
            band: None,
            side_point: None,
            crossing: None,
            annotate_drag: None,
            annotate_end: None,
            annotate_clicked: false,
            stairs: StairTool::new(),
            datums: crate::datum_tool::DatumTool::new(),
            datum_snap: (Vec::new(), Vec::new()),
            datum_snap_of: None,
            stair_ghost: Vec::new(),
            datum_ghost: Vec::new(),
            stair_warnings: (None, Vec::new()),
            view_size: None,
            picker: Picker::default(),
            pick_hover: Vec::new(),
            room_hover: Vec::new(),
            plane_overlays: Vec::new(),
            chain_walls: 0,
            just_reported: false,
            copy_count: 0,
            copy_label: String::new(),
            floor_hover: Vec::new(),
            hover: None,
            highlight: Vec::new(),
            symbols: None,
            room_warnings: Vec::new(),
            notices: Vec::new(),
            notices_first: 0,
            registry: archbuilder_commands::registry()
                .and_then(|mut r| archbuilder_io::register(&mut r).map(|()| r))
                .ok(),
            seed: mixed(seed.fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed)),
            cursor: None,
            snap: None,
            snap_name: None,
            held_snap: None,
            last_point: None,
            snap_skip: 0,
            skip_at: [0.0; 2],
            rested: crate::snap::Rested::default(),
            guides: Vec::new(),
            angle: None,
            plane: None,
            ghost: Vec::new(),
            messages: None,
            direct: crate::direct::Direct::new(),
            dragged: None,
            pending: None,
            unjudged: None,
            dry_run_cost: std::time::Duration::ZERO,
            shown: (None, None),
            followed: None,
            nudged: None,
            no_menu: false,
            direct_overlays: Vec::new(),
            outcomes: outcome::Outcomes::default(),
            corners: corners::Corners::default(),
            outcome_overlays: Vec::new(),
            arrow_pressed: false,
            direct_icon: None,
            ppu: 0.0,
            image_height: 0.0,
            near_cube: false,
            right_xy: [1.0, 0.0],
            label_units: (archbuilder_model::units::UnitSettings::default(), '.'),
            habits: habits::Habits::default(),
            quick: Vec::new(),
            matching: None,
            attaching: None,
            geometry: crate::geometry_tools::GeometryTools::new(),
            match_type_name: String::new(),
            upgrade_tried: false,
            wake: 0,
            scans_seen: 0,
        }
    }

    /// The shell's session (it carries the interface language, `app.language`) with the project's
    /// length, area, volume and angle units as the context units of typed numbers.
    fn session(cx: &InteractionContext<'_>) -> Session {
        let mut session = cx.session().clone();
        if session.setting(LANGUAGE_SETTING).is_none() {
            let _ = session.set_setting(LANGUAGE_SETTING, serde_json::Value::from(cx.language()));
        }
        if let Ok(document) = cx.document() {
            // The commands of annotations draw in the view the tab shows.
            let shown = crate::plan_state::current_in(cx.tab(), &document.snapshot())
                .map_or(serde_json::Value::Null, |v| {
                    serde_json::Value::from(v.to_string())
                });
            let _ = session.set_setting(archbuilder_commands::annotation::VIEW_SETTING, shown);
            let unit = archbuilder_model::spatial::unit_settings(&document.snapshot());
            session.units = [
                archbuilder_model::units::UnitKind::Length,
                archbuilder_model::units::UnitKind::Area,
                archbuilder_model::units::UnitKind::Volume,
                archbuilder_model::units::UnitKind::Angle,
            ]
            .into_iter()
            .filter_map(|kind| unit.unit_name(kind))
            .filter_map(|name| arc_base::Unit::by_name(name).ok().copied())
            .collect();
        }
        session
    }

    /// The storey new elements go to: the open plan view's, else the selection's, else the lowest.
    fn working_storey(
        &self,
        snapshot: &arc_doc::Snapshot,
        selection: &[ObjectId],
    ) -> Option<(ObjectId, f64)> {
        self.habits
            .plan
            .and_then(|v| crate::plan_state::storey_of(snapshot, v))
            .or_else(|| storey_for(snapshot, selection))
    }

    /// The absolute file a typed `path` names (a relative name is taken in the folder of the saved
    /// document, else the documents folder) and a session that reads and writes in that file's
    /// folder only: the one place that decides where a command with a `path` may work.
    fn file_session(cx: &InteractionContext<'_>, path: &str) -> Result<(PathBuf, Session)> {
        let target = std::path::absolute(export_base(cx.document_path()).join(path.trim()))
            .map_err(|e| Error::new(arc_command::error::codes::PATH_IO).with_source(e))?;
        let directory = target
            .parent()
            .map_or_else(|| target.clone(), PathBuf::from);
        let mut session = Self::session(cx);
        session.roots = Roots::new([&directory], [&directory])?;
        Ok((target, session))
    }

    /// The typed line of a command of the product that has a `path` parameter and is complete
    /// (`import_ifc`, the standards and family loads, the schedule CSV export), else `None` and the
    /// shell's own line takes it.
    fn path_command(&self, text: &str) -> Option<arc_command::line::ParsedLine> {
        let registry = self.registry.as_ref()?;
        arc_command::line::parse_line(registry, &BTreeMap::new(), text)
            .ok()
            .flatten()
            .filter(|p| {
                p.missing.is_empty()
                    && !arc_app::commands::is_shell_command(&p.command)
                    && p.params
                        .get("path")
                        .is_some_and(serde_json::Value::is_string)
            })
    }

    /// Runs `parsed` (see [`Self::path_command`]) in the folder of its path and says so in the
    /// history.
    fn run_path_command(
        &mut self,
        cx: &InteractionContext<'_>,
        parsed: arc_command::line::ParsedLine,
    ) -> Result<()> {
        let path = parsed
            .params
            .get("path")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        let (target, session) = Self::file_session(cx, path)?;
        let mut params = parsed.params;
        params.insert("path".to_owned(), target.display().to_string().into());
        let mut invocation = Invocation::new(parsed.invoke_as, serde_json::Value::Object(params));
        invocation.seed = self.next_seed();
        invocation.selection = cx.selection().to_vec();
        let (Some(registry), document) = (self.registry.as_ref(), cx.document()?) else {
            return Ok(());
        };
        telemetry::invoke(registry, document, &session, invocation)?;
        if let Some(localizer) = self.localizer(cx.language()) {
            let line = localizer
                .format(
                    FILE_COMMAND_DONE.message_id,
                    &[
                        ("command", parsed.command.into()),
                        ("name", target.display().to_string().into()),
                    ],
                )
                .text;
            self.push_notice(line);
        }
        Ok(())
    }

    /// Runs `step` of the tool with the pieces the context gives.
    fn with_tool(
        &mut self,
        cx: &InteractionContext<'_>,
        step: impl FnOnce(
            &mut Tool,
            &Env<'_>,
            &mut dyn FnMut(Invocation) -> Result<arc_command::Outcome>,
        ) -> Result<()>,
    ) -> Result<()> {
        let (Some(registry), Ok(document)) = (self.registry.as_ref(), cx.document()) else {
            return Ok(());
        };
        if cx.read_only() {
            return Ok(());
        }
        self.seed = self.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let session = Self::session(cx);
        let env = Env {
            registry,
            document,
            session: &session,
            selection: cx.selection(),
            seed: mixed(self.seed),
        };
        step(&mut self.tool, &env, &mut |invocation| {
            invoke_in_folder(cx, registry, invocation)
        })
    }

    /// Runs `step` of the insert tool with the pieces the context gives.
    fn with_inserts(
        &mut self,
        cx: &InteractionContext<'_>,
        step: impl FnOnce(
            &mut InsertTool,
            &Env<'_>,
            &mut dyn FnMut(Invocation) -> Result<arc_command::Outcome>,
        ) -> Result<()>,
    ) -> Result<()> {
        let (Some(registry), Ok(document)) = (self.registry.as_ref(), cx.document()) else {
            return Ok(());
        };
        if cx.read_only() {
            return Ok(());
        }
        self.seed = self.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let session = Self::session(cx);
        let env = Env {
            registry,
            document,
            session: &session,
            selection: cx.selection(),
            seed: mixed(self.seed),
        };
        step(&mut self.inserts, &env, &mut |invocation| {
            invoke_in_folder(cx, registry, invocation)
        })
    }

    /// Runs `step` of the floor tool with the pieces the context gives.
    fn with_floors(
        &mut self,
        cx: &InteractionContext<'_>,
        step: impl FnOnce(
            &mut FloorTool,
            &Env<'_>,
            &mut dyn FnMut(Invocation) -> Result<arc_command::Outcome>,
        ) -> Result<()>,
    ) -> Result<()> {
        let (Some(registry), Ok(document)) = (self.registry.as_ref(), cx.document()) else {
            return Ok(());
        };
        if cx.read_only() {
            return Ok(());
        }
        self.seed = self.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let session = Self::session(cx);
        let env = Env {
            registry,
            document,
            session: &session,
            selection: cx.selection(),
            seed: mixed(self.seed),
        };
        step(&mut self.floors, &env, &mut |invocation| {
            invoke_in_folder(cx, registry, invocation)
        })
    }

    /// Runs `step` of the room tool with the pieces the context gives.
    fn with_rooms(
        &mut self,
        cx: &InteractionContext<'_>,
        step: impl FnOnce(
            &mut RoomTool,
            &Env<'_>,
            &mut dyn FnMut(Invocation) -> Result<arc_command::Outcome>,
        ) -> Result<()>,
    ) -> Result<()> {
        let (Some(registry), Ok(document)) = (self.registry.as_ref(), cx.document()) else {
            return Ok(());
        };
        if cx.read_only() {
            return Ok(());
        }
        self.seed = self.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let session = Self::session(cx);
        let env = Env {
            registry,
            document,
            session: &session,
            selection: cx.selection(),
            seed: mixed(self.seed),
        };
        step(&mut self.rooms, &env, &mut |invocation| {
            invoke_in_folder(cx, registry, invocation)
        })
    }

    /// Runs `step` of the stair tool with the pieces the context gives.
    fn with_stairs(
        &mut self,
        cx: &InteractionContext<'_>,
        step: impl FnOnce(
            &mut StairTool,
            &Env<'_>,
            &mut dyn FnMut(Invocation) -> Result<arc_command::Outcome>,
        ) -> Result<()>,
    ) -> Result<()> {
        let (Some(registry), Ok(document)) = (self.registry.as_ref(), cx.document()) else {
            return Ok(());
        };
        if cx.read_only() {
            return Ok(());
        }
        self.seed = self.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let session = Self::session(cx);
        let env = Env {
            registry,
            document,
            session: &session,
            selection: cx.selection(),
            seed: mixed(self.seed),
        };
        // The members a selection set command chose, and what a tool made once, become the tab's
        // selection, which the shell applies only for commands it runs itself.
        let selects = self.stairs.selects();
        let mut chosen: Option<Vec<arc_base::ObjectId>> = None;
        let mut read: Option<(String, serde_json::Value)> = None;
        let result = step(&mut self.stairs, &env, &mut |invocation| {
            let outcome = invoke_in_folder(cx, registry, invocation)?;
            if outcome.command == SET_SELECT {
                chosen.clone_from(&outcome.selection);
            } else if selects {
                chosen = made(document, outcome.txn_id);
            }
            if matches!(outcome.command.as_str(), COORDINATES_QUERY | MEASURE) {
                read = Some((outcome.command.clone(), outcome.value.clone()));
            }
            Ok(outcome)
        });
        if let Some(ids) = chosen {
            cx.ask(habits::select_intent(&ids, "replace"));
        }
        if let Some((command, value)) = read {
            self.say_outcome(cx, &command, &value);
        }
        result
    }

    /// Runs `step` of the datum tool with the pieces the context gives.
    fn with_datums(
        &mut self,
        cx: &InteractionContext<'_>,
        step: impl FnOnce(
            &mut crate::datum_tool::DatumTool,
            &Env<'_>,
            &mut dyn FnMut(Invocation) -> Result<arc_command::Outcome>,
        ) -> Result<()>,
    ) -> Result<()> {
        let (Some(registry), Ok(document)) = (self.registry.as_ref(), cx.document()) else {
            return Ok(());
        };
        if cx.read_only() {
            return Ok(());
        }
        self.seed = self.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let session = Self::session(cx);
        let env = Env {
            registry,
            document,
            session: &session,
            selection: cx.selection(),
            seed: mixed(self.seed),
        };
        step(&mut self.datums, &env, &mut |invocation| {
            invoke_in_folder(cx, registry, invocation)
        })
    }

    /// Runs `step` of the modify tool with the pieces the context gives.
    fn with_modify(
        &mut self,
        cx: &InteractionContext<'_>,
        step: impl FnOnce(
            &mut ModifyTool,
            &Env<'_>,
            &mut dyn FnMut(Invocation) -> Result<arc_command::Outcome>,
        ) -> Result<()>,
    ) -> Result<()> {
        let (Some(registry), Ok(document)) = (self.registry.as_ref(), cx.document()) else {
            return Ok(());
        };
        if cx.read_only() {
            return Ok(());
        }
        self.seed = self.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let session = Self::session(cx);
        let env = Env {
            registry,
            document,
            session: &session,
            selection: cx.selection(),
            seed: mixed(self.seed),
        };
        step(&mut self.modify, &env, &mut |invocation| {
            invoke_in_folder(cx, registry, invocation)
        })
    }

    /// The command line of the tool that runs.
    fn current_line(&self) -> &arc_command::CommandLine {
        if self.modify.running() {
            self.modify.line()
        } else if self.datums.running() {
            self.datums.line()
        } else if self.rooms.running() {
            self.rooms.line()
        } else if self.stairs.running() {
            self.stairs.line()
        } else if self.floors.running() {
            self.floors.line()
        } else if self.inserts.running() {
            self.inserts.line()
        } else {
            self.tool.line()
        }
    }

    /// Clears what the modify tool drew: the ghost, the rubber band's angle label, guides and marker.
    fn clear_modify_overlays(&mut self) {
        self.ghost.clear();
        self.plane = None;
        self.angle = None;
        self.guides.clear();
        self.snap = None;
        self.snap_name = None;
    }

    /// Ends both tools.
    fn stop_all(&mut self) {
        crate::face_tool::stop();
        self.tool.stop();
        self.inserts.stop();
        self.floors.stop();
        self.modify.stop();
        self.rooms.stop();
        self.stairs.stop();
        self.datums.stop();
        self.annotate = crate::annotation_tool::AnnotationTool::new();
        self.cancel_annotate_drag();
        self.datum_ghost.clear();
        self.stair_ghost.clear();
        self.room_hover.clear();
        self.floor_hover.clear();
        self.hover = None;
        self.matching = None;
        self.attaching = None;
        self.sketching = None;
        self.geometry.stop();
    }

    /// The elevation of the plane the running tool works on.
    fn elevation(&self) -> Option<f64> {
        self.tool.chain().map(|c| c.elevation).or(self.plane)
    }

    /// Says `Done: <command>` once when a chain of walls or of copies ends after placing some.
    fn report_chains(&mut self, cx: &InteractionContext<'_>) {
        let walls = self.tool.chain().map_or(0, |c| c.walls);
        let copies = self.modify.copies();
        if let Some(label) = self
            .modify
            .current()
            .and_then(|r| self.registry.as_ref()?.get(r.command))
            .map(|spec| spec.label().to_owned())
        {
            self.copy_label = label;
        }
        let copy_label = if self.copy_label.is_empty() {
            "ab-cmd-modify-copy-label".to_owned()
        } else {
            self.copy_label.clone()
        };
        for (now, before, label) in [
            (walls, self.chain_walls, "ab-cmd-wall-create-label"),
            (copies, self.copy_count, copy_label.as_str()),
        ] {
            if now < before
                && let Some(l) = self.localizer(cx.language())
            {
                let name = l.format(label, &[]).text;
                let text = l
                    .format("app-history-ran", &[("command", name.into())])
                    .text;
                self.push_notice(text);
                self.just_reported = true;
            }
        }
        self.chain_walls = walls;
        self.copy_count = copies;
        if self.modify.take_cancelled()
            && let Some(l) = self.localizer(cx.language())
        {
            let text = l.format("app-history-cancel", &[]).text;
            self.push_notice(text);
        }
        for (command, done) in self.modify.take_ran() {
            self.after_modify(cx, command, &done);
        }
    }

    /// Selects the copies a modify command made and says what it could not keep: floor edges that
    /// lost their wall, walls it could not reconnect, doors and windows that now open into a wall.
    fn after_modify(
        &mut self,
        cx: &InteractionContext<'_>,
        command: &str,
        done: &serde_json::Value,
    ) {
        // The new objects of a copy are selected, as the command's own selection says. A
        // mirror keeps what was selected: the originals when they stay, else the mirrored
        // objects themselves.
        let created: Vec<String> = done
            .get("created")
            .and_then(serde_json::Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        if !created.is_empty()
            && command != archbuilder_commands::modify::MODIFY_MIRROR
            && command != archbuilder_commands::edit::WALL_SPLIT
        {
            let mut intent = Intent::new(archbuilder_commands::structure::OBJECT_SELECT);
            intent.params = serde_json::json!({"objects": created, "mode": "replace"})
                .as_object()
                .cloned()
                .unwrap_or_default();
            cx.ask(intent);
        }
        let mut lines: Vec<(&str, Vec<(&str, arc_base::error::Value)>)> = Vec::new();
        if let Some(count) = done
            .get("dissociated_edges")
            .and_then(serde_json::Value::as_i64)
            .filter(|c| *c > 0)
        {
            lines.push((
                MODIFY_DISSOCIATED.message_id,
                vec![("count", arc_base::error::Value::Int(count))],
            ));
        }
        let strings = |key: &str| -> Vec<String> {
            done.get(key)
                .and_then(serde_json::Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default()
        };
        // A paste that lies on its originals names that cause, not each collision it makes.
        let on_top = command == archbuilder_commands::modify::CLIPBOARD_PASTE
            && cx
                .document()
                .is_ok_and(|d| pasted_on_top(&d.snapshot(), &created));
        if on_top {
            lines.clear();
            lines.push((PASTE_ON_TOP.message_id, Vec::new()));
        }
        let unjoined = strings("unjoined");
        if !unjoined.is_empty() {
            lines.push((
                MODIFY_UNJOINED.message_id,
                vec![("names", unjoined.join(", ").into())],
            ));
        }
        for pair in done
            .get("meets")
            .filter(|_| !on_top)
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .take(20)
        {
            let at = |k: usize| {
                pair.get(k)
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
            };
            lines.push((
                MODIFY_MEETS.message_id,
                vec![("name", at(0).into()), ("other", at(1).into())],
            ));
        }
        if let Some(l) = self.localizer(cx.language()) {
            let texts: Vec<String> = lines
                .iter()
                .map(|(id, args)| l.format(id, args).text)
                .collect();
            for text in texts {
                self.push_notice(text);
            }
        }
    }

    /// The messages of the interface language.
    fn localizer(&mut self, language: &str) -> Option<&arc_app::locale::Localizer> {
        if self.messages.as_ref().is_none_or(|(l, _)| l != language) {
            let localizer = crate::localizer(&[language.to_owned()]).ok()?;
            self.messages = Some((language.to_owned(), localizer));
        }
        self.messages.as_ref().map(|(_, l)| l)
    }

    /// Shows `error` above the command line, in the interface language.
    fn notice_error(&mut self, cx: &InteractionContext<'_>, error: &Error) {
        let text = self
            .localizer(cx.language())
            .map_or_else(|| error.code().to_owned(), |l| words(l, error));
        self.push_notice(text);
    }

    /// How a click or a band changes the selection: Shift adds, Ctrl toggles, else it replaces.
    /// While a command gathers its objects each pick adds, as its prompt says.
    fn pick_mode(&self, event: &PointerEvent) -> &'static str {
        if event.modifiers.command || event.modifiers.ctrl {
            "toggle"
        } else if event.modifiers.shift || self.modify.gathering() {
            "add"
        } else {
            "replace"
        }
    }

    fn push_notice(&mut self, text: String) {
        push_bounded(&mut self.notices, &mut self.notices_first, text);
    }

    /// The interaction with `lines` first in its history.
    #[must_use]
    pub fn with_notices(mut self, lines: Vec<String>) -> Self {
        for line in lines {
            self.push_notice(line);
        }
        self
    }

    /// The next invocation's seed.
    fn next_seed(&mut self) -> u64 {
        self.seed = self.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        mixed(self.seed)
    }

    /// `text` as the active prompt reads it: a decimal comma becomes a point where the language
    /// writes one ([`comma_entry`]).
    fn typed(&mut self, cx: &InteractionContext<'_>, text: &str) -> String {
        if let Some(id) = self.keyword_named(cx, text) {
            return id;
        }
        if self.tool.active()
            && let Some(localizer) = self.localizer(cx.language())
            && let Some(word) = crate::wall_tool::shape_word(text, localizer)
        {
            return word.to_owned();
        }
        if cx.decimal_separator() != ',' {
            return text.to_owned();
        }
        let prompt = self.current_line().active().and_then(|s| s.prompt());
        if prompt.is_some_and(takes_point) {
            comma_entry(text)
        } else {
            text.replace(',', ".")
        }
    }

    /// `prompt` with how a point is typed after it, in a language with a decimal comma, where a
    /// comma does not part the coordinates.
    fn with_point_format(&self, mut prompt: Prompt) -> Prompt {
        let Some((language, localizer)) = &self.messages else {
            return prompt;
        };
        if archbuilder_model::units::decimal_separator(language) != ','
            || !takes_point(&prompt) && self.annotate.mode().is_none()
            || self.annotate.awaiting_text()
        {
            return prompt;
        }
        let args: Vec<(&str, arc_base::error::Value)> = prompt
            .message
            .args
            .iter()
            .map(|(k, v)| (k.as_str(), v.clone().into()))
            .collect();
        let text = localizer.format(&prompt.message.id, &args).text;
        let hint = localizer.format(POINT_FORMAT.message_id, &[]).text;
        prompt.message.id = format!("{text} {hint}");
        prompt.message.args.clear();
        prompt
    }
}

/// The file command a typed line names, with its file (`path=<file>` or the file alone).
fn file_line(text: &str) -> Option<Intent> {
    let text = text.trim();
    let (word, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    let command = FILE_COMMANDS.into_iter().find(|c| *c == word)?;
    let mut intent = Intent::new(command);
    let rest = rest.trim();
    let path = rest.strip_prefix("path=").unwrap_or(rest).trim_matches('"');
    if !path.is_empty() {
        intent.params.insert("path".into(), path.into());
    }
    Some(intent)
}

/// The commands of the application that must work whatever prompt is pending.
const FILE_COMMANDS: [&str; 4] = [
    arc_app::commands::FILE_NEW,
    arc_app::commands::FILE_OPEN,
    arc_app::commands::FILE_SAVE,
    arc_app::commands::FILE_SAVE_AS,
];

/// Whether `command` has a file dialog ([`crate::path_dialogs`]).
fn takes_file(command: &str) -> bool {
    crate::path_dialogs().iter().any(|(c, _)| *c == command)
}

/// What the command of the transaction `txn` left selected.
fn made(
    document: &arc_doc::Document,
    txn: Option<arc_base::TransactionId>,
) -> Option<Vec<arc_base::ObjectId>> {
    let text = document.with_journal(|journal| {
        let entry = journal.get(txn?)?;
        entry.record().selection_after.clone()
    })?;
    let ids: Vec<String> = serde_json::from_str(&text).ok()?;
    let ids: Vec<_> = ids.iter().filter_map(|id| id.parse().ok()).collect();
    (!ids.is_empty()).then_some(ids)
}

/// Invokes what a prompt completed. A command with a file `path` (answered at "Enter path.", or
/// typed with the line) works in the folder of that file ([`WallInteraction::file_session`]); any
/// other runs in the session of the shell.
fn invoke_in_folder(
    cx: &InteractionContext<'_>,
    registry: &Registry,
    mut invocation: Invocation,
) -> Result<arc_command::Outcome> {
    let Some(path) = invocation
        .params
        .get("path")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
    else {
        return cx.invoke(invocation);
    };
    let (target, session) = WallInteraction::file_session(cx, &path)?;
    if let Some(params) = invocation.params.as_object_mut() {
        params.insert("path".to_owned(), target.display().to_string().into());
    }
    invocation.selection = cx.selection().to_vec();
    telemetry::invoke(registry, cx.document()?, &session, invocation)
}

/// How a point is typed where the comma is the decimal mark.
const POINT_FORMAT: Message = Message {
    message_id: "ab-prompt-point-format",
};

fn takes_point(prompt: &Prompt) -> bool {
    prompt
        .accepts
        .iter()
        .any(|a| matches!(a, Accept::Point { .. }))
}

/// A point or distance typed with decimal commas, as the prompts read it. A comma between two
/// digits is the decimal mark, so one number is a distance; coordinates are parted by `;`, by a
/// space, or by a comma that is not inside a number (`5, 3`). A text that already has a decimal
/// point (`3.5,4.2`) is left as it is.
fn comma_entry(text: &str) -> String {
    let text = text.trim();
    if text.contains('.') && !text.contains(';') {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let digit = |at: Option<usize>| {
        at.and_then(|k| chars.get(k))
            .is_some_and(char::is_ascii_digit)
    };
    let marked: String = chars
        .iter()
        .enumerate()
        .map(|(k, c)| match c {
            ',' if digit(k.checked_sub(1)) && digit(Some(k + 1)) => '.',
            ',' => ';',
            c => *c,
        })
        .collect();
    if marked.contains(';') {
        return marked.replace(';', ",");
    }
    // Spaces part coordinates only when each word is a number: `3 m` is one length.
    let words: Vec<&str> = marked.split_whitespace().collect();
    let number = |w: &&str| {
        w.trim_start_matches(['@', '#', '+', '-'])
            .starts_with(|c: char| c.is_ascii_digit())
    };
    if words.len() > 1 && words.iter().all(number) {
        words.join(",")
    } else {
        marked
    }
}

#[cfg(test)]
mod pick_tests {
    use super::*;
    use arc_ui::egui;

    fn click(modifiers: egui::Modifiers) -> PointerEvent {
        PointerEvent {
            kind: PointerKind::Click,
            button: Some(PointerButton::Primary),
            modifiers,
            pixel: [0.0, 0.0],
            model: None,
            pixels_per_unit: None,
        }
    }

    /// While a command gathers its objects each pick adds; else a plain click replaces.
    #[test]
    fn the_picks_of_a_select_step_add_up() {
        let document = arc_doc::Document::open(
            arc_doc::Snapshot::empty(std::sync::Arc::new(archbuilder_commands::types().unwrap())),
            std::sync::Arc::new(arc_doc::graph::Evaluators::new()),
            arc_doc::DocumentConfig::default(),
        )
        .unwrap();
        let registry = archbuilder_commands::registry().unwrap();
        let session = Session::new(arc_command::Surface::Ui, [arc_command::Permission::Edit]);
        let mut interaction = WallInteraction::new(&AtomicU64::new(1));
        let none = egui::Modifiers::NONE;
        assert_eq!(interaction.pick_mode(&click(none)), "replace");
        assert_eq!(interaction.pick_mode(&click(egui::Modifiers::SHIFT)), "add");
        let env = Env {
            registry: &registry,
            document: &document,
            session: &session,
            selection: &[],
            seed: 1,
        };
        interaction
            .modify
            .begin(
                &env,
                &mut |_| Err(Error::new(arc_command::error::codes::PATH_IO)),
                archbuilder_commands::modify::MODIFY_MOVE,
            )
            .unwrap();
        assert!(interaction.modify.gathering());
        assert_eq!(interaction.pick_mode(&click(none)), "add");
        assert_eq!(
            interaction.pick_mode(&click(egui::Modifiers::COMMAND)),
            "toggle"
        );
    }
}

#[cfg(test)]
mod entry_tests {
    use super::comma_entry;

    #[test]
    fn a_decimal_comma_is_part_of_a_number_and_a_semicolon_or_space_parts_coordinates() {
        for (typed, read) in [
            ("3,5", "3.5"),
            ("3,5 m", "3.5 m"),
            ("3,5;4,2", "3.5,4.2"),
            ("3,5 4,2", "3.5,4.2"),
            ("5, 3", "5, 3"),
            ("3;4", "3,4"),
            ("3 -4,5", "3,-4.5"),
            ("@3,5;0", "@3.5,0"),
            ("@3,5<45", "@3.5<45"),
            ("3.5,4.2", "3.5,4.2"),
            ("", ""),
        ] {
            assert_eq!(comma_entry(typed), read, "{typed}");
        }
    }
}

/// The English shortcut letter of each keyword of the wall prompts.
const ENGLISH_SHORTCUTS: [(&str, char); 31] = [
    ("l_winder", 'i'),
    ("u_winder", 'n'),
    ("spiral", 'p'),
    ("radius", 'r'),
    ("straight", 's'),
    ("l_turn", 'l'),
    ("u_turn", 'u'),
    ("tread", 't'),
    ("left", 'l'),
    ("right", 'r'),
    ("displacement", 'd'),
    ("reference", 'r'),
    ("yes", 'y'),
    ("no", 'n'),
    ("offset", 'o'),
    ("sketch", 's'),
    ("walls", 'w'),
    ("done", 'd'),
    ("undo", 'u'),
    ("width", 'w'),
    ("sill", 's'),
    ("flip_hand", 'f'),
    ("flip_facing", 'a'),
    ("thickness", 't'),
    ("height", 'h'),
    ("location", 'l'),
    ("flip", 'f'),
    ("close", 'c'),
    ("center", 'c'),
    ("exterior", 'e'),
    ("interior", 'i'),
];

impl WallInteraction {
    /// The keyword of the active prompt that `text` names in the interface language (its label
    /// or the English shortcut letter), as the identifier the command line takes. The command
    /// line itself takes the identifier and the prompt's own shortcut letter.
    fn keyword_named(&mut self, cx: &InteractionContext<'_>, text: &str) -> Option<String> {
        let typed = text.trim();
        let prompt = self
            .current_line()
            .active()
            .and_then(|s| s.prompt())?
            .clone();
        if typed.is_empty() || prompt.keyword_options().next().is_none() {
            return None;
        }
        let language = cx.language();
        let localizer = self.localizer(language)?;
        let fold = |t: &str| arc_ui::fold_case(t, language);
        let wanted = fold(typed);
        let single = {
            let mut chars = wanted.chars();
            chars.next().filter(|_| chars.next().is_none())
        };
        // The prompt's own shortcut letter wins over the English letters of other keywords.
        if let Some(c) = single
            && let Some(o) = prompt.keyword_options().find(|o| {
                o.shortcut
                    .is_some_and(|s| fold(&s.to_string()).starts_with(c))
            })
        {
            return Some(o.id.clone());
        }
        prompt.keyword_options().find_map(|o| {
            let label = fold(&localizer.format(&o.label, &[]).text);
            let english = ENGLISH_SHORTCUTS
                .iter()
                .any(|(id, c)| *id == o.id && Some(*c) == single);
            (label == wanted || english).then(|| o.id.clone())
        })
    }
}

/// How near the edge of the view, in points, a drag pans it, and by how much each frame.
const PAN_EDGE: f64 = 24.0;
const PAN_STEP: f64 = 8.0;
/// How long the pointer of a drag rests before the command is asked whether it would run.
const JUDGE_REST: std::time::Duration = std::time::Duration::from_millis(150);
/// A dry run that takes less than this runs with every preview.
const QUICK: std::time::Duration = std::time::Duration::from_millis(8);

thread_local! {
    /// Whether a drag still waits to be judged.
    static UNJUDGED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// What the window last said of the display: its scale, the modifier keys held, the size of
    /// the view in points and whether the window has the focus.
    /// Whether the Space that is held has acted on a drag: its repeats do nothing.
    static SPACE_USED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static WINDOW: std::cell::Cell<(f64, arc_ui::egui::Modifiers, [f64; 2], bool)> =
        const { std::cell::Cell::new((1.0, arc_ui::egui::Modifiers::NONE, [0.0; 2], true)) };
}

/// The pan, in points to the right and up, of a drag whose pointer is at `pixel` of a view of
/// `size`.
fn edge_pan(pixel: [f64; 2], size: [f64; 2]) -> [f64; 2] {
    // A view not measured, or too small to have an inside, does not pan.
    if size.iter().any(|v| *v <= 4.0 * PAN_EDGE) {
        return [0.0; 2];
    }
    let side = |p: f64, length: f64| {
        if p < PAN_EDGE {
            -PAN_STEP
        } else if p > length - PAN_EDGE {
            PAN_STEP
        } else {
            0.0
        }
    };
    [side(pixel[0], size[0]), -side(pixel[1], size[1])]
}

/// The storey `id` belongs to; none for what belongs to no storey.
// shortcut: a stair or shaft that rises through storeys counts for its own only.
fn storey_above(snapshot: &arc_doc::Snapshot, mut id: ObjectId) -> Option<ObjectId> {
    for _ in 0..3 {
        id = spatial::get(snapshot, id)?.header.owner?;
        if spatial::type_of(snapshot, id).as_deref() == Some(archbuilder_model::types::STOREY) {
            return Some(id);
        }
    }
    None
}

/// Whether a pointer pressed at `press` and now at `at` (logical pixels) is dragging.
fn beyond_click(press: [f64; 2], at: [f64; 2]) -> bool {
    (at[0] - press[0]).hypot(at[1] - press[1]) > crate::direct::DRAG_PIXELS
}

/// What a refused command is told with. A value out of range names a field of a record, which
/// means nothing on the canvas.
fn words(l: &arc_app::locale::Localizer, error: &Error) -> String {
    if matches!(
        error.code(),
        "doc.value.out_of_range" | "doc.value.not_finite"
    ) {
        l.format(OUT_OF_RANGE.message_id, &[]).text
    } else {
        l.format_error(error).text
    }
}

/// The model distance of one arrow-key nudge, whatever the zoom.
const NUDGE_STEP: f64 = 0.01;

/// The nudges made in a row: the undo step they are, so that the next one can take its place.
struct Nudged {
    txn: arc_base::TransactionId,
    selection: Vec<ObjectId>,
    total: [f64; 2],
}

thread_local! {
    /// The 3D view shown in the last frame; `None` for a drawing.
    static SHOWN_3D: std::cell::Cell<Option<Shown>> = const { std::cell::Cell::new(None) };
    /// The pixels of a screen point, for the width of silhouettes.
    static PIXELS: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
    /// Whether the arrow keys have a selection to nudge, as of the last frame.
    static NUDGEABLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Whether something is temporarily hidden and whether it is revealed, as of the last frame.
    static TEMPORARY: std::cell::Cell<(bool, bool)> = const { std::cell::Cell::new((false, false)) };
}

/// What the view bar shows of temporary hide and reveal hidden.
pub(crate) fn temporary_state() -> (bool, bool) {
    TEMPORARY.get()
}

/// The 3D view the viewport shows and its display; `None` for a plan, section or elevation.
pub(crate) fn shown_3d() -> Option<Shown> {
    SHOWN_3D.get()
}

/// Tells the interaction how many pixels a screen point has.
pub(crate) fn set_pixels_per_point(pixels: f32) {
    PIXELS.set(pixels);
}

/// Whether the arrow keys belong to the selection rather than to the view.
pub(crate) fn nudgeable() -> bool {
    NUDGEABLE.get()
}

thread_local! {
    /// How soon the flash or the arrow of the last command changes.
    static NEXT_OUTCOME: std::cell::Cell<Option<std::time::Duration>> =
        const { std::cell::Cell::new(None) };
}

/// How soon the window should draw again for a drag that has not been judged, if at all: nothing
/// else would draw once the pointer rests.
pub(crate) fn repaint_after() -> Option<std::time::Duration> {
    let judged = { UNJUDGED.get().then_some(JUDGE_REST) };
    // The points of a scan arrive on a thread of their own.
    let scan = crate::cloud_view::is_reading().then_some(SCAN_REST);
    judged
        .into_iter()
        .chain(NEXT_OUTCOME.get())
        .chain(scan)
        .min()
}

/// Notes the display scale, the modifier keys, the size of the view and the focus of the window's
/// frame.
pub(crate) fn note_window(
    scale: f64,
    modifiers: arc_ui::egui::Modifiers,
    size: [f64; 2],
    focused: bool,
    space: bool,
    escape: bool,
) {
    if escape {
        ESCAPED.set(true);
    }
    if !space {
        SPACE_USED.set(false);
    }
    if scale.is_finite() && scale > 0.0 {
        WINDOW.set((scale, without_alt_gr(modifiers), size, focused));
    }
}

/// `modifiers` with AltGr, which the platform reports as Ctrl and Alt, counted as none.
fn without_alt_gr(mut modifiers: arc_ui::egui::Modifiers) -> arc_ui::egui::Modifiers {
    if modifiers.ctrl && modifiers.alt {
        modifiers.ctrl = false;
        modifiers.command = false;
        modifiers.alt = false;
    }
    modifiers
}

/// `event` in logical points, so that every pixel size here holds at any display scale.
fn logical(event: &PointerEvent, scale: f64) -> PointerEvent {
    PointerEvent {
        pixel: event.pixel.map(|v| v / scale),
        pixels_per_unit: event.pixels_per_unit.map(|p| p / scale),
        modifiers: without_alt_gr(event.modifiers),
        ..*event
    }
}

impl Interaction for WallInteraction {
    fn pointer(&mut self, cx: &InteractionContext<'_>, event: &PointerEvent) -> bool {
        let event = &logical(event, WINDOW.get().0);
        if let Some(taken) = self.face_pointer(cx, event) {
            return taken;
        }
        if event.kind == PointerKind::Press {
            self.no_menu = false;
            self.arrow_pressed = false;
            let size = WINDOW.get().2;
            if event.button == Some(arc_ui::egui::PointerButton::Primary)
                && let Some(taken) = self.outcomes.take(event.pixel, size).or_else(|| {
                    // A handle or a value under the pointer wins over a corner's button.
                    if self.direct.on_control() {
                        return None;
                    }
                    let trim = archbuilder_commands::edit::MODIFY_TRIM;
                    let params = self.corners.take(event.pixel, size)?;
                    Some(outcome::Taken::Command(trim, params))
                })
            {
                match taken {
                    outcome::Taken::View(view) => self.habits.view = Some(view),
                    outcome::Taken::Command(name, params) => {
                        let mut invocation = Invocation::new(name, params);
                        invocation.seed = self.next_seed();
                        if let Err(error) = cx.invoke(invocation) {
                            self.notice_error(cx, &error);
                        }
                    }
                }
                self.arrow_pressed = true;
            }
        }
        // The press on the arrow or on a button of the offer selects nothing and starts nothing,
        // nor do its release and the click that release makes.
        if self.arrow_pressed
            && matches!(
                event.kind,
                PointerKind::Press | PointerKind::Release | PointerKind::Click
            )
        {
            return true;
        }
        self.just_reported = false;
        if event.kind != PointerKind::Move {
            self.habits.swallow_enter = None;
        }
        if event.kind == PointerKind::DoubleClick && !self.in_place.open {
            self.double_click(cx, event);
            return false;
        }
        // A pointer that moves on starts over at the best snap.
        if self.snap_skip != 0
            && (event.pixel[0] - self.skip_at[0]).hypot(event.pixel[1] - self.skip_at[1]) > 3.0
        {
            self.snap_skip = 0;
        }
        if matches!(event.kind, PointerKind::Move | PointerKind::Click) {
            self.habits.pointer = Some(*event);
        }
        let handled = self.pointer_inner(cx, event);
        self.follow_outline();
        self.report_chains(cx);
        self.note_last();
        if !self.modify.running() && !self.ghost.is_empty() {
            self.clear_modify_overlays();
        }
        handled
    }

    fn input_changed(&mut self, cx: &InteractionContext<'_>, text: &str) -> Option<LineAction> {
        self.habit_input(cx, text)
    }

    fn handles(&self, command: &str) -> bool {
        // Undo steps back inside a running command and cancels it at its first prompt.
        command == arc_app::commands::EDIT_UNDO
            || command == crate::shortcuts::ui::NUDGE
            || self.in_place.open
                && [
                    arc_app::commands::EDIT_REDO,
                    arc_app::commands::SELECT_CLEAR,
                ]
                .contains(&command)
            || command == crate::shortcuts::ui::NEXT_SNAP
            // Escape during a drag or a box ends it, and closes the offer, keeping the selection.
            || command == arc_app::commands::SELECT_CLEAR
                && (self.gesture_live()
                    || self.outcomes.showing()
                    || self.filming()
                    || crate::face_tool::active())
            || FILE_COMMANDS.contains(&command)
    }

    fn key(&mut self, cx: &InteractionContext<'_>, input: &KeyInput) -> KeyReply {
        self.habits.swallow_enter = None;
        self.follow_outline();
        if self.tool.type_value(input) || self.outline_box.type_value(input) {
            return KeyReply::Consumed;
        }
        self.habit_key(cx, input)
    }

    fn unfinished(&self, cx: &InteractionContext<'_>) -> Option<&'static str> {
        let lost = crate::in_place::with(cx.tab(), |s| s.changed() || s.drawing());
        (lost == Some(true)).then_some(DRAFT_LOST.message_id)
    }

    fn closing(&mut self, cx: &InteractionContext<'_>) {
        // What was not finished goes with its tab.
        crate::in_place::close(cx.tab());
    }

    fn context_menu(&self, cx: &InteractionContext<'_>) -> Vec<ContextEntry> {
        // A right click during these tools steps back once and opens no menu.
        if self.geometry.keeps_menu_closed() {
            return Vec::new();
        }
        self.habit_menu(cx)
    }

    fn take_view(&mut self) -> Option<ViewRequest> {
        self.habits.take_view()
    }

    fn take_picture(&mut self) -> Option<arc_app::shell::PictureRequest> {
        self.next_picture()
    }

    fn advance(&mut self, _: &InteractionContext<'_>) -> Result<bool> {
        Ok(self.filming())
    }

    fn frame(&mut self, cx: &InteractionContext<'_>) {
        // The plan symbols follow the camera of this frame, not the last pointer event.
        self.update_view(cx, None);
        self.geometry_frame(cx);
        self.scan_frame(cx);
        let right = cx.camera().right();
        self.right_xy = [right.x, right.y];
        if let Ok(document) = cx.document() {
            let unit = archbuilder_model::spatial::unit_settings(&document.snapshot());
            self.label_units = (unit, cx.decimal_separator());
            self.tool.frame(unit, cx.decimal_separator());
            self.outline_box.frame(unit, cx.decimal_separator());
        }
        self.follow_outline();
        // The value box and the reason a shape is refused are written from the catalogs.
        if self.tool.chain().is_some() || self.floors.running() || self.stairs.running() {
            let _ = self.localizer(cx.language());
        }
        if self.wake > 0 {
            // Bringing the command line forward is an action of the shell, which draws again.
            self.wake -= 1;
            cx.ask_panel(crate::COMMAND_LINE);
        }
        self.habit_frame(cx);
        self.in_place_frame(cx);
        self.film_frame(cx);
        SHOWN_3D.set(self.habits.shown_3d);
        TEMPORARY.set((self.habits.vis.active(), self.habits.reveal));
        self.type_frame(cx);
        self.say_stair_warnings(cx);
        self.refresh_highlight(cx);
        self.follow_drag(cx);
        UNJUDGED.set(self.unjudged.is_some() && self.direct.dragging());
        // What the snap held and tracked ends with the tool or the drag it served.
        if !self.tool_running() && !self.direct.active() {
            self.held_snap = None;
            self.last_point = None;
            self.snap_skip = 0;
            self.rested.clear();
        }
        NUDGEABLE.set(
            !cx.selection().is_empty()
                && !cx.read_only()
                && !self.tool_running()
                && !self.direct.active()
                && self.band.is_none(),
        );
        self.refresh_direct(cx);
        self.show_outcome(cx);
        self.quick = match cx.document() {
            Ok(document) if !cx.read_only() && !self.tool_running() && !self.direct.active() => {
                picked(&document.snapshot(), cx.selection())
                    .map(crate::chrome::quick_commands)
                    .unwrap_or_default()
            }
            _ => Vec::new(),
        };
    }

    fn dynamic(&mut self, cx: &InteractionContext<'_>, event: &DynamicEvent) {
        self.habits.swallow_enter = None;
        if self.rename_event(cx, event) {
            return;
        }
        // The value box answers about the document as it is when Enter is pressed.
        self.refresh_direct(cx);
        if self.tool.value_event(event) {
            let ran = self.with_tool(cx, |tool, env, run| tool.place_value(env, run));
            if let Some(error) = ran.err().or_else(|| self.tool.take_error()) {
                self.notice_error(cx, &error);
                self.wake = WAKE_FRAMES;
            }
        }
        self.follow_outline();
        if self.outline_box.value_event(event) {
            self.place_outline(cx);
        }
        if let Some(done) = self.direct.edited(event) {
            self.run_direct(cx, done);
        }
        self.refresh_direct(cx);
    }

    #[allow(
        clippy::too_many_lines,
        clippy::cognitive_complexity,
        reason = "one arm per line action and tool"
    )]
    fn line(&mut self, cx: &InteractionContext<'_>, action: LineAction) -> Result<()> {
        self.just_reported = false;
        // The prompts of this action are shown in the language of now ([`Self::with_point_format`]).
        let _ = self.localizer(cx.language());
        // The application's file commands are asked of the shell directly: a prompt left on its
        // own command line would otherwise read them as answers, and nothing could be saved.
        let file = match &action {
            LineAction::Submit(text) => file_line(text),
            LineAction::Invoke(i) | LineAction::CancelThen(i) => FILE_COMMANDS
                .contains(&i.command.as_str())
                .then(|| i.clone()),
            _ => None,
        };
        if let Some(intent) = file {
            if ![
                arc_app::commands::FILE_SAVE,
                arc_app::commands::FILE_SAVE_AS,
            ]
            .contains(&intent.command.as_str())
            {
                self.stop_all();
                crate::component_picker::close();
                crate::detail_picker::close();
            }
            cx.ask(intent);
            return Ok(());
        }
        if let Some(result) = self.in_place_line(cx, &action) {
            return result;
        }
        // Escape ends a walk that plays or a video that is being saved before anything else.
        let escape = match &action {
            LineAction::Cancel | LineAction::ClearInput => true,
            LineAction::Invoke(i) => i.command == arc_app::commands::SELECT_CLEAR,
            _ => false,
        };
        if escape && crate::face_tool::stop() {
            return Ok(());
        }
        if escape && self.stop_filming(cx) {
            return Ok(());
        }
        // Enter decided on an idle line can arrive after a command started in the same frame (a
        // typed shortcut and Enter typed at once): it answers that command, it does not repeat.
        let action = match action {
            LineAction::Repeat if self.line_active() => LineAction::Submit(String::new()),
            other => other,
        };
        // Every line action uses up the mark of a typed shortcut; only its own start re-arms it.
        let mark = self.habits.swallow_enter.take();
        if (matches!(&action, LineAction::Submit(t) if t.trim().is_empty())
            || matches!(action, LineAction::Repeat))
            && self.confirms_shortcut(cx, mark.as_ref())
        {
            return Ok(());
        }
        let started =
            mark == Some(habits::EnterMark::Armed) && matches!(action, LineAction::Invoke(_));
        // An error a click left comes first; one this action left (a rejected answer) is shown now.
        let pending = self
            .tool
            .take_error()
            .or_else(|| self.inserts.take_error())
            .or_else(|| self.floors.take_error())
            .or_else(|| self.rooms.take_error())
            .or_else(|| self.stairs.take_error())
            .or_else(|| self.datums.take_error())
            .or_else(|| self.modify.take_error());
        self.refresh_highlight(cx);
        self.update_view(cx, None);
        let kept = (self.gesture_live() || self.outcomes.showing())
            && matches!(&action, LineAction::Invoke(i) if i.command == arc_app::commands::SELECT_CLEAR);
        if kept {
            self.outcomes.dismiss();
        }
        let action = if kept { LineAction::Cancel } else { action };
        if matches!(action, LineAction::Cancel | LineAction::ClearInput) {
            crate::component_picker::close();
            crate::detail_picker::close();
            self.picker.reset();
            self.direct.cancel();
            self.band = None;
            self.cancel_annotate_drag();
            self.refresh_direct(cx);
        }
        // A line that is exactly a shortcut starts its command, as Enter on it does.
        let shortcut = match &action {
            LineAction::Submit(text) => self.shortcut_for(cx, text),
            _ => None,
        };
        let rooming = self.rooms.running() || self.stairs.running();
        let stairing = self.stairs.running();
        let datuming = self.datums.running();
        let annotating = self.annotate.mode().is_some();
        let inserting = self.inserts.running();
        let flooring = self.floors.running();
        let modifying = self.modify.running();
        // A typed line or a button's command ends match type; an empty Enter ends it below.
        if matches!(&action, LineAction::Submit(t) if !t.trim().is_empty()) {
            self.matching = None;
            self.attaching = None;
        }
        let stepped = matches!(&action, LineAction::Invoke(i)
            if i.command == crate::shortcuts::ui::NEXT_SNAP);
        // The name of another tool, typed while this one asks for a point.
        let other = match &action {
            LineAction::Submit(text) if self.names_tool(text) => Some(text.clone()),
            _ => None,
        };
        let mut switch = false;
        // The whole drawing is shown without leaving the tool.
        if other.is_none()
            && let LineAction::Submit(text) = &action
            && !annotating
            && self.line_active()
            && self.table(cx).command(text.trim()) == Some(crate::shortcuts::ui::ZOOM_EXTENTS)
        {
            return self.intent(cx, &Intent::new(crate::shortcuts::ui::ZOOM_EXTENTS));
        }
        let result = match action {
            LineAction::ClearInput => Ok(()),
            // Escape at the match prompt ends it; the shell says `*Cancel*` for the prompt.
            LineAction::Cancel if self.attaching.is_some() => {
                self.attaching = None;
                Ok(())
            }
            LineAction::Submit(t) if self.attaching.is_some() && t.trim().is_empty() => {
                self.attach_enter(cx);
                Ok(())
            }
            // Joins, cuts, corners and face regions: Escape steps back once, text answers.
            LineAction::Cancel if self.geometry.running() => {
                self.geometry.escape();
                Ok(())
            }
            LineAction::Submit(text) if self.geometry.running() => {
                self.geometry_text(cx, &text);
                Ok(())
            }
            // A word of these tools starts one only while no other tool waits for a line (a
            // text note may hold the same word); a command identifier while no text is asked.
            LineAction::Submit(text)
                if !(self.annotate.awaiting_text()
                    || crate::geometry_tools::is_word(&text) && self.line_active())
                    && self.geometry_start(cx, text.trim()) =>
            {
                Ok(())
            }
            LineAction::Cancel if self.matching.is_some() => {
                self.matching = None;
                Ok(())
            }
            // Enter ends match type too, and says so.
            LineAction::Submit(_) if self.matching.is_some() => {
                self.matching = None;
                self.say(cx, CANCELLED, &[]);
                Ok(())
            }
            LineAction::Cancel if self.sketching.is_some() => {
                self.sketch_cancel(cx);
                Ok(())
            }
            LineAction::Submit(text) if self.sketching.is_some() => self.sketch_text(cx, &text),
            LineAction::Back if self.sketching.is_some() => Ok(()),
            LineAction::Cancel if annotating => {
                if self.annotate.escape() {
                    self.annotate_hover.clear();
                }
                Ok(())
            }
            LineAction::Back if annotating => Ok(()),
            LineAction::Submit(text)
                if annotating && !self.annotate.awaiting_text() && self.names_command(&text) =>
            {
                self.stop_all();
                self.intent(cx, &Intent::new(text.trim()))
            }
            LineAction::Submit(text) if annotating => {
                if text.trim().is_empty() && !self.annotate.awaiting_text() {
                    self.stop_all();
                    return Ok(());
                }
                let text = if self.annotate.awaiting_text() || cx.decimal_separator() != ',' {
                    text
                } else {
                    comma_entry(&text)
                };
                self.annotate_text(cx, &text)
            }
            LineAction::Cancel if datuming => {
                self.stop_all();
                Ok(())
            }
            LineAction::Cancel
                if stairing
                    && self.stairs.command() == archbuilder_commands::spaces::SEPARATION_CREATE =>
            {
                self.with_stairs(cx, |tool, env, run| tool.escape(env, run))
            }
            LineAction::Cancel if rooming => {
                self.stop_all();
                Ok(())
            }
            LineAction::Cancel if flooring => {
                self.with_floors(cx, |tool, env, run| tool.escape(env, run))
            }
            LineAction::Cancel if modifying => {
                self.modify.stop();
                Ok(())
            }
            LineAction::Cancel if inserting => {
                self.stop_all();
                Ok(())
            }
            LineAction::Cancel => self.with_tool(cx, |tool, env, run| tool.escape(env, run)),
            LineAction::Back if datuming => {
                self.with_datums(cx, |tool, env, run| tool.back(env, run))
            }
            LineAction::Back if stairing => {
                self.with_stairs(cx, |tool, env, run| tool.back(env, run))
            }
            LineAction::Back if rooming => Ok(()),
            LineAction::Back if flooring => {
                self.with_floors(cx, |tool, env, run| tool.back(env, run))
            }
            LineAction::Back if modifying => {
                self.with_modify(cx, |tool, env, run| tool.back(env, run))
            }
            LineAction::Back if inserting => {
                self.with_inserts(cx, |tool, env, run| tool.back(env, run))
            }
            LineAction::Back => self.with_tool(cx, |tool, env, run| tool.back(env, run)),
            LineAction::Submit(text) if text.trim() == arc_app::commands::EDIT_UNDO => {
                self.undo(cx)
            }
            LineAction::Invoke(intent) if intent.command == arc_app::commands::EDIT_UNDO => {
                self.undo(cx)
            }
            // A button of these commands starts its prompts (or, for statistics, its report).
            LineAction::Submit(text)
                if PROMPTED.contains(&text.trim())
                    || habits::OPENS_PROPERTIES.contains(&text.trim())
                    || text.trim() == archbuilder_commands::structure::STOREY_DELETE
                    || REPEATED.contains(&text.trim())
                    || DETAILS.contains(&text.trim())
                    || text.trim() == archbuilder_commands::curtain::CURTAIN_WALL
                    || text.trim() == archbuilder_commands::wall::WALL_CREATE_ARC
                    || text.trim() == STATISTICS
                    || text.trim() == archbuilder_commands::run::SYSTEM_CHECK
                    || text.trim() == archbuilder_commands::set_drawings::SET_DRAW
                    || text.trim() == archbuilder_commands::run_drawings::RUN_DRAW_PARTS
                    || text.trim() == archbuilder_commands::run_drawings::RUN_DRAW_RISERS
                    || text.trim() == archbuilder_commands::run_drawings::RUN_DRAW_ISOMETRIC
                    || text.trim() == archbuilder_commands::sun::SUN_STUDY
                    || text.trim() == archbuilder_commands::circuit::CIRCUIT_CREATE
                    || text.trim() == archbuilder_commands::sizing::SYSTEM_SIZE
                    || text.trim() == archbuilder_commands::loads::SPACE_LOADS
                    || text.trim() == archbuilder_commands::run::RUN_OPENINGS
                    || text.trim() == archbuilder_commands::run::SHARE_HANGERS
                    || text.trim()
                        == archbuilder_commands::family_project::FAMILY_LOAD_SERVICES =>
            {
                self.stop_all();
                self.intent(cx, &Intent::new(text.trim()))
            }
            // The button or bare name of a command that takes a file asks for it, as its menu
            // entry does.
            LineAction::Submit(text) if takes_file(text.trim()) => {
                self.intent(cx, &Intent::new(text.trim()))
            }
            // The buttons of grids, reference planes and sections start the datum tool, so that
            // the points are clicked; typed text would run the command's own prompts, which no
            // click answers.
            LineAction::Submit(text) if DATUM_COMMANDS.contains(&text.trim()) => {
                self.stop_all();
                self.intent(cx, &Intent::new(text.trim()))
            }
            // The typed words of the Annotate tab start its tools like its buttons.
            LineAction::Submit(text)
                if annotation_mode(text.trim()).is_some() && !self.tool.active() =>
            {
                self.stop_all();
                self.intent(cx, &Intent::new(text.trim()))
            }
            LineAction::Submit(_) if shortcut.is_some() => {
                let command = shortcut.clone().unwrap_or_default();
                self.intent(cx, &Intent::new(command))
            }
            LineAction::Submit(text)
                if !(inserting || flooring || modifying || rooming || self.tool.active())
                    && self.habit_word(&text).is_some() =>
            {
                let intent = self
                    .habit_word(&text)
                    .unwrap_or_else(|| Intent::new(WALL_CREATE));
                self.intent(cx, &intent)
            }
            // The button types the command, which reads a file: it runs in the folder of that file.
            LineAction::Submit(text)
                if RELOADS.iter().any(|(reload, _)| *reload == text.trim()) =>
            {
                self.intent(cx, &Intent::new(text.trim()))
            }
            LineAction::Submit(text) if export_line(&text).is_some() => {
                self.stop_all();
                self.export_ifc(cx, export_line(&text).flatten())
            }
            LineAction::Submit(text) if mesh_line(&text).is_some() => {
                self.stop_all();
                self.export_mesh(cx, mesh_line(&text).flatten())
            }
            // The command alone knows no window: the picture is of this one.
            LineAction::Submit(text) if picture_line(&text).is_some() => {
                picture_line(&text).map_or(Ok(()), |intent| self.intent(cx, &intent))
            }
            LineAction::Submit(text) if publish_line(&text).is_some() => {
                self.stop_all();
                let (command, path) = publish_line(&text).unwrap_or_default();
                self.publish_file(cx, &Intent::new(command).with("path", path))
            }
            LineAction::Submit(text)
                if !(inserting || flooring || modifying || rooming || self.tool.active())
                    && self.path_command(&text).is_some() =>
            {
                self.stop_all();
                self.path_command(&text)
                    .map_or(Ok(()), |parsed| self.run_path_command(cx, parsed))
            }
            LineAction::Submit(text)
                if (inserting || flooring || modifying || rooming || self.tool.active())
                    && self.names_command(&text) =>
            {
                self.stop_all();
                self.intent(cx, &Intent::new(text.trim()))
            }
            LineAction::Submit(text) if datuming => {
                let text = self.typed(cx, &text);
                let r = self.with_datums(cx, |tool, env, run| tool.text(env, run, &text));
                if let Some(error) = self.datums.take_error() {
                    if other.is_some() && unreadable(&error) {
                        switch = true;
                    } else {
                        self.notice_error(cx, &error);
                    }
                }
                r
            }
            LineAction::Submit(text) if self.outline_takes(text.trim()) => {
                self.choose_outline(cx, text.trim())
            }
            LineAction::Submit(text) if stairing => {
                let text = self.typed(cx, &text);
                let r = self.with_stairs(cx, |tool, env, run| tool.text(env, run, &text));
                // A refused answer is said here; the prompt stays.
                if let Some(error) = self.stairs.take_error() {
                    if other.is_some() && unreadable(&error) {
                        switch = true;
                    } else {
                        self.notice_error(cx, &error);
                    }
                }
                r
            }
            LineAction::Submit(text) if is_stair_word(&text) && !self.tool.active() => {
                self.intent(cx, &Intent::new(STAIR_CREATE))
            }
            LineAction::Submit(text) if rooming => {
                let text = self.typed(cx, &text);
                self.with_rooms(cx, |tool, env, run| tool.text(env, run, &text))
            }
            LineAction::Submit(text) if is_room_word(&text) && !self.tool.active() => {
                self.intent(cx, &Intent::new(ROOM_PLACE))
            }
            LineAction::Submit(text) if modifying => {
                let text = self.typed(cx, &text);
                self.with_modify(cx, |tool, env, run| tool.text(env, run, &text))
            }
            LineAction::Submit(text)
                if !inserting
                    && !flooring
                    && !self.tool.active()
                    && command_named(&text).is_some() =>
            {
                self.intent(
                    cx,
                    &Intent::new(command_named(&text).unwrap_or(WALL_CREATE)),
                )
            }
            LineAction::Submit(text) if flooring => {
                let text = self.typed(cx, &text);
                self.with_floors(cx, |tool, env, run| tool.text(env, run, &text))
            }
            LineAction::Submit(text) if kind_named(&text).is_some() => {
                let kind = kind_named(&text);
                self.intent(cx, &Intent::new(kind.map_or(WALL_CREATE, insert_command)))
            }
            LineAction::Submit(text) if inserting => {
                let text = self.typed(cx, &text);
                let under = self.hover.as_ref().map(|h| h.wall);
                self.with_inserts(cx, |tool, env, run| tool.text(env, run, &text, under))
            }
            LineAction::Submit(text) if is_floor_word(&text) && !self.tool.active() => {
                self.intent(cx, &Intent::new(FLOOR_CREATE))
            }
            LineAction::Submit(text) if is_roof_word(&text) && !self.tool.active() => {
                self.intent(cx, &Intent::new(ROOF_CREATE))
            }
            LineAction::Submit(text)
                if boundary_command(&text).is_some() && !self.tool.active() =>
            {
                self.intent(
                    cx,
                    &Intent::new(boundary_command(&text).unwrap_or(ROOF_CREATE)),
                )
            }
            LineAction::Submit(text) if sketch::is_sketch_word(&text) && !self.tool.active() => {
                self.intent(
                    cx,
                    &Intent::new(archbuilder_commands::floor::FLOOR_EDIT_BOUNDARY),
                )
            }
            LineAction::Submit(text) if text.trim() == FLOOR_ADD_HOLE => {
                self.intent(cx, &Intent::new(FLOOR_ADD_HOLE))
            }
            LineAction::Submit(text) if !self.tool.active() && is_erase_word(text.trim()) => {
                self.intent(cx, &Intent::new(OBJECT_DELETE))
            }
            LineAction::Submit(text) => {
                let text = self.typed(cx, &text);
                self.with_tool(cx, |tool, env, run| tool.text(env, run, &text))
            }
            LineAction::Repeat => self.repeat(cx),
            LineAction::Invoke(intent) => self.intent(cx, &intent),
            LineAction::CancelThen(intent) => {
                self.stop_all();
                self.intent(cx, &intent)
            }
        };
        if !self.inserts.running() {
            self.hover = None;
        }
        if !self.floors.running() {
            self.floor_hover.clear();
        }
        if !self.rooms.running() {
            self.room_hover.clear();
        }
        if !self.stairs.running() {
            self.stair_ghost.clear();
        }
        if !self.datums.running() {
            self.datum_ghost.clear();
        }
        self.report_chains(cx);
        // A step to the next snap has just set the marker and its name.
        if !stepped && !self.modify.running() {
            self.clear_modify_overlays();
        }
        self.note_last();
        if self.tool.take_undo() || self.floors.take_undo() || self.stairs.take_undo() {
            // The wall taken back is undone with the document's own undo.
            cx.ask(Intent::new(arc_app::commands::EDIT_UNDO));
        }
        let fresh = self
            .tool
            .take_error()
            .or_else(|| self.inserts.take_error())
            .or_else(|| self.floors.take_error())
            .or_else(|| self.rooms.take_error())
            .or_else(|| self.stairs.take_error())
            .or_else(|| self.datums.take_error())
            .or_else(|| self.modify.take_error());
        if let Some(text) = other
            && (switch || fresh.as_ref().is_some_and(unreadable))
        {
            self.stop_all();
            return self.line(cx, LineAction::Submit(text));
        }
        if started {
            // A command that finished at once (pin, zoom extents) waits at no prompt: the key is
            // empty, and the Enter that confirms its shortcut is dropped all the same.
            self.habits.swallow_enter = Some(habits::EnterMark::Waiting {
                prompt: self.output().prompt.map(|p| p.key).unwrap_or_default(),
                camera: *cx.camera(),
            });
        }
        result
            .and(pending.map_or(Ok(()), Err))
            .and(fresh.map_or(Ok(()), Err))
    }

    #[allow(clippy::too_many_lines, reason = "one field of the output per line")]
    fn output(&self) -> InteractionOutput {
        InteractionOutput {
            overlays: self
                .preview()
                .into_iter()
                .chain(self.marker())
                .chain(self.snap_label())
                .chain(self.outcome_overlays.iter().cloned())
                .chain(self.tracking())
                .chain(self.angle_label())
                .chain(self.insert_overlays())
                .chain(self.floor_overlays())
                .chain(self.sketch_overlays())
                .chain(self.in_place_overlays())
                .chain(self.room_hover.iter().cloned())
                .chain(self.plane_overlays.iter().cloned())
                .chain(crate::face_tool::overlays())
                .chain(self.stair_ghost.iter().cloned())
                .chain(self.datum_ghost.iter().cloned())
                .chain(self.geometry.overlays().iter().cloned())
                .chain(crate::overlap_view::at_scale(self.geometry.hatch(), self.ppu).cloned())
                .chain(self.annotate_hover.iter().cloned())
                .chain(self.band_overlay())
                .chain(self.section_box_edges())
                .chain(self.pick_hover.iter().cloned())
                .chain(self.ghost.iter().cloned())
                .chain(self.direct_overlays.iter().cloned())
                .chain(self.symbols.iter().flat_map(|(_, o)| o.iter().cloned()))
                // Last, so that the selection's outline lies over the hover highlight of the wall.
                .chain(self.highlight.iter().cloned())
                .collect(),
            ..self.state()
        }
    }

    #[allow(clippy::too_many_lines, reason = "one field of the output per line")]
    fn state(&self) -> InteractionOutput {
        let line = self.current_line();
        let prompt = line
            .active()
            .and_then(|s| s.prompt())
            .cloned()
            .or_else(|| {
                self.modify
                    .gathering()
                    .then(archbuilder_commands::modify::select_prompt)
            })
            .or_else(|| self.annotate_prompt())
            .or_else(|| self.match_prompt())
            .or_else(|| self.attach_prompt())
            .or_else(|| self.geometry_prompt())
            .or_else(|| self.sketch_prompt())
            .or_else(|| self.in_place_prompt())
            .map(|p| self.with_point_format(p));
        let mut options = keyword_controls(prompt.as_ref());
        let display = self
            .habits
            .shown_3d
            .map(|s| crate::display_dialog::preview(s.tab, s.view).unwrap_or((s.style, s.look)));
        self.add_shapes(&mut options);
        if prompt.is_none() && options.is_empty() {
            options.options = self
                .quick
                .iter()
                .map(|(line, label, tooltip)| OptionControl {
                    id: line.clone(),
                    label: label.clone(),
                    shortcut: None,
                    tooltip: tooltip.clone(),
                    selected: false,
                })
                .collect();
        }
        // The selection is the tab's: the shell fills `has_selection` and the highlight from it.
        InteractionOutput {
            status: LineStatus {
                // Escape reaches the controller only while something is active.
                active: self.line_active() || self.filming() || crate::face_tool::active(),
                // The walls of a chain and the elements made count: Back (Ctrl+Z, Undo last
                // point) takes the last one back.
                answers: self.steps_back(),
                has_selection: false,
                has_last: line.last().is_some(),
            },
            prompt,
            options,
            // A plan is one object of the viewport, so tinting what is under the pointer would
            // color all of it; the hover and the selection of a plan are overlays.
            plain: self.habits.plan.is_some(),
            overlays: Vec::new(),
            cursor: self
                .tool
                .chain()
                .map(|_| ())
                .or(self.inserts.running().then_some(()))
                .or(self.floors.running().then_some(()))
                .or(self.rooms.running().then_some(()))
                .or(self.stairs.running().then_some(()))
                .or(self.datums.running().then_some(()))
                .or(self.annotate.mode().map(|_| ()))
                .or(self.modify.prompting().then_some(()))
                .and(self.cursor),
            dynamic: self
                .direct
                .input()
                .map(|(_, mut field)| {
                    if let Some((_, localizer)) = &self.messages {
                        self.direct.explain(&mut field, localizer);
                    }
                    arc_app::shell::DynamicOutput {
                        prompt: crate::direct::EDIT_PROMPT.message_id.to_owned(),
                        fields: vec![field],
                    }
                })
                .or_else(|| {
                    self.habits
                        .rename_field()
                        .map(|field| arc_app::shell::DynamicOutput {
                            prompt: habits::rename_label().to_owned(),
                            fields: vec![field],
                        })
                })
                .or_else(|| {
                    let mut fields = self.tool.value_box(self.cursor)?;
                    if let Some((_, localizer)) = &self.messages {
                        self.tool.explain(&mut fields, localizer);
                    }
                    Some(arc_app::shell::DynamicOutput {
                        prompt: crate::wall_tool::VALUE_PROMPT.to_owned(),
                        fields,
                    })
                })
                .or_else(|| {
                    let mut fields = self.outline_box.value_box(self.cursor)?;
                    if let Some((_, localizer)) = &self.messages {
                        self.outline_box.explain(&mut fields, localizer);
                    }
                    Some(arc_app::shell::DynamicOutput {
                        prompt: crate::wall_tool::VALUE_PROMPT.to_owned(),
                        fields,
                    })
                }),
            pointer_icon: self.direct_icon,
            banner: self.habits.banner.clone(),
            hidden: self.habits.lists.hidden.clone(),
            isolated: self.habits.lists.isolated.clone(),
            shading: display.map(|(style, look)| views::shading(style, &look)),
            look: display.map_or(arc_gpu::Look::DEFAULT, |(style, look)| {
                views::look(style, &look, self.habits.true_north, PIXELS.get())
            }),
            section: self.habits.section.clone(),
            history: self.notices.clone(),
            history_first: self.notices_first,
            // An idle line takes inline arguments (`app.file.open path=<file>`); answers end at Enter.
            inline_arguments: !self.tool.active()
                && !self.inserts.running()
                && !self.floors.running()
                && !self.rooms.running()
                && !self.stairs.running()
                && !self.datums.running()
                && self.annotate.mode().is_none()
                && !self.modify.running()
                && self.sketching.is_none()
                && !self.in_place.open,
            // A chain of walls or of copies says once when it ends, not after each wall or copy.
            reports_results: self.just_reported
                || self.tool.chain().is_some_and(|c| c.walls > 0)
                || self.modify.copies() > 0,
            ..InteractionOutput::default()
        }
    }
}

/// The view the tab shows: the plan, else the model view.
fn open_view_of(cx: &InteractionContext<'_>, snapshot: &arc_doc::Snapshot) -> Option<ObjectId> {
    crate::plan_state::current_in(cx.tab(), snapshot)
        .or_else(|| crate::plan_state::model_in(cx.tab(), snapshot))
}

/// The elements the open plan does not show, which its picture does not offer to a click: those
/// of other storeys lie above and below what is seen. Empty when no plan is open.
fn off_plan(cx: &InteractionContext<'_>, snapshot: &arc_doc::Snapshot) -> Vec<ObjectId> {
    let Some((view, (storey, _))) = crate::plan_state::current_in(cx.tab(), snapshot)
        .and_then(|v| Some((v, crate::plan_state::storey_of(snapshot, v)?)))
    else {
        return Vec::new();
    };
    let drawn = crate::plan_state::drawn(snapshot, view);
    let here = |id: ObjectId| {
        // Up the owners: a door is owned by its wall, the wall by the storey.
        std::iter::successors(spatial::get(snapshot, id), |o| {
            spatial::get(snapshot, o.header.owner?)
        })
        .take(4)
        .any(|o| o.id == storey)
    };
    snapshot
        .iter()
        .map(|(_, o)| o.id)
        .filter(|id| {
            spatial::type_of(snapshot, *id)
                .is_some_and(|k| archbuilder_model::types::is_element(&k))
                && !(here(*id) && drawn.as_ref().is_none_or(|d| d.contains(id)))
        })
        .collect()
}

/// The work plane the open view shows.
fn shown_plane(cx: &InteractionContext<'_>) -> Option<archbuilder_model::datum::Plane> {
    let snapshot = cx.document().ok()?.snapshot();
    let view = open_view_of(cx, &snapshot)?;
    let building = spatial::buildings(&snapshot).first()?.id;
    archbuilder_model::datum::shown_in(&snapshot, view, building)
}

/// The light fill of the plane with its grid over it.
fn plane_overlays(plane: &archbuilder_model::datum::Plane) -> Vec<ProductOverlay> {
    let at = |p: &[f64; 3]| Point3::new(p[0], p[1], p[2]);
    let mut lines = crate::extract_datum::plane_grid(plane).into_iter();
    let Some(outline) = lines.next() else {
        return Vec::new();
    };
    let fill = ProductOverlay::Fill {
        rings: vec![outline.iter().map(at).collect()],
    }
    .colored(arc_ui::OverlayColor::Rgba([242, 191, 51, 28]));
    let line = |points: Vec<Point3>| {
        ProductOverlay::Path {
            points,
            dashed: false,
        }
        .colored(arc_ui::OverlayColor::Rgba([242, 191, 51, 140]))
    };
    let closed = outline.iter().chain(outline.first()).map(at).collect();
    std::iter::once(fill)
        .chain([line(closed)])
        .chain(lines.map(|l| line(l.iter().map(at).collect())))
        .collect()
}

impl WallInteraction {
    /// A click while a face or an element is being picked.
    fn face_pointer(&mut self, cx: &InteractionContext<'_>, event: &PointerEvent) -> Option<bool> {
        if !crate::face_tool::active() {
            return None;
        }
        let snapshot = cx.document().ok()?.snapshot();
        let in_plan = crate::plan_state::current_in(cx.tab(), &snapshot).is_some();
        let ray = event.model.and_then(|m| view_ray(cx, m));
        let selected = cx.selection().first().copied();
        let mut hidden = self.habits.lists.hidden.clone();
        hidden.extend(off_plan(cx, &snapshot));
        let (taken, made) =
            crate::face_tool::pointer(&snapshot, event, ray, selected, in_plan, &hidden)?;
        if let Some(made) = made {
            let made = match open_view_of(cx, &snapshot) {
                Some(view) => made.with("view", view.to_string()),
                None => made,
            };
            let result = self.intent(cx, &made);
            self.note_result(cx, result);
            // The window says where the plane can be seen when this view sees it edge-on.
            crate::plane_window::offer_views();
        }
        Some(taken)
    }

    /// A tool clicked into a section or elevation that has no work plane: the window asks for one.
    fn ask_for_plane(&mut self, cx: &InteractionContext<'_>, event: &PointerEvent) -> bool {
        // A session has a plane of its own.
        if event.kind != PointerKind::Click
            || self.side_point.is_none()
            || !self.line_active()
            || self.in_place.open
        {
            return false;
        }
        let unset = cx.document().ok().is_some_and(|d| {
            let snapshot = d.snapshot();
            open_view_of(cx, &snapshot)
                .is_some_and(|v| archbuilder_model::datum::of_view(&snapshot, v).is_none())
        });
        if unset {
            crate::plane_window::ask();
        }
        unset
    }

    /// The crossing of the grid of the shown plane near the pointer, while a tool runs. The
    /// snaps take it where no object is near.
    fn grid_crossing(&self, cx: &InteractionContext<'_>, event: &PointerEvent) -> Option<[f64; 2]> {
        let (at, ppu) = (event.model?, event.pixels_per_unit.filter(|p| *p > 0.0)?);
        // A session draws on a plane of its own.
        if !self.line_active() || self.in_place.open {
            return None;
        }
        let plane = shown_plane(cx)?;
        let (n, u, o) = (plane.normal, plane.u, plane.origin);
        let v = [
            n[1] * u[2] - n[2] * u[1],
            n[2] * u[0] - n[0] * u[2],
            n[0] * u[1] - n[1] * u[0],
        ];
        let d = [at.x - o[0], at.y - o[1], at.z - o[2]];
        let along = |a: [f64; 3]| d[0] * a[0] + d[1] * a[1] + d[2] * a[2];
        let (s, t) = (along(u), along(v));
        let (ds, dt) = (s.round() - s, t.round() - t);
        (ds.hypot(dt) * ppu < 10.0)
            .then(|| [at.x + u[0] * ds + v[0] * dt, at.y + u[1] * ds + v[1] * dt])
    }

    #[allow(clippy::too_many_lines, reason = "one branch per tool in use")]
    fn pointer_inner(&mut self, cx: &InteractionContext<'_>, event: &PointerEvent) -> bool {
        // The tools place on levels: a point on the plane of a section or elevation is for the
        // selection only (a point on an active work plane stays theirs).
        let side = cx
            .document()
            .ok()
            .and_then(|d| side_plane(cx.tab(), &d.snapshot()));
        self.side_point = event
            .model
            .filter(|m| side.is_some_and(|p| (m - p.origin).dot(&p.normal).abs() < 1.0e-6));
        if !self.in_place.open
            && let Some(taken) = self.side_annotate(cx, event)
        {
            return taken;
        }
        if self.ask_for_plane(cx, event) {
            return true;
        }
        self.crossing = self.grid_crossing(cx, event);
        let level_event = PointerEvent {
            model: event.model.filter(|_| self.side_point.is_none()),
            ..*event
        };
        let event = &level_event;
        if let Some(ppu) = event.pixels_per_unit.filter(|p| *p > 0.0) {
            self.ppu = ppu;
            self.image_height = ppu * visible_height(cx.camera());
        }
        // The view cube stands in the top right corner of the viewport: labels keep clear of it.
        self.near_cube = self.view_size.is_some_and(|[w, _]| {
            event.pixel[0] > w - CUBE_CLEARANCE && event.pixel[1] < CUBE_CLEARANCE
        });
        self.refresh_highlight(cx);
        self.update_view(cx, Some(event));
        if self.in_place.open {
            // A point on the plane of a section or elevation is as good for a ray.
            let model = event.model.or(self.side_point);
            return self.in_place_pointer(cx, &PointerEvent { model, ..*event });
        }
        if self.sketching.is_some() {
            return self.sketch_pointer(cx, event);
        }
        if self.modify.prompting() {
            return self.modify_pointer(cx, event);
        }
        if self.rooms.running() {
            return self.room_pointer(cx, event);
        }
        if self.stairs.running() {
            return self.stair_pointer(cx, event);
        }
        if self.datums.running() {
            return self.datum_pointer(cx, event);
        }
        if self.annotate.mode().is_some() {
            self.annotate.set_view(None);
            return self.annotate_pointer(cx, event);
        }
        if self.floors.running() {
            return self.floor_pointer(cx, event);
        }
        if self.inserts.running() {
            return self.insert_pointer(cx, event);
        }
        if let Some(taken) = self.match_pointer(cx, event) {
            return taken;
        }
        if let Some(taken) = self.attach_pointer(cx, event) {
            return taken;
        }
        if let Some(taken) = self.geometry_pointer(cx, event) {
            return taken;
        }
        let Some(chain) = self.tool.chain().cloned() else {
            if !self.tool.active()
                && let Some(taken) = self.annotate_drag_pointer(cx, event, self.habits.plan)
            {
                return taken;
            }
            // A live drag keeps the latest position for the next frame; anything else first
            // takes what is waiting.
            if !self.tool.active() && event.kind == PointerKind::Move && self.direct.dragging() {
                self.pending = Some(*event);
                UNJUDGED.set(true);
                self.pick_hover.clear();
                return true;
            }
            self.flush_drag(cx);
            // A box in progress holds nothing: picking at every move would read the whole
            // document for nothing.
            if !self.tool.active()
                && self.band.is_none()
                && !self.apart()
                && let Some(taken) = self.direct_pointer(cx, event)
            {
                return taken;
            }
            if !self.tool.active()
                && let Some(taken) = self.band_pointer(cx, event)
            {
                return taken;
            }
            return self.pick_idle(cx, event);
        };
        let unseen = self.unseen(cx);
        let mut scene = snap_scene(cx, chain.storey, &unseen, event);
        let centers = self.room_centers(cx, chain.storey);
        // The origin, the start of the chain and the ends of the walls attract.
        scene.ends.push([0.0, 0.0]);
        scene.ends.extend(chain.start.filter(|_| chain.run >= 1));
        // A path closes at its own start, and arcs and shapes meet their points; the last point
        // itself would only give a segment without a length.
        let own = self.tool.points();
        scene
            .ends
            .extend(own.split_last().map_or(&[][..], |(_, before)| before));
        let tracked = self.tracked(chain.start);
        // The segment starts at the last point; the pointer follows the directions from it only
        // while a prompt asks for a point.
        let from = self
            .tool
            .line()
            .base_point()
            .map(|p| [p.x, p.y])
            .or(chain.end)
            .filter(|_| self.tool.line().active().is_some());
        let hit = event.model.and_then(|m| {
            let input = self.snap_input(&scene, [m.x, m.y], event, from, &centers, &tracked);
            crate::snap::snap(&input)
        });
        let at = hit.as_ref().map(|h| h.point);
        // A pick takes the pointer as it is: a snapped point would lie on the line it picks.
        let (hit, at) = match event.model {
            Some(m) if self.tool.picking() => {
                let reach = crate::snap::APERTURE_PIXELS / self.ppu.max(1.0e-6);
                if let Ok(document) = cx.document() {
                    let snapshot = document.snapshot();
                    let except = self.unpickable(&snapshot, &unseen);
                    if self.tool.passed_over() != except.as_slice() {
                        let ran =
                            self.with_tool(cx, |tool, env, run| tool.pass_over(env, run, except));
                        if let Err(error) = ran {
                            self.notice_error(cx, &error);
                        }
                    }
                    self.tool.hover(&snapshot, [m.x, m.y], reach);
                }
                (None, Some([m.x, m.y]))
            }
            _ => (hit, at),
        };
        self.took_snap(cx, hit.as_ref());
        match event.kind {
            PointerKind::Move => {
                if at.is_some() {
                    self.cursor = at;
                }
                if let Some(at) = at {
                    self.tool.aim(at);
                }
                false
            }
            PointerKind::Click if event.button == Some(PointerButton::Primary) => {
                if let Some(at) = at {
                    self.cursor = Some(at);
                    let ran = self.with_tool(cx, |tool, env, run| tool.click(env, run, at));
                    if let Some(error) = ran.err().or_else(|| self.tool.take_error()) {
                        self.notice_error(cx, &error);
                        self.wake = WAKE_FRAMES;
                    }
                }
                true
            }
            _ => false,
        }
    }

    /// The pointer while the modify tool asks for points: it snaps like the wall tool, a click is
    /// the next point; the secondary button opens the context menu, whose first entry is Enter.
    fn modify_pointer(&mut self, cx: &InteractionContext<'_>, event: &PointerEvent) -> bool {
        let Some(snapshot) = cx.document().ok().map(arc_doc::Document::snapshot) else {
            return false;
        };
        let objects = self
            .modify
            .current()
            .map(|r| r.objects.clone())
            .unwrap_or_default();
        let fixed = self.modify.current().and_then(|r| r.storey).and_then(|s| {
            spatial::get(&snapshot, s).map(|o| (s, spatial::storey_elevation(&snapshot, &o)))
        });
        let Some((storey, z)) = fixed.or_else(|| storey_for(&snapshot, &objects)) else {
            return false;
        };
        self.plane = Some(z);
        let unseen = self.unseen(cx);
        let mut scene = snap_scene(cx, storey, &unseen, event);
        let centers = self.room_centers(cx, storey);
        scene.ends.push([0.0, 0.0]);
        let from = self.modify.line().base_point().map(|p| [p.x, p.y]);
        let tracked = self.tracked(from);
        let hit = event.model.and_then(|m| {
            let mut input = self.snap_input(&scene, [m.x, m.y], event, from, &centers, &tracked);
            // What moves is not a wall end.
            input.axis_end = false;
            crate::snap::snap(&input)
        });
        let at = hit.as_ref().map(|h| h.point);
        self.took_snap(cx, hit.as_ref());
        match event.kind {
            PointerKind::Move => {
                if let Some(at) = at {
                    self.cursor = Some(at);
                    self.modify.aim(at);
                    self.ghost = match self.split_ghost(cx, &snapshot, at, z) {
                        Some(mark) => mark,
                        None => self.make_ghost(&snapshot, &objects, at, z),
                    };
                }
                false
            }
            PointerKind::Click if event.button == Some(PointerButton::Primary) => {
                if let Some(at) = at {
                    self.cursor = Some(at);
                    let split = self
                        .modify
                        .current()
                        .is_some_and(|r| r.command == archbuilder_commands::edit::WALL_SPLIT);
                    let ran = self.with_modify(cx, |tool, env, run| tool.click(env, run, at));
                    if split {
                        select_halves(cx, &snapshot);
                    }
                    // The picked point, then why it was refused, right after it.
                    self.echo_point(cx, at);
                    if let Some(error) = ran.err().or_else(|| self.modify.take_error()) {
                        self.notice_error(cx, &error);
                        self.wake = WAKE_FRAMES;
                    }
                }
                true
            }
            _ => false,
        }
    }

    /// What a split would do at `at`, shown before the click: a mark across the wall with the
    /// two lengths, or in the warning color with why it cannot be cut there. `None` when no
    /// split runs.
    fn split_ghost(
        &mut self,
        cx: &InteractionContext<'_>,
        snapshot: &arc_doc::Snapshot,
        at: [f64; 2],
        z: f64,
    ) -> Option<Vec<ProductOverlay>> {
        use arc_command::prompt::PromptInput;
        let run = self
            .modify
            .current()
            .filter(|r| r.command == archbuilder_commands::edit::WALL_SPLIT)?;
        let (storey, radius) = (run.storey, run.radius?);
        // What was typed for this cut, read as the prompt reads it.
        let mut gap = run
            .keep
            .get("gap")
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(0.0);
        let (mut distance, mut asking_gap) = (None, false);
        for answer in self.modify.line().active().map_or(&[][..], |s| s.answers()) {
            match answer.input {
                PromptInput::Keyword(_) => asking_gap = true,
                PromptInput::Distance(d) if asking_gap => (gap, asking_gap) = (d, false),
                PromptInput::Distance(d) => distance = Some(d),
                _ => {}
            }
        }
        let Ok((_, wall, cut, plan)) =
            archbuilder_commands::edit::split_preview(snapshot, storey, at, radius, distance, gap)
        else {
            return Some(Vec::new());
        };
        let (p, t) = (wall.point_at(cut), wall.tangent_at(cut));
        let (low, high) = wall.extent();
        let across = |o: f64| Point3::new(p[0] - t[1] * o, p[1] + t[0] * o, z);
        let mark = ProductOverlay::Path {
            points: vec![
                across(low - wall.thickness / 2.0),
                across(high + wall.thickness / 2.0),
            ],
            dashed: false,
        };
        Some(match plan {
            Ok(plan) => {
                let unit = archbuilder_model::spatial::unit_settings(snapshot);
                let separator = cx.decimal_separator();
                let middles = [cut / 2.0, f64::midpoint(cut, wall.length())];
                std::iter::once(mark)
                    .chain(middles.iter().zip(plan.lengths).map(|(along, length)| {
                        let m = wall.point_at(*along);
                        ProductOverlay::Label {
                            at: Point3::new(m[0], m[1], z),
                            text: archbuilder_model::units::length_text(length, unit, separator),
                        }
                    }))
                    .collect()
            }
            Err(error) => {
                let text = self
                    .localizer(cx.language())
                    .map_or_else(|| error.code().to_owned(), |l| words(l, &error));
                let reason = ProductOverlay::Label {
                    at: Point3::new(at[0], at[1], z),
                    text: crate::direct::wrapped(&text),
                };
                [mark, reason]
                    .into_iter()
                    .map(|o| o.colored(arc_ui::OverlayColor::Warning))
                    .collect()
            }
        })
    }

    /// Says the point a click picked, in the project's unit, in the history.
    fn echo_point(&mut self, cx: &InteractionContext<'_>, at: [f64; 2]) {
        let Some(unit) = cx
            .document()
            .ok()
            .map(|d| archbuilder_model::spatial::unit_settings(&d.snapshot()))
        else {
            return;
        };
        let separator = cx.decimal_separator();
        let text = |v: f64| archbuilder_model::units::length_text(v, unit, separator);
        let (x, y) = (text(at[0]), text(at[1]));
        if let Some(l) = self.localizer(cx.language()) {
            let line = l
                .format(PICKED_POINT.message_id, &[("x", x.into()), ("y", y.into())])
                .text;
            self.push_notice(line);
        }
    }

    /// The outlines an offset would make toward the pointer at `at`, at the typed distance once
    /// there is one; `None` when no offset runs.
    fn offset_ghost(
        &self,
        snapshot: &arc_doc::Snapshot,
        objects: &[ObjectId],
        at: [f64; 2],
        z: f64,
    ) -> Option<Vec<ProductOverlay>> {
        let at3 = |p: [f64; 2]| Point3::new(p[0], p[1], z);
        // An offset shows the walls and floor outlines it would make toward the pointer, at the
        // typed distance once there is one.
        if self
            .modify
            .current()
            .is_some_and(|r| r.command == archbuilder_commands::edit::MODIFY_OFFSET && !r.gathering)
        {
            let typed = self.modify.line().active().and_then(|s| {
                s.answers().iter().find_map(|a| match a.input {
                    arc_command::prompt::PromptInput::Distance(d) => Some(d),
                    _ => None,
                })
            });
            Some(
                archbuilder_commands::edit::offset_outlines(snapshot, objects, at, typed)
                    .iter()
                    .map(|poly| ProductOverlay::Path {
                        points: poly.iter().chain(poly.first()).map(|p| at3(*p)).collect(),
                        dashed: true,
                    })
                    .collect(),
            )
        } else {
            None
        }
    }

    /// The outline of the objects as the command would leave them with the pointer at `at`, and
    /// the line from the base point.
    fn make_ghost(
        &self,
        snapshot: &arc_doc::Snapshot,
        objects: &[ObjectId],
        at: [f64; 2],
        z: f64,
    ) -> Vec<ProductOverlay> {
        use archbuilder_model::transform::Xform;
        let at3 = |p: [f64; 2]| Point3::new(p[0], p[1], z);
        if let Some(ghost) = self.offset_ghost(snapshot, objects, at, z) {
            return ghost;
        }
        let (Some(run), Some(base)) = (self.modify.current(), self.modify.line().base_point())
        else {
            return Vec::new();
        };
        let base = [base.x, base.y];
        let key = self
            .modify
            .line()
            .active()
            .and_then(|s| s.prompt())
            .map(|p| p.key.clone())
            .unwrap_or_default();
        let xf = if run.command == archbuilder_commands::modify::MODIFY_ROTATE {
            ["angle", "reference", "new"]
                .iter()
                .any(|k| key.starts_with(k))
                .then(|| Xform::Rotate {
                    base,
                    angle: (at[1] - base[1]).atan2(at[0] - base[0]),
                })
        } else if run.command == archbuilder_commands::modify::MODIFY_MIRROR {
            key.starts_with("second")
                .then(|| Xform::mirror(base, at))
                .flatten()
        } else {
            key.starts_with("second")
                .then(|| Xform::Translate([at[0] - base[0], at[1] - base[1]]))
        };
        let mut out = vec![ProductOverlay::Line {
            from: at3(base),
            to: at3(at),
        }];
        let Some(xf) = xf else {
            return out;
        };
        let path = |points: &[[f64; 2]]| ProductOverlay::Path {
            points: points
                .iter()
                .chain(points.first())
                .map(|p| at3(xf.point(*p)))
                .collect(),
            dashed: true,
        };
        // Walls as they would stand, the neighbors that stretch to keep their joins included.
        let copying = matches!(
            run.command,
            archbuilder_commands::modify::MODIFY_COPY
                | archbuilder_commands::modify::CLIPBOARD_PASTE
        );
        if let Some(content) = &run.content {
            for poly in archbuilder_commands::clip::outlines(content) {
                out.push(path(&poly));
            }
            return out;
        }
        // The plan of a large selection stops short and is slow: its walls get plain outlines.
        let plain = copying || objects.len() > crate::direct::PLAN_WALLS;
        if !plain {
            for wall in archbuilder_commands::modify::preview(snapshot, objects, &xf) {
                out.push(ProductOverlay::Path {
                    points: {
                        let outline = wall.plain_outline();
                        outline
                            .iter()
                            .chain(outline.first())
                            .map(|p| at3(*p))
                            .collect()
                    },
                    dashed: true,
                });
            }
        }
        for id in objects.iter().take(2000) {
            let Some(object) = spatial::get(snapshot, *id) else {
                continue;
            };
            if let Some(wall) = archbuilder_model::wall::Wall::from_values(&object.values) {
                if plain {
                    out.push(path(&wall.plain_outline()));
                }
            } else if let Some(boundary) =
                archbuilder_model::floor::Floor::from_values(&object.values)
                    .and_then(|f| f.boundary_in(snapshot))
            {
                out.extend(boundary.loops.iter().map(|l| path(l)));
            }
        }
        out
    }
}

impl WallInteraction {
    /// Whether a tool that asks for points is running: direct manipulation leaves the pointer to it.
    fn tool_running(&self) -> bool {
        self.tool.active()
            || self.inserts.running()
            || self.floors.running()
            || self.rooms.running()
            || self.stairs.running()
            || self.datums.running()
            || self.annotate.mode().is_some()
            || self.modify.running()
            || self.sketching.is_some()
            || self.in_place.open
    }

    /// The camera as direct manipulation reads it.
    fn direct_frame(cx: &InteractionContext<'_>, ppu: f64) -> crate::direct::Frame {
        let c = cx.camera();
        let v = |p: Vector3| [p.x, p.y, p.z];
        let eye = c.eye();
        let perspective = matches!(c.projection(), arc_geom::Projection::Perspective { .. });
        crate::direct::Frame {
            ppu,
            right: v(c.right()),
            up: v(c.up()),
            forward: v(c.forward()),
            eye: perspective.then_some([eye.x, eye.y, eye.z]),
            target_depth: (c.target() - eye).norm(),
            top: c.forward().z < -0.98,
        }
    }

    /// Recomputes the handles, dimensions and drag preview.
    fn refresh_direct(&mut self, cx: &InteractionContext<'_>) {
        self.direct_overlays.clear();
        self.direct_icon = None;
        // A command may have changed the selection: what was chosen belongs to the one before.
        self.direct.note_selection(cx.selection());
        // The camera may have changed without the pointer: the handles keep their size on screen.
        let visible = visible_height(cx.camera());
        // Before the first pointer event the panel's height stands for the image's.
        let height = if self.image_height > 0.0 {
            self.image_height
        } else {
            WINDOW.get().2[1]
        };
        if height > 0.0 && visible > 0.0 {
            self.ppu = height / visible;
        }
        if self.tool_running() || cx.read_only() || self.apart() {
            self.direct.cancel();
            return;
        }
        let (Ok(document), true) = (cx.document(), self.ppu > 0.0) else {
            return;
        };
        let snapshot = document.snapshot();
        let unit = archbuilder_model::spatial::unit_settings(&snapshot);
        let frame = Self::direct_frame(cx, self.ppu);
        // A dimension is kept in the plan view shown; a model view keeps none.
        let plan = crate::plan_state::current_in(cx.tab(), &snapshot)
            .filter(|_| crate::plan_state::model_in(cx.tab(), &snapshot).is_none());
        let unseen = self.unseen(cx);
        let side = side_plane(cx.tab(), &snapshot).is_some();
        self.direct.set_references(plan, side, &unseen);
        self.direct.refresh_input(
            &snapshot,
            cx.selection(),
            &frame,
            unit,
            cx.decimal_separator(),
        );
        if let Some(command) = self.direct.unjudged_input(snapshot.revision()) {
            let refused = self.refusal(cx, command);
            self.direct.judge_input(refused);
        }
        self.direct_overlays = self.direct.overlays(
            &snapshot,
            cx.selection(),
            &frame,
            unit,
            cx.decimal_separator(),
        );
        self.drag_name(cx);
        self.gesture_labels(cx);
        self.direct_icon = self.direct.icon(cx.selection());
    }

    /// "Corner → On Wall 3": the part a move grabbed and what it snapped to. What the snap's
    /// marker already says on its own gets no second label.
    fn drag_name(&mut self, cx: &InteractionContext<'_>) {
        let said = self
            .direct
            .snapped()
            .map(|(grab, kind, at)| (grab, Some(kind), at))
            .or_else(|| {
                self.direct
                    .held_part()
                    .map(|(grab, at)| (Some(grab), None, at))
            });
        let Some((grab, kind, at)) = said else {
            return;
        };
        let target = kind
            .filter(|kind| grab.is_some() || !kind.said_by_marker())
            .and_then(|kind| self.snap_text(cx, kind, [at.x, at.y], Some(at.z)));
        let text = match self.localizer(cx.language()) {
            Some(l) => {
                let part = grab.map(|grab| l.format(grab.name().message_id, &[]).text);
                match (part, target) {
                    (Some(part), Some(target)) => Some(
                        l.format(
                            SNAP_PAIR.message_id,
                            &[("part", part.into()), ("target", target.into())],
                        )
                        .text,
                    ),
                    (part, target) => part.or(target),
                }
            }
            None => target,
        };
        if let Some(text) = text {
            self.direct_overlays
                .push(ProductOverlay::Label { at, text });
        }
    }

    /// Previews the move of a live drag that waits for its frame.
    /// The verdict of the drag in progress as soon as it is known: what the plan already refuses,
    /// else a dry run while that is quick enough for every frame.
    fn judge_now(&mut self, cx: &InteractionContext<'_>) {
        if let Some(error) = self.direct.plan_error() {
            let reason = self
                .localizer(cx.language())
                .map_or_else(|| error.code().to_owned(), |l| words(l, &error));
            self.direct.judge(Some(reason));
        } else if self.dry_run_cost < QUICK {
            self.judge_drag(cx);
        }
    }

    fn flush_drag(&mut self, cx: &InteractionContext<'_>) {
        if let Some(event) = self.pending.take().filter(|_| self.direct.dragging()) {
            self.direct_pointer(cx, &event);
        }
    }

    /// When the pointer rests: the whole preview, and the verdict of the command.
    fn judge_at_rest(&mut self, cx: &InteractionContext<'_>) {
        let Some(since) = self.unjudged.filter(|_| self.direct.dragging()) else {
            return;
        };
        if since.elapsed() < JUDGE_REST {
            return;
        }
        self.direct.at_rest(true);
        self.redo_drag(cx);
        self.direct.at_rest(false);
        self.judge_drag(cx);
        self.unjudged = None;
    }

    /// Asks the command of the drag in progress whether it would run: what it refuses is drawn
    /// as refused, with its reason. A dry run reads the whole document.
    fn judge_drag(&mut self, cx: &InteractionContext<'_>) {
        let Some(command) = self.direct.command() else {
            return;
        };
        let started = std::time::Instant::now();
        let reason = self.refusal(cx, command);
        self.dry_run_cost = started.elapsed();
        self.direct.judge(reason);
    }

    /// Why `command` would not run now, in the interface language.
    fn refusal(
        &mut self,
        cx: &InteractionContext<'_>,
        command: crate::direct::Command,
    ) -> Option<String> {
        let (Some(registry), Ok(document)) = (self.registry.as_ref(), cx.document()) else {
            return None;
        };
        let mut invocation = Invocation::new(command.name, command.params);
        invocation.selection = cx.selection().to_vec();
        invocation.seed = self.seed;
        let refused = Invoker::new(registry)
            .dry_run(document, &Self::session(cx), invocation)
            .err();
        refused.map(|error| {
            self.localizer(cx.language())
                .map_or_else(|| error.code().to_owned(), |l| words(l, &error))
        })
    }

    /// Follows the document for undo and redo and draws what the last step changed.
    fn show_outcome(&mut self, cx: &InteractionContext<'_>) {
        let Ok(document) = cx.document() else {
            return;
        };
        let busy = self.tool_running() || self.direct.active() || self.band.is_some();
        let habits = &self.habits;
        let filter = habits.plan.map(crate::plan_state::filter);
        let storey = habits
            .plan
            .and_then(|v| crate::plan_state::storey_of(&document.snapshot(), v))
            .map(|(s, _)| s);
        // What another storey, a temporary hide or the view leaves out is not pointed to.
        let shown = |snapshot: &arc_doc::Snapshot, id: ObjectId| {
            habits.vis.shows(snapshot, id)
                && !archbuilder_model::design_option::hidden_elements(snapshot).contains(&id)
                && match &filter {
                    Some(filter) => filter.shows(id),
                    None => {
                        !habits.lists.hidden.contains(&id)
                            && habits
                                .lists
                                .isolated
                                .as_ref()
                                .is_none_or(|l| l.contains(&id))
                    }
                }
                && storey.is_none_or(|s| storey_above(snapshot, id).is_none_or(|of| of == s))
        };
        // With a selection Escape arrives as a command ([`Interaction::handles`]).
        if ESCAPED.take() && cx.selection().is_empty() {
            self.outcomes.dismiss();
        }
        let step = self.outcomes.follow(cx.tab(), document, &shown);
        // No offer while a tool or a gesture runs, nor where the view lacks one of the two.
        let snapshot = document.snapshot();
        let offered = !busy
            && self
                .outcomes
                .pair()
                .is_some_and(|pair| pair.into_iter().all(|id| shown(&snapshot, id)));
        if let Some((redone, step)) = step {
            // What the canvas said of the step, else the command's name.
            let mut what = self.outcomes.words(step.last).map(str::to_owned);
            let Some(l) = self.localizer(cx.language()) else {
                return;
            };
            if what.is_none() && crate::assist::applied_step(step.last) {
                what = Some(l.format(PROPOSAL.message_id, &[]).text);
            }
            if what.is_none() {
                what = serde_json::from_str::<serde_json::Value>(&step.label)
                    .ok()
                    .and_then(|v| Some(l.format(v.get("message_id")?.as_str()?, &[]).text));
            }
            if let Some(what) = what {
                let message = if redone { &REDONE } else { &UNDONE };
                let text = l.format(message.message_id, &[("what", what.into())]).text;
                self.push_notice(text);
            }
        }
        let target = cx.camera().target();
        let frame = Self::direct_frame(cx, self.ppu);
        let Some(l) = self.localizer(cx.language()) else {
            return;
        };
        let words =
            offered.then(|| [OFFER_JOIN, OFFER_LEAVE].map(|m| l.format(m.message_id, &[]).text));
        let (overlays, next) = self.outcomes.overlays(
            &frame,
            [target.x, target.y, target.z],
            WINDOW.get().2,
            words,
        );
        self.outcome_overlays = overlays;
        NEXT_OUTCOME.set(next);
        self.mark_open_corners(cx, &frame, [target.x, target.y, target.z]);
    }

    /// Adds the open corners of the plan shown to the overlays, while nothing else is going on.
    fn mark_open_corners(
        &mut self,
        cx: &InteractionContext<'_>,
        frame: &crate::direct::Frame,
        target: [f64; 3],
    ) {
        let free = !self.tool_running() && !self.direct.active() && self.band.is_none();
        let shown = self.habits.plan.filter(|_| free).and_then(|view| {
            let snapshot = cx.document().ok()?.snapshot();
            let (storey, _) = crate::plan_state::storey_of(&snapshot, view)?;
            Some((snapshot, storey))
        });
        let (unit, separator) = self.label_units;
        // The walls the view shows are asked for only when there is a corner to show.
        if !shown.is_some_and(|(snapshot, storey)| self.corners.find(cx.tab(), &snapshot, storey)) {
            self.corners.clear();
            return;
        }
        let unseen = self.unseen(cx);
        let size = WINDOW.get().2;
        let pointer = self
            .habits
            .pointer
            .map(|p| [p.pixel[0] - size[0] / 2.0, size[1] / 2.0 - p.pixel[1]]);
        let look = corners::Look {
            frame,
            target,
            unseen: &unseen,
            selection: cx.selection(),
            pointer,
        };
        // Out of the way while the localizer borrows the whole interaction.
        let mut corners = std::mem::take(&mut self.corners);
        let marks = match self.localizer(cx.language()) {
            Some(l) => corners.overlays(&look, |gap| {
                let distance = archbuilder_model::units::length_text(gap, unit, separator);
                l.format(CORNER_OPEN.message_id, &[("distance", distance.into())])
                    .text
            }),
            None => Vec::new(),
        };
        self.corners = corners;
        self.outcome_overlays.extend(marks);
    }

    /// Says what a gesture on the canvas did, with what followed, and keeps it for undo and redo.
    fn say_gesture(
        &mut self,
        cx: &InteractionContext<'_>,
        command: &str,
        params: &serde_json::Value,
        before: &arc_doc::Snapshot,
        txn: Option<arc_base::TransactionId>,
    ) {
        let (Some(txn), Ok(document)) = (txn, cx.document()) else {
            return;
        };
        let after = document.snapshot();
        let id = |v: &serde_json::Value| v.as_str()?.parse::<ObjectId>().ok();
        let ids = |v: &serde_json::Value| {
            v.as_array()
                .map_or_else(Vec::new, |a| a.iter().filter_map(id).collect::<Vec<_>>())
        };
        let held = match command {
            MODIFY_MOVE => ids(&params["objects"]),
            archbuilder_commands::wall::WALL_MOVE_END => id(&params["wall"])
                .into_iter()
                .chain(ids(&params["with"]))
                .collect(),
            _ => return,
        };
        let wall = |snapshot: &arc_doc::Snapshot, id: ObjectId| {
            let object = spatial::get(snapshot, id)?;
            Some((
                archbuilder_model::wall::Wall::from_values(&object.values)?,
                object,
            ))
        };
        let changed = arc_doc::undo::differences(before, &after);
        let followers = changed
            .iter()
            .filter(|id| !held.contains(id) && wall(&after, **id).is_some())
            .count();
        // The rooms whose space a wall took from under their point; one the user moved is theirs.
        let (mut seated, left) = archbuilder_model::room::seating(before, &after, &changed);
        seated.retain(|id| !held.contains(id));
        let numbers = |ids: &[ObjectId]| {
            let number = |id: &ObjectId| {
                let object = spatial::get(&after, *id)?;
                archbuilder_model::room::Room::from_values(&object.values)
                    .map(|r| r.number.unwrap_or(r.name))
            };
            ids.iter().filter_map(number).collect::<Vec<_>>().join(", ")
        };
        let rooms = [(ROOM_SEATED, numbers(&seated)), (ROOM_LEFT, numbers(&left))];
        let one = held.first().copied().filter(|_| held.len() == 1);
        // The first field of an element is its name.
        let name = one.and_then(|id| {
            let object = spatial::get(&after, id)?;
            archbuilder_model::types::text(&object.values, 0)
                .filter(|n| !n.is_empty())
                .map(str::to_owned)
        });
        let unit = archbuilder_model::spatial::unit_settings(&after);
        let separator = cx.decimal_separator();
        let Some(l) = self.localizer(cx.language()) else {
            return;
        };
        let count = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
        let name = name.unwrap_or_else(|| {
            l.format(ELEMENTS.message_id, &[("count", count(held.len()).into())])
                .text
        });
        let mut text = if command == MODIFY_MOVE {
            let by = |k: usize| params["displacement"][k].as_f64().unwrap_or(0.0);
            let mut distance = by(0).hypot(by(1));
            // A wall held to its neighbors moves along its normal only.
            if followers > 0
                && let Some(id) = one
                && let (Some((a, _)), Some((b, _))) = (wall(before, id), wall(&after, id))
            {
                let along = [a.end[0] - a.start[0], a.end[1] - a.start[1]];
                let moved = [b.start[0] - a.start[0], b.start[1] - a.start[1]];
                let length = along[0].hypot(along[1]).max(1.0e-9);
                distance = (along[0] * moved[1] - along[1] * moved[0]).abs() / length;
            }
            let distance = archbuilder_model::units::length_text(distance, unit, separator);
            l.format(
                MOVED.message_id,
                &[("name", name.into()), ("distance", distance.into())],
            )
            .text
        } else {
            l.format(END_MOVED.message_id, &[("name", name.into())])
                .text
        };
        if followers > 0 {
            let follow = l.format(FOLLOW.message_id, &[("count", count(followers).into())]);
            text = format!("{text} · {}", follow.text);
        }
        for (message, names) in rooms {
            if !names.is_empty() {
                let said = l.format(message.message_id, &[("name", names.into())]);
                text = format!("{text} · {}", said.text);
            }
        }
        self.outcomes.note(txn, text.clone());
        self.push_notice(text);
        // The line above says it: the shell adds no other.
        self.just_reported = true;
    }

    /// Runs the commands of a finished gesture, each one undo step, and says what they report.
    fn run_direct(&mut self, cx: &InteractionContext<'_>, done: crate::direct::Done) {
        for command in done.commands {
            let before = cx.document().ok().map(arc_doc::Document::snapshot);
            let mut invocation = Invocation::new(command.name, command.params.clone());
            invocation.seed = self.next_seed();
            match cx.invoke(invocation) {
                Ok(outcome) => {
                    if let Some(before) = &before {
                        let (name, params) = (command.name, &command.params);
                        self.say_gesture(cx, name, params, before, outcome.txn_id);
                    }
                    self.after_modify(cx, command.name, &outcome.value);
                }
                Err(error) => self.notice_error(cx, &error),
            }
        }
    }

    /// Steps to another snap candidate under the pointer and shows it, for the drag or the tool.
    fn next_snap(&mut self, cx: &InteractionContext<'_>, intent: &Intent) {
        let last = if self.direct.dragging() {
            self.dragged
        } else {
            self.habits.pointer
        };
        let Some(last) = last else {
            return;
        };
        let step = if intent
            .params
            .get("step")
            .and_then(serde_json::Value::as_i64)
            == Some(-1)
        {
            -1
        } else {
            1
        };
        self.snap_skip += step;
        self.skip_at = last.pixel;
        let event = PointerEvent {
            kind: PointerKind::Move,
            ..last
        };
        self.pointer_inner(cx, &event);
        // A drag keeps the move for the next frame: the candidate is wanted now.
        self.flush_drag(cx);
    }

    /// Takes the last move of the live drag again, after its attachment changed.
    fn redo_drag(&mut self, cx: &InteractionContext<'_>) {
        self.flush_drag(cx);
        if let Some(last) = self.dragged {
            self.direct_pointer(cx, &last);
        }
    }

    /// The chip and the arc's values of a wall gesture, as labels.
    fn gesture_labels(&mut self, cx: &InteractionContext<'_>) {
        let (chip, arc) = (self.direct.chip(), self.direct.arc_readout());
        if chip.is_none() && arc.is_none() {
            return;
        }
        let Ok(document) = cx.document() else {
            return;
        };
        let unit = archbuilder_model::spatial::unit_settings(&document.snapshot());
        let separator = cx.decimal_separator();
        let Some(l) = self.localizer(cx.language()) else {
            return;
        };
        let mut labels = Vec::new();
        if let Some(chip) = chip {
            let action = match (chip.end_drag, chip.toggled) {
                (true, false) => CHIP_TAKE_CORNER,
                (true, true) => CHIP_LEAVE_CORNER,
                (false, false) => CHIP_LEAVE_NEIGHBORS,
                (false, true) => CHIP_TAKE_NEIGHBORS,
            };
            let action = l.format(action.message_id, &[]).text;
            let count = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
            let mut text = l
                .format(
                    CHIP.message_id,
                    &[
                        ("follows", count(chip.follows).into()),
                        ("opens", count(chip.opens).into()),
                        ("action", action.into()),
                    ],
                )
                .text;
            if chip.pinned {
                text.push_str(" · ");
                text.push_str(&l.format(CHIP_PINNED.message_id, &[]).text);
            }
            labels.push(ProductOverlay::Label { at: chip.at, text });
        }
        if let Some(([radius, sweep, length], at)) = arc {
            let length_of = |v| archbuilder_model::units::length_text(v, unit, separator);
            let text = l
                .format(
                    ARC_READOUT.message_id,
                    &[
                        ("radius", length_of(radius).into()),
                        ("angle", unit.angle_text(sweep, separator).into()),
                        ("length", length_of(length).into()),
                    ],
                )
                .text;
            labels.push(ProductOverlay::Label { at, text });
        }
        self.direct_overlays.extend(labels);
    }

    /// Moves the selection by [`NUDGE_STEP`] per step of the intent, along the screen's axes.
    /// Nudges in a row stay one undo step: the last one is undone and made again, longer.
    fn nudge(&mut self, cx: &InteractionContext<'_>, intent: &Intent) -> Result<()> {
        if cx.read_only() || self.tool_running() || self.direct.active() {
            return Ok(());
        }
        let steps = |key| {
            intent
                .params
                .get(key)
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(0.0)
        };
        // The nearest plan axis of a screen direction; up in a side view has none.
        let axis = |v: Vector3| {
            if v.x.hypot(v.y) < 0.5 {
                [0.0, 0.0]
            } else if v.x.abs() >= v.y.abs() {
                [v.x.signum(), 0.0]
            } else {
                [0.0, v.y.signum()]
            }
        };
        let (right, up) = (axis(cx.camera().right()), axis(cx.camera().up()));
        let mut delta = [0, 1].map(|k| (right[k] * steps("x") + up[k] * steps("y")) * NUDGE_STEP);
        if delta == [0.0, 0.0] {
            return Ok(());
        }
        let document = cx.document()?;
        let top = || document.undo_step_list(1).first().map(|s| s.last);
        let selection = cx.selection().to_vec();
        let movers = crate::direct::movers(&document.snapshot(), &selection);
        if movers.is_empty() {
            return Ok(());
        }
        let before = self
            .nudged
            .take()
            .filter(|n| Some(n.txn) == top() && n.selection == selection);
        if let Some(n) = &before {
            delta = [delta[0] + n.total[0], delta[1] + n.total[1]];
            document.undo().wait()?;
            // Back where the run began: nothing is left to move.
            if delta.iter().all(|v| v.abs() < NUDGE_STEP / 2.0) {
                return Ok(());
            }
        }
        let ids: Vec<String> = movers.iter().map(ToString::to_string).collect();
        let params = serde_json::json!({"displacement": delta, "objects": ids});
        let unmoved = document.snapshot();
        let mut invocation = Invocation::new(MODIFY_MOVE, params.clone());
        invocation.seed = self.next_seed();
        match cx.invoke(invocation) {
            Ok(outcome) => {
                self.say_gesture(cx, MODIFY_MOVE, &params, &unmoved, outcome.txn_id);
                self.nudged = outcome.txn_id.map(|txn| Nudged {
                    txn,
                    selection,
                    total: delta,
                });
                self.after_modify(cx, MODIFY_MOVE, &outcome.value);
            }
            Err(error) => {
                if before.is_some() {
                    document.redo().wait()?;
                    self.nudged = before.zip(top()).map(|(n, txn)| Nudged { txn, ..n });
                }
                self.notice_error(cx, &error);
            }
        }
        Ok(())
    }

    /// Whether a drag of the selection or a selection box is under way.
    pub(super) fn gesture_live(&self) -> bool {
        self.direct.dragging() || self.band.is_some() || self.annotate_drag.is_some()
    }

    /// Ends a drag of a dimension or a note without moving it.
    fn cancel_annotate_drag(&mut self) {
        self.annotate_drag = None;
        self.annotate_end = None;
        self.annotate_hover.clear();
    }

    /// What changes a drag while the pointer rests: a modifier pressed or let go, and the view
    /// that pans while the pointer is at its edge.
    fn follow_drag(&mut self, cx: &InteractionContext<'_>) {
        let (_, held, size, focused) = WINDOW.get();
        let snapshot = cx.document().ok().map(arc_doc::Document::snapshot);
        let shown = (self.habits.plan, self.habits.model);
        let other_view = std::mem::replace(&mut self.shown, shown) != shown;
        let gone = snapshot
            .as_ref()
            .is_some_and(|s| self.direct.dragging() && self.direct.held_gone(s));
        // The release goes to another window, or would be read in another view: nothing is
        // committed by it.
        if (!focused || other_view || gone) && self.gesture_live() {
            self.direct.cancel();
            self.band = None;
            self.cancel_annotate_drag();
            self.refresh_direct(cx);
            if gone && let Some(l) = self.localizer(cx.language()) {
                let text = l.format(DRAG_GONE.message_id, &[]).text;
                self.push_notice(text);
            }
        }
        let revision = snapshot.as_ref().map(arc_doc::Snapshot::revision);
        let edited = std::mem::replace(&mut self.followed, revision) != revision;
        self.flush_drag(cx);
        let Some(last) = self.dragged.filter(|_| self.direct.dragging()) else {
            return;
        };
        let mut event = PointerEvent {
            modifiers: held,
            ..last
        };
        let mut changed = last.modifiers != held || edited;
        let pan = edge_pan(last.pixel, size);
        // shortcut: a fixed step per frame; time it if the pan's speed matters.
        if pan != [0.0; 2]
            && let Some((model, view)) = last.model.and_then(|m| self.panned(cx, m, pan))
        {
            event.model = Some(model);
            self.habits.view = Some(view);
            changed = true;
        }
        if changed {
            self.direct_pointer(cx, &event);
        } else {
            self.judge_at_rest(cx);
        }
    }

    /// The view moved by `pan` points, and where the point `model` under the pointer goes with it.
    fn panned(
        &self,
        cx: &InteractionContext<'_>,
        model: Point3,
        pan: [f64; 2],
    ) -> Option<(Point3, ViewRequest)> {
        let camera = cx.camera();
        let (right, up, forward) = (camera.right(), camera.up(), camera.forward());
        // Looking down at an angle, the pan keeps to the ground, so the point under the pointer
        // moves exactly with the view.
        let up = if forward.z.abs() > 0.02 && forward.z > -0.98 {
            Vector3::new(up.x, up.y, 0.0).try_normalize(f64::EPSILON)?
        } else {
            up
        };
        let ppu = self.ppu.max(1.0e-6);
        let delta = right * (pan[0] / ppu) + up * (pan[1] / ppu);
        let locked = self.habits.plan.is_some()
            || self.habits.model.is_some_and(|view| {
                cx.document()
                    .is_ok_and(|d| archbuilder_model::drawing::is_drawable(&d.snapshot(), view))
            });
        let view = if locked {
            // A drawing stays flat: a camera request would let it turn.
            let height = visible_height(camera);
            let target = camera.target() + delta;
            ViewRequest::Facing {
                center: [target.x, target.y, target.z],
                forward: [forward.x, forward.y, forward.z],
                up: [camera.up().x, camera.up().y, camera.up().z],
                // The height alone sets the zoom: a width from a rounded view size would
                // grow it a little with every step.
                size: [0.0, height / arc_app::shell::FACING_MARGIN],
            }
        } else {
            ViewRequest::Camera(
                arc_geom::view::ViewFrame::new(
                    camera.eye() + delta,
                    camera.target() + delta,
                    camera.up(),
                    camera.projection(),
                    camera.near(),
                    camera.far(),
                )
                .ok()?,
            )
        };
        Some((model + delta, view))
    }

    /// Direct manipulation of the selection with the pointer; `None` when it leaves the event to
    /// the viewport and the picking.
    #[allow(clippy::too_many_lines, reason = "one arm per kind of pointer event")]
    fn direct_pointer(
        &mut self,
        cx: &InteractionContext<'_>,
        event: &PointerEvent,
    ) -> Option<bool> {
        let document = cx.document().ok()?;
        if cx.read_only() {
            return None;
        }
        let snapshot = document.snapshot();
        if let Some(ppu) = event.pixels_per_unit.filter(|p| *p > 0.0) {
            self.ppu = ppu;
            self.image_height = ppu * visible_height(cx.camera());
        }
        // A section or elevation: the pointer is on the plane of the view, and a drag moves
        // along it.
        let side = self.side_point.filter(|_| event.model.is_none());
        let model = event.model.or(side);
        // In a drawing the drawing says what is under the pointer, as for a click or a hover.
        let candidates = if let Some(at) = side {
            let view = self.habits.model?;
            Some(self.drawn_at(cx, view, at).unwrap_or_default())
        } else {
            self.habits.plan.zip(event.model).map(|(view, m)| {
                plan_candidates(
                    &snapshot,
                    view,
                    [m.x, m.y],
                    PICK_PIXELS / self.ppu.max(1.0e-6),
                    cx.selection(),
                )
            })
        };
        // Only a press and a drag snap.
        let unseen = if self.direct.dragging() || event.kind != PointerKind::Move {
            self.unseen(cx)
        } else {
            Vec::new()
        };
        // Copies, so that the input does not borrow the controller it changes.
        let datums = self.datum_snap.clone();
        let rested = self.rested.points().to_vec();
        let input = crate::direct::Input {
            snapshot: &snapshot,
            selection: cx.selection(),
            frame: Self::direct_frame(cx, self.ppu.max(1.0e-6)),
            ray: event.model.and_then(|m| view_ray(cx, m)),
            pixel: event.pixel,
            at: model.map(|m| [m.x, m.y]),
            shift: event.modifiers.shift,
            ctrl: event.modifiers.ctrl,
            // Plan snap points lie off the plane of a section.
            free: event.modifiers.alt || !self.habits.snap_on || side.is_some(),
            session: crate::snap::Session {
                datums: &datums.0,
                datum_points: &datums.1,
                rested: &rested,
                grid: self.habits.grid,
                held: self.held_snap,
                skip: self.snap_skip,
                unseen: &unseen,
            },
            side: side.map(|m| m.z),
            unit: archbuilder_model::spatial::unit_settings(&snapshot),
            separator: cx.decimal_separator(),
            plan: candidates.as_deref(),
        };
        let primary = event.button == Some(PointerButton::Primary);
        let taken = match event.kind {
            PointerKind::Move => {
                let taken = self.direct.moved(&input);
                if self.direct.dragging() {
                    let hit = self.direct.snapped();
                    self.remember_snap(hit.map(|(_, kind, at)| (kind, [at.x, at.y])));
                    self.dragged = Some(*event);
                    self.unjudged = Some(std::time::Instant::now());
                    self.judge_now(cx);
                }
                if taken {
                    self.pick_hover.clear();
                }
                taken.then_some(true)
            }
            PointerKind::Press if primary => self.direct.press(&input).then_some(true),
            // A right click during a gesture cancels it and opens no menu.
            PointerKind::Press
                if event.button == Some(PointerButton::Secondary) && self.direct.cancel() =>
            {
                self.no_menu = true;
                Some(true)
            }
            PointerKind::Release if primary => {
                self.dragged = None;
                // A refused preview runs nothing: its reason stays in the history.
                if let Some(reason) = self.direct.refused() {
                    self.push_notice(reason);
                }
                if let Some(done) = self.direct.release(&input) {
                    self.run_direct(cx, done);
                }
                if self.direct.take_click() {
                    let click = PointerEvent {
                        kind: PointerKind::Click,
                        ..*event
                    };
                    if self.direct_pointer(cx, &click).is_none()
                        && (side.is_none() || self.band_pointer(cx, &click).is_none())
                    {
                        self.pick_idle(cx, &click);
                    }
                }
                None
            }
            PointerKind::Click if primary && side.is_none() => {
                if self.direct.take_swallow() {
                    Some(true)
                } else if !input.frame.top
                    && let Some((id, _)) =
                        event.model.and_then(|m| self.first_seen(cx, &snapshot, m))
                {
                    // The press was the engine's, so the viewport did not see it: select here,
                    // what is seen at the pointer and not what a roof or a slab hides.
                    let mode = self.pick_mode(event);
                    let mut intent = Intent::new(archbuilder_commands::structure::OBJECT_SELECT);
                    intent.params = serde_json::json!({
                        "objects": [id.to_string()], "mode": mode, "gesture": "click"
                    })
                    .as_object()
                    .cloned()
                    .unwrap_or_default();
                    cx.ask(intent);
                    Some(true)
                } else {
                    None
                }
            }
            _ => None,
        };
        self.refresh_direct(cx);
        taken
    }

    /// Whether a tool that asks for something runs and `text` is the word of a drawing tool: when
    /// the prompt cannot read it, the word ends this tool and starts the other.
    fn names_tool(&self, text: &str) -> bool {
        (self.tool.active()
            || self.inserts.running()
            || self.floors.running()
            || self.rooms.running()
            || self.stairs.running()
            || self.datums.running()
            || self.modify.running())
            && (crate::wall_tool::is_wall_word(text)
                || kind_named(text).is_some()
                || is_floor_word(text)
                || is_roof_word(text)
                || is_room_word(text)
                || is_stair_word(text)
                || boundary_command(text).is_some()
                || command_named(text).is_some()
                || self.habit_word(text).is_some_and(|i| {
                    i.command == archbuilder_commands::circulation::RAILING_CREATE
                        || i.command == archbuilder_commands::circulation::RAMP_CREATE
                }))
    }

    /// Whether `text` is the identifier of a command of the product.
    fn names_command(&self, text: &str) -> bool {
        self.registry
            .as_ref()
            .is_some_and(|r| r.get(text.trim()).is_some())
    }

    /// Asks for the file of a command that takes one: the shell shows the command's dialog and
    /// sends the command back with the path. Behind it the path is asked at the command line, so a
    /// cancelled or missing dialog leaves a way on.
    fn ask_for_file(&mut self, cx: &InteractionContext<'_>, intent: &Intent) -> Result<()> {
        // A template replaces the structure of an empty project only: say so before a file is
        // asked for.
        if intent.command == archbuilder_io::standards::NEW_FROM_TEMPLATE {
            let snapshot = cx.document()?.snapshot();
            let elements: usize = archbuilder_model::types::ELEMENTS
                .iter()
                .map(|k| spatial::objects(&snapshot, k).len())
                .sum();
            if elements > 0 {
                let code = archbuilder_commands::error::codes::TEMPLATE_TARGET_HAS_ELEMENTS;
                return Err(
                    Error::new(code).with_arg("count", i64::try_from(elements).unwrap_or(i64::MAX))
                );
            }
        }
        self.stop_all();
        // A command with preset values would lose them at the prompt: the dialog's hint says how
        // to type those.
        let of_window = [
            archbuilder_io::picture::SAVE_IMAGE,
            archbuilder_io::picture::SAVE_VIDEO,
            archbuilder_io::picture::SAVE_PRESENTATION,
        ];
        if intent.params.is_empty() && !of_window.contains(&intent.command.as_str()) {
            let command = intent.command.clone();
            self.with_tool(cx, |tool, env, run| tool.text(env, run, &command))?;
        }
        cx.ask(intent.clone());
        Ok(())
    }

    /// A command a menu, a key or a toolbar button started. The wall command without parameters
    /// starts the tool; any other command of the product runs with the selection and its
    /// parameters. Shell commands never arrive here.
    #[allow(
        clippy::too_many_lines,
        reason = "one block for each tool a command starts"
    )]
    fn intent(&mut self, cx: &InteractionContext<'_>, intent: &Intent) -> Result<()> {
        if takes_file(&intent.command) {
            if !intent.params.contains_key("path") {
                return self.ask_for_file(cx, intent);
            }
            // The file came from the dialog: the prompt for it ends.
            self.stop_all();
        }
        if let Some(result) = self.ui_intent(cx, intent) {
            return result;
        }
        // Any command of the product ends match type and attach top.
        self.matching = None;
        self.attaching = None;
        self.note_intent(intent);
        let command = intent.command.as_str();
        if command == EXPORT_IFC {
            self.stop_all();
            let path = intent
                .params
                .get("path")
                .and_then(serde_json::Value::as_str);
            return self.export_ifc(cx, path.map(str::to_owned));
        }
        if RELOADS.iter().any(|(reload, _)| *reload == command) {
            self.stop_all();
            return self.reload_file(cx, intent);
        }
        if command == archbuilder_commands::model_view::VIEW_PRESENT {
            self.stop_all();
            return self.present(cx, intent);
        }
        if command == archbuilder_io::command::EXPORT_MESH {
            self.stop_all();
            let path = intent
                .params
                .get("path")
                .and_then(serde_json::Value::as_str);
            return self.export_mesh(cx, path.map(str::to_owned));
        }
        if intent.params.is_empty()
            && let Some(mode) = annotation_mode(command)
        {
            self.stop_all();
            self.annotate.begin(mode, None);
            return Ok(());
        }
        if command == WALL_CREATE && intent.params.is_empty() {
            self.inserts.stop();
            self.hover = None;
            return self.with_tool(cx, |tool, env, run| tool.begin(env, run));
        }
        if command == archbuilder_commands::wall::WALL_CREATE_ARC && intent.params.is_empty() {
            self.inserts.stop();
            self.hover = None;
            return self.with_tool(cx, |tool, env, run| tool.begin_arc(env, run));
        }
        if command == archbuilder_commands::curtain::CURTAIN_WALL && intent.params.is_empty() {
            self.inserts.stop();
            self.hover = None;
            return self.with_tool(cx, |tool, env, run| tool.begin_curtain(env, run));
        }
        if command == FLOOR_CREATE && intent.params.is_empty() {
            self.tool.stop();
            self.inserts.stop();
            self.hover = None;
            return self.with_floors(cx, |tool, env, run| tool.begin(env, run, None));
        }
        if command == archbuilder_commands::roof::WALL_ATTACH_TOP && intent.params.is_empty() {
            self.start_attach(cx);
            return Ok(());
        }
        if intent.params.is_empty() && self.geometry_start(cx, command) {
            return Ok(());
        }
        if command == ROOF_CREATE && intent.params.is_empty() {
            self.tool.stop();
            self.inserts.stop();
            self.hover = None;
            return self.with_floors(cx, |tool, env, run| tool.begin_roof(env, run));
        }
        if intent.params.is_empty()
            && [
                archbuilder_commands::ceiling::CEILING_CREATE,
                archbuilder_commands::opening::SHAFT_CREATE,
            ]
            .contains(&command)
        {
            self.tool.stop();
            self.inserts.stop();
            self.hover = None;
            let kind: &'static str = if command == archbuilder_commands::opening::SHAFT_CREATE {
                archbuilder_commands::opening::SHAFT_CREATE
            } else {
                archbuilder_commands::ceiling::CEILING_CREATE
            };
            return self.with_floors(cx, |tool, env, run| tool.begin_for(env, run, kind, None));
        }
        if command == archbuilder_commands::opening::VERTICAL_OPENING_CREATE
            && intent.params.is_empty()
        {
            self.tool.stop();
            self.inserts.stop();
            self.hover = None;
            let snapshot = cx.document()?.snapshot();
            let host = cx.selection().iter().copied().find(|id| {
                spatial::type_of(&snapshot, *id)
                    .is_some_and(|k| archbuilder_model::types::VERTICAL_HOSTS.contains(&k.as_str()))
            });
            let Some(host) = host else {
                return Err(Error::new(
                    archbuilder_commands::error::codes::NO_HOST_SELECTED,
                ));
            };
            return self.with_floors(cx, |tool, env, run| {
                tool.begin_for(
                    env,
                    run,
                    archbuilder_commands::opening::VERTICAL_OPENING_CREATE,
                    Some(host),
                )
            });
        }
        if command == ROOM_PLACE && intent.params.is_empty() {
            self.stop_all();
            return self.with_rooms(cx, |tool, env, run| tool.begin(env, run));
        }
        if let Some(made) = DATUM_COMMANDS
            .into_iter()
            .find(|c| *c == command)
            .filter(|_| intent.params.is_empty())
        {
            self.stop_all();
            return self.with_datums(cx, |tool, env, run| tool.begin(env, run, made));
        }
        // A choice of the component list: its type is preset, the point is asked.
        if command == archbuilder_commands::family_project::COMPONENT_PLACE
            && intent.params.len() == 1
            && let Some(pick) = intent
                .params
                .get("type")
                .and_then(serde_json::Value::as_str)
        {
            return self.place_chosen(cx, pick);
        }
        // A component of a family hosted by walls goes into a wall: the insert tool asks for it.
        if command == archbuilder_commands::family_project::COMPONENT_PLACE
            && intent.params.is_empty()
        {
            // The list of types opens beside the prompt, which still takes a typed name.
            let snapshot = cx.document()?.snapshot();
            // A mechanical or electrical plan wants accessories first.
            let discipline = self
                .habits
                .plan
                .and_then(|v| archbuilder_model::plan::discipline(&snapshot, v));
            crate::component_picker::open(match discipline.as_deref() {
                Some("mechanical" | "electrical") => {
                    crate::component_picker::Kind::Group("services")
                }
                _ => crate::component_picker::Kind::All,
            });
            let picked = crate::tool_type::current_param(
                &snapshot,
                archbuilder_model::element_type::TypeKind::Family,
            );
            if let Some(family) = picked
                .filter(|f| archbuilder_commands::family_project::hosted_by_walls(&snapshot, f))
            {
                self.stop_all();
                return self.with_inserts(cx, |tool, env, run| tool.begin_family(env, run, family));
            }
        }
        if let Some(command) = PROMPTED
            .iter()
            .copied()
            .find(|c| *c == command)
            .filter(|_| intent.params.is_empty())
        {
            return self.start_prompted(cx, command);
        }
        if let Some(command) = REPEATED
            .into_iter()
            .find(|c| *c == command)
            .filter(|_| intent.params.is_empty())
        {
            self.stop_all();
            return self.with_stairs(cx, |tool, env, run| tool.begin(env, run, command));
        }
        // The button opens the list of shapes; its choice comes back without points.
        if command == archbuilder_commands::detail::DETAIL_COMPONENT
            && !intent.params.contains_key("points")
        {
            if intent.params.is_empty() {
                self.stop_all();
                crate::detail_picker::open();
                return Ok(());
            }
            let preset = intent.params.clone();
            return self.with_stairs(cx, |tool, env, run| {
                tool.begin_once(
                    env,
                    run,
                    archbuilder_commands::detail::DETAIL_COMPONENT,
                    preset,
                )
            });
        }
        if command == archbuilder_commands::detail_set::DETAIL_INSERT
            && intent.params.contains_key("items")
            && !intent.params.contains_key("points")
        {
            self.stop_all();
            let preset = intent.params.clone();
            return self.with_stairs(cx, |tool, env, run| {
                tool.begin_once(
                    env,
                    run,
                    archbuilder_commands::detail_set::DETAIL_INSERT,
                    preset,
                )
            });
        }
        if let Some((command, _)) = PLACED
            .into_iter()
            .find(|(c, _)| *c == command)
            .filter(|(_, asked)| !intent.params.contains_key(*asked))
        {
            self.stop_all();
            let mut preset = intent.params.clone();
            // It is drawn in the plan of one storey, and goes there.
            let snapshot = cx.document()?.snapshot();
            if let Some((storey, _)) = self.working_storey(&snapshot, cx.selection()) {
                preset
                    .entry("storey")
                    .or_insert_with(|| storey.to_string().into());
            }
            return self.with_stairs(cx, |tool, env, run| {
                tool.begin_once(env, run, command, preset)
            });
        }
        if let Some(command) = DETAILS
            .into_iter()
            .find(|c| *c == command)
            .filter(|_| intent.params.is_empty())
        {
            self.stop_all();
            return self.with_stairs(cx, |tool, env, run| tool.begin(env, run, command));
        }
        if command == archbuilder_commands::floor::FLOOR_EDIT_BOUNDARY && intent.params.is_empty() {
            return self.start_sketch(cx, None);
        }
        if command == FLOOR_ADD_HOLE && intent.params.is_empty() {
            self.tool.stop();
            self.inserts.stop();
            self.hover = None;
            let snapshot = cx.document()?.snapshot();
            let floor = cx.selection().iter().copied().find(|id| {
                spatial::type_of(&snapshot, *id).as_deref() == Some(archbuilder_model::types::FLOOR)
            });
            let Some(floor) = floor else {
                return Err(Error::new(
                    archbuilder_commands::error::codes::NO_FLOOR_SELECTED,
                ));
            };
            return self.with_floors(cx, |tool, env, run| tool.begin(env, run, Some(floor)));
        }
        if let Some(id) = modify_id(command).filter(|_| intent.params.is_empty()) {
            self.stop_all();
            // Picks look in the storey of the selection (else the lowest) within about ten pixels.
            let storey = cx
                .document()
                .ok()
                .and_then(|d| self.working_storey(&d.snapshot(), cx.selection()))
                .map(|(s, _)| s);
            let radius = if self.ppu > 0.0 {
                (10.0 / self.ppu).clamp(0.05, 2.0)
            } else {
                0.3
            };
            return self.with_modify(cx, |tool, env, run| {
                tool.begin_in(env, run, id, storey, Some(radius))
            });
        }
        if let Some(kind) = kind_named(command).filter(|_| intent.params.is_empty()) {
            self.tool.stop();
            self.floors.stop();
            return self.with_inserts(cx, |tool, env, run| tool.begin(env, run, kind));
        }
        if !self.names_command(command) {
            return Ok(());
        }
        // The shell says `*Cancel*` when a started command ends what was asking.
        self.stop_all();
        let mut invocation = Invocation::new(
            command.to_owned(),
            serde_json::Value::Object(intent.params.clone()),
        );
        invocation.seed = self.next_seed();
        let outcome = match &self.registry {
            // A chosen file is read and written in its own folder.
            Some(registry) => invoke_in_folder(cx, registry, invocation)?,
            None => cx.invoke(invocation)?,
        };
        self.after_command(cx);
        self.say_outcome(cx, command, &outcome.value);
        // An assembly or a shadow study shows itself: its sheet and other views wait in the browser.
        let first = match command {
            archbuilder_commands::set_drawings::SET_DRAW => Some("/views/3"),
            archbuilder_commands::run_drawings::RUN_DRAW_PARTS => Some("/plan"),
            archbuilder_commands::sun::SUN_STUDY => Some("/views/0"),
            _ => None,
        };
        if let Some(view) = first
            .and_then(|at| outcome.value.pointer(at))
            .and_then(|v| v.as_str())
        {
            return self.open_view(
                cx,
                &Intent::new(crate::shortcuts::ui::OPEN_VIEW).with("view", view),
            );
        }
        Ok(())
    }

    /// Starts the prompts of a one-shot command a button started: the floor slope of the
    /// selected floor, a roof by extrusion on the storey of the selection, a selection set.
    fn start_prompted(&mut self, cx: &InteractionContext<'_>, command: &'static str) -> Result<()> {
        self.stop_all();
        let snapshot = cx.document()?.snapshot();
        let mut preset = serde_json::Map::new();
        if command == FLOOR_SET_SLOPE {
            let floor = cx
                .selection()
                .iter()
                .copied()
                .find(|id| {
                    spatial::type_of(&snapshot, *id).as_deref()
                        == Some(archbuilder_model::types::FLOOR)
                })
                .ok_or_else(|| Error::new(archbuilder_commands::error::codes::NO_FLOOR_SELECTED))?;
            preset.insert("floor".into(), serde_json::Value::from(floor.to_string()));
        }
        if [
            archbuilder_commands::roof_parts::DORMER_CREATE,
            archbuilder_commands::roof_parts::SKYLIGHT_CREATE,
        ]
        .contains(&command)
        {
            let roof = cx
                .selection()
                .iter()
                .copied()
                .find(|id| {
                    spatial::type_of(&snapshot, *id).as_deref()
                        == Some(archbuilder_model::types::ROOF)
                })
                .ok_or_else(|| Error::new(archbuilder_commands::error::codes::NO_ROOF_SELECTED))?;
            preset.insert("roof".into(), serde_json::Value::from(roof.to_string()));
        }
        // What works on the selection keeps it while its points are clicked.
        let shaped = [
            (
                archbuilder_commands::wall_band::WALL_ADD_BAND,
                archbuilder_model::types::WALL,
                "walls",
            ),
            (COLUMN_LEAN, archbuilder_model::types::COLUMN, "columns"),
            (BEAM_BEND, archbuilder_model::types::BEAM, "beams"),
            (BEAM_CRANK, archbuilder_model::types::BEAM, "beams"),
        ];
        if let Some((_, kind, param)) = shaped.iter().find(|(c, ..)| *c == command) {
            let ids: Vec<String> = cx
                .selection()
                .iter()
                .filter(|id| spatial::type_of(&snapshot, **id).as_deref() == Some(*kind))
                .map(ToString::to_string)
                .collect();
            if ids.is_empty() {
                return Err(Error::new(
                    archbuilder_commands::error::codes::NOTHING_SELECTED,
                ));
            }
            preset.insert((*param).into(), serde_json::json!(ids));
        }
        if command == archbuilder_commands::road_levels::ROAD_LEVEL {
            let roads = archbuilder_model::road::all(&snapshot);
            let is = |id: &&ObjectId| roads.iter().any(|(road, _)| road == *id);
            if let Some(id) = cx.selection().iter().find(is) {
                preset.insert("road".into(), serde_json::Value::from(id.to_string()));
            }
        }
        if command == archbuilder_io::underlay::UNDERLAY_ALIGN {
            // The selected one; the command finds the only one of the project itself.
            let is = |id: &&ObjectId| {
                spatial::type_of(&snapshot, **id).as_deref()
                    == Some(archbuilder_model::types::UNDERLAY)
            };
            if let Some(id) = cx.selection().iter().find(is) {
                preset.insert("underlay".into(), serde_json::Value::from(id.to_string()));
            }
        }
        if (command == ROOF_EXTRUSION_CREATE
            || command == archbuilder_commands::vault::VAULT_CREATE
            || command == archbuilder_commands::vault::DOME_CREATE
            || command == archbuilder_commands::stair::STAIR_CREATE_SKETCH
            || command == archbuilder_commands::run::DUCT_CREATE
            || command == archbuilder_commands::run::PIPE_CREATE
            || command == archbuilder_commands::run::TRAY_CREATE
            || command == archbuilder_commands::run::CONDUIT_CREATE
            || command == archbuilder_commands::walk::VIEW_CREATE_WALK)
            && let Some((storey, _)) = self.working_storey(&snapshot, cx.selection())
        {
            preset.insert("storey".into(), serde_json::Value::from(storey.to_string()));
        }
        self.with_stairs(cx, |tool, env, run| {
            tool.begin_once(env, run, command, preset)
        })
    }

    /// Starts placing the family type the component list sent: a library family is loaded
    /// first, a family hosted by walls goes to the insert tool.
    fn place_chosen(&mut self, cx: &InteractionContext<'_>, pick: &str) -> Result<()> {
        use archbuilder_commands::family_project::{
            COMPONENT_PLACE, FAMILY_LOAD_LIBRARY, hosted_by_walls,
        };
        self.stop_all();
        let family = if let Some(key) = pick.strip_prefix(crate::component_picker::LIBRARY) {
            let Some(registry) = self.registry.as_ref() else {
                return Ok(());
            };
            if cx.read_only() {
                return Ok(());
            }
            self.seed = self.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let loaded = invoke_in_folder(
                cx,
                registry,
                Invocation {
                    seed: mixed(self.seed),
                    ..Invocation::new(FAMILY_LOAD_LIBRARY, serde_json::json!({"families": [key]}))
                },
            )?;
            let id = loaded.value["families"][0]["types"][0]["id"].as_str();
            id.map(str::to_owned)
                .ok_or_else(|| Error::new(archbuilder_commands::error::codes::KIND_MISMATCH))?
        } else {
            pick.to_owned()
        };
        if let Ok(id) = family.parse() {
            crate::tool_type::choose(archbuilder_model::element_type::TypeKind::Family, id);
        }
        let snapshot = cx.document()?.snapshot();
        if hosted_by_walls(&snapshot, &family) {
            return self.with_inserts(cx, |tool, env, run| tool.begin_family(env, run, family));
        }
        let mut preset = serde_json::Map::new();
        preset.insert("type".into(), family.into());
        // A component placed in a view with a work plane of its own stands on it.
        let snapshot = cx.document()?.snapshot();
        if let Some((plane, _)) = open_view_of(cx, &snapshot)
            .and_then(|v| archbuilder_model::datum::of_view(&snapshot, v))
        {
            preset.insert("work_plane".into(), plane.id.to_string().into());
        }
        self.with_stairs(cx, |tool, env, run| {
            tool.begin_once(env, run, COMPONENT_PLACE, preset)
        })
    }

    /// The readout of a coordinate query as one line, in the project's length unit.
    fn coordinates_text(
        &mut self,
        cx: &InteractionContext<'_>,
        value: &serde_json::Value,
    ) -> Option<String> {
        let unit = archbuilder_model::spatial::unit_settings(&cx.document().ok()?.snapshot());
        let separator = cx.decimal_separator();
        let triple = |v: &serde_json::Value| -> Option<String> {
            let parts: Vec<String> = v
                .as_array()?
                .iter()
                .map(|n| {
                    n.as_f64()
                        .map(|m| archbuilder_model::units::length_text(m, unit, separator))
                })
                .collect::<Option<_>>()?;
            Some(parts.join("; "))
        };
        let l = self.localizer(cx.language())?;
        let map = value
            .get("map")
            .and_then(&triple)
            .map_or_else(String::new, |m| {
                let crs = value
                    .get("crs")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default();
                l.format(
                    COORDINATES_MAP.message_id,
                    &[("map", m.into()), ("crs", crs.to_owned().into())],
                )
                .text
            });
        Some(
            l.format(
                COORDINATES_READOUT.message_id,
                &[
                    ("internal", triple(value.get("internal")?)?.into()),
                    ("project", triple(value.get("project")?)?.into()),
                    ("survey", triple(value.get("survey")?)?.into()),
                    ("map", map.into()),
                ],
            )
            .text,
        )
    }

    /// A measurement in the units of the project: the length of the chain, its last stretch with
    /// the components, the last angle, and the area and perimeter the points enclose.
    fn measured_text(
        &mut self,
        cx: &InteractionContext<'_>,
        measured: &archbuilder_commands::measure::Measured,
    ) -> Option<String> {
        let unit = archbuilder_model::spatial::unit_settings(&cx.document().ok()?.snapshot());
        let separator = cx.decimal_separator();
        let last = measured.stretches.last()?;
        let [x, y, z] = last.delta.map(|d| unit.length_text(d, separator));
        let mut arguments = vec![
            (
                "length",
                unit.length_text(measured.length, separator).into(),
            ),
            ("last", unit.length_text(last.length, separator).into()),
            ("x", x.into()),
            ("y", y.into()),
            ("z", z.into()),
        ];
        let l = self.localizer(cx.language())?;
        let mut text = l.format(MEASURED.message_id, &arguments).text;
        if let Some((area, perimeter)) = measured.area.zip(measured.perimeter) {
            arguments = vec![
                ("area", unit.area_text(area, separator).into()),
                ("perimeter", unit.length_text(perimeter, separator).into()),
            ];
            if let Some(angle) = measured.angles.last().copied().flatten() {
                let angle = unit.angle_text(angle, separator);
                text += &l
                    .format(MEASURED_ANGLE.message_id, &[("angle", angle.into())])
                    .text;
            }
            text += &l.format(MEASURED_AREA.message_id, &arguments).text;
        }
        Some(text)
    }

    /// The notices of the project commands: what a purge removed, what a standards transfer
    /// copied.
    /// The longest ways out of a storey, and how much the accessibility check found.
    fn say_ways(&mut self, cx: &InteractionContext<'_>, command: &str, value: &serde_json::Value) {
        use arc_base::error::Value as Argument;
        let escape = command == archbuilder_commands::travel::TRAVEL_ESCAPE;
        let said = if escape {
            &ESCAPE_SAID
        } else if command == archbuilder_io::issue::ISSUE_FROM_ACCESS {
            &ACCESS_SAID
        } else if command == archbuilder_io::issue::ISSUE_FROM_CODE {
            &CODE_SAID
        } else {
            return;
        };
        let list = |key: &str| {
            let list = value.get(key).and_then(serde_json::Value::as_array);
            list.map(Vec::as_slice).unwrap_or_default()
        };
        let Some(l) = self.localizer(cx.language()) else {
            return;
        };
        let count = |key: &str| Argument::Int(i64::try_from(list(key).len()).unwrap_or(0));
        let (key, list_of) = if escape {
            ("over", "over")
        } else {
            ("count", "issues")
        };
        let Some(text) = l.message(said.message_id, &[(key, count(list_of))]) else {
            return;
        };
        let mut lines = vec![text];
        lines.extend(list("rooms").iter().take(12).map(|room| {
            let name = room.get("name").and_then(serde_json::Value::as_str);
            let length = room.get("length").and_then(serde_json::Value::as_f64);
            let length = length.map_or_else(|| "–".to_owned(), |m| format!("{m:.1} m"));
            format!("{}: {length}", name.unwrap_or_default())
        }));
        self.push_notice(lines.join("\n"));
    }

    fn say_project_outcome(
        &mut self,
        cx: &InteractionContext<'_>,
        command: &str,
        value: &serde_json::Value,
    ) {
        if command == archbuilder_commands::project::PROJECT_PURGE
            && value.get("preview").and_then(serde_json::Value::as_bool) == Some(false)
            && let Some(localizer) = self.localizer(cx.language())
        {
            let removed = value
                .get("removed")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0);
            let names: Vec<&str> = value
                .get("items")
                .and_then(serde_json::Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .filter_map(|i| i.get("name").and_then(serde_json::Value::as_str))
                .collect();
            let text = localizer
                .format(
                    PURGED.message_id,
                    &[
                        ("count", arc_base::error::Value::Int(removed)),
                        ("names", arc_base::error::Value::Text(names.join(", "))),
                    ],
                )
                .text;
            self.push_notice(text);
        } else if command == archbuilder_commands::project::PROJECT_PURGE
            && value.get("preview").and_then(serde_json::Value::as_bool) == Some(true)
            && value
                .get("items")
                .and_then(serde_json::Value::as_array)
                .is_some_and(Vec::is_empty)
            && let Some(localizer) = self.localizer(cx.language())
        {
            // Nothing was offered, so nothing was removed.
            let text = localizer.format(PURGE_NOTHING.message_id, &[]).text;
            self.push_notice(text);
        }
        if command == archbuilder_io::standards::TRANSFER_STANDARDS
            && let Some(localizer) = self.localizer(cx.language())
        {
            let number = |key: &str| {
                value
                    .get(key)
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(0)
            };
            let text = localizer
                .format(
                    STANDARDS_DONE.message_id,
                    &[
                        (
                            "count",
                            arc_base::error::Value::Int(number("copied") + number("overwritten")),
                        ),
                        ("skipped", arc_base::error::Value::Int(number("skipped"))),
                    ],
                )
                .text;
            self.push_notice(text);
        }
    }

    /// The notices a command's result asks for: slivers, frozen floor edges, removed inserts.
    #[allow(clippy::too_many_lines, reason = "one notice per kind of outcome")]
    fn say_outcome(
        &mut self,
        cx: &InteractionContext<'_>,
        command: &str,
        value: &serde_json::Value,
    ) {
        if command == COORDINATES_QUERY
            && let Some(text) = self.coordinates_text(cx, value)
        {
            self.push_notice(text);
        }
        if command == archbuilder_io::import::IFC_CONTENTS {
            crate::ifc_choice_window::take(value);
        }
        if command == MEASURE
            && let Ok(measured) = serde_json::from_value(value.clone())
            && let Some(text) = self.measured_text(cx, &measured)
        {
            self.push_notice(text);
        }
        if command == archbuilder_commands::analytical::ANALYTICAL_SOLVE
            && let Some(l) = self.localizer(cx.language())
        {
            let sway = value.get("max_displacement");
            let sway = sway.and_then(serde_json::Value::as_f64).unwrap_or(0.0);
            let sway = format!("{:.1}", sway * 1000.0);
            let arguments = [("displacement", arc_base::error::Value::Text(sway))];
            if let Some(text) = l.message(FRAME_SOLVED.message_id, &arguments) {
                let mut lines = vec![text];
                lines.extend(frame_table(value));
                self.push_notice(lines.join("\n"));
            }
        }
        if command == archbuilder_commands::run::SYSTEM_CHECK
            && let Some(l) = self.localizer(cx.language())
        {
            let number = |key: &str| {
                let n = value.get(key).and_then(serde_json::Value::as_i64);
                arc_base::error::Value::Int(n.unwrap_or(0))
            };
            let arguments = [
                ("open", number("open_ends")),
                ("unassigned", number("unassigned")),
                ("conflicts", number("class_conflicts")),
                ("elbows", number("elbows")),
                ("tees", number("tees")),
                ("transitions", number("transitions")),
            ];
            if let Some(text) = l.message(SYSTEMS_CHECKED.message_id, &arguments) {
                self.push_notice(text);
            }
        }
        if command == archbuilder_commands::sizing::SYSTEM_SIZE
            && let Some(l) = self.localizer(cx.language())
        {
            let number = |n: Option<u64>| {
                arc_base::error::Value::Int(i64::try_from(n.unwrap_or(0)).unwrap_or(0))
            };
            let runs = value.get("runs").and_then(serde_json::Value::as_array);
            let arguments = [
                ("runs", number(runs.map(|r| r.len() as u64))),
                (
                    "changed",
                    number(value.get("changed").and_then(serde_json::Value::as_u64)),
                ),
            ];
            if let Some(text) = l.message(SYSTEMS_SIZED.message_id, &arguments) {
                self.push_notice(text);
            }
        }
        if command == archbuilder_commands::loads::SPACE_LOADS
            && let Some(l) = self.localizer(cx.language())
        {
            let number = |key: &str| {
                #[allow(clippy::cast_possible_truncation, reason = "whole watts of a building")]
                let n = value
                    .get(key)
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(0.0)
                    .round() as i64;
                arc_base::error::Value::Int(n)
            };
            let rooms = value.get("rooms").and_then(serde_json::Value::as_array);
            let count = i64::try_from(rooms.map_or(0, Vec::len)).unwrap_or(0);
            let arguments = [
                ("rooms", arc_base::error::Value::Int(count)),
                ("heating", number("heating")),
                ("cooling", number("cooling")),
            ];
            if let Some(text) = l.message(LOADS_SAID.message_id, &arguments) {
                self.push_notice(text);
            }
        }
        if command == archbuilder_commands::run::RUN_OPENINGS
            && let Some(l) = self.localizer(cx.language())
        {
            let count = |key: &str| {
                let n = value.get(key).and_then(serde_json::Value::as_array);
                arc_base::error::Value::Int(i64::try_from(n.map_or(0, Vec::len)).unwrap_or(0))
            };
            let arguments = [
                ("openings", count("openings")),
                ("blocked", count("blocked")),
            ];
            if let Some(text) = l.message(OPENINGS_SAID.message_id, &arguments) {
                self.push_notice(text);
            }
        }
        if command == archbuilder_commands::run::SHARE_HANGERS
            && let Some(l) = self.localizer(cx.language())
        {
            let shared = value
                .get("shared")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0);
            let arguments = [("shared", arc_base::error::Value::Int(shared))];
            if let Some(text) = l.message(HANGERS_SAID.message_id, &arguments) {
                self.push_notice(text);
            }
        }
        self.say_project_outcome(cx, command, value);
        self.say_ways(cx, command, value);
        if command == STATISTICS
            && let Some(localizer) = self.localizer(cx.language())
        {
            let text = statistics_text(localizer, value);
            self.push_notice(text);
        }
        self.say_slivers(cx, value);
        // Floor edges that followed a deleted wall stay put: say so.
        let frozen = value
            .get("frozen_edges")
            .and_then(serde_json::Value::as_i64);
        if let Some(count) = frozen.filter(|c| *c > 0)
            && let Some(localizer) = self.localizer(cx.language())
        {
            let text = localizer
                .format(
                    FLOOR_EDGES_FROZEN.message_id,
                    &[("count", arc_base::error::Value::Int(count))],
                )
                .text;
            self.push_notice(text);
        }
        // Walls attached to a deleted roof or floor keep their own top again: say so.
        let detached = value
            .get("detached_walls")
            .and_then(serde_json::Value::as_i64);
        if let Some(count) = detached.filter(|c| *c > 0)
            && let Some(localizer) = self.localizer(cx.language())
        {
            let text = localizer
                .format(
                    WALLS_DETACHED.message_id,
                    &[("count", arc_base::error::Value::Int(count))],
                )
                .text;
            self.push_notice(text);
        }
        // A wall goes with its doors and windows: say so.
        let inserts = value.get("inserts").and_then(serde_json::Value::as_i64);
        if matches!(command, OBJECT_DELETE | WALL_DELETE)
            && let Some(count) = inserts.filter(|c| *c > 0)
            && let Some(localizer) = self.localizer(cx.language())
        {
            let text = localizer
                .format(
                    INSERTS_DELETED.message_id,
                    &[("count", arc_base::error::Value::Int(count))],
                )
                .text;
            self.push_notice(text);
        }
    }

    /// Whether a command or an edit waits for input on the command line.
    fn line_active(&self) -> bool {
        self.tool.active()
            || self.inserts.running()
            || self.floors.running()
            || self.rooms.running()
            || self.stairs.running()
            || self.datums.running()
            || self.annotate.mode().is_some()
            || self.modify.running()
            || self.direct.active()
            || self.habits.rename.is_some()
            || self.matching.is_some()
            || self.attaching.is_some()
            || self.sketching.is_some()
            || self.in_place.open
            || self.geometry.running()
    }

    /// After a command of the product: what the pointer outlined may be gone (a delete), so the
    /// next move outlines again; the room warnings are said.
    fn after_command(&mut self, cx: &InteractionContext<'_>) {
        self.pick_hover.clear();
        self.say_room_warnings(cx);
    }

    /// Says the stair warnings (stride, overlap, uncut opening) and the ceilings that pass what is
    /// above them that a change of the document brought, once each: checked when the snapshot
    /// changes, whatever changed it (a tool, a typed command, the property grid, a drag).
    fn say_stair_warnings(&mut self, cx: &InteractionContext<'_>) {
        let Ok(document) = cx.document() else {
            return;
        };
        let snapshot = document.snapshot();
        if self
            .stair_warnings
            .0
            .as_ref()
            .is_some_and(|s| s.ptr_eq(&snapshot))
        {
            return;
        }
        let first = self.stair_warnings.0.is_none();
        let Some(localizer) = self.localizer(cx.language()) else {
            return;
        };
        let found = changed_warnings(&snapshot, localizer);
        let fresh: Vec<String> = found
            .iter()
            .filter(|t| !self.stair_warnings.1.contains(t))
            .cloned()
            .collect();
        self.stair_warnings = (Some(snapshot), found);
        // A document that opens with warnings does not repeat them all in the history.
        if !first {
            for text in fresh.into_iter().take(8) {
                self.push_notice(text);
            }
        }
    }

    /// Says how many slivers between walls `place_all` skipped, when it skipped any.
    fn say_slivers(&mut self, cx: &InteractionContext<'_>, value: &serde_json::Value) {
        // Slivers between walls get no room: say how many were skipped.
        if let Some(count) = value
            .get("slivers")
            .and_then(serde_json::Value::as_i64)
            .filter(|c| *c > 0)
            && let Some(localizer) = self.localizer(cx.language())
        {
            let text = localizer
                .format(
                    ROOM_SLIVERS.message_id,
                    &[
                        ("count", arc_base::error::Value::Int(count)),
                        (
                            "least",
                            format!("{:.2}", archbuilder_model::room::MIN_ROOM_AREA).into(),
                        ),
                    ],
                )
                .text;
            self.push_notice(text);
        }
    }

    /// Says in the history which rooms a command left unenclosed, redundant or with a duplicate
    /// number, once for each change of the set.
    fn say_room_warnings(&mut self, cx: &InteractionContext<'_>) {
        let Ok(document) = cx.document() else {
            return;
        };
        let snapshot = document.snapshot();
        let Some(localizer) = self.localizer(cx.language()) else {
            return;
        };
        let found: Vec<String> = spatial::objects(&snapshot, archbuilder_model::types::STOREY)
            .iter()
            .flat_map(|s| archbuilder_model::validate::room_findings(&snapshot, s.id))
            .map(|e| localizer.format_error(&e).text)
            .collect();
        let fresh: Vec<String> = found
            .iter()
            .filter(|t| !self.room_warnings.contains(t))
            .cloned()
            .collect();
        self.room_warnings = found;
        for text in fresh.into_iter().take(8) {
            self.push_notice(text);
        }
    }

    /// Exports the document as an IFC4 file to `path` and says so in the history. Without a path
    /// the shell is asked for one: it shows the save dialog the product registered for the
    /// command and sends the command back with the chosen file. The file is written by the
    /// export command inside a session whose only write root is the directory of the path, as
    /// the shell's save does.
    fn export_ifc(&mut self, cx: &InteractionContext<'_>, path: Option<String>) -> Result<()> {
        let Some(path) = path else {
            cx.ask(Intent::new(EXPORT_IFC));
            return Ok(());
        };
        let path = Some(path)
            .filter(|p| !p.trim().is_empty())
            .ok_or_else(|| Error::new(archbuilder_io::error::codes::PATH_REQUIRED))?;
        let (target, session) = Self::file_session(cx, &path)?;
        let seed = self.next_seed();
        let (Some(registry), document) = (self.registry.as_ref(), cx.document()?) else {
            return Ok(());
        };
        let mut invocation = Invocation::new(
            EXPORT_IFC.to_owned(),
            serde_json::json!({ "path": target.display().to_string() }),
        );
        invocation.seed = seed;
        let outcome = telemetry::invoke(registry, document, &session, invocation)?;
        let number = |key: &str| outcome.value.get(key).and_then(serde_json::Value::as_i64);
        // The full path, so a relative name still says where the file went.
        let name = target.display().to_string();
        let (count, loss) = (
            number("elements").unwrap_or(0),
            number("dropped").unwrap_or(0) + number("approximated").unwrap_or(0),
        );
        if let Some(localizer) = self.localizer(cx.language()) {
            let said =
                |id: &str, args: &[(&str, arc_base::error::Value)]| localizer.format(id, args).text;
            let mut lines = vec![said(
                IFC_EXPORTED.message_id,
                &[
                    ("name", name.into()),
                    ("count", arc_base::error::Value::Int(count)),
                ],
            )];
            if loss > 0 {
                lines.push(said(
                    IFC_LOSS.message_id,
                    &[("count", arc_base::error::Value::Int(loss))],
                ));
            }
            for line in lines {
                self.push_notice(line);
            }
        }
        Ok(())
    }

    /// Runs a publication whose file name was typed (`archbuilder.file.publish_pdf path=<file>`),
    /// as [`Self::export_ifc`] does: a relative name is taken in the folder of the saved document
    /// (else the documents folder), and the command may write in the folder of the file only.
    fn publish_file(&mut self, cx: &InteractionContext<'_>, intent: &Intent) -> Result<()> {
        let path = intent
            .params
            .get("path")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        let (target, session) = Self::file_session(cx, path)?;
        let mut params = intent.params.clone();
        params.insert("path".to_owned(), target.display().to_string().into());
        let mut invocation =
            Invocation::new(intent.command.clone(), serde_json::Value::Object(params));
        invocation.seed = self.next_seed();
        let (Some(registry), document) = (self.registry.as_ref(), cx.document()?) else {
            return Ok(());
        };
        telemetry::invoke(registry, document, &session, invocation)?;
        if let Some(localizer) = self.localizer(cx.language()) {
            let line = localizer
                .format(
                    PUBLISHED.message_id,
                    &[("name", target.display().to_string().into())],
                )
                .text;
            self.push_notice(line);
        }
        Ok(())
    }

    /// Asks for the drawing of the scans again when points have arrived.
    fn scan_frame(&mut self, cx: &InteractionContext<'_>) {
        let now = crate::cloud_view::generation();
        if std::mem::replace(&mut self.scans_seen, now) == now {
            return;
        }
        if let Ok(document) = cx.document() {
            let snapshot = document.snapshot();
            let scans = spatial::objects(&snapshot, archbuilder_model::types::LINK);
            let mut again: Vec<ObjectId> = scans.iter().map(|o| o.id).collect();
            again.extend(crate::plan_state::current_in(cx.tab(), &snapshot));
            cx.ask_extraction(&again);
        }
    }

    /// Reads the file of an underlay or a link again, in the folder it is in.
    fn reload_file(&mut self, cx: &InteractionContext<'_>, intent: &Intent) -> Result<()> {
        let text = |key: &str| intent.params.get(key).and_then(serde_json::Value::as_str);
        let snapshot = cx.document()?.snapshot();
        let Some((_, key)) = RELOADS.iter().find(|(c, _)| *c == intent.command) else {
            return Ok(());
        };
        // Both records keep the path at the same place, and the parameter is the kind's word.
        const _: () = assert!(
            archbuilder_model::types::underlay::PATH == archbuilder_model::types::link::PATH
        );
        let param = key.rsplit('.').next().unwrap_or_default();
        let given = text(param).and_then(|id| id.parse().ok());
        let found = archbuilder_io::link::named(&snapshot, key, cx.selection(), given);
        let mut params = intent.params.clone();
        if let Some(object) = found
            && let Some(path) = archbuilder_model::types::text(
                &object.values,
                archbuilder_model::types::underlay::PATH,
            )
        {
            params.insert(param.to_owned(), object.id.to_string().into());
            // The lines of a picture are read without its file too, when that is gone.
            if intent.command != archbuilder_io::underlay::UNDERLAY_TRACE
                || Self::file_session(cx, path).is_ok_and(|(file, _)| file.is_file())
            {
                params.entry("path").or_insert_with(|| path.into());
            }
        }
        let mut invocation =
            Invocation::new(intent.command.clone(), serde_json::Value::Object(params));
        invocation.seed = self.next_seed();
        let Some(registry) = self.registry.as_ref() else {
            return Ok(());
        };
        invoke_in_folder(cx, registry, invocation).map(|_| ())
    }

    /// Exports the elements as a mesh file to `path`, as [`Self::export_ifc`] does: the selection
    /// when there is one, else the whole model, without the elements this view hides (the hide
    /// and isolate state belongs to the view, so it is handed to the command).
    fn export_mesh(&mut self, cx: &InteractionContext<'_>, path: Option<String>) -> Result<()> {
        use archbuilder_io::command::EXPORT_MESH;
        let Some(path) = path else {
            cx.ask(Intent::new(EXPORT_MESH));
            return Ok(());
        };
        let path = Some(path)
            .filter(|p| !p.trim().is_empty())
            .ok_or_else(|| Error::new(archbuilder_io::error::codes::PATH_REQUIRED))?;
        let (target, session) = Self::file_session(cx, &path)?;
        let seed = self.next_seed();
        let (Some(registry), document) = (self.registry.as_ref(), cx.document()?) else {
            return Ok(());
        };
        let snapshot = document.snapshot();
        let hidden: Vec<String> = archbuilder_model::types::ELEMENTS
            .into_iter()
            .flat_map(|key| archbuilder_model::spatial::objects(&snapshot, key))
            .filter(|o| !self.habits.vis.shows(&snapshot, o.id))
            .take(100_000)
            .map(|o| o.id.to_string())
            .collect();
        let mut invocation = Invocation::new(
            EXPORT_MESH.to_owned(),
            serde_json::json!({
                "path": target.display().to_string(),
                "selection": !cx.selection().is_empty(),
                "hidden": hidden,
            }),
        );
        invocation.seed = seed;
        invocation.selection = cx.selection().to_vec();
        let outcome = telemetry::invoke(registry, document, &session, invocation)?;
        let number = |key: &str| outcome.value.get(key).and_then(serde_json::Value::as_i64);
        let name = target.display().to_string();
        let (count, loss) = (
            number("elements").unwrap_or(0),
            number("dropped").unwrap_or(0) + number("approximated").unwrap_or(0),
        );
        if let Some(localizer) = self.localizer(cx.language()) {
            let said =
                |id: &str, args: &[(&str, arc_base::error::Value)]| localizer.format(id, args).text;
            let mut lines = vec![said(
                MESH_EXPORTED.message_id,
                &[
                    ("name", name.into()),
                    ("count", arc_base::error::Value::Int(count)),
                ],
            )];
            if loss > 0 {
                lines.push(said(
                    MESH_LOSS.message_id,
                    &[("count", arc_base::error::Value::Int(loss))],
                ));
            }
            for line in lines {
                self.push_notice(line);
            }
        }
        Ok(())
    }

    /// A click with no tool running: an insert whose opening the view ray enters first is selected,
    /// in plan (where the wall's top hides it) and in 3D alike, ahead of its own wall.
    fn pick_insert(&mut self, cx: &InteractionContext<'_>, event: &PointerEvent) -> bool {
        if event.kind == PointerKind::Press && event.button == Some(PointerButton::Secondary) {
            self.select_for_menu(cx, event);
            return false;
        }
        if event.kind != PointerKind::Click || event.button != Some(PointerButton::Primary) {
            return false;
        }
        let Some(model) = event.model else {
            return false;
        };
        let Some(ray) = view_ray(cx, model) else {
            return false;
        };
        let Some(snapshot) = cx.document().ok().map(arc_doc::Document::snapshot) else {
            return false;
        };
        let scale = event.pixels_per_unit.filter(|p| *p > 0.0);
        let found = scale
            .and_then(|scale| {
                crate::labels::level_at(&snapshot, cx.language(), cx.camera(), model, scale)
            })
            .or_else(|| {
                archbuilder_model::insert::pick(&snapshot, ray)
                    .filter(|id| self.habits.vis.shows(&snapshot, *id))
            });
        let Some(id) = found else {
            return false;
        };
        let mode = self.pick_mode(event);
        // The shell owns the selection: it carries out the command and shows the result.
        let mut intent = Intent::new(archbuilder_commands::structure::OBJECT_SELECT);
        intent.params =
            serde_json::json!({"objects": [id.to_string()], "mode": mode, "gesture": "click"})
                .as_object()
                .cloned()
                .unwrap_or_default();
        cx.ask(intent);
        true
    }

    /// A secondary press in a 3D view on an element that is not selected selects it, so the menu
    /// that opens is the menu of what is under the pointer.
    fn select_for_menu(&self, cx: &InteractionContext<'_>, event: &PointerEvent) {
        let (Some(model), Ok(document)) = (event.model, cx.document()) else {
            return;
        };
        let snapshot = document.snapshot();
        let hit = self.first_seen(cx, &snapshot, model);
        if let Some((id, _)) = hit.filter(|(id, _)| !cx.selection().contains(id)) {
            cx.ask(habits::select_intent(&[id], "replace"));
        }
    }

    /// What the view ray through `model` meets first of what a model view shows, and where. The
    /// point the pointer has on the level plane lies behind or below what is seen there.
    fn first_seen(
        &self,
        cx: &InteractionContext<'_>,
        snapshot: &arc_doc::Snapshot,
        model: Point3,
    ) -> Option<(ObjectId, [f64; 3])> {
        let (origin, direction) = view_ray(cx, model)?;
        let hidden: std::collections::BTreeSet<ObjectId> =
            self.habits.lists.hidden.iter().copied().collect();
        let only = self.habits.lists.isolated.as_ref();
        let shown: Vec<ObjectId> = crate::visibility::KINDS
            .into_iter()
            .flat_map(|key| spatial::objects(snapshot, key))
            .map(|o| o.id)
            .filter(|id| !hidden.contains(id) && only.is_none_or(|l| l.contains(id)))
            .filter(|id| self.habits.vis.shows(snapshot, *id))
            .collect();
        let (id, t) = archbuilder_io::mesh::first_hit(snapshot, &shown, origin, direction)?;
        Some((id, [0, 1, 2].map(|k| origin[k] + direction[k] * t)))
    }

    /// The walls, columns, floors and roofs the view does not show, sorted: nothing hidden
    /// attracts the pointer. A plan shows what its drawing holds, which follows categories,
    /// phases, design options and temporary hides; a model view hides what its lists name.
    fn unseen(&self, cx: &InteractionContext<'_>) -> Vec<ObjectId> {
        let Ok(document) = cx.document() else {
            return Vec::new();
        };
        let snapshot = document.snapshot();
        let drawn = crate::plan_state::current_in(cx.tab(), &snapshot)
            .and_then(|view| crate::plan_state::drawn(&snapshot, view));
        // What an open plan shows, for while its drawing is being rebuilt.
        let plan = self.habits.plan.map(|view| in_plan(&snapshot, view));
        // A section or an elevation lists only itself: its drawing holds the rest.
        let drawing = self
            .habits
            .model
            .is_some_and(|view| archbuilder_model::drawing::is_drawable(&snapshot, view));
        let optional = archbuilder_model::design_option::hidden_elements(&snapshot);
        let lists = &self.habits.lists;
        let seen = |id: ObjectId| {
            self.habits.vis.shows(&snapshot, id)
                && match &drawn {
                    Some(drawn) => drawn.contains(&id),
                    None if drawing => !optional.contains(&id),
                    None if plan.is_some() => {
                        !optional.contains(&id) && plan.as_ref().is_some_and(|shown| shown(id))
                    }
                    None => {
                        !lists.hidden.contains(&id)
                            && lists.isolated.as_ref().is_none_or(|l| l.contains(&id))
                    }
                }
        };
        use archbuilder_model::types::{
            COLUMN, DOOR, FLOOR, MASS, ROOF, SEPARATION, WALL, WINDOW as PANE,
        };
        let listed = [WALL, COLUMN, FLOOR, ROOF, DOOR, PANE, MASS, SEPARATION];
        let mut unseen: Vec<ObjectId> = listed
            .into_iter()
            .flat_map(|key| spatial::objects(&snapshot, key))
            .map(|o| o.id)
            .filter(|id| !seen(*id))
            .collect();
        // A selected element of another kind that an open plan neither draws nor would, such as
        // one of another storey: it has no place to be taken at.
        if let Some(plan) = &plan {
            unseen.extend(cx.selection().iter().copied().filter(|id| {
                spatial::type_of(&snapshot, *id).is_some_and(|k| {
                    archbuilder_model::types::is_element(&k) && !listed.contains(&k.as_str())
                }) && !drawn.as_ref().is_some_and(|d| d.contains(id))
                    && !plan(*id)
            }));
        }
        unseen.sort_unstable();
        unseen
    }

    /// Puts the shape buttons of the running drawing tool first.
    fn add_shapes(&self, options: &mut PromptControls) {
        self.tool.controls(options);
        if let Some(run) = self.outline_run() {
            crate::floor_tool::shape_buttons(options, run.chosen, run.circle);
        }
    }

    /// The running tool, when what it draws is an outline that takes the shapes.
    fn outline_run(&self) -> Option<OutlineRun> {
        use archbuilder_commands::outline;
        let (line, sketching, circle) = if self.stairs.running() {
            if self.stairs.command() != archbuilder_commands::spaces::SEPARATION_CREATE {
                return None;
            }
            (self.stairs.line(), true, false)
        } else if self.floors.running() {
            let state = self.floors.state()?;
            let sketch_only = matches!(
                state.command,
                archbuilder_commands::opening::SHAFT_CREATE
                    | archbuilder_commands::opening::VERTICAL_OPENING_CREATE
            ) || state.hole_in.is_some();
            let circle = !state.roof && state.hole_in.is_none();
            let sketching = sketch_only || self.floors.progress().0;
            (self.floors.line(), sketching, circle)
        } else {
            return None;
        };
        let session = line.active()?;
        let given = outline::given(session.answers().iter().map(|a| &a.input));
        let chosen = sketching.then(|| match given.map(|g| g.0) {
            Some("rectangle") => "rectangle",
            Some("polygon") => "polygon",
            Some("circle") => "circle",
            _ => "line",
        });
        let prompt = session.prompt();
        let offers = |word: &str| prompt.is_some_and(|p| p.keyword_options().any(|o| o.id == word));
        let points = session
            .answers()
            .iter()
            .any(|a| matches!(a.input, arc_command::prompt::PromptInput::Point(_)));
        Some(OutlineRun {
            chosen,
            circle,
            ready: given.is_none() && !points && (offers("rectangle") || offers("sketch")),
            walls: offers("sketch"),
        })
    }

    fn outline_takes(&self, word: &str) -> bool {
        self.outline_run().is_some_and(|run| {
            matches!(word, "line" | "rectangle" | "polygon") || (word == "circle" && run.circle)
        })
    }

    /// Changes the shape the running tool draws: what was begun and not placed is dropped, as in
    /// the wall tool.
    fn choose_outline(&mut self, cx: &InteractionContext<'_>, word: &str) -> Result<()> {
        let stairs = self.stairs.running();
        if self
            .outline_run()
            .is_some_and(|run| run.chosen != Some(word) && !run.ready)
        {
            if stairs {
                self.with_stairs(cx, |tool, env, run| tool.restart(env, run, false))?;
            } else {
                self.with_floors(cx, |tool, env, run| tool.restart(env, run, false))?;
            }
        }
        let Some(run) = self.outline_run() else {
            return Ok(());
        };
        if run.chosen == Some(word) {
            return Ok(());
        }
        let walls = run.walls;
        let mut words = Vec::new();
        if walls {
            words.push("sketch");
        }
        if word != "line" {
            words.push(word);
        }
        for word in words {
            if stairs {
                self.with_stairs(cx, |tool, env, run| tool.text(env, run, word))?;
            } else {
                self.with_floors(cx, |tool, env, run| tool.text(env, run, word))?;
            }
        }
        Ok(())
    }

    /// The value box of outline shapes follows the tool that draws one.
    fn follow_outline(&mut self) {
        let line = if self.stairs.running() {
            (self.stairs.command() == archbuilder_commands::spaces::SEPARATION_CREATE)
                .then(|| self.stairs.line())
        } else {
            self.floors.running().then(|| self.floors.line())
        };
        self.outline_box.follow(line, self.cursor);
    }

    /// A typed size holds against the click, as the preview shows; true when it was taken so.
    fn place_typed(&mut self, cx: &InteractionContext<'_>, at: [f64; 2]) -> bool {
        self.cursor = Some(at);
        self.follow_outline();
        if self.outline_box.typed().is_none() {
            return false;
        }
        self.place_outline(cx);
        true
    }

    /// Places the shape with the typed sizes; the box stays open while they are refused.
    fn place_outline(&mut self, cx: &InteractionContext<'_>) {
        let at = match self.outline_box.typed_point() {
            Ok(Some(at)) => at,
            Ok(None) => return,
            Err(error) => return self.notice_error(cx, &error),
        };
        let error = if self.stairs.running() {
            self.with_stairs(cx, |tool, env, run| tool.click(env, run, at))
                .err()
                .or_else(|| self.stairs.take_error())
        } else {
            self.with_floors(cx, |tool, env, run| tool.click(env, run, at))
                .err()
                .or_else(|| self.floors.take_error())
        };
        if let Some(error) = error {
            if let Some(typed) = self.outline_box.typed_mut() {
                typed.refuse(&error);
            }
            self.notice_error(cx, &error);
            self.wake = WAKE_FRAMES;
        }
        self.follow_outline();
    }

    /// The shape through `a` and the typed or pointed second point; in the warning color, with
    /// the reason, where they give none.
    fn shape_ghost(&self, word: &str, sides: u32, a: [f64; 2], z: f64) -> Vec<ProductOverlay> {
        let typed = self.outline_box.typed_point().ok().flatten();
        let Some(b) = typed.or(self.cursor) else {
            return Vec::new();
        };
        if let Some((corners, arcs)) = outline::outline(word, a, b, sides) {
            return vec![outline_path(&corners, &arcs, z)];
        }
        let at = |p: [f64; 2]| Point3::new(p[0], p[1], z);
        let line = ProductOverlay::Path {
            points: vec![at(a), at(b)],
            dashed: true,
        };
        let mut out = vec![line.colored(arc_ui::OverlayColor::Warning)];
        if let Some((_, localizer)) = &self.messages {
            let reason = Error::new(archbuilder_commands::error::codes::OUTLINE_SHAPE);
            let label = ProductOverlay::Label {
                at: at(b),
                text: localizer.format_error(&reason).text,
            };
            out.push(label.colored(arc_ui::OverlayColor::Warning));
        }
        out
    }

    /// What a pick passes over, sorted: what the view does not show.
    fn unpickable(&self, snapshot: &arc_doc::Snapshot, unseen: &[ObjectId]) -> Vec<ObjectId> {
        use archbuilder_model::types::{GRID as GRID_LINE, REFERENCE_PLANE};
        let mut out = unseen.to_vec();
        // shortcut: datum lines heed hiding by element and kind, not a view's filters or crop.
        out.extend(
            [GRID_LINE, REFERENCE_PLANE]
                .into_iter()
                .flat_map(|key| spatial::objects(snapshot, key))
                .map(|o| o.id)
                .filter(|id| !self.habits.vis.shows(snapshot, *id)),
        );
        out.sort_unstable();
        out
    }

    /// The outlines that mark the selected doors and windows, which the wall's body hides in plan.
    fn refresh_highlight(&mut self, cx: &InteractionContext<'_>) {
        self.highlight.clear();
        let Ok(document) = cx.document() else {
            return;
        };
        let snapshot = document.snapshot();
        if self
            .datum_snap_of
            .as_ref()
            .is_none_or(|s| !s.ptr_eq(&snapshot))
        {
            let lines = archbuilder_model::datum::lines(&snapshot, None);
            let mut points = archbuilder_model::datum::intersections(&lines);
            for l in &lines {
                points.extend(l.points.first().into_iter().chain(l.points.last()).copied());
            }
            let segments = lines
                .iter()
                .flat_map(|l| {
                    l.points
                        .windows(2)
                        .filter_map(|w| Some([*w.first()?, *w.get(1)?]))
                        .collect::<Vec<_>>()
                })
                .collect();
            self.datum_snap = (segments, points);
            self.datum_snap_of = Some(snapshot.clone());
        }
        // The plan symbols show in views from above (within about 12 degrees of straight down),
        // where the wall's top hides the insert; in other views they would float in the air.
        if cx.camera().forward().z < -0.98 && self.habits.plan.is_none() {
            if self.habits.vis.active()
                || self
                    .symbols
                    .as_ref()
                    .is_none_or(|(s, _)| !s.ptr_eq(&snapshot))
            {
                let vis = &self.habits.vis;
                self.symbols = Some((
                    snapshot.clone(),
                    crate::labels::symbols(&snapshot, &|id| vis.shows(&snapshot, id)),
                ));
            }
        } else {
            self.symbols = None;
        }
        if let Some(view) = self.habits.plan {
            let mut marks = plan_highlight(&snapshot, view, cx.selection());
            // The ends of a selected dimension can be dragged: each carries a handle.
            if let Some(z) = crate::annotation_view::height_of(&snapshot, view) {
                let r = 4.5 / self.ppu.max(1.0e-6);
                marks.extend(
                    crate::annotation_tool::ends(&snapshot, view, cx.selection())
                        .into_iter()
                        .map(|(_, _, [x, y])| ProductOverlay::Path {
                            points: [[-r, -r], [r, -r], [r, r], [-r, r], [-r, -r]]
                                .iter()
                                .map(|[u, v]| Point3::new(x + u, y + v, z))
                                .collect(),
                            dashed: false,
                        }),
                );
            }
            self.highlight = marks
                .into_iter()
                .map(|o| o.colored(arc_ui::OverlayColor::Selection))
                .collect();
            return;
        }
        if self.apart() {
            return;
        }
        let levels =
            crate::section_view::selected_levels(&snapshot, self.habits.model, cx.selection());
        self.highlight.extend(levels);
        for id in cx.selection().iter().take(1000) {
            let Some(object) = spatial::get(&snapshot, *id) else {
                continue;
            };
            let Some(item) = archbuilder_model::insert::Insert::of(&snapshot, &object) else {
                continue;
            };
            let Some(host) = object.header.owner.and_then(|w| spatial::get(&snapshot, w)) else {
                continue;
            };
            let Some(wall) = archbuilder_model::wall::Wall::of(&snapshot, &host) else {
                continue;
            };
            let level = host
                .header
                .owner
                .and_then(|s| spatial::get(&snapshot, s))
                .map_or(0.0, |s| spatial::storey_elevation(&snapshot, &s));
            for line in archbuilder_model::insert::outline(&wall, level, &item).unwrap_or_default()
            {
                let outline = ProductOverlay::Path {
                    points: line.iter().map(|p| Point3::new(p[0], p[1], p[2])).collect(),
                    dashed: false,
                };
                self.highlight
                    .push(outline.colored(arc_ui::OverlayColor::Selection));
            }
        }
    }

    /// The pointer while the insert tool runs: it moves a wall highlight and the opening along the
    /// wall under it, a click places the insert there, a secondary click opens the context menu.
    fn insert_pointer(&mut self, cx: &InteractionContext<'_>, event: &PointerEvent) -> bool {
        let Some(state) = self.inserts.state().cloned() else {
            return false;
        };
        // The opening's width in effect: the prompt's, else the chain's, else the kind's own.
        let width = self
            .inserts
            .line()
            .active()
            .and_then(|s| s.prompt())
            .and_then(|p| p.message.args.get("width_m"))
            .and_then(|w| w.parse::<f64>().ok())
            .or(state.width)
            .unwrap_or(match state.kind {
                archbuilder_model::insert::Kind::Door => archbuilder_commands::insert::DOOR_WIDTH,
                archbuilder_model::insert::Kind::Window => {
                    archbuilder_commands::insert::WINDOW_WIDTH
                }
                archbuilder_model::insert::Kind::Opening => {
                    archbuilder_commands::insert::OPENING_WIDTH
                }
            });
        let found = event.model.and_then(|m| {
            let snapshot = cx.document().ok()?.snapshot();
            let ray = view_ray(cx, m);
            crate::insert_tool::hover(
                &snapshot,
                state.storey,
                [m.x, m.y],
                ray,
                event.pixels_per_unit,
                width,
            )
        });
        if let Some(m) = event.model {
            self.cursor = Some([m.x, m.y]);
        }
        match event.kind {
            PointerKind::Move => {
                self.hover = found;
                false
            }
            PointerKind::Click if event.button == Some(PointerButton::Primary) => {
                self.hover = found.clone();
                if let Some(h) = found {
                    let ran = self.with_inserts(cx, |tool, env, run| {
                        tool.click(env, run, h.wall, h.distance, h.interior)
                    });
                    if let Some(error) = ran.err().or_else(|| self.inserts.take_error()) {
                        self.notice_error(cx, &error);
                    }
                }
                true
            }
            _ => false,
        }
    }

    /// The overlays of the insert tool: the wall under the pointer outlined at its top, and the
    /// opening that follows the pointer with its distance to the nearer end of the wall.
    fn insert_overlays(&self) -> Vec<ProductOverlay> {
        let (Some(h), Some(state)) = (&self.hover, self.inserts.state()) else {
            return Vec::new();
        };
        let at = |p: [f64; 2], z: f64| Point3::new(p[0], p[1], z);
        let outline = |c: &[[f64; 2]; 4], dashed| ProductOverlay::Path {
            points: c.iter().chain(c.first()).map(|p| at(*p, h.top)).collect(),
            dashed,
        };
        // The sill and the height in effect: the prompt's, else the chain's, else the kind's own.
        let arg = |name: &str| {
            self.inserts
                .line()
                .active()
                .and_then(|s| s.prompt())
                .and_then(|p| p.message.args.get(name))
                .and_then(|v| v.parse::<f64>().ok())
        };
        let kind = state.kind == archbuilder_model::insert::Kind::Door;
        let sill = arg("sill_m")
            .or(state.sill)
            .unwrap_or(if kind { 0.0 } else { 0.9 });
        let height = arg("height_m")
            .or(state.height)
            .unwrap_or(if kind { 2.1 } else { 1.2 });
        // The opening as it would stand in each face of the wall.
        let face = |a: [f64; 2], b: [f64; 2]| ProductOverlay::Path {
            points: vec![
                at(a, h.base + sill),
                at(b, h.base + sill),
                at(b, h.base + sill + height),
                at(a, h.base + sill + height),
                at(a, h.base + sill),
            ],
            dashed: true,
        };
        let near = h.distance.min(h.length - h.distance).max(0.0);
        let mid = [
            (h.opening[0][0] + h.opening[2][0]) / 2.0,
            (h.opening[0][1] + h.opening[2][1]) / 2.0,
        ];
        vec![
            outline(&h.footprint, false),
            outline(&h.opening, true),
            face(h.opening[0], h.opening[1]),
            face(h.opening[3], h.opening[2]),
            ProductOverlay::Label {
                at: at(mid, h.top),
                text: self.label_units.0.length_text(near, self.label_units.1),
            },
        ]
    }

    /// The angle of the snapped direction, beside the rubber band's end.
    fn angle_label(&self) -> Option<ProductOverlay> {
        let z = self.elevation()?;
        // A shape says its own measures: width and depth, or radius, angle and arc length.
        if let Some(to) = self.cursor
            && let Some(text) = self.tool.measure_label(to)
        {
            return Some(self.cursor_label(to, z, text));
        }
        // While a wall is drawn the label shows its live length and angle at the cursor.
        // A pick has no segment in progress to measure.
        let live = self.tool.chain().filter(|_| !self.tool.picking());
        let live = live.and_then(|chain| {
            let from = self
                .tool
                .line()
                .base_point()
                .map(|p| [p.x, p.y])
                .or(chain.end)
                .filter(|_| self.tool.line().active().is_some())?;
            Some((from, self.cursor?))
        });
        if let Some((from, to)) = live {
            let length = (to[0] - from[0]).hypot(to[1] - from[1]);
            if length > GRID {
                let degrees = (to[1] - from[1])
                    .atan2(to[0] - from[0])
                    .to_degrees()
                    .rem_euclid(360.0);
                let (unit, separator) = self.label_units;
                let text = format!(
                    "{}  {}",
                    unit.length_text(length, separator),
                    unit.angle_text(degrees.to_radians(), separator)
                );
                return Some(self.cursor_label(to, z, text));
            }
        }
        let ([x, y], degrees) = self.angle?;
        Some(ProductOverlay::Label {
            at: Point3::new(x, y, z),
            text: self
                .label_units
                .0
                .angle_text(f64::from(degrees).to_radians(), self.label_units.1),
        })
    }

    /// A label beside the cursor at `to`.
    fn cursor_label(&self, to: [f64; 2], z: f64, text: String) -> ProductOverlay {
        // Near the view cube the label moves to the left of the cursor.
        let back = if self.near_cube && self.ppu > 0.0 {
            CUBE_LABEL_SHIFT / self.ppu
        } else {
            0.0
        };
        ProductOverlay::Label {
            at: Point3::new(
                to[0] - self.right_xy[0] * back,
                to[1] - self.right_xy[1] * back,
                z,
            ),
            text,
        }
    }

    /// The dashed tracking lines.
    fn tracking(&self) -> Vec<ProductOverlay> {
        let Some(z) = self.elevation() else {
            return Vec::new();
        };
        self.guides
            .iter()
            .map(|g| ProductOverlay::Path {
                points: g.iter().map(|p| Point3::new(p[0], p[1], z)).collect(),
                dashed: true,
            })
            .collect()
    }

    /// The marker of the point the pointer snapped to.
    fn marker(&self) -> Option<ProductOverlay> {
        let (kind, at) = self.snap?;
        let z = self.elevation()?;
        Some(ProductOverlay::Snap {
            kind,
            at: Point3::new(at[0], at[1], z),
        })
    }

    /// The short name of what the pointer is on, at the marker.
    fn snap_label(&self) -> Option<ProductOverlay> {
        let (text, at) = self.snap_name.clone()?;
        let z = self.elevation()?;
        Some(ProductOverlay::Label {
            at: Point3::new(at[0], at[1], z),
            text,
        })
    }

    /// The rubber band: the baseline from the last point to the cursor, and the outline of the
    /// wall's footprint with the thickness and location line in effect.
    fn preview(&self) -> Vec<ProductOverlay> {
        if let Some((mut shape, refused)) = self.tool.shape_preview(self.cursor) {
            if let (Some(error), Some(to), Some(z), Some((_, localizer))) =
                (refused, self.cursor, self.elevation(), &self.messages)
            {
                let reason = ProductOverlay::Label {
                    at: Point3::new(to[0], to[1], z),
                    text: localizer.format_error(&error).text,
                };
                shape.push(reason.colored(arc_ui::OverlayColor::Warning));
            }
            return shape;
        }
        let (Some(chain), Some(to)) = (self.tool.chain(), self.cursor) else {
            return Vec::new();
        };
        let prompt = self.tool.line().active().and_then(|s| s.prompt());
        let accepts_point =
            prompt.is_some_and(|p| p.accepts.iter().any(|a| matches!(a, Accept::Point { .. })));
        // The segment starts at the last point: the answered start, else the end of the last wall
        // (a wall typed in has no pointer answer).
        let from = self
            .tool
            .line()
            .base_point()
            .map(|p| [p.x, p.y])
            .or(chain.end)
            .filter(|_| accepts_point);
        let Some(from) = from else {
            return Vec::new();
        };
        let z = chain.elevation;
        let length = (to[0] - from[0]).hypot(to[1] - from[1]);
        let at = |p: [f64; 2]| Point3::new(p[0], p[1], z);
        let mut overlays = vec![ProductOverlay::Line {
            from: at(from),
            to: at(to),
        }];
        if length > 0.0 {
            // The values in effect now, which the prompt carries, else those of the chain.
            let arg = |name: &str| prompt.and_then(|p| p.message.args.get(name));
            let thickness = arg("thickness_m")
                .and_then(|t| t.parse::<f64>().ok())
                .unwrap_or(chain.thickness);
            let location = match arg("location")
                .map(String::as_str)
                .or(chain.location.as_deref())
            {
                Some("exterior") => LocationLine::Exterior,
                Some("interior") => LocationLine::Interior,
                _ => LocationLine::Center,
            };
            let flip = arg("flip").map_or(chain.flip, |f| f == "true");
            // A flipped wall has its baseline reversed.
            let (start, end) = if flip { (to, from) } else { (from, to) };
            let wall = archbuilder_model::wall::Wall {
                start,
                end,
                thickness,
                core: chain.core,
                height: 1.0,
                base_offset: 0.0,
                location: LocationLine::ALL
                    .into_iter()
                    .find(|l| {
                        Some(l.name())
                            == arg("location")
                                .map(String::as_str)
                                .or(chain.location.as_deref())
                    })
                    .unwrap_or(location),
                start_join: archbuilder_model::wall::JoinStyle::Auto,
                end_join: archbuilder_model::wall::JoinStyle::Auto,
                bulge: 0.0,
                lean: [0.0; 2],
            };
            let (low, high) = wall.extent();
            let (nx, ny) = (-(end[1] - start[1]) / length, (end[0] - start[0]) / length);
            let corner = |p: [f64; 2], side: f64| at([p[0] + nx * side, p[1] + ny * side]);
            if let Some(cue) = crate::wall_tool::exterior_cue(start, end, high) {
                overlays.push(ProductOverlay::Path {
                    points: cue.into_iter().map(at).collect(),
                    dashed: false,
                });
            }
            overlays.push(ProductOverlay::Path {
                points: vec![
                    corner(start, low),
                    corner(end, low),
                    corner(end, high),
                    corner(start, high),
                    corner(start, low),
                ],
                dashed: true,
            });
        }
        overlays
    }
}

/// The identifier of a modify command, as `'static`.
fn modify_id(command: &str) -> Option<&'static str> {
    use archbuilder_commands::edit::{
        MODIFY_ALIGN, MODIFY_ARRAY, MODIFY_ARRAY_RADIAL, MODIFY_OFFSET, MODIFY_TRIM,
        MODIFY_TRIM_MANY, MODIFY_TRIM_TO, WALL_MERGE, WALL_SPLIT,
    };
    use archbuilder_commands::modify::{MODIFY_COPY, MODIFY_MIRROR, MODIFY_MOVE, MODIFY_ROTATE};
    [
        MODIFY_MOVE,
        MODIFY_COPY,
        MODIFY_ROTATE,
        MODIFY_MIRROR,
        MODIFY_ALIGN,
        MODIFY_OFFSET,
        MODIFY_TRIM,
        MODIFY_TRIM_TO,
        MODIFY_TRIM_MANY,
        WALL_SPLIT,
        WALL_MERGE,
        MODIFY_ARRAY,
        MODIFY_ARRAY_RADIAL,
    ]
    .into_iter()
    .find(|c| *c == command)
}

/// Selects both pieces of a wall split since `before`: each then moves on its own.
fn select_halves(cx: &InteractionContext<'_>, before: &arc_doc::Snapshot) {
    let Ok(document) = cx.document() else {
        return;
    };
    let after = document.snapshot();
    let halves: Vec<ObjectId> = arc_doc::undo::differences(before, &after)
        .into_iter()
        .filter(|id| {
            spatial::type_of(&after, *id).as_deref() == Some(archbuilder_model::types::WALL)
        })
        .collect();
    if !halves.is_empty() {
        cx.ask(habits::select_intent(&halves, "replace"));
    }
}

/// Whether `text` asks for the room tool.
fn is_room_word(text: &str) -> bool {
    let t = text.trim();
    [ROOM_PLACE, "room", "oda"]
        .iter()
        .any(|w| t.eq_ignore_ascii_case(w) || t.to_lowercase() == *w)
}

/// Whether `text` asks for the stair tool.
fn is_stair_word(text: &str) -> bool {
    let t = text.trim();
    [STAIR_CREATE, "stair", "merdiven"]
        .iter()
        .any(|w| t.eq_ignore_ascii_case(w) || t.to_lowercase() == *w)
}

/// Whether a prompt could not read its answer at all.
fn unreadable(error: &Error) -> bool {
    error.code() == arc_command::error::codes::PROMPT_UNREADABLE.code
}

/// Whether `text` asks for the roof tool.
fn is_roof_word(text: &str) -> bool {
    let t = text.trim();
    [ROOF_CREATE, "roof", "çatı", "cati"]
        .iter()
        .any(|w| t.eq_ignore_ascii_case(w) || t.to_lowercase() == *w)
}

/// The command of the ceiling, shaft or vertical opening tool that `text` names: its identifier
/// or a word in either language.
fn boundary_command(text: &str) -> Option<&'static str> {
    use archbuilder_commands::ceiling::CEILING_CREATE;
    use archbuilder_commands::opening::{SHAFT_CREATE, VERTICAL_OPENING_CREATE};
    let t = text.trim().to_lowercase();
    [
        (CEILING_CREATE, &[CEILING_CREATE, "ceiling", "tavan"][..]),
        (SHAFT_CREATE, &[SHAFT_CREATE, "shaft", "şaft", "saft"][..]),
        (
            VERTICAL_OPENING_CREATE,
            &[
                VERTICAL_OPENING_CREATE,
                "vertical opening",
                "düşey boşluk",
                "dusey bosluk",
            ][..],
        ),
    ]
    .into_iter()
    .find(|(_, words)| words.iter().any(|w| t == *w))
    .map(|(command, _)| command)
}

/// Whether `text` asks for the floor tool.
fn is_floor_word(text: &str) -> bool {
    let t = text.trim();
    [FLOOR_CREATE, "floor", "slab", "döşeme", "doseme"]
        .iter()
        .any(|w| t.eq_ignore_ascii_case(w) || t.to_lowercase() == *w)
}

/// The annotation tool a command of the Annotate tab starts.
fn annotation_mode(command: &str) -> Option<crate::annotation_tool::Mode> {
    use crate::annotation_tool::Mode;
    use archbuilder_commands::annotation as a;
    match command {
        a::DIMENSION => Some(Mode::Dimension),
        a::WALL_DIMENSION => Some(Mode::WallDimension),
        a::TEXT => Some(Mode::Text),
        a::TAG => Some(Mode::Tag),
        a::SPOT => Some(Mode::SpotElevation),
        a::ANGLE_DIMENSION => Some(Mode::AngleDimension),
        a::RADIUS_DIMENSION => Some(Mode::RadiusDimension),
        a::DIAMETER_DIMENSION => Some(Mode::DiameterDimension),
        a::ARC_DIMENSION => Some(Mode::ArcLengthDimension),
        a::CHAIN_DIMENSION => Some(Mode::ChainDimension),
        a::BASELINE_DIMENSION => Some(Mode::BaselineDimension),
        a::ORDINATE_DIMENSION => Some(Mode::OrdinateDimension),
        _ => None,
    }
}

impl WallInteraction {
    /// Runs the annotation tool step `f` with the pieces the context gives.
    fn with_annotate<T>(
        &mut self,
        cx: &InteractionContext<'_>,
        f: impl FnOnce(
            &mut crate::annotation_tool::AnnotationTool,
            &Env<'_>,
            &mut dyn FnMut(Invocation) -> Result<arc_command::Outcome>,
        ) -> Result<T>,
    ) -> Result<Option<T>> {
        let (Some(registry), Ok(document)) = (self.registry.as_ref(), cx.document()) else {
            return Ok(None);
        };
        if cx.read_only() {
            return Ok(None);
        }
        self.seed = self.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let session = Self::session(cx);
        let env = Env {
            registry,
            document,
            session: &session,
            selection: cx.selection(),
            seed: mixed(self.seed),
        };
        f(&mut self.annotate, &env, &mut |invocation| {
            invoke_in_folder(cx, registry, invocation)
        })
        .map(Some)
    }

    /// The prompt of the annotation tool.
    fn annotate_prompt(&self) -> Option<arc_command::prompt::Prompt> {
        use crate::annotation_tool::Mode;
        use arc_command::prompt::{Accept, PointDims, Prompt};
        let mode = self.annotate.mode()?;
        let point = |key: &str, id: &str| {
            Prompt::new(
                key,
                id,
                Accept::Point {
                    dims: PointDims::Two,
                },
            )
        };
        let pick = |id: &str, types: &[&str]| {
            Prompt::new(
                "pick-0",
                id,
                Accept::Pick {
                    types: types.iter().map(|t| (*t).to_owned()).collect(),
                },
            )
        };
        Some(match mode {
            Mode::Dimension => match self.annotate.anchors().len() {
                0 => point("point-0", "ab-prompt-annotation-dimension-first"),
                1 => point("point-1", "ab-prompt-annotation-dimension-second"),
                _ => point("point-2", "ab-prompt-annotation-dimension-line"),
            },
            Mode::ChainDimension | Mode::BaselineDimension | Mode::OrdinateDimension => {
                match self.annotate.anchors().len() {
                    0 => point("point-0", "ab-prompt-annotation-dimension-first"),
                    1 => point("point-1", "ab-prompt-annotation-dimension-second"),
                    _ => point("point-2", crate::chrome::running_prompt()),
                }
            }
            Mode::WallDimension => pick(
                "ab-prompt-annotation-wall",
                &[archbuilder_model::types::WALL],
            ),
            Mode::Tag => pick(
                "ab-prompt-annotation-tag",
                archbuilder_model::annotation::TAGGABLE,
            ),
            Mode::Text if self.annotate.awaiting_text() => Prompt::new(
                "text-1",
                "ab-prompt-annotation-text-body",
                Accept::Text {
                    min_chars: 1,
                    max_chars: Some(4000),
                },
            ),
            Mode::Text => point("point-0", "ab-prompt-annotation-text-point"),
            Mode::SpotElevation => point("point-0", crate::chrome::spot_prompt()),
            Mode::AngleDimension
            | Mode::RadiusDimension
            | Mode::DiameterDimension
            | Mode::ArcLengthDimension => {
                let picked = self.annotate.anchors().len();
                if mode.walls().is_some_and(|n| picked >= n) {
                    point("point-2", "ab-prompt-annotation-dimension-line")
                } else {
                    let [first, second, arc] = crate::chrome::wall_prompts();
                    let id = match (mode, picked) {
                        (Mode::AngleDimension, 0) => first,
                        (Mode::AngleDimension, _) => second,
                        _ => arc,
                    };
                    pick(id, &[archbuilder_model::types::WALL])
                }
            }
        })
    }

    /// The text typed for a note whose point was clicked; a refusal is said and the tool waits.
    fn annotate_text(&mut self, cx: &InteractionContext<'_>, text: &str) -> Result<()> {
        let toward = self.cursor;
        if let Err(error) =
            self.with_annotate(cx, |tool, env, run| tool.type_line(env, run, text, toward))
        {
            self.notice_error(cx, &error);
        }
        Ok(())
    }

    /// The pointer on the plane of a section or elevation, for its annotations: the running tool,
    /// else a drag of one of them (a click selects it). `None` when the event is not for them.
    fn side_annotate(&mut self, cx: &InteractionContext<'_>, event: &PointerEvent) -> Option<bool> {
        let at = self.side_point?;
        let snapshot = cx.document().ok()?.snapshot();
        let view = crate::plan_state::model_in(cx.tab(), &snapshot)?;
        let p = crate::annotation_view::Side::of(&snapshot, view)?.drawn(at);
        // The event with its point in the coordinates of the drawing.
        let drawn = PointerEvent {
            model: Some(Point3::new(p[0], p[1], 0.0)),
            ..*event
        };
        if let Some(ppu) = event.pixels_per_unit.filter(|p| *p > 0.0) {
            self.ppu = ppu;
            self.image_height = ppu * visible_height(cx.camera());
        }
        if self.annotate.mode().is_some() {
            self.annotate.set_view(Some(view));
            return Some(self.annotate_pointer(cx, &drawn));
        }
        if self.stairs.running() && SIDE_PATHS.contains(&self.stairs.command()) {
            return Some(self.side_path(cx, &drawn, view));
        }
        let still = (event.kind == PointerKind::Release)
            .then_some(self.annotate_drag)
            .flatten()
            .filter(|(.., press)| press.is_some_and(|press| !beyond_click(press, event.pixel)))
            .map(|(id, ..)| id);
        let taken = self.annotate_drag_pointer(cx, &drawn, Some(view))?;
        if let Some(id) = still {
            cx.ask(band::select(&[id], "replace", "click"));
        }
        Some(taken)
    }

    /// The pointer while a detail item is drawn in the section or elevation `view`: it takes the
    /// corners of the drawing, sills, heads and levels, and what is level with or over the last
    /// point.
    fn side_path(
        &mut self,
        cx: &InteractionContext<'_>,
        event: &PointerEvent,
        view: ObjectId,
    ) -> bool {
        let (Some(model), Ok(document)) = (event.model, cx.document()) else {
            return false;
        };
        let snapshot = document.snapshot();
        let Some(side) = crate::annotation_view::Side::of(&snapshot, view) else {
            return false;
        };
        let mut at = [model.x, model.y];
        if self.habits.snap_on && !event.modifiers.alt {
            let reach = PICK_PIXELS / self.ppu.max(1.0e-6);
            let corner = spatial::get(&snapshot, view)
                .and_then(|object| {
                    archbuilder_model::plan::build_vertical(
                        &snapshot,
                        &object,
                        &crate::plan_state::filter(view),
                        &arc_base::Cancel::new(),
                    )
                })
                .and_then(|d| archbuilder_model::plan::corner_near(&d, at, reach));
            at = corner.unwrap_or_else(|| {
                let mut at =
                    archbuilder_model::annotation::side_snap(&snapshot, view, at, reach).at;
                if let Some(last) = self.stairs.points().last() {
                    for k in 0..2 {
                        if (at[k] - last[k]).abs() <= reach {
                            at[k] = last[k];
                        }
                    }
                }
                at
            });
        }
        self.cursor = Some(at);
        match event.kind {
            PointerKind::Move => {
                let r = 0.4 * PICK_PIXELS / self.ppu.max(1.0e-6);
                let mut lines = vec![vec![
                    [at[0] - r, at[1] - r],
                    [at[0] + r, at[1] - r],
                    [at[0] + r, at[1] + r],
                    [at[0] - r, at[1] + r],
                    [at[0] - r, at[1] - r],
                ]];
                lines.extend(
                    self.stairs
                        .sketch(&snapshot, at)
                        .map_or_else(Vec::new, |s| s.lines),
                );
                self.stair_ghost = lines
                    .iter()
                    .map(|line| ProductOverlay::Path {
                        points: line.iter().map(|p| side.model(*p)).collect(),
                        dashed: true,
                    })
                    .collect();
                false
            }
            PointerKind::Click if event.button == Some(PointerButton::Primary) => {
                let ran = self.with_stairs(cx, |tool, env, run| tool.click(env, run, at));
                if let Some(error) = ran.err().or_else(|| self.stairs.take_error()) {
                    self.notice_error(cx, &error);
                }
                self.stair_ghost.clear();
                true
            }
            _ => false,
        }
    }

    /// The pointer while the annotation tool runs: it highlights what a click would take, a click
    /// takes it, and the dimension tool draws the line the third click would place.
    fn annotate_pointer(&mut self, cx: &InteractionContext<'_>, event: &PointerEvent) -> bool {
        let (Some(model), Ok(document)) = (event.model, cx.document()) else {
            return false;
        };
        let snapshot = document.snapshot();
        let at = [model.x, model.y];
        self.cursor = Some(at);
        let ppu = (self.ppu > 0.0).then_some(self.ppu);
        let aperture = PICK_PIXELS / ppu.unwrap_or(20.0);
        let unseen = self.unseen(cx);
        self.annotate.set_unseen(unseen);
        match event.kind {
            PointerKind::Move => {
                let z = self
                    .habits
                    .plan
                    .and_then(|v| crate::annotation_view::height_of(&snapshot, v))
                    .unwrap_or(0.0);
                let side = self
                    .annotate
                    .side_view(&snapshot)
                    .and_then(|v| crate::annotation_view::Side::of(&snapshot, v));
                let at3 =
                    |p: [f64; 2]| side.map_or_else(|| Point3::new(p[0], p[1], z), |s| s.model(p));
                let mut out = Vec::new();
                if let Some(hit) = self.annotate.hover(&snapshot, at, aperture, ppu) {
                    if hit.outline.len() >= 2 {
                        out.push(ProductOverlay::Path {
                            points: hit.outline.iter().map(|p| at3(*p)).collect(),
                            dashed: true,
                        });
                    }
                    let (p, r) = (hit.anchor.at, aperture);
                    out.push(ProductOverlay::Path {
                        points: [[r, 0.0], [0.0, r], [-r, 0.0], [0.0, -r], [r, 0.0]]
                            .iter()
                            .map(|d| at3([p[0] + d[0], p[1] + d[1]]))
                            .collect(),
                        dashed: false,
                    });
                }
                let running = self.annotate.running(&snapshot, at);
                let shown = self.annotate.side_view(&snapshot).or(self.habits.plan);
                match self.annotate.anchors() {
                    _ if running.is_some() => {
                        if let Some((view, a)) = shown.zip(running) {
                            // The dimension is not stored yet, so it borrows the view's identifier.
                            out.extend(crate::annotation_view::changed_overlays(
                                &snapshot,
                                view,
                                view,
                                a,
                                cx.decimal_separator(),
                            ));
                        }
                    }
                    [a] => out.push(ProductOverlay::Path {
                        points: vec![at3(a.at), at3(at)],
                        dashed: true,
                    }),
                    [a, b] => {
                        let placed = if side.is_some() {
                            crate::annotation_tool::side_placement(a.at, b.at, at)
                        } else {
                            crate::annotation_tool::placement(a.at, b.at, at)
                        };
                        let r = crate::annotation_tool::rubber_of(a.at, b.at, placed);
                        for e in r.extensions {
                            out.push(ProductOverlay::Path {
                                points: e.iter().map(|p| at3(*p)).collect(),
                                dashed: true,
                            });
                        }
                        let [from, to] = r.line;
                        out.push(ProductOverlay::Line {
                            from: at3(from),
                            to: at3(to),
                        });
                        out.push(ProductOverlay::Label {
                            at: at3([(from[0] + to[0]) / 2.0, (from[1] + to[1]) / 2.0]),
                            text: format!("{:.3} m", r.length),
                        });
                    }
                    _ => {}
                }
                self.annotate_hover = out;
                false
            }
            PointerKind::Click if event.button == Some(PointerButton::Primary) => {
                let made = self
                    .with_annotate(cx, |tool, env, run| tool.click(env, run, at, aperture, ppu));
                if let Err(error) = made {
                    self.notice_error(cx, &error);
                }
                self.annotate_hover.clear();
                true
            }
            _ => false,
        }
    }

    /// Dragging an annotation of the plan view shown: a press on its line or text starts, the
    /// release moves it with one `archbuilder.annotation.set`.
    fn annotate_drag_pointer(
        &mut self,
        cx: &InteractionContext<'_>,
        event: &PointerEvent,
        view: Option<ObjectId>,
    ) -> Option<bool> {
        let (view, model, Ok(document)) = (view?, event.model?, cx.document()) else {
            return None;
        };
        let at = [model.x, model.y];
        match event.kind {
            PointerKind::Click => std::mem::take(&mut self.annotate_clicked).then_some(true),
            PointerKind::Press if event.button == Some(PointerButton::Primary) => {
                self.annotate_clicked = false;
                let aperture = PICK_PIXELS / self.ppu.max(1.0e-6);
                let snapshot = document.snapshot();
                // An end of a selected dimension comes before the dimension as a whole.
                let end = crate::annotation_tool::ends(&snapshot, view, cx.selection())
                    .into_iter()
                    .map(|(id, k, p)| ((p[0] - at[0]).hypot(p[1] - at[1]), id, k))
                    .filter(|(d, ..)| self.habits.plan == Some(view) && *d <= aperture)
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                self.annotate_end = end.map(|(.., k)| k);
                let id = match end {
                    Some((_, id, _)) => id,
                    None => crate::annotation_tool::annotation_at(&snapshot, view, at, aperture)?,
                };
                self.annotate_drag = Some((id, at, Some(event.pixel)));
                Some(true)
            }
            PointerKind::Move => {
                let drag = self.annotate_drag.as_mut()?;
                if drag
                    .2
                    .is_some_and(|press| !beyond_click(press, event.pixel))
                {
                    return Some(true);
                }
                drag.2 = None;
                let (id, from) = (drag.0, drag.1);
                if let Some(index) = self.annotate_end {
                    self.annotate_hover = self.end_preview(cx, view, id, index, at);
                    return Some(true);
                }
                // The annotation is drawn where the release would leave it.
                self.annotate_hover = crate::annotation_view::drag_overlays(
                    &document.snapshot(),
                    view,
                    id,
                    from,
                    at,
                    cx.decimal_separator(),
                );
                Some(true)
            }
            PointerKind::Release => {
                let (id, from, press) = self.annotate_drag.take()?;
                self.annotate_hover.clear();
                // A click with a slight movement moves nothing (editing behavior 3.3).
                let moved = press.is_none_or(|press| beyond_click(press, event.pixel));
                if let Some(index) = self.annotate_end.take() {
                    // A drag back to the pixel of the press is followed by a click too.
                    self.annotate_clicked = true;
                    if moved && let Some((_, params)) = self.end_hit(cx, id, index, at) {
                        let mut invocation = Invocation::new(REATTACH, params);
                        invocation.seed = self.next_seed();
                        if let Err(error) = cx.invoke(invocation) {
                            self.notice_error(cx, &error);
                        }
                    }
                } else if moved
                    && let Err(error) = self.with_annotate(cx, |_, env, run| {
                        crate::annotation_tool::drag(env, run, id, from, at)
                    })
                {
                    self.notice_error(cx, &error);
                }
                Some(true)
            }
            _ => None,
        }
    }

    /// The dimension `id` with its end `index` on the reference under `at`, and the command that
    /// puts it there.
    fn end_hit(
        &self,
        cx: &InteractionContext<'_>,
        id: ObjectId,
        index: usize,
        at: [f64; 2],
    ) -> Option<(archbuilder_model::annotation::Annotation, serde_json::Value)> {
        let snapshot = cx.document().ok()?.snapshot();
        let ppu = self.ppu.max(1.0e-6);
        let mode = crate::annotation_tool::Mode::Dimension;
        let unseen = self.unseen(cx);
        let aperture = PICK_PIXELS / ppu;
        let hit = crate::annotation_tool::hover(&snapshot, mode, at, aperture, Some(ppu), &unseen)?;
        crate::annotation_tool::reattached(&snapshot, id, index, &hit)
    }

    /// The dimension as the release of a dragged end would leave it; nothing over no reference.
    fn end_preview(
        &self,
        cx: &InteractionContext<'_>,
        view: ObjectId,
        id: ObjectId,
        index: usize,
        at: [f64; 2],
    ) -> Vec<ProductOverlay> {
        let (Some((moved, _)), Ok(document)) = (self.end_hit(cx, id, index, at), cx.document())
        else {
            return Vec::new();
        };
        crate::annotation_view::changed_overlays(
            &document.snapshot(),
            view,
            id,
            moved,
            cx.decimal_separator(),
        )
    }

    /// The pointer while the room tool runs: it outlines the region under it, a click places a
    /// room there, a secondary click opens the context menu.
    fn room_pointer(&mut self, cx: &InteractionContext<'_>, event: &PointerEvent) -> bool {
        let Some(storey) = self.rooms.storey() else {
            return false;
        };
        let at = event.model.map(|m| [m.x, m.y]);
        if let Some(at) = at {
            self.cursor = Some(at);
        }
        match event.kind {
            PointerKind::Move => {
                self.room_hover = match (at, cx.document()) {
                    (Some(at), Ok(document)) => {
                        let snapshot = document.snapshot();
                        let z = spatial::get(&snapshot, storey)
                            .map_or(0.0, |s| spatial::storey_elevation(&snapshot, &s));
                        let walls = archbuilder_model::floor::room_walls(&snapshot, storey);
                        archbuilder_model::room::footprints(&walls, &[at])
                            .into_iter()
                            .filter(|f| !f.polygon.is_empty())
                            .map(|f| ProductOverlay::Path {
                                points: f
                                    .polygon
                                    .iter()
                                    .chain(f.polygon.first())
                                    .map(|p| Point3::new(p[0], p[1], z))
                                    .collect(),
                                dashed: true,
                            })
                            .collect()
                    }
                    _ => Vec::new(),
                };
                false
            }
            PointerKind::Click if event.button == Some(PointerButton::Primary) => {
                if let Some(at) = at {
                    let ran = self.with_rooms(cx, |tool, env, run| tool.click(env, run, at));
                    if let Some(error) = ran.err().or_else(|| self.rooms.take_error()) {
                        self.notice_error(cx, &error);
                    }
                }
                true
            }
            _ => false,
        }
    }

    /// The pointer while the stair tool runs: it snaps like the floor sketch (wall corners and
    /// ends, tracking lines, the grid); once the start is given it draws the stair the pointer
    /// would make; a click is the next point.
    fn stair_pointer(&mut self, cx: &InteractionContext<'_>, event: &PointerEvent) -> bool {
        let Some((storey, z)) = self.stairs.storey() else {
            return false;
        };
        let Ok(document) = cx.document() else {
            return false;
        };
        let snapshot = document.snapshot();
        let mut scene = scene_at(&snapshot, storey, &self.unseen(cx), event);
        let centers = self.room_centers(cx, storey);
        scene.ends = vec![[0.0, 0.0]];
        let from = self.stairs.line().base_point().map(|p| [p.x, p.y]);
        let tracked = self.tracked(from);
        // What stands on a roof goes where the roof is clicked in the 3D view, not where the
        // view ray meets the level.
        let on_roof = event.kind == PointerKind::Click
            && cx.camera().forward().z >= -0.98
            && [
                archbuilder_commands::roof_parts::DORMER_CREATE,
                archbuilder_commands::roof_parts::SKYLIGHT_CREATE,
            ]
            .contains(&self.stairs.command());
        let model = event.model.map(|m| {
            let seen = on_roof.then(|| self.first_seen(cx, &snapshot, m)).flatten();
            seen.map_or(m, |(_, p)| Point3::new(p[0], p[1], m.z))
        });
        let hit = model.and_then(|m| {
            let mut input = self.snap_input(&scene, [m.x, m.y], event, from, &centers, &tracked);
            input.axis_end = false;
            crate::snap::snap(&input)
        });
        self.took_snap(cx, hit.as_ref());
        let at = hit.map(|h| h.point);
        if let Some(at) = at {
            self.cursor = Some(at);
        }
        match event.kind {
            PointerKind::Move => {
                self.stair_ghost = at
                    .and_then(|at| self.stairs.preview(&snapshot, at))
                    .map(|stair| stair_ghost(&snapshot, storey, z, &stair))
                    .or_else(|| {
                        // A railing or a ramp: the path or the outline it would make.
                        at.and_then(|at| self.stairs.sketch(&snapshot, at))
                            .map(|sketch| {
                                sketch
                                    .lines
                                    .iter()
                                    .map(|line| ProductOverlay::Path {
                                        points: line
                                            .iter()
                                            .map(|p| Point3::new(p[0], p[1], z))
                                            .collect(),
                                        dashed: true,
                                    })
                                    .collect()
                            })
                    })
                    .unwrap_or_default();
                if self.stairs.command() == MEASURE
                    && let Some(at) = at
                {
                    let mut points = self.stairs.points();
                    points.push(at);
                    let points: Vec<_> = points.iter().map(|p| [p[0], p[1], 0.0]).collect();
                    let measured = archbuilder_commands::measure::Measured::of(&points);
                    if let Some(text) = self.measured_text(cx, &measured) {
                        self.stair_ghost.push(ProductOverlay::Label {
                            at: Point3::new(at[0], at[1], z),
                            text,
                        });
                    }
                }
                false
            }
            PointerKind::Click if event.button == Some(PointerButton::Primary) => {
                if let Some(at) = at
                    && !self.place_typed(cx, at)
                {
                    let ran = self.with_stairs(cx, |tool, env, run| tool.click(env, run, at));
                    if let Some(error) = ran.err().or_else(|| self.stairs.take_error()) {
                        self.notice_error(cx, &error);
                    }
                    self.stair_ghost.clear();
                }
                true
            }
            _ => false,
        }
    }

    /// The pointer while the datum tool runs: it snaps like the stair tool (wall corners and
    /// ends, tracking lines, other datums, the grid); once the first point is given it draws the
    /// line the pointer would make; a click is the next point.
    fn datum_pointer(&mut self, cx: &InteractionContext<'_>, event: &PointerEvent) -> bool {
        let Ok(document) = cx.document() else {
            return false;
        };
        let snapshot = document.snapshot();
        let storey = self
            .working_storey(&snapshot, cx.selection())
            .map(|(s, _)| s);
        let mut scene = storey
            .map(|s| scene_at(&snapshot, s, &self.unseen(cx), event))
            .unwrap_or_default();
        scene.ends = vec![[0.0, 0.0]];
        let from = self.datums.line().base_point().map(|p| [p.x, p.y]);
        let tracked = self.tracked(from);
        let hit = event.model.and_then(|m| {
            let mut input = self.snap_input(&scene, [m.x, m.y], event, from, &[], &tracked);
            input.axis_end = false;
            crate::snap::snap(&input)
        });
        self.took_snap(cx, hit.as_ref());
        let at = hit.map(|h| h.point);
        if let Some(at) = at {
            self.cursor = Some(at);
        }
        let z = storey
            .and_then(|s| spatial::get(&snapshot, s))
            .map_or(0.0, |s| spatial::storey_elevation(&snapshot, &s));
        match event.kind {
            PointerKind::Move => {
                self.datum_ghost = from
                    .zip(at)
                    .map(|(a, b)| {
                        vec![ProductOverlay::Line {
                            from: arc_base::math::Point3::new(a[0], a[1], z),
                            to: arc_base::math::Point3::new(b[0], b[1], z),
                        }]
                    })
                    .unwrap_or_default();
                false
            }
            PointerKind::Click if event.button == Some(PointerButton::Primary) => {
                if let Some(at) = at {
                    let ran = self.with_datums(cx, |tool, env, run| tool.click(env, run, at));
                    if let Some(error) = ran.err().or_else(|| self.datums.take_error()) {
                        self.notice_error(cx, &error);
                    }
                    self.datum_ghost.clear();
                }
                true
            }
            _ => false,
        }
    }

    /// Tells the room drawing what a view from above shows: the image size is learned from a
    /// pointer event (the pointer's pixel and model point fix the image's middle), the scale and
    /// middle come from the camera each time. Other views clear it.
    fn update_view(&mut self, cx: &InteractionContext<'_>, event: Option<&PointerEvent>) {
        self.plane_overlays = shown_plane(cx).map_or_else(Vec::new, |p| plane_overlays(&p));
        let camera = cx.camera();
        crate::comfort_window::seen_along(camera.forward());
        let arc_geom::Projection::Orthographic { height } = camera.projection() else {
            crate::room_view::shared().set_view(None);
            return;
        };
        if camera.forward().z >= -0.98 || height <= 0.0 {
            crate::room_view::shared().set_view(None);
            return;
        }
        let (t, r, u) = (camera.target(), camera.right(), camera.up());
        if let Some(e) = event
            && let (Some(m), Some(ppu)) = (e.model, e.pixels_per_unit)
        {
            let along = (m.x - t.x) * r.x + (m.y - t.y) * r.y;
            let (w, h) = (2.0 * (e.pixel[0] - along * ppu), height * ppu);
            if w.is_finite() && w > 0.0 && h.is_finite() && h > 0.0 {
                self.view_size = Some([w, h]);
            }
        }
        let view = self.view_size.map(|[w, h]| {
            let norm = |x: f64, y: f64| {
                let n = x.hypot(y);
                if n > 0.0 { [x / n, y / n] } else { [x, y] }
            };
            crate::room_view::ViewRect {
                center: [t.x, t.y],
                right: norm(r.x, r.y),
                up: norm(u.x, u.y),
                ppu: h / height,
                size: [w, h],
            }
        });
        crate::room_view::shared().set_view(view);
    }

    /// Whether the viewport shows elements away from their place.
    fn apart(&self) -> bool {
        self.habits.shown_3d.is_some() && crate::view_tint::displaced()
    }

    /// With no tool running: in a view from above one ordered list ([`Picker`]) decides what the
    /// hover outlines and what a click selects; in other views a click picks the door or window
    /// first and the rest is left to the viewport.
    fn pick_idle(&mut self, cx: &InteractionContext<'_>, event: &PointerEvent) -> bool {
        // The viewport knows where it draws the elements of a building taken apart.
        if self.apart() {
            self.pick_hover.clear();
            return false;
        }
        if cx.camera().forward().z >= -0.98 {
            self.pick_hover.clear();
            return self.pick_insert(cx, event);
        }
        let (Some(model), Ok(document)) = (event.model, cx.document()) else {
            self.pick_hover.clear();
            return false;
        };
        let snapshot = document.snapshot();
        let aperture = event
            .pixels_per_unit
            .filter(|p| *p > 0.0)
            .map_or(0.05, |p| PICK_PIXELS / p);
        // In a plan view only what its drawing has under the pointer is a candidate.
        // While the drawing is still being built after an edit, nothing is under the pointer.
        let hits = self.habits.plan.map(|view| {
            crate::plan_state::hits(&snapshot, view, [model.x, model.y], aperture)
                .map(|hits| (*hits).clone())
                .unwrap_or_default()
        });
        self.picker.set_view_hits(hits);
        // A dimension, note or tag under the pointer comes before everything under it.
        self.picker
            .set_annotation(self.habits.plan.and_then(|view| {
                crate::annotation_tool::annotation_at(&snapshot, view, [model.x, model.y], aperture)
            }));
        let vis = &self.habits.vis;
        let target = self.picker.target(
            &snapshot,
            &crate::picker::Probe {
                pixel: event.pixel,
                at: [model.x, model.y],
                aperture,
                ray: view_ray(cx, model),
                now: std::time::Instant::now(),
                shown: &|id| vis.shows(&snapshot, id),
            },
        );
        match event.kind {
            PointerKind::Move => {
                let plan = self.habits.plan;
                self.pick_hover = target
                    .as_ref()
                    .map(|t| {
                        // A plan view outlines what its drawing shows of the element, in the
                        // color of a hover; only a selected area is tinted.
                        if let Some(view) = plan {
                            let mut hover = plan_highlight(&snapshot, view, &[t.id]);
                            hover.retain(|o| !matches!(o, ProductOverlay::Fill { .. }));
                            return hover;
                        }
                        self.picker
                            .outline(&snapshot, t.id)
                            .into_iter()
                            .map(|loop_| ProductOverlay::Path {
                                points: loop_
                                    .iter()
                                    .map(|p| Point3::new(p[0], p[1], p[2]))
                                    .collect(),
                                dashed: false,
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                // The viewport knows a plan as one object: over a picture under it, it would light
                // up the whole drawing.
                target.is_some() || plan.is_some()
            }
            PointerKind::Click if event.button == Some(PointerButton::Primary) => {
                let Some(target) = target else {
                    if self.habits.plan.is_none() {
                        return false;
                    }
                    let mode = self.pick_mode(event);
                    if mode == "replace" && !cx.selection().is_empty() {
                        cx.ask(habits::select_intent(&[], mode));
                    }
                    return true;
                };
                self.picker
                    .commit(&snapshot, event.pixel, &target, std::time::Instant::now());
                // The outline shows what a click would pick; after one it waits for the next move.
                self.pick_hover.clear();
                let mode = self.pick_mode(event);
                let mut intent = Intent::new(archbuilder_commands::structure::OBJECT_SELECT);
                intent.params = serde_json::json!({
                    "objects": [target.id.to_string()], "mode": mode, "gesture": "click"
                })
                .as_object()
                .cloned()
                .unwrap_or_default();
                cx.ask(intent);
                true
            }
            // A secondary press on an object that is not selected selects it, so the menu that
            // opens is the menu of what is under the pointer (the viewport reports no click of
            // this button).
            PointerKind::Press if event.button == Some(PointerButton::Secondary) => {
                if let Some(t) = target.filter(|t| !cx.selection().contains(&t.id)) {
                    cx.ask(habits::select_intent(&[t.id], "replace"));
                }
                false
            }
            _ => false,
        }
    }

    /// The pointer while the floor tool runs. In the sketch mode it snaps like the wall tool (to
    /// wall corners and ends, the points of the sketch, tracking lines and the grid) and a click
    /// is the next point; in the walls mode it outlines what a click would pick and a click picks.
    fn floor_pointer(&mut self, cx: &InteractionContext<'_>, event: &PointerEvent) -> bool {
        let Some(state) = self.floors.state().cloned() else {
            return false;
        };
        let (sketch, points) = self.floors.progress();
        let walls = cx
            .document()
            .map(|d| {
                let snapshot = d.snapshot();
                let storey = self.floors.walls_storey(&snapshot, state.storey);
                archbuilder_model::floor::storey_walls(&snapshot, storey)
            })
            .unwrap_or_default();
        let at = if sketch {
            let mut scene = cx
                .document()
                .map(|d| {
                    let unseen = self.unseen(cx);
                    scene_at(&d.snapshot(), state.storey, &unseen, event)
                })
                .unwrap_or_default();
            let centers = self.room_centers(cx, state.storey);
            scene.ends = vec![[0.0, 0.0]];
            scene.ends.extend(points.iter().copied());
            let tracked = self.tracked(points.first().copied());
            let hit = event.model.and_then(|m| {
                let from = points.last().copied();
                let mut input =
                    self.snap_input(&scene, [m.x, m.y], event, from, &centers, &tracked);
                input.axis_end = false;
                crate::snap::snap(&input)
            });
            self.took_snap(cx, hit.as_ref());
            hit.map(|h| h.point)
        } else {
            self.took_snap(cx, None);
            event.model.map(|m| [m.x, m.y])
        };
        if let Some(at) = at {
            self.cursor = Some(at);
        }
        match event.kind {
            PointerKind::Move => {
                self.floor_hover = match (sketch, at) {
                    (false, Some(at)) => {
                        let whole = self.floors.whole();
                        Self::pick_outline(&walls, &points, at, state.elevation, whole)
                    }
                    _ => Vec::new(),
                };
                false
            }
            PointerKind::Click if event.button == Some(PointerButton::Primary) => {
                if let Some(at) = at
                    && !self.place_typed(cx, at)
                {
                    let ran = self.with_floors(cx, |tool, env, run| tool.click(env, run, at));
                    if let Some(error) = ran.err().or_else(|| self.floors.take_error()) {
                        self.notice_error(cx, &error);
                    }
                }
                true
            }
            _ => false,
        }
    }

    /// The outline of what a click at `at` would pick: the wall under it, or the loop around it
    /// (around the building when `whole`).
    fn pick_outline(
        walls: &[(ObjectId, archbuilder_model::wall::Wall)],
        picked: &[[f64; 2]],
        at: [f64; 2],
        z: f64,
        whole: bool,
    ) -> Vec<ProductOverlay> {
        use archbuilder_model::floor::{Face, loop_around, outline_around};
        let path = |points: &[[f64; 2]]| ProductOverlay::Path {
            points: points
                .iter()
                .chain(points.first())
                .map(|p| Point3::new(p[0], p[1], z))
                .collect(),
            dashed: true,
        };
        let by_id = |id: ObjectId| walls.iter().find(|(w, _)| *w == id).map(|(_, w)| *w);
        let mut out: Vec<ProductOverlay> = picked
            .iter()
            .filter_map(|p| archbuilder_model::floor::wall_at(walls, *p).and_then(by_id))
            .map(|w| path(&w.plain_footprint()))
            .collect();
        if let Some(wall) = archbuilder_model::floor::wall_at(walls, at).and_then(by_id) {
            out.push(path(&wall.plain_footprint()));
        } else if picked.is_empty()
            && let Some(ids) = whole
                .then(|| outline_around(walls, at))
                .flatten()
                .or_else(|| loop_around(walls, at))
        {
            let face = if whole {
                Face::Exterior
            } else {
                Face::Interior
            };
            let chain: Vec<_> = ids
                .iter()
                .filter_map(|id| walls.iter().find(|(w, _)| w == id).copied())
                .collect();
            if let Ok(vertices) = archbuilder_model::floor::vertices_of_walls(&chain, face, 0.0) {
                let points: Vec<[f64; 2]> = vertices.iter().map(|v| v.point).collect();
                out.push(path(&points));
            }
        }
        out
    }

    /// The overlays of the floor tool: the outline of what a click would pick, and the sketch with
    /// its rubber band.
    fn floor_overlays(&self) -> Vec<ProductOverlay> {
        // A command that lists points, given a shape: room separation lines.
        if self.stairs.running()
            && !self.stairs.band_off()
            && let Some((_, z)) = self.stairs.storey()
            && let Some(session) = self.stairs.line().active()
            && let Some((word, sides, Some(a))) =
                outline::given(session.answers().iter().map(|a| &a.input))
        {
            return self.shape_ghost(word, sides, a, z);
        }
        let (Some(state), true) = (self.floors.state(), self.floors.running()) else {
            return Vec::new();
        };
        let (sketch, points) = self.floors.progress();
        let mut out = self.floor_hover.clone();
        if let Some((word, sides, first)) = self.floors.shape() {
            if let Some(a) = first.filter(|_| !self.floors.band_off()) {
                out.extend(self.shape_ghost(word, sides, a, state.elevation));
            }
        } else if sketch && !points.is_empty() {
            let z = state.elevation;
            let mut line: Vec<Point3> = points.iter().map(|p| Point3::new(p[0], p[1], z)).collect();
            if let Some(c) = self.cursor.filter(|_| !self.floors.band_off()) {
                line.push(Point3::new(c[0], c[1], z));
                if points.len() >= 2 {
                    line.push(Point3::new(points[0][0], points[0][1], z));
                }
            }
            out.push(ProductOverlay::Path {
                points: line,
                dashed: true,
            });
        }
        out
    }
}

/// The dashed loop of a sketched shape at the elevation `z`, its arc edges as arcs.
fn outline_path(corners: &[[f64; 2]], arcs: &[[f64; 2]], z: f64) -> ProductOverlay {
    let at = |p: [f64; 2]| Point3::new(p[0], p[1], z);
    let mut points = Vec::new();
    for (k, (from, to)) in corners
        .iter()
        .zip(corners.iter().cycle().skip(1))
        .enumerate()
    {
        let bulge = arcs
            .iter()
            .find(|a| a[0].to_bits() == f64::from(u32::try_from(k).unwrap_or(u32::MAX)).to_bits())
            .map_or(0.0, |a| a[1]);
        let edge = flatten_edge(*from, *to, bulge, 0.02);
        points.extend(edge.into_iter().map(at));
    }
    points.extend(corners.first().copied().map(at));
    ProductOverlay::Path {
        points,
        dashed: true,
    }
}

/// The dashed outline and riser lines of the stair the stair tool would make on `storey`, at the
/// elevation `z` of its level.
fn stair_ghost(
    snapshot: &arc_doc::Snapshot,
    storey: ObjectId,
    z: f64,
    stair: &archbuilder_model::stair::Stair,
) -> Vec<ProductOverlay> {
    let Some(height) = spatial::get(snapshot, storey)
        .and_then(|s| spatial::level_above(snapshot, &s))
        .and_then(|l| {
            archbuilder_model::types::meters(&l.values, archbuilder_model::types::level::ELEVATION)
        })
        .map(|top| top - z)
    else {
        return Vec::new();
    };
    let Ok(layout) = archbuilder_model::stair::Layout::new(stair, height) else {
        return Vec::new();
    };
    let plan = layout.plan(archbuilder_model::stair::CUT_HEIGHT);
    let path = |points: Vec<[f64; 2]>| ProductOverlay::Path {
        points: points.iter().map(|p| Point3::new(p[0], p[1], z)).collect(),
        dashed: true,
    };
    let mut out: Vec<ProductOverlay> = plan
        .outline
        .iter()
        .map(|r| path(r.iter().chain(r.first()).copied().collect()))
        .collect();
    out.extend(plan.treads.iter().map(|(pair, _)| path(pair.to_vec())));
    out.push(path(plan.walk.clone()));
    out.push(path(plan.arrow.to_vec()));
    out
}

/// The warnings the history says when a change brings them, as it says them: the stair warnings
/// and the ceilings that leave their range.
fn changed_warnings(
    snapshot: &arc_doc::Snapshot,
    localizer: &arc_app::locale::Localizer,
) -> Vec<String> {
    spatial::objects(snapshot, archbuilder_model::types::STAIR)
        .iter()
        .take(200)
        .flat_map(|o| archbuilder_model::validate::stair_warnings(snapshot, o))
        .chain(archbuilder_model::validate::ceiling_range_findings(
            snapshot,
        ))
        .map(|e| localizer.format_error(&e).text)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{MAX_NOTICES, export_base, export_line, push_bounded};

    /// The tool names the storey of the plan to a command it repeats; one that does not know the
    /// parameter would refuse every drawing at its last click.
    #[test]
    fn a_repeated_command_takes_a_storey_or_is_known_to_take_none() {
        let registry = archbuilder_commands::registry().unwrap();
        for command in super::REPEATED {
            if command == super::MEASURE {
                continue;
            }
            let schema = registry.get(command).unwrap().params_schema();
            assert_eq!(
                schema.pointer("/properties/storey").is_none(),
                super::NO_STOREY.contains(&command),
                "{command}"
            );
        }
    }

    #[test]
    fn a_drag_at_the_edge_pans_the_view_towards_it() {
        let size = [800.0, 600.0];
        assert_eq!(super::edge_pan([400.0, 300.0], size), [0.0, 0.0]);
        assert_eq!(super::edge_pan([10.0, 590.0], size), [-8.0, -8.0]);
        // Past the edge too, and not at all in a view not yet measured.
        assert_eq!(super::edge_pan([900.0, -5.0], size), [8.0, 8.0]);
        assert_eq!(super::edge_pan([0.0, 0.0], [0.0, 0.0]), [0.0, 0.0]);
    }

    #[test]
    fn a27_a28_pointer_sizes_are_logical_and_alt_gr_is_no_modifier() {
        use arc_ui::egui::Modifiers;
        let event = arc_ui::PointerEvent {
            kind: arc_ui::PointerKind::Move,
            button: None,
            modifiers: Modifiers {
                alt: true,
                ctrl: true,
                command: true,
                shift: true,
                ..Modifiers::NONE
            },
            pixel: [200.0, 100.0],
            model: None,
            pixels_per_unit: Some(80.0),
        };
        let seen = super::logical(&event, 2.0);
        assert_eq!(
            (seen.pixel, seen.pixels_per_unit),
            ([100.0, 50.0], Some(40.0))
        );
        assert_eq!(seen.modifiers, Modifiers::SHIFT);
    }

    #[test]
    fn notices_accumulate_in_order_and_the_oldest_go_beyond_the_bound() {
        let (mut notices, mut first) = (Vec::new(), 0);
        for n in 0..5 {
            push_bounded(&mut notices, &mut first, n.to_string());
        }
        // An export notice is still there after later lines, in order.
        assert_eq!(notices, ["0", "1", "2", "3", "4"]);
        for n in 5..MAX_NOTICES + 10 {
            push_bounded(&mut notices, &mut first, n.to_string());
        }
        assert_eq!((notices.len(), first), (MAX_NOTICES, 10));
        assert_eq!(notices.first().map(String::as_str), Some("10"));
    }
    use std::path::Path;

    #[test]
    fn the_words_of_the_railing_and_ramp_tools_start_them() {
        use archbuilder_commands::circulation::{RAILING_CREATE, RAMP_CREATE};
        for (word, command) in [
            ("railing", RAILING_CREATE),
            ("Korkuluk", RAILING_CREATE),
            ("ramp", RAMP_CREATE),
            ("RAMPA", RAMP_CREATE),
        ] {
            let intent = super::habits::typed_word(word).unwrap();
            assert_eq!(intent.command, command, "{word}");
            assert!(intent.params.is_empty());
        }
        assert!(super::habits::typed_word("railing 3").is_none());
    }

    #[test]
    fn every_typed_word_of_the_command_tabs_is_a_command_of_the_line() {
        for word in crate::chrome::TYPED_WORDS {
            assert!(super::habits::typed_word(word).is_some(), "{word}");
        }
    }

    #[test]
    fn a_level_change_that_puts_a_ceiling_through_the_slab_is_said_in_the_history() {
        use arc_command::{Invocation, Invoker, Permission, Session, Surface};
        use archbuilder_model::spatial;
        use archbuilder_model::types::{FLOOR, STOREY};
        use serde_json::json;

        let document = arc_doc::Document::open(
            arc_doc::Snapshot::empty(std::sync::Arc::new(archbuilder_commands::types().unwrap())),
            std::sync::Arc::new(arc_doc::graph::Evaluators::new()),
            arc_doc::DocumentConfig {
                workers: 0,
                ..arc_doc::DocumentConfig::default()
            },
        )
        .unwrap();
        archbuilder_commands::install(&document);
        let registry = archbuilder_commands::registry().unwrap();
        let session = Session::new(Surface::CommandLine, [Permission::Read, Permission::Edit]);
        let run = |command: &str, params: serde_json::Value| {
            let invocation = Invocation {
                seed: 7,
                ..Invocation::new(command, params)
            };
            Invoker::new(&registry)
                .invoke(&document, &session, invocation)
                .unwrap()
                .value
        };
        run("archbuilder.project.new", json!({}));
        let s = document.snapshot();
        let mut storeys: Vec<_> = spatial::objects(&s, STOREY)
            .iter()
            .map(|o| (spatial::storey_elevation(&s, o), o.id))
            .collect();
        storeys.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (ground, upper) = (storeys[0].1.to_string(), storeys[1].1.to_string());
        let c = [[0.0, 0.0], [0.0, 6.0], [10.0, 6.0], [10.0, 0.0]];
        for storey in [&ground, &upper] {
            for k in 0..4 {
                run(
                    "archbuilder.wall.create",
                    json!({"start": c[k], "end": c[(k + 1) % 4], "height": 3.0,
                           "storey": storey}),
                );
            }
        }
        run(
            "archbuilder.floor.create",
            json!({"picks": [[5.0, 3.0]], "storey": upper}),
        );
        assert_eq!(spatial::objects(&document.snapshot(), FLOOR).len(), 1);
        run(
            "archbuilder.ceiling.create",
            json!({"storey": ground, "offset": 2.7,
                   "points": [[2.0, 1.0], [4.0, 1.0], [4.0, 5.0], [2.0, 5.0]]}),
        );
        let localizer = crate::localizer(&["en-US".to_owned()]).unwrap();
        let before = super::changed_warnings(&document.snapshot(), &localizer);
        assert!(before.is_empty(), "{before:?}");
        // The level above drops: its slab's underside passes the ceiling's top, and is accepted.
        run(
            "archbuilder.property.set",
            json!({"objects": [upper], "field": "elevation", "value": 2.85}),
        );
        let after = super::changed_warnings(&document.snapshot(), &localizer);
        assert_eq!(
            after,
            [
                "The underside of the ceiling \"\u{2068}Ceiling 1\u{2069}\" would pass through \
              \"\u{2068}Slab 1\u{2069}\" above it. Lower the ceiling or the slope."
            ]
        );
    }

    #[test]
    fn a_relative_export_path_is_taken_in_the_folder_of_the_saved_document() {
        let saved = Path::new("plans").join("house.archb");
        assert_eq!(export_base(Some(&saved)), Path::new("plans"));
        // A document never saved, or a file name alone, falls back to the documents or home folder.
        assert_eq!(
            export_base(None),
            export_base(Some(Path::new("house.archb")))
        );
    }

    #[test]
    fn the_typed_export_line_names_its_path_or_none() {
        let line = |t: &str| export_line(t);
        assert_eq!(line("archbuilder.file.export_ifc"), Some(None));
        assert_eq!(
            line("archbuilder.file.export_ifc path=/tmp/a b.ifc"),
            Some(Some("/tmp/a b.ifc".to_owned()))
        );
        assert_eq!(
            line("archbuilder.file.export_ifc  path=\"C:\\x.ifc\""),
            Some(Some("C:\\x.ifc".to_owned()))
        );
        assert_eq!(line("archbuilder.file.export_ifc path="), Some(None));
        assert_eq!(line("archbuilder.file.export_ifcx"), None);
        assert_eq!(line("wall"), None);
    }
}

#[cfg(test)]
mod frame_report {
    #[test]
    fn a_typed_picture_or_video_with_its_file_is_one_of_the_window() {
        let typed = super::picture_line("archbuilder.view.save_image path=/tmp/a b.png");
        let typed = typed.map(|i| (i.command, serde_json::Value::from(i.params)));
        let asked = |params| Some((archbuilder_io::picture::SAVE_IMAGE.to_owned(), params));
        assert_eq!(typed, asked(serde_json::json!({"path": "/tmp/a b.png"})));
        let typed = super::picture_line(
            "archbuilder.view.save_image width=640 rendering=draft path=/tmp/a.png",
        );
        let typed = typed.map(|i| (i.command, serde_json::Value::from(i.params)));
        let params = serde_json::json!({"path": "/tmp/a.png", "width": 640, "rendering": "draft"});
        assert_eq!(typed, asked(params));
        assert!(super::picture_line("archbuilder.view.save_video path=/tmp/a.avi").is_some());
        assert!(super::picture_line("archbuilder.view.save_image").is_none());
    }

    #[test]
    fn pieces_of_one_element_share_a_row_and_the_most_bent_comes_first() {
        let piece = |name: &str, moment: f64| {
            serde_json::json!({"element": name, "name": name, "moment": moment,
                "shear": 0.0, "axial": -2000.0, "deflection": 0.001})
        };
        let value = serde_json::json!({"members":
            [piece("A", 1000.0), piece("B", 5000.0), piece("A", 3000.0)]});
        assert_eq!(
            super::frame_table(&value),
            [
                "B: M 5.0 kNm, V 0.0 kN, N -2.0 kN, f 1.0 mm",
                "A: M 3.0 kNm, V 0.0 kN, N -2.0 kN, f 1.0 mm",
            ]
        );
    }
}
