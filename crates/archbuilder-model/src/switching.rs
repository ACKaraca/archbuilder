//! Which switch turns on which lamps, and where the missing switches go: beside the doors, on the
//! side that opens. Lamps with several switches are switched from each of them. The links are kept
//! with the electrical settings of the project (see [`crate::electric::Settings`]).

use std::collections::{BTreeMap, BTreeSet};

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::electric::{self, Settings};
use crate::family::def::Category;
use crate::family::loaded::{self, Component};
use crate::fire_water;
use crate::insert::{self, Kind};
use crate::room::Entry;
use crate::types::{COMPONENT, STOREY};
use crate::wall::Wall;
use crate::{phase, spatial};

type P = [f64; 2];

/// The height of a switch over the floor, in meters.
pub const HEIGHT: f64 = 1.1;
/// How far beside the opening of a door it is.
const BESIDE: f64 = 0.15;
/// Doors farther apart than this get a switch each, in meters.
const FAR_DOORS: f64 = 5.0;

/// A switch with what it turns on.
#[derive(Debug, Clone, PartialEq)]
pub struct Switch {
    /// The component.
    pub id: ObjectId,
    /// The lamps; empty while it turns nothing on.
    pub lamps: BTreeSet<ObjectId>,
    /// The letter of its lamps on its storey, the same for switches of the same lamps; empty
    /// while it turns nothing on.
    pub letter: String,
}

/// The switches and lamps of a storey.
#[derive(Debug, Clone, PartialEq)]
pub struct Storey {
    /// The storey.
    pub id: ObjectId,
    /// Its name.
    pub name: String,
    /// Its switches, in the order they were placed.
    pub switches: Vec<Switch>,
    /// Its lamps no switch turns on.
    pub dark: Vec<ObjectId>,
    /// The number of its lamps.
    pub lamps: usize,
}

/// `a`, `b` … `z`, `aa` …
fn letter(mut n: usize) -> String {
    let mut out = Vec::new();
    loop {
        out.push(char::from(b'a' + u8::try_from(n % 26).unwrap_or(0)));
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    out.iter().rev().collect()
}

/// Whether `component` is a switch.
#[must_use]
pub fn is_switch(snapshot: &Snapshot, component: &Component) -> bool {
    loaded::resolve(snapshot, component)
        .is_ok_and(|r| r.definition.header.category == Category::LightingDevice)
}

/// The switches and the lamps of `storey` with where they are.
fn devices(snapshot: &Snapshot, storey: ObjectId) -> [Vec<(ObjectId, P)>; 2] {
    let mut out = [Vec::new(), Vec::new()];
    for o in spatial::children(snapshot, COMPONENT, storey).iter() {
        let Some(c) = Component::of(o).filter(|_| !phase::is_demolished(snapshot, o.id)) else {
            continue;
        };
        if is_switch(snapshot, &c) {
            out[0].push((o.id, c.origin));
        } else if electric::is_lamp(snapshot, &c) && !is_escape(snapshot, &c) {
            out[1].push((o.id, c.origin));
        }
    }
    out
}

/// Whether a lamp is one of the escape lighting, which no switch turns off.
fn is_escape(snapshot: &Snapshot, component: &Component) -> bool {
    loaded::resolve(snapshot, component).is_ok_and(|r| {
        let kind = r.definition.header.ifc_type.to_ascii_uppercase();
        matches!(kind.as_str(), "SECURITYLIGHTING" | "EXITSIGN")
    })
}

/// The switches and lamps of `storey`.
#[must_use]
pub fn of_storey(snapshot: &Snapshot, storey: ObjectId) -> Storey {
    let settings = Settings::of(snapshot);
    let [switches, lamps] = devices(snapshot, storey);
    // A switch may turn on lamps of another storey, as in a stair.
    let there = |id: &ObjectId| {
        spatial::get(snapshot, *id).is_some() && !phase::is_demolished(snapshot, *id)
    };
    let mut groups: Vec<BTreeSet<ObjectId>> = Vec::new();
    let switches: Vec<Switch> = switches
        .into_iter()
        .map(|(id, _)| {
            let lamps: BTreeSet<ObjectId> = settings.lamps_of(id).filter(there).collect();
            let at = groups.iter().position(|g| *g == lamps);
            let at = at.unwrap_or(groups.len());
            let name = if lamps.is_empty() {
                String::new()
            } else {
                if at == groups.len() {
                    groups.push(lamps.clone());
                }
                letter(at)
            };
            Switch {
                id,
                lamps,
                letter: name,
            }
        })
        .collect();
    let lit = settings.switched();
    let name = spatial::get(snapshot, storey)
        .and_then(|o| crate::types::text(&o.values, 0).map(str::to_owned));
    Storey {
        id: storey,
        name: name.unwrap_or_default(),
        switches,
        lamps: lamps.len(),
        dark: lamps
            .into_iter()
            .map(|(id, _)| id)
            .filter(|id| !lit.contains(id))
            .collect(),
    }
}

/// The storeys that have switches or lamps.
#[must_use]
pub fn report(snapshot: &Snapshot) -> Vec<Storey> {
    spatial::objects(snapshot, STOREY)
        .iter()
        .map(|s| of_storey(snapshot, s.id))
        .filter(|s| s.lamps > 0 || !s.switches.is_empty())
        .collect()
}

/// The letters written at the switches and lamps of `storey`.
#[must_use]
pub fn letters(snapshot: &Snapshot, storey: ObjectId) -> BTreeMap<ObjectId, String> {
    let mut out: BTreeMap<ObjectId, String> = BTreeMap::new();
    let mut written: BTreeSet<(ObjectId, String)> = BTreeSet::new();
    for s in of_storey(snapshot, storey).switches {
        for id in s.lamps.iter().chain([&s.id]) {
            if !s.letter.is_empty() && written.insert((*id, s.letter.clone())) {
                out.entry(*id).or_default().push_str(&s.letter);
            }
        }
    }
    out
}

/// A switch to hang.
#[derive(Debug, Clone, PartialEq)]
pub struct Seat {
    /// Its storey.
    pub storey: ObjectId,
    /// The point on the wall.
    pub at: P,
    /// The direction into the room.
    pub inward: P,
    /// The lamps it turns on.
    pub lamps: Vec<ObjectId>,
}

/// What is missing for every lamp of a storey to have a switch.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    /// The switches to hang.
    pub seats: Vec<Seat>,
    /// The switches there are with the lamps they get.
    pub links: Vec<(ObjectId, Vec<ObjectId>)>,
    /// The rooms with lamps but no door to hang a switch at.
    pub left: Vec<ObjectId>,
}

