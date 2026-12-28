//! `archbuilder.element.split_layers`: a layered wall or floor becomes its core and one wall or
//! floor for each layer outside it, where the layers are now ([`archbuilder_model::leaves`]). The
//! core is the element that was there, so its doors, dimensions and joins stay; every leaf has its
//! own phase, material and row in a schedule.

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::{FieldPath, Object, Snapshot, Value};
use archbuilder_model::element_type::{self as et, Exposure, Layers, TypeKind, WallType, Wrap};
use archbuilder_model::insert::{self, Kind};
use archbuilder_model::leaves::{self, Leaf};
use archbuilder_model::spatial;
use archbuilder_model::types::{self, FLOOR, VERTICAL_OPENING, WALL, WALL_OPENING};
use archbuilder_model::wall::{LocationLine, Wall};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::element_type::{adopt, assign};
use crate::error::codes;
use crate::modify::ensure_valid_lenient;
use crate::structure::{create, language};

/// The identifier of the command.
pub const SPLIT_LAYERS: &str = "archbuilder.element.split_layers";

/// The most elements split at once.
const MAX_OBJECTS: usize = 2_000;

/// Parameters of `archbuilder.element.split_layers`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SplitLayers {
    /// The walls and floors; else the selected ones. Walls that meet are split together, so their
    /// layers still meet at the corner.
    #[serde(default)]
    pub objects: Option<Vec<IdParam>>,
}

/// What `archbuilder.element.split_layers` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LayersSplit {
    /// How many walls and floors were split.
    pub split: usize,
    /// The new walls and floors, one for each layer or group of thin layers outside the core.
    pub created: Vec<IdParam>,
    /// Named or selected elements that have nothing to split or cannot be split.
    pub left: Vec<IdParam>,
}

/// The type of `kind` for `layers`: one of the project with these layers, else a new one named
/// after them. `wall` is the type the layers come from.
fn type_for(
    ctx: &mut Context<'_>,
    kind: TypeKind,
    layers: &Layers,
    wall: Option<&WallType>,
) -> Result<ObjectId> {
    let snapshot = ctx.txn()?.snapshot().clone();
    let mut parts: Vec<&str> = Vec::new();
    for layer in &layers.layers {
        let material = layer.material.trim();
        if !material.is_empty() && !parts.contains(&material) {
            parts.push(material);
        }
    }
    let name: String = parts.join(" + ").chars().take(80).collect();
    let name = format!("{name} {:.0} mm", layers.total() * 1000.0);
    let values = match wall {
        Some(from) => et::wall_type_values(
            name.trim(),
            &WallType {
                layers: layers.clone(),
                ..from.clone()
            },
        ),
        None => et::floor_type_values(name.trim(), layers),
    };
    let same = et::of_kind(&snapshot, kind).into_iter().find(|t| {
        let theirs = t.values.iter().map(Some).chain(std::iter::repeat(None));
        t.values.len() >= values.len()
            && theirs
                .zip(values.iter().map(Some).chain(std::iter::repeat(None)))
                .take(t.values.len())
                .skip(1)
                .all(|(a, b)| a.and_then(Option::as_ref) == b.and_then(Option::as_ref))
    });
    match same {
        Some(found) => Ok(found.id),
        // A new identifier is in no document, so this makes the type under a free name.
        None => {
            let fresh = ctx.new_id();
            adopt(ctx, kind, fresh, values)
        }
    }
}

fn put(values: &mut [Option<Value>], at: usize, value: Option<Value>) {
    if let Some(slot) = values.get_mut(at) {
        *slot = value;
    }
}

/// Gives the values `values` of an instance of `kind` the type `type_id` and what it decides.
fn retype(
    snapshot: &Snapshot,
    kind: TypeKind,
    type_id: ObjectId,
    values: &mut [Option<Value>],
) -> Result<()> {
    let found = spatial::get(snapshot, type_id).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let at = match kind {
        TypeKind::Wall => types::wall::WALL_TYPE,
        _ => types::floor::FLOOR_TYPE,
    };
    put(values, at, Some(Value::Reference(type_id)));
    for (at, _, value) in et::copies(kind, &found.values) {
        put(values, at, Some(value));
    }
    Ok(())
}

