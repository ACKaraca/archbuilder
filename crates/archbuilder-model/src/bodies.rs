//! Bodies that meet: joins and cuts between walls, columns, beams, floors and roofs.
//!
//! Two records are authored and everything else is derived from them
//! (`docs/product/editing-behavior.md`, section 7):
//!
//! - a **join** ([`Join`], `archbuilder.body_join`) names two bodies that read and count as one, or
//!   that were left apart on purpose ([`State::Leave`]), and which of them runs through
//!   ([`Through`]);
//! - a **cut** ([`Cut`], `archbuilder.body_cut`) names a body that removes its space from another.
//!
//! Nothing is joined unless a command made such a record; wall corners are no joins. A record
//! goes when one of its bodies is deleted. A join whose bodies no longer touch sleeps: it has no
//! effect and comes back when they touch again.
//!
//! **One resolution.** [`takers`] lists what takes space from an element: the bodies it is joined
//! to that run through it, and its cutters. The layers of a wall ([`crate::cleanup::wall_pieces`])
//! and the body of a column ([`crate::structural::body`]) are made without that space, and the
//! plan, the sections, the 3D view, the quantities and the exchange files all read those two, so
//! they agree and shared volume is counted once.
//!
//! **Priority** is decided per layer: the function of the layer first (structure before
//! insulation before finish), then the table of [`table`], then the first body of the record; a join can
//! swap its pair ([`Through`]). A column, a beam, a floor and a roof are structure; of a wall only
//! the core takes space from another body.
//!
//! The derivation order of an element is fixed: parameters, profile, openings, corners, joins,
//! cuts, face regions.
//!
//! Bodies are read as vertical prisms ([`prisms`]): a wall by the footprints of its facets, a
//! column and a beam by their plan outline over their heights, a floor by its outline over its
//! thickness.
// shortcut: a sloped floor, a leaning or profiled wall and a beam that is not rectangular are
// read by the prism around them, and a roof has no prisms (its joins and cuts are stored and
// listed but take no space); upgrade when solids get a general difference.

use arc_base::{Limits, ObjectId, Tolerance};
use arc_doc::{Object, Snapshot, Value};
use arc_geom::{BooleanOp, Region};

use crate::types::{
    self, BEAM, BODY_CUT, BODY_JOIN, COLUMN, FLOOR, ROOF, WALL, body_cut, body_join,
};
use crate::wall::Wall;
use crate::{spatial, structural};

type P = [f64; 2];

/// The kinds of elements whose bodies can be joined and cut.
pub const KINDS: [&str; 5] = [WALL, COLUMN, BEAM, FLOOR, ROOF];
/// Two bodies overlap when they share more than this depth, in meters, and more than
/// [`OVERLAP_VOLUME`].
pub const OVERLAP_DEPTH: f64 = 0.001;
/// The least shared volume of an overlap, in cubic meters.
pub const OVERLAP_VOLUME: f64 = 0.0001;
/// Bodies closer than this touch, in meters.
pub const TOUCH: f64 = 0.001;
/// The most bodies [`overlaps`] compares.
const MAX_COMPARED: usize = 5_000;

/// What a join record says of its pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// The two bodies read and count as one.
    Joined,
    /// The two bodies were left apart on purpose: their overlap is not asked about again.
    Leave,
}

impl State {
    /// The stored code.
    #[must_use]
    pub const fn code(self) -> u32 {
        match self {
            Self::Joined => 0,
            Self::Leave => 1,
        }
    }

    /// The state of a stored code; joined for an unknown one.
    #[must_use]
    pub const fn from_code(code: u32) -> Self {
        if code == 1 { Self::Leave } else { Self::Joined }
    }
}

/// Which body of a join runs through the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Through {
    /// As the table and the age of the elements say.
    Auto,
    /// The first body of the record.
    First,
    /// The second body of the record.
    Second,
}

impl Through {
    /// The stored code.
    #[must_use]
    pub const fn code(self) -> u32 {
        match self {
            Self::Auto => 0,
            Self::First => 1,
            Self::Second => 2,
        }
    }

    /// The choice of a stored code; automatic for an unknown one.
    #[must_use]
    pub const fn from_code(code: u32) -> Self {
        match code {
            1 => Self::First,
            2 => Self::Second,
            _ => Self::Auto,
        }
    }
}

fn reference(values: &[Option<Value>], at: usize) -> Option<ObjectId> {
    match values.get(at)? {
        Some(Value::Reference(id)) => Some(*id),
        _ => None,
    }
}

fn code(values: &[Option<Value>], at: usize) -> u32 {
    match values.get(at) {
        Some(Some(Value::Enum(code))) => *code,
        _ => 0,
    }
}

/// A join record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Join {
    /// The record.
    pub id: ObjectId,
    /// The first body.
    pub first: ObjectId,
    /// The second body.
    pub second: ObjectId,
    /// Joined, or left apart on purpose.
    pub state: State,
    /// Which body runs through.
    pub through: Through,
}

impl Join {
    /// The join of a record; `None` when a body is missing or both are one element.
    #[must_use]
    pub fn of(object: &Object) -> Option<Self> {
        let first = reference(&object.values, body_join::FIRST)?;
        let second = reference(&object.values, body_join::SECOND)?;
        (first != second).then_some(Self {
            id: object.id,
            first,
            second,
            state: State::from_code(code(&object.values, body_join::STATE)),
            through: Through::from_code(code(&object.values, body_join::THROUGH)),
        })
    }

    /// The field values of a join record.
    #[must_use]
    pub fn values(
        first: ObjectId,
        second: ObjectId,
        state: State,
        through: Through,
    ) -> Vec<Option<Value>> {
        vec![
            Some(Value::Reference(first)),
            Some(Value::Reference(second)),
            Some(Value::Enum(state.code())),
            Some(Value::Enum(through.code())),
        ]
    }

    /// The other body of the pair; `None` when `id` is neither.
    #[must_use]
    pub fn partner(&self, id: ObjectId) -> Option<ObjectId> {
        if self.first == id {
            Some(self.second)
        } else if self.second == id {
            Some(self.first)
        } else {
            None
        }
    }

    /// Whether the record is about the pair, in either order.
    #[must_use]
    pub fn is_of(&self, a: ObjectId, b: ObjectId) -> bool {
        (self.first == a && self.second == b) || (self.first == b && self.second == a)
    }
}

/// A cut record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cut {
    /// The record.
    pub id: ObjectId,
    /// The body that loses space.
    pub target: ObjectId,
    /// The body whose space is removed from the target.
    pub cutter: ObjectId,
}

impl Cut {
    /// The cut of a record; `None` when a body is missing or both are one element.
    #[must_use]
    pub fn of(object: &Object) -> Option<Self> {
        let target = reference(&object.values, body_cut::TARGET)?;
        let cutter = reference(&object.values, body_cut::CUTTER)?;
        (target != cutter).then_some(Self {
            id: object.id,
            target,
            cutter,
        })
    }

    /// Whether the record is about the pair, in either order.
    #[must_use]
    pub fn is_of(&self, a: ObjectId, b: ObjectId) -> bool {
        (self.target == a && self.cutter == b) || (self.target == b && self.cutter == a)
    }

    /// The field values of a cut record.
    #[must_use]
    pub fn values(target: ObjectId, cutter: ObjectId) -> Vec<Option<Value>> {
        vec![
            Some(Value::Reference(target)),
            Some(Value::Reference(cutter)),
        ]
    }
}

