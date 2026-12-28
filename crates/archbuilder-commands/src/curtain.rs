//! The commands of curtain walls: `archbuilder.curtain.type` (make or edit a curtain wall type:
//! grid rules, system panel, mullions), `archbuilder.curtain.grid_add`, `grid_remove` and
//! `grid_move` (per-wall grid edits; a move with no destination pins the line where it is) and
//! `archbuilder.curtain.panel` (a per-cell panel override, a door or window included). A curtain
//! wall itself is drawn with `archbuilder.wall.create` and a curtain type.
//!
//! The edits are authored data of the wall record, keyed by line and cell keys that do not depend
//! on positions; an override whose cell an edit dissolved is dropped in the same transaction.

use arc_base::{Dimension, Error, Result};
use arc_command::{
    CommandSpec, Context, IdParam, Permission, QuantityParam, Registry, UndoBehavior,
};
use arc_doc::FieldPath;
use archbuilder_model::curtain::{
    Carried, CellOverride, CurtainType, Derived, Direction, EditKind, GridEdit, Justify, Layout,
    MAX_EDITS, MAX_OVERRIDES, Mullion, MullionRole, MullionSpec, PanelInfo, PanelKind, Placement,
    Priority, Profile, RuleKind, Source, carry,
};
use archbuilder_model::error::codes as model;
use archbuilder_model::spatial;
use archbuilder_model::types::{self, DOOR_TYPE, WALL, WINDOW_TYPE};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::element_type::{create_curtain_type, set_curtain_type};
use crate::structure::{ensure_valid, expect};

/// The identifier of the command that makes or edits a curtain wall type.
pub const CURTAIN_TYPE: &str = "archbuilder.curtain.type";
/// The identifier of the command that places a curtain wall: `archbuilder.wall.create` with the
/// first curtain wall type (a standard one is made when the document has none).
pub const CURTAIN_WALL: &str = "archbuilder.curtain.wall";
/// The identifier of the command that adds a grid line.
pub const CURTAIN_GRID_ADD: &str = "archbuilder.curtain.grid_add";
/// The identifier of the command that removes a grid line or a segment of one.
pub const CURTAIN_GRID_REMOVE: &str = "archbuilder.curtain.grid_remove";
/// The identifier of the command that moves or pins a grid line.
pub const CURTAIN_GRID_MOVE: &str = "archbuilder.curtain.grid_move";
/// The identifier of the command that sets or clears the panel of a cell.
pub const CURTAIN_PANEL: &str = "archbuilder.curtain.panel";

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

fn pick<T: Copy>(all: &[(&str, T)], name: &str) -> Result<T> {
    all.iter()
        .find(|(n, _)| *n == name)
        .map(|(_, v)| *v)
        .ok_or_else(invalid)
}

fn rule_kinds() -> Vec<(&'static str, RuleKind)> {
    RuleKind::ALL.iter().map(|k| (k.name(), *k)).collect()
}

/// A grid rule as a command parameter; fields left out keep their value.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RuleParam {
    /// `fixed_distance`, `fixed_number`, `max_spacing` or `min_spacing`.
    #[serde(default)]
    pub kind: Option<String>,
    /// A distance in meters, or the number of interior lines for `fixed_number`.
    #[serde(default)]
    pub value: Option<f64>,
    /// `start`, `center` or `end`: where a fixed distance starts counting.
    #[serde(default)]
    pub justify: Option<String>,
    /// The shift of the origin of a fixed distance, or the stretch left free at the justified
    /// side of an equal division.
    #[serde(default)]
    pub offset: Option<QuantityParam>,
    /// How far the family of lines is turned, at most 60 degrees either way: a number in radians,
    /// a text in degrees or with a unit. Counter-clockwise in the elevation seen with the start of
    /// the baseline on the left.
    #[serde(default)]
    pub angle: Option<QuantityParam>,
}

/// A mullion specification as a command parameter; fields left out keep their value.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MullionParam {
    /// `none`, `rectangular` or `circular`.
    #[serde(default)]
    pub profile: Option<String>,
    /// The width across the grid line, or the diameter.
    #[serde(default)]
    pub width: Option<QuantityParam>,
    /// The depth across the wall.
    #[serde(default)]
    pub depth: Option<QuantityParam>,
}

