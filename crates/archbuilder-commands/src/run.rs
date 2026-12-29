//! Ducts, pipes, cable trays and conduits, their types and the systems they belong to.
//!
//! - `archbuilder.duct.create`, `archbuilder.pipe.create`, `archbuilder.tray.create` and
//!   `archbuilder.conduit.create`: one run along `points`, each `[x, y]` (at `elevation` above the
//!   storey's level) or `[x, y, z]`; a point that rises straight up makes a riser. The prompts take
//!   points until Enter; the keyword `elevation` changes the height, which puts a riser there.
//! - `archbuilder.run.slope`: falls a run by a percentage toward its start or its end.
//! - `archbuilder.run.move_point`: what the drag handles run.
//! - `archbuilder.run.share_hangers`: hangs runs beside each other on channels they share.
//! - `archbuilder.system.create`, `assign` and `delete`: a named system of one class.
//! - `archbuilder.run_type.define`: a material and roughness runs refer to.

use std::sync::Arc;

use arc_base::{Error, ObjectId, Result};
use arc_command::prompt::{
    Accept, KeywordOption, PointDims, Prompt, PromptInput, PromptMachine, PromptState, Step,
};
use arc_command::{
    CommandSpec, Context, IdParam, Permission, QuantityParam, Registry, UndoBehavior,
};
use arc_doc::{FieldPath, Snapshot, Value};
use archbuilder_model::family::loaded;
use archbuilder_model::floor::{Floor, Vertex};
use archbuilder_model::network::{self, FittingKind, Issue, Network};
use archbuilder_model::penetrations::{self, Penetration};
use archbuilder_model::phase;
use archbuilder_model::run::{self, Class, Domain, Run, RunType, Shape};
use archbuilder_model::transform::Xform;
use archbuilder_model::types::{self, PROJECT, RUN, RUN_TYPE, SYSTEM};
use archbuilder_model::{defaults, names, spatial};
use archbuilder_model::{fabrication, hanger};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

use crate::structure::{create, ensure_valid, language};

/// The identifier of the create-duct command.
pub const DUCT_CREATE: &str = "archbuilder.duct.create";
/// The identifier of the create-pipe command.
pub const PIPE_CREATE: &str = "archbuilder.pipe.create";
/// The identifier of the create-cable-tray command.
pub const TRAY_CREATE: &str = "archbuilder.tray.create";
/// The identifier of the create-conduit command.
pub const CONDUIT_CREATE: &str = "archbuilder.conduit.create";
/// The identifier of the command that slopes a run.
pub const RUN_SLOPE: &str = "archbuilder.run.slope";
/// The identifier of the command that moves one point of a run.
pub const RUN_MOVE_POINT: &str = "archbuilder.run.move_point";
/// The identifier of the create-system command.
pub const SYSTEM_CREATE: &str = "archbuilder.system.create";
/// The identifier of the command that puts runs in a system.
pub const SYSTEM_ASSIGN: &str = "archbuilder.system.assign";
/// The identifier of the delete-system command.
pub const SYSTEM_DELETE: &str = "archbuilder.system.delete";
/// The identifier of the command that checks what the services connect.
pub const SYSTEM_CHECK: &str = "archbuilder.system.check";
/// How near in plan a first or last point is to take a connector's place.
const SNAP: f64 = 0.2;
/// The identifier of the define-run-type command.
pub const RUN_TYPE_DEFINE: &str = "archbuilder.run_type.define";

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

fn kind_mismatch() -> Error {
    Error::new(crate::error::codes::KIND_MISMATCH)
}

/// The record of kind `key` that `text` names (an identifier, else a name).
pub(crate) fn named(snapshot: &Snapshot, key: &str, text: &str) -> Result<ObjectId> {
    spatial::objects(snapshot, key)
        .into_iter()
        .find(|o| {
            o.id.to_string() == text.trim()
                || types::text(&o.values, 0).is_some_and(|n| names::same(n, text))
        })
        .map(|o| o.id)
        .ok_or_else(invalid)
}

/// The project of the document: what owns systems and types.
///
/// # Errors
/// `cmd.params_invalid` for a document without a project.
pub fn project(snapshot: &Snapshot) -> Result<ObjectId> {
    spatial::objects(snapshot, PROJECT)
        .first()
        .map(|p| p.id)
        .ok_or_else(invalid)
}

/// The first name `make` gives that no record of `key` has.
pub(crate) fn free_name(
    snapshot: &Snapshot,
    key: &str,
    owner: Option<ObjectId>,
    make: impl Fn(usize) -> String,
) -> String {
    let used: std::collections::HashSet<String> = spatial::objects(snapshot, key)
        .iter()
        .filter(|o| owner.is_none() || o.header.owner == owner)
        .filter_map(|o| types::text(&o.values, 0).map(names::fold))
        .collect();
    (1..=used.len() + 1)
        .map(make)
        .find(|name| !used.contains(&names::fold(name)))
        .unwrap_or_default()
}

fn meters(ctx: &Context<'_>, param: Option<&QuantityParam>, default: f64) -> Result<f64> {
    param.map_or(Ok(default), |p| crate::length(ctx, p).map(|q| q.value()))
}