/// The join and the cut records of the document that count, read once for a snapshot: one join
/// for a pair of bodies and one cut for a pair, whichever cuts, the first in the order of the
/// records. A file may hold more; they are kept and have no effect.
fn relations(snapshot: &Snapshot) -> (Vec<Join>, Vec<Cut>) {
    let made = crate::made::Made::of(snapshot);
    made.relations
        .get_or_init(|| {
            let pair = |a: ObjectId, b: ObjectId| (a.min(b), a.max(b));
            let mut seen = std::collections::HashSet::new();
            let joins = spatial::objects(snapshot, BODY_JOIN)
                .iter()
                .filter_map(|o| Join::of(o))
                .filter(|j| seen.insert(pair(j.first, j.second)))
                .collect();
            seen.clear();
            let cuts = spatial::objects(snapshot, BODY_CUT)
                .iter()
                .filter_map(|o| Cut::of(o))
                .filter(|c| seen.insert(pair(c.target, c.cutter)))
                .collect();
            (joins, cuts)
        })
        .clone()
}

/// The join records of the document that count: see [`relations`].
#[must_use]
pub fn joins(snapshot: &Snapshot) -> Vec<Join> {
    relations(snapshot).0
}

/// The cut records of the document that count: see [`relations`].
#[must_use]
pub fn cuts(snapshot: &Snapshot) -> Vec<Cut> {
    relations(snapshot).1
}

/// The join record of the pair, in either order.
#[must_use]
pub fn join_of(snapshot: &Snapshot, a: ObjectId, b: ObjectId) -> Option<Join> {
    joins(snapshot).into_iter().find(|j| j.is_of(a, b))
}

/// Whether the element `id` is of a kind whose body can be joined and cut.
#[must_use]
pub fn is_body(snapshot: &Snapshot, id: ObjectId) -> bool {
    spatial::type_of(snapshot, id).is_some_and(|k| KINDS.contains(&k.as_str()))
}

/// A part of a body: a plan outline over a range of heights.
#[derive(Debug, Clone, PartialEq)]
pub struct Prism {
    /// The closed plan outline.
    pub outline: Vec<P>,
    /// The lowest and the highest elevation.
    pub z: (f64, f64),
}

/// The elevation of the base of a wall and of its top.
fn wall_heights(snapshot: &Snapshot, object: &Object) -> Option<(f64, f64)> {
    let wall = Wall::of(snapshot, object)?;
    let storey = object
        .header
        .owner
        .and_then(|id| spatial::get(snapshot, id))
        .map_or(0.0, |s| spatial::storey_elevation(snapshot, &s));
    let base = storey + wall.base_offset;
    Some((base, base + wall.height))
}

/// The body of the element `object` as prisms; `None` for another kind, a record that cannot be
/// read and a roof. `core` reads a wall by its core alone, which is what takes space from another
/// body.
#[must_use]
pub fn prisms_of(snapshot: &Snapshot, object: &Object, core: bool) -> Option<Vec<Prism>> {
    match spatial::type_of(snapshot, object.id)?.as_str() {
        WALL => {
            let z = wall_heights(snapshot, object)?;
            let own = Wall::from_values(&object.values)?;
            let feet: Vec<[P; 4]> = if core && !own.is_arc() {
                // The core between the same ends: the baseline with the faces of the core.
                let (low, high) = own.core_extent();
                let l = own.chord();
                let n = [
                    -(own.end[1] - own.start[1]) / l,
                    (own.end[0] - own.start[0]) / l,
                ];
                let at = |p: P, s: f64| [p[0] + n[0] * s, p[1] + n[1] * s];
                vec![[
                    at(own.start, low),
                    at(own.end, low),
                    at(own.end, high),
                    at(own.start, high),
                ]]
            } else {
                crate::join::facet_footprints_of(snapshot, object)?
            };
            Some(
                feet.into_iter()
                    .map(|f| Prism {
                        outline: f.to_vec(),
                        z,
                    })
                    .collect(),
            )
        }
        COLUMN | BEAM => {
            // A leaning column fills no prism.
            let body = structural::plain_body(snapshot, object).filter(|b| b.path.len() != 2)?;
            Some(
                body.outlines
                    .into_iter()
                    .map(|outline| Prism { outline, z: body.z })
                    .collect(),
            )
        }
        FLOOR => {
            let derived = crate::floor::Derived::plain(snapshot, object)?;
            let outline = derived.boundary.loops.first()?.clone();
            Some(vec![Prism {
                outline,
                z: derived.z_range(),
            }])
        }
        // A roof by the prism around it: enough to say what it touches.
        ROOF => {
            let surface = crate::roof::Derived::plain(snapshot, object).ok()?.surface;
            Some(vec![Prism {
                z: (surface.base - surface.drop, surface.top()),
                outline: surface.outline,
            }])
        }
        _ => None,
    }
}

/// The whole body of the element `object` as prisms; see [`prisms_of`].
#[must_use]
pub fn prisms(snapshot: &Snapshot, object: &Object) -> Option<Vec<Prism>> {
    prisms_of(snapshot, object, false)
}

/// A part of the exact body of an element: a region of plan over a range of heights.
#[derive(Debug, Clone, PartialEq)]
pub struct Space {
    /// The part in plan, with its holes.
    pub region: Region,
    /// The lowest and the highest elevation.
    pub z: (f64, f64),
    /// The priority of the function of the layer the part is of: 0 is structure, lower is
    /// stronger. A column, a beam and a floor are structure.
    pub rank: u8,
}

/// The exact body of the element `object` before joins and cuts: a wall by its layers in bands
/// of heights with the openings of its doors and windows cut, as its corners and the slabs leave
/// them; a column and a beam by their outline; a floor by its boundary with its holes. Empty for
/// another kind and for a roof.
#[must_use]
pub fn spaces(snapshot: &Snapshot, object: &Object) -> Vec<Space> {
    let kind = spatial::type_of(snapshot, object.id);
    if kind.as_deref() == Some(WALL)
        && let Some(parts) = crate::cleanup::layer_parts(snapshot, object, true)
    {
        return parts
            .iter()
            .map(|p| Space {
                region: p.region.clone(),
                z: p.z,
                rank: p.rank,
            })
            .collect();
    }
    if kind.as_deref() == Some(FLOOR) {
        return crate::floor::Derived::plain(snapshot, object)
            .and_then(|d| Some((d.boundary.region().ok()?, d.z_range())))
            .map(|(region, z)| Space { region, z, rank: 0 })
            .into_iter()
            .collect();
    }
    // A wall whose layers cannot be read in bands (a profile) is the prism around it.
    prisms(snapshot, object)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| {
            Some(Space {
                region: region(&p.outline)?,
                z: p.z,
                rank: 0,
            })
        })
        .collect()
}

/// What the exact bodies of two elements share: the volume in cubic meters, the outlines of the
/// shared space in plan, and its lowest and highest elevation.
fn shared_exactly(a: &[Space], b: &[Space]) -> (f64, Vec<Vec<P>>, (f64, f64)) {
    let (mut volume, mut plan, mut z) = (0.0, Vec::new(), (f64::MAX, f64::MIN));
    for p in a {
        for q in b {
            let (low, high) = (p.z.0.max(q.z.0), p.z.1.min(q.z.1));
            if high - low <= 0.0 {
                continue;
            }
            let Some(both) = arc_geom::boolean(
                &p.region,
                &q.region,
                BooleanOp::Intersection,
                &Tolerance::DEFAULT,
                &Limits::DEFAULT,
            )
            .ok()
            .flatten() else {
                continue;
            };
            let shared = area(&both);
            if shared <= 0.0 {
                continue;
            }
            volume += shared * (high - low);
            z = (z.0.min(low), z.1.max(high));
            for (outer, _) in crate::cleanup::flatten_parts(&both) {
                // The layers of a wall share the same plan in every band: one outline of each.
                if !plan.contains(&outer) {
                    plan.push(outer);
                }
            }
        }
    }
    (volume, plan, z)
}

