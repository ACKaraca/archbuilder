//! `archbuilder.design_option.*`: option sets, their options, the option being edited and shown,
//! and accepting the primary option.

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::{FieldPath, Value};
use archbuilder_model::design_option::{self as options, FIELD};
use archbuilder_model::spatial;
use archbuilder_model::types::{self, OPTION, OPTION_SET, design_option as field, option_set};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;

/// Creates an option set with its primary option.
pub const SET_CREATE: &str = "archbuilder.design_option.create_set";
/// Adds an option to a set.
pub const CREATE: &str = "archbuilder.design_option.create";
/// Renames a set or an option.
pub const RENAME: &str = "archbuilder.design_option.rename";
/// Shows an option in the model.
pub const SHOW: &str = "archbuilder.design_option.show";
/// Shows an option in one view, whatever the model shows.
pub const SHOW_IN_VIEW: &str = "archbuilder.design_option.show_in_view";
/// Chooses where new elements go.
pub const EDIT: &str = "archbuilder.design_option.edit";
/// Moves elements into an option or the main model.
pub const ASSIGN: &str = "archbuilder.design_option.assign";
/// Makes an option the primary one of its set.
pub const MAKE_PRIMARY: &str = "archbuilder.design_option.make_primary";
/// Merges the primary option into the model and removes the set and its other options.
pub const ACCEPT: &str = "archbuilder.design_option.accept";
/// Deletes an option that is not primary, with its elements.
pub const DELETE: &str = "archbuilder.design_option.delete";

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Parameters of `create_set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateSet {
    /// The name of the set; else `Option Set <n>`.
    #[serde(default)]
    pub name: Option<String>,
}

/// Parameters of `create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateOption {
    /// The set.
    pub set: IdParam,
    /// The name; else `Option <n>`.
    #[serde(default)]
    pub name: Option<String>,
    /// The option whose elements the new one gets copies of.
    #[serde(default)]
    pub copy_of: Option<IdParam>,
}

/// Parameters of `show_in_view`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShowInView {
    /// The plan, section, elevation or 3D view.
    pub view: IdParam,
    /// The set.
    pub set: IdParam,
    /// The option of the set the view shows; the one the model shows when absent.
    #[serde(default)]
    pub option: Option<IdParam>,
}

/// Parameters of `rename`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Rename {
    /// The set or option.
    pub target: IdParam,
    /// The new name.
    pub name: String,
}

/// Parameters naming one option.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OptionRef {
    /// The option.
    pub option: IdParam,
}

/// Parameters of `edit`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    /// The option to edit; the main model when absent.
    #[serde(default)]
    pub option: Option<IdParam>,
}

/// Parameters of `assign`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Assign {
    /// The option; the main model when absent.
    #[serde(default)]
    pub option: Option<IdParam>,
    /// The elements; the selection when absent.
    #[serde(default)]
    pub elements: Option<Vec<IdParam>>,
}

/// Parameters of `accept`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetRef {
    /// The set.
    pub set: IdParam,
}

/// What an option command made or changed.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Changed {
    /// The set.
    pub set: Option<IdParam>,
    /// The option.
    pub option: Option<IdParam>,
    /// The elements changed or deleted.
    pub elements: usize,
}

fn changed(set: Option<ObjectId>, option: Option<ObjectId>, elements: usize) -> Changed {
    Changed {
        set: set.map(IdParam),
        option: option.map(IdParam),
        elements,
    }
}

fn record_of(
    ctx: &Context<'_>,
    id: ObjectId,
    key: &str,
) -> Result<std::sync::Arc<arc_doc::Object>> {
    spatial::get(ctx.snapshot(), id)
        .filter(|_| spatial::type_of(ctx.snapshot(), id).as_deref() == Some(key))
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))
}

fn name_or(given: Option<String>, fallback: String) -> String {
    given
        .map(|n| n.trim().chars().take(100).collect::<String>())
        .filter(|n| !n.is_empty())
        .unwrap_or(fallback)
}

pub(crate) fn write(
    ctx: &mut Context<'_>,
    id: ObjectId,
    name: &str,
    value: Option<Value>,
) -> Result<()> {
    ctx.txn()?.modify(id, FieldPath::new(name), value)
}

fn new_option(
    ctx: &mut Context<'_>,
    set: ObjectId,
    name: String,
    primary: bool,
) -> Result<ObjectId> {
    let project = spatial::project(ctx.snapshot())
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?
        .id;
    let mut values = vec![None; field::EDITING + 1];
    values[field::NAME] = Some(Value::String(name));
    values[field::SET] = Some(Value::Reference(set));
    values[field::PRIMARY] = Some(Value::Bool(primary));
    values[field::EDITING] = Some(Value::Bool(false));
    crate::structure::create(ctx, OPTION, Some(project), values)
}

