//! What stands beside the house: garage, carport, terrace, veranda, pool and garden walls.

use arc_base::ObjectId;
use serde_json::{Map, Value, json};

use super::climbs::STEP;
use super::edits::{put, round};
use super::parse::{Clause, Named, RoomRef};
use super::say::Message;
use super::words::{Act, Case, Dim, Lex, Mean, Thing, Unit, plain};
use super::{Place, Step, Stop, Work};
use crate::agent::edit::ask;
use crate::agent::edit::outbuilding::Standing;
use crate::complete::Part;
use crate::outside::{self, Kind};

/// The width a car takes in a garage for several.
const CAR: f64 = 3.0;

/// A size as the tools name it, its value, and whether it is the new size or a difference.
type Size = (&'static str, f64, bool);

/// What beside the house a request adds or changes; none when it is about a part of it, such as
/// the window of a garage.
pub(super) fn beside_the_house(clause: &Clause, act: Act) -> Option<Kind> {
    let only = |also: Thing| {
        clause.things.iter().all(|(t, _)| {
            *t == also || matches!(t, Thing::Outside(_) | Thing::Building | Thing::Facade)
        })
    };
    let around = said(clause, &["etraf", "cevre", "around"]);
    if let Some(kind) = clause.outside() {
        // "arsanın çevresine bahçe duvarı"
        let kind = match kind {
            Kind::GardenWall if around => Kind::BoundaryWall,
            _ => kind,
        };
        return only(Thing::Building).then_some(kind);
    }
    // "bahçenin etrafına duvar ör", "a wall in the garden"
    let wall = act == Act::Add && clause.thing(Thing::Wall) && only(Thing::Wall);
    if !wall || !clause.rooms.is_empty() {
        return None;
    }
    let site = clause.parts.contains(&Part::Site);
    if around && (site || clause.thing(Thing::Building)) {
        Some(Kind::BoundaryWall)
    } else {
        site.then_some(Kind::GardenWall)
    }
}

/// Whether a word starts like one of `words`.
fn said(clause: &Clause, words: &[&str]) -> bool {
    clause.items.iter().any(|i| {
        let text = plain(&i.text);
        words.iter().any(|w| text.starts_with(w))
    })
}

fn sitting(kind: Kind) -> bool {
    matches!(kind, Kind::Terrace | Kind::Veranda)
}

fn wall(kind: Kind) -> bool {
    matches!(kind, Kind::GardenWall | Kind::BoundaryWall)
}

impl Work<'_, '_> {
    /// "Garajın kapısı": the garage is a room there. The request with that room.
    pub(super) fn in_garage(&self, clause: &Clause, act: Act) -> Option<Clause> {
        let at = clause.place_of(Thing::Outside(Kind::Garage))?;
        if beside_the_house(clause, act).is_some() {
            return None;
        }
        let named = [false, true].map(|tr| Kind::Garage.name(tr));
        let mut places = self.places();
        places.retain(|p| named.contains(&&*p.name));
        if places.is_empty() {
            return None;
        }
        let mut out = clause.clone();
        let before = out.rooms.iter().filter(|r| r.at < at).count();
        let room = RoomRef {
            ids: places.iter().map(|p| p.id).collect(),
            at,
            case: clause.items[at].case,
            text: clause.items[at].text.clone(),
            ..RoomRef::default()
        };
        out.rooms.insert(before, room);
        Some(out)
    }

    /// Whether a door is meant that leads from the house into the garage, not outside.
    pub(super) fn to_garage(&self, clause: &Clause) -> bool {
        let out = [Lex::Outside, Lex::Outward, Lex::Exterior];
        clause.thing(Thing::Outside(Kind::Garage))
            && !out.into_iter().any(|l| clause.has(l))
            && clause.sides.is_empty()
            && !clause.parts.contains(&Part::Site)
            && (self.run.toolbox.standing_outside().iter()).any(|s| s.kind == Kind::Garage)
    }

    /// "Garajdan eve kapı aç". The tools make this door with the garage, which is built again in its
    /// place; the rooms of the house do not know the garage as a neighbor.
    pub(super) fn garage_door(&mut self, clause: &Clause) -> Step<()> {
        let mut all = self.run.toolbox.standing_outside();
        all.retain(|s| s.kind == Kind::Garage);
        let garage = [false, true].map(|tr| Kind::Garage.name(tr));
        let mut rooms: Vec<Place> = self.rooms(clause)?.into_iter().flatten().collect();
        rooms.retain(|r| !garage.contains(&&*r.name));
        for one in self.which_outbuilding(clause, Act::Add, all, None)? {
            if let Some(there) = self.way_into(&one.name) {
                let place = Message {
                    message_id: "ab-assist-say-garage-way-there",
                };
                let room = self.places().into_iter();
                let mut room = room.filter(|p| there.rooms.contains(&p.id));
                let room = room.next().map(|p| p.label()).unwrap_or_default();
                let line = self.say(&place, &[("door", &there.name), ("room", &room)]);
                self.lines.push(line);
                continue;
            }
            let before = self.run.toolbox.workspace.calls.len();
            let input = json!({ "outbuilding": one.name, "side": one.side });
            let answer = self.run_tool("change_outbuilding", &input)?;
            let way = self.way_into(&one.name);
            let wanted = |id: &ObjectId| rooms.is_empty() || rooms.iter().any(|r| r.id == *id);
            // A garage that cannot be built again there says what fits, which nobody asked.
            if answer.is_err() || !way.is_some_and(|w| w.rooms.iter().any(wanted)) {
                self.run.toolbox.back_to(before).map_err(Stop::Refuse)?;
                return self.refuse(
                    &Message {
                        message_id: "ab-assist-say-no-garage-way",
                    },
                    &[],
                );
            }
            self.tell("change_outbuilding", &input, answer);
        }
        Ok(())
    }

    /// The door from the house into a garage.
    fn way_into(&self, garage: &str) -> Option<ask::Found> {
        let snapshot = self.snapshot();
        let mut all = outside::all(&snapshot).into_iter();
        let one = all.find(|o| o.name == garage)?;
        let mut levels = self.levels().into_iter();
        levels.find_map(|l| {
            let mut doors = ask::openings(&snapshot, l.id).into_iter();
            doors.find(|d| one.parts.contains(&d.id))
        })
    }

    pub(super) fn outbuilding(&mut self, clause: &Clause, act: Act) -> Step<()> {
        let changes = act.sign().is_some()
            || matches!(
                act,
                Act::Add | Act::Make | Act::Change | Act::Move | Act::Delete
            );
        let Some(kind) = beside_the_house(clause, act).filter(|_| changes) else {
            return self.not_yet();
        };
        let mut all = self.run.toolbox.standing_outside();
        let stand = all.iter().any(|s| s.kind == kind);
        let rooms: Vec<Place> = self.rooms(clause)?.into_iter().flatten().collect();
        let levels = self.storeys(clause)?;
        if kind == Kind::Terrace {
            // A terrace over the ground is a balcony.
            let mut on = rooms
                .iter()
                .map(|r| r.storey)
                .chain(levels.iter().map(|l| l.id));
            let above = on.any(|storey| !self.run.toolbox.on_ground(storey));
            if above || (act != Act::Add && !stand && self.has_balcony()) {
                let mut clause = clause.clone();
                for (thing, _) in &mut clause.things {
                    if *thing == Thing::Outside(kind) {
                        *thing = Thing::Balcony;
                    }
                }
                return self.balcony(&clause, act);
            }
        }
        // "Bahçe duvarı" has the ending of an object by itself.
        let object = |t: &(Thing, Case)| t.0 == Thing::Outside(kind) && t.1.object && !wall(kind);
        let this = clause.things.iter().any(object) || clause.has(Lex::It);
        let state = clause.turkish && !clause.dos.contains(&act);
        let new = act == Act::Add
            || (!this && (act == Act::Make || state) && (!stand || clause.measures.is_empty()));
        let side = self.side_outside(clause, kind, &rooms)?;
        if new {
            return self.new_outbuilding(clause, kind, &rooms, side);
        }
        if !stand {
            return self.none_outside(kind, &all);
        }
        all.retain(|s| s.kind == kind);
        let which = self.which_outbuilding(clause, act, all, side)?;
        if act == Act::Delete {
            for one in which {
                let input = json!({ "outbuilding": one.name, "remove": true });
                self.call("change_outbuilding", input)?;
            }
            return Ok(());
        }
        let sizes = self.outside_sizes(clause, act, kind, false);
        // Only a distance from the house says where to; "2 m to the west" does not.
        if act == Act::Move && sizes.iter().any(|s| s.0 != "distance") {
            return self.not_yet();
        }
        let to = side.filter(|_| act.sign().is_none());
        if sizes.is_empty() && to.is_none() {
            let message = if act == Act::Move {
                Message {
                    message_id: "ab-assist-ask-side",
                }
            } else {
                Message {
                    message_id: "ab-assist-ask-how-large",
                }
            };
            return self.ask(&message, &[]);
        }
        for one in which {
            let mut input = Map::new();
            input.insert("outbuilding".into(), json!(one.name));
            put(&mut input, "side", to.map(|s| json!(s)));
            for (key, value, new) in &sizes {
                let old = match *key {
                    "width" => one.width,
                    "length" => one.length,
                    "height" => one.height,
                    _ => one.distance,
                };
                let value = if *new {
                    *value
                } else {
                    old.unwrap_or(0.0) + value
                };
                input.insert((*key).into(), json!(round(value)));
            }
            self.call("change_outbuilding", Value::Object(input))?;
        }
        Ok(())
    }

    fn has_balcony(&self) -> bool {
        let snapshot = self.snapshot();
        let mut levels = self.levels().into_iter();
        levels.any(|l| !ask::balconies(&snapshot, l.id).is_empty())
    }

    fn new_outbuilding(
        &mut self,
        clause: &Clause,
        kind: Kind,
        rooms: &[Place],
        side: Option<&'static str>,
    ) -> Step<()> {
        let mut input = Map::new();
        input.insert("kind".into(), json!(kind));
        put(&mut input, "side", side.map(|s| json!(s)));
        let room = rooms.first().filter(|_| sitting(kind));
        put(&mut input, "room", room.map(|r| json!(r.id.to_string())));
        let building = clause.named.iter().find(|(k, _)| *k == Named::Building);
        put(
            &mut input,
            "building",
            building.map(|(_, name)| json!(name)),
        );
        for (key, value, _) in self.outside_sizes(clause, Act::Add, kind, true) {
            input.insert(key.into(), json!(round(value)));
        }
        let mut count = clause.count.unwrap_or(1);
        // "iki araçlık garaj" is one garage.
        let cars = ["araclik", "arabalik", "car", "cars"];
        if clause
            .items
            .iter()
            .any(|i| cars.contains(&&*plain(&i.text)))
        {
            let cars = u32::try_from(count).unwrap_or(1);
            if cars > 1 && !input.contains_key("width") {
                input.insert("width".into(), json!(f64::from(cars) * CAR));
            }
            count = 1;
        }
        for _ in 0..count {
            let done = self.call("add_outbuilding", Value::Object(input.clone()))?;
            if done.is_none() {
                break;
            }
        }
        Ok(())
    }

    /// Which of a kind stand, and their sizes.
    pub(super) fn about_outside(&mut self, kind: Kind) -> Step<()> {
        let all = self.run.toolbox.standing_outside();
        if !all.iter().any(|s| s.kind == kind) {
            return self.none_outside(kind, &all);
        }
        for one in all.iter().filter(|s| s.kind == kind) {
            let sizes = [one.width, one.length].into_iter().flatten();
            let sizes: Vec<String> = sizes.map(|v| self.number(v)).collect();
            self.lines.push(if sizes.is_empty() {
                one.name.clone()
            } else {
                format!("{}: {} m", one.name, sizes.join(" × "))
            });
        }
        Ok(())
    }

    fn none_outside<T>(&self, kind: Kind, all: &[Standing]) -> Step<T> {
        if all.is_empty() {
            return self.refuse(
                &Message {
                    message_id: "ab-assist-why-no-outbuilding",
                },
                &[],
            );
        }
        let names: Vec<&str> = all.iter().map(|s| s.name.as_str()).collect();
        self.refuse(
            &Message {
                message_id: "ab-assist-why-no-such-outbuilding",
            },
            &[
                ("a", &kind.name(self.turkish).to_lowercase()),
                ("b", &names.join(", ")),
            ],
        )
    }

    /// The ones a request is about; asks when several fit.
    fn which_outbuilding(
        &mut self,
        clause: &Clause,
        act: Act,
        mut all: Vec<Standing>,
        side: Option<&'static str>,
    ) -> Step<Vec<Standing>> {
        let number = clause.named.iter().find(|(k, _)| *k == Named::Outside);
        if let Some((_, number)) = number {
            // The first one has no number in its name.
            let own = |s: &Standing| {
                let last = s.name.rsplit(' ').next().unwrap_or_default().to_owned();
                if last.parse::<u32>().is_ok() {
                    last
                } else {
                    "1".to_owned()
                }
            };
            if all.iter().any(|s| own(s) == *number) {
                all.retain(|s| own(s) == *number);
            }
        }
        // "the garage in the east": where it stands, unless it is to go there.
        let goes = matches!(act, Act::Move | Act::Make | Act::Change);
        if !goes && all.iter().any(|s| side.is_some() && s.side == side) {
            all.retain(|s| s.side == side);
        }
        let plural = clause.things.iter().any(|(_, c)| c.plural);
        if all.len() < 2 || clause.all() || plural {
            return Ok(all);
        }
        let nth = clause
            .nth()
            .and_then(|n| usize::try_from(n).ok()?.checked_sub(1))
            // "it" is the one that was made last.
            .or_else(|| clause.has(Lex::It).then(|| all.len() - 1));
        if let Some(k) = nth.filter(|k| *k < all.len()) {
            return Ok(vec![all.swap_remove(k)]);
        }
        let names: Vec<&str> = all.iter().map(|s| s.name.as_str()).collect();
        self.ask(
            &Message {
                message_id: "ab-assist-ask-which-opening",
            },
            &[
                ("count", &all.len().to_string()),
                ("list", &names.join(", ")),
            ],
        )
    }

    /// The side of the house: as it is said, before or behind the house as the street lies, or
    /// that of the room it stands in front of.
    fn side_outside(
        &self,
        clause: &Clause,
        kind: Kind,
        rooms: &[Place],
    ) -> Step<Option<&'static str>> {
        if let Some(side) = clause.sides.first() {
            return Ok(Some(side));
        }
        if let Some(room) = rooms.first() {
            // The tool knows the outer walls of the room itself.
            if sitting(kind) {
                return Ok(None);
            }
            let sides = ask::outer_sides(&self.snapshot(), room.storey, room.id);
            return match sides.as_slice() {
                [side] => Ok(Some(side)),
                _ => self.asked_side(clause).map(Some),
            };
        }
        let other = clause.items.iter().find(|i| i.is(Lex::OtherSide));
        let word = other.map(|i| plain(&i.text)).unwrap_or_default();
        let is = |words: &[&str]| words.iter().any(|w| word.starts_with(w));
        if is(&["on", "front"]) {
            Ok(self.run.toolbox.street_side(false))
        } else if is(&["arka", "back", "rear", "behind"]) {
            Ok(self.run.toolbox.street_side(true))
        } else {
            self.side(clause)
        }
    }

    /// The sizes a request gives. What the tools have no size for is told as not understood.
    fn outside_sizes(&mut self, clause: &Clause, act: Act, kind: Kind, new: bool) -> Vec<Size> {
        // "8 x 4 m": the pool and the garage are longer than wide, a terrace has its depth last.
        if let [a, b] = clause.measures.as_slice()
            && (a.dim, b.dim) == (Some(Dim::Width), Some(Dim::Height))
            && clause.dims.is_empty()
        {
            let (a, b) = (a.value, b.value);
            let (first, second, a, b) = match kind {
                Kind::Terrace | Kind::Veranda => ("width", "length", a, b),
                Kind::GardenWall | Kind::BoundaryWall => ("height", "length", a.min(b), a.max(b)),
                _ => ("width", "length", a.min(b), a.max(b)),
            };
            return vec![(first, a, true), (second, b, true)];
        }
        let usual = match act {
            Act::Raise | Act::Lower => "height",
            Act::Widen | Act::Narrow => "width",
            Act::Lengthen | Act::Shorten | Act::Grow | Act::Shrink => "length",
            _ if wall(kind) || kind == Kind::Pool => "length",
            _ => "width",
        };
        let sign = act.sign();
        let state = clause.turkish && !clause.dos.contains(&act) && !clause.has(Lex::More);
        let water = kind == Kind::Pool && said(clause, &["deri", "deep", "depth"]);
        let mut sizes: Vec<Size> = Vec::new();
        for (k, measure) in clause.measures.iter().enumerate() {
            let to = new || measure.to || (!measure.by && (sign.is_none() || state));
            let value = if to {
                measure.value
            } else {
                measure.value.abs() * sign.unwrap_or(1.0)
            };
            if measure.is(Unit::Square) && to && !wall(kind) {
                // The area in the usual proportions.
                let (w, l): (f64, f64) = match kind {
                    Kind::Pool => (4.0, 8.0),
                    Kind::Terrace | Kind::Veranda => (5.0, 3.0),
                    _ => (3.5, 6.0),
                };
                let by = (value / (w * l)).sqrt();
                sizes.extend([("width", w * by, true), ("length", l * by, true)]);
            } else if !measure.is_length() || (water && measure.dim == Some(Dim::Depth)) {
                self.unknown.push(measure.text.clone());
            } else {
                let key = match measure.dim {
                    _ if is_distance(clause, k) => "distance",
                    Some(Dim::Width) => "width",
                    Some(Dim::Depth) => "length",
                    Some(Dim::Height) => "height",
                    _ => usual,
                };
                sizes.push((key, value, to));
            }
        }
        if let (true, None, false, Some(sign)) =
            (sizes.is_empty(), clause.measures.first(), new, sign)
        {
            sizes.push((usual, sign * STEP, false));
            let step = self.number(STEP * 100.0);
            self.assume(
                &Message {
                    message_id: "ab-assist-assume-step",
                },
                &[("size", &step)],
            );
        }
        sizes
    }
}

/// Whether the measure `k` is the last one before the word for a distance: "3 metre uzağa".
fn is_distance(clause: &Clause, k: usize) -> bool {
    let Some(word) = clause.items.iter().position(|i| i.is(Lex::Away)) else {
        return false;
    };
    let units = clause.items[..word]
        .iter()
        .filter(|i| matches!(i.mean, Mean::Lex(Lex::Unit(_))));
    units.count() == k + 1
}
