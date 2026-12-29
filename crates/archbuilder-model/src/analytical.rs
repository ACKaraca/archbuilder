//! Load cases, combinations and loads, and the analytical model derived from columns, beams,
//! braces, trusses, beam systems, floors and walls: nodes where members meet, members split there,
//! supports under columns and on walls, panels, and the frame a solve takes.

use arc_base::ObjectId;
use arc_base::math::{Point3, Vector3};
use arc_doc::{FieldDecl, Object, OnDelete, Snapshot, TypeKey, Value, ValueType};

use crate::frame::{Frame, Member};
use crate::profile::Section;
use crate::spatial;
use crate::structural::{self, Beam};
use crate::types::{
    BEAM, BEAM_SYSTEM, COLUMN, FLOOR, LOAD, LOAD_CASE, TRUSS, WALL, coded_field, load as l,
    load_case as c, name_field, reference_to,
};

/// Nodes closer than this are one, in meters.
pub const TOLERANCE: f64 = 0.05;
/// The acceleration of gravity, m/s².
const GRAVITY: f64 = 9.81;
/// The range of a load component: N, N/m or N/m².
pub const LOAD_RANGE: (f64, f64) = (-1.0e9, 1.0e9);
/// The range of a combination factor.
pub const FACTOR_RANGE: (f64, f64) = (-10.0, 10.0);

coded! {
    /// What a load case stands for; combinations factor by it.
    CaseCategory {
        /// Permanent loads.
        #[default]
        Dead = 0, "dead";
        /// Imposed loads.
        Live = 1, "live";
        /// Snow.
        Snow = 2, "snow";
        /// Wind.
        Wind = 3, "wind";
        /// Earthquake, as equivalent static loads.
        Seismic = 4, "seismic";
    }
}

coded! {
    /// How a load is spread.
    LoadKind {
        /// A force at a point of a column or beam.
        Point = 0, "point";
        /// A force per length along a column or beam.
        #[default]
        Line = 1, "line";
        /// A force per area on a floor.
        Area = 2, "area";
    }
}

/// The authored data of a load.
#[derive(Debug, Clone, PartialEq)]
pub struct Load {
    /// The load case.
    pub case: ObjectId,
    /// The column, beam or floor that carries it.
    pub host: ObjectId,
    /// How it is spread.
    pub kind: LoadKind,
    /// The components in global axes: N, N/m or N/m²; gravity is negative z.
    pub force: [f64; 3],
    /// Where a point load sits, as a fraction of the axis from its start.
    pub position: f64,
}

fn number(values: &[Option<Value>], at: usize, or: f64) -> f64 {
    match values.get(at) {
        Some(Some(Value::F64(v))) => *v,
        _ => or,
    }
}

impl Load {
    /// The load of a record's field values.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        let reference = |at| match values.get(at) {
            Some(Some(Value::Reference(id))) => Some(*id),
            _ => None,
        };
        Some(Self {
            case: reference(l::CASE)?,
            host: reference(l::HOST)?,
            kind: LoadKind::of_field(values, l::KIND),
            force: [
                number(values, l::FX, 0.0),
                number(values, l::FY, 0.0),
                number(values, l::FZ, 0.0),
            ],
            position: number(values, l::POSITION, 0.5),
        })
    }

    /// The field values of a record of this load named `name`.
    #[must_use]
    pub fn values(&self, name: &str) -> Vec<Option<Value>> {
        let [fx, fy, fz] = self.force;
        vec![
            Some(Value::String(name.to_owned())),
            Some(Value::Reference(self.case)),
            Some(Value::Reference(self.host)),
            Some(Value::Enum(self.kind.code())),
            Some(Value::F64(fx)),
            Some(Value::F64(fy)),
            Some(Value::F64(fz)),
            Some(Value::F64(self.position)),
        ]
    }

    /// Whether every number is in its range.
    #[must_use]
    pub fn sizes_ok(&self) -> bool {
        self.force
            .iter()
            .all(|v| v.is_finite() && *v >= LOAD_RANGE.0 && *v <= LOAD_RANGE.1)
            && (0.0..=1.0).contains(&self.position)
    }
}

/// One member of the analytical model: a stretch of an element between two nodes.
#[derive(Debug, Clone)]
pub struct Element {
    /// The column, beam, truss or beam system.
    pub source: ObjectId,
    /// The start node.
    pub a: usize,
    /// The end node.
    pub b: usize,
    /// The section.
    pub section: Section,
    /// The direction of the section's width.
    pub across: Vector3,
}

