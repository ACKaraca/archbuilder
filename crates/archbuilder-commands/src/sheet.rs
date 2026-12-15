//! The commands of sheets and viewports: `archbuilder.sheet.create`, `archbuilder.sheet.set`,
//! `archbuilder.sheet.delete`, `archbuilder.sheet.place_view`, `archbuilder.sheet.set_view` and
//! `archbuilder.sheet.remove_view` (AB-SHEET-001, -002, -005).
//!
//! Sheet sizes and positions on a sheet are in paper millimeters. Each command is one
//! transaction, so one undo step. A view appears in one viewport only; the detail numbers of a
//! sheet are derived from the order the viewports were placed ([`archbuilder_model::sheet`]).

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::{FieldPath, Value};
use archbuilder_model::sheet::{self, Sheet, Viewport};
use archbuilder_model::spatial;
use archbuilder_model::types::{PLAN_VIEW, SHEET, SHEET_VIEWPORT};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::structure::{create, ensure_valid, expect};

/// A message of the catalog, named by identifier.
struct MessageId {
    message_id: &'static str,
}

/// The identifier of the create-sheet command.
pub const SHEET_CREATE: &str = "archbuilder.sheet.create";
/// The identifier of the change-sheet command.
pub const SHEET_SET: &str = "archbuilder.sheet.set";
/// The identifier of the delete-sheet command.
pub const SHEET_DELETE: &str = "archbuilder.sheet.delete";
/// The identifier of the place-view command.
pub const SHEET_PLACE_VIEW: &str = "archbuilder.sheet.place_view";
/// The identifier of the change-viewport command.
pub const SHEET_SET_VIEW: &str = "archbuilder.sheet.set_view";
/// The identifier of the remove-viewport command.
pub const SHEET_REMOVE_VIEW: &str = "archbuilder.sheet.remove_view";

/// Parameters of `archbuilder.sheet.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateSheet {
    /// The sheet number, unique in the project.
    #[schemars(length(min = 1, max = 64))]
    pub number: String,
    /// The sheet name.
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub name: Option<String>,
    /// An ISO paper, `A0` to `A4` (`A1` by default).
    #[serde(default)]
    pub paper: Option<String>,
    /// A custom width in millimeters, with `height`; it replaces `paper`.
    #[serde(default)]
    pub width: Option<f64>,
    /// A custom height in millimeters.
    #[serde(default)]
    pub height: Option<f64>,
    /// An ISO paper turned upright (landscape by default).
    #[serde(default)]
    pub portrait: bool,
    /// The sheet date, `YYYY-MM-DD`.
    #[serde(default)]
    #[schemars(length(max = 10))]
    pub date: Option<String>,
}

/// What `archbuilder.sheet.create` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SheetMade {
    /// The new sheet.
    pub sheet: IdParam,
}

/// Parameters of `archbuilder.sheet.set`; what is not given stays.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetSheet {
    /// The sheet.
    pub sheet: IdParam,
    /// The new number.
    #[serde(default)]
    #[schemars(length(min = 1, max = 64))]
    pub number: Option<String>,
    /// The new name.
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub name: Option<String>,
    /// The new ISO paper.
    #[serde(default)]
    pub paper: Option<String>,
    /// A new custom width in millimeters, with `height`.
    #[serde(default)]
    pub width: Option<f64>,
    /// A new custom height in millimeters.
    #[serde(default)]
    pub height: Option<f64>,
    /// An ISO paper turned upright (landscape by default).
    #[serde(default)]
    pub portrait: bool,
    /// The new date, `YYYY-MM-DD`; an empty text removes it.
    #[serde(default)]
    #[schemars(length(max = 10))]
    pub date: Option<String>,
}

/// Parameters of `archbuilder.sheet.delete`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteSheet {
    /// The sheet, with its viewports.
    pub sheet: IdParam,
}

/// Parameters of `archbuilder.sheet.place_view`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlaceView {
    /// The sheet.
    pub sheet: IdParam,
    /// The plan view, section or elevation; it is on no other sheet.
    pub view: IdParam,
    /// The x of the center of the drawing on the sheet, in millimeters; the center of the sheet by
    /// default.
    #[serde(default)]
    pub x: Option<f64>,
    /// The y of the center of the drawing on the sheet, in millimeters.
    #[serde(default)]
    pub y: Option<f64>,
    /// The title under the drawing; the view's name by default.
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub title: Option<String>,
}