/// Whether the element `object` can give space to another body: a wall that stands upright
/// without a profile, a column, a straight beam, a level floor and a roof. The solids of the others are not cut by a join or
/// a cut. A floor and a roof give way to some bodies only: see [`gives_way_to`].
// shortcut: a leaning wall, a wall with a profile, a sloped floor and a beam on an arc give nothing; the commands refuse a join or a cut that would ask them to, until
// solids get a general difference.
#[must_use]
pub fn gives_way(snapshot: &Snapshot, object: &Object) -> bool {
    match spatial::type_of(snapshot, object.id).as_deref() {
        Some(WALL) => Wall::of(snapshot, object).is_some_and(|w| {
            !w.leans()
                && !crate::wall::Profile::of(&object.values)
                    .is_some_and(|p| p.fits(w.length(), w.height))
        }),
        Some(ROOF) => true,
        // A column with a capital gives way too: its whole body is one plan over its heights.
        Some(COLUMN) => structural::plain_body(snapshot, object)
            .is_some_and(|b| b.path.is_empty() || b.can_give()),
        Some(BEAM) => {
            structural::plain_body(snapshot, object).is_some_and(|b| b.is_prism() || b.can_give())
        }
        Some(FLOOR) => crate::floor::Derived::plain(snapshot, object).is_some_and(|d| !d.sloped()),
        _ => false,
    }
}

/// Whether `loser` can give space to `winner`. A floor and a roof are cut through in plan, as
/// by a shaft, so they give way only to a column or a beam that passes through them: through
/// the whole thickness of a floor, and through the real slab of a roof where the member stands
/// (above its upper surface and below its underside there, not merely inside the box up to the
/// ridge). A floor must stay one piece without the member. The other kinds give way to every
/// body ([`gives_way`]).
#[must_use]
pub fn gives_way_to(snapshot: &Snapshot, loser: &Object, winner: &Object) -> bool {
    if !gives_way(snapshot, loser) {
        return false;
    }
    let kind = |o: &Object| spatial::type_of(snapshot, o.id);
    let member = || {
        Some(structural::plain_body(snapshot, winner)?)
            .filter(|b| b.path.len() != 2)
            .filter(|_| matches!(kind(winner).as_deref(), Some(COLUMN | BEAM)))
    };
    match kind(loser).as_deref() {
        Some(ROOF) => member()
            .zip(crate::roof::Derived::plain(snapshot, loser).ok())
            .is_some_and(|(body, roof)| {
                // Where the member stands under or in the roof: the points of the sides of its
                // plan that the roof covers, read every 0.1 m, and where the roof is highest
                // over the plan: the ends of its ridges, hips and valleys inside it and the
                // points where they cross its sides. It passes through when it reaches from
                // below the underside to above the top at each of them; the parts that stick
                // out past the edge of the roof do not count.
                let lines = roof.surface.lines();
                let high = body.outlines.iter().flat_map(|outline| {
                    let ends = lines
                        .iter()
                        .flat_map(|l| [l.from, l.to])
                        .filter(|p| crate::floor::inside(outline, *p));
                    let crossings = lines.iter().flat_map(|l| {
                        (0..outline.len()).filter_map(|k| {
                            let (a, b) = (outline[k], outline[(k + 1) % outline.len()]);
                            let (r, s) = (
                                [l.to[0] - l.from[0], l.to[1] - l.from[1]],
                                [b[0] - a[0], b[1] - a[1]],
                            );
                            let denom = r[0] * s[1] - r[1] * s[0];
                            if denom.abs() < 1.0e-12 {
                                return None;
                            }
                            let d = [a[0] - l.from[0], a[1] - l.from[1]];
                            let t = (d[0] * s[1] - d[1] * s[0]) / denom;
                            let u = (d[0] * r[1] - d[1] * r[0]) / denom;
                            ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u))
                                .then(|| [l.from[0] + r[0] * t, l.from[1] + r[1] * t])
                        })
                    });
                    ends.chain(crossings).collect::<Vec<_>>()
                });
                let covered: Vec<(f64, f64)> = body
                    .outlines
                    .iter()
                    .flat_map(|outline| {
                        (0..outline.len()).flat_map(move |k| {
                            let (a, b) = (outline[k], outline[(k + 1) % outline.len()]);
                            let length = (b[0] - a[0]).hypot(b[1] - a[1]);
                            // A point every 0.1 m, 400 at most on a side.
                            #[allow(
                                clippy::cast_possible_truncation,
                                clippy::cast_sign_loss,
                                reason = "a count between 1 and 400"
                            )]
                            let steps = (length / 0.1).ceil().clamp(1.0, 400.0) as u32;
                            (0..steps).map(move |i| {
                                let t = f64::from(i) / f64::from(steps);
                                [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
                            })
                        })
                    })
                    .chain(high)
                    .filter_map(|p| roof.surface.underside(p).zip(roof.surface.top_at(p)))
                    .collect();
                !covered.is_empty()
                    && covered.iter().all(|(under, top)| {
                        body.z.0 <= under + OVERLAP_DEPTH && body.z.1 >= top - OVERLAP_DEPTH
                    })
            }),
        Some(FLOOR) => member()
            .zip(crate::floor::Derived::plain(snapshot, loser))
            .is_some_and(|(body, floor)| {
                let (low, high) = floor.z_range();
                body.z.0 <= low + OVERLAP_DEPTH
                    && body.z.1 >= high - OVERLAP_DEPTH
                    && body
                        .outlines
                        .iter()
                        .all(|outline| floor.boundary.without(outline).is_some())
            }),
        _ => true,
    }
}

/// Whether the element `object` has a body that takes space from `loser`: every kind does, a
/// roof only from a wall whose top is not attached to a roof (an attached wall ends below it).
#[must_use]
pub fn takes_space_from(snapshot: &Snapshot, object: &Object, loser: &Object) -> bool {
    let kind = |o: &Object| spatial::type_of(snapshot, o.id);
    kind(object).is_some_and(|k| {
        KINDS.contains(&k.as_str())
            && (k != ROOF
                || (kind(loser).as_deref() == Some(WALL)
                    && crate::insert::attached_roof(snapshot, loser).is_none()))
    })
}

/// A convex body as the planes around it: a point of each and its normal, which points out.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// The planes.
    pub planes: Vec<(arc_base::math::Point3, arc_base::math::Vector3)>,
}

impl Block {
    /// `solid` without the space of the block, as the parts beside it. The solid as it is where
    /// the two do not meet, and where the kernel cannot make a part.
    #[must_use]
    pub fn cut_from(&self, solid: &arc_geom::Polyhedron) -> Vec<arc_geom::Polyhedron> {
        let whole = || vec![solid.clone()];
        let apart = self.planes.iter().any(|(at, normal)| {
            solid
                .vertices()
                .iter()
                .all(|p| (p - at).dot(normal) >= -Tolerance::DEFAULT.linear * normal.norm())
        });
        if apart {
            return whole();
        }
        let mut parts = Vec::new();
        let mut rest = solid.clone();
        for (at, normal) in &self.planes {
            let Ok(plane) = arc_geom::Plane3::new(*at, *normal) else {
                return whole();
            };
            let side = |keep| rest.clip(&plane, keep, 0, &Tolerance::DEFAULT, &Limits::DEFAULT);
            let (Ok(beside), Ok(inner)) = (
                side(arc_geom::ClipSide::Positive),
                side(arc_geom::ClipSide::Negative),
            ) else {
                return whole();
            };
            parts.extend(beside);
            match inner {
                Some(inner) => rest = inner,
                None => return whole(),
            }
        }
        parts
    }
}

/// The bodies at an angle that take their space from the element `id` by a join or a cut, each
/// as a convex block; those that are a plan over heights are among the [`takers`].
#[must_use]
pub fn blocks(snapshot: &Snapshot, id: ObjectId) -> Vec<Block> {
    winners(snapshot, id)
        .into_iter()
        .filter_map(|by| spatial::get(snapshot, by))
        .filter_map(|by| slanted(snapshot, &by))
        .collect()
}

/// The block of a leaning column and of a sloped or turned beam; `None` for every other body.
fn slanted(snapshot: &Snapshot, object: &Object) -> Option<Block> {
    let kind = spatial::type_of(snapshot, object.id)?;
    if !matches!(kind.as_str(), COLUMN | BEAM) {
        return None;
    }
    structural::plain_body(snapshot, object)
        .filter(structural::Body::is_slanted)?
        .block()
}