/// A supported node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Support {
    /// The node.
    pub node: usize,
    /// Under a column (fixed); else on a wall (pinned).
    pub fixed: bool,
}

/// The analytical model.
#[derive(Debug, Clone, Default)]
pub struct Model {
    /// The nodes.
    pub nodes: Vec<Point3>,
    /// The members.
    pub members: Vec<Element>,
    /// The supports.
    pub supports: Vec<Support>,
    /// Member ends that meet nothing and rest on nothing: the node and the element.
    pub floating: Vec<(usize, ObjectId)>,
    /// Floors and walls: the element and the corners of its middle surface.
    pub panels: Vec<(ObjectId, Vec<Point3>)>,
}

/// An element's axis before nodes are shared.
struct Axis {
    source: ObjectId,
    from: Point3,
    to: Point3,
    section: Section,
    across: Vector3,
    column: bool,
}

fn across_of(from: Point3, to: Point3) -> Vector3 {
    let w = to - from;
    let side = w.cross(&Vector3::z());
    if side.norm() < 1.0e-9 {
        Vector3::x()
    } else {
        side.normalize()
    }
}

/// The axes of the frame elements. Beams run between their authored ends, not to column faces.
fn axes(snapshot: &Snapshot) -> Vec<Axis> {
    let mut out = Vec::new();
    for object in spatial::objects(snapshot, COLUMN) {
        if let Some(body) = structural::body(snapshot, &object) {
            let (from, to, u) = body.frame;
            out.push(Axis {
                source: object.id,
                from,
                to,
                section: body.section,
                across: u,
                column: true,
            });
        }
    }
    for object in spatial::objects(snapshot, BEAM) {
        let parts = Beam::from_values(&object.values)
            .filter(|b| b.usage != structural::BeamUsage::Shoring)
            .and_then(|b| {
                Some((
                    structural::section(snapshot, b.section)?,
                    structural::level_of(snapshot, &object)?,
                    b,
                ))
            });
        if let Some((section, level, b)) = parts {
            // A bent beam is a chain of straight ones.
            out.extend(b.axis(level).windows(2).map(|p| Axis {
                source: object.id,
                from: p[0],
                to: p[1],
                section: section.clone(),
                across: across_of(p[0], p[1]),
                column: false,
            }));
        }
    }
    for key in [BEAM_SYSTEM, TRUSS] {
        for object in spatial::objects(snapshot, key) {
            for piece in crate::framing::pieces(snapshot, &object) {
                if let Some(section) = structural::section(snapshot, piece.section) {
                    out.push(Axis {
                        source: object.id,
                        from: piece.from,
                        to: piece.to,
                        section,
                        across: across_of(piece.from, piece.to),
                        column: false,
                    });
                }
            }
        }
    }
    // What a phase demolishes carries nothing.
    out.retain(|x| !crate::phase::is_demolished(snapshot, x.source));
    out
}

/// Where `p` lies along `a`..`b`, when it is on the segment between the ends.
fn inside(p: Point3, a: Point3, b: Point3) -> Option<f64> {
    let d = b - a;
    let length = d.norm();
    let t = (p - a).dot(&d) / (length * length);
    let margin = TOLERANCE / length;
    (t > margin && t < 1.0 - margin && (p - (a + d * t)).norm() < TOLERANCE).then_some(t)
}

/// Whether `p` rests on one of `walls`: over its body in plan and within its height.
fn on_wall(walls: &[(ObjectId, crate::wall::Wall, f64)], p: Point3) -> bool {
    walls.iter().any(|(_, w, base)| {
        let d = [w.end[0] - w.start[0], w.end[1] - w.start[1]];
        let length = d[0].hypot(d[1]);
        let q = [p.x - w.start[0], p.y - w.start[1]];
        let along = (q[0] * d[0] + q[1] * d[1]) / length;
        let across = (q[1] * d[0] - q[0] * d[1]) / length;
        let (first, last) = w.extent();
        along >= -TOLERANCE
            && along <= length + TOLERANCE
            && across >= first - TOLERANCE
            && across <= last + TOLERANCE
            && p.z >= base - TOLERANCE
            && p.z <= base + w.height + 0.3
    })
}