/// Parameters of `archbuilder.curtain.type`: without `type` a new type is made from the standard
/// one with the given changes; with it that type changes, and every curtain wall of it with it.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CurtainTypeParams {
    /// The wall type to edit; omit it to make a new curtain wall type.
    #[serde(default, rename = "type")]
    pub element_type: Option<IdParam>,
    /// The name.
    #[serde(default)]
    #[schemars(length(min = 1, max = 256))]
    pub name: Option<String>,
    /// The rule of the vertical lines.
    #[serde(default)]
    pub vertical: Option<RuleParam>,
    /// The rule of the horizontal lines.
    #[serde(default)]
    pub horizontal: Option<RuleParam>,
    /// The system panel: `glazed`, `solid` or `empty`.
    #[serde(default)]
    pub panel: Option<String>,
    /// The thickness of a glazed or solid panel.
    #[serde(default)]
    pub panel_thickness: Option<QuantityParam>,
    /// The material of the panel.
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub material: Option<String>,
    /// The mullion on the lines between cells.
    #[serde(default)]
    pub interior: Option<MullionParam>,
    /// The mullion on the borders.
    #[serde(default)]
    pub border: Option<MullionParam>,
    /// The mullion where two curtain walls meet at a corner.
    #[serde(default)]
    pub corner: Option<MullionParam>,
    /// The continuous direction at a crossing: `vertical` or `horizontal`.
    #[serde(default)]
    pub priority: Option<String>,
}

/// What a curtain command returns.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct CurtainChanged {
    /// The type made or changed.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub element_type: Option<IdParam>,
    /// The curtain walls that changed with a type.
    pub walls: usize,
    /// The grid edits the wall holds now.
    pub edits: usize,
    /// The panel overrides the wall holds now.
    pub overrides: usize,
    /// The key of the line or cell the command made or changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

fn meters(ctx: &Context<'_>, p: &QuantityParam) -> Result<f64> {
    ctx.quantity(p, Dimension::LENGTH).map(|q| q.value())
}

fn apply_rule(
    ctx: &Context<'_>,
    rule: &mut archbuilder_model::curtain::GridRule,
    p: &RuleParam,
) -> Result<()> {
    if let Some(k) = &p.kind {
        rule.kind = pick(&rule_kinds(), k)?;
    }
    if let Some(v) = p.value {
        rule.value = v;
    }
    if let Some(j) = &p.justify {
        let all: Vec<_> = Justify::ALL.iter().map(|k| (k.name(), *k)).collect();
        rule.justify = pick(&all, j)?;
    }
    if let Some(o) = &p.offset {
        rule.offset = meters(ctx, o)?;
    }
    if let Some(a) = &p.angle {
        rule.angle = crate::angle(ctx, a)?;
    }
    Ok(())
}

fn apply_mullion(ctx: &Context<'_>, spec: &mut MullionSpec, p: &MullionParam) -> Result<()> {
    if let Some(k) = &p.profile {
        let all: Vec<_> = Profile::ALL.iter().map(|k| (k.name(), *k)).collect();
        spec.profile = pick(&all, k)?;
    }
    if let Some(w) = &p.width {
        spec.width = meters(ctx, w)?;
    }
    if let Some(d) = &p.depth {
        spec.depth = meters(ctx, d)?;
    }
    Ok(())
}

fn curtain_type(ctx: &mut Context<'_>, p: CurtainTypeParams) -> Result<CurtainChanged> {
    let existing = match &p.element_type {
        Some(IdParam(id)) => {
            let object = expect(ctx.snapshot(), *id, types::WALL_TYPE)?;
            Some((
                *id,
                CurtainType::from_values(&object.values).ok_or_else(|| {
                    Error::new(model::CURTAIN_NOT_CURTAIN).with_arg("name", id.to_string())
                })?,
            ))
        }
        None => None,
    };
    let mut ty = existing
        .as_ref()
        .map_or_else(CurtainType::standard, |(_, t)| t.clone());
    if let Some(r) = &p.vertical {
        apply_rule(ctx, &mut ty.vertical, r)?;
    }
    if let Some(r) = &p.horizontal {
        apply_rule(ctx, &mut ty.horizontal, r)?;
    }
    if let Some(k) = &p.panel {
        let all: Vec<_> = PanelKind::ALL.iter().map(|k| (k.name(), *k)).collect();
        ty.panel = pick(&all, k)?;
    }
    if let Some(t) = &p.panel_thickness {
        ty.panel_thickness = meters(ctx, t)?;
    }
    if let Some(m) = &p.material {
        ty.material.clone_from(m);
    }
    for (spec, param) in [
        (&mut ty.interior, &p.interior),
        (&mut ty.border, &p.border),
        (&mut ty.corner, &p.corner),
    ] {
        if let Some(m) = param {
            apply_mullion(ctx, spec, m)?;
        }
    }
    if let Some(k) = &p.priority {
        let all: Vec<_> = Priority::ALL.iter().map(|k| (k.name(), *k)).collect();
        ty.priority = pick(&all, k)?;
    }
    let (id, walls) = match existing {
        Some((id, _)) => (id, set_curtain_type(ctx, id, &ty, p.name.as_deref())?),
        None => (create_curtain_type(ctx, &ty, p.name.as_deref())?, 0),
    };
    ensure_valid(ctx)?;
    Ok(CurtainChanged {
        element_type: Some(IdParam(id)),
        walls,
        ..CurtainChanged::default()
    })
}

