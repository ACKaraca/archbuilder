//! The proposals of a conversation that were applied, and taking them back.
//!
//! A run works on a snapshot, so the tool `undo_applied` only puts the working copy back and
//! [`Outcome::undone`] says so; [`Conversation::take_back`] then does it in the document, with its
//! ordinary undo, and only while nothing else changed there.

use std::collections::BTreeSet;

use arc_base::{Error, ObjectId, Result, TransactionId};
use arc_doc::{Document, Snapshot};
use serde::Serialize;
use serde_json::{Value, json};

use super::{Conversation, Outcome, Proposal, codes, sentence, texts};
use crate::Brief;

/// The undo step of an applied proposal, with the document before it.
#[derive(Debug, Clone)]
pub struct UndoStep {
    pub(super) before: Snapshot,
    pub(super) last: TransactionId,
}

impl UndoStep {
    /// The last transaction of the step, which names it on the undo stack.
    #[must_use]
    pub fn last(&self) -> TransactionId {
        self.last
    }
}

/// An applied proposal that is still on the undo stack.
#[derive(Debug, Clone)]
pub(super) struct Kept {
    step: UndoStep,
    /// What it did, for the model.
    did: Value,
    /// The labels of what the person did after it and before the next one, as message identifiers.
    own: Vec<String>,
}

/// What a run took back of the applied proposals.
#[derive(Debug, Clone, Serialize)]
pub struct Undone {
    /// How many proposals.
    pub steps: usize,
    /// The document as it is then; the proposal of the run starts from it.
    #[serde(skip)]
    pub base: Snapshot,
}

/// Applied proposals that were taken back for a new one, which the person may still refuse.
#[derive(Debug, Clone)]
pub(super) struct Taken {
    /// The proposals, the oldest first.
    kept: Vec<Kept>,
    /// The revision of the document without them.
    revision: u64,
    /// The last design before the new one.
    designed: Option<(Brief, BTreeSet<ObjectId>)>,
}

/// The applied proposals of a conversation, the oldest first.
#[derive(Debug, Clone, Default)]
pub(super) struct History(Vec<Kept>);

impl History {
    /// What the person did since the last `steps` proposals, which would be lost with them.
    pub(super) fn own(&self, steps: usize) -> Vec<&str> {
        let kept = self.0.iter().rev().take(steps);
        kept.flat_map(|k| k.own.iter().map(String::as_str))
            .collect()
    }

    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    /// How many proposals are to be taken back until none of `objects` is there; `None` when
    /// they do not go with them.
    pub(super) fn since(&self, objects: &BTreeSet<ObjectId>) -> Option<usize> {
        let before = |k: &Kept| !any_in(&k.step.before, objects);
        self.0.iter().rev().position(before).map(|n| n + 1)
    }

    /// Drops the last `steps` proposals: what they did, and the document before them.
    pub(super) fn back(
        &mut self,
        steps: usize,
    ) -> std::result::Result<(Vec<Value>, Snapshot), String> {
        if self.0.is_empty() {
            return Err(
                "no proposal of this conversation is applied; the person takes back their own \
                 changes with Undo (Ctrl+Z)"
                    .to_owned(),
            );
        }
        if steps == 0 || steps > self.0.len() {
            return Err(format!(
                "`steps` is between 1 and {}, the applied proposals of this conversation",
                self.0.len()
            ));
        }
        let own = self.own(steps);
        if !own.is_empty() {
            let own: Vec<&str> = own.into_iter().map(texts::text).collect();
            return Err(format!(
                "nothing was taken back: the person changed the model after it, and these {} \
                 changes would be lost: {}. Say so; the person can take them back first with Undo \
                 (Ctrl+Z), or you change only what was meant",
                own.len(),
                own.join(", ")
            ));
        }
        let gone = self.0.split_off(self.0.len() - steps);
        let before = gone[0].step.before.clone();
        Ok((gone.into_iter().map(|k| k.did).collect(), before))
    }
}

/// Whether one of the objects is in the document.
pub(super) fn any_in(snapshot: &Snapshot, objects: &BTreeSet<ObjectId>) -> bool {
    objects.iter().any(|id| snapshot.resolve(*id).is_ok())
}

/// The message identifier in the label of an undo step.
fn label(text: &str) -> String {
    let value: Option<Value> = serde_json::from_str(text).ok();
    let id = value.as_ref().and_then(|v| v["message_id"].as_str());
    id.unwrap_or(text).to_owned()
}

impl Conversation {
    /// Remembers the building `outcome` designed, for a later request for the same with another
    /// number; call it with the outcome of each design, after [`Self::take_back`].
    pub fn designed(&mut self, outcome: &Outcome) {
        if let (Some(design), true) = (&outcome.design, outcome.proposal.is_some()) {
            self.designed = Some((design.asked.clone(), design.walls.clone()));
        }
    }

