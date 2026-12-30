//! Low voltage: data and television outlets with their cabinets, wireless access points, and the
//! detectors, call points and sirens of a fire alarm. Where they go, which cabinet or panel each
//! belongs to, how much cable they take and what is left out.
//!
//! The distances follow EN 50173 (a cable of data is at most 90 m) and EN 54-14 (a smoke detector
//! covers 7.5 m around it, a heat detector 5.3 m, a call point lies within 30 m). Everything is
//! read from the model and nothing is kept; it is a help for the designer and never a statement
//! of compliance.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::family::loaded::{self, Component};
use crate::fire_water::{self, is_common};
use crate::floor::Boundary;
use crate::room::Entry;
use crate::types::{self, COMPONENT};
use crate::{names, spatial, travel};

type P = [f64; 2];

/// The longest cable from a cabinet to an outlet, in meters.
pub const LONGEST: f64 = 90.0;
/// How far a call point may be, in meters.
pub const CALL_REACH: f64 = 30.0;
/// How far a wireless access point reaches through the walls of a building, in meters.
const WIRELESS: f64 = 12.0;
/// The devices on one loop of an alarm panel.
const LOOP: usize = 126;
/// The ports of a switch.
const PORTS: usize = 24;
/// What is added to a cable for its bends and ends.
const SPARE: f64 = 1.1;
/// How far below the storey above cables run, in meters.
const TOP: f64 = 0.2;

/// A device by what it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// A data outlet.
    Data,
    /// A television outlet.
    Television,
    /// A wireless access point.
    Wireless,
    /// A camera or an intercom.
    Camera,
    /// The cabinet the data cables lead to.
    Cabinet,
    /// A smoke detector.
    Smoke,
    /// A heat detector.
    Heat,
    /// A call point.
    Call,
    /// A siren.
    Siren,
    /// The panel of the alarm.
    Panel,
}

impl Kind {
    /// The kind of a component by the type its family has in IFC.
    #[must_use]
    pub fn of(named: &str) -> Option<Self> {
        Some(match named.trim().to_ascii_uppercase().as_str() {
            "DATAOUTLET" => Self::Data,
            "AUDIOVISUALOUTLET" => Self::Television,
            "NETWORKAPPLIANCE" => Self::Wireless,
            "CAMERA" | "INTERCOM" => Self::Camera,
            "NETWORKHUB" => Self::Cabinet,
            "SMOKESENSOR" => Self::Smoke,
            "HEATSENSOR" => Self::Heat,
            "MANUALPULLBOX" => Self::Call,
            "SIREN" => Self::Siren,
            "ALARMPANEL" => Self::Panel,
            _ => return None,
        })
    }

    /// Whether it belongs to the fire alarm.
    #[must_use]
    pub const fn is_alarm(self) -> bool {
        matches!(
            self,
            Self::Smoke | Self::Heat | Self::Call | Self::Siren | Self::Panel
        )
    }

    /// Whether the cables lead to it.
    #[must_use]
    pub const fn is_center(self) -> bool {
        matches!(self, Self::Cabinet | Self::Panel)
    }
}

/// A device in the project.
#[derive(Debug, Clone, PartialEq)]
pub struct Device {
    /// The component.
    pub id: ObjectId,
    /// Its mark, else empty.
    pub name: String,
    /// What it does.
    pub kind: Kind,
    /// The storey it is on.
    pub storey: ObjectId,
    /// Where it is, in project coordinates.
    pub at: [f64; 3],
}

/// The devices of `storey` whose level is at `level`.
#[must_use]
pub fn devices(snapshot: &Snapshot, storey: ObjectId, level: f64) -> Vec<Device> {
    spatial::children(snapshot, COMPONENT, storey)
        .iter()
        .filter_map(|o| {
            let c = Component::of(o)?;
            let resolved = loaded::resolve(snapshot, &c).ok()?;
            Some(Device {
                id: o.id,
                name: c.name.clone(),
                kind: Kind::of(&resolved.definition.header.ifc_type)?,
                storey,
                at: [c.origin[0], c.origin[1], level + c.offset],
            })
        })
        .collect()
}

/// What a room is used for, as far as outlets and detectors go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Use {
    Wet,
    Kitchen,
    Garage,
    Living,
    Bedroom,
    Work,
    Common,
    Other,
}

