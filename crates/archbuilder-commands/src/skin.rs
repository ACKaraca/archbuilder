//! `archbuilder.skin.set`: glass on a roof, a vault or a dome, and a cladding in front of a wall
//! ([`archbuilder_model::skin`]). Both are the grid of a curtain wall type laid over the element;
//! the command stores the type (and the distance of a cladding) or takes them away.

use arc_base::{Dimension, Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use arc_doc::{FieldPath, Value};
use archbuilder_model::curtain::{
    CurtainType, GridRule, Justify, MullionSpec, PanelKind, Priority, Profile, RuleKind, is_curtain,
};
use archbuilder_model::element_type::{self as et, TypeKind};
use archbuilder_model::types::{self, WALL};
use archbuilder_model::{names, skin, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::element_type::{create_curtain_type, resolve, skin_type_name};
use crate::error::codes;
use crate::structure::ensure_valid;

/// The identifier of the command.
pub const SKIN_SET: &str = "archbuilder.skin.set";
/// The most elements of one call.
const MAX_OBJECTS: usize = 10_000;

/// The kind of element a call is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Only {
    /// Walls, which get a cladding.
    Walls,
    /// Roofs, vaults and domes, which become glass.
    Roofs,
}

/// Parameters of `archbuilder.skin.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetSkin {
    /// The walls, roofs, vaults and domes; else the selected ones.
    #[serde(default)]
    pub objects: Option<Vec<IdParam>>,
    /// The curtain wall type to lay on them: its identifier or name. Absent, the type an element
    /// has already, else the standard one for its kind, which is made when it is missing.
    #[serde(default, rename = "type")]
    #[schemars(length(max = 256))]
    pub curtain_type: Option<String>,
    /// `walls` or `roofs`: leaves the other kind in the selection as it is.
    #[serde(default)]
    pub only: Option<Only>,
    /// The distance of the panels of a cladding from the wall; 6 cm when never given.
    #[serde(default)]
    pub gap: Option<QuantityParam>,
    /// Takes the glass or the cladding away.
    #[serde(default)]
    pub remove: bool,
}

/// What `archbuilder.skin.set` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SkinSet {
    /// The elements that were changed.
    pub changed: Vec<IdParam>,
}

/// The standard type of a cladding (`wall`) or of a glass roof.
fn standard(wall: bool) -> CurtainType {
    let rule = |value: f64| GridRule {
        kind: RuleKind::MaxSpacing,
        value,
        justify: Justify::Start,
        offset: 0.0,
        angle: 0.0,
    };
    let bar = |width: f64, depth: f64| MullionSpec {
        profile: Profile::Rectangular,
        width,
        depth,
    };
    let (panel, thickness, grid, bar) = if wall {
        (PanelKind::Solid, 0.012, (1.2, 0.6), bar(0.06, 0.05))
    } else {
        (PanelKind::Glazed, 0.024, (1.0, 1.5), bar(0.05, 0.12))
    };
    CurtainType {
        vertical: rule(grid.0),
        horizontal: rule(grid.1),
        panel,
        panel_thickness: thickness,
        material: if wall { "Fiber cement" } else { "Glass" }.to_owned(),
        interior: bar,
        border: bar,
        corner: bar,
        priority: Priority::Vertical,
    }
}

/// The standard type of the kind in the document, made when no curtain wall type has its name.
fn standard_type(ctx: &mut Context<'_>, wall: bool) -> Result<ObjectId> {
    let name = skin_type_name(ctx, wall);
    let found = et::of_kind(ctx.txn()?.snapshot(), TypeKind::Wall)
        .into_iter()
        .find(|t| names::same(et::name(t), &name) && CurtainType::from_values(&t.values).is_some());
    match found {
        Some(t) => Ok(t.id),
        None => create_curtain_type(ctx, &standard(wall), Some(&name)),
    }
}

fn set_skin(ctx: &mut Context<'_>, p: SetSkin) -> Result<SkinSet> {
    let snapshot = ctx.snapshot().clone();
    let given = p.objects.is_some();
    let mut ids: Vec<ObjectId> = match p.objects {
        Some(list) => list.into_iter().map(|IdParam(id)| id).collect(),
        None => ctx.selection().to_vec(),
    };
    if ids.len() > MAX_OBJECTS {
        return Err(Error::new(arc_command::error::codes::PARAMS_INVALID));
    }
    ids.sort_unstable();
    ids.dedup();
    let gap = p
        .gap
        .map(|g| ctx.quantity(&g, Dimension::LENGTH).map(|q| q.value()))
        .transpose()?;
    let named = match &p.curtain_type {
        Some(text) if !p.remove => {
            let id = resolve(&snapshot, TypeKind::Wall, text)?;
            let curtain = spatial::get(&snapshot, id)
                .is_some_and(|t| CurtainType::from_values(&t.values).is_some());
            if !curtain {
                return Err(Error::new(codes::TYPE_UNKNOWN).with_arg("name", text.clone()));
            }
            Some(id)
        }
        _ => None,
    };
    let mut changed = Vec::new();
    for id in ids {
        let object = spatial::get(&snapshot, id);
        let key = spatial::type_of(&snapshot, id).unwrap_or_default();
        let Some(object) = object.filter(|_| skin::field(&key).is_some()) else {
            if given {
                return Err(Error::new(codes::KIND_MISMATCH));
            }
            continue;
        };
        let wall = key == WALL;
        // A curtain wall has its own panels.
        if p.only.is_some_and(|o| (o == Only::Walls) != wall)
            || wall && is_curtain(&snapshot, &object)
        {
            continue;
        }
        let own = skin::type_id(&snapshot, &object);
        let ty = match (p.remove, named, own) {
            (true, _, None) => continue,
            (true, ..) => None,
            (_, Some(id), _) | (_, None, Some(id)) => Some(id),
            (_, None, None) => Some(standard_type(ctx, wall)?),
        };
        let txn = ctx.txn()?;
        txn.modify(id, FieldPath::new("skin"), ty.map(Value::Reference))?;
        if wall && (p.remove || gap.is_some()) {
            let gap = gap.filter(|_| !p.remove).map(types::length);
            txn.modify(id, FieldPath::new("skin_gap"), gap)?;
        }
        changed.push(IdParam(id));
    }
    if changed.is_empty() {
        return Err(Error::new(codes::NOTHING_TO_SKIN));
    }
    ensure_valid(ctx)?;
    Ok(SkinSet { changed })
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
        SKIN_SET,
        Msg {
            message_id: "ab-cmd-skin-set-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-skin-set-description",
        }
        .message_id,
        set_skin,
    ))
}
