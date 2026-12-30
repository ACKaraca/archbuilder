//! The gas installation of a building, checked against the rules gas suppliers in Türkiye print
//! for homes and small shops (TS 7363, TS EN 1775, TS EN 15287): where an appliance may stand,
//! the air it needs, its ventilation opening, flue and detector, the meter, and how close other
//! services come to a gas pipe. [`plan`] finds the places of what is missing. All of it is read
//! from the components and runs; nothing is stored.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::building_code::{self, Use};
use crate::family::loaded::{self, Component};
use crate::fire_water;
use crate::floor::Boundary;
use crate::network::{self, Network};
use crate::room::{self, Entry, State};
use crate::run::{Class, Derived, Domain};
use crate::types::{COMPONENT, STOREY};
use crate::wall::Wall;
use crate::{insert, phase, riser, spatial};

type P = [f64; 2];
type P3 = [f64; 3];

/// The heat in a cubic meter of natural gas, in kWh (8250 kcal, the lower value).
pub const HEAT: f64 = 9.59;
/// The free area a ventilation opening needs, in square centimeters.
pub const VENT: f64 = 150.0;
/// The part of a grille that lets air through.
const OPEN: f64 = 0.5;
/// The least volume of a room with an appliance without a flue and with an open one, in m³.
const LEAST_FLUELESS: f64 = 12.0;
const LEAST_OPEN: f64 = 8.0;
/// The least distance of a flue terminal with a fan from an opening and from the ground, of two
/// beside each other, and of two over each other on one wall, in meters.
pub const FROM_OPENING: f64 = 0.3;
const FROM_GROUND: f64 = 0.3;
const BESIDE: f64 = 0.3;
const OVER: f64 = 1.5;
/// The least gap between a gas pipe and another pipe, a cable tray or a conduit, in meters.
pub const GAP: f64 = 0.15;
/// How far a component may stand off the wall it belongs to, in meters.
const AT_WALL: f64 = 0.6;
/// The step along a wall that places are tried in, in meters.
const STEP: f64 = 0.2;

/// How an appliance takes air and gives its fumes away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Type A: air from the room and no flue, like a hob.
    Flueless,
    /// Type B: air from the room and a flue into a chimney.
    Open,
    /// Type C: air and fumes through a terminal in the outer wall, closed to the room.
    Sealed,
}

impl Kind {
    /// The letter of the type.
    #[must_use]
    pub const fn letter(self) -> &'static str {
        match self {
            Self::Flueless => "A",
            Self::Open => "B",
            Self::Sealed => "C",
        }
    }
}

/// A gas appliance.
#[derive(Debug, Clone, PartialEq)]
pub struct Appliance {
    /// The component.
    pub id: ObjectId,
    /// Its mark, else the name of its family.
    pub name: String,
    /// Its type.
    pub kind: Kind,
    /// Its storey.
    pub storey: ObjectId,
    /// The room it stands in.
    pub room: Option<(ObjectId, String)>,
    /// The gas it burns, in m³/h.
    pub flow: f64,
    /// Its meter.
    pub meter: Option<ObjectId>,
    /// The middle in plan and the highest point, in project coordinates.
    pub at: P3,
    /// Where its flue joins.
    flue: Option<P3>,
    /// Whether the flue is there.
    vented: bool,
}

impl Appliance {
    /// The heat it burns, in kW.
    #[must_use]
    pub fn power(&self) -> f64 {
        self.flow * HEAT
    }
}

/// A gas meter with what it feeds.
#[derive(Debug, Clone, PartialEq)]
pub struct Meter {
    /// The component.
    pub id: ObjectId,
    /// Its mark, else the name of its family.
    pub name: String,
    /// The greatest flow it measures and the flow of its appliances, in m³/h.
    pub most: f64,
    /// The flow of its appliances, in m³/h.
    pub flow: f64,
}

/// What is wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Issue {
    /// An appliance in a room it may not stand in.
    Place,
    /// A room too small for the type of the appliance; value and least in m³.
    Small,
    /// Less than a cubic meter of room for each kW; value in m³, least in kW.
    Air,
    /// No ventilation opening to the outside; value and least in cm².
    Vent,
    /// An open flue without a carbon monoxide detector in the room.
    Detector,
    /// No flue.
    Flue,
    /// A flue terminal close to a window or door; meters.
    Opening,
    /// A flue terminal close to the ground; meters.
    Ground,
    /// Two flue terminals close to each other; meters.
    Terminals,
    /// No meter before an appliance.
    Meter,
    /// A meter smaller than what it feeds; value and most in m³/h.
    MeterSize,
    /// No earthquake valve in the gas pipes.
    Quake,
    /// A gas pipe close to another service; meters.
    Gap,
}

