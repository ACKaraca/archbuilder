//! Questions about a document: which elements there are, their values, and counts and sums that
//! come from the quantity rules and never from the model that asks.

use std::collections::BTreeMap;
use std::sync::Arc;

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot, Value as Stored, ValueType};
use archbuilder_model::element_type::{self as et, TypeKind};
use archbuilder_model::expr::Evaluated;
use archbuilder_model::quantity::{self, Quantities};
use archbuilder_model::types::{self, STOREY};
use archbuilder_model::{names, parameter, room, spatial, variable};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// The most objects one answer lists.
pub const MAX_LISTED: usize = 200;
/// The longest list or record of a field that is shown.
const MAX_ITEMS: usize = 24;
/// The quantities an answer sums up.
const SUMMED: [&str; 7] = [
    "length",
    "net_area",
    "gross_area",
    "side_area",
    "projected_area",
    "net_volume",
    "gross_volume",
];

/// How a condition compares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Compare {
    /// Equal; texts without regard to case.
    Equal,
    /// Not equal, or without a value.
    NotEqual,
    /// Below the value.
    Less,
    /// The value or below.
    AtMost,
    /// Above the value.
    Greater,
    /// The value or above.
    AtLeast,
    /// The text contains the value.
    Contains,
    /// There is no value, or an empty text.
    Missing,
    /// There is a value.
    Present,
}

/// One condition of a search.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    /// A field as the answers name it: a stored field, a quantity such as `net_area`, a project
    /// parameter by name, or `type.<field>` for a field of the element's type.
    pub field: String,
    /// The comparison.
    pub is: Compare,
    /// The value, lengths in meters and areas in square meters.
    #[serde(default)]
    pub value: Value,
}

/// A search for objects.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Find {
    /// The kind, for example `door`, `room`, `wall_type`, `storey`, `sheet`, `plan_view`.
    /// `element` means every building element.
    pub kind: String,
    /// Only on this storey: its identifier or its name.
    #[serde(default)]
    pub storey: Option<String>,
    /// Only the objects of an earlier answer, by the name it gave them, or `selection`.
    #[serde(default)]
    pub within: Option<String>,
    /// Conditions that must all hold.
    #[serde(default, rename = "where")]
    pub conditions: Vec<Condition>,
    /// Counts and sums for each value of this field.
    #[serde(default)]
    pub group_by: Option<String>,
    /// The fields to list for each object; the common ones when empty.
    #[serde(default)]
    pub fields: Vec<String>,
    /// How many objects to list, 0 to 200; 40 when absent. Counts and sums cover all of them.
    #[serde(default)]
    pub limit: Option<usize>,
}

/// The full type key of a kind name.
#[must_use]
pub fn kind_key(kind: &str) -> Option<&'static str> {
    let short = kind.trim().to_lowercase().replace([' ', '-'], "_");
    let short = short.strip_prefix("archbuilder.").unwrap_or(&short);
    let find = |name: &str| {
        types::KEYS
            .iter()
            .copied()
            .find(|k| k.strip_prefix("archbuilder.") == Some(name))
    };
    find(short).or_else(|| short.strip_suffix('s').and_then(find))
}

/// The kind of an object, short.
#[must_use]
pub fn kind_of(snapshot: &Snapshot, id: ObjectId) -> String {
    let key = spatial::type_of(snapshot, id).unwrap_or_default();
    key.strip_prefix("archbuilder.").unwrap_or(&key).to_owned()
}

/// The storey an object stands on, through its hosts.
#[must_use]
pub fn storey_of(snapshot: &Snapshot, id: ObjectId) -> Option<Arc<Object>> {
    let mut at = spatial::get(snapshot, id)?;
    for _ in 0..8 {
        if spatial::type_of(snapshot, at.id).as_deref() == Some(STOREY) {
            return Some(at);
        }
        at = spatial::get(snapshot, at.header.owner?)?;
    }
    None
}

fn name(object: &Object) -> &str {
    types::text(&object.values, 0).unwrap_or_default()
}