/// The places beside the doors of `storey`, on both sides of their walls.
fn at_doors(snapshot: &Snapshot, storey: ObjectId) -> Vec<(P, P)> {
    let walls = spatial::walls(snapshot, storey);
    let mut out = Vec::new();
    for o in walls
        .iter()
        .filter(|o| !phase::is_demolished(snapshot, o.id))
    {
        let Some(wall) = Wall::of(snapshot, o) else {
            continue;
        };
        for (_, i) in insert::hosted(snapshot, o.id) {
            if i.kind != Kind::Door && i.sill > 0.1 {
                continue;
            }
            // First on the side of the handle.
            for side in [-i.hinge_direction(), i.hinge_direction()] {
                let at = i.distance + side * (i.width / 2.0 + BESIDE);
                let (p, t) = (wall.point_at(at), wall.tangent_at(at));
                for n in [[-t[1], t[0]], [t[1], -t[0]]] {
                    let half = wall.thickness / 2.0;
                    out.push(([p[0] + n[0] * half, p[1] + n[1] * half], n));
                }
            }
        }
    }
    out
}

fn apart(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The switches the lamps of `storey` that have none ask for, room by room.
#[must_use]
pub fn plan(snapshot: &Snapshot, storey: ObjectId) -> Plan {
    let mut out = Plan::default();
    let dark: BTreeSet<ObjectId> = of_storey(snapshot, storey).dark.into_iter().collect();
    if dark.is_empty() {
        return out;
    }
    let [switches, lamps] = devices(snapshot, storey);
    let doors = at_doors(snapshot, storey);
    for room in fire_water::rooms(snapshot, storey) {
        let boundary = room.footprint.boundary();
        let mine: Vec<ObjectId> = lamps
            .iter()
            .filter(|(id, at)| dark.contains(id) && boundary.contains(*at))
            .map(|(id, _)| *id)
            .collect();
        if mine.is_empty() {
            continue;
        }
        // A switch stands in the wall or a hair off it.
        let there: Vec<ObjectId> = switches
            .iter()
            .filter(|(_, at)| {
                boundary.contains(*at)
                    || [[0.1, 0.0], [-0.1, 0.0], [0.0, 0.1], [0.0, -0.1]]
                        .iter()
                        .any(|d| boundary.contains([at[0] + d[0], at[1] + d[1]]))
            })
            .map(|(id, _)| *id)
            .collect();
        if there.is_empty() {
            let seats = seats(&room, &doors);
            if seats.is_empty() {
                out.left.push(room.id);
            }
            out.seats.extend(seats.into_iter().map(|(at, inward)| Seat {
                storey,
                at,
                inward,
                lamps: mine.clone(),
            }));
        } else {
            out.links
                .extend(there.into_iter().map(|id| (id, mine.clone())));
        }
    }
    out
}

/// A place at the first door of `room` and at every other one far from those before.
fn seats(room: &Entry, doors: &[(P, P)]) -> Vec<(P, P)> {
    let boundary = room.footprint.boundary();
    let mut out: Vec<(P, P)> = Vec::new();
    for (p, n) in doors {
        let front = [p[0] + n[0] * 0.05, p[1] + n[1] * 0.05];
        // Not where another wall meets that of the door.
        let clear = [-0.06, 0.06]
            .iter()
            .all(|by| boundary.contains([front[0] - n[1] * by, front[1] + n[0] * by]));
        if clear && out.iter().all(|(q, _)| apart(*p, *q) > FAR_DOORS) {
            out.push((*p, *n));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_go_on_after_z() {
        let all = [0, 1, 25, 26, 27, 51, 52, 701, 702].map(letter);
        assert_eq!(all, ["a", "b", "z", "aa", "ab", "az", "ba", "zz", "aaa"]);
    }
}