pub(crate) fn create_set(ctx: &mut Context<'_>, p: CreateSet) -> Result<Changed> {
    ctx.checkpoint()?;
    let project = spatial::project(ctx.snapshot())
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?
        .id;
    let n = options::sets(ctx.snapshot()).len() + 1;
    let mut values = vec![None; option_set::SHOWN + 1];
    values[option_set::NAME] = Some(Value::String(name_or(p.name, format!("Option Set {n}"))));
    let set = crate::structure::create(ctx, OPTION_SET, Some(project), values)?;
    let option = new_option(ctx, set, "Option 1".to_owned(), true)?;
    Ok(changed(Some(set), Some(option), 0))
}

pub(crate) fn create_option(ctx: &mut Context<'_>, p: CreateOption) -> Result<Changed> {
    ctx.checkpoint()?;
    let set = record_of(ctx, p.set.0, OPTION_SET)?.id;
    let n = options::of_set(ctx.snapshot(), set).len() + 1;
    let option = new_option(ctx, set, name_or(p.name, format!("Option {n}")), false)?;
    let mut count = 0;
    if let Some(IdParam(from)) = p.copy_of {
        if options::set_of(record_of(ctx, from, OPTION)?.as_ref()) != Some(set) {
            return Err(Error::new(codes::KIND_MISMATCH));
        }
        count = copy_elements(ctx, from, option)?;
    }
    Ok(changed(Some(set), Some(option), count))
}

/// Puts copies of the elements of the option `from` into `to`, in the same places. A hosted part
/// goes with its host; a railing on a stair and other kinds that are not copied stay out.
fn copy_elements(ctx: &mut Context<'_>, from: ObjectId, to: ObjectId) -> Result<usize> {
    let named: Vec<IdParam> = members(ctx, &[from])
        .into_iter()
        .filter(|id| {
            spatial::type_of(ctx.snapshot(), *id).is_some_and(|k| crate::modify::takes(&k))
        })
        .map(IdParam)
        .collect();
    if named.is_empty() {
        return Ok(0);
    }
    let mut set = crate::modify::gather(ctx, Some(named))?;
    set.option = Some((from, to));
    let still = archbuilder_model::transform::Xform::Translate([0.0, 0.0]);
    let made = crate::modify::copy_set(ctx, &set, &still, None)?;
    Ok(made.created.len())
}

/// Puts those of `made` that are in the option `from` into `to`.
pub(crate) fn retag(
    ctx: &mut Context<'_>,
    made: &[ObjectId],
    from: ObjectId,
    to: ObjectId,
) -> Result<()> {
    for id in made {
        let snapshot = ctx.txn()?.snapshot().clone();
        let named = spatial::get(&snapshot, *id).and_then(|o| options::own(&snapshot, &o));
        if named == Some(from) {
            write(ctx, *id, FIELD, Some(Value::Reference(to)))?;
        }
    }
    Ok(())
}

/// Chooses which option of a set one view shows.
fn show_in_view(ctx: &mut Context<'_>, p: ShowInView) -> Result<Changed> {
    ctx.checkpoint()?;
    let set = record_of(ctx, p.set.0, OPTION_SET)?.id;
    let snapshot = ctx.snapshot();
    let mut chosen = options::of_view(snapshot, p.view.0);
    chosen.retain(|id| spatial::get(snapshot, *id).and_then(|o| options::set_of(&o)) != Some(set));
    if let Some(IdParam(option)) = p.option {
        if options::set_of(record_of(ctx, option, OPTION)?.as_ref()) != Some(set) {
            return Err(Error::new(codes::KIND_MISMATCH));
        }
        chosen.push(option);
    }
    let text: Vec<String> = chosen.iter().map(ToString::to_string).collect();
    let text = text.join(",");
    let value = (!text.is_empty()).then_some(text.as_str());
    crate::view::set_setting(ctx, p.view.0, options::VIEW_KEY, value)?;
    Ok(changed(Some(set), p.option.map(|o| o.0), 0))
}

pub(crate) fn rename(ctx: &mut Context<'_>, p: Rename) -> Result<Changed> {
    ctx.checkpoint()?;
    let id = p.target.0;
    let kind = spatial::type_of(ctx.snapshot(), id);
    if !matches!(kind.as_deref(), Some(OPTION | OPTION_SET)) {
        return Err(Error::new(codes::KIND_MISMATCH));
    }
    let name = name_or(Some(p.name), String::new());
    if name.is_empty() {
        return Err(Error::new(codes::KIND_MISMATCH));
    }
    write(ctx, id, "name", Some(Value::String(name)))?;
    Ok(changed(None, Some(id), 0))
}

