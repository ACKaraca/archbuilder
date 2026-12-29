//! Structural columns, beams and braces and their sections.
//!
//! - `archbuilder.section_type.define` makes or edits a cross section, from a designation
//!   (`HEB200`, `IPE300`, `30x50`, `SHS100x5`) or from a shape and its sizes.
//! - `archbuilder.column.create` places a column on a storey up to the level above (or to a named
//!   level or a height); `archbuilder.column.at_grids` places one at every crossing of grid lines;
//!   `archbuilder.column.attach_top` takes the top to a level or to the underside of a floor.
//! - `archbuilder.beam.create` places a beam between two points; `archbuilder.brace.create` a
//!   diagonal one; `archbuilder.beam.on_grids` a beam on every span between neighbouring columns
//!   along the grid lines.
//!
//! A section is named by its identifier, its name or a designation; a designation that no section
//! of the project has yet makes one. Every call is one transaction, one undo step.

use std::collections::BTreeSet;

use arc_base::{Dimension, Error, ObjectId, Result};
use arc_command::prompt::{Accept, PointDims, PromptSequence, PromptStep};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use arc_doc::{FieldPath, Snapshot, Value};
use archbuilder_model::foundation;
use archbuilder_model::foundation::Foundation;
use archbuilder_model::profile::{Material, Section, Shape, designation};
use archbuilder_model::structural::{
    self, Beam, BeamUsage, Column, ColumnUsage, DEFAULT_HEIGHT, Justification,
    LateralJustification, VerticalJustification,
};
use archbuilder_model::transform::Xform;
use archbuilder_model::types::{
    BEAM, BEAM_SYSTEM, COLUMN, CONNECTION, FLOOR, FOUNDATION, GRID, LEVEL, REBAR, SECTION_TYPE,
    TRUSS,
};
use archbuilder_model::{defaults, names, spatial, types};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::circulation::write_changes;
use crate::structure::{create, ensure_valid, expect, language};
use crate::wall::storey_for;

/// The identifier of the define-section command.
pub const SECTION_TYPE_DEFINE: &str = "archbuilder.section_type.define";
/// The identifier of the create-column command.
pub const COLUMN_CREATE: &str = "archbuilder.column.create";
/// The identifier of the command that places columns at grid crossings.
pub const COLUMN_AT_GRIDS: &str = "archbuilder.column.at_grids";
/// The identifier of the command that attaches column tops.
pub const COLUMN_ATTACH_TOP: &str = "archbuilder.column.attach_top";
/// The identifier of the create-beam command.
pub const BEAM_CREATE: &str = "archbuilder.beam.create";
/// The identifier of the create-brace command.
pub const BRACE_CREATE: &str = "archbuilder.brace.create";
/// The identifier of the command that places beams along grid lines.
pub const BEAM_ON_GRIDS: &str = "archbuilder.beam.on_grids";

/// The section of a column created without one.
pub const DEFAULT_COLUMN_SECTION: &str = "30x30";
/// The section of a beam created without one.
pub const DEFAULT_BEAM_SECTION: &str = "30x50";
/// The section of a brace created without one.
pub const DEFAULT_BRACE_SECTION: &str = "SHS100x5";
/// The most members one call places.
const MAX_MADE: usize = 2000;

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

fn coded<T: Copy>(
    text: Option<&str>,
    all: &[T],
    name: impl Fn(T) -> &'static str,
    default: T,
) -> Result<T> {
    match text {
        None => Ok(default),
        Some(t) => all
            .iter()
            .copied()
            .find(|v| name(*v) == t)
            .ok_or_else(invalid),
    }
}

fn meters(ctx: &Context<'_>, param: Option<&QuantityParam>, default: f64) -> Result<f64> {
    param.map_or(Ok(default), |p| crate::length(ctx, p).map(|q| q.value()))
}

fn radians(ctx: &Context<'_>, param: Option<&QuantityParam>) -> Result<f64> {
    match param {
        None => Ok(0.0),
        // A bare number typed as text is degrees.
        Some(QuantityParam::Text(t)) if t.trim().parse::<f64>().is_ok() => {
            Ok(t.trim().parse::<f64>().unwrap_or(0.0).to_radians())
        }
        Some(p) => ctx.quantity(p, Dimension::ANGLE).map(|q| q.value()),
    }
}

/// The section named `text` (identifier or name) in the project.
fn find_section(snapshot: &Snapshot, text: &str) -> Option<ObjectId> {
    let text = text.trim();
    spatial::objects(snapshot, SECTION_TYPE)
        .into_iter()
        .find(|o| {
            o.id.to_string() == text
                || types::text(&o.values, 0).is_some_and(|n| names::fold(n) == names::fold(text))
        })
        .map(|o| o.id)
}

/// The section `text` names, made from its designation when the project has none of that name.
pub(crate) fn ensure_section(ctx: &mut Context<'_>, text: &str) -> Result<ObjectId> {
    if let Some(id) = find_section(ctx.txn()?.snapshot(), text) {
        return Ok(id);
    }
    let section = designation(text).ok_or_else(|| {
        Error::new(crate::error::codes::SECTION_UNKNOWN)
            .with_arg("name", text.chars().take(64).collect::<String>())
    })?;
    if let Some(id) = find_section(ctx.txn()?.snapshot(), &section.name) {
        return Ok(id);
    }
    let owner = crate::element_type::project(ctx.txn()?.snapshot())?;
    create(ctx, SECTION_TYPE, Some(owner), section.values())
}

