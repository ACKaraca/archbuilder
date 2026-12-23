//! Stairs, elevators and balconies: which one a sentence means, and what becomes of it.

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};
use archbuilder_model::{elevator, spatial, stair, types};
use serde_json::{Map, Value, json};

use super::edits::put;
use super::parse::{Clause, Measure, Named, RoomRef};
use super::say::{Message, told};
use super::words::{Act, Ask, Case, Dim, Lex, Thing, plain};
use super::{LISTED, Place, Step, Stop, Work, text_of};
use crate::agent::edit::ask;
use crate::agent::query::storey_of;

/// By how much a balcony changes when no size is given, in meters.
pub(super) const STEP: f64 = 0.5;

/// A stair or an elevator in a sentence.
#[derive(Debug, Clone, Copy)]
pub(super) struct Climb {
    /// As `edit_stairs` names it.
    kind: &'static str,
    key: &'static str,
    case: Case,
    /// Where it stands in the sentence, and the number after it.
    at: usize,
    number: Option<u32>,
}

/// The word, the name in `edit_stairs`, the type, and the names of rooms that are the same thing.
const CLIMBS: [(Thing, &str, &str, [&str; 3]); 2] = [
    (
        Thing::Stair,
        "stair",
        types::STAIR,
        ["merdiven", "stair", "stairs"],
    ),
    (
        Thing::Elevator,
        "elevator",
        types::ELEVATOR,
        ["asansor", "elevator", "lift"],
    ),
];

/// Whether a room without a number is named like the stair or the elevator in it.
fn called(room: &RoomRef, names: &[&str]) -> bool {
    let name = room.name.as_deref().map(plain);
    room.number.is_none() && name.is_some_and(|n| names.contains(&&*n))
}

/// The stairs and elevators a request is about.
pub(super) fn climbs(clause: &Clause, act: Act) -> Vec<Climb> {
    let mut out = Vec::new();
    let number = clause
        .named
        .iter()
        .find(|(k, _)| *k == Named::Climb)
        .and_then(|(_, n)| n.parse().ok());
    let places = matches!(act, Act::Add | Act::Move | Act::Delete | Act::Make)
        && aside(clause)
        && clause.measures.iter().all(Measure::is_length);
    for (thing, kind, key, names) in CLIMBS {
        let said = clause.things.iter().find(|(t, _)| *t == thing);
        let room = clause.rooms.iter().find(|r| called(r, &names));
        let nth = room.and_then(|r| r.nth);
        let (case, at, number) = match (said, room) {
            (Some((_, case)), _) => (*case, clause.place_of(thing).unwrap_or(0), number.or(nth)),
            (None, Some(room)) if places => (room.case, room.at, nth),
            _ => continue,
        };
        out.push(Climb {
            kind,
            key,
            case,
            at,
            number,
        });
    }
    out
}

/// Whether a question is about where a stair or an elevator is and how it is made.
pub(super) fn about_climbs(clause: &Clause) -> bool {
    let room = |r: &RoomRef| CLIMBS.iter().any(|(.., names)| called(r, names));
    let step = clause.thing(Thing::Step);
    let said = clause.thing(Thing::Stair) || clause.thing(Thing::Elevator);
    aside(clause)
        && (step
            || (said && clause.ask != Some(Ask::HowMany))
            || (clause.ask == Some(Ask::What) && clause.rooms.iter().any(room)))
}

/// Whether the request names nothing else that could be what it is about.
fn aside(clause: &Clause) -> bool {
    clause.things.iter().all(|(t, _)| {
        matches!(
            t,
            Thing::Stair
                | Thing::Elevator
                | Thing::Step
                | Thing::Building
                | Thing::Facade
                | Thing::Storey
        )
    })
}

/// The rooms stairs stand in.
pub(super) fn rooms_with_stairs(snapshot: &Snapshot) -> Vec<ObjectId> {
    spatial::objects(snapshot, types::STAIR)
        .iter()
        .filter_map(|o| {
            let outline = stair::Placed::of(snapshot, o)?.outline();
            ask::stand(snapshot, storey_of(snapshot, o.id)?.id, &outline).room
        })
        .collect()
}

/// The number at the end of a name.
fn ending(name: &str) -> Option<u32> {
    name.rsplit(' ').next()?.parse().ok()
}

