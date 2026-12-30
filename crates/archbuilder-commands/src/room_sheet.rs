//! `archbuilder.room.draw_sheet`: the data sheet of a room. Its plan and the elevations of its
//! four sides stand on a sheet with its areas, its finishes and the equipment in it.

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use archbuilder_model::crop::Crop;
use archbuilder_model::family::loaded::Component;
use archbuilder_model::model_view::ModelView;
use archbuilder_model::schedule::{Category as Listed, Field, Schedule};
use archbuilder_model::sheet_layout::{BLOCK_HEIGHT, BORDER};
use archbuilder_model::types::{self, COMPONENT, GRID, MODEL_VIEW, PLAN_VIEW, ROOM, SCHEDULE};
use archbuilder_model::view::{Category, PlanView};
use archbuilder_model::{defaults, maintenance, room, selection, sheet, spatial, targets};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::crop::{CreateInterior, create_interior};
use crate::error::codes;
use crate::model_view::{free_name, replace};
use crate::selection::{CreateSet, make};
use crate::set_drawings::{TITLE, scale_for, sheet_of};
use crate::sheet::{PlaceItem, PlaceView, place_item, place_view};
use crate::structure::{create, ensure_valid, expect, language};

/// The identifier of the command.
pub const ROOM_DRAW_SHEET: &str = "archbuilder.room.draw_sheet";

/// The most rooms at once.
const MAX_ROOMS: usize = 100;
/// The space around the room in its plan, in meters: its walls.
const AROUND: f64 = 0.5;
/// The scale the drawings have at least, as long as a paper is large enough for it.
const READABLE: f64 = 50.0;
/// The papers, from small to large.
const SHEETS: [&str; 3] = ["A3", "A2", "A1"];
/// How much of the paper's width the plan and the lists take.
const LEFT: f64 = 0.45;
/// How much of the paper's height the lists take.
const LISTS: f64 = 0.4;
/// The height of a list of one row, in millimeters.
const LIST: f64 = 24.0;
/// The room level heads and marks take beside a drawing, in millimeters.
const MARKS: f64 = 30.0;

/// Parameters of `archbuilder.room.draw_sheet`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DrawRoomSheet {
    /// The rooms; else the selected ones. Each must be enclosed.
    #[serde(default)]
    #[schemars(length(max = 100))]
    pub rooms: Option<Vec<IdParam>>,
}

/// What `archbuilder.room.draw_sheet` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RoomSheets {
    /// The sheets, one for each room.
    pub sheets: Vec<IdParam>,
}

fn draw(ctx: &mut Context<'_>, p: DrawRoomSheet) -> Result<RoomSheets> {
    let rooms: Vec<ObjectId> = p.rooms.map_or_else(
        || {
            ctx.selection()
                .iter()
                .copied()
                .filter(|id| spatial::type_of(ctx.snapshot(), *id).as_deref() == Some(ROOM))
                .collect()
        },
        |list| list.into_iter().map(|IdParam(id)| id).collect(),
    );
    if rooms.is_empty() || rooms.len() > MAX_ROOMS {
        return Err(Error::new(codes::NOTHING_SELECTED));
    }
    let mut sheets = Vec::with_capacity(rooms.len());
    for id in rooms {
        ctx.checkpoint()?;
        sheets.push(one(ctx, id)?);
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(sheets.clone());
    Ok(RoomSheets {
        sheets: sheets.into_iter().map(IdParam).collect(),
    })
}

/// The box around the plan of a room.
fn bounds(entry: &room::Entry) -> Option<Crop> {
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in &entry.footprint.polygon {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k] - AROUND);
            hi[k] = hi[k].max(p[k] + AROUND);
        }
    }
    Crop::new(lo, hi)
}