/// A stored value as JSON with the names of enum values; `None` for bytes and long lists.
fn plain(kind: &ValueType, value: &Stored) -> Option<Value> {
    match (kind, value) {
        (_, Stored::Geometry(_) | Stored::Opaque(_) | Stored::Asset(_) | Stored::Color(_)) => None,
        (ValueType::Enum(variants), Stored::Enum(code)) => Some(
            variants
                .iter()
                .find(|v| v.code == *code)
                .map_or_else(|| json!(code), |v| json!(v.name)),
        ),
        (ValueType::List(of), Stored::List(items)) if items.len() <= MAX_ITEMS => {
            items.iter().map(|v| plain(of, v)).collect()
        }
        (_, Stored::List(items)) => Some(json!(format!("{} items", items.len()))),
        (ValueType::Record(fields), Stored::Record(values)) => Some(Value::Object(
            fields
                .iter()
                .zip(values)
                .filter_map(|(f, v)| Some((f.name.clone(), plain(&f.value_type, v.as_ref()?)?)))
                .collect(),
        )),
        _ => serde_json::to_value(value).ok(),
    }
}

/// The stored fields of an object by name.
#[must_use]
pub fn stored_fields(snapshot: &Snapshot, object: &Object) -> Map<String, Value> {
    let Some(key) = spatial::type_of(snapshot, object.id) else {
        return Map::new();
    };
    let Some(declared) = snapshot.registry().get(&key) else {
        return Map::new();
    };
    declared
        .schema
        .fields
        .iter()
        .zip(&object.values)
        .filter_map(|(field, value)| {
            Some((
                field.name.clone(),
                plain(&field.value_type, value.as_ref()?)?,
            ))
        })
        .collect()
}

fn round(value: f64) -> Value {
    json!((value * 1e6).round() / 1e6)
}

fn measures(q: &Quantities) -> Vec<(&'static str, f64)> {
    [
        ("length", q.length),
        ("width", q.width),
        ("height", q.height),
        ("perimeter", q.perimeter),
        ("net_area", q.net_area),
        ("gross_area", q.gross_area),
        ("side_area", q.side_area),
        ("projected_area", q.projected_area),
        ("net_volume", q.net_volume),
        ("gross_volume", q.gross_volume),
    ]
    .into_iter()
    .filter_map(|(k, v)| Some((k, v?)))
    .collect()
}

/// Reads objects of one snapshot; keeps what is derived for a whole storey or document.
pub struct Reader<'a> {
    snapshot: &'a Snapshot,
    rooms: BTreeMap<ObjectId, room::Entry>,
    variables: Vec<(variable::Variable, Evaluated)>,
}

impl<'a> Reader<'a> {
    /// A reader of `snapshot`.
    #[must_use]
    pub fn new(snapshot: &'a Snapshot) -> Self {
        let rooms = spatial::objects(snapshot, STOREY)
            .iter()
            .flat_map(|s| room::of_storey(snapshot, s.id))
            .map(|e| (e.id, e))
            .collect();
        Self {
            snapshot,
            rooms,
            variables: variable::evaluate(snapshot).unwrap_or_default(),
        }
    }

    /// Everything known about an object: identity, storey, type, stored fields, quantities and
    /// project parameters. A quantity goes before a stored field of the same name.
    #[must_use]
    pub fn fields(&self, object: &Object) -> Map<String, Value> {
        let snapshot = self.snapshot;
        let mut out = stored_fields(snapshot, object);
        if let Ok(rows) = parameter::evaluate(snapshot, object, &self.variables) {
            for row in rows {
                let value = match row.value {
                    Evaluated::Number(v) => round(v),
                    Evaluated::Bool(v) => json!(v),
                    Evaluated::Text(v) => json!(v),
                };
                out.entry(row.parameter.name.clone()).or_insert(value);
            }
        }
        let quantities = match self.rooms.get(&object.id) {
            Some(entry) => Some(quantity::room(snapshot, entry)),
            None => quantity::of(snapshot, object),
        };
        for (key, value) in quantities.iter().flat_map(measures) {
            out.insert(key.to_owned(), round(value));
        }
        if let Some(entry) = self.rooms.get(&object.id) {
            out.insert("state".to_owned(), json!(entry.state().name()));
        }
        if let Some(storey) = storey_of(snapshot, object.id).filter(|s| s.id != object.id) {
            out.insert("storey".to_owned(), json!(name(&storey)));
        }
        if let Some((_, t)) = et::type_of_object(snapshot, object) {
            out.insert("type".to_owned(), json!(et::name(&t)));
        }
        out.insert("id".to_owned(), json!(object.id.to_string()));
        out.insert("kind".to_owned(), json!(kind_of(snapshot, object.id)));
        out
    }