fn split_wall(
    ctx: &mut Context<'_>,
    object: &Object,
    parts: Vec<(Leaf, [[f64; 2]; 2])>,
) -> Result<Vec<ObjectId>> {
    let id = object.id;
    let wrong = || Error::new(codes::KIND_MISMATCH);
    let old = Wall::from_values(&object.values).ok_or_else(wrong)?;
    let from = et::type_of(ctx.snapshot(), TypeKind::Wall, &object.values)
        .and_then(|t| WallType::from_values(&t.values))
        .ok_or_else(wrong)?;
    let storey = object.header.owner.ok_or_else(wrong)?;
    let hosted = insert::hosted(ctx.snapshot(), id);
    let tongue = language(ctx);
    let mut created = Vec::new();
    for (leaf, [start, end]) in parts {
        let bare = WallType {
            wrap_ends: Wrap::None,
            wrap_inserts: Wrap::None,
            load_bearing: from.load_bearing && leaf.core,
            exposure: if leaf.core {
                from.exposure
            } else {
                Exposure::Exterior
            },
            ..from.clone()
        };
        let type_id = type_for(ctx, TypeKind::Wall, &leaf.layers, Some(&bare))?;
        let new = Wall { start, end, ..old };
        if leaf.core {
            crate::edit::reshape(ctx, id, &new)?;
            assign(ctx, id, TypeKind::Wall, type_id)?;
            let center = Value::Enum(LocationLine::Center.code());
            ctx.txn()?
                .modify(id, FieldPath::new("location_line"), Some(center))?;
            continue;
        }
        let snapshot = ctx.txn()?.snapshot().clone();
        let mut values = object.values.clone();
        let name = crate::wall::next_wall_name(&snapshot, storey, &tongue);
        put(&mut values, types::wall::NAME, Some(Value::String(name)));
        for (at, v) in [
            (types::wall::START_X, start[0]),
            (types::wall::START_Y, start[1]),
            (types::wall::END_X, end[0]),
            (types::wall::END_Y, end[1]),
        ] {
            put(&mut values, at, Some(types::length(v)));
        }
        let center = Value::Enum(LocationLine::Center.code());
        put(&mut values, types::wall::LOCATION_LINE, Some(center));
        retype(&snapshot, TypeKind::Wall, type_id, &mut values)?;
        let made = create(ctx, WALL, Some(storey), values)?;
        // The layer has a hole where a door, a window or an opening goes through the core.
        let shift = crate::modify::start_shift(&old, &new);
        for (record, item) in &hosted {
            let key = spatial::type_of(ctx.snapshot(), record.id);
            let seen = ctx.txn()?.snapshot().clone();
            let mut hole = if key.as_deref() == Some(WALL_OPENING) {
                record.values.clone()
            } else {
                let mut hole = vec![None; types::wall_opening::PROFILE + 1];
                for (at, v) in [
                    (types::wall_opening::WIDTH, item.width),
                    (types::wall_opening::HEIGHT, item.height),
                    (types::wall_opening::SILL, item.sill),
                    (types::wall_opening::RISE, 0.0),
                ] {
                    put(&mut hole, at, Some(types::length(v)));
                }
                hole
            };
            let name = crate::insert::next_name(&seen, Kind::Opening, made, &tongue);
            let name = Some(Value::String(name));
            put(&mut hole, types::wall_opening::NAME, name);
            let distance = Some(types::length(item.distance - shift));
            put(&mut hole, types::wall_opening::DISTANCE, distance);
            create(ctx, WALL_OPENING, Some(made), hole)?;
        }
        created.push(made);
    }
    Ok(created)
}

