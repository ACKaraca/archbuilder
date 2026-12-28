//! A skin: the grid, the panels and the bars of a curtain wall type laid over the outer faces of
//! another element.
//!
//! - A *glass roof* is a roof, a vault or a dome whose record names a curtain wall type: its slab
//!   gives way to panels on each slope with bars that hold them.
//! - A *cladding* is a wall whose record names one: the wall stays, and the panels stand in front
//!   of its exterior face at a distance ([`GAP`] unless the record says otherwise), with the bars
//!   in the air space behind them. The panels leave the openings of the wall free, turn its
//!   corners with the cladding of the next wall and follow an arc.
//!
//! Only the reference and the distance are stored. [`Skin::of`] lays the grid on each face anew: a
//! face is a chain of flat [`Chart`]s in one developed plane (`u` level, `w` up the slope), so the
//! lines of the grid run on over the flat pieces of an arc wall or a vault.

use std::collections::BTreeMap;

use arc_base::math::{Point3, Vector3};
use arc_base::{Limits, ObjectId, Result, Tolerance};
use arc_doc::{Object, Snapshot, Value};
use arc_geom::boolean::{BooleanOp, boolean};
use arc_geom::{PlaneFrame, Polyhedron, Region, extrude};

use crate::curtain::{Class, CurtainType, Layout, MullionSpec, PanelKind, Profile, child_id};
use crate::floor::Boundary;
use crate::types::{self, ROOF, ROOF_EXTRUSION, WALL};
use crate::wall::Wall;
use crate::{cleanup, roof, roof_extrusion, spatial};

type P = [f64; 2];
/// Polygons with their holes, the outer loop first.
type Parts = Vec<Vec<Vec<P>>>;
/// The faces of one plane, each with its holes.
type Patch = Vec<Vec<Vec<Point3>>>;

/// The distance of the panels of a cladding from the wall when the record names none, in meters.
pub const GAP: f64 = 0.06;
/// The range of that distance, in meters.
pub const GAP_RANGE: (f64, f64) = (0.0, 1.0);
/// The open joint between two panels of a cladding, in meters.
const JOINT: f64 = 0.008;
/// How far the bars of a glass roof stand over the glass, in meters.
const CAP: f64 = 0.01;
/// The most cells of the grid of one element: a finer grid makes no skin.
pub const MAX_CELLS: usize = 10_000;
/// The role of the pieces of a skin in [`child_id`].
const ROLE: u32 = 0x1_0040;
/// Two points closer than this are one, in meters.
const TOL: f64 = 1.0e-3;
/// The smallest panel, in square meters.
const MIN_AREA: f64 = 1.0e-4;
/// The chord tolerance of the flat faces, in meters; they have no arcs.
const CHORD: f64 = 0.01;
/// The sides of a round bar.
const ROUND: usize = 12;

/// Where the record of an element of the kind `key` holds the curtain wall type of its skin.
#[must_use]
pub fn field(key: &str) -> Option<usize> {
    match key {
        WALL => Some(types::wall::SKIN),
        ROOF => Some(types::roof::SKIN),
        ROOF_EXTRUSION => Some(types::roof_extrusion::SKIN),
        _ => None,
    }
}

/// The curtain wall type that the record `object` names for its skin.
#[must_use]
pub fn type_id(snapshot: &Snapshot, object: &Object) -> Option<ObjectId> {
    let at = field(&spatial::type_of(snapshot, object.id)?)?;
    match object.values.get(at) {
        Some(Some(Value::Reference(id))) => Some(*id),
        _ => None,
    }
}

/// The curtain wall type of the skin of `object`; `None` without one, or for a curtain wall, which
/// is one itself.
#[must_use]
pub fn type_of(snapshot: &Snapshot, object: &Object) -> Option<CurtainType> {
    let found = spatial::get(snapshot, type_id(snapshot, object)?)?;
    let wall = spatial::type_of(snapshot, object.id).as_deref() == Some(WALL);
    if wall && crate::curtain::is_curtain(snapshot, object) {
        return None;
    }
    CurtainType::from_values(&found.values)
}

