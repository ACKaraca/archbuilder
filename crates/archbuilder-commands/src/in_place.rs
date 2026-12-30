//! Bodies drawn in the project: `archbuilder.family.draw` makes a family from an outline drawn in
//! the plan and places it there, `archbuilder.family.turn` one from a half section turned about its
//! left side, `archbuilder.family.sweep` one from a section carried along a path, `archbuilder.family.draw_add` and `archbuilder.family.draw_cut` add a body to, or cut
//! one through, the family of a placed component. `archbuilder.component.span` places a component
//! between each two points and gives the distance to its instance parameter `Length`. Every result
//! is an ordinary family that the family editor opens.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use arc_base::{Error, ObjectId, Result, Unit};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use archbuilder_model::error::codes as model_codes;
use archbuilder_model::expr::{DataType, Evaluated, Formula, Stored};
use archbuilder_model::family::def::{
    Axis, Category, Definition, FormDef, FormKind, Header, Hosting, ParamDef, PlaneDef, PlaneRole,
    ProfileDef, Role, Scope, TypeDef, Version, Vertex, Visibility, origin_key,
};
use archbuilder_model::family::loaded::{self, Component, FamilyType, Loaded};
use archbuilder_model::family::templates;
use archbuilder_model::types::{self, COMPONENT};
use archbuilder_model::{floor, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::family_project::{CommitFamily, commit, resolve_type};
use crate::points::PointsPrompts;
use crate::structure::{create, ensure_valid, language};

/// The identifier of the command that draws a body in place.
pub const FAMILY_DRAW: &str = "archbuilder.family.draw";
/// The identifier of the command that draws a turned body in place.
pub const FAMILY_TURN: &str = "archbuilder.family.turn";
/// The identifier of the command that carries a section along a path.
pub const FAMILY_SWEEP: &str = "archbuilder.family.sweep";
/// The identifier of the command that adds a body to a placed component's family.
pub const FAMILY_DRAW_ADD: &str = "archbuilder.family.draw_add";
/// The identifier of the command that cuts an outline through a placed component's family.
pub const FAMILY_DRAW_CUT: &str = "archbuilder.family.draw_cut";
/// The identifier of the command that places components between points.
pub const COMPONENT_SPAN: &str = "archbuilder.component.span";

/// The height of a drawn body when none is given, in meters.
const DEFAULT_HEIGHT: f64 = 1.0;
/// The width and the height of a section carried along a path when none are given, in meters.
const DEFAULT_SECTION: f64 = 0.1;
/// The heights a drawn body may have, in meters.
const HEIGHTS: (f64, f64) = (0.001, 1000.0);
/// How far a cut reaches past the bodies it goes through, in meters.
const PAST: f64 = 0.1;
/// The instance parameter that takes the distance a component spans.
const LENGTH: &str = "Length";
/// The shortest distance a component spans, in meters.
const SHORTEST: f64 = 0.01;

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

type P = [f64; 2];

/// Parameters of `archbuilder.family.draw`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DrawBody {
    /// The storey; else the storey of the selection, else the lowest storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The outline `[x, y]` in meters, in order, closed implicitly.
    #[schemars(length(min = 3, max = 512))]
    pub points: Vec<[f64; 2]>,
    /// The height (a bare number is meters); 1 m when absent. It is a parameter of the family.
    #[serde(default)]
    pub height: Option<QuantityParam>,
    /// The base above the storey's level (a bare number is meters).
    #[serde(default)]
    pub offset: Option<QuantityParam>,
    /// The size of the top against the outline, 0.01 to 100; straight when absent.
    #[serde(default)]
    pub top_size: Option<f64>,
    /// The radius the corners of the outline are rounded with (a bare number is meters); sharp
    /// when absent.
    #[serde(default)]
    pub corner_radius: Option<QuantityParam>,
    /// The category of the family, such as `furniture`; `generic_model` when absent.
    #[serde(default)]
    #[schemars(length(max = 64))]
    pub category: Option<String>,
    /// The name of the family; `Body n` when absent.
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub name: Option<String>,
}

/// Parameters of `archbuilder.family.turn`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TurnBody {
    /// The storey; else the storey of the selection, else the lowest storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The half section `[x, y]` in meters, in order, closed implicitly: up in the drawing is up
    /// in the body, and its leftmost point lies on the vertical axis the section is turned about.
    #[schemars(length(min = 3, max = 512))]
    pub points: Vec<[f64; 2]>,
    /// The base above the storey's level (a bare number is meters).
    #[serde(default)]
    pub offset: Option<QuantityParam>,
    /// The category of the family, such as `furniture`; `generic_model` when absent.
    #[serde(default)]
    #[schemars(length(max = 64))]
    pub category: Option<String>,
    /// The name of the family; `Body n` when absent.
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub name: Option<String>,
}

