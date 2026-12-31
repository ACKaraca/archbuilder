//! Tiles ([`archbuilder_model::tiling`]): `archbuilder.room.set_tiling` lays them on the floor or
//! the walls of rooms, `archbuilder.ceiling.center_grid` evens the cuts of a ceiling at its walls
//! and `archbuilder.ceiling.align_fixtures` moves lamps, grilles and sprinklers to its panels.

use arc_base::{Dimension, Error, ObjectId, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use arc_doc::{FieldPath, Object, Value};
use archbuilder_model::ceiling::{self, Derived};
use archbuilder_model::family::def::Category;
use archbuilder_model::family::loaded::{self, Component};
use archbuilder_model::tiling::{self, Pattern, Tiling};
use archbuilder_model::transform::Xform;
use archbuilder_model::types::{self, CEILING, COMPONENT, ROOM};
use archbuilder_model::{pick, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::structure::ensure_valid;

/// Identifier of the command that tiles rooms.
pub const SET_TILING: &str = "archbuilder.room.set_tiling";
/// Identifier of the command that centers the grid of ceilings.
pub const CENTER_GRID: &str = "archbuilder.ceiling.center_grid";
/// Identifier of the command that moves fixtures to the panels of ceilings.
pub const ALIGN_FIXTURES: &str = "archbuilder.ceiling.align_fixtures";

/// How far above or below a ceiling a fixture of it may hang, in meters.
const REACH: f64 = 1.0;

struct Message {
    message_id: &'static str,
}

/// What of a room is tiled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceParam {
    /// The floor.
    Floor,
    /// The walls.
    Walls,
}

/// How the rows lie to each other.
#[derive(Debug, Clone, Copy, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PatternParam {
    /// Joint over joint.
    #[default]
    Grid,
    /// Each row half a tile on.
    Half,
    /// Each row a third of a tile on.
    Third,
}

impl From<PatternParam> for Pattern {
    fn from(p: PatternParam) -> Self {
        match p {
            PatternParam::Grid => Self::Grid,
            PatternParam::Half => Self::Half,
            PatternParam::Third => Self::Third,
        }
    }
}

/// Parameters of `archbuilder.room.set_tiling`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetTiling {
    /// The rooms; the selected ones when absent.
    #[serde(default)]
    pub rooms: Option<Vec<IdParam>>,
    /// `floor` or `walls`.
    pub surface: SurfaceParam,
    /// The length of a tile, along the longest walls or along the wall; without it the surface
    /// has no tiles.
    #[serde(default)]
    pub length: Option<QuantityParam>,
    /// The width of a tile, or its height on a wall; the length when absent.
    #[serde(default)]
    pub width: Option<QuantityParam>,
    /// The width of the joints; none when absent.
    #[serde(default)]
    pub joint: Option<QuantityParam>,
    /// The turn from the longest walls, or from the horizontal.
    #[serde(default)]
    pub angle: Option<QuantityParam>,
    /// `grid` (default), `half` or `third`: how far each row is moved.
    #[serde(default)]
    pub pattern: PatternParam,
    /// How far the tiles are moved along and across, in meters.
    #[serde(default)]
    pub shift: [f64; 2],
    /// How high the walls are tiled; up to the ceiling when absent.
    #[serde(default)]
    pub height: Option<QuantityParam>,
}

/// What `archbuilder.room.set_tiling` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SetTilingResult {
    /// The rooms.
    pub rooms: usize,
}

/// Parameters of the commands on the grid of ceilings.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OnCeilings {
    /// The ceilings with a grid; the selected ones when absent, else every one.
    #[serde(default)]
    pub ceilings: Option<Vec<IdParam>>,
}

/// What the commands on the grid of ceilings return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct OnCeilingsResult {
    /// The ceilings whose grid moved.
    pub ceilings: usize,
    /// The fixtures that moved.
    pub fixtures: usize,
}

fn invalid() -> Error {
    Error::new(PARAMS_INVALID)
}

