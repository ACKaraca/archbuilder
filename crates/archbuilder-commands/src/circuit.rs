//! Electrical circuits and the table of a panel.
//!
//! - `archbuilder.circuit.create`: the selected devices on a panel, in the first free slot.
//! - `archbuilder.circuit.set`: the devices, slot, breaker, wire or name of a circuit.
//! - `archbuilder.panel.schedule`: the circuits of a panel by slot, the load of each phase and the
//!   table as CSV, odd slots on the left and even on the right.

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::{FieldPath, Snapshot};
use archbuilder_model::circuit::{self, BREAKER_RANGE, Circuit, SLOTS, WIRE_RANGE};
use archbuilder_model::family::loaded::Component;
use archbuilder_model::protection::{Curve, RESIDUAL_RANGE};
use archbuilder_model::types::{CIRCUIT, COMPONENT};
use archbuilder_model::{defaults, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::run::{free_name, named, project};
use crate::structure::{create, ensure_valid, language};

/// The identifier of the create-circuit command.
pub const CIRCUIT_CREATE: &str = "archbuilder.circuit.create";
/// The identifier of the command that changes a circuit.
pub const CIRCUIT_SET: &str = "archbuilder.circuit.set";
/// The identifier of the panel table command.
pub const PANEL_SCHEDULE: &str = "archbuilder.panel.schedule";

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

fn component(snapshot: &Snapshot, id: ObjectId) -> Result<Component> {
    spatial::get(snapshot, id)
        .filter(|_| spatial::type_of(snapshot, id).as_deref() == Some(COMPONENT))
        .and_then(|o| Component::of(&o))
        .ok_or_else(|| Error::new(crate::error::codes::KIND_MISMATCH))
}

/// Parameters of `archbuilder.circuit.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateCircuit {
    /// The panel; else the selected component whose family is electrical equipment.
    #[serde(default)]
    pub panel: Option<IdParam>,
    /// The devices; else the other selected components.
    #[serde(default)]
    pub objects: Option<Vec<IdParam>>,
    /// The first slot; else the first free one of the panel.
    #[serde(default)]
    pub slot: Option<u32>,
    /// The breaker in amperes, 16 without it.
    #[serde(default)]
    pub breaker: Option<f64>,
    /// The conductor cross section in square millimeters, 2.5 without it.
    #[serde(default)]
    pub wire_size: Option<f64>,
    /// The curve of the breaker, `B`, `C` or `D`.
    #[serde(default)]
    pub curve: Option<String>,
    /// The current of its device for residual current in milliamperes, 0 for none.
    #[serde(default)]
    pub residual: Option<f64>,
    /// The name; else the first free `Circuit <n>`.
    #[serde(default)]
    pub name: Option<String>,
}

/// What the circuit commands return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CircuitResult {
    /// The circuit.
    pub circuit: IdParam,
    /// Its first slot.
    pub slot: u32,
    /// The connected load in volt-amperes.
    pub load: f64,
    /// The current in amperes.
    pub current: f64,
    /// The length of its run in meters.
    pub length: f64,
    /// The voltage drop in percent.
    pub drop_percent: f64,
    /// Whether the current is over the breaker's rating.
    pub overloaded: bool,
}

fn result(snapshot: &Snapshot, c: &Circuit) -> CircuitResult {
    let t = circuit::totals(snapshot, c);
    CircuitResult {
        circuit: IdParam(c.id),
        slot: c.slot,
        load: t.va,
        current: t.amperes,
        length: t.length,
        drop_percent: t.drop_percent,
        overloaded: t.amperes > c.breaker,
    }
}

/// The curve a parameter names.
fn curve(text: Option<&str>) -> Result<Option<Curve>> {
    text.map(|t| Curve::parse(t).ok_or_else(invalid))
        .transpose()
}

/// The slots a circuit of `poles` takes from `slot` down its column.
fn taken(slot: u32, poles: u32) -> impl Iterator<Item = u32> {
    (0..poles.max(1)).map(move |k| slot + 2 * k)
}

/// Refuses settings out of range, devices that are not components and slots already taken.
pub(crate) fn check(snapshot: &Snapshot, c: &Circuit) -> Result<()> {
    let panel = c.panel.ok_or_else(invalid)?;
    component(snapshot, panel)?;
    for id in &c.loads {
        component(snapshot, *id)?;
    }
    if c.loads.contains(&panel)
        || circuit::feeds_back(snapshot, panel, &c.loads)
        || !(1..=SLOTS).contains(&c.slot)
        || !(BREAKER_RANGE.0..=BREAKER_RANGE.1).contains(&c.breaker)
        || !(WIRE_RANGE.0..=WIRE_RANGE.1).contains(&c.wire)
        || !(RESIDUAL_RANGE.0..=RESIDUAL_RANGE.1).contains(&c.residual)
    {
        return Err(invalid());
    }
    let poles = circuit::totals(snapshot, c).poles;
    let used: Vec<u32> = circuit::all(snapshot)
        .iter()
        .filter(|o| o.id != c.id && o.panel == c.panel)
        .flat_map(|o| taken(o.slot, circuit::totals(snapshot, o).poles))
        .collect();
    if taken(c.slot, poles).any(|s| used.contains(&s) || s > SLOTS) {
        return Err(invalid());
    }
    Ok(())
}