/// Parameters of `archbuilder.family.sweep`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SweepBody {
    /// The storey; else the storey of the selection, else the lowest storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The path `[x, y]` in meters, in order; the section stands on its middle.
    #[schemars(length(min = 2, max = 512))]
    pub points: Vec<[f64; 2]>,
    /// Whether the path goes on from the last point back to the first.
    #[serde(default)]
    pub closed: bool,
    /// The width of the section, or the diameter of a round one (a bare number is meters); 0.1 m
    /// when absent. It is a parameter of the family.
    #[serde(default)]
    pub width: Option<QuantityParam>,
    /// The height of the section (a bare number is meters); 0.1 m when absent. It is a parameter
    /// of the family.
    #[serde(default)]
    pub height: Option<QuantityParam>,
    /// Whether the section is a circle.
    #[serde(default)]
    pub round: bool,
    /// The radius the corners of the path are rounded with (a bare number is meters); mitred when
    /// absent.
    #[serde(default)]
    pub corner_radius: Option<QuantityParam>,
    /// The base above the storey's level (a bare number is meters).
    #[serde(default)]
    pub offset: Option<QuantityParam>,
    /// The category of the family, such as `furniture`; `generic_model` when absent.
    #[serde(default)]
    #[schemars(length(max = 64))]
    pub category: Option<String>,
    /// The name of the family; `Body n` when absent.
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub name: Option<String>,
}

/// Parameters of `archbuilder.family.draw_add`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddBody {
    /// The placed component; else the selected one.
    #[serde(default)]
    pub component: Option<IdParam>,
    /// The outline `[x, y]` in meters in the project, in order, closed implicitly.
    #[schemars(length(min = 3, max = 512))]
    pub points: Vec<[f64; 2]>,
    /// The height (a bare number is meters); 1 m when absent. It is a parameter of the family.
    #[serde(default)]
    pub height: Option<QuantityParam>,
    /// The base above the base of the component (a bare number is meters).
    #[serde(default)]
    pub offset: Option<QuantityParam>,
    /// The size of the top against the outline, 0.01 to 100; straight when absent.
    #[serde(default)]
    pub top_size: Option<f64>,
    /// The radius the corners of the outline are rounded with (a bare number is meters); sharp
    /// when absent.
    #[serde(default)]
    pub corner_radius: Option<QuantityParam>,
}

/// Parameters of `archbuilder.family.draw_cut`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CutBody {
    /// The placed component; else the selected one.
    #[serde(default)]
    pub component: Option<IdParam>,
    /// The outline `[x, y]` in meters in the project, in order, closed implicitly; it is cut
    /// through from bottom to top.
    #[schemars(length(min = 3, max = 512))]
    pub points: Vec<[f64; 2]>,
}

/// What a drawn body returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Drawn {
    /// The component.
    pub component: IdParam,
    /// The family's record.
    pub family: IdParam,
}

/// Parameters of `archbuilder.component.span`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Span {
    /// The storey; else the storey of the selection, else the lowest storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The points `[x, y]` in meters: one component from each to the next.
    #[schemars(length(min = 2, max = 512))]
    pub points: Vec<[f64; 2]>,
    /// Whether another one goes from the last point back to the first.
    #[serde(default)]
    pub closed: bool,
    /// The family type, by identifier or name; its family has a length per instance with the key
    /// `Length`. A railed panel when absent.
    #[serde(default, rename = "type")]
    #[schemars(length(max = 600))]
    pub family_type: Option<String>,
    /// The base above the storey's level (a bare number is meters).
    #[serde(default)]
    pub offset: Option<QuantityParam>,
}

/// What `archbuilder.component.span` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Spanned {
    /// The new components, in the order of the points.
    pub components: Vec<IdParam>,
}

fn value_invalid() -> Error {
    Error::new(codes::VALUE_INVALID)
}

pub(crate) fn number(v: f64) -> Stored {
    Stored::Literal(Evaluated::Number(v))
}

pub(crate) fn turkish(ctx: &Context<'_>) -> bool {
    language(ctx).to_ascii_lowercase().starts_with("tr")
}