    /// The field `wanted` of an object, by the exact name or without regard to case;
    /// `type.<field>` reads the element's type.
    fn field(&self, object: &Object, fields: &Map<String, Value>, wanted: &str) -> Option<Value> {
        if let Some(of_type) = wanted.strip_prefix("type.") {
            let (_, t) = et::type_of_object(self.snapshot, object)?;
            let fields = self.fields(&t);
            return self.field(&t, &fields, of_type);
        }
        fields.get(wanted).cloned().or_else(|| {
            fields
                .iter()
                .find(|(k, _)| names::same(k, wanted))
                .map(|(_, v)| v.clone())
        })
    }
}

fn as_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn holds(condition: &Condition, value: Option<&Value>) -> bool {
    let empty = value.is_none_or(|v| v.is_null() || v.as_str() == Some(""));
    let equal = || {
        let Some(value) = value else { return false };
        match (value.as_f64(), condition.value.as_f64()) {
            (Some(a), Some(b)) => (a - b).abs() < 1e-6,
            _ => names::same(&as_text(value), &as_text(&condition.value)),
        }
    };
    let ordered = |test: fn(f64, f64) -> bool| {
        value
            .and_then(Value::as_f64)
            .zip(condition.value.as_f64())
            .is_some_and(|(a, b)| test(a, b))
    };
    match condition.is {
        Compare::Missing => empty,
        Compare::Present => !empty,
        Compare::Equal => equal(),
        Compare::NotEqual => !equal(),
        Compare::Less => ordered(|a, b| a < b - 1e-9),
        Compare::AtMost => ordered(|a, b| a <= b + 1e-9),
        Compare::Greater => ordered(|a, b| a > b + 1e-9),
        Compare::AtLeast => ordered(|a, b| a >= b - 1e-9),
        Compare::Contains => value.is_some_and(|v| {
            names::fold(&as_text(v)).contains(&names::fold(&as_text(&condition.value)))
        }),
    }
}

#[derive(Default)]
struct Totals {
    count: usize,
    sums: BTreeMap<&'static str, f64>,
}

impl Totals {
    fn add(&mut self, fields: &Map<String, Value>) {
        self.count += 1;
        for key in SUMMED {
            if let Some(v) = fields.get(key).and_then(Value::as_f64) {
                *self.sums.entry(key).or_default() += v;
            }
        }
    }

    fn json(&self) -> Map<String, Value> {
        let mut out = Map::new();
        out.insert("count".to_owned(), json!(self.count));
        if !self.sums.is_empty() {
            let sums: Map<String, Value> = self
                .sums
                .iter()
                .map(|(k, v)| ((*k).to_owned(), round(*v)))
                .collect();
            out.insert("sums".to_owned(), Value::Object(sums));
        }
        out
    }
}

/// The storey named `wanted`, by identifier or name.
pub(super) fn storey_named(snapshot: &Snapshot, wanted: &str) -> Result<ObjectId, String> {
    let storeys = spatial::objects(snapshot, STOREY);
    let found: Vec<ObjectId> = storeys
        .iter()
        .filter(|s| s.id.to_string() == wanted || names::same(name(s), wanted))
        .map(|s| s.id)
        .collect();
    match found.as_slice() {
        [one] => Ok(*one),
        [] => Err(format!(
            "there is no storey {wanted}; the storeys are {}",
            storeys
                .iter()
                .map(|s| name(s))
                .collect::<Vec<_>>()
                .join(", ")
        )),
        _ => Err(format!(
            "several storeys are named {wanted}; use the identifier"
        )),
    }
}

