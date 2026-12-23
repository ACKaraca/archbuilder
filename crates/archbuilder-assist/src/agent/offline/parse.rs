//! A sentence cut into requests, and each request as what is to be done, to what, and how much.

use arc_base::ObjectId;

use super::words::{Act, Ask, Case, Dim, Floor, Item, Lex, Mean, Name, Thing, Unit, plain, read};
use crate::complete::Part;
use crate::outside::Kind;
use crate::plan::Use;

/// What a name of the document belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Named {
    Room,
    RoomNumber,
    Storey,
    Type,
    Wall,
    Opening,
    Building,
    /// A stair or an elevator, by the number in its name.
    Climb,
    /// What stands beside the house, by the number in its name.
    Outside,
}

/// The names of the document, for one language.
#[derive(Debug, Default)]
pub(super) struct Names {
    pub(super) list: Vec<(Named, String)>,
    words: [Vec<Name>; 2],
}

impl Names {
    pub(super) fn new(list: Vec<(Named, String)>) -> Self {
        let words = [false, true].map(|tr| {
            list.iter()
                .map(|(kind, name)| match kind {
                    // A number alone is read with what stands around it.
                    Named::RoomNumber if name.parse::<f64>().is_ok() => Name::default(),
                    _ => Name::new(name, tr),
                })
                .collect()
        });
        Self { list, words }
    }

    fn has_number(&self, number: &str) -> bool {
        let number = plain(number);
        self.list
            .iter()
            .any(|(k, n)| *k == Named::RoomNumber && plain(n) == number)
    }
}

/// A storey as the sentence names it.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum StoreyRef {
    Named(String),
    Number(u32),
    Place(Floor),
    /// The selected one.
    This,
}

/// A room, or several, as the sentence names them.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct RoomRef {
    pub(super) name: Option<String>,
    pub(super) use_: Option<Use>,
    /// Words of which the name has one: `ebeveyn`, `child`.
    pub(super) which: Vec<&'static [&'static str]>,
    pub(super) number: Option<String>,
    pub(super) nth: Option<u32>,
    pub(super) picked: bool,
    pub(super) case: Case,
    /// Its place in the request.
    pub(super) at: usize,
    /// Rooms that are known already.
    pub(super) ids: Vec<ObjectId>,
    /// As it was written.
    pub(super) text: String,
}

/// An amount in meters, square meters, degrees or percent.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Measure {
    pub(super) value: f64,
    pub(super) unit: Option<Unit>,
    /// Whether it is the new size, not a difference.
    pub(super) to: bool,
    pub(super) by: bool,
    /// Whether it is what something is compared with.
    pub(super) than: bool,
    pub(super) dim: Option<Dim>,
    pub(super) text: String,
}

impl Measure {
    pub(super) fn is_length(&self) -> bool {
        matches!(
            self.unit,
            None | Some(Unit::Meter | Unit::Centimeter | Unit::Millimeter)
        )
    }

    pub(super) fn is(&self, unit: Unit) -> bool {
        self.unit == Some(unit)
    }
}

/// One request.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Clause {
    pub(super) dos: Vec<Act>,
    pub(super) adjectives: Vec<Act>,
    pub(super) ask: Option<Ask>,
    pub(super) things: Vec<(Thing, Case)>,
    pub(super) rooms: Vec<RoomRef>,
    pub(super) storeys: Vec<(StoreyRef, Case)>,
    pub(super) dwellings: Vec<u32>,
    pub(super) sides: Vec<&'static str>,
    pub(super) dims: Vec<Dim>,
    pub(super) measures: Vec<Measure>,
    pub(super) count: Option<usize>,
    pub(super) parts: Vec<Part>,
    /// Furniture by the piece, and whether all of the kind are meant: `sandalyeleri`.
    pub(super) pieces: Vec<(&'static str, bool)>,
    pub(super) shape: Option<&'static str>,
    pub(super) leaf: Option<&'static str>,
    pub(super) named: Vec<(Named, String)>,
    pub(super) quote: Option<String>,
    /// A place in an order that belongs to no room or storey: `ilki`, `the second`.
    nth: Option<u32>,
    /// The single words that only say yes or no to something, without their place.
    flags: Vec<Lex>,
    pub(super) unknown: Vec<String>,
    /// A word without a meaning that names a part of something: `mutfağın tezgahını`.
    pub(super) foreign: bool,
    pub(super) items: Vec<Item>,
    pub(super) turkish: bool,
    /// The rooms and storeys that are left as they are.
    pub(super) without: Vec<ObjectId>,
}

impl Clause {
    pub(super) fn has(&self, lex: Lex) -> bool {
        self.flags.contains(&lex)
    }

    pub(super) fn thing(&self, thing: Thing) -> bool {
        self.things.iter().any(|(t, _)| *t == thing)
    }

    /// What beside the house it names.
    pub(super) fn outside(&self) -> Option<Kind> {
        self.things.iter().find_map(|(t, _)| match t {
            Thing::Outside(kind) => Some(*kind),
            _ => None,
        })
    }

    /// Whether what stands beside the house is only told of the building: "a house with a pool",
    /// "havuzlu ev".
    fn has_outside(&self) -> bool {
        let with = self.items.iter().position(|i| i.is(Lex::With));
        self.items.iter().enumerate().any(|(k, i)| {
            matches!(i.mean, Mean::Lex(Lex::Thing(Thing::Outside(_))))
                && if self.turkish {
                    ["li", "lu"].iter().any(|e| plain(&i.text).ends_with(e))
                } else {
                    with.is_some_and(|w| w < k)
                }
        })
    }

