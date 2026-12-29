//! Getting out of a building in a fire: the whole way from every room over the stairs to a door
//! to the outside, the people that pass each door and stair with the width they need, how many
//! exits a storey has, and the fire zones with the walls and doors between them.
//!
//! The rules are numbers the caller gives; the defaults are common ones and not those of a
//! country. The results are a help for the designer and never a statement of compliance.

use std::collections::BTreeMap;
use std::sync::Arc;

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot, Value};

use crate::insert::{self, Kind};
use crate::pressure::name_of;
use crate::travel::{self, Field, Ground};
use crate::wall::Wall;
use crate::{loads, room, spatial, types};

type P = [f64; 2];

/// The range of a fire resistance, in minutes.
pub const RATING_RANGE: (i64, i64) = (0, 360);
/// The distance between two places of a wall that are looked at, in meters.
const STEP: f64 = 0.25;

/// What the check asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rules {
    /// The clear width that a way is looked for with, in meters.
    pub way_width: f64,
    /// The longest way from a room to a door to the outside, stairs included, in meters.
    pub way: f64,
    /// The area of one person in a room that does not say its people, in square meters.
    pub person_area: f64,
    /// The width of a door for each person, in meters.
    pub door_each: f64,
    /// The width of a stair for each person, in meters.
    pub stair_each: f64,
    /// The least width of an exit door, in meters.
    pub door: f64,
    /// The least width of a stair, in meters.
    pub stair: f64,
    /// A storey with more people needs two exits.
    pub one_exit: f64,
    /// The largest area of a fire zone, in square meters.
    pub zone_area: f64,
    /// How long a wall between two fire zones withstands a fire, in minutes.
    pub wall_rating: i64,
    /// How long a door or window in it does, in minutes.
    pub door_rating: i64,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            way_width: travel::DEFAULT_WIDTH,
            way: 45.0,
            person_area: 10.0,
            door_each: 0.005,
            stair_each: 0.008,
            door: 0.8,
            stair: 1.2,
            one_exit: 50.0,
            zone_area: 1500.0,
            wall_rating: 60,
            door_rating: 30,
        }
    }
}

/// The way out of one room.
#[derive(Debug, Clone, PartialEq)]
pub struct RoomWay {
    /// The room.
    pub room: ObjectId,
    /// Its number and name.
    pub name: String,
    /// The people in it.
    pub people: f64,
    /// The way from its farthest point to a door to the outside, in meters; `None` without one.
    pub length: Option<f64>,
    /// Whether the way is missing or too long.
    pub over: bool,
}

/// A door to the outside or a stair on the way to one.
#[derive(Debug, Clone, PartialEq)]
pub struct Exit {
    /// The door, opening or stair.
    pub object: ObjectId,
    /// Its name.
    pub name: String,
    /// Whether it is a stair.
    pub stair: bool,
    /// The people that pass it, of the storey that sends the most.
    pub people: f64,
    /// Its width in meters.
    pub width: f64,
    /// The width the people need, in meters.
    pub needed: f64,
}

/// The exits of a storey.
#[derive(Debug, Clone, PartialEq)]
pub struct StoreyExits {
    /// The storey.
    pub storey: ObjectId,
    /// Its name.
    pub name: String,
    /// The people on it.
    pub people: f64,
    /// The doors to the outside or the stairs one can leave it by.
    pub exits: usize,
    /// How many it needs.
    pub needed: usize,
}

/// A fire zone.
#[derive(Debug, Clone, PartialEq)]
pub struct Zone {
    /// Its name.
    pub name: String,
    /// The area of its rooms in square meters.
    pub area: f64,
    /// The people in them.
    pub people: f64,
    /// The rooms.
    pub rooms: Vec<ObjectId>,
}

/// A wall, door or window between two fire zones that does not hold the fire long enough.
#[derive(Debug, Clone, PartialEq)]
pub struct Gap {
    /// The wall, door, window or opening.
    pub object: ObjectId,
    /// Its name.
    pub name: String,
    /// The zones on its sides.
    pub zones: [String; 2],
    /// Its fire resistance in minutes; `None` when it does not say.
    pub rating: Option<i64>,
    /// What is asked for; `None` for an opening, which holds nothing.
    pub needed: Option<i64>,
}