/// The curtain wall `id` with what it holds now.
struct Held {
    ty: CurtainType,
    length: f64,
    height: f64,
    edits: Vec<GridEdit>,
    overrides: Vec<CellOverride>,
}

fn held(ctx: &Context<'_>, id: arc_base::ObjectId) -> Result<Held> {
    let object = expect(ctx.snapshot(), id, WALL)?;
    let d = Derived::of(ctx.snapshot(), &object).ok_or_else(|| {
        Error::new(model::CURTAIN_NOT_CURTAIN).with_arg(
            "name",
            types::text(&object.values, 0)
                .unwrap_or_default()
                .to_owned(),
        )
    })?;
    Ok(Held {
        ty: d.ty,
        length: d.wall.length(),
        height: d.wall.height,
        edits: GridEdit::list(&object.values),
        overrides: CellOverride::list(&object.values),
    })
}

fn unknown(what: &str) -> Error {
    Error::new(model::CURTAIN_UNKNOWN).with_arg("name", what.to_owned())
}

/// Writes `edits` and, with them, the overrides whose cell the edits dissolved are dropped.
fn store(
    ctx: &mut Context<'_>,
    id: arc_base::ObjectId,
    old: &Held,
    edits: Vec<GridEdit>,
    key: Option<String>,
) -> Result<CurtainChanged> {
    if edits.len() > MAX_EDITS {
        return Err(Error::new(model::CURTAIN_LIMIT).with_arg("name", id.to_string()));
    }
    let before = Layout::of(&old.ty, &old.edits, old.length, old.height);
    let after = Layout::of(&old.ty, &edits, old.length, old.height);
    let overrides: Vec<CellOverride> = old
        .overrides
        .iter()
        .filter(|o| {
            after.cells.iter().any(|c| c.key == o.cell)
                || !before.cells.iter().any(|c| c.key == o.cell)
        })
        .cloned()
        .collect();
    let txn = ctx.txn()?;
    txn.modify(
        id,
        FieldPath::new("grid_edits"),
        Some(GridEdit::list_value(&edits)),
    )?;
    txn.modify(
        id,
        FieldPath::new("cell_overrides"),
        Some(CellOverride::list_value(&overrides)),
    )?;
    ensure_valid(ctx)?;
    Ok(CurtainChanged {
        edits: edits.len(),
        overrides: overrides.len(),
        key,
        ..CurtainChanged::default()
    })
}

fn next_key(edits: &[GridEdit]) -> i64 {
    edits.iter().map(|e| e.key).max().map_or(1, |k| k + 1)
}

fn direction(name: &str) -> Result<Direction> {
    let all: Vec<_> = Direction::ALL.iter().map(|k| (k.name(), *k)).collect();
    pick(&all, name)
}

fn span(
    ctx: &Context<'_>,
    from: &Option<QuantityParam>,
    until: &Option<QuantityParam>,
) -> Result<Option<(f64, f64)>> {
    match (from, until) {
        (None, None) => Ok(None),
        (Some(a), Some(b)) => {
            let (a, b) = (meters(ctx, a)?, meters(ctx, b)?);
            Ok(Some((a.min(b), a.max(b))))
        }
        _ => Err(invalid()),
    }
}

/// The first curtain wall type of the document, in name order.
#[must_use]
pub fn first_type(snapshot: &arc_doc::Snapshot) -> Option<arc_base::ObjectId> {
    all_types(snapshot).first().copied()
}

