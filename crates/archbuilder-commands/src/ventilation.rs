//! Ventilation ([`archbuilder_model::ventilation`]): `archbuilder.ventilation.report` compares
//! the air each room needs with what its terminals bring and take, `archbuilder.ventilation.lay_out`
//! hangs the missing ones, and `archbuilder.ventilation.connect` lays the ducts from the air
//! handling unit to them, with risers to the other storeys.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::{Error, ObjectId, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{
    CommandSpec, Context, IdParam, Permission, QuantityParam, Registry, UndoBehavior,
};
use arc_doc::Snapshot;
use archbuilder_model::ceiling;
use archbuilder_model::connect::{self, Lead};
use archbuilder_model::expr::{Evaluated, Stored};
use archbuilder_model::family::loaded::Component;
use archbuilder_model::garage_air::{self, Kind, Rule};
use archbuilder_model::gas::DETECTOR_AT;
use archbuilder_model::network::{self, Network};
use archbuilder_model::run::{self, Class, Domain};
use archbuilder_model::spatial;
use archbuilder_model::ventilation::{self, HOURLY, Part, Placing, Rates};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::connect::{LeftOpen, join, system_of};
use crate::error::codes;
use crate::family_project::{LoadLibrary, load_library};
use crate::fire_water::{against, place};
use crate::run::{CreateRun, create_run};
use crate::structure::ensure_valid;

/// The identifier of the query of the rooms and their air.
pub const VENTILATION_REPORT: &str = "archbuilder.ventilation.report";
/// The identifier of the command that hangs the missing terminals.
pub const VENTILATION_LAY_OUT: &str = "archbuilder.ventilation.lay_out";
/// The identifier of the command that joins the terminals to the unit.
pub const VENTILATION_CONNECT: &str = "archbuilder.ventilation.connect";

/// The identifier of the query of the car parks and their air.
pub const GARAGE_REPORT: &str = "archbuilder.ventilation.garage_report";
/// The identifier of the command that places the fans and detectors car parks lack.
pub const GARAGE_LAY_OUT: &str = "archbuilder.ventilation.garage_lay_out";

/// The room a duct needs over a terminal that hangs without a ceiling, in meters.
const DUCT_ROOM: f64 = 0.35;
/// How far from the unit its risers stand, in meters.
const OUT: f64 = 0.6;
/// How far under the next storey a riser lets the ducts leave, in meters.
const RISER_ENDS: f64 = 0.3;

/// The air rooms get.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct AirParams {
    /// Cubic meters an hour for each person; 25 without it.
    pub person: Option<f64>,
    /// Cubic meters an hour for each square meter of a workroom; 2.5 without it. Homes take a fifth.
    pub area: Option<f64>,
    /// Cubic meters an hour taken from a kitchen; 72 without it.
    pub kitchen: Option<f64>,
    /// Cubic meters an hour taken from a bathroom; 54 without it. A toilet gives two thirds.
    pub wet: Option<f64>,
    /// The rooms; else every room.
    pub rooms: Option<Vec<IdParam>>,
}

impl AirParams {
    fn rates(&self) -> Result<Rates> {
        let d = Rates::default();
        let rates = Rates {
            person: self.person.unwrap_or(d.person),
            area: self.area.unwrap_or(d.area),
            kitchen: self.kitchen.unwrap_or(d.kitchen),
            wet: self.wet.unwrap_or(d.wet),
        };
        if rates.valid() {
            Ok(rates)
        } else {
            Err(Error::new(PARAMS_INVALID))
        }
    }

    fn only(&self) -> Vec<ObjectId> {
        self.rooms.iter().flatten().map(|i| i.0).collect()
    }
}

/// The air of a room, in cubic meters an hour.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RoomVentilation {
    /// The room.
    pub room: IdParam,
    /// Its number and name.
    pub name: String,
    /// `fresh`, `used` or `passage`.
    pub part: &'static str,
    /// The people in it.
    pub people: f64,
    /// The air to bring in.
    pub supply: f64,
    /// The air to take out.
    pub extract: f64,
    /// The air its terminals bring in.
    pub supplied: f64,
    /// The air its terminals take out.
    pub extracted: f64,
    /// How often an hour its air is changed.
    pub changes: f64,
    /// Its terminals.
    pub terminals: Vec<IdParam>,
    /// How many of them lack a duct.
    pub loose: usize,
}

