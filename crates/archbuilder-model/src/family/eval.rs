//! The family evaluator (ADR 0009, section 3): a definition, a type and instance values become
//! parameter values, reference plane positions, closed solids (joined where they belong together,
//! voids subtracted), symbolic geometry and reporting values, all in the family's own frame and
//! derived: nothing here is stored.
//!
//! Evaluation order: type-scope parameters, then instance-scope parameters, reference planes,
//! forms (solids, then voids), visibility, symbols, and last the reporting parameters, which read
//! `solid_volume`, `size_x`, `size_y` and `size_z` of the evaluated solids. A failure is an
//! error naming the form, parameter or plane that failed.
//!
//! shortcut: the budget of one evaluation counts the bytes of the formulas evaluated, a bound on
//! their nodes, instead of the steps `arc-solve` takes; replace when `arc-solve` reports steps.

use std::collections::BTreeMap;
use std::sync::Arc;

use arc_base::math::{Matrix4, Point3, Transform3, Vector3};
use arc_base::{Error, Limits, ObjectId, Result, Tolerance};
use arc_geom::{FaceTag, PlaneFrame, Polyhedron, PrismTool, extrude};
use arc_mesh::boolean::BooleanOp;
use arc_solve::{Functions, Value as SolveValue};

use super::combine::combined;
use super::def::{
    ArrayDef, ArrayKind, Axis, Definition, Detail, FormKind, NestedUse, Role, Scope, SymbolKind,
    Version, Vertex, ViewKind, Visibility, limits as def_limits, origin_key,
};
use crate::error::codes;
use crate::expr::{self, DataType, Evaluated, Node, Stored};
use crate::floor::{Boundary, flatten_edge, loops_apart};

/// The most formula bytes one evaluation may run.
pub const BUDGET: usize = 1_000_000;
/// The chord tolerance arcs are faceted at, in meters.
pub const CHORD: f64 = 0.002;

/// What a form or symbol shows with: its levels, views and the result of its condition.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    /// The detail levels; empty means all.
    pub details: Vec<Detail>,
    /// The view orientations; empty means all.
    pub views: Vec<ViewKind>,
    /// The condition evaluated; true without one.
    pub when: bool,
}

impl Shown {
    /// Whether it shows at `detail` in `view`.
    #[must_use]
    pub fn at(&self, detail: Detail, view: ViewKind) -> bool {
        self.when
            && (self.details.is_empty() || self.details.contains(&detail))
            && (self.views.is_empty() || self.views.contains(&view))
    }
}

/// One evaluated solid form.
#[derive(Debug, Clone)]
pub struct FormSolid {
    /// The form's key.
    pub form: String,
    /// The solid, in the family's frame, voids subtracted.
    pub solid: Polyhedron,
    /// The stable role of each face (`family.form[<key>].<face>`), in face order.
    pub roles: Vec<String>,
    /// The material slot.
    pub material: String,
    /// The subcategory.
    pub subcategory: String,
    /// Visibility.
    pub shown: Shown,
}

/// One evaluated symbolic element, in the coordinates of its view.
#[derive(Debug, Clone, PartialEq)]
pub struct SymbolOut {
    /// The key.
    pub key: String,
    /// The view orientation.
    pub view: ViewKind,
    /// Line, region or mask.
    pub kind: SymbolKind,
    /// The subcategory.
    pub subcategory: String,
    /// The points, arcs faceted; closed for regions and masks (the first point is not repeated).
    pub points: Vec<[f64; 2]>,
    /// Visibility.
    pub shown: Shown,
}

/// The result of evaluating a definition.
#[derive(Debug, Clone)]
pub struct Evaluation {
    /// Every parameter's value, by key.
    pub values: BTreeMap<String, Evaluated>,
    /// The position of each reference plane along its axis, by key (origin planes included).
    pub planes: BTreeMap<String, f64>,
    /// The solids.
    pub solids: Vec<FormSolid>,
    /// The symbolic elements.
    pub symbols: Vec<SymbolOut>,
    /// The total volume of the solids, in cubic meters.
    pub volume: f64,
    /// The size of the bounding box of the solids, `[x, y, z]`.
    pub size: [f64; 3],
    /// The shared nested children: derived elements of their own, in this family's frame.
    pub shared: Vec<SharedOut>,
    /// The evaluated profiles of a profile family (empty for other categories).
    pub profiles: Vec<ProfileOut>,
    /// The host-cutting voids of a hosted family: the box of each, in the family's frame.
    pub host_cuts: Vec<HostCut>,
}

/// A host-cutting void: its form key and its bounding box in the family's frame.
#[derive(Debug, Clone, PartialEq)]
pub struct HostCut {
    /// The form's key.
    pub form: String,
    /// The least corner.
    pub min: [f64; 3],
    /// The greatest corner.
    pub max: [f64; 3],
}

/// A shared nested child: its key (with `#index` for an array copy), the child family, the
/// evaluation of the child in its own frame and where the child lies in the parent's frame.
#[derive(Debug, Clone)]
pub struct SharedOut {
    /// The nested-use key, `key#i` for copy `i` of an array.
    pub key: String,
    /// The child family's identifier.
    pub family: ObjectId,
    /// The child's type name, when it has one.
    pub type_name: Option<String>,
    /// The child's evaluation (shared by the copies of an array).
    pub evaluation: Arc<Evaluation>,
    /// The child's frame in the parent's frame, row-major.
    pub matrix: [[f64; 4]; 4],
}

/// An evaluated profile of a profile family, in the plane's `(u, v)` coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileOut {
    /// The key.
    pub key: String,
    /// The axis the plane is perpendicular to.
    pub axis: Axis,
    /// Whether the polyline is open; a closed one does not repeat its first point.
    pub open: bool,
    /// The points, arcs faceted.
    pub points: Vec<[f64; 2]>,
}

/// What an evaluation reads besides the definition: the type, the instance's own values and the
/// document variables.
pub struct Inputs<'a> {
    /// The type by name; none uses the defaults.
    pub type_name: Option<&'a str>,
    /// The instance's own values, by parameter key.
    pub instance: &'a BTreeMap<String, Stored>,
    /// The document variables by formula identifier.
    pub variables: &'a dyn Fn(&str) -> Option<SolveValue>,
    /// The definition of a pinned child family and version, for nested uses.
    pub children: &'a dyn Fn(ObjectId, Version) -> Option<Arc<Definition>>,
}

/// What nested evaluations share: the budget, the placed children and the families being
/// evaluated (to refuse a cycle).
#[derive(Default)]
struct Shared {
    spent: usize,
    placed: usize,
    stack: Vec<ObjectId>,
}

