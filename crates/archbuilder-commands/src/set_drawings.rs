//! `archbuilder.set.draw`: the shop drawing of a selection set, such as a wall panel or a stair. A
//! plan, an elevation of its long side, a section across it and a 3D view show the members and
//! nothing else, with their overall sizes; the drawings stand on a sheet with a parts list.

use arc_base::{Cancel, Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::Snapshot;
use archbuilder_model::crop::Crop;
use archbuilder_model::model_view::{Camera, DEFAULT_FOV, ModelView, ViewKind};
use archbuilder_model::schedule::{Category as Listed, Schedule};
use archbuilder_model::sheet::{Item, ItemKind};
use archbuilder_model::sheet_layout::{BLOCK_HEIGHT, BORDER, extent, rows_per_block};
use archbuilder_model::types::{
    self, GRID, MODEL_VIEW, PLAN_VIEW, SCHEDULE, SELECTION_SET, SHEET, WALL,
};
use archbuilder_model::view::{Category, PlanView};
use archbuilder_model::wall::Wall;
use archbuilder_model::{defaults, drawing, plan, selection, sheet, spatial, structural};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::annotation::{
    AnchorParam, MakeDimension, RoleParam, WallDimension, dimension, wall_dimension,
};
use crate::error::codes;
use crate::model_view::{free_name, replace};
use crate::selection::{CreateSet, make};
use crate::sheet::{CreateSheet, PlaceItem, PlaceView, place_item, place_view};
use crate::structure::{create, ensure_valid, expect, language};
use crate::view::set_setting;

/// The identifier of the draw-set command.
pub const SET_DRAW: &str = "archbuilder.set.draw";

/// The space around the members in their drawings, in meters.
const AROUND: f64 = 0.2;
/// The scales a drawing takes, the largest that fits.
const SCALES: [f64; 9] = [1.0, 2.0, 5.0, 10.0, 20.0, 25.0, 50.0, 100.0, 200.0];
/// The paper.
pub(crate) const PAPER: &str = "A3";
/// How much of the paper's width the plan and the elevation take.
const LEFT: f64 = 0.62;
/// The room a title takes under its drawing, in millimeters.
pub(crate) const TITLE: f64 = 16.0;
/// The room the level heads take on both sides of a drawing together, in millimeters.
const HEADS: f64 = 70.0;
/// The distance of the first dimension line from the members and of the next from it, in
/// millimeters.
const DIMENSIONS: f64 = 8.0;
/// The most walls whose openings the plan measures.
const MAX_WALLS: usize = 24;
/// The most members whose list leaves room for the 3D view below it.
const SHORT_LIST: usize = 6;

struct MessageId {
    message_id: &'static str,
}

/// Parameters of `archbuilder.set.draw`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DrawSet {
    /// The selection set; without it the selected elements become a new one.
    #[serde(default)]
    pub set: Option<IdParam>,
    /// The name of a new set; else the first free `Assembly <n>` in the interface language.
    #[serde(default)]
    #[schemars(length(min = 1, max = 256))]
    pub name: Option<String>,
}

/// What `archbuilder.set.draw` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SetDrawn {
    /// The selection set.
    pub set: IdParam,
    /// The plan, the elevation, the section and the 3D view.
    pub views: Vec<IdParam>,
    /// The parts list.
    pub schedule: IdParam,
    /// The sheet.
    pub sheet: IdParam,
    /// The sheet of the parts list, when the list is too long for the first one.
    pub list_sheet: Option<IdParam>,
}

/// The box around the members, turned so that its long side runs along `along`.
struct Frame {
    along: [f64; 2],
    /// The extents along, across (to the left of along) and up, in meters.
    lo: [f64; 3],
    hi: [f64; 3],
}