/// Everything the check finds in a building.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    /// The rooms, the longest way first.
    pub rooms: Vec<RoomWay>,
    /// The doors and stairs that people pass, the narrowest for them first.
    pub exits: Vec<Exit>,
    /// The storeys with rooms, from below.
    pub storeys: Vec<StoreyExits>,
    /// The fire zones, by name.
    pub zones: Vec<Zone>,
    /// What lies between two zones and does not hold.
    pub gaps: Vec<Gap>,
}

/// A place one leaves a storey by.
struct Target {
    object: ObjectId,
    at: P,
    width: f64,
    /// The way that is left from there, in meters.
    left: f64,
    /// The storey a stair leads to and where one steps off; `None` for a door to the outside.
    on: Option<(usize, P)>,
}

/// The ways on one storey.
struct Floor {
    ground: Arc<Ground>,
    field: Field,
    targets: Vec<Target>,
}

impl Floor {
    fn new(snapshot: &Snapshot, storey: ObjectId, width: f64, targets: Vec<Target>) -> Self {
        let ground = travel::ground(snapshot, storey, width);
        let ends: Vec<(P, f64)> = targets.iter().map(|t| (t.at, t.left)).collect();
        let field = ground.field_from(&ends);
        Self {
            ground,
            field,
            targets,
        }
    }

    /// How far it is from `p` to the outside, and the target the way goes to.
    fn leave(&self, p: P) -> Option<(f64, &Target)> {
        let (far, target) = self.field.at(self.ground.near(p)?)?;
        Some((far, self.targets.get(target)?))
    }
}

/// The floors of a building with the way out of each; `None` where nothing leads out.
fn floors(snapshot: &Snapshot, storeys: &[spatial::StoreyLevel], width: f64) -> Vec<Option<Floor>> {
    let mut out: Vec<Option<Floor>> = storeys.iter().map(|_| None).collect();
    let Some(ground) = storeys
        .iter()
        .position(|s| travel::opens_out(snapshot, s.storey.id))
    else {
        return out;
    };
    let level_at = |level: Option<ObjectId>| {
        let level = level?;
        storeys
            .iter()
            .position(|s| s.level.as_ref().is_some_and(|l| l.id == level))
    };
    // From the ground storey up, then down from it: a stair counts where the storey at its other
    // end is known already.
    let order = (ground..storeys.len()).chain((0..ground).rev());
    for k in order {
        let Some(storey) = storeys.get(k).map(|s| s.storey.id) else {
            continue;
        };
        let targets: Vec<Target> = if k == ground {
            travel::doors_out(snapshot, storey)
                .into_iter()
                .map(|(object, width, at)| Target {
                    object,
                    at,
                    width,
                    left: 0.0,
                    on: None,
                })
                .collect()
        } else {
            travel::stairs(snapshot, storey)
                .into_iter()
                // Above the ground one goes down the stairs that arrive, below it up the others.
                .filter(|(_, arrives)| *arrives == (k > ground))
                .filter_map(|(placed, arrives)| {
                    let layout = placed.layout.as_ref().ok()?;
                    let to = if arrives {
                        let owner = spatial::get(snapshot, placed.id)?.header.owner?;
                        storeys.iter().position(|s| s.storey.id == owner)?
                    } else {
                        level_at(placed.top_level)?
                    };
                    let off = travel::stair_end(layout, !arrives);
                    let (rest, _) = out.get(to)?.as_ref()?.leave(off)?;
                    Some(Target {
                        object: placed.id,
                        at: travel::stair_end(layout, arrives),
                        width: layout.stair.width,
                        left: layout.walking_length().hypot(layout.height) + rest,
                        on: Some((to, off)),
                    })
                })
                .collect()
        };
        if !targets.is_empty()
            && let Some(slot) = out.get_mut(k)
        {
            *slot = Some(Floor::new(snapshot, storey, width, targets));
        }
    }
    out
}

