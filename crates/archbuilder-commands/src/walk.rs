//! The commands of walks through the building ([`archbuilder_model::walk`]):
//! `archbuilder.view.create_walkthrough` makes a 3D view that walks along a path drawn in plan, and
//! `archbuilder.view.set_walkthrough` adds and removes cameras and sets the time it takes. Each is
//! one undo step.

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use archbuilder_model::model_view::{Camera, FOV_RANGE, ModelView, ViewKind};
use archbuilder_model::types::{COORDINATE_RANGE, MODEL_VIEW, STOREY};
use archbuilder_model::walk::{
    EYE_HEIGHT, EYE_RANGE, MAX_CAMERAS, SECONDS_RANGE, WALK_SETTING, Walk,
};
use archbuilder_model::{defaults, spatial};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::error::codes;
use crate::structure::{expect, language};
use crate::view::ViewMade;

/// The identifier of the command that makes a walk along a path.
pub const VIEW_CREATE_WALK: &str = "archbuilder.view.create_walkthrough";
/// The identifier of the command that changes the cameras and the time of a walk.
pub const VIEW_SET_WALK: &str = "archbuilder.view.set_walkthrough";

/// The vertical field of view of a new walk, in radians (60 degrees): rooms are seen from inside.
const FOV: f64 = std::f64::consts::FRAC_PI_3;

fn invalid() -> Error {
    Error::new(codes::VALUE_INVALID)
}

fn within(v: f64, (low, high): (f64, f64)) -> Result<f64> {
    (v >= low && v <= high).then_some(v).ok_or_else(invalid)
}

/// Parameters of `archbuilder.view.create_walkthrough`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateWalk {
    /// The path in plan, from its start to its end; the camera looks ahead along it.
    #[schemars(length(min = 2, max = 60))]
    pub points: Vec<[f64; 2]>,
    /// The storey that is walked through; else the lowest.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The height of the eyes above the storey, in meters; 1.65 m by default.
    #[serde(default)]
    pub eye_height: Option<f64>,
    /// The seconds it takes; else as long as a person walks.
    #[serde(default)]
    pub seconds: Option<f64>,
    /// The name; else the first free `Walkthrough <n>` in the interface language.
    #[serde(default)]
    #[schemars(length(min = 1, max = 256))]
    pub name: Option<String>,
}

fn create(ctx: &mut Context<'_>, p: CreateWalk) -> Result<ViewMade> {
    if p.points.len() > MAX_CAMERAS {
        return Err(invalid());
    }
    for v in p.points.iter().flatten() {
        within(*v, COORDINATE_RANGE)?;
    }
    let floor = match p.storey {
        Some(IdParam(id)) => {
            let storey = expect(ctx.snapshot(), id, STOREY)?;
            spatial::storey_elevation(ctx.snapshot(), &storey)
        }
        None => spatial::objects(ctx.snapshot(), STOREY)
            .iter()
            .map(|s| spatial::storey_elevation(ctx.snapshot(), s))
            .reduce(f64::min)
            .unwrap_or_default(),
    };
    let height = within(p.eye_height.unwrap_or(EYE_HEIGHT), EYE_RANGE)?;
    let seconds = p.seconds.map(|s| within(s, SECONDS_RANGE)).transpose()?;
    let walk = Walk::along(&p.points, floor + height, seconds).ok_or_else(invalid)?;
    let (eye, target) = *walk.cameras.first().ok_or_else(invalid)?;
    let project =
        spatial::project(ctx.snapshot()).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let tongue = language(ctx);
    let used = spatial::children(ctx.snapshot(), MODEL_VIEW, project.id);
    let name = crate::model_view::name_or(p.name, || {
        crate::model_view::free_name(&used, 1, |n| defaults::walkthrough(&tongue, n))
    });
    let mut view = ModelView::new(&name, ViewKind::ThreeD);
    view.camera = Some(Camera {
        eye,
        target,
        perspective: true,
        fov: FOV.clamp(FOV_RANGE.0, FOV_RANGE.1),
    });
    let made = crate::model_view::made(ctx, project.id, &view)?;
    crate::view::set_setting(ctx, made.view.0, WALK_SETTING, Some(&walk.text()))?;
    Ok(made)
}

/// Parameters of `archbuilder.view.set_walkthrough`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetWalk {
    /// The 3D view.
    pub view: IdParam,
    /// The eye of a camera to add at the end, with `target`. The first camera of a view without a
    /// walk is the camera the view keeps.
    #[serde(default)]
    pub eye: Option<[f64; 3]>,
    /// The point the added camera looks at.
    #[serde(default)]
    pub target: Option<[f64; 3]>,
    /// Removes the last camera; a walk of one camera ends.
    #[serde(default)]
    pub remove_last: bool,
    /// The seconds the walk takes.
    #[serde(default)]
    pub seconds: Option<f64>,
}

fn set(ctx: &mut Context<'_>, p: SetWalk) -> Result<ViewMade> {
    let view = p.view.0;
    let settings = ModelView::from_values(&expect(ctx.snapshot(), view, MODEL_VIEW)?.values)
        .filter(|v| v.kind == ViewKind::ThreeD)
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let mut walk = settings.walk.unwrap_or_else(|| Walk {
        seconds: 0.0,
        cameras: settings.camera.iter().map(|c| (c.eye, c.target)).collect(),
    });
    match (p.eye, p.target) {
        (Some(eye), Some(target)) => {
            for v in eye.iter().chain(&target) {
                within(*v, COORDINATE_RANGE)?;
            }
            if walk.cameras.len() >= MAX_CAMERAS || eye == target {
                return Err(invalid());
            }
            // Four seconds for each camera of a fly around.
            if walk.cameras.last() != Some(&(eye, target)) {
                walk.cameras.push((eye, target));
                walk.seconds += 4.0;
            }
        }
        (None, None) => {}
        _ => return Err(Error::new(arc_command::error::codes::PARAMS_INVALID)),
    }
    if p.remove_last {
        walk.cameras.pop();
    }
    if let Some(seconds) = p.seconds {
        walk.seconds = within(seconds, SECONDS_RANGE)?;
    }
    walk.seconds = walk.seconds.clamp(SECONDS_RANGE.0, SECONDS_RANGE.1);
    let text = (walk.cameras.len() > 1).then(|| walk.text());
    crate::view::set_setting(ctx, view, WALK_SETTING, text.as_deref())?;
    Ok(ViewMade { view: p.view })
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    struct Message {
        message_id: &'static str,
    }
    registry.register(
        CommandSpec::new(
            VIEW_CREATE_WALK,
            Message {
                message_id: "ab-cmd-view-create-walkthrough-label",
            }
            .message_id,
            Message {
                message_id: "ab-cmd-view-create-walkthrough-description",
            }
            .message_id,
            create,
        )
        .with_prompt(std::sync::Arc::new(crate::detail::PathPrompt {
            least: 2,
            most: MAX_CAMERAS,
        })),
    )?;
    registry.register(CommandSpec::new(
        VIEW_SET_WALK,
        Message {
            message_id: "ab-cmd-view-set-walkthrough-label",
        }
        .message_id,
        Message {
            message_id: "ab-cmd-view-set-walkthrough-description",
        }
        .message_id,
        set,
    ))
}
