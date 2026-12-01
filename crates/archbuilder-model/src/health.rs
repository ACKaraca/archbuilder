//! Model health: the warnings register with the revision each condition first appeared in
//! (AB-DATUM-031), the integrity audit of a document (AB-DATUM-033) and the performance report of
//! a model (AB-DATUM-032).
//!
//! Nothing here is stored in a document. [`Register`] keeps what one session has seen of the
//! warnings register between revisions, so a condition carries the revision in which it first
//! appeared and one that no longer holds leaves the register; [`audit`] reads the snapshot through
//! its references and its schema versions; [`performance`] reports what the tables of the document
//! retain and what the derivations of its elements cost.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use arc_base::{Error, Limits, ObjectId};
use arc_doc::payload;
use arc_doc::relationship::references;
use arc_doc::{
    FieldPath, Object, PathSegment, ReferenceField, Schema, Severity, Snapshot, TypeRegistry,
};

use crate::element_type::{self as et, TypeKind};
use crate::spatial;
use crate::types;
use crate::validate::{self, WarningKind};
use crate::{ceiling, cleanup, room};

/// The error codes of model health.
pub mod codes {
    use arc_base::{Category, ErrorCode};

    /// A reference of an object names no object of the document.
    pub const REFERENCE_DANGLING: ErrorCode = ErrorCode {
        code: "ab.health.reference_dangling",
        category: Category::Conflict,
        message_id: "ab-health-reference-dangling",
    };
    /// An object is of a type the application does not know.
    pub const TYPE_UNKNOWN: ErrorCode = ErrorCode {
        code: "ab.health.type_unknown",
        category: Category::Unsupported,
        message_id: "ab-health-type-unknown",
    };
    /// An object was written with a major schema version of its type that the application does
    /// not know.
    pub const SCHEMA_UNKNOWN: ErrorCode = ErrorCode {
        code: "ab.health.schema_unknown",
        category: Category::Unsupported,
        message_id: "ab-health-schema-unknown",
    };
    /// An object was written with a minor schema version of its type newer than the one the
    /// application knows: it reads the fields it knows and keeps the rest.
    pub const SCHEMA_AHEAD: ErrorCode = ErrorCode {
        code: "ab.health.schema_ahead",
        category: Category::Unsupported,
        message_id: "ab-health-schema-ahead",
    };
}

/// The name a finding shows for `object`: its own name, else the name field of its values.
fn display_name(object: &Object) -> String {
    object
        .header
        .name
        .clone()
        .or_else(|| types::text(&object.values, 0).map(str::to_owned))
        .unwrap_or_default()
}

// ----- warnings register ---------------------------------------------------------------------

/// One entry of the warnings register: the finding, how serious it is, the elements involved and
/// the revision in which the condition first appeared.
#[derive(Debug)]
pub struct Entry {
    /// What it is about ([`WarningKind`]).
    pub kind: WarningKind,
    /// [`Severity::Error`] for an element the model cannot build, [`Severity::Warning`] for the
    /// rest.
    pub severity: Severity,
    /// The finding, with the arguments its message names.
    pub error: Error,
    /// The elements involved, the first one the finding is about.
    pub objects: Vec<ObjectId>,
    /// The revision in which the condition first appeared; never above the revision of the
    /// snapshot it was observed on.
    pub first_seen: u64,
}

impl Entry {
    /// The identity of the condition across revisions: its code and the elements involved, in
    /// ascending order, so a renamed element or a pair reported in the other order is the same
    /// condition.
    #[must_use]
    pub fn key(&self) -> String {
        let mut objects: Vec<String> = self.objects.iter().map(ToString::to_string).collect();
        objects.sort();
        format!("{}|{}", self.error.code(), objects.join(","))
    }

    /// The identity of the condition within one observation: its code and the arguments its
    /// message names, so the same condition reported once with its elements and once without
    /// them is one entry.
    fn described(&self) -> String {
        let arguments: Vec<String> = self
            .error
            .arguments()
            .iter()
            .map(|(name, value)| format!("{name}={value:?}"))
            .collect();
        format!("{}|{}", self.error.code(), arguments.join(";"))
    }
}

/// The most conditions a register remembers after they stopped holding.
pub const MAX_REMEMBERED: usize = 1_024;

