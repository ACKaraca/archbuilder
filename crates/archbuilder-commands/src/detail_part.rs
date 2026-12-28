//! The detail components of the project ([`archbuilder_model::detail_part`]):
//! `archbuilder.detail.keep_component` makes or changes one from detail items,
//! `archbuilder.detail.delete_component` takes one away. `archbuilder.detail.follow` lets detail
//! items go along with an element of the model.

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::{FieldPath, Value};
use archbuilder_model::annotation::{self as model, Anchor, Annotation, Kind, Role};
use archbuilder_model::detail_part::{self as parts, Part};
use archbuilder_model::detail_set;
use archbuilder_model::spatial;
use archbuilder_model::types::ANNOTATION;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::run::project;
use crate::structure::{ensure_valid, expect};

/// The identifier of the command that makes or changes a detail component.
pub const COMPONENT_KEEP: &str = "archbuilder.detail.keep_component";
/// The identifier of the command that deletes a detail component.
pub const COMPONENT_DELETE: &str = "archbuilder.detail.delete_component";
/// The identifier of the command that lets detail items go along with an element.
pub const DETAIL_FOLLOW: &str = "archbuilder.detail.follow";

/// The detail items that can go along with an element.
pub const FOLLOWING: [Kind; 7] = [
    Kind::Text,
    Kind::Line,
    Kind::Region,
    Kind::Mask,
    Kind::Insulation,
    Kind::BreakLine,
    Kind::Component,
];

/// Parameters of `archbuilder.detail.keep_component`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KeepComponent {
    /// The name. The component that has it changes, in every place it stands.
    #[schemars(length(min = 1, max = 100))]
    pub name: String,
    /// The lines, regions, masks and components it is made of; else the selection.
    #[serde(default)]
    #[schemars(length(max = 2000))]
    pub annotations: Vec<IdParam>,
}

/// What `archbuilder.detail.keep_component` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ComponentKept {
    /// The shape that `archbuilder.detail.component` places.
    pub shape: String,
    /// How many places of it there are.
    pub places: usize,
}

/// Parameters of `archbuilder.detail.delete_component`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteComponent {
    /// The name.
    pub name: String,
}

/// Parameters of `archbuilder.detail.follow`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Follow {
    /// The detail items; else those selected.
    #[serde(default)]
    #[schemars(length(max = 2000))]
    pub annotations: Vec<IdParam>,
    /// The element; else the one selected beside them.
    #[serde(default)]
    pub element: Option<IdParam>,
    /// `false` lets them stay where they are from now on.
    #[serde(default)]
    pub follow: Option<bool>,
}

/// What `archbuilder.detail.follow` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Following {
    /// The detail items.
    pub annotations: Vec<IdParam>,
}

/// The components of the project after a change.
fn store(ctx: &mut Context<'_>, mut all: Vec<Part>) -> Result<()> {
    all.sort_by(|a, b| a.name.cmp(&b.name));
    let text = serde_json::to_string(&all)
        .ok()
        .filter(|t| parts::sound(&all) && t.len() as u64 <= parts::MAX_BYTES)
        .ok_or_else(|| Error::new(arc_command::error::codes::PARAMS_INVALID))?;
    let id = project(ctx.snapshot())?;
    let value = (!all.is_empty()).then_some(Value::String(text));
    ctx.txn()?
        .modify(id, FieldPath::new("detail_parts"), value)?;
    ensure_valid(ctx)
}

fn chosen(ctx: &Context<'_>, given: Vec<IdParam>) -> Vec<ObjectId> {
    if given.is_empty() {
        ctx.selection().to_vec()
    } else {
        given.into_iter().map(|IdParam(id)| id).collect()
    }
}

