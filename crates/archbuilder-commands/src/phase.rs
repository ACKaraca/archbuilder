//! The commands of phases ([`archbuilder_model::phase`]): `archbuilder.phase.create`, `set`,
//! `delete` and `set_current`, `archbuilder.element.set_phase` and `demolish`, and
//! `archbuilder.view.set_phase`. Each is one transaction, so one undo step.

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::{FieldPath, Value};
use archbuilder_model::phase::{self, FILTER_KEY, MAX_PHASES, PHASE_KEY, Phase, PhaseFilter};
use archbuilder_model::types::{ELEMENTS, PHASE, PLAN_VIEW, STOREY, phase as slot};
use archbuilder_model::{defaults, names, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::structure::{create, ensure_valid, language, named};
use crate::view::set_setting;

/// The identifier of the create command.
pub const PHASE_CREATE: &str = "archbuilder.phase.create";
/// The identifier of the rename and reorder command.
pub const PHASE_SET: &str = "archbuilder.phase.set";
/// The identifier of the delete command.
pub const PHASE_DELETE: &str = "archbuilder.phase.delete";
/// The identifier of the command that chooses the phase new elements are created in.
pub const PHASE_SET_CURRENT: &str = "archbuilder.phase.set_current";
/// The identifier of the command that sets the phases of elements.
pub const ELEMENT_SET_PHASE: &str = "archbuilder.element.set_phase";
/// The identifier of the demolish command.
pub const ELEMENT_DEMOLISH: &str = "archbuilder.element.demolish";
/// The identifier of the command that sets the phase and phase filter of a view.
pub const VIEW_SET_PHASE: &str = "archbuilder.view.set_phase";

/// The identifier of the command that makes the existing, demolition and new plans of storeys.
pub const PHASE_PLANS: &str = "archbuilder.phase.plans";

/// The most elements one command changes.
const MAX_ELEMENTS: usize = 100_000;

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// The phases after a phase command, in the order of work.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Phases {
    /// The phase records.
    pub phases: Vec<IdParam>,
    /// The phase new elements are created in.
    pub current: Option<IdParam>,
}

/// The elements a phase command changed.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Changed {
    /// The number of elements written.
    pub changed: usize,
}

/// Parameters of `archbuilder.phase.create`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreatePhase {
    /// The name. In a document without phases the existing work gets a phase of its own and this
    /// names the new work; absent gives the default names.
    #[serde(default)]
    #[schemars(length(max = 255))]
    pub name: Option<String>,
}

/// Parameters of `archbuilder.phase.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetPhase {
    /// The phase.
    pub phase: IdParam,
    /// The new name.
    #[serde(default)]
    #[schemars(length(max = 255))]
    pub name: Option<String>,
    /// The new place in the order of work, counted from 1.
    #[serde(default)]
    #[schemars(range(min = 1, max = 64))]
    pub position: Option<usize>,
}

/// Parameters of `archbuilder.phase.delete` and `set_current`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OnePhase {
    /// The phase.
    pub phase: IdParam,
}

/// Parameters of `archbuilder.element.set_phase`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetElementPhase {
    /// The elements; the selection when absent.
    #[serde(default)]
    pub elements: Option<Vec<IdParam>>,
    /// The phase they are built in.
    #[serde(default)]
    pub created: Option<IdParam>,
    /// The phase they are demolished in.
    #[serde(default)]
    pub demolished: Option<IdParam>,
    /// Removes the demolition.
    #[serde(default)]
    pub keep: bool,
}

/// Parameters of `archbuilder.element.demolish`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Demolish {
    /// The elements; the selection when absent.
    #[serde(default)]
    pub elements: Option<Vec<IdParam>>,
}

/// Which statuses a view shows.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FilterParam {
    /// Everything: existing halftone, demolished dashed.
    All,
    /// The finished state: existing and new.
    Complete,
    /// The state before the work of the phase.
    Existing,
    /// The demolition plan.
    Demolition,
    /// The new work alone.
    New,
    /// The new plan: existing halftone and new.
    Proposed,
}

impl From<FilterParam> for PhaseFilter {
    fn from(f: FilterParam) -> Self {
        match f {
            FilterParam::All => Self::All,
            FilterParam::Complete => Self::Complete,
            FilterParam::Existing => Self::Existing,
            FilterParam::Demolition => Self::Demolition,
            FilterParam::New => Self::New,
            FilterParam::Proposed => Self::Proposed,
        }
    }
}