/// The data sheet of the room `id`.
fn one(ctx: &mut Context<'_>, id: ObjectId) -> Result<ObjectId> {
    let record = expect(ctx.snapshot(), id, ROOM)?;
    let not_enclosed = || Error::new(codes::ROOM_NOT_ENCLOSED);
    let storey = record.header.owner.ok_or_else(not_enclosed)?;
    let entry = room::of_storey(ctx.snapshot(), storey)
        .into_iter()
        .find(|e| e.id == id && e.area().is_some())
        .ok_or_else(not_enclosed)?;
    let crop = bounds(&entry).ok_or_else(not_enclosed)?;
    let name = targets::room_name(ctx.snapshot(), id);
    let size = [crop.max[0] - crop.min[0], crop.max[1] - crop.min[1]];
    let high = entry.top - entry.base;

    // The smallest paper on which the drawings are large enough to read.
    let mut choice = None;
    for paper in SHEETS {
        let (width, height) =
            sheet::paper(paper).ok_or_else(|| Error::new(codes::SHEET_SIZE_INVALID))?;
        let (columns, rows) = (width - 2.0 * BORDER, height - 2.0 * BORDER - BLOCK_HEIGHT);
        let half = columns * (1.0 - LEFT) / 2.0;
        let scale = scale_for(&[
            (size[0].max(size[1]), half - MARKS),
            (high, rows / 2.0 - TITLE - MARKS / 2.0),
            (size[0], columns * LEFT - MARKS),
            (size[1], rows * (1.0 - LISTS) - TITLE),
        ]);
        choice = Some((paper, scale, columns, rows));
        if scale <= READABLE {
            break;
        }
    }
    let (paper, scale, columns, rows) =
        choice.ok_or_else(|| Error::new(codes::SHEET_SIZE_INVALID))?;

    let plan = plan_of(ctx, storey, &name, scale, &crop)?;
    let sides = create_interior(ctx, CreateInterior { room: IdParam(id) })?.views;
    let tongue = language(ctx);
    let sheet = sheet_of(ctx, &tongue, &name, paper)?;
    let foot = BORDER + BLOCK_HEIGHT;
    let left = columns * LEFT;
    let half = (columns - left) / 2.0;
    let mut place = vec![(
        plan,
        BORDER + left / 2.0,
        foot + rows * (1.0 + LISTS) / 2.0 + TITLE / 4.0,
    )];
    for (k, IdParam(view)) in sides.into_iter().enumerate() {
        // An elevation that stands on another sheet stays there.
        if sheet::viewport_of_view(ctx.snapshot(), view).is_some() {
            continue;
        }
        let object = expect(ctx.snapshot(), view, MODEL_VIEW)?;
        if let Some(mut settings) = ModelView::from_values(&object.values) {
            settings.scale = scale;
            settings.hidden = grids(ctx);
            replace(ctx, view, &settings)?;
        }
        let x = BORDER + left + half * if k % 2 == 0 { 0.5 } else { 1.5 };
        let y = foot + rows * if k < 2 { 0.75 } else { 0.25 } + TITLE / 4.0;
        place.push((view, x, y));
    }
    for (view, x, y) in place {
        let at = PlaceView {
            sheet: IdParam(sheet),
            view: IdParam(view),
            x: Some(x),
            y: Some(y),
            title: None,
            duplicate: false,
        };
        place_view(ctx, at)?;
    }
    let top = foot + rows * LISTS - TITLE / 4.0;
    for (k, schedule) in lists(ctx, storey, &entry, &name)?.into_iter().enumerate() {
        let y = top - LIST * f64::from(u32::try_from(k).unwrap_or(0));
        let list = PlaceItem {
            sheet: IdParam(sheet),
            kind: "schedule".to_owned(),
            schedule: Some(IdParam(schedule)),
            road: None,
            system: None,
            viewport: None,
            x: Some(BORDER + TITLE / 4.0),
            y: Some(y),
            size: Some(y - foot),
        };
        place_item(ctx, list)?;
    }
    Ok(sheet)
}

