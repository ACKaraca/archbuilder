//! Room separation lines, area schemes and areas.
//!
//! `archbuilder.separation.create` draws a chain of straight lines that bound rooms and areas
//! without a body. `archbuilder.area_scheme.create` names a boundary rule (`gross`, `center` or
//! `net`). `archbuilder.area.create` puts an area of a scheme at each point; the outline and size
//! come from the walls and separation lines around the point. `archbuilder.view.create_area_plan`
//! makes the plan view that shows the areas of a scheme. One call is one transaction.

use std::sync::Arc;

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use archbuilder_model::area::{self, Area, Rule, Scheme};
use archbuilder_model::mass::Mass;
use archbuilder_model::room::State;
use archbuilder_model::separation::{self, Separation};
use archbuilder_model::transform::Xform;
use archbuilder_model::types::{AREA, AREA_SCHEME, MASS, SEPARATION};
use archbuilder_model::{defaults, names, spatial, types};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::points::PointsPrompts;
use crate::structure::{create, ensure_valid, language};

/// The identifier of the create-separation command.
pub const SEPARATION_CREATE: &str = "archbuilder.separation.create";
/// The identifier of the create-area-scheme command.
pub const AREA_SCHEME_CREATE: &str = "archbuilder.area_scheme.create";
/// The identifier of the create-area command.
pub const AREA_CREATE: &str = "archbuilder.area.create";

/// The identifier of the command that makes the plan view of an area scheme.
pub const VIEW_CREATE_AREA_PLAN: &str = "archbuilder.view.create_area_plan";

/// The most points of one call.
const MAX_POINTS: usize = 1000;

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

fn finite(points: &[[f64; 2]]) -> bool {
    points
        .iter()
        .flatten()
        .all(|v| v.is_finite() && v.abs() <= types::COORDINATE_RANGE.1)
}

/// The first free default name of a separation line or an area on `storey`.
pub(crate) fn next_name(ctx: &mut Context<'_>, key: &str, storey: ObjectId) -> Result<String> {
    let tongue = language(ctx);
    let used = spatial::children(ctx.txn()?.snapshot(), key, storey);
    let taken = |name: &str| {
        used.iter()
            .any(|o| types::text(&o.values, 0).is_some_and(|n| names::same(n, name)))
    };
    let make = match key {
        SEPARATION => defaults::separation,
        MASS => defaults::mass,
        _ => defaults::area,
    };
    Ok((used.len() + 1..)
        .map(|n| make(&tongue, n))
        .find(|name| !taken(name))
        .unwrap_or_default())
}

/// Parameters of `archbuilder.separation.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateSeparation {
    /// The storey; else the storey of the selection, else the lowest storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The corner points `[x, y]` in meters; each pair of neighbors makes one line.
    pub points: Vec<[f64; 2]>,
    /// Whether a last line closes the chain.
    #[serde(default)]
    pub closed: bool,
}

/// What `archbuilder.separation.create` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SeparationCreated {
    /// The new lines, in order.
    pub separations: Vec<IdParam>,
    /// Their storey.
    pub storey: IdParam,
}

fn create_separation(ctx: &mut Context<'_>, p: CreateSeparation) -> Result<SeparationCreated> {
    let storey = crate::wall::storey_for(ctx, p.storey)?.id;
    let mut points = p.points;
    if !(2..=MAX_POINTS).contains(&points.len()) || !finite(&points) {
        return Err(invalid());
    }
    if p.closed && points.len() > 2 {
        points.push(points[0]);
    }
    let mut ids = Vec::new();
    for pair in points.windows(2) {
        let line = Separation {
            start: pair[0],
            end: pair[1],
        };
        if line.length() < separation::MIN_LENGTH {
            return Err(invalid());
        }
        let name = next_name(ctx, SEPARATION, storey)?;
        ids.push(create(ctx, SEPARATION, Some(storey), line.values(&name))?);
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(ids.clone());
    Ok(SeparationCreated {
        separations: ids.into_iter().map(IdParam).collect(),
        storey: IdParam(storey),
    })
}

/// Parameters of `archbuilder.area_scheme.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateScheme {
    /// The name, unique among the area schemes.
    pub name: String,
    /// The boundary rule: `gross` (default), `center` or `net`.
    #[serde(default)]
    pub rule: Option<String>,
}

/// What `archbuilder.area_scheme.create` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SchemeCreated {
    /// The new scheme.
    pub scheme: IdParam,
}