/// Parameters of `archbuilder.section_type.define`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DefineSection {
    /// The section to edit, by identifier or name; a new one is made without it.
    #[serde(default, rename = "type")]
    pub type_ref: Option<String>,
    /// The name; the designation's for a new section without one.
    #[serde(default)]
    pub name: Option<String>,
    /// A designation the new section starts from, such as `HEB200` or `30x50`.
    #[serde(default)]
    pub standard: Option<String>,
    /// `rect`, `round`, `i`, `channel`, `angle`, `tee`, `rhs` or `chs`.
    #[serde(default)]
    pub shape: Option<String>,
    /// The overall depth.
    #[serde(default)]
    pub depth: Option<QuantityParam>,
    /// The overall width.
    #[serde(default)]
    pub width: Option<QuantityParam>,
    /// The web, wall or leg thickness.
    #[serde(default)]
    pub web: Option<QuantityParam>,
    /// The flange thickness.
    #[serde(default)]
    pub flange: Option<QuantityParam>,
    /// The root radius of an I section.
    #[serde(default)]
    pub radius: Option<QuantityParam>,
    /// The material's name, such as a grade.
    #[serde(default)]
    pub material: Option<String>,
    /// `concrete`, `steel`, `timber` or `aluminium`.
    #[serde(default)]
    pub class: Option<String>,
}

/// What `archbuilder.section_type.define` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SectionDefined {
    /// The section.
    #[serde(rename = "type")]
    pub type_id: IdParam,
    /// Its area, in square meters.
    pub area: f64,
    /// Its mass per meter, in kilograms.
    pub mass_per_meter: f64,
}

fn define_section(ctx: &mut Context<'_>, p: DefineSection) -> Result<SectionDefined> {
    let existing = p
        .type_ref
        .as_deref()
        .map(|t| find_section(ctx.snapshot(), t).ok_or_else(invalid))
        .transpose()?;
    let standard = p
        .standard
        .as_deref()
        .map(|t| designation(t).ok_or_else(invalid))
        .transpose()?;
    let mut section = match (standard, existing) {
        (Some(s), _) => s,
        (None, Some(id)) => structural::section(ctx.snapshot(), id).ok_or_else(invalid)?,
        (None, None) => Section::rectangle("", 0.3, 0.3),
    };
    section.shape = coded(p.shape.as_deref(), &Shape::ALL, Shape::name, section.shape)?;
    section.class = coded(
        p.class.as_deref(),
        &Material::ALL,
        Material::name,
        section.class,
    )?;
    for (field, param) in [
        (&mut section.depth, &p.depth),
        (&mut section.width, &p.width),
        (&mut section.web, &p.web),
        (&mut section.flange, &p.flange),
        (&mut section.radius, &p.radius),
    ] {
        *field = meters(ctx, param.as_ref(), *field)?;
    }
    // A round section is as wide as it is deep: a given depth or width sets both.
    if matches!(section.shape, Shape::Round | Shape::Chs) {
        match (&p.depth, &p.width) {
            (Some(_), None) => section.width = section.depth,
            (None, Some(_)) => section.depth = section.width,
            _ => {}
        }
    }
    if let Some(material) = &p.material {
        if material.len() > archbuilder_model::profile::MAX_MATERIAL {
            return Err(invalid());
        }
        material.trim().clone_into(&mut section.material);
    }
    let given = p.name.as_deref().map(str::trim).filter(|n| !n.is_empty());
    if let Some(name) = given {
        name.clone_into(&mut section.name);
    } else if let Some(id) = existing {
        section.name = spatial::get(ctx.snapshot(), id)
            .and_then(|o| types::text(&o.values, 0).map(str::to_owned))
            .unwrap_or_default();
    }
    if section.name.is_empty() {
        section.name = format!(
            "{:.0}x{:.0}",
            section.width * 1000.0,
            section.depth * 1000.0
        );
    }
    if !section.sizes_ok() {
        return Err(invalid());
    }
    let taken = find_section(ctx.snapshot(), &section.name);
    if taken.is_some_and(|other| Some(other) != existing) {
        return Err(
            Error::new(archbuilder_model::error::codes::NAME_TAKEN).with_arg("name", section.name)
        );
    }
    let id = match existing {
        Some(id) => {
            let object = expect(ctx.snapshot(), id, SECTION_TYPE)?;
            write_changes(ctx, SECTION_TYPE, &object, section.values())?;
            let txn = ctx.txn()?;
            txn.modify(
                id,
                FieldPath::new("name"),
                Some(Value::String(section.name.clone())),
            )?;
            id
        }
        None => {
            let owner = crate::element_type::project(ctx.snapshot())?;
            create(ctx, SECTION_TYPE, Some(owner), section.values())?
        }
    };
    ensure_valid(ctx)?;
    Ok(SectionDefined {
        type_id: IdParam(id),
        area: section.properties().area,
        mass_per_meter: section.mass_per_meter(),
    })
}

/// The first free `Column <n>` or `Beam <n>` of the storey.
pub(crate) fn next_name(snapshot: &Snapshot, key: &str, storey: ObjectId, tongue: &str) -> String {
    let used = spatial::children(snapshot, key, storey);
    let taken: BTreeSet<String> = used
        .iter()
        .filter_map(|f| types::text(&f.values, 0).map(names::fold))
        .collect();
    let of = |n| match key {
        COLUMN => defaults::column(tongue, n),
        BEAM => defaults::beam(tongue, n),
        BEAM_SYSTEM => defaults::beam_system(tongue, n),
        TRUSS => defaults::truss(tongue, n),
        REBAR => defaults::rebar(tongue, n),
        CONNECTION => defaults::connection(tongue, n),
        _ => defaults::foundation(tongue, n),
    };
    (used.len() + 1..)
        .map(of)
        .find(|name| !taken.contains(&names::fold(name)))
        .unwrap_or_default()
}