impl Frame {
    /// The frame of the least area around `points`; `None` without any.
    fn around(points: &[[f64; 3]]) -> Option<Self> {
        let hull = structural::convex_hull(points.iter().map(|p| [p[0], p[1]]).collect());
        let mut best: Option<(f64, Self)> = None;
        for (a, b) in hull.iter().zip(hull.iter().cycle().skip(1)) {
            let d = [b[0] - a[0], b[1] - a[1]];
            let length = d[0].hypot(d[1]);
            if length < 1.0e-6 {
                continue;
            }
            let along = [d[0] / length, d[1] / length];
            let mut frame = Self::along(along, points);
            if frame.size(1) > frame.size(0) {
                frame = Self::along([-along[1], along[0]], points);
            }
            // The elevation reads from left to right, or from the bottom of the plan up.
            let [x, y] = frame.along;
            if x < -1.0e-9 || (x.abs() <= 1.0e-9 && y < 0.0) {
                frame = Self::along([-x, -y], points);
            }
            let area = frame.size(0) * frame.size(1);
            if best.as_ref().is_none_or(|(least, _)| area < least - 1.0e-9) {
                best = Some((area, frame));
            }
        }
        best.map(|(_, f)| f)
    }

    fn along(along: [f64; 2], points: &[[f64; 3]]) -> Self {
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in points {
            let local = [
                p[0] * along[0] + p[1] * along[1],
                p[1] * along[0] - p[0] * along[1],
                p[2],
            ];
            for ((l, h), v) in lo.iter_mut().zip(&mut hi).zip(local) {
                *l = l.min(v);
                *h = h.max(v);
            }
        }
        Self { along, lo, hi }
    }

    fn size(&self, axis: usize) -> f64 {
        self.hi
            .get(axis)
            .zip(self.lo.get(axis))
            .map_or(0.0, |(h, l)| h - l)
    }

    /// A camera that sees all of it, from the front left and above.
    fn camera(&self) -> Camera {
        let half = |k| self.size(k) / 2.0;
        let radius = half(0).hypot(half(1)).hypot(half(2)).max(0.5);
        let [u, v, z]: [f64; 3] =
            std::array::from_fn(|k| self.lo.get(k).copied().unwrap_or_default() + half(k));
        let away = 1.9 * radius;
        let ([x, y], [ex, ey]) = (self.at(u, v), self.at(u - away, v - 1.5 * away));
        Camera {
            eye: [ex, ey, z + away],
            target: [x, y, z],
            perspective: true,
            fov: DEFAULT_FOV,
        }
    }

    /// The point of the plan `u` along and `v` across.
    fn at(&self, u: f64, v: f64) -> [f64; 2] {
        let [x, y] = self.along;
        [u * x - v * y, u * y + v * x]
    }
}

/// The first of [`SCALES`] at which every drawing `(size in meters, room in millimeters)` fits.
pub(crate) fn scale_for(drawings: &[(f64, f64)]) -> f64 {
    SCALES
        .into_iter()
        .find(|s| {
            drawings
                .iter()
                .all(|(size, room)| size * 1000.0 / s <= *room)
        })
        .unwrap_or(200.0)
}

/// The members with their storey and building; the storey is the lowest one of them.
fn places(snapshot: &Snapshot, members: &[ObjectId]) -> Option<(ObjectId, ObjectId)> {
    let mut storeys: Vec<(f64, ObjectId, ObjectId)> = members
        .iter()
        .filter_map(|id| {
            let mut at = *id;
            // A door is owned by its wall, the wall by the storey.
            for _ in 0..4 {
                let object = spatial::get(snapshot, at)?;
                if spatial::type_of(snapshot, at).as_deref() == Some(types::STOREY) {
                    let level = spatial::storey_elevation(snapshot, &object);
                    return Some((level, at, object.header.owner?));
                }
                at = object.header.owner?;
            }
            None
        })
        .collect();
    storeys.sort_by(|a, b| a.0.total_cmp(&b.0));
    storeys.first().map(|(_, s, b)| (*s, *b))
}

fn draw(ctx: &mut Context<'_>, p: DrawSet) -> Result<SetDrawn> {
    draw_with(ctx, p, Listed::Members)
}