/// The elements of the kind `key` that are named, or else selected.
pub(crate) fn meant(
    ctx: &Context<'_>,
    given: Option<&Vec<IdParam>>,
    key: &str,
) -> Result<Vec<ObjectId>> {
    let is = |id: ObjectId| spatial::type_of(ctx.snapshot(), id).as_deref() == Some(key);
    match given {
        Some(ids) if ids.iter().all(|i| is(i.0)) => Ok(ids.iter().map(|i| i.0).collect()),
        Some(_) => Err(invalid()),
        None => Ok(ctx.selection().iter().copied().filter(|i| is(*i)).collect()),
    }
}

fn set_tiling(ctx: &mut Context<'_>, p: SetTiling) -> Result<SetTilingResult> {
    let rooms = meant(ctx, p.rooms.as_ref(), ROOM)?;
    if rooms.is_empty() {
        return Err(invalid());
    }
    let of = |q: Option<&QuantityParam>, dimension| {
        q.map(|q| ctx.quantity(q, dimension).map(|q| q.value()))
            .transpose()
    };
    let measured = |q: Option<&QuantityParam>| of(q, Dimension::LENGTH);
    let tiling = match measured(p.length.as_ref())? {
        Some(length) => {
            let made = Tiling {
                size: [length, measured(p.width.as_ref())?.unwrap_or(length)],
                joint: measured(p.joint.as_ref())?.unwrap_or(0.0),
                angle: of(p.angle.as_ref(), Dimension::ANGLE)?.unwrap_or(0.0),
                pattern: p.pattern.into(),
                shift: p.shift,
                height: measured(p.height.as_ref())?.filter(|_| p.surface == SurfaceParam::Walls),
            };
            Some(made)
                .filter(Tiling::valid)
                .ok_or_else(invalid)
                .map(Some)?
        }
        None => None,
    };
    for id in &rooms {
        let Some(object) = spatial::get(ctx.snapshot(), *id) else {
            continue;
        };
        let mut kept = tiling::of(&object);
        match p.surface {
            SurfaceParam::Floor => kept.floor.clone_from(&tiling),
            SurfaceParam::Walls => kept.walls.clone_from(&tiling),
        }
        let value = if kept == tiling::Tiled::default() {
            None
        } else {
            let text = serde_json::to_string(&kept).map_err(|_| invalid())?;
            Some(Value::String(text))
        };
        if object.values.get(types::room::TILING) != Some(&value) {
            ctx.txn()?.modify(*id, FieldPath::new("tiling"), value)?;
        }
    }
    ensure_valid(ctx)?;
    Ok(SetTilingResult { rooms: rooms.len() })
}

/// The ceilings with a grid that are meant.
fn grids(ctx: &Context<'_>, p: &OnCeilings) -> Result<Vec<(ObjectId, std::sync::Arc<Derived>)>> {
    let mut ids = meant(ctx, p.ceilings.as_ref(), CEILING)?;
    if ids.is_empty() && p.ceilings.is_none() {
        let all = spatial::objects(ctx.snapshot(), CEILING);
        ids.extend(all.iter().map(|o| o.id));
    }
    let found: Vec<_> = ids
        .into_iter()
        .filter_map(|id| {
            let object = spatial::get(ctx.snapshot(), id)?;
            let derived = ceiling::derived(ctx.snapshot(), &object)?;
            derived.grid.is_some().then_some((id, derived))
        })
        .collect();
    if found.is_empty() {
        return Err(Error::new(crate::error::codes::NO_CEILING_GRID));
    }
    Ok(found)
}

fn center_grid(ctx: &mut Context<'_>, p: OnCeilings) -> Result<OnCeilingsResult> {
    let mut moved = 0;
    for (id, derived) in grids(ctx, &p)? {
        let Some(at) = tiling::even_origin(&derived) else {
            continue;
        };
        let now = derived.ceiling.grid_origin;
        if (at[0] - now[0]).hypot(at[1] - now[1]) < 1.0e-6 {
            continue;
        }
        moved += 1;
        for (name, v) in ["grid_x", "grid_y"].into_iter().zip(at) {
            ctx.txn()?
                .modify(id, FieldPath::new(name), Some(types::length(v)))?;
        }
    }
    ensure_valid(ctx)?;
    Ok(OnCeilingsResult {
        ceilings: moved,
        fixtures: 0,
    })
}