fn split_floor(ctx: &mut Context<'_>, object: &Object, parts: Vec<Leaf>) -> Result<Vec<ObjectId>> {
    let id = object.id;
    let storey = object
        .header
        .owner
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let cuts = spatial::children(ctx.snapshot(), VERTICAL_OPENING, id);
    let tongue = language(ctx);
    let mut created = Vec::new();
    for leaf in parts {
        let type_id = type_for(ctx, TypeKind::Floor, &leaf.layers, None)?;
        // The top goes down by what lies over the leaf, at both ends of a slope.
        let lowered = [
            ("top_offset", types::floor::TOP_OFFSET),
            ("end_height", types::floor::END_HEIGHT),
        ]
        .into_iter()
        .filter_map(|(name, at)| {
            let top = types::meters(&object.values, at)?;
            Some((name, at, types::length(top - leaf.depth)))
        });
        if leaf.core {
            assign(ctx, id, TypeKind::Floor, type_id)?;
            for (name, _, value) in lowered {
                ctx.txn()?.modify(id, FieldPath::new(name), Some(value))?;
            }
            continue;
        }
        let snapshot = ctx.txn()?.snapshot().clone();
        let mut values = object.values.clone();
        let name = crate::floor::next_floor_name(&snapshot, storey, &tongue);
        put(&mut values, types::floor::NAME, Some(Value::String(name)));
        for (_, at, value) in lowered {
            put(&mut values, at, Some(value));
        }
        retype(&snapshot, TypeKind::Floor, type_id, &mut values)?;
        let made = create(ctx, FLOOR, Some(storey), values)?;
        for cut in &cuts {
            create(ctx, VERTICAL_OPENING, Some(made), cut.values.clone())?;
        }
        created.push(made);
    }
    Ok(created)
}

fn split_layers(ctx: &mut Context<'_>, p: SplitLayers) -> Result<LayersSplit> {
    let snapshot = ctx.snapshot().clone();
    let given = p.objects.is_some();
    let mut ids: Vec<ObjectId> = match p.objects {
        Some(list) => list.into_iter().map(|IdParam(id)| id).collect(),
        None => ctx.selection().to_vec(),
    };
    if ids.len() > MAX_OBJECTS {
        return Err(Error::new(arc_command::error::codes::PARAMS_INVALID));
    }
    let mut seen = std::collections::BTreeSet::new();
    ids.retain(|id| seen.insert(*id));
    let mut out = LayersSplit {
        split: 0,
        created: Vec::new(),
        left: Vec::new(),
    };
    // Where the leaves lie is read before anything changes: the corners need every wall whole.
    let mut walls = Vec::new();
    let mut floors = Vec::new();
    for id in ids {
        let object = spatial::get(&snapshot, id);
        match (spatial::type_of(&snapshot, id).as_deref(), object) {
            (Some(WALL), Some(object)) => match leaves::of_wall(&snapshot, &object) {
                Some(parts) if parts.len() > 1 => walls.push((object, parts)),
                _ => out.left.push(IdParam(id)),
            },
            (Some(FLOOR), Some(object)) => match leaves::of_floor(&snapshot, &object) {
                Some(parts) if parts.len() > 1 => floors.push((object, parts)),
                _ => out.left.push(IdParam(id)),
            },
            _ if given => return Err(Error::new(codes::KIND_MISMATCH)),
            _ => {}
        }
    }
    out.split = walls.len() + floors.len();
    if out.split == 0 {
        return Err(Error::new(codes::NO_LAYERS_TO_SPLIT));
    }
    let mut all = Vec::new();
    for (object, parts) in walls {
        all.push(object.id);
        all.extend(split_wall(ctx, &object, parts)?);
    }
    for (object, parts) in floors {
        all.push(object.id);
        all.extend(split_floor(ctx, &object, parts)?);
    }
    ensure_valid_lenient(ctx)?;
    out.created = all
        .iter()
        .filter(|id| spatial::get(&snapshot, **id).is_none())
        .map(|id| IdParam(*id))
        .collect();
    ctx.set_selection_after(all);
    Ok(out)
}

/// A message identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the command of this module.
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        SPLIT_LAYERS,
        Msg {
            message_id: "ab-cmd-element-split-layers-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-element-split-layers-description",
        }
        .message_id,
        split_layers,
    ))
}