/// The grids: their lines would run through a drawing of one room.
fn grids(ctx: &Context<'_>) -> Vec<ObjectId> {
    let grids = spatial::objects(ctx.snapshot(), GRID);
    grids.iter().map(|g| g.id).collect()
}

/// The plan of the storey around the room.
fn plan_of(
    ctx: &mut Context<'_>,
    storey: ObjectId,
    name: &str,
    scale: f64,
    crop: &Crop,
) -> Result<ObjectId> {
    let tongue = language(ctx);
    let used = spatial::children(ctx.snapshot(), PLAN_VIEW, storey);
    let title = free_name(&used, 1, |n| {
        defaults::assembly_view(&tongue, name, "plan", n)
    });
    let mut view = PlanView::new(&title);
    view.scale = scale;
    view.hidden = grids(ctx);
    // The services and what hangs above the room would cover its furniture.
    view.overhead = false;
    for (shown, category) in view.shown.iter_mut().zip(Category::ALL) {
        *shown &= !matches!(
            category,
            Category::Duct | Category::Pipe | Category::Electrical
        );
    }
    let mut values = view.values();
    values.resize(values.len().max(types::plan_view::CROP + 1), None);
    if let Some(slot) = values.get_mut(types::plan_view::CROP) {
        *slot = Some(crop.value());
    }
    create(ctx, PLAN_VIEW, Some(storey), values)
}

/// The lists of the room: its areas, its finishes and, with any in it, its equipment.
fn lists(
    ctx: &mut Context<'_>,
    storey: ObjectId,
    entry: &room::Entry,
    name: &str,
) -> Result<Vec<ObjectId>> {
    let tongue = language(ctx);
    let project =
        spatial::project(ctx.snapshot()).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let inside: Vec<IdParam> = spatial::objects(ctx.snapshot(), COMPONENT)
        .iter()
        .filter(|o| {
            Component::of(o)
                .is_some_and(|c| c.storey == Some(storey) && maintenance::holds(entry, c.origin))
        })
        .map(|o| IdParam(o.id))
        .collect();
    let (key, value) = match &entry.room.number {
        Some(number) => ("number", number),
        None => ("name", &entry.room.name),
    };
    let filter = format!("{key} == \"{}\"", value.replace(['\\', '"'], ""));
    let mut wanted = vec![
        ("room", ["number", "name", "area", "perimeter"].as_slice()),
        (
            "finishes",
            &[
                "floor_finish",
                "wall_finish",
                "ceiling_finish",
                "base_finish",
            ],
        ),
    ];
    if !inside.is_empty() {
        wanted.push(("equipment", &["type", "count"]));
    }
    let mut out = Vec::new();
    for (kind, fields) in wanted {
        let used = spatial::objects(ctx.snapshot(), SCHEDULE);
        let title = free_name(&used, 1, |n| {
            defaults::assembly_view(&tongue, name, kind, n)
        });
        let equipment = kind == "equipment";
        let mut schedule = Schedule::new(
            &title,
            if equipment {
                Listed::Members
            } else {
                Listed::Rooms
            },
        );
        schedule.fields = fields.iter().map(|k| Field::built_in(k)).collect();
        if equipment {
            let sets = selection::all(ctx.snapshot());
            let name = free_name(&sets, 1, |n| {
                defaults::assembly_view(&tongue, name, kind, n)
            });
            let objects = Some(inside.clone());
            schedule.set = Some(make(ctx, CreateSet { name, objects })?.set.0);
            schedule.itemized = false;
        } else {
            schedule.filter = Some(filter.clone());
        }
        out.push(create(ctx, SCHEDULE, Some(project.id), schedule.values())?);
    }
    Ok(out)
}

/// Registers the command of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    struct Msg {
        message_id: &'static str,
    }
    registry.register(CommandSpec::new(
        ROOM_DRAW_SHEET,
        Msg {
            message_id: "ab-cmd-room-sheet-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-room-sheet-description",
        }
        .message_id,
        draw,
    ))
}