pub(crate) fn meters(ctx: &Context<'_>, q: Option<&QuantityParam>, or: f64) -> Result<f64> {
    let v = q.map_or(Ok(or), |q| crate::length(ctx, q).map(|q| q.value()))?;
    if v.is_finite() {
        Ok(v)
    } else {
        Err(value_invalid())
    }
}

fn height_of(ctx: &Context<'_>, q: Option<&QuantityParam>, or: f64) -> Result<f64> {
    let v = meters(ctx, q, or)?;
    if (HEIGHTS.0..=HEIGHTS.1).contains(&v) {
        Ok(v)
    } else {
        Err(value_invalid())
    }
}

fn checked(points: &[P]) -> Result<()> {
    let fine = points
        .iter()
        .flatten()
        .all(|v| v.is_finite() && v.abs() <= types::COORDINATE_RANGE.1);
    if fine { Ok(()) } else { Err(value_invalid()) }
}

fn low_and_high(points: &[P]) -> (P, P) {
    points
        .iter()
        .fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(l, h), p| {
            (
                [l[0].min(p[0]), l[1].min(p[1])],
                [h[0].max(p[0]), h[1].max(p[1])],
            )
        })
}

/// A profile of fixed points, counterclockwise.
pub(crate) fn profile(key: String, axis: Axis, mut points: Vec<P>) -> ProfileDef {
    if floor::signed_area(&points) < 0.0 {
        points.reverse();
    }
    ProfileDef {
        key,
        axis,
        open: false,
        vertices: vertices(points, None),
    }
}

/// Fixed corners in their order, rounded with `radius`.
pub(crate) fn vertices(points: Vec<P>, radius: Option<f64>) -> Vec<Vertex> {
    points
        .into_iter()
        .map(|[u, v]| Vertex {
            du: Some(number(u)),
            dv: Some(number(v)),
            radius: radius.map(number),
            ..Vertex::default()
        })
        .collect()
}

fn radius_of(ctx: &Context<'_>, q: Option<&QuantityParam>) -> Result<Option<f64>> {
    let r = meters(ctx, q, 0.0)?;
    if r < 0.0 {
        return Err(value_invalid());
    }
    Ok((r > 0.0).then_some(r))
}

pub(crate) fn form(key: String, profile: String, from: &str) -> FormDef {
    FormDef {
        key,
        kind: FormKind::Solid,
        profile,
        from: from.to_owned(),
        to: None,
        depth: None,
        material: "body".to_owned(),
        subcategory: String::new(),
        visibility: Visibility::default(),
        cut_host: false,
        taper: None,
        turned: false,
        path: None,
    }
}

/// The first of `base1`, `base2`, ... that `taken` does not hold.
fn free(base: &str, taken: impl Fn(&str) -> bool) -> String {
    (1..=u32::MAX)
        .map(|n| format!("{base}{n}"))
        .find(|k| !taken(k))
        .unwrap_or_else(|| base.to_owned())
}

/// The key of a length parameter and its Turkish name.
type Name = (&'static str, &'static str);
const HEIGHT: Name = ("Height", "Yükseklik");
const WIDTH: Name = ("Width", "Genişlik");

/// Adds a parameter for a length of a body and gives its key.
fn length_parameter(
    ctx: &mut Context<'_>,
    def: &mut Definition,
    (base, tr): Name,
    value: f64,
) -> String {
    let turkish = turkish(ctx);
    let key = if def.parameter(base).is_none() {
        base.to_owned()
    } else {
        free(base, |k| def.parameter(k).is_some())
    };
    let number_of = key.trim_start_matches(base);
    let name = if turkish { tr } else { base };
    let name = format!("{name} {number_of}").trim().to_owned();
    def.parameters.push(ParamDef {
        id: ctx.new_id(),
        key: key.clone(),
        name,
        data: DataType::Length,
        scope: Scope::Type,
        role: Role::Driving,
        group: if turkish { "Boyutlar" } else { "Dimensions" }.to_owned(),
        order: i64::try_from(def.parameters.len()).unwrap_or(0),
        default: Some(number(value)),
        minimum: Some(HEIGHTS.0),
        maximum: Some(HEIGHTS.1),
        allowed: Vec::new(),
    });
    key
}