/// What `archbuilder.sheet.place_view` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ViewPlaced {
    /// The new viewport.
    pub viewport: IdParam,
    /// Its detail number on the sheet.
    pub detail: usize,
}

/// Parameters of `archbuilder.sheet.set_view`; what is not given stays.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetView {
    /// The viewport.
    pub viewport: IdParam,
    /// The new x on the sheet, in millimeters.
    #[serde(default)]
    pub x: Option<f64>,
    /// The new y on the sheet, in millimeters.
    #[serde(default)]
    pub y: Option<f64>,
    /// The new title; an empty text takes the view's name again.
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub title: Option<String>,
}

/// Parameters of `archbuilder.sheet.remove_view`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemoveView {
    /// The viewport; the view itself stays in the project.
    pub viewport: IdParam,
}

/// The size a paper name or a custom size asks for; `None` when neither is given.
fn size_of(
    paper: Option<&str>,
    width: Option<f64>,
    height: Option<f64>,
    portrait: bool,
) -> Result<Option<(f64, f64)>> {
    match (width, height) {
        (Some(w), Some(h)) => {
            if !sheet::size_is_valid(w, h) {
                return Err(Error::new(codes::SHEET_SIZE_INVALID));
            }
            Ok(Some((w, h)))
        }
        (None, None) => match paper {
            Some(name) => {
                let (w, h) = sheet::paper(name).ok_or_else(|| Error::new(codes::SHEET_PAPER))?;
                Ok(Some(if portrait { (h, w) } else { (w, h) }))
            }
            None => Ok(None),
        },
        _ => Err(Error::new(codes::SHEET_SIZE_INVALID)),
    }
}

fn make(ctx: &mut Context<'_>, p: CreateSheet) -> Result<SheetMade> {
    let project =
        spatial::project(ctx.snapshot()).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let paper = p.paper.as_deref().or(Some("A1"));
    let (width, height) = size_of(paper, p.width, p.height, p.portrait)?
        .ok_or_else(|| Error::new(codes::SHEET_SIZE_INVALID))?;
    let mut value = Sheet::sized(
        p.number.trim(),
        p.name.as_deref().unwrap_or("").trim(),
        width,
        height,
    );
    value.date = p.date.unwrap_or_default().trim().to_owned();
    let id = create(ctx, SHEET, Some(project.id), value.values())?;
    ensure_valid(ctx)?;
    ctx.set_selection_after(vec![id]);
    Ok(SheetMade { sheet: IdParam(id) })
}

fn set(ctx: &mut Context<'_>, p: SetSheet) -> Result<()> {
    let object = expect(ctx.snapshot(), p.sheet.0, SHEET)?;
    let mut value =
        Sheet::from_values(&object.values).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    if let Some(number) = p.number {
        value.number = number.trim().to_owned();
    }
    if let Some(name) = p.name {
        value.name = name.trim().to_owned();
    }
    if let Some(date) = p.date {
        value.date = date.trim().to_owned();
    }
    if let Some((w, h)) = size_of(p.paper.as_deref(), p.width, p.height, p.portrait)? {
        value.width = w;
        value.height = h;
        value.paper = sheet::paper_name(w, h).to_owned();
    }
    let txn = ctx.txn()?;
    for (name, v) in ["number", "name", "paper", "width", "height", "date"]
        .into_iter()
        .zip(value.values())
    {
        txn.modify(p.sheet.0, FieldPath::new(name), v)?;
    }
    ensure_valid(ctx)
}

fn delete(ctx: &mut Context<'_>, p: DeleteSheet) -> Result<()> {
    expect(ctx.snapshot(), p.sheet.0, SHEET)?;
    let limits = *ctx.limits();
    let txn = ctx.txn()?;
    txn.delete(p.sheet.0)?;
    txn.apply_delete_rules(&limits)?;
    ensure_valid(ctx)
}