    /// The brief of the last design with the numbers `text` wants instead, when it is only about
    /// them: "üç dükkan yapabilir misin?". [`super::offline::edit_without_model`] designs it.
    #[must_use]
    pub fn design_again(&self, text: &str) -> Option<Brief> {
        sentence::with_other_numbers(text, &self.designed.as_ref()?.0)
    }

    /// Remembers that `proposal` was applied, and tells the model `note` with the next request.
    pub fn applied(&mut self, proposal: &Proposal, step: Option<&UndoStep>, note: &str) {
        self.note(note);
        self.taken = None;
        let Some(step) = step else { return };
        let mut commands: Vec<&str> = proposal.items.iter().map(|c| c.command.as_str()).collect();
        commands.sort_unstable();
        commands.dedup();
        commands.truncate(12);
        self.history.0.push(Kept {
            step: step.clone(),
            did: json!({
                "created": proposal.created, "changed": proposal.changed,
                "deleted": proposal.deleted, "commands": commands,
            }),
            own: Vec::new(),
        });
    }

    /// Looks what became of the applied proposals; call it before each request.
    pub fn look_at(&mut self, document: &Document) {
        if self.history.0.is_empty() {
            return;
        }
        let mut own = Vec::new();
        let mut there = Vec::new();
        for step in document.undo_step_list(usize::MAX) {
            match self.history.0.iter().find(|k| k.step.last == step.last) {
                Some(kept) => there.push(Kept {
                    own: std::mem::take(&mut own),
                    ..kept.clone()
                }),
                None => own.push(label(&step.label)),
            }
        }
        there.reverse();
        let gone = self.history.0.len() - there.len();
        self.history = History(there);
        if gone > 0 {
            self.note(format!(
                "{gone} applied proposals of this conversation were taken back by the person or \
                 are too old to be taken back; read the model before you go on."
            ));
        }
    }

    /// Takes back in the document what the run of `outcome` took back, and gives how many
    /// proposals. The new proposal then fits the document as it is after that. When the person
    /// does not take that one, [`Self::give_back`] brings the old ones back.
    ///
    /// # Errors
    /// `ab.assist.stale` when the document changed during the run, and the errors of the undo. The
    /// document is then as it was, and the outcome holds no proposal.
    pub fn take_back(&mut self, document: &Document, outcome: &mut Outcome) -> Result<usize> {
        let Some(steps) = outcome.undone.as_ref().map(|u| u.steps) else {
            return Ok(0);
        };
        self.look_at(document);
        let revision = document.snapshot().revision();
        let there = steps <= self.history.len() && self.history.own(steps).is_empty();
        let done = if there {
            document.undo_many(steps).wait().map(|_| ())
        } else {
            Err(Error::new(codes::STALE))
        };
        if let Err(error) = done {
            outcome.proposal = None;
            outcome.undone = None;
            self.note("The applied proposals were not taken back; the model is as before.");
            return Err(error);
        }
        let left = self.history.len() - steps;
        let mut kept = self.history.0.split_off(left);
        let mut designed = self.designed.clone();
        // An open proposal that this one replaces may have taken some back before.
        if let Some(earlier) = self.taken.take().filter(|t| t.revision == revision) {
            kept.extend(earlier.kept);
            designed = earlier.designed;
        }
        let revision = document.snapshot().revision();
        // Without a new building or change, taking back was the request.
        if outcome.proposal.is_some() || outcome.trace.tools.contains_key("design_building") {
            self.taken = Some(Taken {
                kept,
                revision,
                designed,
            });
        }
        if let Some(proposal) = &mut outcome.proposal {
            proposal.base_revision = revision;
        }
        Ok(steps)
    }

    /// Brings back in the document what was taken back for a proposal that is not open any more,
    /// and gives how many proposals; call it when one was discarded or left, or none was made.
    ///
    /// # Errors
    /// `ab.assist.stale` when the document changed since, which then stays as it is, and the
    /// errors of the redo.
    pub fn give_back(&mut self, document: &Document) -> Result<usize> {
        let Some(taken) = self.taken.take() else {
            return Ok(0);
        };
        if document.snapshot().revision() != taken.revision {
            self.note(
                "The document changed meanwhile, so the applied proposals that were taken back \
                 for the last proposal stay out of it; read the model before you go on.",
            );
            return Err(Error::new(codes::STALE));
        }
        let count = taken.kept.len();
        for mut kept in taken.kept {
            document.redo().wait()?;
            let step = document.undo_step_list(1).into_iter().next();
            kept.step.last = step.ok_or_else(|| Error::new(codes::STALE))?.last;
            self.history.0.push(kept);
        }
        self.designed = taken.designed;
        self.note("The applied proposals that were taken back for it are in the model again.");
        Ok(count)
    }
}
