//! Macros: steps taken from the undo history of a document, kept as text and run again on other
//! objects, on another storey or in another project.
//!
//! A step holds the command with its parameters and the objects it made. When a macro runs, the
//! objects of an earlier step are replaced by the ones that step made this time; an object the
//! steps worked on is replaced by what is selected; a type, level or material that the project does
//! not have is looked up by its name.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::{Error, ObjectId, Result, TransactionId};
use arc_command::invoke::{Invocation, Outcome};
use arc_doc::{Document, Op, Snapshot, TxnRecord};
use archbuilder_model::types::{self, STOREY};
use archbuilder_model::{group, spatial};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::codes;

/// What the text of a macro starts with.
const FORMAT: &str = "archbuilder-macro";
/// The version written and read.
const VERSION: u32 = 1;
/// The most steps of one macro.
pub const MAX_STEPS: usize = 500;
/// The largest text of a macro in bytes.
pub const MAX_BYTES: u64 = 4 * 1024 * 1024;
/// The most times a macro runs at once.
pub const MAX_TIMES: u32 = 200;
/// The undo group of a run.
const GROUP: &str = "archbuilder-macro";
/// The length of an identifier as text.
const ID_LENGTH: usize = 36;

/// An object with its type key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Made {
    /// The object.
    pub id: ObjectId,
    /// Its type key.
    pub kind: String,
}

/// One command of a macro.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    /// The identifier of the command.
    pub command: String,
    /// Its parameters.
    pub params: Value,
    /// The objects it made, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub made: Vec<Made>,
    /// The parameters to ask for before every run.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub asked: BTreeSet<String>,
}

/// An object the steps name that none of them made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Known {
    /// The object.
    pub id: ObjectId,
    /// Its type key.
    pub kind: String,
    /// Its name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
}

impl Known {
    /// Whether the steps worked on it, so that a run takes a selected element in its place.
    #[must_use]
    pub fn is_worked_on(&self) -> bool {
        types::is_storey_element(&self.kind)
            || group::is_member_kind(&self.kind)
            || group::is_insert_kind(&self.kind)
    }
}

/// Commands to run again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Macro {
    format: String,
    version: u32,
    /// The name.
    pub name: String,
    /// The commands in order.
    pub steps: Vec<Step>,
    /// The objects they name and did not make.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub known: Vec<Known>,
}

/// How a macro runs.
#[derive(Debug, Clone, Copy, Default)]
pub struct Options<'a> {
    /// The elements that take the place of the ones the steps worked on.
    pub selection: &'a [ObjectId],
    /// The storey that takes the place of the one the steps name.
    pub storey: Option<ObjectId>,
    /// How far each run puts what it makes from the run before it, in meters.
    pub offset: [f64; 2],
    /// How often it runs, at least once.
    pub times: u32,
}

/// Where the undo history of `document` ends now.
#[must_use]
pub fn mark(document: &Document) -> Option<TransactionId> {
    document.with_journal(|j| j.last().map(|e| e.record().txn_id))
}

/// The steps that can be undone of those that came after `mark`, or the last `count`, newest
/// last: the records of each.
fn done<R>(
    document: &Document,
    (mark, count): (Option<TransactionId>, usize),
    read: impl Fn(&TxnRecord) -> Option<R>,
) -> Vec<Vec<R>> {
    let steps: Vec<Vec<TransactionId>> = document.with_undo(|undo| {
        undo.undo_steps()
            .rev()
            .take(count)
            .map(|s| s.transactions().to_vec())
            .collect()
    });
    document.with_journal(|journal| {
        let newer: Option<BTreeSet<TransactionId>> = mark.map(|mark| {
            journal
                .iter()
                .rev()
                .map(|e| e.record().txn_id)
                .take_while(|id| *id != mark)
                .collect()
        });
        steps
            .iter()
            .rev()
            .map(|step| {
                step.iter()
                    .filter(|id| newer.as_ref().is_none_or(|n| n.contains(id)))
                    .filter_map(|id| read(journal.get(*id)?.record()))
                    .collect()
            })
            .collect()
    })
}

