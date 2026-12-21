//! The rule sets: minimum sizes, stair, exit and distance values, each with its source.

use std::collections::BTreeMap;

use arc_base::{Error, Result};
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::geom::{Mm, mm};

/// The largest rule file that is read.
const MAX_FILE: usize = 1 << 20;

/// One value with its origin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleValue {
    /// The number, in `unit`.
    pub value: f64,
    /// `m`, `m2`, `persons`, `storeys` and so on.
    pub unit: String,
    /// Where the value comes from.
    pub source: String,
    /// Whether the value was read in the source itself.
    pub verified: bool,
}

/// A set of values by key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    /// The short name.
    pub id: String,
    /// The title for reports.
    pub title: String,
    /// The values by key.
    pub values: BTreeMap<String, RuleValue>,
}

const DEFAULT: &str = include_str!("../rules/default.toml");
const TR: &str = include_str!("../rules/tr.toml");

impl Rules {
    /// The names of the built-in sets.
    pub const NAMES: [&'static str; 2] = ["default", "tr"];

    /// A built-in rule set.
    ///
    /// # Errors
    /// `ab.assist.rules_unknown` for another name.
    pub fn named(id: &str) -> Result<Self> {
        match id {
            "default" => Self::parse(DEFAULT),
            "tr" => Self::parse(TR),
            _ => Err(Error::new(codes::RULES_UNKNOWN).with_arg("name", id)),
        }
    }

    /// Reads a rule set from its text. Keys it leaves out are taken from the default set.
    ///
    /// # Errors
    /// `ab.assist.rules_invalid` when the text is not a rule set or a value is not a positive
    /// number.
    pub fn parse(text: &str) -> Result<Self> {
        let invalid =
            |reason: String| Error::new(codes::RULES_INVALID).with_detail("reason", reason);
        if text.len() > MAX_FILE {
            return Err(invalid("size".into()));
        }
        let mut rules: Self = toml::from_str(text).map_err(|e| invalid(e.to_string()))?;
        if let Some((key, _)) = rules
            .values
            .iter()
            .find(|(_, v)| !v.value.is_finite() || v.value < 0.0 || v.value > 1e6)
        {
            return Err(invalid(key.clone()));
        }
        if rules.id != "default" {
            let base: Self = toml::from_str(DEFAULT).map_err(|e| invalid(e.to_string()))?;
            for (key, value) in base.values {
                rules.values.entry(key).or_insert(value);
            }
        }
        Ok(rules)
    }

    /// The number of a key; 0 for a key no set has.
    #[must_use]
    pub fn num(&self, key: &str) -> f64 {
        self.values.get(key).map_or(0.0, |v| v.value)
    }

    /// A length in millimetres.
    #[must_use]
    pub fn mm(&self, key: &str) -> Mm {
        mm(self.num(key))
    }

    /// Whether the value of `key` was read in its source.
    #[must_use]
    pub fn verified(&self, key: &str) -> bool {
        self.values.get(key).is_some_and(|v| v.verified)
    }

    /// The keys whose values were not read in their source; reports list them.
    #[must_use]
    pub fn unverified(&self) -> Vec<&str> {
        self.values
            .iter()
            .filter(|(_, v)| !v.verified)
            .map(|(k, _)| k.as_str())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_sets_have_the_same_keys() {
        let default = Rules::named("default").unwrap();
        let tr: Rules = toml::from_str(TR).unwrap();
        for key in tr.values.keys() {
            assert!(default.values.contains_key(key), "{key}");
        }
        for key in default.values.keys() {
            assert!(tr.values.contains_key(key), "{key}");
        }
        assert!(tr.unverified().contains(&"parking.residential.per_unit"));
        assert_eq!(tr.mm("stair.min_width.residential"), 1200);
        assert!(Rules::named("x").is_err());
        assert!(Rules::parse("id = 3").is_err());
    }
}
