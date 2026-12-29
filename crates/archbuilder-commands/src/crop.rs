//! Commands for cropped plans and the views made from a part of another one: callouts, dependent
//! views and the interior elevations of a room.

use std::sync::Arc;

use arc_base::{Cancel, Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::{FieldPath, Object, Value};
use archbuilder_model::crop::{self, Crop};
use archbuilder_model::defaults;
use archbuilder_model::drawing::ViewDrawing;
use archbuilder_model::model_view::{self, ModelView, ViewKind};
use archbuilder_model::plan::{self, Filter};
use archbuilder_model::types::{self, MODEL_VIEW, PLAN_VIEW, ROOM, plan_view as f};
use archbuilder_model::{annotation, names, room, spatial, view};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::structure::{create, ensure_valid, expect, language};
use crate::view::{ViewMade, real_view, set_setting};

/// The identifier of the command that sets or removes the crop of a plan view.
pub const VIEW_SET_CROP: &str = "archbuilder.view.set_crop";
/// The identifier of the command that draws the crop of a plan view through its corners.
pub const VIEW_DRAW_CROP: &str = "archbuilder.view.draw_crop";
/// The identifier of the create-callout command.
pub const VIEW_CREATE_CALLOUT: &str = "archbuilder.view.create_callout";
/// The identifier of the create-dependent-view command.
pub const VIEW_CREATE_DEPENDENT: &str = "archbuilder.view.create_dependent";
/// The identifier of the command that makes the four interior elevations of a room.
pub const VIEW_CREATE_INTERIOR: &str = "archbuilder.view.create_interior_elevations";

/// The identifier of the create-drafting-view command.
pub const VIEW_CREATE_DRAFTING: &str = "archbuilder.view.create_drafting";

/// The scale of a new drafting view.
const DRAFTING_SCALE: f64 = 10.0;

/// How far an interior elevation's line stands back from the middle of its room, as a part of
/// the half width or depth.
const MARKER_BACK: f64 = 0.6;

/// The most elements a rectangle is taken from.
const MAX_ELEMENTS: usize = 1_000;
/// The space around elements a rectangle is taken from, in meters.
const DEFAULT_MARGIN: f64 = 0.5;
/// How far past the face of the wall it looks at an interior elevation reaches, in meters.
const WALL_REACH: f64 = 0.4;

/// Parameters of `archbuilder.view.set_crop`. The rectangle is given by two corners or by
/// elements drawn in the view.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetCrop {
    /// The plan view, or a storey for its first view.
    pub view: IdParam,
    /// One corner.
    #[serde(default)]
    pub from: Option<[f64; 2]>,
    /// The opposite corner.
    #[serde(default)]
    pub to: Option<[f64; 2]>,
    /// Elements to fit the rectangle around, instead of the corners.
    #[serde(default)]
    #[schemars(length(max = 1000))]
    pub elements: Vec<IdParam>,
    /// The space around the elements, in meters; 0.5 m by default.
    #[serde(default)]
    pub margin: Option<f64>,
    /// Removes the crop.
    #[serde(default)]
    pub remove: bool,
}

/// Parameters of `archbuilder.view.draw_crop`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DrawCrop {
    /// The plan view, or a storey for its first view; else the open one.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// The corners of the crop, in order; its edges do not cross.
    #[schemars(length(min = 3, max = 64))]
    pub points: Vec<[f64; 2]>,
}