/// The thickness of a glass roof of the type `ty`: the panel on its bars.
#[must_use]
pub fn thickness(ty: &CurtainType) -> f64 {
    let bar = |m: &MullionSpec| {
        if m.profile == Profile::None {
            0.0
        } else {
            m.depth
        }
    };
    CAP + ty.panel_thickness + bar(&ty.interior).max(bar(&ty.border))
}

/// The distance of the panels from the wall, as its record says.
#[must_use]
pub fn gap(values: &[Option<Value>]) -> f64 {
    types::meters(values, types::wall::SKIN_GAP).unwrap_or(GAP)
}

/// A flat piece of a face.
struct Chart {
    /// The point of the developed plane at `base`.
    origin: Point3,
    /// The level direction, the direction up the slope and the direction out of the element.
    u: Vector3,
    v: Vector3,
    n: Vector3,
    base: P,
    /// How much wider the piece gets per meter in front of it, about its middle: the pieces of an
    /// arc wall stay closed.
    spread: f64,
    region: Region,
}

impl Chart {
    /// Where the point `p` of the developed plane lies in the plane of the piece, `off` in front.
    fn local(&self, p: P, middle: f64, off: f64) -> P {
        [
            middle + (p[0] - middle) * (1.0 + self.spread * off) - self.base[0],
            p[1] - self.base[1],
        ]
    }

    fn world(&self, p: P) -> Point3 {
        self.origin + self.u * (p[0] - self.base[0]) + self.v * (p[1] - self.base[1])
    }

    /// The solid over `loops` between `from` and `to` in front of the face.
    fn solid(&self, loops: &[Vec<P>], middle: f64, (from, to): (f64, f64)) -> Result<Polyhedron> {
        let tolerance = Tolerance::DEFAULT;
        let frame = PlaneFrame::new(self.origin + self.n * from, self.u, self.v, &tolerance)?;
        let mid = f64::midpoint(from, to);
        let local = |l: &Vec<P>| l.iter().map(|p| self.local(*p, middle, mid)).collect();
        // The frame of a wall looks into it, that of a roof out of it.
        let sign = frame.normal().dot(&self.n).signum();
        extrude(
            &Boundary::polygons(loops.iter().map(local).collect()).region()?,
            &frame,
            (to - from) * sign,
            CHORD,
            &tolerance,
            &Limits::DEFAULT,
        )
    }
}

/// A chain of flat pieces with one grid.
type Face = Vec<Chart>;

/// One panel or bar of a skin.
#[derive(Debug, Clone)]
pub struct Piece {
    /// The identifier of the child: a function of the element and the place in its grid.
    pub id: u128,
    /// What it is: glass, an opaque panel or a bar.
    pub class: Class,
    /// The solid.
    pub solid: Polyhedron,
}

/// The skin of an element.
#[derive(Debug, Clone, Default)]
pub struct Skin {
    /// The panels and the bars.
    pub pieces: Vec<Piece>,
    /// The number of panels: a panel that runs over a bend counts once.
    pub panels: usize,
    /// The area of the panels, in square meters.
    pub area: f64,
    /// The length of the bars, in meters.
    pub bars: f64,
}

/// How the parts lie in front of the face, in meters: the panel, the bars and the joint between
/// two panels.
struct Depth {
    panel: (f64, f64),
    bars: f64,
    /// Where the bars end toward the outside.
    top: f64,
    joint: f64,
}

impl Skin {
    /// The skin of the wall, roof, vault or dome `object`; `None` when it has none or its body or
    /// its grid cannot be made.
    #[must_use]
    pub fn of(snapshot: &Snapshot, object: &Object) -> Option<Self> {
        let ty = type_of(snapshot, object)?;
        let (faces, depth) = match spatial::type_of(snapshot, object.id)?.as_str() {
            WALL => {
                let gap = gap(&object.values);
                let to = gap + ty.panel_thickness;
                (
                    vec![wall_face(snapshot, object, to)?],
                    Depth {
                        panel: (gap, to),
                        bars: gap,
                        top: gap,
                        joint: JOINT,
                    },
                )
            }
            key => {
                let faces = if key == ROOF {
                    roof_faces(&roof::Derived::of(snapshot, object).ok()?.solid().ok()?)
                } else {
                    let derived = roof_extrusion::Derived::of(snapshot, object).ok()?;
                    if derived.roof.revolved {
                        dome_faces(&derived)?
                    } else {
                        vec![vault_face(&derived)?]
                    }
                };
                (
                    faces,
                    Depth {
                        panel: (-CAP - ty.panel_thickness, -CAP),
                        bars: f64::INFINITY,
                        top: 0.0,
                        joint: 0.0,
                    },
                )
            }
        };
        lay(object.id, &ty, &faces, &depth)
    }
}

