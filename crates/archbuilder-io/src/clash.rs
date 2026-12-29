//! Interference check: which elements overlap each other, or come closer than a clearance.
//!
//! The bodies are the meshes the exports write (and the stored meshes of imported and linked
//! geometry). Two bodies overlap when a point just inside an edge of one, cut where it crosses the
//! other's faces, lies deeper than the tolerance inside both; bodies that only touch do not.

use std::collections::BTreeMap;

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::Snapshot;
use arc_mesh::TriMesh;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;

/// The identifier of the command that lists the clashes.
pub const INTERFERENCE: &str = "archbuilder.model.interference";
/// The most clashes one check returns.
const MAX_CLASHES: usize = 2000;

type Point = [f64; 3];

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: Point, b: Point, s: f64) -> Point {
    [a[0] + b[0] * s, a[1] + b[1] * s, a[2] + b[2] * s]
}
fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// One closed body: its triangles and the box around them.
struct Solid {
    triangles: Vec<[Point; 3]>,
    lo: Point,
    hi: Point,
}

impl Solid {
    fn of(mesh: &TriMesh) -> Self {
        let at = |i: u32| {
            usize::try_from(i)
                .ok()
                .and_then(|i| mesh.positions().get(i))
                .map_or([0.0; 3], |p| [p.x, p.y, p.z])
        };
        let triangles: Vec<[Point; 3]> = mesh
            .triangles()
            .iter()
            .map(|t| [at(t[0]), at(t[1]), at(t[2])])
            .collect();
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in triangles.iter().flatten() {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        Self { triangles, lo, hi }
    }
}

fn boxes_near(a: &Solid, b: &Solid, gap: f64) -> bool {
    (0..3).all(|k| a.lo[k] - b.hi[k] <= gap && b.lo[k] - a.hi[k] <= gap)
}

/// The parameter along `from + dir * t` where it crosses the triangle.
fn crosses(from: Point, dir: Point, t: &[Point; 3]) -> Option<f64> {
    let (e1, e2) = (sub(t[1], t[0]), sub(t[2], t[0]));
    let p = cross(dir, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-12 {
        return None;
    }
    let s = sub(from, t[0]);
    let u = dot(s, p) / det;
    let q = cross(s, e1);
    let v = dot(dir, q) / det;
    (u >= -1e-9 && v >= -1e-9 && u + v <= 1.0 + 1e-9).then(|| dot(e2, q) / det)
}

/// The nearest point of the triangle to `p`, as a squared distance.
fn distance_to_triangle(p: Point, t: &[Point; 3]) -> f64 {
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let area = dot(n, n);
    if area > 1e-18 {
        let inside = (0..3).all(|i| {
            let (a, b) = (t[i], t[(i + 1) % 3]);
            dot(cross(sub(b, a), sub(p, a)), n) >= 0.0
        });
        if inside {
            let d = dot(sub(p, t[0]), n);
            return d * d / area;
        }
    }
    (0..3)
        .map(|i| {
            let (a, b) = (t[i], t[(i + 1) % 3]);
            segment_distance(p, p, a, b)
        })
        .fold(f64::INFINITY, f64::min)
}

/// The squared distance between two segments.
fn segment_distance(p1: Point, q1: Point, p2: Point, q2: Point) -> f64 {
    let (d1, d2, r) = (sub(q1, p1), sub(q2, p2), sub(p1, p2));
    let (a, e, f) = (dot(d1, d1), dot(d2, d2), dot(d2, r));
    let c = dot(d1, r);
    let b = dot(d1, d2);
    let denom = a * e - b * b;
    let mut s = if denom > 1e-18 {
        ((b * f - c * e) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut t = if e > 1e-18 { (b * s + f) / e } else { 0.0 };
    if !(0.0..=1.0).contains(&t) || a > 1e-18 && e <= 1e-18 {
        t = t.clamp(0.0, 1.0);
        s = if a > 1e-18 {
            ((b * t - c) / a).clamp(0.0, 1.0)
        } else {
            0.0
        };
    }
    let d = sub(add(p1, d1, s), add(p2, d2, t));
    dot(d, d)
}

/// Whether `p` is inside `solid` and farther than `depth` from its surface.
fn deep_inside(p: Point, solid: &Solid, depth: f64) -> bool {
    if !(0..3).all(|k| p[k] > solid.lo[k] + depth && p[k] < solid.hi[k] - depth) {
        return false;
    }
    // A skew ray, so that it does not run along the faces and edges of buildings.
    let dir = [0.577_213, 0.584_967, 0.569_841];
    let odd = solid
        .triangles
        .iter()
        .filter(|t| crosses(p, dir, t).is_some_and(|d| d > 0.0))
        .count()
        % 2
        == 1;
    odd && solid
        .triangles
        .iter()
        .all(|t| distance_to_triangle(p, t) > depth * depth)
}

/// The edges of a solid, each with the direction from it into the body.
fn edges(solid: &Solid) -> Vec<(Point, Point, Point)> {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "coordinates in micrometers"
    )]
    let key = |p: Point| p.map(|v| (v * 1e6).round() as i64);
    let mut out: BTreeMap<_, (Point, Point, Point)> = BTreeMap::new();
    for t in &solid.triangles {
        let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let length = dot(n, n).sqrt();
        if length < 1e-12 {
            continue;
        }
        for i in 0..3 {
            let (a, b) = (t[i], t[(i + 1) % 3]);
            let (ka, kb) = (key(a), key(b));
            let entry = out
                .entry(if ka < kb { (ka, kb) } else { (kb, ka) })
                .or_insert((a, b, [0.0; 3]));
            entry.2 = add(entry.2, n, -1.0 / length);
        }
    }
    out.into_values()
        .filter_map(|(a, b, inward)| {
            let length = dot(inward, inward).sqrt();
            (length > 1e-6).then(|| (a, b, inward.map(|v| v / length)))
        })
        .collect()
}

/// A point deeper than `tolerance` inside both solids, found from the edges of `a`.
fn probe(a: &Solid, b: &Solid, tolerance: f64) -> Option<Point> {
    for (p, q, inward) in edges(a) {
        let dir = sub(q, p);
        let mut cuts: Vec<f64> = b
            .triangles
            .iter()
            .filter_map(|t| crosses(p, dir, t))
            .filter(|t| *t > 0.0 && *t < 1.0)
            .collect();
        cuts.extend([0.0, 1.0]);
        cuts.sort_by(f64::total_cmp);
        for w in cuts.windows(2) {
            let at = add(add(p, dir, (w[0] + w[1]) / 2.0), inward, 2.0 * tolerance);
            if deep_inside(at, b, tolerance) && deep_inside(at, a, tolerance) {
                return Some(at);
            }
        }
    }
    None
}

/// The smallest distance between the surfaces of two solids, and a point of `a` there.
fn gap(a: &Solid, b: &Solid) -> (f64, Point) {
    let mut best = (f64::INFINITY, [0.0; 3]);
    for (x, y) in [(a, b), (b, a)] {
        for p in x.triangles.iter().flatten() {
            for t in &y.triangles {
                let d = distance_to_triangle(*p, t);
                if d < best.0 {
                    best = (d, *p);
                }
            }
        }
    }
    let other = edges(b);
    for (p, q, _) in edges(a) {
        for (r, s, _) in &other {
            let d = segment_distance(p, q, *r, *s);
            if d < best.0 {
                best = (d, p);
            }
        }
    }
    (best.0.sqrt(), best.1)
}

/// What an element is to the check.
struct Body {
    id: ObjectId,
    owner: Option<ObjectId>,
    kind: String,
    solids: Vec<Solid>,
}

/// Parameters of the check.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckParams {
    /// The element kinds of one side (`wall`, `run`, `link`, ...); every kind when absent. Without
    /// any kind on either side, walls under roofs are left out.
    #[serde(default)]
    pub first: Option<Vec<String>>,
    /// The element kinds of the other side; every kind when absent.
    #[serde(default)]
    pub second: Option<Vec<String>>,
    /// Overlaps shallower than this are not reported, in meters; 5 mm when absent.
    #[serde(default)]
    pub tolerance: Option<f64>,
    /// Also report elements closer than this, in meters.
    #[serde(default)]
    pub clearance: Option<f64>,
}

impl CheckParams {
    pub(crate) fn tolerance(&self) -> f64 {
        self.tolerance.unwrap_or(0.005)
    }