impl Issue {
    /// The name in command results.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Place => "place",
            Self::Small => "small_room",
            Self::Air => "air",
            Self::Vent => "vent",
            Self::Detector => "detector",
            Self::Flue => "flue",
            Self::Opening => "terminal_opening",
            Self::Ground => "terminal_ground",
            Self::Terminals => "terminals",
            Self::Meter => "no_meter",
            Self::MeterSize => "meter_size",
            Self::Quake => "quake_valve",
            Self::Gap => "gap",
        }
    }
}

/// Something wrong with its figures.
#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    /// What.
    pub issue: Issue,
    /// The element.
    pub element: ObjectId,
    /// Its name, with the room where one matters.
    pub name: String,
    /// What there is and what is wanted, in the unit of the issue.
    pub figures: Option<[f64; 2]>,
}

/// What the check gives.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    /// The appliances.
    pub appliances: Vec<Appliance>,
    /// The meters.
    pub meters: Vec<Meter>,
    /// What is wrong.
    pub findings: Vec<Finding>,
}

/// A thing of the installation that stands on a wall.
#[derive(Debug, Clone)]
struct Thing {
    id: ObjectId,
    storey: ObjectId,
    /// The middle, in project coordinates.
    at: P3,
    /// The width and height.
    size: P,
}

/// What lies behind a wall of a room.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Behind {
    /// How thick the wall is there.
    pub thick: f64,
    /// The room there; `None` outside.
    room: Option<ObjectId>,
    /// Whether it is the open air.
    pub open: bool,
}

/// A storey as far as the gas goes.
pub(crate) struct Floor {
    level: f64,
    pub rooms: Vec<(Entry, Boundary)>,
    walls: Vec<Vec<P>>,
    /// The enclosed regions of the walls, with and without a room.
    regions: Vec<Boundary>,
}

pub(crate) fn plan_distance(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

impl Floor {
    pub fn of(snapshot: &Snapshot, storey: ObjectId) -> Self {
        let walls: Vec<(ObjectId, Wall)> = spatial::walls(snapshot, storey)
            .iter()
            .filter(|o| !phase::is_demolished(snapshot, o.id))
            .filter_map(|o| Some((o.id, Wall::of(snapshot, o)?)))
            .collect();
        let regions = room::enclosed_regions(&walls).regions;
        Self {
            level: spatial::get(snapshot, storey)
                .map_or(0.0, |s| spatial::storey_elevation(snapshot, &s)),
            rooms: room::of_storey(snapshot, storey)
                .into_iter()
                .filter(|r| r.state() == State::Enclosed)
                .map(|r| {
                    let boundary = r.footprint.boundary();
                    (r, boundary)
                })
                .collect(),
            walls: walls.iter().map(|(_, w)| w.plain_outline()).collect(),
            regions: regions
                .into_iter()
                .map(|(_, loops)| Boundary {
                    loops,
                    ..Boundary::default()
                })
                .collect(),
        }
    }

    /// What lies behind the wall whose face is at `q`, seen along `outward`.
    fn behind(&self, q: P, outward: P) -> Behind {
        let at = |s: f64| [q[0] + outward[0] * s, q[1] + outward[1] * s];
        let mut thick = 0.02;
        while thick < 1.2 && (self.walls.iter()).any(|w| crate::wall::inside_outline(w, at(thick)))
        {
            thick += 0.02;
        }
        let beyond = at(thick + 0.1);
        let room = self.rooms.iter().find(|(_, b)| b.contains(beyond));
        Behind {
            thick,
            room: room.map(|(r, _)| r.id),
            open: room.is_none() && !self.regions.iter().any(|b| b.contains(beyond)),
        }
    }

    /// The nearest point on the walls of a room to `p`, within [`AT_WALL`]: the room, the point
    /// and the direction into the room.
    fn wall_of(&self, p: P) -> Option<(&Entry, P, P)> {
        self.rooms
            .iter()
            .flat_map(|(room, boundary)| edges(boundary).map(move |(a, b, n)| (room, a, b, n)))
            .map(|(room, a, b, n)| {
                let (d, long) = ([b[0] - a[0], b[1] - a[1]], plan_distance(a, b));
                let t = ((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / (long * long);
                let t = t.clamp(0.0, 1.0);
                (room, [a[0] + d[0] * t, a[1] + d[1] * t], n)
            })
            .map(|(room, q, n)| (plan_distance(p, q), room, q, n))
            .filter(|found| found.0 <= AT_WALL)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, room, q, n)| (room, q, n))
    }
}

/// The edges of a boundary, each with the direction into it.
fn edges(boundary: &Boundary) -> impl Iterator<Item = (P, P, P)> + '_ {
    boundary.loops.iter().flat_map(move |ring| {
        ring.iter()
            .zip(ring.iter().cycle().skip(1))
            .filter_map(move |(a, b)| {
                let long = plan_distance(*a, *b);
                if long < 0.05 {
                    return None;
                }
                let n = [-(b[1] - a[1]) / long, (b[0] - a[0]) / long];
                let middle = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
                let inside = boundary.contains([middle[0] + n[0] * 0.05, middle[1] + n[1] * 0.05]);
                Some((*a, *b, if inside { n } else { [-n[0], -n[1]] }))
            })
    })
}