/// The bodies that take structure from the element `id`: its cutters and the bodies that run
/// through it in an active join.
fn winners(snapshot: &Snapshot, id: ObjectId) -> Vec<ObjectId> {
    let (joins, cuts) = (joins(snapshot), cuts(snapshot));
    let by_cut = cuts
        .iter()
        .filter(|c| c.target == id && cut_applies(snapshot, c))
        .map(|c| c.cutter);
    let by_join = joins
        .iter()
        .filter(|j| {
            j.partner(id).is_some_and(|partner| {
                !cuts.iter().any(|c| c.is_of(id, partner))
                    && runs_through(snapshot, j) == partner
                    && is_active(snapshot, j)
            })
        })
        .filter_map(|j| j.partner(id));
    by_cut.chain(by_join).collect()
}

/// The slabs of the roofs that take their space from the wall `id` by a join or a cut, each as
/// convex pieces with the planes of its underside and its top. A roof is no prism, so it is not
/// among the [`takers`].
#[must_use]
pub fn roof_slabs(snapshot: &Snapshot, id: ObjectId) -> Vec<crate::roof::Surface> {
    winners(snapshot, id)
        .into_iter()
        .filter(|roof| spatial::type_of(snapshot, *roof).as_deref() == Some(ROOF))
        .filter_map(|roof| spatial::get(snapshot, roof))
        .filter_map(|roof| crate::roof::Derived::plain(snapshot, &roof).ok())
        .map(|roof| roof.surface)
        .collect()
}

/// The region of a plan outline.
#[must_use]
pub fn region(outline: &[P]) -> Option<Region> {
    crate::floor::Boundary::polygons(vec![outline.to_vec()])
        .region()
        .ok()
}

pub(crate) fn area(region: &Region) -> f64 {
    region.measure(&Tolerance::DEFAULT).map_or(0.0, |m| m.area)
}

/// How deep a region of plan is where it is narrowest, nearly enough: twice its area over the
/// length of its outlines, which is the width of a long strip. 0 for no region.
fn depth(region: &Region) -> f64 {
    let around: f64 = crate::cleanup::flatten_parts(region)
        .iter()
        .flat_map(|(outer, holes)| std::iter::once(outer).chain(holes))
        .map(|ring| {
            (0..ring.len())
                .map(|k| {
                    let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                    (b[0] - a[0]).hypot(b[1] - a[1])
                })
                .sum::<f64>()
        })
        .sum();
    if around <= 0.0 {
        return 0.0;
    }
    2.0 * area(region) / around
}

/// The part of plan two outlines share.
fn shared_region(a: &[P], b: &[P]) -> Option<Region> {
    let (lo_a, hi_a) = bounds(a);
    let (lo_b, hi_b) = bounds(b);
    if lo_a[0] > hi_b[0] || lo_b[0] > hi_a[0] || lo_a[1] > hi_b[1] || lo_b[1] > hi_a[1] {
        return None;
    }
    arc_geom::boolean(
        &region(a)?,
        &region(b)?,
        BooleanOp::Intersection,
        &Tolerance::DEFAULT,
        &Limits::DEFAULT,
    )
    .ok()
    .flatten()
}

fn bounds(outline: &[P]) -> (P, P) {
    outline.iter().fold(
        ([f64::MAX, f64::MAX], [f64::MIN, f64::MIN]),
        |(lo, hi), p| {
            (
                [lo[0].min(p[0]), lo[1].min(p[1])],
                [hi[0].max(p[0]), hi[1].max(p[1])],
            )
        },
    )
}

/// The volume two bodies share, in cubic meters, and the greatest height they share.
#[must_use]
pub fn shared(a: &[Prism], b: &[Prism]) -> (f64, f64) {
    let (mut volume, mut depth) = (0.0, 0.0_f64);
    for p in a {
        for q in b {
            let height = p.z.1.min(q.z.1) - p.z.0.max(q.z.0);
            if height <= 0.0 {
                continue;
            }
            let plan = shared_region(&p.outline, &q.outline).map_or(0.0, |r| area(&r));
            if plan > 0.0 {
                volume += plan * height;
                depth = depth.max(height);
            }
        }
    }
    (volume, depth)
}