    pub(crate) fn clearance(&self) -> f64 {
        self.clearance.unwrap_or(0.0)
    }

    /// Whether the check looks at an element of kind `a` against one of kind `b`.
    pub(crate) fn covers(&self, a: &str, b: &str) -> bool {
        fn short(kind: &str) -> &str {
            kind.trim_start_matches("archbuilder.")
        }
        let (a, b) = (short(a), short(b));
        // Walls run up into the roof over them in every house: only who asks for the two gets them.
        let under_roof = |a: &str, b: &str| a == "wall" && matches!(b, "roof" | "roof_extrusion");
        if self.first.is_none() && self.second.is_none() && (under_roof(a, b) || under_roof(b, a)) {
            return false;
        }
        let has = |side: &Option<Vec<String>>, kind: &str| {
            side.as_ref()
                .is_none_or(|l| l.iter().any(|k| short(k) == kind))
        };
        has(&self.first, a) && has(&self.second, b) || has(&self.first, b) && has(&self.second, a)
    }
}

/// One clash.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Clash {
    /// One element.
    pub a: IdParam,
    /// The other.
    pub b: IdParam,
    /// The kinds of the two.
    pub kinds: [String; 2],
    /// `overlap` or `clearance`.
    pub kind: &'static str,
    /// A point of the clash, in meters.
    pub point: Point,
    /// The distance between the two for a clearance clash; zero for an overlap.
    pub distance: f64,
}

