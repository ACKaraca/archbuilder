//! The commands that make and change model views other than plans: `archbuilder.view.create_3d`,
//! `archbuilder.view.create_section`, `archbuilder.view.create_stepped_section`, `archbuilder.view.create_elevations` (the four elevations of
//! a building), `archbuilder.view.set_camera` (the camera of a 3D view) and
//! `archbuilder.view.set_section_box`. Renaming, duplicating, deleting, hiding elements in and
//! setting one field of a model view are the plan view commands of [`crate::view`].
//!
//! Each is one transaction, so one undo step. Coordinates are project coordinates in meters.

use arc_base::{Error, ObjectId, Result};
use arc_command::prompt::{Accept, PointDims, PromptSequence, PromptStep};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use archbuilder_model::model_view::{
    self as mv, Camera, DEFAULT_FOV, DEPTH_RANGE, FOV_RANGE, ModelView, ViewKind, VisualStyle,
};
use archbuilder_model::types::{BUILDING, COORDINATE_RANGE, MODEL_VIEW};
use archbuilder_model::{names, spatial, types};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::structure::{create, ensure_valid, expect, language};
use crate::view::ViewMade;

/// The identifier of the command that makes a 3D view.
pub const VIEW_CREATE_3D: &str = "archbuilder.view.create_3d";
/// The identifier of the command that makes a section.
pub const VIEW_CREATE_SECTION: &str = "archbuilder.view.create_section";
/// The identifier of the command that makes a section whose cut has steps.
pub const VIEW_CREATE_STEPPED: &str = "archbuilder.view.create_stepped_section";
/// The identifier of the command that changes the cut of a section or elevation.
pub const VIEW_SET_LINE: &str = "archbuilder.view.set_line";
/// The identifier of the command that makes the four elevations of a building.
pub const VIEW_CREATE_ELEVATIONS: &str = "archbuilder.view.create_elevations";
/// The identifier of the command that makes a presentation view of a section or elevation.
pub const VIEW_PRESENT: &str = "archbuilder.view.present";
/// The identifier of the command that sets the camera of a 3D view.
pub const VIEW_SET_CAMERA: &str = "archbuilder.view.set_camera";
/// The identifier of the command that sets or clears the section box of a 3D view.
pub const VIEW_SET_SECTION_BOX: &str = "archbuilder.view.set_section_box";

fn coordinate(v: f64) -> Result<f64> {
    if v.is_finite() && v >= COORDINATE_RANGE.0 && v <= COORDINATE_RANGE.1 {
        Ok(v)
    } else {
        Err(Error::new(codes::VALUE_INVALID))
    }
}

fn point<const N: usize>(p: [f64; N]) -> Result<[f64; N]> {
    for v in p {
        coordinate(v)?;
    }
    Ok(p)
}

/// The first free name `make(n)` for `n` from `from`, among `used`.
pub(crate) fn free_name(
    used: &[std::sync::Arc<arc_doc::Object>],
    from: usize,
    make: impl Fn(usize) -> String,
) -> String {
    let taken = |name: &str| {
        used.iter()
            .any(|v| types::text(&v.values, 0).is_some_and(|n| names::same(n, name)))
    };
    (from..)
        .take(100_000)
        .map(make)
        .find(|n| !taken(n))
        .unwrap_or_default()
}

/// The building `id` names, else the first one.
fn building_of(ctx: &Context<'_>, id: Option<IdParam>) -> Result<ObjectId> {
    match id {
        Some(IdParam(id)) => Ok(expect(ctx.snapshot(), id, BUILDING)?.id),
        None => spatial::buildings(ctx.snapshot())
            .first()
            .map(|b| b.id)
            .ok_or_else(|| Error::new(codes::KIND_MISMATCH)),
    }
}

pub(crate) fn name_or(given: Option<String>, default: impl FnOnce() -> String) -> String {
    given
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(default)
}

