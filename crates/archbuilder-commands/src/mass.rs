//! Concept masses and their conversion to building elements.
//!
//! `archbuilder.mass.create` draws an outline up by a height. `archbuilder.mass.build` makes the
//! walls, floors and roof of a mass from the storeys inside its height, as ordinary elements:
//! one call is one transaction, and the elements do not follow the mass afterwards.

use std::sync::Arc;

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use archbuilder_model::mass::{self, HEIGHT_RANGE, Mass};
use archbuilder_model::types::MASS;
use archbuilder_model::{spatial, types};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::codes;
use crate::points::PointsPrompts;
use crate::structure::{create, ensure_valid, expect};

/// The identifier of the create-mass command.
pub const MASS_CREATE: &str = "archbuilder.mass.create";
/// The identifier of the command that builds walls, floors and a roof from a mass.
pub const MASS_BUILD: &str = "archbuilder.mass.build";

/// The slope of the roof of a mass: as flat as a roof may be, for drainage.
const FLAT_SLOPE: &str = "1.5°";
/// The height of a new mass when none is given, in meters.
const DEFAULT_HEIGHT: f64 = 9.0;

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Parameters of `archbuilder.mass.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateMass {
    /// The storey the mass stands on; else the storey of the selection, else the lowest storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The outline `[x, y]` in meters, in order, closed implicitly.
    #[schemars(length(min = 3, max = 1000))]
    pub points: Vec<[f64; 2]>,
    /// The height (a bare number is meters); 9 m when absent.
    #[serde(default)]
    pub height: Option<QuantityParam>,
    /// The base above the storey's level (a bare number is meters).
    #[serde(default)]
    pub offset: Option<QuantityParam>,
    /// The name; `Mass n` when absent.
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub name: Option<String>,
}

/// What `archbuilder.mass.create` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct MassCreated {
    /// The new mass.
    pub mass: IdParam,
    /// The area of the outline, in square meters.
    pub footprint: f64,
    /// The floor area on all storeys inside the height, in square meters.
    pub gross_floor_area: f64,
}

fn create_mass(ctx: &mut Context<'_>, p: CreateMass) -> Result<MassCreated> {
    let storey = crate::wall::storey_for(ctx, p.storey)?;
    let meters = |ctx: &Context<'_>, q: &Option<QuantityParam>, or: f64| match q {
        Some(q) => crate::length(ctx, q).map(|q| q.value()),
        None => Ok(or),
    };
    let height = meters(ctx, &p.height, DEFAULT_HEIGHT)?;
    let offset = meters(ctx, &p.offset, 0.0)?;
    let finite = p.points.len() <= archbuilder_model::topo::MAX_CORNERS
        && p.points
            .iter()
            .flatten()
            .all(|v| v.is_finite() && v.abs() <= types::COORDINATE_RANGE.1);
    if !finite || !(HEIGHT_RANGE.0..=HEIGHT_RANGE.1).contains(&height) || !offset.is_finite() {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    let name = match p.name {
        Some(name) => name,
        None => crate::spaces::next_name(ctx, MASS, storey.id)?,
    };
    let record = Mass {
        name,
        points: p.points,
        height,
        offset,
    };
    let id = create(ctx, MASS, Some(storey.id), record.values())?;
    ensure_valid(ctx)?;
    let footprint = record.footprint();
    let snapshot = ctx.txn()?.snapshot();
    let levels =
        spatial::get(snapshot, id).map_or(0, |object| mass::floors(snapshot, &object).len());
    Ok(MassCreated {
        mass: IdParam(id),
        footprint,
        #[allow(clippy::cast_precision_loss, reason = "a count of storeys")]
        gross_floor_area: footprint * levels as f64,
    })
}

/// What a build makes of a mass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    /// A wall on every side, for every storey.
    Walls,
    /// A floor on every storey.
    Floors,
    /// A nearly flat roof on top.
    Roof,
}

/// Parameters of `archbuilder.mass.build`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BuildMass {
    /// The mass; else the selected one.
    #[serde(default)]
    pub mass: Option<IdParam>,
    /// What to make; walls, floors and the roof when empty.
    #[serde(default)]
    #[schemars(length(max = 3))]
    pub parts: Vec<Part>,
}

/// What `archbuilder.mass.build` returns.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct MassBuilt {
    /// The new walls.
    pub walls: Vec<IdParam>,
    /// The new floors.
    pub floors: Vec<IdParam>,
    /// The new roof.
    pub roof: Option<IdParam>,
}

fn params<T: serde::de::DeserializeOwned>(value: serde_json::Value) -> Result<T> {
    serde_json::from_value(value).map_err(|_| Error::new(codes::VALUE_INVALID))
}

fn build_mass(ctx: &mut Context<'_>, p: BuildMass) -> Result<MassBuilt> {
    let id: ObjectId = match p.mass {
        Some(IdParam(id)) => id,
        None => ctx
            .selection()
            .iter()
            .copied()
            .find(|id| spatial::type_of(ctx.snapshot(), *id).as_deref() == Some(MASS))
            .ok_or_else(|| Error::new(codes::NO_MASS_SELECTED))?,
    };
    let object = expect(ctx.snapshot(), id, MASS)?;
    let mass = Mass::from_values(&object.values).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let wants = |part| p.parts.is_empty() || p.parts.contains(&part);
    let top = mass::base(ctx.snapshot(), &object, &mass) + mass.height;
    let floors = mass::floors(ctx.snapshot(), &object);
    let Some(last) = floors.last().copied() else {
        return Err(Error::new(codes::MASS_NO_STOREY));
    };
    let mut out = MassBuilt::default();
    for (at, (storey, elevation)) in floors.iter().copied().enumerate() {
        let storey = IdParam(storey).0.to_string();
        if wants(Part::Floors) {
            let made = crate::floor::create_floor(
                ctx,
                params(json!({"storey": storey, "points": mass.points}))?,
            )?;
            out.floors.push(made.floor);
        }
        if wants(Part::Walls) {
            let next = floors.get(at + 1).map_or(top, |f| f.1);
            let corners = mass.points.iter().zip(mass.points.iter().cycle().skip(1));
            for (start, end) in corners {
                let made = crate::wall::create_wall(
                    ctx,
                    params(json!({"storey": storey, "start": start, "end": end,
                                  "height": next - elevation}))?,
                )?;
                out.walls.push(made.wall);
            }
        }
    }
    if wants(Part::Roof) {
        let made = crate::roof::create_roof(
            ctx,
            params(
                json!({"storey": last.0.to_string(), "points": mass.points, "slope": FLAT_SLOPE,
                          "base_offset": top - last.1}),
            )?,
        )?;
        out.roof = Some(made.roof);
    }
    ensure_valid(ctx)?;
    Ok(out)
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            MASS_CREATE,
            Msg {
                message_id: "ab-cmd-mass-create-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-mass-create-description",
            }
            .message_id,
            create_mass,
        )
        .with_prompt(Arc::new(PointsPrompts {
            first: Msg {
                message_id: "ab-prompt-mass-first",
            }
            .message_id,
            next: Msg {
                message_id: "ab-prompt-mass-next",
            }
            .message_id,
            least: 3,
            keep: &["storey", "height"],
            shapes: false,
        })),
    )?;
    registry.register(CommandSpec::new(
        MASS_BUILD,
        Msg {
            message_id: "ab-cmd-mass-build-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-mass-build-description",
        }
        .message_id,
        build_mass,
    ))
}
