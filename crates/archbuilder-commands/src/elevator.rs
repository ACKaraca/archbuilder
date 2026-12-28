//! `archbuilder.elevator.create`: an elevator on its base storey.
//!
//! The elevator is its authored data ([`archbuilder_model::elevator::Elevator`]): the middle of the
//! car (`center`), the direction the doors face (`to`, a point they face, or `direction`, an angle;
//! along the x axis without either), the car size, the clearance to the shaft walls, the width of
//! the landing doors, the pit, the overrun, the top level (the highest level of the building
//! without one) and the levels it serves (every level from the base to the top without a list).
//! The shaft it makes cuts the floors, roofs and ceilings it passes through; nothing of that is
//! stored. A car that does not fit its sizes, or a top that is not above the base, is refused.
//! One call is one transaction, one undo step.
//!
//! `archbuilder.escalator.create` and `archbuilder.moving_walk.create` make the same record with an
//! incline, from the edge of the lower landing toward the point the way goes to.

use arc_base::{Dimension, Error, ObjectId, Result};
use arc_command::prompt::{Accept, PointDims, PromptSequence, PromptStep};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use archbuilder_model::elevator::{
    DEFAULT_CAR, DEFAULT_CLEARANCE, DEFAULT_DOOR_WIDTH, DEFAULT_OVERRUN, DEFAULT_PIT, Elevator,
};
use archbuilder_model::types::{ELEVATOR, LEVEL};
use archbuilder_model::{defaults, names, spatial, types};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::structure::{create, ensure_valid, expect, language};

/// The identifier of the create-elevator command.
pub const ELEVATOR_CREATE: &str = "archbuilder.elevator.create";
/// The identifier of the create-escalator command.
pub const ESCALATOR_CREATE: &str = "archbuilder.escalator.create";
/// The identifier of the create-moving-walk command.
pub const MOVING_WALK_CREATE: &str = "archbuilder.moving_walk.create";

/// Parameters of `archbuilder.elevator.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateElevator {
    /// The base storey; else the storey of the selection, else the lowest storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The middle of the car, `[x, y]` in meters.
    pub center: [f64; 2],
    /// A point the doors face.
    #[serde(default)]
    pub to: Option<[f64; 2]>,
    /// The direction the doors face as an angle, used without `to` (a number is radians, a text
    /// number such as `"90"` degrees).
    #[serde(default)]
    pub direction: Option<QuantityParam>,
    /// The car width across the doors; 1.1 m when absent.
    #[serde(default)]
    pub car_width: Option<QuantityParam>,
    /// The car depth; 1.4 m when absent.
    #[serde(default)]
    pub car_depth: Option<QuantityParam>,
    /// The clearance between the car and the shaft walls; 0.15 m when absent.
    #[serde(default)]
    pub clearance: Option<QuantityParam>,
    /// The width of the landing doors; 0.9 m when absent.
    #[serde(default)]
    pub door_width: Option<QuantityParam>,
    /// The pit depth below the base level; 1.2 m when absent.
    #[serde(default)]
    pub pit: Option<QuantityParam>,
    /// The overrun above the top level; 1 m when absent.
    #[serde(default)]
    pub overrun: Option<QuantityParam>,
    /// The top level; else the highest level of the building.
    #[serde(default)]
    pub top_level: Option<IdParam>,
    /// The levels served; else every level from the base to the top.
    #[serde(default)]
    pub stops: Option<Vec<IdParam>>,
    /// The name; else the first free `Elevator <n>` of the storey.
    #[serde(default)]
    pub name: Option<String>,
}

/// What `archbuilder.elevator.create` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ElevatorCreated {
    /// The new elevator.
    pub elevator: IdParam,
    /// Its base storey.
    pub storey: IdParam,
    /// The levels it stops at, from the bottom up.
    pub stops: usize,
    /// The elevations the shaft spans (base level, top of the overrun), in meters.
    pub span: [f64; 2],
    /// The area of the shaft in plan, in square meters.
    pub shaft_area: f64,
}

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

pub(crate) fn next_name(snapshot: &arc_doc::Snapshot, storey: ObjectId, tongue: &str) -> String {
    let count = spatial::children(snapshot, ELEVATOR, storey).len();
    free_name(snapshot, storey, count + 1, |n| {
        defaults::elevator(tongue, n)
    })
}

fn free_name(
    snapshot: &arc_doc::Snapshot,
    storey: ObjectId,
    from: usize,
    name: impl Fn(usize) -> String,
) -> String {
    let used = spatial::children(snapshot, ELEVATOR, storey);
    let taken = |name: &str| {
        used.iter()
            .any(|f| types::text(&f.values, 0).is_some_and(|n| names::same(n, name)))
    };
    (from..)
        .map(name)
        .find(|name| !taken(name))
        .unwrap_or_default()
}

