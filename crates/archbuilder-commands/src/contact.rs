//! The people of the project: `archbuilder.contact.set` adds or changes one, by the e-mail
//! address, and `archbuilder.contact.delete` takes one away.

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, Registry};
use arc_doc::{FieldPath, Value};
use archbuilder_model::contact::{self, Contact};
use archbuilder_model::names;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::run::project;
use crate::structure::ensure_valid;

/// The identifier of the command that adds or changes a person.
pub const CONTACT_SET: &str = "archbuilder.contact.set";
/// The identifier of the command that takes a person away.
pub const CONTACT_DELETE: &str = "archbuilder.contact.delete";

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

/// Parameters of `archbuilder.contact.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetContact {
    /// The e-mail address; a person with it is changed, else a new one is added.
    #[schemars(length(min = 3, max = 200))]
    pub email: String,
    /// The address of the person who is changed, when the address itself changes.
    #[serde(default)]
    #[schemars(length(max = 200))]
    pub replaces: Option<String>,
    /// The given name.
    #[serde(default)]
    #[schemars(length(max = 200))]
    pub given: String,
    /// The family name.
    #[serde(default)]
    #[schemars(length(max = 200))]
    pub family: String,
    /// The company.
    #[serde(default)]
    #[schemars(length(max = 200))]
    pub company: String,
    /// What the person does in the project.
    #[serde(default)]
    #[schemars(length(max = 200))]
    pub role: String,
    /// The telephone number.
    #[serde(default)]
    #[schemars(length(max = 200))]
    pub phone: String,
}

/// Parameters of `archbuilder.contact.delete`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteContact {
    /// The e-mail address of the person.
    #[schemars(length(min = 3, max = 200))]
    pub email: String,
}

/// What the commands return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ContactsKept {
    /// How many people the project has.
    pub contacts: usize,
}

fn keep(ctx: &mut Context<'_>, contacts: &[Contact]) -> Result<ContactsKept> {
    let text = serde_json::to_string(contacts)
        .ok()
        .filter(|t| contact::sound(contacts) && t.len() as u64 <= contact::MAX_BYTES)
        .ok_or_else(invalid)?;
    let id = project(ctx.snapshot())?;
    let value = (!contacts.is_empty()).then_some(Value::String(text));
    ctx.txn()?.modify(id, FieldPath::new("contacts"), value)?;
    ensure_valid(ctx)?;
    Ok(ContactsKept {
        contacts: contacts.len(),
    })
}

fn set(ctx: &mut Context<'_>, p: SetContact) -> Result<ContactsKept> {
    let mut contacts = contact::all(ctx.snapshot());
    let trimmed = |t: String| t.trim().to_owned();
    let person = Contact {
        email: trimmed(p.email),
        given: trimmed(p.given),
        family: trimmed(p.family),
        company: trimmed(p.company),
        role: trimmed(p.role),
        phone: trimmed(p.phone),
    };
    let old = p
        .replaces
        .as_deref()
        .map_or(person.email.as_str(), str::trim);
    let at = contacts.iter().position(|c| names::same(&c.email, old));
    match at.and_then(|k| contacts.get_mut(k)) {
        Some(known) => *known = person,
        None if p.replaces.is_some() => return Err(invalid()),
        None => contacts.push(person),
    }
    keep(ctx, &contacts)
}

fn delete(ctx: &mut Context<'_>, p: DeleteContact) -> Result<ContactsKept> {
    let mut contacts = contact::all(ctx.snapshot());
    let before = contacts.len();
    contacts.retain(|c| !names::same(&c.email, p.email.trim()));
    if contacts.len() == before {
        return Err(invalid());
    }
    keep(ctx, &contacts)
}

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the commands.
///
/// # Errors
/// The registry's errors.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        CONTACT_SET,
        Msg {
            message_id: "ab-cmd-contact-set-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-contact-set-description",
        }
        .message_id,
        set,
    ))?;
    registry.register(CommandSpec::new(
        CONTACT_DELETE,
        Msg {
            message_id: "ab-cmd-contact-delete-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-contact-delete-description",
        }
        .message_id,
        delete,
    ))
}
