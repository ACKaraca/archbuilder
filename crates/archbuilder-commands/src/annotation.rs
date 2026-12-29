//! The commands of the detail layer of a plan view: `archbuilder.annotation.dimension`,
//! `archbuilder.annotation.wall_dimension`, `archbuilder.annotation.text`,
//! `archbuilder.annotation.tag`, `archbuilder.annotation.tag_all`, `archbuilder.annotation.set`,
//! `archbuilder.annotation.reattach` and `archbuilder.annotation.delete`.
//!
//! An annotation belongs to a plan view and never changes the model ([`archbuilder_model::annotation`]).
//! Every command is one transaction, so one undo step, and a command that works on a list of
//! objects (`archbuilder.object.delete`, `archbuilder.property.set`, the modify commands) refuses a
//! list that mixes annotations with model elements ([`reject_mixed`]): the context decides what an
//! edit changes. Annotations are never rebound by proximity: [`reattach`] picks a new anchor
//! explicitly and is the only way an orphaned annotation resolves again.

use std::sync::Arc;

use arc_base::{Error, ObjectId, Result};
use arc_command::prompt::{
    Accept, PointDims, Prompt, PromptInput, PromptMachine, PromptState, Step,
};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::{FieldPath, Snapshot};
use archbuilder_model::annotation::{
    self as model, Anchor, Annotation, Hold, Kind, Role, Style, TagShape,
};
use archbuilder_model::spatial;
use archbuilder_model::types::{self, ANNOTATION, DOOR, GRID, STOREY, WALL, WINDOW};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::structure::{create, ensure_valid, expect};

/// The identifier of the command that makes a dimension.
pub const DIMENSION: &str = "archbuilder.annotation.dimension";
/// The identifier of the command that dimensions a wall with its openings and crossing walls.
pub const WALL_DIMENSION: &str = "archbuilder.annotation.wall_dimension";
/// The identifier of the command that makes a text note.
pub const TEXT: &str = "archbuilder.annotation.text";
/// The identifier of the command that tags a door or window.
pub const TAG: &str = "archbuilder.annotation.tag";
/// The identifier of the command that gives the look of one tag to the others of its kind.
pub const TAG_MATCH: &str = "archbuilder.annotation.tag_match";
/// The id of the command that marks the elevation of a point of a section or elevation.
pub const SPOT: &str = "archbuilder.annotation.spot_elevation";
/// The identifier of the command that tags every door and window of a view that has no tag.
pub const TAG_ALL: &str = "archbuilder.annotation.tag_all";
/// The identifier of the command that moves tags apart.
pub const ARRANGE: &str = "archbuilder.annotation.arrange";
/// The identifier of the command that changes an annotation.
pub const SET: &str = "archbuilder.annotation.set";
/// The identifier of the command that picks a new anchor for an annotation.
pub const REATTACH: &str = "archbuilder.annotation.reattach";
/// The identifier of the command that deletes annotations.
pub const DELETE: &str = "archbuilder.annotation.delete";

/// The default offset of a tag from the insertion point it names, in meters.
pub const TAG_OFFSET: [f64; 2] = [0.0, 0.8];
/// The most annotations one call deletes or makes.
const MAX_BATCH: usize = 10_000;
/// The most tags one call moves apart.
const MAX_ARRANGED: usize = 2_000;

/// Refuses a list that holds annotations and model elements together.
///
/// # Errors
/// `ab.cmd.annotation_mixed`.
pub(crate) fn reject_mixed(snapshot: &Snapshot, ids: &[ObjectId]) -> Result<()> {
    let (annotations, others) = model::split(snapshot, ids);
    if annotations.is_empty() || others.is_empty() {
        Ok(())
    } else {
        Err(Error::new(codes::ANNOTATION_MIXED)
            .with_arg("annotations", annotations.len().to_string())
            .with_arg("others", others.len().to_string()))
    }
}

/// Deletes the annotations among the selection: the selection holds annotations only (a mix is
/// refused before this).
pub(crate) fn delete_selected(ctx: &mut Context<'_>) -> Result<usize> {
    let ids: Vec<ObjectId> = ctx.selection().to_vec();
    reject_mixed(ctx.snapshot(), &ids)?;
    delete_all(ctx, &ids)
}

/// Whether `id` got nothing but another name, number or mark: that moves no element, and a storey
/// with new numbers takes hundreds of such commands.
fn only_renamed(base: &Snapshot, now: &Snapshot, id: ObjectId) -> bool {
    let (Some(old), Some(new)) = (spatial::get(base, id), spatial::get(now, id)) else {
        return false;
    };
    let Some(declared) = spatial::type_of(now, id).and_then(|key| now.registry().get(&key)) else {
        return false;
    };
    old.header.owner == new.header.owner
        && old.values.len() == new.values.len()
        && declared
            .schema
            .fields
            .iter()
            .zip(old.values.iter().zip(&new.values))
            .all(|(field, (a, b))| {
                a == b || ["name", "number", "mark"].contains(&field.name.as_str())
            })
}

/// Whether the transaction's change of the object `id` moves no element that stood before it:
/// views, paper and circuits move none, and neither does a new element that no other is shaped
/// by. A drawing set and the services of a building make hundreds of them.
fn moves_nothing(base: &Snapshot, now: &Snapshot, id: ObjectId) -> bool {
    let Some(key) = spatial::type_of(now, id) else {
        return false;
    };
    let new = spatial::get(base, id).is_none();
    match key.as_str() {
        types::PLAN_VIEW
        | types::SHEET
        | types::SHEET_VIEWPORT
        | types::SHEET_ITEM
        | types::SCHEDULE
        | types::CIRCUIT => true,
        // A section that moves has other points for what it cuts.
        types::MODEL_VIEW if !new => {
            let line = |s| archbuilder_model::model_view::settings(s, id).map(|v| v.line);
            line(base) == line(now)
        }
        types::MODEL_VIEW
        | types::COMPONENT
        | types::RUN
        | types::BEAM
        | types::COLUMN
        | types::FOUNDATION
        | types::ROOM => new,
        _ => false,
    }
}

/// Brings the last known point of every anchor of every annotation up to where its element is now,
/// in the transaction of the model edit that moved it, so an annotation orphaned later draws where
/// its element last was and undo restores both together. Nothing runs for a transaction that
/// itself touches annotations, and a document without annotations costs one lookup.
pub(crate) fn refresh_anchors(ctx: &mut Context<'_>) -> Result<()> {
    let txn = ctx.txn()?;
    let snapshot = txn.snapshot().clone();
    if txn
        .touched()
        .keys()
        .any(|id| spatial::type_of(&snapshot, *id).as_deref() == Some(ANNOTATION))
    {
        return Ok(());
    }
    let mut joined = Vec::new();
    let still = txn.touched().keys().all(|id| {
        // A join shapes its two bodies and no other.
        if spatial::type_of(&snapshot, *id).as_deref() == Some(types::BODY_JOIN) {
            let join =
                spatial::get(&snapshot, *id).and_then(|o| archbuilder_model::bodies::Join::of(&o));
            joined.extend(join.iter().flat_map(|j| [j.first, j.second]));
            return join.is_some();
        }
        moves_nothing(txn.base(), &snapshot, *id) || only_renamed(txn.base(), &snapshot, *id)
    });
    if still && joined.is_empty() {
        return Ok(());
    }
    for object in spatial::objects(&snapshot, ANNOTATION) {
        let Some(mut a) = Annotation::from_values(&object.values) else {
            continue;
        };
        let of_joined = |id: Option<ObjectId>| id.is_some_and(|id| joined.contains(&id));
        if still
            && !a
                .anchors
                .iter()
                .any(|n| of_joined(n.object) || of_joined(n.other))
        {
            continue;
        }
        if a.anchors
            .iter()
            .any(|n| n.role == Role::Free && n.object.is_some())
        {
            go_along(txn, &snapshot, &object, a)?;
            continue;
        }
        let mut moved = false;
        for anchor in &mut a.anchors {
            if let Some(now) = model::resolve(&snapshot, anchor)
                && now != anchor.at
            {
                anchor.at = now;
                moved = true;
            }
        }
        if moved {
            let list = arc_doc::Value::List(a.anchors.iter().map(Anchor::value).collect());
            txn.modify(object.id, FieldPath::new("anchors"), Some(list))?;
        }
    }
    Ok(())
}

/// Moves and turns the detail item `a` as its element went since before the transaction.
fn go_along(
    txn: &mut arc_doc::Txn,
    now: &arc_doc::Snapshot,
    object: &arc_doc::Object,
    a: Annotation,
) -> Result<()> {
    let (Some(view), Some(element)) =
        (object.header.owner, a.anchors.iter().find_map(|n| n.object))
    else {
        return Ok(());
    };
    let (Some((from, was)), Some((to, is))) = (
        model::stand(txn.base(), view, element),
        model::stand(now, view, element),
    ) else {
        return Ok(());
    };
    if from == to && was == is {
        return Ok(());
    }
    let (sin, cos) = (is - was).sin_cos();
    let moved = |p: [f64; 2]| {
        let d = [p[0] - from[0], p[1] - from[1]];
        [
            to[0] + d[0] * cos - d[1] * sin,
            to[1] + d[0] * sin + d[1] * cos,
        ]
    };
    let mut new = a.clone();
    for n in &mut new.anchors {
        n.at = moved(n.at);
    }
    new.position = a.position.map(moved);
    new.rotation = a.rotation + (is - was);
    let decl = now.registry().get(ANNOTATION);
    let names = decl.iter().flat_map(|d| d.schema.fields.iter());
    for ((field, value), old) in names.zip(new.values()).zip(a.values()) {
        if value != old {
            txn.modify(object.id, FieldPath::new(field.name.as_str()), value)?;
        }
    }
    Ok(())
}