/// Parameters of `archbuilder.view.create_callout`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateCallout {
    /// The plan view the callout is drawn in, a storey for its first view, or a section or
    /// elevation.
    pub view: IdParam,
    /// One corner; in a section or elevation the length along its line and the height.
    #[serde(default)]
    pub from: Option<[f64; 2]>,
    /// The opposite corner.
    #[serde(default)]
    pub to: Option<[f64; 2]>,
    /// Elements to fit the rectangle around, instead of the corners.
    #[serde(default)]
    #[schemars(length(max = 1000))]
    pub elements: Vec<IdParam>,
    /// The space around the elements, in meters; 0.5 m by default.
    #[serde(default)]
    pub margin: Option<f64>,
    /// The name; else the first free `<view> Callout <n>` in the interface language.
    #[serde(default)]
    #[schemars(length(min = 1, max = 256))]
    pub name: Option<String>,
    /// The scale denominator; else half the view's (twice as large).
    #[serde(default)]
    pub scale: Option<f64>,
}

/// Parameters of `archbuilder.view.create_dependent`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateDependent {
    /// The primary plan view, or a storey for its first view.
    pub view: IdParam,
    /// One corner of the dependent view's crop; without corners and elements it is not cropped.
    #[serde(default)]
    pub from: Option<[f64; 2]>,
    /// The opposite corner.
    #[serde(default)]
    pub to: Option<[f64; 2]>,
    /// Elements to fit the rectangle around, instead of the corners.
    #[serde(default)]
    #[schemars(length(max = 1000))]
    pub elements: Vec<IdParam>,
    /// The space around the elements, in meters; 0.5 m by default.
    #[serde(default)]
    pub margin: Option<f64>,
    /// The name; else the first free `<view> Dependent <n>` in the interface language.
    #[serde(default)]
    #[schemars(length(min = 1, max = 256))]
    pub name: Option<String>,
}

/// Parameters of `archbuilder.view.create_interior_elevations`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateInterior {
    /// The room, which must be enclosed.
    pub room: IdParam,
}

/// What `archbuilder.view.create_interior_elevations` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct InteriorMade {
    /// The new views: looking north, east, south and west.
    pub views: Vec<IdParam>,
}

/// The plan view record `id` names.
fn plan_view(ctx: &mut Context<'_>, id: ObjectId) -> Result<Arc<Object>> {
    let id = real_view(ctx, id)?;
    expect(ctx.snapshot(), id, PLAN_VIEW).map(Arc::new)
}

/// The box around what the view `of`, uncropped, draws of `elements`.
fn around(ctx: &Context<'_>, of: &Arc<Object>, elements: &[IdParam]) -> Option<Crop> {
    let mut bare = (**of).clone();
    if let Some(slot) = bare.values.get_mut(f::CROP) {
        *slot = None;
    }
    let built = plan::build(
        ctx.snapshot(),
        &Arc::new(bare),
        &Filter::default(),
        &Cancel::new(),
    )?;
    let mut primitives = Vec::new();
    for result in built.results() {
        for (p, link) in result.list.primitives.iter().zip(&result.links) {
            if elements.iter().any(|e| e.0 == link.source) {
                primitives.push(p.clone());
            }
        }
    }
    let drawing = ViewDrawing {
        source_revision: 0,
        scale: 1.0,
        primitives,
        texts: Vec::new(),
    };
    let (min, max) = drawing.bounds()?;
    Some(Crop {
        min,
        max,
        outline: Vec::new(),
    })
}

/// The rectangle of the corners `from` and `to`, or around `elements` with `margin`; `None` when
/// none of them is given.
fn rectangle(
    ctx: &Context<'_>,
    view: &Arc<Object>,
    (from, to): (Option<[f64; 2]>, Option<[f64; 2]>),
    elements: &[IdParam],
    margin: Option<f64>,
) -> Result<Option<Crop>> {
    let invalid = || Error::new(codes::VIEW_CROP);
    let margin = margin.unwrap_or(DEFAULT_MARGIN);
    if !(0.0..=1_000.0).contains(&margin) || elements.len() > MAX_ELEMENTS {
        return Err(invalid());
    }
    match (from, to) {
        (Some(a), Some(b)) if elements.is_empty() => Crop::new(a, b).map(Some).ok_or_else(invalid),
        (None, None) if elements.is_empty() => Ok(None),
        (None, None) => {
            let fit = around(ctx, view, elements).ok_or_else(invalid)?;
            Crop::new(
                [fit.min[0] - margin, fit.min[1] - margin],
                [fit.max[0] + margin, fit.max[1] + margin],
            )
            .map(Some)
            .ok_or_else(invalid)
        }
        _ => Err(invalid()),
    }
}