fn place_view(ctx: &mut Context<'_>, p: PlaceView) -> Result<ViewPlaced> {
    let object = expect(ctx.snapshot(), p.sheet.0, SHEET)?;
    let paper =
        Sheet::from_values(&object.values).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let view =
        spatial::get(ctx.snapshot(), p.view.0).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let is_view = spatial::type_of(ctx.snapshot(), view.id)
        .is_some_and(|k| k == PLAN_VIEW || k == archbuilder_model::types::MODEL_VIEW);
    if !is_view {
        return Err(Error::new(codes::KIND_MISMATCH));
    }
    let viewport = Viewport {
        view: view.id,
        x: p.x.unwrap_or(paper.width / 2.0),
        y: p.y.unwrap_or(paper.height / 2.0),
        title: p.title.unwrap_or_default().trim().to_owned(),
        order: sheet::next_order(ctx.snapshot(), p.sheet.0),
    };
    let id = create(ctx, SHEET_VIEWPORT, Some(p.sheet.0), viewport.values())?;
    ensure_valid(ctx)?;
    let detail = sheet::viewports(ctx.snapshot(), p.sheet.0)
        .iter()
        .find(|v| v.object.id == id)
        .map_or(0, |v| v.detail);
    Ok(ViewPlaced {
        viewport: IdParam(id),
        detail,
    })
}

fn set_view(ctx: &mut Context<'_>, p: SetView) -> Result<()> {
    let object = expect(ctx.snapshot(), p.viewport.0, SHEET_VIEWPORT)?;
    let mut value =
        Viewport::from_values(&object.values).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    value.x = p.x.unwrap_or(value.x);
    value.y = p.y.unwrap_or(value.y);
    if let Some(title) = p.title {
        value.title = title.trim().to_owned();
    }
    if !(value.x.is_finite() && value.y.is_finite()) {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    let txn = ctx.txn()?;
    for (name, v) in ["x", "y", "title"]
        .into_iter()
        .zip(value.values().into_iter().skip(1))
    {
        txn.modify(p.viewport.0, FieldPath::new(name), v)?;
    }
    ensure_valid(ctx)
}

fn remove_view(ctx: &mut Context<'_>, p: RemoveView) -> Result<()> {
    expect(ctx.snapshot(), p.viewport.0, SHEET_VIEWPORT)?;
    let limits = *ctx.limits();
    let txn = ctx.txn()?;
    txn.delete(p.viewport.0)?;
    txn.apply_delete_rules(&limits)?;
    ensure_valid(ctx)
}

/// The view shown by `viewport`, for callers that list sheets.
#[must_use]
pub fn view_of(snapshot: &arc_doc::Snapshot, viewport: ObjectId) -> Option<ObjectId> {
    match spatial::get(snapshot, viewport)?
        .values
        .get(archbuilder_model::types::sheet_viewport::VIEW)
    {
        Some(Some(Value::Reference(id))) => Some(*id),
        _ => None,
    }
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        SHEET_CREATE,
        MessageId {
            message_id: "ab-cmd-sheet-create-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-sheet-create-description",
        }
        .message_id,
        make,
    ))?;
    registry.register(CommandSpec::new(
        SHEET_SET,
        MessageId {
            message_id: "ab-cmd-sheet-set-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-sheet-set-description",
        }
        .message_id,
        set,
    ))?;
    registry.register(CommandSpec::new(
        SHEET_DELETE,
        MessageId {
            message_id: "ab-cmd-sheet-delete-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-sheet-delete-description",
        }
        .message_id,
        delete,
    ))?;
    registry.register(CommandSpec::new(
        SHEET_PLACE_VIEW,
        MessageId {
            message_id: "ab-cmd-sheet-place-view-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-sheet-place-view-description",
        }
        .message_id,
        place_view,
    ))?;
    registry.register(CommandSpec::new(
        SHEET_SET_VIEW,
        MessageId {
            message_id: "ab-cmd-sheet-set-view-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-sheet-set-view-description",
        }
        .message_id,
        set_view,
    ))?;
    registry.register(CommandSpec::new(
        SHEET_REMOVE_VIEW,
        MessageId {
            message_id: "ab-cmd-sheet-remove-view-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-sheet-remove-view-description",
        }
        .message_id,
        remove_view,
    ))?;
    Ok(())
}
