//! Edits of the open building and questions about it from a sentence, without a model.
//!
//! [`words`] gives every word its meaning, [`parse`] cuts the sentence into requests, and
//! [`edits`] and [`questions`] turn a request into calls of the tools a model would use. What is
//! not clear is asked, never guessed: the open question stays in the conversation, and a short
//! answer such as `104` or `ilki` goes on from it.

mod climbs;
mod edits;
mod outside;
mod parse;
mod questions;
pub(in crate::agent) mod say;
mod words;

use std::collections::BTreeMap;

use arc_base::{Cancel, ObjectId, Result};
use arc_command::Registry;
use arc_doc::Snapshot;
use archbuilder_model::{room, spatial, types};
use serde_json::{Value, json};

use super::design::{Design, from_brief};
use super::history::{History, Undone, any_in};
use super::policy::Known;
use super::tools::Citation;
use super::{Budget, Conversation, Event, Outcome, Run, Task, texts, toolbox};
use crate::complete::Part;
use crate::plan::Use;
use parse::{Clause, Named, Names, RoomRef, StoreyRef, sentence};
use say::{Message, number, say, told};
use words::{Act, Floor, Lex, Thing, plain};

/// Longer texts are not a request of this kind.
const MAX_TEXT: usize = 2_000;
/// The rooms a question or an answer lists.
const LISTED: usize = 24;

/// What a conversation without a model remembers.
#[derive(Debug, Clone, Default)]
pub(super) struct Memory {
    open: Option<Open>,
    /// The last request, for "one meter more".
    last: Option<Clause>,
    /// The rooms it was about.
    rooms: Vec<ObjectId>,
    /// The doors and windows it made or changed.
    openings: Vec<ObjectId>,
    /// The room it made.
    made: Option<ObjectId>,
    /// The commands of the open proposal before and after each sentence.
    marks: Vec<(usize, usize)>,
    /// The call that a refusal named as a way out; "do that" makes it.
    offer: Option<(&'static str, Value)>,
}

/// A question that waits for its answer.
#[derive(Debug, Clone)]
struct Open {
    text: String,
    turkish: bool,
    /// The question as it was asked.
    question: String,
    choices: Vec<Place>,
    /// The rooms and the words of the answers so far.
    rooms: Vec<Vec<ObjectId>>,
    words: Vec<String>,
}

/// A room and where it is.
#[derive(Debug, Clone)]
struct Place {
    id: ObjectId,
    name: String,
    number: String,
    area: Option<f64>,
    storey: ObjectId,
    storey_name: String,
    dwelling: String,
}

impl Place {
    fn label(&self) -> String {
        format!("{} {}", self.name, self.number).trim().to_owned()
    }