/// The curtain wall types of the document, in the order of the wall types.
#[must_use]
pub fn all_types(snapshot: &arc_doc::Snapshot) -> Vec<arc_base::ObjectId> {
    archbuilder_model::element_type::of_kind(
        snapshot,
        archbuilder_model::element_type::TypeKind::Wall,
    )
    .into_iter()
    .filter(|t| CurtainType::from_values(&t.values).is_some())
    .map(|t| t.id)
    .collect()
}

pub(crate) fn curtain_wall(
    ctx: &mut Context<'_>,
    mut p: crate::wall::CreateWall,
) -> Result<crate::wall::WallCreated> {
    if p.wall_type.as_deref().is_none_or(|t| t.trim().is_empty()) {
        let id = match first_type(ctx.snapshot()) {
            Some(id) => id,
            None => create_curtain_type(ctx, &CurtainType::standard(), None)?,
        };
        p.wall_type = Some(id.to_string());
    }
    let made = crate::wall::create_wall(ctx, p)?;
    let id = made.wall.0;
    let snapshot = ctx.txn()?.snapshot().clone();
    if !archbuilder_model::curtain::is_curtain(&snapshot, &expect(&snapshot, id, WALL)?) {
        return Err(Error::new(model::CURTAIN_NOT_CURTAIN).with_arg("name", id.to_string()));
    }
    Ok(made)
}

/// Parameters of `archbuilder.curtain.grid_add`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GridAdd {
    /// The curtain wall.
    pub wall: IdParam,
    /// `vertical` (divides the baseline) or `horizontal` (divides the height).
    pub direction: String,
    /// The position: along the baseline from its start, or above the base.
    pub at: QuantityParam,
    /// With `until`: the segment along the other axis the line is limited to; else it spans the
    /// whole wall.
    #[serde(default)]
    pub from: Option<QuantityParam>,
    /// The end of the segment.
    #[serde(default)]
    pub until: Option<QuantityParam>,
}

fn grid_add(ctx: &mut Context<'_>, p: GridAdd) -> Result<CurtainChanged> {
    let IdParam(id) = p.wall;
    let old = held(ctx, id)?;
    let dir = direction(&p.direction)?;
    let at = meters(ctx, &p.at)?;
    let extent = if dir == Direction::Vertical {
        old.length
    } else {
        old.height
    };
    if !(at.is_finite() && at > 0.0 && at < extent) {
        return Err(invalid());
    }
    let key = next_key(&old.edits);
    let mut edits = old.edits.clone();
    edits.push(GridEdit {
        key,
        direction: dir,
        kind: EditKind::Add,
        line: String::new(),
        at,
        span: span(ctx, &p.from, &p.until)?,
    });
    store(ctx, id, &old, edits, Some(format!("a{key}")))
}

/// Parameters of `archbuilder.curtain.grid_remove`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GridRemove {
    /// The curtain wall.
    pub wall: IdParam,
    /// `vertical` or `horizontal`.
    pub direction: String,
    /// The key of the line, as the property grid and `inspect` list it.
    pub line: String,
    /// With `until`: remove only the segment of the line between them, along the other axis.
    #[serde(default)]
    pub from: Option<QuantityParam>,
    /// The end of the segment.
    #[serde(default)]
    pub until: Option<QuantityParam>,
}

fn line_exists(old: &Held, dir: Direction, line: &str) -> bool {
    let layout = Layout::of(&old.ty, &old.edits, old.length, old.height);
    let lines = if dir == Direction::Vertical {
        &layout.vertical
    } else {
        &layout.horizontal
    };
    lines.iter().any(|l| !l.border && l.key == line)
}

fn grid_remove(ctx: &mut Context<'_>, p: GridRemove) -> Result<CurtainChanged> {
    let IdParam(id) = p.wall;
    let old = held(ctx, id)?;
    let dir = direction(&p.direction)?;
    if !line_exists(&old, dir, &p.line) {
        return Err(unknown(&p.line));
    }
    let key = next_key(&old.edits);
    let mut edits = old.edits.clone();
    edits.push(GridEdit {
        key,
        direction: dir,
        kind: EditKind::Remove,
        line: p.line.clone(),
        at: 0.0,
        span: span(ctx, &p.from, &p.until)?,
    });
    store(ctx, id, &old, edits, Some(p.line))
}

