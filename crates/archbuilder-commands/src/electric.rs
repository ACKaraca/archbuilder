//! The electrical figures of the project.
//!
//! - `archbuilder.electric.settings`: the shares drawn at the same time, the reserve, the light
//!   wanted in single rooms and the boards on one phase.
//! - `archbuilder.panel.report`: the connected load, the demand, the phases and the main breaker
//!   of every panel, also as CSV.
//! - `archbuilder.panel.protection`: the current of a short circuit at every panel and circuit, and
//!   whether the breakers open on it, one after the other, also as CSV.
//! - `archbuilder.panel.protect`: gives circuits the devices for residual current and the
//!   conductors the check asks for.
//! - `archbuilder.panel.balance`: spreads the circuits of a panel over its phases.
//! - `archbuilder.light.report`: the light of every room against the light wanted, also as CSV.
//! - `archbuilder.light.layout`: gives rooms the rows of lamps that light them.

use arc_base::{Error, ObjectId, Result};
use arc_command::{
    CommandSpec, Context, IdParam, Permission, QuantityParam, Registry, UndoBehavior,
};
use arc_doc::{FieldPath, Snapshot, Value};
use archbuilder_model::circuit::{self, Circuit};
use archbuilder_model::electric::{self, Light, Place, Settings};
use archbuilder_model::family::loaded::{self, Component, FamilyType};
use archbuilder_model::types::{CIRCUIT, COMPONENT, ROOM};
use archbuilder_model::{ceiling, protection, selection, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::family_project::{LoadLibrary, load_library, resolve_type};
use crate::loads::quoted;
use crate::run::project;
use crate::structure::{create, ensure_valid};

/// The identifier of the command that sets what the electrical figures are made with.
pub const ELECTRIC_SETTINGS: &str = "archbuilder.electric.settings";
/// The identifier of the report on the panels.
pub const PANEL_REPORT: &str = "archbuilder.panel.report";
/// The identifier of the check of the breakers.
pub const PANEL_PROTECTION: &str = "archbuilder.panel.protection";
/// The identifier of the command that gives circuits what the check asks for.
pub const PANEL_PROTECT: &str = "archbuilder.panel.protect";
/// The identifier of the command that evens out the phases of a panel.
pub const PANEL_BALANCE: &str = "archbuilder.panel.balance";
/// The identifier of the report on the light of the rooms.
pub const LIGHT_REPORT: &str = "archbuilder.light.report";
/// The identifier of the command that lays out the lamps of rooms.
pub const LIGHT_LAYOUT: &str = "archbuilder.light.layout";

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

/// Parameters of `archbuilder.electric.settings`; only what is given changes.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetElectric {
    /// The share of the lighting drawn at the same time, 0 to 1.
    #[serde(default)]
    pub lighting: Option<f64>,
    /// The share of the sockets, 0 to 1.
    #[serde(default)]
    pub sockets: Option<f64>,
    /// The share of fans, pumps, heating and cooling, 0 to 1.
    #[serde(default)]
    pub machines: Option<f64>,
    /// The share of everything else, 0 to 1.
    #[serde(default)]
    pub other: Option<f64>,
    /// What a panel keeps free, as a share of its demand, 0 to 1.
    #[serde(default)]
    pub reserve: Option<f64>,
    /// What age and dust leave of the light of a lamp, 0.1 to 1.
    #[serde(default)]
    pub upkeep: Option<f64>,
    /// The height the light is wanted at, over the floor, in meters.
    #[serde(default)]
    pub desk: Option<f64>,
    /// The power of the transformer in kVA.
    #[serde(default)]
    pub transformer: Option<f64>,
    /// The short circuit voltage of the transformer in percent.
    #[serde(default)]
    pub impedance: Option<f64>,
    /// The length of the cable that feeds the building, in meters.
    #[serde(default)]
    pub service_length: Option<f64>,
    /// The cross section of that cable in square millimeters.
    #[serde(default)]
    pub service_wire: Option<f64>,
    /// Whether the building has an earth of its own (TT) instead of that of the network (TN).
    #[serde(default)]
    pub own_earth: Option<bool>,
    /// The resistance of that earth in ohms.
    #[serde(default)]
    pub earth: Option<f64>,
    /// The rooms `lux` is for.
    #[serde(default)]
    pub rooms: Vec<IdParam>,
    /// The light wanted in `rooms`; 0 goes back to what their names ask for.
    #[serde(default)]
    pub lux: Option<f64>,
    /// The panels `phases` is for.
    #[serde(default)]
    pub panels: Vec<IdParam>,
    /// The phases of `panels`, 1 or 3.
    #[serde(default)]
    pub phases: Option<u32>,
}

