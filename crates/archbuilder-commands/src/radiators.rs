//! Radiators ([`archbuilder_model::radiators`]): `archbuilder.radiator.report` compares the heat
//! each room loses with what its radiators give, `archbuilder.radiator.lay_out` places the
//! missing ones under the windows or on the walls, and `archbuilder.radiator.connect` lays the
//! flow and the return from the boiler to them, with risers to the other storeys.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::{Error, ObjectId, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{
    CommandSpec, Context, IdParam, Permission, QuantityParam, Registry, UndoBehavior,
};
use arc_doc::Snapshot;
use archbuilder_model::connect::{self, Lead};
use archbuilder_model::expr::{Evaluated, Stored};
use archbuilder_model::family::loaded::Component;
use archbuilder_model::network::{self, Network};
use archbuilder_model::radiators::{self, OVER_FLOOR, Placing, Water};
use archbuilder_model::room;
use archbuilder_model::run::{self, Class, Domain};
use archbuilder_model::spatial;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::connect::{LeftOpen, join, system_of};
use crate::error::codes;
use crate::family_project::{LoadLibrary, load_library};
use crate::fire_water::{against, place};
use crate::run::{CreateRun, create_run};
use crate::structure::ensure_valid;

/// The identifier of the query of the rooms and their radiators.
pub const RADIATOR_REPORT: &str = "archbuilder.radiator.report";
/// The identifier of the command that places the missing radiators.
pub const RADIATOR_LAY_OUT: &str = "archbuilder.radiator.lay_out";
/// The identifier of the command that joins the radiators to the boiler.
pub const RADIATOR_CONNECT: &str = "archbuilder.radiator.connect";

/// The diameter of a riser, in meters.
const RISER: f64 = 0.028;
/// How far a riser goes on over the highest floor, in meters.
const BEYOND: f64 = 0.35;
/// How far beside a connector of the boiler its riser stands, in meters.
const NEAR: f64 = 0.28;

/// What radiators are sized for.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct WaterParams {
    /// The temperature of the water that comes, 35 to 90 °C; 60 without it.
    pub flow: Option<f64>,
    /// How much colder it goes back, 3 to 30 K; 15 without it.
    pub drop: Option<f64>,
    /// The temperature outside in winter, -45 to 15 °C; -3 without it.
    pub winter: Option<f64>,
    /// The rooms; else every room.
    pub rooms: Option<Vec<IdParam>>,
}

impl WaterParams {
    fn water(&self) -> Result<Water> {
        let d = Water::default();
        let water = Water {
            flow: self.flow.unwrap_or(d.flow),
            drop: self.drop.unwrap_or(d.drop),
            winter: self.winter.unwrap_or(d.winter),
        };
        if water.valid() {
            Ok(water)
        } else {
            Err(Error::new(PARAMS_INVALID))
        }
    }

    fn only(&self) -> Vec<ObjectId> {
        self.rooms.iter().flatten().map(|i| i.0).collect()
    }
}

/// The heating of a room.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RoomRadiators {
    /// The room.
    pub room: IdParam,
    /// Its number and name.
    pub name: String,
    /// The heat it loses, in watts.
    pub need: f64,
    /// The heat its radiators give, in watts.
    pub have: f64,
    /// The heat that is missing, in watts; 0 in a room heated by its floor or usually left cold.
    pub lacks: f64,
    /// Its radiators.
    pub radiators: Vec<IdParam>,
    /// How many of them lack a pipe.
    pub loose: usize,
    /// Whether pipes in its floor heat it.
    pub floor: bool,
}

/// What `archbuilder.radiator.report` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RadiatorReport {
    /// The rooms.
    pub rooms: Vec<RoomRadiators>,
}

/// What `archbuilder.radiator.lay_out` returns.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct RadiatorsLaidOut {
    /// The new radiators.
    pub radiators: Vec<IdParam>,
    /// The heat they give together, in watts.
    pub watts: f64,
    /// The rooms without a place for one.
    pub left: Vec<IdParam>,
}

/// Parameters of `archbuilder.radiator.connect`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ConnectRadiators {
    /// The boiler or another source of heating water; else the first there is.
    pub boiler: Option<IdParam>,
}

/// What `archbuilder.radiator.connect` returns.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct RadiatorsConnected {
    /// The new pipes.
    pub runs: Vec<IdParam>,
    /// Those of them that go through a column or another run.
    pub crossing: Vec<IdParam>,
    /// The connectors that were not joined.
    pub left: Vec<LeftOpen>,
}