fn delete_all(ctx: &mut Context<'_>, ids: &[ObjectId]) -> Result<usize> {
    let mut count = 0;
    for id in ids {
        expect(ctx.snapshot(), *id, ANNOTATION)?;
        ctx.txn()?.delete(*id)?;
        count += 1;
    }
    ctx.set_selection_after(Vec::new());
    Ok(count)
}

/// The names of the roles of an anchor in a command's parameters.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RoleParam {
    /// A point of the view.
    Free,
    /// The start of a wall's location line.
    Start,
    /// The end of a wall's location line.
    End,
    /// The left face of a wall at its start.
    FaceLeftStart,
    /// The right face of a wall at its start.
    FaceRightStart,
    /// The left face of a wall at its end.
    FaceLeftEnd,
    /// The right face of a wall at its end.
    FaceRightEnd,
    /// The insertion point of a door, window or opening.
    Insertion,
    /// Where the location line of the wall `object` crosses that of the wall `other`.
    Crossing,
    /// The start of a grid line.
    GridStart,
    /// The end of a grid line.
    GridEnd,
    /// In a section or elevation: a level (`at` gives the position along the view).
    Level,
    /// In a section or elevation: the sill of an element.
    Sill,
    /// In a section or elevation: the head of an element.
    Head,
    /// In a section or elevation: the middle of an element.
    Center,
    /// The center of the circle of an arc wall.
    ArcCenter,
}

impl From<RoleParam> for Role {
    fn from(role: RoleParam) -> Self {
        match role {
            RoleParam::Free => Self::Free,
            RoleParam::ArcCenter => Self::ArcCenter,
            RoleParam::Start => Self::Start,
            RoleParam::End => Self::End,
            RoleParam::FaceLeftStart => Self::FaceLeftStart,
            RoleParam::FaceRightStart => Self::FaceRightStart,
            RoleParam::FaceLeftEnd => Self::FaceLeftEnd,
            RoleParam::FaceRightEnd => Self::FaceRightEnd,
            RoleParam::Insertion => Self::Insertion,
            RoleParam::Crossing => Self::Crossing,
            RoleParam::GridStart => Self::GridStart,
            RoleParam::GridEnd => Self::GridEnd,
            RoleParam::Level => Self::Level,
            RoleParam::Sill => Self::Sill,
            RoleParam::Head => Self::Head,
            RoleParam::Center => Self::Center,
        }
    }
}

/// An anchor in a command's parameters.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AnchorParam {
    /// What the anchor is on its element; `free` takes a point.
    pub role: RoleParam,
    /// The element (a wall, door, window, opening or grid).
    #[serde(default)]
    pub object: Option<IdParam>,
    /// The host wall of a `crossing`.
    #[serde(default)]
    pub other: Option<IdParam>,
    /// The point `[x, y]` in meters of a `free` anchor.
    #[serde(default)]
    pub at: Option<[f64; 2]>,
}

/// The session setting that holds the plan view (or storey) the application shows: what a command
/// without a `view` annotates. The windowed application keeps it current; headless runs have none.
pub const VIEW_SETTING: &str = "app.view";

/// The plan view record a command names: a plan view, or a storey for its first view; without one,
/// the view the application shows ([`VIEW_SETTING`]), else the first view of the lowest storey.
pub(crate) fn view_of(ctx: &mut Context<'_>, view: Option<IdParam>) -> Result<ObjectId> {
    let named = match view {
        Some(IdParam(id)) => id,
        None => ctx
            .setting(VIEW_SETTING)
            .and_then(|v| v.as_str().and_then(|s| s.parse().ok()))
            .filter(|id| spatial::get(ctx.snapshot(), *id).is_some())
            .or_else(|| spatial::lowest_storey(ctx.snapshot()).map(|s| s.id))
            .ok_or_else(|| Error::new(codes::NO_BUILDING))?,
    };
    crate::view::real_view(ctx, named).and_then(|id| {
        if spatial::type_of(ctx.snapshot(), id).as_deref() == Some(types::PLAN_VIEW) {
            Ok(id)
        } else {
            Err(Error::new(codes::KIND_MISMATCH))
        }
    })
}

/// The view a dimension, note, tag or spot elevation goes to: a section or elevation named or
/// shown, else a plan view as [`view_of`].
pub(crate) fn any_view_of(ctx: &mut Context<'_>, view: Option<IdParam>) -> Result<ObjectId> {
    let named = view.as_ref().map(|IdParam(id)| *id).or_else(|| {
        ctx.setting(VIEW_SETTING)
            .and_then(|v| v.as_str().and_then(|s| s.parse().ok()))
    });
    match named.filter(|id| is_side(ctx.snapshot(), *id)) {
        Some(id) => Ok(id),
        None => view_of(ctx, view),
    }
}

/// Whether `view` is a section or an elevation.
fn is_side(snapshot: &Snapshot, view: ObjectId) -> bool {
    archbuilder_model::model_view::settings(snapshot, view).is_some_and(|s| s.is_drawing())
}

/// An anchor of a section or elevation: a free point, or a level, sill, head or element center of
/// the view's building.
fn side_anchor(ctx: &Context<'_>, view: ObjectId, role: Role, p: &AnchorParam) -> Result<Anchor> {
    let snapshot = ctx.snapshot();
    let unresolved = || Error::new(codes::ANNOTATION_ANCHOR_UNRESOLVED);
    let object = p.object.map(|IdParam(id)| id).ok_or_else(unresolved)?;
    let building = spatial::get(snapshot, view).and_then(|v| v.header.owner);
    if model::building_of(snapshot, object) != building {
        return Err(Error::new(codes::ANNOTATION_OTHER_STOREY));
    }
    let mut made = Anchor::on(role, object, [0.0, 0.0]);
    made.other = (role == Role::Center).then_some(view);
    made.at = match p.at {
        Some(at)
            if at
                .iter()
                .all(|v| v.is_finite() && v.abs() <= model::COORDINATE_RANGE.1) =>
        {
            at
        }
        Some(_) => return Err(Error::new(arc_command::error::codes::PARAMS_INVALID)),
        // Where along the view the point stands when none is given: the middle of the element.
        None => model::side_extent(snapshot, view, object)
            .map_or([0.0, 0.0], |(l, h)| [f64::midpoint(l[0], h[0]), 0.0]),
    };
    made.at = model::resolve(snapshot, &made).ok_or_else(unresolved)?;
    Ok(made)
}

/// The storey an element of a plan is on; a grid has none.
fn storey_of(snapshot: &Snapshot, id: ObjectId) -> Option<ObjectId> {
    let object = spatial::get(snapshot, id)?;
    let owner = object.header.owner?;
    match spatial::type_of(snapshot, owner).as_deref() {
        Some(STOREY) => Some(owner),
        Some(WALL) => spatial::get(snapshot, owner)?.header.owner,
        _ => None,
    }
}

/// The anchor `p` names, checked against `view`: the element is on the view's storey (a grid in
/// its building), and the role resolves to a point now.
fn anchor(ctx: &Context<'_>, view: ObjectId, p: &AnchorParam) -> Result<Anchor> {
    let snapshot = ctx.snapshot();
    let role = Role::from(p.role);
    if role != Role::Free && role.is_side() != is_side(snapshot, view) {
        return Err(Error::new(codes::ANNOTATION_ANCHOR_UNRESOLVED));
    }
    if role.is_side() {
        return side_anchor(ctx, view, role, p);
    }
    let found = if role == Role::Free {
        let at =
            p.at.ok_or_else(|| Error::new(codes::ANNOTATION_ANCHOR_UNRESOLVED))?;
        if !at
            .iter()
            .all(|v| v.is_finite() && v.abs() <= model::COORDINATE_RANGE.1)
        {
            return Err(Error::new(arc_command::error::codes::PARAMS_INVALID));
        }
        Anchor::free(at)
    } else {
        let object = p
            .object
            .map(|IdParam(id)| id)
            .ok_or_else(|| Error::new(codes::ANNOTATION_ANCHOR_UNRESOLVED))?;
        let storey = spatial::get(snapshot, view).and_then(|v| v.header.owner);
        for id in [Some(object), p.other.map(|IdParam(id)| id)]
            .into_iter()
            .flatten()
        {
            let key =
                spatial::type_of(snapshot, id).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
            let there = if key == GRID {
                let building = storey
                    .and_then(|s| spatial::get(snapshot, s))
                    .and_then(|s| s.header.owner);
                spatial::get(snapshot, id).and_then(|g| g.header.owner) == building
            } else {
                storey_of(snapshot, id) == storey
            };
            if !there {
                return Err(Error::new(codes::ANNOTATION_OTHER_STOREY));
            }
        }
        let mut made = Anchor::on(role, object, [0.0, 0.0]);
        made.other = p.other.map(|IdParam(id)| id);
        made.at = model::resolve(snapshot, &made)
            .ok_or_else(|| Error::new(codes::ANNOTATION_ANCHOR_UNRESOLVED))?;
        made
    };
    Ok(found)
}