/// Parameters of `archbuilder.view.set_phase`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetViewPhase {
    /// The view, or a storey for its default view.
    pub view: IdParam,
    /// The phase the view shows.
    #[serde(default)]
    pub phase: Option<IdParam>,
    /// Which statuses it shows.
    #[serde(default)]
    pub filter: Option<FilterParam>,
    /// Shows the last phase again.
    #[serde(default)]
    pub latest: bool,
}

/// Parameters of `archbuilder.phase.plans`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PhasePlans {
    /// The storeys; every storey with work of the phase when absent.
    #[serde(default)]
    pub storeys: Option<Vec<IdParam>>,
    /// The phase of the work; the one new elements are created in when absent.
    #[serde(default)]
    pub phase: Option<IdParam>,
}

/// The views `archbuilder.phase.plans` made.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PlansMade {
    /// The views, storey by storey: existing, demolition, new.
    pub views: Vec<IdParam>,
}

fn phases(ctx: &Context<'_>) -> Phases {
    let all = phase::all(ctx.snapshot());
    Phases {
        current: phase::current(ctx.snapshot()).map(IdParam),
        phases: all.into_iter().map(|p| IdParam(p.id)).collect(),
    }
}

/// The phases, and the position of `id` among them.
fn find(ctx: &Context<'_>, id: ObjectId) -> Result<(Vec<Phase>, usize)> {
    let all = phase::all(ctx.snapshot());
    let at = all
        .iter()
        .position(|p| p.id == id)
        .ok_or_else(|| Error::new(codes::PHASE_UNKNOWN))?;
    Ok((all, at))
}

fn checked_name(all: &[Phase], but: Option<ObjectId>, name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.len() > 255 {
        return Err(Error::new(codes::PHASE_NAME).with_arg("name", name.to_owned()));
    }
    if all
        .iter()
        .any(|p| Some(p.id) != but && names::same(&p.name, name))
    {
        return Err(Error::new(codes::PHASE_NAME).with_arg("name", name.to_owned()));
    }
    Ok(name.to_owned())
}

/// Writes `value` to the field `field` of `id` when it differs.
fn write(ctx: &mut Context<'_>, id: ObjectId, field: &str, value: Option<Value>) -> Result<bool> {
    let Some(key) = spatial::type_of(ctx.snapshot(), id) else {
        return Ok(false);
    };
    let (Some(at), Some(object)) = (
        phase::field_at(ctx.snapshot(), &key, field),
        spatial::get(ctx.snapshot(), id),
    ) else {
        return Ok(false);
    };
    if object.values.get(at).cloned().flatten() == value {
        return Ok(false);
    }
    ctx.txn()?.modify(id, FieldPath::new(field), value)?;
    Ok(true)
}

/// Every element that carries phases, group definition members included.
fn physical(ctx: &Context<'_>) -> Vec<ObjectId> {
    ELEMENTS
        .iter()
        .flat_map(|key| spatial::objects_raw(ctx.snapshot(), key))
        // What a model group generates or defines is only changed through the group.
        .filter(|o| archbuilder_model::group::owner_definition(ctx.snapshot(), o.id).is_none())
        .map(|o| o.id)
        .collect()
}

fn add(ctx: &mut Context<'_>, name: &str, sequence: i64) -> Result<ObjectId> {
    let project =
        spatial::project(ctx.snapshot()).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    create(
        ctx,
        PHASE,
        Some(project.id),
        vec![
            Some(named(name)),
            Some(Value::I64(sequence)),
            Some(Value::Bool(false)),
        ],
    )
}

/// Marks `id` as the only current phase.
fn make_current(ctx: &mut Context<'_>, id: ObjectId) -> Result<()> {
    for p in phase::all(ctx.snapshot()) {
        if p.current != (p.id == id) {
            ctx.txn()?.modify(
                p.id,
                FieldPath::new("current"),
                Some(Value::Bool(p.id == id)),
            )?;
        }
    }
    Ok(())
}