fn form_failed(form: &str, reason: &str) -> Error {
    Error::new(codes::FAMILY_FORM)
        .with_arg("form", form)
        .with_arg("reason", reason)
}

fn failed_in(form: &str, e: &Error) -> Error {
    form_failed(form, e.code())
}

struct Run<'a> {
    names: BTreeMap<String, SolveValue>,
    variables: &'a dyn Fn(&str) -> Option<SolveValue>,
    functions: Functions,
    spent: usize,
}

impl Run<'_> {
    fn lookup(&self, name: &str) -> Option<SolveValue> {
        self.names
            .get(name)
            .cloned()
            .or_else(|| (self.variables)(name))
    }

    fn charge(&mut self, s: &Stored) -> Result<()> {
        if let Stored::Formula(f) = s {
            self.spent += f.text().len();
            if self.spent > BUDGET {
                return Err(Error::new(codes::FAMILY_LIMIT).with_arg("limit", "steps"));
            }
        }
        Ok(())
    }

    fn eval(&mut self, s: &Stored, data: DataType) -> Result<Evaluated> {
        self.charge(s)?;
        let lookup = |n: &str| -> Result<Option<SolveValue>> { Ok(self.lookup(n)) };
        s.evaluate_with(&lookup, data, Some(&self.functions))
    }

    fn length(&mut self, s: Option<&Stored>, what: &str, form: &str) -> Result<f64> {
        let Some(s) = s else { return Ok(0.0) };
        match self.eval(s, DataType::Length) {
            Ok(Evaluated::Number(v)) => Ok(v),
            Ok(_) => Err(form_failed(form, what)),
            Err(e) => Err(e.with_arg("form", form)),
        }
    }

    fn length_of(&mut self, s: Option<&Stored>, data: DataType, form: &str) -> Result<f64> {
        let Some(s) = s else { return Ok(0.0) };
        match self.eval(s, data) {
            Ok(Evaluated::Number(v)) if v.is_finite() => Ok(v),
            Ok(_) => Err(form_failed(form, "value")),
            Err(e) => Err(e.with_arg("form", form)),
        }
    }

    fn plane(&self, key: &str, planes: &BTreeMap<String, f64>) -> f64 {
        planes.get(key).copied().unwrap_or(0.0)
    }

    /// The points and bulges of a loop.
    fn loop_of(
        &mut self,
        vs: &[Vertex],
        planes: &BTreeMap<String, f64>,
        owner: &str,
        open: bool,
    ) -> Result<(Vec<[f64; 2]>, Vec<f64>)> {
        let (mut points, mut bulges, mut radii) = (Vec::new(), Vec::new(), Vec::new());
        for v in vs {
            let u = v.u.as_deref().map_or(0.0, |k| self.plane(k, planes))
                + self.length(v.du.as_ref(), "vertex", owner)?;
            let w = v.v.as_deref().map_or(0.0, |k| self.plane(k, planes))
                + self.length(v.dv.as_ref(), "vertex", owner)?;
            let bulge = match &v.bulge {
                Some(b) => match self.eval(b, DataType::Number) {
                    Ok(Evaluated::Number(n)) => n,
                    Ok(_) => return Err(form_failed(owner, "bulge")),
                    Err(e) => return Err(e.with_arg("form", owner)),
                },
                None => 0.0,
            };
            if !(u.is_finite() && w.is_finite()) {
                return Err(form_failed(owner, "not_finite"));
            }
            points.push([u, w]);
            bulges.push(bulge);
            radii.push(self.length_or_zero(v.radius.as_ref(), owner)?);
        }
        if radii.iter().all(|r| *r == 0.0) {
            return Ok((points, bulges));
        }
        super::shape::rounded(&points, &bulges, &radii, open)
            .ok_or_else(|| form_failed(owner, "radius"))
    }

    fn length_or_zero(&mut self, s: Option<&Stored>, owner: &str) -> Result<f64> {
        if s.is_none() {
            return Ok(0.0);
        }
        self.length(s, "vertex", owner)
    }

    /// The points of the profile `key`, its arcs in straight pieces, and whether it is open.
    fn flat(
        &mut self,
        def: &Definition,
        key: &str,
        planes: &BTreeMap<String, f64>,
        owner: &str,
    ) -> Result<(Vec<[f64; 2]>, bool, Axis)> {
        let p = def
            .profiles
            .iter()
            .find(|p| p.key == key)
            .ok_or_else(|| form_failed(owner, "profile"))?;
        let (points, bulges) = self.loop_of(&p.vertices, planes, owner, p.open)?;
        Ok((flattened(&points, &bulges, p.open), p.open, p.axis))
    }

    /// The number `s` of a form, 0 without one.
    fn of_form(&mut self, s: Option<&Stored>, data: DataType, form: &str) -> Result<Option<f64>> {
        s.map(|s| self.length_of(Some(s), data, form)).transpose()
    }

    /// The closed outlines `keys` of the form `owner`, arcs in straight pieces.
    fn outlines(
        &mut self,
        def: &Definition,
        keys: &[String],
        planes: &BTreeMap<String, f64>,
        owner: &str,
    ) -> Result<Vec<Vec<[f64; 2]>>> {
        keys.iter()
            .map(|k| {
                self.flat(def, k, planes, owner)
                    .map(|(points, _, _)| points)
            })
            .collect()
    }

    /// The body of the form `f` where it lies in the family, how far it goes along its axis and
    /// what a void of it cuts with.
    #[allow(clippy::type_complexity, reason = "its callers take it apart")]
    fn body(
        &mut self,
        def: &Definition,
        f: &super::def::FormDef,
        planes: &BTreeMap<String, f64>,
    ) -> Result<(Polyhedron, f64, Option<(arc_geom::Region, PlaneFrame)>)> {
        let (solid, height, prism) = match &f.path {
            Some(path) => (self.swept(def, f, path, planes)?, 1.0, None),
            None => self.extruded(def, f, planes)?,
        };
        let solid = match &f.frame {
            Some(m) => solid
                .transformed(
                    &to_transform(&matrix_of(m)),
                    &Tolerance::DEFAULT,
                    &Limits::DEFAULT,
                )
                .map_err(|e| failed_in(&f.key, &e))?,
            None => solid,
        };
        Ok((solid, height, prism))
    }

    /// The body of a form that extrudes or turns its profile, how far it goes and what a void of
    /// it cuts with.
    #[allow(clippy::type_complexity, reason = "one caller takes it apart")]
    fn extruded(
        &mut self,
        def: &Definition,
        f: &super::def::FormDef,
        planes: &BTreeMap<String, f64>,
    ) -> Result<(Polyhedron, f64, Option<(arc_geom::Region, PlaneFrame)>)> {
        let (tolerance, limits) = (Tolerance::DEFAULT, Limits::DEFAULT);
        let Some(profile) = def.profiles.iter().find(|p| p.key == f.profile) else {
            return Err(form_failed(&f.key, "profile"));
        };
        let (points, bulges) = self.loop_of(&profile.vertices, planes, &f.key, false)?;
        let (mut loops, mut arcs) = (vec![points], vec![bulges]);
        for key in &f.holes {
            let hole = def.profiles.iter().find(|p| p.key == *key);
            let hole = hole.ok_or_else(|| form_failed(&f.key, "profile"))?;
            let (points, bulges) = self.loop_of(&hole.vertices, planes, &f.key, false)?;
            loops.push(points);
            arcs.push(bulges);
        }
        let region = Boundary {
            loops,
            bulges: arcs,
        }
        .region()
        .map_err(|e| failed_in(&f.key, &e))?;
        let begin = self.of_form(f.start.as_ref(), DataType::Length, &f.key)?;
        let from = self.plane(&f.from, planes) + begin.unwrap_or(0.0);
        let height = match (&f.to, &f.depth) {
            // Only the outline is read from it.
            (None, None) if f.turned => 1.0,
            (Some(to), _) => self.plane(to, planes) - from,
            (None, d) => self.length(d.as_ref(), "depth", &f.key)?,
        };
        let (u, v) = profile.axis.plane_axes();
        let origin = Point3::origin() + axis_vector(profile.axis) * from;
        let frame = PlaneFrame::new(origin, axis_vector(u), axis_vector(v), &tolerance)
            .map_err(|e| failed_in(&f.key, &e))?;
        // A twisted form and one with two ends still check their outline here.
        let solid = extrude(&region, &frame, height, CHORD, &tolerance, &limits)
            .map_err(|e| failed_in(&f.key, &e))?;
        let taper = match &f.taper {
            None => None,
            Some(taper) => match self.eval(taper, DataType::Number) {
                Ok(Evaluated::Number(n)) => Some(n),
                Ok(_) => return Err(form_failed(&f.key, "taper")),
                Err(e) => return Err(e.with_arg("form", f.key.as_str())),
            },
        };
        let solid = if f.turned {
            let start = self.of_form(f.angle_from.as_ref(), DataType::Angle, &f.key)?;
            let angle = self.of_form(f.angle.as_ref(), DataType::Angle, &f.key)?;
            super::shape::turned(&solid, profile.axis, start.unwrap_or(0.0), angle)
                .ok_or_else(|| form_failed(&f.key, "axis"))?
                .map_err(|e| failed_in(&f.key, &e))?
        } else if f.twist.is_some() || f.end_profile.is_some() {
            let twist = self.of_form(f.twist.as_ref(), DataType::Angle, &f.key)?;
            let keys = [std::slice::from_ref(&f.profile), &f.holes].concat();
            let loops = self.outlines(def, &keys, planes, &f.key)?;
            let end = match &f.end_profile {
                Some(key) => {
                    let end = self.flat(def, key, planes, &f.key)?.0;
                    Boundary::polygons(vec![end.clone()])
                        .region()
                        .map_err(|e| failed_in(&f.key, &e))?;
                    Some(end)
                }
                None => None,
            };
            let change = super::shape::Change {
                taper,
                twist: twist.unwrap_or(0.0),
                end,
            };
            super::shape::drawn_out(loops, profile.axis, (from, from + height), &change)
                .map_err(|reason| form_failed(&f.key, reason))?
                .map_err(|e| failed_in(&f.key, &e))?
        } else if let Some(size) = taper {
            super::shape::tapered(&solid, profile.axis, from + height, size)
                .ok_or_else(|| form_failed(&f.key, "taper"))?
                .map_err(|e| failed_in(&f.key, &e))?
        } else {
            solid
        };
        Ok((solid, height, f.is_plain().then_some((region, frame))))
    }

    /// The body of a form that carries its profile along the path `path`.
    fn swept(
        &mut self,
        def: &Definition,
        f: &super::def::FormDef,
        path: &str,
        planes: &BTreeMap<String, f64>,
    ) -> Result<Polyhedron> {
        let (section, _, across) = self.flat(def, &f.profile, planes, &f.key)?;
        // The first coordinate of a plane across the y axis goes up.
        let upright = |mut points: Vec<[f64; 2]>| {
            if across == Axis::Y {
                for p in &mut points {
                    p.swap(0, 1);
                }
            }
            points
        };
        let section = upright(section);
        let (points, open, axis) = self.flat(def, path, planes, &f.key)?;
        let level = self.plane(&f.from, planes);
        if f.frame.is_none() && f.holes.is_empty() && f.end_profile.is_none() && f.rise.is_none() {
            return super::shape::swept(&section, (&points, open), axis, level)
                .ok_or_else(|| form_failed(&f.key, "path"))?
                .map_err(|e| failed_in(&f.key, &e));
        }
        let holes = self.outlines(def, &f.holes, planes, &f.key)?;
        let holes: Vec<_> = holes.into_iter().map(&upright).collect();
        // The section and its holes together say whether they cross.
        Boundary::polygons([std::slice::from_ref(&section), &holes].concat())
            .region()
            .map_err(|e| failed_in(&f.key, &e))?;
        let end = match &f.end_profile {
            Some(key) => {
                let end = upright(self.flat(def, key, planes, &f.key)?.0);
                Boundary::polygons(vec![end.clone()])
                    .region()
                    .map_err(|e| failed_in(&f.key, &e))?;
                Some(end)
            }
            None => None,
        };
        let rise = self.of_form(f.rise.as_ref(), DataType::Length, &f.key)?;
        let carry = super::shape::Carry {
            holes,
            end,
            rise: rise.unwrap_or(0.0),
        };
        super::shape::carried(&section, (&points, open), axis, level, &carry)
            .map_err(|reason| form_failed(&f.key, reason))?
            .map_err(|e| failed_in(&f.key, &e))
    }

    fn shown(&mut self, v: &Visibility, owner: &str) -> Result<Shown> {
        let when = match &v.when {
            None => true,
            Some(f) => {
                let s = Stored::Formula(f.clone());
                match self.eval(&s, DataType::Boolean) {
                    Ok(Evaluated::Bool(b)) => b,
                    Ok(_) => return Err(form_failed(owner, "when")),
                    Err(e) => return Err(e.with_arg("form", owner)),
                }
            }
        };
        Ok(Shown {
            details: v.details.clone(),
            views: v.views.clone(),
            when,
        })
    }
}