/// Parameters of `archbuilder.view.create_3d`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Create3d {
    /// The name; else the first free `3D View <n>` in the interface language.
    #[serde(default)]
    #[schemars(length(min = 1, max = 256))]
    pub name: Option<String>,
    /// The eye of the camera; with `target`, the view keeps this camera.
    #[serde(default)]
    pub eye: Option<[f64; 3]>,
    /// The point the camera looks at.
    #[serde(default)]
    pub target: Option<[f64; 3]>,
    /// Perspective (the default), else orthographic.
    #[serde(default)]
    pub perspective: Option<bool>,
    /// The vertical field of view in radians.
    #[serde(default)]
    pub fov: Option<f64>,
    /// The visual style, by its name in a view record.
    #[serde(default)]
    pub style: Option<String>,
    /// Display settings the view starts with, as named settings of a view.
    #[serde(default)]
    pub look: std::collections::BTreeMap<String, String>,
}

fn camera_of(
    eye: [f64; 3],
    target: [f64; 3],
    perspective: Option<bool>,
    fov: Option<f64>,
) -> Result<Camera> {
    let (eye, target) = (point(eye)?, point(target)?);
    let fov = fov.unwrap_or(DEFAULT_FOV);
    let apart = eye.iter().zip(&target).any(|(a, b)| (a - b).abs() > 1e-6);
    if !(apart && fov.is_finite() && fov >= FOV_RANGE.0 && fov <= FOV_RANGE.1) {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    Ok(Camera {
        eye,
        target,
        perspective: perspective.unwrap_or(true),
        fov,
    })
}

pub(crate) fn create_3d(ctx: &mut Context<'_>, p: Create3d) -> Result<ViewMade> {
    let project =
        spatial::project(ctx.snapshot()).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let camera = match (p.eye, p.target) {
        (Some(eye), Some(target)) => Some(camera_of(eye, target, p.perspective, p.fov)?),
        (None, None) => None,
        _ => return Err(Error::new(arc_command::error::codes::PARAMS_INVALID)),
    };
    let tongue = language(ctx);
    let used = spatial::children(ctx.snapshot(), MODEL_VIEW, project.id);
    let name = name_or(p.name, || {
        free_name(&used, 1, |n| {
            archbuilder_model::defaults::view_3d(&tongue, n)
        })
    });
    let mut view = ModelView::new(&name, ViewKind::ThreeD);
    view.camera = camera;
    if let Some(name) = p.style {
        view.style = VisualStyle::ALL
            .into_iter()
            .find(|s| s.name() == name)
            .ok_or_else(|| Error::new(codes::VALUE_INVALID))?;
    }
    let made = made(ctx, project.id, &view)?;
    for (key, value) in &p.look {
        crate::view::set_setting(ctx, made.view.0, key, Some(value))?;
    }
    Ok(made)
}

pub(crate) fn made(ctx: &mut Context<'_>, owner: ObjectId, view: &ModelView) -> Result<ViewMade> {
    let id = create(ctx, MODEL_VIEW, Some(owner), view.values())?;
    ensure_valid(ctx)?;
    ctx.set_selection_after(vec![id]);
    Ok(ViewMade { view: IdParam(id) })
}

/// Parameters of `archbuilder.view.create_section`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateSection {
    /// The start of the section line in plan; the section looks to the left of start to end.
    pub start: [f64; 2],
    /// The end of the section line.
    pub end: [f64; 2],
    /// The far clip distance behind the cut, in meters; 20 m by default.
    #[serde(default)]
    pub depth: Option<f64>,
    /// The name; else the first free `Section <n>` in the interface language.
    #[serde(default)]
    #[schemars(length(min = 1, max = 256))]
    pub name: Option<String>,
    /// The building the section belongs to; else the first.
    #[serde(default)]
    pub building: Option<IdParam>,
}