/// The command and the parameters of a record; `None` for a change no command made.
fn command(record: &TxnRecord) -> Option<(String, Value)> {
    #[derive(Deserialize)]
    struct Line {
        command: String,
        params: Value,
    }
    let line: Line = serde_json::from_str(&record.command).ok()?;
    Some((line.command, line.params))
}

/// The objects a record made that it did not delete again.
fn made(record: &TxnRecord) -> Vec<Made> {
    let mut out: Vec<Made> = Vec::new();
    for op in &record.ops {
        match op {
            Op::Create {
                type_key, object, ..
            } => out.push(Made {
                id: object.id,
                kind: type_key.to_string(),
            }),
            Op::Delete { object, .. } => out.retain(|m| m.id != object.id),
            _ => {}
        }
    }
    out
}

/// The commands of the last `count` steps that can be undone, the newest last.
#[must_use]
pub fn recent(document: &Document, count: usize) -> Vec<String> {
    done(document, (None, count), |r| command(r).map(|(c, _)| c))
        .into_iter()
        .filter_map(|step| step.into_iter().next())
        .collect()
}

/// Which steps of the history a macro is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taken {
    /// Those after a [`mark`].
    Since(Option<TransactionId>),
    /// The last ones.
    Last(usize),
}

/// Makes a macro called `name` of steps of the undo history.
///
/// # Errors
/// `ab.macro.empty` when no command is among them, `ab.macro.too_long` for more than
/// [`MAX_STEPS`].
pub fn take(document: &Document, name: &str, taken: Taken) -> Result<Macro> {
    let which = match taken {
        Taken::Since(mark) => (mark, usize::MAX),
        Taken::Last(count) => (None, count),
    };
    let steps: Vec<Step> = done(document, which, |record| {
        let (command, params) = command(record)?;
        Some(Step {
            command,
            params,
            made: made(record),
            asked: BTreeSet::new(),
        })
    })
    .into_iter()
    .flatten()
    .collect();
    if steps.is_empty() {
        return Err(Error::new(codes::MACRO_EMPTY));
    }
    if steps.len() > MAX_STEPS {
        return Err(Error::new(codes::MACRO_TOO_LONG)
            .with_arg("max", i64::try_from(MAX_STEPS).unwrap_or(i64::MAX)));
    }
    let snapshot = document.snapshot();
    let own: BTreeSet<ObjectId> = steps
        .iter()
        .flat_map(|s| s.made.iter().map(|m| m.id))
        .collect();
    let mut named = BTreeSet::new();
    for step in &steps {
        replaced(&step.params.to_string(), &mut |id| {
            named.insert(id);
            None
        });
    }
    let known = named
        .difference(&own)
        .filter_map(|id| known(&snapshot, *id))
        .collect();
    Ok(Macro {
        format: FORMAT.to_owned(),
        version: VERSION,
        name: name.to_owned(),
        steps,
        known,
    })
}

fn known(snapshot: &Snapshot, id: ObjectId) -> Option<Known> {
    let object = spatial::get(snapshot, id)?;
    Some(Known {
        id,
        kind: spatial::type_of(snapshot, id)?,
        name: types::text(&object.values, 0)
            .unwrap_or_default()
            .to_owned(),
    })
}

/// `text` with every identifier in it that `new` gives another for replaced.
fn replaced(text: &str, new: &mut dyn FnMut(ObjectId) -> Option<ObjectId>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        // The byte before an identifier is never part of it: names in parameters keep theirs.
        let id = (first.is_ascii_hexdigit())
            .then(|| rest.get(..ID_LENGTH))
            .flatten()
            .filter(|t| t.as_bytes().get(8) == Some(&b'-'))
            .and_then(|t| t.parse::<ObjectId>().ok());
        let step = if let Some(id) = id {
            out.push_str(&new(id).unwrap_or(id).to_string());
            ID_LENGTH
        } else {
            out.push(first);
            first.len_utf8()
        };
        rest = rest.get(step..).unwrap_or_default();
    }
    out
}