/// A window, door or opening: its middle on the wall, the direction along the wall, half its
/// width, and its lowest and highest point.
pub(crate) struct Gap {
    middle: P,
    along: P,
    half: f64,
    pub z: P,
}

/// The gas installation as read from the document.
struct Reading {
    floors: BTreeMap<ObjectId, Floor>,
    report: Report,
    vents: Vec<Thing>,
    terminals: Vec<Thing>,
    detectors: Vec<Thing>,
    quake: bool,
}

/// The type of `component` in IFC, in capitals.
pub(crate) fn ifc_of(snapshot: &Snapshot, component: &Component) -> Option<String> {
    let resolved = loaded::resolve(snapshot, component).ok()?;
    let named = resolved.definition.header.ifc_type.trim();
    Some(named.to_ascii_uppercase())
}

fn read(snapshot: &Snapshot) -> Reading {
    let mut out = Reading {
        floors: BTreeMap::new(),
        report: Report::default(),
        vents: Vec::new(),
        terminals: Vec::new(),
        detectors: Vec::new(),
        quake: false,
    };
    for object in spatial::objects(snapshot, COMPONENT) {
        if phase::is_demolished(snapshot, object.id) {
            continue;
        }
        let Some((c, named)) = Component::of(&object)
            .and_then(|c| Some((ifc_of(snapshot, &c)?, c)))
            .map(|(named, c)| (c, named))
        else {
            continue;
        };
        let Some(storey) = c.storey else { continue };
        let (joints, numbers) = loaded::connectors(snapshot, &c);
        let gas = joints.iter().any(|j| j.class == Class::Gas.name());
        let named = named.as_str();
        let ours = [
            "GASMETER",
            "SAFETYCUTOFF",
            "COSENSOR",
            "FLUETERMINAL",
            "GRILLE",
        ];
        if !gas && !ours.contains(&named) {
            continue;
        }
        let level = out
            .floors
            .entry(storey)
            .or_insert_with(|| Floor::of(snapshot, storey))
            .level;
        let Some((corners, (low, high))) = loaded::standing(snapshot, &c) else {
            continue;
        };
        let [Some(a), Some(b), Some(d), ..] = [0, 1, 2].map(|k| corners.get(k).copied()) else {
            continue;
        };
        let middle = [f64::midpoint(a[0], d[0]), f64::midpoint(a[1], d[1])];
        let name = if c.name.is_empty() {
            riser::kind_of(snapshot, &c)
        } else {
            c.name.clone()
        };
        let thing = Thing {
            id: c.id,
            storey,
            at: [middle[0], middle[1], level + f64::midpoint(low, high)],
            size: [plan_distance(a, b), high - low],
        };
        match named {
            "GASMETER" => out.report.meters.push(Meter {
                id: c.id,
                name,
                most: numbers.get("greatest_flow").copied().unwrap_or(0.0),
                flow: 0.0,
            }),
            "SAFETYCUTOFF" => out.quake = true,
            "COSENSOR" => out.detectors.push(thing),
            "FLUETERMINAL" => out.terminals.push(thing),
            "GRILLE" => out.vents.push(thing),
            _ => {
                let flue = joints.iter().find(|j| j.class == Class::Exhaust.name());
                out.report.appliances.push(Appliance {
                    id: c.id,
                    name,
                    kind: match named {
                        "COMBI" => Kind::Sealed,
                        "GASHOB" => Kind::Flueless,
                        _ => Kind::Open,
                    },
                    storey,
                    room: None,
                    flow: numbers.get("gas_flow").copied().unwrap_or(0.0),
                    meter: None,
                    at: [middle[0], middle[1], level + high],
                    flue: flue.map(|j| j.point),
                    vented: false,
                });
            }
        }
    }
    out.trace(snapshot);
    out
}

