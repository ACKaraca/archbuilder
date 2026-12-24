//! Face regions: `archbuilder.face.region`, `split`, `paint`, `clear`, `set_outline`, `remove`
//! and the read-only `archbuilder.face.takeoff`.
//!
//! A region is a record (`archbuilder_model::face_region`): a host, a face, an outline in the
//! coordinates of the face and a material. What is visible of it and its area are derived. Each
//! command is one transaction and one undo step, and none changes the element or its type.

use arc_base::{Error, ObjectId, Result};
use arc_command::{
    CommandSpec, Context, IdParam, Permission, QuantityParam, Registry, UndoBehavior,
};
use arc_doc::{FieldPath, Snapshot, Value};
use archbuilder_model::face_region::{self, Face, Region};
use archbuilder_model::spatial;
use archbuilder_model::types::{self, FACE_REGION, FLOOR, WALL};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::structure::{create, ensure_valid};

/// The identifier of the command that makes a region on a face.
pub const FACE_REGION_COMMAND: &str = "archbuilder.face.region";
/// The identifier of the command that divides a face in two regions.
pub const FACE_SPLIT: &str = "archbuilder.face.split";
/// The identifier of the command that gives a region or a face a material.
pub const FACE_PAINT: &str = "archbuilder.face.paint";
/// The identifier of the command that takes the material of a region away.
pub const FACE_CLEAR: &str = "archbuilder.face.clear";
/// The identifier of the command that replaces the outline of a region.
pub const FACE_SET_OUTLINE: &str = "archbuilder.face.set_outline";
/// The identifier of the command that removes a region.
pub const FACE_REMOVE: &str = "archbuilder.face.remove";
/// The identifier of the command that lists the areas of the faces of an element.
pub const FACE_TAKEOFF: &str = "archbuilder.face.takeoff";

/// How far a band made by a split reaches past the face, in meters: it follows a wall that
/// grows.
const BEYOND: f64 = 10_000.0;

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

/// A face as a command parameter.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FaceParam {
    /// The exterior side.
    Exterior,
    /// The interior side.
    Interior,
    /// The top.
    Top,
    /// The end at the start of the baseline.
    Start,
    /// The end at the end of the baseline.
    End,
}

impl FaceParam {
    const fn face(self) -> Face {
        match self {
            Self::Exterior => Face::Exterior,
            Self::Interior => Face::Interior,
            Self::Top => Face::Top,
            Self::Start => Face::Start,
            Self::End => Face::End,
        }
    }
}

/// Parameters of the face commands; each command reads the ones it names.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FaceParams {
    /// The element the face belongs to: a wall or a floor (`region`, `split`, `takeoff`; `paint`
    /// of a whole face).
    #[serde(default)]
    pub host: Option<IdParam>,
    /// The face; the exterior side when absent.
    #[serde(default)]
    pub face: Option<FaceParam>,
    /// The region (`paint`, `clear`, `set_outline`, `remove`).
    #[serde(default)]
    pub region: Option<IdParam>,
    /// The closed outline `[[u, v], …]` in the coordinates of the face, in meters: on a side of
    /// a wall the distance along the baseline from its start and the height above its base.
    /// Absent for the whole face (`region`, `set_outline`).
    #[serde(default)]
    pub outline: Option<Vec<[f64; 2]>>,
    /// The material by name (`region`, `paint`).
    #[serde(default)]
    pub material: Option<String>,
    /// `split`: the height above the base at which the face is divided over its full width.
    #[serde(default)]
    pub height: Option<QuantityParam>,
    /// `split`, instead of `height`: the distance along the face at which it is divided over
    /// its full height.
    #[serde(default)]
    pub distance: Option<QuantityParam>,
}

/// What the commands that make or change regions return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Regions {
    /// The regions made or changed: for a split the lower (or first) one, then the other.
    pub regions: Vec<IdParam>,
}

fn host_of(snapshot: &Snapshot, p: &FaceParams) -> Result<ObjectId> {
    let IdParam(host) = p.host.ok_or_else(invalid)?;
    match spatial::type_of(snapshot, host).as_deref() {
        Some(WALL | FLOOR) => Ok(host),
        _ => Err(Error::new(codes::KIND_MISMATCH).with_arg("expected", WALL)),
    }
}