/// Whether every place that names one of `all` is a list of exactly them, as when one command
/// worked on a selection.
fn in_lists(value: &Value, all: &BTreeSet<ObjectId>) -> bool {
    let is_one = |v: &Value| {
        v.as_str()
            .and_then(|s| s.parse::<ObjectId>().ok())
            .is_some_and(|id| all.contains(&id))
    };
    match value {
        Value::Array(items) => {
            let named = items.iter().filter(|v| is_one(v)).count();
            if named == 0 {
                items.iter().all(|v| in_lists(v, all))
            } else {
                named == all.len() && items.len() == all.len()
            }
        }
        Value::Object(map) => map.values().all(|v| in_lists(v, all)),
        other => !is_one(other),
    }
}

/// Puts `new` in the place of every list of exactly `all`.
fn relist(value: &mut Value, all: &BTreeSet<ObjectId>, new: &[ObjectId]) {
    match value {
        Value::Array(items) => {
            let same = !items.is_empty()
                && items.len() == all.len()
                && items.iter().all(|v| {
                    v.as_str()
                        .and_then(|s| s.parse::<ObjectId>().ok())
                        .is_some_and(|id| all.contains(&id))
                });
            if same {
                *items = new.iter().map(|id| id.to_string().into()).collect();
            } else {
                items.iter_mut().for_each(|v| relist(v, all, new));
            }
        }
        Value::Object(map) => map.values_mut().for_each(|v| relist(v, all, new)),
        _ => {}
    }
}

/// The parameters that name places in the plan. Others of two numbers are sizes, distances along a
/// host or ways from a place.
const PLACES: [&str; 31] = [
    "at",
    "axis",
    "base",
    "boundary",
    "center",
    "click",
    "close_to",
    "end",
    "eye",
    "first",
    "from",
    "holes",
    "loops",
    "origin",
    "other",
    "outline",
    "picks",
    "plane",
    "point",
    "points",
    "position",
    "reference",
    "runs",
    "side",
    "slope_from",
    "slope_to",
    "start",
    "target",
    "targets",
    "through",
    "to",
];

/// Moves the places in `value` by `by`; `place` says whether the value is one.
fn shift(value: &mut Value, by: [f64; 2], place: bool) {
    if by == [0.0, 0.0] {
        return;
    }
    match value {
        Value::Object(map) => {
            for (name, value) in map {
                shift(value, by, PLACES.contains(&name.as_str()));
            }
        }
        Value::Array(items) => {
            if place && matches!(items.len(), 2 | 3) && items.iter().all(Value::is_number) {
                for (item, by) in items.iter_mut().zip(by) {
                    *item = (item.as_f64().unwrap_or_default() + by).into();
                }
            } else {
                items.iter_mut().for_each(|v| shift(v, by, place));
            }
        }
        _ => {}
    }
}

/// What the selected elements stand for in the runs of a macro.
enum Places {
    /// Every run is for the elements as they were recorded.
    Recorded,
    /// Every list of the recorded elements becomes the selection.
    Lists(BTreeSet<ObjectId>),
    /// One run for each, with the recorded elements replaced in order.
    Each(Vec<BTreeMap<ObjectId, ObjectId>>),
}

impl Macro {
    /// The macro written by [`Self::to_text`].
    ///
    /// # Errors
    /// `ab.macro.unreadable` for text that is not a macro this version reads.
    pub fn parse(text: &str) -> Result<Self> {
        let unreadable = || Error::new(codes::MACRO_UNREADABLE);
        if u64::try_from(text.len()).unwrap_or(u64::MAX) > MAX_BYTES {
            return Err(unreadable());
        }
        let out: Self = serde_json::from_str(text).map_err(|_| unreadable())?;
        let good = out.format == FORMAT && out.version == VERSION && out.steps.len() <= MAX_STEPS;
        good.then_some(out).ok_or_else(unreadable)
    }