pub(crate) fn make(ctx: &mut Context<'_>, view: ObjectId, a: &Annotation) -> Result<ObjectId> {
    let id = create(ctx, ANNOTATION, Some(view), a.values())?;
    ensure_valid(ctx)?;
    ctx.set_selection_after(vec![id]);
    Ok(id)
}

/// What the commands that make one annotation return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Made {
    /// The annotation.
    pub annotation: IdParam,
    /// The plan view that holds it.
    pub view: IdParam,
}

fn offset_of(given: Option<f64>) -> Result<f64> {
    let offset = given.unwrap_or(model::DEFAULT_OFFSET);
    if offset.is_finite() && (model::OFFSET_RANGE.0..=model::OFFSET_RANGE.1).contains(&offset) {
        Ok(offset)
    } else {
        Err(Error::new(arc_command::error::codes::PARAMS_INVALID))
    }
}

/// The new offset of an annotation of `kind`: the size of a component, the weight of a line.
fn offset_for(kind: Kind, given: f64) -> Result<f64> {
    let offset = offset_of(Some(given))?;
    let (least, most) = match kind {
        Kind::Component => archbuilder_model::detail_shape::SIZE_RANGE,
        Kind::Line => (0.0, archbuilder_model::detail_set::WEIGHT_RANGE.1),
        _ => return Ok(offset),
    };
    if (least..=most).contains(&offset) {
        Ok(offset)
    } else {
        Err(Error::new(arc_command::error::codes::PARAMS_INVALID))
    }
}

fn clean_text(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
}

/// Parameters of `archbuilder.annotation.dimension`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MakeDimension {
    /// The plan view, or a storey for its first view; else the plan view the application shows,
    /// else the first view of the lowest storey.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// The anchors, two or more: more than two make a chain whose segments continue each other.
    #[schemars(length(min = 2, max = 64))]
    pub anchors: Vec<AnchorParam>,
    /// Aligned (along the line from the first to the last anchor; the default), linear (along
    /// `rotation`), angular (vertex and two points), radial or diameter (center and a point) or
    /// arc length (center, start and end); baseline or ordinate (every anchor from the first,
    /// along `rotation`).
    #[serde(default)]
    pub style: Option<StyleParam>,
    /// The direction of a linear, baseline or ordinate dimension, in radians from the x axis.
    #[serde(default)]
    pub rotation: Option<f64>,
    /// How far the dimension line lies to the left of the measured line, in meters; 1 when absent.
    #[serde(default)]
    pub offset: Option<f64>,
    /// Replacement text of a dimension of two anchors (`{}` stands for the measured value). It is
    /// drawn marked as overridden and never changes the geometry.
    #[serde(default)]
    pub text: Option<String>,
}

/// How a dimension is measured, in a command's parameters.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StyleParam {
    /// Along the line from the first to the last anchor.
    Aligned,
    /// Along a given direction.
    Linear,
    /// The angle at a vertex.
    Angular,
    /// A radius.
    Radial,
    /// A diameter.
    Diameter,
    /// The length of an arc.
    ArcLength,
    /// Every anchor from the first, on stacked lines.
    Baseline,
    /// Every anchor from the first, at the end of its extension line.
    Ordinate,
}

impl From<StyleParam> for Style {
    fn from(s: StyleParam) -> Self {
        match s {
            StyleParam::Aligned => Self::Aligned,
            StyleParam::Linear => Self::Linear,
            StyleParam::Angular => Self::Angular,
            StyleParam::Radial => Self::Radial,
            StyleParam::Diameter => Self::Diameter,
            StyleParam::ArcLength => Self::ArcLength,
            StyleParam::Baseline => Self::Baseline,
            StyleParam::Ordinate => Self::Ordinate,
        }
    }
}

pub(crate) fn dimension(ctx: &mut Context<'_>, p: MakeDimension) -> Result<Made> {
    let view = any_view_of(ctx, p.view)?;
    if !(2..=model::MAX_ANCHORS).contains(&p.anchors.len()) {
        return Err(Error::new(codes::ANNOTATION_ANCHORS));
    }
    let anchors = p
        .anchors
        .iter()
        .map(|a| anchor(ctx, view, a))
        .collect::<Result<Vec<_>>>()?;
    let text = clean_text(p.text.as_deref());
    let style = p.style.map_or(Style::Aligned, Style::from);
    // Replacement text is for one value: two anchors of a line, or any round dimension.
    if style.anchors().is_some_and(|n| n != anchors.len())
        || (text.is_some() && style.anchors().is_none() && anchors.len() != 2)
    {
        return Err(Error::new(codes::ANNOTATION_ANCHORS));
    }
    let mut a = Annotation::dimension(anchors, style, offset_of(p.offset)?);
    a.rotation = p.rotation.filter(|r| r.is_finite()).unwrap_or(0.0);
    a.text = text;
    let id = make(ctx, view, &a)?;
    Ok(Made {
        annotation: IdParam(id),
        view: IdParam(view),
    })
}

/// Parameters of `archbuilder.annotation.chain_dimension`,
/// `archbuilder.annotation.baseline_dimension` and `archbuilder.annotation.ordinate_dimension`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MakeRunningDimension {
    /// The plan view, or a storey for its first view; else the plan view the application shows,
    /// else the first view of the lowest storey.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// The anchors, two or more; a baseline or ordinate dimension measures from the first.
    #[schemars(length(min = 2, max = 64))]
    pub anchors: Vec<AnchorParam>,
    /// The measured direction, in radians from the x axis; from the first to the last anchor when
    /// absent.
    #[serde(default)]
    pub rotation: Option<f64>,
    /// How far the dimension line lies to the left of the first anchor, in meters; 1 when absent.
    #[serde(default)]
    pub offset: Option<f64>,
}

fn running(ctx: &mut Context<'_>, p: MakeRunningDimension, style: StyleParam) -> Result<Made> {
    let made = dimension(
        ctx,
        MakeDimension {
            view: p.view,
            anchors: p.anchors,
            style: Some(if p.rotation.is_some() {
                style
            } else {
                StyleParam::Aligned
            }),
            rotation: p.rotation,
            offset: p.offset,
            text: None,
        },
    )?;
    if p.rotation.is_none() && !matches!(style, StyleParam::Linear) {
        set(
            ctx,
            SetAnnotation {
                annotation: made.annotation,
                style: Some(style),
                text: None,
                offset: None,
                rotation: None,
                wrap: None,
                position: None,
                shift: None,
                shape: None,
                hold: None,
            },
        )?;
    }
    Ok(made)
}

/// Parameters of `archbuilder.annotation.dimension_style`; what is absent is left as it is.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetDimensionStyle {
    /// The plan view, section or elevation; every view of the project when absent.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// The mark at the ends of dimension lines.
    #[serde(default)]
    pub terminator: Option<TerminatorParam>,
    /// The text height on paper, in millimeters.
    #[serde(default)]
    #[schemars(range(min = 1.0, max = 20.0))]
    pub text_height: Option<f64>,
    /// The decimals of a length, or -1 for those of the project's units.
    #[serde(default)]
    #[schemars(range(min = -1, max = 6))]
    pub decimals: Option<i8>,
    /// Whether lengths are written with their unit.
    #[serde(default)]
    pub units: Option<bool>,
}

/// The mark at the ends of a dimension line, in a command's parameters.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TerminatorParam {
    /// An oblique stroke.
    Tick,
    /// A filled triangle.
    Arrow,
    /// Two sides of a triangle.
    Open,
    /// A filled disc.
    Dot,
    /// Nothing.
    None,
}

/// What `archbuilder.annotation.dimension_style` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct StyledViews {
    /// How many views were set.
    pub views: usize,
}

fn dimension_style(ctx: &mut Context<'_>, p: SetDimensionStyle) -> Result<StyledViews> {
    let invalid = || Error::new(arc_command::error::codes::PARAMS_INVALID);
    // A value `None` takes the setting back to the default.
    let mut settings: Vec<(&str, Option<String>)> = Vec::new();
    if let Some(mark) = p.terminator {
        let key = model::TERMINATORS[mark as usize];
        settings.push((model::DIMENSION_TERMINATOR, Some(key.to_owned())));
    }
    if let Some(height) = p.text_height {
        if !(model::TEXT_RANGE.0..=model::TEXT_RANGE.1).contains(&height) {
            return Err(invalid());
        }
        settings.push((model::DIMENSION_TEXT, Some(height.to_string())));
    }
    if let Some(decimals) = p.decimals {
        if decimals > model::MAX_DECIMALS.cast_signed() || decimals < -1 {
            return Err(invalid());
        }
        let value = (decimals >= 0).then(|| decimals.to_string());
        settings.push((model::DIMENSION_DECIMALS, value));
    }
    if let Some(units) = p.units {
        let value = (!units).then(|| "hidden".to_owned());
        settings.push((model::DIMENSION_UNITS, value));
    }
    let views = match p.view {
        Some(IdParam(view)) => vec![view],
        None => [types::PLAN_VIEW, types::MODEL_VIEW]
            .iter()
            .flat_map(|key| spatial::objects(ctx.snapshot(), key))
            .map(|view| view.id)
            // A 3D view has no dimensions.
            .filter(|view| {
                spatial::type_of(ctx.snapshot(), *view).as_deref() == Some(types::PLAN_VIEW)
                    || is_side(ctx.snapshot(), *view)
            })
            .collect(),
    };
    for view in &views {
        for (key, value) in &settings {
            crate::view::set_setting(ctx, *view, key, value.as_deref())?;
        }
    }
    Ok(StyledViews { views: views.len() })
}

