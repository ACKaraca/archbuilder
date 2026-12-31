//! Elements modeled in place (AB-FAM-003): `archbuilder.in_place.finish` puts what an editing
//! session made into the project as one element of its category, and
//! `archbuilder.in_place.extract` makes the family of such an element an ordinary one for reuse.
//!
//! The session itself changes nothing: it works on a definition
//! ([`archbuilder_model::family::forming`]) of its own and gives its text here once, so that a
//! whole session is one transaction and one undo step, and a session that ends otherwise leaves the
//! document as it was.

use std::collections::BTreeMap;

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::FieldPath;
use archbuilder_model::error::codes as model_codes;
use archbuilder_model::family::def::{Category, Definition, FormFrame, Hosting, IN_PLACE};
use archbuilder_model::family::loaded::{self, Component, Loaded};
use archbuilder_model::family::package::publish;
use archbuilder_model::family::{Version, eval, forming};
use archbuilder_model::mass::Mass;
use archbuilder_model::spatial;
use archbuilder_model::types::{self, COMPONENT, MASS};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::structure::{create, ensure_valid};

/// The identifier of the command that puts the element of a session into the project.
pub const IN_PLACE_FINISH: &str = "archbuilder.in_place.finish";
/// The identifier of the command that makes the family of an element ready for reuse.
pub const IN_PLACE_EXTRACT: &str = "archbuilder.in_place.extract";

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Parameters of `archbuilder.in_place.finish`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FinishInPlace {
    /// The canonical text of the definition: its name, its category and its forms. For a new
    /// element the forms lie where they are in the project's plan, their heights above the storey;
    /// for an element there is, in the element's own frame.
    #[schemars(length(min = 1, max = 4_194_304))]
    pub text: String,
    /// The component or mass that is changed; a new element when absent.
    #[serde(default)]
    pub element: Option<IdParam>,
    /// The storey of a new element; else the storey of the selection, else the lowest storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// Whether only this element changes where others share its family: it then gets a family of
    /// its own.
    #[serde(default)]
    pub alone: bool,
}

/// What `archbuilder.in_place.finish` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct InPlaceFinished {
    /// The element.
    pub element: IdParam,
    /// The record of its family; none for a mass.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub family: Option<IdParam>,
    /// The volume, in cubic meters.
    pub volume: f64,
    /// How many elements changed.
    pub changed: usize,
}

/// Parameters of `archbuilder.in_place.extract`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtractInPlace {
    /// The component modeled in place; else the selected one.
    #[serde(default)]
    pub element: Option<IdParam>,
    /// The name of the family; the one it has when absent.
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub name: Option<String>,
}

/// What `archbuilder.in_place.extract` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct InPlaceExtracted {
    /// The record of the family.
    pub family: IdParam,
    /// Its type, for `archbuilder.component.place`.
    #[serde(rename = "type")]
    pub family_type: IdParam,
}

fn refused(reason: &str) -> Error {
    Error::new(model_codes::FAMILY_INVALID)
        .with_arg("part", "definition")
        .with_arg("reason", reason)
}

/// The definition of `text` as that of an element modeled in place, whole: with a body that is
/// left after its voids.
fn own_definition(text: &str) -> Result<(Definition, f64)> {
    let mut def = Definition::from_text(text)?;
    def.header.name = def.header.name.trim().to_owned();
    if def.header.hosting != Hosting::None || !def.header.category.in_place() {
        return Err(refused("category"));
    }
    if def.header.name.is_empty() {
        return Err(refused("name"));
    }
    def.header.flags.insert(IN_PLACE.to_owned());
    assign(&mut def);
    let solids = eval::solids(&def)?;
    if solids.is_empty() {
        return Err(refused("no_body"));
    }
    let volume = solids.iter().map(|s| s.solid.volume()).sum();
    Ok((def, volume))
}

/// Names the IFC entity of a category that has none of its own: the definition says so itself, so
/// that the export writes the element as what it is called and not without a word.
fn assign(def: &mut Definition) {
    let kind = match def.header.category {
        Category::GenericModel | Category::SpecialtyEquipment => "",
        Category::Parking
        | Category::Signage
        | Category::StructuralConnection
        | Category::TemporaryWork => def.header.category.name(),
        _ => {
            // Of an earlier category of the session.
            if def.header.ifc_entity == PROXY {
                def.header.ifc_entity.clear();
                def.header.ifc_type.clear();
            }
            return;
        }
    };
    if def.header.ifc_entity.is_empty() || def.header.ifc_entity == PROXY {
        PROXY.clone_into(&mut def.header.ifc_entity);
        def.header.ifc_type = kind.to_ascii_uppercase();
    }
}

/// The IFC entity of an element that has no other.
const PROXY: &str = "IfcBuildingElementProxy";

fn keys(def: &Definition) -> Vec<String> {
    def.forms.iter().map(|f| f.key.clone()).collect()
}

