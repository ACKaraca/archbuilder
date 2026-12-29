//! The conditions of a view filter as rows: a field, a test and a value, joined by all or any,
//! with groups that are joined the other way.

use std::collections::BTreeMap;

use arc_base::Dimension;
use arc_doc::{Snapshot, ValueType};
use arc_solve::Value;
use serde::{Deserialize, Serialize};

use crate::element_type::TypeKind;
use crate::expr::DataType;
use crate::units::UnitKind;
use crate::view::Category;
use crate::{names, parameter, types};

/// The most bytes of the conditions of a filter.
pub const MAX_BYTES: u64 = 65_536;
/// The most conditions of a filter, those of its groups included.
pub const MAX_CONDITIONS: usize = 100;
/// The longest field name or value, in characters.
const MAX_TEXT: usize = 200;

/// How a field is compared with the value of a condition.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Test {
    /// Equal; texts without regard to capitals.
    #[default]
    Is,
    /// Not equal.
    IsNot,
    /// A text with the value in it.
    Contains,
    /// A text without the value in it.
    Lacks,
    /// A text that begins with the value.
    Begins,
    /// A text that ends with the value.
    Ends,
    /// A number above the value.
    More,
    /// A number of the value or above.
    AtLeast,
    /// A number below the value.
    Less,
    /// A number of the value or below.
    AtMost,
    /// The element has the field, and not empty.
    Filled,
    /// The element lacks the field, or it is empty.
    Empty,
}

impl Test {
    /// Every test, in the order they are offered.
    pub const ALL: [Self; 12] = [
        Self::Is,
        Self::IsNot,
        Self::Contains,
        Self::Lacks,
        Self::Begins,
        Self::Ends,
        Self::More,
        Self::AtLeast,
        Self::Less,
        Self::AtMost,
        Self::Filled,
        Self::Empty,
    ];

    /// Whether it compares with a value.
    #[must_use]
    pub const fn takes_value(self) -> bool {
        !matches!(self, Self::Filled | Self::Empty)
    }

    /// Whether it works on texts, on numbers and on yes or no.
    #[must_use]
    pub const fn works_on(self) -> (bool, bool, bool) {
        match self {
            Self::Is | Self::IsNot | Self::Filled | Self::Empty => (true, true, true),
            Self::Contains | Self::Lacks | Self::Begins | Self::Ends => (true, false, false),
            Self::More | Self::AtLeast | Self::Less | Self::AtMost => (false, true, false),
        }
    }
}

/// A condition on one field.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Condition {
    /// The name of the field: `name`, `type`, a field of the element or its type, or a parameter.
    pub field: String,
    /// The test.
    pub test: Test,
    /// The value: a text, a number in SI units with a decimal point, or `true` or `false`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub value: String,
}

impl Condition {
    fn sound(&self) -> bool {
        let short = |t: &str| t.chars().count() <= MAX_TEXT && !t.chars().any(char::is_control);
        !self.field.trim().is_empty() && short(&self.field) && short(&self.value)
    }

    fn holds(&self, values: &BTreeMap<String, Value>) -> bool {
        let found = values.get(&self.field);
        let empty = match found {
            None => true,
            Some(Value::Text(t)) => t.trim().is_empty(),
            Some(_) => false,
        };
        match self.test {
            Test::Empty => return empty,
            Test::Filled => return !empty,
            _ => {}
        }
        // What an element does not have is not equal to anything, and holds nothing.
        let Some(found) = found else {
            return matches!(self.test, Test::IsNot | Test::Lacks);
        };
        match found {
            Value::Number(_) | Value::Bare(_) => {
                let n = match found {
                    Value::Number(n) => n.value(),
                    Value::Bare(v) => *v,
                    _ => return false,
                };
                let Ok(value) = self.value.trim().parse::<f64>() else {
                    return false;
                };
                // Two lengths that read the same are the same, whatever their last digits.
                let same = (n - value).abs() <= 1.0e-6 * value.abs().max(1.0);
                match self.test {
                    Test::Is => same,
                    Test::IsNot => !same,
                    Test::More => n > value && !same,
                    Test::AtLeast => n > value || same,
                    Test::Less => n < value && !same,
                    Test::AtMost => n < value || same,
                    _ => false,
                }
            }
            Value::Bool(b) => {
                let same = self.value.trim() == if *b { "true" } else { "false" };
                match self.test {
                    Test::Is => same,
                    Test::IsNot => !same,
                    _ => false,
                }
            }
            Value::Text(text) => {
                let (text, value) = (names::fold(text), names::fold(&self.value));
                match self.test {
                    Test::Is => text == value,
                    Test::IsNot => text != value,
                    Test::Contains => text.contains(&value),
                    Test::Lacks => !text.contains(&value),
                    Test::Begins => text.starts_with(&value),
                    Test::Ends => text.ends_with(&value),
                    _ => false,
                }
            }
            _ => false,
        }
    }
}

/// Conditions joined by all or any.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Group {
    /// Whether one of them is enough.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub any: bool,
    /// The conditions.
    pub conditions: Vec<Condition>,
}

/// The conditions of a filter: its own and those of its groups.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Conditions {
    /// Whether one of the conditions and groups is enough.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub any: bool,
    /// The conditions outside the groups.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<Condition>,
    /// The groups; each counts as one condition.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<Group>,
}