/// Adds a body over `points` of the family's plan.
fn add_body(
    ctx: &mut Context<'_>,
    def: &mut Definition,
    points: Vec<P>,
    (height, offset): (f64, f64),
    (top_size, radius): (Option<f64>, Option<f64>),
) -> Result<()> {
    let height = length_parameter(ctx, def, HEIGHT, height);
    let from = if offset == 0.0 {
        origin_key(Axis::Z).to_owned()
    } else {
        let key = free("base", |k| def.planes.iter().any(|p| p.key == k));
        def.planes.push(PlaneDef {
            key: key.clone(),
            name: key.clone(),
            axis: Axis::Z,
            offset: number(offset),
            role: PlaneRole::None,
            strong: false,
        });
        key
    };
    let outline = free("outline", |k| def.profiles.iter().any(|p| p.key == k));
    def.profiles.push(ProfileDef {
        vertices: vertices(points, radius),
        ..profile(outline.clone(), Axis::Z, Vec::new())
    });
    let key = free("body", |k| def.forms.iter().any(|f| f.key == k));
    def.forms.push(FormDef {
        depth: Some(Stored::Formula(Formula::new(
            &height,
            Unit::by_symbol("m").ok(),
        )?)),
        taper: top_size.map(number),
        ..form(key, outline, &from)
    });
    Ok(())
}

/// A definition without geometry, with one type.
pub(crate) fn empty(
    ctx: &mut Context<'_>,
    category: Option<&str>,
    name: Option<String>,
) -> Result<Definition> {
    let category = match category {
        Some(c) => Category::parse(c)
            .filter(|c| *c != Category::Profile)
            .ok_or_else(value_invalid)?,
        None => Category::GenericModel,
    };
    let turkish = turkish(ctx);
    let name = match name.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()) {
        Some(name) => name,
        None => {
            let families = loaded::families(ctx.snapshot());
            free(if turkish { "Gövde " } else { "Body " }, |n| {
                families.iter().any(|f| f.name == n)
            })
        }
    };
    let generic = matches!(
        category,
        Category::GenericModel | Category::SpecialtyEquipment
    );
    Ok(Definition {
        header: Header {
            id: ctx.new_id(),
            version: Version {
                major: 1,
                minor: 0,
                patch: 0,
            },
            name,
            category,
            hosting: Hosting::None,
            flags: BTreeSet::new(),
            ifc_entity: if generic {
                "IfcBuildingElementProxy"
            } else {
                ""
            }
            .to_owned(),
            ifc_type: String::new(),
            functions: (1, 0),
            source: String::new(),
            license: String::new(),
        },
        parameters: Vec::new(),
        types: vec![TypeDef {
            id: ctx.new_id(),
            name: if turkish { "Standart" } else { "Standard" }.to_owned(),
            values: BTreeMap::new(),
        }],
        planes: Vec::new(),
        profiles: Vec::new(),
        forms: Vec::new(),
        symbols: Vec::new(),
        tables: Vec::new(),
        arrays: Vec::new(),
        nested: Vec::new(),
        connectors: Vec::new(),
        tests: Vec::new(),
    })
}

/// Loads `def` as a new family; its record and the first of its types.
pub(crate) fn load(ctx: &mut Context<'_>, def: &Definition) -> Result<(ObjectId, ObjectId)> {
    commit(
        ctx,
        CommitFamily {
            family: None,
            text: def.to_text()?,
            mapping: BTreeMap::new(),
            preview: false,
        },
    )?;
    let snapshot = ctx.txn()?.snapshot();
    let family = loaded::families(snapshot)
        .into_iter()
        .find(|f| f.family == def.header.id)
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?
        .record;
    let ty = loaded::family_types(snapshot)
        .into_iter()
        .find(|t| t.family == family)
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    Ok((family, ty.id))
}

fn component(storey: ObjectId, family_type: ObjectId, origin: P, offset: f64) -> Component {
    Component {
        work_plane: None,
        id: storey,
        storey: Some(storey),
        name: String::new(),
        family_type,
        offset,
        origin,
        rotation: 0.0,
        mirror: false,
        values: BTreeMap::new(),
    }
}

/// Loads `def` and places it at `origin`.
fn put(
    ctx: &mut Context<'_>,
    def: &Definition,
    storey: ObjectId,
    origin: P,
    offset: f64,
) -> Result<Drawn> {
    let (family, ty) = load(ctx, def)?;
    let record = component(storey, ty, origin, offset).record();
    let id = create(ctx, COMPONENT, Some(storey), record)?;
    ensure_valid(ctx)?;
    loaded::check_components(ctx.txn()?.snapshot(), Some(&[id]))?;
    // The next body or cut goes to this one.
    ctx.set_selection_after(vec![id]);
    Ok(Drawn {
        component: IdParam(id),
        family: IdParam(family),
    })
}