    /// The label with the storey and the dwelling.
    fn whole(&self) -> String {
        let at = [self.storey_name.as_str(), self.dwelling.as_str()]
            .into_iter()
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        format!("{} ({at})", self.label())
    }
}

/// A storey with rooms or walls.
#[derive(Debug, Clone)]
struct Level {
    id: ObjectId,
    name: String,
    building: Option<ObjectId>,
    elevation: f64,
    height: f64,
}

/// Why a request was not carried out.
#[derive(Debug)]
enum Stop {
    /// The person has to choose; nothing of the sentence is done before that.
    Ask(String, Vec<Place>),
    /// This request cannot be done; the others can.
    Refuse(String),
    /// It says nothing that can be done.
    Unread,
    /// The run was stopped.
    Error(arc_base::Error),
}

/// How the run of a sentence ended.
enum End {
    Done,
    Unread,
    Asked(String, Vec<Place>),
}

type Step<T> = std::result::Result<T, Stop>;

/// The run of one sentence.
struct Work<'a, 'e> {
    run: Run<'a, 'e>,
    turkish: bool,
    memory: Memory,
    answers: (Vec<Vec<ObjectId>>, Vec<String>),
    /// How many answers with rooms were used.
    used: usize,
    lines: Vec<String>,
    assumptions: Vec<String>,
    citations: Vec<Citation>,
    unknown: Vec<String>,
    /// The words without a meaning of the last request have been dealt with.
    explained: bool,
    /// The rooms and storeys the request leaves out.
    without: Vec<ObjectId>,
    /// The parts of the project this sentence has completed.
    completed: Vec<Part>,
    cancel: Cancel,
}

/// What `text` asks for, as an outcome with an answer in its language and a proposal when
/// something would change. `None` when the sentence is not one that can be carried out without a
/// model. An open question and the last request stay in `conversation`.
///
/// # Errors
/// The errors of making the copy, and `base.cancelled`.
pub fn edit_without_model(
    registry: &Registry,
    conversation: &mut Conversation,
    task: &Task<'_>,
    cancel: &Cancel,
    on: &mut dyn FnMut(Event),
) -> Result<Option<Outcome>> {
    let text = task.text.trim();
    let again = design_again(registry, conversation, task, cancel)?;
    if text.is_empty() || text.len() > MAX_TEXT || again.is_some() {
        return Ok(again);
    }
    let memory = conversation.offline.clone();
    let closed = Memory {
        open: None,
        ..memory.clone()
    };
    let mut earlier = task.earlier;
    let tools = |earlier| {
        let mut known = Known::default();
        known.learn_text(text);
        let most = Budget::default().objects;
        toolbox(registry, task, earlier, most, known, cancel)
    };
    let mut first = match tools(earlier) {
        // The document changed since the proposal was made: the work starts without it.
        Err(_) if earlier.is_some() && !cancel.is_cancelled() => {
            earlier = None;
            tools(None)?
        }
        made => made?,
    };
    first.applied = conversation.history.clone();
    let kept = first.workspace.calls.len();
    let names = names(&first.workspace.snapshot());
    let mut open = memory.open.clone();
    let mut read = None;
    if let Some(asked) = &mut open {
        match answer(asked, text, &names) {
            Reply::Chosen => read = Some(asked.text.clone()),
            Reply::Still(question) => {
                conversation.offline = Memory { open, ..memory };
                return Ok(Some(finish(first, question, on)));
            }
            Reply::Dropped(line) => {
                conversation.offline = closed;
                return Ok(Some(finish(first, line, on)));
            }
            Reply::Another => open = None,
        }
    }
    let text = read.unwrap_or_else(|| text.to_owned());
    let turkish = open
        .as_ref()
        .map_or_else(|| task.language.starts_with("tr"), |o| o.turkish);
    let sentence = sentence(&text, turkish, &names);
    let turkish = sentence.turkish;
    let answers = open.map(|o| (o.rooms, o.words)).unwrap_or_default();
    let mut work = Work {
        run: Run {
            toolbox: first,
            budget: Budget::default(),
            outcome: Outcome::empty(),
            calls: 0,
            revisions: 0,
            request: task.text,
            turkish,
            refused: None,
            on,
        },
        turkish,
        memory: closed,
        answers: answers.clone(),
        used: 0,
        lines: Vec::new(),
        assumptions: Vec::new(),
        citations: Vec::new(),
        unknown: Vec::new(),
        explained: false,
        without: Vec::new(),
        completed: Vec::new(),
        cancel: cancel.clone(),
    };
    match work.sentence(&sentence.clauses, &names)? {
        End::Done => {
            let (outcome, memory) = work.outcome(kept);
            conversation.offline = memory;
            Ok(Some(outcome))
        }
        End::Unread => Ok(None),
        End::Asked(question, choices) => {
            conversation.offline = Memory {
                open: Some(Open {
                    text,
                    turkish,
                    question: question.clone(),
                    choices,
                    rooms: answers.0,
                    words: answers.1,
                }),
                ..memory
            };
            // What the sentence did before the question is dropped with its copy.
            Ok(Some(finish(tools(earlier)?, question, work.run.on)))
        }
    }
}

/// Designs the last building again when the text wants another number of shops or dwellings. What
/// was applied of it is taken back first.
fn design_again(
    registry: &Registry,
    conversation: &mut Conversation,
    task: &Task<'_>,
    cancel: &Cancel,
) -> Result<Option<Outcome>> {
    let (Some(brief), Some((_, walls))) =
        (conversation.design_again(task.text), &conversation.designed)
    else {
        return Ok(None);
    };
    let turkish = brief.language.as_deref().unwrap_or(task.language) == "tr";
    let mut answer = String::new();
    let mut undone = None;
    if any_in(task.snapshot, walls) {
        let Some(steps) = conversation.history.since(walls) else {
            return Ok(None);
        };
        if let Some(answer) = own_changes(turkish, &conversation.history, steps) {
            // The open proposal stays open.
            let (known, most) = (Known::default(), Budget::default().objects);
            let tools = toolbox(registry, task, task.earlier, most, known, cancel)?;
            return Ok(Some(finish(tools, answer, &mut |_| {})));
        }
        let Ok((_, base)) = conversation.history.clone().back(steps) else {
            return Ok(None);
        };
        let message = Message {
            message_id: "ab-assist-say-designed-again",
        };
        answer = say(turkish, &message, &[("count", &steps.to_string())]);
        undone = Some(Undone { steps, base });
    }
    let base = undone.as_ref().map_or(task.snapshot, |u| &u.base);
    let made = from_brief(
        registry,
        base,
        &brief,
        task.language,
        task.seed,
        cancel,
        None,
    )?;
    conversation.offline = Memory::default();
    Ok(Some(Outcome {
        answer: format!("{answer}\n{}", made.answer).trim().to_owned(),
        undone,
        ..made
    }))
}

/// What of the numbers in the request the design does not have, one line each: "10 dwellings were
/// asked for, there are 8".
pub(super) fn differences(turkish: bool, design: &Design) -> Vec<String> {
    let asked = &design.asked;
    let lines = design.findings.iter().filter_map(|f| {
        let less = f.value < f.limit;
        let message = match f.rule.as_str() {
            "brief.units" if less => Message {
                message_id: "ab-assist-say-fewer-units",
            },
            "brief.units" => Message {
                message_id: "ab-assist-say-more-units",
            },
            "brief.shops" if asked.shop_count.is_none() => Message {
                message_id: "ab-assist-say-no-shops",
            },
            "brief.shops" => Message {
                message_id: "ab-assist-say-other-shops",
            },
            "brief.storeys" if asked.storeys.is_some() => Message {
                message_id: "ab-assist-say-other-storeys",
            },
            "brief.entrance_street" => Message {
                message_id: "ab-assist-say-entrance-elsewhere",
            },
            "brief.desks" => Message {
                message_id: "ab-assist-say-fewer-desks",
            },
            "brief.gross_area" => Message {
                message_id: "ab-assist-say-other-area",
            },
            _ => return None,
        };
        let shown = |v: f64| match f.rule.as_str() {
            // Directions in degrees from north.
            "brief.entrance_street" => {
                let side = ["north", "east", "south", "west"];
                let at = side.iter().zip([0.0, 90.0, 180.0, 270.0]);
                let named = at.min_by(|a, b| (a.1 - v).abs().total_cmp(&(b.1 - v).abs()));
                told(named.map_or("", |(s, _)| s), turkish)
            }
            _ => number(v.round(), turkish),
        };
        let (value, limit) = (shown(f.value), shown(f.limit));
        let args = [("value", value.as_str()), ("limit", limit.as_str())];
        Some(say(turkish, &message, &args))
    });
    lines.collect()
}

/// What the person changed since the last `steps` applied proposals, as the reason why they stay.
fn own_changes(turkish: bool, applied: &History, steps: usize) -> Option<String> {
    let labels = texts::messages(turkish);
    let own = applied.own(steps);
    let list: Vec<&str> = own
        .iter()
        .map(|id| labels.get(id).map_or(*id, String::as_str))
        .collect();
    let message = Message {
        message_id: "ab-assist-say-own-changes",
    };
    let (count, list) = (own.len().to_string(), list.join(", "));
    (!own.is_empty()).then(|| say(turkish, &message, &[("count", &count), ("list", &list)]))
}

/// Whether `text` asks to change or to tell something, in words this module knows.
#[must_use]
pub fn asks_for_an_edit(text: &str) -> bool {
    text.len() <= MAX_TEXT
        && [false, true].into_iter().any(|turkish| {
            parse::in_language(text, turkish, &Names::default())
                .clauses
                .iter()
                .any(|c| {
                    c.asks()
                        || c.act()
                            .is_some_and(|a| c.dos.contains(&a) && !c.new_building(a))
                })
        })
}

/// The answer to a text that is no request for the project: what can be asked without a model.
#[must_use]
pub fn what_can_be_asked(text: &str, language: &str) -> Outcome {
    let read = sentence(text, language.starts_with("tr"), &Names::default());
    let turkish = read.turkish || text.contains(['ı', 'ğ', 'ş', 'İ', 'Ğ', 'Ş']);
    Outcome {
        answer: say(
            turkish,
            &Message {
                message_id: "ab-assist-say-what-can-be-asked",
            },
            &[],
        ),
        ..Outcome::empty()
    }
}

/// An outcome that only says something and leaves the open proposal as it is.
fn finish(toolbox: super::Toolbox<'_>, answer: String, on: &mut dyn FnMut(Event)) -> Outcome {
    let run = Run {
        toolbox,
        budget: Budget::default(),
        outcome: Outcome::empty(),
        calls: 0,
        revisions: 0,
        request: "",
        turkish: false,
        refused: None,
        on,
    };
    Outcome {
        answer,
        ..run.finish()
    }
}

/// The names of the document a sentence can have.
fn names(snapshot: &Snapshot) -> Names {
    let mut list: BTreeMap<(String, u8), (Named, String)> = BTreeMap::new();
    for (key, kind) in [
        (types::ROOM, Named::Room),
        (types::STOREY, Named::Storey),
        (types::WALL_TYPE, Named::Type),
        (types::WINDOW, Named::Opening),
        (types::DOOR, Named::Opening),
        (types::BUILDING, Named::Building),
    ] {
        for object in spatial::objects(snapshot, key) {
            let mut add = |kind: Named, text: Option<&str>| {
                if let Some(text) = text.map(str::trim).filter(|t| !t.is_empty()) {
                    list.entry((plain(text), kind as u8))
                        .or_insert((kind, text.to_owned()));
                }
            };
            add(kind, types::text(&object.values, 0));
            if key == types::ROOM {
                add(
                    Named::RoomNumber,
                    types::text(&object.values, types::room::NUMBER),
                );
            }
        }
    }
    Names::new(list.into_values().collect())
}

/// What an answer to a question was.
enum Reply {
    /// It chose; the answer is in the open question.
    Chosen,
    /// Several are left.
    Still(String),
    Dropped(String),
    /// It was no answer but another request.
    Another,
}

/// Takes `text` in as the answer to `open`.
fn answer(open: &mut Open, text: &str, names: &Names) -> Reply {
    let read = sentence(text, open.turkish, names);
    let whole = Clause::join(&read.clauses);
    if whole.has(Lex::Never) || whole.act() == Some(Act::Undo) {
        let dropped = Message {
            message_id: "ab-assist-say-dropped",
        };
        return Reply::Dropped(say(open.turkish, &dropped, &[]));
    }
    // "make it wider" is about the request before, not about the question.
    let on = whole.has_target() || whole.has(Lex::It) || whole.repeats();
    if whole.act().is_some() && on || whole.asks() {
        return Reply::Another;
    }
    if let (true, [one]) = (whole.has(Lex::Yes), open.choices.as_slice()) {
        open.rooms.push(vec![one.id]);
        return Reply::Chosen;
    }
    if open.choices.is_empty() {
        open.words.push(text.to_owned());
        return Reply::Chosen;
    }
    let left = choose(&open.choices, &whole);
    match left {
        Some(left) if left.len() == 1 || whole.all() => {
            open.rooms.push(left.iter().map(|p| p.id).collect());
            Reply::Chosen
        }
        Some(left) if left.len() < open.choices.len() && !left.is_empty() => {
            open.question = which_room(open.turkish, text, &left);
            open.choices = left;
            Reply::Still(open.question.clone())
        }
        _ => {
            let other = sentence(text, open.turkish, names);
            if other.clauses.iter().any(|c| c.act().is_some() || c.asks()) {
                Reply::Another
            } else {
                Reply::Still(open.question.clone())
            }
        }
    }
}

/// The choices an answer leaves; none when it says nothing about them.
fn choose(choices: &[Place], said: &Clause) -> Option<Vec<Place>> {
    if said.all() {
        return Some(choices.to_vec());
    }
    let keep = |f: &dyn Fn(&Place) -> bool| -> Vec<Place> {
        choices.iter().filter(|p| f(p)).cloned().collect()
    };
    // A number is that of a room; a small one that no room has is the place in the list.
    let place = |n: usize| n.checked_sub(1).and_then(|k| choices.get(k)).cloned();
    if let Some(number) = said.rooms.iter().find_map(|r| r.number.clone()) {
        return Some(keep(&|p| plain(&p.number) == plain(&number)));
    }
    let nth = said.nth().or_else(|| {
        said.rooms
            .iter()
            .find_map(|r| r.nth.filter(|_| r.name.is_none()))
    });
    if let Some(n) = nth {
        return Some(place(usize::try_from(n).ok()?).into_iter().collect());
    }
    if let Some(measure) = said.measures.first() {
        let numbered = keep(&|p| p.number == measure.text);
        if !numbered.is_empty() {
            return Some(numbered);
        }
        let nth = measure.text.parse().ok().and_then(place);
        return Some(nth.into_iter().collect());
    }
    if said.has(Lex::Last) {
        return Some(choices.last().cloned().into_iter().collect());
    }
    let mut left = choices.to_vec();
    let mut said_any = false;
    if let Some((storey, _)) = said.storeys.first() {
        let mut storeys: Vec<Level> = Vec::new();
        for p in choices {
            if !storeys.iter().any(|s| s.id == p.storey) {
                storeys.push(Level {
                    id: p.storey,
                    name: p.storey_name.clone(),
                    building: None,
                    // The choices stand in the order of the storeys.
                    elevation: f64::from(u32::try_from(storeys.len()).unwrap_or(0)),
                    height: 0.0,
                });
            }
        }
        let found = storeys_of(&storeys, storey, &[]);
        left.retain(|p| found.iter().any(|s| s.id == p.storey));
        said_any = true;
    }
    if !said.dwellings.is_empty() {
        left.retain(|p| in_dwelling(p, &said.dwellings));
        said_any = true;
    }
    if let Some(room) = said.rooms.first() {
        left.retain(|p| fits(p, room));
        said_any = true;
    }
    said_any.then_some(left)
}

fn in_dwelling(place: &Place, dwellings: &[u32]) -> bool {
    let digits: String = place
        .dwelling
        .chars()
        .filter(char::is_ascii_digit)
        .collect();
    digits.parse::<u32>().is_ok_and(|n| dwellings.contains(&n))
}

/// Whether a room is one of those a sentence names, without the place in an order.
fn fits(place: &Place, wanted: &RoomRef) -> bool {
    let name = plain(&place.name);
    wanted.name.as_ref().is_none_or(|n| plain(n) == name)
        && wanted
            .use_
            .is_none_or(|u| super::edit::uses::of_name(&place.name) == Some(u))
        && wanted
            .which
            .iter()
            .all(|words| words.iter().any(|w| name.contains(&plain(w))))
        && wanted
            .number
            .as_ref()
            .is_none_or(|n| plain(n) == plain(&place.number))
}

/// The storeys of `levels`, from the lowest up, that `wanted` names; one of each building.
fn storeys_of(levels: &[Level], wanted: &StoreyRef, selection: &[ObjectId]) -> Vec<Level> {
    if let StoreyRef::This = wanted {
        return levels
            .iter()
            .filter(|l| selection.contains(&l.id))
            .cloned()
            .collect();
    }
    let mut buildings: Vec<Option<ObjectId>> = levels.iter().map(|l| l.building).collect();
    buildings.sort();
    buildings.dedup();
    let one = |stack: Vec<&Level>| -> Option<Level> {
        let count = stack.len();
        let ground = || {
            stack
                .iter()
                .find(|l| {
                    let name = plain(&l.name);
                    ["zemin", "ground", "giris"]
                        .iter()
                        .any(|w| name.contains(w))
                })
                .or_else(|| {
                    stack
                        .iter()
                        .min_by(|a, b| a.elevation.abs().total_cmp(&b.elevation.abs()))
                })
                .copied()
        };
        match wanted {
            StoreyRef::Named(name) => stack
                .iter()
                .find(|l| plain(&l.name) == plain(name))
                .copied(),
            StoreyRef::Number(n) => stack
                .iter()
                .find(|l| {
                    let digits: String = l.name.chars().filter(char::is_ascii_digit).collect();
                    digits.parse() == Ok(*n)
                })
                .copied(),
            StoreyRef::Place(Floor::Ground) => ground(),
            StoreyRef::Place(Floor::Top) => stack.last().copied(),
            StoreyRef::Place(Floor::Bottom) => stack.first().copied(),
            StoreyRef::Place(Floor::Basement) => stack
                .iter()
                .find(|l| l.elevation < -0.5 || plain(&l.name).contains("bodrum"))
                .copied(),
            // With two storeys the upper one is the top one; with more it could be any.
            StoreyRef::Place(Floor::Upper) => stack.last().filter(|_| count == 2).copied(),
            StoreyRef::Place(Floor::Lower) => stack.first().filter(|_| count == 2).copied(),
            StoreyRef::This => None,
        }
        .cloned()
    };
    buildings
        .into_iter()
        .filter_map(|b| one(levels.iter().filter(|l| l.building == b).collect()))
        .collect()
}

/// The question which of several rooms is meant.
fn which_room(turkish: bool, text: &str, choices: &[Place]) -> String {
    let mut list: Vec<String> = choices
        .iter()
        .take(LISTED)
        .map(|p| format!("- {}", p.whole()))
        .collect();
    if choices.len() > LISTED {
        list.push(format!("- … (+{})", choices.len() - LISTED));
    }
    say(
        turkish,
        &Message {
            message_id: "ab-assist-ask-which-room",
        },
        &[("room", text), ("count", &choices.len().to_string())],
    ) + "\n\n"
        + &list.join("\n")
}

/// What followed from an edit, by the key in its answer, with a heading where one is needed.
const FOLLOWED: [(&str, Option<Message>); 7] = [
    ("also", None),
    ("notes", None),
    ("furniture", None),
    ("below_the_usual_minimum", None),
    (
        "left_out",
        Some(Message {
            message_id: "ab-assist-say-left-out",
        }),
    ),
    (
        "rooms_without_a_door_now",
        Some(Message {
            message_id: "ab-assist-say-no-door-now",
        }),
    ),
    (
        "shops_without_an_entrance_from_outside_now",
        Some(Message {
            message_id: "ab-assist-say-no-entrance-now",
        }),
    ),
];

impl Work<'_, '_> {
    /// Carries out the requests of a sentence one after the other.
    fn sentence(&mut self, clauses: &[Clause], names: &Names) -> Result<End> {
        let mut words = self.answers.1.clone().into_iter();
        let mut read = false;
        for (k, clause) in clauses.iter().enumerate() {
            self.cancel.check()?;
            // Said twice is asked once, also in other words: "undo it, it was better before".
            let undo = |c: &Clause| c.act() == Some(Act::Undo);
            if clauses[..k]
                .iter()
                .any(|c| c.text() == clause.text() || undo(c) && undo(clause))
                || clauses
                    .get(k + 1)
                    .is_some_and(|next| clause.only_opens(next))
            {
                continue;
            }
            let (told, cited) = (self.lines.len(), self.citations.len());
            let mut clause = clause.clone();
            let used = self.used;
            loop {
                let done = self
                    .excepted(&clause, names)
                    .and_then(|clause| self.clause(&clause, k > 0));
                self.without.clear();
                let explained = std::mem::take(&mut self.explained);
                match done {
                    Ok(()) | Err(Stop::Refuse(_)) if !explained => {
                        self.unknown.extend(clause.unknown.clone());
                    }
                    _ => {}
                }
                match done {
                    Ok(()) => read = true,
                    Err(Stop::Refuse(line)) => {
                        read = true;
                        self.lines.push(line);
                    }
                    Err(Stop::Unread) => self.unknown.push(clause.text()),
                    Err(Stop::Error(error)) => return Err(error),
                    Err(Stop::Ask(question, choices)) => {
                        // The words of an answer belong to the request that asked.
                        let Some(more) = words.next() else {
                            return Ok(End::Asked(question, choices));
                        };
                        clause = clause.with(&more, names);
                        self.used = used;
                        continue;
                    }
                }
                break;
            }
            if clause.asks() {
                // "list the bedrooms, how large are they": one answer for both.
                let new = self.lines.split_off(told);
                let new = new.into_iter().filter(|l| !self.lines.contains(l));
                let new: Vec<String> = new.collect();
                if new.is_empty() {
                    self.citations.truncate(cited);
                }
                self.lines.extend(new);
            }
        }
        Ok(if read { End::Done } else { End::Unread })
    }