fn set_crop(ctx: &mut Context<'_>, p: SetCrop) -> Result<()> {
    let view = plan_view(ctx, p.view.0)?;
    let rect = rectangle(ctx, &view, (p.from, p.to), &p.elements, p.margin)?;
    if rect.is_some() == p.remove {
        return Err(Error::new(codes::VIEW_CROP));
    }
    write_crop(ctx, view.id, rect.as_ref())
}

/// Gives the plan view `view` the crop `new`, or none.
fn write_crop(ctx: &mut Context<'_>, view: ObjectId, new: Option<&Crop>) -> Result<()> {
    ctx.txn()?
        .modify(view, FieldPath::new("crop_box"), new.map(Crop::value))?;
    let outline = new.and_then(Crop::outline_text);
    set_setting(ctx, view, crop::OUTLINE_SETTING, outline.as_deref())?;
    ensure_valid(ctx)
}

fn draw_crop(ctx: &mut Context<'_>, p: DrawCrop) -> Result<()> {
    let view = crate::annotation::view_of(ctx, p.view)?;
    let new = Crop::polygon(&p.points).ok_or_else(|| Error::new(codes::VIEW_CROP))?;
    write_crop(ctx, view, Some(&new))
}

/// A plan view made from `parent`: its record with the given name, crop and parent.
fn part_of(
    ctx: &mut Context<'_>,
    parent: &Arc<Object>,
    mut values: Vec<Option<Value>>,
    name: Option<String>,
    rect: Option<Crop>,
    dependent: bool,
) -> Result<ViewMade> {
    let storey = parent.header.owner;
    let base = types::text(&parent.values, f::NAME)
        .unwrap_or_default()
        .to_owned();
    let siblings = storey
        .map(|s| spatial::children(ctx.snapshot(), PLAN_VIEW, s))
        .unwrap_or_default();
    let tongue = language(ctx);
    let name = match name.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()) {
        Some(name) => name,
        None => (1..)
            .map(|n| defaults::part_view(&tongue, &base, dependent, n))
            .find(|name| {
                !siblings
                    .iter()
                    .any(|v| types::text(&v.values, f::NAME).is_some_and(|n| names::same(n, name)))
            })
            .unwrap_or_default(),
    };
    values.resize(values.len().max(f::DEPENDENT + 1), None);
    for (at, value) in [
        (f::NAME, Some(Value::String(name))),
        (f::CROP, rect.map(|r| r.value())),
        (f::PARENT, Some(Value::Reference(parent.id))),
        (f::DEPENDENT, dependent.then_some(Value::Bool(true))),
    ] {
        if let Some(slot) = values.get_mut(at) {
            *slot = value;
        }
    }
    let id = create(ctx, PLAN_VIEW, storey, values)?;
    ensure_valid(ctx)?;
    ctx.set_selection_after(vec![id]);
    Ok(ViewMade { view: IdParam(id) })
}

/// The rectangle of a callout in the drawing of the section or elevation `view`.
fn side_rectangle(ctx: &Context<'_>, view: ObjectId, p: &CreateCallout) -> Option<Crop> {
    let margin = p.margin.unwrap_or(DEFAULT_MARGIN);
    if !(0.0..=1_000.0).contains(&margin) || p.elements.len() > MAX_ELEMENTS {
        return None;
    }
    match (p.from, p.to, p.elements.is_empty()) {
        (Some(a), Some(b), true) => Crop::new(a, b),
        (None, None, false) => {
            let (low, high) = p
                .elements
                .iter()
                .filter_map(|e| annotation::side_extent(ctx.snapshot(), view, e.0))
                .reduce(|(a, b), (c, d)| {
                    (
                        [a[0].min(c[0]), a[1].min(c[1])],
                        [b[0].max(d[0]), b[1].max(d[1])],
                    )
                })?;
            Crop::new(low.map(|v| v - margin), high.map(|v| v + margin))
        }
        _ => None,
    }
}