    /// Whether the thing stands in the plural.
    pub(super) fn plural(&self, thing: Thing) -> bool {
        self.things.iter().any(|(t, c)| *t == thing && c.plural)
    }

    /// Whether it picks what it changes by a size: "delete the rooms smaller than 5 m²".
    pub(super) fn has_condition(&self, act: Act) -> bool {
        let own = self.dos.contains(&act) && !matches!(act, Act::Make | Act::Add);
        self.measures.iter().any(|m| m.than) || (own && !self.adjectives.is_empty())
    }

    /// "from 90 cm to 1 m" is the size after it.
    pub(super) fn drop_old_size(&mut self) {
        if self.measures.iter().any(|m| m.to) {
            self.measures.retain(|m| !m.than);
        }
    }

    /// The kinds of doors, windows and openings it names.
    pub(super) fn openings(&self) -> Vec<Thing> {
        let kinds = [Thing::FrontDoor, Thing::Door, Thing::Window, Thing::Opening];
        kinds.into_iter().filter(|k| self.thing(*k)).collect()
    }

    /// The request for one kind of opening only.
    pub(super) fn only(&self, kind: Thing) -> Self {
        let mut out = self.clone();
        let others = self.openings();
        out.things
            .retain(|(t, _)| *t == kind || !others.contains(t));
        out
    }

    /// Makes what is selected the target.
    pub(super) fn pick(&mut self) {
        self.flags.push(Lex::Picked);
    }

    /// The words that say how large something is meant to be: `büyük`.
    pub(super) fn adjective_words(&self) -> impl Iterator<Item = &str> {
        let adjective = |i: &&Item| matches!(i.mean, Mean::Lex(Lex::As(_)));
        self.items.iter().filter(adjective).map(|i| i.text.as_str())
    }

    /// Whether every one is meant.
    pub(super) fn all(&self) -> bool {
        self.has(Lex::All)
    }

    /// What is to be done.
    pub(super) fn act(&self) -> Option<Act> {
        let own = |a: &&Act| !matches!(a, Act::Make | Act::List);
        // The verb of a Turkish sentence is the last word, of an English one the first.
        let named = if self.turkish {
            self.dos.iter().rev().find(own)
        } else {
            self.dos.iter().find(own)
        };
        if let Some(act) = named {
            // "20 metrekareye çıkar" sets a size.
            let sized = self.measures.iter().any(|m| m.unit.is_some() || m.to);
            if *act == Act::Delete && self.turkish && sized {
                return Some(Act::Make);
            }
            // "adını Ofis koy" gives a name.
            let named = |i: &Item| {
                i.is(Lex::Thing(Thing::Name)) && matches!(&*plain(&i.text), "adini" | "ismini")
            };
            if *act == Act::Add && self.turkish && self.items.iter().any(named) {
                return Some(Act::Rename);
            }
            // "pencereye 10 cm ekle" makes it larger.
            let onto = |(t, c): &(Thing, Case)| c.to && matches!(t, Thing::Window | Thing::Door);
            if *act == Act::Add && self.things.iter().any(onto) && !self.measures.is_empty() {
                return Some(Act::Grow);
            }
            if let (Act::Change, Some(how)) = (act, self.adjectives.first()) {
                return Some(*how);
            }
            return Some(*act);
        }
        if self.ask.is_some() || self.dos.contains(&Act::List) {
            return None;
        }
        // "the kitchen is narrow" says how it is, "wider" how it should be.
        let wished = self.wished().then(|| self.adjectives.first()).flatten();
        // "kitchen 20 m²" says enough, unless a word that was not understood could be the verb.
        let verb = |w: &String| w.chars().any(char::is_alphanumeric);
        let sized =
            !self.measures.is_empty() && self.has_target() && !self.unknown.iter().any(verb);
        wished
            .or_else(|| self.dos.iter().find(|a| **a == Act::Make))
            .copied()
            .or(sized.then_some(Act::Make))
            .or(self.copies_a_storey().then_some(Act::Add))
    }

    /// "4. katı kopyala", "copy the top floor": one like it is to be added.
    fn copies_a_storey(&self) -> bool {
        let copy = |i: &Item| {
            let text = plain(&i.text);
            i.is(Lex::Like) && (text == "copy" || text.starts_with("kopyala"))
        };
        let storey = self.thing(Thing::Storey) || !self.storeys.is_empty();
        storey && self.rooms.is_empty() && self.items.iter().any(copy)
    }

    /// Whether an adjective is a wish; in Turkish the bare word also says how a thing is.
    fn wished(&self) -> bool {
        !self.adjectives.is_empty()
            && (!self.turkish
                || self.has(Lex::More)
                || !self.measures.is_empty()
                || !self.dos.is_empty())
    }

    /// Whether it asks something and changes nothing.
    pub(super) fn asks(&self) -> bool {
        let figure = !self.dims.is_empty() && self.measures.is_empty() && self.has_target();
        self.act().is_none() && (self.ask.is_some() || self.dos.contains(&Act::List) || figure)
    }

    /// Whether it asks for a building, not for a change of one: "build a house".
    pub(super) fn new_building(&self, act: Act) -> bool {
        let whole =
            |t: &(Thing, Case)| t.0 == Thing::Building && !t.1.to && !t.1.from && !t.1.object;
        let parts = |t: &(Thing, Case)| {
            matches!(
                t.0,
                Thing::Building | Thing::Storey | Thing::Room | Thing::Dwelling
            ) || (matches!(t.0, Thing::Outside(_)) && self.has_outside())
        };
        matches!(act, Act::Add | Act::Make)
            && self.things.iter().any(whole)
            && self.things.iter().all(parts)
            && self.measures.iter().all(|m| !m.is_length())
            && self.sides.is_empty()
            && !self.has(Lex::Picked)
            && !self.has(Lex::It)
            && (act == Act::Add || self.rooms.is_empty() || self.count.is_some())
    }