pub(crate) fn use_of(room: &Entry) -> Use {
    const WORDS: [(Use, &[&str]); 6] = [
        (
            Use::Wet,
            &[
                "bath", "banyo", "wc", "toilet", "tuvalet", "shower", "dus", "lavabo",
            ],
        ),
        (Use::Kitchen, &["kitchen", "mutfak", "boiler", "kazan"]),
        (Use::Garage, &["garage", "garaj", "parking", "otopark"]),
        (Use::Living, &["living", "salon", "oturma", "lounge"]),
        (
            Use::Bedroom,
            &[
                "bedroom",
                "yatak",
                "cocuk",
                "child",
                "guest",
                "misafir",
                "hotel room",
            ],
        ),
        (
            Use::Work,
            &[
                "office",
                "ofis",
                "buro",
                "study",
                "calisma",
                "meeting",
                "toplanti",
                "class",
                "derslik",
                "sinif",
                "laborat",
                "consult",
                "muayene",
                "shop",
                "magaza",
                "dukkan",
                "reception",
                "resepsiyon",
            ],
        ),
    ];
    let name = names::plain(&room.room.name);
    WORDS
        .iter()
        .find(|(_, words)| words.iter().any(|w| name.contains(w)))
        .map_or_else(
            || {
                if is_common(room) {
                    Use::Common
                } else {
                    Use::Other
                }
            },
            |(use_, _)| *use_,
        )
}

/// The detector of a room, how far it covers in meters and how much, in square meters; `None`
/// for a wet room, which needs none.
fn detector(room: &Entry) -> Option<(Kind, f64, f64)> {
    match use_of(room) {
        Use::Wet => None,
        // Steam and fumes set off a detector of smoke.
        Use::Kitchen | Use::Garage => Some((Kind::Heat, 5.3, 30.0)),
        _ => Some((Kind::Smoke, 7.5, 60.0)),
    }
}

/// How many data and television outlets a room gets.
fn outlets(room: &Entry) -> (usize, usize) {
    let area = room.area().unwrap_or(0.0);
    let per = |each: f64| {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the outlets of a room, bounded"
        )]
        let n = (area / each).ceil().clamp(1.0, 60.0) as usize;
        n
    };
    match use_of(room) {
        Use::Living => (1, 1),
        Use::Bedroom => (1, 0),
        // One for each place to work.
        Use::Work => (per(10.0), 0),
        _ => (0, 0),
    }
}

/// What is wanted of a layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wanted {
    /// Data and television outlets with their cabinets.
    pub data: bool,
    /// Wireless access points.
    pub wireless: bool,
    /// The fire alarm.
    pub alarm: bool,
}

/// Where a new device goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seat {
    /// What it is.
    pub kind: Kind,
    /// The storey.
    pub storey: ObjectId,
    /// The point on the ceiling or the wall.
    pub at: P,
    /// The direction from the wall into the room; `None` under the ceiling.
    pub inward: Option<P>,
}

/// The new devices of one storey; what it has already stays, and a kind it has is not added.
fn seats_of(snapshot: &Snapshot, storey: ObjectId, level: f64, wanted: Wanted) -> Vec<Seat> {
    let rooms = fire_water::rooms(snapshot, storey);
    let there = devices(snapshot, storey, level);
    let has = |kinds: &[Kind]| there.iter().any(|d| kinds.contains(&d.kind));
    let mut hanging = fire_water::components(snapshot, storey);
    let mut taken = fire_water::taken(snapshot, storey);
    let mut out = Vec::new();
    let mut hang = |out: &mut Vec<Seat>, kind: Kind, boundary: &Boundary, at: P, line: P| {
        let at = fire_water::beside(boundary, &hanging, at, line);
        hanging.push(at);
        out.push(Seat {
            kind,
            storey,
            at,
            inward: None,
        });
    };
    if wanted.alarm && !has(&[Kind::Smoke, Kind::Heat]) {
        for room in &rooms {
            let Some((kind, reach, area)) = detector(room) else {
                continue;
            };
            let boundary = room.footprint.boundary();
            let (s, c) = fire_water::longest_edge(&room.footprint.polygon).sin_cos();
            for at in fire_water::spread(&boundary, reach * std::f64::consts::SQRT_2, area) {
                hang(&mut out, kind, &boundary, at, [c, s]);
            }
        }
    }
    if wanted.wireless && !has(&[Kind::Wireless]) {
        for (i, at) in wireless(&rooms) {
            if let Some(room) = rooms.get(i) {
                let (s, c) = fire_water::longest_edge(&room.footprint.polygon).sin_cos();
                hang(
                    &mut out,
                    Kind::Wireless,
                    &room.footprint.boundary(),
                    at,
                    [c, s],
                );
            }
        }
    }
    if wanted.alarm && !has(&[Kind::Call]) {
        for (at, inward) in fire_water::within_reach(snapshot, storey, CALL_REACH) {
            // The siren hangs over the call point.
            for kind in [Kind::Call, Kind::Siren] {
                out.push(Seat {
                    kind,
                    storey,
                    at,
                    inward: Some(inward),
                });
            }
            taken.push((at, 0.0));
        }
    }
    if wanted.data && !has(&[Kind::Data, Kind::Television]) {
        for room in &rooms {
            let (data, television) = outlets(room);
            let count = data + television;
            if count == 0 {
                continue;
            }
            for (k, (at, inward)) in along_walls(room, &taken, count).into_iter().enumerate() {
                out.push(Seat {
                    kind: if k < data {
                        Kind::Data
                    } else {
                        Kind::Television
                    },
                    storey,
                    at,
                    inward: Some(inward),
                });
            }
        }
    }
    out
}