/// The floor and wall panels.
fn add_panels(
    snapshot: &Snapshot,
    walls: Vec<(ObjectId, crate::wall::Wall, f64)>,
    out: &mut Model,
) {
    for object in spatial::objects(snapshot, FLOOR) {
        if !crate::phase::is_demolished(snapshot, object.id)
            && let Some(floor) = crate::floor::Derived::of(snapshot, &object)
            && let Some(outer) = floor.boundary.loops.first()
        {
            let corners = outer
                .iter()
                .map(|p| Point3::new(p[0], p[1], floor.top))
                .collect();
            out.panels.push((object.id, corners));
        }
    }
    for (id, w, base) in walls {
        let corner = |p: [f64; 2], z| Point3::new(p[0], p[1], z);
        out.panels.push((
            id,
            vec![
                corner(w.start, base),
                corner(w.end, base),
                corner(w.end, base + w.height),
                corner(w.start, base + w.height),
            ],
        ));
    }
}

/// The analytical model of `snapshot`, with a node also at each of `at`: a point on an element's
/// axis given as a fraction from its start.
#[must_use]
pub fn model_with(snapshot: &Snapshot, at: &[(ObjectId, f64)]) -> Model {
    let mut out = Model::default();
    let axes = axes(snapshot);
    let node = |nodes: &mut Vec<Point3>, p: Point3| match nodes
        .iter()
        .position(|q| (p - q).norm() < TOLERANCE)
    {
        Some(i) => i,
        None => {
            nodes.push(p);
            nodes.len() - 1
        }
    };
    let ends: Vec<(usize, usize)> = axes
        .iter()
        .map(|x| (node(&mut out.nodes, x.from), node(&mut out.nodes, x.to)))
        .collect();
    for (source, t) in at {
        if let Some(x) = axes.iter().find(|x| x.source == *source) {
            node(&mut out.nodes, x.from + (x.to - x.from) * *t);
        }
    }
    // Columns that rest inside another element, so are not on the ground.
    let mut carried = vec![false; out.nodes.len()];
    for (x, (a, b)) in axes.iter().zip(&ends) {
        let mut cuts: Vec<(f64, usize)> = out
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(i, p)| Some((inside(*p, x.from, x.to)?, i)))
            .collect();
        cuts.sort_by(|p, q| p.0.total_cmp(&q.0));
        for (_, i) in &cuts {
            carried[*i] = true;
        }
        let mut last = *a;
        for next in cuts.into_iter().map(|c| c.1).chain([*b]) {
            if next != last {
                out.members.push(Element {
                    source: x.source,
                    a: last,
                    b: next,
                    section: x.section.clone(),
                    across: x.across,
                });
            }
            last = next;
        }
    }
    let walls: Vec<_> = spatial::objects(snapshot, WALL)
        .iter()
        .filter(|o| !crate::phase::is_demolished(snapshot, o.id))
        .filter_map(|o| {
            let w = crate::wall::Wall::of(snapshot, o).filter(|w| !w.is_arc())?;
            let base = structural::level_of(snapshot, o)? + w.base_offset;
            Some((o.id, w, base))
        })
        .collect();
    let mut degree = vec![0_usize; out.nodes.len()];
    let mut below = vec![false; out.nodes.len()];
    for m in &out.members {
        for (near, far) in [(m.a, m.b), (m.b, m.a)] {
            degree[near] += 1;
            below[near] |= out.nodes[far].z < out.nodes[near].z - TOLERANCE;
        }
    }
    let bases: Vec<usize> = axes
        .iter()
        .zip(&ends)
        .filter(|(x, _)| x.column)
        .map(|(_, (a, _))| *a)
        .collect();
    for (i, p) in out.nodes.iter().enumerate() {
        if bases.contains(&i) && !below[i] && !carried[i] {
            out.supports.push(Support {
                node: i,
                fixed: true,
            });
        } else if degree[i] > 0 && on_wall(&walls, *p) {
            out.supports.push(Support {
                node: i,
                fixed: false,
            });
        }
    }
    for m in &out.members {
        for end in [m.a, m.b] {
            if degree[end] == 1 && !out.supports.iter().any(|s| s.node == end) {
                out.floating.push((end, m.source));
            }
        }
    }
    add_panels(snapshot, walls, &mut out);
    out
}

