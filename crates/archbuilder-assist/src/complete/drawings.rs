//! The views, dimensions, tags, schedules and sheets a building does not have yet.

use arc_base::Result;

use super::{Completion, Scene};

/// The commands of this part.
///
/// # Errors
/// The errors of reading the document.
#[allow(clippy::unnecessary_wraps, reason = "every part has the same form")]
pub fn complete(_scene: &Scene<'_>) -> Result<Completion> {
    Ok(Completion::default())
}