impl Reading {
    /// Finds the room, the meter and the flue of every appliance.
    fn trace(&mut self, snapshot: &Snapshot) {
        let net = Network::of(snapshot);
        let next = riser::neighbors(&net);
        let exhaust: Vec<&Derived> = net
            .runs
            .iter()
            .filter(|d| d.system.as_ref().is_some_and(|s| s.class == Class::Exhaust))
            .collect();
        let gas: BTreeSet<ObjectId> = net
            .runs
            .iter()
            .filter(|d| is_gas(d))
            .map(|d| d.id)
            .collect();
        let meters: BTreeSet<ObjectId> = self.report.meters.iter().map(|m| m.id).collect();
        for a in &mut self.report.appliances {
            let floor = self.floors.get(&a.storey);
            let room =
                floor.and_then(|f| (f.rooms.iter()).find(|(_, b)| b.contains([a.at[0], a.at[1]])));
            a.room = room.map(|(r, _)| (r.id, r.room.name.clone()));
            a.meter = meter_of(a.id, &next, &gas, &meters);
            a.vented = match a.flue {
                Some(p) => net.ports.iter().enumerate().any(|(k, port)| {
                    port.element == a.id
                        && port.domain == "duct"
                        && distance(port.point, p) < network::JOIN
                        && net.links.iter().any(|(i, j)| *i == k || *j == k)
                }),
                // A boiler without a place for its flue: one in its room will be its own.
                None => room.is_some_and(|(_, b)| {
                    (exhaust.iter()).any(|d| d.run.path.iter().any(|p| b.contains([p[0], p[1]])))
                }),
            };
        }
        for m in &mut self.report.meters {
            let fed = self.report.appliances.iter();
            m.flow = fed.filter(|a| a.meter == Some(m.id)).map(|a| a.flow).sum();
        }
    }

    fn find(&mut self, issue: Issue, element: ObjectId, name: &str, figures: Option<[f64; 2]>) {
        self.report.findings.push(Finding {
            issue,
            element,
            name: name.to_owned(),
            figures,
        });
    }

    /// The free area of the ventilation openings to the outside of every room, in cm², and the
    /// rooms joined by two openings or more.
    fn air(&self) -> (BTreeMap<ObjectId, f64>, BTreeSet<(ObjectId, ObjectId)>) {
        let mut outside: BTreeMap<ObjectId, f64> = BTreeMap::new();
        let mut between: BTreeMap<(ObjectId, ObjectId), usize> = BTreeMap::new();
        for vent in &self.vents {
            let Some(floor) = self.floors.get(&vent.storey) else {
                continue;
            };
            let Some((room, q, n)) = floor.wall_of([vent.at[0], vent.at[1]]) else {
                continue;
            };
            let behind = floor.behind(q, [-n[0], -n[1]]);
            if let Some(other) = behind.room {
                *between.entry((room.id, other)).or_default() += 1;
                *between.entry((other, room.id)).or_default() += 1;
            } else if behind.open {
                let free = vent.size[0] * vent.size[1] * OPEN * 1.0e4;
                *outside.entry(room.id).or_default() += free;
            }
        }
        let joined = between.into_iter().filter(|(_, n)| *n >= 2);
        (outside, joined.map(|(pair, _)| pair).collect())
    }