/// The set to draw: the one named, or a new one of what is selected.
fn set_for(ctx: &mut Context<'_>, p: DrawSet, tongue: &str) -> Result<ObjectId> {
    match p.set {
        Some(set) => Ok(expect(ctx.snapshot(), set.0, SELECTION_SET)?.id),
        None => {
            let used = selection::all(ctx.snapshot());
            let name = crate::model_view::name_or(p.name, || {
                free_name(&used, 1, |n| defaults::assembly(tongue, n))
            });
            let made = make(
                ctx,
                CreateSet {
                    name,
                    objects: None,
                },
            )?;
            if made.members == 0 {
                return Err(Error::new(codes::NOTHING_SELECTED));
            }
            Ok(made.set.0)
        }
    }
}

/// Draws the set with a list of the category `listed` of its members.
pub(crate) fn draw_with(ctx: &mut Context<'_>, p: DrawSet, listed: Listed) -> Result<SetDrawn> {
    let tongue = language(ctx);
    let set = set_for(ctx, p, &tongue)?;
    let object = expect(ctx.snapshot(), set, SELECTION_SET)?;
    let name = types::text(&object.values, 0)
        .unwrap_or_default()
        .to_owned();
    let members = selection::members(&object.values);
    let empty = || Error::new(codes::SET_NO_BODY).with_arg("set", name.clone());
    let (storey, building) = places(ctx.snapshot(), &members).ok_or_else(empty)?;
    let points = plan::corners(ctx.snapshot(), building, &members);
    let frame = Frame::around(&points).ok_or_else(empty)?;

    let (width, height) =
        sheet::paper(PAPER).ok_or_else(|| Error::new(codes::SHEET_SIZE_INVALID))?;
    // The space above the title block, in two columns and two rows.
    let (columns, rows) = (width - 2.0 * BORDER, height - 2.0 * BORDER - BLOCK_HEIGHT);
    let (left, right) = (columns * LEFT, columns * (1.0 - LEFT));
    let crop = plan_crop(&points).ok_or_else(empty)?;
    let room = rows / 2.0 - TITLE - 2.0 * DIMENSIONS;
    let scale = scale_for(&[
        (frame.size(0), left - HEADS),
        (frame.size(2), room),
        (frame.size(1), right - HEADS),
        (crop.max[0] - crop.min[0], left - TITLE - 2.0 * DIMENSIONS),
        (crop.max[1] - crop.min[1], room),
    ]);

    let plan = plan_of(ctx, storey, &name, scale, (&crop, &frame))?;
    let [front, across, solid] = model_views(ctx, building, &name, scale, &frame)?;
    let views = [plan, front, across, solid];
    for view in views {
        set_setting(ctx, view, selection::SETTING, Some(&set.to_string()))?;
    }
    measure(ctx, (plan, front, across), &members, scale, &frame)?;
    let schedule = parts_list(ctx, set, &name, listed)?;
    let sheet = sheet_of(ctx, &tongue, &name, PAPER)?;
    let (upper, lower) = (
        BORDER + BLOCK_HEIGHT + rows * 0.75 + TITLE / 4.0,
        BORDER + BLOCK_HEIGHT + rows * 0.25 + TITLE / 4.0,
    );
    let (west, east) = (BORDER + left / 2.0, BORDER + left + right / 2.0);
    for (view, x, y) in [
        (front, west, upper),
        (plan, west, lower),
        (across, east, upper),
    ] {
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
    // Under a short list there is room for the 3D view.
    let quarter = rows / 4.0;
    let lines = if listed == Listed::RunParts {
        archbuilder_model::fabrication::parts(ctx.snapshot(), Some(set)).len()
    } else {
        members.len()
    };
    let short = lines <= SHORT_LIST;
    if short {
        let at = (east, BORDER + BLOCK_HEIGHT + quarter / 2.0 + TITLE / 4.0);
        place_solid(ctx, (sheet, solid), at, (right - TITLE, quarter - TITLE))?;
    }
    let list = PlaceItem {
        sheet: IdParam(sheet),
        kind: "schedule".to_owned(),
        schedule: Some(IdParam(schedule)),
        road: None,
        system: None,
        viewport: None,
        x: Some(BORDER + left + TITLE / 4.0),
        y: Some(BORDER + BLOCK_HEIGHT + rows / 2.0),
        size: Some(if short { quarter } else { rows / 2.0 } - TITLE / 2.0),
    };
    // A list that is longer than its place gets a sheet of its own.
    let fits = rows_per_block(rows / 2.0 - TITLE / 2.0) > lines;
    let list_sheet = if short || fits {
        place_item(ctx, list)?;
        None
    } else {
        Some(IdParam(list_sheet(ctx, schedule, &name)?))
    };
    ensure_valid(ctx)?;
    ctx.set_selection_after(vec![sheet]);
    Ok(SetDrawn {
        set: IdParam(set),
        views: views.into_iter().map(IdParam).collect(),
        schedule: IdParam(schedule),
        sheet: IdParam(sheet),
        list_sheet,
    })
}

/// The crop of the plan: the members with the space around them.
fn plan_crop(points: &[[f64; 3]]) -> Option<Crop> {
    let whole = Frame::along([1.0, 0.0], points);
    let [x0, y0, _] = whole.lo;
    let [x1, y1, _] = whole.hi;
    Crop::new([x0 - AROUND, y0 - AROUND], [x1 + AROUND, y1 + AROUND])
}

/// The plan of the members: cut at the usual height, or seen from above when that is not inside
/// them.
fn plan_of(
    ctx: &mut Context<'_>,
    storey: ObjectId,
    name: &str,
    scale: f64,
    (crop, frame): (&Crop, &Frame),
) -> Result<ObjectId> {
    let tongue = language(ctx);
    let level = spatial::get(ctx.snapshot(), storey)
        .map_or(0.0, |s| spatial::storey_elevation(ctx.snapshot(), &s));
    let used = spatial::children(ctx.snapshot(), PLAN_VIEW, storey);
    let title = free_name(&used, 1, |n| {
        defaults::assembly_view(&tongue, name, "plan", n)
    });
    let mut view = PlanView::new(&title);
    view.scale = scale;
    let (low, high) = (frame.lo[2] - level, frame.hi[2] - level);
    if !(low < view.cut && view.cut < high) {
        view.cut = high + AROUND;
        view.top = Some(high + 2.0 * AROUND);
    }
    view.bottom = low.min(0.0);
    view.depth = view.bottom;
    if let Some(at) = Category::ALL.iter().position(|c| *c == Category::Room)
        && let Some(rooms) = view.shown.get_mut(at)
    {
        *rooms = false;
    }
    // Their bubbles would stand in the dimensions; the elevation has them.
    view.hidden = spatial::objects(ctx.snapshot(), GRID)
        .iter()
        .map(|g| g.id)
        .collect();
    let mut values = view.values();
    values.resize(values.len().max(types::plan_view::CROP + 1), None);
    if let Some(slot) = values.get_mut(types::plan_view::CROP) {
        *slot = Some(crop.value());
    }
    create(ctx, PLAN_VIEW, Some(storey), values)
}

/// Puts the 3D view on the sheet with its center at `at`, at the scale that fits the room, in
/// millimeters. A view of members without a drawing of their own stays off it.
fn place_solid(
    ctx: &mut Context<'_>,
    (sheet, view): (ObjectId, ObjectId),
    (x, y): (f64, f64),
    (wide, high): (f64, f64),
) -> Result<()> {
    let object = std::sync::Arc::new(expect(ctx.snapshot(), view, MODEL_VIEW)?);
    let drawn = drawing::view_drawing(ctx.snapshot(), &object, &Cancel::new());
    let Some((lo, hi)) = drawn.and_then(|d| d.bounds()) else {
        return Ok(());
    };
    if let Some(mut settings) = ModelView::from_values(&object.values) {
        settings.scale = scale_for(&[(hi[0] - lo[0], wide), (hi[1] - lo[1], high)]);
        replace(ctx, view, &settings)?;
    }
    let at = PlaceView {
        sheet: IdParam(sheet),
        view: IdParam(view),
        x: Some(x),
        y: Some(y),
        title: None,
        duplicate: false,
    };
    place_view(ctx, at).map(|_| ())
}

/// Writes the overall sizes beside the plan, the elevation and the section, and in the plan the
/// chain of openings along each straight wall.
///
/// shortcut: the overall sizes are free points, right until a member changes; drawing the set again
/// measures it anew. Anchor them to the members when they must follow by themselves.
fn measure(
    ctx: &mut Context<'_>,
    (plan, front, across): (ObjectId, ObjectId, ObjectId),
    members: &[ObjectId],
    scale: f64,
    frame: &Frame,
) -> Result<()> {
    let step = DIMENSIONS * scale / 1000.0;
    let mut walls = 0;
    for id in members {
        if walls == MAX_WALLS || spatial::type_of(ctx.snapshot(), *id).as_deref() != Some(WALL) {
            continue;
        }
        let straight = spatial::get(ctx.snapshot(), *id)
            .and_then(|o| Wall::of(ctx.snapshot(), &o))
            .filter(|w| !w.is_arc());
        let Some(wall) = straight else {
            continue;
        };
        // Above a wall that runs along the drawing, whose title stands below it; else on the side
        // away from the middle.
        let middle = frame.at(
            f64::midpoint(frame.lo[0], frame.hi[0]),
            f64::midpoint(frame.lo[1], frame.hi[1]),
        );
        let (dx, dy) = (wall.end[0] - wall.start[0], wall.end[1] - wall.start[1]);
        let forward = dx * frame.along[0] + dy * frame.along[1];
        let sideways = dy * frame.along[0] - dx * frame.along[1];
        let right = if forward.abs() > sideways.abs() {
            forward < 0.0
        } else {
            dx * (middle[1] - wall.start[1]) - dy * (middle[0] - wall.start[0]) > 1.0e-6
        };
        let away = wall.thickness + step;
        let made = wall_dimension(
            ctx,
            WallDimension {
                view: Some(IdParam(plan)),
                wall: IdParam(*id),
                openings: Some(true),
                walls: Some(false),
                offset: Some(if right { -away } else { away }),
            },
        );
        // A wall of another storey is not in this plan.
        walls += usize::from(made.is_ok());
    }
    let ([u0, v0, z0], [u1, v1, z1]) = (frame.lo, frame.hi);
    let far = if walls > 0 { 2.0 * step } else { step };
    let side = |from: f64, to: f64| {
        let (a, b) = (AROUND, AROUND + to - from);
        [([a, z0], [b, z0]), ([b, z0], [b, z1])]
    };
    let flat = [
        (frame.at(u1, v1), frame.at(u0, v1)),
        (frame.at(u1, v0), frame.at(u1, v1)),
    ];
    // The height stands between the members and the level heads.
    let near = 0.6 * step;
    for (view, lines, away) in [
        (plan, flat, [far, step]),
        (front, side(u0, u1), [step, near]),
        (across, side(v0, v1), [step, near]),
    ] {
        for ((a, b), away) in lines.into_iter().zip(away) {
            let anchors = [a, b].map(|at| AnchorParam {
                role: RoleParam::Free,
                object: None,
                other: None,
                at: Some(at),
            });
            let line = MakeDimension {
                view: Some(IdParam(view)),
                anchors: anchors.to_vec(),
                style: None,
                rotation: None,
                offset: Some(-away),
                text: None,
            };
            dimension(ctx, line)?;
        }
    }
    Ok(())
}

/// The elevation of the long side, the section across the middle and the 3D view.
fn model_views(
    ctx: &mut Context<'_>,
    building: ObjectId,
    name: &str,
    scale: f64,
    frame: &Frame,
) -> Result<[ObjectId; 3]> {
    let tongue = language(ctx);
    let project =
        spatial::project(ctx.snapshot()).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let [u0, v0, z0] = frame.lo;
    let [u1, v1, z1] = frame.hi;
    let middle = f64::midpoint(u0, u1);
    let mut out = [building; 3];
    for (slot, (kind, key, line, depth)) in out.iter_mut().zip([
        (
            ViewKind::Elevation,
            "elevation",
            // Views look to the left of their line.
            Some((
                frame.at(u0 - AROUND, v0 - AROUND),
                frame.at(u1 + AROUND, v0 - AROUND),
            )),
            v1 - v0 + 2.0 * AROUND,
        ),
        (
            ViewKind::Section,
            "section",
            Some((frame.at(middle, v0 - AROUND), frame.at(middle, v1 + AROUND))),
            middle - u0 + AROUND,
        ),
        (ViewKind::ThreeD, "3d", None, 0.0),
    ]) {
        let owner = if line.is_some() { building } else { project.id };
        let used = spatial::children(ctx.snapshot(), MODEL_VIEW, owner);
        let title = free_name(&used, 1, |n| defaults::assembly_view(&tongue, name, key, n));
        let mut view = ModelView::new(&title, kind);
        view.scale = scale;
        if line.is_some() {
            view.line = line;
            view.depth = depth;
            view.crop = true;
            view.bottom = Some(z0 - AROUND);
            view.top = Some(z1 + AROUND);
        } else {
            view.camera = Some(frame.camera());
        }
        *slot = create(ctx, MODEL_VIEW, Some(owner), view.values())?;
    }
    Ok(out)
}

/// A new schedule of the category `listed` of the set, named after it.
pub(crate) fn parts_list(
    ctx: &mut Context<'_>,
    set: ObjectId,
    name: &str,
    listed: Listed,
) -> Result<ObjectId> {
    let tongue = language(ctx);
    let project =
        spatial::project(ctx.snapshot()).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let used = spatial::objects(ctx.snapshot(), SCHEDULE);
    let title = free_name(&used, 1, |n| {
        let kind = if listed == Listed::CutList {
            "cuts"
        } else {
            "parts"
        };
        defaults::assembly_view(&tongue, name, kind, n)
    });
    let mut schedule = Schedule::new(&title, listed);
    schedule.set = Some(set);
    create(ctx, SCHEDULE, Some(project.id), schedule.values())
}

/// A sheet with nothing but `schedule`, on the smallest paper it fits.
pub(crate) fn list_sheet(
    ctx: &mut Context<'_>,
    schedule: ObjectId,
    name: &str,
) -> Result<ObjectId> {
    let item = |(_, _, height): &(&str, f64, f64)| Item {
        file: None,
        kind: ItemKind::Schedule,
        schedule: Some(schedule),
        viewport: None,
        x: BORDER + TITLE / 2.0,
        y: height - BORDER - TITLE / 2.0,
        size: height - 2.0 * BORDER - BLOCK_HEIGHT - TITLE,
        order: 0,
    };
    let [largest, .., smallest, _] = sheet::PAPERS;
    let paper = sheet::PAPERS
        .iter()
        .rev()
        .filter(|p| p.1 >= smallest.1)
        .find(|p| extent(ctx.snapshot(), &item(p))[2] <= p.1 - BORDER)
        .unwrap_or(&largest);
    let place = item(paper);
    let tongue = language(ctx);
    let sheet = sheet_of(ctx, &tongue, name, paper.0)?;
    let list = PlaceItem {
        sheet: IdParam(sheet),
        kind: "schedule".to_owned(),
        schedule: Some(IdParam(schedule)),
        road: None,
        system: None,
        viewport: None,
        x: Some(place.x),
        y: Some(place.y),
        size: Some(place.size),
    };
    place_item(ctx, list)?;
    Ok(sheet)
}

/// A new sheet named after the set, with the first free number.
pub(crate) fn sheet_of(
    ctx: &mut Context<'_>,
    tongue: &str,
    name: &str,
    paper: &str,
) -> Result<ObjectId> {
    let used = spatial::objects(ctx.snapshot(), SHEET);
    let number = (1..100_000)
        .map(|n| defaults::assembly_sheet(tongue, n))
        .find(|n| {
            !used
                .iter()
                .any(|s| types::text(&s.values, types::sheet::NUMBER) == Some(n))
        })
        .unwrap_or_default();
    let sheet = CreateSheet {
        number,
        name: Some(name.to_owned()),
        paper: Some(paper.to_owned()),
        width: None,
        height: None,
        portrait: false,
        date: None,
    };
    Ok(crate::sheet::make(ctx, sheet)?.sheet.0)
}

/// Registers the command of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        SET_DRAW,
        MessageId {
            message_id: "ab-cmd-set-draw-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-set-draw-description",
        }
        .message_id,
        draw,
    ))
}