fn region_of(snapshot: &Snapshot, p: &FaceParams) -> Result<Region> {
    let IdParam(id) = p.region.ok_or_else(invalid)?;
    spatial::get(snapshot, id)
        .filter(|_| spatial::type_of(snapshot, id).as_deref() == Some(FACE_REGION))
        .and_then(|o| Region::of(&o))
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH).with_arg("expected", FACE_REGION))
}

fn checked(outline: Option<&Vec<[f64; 2]>>) -> Result<Vec<[f64; 2]>> {
    let outline = outline.cloned().unwrap_or_default();
    let fine = outline.is_empty()
        || (outline.len() >= 3
            && outline.len() <= face_region::MAX_POINTS
            && outline.iter().flatten().all(|v| v.is_finite())
            && archbuilder_model::bodies::region(&outline).is_some());
    if fine {
        Ok(outline)
    } else {
        Err(Error::new(codes::FACE_OUTLINE))
    }
}

fn make(
    ctx: &mut Context<'_>,
    host: ObjectId,
    face: Face,
    outline: &[[f64; 2]],
    material: &str,
) -> Result<ObjectId> {
    // The next place in the order of the element's regions, those of this transaction included.
    let order = face_region::of_host(ctx.snapshot(), host)
        .last()
        .map_or(0, |r| r.order.saturating_add(1));
    create(
        ctx,
        FACE_REGION,
        None,
        Region::values(host, face, outline, material, order),
    )
}

/// Makes a region on a face: an outline, or the whole face, with or without a material.
fn region(ctx: &mut Context<'_>, p: FaceParams) -> Result<Regions> {
    let host = host_of(ctx.snapshot(), &p)?;
    let outline = checked(p.outline.as_ref())?;
    let face = p.face.map_or(Face::Exterior, FaceParam::face);
    let id = make(
        ctx,
        host,
        face,
        &outline,
        p.material.as_deref().unwrap_or(""),
    )?;
    ensure_valid(ctx)?;
    Ok(Regions {
        regions: vec![IdParam(id)],
    })
}

/// Divides a face in two regions by a line over its full width (`height`) or its full height
/// (`distance`). The two regions have no material; `paint` gives one.
fn split(ctx: &mut Context<'_>, p: FaceParams) -> Result<Regions> {
    let host = host_of(ctx.snapshot(), &p)?;
    let face = p.face.map_or(Face::Exterior, FaceParam::face);
    let (at, level) = match (&p.height, &p.distance) {
        (Some(h), None) => (crate::length(ctx, h)?.value(), true),
        (None, Some(d)) => (crate::length(ctx, d)?.value(), false),
        _ => return Err(invalid()),
    };
    if !(at.is_finite() && at.abs() < BEYOND) {
        return Err(invalid());
    }
    let band = |from: f64, to: f64| -> Vec<[f64; 2]> {
        let (a, b) = if level {
            ((-BEYOND, BEYOND), (from, to))
        } else {
            ((from, to), (-BEYOND, BEYOND))
        };
        vec![[a.0, b.0], [a.1, b.0], [a.1, b.1], [a.0, b.1]]
    };
    let first = make(ctx, host, face, &band(-BEYOND, at), "")?;
    let second = make(ctx, host, face, &band(at, BEYOND), "")?;
    ensure_valid(ctx)?;
    Ok(Regions {
        regions: vec![IdParam(first), IdParam(second)],
    })
}

fn set_material(ctx: &mut Context<'_>, region: ObjectId, material: &str) -> Result<()> {
    let value = (!material.trim().is_empty()).then(|| Value::String(material.trim().to_owned()));
    ctx.txn()?.modify(region, FieldPath::new("material"), value)
}

/// Gives a region a material; or, with a host and a face instead of a region, the whole face (a
/// region without an outline is made for it).
fn paint(ctx: &mut Context<'_>, p: FaceParams) -> Result<Regions> {
    let material = p
        .material
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .ok_or_else(invalid)?
        .to_owned();
    let id = if p.region.is_some() {
        let region = region_of(ctx.snapshot(), &p)?;
        set_material(ctx, region.id, &material)?;
        region.id
    } else {
        let host = host_of(ctx.snapshot(), &p)?;
        let face = p.face.map_or(Face::Exterior, FaceParam::face);
        make(ctx, host, face, &checked(p.outline.as_ref())?, &material)?
    };
    ensure_valid(ctx)?;
    Ok(Regions {
        regions: vec![IdParam(id)],
    })
}

