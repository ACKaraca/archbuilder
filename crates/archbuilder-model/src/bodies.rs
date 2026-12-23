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
    /// The join of a record; `None` when a body is missing.
    #[must_use]
    pub fn of(object: &Object) -> Option<Self> {
        Some(Self {
            id: object.id,
            first: reference(&object.values, body_join::FIRST)?,
            second: reference(&object.values, body_join::SECOND)?,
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
    /// The cut of a record; `None` when a body is missing.
    #[must_use]
    pub fn of(object: &Object) -> Option<Self> {
        Some(Self {
            id: object.id,
            target: reference(&object.values, body_cut::TARGET)?,
            cutter: reference(&object.values, body_cut::CUTTER)?,
        })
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

/// The join records of the document.
#[must_use]
pub fn joins(snapshot: &Snapshot) -> Vec<Join> {
    spatial::objects(snapshot, BODY_JOIN)
        .iter()
        .filter_map(|o| Join::of(o))
        .collect()
}

/// The cut records of the document.
#[must_use]
pub fn cuts(snapshot: &Snapshot) -> Vec<Cut> {
    spatial::objects(snapshot, BODY_CUT)
        .iter()
        .filter_map(|o| Cut::of(o))
        .collect()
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
            let body = structural::plain_body(snapshot, object)?;
            Some(
                body.outlines
                    .into_iter()
                    .map(|outline| Prism { outline, z: body.z })
                    .collect(),
            )
        }
        FLOOR => {
            let derived = crate::floor::Derived::of(snapshot, object)?;
            let outline = derived.boundary.loops.first()?.clone();
            Some(vec![Prism {
                outline,
                z: derived.z_range(),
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

/// The region of a plan outline.
#[must_use]
pub fn region(outline: &[P]) -> Option<Region> {
    crate::floor::Boundary::polygons(vec![outline.to_vec()])
        .region()
        .ok()
}

fn area(region: &Region) -> f64 {
    region.measure(&Tolerance::DEFAULT).map_or(0.0, |m| m.area)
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

/// Whether the two bodies of `join` are joined and touch: a join of bodies apart sleeps.
#[must_use]
pub fn is_active(snapshot: &Snapshot, join: &Join) -> bool {
    join.state == State::Joined
        && spatial::get(snapshot, join.first)
            .and_then(|o| prisms(snapshot, &o))
            .zip(spatial::get(snapshot, join.second).and_then(|o| prisms(snapshot, &o)))
            .is_some_and(|(a, b)| touch(&a, &b))
}

/// Space that another body takes from an element.
#[derive(Debug, Clone, PartialEq)]
pub struct Taker {
    /// The body that takes the space.
    pub by: ObjectId,
    /// The space.
    pub prism: Prism,
    /// Whether a cut takes it: then it goes whatever the layers are.
    pub cut: bool,
    /// Whether the taker wins against a layer of its own function (structure): it runs through.
    pub through: bool,
}

impl Taker {
    /// Whether the taker takes its space from a layer whose function has the priority `rank`
    /// (0 is structure; lower is stronger). A taker is structure.
    #[must_use]
    pub fn takes_from(&self, rank: u8) -> bool {
        self.cut || rank > 0 || self.through
    }
}

/// What takes space from the element `id`: its cutters, and the bodies it is joined to and
/// touches. Empty for an element without such records, which costs one look at the two lists.
#[must_use]
pub fn takers(snapshot: &Snapshot, id: ObjectId) -> Vec<Taker> {
    let (joins, cuts) = (joins(snapshot), cuts(snapshot));
    if joins.is_empty() && cuts.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut add = |by: ObjectId, cut: bool, through: bool| {
        let Some(object) = spatial::get(snapshot, by) else {
            return;
        };
        // Of a wall only the core takes space from another body; a cutter takes all of itself.
        for prism in prisms_of(snapshot, &object, !cut).unwrap_or_default() {
            out.push(Taker {
                by,
                prism,
                cut,
                through,
            });
        }
    };
    for cut in cuts.iter().filter(|c| c.target == id) {
        add(cut.cutter, true, true);
    }
    for join in &joins {
        let Some(partner) = join.partner(id) else {
            continue;
        };
        if is_active(snapshot, join) {
            add(partner, false, runs_through(snapshot, join) == partner);
        }
    }
    out
}

/// `region` over the heights `z0` to `z1` without the space of `taker`: the part outside its plan
/// keeps the heights, the part inside keeps what lies below it and above it.
#[must_use]
pub fn without(region: Region, z0: f64, z1: f64, taker: &Prism) -> Vec<(Region, f64, f64)> {
    let (zb, zt) = taker.z;
    if z1 <= zb + 1.0e-9 || z0 >= zt - 1.0e-9 {
        return vec![(region, z0, z1)];
    }
    let Some(space) = self::region(&taker.outline) else {
        return vec![(region, z0, z1)];
    };
    let go = |op| {
        arc_geom::boolean(&region, &space, op, &Tolerance::DEFAULT, &Limits::DEFAULT)
            .ok()
            .flatten()
            .filter(|r| area(r) > 1.0e-9)
    };
    let Some(inside) = go(BooleanOp::Intersection) else {
        return vec![(region, z0, z1)];
    };
    let mut out = Vec::new();
    if let Some(outside) = go(BooleanOp::Difference) {
        out.push((outside, z0, z1));
    }
    out.push((inside.clone(), z0, z1.min(zb)));
    out.push((inside, z0.max(zt), z1));
    out.into_iter().filter(|(_, a, b)| b - a > 1.0e-6).collect()
}

/// Two bodies that share space without a record that joins them, cuts one by the other or
/// leaves them apart.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Overlap {
    /// The first body, the smaller identifier.
    pub first: ObjectId,
    /// The second body.
    pub second: ObjectId,
    /// The volume they share, in cubic meters: it is counted in both.
    pub volume: f64,
}

/// Whether two kinds are compared for overlaps. Walls with walls and floors are cleaned by the
/// wall joins and the slab cleanup, a beam is cut back at its columns, and slabs lie on slabs.
fn compared(a: &str, b: &str) -> bool {
    !matches!(
        (a, b),
        (WALL, WALL | FLOOR) | (FLOOR, WALL | FLOOR) | (BEAM, COLUMN) | (COLUMN, BEAM)
    )
}

/// The overlaps of the document: the pairs of bodies that share more than [`OVERLAP_DEPTH`] of
/// height and [`OVERLAP_VOLUME`], and have no record for the pair (a join, joined or left, or a
/// cut either way). Their quantities are not reduced: the shared volume is counted in both.
#[must_use]
pub fn overlaps(snapshot: &Snapshot) -> Vec<Overlap> {
    let (joins, cuts) = (joins(snapshot), cuts(snapshot));
    let mut bodies: Vec<(ObjectId, String, Vec<Prism>)> = Vec::new();
    // The kinds that stand in other bodies come first, so the list is cut where it matters least.
    for kind in [COLUMN, BEAM, WALL, FLOOR] {
        for object in spatial::objects(snapshot, kind) {
            if bodies.len() >= MAX_COMPARED {
                break;
            }
            if let Some(parts) = prisms(snapshot, &object) {
                bodies.push((object.id, kind.to_owned(), parts));
            }
        }
    }
    let mut out = Vec::new();
    for (i, (a, kind_a, parts_a)) in bodies.iter().enumerate() {
        // Only pairs with a column or a beam are compared: the first of the pair is one.
        if kind_a != COLUMN && kind_a != BEAM {
            break;
        }
        for (b, kind_b, parts_b) in bodies.iter().skip(i + 1) {
            if !compared(kind_a, kind_b)
                || joins.iter().any(|j| j.is_of(*a, *b))
                || cuts.iter().any(|c| {
                    (c.target == *a && c.cutter == *b) || (c.target == *b && c.cutter == *a)
                })
            {
                continue;
            }
            let (volume, depth) = shared(parts_a, parts_b);
            if volume > OVERLAP_VOLUME && depth > OVERLAP_DEPTH {
                out.push(Overlap {
                    first: (*a).min(*b),
                    second: (*a).max(*b),
                    volume,
                });
            }
        }
    }
    out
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
