//! Kitchens ([`archbuilder_model::kitchen`]): `archbuilder.kitchen.lay_out` puts fitted units
//! along the walls of a room.

use std::collections::BTreeMap;

use arc_base::{Error, ObjectId, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{CommandSpec, Context, IdParam, Registry};
use archbuilder_model::family::library;
use archbuilder_model::family::loaded::{self, Component};
use archbuilder_model::kitchen::{self, Shape, Unit, Wanted};
use archbuilder_model::types::{COMPONENT, ROOM};
use archbuilder_model::{maintenance, room, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::family_project::{LoadLibrary, load_library};
use crate::fire_water::{against, place};
use crate::structure::ensure_valid;

/// The identifier of the command.
pub const KITCHEN_LAY_OUT: &str = "archbuilder.kitchen.lay_out";

/// How the units run.
#[derive(Debug, Clone, Copy, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ShapeParam {
    /// Whatever fits best.
    #[default]
    Auto,
    /// Along one wall.
    Line,
    /// Around a corner.
    Corner,
    /// Around two corners.
    TwoCorners,
    /// Along two walls that face each other.
    Facing,
}

/// Parameters of `archbuilder.kitchen.lay_out`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[allow(clippy::struct_excessive_bools, reason = "independent wishes")]
pub struct LayOut {
    /// The room; the selected one when absent.
    #[serde(default)]
    pub room: Option<IdParam>,
    /// `auto` (default), `line`, `corner`, `two_corners` or `facing`.
    #[serde(default)]
    pub shape: ShapeParam,
    /// Whether a refrigerator stands at the end.
    #[serde(default = "yes")]
    pub refrigerator: bool,
    /// Whether a dishwasher stands beside the sink.
    #[serde(default = "yes")]
    pub dishwasher: bool,
    /// Whether the oven is in a tall unit instead of under the hob.
    #[serde(default)]
    pub tall_oven: bool,
    /// Whether cabinets hang on the wall.
    #[serde(default = "yes")]
    pub wall_cabinets: bool,
    /// Whether an island stands in the middle of the room, where there is a way around it.
    #[serde(default)]
    pub island: bool,
    /// Whether the kitchen units that stand in the room are taken away first.
    #[serde(default = "yes")]
    pub replace: bool,
}

const fn yes() -> bool {
    true
}

/// What `archbuilder.kitchen.lay_out` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LaidOut {
    /// The new units.
    pub components: Vec<IdParam>,
    /// How many of each family of the library.
    pub families: BTreeMap<&'static str, usize>,
    /// The length of the worktop at the walls, in meters.
    pub worktop: f64,
    /// How many units were taken away.
    pub removed: usize,
}

/// The kitchen units in the room.
fn standing(ctx: &Context<'_>, entry: &room::Entry, storey: ObjectId) -> Vec<ObjectId> {
    let snapshot = ctx.snapshot();
    let ours: Vec<ObjectId> = library::FAMILIES
        .iter()
        .filter(|f| f.1 == "kitchen")
        .map(|f| library::family_id(f.0))
        .collect();
    let records: Vec<ObjectId> = loaded::families(snapshot)
        .into_iter()
        .filter(|f| ours.contains(&f.family))
        .map(|f| f.record)
        .collect();
    let types: BTreeMap<ObjectId, [f64; 2]> = loaded::family_types(snapshot)
        .into_iter()
        .filter(|t| records.contains(&t.family))
        .map(|t| {
            let size = |key: &str| match t.values.get(key) {
                Some(archbuilder_model::expr::Stored::Literal(
                    archbuilder_model::expr::Evaluated::Number(v),
                )) => *v,
                _ => 0.6,
            };
            (t.id, [size("Width"), size("Depth")])
        })
        .collect();
    spatial::children(snapshot, COMPONENT, storey)
        .iter()
        .filter_map(|o| Component::of(o))
        .filter(|c| {
            types.get(&c.family_type).is_some_and(|[w, d]| {
                let (s, k) = c.rotation.sin_cos();
                let w = if c.mirror { -w } else { *w };
                maintenance::holds(
                    entry,
                    [
                        c.origin[0] + k * w / 2.0 - s * d / 2.0,
                        c.origin[1] + s * w / 2.0 + k * d / 2.0,
                    ],
                )
            })
        })
        .map(|c| c.id)
        .collect()
}

