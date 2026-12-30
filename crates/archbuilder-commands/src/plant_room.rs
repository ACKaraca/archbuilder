//! The plant room ([`archbuilder_model::plant_room`]): `archbuilder.plant.report` sizes the store
//! of water, the booster set and the central heating of the building, and
//! `archbuilder.plant.place` sets their machines out in a room
//! with the pipes between them.

use std::collections::BTreeMap;

use arc_base::{Error, ObjectId, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{
    CommandSpec, Context, IdParam, Permission, QuantityParam, Registry, UndoBehavior,
};
use arc_doc::{FieldPath, Snapshot};
use archbuilder_model::connect::{Lead, Router};
use archbuilder_model::expr::{Evaluated, Stored};
use archbuilder_model::family::loaded::{self, Component};
use archbuilder_model::network::{self, Network};
use archbuilder_model::outlet;
use archbuilder_model::plant_room::{self, Basis, Heating, Machine, Plant, Wanted, Water};
use archbuilder_model::room::Entry;
use archbuilder_model::run::{Class, Derived, Domain, Run, distance, nearest_on_segment};
use archbuilder_model::spatial;
use archbuilder_model::types::run::INSULATION as RUN_INSULATION;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::connect::{Joint, gather};
use crate::error::codes;
use crate::family_project::{LoadLibrary, load_library};
use crate::fire_water::{against, place as put};
use crate::gas::flue_system;
use crate::run::{CreateRun, create_run};
use crate::run_accessory;
use crate::structure::ensure_valid;

/// The identifier of the query that sizes the plant.
pub const PLANT_REPORT: &str = "archbuilder.plant.report";
/// The identifier of the command that places the machines.
pub const PLANT_PLACE: &str = "archbuilder.plant.place";

/// The height of a boiler on the wall, in meters.
const ON_WALL: f64 = 0.8;

/// Parameters of both commands.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PlantParams {
    /// The room of the machines; the room named for it (boiler room, pump room, …) when absent,
    /// else a store on the lowest storey.
    pub room: Option<IdParam>,
    /// The people; those the rooms tell when absent.
    pub people: Option<f64>,
    /// The water a person uses in a day, in liters; 150 when absent.
    pub liters: Option<f64>,
    /// The part of it that is hot, in liters; 50 when absent.
    pub hot: Option<f64>,
    /// The days the store lasts; 1 when absent.
    pub days: Option<f64>,
    /// The pressure at the highest tap, in meters of water; 15 when absent.
    pub pressure: Option<f64>,
    /// The temperature outside in winter, in °C; -3 when absent.
    pub winter: Option<f64>,
    /// Whether there is a store of water with a booster set; there is when absent.
    pub water: Option<bool>,
    /// Whether there is a central heating with hot water; there is when absent.
    pub heating: Option<bool>,
    /// Whether the machines are joined with pipes; they are when absent.
    pub pipes: Option<bool>,
    /// Whether the pipes get their valves, strainers and pumps and their insulation; they do when
    /// absent.
    pub fittings: Option<bool>,
    /// Whether the boilers get a chimney up a shaft of the storey or on an outer wall, to a meter
    /// over the roof; they do when absent.
    pub chimney: Option<bool>,
}

/// The water of the building.
#[derive(Debug, Serialize, JsonSchema)]
pub struct WaterReport {
    /// The use of a day, in m³.
    pub daily: f64,
    /// The store, in m³.
    pub store: f64,
    /// The flow of the booster set, in m³/h.
    pub flow: f64,
    /// Its pressure when it starts, in meters of water.
    pub starts: f64,
    /// Its pressure when it stops, in meters of water.
    pub stops: f64,
    /// Its pumps, without the one that stands by.
    pub pumps: u32,
    /// The power of its motors, in kW.
    pub power: f64,
    /// Its vessel, in liters.
    pub vessel: f64,
}

impl From<Water> for WaterReport {
    fn from(w: Water) -> Self {
        Self {
            daily: w.daily,
            store: w.store,
            flow: w.flow,
            starts: w.head[0],
            stops: w.head[1],
            pumps: w.pumps,
            power: w.power,
            vessel: w.vessel,
        }
    }
}