/// What `archbuilder.ventilation.report` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct VentilationReport {
    /// The rooms.
    pub rooms: Vec<RoomVentilation>,
}

/// What `archbuilder.ventilation.lay_out` returns.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct TerminalsLaidOut {
    /// The new terminals.
    pub terminals: Vec<IdParam>,
    /// The air they bring in, in cubic meters an hour.
    pub supply: f64,
    /// The air they take out, in cubic meters an hour.
    pub extract: f64,
}

/// Parameters of `archbuilder.ventilation.connect`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ConnectTerminals {
    /// The air handling unit; else the first there is.
    pub unit: Option<IdParam>,
}

/// What `archbuilder.ventilation.connect` returns.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct TerminalsConnected {
    /// The new ducts.
    pub runs: Vec<IdParam>,
    /// Those of them that go through a column or another run.
    pub crossing: Vec<IdParam>,
    /// The connectors that were not joined.
    pub left: Vec<LeftOpen>,
}

fn report(snapshot: &Snapshot, p: &AirParams) -> Result<VentilationReport> {
    let only = p.only();
    let rooms = ventilation::report(snapshot, &p.rates()?)
        .into_iter()
        .filter(|r| only.is_empty() || only.contains(&r.room))
        .map(|r| RoomVentilation {
            room: IdParam(r.room),
            part: match r.part {
                Part::Fresh => "fresh",
                Part::Used => "used",
                Part::Passage => "passage",
            },
            people: r.people,
            supply: r.supply,
            extract: r.extract,
            supplied: r.supplied,
            extracted: r.extracted,
            changes: r.changes(),
            terminals: r.terminals.iter().copied().map(IdParam).collect(),
            loose: r.loose,
            name: r.name,
        })
        .collect();
    Ok(VentilationReport { rooms })
}

/// The families: the key of the valve and of the diffuser, for air that comes and air that goes,
/// with their width and height.
const fn family(p: &Placing) -> (&'static str, f64, f64) {
    match (p.valve, p.supply) {
        (true, true) => ("supply_valve", 0.16, 0.06),
        (true, false) => ("extract_valve", 0.16, 0.06),
        (false, true) => ("supply_diffuser", 0.6, 0.25),
        (false, false) => ("return_grille", 0.6, 0.25),
    }
}

fn lay_out(ctx: &mut Context<'_>, p: AirParams) -> Result<TerminalsLaidOut> {
    let snapshot = ctx.snapshot().clone();
    let places = ventilation::plan(&snapshot, &p.rates()?, &p.only());
    if places.is_empty() {
        return Err(Error::new(codes::VENTILATION_NOTHING));
    }
    let keys: BTreeSet<&str> = places.iter().map(|p| family(p).0).collect();
    let library = LoadLibrary {
        category: None,
        families: keys.into_iter().map(str::to_owned).collect(),
    };
    let types: BTreeMap<String, ObjectId> = load_library(ctx, library)?
        .families
        .into_iter()
        .filter_map(|f| Some((f.key, f.types.first()?.id.0)))
        .collect();
    let mut out = TerminalsLaidOut::default();
    for seat in &places {
        ctx.checkpoint()?;
        let (key, wide, high) = family(seat);
        let kind = types
            .get(key)
            .copied()
            .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let under = crate::low_voltage::underside(&snapshot, seat.storey, seat.at);
        let ceiling = ceiling::of_storey(&snapshot, seat.storey)
            .iter()
            .any(|c| c.boundary.contains(seat.at));
        // In a ceiling its face is level with it; without one the duct goes over it.
        let offset = match (ceiling, seat.valve) {
            (true, true) => under - high,
            (true, false) => under - 0.01,
            (false, _) => under - high - DUCT_ROOM,
        };
        let flow = Stored::Literal(Evaluated::Number(seat.flow / HOURLY));
        let id = place(
            ctx,
            seat.storey,
            kind,
            (seat.at, seat.turn, offset),
            [wide; 2],
            BTreeMap::from([("flow".to_owned(), flow)]),
        )?;
        out.terminals.push(IdParam(id));
        if seat.supply {
            out.supply += seat.flow;
        } else {
            out.extract += seat.flow;
        }
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(out.terminals.iter().map(|i| i.0).collect());
    Ok(out)
}

/// Whose figures the smoke of car parks is cleared by.
#[derive(Debug, Clone, Copy, Default, Deserialize, JsonSchema)]
pub enum SmokeRule {
    /// The Turkish rules of 2007: ten changes an hour above 2000 square meters.
    #[default]
    #[serde(rename = "2007")]
    Of2007,
    /// Those of 2026, in force from 2028: 300 liters a minute for each square meter above 1000
    /// square meters.
    #[serde(rename = "2026")]
    Of2026,
}

impl From<SmokeRule> for Rule {
    fn from(rule: SmokeRule) -> Self {
        match rule {
            SmokeRule::Of2007 => Self::Of2007,
            SmokeRule::Of2026 => Self::Of2026,
        }
    }
}

/// What the air of car parks goes by.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct GarageParams {
    /// How often an hour the air is changed every day; 6 when absent.
    pub changes: Option<f64>,
    /// Whose figures the smoke is cleared by; `2007` when absent.
    pub rule: SmokeRule,
}