impl Work<'_, '_> {
    pub(super) fn climbs(&mut self, clause: &Clause, act: Act) -> Step<()> {
        let found = climbs(clause, act);
        let sized = !clause.measures.is_empty() || !clause.dims.is_empty();
        let goes = !clause.sides.is_empty() || clause.rooms.iter().any(|r| r.case.to);
        let here = |c: &Climb| c.case.object && goes;
        let action = match act {
            Act::Add if !sized => "add",
            Act::Move => "move",
            Act::Delete => "remove",
            // "asansörü hole getir", "merdiven yap".
            Act::Make if found.iter().any(here) => "move",
            Act::Make if !sized && !found.iter().any(|c| c.case.object) => "add",
            _ => return self.not_yet(),
        };
        if clause.thing(Thing::Column) || clause.thing(Thing::Step) || found.is_empty() {
            return self.not_yet();
        }
        if !aside(clause) {
            return Err(Stop::Unread);
        }
        for climb in found {
            self.climb(clause, climb, action)?;
        }
        Ok(())
    }

    pub(super) fn not_yet(&self) -> Step<()> {
        self.refuse(
            &Message {
                message_id: "ab-assist-say-not-yet",
            },
            &[],
        )
    }

    /// The room a stair comes to: not the one it stands in, nor one that is what is meant itself.
    fn room_for(&mut self, clause: &Clause, climb: Climb, action: &str) -> Step<Option<Place>> {
        let mut wanted = None;
        for (k, room) in clause.rooms.iter().enumerate() {
            if !room.ids.is_empty() {
                // The room of the request before counts only for "there".
                wanted = clause.has(Lex::It).then_some(k).or(wanted);
                continue;
            }
            if CLIMBS.iter().any(|(.., names)| called(room, names)) {
                continue;
            }
            // What is changed stands before a Turkish verb and after an English one.
            let other = match (clause.turkish, action) {
                (true, "move") => room.case.object && !room.case.at,
                (true, _) => room.at > climb.at || (room.case.object && !room.case.at),
                (false, _) => room.at < climb.at,
            };
            if other {
                return Err(Stop::Unread);
            }
            if action == "add" || !(room.case.at || room.case.from) {
                wanted = Some(k);
            }
        }
        match wanted.filter(|_| action != "remove") {
            Some(k) => Ok(self.rooms_of(clause, k)?.into_iter().next()),
            None => Ok(None),
        }
    }

    fn climb(&mut self, clause: &Clause, climb: Climb, action: &str) -> Step<()> {
        // A distance is measured from where it stands.
        let room = if action == "move" && !clause.measures.is_empty() && !clause.sides.is_empty() {
            None
        } else {
            self.room_for(clause, climb, action)?
        };
        let mut side = self.side(clause)?;
        let snapshot = self.snapshot();
        let all = spatial::objects(&snapshot, climb.key);
        let numbered = |n: u32| {
            all.iter()
                .find(|o| types::text(&o.values, 0).and_then(ending) == Some(n))
                .map(|o| o.id)
        };
        let picked = self.selection().iter().find(|id| {
            action != "add" && spatial::type_of(&snapshot, **id).as_deref() == Some(climb.key)
        });
        let mut which = climb.number.and_then(numbered).or(picked.copied());
        // A number without a unit answers which one, when one has it.
        let mut length = None;
        for measure in &clause.measures {
            let named = measure
                .text
                .parse()
                .ok()
                .filter(|_| measure.unit.is_none() && all.len() > 1)
                .and_then(numbered);
            match named {
                Some(id) => which = which.or(Some(id)),
                None if measure.is_length() => length = Some(measure.value),
                None => return self.not_yet(),
            }
        }
        if action == "move" {
            if side.is_none() && (room.is_none() || length.is_some()) {
                side = Some(self.asked_side(clause)?);
            }
        } else if length.is_some() {
            return self.not_yet();
        }
        if room.is_none() && !clause.storeys.is_empty() {
            self.assume(
                &Message {
                    message_id: "ab-assist-assume-all-storeys",
                },
                &[],
            );
        }
        let building = self.building(clause)?.filter(|b| !b.is_null());
        let mut input = Map::new();
        input.insert("action".into(), json!(action));
        input.insert("kind".into(), json!(climb.kind));
        put(&mut input, "room", room.map(|r| json!(r.id.to_string())));
        put(&mut input, "side", side.map(|s| json!(s)));
        put(&mut input, "distance", length.map(|d| json!(d)));
        put(&mut input, "building", building);
        put(&mut input, "which", which.map(|w| json!(w.to_string())));
        for which in self.one_of(clause, &input)? {
            put(&mut input, "which", Some(json!(which)));
            self.call("edit_stairs", Value::Object(input.clone()))?;
        }
        Ok(())
    }