    fn check_rooms(&mut self, snapshot: &Snapshot) {
        let (outside, joined) = self.air();
        let mut rooms: BTreeMap<ObjectId, Vec<Appliance>> = BTreeMap::new();
        for a in self.report.appliances.clone() {
            if !a.vented && a.kind != Kind::Flueless {
                self.find(Issue::Flue, a.id, &a.name, None);
            }
            if a.meter.is_none() {
                self.find(Issue::Meter, a.id, &a.name, None);
            }
            if let Some((room, _)) = &a.room {
                rooms.entry(*room).or_default().push(a);
            }
        }
        for (id, here) in rooms {
            let entry = self.floors.values().flat_map(|f| &f.rooms);
            let Some((room, boundary)) = entry.clone().find(|(r, _)| r.id == id).cloned() else {
                continue;
            };
            let volume = |r: &Entry| r.volume().unwrap_or(0.0);
            let beside: Vec<Entry> = entry
                .filter(|(r, _)| joined.contains(&(id, r.id)) && !private(&r.room.name))
                .map(|(r, _)| r.clone())
                .collect();
            let name = room.room.name.clone();
            let stair = fire_water::is_common(&room) && is_stair(&name);
            let from_room = here.iter().filter(|a| a.kind != Kind::Sealed);
            let power: f64 = from_room.map(Appliance::power).sum();
            for a in &here {
                let label = format!("{} ({name})", a.name);
                if stair || (a.kind != Kind::Sealed && private(&name)) {
                    self.find(Issue::Place, a.id, &label, None);
                }
                let least = match a.kind {
                    Kind::Flueless => LEAST_FLUELESS,
                    Kind::Open => LEAST_OPEN,
                    Kind::Sealed => 0.0,
                };
                if volume(&room) < least {
                    self.find(Issue::Small, a.id, &label, Some([volume(&room), least]));
                }
            }
            let all = volume(&room) + beside.iter().map(volume).sum::<f64>();
            if all < power {
                self.find(Issue::Air, id, &name, Some([all, power]));
            }
            let own = |r: ObjectId| outside.get(&r).copied().unwrap_or(0.0);
            let free = beside.iter().map(|r| own(r.id)).fold(own(id), f64::max);
            if free < VENT - 0.5 {
                self.find(Issue::Vent, id, &name, Some([free, VENT]));
            }
            let open = here.iter().any(|a| a.kind == Kind::Open);
            let storey = here.first().map(|a| a.storey);
            let detected = (self.detectors.iter()).any(|d| {
                let p = [d.at[0], d.at[1]];
                let near = edges(&boundary).any(|(a, b, _)| to_edge(p, a, b) < 0.1);
                Some(d.storey) == storey && (boundary.contains(p) || near)
            });
            if open && !detected {
                self.find(Issue::Detector, id, &name, None);
            }
        }
        if !self.quake
            && let Some(first) = Network::of(snapshot).runs.iter().find(|d| is_gas(d))
        {
            self.find(Issue::Quake, first.id, &first.name, None);
        }
        for m in self.report.meters.clone() {
            if m.flow > m.most + 1.0e-6 {
                self.find(Issue::MeterSize, m.id, &m.name, Some([m.flow, m.most]));
            }
        }
    }

    fn check_terminals(&mut self, snapshot: &Snapshot) {
        let openings = openings(snapshot);
        let ground = ground(snapshot);
        let terminals = self.terminals.clone();
        for (k, t) in terminals.iter().enumerate() {
            let near = openings
                .iter()
                .map(|o| clear(o, t.at, t.size[0] / 2.0))
                .fold(f64::MAX, f64::min);
            if near < FROM_OPENING - 1.0e-3 {
                self.find(Issue::Opening, t.id, "", Some([near, FROM_OPENING]));
            }
            let high = t.at[2] - t.size[1] / 2.0 - ground;
            if high < FROM_GROUND {
                self.find(Issue::Ground, t.id, "", Some([high, FROM_GROUND]));
            }
            for other in terminals.iter().skip(k + 1) {
                let along = plan_distance([t.at[0], t.at[1]], [other.at[0], other.at[1]]);
                let up = (t.at[2] - other.at[2]).abs();
                let (value, least) = if along < BESIDE {
                    (up, OVER)
                } else {
                    (along.hypot(up), BESIDE)
                };
                if value < least {
                    self.find(Issue::Terminals, t.id, "", Some([value, least]));
                }
            }
        }
    }

