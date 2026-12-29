//! `archbuilder.rebar.cage` puts longitudinal bars and ties into columns and beams;
//! `archbuilder.rebar.area` puts meshes into floors, walls, foundations and
//! cast stairs. Sets are edited through
//! `archbuilder.property.set` and leave with their host.

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use archbuilder_model::foundation::{Foundation, FoundationKind};
use archbuilder_model::rebar::{
    BarLayout, Grade, Hook, MeshFace, Rebar, USUAL_CONCRETE, bars, strength_of,
};
use archbuilder_model::spatial;
use archbuilder_model::types::{BEAM, COLUMN, FLOOR, FOUNDATION, REBAR, STAIR, WALL};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::structural::{MembersCreated, next_name};
use crate::structure::{create, ensure_valid, language};

/// The identifier of the cage command.
pub const REBAR_CAGE: &str = "archbuilder.rebar.cage";
/// The identifier of the area-reinforcement command.
pub const REBAR_AREA: &str = "archbuilder.rebar.area";

/// The most hosts one call reinforces.
const MAX_HOSTS: usize = 200;

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

/// Parameters of the reinforcement commands; each reads the ones that concern it.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RebarParams {
    /// The columns and beams of a cage, the floors, walls, foundations and cast stairs of a
    /// mesh; else the selected ones.
    #[serde(default)]
    pub hosts: Option<Vec<IdParam>>,
    /// The diameter of the longitudinal or mesh bars.
    #[serde(default)]
    pub bar: Option<QuantityParam>,
    /// The diameter of the ties.
    #[serde(default)]
    pub tie: Option<QuantityParam>,
    /// The concrete cover to the outermost bar.
    #[serde(default)]
    pub cover: Option<QuantityParam>,
    /// The spacing of the ties or mesh bars.
    #[serde(default)]
    pub spacing: Option<QuantityParam>,
    /// The tie spacing in the end zones.
    #[serde(default)]
    pub end_spacing: Option<QuantityParam>,
    /// The length of each end zone.
    #[serde(default)]
    pub end_length: Option<QuantityParam>,
    /// Longitudinal bars on the faces along the width.
    #[serde(default)]
    pub count_x: Option<i64>,
    /// Longitudinal bars on the faces along the depth, corners included.
    #[serde(default)]
    pub count_y: Option<i64>,
    /// `B420C` (default), `B500B` or `B500C`.
    #[serde(default)]
    pub grade: Option<String>,
    /// `first_face` (the bottom of a floor, foundation or stair), `second_face` (its top) or `both`;
    /// `stem_front` and `stem_back` for the stem of a retaining wall. Else the bottom of a floor or
    /// foundation, both faces of a wall and all four of a retaining wall.
    #[serde(default)]
    pub face: Option<String>,
    /// The bends at both ends of the longitudinal or mesh bars, toward the inside: `no_hook`
    /// (default), `hook_90`, `hook_135` or `hook_180`.
    #[serde(default)]
    pub hook: Option<String>,
    /// The length of the bent leg; else by the diameter.
    #[serde(default)]
    pub hook_length: Option<QuantityParam>,
    /// How far the longitudinal bars run past the top of a column or the end of a beam.
    #[serde(default)]
    pub extension: Option<QuantityParam>,
    /// Whether the ties are one winding bar.
    #[serde(default)]
    pub spiral: bool,
    /// The length bars are delivered in; longer ones are made of pieces that overlap. 12 m.
    #[serde(default)]
    pub stock_length: Option<QuantityParam>,
    /// How far two pieces overlap; else by the diameter and the grade.
    #[serde(default)]
    pub lap_length: Option<QuantityParam>,
    /// Whether the longitudinal bars run past the top of a column by their lap, for the bars of the
    /// column above; `extension` then stays away.
    #[serde(default)]
    pub starter: bool,
}

fn hosts(ctx: &Context<'_>, p: &RebarParams, kinds: &[&str]) -> Result<Vec<(ObjectId, String)>> {
    let snapshot = ctx.snapshot();
    let ids: Vec<ObjectId> = match &p.hosts {
        Some(list) => list.iter().map(|IdParam(id)| *id).collect(),
        None => ctx.selection().to_vec(),
    };
    let out: Vec<_> = ids
        .into_iter()
        .filter_map(|id| Some((id, spatial::type_of(snapshot, id)?.to_string())))
        .filter(|(_, k)| kinds.contains(&k.as_str()))
        .take(MAX_HOSTS)
        .collect();
    if out.is_empty() {
        return Err(Error::new(crate::error::codes::NOTHING_SELECTED));
    }
    Ok(out)
}

