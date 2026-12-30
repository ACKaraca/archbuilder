//! Kitchens ([`archbuilder_model::kitchen`]): `archbuilder.kitchen.lay_out` puts fitted units
//! along the walls of a room.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::{Error, ObjectId, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use arc_doc::Snapshot;
use archbuilder_model::expr::{Evaluated, Stored};
use archbuilder_model::family::library;
use archbuilder_model::family::loaded::{self, Component};
use archbuilder_model::kitchen::{self, Shape, Unit, Wanted};
use archbuilder_model::network::{self, Network};
use archbuilder_model::run::Domain;
use archbuilder_model::types::{COMPONENT, ROOM};
use archbuilder_model::{maintenance, outlet, room, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::family_project::{LoadLibrary, load_library};
use crate::fire_water::{against, place};
use crate::gas::exhaust_system;
use crate::run::{CreateRun, create_run};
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
    /// Along two walls that face each other, one of them around its corner toward the other.
    FacingCorner,
}

/// Parameters of `archbuilder.kitchen.lay_out`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[allow(clippy::struct_excessive_bools, reason = "independent wishes")]
pub struct LayOut {
    /// The room; the selected one when absent.
    #[serde(default)]
    pub room: Option<IdParam>,
    /// `auto` (default), `line`, `corner`, `two_corners`, `facing` or `facing_corner`.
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
    /// Whether the hood gets a duct into a shaft of the storey, else through an outer wall.
    #[serde(default)]
    pub hood_duct: bool,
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
    /// The air the hood takes, in m³/h; absent without a hood.
    pub hood_air: Option<f64>,
    /// The duct of the hood; absent when it was not asked for or has no way out.
    pub hood_duct: Option<IdParam>,
}

/// The names of the system of the hoods, in English and Turkish.
const HOODS: [&str; 2] = ["Kitchen exhaust", "Mutfak egzozu"];

/// The ducts that hang on the units `old`.
fn ducts_of(snapshot: &Snapshot, old: &[ObjectId]) -> BTreeSet<ObjectId> {
    let net = Network::of(snapshot);
    let element = |i: usize| net.ports.get(i).map(|p| p.element);
    let exhaust = |id: ObjectId| {
        let run = net.runs.iter().find(|r| r.id == id);
        run.and_then(|r| r.system.as_ref())
            .is_some_and(|s| HOODS.contains(&s.name.as_str()))
    };
    net.links
        .iter()
        .filter_map(|(i, j)| Some((element(*i)?, element(*j)?)))
        .flat_map(|(a, b)| [(a, b), (b, a)])
        .filter(|(unit, run)| old.contains(unit) && exhaust(*run))
        .map(|(_, run)| run)
        .collect()
}

/// The duct of the hood `unit` out of the room.
fn lay_duct(
    ctx: &mut Context<'_>,
    (storey, entry): (ObjectId, &room::Entry),
    unit: ObjectId,
    duct: f64,
) -> Result<Option<IdParam>> {
    let snapshot = ctx.snapshot().clone();
    let port = network::equipment(&snapshot)
        .into_iter()
        .find(|(id, ..)| *id == unit)
        .and_then(|(_, connectors, _)| Some(connectors.first()?.point));
    let Some([x, y, top]) = port else {
        return Ok(None);
    };
    let r = duct / 2.0;
    // Over the cabinets, under the ceiling.
    let z = (top + r + 0.1).min(entry.top - r - 0.02);
    if z < top + r + 0.01 {
        return Ok(None);
    }
    let Some(out) = outlet::nearest(&snapshot, (storey, entry.id), [x, y], (z, r), false) else {
        return Ok(None);
    };
    let level =
        spatial::get(&snapshot, storey).map_or(0.0, |s| spatial::storey_elevation(&snapshot, &s));
    let mut path = vec![vec![x, y, top - level], vec![x, y, z - level]];
    path.extend((out.way([x, y], r, false).into_iter()).map(|p| vec![p[0], p[1], z - level]));
    let system = exhaust_system(ctx, HOODS)?;
    let made = create_run(
        ctx,
        CreateRun {
            storey: Some(IdParam(storey)),
            points: path,
            shape: Some("round".to_owned()),
            diameter: Some(QuantityParam::Si(duct)),
            system: Some(system),
            ..CreateRun::default()
        },
        Domain::Duct,
    )?;
    Ok(Some(made.run))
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
                ShapeParam::FacingCorner => Shape::FacingCorner,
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
    for old in old.iter().chain(&ducts_of(ctx.snapshot(), &old)) {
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
        hood_air: None,
        hood_duct: None,
    };
    let (air, duct) = kitchen::hood_air(entry.volume().unwrap_or(0.0));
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
        let hood = unit.unit == Unit::Hood;
        let values = if hood {
            let flow = Stored::Literal(Evaluated::Number((air / 3.6).round()));
            BTreeMap::from([("flow".to_owned(), flow)])
        } else {
            BTreeMap::new()
        };
        let id = place(ctx, storey, family_type, (at, turn, 0.0), [wide, d], values)?;
        out.components.push(IdParam(id));
        if hood {
            out.hood_air = Some(air);
            if p.hood_duct {
                out.hood_duct = lay_duct(ctx, (storey, &entry), id, duct)?;
            }
        }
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