fn show_option(ctx: &mut Context<'_>, option: ObjectId) -> Result<ObjectId> {
    let record = record_of(ctx, option, OPTION)?;
    let set = options::set_of(&record).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    write(ctx, set, "shown", Some(Value::Reference(option)))?;
    Ok(set)
}

fn set_editing(ctx: &mut Context<'_>, option: Option<ObjectId>) -> Result<()> {
    for o in spatial::objects_raw(ctx.snapshot(), OPTION) {
        let on = Some(o.id) == option;
        let was = matches!(o.values.get(field::EDITING), Some(Some(Value::Bool(true))));
        if on != was {
            write(ctx, o.id, "editing", Some(Value::Bool(on)))?;
        }
    }
    Ok(())
}

fn show(ctx: &mut Context<'_>, p: OptionRef) -> Result<Changed> {
    ctx.checkpoint()?;
    let set = show_option(ctx, p.option.0)?;
    // What is edited stays visible: showing another option of the set stops editing.
    if let Some(edited) = options::editing(ctx.snapshot()) {
        let of = spatial::get(ctx.snapshot(), edited).and_then(|o| options::set_of(&o));
        if of == Some(set) && edited != p.option.0 {
            set_editing(ctx, None)?;
        }
    }
    Ok(changed(Some(set), Some(p.option.0), 0))
}

fn edit(ctx: &mut Context<'_>, p: Edit) -> Result<Changed> {
    ctx.checkpoint()?;
    let option = p.option.map(|o| o.0);
    let set = option.map(|o| show_option(ctx, o)).transpose()?;
    set_editing(ctx, option)?;
    Ok(changed(set, option, 0))
}

fn assign(ctx: &mut Context<'_>, p: Assign) -> Result<Changed> {
    ctx.checkpoint()?;
    let option = p.option.map(|o| o.0);
    let set = option
        .map(|o| record_of(ctx, o, OPTION).map(|r| options::set_of(&r)))
        .transpose()?
        .flatten();
    let elements = p.elements.map_or_else(
        || ctx.selection().to_vec(),
        |l| l.into_iter().map(|i| i.0).collect(),
    );
    let mut count = 0;
    for id in elements {
        let kind = spatial::type_of(ctx.snapshot(), id);
        if kind.is_some_and(|k| options::slot(ctx.snapshot(), &k).is_some()) {
            write(ctx, id, FIELD, option.map(Value::Reference))?;
            count += 1;
        }
    }
    if count == 0 {
        return Err(Error::new(codes::KIND_MISMATCH));
    }
    crate::structure::ensure_valid(ctx)?;
    Ok(changed(set, option, count))
}

fn make_primary(ctx: &mut Context<'_>, p: OptionRef) -> Result<Changed> {
    ctx.checkpoint()?;
    let record = record_of(ctx, p.option.0, OPTION)?;
    let set = options::set_of(&record).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    for o in options::of_set(ctx.snapshot(), set) {
        let on = o.id == record.id;
        if on != options::is_primary(&o) {
            write(ctx, o.id, "primary", Some(Value::Bool(on)))?;
        }
    }
    Ok(changed(Some(set), Some(record.id), 0))
}

/// The elements that name one of `of`, hosted parts first.
fn members(ctx: &Context<'_>, of: &[ObjectId]) -> Vec<ObjectId> {
    let snapshot = ctx.snapshot();
    let named: Vec<ObjectId> = options::hosts()
        .flat_map(|k| spatial::objects_raw(snapshot, k))
        .filter(|o| options::own(snapshot, o).is_some_and(|id| of.contains(&id)))
        .map(|o| o.id)
        .collect();
    let mut all: Vec<ObjectId> = [types::DOOR, types::WINDOW, types::FAMILY_INSERT]
        .iter()
        .flat_map(|k| spatial::objects_raw(snapshot, k))
        .filter(|o| o.header.owner.is_some_and(|h| named.contains(&h)) && !named.contains(&o.id))
        .map(|o| o.id)
        .collect();
    all.extend(named);
    all
}

fn remove(ctx: &mut Context<'_>, ids: &[ObjectId]) -> Result<()> {
    for &id in ids {
        ctx.txn()?.delete(id)?;
    }
    Ok(())
}

