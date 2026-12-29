//! Typical storeys: a storey that is as another one (`archbuilder.storey.set_typical`,
//! `archbuilder.storey.add_typical`).
//!
//! What the pattern storey has is repeated on each storey that follows it, as ordinary records
//! whose identifiers come from the storey and the element of the pattern. A command that changes
//! the pattern changes the others in the same undo step. A follower may have more than its pattern,
//! and its own room numbers; what it has from the pattern is changed there.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::id::Identifier;
use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::{FieldPath, Header, Snapshot, Value};
use archbuilder_model::curtain::child_id;
use archbuilder_model::types::{
    self, BODY_CUT, BODY_JOIN, FACE_REGION, GROUP_INSTANCE, LEVEL, LINK, ROOM, STAIR, STOREY,
    UNDERLAY, WALL,
};
use archbuilder_model::wall::Wall;
use archbuilder_model::{defaults, names, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::structure::{building_for, create_storey, ensure_valid, expect, language};

/// Identifier of the command that makes a storey follow another one.
pub const SET_TYPICAL: &str = "archbuilder.storey.set_typical";
/// Identifier of the command that adds storeys which follow one.
pub const ADD_TYPICAL: &str = "archbuilder.storey.add_typical";

/// The role of a repeated element in [`child_id`].
const ROLE: u32 = 0x5459_5049;
/// The most storeys added at once.
pub const MAX_ADDED: u32 = 100;
/// The records that hold between elements, without an owner of their own.
const BONDS: [&str; 3] = [BODY_JOIN, BODY_CUT, FACE_REGION];

struct Message {
    message_id: &'static str,
}

/// The identifier that `element` of the pattern has on `storey`.
fn twin(storey: ObjectId, element: ObjectId) -> ObjectId {
    ObjectId::from_u128(child_id(storey, ROLE, &element.as_u128().to_string()))
}

/// The followers and what each follows, both there.
fn links(snapshot: &Snapshot) -> Vec<(ObjectId, ObjectId)> {
    spatial::objects(snapshot, STOREY)
        .iter()
        .filter_map(|s| Some((s.id, types::storey::typical_of(&s.values)?)))
        .filter(|(_, of)| spatial::get(snapshot, *of).is_some())
        .collect()
}

fn is_repeated(key: &str) -> bool {
    types::is_element(key) && ![GROUP_INSTANCE, LINK, UNDERLAY].contains(&key)
}

fn references(values: &[Option<Value>]) -> Vec<ObjectId> {
    fn walk(value: &Value, out: &mut Vec<ObjectId>) {
        match value {
            Value::Reference(id) => out.push(*id),
            Value::List(items) => items.iter().for_each(|v| walk(v, out)),
            Value::Map(entries) => entries.values().for_each(|v| walk(v, out)),
            Value::Record(fields) => fields.iter().flatten().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for value in values.iter().flatten() {
        walk(value, &mut out);
    }
    out
}

/// The storey an element, or a record between elements, stands on.
fn home(snapshot: &Snapshot, id: ObjectId) -> Option<ObjectId> {
    let key = spatial::type_of(snapshot, id)?;
    let mut at = spatial::get(snapshot, id)?;
    if BONDS.contains(&&*key) {
        // A record of a group definition is owned by it.
        if at.header.owner.is_some() {
            return None;
        }
        let first = *references(&at.values).first()?;
        at = spatial::get(snapshot, first)?;
    } else if !is_repeated(&key) {
        return None;
    }
    // An opening in a wall or a floor, and at most what stands on it.
    for _ in 0..4 {
        let owner = at.header.owner?;
        if spatial::type_of(snapshot, owner).as_deref() == Some(STOREY) {
            return Some(owner);
        }
        at = spatial::get(snapshot, owner)?;
    }
    None
}

/// What stands on `storey` and is repeated.
#[must_use]
pub fn content(snapshot: &Snapshot, storey: ObjectId) -> Vec<ObjectId> {
    types::ELEMENTS
        .iter()
        .filter(|k| is_repeated(k))
        .chain(&BONDS)
        .flat_map(|key| spatial::objects(snapshot, key))
        .map(|o| o.id)
        .filter(|id| home(snapshot, *id) == Some(storey))
        .collect()
}

/// The levels of the storeys around `of`, each with the one as far from `storey`; `None` where
/// the building ends.
fn levels(
    snapshot: &Snapshot,
    storey: ObjectId,
    of: ObjectId,
) -> BTreeMap<ObjectId, Option<ObjectId>> {
    let Some(building) = spatial::get(snapshot, of).and_then(|s| s.header.owner) else {
        return BTreeMap::new();
    };
    let all = spatial::storeys(snapshot, building);
    let place = |id: ObjectId| all.iter().position(|s| s.storey.id == id);
    let (Some(from), Some(to)) = (place(of), place(storey)) else {
        return BTreeMap::new();
    };
    let level = |at: usize| all.get(at).and_then(|s| s.level.as_ref()).map(|l| l.id);
    (0..all.len())
        .filter_map(|k| Some((level(k)?, (k + to).checked_sub(from).and_then(level))))
        .collect()
}

/// A pattern seen from one storey that follows it.
struct Follower<'a> {
    snapshot: &'a Snapshot,
    storey: ObjectId,
    of: ObjectId,
    levels: BTreeMap<ObjectId, Option<ObjectId>>,
}

impl<'a> Follower<'a> {
    fn new(snapshot: &'a Snapshot, storey: ObjectId, of: ObjectId) -> Self {
        Self {
            snapshot,
            storey,
            of,
            levels: levels(snapshot, storey, of),
        }
    }

    /// What stands here for `id` of the pattern; `None` for a level past the end of the building.
    fn target(&self, id: ObjectId) -> Option<ObjectId> {
        if id == self.of {
            Some(self.storey)
        } else if let Some(level) = self.levels.get(&id) {
            *level
        } else if home(self.snapshot, id) == Some(self.of) {
            Some(twin(self.storey, id))
        } else {
            Some(id)
        }
    }

    fn mapped(&self, value: &Value) -> Option<Value> {
        Some(match value {
            Value::Reference(id) => Value::Reference(self.target(*id)?),
            Value::List(items) => {
                Value::List(items.iter().filter_map(|v| self.mapped(v)).collect())
            }
            Value::Map(entries) => Value::Map(
                entries
                    .iter()
                    .filter_map(|(k, v)| Some((k.clone(), self.mapped(v)?)))
                    .collect(),
            ),
            Value::Record(fields) => Value::Record(
                fields
                    .iter()
                    .map(|f| f.as_ref().and_then(|v| self.mapped(v)))
                    .collect(),
            ),
            other => other.clone(),
        })
    }

    /// The record that repeats `id` of the pattern: its kind, its owner and its values.
    fn record(&self, id: ObjectId) -> Option<(String, Option<ObjectId>, Vec<Option<Value>>)> {
        let key = spatial::type_of(self.snapshot, id)?.to_string();
        let object = spatial::get(self.snapshot, id)?;
        let mut values: Vec<Option<Value>> = object
            .values
            .iter()
            .map(|v| v.as_ref().and_then(|v| self.mapped(v)))
            .collect();
        // Under the roof there is no level to reach: the wall is as high as on its pattern.
        if key == WALL
            && Wall::top_level(&values).is_none()
            && Wall::top_level(&object.values).is_some()
            && let Some(wall) = Wall::of(self.snapshot, &object)
            && let Some(slot) = values.get_mut(types::wall::HEIGHT)
        {
            *slot = Some(types::length(wall.height));
        }
        // A stair has nowhere to go from the highest storey.
        if key == STAIR
            && matches!(object.values.get(types::stair::TOP_LEVEL), Some(Some(_)))
            && matches!(values.get(types::stair::TOP_LEVEL), Some(None))
        {
            return None;
        }
        let owner = match object.header.owner {
            Some(owner) => Some(self.target(owner)?),
            None => None,
        };
        Some((key, owner, values))
    }
}

/// The fields of `key` in which `new` differs from `old`. A room keeps its own number.
fn differing(
    snapshot: &Snapshot,
    key: &str,
    old: &[Option<Value>],
    new: &[Option<Value>],
) -> Vec<(String, Option<Value>)> {
    let Some(schema) = snapshot.registry().get(key).map(|d| &d.schema) else {
        return Vec::new();
    };
    schema
        .fields
        .iter()
        .enumerate()
        .filter(|(at, _)| !(key == ROOM && *at == types::room::NUMBER))
        .filter_map(|(at, field)| {
            let value = |v: &[Option<Value>]| v.get(at).cloned().flatten();
            let new = value(new);
            (value(old) != new).then(|| (field.name.clone(), new))
        })
        .collect()
}

/// Deletes `id` and what it hosts, the hosted first.
fn delete(ctx: &mut Context<'_>, id: ObjectId) -> Result<()> {
    let snapshot = ctx.txn()?.snapshot().clone();
    if spatial::get(&snapshot, id).is_none() {
        return Ok(());
    }
    for key in types::ELEMENTS {
        for hosted in spatial::children(&snapshot, key, id) {
            delete(ctx, hosted.id)?;
        }
    }
    ctx.txn()?.delete(id)
}

/// Makes `ids` of the pattern of `storey` the same there: what is gone goes, what is new comes.
fn repeat(
    ctx: &mut Context<'_>,
    storey: ObjectId,
    of: ObjectId,
    ids: &BTreeSet<ObjectId>,
) -> Result<()> {
    let now = ctx.txn()?.snapshot().clone();
    let follower = Follower::new(&now, storey, of);
    let mut gone = false;
    for id in ids {
        let there = twin(storey, *id);
        if home(&now, *id) != Some(of) && spatial::get(&now, there).is_some() {
            delete(ctx, there)?;
            gone = true;
        }
    }
    // What another record refers to is made before it.
    let mut open: Vec<(ObjectId, bool)> = ids.iter().rev().map(|id| (*id, false)).collect();
    let mut seen: BTreeSet<ObjectId> = BTreeSet::new();
    while let Some((id, ready)) = open.pop() {
        if home(&now, id) != Some(of) || (!ready && !seen.insert(id)) {
            continue;
        }
        let Some((key, owner, values)) = follower.record(id) else {
            continue;
        };
        let there = twin(storey, id);
        if let Some(old) = spatial::get(&now, there) {
            // A door that went into another wall is made again there.
            if old.header.owner == owner {
                for (field, value) in differing(&now, &key, &old.values, &values) {
                    ctx.txn()?
                        .modify(there, FieldPath::new(field.as_str()), value)?;
                }
                continue;
            }
            if !ready {
                delete(ctx, there)?;
            }
        }
        if !ready {
            open.push((id, true));
            let object = spatial::get(&now, id);
            let before = object.iter().flat_map(|o| {
                references(&o.values)
                    .into_iter()
                    .chain(o.header.owner)
                    .filter(|r| *r != id && !seen.contains(r))
            });
            open.extend(before.map(|r| (r, false)));
            continue;
        }
        let header = Header {
            owner,
            ..Header::default()
        };
        ctx.txn()?.create(&key, there, header, values)?;
    }
    if gone {
        let limits = *ctx.limits();
        ctx.txn()?.apply_delete_rules(&limits)?;
    }
    Ok(())
}

/// Takes what `storey` has from its pattern away, before the storey itself goes.
pub(crate) fn clear(ctx: &mut Context<'_>, storey: ObjectId) -> Result<()> {
    let snapshot = ctx.txn()?.snapshot().clone();
    let Some((_, of)) = links(&snapshot).into_iter().find(|(s, _)| *s == storey) else {
        return Ok(());
    };
    ctx.txn()?
        .modify(storey, FieldPath::new("typical_of"), None)?;
    for id in content(&snapshot, of) {
        delete(ctx, twin(storey, id))?;
    }
    Ok(())
}

fn storey_name(snapshot: &Snapshot, id: ObjectId) -> String {
    spatial::get(snapshot, id)
        .and_then(|s| types::text(&s.values, types::storey::NAME).map(str::to_owned))
        .unwrap_or_default()
}

/// Repeats what the open transaction did to a pattern on the storeys that follow it.
///
/// # Errors
/// `ab.cmd.typical_edited` when a follower was changed in what it has from its pattern.
pub(crate) fn follow(ctx: &mut Context<'_>) -> Result<()> {
    let links = links(ctx.txn()?.snapshot());
    if links.is_empty() {
        return Ok(());
    }
    let (base, now, touched) = {
        let txn = ctx.txn()?;
        let touched: Vec<ObjectId> = txn.touched().keys().copied().collect();
        (txn.base().clone(), txn.snapshot().clone(), touched)
    };
    // Another storey between them changes which level a wall reaches.
    let moved = touched.iter().any(|id| {
        [&base, &now].iter().any(|s| {
            spatial::type_of(s, *id)
                .as_deref()
                .is_some_and(|k| [STOREY, LEVEL].contains(&k))
        })
    });
    let homes: Vec<(ObjectId, [Option<ObjectId>; 2])> = touched
        .iter()
        .map(|id| (*id, [home(&base, *id), home(&now, *id)]))
        .collect();
    for (storey, of) in links {
        let at = |on: ObjectId| {
            homes
                .iter()
                .filter(move |(_, h)| h.contains(&Some(on)))
                .map(|(id, _)| *id)
        };
        let mut ids: BTreeSet<ObjectId> = at(of).collect();
        let edited: BTreeSet<ObjectId> = at(storey).collect();
        if !edited.is_empty() {
            let follower = Follower::new(&now, storey, of);
            for id in content(&now, of) {
                let there = twin(storey, id);
                if ids.contains(&id) || !edited.contains(&there) {
                    continue;
                }
                let same = follower.record(id).is_none_or(|(key, owner, values)| {
                    spatial::get(&now, there).is_some_and(|o| {
                        o.header.owner == owner
                            && differing(&now, &key, &o.values, &values).is_empty()
                    })
                });
                // A new follower, or one whose levels moved, is not edited.
                if !same && !moved {
                    return Err(Error::new(codes::TYPICAL_EDITED)
                        .with_arg("storey", storey_name(&now, storey))
                        .with_arg("name", storey_name(&now, of)));
                }
            }
        }
        if moved {
            ids.extend(content(&now, of));
        }
        if !ids.is_empty() {
            repeat(ctx, storey, of, &ids)?;
        }
    }
    Ok(())
}

/// Parameters of `archbuilder.storey.set_typical`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
struct SetTypical {
    /// The storey that follows; the selected one when absent.
    storey: Option<IdParam>,
    /// The storey it is as; absent, it stands on its own again and keeps what it has.
    of: Option<IdParam>,
    /// Whether what stands on the storey goes; without it a storey that is not empty is refused.
    replace: bool,
}

/// Result of the typical storey commands.
#[derive(Debug, Serialize, JsonSchema)]
struct Repeated {
    /// The storeys that follow.
    storeys: Vec<IdParam>,
    /// The number of elements on each of them that come from the pattern.
    elements: usize,
}

fn storey_of(ctx: &Context<'_>, given: Option<IdParam>) -> Result<ObjectId> {
    let id = match given {
        Some(IdParam(id)) => id,
        None => crate::structure::storey_in_selection(ctx)
            .ok_or_else(|| Error::new(codes::NOTHING_SELECTED))?,
    };
    expect(ctx.snapshot(), id, STOREY).map(|_| id)
}

fn set_typical(ctx: &mut Context<'_>, p: SetTypical) -> Result<Repeated> {
    let storey = storey_of(ctx, p.storey)?;
    let field = || FieldPath::new("typical_of");
    let Some(IdParam(of)) = p.of else {
        ctx.txn()?.modify(storey, field(), None)?;
        ensure_valid(ctx)?;
        return Ok(Repeated {
            storeys: Vec::new(),
            elements: 0,
        });
    };
    let snapshot = ctx.snapshot().clone();
    let pattern = expect(&snapshot, of, STOREY)?;
    let own = expect(&snapshot, storey, STOREY)?;
    // A pattern stands on its own, so no storey follows in a circle or in a chain.
    if storey == of
        || pattern.header.owner != own.header.owner
        || types::storey::typical_of(&pattern.values).is_some()
        || links(&snapshot).iter().any(|(_, to)| *to == storey)
    {
        return Err(Error::new(codes::TYPICAL_CHAIN).with_arg("name", storey_name(&snapshot, of)));
    }
    let there = content(&snapshot, storey);
    if types::storey::typical_of(&own.values) != Some(of) {
        if !there.is_empty() && !p.replace {
            return Err(Error::new(codes::TYPICAL_NOT_EMPTY)
                .with_arg("name", storey_name(&snapshot, storey))
                .with_arg("count", there.len().to_string()));
        }
        for id in there {
            delete(ctx, id)?;
        }
        let limits = *ctx.limits();
        ctx.txn()?.apply_delete_rules(&limits)?;
        ctx.txn()?
            .modify(storey, field(), Some(Value::Reference(of)))?;
    }
    ensure_valid(ctx)?;
    Ok(Repeated {
        storeys: vec![IdParam(storey)],
        elements: content(&snapshot, of).len(),
    })
}

/// Parameters of `archbuilder.storey.add_typical`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddTypical {
    /// The storey the new ones are as; the selected one when absent.
    #[serde(default)]
    storey: Option<IdParam>,
    /// How many storeys come above it.
    count: u32,
}

fn add_typical(ctx: &mut Context<'_>, p: AddTypical) -> Result<Repeated> {
    let of = storey_of(ctx, p.storey)?;
    if !(1..=MAX_ADDED).contains(&p.count) {
        return Err(Error::new(codes::TYPICAL_COUNT).with_arg("most", MAX_ADDED.to_string()));
    }
    let snapshot = ctx.snapshot().clone();
    let own = expect(&snapshot, of, STOREY)?;
    if let Some(pattern) = types::storey::typical_of(&own.values) {
        return Err(
            Error::new(codes::TYPICAL_CHAIN).with_arg("name", storey_name(&snapshot, pattern))
        );
    }
    let building = building_for(ctx, own.header.owner.map(IdParam))?;
    let storeys = spatial::storeys(&snapshot, building);
    let place = storeys
        .iter()
        .position(|s| s.storey.id == of)
        .ok_or_else(|| Error::new(codes::NOTHING_SELECTED))?;
    let elevation = storeys[place].elevation();
    let next = storeys.get(place + 1);
    let height = next.map_or(defaults::STOREY_HEIGHT, |n| n.elevation() - elevation);
    let up = height * f64::from(p.count);
    // Every level above goes up, also one without a storey.
    for level in spatial::levels(&snapshot, building) {
        let at = types::meters(&level.values, types::level::ELEVATION).unwrap_or(0.0);
        if at > elevation + 1.0e-6 {
            ctx.txn()?.modify(
                level.id,
                FieldPath::new("elevation"),
                Some(types::length(at + up)),
            )?;
        }
    }
    let tongue = language(ctx);
    let count = p.count as usize;
    let ground = storeys
        .iter()
        .position(|s| s.elevation() > -0.01)
        .unwrap_or(0);
    let mut taken: Vec<String> = storeys
        .iter()
        .map(|s| {
            types::text(&s.storey.values, types::storey::NAME)
                .unwrap_or_default()
                .to_owned()
        })
        .collect();
    // The storeys above that are named by their place get the name of their new place.
    for k in (place + 1..storeys.len()).rev() {
        let Some(number) = k.checked_sub(ground) else {
            continue;
        };
        if names::same(&taken[k], &defaults::floor(&tongue, number)) {
            let name = defaults::floor(&tongue, number + count);
            let ids = std::iter::once(storeys[k].storey.id)
                .chain(storeys[k].level.as_ref().map(|l| l.id));
            for id in ids {
                ctx.txn()?.modify(
                    id,
                    FieldPath::new("name"),
                    Some(crate::structure::named(&name)),
                )?;
            }
            taken[k] = name;
        }
    }
    let mut made = Vec::new();
    for k in 1..=count {
        let by_place = (place + k)
            .checked_sub(ground)
            .map(|n| defaults::floor(&tongue, n));
        let free = |name: &String| !taken.iter().any(|t| names::same(t, name));
        let name = by_place
            .filter(free)
            .or_else(|| {
                (k + 1..)
                    .map(|n| format!("{} ({n})", taken[place]))
                    .find(free)
            })
            .unwrap_or_default();
        #[allow(clippy::cast_precision_loss, reason = "at most a hundred storeys")]
        let at = elevation + height * k as f64;
        made.push(create_storey(ctx, building, &name, at)?);
        taken.push(name);
    }
    // What reached the storey above reaches the first new one, which is there now.
    if let (Some(old), Some((_, first))) = (next.and_then(|n| n.level.as_ref()), made.first()) {
        reach(ctx, of, old.id, *first)?;
    }
    for (storey, _) in &made {
        ctx.txn()?.modify(
            *storey,
            FieldPath::new("typical_of"),
            Some(Value::Reference(of)),
        )?;
    }
    ensure_valid(ctx)?;
    let storeys: Vec<ObjectId> = made.iter().map(|(s, _)| *s).collect();
    ctx.set_selection_after(storeys.clone());
    Ok(Repeated {
        storeys: storeys.into_iter().map(IdParam).collect(),
        elements: content(&snapshot, of).len(),
    })
}

/// Points what stands on `storey` and refers to the level `old` at `new`.
fn reach(ctx: &mut Context<'_>, storey: ObjectId, old: ObjectId, new: ObjectId) -> Result<()> {
    let snapshot = ctx.txn()?.snapshot().clone();
    for id in content(&snapshot, storey) {
        let (Some(object), Some(key)) =
            (spatial::get(&snapshot, id), spatial::type_of(&snapshot, id))
        else {
            continue;
        };
        let values: Vec<Option<Value>> = object
            .values
            .iter()
            .map(|v| match v {
                Some(Value::Reference(r)) if *r == old => Some(Value::Reference(new)),
                other => other.clone(),
            })
            .collect();
        for (field, value) in differing(&snapshot, &key, &object.values, &values) {
            ctx.txn()?
                .modify(id, FieldPath::new(field.as_str()), value)?;
        }
    }
    Ok(())
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Message {
        message_id: "ab-cmd-storey-set-typical-label",
    };
    let description = Message {
        message_id: "ab-cmd-storey-set-typical-description",
    };
    registry.register(CommandSpec::new(
        SET_TYPICAL,
        label.message_id,
        description.message_id,
        set_typical,
    ))?;
    let label = Message {
        message_id: "ab-cmd-storey-add-typical-label",
    };
    let description = Message {
        message_id: "ab-cmd-storey-add-typical-description",
    };
    registry.register(CommandSpec::new(
        ADD_TYPICAL,
        label.message_id,
        description.message_id,
        add_typical,
    ))
}
