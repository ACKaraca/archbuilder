//! The way back of our own IFC files. The export adds the model's records to the file as a
//! comment, which other programs ignore, with a fingerprint of the rest of the file. An unchanged
//! file read into a model without elements is restored from the records exactly, so stairs, roofs,
//! curtain walls and everything else IFC cannot describe back come in as native elements. An edited
//! or re-saved file, or a model that already has elements, takes the ordinary mapping.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use arc_base::id::Identifier;
use arc_base::{Limits, ObjectId, Result};
use arc_command::Context;
use arc_doc::Header;
use arc_doc::schema::Value;
use arc_doc::{Snapshot, payload};
use archbuilder_model::types::{self, BUILDING, PLAN_VIEW, PROJECT, SITE, STOREY};
use archbuilder_model::{design_option, names, spatial, view::PlanView};

const OPEN: &str = "/* ARCBUILDER-RECORDS 1 ";
const CLOSE: &str = "*/\n";

/// Drawing content: not part of a model exchange.
const DRAWING: [&str; 14] = [
    PLAN_VIEW,
    types::MODEL_VIEW,
    types::SHEET,
    types::SHEET_ITEM,
    types::SHEET_VIEWPORT,
    types::SHEET_SET,
    types::TITLE_BLOCK,
    types::WORK_ITEM,
    types::NODE_GRAPH,
    types::SCHEDULE,
    types::ANNOTATION,
    types::LINK,
    types::UNDERLAY,
    "archbuilder.issue",
];

struct Record {
    key: String,
    owner: Option<ObjectId>,
    values: Vec<Option<Value>>,
}

fn fingerprint(parts: [&[u8]; 2]) -> u64 {
    parts
        .into_iter()
        .flatten()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| {
            (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
        })
}

fn references(value: &Value, out: &mut Vec<ObjectId>) {
    match value {
        Value::Reference(id) => out.push(*id),
        Value::List(items) => items.iter().for_each(|v| references(v, out)),
        Value::Map(entries) => entries.values().for_each(|v| references(v, out)),
        Value::Record(fields) => fields.iter().flatten().for_each(|v| references(v, out)),
        _ => {}
    }
}

fn needs(owner: Option<ObjectId>, values: &[Option<Value>]) -> Vec<ObjectId> {
    let mut out: Vec<ObjectId> = owner.into_iter().collect();
    values
        .iter()
        .flatten()
        .for_each(|v| references(v, &mut out));
    out
}

fn remap(value: &mut Value, map: &BTreeMap<ObjectId, ObjectId>) {
    match value {
        Value::Reference(id) => *id = map.get(id).copied().unwrap_or(*id),
        Value::List(items) => items.iter_mut().for_each(|v| remap(v, map)),
        Value::Map(entries) => entries.values_mut().for_each(|v| remap(v, map)),
        Value::Record(fields) => fields.iter_mut().flatten().for_each(|v| remap(v, map)),
        _ => {}
    }
}

/// The record lines of the model: everything but drawing content and hidden design options, and
/// whatever those lines refer to.
fn lines(snapshot: &Snapshot, limits: &Limits) -> Result<String> {
    let hidden = design_option::hidden_elements(snapshot);
    let mut wanted: Vec<ObjectId> = snapshot
        .registry()
        .iter()
        .map(|decl| decl.key.as_str())
        .filter(|key| key.starts_with("archbuilder.") && !DRAWING.contains(key))
        .flat_map(|key| spatial::objects_raw(snapshot, key))
        .map(|o| o.id)
        .filter(|id| !hidden.contains(id))
        .collect();
    let mut done = BTreeSet::new();
    let mut out = String::new();
    while let Some(id) = wanted.pop() {
        if !done.insert(id) {
            continue;
        }
        let (Some(object), Some(key)) =
            (spatial::get(snapshot, id), spatial::type_of(snapshot, id))
        else {
            continue;
        };
        let Some(decl) = snapshot.registry().get(&key) else {
            continue;
        };
        let payload = payload::encode(&decl.schema, &object.values, limits)?;
        let owner = object
            .header
            .owner
            .map_or_else(|| "-".to_owned(), |o| format!("{:032x}", o.as_u128()));
        let _ = write!(
            out,
            "{key} {} {:032x} {owner} ",
            decl.schema.version.minor,
            id.as_u128()
        );
        for byte in &payload.bytes {
            let _ = write!(out, "{byte:02x}");
        }
        out.push('\n');
        wanted.extend(needs(object.header.owner, &object.values));
    }
    Ok(out)
}

/// `bytes` with the records of `snapshot` added before the end of the data section.
pub(crate) fn append(mut bytes: Vec<u8>, snapshot: &Snapshot, limits: &Limits) -> Result<Vec<u8>> {
    // shortcut: a model holding data of an imported file (kept properties, grid identities) gets
    // no records, since they do not carry that data; add the rows to the records when such models
    // need the exact way back.
    if snapshot.foreign_rows().next().is_some() {
        return Ok(bytes);
    }
    let Some(at) = bytes.windows(7).rposition(|w| w == b"ENDSEC;") else {
        return Ok(bytes);
    };
    let block = format!(
        "{OPEN}{:016x}\n{}{CLOSE}",
        fingerprint([&bytes, &[]]),
        lines(snapshot, limits)?
    );
    bytes.splice(at..at, block.into_bytes());
    Ok(bytes)
}

fn id_of(text: &str) -> Option<ObjectId> {
    u128::from_str_radix(text, 16).ok().map(ObjectId::from_u128)
}