/// Parameters of `archbuilder.column.create` and `archbuilder.column.at_grids`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ColumnParams {
    /// `column.create`: the insertion point, `[x, y]` in meters.
    #[serde(default)]
    pub at: Option<[f64; 2]>,
    /// `column.create`: the name; else the first free `Column <n>` of the storey.
    #[serde(default)]
    pub name: Option<String>,
    /// `column.at_grids`: the grid lines; else the selected ones, else every grid of the
    /// building.
    #[serde(default)]
    pub grids: Option<Vec<IdParam>>,
    /// The base storey; else the storey of the selection, else the lowest storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The section: identifier, name or designation; `30x30` without one.
    #[serde(default)]
    pub section: Option<String>,
    /// The rotation of the section (a number is radians, a text number such as `"90"` degrees).
    #[serde(default)]
    pub rotation: Option<QuantityParam>,
    /// The base above the storey's level.
    #[serde(default)]
    pub base_offset: Option<QuantityParam>,
    /// The level the column goes up to; else the level above the storey.
    #[serde(default)]
    pub top_level: Option<IdParam>,
    /// The top above that level.
    #[serde(default)]
    pub top_offset: Option<QuantityParam>,
    /// The height, instead of a top level.
    #[serde(default)]
    pub height: Option<QuantityParam>,
    /// Which point of the section stands on the insertion point: `center`, `left`, `right`,
    /// `front`, `back`, `front_left`, `front_right`, `back_left` or `back_right`.
    #[serde(default)]
    pub justification: Option<String>,
    /// `gravity` or `lateral`.
    #[serde(default)]
    pub usage: Option<String>,
}

/// The storey and the column the settings describe, at `at`.
fn column_at(ctx: &mut Context<'_>, s: &ColumnParams) -> Result<(ObjectId, Column)> {
    let storey = storey_for(ctx, s.storey)?;
    let top_level = match (&s.top_level, &s.height) {
        (Some(IdParam(id)), _) => Some(expect(ctx.snapshot(), *id, LEVEL)?.id),
        (None, Some(_)) => None,
        (None, None) => spatial::level_above(ctx.snapshot(), &storey).map(|l| l.id),
    };
    let justification = coded(
        s.justification.as_deref(),
        &Justification::ALL,
        Justification::name,
        Justification::Center,
    )?;
    let usage = coded(
        s.usage.as_deref(),
        &ColumnUsage::ALL,
        ColumnUsage::name,
        ColumnUsage::Gravity,
    )?;
    let section = ensure_section(ctx, s.section.as_deref().unwrap_or(DEFAULT_COLUMN_SECTION))?;
    let column = Column {
        at: [0.0, 0.0],
        rotation: radians(ctx, s.rotation.as_ref())?,
        base_offset: meters(ctx, s.base_offset.as_ref(), 0.0)?,
        top_level,
        top_offset: meters(ctx, s.top_offset.as_ref(), 0.0)?,
        height: meters(ctx, s.height.as_ref(), DEFAULT_HEIGHT)?,
        section,
        justification,
        usage,
        top_host: None,
        lean: [0.0, 0.0],
        capital: structural::Capital::default(),
    };
    Ok((storey.id, column))
}

/// What the commands that place one member return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct MemberCreated {
    /// The new element.
    pub member: IdParam,
    /// Its length along the axis, in meters (a beam's cut length).
    pub length: f64,
    /// Its volume, in cubic meters.
    pub volume: f64,
    /// Its mass, in kilograms.
    pub mass: f64,
}

pub(crate) fn made(ctx: &mut Context<'_>, id: ObjectId) -> Result<MemberCreated> {
    let snapshot = ctx.txn()?.snapshot();
    let body = spatial::get(snapshot, id)
        .and_then(|o| structural::body(snapshot, &o))
        .ok_or_else(|| Error::new(archbuilder_model::error::codes::STRUCTURE_INVALID))?;
    Ok(MemberCreated {
        member: IdParam(id),
        length: body.length,
        volume: body.volume,
        mass: body.mass(),
    })
}

fn name_of(given: Option<&str>) -> Option<String> {
    given
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
}

/// Refuses `column` where a standing column of `storey` has the same point and base.
fn refuse_double(snapshot: &Snapshot, storey: ObjectId, column: &Column) -> Result<()> {
    let there = spatial::children(snapshot, COLUMN, storey)
        .into_iter()
        .filter(|o| !archbuilder_model::phase::is_demolished(snapshot, o.id))
        .find(|o| {
            Column::from_values(&o.values).is_some_and(|c| {
                (c.at[0] - column.at[0]).hypot(c.at[1] - column.at[1]) < 0.05
                    && (c.base_offset - column.base_offset).abs() < 0.01
            })
        });
    match there {
        Some(o) => Err(Error::new(archbuilder_model::error::codes::COLUMN_EXISTS)
            .with_arg("name", types::text(&o.values, 0).unwrap_or_default())),
        None => Ok(()),
    }
}

pub(crate) fn create_column(ctx: &mut Context<'_>, p: ColumnParams) -> Result<MemberCreated> {
    let at = p.at.filter(|_| p.grids.is_none()).ok_or_else(invalid)?;
    let (storey, mut column) = column_at(ctx, &p)?;
    column.at = at;
    if !column.sizes_ok() {
        return Err(invalid());
    }
    refuse_double(ctx.snapshot(), storey, &column)?;
    let tongue = language(ctx);
    let name = name_of(p.name.as_deref())
        .unwrap_or_else(|| next_name(ctx.snapshot(), COLUMN, storey, &tongue));
    let id = create(ctx, COLUMN, Some(storey), column.values(&name))?;
    ensure_valid(ctx)?;
    ctx.set_selection_after(vec![id]);
    made(ctx, id)
}