fn create_elevator(ctx: &mut Context<'_>, p: CreateElevator) -> Result<ElevatorCreated> {
    let storey = crate::wall::storey_for(ctx, p.storey)?.id;
    let meters = |ctx: &Context<'_>, param: &Option<QuantityParam>, default: f64| match param {
        Some(param) => crate::length(ctx, param).map(|q| q.value()),
        None => Ok(default),
    };
    let direction = match (&p.to, &p.direction) {
        (Some(to), _) => {
            let d = [to[0] - p.center[0], to[1] - p.center[1]];
            if !d.iter().all(|v| v.is_finite()) || d[0].hypot(d[1]) < 1.0e-6 {
                return Err(invalid());
            }
            d[1].atan2(d[0])
        }
        (None, Some(QuantityParam::Text(t))) if t.trim().parse::<f64>().is_ok() => {
            t.trim().parse::<f64>().unwrap_or(0.0).to_radians()
        }
        (None, Some(param)) => ctx.quantity(param, Dimension::ANGLE)?.value(),
        (None, None) => 0.0,
    };
    let top_level = match p.top_level {
        Some(IdParam(id)) => Some(expect(ctx.snapshot(), id, LEVEL)?.id),
        None => None,
    };
    let mut stops = Vec::new();
    for IdParam(id) in p.stops.unwrap_or_default() {
        stops.push(expect(ctx.snapshot(), id, LEVEL)?.id);
    }
    let elevator = Elevator {
        center: p.center,
        direction,
        car: [
            meters(ctx, &p.car_width, DEFAULT_CAR[0])?,
            meters(ctx, &p.car_depth, DEFAULT_CAR[1])?,
        ],
        clearance: meters(ctx, &p.clearance, DEFAULT_CLEARANCE)?,
        door_width: meters(ctx, &p.door_width, DEFAULT_DOOR_WIDTH)?,
        pit: meters(ctx, &p.pit, DEFAULT_PIT)?,
        overrun: meters(ctx, &p.overrun, DEFAULT_OVERRUN)?,
        top_level,
        stops,
        conveyor: None,
    };
    if !elevator.sizes_ok() {
        return Err(invalid());
    }
    let tongue = language(ctx);
    let name = match p.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        Some(name) => name.to_owned(),
        None => next_name(ctx.snapshot(), storey, &tongue),
    };
    let id = create(ctx, ELEVATOR, Some(storey), elevator.values(&name))?;
    ensure_valid(ctx)?;
    let derived = {
        let txn = ctx.txn()?;
        spatial::get(txn.snapshot(), id)
            .and_then(|o| archbuilder_model::elevator::derived(txn.snapshot(), &o))
    };
    // A top that is not above the base leaves the elevator without a shaft: refused.
    let derived = derived.ok_or_else(invalid)?;
    ctx.set_selection_after(vec![id]);
    let outline = derived.elevator.shaft_outline();
    Ok(ElevatorCreated {
        elevator: IdParam(id),
        storey: IdParam(storey),
        stops: derived.stops.len(),
        span: [derived.z().0, derived.z().1],
        shaft_area: archbuilder_model::floor::signed_area(&outline).abs(),
    })
}

/// Parameters of `archbuilder.escalator.create` and `archbuilder.moving_walk.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateConveyor {
    /// The storey it starts on; else the storey of the selection, else the lowest storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The middle of the edge of the lower landing, `[x, y]` in meters.
    pub start: [f64; 2],
    /// A point the way goes to; a level moving walk ends there.
    pub to: [f64; 2],
    /// The width of a step; 1 m when absent.
    #[serde(default)]
    pub width: Option<QuantityParam>,
    /// The incline as an angle (a number is radians, a text number such as `"30"` degrees): 30
    /// degrees for an escalator, level for a moving walk when absent.
    #[serde(default)]
    pub incline: Option<QuantityParam>,
    /// The level it climbs to; else the next one.
    #[serde(default)]
    pub top_level: Option<IdParam>,
    /// The name; else the first free `Escalator <n>` or `Moving walk <n>` of the storey.
    #[serde(default)]
    pub name: Option<String>,
}

/// What the commands that make a conveyor return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ConveyorCreated {
    /// The new escalator or moving walk.
    pub elevator: IdParam,
    /// Its storey.
    pub storey: IdParam,
    /// Its length in plan, in meters.
    pub length: f64,
    /// How far it climbs, in meters.
    pub rise: f64,
}