/// The range of the points of `regions` in both directions.
fn bounds<'a>(points: impl Iterator<Item = &'a P>) -> Option<(P, P)> {
    let mut out: Option<(P, P)> = None;
    for p in points {
        let (a, b) = out.get_or_insert((*p, *p));
        for k in 0..2 {
            a[k] = a[k].min(p[k]);
            b[k] = b[k].max(p[k]);
        }
    }
    out
}

fn loops_of(region: &Region) -> Parts {
    cleanup::flatten_parts(region)
        .into_iter()
        .map(|(outer, holes)| std::iter::once(outer).chain(holes).collect())
        .collect()
}

fn edges(l: &[P]) -> impl Iterator<Item = (P, P)> + '_ {
    l.iter().copied().zip(l.iter().copied().cycle().skip(1))
}

/// Whether `p` lies in the loops, by the even-odd rule.
fn within(loops: &[&Vec<P>], p: P) -> bool {
    let mut inside = false;
    for (a, b) in loops.iter().flat_map(|l| edges(l)) {
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1])
        {
            inside = !inside;
        }
    }
    inside
}

/// The stretches of the segment `a` to `b` that lie in the loops, judged a little to its left, so
/// that a line on the seam of two pieces belongs to one of them.
fn inside_runs(loops: &[&Vec<P>], a: P, b: P) -> Vec<(P, P)> {
    let d = [b[0] - a[0], b[1] - a[1]];
    let length = d[0].hypot(d[1]);
    if length < TOL {
        return Vec::new();
    }
    let at = |t: f64| [a[0] + d[0] * t, a[1] + d[1] * t];
    let side = |p: P| (p[0] - a[0]) * d[1] - (p[1] - a[1]) * d[0];
    let mut cuts = vec![0.0, 1.0];
    for (p, q) in loops.iter().flat_map(|l| edges(l)) {
        let (sp, sq) = (side(p), side(q));
        if (sp > 0.0) != (sq > 0.0) {
            let t = sp / (sp - sq);
            let x = [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t];
            let along = ((x[0] - a[0]) * d[0] + (x[1] - a[1]) * d[1]) / (length * length);
            cuts.push(along.clamp(0.0, 1.0));
        }
    }
    cuts.sort_by(f64::total_cmp);
    let step = 1.0e-4 / length;
    let mut out: Vec<(f64, f64)> = Vec::new();
    for w in cuts.windows(2) {
        let m = at(f64::midpoint(w[0], w[1]));
        if (w[1] - w[0]) * length < 1.0e-6
            || !within(loops, [m[0] - d[1] * step, m[1] + d[0] * step])
        {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.1 >= w[0] - 1.0e-9 => last.1 = w[1],
            _ => out.push((w[0], w[1])),
        }
    }
    out.into_iter()
        .filter(|(s, t)| (t - s) * length > TOL)
        .map(|(s, t)| (at(s), at(t)))
        .collect()
}

/// The part of the cell `ring` in `region`.
fn cut(ring: &[P], region: &Region, loops: &[&Vec<P>]) -> Parts {
    let Some((low, high)) = bounds(ring.iter()) else {
        return Vec::new();
    };
    let near: Vec<(P, P)> = loops
        .iter()
        .flat_map(|l| edges(l))
        .filter(|(a, b)| {
            (0..2).all(|k| a[k].min(b[k]) < high[k] - 1.0e-6 && a[k].max(b[k]) > low[k] + 1.0e-6)
        })
        .collect();
    if near.is_empty() {
        let middle = [
            f64::midpoint(low[0], high[0]),
            f64::midpoint(low[1], high[1]),
        ];
        return if within(loops, middle) {
            vec![vec![ring.to_vec()]]
        } else {
            Vec::new()
        };
    }
    Boundary::polygons(vec![ring.to_vec()])
        .region()
        .and_then(|cell| {
            boolean(
                &cell,
                region,
                BooleanOp::Intersection,
                &Tolerance::DEFAULT,
                &Limits::DEFAULT,
            )
        })
        .ok()
        .flatten()
        .map(|r| loops_of(&r))
        .unwrap_or_default()
}

