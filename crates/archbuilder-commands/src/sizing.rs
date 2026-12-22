//! Sizing of runs from the flows they carry, and of circuits from their loads.
//!
//! - `archbuilder.system.size_preview`: the flow of every sized run, its size and the size it
//!   asks for, also as CSV.
//! - `archbuilder.system.size`: the same, and gives the runs those sizes.
//! - `archbuilder.circuit.size`: the standard breaker and copper cross section of a circuit.

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::{FieldPath, Snapshot, Value};
use archbuilder_model::circuit::{self, Circuit};
use archbuilder_model::sizing::{self, Method};
use archbuilder_model::types::{CIRCUIT, SYSTEM, length};
use archbuilder_model::{mep_calc, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::run::named;
use crate::structure::ensure_valid;

/// The identifier of the sizing preview.
pub const SYSTEM_SIZE_PREVIEW: &str = "archbuilder.system.size_preview";
/// The identifier of the sizing command.
pub const SYSTEM_SIZE: &str = "archbuilder.system.size";
/// The identifier of the circuit sizing command.
pub const CIRCUIT_SIZE: &str = "archbuilder.circuit.size";

/// The friction limits allowed, in pascals per meter.
const GRADIENT_RANGE: (f64, f64) = (0.05, 2000.0);
/// The velocity limits allowed, in meters per second.
const VELOCITY_RANGE: (f64, f64) = (0.1, 30.0);
/// The voltage drop limits allowed, in percent.
const DROP_RANGE: (f64, f64) = (0.5, 10.0);

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

/// How ducts and pipes are sized.
#[derive(Debug, Clone, Copy, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MethodParam {
    /// By a friction loss per meter: 1 Pa/m for ducts, 200 Pa/m for pipes.
    #[default]
    EqualFriction,
    /// By a velocity: 5 m/s for ducts, 1.5 m/s for pipes.
    Velocity,
}

/// Parameters of the sizing commands.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SizeSystem {
    /// The system, by identifier or name; every system without it.
    #[serde(default)]
    pub system: Option<String>,
    /// The method; drains are always sized by slope and filling.
    #[serde(default)]
    pub method: MethodParam,
    /// The friction limit in pascals per meter.
    #[serde(default)]
    pub gradient: Option<f64>,
    /// The velocity limit in meters per second.
    #[serde(default)]
    pub velocity: Option<f64>,
}

/// One sized run.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SizedRun {
    /// The run.
    pub run: IdParam,
    /// Its name.
    pub name: String,
    /// The design flow in litres per second.
    pub flow: f64,
    /// The diameter or width before.
    pub size: f64,
    /// The diameter or width chosen.
    pub new_size: f64,
    /// The velocity in it in meters per second; 0 for drains.
    pub velocity: f64,
}

/// What the sizing commands return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SizeResult {
    /// The sized runs.
    pub runs: Vec<SizedRun>,
    /// How many of them change.
    pub changed: usize,
    /// The report.
    pub csv: String,
}

fn rows(snapshot: &Snapshot, p: &SizeSystem) -> Result<Vec<sizing::Row>> {
    let within =
        |v: Option<f64>, (low, high): (f64, f64)| v.is_none_or(|v| (low..=high).contains(&v));
    if !within(p.gradient, GRADIENT_RANGE) || !within(p.velocity, VELOCITY_RANGE) {
        return Err(invalid());
    }
    let system = p
        .system
        .as_deref()
        .map(|s| named(snapshot, SYSTEM, s))
        .transpose()?;
    let method = match p.method {
        MethodParam::EqualFriction => Method::Friction(p.gradient),
        MethodParam::Velocity => Method::Velocity(p.velocity),
    };
    Ok(sizing::size(snapshot, system, method))
}