    /// Whether it says to what something is to be done.
    pub(super) fn has_target(&self) -> bool {
        let thing = |t: &(Thing, Case)| {
            !matches!(
                t.0,
                Thing::Facade | Thing::Name | Thing::Type | Thing::Use | Thing::Number
            )
        };
        !self.rooms.is_empty()
            || self.things.iter().any(thing)
            || !self.storeys.is_empty()
            || !self.parts.is_empty()
            || !self.named.is_empty()
            || !self.dwellings.is_empty()
            || !self.pieces.is_empty()
            || self.shape.is_some()
            || self.has(Lex::Picked)
            || self.moves_facade()
    }

    /// Whether a facade of the building is what it is about: "kuzey cephesini dışarı al". The
    /// other words for a side also say in which direction something goes.
    pub(super) fn moves_facade(&self) -> bool {
        let named = |i: &Item| {
            let word = plain(&i.text);
            i.is(Lex::Thing(Thing::Facade))
                && (!self.turkish || i.case.object)
                && ["cephe", "facade"].iter().any(|w| word.starts_with(w))
        };
        self.rooms.is_empty()
            && !self.sides.is_empty()
            && self.items.iter().any(named)
            && self
                .things
                .iter()
                .all(|(t, _)| matches!(t, Thing::Facade | Thing::Building))
    }

    /// The request without its exception, and the rooms or storeys that are the exception:
    /// "mutfak hariç bütün kapılar", "all doors except the kitchen".
    pub(super) fn exception(&self, names: &Names) -> Option<(Self, Self)> {
        let at = self.items.iter().position(|i| i.is(Lex::Without))?;
        let place = |k: usize| match self.items[k].mean {
            Mean::Name(n) => names.list.get(n).is_some_and(|(kind, _)| {
                matches!(kind, Named::Room | Named::RoomNumber | Named::Storey)
            }),
            Mean::Number(_) => {
                let next = self.items.get(k + 1).map(|i| i.mean.clone());
                !matches!(next, Some(Mean::Lex(Lex::Unit(_))))
            }
            Mean::Lex(lex) => matches!(
                lex,
                Lex::Use(_)
                    | Lex::Which(_)
                    | Lex::Nth(_)
                    | Lex::Numbered
                    | Lex::Floor(_)
                    | Lex::Thing(Thing::Room | Thing::Storey | Thing::Dwelling)
                    | Lex::And
                    | Lex::Filler
            ),
            _ => false,
        };
        let (from, to) = if self.turkish {
            let mut from = at;
            // "zemin katta mutfak hariç": the storey is where the request is about.
            let apart = |k: usize| {
                let case = self.items[k].case;
                k + 1 != at && (case.at || case.to || case.from || case.object)
            };
            while from > 0 && place(from - 1) && !apart(from - 1) {
                from -= 1;
            }
            (from, at)
        } else {
            let mut to = at + 1;
            while to < self.items.len() && place(to) {
                to += 1;
            }
            (at + 1, to)
        };
        let out = clause(&self.items[from..to], self.turkish, names);
        let named = !out.rooms.is_empty() || !out.storeys.is_empty() || !out.dwellings.is_empty();
        let mut items = self.items.clone();
        items.drain(from.min(at)..to.max(at + 1));
        named.then(|| (clause(&items, self.turkish, names), out))
    }

    /// Whether it says "complete the project:" and `next` what of it.
    pub(super) fn only_opens(&self, next: &Self) -> bool {
        self.act() == Some(Act::Complete)
            && self.parts.is_empty()
            && !next.parts.is_empty()
            && matches!(next.act(), Some(Act::Add | Act::Complete))
            && next.items.iter().any(|i| i.text == ":")
    }

    /// Where in the sentence a thing stands.
    pub(super) fn place_of(&self, thing: Thing) -> Option<usize> {
        self.items.iter().position(|i| i.is(Lex::Thing(thing)))
    }

    pub(super) fn nth(&self) -> Option<u32> {
        self.nth
    }

    /// Whether "all" is said of the rooms, not of their doors and windows.
    pub(super) fn all_rooms(&self) -> bool {
        self.all()
            && ![Thing::Window, Thing::Door, Thing::Opening, Thing::Wall]
                .iter()
                .any(|t| self.thing(*t))
    }

    /// The request with more words, as an answer to a question gives them.
    pub(super) fn with(&self, more: &str, names: &Names) -> Self {
        let mut items = self.items.clone();
        let more = sentence(more, self.turkish, names).clauses;
        items.extend(more.into_iter().flat_map(|c| c.items));
        clause(&items, self.turkish, names)
    }