/// The central heating of the building.
#[derive(Debug, Serialize, JsonSchema)]
pub struct HeatingReport {
    /// The heat the rooms lose, in kW.
    pub rooms: f64,
    /// The heat for the hot water, in kW.
    pub hot_water: f64,
    /// The boilers.
    pub boilers: u32,
    /// The gas each of them burns, in m³/h.
    pub gas: f64,
    /// The hot water store, in liters.
    pub store: f64,
    /// The expansion vessel, in liters.
    pub vessel: f64,
    /// Its first pressure, in bar.
    pub first_pressure: f64,
    /// The pressure the safety valve opens at, in bar.
    pub safety_valve: f64,
    /// The free area of the lower ventilation opening of the room, in cm².
    pub air_below: f64,
    /// The free area of the upper one, in cm².
    pub air_above: f64,
}

impl From<Heating> for HeatingReport {
    fn from(h: Heating) -> Self {
        Self {
            rooms: h.rooms,
            hot_water: h.water,
            boilers: h.boilers,
            gas: h.gas(),
            store: h.store,
            vessel: h.vessel,
            first_pressure: h.bar[0],
            safety_valve: h.bar[1],
            air_below: h.air[0],
            air_above: h.air[1],
        }
    }
}

/// The chimney of the boilers.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ChimneyReport {
    /// The inner diameter, in meters.
    pub diameter: f64,
    /// How high it rises from the pipe under the ceiling, in meters.
    pub height: f64,
    /// Whether it stands in a shaft; else outside on a wall.
    pub shaft: bool,
    /// Its ducts.
    pub runs: Vec<IdParam>,
}

/// So many of one thing.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Part {
    /// The library family.
    pub family: &'static str,
    /// How many.
    pub count: usize,
}

/// What the commands return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PlantReport {
    /// The people counted.
    pub people: f64,
    /// The dwellings counted by their kitchens.
    pub dwellings: usize,
    /// How high the highest tap lies over the plant, in meters.
    pub height: f64,
    /// The room of the machines.
    pub room: Option<IdParam>,
    /// The water.
    pub water: Option<WaterReport>,
    /// The heating.
    pub heating: Option<HeatingReport>,
    /// The machines placed.
    pub placed: Vec<IdParam>,
    /// The pipes between the machines.
    pub pipes: Vec<IdParam>,
    /// The library families of the machines the room has no place for.
    pub left_out: Vec<&'static str>,
    /// The valves, strainers and pumps in the pipes.
    pub fittings: Vec<Part>,
    /// Those the pipes have no straight level piece for.
    pub fittings_left_out: Vec<Part>,
    /// The chimney; absent when no shaft and no outer wall over the ground was found.
    pub chimney: Option<ChimneyReport>,
}

type Found = (PlantReport, Option<(ObjectId, Entry)>, Plant);

fn size(snapshot: &Snapshot, p: &PlantParams) -> Result<Found> {
    let d = Wanted::default();
    let wanted = Wanted {
        people: p.people,
        liters: p.liters.unwrap_or(d.liters),
        hot: p.hot.unwrap_or(d.hot),
        days: p.days.unwrap_or(d.days),
        pressure: p.pressure.unwrap_or(d.pressure),
        winter: p.winter.unwrap_or(d.winter),
        water: p.water.unwrap_or(d.water),
        heating: p.heating.unwrap_or(d.heating),
    };
    if !wanted.valid() {
        return Err(Error::new(PARAMS_INVALID));
    }
    let mut basis = Basis::of(snapshot);
    let room = match &p.room {
        None => (!basis.rooms.is_empty()).then(|| basis.rooms.remove(0)),
        Some(id) => {
            let storeys = spatial::objects(snapshot, archbuilder_model::types::STOREY);
            let found = storeys.iter().find_map(|s| {
                let mut rooms = archbuilder_model::room::of_storey(snapshot, s.id).into_iter();
                rooms.find(|r| r.id == id.0).map(|r| (s.id, r))
            });
            Some(found.ok_or_else(|| Error::new(codes::PLANT_NO_ROOM))?)
        }
    };
    let plant = basis.plant(room.as_ref().map(|r| &r.1), &wanted);
    let report = PlantReport {
        people: plant.people,
        dwellings: plant.dwellings,
        height: plant.height,
        room: room.as_ref().map(|r| IdParam(r.1.id)),
        water: plant.water.map(Into::into),
        heating: plant.heating.map(Into::into),
        placed: Vec::new(),
        pipes: Vec::new(),
        left_out: Vec::new(),
        fittings: Vec::new(),
        fittings_left_out: Vec::new(),
        chimney: None,
    };
    Ok((report, room, plant))
}