    /// The request with the rooms and storeys it leaves out.
    fn excepted(&self, clause: &Clause, names: &Names) -> Step<Clause> {
        let Some((mut rest, out)) = clause.exception(names) else {
            return Ok(clause.clone());
        };
        if rest.act().is_some_and(|act| !edits::of_rooms(&rest, act)) {
            return self.refuse(
                &Message {
                    message_id: "ab-assist-say-exception",
                },
                &[("text", &clause.text())],
            );
        }
        if out.rooms.is_empty() {
            let levels = self.storeys(&out)?;
            let places = self.places().into_iter();
            rest.without = places
                .filter(|p| levels.is_empty() || levels.iter().any(|l| l.id == p.storey))
                .filter(|p| out.dwellings.is_empty() || in_dwelling(p, &out.dwellings))
                .map(|p| p.id)
                .collect();
            if out.dwellings.is_empty() {
                rest.without.extend(levels.iter().map(|l| l.id));
            }
        }
        for k in 0..out.rooms.len() {
            rest.without
                .extend(self.fitting(&out, k)?.iter().map(|p| p.id));
        }
        Ok(rest)
    }

    /// The answer, the proposal and what to remember; `kept` commands were there before.
    fn outcome(mut self, kept: usize) -> (Outcome, Memory) {
        let now = self.run.toolbox.workspace.calls.len();
        if now != kept {
            self.memory
                .marks
                .retain(|(_, after)| *after <= kept.min(now));
            if now > kept {
                self.memory.marks.push((kept, now));
            }
        }
        self.unknown
            .retain(|w| w.chars().any(char::is_alphanumeric));
        if !self.unknown.is_empty() {
            let words = self.unknown.join(" · ");
            self.lines.push(self.say(
                &Message {
                    message_id: "ab-assist-say-not-understood",
                },
                &[("words", &words)],
            ));
        }
        let mut outcome = self.run.finish();
        outcome.answer = self.lines.join("\n\n");
        outcome.assumptions = self.assumptions;
        outcome.citations = self.citations;
        if let Some(preview) = &outcome.preview {
            for citation in &mut outcome.citations {
                citation
                    .objects
                    .retain(|id| spatial::get(preview, *id).is_some());
            }
            outcome.citations.retain(|c| !c.objects.is_empty());
        }
        (outcome, self.memory)
    }