fn report(snapshot: &Snapshot, p: &WaterParams) -> Result<RadiatorReport> {
    let only = p.only();
    let rooms = radiators::report(snapshot, &p.water()?)
        .into_iter()
        .filter(|r| only.is_empty() || only.contains(&r.room))
        .map(|r| RoomRadiators {
            room: IdParam(r.room),
            lacks: r.lacks(),
            need: r.need,
            have: r.have,
            radiators: r.radiators.iter().copied().map(IdParam).collect(),
            loose: r.loose,
            floor: r.floor,
            name: r.name,
        })
        .collect();
    Ok(RadiatorReport { rooms })
}

fn lay_out(ctx: &mut Context<'_>, p: WaterParams) -> Result<RadiatorsLaidOut> {
    let water = p.water()?;
    let (places, left) = radiators::plan(ctx.snapshot(), &water, &p.only());
    if places.is_empty() {
        let code = if left.is_empty() {
            codes::RADIATOR_NOTHING
        } else {
            codes::RADIATOR_NO_SPACE
        };
        return Err(Error::new(code));
    }
    let library = LoadLibrary {
        category: None,
        families: vec!["panel_radiator".to_owned()],
    };
    let kind = load_library(ctx, library)?
        .families
        .iter()
        .find_map(|f| f.types.first().map(|t| t.id.0))
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let mut out = RadiatorsLaidOut {
        left: left.into_iter().map(IdParam).collect(),
        ..RadiatorsLaidOut::default()
    };
    for place in places {
        out.watts += place.watts;
        out.radiators.push(IdParam(put(ctx, &place, kind, &water)?));
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(out.radiators.iter().map(|i| i.0).collect());
    Ok(out)
}

fn put(ctx: &mut Context<'_>, p: &Placing, kind: ObjectId, water: &Water) -> Result<ObjectId> {
    let level = spatial::get(ctx.snapshot(), p.storey)
        .map_or(0.0, |s| spatial::storey_elevation(ctx.snapshot(), &s));
    let [w, d, h] = p.size;
    let (at, turn) = against(p.at, p.inward, d);
    let values = [
        ("Width", w),
        ("Depth", d),
        ("Height", h),
        ("water_flow", water.liters(p.watts)),
    ]
    .map(|(k, v)| (k.to_owned(), Stored::Literal(Evaluated::Number(v))));
    let to = (at, turn, p.base - level + OVER_FLOOR);
    place(ctx, p.storey, kind, to, [w, d], values.into())
}

/// The devices that give heating water and take it back, with their free connectors.
fn sources(snapshot: &Snapshot) -> Vec<ObjectId> {
    network::equipment(snapshot)
        .into_iter()
        .filter(|(_, connectors, _)| {
            let has = |class: &str, flow: &str| {
                connectors
                    .iter()
                    .any(|c| c.class == class && c.flow == flow)
            };
            has("heating_supply", "out") && has("heating_return", "in")
        })
        .map(|(id, ..)| id)
        .collect()
}

fn storey_of(snapshot: &Snapshot, id: ObjectId) -> Option<ObjectId> {
    spatial::get(snapshot, id)?.header.owner
}

fn connect(ctx: &mut Context<'_>, p: ConnectRadiators) -> Result<RadiatorsConnected> {
    let loose: Vec<ObjectId> = radiators::all(ctx.snapshot())
        .into_iter()
        .filter(|r| !r.joined)
        .map(|r| r.id)
        .collect();
    if loose.is_empty() {
        return Err(Error::new(codes::RADIATOR_NOTHING));
    }
    let there = sources(ctx.snapshot());
    let boiler = match p.boiler {
        Some(id) => there.contains(&id.0).then_some(id.0),
        None => there.first().copied(),
    }
    .ok_or_else(|| Error::new(codes::RADIATOR_NO_BOILER))?;
    let mut by_storey: BTreeMap<ObjectId, Vec<ObjectId>> = BTreeMap::new();
    for id in loose {
        if let Some(storey) = storey_of(ctx.snapshot(), id) {
            by_storey.entry(storey).or_default().push(id);
        }
    }
    let mut out = RadiatorsConnected {
        runs: risers(ctx, boiler, by_storey.keys())?,
        ..RadiatorsConnected::default()
    };
    let from = spatial::get(ctx.snapshot(), boiler)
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

/// Lays an upright pipe for the flow and one for the return beside `boiler`, from the lowest of
/// `storeys` to the highest, each joined to the boiler. A connector that has a pipe is left as it
/// is.
fn risers<'a>(
    ctx: &mut Context<'_>,
    boiler: ObjectId,
    storeys: impl Iterator<Item = &'a ObjectId>,
) -> Result<Vec<IdParam>> {
    let snapshot = ctx.snapshot().clone();
    let net = Network::of(&snapshot);
    let level = |id: ObjectId| {
        spatial::get(&snapshot, id).map_or(0.0, |s| spatial::storey_elevation(&snapshot, &s))
    };
    let (Some(home), Some(o)) = (
        storey_of(&snapshot, boiler),
        spatial::get(&snapshot, boiler),
    ) else {
        return Ok(Vec::new());
    };
    let turn = Component::of(&o).map_or(0.0, |c| c.rotation);
    let along = [turn.cos(), turn.sin()];
    let base = level(home);
    let (low, high) = storeys
        .map(|s| level(*s) - base)
        .fold((0.0_f64, 0.0_f64), |(l, h), v| (l.min(v), h.max(v)));
    let leads: Vec<Lead> = connect::free(&snapshot, &net, &[boiler])
        .into_iter()
        .filter(|l| matches!(l.class, Class::HeatingSupply | Class::HeatingReturn))
        .collect();
    let rooms = room::of_storey(&snapshot, home);
    let mut out = Vec::new();
    for (lead, by) in leads.iter().zip(sides(&leads, along, &rooms)) {
        let system = system_of(ctx, lead.class)?;
        let [x, y, z] = [lead.point[0], lead.point[1], lead.point[2] - base];
        let [px, py] = [x + along[0] * by, y + along[1] * by];
        // The pipe that goes farther to the side passes over the other.
        let far = if by.abs() > NEAR { 0.24 } else { 0.16 };
        let over = z + far * lead.direction[2].signum();
        let top = if high > 0.0 {
            over.max(high + BEYOND)
        } else {
            over
        };
        for (points, diameter) in [
            (vec![vec![px, py, low], vec![px, py, top]], RISER),
            (
                vec![vec![x, y, z], vec![x, y, over], vec![px, py, over]],
                lead.size,
            ),
        ] {
            let made = create_run(
                ctx,
                CreateRun {
                    storey: Some(IdParam(home)),
                    points,
                    shape: Some("round".to_owned()),
                    diameter: Some(QuantityParam::Si(diameter)),
                    system: Some(system.to_string()),
                    ..CreateRun::default()
                },
                Domain::Pipe,
            )?;
            out.push(made.run);
        }
    }
    Ok(out)
}

/// How far along the front of the boiler the upright pipe of each of `leads` stands: one on
/// either side, or both on one where a wall is too near.
fn sides(leads: &[Lead], along: [f64; 2], rooms: &[room::Entry]) -> Vec<f64> {
    let first = leads.first().map_or([0.0; 2], |l| [l.point[0], l.point[1]]);
    let at = |l: &Lead| (l.point[0] - first[0]) * along[0] + (l.point[1] - first[1]) * along[1];
    let mut order: Vec<usize> = (0..leads.len()).collect();
    order.sort_by(|a, b| at(&leads[*a]).total_cmp(&at(&leads[*b])));
    let boundaries: Vec<_> = rooms.iter().map(|r| r.footprint.boundary()).collect();
    let home = boundaries.iter().find(|b| b.contains(first));
    let free = |l: &Lead, by: f64| {
        let to = by + 0.04 * by.signum();
        let p = [l.point[0] + along[0] * to, l.point[1] + along[1] * to];
        home.is_none_or(|b| b.contains(p))
    };
    let [left, right] = order[..] else {
        return leads.iter().map(|_| NEAR).collect();
    };
    // Between the two connectors.
    let gap = at(&leads[right]) - at(&leads[left]);
    let tries = [
        (-NEAR, NEAR),
        (-NEAR, -(NEAR + gap + 0.12)),
        (NEAR + gap + 0.12, NEAR),
    ];
    let (l, r) = tries
        .into_iter()
        .find(|(l, r)| free(&leads[left], *l) && free(&leads[right], *r))
        .unwrap_or(tries[0]);
    (0..leads.len())
        .map(|i| if i == left { l } else { r })
        .collect()
}

struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Msg {
        message_id: "ab-cmd-radiator-report-label",
    };
    let description = Msg {
        message_id: "ab-cmd-radiator-report-description",
    };
    registry.register(
        CommandSpec::new(
            RADIATOR_REPORT,
            label.message_id,
            description.message_id,
            |ctx: &mut Context<'_>, p: WaterParams| report(ctx.snapshot(), &p),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    let label = Msg {
        message_id: "ab-cmd-radiator-lay-out-label",
    };
    let description = Msg {
        message_id: "ab-cmd-radiator-lay-out-description",
    };
    registry.register(CommandSpec::new(
        RADIATOR_LAY_OUT,
        label.message_id,
        description.message_id,
        lay_out,
    ))?;
    let label = Msg {
        message_id: "ab-cmd-radiator-connect-label",
    };
    let description = Msg {
        message_id: "ab-cmd-radiator-connect-description",
    };
    registry.register(CommandSpec::new(
        RADIATOR_CONNECT,
        label.message_id,
        description.message_id,
        connect,
    ))
}