/// A machine that was placed.
struct Standing {
    id: ObjectId,
    family: &'static str,
    middle: [f64; 2],
    turn: f64,
    size: [f64; 3],
    /// Its foot over the storey.
    foot: f64,
}

/// How far inside its sides a machine is kept clear of: a pipe may touch them.
const INSIDE: f64 = 0.05;

impl Standing {
    /// What pipes keep clear of in plan.
    fn outline(&self) -> Vec<[f64; 2]> {
        let (s, c) = self.turn.sin_cos();
        let (w, d) = (self.size[0] / 2.0 - INSIDE, self.size[1] / 2.0 - INSIDE);
        [[-w, -d], [w, -d], [w, d], [-w, d]]
            .map(|[x, y]| {
                [
                    self.middle[0] + c * x - s * y,
                    self.middle[1] + s * x + c * y,
                ]
            })
            .to_vec()
    }
}

/// Lays the pipes between the machines: the tanks to the pumps, the pumps to the boilers and the
/// hot water store, and the boilers, the store and the expansion vessel to each other.
fn plumb(ctx: &mut Context<'_>, storey: ObjectId, machines: &[Standing]) -> Result<Vec<IdParam>> {
    let snapshot = ctx.snapshot().clone();
    let level =
        spatial::get(&snapshot, storey).map_or(0.0, |s| spatial::storey_elevation(&snapshot, &s));
    let equipment = network::equipment(&snapshot);
    // The connectors of the machines of `family` with a class and a direction of flow.
    let of = |family: &str, class: Class, flow: &str| -> Vec<Joint> {
        let ids = machines.iter().filter(|m| m.family == family).map(|m| m.id);
        ids.filter_map(|id| equipment.iter().find(|e| e.0 == id))
            .flat_map(|(id, connectors, _)| {
                connectors.iter().enumerate().filter_map(move |(i, c)| {
                    (c.class == class.name() && c.flow == flow).then_some((*id, i))
                })
            })
            .collect()
    };
    let mut groups: Vec<(Vec<Joint>, Joint)> = Vec::new();
    let mut group = |mut leads: Vec<Joint>, goals: Vec<Joint>| {
        // Without a goal of its own the first one is what the others are joined to.
        let goal = goals
            .first()
            .copied()
            .or_else(|| (leads.len() > 1).then(|| leads.remove(0)));
        if let Some(goal) = goal {
            groups.push((leads, goal));
        }
    };
    let (cold, supply, back) = (Class::ColdWater, Class::HeatingSupply, Class::HeatingReturn);
    // The heating pipes first, side by side over the machines; the cold water finds its way after.
    let mut stores = of("hot_water_store", supply, "in");
    let mut boilers = of("boiler", supply, "out");
    boilers.extend(stores.drain(1.min(stores.len())..));
    group(boilers, stores);
    let mut stores = of("hot_water_store", back, "out");
    let mut boilers = of("boiler", back, "in");
    boilers.extend(of("expansion_vessel", back, "both"));
    boilers.extend(stores.drain(1.min(stores.len())..));
    group(boilers, stores);
    group(of("water_tank", cold, "out"), of("booster_set", cold, "in"));
    let mut takers = of("hot_water_store", cold, "in");
    takers.extend(of("boiler", cold, "in"));
    group(takers, of("booster_set", cold, "out"));

    let mut router = Router::new(&snapshot, &Network::of(&snapshot));
    for m in machines {
        let foot = level + m.foot;
        let z = (foot + INSIDE, foot + m.size[2] - INSIDE);
        router.block(m.outline(), z);
    }
    Ok(gather(ctx, router, &groups)?.runs)
}

/// How far apart the fittings of a pipe stand, and how far from its ends, in meters.
const APART: f64 = 0.06;