/// What the commands that change the model return.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct ElectricDone {
    /// How many things changed.
    pub changed: usize,
}

fn of_type(snapshot: &Snapshot, id: ObjectId, key: &str) -> Result<()> {
    if spatial::type_of(snapshot, id).as_deref() == Some(key) {
        Ok(())
    } else {
        Err(Error::new(codes::KIND_MISMATCH))
    }
}

/// Stores `new` in place of `before`; whether anything changed.
pub(crate) fn keep(ctx: &mut Context<'_>, before: &Settings, mut new: Settings) -> Result<bool> {
    let snapshot = ctx.snapshot().clone();
    // What is gone from the model needs no setting.
    let there = |id: &String| {
        id.parse::<ObjectId>()
            .is_ok_and(|id| spatial::get(&snapshot, id).is_some())
    };
    new.rooms.retain(|id, _| there(id));
    new.single.retain(there);
    new.switches.retain(|id, _| there(id));
    new.switches
        .values_mut()
        .for_each(|lamps| lamps.retain(there));
    if new == *before {
        return Ok(false);
    }
    let text = Some(&new)
        .filter(|s| s.valid())
        .and_then(Settings::to_text)
        .ok_or_else(invalid)?;
    let id = project(&snapshot)?;
    let value = Some(Value::String(text));
    ctx.txn()?.modify(id, FieldPath::new("electric"), value)?;
    Ok(true)
}

fn set(ctx: &mut Context<'_>, p: &SetElectric) -> Result<ElectricDone> {
    let snapshot = ctx.snapshot().clone();
    let before = Settings::of(&snapshot);
    let mut new = before.clone();
    for (value, given) in [
        (&mut new.lighting, p.lighting),
        (&mut new.sockets, p.sockets),
        (&mut new.machines, p.machines),
        (&mut new.other, p.other),
        (&mut new.reserve, p.reserve),
        (&mut new.upkeep, p.upkeep),
        (&mut new.desk, p.desk),
        (&mut new.supply.transformer, p.transformer),
        (&mut new.supply.impedance, p.impedance),
        (&mut new.supply.length, p.service_length),
        (&mut new.supply.wire, p.service_wire),
        (&mut new.supply.earth, p.earth),
    ] {
        *value = given.unwrap_or(*value);
    }
    new.supply.own_earth = p.own_earth.unwrap_or(new.supply.own_earth);
    if p.rooms.is_empty() != p.lux.is_none() || p.panels.is_empty() != p.phases.is_none() {
        return Err(invalid());
    }
    for room in &p.rooms {
        of_type(&snapshot, room.0, ROOM)?;
        match p.lux.filter(|v| v.abs() > 0.0) {
            Some(lux) => new.rooms.insert(room.0.to_string(), lux),
            None => new.rooms.remove(&room.0.to_string()),
        };
    }
    for panel in &p.panels {
        of_type(&snapshot, panel.0, COMPONENT)?;
        match p.phases {
            Some(1) => new.single.insert(panel.0.to_string()),
            Some(3) => new.single.remove(&panel.0.to_string()),
            _ => return Err(invalid()),
        };
    }
    if !keep(ctx, &before, new)? {
        return Ok(ElectricDone::default());
    }
    ensure_valid(ctx)?;
    // A panel of three phases takes three slots in the one that feeds it.
    let after = ctx.txn()?.snapshot().clone();
    for c in circuit::all(&after) {
        if c.loads.iter().any(|l| p.panels.iter().any(|q| q.0 == *l)) {
            crate::circuit::check(&after, &c)?;
        }
    }
    Ok(ElectricDone { changed: 1 })
}

/// The reports take no parameters.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReportParams {}