/// Parameters of `archbuilder.annotation.wall_dimension`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WallDimension {
    /// The plan view, or a storey for its first view; else the plan view the application shows,
    /// else the first view of the lowest storey.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// The wall; it must be straight.
    pub wall: IdParam,
    /// Whether the chain includes the insertion points of the doors, windows and openings the wall
    /// hosts; true when absent.
    #[serde(default)]
    pub openings: Option<bool>,
    /// Whether the chain includes where other walls cross it; true when absent.
    #[serde(default)]
    pub walls: Option<bool>,
    /// How far the dimension line lies to the left of the wall's direction, in meters; 1 when
    /// absent (negative: to the right).
    #[serde(default)]
    pub offset: Option<f64>,
}

/// What `archbuilder.annotation.wall_dimension` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ChainMade {
    /// The annotation.
    pub annotation: IdParam,
    /// The plan view that holds it.
    pub view: IdParam,
    /// The number of anchors of the chain; its segments are one fewer.
    pub anchors: usize,
}

pub(crate) fn wall_dimension(ctx: &mut Context<'_>, p: WallDimension) -> Result<ChainMade> {
    let view = view_of(ctx, p.view)?;
    let wall = p.wall.0;
    expect(ctx.snapshot(), wall, WALL)?;
    if storey_of(ctx.snapshot(), wall)
        != spatial::get(ctx.snapshot(), view).and_then(|v| v.header.owner)
    {
        return Err(Error::new(codes::ANNOTATION_OTHER_STOREY));
    }
    let anchors = model::wall_chain(
        ctx.snapshot(),
        wall,
        p.openings.unwrap_or(true),
        p.walls.unwrap_or(true),
    )
    .ok_or_else(|| Error::new(codes::ANNOTATION_ANCHOR_UNRESOLVED))?;
    let count = anchors.len();
    let a = Annotation::dimension(anchors, Style::Aligned, offset_of(p.offset)?);
    let id = make(ctx, view, &a)?;
    Ok(ChainMade {
        annotation: IdParam(id),
        view: IdParam(view),
        anchors: count,
    })
}

/// Parameters of `archbuilder.annotation.text`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MakeText {
    /// The plan view, or a storey for its first view; else the plan view the application shows,
    /// else the first view of the lowest storey.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// The text; line breaks are kept.
    #[schemars(length(min = 1, max = 4000))]
    pub text: String,
    /// The top left of the text, `[x, y]` in meters.
    pub at: [f64; 2],
    /// The width the text wraps at, in meters; no wrapping when absent.
    #[serde(default)]
    pub wrap: Option<f64>,
    /// The element or point a straight leader points to; no leader when absent.
    #[serde(default)]
    pub leader_to: Option<AnchorParam>,
}

fn text(ctx: &mut Context<'_>, p: MakeText) -> Result<Made> {
    let view = any_view_of(ctx, p.view)?;
    let body = clean_text(Some(&p.text)).ok_or_else(|| Error::new(codes::ANNOTATION_TEXT_EMPTY))?;
    if !p
        .at
        .iter()
        .all(|v| v.is_finite() && v.abs() <= model::COORDINATE_RANGE.1)
        || p.wrap
            .is_some_and(|w| !(model::WRAP_RANGE.0..=model::WRAP_RANGE.1).contains(&w))
    {
        return Err(Error::new(arc_command::error::codes::PARAMS_INVALID));
    }
    let anchors = match &p.leader_to {
        Some(a) => vec![anchor(ctx, view, a)?],
        None => Vec::new(),
    };
    let a = Annotation {
        kind: Kind::Text,
        leader: !anchors.is_empty(),
        anchors,
        style: Style::Aligned,
        rotation: 0.0,
        offset: 0.0,
        text: Some(body),
        wrap: p.wrap,
        position: Some(p.at),
        shape: TagShape::Box,
        hold: Hold::Free,
        held: Vec::new(),
    };
    let id = make(ctx, view, &a)?;
    Ok(Made {
        annotation: IdParam(id),
        view: IdParam(view),
    })
}

/// Parameters of `archbuilder.annotation.tag`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MakeTag {
    /// The plan view, or a storey for its first view; else the plan view the application shows,
    /// else the first view of the lowest storey.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// The element: a door, window, opening, wall, floor, roof, ceiling, stair, ramp,
    /// railing, component, structural member or run.
    pub element: IdParam,
    /// Where the tag stands relative to the insertion point, `[x, y]` in meters; 0.8 m along y
    /// when absent.
    #[serde(default)]
    pub offset: Option<[f64; 2]>,
    /// Whether the tag shows only the mark (the element's name), without the type; false when
    /// absent.
    #[serde(default)]
    pub mark_only: bool,
    /// What the tag says, with `{mark}`, `{type}`, `{width}`, `{height}`, `{material}` and
    /// `{keynote}` filled from the element; `\\n` starts a line.
    #[serde(default)]
    #[schemars(length(min = 1, max = 256))]
    pub template: Option<String>,
    /// The outline: a box when absent.
    #[serde(default)]
    pub shape: Option<ShapeParam>,
}

/// The outline of a tag, in a command's parameters.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ShapeParam {
    /// A rectangle.
    Box,
    /// A circle.
    Circle,
    /// A hexagon.
    Hexagon,
    /// A diamond.
    Diamond,
    /// A rectangle with half round ends.
    Capsule,
    /// No outline.
    Plain,
}

impl From<ShapeParam> for TagShape {
    fn from(s: ShapeParam) -> Self {
        match s {
            ShapeParam::Box => Self::Box,
            ShapeParam::Circle => Self::Circle,
            ShapeParam::Hexagon => Self::Hexagon,
            ShapeParam::Diamond => Self::Diamond,
            ShapeParam::Capsule => Self::Capsule,
            ShapeParam::Plain => Self::Plain,
        }
    }
}

fn tag_anchor(ctx: &Context<'_>, view: ObjectId, element: ObjectId) -> Result<Anchor> {
    if !spatial::type_of(ctx.snapshot(), element).is_some_and(|k| model::taggable(&k)) {
        return Err(Error::new(codes::ANNOTATION_TAG_TARGET));
    }
    let role = if is_side(ctx.snapshot(), view) {
        RoleParam::Center
    } else {
        RoleParam::Insertion
    };
    anchor(
        ctx,
        view,
        &AnchorParam {
            role,
            object: Some(IdParam(element)),
            other: None,
            at: None,
        },
    )
}

fn new_tag(
    anchor: Anchor,
    offset: [f64; 2],
    text: Option<String>,
    shape: Option<ShapeParam>,
) -> Annotation {
    Annotation {
        kind: Kind::Tag,
        anchors: vec![anchor],
        style: Style::Aligned,
        rotation: 0.0,
        offset: 0.0,
        text,
        wrap: None,
        position: Some(offset),
        leader: false,
        shape: shape.map_or(TagShape::Box, TagShape::from),
        hold: Hold::Free,
        held: Vec::new(),
    }
}

fn tag(ctx: &mut Context<'_>, p: MakeTag) -> Result<Made> {
    let view = any_view_of(ctx, p.view)?;
    let offset = p.offset.unwrap_or(TAG_OFFSET);
    if !offset
        .iter()
        .all(|v| v.is_finite() && v.abs() <= model::COORDINATE_RANGE.1)
    {
        return Err(Error::new(arc_command::error::codes::PARAMS_INVALID));
    }
    let anchor = tag_anchor(ctx, view, p.element.0)?;
    let text = p
        .template
        .or_else(|| p.mark_only.then(|| model::TAG_MARK.to_owned()));
    let id = make(ctx, view, &new_tag(anchor, offset, text, p.shape))?;
    Ok(Made {
        annotation: IdParam(id),
        view: IdParam(view),
    })
}

/// Parameters of `archbuilder.annotation.spot_elevation`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MakeSpot {
    /// The section, elevation or plan view; the one the application shows when absent.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// The point: in a section or elevation a free point (along the view and up, in meters), a
    /// level, a sill or a head; in a plan a point, whose elevation is that of the floor under it.
    pub point: AnchorParam,
}

fn spot(ctx: &mut Context<'_>, p: MakeSpot) -> Result<Made> {
    let view = any_view_of(ctx, p.view)?;
    let a = Annotation {
        kind: Kind::SpotElevation,
        anchors: vec![anchor(ctx, view, &p.point)?],
        style: Style::Aligned,
        rotation: 0.0,
        offset: 0.0,
        text: None,
        wrap: None,
        position: None,
        leader: false,
        shape: TagShape::Box,
        hold: Hold::Free,
        held: Vec::new(),
    };
    let id = make(ctx, view, &a)?;
    Ok(Made {
        annotation: IdParam(id),
        view: IdParam(view),
    })
}

/// Parameters of `archbuilder.annotation.tag_all`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TagAll {
    /// The plan view, or a storey for its first view; else the plan view the application shows,
    /// else the first view of the lowest storey.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// Whether the tags show only the marks, without the types; false when absent.
    #[serde(default)]
    pub mark_only: bool,
    /// The elements to tag, as a schedule category (`walls`, `floors`, `stairs`, ...); doors
    /// and windows when absent.
    #[serde(default)]
    #[schemars(length(max = 64))]
    pub category: Option<String>,
    /// The outline: a box when absent.
    #[serde(default)]
    pub shape: Option<ShapeParam>,
}

