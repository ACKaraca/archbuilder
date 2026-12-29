//! `archbuilder.group.*`: model groups (AB-PHASE-010 to AB-PHASE-013).
//!
//! `create` makes a group definition from a selection closed under its dependencies: a wall takes
//! its doors, windows and wall openings, a hosted element takes its wall and the wall's openings.
//! The selection stays as it is. `place` puts an instance on a storey, mapping each level of the
//! definition to a storey of the same building (by elevation, unless `levels` names them). Each
//! instance regenerates its members under [`archbuilder_model::group::member_id`]; one call is one
//! transaction and one undo step. `edit` takes what an instance's generated elements now are and
//! writes it into the definition, then regenerates every instance. An element edited directly is
//! not overwritten silently: its fingerprint no longer matches the instance's checks, so a
//! regeneration that would overwrite it is refused. `separate` turns an instance into ordinary
//! elements with new identifiers and returns the pairs. The move, copy, rotate and mirror commands
//! take an instance as one thing ([`move_instances`], [`copy_instances`]).

use std::collections::{BTreeMap, BTreeSet};

use arc_base::id::Identifier;
use arc_base::{Error, ObjectId, Result};
use arc_command::prompt::{
    Accept, PointDims, Prompt, PromptInput, PromptMachine, PromptState, Step,
};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::{FieldPath, Header, Snapshot, Value};
use archbuilder_model::group::{self, Definition, Instance, Member};
use archbuilder_model::spatial;
use archbuilder_model::structural::Column;
use archbuilder_model::types::{self, GROUP, GROUP_INSTANCE, WALL, component, room};
use archbuilder_model::wall::Wall;
use archbuilder_model::{defaults, names};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::structure::{create, ensure_valid, expect, language};

/// A message identifier, written as `message_id: "..."` so the catalog check finds the catalog
/// entry it names.
struct MessageId {
    message_id: &'static str,
}

/// The identifier of the create-group command.
pub const GROUP_CREATE: &str = "archbuilder.group.create";
/// The identifier of the place-group command.
pub const GROUP_PLACE: &str = "archbuilder.group.place";
/// The identifier of the edit-group command: the instance's changes go to the definition.
pub const GROUP_EDIT: &str = "archbuilder.group.edit";
/// The identifier of the command that excludes elements of an instance, or includes them again.
pub const GROUP_EXCLUDE: &str = "archbuilder.group.exclude";
/// The identifier of the command that sets or clears an exception of an instance element.
pub const GROUP_SET_EXCEPTION: &str = "archbuilder.group.set_exception";
/// The identifier of the command that separates an instance into ordinary elements.
pub const GROUP_SEPARATE: &str = "archbuilder.group.separate";
/// Selects the whole instance that the selected element belongs to.
pub const GROUP_SELECT: &str = "archbuilder.group.select";
/// The identifier of the command that deletes an unused group definition.
pub const GROUP_DELETE: &str = "archbuilder.group.delete";

/// Parameters of `archbuilder.group.create`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateGroup {
    /// The name; else the first free `Group <n>`.
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub name: Option<String>,
    /// The elements; else the selection.
    #[serde(default)]
    pub ids: Option<Vec<IdParam>>,
    /// The reference point in plan, in meters; else the first wall's start.
    #[serde(default)]
    pub origin: Option<[f64; 2]>,
}

/// What `archbuilder.group.create` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct GroupCreated {
    /// The definition.
    pub group: IdParam,
    /// The number of members it holds, hosted ones included.
    pub members: usize,
}

/// Parameters of `archbuilder.group.place`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlaceGroup {
    /// The definition: its identifier, or its name.
    #[schemars(length(max = 256))]
    pub group: String,
    /// The storey of the definition's first level; else the selection's, else the lowest.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The storey of each level of the definition, in order. Else each level goes to the storey
    /// of the same building at the same distance above the first level.
    #[serde(default)]
    pub levels: Option<Vec<IdParam>>,
    /// The plan point of the definition's reference point, in meters.
    pub origin: [f64; 2],
    /// The rotation about the vertical axis, in radians.
    #[serde(default)]
    pub rotation: Option<f64>,
    /// Whether the definition is mirrored across its own vertical plane.
    #[serde(default)]
    pub mirror: bool,
    /// The mark; else the first free `Group <n>`.
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub name: Option<String>,
}

/// What `archbuilder.group.place` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct GroupPlaced {
    /// The instance.
    pub instance: IdParam,
    /// The number of elements it generated.
    pub members: usize,
}

/// Parameters of `archbuilder.group.edit` and `archbuilder.group.separate`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InstanceParam {
    /// The instance; else the selected one.
    #[serde(default)]
    pub instance: Option<IdParam>,
}

/// Parameters of `archbuilder.group.exclude`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Exclude {
    /// The instance; else the selected one.
    #[serde(default)]
    pub instance: Option<IdParam>,
    /// Generated elements of the instance.
    pub elements: Vec<IdParam>,
    /// Whether to include them again instead of leaving them out.
    #[serde(default)]
    pub include: bool,
}

/// Parameters of `archbuilder.group.set_exception`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetException {
    /// The instance; else the selected one.
    #[serde(default)]
    pub instance: Option<IdParam>,
    /// The generated element.
    pub element: IdParam,
    /// `name`, `number` (rooms only) or `offset`.
    pub kind: String,
    /// The text of a `name` or `number` exception.
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub text: Option<String>,
    /// The offset of an `offset` exception, in plan meters.
    #[serde(default)]
    pub offset: Option<[f64; 2]>,
    /// Clears the exception of that kind instead of setting it.
    #[serde(default)]
    pub clear: bool,
}

/// Parameters of `archbuilder.group.delete`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteGroup {
    /// The definition.
    pub group: IdParam,
}

/// What `archbuilder.group.separate` returns: each generated element and its ordinary copy.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Separated {
    /// The generated element and the new identifier of its copy, as `[generated, ordinary]`.
    pub pairs: Vec<[IdParam; 2]>,
}

fn instance_in(ctx: &Context<'_>, given: Option<IdParam>) -> Result<ObjectId> {
    if let Some(IdParam(id)) = given {
        return Ok(id);
    }
    let snapshot = ctx.snapshot();
    let is_instance =
        |id: &ObjectId| spatial::type_of(snapshot, *id).as_deref() == Some(GROUP_INSTANCE);
    if let Some(id) = ctx.selection().iter().copied().find(is_instance) {
        return Ok(id);
    }
    // An element that an instance made stands for the instance.
    group::instances(snapshot)
        .iter()
        .find(|i| {
            let mut children = i.checks.keys().map(|m| group::member_id(i.id, *m));
            children.any(|c| ctx.selection().contains(&c))
        })
        .map(|i| i.id)
        .ok_or_else(|| Error::new(codes::NOTHING_SELECTED))
}

/// Selects every element of the instance the selection has an element of; the move, copy, rotate
/// and mirror commands then take it as one thing.
fn select_group(ctx: &mut Context<'_>, p: InstanceParam) -> Result<()> {
    let instance = instance_in(ctx, p.instance)?;
    let (inst, _) = load(ctx.snapshot(), instance)?;
    let objects = inst
        .checks
        .keys()
        .map(|m| IdParam(group::member_id(instance, *m)))
        .collect();
    crate::structure::select_objects(
        ctx,
        crate::structure::SelectObjects {
            objects,
            mode: crate::structure::SelectMode::default(),
            gesture: None,
        },
    )
}

/// The prompts of `archbuilder.group.place`: which group, by name, and where. The only group there
/// is needs no question.
#[derive(Debug)]
pub struct PlacePrompts;

impl PromptMachine for PlacePrompts {
    fn next(&self, state: &PromptState<'_>) -> Result<Step> {
        let mut names: Vec<String> = group::definitions(state.snapshot)
            .into_iter()
            .map(|d| d.name)
            .collect();
        names.sort_by_key(|n| names::fold(n));
        let first = names
            .first()
            .ok_or_else(|| Error::new(archbuilder_model::error::codes::GROUP_DEFINITION_MISSING))?;
        let mut group = (names.len() == 1).then(|| first.clone());
        let mut origin = None;
        for answer in state.answers {
            match &answer.input {
                PromptInput::Text(name) => group = Some(name.clone()),
                PromptInput::Point(p) => origin = Some([p.x, p.y]),
                _ => {}
            }
        }
        let Some(group) = group else {
            return Ok(Step::Ask(
                Prompt::new(
                    "group",
                    MessageId {
                        message_id: "ab-prompt-group",
                    }
                    .message_id,
                    Accept::Text {
                        min_chars: 1,
                        max_chars: Some(256),
                    },
                )
                .with_default(PromptInput::Text(first.clone()))
                .with_arg("names", names.join(", ")),
            ));
        };
        let Some(origin) = origin else {
            return Ok(Step::Ask(
                Prompt::new(
                    "origin",
                    MessageId {
                        message_id: "ab-prompt-group-origin",
                    }
                    .message_id,
                    Accept::Point {
                        dims: PointDims::Two,
                    },
                )
                .with_arg("name", group),
            ));
        };
        let mut params = serde_json::Map::new();
        params.insert("group".into(), group.into());
        params.insert("origin".into(), serde_json::json!(origin));
        if let Some(storey) = state.preset.get("storey") {
            params.insert("storey".into(), storey.clone());
        }
        Ok(Step::Done(params))
    }