type Matrix = [[f64; 4]; 4];

/// The rows of the matrix that takes a form to its place in the family.
fn matrix_of(m: &super::def::FormFrame) -> Matrix {
    let row = |k: usize| [m.x[k], m.y[k], m.z[k], m.at[k]];
    [row(0), row(1), row(2), [0.0, 0.0, 0.0, 1.0]]
}

/// Whether the boxes of two solids overlap by more than `small`.
fn overlap(a: &Polyhedron, b: &Polyhedron, small: f64) -> bool {
    let (a, b) = (a.bounding_box(), b.bounding_box());
    (0..3).all(|i| a.min()[i] < b.max()[i] - small && b.min()[i] < a.max()[i] - small)
}

/// The body of the void `n` with the faces it leaves in what it cuts named after it.
fn as_opening(body: &Polyhedron, n: usize) -> Result<Polyhedron> {
    let opening = u32::try_from(n).unwrap_or(u32::MAX);
    let faces = body
        .faces()
        .iter()
        .map(|f| {
            let (curve, facet) = match f.tag {
                FaceTag::Side { curve, facet, .. } => (curve, facet),
                FaceTag::Top => (u32::MAX, 1),
                _ => (u32::MAX, 0),
            };
            f.clone().with_tag(FaceTag::OpeningWall {
                opening,
                curve,
                facet,
            })
        })
        .collect();
    Polyhedron::new(
        body.vertices().to_vec(),
        faces,
        &Tolerance::DEFAULT,
        &Limits::DEFAULT,
    )
}