/// Takes the material of a region away; the region still divides the face.
fn clear(ctx: &mut Context<'_>, p: FaceParams) -> Result<Regions> {
    let region = region_of(ctx.snapshot(), &p)?;
    set_material(ctx, region.id, "")?;
    ensure_valid(ctx)?;
    Ok(Regions {
        regions: vec![IdParam(region.id)],
    })
}

/// Replaces the outline of a region; absent makes it the whole face.
fn set_outline(ctx: &mut Context<'_>, p: FaceParams) -> Result<Regions> {
    let region = region_of(ctx.snapshot(), &p)?;
    let outline = checked(p.outline.as_ref())?;
    let value = (!outline.is_empty()).then(|| archbuilder_model::topo::list(&outline));
    ctx.txn()?
        .modify(region.id, FieldPath::new("outline"), value)?;
    ensure_valid(ctx)?;
    Ok(Regions {
        regions: vec![IdParam(region.id)],
    })
}

/// Removes a region.
fn remove(ctx: &mut Context<'_>, p: FaceParams) -> Result<Regions> {
    let region = region_of(ctx.snapshot(), &p)?;
    ctx.txn()?.delete(region.id)?;
    ensure_valid(ctx)?;
    Ok(Regions {
        regions: Vec::new(),
    })
}

/// One region of a takeoff.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RegionRow {
    /// The region.
    pub region: IdParam,
    /// Its material; absent for a region that only divides the face.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    /// What is visible of it, in square meters; absent for a face whose areas are not derived.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area: Option<f64>,
    /// Whether nothing of it is visible now (the face does not reach it, or later regions and
    /// openings cover it). It is kept and comes back.
    pub hidden: bool,
}

/// One face of a takeoff.
#[derive(Debug, Serialize, JsonSchema)]
pub struct FaceRow {
    /// The face.
    pub face: &'static str,
    /// The face with its openings out, in square meters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub net: Option<f64>,
    /// The area of the regions that have a material.
    pub painted: f64,
    /// What remains of the finish of the element: the net face less the painted area.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining: Option<f64>,
    /// The regions of the face, in the order they were made.
    pub regions: Vec<RegionRow>,
}

/// What `archbuilder.face.takeoff` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct FaceTakeoff {
    /// The faces that have regions, and the two sides of a wall.
    pub faces: Vec<FaceRow>,
}

fn takeoff(snapshot: &Snapshot, p: &FaceParams) -> Result<FaceTakeoff> {
    let host = host_of(snapshot, p)?;
    let object = spatial::get(snapshot, host).ok_or_else(invalid)?;
    let painted = face_region::painted(snapshot, &object);
    let mut faces = Vec::new();
    for face in Face::ALL {
        let net = face_region::net_face(snapshot, &object, face);
        let regions: Vec<RegionRow> = painted
            .iter()
            .filter(|r| r.face == face)
            .map(|r| RegionRow {
                region: IdParam(r.region),
                material: (!r.material.is_empty()).then(|| r.material.clone()),
                area: r.area,
                hidden: r.area.is_some_and(|a| a <= 0.0),
            })
            .collect();
        if net.is_none() && regions.is_empty() {
            continue;
        }
        let covered: f64 = regions
            .iter()
            .filter(|r| r.material.is_some())
            .filter_map(|r| r.area)
            .sum();
        faces.push(FaceRow {
            face: face.name(),
            net,
            painted: covered,
            remaining: net.map(|n| n - covered),
            regions,
        });
    }
    Ok(FaceTakeoff { faces })
}

/// The regions of the wall `first` on the piece `second` that a split made, whose start lies
/// `shift` along the baseline of `first`: each region is copied to the new piece in its
/// coordinates. The originals stay; the face of each piece clips them.
pub(crate) fn divide(
    ctx: &mut Context<'_>,
    snapshot: &Snapshot,
    first: ObjectId,
    second: ObjectId,
    shift: f64,
) -> Result<()> {
    for region in face_region::of_host(snapshot, first) {
        let outline = placed(&region.outline, &|u| u - shift, false);
        make(ctx, second, region.face, &outline, &region.material)?;
    }
    Ok(())
}