/// Parameters of `archbuilder.curtain.grid_move`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GridMove {
    /// The curtain wall.
    pub wall: IdParam,
    /// `vertical` or `horizontal`.
    pub direction: String,
    /// The key of the line.
    pub line: String,
    /// The new position; omit it to pin the line where it is, so it stays when the rule changes.
    #[serde(default)]
    pub to: Option<QuantityParam>,
}

fn grid_move(ctx: &mut Context<'_>, p: GridMove) -> Result<CurtainChanged> {
    let IdParam(id) = p.wall;
    let old = held(ctx, id)?;
    let dir = direction(&p.direction)?;
    let layout = Layout::of(&old.ty, &old.edits, old.length, old.height);
    let lines = if dir == Direction::Vertical {
        &layout.vertical
    } else {
        &layout.horizontal
    };
    let current = lines
        .iter()
        .find(|l| !l.border && l.key == p.line)
        .ok_or_else(|| unknown(&p.line))?
        .at;
    let to = match &p.to {
        Some(q) => meters(ctx, q)?,
        None => current,
    };
    let extent = if dir == Direction::Vertical {
        old.length
    } else {
        old.height
    };
    if !(to.is_finite() && to > 0.0 && to < extent) {
        return Err(invalid());
    }
    let key = next_key(&old.edits);
    // A line added by an edit moves by changing that edit; others get a move edit.
    let mut edits = old.edits.clone();
    edits.push(GridEdit {
        key,
        direction: dir,
        kind: EditKind::Move,
        line: p.line.clone(),
        at: to,
        span: None,
    });
    store(ctx, id, &old, edits, Some(p.line))
}

/// Parameters of `archbuilder.curtain.panel`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PanelSet {
    /// The curtain wall.
    pub wall: IdParam,
    /// The key of the cell, as the property grid and `inspect` list it.
    pub cell: String,
    /// `glazed`, `solid`, `empty`, `door`, `window`, or `default` to clear the override.
    pub panel: String,
    /// For `door` and `window`: the door or window type; else a plain one.
    #[serde(default, rename = "type")]
    pub element_type: Option<IdParam>,
}

fn panel_set(ctx: &mut Context<'_>, p: PanelSet) -> Result<CurtainChanged> {
    let IdParam(id) = p.wall;
    let old = held(ctx, id)?;
    let layout = Layout::of(&old.ty, &old.edits, old.length, old.height);
    if !layout.cells.iter().any(|c| c.key == p.cell) {
        return Err(unknown(&p.cell));
    }
    let mut overrides: Vec<CellOverride> = old
        .overrides
        .iter()
        .filter(|o| o.cell != p.cell)
        .cloned()
        .collect();
    if p.panel != "default" {
        let all: Vec<_> = PanelKind::ALL.iter().map(|k| (k.name(), *k)).collect();
        let kind = pick(&all, &p.panel)?;
        let type_id = match (&p.element_type, kind) {
            (Some(IdParam(t)), PanelKind::Door | PanelKind::Window) => {
                let want = if kind == PanelKind::Door {
                    DOOR_TYPE
                } else {
                    WINDOW_TYPE
                };
                if spatial::type_of(ctx.snapshot(), *t).as_deref() != Some(want) {
                    return Err(unknown(&t.to_string()));
                }
                Some(*t)
            }
            (Some(_), _) => return Err(invalid()),
            (None, _) => None,
        };
        overrides.push(CellOverride {
            cell: p.cell.clone(),
            panel: kind,
            type_id,
        });
    }
    if overrides.len() > MAX_OVERRIDES {
        return Err(Error::new(model::CURTAIN_LIMIT).with_arg("name", id.to_string()));
    }
    ctx.txn()?.modify(
        id,
        FieldPath::new("cell_overrides"),
        Some(CellOverride::list_value(&overrides)),
    )?;
    ensure_valid(ctx)?;
    Ok(CurtainChanged {
        edits: old.edits.len(),
        overrides: overrides.len(),
        key: Some(p.cell),
        ..CurtainChanged::default()
    })
}

// ----- the schedule of panels and mullions ------------------------------------------------------

/// The identifier of the command that lists the panels and mullions of curtain walls.
pub const CURTAIN_SCHEDULE: &str = "archbuilder.curtain.schedule";