fn create_scheme(ctx: &mut Context<'_>, p: CreateScheme) -> Result<SchemeCreated> {
    let name = p.name.trim().to_owned();
    if name.is_empty() {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    let rule = match p.rule.as_deref() {
        None => Rule::Gross,
        Some(text) => Rule::parse(text).ok_or_else(|| Error::new(codes::VALUE_INVALID))?,
    };
    if area::schemes(ctx.snapshot())
        .iter()
        .any(|(_, s)| names::same(&s.name, &name))
    {
        return Err(Error::new(archbuilder_model::error::codes::NAME_TAKEN).with_arg("name", name));
    }
    let id = create(ctx, AREA_SCHEME, None, Scheme { name, rule }.values())?;
    ensure_valid(ctx)?;
    Ok(SchemeCreated {
        scheme: IdParam(id),
    })
}

/// The area scheme `text`: an identifier or a name.
pub(crate) fn scheme_of(snapshot: &arc_doc::Snapshot, text: &str) -> Result<(ObjectId, Scheme)> {
    area::schemes(snapshot)
        .into_iter()
        .find(|(id, s)| id.to_string() == text || names::same(&s.name, text))
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH).with_arg("expected", AREA_SCHEME))
}

/// The scheme `given` names, else the first scheme of the document, else a new gross scheme.
fn scheme_or_default(ctx: &mut Context<'_>, given: Option<&str>) -> Result<(ObjectId, Scheme)> {
    if let Some(text) = given {
        return scheme_of(ctx.snapshot(), text);
    }
    if let Some(first) = area::schemes(ctx.snapshot()).into_iter().next() {
        return Ok(first);
    }
    let scheme = Scheme {
        name: defaults::area_scheme(&language(ctx)).to_owned(),
        rule: Rule::Gross,
    };
    let id = create(ctx, AREA_SCHEME, None, scheme.values())?;
    Ok((id, scheme))
}

/// Parameters of `archbuilder.view.create_area_plan`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateAreaPlan {
    /// The area scheme, by identifier or name; the first one (a gross scheme is made when there is
    /// none) when absent.
    #[serde(default)]
    pub scheme: Option<String>,
    /// The storey; else the storey of the selection, else the lowest storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The view's name; `<scheme> - <storey>` when absent.
    #[serde(default)]
    pub name: Option<String>,
}

/// What `archbuilder.view.create_area_plan` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct AreaPlanCreated {
    /// The new plan view.
    pub view: IdParam,
    /// The scheme it shows.
    pub scheme: IdParam,
}

fn create_area_plan(ctx: &mut Context<'_>, p: CreateAreaPlan) -> Result<AreaPlanCreated> {
    let storey = crate::wall::storey_for(ctx, p.storey)?;
    let (scheme, record) = scheme_or_default(ctx, p.scheme.as_deref())?;
    let storey_name = types::text(&storey.values, 0).unwrap_or_default();
    let name = match p.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        Some(name) => name.to_owned(),
        None => format!("{} - {storey_name}", record.name),
    };
    let view = crate::view::create_default(ctx, storey.id, &name)?;
    crate::view::set_setting(ctx, view, area::VIEW_SETTING, Some(&scheme.to_string()))?;
    Ok(AreaPlanCreated {
        view: IdParam(view),
        scheme: IdParam(scheme),
    })
}

/// Parameters of `archbuilder.area.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateArea {
    /// The area scheme, by identifier or name; the first one (a gross scheme is made when there
    /// is none) when absent.
    #[serde(default)]
    pub scheme: Option<String>,
    /// The storey; else the storey of the selection, else the lowest storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The points `[x, y]` in meters, each inside a region closed by walls or separation lines.
    pub points: Vec<[f64; 2]>,
    /// The name; `Area <n>` when absent.
    #[serde(default)]
    pub name: Option<String>,
    /// What the area is used for.
    #[serde(default)]
    pub usage: Option<String>,
}

/// What `archbuilder.area.create` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct AreasCreated {
    /// The new areas, in order.
    pub areas: Vec<IdParam>,
    /// Their sizes in square meters.
    pub sizes: Vec<f64>,
}

fn create_area(ctx: &mut Context<'_>, p: CreateArea) -> Result<AreasCreated> {
    let storey = crate::wall::storey_for(ctx, p.storey)?.id;
    if p.points.is_empty() || p.points.len() > MAX_POINTS || !finite(&p.points) {
        return Err(invalid());
    }
    let (scheme, _) = scheme_or_default(ctx, p.scheme.as_deref())?;
    let text = |t: Option<String>| t.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
    let name = text(p.name);
    let usage = text(p.usage);
    let mut ids = Vec::new();
    for point in p.points {
        let record = Area {
            name: match &name {
                Some(name) => name.clone(),
                None => next_name(ctx, AREA, storey)?,
            },
            scheme,
            point,
            usage: usage.clone(),
        };
        ids.push(create(ctx, AREA, Some(storey), record.values())?);
    }
    ensure_valid(ctx)?;
    let entries = area::of_storey(ctx.txn()?.snapshot(), storey, Some(scheme));
    let mut sizes = Vec::new();
    for id in &ids {
        let entry = entries.iter().find(|e| e.id == *id);
        match entry.map(|e| e.state) {
            Some(State::Unenclosed) | None => {
                return Err(Error::new(codes::ROOM_NO_REGION));
            }
            Some(State::Redundant) => return Err(Error::new(codes::ROOM_REGION_TAKEN)),
            Some(State::Enclosed) => {}
        }
        sizes.push(entry.and_then(area::Entry::square_meters).unwrap_or(0.0));
    }
    ctx.set_selection_after(ids.clone());
    Ok(AreasCreated {
        areas: ids.into_iter().map(IdParam).collect(),
        sizes,
    })
}