/// The warnings register of one document as one session saw it: what holds at the revision of the
/// last observation, and the revision in which each condition first appeared.
///
/// The register is derived, never stored: every observation recomputes the conditions with the
/// rules of the commands ([`validate::register`]) and matches each one against what it listed
/// before, by [`Entry::key`]. A condition that no longer holds leaves the register in that
/// observation ([`Register::cleared`]); a condition that comes back — after an undo, say — keeps
/// the revision it first appeared in, and never one above the revision it is observed on.
///
/// The register remembers the first revision of the conditions that stopped holding, up to
/// [`MAX_REMEMBERED`] of the oldest forgotten, so an undo of a fix restores the revision the
/// warning had before the fix rather than naming the revision of the undo.
#[derive(Debug, Default)]
pub struct Register {
    revision: u64,
    cleared: usize,
    entries: Vec<Entry>,
    seen: BTreeMap<String, u64>,
}

impl Register {
    /// An empty register, at revision 0.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The revision of the last observation.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The conditions that stopped holding in the last observation.
    #[must_use]
    pub fn cleared(&self) -> usize {
        self.cleared
    }

    /// The conditions that hold now, in the order the register lists them.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Whether no condition holds.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Reads `snapshot` into the register: the conditions that still hold keep their revision,
    /// the new ones take the revision of the snapshot, and the ones that no longer hold are
    /// dropped and counted ([`Register::cleared`]).
    pub fn observe(&mut self, snapshot: &Snapshot) {
        let revision = snapshot.revision();
        let mut known: BTreeMap<String, Entry> = self
            .entries
            .drain(..)
            .map(|entry| (entry.key(), entry))
            .collect();
        let mut entries: Vec<Entry> = Vec::new();
        let mut at: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for warning in validate::register(snapshot) {
            let entry = Entry {
                kind: warning.kind,
                severity: warning.severity,
                error: warning.error,
                objects: warning.objects,
                first_seen: revision,
            };
            let described = entry.described();
            // Equal messages are one condition only when the elements agree: two elements of one
            // name with the same problem are two conditions.
            let same = at.get(&described).and_then(|indices| {
                indices.iter().copied().find(|&index| {
                    entries.get(index).is_some_and(|other: &Entry| {
                        other.objects.is_empty()
                            || entry.objects.is_empty()
                            || other.objects.iter().any(|o| entry.objects.contains(o))
                    })
                })
            });
            match same {
                // The same condition, described once with its elements and once without them.
                Some(found) => {
                    let merged = &mut entries[found];
                    for object in entry.objects {
                        if !merged.objects.contains(&object) {
                            merged.objects.push(object);
                        }
                    }
                    merged.objects.sort();
                }
                None => {
                    at.entry(described).or_default().push(entries.len());
                    entries.push(entry);
                }
            }
        }
        for entry in &mut entries {
            let key = entry.key();
            // A condition seen at a later revision and observed again at this one — after an
            // undo — appeared no later than now.
            let before = known
                .remove(&key)
                .map(|before| before.first_seen)
                .or_else(|| self.seen.get(&key).copied());
            if let Some(before) = before {
                entry.first_seen = before.min(revision);
            }
            self.remember(key, entry.first_seen);
        }
        self.cleared = known.len();
        self.entries = entries;
        self.revision = revision;
    }

    /// Keeps the first revision of a condition, forgetting the oldest when the register is full.
    fn remember(&mut self, key: String, first_seen: u64) {
        if let Some(known) = self.seen.get_mut(&key) {
            *known = (*known).min(first_seen);
            return;
        }
        if self.seen.len() >= MAX_REMEMBERED
            && let Some(oldest) = self
                .seen
                .iter()
                .min_by_key(|(_, revision)| **revision)
                .map(|(key, _)| key.clone())
        {
            self.seen.remove(&oldest);
        }
        self.seen.insert(key, first_seen);
    }

    /// The conditions of one kind.
    pub fn of_kind(&self, kind: WarningKind) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(move |entry| entry.kind == kind)
    }

    /// How many conditions each kind holds, in the order of [`WarningKind::ALL`], kinds without a
    /// condition left out.
    #[must_use]
    pub fn counts(&self) -> Vec<(WarningKind, usize)> {
        WarningKind::ALL
            .iter()
            .filter_map(|kind| {
                let count = self.of_kind(*kind).count();
                (count > 0).then_some((*kind, count))
            })
            .collect()
    }
}

// ----- integrity audit -----------------------------------------------------------------------

