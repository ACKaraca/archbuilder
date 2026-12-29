//! What the project says of its IFC file: `archbuilder.classification.set` gives categories,
//! types and elements codes of classification systems, and `archbuilder.requirement.set` and
//! `archbuilder.requirement.delete` keep the rules the file has to meet.

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, Registry};
use arc_doc::{FieldPath, Value};
use archbuilder_model::classification::{self, Code};
use archbuilder_model::requirement::{self, Kind, Rule};
use archbuilder_model::{names, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::run::project;
use crate::structure::ensure_valid;

/// The identifier of the command that gives a code.
pub const CLASSIFICATION_SET: &str = "archbuilder.classification.set";
/// The identifier of the command that adds or changes a rule.
pub const REQUIREMENT_SET: &str = "archbuilder.requirement.set";
/// The identifier of the command that deletes rules.
pub const REQUIREMENT_DELETE: &str = "archbuilder.requirement.delete";

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

/// Parameters of `archbuilder.classification.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetCode {
    /// What gets the code: keys of categories (`wall`, `floor`, `door`, …) and identifiers of
    /// element types and elements.
    #[schemars(length(min = 1, max = 5000))]
    pub holders: Vec<String>,
    /// The name of the classification system.
    #[schemars(length(min = 1, max = 200))]
    pub system: String,
    /// The code; without one they lose the code they have in the system.
    #[serde(default)]
    #[schemars(length(max = 200))]
    pub code: Option<String>,
    /// What the code says.
    #[serde(default)]
    #[schemars(length(max = 200))]
    pub title: Option<String>,
}

/// What `archbuilder.classification.set` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CodesKept {
    /// How many codes the project has.
    pub codes: usize,
}

fn set_code(ctx: &mut Context<'_>, p: SetCode) -> Result<CodesKept> {
    let snapshot = ctx.snapshot();
    let known = |of: &str| {
        classification::category(of).is_some()
            || of
                .parse::<ObjectId>()
                .is_ok_and(|id| spatial::get(snapshot, id).is_some())
    };
    if !p.holders.iter().all(|h| known(h)) {
        return Err(invalid());
    }
    let system = p.system.trim();
    let mut codes = classification::all(snapshot);
    // What was deleted since takes its codes along.
    codes
        .retain(|c| known(&c.of) && !(names::same(&c.system, system) && p.holders.contains(&c.of)));
    let code = p.code.unwrap_or_default();
    if !code.trim().is_empty() {
        let mut holders = p.holders;
        holders.sort_unstable();
        holders.dedup();
        codes.extend(holders.into_iter().map(|of| Code {
            of,
            system: system.to_owned(),
            code: code.trim().to_owned(),
            name: p.title.as_deref().unwrap_or_default().trim().to_owned(),
        }));
    }
    let text = serde_json::to_string(&codes)
        .ok()
        .filter(|t| classification::sound(&codes) && t.len() as u64 <= classification::MAX_BYTES)
        .ok_or_else(invalid)?;
    let id = project(ctx.snapshot())?;
    let value = (!codes.is_empty()).then_some(Value::String(text));
    ctx.txn()?
        .modify(id, FieldPath::new("classification"), value)?;
    ensure_valid(ctx)?;
    Ok(CodesKept { codes: codes.len() })
}

/// What a rule asks for.
#[derive(Debug, Clone, Copy, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum KindParam {
    /// A property of a property set or a quantity of a quantity set.
    #[default]
    Property,
    /// An attribute of the entity, such as `Name`.
    Attribute,
    /// A code of a classification system.
    Classification,
    /// A material.
    Material,
}

/// Parameters of `archbuilder.requirement.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetRule {
    /// The key of the category it is for (`wall`, `floor`, `door`, …).
    pub category: String,
    /// What the rule asks for.
    #[serde(default)]
    pub kind: KindParam,
    /// The property set, or the classification system.
    #[serde(default)]
    pub set: String,
    /// The name of the property or attribute.
    #[serde(default)]
    pub name: String,
    /// The values that are allowed, parted by `|`; any without one.
    #[serde(default)]
    pub value: String,
    /// The number of the rule it takes the place of, from 1; a new rule without one.
    #[serde(default)]
    pub replaces: Option<usize>,
}

/// Parameters of `archbuilder.requirement.delete`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteRules {
    /// The numbers of the rules, from 1.
    #[schemars(length(min = 1, max = 2000))]
    pub rules: Vec<usize>,
}

/// What the commands of the rules return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RulesKept {
    /// The rules of the project in their order.
    pub rules: Vec<String>,
}

fn keep(ctx: &mut Context<'_>, rules: &[Rule]) -> Result<RulesKept> {
    let text = serde_json::to_string(rules)
        .ok()
        .filter(|t| requirement::sound(rules) && t.len() as u64 <= requirement::MAX_BYTES)
        .ok_or_else(invalid)?;
    let id = project(ctx.snapshot())?;
    let value = (!rules.is_empty()).then_some(Value::String(text));
    ctx.txn()?
        .modify(id, FieldPath::new("requirements"), value)?;
    ensure_valid(ctx)?;
    Ok(RulesKept {
        rules: rules.iter().map(Rule::title).collect(),
    })
}

fn set_rule(ctx: &mut Context<'_>, p: SetRule) -> Result<RulesKept> {
    let kind = match p.kind {
        KindParam::Property => Kind::Property,
        KindParam::Attribute => Kind::Attribute,
        KindParam::Classification => Kind::Classification,
        KindParam::Material => Kind::Material,
    };
    let new = Rule {
        category: p.category,
        kind,
        set: p.set.trim().to_owned(),
        name: p.name.trim().to_owned(),
        value: p.value.trim().to_owned(),
    };
    let mut rules = requirement::all(ctx.snapshot());
    match p.replaces {
        Some(number) => {
            let old = number.checked_sub(1).and_then(|at| rules.get_mut(at));
            *old.ok_or_else(invalid)? = new;
        }
        None => rules.push(new),
    }
    keep(ctx, &rules)
}

fn delete_rules(ctx: &mut Context<'_>, p: &DeleteRules) -> Result<RulesKept> {
    let rules = requirement::all(ctx.snapshot());
    if p.rules.iter().any(|n| *n == 0 || *n > rules.len()) {
        return Err(invalid());
    }
    let left: Vec<Rule> = (1..)
        .zip(rules)
        .filter(|(n, _)| !p.rules.contains(n))
        .map(|(_, r)| r)
        .collect();
    keep(ctx, &left)
}

/// A message identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        CLASSIFICATION_SET,
        Msg {
            message_id: "ab-cmd-classification-set-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-classification-set-description",
        }
        .message_id,
        set_code,
    ))?;
    registry.register(CommandSpec::new(
        REQUIREMENT_SET,
        Msg {
            message_id: "ab-cmd-requirement-set-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-requirement-set-description",
        }
        .message_id,
        set_rule,
    ))?;
    registry.register(CommandSpec::new(
        REQUIREMENT_DELETE,
        Msg {
            message_id: "ab-cmd-requirement-delete-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-requirement-delete-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, p: DeleteRules| delete_rules(ctx, &p),
    ))
}