impl GarageParams {
    fn changes(&self) -> Result<f64> {
        let changes = self.changes.unwrap_or(garage_air::CHANGES);
        let (low, high) = garage_air::CHANGES_RANGE;
        if (low..=high).contains(&changes) {
            Ok(changes)
        } else {
            Err(Error::new(PARAMS_INVALID))
        }
    }
}

/// The air of a car park, in cubic meters an hour.
#[derive(Debug, Serialize, JsonSchema)]
pub struct GarageAir {
    /// The room.
    pub room: IdParam,
    /// Its name.
    pub name: String,
    /// Its floor in square meters.
    pub area: f64,
    /// The air for every day.
    pub daily: f64,
    /// The air to clear smoke, where the rules ask for it.
    pub smoke: Option<f64>,
    /// What its fans take out.
    pub extracted: f64,
    /// What its fans bring in.
    pub supplied: f64,
    /// Its jet fans.
    pub jets: usize,
    /// Its detectors of carbon monoxide.
    pub detectors: usize,
}

/// What `archbuilder.ventilation.garage_report` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct GarageReport {
    /// The car parks.
    pub garages: Vec<GarageAir>,
}

/// What `archbuilder.ventilation.garage_lay_out` returns.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct GarageLaidOut {
    /// The new fans that take air out or bring it in.
    pub fans: Vec<IdParam>,
    /// The new jet fans.
    pub jets: Vec<IdParam>,
    /// The new detectors.
    pub detectors: Vec<IdParam>,
}

fn garage_report(snapshot: &Snapshot, p: &GarageParams) -> Result<GarageReport> {
    let garages = garage_air::asked(garage_air::garages(snapshot), p.changes()?, p.rule.into());
    Ok(GarageReport {
        garages: garages
            .into_iter()
            .map(|g| GarageAir {
                room: IdParam(g.room),
                name: g.name,
                area: g.area,
                daily: g.daily,
                smoke: g.smoke,
                extracted: g.extracted,
                supplied: g.supplied,
                jets: g.jets,
                detectors: g.detectors,
            })
            .collect(),
    })
}