/// An evaluated solid: its key, its body, whether it goes along its axis, and its form.
type SolidOf<'a> = (String, Polyhedron, bool, &'a super::def::FormDef);

/// `solids` with those of one word joined into the first of them.
fn joined(solids: Vec<SolidOf<'_>>) -> Result<Vec<SolidOf<'_>>> {
    let mut out: Vec<SolidOf<'_>> = Vec::with_capacity(solids.len());
    for one in solids {
        let first = one
            .3
            .joined
            .as_ref()
            .and_then(|word| out.iter_mut().find(|o| o.3.joined.as_ref() == Some(word)));
        match first {
            Some(o) => {
                // Bodies that only lie apart stay two shells of one solid.
                o.1 = combined(&o.1, &one.1, BooleanOp::Union)
                    .map_err(|e| form_failed(&one.0, e.code()))?
                    .ok_or_else(|| form_failed(&one.0, "no_material"))?;
            }
            None => out.push(one),
        }
    }
    Ok(out)
}

/// The corners of a loop, its arcs in straight pieces; an open one ends at its last point.
fn flattened(points: &[[f64; 2]], bulges: &[f64], open: bool) -> Vec<[f64; 2]> {
    let n = points.len();
    let mut flat = Vec::new();
    for (i, (point, bulge)) in points.iter().zip(bulges).enumerate() {
        if open && i + 1 == n {
            flat.push(*point);
        } else {
            flat.extend(flatten_edge(*point, points[(i + 1) % n], *bulge, CHORD));
        }
    }
    flat
}

const IDENTITY: Matrix = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

pub(super) fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    let mut out = [[0.0; 4]; 4];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = (0..4).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

pub(super) fn to_transform(m: &Matrix) -> Transform3 {
    Transform3::from_matrix_unchecked(Matrix4::new(
        m[0][0], m[0][1], m[0][2], m[0][3], m[1][0], m[1][1], m[1][2], m[1][3], m[2][0], m[2][1],
        m[2][2], m[2][3], m[3][0], m[3][1], m[3][2], m[3][3],
    ))
}

/// The turn by `angle` about the vertical axis, then the move by `at`.
fn placement(angle: f64, at: [f64; 3]) -> Matrix {
    let (s, c) = angle.sin_cos();
    [
        [c, -s, 0.0, at[0]],
        [s, c, 0.0, at[1]],
        [0.0, 0.0, 1.0, at[2]],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

/// An array evaluated: how many copies and how copy `i` is placed.
struct Layout {
    kind: ArrayKind,
    axis: Axis,
    count: usize,
    spacing: f64,
    step: f64,
    center: [f64; 2],
}

impl Layout {
    fn matrix(&self, i: usize) -> Matrix {
        #[allow(clippy::cast_precision_loss, reason = "a count is at most 10,000")]
        let n = i as f64;
        match self.kind {
            ArrayKind::Linear => {
                let mut at = [0.0; 3];
                at[match self.axis {
                    Axis::X => 0,
                    Axis::Y => 1,
                    Axis::Z => 2,
                }] = n * self.spacing;
                placement(0.0, at)
            }
            ArrayKind::Radial => {
                // Turn about the center: move the center to the origin, turn, move back.
                let turn = placement(n * self.step, [0.0; 3]);
                let [cx, cy] = self.center;
                let (s, c) = (n * self.step).sin_cos();
                let at = [cx - (c * cx - s * cy), cy - (s * cx + c * cy), 0.0];
                let mut m = turn;
                m[0][3] = at[0];
                m[1][3] = at[1];
                m
            }
        }
    }
}

impl Run<'_> {
    /// The evaluated array `a` that repeats `owner`.
    fn layout(&mut self, a: &ArrayDef, owner: &str) -> Result<Layout> {
        let number = |run: &mut Self, s: &Stored, data| match run.eval(s, data) {
            Ok(Evaluated::Number(v)) if v.is_finite() => Ok(v),
            Ok(_) => Err(form_failed(owner, "array")),
            Err(e) => Err(e.with_arg("form", owner)),
        };
        let count = number(self, &a.count, DataType::Integer)?;
        if !(1.0..=to_f64(def_limits::PLACED_CHILDREN)).contains(&count) {
            return Err(Error::new(codes::FAMILY_LIMIT).with_arg("limit", "array_count"));
        }
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "checked above"
        )]
        let count = count as usize;
        let spacing = match &a.spacing {
            Some(s) => number(self, s, DataType::Length)?,
            None => 0.0,
        };
        let full = std::f64::consts::TAU;
        let angle = match &a.angle {
            Some(s) => number(self, s, DataType::Angle)?,
            None => full,
        };
        let mut center = [0.0; 2];
        for (c, s) in center.iter_mut().zip(&a.center) {
            if let Some(s) = s {
                *c = number(self, s, DataType::Length)?;
            }
        }
        Ok(Layout {
            kind: a.kind,
            axis: a.axis,
            count,
            spacing,
            step: angle / to_f64(count),
            center,
        })
    }
}