    fn snapshot(&self) -> Snapshot {
        self.run.toolbox.workspace.snapshot()
    }

    fn selection(&self) -> &[ObjectId] {
        &self.run.toolbox.selection
    }

    fn say(&self, message: &Message, args: &[(&str, &str)]) -> String {
        say(self.turkish, message, args)
    }

    fn refuse<T>(&self, message: &Message, args: &[(&str, &str)]) -> Step<T> {
        Err(Stop::Refuse(self.say(message, args)))
    }

    /// Asks for words that are missing in the request.
    fn ask<T>(&self, message: &Message, args: &[(&str, &str)]) -> Step<T> {
        Err(Stop::Ask(self.say(message, args), Vec::new()))
    }

    fn number(&self, value: f64) -> String {
        number(value, self.turkish)
    }

    fn assume(&mut self, message: &Message, args: &[(&str, &str)]) {
        let line = self.say(message, args);
        if !self.assumptions.contains(&line) {
            self.assumptions.push(line);
        }
    }

    /// One request. `goes_on` says whether another one stands before it in the sentence.
    fn clause(&mut self, clause: &Clause, goes_on: bool) -> Step<()> {
        if clause.has(Lex::Except) || clause.has(Lex::Without) {
            return if clause.act().is_some() || clause.asks() {
                let text = clause.text();
                self.refuse(
                    &Message {
                        message_id: "ab-assist-say-exception",
                    },
                    &[("text", &text)],
                )
            } else {
                Err(Stop::Unread)
            };
        }
        if clause.act() == Some(Act::Undo) {
            return self.undo();
        }
        let offer = self.memory.offer.take();
        let agrees = clause.has(Lex::Yes) && !clause.asks();
        if agrees && clause.act().is_none() && !clause.has_target() {
            let Some((tool, input)) = offer else {
                return Err(Stop::Unread);
            };
            self.call(tool, input)?;
            return Ok(());
        }
        let mut clause = clause.clone();
        if clause.asks() {
            // "how large are they": the rooms of the answer before.
            if !clause.has_target() {
                clause.lean(&self.memory.rooms);
            }
            self.without.clone_from(&clause.without);
            return self.question(&clause);
        }
        clause = self.meant(clause, goes_on)?;
        if clause.act().is_none() {
            return Err(Stop::Unread);
        }
        clause.drop_old_size();
        if clause.act().is_some_and(|act| clause.has_condition(act)) {
            let text = clause.text();
            return self.refuse(
                &Message {
                    message_id: "ab-assist-say-exception",
                },
                &[("text", &text)],
            );
        }
        self.without.clone_from(&clause.without);
        let before = std::mem::take(&mut self.memory.rooms);
        if let Err(stop) = self.edit(&clause, &before) {
            if self.memory.rooms.is_empty() {
                self.memory.rooms = before;
            }
            return Err(stop);
        }
        self.memory.last = Some(clause);
        Ok(())
    }