/// An edge between two points of the world, whichever way it runs, to a millimeter.
fn edge_key(a: Point3, b: Point3) -> [i64; 6] {
    #[allow(
        clippy::cast_possible_truncation,
        reason = "coordinates are a few kilometers at most"
    )]
    let round = |p: Point3| [p.x, p.y, p.z].map(|v| (v / TOL).round() as i64);
    let (a, b) = (round(a), round(b));
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    [a[0], a[1], a[2], b[0], b[1], b[2]]
}

/// What the grid leaves on the way: the pieces so far.
struct Laying<'a> {
    owner: ObjectId,
    depth: &'a Depth,
    out: Skin,
}

impl Laying<'_> {
    fn add(&mut self, key: &str, class: Class, solid: Polyhedron) {
        self.out.pieces.push(Piece {
            id: child_id(self.owner, ROLE, key),
            class,
            solid,
        });
    }

    /// The bar from `a` to `b` in the plane of `chart`, moved to the left by `aside`.
    fn bar(
        &mut self,
        (chart, middle): (&Chart, f64),
        key: &str,
        (a, b): (P, P),
        (spec, aside): (&MullionSpec, f64),
    ) {
        let depth = spec.depth.min(self.depth.bars);
        let d = [b[0] - a[0], b[1] - a[1]];
        let length = d[0].hypot(d[1]);
        if spec.profile == Profile::None || depth < TOL || length < TOL {
            return;
        }
        let n = [-d[1] / length, d[0] / length];
        let to = self.depth.panel.0;
        let solid = if spec.profile == Profile::Circular {
            let radius = spec.width.min(depth) / 2.0;
            let at = |p: P| {
                let l = chart.local([p[0] + n[0] * aside, p[1] + n[1] * aside], middle, to);
                chart.origin + chart.u * l[0] + chart.v * l[1] + chart.n * (to - radius)
            };
            round_bar(at(a), at(b), chart.n, radius)
        } else {
            let at = |p: P, s: f64| [p[0] + n[0] * s, p[1] + n[1] * s];
            let (low, high) = (aside - spec.width / 2.0, aside + spec.width / 2.0);
            let ring = vec![at(a, low), at(b, low), at(b, high), at(a, high)];
            chart.solid(&[ring], middle, (to - depth, self.depth.top))
        };
        if let Ok(solid) = solid {
            self.out.bars += length;
            self.add(key, Class::Mullion, solid);
        }
    }
}

fn round_bar(a: Point3, b: Point3, up: Vector3, radius: f64) -> Result<Polyhedron> {
    let tolerance = Tolerance::DEFAULT;
    let along = b - a;
    let frame = PlaneFrame::new(a, up, along.normalize().cross(&up), &tolerance)?;
    let ring = (0..ROUND)
        .map(|k| {
            #[allow(clippy::cast_precision_loss, reason = "a small count")]
            let t = std::f64::consts::TAU * k as f64 / ROUND as f64;
            [radius * t.cos(), radius * t.sin()]
        })
        .collect();
    extrude(
        &Boundary::polygons(vec![ring]).region()?,
        &frame,
        along.norm(),
        CHORD,
        &tolerance,
        &Limits::DEFAULT,
    )
}