/// Parameters of the run create commands, lengths in meters.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateRun {
    /// The storey; else the storey of the selection, else the lowest.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The points of the centerline, each `[x, y]` or `[x, y, z]` with z above the level.
    pub points: Vec<Vec<f64>>,
    /// The height above the level of the points without their own; 2.5 to 2.8 m by domain.
    #[serde(default)]
    pub elevation: Option<QuantityParam>,
    /// `rect`, `round`, `oval` (ducts), `rect` or `ladder` (trays); the domain's first without it.
    #[serde(default)]
    pub shape: Option<String>,
    /// The width of a section that is not round.
    #[serde(default)]
    pub width: Option<QuantityParam>,
    /// The height of a section that is not round.
    #[serde(default)]
    pub height: Option<QuantityParam>,
    /// The diameter of a round section.
    #[serde(default)]
    pub diameter: Option<QuantityParam>,
    /// The insulation thickness; none without it.
    #[serde(default)]
    pub insulation: Option<QuantityParam>,
    /// The lining thickness inside; none without it.
    #[serde(default)]
    pub lining: Option<QuantityParam>,
    /// The system, by identifier or name.
    #[serde(default)]
    pub system: Option<String>,
    /// The run type, by identifier or name.
    #[serde(default)]
    pub run_type: Option<String>,
    /// The spacing of hangers; none without it.
    #[serde(default)]
    pub hanger_spacing: Option<QuantityParam>,
    /// The name; else the first free `Duct <n>` (by domain) of the storey.
    #[serde(default)]
    pub name: Option<String>,
}

/// What the run create commands return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RunCreated {
    /// The new run.
    pub run: IdParam,
    /// Its storey.
    pub storey: IdParam,
    /// The length along the centerline, in meters.
    pub length: f64,
    /// The bends between the segments.
    pub bends: usize,
}

fn path_of(points: &[Vec<f64>], z: f64) -> Result<Vec<[f64; 3]>> {
    if points.len() > run::MAX_POINTS {
        return Err(invalid());
    }
    let path = points
        .iter()
        .map(|p| match p[..] {
            [x, y] => Ok([x, y, z]),
            [x, y, z] => Ok([x, y, z]),
            _ => Err(invalid()),
        })
        .collect::<Result<Vec<_>>>()?;
    if !path.iter().flatten().all(|v| v.is_finite()) {
        return Err(invalid());
    }
    Ok(run::simplified(&path))
}

pub(crate) fn create_run(
    ctx: &mut Context<'_>,
    p: CreateRun,
    domain: Domain,
) -> Result<RunCreated> {
    let storey = crate::wall::storey_for(ctx, p.storey)?.id;
    let z = meters(ctx, p.elevation.as_ref(), domain.default_z())?;
    let (width, height, diameter) = domain.default_size();
    let shape = match p.shape.as_deref() {
        Some(text) => Shape::parse(text).ok_or_else(invalid)?,
        None => domain.shapes().first().copied().unwrap_or_default(),
    };
    let system = p
        .system
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| named(ctx.snapshot(), SYSTEM, s))
        .transpose()?;
    let run_type = p
        .run_type
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| named(ctx.snapshot(), RUN_TYPE, s))
        .transpose()?;
    let storey_z = spatial::get(ctx.snapshot(), storey)
        .map_or(0.0, |s| spatial::storey_elevation(ctx.snapshot(), &s));
    if p.points.len() > run::MAX_POINTS {
        return Err(invalid());
    }
    let points = snap_ends(ctx.snapshot(), domain, system, &p.points, z, storey_z);
    let new = Run {
        domain,
        shape,
        path: path_of(&points, z)?,
        width: meters(ctx, p.width.as_ref(), width)?,
        height: meters(ctx, p.height.as_ref(), height)?,
        diameter: meters(ctx, p.diameter.as_ref(), diameter)?,
        insulation: meters(ctx, p.insulation.as_ref(), 0.0)?,
        lining: meters(ctx, p.lining.as_ref(), 0.0)?,
        system,
        run_type,
        hanger_spacing: meters(ctx, p.hanger_spacing.as_ref(), 0.0)?,
        hanger_group: None,
    };
    if !new.sizes_ok() {
        return Err(Error::new(archbuilder_model::error::codes::RUN_INVALID));
    }
    let name = match p.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        Some(name) => name.to_owned(),
        None => {
            let tongue = language(ctx);
            free_name(ctx.snapshot(), RUN, Some(storey), |n| {
                defaults::run(&tongue, domain, n)
            })
        }
    };
    let id = create(ctx, RUN, Some(storey), new.values(&name))?;
    ensure_valid(ctx)?;
    ctx.set_selection_after(vec![id]);
    Ok(RunCreated {
        run: IdParam(id),
        storey: IdParam(storey),
        length: new.length(),
        bends: new.path.len().saturating_sub(2),
    })
}

/// Parameters of `archbuilder.run.slope`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SlopeRun {
    /// The run; else the one selected.
    #[serde(default)]
    pub run: Option<IdParam>,
    /// The fall in percent of the horizontal length, 0 to 100.
    pub percent: f64,
    /// Which end lies lower: `end` (default) or `start`.
    #[serde(default)]
    pub toward: Option<String>,
}

/// The result of a command that changed a run.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RunChanged {
    /// The run.
    pub run: IdParam,
    /// Its length afterwards, in meters.
    pub length: f64,
}

/// The run `given` names, else the one selected run.
pub(crate) fn run_of(ctx: &Context<'_>, given: Option<IdParam>) -> Result<(ObjectId, Run)> {
    let id = match given {
        Some(IdParam(id)) => id,
        None => ctx
            .selection()
            .iter()
            .copied()
            .find(|id| spatial::type_of(ctx.snapshot(), *id).as_deref() == Some(RUN))
            .ok_or_else(invalid)?,
    };
    if spatial::type_of(ctx.snapshot(), id).as_deref() != Some(RUN) {
        return Err(kind_mismatch());
    }
    let run = spatial::get(ctx.snapshot(), id)
        .and_then(|o| Run::from_values(&o.values))
        .ok_or_else(kind_mismatch)?;
    Ok((id, run))
}

fn set_path(ctx: &mut Context<'_>, id: ObjectId, run: &Run) -> Result<RunChanged> {
    if !run.sizes_ok() {
        return Err(Error::new(archbuilder_model::error::codes::RUN_INVALID));
    }
    ctx.txn()?
        .modify(id, FieldPath::new("path"), Some(Run::path_value(&run.path)))?;
    ensure_valid(ctx)?;
    Ok(RunChanged {
        run: IdParam(id),
        length: run.length(),
    })
}