/// The people of `entry`: what the use of the room says, else one for each part of its area.
fn people(spaces: &BTreeMap<ObjectId, i64>, entry: &room::Entry, rules: &Rules) -> f64 {
    #[expect(clippy::cast_precision_loss, reason = "a number of people")]
    let said = spaces.get(&entry.id).map(|n| *n as f64);
    let area = entry.area().unwrap_or(0.0);
    said.unwrap_or_else(|| (area / rules.person_area.max(0.1)).ceil())
}

/// The check of `building`.
#[must_use]
pub fn report(snapshot: &Snapshot, building: ObjectId, rules: &Rules) -> Report {
    let storeys = spatial::storeys(snapshot, building);
    let floors = floors(snapshot, &storeys, rules.way_width);
    let spaces: BTreeMap<ObjectId, i64> = loads::spaces(snapshot)
        .into_iter()
        .filter_map(|(room, (_, space))| Some((room, space.people?)))
        .collect();
    let mut out = Report::default();
    // The people that pass each door and stair, by the storey they come from.
    let mut passing: BTreeMap<ObjectId, (f64, bool, BTreeMap<usize, f64>)> = BTreeMap::new();
    let mut zones: BTreeMap<String, Zone> = BTreeMap::new();
    for (k, level) in storeys.iter().enumerate() {
        let storey = level.storey.id;
        let entries = travel::rooms(snapshot, storey);
        let floor = floors.get(k).and_then(Option::as_ref);
        for target in floor.into_iter().flat_map(|f| &f.targets) {
            passing
                .entry(target.object)
                .or_insert_with(|| (target.width, target.on.is_some(), BTreeMap::new()));
        }
        let mut on_storey = 0.0;
        for entry in &entries {
            let people = people(&spaces, entry, rules);
            on_storey += people;
            let boundary = entry.footprint.boundary();
            let farthest = floor.and_then(|f| {
                f.ground
                    .inside(&boundary)
                    .filter_map(|i| f.field.at(i))
                    .max_by(|a, b| a.0.total_cmp(&b.0))
            });
            let mut way = farthest.and_then(|(_, t)| floor?.targets.get(t));
            // Along the stairs down to the door; at most once over every storey.
            for _ in 0..storeys.len() {
                let Some(target) = way else {
                    break;
                };
                if let Some((.., from)) = passing.get_mut(&target.object) {
                    *from.entry(k).or_default() += people;
                }
                way = target
                    .on
                    .and_then(|(to, p)| Some(floors.get(to)?.as_ref()?.leave(p)?.1));
            }
            let number = entry.room.number.as_deref().unwrap_or_default();
            let length = farthest.map(|(far, _)| far);
            out.rooms.push(RoomWay {
                room: entry.id,
                name: format!("{number} {}", entry.room.name).trim().to_owned(),
                people,
                length,
                over: length.is_none_or(|l| l > rules.way),
            });
            if let Some(name) = zone_of(snapshot, entry.id) {
                let zone = zones.entry(name.clone()).or_insert_with(|| Zone {
                    name,
                    area: 0.0,
                    people: 0.0,
                    rooms: Vec::new(),
                });
                zone.area += entry.area().unwrap_or(0.0);
                zone.people += people;
                zone.rooms.push(entry.id);
            }
        }
        if !entries.is_empty() {
            out.storeys.push(StoreyExits {
                storey,
                name: types::text(&level.storey.values, 0)
                    .unwrap_or_default()
                    .to_owned(),
                people: on_storey,
                exits: floor.map_or(0, |f| f.targets.len()),
                needed: 1 + usize::from(on_storey > rules.one_exit),
            });
        }
        gaps(snapshot, storey, &entries, rules, &mut out.gaps);
    }
    out.exits = passing
        .into_iter()
        .map(|(object, (width, stair, from))| {
            // Storeys are left one after the other: the fullest one counts.
            let people = from.into_values().fold(0.0, f64::max);
            let (each, least) = if stair {
                (rules.stair_each, rules.stair)
            } else {
                (rules.door_each, rules.door)
            };
            Exit {
                object,
                name: name_of(snapshot, object),
                stair,
                people,
                width,
                needed: (people * each).max(least),
            }
        })
        .collect();
    let spare = |e: &Exit| e.width - e.needed;
    out.exits.sort_by(|a, b| spare(a).total_cmp(&spare(b)));
    let length = |r: &RoomWay| r.length.unwrap_or(f64::INFINITY);
    out.rooms.sort_by(|a, b| length(b).total_cmp(&length(a)));
    out.zones = zones.into_values().collect();
    out
}