/// What a finding of the audit is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AuditKind {
    /// A reference, or the owner of an object, names no object.
    Reference,
    /// An object was written with a type or a schema version the application does not know.
    Schema,
}

impl AuditKind {
    /// Every kind, in the order the audit lists them.
    pub const ALL: [Self; 2] = [Self::Reference, Self::Schema];

    /// The name the report and the command line use for the kind.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Reference => "reference",
            Self::Schema => "schema",
        }
    }
}

/// The change that repairs a finding: the field of an object is cleared, and the value the field
/// held — a reference to a missing object — is gone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repair {
    /// The object whose field is cleared.
    pub object: ObjectId,
    /// The field, which the schema declares optional.
    pub field: FieldPath,
}

/// One finding of the audit.
#[derive(Debug)]
pub struct Finding {
    /// What it is about.
    pub kind: AuditKind,
    /// Whether the finding is a defect of the document or a note about what it holds.
    pub severity: Severity,
    /// The finding, with the arguments its message names.
    pub error: Error,
    /// The elements involved, the first one the finding is about.
    pub objects: Vec<ObjectId>,
    /// The repair that clears the defect, when one is safe.
    pub repair: Option<Repair>,
}

/// What the audit of a document found.
#[derive(Debug)]
pub struct Audit {
    /// The objects the snapshot holds.
    pub objects: usize,
    /// The findings, by kind and then in the order of the objects.
    pub findings: Vec<Finding>,
}

impl Audit {
    /// Whether the document passed the audit.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.findings.is_empty()
    }

    /// The findings of one kind.
    pub fn of_kind(&self, kind: AuditKind) -> impl Iterator<Item = &Finding> {
        self.findings.iter().filter(move |f| f.kind == kind)
    }

    /// How many findings each kind has, in the order of [`AuditKind::ALL`], kinds without a
    /// finding left out.
    #[must_use]
    pub fn counts(&self) -> Vec<(AuditKind, usize)> {
        AuditKind::ALL
            .iter()
            .filter_map(|kind| {
                let count = self.of_kind(*kind).count();
                (count > 0).then_some((*kind, count))
            })
            .collect()
    }

    /// The repairs that clear the findings which can be repaired safely.
    #[must_use]
    pub fn repairs(&self) -> Vec<&Repair> {
        self.findings
            .iter()
            .filter_map(|f| f.repair.as_ref())
            .collect()
    }
}

/// Whether a reference at `path` may be cleared: a field of the object that the schema declares
/// optional. A reference inside a record or a list is left alone, and so is the owner.
fn clearable(schema: Option<&Schema>, path: &FieldPath) -> bool {
    let (Some(schema), [PathSegment::Field(name)]) = (schema, path.segments()) else {
        return false;
    };
    schema
        .fields
        .iter()
        .any(|field| field.name == *name && field.optional)
}

/// The audit findings of one object: its type and schema version, then its references.
fn audit_object(
    snapshot: &Snapshot,
    registry: &TypeRegistry,
    key: &str,
    object: &Object,
    out: &mut Vec<Finding>,
) {
    let name = display_name(object);
    let declared = registry.get(key);
    let schema = declared.and_then(|decl| decl.schema(object.version.major));
    let mut finding =
        |kind: AuditKind, severity: Severity, error: Error, repair: Option<Repair>| {
            out.push(Finding {
                kind,
                severity,
                error,
                objects: vec![object.id],
                repair,
            });
        };
    match declared {
        None => finding(
            AuditKind::Schema,
            Severity::Error,
            Error::new(codes::TYPE_UNKNOWN)
                .with_arg("name", name.clone())
                .with_arg("type", key.to_owned()),
            None,
        ),
        Some(_) if schema.is_none() => finding(
            AuditKind::Schema,
            Severity::Error,
            Error::new(codes::SCHEMA_UNKNOWN)
                .with_arg("name", name.clone())
                .with_arg("type", key.to_owned())
                .with_arg("version", object.version.major.to_string()),
            None,
        ),
        Some(_) => {
            if schema.is_some_and(|schema| schema.version.minor < object.version.minor) {
                // The document is sound; this application reads fewer fields than it holds.
                finding(
                    AuditKind::Schema,
                    Severity::Warning,
                    Error::new(codes::SCHEMA_AHEAD)
                        .with_arg("name", name.clone())
                        .with_arg("type", key.to_owned())
                        .with_arg("version", object.version.minor.to_string()),
                    None,
                );
            }
        }
    }
    for reference in references(registry, key, object) {
        if snapshot.resolve(reference.target).is_ok() {
            continue;
        }
        let repair = match &reference.field {
            ReferenceField::Owner => None,
            ReferenceField::Field(path) => clearable(schema, path).then(|| Repair {
                object: object.id,
                field: path.clone(),
            }),
        };
        finding(
            AuditKind::Reference,
            Severity::Error,
            Error::new(codes::REFERENCE_DANGLING)
                .with_arg("name", name.clone())
                .with_arg("field", reference.field.to_string())
                .with_arg("target", reference.target.to_string()),
            repair,
        );
    }
}

