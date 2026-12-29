//! Codes of classification systems: a project gives one to a category, an element type or an
//! element, and the nearest one of each system counts for an element.

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};
use serde::{Deserialize, Serialize};

use crate::types::{self, project};
use crate::view::Category;
use crate::{element_type, names, spatial};

/// The most bytes of the codes in the project record.
pub const MAX_BYTES: u64 = 1_048_576;
/// The most codes of a project.
const MAX_CODES: usize = 20_000;
/// The longest system, code and name, in characters.
const MAX_TEXT: usize = 200;

/// A code and what has it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Code {
    /// What has the code: the key of a category or the identifier of a type or an element.
    pub of: String,
    /// The name of the system.
    pub system: String,
    /// The code.
    pub code: String,
    /// What the code says.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
}

/// Whether `codes` can be kept.
#[must_use]
pub fn sound(codes: &[Code]) -> bool {
    let short = |t: &str| t.chars().count() <= MAX_TEXT && !t.chars().any(char::is_control);
    codes.len() <= MAX_CODES
        && codes.iter().all(|c| {
            [&c.system, &c.code, &c.name].into_iter().all(|t| short(t))
                && !c.system.trim().is_empty()
                && !c.code.trim().is_empty()
        })
}

/// The codes the project keeps.
#[must_use]
pub fn all(snapshot: &Snapshot) -> Vec<Code> {
    spatial::project(snapshot)
        .and_then(|p| serde_json::from_str(types::text(&p.values, project::CLASSIFICATION)?).ok())
        .filter(|c: &Vec<Code>| sound(c))
        .unwrap_or_default()
}

/// The key of the category with the name `key`.
#[must_use]
pub fn category(key: &str) -> Option<Category> {
    Category::ALL
        .into_iter()
        .chain(Category::STRUCTURAL)
        .find(|c| c.key() == key)
}

/// The type an element is of, when it has one.
#[must_use]
pub fn type_id(snapshot: &Snapshot, object: &Object) -> Option<ObjectId> {
    if let Some(component) = crate::family::loaded::Component::of(object) {
        return Some(component.family_type);
    }
    element_type::type_of_object(snapshot, object).map(|(_, t)| t.id)
}

/// The codes among `codes` that count for `object`, one for each system: its own before that of
/// its type before that of its category.
#[must_use]
pub fn of_object<'a>(codes: &'a [Code], snapshot: &Snapshot, object: &Object) -> Vec<&'a Code> {
    if codes.is_empty() {
        return Vec::new();
    }
    let kind = spatial::type_of(snapshot, object.id).unwrap_or_default();
    let holders = [
        Some(object.id.to_string()),
        type_id(snapshot, object).map(|t| t.to_string()),
        Category::of_element(&kind, &object.values).map(|c| c.key().to_owned()),
    ];
    let mut out: Vec<&Code> = Vec::new();
    for holder in holders.into_iter().flatten() {
        for code in codes.iter().filter(|c| c.of == holder) {
            if !out.iter().any(|o| names::same(&o.system, &code.system)) {
                out.push(code);
            }
        }
    }
    out
}