#[allow(clippy::cast_precision_loss, reason = "counts are small")]
fn to_f64(n: usize) -> f64 {
    n as f64
}

fn axis_vector(a: Axis) -> Vector3 {
    match a {
        Axis::X => Vector3::new(1.0, 0.0, 0.0),
        Axis::Y => Vector3::new(0.0, 1.0, 0.0),
        Axis::Z => Vector3::new(0.0, 0.0, 1.0),
    }
}

fn suffix_of(tag: FaceTag, forward: bool, voids: &[String], index: usize) -> String {
    match tag {
        FaceTag::Top => (if forward { "end" } else { "start" }).to_owned(),
        FaceTag::Bottom => (if forward { "start" } else { "end" }).to_owned(),
        FaceTag::Side {
            loop_index,
            curve,
            facet,
        } => format!("side.{loop_index}.{curve}.{facet}"),
        FaceTag::OpeningWall {
            opening,
            curve,
            facet,
        } => {
            let key = usize::try_from(opening)
                .ok()
                .and_then(|o| voids.get(o))
                .map_or("?", String::as_str);
            format!("void[{key}].{curve}.{facet}")
        }
        _ => format!("face.{index}"),
    }
}

/// Evaluates `def` (validated by the caller or by [`Definition::validate`]) for `inputs`.
///
/// # Errors
/// `ab.family.type_unknown`; the formula errors with the `parameter` or `form` argument;
/// `ab.family.form_failed` naming the form for a profile or extrusion the solid kernel refuses,
/// a void that does not pass through the solids it meets, or a result without material;
/// `ab.family.limit_exceeded`.
#[allow(
    clippy::too_many_lines,
    clippy::cognitive_complexity,
    reason = "one pass over the parts of a definition, in order"
)]
pub fn evaluate(def: &Definition, inputs: &Inputs<'_>) -> Result<Evaluation> {
    let mut shared = Shared::default();
    shared.stack.push(def.header.id);
    evaluate_in(def, inputs, &mut shared)
}

/// The values of the parameters and the positions of the reference planes, and the run that goes on
/// from them.
#[allow(clippy::type_complexity, reason = "its callers take it apart")]
fn begin<'a>(
    def: &Definition,
    inputs: &Inputs<'a>,
    spent: usize,
) -> Result<(Run<'a>, BTreeMap<String, Evaluated>, BTreeMap<String, f64>)> {
    let ty = match inputs.type_name {
        None => None,
        Some(n) => Some(
            def.type_named(n)
                .ok_or_else(|| Error::new(codes::FAMILY_TYPE_UNKNOWN).with_arg("type", n))?,
        ),
    };
    let type_value = |key: &str| ty.and_then(|t| t.values.get(key));
    let mut run = Run {
        names: BTreeMap::new(),
        variables: inputs.variables,
        functions: super::table::functions(&def.tables)?,
        spent,
    };
    let mut values: BTreeMap<String, Evaluated> = BTreeMap::new();
    // Parameters: type scope reads variables only; instance scope also reads the type's.
    for scope in [Scope::Type, Scope::Instance] {
        let picked: Vec<(&super::def::ParamDef, Option<&Stored>)> = def
            .parameters
            .iter()
            .filter(|p| p.scope == scope && p.role == Role::Driving)
            .map(|p| {
                let own = (scope == Scope::Instance)
                    .then(|| inputs.instance.get(&p.key))
                    .flatten();
                (p, own.or_else(|| type_value(&p.key)).or(p.default.as_ref()))
            })
            .collect();
        for (_, s) in &picked {
            if let Some(s) = s {
                run.charge(s)?;
            }
        }
        let nodes: Vec<Node<'_>> = picked
            .iter()
            .map(|(p, s)| Node {
                key: p.id,
                identifier: &p.key,
                name: &p.name,
                data: p.data,
                value: *s,
            })
            .collect();
        let outer = |n: &str| run.names.get(n).cloned().or_else(|| (inputs.variables)(n));
        let results = expr::evaluate_scope_with(&nodes, &outer, Some(&run.functions))?;
        for ((p, _), v) in picked.iter().zip(results) {
            run.names.insert(p.key.clone(), v.to_solve(p.data));
            values.insert(p.key.clone(), v);
        }
    }
    // Rules of the values: bounds and allowed texts.
    for p in &def.parameters {
        if let Some(v) = values.get(&p.key) {
            let rule = crate::parameter::Rule {
                minimum: p.minimum,
                maximum: p.maximum,
                allowed: p.allowed.clone(),
                required: false,
                reject: true,
            };
            if let Some(rule) = rule.broken(Some(v)) {
                return Err(Error::new(codes::PARAM_RULE)
                    .with_arg("parameter", p.name.as_str())
                    .with_arg("object", def.header.name.as_str())
                    .with_arg("rule", rule));
            }
        }
    }
    // Reference planes.
    let mut planes: BTreeMap<String, f64> = Axis::ALL
        .into_iter()
        .map(|a| (origin_key(a).to_owned(), 0.0))
        .collect();
    for p in &def.planes {
        let v = match run.eval(&p.offset, DataType::Length) {
            Ok(Evaluated::Number(v)) if v.is_finite() => v,
            Ok(_) => return Err(Error::new(codes::FAMILY_PLANE).with_arg("plane", p.key.as_str())),
            Err(e) => return Err(e.with_arg("plane", p.key.as_str())),
        };
        planes.insert(p.key.clone(), v);
    }
    Ok((run, values, planes))
}

/// The outline of a profile with its arcs, as the values of the parameters give it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Outline {
    /// The corners.
    pub points: Vec<[f64; 2]>,
    /// The bulge of the edge that starts at each.
    pub bulges: Vec<f64>,
    /// Whether the last corner does not go on to the first.
    pub open: bool,
}

impl Outline {
    /// The corners with the arcs in straight pieces.
    #[must_use]
    pub fn flat(&self) -> Vec<[f64; 2]> {
        flattened(&self.points, &self.bulges, self.open)
    }
}

/// The body of one form by itself: nothing is cut from it and it is joined to nothing.
#[derive(Debug, Clone)]
pub struct Body {
    /// The form's key.
    pub form: String,
    /// Solid or void.
    pub kind: FormKind,
    /// The body, in the family's frame.
    pub solid: Polyhedron,
}

/// The bodies of the forms of `def`, each by itself and without the copies of arrays, as its first
/// type gives them.
///
/// # Errors
/// As [`evaluate`], for the parameters, planes and forms.
pub fn bodies(def: &Definition) -> Result<Vec<Body>> {
    let mut read = Reading::of(def)?;
    def.forms
        .iter()
        .map(|f| {
            let (solid, ..) = read.run.body(def, f, &read.planes)?;
            Ok(Body {
                form: f.key.clone(),
                kind: f.kind,
                solid,
            })
        })
        .collect()
}