fn keep(ctx: &mut Context<'_>, p: KeepComponent) -> Result<ComponentKept> {
    let ids = chosen(ctx, p.annotations);
    let items = detail_set::copied(ctx.snapshot(), &ids);
    let part = Part::of(ctx.snapshot(), &p.name, &items)
        .ok_or_else(|| Error::new(codes::DETAIL_PART_EMPTY))?;
    let mut all = parts::all(ctx.snapshot());
    let shape = parts::key_of(&part.name);
    let old = all.iter().position(|o| o.name == part.name);
    // The places keep their scale when the height of the component changes.
    if let Some(grown) = old
        .and_then(|k| all.get(k))
        .map(|o| part.size() / o.size())
        .filter(|g| g.is_finite() && (g - 1.0).abs() > 1.0e-9)
    {
        for object in spatial::objects(ctx.snapshot(), ANNOTATION) {
            let Some(a) = Annotation::from_values(&object.values) else {
                continue;
            };
            if a.kind == Kind::Component && a.text.as_deref() == Some(&shape) {
                let (least, most) = archbuilder_model::detail_shape::SIZE_RANGE;
                let size = (a.offset * grown).clamp(least, most);
                ctx.txn()?.modify(
                    object.id,
                    FieldPath::new("offset"),
                    Some(archbuilder_model::types::length(size)),
                )?;
            }
        }
    }
    match old.and_then(|k| all.get_mut(k)) {
        Some(old) => *old = part,
        None => all.push(part),
    }
    store(ctx, all)?;
    Ok(ComponentKept {
        places: parts::used(ctx.snapshot(), &shape),
        shape,
    })
}

fn delete(ctx: &mut Context<'_>, p: DeleteComponent) -> Result<ComponentKept> {
    let shape = parts::key_of(&p.name);
    let places = parts::used(ctx.snapshot(), &shape);
    if places > 0 {
        return Err(Error::new(codes::DETAIL_PART_USED).with_arg("count", places.to_string()));
    }
    let mut all = parts::all(ctx.snapshot());
    let before = all.len();
    all.retain(|o| o.name != p.name);
    if all.len() == before {
        return Err(Error::new(codes::DETAIL_PART_NOT_FOUND));
    }
    store(ctx, all)?;
    Ok(ComponentKept { shape, places })
}

fn follow(ctx: &mut Context<'_>, p: Follow) -> Result<Following> {
    let ids = chosen(ctx, p.annotations);
    let snapshot = ctx.snapshot().clone();
    let is_note = |id: &ObjectId| spatial::type_of(&snapshot, *id).as_deref() == Some(ANNOTATION);
    let element = if p.follow == Some(false) {
        None
    } else {
        let id = match p.element {
            Some(IdParam(id)) => id,
            None => ctx
                .selection()
                .iter()
                .copied()
                .find(|id| !is_note(id))
                .ok_or_else(|| Error::new(codes::NOTHING_SELECTED))?,
        };
        Some(id)
    };
    let mut made = Vec::new();
    for id in ids.into_iter().filter(is_note) {
        let object = expect(&snapshot, id, ANNOTATION)?;
        let Some(mut a) = Annotation::from_values(&object.values) else {
            continue;
        };
        // One that is on elements already stays on them.
        if !FOLLOWING.contains(&a.kind) || a.anchors.iter().any(|n| n.role != Role::Free) {
            continue;
        }
        if let Some(element) = element {
            let stands = object
                .header
                .owner
                .is_some_and(|view| model::stand(&snapshot, view, element).is_some());
            if !stands {
                return Err(Error::new(codes::KIND_MISMATCH));
            }
        }
        // A note without a leader has no point yet.
        if a.anchors.is_empty() {
            a.anchors.extend(a.position.map(Anchor::free));
        }
        for n in &mut a.anchors {
            n.object = element;
        }
        let list = Value::List(a.anchors.iter().map(Anchor::value).collect());
        ctx.txn()?
            .modify(id, FieldPath::new("anchors"), Some(list))?;
        made.push(IdParam(id));
    }
    if made.is_empty() {
        return Err(Error::new(codes::NOTHING_SELECTED));
    }
    ensure_valid(ctx)?;
    Ok(Following { annotations: made })
}

/// A message identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        COMPONENT_KEEP,
        Msg {
            message_id: "ab-cmd-detail-keep-component-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-detail-keep-component-description",
        }
        .message_id,
        keep,
    ))?;
    registry.register(CommandSpec::new(
        COMPONENT_DELETE,
        Msg {
            message_id: "ab-cmd-detail-delete-component-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-detail-delete-component-description",
        }
        .message_id,
        delete,
    ))?;
    registry.register(CommandSpec::new(
        DETAIL_FOLLOW,
        Msg {
            message_id: "ab-cmd-detail-follow-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-detail-follow-description",
        }
        .message_id,
        follow,
    ))
}