/// One panel row of a schedule.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PanelRow {
    /// The cell key; stable across regeneration.
    pub key: String,
    /// `glazed`, `solid`, `empty`, `door` or `window`.
    pub kind: String,
    /// The name of the door or window type of a door or window panel.
    #[serde(rename = "type")]
    pub type_name: Option<String>,
    /// The material of the type's panel.
    pub material: String,
    /// The thickness of a glazed or solid panel, in meters.
    pub thickness: f64,
    /// The clear width in meters (of the bounding box for a panel of a turned grid).
    pub width: f64,
    /// The clear height in meters (of the bounding box for a panel of a turned grid).
    pub height: f64,
    /// The clear area in square meters.
    pub area: f64,
    /// Whether the cell has a panel override.
    pub overridden: bool,
    /// Whether the cell is cut by a turned grid, so that it is not a rectangle.
    pub turned: bool,
    /// How far the arc of an arc wall's middle bows from the flat panel, in meters; 0 for a
    /// panel of a straight wall.
    pub chord_deviation: f64,
}

/// One mullion row of a schedule.
#[derive(Debug, Serialize, JsonSchema)]
pub struct MullionRow {
    /// The mullion key; stable across regeneration.
    pub key: String,
    /// `interior`, `border` or `corner`.
    pub role: String,
    /// Whether it stands upright (otherwise it runs along the baseline).
    pub vertical: bool,
    /// `rectangular` or `circular`.
    pub profile: String,
    /// The width across the grid line, or the diameter, in meters.
    pub width: f64,
    /// The depth across the wall, in meters.
    pub depth: f64,
    /// The length along its axis, in meters.
    pub length: f64,
}

/// The panels and mullions of one curtain wall.
#[derive(Debug, Serialize, JsonSchema)]
pub struct WallSchedule {
    /// The wall.
    pub id: String,
    /// The wall's name.
    pub name: String,
    /// The name of the curtain wall type.
    #[serde(rename = "type")]
    pub type_name: String,
    /// The panels, in the order of the cells.
    pub panels: Vec<PanelRow>,
    /// The mullions.
    pub mullions: Vec<MullionRow>,
    /// The total clear area of the panels that are not empty, in square meters.
    pub panel_area: f64,
    /// The total length of the mullions, in meters.
    pub mullion_length: f64,
}

/// The schedule rows of the curtain walls of `snapshot`, or of the one wall `only`, in the order
/// of the walls' names. Derived from the document, never stored.
#[must_use]
pub fn schedule(
    snapshot: &arc_doc::Snapshot,
    only: Option<arc_base::ObjectId>,
) -> Vec<WallSchedule> {
    let mut walls: Vec<_> = spatial::objects(snapshot, WALL)
        .into_iter()
        .filter(|w| only.is_none_or(|id| w.id == id))
        .filter_map(|w| Some((w.clone(), Derived::of(snapshot, &w)?)))
        .collect();
    walls.sort_by(|a, b| {
        let name = |o: &arc_doc::Object| types::text(&o.values, 0).unwrap_or_default().to_owned();
        name(&a.0).cmp(&name(&b.0)).then(a.0.id.cmp(&b.0.id))
    });
    walls
        .into_iter()
        .map(|(object, d)| {
            let panels: Vec<PanelRow> = d
                .panels
                .iter()
                .map(|p| PanelRow {
                    key: p.key.clone(),
                    kind: p.kind.name().to_owned(),
                    type_name: p.type_ref.as_ref().map(|(_, name)| name.clone()),
                    material: d.ty.material.clone(),
                    thickness: d.ty.panel_thickness,
                    width: p.width(),
                    height: p.height(),
                    area: p.area(),
                    overridden: p.overridden,
                    turned: p.outline.is_some(),
                    chord_deviation: p.deviation,
                })
                .collect();
            let mullions: Vec<MullionRow> = d
                .mullions
                .iter()
                .map(|m| MullionRow {
                    key: m.key.clone(),
                    role: match m.role {
                        MullionRole::Interior => "interior",
                        MullionRole::Border => "border",
                        MullionRole::Corner => "corner",
                    }
                    .to_owned(),
                    vertical: m.vertical,
                    profile: m.spec.profile.name().to_owned(),
                    width: m.spec.width,
                    depth: m.spec.depth,
                    length: m.length(),
                })
                .collect();
            WallSchedule {
                id: object.id.to_string(),
                name: types::text(&object.values, 0)
                    .unwrap_or_default()
                    .to_owned(),
                type_name: archbuilder_model::element_type::type_of(
                    snapshot,
                    archbuilder_model::element_type::TypeKind::Wall,
                    &object.values,
                )
                .map(|t| archbuilder_model::element_type::name(&t).to_owned())
                .unwrap_or_default(),
                panel_area: d
                    .panels
                    .iter()
                    .filter(|p| p.kind != PanelKind::Empty)
                    .map(PanelInfo::area)
                    .sum(),
                mullion_length: d.mullions.iter().map(Mullion::length).sum(),
                panels,
                mullions,
            }
        })
        .collect()
}