    /// The request with what it leaves to the one before: "one meter more", "do the same".
    fn meant(&self, mut clause: Clause, goes_on: bool) -> Step<Clause> {
        if clause.repeats() {
            let last = self.memory.last.as_ref();
            let Some(again) = last.and_then(|last| clause.again(last)) else {
                return self.ask(
                    &Message {
                        message_id: "ab-assist-ask-what",
                    },
                    &[],
                );
            };
            clause = again;
        } else if !clause.has_target() {
            // "one meter more", "make it wider": the last request again.
            let more = clause.has(Lex::More) || clause.has(Lex::It) || goes_on;
            let says = clause
                .act()
                .is_some_and(|a| a != Act::Make || !clause.measures.is_empty())
                || clause.has(Lex::More);
            match self.memory.last.clone() {
                Some(last) if more && says => {
                    clause = clause.over(&last, &self.memory.rooms);
                    clause.same_opening();
                }
                // "delete", "50 cm north": what is selected.
                _ if says && !self.selection().is_empty() => clause.pick(),
                Some(last)
                    if says
                        && (!clause.measures.is_empty()
                            || clause.act().is_some_and(|a| a.sign().is_some())) =>
                {
                    clause = clause.over(&last, &self.memory.rooms);
                    clause.same_opening();
                }
                _ if says && clause.has(Lex::It) => {
                    return self.ask(
                        &Message {
                            message_id: "ab-assist-ask-what",
                        },
                        &[],
                    );
                }
                _ => return Err(Stop::Unread),
            }
        } else if clause.rooms.is_empty()
            && (goes_on || clause.has(Lex::It) || clause.one_more())
            && !clause.all()
            && !clause.moves_facade()
        {
            clause.lean(&self.memory.rooms);
        }
        Ok(clause)
    }

    /// Takes the last sentence of the open proposal back, or all of it; without one the last
    /// proposal that was applied.
    fn undo(&mut self) -> Step<()> {
        let now = self.run.toolbox.workspace.calls.len();
        let initial = self
            .run
            .toolbox
            .workspace
            .calls
            .iter()
            .take_while(|c| c.initial)
            .count();
        if now <= initial {
            return self.undo_applied();
        }
        let to = self
            .memory
            .marks
            .pop()
            .filter(|(before, after)| *after == now && *before >= initial)
            .map_or(initial, |(before, _)| before);
        self.run.toolbox.back_to(to).map_err(Stop::Refuse)?;
        self.memory.last = None;
        self.memory.rooms.clear();
        self.memory.openings.clear();
        let message = if to > initial {
            Message {
                message_id: "ab-assist-say-taken-back-last",
            }
        } else {
            Message {
                message_id: "ab-assist-say-taken-back",
            }
        };
        self.lines.push(self.say(&message, &[]));
        Ok(())
    }