fn draw(ctx: &mut Context<'_>, p: DrawBody) -> Result<Drawn> {
    checked(&p.points)?;
    let storey = crate::wall::storey_for(ctx, p.storey)?;
    let height = height_of(ctx, p.height.as_ref(), DEFAULT_HEIGHT)?;
    let offset = meters(ctx, p.offset.as_ref(), 0.0)?;
    let radius = radius_of(ctx, p.corner_radius.as_ref())?;
    let mut def = empty(ctx, p.category.as_deref(), p.name)?;
    let (low, high) = low_and_high(&p.points);
    let at = [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0];
    let points = p.points.iter().map(|q| [q[0] - at[0], q[1] - at[1]]);
    add_body(
        ctx,
        &mut def,
        points.collect(),
        (height, 0.0),
        (p.top_size, radius),
    )?;
    put(ctx, &def, storey.id, at, offset)
}

fn turn(ctx: &mut Context<'_>, p: TurnBody) -> Result<Drawn> {
    checked(&p.points)?;
    let storey = crate::wall::storey_for(ctx, p.storey)?;
    let offset = meters(ctx, p.offset.as_ref(), 0.0)?;
    let mut def = empty(ctx, p.category.as_deref(), p.name)?;
    let (low, _) = low_and_high(&p.points);
    // The first coordinate of a plane across the y axis goes up, the second to the right.
    let points = p.points.iter().map(|q| [q[1] - low[1], q[0] - low[0]]);
    def.profiles
        .push(profile("outline1".to_owned(), Axis::Y, points.collect()));
    def.forms.push(FormDef {
        turned: true,
        ..form(
            "body1".to_owned(),
            "outline1".to_owned(),
            origin_key(Axis::Y),
        )
    });
    put(ctx, &def, storey.id, low, offset)
}

/// The section of [`sweep`]: `width` and `height` are parameters of the family.
fn section(width: &str, height: Option<&str>) -> Result<Vec<Vertex>> {
    let at = |text: &str| -> Result<Stored> {
        Ok(Stored::Formula(Formula::new(
            text,
            Unit::by_symbol("m").ok(),
        )?))
    };
    let corner = |u: Option<&str>, v: Option<&str>, bulge: Option<f64>| -> Result<Vertex> {
        Ok(Vertex {
            du: Some(u.map_or(Ok(number(0.0)), at)?),
            dv: Some(v.map_or(Ok(number(0.0)), at)?),
            bulge: bulge.map(number),
            ..Vertex::default()
        })
    };
    let (left, right) = (format!("{width} * -0.5"), format!("{width} * 0.5"));
    let (left, right) = (Some(left.as_str()), Some(right.as_str()));
    if let Some(height) = height {
        return Ok(vec![
            corner(left, None, None)?,
            corner(right, None, None)?,
            corner(right, Some(height), None)?,
            corner(left, Some(height), None)?,
        ]);
    }
    let quarter = Some(std::f64::consts::FRAC_PI_8.tan());
    Ok(vec![
        corner(None, None, quarter)?,
        corner(right, right, quarter)?,
        corner(None, Some(width), quarter)?,
        corner(left, right, quarter)?,
    ])
}

fn sweep(ctx: &mut Context<'_>, p: SweepBody) -> Result<Drawn> {
    checked(&p.points)?;
    let storey = crate::wall::storey_for(ctx, p.storey)?;
    let offset = meters(ctx, p.offset.as_ref(), 0.0)?;
    let radius = radius_of(ctx, p.corner_radius.as_ref())?;
    let width = height_of(ctx, p.width.as_ref(), DEFAULT_SECTION)?;
    let mut def = empty(ctx, p.category.as_deref(), p.name)?;
    let width = length_parameter(ctx, &mut def, WIDTH, width);
    let height = if p.round {
        None
    } else {
        let height = height_of(ctx, p.height.as_ref(), DEFAULT_SECTION)?;
        Some(length_parameter(ctx, &mut def, HEIGHT, height))
    };
    let (low, high) = low_and_high(&p.points);
    let at = [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0];
    let points = p.points.iter().map(|q| [q[0] - at[0], q[1] - at[1]]);
    def.profiles.push(ProfileDef {
        open: !p.closed,
        vertices: vertices(points.collect(), radius),
        ..profile("path1".to_owned(), Axis::Z, Vec::new())
    });
    def.profiles.push(ProfileDef {
        vertices: section(&width, height.as_deref())?,
        ..profile("section1".to_owned(), Axis::X, Vec::new())
    });
    def.forms.push(FormDef {
        path: Some("path1".to_owned()),
        ..form(
            "body1".to_owned(),
            "section1".to_owned(),
            origin_key(Axis::Z),
        )
    });
    put(ctx, &def, storey.id, at, offset)
}