fn garage_lay_out(ctx: &mut Context<'_>, p: GarageParams) -> Result<GarageLaidOut> {
    let snapshot = ctx.snapshot().clone();
    let places = garage_air::plan(&snapshot, p.changes()?, p.rule.into());
    if places.is_empty() {
        return Err(Error::new(codes::VENTILATION_NOTHING));
    }
    let key = |kind: Kind| match kind {
        Kind::Extract(_) => "garage_extract",
        Kind::Supply(_) => "garage_supply",
        Kind::Jet => "jet_fan",
        Kind::Detector => "co_detector",
    };
    let keys: BTreeSet<&str> = places.iter().map(|p| key(p.kind)).collect();
    let library = LoadLibrary {
        category: None,
        families: keys.into_iter().map(str::to_owned).collect(),
    };
    let types: BTreeMap<String, ObjectId> = load_library(ctx, library)?
        .families
        .into_iter()
        .filter_map(|f| Some((f.key, f.types.first()?.id.0)))
        .collect();
    let mut out = GarageLaidOut::default();
    for seat in &places {
        ctx.checkpoint()?;
        let kind = types.get(key(seat.kind)).copied();
        let kind = kind.ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let under = crate::low_voltage::underside(&snapshot, seat.storey, seat.at);
        let (size, offset, flow) = match seat.kind {
            Kind::Extract(flow) | Kind::Supply(flow) => {
                ([1.0, 0.6], (under - 1.1).max(0.1), Some(flow))
            }
            Kind::Jet => ([2.4, 0.4], under - 0.42, None),
            Kind::Detector => ([0.1, 0.05], DETECTOR_AT - 0.05, None),
        };
        let (at, turn) = if seat.kind == Kind::Jet {
            (seat.at, seat.way[1].atan2(seat.way[0]))
        } else {
            against(seat.at, seat.way, size[1])
        };
        let values = flow.map(|f| {
            let flow = Stored::Literal(Evaluated::Number(f / HOURLY));
            ("flow".to_owned(), flow)
        });
        let id = place(
            ctx,
            seat.storey,
            kind,
            (at, turn, offset),
            size,
            values.into_iter().collect(),
        )?;
        match seat.kind {
            Kind::Extract(_) | Kind::Supply(_) => &mut out.fans,
            Kind::Jet => &mut out.jets,
            Kind::Detector => &mut out.detectors,
        }
        .push(IdParam(id));
    }
    ensure_valid(ctx)?;
    let all = out.fans.iter().chain(&out.jets).chain(&out.detectors);
    ctx.set_selection_after(all.map(|i| i.0).collect());
    Ok(out)
}

/// The devices that give supply air and take the used air back.
fn units(snapshot: &Snapshot) -> Vec<ObjectId> {
    network::equipment(snapshot)
        .into_iter()
        .filter(|(_, connectors, _)| {
            let has = |class: &str, flow: &str| {
                connectors
                    .iter()
                    .any(|c| c.domain == "duct" && c.class == class && c.flow == flow)
            };
            has("supply", "out") && has("return", "in")
        })
        .map(|(id, ..)| id)
        .collect()
}

fn level_of(snapshot: &Snapshot, storey: ObjectId) -> f64 {
    spatial::get(snapshot, storey).map_or(0.0, |s| spatial::storey_elevation(snapshot, &s))
}

