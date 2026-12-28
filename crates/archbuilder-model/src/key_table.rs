//! Key tables: values that go with a name. A table lists keys, such as the names of rooms, and for
//! each the values its elements should have, such as the finishes of a bedroom. The tables are kept
//! with the project as text; which elements differ from them is worked out and never stored.

use std::collections::BTreeSet;

use arc_base::{ObjectId, Result};
use arc_doc::Snapshot;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::element_type as et;
use crate::names::{fold, same};
use crate::schedule::{self, Category, Cell, Edit, Field, Measure, Schedule};
use crate::spatial;
use crate::targets::is_called;
use crate::types::{self, PROJECT, project};

/// The longest text the project keeps for all its tables, in bytes.
pub const MAX_BYTES: u64 = 262_144;
/// The most tables, columns of a table and rows of a table.
const MAX_TABLES: usize = 50;
const MAX_COLUMNS: usize = 20;
const MAX_ROWS: usize = 1000;
/// The longest text of a cell, in characters.
const MAX_TEXT: usize = 500;

/// One key with its values.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Row {
    /// The key: what the column [`KeyTable::by`] says of its elements. An element whose text has a
    /// number behind the key belongs to it too.
    pub key: String,
    /// A value for each column: a text, a number in meters, or null to leave the element alone.
    pub values: Vec<Json>,
}

/// A key table.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyTable {
    /// The name.
    pub name: String,
    /// The name of the category of its elements ([`Category::name`]).
    pub category: String,
    /// The column of the category the keys are looked up in.
    pub by: String,
    /// The columns that are set.
    pub columns: Vec<String>,
    /// The keys.
    pub rows: Vec<Row>,
}

/// A cell of the model that is not what a table says.
#[derive(Debug, Clone, PartialEq)]
pub struct Difference {
    /// The element.
    pub element: ObjectId,
    /// The row and the column of the table.
    pub at: (usize, usize),
}

/// The columns of `category` that keys can be looked up in.
pub fn key_columns(category: Category) -> impl Iterator<Item = &'static str> {
    category
        .columns()
        .iter()
        .filter(|c| c.measure == Measure::Text)
        .map(|c| c.key)
}

/// The columns of `category` a table can set: what belongs to each element and not to its type.
pub fn value_columns(category: Category) -> impl Iterator<Item = &'static schedule::Column> {
    let kind = schedule::type_kind(category);
    category.columns().iter().filter(move |c| match c.edit {
        Edit::Field("type") | Edit::Read => false,
        Edit::Field(name) => !kind.is_some_and(|k| et::is_copied(k, name)),
    })
}

impl KeyTable {
    /// The category, when it is known.
    #[must_use]
    pub fn category(&self) -> Option<Category> {
        Category::of_name(&self.category)
    }

    /// Whether the columns are those of the category and every row has a value for each.
    #[must_use]
    pub fn valid(&self) -> bool {
        let text = |s: &str| s.chars().count() <= MAX_TEXT;
        let Some(category) = self.category() else {
            return false;
        };
        let mut seen = BTreeSet::new();
        let mut keys = BTreeSet::new();
        !self.name.trim().is_empty()
            && text(&self.name)
            && key_columns(category).any(|k| k == self.by)
            && (1..=MAX_COLUMNS).contains(&self.columns.len())
            && self.columns.iter().all(|c| {
                *c != self.by && seen.insert(c) && value_columns(category).any(|k| k.key == *c)
            })
            && self.rows.len() <= MAX_ROWS
            && self.rows.iter().all(|r| {
                !r.key.trim().is_empty()
                    && text(&r.key)
                    && keys.insert(fold(&r.key))
                    && r.values.len() == self.columns.len()
                    && r.values.iter().all(|v| match v {
                        Json::Null => true,
                        Json::Number(n) => n.as_f64().is_some_and(f64::is_finite),
                        Json::String(s) => text(s),
                        _ => false,
                    })
            })
    }

    /// The row the text `value` of an element belongs to: the one with that key, else the one whose
    /// key it has with a number behind it.
    #[must_use]
    pub fn row_of(&self, value: &str) -> Option<usize> {
        self.rows
            .iter()
            .position(|r| same(&r.key, value))
            .or_else(|| self.rows.iter().position(|r| is_called(value, &r.key)))
    }