/// The fittings in the pipe at a connector of a machine, from the machine on.
fn fittings_of(family: &str, class: Class) -> &'static [&'static str] {
    match (family, class) {
        ("boiler", Class::HeatingReturn) => {
            &["ball_valve", "check_valve", "circulator", "strainer"]
        }
        ("boiler" | "hot_water_store", Class::ColdWater) => &["ball_valve", "check_valve"],
        ("boiler" | "hot_water_store", Class::HeatingSupply | Class::HeatingReturn)
        | ("water_tank", _) => &["ball_valve"],
        // Nothing may shut the vessel off.
        _ => &[],
    }
}

/// The free pieces `[from, to]` of the level segments of `run`: its segment and the distances from
/// the start of it, without the places where others of `runs` end on it.
fn free_pieces(run: &Derived, runs: &[Derived]) -> Vec<(usize, [f64; 2])> {
    let mut out = Vec::new();
    let path = run.world_path();
    for (segment, w) in path.windows(2).enumerate() {
        let (a, b) = (w[0], w[1]);
        let long = distance(a, b);
        if (b[2] - a[2]).abs() > 1.0e-6 || long < 2.0 * APART {
            continue;
        }
        let ends = runs.iter().filter(|r| r.id != run.id).flat_map(|r| {
            let path = r.world_path();
            [path.first().copied(), path.last().copied()]
        });
        let mut cuts: Vec<f64> = ends
            .flatten()
            .filter_map(|p| {
                let (q, away) = nearest_on_segment(p, a, b);
                (away < run.run.diameter).then(|| distance(a, q))
            })
            .collect();
        cuts.extend([0.0, long]);
        cuts.sort_by(f64::total_cmp);
        out.extend(
            cuts.windows(2)
                .map(|c| (segment, [c[0] + APART, c[1] - APART]))
                .filter(|(_, [from, to])| to > from),
        );
    }
    out
}

/// Puts the valves, strainers and pumps in the pipes at the machines and gives the pipes their
/// insulation. `leads` are the connectors the pipes began at.
fn fit(
    ctx: &mut Context<'_>,
    storey: ObjectId,
    (machines, leads): (&[Standing], &[Lead]),
    report: &mut PlantReport,
) -> Result<()> {
    for id in &report.pipes {
        let Some(run) = derived(ctx.snapshot(), id.0) else {
            continue;
        };
        let class = run.system.as_ref().map(|s| s.class);
        let thick = class.map_or(0.0, |c| plant_room::insulation(c, run.run.diameter));
        if thick > 0.0 {
            let new = Run {
                insulation: thick,
                ..run.run.clone()
            };
            let value = new.values(&run.name).into_iter().nth(RUN_INSULATION);
            ctx.txn()?
                .modify(id.0, FieldPath::new("insulation"), value.flatten())?;
        }
    }
    let library = LoadLibrary {
        category: None,
        families: ["ball_valve", "check_valve", "circulator", "strainer"]
            .map(str::to_owned)
            .to_vec(),
    };
    let mut kinds: BTreeMap<String, (ObjectId, f64)> = BTreeMap::new();
    for f in load_library(ctx, library)?.families {
        let Some(kind) = f.types.first().map(|t| t.id.0) else {
            continue;
        };
        let long = archbuilder_model::family::library::length_in_line(&f.key).unwrap_or(0.2);
        kinds.insert(f.key, (kind, long));
    }
    let (mut done, mut missed) = (BTreeMap::new(), BTreeMap::new());
    for id in report.pipes.clone() {
        let runs: Vec<Derived> = archbuilder_model::run::all(ctx.snapshot());
        let Some(run) = runs.iter().find(|r| r.id == id.0) else {
            continue;
        };
        let start = run.world_path().first().copied();
        let lead = leads
            .iter()
            .find(|l| start.is_some_and(|p| distance(p, l.point) < 1.0e-3));
        let Some((lead, machine)) =
            lead.and_then(|l| Some((l, machines.iter().find(|m| m.id == l.device)?)))
        else {
            continue;
        };
        // The way out of a machine follows the pipe, the way into one goes against it.
        let against = match (machine.family, lead.class) {
            ("boiler", class) => class != Class::HeatingSupply,
            ("hot_water_store", class) => class != Class::HeatingReturn,
            _ => false,
        };
        let mut pieces = free_pieces(run, &runs).into_iter().peekable();
        let mut seats = Vec::new();
        for key in fittings_of(machine.family, lead.class) {
            let Some((kind, long)) = kinds.get(*key) else {
                continue;
            };
            while pieces.peek().is_some_and(|(_, [a, b])| b - a < *long) {
                pieces.next();
            }
            let Some((segment, [from, _])) = pieces.peek_mut() else {
                *missed.entry(*key).or_insert(0) += 1;
                continue;
            };
            seats.push((*key, *kind, *segment, *from + long / 2.0));
            *from += long + APART;
        }
        // From the far end back, so that the pipe keeps its beginning.
        for (key, kind, segment, along) in seats.into_iter().rev() {
            let Some(run) = derived(ctx.snapshot(), id.0) else {
                continue;
            };
            let component = Component {
                work_plane: None,
                id: storey,
                storey: Some(storey),
                name: String::new(),
                family_type: kind,
                offset: 0.0,
                origin: [0.0; 2],
                rotation: 0.0,
                mirror: against,
                values: BTreeMap::new(),
            };
            let def = loaded::resolve(ctx.snapshot(), &component)?.definition;
            if run_accessory::place_at(ctx, &def, component, (run, segment, along))?.is_some() {
                *done.entry(key).or_insert(0) += 1;
            }
        }
    }
    let parts = |counted: BTreeMap<&'static str, usize>| -> Vec<Part> {
        let all = counted.into_iter();
        all.map(|(family, count)| Part { family, count }).collect()
    };
    report.fittings = parts(done);
    report.fittings_left_out = parts(missed);
    Ok(())
}