/// The solids of `def`, joined and cut, as its first type gives them.
///
/// # Errors
/// As [`evaluate`].
pub fn solids(def: &Definition) -> Result<Vec<FormSolid>> {
    let inputs = Inputs {
        type_name: def.types.first().map(|t| t.name.as_str()),
        instance: &BTreeMap::new(),
        variables: &|_| None,
        children: &|_, _| None,
    };
    evaluate(def, &inputs).map(|e| e.solids)
}

/// The numbers behind the formulas of a definition, for whoever edits its forms by hand: those of
/// its first type.
pub struct Reading<'a> {
    def: &'a Definition,
    run: Run<'a>,
    planes: BTreeMap<String, f64>,
}

impl<'a> Reading<'a> {
    /// Reads `def`.
    ///
    /// # Errors
    /// The errors of the parameters and planes, as [`evaluate`].
    pub fn of(def: &'a Definition) -> Result<Self> {
        let none = BTreeMap::new();
        let inputs = Inputs {
            type_name: def.types.first().map(|t| t.name.as_str()),
            instance: &none,
            variables: &|_| None,
            children: &|_, _| None,
        };
        let (run, _, planes) = begin(def, &inputs, 0)?;
        Ok(Self {
            def,
            run: Run {
                names: run.names,
                variables: &|_| None,
                functions: run.functions,
                spent: run.spent,
            },
            planes,
        })
    }

    /// The outline of the profile `key`.
    ///
    /// # Errors
    /// `ab.family.form_failed` for a profile that is not there or does not evaluate.
    pub fn outline(&mut self, key: &str) -> Result<Outline> {
        let profile = self.def.profiles.iter().find(|p| p.key == key);
        let profile = profile.ok_or_else(|| form_failed(key, "profile"))?;
        let (points, bulges) =
            self.run
                .loop_of(&profile.vertices, &self.planes, key, profile.open)?;
        Ok(Outline {
            points,
            bulges,
            open: profile.open,
        })
    }

    /// The number `value`, `or` without one.
    ///
    /// # Errors
    /// The errors of the formula.
    pub fn number(&mut self, value: Option<&Stored>, data: DataType, or: f64) -> Result<f64> {
        value.map_or(Ok(or), |v| self.run.length_of(Some(v), data, ""))
    }

    /// Where the reference plane `key` lies along its axis.
    #[must_use]
    pub fn plane(&self, key: &str) -> f64 {
        self.run.plane(key, &self.planes)
    }
}