fn create_phase(ctx: &mut Context<'_>, p: CreatePhase) -> Result<Phases> {
    let all = phase::all(ctx.snapshot());
    let language = language(ctx);
    if all.len() >= MAX_PHASES {
        return Err(Error::new(codes::PHASE_LIMIT));
    }
    let made = if all.is_empty() {
        let [existing, new] = defaults::phases(&language);
        let name = checked_name(&all, None, p.name.as_deref().unwrap_or(new))?;
        let existing_name = if names::same(&name, existing) {
            new
        } else {
            existing
        };
        let first = add(ctx, existing_name, 1)?;
        // What is already drawn is existing work, said on every element so that a piece split
        // off it later stays existing.
        for id in physical(ctx) {
            write(ctx, id, "phase_created", Some(Value::Reference(first)))?;
        }
        add(ctx, &name, 2)?
    } else {
        let name = match &p.name {
            Some(name) => checked_name(&all, None, name)?,
            None => (all.len() + 1..)
                .map(|n| defaults::phase(&language, n))
                .find(|n| all.iter().all(|p| !names::same(&p.name, n)))
                .unwrap_or_default(),
        };
        let sequence = all.last().map_or(0, |p| p.sequence).saturating_add(1);
        add(ctx, &name, sequence)?
    };
    make_current(ctx, made)?;
    ensure_valid(ctx)?;
    Ok(phases(ctx))
}

fn set_phase(ctx: &mut Context<'_>, p: SetPhase) -> Result<Phases> {
    let (mut all, at) = find(ctx, p.phase.0)?;
    if let Some(name) = &p.name {
        let name = checked_name(&all, Some(p.phase.0), name)?;
        let object = spatial::get(ctx.snapshot(), p.phase.0)
            .ok_or_else(|| Error::new(codes::PHASE_UNKNOWN))?;
        if object.values.get(slot::NAME) != Some(&Some(Value::String(name.clone()))) {
            ctx.txn()?
                .modify(p.phase.0, FieldPath::new("name"), Some(Value::String(name)))?;
        }
    }
    if let Some(position) = p.position {
        if position == 0 || position > all.len() {
            return Err(Error::new(codes::PHASE_UNKNOWN));
        }
        let moved = all.remove(at);
        all.insert(position - 1, moved);
        for (sequence, phase) in (1..).zip(&all) {
            if phase.sequence != sequence {
                ctx.txn()?.modify(
                    phase.id,
                    FieldPath::new("sequence"),
                    Some(Value::I64(sequence)),
                )?;
            }
        }
    }
    ensure_valid(ctx)?;
    Ok(phases(ctx))
}

fn delete_phase(ctx: &mut Context<'_>, p: OnePhase) -> Result<Phases> {
    let (all, at) = find(ctx, p.phase.0)?;
    // Its work moves to the phase before it, else the one after it.
    let heir = at
        .checked_sub(1)
        .and_then(|k| all.get(k))
        .or_else(|| all.get(at + 1))
        .map(|q| q.id);
    for id in physical(ctx) {
        let Some(object) = spatial::get(ctx.snapshot(), id) else {
            continue;
        };
        let (created, demolished) = phase::own(ctx.snapshot(), &object);
        if created == Some(p.phase.0) {
            write(ctx, id, "phase_created", heir.map(Value::Reference))?;
        }
        if demolished == Some(p.phase.0) {
            write(ctx, id, "phase_demolished", heir.map(Value::Reference))?;
        }
    }
    ctx.txn()?.delete(p.phase.0)?;
    if all.get(at).is_some_and(|q| q.current)
        && let Some(heir) = heir
    {
        make_current(ctx, heir)?;
    }
    ensure_valid(ctx)?;
    Ok(phases(ctx))
}

fn set_current(ctx: &mut Context<'_>, p: OnePhase) -> Result<Phases> {
    find(ctx, p.phase.0)?;
    make_current(ctx, p.phase.0)?;
    ensure_valid(ctx)?;
    Ok(phases(ctx))
}

/// The named elements, else the selection, that carry phases; refused when there are none.
fn targets(ctx: &Context<'_>, named: Option<Vec<IdParam>>) -> Result<Vec<ObjectId>> {
    let given = named.is_some();
    let ids: Vec<ObjectId> = match named {
        Some(ids) => ids.into_iter().take(MAX_ELEMENTS).map(|i| i.0).collect(),
        None => ctx.selection().iter().copied().take(MAX_ELEMENTS).collect(),
    };
    let phased = |id: &ObjectId| {
        spatial::type_of(ctx.snapshot(), *id)
            .is_some_and(|k| phase::field_at(ctx.snapshot(), &k, "phase_created").is_some())
    };
    if given && !ids.iter().all(phased) {
        return Err(Error::new(codes::KIND_MISMATCH).with_arg("expected", "element"));
    }
    let ids: Vec<ObjectId> = ids.into_iter().filter(phased).collect();
    if ids.is_empty() {
        return Err(Error::new(codes::NOTHING_SELECTED));
    }
    Ok(ids)
}