/// Runs a search. `within` limits it to those objects. Gives the answer and every match.
///
/// # Errors
/// A sentence for the model when the kind, the storey or a field does not exist.
pub fn find(
    snapshot: &Snapshot,
    search: &Find,
    within: Option<&[ObjectId]>,
) -> Result<(Value, Vec<ObjectId>), String> {
    let keys: Vec<&str> = if matches!(search.kind.trim(), "element" | "elements") {
        types::ELEMENTS.to_vec()
    } else {
        vec![kind_key(&search.kind).ok_or_else(|| {
            let kinds: Vec<&str> = types::KEYS
                .iter()
                .filter_map(|k| k.strip_prefix("archbuilder."))
                .collect();
            format!(
                "there is no kind {}; the kinds are {}",
                search.kind,
                kinds.join(", ")
            )
        })?]
    };
    let storey = search
        .storey
        .as_deref()
        .map(|s| storey_named(snapshot, s))
        .transpose()?;
    let reader = Reader::new(snapshot);
    let limit = search.limit.unwrap_or(40).min(MAX_LISTED);
    let (mut all, mut groups) = (Totals::default(), BTreeMap::<String, Totals>::new());
    let (mut ids, mut listed) = (Vec::new(), Vec::new());
    let mut known_field = vec![false; search.conditions.len()];
    let mut seen_any = false;
    for object in keys.iter().flat_map(|k| spatial::objects(snapshot, k)) {
        if within.is_some_and(|w| !w.contains(&object.id))
            || storey.is_some_and(|s| storey_of(snapshot, object.id).map(|o| o.id) != Some(s))
        {
            continue;
        }
        seen_any = true;
        let fields = reader.fields(&object);
        let mut matches = true;
        for (condition, known) in search.conditions.iter().zip(&mut known_field) {
            let value = reader.field(&object, &fields, &condition.field);
            *known |= value.is_some();
            matches &= holds(condition, value.as_ref());
        }
        if !matches {
            continue;
        }
        all.add(&fields);
        if let Some(by) = &search.group_by {
            let value = reader.field(&object, &fields, by);
            groups
                .entry(value.as_ref().map(as_text).unwrap_or_default())
                .or_default()
                .add(&fields);
        }
        if listed.len() < limit {
            listed.push(row(&reader, &object, &fields, search));
        }
        ids.push(object.id);
    }
    let mut answer = all.json();
    let unknown: Vec<&str> = search
        .conditions
        .iter()
        .zip(&known_field)
        .filter(|(c, known)| seen_any && !**known && !declared(snapshot, &keys, &c.field))
        .map(|(c, _)| c.field.as_str())
        .collect();
    if !unknown.is_empty() {
        answer.insert("unknown_fields".to_owned(), json!(unknown));
    }
    if search.group_by.is_some() {
        let groups: Vec<Value> = groups
            .iter()
            .map(|(value, totals)| {
                let mut group = totals.json();
                group.insert("value".to_owned(), json!(value));
                Value::Object(group)
            })
            .collect();
        answer.insert("groups".to_owned(), json!(groups));
    }
    answer.insert("objects".to_owned(), json!(listed));
    Ok((Value::Object(answer), ids))
}

/// Whether a field of one of the kinds, or a project parameter, has this name.
fn declared(snapshot: &Snapshot, keys: &[&str], field: &str) -> bool {
    let (keys, field): (Vec<&str>, &str) = match field.strip_prefix("type.") {
        Some(field) => (
            keys.iter()
                .filter_map(|k| TypeKind::of_instance_key(k).map(TypeKind::key))
                .collect(),
            field,
        ),
        None => (keys.to_vec(), field),
    };
    SUMMED.contains(&field)
        || ["type", "storey", "width", "height", "perimeter"].contains(&field)
        || keys.iter().any(|key| {
            snapshot
                .registry()
                .get(key)
                .is_some_and(|d| d.schema.fields.iter().any(|f| names::same(&f.name, field)))
        })
        || parameter::all(snapshot)
            .iter()
            .any(|p| names::same(&p.name, field))
}