/// Parameters of `archbuilder.curtain.schedule`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduleParams {
    /// One curtain wall; every curtain wall of the document when absent.
    #[serde(default)]
    pub wall: Option<IdParam>,
}

/// What `archbuilder.curtain.schedule` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ScheduleRows {
    /// The curtain walls with their rows.
    pub walls: Vec<WallSchedule>,
}

fn curtain_schedule(ctx: &mut Context<'_>, p: ScheduleParams) -> Result<ScheduleRows> {
    let only = p.wall.map(|IdParam(id)| id);
    if let Some(id) = only {
        let object = expect(ctx.snapshot(), id, WALL)?;
        if !archbuilder_model::curtain::is_curtain(ctx.snapshot(), &object) {
            return Err(Error::new(model::CURTAIN_NOT_CURTAIN).with_arg("name", id.to_string()));
        }
    }
    Ok(ScheduleRows {
        walls: schedule(ctx.snapshot(), only),
    })
}

/// A curtain wall read for a split or merge: its name, what it holds and its size.
struct Part {
    name: String,
    edits: Vec<GridEdit>,
    overrides: Vec<CellOverride>,
    length: f64,
}

fn part(snapshot: &arc_doc::Snapshot, id: arc_base::ObjectId) -> Option<(Part, CurtainType, f64)> {
    let object = spatial::get(snapshot, id)?;
    let d = Derived::of(snapshot, &object)?;
    let name = types::text(&object.values, 0)
        .unwrap_or_default()
        .to_owned();
    Some((
        Part {
            name,
            edits: GridEdit::list(&object.values),
            overrides: CellOverride::list(&object.values),
            length: d.wall.length(),
        },
        d.ty,
        d.wall.height,
    ))
}

/// The grid edits and panel overrides that the new walls kept, by wall and key, are not reported;
/// the rest of each part's are, as `[wall name, what]`.
fn unkept(parts: &[&Part], carried: &[&Carried]) -> Vec<[String; 2]> {
    let mut out = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        for e in &p.edits {
            if !carried.iter().any(|c| c.kept_edits.contains(&(i, e.key))) {
                out.push([p.name.clone(), format!("edit {}", e.key)]);
            }
        }
        for o in &p.overrides {
            let kept = |c: &&Carried| c.kept_cells.iter().any(|k| k.0 == i && k.1 == o.cell);
            if !carried.iter().any(kept) {
                out.push([p.name.clone(), format!("cell {}", o.cell)]);
            }
        }
    }
    out
}

/// What splitting the curtain wall `id` between `low` and `high` along its baseline gives its
/// two pieces, and what neither keeps; `None` when the wall is not a curtain wall.
pub(crate) fn split_carry(
    snapshot: &arc_doc::Snapshot,
    id: arc_base::ObjectId,
    low: f64,
    high: f64,
) -> Option<([Carried; 2], Vec<[String; 2]>)> {
    let (p, ty, height) = part(snapshot, id)?;
    let source = Source {
        edits: &p.edits,
        overrides: &p.overrides,
        length: p.length,
    };
    let at = |from, to, shift| Placement {
        from,
        to,
        shift,
        reversed: false,
    };
    let first = carry(&ty, low, height, &[(source, at(0.0, low, 0.0))]);
    let second = carry(
        &ty,
        p.length - high,
        height,
        &[(source, at(high, p.length, -high))],
    );
    let lost = unkept(&[&p], &[&first, &second]);
    Some(([first, second], lost))
}