fn connect(ctx: &mut Context<'_>, p: ConnectTerminals) -> Result<TerminalsConnected> {
    let mut by_storey: BTreeMap<ObjectId, Vec<ObjectId>> = BTreeMap::new();
    for id in ventilation::loose(ctx.snapshot()) {
        if let Some(storey) = spatial::get(ctx.snapshot(), id).and_then(|o| o.header.owner) {
            by_storey.entry(storey).or_default().push(id);
        }
    }
    if by_storey.is_empty() {
        return Err(Error::new(codes::VENTILATION_NOTHING));
    }
    let there = units(ctx.snapshot());
    let unit = match p.unit {
        Some(id) => there.contains(&id.0).then_some(id.0),
        None => there.first().copied(),
    }
    .ok_or_else(|| Error::new(codes::VENTILATION_NO_UNIT))?;
    let mut out = TerminalsConnected {
        runs: risers(ctx, unit, &by_storey)?,
        ..TerminalsConnected::default()
    };
    let from = spatial::get(ctx.snapshot(), unit)
        .and_then(|o| Component::of(&o))
        .map(|c| c.origin);
    for devices in by_storey.into_values() {
        let done = join(ctx, &devices, None, from)?;
        out.runs.extend(done.runs);
        out.crossing.extend(done.crossing);
        out.left.extend(done.left);
    }
    if out.runs.is_empty() {
        return Err(Error::new(codes::CONNECT_NO_GOAL));
    }
    let systems: BTreeSet<ObjectId> = out
        .runs
        .iter()
        .filter_map(|r| run::derived(ctx.snapshot(), &*spatial::get(ctx.snapshot(), r.0)?))
        .filter_map(|d| d.run.system)
        .collect();
    for system in systems {
        crate::sizing::size_system(ctx, system)?;
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(out.runs.iter().map(|i| i.0).collect());
    Ok(out)
}

/// Lays an upright duct on either side of `unit` past every storey with terminals; none when they
/// are all on its own.
fn risers(
    ctx: &mut Context<'_>,
    unit: ObjectId,
    storeys: &BTreeMap<ObjectId, Vec<ObjectId>>,
) -> Result<Vec<IdParam>> {
    let snapshot = ctx.snapshot().clone();
    let Some(home) = spatial::get(&snapshot, unit).and_then(|o| o.header.owner) else {
        return Ok(Vec::new());
    };
    if storeys.keys().all(|s| *s == home) {
        return Ok(Vec::new());
    }
    let base = level_of(&snapshot, home);
    // The heights the terminals of each storey have their ducts at.
    let heights: Vec<f64> = connect::free(&snapshot, &Network::of(&snapshot), &[])
        .into_iter()
        .filter(|l| storeys.values().any(|ids| ids.contains(&l.device)))
        .map(|l| l.point[2] - base)
        .collect();
    let leads: Vec<Lead> = connect::free(&snapshot, &Network::of(&snapshot), &[unit])
        .into_iter()
        .filter(|l| l.domain == Domain::Duct)
        .filter(|l| matches!(l.class, Class::Supply | Class::Return))
        .collect();
    let mut out = Vec::new();
    for lead in &leads {
        let z = lead.point[2] - base;
        let (low, high) = heights
            .iter()
            .fold((z, z), |(l, h), v| (l.min(*v), h.max(*v)));
        let system = system_of(ctx, lead.class)?;
        let [x, y, _] = lead.point;
        let (px, py) = (x + lead.direction[0] * OUT, y + lead.direction[1] * OUT);
        for points in [
            vec![
                vec![px, py, low - RISER_ENDS],
                // Two ducts cross at different heights.
                vec![px, py, high + 2.0 * RISER_ENDS],
            ],
            vec![vec![x, y, z], vec![px, py, z]],
        ] {
            let made = create_run(
                ctx,
                CreateRun {
                    storey: Some(IdParam(home)),
                    points,
                    shape: Some("round".to_owned()),
                    diameter: Some(QuantityParam::Si(lead.size)),
                    system: Some(system.to_string()),
                    ..CreateRun::default()
                },
                Domain::Duct,
            )?;
            out.push(made.run);
        }
    }
    Ok(out)
}

struct Msg {
    message_id: &'static str,
}

fn register_garages(registry: &mut Registry) -> Result<()> {
    let label = Msg {
        message_id: "ab-cmd-garage-report-label",
    };
    let description = Msg {
        message_id: "ab-cmd-garage-report-description",
    };
    registry.register(
        CommandSpec::new(
            GARAGE_REPORT,
            label.message_id,
            description.message_id,
            |ctx: &mut Context<'_>, p: GarageParams| garage_report(ctx.snapshot(), &p),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    let label = Msg {
        message_id: "ab-cmd-garage-lay-out-label",
    };
    let description = Msg {
        message_id: "ab-cmd-garage-lay-out-description",
    };
    registry.register(CommandSpec::new(
        GARAGE_LAY_OUT,
        label.message_id,
        description.message_id,
        garage_lay_out,
    ))
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    register_garages(registry)?;
    let label = Msg {
        message_id: "ab-cmd-ventilation-report-label",
    };
    let description = Msg {
        message_id: "ab-cmd-ventilation-report-description",
    };
    registry.register(
        CommandSpec::new(
            VENTILATION_REPORT,
            label.message_id,
            description.message_id,
            |ctx: &mut Context<'_>, p: AirParams| report(ctx.snapshot(), &p),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    let label = Msg {
        message_id: "ab-cmd-ventilation-lay-out-label",
    };
    let description = Msg {
        message_id: "ab-cmd-ventilation-lay-out-description",
    };
    registry.register(CommandSpec::new(
        VENTILATION_LAY_OUT,
        label.message_id,
        description.message_id,
        lay_out,
    ))?;
    let label = Msg {
        message_id: "ab-cmd-ventilation-connect-label",
    };
    let description = Msg {
        message_id: "ab-cmd-ventilation-connect-description",
    };
    registry.register(CommandSpec::new(
        VENTILATION_CONNECT,
        label.message_id,
        description.message_id,
        connect,
    ))
}