fn create_section(ctx: &mut Context<'_>, p: CreateSection) -> Result<ViewMade> {
    let building = building_of(ctx, p.building)?;
    let depth = p.depth.unwrap_or(mv::SECTION_DEPTH);
    if !(depth.is_finite() && depth >= DEPTH_RANGE.0 && depth <= DEPTH_RANGE.1) {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    let tongue = language(ctx);
    let used = spatial::children(ctx.snapshot(), MODEL_VIEW, building);
    let name = name_or(p.name, || {
        free_name(&used, 1, |n| {
            archbuilder_model::defaults::section(&tongue, n)
        })
    });
    let mut view = ModelView::new(&name, ViewKind::Section);
    view.line = Some((point(p.start)?, point(p.end)?));
    view.depth = depth;
    made(ctx, building, &view)
}

/// Parameters of `archbuilder.view.create_stepped_section`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateStepped {
    /// The corners of the cut in plan, from its start to its end. The first two give the direction
    /// of the section, which looks to the left of it; each later leg runs along that direction or
    /// across it, whichever it is nearer to.
    #[schemars(length(min = 2, max = 64))]
    pub points: Vec<[f64; 2]>,
    /// The far clip distance behind the first stretch, in meters; 20 m by default.
    #[serde(default)]
    pub depth: Option<f64>,
    /// The name; else the first free `Section <n>` in the interface language.
    #[serde(default)]
    #[schemars(length(min = 1, max = 256))]
    pub name: Option<String>,
    /// The building the section belongs to; else the first.
    #[serde(default)]
    pub building: Option<IdParam>,
}

/// The end of the line of a stepped section, and its steps.
type Stepped = ([f64; 2], Vec<(f64, f64)>);

/// The end of the line of a stepped section through `points` and its steps; `None` when it does
/// not run on along its first leg.
fn stepped(points: &[[f64; 2]]) -> Option<Stepped> {
    let ([a, b], rest) = (points.first_chunk::<2>()?, points.get(2..)?);
    let length = (b[0] - a[0]).hypot(b[1] - a[1]);
    if length < types::MIN_WALL_LENGTH {
        return None;
    }
    let along = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
    let (mut s, mut offset) = (length, 0.0);
    let mut steps: Vec<(f64, f64)> = Vec::new();
    for p in rest {
        let d = [p[0] - a[0], p[1] - a[1]];
        let (x, y) = (
            d[0] * along[0] + d[1] * along[1],
            d[1] * along[0] - d[0] * along[1],
        );
        // A step of no size, as a stretch taken in line with its neighbor leaves.
        if (x - s).abs() < 1.0e-6 && (y - offset).abs() < 1.0e-6 {
            continue;
        }
        if (x - s).abs() >= (y - offset).abs() {
            if x <= s {
                return None;
            }
            s = x;
        } else {
            offset = y;
            // Two legs across in a row are one step.
            steps.retain(|(at, _)| *at < s);
            steps.push((s, offset));
        }
    }
    // A leg across at the end steps nothing.
    steps.retain(|(at, _)| *at < s);
    Some(([a[0] + along[0] * s, a[1] + along[1] * s], steps))
}

fn create_stepped(ctx: &mut Context<'_>, p: CreateStepped) -> Result<ViewMade> {
    for at in &p.points {
        point(*at)?;
    }
    let invalid = || Error::new(codes::VALUE_INVALID);
    let start = *p.points.first().ok_or_else(invalid)?;
    let (end, steps) = stepped(&p.points)
        .filter(|(_, steps)| steps.len() <= mv::MAX_STEPS)
        .ok_or_else(invalid)?;
    let depth = p.depth.unwrap_or(mv::SECTION_DEPTH);
    // Every stretch sees something behind its cut.
    if steps.iter().any(|(_, o)| *o > depth - DEPTH_RANGE.0) {
        return Err(invalid());
    }
    let made = create_section(
        ctx,
        CreateSection {
            start,
            end,
            depth: Some(depth),
            name: p.name,
            building: p.building,
        },
    )?;
    let text = mv::steps_text(&steps);
    crate::view::set_setting(ctx, made.view.0, mv::STEPS_SETTING, text.as_deref())?;
    Ok(made)
}

/// Parameters of `archbuilder.view.set_line`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetLine {
    /// The section or elevation.
    pub view: IdParam,
    /// The corners of its cut in plan, from its start to its end, as in
    /// `archbuilder.view.create_stepped_section`; an elevation has two.
    #[schemars(length(min = 2, max = 64))]
    pub points: Vec<[f64; 2]>,
    /// The far clip distance behind the first stretch, in meters; else as it is.
    #[serde(default)]
    pub depth: Option<f64>,
}