/// What merging the curtain wall `b` into `a` gives the merged wall, and what it does not keep;
/// `ea` and `eb` are the shared ends (0 start, 1 end) of `a` and `b`. `None` when `a` is not a
/// curtain wall.
pub(crate) fn merge_carry(
    snapshot: &arc_doc::Snapshot,
    a: arc_base::ObjectId,
    b: arc_base::ObjectId,
    (ea, eb): (u8, u8),
) -> Option<(Carried, Vec<[String; 2]>)> {
    let (pa, ty, height) = part(snapshot, a)?;
    let (pb, _, _) = part(snapshot, b)?;
    let (la, lb) = (pa.length, pb.length);
    let a_place = Placement {
        from: 0.0,
        to: la,
        shift: if ea == 1 { 0.0 } else { lb },
        reversed: false,
    };
    // b keeps its direction when it runs on from the shared end (a ends there and b starts there,
    // or a starts there and b ends there); otherwise it is mirrored.
    let b_place = match (ea, eb) {
        (1, 0) => (la, false),
        (1, _) => (la + lb, true),
        (_, 0) => (lb, true),
        _ => (0.0, false),
    };
    let b_place = Placement {
        from: 0.0,
        to: lb,
        shift: b_place.0,
        reversed: b_place.1,
    };
    let sa = Source {
        edits: &pa.edits,
        overrides: &pa.overrides,
        length: la,
    };
    let sb = Source {
        edits: &pb.edits,
        overrides: &pb.overrides,
        length: lb,
    };
    let carried = carry(&ty, la + lb, height, &[(sa, a_place), (sb, b_place)]);
    let lost = unkept(&[&pa, &pb], &[&carried]);
    Some((carried, lost))
}

/// Writes what a split or merge carried over to the curtain wall `id`.
pub(crate) fn write_carried(
    ctx: &mut Context<'_>,
    id: arc_base::ObjectId,
    carried: &Carried,
) -> Result<()> {
    let txn = ctx.txn()?;
    txn.modify(
        id,
        FieldPath::new("grid_edits"),
        Some(GridEdit::list_value(&carried.edits)),
    )?;
    txn.modify(
        id,
        FieldPath::new("cell_overrides"),
        Some(CellOverride::list_value(&carried.overrides)),
    )?;
    Ok(())
}

struct Msg {
    message_id: &'static str,
}

fn spec<P, R, F>(id: &str, label: Msg, description: Msg, run: F) -> CommandSpec
where
    P: serde::de::DeserializeOwned + JsonSchema,
    R: Serialize + JsonSchema,
    F: Fn(&mut Context<'_>, P) -> Result<R> + Send + Sync + 'static,
{
    CommandSpec::new(id, label.message_id, description.message_id, run)
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        spec(
            CURTAIN_SCHEDULE,
            Msg {
                message_id: "ab-cmd-curtain-schedule-label",
            },
            Msg {
                message_id: "ab-cmd-curtain-schedule-description",
            },
            curtain_schedule,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    for s in [
        spec(
            CURTAIN_TYPE,
            Msg {
                message_id: "ab-cmd-curtain-type-label",
            },
            Msg {
                message_id: "ab-cmd-curtain-type-description",
            },
            curtain_type,
        ),
        spec(
            CURTAIN_WALL,
            Msg {
                message_id: "ab-cmd-curtain-wall-label",
            },
            Msg {
                message_id: "ab-cmd-curtain-wall-description",
            },
            curtain_wall,
        ),
        spec(
            CURTAIN_GRID_ADD,
            Msg {
                message_id: "ab-cmd-curtain-grid-add-label",
            },
            Msg {
                message_id: "ab-cmd-curtain-grid-add-description",
            },
            grid_add,
        ),
        spec(
            CURTAIN_GRID_REMOVE,
            Msg {
                message_id: "ab-cmd-curtain-grid-remove-label",
            },
            Msg {
                message_id: "ab-cmd-curtain-grid-remove-description",
            },
            grid_remove,
        ),
        spec(
            CURTAIN_GRID_MOVE,
            Msg {
                message_id: "ab-cmd-curtain-grid-move-label",
            },
            Msg {
                message_id: "ab-cmd-curtain-grid-move-description",
            },
            grid_move,
        ),
        spec(
            CURTAIN_PANEL,
            Msg {
                message_id: "ab-cmd-curtain-panel-label",
            },
            Msg {
                message_id: "ab-cmd-curtain-panel-description",
            },
            panel_set,
        ),
    ] {
        registry.register(s)?;
    }
    Ok(())
}