/// One panel of the report.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PanelFigures {
    /// The panel.
    pub panel: IdParam,
    /// Its name on the drawings.
    pub name: String,
    /// The circuit that feeds it, when another panel does.
    pub fed_by: Option<IdParam>,
    /// 1 or 3.
    pub phases: u32,
    /// The connected lighting, sockets, machines and other loads in volt-amperes.
    pub connected: [f64; 4],
    /// The load drawn at the same time, in volt-amperes.
    pub demand: f64,
    /// The demand on L1, L2 and L3.
    pub phase_demand: [f64; 3],
    /// How far the phases are from their mean, as a share of it.
    pub uneven: f64,
    /// The current of the phase that carries the most, in amperes.
    pub current: f64,
    /// The smallest standard main breaker with the reserve; none above 200 A.
    pub main_breaker: Option<f64>,
}

/// What `archbuilder.panel.report` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PanelReport {
    /// The panels, those no other panel feeds first.
    pub panels: Vec<PanelFigures>,
    /// The same as a table.
    pub csv: String,
}

fn panel_report(snapshot: &Snapshot) -> PanelReport {
    let mut csv = String::from(
        "panel,phases,lighting_va,sockets_va,machines_va,other_va,demand_va,l1_va,l2_va,l3_va,\
         current_a,main_breaker_a\n",
    );
    let panels = circuit::boards(snapshot)
        .into_iter()
        .filter_map(|b| {
            let phases = if b.three { 3 } else { 1 };
            let [lighting, sockets, machines, other] = b.connected;
            let [l1, l2, l3] = b.phases;
            let main = b.main.map_or_else(String::new, |a| format!("{a:.0}"));
            csv.push_str(&format!(
                "{},{phases},{lighting:.0},{sockets:.0},{machines:.0},{other:.0},{:.0},{l1:.0},\
                 {l2:.0},{l3:.0},{:.1},{main}\n",
                quoted(&b.name),
                b.demand,
                b.amperes
            ));
            Some(PanelFigures {
                panel: IdParam(b.id?),
                uneven: b.uneven(),
                name: b.name,
                fed_by: b.fed_by.map(IdParam),
                phases,
                connected: b.connected,
                demand: b.demand,
                phase_demand: b.phases,
                current: b.amperes,
                main_breaker: b.main,
            })
        })
        .collect();
    PanelReport { panels, csv }
}

/// A panel in the check of the breakers.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PanelProtection {
    /// The panel.
    pub panel: IdParam,
    /// Its name on the drawings.
    pub name: String,
    /// The breaker in front of it in amperes.
    pub breaker: Option<f64>,
    /// The largest current of a short circuit at it, in amperes.
    pub short_circuit: f64,
    /// The breaking capacity its breakers need, in kiloamperes; none above 100.
    pub breaking: Option<f64>,
    /// The drop of the voltage up to it, in percent.
    pub drop_percent: f64,
    /// The cross section the service cable needs, for a panel at the service.
    pub service_wire: Option<f64>,
    /// What is wrong: `service` or `main`.
    pub findings: Vec<String>,
}

/// A circuit in the check of the breakers.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CircuitProtection {
    /// The circuit.
    pub circuit: IdParam,
    /// Its name.
    pub name: String,
    /// Its panel.
    pub panel: IdParam,
    /// Its breaker as written: `C16`.
    pub breaker: String,
    /// The current of its device for residual current in milliamperes; 0 without one.
    pub residual: f64,
    /// The smallest current of a short circuit at its end, in amperes.
    pub short_circuit: f64,
    /// The current that surely opens its breaker at once, in amperes.
    pub opens: f64,
    /// The drop of the voltage from the service to its end, in percent.
    pub drop_percent: f64,
    /// Up to which current the breaker in front stays closed; none when it always does.
    pub selective_to: Option<f64>,
    /// The smallest cross section that passes, when there is one.
    pub wire: Option<f64>,
    /// What is wrong: `overload`, `conductor`, `disconnection`, `energy`, `residual`,
    /// `selectivity`, `residual_selectivity` or `drop`.
    pub findings: Vec<String>,
}

/// What `archbuilder.panel.protection` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ProtectionReport {
    /// The panels.
    pub panels: Vec<PanelProtection>,
    /// The circuits by panel and slot.
    pub circuits: Vec<CircuitProtection>,
    /// The circuits as a table.
    pub csv: String,
}