/// `path` falling `slope` (rise over run) from its higher end toward the `toward_end` end; risers
/// keep their height.
fn sloped(path: &[[f64; 3]], slope: f64, toward_end: bool) -> Vec<[f64; 3]> {
    let mut out = path.to_vec();
    if !toward_end {
        out.reverse();
    }
    for i in 1..out.len() {
        let (a, b) = (out[i - 1], out[i]);
        let along = (b[0] - a[0]).hypot(b[1] - a[1]);
        // The heights as authored give the rise of a riser; a sloped or level segment falls anew.
        if along > 1.0e-4 {
            out[i][2] = a[2] - slope * along;
        } else {
            let original = |k: usize| {
                if toward_end {
                    path[k]
                } else {
                    path[path.len() - 1 - k]
                }
            };
            out[i][2] = a[2] + original(i)[2] - original(i - 1)[2];
        }
    }
    if !toward_end {
        out.reverse();
    }
    out
}

fn slope(ctx: &mut Context<'_>, p: SlopeRun) -> Result<RunChanged> {
    let (id, mut run) = run_of(ctx, p.run)?;
    if !(p.percent.is_finite() && (0.0..=100.0).contains(&p.percent)) {
        return Err(invalid());
    }
    let toward_end = match p.toward.as_deref() {
        None | Some("end") => true,
        Some("start") => false,
        Some(_) => return Err(invalid()),
    };
    run.path = sloped(&run.path, p.percent / 100.0, toward_end);
    set_path(ctx, id, &run)
}

/// Parameters of `archbuilder.run.move_point`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MoveRunPoint {
    /// The run; else the one selected.
    #[serde(default)]
    pub run: Option<IdParam>,
    /// Which point of the path, from 0.
    pub index: usize,
    /// The new position `[x, y]`, or `[x, y, z]` with the height above the level.
    pub to: Vec<f64>,
}

fn move_point(ctx: &mut Context<'_>, p: MoveRunPoint) -> Result<RunChanged> {
    let (id, mut run) = run_of(ctx, p.run)?;
    let Some(point) = run.path.get(p.index).copied() else {
        return Err(invalid());
    };
    let to = match p.to[..] {
        [x, y] => [x, y, point[2]],
        [x, y, z] => [x, y, z],
        _ => return Err(invalid()),
    };
    // A riser's two ends stay over each other.
    let other = [p.index.wrapping_sub(1), p.index + 1];
    for k in other {
        if let Some(q) = run.path.get_mut(k)
            && (q[0] - point[0]).hypot(q[1] - point[1]) <= 1.0e-4
        {
            q[0] = to[0];
            q[1] = to[1];
        }
    }
    run.path[p.index] = to;
    set_path(ctx, id, &run)
}

/// Parameters of `archbuilder.system.create`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateSystem {
    /// The class: supply, return, exhaust, outside, cold_water, hot_water, circulation,
    /// heating_supply, heating_return, chilled_supply, chilled_return, soil, rain, vent, gas,
    /// fire, power, lighting, data or fire_alarm. Without it the first selected run decides:
    /// supply air for a duct, cold water for a pipe, power for a tray or conduit.
    #[serde(default)]
    pub class: Option<String>,
    /// The name; else the class and the first free number.
    #[serde(default)]
    pub name: Option<String>,
    /// Runs to put in it.
    #[serde(default)]
    pub objects: Option<Vec<IdParam>>,
}

/// What the system commands return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SystemResult {
    /// The system, absent when runs were taken out of theirs.
    pub system: Option<IdParam>,
    /// The runs changed.
    pub runs: usize,
}

pub(crate) fn create_system(ctx: &mut Context<'_>, p: CreateSystem) -> Result<SystemResult> {
    let snapshot = ctx.snapshot();
    let selected: Vec<ObjectId> = ctx
        .selection()
        .iter()
        .copied()
        .filter(|id| spatial::type_of(snapshot, *id).as_deref() == Some(RUN))
        .collect();
    let class = match p.class.as_deref() {
        Some(class) => Class::parse(class).ok_or_else(invalid)?,
        None => match selected
            .first()
            .and_then(|id| spatial::get(snapshot, *id))
            .and_then(|o| Run::from_values(&o.values))
            .map(|r| r.domain)
        {
            Some(Domain::Pipe) => Class::ColdWater,
            Some(Domain::Tray | Domain::Conduit) => Class::Power,
            _ => Class::Supply,
        },
    };
    let owner = project(ctx.snapshot())?;
    let name = match p.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        Some(name) => name.to_owned(),
        None => {
            let tongue = language(ctx);
            free_name(ctx.snapshot(), SYSTEM, None, |n| {
                defaults::system(&tongue, class, n)
            })
        }
    };
    let id = create(
        ctx,
        SYSTEM,
        Some(owner),
        vec![Some(Value::String(name)), Some(Value::Enum(class.code()))],
    )?;
    let runs = match p.objects {
        Some(list) => assign(ctx, Some(id), list.into_iter().map(|i| i.0).collect())?,
        None if selected.is_empty() => 0,
        None => assign(ctx, Some(id), selected)?,
    };
    ensure_valid(ctx)?;
    Ok(SystemResult {
        system: Some(IdParam(id)),
        runs,
    })
}

fn assign(ctx: &mut Context<'_>, system: Option<ObjectId>, ids: Vec<ObjectId>) -> Result<usize> {
    let mut count = 0;
    for id in ids.into_iter().take(crate::modify::MAX_OBJECTS) {
        if spatial::type_of(ctx.txn()?.snapshot(), id).as_deref() != Some(RUN) {
            continue;
        }
        ctx.txn()?
            .modify(id, FieldPath::new("system"), system.map(Value::Reference))?;
        count += 1;
    }
    Ok(count)
}