    /// The text a macro is kept as.
    #[must_use]
    pub fn to_text(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// The elements the steps worked on.
    pub fn worked_on(&self) -> impl Iterator<Item = &Known> {
        self.known.iter().filter(|k| k.is_worked_on())
    }

    /// The storey the steps name, when it is one.
    #[must_use]
    pub fn storey(&self) -> Option<&Known> {
        let mut storeys = self.known.iter().filter(|k| k.kind == STOREY);
        storeys.next().filter(|_| storeys.next().is_none())
    }

    fn places(&self, selection: &[ObjectId]) -> Result<Places> {
        let old: Vec<ObjectId> = self.worked_on().map(|k| k.id).collect();
        if old.is_empty() || selection.is_empty() {
            return Ok(Places::Recorded);
        }
        let all: BTreeSet<ObjectId> = old.iter().copied().collect();
        if self.steps.iter().all(|s| in_lists(&s.params, &all)) {
            return Ok(Places::Lists(all));
        }
        if selection.len() % old.len() != 0 {
            return Err(Error::new(codes::MACRO_SELECT)
                .with_arg("count", i64::try_from(old.len()).unwrap_or(i64::MAX)));
        }
        Ok(Places::Each(
            selection
                .chunks(old.len())
                .map(|new| old.iter().copied().zip(new.iter().copied()).collect())
                .collect(),
        ))
    }

    /// The objects the steps name as `snapshot` has them.
    fn found(
        &self,
        snapshot: &Snapshot,
        options: &Options<'_>,
    ) -> Result<BTreeMap<ObjectId, ObjectId>> {
        let storey = self.storey().map(|s| s.id);
        let mut out = BTreeMap::new();
        for k in &self.known {
            if storey == Some(k.id)
                && let Some(new) = options.storey
            {
                out.insert(k.id, new);
                continue;
            }
            if spatial::type_of(snapshot, k.id).as_deref() == Some(k.kind.as_str())
                || (k.is_worked_on() && !options.selection.is_empty())
            {
                continue;
            }
            let same = (!k.name.is_empty() && !k.is_worked_on())
                .then(|| {
                    spatial::objects(snapshot, &k.kind)
                        .into_iter()
                        .find(|o| types::text(&o.values, 0) == Some(k.name.as_str()))
                })
                .flatten()
                .ok_or_else(|| {
                    Error::new(if k.is_worked_on() {
                        codes::MACRO_SELECT_FIRST
                    } else {
                        codes::MACRO_MISSING
                    })
                    .with_arg("name", k.name.clone())
                })?;
            out.insert(k.id, same.id);
        }
        Ok(out)
    }

    /// Runs the steps on `document` through `invoke` as one undo step and gives the objects they
    /// made.
    ///
    /// # Errors
    /// The error of the first step that fails, with nothing changed; `ab.macro.select` for a
    /// selection that does not fit the steps, `ab.macro.missing` for a type or level the project
    /// does not have.
    pub fn play(
        &self,
        document: &Document,
        options: &Options<'_>,
        invoke: &mut dyn FnMut(Invocation) -> Result<Outcome>,
    ) -> Result<Vec<ObjectId>> {
        let places = self.places(options.selection)?;
        let found = self.found(&document.snapshot(), options)?;
        document.begin_group(GROUP).wait()?;
        let done = self.repeat(document, options, (&places, &found), invoke);
        if done.is_ok() {
            document.end_group().wait()?;
        } else {
            document.fail_group().wait()?;
        }
        done
    }

    fn repeat(
        &self,
        document: &Document,
        options: &Options<'_>,
        (places, found): (&Places, &BTreeMap<ObjectId, ObjectId>),
        invoke: &mut dyn FnMut(Invocation) -> Result<Outcome>,
    ) -> Result<Vec<ObjectId>> {
        let once = [BTreeMap::new()];
        let each = match places {
            Places::Each(maps) => maps.as_slice(),
            _ => &once,
        };
        let mut all = Vec::new();
        for turn in 1..=options.times.clamp(1, MAX_TIMES) {
            for map in each {
                let mut map: BTreeMap<_, _> =
                    found.iter().chain(map).map(|(a, b)| (*a, *b)).collect();
                let by = options.offset.map(|v| v * f64::from(turn));
                let new = self.once(document, (options, places, by), &mut map, invoke)?;
                all.extend(new.into_iter().map(|m| m.id));
            }
        }
        let snapshot = document.snapshot();
        all.retain(|id| spatial::get(&snapshot, *id).is_some());
        Ok(all)
    }

    /// Runs the steps once; `map` says what takes the place of the recorded objects and learns
    /// what each step makes.
    fn once(
        &self,
        document: &Document,
        (options, places, by): (&Options<'_>, &Places, [f64; 2]),
        map: &mut BTreeMap<ObjectId, ObjectId>,
        invoke: &mut dyn FnMut(Invocation) -> Result<Outcome>,
    ) -> Result<Vec<Made>> {
        let mut all = Vec::new();
        for (index, step) in self.steps.iter().enumerate() {
            let mut params = step.params.clone();
            if let Places::Lists(old) = places {
                relist(&mut params, old, options.selection);
            }
            shift(&mut params, by, false);
            let text = replaced(&params.to_string(), &mut |id| map.get(&id).copied());
            let params =
                serde_json::from_str(&text).map_err(|_| Error::new(codes::MACRO_UNREADABLE))?;
            let mut invocation = Invocation::new(step.command.clone(), params);
            invocation.group = Some(GROUP.to_owned());
            let number = i64::try_from(index).unwrap_or(i64::MAX).saturating_add(1);
            let outcome = invoke(invocation).map_err(|e| e.with_detail("step", number))?;
            let new = outcome
                .txn_id
                .and_then(|id| document.with_journal(|j| Some(made(j.get(id)?.record()))))
                .unwrap_or_default();
            // The first wall of the recording is the first wall of this run, and so on.
            let mut left = new.clone();
            for old in &step.made {
                if let Some(at) = left.iter().position(|m| m.kind == old.kind) {
                    map.insert(old.id, left.remove(at).id);
                }
            }
            all.extend(new);
        }
        Ok(all)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;

    #[test]
    fn identifiers_are_replaced_where_they_stand_and_nothing_else() {
        let (a, b): (ObjectId, ObjectId) = (
            arc_base::id::Identifier::from_u128(1),
            arc_base::id::Identifier::from_u128(2),
        );
        let text =
            format!("{{\"wall\":\"{a}\",\"face\":\"{b}:left\",\"name\":\"çelik 00000000-x\"}}");
        let swapped = replaced(&text, &mut |id| Some(if id == a { b } else { a }));
        assert_eq!(
            swapped,
            format!("{{\"wall\":\"{b}\",\"face\":\"{a}:left\",\"name\":\"çelik 00000000-x\"}}")
        );
    }

    #[test]
    fn places_move_and_sizes_stay() {
        let mut params = serde_json::json!({"points": [[0, 1], [2.5, 1.0]], "displacement": [1.0, 1.0],
            "vertices": [{"at": [1.0, 2.0, 3.0], "bulge": 0.5}], "to": "12:00"});
        shift(&mut params, [10.0, -1.0], false);
        let moved = serde_json::json!({"points": [[10.0, 0.0], [12.5, 0.0]], "displacement": [1.0, 1.0],
            "vertices": [{"at": [11.0, 1.0, 3.0], "bulge": 0.5}], "to": "12:00"});
        assert_eq!(params, moved);
    }

    #[test]
    fn text_that_is_no_macro_is_refused() {
        for text in [
            "",
            "{}",
            "[]",
            r#"{"format":"x","version":1,"name":"","steps":[]}"#,
        ] {
            assert_eq!(
                Macro::parse(text).unwrap_err().code(),
                "ab.macro.unreadable"
            );
        }
    }
}