/// What `archbuilder.annotation.tag_all` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Tagged {
    /// The tags made.
    pub annotations: Vec<IdParam>,
    /// The plan view.
    pub view: IdParam,
}

fn tag_all(ctx: &mut Context<'_>, p: TagAll) -> Result<Tagged> {
    let view = view_of(ctx, p.view)?;
    let snapshot = ctx.snapshot().clone();
    let storey = spatial::get(&snapshot, view).and_then(|v| v.header.owner);
    let tagged: std::collections::BTreeSet<ObjectId> = model::of_view(&snapshot, view)
        .iter()
        .filter(|e| e.annotation.kind == Kind::Tag)
        .filter_map(|e| e.annotation.anchors.first().and_then(|a| a.object))
        .collect();
    let keys = match p.category.as_deref() {
        None => vec![DOOR, WINDOW],
        Some(name) => vec![
            archbuilder_model::schedule::Category::of_name(name)
                .map(|c| c.element_key())
                .filter(|k| model::taggable(k))
                .ok_or_else(|| Error::new(codes::ANNOTATION_TAG_TARGET))?,
        ],
    };
    let mut elements: Vec<ObjectId> = keys
        .iter()
        .flat_map(|key| spatial::objects(&snapshot, key))
        .map(|o| o.id)
        .filter(|id| storey_of(&snapshot, *id) == storey && !tagged.contains(id))
        .take(MAX_BATCH)
        .collect();
    elements.sort();
    let mut made = Vec::new();
    for element in elements {
        let a = tag_anchor(ctx, view, element)?;
        made.push(create(
            ctx,
            ANNOTATION,
            Some(view),
            new_tag(
                a,
                TAG_OFFSET,
                p.mark_only.then(|| model::TAG_MARK.to_owned()),
                p.shape,
            )
            .values(),
        )?);
    }
    // Only what covers another text: a tag on a line of the plan is where it was asked for.
    move_apart(ctx, view, &made, false)?;
    ensure_valid(ctx)?;
    ctx.set_selection_after(made.clone());
    Ok(Tagged {
        annotations: made.into_iter().map(IdParam).collect(),
        view: IdParam(view),
    })
}

/// Moves the tags `ids` of the view (all without any) that stand on something, and gives them.
fn move_apart(
    ctx: &mut Context<'_>,
    view: ObjectId,
    ids: &[ObjectId],
    lines: bool,
) -> Result<Vec<ObjectId>> {
    if ids.len() > MAX_ARRANGED {
        return Ok(Vec::new());
    }
    let now = ctx.txn()?.snapshot().clone();
    let mut moved = Vec::new();
    for (id, offset) in archbuilder_model::tag_layout::arrange(&now, view, ids, lines) {
        let Some(a) = spatial::get(&now, id).and_then(|o| Annotation::from_values(&o.values))
        else {
            continue;
        };
        let new = Annotation {
            position: Some(offset),
            ..a
        };
        let values = new.values();
        for (name, at) in [("x", types::annotation::X), ("y", types::annotation::Y)] {
            let value = values.get(at).cloned().flatten();
            ctx.txn()?.modify(id, FieldPath::new(name), value)?;
        }
        moved.push(id);
    }
    Ok(moved)
}

/// Parameters of `archbuilder.annotation.arrange`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Arrange {
    /// The view; the one the application shows when absent.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// The tags that may move; the selected ones, else all of the view.
    #[serde(default)]
    pub annotations: Option<Vec<IdParam>>,
    /// Whether a tag also moves off the lines of the drawing.
    #[serde(default = "on")]
    pub lines: bool,
}

const fn on() -> bool {
    true
}

/// What `archbuilder.annotation.arrange` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Arranged {
    /// The tags that moved.
    pub moved: Vec<IdParam>,
}

fn arrange(ctx: &mut Context<'_>, p: Arrange) -> Result<Arranged> {
    let view = any_view_of(ctx, p.view)?;
    let ids: Vec<ObjectId> = match p.annotations {
        Some(ids) => ids.into_iter().map(|i| i.0).collect(),
        None => ctx.selection().to_vec(),
    };
    let snapshot = ctx.snapshot().clone();
    let tags: Vec<ObjectId> = model::of_view(&snapshot, view)
        .into_iter()
        .filter(|e| e.annotation.kind == Kind::Tag)
        .map(|e| e.id)
        .collect();
    let chosen: Vec<ObjectId> = tags.iter().copied().filter(|t| ids.contains(t)).collect();
    let chosen = if chosen.is_empty() { tags } else { chosen };
    if chosen.is_empty() || chosen.len() > MAX_ARRANGED {
        return Err(Error::new(codes::NOTHING_SELECTED));
    }
    let moved = move_apart(ctx, view, &chosen, p.lines)?;
    ensure_valid(ctx)?;
    Ok(Arranged {
        moved: moved.into_iter().map(IdParam).collect(),
    })
}

/// Parameters of `archbuilder.annotation.set`; what is absent is left as it is.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetAnnotation {
    /// The annotation.
    pub annotation: IdParam,
    /// A dimension's replacement text (an empty text removes it and shows the measured value
    /// again) or a note's text.
    #[serde(default)]
    pub text: Option<String>,
    /// How a dimension is measured.
    #[serde(default)]
    pub style: Option<StyleParam>,
    /// A dimension's offset, or the cut of a plan region above the level, in meters.
    #[serde(default)]
    pub offset: Option<f64>,
    /// A linear dimension's direction, in radians.
    #[serde(default)]
    pub rotation: Option<f64>,
    /// A note's wrap width, or how far below its cut a plan region looks, in meters.
    #[serde(default)]
    pub wrap: Option<f64>,
    /// A note's position (top left) or a tag's offset, `[x, y]` in meters.
    #[serde(default)]
    pub position: Option<[f64; 2]>,
    /// How far a detail item (line, region, mask, insulation, break line) moves, `[x, y]` in
    /// meters.
    #[serde(default)]
    pub shift: Option<[f64; 2]>,
    /// The outline of a tag.
    #[serde(default)]
    pub shape: Option<ShapeParam>,
    /// What an aligned or linear dimension keeps: `locked` keeps the lengths it has now, `equal`
    /// puts its elements at equal distances and keeps them so, `free` keeps nothing.
    #[serde(default)]
    pub hold: Option<HoldParam>,
}

/// What a dimension keeps, in a command's parameters.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HoldParam {
    /// Nothing.
    Free,
    /// Its lengths.
    Locked,
    /// Equal distances between its points.
    Equal,
}

/// Parameters of `archbuilder.annotation.tag_match`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MatchTags {
    /// The tag; else the first selected one.
    #[serde(default)]
    pub annotation: Option<IdParam>,
}

/// What `archbuilder.annotation.tag_match` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct TagsMatched {
    /// How many tags changed.
    pub changed: usize,
}

/// Gives the outline and the text of one tag to every other tag of the project on an element of
/// its kind.
fn tag_match(ctx: &mut Context<'_>, p: MatchTags) -> Result<TagsMatched> {
    let snapshot = ctx.snapshot().clone();
    let tag = |id: ObjectId| {
        spatial::get(&snapshot, id)
            .filter(|_| spatial::type_of(&snapshot, id).as_deref() == Some(ANNOTATION))
            .and_then(|o| Annotation::from_values(&o.values))
            .filter(|a| a.kind == Kind::Tag)
            .map(|a| (id, a))
    };
    let (id, a) = match p.annotation {
        Some(IdParam(id)) => tag(id).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?,
        None => ctx
            .selection()
            .iter()
            .find_map(|id| tag(*id))
            .ok_or_else(|| Error::new(codes::NOTHING_SELECTED))?,
    };
    let kind = |a: &Annotation| {
        a.anchors
            .first()
            .and_then(|a| a.object)
            .and_then(|o| spatial::type_of(&snapshot, o))
    };
    let own = kind(&a);
    let mut changed = 0;
    let names = [
        ("text", types::annotation::TEXT),
        ("shape", types::annotation::SHAPE),
    ];
    for object in spatial::objects(&snapshot, ANNOTATION) {
        let Some(other) = Annotation::from_values(&object.values)
            .filter(|b| object.id != id && b.kind == Kind::Tag && kind(b) == own)
        else {
            continue;
        };
        let new = Annotation {
            text: a.text.clone(),
            shape: a.shape,
            ..other
        }
        .values();
        let mut differs = false;
        for (name, at) in names {
            let value = new.get(at).cloned().flatten();
            if value != object.values.get(at).cloned().flatten() {
                ctx.txn()?.modify(object.id, FieldPath::new(name), value)?;
                differs = true;
            }
        }
        changed += usize::from(differs);
    }
    ensure_valid(ctx)?;
    Ok(TagsMatched { changed })
}

