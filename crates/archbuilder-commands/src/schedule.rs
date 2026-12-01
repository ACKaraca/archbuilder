//! The quantity schedule: one row per element with its base quantities, derived from the
//! document by the quantity rules of [`archbuilder_model::quantity`] — the one implementation
//! (AB-SCHED-012). `archbuilder.model.schedule` returns the rows and `archbuilder-cli inspect`
//! prints them. The rows are derived and never stored; an element whose kind has no rule (the
//! spatial structure, datums, and the voids their hosts count net) has no row.

use arc_base::Result;
use arc_command::{CommandSpec, Context, Permission, Registry, UndoBehavior};
use arc_doc::Snapshot;
use schemars::JsonSchema;
use serde::Serialize;

use archbuilder_model::element_type::{self as et, TypeKind};
use archbuilder_model::quantity;
use archbuilder_model::spatial;
use archbuilder_model::types::{self, text};

/// A message of the catalog, named by identifier.
struct MessageId {
    message_id: &'static str,
}

/// The identifier of the schedule command.
pub const SCHEDULE: &str = "archbuilder.model.schedule";

/// The label of the schedule command.
const LABEL: MessageId = MessageId {
    message_id: "ab-cmd-schedule-label",
};

/// The description of the schedule command.
const DESCRIPTION: MessageId = MessageId {
    message_id: "ab-cmd-schedule-description",
};

/// One element of the quantity schedule with its base quantities, in the model's base units
/// (meters, square meters, cubic meters). A measure the kind does not have, or the element does
/// not have yet, is `null`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Row {
    /// The element's identifier.
    pub id: String,
    /// The type key of the kind (`archbuilder.wall`).
    pub kind: String,
    /// The element's name.
    pub name: String,
    /// The element type's name; empty for the kinds without an element type.
    pub type_name: String,
    /// The linear measure: a wall's baseline, a stair's runs, a ramp's run and landings, a
    /// railing's path.
    pub length: Option<f64>,
    /// The measure across: a wall's thickness, a floor's or ceiling's thickness, a stair's or
    /// ramp's width, an opening's width.
    pub width: Option<f64>,
    /// The vertical measure: a wall's or room's height, an opening's height, a ramp's rise.
    pub height: Option<f64>,
    /// The boundary length: a floor's boundary, a room's outer loop and holes.
    pub perimeter: Option<f64>,
    /// The plan area with the voids out: a floor's holes, a room's shafts, a ceiling's openings.
    pub net_area: Option<f64>,
    /// The plan area before the voids: a floor's outer loop, a room to the wall center lines, a
    /// ceiling's raw boundary.
    pub gross_area: Option<f64>,
    /// The area of one side face, openings in: a wall's length times its height.
    pub side_area: Option<f64>,
    /// The area projected onto the plan: a roof's plan area.
    pub projected_area: Option<f64>,
    /// The volume with the voids out: a wall's openings cut, a room under its bounding surface.
    pub net_volume: Option<f64>,
    /// The volume before the voids: a wall's layers with the openings in.
    pub gross_volume: Option<f64>,
}

/// The quantity schedule of `snapshot`: one row per element of a kind that has a quantity rule,
/// the kinds in [`types::ELEMENTS`] order and, within a kind, in identifier order.
#[must_use]
pub fn rows(snapshot: &Snapshot) -> Vec<Row> {
    let mut rows = Vec::new();
    for kind in types::ELEMENTS {
        let type_kind = TypeKind::of_instance_key(kind);
        for object in spatial::objects(snapshot, kind) {
            let Some(found) = quantity::of(snapshot, &object) else {
                continue;
            };
            let type_name = type_kind
                .and_then(|k| et::type_of(snapshot, k, &object.values))
                .map(|t| et::name(&t).to_owned())
                .unwrap_or_default();
            rows.push(Row {
                id: object.id.to_string(),
                kind: kind.to_owned(),
                name: text(&object.values, 0).unwrap_or_default().to_owned(),
                type_name,
                length: found.length,
                width: found.width,
                height: found.height,
                perimeter: found.perimeter,
                net_area: found.net_area,
                gross_area: found.gross_area,
                side_area: found.side_area,
                projected_area: found.projected_area,
                net_volume: found.net_volume,
                gross_volume: found.gross_volume,
            });
        }
    }
    rows
}

/// Parameters of `archbuilder.model.schedule`: none.
#[derive(Debug, Default, serde::Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoParams {}

/// Registers `archbuilder.model.schedule` (read-only, not undoable).
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            SCHEDULE,
            LABEL.message_id,
            DESCRIPTION.message_id,
            |ctx: &mut Context<'_>, _: NoParams| Ok(rows(ctx.snapshot())),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
