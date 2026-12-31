//! The commands of sheets and viewports: `archbuilder.sheet.create`, `archbuilder.sheet.set`,
//! `archbuilder.sheet.delete`, `archbuilder.sheet.place_view`, `archbuilder.sheet.set_view` and
//! `archbuilder.sheet.remove_view` (AB-SHEET-001, -002, -005), and the sheet items
//! `archbuilder.sheet.place_item`, `archbuilder.sheet.set_item` and `archbuilder.sheet.remove_item`
//! (a schedule, a north arrow or a scale bar on a sheet: AB-SHEET-006, AB-ANNO-012).
//!
//! Sheet sizes and positions on a sheet are in paper millimeters. Each command is one
//! transaction, so one undo step. A view appears in one viewport only; the detail numbers of a
//! sheet are derived from the order the viewports were placed ([`archbuilder_model::sheet`]).

use std::sync::Arc;

use arc_base::{Cancel, Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::{FieldPath, Value};
use archbuilder_model::sheet::{self, Item, ItemKind, Sheet, Viewport};
use archbuilder_model::sheet_layout;
use archbuilder_model::types::{
    PLAN_VIEW, SCHEDULE, SHEET, SHEET_ITEM, SHEET_SET as SHEET_SET_TYPE, SHEET_VIEWPORT, SYSTEM,
};
use archbuilder_model::{drawing, spatial};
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
/// The identifier of the command that saves a 3D view and places it on a sheet.
pub const SHEET_PLACE_3D_VIEW: &str = "archbuilder.sheet.place_3d_view";
/// The identifier of the change-viewport command.
pub const SHEET_SET_VIEW: &str = "archbuilder.sheet.set_view";
/// The identifier of the remove-viewport command.
pub const SHEET_REMOVE_VIEW: &str = "archbuilder.sheet.remove_view";

/// The identifier of the create-many-sheets command.
pub const SHEET_CREATE_MANY: &str = "archbuilder.sheet.create_many";
/// The identifier of the align-viewport command.
pub const SHEET_ALIGN_VIEW: &str = "archbuilder.sheet.align_view";
/// The identifier of the save-sheet-set command.
pub const SHEET_SET_SAVE: &str = "archbuilder.sheet_set.save";
/// The identifier of the delete-sheet-set command.
pub const SHEET_SET_DELETE: &str = "archbuilder.sheet_set.delete";

/// One row of `archbuilder.sheet.create_many`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SheetRow {
    /// The sheet number, unique in the project.
    #[schemars(length(min = 1, max = 64))]
    pub number: String,
    /// The sheet name.
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub name: Option<String>,
}

/// Parameters of `archbuilder.sheet.create_many`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateSheets {
    /// The sheets, one per row.
    #[schemars(length(min = 1, max = 500))]
    pub sheets: Vec<SheetRow>,
    /// An ISO paper, `A0` to `A4` (`A1` by default).
    #[serde(default)]
    pub paper: Option<String>,
}

/// What `archbuilder.sheet.create_many` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SheetsMade {
    /// The new sheets, in the order of the rows.
    pub sheets: Vec<IdParam>,
}

fn create_many(ctx: &mut Context<'_>, p: CreateSheets) -> Result<SheetsMade> {
    if p.sheets.is_empty() || p.sheets.len() > 500 {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    let mut sheets = Vec::new();
    for row in p.sheets {
        let one = CreateSheet {
            number: row.number,
            name: row.name,
            paper: p.paper.clone(),
            width: None,
            height: None,
            portrait: false,
            date: None,
        };
        sheets.push(make(ctx, one)?.sheet);
    }
    ctx.set_selection_after(sheets.iter().map(|s| s.0).collect());
    Ok(SheetsMade { sheets })
}

/// Parameters of `archbuilder.sheet.align_view`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AlignView {
    /// The viewport to move.
    pub viewport: IdParam,
    /// The viewport to align with: the same model point goes to the same place on the paper.
    pub with: IdParam,
}

