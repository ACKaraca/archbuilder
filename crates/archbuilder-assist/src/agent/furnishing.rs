//! Furniture for chosen rooms as a proposal, without a model: what a room is used for tells what
//! stands in it, clear of doors and ways.

use arc_base::{Cancel, Error, ObjectId, Result};
use arc_command::Registry;
use arc_doc::Snapshot;

use super::edit::uses;
use super::policy::Known;
use super::work::{Proposal, Reach};
use super::{Task, toolbox};
use crate::furniture::has_furniture;
use crate::plan::Use;

/// The uses rooms are furnished for.
#[must_use]
pub fn choices() -> Vec<Use> {
    uses::all().filter(|u| has_furniture(*u)).collect()
}

/// The name of a room of this use in the language.
#[must_use]
pub fn name(use_: Use, language: &str) -> &'static str {
    uses::name(use_, language.starts_with("tr"))
}

/// The use the name of a room tells, when rooms of it are furnished.
#[must_use]
pub fn of_name(name: &str) -> Option<Use> {
    uses::of_name(name).filter(|u| has_furniture(*u))
}

/// Why a room was left as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftOut {
    /// No furniture of its use fits.
    NoSpace,
    /// It is not closed by walls at right angles.
    Shape,
}

/// A room that stays as it is, and why.
pub type Skipped = (ObjectId, LeftOut);

/// Furnishes rooms, each as one of its use; one without a use is emptied. What stood in a room
/// goes. The proposal is `None` when nothing changes; the rooms that could not be furnished come
/// with it.
///
/// # Errors
/// The errors of making the copy; `base.cancelled`.
pub fn furnish(
    registry: &Registry,
    snapshot: &Snapshot,
    language: &str,
    seed: u64,
    rooms: &[(ObjectId, Option<Use>)],
    cancel: &Cancel,
) -> Result<(Option<Proposal>, Vec<Skipped>)> {
    let task = Task {
        text: "",
        snapshot,
        selection: &[],
        reach: Reach::default(),
        language,
        seed,
        earlier: None,
    };
    let mut tools = toolbox(registry, &task, None, usize::MAX, Known::default(), cancel)?;
    let mut left_out = Vec::new();
    for (id, use_) in rooms {
        if cancel.is_cancelled() {
            return Err(Error::new(arc_base::error::codes::CANCELLED));
        }
        let Some(storey) = super::query::storey_of(snapshot, *id) else {
            continue;
        };
        match tools.set_out((*id, storey.id), *use_) {
            Ok(Some(0)) if use_.is_some() => left_out.push((*id, LeftOut::NoSpace)),
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => left_out.push((*id, LeftOut::Shape)),
        }
    }
    let language = tools.language;
    Ok((tools.workspace.proposal(language), left_out))
}