fn report(rows: Vec<sizing::Row>) -> SizeResult {
    let mut csv = String::from("run,flow_l_s,size_m,new_size_m,velocity_m_s\n");
    for r in &rows {
        let name = r.name.replace('"', "\"\"");
        let safe = if name.starts_with(['=', '+', '-', '@']) {
            "'"
        } else {
            ""
        };
        csv.push_str(&format!(
            "\"{safe}{name}\",{:.3},{:.3},{:.3},{:.2}\n",
            r.flow, r.size, r.new_size, r.velocity
        ));
    }
    let changed = rows
        .iter()
        .filter(|r| (r.size - r.new_size).abs() > 1.0e-9)
        .count();
    let runs = rows
        .into_iter()
        .map(|r| SizedRun {
            run: IdParam(r.run),
            name: r.name,
            flow: r.flow,
            size: r.size,
            new_size: r.new_size,
            velocity: r.velocity,
        })
        .collect();
    SizeResult { runs, changed, csv }
}

fn apply(ctx: &mut Context<'_>, p: &SizeSystem) -> Result<SizeResult> {
    let found = rows(ctx.snapshot(), p)?;
    for r in &found {
        if (r.size - r.new_size).abs() > 1.0e-9 {
            ctx.txn()?
                .modify(r.run, FieldPath::new(r.field), Some(length(r.new_size)))?;
        }
    }
    ensure_valid(ctx)?;
    Ok(report(found))
}

/// Parameters of `archbuilder.circuit.size`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SizeCircuit {
    /// The circuit, by identifier or name.
    pub circuit: String,
    /// The most voltage drop in percent, 3 without it.
    #[serde(default)]
    pub max_drop: Option<f64>,
}

/// What `archbuilder.circuit.size` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SizedCircuit {
    /// The breaker chosen, in amperes.
    pub breaker: f64,
    /// The conductor cross section chosen, in square millimeters.
    pub wire_size: f64,
    /// The voltage drop with it, in percent.
    pub drop_percent: f64,
}

fn size_circuit(ctx: &mut Context<'_>, p: &SizeCircuit) -> Result<SizedCircuit> {
    let snapshot = ctx.snapshot();
    let limit = p.max_drop.unwrap_or(3.0);
    if !(DROP_RANGE.0..=DROP_RANGE.1).contains(&limit) {
        return Err(invalid());
    }
    let id = named(snapshot, CIRCUIT, &p.circuit)?;
    let mut c = spatial::get(snapshot, id)
        .and_then(|o| Circuit::of(&o))
        .ok_or_else(invalid)?;
    let t = circuit::totals(snapshot, &c);
    // A continuous load takes a quarter more.
    let breaker = mep_calc::breaker_for(t.amperes * 1.25).ok_or_else(invalid)?;
    let wire = mep_calc::wire_for(breaker, t.amperes, t.length, t.volts, t.poles, limit)
        .ok_or_else(invalid)?;
    for (name, old, new) in [("breaker", c.breaker, breaker), ("wire_size", c.wire, wire)] {
        if (old - new).abs() > 1.0e-9 {
            ctx.txn()?
                .modify(id, FieldPath::new(name), Some(Value::F64(new)))?;
        }
    }
    ensure_valid(ctx)?;
    c.breaker = breaker;
    c.wire = wire;
    Ok(SizedCircuit {
        breaker,
        wire_size: wire,
        drop_percent: circuit::totals(ctx.snapshot(), &c).drop_percent,
    })
}

/// A message identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            SYSTEM_SIZE_PREVIEW,
            Msg {
                message_id: "ab-cmd-system-size-preview-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-system-size-preview-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, p: SizeSystem| Ok(report(rows(ctx.snapshot(), &p)?)),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    registry.register(CommandSpec::new(
        SYSTEM_SIZE,
        Msg {
            message_id: "ab-cmd-system-size-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-system-size-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, p: SizeSystem| apply(ctx, &p),
    ))?;
    registry.register(CommandSpec::new(
        CIRCUIT_SIZE,
        Msg {
            message_id: "ab-cmd-circuit-size-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-circuit-size-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, p: SizeCircuit| size_circuit(ctx, &p),
    ))
}