/// Parameters of `archbuilder.system.assign`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AssignSystem {
    /// The system, by identifier or name; without it the runs leave their system.
    #[serde(default)]
    pub system: Option<String>,
    /// The runs; else the selection.
    #[serde(default)]
    pub objects: Option<Vec<IdParam>>,
}

fn assign_system(ctx: &mut Context<'_>, p: AssignSystem) -> Result<SystemResult> {
    let system = p
        .system
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| named(ctx.snapshot(), SYSTEM, s))
        .transpose()?;
    let ids = match p.objects {
        Some(list) => list.into_iter().map(|i| i.0).collect(),
        None => ctx.selection().to_vec(),
    };
    let runs = assign(ctx, system, ids)?;
    if runs == 0 {
        return Err(Error::new(crate::error::codes::NOTHING_SELECTED));
    }
    ensure_valid(ctx)?;
    Ok(SystemResult {
        system: system.map(IdParam),
        runs,
    })
}

/// Parameters of `archbuilder.system.delete`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteSystem {
    /// The system, by identifier or name.
    pub system: String,
}

fn delete_system(ctx: &mut Context<'_>, p: DeleteSystem) -> Result<SystemResult> {
    let id = named(ctx.snapshot(), SYSTEM, &p.system)?;
    let members: Vec<ObjectId> = spatial::objects(ctx.snapshot(), RUN)
        .iter()
        .filter(|o| Run::from_values(&o.values).is_some_and(|r| r.system == Some(id)))
        .map(|o| o.id)
        .collect();
    let runs = assign(ctx, None, members)?;
    ctx.txn()?.delete(id)?;
    ensure_valid(ctx)?;
    Ok(SystemResult { system: None, runs })
}

/// Moves the runs `ids` under `xf`: the plan positions of their paths, the heights kept.
pub(crate) fn move_runs(
    ctx: &mut Context<'_>,
    snapshot: &Snapshot,
    ids: &[ObjectId],
    xf: &Xform,
) -> Result<()> {
    for id in ids {
        let run = spatial::get(snapshot, *id)
            .and_then(|o| Run::from_values(&o.values))
            .ok_or_else(kind_mismatch)?
            .moved(xf);
        ctx.txn()?.modify(
            *id,
            FieldPath::new("path"),
            Some(Run::path_value(&run.path)),
        )?;
    }
    Ok(())
}

/// Copies of the runs `ids` under `xf`, in `target` or their own storeys, with new names.
pub(crate) fn copy_runs(
    ctx: &mut Context<'_>,
    snapshot: &Snapshot,
    ids: &[ObjectId],
    xf: &Xform,
    target: Option<ObjectId>,
) -> Result<Vec<ObjectId>> {
    let mut out = Vec::new();
    for id in ids {
        let object = spatial::get(snapshot, *id).ok_or_else(kind_mismatch)?;
        let storey = target.or(object.header.owner).ok_or_else(kind_mismatch)?;
        out.push(add_copy(ctx, &object.values, xf, storey)?);
    }
    Ok(out)
}

/// A new run on `storey` from the field values of another, moved by `xf`.
pub(crate) fn add_copy(
    ctx: &mut Context<'_>,
    values: &[Option<Value>],
    xf: &Xform,
    storey: ObjectId,
) -> Result<ObjectId> {
    let mut new = Run::from_values(values)
        .ok_or_else(kind_mismatch)?
        .moved(xf);
    // A system or type of another document is not here.
    let seen = ctx.txn()?.snapshot().clone();
    new.system = new.system.filter(|s| spatial::get(&seen, *s).is_some());
    new.run_type = new.run_type.filter(|s| spatial::get(&seen, *s).is_some());
    let tongue = language(ctx);
    let name = free_name(&seen, RUN, Some(storey), |n| {
        defaults::run(&tongue, new.domain, n)
    });
    let mut out = new.values(&name);
    // Project parameter values go with the copy.
    out.extend(values.iter().skip(out.len()).cloned());
    create(ctx, RUN, Some(storey), out)
}

/// Parameters of `archbuilder.run_type.define`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DefineRunType {
    /// The type to edit, by identifier or name; a new type is made without it.
    #[serde(default, rename = "type")]
    pub type_ref: Option<String>,
    /// The name.
    #[serde(default)]
    pub name: Option<String>,
    /// `duct`, `pipe`, `tray` or `conduit`; needed for a new type.
    #[serde(default)]
    pub domain: Option<String>,
    /// The material.
    #[serde(default)]
    pub material: Option<String>,
    /// The roughness of the inside, in meters.
    #[serde(default)]
    pub roughness: Option<QuantityParam>,
    /// The bend radius as a multiple of the size.
    #[serde(default)]
    pub elbow_factor: Option<f64>,
}

/// What `archbuilder.run_type.define` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RunTypeDefined {
    /// The type.
    #[serde(rename = "type")]
    pub type_id: IdParam,
}