fn protection_report(snapshot: &Snapshot) -> ProtectionReport {
    let found = protection::of(snapshot);
    let names = |f: &[protection::Finding]| f.iter().map(|f| f.name().to_owned()).collect();
    let mut csv = String::from(
        "panel,circuit,breaker,residual_ma,short_circuit_a,opens_a,drop_percent,findings\n",
    );
    for c in &found.circuits {
        let panel = found.panels.iter().find(|p| p.id == c.panel);
        let findings: Vec<&str> = c.findings.iter().map(|f| f.name()).collect();
        csv.push_str(&format!(
            "{},{},{},{},{:.0},{:.0},{:.2},{}\n",
            quoted(panel.map_or("", |p| &p.name)),
            quoted(&c.name),
            c.breaker,
            c.residual,
            c.least,
            c.opens,
            c.drop,
            findings.join(" ")
        ));
    }
    ProtectionReport {
        panels: found
            .panels
            .into_iter()
            .map(|p| PanelProtection {
                panel: IdParam(p.id),
                name: p.name,
                breaker: p.front,
                short_circuit: p.most,
                breaking: p.breaking,
                drop_percent: p.drop,
                service_wire: p.service,
                findings: names(&p.findings),
            })
            .collect(),
        circuits: found
            .circuits
            .into_iter()
            .map(|c| CircuitProtection {
                circuit: IdParam(c.id),
                name: c.name,
                panel: IdParam(c.panel),
                breaker: c.breaker,
                residual: c.residual,
                short_circuit: c.least,
                opens: c.opens,
                drop_percent: c.drop,
                selective_to: c.selective,
                wire: c.wire,
                findings: names(&c.findings),
            })
            .collect(),
        csv,
    }
}

/// Parameters of `archbuilder.panel.protect`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProtectPanels {
    /// The circuits; every one without them.
    #[serde(default)]
    pub circuits: Option<Vec<IdParam>>,
    /// Gives those that need it a device for residual current of 30 mA.
    #[serde(default)]
    pub residual: bool,
    /// Gives those whose conductor is too small the smallest that passes.
    #[serde(default)]
    pub wires: bool,
}

fn protect(ctx: &mut Context<'_>, p: &ProtectPanels) -> Result<ElectricDone> {
    use protection::Finding;
    if !p.residual && !p.wires {
        return Err(invalid());
    }
    let mut changed = std::collections::BTreeSet::new();
    let wanted = |id: ObjectId| {
        p.circuits
            .as_ref()
            .is_none_or(|c| c.iter().any(|i| i.0 == id))
    };
    if p.residual {
        let found = protection::of(ctx.snapshot());
        for c in found.circuits.iter().filter(|c| wanted(c.id)) {
            if c.findings.contains(&Finding::Residual) {
                let value = Some(Value::F64(protection::PEOPLE));
                ctx.txn()?.modify(c.id, FieldPath::new("residual"), value)?;
                changed.insert(c.id);
            }
        }
    }
    let mut sized = std::collections::BTreeSet::new();
    if p.wires {
        // With the devices in place some conductors need not grow. A larger feeder helps those
        // behind it, so the circuits come in the order the current reaches them.
        loop {
            let found = protection::of(ctx.snapshot());
            let next = found.circuits.iter().find(|c| {
                wanted(c.id)
                    && c.findings.iter().any(|f| {
                        matches!(
                            f,
                            Finding::Conductor
                                | Finding::Disconnection
                                | Finding::Energy
                                | Finding::Drop
                        )
                    })
                    && c.wire.is_some()
                    && !sized.contains(&c.id)
            });
            let Some((id, wire)) = next.and_then(|c| Some((c.id, c.wire?))) else {
                break;
            };
            sized.insert(id);
            changed.insert(id);
            ctx.txn()?
                .modify(id, FieldPath::new("wire_size"), Some(Value::F64(wire)))?;
        }
    }
    ensure_valid(ctx)?;
    Ok(ElectricDone {
        changed: changed.len(),
    })
}

/// Parameters of `archbuilder.panel.balance`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BalancePanel {
    /// The panel.
    pub panel: IdParam,
}