/// Places a family of bodies that run level beside each other: each is an outline `[v, z]` from
/// `u` to `u` of the frame at `origin`, whose `u` runs along `along` and whose `v` goes to its left.
pub(crate) fn beside(
    ctx: &mut Context<'_>,
    at: (ObjectId, f64),
    (origin, along): (P, P),
    bodies: &[([f64; 2], Vec<P>)],
    name: String,
) -> Result<ObjectId> {
    let on = |u: f64| [origin[0] + along[0] * u, origin[1] + along[1] * u];
    let bodies: Vec<(Vec<P>, Vec<P>)> = bodies
        .iter()
        .map(|([from, to], outline)| (vec![on(*from), on(*to)], outline.clone()))
        .collect();
    carried(ctx, at, origin, &bodies, name)
}

/// Places a family of bodies at `origin`: each is an outline `[v, z]` carried along a level way of
/// the storey, with `v` to the left of it.
pub(crate) fn carried(
    ctx: &mut Context<'_>,
    (storey, offset): (ObjectId, f64),
    origin: P,
    bodies: &[(Vec<P>, Vec<P>)],
    name: String,
) -> Result<ObjectId> {
    let mut def = empty(ctx, None, Some(name))?;
    for (k, (way, outline)) in bodies.iter().enumerate() {
        let (path, section) = (format!("path{}", k + 1), format!("section{}", k + 1));
        let way = way
            .iter()
            .map(|p| [p[0] - origin[0], p[1] - origin[1]])
            .collect();
        def.profiles.push(ProfileDef {
            open: true,
            vertices: vertices(way, None),
            ..profile(path.clone(), Axis::Z, Vec::new())
        });
        def.profiles
            // A section goes to the right of its path.
            .push(profile(
                section.clone(),
                Axis::X,
                outline.iter().map(|p| [-p[0], p[1]]).collect(),
            ));
        def.forms.push(FormDef {
            path: Some(path),
            ..form(format!("body{}", k + 1), section, origin_key(Axis::Z))
        });
    }
    Ok(put(ctx, &def, storey, origin, offset)?.component.0)
}

/// The component a body is added to or cut from, with its family and definition.
fn target(ctx: &Context<'_>, given: Option<IdParam>) -> Result<(Component, Loaded, Definition)> {
    let snapshot = ctx.snapshot();
    let of = |id: ObjectId| spatial::get(snapshot, id).and_then(|o| Component::of(&o));
    let component = match given {
        Some(IdParam(id)) => of(id).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?,
        None => ctx
            .selection()
            .iter()
            .find_map(|id| of(*id))
            .ok_or_else(|| Error::new(codes::NOTHING_SELECTED))?,
    };
    let family = spatial::get(snapshot, component.family_type)
        .and_then(|o| FamilyType::of(&o))
        .and_then(|t| spatial::get(snapshot, t.family))
        .and_then(|o| Loaded::of(&o))
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let def = family.definition()?.as_ref().clone();
    Ok((component, family, def))
}

/// `points` of the project in the frame of `component`'s family.
fn inside(component: &Component, points: &[P]) -> Vec<P> {
    let (s, c) = component.rotation.sin_cos();
    let m = if component.mirror { -1.0 } else { 1.0 };
    points
        .iter()
        .map(|p| {
            let d = [p[0] - component.origin[0], p[1] - component.origin[1]];
            [m * (c * d[0] + s * d[1]), c * d[1] - s * d[0]]
        })
        .collect()
}

/// Commits the changed definition of `family`; every component of it changes with it.
fn change(
    ctx: &mut Context<'_>,
    component: &Component,
    family: &Loaded,
    def: &Definition,
) -> Result<Drawn> {
    commit(
        ctx,
        CommitFamily {
            family: Some(family.record.to_string()),
            text: def.to_text()?,
            mapping: BTreeMap::new(),
            preview: false,
        },
    )?;
    ctx.set_selection_after(vec![component.id]);
    Ok(Drawn {
        component: IdParam(component.id),
        family: IdParam(family.record),
    })
}

fn draw_add(ctx: &mut Context<'_>, p: AddBody) -> Result<Drawn> {
    checked(&p.points)?;
    let (component, family, mut def) = target(ctx, p.component)?;
    let height = height_of(ctx, p.height.as_ref(), DEFAULT_HEIGHT)?;
    let offset = meters(ctx, p.offset.as_ref(), 0.0)?;
    let radius = radius_of(ctx, p.corner_radius.as_ref())?;
    let points = inside(&component, &p.points);
    add_body(
        ctx,
        &mut def,
        points,
        (height, offset),
        (p.top_size, radius),
    )?;
    change(ctx, &component, &family, &def)
}