    /// The last request with what this one says in place of it: "one meter more".
    pub(super) fn over(&self, last: &Self, rooms: &[ObjectId]) -> Self {
        // A new name stands in this request, not in the last one.
        if self.thing(Thing::Name) || self.act() == Some(Act::Rename) {
            let mut out = self.clone();
            out.lean(rooms);
            return out;
        }
        let mut out = last.clone();
        if self.act().is_some() {
            out.dos.clone_from(&self.dos);
            out.adjectives.clone_from(&self.adjectives);
            // The old size is no part of "delete it".
            if self.act() == Some(Act::Delete) {
                out.measures.clear();
                out.dims.clear();
            }
        } else if out.act() == Some(Act::Make) {
            // "10 cm daha" after "90 cm yap" is a difference.
            out.dos = vec![Act::Grow];
        }
        if !self.measures.is_empty() || self.has(Lex::More) {
            let dim = last.measures.first().and_then(|m| m.dim);
            out.measures = self
                .measures
                .iter()
                .map(|m| Measure {
                    by: m.by || self.has(Lex::More) || self.act().is_none(),
                    dim: m
                        .dim
                        .or(dim.filter(|d| (*d == Dim::Area) == m.is(Unit::Square))),
                    ..m.clone()
                })
                .collect();
        }
        if !self.sides.is_empty() {
            out.sides.clone_from(&self.sides);
        }
        out.unknown.clone_from(&self.unknown);
        out.lean(rooms);
        out
    }

    /// Whether the last request is meant, done to the rooms or openings this one names.
    pub(super) fn repeats(&self) -> bool {
        // "bu katın aynısını ekle" copies something.
        let same = |i: &Item| i.is(Lex::Like) && plain(&i.text) == "aynisini";
        self.has(Lex::Same)
            || (self.act() == Some(Act::Make)
                && self.items.iter().any(same)
                && !self.rooms.is_empty())
    }

    /// The last request on what this one names; none where that says nothing: a name, two rooms
    /// that become one.
    pub(super) fn again(&self, last: &Self) -> Option<Self> {
        let act = last.act()?;
        let one = !matches!(act, Act::Rename | Act::Merge | Act::Connect);
        let named = !self.rooms.is_empty() || !self.named.is_empty();
        if !one || !named || last.thing(Thing::Name) || last.thing(Thing::Number) {
            return None;
        }
        // "çalışma odasını yatak odası yap": the last room is the new use.
        let becomes = matches!(act, Act::Make | Act::Change) && last.measures.is_empty();
        let kept = last.rooms.iter().skip(1).filter(|_| becomes).cloned();
        let rooms = self.rooms.iter().cloned().chain(kept).collect();
        let mut out = Self {
            rooms,
            storeys: self.storeys.clone(),
            dwellings: self.dwellings.clone(),
            named: self.named.clone(),
            unknown: self.unknown.clone(),
            without: self.without.clone(),
            ..last.clone()
        };
        if !self.sides.is_empty() {
            out.sides.clone_from(&self.sides);
        }
        out.flags.retain(|f| !matches!(f, Lex::It | Lex::Picked));
        Some(out)
    }

    /// Whether it adds one more of what stands in or at a room and does not say where.
    pub(super) fn one_more(&self) -> bool {
        let in_a_room = |(t, _): &(Thing, Case)| {
            matches!(
                t,
                Thing::Window | Thing::Door | Thing::Opening | Thing::Balcony | Thing::Furniture
            )
        };
        self.has(Lex::More)
            && self.act() == Some(Act::Add)
            && !self.things.is_empty()
            && self.things.iter().all(in_a_room)
            && self.storeys.is_empty()
            && self.dwellings.is_empty()
    }

    /// Makes the door or window of the request before the target.
    pub(super) fn same_opening(&mut self) {
        self.flags.push(Lex::It);
    }

    /// The rooms of the request before in place of those it names.
    pub(super) fn lean(&mut self, rooms: &[ObjectId]) {
        if rooms.is_empty() {
            return;
        }
        let one = |id: &ObjectId| RoomRef {
            ids: vec![*id],
            ..RoomRef::default()
        };
        self.rooms = rooms.iter().map(one).collect();
        self.storeys.clear();
        self.dwellings.clear();
    }

    /// All requests of an answer as one.
    pub(super) fn join(clauses: &[Self]) -> Self {
        let turkish = clauses.first().is_some_and(|c| c.turkish);
        let items: Vec<Item> = clauses.iter().flat_map(|c| c.items.clone()).collect();
        let mut out = clauses.first().cloned().unwrap_or_default();
        if clauses.len() > 1 {
            out = clause(&items, turkish, &Names::default());
            out.rooms = clauses.iter().flat_map(|c| c.rooms.clone()).collect();
        }
        out
    }

    fn has_act(&self) -> bool {
        !self.dos.is_empty() || self.ask.is_some() || (self.wished() && self.has_target())
    }