/// The integrity audit of `snapshot` (AB-DATUM-033): every reference that names no object and
/// every object whose type or schema version the application does not know. The journal of the
/// document is not part of it: a command context holds no journal handle.
///
/// The audit changes nothing. [`Audit::repairs`] lists the changes that clear the findings which
/// can be repaired safely — a reference in an optional field of an object, cleared — and the
/// caller applies them as one transaction, so the file on disk is untouched until the document is
/// saved. A document that holds a dangling reference commits nothing, so a repair is the way out
/// of one rather than an edit.
#[must_use]
pub fn audit(snapshot: &Snapshot) -> Audit {
    let registry = snapshot.registry();
    let mut findings = Vec::new();
    for (handle, object) in snapshot.iter() {
        if let Some(key) = snapshot.type_key(handle) {
            audit_object(snapshot, registry, key.as_str(), object, &mut findings);
        }
    }
    Audit {
        objects: snapshot.len(),
        findings,
    }
}

// ----- performance report --------------------------------------------------------------------

/// The most objects of one table the report encodes; a longer table is scaled from them.
pub const MAX_MEASURED_BYTES: usize = 2_048;

/// The most elements of one kind whose derivation the report measures.
pub const MAX_MEASURED_COSTS: usize = 128;

/// The time the derivation measurements may take in all.
pub const COST_BUDGET: Duration = Duration::from_millis(200);

/// How many rows the report lists under the largest types.
pub const LARGEST_TYPES: usize = 10;

/// What one table of the document holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// The type key of the table (`archbuilder.wall`).
    pub kind: String,
    /// The objects it holds.
    pub objects: usize,
    /// The encoded size of its objects in bytes, scaled from [`Table::measured`] of them.
    pub bytes: usize,
    /// How many objects the report encoded.
    pub measured: usize,
}

/// Instances and size of one element type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Largest {
    /// The type key of the instances.
    pub kind: String,
    /// The type's name; empty for instances without a type.
    pub type_name: String,
    /// The instances.
    pub instances: usize,
    /// The encoded size of the instances measured, in bytes.
    pub bytes: usize,
}

/// What deriving one kind of element costs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindCost {
    /// The type key of the kind.
    pub kind: String,
    /// The elements of the kind in the document.
    pub objects: usize,
    /// How many of them the report measured.
    pub measured: usize,
    /// The time the measured derivations took, in microseconds.
    pub micros: u64,
}

/// What a model holds and what it costs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Performance {
    /// The objects of the snapshot.
    pub objects: usize,
    /// The encoded size of the objects, in bytes.
    pub bytes: usize,
    /// Every table that holds an object, by type key.
    pub tables: Vec<Table>,
    /// The element types with the most bytes, largest first, at most [`LARGEST_TYPES`].
    pub largest: Vec<Largest>,
    /// The plan views.
    pub views: usize,
    /// The cost of each kind's derivation, slowest first.
    pub costs: Vec<KindCost>,
}

/// The cost of deriving the objects of `kind`: at most [`MAX_MEASURED_COSTS`] of them, and no
/// further once `deadline` has passed.
fn measure(
    snapshot: &Snapshot,
    kind: &str,
    deadline: Instant,
    mut derive: impl FnMut(&std::sync::Arc<Object>),
) -> KindCost {
    let objects = spatial::objects(snapshot, kind);
    let started = Instant::now();
    let mut measured = 0;
    for object in objects.iter().take(MAX_MEASURED_COSTS) {
        if Instant::now() >= deadline {
            break;
        }
        derive(object);
        measured += 1;
    }
    KindCost {
        kind: kind.to_owned(),
        objects: objects.len(),
        measured,
        micros: u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX),
    }
}