fn set_line(ctx: &mut Context<'_>, p: SetLine) -> Result<()> {
    for at in &p.points {
        point(*at)?;
    }
    let invalid = || Error::new(codes::VALUE_INVALID);
    let id = p.view.0;
    let object = expect(ctx.snapshot(), id, MODEL_VIEW)?;
    let old = ModelView::from_values(&object.values)
        .filter(ModelView::is_drawing)
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let start = *p.points.first().ok_or_else(invalid)?;
    let (end, steps) = stepped(&p.points)
        .filter(|(_, steps)| {
            steps.len() <= mv::MAX_STEPS && (old.kind == ViewKind::Section || steps.is_empty())
        })
        .ok_or_else(invalid)?;
    let depth = p.depth.unwrap_or(old.depth);
    if !(DEPTH_RANGE.0..=DEPTH_RANGE.1).contains(&depth)
        || steps.iter().any(|(_, o)| *o > depth - DEPTH_RANGE.0)
    {
        return Err(invalid());
    }
    let new = ModelView {
        line: Some((start, end)),
        depth,
        ..old.clone()
    };
    replace(ctx, id, &new)?;
    let text = mv::steps_text(&steps);
    crate::view::set_setting(ctx, id, mv::STEPS_SETTING, text.as_deref())?;
    // What is drawn over the view is measured from the start of its line, so it stays where it is
    // on the building while the view looks the same way.
    let (a, b) = (old.looking(), new.looking());
    let shift = old.local(start).map_or(0.0, |p| p[0]);
    if a[0] * b[0] + a[1] * b[1] > 1.0 - 1.0e-9 && shift.abs() > 1.0e-9 {
        for entry in archbuilder_model::annotation::of_view(ctx.snapshot(), id) {
            let mut a = entry.annotation.clone();
            for at in a
                .anchors
                .iter_mut()
                .map(|n| &mut n.at)
                .chain(&mut a.position)
            {
                at[0] -= shift;
            }
            for (field, at) in [
                ("anchors", types::annotation::ANCHORS),
                ("x", types::annotation::X),
            ] {
                let value = a.values().into_iter().nth(at).flatten();
                ctx.txn()?
                    .modify(entry.id, arc_doc::FieldPath::new(field), value)?;
            }
        }
    }
    ensure_valid(ctx)
}

/// Parameters of `archbuilder.view.create_elevations`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateElevations {
    /// The building; else the first.
    #[serde(default)]
    pub building: Option<IdParam>,
}

/// What `archbuilder.view.create_elevations` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ElevationsMade {
    /// The new views: north, east, south and west.
    pub views: Vec<IdParam>,
}

fn create_elevations(ctx: &mut Context<'_>, p: CreateElevations) -> Result<ElevationsMade> {
    let building = building_of(ctx, p.building)?;
    // An empty building gets elevations around a 10 m square at the origin.
    let (lo, hi) =
        mv::bounds(ctx.snapshot(), Some(building)).unwrap_or(([0.0, 0.0, 0.0], [10.0, 10.0, 3.0]));
    let tongue = language(ctx);
    let used = spatial::children(ctx.snapshot(), MODEL_VIEW, building);
    let mut views = Vec::new();
    for (side, start, end) in mv::elevation_lines([lo[0], lo[1]], [hi[0], hi[1]]) {
        // An elevation that already looks from this side stays the one of the side.
        let looks = |a: [f64; 2], b: [f64; 2]| {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let length = dx.hypot(dy).max(1.0e-9);
            [dx / length, dy / length]
        };
        let wanted = looks(start, end);
        let there = used.iter().find(|v| {
            ModelView::from_values(&v.values)
                .filter(|v| v.kind == ViewKind::Elevation)
                .and_then(|v| v.line)
                .is_some_and(|(a, b)| {
                    let d = looks(a, b);
                    (d[0] - wanted[0]).hypot(d[1] - wanted[1]) < 1.0e-6
                })
        });
        if let Some(there) = there {
            views.push(IdParam(there.id));
            continue;
        }
        let base = archbuilder_model::defaults::elevation(&tongue, side);
        let name = free_name(&used, 1, |n| {
            if n == 1 {
                base.clone()
            } else {
                format!("{base} {n}")
            }
        });
        let mut view = ModelView::new(&name, ViewKind::Elevation);
        view.line = Some((point(start)?, point(end)?));
        // The far clip reaches past the far side of the building.
        view.depth = ((hi[0] - lo[0]).max(hi[1] - lo[1]) + 2.0 * mv::ELEVATION_OFFSET)
            .clamp(DEPTH_RANGE.0, DEPTH_RANGE.1);
        let id = create(ctx, MODEL_VIEW, Some(building), view.values())?;
        views.push(IdParam(id));
    }
    ensure_valid(ctx)?;
    Ok(ElevationsMade { views })
}