    /// What the elements of the category say in the column of the keys, each once.
    ///
    /// # Errors
    /// Those of [`schedule::table`].
    pub fn keys(&self, snapshot: &Snapshot) -> Result<Vec<String>> {
        let found = self.elements(snapshot, &[])?;
        let mut out: Vec<String> = Vec::new();
        let mut seen = BTreeSet::new();
        for (_, cells) in found {
            if let Some(Cell::Text(key)) = cells.into_iter().next() {
                let bare = key.trim_end_matches(|c: char| c.is_ascii_digit() || c.is_whitespace());
                // A mark that is only a number is its own key.
                let key = if bare.is_empty() { key.as_str() } else { bare };
                if !key.trim().is_empty() && seen.insert(fold(key)) {
                    out.push(key.to_owned());
                }
            }
        }
        out.sort_by_key(|k| fold(k));
        out.truncate(MAX_ROWS);
        Ok(out)
    }

    /// The elements of the category with the cell of the keys and those of `columns`.
    fn elements(
        &self,
        snapshot: &Snapshot,
        columns: &[String],
    ) -> Result<Vec<(ObjectId, Vec<Cell>)>> {
        let Some(category) = self.category() else {
            return Ok(Vec::new());
        };
        let mut schedule = Schedule::new(&self.name, category);
        schedule.fields = std::iter::once(&self.by)
            .chain(columns)
            .map(|k| Field::built_in(k))
            .collect();
        Ok(schedule::table(snapshot, &schedule)?
            .rows
            .into_iter()
            .filter_map(|r| Some((*r.elements.first()?, r.cells)))
            .collect())
    }

    /// The cells of the model that are not what the table says.
    ///
    /// # Errors
    /// Those of [`schedule::table`].
    pub fn differences(&self, snapshot: &Snapshot) -> Result<Vec<Difference>> {
        let mut out = Vec::new();
        for (element, cells) in self.elements(snapshot, &self.columns)? {
            let mut cells = cells.into_iter();
            let Some(Cell::Text(key)) = cells.next() else {
                continue;
            };
            let Some(at) = self.row_of(&key) else {
                continue;
            };
            let values = self.rows.get(at).map_or(&[][..], |r| r.values.as_slice());
            for (column, (cell, wanted)) in cells.zip(values).enumerate() {
                let equal = match (wanted, &cell) {
                    (Json::Null, _) => true,
                    (Json::Number(n), Cell::Number(v)) => {
                        n.as_f64().is_some_and(|n| (n - v).abs() < 1.0e-6)
                    }
                    (Json::String(s), cell) => s.trim() == cell.display().trim(),
                    _ => false,
                };
                if !equal {
                    out.push(Difference {
                        element,
                        at: (at, column),
                    });
                }
            }
        }
        Ok(out)
    }
}

/// The key tables of the project of `snapshot`.
#[must_use]
pub fn all(snapshot: &Snapshot) -> Vec<KeyTable> {
    spatial::objects(snapshot, PROJECT)
        .first()
        .and_then(|p| parse(types::text(&p.values, project::KEY_TABLES)?))
        .unwrap_or_default()
}

/// The tables in the text of the project record, when they are sound.
#[must_use]
pub fn parse(text: &str) -> Option<Vec<KeyTable>> {
    serde_json::from_str(text)
        .ok()
        .filter(|t: &Vec<KeyTable>| sound(t))
}

/// Whether every table is valid and no two have the same name.
#[must_use]
pub fn sound(tables: &[KeyTable]) -> bool {
    let mut names = BTreeSet::new();
    tables.len() <= MAX_TABLES
        && tables
            .iter()
            .all(|t| t.valid() && names.insert(fold(&t.name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finishes() -> KeyTable {
        KeyTable {
            name: "Finishes".to_owned(),
            category: "rooms".to_owned(),
            by: "name".to_owned(),
            columns: vec!["floor_finish".to_owned()],
            rows: ["Bedroom", "Bedroom 2"]
                .map(|key| Row {
                    key: key.to_owned(),
                    values: vec!["Parquet".into()],
                })
                .to_vec(),
        }
    }

    #[test]
    fn a_table_sets_only_what_belongs_to_each_element() {
        assert!(finishes().valid());
        let mut derived = finishes();
        derived.columns = vec!["area".to_owned()];
        assert!(!derived.valid());
        let mut typed = finishes();
        typed.category = "doors".to_owned();
        typed.by = "type".to_owned();
        typed.columns = vec!["width".to_owned()];
        assert!(!typed.valid(), "the width is that of the type");
        let text = serde_json::to_string(&vec![finishes()]).unwrap_or_default();
        assert_eq!(parse(&text), Some(vec![finishes()]));
        assert!(!sound(&[finishes(), finishes()]));
    }

    #[test]
    fn an_exact_key_comes_before_one_with_a_number_behind_it() {
        let table = finishes();
        assert_eq!(table.row_of("bedroom 2"), Some(1));
        assert_eq!(table.row_of("Bedroom 3"), Some(0));
        assert_eq!(table.row_of("Kitchen"), None);
    }
}