/// [`measure`] of the rooms: the rooms of a storey are computed once, then each room's solid.
fn measure_rooms(snapshot: &Snapshot, deadline: Instant) -> KindCost {
    let objects = spatial::objects(snapshot, types::ROOM).len();
    let started = Instant::now();
    let mut measured = 0;
    'storeys: for storey in spatial::objects(snapshot, types::STOREY) {
        for entry in room::of_storey(snapshot, storey.id) {
            if Instant::now() >= deadline || measured >= MAX_MEASURED_COSTS {
                break 'storeys;
            }
            let _ = room::shape(snapshot, &entry);
            measured += 1;
        }
    }
    KindCost {
        kind: types::ROOM.to_owned(),
        objects,
        measured,
        micros: u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX),
    }
}

/// The cost of the derivations the window runs again after a change, by kind.
fn costs(snapshot: &Snapshot) -> Vec<KindCost> {
    let deadline = Instant::now() + COST_BUDGET;
    let mut out = vec![
        measure(snapshot, types::WALL, deadline, |object| {
            let _ = cleanup::wall_pieces(snapshot, object);
        }),
        measure(snapshot, types::FLOOR, deadline, |object| {
            let _ = cleanup::floor_solid(snapshot, object);
        }),
        measure(snapshot, types::CEILING, deadline, |object| {
            let _ = ceiling::derived(snapshot, object);
        }),
        measure_rooms(snapshot, deadline),
    ];
    out.retain(|cost| cost.objects > 0);
    out.sort_by(|a, b| b.micros.cmp(&a.micros).then_with(|| a.kind.cmp(&b.kind)));
    out
}