/// `outline` with the distance along the face of every point mapped by `along`; `turned` says
/// that the map reverses the direction, and the points are then listed the other way round so
/// that the outline keeps its sense.
fn placed(outline: &[[f64; 2]], along: &dyn Fn(f64) -> f64, turned: bool) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = outline.iter().map(|p| [along(p[0]), p[1]]).collect();
    if turned {
        out.reverse();
    }
    out
}

/// Moves the outlines of the regions of the wall `host` after its start moved `shift` along its
/// baseline, and after it was reversed end for end when `reversed` gives its length (a flip, a
/// reflection): the regions keep their place on the wall, as doors and windows do.
pub(crate) fn keep_place(
    txn: &mut arc_doc::Txn,
    host: ObjectId,
    shift: f64,
    reversed: Option<f64>,
) -> Result<()> {
    if (shift == 0.0 && reversed.is_none())
        || spatial::objects(txn.snapshot(), types::FACE_REGION).is_empty()
    {
        return Ok(());
    }
    for region in face_region::of_host(&txn.snapshot().clone(), host) {
        if region.outline.is_empty() {
            continue;
        }
        let along = |u: f64| reversed.map_or(u, |length| length - u) - shift;
        let outline = placed(&region.outline, &along, reversed.is_some());
        txn.modify(
            region.id,
            FieldPath::new("outline"),
            Some(archbuilder_model::topo::list(&outline)),
        )?;
    }
    Ok(())
}

/// A region of merged walls with what it becomes: its face, the outlines of its parts and its
/// place in the order.
type Kept = (Region, Face, Vec<Vec<[f64; 2]>>, i64);

/// Gives the wall `to` the regions of the wall `from`, which is merged into it: `along` maps a
/// distance along `from` to the distance along the merged wall, `turned` says that `from` runs
/// against it (its sides are then the other sides), and `spans` are the stretches of the merged
/// wall that were `to` and `from`. Each wall keeps what it had and no more: a region of a whole
/// face becomes the band over the stretch its wall had, and an outline that reaches past that
/// stretch (a band over the full width) is cut to it. A region of which nothing lies in the
/// stretch goes: its place is the other wall's now.
pub(crate) fn merge(
    ctx: &mut Context<'_>,
    snapshot: &Snapshot,
    (to, from): (ObjectId, ObjectId),
    along: &dyn Fn(f64) -> f64,
    turned: bool,
    spans: [(f64, f64); 2],
) -> Result<()> {
    let band = |(a, b): (f64, f64)| vec![[a, -BEYOND], [b, -BEYOND], [b, BEYOND], [a, BEYOND]];
    let kept = face_region::of_host(snapshot, to);
    let after = kept.last().map_or(0, |r| r.order.saturating_add(1));
    // The regions of the wall that stays are in its coordinates of before the merge: its start
    // lies `spans[0].0` along the merged wall.
    let shift = spans[0].0;
    let mut plans: Vec<Kept> = Vec::new();
    for region in kept {
        let parts = if region.outline.is_empty() {
            vec![band(spans[0])]
        } else {
            let moved = placed(&region.outline, &|u| u + shift, false);
            face_region::within(&moved, spans[0])
        };
        let (face, order) = (region.face, region.order);
        plans.push((region, face, parts, order));
    }
    for region in face_region::of_host(snapshot, from) {
        let parts = if region.outline.is_empty() {
            vec![band(spans[1])]
        } else {
            face_region::within(&placed(&region.outline, along, turned), spans[1])
        };
        let face = match (turned, region.face) {
            (true, Face::Exterior) => Face::Interior,
            (true, Face::Interior) => Face::Exterior,
            (true, Face::Start) => Face::End,
            (true, Face::End) => Face::Start,
            (_, face) => face,
        };
        let order = after.saturating_add(region.order.max(0));
        plans.push((region, face, parts, order));
    }
    let list = archbuilder_model::topo::list;
    for (region, face, parts, order) in plans {
        let Some((first, more)) = parts.split_first() else {
            ctx.txn()?.delete(region.id)?;
            continue;
        };
        let txn = ctx.txn()?;
        txn.modify(
            region.id,
            FieldPath::new("host"),
            Some(Value::Reference(to)),
        )?;
        txn.modify(
            region.id,
            FieldPath::new("face"),
            Some(Value::Enum(face.code())),
        )?;
        txn.modify(region.id, FieldPath::new("outline"), Some(list(first)))?;
        txn.modify(region.id, FieldPath::new("order"), Some(Value::I64(order)))?;
        // A stretch that cuts an outline apart leaves a region for each part.
        for part in more {
            let values = Region::values(to, face, part, &region.material, order);
            create(ctx, FACE_REGION, None, values)?;
        }
    }
    Ok(())
}