fn align_view(ctx: &mut Context<'_>, p: AlignView) -> Result<()> {
    // The center of what a plan viewport draws, in view meters, and its scale.
    let extent = |ctx: &Context<'_>, id: IdParam| -> Result<(Viewport, [f64; 2], f64)> {
        let object = expect(ctx.snapshot(), id.0, SHEET_VIEWPORT)?;
        let mismatch = || Error::new(codes::KIND_MISMATCH);
        let viewport = Viewport::from_values(&object.values).ok_or_else(mismatch)?;
        let view = expect(ctx.snapshot(), viewport.view, PLAN_VIEW)?;
        let drawing = drawing::view_drawing(ctx.snapshot(), &Arc::new(view), &Cancel::new());
        let drawing = drawing.ok_or_else(mismatch)?;
        let (lo, hi) = drawing
            .bounds_turned(viewport.turn(ctx.snapshot()))
            .ok_or_else(mismatch)?;
        let middle = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
        Ok((viewport, middle, drawing.scale))
    };
    let (mut moved, middle, scale) = extent(ctx, p.viewport)?;
    let (fixed, anchor, fixed_scale) = extent(ctx, p.with)?;
    let turned = (moved.turn(ctx.snapshot()) - fixed.turn(ctx.snapshot())).abs();
    if (scale - fixed_scale).abs() > 1.0e-9 || scale <= 0.0 || turned > 1.0e-9 {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    moved.x = fixed.x + (middle[0] - anchor[0]) * 1000.0 / scale;
    moved.y = fixed.y + (middle[1] - anchor[1]) * 1000.0 / scale;
    let txn = ctx.txn()?;
    for (name, v) in ["x", "y"]
        .into_iter()
        .zip(moved.values().into_iter().skip(1))
    {
        txn.modify(p.viewport.0, FieldPath::new(name), v)?;
    }
    ensure_valid(ctx)
}

/// Parameters of `archbuilder.sheet_set.save`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveSet {
    /// The name; a set of this name is replaced.
    #[schemars(length(min = 1, max = 256))]
    pub name: String,
    /// The sheets, in publishing order, each by number, name or identifier.
    #[schemars(length(min = 1, max = 10000))]
    pub sheets: Vec<String>,
}

/// Parameters of `archbuilder.sheet_set.delete`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteSet {
    /// The set's name.
    #[schemars(length(min = 1, max = 256))]
    pub name: String,
}

fn save_set(ctx: &mut Context<'_>, p: SaveSet) -> Result<()> {
    let name = p.name.trim().to_owned();
    if name.is_empty() || p.sheets.is_empty() {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    let members = p
        .sheets
        .iter()
        .map(|n| {
            sheet::find(ctx.snapshot(), n)
                .map(|id| Value::Record(vec![Some(Value::Reference(id))]))
                .ok_or_else(|| Error::new(codes::VALUE_INVALID))
        })
        .collect::<Result<Vec<_>>>()?;
    match sheet::set_of(ctx.snapshot(), &name) {
        Some((id, _)) => {
            ctx.txn()?
                .modify(id, FieldPath::new("members"), Some(Value::List(members)))?;
        }
        None => {
            let project =
                spatial::project(ctx.snapshot()).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
            let values = vec![Some(Value::String(name)), Some(Value::List(members))];
            create(ctx, SHEET_SET_TYPE, Some(project.id), values)?;
        }
    }
    ensure_valid(ctx)
}

fn delete_set(ctx: &mut Context<'_>, p: DeleteSet) -> Result<()> {
    let (id, _) =
        sheet::set_of(ctx.snapshot(), &p.name).ok_or_else(|| Error::new(codes::VALUE_INVALID))?;
    ctx.txn()?.delete(id)?;
    ensure_valid(ctx)
}

/// The identifier of the place-item command.
pub const SHEET_PLACE_ITEM: &str = "archbuilder.sheet.place_item";
/// The identifier of the change-item command.
pub const SHEET_SET_ITEM: &str = "archbuilder.sheet.set_item";
/// The identifier of the remove-item command.
pub const SHEET_REMOVE_ITEM: &str = "archbuilder.sheet.remove_item";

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
    /// The x of the center of the drawing on the sheet, in millimeters; by default the drawing
    /// goes to a free place within the frame, near the center of the sheet.
    #[serde(default)]
    pub x: Option<f64>,
    /// The y of the center of the drawing on the sheet, in millimeters.
    #[serde(default)]
    pub y: Option<f64>,
    /// The title under the drawing; the view's name by default.
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub title: Option<String>,
    /// For a view that is on a sheet already: place a copy of it, made in the same step.
    #[serde(default)]
    pub duplicate: bool,
}