fn balance(ctx: &mut Context<'_>, p: &BalancePanel) -> Result<ElectricDone> {
    of_type(ctx.snapshot(), p.panel.0, COMPONENT)?;
    let moves = circuit::balanced(ctx.snapshot(), p.panel.0);
    for (id, slot) in &moves {
        let value = Some(Value::I64(i64::from(*slot)));
        ctx.txn()?.modify(*id, FieldPath::new("slot"), value)?;
    }
    if !moves.is_empty() {
        ensure_valid(ctx)?;
    }
    Ok(ElectricDone {
        changed: moves.len(),
    })
}

/// One room of the light report.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RoomLight {
    /// The room.
    pub room: IdParam,
    /// Its number and name.
    pub name: String,
    /// The light wanted, in lux.
    pub wanted: f64,
    /// The mean light at the height of a desk, in lux.
    pub average: f64,
    /// The darkest point, in lux.
    pub least: f64,
    /// How many lamps it has.
    pub lamps: usize,
    /// Their load per square meter of floor, in volt-amperes.
    pub load_density: f64,
    /// Whether the light is enough.
    pub enough: bool,
    /// The unified glare rating from the worst seat; absent where no lamp dazzles.
    pub glare: Option<f64>,
    /// The highest rating that is usual in such a room.
    pub glare_limit: f64,
}

/// What `archbuilder.light.report` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LightReport {
    /// The enclosed rooms, by storey.
    pub rooms: Vec<RoomLight>,
    /// The same as a table.
    pub csv: String,
}

fn light_report(snapshot: &Snapshot) -> LightReport {
    let mut csv = String::from(
        "room,wanted_lux,average_lux,least_lux,lamps,load_va_m2,glare_ugr,glare_limit\n",
    );
    let rooms = electric::rooms(snapshot, &Settings::of(snapshot), &|| true)
        .into_iter()
        .map(|r| {
            let load_density = if r.area > 0.0 { r.load / r.area } else { 0.0 };
            csv.push_str(&format!(
                "{},{:.0},{:.0},{:.0},{},{load_density:.1},{},{:.0}\n",
                quoted(&r.name),
                r.wanted,
                r.average,
                r.least,
                r.lamps,
                r.glare.map(|g| format!("{g:.1}")).unwrap_or_default(),
                r.bearable
            ));
            RoomLight {
                room: IdParam(r.room),
                enough: r.enough(),
                name: r.name,
                wanted: r.wanted,
                average: r.average,
                least: r.least,
                lamps: r.lamps,
                load_density,
                glare: r.glare,
                glare_limit: r.bearable,
            }
        })
        .collect();
    LightReport { rooms, csv }
}

/// Parameters of `archbuilder.light.layout`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayOutLight {
    /// The rooms; else the selected ones.
    #[serde(default)]
    pub rooms: Vec<IdParam>,
    /// The type of the lamps, by identifier or name; else that of the lamps the room has, else
    /// the type of the project's lamps with the most light.
    #[serde(default, rename = "type")]
    #[schemars(length(min = 1, max = 600))]
    pub lamp_type: Option<String>,
    /// The height of the underside of the lamps over the floor (a bare number is meters); else
    /// they hang under the ceiling.
    #[serde(default)]
    pub height: Option<QuantityParam>,
}

/// What `archbuilder.light.layout` returns.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct LightLaidOut {
    /// The new lamps.
    pub lamps: Vec<IdParam>,
    /// The rooms that had enough light already and stay as they are.
    pub enough: usize,
    /// The rooms that no number of these lamps lights.
    pub too_dark: usize,
}

/// A lamp of a family type as it would stand at the origin: its light, and the lowest and
/// highest point and the middle in plan of its body.
struct Sample {
    family_type: ObjectId,
    light: Light,
    z: (f64, f64),
    middle: [f64; 2],
}

fn sample(snapshot: &Snapshot, family_type: ObjectId) -> Option<Sample> {
    let component = Component {
        work_plane: None,
        id: family_type,
        storey: None,
        name: String::new(),
        family_type,
        offset: 0.0,
        origin: [0.0; 2],
        rotation: 0.0,
        mirror: false,
        values: std::collections::BTreeMap::new(),
    };
    let light = electric::light(snapshot, &component)?;
    let (corners, z) = loaded::standing(snapshot, &component)?;
    let mean = |k: usize| corners.iter().filter_map(|c| c.get(k)).sum::<f64>() / 4.0;
    Some(Sample {
        family_type,
        light,
        z,
        middle: [mean(0), mean(1)],
    })
}