fn create_circuit(ctx: &mut Context<'_>, p: CreateCircuit) -> Result<CircuitResult> {
    let snapshot = ctx.snapshot();
    let selected: Vec<ObjectId> = ctx.selection().to_vec();
    let is_panel = |id: &ObjectId| {
        component(snapshot, *id)
            .ok()
            .and_then(|c| archbuilder_model::family::loaded::resolve(snapshot, &c).ok())
            .is_some_and(|r| {
                r.definition.header.category
                    == archbuilder_model::family::def::Category::ElectricalEquipment
            })
    };
    let panel = p
        .panel
        .map(|id| id.0)
        .or_else(|| selected.iter().copied().find(|id| is_panel(id)))
        .ok_or_else(|| Error::new(crate::error::codes::NO_CIRCUIT_SELECTED))?;
    let loads: Vec<ObjectId> = p
        .objects
        .map_or(selected, |v| v.into_iter().map(|i| i.0).collect())
        .into_iter()
        .filter(|id| *id != panel && component(snapshot, *id).is_ok())
        .collect();
    if loads.is_empty() {
        return Err(Error::new(crate::error::codes::NO_CIRCUIT_SELECTED));
    }
    let used: Vec<u32> = circuit::all(snapshot)
        .iter()
        .filter(|o| o.panel == Some(panel))
        .flat_map(|o| taken(o.slot, circuit::totals(snapshot, o).poles))
        .collect();
    let owner = project(snapshot)?;
    let lang = language(ctx);
    let name = match p.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        Some(name) => name.to_owned(),
        None => free_name(snapshot, CIRCUIT, None, |n| defaults::circuit(&lang, n)),
    };
    let mut new = Circuit {
        id: owner,
        name,
        panel: Some(panel),
        slot: 1,
        breaker: p.breaker.unwrap_or(16.0),
        wire: p.wire_size.unwrap_or(2.5),
        loads,
        curve: curve(p.curve.as_deref())?.unwrap_or_default(),
        residual: p.residual.unwrap_or(0.0),
    };
    let poles = circuit::totals(snapshot, &new).poles;
    new.slot = match p.slot {
        Some(slot) => slot,
        None => (1..=SLOTS)
            .find(|s| taken(*s, poles).all(|s| !used.contains(&s) && s <= SLOTS))
            .ok_or_else(invalid)?,
    };
    check(snapshot, &new)?;
    new.id = create(ctx, CIRCUIT, Some(owner), new.values())?;
    ensure_valid(ctx)?;
    Ok(result(ctx.snapshot(), &new))
}

/// Parameters of `archbuilder.circuit.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetCircuit {
    /// The circuit, by identifier or name.
    pub circuit: String,
    /// The devices it feeds.
    #[serde(default)]
    pub objects: Option<Vec<IdParam>>,
    /// The first slot.
    #[serde(default)]
    pub slot: Option<u32>,
    /// The breaker in amperes.
    #[serde(default)]
    pub breaker: Option<f64>,
    /// The conductor cross section in square millimeters.
    #[serde(default)]
    pub wire_size: Option<f64>,
    /// The curve of the breaker, `B`, `C` or `D`.
    #[serde(default)]
    pub curve: Option<String>,
    /// The current of its device for residual current in milliamperes, 0 for none.
    #[serde(default)]
    pub residual: Option<f64>,
}

fn set_circuit(ctx: &mut Context<'_>, p: SetCircuit) -> Result<CircuitResult> {
    let snapshot = ctx.snapshot();
    let id = named(snapshot, CIRCUIT, &p.circuit)?;
    let before = spatial::get(snapshot, id)
        .and_then(|o| Circuit::of(&o))
        .ok_or_else(invalid)?;
    let mut new = before.clone();
    if let Some(objects) = p.objects {
        new.loads = objects.into_iter().map(|i| i.0).collect();
    }
    new.slot = p.slot.unwrap_or(new.slot);
    new.breaker = p.breaker.unwrap_or(new.breaker);
    new.wire = p.wire_size.unwrap_or(new.wire);
    new.curve = curve(p.curve.as_deref())?.unwrap_or(new.curve);
    new.residual = p.residual.unwrap_or(new.residual);
    check(snapshot, &new)?;
    let names = [
        "name",
        "panel",
        "slot",
        "breaker",
        "wire_size",
        "loads",
        "curve",
        "residual",
    ];
    for ((name, value), old) in names.into_iter().zip(new.values()).zip(before.values()) {
        if value != old {
            ctx.txn()?.modify(id, FieldPath::new(name), value)?;
        }
    }
    ensure_valid(ctx)?;
    Ok(result(ctx.snapshot(), &new))
}