/// The distance between two segments in plan.
fn segment_gap(a: (P, P), b: (P, P)) -> f64 {
    let to = |p: P, s: (P, P)| {
        let d = [s.1[0] - s.0[0], s.1[1] - s.0[1]];
        let l2 = d[0] * d[0] + d[1] * d[1];
        let t = if l2 > 0.0 {
            (((p[0] - s.0[0]) * d[0] + (p[1] - s.0[1]) * d[1]) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (p[0] - s.0[0] - d[0] * t).hypot(p[1] - s.0[1] - d[1] * t)
    };
    to(a.0, b).min(to(a.1, b)).min(to(b.0, a)).min(to(b.1, a))
}

/// Whether two bodies touch: they share space, or a face of one lies on a face of the other.
#[must_use]
pub fn touch(a: &[Prism], b: &[Prism]) -> bool {
    a.iter().any(|p| {
        b.iter().any(|q| {
            if p.z.1.min(q.z.1) - p.z.0.max(q.z.0) < -TOUCH {
                return false;
            }
            let edges = |o: &[P]| -> Vec<(P, P)> {
                (0..o.len()).map(|k| (o[k], o[(k + 1) % o.len()])).collect()
            };
            shared_region(&p.outline, &q.outline).is_some_and(|r| area(&r) > 0.0)
                || edges(&p.outline).iter().any(|e| {
                    edges(&q.outline)
                        .iter()
                        .any(|f| segment_gap(*e, *f) <= TOUCH)
                })
        })
    })
}

/// Which body of a pair of kinds runs through by the table: `Some(true)` the first,
/// `Some(false)` the second, `None` when the table does not decide.
///
/// | Pair | Runs through |
/// |---|---|
/// | column and wall, column and beam, beam and wall | column, column, beam |
/// | floor with wall, beam or column | floor |
/// | roof and wall | roof |
/// | roof with column or beam | column or beam |
/// | beam and beam | the deeper one |
/// | parallel walls | the thicker one |
#[must_use]
pub fn table(snapshot: &Snapshot, first: &Object, second: &Object) -> Option<bool> {
    let kind = |o: &Object| spatial::type_of(snapshot, o.id);
    let (a, b) = (kind(first)?, kind(second)?);
    let by_kind = |a: &str, b: &str| -> Option<bool> {
        Some(match (a, b) {
            (COLUMN, WALL | BEAM) | (BEAM, WALL) => true,
            (FLOOR, WALL | BEAM | COLUMN) | (ROOF, WALL) => true,
            (COLUMN | BEAM, ROOF) => true,
            _ => return None,
        })
    };
    if let Some(first_wins) = by_kind(&a, &b) {
        return Some(first_wins);
    }
    if let Some(second_wins) = by_kind(&b, &a) {
        return Some(!second_wins);
    }
    let size = |o: &Object| -> Option<f64> {
        match kind(o)?.as_str() {
            BEAM => structural::plain_body(snapshot, o).map(|body| body.z.1 - body.z.0),
            WALL => Wall::from_values(&o.values).map(|w| w.thickness),
            _ => None,
        }
    };
    match (a.as_str(), b.as_str()) {
        (BEAM, BEAM) | (WALL, WALL) => {
            let (x, y) = (size(first)?, size(second)?);
            ((x - y).abs() > 1.0e-9).then_some(x > y)
        }
        _ => None,
    }
}

/// Whether the first body of `join` runs through the second: as the join says, else as the
/// [`table`] says, else the first body of the record: the age of an element is not stored (an
/// identifier does not tell it), so the body named first when the join was made stands for it.
#[must_use]
pub fn first_runs_through(snapshot: &Snapshot, join: &Join) -> bool {
    match join.through {
        Through::First => true,
        Through::Second => false,
        Through::Auto => {
            let decided = spatial::get(snapshot, join.first)
                .zip(spatial::get(snapshot, join.second))
                .and_then(|(a, b)| table(snapshot, &a, &b));
            decided.unwrap_or(true)
        }
    }
}

/// The body `id` of a join that runs through the other.
#[must_use]
pub fn runs_through(snapshot: &Snapshot, join: &Join) -> ObjectId {
    if first_runs_through(snapshot, join) {
        join.first
    } else {
        join.second
    }
}

/// Whether `join` has an effect: its bodies are joined, stand in the model together and touch,
/// the one that runs through has a body and the other can give way. A join of bodies apart
/// sleeps, and so does one whose wall was made to lean or given a profile since, and one whose
/// partner is in a design option that is not shown or does not stand in any phase the other
/// stands in.
#[must_use]
pub fn is_active(snapshot: &Snapshot, join: &Join) -> bool {
    if join.state != State::Joined {
        return false;
    }
    let made = crate::made::Made::of(snapshot);
    crate::made::once(&made.active, join.id, || touches(snapshot, join))
}

/// [`is_active`] for a join whose state is joined.
fn touches(snapshot: &Snapshot, join: &Join) -> bool {
    let (Some(first), Some(second)) = (
        spatial::get(snapshot, join.first),
        spatial::get(snapshot, join.second),
    ) else {
        return false;
    };
    let (winner, loser) = if first_runs_through(snapshot, join) {
        (&first, &second)
    } else {
        (&second, &first)
    };
    takes_space_from(snapshot, winner, loser)
        && gives_way_to(snapshot, loser, winner)
        && together(snapshot, &first, &second)
        && around(snapshot, &first)
            .zip(around(snapshot, &second))
            .is_some_and(|(a, b)| touch(&a, &b))
}

/// [`prisms`], and for a leaning column the prism around it.
#[must_use]
pub fn around(snapshot: &Snapshot, object: &Object) -> Option<Vec<Prism>> {
    prisms(snapshot, object).or_else(|| {
        let body = structural::plain_body(snapshot, object)?;
        Some(
            body.outlines
                .into_iter()
                .map(|outline| Prism { outline, z: body.z })
                .collect(),
        )
    })
}

/// Whether `cut` has an effect: the cutter has a body and the target can give way.
#[must_use]
pub fn cut_applies(snapshot: &Snapshot, cut: &Cut) -> bool {
    spatial::get(snapshot, cut.cutter)
        .zip(spatial::get(snapshot, cut.target))
        .is_some_and(|(cutter, target)| {
            takes_space_from(snapshot, &cutter, &target)
                && gives_way_to(snapshot, &target, &cutter)
                && together(snapshot, &cutter, &target)
        })
}

/// Whether two bodies stand in the model together: neither is in a design option that the model
/// does not show, and there is a phase in which both stand (one that is demolished before the
/// other is built never meets it). A record of bodies that are not together has no effect, as
/// one of bodies apart has none; it is kept and works again when they are.
#[must_use]
pub fn together(snapshot: &Snapshot, a: &Object, b: &Object) -> bool {
    use crate::{design_option, phase};
    if !spatial::objects_raw(snapshot, types::OPTION).is_empty() {
        let visible = design_option::visible(snapshot);
        if design_option::hidden(snapshot, a, &visible)
            || design_option::hidden(snapshot, b, &visible)
        {
            return false;
        }
    }
    let phases = phase::all(snapshot);
    if phases.is_empty() {
        return true;
    }
    // The phases an element stands in: from the one it is built in to the one before it is
    // demolished.
    let stands = |object: &Object| {
        let at = |id: Option<ObjectId>| id.and_then(|id| phases.iter().position(|p| p.id == id));
        let (created, demolished) = phase::own(snapshot, object);
        (
            at(created).unwrap_or(0),
            at(demolished).unwrap_or(usize::MAX),
        )
    };
    let ((a0, a1), (b0, b1)) = (stands(a), stands(b));
    a0 < b1 && b0 < a1
}

/// Whether the pair in which `winner` takes space from `loser` closes a ring of bodies in which
/// each takes space from the next: a cutter from its target, the body of a join that runs through
/// from the other. In such a ring the space all share would be taken from every one of them and
/// counted in none, so the commands refuse to close one.
#[must_use]
pub fn closes_ring(snapshot: &Snapshot, winner: ObjectId, loser: ObjectId) -> bool {
    let (joins, cuts) = (joins(snapshot), cuts(snapshot));
    let mut partners: std::collections::HashMap<ObjectId, Vec<&Join>> =
        std::collections::HashMap::new();
    for join in joins.iter().filter(|j| j.state == State::Joined) {
        partners.entry(join.first).or_default().push(join);
        partners.entry(join.second).or_default().push(join);
    }
    // What the loser takes from, what that takes from, and so on: none of them is the winner.
    let mut seen = std::collections::HashSet::from([loser]);
    let mut open = vec![loser];
    while let Some(body) = open.pop() {
        let by_cut = cuts.iter().filter(|c| c.cutter == body).map(|c| c.target);
        let by_join = (partners.get(&body).into_iter().flatten())
            // A cut of the pair replaces its join.
            .filter(|j| !cuts.iter().any(|c| c.is_of(j.first, j.second)))
            .filter(|j| runs_through(snapshot, j) == body)
            .filter_map(|j| j.partner(body));
        for next in by_cut.chain(by_join) {
            if next == winner {
                return true;
            }
            if seen.insert(next) {
                open.push(next);
            }
        }
    }
    false
}

/// Space that another body takes from an element.
#[derive(Debug, Clone, PartialEq)]
pub struct Taker {
    /// The body that takes the space.
    pub by: ObjectId,
    /// The space in plan.
    pub region: Region,
    /// The lowest and the highest elevation of the space.
    pub z: (f64, f64),
    /// The priority of the function of the taker's layer (0 is structure; lower is stronger).
    pub rank: u8,
    /// Whether a cut takes it: then it goes whatever the layers are.
    pub cut: bool,
    /// Whether the taker wins against a layer of its own function: its body runs through.
    pub through: bool,
}

impl Taker {
    /// Whether the taker takes its space from a layer whose function has the priority `rank`:
    /// a cut always, a join when the taker's function is stronger, and between layers of one
    /// function when the taker's body runs through. Of two layers that share space exactly one
    /// gives way, so the bodies of a join count the volume of their union.
    #[must_use]
    pub fn takes_from(&self, rank: u8) -> bool {
        self.cut || self.rank < rank || (self.rank == rank && self.through)
    }

    /// The space as convex blocks: one where its plan is convex, else one for each triangle.
    #[must_use]
    pub fn blocks(&self) -> Vec<Block> {
        let parts = crate::cleanup::flatten_parts(&self.region);
        let convex = |outer: &[P]| {
            let n = outer.len();
            (0..n).all(|k| {
                let (a, b, c) = (outer[k], outer[(k + 1) % n], outer[(k + 2) % n]);
                (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]) >= -1.0e-9
            })
        };
        let rings: Vec<Vec<P>> = match parts.as_slice() {
            [(outer, holes)] if holes.is_empty() && convex(outer) => vec![outer.clone()],
            _ => arc_geom::triangulate_with(&self.region, &Tolerance::DEFAULT, &Limits::DEFAULT)
                .map_or_else(
                    |_| Vec::new(),
                    |mesh| {
                        let at = |i: u32| {
                            let p = mesh.vertices().get(usize::try_from(i).ok()?)?;
                            Some([p.x, p.y])
                        };
                        mesh.triangles()
                            .iter()
                            .filter_map(|t| t.iter().map(|i| at(*i)).collect())
                            .collect()
                    },
                ),
        };
        let (low, high) = self.z;
        rings
            .into_iter()
            .map(|ring| {
                let up = arc_base::math::Vector3::z();
                let at = |p: P, z: f64| arc_base::math::Point3::new(p[0], p[1], z);
                let first = ring.first().copied().unwrap_or_default();
                let mut planes = vec![(at(first, low), -up), (at(first, high), up)];
                for (p, q) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                    let normal = arc_base::math::Vector3::new(q[1] - p[1], p[0] - q[0], 0.0);
                    planes.push((at(*p, low), normal));
                }
                Block { planes }
            })
            .collect()
    }
}