    pub(super) fn text(&self) -> String {
        self.items
            .iter()
            .map(|i| i.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
            .trim_matches([' ', ',', ';', '.'])
            .to_owned()
    }
}

/// The sentence in one language.
#[derive(Debug, Clone, Default)]
pub(super) struct Sentence {
    pub(super) clauses: Vec<Clause>,
    pub(super) turkish: bool,
}

impl Sentence {
    /// How many words had no meaning.
    fn unknown(&self) -> usize {
        self.clauses.iter().map(|c| c.unknown.len()).sum()
    }
}

/// Reads `text` in the language that leaves fewer words without a meaning; `turkish` when both
/// leave the same.
pub(super) fn sentence(text: &str, turkish: bool, names: &Names) -> Sentence {
    let [first, second] = [turkish, !turkish].map(|tr| in_language(text, tr, names));
    if second.unknown() < first.unknown() {
        second
    } else {
        first
    }
}

pub(super) fn in_language(text: &str, turkish: bool, names: &Names) -> Sentence {
    let items = read(text, turkish, &names.words[usize::from(turkish)]);
    let clauses = split(&items, turkish, names)
        .into_iter()
        .map(|part| clause(&part, turkish, names))
        .filter(|c| !c.items.is_empty())
        .collect();
    Sentence { clauses, turkish }
}

/// The parts of a text that each ask for one thing. A part without a verb belongs to the one
/// whose verb it shares: in Turkish the one after it, in English the one before it.
fn split(items: &[Item], turkish: bool, names: &Names) -> Vec<Vec<Item>> {
    let mut out: Vec<Vec<Item>> = Vec::new();
    for whole in items.split(|i| i.mean == Mean::Stop) {
        let mut parts: Vec<Vec<Item>> = vec![Vec::new()];
        for item in whole {
            let cut = item.is(Lex::And) || item.is(Lex::Then);
            if cut {
                parts.push(vec![item.clone()]);
            } else if let Some(last) = parts.last_mut() {
                last.push(item.clone());
            }
            // The verb ends a Turkish request: "salonu büyüt mutfağı küçült".
            let ends = turkish && matches!(item.mean, Mean::Lex(Lex::Do(_)));
            if item.case.joins || ends {
                parts.push(Vec::new());
            }
        }
        let acts = |part: &[Item]| clause(part, turkish, names).has_act();
        let mut joined: Vec<(Vec<Item>, bool)> = Vec::new();
        for part in parts {
            let act = acts(&part);
            // "ekler misin lütfen": what is left of a request says nothing by itself.
            if part.iter().all(|i| i.is(Lex::Filler))
                && let Some((last, _)) = joined.last_mut()
            {
                last.extend(part);
                continue;
            }
            // "mutfak biraz dar, 2 metrekare büyüt": how it is now is no part of the request.
            if turkish
                && act
                && let Some((last, false)) = joined.last_mut()
            {
                let state = |i: &Item| matches!(i.mean, Mean::Lex(Lex::As(_)));
                if last.iter().any(state) && clause(last, turkish, names).has_target() {
                    last.retain(|i| !state(i));
                }
            }
            // "ekle, 3 metre genişliğinde olsun" says how large the new one is.
            let detail = act
                && matches!(joined.last(), Some((last, true)) if {
                    let last = clause(last, turkish, names);
                    let part = clause(&part, turkish, names);
                    last.act() == Some(Act::Add)
                        && (!last.openings().is_empty()
                            || last.thing(Thing::Balcony)
                            || last.outside().is_some())
                        && part.act() == Some(Act::Make)
                        && !part.has_target()
                        && !part.measures.is_empty()
                });
            match joined.last_mut() {
                Some((last, true)) if detail => last.extend(part),
                Some((last, whole)) if !*whole || (!turkish && !act) => {
                    last.extend(part);
                    *whole |= act;
                }
                _ => joined.push((part, act)),
            }
        }
        // What is left over at the end shares the verb before it,
        // unless a word that was not understood may be its own.
        let strange = |part: &[Item]| {
            let part = clause(part, turkish, names);
            turkish && !part.unknown.is_empty() && !part.has(Lex::Except) && !part.has(Lex::Without)
        };
        if let [.., (_, true), (rest, false)] = joined.as_slice()
            && !strange(rest)
            && let Some((rest, _)) = joined.pop()
            && let Some((last, _)) = joined.last_mut()
        {
            last.extend(rest);
        }
        out.extend(joined.into_iter().map(|(part, _)| part));
    }
    out
}

/// A number of the text as a small whole number.
fn small(value: f64) -> Option<u32> {
    (value.fract() == 0.0 && (0.0..10_000.0).contains(&value))
        .then(|| format!("{value:.0}").parse().ok())
        .flatten()
}

/// Whether it stands between the two numbers of a size.
fn is_times(text: &str) -> bool {
    matches!(text, "x" | "X" | "×")
}

fn in_meters(value: f64, unit: Option<Unit>) -> f64 {
    match unit {
        Some(Unit::Centimeter) => value / 100.0,
        Some(Unit::Millimeter) => value / 1000.0,
        // Nobody asks for a door of 90 m.
        None if value >= 20.0 => value / 100.0,
        _ => value,
    }
}

/// The state of reading one request.
struct Scan<'a> {
    items: &'a [Item],
    names: &'a Names,
    out: Clause,
    /// What stands before the next room: its place in the order and the words that choose it.
    nth: Option<u32>,
    which: Vec<&'static [&'static str]>,
    /// The English word before a measure.
    before: Option<Lex>,
    /// The sizes and the words for them in their order; a size has its place in `measures`.
    order: Vec<Result<usize, Dim>>,
}

/// The items with each word for a piece of furniture as one where the request puts it somewhere,
/// and as a word without a meaning where it does not: "name the room Bookshelf".
fn with_pieces(items: &[Item], turkish: bool) -> Vec<Item> {
    let act = |k: usize| match items.get(k)?.mean {
        Mean::Lex(Lex::Do(act @ (Act::Add | Act::Move | Act::Delete))) => Some(act),
        _ => None,
    };
    let other = |i: &Item| {
        matches!(i.mean, Mean::Lex(Lex::Ask(_)))
            || i.is(Lex::Thing(Thing::Name))
            || i.is(Lex::Do(Act::Rename))
    };
    let put = (0..items.len()).any(|k| act(k).is_some()) && !items.iter().any(other);
    let mut out = items.to_vec();
    for (k, item) in out.iter_mut().enumerate() {
        // "yatak" and "lavabo" are rooms, but not in "yatak ekle" and "yatağı taşı".
        let piece = match item.mean {
            Mean::Lex(Lex::Use(Use::Bedroom)) => "bed",
            Mean::Lex(Lex::Use(Use::Wc)) if plain(&item.text).starts_with("lavabo") => "washbasin",
            Mean::Lex(Lex::Use(Use::Bath)) if plain(&item.text).starts_with("dus") => "shower",
            Mean::Lex(Lex::Piece(_)) if !put => {
                item.mean = Mean::Unknown;
                continue;
            }
            _ => continue,
        };
        let shifted = |k: usize| matches!(act(k), Some(Act::Move | Act::Delete));
        let object = item.case.object && (0..items.len()).any(shifted);
        let bare = !item.case.to && !item.case.at && act(k + 1).is_some();
        if turkish && put && !item.text.contains(' ') && (object || bare) {
            item.mean = Mean::Lex(Lex::Piece(piece));
        }
    }
    out
}