/// `name`, or it with the first number that no other family has.
fn free_name(ctx: &Context<'_>, name: &str, own: Option<&Loaded>) -> String {
    let taken = loaded::families(ctx.snapshot());
    let taken = |n: &str| {
        taken.iter().any(|f| {
            own.is_none_or(|o| o.record != f.record) && archbuilder_model::names::same(&f.name, n)
        })
    };
    if !taken(name) {
        return name.to_owned();
    }
    (2..=u32::MAX)
        .map(|n| format!("{name} {n}"))
        .find(|n| !taken(n))
        .unwrap_or_else(|| name.to_owned())
}

/// The middle of the bodies in plan.
fn middle(def: &Definition) -> Result<[f64; 2]> {
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for s in eval::solids(def)? {
        let b = s.solid.bounding_box();
        for k in 0..2 {
            lo[k] = lo[k].min(b.min()[k]);
            hi[k] = hi[k].max(b.max()[k]);
        }
    }
    Ok([f64::midpoint(lo[0], hi[0]), f64::midpoint(lo[1], hi[1])])
}

fn finish(ctx: &mut Context<'_>, p: FinishInPlace) -> Result<InPlaceFinished> {
    let (mut def, volume) = own_definition(&p.text)?;
    let Some(IdParam(id)) = p.element else {
        let storey = crate::wall::storey_for(ctx, p.storey)?.id;
        if def.header.category == Category::Mass {
            let mass = Mass::formed(def.header.name.clone(), &def, 0.0)
                .ok_or_else(|| Error::new(codes::VALUE_INVALID))?;
            let id = create(ctx, MASS, Some(storey), mass.values())?;
            ensure_valid(ctx)?;
            ctx.set_selection_after(vec![id]);
            return Ok(InPlaceFinished {
                element: IdParam(id),
                family: None,
                volume,
                changed: 1,
            });
        }
        // The element is taken at the middle of its body.
        let at = middle(&def)?;
        let all = keys(&def);
        forming::displace(&mut def, &all, &forming::shift([-at[0], -at[1], 0.0]))?;
        def.header.id = ctx.new_id();
        def.header.version = FIRST;
        def.header.name = free_name(ctx, &def.header.name, None);
        for t in &mut def.types {
            t.id = ctx.new_id();
        }
        let made = crate::in_place::put(ctx, &def, storey, at, 0.0)?;
        return Ok(InPlaceFinished {
            element: made.component,
            family: Some(made.family),
            volume,
            changed: 1,
        });
    };
    let object =
        spatial::get(ctx.snapshot(), id).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let is_mass = spatial::type_of(ctx.snapshot(), id).as_deref() == Some(MASS);
    if is_mass != (def.header.category == Category::Mass) {
        return Err(refused("category"));
    }
    let changed = if is_mass {
        let old = Mass::from_values(&object.values)
            .filter(|m| m.body.is_some())
            .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let new = Mass::formed(def.header.name.clone(), &def, old.offset)
            .ok_or_else(|| Error::new(codes::VALUE_INVALID))?;
        let values = new.values();
        for (name, at) in [
            ("name", types::mass::NAME),
            ("points", types::mass::POINTS),
            ("height", types::mass::HEIGHT),
            ("offset", types::mass::OFFSET),
            ("body", types::mass::BODY),
        ] {
            ctx.txn()?
                .modify(id, FieldPath::new(name), values[at].clone())?;
        }
        ensure_valid(ctx)?;
        1
    } else {
        let component = Component::of(&object).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        replace(ctx, &component, def, p.alone)?
    };
    ctx.set_selection_after(vec![id]);
    let family = spatial::get(ctx.txn()?.snapshot(), id)
        .and_then(|o| Component::of(&o))
        .and_then(|c| loaded::resolve(ctx.snapshot(), &c).ok())
        .map(|r| IdParam(r.family.record));
    Ok(InPlaceFinished {
        element: IdParam(id),
        family,
        volume,
        changed,
    })
}

const FIRST: Version = Version {
    major: 1,
    minor: 0,
    patch: 0,
};