#[allow(
    clippy::too_many_lines,
    clippy::cognitive_complexity,
    reason = "one pass over the parts of a definition, in order"
)]
fn evaluate_in(def: &Definition, inputs: &Inputs<'_>, ctx: &mut Shared) -> Result<Evaluation> {
    let tolerance = Tolerance::DEFAULT;
    let limits = Limits::DEFAULT;
    let (mut run, mut values, planes) = begin(def, inputs, ctx.spent)?;
    // Forms.
    struct Void<'a> {
        key: String,
        /// What a prism between two planes cuts with: its region, its frame, its start and end.
        prism: Option<(arc_geom::Region, PlaneFrame, f64, f64)>,
        body: Polyhedron,
        form: &'a super::def::FormDef,
    }
    // The outline of each plain prism: a void beside one, though within its box, does not cut it.
    let mut outlines: BTreeMap<String, (Axis, Vec<[f64; 2]>)> = BTreeMap::new();
    let mut solids: Vec<(String, Polyhedron, bool, &super::def::FormDef)> = Vec::new();
    let mut voids: Vec<Void<'_>> = Vec::new();
    let mut host_cuts: Vec<HostCut> = Vec::new();
    let mut ordered: Vec<&super::def::FormDef> = def.forms.iter().collect();
    ordered.sort_by(|a, b| a.key.cmp(&b.key));
    for f in ordered {
        let (solid, height, prism) = run.body(def, f, &planes)?;
        let layout = match def.arrays.iter().find(|a| a.target == f.key) {
            Some(a) => Some(run.layout(a, &f.key)?),
            None => None,
        };
        let count = layout.as_ref().map_or(1, |l| l.count);
        if f.is_plain() && layout.is_none() {
            let (points, _, axis) = run.flat(def, &f.profile, &planes, &f.key)?;
            outlines.insert(f.key.clone(), (axis, points));
        }
        ctx.placed += count;
        if ctx.placed > def_limits::PLACED_CHILDREN {
            return Err(Error::new(codes::FAMILY_LIMIT).with_arg("limit", "placed_children"));
        }
        for i in 0..count {
            let m = layout.as_ref().map_or(IDENTITY, |l| l.matrix(i));
            let (key, copy) = if i == 0 {
                (f.key.clone(), solid.clone())
            } else {
                (
                    format!("{}#{i}", f.key),
                    solid
                        .transformed(&to_transform(&m), &tolerance, &limits)
                        .map_err(|e| failed_in(&f.key, &e))?,
                )
            };
            match f.kind {
                FormKind::Solid => solids.push((key, copy, height > 0.0, f)),
                FormKind::Void if f.cut_host => {
                    let b = copy.bounding_box();
                    host_cuts.push(HostCut {
                        form: key,
                        min: [b.min()[0], b.min()[1], b.min()[2]],
                        max: [b.max()[0], b.max()[1], b.max()[2]],
                    });
                }
                FormKind::Void => {
                    // An array turns no prism, so a moved one keeps the directions of its frame.
                    let prism = match &prism {
                        Some((region, frame)) => {
                            let at = frame.origin();
                            let moved = PlaneFrame::new(
                                Point3::new(at.x + m[0][3], at.y + m[1][3], at.z + m[2][3]),
                                frame.u(),
                                frame.v(),
                                &tolerance,
                            )
                            .map_err(|e| failed_in(&f.key, &e))?;
                            Some((region.clone(), moved, height.min(0.0), height.max(0.0)))
                        }
                        None => None,
                    };
                    voids.push(Void {
                        key,
                        prism,
                        body: copy,
                        form: f,
                    });
                }
            }
        }
    }
    let solids = joined(solids)?;
    let void_keys: Vec<String> = voids.iter().map(|v| v.key.clone()).collect();
    let mut out_solids = Vec::new();
    for (key, mut solid, forward, form) in solids {
        for (n, v) in voids.iter().enumerate() {
            // The outline kept for a joined body is that of its first form only.
            let beside = form.joined.is_none()
                && match (outlines.get(&key), outlines.get(&v.key)) {
                    (Some((a, p)), Some((b, q))) => a == b && loops_apart(p, q),
                    _ => false,
                };
            if beside
                || v.form.spares.contains(&form.key)
                || !overlap(&solid, &v.body, tolerance.linear)
            {
                continue;
            }
            let through = v.prism.as_ref().map(|(region, frame, start, end)| {
                let tool = PrismTool {
                    profile: region,
                    frame: *frame,
                    start: *start,
                    end: *end,
                    chord: CHORD,
                    opening: u32::try_from(n).unwrap_or(u32::MAX),
                    allow_split: true,
                };
                solid.subtract_prism(&tool, &tolerance, &limits)
            });
            solid = if let Some(Ok(cut)) = through {
                cut
            } else {
                // What does not go through from face to face: a niche, a slanted or a round one.
                let tool = as_opening(&v.body, n).map_err(|e| form_failed(&v.key, e.code()))?;
                combined(&solid, &tool, BooleanOp::Difference)
                    .map_err(|e| form_failed(&v.key, e.code()))?
                    .ok_or_else(|| form_failed(&key, "no_material"))?
            };
        }
        if solid.volume() <= tolerance.linear.powi(3) {
            return Err(form_failed(&key, "no_material"));
        }
        let roles = (0..solid.faces().len())
            .map(|i| {
                let tag = solid.face_tag(i).unwrap_or_default();
                format!(
                    "family.form[{key}].{}",
                    suffix_of(tag, forward, &void_keys, i)
                )
            })
            .collect();
        let shown = run.shown(&form.visibility, &key)?;
        out_solids.push(FormSolid {
            form: key,
            solid,
            roles,
            // A slot named like a text parameter takes its value, so that a type or an instance
            // names the material.
            material: match values.get(&form.material) {
                Some(Evaluated::Text(t)) if !t.trim().is_empty() => t.clone(),
                _ => form.material.clone(),
            },
            subcategory: form.subcategory.clone(),
            shown,
        });
    }
    // Nested uses: a non-shared child is part of this family's body, a shared child is kept
    // apart as an element of its own.
    let mut shared_out = Vec::new();
    let mut uses: Vec<&NestedUse> = def.nested.iter().collect();
    uses.sort_by(|a, b| a.key.cmp(&b.key));
    for n in uses {
        let layout = match def.arrays.iter().find(|a| a.target == n.key) {
            Some(a) => Some(run.layout(a, &n.key)?),
            None => None,
        };
        let count = layout.as_ref().map_or(1, |l| l.count);
        ctx.placed += count;
        if ctx.placed > def_limits::PLACED_CHILDREN {
            return Err(Error::new(codes::FAMILY_LIMIT).with_arg("limit", "placed_children"));
        }
        let child = (inputs.children)(n.family, n.version)
            .ok_or_else(|| form_failed(&n.key, "child_missing"))?;
        if ctx.stack.contains(&n.family) {
            return Err(Error::new(codes::FAMILY_INVALID)
                .with_arg("part", "nested")
                .with_arg("reason", "cycle"));
        }
        if ctx.stack.len() >= def_limits::NESTING_DEPTH {
            return Err(Error::new(codes::FAMILY_LIMIT).with_arg("limit", "nesting_depth"));
        }
        let type_name = match (&n.type_name, &n.type_param) {
            (Some(t), _) => Some(t.clone()),
            (None, Some(k)) => match values.get(k) {
                Some(Evaluated::Text(t)) if !t.is_empty() => Some(t.clone()),
                _ => return Err(form_failed(&n.key, "type")),
            },
            (None, None) => None,
        };
        let mut set = BTreeMap::new();
        for (key, stored) in &n.params {
            let p = child
                .parameter(key)
                .ok_or_else(|| form_failed(&n.key, "parameter"))?;
            let v = run
                .eval(stored, p.data)
                .map_err(|e| e.with_arg("form", n.key.as_str()))?;
            set.insert(key.clone(), Stored::Literal(v));
        }
        let (overlaid, instance, name) = child.overlaid(type_name.as_deref(), &set)?;
        ctx.spent = run.spent;
        ctx.stack.push(n.family);
        let evaluated = evaluate_in(
            &overlaid,
            &Inputs {
                type_name: name.as_deref(),
                instance: &instance,
                variables: inputs.variables,
                children: inputs.children,
            },
            ctx,
        );
        ctx.stack.pop();
        run.spent = ctx.spent;
        let evaluated = Arc::new(evaluated.map_err(|e| e.with_arg("form", n.key.as_str()))?);
        let at = |i: usize, run: &mut Run<'_>| -> Result<f64> {
            let a = &n.at[i];
            let base = a.plane.as_deref().map_or(0.0, |k| run.plane(k, &planes));
            Ok(base + run.length(a.offset.as_ref(), "nested", &n.key)?)
        };
        let rotation = run.length_of(n.rotation.as_ref(), DataType::Angle, &n.key)?;
        let base = placement(
            rotation,
            [at(0, &mut run)?, at(1, &mut run)?, at(2, &mut run)?],
        );
        for i in 0..count {
            let m = multiply(&layout.as_ref().map_or(IDENTITY, |l| l.matrix(i)), &base);
            let key = if layout.is_some() {
                format!("{}#{i}", n.key)
            } else {
                n.key.clone()
            };
            if n.shared {
                shared_out.push(SharedOut {
                    key,
                    family: n.family,
                    type_name: type_name.clone(),
                    evaluation: Arc::clone(&evaluated),
                    matrix: m,
                });
                continue;
            }
            let transform = to_transform(&m);
            for part in &evaluated.solids {
                out_solids.push(FormSolid {
                    form: format!("{key}/{}", part.form),
                    solid: part
                        .solid
                        .transformed(&transform, &tolerance, &limits)
                        .map_err(|e| failed_in(&n.key, &e))?,
                    roles: part
                        .roles
                        .iter()
                        .map(|r| format!("family.nested[{key}].{r}"))
                        .collect(),
                    material: part.material.clone(),
                    subcategory: part.subcategory.clone(),
                    shown: part.shown.clone(),
                });
            }
        }
    }
    // Symbols.
    let mut symbols = Vec::new();
    let mut ordered: Vec<&super::def::SymbolDef> = def.symbols.iter().collect();
    ordered.sort_by(|a, b| a.key.cmp(&b.key));
    for s in ordered {
        let (points, bulges) =
            run.loop_of(&s.vertices, &planes, &s.key, s.kind == SymbolKind::Line)?;
        let flat = flattened(&points, &bulges, s.kind == SymbolKind::Line);
        symbols.push(SymbolOut {
            key: s.key.clone(),
            view: s.view,
            kind: s.kind,
            subcategory: s.subcategory.clone(),
            points: flat,
            shown: run.shown(&s.visibility, &s.key)?,
        });
    }
    // Measures and reporting parameters.
    let volume: f64 = out_solids.iter().map(|s| s.solid.volume()).sum();
    let mut size = [0.0; 3];
    if !out_solids.is_empty() {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for s in &out_solids {
            let b = s.solid.bounding_box();
            for i in 0..3 {
                lo[i] = lo[i].min(b.min()[i]);
                hi[i] = hi[i].max(b.max()[i]);
            }
        }
        for i in 0..3 {
            size[i] = hi[i] - lo[i];
        }
    }
    let measure = |name: &str| -> Option<SolveValue> {
        let q = |v: f64, d| SolveValue::Number(arc_base::Quantity::new(v, d));
        match name {
            "solid_volume" => Some(q(volume, arc_base::Dimension::VOLUME)),
            "size_x" => Some(q(size[0], arc_base::Dimension::LENGTH)),
            "size_y" => Some(q(size[1], arc_base::Dimension::LENGTH)),
            "size_z" => Some(q(size[2], arc_base::Dimension::LENGTH)),
            _ => None,
        }
    };
    let reporting: Vec<&super::def::ParamDef> = def
        .parameters
        .iter()
        .filter(|p| p.role == Role::Reporting)
        .collect();
    if !reporting.is_empty() {
        let nodes: Vec<Node<'_>> = reporting
            .iter()
            .map(|p| Node {
                key: p.id,
                identifier: &p.key,
                name: &p.name,
                data: p.data,
                value: p.default.as_ref(),
            })
            .collect();
        let outer = |n: &str| {
            measure(n)
                .or_else(|| run.names.get(n).cloned())
                .or_else(|| (inputs.variables)(n))
        };
        let results = expr::evaluate_scope_with(&nodes, &outer, Some(&run.functions))?;
        for (p, v) in reporting.iter().zip(results) {
            values.insert(p.key.clone(), v);
        }
    }
    let mut profiles = Vec::new();
    if def.header.category == super::def::Category::Profile {
        for p in &def.profiles {
            let (flat, ..) = run.flat(def, &p.key, &planes, &p.key)?;
            profiles.push(ProfileOut {
                key: p.key.clone(),
                axis: p.axis,
                open: p.open,
                points: flat,
            });
        }
    }
    ctx.spent = run.spent;
    Ok(Evaluation {
        values,
        planes,
        solids: out_solids,
        symbols,
        volume,
        size,
        shared: shared_out,
        profiles,
        host_cuts,
    })
}