/// `count` places evenly spread along the walls of `room`, clear of doors, windows and what
/// hangs there; fewer when there is no more room.
fn along_walls(room: &Entry, taken: &[(P, f64)], count: usize) -> Vec<(P, P)> {
    const STEP: f64 = 0.3;
    let boundary = room.footprint.boundary();
    let ring = &room.footprint.polygon;
    let mut free = Vec::new();
    for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        let d = [b[0] - a[0], b[1] - a[1]];
        let long = d[0].hypot(d[1]);
        let mut inward = [-d[1] / long.max(1.0e-9), d[0] / long.max(1.0e-9)];
        let mut s = STEP;
        while s < long - STEP / 2.0 {
            let p = [a[0] + d[0] / long * s, a[1] + d[1] / long * s];
            if !boundary.contains([p[0] + inward[0] * 0.05, p[1] + inward[1] * 0.05]) {
                inward = [-inward[0], -inward[1]];
            }
            let clear = |(q, half): &(P, f64)| (q[0] - p[0]).hypot(q[1] - p[1]) > half + 0.2;
            if taken.iter().all(clear) {
                free.push((p, inward));
            }
            s += STEP;
        }
    }
    let n = count.min(free.len());
    (0..n)
        .filter_map(|i| free.get((2 * i + 1) * free.len() / (2 * n)).copied())
        .collect()
}

/// The rooms that get an access point so that no part of any lies farther than one reaches, each
/// with the place in it.
fn wireless(rooms: &[Entry]) -> Vec<(usize, P)> {
    let middles: Vec<(usize, P)> = rooms
        .iter()
        .enumerate()
        .filter(|(_, r)| use_of(r) != Use::Wet)
        .filter_map(|(i, r)| Some((i, crate::room::pole_of(&r.footprint.loops())?)))
        .collect();
    let near = |a: P, b: P| (a[0] - b[0]).hypot(a[1] - b[1]) <= WIRELESS;
    let mut left: Vec<P> = rooms
        .iter()
        .flat_map(|r| fire_water::uncovered(&r.footprint.boundary(), 0.0, &[]).0)
        .step_by(5)
        .collect();
    let mut out = Vec::new();
    while !left.is_empty() {
        let best = middles
            .iter()
            .map(|(i, at)| (left.iter().filter(|p| near(**p, *at)).count(), *i, *at))
            .filter(|b| b.0 > 0)
            .reduce(|a, b| if b.0 > a.0 { b } else { a });
        let Some((_, i, at)) = best else {
            break;
        };
        out.push((i, at));
        left.retain(|p| !near(*p, at));
    }
    out
}

/// Where a cabinet or panel goes on `storey`: a technical room, a store or a hall, near `to`.
fn center(snapshot: &Snapshot, storey: ObjectId, to: P, extra: &[Seat]) -> Option<(P, P)> {
    const WORDS: [&str; 6] = [
        "technical",
        "teknik",
        "storage",
        "depo",
        "server",
        "elektrik",
    ];
    let rooms = fire_water::rooms(snapshot, storey);
    let mut taken = fire_water::taken(snapshot, storey);
    let new = extra
        .iter()
        .filter(|s| s.storey == storey && s.inward.is_some());
    taken.extend(new.map(|s| (s.at, 0.0)));
    let rank = |r: &Entry| {
        let name = names::fold(&r.room.name);
        if WORDS.iter().any(|w| name.contains(w)) {
            0
        } else if is_common(r) {
            1
        } else if use_of(r) == Use::Wet {
            3
        } else {
            2
        }
    };
    rooms
        .iter()
        .flat_map(|r| {
            let rank = rank(r);
            fire_water::wall_places(r, &taken)
                .into_iter()
                .map(move |p| (rank, p))
        })
        .min_by(|(i, a), (j, b)| {
            let far = |p: &(P, P)| (p.0[0] - to[0]).hypot(p.0[1] - to[1]);
            i.cmp(j).then(far(a).total_cmp(&far(b)))
        })
        .map(|(_, p)| p)
}