fn derived(snapshot: &Snapshot, id: ObjectId) -> Option<Derived> {
    archbuilder_model::run::derived(snapshot, &*spatial::get(snapshot, id)?)
}

/// The insulation in the wall of a steel chimney, in meters.
const CHIMNEY_WALL: f64 = 0.025;

/// Leads the flues of the boilers together under the ceiling and up to a meter over the roof.
fn chimney(
    ctx: &mut Context<'_>,
    (storey, room): (ObjectId, &Entry),
    machines: &[Standing],
    power: f64,
) -> Result<Option<ChimneyReport>> {
    let snapshot = ctx.snapshot().clone();
    let level =
        spatial::get(&snapshot, storey).map_or(0.0, |s| spatial::storey_elevation(&snapshot, &s));
    let ids: Vec<ObjectId> = (machines.iter().filter(|m| m.family == "boiler"))
        .map(|m| m.id)
        .collect();
    let mut ports = Vec::new();
    for (id, connectors, _) in network::equipment(&snapshot) {
        let flue = connectors.iter().find(|c| c.class == Class::Exhaust.name());
        if let Some(flue) = flue.filter(|_| ids.contains(&id)) {
            ports.push((flue.point, flue.size));
        }
    }
    let Some((first, _)) = ports.first().copied() else {
        return Ok(None);
    };
    let diameter = plant_room::chimney(power);
    let r = diameter / 2.0 + CHIMNEY_WALL;
    let z = (room.top - r - 0.1).max(first[2] + r + 0.05);
    let from = [first[0], first[1]];
    let Some(outlet) = outlet::nearest(&snapshot, (storey, room.id), from, (z, r), true) else {
        return Ok(None);
    };
    let far = |p: &[f64; 3]| (p[0] - outlet.at[0]).hypot(p[1] - outlet.at[1]);
    ports.sort_by(|a, b| far(&b.0).total_cmp(&far(&a.0)));
    let top = (outlet::top(&snapshot) + outlet::OVER_ROOF).max(z + 1.0);
    let mut main: Vec<[f64; 3]> = ports.first().map(|p| p.0).into_iter().collect();
    main.extend(ports.iter().map(|([x, y, _], _)| [*x, *y, z]));
    let last = ports.last().map_or(from, |p| [p.0[0], p.0[1]]);
    let way = outlet.way(last, r, true);
    main.extend(way.iter().map(|[x, y]| [*x, *y, z]));
    if let Some([x, y]) = way.last() {
        main.push([*x, *y, top]);
    }
    let system = flue_system(ctx)?;
    let mut lay = |path: &[[f64; 3]], size: f64| {
        create_run(
            ctx,
            CreateRun {
                storey: Some(IdParam(storey)),
                points: (path.iter().map(|p| vec![p[0], p[1], p[2] - level])).collect(),
                shape: Some("round".to_owned()),
                diameter: Some(QuantityParam::Si(size)),
                insulation: Some(QuantityParam::Si(CHIMNEY_WALL)),
                system: Some(system.clone()),
                ..CreateRun::default()
            },
            Domain::Duct,
        )
        .map(|made| made.run)
    };
    let mut runs = vec![lay(&main, diameter)?];
    for (p, size) in ports.iter().skip(1) {
        runs.push(lay(&[*p, [p[0], p[1], z]], *size)?);
    }
    Ok(Some(ChimneyReport {
        diameter,
        height: top - z,
        shaft: outlet.wall.is_none(),
        runs,
    }))
}