/// Copies the regions of the elements that `copy_of` knows a copy of to those copies, as
/// `snapshot` has them; `reversed` says that the copies are reflected, so a wall's copy is
/// stored end for end. `owner` owns the copies: a group definition for the regions of its
/// members, nothing for those of elements of the building.
pub(crate) fn copy_regions(
    ctx: &mut Context<'_>,
    snapshot: &Snapshot,
    copy_of: &dyn Fn(ObjectId) -> Option<ObjectId>,
    reversed: bool,
    owner: Option<ObjectId>,
) -> Result<()> {
    for object in spatial::objects(snapshot, FACE_REGION) {
        let Some(region) = Region::of(&object) else {
            continue;
        };
        let Some(copy) = copy_of(region.host) else {
            continue;
        };
        let length = spatial::get(snapshot, region.host)
            .and_then(|o| archbuilder_model::wall::Wall::from_values(&o.values))
            .map(|w| w.length());
        let outline = match length.filter(|_| reversed) {
            Some(length) => placed(&region.outline, &|u| length - u, true),
            None => region.outline.clone(),
        };
        create(
            ctx,
            FACE_REGION,
            owner,
            Region::values(copy, region.face, &outline, &region.material, region.order),
        )?;
    }
    Ok(())
}

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when a command is registered twice.
pub fn register(registry: &mut Registry) -> Result<()> {
    type Run = fn(&mut Context<'_>, FaceParams) -> Result<Regions>;
    let commands: [(&str, Msg, Msg, Run); 6] = [
        (
            FACE_REGION_COMMAND,
            Msg {
                message_id: "ab-cmd-face-region-label",
            },
            Msg {
                message_id: "ab-cmd-face-region-description",
            },
            region,
        ),
        (
            FACE_SPLIT,
            Msg {
                message_id: "ab-cmd-face-split-label",
            },
            Msg {
                message_id: "ab-cmd-face-split-description",
            },
            split,
        ),
        (
            FACE_PAINT,
            Msg {
                message_id: "ab-cmd-face-paint-label",
            },
            Msg {
                message_id: "ab-cmd-face-paint-description",
            },
            paint,
        ),
        (
            FACE_CLEAR,
            Msg {
                message_id: "ab-cmd-face-clear-label",
            },
            Msg {
                message_id: "ab-cmd-face-clear-description",
            },
            clear,
        ),
        (
            FACE_SET_OUTLINE,
            Msg {
                message_id: "ab-cmd-face-set-outline-label",
            },
            Msg {
                message_id: "ab-cmd-face-set-outline-description",
            },
            set_outline,
        ),
        (
            FACE_REMOVE,
            Msg {
                message_id: "ab-cmd-face-remove-label",
            },
            Msg {
                message_id: "ab-cmd-face-remove-description",
            },
            remove,
        ),
    ];
    for (name, label, description, run) in commands {
        registry.register(CommandSpec::new(
            name,
            label.message_id,
            description.message_id,
            run,
        ))?;
    }
    let (label, description) = (
        Msg {
            message_id: "ab-cmd-face-takeoff-label",
        },
        Msg {
            message_id: "ab-cmd-face-takeoff-description",
        },
    );
    registry.register(
        CommandSpec::new(
            FACE_TAKEOFF,
            label.message_id,
            description.message_id,
            |ctx: &mut Context<'_>, p: FaceParams| takeoff(ctx.snapshot(), &p),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