/// Gives the family of `component` the definition `def`, or `component` a family of its own when
/// it is changed `alone`; how many elements changed.
fn replace(
    ctx: &mut Context<'_>,
    component: &Component,
    mut def: Definition,
    alone: bool,
) -> Result<usize> {
    let resolved = loaded::resolve(ctx.snapshot(), component)?;
    let have = resolved.family;
    if !archbuilder_model::in_place::can_be_formed(&resolved.definition) {
        return Err(refused("not_in_place"));
    }
    let users = loaded::components_of(ctx.snapshot(), have.record);
    if alone && users.len() > 1 {
        def.header.id = ctx.new_id();
        def.header.version = FIRST;
        def.header.name = free_name(ctx, &def.header.name, None);
        for t in &mut def.types {
            t.id = ctx.new_id();
        }
        let (_, ty) = crate::in_place::load(ctx, &def)?;
        ctx.txn()?.modify(
            component.id,
            FieldPath::new("family_type"),
            Some(arc_doc::Value::Reference(ty)),
        )?;
        ensure_valid(ctx)?;
        loaded::check_components(ctx.txn()?.snapshot(), Some(&[component.id]))?;
        return Ok(1);
    }
    // A family that is placed again and again stays one.
    if !archbuilder_model::in_place::is_own(&resolved.definition) {
        def.header.flags.remove(IN_PLACE);
    }
    def.header.id = have.family;
    def.header.name = free_name(ctx, &def.header.name, Some(&have));
    let v = have.version;
    let version = Version {
        minor: v.minor.saturating_add(1),
        patch: 0,
        ..v
    };
    let new = publish(&def, None, version)?;
    def.header.version = version;
    let fields = [
        "name",
        "family",
        "version",
        "category",
        "hosting",
        "checksum",
        "ifc_entity",
        "ifc_type",
        "source",
        "license",
        "text",
    ];
    for (name, value) in fields.into_iter().zip(Loaded::values(&new, &def)) {
        ctx.txn()?
            .modify(have.record, FieldPath::new(name), value)?;
    }
    // The session read the values of the type into the definition.
    ctx.txn()?
        .modify(resolved.ty.id, FieldPath::new("values"), None)?;
    ensure_valid(ctx)?;
    let ids: Vec<_> = users.iter().map(|c| c.id).collect();
    loaded::check_components(ctx.txn()?.snapshot(), Some(&ids))?;
    Ok(ids.len())
}

/// The definition an editing session of `component` begins with, in the component's own frame:
/// the values of its type are its defaults.
///
/// # Errors
/// `ab.family.invalid` for a family that cannot be formed in place, and the errors of
/// [`loaded::resolve`].
pub fn begin(snapshot: &arc_doc::Snapshot, component: &Component) -> Result<Definition> {
    let r = loaded::resolve(snapshot, component)?;
    if !archbuilder_model::in_place::can_be_formed(&r.definition) {
        return Err(refused("not_in_place"));
    }
    let mut def = r.definition.as_ref().clone();
    let own = def.types.first().map(|t| t.values.clone());
    for (key, value) in own.into_iter().flatten().chain(r.ty.values) {
        if let Some(p) = def.parameters.iter_mut().find(|p| p.key == key) {
            p.default = Some(value);
        }
    }
    for t in &mut def.types {
        t.values = BTreeMap::new();
    }
    Ok(def)
}

/// Where a component lies: the frame of its family in the project's plan, heights above the
/// storey.
#[must_use]
pub fn frame_of(snapshot: &arc_doc::Snapshot, component: &Component) -> FormFrame {
    let (s, c) = component.rotation.sin_cos();
    let m = if component.mirror { -1.0 } else { 1.0 };
    FormFrame {
        at: [
            component.origin[0],
            component.origin[1],
            archbuilder_model::family::loaded::height_above_storey(snapshot, component),
        ],
        x: [m * c, m * s, 0.0],
        y: [-s, c, 0.0],
        z: [0.0, 0.0, 1.0],
    }
}

fn extract(ctx: &mut Context<'_>, p: ExtractInPlace) -> Result<InPlaceExtracted> {
    let of = |id| {
        spatial::get(ctx.snapshot(), id)
            .filter(|_| spatial::type_of(ctx.snapshot(), id).as_deref() == Some(COMPONENT))
            .and_then(|o| Component::of(&o))
    };
    let component = match p.element {
        Some(IdParam(id)) => of(id).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?,
        None => ctx
            .selection()
            .iter()
            .find_map(|id| of(*id))
            .ok_or_else(|| Error::new(codes::NOTHING_SELECTED))?,
    };
    let r = loaded::resolve(ctx.snapshot(), &component)?;
    let mut def = r.definition.as_ref().clone();
    if !def.header.flags.remove(IN_PLACE) {
        return Err(refused("not_in_place"));
    }
    if let Some(name) = p
        .name
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
    {
        def.header.name = name;
    }
    def.header.name = free_name(ctx, &def.header.name, Some(&r.family));
    crate::family_project::commit(
        ctx,
        crate::family_project::CommitFamily {
            family: Some(r.family.record.to_string()),
            text: def.to_text()?,
            mapping: BTreeMap::new(),
            preview: false,
        },
    )?;
    Ok(InPlaceExtracted {
        family: IdParam(r.family.record),
        family_type: IdParam(r.ty.id),
    })
}

/// Registers the commands of this module.
///
/// # Errors
/// The errors of the registry.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = |m: Msg| m.message_id;
    registry.register(CommandSpec::new(
        IN_PLACE_FINISH,
        label(Msg {
            message_id: "ab-cmd-in-place-finish-label",
        }),
        label(Msg {
            message_id: "ab-cmd-in-place-finish-description",
        }),
        finish,
    ))?;
    registry.register(CommandSpec::new(
        IN_PLACE_EXTRACT,
        label(Msg {
            message_id: "ab-cmd-in-place-extract-label",
        }),
        label(Msg {
            message_id: "ab-cmd-in-place-extract-description",
        }),
        extract,
    ))
}
