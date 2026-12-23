//! The command list a plan becomes, and the references between its commands.

use arc_base::ObjectId;
use serde::Serialize;
use serde_json::{Value, json};

/// One command call.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Step {
    /// The command identifier.
    pub command: String,
    /// The parameters. An object with the single key `$ref`, `$type`, `$plan_view` or `$level` stands for
    /// an identifier found when the step runs.
    pub params: Value,
    /// Results kept for later steps: the name, and the JSON pointer into the command's result.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bind: Vec<(String, String)>,
    /// A missing command or a refusal is recorded and skipped.
    pub optional: bool,
    /// The objects the command works on, where it takes them from the selection.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub selection: Vec<ObjectId>,
    /// The command makes the starting content of an empty document and is no undo step.
    pub initial: bool,
}

impl Step {
    /// A step that must succeed.
    #[must_use]
    pub fn new(command: &str, params: Value) -> Self {
        Self {
            command: command.to_owned(),
            params,
            bind: Vec::new(),
            optional: false,
            selection: Vec::new(),
            initial: false,
        }
    }

    /// The same step, keeping `field` of its result as `name`.
    #[must_use]
    pub fn bind(mut self, name: impl Into<String>, field: &str) -> Self {
        self.bind.push((name.into(), format!("/{field}")));
        self
    }

    /// The same step on selected objects.
    #[must_use]
    pub fn on(mut self, selection: Vec<ObjectId>) -> Self {
        self.selection = selection;
        self
    }

    /// The same step, skipped when it cannot run.
    #[must_use]
    pub fn optional(mut self) -> Self {
        self.optional = true;
        self
    }
}

/// The identifier kept as `name`.
#[must_use]
pub fn reference(name: impl Into<String>) -> Value {
    json!({ "$ref": name.into() })
}

/// The element type of a role, such as `wall.exterior` ([`crate::catalog::Catalog`]).
#[must_use]
pub fn type_of(role: &str) -> Value {
    json!({ "$type": role })
}

/// The plan view of the storey kept as `name`.
#[must_use]
pub fn plan_view(name: impl Into<String>) -> Value {
    json!({ "$plan_view": name.into() })
}

/// The level of the storey kept as `name`.
#[must_use]
pub fn level_of(name: impl Into<String>) -> Value {
    json!({ "$level": name.into() })
}