    fn check_gaps(&mut self, snapshot: &Snapshot) {
        let runs = crate::run::all(snapshot);
        let (gas, others): (Vec<&Derived>, Vec<&Derived>) = runs
            .iter()
            .filter(|d| !phase::is_demolished(snapshot, d.id) && d.run.domain != Domain::Duct)
            .partition(|d| is_gas(d));
        for g in gas {
            let (path, half) = (g.world_path(), radius(g));
            for o in &others {
                let (low, high) = (g.z(), o.z());
                if low.0 - GAP > high.1 || high.0 - GAP > low.1 {
                    continue;
                }
                let other = o.world_path();
                let between = path
                    .windows(2)
                    .flat_map(|a| other.windows(2).map(move |b| (a, b)))
                    .map(|(a, b)| segments([a[0], a[1]], [b[0], b[1]]))
                    .fold(f64::MAX, f64::min);
                let free = (between - half - radius(o)).max(0.0);
                if free < GAP - 1.0e-3 {
                    let name = format!("{} / {}", g.name, o.name);
                    self.find(Issue::Gap, g.id, &name, Some([free, GAP]));
                }
            }
        }
    }
}

fn is_gas(d: &Derived) -> bool {
    d.system.as_ref().is_some_and(|s| s.class == Class::Gas)
}

fn radius(d: &Derived) -> f64 {
    let (w, h) = d.run.outer();
    w.min(h) / 2.0
}

/// Bedrooms, bathrooms and toilets.
fn private(name: &str) -> bool {
    matches!(
        building_code::use_of(name),
        Use::Bedroom | Use::Bath | Use::Wc
    )
}

/// Stairs and the corridors of a whole building.
fn is_stair(name: &str) -> bool {
    let name = crate::names::fold(name);
    ["stair", "merdiven", "corridor", "koridor", "landing"]
        .iter()
        .any(|w| name.contains(w))
}

/// The first meter on the way from an appliance through the gas pipes.
fn meter_of(
    from: ObjectId,
    next: &BTreeMap<ObjectId, BTreeSet<ObjectId>>,
    gas: &BTreeSet<ObjectId>,
    meters: &BTreeSet<ObjectId>,
) -> Option<ObjectId> {
    let around = |id: ObjectId| next.get(&id).into_iter().flatten().copied();
    let mut seen = BTreeSet::from([from]);
    // The other pipes of a boiler lead to no gas meter.
    let mut wait: Vec<ObjectId> = around(from).filter(|id| gas.contains(id)).collect();
    while let Some(id) = wait.pop() {
        if meters.contains(&id) {
            return Some(id);
        }
        if seen.insert(id) {
            wait.extend(around(id).filter(|n| !seen.contains(n)));
        }
    }
    None
}

fn distance(a: P3, b: P3) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

fn to_edge(p: P, a: P, b: P) -> f64 {
    segments(
        [[p[0], p[1], 0.0]; 2],
        [[a[0], a[1], 0.0], [b[0], b[1], 0.0]],
    )
}