fn draw_cut(ctx: &mut Context<'_>, p: CutBody) -> Result<Drawn> {
    checked(&p.points)?;
    let (component, family, mut def) = target(ctx, p.component)?;
    // From below the lowest to above the highest point the bodies can reach with their heights.
    let placed = loaded::place(ctx.snapshot(), &component)?;
    let (low, high) = placed
        .evaluation
        .solids
        .iter()
        .map(|s| s.solid.bounding_box())
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), b| {
            (l.min(b.min()[2]), h.max(b.max()[2]))
        });
    if low > high {
        return Err(value_invalid());
    }
    let outline = free("outline", |k| def.profiles.iter().any(|p| p.key == k));
    let points = inside(&component, &p.points);
    def.profiles.push(profile(outline.clone(), Axis::Z, points));
    let from = free("cutbase", |k| def.planes.iter().any(|p| p.key == k));
    def.planes.push(PlaneDef {
        key: from.clone(),
        name: from.clone(),
        axis: Axis::Z,
        offset: number(low.min(0.0) - PAST),
        role: PlaneRole::None,
        strong: false,
    });
    let key = free("cut", |k| def.forms.iter().any(|f| f.key == k));
    // As deep as the highest body can become.
    let depth = (HEIGHTS.1).max(high - low) + 2.0 * PAST;
    def.forms.push(FormDef {
        kind: FormKind::Void,
        depth: Some(number(depth)),
        ..form(key, outline, &from)
    });
    change(ctx, &component, &family, &def)
}

/// The type a span uses: the named one, else the railed panel, loaded when it is not yet.
fn span_type(ctx: &mut Context<'_>, name: Option<&str>) -> Result<ObjectId> {
    if let Some(name) = name {
        return resolve_type(ctx.snapshot(), name).map(|t| t.id);
    }
    let mut def = Definition::from_text(templates::adaptive())?;
    let families = loaded::families(ctx.snapshot());
    if let Some(have) = families.iter().find(|f| f.family == def.header.id) {
        let types = loaded::family_types(ctx.snapshot());
        if let Some(t) = types.iter().find(|t| t.family == have.record) {
            return Ok(t.id);
        }
    }
    if turkish(ctx) {
        "Korkuluklu pano".clone_into(&mut def.header.name);
        let names = [
            ("Height", "Yükseklik"),
            (LENGTH, "Uzunluk"),
            ("Post", "Dikme kesiti"),
            ("Spacing", "En büyük aralık"),
        ];
        for p in &mut def.parameters {
            if let Some((_, name)) = names.iter().find(|n| n.0 == p.key) {
                (*name).clone_into(&mut p.name);
            }
            "Boyutlar".clone_into(&mut p.group);
        }
    }
    load(ctx, &def).map(|(_, ty)| ty)
}

fn span(ctx: &mut Context<'_>, p: Span) -> Result<Spanned> {
    checked(&p.points)?;
    let storey = crate::wall::storey_for(ctx, p.storey)?;
    let offset = meters(ctx, p.offset.as_ref(), 0.0)?;
    let ty = span_type(ctx, p.family_type.as_deref())?;
    let snapshot = ctx.txn()?.snapshot();
    let def = spatial::get(snapshot, ty)
        .and_then(|o| FamilyType::of(&o))
        .and_then(|t| spatial::get(snapshot, t.family))
        .and_then(|o| Loaded::of(&o))
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?
        .definition()?;
    let adapts = def.header.hosting == Hosting::None
        && def.parameter(LENGTH).is_some_and(|p| {
            p.scope == Scope::Instance && p.role == Role::Driving && p.data == DataType::Length
        });
    if !adapts {
        return Err(Error::new(model_codes::FAMILY_INVALID)
            .with_arg("part", "parameter")
            .with_arg("reason", "no_instance_length"));
    }
    let mut pairs: Vec<(P, P)> = p.points.windows(2).map(|w| (w[0], w[1])).collect();
    if let (true, Some(first), Some(last)) = (p.closed, p.points.first(), p.points.last()) {
        pairs.push((*last, *first));
    }
    let mut made = Vec::with_capacity(pairs.len());
    for (a, b) in pairs {
        let d = [b[0] - a[0], b[1] - a[1]];
        let length = d[0].hypot(d[1]);
        if length < SHORTEST {
            continue;
        }
        let c = Component {
            rotation: d[1].atan2(d[0]),
            values: [(LENGTH.to_owned(), number(length))].into(),
            ..component(storey.id, ty, a, offset)
        };
        made.push(create(ctx, COMPONENT, Some(storey.id), c.record())?);
    }
    if made.is_empty() {
        return Err(value_invalid());
    }
    ensure_valid(ctx)?;
    loaded::check_components(ctx.txn()?.snapshot(), Some(&made))?;
    ctx.set_selection_after(made.clone());
    Ok(Spanned {
        components: made.into_iter().map(IdParam).collect(),
    })
}