fn row(reader: &Reader<'_>, object: &Object, fields: &Map<String, Value>, search: &Find) -> Value {
    let mut out = Map::new();
    let mut take = |key: &str| {
        if let Some(value) = reader.field(object, fields, key) {
            out.insert(key.to_owned(), value);
        }
    };
    take("id");
    if search.fields.is_empty() {
        for key in ["kind", "name", "number", "type", "storey"] {
            take(key);
        }
        for key in ["length", "width", "height", "net_area"] {
            take(key);
        }
        for condition in &search.conditions {
            take(&condition.field);
        }
    } else {
        for key in &search.fields {
            take(key);
        }
    }
    Value::Object(out)
}

/// One object with its fields, its type's fields, its host and what it hosts.
#[must_use]
pub fn details(snapshot: &Snapshot, id: ObjectId) -> Option<Value> {
    let object = spatial::get(snapshot, id)?;
    let reader = Reader::new(snapshot);
    let short = |id: ObjectId| {
        let label = spatial::get(snapshot, id).map(|o| name(&o).to_owned());
        json!({ "id": id.to_string(), "kind": kind_of(snapshot, id), "name": label })
    };
    let mut out = json!({ "fields": reader.fields(&object) });
    if let Some(owner) = object.header.owner {
        out["owner"] = short(owner);
    }
    if let Some((_, t)) = et::type_of_object(snapshot, &object) {
        out["type"] = Value::Object(reader.fields(&t));
    }
    let owned: Vec<ObjectId> = snapshot
        .iter()
        .filter(|(_, o)| o.header.owner == Some(id))
        .map(|(_, o)| o.id)
        .collect();
    if !owned.is_empty() {
        out["owns"] = json!({
            "count": owned.len(),
            "objects": owned.iter().take(60).map(|id| short(*id)).collect::<Vec<_>>(),
        });
    }
    if let Some(relation) = archbuilder_model::insert::relation(snapshot, &object) {
        out["from_room"] = relation.from.map_or(Value::Null, short);
        out["to_room"] = relation.to.map_or(Value::Null, short);
    }
    Some(out)
}

/// The project at a glance: buildings with their storeys, counts, views, sheets, schedules and
/// selection sets.
#[must_use]
pub fn overview(snapshot: &Snapshot) -> Value {
    let list = |key: &str| -> Vec<Value> {
        spatial::objects(snapshot, key)
            .iter()
            .take(MAX_LISTED)
            .map(|o| json!({ "id": o.id.to_string(), "name": name(o) }))
            .collect()
    };
    let buildings: Vec<Value> = spatial::buildings(snapshot)
        .iter()
        .map(|b| {
            let storeys: Vec<Value> = spatial::storeys(snapshot, b.id)
                .iter()
                .map(|s| {
                    json!({
                        "id": s.storey.id.to_string(),
                        "name": name(&s.storey),
                        "elevation": s.elevation(),
                        "default_wall_height": spatial::default_wall_height(snapshot, &s.storey),
                    })
                })
                .collect();
            json!({ "id": b.id.to_string(), "name": name(b), "storeys": storeys })
        })
        .collect();
    let statistics = archbuilder_commands::stats::statistics(snapshot);
    json!({
        "has_project": spatial::project(snapshot).is_some(),
        "revision": snapshot.revision(),
        "buildings": buildings,
        "elements": statistics.elements,
        "by_kind": statistics.by_kind,
        "by_storey": statistics.by_storey,
        "display_units": statistics.display_units,
        "plan_views": list(types::PLAN_VIEW),
        "other_views": list(types::MODEL_VIEW),
        "sheets": list(types::SHEET),
        "schedules": list(types::SCHEDULE),
        "selection_sets": list(types::SELECTION_SET),
        "parameters": parameter::all(snapshot)
            .iter()
            .map(|p| json!({ "id": p.id.to_string(), "name": p.name, "identifier": p.identifier }))
            .collect::<Vec<_>>(),
    })
}