impl Definition {
    /// Evaluates the definition for a type and an instance's values, without document variables.
    ///
    /// # Errors
    /// As [`evaluate`].
    pub fn evaluate(
        &self,
        type_name: Option<&str>,
        instance: &BTreeMap<String, Stored>,
    ) -> Result<Evaluation> {
        evaluate(
            self,
            &Inputs {
                type_name,
                instance,
                variables: &|_| None,
                children: &|_, _| None,
            },
        )
    }

    /// Evaluates for a type with `set` laid over it: values of type-scope parameters replace the
    /// type's (as a test case does), values of instance-scope parameters are the instance's.
    ///
    /// # Errors
    /// As [`evaluate`].
    pub fn evaluate_with(
        &self,
        type_name: Option<&str>,
        set: &BTreeMap<String, Stored>,
    ) -> Result<Evaluation> {
        let (d, instance, name) = self.overlaid(type_name, set)?;
        d.evaluate(name.as_deref(), &instance)
    }

    /// A copy of the definition with `set` laid over the type's values (type-scope parameters),
    /// the instance values (instance-scope parameters) and the name of the added type.
    ///
    /// # Errors
    /// `ab.family.type_unknown` for a type the definition lacks.
    pub fn overlaid(
        &self,
        type_name: Option<&str>,
        set: &BTreeMap<String, Stored>,
    ) -> Result<(Self, BTreeMap<String, Stored>, Option<String>)> {
        if let Some(n) = type_name
            && self.type_named(n).is_none()
        {
            return Err(Error::new(codes::FAMILY_TYPE_UNKNOWN).with_arg("type", n));
        }
        let mut d = self.clone();
        let mut instance = BTreeMap::new();
        let mut over = BTreeMap::new();
        for (k, v) in set {
            match self.parameter(k).map(|p| p.scope) {
                Some(Scope::Instance) => {
                    instance.insert(k.clone(), v.clone());
                }
                _ => {
                    over.insert(k.clone(), v.clone());
                }
            }
        }
        let name = "\u{1}override";
        let mut values = type_name
            .and_then(|n| self.type_named(n))
            .map(|t| t.values.clone())
            .unwrap_or_default();
        values.extend(over);
        d.types.push(super::def::TypeDef {
            id: self.header.id,
            name: name.to_owned(),
            values,
        });
        Ok((d, instance, Some(name.to_owned())))
    }

    /// Runs every test case: the type, the values set, and what the evaluation must give.
    ///
    /// # Errors
    /// `ab.family.test_failed` naming the first failing test and the reason.
    pub fn run_tests(&self) -> Result<()> {
        for t in &self.tests {
            let fail = |reason: &str| {
                Error::new(codes::FAMILY_TEST)
                    .with_arg("test", t.name.as_str())
                    .with_arg("reason", reason)
            };
            let result = self.evaluate_with(t.type_name.as_deref(), &t.set);
            match (&t.fails, result) {
                (Some(key), Err(e)) => {
                    let display = self.parameter(key).map(|p| p.name.as_str());
                    let named = ["form", "parameter", "plane"].into_iter().any(|a| {
                        matches!(e.arguments().get(a),
                            Some(arc_base::error::Value::Text(v)) if v == key || Some(v.as_str()) == display)
                    });
                    if !named {
                        return Err(fail("wrong_failure"));
                    }
                }
                (Some(_), Ok(_)) => return Err(fail("did_not_fail")),
                (None, Err(e)) => return Err(fail(e.code())),
                (None, Ok(ev)) => {
                    if let Some(v) = t.volume
                        && (ev.volume - v).abs() > t.tolerance.unwrap_or(1e-6)
                    {
                        return Err(fail("volume"));
                    }
                    if let Some(n) = t.solids
                        && usize::try_from(n).ok() != Some(ev.solids.len())
                    {
                        return Err(fail("solids"));
                    }
                }
            }
        }
        Ok(())
    }
}