/// What takes space from the element `id`: its cutters, and the bodies it is joined to and
/// touches, each by its exact body before joins and cuts ([`spaces`]). A cut of a pair replaces
/// its join. Empty for an element without such records, which costs one look at the two lists.
#[must_use]
pub fn takers(snapshot: &Snapshot, id: ObjectId) -> Vec<Taker> {
    let (joins, cuts) = (joins(snapshot), cuts(snapshot));
    if !joins.iter().any(|j| j.partner(id).is_some()) && !cuts.iter().any(|c| c.target == id) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut add = |by: ObjectId, cut: bool, through: bool| {
        let Some(object) = spatial::get(snapshot, by) else {
            return;
        };
        // A roof takes the space of its slab, not that of a prism around it: see `roof_slabs`.
        if slanted(snapshot, &object).is_some()
            || spatial::type_of(snapshot, by).as_deref() == Some(ROOF)
        {
            return;
        }
        out.extend(spaces(snapshot, &object).into_iter().map(|space| Taker {
            by,
            region: space.region,
            z: space.z,
            rank: space.rank,
            cut,
            through,
        }));
    };
    for cut in cuts.iter().filter(|c| c.target == id) {
        if cut_applies(snapshot, cut) {
            add(cut.cutter, true, true);
        }
    }
    for join in &joins {
        let Some(partner) = join.partner(id) else {
            continue;
        };
        if !cuts.iter().any(|c| c.is_of(id, partner)) && is_active(snapshot, join) {
            add(partner, false, runs_through(snapshot, join) == partner);
        }
    }
    out
}

/// The plan outlines of the columns and beams that pass through the floor or the roof `id` by a
/// cut or by a join in which they run through: the slab is cut by them as by a shaft. Read
/// from the members' own bodies, so that nothing here asks for the slab again (a wall would:
/// its layers stop at the slabs).
#[must_use]
pub fn passing(snapshot: &Snapshot, id: ObjectId) -> Vec<(ObjectId, Vec<P>)> {
    let (joins, cuts) = (joins(snapshot), cuts(snapshot));
    let mut by = Vec::new();
    for cut in cuts.iter().filter(|c| c.target == id) {
        if cut_applies(snapshot, cut) {
            by.push(cut.cutter);
        }
    }
    for join in &joins {
        let Some(partner) = join.partner(id) else {
            continue;
        };
        if !cuts.iter().any(|c| c.is_of(id, partner))
            && runs_through(snapshot, join) == partner
            && is_active(snapshot, join)
        {
            by.push(partner);
        }
    }
    by.into_iter()
        .filter_map(|member| spatial::get(snapshot, member))
        .filter_map(|member| Some((member.id, structural::plain_body(snapshot, &member)?)))
        .flat_map(|(member, body)| body.outlines.into_iter().map(move |o| (member, o)))
        .collect()
}

/// Whether the record of `slab` and `member` has its effect on the slab: `false` for a floor
/// out of which the member could not be taken, because the floor would be left in two pieces
/// (a beam moved to close a ring of beams). Such a pair is listed as inactive and is an
/// overlap again. `true` for every other pair.
#[must_use]
pub fn taken_out(snapshot: &Snapshot, slab: ObjectId, member: ObjectId) -> bool {
    spatial::get(snapshot, slab)
        .filter(|o| spatial::type_of(snapshot, o.id).as_deref() == Some(FLOOR))
        .and_then(|o| crate::floor::Derived::of(snapshot, &o))
        .is_none_or(|d| !d.unpassed.contains(&member))
}

/// Whether a join or a cut names an element of the kind `kind`: such elements may follow a
/// partner that changes.
#[must_use]
pub fn bonded_kind(snapshot: &Snapshot, kind: &str) -> bool {
    let is = |id: ObjectId| spatial::type_of(snapshot, id).as_deref() == Some(kind);
    joins(snapshot).iter().any(|j| is(j.first) || is(j.second))
        || cuts(snapshot).iter().any(|c| is(c.target))
}

/// `region` divided by the plan of `taker`: the part inside it and the part outside, each `None`
/// when it is nothing.
pub(crate) fn divided(region: &Region, taker: &Taker) -> (Option<Region>, Option<Region>) {
    // Of the many parts of a wall few meet a taker in plan: the boxes say so for the rest.
    let boxes =
        |r: &Region| -> Vec<_> { (r.parts().iter().map(|p| p.outer().bounding_box())).collect() };
    let theirs = boxes(&taker.region);
    if !boxes(region)
        .iter()
        .any(|a| theirs.iter().any(|b| a.intersects(b)))
    {
        return (None, Some(region.clone()));
    }
    let go = |op| {
        arc_geom::boolean(
            region,
            &taker.region,
            op,
            &Tolerance::DEFAULT,
            &Limits::DEFAULT,
        )
        .ok()
        .flatten()
        .filter(|r| area(r) > 1.0e-9)
    };
    (go(BooleanOp::Intersection), go(BooleanOp::Difference))
}

/// `region` over the heights `z0` to `z1` without the space of `taker`: the part outside its plan
/// keeps the heights, the part inside keeps what lies below it and above it.
#[must_use]
pub fn without(region: Region, z0: f64, z1: f64, taker: &Taker) -> Vec<(Region, f64, f64)> {
    let (zb, zt) = taker.z;
    if z1 <= zb + 1.0e-9 || z0 >= zt - 1.0e-9 {
        return vec![(region, z0, z1)];
    }
    let (Some(inside), outside) = divided(&region, taker) else {
        return vec![(region, z0, z1)];
    };
    let mut out = Vec::new();
    if let Some(outside) = outside {
        out.push((outside, z0, z1));
    }
    out.push((inside.clone(), z0, z1.min(zb)));
    out.push((inside, z0.max(zt), z1));
    out.into_iter().filter(|(_, a, b)| b - a > 1.0e-6).collect()
}

/// Two bodies that share space without a record that joins them, cuts one by the other or
/// leaves them apart.
#[derive(Debug, Clone, PartialEq)]
pub struct Overlap {
    /// The first body, the smaller identifier.
    pub first: ObjectId,
    /// The second body.
    pub second: ObjectId,
    /// The volume they share, in cubic meters: it is counted in both.
    pub volume: f64,
    /// Where they share space in plan, as closed outlines: what a screen hatches.
    pub plan: Vec<Vec<P>>,
    /// The lowest and the highest elevation of the space they share.
    pub z: (f64, f64),
    /// Whether the pair was left apart on purpose: it is not asked about and not hatched, but
    /// its bodies still share the space.
    pub left: bool,
}

impl Overlap {
    /// A point of the shared space in plan: where an offer to join or leave is shown.
    #[must_use]
    pub fn at(&self) -> Option<P> {
        let outline = self.plan.first()?;
        let n = f64::from(u32::try_from(outline.len()).ok()?);
        Some([
            outline.iter().map(|p| p[0]).sum::<f64>() / n,
            outline.iter().map(|p| p[1]).sum::<f64>() / n,
        ])
    }

    /// The other body of the pair; `None` when `id` is neither.
    #[must_use]
    pub fn partner(&self, id: ObjectId) -> Option<ObjectId> {
        if self.first == id {
            Some(self.second)
        } else if self.second == id {
            Some(self.first)
        } else {
            None
        }
    }
}

/// Whether two kinds are compared for overlaps. Walls with walls and floors are cleaned by the
/// wall joins and the slab cleanup, and slabs lie on slabs. A beam and a column are compared:
/// the body of a beam is cut back already where it ends at a column, so only a column the beam
/// runs through shares space with it.
fn compared(a: &str, b: &str) -> bool {
    !matches!((a, b), (WALL, WALL | FLOOR) | (FLOOR, WALL | FLOOR))
}