/// Parameters of `archbuilder.sheet.place_3d_view`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Place3dView {
    /// The sheet.
    pub sheet: IdParam,
    /// The x of the center of the drawing on the sheet, in millimeters.
    #[serde(default)]
    pub x: Option<f64>,
    /// The y of the center of the drawing on the sheet, in millimeters.
    #[serde(default)]
    pub y: Option<f64>,
    /// The 3D view to make, as `archbuilder.view.create_3d` takes it.
    #[serde(default)]
    pub view: crate::model_view::Create3d,
}

fn place_3d_view(ctx: &mut Context<'_>, p: Place3dView) -> Result<ViewPlaced> {
    let view = crate::model_view::create_3d(ctx, p.view)?.view;
    place_view(
        ctx,
        PlaceView {
            sheet: p.sheet,
            view,
            x: p.x,
            y: p.y,
            title: None,
            duplicate: false,
        },
    )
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
    /// How far the drawing is turned on the sheet, counterclockwise, in radians.
    #[serde(default)]
    #[schemars(range(min = -3.2, max = 3.2))]
    pub rotation: Option<f64>,
    /// Whether a 3D view has its colors under its lines.
    #[serde(default)]
    pub colored: Option<bool>,
}

/// Parameters of `archbuilder.sheet.remove_view`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemoveView {
    /// The viewport; the view itself stays in the project.
    pub viewport: IdParam,
}

/// Parameters of `archbuilder.sheet.place_item`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlaceItem {
    /// The sheet.
    pub sheet: IdParam,
    /// `schedule`, `north_arrow`, `scale_bar`, `single_line`, `risers`, `isometric` (of a system), `legend`, `keynotes`,
    /// `figures` (the development ratios and the areas of the project), `columns` (the setting
    /// out of the columns), `payment` (the last interim payment) or `road` (the long section and
    /// the cross sections of a road).
    pub kind: String,
    /// The schedule a `schedule` item shows.
    #[serde(default)]
    pub schedule: Option<IdParam>,
    /// The road a `road` item shows; else the selected one, else the first.
    #[serde(default)]
    pub road: Option<IdParam>,
    /// The system an `isometric` item shows.
    #[serde(default)]
    pub system: Option<IdParam>,
    /// The viewport, on the same sheet, whose scale a `scale_bar` measures; any one of the sheet
    /// for `keynotes` and for a `legend`, which finds its own place without `x` and `y`.
    #[serde(default)]
    pub viewport: Option<IdParam>,
    /// The x in millimeters: the left of a schedule, else the center of the symbol (the sheet's
    /// center by default).
    #[serde(default)]
    pub x: Option<f64>,
    /// The y in millimeters: the top of a schedule, else the center of the symbol.
    #[serde(default)]
    pub y: Option<f64>,
    /// A schedule's tallest column and a north arrow's height in millimeters, or a scale bar's
    /// length in meters of the model; a default or a round length that fits when not given.
    #[serde(default)]
    pub size: Option<f64>,
}

/// What `archbuilder.sheet.place_item` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ItemPlaced {
    /// The new item.
    pub item: IdParam,
    /// How the item sits against the frame of the sheet (see [`Fit`]).
    pub fit: Fit,
}

/// What `archbuilder.sheet.set_item` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ItemSet {
    /// How the item sits against the frame of the sheet (see [`Fit`]).
    pub fit: Fit,
}

/// How an item sits against the frame of its sheet. An item never leaves the frame by being
/// placed or moved: it is moved in, by the least distance, and the result says so. (A viewport
/// is not held to the frame; its drawing may be larger than the sheet and the title block covers
/// part of it.)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    /// The item was inside the frame at the position asked for.
    Inside,
    /// The item was outside and was moved to the nearest position inside.
    Moved,
    /// The item is larger than the frame; its top left corner was put in the frame's.
    TooLarge,
}