/// Lays the grid of `ty` on each of `faces`.
fn lay(owner: ObjectId, ty: &CurtainType, faces: &[Face], depth: &Depth) -> Option<Skin> {
    let mut work = Laying {
        owner,
        depth,
        out: Skin::default(),
    };
    // An edge of two faces is a ridge, a hip or a valley and gets one bar; an edge of two pieces
    // of one face is a bend, not a border.
    let mut shared: BTreeMap<[i64; 6], Vec<usize>> = BTreeMap::new();
    let charts: Vec<Vec<Parts>> = faces
        .iter()
        .map(|f| f.iter().map(|c| loops_of(&c.region)).collect())
        .collect();
    for (f, (face, parts)) in faces.iter().zip(&charts).enumerate() {
        for (chart, parts) in face.iter().zip(parts) {
            for (a, b) in parts.iter().flatten().flat_map(|l| edges(l)) {
                let key = edge_key(chart.world(a), chart.world(b));
                shared.entry(key).or_default().push(f);
            }
        }
    }
    let mut cells = 0;
    for (f, (face, parts)) in faces.iter().zip(&charts).enumerate() {
        let (low, high) = bounds(parts.iter().flatten().flatten().flatten())?;
        let layout = Layout::of(ty, &[], high[0] - low[0], high[1] - low[1]);
        cells += layout.cells.len();
        if cells > MAX_CELLS {
            return None;
        }
        let shift = |p: P| [p[0] + low[0], p[1] + low[1]];
        let mut filled = vec![false; layout.cells.len()];
        for (c, (chart, parts)) in face.iter().zip(parts).enumerate() {
            let loops: Vec<&Vec<P>> = parts.iter().flatten().collect();
            let Some((a, b)) = bounds(loops.iter().copied().flatten()) else {
                continue;
            };
            let on = (chart, f64::midpoint(a[0], b[0]));
            if matches!(ty.panel, PanelKind::Glazed | PanelKind::Solid) {
                for (k, cell) in layout.cells.iter().enumerate() {
                    let ring: Vec<P> = layout
                        .joint_ring(cell, depth.joint / 2.0)
                        .into_iter()
                        .map(shift)
                        .collect();
                    let key = format!("{f}:{c}:{}", cell.key);
                    filled[k] |= panel(
                        &mut work,
                        on,
                        &key,
                        (ty.panel, cut(&ring, &chart.region, &loops)),
                    );
                }
            }
            for (k, (a, b)) in layout.inner_lines().into_iter().enumerate() {
                for (r, run) in inside_runs(&loops, shift(a), shift(b))
                    .into_iter()
                    .enumerate()
                {
                    work.bar(on, &format!("{f}:{c}:l{k}#{r}"), run, (&ty.interior, 0.0));
                }
            }
            for (k, (a, b)) in loops.iter().flat_map(|l| edges(l)).enumerate() {
                let of = shared.get(&edge_key(chart.world(a), chart.world(b)));
                let of = of.map_or(&[][..], Vec::as_slice);
                // The first face draws a shared edge, on it; a bend is no border.
                let alone = of.len() < 2;
                if alone || of.first() == Some(&f) && of.iter().any(|g| *g != f) {
                    let aside = if alone { ty.border.width / 2.0 } else { 0.0 };
                    work.bar(on, &format!("{f}:{c}:b{k}"), (a, b), (&ty.border, aside));
                }
            }
        }
        work.out.panels += filled.iter().filter(|x| **x).count();
    }
    Some(work.out)
}

/// Adds the parts of the panel of one cell; whether there are any.
fn panel(
    work: &mut Laying<'_>,
    (chart, middle): (&Chart, f64),
    key: &str,
    (kind, parts): (PanelKind, Parts),
) -> bool {
    let mut any = false;
    for (k, loops) in parts.iter().enumerate() {
        let area = Boundary::polygons(loops.clone()).area();
        if area < MIN_AREA {
            continue;
        }
        if let Ok(solid) = chart.solid(loops, middle, work.depth.panel) {
            let class = if kind == PanelKind::Solid {
                Class::Solid
            } else {
                Class::Glass
            };
            work.add(&format!("{key}#{k}"), class, solid);
            work.out.area += area;
            any = true;
        }
    }
    any
}