/// How far the ground is seen under the lowest level of a cut building, in meters.
const UNDER: f64 = 1.5;
/// How far a cut view reaches over the top of the walls, for the roof, in meters.
const OVER: f64 = 30.0;

/// Parameters of `archbuilder.view.present`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Present {
    /// The section or elevation.
    pub view: IdParam,
    /// The name of the new view; else a free one from the name of the section or elevation.
    #[serde(default)]
    #[schemars(length(min = 1, max = 256))]
    pub name: Option<String>,
    /// Whether the building is seen in perspective; a section is by default, an elevation is not.
    #[serde(default)]
    pub perspective: Option<bool>,
    /// Whether people and trees stand in it; they do by default.
    #[serde(default)]
    pub entourage: Option<bool>,
}

/// The time of the longest day at which the sun comes nearest to the upper left of a view that
/// looks along `looking`, and the setting with it.
fn light(true_north: f64, looking: [f64; 2]) -> archbuilder_model::sun::Setting {
    let base = archbuilder_model::sun::Setting::default();
    let right = [looking[1], -looking[0]];
    let want = [-looking[0] - right[0], -looking[1] - right[1], 1.0];
    let score = |s: &archbuilder_model::sun::Setting| {
        let d = archbuilder_model::sun::toward(true_north, s);
        d.iter().zip(&want).map(|(a, b)| a * b).sum::<f64>()
    };
    (5..=20)
        .flat_map(|hour| [0, 30].map(|minute| (hour, minute)))
        .map(|time| archbuilder_model::sun::Setting { time, ..base })
        .filter(|s| s.position().altitude > 0.1)
        .max_by(|a, b| score(a).total_cmp(&score(b)))
        .unwrap_or(base)
}

/// A camera before the line of the section or elevation `drawn`, with the building
/// from `lo` to `hi` high in it.
fn before(drawn: &ModelView, [lo, hi]: [f64; 2], perspective: bool) -> Option<Camera> {
    let ((a, b), width, look) = (drawn.line?, drawn.width(), drawn.looking());
    let high = (hi - lo).max(1.0);
    let away = (0.9 * width).max(1.3 * high);
    // The line is seen whole in a window that is wider than high.
    let height = (1.3 * high).max(width / 1.6);
    let middle = f64::midpoint(lo, hi);
    let target = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1]), middle];
    Some(Camera {
        eye: [
            target[0] - look[0] * away,
            target[1] - look[1] * away,
            middle,
        ],
        target,
        perspective,
        fov: (2.0 * (height / 2.0 / away).atan()).clamp(FOV_RANGE.0, FOV_RANGE.1),
    })
}