fn define_run_type(ctx: &mut Context<'_>, p: DefineRunType) -> Result<RunTypeDefined> {
    let existing = p
        .type_ref
        .as_deref()
        .map(|t| named(ctx.snapshot(), RUN_TYPE, t))
        .transpose()?;
    let (old, old_name) = match existing {
        Some(id) => {
            let object = spatial::get(ctx.snapshot(), id).ok_or_else(invalid)?;
            (
                RunType::of(&object).ok_or_else(invalid)?,
                types::text(&object.values, 0).map(str::to_owned),
            )
        }
        None => (
            RunType {
                domain: p
                    .domain
                    .as_deref()
                    .and_then(Domain::parse)
                    .ok_or_else(invalid)?,
                material: String::new(),
                roughness: 0.000_15,
                elbow_factor: 1.0,
            },
            None,
        ),
    };
    let domain = match p.domain.as_deref() {
        Some(text) => Domain::parse(text).ok_or_else(invalid)?,
        None => old.domain,
    };
    let roughness = meters(ctx, p.roughness.as_ref(), old.roughness)?;
    let factor = p.elbow_factor.unwrap_or(old.elbow_factor);
    let material = p.material.clone().unwrap_or(old.material);
    let name = p
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
        .or(old_name)
        .unwrap_or_else(|| {
            if material.is_empty() {
                domain.name().to_owned()
            } else {
                material.clone()
            }
        });
    let values = vec![
        Some(Value::String(name)),
        Some(Value::Enum(domain.code())),
        Some(Value::String(material)),
        Some(types::length(roughness)),
        Some(Value::F64(factor)),
    ];
    let id = match existing {
        Some(id) => {
            for (field, value) in ["name", "domain", "material", "roughness", "elbow_factor"]
                .into_iter()
                .zip(values)
            {
                ctx.txn()?.modify(id, FieldPath::new(field), value)?;
            }
            id
        }
        None => {
            let owner = project(ctx.snapshot())?;
            create(ctx, RUN_TYPE, Some(owner), values)?
        }
    };
    ensure_valid(ctx)?;
    Ok(RunTypeDefined {
        type_id: IdParam(id),
    })
}

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

const PROMPT_FIRST: Msg = Msg {
    message_id: "ab-prompt-run-first",
};
const PROMPT_NEXT: Msg = Msg {
    message_id: "ab-prompt-run-next",
};
const PROMPT_ELEVATION: Msg = Msg {
    message_id: "ab-prompt-run-elevation",
};
const KEY_DONE: Msg = Msg {
    message_id: "ab-keyword-run-done",
};
const KEY_ELEVATION: Msg = Msg {
    message_id: "ab-keyword-run-elevation",
};

/// The prompts of the run create commands: points until Enter; the keyword `elevation` asks a
/// new height, which puts a riser at the last point.
#[derive(Debug)]
pub struct RunPrompts(pub Domain);

impl PromptMachine for RunPrompts {
    fn next(&self, state: &PromptState<'_>) -> Result<Step> {
        let mut z = state
            .preset
            .get("elevation")
            .and_then(Json::as_f64)
            .unwrap_or_else(|| self.0.default_z());
        let mut points: Vec<[f64; 3]> = Vec::new();
        let mut asking = false;
        for answer in state.answers {
            match &answer.input {
                PromptInput::Point(p) => points.push([p.x, p.y, z]),
                PromptInput::Keyword(k) if k == "elevation" => asking = true,
                PromptInput::Distance(d) => {
                    z = *d;
                    asking = false;
                    if let Some(last) = points.last().copied() {
                        points.push([last[0], last[1], z]);
                    }
                }
                PromptInput::Keyword(k) if k == "done" && points.len() >= 2 => {
                    let mut params = Map::new();
                    params.insert(
                        "points".into(),
                        Json::Array(points.iter().map(|p| Json::from(p.to_vec())).collect()),
                    );
                    for key in [
                        "storey",
                        "shape",
                        "width",
                        "height",
                        "diameter",
                        "insulation",
                        "system",
                        "run_type",
                    ] {
                        if let Some(v) = state.preset.get(key) {
                            params.insert(key.into(), v.clone());
                        }
                    }
                    return Ok(Step::Done(params));
                }
                _ => {}
            }
        }
        let key = state.answers.len();
        if asking {
            return Ok(Step::Ask(
                Prompt::new(
                    format!("elevation-{key}"),
                    PROMPT_ELEVATION.message_id,
                    Accept::Distance {
                        min: Some(run::Z_RANGE.0),
                        max: Some(run::Z_RANGE.1),
                    },
                )
                .with_default(PromptInput::Distance(z)),
            ));
        }
        let message = if points.is_empty() {
            PROMPT_FIRST.message_id
        } else {
            PROMPT_NEXT.message_id
        };
        let mut keywords =
            vec![KeywordOption::new("elevation", KEY_ELEVATION.message_id).with_shortcut('e')];
        if points.len() >= 2 {
            keywords.push(KeywordOption::new("done", KEY_DONE.message_id).with_shortcut('d'));
        }
        let mut prompt = Prompt::new(
            format!("point-{key}"),
            message,
            Accept::Point {
                dims: PointDims::Two,
            },
        )
        .with_arg("elevation", format!("{z}"))
        .or(Accept::keywords(keywords));
        if points.len() >= 2 {
            prompt = prompt.with_default(PromptInput::Keyword("done".to_owned()));
        }
        Ok(Step::Ask(prompt))
    }

    fn check(&self, state: &PromptState<'_>, _: &Prompt, input: &PromptInput) -> Result<()> {
        let last = state.answers.iter().rev().find_map(|a| match &a.input {
            PromptInput::Point(p) => Some(p),
            _ => None,
        });
        if let (PromptInput::Point(p), Some(last)) = (input, last)
            && (p.x - last.x).hypot(p.y - last.y) < run::MIN_SEGMENT
        {
            return Err(invalid());
        }
        Ok(())
    }
}

fn register_create(
    registry: &mut Registry,
    id: &'static str,
    label: Msg,
    description: Msg,
    domain: Domain,
) -> Result<()> {
    registry.register(
        CommandSpec::new(
            id,
            label.message_id,
            description.message_id,
            move |ctx: &mut Context<'_>, p: CreateRun| create_run(ctx, p, domain),
        )
        .with_prompt(Arc::new(RunPrompts(domain))),
    )
}

/// Parameters of `archbuilder.system.check`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckSystems {}