fn set_element_phase(ctx: &mut Context<'_>, p: SetElementPhase) -> Result<Changed> {
    let ids = targets(ctx, p.elements)?;
    if phase::all(ctx.snapshot()).is_empty() {
        return Err(Error::new(codes::PHASE_UNKNOWN));
    }
    let place = |ctx: &Context<'_>, id: Option<ObjectId>| -> Result<Option<usize>> {
        id.map(|id| find(ctx, id).map(|(_, at)| at)).transpose()
    };
    let created = p.created.map(|i| i.0);
    let demolished = p.demolished.map(|i| i.0);
    let (new_from, new_to) = (place(ctx, created)?, place(ctx, demolished)?);
    let mut changed = 0;
    for id in ids {
        let Some(object) = spatial::get(ctx.snapshot(), id) else {
            continue;
        };
        let (from, to) = phase::own(ctx.snapshot(), &object);
        let from = new_from.map_or_else(|| place(ctx, from), |n| Ok(Some(n)))?;
        let to = if p.keep {
            None
        } else {
            new_to.map_or_else(|| place(ctx, to), |n| Ok(Some(n)))?
        };
        if to.is_some_and(|to| to < from.unwrap_or(0)) {
            return Err(Error::new(codes::PHASE_ORDER));
        }
        let mut wrote = false;
        if let Some(created) = created {
            wrote |= write(ctx, id, "phase_created", Some(Value::Reference(created)))?;
        }
        if p.keep {
            wrote |= write(ctx, id, "phase_demolished", None)?;
        } else if let Some(demolished) = demolished {
            wrote |= write(
                ctx,
                id,
                "phase_demolished",
                Some(Value::Reference(demolished)),
            )?;
        }
        changed += usize::from(wrote);
    }
    ensure_valid(ctx)?;
    Ok(Changed { changed })
}

fn demolish(ctx: &mut Context<'_>, p: Demolish) -> Result<Changed> {
    // The first demolition of a project makes its phases: what is drawn is existing work.
    if phase::all(ctx.snapshot()).is_empty() {
        targets(ctx, p.elements.clone())?;
        create_phase(ctx, CreatePhase::default())?;
    }
    let current = phase::current(ctx.snapshot()).ok_or_else(|| Error::new(codes::PHASE_UNKNOWN))?;
    set_element_phase(
        ctx,
        SetElementPhase {
            elements: p.elements,
            created: None,
            demolished: Some(IdParam(current)),
            keep: false,
        },
    )
}

/// The view written.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PhaseView {
    /// The view.
    pub view: IdParam,
}

fn set_view_phase(ctx: &mut Context<'_>, p: SetViewPhase) -> Result<PhaseView> {
    let mut view = p.view.0;
    if let Some(shown) = p.phase {
        find(ctx, shown.0)?;
        view = set_setting(ctx, view, PHASE_KEY, Some(&shown.0.to_string()))?;
    } else if p.latest {
        view = set_setting(ctx, view, PHASE_KEY, None)?;
    }
    if let Some(filter) = p.filter.map(PhaseFilter::from) {
        let value = (filter != PhaseFilter::default()).then(|| filter.name());
        view = set_setting(ctx, view, FILTER_KEY, value)?;
    }
    Ok(PhaseView {
        view: IdParam(view),
    })
}