/// A set of `layout` with the parameters that concern every layout.
fn set_of(ctx: &Context<'_>, p: &RebarParams, host: ObjectId, layout: BarLayout) -> Result<Rebar> {
    let meters = |q: &Option<QuantityParam>, default: f64| -> Result<f64> {
        q.as_ref()
            .map_or(Ok(default), |q| crate::length(ctx, q).map(|q| q.value()))
    };
    let d = Rebar::new(host, layout);
    let grade = match p.grade.as_deref() {
        None => Grade::default(),
        Some(t) => *Grade::ALL
            .iter()
            .find(|g| g.name().eq_ignore_ascii_case(t))
            .ok_or_else(invalid)?,
    };
    let hook = match p.hook.as_deref() {
        None => Hook::None,
        Some(t) => *Hook::ALL
            .iter()
            .find(|h| h.name() == t)
            .ok_or_else(invalid)?,
    };
    let ties = layout == BarLayout::Ties;
    let hook = if ties { Hook::None } else { hook };
    let diameter = if ties { &p.tie } else { &p.bar };
    let optional = |q: &Option<QuantityParam>| -> Result<Option<f64>> {
        q.as_ref().map(|_| meters(q, 0.0)).transpose()
    };
    let mut set = Rebar {
        diameter: meters(diameter, d.diameter)?,
        cover: meters(&p.cover, d.cover)?,
        spacing: meters(&p.spacing, d.spacing)?,
        end_spacing: meters(&p.end_spacing, d.end_spacing)?,
        end_length: meters(&p.end_length, d.end_length)?,
        count_x: p.count_x.unwrap_or(d.count_x),
        count_y: p.count_y.unwrap_or(d.count_y),
        grade,
        hooks: [hook; 2],
        hook_length: match &p.hook_length {
            Some(_) if hook != Hook::None => Some(meters(&p.hook_length, 0.0)?),
            _ => None,
        },
        extension: if layout == BarLayout::Longitudinal {
            meters(&p.extension, 0.0)?
        } else {
            0.0
        },
        spiral: ties && p.spiral,
        stock_length: optional(&p.stock_length)?.filter(|_| !ties),
        lap_length: optional(&p.lap_length)?.filter(|_| !ties),
        ..d
    };
    if p.starter && layout == BarLayout::Longitudinal {
        if p.extension.is_some() {
            return Err(invalid());
        }
        let concrete = spatial::get(ctx.snapshot(), host)
            .map_or(USUAL_CONCRETE, |o| strength_of(ctx.snapshot(), &o));
        set.extension = set.lap(concrete);
    }
    Ok(set)
}

/// Creates the sets on the storeys of their hosts; refused when one would hold no bar.
fn place(ctx: &mut Context<'_>, sets: Vec<Rebar>) -> Result<MembersCreated> {
    let tongue = language(ctx);
    let mut members = Vec::with_capacity(sets.len());
    for set in sets {
        if !set.sizes_ok() {
            return Err(invalid());
        }
        let snapshot = ctx.txn()?.snapshot();
        let storey = spatial::get(snapshot, set.host)
            .and_then(|o| o.header.owner)
            .ok_or_else(invalid)?;
        let name = next_name(snapshot, REBAR, storey, &tongue);
        let id = create(ctx, REBAR, Some(storey), set.values(&name))?;
        let snapshot = ctx.txn()?.snapshot();
        let empty = spatial::get(snapshot, id).is_none_or(|o| bars(snapshot, &o).is_empty());
        if empty {
            return Err(Error::new(
                archbuilder_model::error::codes::STRUCTURE_INVALID,
            ));
        }
        members.push(id);
    }
    ensure_valid(ctx)?;
    Ok(MembersCreated {
        members: members.into_iter().map(IdParam).collect(),
    })
}

fn cage(ctx: &mut Context<'_>, p: &RebarParams) -> Result<MembersCreated> {
    let mut sets = Vec::new();
    for (host, kind) in hosts(ctx, p, &[COLUMN, BEAM])? {
        let ties = set_of(ctx, p, host, BarLayout::Ties)?;
        let mut long = set_of(ctx, p, host, BarLayout::Longitudinal)?;
        // The longitudinal bars sit inside the ties.
        long.cover += ties.diameter;
        if p.count_y.is_none() && kind == BEAM {
            long.count_y = 2;
        }
        sets.extend([long, ties]);
    }
    place(ctx, sets)
}

fn area(ctx: &mut Context<'_>, p: &RebarParams) -> Result<MembersCreated> {
    let mut sets = Vec::new();
    for (host, kind) in hosts(ctx, p, &[FLOOR, WALL, FOUNDATION, STAIR])? {
        let retaining = kind == FOUNDATION
            && spatial::get(ctx.snapshot(), host)
                .and_then(|o| Foundation::from_values(&o.values))
                .is_some_and(|f| f.kind == FoundationKind::RetainingWall);
        let both = [MeshFace::First, MeshFace::Second];
        let faces = match p.face.as_deref() {
            None if retaining => MeshFace::ALL.to_vec(),
            None if kind == WALL => both.to_vec(),
            None => vec![MeshFace::First],
            Some("both") => both.to_vec(),
            Some(name) => {
                let named = MeshFace::ALL.iter().find(|f| f.name() == name);
                vec![*named.ok_or_else(invalid)?]
            }
        };
        for face in faces {
            let mut set = set_of(ctx, p, host, BarLayout::Mesh)?;
            set.face = face;
            if p.bar.is_none() {
                set.diameter = 0.01;
            }
            sets.push(set);
        }
    }
    place(ctx, sets)
}

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let text = |m: Msg| m.message_id;
    registry.register(CommandSpec::new(
        REBAR_CAGE,
        text(Msg {
            message_id: "ab-cmd-rebar-cage-label",
        }),
        text(Msg {
            message_id: "ab-cmd-rebar-cage-description",
        }),
        |ctx: &mut Context<'_>, p: RebarParams| cage(ctx, &p),
    ))?;
    registry.register(CommandSpec::new(
        REBAR_AREA,
        text(Msg {
            message_id: "ab-cmd-rebar-area-label",
        }),
        text(Msg {
            message_id: "ab-cmd-rebar-area-description",
        }),
        |ctx: &mut Context<'_>, p: RebarParams| area(ctx, &p),
    ))
}
