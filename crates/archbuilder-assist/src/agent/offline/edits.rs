//! A request as calls of the tools that change a building.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::ObjectId;
use archbuilder_model::{spatial, types};
use serde_json::{Map, Value, json};

use super::climbs::climbs;
use super::outside::beside_the_house;
use super::parse::{Clause, Measure, Named, RoomRef, StoreyRef};
use super::say::{Message, told};
use super::words::{Act, Case, Dim, Floor, Lex, Mean, Thing, Unit, plain};
use super::{Level, Place, Step, Stop, Work, text_of};
use crate::agent::edit::{ask, uses};
use crate::complete::Part;
use crate::plan::Use;

/// How much wider or higher a door or a window gets when nobody says how much, in meters.
const STEP: f64 = 0.3;
/// The part of its area a room gains or loses then.
const PART: f64 = 0.15;

/// What a request changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Subject {
    Openings,
    Furniture,
    Parts,
    Balcony,
    /// Garage, terrace, pool.
    Outside,
    Roof,
    Name,
    /// Stairs, elevators, and the columns no sentence can change yet.
    Climbs,
    Walls,
    Storeys,
    Outline,
    Rooms,
    Picked,
}

/// The word for a kind of opening as the tools have it.
fn opening_kind(clause: &Clause) -> Option<&'static str> {
    [
        (Thing::FrontDoor, "door"),
        (Thing::Door, "door"),
        (Thing::Window, "window"),
        (Thing::Opening, "opening"),
    ]
    .into_iter()
    .find(|(thing, _)| clause.thing(*thing))
    .map(|(_, kind)| kind)
}

/// Whether an edit is about rooms or what is in them, so that some can be left out.
pub(super) fn of_rooms(clause: &Clause, act: Act) -> bool {
    matches!(
        subject(clause, act),
        Subject::Openings | Subject::Walls | Subject::Rooms | Subject::Furniture | Subject::Balcony
    )
}

/// Whether the whole building is to become something else: "make two flats of this house".
fn converts(clause: &Clause, act: Act) -> bool {
    let Some(at) = clause.place_of(Thing::Building) else {
        return false;
    };
    let whole = if clause.turkish {
        clause
            .things
            .iter()
            .any(|(t, c)| *t == Thing::Building && c.object)
    } else {
        clause.rooms.iter().all(|r| r.at > at) && clause.place_of(Thing::Roof).is_none()
    };
    let into = match act {
        Act::Change | Act::Split => true,
        Act::Make => clause.thing(Thing::Dwelling) || !clause.rooms.is_empty(),
        _ => false,
    };
    let other = [Thing::Roof, Thing::Wall, Thing::Window, Thing::Door];
    whole
        && into
        && !clause.new_building(act)
        && !other.iter().any(|t| clause.thing(*t))
        && clause.shape.is_none()
        && clause.measures.is_empty()
}

/// Whether whole flats or storeys are to become something else: "turn the flats into shops".
fn converts_flats(clause: &Clause, act: Act) -> bool {
    let said = clause.items.iter().enumerate().position(|(k, i)| {
        // "daire 1'i": the ending is at the number.
        let last = clause.items.get(k + 1);
        let last = last.filter(|n| matches!(n.mean, Mean::Number(_)));
        let object = !clause.turkish || last.unwrap_or(i).case.object;
        let whole = match i.mean {
            Mean::Lex(Lex::Thing(Thing::Dwelling)) => true,
            Mean::Lex(Lex::Thing(Thing::Storey) | Lex::Floor(_)) => !clause.storeys.is_empty(),
            _ => false,
        };
        object && whole
    });
    let Some(at) = said else {
        return false;
    };
    let only = clause
        .things
        .iter()
        .all(|(t, _)| matches!(t, Thing::Dwelling | Thing::Storey));
    // In Turkish the object of "mutfağı ofis yap" is the kitchen, wherever it is.
    let others = clause
        .rooms
        .iter()
        .any(|r| r.at < at || (clause.turkish && r.case.object));
    let into = match act {
        Act::Change | Act::Make => !clause.rooms.is_empty() || !clause.unknown.is_empty(),
        Act::Split | Act::Merge => clause.rooms.is_empty(),
        _ => false,
    };
    only && into
        && !others
        && !clause.new_building(act)
        && clause.measures.is_empty()
        && clause.named.is_empty()
        && clause.shape.is_none()
}

fn subject(clause: &Clause, act: Act) -> Subject {
    let thing = |t| clause.thing(t);
    let named = |k| clause.named.iter().any(|(n, _)| *n == k);
    let names_something = thing(Thing::Name) || thing(Thing::Number) || act == Act::Rename;
    let sized = !clause.dims.is_empty()
        || !clause.measures.is_empty()
        || act.sign().is_some()
        || clause.count.is_some();
    if names_something && matches!(act, Act::Rename | Act::Make | Act::Change) {
        Subject::Name
    } else if !clause.pieces.is_empty() {
        Subject::Furniture
    } else if thing(Thing::Column) || thing(Thing::Step) || !climbs(clause, act).is_empty() {
        Subject::Climbs
    } else if opening_kind(clause).is_some() || named(Named::Opening) {
        Subject::Openings
    } else if beside_the_house(clause, act).is_some() {
        Subject::Outside
    } else if thing(Thing::Furniture) || matches!(act, Act::Furnish | Act::Clear) {
        Subject::Furniture
    } else if act == Act::Complete || (act == Act::Add && !clause.parts.is_empty()) {
        Subject::Parts
    } else if thing(Thing::Balcony) {
        Subject::Balcony
    } else if thing(Thing::Roof) || clause.shape.is_some() {
        Subject::Roof
    } else if thing(Thing::Wall) || named(Named::Wall) || named(Named::Type) {
        Subject::Walls
    } else if clause.rooms.is_empty()
        && (thing(Thing::Storey) || !clause.storeys.is_empty())
        && (matches!(act, Act::Add | Act::Delete) || sized)
    {
        Subject::Storeys
    } else if clause.rooms.is_empty() && (thing(Thing::Building) || thing(Thing::Facade)) {
        Subject::Outline
    } else if !clause.rooms.is_empty() || thing(Thing::Room) {
        Subject::Rooms
    } else {
        Subject::Picked
    }
}

/// The direction a request changes a size in, 1 or -1.
fn sign(act: Act) -> f64 {
    act.sign().unwrap_or(1.0)
}

fn opposite(side: &str) -> &'static str {
    match side {
        "north" => "south",
        "south" => "north",
        "east" => "west",
        _ => "east",
    }
}

pub(super) fn put(input: &mut Map<String, Value>, key: &str, value: Option<Value>) {
    if let Some(value) = value {
        input.insert(key.to_owned(), value);
    }
}