/// A callout of a section or elevation: the part of it inside the rectangle as a view of its own.
fn side_callout(ctx: &mut Context<'_>, p: CreateCallout) -> Result<ViewMade> {
    let parent = expect(ctx.snapshot(), p.view.0, MODEL_VIEW)?;
    let view = model_view::effective(ctx.snapshot(), &parent)
        .filter(ModelView::is_drawing)
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let rect = side_rectangle(ctx, parent.id, &p).ok_or_else(|| Error::new(codes::VIEW_CROP))?;
    let (low, high) = types::VIEW_SCALE_RANGE;
    let scale = p.scale.unwrap_or((view.scale / 2.0).clamp(low, high));
    if !(low..=high).contains(&scale) {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    let owner = parent
        .header
        .owner
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let used = spatial::children(ctx.snapshot(), MODEL_VIEW, owner);
    let tongue = language(ctx);
    let name = crate::model_view::name_or(p.name, || {
        crate::model_view::free_name(&used, 1, |n| {
            defaults::part_view(&tongue, &view.name, false, n)
        })
    });
    let part = ModelView {
        name,
        ..view
            .part(rect.min, rect.max, scale)
            .ok_or_else(|| Error::new(codes::VIEW_CROP))?
    };
    let made = crate::model_view::made(ctx, owner, &part)?;
    let steps = model_view::steps_text(&part.steps);
    set_setting(
        ctx,
        made.view.0,
        model_view::STEPS_SETTING,
        steps.as_deref(),
    )?;
    let of = parent.id.to_string();
    set_setting(ctx, made.view.0, model_view::CALLOUT_SETTING, Some(&of))?;
    Ok(made)
}

fn create_callout(ctx: &mut Context<'_>, p: CreateCallout) -> Result<ViewMade> {
    if model_view::is_model_view(ctx.snapshot(), p.view.0) {
        return side_callout(ctx, p);
    }
    let parent = plan_view(ctx, p.view.0)?;
    let rect = rectangle(ctx, &parent, (p.from, p.to), &p.elements, p.margin)?
        .ok_or_else(|| Error::new(codes::VIEW_CROP))?;
    let settings = view::settings_of(ctx.snapshot(), &parent)
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let (low, high) = types::VIEW_SCALE_RANGE;
    let scale = p.scale.unwrap_or((settings.scale / 2.0).clamp(low, high));
    if !(low..=high).contains(&scale) {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    let mut values = crop::effective(ctx.snapshot(), &parent).values.clone();
    // A callout has a scale of its own, so a template that sets one is not taken over.
    let template_scales =
        archbuilder_model::graphics::template_of(ctx.snapshot(), PLAN_VIEW, &values)
            .is_some_and(|t| t.scale.is_some());
    if let Some(slot) = values.get_mut(f::TEMPLATE).filter(|_| template_scales) {
        *slot = None;
    }
    if let Some(slot) = values.get_mut(f::SCALE) {
        *slot = Some(Value::F64(scale));
    }
    part_of(ctx, &parent, values, p.name, Some(rect), false)
}

fn create_dependent(ctx: &mut Context<'_>, p: CreateDependent) -> Result<ViewMade> {
    let parent = plan_view(ctx, p.view.0)?;
    if crop::is_dependent(&parent.values) {
        return Err(Error::new(codes::KIND_MISMATCH));
    }
    let rect = rectangle(ctx, &parent, (p.from, p.to), &p.elements, p.margin)?;
    let values = parent.values.clone();
    part_of(ctx, &parent, values, p.name, rect, true)
}

/// Parameters of `archbuilder.view.create_drafting`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateDrafting {
    /// The name; else the first free `Drafting <n>` in the interface language.
    #[serde(default)]
    #[schemars(length(min = 1, max = 256))]
    pub name: Option<String>,
    /// The scale denominator; 1:10 by default.
    #[serde(default)]
    pub scale: Option<f64>,
}

fn create_drafting(ctx: &mut Context<'_>, p: CreateDrafting) -> Result<ViewMade> {
    let id = drafting_view(ctx, p.name, p.scale.unwrap_or(DRAFTING_SCALE))?;
    ensure_valid(ctx)?;
    ctx.set_selection_after(vec![id]);
    Ok(ViewMade { view: IdParam(id) })
}

/// Makes a drafting view of 1:`scale`; without a name it gets the first free one.
pub(crate) fn drafting_view(
    ctx: &mut Context<'_>,
    name: Option<String>,
    scale: f64,
) -> Result<ObjectId> {
    let storey = spatial::lowest_storey(ctx.snapshot())
        .map(|s| s.id)
        .ok_or_else(|| Error::new(codes::NO_BUILDING))?;
    let (low, high) = types::VIEW_SCALE_RANGE;
    if !(low..=high).contains(&scale) {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    let siblings = spatial::children(ctx.snapshot(), PLAN_VIEW, storey);
    let tongue = language(ctx);
    let name = match name.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()) {
        Some(name) => name,
        None => (1..)
            .map(|n| defaults::drafting(&tongue, n))
            .find(|name| {
                !siblings
                    .iter()
                    .any(|v| types::text(&v.values, f::NAME).is_some_and(|n| names::same(n, name)))
            })
            .unwrap_or_default(),
    };
    let mut values = view::PlanView::new(&name).values();
    values.resize(values.len().max(f::DRAFTING + 1), None);
    for (at, value) in [
        (f::SCALE, Value::F64(scale)),
        (f::DRAFTING, Value::Bool(true)),
    ] {
        if let Some(slot) = values.get_mut(at) {
            *slot = Some(value);
        }
    }
    create(ctx, PLAN_VIEW, Some(storey), values)
}

pub(crate) fn create_interior(ctx: &mut Context<'_>, p: CreateInterior) -> Result<InteriorMade> {
    let record = expect(ctx.snapshot(), p.room.0, ROOM)?;
    let not_enclosed = || Error::new(codes::ROOM_NOT_ENCLOSED);
    let storey = record.header.owner.ok_or_else(not_enclosed)?;
    let entry = room::of_storey(ctx.snapshot(), storey)
        .into_iter()
        .find(|e| e.id == record.id)
        .ok_or_else(not_enclosed)?;
    let building = spatial::get(ctx.snapshot(), storey)
        .and_then(|s| s.header.owner)
        .ok_or_else(not_enclosed)?;
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for point in &entry.footprint.polygon {
        for axis in 0..2 {
            lo[axis] = lo[axis].min(point[axis]);
            hi[axis] = hi[axis].max(point[axis]);
        }
    }
    if Crop::new(lo, hi).is_none() {
        return Err(not_enclosed());
    }
    let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let half = [(hi[0] - lo[0]) / 2.0, (hi[1] - lo[1]) / 2.0];
    // A view looks to the left of its line: north, east, south, west. Each line stands back
    // from the middle of the room, so the markers leave the room's tag free.
    let back = [half[0] * MARKER_BACK, half[1] * MARKER_BACK];
    let (south, west) = (mid[1] - back[1], mid[0] - back[0]);
    let (north, east) = (mid[1] + back[1], mid[0] + back[0]);
    let lines = [
        ([lo[0], south], [hi[0], south], half[1] + back[1]),
        ([west, hi[1]], [west, lo[1]], half[0] + back[0]),
        ([hi[0], north], [lo[0], north], half[1] + back[1]),
        ([east, lo[1]], [east, hi[1]], half[0] + back[0]),
    ];
    let tongue = language(ctx);
    let room_name = types::text(&record.values, 0)
        .unwrap_or_default()
        .to_owned();
    let existing = spatial::children(ctx.snapshot(), MODEL_VIEW, building);
    let used: Vec<String> = existing
        .iter()
        .filter_map(|v| types::text(&v.values, 0).map(str::to_owned))
        .collect();
    let mut views = Vec::new();
    for (side, (start, end, reach)) in lines.into_iter().enumerate() {
        // Asked again for the same room, the elevation it already has is kept.
        let same = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1.0e-6;
        if let Some(found) = existing.iter().find(|v| {
            ModelView::from_values(&v.values).is_some_and(|v| {
                v.line.is_some_and(|(a, b)| same(a, start) && same(b, end))
                    && v.bottom.is_some_and(|z| (z - entry.base).abs() < 1.0e-6)
            })
        }) {
            views.push(IdParam(found.id));
            continue;
        }
        let base = defaults::interior_elevation(&tongue, &room_name, side);
        let name = std::iter::once(base.clone())
            .chain((2..).map(|n| format!("{base} {n}")))
            .find(|name| !used.iter().any(|u| names::same(u, name)))
            .unwrap_or_default();
        let mut elevation = ModelView::new(&name, ViewKind::Elevation);
        elevation.line = Some((start, end));
        elevation.depth = reach + WALL_REACH;
        elevation.scale = 50.0;
        elevation.bottom = Some(entry.base);
        elevation.top = Some(entry.top);
        views.push(IdParam(create(
            ctx,
            MODEL_VIEW,
            Some(building),
            elevation.values(),
        )?));
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(views.iter().map(|v| v.0).collect());
    Ok(InteriorMade { views })
}

fn spec<P, R, F>(id: &str, label: Msg, description: Msg, run: F) -> CommandSpec
where
    P: serde::de::DeserializeOwned + JsonSchema,
    R: Serialize + JsonSchema,
    F: Fn(&mut Context<'_>, P) -> Result<R> + Send + Sync + 'static,
{
    CommandSpec::new(id, label.message_id, description.message_id, run)
}

struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(spec(
        VIEW_SET_CROP,
        Msg {
            message_id: "ab-cmd-view-crop-label",
        },
        Msg {
            message_id: "ab-cmd-view-crop-description",
        },
        set_crop,
    ))?;
    registry.register(spec(
        VIEW_CREATE_CALLOUT,
        Msg {
            message_id: "ab-cmd-callout-label",
        },
        Msg {
            message_id: "ab-cmd-callout-description",
        },
        create_callout,
    ))?;
    registry.register(
        spec(
            VIEW_DRAW_CROP,
            Msg {
                message_id: "ab-cmd-draw-crop-label",
            },
            Msg {
                message_id: "ab-cmd-draw-crop-description",
            },
            draw_crop,
        )
        .with_prompt(Arc::new(crate::detail::PathPrompt {
            least: 3,
            most: crop::MAX_CORNERS,
        })),
    )?;
    registry.register(spec(
        VIEW_CREATE_DEPENDENT,
        Msg {
            message_id: "ab-cmd-dependent-label",
        },
        Msg {
            message_id: "ab-cmd-dependent-description",
        },
        create_dependent,
    ))?;
    registry.register(spec(
        VIEW_CREATE_DRAFTING,
        Msg {
            message_id: "ab-cmd-drafting-label",
        },
        Msg {
            message_id: "ab-cmd-drafting-description",
        },
        create_drafting,
    ))?;
    registry.register(spec(
        VIEW_CREATE_INTERIOR,
        Msg {
            message_id: "ab-cmd-interior-elevations-label",
        },
        Msg {
            message_id: "ab-cmd-interior-elevations-description",
        },
        create_interior,
    ))
}