/// Parameters of `archbuilder.sheet.set_item`; what is not given stays.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetItem {
    /// The item.
    pub item: IdParam,
    /// The new x on the sheet, in millimeters.
    #[serde(default)]
    pub x: Option<f64>,
    /// The new y on the sheet, in millimeters.
    #[serde(default)]
    pub y: Option<f64>,
    /// The new size (see `archbuilder.sheet.place_item`).
    #[serde(default)]
    pub size: Option<f64>,
    /// How far an imported file is turned, counterclockwise, in radians.
    #[serde(default)]
    #[schemars(range(min = -10.0, max = 10.0))]
    pub rotation: Option<f64>,
    /// The shares cut off an imported file at its left, bottom, right and top.
    #[serde(default)]
    pub crop: Option<[f64; 4]>,
    /// Draw the item above (`true`) or below (`false`) the others; an imported file below them
    /// lies under the views too.
    #[serde(default)]
    pub front: Option<bool>,
}

/// Parameters of `archbuilder.sheet.remove_item`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemoveItem {
    /// The item; the schedule or the viewport it shows stays.
    pub item: IdParam,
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

pub(crate) fn make(ctx: &mut Context<'_>, p: CreateSheet) -> Result<SheetMade> {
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
    // A new sheet has the title block of the last one.
    let block = sheet::sheets(ctx.snapshot())
        .last()
        .and_then(|last| archbuilder_model::title_block::of_sheet(ctx.snapshot(), last.id));
    let mut values = value.values();
    values.push(block.map(|(id, _)| Value::Reference(id)));
    let id = create(ctx, SHEET, Some(project.id), values)?;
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

pub(crate) fn place_view(ctx: &mut Context<'_>, p: PlaceView) -> Result<ViewPlaced> {
    let object = expect(ctx.snapshot(), p.sheet.0, SHEET)?;
    let paper =
        Sheet::from_values(&object.values).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let mut shown = crate::view::real_view(ctx, p.view.0)?;
    if p.duplicate && sheet::viewport_of_view(ctx.snapshot(), shown).is_some() {
        shown = crate::view::duplicate(
            ctx,
            crate::view::DuplicateView {
                view: IdParam(shown),
                name: None,
            },
        )?
        .view
        .0;
    }
    let view =
        spatial::get(ctx.snapshot(), shown).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let (default_x, default_y) = match (p.x, p.y) {
        (Some(x), Some(y)) => (x, y),
        _ => sheet_layout::free_place(ctx.snapshot(), p.sheet.0, &paper, view.id),
    };
    let viewport = Viewport {
        view: view.id,
        x: p.x.unwrap_or(default_x),
        y: p.y.unwrap_or(default_y),
        title: p.title.unwrap_or_default().trim().to_owned(),
        order: sheet::next_order(ctx.snapshot(), p.sheet.0),
        rotation: 0.0,
        // A view with people and trees is there to be seen in color.
        colored: archbuilder_model::view_look::of(ctx.snapshot(), view.id)
            .is_some_and(|(_, look)| look.entourage),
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
    let (least, most) = sheet::ROTATION_RANGE;
    if let Some(rotation) = p.rotation {
        // A tenth of a millionth of a turn is none; past half a turn it goes on from the other side.
        value.rotation = if rotation.abs() < 1.0e-9 {
            0.0
        } else {
            (rotation - least).rem_euclid(most - least) + least
        };
    }
    value.colored = p.colored.unwrap_or(value.colored);
    if !(value.x.is_finite() && value.y.is_finite() && value.rotation.is_finite()) {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    let txn = ctx.txn()?;
    for (name, v) in ["x", "y", "title", "order", "rotation", "colored"]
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

pub(crate) fn place_item(ctx: &mut Context<'_>, p: PlaceItem) -> Result<ItemPlaced> {
    let object = expect(ctx.snapshot(), p.sheet.0, SHEET)?;
    let paper =
        Sheet::from_values(&object.values).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let kind = ItemKind::of_name(&p.kind).ok_or_else(|| Error::new(codes::VALUE_INVALID))?;
    let schedule = match (kind, p.schedule) {
        (ItemKind::Schedule, Some(s)) => Some(expect(ctx.snapshot(), s.0, SCHEDULE)?.id),
        (ItemKind::Schedule, None) => return Err(Error::new(codes::VALUE_INVALID)),
        (ItemKind::Isometric, _) => {
            let system = p.system.ok_or_else(|| Error::new(codes::VALUE_INVALID))?;
            Some(expect(ctx.snapshot(), system.0, SYSTEM)?.id)
        }
        (ItemKind::Road, _) => Some(crate::earth::road_of(ctx, p.road)?),
        _ => None,
    };
    let viewport = match (kind, p.viewport) {
        (ItemKind::ScaleBar | ItemKind::Legend | ItemKind::Keynotes, Some(v)) => {
            Some(expect(ctx.snapshot(), v.0, SHEET_VIEWPORT)?.id)
        }
        (ItemKind::ScaleBar | ItemKind::Legend | ItemKind::Keynotes, None) => {
            return Err(Error::new(codes::VALUE_INVALID));
        }
        _ => None,
    };
    let size = p.size.unwrap_or(0.0);
    if !size.is_finite() || size < 0.0 {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    // A legend finds its own place beside its drawing.
    let at = match (kind, viewport) {
        (ItemKind::Legend, Some(v)) if p.x.is_none() || p.y.is_none() => {
            sheet_layout::legend_place(ctx.snapshot(), p.sheet.0, &paper, v)
        }
        _ => (paper.width / 2.0, paper.height / 2.0),
    };
    if kind == ItemKind::File {
        // Made by `archbuilder.sheet.import`, which reads the file.
        return Err(Error::new(codes::VALUE_INVALID));
    }
    let item = Item {
        file: None,
        kind,
        x: p.x.unwrap_or(at.0),
        y: p.y.unwrap_or(at.1),
        schedule,
        viewport,
        size,
        order: sheet::next_item_order(ctx.snapshot(), p.sheet.0),
    };
    let mut item = item;
    let fit = keep_inside(ctx.snapshot(), &paper, &mut item);
    let id = create(ctx, SHEET_ITEM, Some(p.sheet.0), item.values())?;
    ensure_valid(ctx)?;
    Ok(ItemPlaced {
        item: IdParam(id),
        fit,
    })
}

/// Moves `item` into the frame of `paper` by the least distance, as drawn ([`sheet_layout::extent`]).
/// What is larger than the frame takes the frame's top left.
fn keep_inside(snapshot: &arc_doc::Snapshot, paper: &Sheet, item: &mut Item) -> Fit {
    let frame = sheet_layout::frame(paper.width, paper.height);
    let [x0, y0, x1, y1] = sheet_layout::extent(snapshot, item);
    // The shift that brings [lo, hi] into [min, max]; the high side of y (the top) wins when the
    // item is too tall, the low side of x (the left) when it is too wide.
    let into = |lo: f64, hi: f64, min: f64, max: f64, low_wins: bool| {
        let (up, down) = (min - lo, max - hi);
        match (up > 0.0, down < 0.0) {
            (true, true) => {
                if low_wins {
                    up
                } else {
                    down
                }
            }
            (true, false) => up,
            (false, true) => down,
            (false, false) => 0.0,
        }
    };
    let dx = into(x0, x1, frame[0], frame[2], true);
    let dy = into(y0, y1, frame[1], frame[3], false);
    // To a nanometer on paper, so that a moved item ends on the frame and not a rounding past it.
    let snap = |v: f64| (v * 1.0e6).round() / 1.0e6;
    item.x = snap(item.x + dx);
    item.y = snap(item.y + dy);
    if (x1 - x0) > frame[2] - frame[0] || (y1 - y0) > frame[3] - frame[1] {
        Fit::TooLarge
    } else if dx == 0.0 && dy == 0.0 {
        Fit::Inside
    } else {
        Fit::Moved
    }
}

fn set_item(ctx: &mut Context<'_>, p: SetItem) -> Result<ItemSet> {
    let object = expect(ctx.snapshot(), p.item.0, SHEET_ITEM)?;
    let mut value =
        Item::from_values(&object.values).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    value.x = p.x.unwrap_or(value.x);
    value.y = p.y.unwrap_or(value.y);
    value.size = p.size.unwrap_or(value.size);
    if !(value.x.is_finite() && value.y.is_finite() && value.size.is_finite() && value.size >= 0.0)
    {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    let mut extra: Vec<(&str, Option<Value>)> = Vec::new();
    if p.rotation.is_some() || p.crop.is_some() {
        let shape = value
            .file
            .as_mut()
            .ok_or_else(|| Error::new(codes::VALUE_INVALID))?;
        if let Some(turn) = p.rotation {
            if !turn.is_finite() {
                return Err(Error::new(codes::VALUE_INVALID));
            }
            let turn = turn.rem_euclid(std::f64::consts::TAU);
            shape.rotation = turn;
            extra.push(("rotation", Some(archbuilder_model::types::angle(turn))));
        }
        if let Some(crop) = p.crop {
            let [l, b, r, t] = crop;
            let fits =
                |a: f64, b: f64| a >= 0.0 && b >= 0.0 && a + b <= 1.0 - sheet::LEAST_SHOWN + 1.0e-9;
            if !(fits(l, r) && fits(b, t)) {
                return Err(Error::new(codes::VALUE_INVALID));
            }
            shape.crop = crop;
            for (name, v) in ["crop_left", "crop_bottom", "crop_right", "crop_top"]
                .into_iter()
                .zip(crop)
            {
                extra.push((name, (v > 0.0).then_some(Value::F64(v))));
            }
        }
    }
    if let Some(front) = p.front {
        let owner = object.header.owner.unwrap_or(p.item.0);
        let orders = sheet::items(ctx.snapshot(), owner);
        let order = if front {
            sheet::next_item_order(ctx.snapshot(), owner)
        } else {
            let lowest = orders.iter().map(|(_, i)| i.order).min().unwrap_or(0);
            lowest.min(1).saturating_sub(1)
        };
        extra.push(("order", Some(Value::I64(order))));
    }
    let sheet_object = spatial::get(ctx.snapshot(), object.header.owner.unwrap_or(p.item.0))
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let paper =
        Sheet::from_values(&sheet_object.values).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let fit = keep_inside(ctx.snapshot(), &paper, &mut value);
    let txn = ctx.txn()?;
    for (name, v) in ["x", "y"]
        .into_iter()
        .zip(value.values().into_iter().skip(1))
    {
        txn.modify(p.item.0, FieldPath::new(name), v)?;
    }
    txn.modify(
        p.item.0,
        FieldPath::new("size"),
        (value.size > 0.0).then_some(Value::F64(value.size)),
    )?;
    for (name, v) in extra {
        txn.modify(p.item.0, FieldPath::new(name), v)?;
    }
    ensure_valid(ctx)?;
    Ok(ItemSet { fit })
}

fn remove_item(ctx: &mut Context<'_>, p: RemoveItem) -> Result<()> {
    expect(ctx.snapshot(), p.item.0, SHEET_ITEM)?;
    let limits = *ctx.limits();
    let txn = ctx.txn()?;
    txn.delete(p.item.0)?;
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
#[allow(clippy::too_many_lines, reason = "one registration per command")]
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
        SHEET_CREATE_MANY,
        MessageId {
            message_id: "ab-cmd-sheet-create-many-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-sheet-create-many-description",
        }
        .message_id,
        create_many,
    ))?;
    registry.register(CommandSpec::new(
        SHEET_ALIGN_VIEW,
        MessageId {
            message_id: "ab-cmd-sheet-align-view-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-sheet-align-view-description",
        }
        .message_id,
        align_view,
    ))?;
    registry.register(CommandSpec::new(
        SHEET_SET_SAVE,
        MessageId {
            message_id: "ab-cmd-sheet-set-save-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-sheet-set-save-description",
        }
        .message_id,
        save_set,
    ))?;
    registry.register(CommandSpec::new(
        SHEET_SET_DELETE,
        MessageId {
            message_id: "ab-cmd-sheet-set-delete-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-sheet-set-delete-description",
        }
        .message_id,
        delete_set,
    ))?;
    registry.register(CommandSpec::new(
        SHEET_PLACE_3D_VIEW,
        MessageId {
            message_id: "ab-cmd-sheet-place-3d-view-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-sheet-place-3d-view-description",
        }
        .message_id,
        place_3d_view,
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
    registry.register(CommandSpec::new(
        SHEET_PLACE_ITEM,
        MessageId {
            message_id: "ab-cmd-sheet-place-item-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-sheet-place-item-description",
        }
        .message_id,
        place_item,
    ))?;
    registry.register(CommandSpec::new(
        SHEET_SET_ITEM,
        MessageId {
            message_id: "ab-cmd-sheet-set-item-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-sheet-set-item-description",
        }
        .message_id,
        set_item,
    ))?;
    registry.register(CommandSpec::new(
        SHEET_REMOVE_ITEM,
        MessageId {
            message_id: "ab-cmd-sheet-remove-item-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-sheet-remove-item-description",
        }
        .message_id,
        remove_item,
    ))?;
    Ok(())
}