/// The performance report of `snapshot` (AB-DATUM-032): the encoded size of every table, the
/// element types that take the most bytes, the plan views, and the measured cost of the
/// derivation of each kind the window draws again after a change.
///
/// Sizes are the encoded payloads of the objects — what a record of the document stores — and a
/// table longer than [`MAX_MEASURED_BYTES`] is scaled from the objects it encoded. The cost of a
/// kind is measured, so it varies between runs: it says which kinds an edit makes expensive, not
/// how fast a machine is.
#[must_use]
pub fn performance(snapshot: &Snapshot) -> Performance {
    let mut tables = Vec::new();
    let mut largest: BTreeMap<(String, String), (usize, usize)> = BTreeMap::new();
    let mut objects = 0;
    let mut bytes = 0;
    for declared in snapshot.registry().iter() {
        let kind = declared.key.as_str();
        // What the tables retain includes the members of group definitions, which no reader of
        // the building lists.
        let found = spatial::objects_raw(snapshot, kind);
        if found.is_empty() {
            continue;
        }
        objects += found.len();
        let type_kind = TypeKind::of_instance_key(kind);
        let mut encoded = 0;
        let mut measured = 0;
        for object in found.iter().take(MAX_MEASURED_BYTES) {
            let Some(schema) = declared.schema(object.version.major) else {
                continue;
            };
            let Ok(payload) = payload::encode(schema, &object.values, &Limits::DEFAULT) else {
                continue;
            };
            let size = payload.bytes.len();
            encoded += size;
            measured += 1;
            if let Some(type_kind) = type_kind {
                let name = et::type_of(snapshot, type_kind, &object.values)
                    .map(|of| et::name(&of).to_owned())
                    .unwrap_or_default();
                let row = largest.entry((kind.to_owned(), name)).or_insert((0, 0));
                row.0 += 1;
                row.1 += size;
            }
        }
        let total = encoded
            .saturating_mul(found.len())
            .checked_div(measured)
            .unwrap_or(0);
        bytes += total;
        tables.push(Table {
            kind: kind.to_owned(),
            objects: found.len(),
            bytes: total,
            measured,
        });
    }
    let mut largest: Vec<Largest> = largest
        .into_iter()
        .map(|((kind, type_name), (instances, bytes))| Largest {
            kind,
            type_name,
            instances,
            bytes,
        })
        .collect();
    largest.sort_by(|a, b| {
        b.bytes
            .cmp(&a.bytes)
            .then_with(|| a.type_name.cmp(&b.type_name))
            .then_with(|| a.kind.cmp(&b.kind))
    });
    largest.truncate(LARGEST_TYPES);
    Performance {
        objects,
        bytes,
        tables,
        largest,
        views: spatial::objects(snapshot, types::PLAN_VIEW).len(),
        costs: costs(snapshot),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use arc_base::ObjectId;
    use arc_base::id::Identifier;
    use arc_doc::{Header, SchemaVersion, TypeRegistry, Value, WorkingSet};

    use super::*;
    use crate::types::{BUILDING, GRID, PROJECT, RAILING, SITE, WALL, length};

    fn id(n: u128) -> ObjectId {
        ObjectId::from_u128(n)
    }

    fn registry() -> TypeRegistry {
        let mut registry = TypeRegistry::new();
        crate::register_types(&mut registry).unwrap();
        registry
    }

    fn named(name: &str) -> Option<Value> {
        Some(Value::String(name.to_owned()))
    }

    /// A snapshot of a project, a site and a building, with what `extra` adds.
    fn snapshot(extra: impl FnOnce(&mut Vec<(&'static str, Object)>)) -> Snapshot {
        let registry = registry();
        let base = Snapshot::empty(Arc::new(registry));
        let mut set = WorkingSet::new(&base);
        let v = SchemaVersion::new(1, 0);
        let owned = |owner: u128| Header {
            owner: Some(id(owner)),
            ..Header::default()
        };
        let mut items: Vec<(&'static str, Object)> = vec![
            (
                PROJECT,
                Object::new(
                    id(1),
                    v,
                    Header::default(),
                    vec![named("P"), None, None, None, None, None],
                ),
            ),
            (SITE, Object::new(id(2), v, owned(1), vec![named("S")])),
            (
                BUILDING,
                Object::new(id(3), v, owned(2), vec![named("B"), Some(length(0.0))]),
            ),
        ];
        extra(&mut items);
        for (key, object) in items {
            set.create(key, object).unwrap();
        }
        set.current().clone()
    }

    /// The index and name of the first optional reference field of `key`.
    fn optional_reference(key: &str) -> (usize, String) {
        let registry = registry();
        let declared = registry.get(key).unwrap();
        let at = declared
            .schema
            .fields
            .iter()
            .position(|field| {
                field.optional && matches!(field.value_type, arc_doc::ValueType::Reference(_))
            })
            .unwrap();
        (at, declared.schema.fields[at].name.clone())
    }

    fn owner(id: u128) -> Header {
        Header {
            owner: Some(super::tests::id(id)),
            ..Header::default()
        }
    }

    #[test]
    fn the_audit_finds_a_reference_to_an_object_that_is_not_there() {
        let (at, field) = optional_reference(WALL);
        let mut values = vec![None; at + 1];
        values[at] = Some(Value::Reference(id(9_999)));
        values[0] = named("W1");
        let snapshot = snapshot(|items| {
            items.push((
                WALL,
                Object::new(id(10), SchemaVersion::new(1, 0), owner(3), values),
            ));
        });
        let audit = audit(&snapshot);
        assert_eq!(audit.of_kind(AuditKind::Reference).count(), 1, "{audit:?}");
        let finding = audit.of_kind(AuditKind::Reference).next().unwrap();
        assert_eq!(finding.objects, [id(10)]);
        assert_eq!(finding.error.code(), codes::REFERENCE_DANGLING.code);
        let repair = finding.repair.as_ref().unwrap();
        assert_eq!(repair.object, id(10));
        assert_eq!(repair.field.to_string(), field);
        assert_eq!(audit.repairs().len(), 1);
        assert_eq!(audit.counts(), [(AuditKind::Reference, 1)]);
    }

    #[test]
    fn a_reference_the_schema_requires_is_reported_but_not_repaired() {
        let snapshot = snapshot(|items| {
            items.push((
                WALL,
                Object::new(
                    id(10),
                    SchemaVersion::new(1, 0),
                    owner(9_999),
                    vec![named("W1")],
                ),
            ));
        });
        let audit = audit(&snapshot);
        let finding = audit.of_kind(AuditKind::Reference).next().unwrap();
        assert!(finding.error.arguments().contains_key("field"));
        assert!(finding.repair.is_none());
        assert!(audit.repairs().is_empty());
    }

    #[test]
    fn an_object_of_an_unknown_schema_version_is_reported() {
        let snapshot = snapshot(|items| {
            items.push((
                WALL,
                Object::new(
                    id(10),
                    SchemaVersion::new(9, 0),
                    owner(3),
                    vec![named("W1")],
                ),
            ));
        });
        let audit = audit(&snapshot);
        let finding = audit.of_kind(AuditKind::Schema).next().unwrap();
        assert_eq!(finding.error.code(), codes::SCHEMA_UNKNOWN.code);
        assert_eq!(audit.counts(), [(AuditKind::Schema, 1)]);
    }

    #[test]
    fn an_object_written_by_a_newer_application_is_a_note() {
        let registry = registry();
        let declared = registry.get(WALL).unwrap();
        let version = SchemaVersion::new(
            declared.schema.version.major,
            declared.schema.version.minor + 1,
        );
        let snapshot = snapshot(|items| {
            items.push((
                WALL,
                Object::new(id(10), version, owner(3), vec![named("W1")]),
            ));
        });
        let audit = audit(&snapshot);
        let finding = audit.of_kind(AuditKind::Schema).next().unwrap();
        assert_eq!(finding.error.code(), codes::SCHEMA_AHEAD.code);
    }

    /// Two grids whose labels differ only in case are one warning of the register.
    fn grids(both: bool) -> Snapshot {
        snapshot(|items| {
            items.push((
                GRID,
                Object::new(
                    id(20),
                    SchemaVersion::new(1, 0),
                    owner(3),
                    vec![named("A"), Some(length(0.0)), Some(length(0.0))],
                ),
            ));
            if both {
                items.push((
                    GRID,
                    Object::new(
                        id(21),
                        SchemaVersion::new(1, 0),
                        owner(3),
                        vec![named("a"), Some(length(1.0)), Some(length(0.0))],
                    ),
                ));
            }
        })
    }

    #[test]
    fn the_register_lists_a_condition_once_and_clears_it_when_it_no_longer_holds() {
        let mut register = Register::new();
        register.observe(&grids(true));
        assert_eq!(register.entries().len(), 1, "{:?}", register.entries());
        let first = &register.entries()[0];
        assert_eq!(first.kind, WarningKind::Datum);
        let revision = register.revision();
        assert_eq!(first.first_seen, revision);
        assert_eq!(first.objects.len(), 2);
        assert_eq!(register.counts(), [(WarningKind::Datum, 1)]);
        assert_eq!(register.cleared(), 0);
        register.observe(&grids(false));
        assert!(register.is_empty());
        assert_eq!(register.cleared(), 1);
        register.observe(&grids(true));
        assert_eq!(register.entries().len(), 1);
        assert_eq!(register.entries()[0].first_seen, revision);
        assert_eq!(register.cleared(), 0);
    }

    /// Two railings of one name with the same problem are two conditions, not one.
    #[test]
    fn the_register_keeps_equal_problems_of_different_elements_apart() {
        let railing = |n: u128| {
            (
                RAILING,
                Object::new(id(n), SchemaVersion::new(1, 0), owner(3), vec![named("R")]),
            )
        };
        let mut register = Register::new();
        register.observe(&snapshot(|items| items.extend([railing(30), railing(31)])));
        let malformed: Vec<&Entry> = register
            .entries()
            .iter()
            .filter(|entry| entry.error.code() == crate::error::codes::RAILING_MALFORMED.code)
            .collect();
        assert_eq!(malformed.len(), 2, "{:?}", register.entries());
        assert!(malformed.iter().all(|entry| entry.objects.len() == 1));
    }

    #[test]
    fn a_clean_audit_and_an_empty_register_report_nothing() {
        let snapshot = snapshot(|_| {});
        let audit = audit(&snapshot);
        assert!(audit.is_clean(), "{:?}", audit.findings);
        assert!(audit.counts().is_empty());
        let mut register = Register::new();
        register.observe(&snapshot);
        assert!(register.is_empty());
    }

    #[test]
    fn the_performance_report_sizes_the_tables_it_holds() {
        let snapshot = snapshot(|items| {
            items.push((
                WALL,
                Object::new(
                    id(10),
                    SchemaVersion::new(1, 0),
                    owner(3),
                    vec![named("W1")],
                ),
            ));
        });
        let report = performance(&snapshot);
        assert_eq!(report.objects, snapshot.len());
        let walls = report.tables.iter().find(|t| t.kind == WALL).unwrap();
        assert_eq!(walls.objects, 1);
        // The values of this object do not satisfy its schema, so the report counts it and
        // leaves its size out rather than failing the report.
        assert_eq!(walls.measured, 0);
        assert_eq!(walls.bytes, 0);
        assert_eq!(report.views, 0);
        let cost = report.costs.iter().find(|c| c.kind == WALL).unwrap();
        assert_eq!(cost.objects, 1);
        assert_eq!(cost.measured, 1);
    }
}