fn present(ctx: &mut Context<'_>, p: Present) -> Result<ViewMade> {
    let object = expect(ctx.snapshot(), p.view.0, MODEL_VIEW)?;
    let mismatch = || Error::new(codes::KIND_MISMATCH);
    let drawn = ModelView::from_values(&object.values)
        .filter(ModelView::is_drawing)
        .ok_or_else(mismatch)?;
    let project = spatial::project(ctx.snapshot()).ok_or_else(mismatch)?;
    let cut = drawn.kind == ViewKind::Section;
    let (a, b) = drawn.line.ok_or_else(mismatch)?;
    let look = drawn.looking();
    // The box that cuts a 3D view lies along x and y.
    if cut && look[0].abs().min(look[1].abs()) > 1.0e-6 {
        return Err(Error::new(codes::VIEW_SKEWED));
    }
    let owner = object.header.owner;
    let (lo, hi) = mv::bounds(ctx.snapshot(), owner)
        .or_else(|| mv::bounds(ctx.snapshot(), None))
        .unwrap_or(([0.0; 3], [10.0, 10.0, 3.0]));
    let mut view = ModelView::new(
        &name_or(p.name, || {
            let used = spatial::children(ctx.snapshot(), MODEL_VIEW, project.id);
            free_name(&used, 2, |n| format!("{} {n}", drawn.name))
        }),
        ViewKind::ThreeD,
    );
    view.scale = drawn.scale;
    view.style = mv::VisualStyle::ShadedEdges;
    view.camera = before(&drawn, [lo[2], hi[2]], p.perspective.unwrap_or(cut));
    if cut {
        // shortcut: a stepped section is cut along its first stretch, until a view has more than
        // one box.
        let far = [0, 1].map(|k: usize| look[k] * drawn.depth);
        let of = |k: usize, pick: fn(f64, f64) -> f64| {
            pick(pick(a[k], b[k]), pick(a[k] + far[k], b[k] + far[k]))
        };
        view.section_box = true;
        view.corners = Some((
            [of(0, f64::min), of(1, f64::min), lo[2] - UNDER],
            [of(0, f64::max), of(1, f64::max), hi[2] + OVER],
        ));
    }
    let north = archbuilder_model::coordinates::Coordinates::of(ctx.snapshot()).true_north;
    let look = archbuilder_model::view_look::Look {
        shadows: true,
        sunlight: true,
        corners: true,
        sun: light(north, look),
        entourage: p.entourage.unwrap_or(true),
        ..archbuilder_model::view_look::Look::default()
    };
    let made = made(ctx, project.id, &view)?;
    for (key, value) in look.changes() {
        crate::view::set_setting(ctx, made.view.0, key, value.as_deref())?;
    }
    ensure_valid(ctx)?;
    Ok(made)
}

/// Parameters of `archbuilder.view.set_camera`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetCamera {
    /// The 3D view.
    pub view: IdParam,
    /// The eye.
    pub eye: [f64; 3],
    /// The point looked at.
    pub target: [f64; 3],
    /// Perspective, else orthographic; perspective by default.
    #[serde(default)]
    pub perspective: Option<bool>,
    /// The vertical field of view in radians.
    #[serde(default)]
    pub fov: Option<f64>,
}

fn three_d(ctx: &Context<'_>, id: ObjectId) -> Result<ModelView> {
    let object = expect(ctx.snapshot(), id, MODEL_VIEW)?;
    ModelView::from_values(&object.values)
        .filter(|v| v.kind == ViewKind::ThreeD)
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))
}

/// Writes the fields of `view` that differ from the record `id`'s.
pub(crate) fn replace(ctx: &mut Context<'_>, id: ObjectId, view: &ModelView) -> Result<()> {
    let before = expect(ctx.snapshot(), id, MODEL_VIEW)?.values.clone();
    let names: Vec<String> = ctx
        .snapshot()
        .registry()
        .get(MODEL_VIEW)
        .map(|d| d.schema.fields.iter().map(|f| f.name.clone()).collect())
        .unwrap_or_default();
    let txn = ctx.txn()?;
    for ((value, name), old) in view
        .values()
        .into_iter()
        .zip(&names)
        .zip(before.iter().map(Some).chain(std::iter::repeat(None)))
    {
        let kept = matches!(
            name.as_str(),
            "settings" | "template" | "overrides" | "filters"
        );
        if !kept && old.cloned().flatten() != value {
            txn.modify(id, arc_doc::FieldPath::new(name.as_str()), value)?;
        }
    }
    ensure_valid(ctx)
}

fn set_camera(ctx: &mut Context<'_>, p: SetCamera) -> Result<()> {
    let mut view = three_d(ctx, p.view.0)?;
    view.camera = Some(camera_of(p.eye, p.target, p.perspective, p.fov)?);
    replace(ctx, p.view.0, &view)
}

/// Parameters of `archbuilder.view.set_section_box`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetSectionBox {
    /// The 3D view.
    pub view: IdParam,
    /// Whether the box crops the view.
    pub on: bool,
    /// The lowest corner; with `max`. Without both, a box switched on takes the model's extent.
    #[serde(default)]
    pub min: Option<[f64; 3]>,
    /// The highest corner.
    #[serde(default)]
    pub max: Option<[f64; 3]>,
}