    fn check(&self, state: &PromptState<'_>, _: &Prompt, input: &PromptInput) -> Result<()> {
        match input {
            PromptInput::Text(name) => definition_named(state.snapshot, name).map(|_| ()),
            _ => Ok(()),
        }
    }
}

fn load(snapshot: &Snapshot, instance: ObjectId) -> Result<(Instance, Definition)> {
    let object = expect(snapshot, instance, GROUP_INSTANCE)?;
    let inst = Instance::of(&object).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let def = group::definition(snapshot, inst.definition)
        .ok_or_else(|| Error::new(archbuilder_model::error::codes::GROUP_DEFINITION_MISSING))?;
    Ok((inst, def))
}

fn set(values: &mut [Option<Value>], at: usize, value: Value) {
    if let Some(slot) = values.get_mut(at) {
        *slot = Some(value);
    }
}

fn meters_of(values: &[Option<Value>], at: usize) -> f64 {
    types::meters(values, at).unwrap_or(0.0)
}

/// The position fields of a member of `kind`: the x and y indices, when it has a point.
fn point_fields(kind: &str) -> Option<(usize, usize)> {
    match kind {
        types::COMPONENT => Some((component::X, component::Y)),
        types::ROOM => Some((room::X, room::Y)),
        _ => None,
    }
}

/// The insertion of a generated element: its name, `mark name`, or the exception's text, and its
/// number and offset exceptions.
fn apply_exceptions(values: &mut [Option<Value>], member: &Member, inst: &Instance) {
    let base = types::text(&member.object.values, 0).unwrap_or_default();
    let name = match inst.text_of(member.id, "name") {
        Some(text) => text.to_owned(),
        None if inst.name.is_empty() || base.is_empty() => base.to_owned(),
        None => format!("{} {base}", inst.name),
    };
    // An element without a name (a component's mark is optional) stays without one.
    if !name.trim().is_empty() {
        set(values, 0, Value::String(name));
    }
    if member.kind == types::ROOM
        && let Some(number) = inst.text_of(member.id, "number")
    {
        set(values, room::NUMBER, Value::String(number.to_owned()));
    }
    if let (Some((xi, yi)), Some(offset)) =
        (point_fields(member.kind), inst.offsets.get(&member.id))
    {
        set(values, xi, types::length(meters_of(values, xi) + offset[0]));
        set(values, yi, types::length(meters_of(values, yi) + offset[1]));
        shift_label(values, member.kind, *offset);
    }
}

/// Moves the place of the label of a room record by `by`, when the label was put somewhere: a
/// room that an instance offsets takes its label along.
fn shift_label(values: &mut [Option<Value>], kind: &str, by: [f64; 2]) {
    if kind != types::ROOM {
        return;
    }
    let label = types::meters(values, room::LABEL_X).zip(types::meters(values, room::LABEL_Y));
    if let Some((x, y)) = label {
        set(values, room::LABEL_X, types::length(x + by[0]));
        set(values, room::LABEL_Y, types::length(y + by[1]));
    }
}

/// Writes the fields of `new` that differ from `old`, by field name.
fn write_changed(
    ctx: &mut Context<'_>,
    id: ObjectId,
    key: &str,
    old: &[Option<Value>],
    new: &[Option<Value>],
) -> Result<()> {
    let names: Vec<String> = ctx
        .snapshot()
        .registry()
        .get(key)
        .map(|d| d.schema.fields.iter().map(|f| f.name.clone()).collect())
        .unwrap_or_default();
    for (at, (o, n)) in old.iter().zip(new).enumerate() {
        if o != n
            && let Some(name) = names.get(at)
        {
            ctx.txn()?
                .modify(id, FieldPath::new(name.as_str()), n.clone())?;
        }
    }
    Ok(())
}

/// Deletes the elements `ids` that exist; a hosted element (of a greater depth) goes before its
/// host.
fn delete_hosted_first(ctx: &mut Context<'_>, mut ids: Vec<(ObjectId, u8)>) -> Result<()> {
    ids.sort_by_key(|(_, depth)| std::cmp::Reverse(*depth));
    for (id, _) in ids {
        if spatial::get(ctx.txn()?.snapshot(), id).is_some() {
            ctx.txn()?.delete(id)?;
        }
    }
    Ok(())
}

/// The members of `members` that `instance` does not generate: those excluded, and those hosted
/// by one that is left out.
fn left_out(members: &[Member], instance: &Instance) -> BTreeSet<ObjectId> {
    let mut ordered: Vec<&Member> = members.iter().collect();
    ordered.sort_by_key(|m| group::depth(m.kind));
    let mut out = BTreeSet::new();
    for m in ordered {
        let host = m
            .object
            .header
            .owner
            .filter(|_| group::is_insert_kind(m.kind));
        if instance.excluded(m.id)
            || references(&m.object.values)
                .chain(host)
                .any(|r| instance.excluded(r) || out.contains(&r))
        {
            out.insert(m.id);
        }
    }
    out
}

/// The generated elements of `instance`, as `(identifier, depth)`.
fn generated(snapshot: &Snapshot, instance: ObjectId, def: ObjectId) -> Vec<(ObjectId, u8)> {
    group::members(snapshot, def)
        .iter()
        .map(|m| (group::member_id(instance, m.id), group::depth(m.kind)))
        .collect()
}

/// Regenerates the members of `instance` from its definition: the generated elements are removed
/// and created again under their identifiers. `accept` names the members whose elements were
/// changed on purpose (by an edit); any other element changed since it was generated refuses it.
fn regenerate(
    ctx: &mut Context<'_>,
    instance: ObjectId,
    accept: &BTreeSet<ObjectId>,
) -> Result<usize> {
    let snap = ctx.txn()?.snapshot().clone();
    let (inst, def) = load(&snap, instance)?;
    if inst.level_map.len() != def.levels.len() {
        return Err(Error::new(
            archbuilder_model::error::codes::GROUP_LEVELS_UNMAPPED,
        ));
    }
    let members = group::members(&snap, def.id);
    let out = left_out(&members, &inst);
    for m in &members {
        let child = group::member_id(instance, m.id);
        // A generated element that was deleted directly is a direct edit too (ADR 0010); a
        // hosted one is left out with its excluded host.
        let left_out = out.contains(&m.id);
        if let Some(check) = inst.checks.get(&m.id)
            && !left_out
            && !accept.contains(&m.id)
            && spatial::get(&snap, child)
                .is_none_or(|object| &group::fingerprint(&object.values) != check)
        {
            return Err(Error::new(codes::GROUP_EDITED).with_arg("name", inst.name.clone()));
        }
    }
    delete_hosted_first(ctx, generated(&snap, instance, def.id))?;
    let chain = group::placing(inst.origin, inst.rotation, inst.mirror);
    let mut created: BTreeSet<ObjectId> = BTreeSet::new();
    let mut checks: BTreeMap<String, Value> = BTreeMap::new();
    let mut ordered: Vec<&Member> = members.iter().collect();
    ordered.sort_by_key(|m| group::depth(m.kind));
    let children: BTreeMap<ObjectId, ObjectId> = members
        .iter()
        .map(|m| (m.id, group::member_id(instance, m.id)))
        .collect();
    for m in ordered {
        if out.contains(&m.id) {
            continue;
        }
        let child = group::member_id(instance, m.id);
        let (owner, wall_length) = if group::is_insert_kind(m.kind) {
            let Some(host) = m.object.header.owner else {
                continue;
            };
            let host_child = group::member_id(instance, host);
            if !created.contains(&host_child) {
                continue;
            }
            let length = members
                .iter()
                .find(|h| h.id == host)
                .and_then(|h| Wall::from_values(&h.object.values))
                .map_or(0.0, |w| w.length());
            (host_child, length)
        } else {
            let level = m.level.ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
            let storey = inst.level_map.get(level).copied().ok_or_else(|| {
                Error::new(archbuilder_model::error::codes::GROUP_LEVELS_UNMAPPED)
            })?;
            (storey, 0.0)
        };
        let mut values =
            group::placed_values(m.kind, &m.object.values, &chain, inst.mirror, wall_length)
                .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        group::relink(&mut values, &children);
        if m.kind == types::WALL && Wall::top_level(&values).is_some() {
            let above = spatial::get(&snap, owner)
                .and_then(|s| spatial::level_above(&snap, &s))
                .map(|level| Value::Reference(level.id));
            set_opt(&mut values, types::wall::TOP_LEVEL, above);
        }
        apply_exceptions(&mut values, m, &inst);
        ctx.txn()?.create(
            m.kind,
            child,
            Header {
                owner: Some(owner),
                ..Header::default()
            },
            values,
        )?;
        let stored = ctx.txn()?.get(child)?.values.clone();
        checks.insert(
            m.id.as_u128().to_string(),
            Value::String(group::fingerprint(&stored)),
        );
        created.insert(child);
    }
    generate_bonds(ctx, &snap, instance, def.id, &children, &created)?;
    ctx.txn()?
        .modify(instance, FieldPath::new("checks"), Some(Value::Map(checks)))?;
    Ok(created.len())
}