/// The faces of `solid` that `takes` accepts by their outward normal, those of one plane together:
/// the normal and the loops of each.
fn planes(solid: &Polyhedron, takes: impl Fn(&Vector3) -> bool) -> Vec<(Vector3, Patch)> {
    let mut out: Vec<(Vector3, f64, Patch)> = Vec::new();
    for (k, face) in solid.faces().iter().enumerate() {
        let Some(n) = solid.face_normal(k).filter(&takes) else {
            continue;
        };
        let loops: Vec<Vec<Point3>> = face
            .loops()
            .map(|l| {
                l.iter()
                    .filter_map(|v| solid.vertices().get(usize::try_from(*v).ok()?).copied())
                    .collect()
            })
            .collect();
        let Some(d) = loops
            .first()
            .and_then(|l| l.first())
            .map(|p| n.dot(&p.coords))
        else {
            continue;
        };
        match out
            .iter_mut()
            .find(|(m, e, _)| m.dot(&n) > 1.0 - 1.0e-8 && (d - e).abs() < TOL)
        {
            Some((.., all)) => all.push(loops),
            None => out.push((n, d, vec![loops])),
        }
    }
    out.into_iter().map(|(n, _, all)| (n, all)).collect()
}

/// The faces `all` of one plane as one region of the developed plane that `place` maps to.
fn joined(all: &[Vec<Vec<Point3>>], place: impl Fn(&Point3) -> P) -> Option<Region> {
    let mut out: Option<Region> = None;
    for loops in all {
        let loops = loops.iter().map(|l| l.iter().map(&place).collect());
        let Ok(next) = Boundary::polygons(loops.collect()).region() else {
            continue;
        };
        out = match out {
            None => Some(next),
            Some(sum) => boolean(
                &sum,
                &next,
                BooleanOp::Union,
                &Tolerance::DEFAULT,
                &Limits::DEFAULT,
            )
            .ok()
            .flatten()
            .or(Some(sum)),
        };
    }
    out
}

/// The slopes of the roof body `solid`, each a face of its own.
fn roof_faces(solid: &Polyhedron) -> Vec<Face> {
    planes(solid, |n| n.z > 0.01)
        .into_iter()
        .filter_map(|(n, all)| {
            let level = n.x.hypot(n.y);
            let u = if level < 1.0e-6 {
                Vector3::x()
            } else {
                Vector3::new(-n.y / level, n.x / level, 0.0)
            };
            let v = n.cross(&u);
            let origin = *all.first()?.first()?.first()?;
            let region = joined(&all, |p| {
                let d = p - origin;
                [d.dot(&u), d.dot(&v)]
            })?;
            Some(vec![Chart {
                origin,
                u,
                v,
                n,
                base: [0.0, 0.0],
                spread: 0.0,
                region,
            }])
        })
        .collect()
}

/// The top of a vault: its profile developed.
fn vault_face(d: &roof_extrusion::Derived) -> Option<Face> {
    let (ax, across) = d.roof.axes();
    let (first, last) = (d.roof.profile.first()?, d.roof.profile.last()?);
    // Along the vault, so that the outward side of the profile stays up.
    let (s, from) = if last[0] >= first[0] {
        (-1.0, d.roof.end)
    } else {
        (1.0, d.roof.start)
    };
    let u = Vector3::new(across[0] * s, across[1] * s, 0.0);
    let mut up = 0.0;
    let mut out = Vec::new();
    for w in d.roof.profile.windows(2) {
        let (du, dz) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
        let l = du.hypot(dz);
        if l < TOL {
            continue;
        }
        let v = Vector3::new(ax[0] * du / l, ax[1] * du / l, dz / l);
        let ring = vec![[0.0, up], [d.span(), up], [d.span(), up + l], [0.0, up + l]];
        out.push(Chart {
            origin: d.world(w[0][0], w[0][1], from),
            u,
            v,
            n: u.cross(&v),
            base: [0.0, up],
            spread: 0.0,
            region: Boundary::polygons(vec![ring]).region().ok()?,
        });
        up += l;
    }
    Some(out)
}

