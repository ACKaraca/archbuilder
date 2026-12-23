//! The private copy the assistant works on, and the proposal it becomes.
//!
//! Every command runs on a copy of the document. The calls that changed the copy are recorded with
//! the seed and the revision they ran at. [`apply`] runs them again on the document as one undo
//! step and gives every new object the identifier it had in the copy, so what is applied is what
//! was shown.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use arc_base::{Cancel, Error, ObjectId, Result, TransactionId};
use arc_command::{Invocation, Invoker, Permission, Registry, Session, Surface};
use arc_doc::compare::{ChangeKind, compare};
use arc_doc::{Document, Snapshot};
use archbuilder_commands::selection::{SET_CREATE, SET_UPDATE};
use archbuilder_commands::structure::LANGUAGE_SETTING;
use archbuilder_model::{names, spatial, types};
use serde::Serialize;
use serde_json::{Value, json};

use super::codes;
use super::history::UndoStep;
use super::query::kind_of;
use crate::run::private_copy;

/// The factor `arc-command` mixes the revision into the seed of new identifiers with.
/// [`Call::seed_at`] cancels it, so that a call gives the same identifiers at another revision.
const REVISION_MIX: u64 = 0x9E37_79B9_7F4A_7C15;

/// An object a call created, changed or deleted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Touched {
    /// Its identifier.
    pub id: ObjectId,
    /// Its kind, for example `door`.
    pub kind: String,
    /// Its name, if it has one.
    pub name: String,
}

/// A command that changed the copy: one item of the proposal.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Call {
    /// The command.
    pub command: String,
    /// The message identifier of the command's label.
    pub label: String,
    /// Its parameters.
    pub params: Value,
    /// The objects a command without named objects works on.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub selection: Vec<ObjectId>,
    /// The new objects.
    pub created: Vec<Touched>,
    /// The changed objects.
    pub changed: Vec<Touched>,
    /// The deleted objects.
    pub deleted: Vec<Touched>,
    /// The items this one needs, by position: it uses an object they made.
    pub needs: Vec<usize>,
    /// The call makes the starting content of an empty document and is no undo step.
    pub initial: bool,
    #[serde(skip)]
    seed: u64,
    #[serde(skip)]
    revision: u64,
}

impl Call {
    /// The seed that gives the recorded identifiers at `revision`.
    fn seed_at(&self, revision: u64) -> u64 {
        self.seed ^ self.revision.wrapping_mul(REVISION_MIX) ^ revision.wrapping_mul(REVISION_MIX)
    }

    /// The number of objects it touches.
    #[must_use]
    pub fn touched(&self) -> usize {
        self.created.len() + self.changed.len() + self.deleted.len()
    }
}

/// Changes for a person to look at. Nothing of it is in the document yet.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Proposal {
    /// The identifier, for the log.
    pub id: String,
    /// The revision of the document it was made for.
    pub base_revision: u64,
    /// The language the new objects are named in.
    pub language: String,
    /// The commands, in order.
    pub items: Vec<Call>,
    /// The new objects, over all items.
    pub created: usize,
    /// The changed objects of the document.
    pub changed: usize,
    /// The deleted objects of the document.
    pub deleted: usize,
}

impl Proposal {
    /// The items of `chosen` whose needs are chosen as well.
    #[must_use]
    pub fn runnable(&self, chosen: &BTreeSet<usize>) -> BTreeSet<usize> {
        let mut out = BTreeSet::new();
        for (index, item) in self.items.iter().enumerate() {
            if chosen.contains(&index) && item.needs.iter().all(|n| out.contains(n)) {
                out.insert(index);
            }
        }
        out
    }
}

/// A session that can only read and edit, for commands that name new objects in `language`. A
/// proposal is made and applied in the same kind of session, so both give the same objects.
///
/// # Errors
/// The errors of setting the language.
pub fn session(language: &str) -> Result<Session> {
    let session = Session::new(Surface::Automation, [Permission::Read, Permission::Edit]);
    session.set_setting(LANGUAGE_SETTING, json!(language))?;
    Ok(session)
}

/// What may be changed.
#[derive(Debug, Clone, Default)]
pub struct Reach {
    /// Only these objects and what stands on or in them may change; new objects are allowed.
    /// Without it the whole document is in reach.
    pub scope: Option<BTreeSet<ObjectId>>,
    /// These objects and what stands on or in them never change.
    pub protected: BTreeSet<ObjectId>,
    /// The most objects one proposal touches.
    pub objects: usize,
}