#[allow(clippy::too_many_lines, reason = "one step after the other")]
fn lay_out(ctx: &mut Context<'_>, p: LayOut) -> Result<LaidOut> {
    let is = |id: &ObjectId| spatial::type_of(ctx.snapshot(), *id).as_deref() == Some(ROOM);
    let id = match p.room {
        Some(IdParam(id)) if is(&id) => id,
        Some(_) => return Err(Error::new(PARAMS_INVALID)),
        None => ctx
            .selection()
            .iter()
            .copied()
            .find(is)
            .ok_or_else(|| Error::new(codes::NOTHING_SELECTED))?,
    };
    let storey = spatial::get(ctx.snapshot(), id)
        .and_then(|o| o.header.owner)
        .ok_or_else(|| Error::new(PARAMS_INVALID))?;
    let entry = room::of_storey(ctx.snapshot(), storey)
        .into_iter()
        .find(|e| e.id == id)
        .ok_or_else(|| Error::new(PARAMS_INVALID))?;
    let old = if p.replace {
        standing(ctx, &entry, storey)
    } else {
        Vec::new()
    };
    let units = kitchen::plan(
        ctx.snapshot(),
        &entry,
        Wanted {
            shape: match p.shape {
                ShapeParam::Auto => Shape::Auto,
                ShapeParam::Line => Shape::Line,
                ShapeParam::Corner => Shape::Corner,
                ShapeParam::TwoCorners => Shape::TwoCorners,
                ShapeParam::Facing => Shape::Facing,
            },
            refrigerator: p.refrigerator,
            dishwasher: p.dishwasher,
            tall_oven: p.tall_oven,
            wall_cabinets: p.wall_cabinets,
            island: p.island,
        },
        &old.iter().copied().collect(),
    );
    if units.is_empty() {
        return Err(Error::new(codes::KITCHEN_NO_ROOM));
    }
    for old in &old {
        ctx.txn()?.delete(*old)?;
    }
    let mut keys: Vec<String> = units.iter().map(|u| u.unit.family().to_owned()).collect();
    keys.sort_unstable();
    keys.dedup();
    let families = load_library(
        ctx,
        LoadLibrary {
            category: None,
            families: keys,
        },
    )?
    .families;
    let mut out = LaidOut {
        components: Vec::new(),
        families: BTreeMap::new(),
        worktop: 0.0,
        removed: old.len(),
    };
    for unit in &units {
        ctx.checkpoint()?;
        let (d, h) = unit.unit.size();
        let mm = |v: f64| v * 1000.0;
        // The library's name of that size.
        let wide = if unit.unit == Unit::Corner {
            d
        } else {
            unit.width
        };
        let name = format!("{:04.0}x{:04.0}x{:04.0}", mm(wide), mm(d), mm(h));
        let key = unit.unit.family();
        let family_type = families
            .iter()
            .find(|f| f.key == key)
            .and_then(|f| f.types.iter().find(|t| t.name == name).or(f.types.first()))
            .map(|t| t.id.0)
            .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let (at, turn) = against(unit.at, unit.inward, d);
        let id = place(
            ctx,
            storey,
            family_type,
            (at, turn, 0.0),
            [wide, d],
            BTreeMap::new(),
        )?;
        out.components.push(IdParam(id));
        *out.families.entry(key).or_default() += 1;
        out.worktop += match unit.unit {
            Unit::Refrigerator
            | Unit::TallOven
            | Unit::Wall
            | Unit::WallDouble
            | Unit::WallCorner
            | Unit::Hood => 0.0,
            Unit::Corner => 2.0 * unit.width - kitchen::DEPTH,
            _ => unit.width,
        };
    }
    ensure_valid(ctx)?;
    Ok(out)
}

struct Msg {
    message_id: &'static str,
}

/// Registers the command of this module.
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Msg {
        message_id: "ab-cmd-kitchen-lay-out-label",
    };
    let description = Msg {
        message_id: "ab-cmd-kitchen-lay-out-description",
    };
    registry.register(CommandSpec::new(
        KITCHEN_LAY_OUT,
        label.message_id,
        description.message_id,
        lay_out,
    ))
}