/// The box of a body: the lowest and the highest corner in plan, and its heights.
fn box_of(parts: &[Prism]) -> (P, P, (f64, f64)) {
    parts.iter().fold(
        ([f64::MAX; 2], [f64::MIN; 2], (f64::MAX, f64::MIN)),
        |(lo, hi, z), p| {
            let (l, h) = bounds(&p.outline);
            (
                [lo[0].min(l[0]), lo[1].min(l[1])],
                [hi[0].max(h[0]), hi[1].max(h[1])],
                (z.0.min(p.z.0), z.1.max(p.z.1)),
            )
        },
    )
}

/// The bodies of the document that share space and are not joined or cut: the pairs that share
/// more than [`OVERLAP_DEPTH`] of height and [`OVERLAP_VOLUME`] and have no join or cut with an
/// effect, those left apart on purpose included ([`Overlap::left`]). Their quantities are not
/// reduced: the shared volume is counted in both. Found once for a snapshot.
#[must_use]
pub fn unjoined(snapshot: &Snapshot) -> std::sync::Arc<Vec<Overlap>> {
    let made = crate::made::Made::of(snapshot);
    std::sync::Arc::clone(
        made.overlaps
            .get_or_init(|| std::sync::Arc::new(find_overlaps(snapshot))),
    )
}

/// The overlaps of the document that are still to be answered: [`unjoined`] without the pairs
/// left apart on purpose.
#[must_use]
pub fn overlaps(snapshot: &Snapshot) -> Vec<Overlap> {
    unjoined(snapshot)
        .iter()
        .filter(|o| !o.left)
        .cloned()
        .collect()
}

/// [`overlaps`], but only those of a pair with one of `changed`: the others are not measured.
#[must_use]
pub fn overlaps_with(snapshot: &Snapshot, changed: &[ObjectId]) -> Vec<Overlap> {
    let changed: std::collections::BTreeSet<ObjectId> = changed.iter().copied().collect();
    let marks = marks(snapshot);
    let near = marks
        .iter()
        .filter(|o| !o.left && (changed.contains(&o.first) || changed.contains(&o.second)));
    measured_all(snapshot, near)
}

/// The pairs of [`unjoined`] that the element `id` is part of.
#[must_use]
pub fn unjoined_of(snapshot: &Snapshot, id: ObjectId) -> Vec<Overlap> {
    unjoined(snapshot)
        .iter()
        .filter(|o| o.partner(id).is_some())
        .cloned()
        .collect()
}

/// The volume the element `id` shares with bodies it is not joined to, in cubic meters: what
/// its quantities count that another element counts too. Zero for an element without overlaps.
#[must_use]
pub fn shared_volume(snapshot: &Snapshot, id: ObjectId) -> f64 {
    unjoined(snapshot)
        .iter()
        .filter(|o| o.partner(id).is_some())
        .map(|o| o.volume)
        .sum()
}

/// How a plan orders bodies that are not joined: the higher stands in front, so the lines of
/// the lower are hidden inside it. Column, beam, wall, floor.
#[must_use]
pub fn plan_order(kind: &str) -> u8 {
    match kind {
        COLUMN => 3,
        BEAM => 2,
        WALL => 1,
        _ => 0,
    }
}

/// What stands in front of the element `object` in a plan without being joined to it: the
/// space of each body of a higher [`plan_order`] it shares space with. A drawing takes this
/// space from the element so that its lines stop at the body in front; quantities and the 3D
/// body do not.
#[must_use]
pub fn in_front(snapshot: &Snapshot, object: &Object) -> Vec<Taker> {
    let order = |id: ObjectId| spatial::type_of(snapshot, id).map_or(0, |k| plan_order(&k));
    let own = order(object.id);
    let mut out = Vec::new();
    // Only the pairs of this element are measured: a drawing asks for the elements it draws,
    // and the other pairs of the document are no business of it.
    let marks = marks(snapshot);
    let ahead = marks
        .iter()
        .filter(|mark| mark.partner(object.id).is_some_and(|p| order(p) > own));
    for overlap in &measured_all(snapshot, ahead) {
        let Some(partner) = overlap.partner(object.id) else {
            continue;
        };
        let Some(body) = spatial::get(snapshot, partner) else {
            continue;
        };
        out.extend(spaces(snapshot, &body).into_iter().map(|space| Taker {
            by: partner,
            region: space.region,
            z: space.z,
            rank: space.rank,
            cut: true,
            through: true,
        }));
    }
    out
}

/// The pairs of bodies that share space by the prisms around them and are not joined or cut:
/// the candidates of [`unjoined`], with the shared plan and volume of the prisms. Cheap: no
/// layer of a wall is derived for it, so an interface thread may ask (the hatch on screen
/// does). The prisms ignore the openings of a wall and the holes of a slab, so a pair may be
/// listed here that shares nothing; [`unjoined`] measures by the exact bodies.
#[must_use]
pub fn marks(snapshot: &Snapshot) -> std::sync::Arc<Vec<Overlap>> {
    let made = crate::made::Made::of(snapshot);
    std::sync::Arc::clone(
        made.marks
            .get_or_init(|| std::sync::Arc::new(find_marks(snapshot))),
    )
}

/// What the prisms of two bodies share, with the prisms it was found for.
type Rough = (Vec<Prism>, Vec<Prism>, (f64, Vec<Vec<P>>, (f64, f64)));

/// What the prisms of the pairs of bodies share, kept from one revision to the next as
/// [`SHARED`] keeps what their exact bodies share.
static ROUGH: std::sync::Mutex<Option<std::collections::HashMap<(ObjectId, ObjectId), Rough>>> =
    std::sync::Mutex::new(None);

/// What the prisms `parts_a` of the body `a` and `parts_b` of the body `b` share: the volume,
/// the outlines in plan and the range of heights.
fn shared_roughly(
    (a, parts_a): (ObjectId, &[Prism]),
    (b, parts_b): (ObjectId, &[Prism]),
) -> (f64, Vec<Vec<P>>, (f64, f64)) {
    let kept = ROUGH.lock().ok().and_then(|store| {
        let (x, y, shared) = store.as_ref()?.get(&(a, b))?;
        (x == parts_a && y == parts_b).then(|| shared.clone())
    });
    if let Some(shared) = kept {
        return shared;
    }
    let (mut volume, mut plan, mut z) = (0.0, Vec::new(), (f64::MAX, f64::MIN));
    for p in parts_a {
        for q in parts_b {
            let (low, high) = (p.z.0.max(q.z.0), p.z.1.min(q.z.1));
            // More than 1 mm deep, in height and in plan alike.
            let Some(both) = shared_region(&p.outline, &q.outline)
                .filter(|r| high - low > OVERLAP_DEPTH && depth(r) > OVERLAP_DEPTH)
            else {
                continue;
            };
            volume += area(&both) * (high - low);
            z = (z.0.min(low), z.1.max(high));
            plan.extend(
                crate::cleanup::flatten_parts(&both)
                    .into_iter()
                    .map(|(outer, _)| outer),
            );
        }
    }
    if let Ok(mut store) = ROUGH.lock() {
        let store = store.get_or_insert_with(std::collections::HashMap::new);
        if store.len() >= SHARED_PAIRS {
            store.clear();
        }
        let shared = (volume, plan.clone(), z);
        store.insert((a, b), (parts_a.to_vec(), parts_b.to_vec(), shared));
    }
    (volume, plan, z)
}