/// Measures the dimension `a` in another way.
fn restyle(snapshot: &Snapshot, a: &mut Annotation, style: Style) -> Result<()> {
    if a.kind != Kind::Dimension {
        return Err(Error::new(codes::KIND_MISMATCH));
    }
    let was = std::mem::replace(&mut a.style, style);
    // The direction an aligned dimension had stays the measured one.
    if was == Style::Aligned
        && a.style.directed()
        && let [first, .., last] = model::points(snapshot, a).as_slice()
    {
        a.rotation = (last[1] - first[1]).atan2(last[0] - first[0]);
    }
    if a.style.anchors().is_some_and(|n| n != a.anchors.len()) {
        return Err(Error::new(codes::ANNOTATION_ANCHORS));
    }
    Ok(())
}

fn set(ctx: &mut Context<'_>, p: SetAnnotation) -> Result<()> {
    let id = p.annotation.0;
    let object = expect(ctx.snapshot(), id, ANNOTATION)?;
    let mut a =
        Annotation::from_values(&object.values).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    if let Some(text) = &p.text {
        let text = clean_text(Some(text));
        match a.kind {
            Kind::Dimension
                if a.anchors.len() == 2 || a.style.anchors().is_some() || text.is_none() =>
            {
                a.text = text;
            }
            Kind::Text | Kind::Matchline if text.is_some() => a.text = text,
            // Without a text the tag says what it says by itself.
            Kind::Tag => a.text = text,
            Kind::Component
                if text.as_deref().is_some_and(|t| {
                    archbuilder_model::detail_part::look(ctx.snapshot(), t).is_some()
                }) =>
            {
                a.text = text;
            }
            Kind::Region if text.as_deref().is_some_and(crate::detail::is_pattern) => a.text = text,
            Kind::Dimension => return Err(Error::new(codes::ANNOTATION_ANCHORS)),
            _ => return Err(Error::new(codes::ANNOTATION_TEXT_EMPTY)),
        }
    }
    if p.shape.is_some() && a.kind != Kind::Tag {
        return Err(Error::new(codes::KIND_MISMATCH));
    }
    if let Some(shape) = p.shape {
        a.shape = shape.into();
    }
    if let Some(style) = p.style {
        restyle(ctx.snapshot(), &mut a, style.into())?;
    }
    if let Some(offset) = p.offset {
        a.offset = offset_for(a.kind, offset)?;
    }
    if let Some(rotation) = p.rotation.filter(|r| r.is_finite()) {
        a.rotation = rotation;
    }
    if let Some(wrap) = p.wrap {
        if !(model::WRAP_RANGE.0..=model::WRAP_RANGE.1).contains(&wrap) {
            return Err(Error::new(arc_command::error::codes::PARAMS_INVALID));
        }
        a.wrap = Some(wrap);
    }
    if a.kind == Kind::RevisionCloud
        && archbuilder_model::revision::of_cloud(ctx.snapshot(), a.text.as_deref())
            .is_some_and(|r| r.issued)
    {
        return Err(Error::new(codes::REVISION_ISSUED));
    }
    if let Some([dx, dy]) = p.shift {
        if matches!(
            a.kind,
            Kind::Dimension | Kind::Text | Kind::Tag | Kind::SpotElevation
        ) {
            return Err(Error::new(codes::KIND_MISMATCH));
        }
        for anchor in &mut a.anchors {
            anchor.at = [anchor.at[0] + dx, anchor.at[1] + dy];
            if !anchor
                .at
                .iter()
                .all(|v| v.is_finite() && v.abs() <= model::COORDINATE_RANGE.1)
            {
                return Err(Error::new(arc_command::error::codes::PARAMS_INVALID));
            }
        }
    }
    if let Some(position) = p.position {
        if !position
            .iter()
            .all(|v| v.is_finite() && v.abs() <= model::COORDINATE_RANGE.1)
        {
            return Err(Error::new(arc_command::error::codes::PARAMS_INVALID));
        }
        a.position = Some(position);
    }
    keep(ctx.snapshot(), &mut a, p.hold)?;
    for (at, value) in a.values().into_iter().enumerate() {
        let name = ctx
            .snapshot()
            .registry()
            .get(ANNOTATION)
            .and_then(|d| d.schema.fields.get(at).map(|f| f.name.clone()))
            .ok_or_else(|| Error::new(codes::FIELD_UNKNOWN))?;
        if value != object.values.get(at).cloned().flatten() {
            ctx.txn()?.modify(id, FieldPath::new(name), value)?;
        }
    }
    if matches!(p.hold, Some(HoldParam::Equal)) {
        crate::hold::restore_one(ctx, id)?;
    }
    ensure_valid(ctx)
}

/// Sets what the dimension `a` keeps; a locked one measured in another way keeps what it now
/// measures.
fn keep(snapshot: &Snapshot, a: &mut Annotation, hold: Option<HoldParam>) -> Result<()> {
    if let Some(hold) = hold {
        a.hold = match hold {
            HoldParam::Free => Hold::Free,
            HoldParam::Locked => Hold::Locked,
            HoldParam::Equal => Hold::Equal,
        };
        if a.hold != Hold::Free && !archbuilder_model::hold::can_hold(a) {
            return Err(Error::new(codes::KIND_MISMATCH));
        }
        if a.hold == Hold::Equal && a.anchors.len() < 3 {
            return Err(Error::new(codes::ANNOTATION_ANCHORS));
        }
        a.held = Vec::new();
    }
    if !archbuilder_model::hold::can_hold(a) {
        a.hold = Hold::Free;
    }
    if a.hold != Hold::Locked {
        a.held = Vec::new();
    } else if a.held.is_empty() {
        a.held = model::measured(snapshot, a);
        if a.held.is_empty() {
            return Err(Error::new(codes::KIND_MISMATCH));
        }
    }
    Ok(())
}

/// Parameters of `archbuilder.annotation.reattach`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Reattach {
    /// The annotation.
    pub annotation: IdParam,
    /// The position of the anchor in the annotation, from 0.
    pub index: usize,
    /// The new anchor.
    pub anchor: AnchorParam,
}

fn reattach(ctx: &mut Context<'_>, p: Reattach) -> Result<()> {
    let id = p.annotation.0;
    let object = expect(ctx.snapshot(), id, ANNOTATION)?;
    let view = object
        .header
        .owner
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let mut a =
        Annotation::from_values(&object.values).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let new = anchor(ctx, view, &p.anchor)?;
    // The element a tag names must stay a door or a window.
    if a.kind == Kind::Tag {
        let element = new
            .object
            .ok_or_else(|| Error::new(codes::ANNOTATION_TAG_TARGET))?;
        tag_anchor(ctx, view, element)?;
    }
    let slot = a
        .anchors
        .get_mut(p.index)
        .ok_or_else(|| Error::new(codes::ANNOTATION_ANCHORS))?;
    *slot = new;
    let value = a
        .values()
        .into_iter()
        .nth(types::annotation::ANCHORS)
        .flatten();
    ctx.txn()?.modify(id, FieldPath::new("anchors"), value)?;
    ensure_valid(ctx)
}

/// Parameters of `archbuilder.annotation.delete`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteAnnotations {
    /// The annotations; the selected annotations when absent.
    #[serde(default)]
    #[schemars(length(max = 10000))]
    pub annotations: Option<Vec<IdParam>>,
}

/// What `archbuilder.annotation.delete` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct AnnotationsDeleted {
    /// How many annotations were deleted.
    pub deleted: usize,
}

fn delete(ctx: &mut Context<'_>, p: DeleteAnnotations) -> Result<AnnotationsDeleted> {
    let ids: Vec<ObjectId> = match p.annotations {
        Some(list) if list.len() > MAX_BATCH => {
            return Err(Error::new(arc_command::error::codes::PARAMS_INVALID));
        }
        Some(list) => list.into_iter().map(|IdParam(id)| id).collect(),
        None => ctx.selection().to_vec(),
    };
    reject_mixed(ctx.snapshot(), &ids)?;
    if ids.is_empty() {
        return Err(Error::new(codes::NOTHING_SELECTED));
    }
    Ok(AnnotationsDeleted {
        deleted: delete_all(ctx, &ids)?,
    })
}

/// The prompt of a command that takes one element: a click on a wall, door or window.
#[derive(Debug)]
struct PickPrompt {
    key: &'static str,
    message_id: &'static str,
    types: &'static [&'static str],
}

impl PromptMachine for PickPrompt {
    fn next(&self, state: &PromptState<'_>) -> Result<Step> {
        match state.answers.first().map(|a| &a.input) {
            Some(PromptInput::Pick(id)) => {
                let mut params = serde_json::Map::new();
                params.insert(self.key.into(), serde_json::Value::from(id.to_string()));
                Ok(Step::Done(params))
            }
            _ => Ok(Step::Ask(Prompt::new(
                "pick-0",
                self.message_id,
                Accept::Pick {
                    types: self.types.iter().map(|t| (*t).to_owned()).collect(),
                },
            ))),
        }
    }
}

/// The prompt of `archbuilder.annotation.text`: where the text goes, then the text.
#[derive(Debug)]
struct TextPrompt;

impl PromptMachine for TextPrompt {
    fn next(&self, state: &PromptState<'_>) -> Result<Step> {
        let inputs: Vec<&PromptInput> = state.answers.iter().map(|a| &a.input).collect();
        match inputs.as_slice() {
            [PromptInput::Point(p), PromptInput::Text(text)] => {
                let mut params = serde_json::Map::new();
                params.insert("at".into(), serde_json::Value::from(vec![p.x, p.y]));
                params.insert("text".into(), serde_json::Value::from(text.clone()));
                Ok(Step::Done(params))
            }
            [PromptInput::Point(_)] => Ok(Step::Ask(Prompt::new(
                "text-1",
                PROMPT_TEXT_BODY.message_id,
                Accept::Text {
                    min_chars: 1,
                    max_chars: Some(4000),
                },
            ))),
            _ => Ok(Step::Ask(Prompt::new(
                "point-0",
                PROMPT_TEXT_POINT.message_id,
                Accept::Point {
                    dims: PointDims::Two,
                },
            ))),
        }
    }
}