/// The middle of `points`.
fn middle(points: impl Iterator<Item = P>) -> P {
    let (sum, n) = points.fold(([0.0; 2], 0.0), |(s, n), p| {
        ([s[0] + p[0], s[1] + p[1]], n + 1.0)
    });
    [sum[0] / f64::max(n, 1.0), sum[1] / f64::max(n, 1.0)]
}

/// Where new devices go on `storeys` of `building`, all of them when empty. A storey gets a data
/// cabinet of its own when the building has more outlets than a switch has ports or a cable from
/// the lowest one would be too long; the alarm panel stands near the way out.
#[must_use]
pub fn seats(
    snapshot: &Snapshot,
    building: ObjectId,
    storeys: &[ObjectId],
    wanted: Wanted,
) -> Vec<Seat> {
    let all: Vec<(ObjectId, f64)> = spatial::storeys(snapshot, building)
        .iter()
        .map(|s| (s.storey.id, s.elevation()))
        .collect();
    let asked = all
        .iter()
        .filter(|(id, _)| storeys.is_empty() || storeys.contains(id));
    let mut out: Vec<Seat> = asked
        .flat_map(|(id, level)| seats_of(snapshot, *id, *level, wanted))
        .collect();
    let there: Vec<Device> = all
        .iter()
        .flat_map(|(id, level)| devices(snapshot, *id, *level))
        .collect();
    let wired = |s: &Seat| !s.kind.is_alarm() && !s.kind.is_center();
    let new: Vec<Seat> = out.iter().copied().filter(wired).collect();
    if !new.is_empty() && !there.iter().any(|d| d.kind == Kind::Cabinet) {
        let mut floors: Vec<(ObjectId, f64)> = all.clone();
        floors.retain(|(id, _)| new.iter().any(|s| s.storey == *id));
        let height = floors
            .first()
            .zip(floors.last())
            .map_or(0.0, |(a, b)| b.1 - a.1);
        let span = |k: usize| {
            let values = new.iter().map(|s| s.at[k]);
            values.clone().fold(f64::NEG_INFINITY, f64::max) - values.fold(f64::INFINITY, f64::min)
        };
        let far = (span(0) + span(1)) / 2.0 + height + 6.0;
        if far * SPARE <= LONGEST && new.len() <= PORTS * 2 {
            floors.truncate(1);
        }
        for (id, _) in floors {
            let to = middle(new.iter().filter(|s| s.storey == id).map(|s| s.at));
            out.extend(center(snapshot, id, to, &out).map(|(at, inward)| Seat {
                kind: Kind::Cabinet,
                storey: id,
                at,
                inward: Some(inward),
            }));
        }
    }
    let alarmed = out.iter().any(|s| s.kind.is_alarm());
    if alarmed && !there.iter().any(|d| d.kind == Kind::Panel) {
        let ground = all.iter().find(|(id, _)| travel::opens_out(snapshot, *id));
        if let Some((id, _)) = ground.or(all.first()) {
            let to = travel::exits(snapshot, *id)
                .first()
                .copied()
                .unwrap_or_default();
            out.extend(center(snapshot, *id, to, &out).map(|(at, inward)| Seat {
                kind: Kind::Panel,
                storey: *id,
                at,
                inward: Some(inward),
            }));
        }
    }
    out
}

/// What leads to one cabinet or alarm panel.
#[derive(Debug, Clone, PartialEq)]
pub struct Center {
    /// The cabinet or panel.
    pub id: ObjectId,
    /// Its mark, else the name of its storey.
    pub name: String,
    /// Whether it is an alarm panel.
    pub alarm: bool,
    /// The devices by kind.
    pub devices: BTreeMap<Kind, usize>,
    /// The switches of 24 ports, or the loops of the alarm.
    pub units: usize,
    /// The cable, in meters.
    pub cable: f64,
    /// The longest cable to one device, in meters; 0 for an alarm, which is a loop.
    pub longest: f64,
}

