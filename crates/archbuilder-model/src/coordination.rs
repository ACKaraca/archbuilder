//! What a coordination issue says beside its title, and the clash rules of a project.
//!
//! The remarks of an issue are kept on its record as JSON ([`Remark`]). A clash rule
//! ([`ClashRule`]) names the two sides of a check, by element kinds and by view filters, how deep
//! an overlap has to be and how near two elements may come; the project keeps its rules as JSON.

use std::collections::BTreeSet;

use arc_base::ObjectId;
use arc_doc::Snapshot;
use serde::{Deserialize, Serialize};

use crate::graphics;
use crate::names::same;
use crate::spatial;
use crate::types::{self, PROJECT, VIEW_FILTER, project};

/// The most bytes the remarks of an issue take.
pub const REMARK_BYTES: u64 = 65_536;
/// The most bytes the clash rules of a project take.
pub const RULE_BYTES: u64 = 65_536;
/// The most remarks of an issue, and the most clash rules of a project.
pub const MOST: usize = 200;
/// The longest remark, in characters.
pub const LONGEST: usize = 2_000;
/// The longest name, in characters.
pub const NAME: usize = 200;
/// The range of the depth of an overlap, in meters.
pub const TOLERANCE_RANGE: (f64, f64) = (1.0e-4, 1.0);
/// The range of a clearance, in meters.
pub const CLEARANCE_RANGE: (f64, f64) = (0.0, 10.0);

/// What someone wrote about an issue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Remark {
    /// The moment, `2026-12-31T10:00:00Z`.
    pub date: String,
    /// Who wrote it.
    pub author: String,
    /// The text.
    pub text: String,
}

impl Remark {
    fn sound(&self) -> bool {
        let short = |t: &str, most: usize| !t.is_empty() && t.chars().count() <= most;
        short(&self.date, 40) && short(&self.author, NAME) && short(&self.text, LONGEST)
    }
}

/// The remarks in the text of an issue record; none when it cannot be read.
#[must_use]
pub fn remarks(text: &str) -> Vec<Remark> {
    serde_json::from_str(text)
        .ok()
        .filter(|r: &Vec<Remark>| r.len() <= MOST && r.iter().all(Remark::sound))
        .unwrap_or_default()
}

/// The text `remarks` are kept as; `None` when they are too many or too long.
#[must_use]
pub fn remarks_text(remarks: &[Remark]) -> Option<String> {
    (remarks.len() <= MOST && remarks.iter().all(Remark::sound))
        .then(|| serde_json::to_string(remarks).ok())
        .flatten()
        .filter(|t| t.len() as u64 <= REMARK_BYTES)
}

/// One side of a clash rule: the elements of the kinds that the filter takes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Side {
    /// The element kinds (`wall`, `run`, ...); every kind when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<String>,
    /// The name of a view filter whose elements alone count.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
}

impl Side {
    fn sound(&self) -> bool {
        let known = |k: &String| types::KEYS.contains(&format!("archbuilder.{k}").as_str());
        self.kinds.len() <= types::KEYS.len()
            && self.kinds.iter().all(known)
            && self
                .filter
                .as_ref()
                .is_none_or(|f| !f.is_empty() && f.chars().count() <= NAME)
    }

    /// The elements the filter of this side takes; `None` when it has none.
    ///
    /// # Errors
    /// The name of the filter when the project has no filter of that name.
    pub fn elements(&self, snapshot: &Snapshot) -> Result<Option<BTreeSet<ObjectId>>, String> {
        let Some(name) = &self.filter else {
            return Ok(None);
        };
        spatial::objects(snapshot, VIEW_FILTER)
            .iter()
            .find(|f| types::text(&f.values, 0).is_some_and(|n| same(n, name)))
            .and_then(|f| graphics::taken(snapshot, f))
            .map(Some)
            .ok_or_else(|| name.clone())
    }
}

/// A clash check of the project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClashRule {
    /// The name.
    pub name: String,
    /// One side.
    #[serde(default)]
    pub first: Side,
    /// The other side.
    #[serde(default)]
    pub second: Side,
    /// Overlaps shallower than this do not count, in meters.
    pub tolerance: f64,
    /// Elements closer than this count too, in meters.
    pub clearance: f64,
}

impl ClashRule {
    fn sound(&self) -> bool {
        let within = |v: f64, (low, high): (f64, f64)| (low..=high).contains(&v);
        !self.name.trim().is_empty()
            && self.name.chars().count() <= NAME
            && self.first.sound()
            && self.second.sound()
            && within(self.tolerance, TOLERANCE_RANGE)
            && within(self.clearance, CLEARANCE_RANGE)
    }
}

/// The clash rules of the project of `snapshot`.
#[must_use]
pub fn rules(snapshot: &Snapshot) -> Vec<ClashRule> {
    spatial::objects(snapshot, PROJECT)
        .first()
        .and_then(|p| {
            serde_json::from_str(types::text(&p.values, project::CLASH_RULES)?)
                .ok()
                .filter(|r: &Vec<ClashRule>| rules_sound(r))
        })
        .unwrap_or_default()
}

fn rules_sound(rules: &[ClashRule]) -> bool {
    rules.len() <= MOST
        && rules.iter().all(ClashRule::sound)
        && rules
            .iter()
            .enumerate()
            .all(|(i, a)| rules.iter().skip(i + 1).all(|b| !same(&a.name, &b.name)))
}

/// The text `rules` are kept as; `None` when one is not valid or two have the same name.
#[must_use]
pub fn rules_text(rules: &[ClashRule]) -> Option<String> {
    rules_sound(rules)
        .then(|| serde_json::to_string(rules).ok())
        .flatten()
        .filter(|t| t.len() as u64 <= RULE_BYTES)
}