/// The fire zone of the room `id`.
fn zone_of(snapshot: &Snapshot, id: ObjectId) -> Option<String> {
    let object = spatial::get(snapshot, id)?;
    types::text(&object.values, types::room::FIRE_ZONE)
        .map(str::trim)
        .filter(|z| !z.is_empty())
        .map(str::to_owned)
}

/// The fire resistance a wall, door or window says, in minutes.
#[must_use]
pub fn rating(object: &Object, slot: usize) -> Option<i64> {
    match object.values.get(slot) {
        Some(Some(Value::I64(n))) => Some(*n),
        _ => None,
    }
}

/// The walls, doors and windows of `storey` between two zones that do not hold long enough.
fn gaps(
    snapshot: &Snapshot,
    storey: ObjectId,
    entries: &[room::Entry],
    rules: &Rules,
    out: &mut Vec<Gap>,
) {
    let rooms: Vec<_> = entries
        .iter()
        .filter_map(|e| Some((e.footprint.boundary(), zone_of(snapshot, e.id)?)))
        .collect();
    if rooms.is_empty() {
        return;
    }
    let zone_at = |p: P| {
        rooms
            .iter()
            .find(|(b, _)| b.contains(p))
            .map(|(_, zone)| zone)
    };
    for object in spatial::walls(snapshot, storey) {
        let Some(wall) = Wall::of(snapshot, &object) else {
            continue;
        };
        // The zones on both sides of the wall at a distance along it, when they differ.
        let across = |at: f64| -> Option<[String; 2]> {
            let (p, a, b) = (
                wall.point_at(at),
                wall.point_at(at - 0.01),
                wall.point_at(at + 0.01),
            );
            let length = (b[0] - a[0]).hypot(b[1] - a[1]).max(1.0e-9);
            let n = [(a[1] - b[1]) / length, (b[0] - a[0]) / length];
            let by = wall.thickness / 2.0 + 0.1;
            let side = |d: f64| zone_at([p[0] + n[0] * d, p[1] + n[1] * d]);
            let (one, other) = (side(by)?, side(-by)?);
            (one != other).then(|| [one.clone(), other.clone()])
        };
        let length = wall.length();
        let mut places = std::iter::successors(Some(STEP / 2.0), |at| Some(at + STEP));
        let zones = places
            .by_ref()
            .take_while(|at| *at < length)
            .find_map(&across);
        let Some(zones) = zones else {
            continue;
        };
        let mut found =
            |object: &Object, zones: [String; 2], rating: Option<i64>, needed: Option<i64>| {
                if needed.is_none_or(|n| rating.unwrap_or(0) < n) {
                    out.push(Gap {
                        object: object.id,
                        name: name_of(snapshot, object.id),
                        zones,
                        rating,
                        needed,
                    });
                }
            };
        let own = rating(&object, types::wall::FIRE_RATING);
        found(&object, zones, own, Some(rules.wall_rating));
        for (item, data) in insert::hosted(snapshot, object.id) {
            let Some(zones) = across(data.distance) else {
                continue;
            };
            if data.kind == Kind::Opening {
                found(&item, zones, None, None);
            } else {
                let own = rating(&item, types::insert::FIRE_RATING);
                found(&item, zones, own, Some(rules.door_rating));
            }
        }
    }
}