/// The sectors of a dome, each a face of its own with its bands from the foot up.
fn dome_faces(d: &roof_extrusion::Derived) -> Option<Vec<Face>> {
    let mut profile = d.roof.profile.clone();
    if profile.first()?[1] > profile.last()?[1] {
        profile.reverse();
    }
    let n = d.sectors();
    #[allow(clippy::cast_precision_loss, reason = "a small count")]
    let half = std::f64::consts::PI / n as f64;
    let (sin, cos) = half.sin_cos();
    let wide = profile.iter().map(|p| p[0] * sin).fold(0.0, f64::max);
    let mut faces = Vec::with_capacity(n);
    for k in 0..n {
        #[allow(clippy::cast_precision_loss, reason = "a small count")]
        let t = d.roof.direction + half * (2 * k + 1) as f64;
        let (s, c) = t.sin_cos();
        let u = Vector3::new(-s, c, 0.0);
        let mut up = 0.0;
        let mut face = Vec::new();
        for w in profile.windows(2) {
            let (dr, dz) = ((w[1][0] - w[0][0]) * cos, w[1][1] - w[0][1]);
            let l = dr.hypot(dz);
            if l < TOL {
                continue;
            }
            let v = Vector3::new(c * dr / l, s * dr / l, dz / l);
            let (a, b) = (w[0][0] * sin, w[1][0] * sin);
            let mut ring = vec![
                [wide - a, up],
                [wide + a, up],
                [wide + b, up + l],
                [wide - b, up + l],
            ];
            // A corner on the axis is one point.
            if b < TOL {
                ring.pop();
            }
            if a < TOL {
                ring.remove(0);
            }
            let foot = [0, 1].map(|k| d.roof.origin[k] + [c, s][k] * w[0][0] * cos);
            face.push(Chart {
                origin: Point3::new(foot[0], foot[1], d.level + w[0][1]),
                u,
                v,
                n: u.cross(&v),
                base: [wide, up],
                spread: 0.0,
                region: Boundary::polygons(vec![ring]).region().ok()?,
            });
            up += l;
        }
        faces.push(face);
    }
    Some(faces)
}

/// How far the point `p` is along the baseline of `wall`, along the arc for an arc wall.
fn along(wall: &Wall, p: P) -> f64 {
    match wall.arc() {
        Some(a) => {
            use std::f64::consts::{PI, TAU};
            let t = (p[1] - a.center[1]).atan2(p[0] - a.center[0]);
            // From the middle of the arc, so that a point just before the start stays there.
            let middle = a.first + a.sweep / 2.0;
            let turn = (t - middle + PI).rem_euclid(TAU) - PI;
            (turn * a.sweep.signum() + a.sweep.abs() / 2.0) * a.radius
        }
        None => {
            let d = wall.tangent_at(0.0);
            (p[0] - wall.start[0]) * d[0] + (p[1] - wall.start[1]) * d[1]
        }
    }
}

/// How far the skin of `wall` runs past the exterior face at its start and its end, per meter in
/// front of it, where the next clad wall turns a corner: negative at an inner corner.
fn corners(snapshot: &Snapshot, object: &Object, wall: &Wall) -> [f64; 2] {
    let mut out = [0.0; 2];
    let Some(storey) = object.header.owner else {
        return out;
    };
    let ends = |w: &Wall| [w.tangent_at(0.0), w.tangent_at(w.length())];
    let mine = ends(wall);
    let near = |a: P, b: P| (a[0] - b[0]).hypot(a[1] - b[1]) < TOL;
    for other in spatial::walls(snapshot, storey) {
        if other.id == object.id || type_of(snapshot, &other).is_none() {
            continue;
        }
        let Some(next) = Wall::of(snapshot, &other) else {
            continue;
        };
        let theirs = ends(&next);
        // The exterior is on the left: a turn to the right opens the corner there.
        let turn = |a: P, b: P| {
            let half = (b[0] * a[1] - b[1] * a[0]).atan2(a[0] * b[0] + a[1] * b[1]) / 2.0;
            if half.abs() < 1.4 { half.tan() } else { 0.0 }
        };
        if near(next.end, wall.start) {
            out[0] = turn(theirs[1], mine[0]);
        }
        if near(next.start, wall.end) {
            out[1] = turn(mine[1], theirs[0]);
        }
    }
    out
}