/// Parameters of `archbuilder.panel.schedule`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PanelSchedule {
    /// The panel.
    pub panel: IdParam,
}

/// One circuit of a panel table.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PanelRow {
    /// The first slot.
    pub slot: u32,
    /// The circuit's name.
    pub circuit: String,
    /// `L1`, `L2`, `L3` or all three.
    pub phase: String,
    /// The breaker in amperes.
    pub breaker: f64,
    /// The load in volt-amperes.
    pub load: f64,
    /// The load drawn at the same time, in volt-amperes.
    pub demand: f64,
    /// The voltage drop in percent.
    pub drop_percent: f64,
}

/// What `archbuilder.panel.schedule` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PanelTable {
    /// The circuits by slot.
    pub rows: Vec<PanelRow>,
    /// The demand on L1, L2 and L3 in volt-amperes.
    pub phase_load: [f64; 3],
    /// The whole load in volt-amperes.
    pub load: f64,
    /// The load drawn at the same time, in volt-amperes.
    pub demand: f64,
    /// The smallest standard main breaker with the reserve; none above 200 A.
    pub main_breaker: Option<f64>,
    /// The two-column table.
    pub csv: String,
}

/// A CSV field; a leading formula sign is made text.
fn field(text: &str) -> String {
    let safe = if text.starts_with(['=', '+', '-', '@']) {
        format!("'{text}")
    } else {
        text.to_owned()
    };
    format!("\"{}\"", safe.replace('"', "\"\""))
}

fn panel_table(snapshot: &Snapshot, p: &PanelSchedule) -> Result<PanelTable> {
    component(snapshot, p.panel.0)?;
    let mut rows = Vec::new();
    let board = circuit::boards(snapshot)
        .into_iter()
        .find(|b| b.id == Some(p.panel.0))
        .unwrap_or_default();
    for c in circuit::all(snapshot)
        .iter()
        .filter(|c| c.panel == Some(p.panel.0))
    {
        let t = circuit::totals(snapshot, c);
        rows.push(PanelRow {
            slot: c.slot,
            circuit: c.name.clone(),
            phase: t.phase.to_owned(),
            breaker: c.breaker,
            load: t.va,
            demand: t.demand,
            drop_percent: t.drop_percent,
        });
    }
    let side = |slot: u32| {
        rows.iter().find(|r| r.slot == slot).map_or_else(
            || [String::new(), String::new(), String::new()],
            |r| [field(&r.circuit), r.breaker.to_string(), r.load.to_string()],
        )
    };
    let last = rows.iter().map(|r| r.slot).max().unwrap_or(0).div_ceil(2);
    let mut csv = String::from("slot,circuit,breaker_a,load_va,load_va,breaker_a,circuit,slot\n");
    for row in 0..last {
        let (odd, even) = (2 * row + 1, 2 * row + 2);
        let ([a, b, c], [d, e, f]) = (side(odd), side(even));
        csv.push_str(&format!("{odd},{a},{b},{c},{f},{e},{d},{even}\n"));
    }
    let [l1, l2, l3] = board.phases;
    csv.push_str(&format!("L1,{l1:.0},L2,{l2:.0},L3,{l3:.0}\n"));
    csv.push_str(&format!(
        "demand,{:.0},main_breaker_a,{}\n",
        board.demand,
        board.main.map_or_else(String::new, |a| format!("{a:.0}"))
    ));
    Ok(PanelTable {
        load: rows.iter().map(|r| r.load).sum(),
        rows,
        phase_load: board.phases,
        demand: board.demand,
        main_breaker: board.main,
        csv,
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
    registry.register(CommandSpec::new(
        CIRCUIT_CREATE,
        Msg {
            message_id: "ab-cmd-circuit-create-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-circuit-create-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, p: CreateCircuit| create_circuit(ctx, p),
    ))?;
    registry.register(CommandSpec::new(
        CIRCUIT_SET,
        Msg {
            message_id: "ab-cmd-circuit-set-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-circuit-set-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, p: SetCircuit| set_circuit(ctx, p),
    ))?;
    registry.register(
        CommandSpec::new(
            PANEL_SCHEDULE,
            Msg {
                message_id: "ab-cmd-panel-schedule-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-panel-schedule-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, p: PanelSchedule| panel_table(ctx.snapshot(), &p),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