/// One thing the check found.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Found {
    /// `open_end`, `unassigned` or `class_conflict`.
    pub issue: String,
    /// The run or component it is on.
    pub element: IdParam,
}

/// What `archbuilder.system.check` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SystemsChecked {
    /// Run ends and duct or pipe connectors with nothing on them.
    pub open_ends: usize,
    /// Runs in no system.
    pub unassigned: usize,
    /// Joined parts of different system classes.
    pub class_conflicts: usize,
    /// The derived bends.
    pub elbows: usize,
    /// The derived tees.
    pub tees: usize,
    /// The derived size transitions.
    pub transitions: usize,
    /// The sets of elements joined to each other.
    pub connected_sets: usize,
    /// Everything found.
    pub issues: Vec<Found>,
}

fn check_systems(snapshot: &Snapshot) -> SystemsChecked {
    let network = Network::of(snapshot);
    let issues = network.check();
    let count = |kind: Issue| issues.iter().filter(|(i, _)| *i == kind).count();
    let fittings = |kind: FittingKind| network.fittings.iter().filter(|f| f.kind == kind).count();
    SystemsChecked {
        open_ends: count(Issue::OpenEnd),
        unassigned: count(Issue::Unassigned),
        class_conflicts: count(Issue::ClassConflict),
        elbows: fittings(FittingKind::Elbow),
        tees: fittings(FittingKind::Tee),
        transitions: fittings(FittingKind::Transition),
        connected_sets: network.connected().len(),
        issues: issues
            .into_iter()
            .map(|(issue, element)| Found {
                issue: issue.name().to_owned(),
                element: IdParam(element),
            })
            .collect(),
    }
}

/// Puts a first or last point given in plan on the connector there, rising from the run's height.
fn snap_ends(
    snapshot: &Snapshot,
    domain: Domain,
    system: Option<ObjectId>,
    points: &[Vec<f64>],
    z: f64,
    storey_z: f64,
) -> Vec<Vec<f64>> {
    // Only a point given in plan is put on a connector, and reading every connector of a building
    // takes long.
    if [points.first(), points.last()]
        .iter()
        .all(|p| p.is_none_or(|p| p.len() != 2))
    {
        return points.to_vec();
    }
    let class = system
        .and_then(|id| spatial::get(snapshot, id))
        .and_then(|o| run::System::of(&o))
        .map(|s| s.class.name());
    let connectors: Vec<_> = network::equipment(snapshot)
        .into_iter()
        .flat_map(|(_, c, _)| c)
        .filter(|c| c.domain == network::connector_domain(domain))
        .filter(|c| c.class.is_empty() || class.is_none_or(|k| k == c.class))
        .collect();
    let mut out: Vec<Vec<f64>> = Vec::with_capacity(points.len() + 2);
    for (i, p) in points.iter().enumerate() {
        let end = i == 0 || i + 1 == points.len();
        let near = |c: &loaded::Connector| match p[..] {
            [x, y] => (c.point[0] - x).hypot(c.point[1] - y),
            _ => f64::INFINITY,
        };
        let found = connectors
            .iter()
            .filter(|c| end && near(c) <= SNAP)
            .min_by(|a, b| near(a).total_cmp(&near(b)));
        match found {
            Some(c) => {
                let at = |z: f64| vec![c.point[0], c.point[1], z];
                let own = at(c.point[2] - storey_z);
                if i == 0 {
                    out.push(own);
                    out.push(at(z));
                } else {
                    out.push(at(z));
                    out.push(own);
                }
            }
            None => out.push(p.clone()),
        }
    }
    out
}

/// The identifier of the command that cuts openings for runs.
pub const RUN_OPENINGS: &str = "archbuilder.run.openings";
/// The clearances allowed around a run in an opening.
const CLEARANCE_RANGE: (f64, f64) = (0.0, 0.5);

/// Parameters of `archbuilder.run.openings`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RunOpenings {
    /// The runs; else the selected runs, else every run.
    #[serde(default)]
    pub runs: Option<Vec<IdParam>>,
    /// The gap around a run in meters, 0.05 without it.
    #[serde(default)]
    pub clearance: Option<f64>,
}

/// What `archbuilder.run.openings` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RunOpeningsResult {
    /// The openings made.
    pub openings: Vec<IdParam>,
    /// The runs that found no room for their opening in a wall.
    pub blocked: Vec<IdParam>,
}

fn run_openings(ctx: &mut Context<'_>, p: RunOpenings) -> Result<RunOpeningsResult> {
    let snapshot = ctx.snapshot();
    let clearance = p.clearance.unwrap_or(0.05);
    if !(CLEARANCE_RANGE.0..=CLEARANCE_RANGE.1).contains(&clearance) {
        return Err(Error::new(arc_command::error::codes::PARAMS_INVALID));
    }
    let only: Vec<ObjectId> = match p.runs {
        Some(runs) => runs.into_iter().map(|r| r.0).collect(),
        None => ctx
            .selection()
            .iter()
            .copied()
            .filter(|id| spatial::type_of(snapshot, *id).as_deref() == Some(types::RUN))
            .collect(),
    };
    let plan = penetrations::needed(snapshot, &only, clearance);
    let lang = language(ctx);
    let mut openings = Vec::new();
    for (k, penetration) in plan.openings.into_iter().enumerate() {
        let id = match penetration {
            Penetration::Wall {
                wall,
                distance,
                width,
                height,
                sill,
                ..
            } => {
                let name = defaults::sleeve(&lang, k + 1);
                create(
                    ctx,
                    types::WALL_OPENING,
                    Some(wall),
                    vec![
                        Some(Value::String(name)),
                        Some(types::length(distance)),
                        Some(types::length(width)),
                        Some(types::length(height)),
                        Some(types::length(sill)),
                        Some(types::length(0.0)),
                        None,
                        None,
                    ],
                )?
            }
            Penetration::Floor { floor, points, .. } => {
                let vertices: Vec<Vertex> = points
                    .iter()
                    .map(|p| Vertex {
                        loop_index: 0,
                        point: *p,
                        edge: None,
                        bulge: 0.0,
                    })
                    .collect();
                create(
                    ctx,
                    types::VERTICAL_OPENING,
                    Some(floor),
                    vec![
                        Some(Value::String(defaults::sleeve(&lang, k + 1))),
                        Some(Floor::vertex_values(&vertices)),
                    ],
                )?
            }
        };
        openings.push(IdParam(id));
    }
    ensure_valid(ctx)?;
    let mut blocked: Vec<ObjectId> = plan.blocked.into_iter().map(|(run, _)| run).collect();
    blocked.sort_unstable();
    blocked.dedup();
    Ok(RunOpeningsResult {
        openings,
        blocked: blocked.into_iter().map(IdParam).collect(),
    })
}