    fn undo_applied(&mut self) -> Step<()> {
        let applied = &self.run.toolbox.applied;
        if applied.len() == 0 {
            return self.refuse(
                &Message {
                    message_id: "ab-assist-say-nothing-open",
                },
                &[],
            );
        }
        if let Some(reason) = own_changes(self.turkish, applied, 1) {
            return Err(Stop::Refuse(reason));
        }
        if let Err(reason) = self.run_tool("undo_applied", &json!({}))? {
            return Err(Stop::Refuse(self.told_refused(&reason)));
        }
        self.memory = Memory::default();
        self.lines.push(self.say(
            &Message {
                message_id: "ab-assist-say-applied-taken-back",
            },
            &[],
        ));
        Ok(())
    }

    /// The storeys that have rooms, or walls when none has rooms, from the lowest up.
    fn levels(&self) -> Vec<Level> {
        let snapshot = self.snapshot();
        let mut out: Vec<Level> = Vec::new();
        for building in spatial::buildings(&snapshot) {
            let storeys = spatial::storeys(&snapshot, building.id);
            let has = |key: &str, id| !spatial::children(&snapshot, key, id).is_empty();
            let roomy = storeys.iter().any(|s| has(types::ROOM, s.storey.id));
            for (k, s) in storeys.iter().enumerate() {
                let id = s.storey.id;
                if !has(if roomy { types::ROOM } else { types::WALL }, id) {
                    continue;
                }
                let height = storeys.get(k + 1).map_or_else(
                    || spatial::default_wall_height(&snapshot, &s.storey),
                    |next| next.elevation() - s.elevation(),
                );
                out.push(Level {
                    id,
                    name: types::text(&s.storey.values, 0)
                        .unwrap_or_default()
                        .to_owned(),
                    building: Some(building.id),
                    elevation: s.elevation(),
                    height,
                });
            }
        }
        out.retain(|l| !self.without.contains(&l.id));
        out.sort_by(|a, b| a.elevation.total_cmp(&b.elevation));
        out
    }

    /// Every room, by storey and number.
    fn places(&self) -> Vec<Place> {
        let snapshot = self.snapshot();
        let mut out = Vec::new();
        for level in self.levels() {
            let mut rooms: Vec<Place> = room::of_storey(&snapshot, level.id)
                .into_iter()
                .map(|entry| Place {
                    id: entry.id,
                    area: entry.area(),
                    name: entry.room.name.clone(),
                    number: entry.room.number.clone().unwrap_or_default(),
                    storey: level.id,
                    storey_name: level.name.clone(),
                    dwelling: entry.room.department.clone().unwrap_or_default(),
                })
                .collect();
            rooms.sort_by(|a, b| {
                (a.number.len(), &a.number, &a.name).cmp(&(b.number.len(), &b.number, &b.name))
            });
            out.extend(rooms);
        }
        out.retain(|p| !self.without.contains(&p.id));
        out
    }

    /// The storeys the request names; none when it names none.
    fn storeys(&self, clause: &Clause) -> Step<Vec<Level>> {
        let levels = self.levels();
        let selected: Vec<ObjectId> = {
            let snapshot = self.snapshot();
            self.selection()
                .iter()
                .filter_map(|id| super::query::storey_of(&snapshot, *id).map(|s| s.id))
                .collect()
        };
        let mut out: Vec<Level> = Vec::new();
        for (wanted, _) in &clause.storeys {
            let found = storeys_of(&levels, wanted, &selected);
            if found.is_empty() {
                let list: Vec<&str> = levels.iter().map(|l| l.name.as_str()).collect();
                let list = list.join(", ");
                let args = [("list", list.as_str())];
                return if matches!(
                    wanted,
                    StoreyRef::Place(Floor::Upper | Floor::Lower) | StoreyRef::This
                ) {
                    self.ask(
                        &Message {
                            message_id: "ab-assist-ask-which-storey",
                        },
                        &args,
                    )
                } else {
                    self.refuse(
                        &Message {
                            message_id: "ab-assist-say-no-storey",
                        },
                        &args,
                    )
                };
            }
            for level in found {
                if !out.iter().any(|l| l.id == level.id) {
                    out.push(level);
                }
            }
        }
        Ok(out)
    }

    /// The rooms each reference of the request means.
    fn rooms(&mut self, clause: &Clause) -> Step<Vec<Vec<Place>>> {
        let mut out: Vec<Vec<Place>> = Vec::new();
        // Rooms that share a wall or a door stand side by side, so one tells the other apart.
        let pair = clause.rooms.len() > 1
            && (clause.has(Lex::Between)
                || matches!(clause.act(), Some(Act::Merge | Act::Connect))
                || (clause.act() == Some(Act::Add) && clause.thing(Thing::Door)));
        for k in 0..clause.rooms.len() {
            let mut found = self.fitting(clause, k)?;
            if pair && found.len() > 1 {
                let others = match k.checked_sub(1) {
                    Some(before) => out[before].clone(),
                    None => self.fitting(clause, 1)?,
                };
                let near = |p: &Place| {
                    others.iter().any(|o| {
                        o.storey == p.storey
                            && (o.dwelling == p.dwelling
                                || o.dwelling.is_empty()
                                || p.dwelling.is_empty())
                    })
                };
                if found.iter().any(near) {
                    found.retain(near);
                }
                if let ([_, _, ..], [one]) = (found.as_slice(), others.as_slice()) {
                    let beside = self.beside(one, None);
                    if found.iter().any(|p| beside.iter().any(|b| b.id == p.id)) {
                        found.retain(|p| beside.iter().any(|b| b.id == p.id));
                    }
                }
            }
            out.push(self.pick(clause, k, found)?);
        }
        Ok(out)
    }

    fn rooms_of(&mut self, clause: &Clause, k: usize) -> Step<Vec<Place>> {
        let found = self.fitting(clause, k)?;
        self.pick(clause, k, found)
    }