/// What is wrong.
#[derive(Debug, Clone, PartialEq)]
pub enum Finding {
    /// The detectors of a room leave out this share of it.
    Uncovered(ObjectId, String, f64),
    /// The data cable to an outlet is longer than 90 m.
    Long(ObjectId, String, f64),
    /// The room lies farther than 30 m from a call point.
    Far(ObjectId, String),
    /// The devices of the building have no cabinet or no panel to lead to.
    NoCenter(ObjectId, String, bool),
}

/// The low voltage of the project.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    /// The cabinets and panels.
    pub centers: Vec<Center>,
    /// What is wrong.
    pub findings: Vec<Finding>,
    /// Whether the project has rooms.
    pub rooms: bool,
}

/// The way of a cable between two devices: up to the ceiling, along the walls and down.
fn cable(a: [f64; 3], b: [f64; 3], top: f64) -> f64 {
    let plan = (a[0] - b[0]).abs() + (a[1] - b[1]).abs();
    // Each goes up to the ceiling of its storey; the storeys between them are in the difference.
    let up = (top - a[2]).max(0.0) + (top - b[2]).abs();
    (plan + up) * SPARE
}

/// The loop from `from` through all `points` and back, always on to the nearest one left.
pub(crate) fn loop_of(from: [f64; 3], mut points: Vec<[f64; 3]>) -> Vec<[f64; 3]> {
    let mut at = from;
    let mut out = vec![from];
    while let Some((i, _)) = points
        .iter()
        .enumerate()
        .map(|(i, p)| (i, far(at, *p)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
    {
        at = points.swap_remove(i);
        out.push(at);
    }
    out.push(from);
    out
}

/// The way between two points along the axes.
fn far(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).abs()).sum()
}

/// The length of the cable of the loop from `from` through all `points`.
fn loop_length(from: [f64; 3], points: Vec<[f64; 3]>) -> f64 {
    let way = loop_of(from, points);
    way.iter()
        .zip(way.iter().skip(1))
        .map(|(a, b)| far(*a, *b))
        .sum::<f64>()
        * SPARE
}

/// The cabinets, or the alarm panels, each with the devices whose cable to it is the shortest and
/// the length of that cable. Each device comes with how high the cables of its storey run.
fn led(all: &[(Device, f64)], alarm: bool) -> Vec<(&Device, Vec<(&Device, f64)>)> {
    let (centers, ends): (Vec<_>, Vec<_>) = all
        .iter()
        .filter(|(d, _)| d.kind.is_alarm() == alarm)
        .partition(|(d, _)| d.kind.is_center());
    let mut out: Vec<(&Device, Vec<(&Device, f64)>)> =
        centers.iter().map(|(c, _)| (c, Vec::new())).collect();
    for (device, top) in ends {
        let best = out
            .iter_mut()
            .map(|(c, list)| (cable(device.at, c.at, *top), list))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((long, list)) = best {
            list.push((device, long));
        }
    }
    out
}

/// The devices of `building`, each with how high the cables of its storey run.
fn of_building(snapshot: &Snapshot, building: ObjectId) -> Vec<(Device, f64)> {
    let storeys = spatial::storeys(snapshot, building);
    storeys
        .iter()
        .flat_map(|s| {
            let level = s.elevation();
            let top = level + spatial::default_wall_height(snapshot, &s.storey) - TOP;
            devices(snapshot, s.storey.id, level)
                .into_iter()
                .map(move |d| (d, top))
        })
        .collect()
}

/// Every cabinet and alarm panel of the project with the devices that lead to it.
#[must_use]
pub fn leads(snapshot: &Snapshot) -> Vec<(Device, Vec<Device>)> {
    let mut out = Vec::new();
    for building in spatial::buildings(snapshot) {
        let all = of_building(snapshot, building.id);
        for alarm in [false, true] {
            out.extend(led(&all, alarm).into_iter().map(|(center, list)| {
                let list = list.into_iter().map(|(d, _)| d.clone()).collect();
                (center.clone(), list)
            }));
        }
    }
    out
}