/// The identifier of the hanger and spool list.
pub const RUN_FABRICATION: &str = "archbuilder.run.fabrication";
/// The stock lengths allowed, in meters.
const STOCK_RANGE: (f64, f64) = (0.3, 24.0);

/// Parameters of `archbuilder.run.fabrication`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RunFabrication {
    /// The stock length in meters; else 1.5 for ducts, 6 for pipes and 3 for carriers.
    #[serde(default)]
    pub stock: Option<f64>,
}

/// The hangers and spools of one run.
#[derive(Debug, Serialize, JsonSchema)]
pub struct FabricatedRun {
    /// The run.
    pub run: IdParam,
    /// Its name.
    pub name: String,
    /// The number of hangers.
    pub hangers: usize,
    /// The length of rod of its hangers together, in meters.
    pub rod: f64,
    /// The weight of a meter of it with what is in it, in newtons.
    pub weight: f64,
    /// The largest load of one of its hangers, in newtons.
    pub load: f64,
    /// The spool lengths in order, in meters.
    pub spools: Vec<f64>,
}

/// What `archbuilder.run.fabrication` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Fabrication {
    /// The runs by name.
    pub runs: Vec<FabricatedRun>,
    /// One line per spool and per hanger.
    pub csv: String,
}

fn run_fabrication(ctx: &Context<'_>, p: &RunFabrication) -> Result<Fabrication> {
    if p.stock
        .is_some_and(|s| !(STOCK_RANGE.0..=STOCK_RANGE.1).contains(&s))
    {
        return Err(Error::new(arc_command::error::codes::PARAMS_INVALID));
    }
    let snapshot = ctx.snapshot();
    let mut found = run::all(snapshot);
    found.retain(|d| !phase::is_demolished(snapshot, d.id));
    found.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    let mut csv = String::from("run,part,number,length_m,x_m,y_m,z_m,load_n,rod\n");
    let runs = found
        .into_iter()
        .map(|d| {
            let stock = p.stock.unwrap_or(match d.run.domain {
                Domain::Duct => 1.5,
                Domain::Pipe => 6.0,
                Domain::Tray | Domain::Conduit => 3.0,
            });
            let text = d.name.replace('"', "\"\"");
            let safe = if text.starts_with(['=', '+', '-', '@']) {
                "'"
            } else {
                ""
            };
            let spools = fabrication::spools(&d, stock);
            for (k, length) in spools.iter().enumerate() {
                csv.push_str(&format!(
                    "\"{safe}{text}\",spool,{},{length:.3},,,,,\n",
                    k + 1
                ));
            }
            // A shared hanger is listed with the run it belongs to.
            let hangers = hanger::of_run(snapshot, d.id);
            for (k, h) in hangers.iter().enumerate() {
                let [x, y, z] = h.point;
                let rod = h.rods.iter().map(|r| r.length).fold(0.0, f64::max);
                let thread = match h.thread() {
                    _ if h.rods.is_empty() => String::new(),
                    Some(size) => format!("M{size}"),
                    None => ">M20".to_owned(),
                };
                let part = match h.kind {
                    hanger::HangerKind::Single => "hanger",
                    hanger::HangerKind::Shared => "shared hanger",
                    hanger::HangerKind::Clamp => "riser clamp",
                };
                csv.push_str(&format!(
                    "\"{safe}{text}\",{part},{},{rod:.3},{x:.3},{y:.3},{z:.3},{:.0},{thread}\n",
                    k + 1,
                    h.load
                ));
            }
            FabricatedRun {
                run: IdParam(d.id),
                name: d.name.clone(),
                hangers: hangers.len(),
                rod: hangers.iter().flat_map(|h| &h.rods).map(|r| r.length).sum(),
                weight: hanger::weight(snapshot, &d),
                load: hangers.iter().map(|h| h.load).fold(0.0, f64::max),
                spools,
            }
        })
        .collect();
    Ok(Fabrication { runs, csv })
}

/// The identifier of the command that hangs runs on shared hangers.
pub const SHARE_HANGERS: &str = "archbuilder.run.share_hangers";
/// The spacing of shared hangers when no run has one, in meters.
const SHARED_SPACING: f64 = 2.0;

/// Parameters of `archbuilder.run.share_hangers`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShareHangers {
    /// The runs; else the selected ones.
    #[serde(default)]
    pub runs: Option<Vec<IdParam>>,
    /// The spacing of the hangers; else the one the runs have, else 2 m.
    #[serde(default)]
    pub spacing: Option<QuantityParam>,
    /// Gives the runs hangers of their own again.
    #[serde(default)]
    pub release: bool,
}

/// What `archbuilder.run.share_hangers` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct HangersShared {
    /// The runs.
    pub runs: Vec<IdParam>,
    /// The hangers that hold more than one of them.
    pub shared: usize,
}