/// The exterior face of the wall `object` without its openings, run on at the corners for panels
/// `off` in front of it.
fn wall_face(snapshot: &Snapshot, object: &Object, off: f64) -> Option<Face> {
    let wall = Wall::of(snapshot, object)?;
    let pieces = cleanup::wall_pieces(snapshot, object)?.ok()?;
    // The outermost layer of each segment of the wall.
    let mut outer: BTreeMap<usize, usize> = BTreeMap::new();
    for p in &pieces {
        let first = outer.entry(p.segment).or_insert(p.layer);
        *first = (*first).min(p.layer);
    }
    let high = wall.extent().1;
    let spread = wall.radius_at(high).map_or(0.0, |r| {
        -wall.arc().map_or(0.0, |a| a.sweep.signum()) / r.max(crate::wall::MIN_RADIUS)
    });
    let mut found: Vec<(Vector3, Patch)> = Vec::new();
    for p in pieces
        .iter()
        .filter(|p| outer.get(&p.segment) == Some(&p.layer))
    {
        let middle = p.solid.centroid();
        let t = wall.tangent_at(along(&wall, [middle.x, middle.y]));
        for (n, all) in planes(&p.solid, |n| {
            wall.is_arc() && n.z.abs() < 0.7 || n.y * t[0] - n.x * t[1] > 0.7
        }) {
            // Of an arc wall only the pieces that look out, not the reveals.
            let c = all.first()?.first()?.first()?;
            let t = wall.tangent_at(along(&wall, [c.x, c.y]));
            if n.y * t[0] - n.x * t[1] < 0.7 {
                continue;
            }
            match found.iter_mut().find(|(m, l)| {
                m.dot(&n) > 1.0 - 1.0e-8
                    && l.first()
                        .and_then(|f| f.first()?.first())
                        .is_some_and(|o| (o - c).dot(&n).abs() < TOL)
            }) {
                Some((_, l)) => l.extend(all),
                None => found.push((n, all)),
            }
        }
    }
    let mut out = Vec::new();
    for (n, all) in found {
        let level = n.x.hypot(n.y);
        let u = Vector3::new(n.y / level, -n.x / level, 0.0);
        let v = u.cross(&n) * -1.0;
        let v = if v.z < 0.0 { -v } else { v };
        let origin = *all.first()?.first()?.first()?;
        // One plane is flat: along it lengths are those of the face, set at its middle.
        let ends = bounds_along(&all, &origin, &u);
        let centre = origin + u * f64::midpoint(ends.0, ends.1);
        let start = if wall.is_arc() {
            along(&wall, [centre.x, centre.y]) * wall.radius_at(high)? / wall.arc()?.radius
                - f64::midpoint(ends.0, ends.1)
        } else {
            along(&wall, [origin.x, origin.y])
        };
        let base = [start, origin.z];
        let region = joined(&all, |p| {
            let d = p - origin;
            [d.dot(&u) + base[0], d.dot(&v) + base[1]]
        })?;
        out.push(Chart {
            origin,
            u,
            v,
            n,
            base,
            spread,
            region,
        });
    }
    out.sort_by(|a, b| a.base[0].total_cmp(&b.base[0]));
    run_on(&mut out, corners(snapshot, object, &wall).map(|c| c * off));
    (!out.is_empty()).then_some(out)
}

fn bounds_along(all: &[Vec<Vec<Point3>>], origin: &Point3, u: &Vector3) -> (f64, f64) {
    all.iter()
        .flatten()
        .flatten()
        .map(|p| (p - origin).dot(u))
        .fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)))
}

/// Moves the start and the end edges of the face out by `by`.
fn run_on(face: &mut Face, by: [f64; 2]) {
    if by.iter().all(|b| b.abs() < TOL) {
        return;
    }
    let parts: Vec<_> = face.iter().map(|c| loops_of(&c.region)).collect();
    let Some((low, high)) = bounds(parts.iter().flatten().flatten().flatten()) else {
        return;
    };
    for (chart, parts) in face.iter_mut().zip(parts) {
        let moved = |p: &P| {
            if p[0] < low[0] + TOL {
                [p[0] - by[0], p[1]]
            } else if p[0] > high[0] - TOL {
                [p[0] + by[1], p[1]]
            } else {
                *p
            }
        };
        let made: Vec<_> = parts
            .iter()
            .filter_map(|loops| {
                let loops = loops.iter().map(|l| l.iter().map(moved).collect());
                Boundary::polygons(loops.collect()).region().ok()
            })
            .flat_map(|r| r.parts().to_vec())
            .collect();
        if let Ok(region) = Region::new(made) {
            chart.region = region;
        }
    }
}