fn place(ctx: &mut Context<'_>, p: PlantParams) -> Result<PlantReport> {
    let (mut report, room, plant) = size(ctx.snapshot(), &p)?;
    let (storey, room) = room.ok_or_else(|| Error::new(codes::PLANT_NO_ROOM))?;
    let machines = plant_room::lay(ctx.snapshot(), storey, &room, &plant);
    if machines.iter().all(|m| m.seat.is_none()) {
        return Err(Error::new(codes::PLANT_NO_SPACE));
    }
    let mut keys: Vec<String> = machines.iter().map(|m| m.family.to_owned()).collect();
    keys.sort();
    keys.dedup();
    let library = LoadLibrary {
        category: None,
        families: keys,
    };
    let types: BTreeMap<String, ObjectId> = load_library(ctx, library)?
        .families
        .into_iter()
        .filter_map(|f| Some((f.key, f.types.first()?.id.0)))
        .collect();
    let base = room.base
        - spatial::get(ctx.snapshot(), storey)
            .map_or(0.0, |s| spatial::storey_elevation(ctx.snapshot(), &s));
    let mut standing: Vec<Standing> = Vec::new();
    for Machine { family, size, seat } in machines {
        let Some((at, inward)) = seat else {
            report.left_out.push(family);
            continue;
        };
        let kind = types.get(family).copied();
        let kind = kind.ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let [w, d, h] = size;
        let number = |v: f64| Stored::Literal(Evaluated::Number(v));
        let (offset, values) = if family == "boiler" {
            let gas = plant.heating.as_ref().map_or(0.0, Heating::gas);
            (
                base + ON_WALL,
                BTreeMap::from([("gas_flow".to_owned(), number(gas))]),
            )
        } else {
            let sizes = [("Width", w), ("Depth", d), ("Height", h)];
            (base, sizes.map(|(k, v)| (k.to_owned(), number(v))).into())
        };
        let (middle, turn) = against(at, inward, d);
        let id = put(ctx, storey, kind, (middle, turn, offset), [w, d], values)?;
        report.placed.push(IdParam(id));
        standing.push(Standing {
            id,
            family,
            middle,
            turn,
            size,
            foot: offset,
        });
    }
    if let Some(heating) = plant.heating.filter(|_| p.chimney.unwrap_or(true)) {
        report.chimney = chimney(ctx, (storey, &room), &standing, heating.power())?;
    }
    if p.pipes.unwrap_or(true) {
        let net = Network::of(ctx.snapshot());
        let ids: Vec<ObjectId> = standing.iter().map(|m| m.id).collect();
        let leads = archbuilder_model::connect::free(ctx.snapshot(), &net, &ids);
        report.pipes = plumb(ctx, storey, &standing)?;
        if p.fittings.unwrap_or(true) {
            fit(ctx, storey, (&standing, &leads), &mut report)?;
        }
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(report.placed.iter().map(|p| p.0).collect());
    Ok(report)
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
        message_id: "ab-cmd-plant-report-label",
    };
    let description = Msg {
        message_id: "ab-cmd-plant-report-description",
    };
    registry.register(
        CommandSpec::new(
            PLANT_REPORT,
            label.message_id,
            description.message_id,
            |ctx: &mut Context<'_>, p: PlantParams| Ok(size(ctx.snapshot(), &p)?.0),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    let label = Msg {
        message_id: "ab-cmd-plant-place-label",
    };
    let description = Msg {
        message_id: "ab-cmd-plant-place-description",
    };
    registry.register(CommandSpec::new(
        PLANT_PLACE,
        label.message_id,
        description.message_id,
        place,
    ))
}