/// The least distance between two segments.
pub(crate) fn segments([a, b]: [P3; 2], [c, d]: [P3; 2]) -> f64 {
    let sub = |p: P3, q: P3| [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
    let dot = |p: P3, q: P3| p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
    let at = |p: P3, v: P3, t: f64| [p[0] + v[0] * t, p[1] + v[1] * t, p[2] + v[2] * t];
    let (u, v, r) = (sub(b, a), sub(d, c), sub(a, c));
    let (uu, vv, uv, ur, vr) = (dot(u, u), dot(v, v), dot(u, v), dot(u, r), dot(v, r));
    let share = |x: f64, long: f64| {
        if long > 1.0e-12 {
            (x / long).clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    let cross = uu * vv - uv * uv;
    let s = if cross > 1.0e-12 {
        ((uv * vr - ur * vv) / cross).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let t = share(uv * s + vr, vv);
    let s = share(uv * t - ur, uu);
    distance(at(a, u, s), at(c, v, t))
}

/// The windows and doors of all storeys.
pub(crate) fn openings(snapshot: &Snapshot) -> Vec<Gap> {
    let mut out = Vec::new();
    for storey in spatial::objects(snapshot, STOREY) {
        let level = spatial::storey_elevation(snapshot, &storey);
        for object in spatial::walls(snapshot, storey.id) {
            let Some(wall) = Wall::of(snapshot, &object) else {
                continue;
            };
            for (_, i) in insert::hosted(snapshot, object.id) {
                let low = level + wall.base_offset + i.sill;
                out.push(Gap {
                    middle: wall.point_at(i.distance),
                    along: wall.tangent_at(i.distance),
                    half: i.width / 2.0,
                    z: [low, low + i.height],
                });
            }
        }
    }
    out
}

/// How far the edge of a terminal of radius `r` at `p` lies from the opening on its wall; far
/// for one of another wall.
pub(crate) fn clear(o: &Gap, p: P3, r: f64) -> f64 {
    let d = [p[0] - o.middle[0], p[1] - o.middle[1]];
    let along = (d[0] * o.along[0] + d[1] * o.along[1]).abs();
    let off = (d[1] * o.along[0] - d[0] * o.along[1]).abs();
    if off > 1.0 {
        return f64::MAX;
    }
    let up = (o.z[0] - p[2]).max(p[2] - o.z[1]).max(0.0);
    ((along - o.half).max(0.0).hypot(up) - r).max(0.0)
}

/// The height of the ground: the level of the lowest storey that is not a basement.
pub(crate) fn ground(snapshot: &Snapshot) -> f64 {
    spatial::objects(snapshot, STOREY)
        .iter()
        .map(|s| spatial::storey_elevation(snapshot, s))
        .filter(|z| *z > -0.5)
        .fold(f64::MAX, f64::min)
        .min(0.0)
}

/// Checks the gas installation of `snapshot`.
#[must_use]
pub fn check(snapshot: &Snapshot) -> Report {
    let mut reading = read(snapshot);
    reading.check_rooms(snapshot);
    reading.check_terminals(snapshot);
    reading.check_gaps(snapshot);
    reading
        .report
        .findings
        .sort_by(|a, b| (a.issue, &a.name, a.element).cmp(&(b.issue, &b.name, b.element)));
    reading.report
}

/// A place on the wall of a room, in project coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct Seat {
    /// The storey.
    pub storey: ObjectId,
    /// The point on the inner face of the wall.
    pub at: P,
    /// The direction into the room.
    pub inward: P,
}

/// A flue to the outside.
#[derive(Debug, Clone, PartialEq)]
pub struct Flue {
    /// Where its terminal goes through the wall.
    pub seat: Seat,
    /// The height of its middle.
    pub z: f64,
    /// The thickness of the wall.
    pub thick: f64,
    /// The path of the pipe from the appliance to the terminal.
    pub path: Vec<P3>,
}

/// What is missing, with its places.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    /// Ventilation openings to the outside.
    pub vents: Vec<Seat>,
    /// Carbon monoxide detectors.
    pub detectors: Vec<Seat>,
    /// Flues of sealed appliances.
    pub flues: Vec<Flue>,
}

impl Plan {
    /// Whether nothing is to be added.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.vents.is_empty() && self.detectors.is_empty() && self.flues.is_empty()
    }
}

/// How far inside the wall face the terminal takes the pipe, in meters.
pub const TERMINAL_IN: f64 = 0.05;

/// Places for the ventilation openings, detectors and flues that are missing. An open flue goes
/// into a chimney, which is the work of a person.
#[must_use]
pub fn plan(snapshot: &Snapshot) -> Plan {
    let mut reading = read(snapshot);
    reading.check_rooms(snapshot);
    let openings = openings(snapshot);
    let lacks = |issue: Issue, id: ObjectId| {
        (reading.report.findings.iter()).any(|f| f.issue == issue && f.element == id)
    };
    let mut out = Plan::default();
    let mut done = BTreeSet::new();
    let mut taken: Vec<(ObjectId, P)> = Vec::new();
    for a in &reading.report.appliances {
        let (Some(floor), Some((room, _))) = (reading.floors.get(&a.storey), &a.room) else {
            continue;
        };
        let Some((_, boundary)) = floor.rooms.iter().find(|(r, _)| r.id == *room) else {
            continue;
        };
        let from = [a.at[0], a.at[1]];
        let things = fire_water::components(snapshot, a.storey);
        let mut places = places(floor, a.storey, boundary, from);
        places.retain(|(s, _)| {
            taken
                .iter()
                .all(|(storey, p)| *storey != a.storey || plan_distance(*p, s.at) > 0.4)
        });
        if let Some(port) = a.flue
            && a.kind == Kind::Sealed
            && lacks(Issue::Flue, a.id)
            && let Some(flue) = flue_to(port, &places, &openings)
        {
            taken.push((a.storey, flue.seat.at));
            places.retain(|(s, _)| plan_distance(flue.seat.at, s.at) > 0.5);
            out.flues.push(flue);
        }
        if !done.insert(*room) {
            continue;
        }
        let free = |s: &Seat, z: f64| {
            openings
                .iter()
                .all(|o| clear(o, [s.at[0], s.at[1], z], 0.1) > 0.05)
                && things.iter().all(|t| plan_distance(*t, s.at) > 0.25)
        };
        if lacks(Issue::Vent, *room)
            && let Some((seat, _)) =
                (places.iter()).find(|(s, b)| b.open && free(s, floor.level + VENT_AT))
        {
            taken.push((a.storey, seat.at));
            out.vents.push(seat.clone());
            let at = seat.at;
            places.retain(|(s, _)| plan_distance(at, s.at) > 0.4);
        }
        if lacks(Issue::Detector, *room)
            && let Some((seat, _)) = places
                .iter()
                .filter(|(s, _)| free(s, floor.level + DETECTOR_AT))
                .min_by(|(s, _), (t, _)| {
                    // Within one and a half and three meters, as near two as can be.
                    let off = |s: &Seat| (plan_distance(s.at, from) - 2.0).abs();
                    off(s).total_cmp(&off(t))
                })
        {
            taken.push((a.storey, seat.at));
            out.detectors.push(seat.clone());
        }
    }
    out
}

/// The height of the middle of a ventilation opening and of a detector, in meters.
pub const VENT_AT: f64 = 2.0;
/// The height of the middle of a detector, in meters.
pub const DETECTOR_AT: f64 = 1.9;

/// The places along the walls of a room with what lies behind them, the nearest to `from` first.
pub(crate) fn places(
    floor: &Floor,
    storey: ObjectId,
    boundary: &Boundary,
    from: P,
) -> Vec<(Seat, Behind)> {
    let mut out = Vec::new();
    for (a, b, inward) in edges(boundary) {
        let long = plan_distance(a, b);
        let u = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
        let foot = (from[0] - a[0]) * u[0] + (from[1] - a[1]) * u[1];
        let mut along = 0.2;
        // Straight behind the appliance, then in steps.
        let mut tried = vec![foot];
        while along <= long - 0.2 && tried.len() < 500 {
            tried.push(along);
            along += STEP;
        }
        for s in tried {
            if s < 0.15 || s > long - 0.15 {
                continue;
            }
            let at = [a[0] + u[0] * s, a[1] + u[1] * s];
            let seat = Seat { storey, at, inward };
            let behind = floor.behind(at, [-inward[0], -inward[1]]);
            out.push((seat, behind));
        }
    }
    out.sort_by(|x, y| plan_distance(x.0.at, from).total_cmp(&plan_distance(y.0.at, from)));
    out
}

/// The flue from `port` up and to the nearest place in an outer wall clear of the openings.
fn flue_to(port: P3, places: &[(Seat, Behind)], openings: &[Gap]) -> Option<Flue> {
    /// The radius of the pipe and how far it goes up before it bends.
    const RADIUS: f64 = 0.05;
    const UP: f64 = 0.15;
    let z = port[2] + UP;
    let (seat, behind) = places.iter().find(|(s, b)| {
        let p = [s.at[0], s.at[1], z];
        b.open
            && openings
                .iter()
                .all(|o| clear(o, p, RADIUS) >= FROM_OPENING + 0.02)
    })?;
    let n = seat.inward;
    let end = [
        seat.at[0] + n[0] * TERMINAL_IN,
        seat.at[1] + n[1] * TERMINAL_IN,
    ];
    // Along the wall first, then straight out.
    let off = (port[0] - end[0]) * n[0] + (port[1] - end[1]) * n[1];
    let corner = [end[0] + n[0] * off, end[1] + n[1] * off];
    let mut path = vec![port, [port[0], port[1], z]];
    if plan_distance([port[0], port[1]], corner) > 0.01 && off > 0.01 {
        path.push([corner[0], corner[1], z]);
    }
    path.push([end[0], end[1], z]);
    Some(Flue {
        seat: seat.clone(),
        z,
        thick: behind.thick,
        path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_keep_their_least_distance() {
        let x = [[0.0; 3], [2.0, 0.0, 0.0]];
        let crossing = segments(x, [[1.0, -1.0, 0.3], [1.0, 1.0, 0.3]]);
        assert!((crossing - 0.3).abs() < 1.0e-9);
        let beside = segments(x, [[0.5, 0.2, 0.0], [5.0, 0.2, 0.0]]);
        assert!((beside - 0.2).abs() < 1.0e-9);
        let beyond = segments(x, [[3.0, 0.0, 0.0], [5.0, 0.0, 0.0]]);
        assert!((beyond - 1.0).abs() < 1.0e-9);
    }
}