pub(super) fn round(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

impl Work<'_, '_> {
    /// "turn the flats on the ground floor into shops".
    fn flats_to_shops(&mut self, clause: &Clause) -> Step<()> {
        let mut dwellings: Vec<String> = clause.dwellings.iter().map(ToString::to_string).collect();
        if dwellings.is_empty() && clause.storeys.is_empty() {
            let snapshot = self.snapshot();
            let rooms = self
                .selection()
                .iter()
                .filter(|id| spatial::type_of(&snapshot, **id).as_deref() == Some(types::ROOM));
            dwellings = rooms.map(ToString::to_string).collect();
        }
        let mut storeys = self.storeys(clause)?;
        // "the flat on the ground floor" is one of them.
        let one = clause.thing(Thing::Dwelling) && !clause.plural(Thing::Dwelling);
        if one && dwellings.is_empty() && !clause.all() {
            let there: BTreeSet<String> = self
                .places()
                .into_iter()
                .filter(|p| storeys.is_empty() || storeys.iter().any(|l| l.id == p.storey))
                .filter(|p| !p.dwelling.is_empty())
                .filter(|p| uses::of_name(&p.dwelling) != Some(Use::Shop))
                .map(|p| p.dwelling)
                .collect();
            let said = clause
                .measures
                .iter()
                .any(|m| m.value >= there.len() as f64);
            if there.len() > 1 && !said {
                let list: Vec<String> = there.iter().cloned().collect();
                return self.ask(
                    &Message {
                        message_id: "ab-assist-ask-which-opening",
                    },
                    &[
                        ("count", &there.len().to_string()),
                        ("list", &list.join(", ")),
                    ],
                );
            }
        }
        if dwellings.is_empty() && storeys.is_empty() {
            self.assume(
                &Message {
                    message_id: "ab-assist-assume-ground-shops",
                },
                &[],
            );
            let mut ground = clause.clone();
            ground.storeys = vec![(StoreyRef::Place(Floor::Ground), Case::default())];
            storeys = self.storeys(&ground)?;
        }
        if storeys.is_empty() {
            self.call("convert_to_shops", json!({ "dwellings": dwellings }))?;
        }
        for level in storeys {
            let mut input = json!({ "storey": level.id.to_string() });
            if !dwellings.is_empty() {
                input["dwellings"] = json!(dwellings);
            }
            self.call("convert_to_shops", input)?;
        }
        Ok(())
    }

    pub(super) fn edit(&mut self, clause: &Clause, before: &[ObjectId]) -> Step<()> {
        let Some(act) = clause.act() else {
            return Err(Stop::Unread);
        };
        if clause.new_building(act) {
            return Err(Stop::Unread);
        }
        if converts_flats(clause, act) {
            let shop = |r: &RoomRef| r.use_ == Some(Use::Shop);
            if !clause.rooms.is_empty() && clause.rooms.iter().all(shop) {
                return self.flats_to_shops(clause);
            }
            self.explained = true;
            return self.refuse(
                &Message {
                    message_id: "ab-assist-say-convert-flats",
                },
                &[],
            );
        }
        if converts(clause, act) {
            self.explained = true;
            return self.refuse(
                &Message {
                    message_id: "ab-assist-say-convert",
                },
                &[],
            );
        }
        let in_garage = self.in_garage(clause, act);
        let clause = in_garage.as_ref().unwrap_or(clause);
        let what = subject(clause, act);
        if !clause.without.is_empty()
            && clause.rooms.is_empty()
            && (what == Subject::Furniture || act == Act::Add)
        {
            // The tools take the rooms that are left, not the one that is not.
            let levels = self.storeys(clause)?;
            let mut places = self.places();
            places.retain(|p| levels.is_empty() || levels.iter().any(|l| l.id == p.storey));
            let mut clause = clause.clone();
            clause.rooms.push(RoomRef {
                ids: places.iter().map(|p| p.id).collect(),
                ..RoomRef::default()
            });
            return self.edit(&clause, before);
        }
        if clause.foreign && what != Subject::Name {
            return self.other_thing(clause);
        }
        if act == Act::Add {
            if clause.thing(Thing::Name) {
                return Err(Stop::Unread);
            }
            // "a large window" has no size to work with.
            let words: Vec<String> = clause.adjective_words().map(str::to_owned).collect();
            self.unknown.extend(words);
        }
        // Numbers that are no lengths: a pitch, a new room number, a wall type.
        let lengths = clause.dims.iter().all(|d| *d != Dim::Pitch)
            && !matches!(what, Subject::Roof | Subject::Name | Subject::Climbs)
            && !(what == Subject::Walls && act == Act::Make);
        let bare = clause
            .measures
            .iter()
            .find(|m| m.unit.is_none() && m.value.abs() > 0.0);
        if let Some(measure) = bare.filter(|_| lengths) {
            let (said, taken) = (measure.text.clone(), self.number(measure.value));
            self.assume(
                &Message {
                    message_id: "ab-assist-assume-unit",
                },
                &[("said", &said), ("meters", &taken)],
            );
        }
        match what {
            Subject::Openings => {
                let kinds = clause.openings();
                if kinds.len() < 2 {
                    return self.openings(clause, act);
                }
                for kind in kinds {
                    self.openings(&clause.only(kind), act)?;
                }
                Ok(())
            }
            Subject::Furniture => self.furniture(clause, act),
            Subject::Parts => self.parts(clause),
            Subject::Balcony => self.balcony(clause, act),
            Subject::Outside => self.outbuilding(clause, act),
            Subject::Roof => self.roof(clause, act),
            Subject::Name => self.rename(clause, before),
            Subject::Climbs => self.climbs(clause, act),
            Subject::Walls => self.walls(clause, act),
            Subject::Storeys => self.storey(clause, act),
            Subject::Outline => self.outline(clause, act),
            Subject::Rooms => self.room_edit(clause, act, before),
            Subject::Picked => self.picked(clause, act),
        }
    }

    /// The first length of the request; the usual unit is meters.
    fn length(clause: &Clause) -> Option<&Measure> {
        clause.measures.iter().find(|m| m.is_length())
    }

    /// Refuses a request about everything when a word of it could have meant less.
    fn wide(&mut self, clause: &Clause) -> Step<()> {
        if clause
            .unknown
            .iter()
            .any(|w| w.chars().any(char::is_alphanumeric))
        {
            self.other_thing(clause)
        } else {
            Ok(())
        }
    }

    /// Refuses a request with a word that may name what it is really about.
    fn other_thing(&mut self, clause: &Clause) -> Step<()> {
        let words: Vec<&str> = clause
            .unknown
            .iter()
            .map(String::as_str)
            .filter(|w| w.chars().any(char::is_alphanumeric))
            .collect();
        self.explained = true;
        self.refuse(
            &Message {
                message_id: "ab-assist-say-too-wide",
            },
            &[("words", &words.join(" · "))],
        )
    }

    pub(super) fn side(&self, clause: &Clause) -> Step<Option<&'static str>> {
        match clause.sides.first() {
            Some(side) => Ok(Some(side)),
            None if clause.has(Lex::OtherSide) => self.ask(
                &Message {
                    message_id: "ab-assist-ask-side",
                },
                &[],
            ),
            None => Ok(None),
        }
    }

    pub(super) fn asked_side(&self, clause: &Clause) -> Step<&'static str> {
        match self.side(clause)? {
            Some(side) => Ok(side),
            None => self.ask(
                &Message {
                    message_id: "ab-assist-ask-side",
                },
                &[],
            ),
        }
    }

    fn building_of(&self, level: &Level) -> Value {
        level.building.map_or(Value::Null, |b| json!(b.to_string()))
    }

    /// The building the request names, or the one of the storeys.
    pub(super) fn building(&self, clause: &Clause) -> Step<Option<Value>> {
        if let Some((_, name)) = clause.named.iter().find(|(k, _)| *k == Named::Building) {
            return Ok(Some(json!(name)));
        }
        Ok(self.storeys(clause)?.first().map(|l| self.building_of(l)))
    }

    // ---- Doors, windows and openings

    fn openings(&mut self, clause: &Clause, act: Act) -> Step<()> {
        if act == Act::Add || act == Act::Connect {
            let kind = opening_kind(clause).unwrap_or("window");
            if kind == "door" && self.to_garage(clause) {
                return self.garage_door(clause);
            }
            return self.new_opening(clause, kind);
        }
        // "delete the sliding door" says which one, "make it sliding" what it becomes.
        let which = clause.leaf.filter(|_| {
            matches!(act, Act::Delete | Act::Move)
                || act.sign().is_some()
                || !clause.measures.is_empty()
        });
        let found = self.found_openings(clause, act, which)?;
        let ids: Vec<ObjectId> = found.iter().map(|f| f.id).collect();
        match act {
            Act::Delete => {
                let kind = found[0].kind;
                let input = json!({ "action": "remove", "kind": kind, "openings": text_of(&ids) });
                self.call("edit_openings", input)?;
                Ok(())
            }
            Act::Move => self.move_objects(clause, &ids),
            _ => {
                let leaf = clause.leaf.filter(|_| which.is_none());
                let sizes = self.opening_sizes(clause, act, leaf.is_some())?;
                self.resize_openings(&found, &sizes, leaf, sign(act))?;
                self.cite(
                    &Message {
                        message_id: "ab-assist-cite-openings",
                    },
                    ids,
                );
                Ok(())
            }
        }
    }

    /// The doors, windows or openings the request is about; `which` is how they open.
    fn found_openings(
        &mut self,
        clause: &Clause,
        act: Act,
        which: Option<&str>,
    ) -> Step<Vec<ask::Found>> {
        let kind = opening_kind(clause).unwrap_or("window");
        let rooms = self.rooms(clause)?;
        // The side a window moves to is not the one it is on.
        let side = if act == Act::Move {
            None
        } else {
            self.side(clause)?
        };
        let levels = self.storeys(clause)?;
        let snapshot = self.snapshot();
        let named: Vec<String> = clause
            .named
            .iter()
            .filter(|(k, _)| *k == Named::Opening)
            .map(|(_, n)| plain(n))
            .collect();
        let picked = clause.has(Lex::Picked);
        let front = clause.thing(Thing::FrontDoor);
        let (exterior, interior) = (clause.has(Lex::Exterior), clause.has(Lex::Interior));
        let mut found = Vec::new();
        for level in self.levels() {
            if !levels.is_empty() && !levels.iter().any(|l| l.id == level.id) {
                continue;
            }
            for item in ask::openings(&snapshot, level.id) {
                let in_room = |group: &Vec<Place>| group.iter().any(|p| item.rooms.contains(&p.id));
                // Between two rooms means in the wall of both.
                let beside = if rooms.len() == 2 && clause.has(Lex::Between) {
                    rooms.iter().all(in_room)
                } else {
                    rooms.is_empty() || rooms.iter().any(in_room)
                };
                let selected = self.selection().contains(&item.id);
                if (named.is_empty() && item.kind != kind)
                    || (!named.is_empty() && !named.contains(&plain(&item.name)))
                    || !beside
                    || item.rooms.iter().any(|r| self.without.contains(r))
                    || which.is_some_and(|w| w != item.operation)
                    || side.is_some_and(|s| item.facade != Some(s))
                    || ((front || exterior) && item.facade.is_none())
                    || (interior && item.facade.is_some())
                    || (picked && rooms.is_empty() && !selected)
                {
                    continue;
                }
                found.push(item);
            }
        }
        if found.is_empty() {
            return self.refuse(
                &Message {
                    message_id: "ab-assist-say-no-opening",
                },
                &[],
            );
        }
        let all = clause.all()
            || clause.plural(Thing::Window)
            || clause.plural(Thing::Door)
            || clause.plural(Thing::Opening);
        let scoped = !rooms.is_empty()
            || side.is_some()
            || !levels.is_empty()
            || picked
            || front
            || !named.is_empty();
        if !scoped {
            self.wide(clause)?;
        }
        // "it" is the one of the request before.
        if found.len() > 1 && !all && clause.has(Lex::It) {
            let last = |f: &ask::Found| self.memory.openings.contains(&f.id);
            if found.iter().any(last) {
                found.retain(last);
                return Ok(found);
            }
        }
        // "the window" of a wall with three windows is not one of them.
        if found.len() > 1 && !all && !picked && named.is_empty() {
            let list: Vec<String> = found.iter().take(12).map(|f| f.name.clone()).collect();
            let args = [
                ("count", &*found.len().to_string()),
                ("list", &list.join(", ")),
            ];
            return self.ask(
                &Message {
                    message_id: "ab-assist-ask-which-opening",
                },
                &args,
            );
        }
        self.memory.rooms = rooms.iter().flatten().map(|p| p.id).collect();
        Ok(found)
    }

    /// The sizes the request gives: which one, its value, and whether it is the new size. A
    /// negative value is a part of the old size.
    fn opening_sizes(
        &mut self,
        clause: &Clause,
        act: Act,
        enough: bool,
    ) -> Step<Vec<(&'static str, f64, bool)>> {
        let mut sizes = Vec::new();
        let usual = match act {
            Act::Raise | Act::Lower => None,
            _ => Some(Dim::Width),
        };
        let word = clause.dims.first().copied();
        for measure in clause
            .measures
            .iter()
            .filter(|m| m.is_length() || m.is(Unit::Percent))
        {
            let key = match measure.dim.or(word).or(usual) {
                Some(Dim::Height) => "height",
                Some(Dim::Sill) => "sill",
                Some(_) => "width",
                // Higher up, or taller?
                None => {
                    return self.ask(
                        &Message {
                            message_id: "ab-assist-ask-height-or-sill",
                        },
                        &[],
                    );
                }
            };
            let to = measure.to || (act.sign().is_none() && !measure.by);
            let value = if measure.is(Unit::Percent) {
                -measure.value.abs() / 100.0
            } else {
                measure.value
            };
            sizes.push((key, value, to));
        }
        if sizes.is_empty() && !enough {
            if act.sign().is_none() {
                return self.ask(
                    &Message {
                        message_id: "ab-assist-ask-how-large",
                    },
                    &[],
                );
            }
            let key = match word {
                Some(Dim::Height) => "height",
                Some(Dim::Sill) => "sill",
                Some(_) => "width",
                None if usual.is_none() => {
                    return self.ask(
                        &Message {
                            message_id: "ab-assist-ask-height-or-sill",
                        },
                        &[],
                    );
                }
                None => "width",
            };
            sizes.push((key, STEP, false));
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

    fn resize_openings(
        &mut self,
        found: &[ask::Found],
        sizes: &[(&str, f64, bool)],
        leaf: Option<&str>,
        sign: f64,
    ) -> Step<()> {
        let mut input = Map::new();
        put(&mut input, "operation", leaf.map(|l| json!(l)));
        // The tool sets a size; those with one size now get one new size together.
        let mut groups: BTreeMap<String, (Map<String, Value>, Vec<ObjectId>)> = BTreeMap::new();
        for item in found {
            let mut input = input.clone();
            for (key, value, to) in sizes {
                let old = match *key {
                    "height" => item.height,
                    "sill" => item.sill,
                    _ => item.width,
                };
                let by = if *value < 0.0 { old * -value } else { *value };
                let new = if *to { *value } else { old + sign * by };
                input.insert((*key).to_owned(), json!(round(new)));
            }
            groups
                .entry(Value::Object(input.clone()).to_string())
                .or_insert_with(|| (input, Vec::new()))
                .1
                .push(item.id);
        }
        // Told as one change, as it was asked.
        let (mut changed, mut left) = (0, Vec::new());
        for (mut input, ids) in groups.into_values() {
            input.insert("action".into(), json!("change"));
            input.insert("kind".into(), json!(found[0].kind));
            input.insert("openings".into(), text_of(&ids));
            match self.run_tool("edit_openings", &Value::Object(input))? {
                Ok(answer) => {
                    let out = answer["left_out"].as_array().cloned().unwrap_or_default();
                    changed += ids.len().saturating_sub(out.len());
                    left.extend(out);
                }
                Err(reason) => left.push(json!(reason)),
            }
        }
        if changed == 0 {
            let reasons: Vec<&str> = left.iter().filter_map(Value::as_str).collect();
            let line = self.told_refused(&reasons.join("; "));
            self.lines.push(line);
            return Ok(());
        }
        let (count, of) = (changed.to_string(), found.len().to_string());
        let done = if changed == found.len() {
            self.say(
                &Message {
                    message_id: "ab-assist-did-changed",
                },
                &[("count", &count)],
            )
        } else {
            let args = [("count", count.as_str()), ("of", of.as_str())];
            self.say(
                &Message {
                    message_id: "ab-assist-did-changed-some",
                },
                &args,
            )
        };
        let line = self.told_done("edit_openings", &json!({ "done": done, "left_out": left }));
        self.lines.push(line);
        Ok(())
    }

    fn new_opening(&mut self, clause: &Clause, kind: &str) -> Step<()> {
        let rooms = self.rooms(clause)?;
        let side = self.side(clause)?;
        let levels = self.storeys(clause)?;
        let mut input = sizes_of(clause);
        // "bahçeye kapı": a garden is outside.
        let outside = clause.has(Lex::Outside)
            || clause.has(Lex::Outward)
            || clause.has(Lex::Exterior)
            || clause.thing(Thing::FrontDoor)
            || clause.parts.contains(&Part::Site)
            || side.is_some();
        let flat: Vec<Place> = rooms.iter().flatten().cloned().collect();
        self.memory.rooms = flat.iter().map(|p| p.id).collect();
        if kind != "window" && !outside {
            let (room, with) = match flat.as_slice() {
                [a, b] => (a.clone(), b.clone()),
                [one] => {
                    let question = self.say(
                        &Message {
                            message_id: "ab-assist-ask-door-to",
                        },
                        &[("room", &one.label())],
                    );
                    let beside = self.beside(one, None);
                    let chosen = self.choice_with(question + &listed(&beside), beside)?;
                    (one.clone(), chosen[0].clone())
                }
                _ => {
                    return self.ask(
                        &Message {
                            message_id: "ab-assist-ask-between-rooms",
                        },
                        &[],
                    );
                }
            };
            return self.connect(
                clause,
                kind,
                &room,
                &json!(with.id.to_string()),
                input.get("width"),
            );
        }
        if kind != "window" && flat.len() == 1 && side.is_none() {
            return self.connect(
                clause,
                kind,
                &flat[0],
                &json!("outside"),
                input.get("width"),
            );
        }
        if flat.is_empty() && side.is_none() && levels.is_empty() && !clause.all() {
            return self.ask(
                &Message {
                    message_id: "ab-assist-ask-which-rooms",
                },
                &[],
            );
        }
        input.insert("action".into(), json!("add"));
        input.insert("kind".into(), json!(kind));
        put(&mut input, "operation", clause.leaf.map(|l| json!(l)));
        put(&mut input, "side", side.map(|s| json!(s)));
        put(
            &mut input,
            "count",
            clause.count.filter(|c| *c > 1).map(|c| json!(c)),
        );
        if !flat.is_empty() {
            input.insert("rooms".into(), text_of(&self.memory.rooms));
            self.call("edit_openings", Value::Object(input))?;
            return Ok(());
        }
        let levels = if levels.is_empty() {
            self.levels()
        } else {
            levels
        };
        // Each storey answers for itself: what was done comes first.
        let several = levels.len() > 1;
        let mut refused = Vec::new();
        for level in levels {
            input.insert("storey".into(), json!(level.id.to_string()));
            let at = self.lines.len();
            let done = self.call("edit_openings", Value::Object(input.clone()))?;
            if several && let Some(line) = self.lines.get_mut(at) {
                *line = format!("{}: {line}", level.name);
            }
            if done.is_none() {
                refused.extend(self.lines.drain(at..));
            }
        }
        self.lines.extend(refused);
        Ok(())
    }

    fn connect(
        &mut self,
        clause: &Clause,
        kind: &str,
        room: &Place,
        with: &Value,
        width: Option<&Value>,
    ) -> Step<()> {
        let joint = match clause.leaf {
            _ if kind == "opening" => "opening",
            Some("double_swing") => "double_door",
            Some("sliding" | "folding") => "sliding_door",
            _ => "door",
        };
        let mut input = Map::new();
        input.insert("room".into(), json!(room.id.to_string()));
        input.insert("with".into(), with.clone());
        input.insert("kind".into(), json!(joint));
        put(&mut input, "width", width.cloned());
        self.call("connect_rooms", Value::Object(input))?;
        Ok(())
    }

    /// The rooms beside a room, on one side of it or on all.
    pub(super) fn beside(&self, room: &Place, side: Option<&str>) -> Vec<Place> {
        let beside =
            ask::room(&self.snapshot(), room.storey, room.id).map_or_else(Vec::new, |r| r.1);
        let near = |p: &Place| {
            beside
                .iter()
                .any(|(id, at)| *id == p.id && side.is_none_or(|s| s == *at))
        };
        self.places().into_iter().filter(near).collect()
    }

    // ---- Furniture, parts, balconies, roof

    /// One kind of furniture in a room: put there, moved to another wall, taken away.
    fn pieces(&mut self, clause: &Clause, act: Act) -> Step<()> {
        let action = match act {
            Act::Add => "add",
            Act::Move => "move",
            Act::Delete => "remove",
            _ => return Err(Stop::Unread),
        };
        // No tool gives a piece a size.
        if !clause.measures.is_empty() {
            return Err(Stop::Unread);
        }
        // "a desk in room 107 and a bookshelf in room 102"
        let each = clause.rooms.len() > 1;
        if each && clause.rooms.len() != clause.pieces.len() {
            return Err(Stop::Unread);
        }
        let rooms = self.rooms(clause)?;
        if rooms.is_empty() {
            return self.ask(
                &Message {
                    message_id: "ab-assist-ask-which-rooms",
                },
                &[],
            );
        }
        let side = match act {
            Act::Move => Some(self.asked_side(clause)?),
            _ => self.side(clause)?,
        };
        self.memory.rooms = rooms.iter().flatten().map(|p| p.id).collect();
        let several = clause.all() || clause.count.is_some_and(|n| n > 1);
        let times = clause.count.filter(|_| act == Act::Add).unwrap_or(1);
        for (k, (piece, plural)) in clause.pieces.iter().enumerate() {
            for room in &rooms[if each { k } else { 0 }] {
                let mut input = Map::new();
                put(&mut input, "action", Some(json!(action)));
                put(&mut input, "piece", Some(json!(piece)));
                put(&mut input, "room", Some(json!(room.id.to_string())));
                put(&mut input, "side", side.map(|s| json!(s)));
                let all = act != Act::Add && (several || *plural);
                put(&mut input, "all", all.then_some(Value::Bool(true)));
                for _ in 0..times.min(12) {
                    let input = Value::Object(input.clone());
                    if self.call("edit_furniture", input)?.is_none() {
                        break;
                    }
                }
            }
        }
        Ok(())
    }

    fn furniture(&mut self, clause: &Clause, act: Act) -> Step<()> {
        if !clause.pieces.is_empty() {
            return self.pieces(clause, act);
        }
        let rooms: Vec<Place> = self.rooms(clause)?.into_iter().flatten().collect();
        let levels = self.storeys(clause)?;
        let clear = matches!(act, Act::Delete | Act::Clear);
        let every = clause.all() || clause.thing(Thing::Building);
        if rooms.is_empty() && levels.is_empty() && !every {
            return self.ask(
                &Message {
                    message_id: "ab-assist-ask-which-rooms",
                },
                &[],
            );
        }
        self.memory.rooms = rooms.iter().map(|p| p.id).collect();
        let mut input = json!({ "clear": clear });
        if !rooms.is_empty() {
            input["rooms"] = text_of(&self.memory.rooms);
        }
        if rooms.is_empty() && !levels.is_empty() {
            for level in levels {
                input["storey"] = json!(level.id.to_string());
                self.call("furnish_rooms", input.clone())?;
            }
            return Ok(());
        }
        self.wide(clause)?;
        self.call("furnish_rooms", input)?;
        Ok(())
    }

    fn parts(&mut self, clause: &Clause) -> Step<()> {
        let mut parts = clause.parts.clone();
        parts.sort();
        parts.dedup();
        if parts.is_empty() {
            if !clause.thing(Thing::Building) && !clause.all() {
                return Err(Stop::Unread);
            }
            parts = Part::ALL.to_vec();
        }
        parts.retain(|p| !self.completed.contains(p));
        if parts.is_empty() {
            return Ok(());
        }
        self.completed.extend(&parts);
        let rules = if self.turkish { "tr" } else { "default" };
        let Some(answer) = self.call_quietly(
            "complete_project",
            json!({ "parts": parts, "rules": rules }),
        )?
        else {
            return Ok(());
        };
        let names: Vec<String> = parts
            .iter()
            .map(|p| {
                let message = match p {
                    Part::Site => Message {
                        message_id: "ab-assist-part-site",
                    },
                    Part::Structure => Message {
                        message_id: "ab-assist-part-structure",
                    },
                    Part::Services => Message {
                        message_id: "ab-assist-part-services",
                    },
                    Part::Drawings => Message {
                        message_id: "ab-assist-part-drawings",
                    },
                };
                self.say(&message, &[])
            })
            .collect();
        let list = names.join(", ");
        let line = if answer["commands"].as_u64() == Some(0) {
            self.say(
                &Message {
                    message_id: "ab-assist-say-parts-there",
                },
                &[("parts", &list)],
            )
        } else {
            self.say(
                &Message {
                    message_id: "ab-assist-say-parts",
                },
                &[("parts", &list)],
            )
        };
        self.lines.push(line);
        Ok(())
    }

    /// Runs a tool whose answer has its own words.
    fn call_quietly(&mut self, tool: &str, input: Value) -> Step<Option<Value>> {
        let answer = self.call(tool, input)?;
        if answer.is_some() {
            self.lines.pop();
        }
        Ok(answer)
    }

    fn roof(&mut self, clause: &Clause, act: Act) -> Step<()> {
        if act == Act::Delete {
            return self.refuse(
                &Message {
                    message_id: "ab-assist-say-roof-stays",
                },
                &[],
            );
        }
        let storeys: Vec<ObjectId> = spatial::objects(&self.snapshot(), types::STOREY)
            .iter()
            .map(|s| s.id)
            .collect();
        let now = ask::roof(&self.snapshot(), &storeys);
        // "make the roof flat": the word for a dwelling as well.
        let flat = !self.turkish && clause.thing(Thing::Dwelling);
        let shape = clause.shape.or(flat.then_some("flat"));
        let mut input = Map::new();
        for measure in &clause.measures {
            let over = measure.dim == Some(Dim::Overhang)
                || measure.is(Unit::Meter)
                || measure.is(Unit::Centimeter);
            let to = measure.to || (act.sign().is_none() && !measure.by);
            let old = now.map_or(
                0.0,
                |(_, pitch, overhang)| if over { overhang } else { pitch },
            );
            // The number alone is a pitch in degrees, whatever `in_meters` made of it.
            let value = match measure.unit {
                None => measure
                    .text
                    .replace(',', ".")
                    .parse()
                    .unwrap_or(measure.value),
                _ => measure.value,
            };
            let value = if to { value } else { old + sign(act) * value };
            input.insert(
                if over { "overhang" } else { "pitch" }.to_owned(),
                json!(round(value)),
            );
        }
        let shape = match (shape, now) {
            (Some(shape), _) => shape,
            (None, Some((shape, ..))) if !input.is_empty() && shape != "flat" => shape,
            _ => {
                return self.ask(
                    &Message {
                        message_id: "ab-assist-ask-roof",
                    },
                    &[],
                );
            }
        };
        input.insert("shape".into(), json!(shape));
        put(&mut input, "side", self.side(clause)?.map(|s| json!(s)));
        put(&mut input, "building", self.building(clause)?);
        self.call("replace_roof", Value::Object(input))?;
        Ok(())
    }

    // ---- Storeys and the outline

    fn storey(&mut self, clause: &Clause, act: Act) -> Step<()> {
        let levels = self.storeys(clause)?;
        if act == Act::Add {
            return self.new_storey(clause, &levels);
        }
        let all = self.levels();
        let named = |t: &Self| -> Step<Vec<Level>> {
            if !levels.is_empty() {
                return Ok(levels.clone());
            }
            if clause.all() || clause.plural(Thing::Storey) || all.len() == 1 {
                return Ok(all.clone());
            }
            let list: Vec<&str> = all.iter().map(|l| l.name.as_str()).collect();
            t.ask(
                &Message {
                    message_id: "ab-assist-ask-which-storey",
                },
                &[("list", &list.join(", "))],
            )
        };
        if act == Act::Delete {
            if levels.is_empty() && (clause.all() || clause.count.is_some_and(|c| c > 1)) {
                let list: Vec<&str> = all.iter().map(|l| l.name.as_str()).collect();
                return self.ask(
                    &Message {
                        message_id: "ab-assist-ask-which-storey",
                    },
                    &[("list", &list.join(", "))],
                );
            }
            // From the top, so that each one still has what it carries.
            for level in named(self)?.iter().rev() {
                self.call("remove_storey", json!({ "storey": level.id.to_string() }))?;
            }
            return Ok(());
        }
        // "make the building 5 storeys high"
        if let (Act::Make, Some(count), true) = (act, clause.count, clause.measures.is_empty()) {
            let more = count.saturating_sub(all.len());
            if more == 0 {
                return self.ask(
                    &Message {
                        message_id: "ab-assist-ask-which-storey",
                    },
                    &[(
                        "list",
                        &all.iter()
                            .map(|l| l.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", "),
                    )],
                );
            }
            let mut clause = clause.clone();
            clause.count = Some(more);
            return self.new_storey(&clause, &[]);
        }
        let about_height =
            matches!(act, Act::Raise | Act::Lower) || clause.dims.contains(&Dim::Height);
        if !about_height {
            return Err(Stop::Unread);
        }
        let targets = named(self)?;
        let Some(measure) = Self::length(clause) else {
            return self.ask(
                &Message {
                    message_id: "ab-assist-ask-how-high",
                },
                &[],
            );
        };
        let to = measure.to || (act.sign().is_none() && !measure.by);
        for level in targets {
            let height = if to {
                measure.value
            } else {
                level.height + sign(act) * measure.value
            };
            self.call(
                "set_storey_height",
                json!({ "storey": level.id.to_string(), "height": round(height) }),
            )?;
        }
        Ok(())
    }

    fn new_storey(&mut self, clause: &Clause, levels: &[Level]) -> Step<()> {
        let all = self.levels();
        let Some(top) = all.last().cloned() else {
            return self.refuse(
                &Message {
                    message_id: "ab-assist-say-no-building",
                },
                &[],
            );
        };
        let mut input = Map::new();
        let mut like = levels.first().cloned();
        if clause.has(Lex::Between) || clause.has(Lex::Above) {
            // The lower one of two stands below the new storey.
            let below = all
                .iter()
                .find(|l| levels.iter().any(|w| w.id == l.id))
                .cloned();
            put(
                &mut input,
                "above",
                below.as_ref().map(|l| json!(l.id.to_string())),
            );
            like = below;
        }
        let like = like.unwrap_or_else(|| top.clone());
        if levels.is_empty() || !clause.has(Lex::Like) {
            self.assume(
                &Message {
                    message_id: "ab-assist-assume-like",
                },
                &[("storey", &like.name)],
            );
        }
        input.insert("copy_of".into(), json!(like.id.to_string()));
        put(
            &mut input,
            "count",
            clause.count.filter(|c| *c > 1).map(|c| json!(c)),
        );
        put(
            &mut input,
            "height",
            Self::length(clause).map(|m| json!(m.value)),
        );
        self.call("add_storey", Value::Object(input))?;
        Ok(())
    }

    fn outline(&mut self, clause: &Clause, act: Act) -> Step<()> {
        if !(act.sign().is_some() || matches!(act, Act::Move | Act::Make)) {
            return if act == Act::Delete {
                self.refuse(
                    &Message {
                        message_id: "ab-assist-say-building-stays",
                    },
                    &[],
                )
            } else {
                Err(Stop::Unread)
            };
        }
        let side = self.asked_side(clause)?;
        let Some(measure) = Self::length(clause) else {
            return self.ask(
                &Message {
                    message_id: "ab-assist-ask-how-far",
                },
                &[],
            );
        };
        let inward = clause.has(Lex::Inward) || clause.sides.get(1) == Some(&opposite(side));
        let by = measure.value * sign(act) * if inward { -1.0 } else { 1.0 };
        let mut input = Map::new();
        input.insert("side".into(), json!(side));
        input.insert("distance".into(), json!(round(by)));
        put(&mut input, "building", self.building(clause)?);
        self.call("extend_building", Value::Object(input))?;
        Ok(())
    }

    // ---- Walls

    fn walls(&mut self, clause: &Clause, act: Act) -> Step<()> {
        let snapshot = self.snapshot();
        let picked: Vec<ObjectId> = if clause.has(Lex::Picked) {
            self.selection()
                .iter()
                .copied()
                .filter(|id| spatial::type_of(&snapshot, *id).as_deref() == Some(types::WALL))
                .collect()
        } else {
            Vec::new()
        };
        let named: Vec<&String> = clause
            .named
            .iter()
            .filter(|(k, _)| *k == Named::Wall)
            .map(|(_, n)| n)
            .collect();
        let kind = clause
            .named
            .iter()
            .find(|(k, _)| *k == Named::Type)
            .map(|(_, n)| n.clone());
        if kind.is_some() || clause.thing(Thing::Type) || matches!(act, Act::Change | Act::Make) {
            return self.wall_type(clause, kind, &picked, &named);
        }
        if clause.has(Lex::Picked) && picked.is_empty() && clause.rooms.is_empty() {
            return self.ask(
                &Message {
                    message_id: "ab-assist-ask-nothing-selected",
                },
                &[],
            );
        }
        let level = self
            .storeys(clause)?
            .first()
            .map(|l| json!(l.id.to_string()));
        if picked.is_empty() && named.is_empty() {
            return self.room_wall(clause, act);
        }
        let mut input = Map::new();
        if act == Act::Delete {
            let list: Vec<String> = picked
                .iter()
                .map(ToString::to_string)
                .chain(named.iter().map(|n| (*n).clone()))
                .collect();
            input.insert("walls".into(), json!(list));
            input.insert("delete".into(), json!(true));
            put(&mut input, "storey", level);
            self.call("change_walls", Value::Object(input))?;
            return Ok(());
        }
        let Some(measure) = Self::length(clause) else {
            return self.ask(
                &Message {
                    message_id: "ab-assist-ask-how-far",
                },
                &[],
            );
        };
        let toward = match clause.rooms.first() {
            Some(_) => json!(self.rooms_of(clause, 0)?[0].id.to_string()),
            None => json!(self.asked_side(clause)?),
        };
        let wall = picked
            .first()
            .map(ToString::to_string)
            .or_else(|| named.first().map(|n| (*n).clone()));
        input.insert("wall".into(), json!(wall));
        input.insert("distance".into(), json!(measure.value));
        input.insert("toward".into(), toward);
        put(&mut input, "storey", level);
        self.call("move_wall", Value::Object(input))?;
        Ok(())
    }

    /// The wall of a room, or between two.
    fn room_wall(&mut self, clause: &Clause, act: Act) -> Step<()> {
        let rooms: Vec<Place> = self.rooms(clause)?.into_iter().flatten().collect();
        let outer = clause.has(Lex::Exterior) || clause.thing(Thing::Facade);
        if rooms.is_empty() {
            if outer || !clause.sides.is_empty() {
                return self.outline(clause, act);
            }
            return self.ask(
                &Message {
                    message_id: "ab-assist-ask-which-wall",
                },
                &[],
            );
        }
        self.memory.rooms = rooms.iter().map(|p| p.id).collect();
        if act == Act::Delete {
            return self.merge(&rooms, None, self.side(clause)?);
        }
        let Some(measure) = Self::length(clause) else {
            return self.ask(
                &Message {
                    message_id: "ab-assist-ask-how-far",
                },
                &[],
            );
        };
        if let [one] = rooms.as_slice() {
            let side = self.asked_side(clause)?;
            let inward = clause.has(Lex::Inward)
                || clause.sides.get(1) == Some(&opposite(side))
                || act.sign() == Some(-1.0);
            let by = if inward {
                -measure.value
            } else {
                measure.value
            };
            self.call(
                "resize_room",
                json!({ "room": one.id.to_string(), "side": side, "distance": by }),
            )?;
            return Ok(());
        }
        // "the wall between A and B toward B": the third room, or the one with that ending.
        let heads = clause.rooms.iter().position(|r| r.case.to);
        let toward = match (rooms.get(2), clause.sides.first(), heads) {
            (Some(room), ..) => json!(room.id.to_string()),
            (_, Some(side), _) => json!(side),
            (_, _, Some(k)) if rooms.len() == clause.rooms.len() => json!(rooms[k].id.to_string()),
            _ => {
                let question = self.say(
                    &Message {
                        message_id: "ab-assist-ask-toward",
                    },
                    &[],
                );
                let both = rooms[..2].to_vec();
                let chosen = self.choice_with(question + &listed(&both), both)?;
                json!(chosen[0].id.to_string())
            }
        };
        self.call(
            "move_wall",
            json!({
                "between": [rooms[0].id.to_string(), rooms[1].id.to_string()],
                "distance": measure.value,
                "toward": toward,
            }),
        )?;
        Ok(())
    }

    fn wall_type(
        &mut self,
        clause: &Clause,
        kind: Option<String>,
        picked: &[ObjectId],
        named: &[&String],
    ) -> Step<()> {
        let snapshot = self.snapshot();
        let Some(kind) = kind else {
            let list: Vec<String> = spatial::objects(&snapshot, types::WALL_TYPE)
                .iter()
                .filter_map(|o| types::text(&o.values, 0).map(str::to_owned))
                .collect();
            return self.ask(
                &Message {
                    message_id: "ab-assist-ask-wall-type",
                },
                &[("list", &list.join(", "))],
            );
        };
        let mut input = Map::new();
        input.insert("type".into(), json!(kind));
        let walls: Vec<String> = picked
            .iter()
            .map(ToString::to_string)
            .chain(named.iter().map(|n| (*n).clone()))
            .collect();
        if !walls.is_empty() {
            input.insert("walls".into(), json!(walls));
        } else if !clause.rooms.is_empty() {
            let side = self.side(clause)?;
            let rooms: Vec<Place> = self.rooms(clause)?.into_iter().flatten().collect();
            let mut around: Vec<ObjectId> = rooms
                .iter()
                .flat_map(|r| ask::walls(&snapshot, r.storey, r.id))
                .filter(|(_, at)| side.is_none_or(|s| s == *at))
                .map(|(id, _)| id)
                .collect();
            around.sort();
            around.dedup();
            input.insert("walls".into(), text_of(&around));
            self.call("change_walls", Value::Object(input))?;
            return Ok(());
        } else if !self.without.is_empty() {
            let levels = self.storeys(clause)?;
            let mut around: Vec<ObjectId> = Vec::new();
            for level in self.levels() {
                if !levels.is_empty() && !levels.iter().any(|l| l.id == level.id) {
                    continue;
                }
                let outer = ask::outer_walls(&snapshot, level.id);
                let kept: Vec<ObjectId> = self
                    .without
                    .iter()
                    .flat_map(|r| ask::walls(&snapshot, level.id, *r))
                    .map(|(id, _)| id)
                    .collect();
                for place in self.places().iter().filter(|p| p.storey == level.id) {
                    around.extend(
                        ask::walls(&snapshot, level.id, place.id)
                            .into_iter()
                            .map(|(id, _)| id)
                            .filter(|w| !kept.contains(w))
                            .filter(|w| !clause.has(Lex::Exterior) || outer.contains(w))
                            .filter(|w| !clause.has(Lex::Interior) || !outer.contains(w)),
                    );
                }
            }
            around.sort();
            around.dedup();
            input.insert("walls".into(), text_of(&around));
            self.call("change_walls", Value::Object(input))?;
            return Ok(());
        } else if clause.has(Lex::Exterior) || clause.has(Lex::Interior) {
            let which = if clause.has(Lex::Exterior) {
                "exterior"
            } else {
                "interior"
            };
            input.insert("which".into(), json!(which));
        } else {
            return self.ask(
                &Message {
                    message_id: "ab-assist-ask-which-walls",
                },
                &[],
            );
        }
        let levels = self.storeys(clause)?;
        if levels.is_empty() {
            self.wide(clause)?;
            self.call("change_walls", Value::Object(input))?;
            return Ok(());
        }
        for level in levels {
            input.insert("storey".into(), json!(level.id.to_string()));
            self.call("change_walls", Value::Object(input.clone()))?;
        }
        Ok(())
    }

    // ---- Rooms

    fn room_edit(&mut self, clause: &Clause, act: Act, before: &[ObjectId]) -> Step<()> {
        if clause.rooms.is_empty() {
            // "every room", or a room that is not said.
            if !(clause.all() || clause.plural(Thing::Room)) {
                return self.ask(
                    &Message {
                        message_id: "ab-assist-ask-which-rooms",
                    },
                    &[],
                );
            }
            self.wide(clause)?;
            let levels = self.storeys(clause)?;
            let ids = self
                .places()
                .into_iter()
                .filter(|p| levels.is_empty() || levels.iter().any(|l| l.id == p.storey))
                .map(|p| p.id)
                .collect();
            let mut clause = clause.clone();
            clause.rooms = vec![RoomRef {
                ids,
                ..RoomRef::default()
            }];
            return self.room_edit(&clause, act, before);
        }
        let last = clause.rooms.len() - 1;
        let new_use = clause.rooms[last].use_.is_some()
            || !clause.rooms[last].which.is_empty()
            || clause.rooms[last].name.is_some();
        match act {
            Act::Split | Act::Add => self.split(clause, act),
            Act::Merge => {
                let rooms: Vec<Place> = self.rooms(clause)?.into_iter().flatten().collect();
                // The room the others go into stays.
                let into = clause.rooms.iter().position(|r| r.case.to).or_else(|| {
                    let at = clause.items.iter().position(|i| plain(&i.text) == "into")?;
                    (!self.turkish && at > 0).then_some(last)
                });
                self.merge(
                    &rooms,
                    into.filter(|_| rooms.len() == clause.rooms.len()),
                    None,
                )
            }
            Act::Connect => self.new_opening(clause, "door"),
            Act::Delete => {
                let rooms: Vec<Place> = self.rooms(clause)?.into_iter().flatten().collect();
                for room in rooms {
                    self.merge(&[room], None, None)?;
                }
                Ok(())
            }
            Act::Change | Act::Make if clause.measures.is_empty() && last > 0 && new_use => {
                self.new_use(clause, last)
            }
            // "take the wall away and make it an open kitchen"
            Act::Change | Act::Make
                if clause.measures.is_empty()
                    && new_use
                    && !clause.rooms[last].case.object
                    && !before.is_empty() =>
            {
                let mut clause = clause.clone();
                clause.rooms.insert(
                    0,
                    RoomRef {
                        ids: before.to_vec(),
                        ..RoomRef::default()
                    },
                );
                self.new_use(&clause, 1)
            }
            Act::Change | Act::Make if clause.measures.is_empty() => self.ask(
                &Message {
                    message_id: "ab-assist-ask-change-room",
                },
                &[],
            ),
            Act::Move | Act::Complete | Act::List | Act::Undo => Err(Stop::Unread),
            _ => self.resize(clause, act),
        }
    }

    fn resize(&mut self, clause: &Clause, act: Act) -> Step<()> {
        let rooms: Vec<Place> = self.rooms(clause)?.into_iter().flatten().collect();
        let side = self.side(clause)?;
        self.memory.rooms = rooms.iter().map(|p| p.id).collect();
        let snapshot = self.snapshot();
        let measures: Vec<Option<&Measure>> = if clause.measures.is_empty() {
            if act == Act::Make {
                return self.ask(
                    &Message {
                        message_id: "ab-assist-ask-how-large",
                    },
                    &[],
                );
            }
            vec![None]
        } else {
            clause.measures.iter().map(Some).collect()
        };
        for room in &rooms {
            for measure in &measures {
                let mut input = Map::new();
                input.insert("room".into(), json!(room.id.to_string()));
                put(&mut input, "side", side.map(|s| json!(s)));
                let area = room.area.unwrap_or(0.0);
                let to = measure.is_some_and(|m| m.to || (act.sign().is_none() && !m.by));
                match measure {
                    Some(m) if m.is(Unit::Square) => {
                        if to {
                            input.insert("area".into(), json!(m.value));
                        } else {
                            input.insert("add_area".into(), json!(sign(act) * m.value));
                        }
                    }
                    Some(m) if m.is(Unit::Percent) => {
                        let more = area * m.value / 100.0;
                        input.insert("add_area".into(), json!(round(sign(act) * more)));
                    }
                    Some(m) if m.is(Unit::Degree) => return Err(Stop::Unread),
                    None => {
                        let most = ((area * PART * 2.0).round() / 2.0).max(0.5);
                        let Some(more) = self.good_size(room, &input, sign(act), most)? else {
                            continue;
                        };
                        input.insert("add_area".into(), json!(sign(act) * more));
                        let shown = self.number(more);
                        self.assume(
                            &Message {
                                message_id: "ab-assist-assume-area",
                            },
                            &[("size", &shown)],
                        );
                    }
                    Some(m) if side.is_some() && !to => {
                        input.insert("distance".into(), json!(sign(act) * m.value));
                    }
                    Some(m) => {
                        input.remove("side");
                        let Some((size, _)) = ask::room(&snapshot, room.storey, room.id) else {
                            return self.refuse(
                                &Message {
                                    message_id: "ab-assist-why-not-closed",
                                },
                                &[],
                            );
                        };
                        let dim = m.dim.or(clause.dims.first().copied());
                        // "4 x 5 m" is a width and a depth here.
                        let deep = matches!(dim, Some(Dim::Depth | Dim::Height))
                            || (dim.is_none() && matches!(act, Act::Lengthen | Act::Shorten));
                        let at = usize::from(deep);
                        let value = if to {
                            m.value
                        } else {
                            size[at] + sign(act) * m.value
                        };
                        input.insert(["width", "depth"][at].to_owned(), json!(round(value)));
                        let message = if deep {
                            Message {
                                message_id: "ab-assist-assume-depth",
                            }
                        } else {
                            Message {
                                message_id: "ab-assist-assume-width",
                            }
                        };
                        self.assume(&message, &[]);
                    }
                }
                self.call("resize_room", Value::Object(input))?;
            }
        }
        Ok(())
    }

    /// The largest change up to `most` m² that brings no new problem and takes no furniture away.
    /// None fits: that is said, with what would help.
    fn good_size(
        &mut self,
        room: &Place,
        input: &Map<String, Value>,
        sign: f64,
        most: f64,
    ) -> Step<Option<f64>> {
        let mut input = input.clone();
        let before = self.run.toolbox.workspace.calls.len();
        let (mut harm, mut refused) = (Vec::new(), None);
        let mut size = most;
        loop {
            self.cancel.check().map_err(Stop::Error)?;
            input.insert("add_area".into(), json!(sign * size));
            let answer = self.run.toolbox.call("resize_room", &json!(input));
            self.run.toolbox.back_to(before).map_err(Stop::Refuse)?;
            match answer {
                Ok(value) => {
                    harm = self.harm(&value);
                    if harm.is_empty() {
                        return Ok(Some(size));
                    }
                }
                Err(reason) => refused = refused.or(Some((size, reason))),
            }
            if size < 1.5 {
                break;
            }
            size -= 0.5;
        }
        if harm.is_empty() {
            if let Some((size, reason)) = refused {
                input.insert("add_area".into(), json!(sign * size));
                self.tell("resize_room", &json!(input), Err(reason));
            }
            return Ok(None);
        }
        let shown = self.number(size);
        let line = self.say(
            &Message {
                message_id: "ab-assist-say-no-good-size",
            },
            &[
                ("room", &room.label()),
                ("size", &shown),
                ("list", &harm.join("; ")),
            ],
        );
        self.lines.push(line);
        // An outer wall can give the room more without taking it from the others.
        let snapshot = self.snapshot();
        let side = ask::outer_sides(&snapshot, room.storey, room.id)
            .first()
            .copied();
        if let (Some(side), Some((long, _)), true) =
            (side, ask::room(&snapshot, room.storey, room.id), sign > 0.0)
        {
            let along = long[usize::from(matches!(side, "east" | "west"))];
            let out = (most / along.max(1.0) * 10.0).ceil() / 10.0;
            let input = json!({ "room": room.id.to_string() });
            let line = self.offer_facade(&input, side, out);
            self.lines.extend(line);
        }
        Ok(None)
    }

    /// What an edit made worse: rooms below the usual size or without a door, new warnings and
    /// furniture that found no place.
    fn harm(&self, value: &Value) -> Vec<String> {
        let texts = |key: &str| value[key].as_array().into_iter().flatten();
        let mut out: Vec<String> = texts("below_the_usual_minimum")
            .chain(
                texts("furniture").filter(|t| t.as_str().is_some_and(|t| t.contains("taken away"))),
            )
            .filter_map(Value::as_str)
            .map(|t| told(t, self.turkish))
            .collect();
        let shut: Vec<&str> = texts("rooms_without_a_door_now")
            .filter_map(Value::as_str)
            .collect();
        if !shut.is_empty() {
            out.push(self.say(
                &Message {
                    message_id: "ab-assist-say-no-door-now",
                },
                &[("list", &shut.join(", "))],
            ));
        }
        let warnings = texts("new_warnings").filter_map(|w| w["problem"].as_str());
        out.extend(warnings.map(|t| told(t, self.turkish)));
        out
    }

    /// Makes one room of several; `stays` is the place of the one the others go into.
    fn merge(&mut self, rooms: &[Place], stays: Option<usize>, side: Option<&str>) -> Step<()> {
        let mut rooms = rooms.to_vec();
        if let [one] = rooms.as_slice() {
            let one = one.clone();
            let question = self.say(
                &Message {
                    message_id: "ab-assist-ask-merge-with",
                },
                &[("room", &one.label())],
            );
            let beside = self.beside(&one, side);
            if beside.is_empty() {
                return self.refuse(
                    &Message {
                        message_id: "ab-assist-say-no-neighbour",
                    },
                    &[("room", &one.label())],
                );
            }
            let chosen = self.choice_with(question + &listed(&beside), beside)?;
            // The room that was named goes, the other one stays.
            rooms = vec![chosen[0].clone(), one];
        } else if let Some(k) = stays {
            let room = rooms.remove(k);
            rooms.insert(0, room);
        }
        let Some((first, others)) = rooms.split_first() else {
            return Err(Stop::Unread);
        };
        self.memory.rooms = vec![first.id];
        for other in others {
            self.call(
                "merge_rooms",
                json!({ "room": first.id.to_string(), "with": other.id.to_string() }),
            )?;
        }
        Ok(())
    }

    /// One room into two. With two rooms in the request one is there and the other is new.
    fn split(&mut self, clause: &Clause, act: Act) -> Step<()> {
        let all = self.places();
        let there =
            |r: &RoomRef| !r.ids.is_empty() || r.picked || all.iter().any(|p| super::fits(p, r));
        let (host, new) = match clause.rooms.as_slice() {
            [_] if act == Act::Split => (0, None),
            [one] => {
                return self.ask(
                    &Message {
                        message_id: "ab-assist-ask-split-which",
                    },
                    &[("room", &one.text)],
                );
            }
            [a, b, ..] if b.case.from || (!a.case.from && !there(a) && there(b)) => (1, Some(0)),
            // "a storage off the kitchen": in English the new one comes first.
            [a, b, ..] if !self.turkish && there(a) && there(b) => (1, Some(0)),
            _ => (0, Some(1)),
        };
        // Three parts and more need more than one wall.
        let parts = clause.measures.iter().find(|m| m.unit.is_none() && !m.by);
        if parts.is_some_and(|m| m.value >= 3.0) {
            return self.refuse(
                &Message {
                    message_id: "ab-assist-say-two-parts",
                },
                &[],
            );
        }
        let rooms = self.rooms_of(clause, host)?;
        let side = self.side(clause)?;
        self.memory.rooms = rooms.iter().map(|p| p.id).collect();
        for room in rooms {
            let mut input = Map::new();
            input.insert("room".into(), json!(room.id.to_string()));
            put(&mut input, "side", side.map(|s| json!(s)));
            for measure in clause.measures.iter().filter(|m| m.unit.is_some()) {
                let key = if measure.is(Unit::Square) {
                    "area"
                } else {
                    "size"
                };
                input.insert(key.to_owned(), json!(measure.value));
            }
            if let Some(k) = new {
                self.name_use(&clause.rooms[k], &mut input);
            }
            let answer = self.call("split_room", Value::Object(input))?;
            self.memory.made = answer.and_then(|a| a["new_room"].as_str()?.parse().ok());
        }
        Ok(())
    }

    /// The use and the name of a room that is not there yet.
    fn name_use(&self, room: &RoomRef, input: &mut Map<String, Value>) {
        let use_ = room
            .use_
            .or_else(|| room.name.as_deref().and_then(uses::of_name))
            .or_else(|| uses::of_name(&room.text));
        put(input, "use", use_.map(|u| json!(u)));
        // The name as it was said, without the ending of the sentence: "misafir odasına çevir".
        let case = room.case;
        let bare = !(case.to || case.from || case.at || case.with || case.object || case.plural);
        let text = match room.text.rsplit_once(' ') {
            Some((first, last)) if plain(last).starts_with("oda") => format!("{first} odası"),
            _ if bare || use_.is_none() => room.text.clone(),
            _ => return,
        };
        put(
            input,
            "name",
            capital(&text, self.turkish).map(|n| json!(n)),
        );
    }

    fn new_use(&mut self, clause: &Clause, last: usize) -> Step<()> {
        let mut input = Map::new();
        self.name_use(&clause.rooms[last], &mut input);
        let mut rooms = Vec::new();
        for k in 0..last {
            rooms.extend(self.rooms_of(clause, k)?);
        }
        self.memory.rooms = rooms.iter().map(|p| p.id).collect();
        for room in rooms {
            input.insert("room".into(), json!(room.id.to_string()));
            self.call("change_room", Value::Object(input.clone()))?;
        }
        Ok(())
    }

    fn rename(&mut self, clause: &Clause, before: &[ObjectId]) -> Step<()> {
        // What stands between the word for a name and the verb; after "to" in English.
        let is = |item: &super::words::Item, things: &[Thing]| {
            things.iter().any(|t| item.is(Lex::Thing(*t)))
        };
        let items = &clause.items;
        let start = if self.turkish {
            items
                .iter()
                .position(|i| is(i, &[Thing::Name, Thing::Number]) || i.case.to)
        } else {
            items
                .iter()
                .rposition(|i| i.is(Lex::To))
                .or_else(|| {
                    items
                        .iter()
                        .position(|i| is(i, &[Thing::Name, Thing::Number]))
                })
                // "call it Studio"
                .or_else(|| items.iter().position(|i| i.is(Lex::It)))
        };
        // A room after that word is the new name, not the room that gets it.
        let room = match (clause.rooms.first(), self.memory.made, before) {
            (_, Some(made), _) if clause.has(Lex::New) => made,
            (Some(first), ..) if start.is_none_or(|s| first.at <= s) => {
                self.rooms_of(clause, 0)?[0].id
            }
            (_, _, [one]) => *one,
            _ => {
                return self.ask(
                    &Message {
                        message_id: "ab-assist-ask-which-rooms",
                    },
                    &[],
                );
            }
        };
        let words: Vec<&str> = items
            .iter()
            .skip(start.map_or(usize::MAX, |s| s + 1))
            .take_while(|i| !matches!(i.mean, Mean::Lex(Lex::Do(_))) && plain(&i.text) != "olarak")
            .map(|i| i.text.as_str())
            .collect();
        let text = clause
            .quote
            .clone()
            .or_else(|| capital(&words.join(" "), self.turkish));
        let Some(text) = text else {
            return self.ask(
                &Message {
                    message_id: "ab-assist-ask-name",
                },
                &[],
            );
        };
        self.explained = true;
        self.memory.rooms = vec![room];
        let field = if clause.thing(Thing::Number) {
            "number"
        } else {
            "name"
        };
        let mut input = json!({ "room": room.to_string() });
        input[field] = json!(text);
        self.call("change_room", input)?;
        Ok(())
    }

    // ---- What is selected

    fn picked(&mut self, clause: &Clause, act: Act) -> Step<()> {
        if !clause.has(Lex::Picked) {
            return Err(Stop::Unread);
        }
        let objects = self.selection().to_vec();
        if objects.is_empty() {
            return self.ask(
                &Message {
                    message_id: "ab-assist-ask-nothing-selected",
                },
                &[],
            );
        }
        let snapshot = self.snapshot();
        let of = |key: &str| {
            objects
                .iter()
                .all(|id| spatial::type_of(&snapshot, *id).as_deref() == Some(key))
        };
        // The words for a kind choose the tool: "this" with a room selected is a room.
        for (key, thing) in [
            (types::ROOM, Thing::Room),
            (types::WALL, Thing::Wall),
            (types::WINDOW, Thing::Window),
            (types::DOOR, Thing::Door),
        ] {
            if of(key) {
                let mut clause = clause.clone();
                let case = Case {
                    plural: objects.len() > 1,
                    ..Case::default()
                };
                clause.things.push((thing, case));
                if thing == Thing::Room {
                    clause.lean(&objects);
                }
                return self.edit(&clause, &[]);
            }
        }
        match act {
            Act::Delete => {
                let command = json!({
                    "command": "archbuilder.object.delete", "selection": text_of(&objects),
                });
                if self.call_quietly("run_command", command)?.is_some() {
                    let count = objects.len().to_string();
                    let message = Message {
                        message_id: "ab-assist-say-deleted",
                    };
                    let line = self.say(&message, &[("count", &count)]);
                    self.lines.push(line);
                }
                Ok(())
            }
            Act::Move => self.move_objects(clause, &objects),
            _ => Err(Stop::Unread),
        }
    }

    fn move_objects(&mut self, clause: &Clause, objects: &[ObjectId]) -> Step<()> {
        let side = self.asked_side(clause)?;
        let Some(by) = Self::length(clause).map(|m| m.value) else {
            return self.ask(
                &Message {
                    message_id: "ab-assist-ask-how-far",
                },
                &[],
            );
        };
        let by = match side {
            "north" => [0.0, by],
            "south" => [0.0, -by],
            "east" => [by, 0.0],
            _ => [-by, 0.0],
        };
        let command = json!({
            "command": "archbuilder.modify.move",
            "params": { "objects": text_of(objects), "displacement": by },
        });
        if self.call_quietly("run_command", command)?.is_some() {
            let count = objects.len().to_string();
            let line = self.say(
                &Message {
                    message_id: "ab-assist-say-moved",
                },
                &[("count", &count)],
            );
            self.lines.push(line);
        }
        Ok(())
    }
}

/// The choices of a question below it.
fn listed(places: &[Place]) -> String {
    let list: Vec<String> = places.iter().map(|p| format!("- {}", p.label())).collect();
    format!("\n\n{}", list.join("\n"))
}

/// The text with a capital first letter; none when it is empty.
pub(super) fn capital(text: &str, turkish: bool) -> Option<String> {
    let mut chars = text.trim().chars();
    let first = chars.next()?;
    let mut out: String = match first {
        'i' if turkish => "İ".to_owned(),
        'ı' => "I".to_owned(),
        c => c.to_uppercase().collect(),
    };
    out.push_str(chars.as_str());
    Some(out)
}

/// The sizes of a window or door that a clause names.
fn sizes_of(clause: &Clause) -> Map<String, Value> {
    let lengths = clause.measures.iter().filter(|m| m.is_length());
    lengths
        .map(|measure| {
            let key = match measure.dim {
                Some(Dim::Height) => "height",
                Some(Dim::Sill) => "sill",
                _ => "width",
            };
            (key.to_owned(), json!(measure.value))
        })
        .collect()
}