/// The copy with the calls that changed it.
pub struct Workspace {
    base: Snapshot,
    copy: Arc<Document>,
    seed: u64,
    ran: u64,
    /// The calls that changed the copy.
    pub calls: Vec<Call>,
}

impl Workspace {
    /// A copy of `base`. New identifiers follow from `seed`.
    ///
    /// # Errors
    /// The errors of opening the copy.
    pub fn new(base: &Snapshot, seed: u64) -> Result<Self> {
        Ok(Self {
            base: base.clone(),
            copy: Arc::new(private_copy(base)?),
            seed,
            ran: 0,
            calls: Vec::new(),
        })
    }

    /// The copy.
    pub(super) fn document(&self) -> Arc<Document> {
        Arc::clone(&self.copy)
    }

    /// The document as it was.
    #[must_use]
    pub fn base(&self) -> &Snapshot {
        &self.base
    }

    /// The document as it is with the changes so far.
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        self.copy.snapshot()
    }

    /// Runs a command on the copy. A change outside `reach` is taken back and refused.
    ///
    /// # Errors
    /// The refusal of the command, or `ab.assist.out_of_reach` with the object and the reason.
    pub fn run(
        &mut self,
        registry: &Registry,
        session: &Session,
        reach: &Reach,
        invocation: Invocation,
    ) -> Result<(Value, Vec<arc_doc::Diagnostic>, Option<&Call>)> {
        let seed = Self::mix(self.seed, self.ran);
        self.ran += 1;
        self.record(registry, session, reach, Invocation { seed, ..invocation })
    }

    /// Runs the calls of an earlier proposal on the copy. New objects keep the identifiers they
    /// had in it. A person has seen these changes, so only the later ones have a `reach`.
    ///
    /// # Errors
    /// The refusal of a command: the document changed in the meantime.
    pub(super) fn replay(
        &mut self,
        registry: &Registry,
        session: &Session,
        earlier: &Proposal,
        cancel: &Cancel,
    ) -> Result<()> {
        let reach = Reach {
            objects: usize::MAX,
            ..Reach::default()
        };
        for call in &earlier.items {
            let invocation = Invocation {
                seed: call.seed_at(self.copy.snapshot().revision()),
                selection: call.selection.clone(),
                initial: call.initial,
                cancel: cancel.clone(),
                ..Invocation::new(call.command.clone(), call.params.clone())
            };
            self.record(registry, session, &reach, invocation)?;
        }
        Ok(())
    }

    /// Runs `invocation` with its seed and keeps it when it changed the copy.
    fn record(
        &mut self,
        registry: &Registry,
        session: &Session,
        reach: &Reach,
        invocation: Invocation,
    ) -> Result<(Value, Vec<arc_doc::Diagnostic>, Option<&Call>)> {
        let before = self.copy.snapshot();
        let seed = invocation.seed;
        let (command, params) = (invocation.command.clone(), invocation.params.clone());
        let selection = invocation.selection.clone();
        let initial = invocation.initial;
        let outcome = Invoker::new(registry).invoke(&self.copy, session, invocation)?;
        let after = self.copy.snapshot();
        if after.revision() == before.revision() {
            return Ok((outcome.value, outcome.diagnostics, None));
        }
        let mut call = Call {
            label: registry
                .get(&command)
                .map(|spec| spec.label().to_owned())
                .unwrap_or_default(),
            command,
            params,
            selection,
            created: Vec::new(),
            changed: Vec::new(),
            deleted: Vec::new(),
            needs: Vec::new(),
            initial,
            seed,
            revision: before.revision(),
        };
        touch(&mut call, &before, &after);
        if let Some(error) = refused(&call, &self.base, &before, &after, reach, self.touched()) {
            self.copy.undo().wait()?;
            return Err(error);
        }
        call.needs = needs(&self.calls, &call, &after);
        self.calls.push(call);
        Ok((outcome.value, outcome.diagnostics, self.calls.last()))
    }

    /// Starts again from the document. The identifiers of new objects go on with other values.
    pub(super) fn restart(&mut self) -> Result<()> {
        if !self.calls.is_empty() || self.copy.snapshot().revision() != self.base.revision() {
            self.copy = Arc::new(private_copy(&self.base)?);
            self.calls.clear();
        }
        Ok(())
    }

    /// Starts from another state of the document, without the calls so far.
    pub(super) fn go_to(&mut self, base: &Snapshot) -> Result<()> {
        self.copy = Arc::new(private_copy(base)?);
        self.base = base.clone();
        self.calls.clear();
        Ok(())
    }

    /// Takes the last call back. False when there is none, or when it made the starting content.
    ///
    /// # Errors
    /// The errors of the undo.
    pub fn take_back(&mut self) -> Result<Option<Call>> {
        if self.calls.last().is_none_or(|c| c.initial) {
            return Ok(None);
        }
        self.copy.undo().wait()?;
        Ok(self.calls.pop())
    }

    fn touched(&self) -> usize {
        self.calls.iter().map(Call::touched).sum()
    }

    /// The proposal; `None` when nothing changed. `language` is that of the session it ran in.
    #[must_use]
    pub fn proposal(&self, language: &str) -> Option<Proposal> {
        if self.calls.is_empty() {
            return None;
        }
        let mut proposal = Proposal {
            id: format!("{:016x}", Self::mix(self.seed, u64::MAX)),
            base_revision: self.base.revision(),
            language: language.to_owned(),
            items: self.calls.clone(),
            created: 0,
            changed: 0,
            deleted: 0,
        };
        for object in compare(&self.base, &self.snapshot()).objects {
            match object.kind {
                ChangeKind::Created => proposal.created += 1,
                ChangeKind::Deleted => proposal.deleted += 1,
                _ => proposal.changed += 1,
            }
        }
        Some(proposal)
    }

    /// A seed of its own for each call.
    fn mix(seed: u64, index: u64) -> u64 {
        let mut z = seed ^ index.wrapping_add(1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

fn touch(call: &mut Call, before: &Snapshot, after: &Snapshot) {
    for object in compare(before, after).objects {
        let Ok(id) = object.id.parse::<ObjectId>() else {
            continue;
        };
        let gone = object.kind == ChangeKind::Deleted;
        let state = if gone { before } else { after };
        let name = spatial::get(state, id)
            .and_then(|o| types::text(&o.values, 0).map(str::to_owned))
            .unwrap_or_default();
        let kind = kind_of(state, id);
        let touched = Touched { id, kind, name };
        match object.kind {
            ChangeKind::Created => call.created.push(touched),
            ChangeKind::Deleted => call.deleted.push(touched),
            _ => call.changed.push(touched),
        }
    }
}

/// Whether `id` or something it stands on or in is in `set`.
fn within(snapshot: &Snapshot, id: ObjectId, set: &BTreeSet<ObjectId>) -> bool {
    let mut at = Some(id);
    for _ in 0..16 {
        let Some(id) = at else { return false };
        if set.contains(&id) {
            return true;
        }
        at = spatial::get(snapshot, id).and_then(|o| o.header.owner);
    }
    false
}

/// Why a call may not stay: it changed `before` outside `reach`. What this run made itself, so
/// what `base` does not have, may always change.
fn refused(
    call: &Call,
    base: &Snapshot,
    before: &Snapshot,
    after: &Snapshot,
    reach: &Reach,
    touched: usize,
) -> Option<Error> {
    let error = |object: &Touched, reason: &str| {
        Error::new(codes::OUT_OF_REACH)
            .with_arg("object", format!("{} {}", object.kind, object.name))
            .with_detail("object", object.id.to_string())
            .with_detail("reason", reason.to_owned())
    };
    if let Some(object) = call
        .created
        .iter()
        .find(|o| within(after, o.id, &reach.protected))
    {
        return Some(error(object, "protected"));
    }
    for object in call.changed.iter().chain(&call.deleted) {
        if within(before, object.id, &reach.protected) {
            return Some(error(object, "protected"));
        }
        if let Some(scope) = &reach.scope
            && spatial::get(base, object.id).is_some()
            && !within(before, object.id, scope)
            && types::is_element(&format!("archbuilder.{}", object.kind))
        {
            return Some(error(object, "outside_scope"));
        }
    }
    (touched + call.touched() > reach.objects).then(|| {
        Error::new(codes::TOO_MANY_CHANGES)
            .with_arg("limit", i64::try_from(reach.objects).unwrap_or(i64::MAX))
    })
}

fn collect_ids(value: &Value, out: &mut BTreeSet<ObjectId>) {
    match value {
        Value::String(text) => out.extend(text.parse::<ObjectId>()),
        Value::Array(list) => list.iter().for_each(|v| collect_ids(v, out)),
        Value::Object(map) => map.values().for_each(|v| collect_ids(v, out)),
        _ => {}
    }
}

/// The earlier calls that made an object this one names, changes, deletes or builds on.
fn needs(calls: &[Call], call: &Call, after: &Snapshot) -> Vec<usize> {
    let mut used: BTreeSet<ObjectId> = call.selection.iter().copied().collect();
    collect_ids(&call.params, &mut used);
    used.extend(call.changed.iter().chain(&call.deleted).map(|t| t.id));
    for created in &call.created {
        if let Some(object) = spatial::get(after, created.id) {
            used.extend(object.header.owner);
            for value in object.values.iter().flatten() {
                if let Ok(value) = serde_json::to_value(value) {
                    collect_ids(&value, &mut used);
                }
            }
        }
    }
    calls
        .iter()
        .enumerate()
        .filter(|(_, c)| c.created.iter().any(|t| used.contains(&t.id)))
        .map(|(i, _)| i)
        .collect()
}

/// How to apply a proposal.
pub struct ApplyOptions<'a> {
    /// The name of the undo step.
    pub group: &'a str,
    /// Only these items; all when `None`. Items whose needs are left out are left out too.
    pub only: Option<&'a BTreeSet<usize>>,
    /// The name of the selection set that collects the new and changed elements until a person has
    /// looked at them; no set when `None`.
    pub review_set: Option<&'a str>,
    /// Stops; the document goes back to where it was.
    pub cancel: Cancel,
}

/// What was applied.
#[derive(Debug, Clone, Serialize)]
pub struct Applied {
    /// The number of commands.
    pub items: usize,
    /// The revision of the document afterwards.
    pub revision: u64,
    /// The new and changed elements.
    pub elements: Vec<ObjectId>,
    /// Its undo step; `None` when it left no step.
    #[serde(skip)]
    pub undo: Option<UndoStep>,
}

/// Runs a proposal on the document it was made for, as one undo step. When a command fails, the
/// document goes back to where it was. `user` is the session of the person who applies it: the
/// commands get its clock and no permission that it does not have.
///
/// # Errors
/// `ab.assist.stale` when the document changed in the meantime; the refusal of a command.
pub fn apply(
    registry: &Registry,
    document: &Document,
    user: &Session,
    proposal: &Proposal,
    options: &ApplyOptions<'_>,
) -> Result<Applied> {
    let mut applying = Applying::new(document, user, proposal, options)?;
    loop {
        if let Some(applied) = applying.step(registry, document)? {
            return Ok(applied);
        }
    }
}

/// A proposal that is being applied, command by command, so a window can draw in between.
pub struct Applying {
    session: Session,
    calls: Vec<Call>,
    /// The commands before the undo step begins.
    initial: usize,
    done: usize,
    /// The revision after the last command.
    revision: u64,
    /// The document before the undo step, and the step before it.
    before: Option<(Snapshot, Option<TransactionId>)>,
    grouped: bool,
    group: String,
    review_set: Option<String>,
    cancel: Cancel,
}

impl Applying {
    /// Gets ready to run `proposal`; nothing is changed yet. The rest is as in [`apply`].
    ///
    /// # Errors
    /// `ab.assist.stale` when the document changed since the proposal was made.
    pub fn new(
        document: &Document,
        user: &Session,
        proposal: &Proposal,
        options: &ApplyOptions<'_>,
    ) -> Result<Self> {
        let revision = document.snapshot().revision();
        if revision != proposal.base_revision {
            return Err(Error::new(codes::STALE));
        }
        let mut session = session(&proposal.language)?;
        session.clock = Arc::clone(&user.clock);
        session.permissions.retain(|p| user.permissions.contains(p));
        let chosen = match options.only {
            Some(only) => proposal.runnable(only),
            None => (0..proposal.items.len()).collect(),
        };
        let calls: Vec<Call> = chosen
            .iter()
            .filter_map(|i| proposal.items.get(*i).cloned())
            .collect();
        Ok(Self {
            session,
            initial: calls.iter().take_while(|c| c.initial).count(),
            calls,
            done: 0,
            revision,
            before: None,
            grouped: false,
            group: options.group.to_owned(),
            review_set: options.review_set.map(str::to_owned),
            cancel: options.cancel.clone(),
        })
    }

    /// The commands that ran and all of them.
    #[must_use]
    pub fn progress(&self) -> (usize, usize) {
        (self.done, self.calls.len())
    }

    /// Whether an error or a stop takes back everything: the commands that make a new project
    /// stay.
    #[must_use]
    pub fn takes_all_back(&self) -> bool {
        self.initial == 0
    }

    /// Runs the next command. After the last one the undo step is closed and what was applied is
    /// given. After an error the document is back where it was and nothing more may be run.
    ///
    /// # Errors
    /// The refusal of the command. `ab.assist.stale` when something else changed the document in
    /// between; then the commands so far stay, as one undo step, so that change is not lost.
    pub fn step(&mut self, registry: &Registry, document: &Document) -> Result<Option<Applied>> {
        if document.snapshot().revision() != self.revision {
            if self.grouped {
                document.end_group().wait()?;
            }
            return Err(Error::new(codes::STALE));
        }
        if !self.grouped && self.done >= self.initial {
            self.before = Some((document.snapshot(), last_step(document)));
            document.begin_group(self.group.as_str()).wait()?;
            self.grouped = true;
        }
        let result = match self.calls.get(self.done) {
            Some(call) => self.run(registry, document, call).map(|()| None),
            None => self.finish(registry, document).map(Some),
        };
        match result {
            Ok(None) => {
                self.done += 1;
                self.revision = document.snapshot().revision();
                Ok(None)
            }
            Ok(Some(mut applied)) => {
                document.end_group().wait()?;
                applied.revision = document.snapshot().revision();
                applied.undo = self.before.take().and_then(|(before, old)| {
                    let last = last_step(document).filter(|last| Some(*last) != old)?;
                    Some(UndoStep { before, last })
                });
                Ok(Some(applied))
            }
            Err(error) => {
                if self.grouped {
                    document.fail_group().wait()?;
                }
                Err(error)
            }
        }
    }

    fn run(&self, registry: &Registry, document: &Document, call: &Call) -> Result<()> {
        let invocation = Invocation {
            seed: call.seed_at(self.revision),
            group: self.grouped.then(|| self.group.clone()),
            cancel: self.cancel.clone(),
            expected_revision: Some(self.revision),
            initial: call.initial,
            selection: call.selection.clone(),
            ..Invocation::new(call.command.clone(), call.params.clone())
        };
        Invoker::new(registry)
            .invoke(document, &self.session, invocation)
            .map(|_| ())
    }

    fn finish(&self, registry: &Registry, document: &Document) -> Result<Applied> {
        let elements = elements(&self.calls);
        if let Some(name) = &self.review_set {
            mark(
                registry,
                document,
                &self.session,
                &self.group,
                name,
                &elements,
            )?;
        }
        Ok(Applied {
            items: self.calls.len(),
            revision: self.revision,
            elements,
            undo: None,
        })
    }
}

fn last_step(document: &Document) -> Option<TransactionId> {
    document.undo_step_list(1).first().map(|s| s.last)
}

/// The building elements the calls made or changed and did not delete again.
fn elements(calls: &[Call]) -> Vec<ObjectId> {
    let mut out: BTreeMap<ObjectId, ()> = BTreeMap::new();
    for call in calls {
        for touched in call.created.iter().chain(&call.changed) {
            if types::is_element(&format!("archbuilder.{}", touched.kind)) {
                out.insert(touched.id, ());
            }
        }
        for touched in &call.deleted {
            out.remove(&touched.id);
        }
    }
    out.into_keys().collect()
}

/// Adds the elements to the selection set `name`, which is made when it does not exist.
fn mark(
    registry: &Registry,
    document: &Document,
    session: &Session,
    group: &str,
    name: &str,
    elements: &[ObjectId],
) -> Result<()> {
    let snapshot = document.snapshot();
    let live: Vec<String> = elements
        .iter()
        .filter(|id| spatial::get(&snapshot, **id).is_some())
        .map(ToString::to_string)
        .collect();
    if live.is_empty() {
        return Ok(());
    }
    let set = review_set(&snapshot, name);
    let (command, params) = match set {
        Some(set) => (SET_UPDATE, json!({ "set": set.to_string(), "add": live })),
        None => (SET_CREATE, json!({ "name": name, "objects": live })),
    };
    let invocation = Invocation {
        seed: snapshot.revision(),
        group: Some(group.to_owned()),
        ..Invocation::new(command, params)
    };
    Invoker::new(registry)
        .invoke(document, session, invocation)
        .map(|_| ())
}

/// The selection set of the elements that still have to be looked at.
#[must_use]
pub fn review_set(snapshot: &Snapshot, name: &str) -> Option<ObjectId> {
    archbuilder_model::selection::all(snapshot)
        .iter()
        .find(|s| types::text(&s.values, 0).is_some_and(|n| names::same(n, name)))
        .map(|s| s.id)
}