/// The prompt of `archbuilder.annotation.dimension`: the two points to measure between, then a
/// point the dimension line passes through.
#[derive(Debug)]
struct DimensionPrompt;

impl PromptMachine for DimensionPrompt {
    fn next(&self, state: &PromptState<'_>) -> Result<Step> {
        let points: Vec<[f64; 2]> = state
            .answers
            .iter()
            .filter_map(|a| match &a.input {
                PromptInput::Point(p) => Some([p.x, p.y]),
                _ => None,
            })
            .collect();
        let ask = |key: &str, message_id: &str| {
            Ok(Step::Ask(Prompt::new(
                key,
                message_id,
                Accept::Point {
                    dims: PointDims::Two,
                },
            )))
        };
        match points.as_slice() {
            [a, b, through] => {
                let d = [b[0] - a[0], b[1] - a[1]];
                let length = d[0].hypot(d[1]);
                // The offset is the signed distance of the third point to the left of the line.
                let offset = if length > 0.0 {
                    ((through[0] - a[0]) * -d[1] + (through[1] - a[1]) * d[0]) / length
                } else {
                    model::DEFAULT_OFFSET
                };
                let free = |p: &[f64; 2]| serde_json::json!({"role": "free", "at": p});
                let mut params = serde_json::Map::new();
                params.insert("anchors".into(), serde_json::json!([free(a), free(b)]));
                params.insert("offset".into(), serde_json::Value::from(offset));
                Ok(Step::Done(params))
            }
            [_, _] => ask("point-2", PROMPT_DIMENSION_LINE.message_id),
            [_] => ask("point-1", PROMPT_DIMENSION_SECOND.message_id),
            _ => ask("point-0", PROMPT_DIMENSION_FIRST.message_id),
        }
    }
}

/// A message of the catalog, named by identifier.
struct Message {
    message_id: &'static str,
}

const PROMPT_TEXT_POINT: Message = Message {
    message_id: "ab-prompt-annotation-text-point",
};
const PROMPT_TEXT_BODY: Message = Message {
    message_id: "ab-prompt-annotation-text-body",
};
const PROMPT_DIMENSION_FIRST: Message = Message {
    message_id: "ab-prompt-annotation-dimension-first",
};
const PROMPT_DIMENSION_SECOND: Message = Message {
    message_id: "ab-prompt-annotation-dimension-second",
};
const PROMPT_DIMENSION_LINE: Message = Message {
    message_id: "ab-prompt-annotation-dimension-line",
};

/// The identifier of the command that dimensions the angle between two walls.
pub const ANGLE_DIMENSION: &str = "archbuilder.annotation.angle_dimension";
/// The identifier of the command that dimensions the radius of an arc wall.
pub const RADIUS_DIMENSION: &str = "archbuilder.annotation.radius_dimension";
/// The identifier of the command that dimensions the diameter of an arc wall.
pub const DIAMETER_DIMENSION: &str = "archbuilder.annotation.diameter_dimension";
/// The identifier of the command that dimensions the length of an arc wall.
pub const ARC_DIMENSION: &str = "archbuilder.annotation.arc_length_dimension";
/// Dimensions between three or more anchors that continue each other.
pub const CHAIN_DIMENSION: &str = "archbuilder.annotation.chain_dimension";
/// Dimensions of every anchor from the first, on stacked lines.
pub const BASELINE_DIMENSION: &str = "archbuilder.annotation.baseline_dimension";
/// The distance of every anchor from the first, at the end of its extension line.
pub const ORDINATE_DIMENSION: &str = "archbuilder.annotation.ordinate_dimension";
/// Sets how the dimensions of a view, or of all, are drawn.
pub const DIMENSION_STYLE: &str = "archbuilder.annotation.dimension_style";

/// Parameters of `archbuilder.annotation.angle_dimension`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MakeAngle {
    /// The plan view, as for a dimension.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// The two walls.
    pub walls: [IdParam; 2],
    /// Where the arc of the dimension goes, `[x, y]` in meters.
    pub at: [f64; 2],
}

/// Parameters of the radius, diameter and arc length dimensions of an arc wall.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MakeArcDimension {
    /// The plan view, as for a dimension.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// The arc wall.
    pub wall: IdParam,
    /// Where the dimension line goes, `[x, y]` in meters.
    pub at: [f64; 2],
}

fn wall_anchor(
    ctx: &Context<'_>,
    view: ObjectId,
    role: RoleParam,
    wall: IdParam,
    other: Option<IdParam>,
) -> Result<Anchor> {
    anchor(
        ctx,
        view,
        &AnchorParam {
            role,
            object: Some(wall),
            other,
            at: None,
        },
    )
}

fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn angle_dimension(ctx: &mut Context<'_>, p: MakeAngle) -> Result<Made> {
    let view = view_of(ctx, p.view)?;
    let [IdParam(first), IdParam(second)] = p.walls;
    let vertex = wall_anchor(
        ctx,
        view,
        RoleParam::Crossing,
        IdParam(first),
        Some(IdParam(second)),
    )?;
    let mut anchors = vec![vertex];
    for wall in [first, second] {
        // The end of each wall away from the corner gives its side of the angle.
        let start = wall_anchor(ctx, view, RoleParam::Start, IdParam(wall), None)?;
        let end = wall_anchor(ctx, view, RoleParam::End, IdParam(wall), None)?;
        anchors.push(
            if distance(start.at, vertex.at) > distance(end.at, vertex.at) {
                start
            } else {
                end
            },
        );
    }
    let offset = offset_of(Some(distance(p.at, vertex.at)))?;
    let id = make(
        ctx,
        view,
        &Annotation::dimension(anchors, Style::Angular, offset),
    )?;
    Ok(Made {
        annotation: IdParam(id),
        view: IdParam(view),
    })
}

fn arc_dimension(ctx: &mut Context<'_>, p: MakeArcDimension, style: Style) -> Result<Made> {
    let view = view_of(ctx, p.view)?;
    let wall = p.wall.0;
    let center = wall_anchor(ctx, view, RoleParam::ArcCenter, IdParam(wall), None)?;
    let start = wall_anchor(ctx, view, RoleParam::Start, IdParam(wall), None)?;
    let end = wall_anchor(ctx, view, RoleParam::End, IdParam(wall), None)?;
    let mut anchors = vec![center, start];
    if style == Style::ArcLength {
        // The length runs counterclockwise, from whichever end that starts at.
        let clockwise = spatial::get(ctx.snapshot(), wall)
            .and_then(|o| archbuilder_model::wall::Wall::from_values(&o.values))
            .is_some_and(|w| w.bulge < 0.0);
        anchors = if clockwise {
            vec![center, end, start]
        } else {
            vec![center, start, end]
        };
    }
    let beyond = (distance(p.at, center.at) - distance(start.at, center.at)).max(0.0);
    let mut a = Annotation::dimension(anchors, style, offset_of(Some(beyond))?);
    if style != Style::ArcLength {
        // Zero means "toward the start"; a full turn is the same direction.
        let turn = (p.at[1] - center.at[1])
            .atan2(p.at[0] - center.at[0])
            .rem_euclid(std::f64::consts::TAU);
        a.rotation = if turn == 0.0 {
            std::f64::consts::TAU
        } else {
            turn
        };
    }
    let id = make(ctx, view, &a)?;
    Ok(Made {
        annotation: IdParam(id),
        view: IdParam(view),
    })
}

/// The prompt of `archbuilder.annotation.replace_text`: what to find, then what to write.
#[derive(Debug)]
struct ReplacePrompt;

impl PromptMachine for ReplacePrompt {
    fn next(&self, state: &PromptState<'_>) -> Result<Step> {
        let inputs: Vec<&PromptInput> = state.answers.iter().map(|a| &a.input).collect();
        let ask = |key: &str, message_id: &str| {
            Ok(Step::Ask(Prompt::new(
                key,
                message_id,
                Accept::Text {
                    min_chars: 1,
                    max_chars: Some(256),
                },
            )))
        };
        match inputs.as_slice() {
            [PromptInput::Text(find), PromptInput::Text(with)] => {
                let mut params = serde_json::Map::new();
                params.insert("find".into(), serde_json::Value::from(find.clone()));
                params.insert("replace".into(), serde_json::Value::from(with.clone()));
                Ok(Step::Done(params))
            }
            [_] => ask("text-1", PROMPT_REPLACE_WITH.message_id),
            _ => ask("text-0", PROMPT_REPLACE_FIND.message_id),
        }
    }
}

const PROMPT_REPLACE_FIND: Message = Message {
    message_id: "ab-prompt-annotation-replace-find",
};
const PROMPT_REPLACE_WITH: Message = Message {
    message_id: "ab-prompt-annotation-replace-with",
};

/// The identifier of the command that replaces words in the text notes.
pub const REPLACE_TEXT: &str = "archbuilder.annotation.replace_text";