    /// The rooms that fit the reference `k` of the request.
    fn fitting(&self, clause: &Clause, k: usize) -> Step<Vec<Place>> {
        let wanted = &clause.rooms[k];
        let all = self.places();
        if !wanted.ids.is_empty() {
            let list: Vec<Place> = wanted
                .ids
                .iter()
                .filter_map(|id| all.iter().find(|p| p.id == *id).cloned())
                .collect();
            return if list.is_empty() {
                self.refuse(
                    &Message {
                        message_id: "ab-assist-say-room-gone",
                    },
                    &[],
                )
            } else {
                Ok(list)
            };
        }
        let levels = self.storeys(clause)?;
        // "the kitchen on floor 1 and the hall on floor 2": each room has its own storey.
        let levels: Vec<Level> = if levels.len() > 1 && levels.len() == clause.rooms.len() {
            vec![levels[k].clone()]
        } else {
            levels
        };
        let here: Vec<&Place> = all
            .iter()
            .filter(|p| levels.is_empty() || levels.iter().any(|l| l.id == p.storey))
            .filter(|p| clause.dwellings.is_empty() || in_dwelling(p, &clause.dwellings))
            .collect();
        if wanted.picked {
            let list: Vec<Place> = here
                .iter()
                .filter(|p| self.selection().contains(&p.id))
                .map(|p| (*p).clone())
                .collect();
            return if list.is_empty() {
                self.ask(
                    &Message {
                        message_id: "ab-assist-ask-nothing-selected",
                    },
                    &[],
                )
            } else {
                Ok(list)
            };
        }
        let mut found: Vec<Place> = here
            .iter()
            .filter(|p| fits(p, wanted))
            .map(|p| (*p).clone())
            .collect();
        if found.is_empty() && wanted.use_ == Some(Use::Stair) {
            // A stair without a room of its own stands in the hall.
            let snapshot = self.snapshot();
            let with = climbs::rooms_with_stairs(&snapshot);
            found = here
                .iter()
                .filter(|p| with.contains(&p.id))
                .map(|p| (*p).clone())
                .collect();
        }
        if let Some(n) = wanted.nth {
            let ends =
                |p: &Place| p.name.rsplit(' ').next().and_then(|w| w.parse().ok()) == Some(n);
            if found.iter().any(ends) {
                found.retain(ends);
            } else {
                let at = usize::try_from(n).unwrap_or(0).checked_sub(1);
                found = at.and_then(|k| found.get(k)).cloned().into_iter().collect();
            }
        }
        if found.is_empty() {
            let mut list: Vec<String> = here.iter().map(|p| p.label()).collect();
            let more = list.len().saturating_sub(LISTED);
            list.truncate(LISTED);
            if more > 0 {
                list.push(format!("… (+{more})"));
            }
            return self.refuse(
                &Message {
                    message_id: "ab-assist-say-no-room",
                },
                &[("room", &wanted.text), ("list", &list.join(", "))],
            );
        }
        Ok(found)
    }

    /// The rooms of `found` the reference `k` means: one, or several when it says so.
    fn pick(&mut self, clause: &Clause, k: usize, found: Vec<Place>) -> Step<Vec<Place>> {
        let wanted = &clause.rooms[k];
        let several = wanted.case.plural || wanted.picked || !wanted.ids.is_empty();
        if found.len() == 1 || several || clause.all_rooms() {
            return Ok(found);
        }
        // A selected room, the storey on the screen, or the room of the request before.
        let snapshot = self.snapshot();
        let shown = self
            .selection()
            .iter()
            .any(|id| spatial::type_of(&snapshot, *id).as_deref() == Some(types::STOREY));
        for narrow in [
            found
                .iter()
                .filter(|p| self.selection().contains(&p.id))
                .collect::<Vec<_>>(),
            found
                .iter()
                .filter(|p| shown && self.selection().contains(&p.storey))
                .collect(),
            found
                .iter()
                .filter(|p| self.memory.rooms.contains(&p.id))
                .collect(),
        ] {
            if let [one] = narrow.as_slice() {
                let one = (*one).clone();
                let label = one.whole();
                self.assume(
                    &Message {
                        message_id: "ab-assist-assume-room",
                    },
                    &[("room", &wanted.text), ("chosen", &label)],
                );
                return Ok(vec![one]);
            }
        }
        self.choice(&wanted.text, found)
    }

    /// The rooms the person chose among `found`; asks when that is still open.
    fn choice(&mut self, text: &str, found: Vec<Place>) -> Step<Vec<Place>> {
        let question = which_room(self.turkish, text, &found);
        self.choice_with(question, found)
    }

    fn choice_with(&mut self, question: String, found: Vec<Place>) -> Step<Vec<Place>> {
        if let [_] = found.as_slice() {
            return Ok(found);
        }
        let Some(chosen) = self.answers.0.get(self.used) else {
            return Err(Stop::Ask(question, found));
        };
        let list: Vec<Place> = found
            .iter()
            .filter(|p| chosen.contains(&p.id))
            .cloned()
            .collect();
        if list.is_empty() {
            return Err(Stop::Ask(question, found));
        }
        self.used += 1;
        Ok(list)
    }

    /// Runs a tool and adds what it did, or why it did not, to the answer.
    fn call(&mut self, tool: &str, input: Value) -> Step<Option<Value>> {
        let answer = self.run_tool(tool, &input)?;
        if let Ok(value) = &answer {
            let several = value["openings"].as_array().into_iter().flatten();
            let ids: Vec<ObjectId> = several
                .map(|o| &o["id"])
                .chain([&value["opening"]])
                .filter_map(|id| id.as_str()?.parse().ok())
                .collect();
            if !ids.is_empty() {
                self.memory.openings = ids;
            }
        }
        Ok(self.tell(tool, &input, answer))
    }

    /// Adds the answer of a tool to the text.
    fn tell(
        &mut self,
        tool: &str,
        input: &Value,
        answer: std::result::Result<Value, String>,
    ) -> Option<Value> {
        match answer {
            Ok(value) => {
                let line = self.told_done(tool, &value);
                self.lines.push(line);
                Some(value)
            }
            Err(reason) => {
                let line = self.told_refused(&reason);
                self.lines.push(line);
                if let Some(line) = self.offer(tool, input, &reason) {
                    self.lines.push(line);
                }
                None
            }
        }
    }

    /// Keeps what a refusal of a room size names as a way out, and says how to take it.
    fn offer(&mut self, tool: &str, input: &Value, reason: &str) -> Option<String> {
        if tool != "resize_room" {
            return None;
        }
        // The first text between `before` and `after`, and what follows.
        let cut = |text: &'_ str, before: &str, after: &str| {
            let (_, rest) = text.split_once(before)?;
            let (found, rest) = rest.split_once(after)?;
            Some((found.to_owned(), rest.to_owned()))
        };
        let shown = |text: &str| told(text, self.turkish);
        if reason.contains("`extend_building` moves the facade")
            && let (Some(side), Some(distance)) =
                (input["side"].as_str(), input["distance"].as_f64())
            && distance > 0.0
        {
            return self.offer_facade(input, side, distance);
        }
        if let Some((side, rest)) = cut(reason, "`extend_building` with side ", " and distance ")
            && let Some((by, _)) = rest.split_once(" would")
            && let Ok(distance) = by.parse::<f64>()
        {
            return self.offer_facade(input, &side, distance);
        }
        if let Some((side, rest)) = cut(reason, ". Moving the ", " wall by ")
            && let Some((by, rest)) = rest.split_once(" m would work, which is ")
            && let Ok(distance) = by.parse::<f64>()
        {
            let area = rest.split_once(" m²").map_or("", |(a, _)| a);
            let line = self.say(
                &Message {
                    message_id: "ab-assist-offer-area",
                },
                &[("area", &shown(area))],
            );
            let input = json!({ "room": input["room"], "side": side, "distance": distance });
            self.memory.offer = Some(("resize_room", input));
            return Some(line);
        }
        let (area, _) = cut(reason, " What fits is ", " m²")?;
        let more = area.parse::<f64>().ok()?;
        let line = self.say(
            &Message {
                message_id: "ab-assist-offer-area",
            },
            &[("area", &shown(&area))],
        );
        let mut next = json!({ "room": input["room"], "add_area": more });
        if input["side"].is_string() {
            next["side"] = input["side"].clone();
        }
        self.memory.offer = Some(("resize_room", next));
        Some(line)
    }