/// How many panels the fixture `object` covers along the axes of the grid, as whether the number
/// is even.
fn covers_even(ctx: &Context<'_>, object: &Object, derived: &Derived) -> [bool; 2] {
    let Some(grid) = derived.grid else {
        return [false; 2];
    };
    let (s, c) = grid.angle.sin_cos();
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in pick::outline(ctx.snapshot(), &[], object.id)
        .iter()
        .flatten()
    {
        for (k, v) in [p[0] * c + p[1] * s, p[1] * c - p[0] * s]
            .into_iter()
            .enumerate()
        {
            lo[k] = lo[k].min(v);
            hi[k] = hi[k].max(v);
        }
    }
    [0, 1].map(|k| {
        let panels = ((hi[k] - lo[k]) / grid.spacing[k]).round();
        panels >= 2.0 && panels.rem_euclid(2.0) == 0.0
    })
}

fn align_fixtures(ctx: &mut Context<'_>, p: OnCeilings) -> Result<OnCeilingsResult> {
    let mut moved = 0;
    for (id, derived) in grids(ctx, &p)? {
        let storey = spatial::get(ctx.snapshot(), id).and_then(|o| o.header.owner);
        let Some(storey) = storey else { continue };
        for object in spatial::children(ctx.snapshot(), COMPONENT, storey) {
            let Some(component) = Component::of(&object) else {
                continue;
            };
            let hangs = loaded::resolve(ctx.snapshot(), &component).is_ok_and(|r| {
                matches!(
                    r.definition.header.category,
                    Category::LightingFixture | Category::AirTerminal | Category::Sprinkler
                )
            });
            let height = loaded::height_above_storey(ctx.snapshot(), &component);
            let below = derived.ceiling.height() - height;
            if !hangs || below.abs() > REACH || !derived.boundary.contains(component.origin) {
                continue;
            }
            let even = covers_even(ctx, &object, &derived);
            let Some(at) = tiling::panel_middle(&derived, component.origin, even) else {
                continue;
            };
            let by = [at[0] - component.origin[0], at[1] - component.origin[1]];
            // A panel that is cut by the wall may have its middle outside.
            if by[0].hypot(by[1]) < 1.0e-6 || !derived.boundary.contains(at) {
                continue;
            }
            let snapshot = ctx.snapshot().clone();
            let xf = Xform::Translate(by);
            crate::family_project::move_components(ctx, &snapshot, &[object.id], &xf)?;
            moved += 1;
        }
    }
    ensure_valid(ctx)?;
    Ok(OnCeilingsResult {
        ceilings: 0,
        fixtures: moved,
    })
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Message {
        message_id: "ab-cmd-room-set-tiling-label",
    };
    let description = Message {
        message_id: "ab-cmd-room-set-tiling-description",
    };
    registry.register(CommandSpec::new(
        SET_TILING,
        label.message_id,
        description.message_id,
        set_tiling,
    ))?;
    let label = Message {
        message_id: "ab-cmd-ceiling-center-grid-label",
    };
    let description = Message {
        message_id: "ab-cmd-ceiling-center-grid-description",
    };
    registry.register(CommandSpec::new(
        CENTER_GRID,
        label.message_id,
        description.message_id,
        center_grid,
    ))?;
    let label = Message {
        message_id: "ab-cmd-ceiling-align-fixtures-label",
    };
    let description = Message {
        message_id: "ab-cmd-ceiling-align-fixtures-description",
    };
    registry.register(CommandSpec::new(
        ALIGN_FIXTURES,
        label.message_id,
        description.message_id,
        align_fixtures,
    ))
}