fn clause(items: &[Item], turkish: bool, names: &Names) -> Clause {
    let items = &with_pieces(items, turkish);
    let mut scan = Scan {
        items,
        names,
        out: Clause {
            items: items.to_vec(),
            turkish,
            ..Clause::default()
        },
        nth: None,
        which: Vec::new(),
        before: None,
        order: Vec::new(),
    };
    let mut at = 0;
    while at < items.len() {
        at += scan.step(at).max(1);
    }
    scan.dimensions();
    let nth = scan.nth;
    let mut out = scan.out;
    out.nth = nth;
    // `kitchen` in "this kitchen" is the selected one only when nothing else tells it apart.
    if out.has(Lex::Picked) && out.thing(Thing::Room) && out.rooms.is_empty() {
        out.rooms.push(RoomRef {
            picked: true,
            ..RoomRef::default()
        });
    }
    out
}

impl Scan<'_> {
    fn lex(&self, at: usize) -> Option<Lex> {
        match self.items.get(at)?.mean {
            Mean::Lex(lex) => Some(lex),
            _ => None,
        }
    }

    /// A number at `at` that is not the size of something.
    fn number(&self, at: usize) -> Option<(u32, &Item)> {
        let item = self.items.get(at)?;
        let Mean::Number(value) = item.mean else {
            return None;
        };
        let sized = matches!(self.lex(at + 1), Some(Lex::Unit(_)))
            || self.items.get(at + 1).is_some_and(|i| is_times(&i.text));
        (!sized && !item.nth)
            .then(|| small(value))
            .flatten()
            .map(|n| (n, item))
    }

    /// Takes in what stands at `at` and says how many items that were.
    fn step(&mut self, at: usize) -> usize {
        let item = &self.items[at];
        let lex = match &item.mean {
            Mean::Number(value) => return self.take_number(at, *value),
            Mean::Name(k) => return self.take_name(at, *k),
            Mean::Quote(text) => {
                self.out.quote = Some(text.clone());
                return 1;
            }
            Mean::Unknown | Mean::Stop => {
                let word = plain(&item.text);
                self.out.foreign |= if self.out.turkish {
                    word.len() > 3 && word.ends_with(['i', 'u'])
                } else {
                    at > 0 && word.len() > 2 && !matches!(self.lex(at - 1), Some(Lex::Do(_)))
                };
                self.out.unknown.push(item.text.clone());
                return 1;
            }
            Mean::Lex(lex) => *lex,
        };
        match lex {
            Lex::Do(act) => self.out.dos.push(act),
            Lex::As(act) => self.adjective(at, act),
            Lex::Ask(ask) => self.out.ask = self.out.ask.or(Some(ask)),
            Lex::Dim(dim) => self.dim(dim),
            Lex::Side(side) => self.out.sides.push(side),
            Lex::Part(part) => self.out.parts.push(part),
            Lex::Piece(piece) => self.out.pieces.push((piece, item.case.plural)),
            Lex::Shape(shape) => self.out.shape = Some(shape),
            Lex::Leaf(leaf) => self.out.leaf = Some(leaf),
            Lex::Nth(n) => return self.order(at, 1, n),
            Lex::Which(words) => {
                self.which.push(words);
                if !matches!(
                    self.lex(at + 1),
                    Some(Lex::Use(_) | Lex::Thing(Thing::Room) | Lex::Which(_))
                ) {
                    // "çocuk" by itself is a room for children.
                    self.room(at, 1, |_| {});
                }
            }
            Lex::Use(use_) => {
                let more = usize::from(self.lex(at + 1) == Some(Lex::Thing(Thing::Room)));
                return self.numbered(at, 1 + more, |r| r.use_ = Some(use_));
            }
            Lex::Floor(floor) => {
                let more = usize::from(self.lex(at + 1) == Some(Lex::Thing(Thing::Storey)));
                let case = self.items[at + more].case;
                self.out.storeys.push((StoreyRef::Place(floor), case));
                return 1 + more;
            }
            Lex::Numbered => {
                if let Some((_, number)) = self.number(at + 1) {
                    let text = number.text.clone();
                    self.room(at + 1, 1, |r| r.number = Some(text));
                    return 2;
                }
            }
            Lex::Thing(thing) => return self.take_thing(at, thing),
            Lex::To | Lex::By | Lex::From => self.before = Some(lex),
            // "yarım metre", "half a meter"
            Lex::Half if self.half_unit(at).is_some() => {
                if let Some((count, unit)) = self.half_unit(at) {
                    let item = &self.items[at + count - 1];
                    self.measure(0.5, Some(unit), item.case, &item.text);
                    return count;
                }
            }
            // "%20"
            Lex::Unit(Unit::Percent) => {
                if let Some(Mean::Number(value)) = self.items.get(at + 1).map(|i| &i.mean) {
                    let item = &self.items[at + 1];
                    self.measure(*value, Some(Unit::Percent), item.case, &item.text);
                    return 2;
                }
            }
            Lex::Picked | Lex::It if self.lex(at + 1) == Some(Lex::Thing(Thing::Storey)) => {
                let case = self.items[at + 1].case;
                self.out.storeys.push((StoreyRef::This, case));
                return 2;
            }
            Lex::Filler | Lex::Unit(_) | Lex::And | Lex::Then => {}
            other => self.out.flags.push(other),
        }
        1
    }

    /// The unit half of which is meant at `at`, and how many items say that.
    fn half_unit(&self, at: usize) -> Option<(usize, Unit)> {
        let next = 1 + usize::from(self.lex(at + 1) == Some(Lex::Filler));
        match self.lex(at + next) {
            Some(Lex::Unit(unit)) => Some((next + 1, unit)),
            _ => None,
        }
    }

    /// `1,5 m geniş` is a width; `daha geniş` is a wish.
    fn adjective(&mut self, at: usize, act: Act) {
        let sized = at > 0 && matches!(self.lex(at - 1), Some(Lex::Unit(_)));
        let more = self.items.iter().any(|i| i.is(Lex::More));
        let dim = match act {
            Act::Widen => Some(Dim::Width),
            Act::Raise => Some(Dim::Height),
            Act::Lengthen => Some(Dim::Depth),
            _ => None,
        };
        match dim {
            Some(dim) if self.out.turkish && sized && !more => self.dim(dim),
            _ => self.out.adjectives.push(act),
        }
    }

    fn dim(&mut self, dim: Dim) {
        self.out.dims.push(dim);
        self.order.push(Err(dim));
    }

    fn take_thing(&mut self, at: usize, thing: Thing) -> usize {
        let case = self.items[at].case;
        match thing {
            Thing::Room => {
                if let Some((_, number)) = self.number(at + 1) {
                    let text = number.text.clone();
                    self.room(at + 1, 1, |r| r.number = Some(text));
                    return 2;
                }
                if !self.which.is_empty() || self.nth.is_some() {
                    self.room(at, 1, |_| {});
                    return 1;
                }
            }
            Thing::Storey => {
                if let Some((number, item)) = self.number(at + 1) {
                    self.out
                        .storeys
                        .push((StoreyRef::Number(number), item.case));
                    return 2;
                }
            }
            Thing::Dwelling => {
                if let Some((number, _)) = self.number(at + 1) {
                    self.out.dwellings.push(number);
                    return 2;
                }
            }
            Thing::Wall => {
                if let Some((number, _)) = self.number(at + 1) {
                    let name = format!("{} {number}", self.items[at].text);
                    self.out.named.push((Named::Wall, name));
                    return 2;
                }
            }
            // "merdivene pencere ekle": the room of the stair.
            Thing::Stair if case.to => {
                return self.numbered(at, 1, |r| r.use_ = Some(Use::Stair));
            }
            Thing::Stair | Thing::Elevator | Thing::Outside(_) => {
                if let Some((number, _)) = self.number(at + 1) {
                    let kind = match thing {
                        Thing::Outside(_) => Named::Outside,
                        _ => Named::Climb,
                    };
                    self.out.named.push((kind, number.to_string()));
                    self.out.things.push((thing, case));
                    return 2;
                }
            }
            _ => {}
        }
        self.out.things.push((thing, case));
        1
    }

    fn take_name(&mut self, at: usize, k: usize) -> usize {
        let Some((kind, name)) = self.names.list.get(k).cloned() else {
            return 1;
        };
        let case = self.items[at].case;
        match kind {
            Named::Room => return self.numbered(at, 1, |r| r.name = Some(name)),
            Named::RoomNumber => self.room(at, 1, |r| r.number = Some(name)),
            Named::Storey => self.out.storeys.push((StoreyRef::Named(name), case)),
            _ => self.out.named.push((kind, name)),
        }
        1
    }

    /// A number that counts a place: a storey, a dwelling or one of several rooms.
    fn order(&mut self, at: usize, taken: usize, n: u32) -> usize {
        let next = at + taken;
        match self.lex(next) {
            Some(Lex::Thing(Thing::Storey)) => {
                let case = self.items[next].case;
                self.out.storeys.push((StoreyRef::Number(n), case));
                taken + 1
            }
            Some(Lex::Thing(Thing::Dwelling)) => {
                self.out.dwellings.push(n);
                taken + 1
            }
            _ => {
                self.nth = Some(n);
                taken
            }
        }
    }

    fn take_number(&mut self, at: usize, value: f64) -> usize {
        let item = &self.items[at];
        let whole = small(value);
        if let (true, Some(n)) = (item.nth, whole) {
            return self.order(at, 1, n);
        }
        let next = self.lex(at + 1);
        if let (Some(Lex::Numbered), Some(n)) = (next, whole) {
            if self.lex(at + 2) == Some(Lex::Thing(Thing::Dwelling)) {
                self.out.dwellings.push(n);
                return 3;
            }
            let more = usize::from(self.lex(at + 2) == Some(Lex::Thing(Thing::Room)));
            let text = item.text.clone();
            self.room(at + 1 + more, 1, |r| r.number = Some(text));
            return 2 + more;
        }
        if let Some(Lex::Unit(unit)) = next {
            let end = &self.items[at + 1];
            let text = format!("{} {}", item.text, end.text);
            self.measure(value, Some(unit), end.case, &text);
            return 2;
        }
        // 120 x 150 cm
        let across = self.items.get(at + 1).is_some_and(|i| is_times(&i.text));
        if let (true, Some(Mean::Number(other))) = (across, self.items.get(at + 2).map(|i| &i.mean))
        {
            let unit = match self.lex(at + 3) {
                Some(Lex::Unit(unit)) => Some(unit),
                _ => None,
            };
            let texts = [item.text.clone(), self.items[at + 2].text.clone()];
            for ((value, text), dim) in [value, *other]
                .into_iter()
                .zip(&texts)
                .zip([Dim::Width, Dim::Height])
            {
                self.measure(value, unit, Case::default(), text);
                if let Some(m) = self.out.measures.last_mut() {
                    (m.dim, m.to) = (Some(dim), true);
                }
                self.order.pop();
            }
            return 3 + usize::from(unit.is_some());
        }
        // "1 katta" says which storey, "1 kat ekle" how many.
        if let (Some(Lex::Thing(Thing::Storey)), Some(n)) = (next, whole)
            && (self.items[at + 1].case.at || self.items[at + 1].case.to)
        {
            return self.order(at, 1, n);
        }
        let known = self.names.has_number(&item.text);
        let counted = (at + 1..self.items.len())
            .find(|k| {
                !matches!(
                    self.lex(*k),
                    Some(Lex::Filler | Lex::More | Lex::As(_) | Lex::Leaf(_))
                )
            })
            .is_some_and(|k| {
                matches!(
                    self.lex(k),
                    Some(Lex::Thing(_) | Lex::Use(_) | Lex::Piece(_))
                ) || matches!(self.items[k].mean, Mean::Name(_))
            });
        if let (true, Some(n)) = (counted && (!known || value < 20.0), whole) {
            self.out.count = usize::try_from(n).ok();
            return 1;
        }
        if known {
            let text = item.text.clone();
            self.room(at, 1, |r| r.number = Some(text));
            return 1;
        }
        // "bir" is an article unless it counts or measures something.
        if matches!(plain(&item.text).as_str(), "bir" | "one") {
            return 1;
        }
        self.measure(value, None, item.case, &item.text.clone());
        1
    }

    fn measure(&mut self, value: f64, unit: Option<Unit>, case: Case, text: &str) {
        let before = self.before.take();
        self.order.push(Ok(self.out.measures.len()));
        self.out.measures.push(Measure {
            value: in_meters(value, unit),
            unit,
            to: case.to || before == Some(Lex::To),
            by: before == Some(Lex::By),
            than: case.from || before == Some(Lex::From),
            dim: None,
            text: text.to_owned(),
        });
    }

    /// A room that may have a number after its name.
    fn numbered(&mut self, at: usize, taken: usize, fill: impl FnOnce(&mut RoomRef)) -> usize {
        // "salona iki sandalye", "in the living room 2 chairs": as many pieces.
        let cased = |i: &Item| i.case.to || i.case.at;
        let pieces = matches!(self.lex(at + taken + 1), Some(Lex::Piece(_)))
            && (!self.out.turkish || cased(&self.items[at + taken - 1]));
        let number = self
            .number(at + taken)
            .filter(|(_, i)| !pieces || cased(i))
            .filter(|(_, i)| {
                !matches!(self.lex(at + taken + 1), Some(Lex::Thing(_)))
                    || self.names.has_number(&i.text)
            })
            .map(|(n, i)| (n, i.text.clone(), i.case));
        let Some((n, text, case)) = number else {
            self.room(at, taken, fill);
            return taken;
        };
        let known = self.names.has_number(&text);
        self.room(at, taken, |r| {
            fill(r);
            r.case = case;
            r.text = format!("{} {text}", r.text);
            if known {
                r.number = Some(text);
            } else {
                r.nth = Some(n);
            }
        });
        taken + 1
    }

    fn room(&mut self, at: usize, taken: usize, fill: impl FnOnce(&mut RoomRef)) {
        let from = at.saturating_sub(self.which.len());
        let items = &self.items[from..(at + taken).min(self.items.len())];
        let mut room = RoomRef {
            at: from,
            which: std::mem::take(&mut self.which),
            nth: self.nth.take(),
            case: items.last().map(|i| i.case).unwrap_or_default(),
            text: items
                .iter()
                .map(|i| i.text.as_str())
                .collect::<Vec<_>>()
                .join(" "),
            ..RoomRef::default()
        };
        fill(&mut room);
        // "yatak odası 104": the number tells which one the name before it means.
        let bare = room.number.is_some() && room.name.is_none() && room.use_.is_none();
        if let (true, Some(last)) = (bare, self.out.rooms.last_mut())
            && last.number.is_none()
            && last.nth.is_none()
            && at > 0
            && self.items[at - 1]
                .text
                .ends_with(last.text.rsplit(' ').next().unwrap_or_default())
        {
            last.number = room.number;
            last.case = room.case;
            return;
        }
        self.out.rooms.push(room);
    }

    /// Gives every size the word that says what it measures: the one before it when the request
    /// starts with such a word, else the one after it.
    fn dimensions(&mut self) {
        let leads = matches!(self.order.first(), Some(Err(_)));
        for k in 0..self.order.len() {
            let Ok(measure) = self.order[k] else { continue };
            let word = if leads { k.checked_sub(1) } else { Some(k + 1) };
            let dim = word.and_then(|w| match self.order.get(w) {
                Some(Err(dim)) => Some(*dim),
                _ => None,
            });
            let measure = &mut self.out.measures[measure];
            measure.dim = measure.dim.or(dim).or(match measure.unit {
                Some(Unit::Square) => Some(Dim::Area),
                Some(Unit::Degree) => Some(Dim::Pitch),
                _ => None,
            });
        }
    }
}