fn outline(first: &Msg, keep: &'static [&'static str]) -> Arc<PointsPrompts> {
    Arc::new(PointsPrompts {
        first: first.message_id,
        next: Msg {
            message_id: "ab-prompt-mass-next",
        }
        .message_id,
        least: 3,
        keep,
        shapes: true,
    })
}

/// Registers the commands of this module.
///
/// # Errors
/// The errors of the registry.
#[allow(clippy::too_many_lines, reason = "one list of commands")]
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = |m: Msg| m.message_id;
    registry.register(
        CommandSpec::new(
            FAMILY_DRAW,
            label(Msg {
                message_id: "ab-cmd-family-draw-label",
            }),
            label(Msg {
                message_id: "ab-cmd-family-draw-description",
            }),
            draw,
        )
        .with_prompt(outline(
            &Msg {
                message_id: "ab-prompt-family-draw-first",
            },
            &[
                "storey",
                "height",
                "offset",
                "top_size",
                "corner_radius",
                "category",
                "name",
            ],
        )),
    )?;
    registry.register(
        CommandSpec::new(
            FAMILY_SWEEP,
            label(Msg {
                message_id: "ab-cmd-family-sweep-label",
            }),
            label(Msg {
                message_id: "ab-cmd-family-sweep-description",
            }),
            sweep,
        )
        .with_prompt(Arc::new(PointsPrompts {
            first: Msg {
                message_id: "ab-prompt-family-sweep-first",
            }
            .message_id,
            next: Msg {
                message_id: "ab-prompt-mass-next",
            }
            .message_id,
            least: 2,
            keep: &[
                "storey",
                "width",
                "height",
                "round",
                "corner_radius",
                "offset",
                "category",
                "name",
            ],
            shapes: true,
        })),
    )?;
    registry.register(
        CommandSpec::new(
            FAMILY_TURN,
            label(Msg {
                message_id: "ab-cmd-family-turn-label",
            }),
            label(Msg {
                message_id: "ab-cmd-family-turn-description",
            }),
            turn,
        )
        .with_prompt(outline(
            &Msg {
                message_id: "ab-prompt-family-turn-first",
            },
            &["storey", "offset", "category", "name"],
        )),
    )?;
    registry.register(
        CommandSpec::new(
            FAMILY_DRAW_ADD,
            label(Msg {
                message_id: "ab-cmd-family-draw-add-label",
            }),
            label(Msg {
                message_id: "ab-cmd-family-draw-add-description",
            }),
            draw_add,
        )
        .with_prompt(outline(
            &Msg {
                message_id: "ab-prompt-family-draw-add-first",
            },
            &["component", "height", "offset", "top_size", "corner_radius"],
        )),
    )?;
    registry.register(
        CommandSpec::new(
            FAMILY_DRAW_CUT,
            label(Msg {
                message_id: "ab-cmd-family-draw-cut-label",
            }),
            label(Msg {
                message_id: "ab-cmd-family-draw-cut-description",
            }),
            draw_cut,
        )
        .with_prompt(outline(
            &Msg {
                message_id: "ab-prompt-family-draw-cut-first",
            },
            &["component"],
        )),
    )?;
    registry.register(
        CommandSpec::new(
            COMPONENT_SPAN,
            label(Msg {
                message_id: "ab-cmd-component-span-label",
            }),
            label(Msg {
                message_id: "ab-cmd-component-span-description",
            }),
            span,
        )
        .with_prompt(Arc::new(PointsPrompts {
            first: Msg {
                message_id: "ab-prompt-component-span-first",
            }
            .message_id,
            next: Msg {
                message_id: "ab-prompt-component-span-next",
            }
            .message_id,
            least: 2,
            keep: &["storey", "type", "offset"],
            shapes: false,
        })),
    )?;
    Ok(())
}