/// Where the plan segments `a` and `b` cross, ends included.
fn crossing(a: [[f64; 2]; 2], b: [[f64; 2]; 2]) -> Option<[f64; 2]> {
    let d = [a[1][0] - a[0][0], a[1][1] - a[0][1]];
    let e = [b[1][0] - b[0][0], b[1][1] - b[0][1]];
    let den = d[0] * e[1] - d[1] * e[0];
    if den.abs() < 1.0e-9 {
        return None;
    }
    let f = [b[0][0] - a[0][0], b[0][1] - a[0][1]];
    let t = (f[0] * e[1] - f[1] * e[0]) / den;
    let s = (f[0] * d[1] - f[1] * d[0]) / den;
    // Grid lines are drawn a little long or short of the crossing.
    let (la, lb) = (d[0].hypot(d[1]), e[0].hypot(e[1]));
    let (ta, tb) = (0.001 / la.max(0.001), 0.001 / lb.max(0.001));
    (t >= -ta && t <= 1.0 + ta && s >= -tb && s <= 1.0 + tb)
        .then(|| [a[0][0] + t * d[0], a[0][1] + t * d[1]])
}

/// The grid lines of the building of `storey`: the named ones, else the selected ones, else all.
fn grid_lines(
    ctx: &Context<'_>,
    storey: ObjectId,
    given: Option<&[IdParam]>,
) -> Result<Vec<(ObjectId, Vec<[f64; 2]>)>> {
    let snapshot = ctx.snapshot();
    let building = spatial::get(snapshot, storey)
        .and_then(|s| s.header.owner)
        .ok_or_else(invalid)?;
    let wanted: BTreeSet<ObjectId> = match given {
        Some(list) => list.iter().map(|IdParam(id)| *id).collect(),
        None => ctx
            .selection()
            .iter()
            .copied()
            .filter(|id| spatial::type_of(snapshot, *id).as_deref() == Some(GRID))
            .collect(),
    };
    Ok(spatial::children(snapshot, GRID, building)
        .iter()
        .filter(|o| wanted.is_empty() || wanted.contains(&o.id))
        .take(MAX_MADE)
        .filter_map(|o| {
            let g = archbuilder_model::datum::Grid::from_values(&o.values)?;
            Some((o.id, g.points()))
        })
        .collect())
}

/// The crossings of the grid lines, each once.
fn crossings(lines: &[(ObjectId, Vec<[f64; 2]>)]) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = Vec::new();
    for (k, (_, a)) in lines.iter().enumerate() {
        for (_, b) in lines.iter().skip(k + 1) {
            for sa in a.windows(2) {
                for sb in b.windows(2) {
                    let (Ok(sa), Ok(sb)) = (sa.try_into(), sb.try_into()) else {
                        continue;
                    };
                    if let Some(p) = crossing(sa, sb)
                        && !out.iter().any(|q| (q[0] - p[0]).hypot(q[1] - p[1]) < 0.01)
                        && out.len() < MAX_MADE
                    {
                        out.push(p);
                    }
                }
            }
        }
    }
    out
}

/// The insertion points of the columns of `storey`.
fn columns_of(snapshot: &Snapshot, storey: ObjectId) -> Vec<[f64; 2]> {
    spatial::children(snapshot, COLUMN, storey)
        .iter()
        .filter_map(|o| Column::from_values(&o.values))
        .map(|c| c.at)
        .collect()
}

/// What the commands that place many members return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct MembersCreated {
    /// The new elements.
    pub members: Vec<IdParam>,
}

fn columns_at_grids(ctx: &mut Context<'_>, p: ColumnParams) -> Result<MembersCreated> {
    if p.at.is_some() || p.name.is_some() {
        return Err(invalid());
    }
    let (storey, template) = column_at(ctx, &p)?;
    if !template.sizes_ok() {
        return Err(invalid());
    }
    let lines = grid_lines(ctx, storey, p.grids.as_deref())?;
    let taken = columns_of(ctx.snapshot(), storey);
    let points: Vec<[f64; 2]> = crossings(&lines)
        .into_iter()
        .filter(|p| {
            !taken
                .iter()
                .any(|q| (q[0] - p[0]).hypot(q[1] - p[1]) < 0.05)
        })
        .collect();
    if points.is_empty() {
        return Err(Error::new(crate::error::codes::NO_GRID_CROSSING));
    }
    let tongue = language(ctx);
    let mut members = Vec::with_capacity(points.len());
    for at in points {
        let name = next_name(ctx.txn()?.snapshot(), COLUMN, storey, &tongue);
        let column = Column {
            at,
            ..template.clone()
        };
        members.push(create(ctx, COLUMN, Some(storey), column.values(&name))?);
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(members.clone());
    Ok(MembersCreated {
        members: members.into_iter().map(IdParam).collect(),
    })
}

/// Parameters of `archbuilder.column.attach_top`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AttachColumnTop {
    /// The columns; else the selected ones.
    #[serde(default)]
    pub columns: Option<Vec<IdParam>>,
    /// A level or a floor; without one the columns are detached and keep their height.
    #[serde(default)]
    pub to: Option<IdParam>,
}