fn set_section_box(ctx: &mut Context<'_>, p: SetSectionBox) -> Result<()> {
    let mut view = three_d(ctx, p.view.0)?;
    view.section_box = p.on;
    match (p.min, p.max) {
        (Some(lo), Some(hi)) => {
            let (lo, hi) = (point(lo)?, point(hi)?);
            if lo.iter().zip(&hi).any(|(l, h)| l >= h) {
                return Err(Error::new(codes::VALUE_INVALID));
            }
            view.corners = Some((lo, hi));
        }
        (None, None) => {
            if p.on && view.corners.is_none() {
                view.corners = mv::bounds(ctx.snapshot(), None);
            }
        }
        _ => return Err(Error::new(arc_command::error::codes::PARAMS_INVALID)),
    }
    replace(ctx, p.view.0, &view)
}

/// A message of the catalog, named by identifier.
struct Message {
    message_id: &'static str,
}

fn stepped_spec() -> CommandSpec {
    CommandSpec::new(
        VIEW_CREATE_STEPPED,
        Message {
            message_id: "ab-cmd-view-create-stepped-label",
        }
        .message_id,
        Message {
            message_id: "ab-cmd-view-create-stepped-description",
        }
        .message_id,
        create_stepped,
    )
    .with_prompt(std::sync::Arc::new(crate::detail::PathPrompt {
        least: 2,
        most: 64,
    }))
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
#[allow(clippy::too_many_lines, reason = "one list of commands")]
pub fn register(registry: &mut Registry) -> Result<()> {
    for s in [
        CommandSpec::new(
            VIEW_CREATE_3D,
            Message {
                message_id: "ab-cmd-view-create-3d-label",
            }
            .message_id,
            Message {
                message_id: "ab-cmd-view-create-3d-description",
            }
            .message_id,
            create_3d,
        ),
        CommandSpec::new(
            VIEW_CREATE_SECTION,
            Message {
                message_id: "ab-cmd-view-create-section-label",
            }
            .message_id,
            Message {
                message_id: "ab-cmd-view-create-section-description",
            }
            .message_id,
            create_section,
        )
        .with_prompts(
            PromptSequence::new()
                .step(PromptStep::new(
                    "start",
                    Message {
                        message_id: "ab-prompt-section-start",
                    }
                    .message_id,
                    Accept::Point {
                        dims: PointDims::Two,
                    },
                ))
                .step(PromptStep::new(
                    "end",
                    Message {
                        message_id: "ab-prompt-section-end",
                    }
                    .message_id,
                    Accept::Point {
                        dims: PointDims::Two,
                    },
                )),
        ),
        stepped_spec(),
        CommandSpec::new(
            VIEW_SET_LINE,
            Message {
                message_id: "ab-cmd-view-set-line-label",
            }
            .message_id,
            Message {
                message_id: "ab-cmd-view-set-line-description",
            }
            .message_id,
            set_line,
        ),
        CommandSpec::new(
            VIEW_CREATE_ELEVATIONS,
            Message {
                message_id: "ab-cmd-view-create-elevations-label",
            }
            .message_id,
            Message {
                message_id: "ab-cmd-view-create-elevations-description",
            }
            .message_id,
            create_elevations,
        ),
        CommandSpec::new(
            VIEW_PRESENT,
            Message {
                message_id: "ab-cmd-view-present-label",
            }
            .message_id,
            Message {
                message_id: "ab-cmd-view-present-description",
            }
            .message_id,
            present,
        ),
        CommandSpec::new(
            VIEW_SET_CAMERA,
            Message {
                message_id: "ab-cmd-view-set-camera-label",
            }
            .message_id,
            Message {
                message_id: "ab-cmd-view-set-camera-description",
            }
            .message_id,
            set_camera,
        ),
        CommandSpec::new(
            VIEW_SET_SECTION_BOX,
            Message {
                message_id: "ab-cmd-view-set-section-box-label",
            }
            .message_id,
            Message {
                message_id: "ab-cmd-view-set-section-box-description",
            }
            .message_id,
            set_section_box,
        ),
    ] {
        registry.register(s)?;
    }
    Ok(())
}
