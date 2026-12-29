//! What elements need from the document they come from: their types, families, sections, systems
//! and materials. A paste and a transfer between documents bring them along, so an element looks
//! in the other project as it did in its own.
//!
//! What the other document has already is used: a material or a system of the same name, a family
//! of the same identifier, and a type of the same name and values. A type of the same name with
//! other values comes under a free name.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use arc_base::{Error, ObjectId, Result};
use arc_command::Context;
use arc_doc::{Object, Snapshot, Value};
use archbuilder_model::types::{
    self, FAMILY, FAMILY_TYPE, MATERIAL, RUN_TYPE, SECTION_TYPE, SYSTEM,
};
use archbuilder_model::{names, spatial};

use crate::error::codes;
use crate::transfer::{TYPE_KINDS, free_name, remap};

/// The most objects that come along.
pub const MAX_BROUGHT: usize = 20_000;

/// An object to bring: its kind, its identifier in the other document and its values.
pub type Brought = (String, ObjectId, Vec<Option<Value>>);

fn is_brought(key: &str) -> bool {
    TYPE_KINDS.contains(&key)
        || [
            FAMILY,
            FAMILY_TYPE,
            MATERIAL,
            RUN_TYPE,
            SECTION_TYPE,
            SYSTEM,
        ]
        .contains(&key)
}

/// Calls `on` with every reference and every text in `value`.
fn walk(value: &Value, on: &mut dyn FnMut(Option<ObjectId>, Option<&str>)) {
    match value {
        Value::Reference(id) => on(Some(*id), None),
        Value::String(text) => on(None, Some(text)),
        Value::List(items) => items.iter().for_each(|v| walk(v, on)),
        Value::Map(entries) => entries.values().for_each(|v| walk(v, on)),
        Value::Record(fields) => fields.iter().flatten().for_each(|v| walk(v, on)),
        _ => {}
    }
}

/// What `values` of objects of `snapshot` need, each after what it needs itself.
pub fn needed<'a>(
    snapshot: &Snapshot,
    values: impl IntoIterator<Item = &'a [Option<Value>]>,
) -> Vec<Brought> {
    let mut texts: BTreeSet<String> = BTreeSet::new();
    let mut open: Vec<ObjectId> = Vec::new();
    let mut read = |values: &[Option<Value>], open: &mut Vec<ObjectId>| {
        for value in values.iter().flatten() {
            walk(value, &mut |id, text| {
                open.extend(id);
                if let Some(text) = text {
                    texts.insert(text.to_owned());
                }
            });
        }
    };
    for values in values {
        read(values, &mut open);
    }
    let mut found: Vec<(String, Arc<Object>)> = Vec::new();
    let mut seen: BTreeSet<ObjectId> = BTreeSet::new();
    while let Some(id) = open.pop() {
        if found.len() >= MAX_BROUGHT || !seen.insert(id) {
            continue;
        }
        let Some(key) = spatial::type_of(snapshot, id).filter(|k| is_brought(k)) else {
            continue;
        };
        if let Some(object) = spatial::get(snapshot, id) {
            read(&object.values, &mut open);
            found.push((key.to_string(), object));
        }
    }
    // Elements and types name their materials, some inside a longer text.
    let named = spatial::objects(snapshot, MATERIAL)
        .into_iter()
        .filter(|m| {
            types::text(&m.values, 0).is_some_and(|name| {
                texts.contains(name) || name.len() > 2 && texts.iter().any(|t| t.contains(name))
            })
        });
    found.extend(
        named
            .filter(|m| !seen.contains(&m.id))
            .map(|m| (MATERIAL.to_owned(), m)),
    );
    // A family type refers to its family, and nothing else refers to another.
    let rank = |key: &str| match key {
        MATERIAL => 0,
        FAMILY => 1,
        FAMILY_TYPE => 2,
        _ => 3,
    };
    found.sort_by_key(|(key, _)| rank(key));
    found
        .into_iter()
        .map(|(key, o)| (key, o.id, o.values.clone()))
        .collect()
}

/// Whether `object` of the document stands for what is brought with `values` under the same name.
fn stands_for(key: &str, object: &Object, values: &[Option<Value>]) -> bool {
    let at = |values: &[Option<Value>], k: usize| values.get(k).cloned().flatten();
    match key {
        FAMILY => {
            let id = types::family::ID;
            at(&object.values, id).is_some() && at(&object.values, id) == at(values, id)
        }
        MATERIAL | SYSTEM => same_name(object, values),
        _ => {
            // Late fields that are not set may be missing at the end.
            let many = object.values.len().max(values.len());
            same_name(object, values) && (1..many).all(|k| at(&object.values, k) == at(values, k))
        }
    }
}

fn same_name(object: &Object, values: &[Option<Value>]) -> bool {
    let name = |v: &[Option<Value>]| types::text(v, 0).unwrap_or_default().to_owned();
    names::same(&name(&object.values), &name(values))
}

/// Makes `things` of another document part of the open one; what each became.
///
/// # Errors
/// The errors of the transaction; `cmd.params_invalid` for kinds that do not come along.
pub fn bring(ctx: &mut Context<'_>, things: Vec<Brought>) -> Result<BTreeMap<ObjectId, ObjectId>> {
    let mut map: BTreeMap<ObjectId, ObjectId> = BTreeMap::new();
    let before = ctx.txn()?.snapshot().clone();
    for (key, id, values) in things {
        if !is_brought(&key) || values.is_empty() {
            return Err(Error::new(arc_command::error::codes::PARAMS_INVALID));
        }
        let now = ctx.txn()?.snapshot().clone();
        if spatial::type_of(&before, id).as_deref() == Some(key.as_str()) {
            map.insert(id, id);
            continue;
        }
        let mut values: Vec<Option<Value>> = values
            .iter()
            .map(|v| v.as_ref().and_then(|v| remap(v, &map)))
            .collect();
        let there = spatial::objects(&now, &key);
        if let Some(same) = there.iter().find(|o| stands_for(&key, o, &values)) {
            map.insert(id, same.id);
            continue;
        }
        // Types of different families may share a name.
        let beside = there.iter().filter(|o| {
            let family = types::family_type::FAMILY;
            key != FAMILY_TYPE || o.values.get(family) == values.get(family)
        });
        let taken: Vec<String> = beside
            .filter_map(|o| types::text(&o.values, 0).map(str::to_owned))
            .collect();
        let name = types::text(&values, 0).unwrap_or_default().to_owned();
        if taken.iter().any(|t| names::same(t, &name))
            && let Some(slot) = values.first_mut()
        {
            *slot = Some(Value::String(free_name(&taken, &name)));
        }
        let owner = spatial::project(&now)
            .map(|p| p.id)
            .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        map.insert(
            id,
            crate::structure::create(ctx, &key, Some(owner), values)?,
        );
    }
    Ok(map)
}
