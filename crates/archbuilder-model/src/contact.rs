//! The people a building is handed over by and to: they name who made, supplied and looks after
//! what a handover file lists. The project keeps them as JSON.

use arc_doc::Snapshot;
use serde::{Deserialize, Serialize};

use crate::types::{self, project};
use crate::{names, spatial};

/// The most people of a project.
pub const MAX_CONTACTS: usize = 500;
/// The most bytes the people take.
pub const MAX_BYTES: u64 = 256 * 1024;
/// The longest text of a person, in characters.
pub const MAX_TEXT: usize = 200;

/// A person of the project.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Contact {
    /// The e-mail address: what a handover file calls the person by.
    pub email: String,
    /// The given name.
    pub given: String,
    /// The family name.
    pub family: String,
    /// The company.
    pub company: String,
    /// What the person does in the project (`Architect`, `Contractor`).
    pub role: String,
    /// The telephone number.
    pub phone: String,
}

impl Contact {
    /// Whether the person can be kept: an address with one `@` between two parts and no spaces,
    /// and texts of a sound length.
    #[must_use]
    pub fn sound(&self) -> bool {
        let texts = [
            &self.email,
            &self.given,
            &self.family,
            &self.company,
            &self.role,
            &self.phone,
        ];
        let address = self.email.split_once('@').is_some_and(|(a, b)| {
            !a.is_empty() && !b.is_empty() && !b.contains('@') && !self.email.contains(' ')
        });
        address
            && texts
                .into_iter()
                .all(|t| t.chars().count() <= MAX_TEXT && !t.chars().any(char::is_control))
    }

    /// The given and the family name.
    #[must_use]
    pub fn name(&self) -> String {
        format!("{} {}", self.given, self.family).trim().to_owned()
    }
}

/// Whether `contacts` can be kept: each sound, and no address twice.
#[must_use]
pub fn sound(contacts: &[Contact]) -> bool {
    contacts.len() <= MAX_CONTACTS
        && contacts.iter().enumerate().all(|(k, c)| {
            c.sound()
                && !contacts
                    .iter()
                    .take(k)
                    .any(|o| names::same(&o.email, &c.email))
        })
}

/// The people the project keeps.
#[must_use]
pub fn all(snapshot: &Snapshot) -> Vec<Contact> {
    spatial::project(snapshot)
        .and_then(|p| serde_json::from_str(types::text(&p.values, project::CONTACTS)?).ok())
        .filter(|c: &Vec<Contact>| sound(c))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_needed_and_stands_once() {
        let of = |email: &str| Contact {
            email: email.to_owned(),
            ..Contact::default()
        };
        assert!(of("a@b.example").sound());
        for bad in ["", "a", "@b", "a@", "a@b@c", "a b@c"] {
            assert!(!of(bad).sound(), "{bad}");
        }
        assert!(!sound(&[of("a@b.example"), of("A@b.example")]));
    }
}