/// The result of a check.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Checked {
    /// How many clashes are listed.
    pub count: usize,
    /// Whether there were more than are listed.
    pub truncated: bool,
    /// The clashes.
    pub clashes: Vec<Clash>,
}

/// The clashes of `snapshot`.
///
/// # Errors
/// `ab.io.clash_parameter` for a tolerance or clearance out of range or an unknown kind.
#[allow(clippy::too_many_lines, reason = "one pass: gather, pair, report")]
pub fn check(ctx: &Context<'_>, snapshot: &Snapshot, p: &CheckParams) -> Result<Checked> {
    let (tolerance, clearance) = (p.tolerance(), p.clearance());
    if !(1e-4..=1.0).contains(&tolerance) || !(0.0..=10.0).contains(&clearance) {
        return Err(Error::new(codes::CLASH_PARAMETER));
    }
    let known = |k: &String| {
        let k = k.trim_start_matches("archbuilder.");
        archbuilder_model::types::KEYS.contains(&format!("archbuilder.{k}").as_str())
    };
    if !p.first.iter().chain(&p.second).flatten().all(known) {
        return Err(Error::new(codes::CLASH_PARAMETER));
    }
    let limits = *ctx.limits();
    let bodies: Vec<Body> = crate::mesh::element_meshes(snapshot, &limits)?
        .into_iter()
        .map(|(object, kind, meshes)| Body {
            id: object.id,
            owner: object.header.owner,
            kind: kind.trim_start_matches("archbuilder.").to_owned(),
            solids: meshes.iter().map(Solid::of).collect(),
        })
        .collect();
    let low = |b: &Body| {
        b.solids
            .iter()
            .map(|s| s.lo[0])
            .fold(f64::INFINITY, f64::min)
    };
    let high = |b: &Body| {
        b.solids
            .iter()
            .map(|s| s.hi[0])
            .fold(f64::NEG_INFINITY, f64::max)
    };
    let mut order: Vec<&Body> = bodies.iter().collect();
    order.sort_by(|a, b| low(a).total_cmp(&low(b)));
    let framed: std::collections::BTreeSet<ObjectId> =
        archbuilder_model::spatial::objects(snapshot, archbuilder_model::types::BEAM_SYSTEM)
            .iter()
            .filter(|o| archbuilder_model::timber::of(&o.values).is_some())
            .map(|o| o.id)
            .collect();
    let frames = |id: &ObjectId| framed.contains(id);
    let holds = |kind: &str| matches!(kind, "wall" | "roof" | "floor");
    let mut clashes = Vec::new();
    let mut truncated = false;
    'all: for (i, a) in order.iter().enumerate() {
        ctx.checkpoint()?;
        let end = high(a) + clearance;
        for b in order.iter().skip(i + 1).take_while(|b| low(b) <= end) {
            // A door or window belongs in its wall.
            if !p.covers(&a.kind, &b.kind) || a.owner == Some(b.id) || b.owner == Some(a.id) {
                continue;
            }
            // The frame of a roof or a wall lies in walls and roofs.
            if frames(&a.id) && holds(&b.kind) || frames(&b.id) && holds(&a.kind) {
                continue;
            }
            let pairs = || {
                a.solids.iter().flat_map(|x| {
                    b.solids
                        .iter()
                        .filter(move |y| boxes_near(x, y, clearance))
                        .map(move |y| (x, y))
                })
            };
            let overlap = pairs()
                .find_map(|(x, y)| probe(x, y, tolerance).or_else(|| probe(y, x, tolerance)));
            let found = overlap.map(|at| ("overlap", at, 0.0)).or_else(|| {
                if clearance <= 0.0 {
                    return None;
                }
                pairs()
                    .map(|(x, y)| gap(x, y))
                    .min_by(|l, r| l.0.total_cmp(&r.0))
                    .filter(|(d, _)| *d < clearance)
                    .map(|(d, at)| ("clearance", at, d))
            });
            if let Some((kind, point, distance)) = found {
                if clashes.len() == MAX_CLASHES {
                    truncated = true;
                    break 'all;
                }
                clashes.push(Clash {
                    a: IdParam(a.id),
                    b: IdParam(b.id),
                    kinds: [a.kind.clone(), b.kind.clone()],
                    kind,
                    point,
                    distance,
                });
            }
        }
    }
    Ok(Checked {
        count: clashes.len(),
        truncated,
        clashes,
    })
}

fn interference(ctx: &mut Context<'_>, p: CheckParams) -> Result<Checked> {
    check(ctx, ctx.snapshot(), &p)
}

/// Registers `archbuilder.model.interference` (reads only).
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            INTERFERENCE,
            crate::issue::Msg {
                message_id: "ab-cmd-interference-label",
            }
            .message_id,
            crate::issue::Msg {
                message_id: "ab-cmd-interference-description",
            }
            .message_id,
            interference,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