    /// Runs the request. When it fits several, gives those that are meant, to run it for each.
    fn one_of(&mut self, clause: &Clause, input: &Map<String, Value>) -> Step<Vec<String>> {
        let input = Value::Object(input.clone());
        let answer = self.run_tool("edit_stairs", &input)?;
        // "say which stair: Stair 1 (id), Stair 2 (id)"
        let mut list: Vec<(String, String)> = answer
            .as_ref()
            .err()
            .and_then(|r| r.strip_prefix("say which ")?.split_once(": "))
            .map(|(_, list)| {
                list.split(", ")
                    .filter_map(|one| {
                        let (name, id) = one.trim_end_matches(')').rsplit_once(" (")?;
                        Some((name.to_owned(), id.to_owned()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        if list.is_empty() {
            self.tell("edit_stairs", &input, answer);
            return Ok(Vec::new());
        }
        // "the second" counts the names, not the order in the document.
        list.sort_by_key(|(name, _)| (name.len(), name.clone()));
        let nth = clause
            .nth()
            .and_then(|n| usize::try_from(n).ok()?.checked_sub(1));
        if clause.all() {
            return Ok(list.into_iter().map(|(_, id)| id).collect());
        }
        if let Some((_, id)) = nth.and_then(|n| list.get(n)) {
            return Ok(vec![id.clone()]);
        }
        let names: Vec<&str> = list.iter().take(LISTED).map(|(n, _)| &**n).collect();
        self.ask(
            &Message {
                message_id: "ab-assist-ask-which-opening",
            },
            &[
                ("count", &list.len().to_string()),
                ("list", &names.join(", ")),
            ],
        )
    }

    /// Where stairs and elevators are, and their measures.
    pub(super) fn about_climbs(&mut self, clause: &Clause) -> Step<()> {
        let snapshot = self.snapshot();
        let said = climbs(clause, Act::Move);
        let mut ids = Vec::new();
        for (thing, _, key, _) in CLIMBS {
            // "how many steps" alone is about the stairs.
            let steps = said.is_empty() && thing == Thing::Stair;
            let climb = said.iter().find(|c| c.key == key);
            if climb.is_none() && !steps {
                continue;
            }
            let number = climb.and_then(|c| c.number);
            let before = ids.len();
            for object in spatial::objects(&snapshot, key) {
                let name = types::text(&object.values, 0)
                    .unwrap_or_default()
                    .to_owned();
                if number.is_some() && ending(&name) != number {
                    continue;
                }
                let line = if thing == Thing::Stair {
                    self.stair_line(&snapshot, &object, &name)
                } else {
                    self.elevator_line(&snapshot, &object, &name)
                };
                if let Some(line) = line {
                    self.lines.push(line);
                    ids.push(object.id);
                }
            }
            if ids.len() == before {
                let reason = if thing == Thing::Stair {
                    "the building has no stair"
                } else {
                    "the building has no elevator"
                };
                let text = told(reason, self.turkish);
                self.lines
                    .push(super::edits::capital(&text, self.turkish).unwrap_or(text) + ".");
            }
        }
        self.cite(
            &Message {
                message_id: "ab-assist-cite-elements",
            },
            ids,
        );
        Ok(())
    }

    fn stair_line(&self, snapshot: &Snapshot, object: &Object, name: &str) -> Option<String> {
        let placed = stair::Placed::of(snapshot, object)?;
        let run = placed.layout.as_ref().ok()?;
        let storey = storey_of(snapshot, object.id)?.id;
        let place = self.place(snapshot, storey, &run.footprint());
        let storeys = self.storeys_between(storey, placed.base + run.height);
        let cm = |v: f64| self.number((v * 1000.0).round() / 10.0);
        Some(self.say(
            &Message {
                message_id: "ab-assist-say-stair",
            },
            &[
                ("name", name),
                ("storeys", &storeys),
                ("place", &place),
                ("steps", &run.risers.to_string()),
                ("riser", &cm(run.riser)),
                ("tread", &cm(placed.stair.tread)),
                ("width", &self.number(placed.stair.width)),
            ],
        ))
    }

    fn elevator_line(&self, snapshot: &Snapshot, object: &Object, name: &str) -> Option<String> {
        let lift = elevator::derived(snapshot, object)?;
        let storey = lift.storey?;
        let place = self.place(snapshot, storey, &lift.elevator.shaft_outline());
        let [width, depth] = lift.elevator.car;
        let car = format!("{} × {}", self.number(width), self.number(depth));
        Some(self.say(
            &Message {
                message_id: "ab-assist-say-elevator",
            },
            &[
                ("name", name),
                ("storeys", &self.storeys_between(storey, lift.top)),
                ("place", &place),
                ("stops", &lift.stops.len().to_string()),
                ("car", &car),
                ("door", &self.number(lift.elevator.door_width)),
            ],
        ))
    }

    /// The names of the storey something starts on and of the one at the elevation `top`.
    fn storeys_between(&self, storey: ObjectId, top: f64) -> String {
        let levels = self.levels();
        let first = levels.iter().find(|l| l.id == storey);
        let building = first.and_then(|l| l.building);
        let last = levels
            .iter()
            .find(|l| l.building == building && (l.elevation - top).abs() < 0.05);
        let names: Vec<&str> = [first, last]
            .into_iter()
            .flatten()
            .map(|l| &*l.name)
            .collect();
        names.join(" → ")
    }

    /// Where a shape is: its room or those beside it, and the side of the building.
    fn place(&self, snapshot: &Snapshot, storey: ObjectId, shape: &[[f64; 2]]) -> String {
        let places = self.places();
        let label = |id: &ObjectId| places.iter().find(|p| p.id == *id).map(Place::label);
        let stand = ask::stand(snapshot, storey, shape);
        let own = stand.room.as_ref().and_then(label);
        // A room of its own says nothing about where it is.
        let alone = CLIMBS.iter().any(|(.., names)| {
            let name = own.as_deref().and_then(|n| n.split(' ').next()).map(plain);
            name.is_some_and(|n| names.contains(&&*n))
        });
        let beside: Vec<String> = stand.beside.iter().filter_map(label).take(3).collect();
        let mut out = Vec::new();
        match own {
            Some(own) if !alone || beside.is_empty() => out.push(self.say(
                &Message {
                    message_id: "ab-assist-word-in-room",
                },
                &[("a", &own)],
            )),
            _ if !beside.is_empty() => out.push(self.say(
                &Message {
                    message_id: "ab-assist-word-beside-room",
                },
                &[("a", &beside.join(", "))],
            )),
            _ => {}
        }
        out.push(match stand.side {
            Some(side) => self.say(
                &Message {
                    message_id: "ab-assist-word-side-of-building",
                },
                &[("a", &told(side, self.turkish))],
            ),
            None => self.say(
                &Message {
                    message_id: "ab-assist-word-middle-of-building",
                },
                &[],
            ),
        });
        out.join(", ")
    }

    // ---- Balconies

    pub(super) fn balcony(&mut self, clause: &Clause, act: Act) -> Step<()> {
        if matches!(act, Act::Move | Act::Split | Act::Merge) {
            return self.not_yet();
        }
        let mut rooms: Vec<Place> = self.rooms(clause)?.into_iter().flatten().collect();
        let side = self.side(clause)?;
        let levels = self.storeys(clause)?;
        let snapshot = self.snapshot();
        let mut stand: Vec<ask::Balcony> = self
            .levels()
            .iter()
            .filter(|l| levels.is_empty() || levels.iter().any(|w| w.id == l.id))
            .flat_map(|l| ask::balconies(&snapshot, l.id))
            .filter(|b| side.is_none_or(|s| s == b.side))
            .collect();
        if stand.iter().any(|b| self.selection().contains(&b.floor)) {
            stand.retain(|b| self.selection().contains(&b.floor));
        }
        let has = |id: ObjectId| stand.iter().any(|b| b.room == id);
        let this = clause
            .things
            .iter()
            .any(|(t, c)| *t == Thing::Balcony && c.object);
        let there = this
            || if rooms.is_empty() {
                !stand.is_empty()
            } else {
                rooms.iter().any(|r| has(r.id))
            };
        // "2 m derin bir balkon yap" makes one where none stands.
        let state = clause.turkish && !clause.dos.contains(&act);
        let new = act == Act::Add || (!there && (act == Act::Make || state));
        if rooms.is_empty() && !new {
            rooms = self.places();
            rooms.retain(|r| has(r.id));
            if rooms.is_empty() {
                return self.refuse(
                    &Message {
                        message_id: "ab-assist-say-no-balcony",
                    },
                    &[],
                );
            }
            if !clause.all() && !clause.plural(Thing::Balcony) {
                let word = clause.place_of(Thing::Balcony);
                let word = word.map_or(String::new(), |k| clause.items[k].text.clone());
                rooms = self.choice(&word, rooms)?;
            }
        }
        if rooms.is_empty() {
            return self.ask(
                &Message {
                    message_id: "ab-assist-ask-which-rooms",
                },
                &[],
            );
        }
        self.memory.rooms = rooms.iter().map(|p| p.id).collect();
        let mut input = Map::new();
        input.insert("rooms".into(), text_of(&self.memory.rooms));
        put(&mut input, "side", side.map(|s| json!(s)));
        if act == Act::Delete {
            input.insert("remove".into(), json!(true));
            self.call("change_balcony", Value::Object(input))?;
            return Ok(());
        }
        let sizes = self.balcony_sizes(clause, act, new)?;
        if new {
            for (key, value, _) in sizes {
                input.insert(key.into(), json!(value));
            }
            self.call("add_balcony", Value::Object(input))?;
            return Ok(());
        }
        if sizes.iter().all(|(.., to)| *to) {
            for (key, value, _) in sizes {
                input.insert(key.into(), json!(value));
            }
            self.call("change_balcony", Value::Object(input))?;
            return Ok(());
        }
        // A difference is added to the size each one has.
        for room in &rooms {
            let old = stand.iter().find(|b| b.room == room.id).map(|b| b.size);
            input.insert("rooms".into(), text_of(&[room.id]));
            for (key, value, to) in &sizes {
                let old = old.map_or(0.0, |(w, d)| if *key == "depth" { d } else { w });
                let new = if *to { *value } else { old + value };
                input.insert((*key).into(), json!(super::edits::round(new)));
            }
            self.call("change_balcony", Value::Object(input.clone()))?;
        }
        Ok(())
    }

    /// The sizes a request gives a balcony, and whether each is the new size or a difference.
    fn balcony_sizes(
        &mut self,
        clause: &Clause,
        act: Act,
        new: bool,
    ) -> Step<Vec<(&'static str, f64, bool)>> {
        let usual = match (clause.dims.first(), act) {
            (Some(Dim::Depth), _)
            | (None, Act::Lengthen | Act::Shorten | Act::Grow | Act::Shrink) => "depth",
            _ => "width",
        };
        let sign = act.sign();
        // "2 m derin" is the size; "2 m deeper" and "2 m uzat" are differences.
        let state = clause.turkish && !clause.dos.contains(&act) && !clause.has(Lex::More);
        let mut sizes: Vec<(&'static str, f64, bool)> = Vec::new();
        for measure in clause.measures.iter().filter(|m| m.is_length()) {
            let key = match measure.dim {
                // "make it narrower" after "2 m deep".
                _ if matches!(act, Act::Widen | Act::Narrow) => "width",
                Some(Dim::Depth) => "depth",
                Some(Dim::Width) => "width",
                // "3 x 2 m": along the facade, then out of it.
                _ if sizes.iter().any(|(k, ..)| *k == "width") => "depth",
                _ => usual,
            };
            let to = new || measure.to || (!measure.by && (sign.is_none() || state));
            let value = if to {
                measure.value
            } else {
                measure.value.abs() * sign.unwrap_or(1.0)
            };
            sizes.push((key, value, to));
        }
        if sizes.is_empty() && !new {
            let Some(sign) = sign else {
                return self.ask(
                    &Message {
                        message_id: "ab-assist-ask-how-large",
                    },
                    &[],
                );
            };
            sizes.push((usual, sign * STEP, false));
            let step = self.number(STEP * 100.0);
            self.assume(
                &Message {
                    message_id: "ab-assist-assume-step",
                },
                &[("size", &step)],
            );
        }
        Ok(sizes)
    }
}
