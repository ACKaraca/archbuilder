//! What the model may do. These rules are code: no text in a document, a tool answer or a request
//! changes them.

use std::collections::BTreeSet;

use arc_command::{CommandSpec, Permission, UndoBehavior};
use serde_json::Value;

/// Commands that are never available, by the start of their identifier.
const DENIED: [&str; 5] = [
    "archbuilder.file.",
    "archbuilder.shortcuts.",
    "archbuilder.family.publish",
    "archbuilder.view.open",
    "archbuilder.clipboard.",
];

/// Parameters shaped like points that are displacements or are measured from an object, not places
/// in the model.
const RELATIVE: [&str; 4] = ["displacement", "offset", "profile", "loops"];

/// The fields of `archbuilder.property.set` that hold a coordinate.
const COORDINATE_FIELDS: [&str; 6] = ["start_x", "start_y", "end_x", "end_y", "x", "y"];

/// Whether the model may run the command: it only reads and edits the document, and undo takes its
/// edits back.
#[must_use]
pub fn allowed(spec: &CommandSpec) -> bool {
    let permissions = spec.permissions();
    let edits = permissions.contains(&Permission::Edit);
    spec.id().starts_with("archbuilder.")
        && !DENIED.iter().any(|d| spec.id().starts_with(d))
        && permissions
            .iter()
            .all(|p| matches!(p, Permission::Read | Permission::Edit))
        && (!edits || spec.undo() == UndoBehavior::Undoable)
}

/// The coordinates the model may use: those a tool gave it and those the person wrote.
#[derive(Debug, Clone, Default)]
pub struct Known(BTreeSet<i64>);

/// Coordinates are compared to a hundredth of a millimetre.
#[allow(
    clippy::cast_possible_truncation,
    reason = "the value is clamped to the range of the model first"
)]
fn grain(value: f64) -> i64 {
    (value.clamp(-1e9, 1e9) * 1e5).round() as i64
}

impl Known {
    /// Notes every number in a list of two or three numbers of a tool's answer.
    pub fn learn(&mut self, value: &Value) {
        match value {
            Value::Array(list) => {
                if is_point(list) {
                    self.0
                        .extend(list.iter().filter_map(Value::as_f64).map(grain));
                }
                list.iter().for_each(|v| self.learn(v));
            }
            Value::Object(map) => map.values().for_each(|v| self.learn(v)),
            _ => {}
        }
    }

    /// Notes the numbers a person wrote, also read as centimetres and millimetres.
    pub fn learn_text(&mut self, text: &str) {
        for word in text.split(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',' | '-'))) {
            let word = word.trim_end_matches(['.', ',', '-']);
            let decimal = word.replace(',', ".");
            for part in word.split(',').chain([decimal.as_str()]) {
                if let Ok(value) = part.parse::<f64>() {
                    for factor in [1.0, 0.01, 0.001] {
                        self.0.insert(grain(value * factor));
                        self.0.insert(grain(-value * factor));
                    }
                }
            }
        }
    }

    /// Whether a coordinate may be used; 0 always may.
    #[must_use]
    pub fn has(&self, value: f64) -> bool {
        let at = grain(value);
        at == 0 || (at - 1..=at + 1).any(|v| self.0.contains(&v))
    }
}

fn is_point(list: &[Value]) -> bool {
    matches!(list.len(), 2 | 3) && list.iter().all(Value::is_number)
}

/// The names of the parameters that take places in the model, from the schema.
fn point_names(
    schema: &Value,
    definitions: Option<&Value>,
    name: &str,
    depth: u8,
    out: &mut BTreeSet<String>,
) {
    if depth > 12 {
        return;
    }
    match schema {
        Value::Object(map) => {
            let size = map.get("minItems").and_then(Value::as_u64);
            if matches!(size, Some(2 | 3))
                && size == map.get("maxItems").and_then(Value::as_u64)
                && schema.pointer("/items/type").and_then(Value::as_str) == Some("number")
            {
                out.insert(name.to_owned());
            }
            for (key, value) in map {
                match key.as_str() {
                    "properties" => {
                        for (name, value) in value.as_object().into_iter().flatten() {
                            point_names(value, definitions, name, depth + 1, out);
                        }
                    }
                    "$ref" => {
                        let target = value
                            .as_str()
                            .and_then(|r| r.rsplit('/').next())
                            .and_then(|n| definitions?.get(n));
                        if let Some(target) = target {
                            point_names(target, definitions, name, depth + 1, out);
                        }
                    }
                    "$defs" => {}
                    _ => point_names(value, definitions, name, depth + 1, out),
                }
            }
        }
        Value::Array(list) => {
            for value in list {
                point_names(value, definitions, name, depth + 1, out);
            }
        }
        _ => {}
    }
}

fn unknown_in(
    value: &Value,
    name: &str,
    points: &BTreeSet<String>,
    known: &Known,
) -> Option<String> {
    match value {
        Value::Array(list) if is_point(list) && points.contains(name) => list
            .iter()
            .filter_map(Value::as_f64)
            .find(|v| !known.has(*v))
            .map(|v| format!("{name}: {v}")),
        Value::Array(list) => list.iter().find_map(|v| unknown_in(v, name, points, known)),
        Value::Object(map) => map
            .iter()
            .find_map(|(k, v)| unknown_in(v, k, points, known)),
        _ => None,
    }
}

/// The first coordinate of `params` that neither a tool nor the person gave, with its parameter.
#[must_use]
pub fn invented(spec: &CommandSpec, params: &Value, known: &Known) -> Option<String> {
    let schema = spec.params_schema();
    let mut points = BTreeSet::new();
    point_names(schema, schema.get("$defs"), "", 0, &mut points);
    for name in RELATIVE {
        points.remove(name);
    }
    if let Some(found) = unknown_in(params, "", &points, known) {
        return Some(found);
    }
    let field = params.get("field").and_then(Value::as_str)?;
    if !COORDINATE_FIELDS.contains(&field) {
        return None;
    }
    let value = params.get("value")?;
    match value.as_f64() {
        Some(v) if known.has(v) => None,
        _ => Some(format!("{field}: {value}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers_come_from_answers_and_from_the_person() {
        let mut known = Known::default();
        assert!(known.has(0.0) && !known.has(3.5));
        known.learn(&json!({ "at": [3.5, 1.0], "count": 7, "list": [1, 2, 3, 4] }));
        assert!(known.has(3.5) && known.has(1.0) && !known.has(7.0) && !known.has(4.0));
        known.learn_text("A wall from (2,25; 3) to 4500 mm, -7.");
        assert!(known.has(2.25) && known.has(3.0) && known.has(4.5) && known.has(-7.0));
        assert!(!known.has(5.0));
    }
}
