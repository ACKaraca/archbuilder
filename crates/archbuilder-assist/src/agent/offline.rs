//! Edits of the open building from a sentence, without a model.

use arc_base::ObjectId;
use arc_doc::Snapshot;

use super::Outcome;

/// The change `text` asks for as an outcome with a proposal. `None` when the sentence is not one
/// that can be carried out without a model. No sentence is, yet.
#[must_use]
pub fn edit_without_model(
    _text: &str,
    _snapshot: &Snapshot,
    _selection: &[ObjectId],
    _language: &str,
) -> Option<Outcome> {
    None
}