fn find_marks(snapshot: &Snapshot) -> Vec<Overlap> {
    let (joins, cuts) = (joins(snapshot), cuts(snapshot));
    let mut bodies = Vec::new();
    // The kinds that stand in other bodies come first, so the list is cut where it matters least.
    for kind in [COLUMN, BEAM, WALL, FLOOR] {
        for object in spatial::objects(snapshot, kind) {
            if bodies.len() >= MAX_COMPARED {
                break;
            }
            if let Some(parts) = prisms(snapshot, &object) {
                bodies.push((object.id, kind, box_of(&parts), parts));
            }
        }
    }
    let mut out = Vec::new();
    for (i, (a, kind_a, box_a, parts_a)) in bodies.iter().enumerate() {
        // Only pairs with a column or a beam are compared: the first of the pair is one.
        if *kind_a != COLUMN && *kind_a != BEAM {
            break;
        }
        for (b, kind_b, box_b, parts_b) in bodies.iter().skip(i + 1) {
            // Nearly every pair is apart: their boxes say so before anything else is asked.
            let apart = (0..2).any(|k| box_a.0[k] > box_b.1[k] || box_b.0[k] > box_a.1[k])
                || box_a.2.0 > box_b.2.1
                || box_b.2.0 > box_a.2.1;
            if apart || !compared(kind_a, kind_b) {
                continue;
            }
            // Bodies that never stand in the model together share nothing: one demolished
            // before the other is built, or one in a design option that is not shown.
            let stand = spatial::get(snapshot, *a)
                .zip(spatial::get(snapshot, *b))
                .is_some_and(|(x, y)| together(snapshot, &x, &y));
            if !stand {
                continue;
            }
            // A record without an effect (a body that cannot give way) hides nothing.
            let join = joins.iter().find(|j| j.is_of(*a, *b));
            let settled = match cuts.iter().find(|c| c.is_of(*a, *b)) {
                Some(cut) => cut_applies(snapshot, cut),
                None => join.is_some_and(|j| is_active(snapshot, j)),
            } && taken_out(snapshot, *a, *b)
                && taken_out(snapshot, *b, *a);
            if settled {
                continue;
            }
            let (volume, plan, z) = shared_roughly((*a, parts_a), (*b, parts_b));
            // A body that stands wholly in an opening of a wall shares nothing with the wall.
            let in_opening = [(*kind_a, *a), (*kind_b, *b)]
                .iter()
                .any(|(kind, id)| *kind == WALL && opening_holds(snapshot, *id, &plan, z));
            if volume > OVERLAP_VOLUME && !in_opening {
                out.push(Overlap {
                    first: (*a).min(*b),
                    second: (*a).max(*b),
                    volume,
                    plan,
                    z,
                    left: join.is_some_and(|j| j.state == State::Leave),
                });
            }
        }
    }
    out
}

/// Whether one opening of the wall `wall` (a door, a window, an opening) holds the space with
/// the plan outlines `plan` over the heights `z`: along the wall, straight or curved, and in
/// height.
fn opening_holds(snapshot: &Snapshot, wall: ObjectId, plan: &[Vec<P>], z: (f64, f64)) -> bool {
    const NEAR: f64 = 1.0e-6;
    let Some(object) = spatial::get(snapshot, wall) else {
        return false;
    };
    let (Some(own), Some((base, _))) = (
        Wall::from_values(&object.values),
        wall_heights(snapshot, &object),
    ) else {
        return false;
    };
    if own.length() <= NEAR || plan.is_empty() {
        return false;
    }
    // Where each point of the shared space lies along the baseline.
    let (from, to) = plan
        .iter()
        .flatten()
        .map(|p| own.nearest(*p).1)
        .fold((f64::MAX, f64::MIN), |(lo, hi), t| (lo.min(t), hi.max(t)));
    crate::insert::openings_of(snapshot, wall).iter().any(|o| {
        let (start, end) = o.extent();
        start <= from + NEAR
            && end >= to - NEAR
            && base + o.sill <= z.0 + NEAR
            && base + o.top() >= z.1 - NEAR
    })
}

fn find_overlaps(snapshot: &Snapshot) -> Vec<Overlap> {
    measured_all(snapshot, marks(snapshot).iter())
}

/// The pairs of `marks` that share space by their exact bodies, measured.
fn measured_all<'a>(snapshot: &Snapshot, marks: impl Iterator<Item = &'a Overlap>) -> Vec<Overlap> {
    // A body stands in several pairs, and several elements ask about it: its exact body is
    // made once for the snapshot.
    let made = crate::made::Made::of(snapshot);
    let exact = |id: ObjectId| {
        crate::made::once(&made.spaces, id, || {
            let object = spatial::get(snapshot, id);
            std::sync::Arc::new(object.map_or_else(Vec::new, |o| spaces(snapshot, &o)))
        })
    };
    marks
        .filter_map(|mark| measured(mark, &exact(mark.first), &exact(mark.second)))
        .collect()
}

/// What two bodies share, with the exact bodies it was measured for.
type Shared = (Vec<Space>, Vec<Space>, (f64, Vec<Vec<P>>, (f64, f64)));

/// What the pairs of bodies share, kept from one revision to the next: a pair is measured
/// again only when the exact body of one of the two is another than before. The overlaps of
/// a document are asked for at every revision, and nearly all of its pairs are the same then.
static SHARED: std::sync::Mutex<Option<std::collections::HashMap<(ObjectId, ObjectId), Shared>>> =
    std::sync::Mutex::new(None);
/// The most pairs kept; the store starts anew beyond.
const SHARED_PAIRS: usize = 16_384;

/// `mark` measured by the exact bodies `first` and `second` of its two: the prisms ignore the
/// openings of a wall and the holes of a slab. None when the bodies share nothing.
fn measured(mark: &Overlap, first: &[Space], second: &[Space]) -> Option<Overlap> {
    let pair = (mark.first, mark.second);
    let kept = SHARED.lock().ok().and_then(|store| {
        let (a, b, shared) = store.as_ref()?.get(&pair)?;
        (a == first && b == second).then(|| shared.clone())
    });
    let (volume, plan, z) = kept.unwrap_or_else(|| {
        let shared = shared_exactly(first, second);
        if let Ok(mut store) = SHARED.lock() {
            let store = store.get_or_insert_with(std::collections::HashMap::new);
            if store.len() >= SHARED_PAIRS {
                store.clear();
            }
            store.insert(pair, (first.to_vec(), second.to_vec(), shared.clone()));
        }
        shared
    });
    (volume > OVERLAP_VOLUME).then(|| Overlap {
        volume,
        plan,
        z,
        ..mark.clone()
    })
}

/// The elements whose derived bodies change when the objects `changed` do: the partners of a
/// changed body, and both bodies of a changed join or cut record.
#[must_use]
pub fn affected(snapshot: &Snapshot, changed: &[ObjectId]) -> Vec<ObjectId> {
    let mut out = Vec::new();
    let mut add = |id: ObjectId| {
        if !out.contains(&id) {
            out.push(id);
        }
    };
    for join in joins(snapshot) {
        if changed.contains(&join.id) {
            add(join.first);
            add(join.second);
        }
        for id in changed {
            if let Some(partner) = join.partner(*id) {
                add(partner);
            }
        }
    }
    for cut in cuts(snapshot) {
        if changed.contains(&cut.id) || changed.contains(&cut.cutter) {
            add(cut.target);
        }
    }
    out
}

/// The name of the kind of field `at` of a body record, for messages; unused kinds are skipped.
#[must_use]
pub fn name_of(snapshot: &Snapshot, id: ObjectId) -> String {
    spatial::get(snapshot, id)
        .and_then(|o| types::text(&o.values, 0).map(str::to_owned))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use arc_base::id::Identifier;

    #[test]
    fn a_record_of_one_body_with_itself_is_no_record() {
        let id = ObjectId::from_u128;
        let record = |values| {
            Object::new(
                id(9),
                arc_doc::SchemaVersion { major: 1, minor: 0 },
                arc_doc::Header::default(),
                values,
            )
        };
        let join = |a, b| record(Join::values(id(a), id(b), State::Joined, Through::Auto));
        assert!(Join::of(&join(1, 2)).is_some());
        assert!(Join::of(&join(1, 1)).is_none());
        let cut = |a, b| record(Cut::values(id(a), id(b)));
        assert!(Cut::of(&cut(1, 2)).is_some());
        assert!(Cut::of(&cut(2, 2)).is_none());
    }
}