/// The records of a file the export wrote and nobody changed; `None` for any other file.
fn records(
    bytes: &[u8],
    snapshot: &Snapshot,
    limits: &Limits,
) -> Option<BTreeMap<ObjectId, Record>> {
    let start = bytes
        .windows(OPEN.len())
        .rposition(|w| w == OPEN.as_bytes())?;
    let tail = bytes.get(start..)?;
    let end = start
        + tail
            .windows(CLOSE.len())
            .position(|w| w == CLOSE.as_bytes())?
        + CLOSE.len();
    let block = std::str::from_utf8(bytes.get(start + OPEN.len()..end - CLOSE.len())?).ok()?;
    let mut lines = block.lines();
    let stated = u64::from_str_radix(lines.next()?, 16).ok()?;
    if stated != fingerprint([bytes.get(..start)?, bytes.get(end..)?]) {
        return None;
    }
    let mut out = BTreeMap::new();
    for line in lines {
        let mut part = line.split(' ');
        let (key, minor) = (part.next()?, part.next()?.parse().ok()?);
        let id = id_of(part.next()?)?;
        let owner = match part.next()? {
            "-" => None,
            text => Some(id_of(text)?),
        };
        let hex = part.next()?.as_bytes();
        let data = hex
            .chunks(2)
            .map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok())
            .collect::<Option<Vec<u8>>>()?;
        let decl = snapshot.registry().get(key)?;
        let values = payload::decode(
            &decl.schema,
            minor,
            payload::Encoding::Postcard,
            &data,
            limits,
        )
        .ok()?
        .values;
        let record = Record {
            key: key.to_owned(),
            owner,
            values,
        };
        out.insert(id, record);
    }
    // Nothing may point outside what the file brings.
    let whole = out.values().all(|r| {
        needs(r.owner, &r.values)
            .iter()
            .all(|id| out.contains_key(id))
    });
    (whole && !out.is_empty()).then_some(out)
}

/// What [`restore`] made.
#[derive(Default)]
pub(crate) struct Restored {
    pub elements: u64,
    pub foreign: u64,
    pub reused: u64,
    pub buildings: usize,
    pub storeys: usize,
    pub types: usize,
}

/// Restores the model of an unchanged own file into a document without elements; `None` when the
/// file or the document does not allow it. A record the document already has is reused (the
/// project, the site, the building of an empty template, equal types and storeys); one that only
/// shares its name is numbered.
pub(crate) fn restore(ctx: &mut Context<'_>, bytes: &[u8]) -> Result<Option<Restored>> {
    let limits = *ctx.limits();
    let snapshot = ctx.snapshot().clone();
    if types::ELEMENTS
        .iter()
        .any(|key| !spatial::objects_raw(&snapshot, key).is_empty())
    {
        return Ok(None);
    }
    let Some(mut records) = records(bytes, &snapshot, &limits) else {
        return Ok(None);
    };
    let mut map: BTreeMap<ObjectId, ObjectId> = BTreeMap::new();
    for &id in records.keys() {
        if snapshot.resolve(id).is_ok() {
            map.insert(id, ctx.new_id());
        }
    }
    let mut made = Restored::default();
    let mut placed = BTreeSet::new();
    while !records.is_empty() {
        // One whose owner and references are in place; a cycle takes any.
        let next = records
            .iter()
            .find(|(id, r)| {
                needs(r.owner, &r.values)
                    .iter()
                    .all(|n| placed.contains(n) || n == *id)
            })
            .or_else(|| records.iter().next())
            .map(|(id, _)| *id);
        let Some(old) = next else { break };
        let Some(mut record) = records.remove(&old) else {
            break;
        };
        placed.insert(old);
        record
            .values
            .iter_mut()
            .flatten()
            .for_each(|v| remap(v, &map));
        let key = record.key.as_str();
        let owner = record.owner.map(|o| map.get(&o).copied().unwrap_or(o));
        let name = types::text(&record.values, 0).map(str::to_owned);
        let siblings: Vec<_> = spatial::objects_raw(&snapshot, key)
            .into_iter()
            .filter(|o| o.header.owner == owner)
            .collect();
        let only_one = matches!(key, PROJECT | SITE | BUILDING);
        // Each record of the document takes one of the file's at most: a second building of the
        // file does not fall onto the one building of a template.
        if let Some(there) = siblings
            .iter()
            .filter(|o| !map.values().any(|taken| *taken == o.id))
            .find(|o| only_one || o.values == record.values)
        {
            map.insert(old, there.id);
            made.reused += 1;
            continue;
        }
        if let Some(name) = &name {
            let taken = |wanted: &str| {
                siblings
                    .iter()
                    .any(|o| types::text(&o.values, 0).is_some_and(|n| names::same(n, wanted)))
            };
            if taken(name)
                && let Some(free) = (2..).map(|n| format!("{name} ({n})")).find(|n| !taken(n))
                && let Some(slot) = record.values.first_mut()
            {
                *slot = Some(Value::String(free));
            }
        }
        let id = map.get(&old).copied().unwrap_or(old);
        let header = Header {
            owner,
            ..Header::default()
        };
        ctx.txn()?.create(key, id, header, record.values)?;
        if types::is_element(key) {
            made.elements += 1;
            made.foreign += u64::from(key == types::FOREIGN_ELEMENT);
        } else if key == BUILDING {
            made.buildings += 1;
        } else if key == STOREY {
            made.storeys += 1;
            let name = name.unwrap_or_default();
            let view = Header {
                owner: Some(id),
                ..Header::default()
            };
            let view_id = ctx.new_id();
            let mut values = PlanView::new(&name).values();
            // Fields appended to the view since `PlanView` start at nothing.
            if let Some(decl) = snapshot.registry().get(PLAN_VIEW) {
                values.resize(decl.schema.fields.len(), None);
            }
            ctx.txn()?.create(PLAN_VIEW, view_id, view, values)?;
        } else if key.ends_with("_type") {
            made.types += 1;
        }
    }
    Ok(Some(made))
}