/// The analytical model of `snapshot`.
#[must_use]
pub fn model(snapshot: &Snapshot) -> Model {
    model_with(snapshot, &[])
}

/// The factor of a case under `combination`; 1 without one.
fn factor(snapshot: &Snapshot, combination: Option<ObjectId>, category: CaseCategory) -> f64 {
    combination
        .and_then(|id| spatial::get(snapshot, id))
        .map_or(1.0, |o| number(&o.values, 1 + category as usize, 0.0))
}

fn case_of(object: &Object) -> (CaseCategory, bool) {
    (
        CaseCategory::of_field(&object.values, c::CATEGORY),
        matches!(
            object.values.get(c::SELF_WEIGHT),
            Some(Some(Value::Bool(true)))
        ),
    )
}

/// The loaded frame of one case (`case`) or of a combination, the model it stands on, and the
/// loads that found nothing to act on.
#[must_use]
pub fn frame(
    snapshot: &Snapshot,
    case: Option<ObjectId>,
    combination: Option<ObjectId>,
) -> (Model, Frame, Vec<ObjectId>) {
    let cases: Vec<(ObjectId, f64, bool)> = spatial::objects(snapshot, LOAD_CASE)
        .iter()
        .filter(|o| case.is_none_or(|c| c == o.id))
        .map(|o| {
            let (category, own_weight) = case_of(o);
            (o.id, factor(snapshot, combination, category), own_weight)
        })
        .collect();
    let loads: Vec<(ObjectId, Load, f64)> = spatial::objects(snapshot, LOAD)
        .iter()
        .filter_map(|o| {
            let load = Load::from_values(&o.values).filter(Load::sizes_ok)?;
            let factor = cases.iter().find(|c| c.0 == load.case)?.1;
            Some((o.id, load, factor))
        })
        .collect();
    let points: Vec<(ObjectId, f64)> = loads
        .iter()
        .filter(|(_, l, _)| l.kind == LoadKind::Point)
        .map(|(_, l, _)| (l.host, l.position))
        .collect();
    let model = model_with(snapshot, &points);
    let gravity: f64 = cases.iter().filter(|c| c.2).map(|c| c.1 * GRAVITY).sum();
    let members = model
        .members
        .iter()
        .map(|m| {
            let p = m.section.properties();
            let e = m.section.class.elastic_modulus();
            // shortcut: G = E / 2.4; use per-material Poisson ratios when torsion matters.
            Member {
                a: m.a,
                b: m.b,
                across: m.across,
                ea: e * p.area,
                ei_depth: e * p.iy,
                ei_width: e * p.iz,
                gj: e / 2.4 * p.torsion,
                load: Vector3::new(0.0, 0.0, -gravity * p.area * m.section.class.density()),
            }
        })
        .collect();
    let mut frame = Frame {
        nodes: model.nodes.clone(),
        members,
        supports: model
            .supports
            .iter()
            .map(|s| (s.node, if s.fixed { 6 } else { 3 }))
            .collect(),
        forces: Vec::new(),
    };
    let mut idle = Vec::new();
    for (id, load, factor) in loads {
        let [fx, fy, fz] = load.force;
        let force = Vector3::new(fx, fy, fz) * factor;
        let on = |m: &Element| m.source == load.host;
        match load.kind {
            LoadKind::Line => {
                for (m, out) in model.members.iter().zip(&mut frame.members) {
                    if on(m) {
                        out.load += force;
                    }
                }
                if !model.members.iter().any(on) {
                    idle.push(id);
                }
            }
            LoadKind::Point => {
                let of_host: Vec<&Element> = model.members.iter().filter(|m| on(m)).collect();
                let ends = of_host.first().zip(of_host.last());
                let node = ends.and_then(|(first, last)| {
                    let (a, b) = (model.nodes[first.a], model.nodes[last.b]);
                    let at = a + (b - a) * load.position;
                    of_host
                        .iter()
                        .flat_map(|m| [m.a, m.b])
                        .find(|n| (model.nodes[*n] - at).norm() < 2.0 * TOLERANCE)
                });
                match node {
                    Some(node) => frame.forces.push((node, force)),
                    None => idle.push(id),
                }
            }
            LoadKind::Area => {
                if !spread(snapshot, &model, &mut frame, load.host, force) {
                    idle.push(id);
                }
            }
        }
    }
    (model, frame, idle)
}