/// The low voltage of the project.
#[must_use]
pub fn report(snapshot: &Snapshot) -> Report {
    let mut out = Report::default();
    for building in spatial::buildings(snapshot) {
        let storeys = spatial::storeys(snapshot, building.id);
        let all = of_building(snapshot, building.id);
        for s in &storeys {
            let id = s.storey.id;
            let rooms = fire_water::rooms(snapshot, id);
            out.rooms |= !rooms.is_empty();
            let here = all.iter().map(|(d, _)| d).filter(|d| d.storey == id);
            let here: Vec<&Device> = here.collect();
            covered(snapshot, id, &rooms, &here, &mut out.findings);
        }
        let storey_name = |id: ObjectId| {
            let found = storeys.iter().find(|s| s.storey.id == id);
            found
                .and_then(|s| types::text(&s.storey.values, types::storey::NAME))
                .unwrap_or_default()
                .to_owned()
        };
        for alarm in [false, true] {
            let led = led(&all, alarm);
            if led.is_empty() {
                let mut ends = all.iter().filter(|(d, _)| d.kind.is_alarm() == alarm);
                if let Some((first, _)) = ends.next() {
                    let name = types::text(&building.values, types::building::NAME);
                    let name = name.unwrap_or_default().to_owned();
                    out.findings.push(Finding::NoCenter(first.id, name, alarm));
                }
                continue;
            }
            for (device, long) in led.iter().flat_map(|(_, list)| list) {
                if !alarm && *long > LONGEST {
                    let name = storey_name(device.storey);
                    out.findings.push(Finding::Long(device.id, name, *long));
                }
            }
            for (center, list) in led {
                let mut kinds: BTreeMap<Kind, usize> = BTreeMap::new();
                for (d, _) in &list {
                    *kinds.entry(d.kind).or_default() += 1;
                }
                let name = if center.name.is_empty() {
                    storey_name(center.storey)
                } else {
                    center.name.clone()
                };
                out.centers.push(Center {
                    id: center.id,
                    name,
                    alarm,
                    devices: kinds,
                    units: list.len().div_ceil(if alarm { LOOP } else { PORTS }),
                    cable: if alarm {
                        loop_length(center.at, list.iter().map(|(d, _)| d.at).collect())
                    } else {
                        list.iter().map(|(_, long)| long).sum()
                    },
                    longest: if alarm {
                        0.0
                    } else {
                        list.iter().map(|(_, long)| *long).fold(0.0, f64::max)
                    },
                });
            }
        }
    }
    out
}

/// The rooms of a storey with detectors that these leave out, and those far from its call points.
fn covered(
    snapshot: &Snapshot,
    storey: ObjectId,
    rooms: &[Entry],
    here: &[&Device],
    out: &mut Vec<Finding>,
) {
    let of = |kinds: &[Kind]| -> Vec<P> {
        let some = here.iter().filter(|d| kinds.contains(&d.kind));
        some.map(|d| [d.at[0], d.at[1]]).collect()
    };
    let detectors = of(&[Kind::Smoke, Kind::Heat]);
    if !detectors.is_empty() {
        for room in rooms {
            let Some((_, reach, _)) = detector(room) else {
                continue;
            };
            let boundary = room.footprint.boundary();
            let inside: Vec<P> = detectors
                .iter()
                .copied()
                .filter(|p| boundary.contains(*p))
                .collect();
            // Half a meter more: a detector moves aside for a lamp.
            let (open, count) = fire_water::uncovered(&boundary, reach + 0.5, &inside);
            #[expect(clippy::cast_precision_loss, reason = "a count of points")]
            let open = open.len() as f64 / count.max(1) as f64;
            if open > 0.02 {
                let name = room.room.name.clone();
                out.push(Finding::Uncovered(room.id, name, open));
            }
        }
    }
    let calls = of(&[Kind::Call]);
    if !calls.is_empty() {
        let boundaries: Vec<Boundary> = rooms.iter().map(|r| r.footprint.boundary()).collect();
        let far = travel::farthest(snapshot, storey, 0.6, &boundaries, &calls);
        for (room, far) in rooms.iter().zip(far) {
            if far.is_some_and(|f| f > CALL_REACH + 1.0) {
                out.push(Finding::Far(room.id, room.room.name.clone()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cables_go_up_along_and_down() {
        // 4 and 3 m in plan, 2.5 m up from the outlet and 1.5 m down to the cabinet.
        let long = cable([0.0, 0.0, 0.3], [4.0, 3.0, 1.3], 2.8);
        assert!((long - 11.0 * SPARE).abs() < 1e-9, "{long}");
        let around = loop_length(
            [0.0; 3],
            vec![[5.0, 0.0, 0.0], [5.0, 5.0, 0.0], [0.0, 5.0, 0.0]],
        );
        assert!((around - 20.0 * SPARE).abs() < 1e-9);
    }
}