impl Conditions {
    /// The conditions of the text a filter keeps.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok().filter(Self::sound)
    }

    /// The text a filter keeps.
    #[must_use]
    pub fn text(&self) -> Option<String> {
        self.sound()
            .then(|| serde_json::to_string(self).ok())
            .flatten()
    }

    /// Whether there is a condition, no group is empty and every condition names a field.
    #[must_use]
    pub fn sound(&self) -> bool {
        let count = self.conditions.len()
            + self
                .groups
                .iter()
                .map(|g| g.conditions.len())
                .sum::<usize>();
        (1..=MAX_CONDITIONS).contains(&count)
            && self.groups.iter().all(|g| !g.conditions.is_empty())
            && self
                .conditions
                .iter()
                .chain(self.groups.iter().flat_map(|g| &g.conditions))
                .all(Condition::sound)
    }

    /// Whether an element with the fields `values` meets them.
    #[must_use]
    pub fn hold(&self, values: &BTreeMap<String, Value>) -> bool {
        let met = |any: bool, mut found: Box<dyn Iterator<Item = bool> + '_>| {
            if any {
                found.any(|m| m)
            } else {
                found.all(|m| m)
            }
        };
        let of = |g: &Group| {
            met(
                g.any,
                Box::new(g.conditions.iter().map(|c| c.holds(values))),
            )
        };
        let own = self.conditions.iter().map(|c| c.holds(values));
        met(self.any, Box::new(own.chain(self.groups.iter().map(of))))
    }
}

/// What a field holds, as far as a condition on it asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Holds {
    /// A text.
    Text,
    /// Yes or no.
    Flag,
    /// A number, of a kind of unit or none.
    Number(Option<UnitKind>),
    /// One of these names.
    Choice(Vec<String>),
}

fn unit_of(dimension: Dimension) -> Option<UnitKind> {
    [
        (Dimension::LENGTH, UnitKind::Length),
        (Dimension::AREA, UnitKind::Area),
        (Dimension::VOLUME, UnitKind::Volume),
        (Dimension::ANGLE, UnitKind::Angle),
    ]
    .into_iter()
    .find(|(d, _)| *d == dimension)
    .map(|(_, unit)| unit)
}

/// The fields a condition on the elements of `categories` can read, by name: those of the
/// elements, of their types and the parameters bound to them.
#[must_use]
pub fn fields(snapshot: &Snapshot, categories: &[Category]) -> BTreeMap<String, Holds> {
    let mut out = BTreeMap::from([
        ("name".to_owned(), Holds::Text),
        ("type".to_owned(), Holds::Text),
    ]);
    let kinds: Vec<&str> = types::ELEMENTS
        .iter()
        .copied()
        .filter(|k| Category::of_key(k).is_some_and(|c| categories.contains(&c)))
        .collect();
    let of_types = kinds
        .iter()
        .filter_map(|k| TypeKind::of_instance_key(k).map(TypeKind::key));
    for key in kinds.iter().copied().chain(of_types) {
        let Some(decl) = snapshot.registry().get(key) else {
            continue;
        };
        for field in &decl.schema.fields {
            let holds = match &field.value_type {
                ValueType::String => Holds::Text,
                ValueType::Bool => Holds::Flag,
                ValueType::F64 | ValueType::I64 => Holds::Number(None),
                ValueType::Quantity(d) => Holds::Number(unit_of(*d)),
                ValueType::Enum(variants) => {
                    Holds::Choice(variants.iter().map(|v| v.name.clone()).collect())
                }
                _ => continue,
            };
            out.entry(field.name.clone()).or_insert(holds);
        }
    }
    for p in parameter::all(snapshot) {
        if !p.categories.iter().any(|c| kinds.contains(&c.as_str())) {
            continue;
        }
        let holds = match p.data {
            DataType::Boolean => Holds::Flag,
            data => match data.dimension() {
                Some(d) => Holds::Number(unit_of(d)),
                None => Holds::Text,
            },
        };
        out.insert(p.identifier, holds);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn condition(field: &str, test: Test, value: &str) -> Condition {
        Condition {
            field: field.to_owned(),
            test,
            value: value.to_owned(),
        }
    }

    #[test]
    fn groups_are_joined_the_other_way() {
        let of = |name: &str, bearing: bool| {
            BTreeMap::from([
                ("name".to_owned(), Value::text(name)),
                ("bearing".to_owned(), Value::Bool(bearing)),
            ])
        };
        // Bearing, and named W1 or something with "dış".
        let rows = Conditions {
            any: false,
            conditions: vec![condition("bearing", Test::Is, "true")],
            groups: vec![Group {
                any: true,
                conditions: vec![
                    condition("name", Test::Is, "w1"),
                    condition("name", Test::Contains, "DIŞ"),
                ],
            }],
        };
        assert!(rows.hold(&of("W1", true)));
        assert!(rows.hold(&of("Kuzey dış duvar", true)));
        assert!(!rows.hold(&of("W1", false)));
        assert!(!rows.hold(&of("W2", true)));
        assert_eq!(
            rows.text().as_deref().and_then(Conditions::read),
            Some(rows)
        );
    }

    #[test]
    fn a_field_an_element_lacks_is_empty_and_meets_no_comparison() {
        let none = BTreeMap::new();
        assert!(condition("mark", Test::Empty, "").holds(&none));
        assert!(condition("mark", Test::IsNot, "A").holds(&none));
        assert!(!condition("mark", Test::Is, "").holds(&none));
        assert!(!condition("mark", Test::More, "1").holds(&none));
        assert!(!Conditions::default().sound());
    }
}