fn accept(ctx: &mut Context<'_>, p: SetRef) -> Result<Changed> {
    ctx.checkpoint()?;
    let set = record_of(ctx, p.set.0, OPTION_SET)?.id;
    let all = options::of_set(ctx.snapshot(), set);
    let (kept, gone): (Vec<_>, Vec<_>) = all.iter().partition(|o| options::is_primary(o));
    let gone: Vec<ObjectId> = gone.iter().map(|o| o.id).collect();
    let kept: Vec<ObjectId> = kept.iter().map(|o| o.id).collect();
    let dropped = members(ctx, &gone);
    // The primary option's elements join the main model before its record goes.
    let joining: Vec<ObjectId> = members(ctx, &kept)
        .into_iter()
        .filter(|id| !dropped.contains(id))
        .collect();
    let mut count = dropped.len();
    remove(ctx, &dropped)?;
    for id in joining {
        let Some(object) = spatial::get(ctx.snapshot(), id) else {
            continue;
        };
        if options::own(ctx.snapshot(), &object).is_some() {
            write(ctx, id, FIELD, None)?;
            count += 1;
        }
    }
    write(ctx, set, "shown", None)?;
    remove(ctx, &gone)?;
    remove(ctx, &kept)?;
    remove(ctx, &[set])?;
    crate::structure::ensure_valid(ctx)?;
    Ok(changed(None, None, count))
}

fn delete(ctx: &mut Context<'_>, p: OptionRef) -> Result<Changed> {
    ctx.checkpoint()?;
    let record = record_of(ctx, p.option.0, OPTION)?;
    if options::is_primary(&record) {
        return Err(Error::new(codes::OPTION_PRIMARY));
    }
    let set = options::set_of(&record);
    let dropped = members(ctx, &[record.id]);
    remove(ctx, &dropped)?;
    if let Some(set) = set {
        let shown = spatial::get(ctx.snapshot(), set)
            .and_then(|s| s.values.get(option_set::SHOWN).cloned().flatten());
        if shown == Some(Value::Reference(record.id)) {
            write(ctx, set, "shown", None)?;
        }
    }
    remove(ctx, &[record.id])?;
    crate::structure::ensure_valid(ctx)?;
    Ok(changed(set, None, dropped.len()))
}

fn spec<P, R>(
    id: &str,
    label: Msg,
    description: Msg,
    run: fn(&mut Context<'_>, P) -> Result<R>,
) -> CommandSpec
where
    P: serde::de::DeserializeOwned + JsonSchema + 'static,
    R: Serialize + JsonSchema + 'static,
{
    CommandSpec::new(id, label.message_id, description.message_id, run)
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
#[allow(clippy::too_many_lines, reason = "one step after the other")]
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(spec(
        SET_CREATE,
        Msg {
            message_id: "ab-cmd-option-create-set-label",
        },
        Msg {
            message_id: "ab-cmd-option-create-set-description",
        },
        create_set,
    ))?;
    registry.register(spec(
        CREATE,
        Msg {
            message_id: "ab-cmd-option-create-label",
        },
        Msg {
            message_id: "ab-cmd-option-create-description",
        },
        create_option,
    ))?;
    registry.register(spec(
        RENAME,
        Msg {
            message_id: "ab-cmd-option-rename-label",
        },
        Msg {
            message_id: "ab-cmd-option-rename-description",
        },
        rename,
    ))?;
    registry.register(spec(
        SHOW,
        Msg {
            message_id: "ab-cmd-option-show-label",
        },
        Msg {
            message_id: "ab-cmd-option-show-description",
        },
        show,
    ))?;
    registry.register(spec(
        SHOW_IN_VIEW,
        Msg {
            message_id: "ab-cmd-option-show-in-view-label",
        },
        Msg {
            message_id: "ab-cmd-option-show-in-view-description",
        },
        show_in_view,
    ))?;
    registry.register(spec(
        EDIT,
        Msg {
            message_id: "ab-cmd-option-edit-label",
        },
        Msg {
            message_id: "ab-cmd-option-edit-description",
        },
        edit,
    ))?;
    registry.register(spec(
        ASSIGN,
        Msg {
            message_id: "ab-cmd-option-assign-label",
        },
        Msg {
            message_id: "ab-cmd-option-assign-description",
        },
        assign,
    ))?;
    registry.register(spec(
        MAKE_PRIMARY,
        Msg {
            message_id: "ab-cmd-option-primary-label",
        },
        Msg {
            message_id: "ab-cmd-option-primary-description",
        },
        make_primary,
    ))?;
    registry.register(spec(
        ACCEPT,
        Msg {
            message_id: "ab-cmd-option-accept-label",
        },
        Msg {
            message_id: "ab-cmd-option-accept-description",
        },
        accept,
    ))?;
    registry.register(spec(
        DELETE,
        Msg {
            message_id: "ab-cmd-option-delete-label",
        },
        Msg {
            message_id: "ab-cmd-option-delete-description",
        },
        delete,
    ))?;
    Ok(())
}