fn share_hangers(ctx: &mut Context<'_>, p: ShareHangers) -> Result<HangersShared> {
    let mut ids: Vec<ObjectId> = match p.runs {
        Some(runs) => runs.into_iter().map(|r| r.0).collect(),
        None => ctx.selection().to_vec(),
    };
    ids.retain(|id| spatial::type_of(ctx.snapshot(), *id).as_deref() == Some(RUN));
    ids.sort_unstable();
    ids.dedup();
    if ids.len() < if p.release { 1 } else { 2 } {
        return Err(Error::new(crate::error::codes::TWO_RUNS));
    }
    let runs = ids
        .iter()
        .map(|id| run_of(ctx, Some(IdParam(*id))).map(|r| r.1))
        .collect::<Result<Vec<_>>>()?;
    if p.release {
        for id in &ids {
            ctx.txn()?
                .modify(*id, FieldPath::new("hanger_group"), None)?;
        }
    } else {
        let held = runs.iter().map(|r| r.hanger_spacing).find(|s| *s > 0.0);
        let spacing = meters(ctx, p.spacing.as_ref(), held.unwrap_or(SHARED_SPACING))?;
        let taken: Vec<String> = run::all(ctx.snapshot())
            .into_iter()
            .filter_map(|d| d.run.hanger_group)
            .collect();
        let name = (1..=taken.len() + 1)
            .map(|n| n.to_string())
            .find(|n| !taken.contains(n))
            .unwrap_or_default();
        for (id, run) in ids.iter().zip(&runs) {
            let mut changed = run.clone();
            changed.hanger_spacing = spacing;
            if !changed.sizes_ok() {
                return Err(Error::new(archbuilder_model::error::codes::RUN_INVALID));
            }
            let txn = ctx.txn()?;
            txn.modify(
                *id,
                FieldPath::new("hanger_group"),
                Some(Value::String(name.clone())),
            )?;
            txn.modify(
                *id,
                FieldPath::new("hanger_spacing"),
                Some(types::length(spacing)),
            )?;
        }
    }
    ensure_valid(ctx)?;
    let shared = hanger::hangers(ctx.snapshot())
        .iter()
        .filter(|h| h.runs.len() > 1 && h.runs.iter().any(|r| ids.contains(r)))
        .count();
    Ok(HangersShared {
        runs: ids.into_iter().map(IdParam).collect(),
        shared,
    })
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
#[allow(clippy::too_many_lines, reason = "one registration after another")]
pub fn register(registry: &mut Registry) -> Result<()> {
    register_create(
        registry,
        DUCT_CREATE,
        Msg {
            message_id: "ab-cmd-duct-create-label",
        },
        Msg {
            message_id: "ab-cmd-duct-create-description",
        },
        Domain::Duct,
    )?;
    register_create(
        registry,
        PIPE_CREATE,
        Msg {
            message_id: "ab-cmd-pipe-create-label",
        },
        Msg {
            message_id: "ab-cmd-pipe-create-description",
        },
        Domain::Pipe,
    )?;
    register_create(
        registry,
        TRAY_CREATE,
        Msg {
            message_id: "ab-cmd-tray-create-label",
        },
        Msg {
            message_id: "ab-cmd-tray-create-description",
        },
        Domain::Tray,
    )?;
    register_create(
        registry,
        CONDUIT_CREATE,
        Msg {
            message_id: "ab-cmd-conduit-create-label",
        },
        Msg {
            message_id: "ab-cmd-conduit-create-description",
        },
        Domain::Conduit,
    )?;
    register_edits(registry)
}

/// The commands that change runs, systems and run types.
#[allow(clippy::too_many_lines, reason = "one registration after another")]
fn register_edits(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            SYSTEM_CHECK,
            Msg {
                message_id: "ab-cmd-system-check-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-system-check-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, _: CheckSystems| Ok(check_systems(ctx.snapshot())),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    registry.register(CommandSpec::new(
        RUN_SLOPE,
        Msg {
            message_id: "ab-cmd-run-slope-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-run-slope-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, p: SlopeRun| slope(ctx, p),
    ))?;
    registry.register(CommandSpec::new(
        RUN_MOVE_POINT,
        Msg {
            message_id: "ab-cmd-run-move-point-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-run-move-point-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, p: MoveRunPoint| move_point(ctx, p),
    ))?;
    registry.register(CommandSpec::new(
        SYSTEM_CREATE,
        Msg {
            message_id: "ab-cmd-system-create-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-system-create-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, p: CreateSystem| create_system(ctx, p),
    ))?;
    registry.register(CommandSpec::new(
        SYSTEM_ASSIGN,
        Msg {
            message_id: "ab-cmd-system-assign-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-system-assign-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, p: AssignSystem| assign_system(ctx, p),
    ))?;
    registry.register(CommandSpec::new(
        SYSTEM_DELETE,
        Msg {
            message_id: "ab-cmd-system-delete-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-system-delete-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, p: DeleteSystem| delete_system(ctx, p),
    ))?;
    registry.register(
        CommandSpec::new(
            RUN_FABRICATION,
            Msg {
                message_id: "ab-cmd-run-fabrication-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-run-fabrication-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, p: RunFabrication| run_fabrication(ctx, &p),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    registry.register(CommandSpec::new(
        SHARE_HANGERS,
        Msg {
            message_id: "ab-cmd-share-hangers-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-share-hangers-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, p: ShareHangers| share_hangers(ctx, p),
    ))?;
    registry.register(CommandSpec::new(
        RUN_OPENINGS,
        Msg {
            message_id: "ab-cmd-run-openings-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-run-openings-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, p: RunOpenings| run_openings(ctx, p),
    ))?;
    registry.register(CommandSpec::new(
        RUN_TYPE_DEFINE,
        Msg {
            message_id: "ab-cmd-run-type-define-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-run-type-define-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, p: DefineRunType| define_run_type(ctx, p),
    ))
}