/// A record an instance generates: its type, its identifier and its values.
type Generated = (&'static str, ObjectId, Vec<Option<Value>>);

/// The joins, cuts and face regions the definition `def` gives `instance`: each record between
/// two members whose elements `exists` says are there, and each region on a member, generates
/// one for those elements, under an identifier of its own.
fn records_of(
    snap: &Snapshot,
    instance: ObjectId,
    def: ObjectId,
    children: &BTreeMap<ObjectId, ObjectId>,
    exists: &dyn Fn(ObjectId) -> bool,
) -> Vec<Generated> {
    use archbuilder_model::bodies::{Cut, Join};
    let child = |id: ObjectId| children.get(&id).copied().filter(|c| exists(*c));
    let owned = |key: &str| {
        spatial::objects_raw(snap, key)
            .into_iter()
            .filter(|o| o.header.owner == Some(def))
    };
    let mut records: Vec<Generated> = Vec::new();
    for join in owned(types::BODY_JOIN).filter_map(|o| Join::of(&o)) {
        if let (Some(a), Some(b)) = (child(join.first), child(join.second)) {
            let values = Join::values(a, b, join.state, join.through);
            records.push((
                types::BODY_JOIN,
                group::member_id(instance, join.id),
                values,
            ));
        }
    }
    for cut in owned(types::BODY_CUT).filter_map(|o| Cut::of(&o)) {
        if let (Some(a), Some(b)) = (child(cut.target), child(cut.cutter)) {
            let id = group::member_id(instance, cut.id);
            records.push((types::BODY_CUT, id, Cut::values(a, b)));
        }
    }
    // The regions of the faces of the members, on the elements they generate. A mirrored
    // instance stores its walls end for end, and their regions with them.
    let mirrored = spatial::get(snap, instance)
        .and_then(|o| group::Instance::of(&o))
        .is_some_and(|i| i.mirror);
    for object in owned(types::FACE_REGION) {
        use archbuilder_model::face_region::Region;
        let Some(region) = Region::of(&object) else {
            continue;
        };
        let Some(host) = child(region.host) else {
            continue;
        };
        let length = spatial::get(snap, region.host)
            .and_then(|o| Wall::from_values(&o.values))
            .map(|w| w.length());
        let outline: Vec<[f64; 2]> = match length.filter(|_| mirrored) {
            Some(length) => region
                .outline
                .iter()
                .rev()
                .map(|p| [length - p[0], p[1]])
                .collect(),
            None => region.outline.clone(),
        };
        let values = Region::values(host, region.face, &outline, &region.material, region.order);
        records.push((
            types::FACE_REGION,
            group::member_id(instance, region.id),
            values,
        ));
    }
    records
}

/// The joins and cuts between members hold between the elements they generate: the records
/// between the elements of `instance` are those of the definition `def`, no more and no other.
/// What was there (of the generation before) goes first.
fn generate_bonds(
    ctx: &mut Context<'_>,
    snap: &Snapshot,
    instance: ObjectId,
    def: ObjectId,
    children: &BTreeMap<ObjectId, ObjectId>,
    created: &BTreeSet<ObjectId>,
) -> Result<()> {
    let records = records_of(snap, instance, def, children, &|id| created.contains(&id));
    let now = ctx.txn()?.snapshot().clone();
    let own: BTreeSet<ObjectId> = children.values().copied().collect();
    for old in between(&now, &own) {
        ctx.txn()?.delete(old)?;
    }
    for (key, id, values) in records {
        ctx.txn()?.create(key, id, Header::default(), values)?;
    }
    Ok(())
}

/// Refuses to regenerate `instance` when a join or a cut between its elements is not what its
/// definition gave it: one made, changed or removed by hand would vanish without a word, as a
/// changed value of an element would. The instance it was made in is edited instead, which
/// takes it for the group.
fn refuse_other_bonds(snap: &Snapshot, instance: ObjectId) -> Result<()> {
    let (inst, def) = load(snap, instance)?;
    let children: BTreeMap<ObjectId, ObjectId> = group::members(snap, def.id)
        .iter()
        .map(|m| (m.id, group::member_id(instance, m.id)))
        .collect();
    let exists = |id: ObjectId| spatial::get(snap, id).is_some();
    let given = records_of(snap, instance, def.id, &children, &exists);
    let own: BTreeSet<ObjectId> = children.values().copied().collect();
    let there = between(snap, &own);
    let same = there.len() == given.len()
        && given.iter().all(|(_, id, values)| {
            there.contains(id) && spatial::get(snap, *id).is_some_and(|o| &o.values == values)
        });
    if same {
        Ok(())
    } else {
        Err(Error::new(codes::GROUP_EDITED).with_arg("name", inst.name))
    }
}

/// The join and cut records of `snapshot` whose bodies are both among `elements`, and the
/// regions on the faces of those elements, whoever owns them.
fn between(snapshot: &Snapshot, elements: &BTreeSet<ObjectId>) -> Vec<ObjectId> {
    use archbuilder_model::bodies::{Cut, Join};
    let has = |a: ObjectId, b: ObjectId| elements.contains(&a) && elements.contains(&b);
    let joins = spatial::objects_raw(snapshot, types::BODY_JOIN)
        .into_iter()
        .filter(|o| Join::of(o).is_some_and(|j| has(j.first, j.second)))
        .map(|o| o.id);
    let cuts = spatial::objects_raw(snapshot, types::BODY_CUT)
        .into_iter()
        .filter(|o| Cut::of(o).is_some_and(|c| has(c.target, c.cutter)))
        .map(|o| o.id);
    let regions = spatial::objects_raw(snapshot, types::FACE_REGION)
        .into_iter()
        .filter(|o| {
            archbuilder_model::face_region::Region::of(o)
                .is_some_and(|r| elements.contains(&r.host))
        })
        .map(|o| o.id);
    joins.chain(cuts).chain(regions).collect()
}

/// Copies the joins and cuts between the elements `map` knows a counterpart of to those
/// counterparts, as `snapshot` has them; `owner` owns the copies (a group definition for its
/// members, nothing for elements of the building).
fn copy_bonds(
    ctx: &mut Context<'_>,
    snapshot: &Snapshot,
    map: &BTreeMap<ObjectId, ObjectId>,
    owner: Option<ObjectId>,
) -> Result<()> {
    use archbuilder_model::bodies::{self, Cut, Join};
    for join in bodies::joins(snapshot) {
        if let (Some(a), Some(b)) = (map.get(&join.first), map.get(&join.second)) {
            let values = Join::values(*a, *b, join.state, join.through);
            create(ctx, types::BODY_JOIN, owner, values)?;
        }
    }
    for cut in bodies::cuts(snapshot) {
        if let (Some(a), Some(b)) = (map.get(&cut.target), map.get(&cut.cutter)) {
            create(ctx, types::BODY_CUT, owner, Cut::values(*a, *b))?;
        }
    }
    Ok(())
}

/// The fingerprints of the objects `ids` before a project-wide rewrite, for [`accept_derived`]:
/// the elements a group generates follow such a rewrite and are no direct edits.
pub(crate) fn fingerprints(
    snapshot: &Snapshot,
    ids: impl IntoIterator<Item = ObjectId>,
) -> BTreeMap<ObjectId, String> {
    ids.into_iter()
        .filter_map(|id| spatial::get(snapshot, id).map(|o| (id, group::fingerprint(&o.values))))
        .collect()
}

/// Marks the definitions that own the records `ids` as written on purpose: it raises each
/// definition's revision, which the commit validator reads as the sign that the change of a
/// member comes from the group commands or a sanctioned propagation, not from a command that
/// reached the member by its identifier. Records that are no members are ignored.
pub(crate) fn allow_members(
    ctx: &mut Context<'_>,
    ids: impl IntoIterator<Item = ObjectId>,
) -> Result<()> {
    let snap = ctx.txn()?.snapshot().clone();
    let defs: BTreeSet<ObjectId> = ids
        .into_iter()
        .filter_map(|id| group::owner_definition(&snap, id))
        .collect();
    for def in defs {
        let next = match spatial::get(&snap, def)
            .and_then(|d| d.values.get(types::group::REVISION).cloned())
        {
            Some(Some(Value::I64(n))) => n.wrapping_add(1),
            _ => 1,
        };
        ctx.txn()?
            .modify(def, FieldPath::new("revision"), Some(Value::I64(next)))?;
    }
    Ok(())
}

/// Takes the generated elements in `changed` (identifier and fingerprint before the change) as
/// written by their group: a change that reached the definition member as well (a type's values)
/// is no direct edit. An element whose fingerprint did not match before stays a direct edit.
pub(crate) fn accept_derived(
    ctx: &mut Context<'_>,
    changed: &BTreeMap<ObjectId, String>,
) -> Result<()> {
    if changed.is_empty() {
        return Ok(());
    }
    allow_members(ctx, changed.keys().copied())?;
    let snap = ctx.txn()?.snapshot().clone();
    for inst in group::instances(&snap) {
        let mut checks: BTreeMap<String, Value> = inst
            .checks
            .iter()
            .map(|(m, f)| (m.as_u128().to_string(), Value::String(f.clone())))
            .collect();
        let mut any = false;
        for (member, check) in &inst.checks {
            let child = group::member_id(inst.id, *member);
            if let (Some(before), Some(now)) = (changed.get(&child), spatial::get(&snap, child))
                && before == check
            {
                checks.insert(
                    member.as_u128().to_string(),
                    Value::String(group::fingerprint(&now.values)),
                );
                any = true;
            }
        }
        if any {
            ctx.txn()?
                .modify(inst.id, FieldPath::new("checks"), Some(Value::Map(checks)))?;
        }
    }
    Ok(())
}

/// Writes the changes of the generated elements of `instance` into its definition, and removes
/// the members whose elements were deleted. Returns the members taken as they are now.
fn capture(ctx: &mut Context<'_>, instance: ObjectId) -> Result<BTreeSet<ObjectId>> {
    let snap = ctx.txn()?.snapshot().clone();
    let (inst, def) = load(&snap, instance)?;
    let unchain = group::unplacing(inst.origin, inst.rotation, inst.mirror);
    let members = group::members(&snap, def.id);
    allow_members(ctx, members.iter().map(|m| m.id))?;
    let mut accepted = BTreeSet::new();
    let out = left_out(&members, &inst);
    let originals: BTreeMap<ObjectId, ObjectId> = members
        .iter()
        .map(|m| (group::member_id(instance, m.id), m.id))
        .collect();
    let mut gone: Vec<(ObjectId, u8)> = Vec::new();
    for m in members.iter().filter(|m| !out.contains(&m.id)) {
        if spatial::get(&snap, group::member_id(instance, m.id)).is_none() {
            gone.push((m.id, group::depth(m.kind)));
        }
    }
    delete_hosted_first(ctx, gone)?;
    let mut levels = BTreeMap::new();
    for (id, level) in &def.member_levels {
        levels.insert(
            id.as_u128().to_string(),
            Value::I64(i64::try_from(*level).unwrap_or(0)),
        );
    }
    let mut level_changed = false;
    for m in &members {
        if out.contains(&m.id) {
            continue;
        }
        let child = group::member_id(instance, m.id);
        let Some(object) = spatial::get(&snap, child) else {
            levels.remove(&m.id.as_u128().to_string());
            continue;
        };
        accepted.insert(m.id);
        let mut source = object.values.clone();
        slab_as_seen(&snap, m.kind, &mut source);
        if m.kind == types::WALL {
            wall_as_seen(&snap, &object, &mut source, object.header.owner);
        }
        let mut wall_length = 0.0;
        if group::is_insert_kind(m.kind) {
            // The owner of a generated door is the generated wall already.
            let host_child = object.header.owner;
            if let Some(host) = host_child.and_then(|h| spatial::get(&snap, h))
                && let Some(w) = Wall::from_values(&host.values)
            {
                wall_length = w.length();
            }
        } else if let Some(storey) = object.header.owner
            && let Some(level) = inst.level_map.iter().position(|s| *s == storey)
        {
            if m.level != Some(level) {
                level_changed = true;
            }
            levels.insert(
                m.id.as_u128().to_string(),
                Value::I64(i64::try_from(level).unwrap_or(0)),
            );
        }
        if let Some((xi, yi)) = point_fields(m.kind)
            && let Some(offset) = inst.offsets.get(&m.id)
        {
            let (x, y) = (
                meters_of(&source, xi) - offset[0],
                meters_of(&source, yi) - offset[1],
            );
            set(&mut source, xi, types::length(x));
            set(&mut source, yi, types::length(y));
            shift_label(&mut source, m.kind, [-offset[0], -offset[1]]);
        }
        let mut local = group::placed_values(m.kind, &source, &unchain, inst.mirror, wall_length)
            .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        group::relink(&mut local, &originals);
        // The names and numbers of the definition stay: exceptions belong to the instance.
        set_opt(&mut local, 0, m.object.values.first().cloned().flatten());
        if m.kind == types::ROOM {
            set_opt(
                &mut local,
                room::NUMBER,
                m.object.values.get(room::NUMBER).cloned().flatten(),
            );
        }
        write_changed(ctx, m.id, m.kind, &m.object.values, &local)?;
    }
    if level_changed || levels.len() != def.member_levels.len() {
        ctx.txn()?.modify(
            def.id,
            FieldPath::new("member_levels"),
            Some(Value::Map(levels)),
        )?;
    }
    take_bonds(ctx, &snap, def.id, &out, &originals, inst.mirror)?;
    Ok(accepted)
}

/// Makes the joins, cuts and face regions of the definition `def` those of the elements of the
/// edited instance (`mirrored` says that it is a mirrored one): the ones the definition had go, and each one between two elements is taken for
/// their members (`originals` gives the member of each element). A record that names a member
/// the instance leaves out (`out`) is kept: the instance has no element of it and so nothing
/// to say about it.
fn take_bonds(
    ctx: &mut Context<'_>,
    snap: &Snapshot,
    def: ObjectId,
    out: &BTreeSet<ObjectId>,
    originals: &BTreeMap<ObjectId, ObjectId>,
    mirrored: bool,
) -> Result<()> {
    let left_out = |id: ObjectId| out.contains(&id);
    // The regions on the faces of the elements likewise; a mirrored instance stores its walls
    // end for end, so its regions are turned back for the members.
    for old in spatial::objects_raw(snap, types::FACE_REGION) {
        let kept =
            archbuilder_model::face_region::Region::of(&old).is_some_and(|r| left_out(r.host));
        if old.header.owner == Some(def) && !kept {
            ctx.txn()?.delete(old.id)?;
        }
    }
    let member = |id: ObjectId| originals.get(&id).copied();
    crate::face::copy_regions(ctx, snap, &member, mirrored, Some(def))?;
    for old in spatial::objects_raw(snap, types::BODY_JOIN) {
        let kept = archbuilder_model::bodies::Join::of(&old)
            .is_some_and(|j| left_out(j.first) || left_out(j.second));
        if old.header.owner == Some(def) && !kept {
            ctx.txn()?.delete(old.id)?;
        }
    }
    for old in spatial::objects_raw(snap, types::BODY_CUT) {
        let kept = archbuilder_model::bodies::Cut::of(&old)
            .is_some_and(|c| left_out(c.target) || left_out(c.cutter));
        if old.header.owner == Some(def) && !kept {
            ctx.txn()?.delete(old.id)?;
        }
    }
    copy_bonds(ctx, snap, originals, Some(def))
}

fn set_opt(values: &mut [Option<Value>], at: usize, value: Option<Value>) {
    if let Some(slot) = values.get_mut(at) {
        *slot = value;
    }
}

/// The instances of the definition `group`.
fn instances_of(snapshot: &Snapshot, group: ObjectId) -> Vec<ObjectId> {
    group::instances_of(snapshot, group)
        .iter()
        .map(|i| i.id)
        .collect()
}

/// The members of a definition that are referenced by an element of an instance: the element
/// identifiers of the instance map back to members.
fn member_of(snapshot: &Snapshot, instance: &Instance, element: ObjectId) -> Option<ObjectId> {
    group::members(snapshot, instance.definition)
        .iter()
        .find(|m| group::member_id(instance.id, m.id) == element)
        .map(|m| m.id)
}

/// The closure of a selection under dependencies: the walls, the doors, windows and wall openings,
/// the components and the rooms, all of them members of the new definition.
struct Closure {
    walls: BTreeSet<ObjectId>,
    inserts: BTreeSet<ObjectId>,
    components: BTreeSet<ObjectId>,
    rooms: BTreeSet<ObjectId>,
    runs: BTreeSet<ObjectId>,
    structure: BTreeSet<ObjectId>,
    /// Floors, ceilings, stairs, ramps, railings and separation lines.
    others: BTreeSet<ObjectId>,
}

/// The kinds of [`Closure::others`].
const OTHERS: [&str; 6] = [
    types::FLOOR,
    types::CEILING,
    types::STAIR,
    types::RAMP,
    types::RAILING,
    types::SEPARATION,
];

fn closure(snapshot: &Snapshot, ids: &[ObjectId]) -> Result<Closure> {
    let mut c = Closure {
        walls: BTreeSet::new(),
        inserts: BTreeSet::new(),
        components: BTreeSet::new(),
        rooms: BTreeSet::new(),
        runs: BTreeSet::new(),
        structure: BTreeSet::new(),
        others: BTreeSet::new(),
    };
    let take_wall = |c: &mut Closure, wall: ObjectId| -> Result<()> {
        if c.walls.insert(wall) {
            for kind in [types::DOOR, types::WINDOW, types::WALL_OPENING] {
                for item in spatial::children(snapshot, kind, wall) {
                    c.inserts.insert(item.id);
                }
            }
            if !spatial::children(snapshot, types::FAMILY_INSERT, wall).is_empty() {
                return Err(Error::new(codes::GROUP_KIND_UNSUPPORTED)
                    .with_arg("kind", types::FAMILY_INSERT));
            }
        }
        Ok(())
    };
    for id in ids {
        let kind = spatial::type_of(snapshot, *id).unwrap_or_default();
        match kind.as_str() {
            WALL => take_wall(&mut c, *id)?,
            types::DOOR | types::WINDOW | types::WALL_OPENING => {
                let host = spatial::get(snapshot, *id)
                    .and_then(|o| o.header.owner)
                    .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
                take_wall(&mut c, host)?;
            }
            types::COMPONENT => {
                c.components.insert(*id);
            }
            types::ROOM => {
                c.rooms.insert(*id);
            }
            types::RUN => {
                c.runs.insert(*id);
            }
            other if OTHERS.contains(&other) => {
                c.others.insert(*id);
            }
            other if archbuilder_model::structural::KINDS.contains(&other) => {
                take_structure(snapshot, &mut c, *id)?;
            }
            other => {
                return Err(Error::new(codes::GROUP_KIND_UNSUPPORTED).with_arg("kind", other));
            }
        }
    }
    take_railings(snapshot, &mut c);
    // Bars and strips hosted by a wall travel with it; a taken host of another host is followed.
    let walls: Vec<ObjectId> = c.walls.iter().copied().collect();
    for object in spatial::objects(snapshot, types::REBAR) {
        if references(&object.values).any(|r| walls.contains(&r)) {
            take_structure(snapshot, &mut c, object.id)?;
        }
    }
    for id in c.structure.clone() {
        for object in spatial::objects(snapshot, types::FOUNDATION) {
            if object.id == id {
                for host in references(&object.values) {
                    if spatial::type_of(snapshot, host).as_deref() == Some(WALL) {
                        take_wall(&mut c, host)?;
                    }
                }
            }
        }
    }
    if c.walls.is_empty()
        && c.components.is_empty()
        && c.rooms.is_empty()
        && c.runs.is_empty()
        && c.structure.is_empty()
        && c.others.is_empty()
    {
        return Err(Error::new(codes::NOTHING_SELECTED));
    }
    Ok(c)
}

/// A stair, a ramp or a floor takes the railings on it; a railing takes what it stands on.
fn take_railings(snapshot: &Snapshot, c: &mut Closure) {
    let railings: Vec<(ObjectId, ObjectId)> = spatial::objects(snapshot, types::RAILING)
        .iter()
        .filter_map(|o| match o.values.get(types::railing::HOST) {
            Some(Some(Value::Reference(host))) => Some((o.id, *host)),
            _ => None,
        })
        .collect();
    for (railing, host) in &railings {
        if c.others.contains(railing) {
            c.others.insert(*host);
        }
    }
    for (railing, host) in railings {
        if c.others.contains(&host) {
            c.others.insert(railing);
        }
    }
}

fn references(values: &[Option<Value>]) -> impl Iterator<Item = ObjectId> {
    values.iter().filter_map(|v| match v {
        Some(Value::Reference(id)) => Some(*id),
        _ => None,
    })
}

/// Takes the structural element `id` with the members it stands on and the bars and connections
/// it carries.
fn take_structure(snapshot: &Snapshot, c: &mut Closure, id: ObjectId) -> Result<()> {
    let mut wanted = vec![id];
    while let Some(id) = wanted.pop() {
        if !c.structure.insert(id) {
            continue;
        }
        let kind = spatial::type_of(snapshot, id).unwrap_or_default();
        let object = spatial::get(snapshot, id).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        for host in references(&object.values) {
            match spatial::type_of(snapshot, host).as_deref() {
                Some(types::COLUMN | types::BEAM | types::FOUNDATION) => wanted.push(host),
                // Floors are no members, so bars in one cannot be.
                Some(types::FLOOR) if kind == types::REBAR => {
                    return Err(
                        Error::new(codes::GROUP_KIND_UNSUPPORTED).with_arg("kind", types::FLOOR)
                    );
                }
                _ => {}
            }
        }
        for key in crate::structural::HOSTED {
            wanted.extend(
                spatial::objects(snapshot, key)
                    .iter()
                    .filter(|o| references(&o.values).any(|r| r == id))
                    .map(|o| o.id),
            );
        }
    }
    Ok(())
}

/// The values of the member a column, or another structural element, becomes: a column keeps the
/// height it has, since a definition has no levels of its own to reach.
fn standalone(snapshot: &Snapshot, id: ObjectId, key: &str) -> Result<Vec<Option<Value>>> {
    let object = expect(snapshot, id, key)?;
    let mut values = object.values.clone();
    if key == types::COLUMN
        && let Some(mut column) = Column::from_values(&values)
        && let Some(level) = archbuilder_model::structural::level_of(snapshot, &object)
        && let Some((base, top)) = column.span(snapshot, level)
    {
        (column.top_level, column.top_host) = (None, None);
        (column.top_offset, column.height) = (0.0, top - base);
        let name = types::text(&object.values, 0).unwrap_or_default();
        for (slot, value) in values.iter_mut().zip(column.values(name)) {
            *slot = value;
        }
    }
    slab_as_seen(snapshot, key, &mut values);
    // A railing continues only to a railing of the same storey, which may be no member.
    if key == types::RAILING {
        set_opt(&mut values, types::railing::CONTINUES_TO, None);
    }
    Ok(values)
}

/// The top of the wall `values` that stands on `storey`: the level above stays, and means the
/// level above wherever the group stands; another level becomes the height the wall has now.
fn wall_as_seen(
    snapshot: &Snapshot,
    object: &arc_doc::Object,
    values: &mut [Option<Value>],
    storey: Option<ObjectId>,
) {
    let Some(top) = Wall::top_level(values) else {
        return;
    };
    if let Some(wall) = Wall::of(snapshot, object) {
        set(values, types::wall::HEIGHT, types::length(wall.height));
    }
    let above = storey
        .and_then(|s| spatial::get(snapshot, s))
        .and_then(|s| spatial::level_above(snapshot, &s));
    if above.is_none_or(|level| level.id != top) {
        set_opt(values, types::wall::TOP_LEVEL, None);
    }
}

/// The corners of a floor or a ceiling that follow walls, stored where they are now.
fn slab_as_seen(snapshot: &Snapshot, key: &str, values: &mut [Option<Value>]) {
    use archbuilder_model::ceiling::Ceiling;
    use archbuilder_model::floor::Floor;
    let (shape, at) = match key {
        types::FLOOR => (Floor::from_values(values), types::floor::VERTICES),
        types::CEILING => (
            Ceiling::from_values(values).map(|c| c.shape),
            types::ceiling::VERTICES,
        ),
        _ => return,
    };
    if let Some(shape) = shape {
        let boundary = shape.boundary_in(snapshot);
        let still = archbuilder_model::transform::Xform::Translate([0.0, 0.0]);
        let (vertices, _) =
            crate::modify::floor_vertices(&shape, boundary.as_ref(), &still, &|_| None);
        set(values, at, Floor::vertex_values(&vertices));
    }
}

/// The level index as a stored value; a level that is none is stored as the first.
fn level_value(level: Option<usize>) -> Value {
    Value::I64(level.and_then(|l| i64::try_from(l).ok()).unwrap_or(0))
}

/// The storeys of a closure, the lowest first, and the elevation of each above the first. Refused
/// when the elements are in more than one building or the levels exceed the limit.
fn levels_of(snapshot: &Snapshot, c: &Closure) -> Result<(Vec<ObjectId>, Vec<f64>)> {
    let mut storeys: Vec<ObjectId> = Vec::new();
    let mut owners: BTreeSet<Option<ObjectId>> = BTreeSet::new();
    let members = c.walls.iter().chain(&c.components).chain(&c.rooms);
    for id in members.chain(&c.runs).chain(&c.structure).chain(&c.others) {
        let storey = spatial::get(snapshot, *id).and_then(|o| o.header.owner);
        owners.insert(
            storey
                .and_then(|s| spatial::get(snapshot, s))
                .and_then(|s| s.header.owner),
        );
        if let Some(s) = storey
            && !storeys.contains(&s)
        {
            storeys.push(s);
        }
    }
    if owners.len() > 1 {
        return Err(Error::new(
            archbuilder_model::error::codes::GROUP_LEVELS_UNMAPPED,
        ));
    }
    let elevation = |s: &ObjectId| {
        spatial::get(snapshot, *s).map_or(0.0, |o| spatial::storey_elevation(snapshot, &o))
    };
    storeys.sort_by(|a, b| elevation(a).total_cmp(&elevation(b)).then(a.cmp(b)));
    let base = storeys.first().map_or(0.0, elevation);
    let levels: Vec<f64> = storeys.iter().map(|s| elevation(s) - base).collect();
    if levels.len() > group::MAX_LEVELS {
        return Err(Error::new(
            archbuilder_model::error::codes::GROUP_LEVELS_UNMAPPED,
        ));
    }
    Ok((storeys, levels))
}

/// The reference point of a new definition: the given one, else the first wall's start.
fn origin_of(snapshot: &Snapshot, c: &Closure, given: Option<[f64; 2]>) -> [f64; 2] {
    if let Some(o) = given {
        return o;
    }
    c.walls
        .iter()
        .next()
        .and_then(|w| spatial::get(snapshot, *w))
        .and_then(|w| Wall::from_values(&w.values))
        .map(|w| w.start)
        .or_else(|| {
            c.structure.iter().find_map(|id| {
                let object = spatial::get(snapshot, *id)?;
                let body = archbuilder_model::structural::body(snapshot, &object)?;
                Some([body.frame.0.x, body.frame.0.y])
            })
        })
        .or_else(|| {
            let object = c.others.iter().find_map(|id| spatial::get(snapshot, *id))?;
            let values = &object.values;
            archbuilder_model::floor::Floor::from_values(values)
                .and_then(|f| f.vertices.first().map(|v| v.point))
                .or_else(|| archbuilder_model::stair::Stair::from_values(values).map(|s| s.start))
        })
        .unwrap_or([0.0, 0.0])
}

/// Copies the members of a closure into the definition `group_id`, with their plan points taken
/// from `origin`; returns the number of members. A copied wall whose name another wall of the
/// definition has is renumbered, so the names of a definition are unique.
fn copy_members(
    ctx: &mut Context<'_>,
    snapshot: &Snapshot,
    c: &Closure,
    group_id: ObjectId,
    storeys: &[ObjectId],
    origin: [f64; 2],
) -> Result<(usize, BTreeMap<String, Value>)> {
    let tongue = language(ctx);
    let unplace = group::unplacing(origin, 0.0, false);
    let level_of =
        |storey: Option<ObjectId>| storey.and_then(|s| storeys.iter().position(|x| *x == s));
    let mut levels_map: BTreeMap<String, Value> = BTreeMap::new();
    let mut used_wall_names: Vec<String> = Vec::new();
    let mut made: BTreeMap<ObjectId, ObjectId> = BTreeMap::new();
    let mut count = 0;
    for id in &c.walls {
        let object = expect(snapshot, *id, WALL)?;
        let wall =
            Wall::from_values(&object.values).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let mut own = object.values.clone();
        wall_as_seen(snapshot, &object, &mut own, object.header.owner);
        let mut values = group::placed_values(WALL, &own, &unplace, false, wall.length())
            .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let base = types::text(&object.values, 0)
            .unwrap_or_default()
            .to_owned();
        if used_wall_names.contains(&names::fold(&base)) {
            let fresh = (1..)
                .map(|n| defaults::wall(&tongue, n))
                .find(|n| !used_wall_names.contains(&names::fold(n)))
                .unwrap_or_default();
            set(&mut values, 0, Value::String(fresh));
        }
        used_wall_names.push(names::fold(types::text(&values, 0).unwrap_or_default()));
        let new = create(ctx, WALL, Some(group_id), values)?;
        made.insert(*id, new);
        levels_map.insert(
            new.as_u128().to_string(),
            level_value(level_of(object.header.owner)),
        );
        count += 1;
        for kind in [types::DOOR, types::WINDOW, types::WALL_OPENING] {
            for item in spatial::children(snapshot, kind, *id) {
                if !c.inserts.contains(&item.id) {
                    continue;
                }
                let values =
                    group::placed_values(kind, &item.values, &unplace, false, wall.length())
                        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
                create(ctx, kind, Some(new), values)?;
                count += 1;
            }
        }
    }
    for (ids, key) in [
        (&c.components, types::COMPONENT),
        (&c.rooms, types::ROOM),
        (&c.runs, types::RUN),
    ] {
        for id in ids {
            let object = expect(snapshot, *id, key)?;
            let values = group::placed_values(key, &object.values, &unplace, false, 0.0)
                .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
            let new = create(ctx, key, Some(group_id), values)?;
            levels_map.insert(
                new.as_u128().to_string(),
                level_value(level_of(object.header.owner)),
            );
            count += 1;
        }
    }
    let mut structure: Vec<(ObjectId, String)> = c
        .structure
        .iter()
        .chain(&c.others)
        .filter_map(|id| Some((*id, spatial::type_of(snapshot, *id)?)))
        .collect();
    structure.sort_by_key(|(_, key)| group::depth(key));
    // Elements of two storeys may share a name; in the group each has its own.
    let mut taken: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (id, key) in structure {
        let own = standalone(snapshot, id, &key)?;
        let mut values = group::placed_values(&key, &own, &unplace, false, 0.0)
            .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        group::relink(&mut values, &made);
        if let Some(name) = types::text(&values, 0).map(str::to_owned) {
            let used = taken.entry(key.clone()).or_default();
            let name = if used.contains(&names::fold(&name)) {
                crate::transfer::free_name(used, &name)
            } else {
                name
            };
            used.push(names::fold(&name));
            set(&mut values, 0, Value::String(name));
        }
        let new = create(ctx, &key, Some(group_id), values)?;
        made.insert(id, new);
        let storey = spatial::get(snapshot, id).and_then(|o| o.header.owner);
        levels_map.insert(new.as_u128().to_string(), level_value(level_of(storey)));
        count += 1;
    }
    // The joins and cuts between the elements hold between their members: the definition owns
    // a record of each, which is no element of the building.
    copy_bonds(ctx, snapshot, &made, Some(group_id))?;
    let member = |id: ObjectId| made.get(&id).copied();
    crate::face::copy_regions(ctx, snapshot, &member, false, Some(group_id))?;
    Ok((count, levels_map))
}

fn create_group(ctx: &mut Context<'_>, p: CreateGroup) -> Result<GroupCreated> {
    let snap = ctx.snapshot().clone();
    let ids: Vec<ObjectId> = match p.ids {
        Some(ids) => ids.into_iter().map(|i| i.0).collect(),
        None => ctx.selection().to_vec(),
    };
    let c = closure(&snap, &ids)?;
    let (storeys, levels) = levels_of(&snap, &c)?;
    let origin = origin_of(&snap, &c, p.origin);
    let project = spatial::project(&snap).ok_or_else(|| Error::new(codes::NO_BUILDING))?;
    let tongue = language(ctx);
    let name = match p
        .name
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
    {
        Some(name) => name,
        None => {
            let taken: Vec<String> = group::definitions(&snap)
                .into_iter()
                .map(|d| names::fold(&d.name))
                .collect();
            (1..)
                .map(|n| defaults::group(&tongue, n))
                .find(|n| !taken.contains(&names::fold(n)))
                .unwrap_or_default()
        }
    };
    let level_values: Vec<Value> = levels.iter().map(|l| types::length(*l)).collect();
    let group_id = create(
        ctx,
        GROUP,
        Some(project.id),
        vec![
            Some(Value::String(name)),
            Some(types::length(origin[0])),
            Some(types::length(origin[1])),
            Some(Value::List(level_values)),
            Some(Value::Map(BTreeMap::new())),
        ],
    )?;
    let (count, levels_map) = copy_members(ctx, &snap, &c, group_id, &storeys, origin)?;
    ctx.txn()?.modify(
        group_id,
        FieldPath::new("member_levels"),
        Some(Value::Map(levels_map)),
    )?;
    ensure_valid(ctx)?;
    Ok(GroupCreated {
        group: IdParam(group_id),
        members: count,
    })
}

/// The definition named by `text`: an identifier, else the definition of that name.
fn definition_named(snapshot: &Snapshot, text: &str) -> Result<Definition> {
    let text = text.trim();
    if let Ok(id) = text.parse::<ObjectId>() {
        return group::definition(snapshot, id)
            .ok_or_else(|| Error::new(archbuilder_model::error::codes::GROUP_DEFINITION_MISSING));
    }
    group::definitions(snapshot)
        .into_iter()
        .find(|d| names::same(&d.name, text))
        .ok_or_else(|| Error::new(archbuilder_model::error::codes::GROUP_DEFINITION_MISSING))
}

/// Moves the instances `ids` by `xf`, each as one thing: its place, turn and mirror change and its
/// elements are made again there.
///
/// # Errors
/// `GROUP_EDITED` when an element was changed directly.
pub(crate) fn move_instances(
    ctx: &mut Context<'_>,
    ids: &[ObjectId],
    xf: &archbuilder_model::transform::Xform,
) -> Result<()> {
    for id in ids {
        let (inst, _) = load(ctx.txn()?.snapshot(), *id)?;
        refuse_other_bonds(ctx.txn()?.snapshot(), *id)?;
        let (at, angle, mirror) = group::moved_placing(inst.origin, inst.rotation, inst.mirror, xf);
        for (field, value) in [
            ("origin_x", types::length(at[0])),
            ("origin_y", types::length(at[1])),
            ("rotation", types::angle(angle)),
            ("mirror", Value::Bool(mirror)),
        ] {
            ctx.txn()?.modify(*id, FieldPath::new(field), Some(value))?;
        }
        regenerate(ctx, *id, &BTreeSet::new())?;
    }
    Ok(())
}

/// Places the instances `ids` again where `xf` puts them, on the storey `target` when named. What
/// an instance leaves out and the offsets of its elements are kept; its texts are its own.
/// Returns the elements made.
///
/// # Errors
/// `GROUP_LEVELS_UNMAPPED` when the building has no storeys for the levels of the group.
pub(crate) fn copy_instances(
    ctx: &mut Context<'_>,
    ids: &[ObjectId],
    xf: &archbuilder_model::transform::Xform,
    target: Option<ObjectId>,
) -> Result<Vec<ObjectId>> {
    let mut out = Vec::new();
    for id in ids {
        let source = expect(ctx.txn()?.snapshot(), *id, GROUP_INSTANCE)?;
        let (inst, def) = load(ctx.txn()?.snapshot(), *id)?;
        let (at, angle, mirror) = group::moved_placing(inst.origin, inst.rotation, inst.mirror, xf);
        let placed = place_group(
            ctx,
            PlaceGroup {
                group: def.id.to_string(),
                storey: target.or(inst.storey).map(IdParam),
                levels: target
                    .is_none()
                    .then(|| inst.level_map.iter().copied().map(IdParam).collect()),
                origin: at,
                rotation: Some(angle),
                mirror,
                name: None,
            },
        )?;
        let new = placed.instance.0;
        for (field, slot) in [
            ("exclusions", types::group_instance::EXCLUSIONS),
            (
                "offset_exceptions",
                types::group_instance::OFFSET_EXCEPTIONS,
            ),
        ] {
            let value = source.values.get(slot).cloned().flatten();
            ctx.txn()?.modify(new, FieldPath::new(field), value)?;
        }
        regenerate(ctx, new, &BTreeSet::new())?;
        let (inst, _) = load(ctx.txn()?.snapshot(), new)?;
        out.extend(inst.checks.keys().map(|m| group::member_id(new, *m)));
    }
    Ok(out)
}

fn place_group(ctx: &mut Context<'_>, p: PlaceGroup) -> Result<GroupPlaced> {
    let snap = ctx.txn()?.snapshot().clone();
    let def = definition_named(&snap, &p.group)?;
    let first = match p.storey {
        Some(IdParam(id)) => expect(&snap, id, types::STOREY)?,
        None => crate::wall::storey_for(ctx, None)?,
    };
    let building = first.header.owner;
    let level_map: Vec<ObjectId> = match p.levels {
        Some(list) => list.into_iter().map(|i| i.0).collect(),
        None => {
            let storeys = building
                .map(|b| spatial::storeys(&snap, b))
                .unwrap_or_default();
            let base = spatial::storey_elevation(&snap, &first);
            let mut found = Vec::new();
            for offset in &def.levels {
                let target = base + offset;
                let hit = storeys
                    .iter()
                    .find(|s| (s.elevation() - target).abs() < 1.0e-6)
                    .map(|s| s.storey.id);
                found.push(hit.ok_or_else(|| {
                    Error::new(archbuilder_model::error::codes::GROUP_LEVELS_UNMAPPED)
                })?);
            }
            found
        }
    };
    if level_map.len() != def.levels.len() {
        return Err(Error::new(
            archbuilder_model::error::codes::GROUP_LEVELS_UNMAPPED,
        ));
    }
    let storey = *level_map
        .first()
        .ok_or_else(|| Error::new(archbuilder_model::error::codes::GROUP_LEVELS_UNMAPPED))?;
    let tongue = language(ctx);
    let taken: Vec<String> = group::instances(&snap)
        .into_iter()
        .map(|i| names::fold(&i.name))
        .collect();
    let mark = match p
        .name
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
    {
        Some(name) => name,
        None => (1..)
            .map(|n| defaults::group(&tongue, n))
            .find(|n| !taken.contains(&names::fold(n)))
            .unwrap_or_default(),
    };
    let mut refs = Vec::new();
    for s in &level_map {
        refs.push(Value::Reference(*s));
    }
    let instance = create(
        ctx,
        GROUP_INSTANCE,
        Some(storey),
        vec![
            Some(Value::String(mark)),
            Some(Value::Reference(def.id)),
            Some(types::length(p.origin[0])),
            Some(types::length(p.origin[1])),
            Some(Value::Quantity(arc_base::Quantity::new(
                p.rotation.unwrap_or(0.0),
                arc_base::Dimension::ANGLE,
            ))),
            Some(Value::Bool(p.mirror)),
            Some(Value::List(refs)),
        ],
    )?;
    let members = regenerate(ctx, instance, &BTreeSet::new())?;
    ensure_valid(ctx)?;
    Ok(GroupPlaced {
        instance: IdParam(instance),
        members,
    })
}

/// Refuses the edit of an instance one of whose walls was split: the piece that was split off
/// is an ordinary wall and no element of the instance, so the group would take the shorter wall
/// alone and every other instance would lose the rest of it. Elements made in an instance are
/// not taken into its group.
// shortcut: found by its place and its build-up (a wall that is no element of the instance, as
// thick as the member, with both ends on the line the member had here, in the stretch the
// member no longer covers); upgrade when an edit can add members to a group.
fn refuse_split_off(snap: &Snapshot, instance: ObjectId) -> Result<()> {
    const ON: f64 = 1.0e-4;
    let (inst, def) = load(snap, instance)?;
    let members = group::members(snap, def.id);
    let generated: BTreeSet<ObjectId> = members
        .iter()
        .map(|m| group::member_id(instance, m.id))
        .collect();
    let chain = group::placing(inst.origin, inst.rotation, inst.mirror);
    for m in members.iter().filter(|m| m.kind == types::WALL) {
        let child = group::member_id(instance, m.id);
        let (Some(object), Some(was)) = (
            spatial::get(snap, child),
            Wall::from_values(&m.object.values),
        ) else {
            continue;
        };
        let (Some(now), Some(storey)) = (Wall::from_values(&object.values), object.header.owner)
        else {
            continue;
        };
        if was.is_arc() || now.is_arc() {
            continue;
        }
        // The line the member had in this instance, from its start, and where a point lies
        // along it; `None` for a point off the line.
        let by = inst.offsets.get(&m.id).copied().unwrap_or([0.0, 0.0]);
        let placed = |p: [f64; 2]| {
            let q = group::through(&chain, p);
            [q[0] + by[0], q[1] + by[1]]
        };
        let (from, to) = (placed(was.start), placed(was.end));
        let length = (to[0] - from[0]).hypot(to[1] - from[1]);
        if length <= ON {
            continue;
        }
        let u = [(to[0] - from[0]) / length, (to[1] - from[1]) / length];
        let along = |p: [f64; 2]| {
            let d = [p[0] - from[0], p[1] - from[1]];
            ((d[0] * u[1] - d[1] * u[0]).abs() <= ON).then(|| d[0] * u[0] + d[1] * u[1])
        };
        // The stretch the wall still covers; a wall that left its line lost nothing here.
        let (Some(a), Some(b)) = (along(now.start), along(now.end)) else {
            continue;
        };
        let (kept_from, kept_to) = (a.min(b), a.max(b));
        let lost =
            |t: f64| (t >= -ON && t <= kept_from + ON) || (t >= kept_to - ON && t <= length + ON);
        let piece = spatial::walls(snap, storey).into_iter().find(|other| {
            !generated.contains(&other.id)
                && Wall::from_values(&other.values).is_some_and(|w| {
                    !w.is_arc()
                        && (w.thickness - was.thickness).abs() <= 1.0e-9
                        && along(w.start).zip(along(w.end)).is_some_and(|(s, e)| {
                            lost(s) && lost(e) && (s <= kept_from + ON) == (e <= kept_from + ON)
                        })
                })
        });
        if let Some(piece) = piece {
            return Err(Error::new(codes::GROUP_PIECE)
                .with_arg("name", inst.name)
                .with_arg(
                    "wall",
                    types::text(&piece.values, 0).unwrap_or_default().to_owned(),
                ));
        }
    }
    Ok(())
}

fn edit_group(ctx: &mut Context<'_>, p: InstanceParam) -> Result<()> {
    let instance = instance_in(ctx, p.instance)?;
    let snap = ctx.snapshot().clone();
    let (inst, _) = load(&snap, instance)?;
    refuse_split_off(&snap, instance)?;
    // A join or a cut made by hand in another instance is not thrown away with it.
    for other in instances_of(&snap, inst.definition) {
        if other != instance {
            refuse_other_bonds(&snap, other)?;
        }
    }
    let accepted = capture(ctx, instance)?;
    for other in instances_of(ctx.txn()?.snapshot(), inst.definition) {
        let accept = if other == instance {
            accepted.clone()
        } else {
            BTreeSet::new()
        };
        regenerate(ctx, other, &accept)?;
    }
    ensure_valid(ctx)
}

fn exclude(ctx: &mut Context<'_>, p: Exclude) -> Result<()> {
    let instance = instance_in(ctx, p.instance)?;
    let snap = ctx.snapshot().clone();
    let (mut inst, _) = load(&snap, instance)?;
    let mut changed = BTreeSet::new();
    for element in &p.elements {
        let member = member_of(&snap, &inst, element.0)
            .ok_or_else(|| Error::new(archbuilder_model::error::codes::GROUP_MEMBER_UNKNOWN))?;
        changed.insert(member);
    }
    if p.include {
        inst.exclusions.retain(|m| !changed.contains(m));
    } else {
        for m in changed {
            if !inst.exclusions.contains(&m) {
                inst.exclusions.push(m);
            }
        }
    }
    // An empty list is written as absent, so an instance that excludes nothing stores the same.
    let refs: Vec<Value> = inst
        .exclusions
        .iter()
        .map(|m| Value::Reference(*m))
        .collect();
    let value = (!refs.is_empty()).then_some(Value::List(refs));
    ctx.txn()?
        .modify(instance, FieldPath::new("exclusions"), value)?;
    regenerate(ctx, instance, &BTreeSet::new())?;
    ensure_valid(ctx)
}

fn set_exception(ctx: &mut Context<'_>, p: SetException) -> Result<()> {
    let instance = instance_in(ctx, p.instance)?;
    let snap = ctx.snapshot().clone();
    let (inst, _) = load(&snap, instance)?;
    let member = member_of(&snap, &inst, p.element.0)
        .ok_or_else(|| Error::new(archbuilder_model::error::codes::GROUP_MEMBER_UNKNOWN))?;
    let mut text = inst.text.clone();
    let mut offsets = BTreeMap::new();
    for (k, v) in &inst.offsets {
        offsets.insert(*k, *v);
    }
    let kind = p.kind.as_str();
    match kind {
        "name" | "number" => {
            let member_kind = group::members(&snap, inst.definition)
                .iter()
                .find(|m| m.id == member)
                .map(|m| m.kind);
            if kind == "number" && member_kind != Some(types::ROOM) {
                return Err(Error::new(codes::VALUE_INVALID).with_arg("field", "number"));
            }
            let key = group::text_key(member, kind);
            match (p.clear, p.text) {
                (true, _) => {
                    text.remove(&key);
                }
                (false, Some(t)) => {
                    text.insert(key, t.trim().to_owned());
                }
                (false, None) => {
                    return Err(Error::new(codes::VALUE_INVALID).with_arg("field", kind));
                }
            }
        }
        "offset" => {
            if p.clear {
                offsets.remove(&member);
            } else {
                let o = p
                    .offset
                    .ok_or_else(|| Error::new(codes::VALUE_INVALID).with_arg("field", "offset"))?;
                offsets.insert(member, o);
            }
        }
        _ => return Err(Error::new(codes::VALUE_INVALID).with_arg("field", kind.to_owned())),
    }
    let mut text_map = BTreeMap::new();
    for (k, v) in text {
        text_map.insert(k, Value::String(v));
    }
    let mut offset_map = BTreeMap::new();
    for (m, o) in offsets {
        offset_map.insert(group::offset_key(m, "x"), types::length(o[0]));
        offset_map.insert(group::offset_key(m, "y"), types::length(o[1]));
    }
    ctx.txn()?.modify(
        instance,
        FieldPath::new("text_exceptions"),
        Some(Value::Map(text_map)),
    )?;
    ctx.txn()?.modify(
        instance,
        FieldPath::new("offset_exceptions"),
        Some(Value::Map(offset_map)),
    )?;
    regenerate(ctx, instance, &BTreeSet::new())?;
    ensure_valid(ctx)
}

/// Separates an instance: each generated element becomes an ordinary element with a new
/// identifier, hosted ones keep their host, and the instance goes.
pub(crate) fn separate_instance(
    ctx: &mut Context<'_>,
    instance: ObjectId,
) -> Result<Vec<[ObjectId; 2]>> {
    let snap = ctx.txn()?.snapshot().clone();
    let (inst, def) = load(&snap, instance)?;
    let mut members = group::members(&snap, def.id);
    members.sort_by_key(|m| group::depth(m.kind));
    let mut pairs: Vec<[ObjectId; 2]> = Vec::new();
    let mut map: BTreeMap<ObjectId, ObjectId> = BTreeMap::new();
    for m in &members {
        if inst.excluded(m.id) {
            continue;
        }
        let child = group::member_id(instance, m.id);
        let Some(object) = spatial::get(&snap, child) else {
            continue;
        };
        let owner = if group::is_insert_kind(m.kind) {
            match object.header.owner.and_then(|h| map.get(&h).copied()) {
                Some(owner) => Some(owner),
                None => continue,
            }
        } else {
            object.header.owner
        };
        let mut values = object.values.clone();
        group::relink(&mut values, &map);
        let new = create(ctx, m.kind, owner, values)?;
        map.insert(child, new);
        pairs.push([child, new]);
    }
    // The joins and cuts between the generated elements hold between the ordinary ones.
    copy_bonds(ctx, &snap, &map, None)?;
    let ordinary = |id: ObjectId| map.get(&id).copied();
    crate::face::copy_regions(ctx, &snap, &ordinary, false, None)?;
    delete_hosted_first(ctx, generated(&snap, instance, def.id))?;
    ctx.txn()?.delete(instance)?;
    Ok(pairs)
}

/// Deletes instances and the elements they generated, one transaction.
pub(crate) fn delete_instances(ctx: &mut Context<'_>, instances: &[ObjectId]) -> Result<()> {
    for instance in instances {
        let snap = ctx.txn()?.snapshot().clone();
        let (_, def) = load(&snap, *instance)?;
        delete_hosted_first(ctx, generated(&snap, *instance, def.id))?;
        ctx.txn()?.delete(*instance)?;
    }
    Ok(())
}

fn separate(ctx: &mut Context<'_>, p: InstanceParam) -> Result<Separated> {
    let instance = instance_in(ctx, p.instance)?;
    let pairs = separate_instance(ctx, instance)?;
    ensure_valid(ctx)?;
    Ok(Separated {
        pairs: pairs
            .into_iter()
            .map(|[a, b]| [IdParam(a), IdParam(b)])
            .collect(),
    })
}

fn delete_group(ctx: &mut Context<'_>, p: DeleteGroup) -> Result<()> {
    let snap = ctx.snapshot().clone();
    expect(&snap, p.group.0, GROUP)?;
    if !instances_of(&snap, p.group.0).is_empty() {
        return Err(Error::new(codes::GROUP_IN_USE));
    }
    delete_hosted_first(
        ctx,
        group::members(&snap, p.group.0)
            .iter()
            .map(|m| (m.id, group::depth(m.kind)))
            .collect(),
    )?;
    ctx.txn()?.delete(p.group.0)?;
    ensure_valid(ctx)
}

/// Registers the group commands.
///
/// # Errors
/// `cmd.duplicate` when a group command is registered twice.
#[allow(clippy::too_many_lines, reason = "one registration after another")]
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        GROUP_CREATE,
        MessageId {
            message_id: "ab-cmd-group-create-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-group-create-description",
        }
        .message_id,
        create_group,
    ))?;
    registry.register(
        CommandSpec::new(
            GROUP_PLACE,
            MessageId {
                message_id: "ab-cmd-group-place-label",
            }
            .message_id,
            MessageId {
                message_id: "ab-cmd-group-place-description",
            }
            .message_id,
            place_group,
        )
        .with_prompt(std::sync::Arc::new(PlacePrompts)),
    )?;
    registry.register(CommandSpec::new(
        GROUP_EDIT,
        MessageId {
            message_id: "ab-cmd-group-edit-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-group-edit-description",
        }
        .message_id,
        edit_group,
    ))?;
    registry.register(CommandSpec::new(
        GROUP_EXCLUDE,
        MessageId {
            message_id: "ab-cmd-group-exclude-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-group-exclude-description",
        }
        .message_id,
        exclude,
    ))?;
    registry.register(CommandSpec::new(
        GROUP_SET_EXCEPTION,
        MessageId {
            message_id: "ab-cmd-group-exception-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-group-exception-description",
        }
        .message_id,
        set_exception,
    ))?;
    registry.register(CommandSpec::new(
        GROUP_SEPARATE,
        MessageId {
            message_id: "ab-cmd-group-separate-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-group-separate-description",
        }
        .message_id,
        separate,
    ))?;
    registry.register(
        CommandSpec::new(
            GROUP_SELECT,
            MessageId {
                message_id: "ab-cmd-group-select-label",
            }
            .message_id,
            MessageId {
                message_id: "ab-cmd-group-select-description",
            }
            .message_id,
            select_group,
        )
        .with_undo(arc_command::UndoBehavior::NotUndoable)
        .with_permissions([arc_command::Permission::Read]),
    )?;
    registry.register(CommandSpec::new(
        GROUP_DELETE,
        MessageId {
            message_id: "ab-cmd-group-delete-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-group-delete-description",
        }
        .message_id,
        delete_group,
    ))?;
    Ok(())
}