/// The type of lamp for `place` when none is named.
fn usual_type(snapshot: &Snapshot, place: &Place) -> Option<ObjectId> {
    let own = place
        .lamps
        .iter()
        .find_map(|(id, _)| Component::of(&*spatial::get(snapshot, *id)?))
        .map(|c| c.family_type);
    own.or_else(|| {
        let mut found: Vec<(f64, FamilyType)> = loaded::family_types(snapshot)
            .into_iter()
            .filter_map(|t| Some((sample(snapshot, t.id)?.light.flux, t)))
            .collect();
        // The first of equal types, so that the same model gets the same lamps.
        found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.id.cmp(&b.1.id)));
        found.into_iter().next().map(|(_, t)| t.id)
    })
}

fn lay_out(ctx: &mut Context<'_>, p: &LayOutLight) -> Result<LightLaidOut> {
    let mut snapshot = ctx.snapshot().clone();
    let wanted: Vec<ObjectId> = if p.rooms.is_empty() {
        ctx.selection().to_vec()
    } else {
        p.rooms.iter().map(|r| r.0).collect()
    };
    let settings = Settings::of(&snapshot);
    let places: Vec<Place> = electric::places(&snapshot, &settings)
        .into_iter()
        .filter(|place| wanted.contains(&place.room))
        .collect();
    if places.is_empty() {
        return Err(Error::new(codes::NOTHING_SELECTED));
    }
    let named = p
        .lamp_type
        .as_deref()
        .map(|t| resolve_type(&snapshot, t).map(|t| t.id))
        .transpose()?;
    let height = p
        .height
        .as_ref()
        .map(|q| crate::length(ctx, q).map(|q| q.value()))
        .transpose()?;
    if height.is_some_and(|h| !(0.5..=50.0).contains(&h)) {
        return Err(invalid());
    }
    if named.is_none() && places.iter().any(|p| usual_type(&snapshot, p).is_none()) {
        // A project without a lamp gets the one of the library.
        let lamp = LoadLibrary {
            families: vec!["luminaire".to_owned()],
            ..LoadLibrary::default()
        };
        load_library(ctx, lamp)?;
        snapshot = ctx.txn()?.snapshot().clone();
    }
    let mut out = LightLaidOut::default();
    for place in &places {
        let lamps: Vec<_> = place.lamps.iter().map(|(_, l)| l.clone()).collect();
        if place.lit(&settings, &lamps).enough() {
            out.enough += 1;
            continue;
        }
        let lamp = named
            .or_else(|| usual_type(&snapshot, place))
            .and_then(|t| sample(&snapshot, t))
            .ok_or_else(|| Error::new(codes::NO_LAMP))?;
        let ceilings = ceiling::of_storey(&snapshot, place.storey);
        let top = |at: [f64; 2]| {
            height.map_or_else(
                || place.under(&ceilings, at) - (lamp.z.1 - lamp.z.0),
                |h| place.base + h,
            )
        };
        let middle = archbuilder_model::room::interior_point(&place.outer).ok_or_else(invalid)?;
        let Some((at, turn)) = place.rows(&settings, &lamp.light, top(middle)) else {
            out.too_dark += 1;
            continue;
        };
        let level = spatial::get(&snapshot, place.storey)
            .map_or(0.0, |s| spatial::storey_elevation(&snapshot, &s));
        let (sin, cos) = turn.sin_cos();
        let [mx, my] = lamp.middle;
        let mut made = Vec::new();
        for at in at {
            let c = Component {
                work_plane: None,
                id: place.storey,
                storey: Some(place.storey),
                name: String::new(),
                family_type: lamp.family_type,
                offset: top(at) - level - lamp.z.0,
                origin: [at[0] - (mx * cos - my * sin), at[1] - (mx * sin + my * cos)],
                rotation: turn,
                mirror: false,
                values: std::collections::BTreeMap::new(),
            };
            made.push(create(ctx, COMPONENT, Some(place.storey), c.record())?);
        }
        replace(ctx, place, &made)?;
        out.lamps.extend(made.into_iter().map(IdParam));
    }
    if !out.lamps.is_empty() {
        ensure_valid(ctx)?;
        let ids: Vec<ObjectId> = out.lamps.iter().map(|l| l.0).collect();
        loaded::check_components(ctx.txn()?.snapshot(), Some(&ids))?;
    }
    Ok(out)
}