/// The names of the plans of a renovation, with the filter of each.
fn plan_names(language: &str) -> [(PhaseFilter, &'static str); 3] {
    if language.starts_with("tr") {
        [
            (PhaseFilter::Existing, "Mevcut durum"),
            (PhaseFilter::Demolition, "Yıkım"),
            (PhaseFilter::Proposed, "Yeni durum"),
        ]
    } else {
        [
            (PhaseFilter::Existing, "Existing"),
            (PhaseFilter::Demolition, "Demolition"),
            (PhaseFilter::Proposed, "New work"),
        ]
    }
}

/// Whether anything on `storey` is built or demolished in `phase`.
fn has_work(ctx: &Context<'_>, storey: ObjectId, phase: ObjectId) -> bool {
    let snapshot = ctx.snapshot();
    let mut hosts = vec![storey];
    // Doors and windows stand in the walls of the storey.
    hosts.extend(spatial::walls(snapshot, storey).iter().map(|w| w.id));
    hosts.iter().any(|host| {
        ELEMENTS.iter().any(|key| {
            spatial::children(snapshot, key, *host).iter().any(|o| {
                let (created, demolished) = phase::own(snapshot, o);
                created == Some(phase) || demolished == Some(phase)
            })
        })
    })
}

fn phase_plans(ctx: &mut Context<'_>, p: PhasePlans) -> Result<PlansMade> {
    let phase = match p.phase {
        Some(id) => id.0,
        None => phase::current(ctx.snapshot()).ok_or_else(|| Error::new(codes::PHASE_UNKNOWN))?,
    };
    find(ctx, phase)?;
    let storeys: Vec<ObjectId> = match p.storeys {
        Some(ids) => ids.into_iter().map(|i| i.0).collect(),
        None => spatial::objects(ctx.snapshot(), STOREY)
            .iter()
            .map(|s| s.id)
            .filter(|s| has_work(ctx, *s, phase))
            .collect(),
    };
    if storeys.is_empty() {
        return Err(Error::new(codes::PHASE_NO_WORK));
    }
    let names = plan_names(&language(ctx));
    let mut views = Vec::new();
    for storey in storeys {
        for (filter, name) in names {
            // A plan of that name made before is set up again instead of a second one.
            let made = spatial::children(ctx.snapshot(), PLAN_VIEW, storey)
                .iter()
                .find(|v| {
                    archbuilder_model::types::text(&v.values, 0)
                        .is_some_and(|n| names::same(n, name))
                })
                .map(|v| v.id);
            let view = match made {
                Some(view) => view,
                None => {
                    crate::view::duplicate(
                        ctx,
                        crate::view::DuplicateView {
                            view: IdParam(storey),
                            name: Some(name.to_owned()),
                        },
                    )?
                    .view
                    .0
                }
            };
            set_setting(ctx, view, PHASE_KEY, Some(&phase.to_string()))?;
            set_setting(ctx, view, FILTER_KEY, Some(filter.name()))?;
            views.push(IdParam(view));
        }
    }
    ctx.set_selection_after(Vec::new());
    Ok(PlansMade { views })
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
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(spec(
        PHASE_CREATE,
        Msg {
            message_id: "ab-cmd-phase-create-label",
        },
        Msg {
            message_id: "ab-cmd-phase-create-description",
        },
        create_phase,
    ))?;
    registry.register(spec(
        PHASE_SET,
        Msg {
            message_id: "ab-cmd-phase-set-label",
        },
        Msg {
            message_id: "ab-cmd-phase-set-description",
        },
        set_phase,
    ))?;
    registry.register(spec(
        PHASE_DELETE,
        Msg {
            message_id: "ab-cmd-phase-delete-label",
        },
        Msg {
            message_id: "ab-cmd-phase-delete-description",
        },
        delete_phase,
    ))?;
    registry.register(spec(
        PHASE_SET_CURRENT,
        Msg {
            message_id: "ab-cmd-phase-set-current-label",
        },
        Msg {
            message_id: "ab-cmd-phase-set-current-description",
        },
        set_current,
    ))?;
    registry.register(spec(
        ELEMENT_SET_PHASE,
        Msg {
            message_id: "ab-cmd-element-set-phase-label",
        },
        Msg {
            message_id: "ab-cmd-element-set-phase-description",
        },
        set_element_phase,
    ))?;
    registry.register(spec(
        ELEMENT_DEMOLISH,
        Msg {
            message_id: "ab-cmd-element-demolish-label",
        },
        Msg {
            message_id: "ab-cmd-element-demolish-description",
        },
        demolish,
    ))?;
    registry.register(spec(
        VIEW_SET_PHASE,
        Msg {
            message_id: "ab-cmd-view-set-phase-label",
        },
        Msg {
            message_id: "ab-cmd-view-set-phase-description",
        },
        set_view_phase,
    ))?;
    registry.register(spec(
        PHASE_PLANS,
        Msg {
            message_id: "ab-cmd-phase-plans-label",
        },
        Msg {
            message_id: "ab-cmd-phase-plans-description",
        },
        phase_plans,
    ))
}