fn attach_top(ctx: &mut Context<'_>, p: AttachColumnTop) -> Result<MembersCreated> {
    let snapshot = ctx.snapshot().clone();
    // A floor or level of the selection is the target when none is named.
    let selected = |key: &str| {
        ctx.selection()
            .iter()
            .copied()
            .find(|id| spatial::type_of(&snapshot, *id).as_deref() == Some(key))
    };
    let to =
        p.to.map(|IdParam(id)| id)
            .or_else(|| selected(FLOOR))
            .or_else(|| selected(LEVEL));
    let kind = to.and_then(|id| spatial::type_of(&snapshot, id));
    if to.is_some() && !matches!(kind.as_deref(), Some(FLOOR | LEVEL)) {
        return Err(invalid());
    }
    let ids: Vec<ObjectId> = match p.columns {
        Some(list) => list.into_iter().map(|IdParam(id)| id).collect(),
        None => ctx
            .selection()
            .iter()
            .copied()
            .filter(|id| spatial::type_of(&snapshot, *id).as_deref() == Some(COLUMN))
            .collect(),
    };
    if ids.is_empty() || ids.len() > MAX_MADE {
        return Err(Error::new(crate::error::codes::NOTHING_SELECTED));
    }
    for id in &ids {
        let object = expect(&snapshot, *id, COLUMN)?;
        let mut column = Column::from_values(&object.values).ok_or_else(invalid)?;
        let level = structural::level_of(&snapshot, &object).ok_or_else(invalid)?;
        if to.is_none() {
            // Detaching freezes the current height.
            let (base, top) = column.span(&snapshot, level).ok_or_else(invalid)?;
            column.height = top - base;
            column.top_host = None;
            column.top_level = None;
        } else if kind.as_deref() == Some(FLOOR) {
            column.top_host = to;
        } else {
            column.top_host = None;
            column.top_level = to;
        }
        let name = types::text(&object.values, 0)
            .unwrap_or_default()
            .to_owned();
        let mut values = column.values(&name);
        values.extend(object.values.iter().skip(values.len()).cloned());
        write_changes(ctx, COLUMN, &object, values)?;
    }
    ensure_valid(ctx)?;
    Ok(MembersCreated {
        members: ids.into_iter().map(IdParam).collect(),
    })
}

/// Parameters of `archbuilder.beam.create`, `archbuilder.brace.create` and
/// `archbuilder.beam.on_grids`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BeamParams {
    /// The start, `[x, y]` in meters.
    #[serde(default)]
    pub start: Option<[f64; 2]>,
    /// The end, `[x, y]` in meters.
    #[serde(default)]
    pub end: Option<[f64; 2]>,
    /// The name; else the first free `Beam <n>` of the storey.
    #[serde(default)]
    pub name: Option<String>,
    /// `beam.on_grids`: the grid lines; else the selected ones, else every grid of the building.
    #[serde(default)]
    pub grids: Option<Vec<IdParam>>,
    /// The storey whose level the heights are measured from.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The section: identifier, name or designation; `30x50` without one.
    #[serde(default)]
    pub section: Option<String>,
    /// The height of both ends above the storey's level; else the level above, else 3 m.
    #[serde(default)]
    pub z: Option<QuantityParam>,
    /// The height of the start, instead of `z`.
    #[serde(default)]
    pub start_z: Option<QuantityParam>,
    /// The height of the end, instead of `z`.
    #[serde(default)]
    pub end_z: Option<QuantityParam>,
    /// The roll of the section about the axis.
    #[serde(default)]
    pub rotation: Option<QuantityParam>,
    /// `top` (default), `center` or `bottom`: which height of the section the heights name.
    #[serde(default)]
    pub justify_z: Option<String>,
    /// `center` (default), `left` or `right`: the side of the section on the plan line.
    #[serde(default)]
    pub justify_y: Option<String>,
    /// How far the start reaches past its point.
    #[serde(default)]
    pub start_extension: Option<QuantityParam>,
    /// How far the end reaches past its point.
    #[serde(default)]
    pub end_extension: Option<QuantityParam>,
    /// `girder` (default), `joist`, `purlin`, `tie`, `grade` or `brace`.
    #[serde(default)]
    pub usage: Option<String>,
    /// Whether ends on columns are cut back to the column face; true when absent.
    #[serde(default)]
    pub cut_back: Option<bool>,
}

/// The storey and the beam the settings describe, without its plan points.
fn beam_of(ctx: &mut Context<'_>, s: &BeamParams, brace: bool) -> Result<(ObjectId, Beam)> {
    let storey = storey_for(ctx, s.storey)?;
    let level = spatial::storey_elevation(ctx.snapshot(), &storey);
    let above = spatial::level_above(ctx.snapshot(), &storey)
        .and_then(|l| types::meters(&l.values, types::level::ELEVATION))
        .map_or(DEFAULT_HEIGHT, |e| e - level);
    let z = meters(ctx, s.z.as_ref(), above)?;
    let start_z = meters(ctx, s.start_z.as_ref(), if brace { 0.0 } else { z })?;
    let end_z = meters(ctx, s.end_z.as_ref(), z)?;
    let usage = coded(
        s.usage.as_deref(),
        &BeamUsage::ALL,
        BeamUsage::name,
        if brace {
            BeamUsage::Brace
        } else {
            BeamUsage::Girder
        },
    )?;
    let justify_z = coded(
        s.justify_z.as_deref(),
        &VerticalJustification::ALL,
        VerticalJustification::name,
        if brace {
            VerticalJustification::Center
        } else {
            VerticalJustification::Top
        },
    )?;
    let justify_y = coded(
        s.justify_y.as_deref(),
        &LateralJustification::ALL,
        LateralJustification::name,
        LateralJustification::Center,
    )?;
    let default = if usage == BeamUsage::Brace {
        DEFAULT_BRACE_SECTION
    } else {
        DEFAULT_BEAM_SECTION
    };
    let section = ensure_section(ctx, s.section.as_deref().unwrap_or(default))?;
    let beam = Beam {
        start: [0.0, 0.0],
        end: [0.0, 0.0],
        start_z,
        end_z,
        rotation: radians(ctx, s.rotation.as_ref())?,
        justify_z,
        justify_y,
        start_extension: meters(ctx, s.start_extension.as_ref(), 0.0)?,
        end_extension: meters(ctx, s.end_extension.as_ref(), 0.0)?,
        usage,
        section,
        cut_back: s.cut_back.unwrap_or(true),
        bend: 0.0,
        holes: Vec::new(),
        kinks: Vec::new(),
    };
    Ok((storey.id, beam))
}