/// Parameters of `archbuilder.annotation.replace_text`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReplaceText {
    /// What to look for, in any letter case.
    #[schemars(length(min = 1, max = 256))]
    pub find: String,
    /// What to write in its place.
    #[schemars(length(max = 4000))]
    pub replace: String,
    /// The plan view; every view when absent.
    #[serde(default)]
    pub view: Option<IdParam>,
}

/// What `archbuilder.annotation.replace_text` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Replaced {
    /// The notes changed.
    pub notes: usize,
    /// The places replaced in them.
    pub places: usize,
}

/// `text` with every occurrence of `find` replaced, comparing letters without their case (in
/// Turkish, I is the capital of the dotless i), and how many there were.
fn replaced(text: &str, find: &str, with: &str, turkish: bool) -> (String, usize) {
    let fold = |c: char| match c {
        '\u{130}' => 'i',
        'I' if turkish => '\u{131}',
        _ => c.to_lowercase().next().unwrap_or(c),
    };
    let chars: Vec<char> = text.chars().collect();
    let needle: Vec<char> = find.chars().map(fold).collect();
    let (mut out, mut places, mut i) = (String::new(), 0, 0);
    while let Some(&c) = chars.get(i) {
        let found = !needle.is_empty()
            && chars
                .get(i..i + needle.len())
                .is_some_and(|at| at.iter().map(|c| fold(*c)).eq(needle.iter().copied()));
        if found {
            out.push_str(with);
            places += 1;
            i += needle.len();
        } else {
            out.push(c);
            i += 1;
        }
    }
    (out, places)
}

fn replace_text(ctx: &mut Context<'_>, p: ReplaceText) -> Result<Replaced> {
    let turkish = ctx
        .setting("app.language")
        .and_then(|v| v.as_str().map(|l| l.starts_with("tr")))
        .unwrap_or(false);
    let snapshot = ctx.snapshot().clone();
    let view = p.view.map(|v| v.0);
    let name = snapshot
        .registry()
        .get(ANNOTATION)
        .and_then(|d| d.schema.fields.get(types::annotation::TEXT))
        .map(|f| f.name.clone())
        .ok_or_else(|| Error::new(codes::FIELD_UNKNOWN))?;
    let mut done = Replaced {
        notes: 0,
        places: 0,
    };
    for object in spatial::objects(&snapshot, ANNOTATION) {
        ctx.checkpoint()?;
        let Some(a) = Annotation::from_values(&object.values) else {
            continue;
        };
        if a.kind != Kind::Text || view.is_some_and(|v| object.header.owner != Some(v)) {
            continue;
        }
        let Some(text) = &a.text else {
            continue;
        };
        let (new, places) = replaced(text, &p.find, &p.replace, turkish);
        // A note keeps some words and the length every note has.
        let Some(new) = clean_text(Some(&new)).filter(|_| places > 0) else {
            continue;
        };
        if new.chars().count() as u64 > model::MAX_TEXT {
            return Err(Error::new(arc_command::error::codes::PARAMS_INVALID));
        }
        let value = Annotation {
            text: Some(new),
            ..a
        }
        .values()
        .into_iter()
        .nth(types::annotation::TEXT)
        .flatten();
        ctx.txn()?
            .modify(object.id, FieldPath::new(name.clone()), value)?;
        done.notes += 1;
        done.places += places;
    }
    ensure_valid(ctx)?;
    Ok(done)
}

fn spec<P, R, F>(id: &str, label: Message, description: Message, run: F) -> CommandSpec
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
#[allow(clippy::too_many_lines, reason = "one entry per command")]
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        spec(
            REPLACE_TEXT,
            Message {
                message_id: "ab-cmd-annotation-replace-label",
            },
            Message {
                message_id: "ab-cmd-annotation-replace-description",
            },
            replace_text,
        )
        .with_prompt(Arc::new(ReplacePrompt)),
    )?;
    registry.register(spec(
        ANGLE_DIMENSION,
        Message {
            message_id: "ab-cmd-annotation-angle-label",
        },
        Message {
            message_id: "ab-cmd-annotation-angle-description",
        },
        angle_dimension,
    ))?;
    registry.register(spec(
        RADIUS_DIMENSION,
        Message {
            message_id: "ab-cmd-annotation-radius-label",
        },
        Message {
            message_id: "ab-cmd-annotation-radius-description",
        },
        |ctx: &mut Context<'_>, p| arc_dimension(ctx, p, Style::Radial),
    ))?;
    registry.register(spec(
        DIAMETER_DIMENSION,
        Message {
            message_id: "ab-cmd-annotation-diameter-label",
        },
        Message {
            message_id: "ab-cmd-annotation-diameter-description",
        },
        |ctx: &mut Context<'_>, p| arc_dimension(ctx, p, Style::Diameter),
    ))?;
    registry.register(spec(
        ARC_DIMENSION,
        Message {
            message_id: "ab-cmd-annotation-arc-label",
        },
        Message {
            message_id: "ab-cmd-annotation-arc-description",
        },
        |ctx: &mut Context<'_>, p| arc_dimension(ctx, p, Style::ArcLength),
    ))?;
    registry.register(spec(
        CHAIN_DIMENSION,
        Message {
            message_id: "ab-cmd-annotation-chain-label",
        },
        Message {
            message_id: "ab-cmd-annotation-chain-description",
        },
        |ctx: &mut Context<'_>, p| running(ctx, p, StyleParam::Linear),
    ))?;
    registry.register(spec(
        BASELINE_DIMENSION,
        Message {
            message_id: "ab-cmd-annotation-baseline-label",
        },
        Message {
            message_id: "ab-cmd-annotation-baseline-description",
        },
        |ctx: &mut Context<'_>, p| running(ctx, p, StyleParam::Baseline),
    ))?;
    registry.register(spec(
        ORDINATE_DIMENSION,
        Message {
            message_id: "ab-cmd-annotation-ordinate-label",
        },
        Message {
            message_id: "ab-cmd-annotation-ordinate-description",
        },
        |ctx: &mut Context<'_>, p| running(ctx, p, StyleParam::Ordinate),
    ))?;
    registry.register(spec(
        DIMENSION_STYLE,
        Message {
            message_id: "ab-cmd-annotation-dimension-style-label",
        },
        Message {
            message_id: "ab-cmd-annotation-dimension-style-description",
        },
        dimension_style,
    ))?;
    registry.register(
        spec(
            DIMENSION,
            Message {
                message_id: "ab-cmd-annotation-dimension-label",
            },
            Message {
                message_id: "ab-cmd-annotation-dimension-description",
            },
            dimension,
        )
        .with_prompt(Arc::new(DimensionPrompt)),
    )?;
    registry.register(
        spec(
            WALL_DIMENSION,
            Message {
                message_id: "ab-cmd-annotation-wall-dimension-label",
            },
            Message {
                message_id: "ab-cmd-annotation-wall-dimension-description",
            },
            wall_dimension,
        )
        .with_prompt(Arc::new(PickPrompt {
            key: "wall",
            message_id: "ab-prompt-annotation-wall",
            types: &[WALL],
        })),
    )?;
    registry.register(
        spec(
            TEXT,
            Message {
                message_id: "ab-cmd-annotation-text-label",
            },
            Message {
                message_id: "ab-cmd-annotation-text-description",
            },
            text,
        )
        .with_prompt(Arc::new(TextPrompt)),
    )?;
    registry.register(
        spec(
            TAG,
            Message {
                message_id: "ab-cmd-annotation-tag-label",
            },
            Message {
                message_id: "ab-cmd-annotation-tag-description",
            },
            tag,
        )
        .with_prompt(Arc::new(PickPrompt {
            key: "element",
            message_id: "ab-prompt-annotation-tag",
            types: &[DOOR, WINDOW],
        })),
    )?;
    registry.register(spec(
        SPOT,
        Message {
            message_id: "ab-cmd-annotation-spot-label",
        },
        Message {
            message_id: "ab-cmd-annotation-spot-description",
        },
        spot,
    ))?;
    registry.register(spec(
        TAG_ALL,
        Message {
            message_id: "ab-cmd-annotation-tag-all-label",
        },
        Message {
            message_id: "ab-cmd-annotation-tag-all-description",
        },
        tag_all,
    ))?;
    registry.register(spec(
        TAG_MATCH,
        Message {
            message_id: "ab-cmd-annotation-tag-match-label",
        },
        Message {
            message_id: "ab-cmd-annotation-tag-match-description",
        },
        tag_match,
    ))?;
    registry.register(spec(
        ARRANGE,
        Message {
            message_id: "ab-cmd-annotation-arrange-label",
        },
        Message {
            message_id: "ab-cmd-annotation-arrange-description",
        },
        arrange,
    ))?;
    registry.register(spec(
        SET,
        Message {
            message_id: "ab-cmd-annotation-set-label",
        },
        Message {
            message_id: "ab-cmd-annotation-set-description",
        },
        set,
    ))?;
    registry.register(spec(
        REATTACH,
        Message {
            message_id: "ab-cmd-annotation-reattach-label",
        },
        Message {
            message_id: "ab-cmd-annotation-reattach-description",
        },
        reattach,
    ))?;
    registry.register(spec(
        DELETE,
        Message {
            message_id: "ab-cmd-annotation-delete-label",
        },
        Message {
            message_id: "ab-cmd-annotation-delete-description",
        },
        delete,
    ))
}