fn create_conveyor(
    ctx: &mut Context<'_>,
    steps: bool,
    p: CreateConveyor,
) -> Result<ConveyorCreated> {
    use archbuilder_model::elevator::{BALUSTRADE, Conveyor, LENGTH_RANGE, WALK_INCLINE};
    let storey = crate::wall::storey_for(ctx, p.storey)?.id;
    let d = [p.to[0] - p.start[0], p.to[1] - p.start[1]];
    let away = d[0].hypot(d[1]);
    if !away.is_finite() || away < 1.0e-6 {
        return Err(invalid());
    }
    let incline = match &p.incline {
        Some(QuantityParam::Text(t)) if t.trim().parse::<f64>().is_ok() => {
            t.trim().parse::<f64>().unwrap_or(0.0).to_radians()
        }
        Some(param) => ctx.quantity(param, Dimension::ANGLE)?.value(),
        None if steps => 30.0_f64.to_radians(),
        None => 0.0,
    };
    // An escalator has steps and a moving walk none: the other command is meant.
    if (incline > WALK_INCLINE) != steps {
        return Err(invalid());
    }
    let width = match &p.width {
        Some(param) => crate::length(ctx, param)?.value(),
        None => 1.0,
    };
    let top_level = match p.top_level {
        Some(IdParam(id)) => Some(expect(ctx.snapshot(), id, LEVEL)?.id),
        None => None,
    };
    let elevator = Elevator {
        center: p.start,
        direction: d[1].atan2(d[0]),
        car: [width, DEFAULT_CAR[1]],
        clearance: BALUSTRADE,
        door_width: width,
        pit: 0.0,
        overrun: 0.0,
        top_level,
        stops: Vec::new(),
        conveyor: Some(Conveyor {
            incline,
            length: away.clamp(LENGTH_RANGE.0, LENGTH_RANGE.1),
        }),
    };
    if !elevator.sizes_ok() {
        return Err(invalid());
    }
    let tongue = language(ctx);
    let name = match p.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        Some(name) => name.to_owned(),
        None => free_name(ctx.snapshot(), storey, 1, |n| {
            defaults::conveyor(&tongue, steps, n)
        }),
    };
    let id = create(ctx, ELEVATOR, Some(storey), elevator.values(&name))?;
    ensure_valid(ctx)?;
    let derived = {
        let txn = ctx.txn()?;
        spatial::get(txn.snapshot(), id)
            .and_then(|o| archbuilder_model::elevator::derived(txn.snapshot(), &o))
    };
    let derived = derived.ok_or_else(|| Error::new(codes::CONVEYOR_LEVEL))?;
    ctx.set_selection_after(vec![id]);
    Ok(ConveyorCreated {
        elevator: IdParam(id),
        storey: IdParam(storey),
        length: derived.elevator.car[1],
        rise: derived.top - derived.base,
    })
}

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let point = || Accept::Point {
        dims: PointDims::Two,
    };
    let prompts = PromptSequence::new()
        .step(PromptStep::new(
            "center",
            Msg {
                message_id: "ab-prompt-elevator-center",
            }
            .message_id,
            point(),
        ))
        .step(PromptStep::new(
            "to",
            Msg {
                message_id: "ab-prompt-elevator-front",
            }
            .message_id,
            point(),
        ));
    registry.register(
        CommandSpec::new(
            ELEVATOR_CREATE,
            Msg {
                message_id: "ab-cmd-elevator-create-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-elevator-create-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, p: CreateElevator| create_elevator(ctx, p),
        )
        .with_prompts(prompts),
    )?;
    let conveyors = [
        (
            ESCALATOR_CREATE,
            true,
            Msg {
                message_id: "ab-cmd-escalator-create-label",
            },
            Msg {
                message_id: "ab-cmd-escalator-create-description",
            },
        ),
        (
            MOVING_WALK_CREATE,
            false,
            Msg {
                message_id: "ab-cmd-moving-walk-create-label",
            },
            Msg {
                message_id: "ab-cmd-moving-walk-create-description",
            },
        ),
    ];
    for (id, steps, label, description) in conveyors {
        let prompts = PromptSequence::new()
            .step(PromptStep::new(
                "start",
                Msg {
                    message_id: "ab-prompt-conveyor-start",
                }
                .message_id,
                point(),
            ))
            .step(PromptStep::new(
                "to",
                Msg {
                    message_id: "ab-prompt-conveyor-to",
                }
                .message_id,
                point(),
            ));
        registry.register(
            CommandSpec::new(
                id,
                label.message_id,
                description.message_id,
                move |ctx: &mut Context<'_>, p: CreateConveyor| create_conveyor(ctx, steps, p),
            )
            .with_prompts(prompts),
        )?;
    }
    Ok(())
}