pub(crate) fn create_beam(
    ctx: &mut Context<'_>,
    p: BeamParams,
    brace: bool,
) -> Result<MemberCreated> {
    let (Some(start), Some(end), None) = (p.start, p.end, &p.grids) else {
        return Err(invalid());
    };
    let (storey, mut beam) = beam_of(ctx, &p, brace)?;
    beam.start = start;
    beam.end = end;
    if !beam.sizes_ok() {
        return Err(invalid());
    }
    let tongue = language(ctx);
    let name = name_of(p.name.as_deref())
        .unwrap_or_else(|| next_name(ctx.snapshot(), BEAM, storey, &tongue));
    let id = create(ctx, BEAM, Some(storey), beam.values(&name))?;
    ensure_valid(ctx)?;
    ctx.set_selection_after(vec![id]);
    made(ctx, id)
}

/// The distance along the segment `a`-`b` of the point `p` that lies on it.
fn on_segment(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> Option<f64> {
    let d = [b[0] - a[0], b[1] - a[1]];
    let length = d[0].hypot(d[1]);
    if length < 1.0e-6 {
        return None;
    }
    let along = ((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / length;
    let off = ((p[0] - a[0]) * d[1] - (p[1] - a[1]) * d[0]) / length;
    (off.abs() < 0.05 && along >= -0.05 && along <= length + 0.05).then_some(along)
}

fn beams_on_grids(ctx: &mut Context<'_>, p: BeamParams) -> Result<MembersCreated> {
    if p.start.is_some() || p.end.is_some() || p.name.is_some() {
        return Err(invalid());
    }
    let (storey, template) = beam_of(ctx, &p, false)?;
    let lines = grid_lines(ctx, storey, p.grids.as_deref())?;
    // Columns where there are some, else every crossing: the frame the beams sit on.
    let mut supports = columns_of(ctx.snapshot(), storey);
    if supports.is_empty() {
        supports = crossings(&lines);
    }
    let existing: Vec<([f64; 2], [f64; 2])> = spatial::children(ctx.snapshot(), BEAM, storey)
        .iter()
        .filter_map(|o| Beam::from_values(&o.values))
        .map(|b| (b.start, b.end))
        .collect();
    let same = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.05;
    let mut spans: Vec<([f64; 2], [f64; 2])> = Vec::new();
    for (_, points) in &lines {
        for segment in points.windows(2) {
            let &[a, b] = segment else { continue };
            let mut on: Vec<(f64, [f64; 2])> = supports
                .iter()
                .filter_map(|p| on_segment(a, b, *p).map(|d| (d, *p)))
                .collect();
            on.sort_by(|x, y| x.0.total_cmp(&y.0));
            for pair in on.windows(2) {
                let &[(d0, p0), (d1, p1)] = pair else {
                    continue;
                };
                let taken = existing
                    .iter()
                    .chain(&spans)
                    .any(|(s, e)| (same(*s, p0) && same(*e, p1)) || (same(*s, p1) && same(*e, p0)));
                if d1 - d0 > 0.1 && !taken && spans.len() < MAX_MADE {
                    spans.push((p0, p1));
                }
            }
        }
    }
    if spans.is_empty() {
        return Err(Error::new(crate::error::codes::NO_GRID_CROSSING));
    }
    let tongue = language(ctx);
    let mut members = Vec::with_capacity(spans.len());
    for (start, end) in spans {
        let beam = Beam {
            start,
            end,
            ..template.clone()
        };
        if !beam.sizes_ok() {
            return Err(invalid());
        }
        let name = next_name(ctx.txn()?.snapshot(), BEAM, storey, &tongue);
        members.push(create(ctx, BEAM, Some(storey), beam.values(&name))?);
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(members.clone());
    Ok(MembersCreated {
        members: members.into_iter().map(IdParam).collect(),
    })
}

/// Moves the structural elements `ids` under the plane motion `xf` (the modify commands).
pub(crate) fn move_elements(
    ctx: &mut Context<'_>,
    snapshot: &Snapshot,
    ids: &[ObjectId],
    xf: &Xform,
) -> Result<()> {
    for id in ids {
        let object = spatial::get(snapshot, *id).ok_or_else(invalid)?;
        let key = spatial::type_of(snapshot, *id).ok_or_else(invalid)?;
        let mut moved = structural::moved_values(&key, &object.values, xf).ok_or_else(invalid)?;
        if key == FOUNDATION
            && let Some(was) = Foundation::from_values(&object.values)
            && was.column.is_some_and(|c| ids.contains(&c))
            && let Some(mut now) = Foundation::from_values(&moved)
        {
            let [o, x, y] = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]].map(|p| xf.point(p));
            let mirrored = (x[0] - o[0]) * (y[1] - o[1]) < (x[1] - o[1]) * (y[0] - o[0]);
            now.rotation = if mirrored {
                -was.rotation
            } else {
                was.rotation
            };
            let name = types::text(&object.values, 0).unwrap_or_default();
            for (slot, value) in moved.iter_mut().zip(now.values(name)) {
                *slot = value;
            }
        }
        write_changes(ctx, &key, &object, moved)?;
    }
    Ok(())
}

/// Copies the structural elements `ids` moved by `xf`, onto `target` or their own storey. In
/// another storey the levels are that storey's own: a column that went up to a level goes up to
/// the level above its new storey, and no floor above is carried over.
pub(crate) fn copy_elements(
    ctx: &mut Context<'_>,
    snapshot: &Snapshot,
    ids: &[ObjectId],
    xf: &Xform,
    target: Option<ObjectId>,
) -> Result<Vec<ObjectId>> {
    let tongue = language(ctx);
    let mut out = Vec::new();
    for id in ids {
        let object = spatial::get(snapshot, *id).ok_or_else(invalid)?;
        let key = spatial::type_of(snapshot, *id).ok_or_else(invalid)?;
        if HOSTED.contains(&key.as_str()) {
            continue;
        }
        let storey = target.or(object.header.owner).ok_or_else(invalid)?;
        let own = if key == FOUNDATION {
            foundation::detached(snapshot, &object).ok_or_else(invalid)?
        } else {
            object.values.clone()
        };
        let mut values = structural::moved_values(&key, &own, xf).ok_or_else(invalid)?;
        if key == COLUMN && Some(storey) != object.header.owner {
            let mut column = Column::from_values(&values).ok_or_else(invalid)?;
            let height = structural::level_of(snapshot, &object)
                .and_then(|level| column.span(snapshot, level))
                .map_or(column.height, |(base, top)| top - base);
            column.height = height;
            column.top_host = None;
            if column.top_level.is_some() {
                let current = ctx.txn()?.snapshot().clone();
                column.top_level = spatial::get(&current, storey)
                    .and_then(|s| spatial::level_above(&current, &s))
                    .map(|l| l.id);
            }
            let kept = column.values("");
            values.splice(1..kept.len(), kept.into_iter().skip(1));
        }
        let name = next_name(ctx.txn()?.snapshot(), &key, storey, &tongue);
        if let Some(slot) = values.first_mut() {
            *slot = Some(Value::String(name));
        }
        let new = create(ctx, &key, Some(storey), values)?;
        out.push(new);
        // The reinforcement goes along with its column or beam.
        for kind in HOSTED {
            for set in spatial::objects(snapshot, kind) {
                if set.values.get(1) != Some(&Some(Value::Reference(*id))) {
                    continue;
                }
                let mut values = set.values.clone();
                if let Some(slot) = values.get_mut(1) {
                    *slot = Some(Value::Reference(new));
                }
                let name = next_name(ctx.txn()?.snapshot(), kind, storey, &tongue);
                if let Some(slot) = values.first_mut() {
                    *slot = Some(Value::String(name));
                }
                create(ctx, kind, Some(storey), values)?;
            }
        }
    }
    Ok(out)
}

/// The records that belong to a column or beam, naming it in their second field: they are copied
/// with it.
pub(crate) const HOSTED: [&str; 2] = [REBAR, CONNECTION];

/// Creates a pasted record of a [`HOSTED`] kind in `storey` under a new name.
pub(crate) fn paste_hosted(
    ctx: &mut Context<'_>,
    key: &str,
    mut values: Vec<Option<Value>>,
    storey: ObjectId,
) -> Result<ObjectId> {
    let tongue = language(ctx);
    let name = next_name(ctx.txn()?.snapshot(), key, storey, &tongue);
    if let Some(slot) = values.first_mut() {
        *slot = Some(Value::String(name));
    }
    create(ctx, key, Some(storey), values)
}

/// The positions of the section references in the record of type `key`.
pub(crate) fn section_slots(key: &str) -> &'static [usize] {
    match key {
        COLUMN => &[types::column::SECTION],
        BEAM => &[types::beam::SECTION],
        BEAM_SYSTEM => &[types::beam_system::SECTION],
        TRUSS => &[types::truss::SECTION, types::truss::WEB_SECTION],
        _ => &[],
    }
}

/// Creates a structural element from clipboard values in `storey`, moved by `xf`. A section this
/// document does not have is taken by name, else made from the values that came along (`sections`,
/// in the order of [`section_slots`]).
pub(crate) fn paste(
    ctx: &mut Context<'_>,
    key: &str,
    values: &[Option<Value>],
    sections: &[Vec<Option<Value>>],
    xf: &Xform,
    storey: ObjectId,
) -> Result<ObjectId> {
    let mut values = structural::moved_values(key, values, xf).ok_or_else(invalid)?;
    for (k, slot) in section_slots(key).iter().enumerate() {
        let known = matches!(values.get(*slot), Some(Some(Value::Reference(id)))
            if structural::section(ctx.txn()?.snapshot(), *id).is_some());
        if known {
            continue;
        }
        let section = sections
            .get(k)
            .and_then(|v| Section::from_values(v))
            .filter(Section::sizes_ok)
            .ok_or_else(invalid)?;
        let id = match find_section(ctx.txn()?.snapshot(), &section.name) {
            Some(id) => id,
            None => {
                let owner = crate::element_type::project(ctx.txn()?.snapshot())?;
                create(ctx, SECTION_TYPE, Some(owner), section.values())?
            }
        };
        if let Some(v) = values.get_mut(*slot) {
            *v = Some(Value::Reference(id));
        }
    }
    let tongue = language(ctx);
    let name = next_name(ctx.txn()?.snapshot(), key, storey, &tongue);
    if let Some(v) = values.first_mut() {
        *v = Some(Value::String(name));
    }
    create(ctx, key, Some(storey), values)
}

/// Sets the reference fields of a column or beam from the property grid: `section` takes an
/// identifier, a name or a designation; `top_level` a level's identifier or name, empty for none.
/// `false` when `field` is not one of them.
pub(crate) fn set_property(
    ctx: &mut Context<'_>,
    id: ObjectId,
    field: &str,
    value: &serde_json::Value,
) -> Result<bool> {
    let refused = || Error::new(crate::error::codes::VALUE_INVALID);
    let key = spatial::type_of(ctx.snapshot(), id);
    let value = match (key.as_deref(), field) {
        (Some(COLUMN | BEAM | BEAM_SYSTEM | TRUSS), "section")
        | (Some(TRUSS), "web_section")
        | (Some(BEAM_SYSTEM), "second_section" | "third_section") => {
            let text = value.as_str().ok_or_else(refused)?;
            Some(ensure_section(ctx, text)?)
        }
        (Some(COLUMN), "top_level") => {
            let text = value.as_str().ok_or_else(refused)?.trim();
            if text.is_empty() {
                None
            } else {
                let found = spatial::objects(ctx.snapshot(), LEVEL)
                    .into_iter()
                    .find(|l| {
                        l.id.to_string() == text
                            || types::text(&l.values, 0)
                                .is_some_and(|n| names::fold(n) == names::fold(text))
                    });
                Some(found.ok_or_else(refused)?.id)
            }
        }
        _ => return Ok(false),
    };
    ctx.txn()?
        .modify(id, FieldPath::new(field), value.map(Value::Reference))?;
    Ok(true)
}

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

fn two_points(first: Msg, second: Msg) -> PromptSequence {
    let point = || Accept::Point {
        dims: PointDims::Two,
    };
    PromptSequence::new()
        .step(PromptStep::new("start", first.message_id, point()))
        .step(PromptStep::new("end", second.message_id, point()))
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
#[allow(clippy::too_many_lines, reason = "one registration per command")]
pub fn register(registry: &mut Registry) -> Result<()> {
    let text = |m: Msg| m.message_id;
    registry.register(CommandSpec::new(
        SECTION_TYPE_DEFINE,
        text(Msg {
            message_id: "ab-cmd-section-type-define-label",
        }),
        text(Msg {
            message_id: "ab-cmd-section-type-define-description",
        }),
        |ctx: &mut Context<'_>, p: DefineSection| define_section(ctx, p),
    ))?;
    registry.register(
        CommandSpec::new(
            COLUMN_CREATE,
            text(Msg {
                message_id: "ab-cmd-column-create-label",
            }),
            text(Msg {
                message_id: "ab-cmd-column-create-description",
            }),
            |ctx: &mut Context<'_>, p: ColumnParams| create_column(ctx, p),
        )
        .with_prompts(PromptSequence::new().step(PromptStep::new(
            "at",
            text(Msg {
                message_id: "ab-prompt-column-at",
            }),
            Accept::Point {
                dims: PointDims::Two,
            },
        ))),
    )?;
    registry.register(CommandSpec::new(
        COLUMN_AT_GRIDS,
        text(Msg {
            message_id: "ab-cmd-column-at-grids-label",
        }),
        text(Msg {
            message_id: "ab-cmd-column-at-grids-description",
        }),
        |ctx: &mut Context<'_>, p: ColumnParams| columns_at_grids(ctx, p),
    ))?;
    registry.register(CommandSpec::new(
        COLUMN_ATTACH_TOP,
        text(Msg {
            message_id: "ab-cmd-column-attach-top-label",
        }),
        text(Msg {
            message_id: "ab-cmd-column-attach-top-description",
        }),
        |ctx: &mut Context<'_>, p: AttachColumnTop| attach_top(ctx, p),
    ))?;
    registry.register(
        CommandSpec::new(
            BEAM_CREATE,
            text(Msg {
                message_id: "ab-cmd-beam-create-label",
            }),
            text(Msg {
                message_id: "ab-cmd-beam-create-description",
            }),
            |ctx: &mut Context<'_>, p: BeamParams| create_beam(ctx, p, false),
        )
        .with_prompts(two_points(
            Msg {
                message_id: "ab-prompt-beam-start",
            },
            Msg {
                message_id: "ab-prompt-beam-end",
            },
        )),
    )?;
    registry.register(
        CommandSpec::new(
            BRACE_CREATE,
            text(Msg {
                message_id: "ab-cmd-brace-create-label",
            }),
            text(Msg {
                message_id: "ab-cmd-brace-create-description",
            }),
            |ctx: &mut Context<'_>, p: BeamParams| create_beam(ctx, p, true),
        )
        .with_prompts(two_points(
            Msg {
                message_id: "ab-prompt-brace-start",
            },
            Msg {
                message_id: "ab-prompt-brace-end",
            },
        )),
    )?;
    registry.register(CommandSpec::new(
        BEAM_ON_GRIDS,
        text(Msg {
            message_id: "ab-cmd-beam-on-grids-label",
        }),
        text(Msg {
            message_id: "ab-cmd-beam-on-grids-description",
        }),
        |ctx: &mut Context<'_>, p: BeamParams| beams_on_grids(ctx, p),
    ))
}