/// Takes the old lamps of `place` away and puts the new ones on the circuit they were on.
fn replace(ctx: &mut Context<'_>, place: &Place, made: &[ObjectId]) -> Result<()> {
    let old: Vec<ObjectId> = place.lamps.iter().map(|(id, _)| *id).collect();
    if old.is_empty() {
        return Ok(());
    }
    let now = ctx.txn()?.snapshot().clone();
    let mut given = false;
    for o in spatial::objects(&now, CIRCUIT) {
        let Some(mut c) = Circuit::of(&o) else {
            continue;
        };
        let before = c.loads.len();
        c.loads.retain(|l| !old.contains(l));
        if c.loads.len() == before {
            continue;
        }
        if !given {
            c.loads.extend(made);
            given = true;
        }
        ctx.txn()?.modify(
            o.id,
            FieldPath::new("loads"),
            selection::members_value(&c.loads),
        )?;
    }
    for id in old {
        ctx.txn()?.delete(id)?;
    }
    Ok(())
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
    let name = Msg {
        message_id: "ab-cmd-electric-settings-label",
    };
    let text = Msg {
        message_id: "ab-cmd-electric-settings-description",
    };
    registry.register(CommandSpec::new(
        ELECTRIC_SETTINGS,
        name.message_id,
        text.message_id,
        |ctx: &mut Context<'_>, p: SetElectric| set(ctx, &p),
    ))?;
    let name = Msg {
        message_id: "ab-cmd-panel-balance-label",
    };
    let text = Msg {
        message_id: "ab-cmd-panel-balance-description",
    };
    registry.register(CommandSpec::new(
        PANEL_BALANCE,
        name.message_id,
        text.message_id,
        |ctx: &mut Context<'_>, p: BalancePanel| balance(ctx, &p),
    ))?;
    let name = Msg {
        message_id: "ab-cmd-light-layout-label",
    };
    let text = Msg {
        message_id: "ab-cmd-light-layout-description",
    };
    registry.register(CommandSpec::new(
        LIGHT_LAYOUT,
        name.message_id,
        text.message_id,
        |ctx: &mut Context<'_>, p: LayOutLight| lay_out(ctx, &p),
    ))?;
    let name = Msg {
        message_id: "ab-cmd-panel-report-label",
    };
    let text = Msg {
        message_id: "ab-cmd-panel-report-description",
    };
    registry.register(
        CommandSpec::new(
            PANEL_REPORT,
            name.message_id,
            text.message_id,
            |ctx: &mut Context<'_>, _: ReportParams| Ok(panel_report(ctx.snapshot())),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    let name = Msg {
        message_id: "ab-cmd-panel-protection-label",
    };
    let text = Msg {
        message_id: "ab-cmd-panel-protection-description",
    };
    registry.register(
        CommandSpec::new(
            PANEL_PROTECTION,
            name.message_id,
            text.message_id,
            |ctx: &mut Context<'_>, _: ReportParams| Ok(protection_report(ctx.snapshot())),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    let name = Msg {
        message_id: "ab-cmd-panel-protect-label",
    };
    let text = Msg {
        message_id: "ab-cmd-panel-protect-description",
    };
    registry.register(CommandSpec::new(
        PANEL_PROTECT,
        name.message_id,
        text.message_id,
        |ctx: &mut Context<'_>, p: ProtectPanels| protect(ctx, &p),
    ))?;
    let name = Msg {
        message_id: "ab-cmd-light-report-label",
    };
    let text = Msg {
        message_id: "ab-cmd-light-report-description",
    };
    registry.register(
        CommandSpec::new(
            LIGHT_REPORT,
            name.message_id,
            text.message_id,
            |ctx: &mut Context<'_>, _: ReportParams| Ok(light_report(ctx.snapshot())),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