/// Whether `p` is on or near the boundary `l`: an edge beam carries its floor.
fn near_edge(l: &[[f64; 2]], p: [f64; 2]) -> bool {
    l.iter().zip(l.iter().cycle().skip(1)).any(|(a, b)| {
        let d = [b[0] - a[0], b[1] - a[1]];
        let q = [p[0] - a[0], p[1] - a[1]];
        let t = ((q[0] * d[0] + q[1] * d[1]) / (d[0] * d[0] + d[1] * d[1])).clamp(0.0, 1.0);
        (q[0] - d[0] * t).hypot(q[1] - d[1] * t) < 0.3
    })
}

/// Puts the area load `q` of the floor `host` on the level members under it, in proportion to their
/// lengths, keeping the total.
// shortcut: shared by length; use tributary areas when per-beam design values are needed.
fn spread(
    snapshot: &Snapshot,
    model: &Model,
    frame: &mut Frame,
    host: ObjectId,
    q: Vector3,
) -> bool {
    let Some(floor) =
        spatial::get(snapshot, host).and_then(|o| crate::floor::Derived::of(snapshot, &o))
    else {
        return false;
    };
    let shoelace = |l: &[[f64; 2]]| {
        l.iter()
            .zip(l.iter().cycle().skip(1))
            .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
            .sum::<f64>()
            .abs()
            / 2.0
    };
    let mut loops = floor.boundary.loops.iter().map(|l| shoelace(l));
    let area = loops.next().unwrap_or(0.0) - loops.sum::<f64>();
    let Some(outer) = floor.boundary.loops.first() else {
        return false;
    };
    let under = |p: Point3| {
        (floor.top - p.z).abs() < 0.6
            && (crate::floor::inside(outer, [p.x, p.y]) || near_edge(outer, [p.x, p.y]))
    };
    let carriers: Vec<(usize, f64)> = model
        .members
        .iter()
        .enumerate()
        .filter_map(|(i, m)| {
            let (a, b) = (model.nodes[m.a], model.nodes[m.b]);
            let middle = a + (b - a) / 2.0;
            ((a.z - b.z).abs() < TOLERANCE && under(middle)).then(|| (i, (b - a).norm()))
        })
        .collect();
    let total: f64 = carriers.iter().map(|c| c.1).sum();
    if total <= 0.0 {
        return false;
    }
    for (i, _) in carriers {
        if let Some(m) = frame.members.get_mut(i) {
            m.load += q * (area / total);
        }
    }
    true
}

/// The fields of `archbuilder.load_case`, in the order of [`types::load_case`].
pub(crate) fn case_fields() -> Vec<FieldDecl> {
    vec![
        name_field("identity"),
        coded_field(
            "category",
            CaseCategory::ALL.map(|v| (v.name(), v.code())),
            0,
        ),
        FieldDecl::new("self_weight", ValueType::Bool).with_default(Value::Bool(false)),
    ]
}

/// The fields of `archbuilder.load_combination`: a name and one factor per case category.
pub(crate) fn combination_fields() -> Vec<FieldDecl> {
    let mut out = vec![name_field("identity")];
    out.extend(
        CaseCategory::ALL
            .map(|v| FieldDecl::new(v.name(), ValueType::F64).with_default(Value::F64(0.0))),
    );
    out
}

/// The fields of `archbuilder.load`, in the order of [`types::load`].
pub(crate) fn load_fields() -> Vec<FieldDecl> {
    let owned = |name: &str, targets: &[&str]| {
        let mut to = reference_to(LOAD_CASE);
        to.targets = targets
            .iter()
            .filter_map(|k| TypeKey::new(*k).ok())
            .collect();
        to.rule.on_delete = OnDelete::Cascade;
        FieldDecl::new(name, ValueType::Reference(to))
    };
    let component = |name: &str| FieldDecl::new(name, ValueType::F64).with_default(Value::F64(0.0));
    vec![
        name_field("identity"),
        owned("case", &[LOAD_CASE]),
        owned("host", &[COLUMN, BEAM, FLOOR]),
        coded_field("kind", LoadKind::ALL.map(|v| (v.name(), v.code())), 1),
        component("fx"),
        component("fy"),
        component("fz"),
        FieldDecl::new("position", ValueType::F64).with_default(Value::F64(0.5)),
    ]
}

const _: () = assert!(l::POSITION == 7 && c::SELF_WEIGHT == 2);