/// Moves the separation lines and areas `ids` by `xf`.
pub(crate) fn move_marks(
    ctx: &mut Context<'_>,
    snapshot: &arc_doc::Snapshot,
    ids: &[ObjectId],
    xf: &Xform,
) -> Result<()> {
    for id in ids {
        let (key, object) = mark(snapshot, *id)?;
        let name = types::text(&object.values, 0).unwrap_or_default();
        let values = moved_values(&key, &object.values, name, xf)?;
        crate::circulation::write_changes(ctx, &key, &object, values)?;
    }
    Ok(())
}

/// Copies the separation lines and areas `ids`, moved by `xf`, onto `target`, else their own
/// storey.
pub(crate) fn copy_marks(
    ctx: &mut Context<'_>,
    snapshot: &arc_doc::Snapshot,
    ids: &[ObjectId],
    xf: &Xform,
    target: Option<ObjectId>,
) -> Result<Vec<ObjectId>> {
    let mut out = Vec::new();
    for id in ids {
        let (key, object) = mark(snapshot, *id)?;
        let storey = target
            .or(object.header.owner)
            .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let name = next_name(ctx, &key, storey)?;
        let values = moved_values(&key, &object.values, &name, xf)?;
        out.push(create(ctx, &key, Some(storey), values)?);
    }
    Ok(out)
}

fn mark(snapshot: &arc_doc::Snapshot, id: ObjectId) -> Result<(String, Arc<arc_doc::Object>)> {
    spatial::type_of(snapshot, id)
        .zip(spatial::get(snapshot, id))
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))
}

/// The stored values of the mark `values` of the kind `key`, moved by `xf`.
pub(crate) fn moved_values(
    key: &str,
    values: &[Option<arc_doc::Value>],
    name: &str,
    xf: &Xform,
) -> Result<Vec<Option<arc_doc::Value>>> {
    let bad = || Error::new(codes::KIND_MISMATCH);
    if key == MASS {
        let mass = Mass::from_values(values).ok_or_else(bad)?;
        let mut moved = mass.moved(xf, name).values();
        // A copy stays in the design option.
        if let Some(slot) = moved.get_mut(archbuilder_model::types::mass::OPTION) {
            *slot = values
                .get(archbuilder_model::types::mass::OPTION)
                .cloned()
                .flatten();
        }
        Ok(moved)
    } else if key == SEPARATION {
        let line = Separation::from_values(values).ok_or_else(bad)?;
        Ok(line.moved(xf).values(name))
    } else {
        let area = Area::from_values(values).ok_or_else(bad)?;
        let area = Area {
            name: name.to_owned(),
            ..area.moved(xf)
        };
        Ok(area.values())
    }
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            SEPARATION_CREATE,
            Msg {
                message_id: "ab-cmd-separation-create-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-separation-create-description",
            }
            .message_id,
            create_separation,
        )
        .with_prompt(Arc::new(PointsPrompts {
            first: Msg {
                message_id: "ab-prompt-separation-first",
            }
            .message_id,
            next: Msg {
                message_id: "ab-prompt-separation-next",
            }
            .message_id,
            least: 2,
            keep: &["storey"],
            shapes: true,
        })),
    )?;
    registry.register(CommandSpec::new(
        AREA_SCHEME_CREATE,
        Msg {
            message_id: "ab-cmd-area-scheme-create-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-area-scheme-create-description",
        }
        .message_id,
        create_scheme,
    ))?;
    registry.register(
        CommandSpec::new(
            AREA_CREATE,
            Msg {
                message_id: "ab-cmd-area-create-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-area-create-description",
            }
            .message_id,
            create_area,
        )
        .with_prompt(Arc::new(PointsPrompts {
            first: Msg {
                message_id: "ab-prompt-area-first",
            }
            .message_id,
            next: Msg {
                message_id: "ab-prompt-area-next",
            }
            .message_id,
            least: 1,
            keep: &["storey", "scheme"],
            shapes: false,
        })),
    )?;
    registry.register(CommandSpec::new(
        VIEW_CREATE_AREA_PLAN,
        Msg {
            message_id: "ab-cmd-area-plan-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-area-plan-description",
        }
        .message_id,
        create_area_plan,
    ))
}