    fn offer_facade(&mut self, input: &Value, side: &str, distance: f64) -> Option<String> {
        let by = self.number(distance.abs());
        let room = input["room"].as_str().and_then(|id| id.parse().ok());
        let storey = self.places().iter().find(|p| Some(p.id) == room)?.storey;
        let building = self.levels().iter().find(|l| l.id == storey)?.building?;
        let line = self.say(
            &Message {
                message_id: "ab-assist-offer-facade",
            },
            &[("side", &told(side, self.turkish)), ("distance", &by)],
        );
        let input = json!({
            "side": side, "distance": distance, "building": building.to_string(),
        });
        self.memory.offer = Some(("extend_building", input));
        Some(line)
    }

    fn run_tool(&mut self, tool: &str, input: &Value) -> Step<std::result::Result<Value, String>> {
        self.cancel.check().map_err(Stop::Error)?;
        let answer = self.run.call(tool, input);
        self.cancel.check().map_err(Stop::Error)?;
        Ok(answer)
    }

    fn told_refused(&self, reason: &str) -> String {
        let reason = told(reason, self.turkish);
        self.say(
            &Message {
                message_id: "ab-assist-say-refused",
            },
            &[("reason", reason.trim_end_matches('.'))],
        )
    }

    /// What a tool says it did.
    fn told_deed(&self, tool: &str, value: &Value) -> String {
        let turkish = self.turkish;
        if let Some(all) = value["done"].as_array() {
            let all = all.iter().filter_map(Value::as_str);
            let all: Vec<String> = all.map(|t| told(t, turkish)).collect();
            return all.join("; ");
        }
        let mut out = value["done"].as_str().map_or_else(
            || {
                self.say(
                    &Message {
                        message_id: "ab-assist-say-done",
                    },
                    &[],
                )
            },
            |t| told(t, turkish),
        );
        // Each wall that moved, and each room that gave space, is a text of its own.
        if matches!(tool, "resize_room" | "move_wall")
            && let Some(text) = value["done"].as_str()
        {
            let parts: Vec<String> = text.split("; ").map(|t| told(t, turkish)).collect();
            out = parts
                .iter()
                .map(|p| p.trim_end_matches('.'))
                .collect::<Vec<_>>()
                .join("; ");
        }
        if let Some(text) = edits::capital(&out, turkish) {
            out = text;
        }
        out
    }

    /// The answer of a tool as text: what it did, the rooms that changed, and what else happened.
    fn told_done(&mut self, tool: &str, value: &Value) -> String {
        let turkish = self.turkish;
        let mut out = self.told_deed(tool, value);
        let mut list: Vec<String> = Vec::new();
        let mut rooms = value["rooms"].as_array().cloned().unwrap_or_default();
        // The size of the room comes first, then the others, and last which wall moved.
        let sizes = tool == "resize_room" && rooms.iter().any(|r| r["area_before"].is_number());
        let last = sizes.then(|| {
            let asked: Vec<String> = self.memory.rooms.iter().map(ToString::to_string).collect();
            rooms.sort_by_key(|r| {
                !r["id"]
                    .as_str()
                    .is_some_and(|id| asked.iter().any(|a| a == id))
            });
            std::mem::take(&mut out)
        });
        for room in rooms.iter().filter(|r| r["room"].is_string()).take(8) {
            let name = room["room"].as_str().unwrap_or_default();
            let area = |key: &str| room[key].as_f64().map(|a| number(a, turkish));
            let line = match (area("area_before"), area("area_after")) {
                (Some(a), Some(b)) => format!("{name}: {a} → {b} m²"),
                (None, Some(b)) => self.say(
                    &Message {
                        message_id: "ab-assist-say-new-room",
                    },
                    &[("room", name), ("area", &b)],
                ),
                _ => self.say(
                    &Message {
                        message_id: "ab-assist-say-gone-room",
                    },
                    &[("room", name)],
                ),
            };
            list.push(line);
        }
        if rooms.len() > 8 {
            list.push(format!("… (+{})", rooms.len() - 8));
        }
        for (key, heading) in FOLLOWED {
            let texts: Vec<String> = match &value[key] {
                Value::String(text) => vec![told(text, turkish)],
                Value::Array(all) => all
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|t| told(t, turkish))
                    .collect(),
                _ => continue,
            };
            let Some(heading) = heading.as_ref().filter(|_| !texts.is_empty()) else {
                list.extend(texts);
                continue;
            };
            list.push(self.say(heading, &[("list", &texts.join("; "))]));
        }
        if last.is_some() {
            out = list.remove(0);
        }
        for line in list.into_iter().chain(last) {
            out.push_str("\n- ");
            out.push_str(line.trim_end_matches('.'));
        }
        let ids: Vec<ObjectId> = rooms
            .iter()
            .filter_map(|r| r["id"].as_str()?.parse().ok())
            .chain(
                ["opening", "new_room"]
                    .iter()
                    .filter_map(|k| value[*k].as_str()?.parse().ok()),
            )
            .collect();
        if !ids.is_empty() {
            self.cite(
                &Message {
                    message_id: "ab-assist-cite-changed",
                },
                ids,
            );
        }
        out
    }

    fn cite(&mut self, label: &Message, objects: Vec<ObjectId>) {
        if objects.is_empty() {
            return;
        }
        let label = self.say(label, &[]);
        match self.citations.iter_mut().find(|c| c.label == label) {
            Some(citation) => {
                for id in objects {
                    if !citation.objects.contains(&id) {
                        citation.objects.push(id);
                    }
                }
            }
            None => self.citations.push(Citation { label, objects }),
        }
    }
}

fn text_of(ids: &[ObjectId]) -> Value {
    json!(ids.iter().map(ToString::to_string).collect::<Vec<_>>())
}
