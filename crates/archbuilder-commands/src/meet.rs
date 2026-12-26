//! Walls that meet: one plan for dragging a wall end, moving walls as a whole and typing a length.
//!
//! [`plan`] is a function of a snapshot and a [`Request`]. It returns the new geometry of every
//! wall that changes, the corners that open or close and the hosted doors and windows that shift,
//! or the reason why the result is impossible ([`Impossible`]). The commands
//! (`archbuilder.wall.move_end`, `archbuilder.wall.set_length`, `archbuilder.wall.set_arc`,
//! `archbuilder.modify.move`, `rotate` and `mirror`) and the on-canvas preview call the same
//! function, checks included: the plan writes its result to a transaction that is thrown away and
//! runs the rules a command runs, so a plan that is returned is a command that succeeds.
//!
//! The words (see `docs/product/editing-behavior.md`, section 3.1): a *peer* is a wall whose end
//! shares a corner with an end of a held wall, a *collinear peer* one that runs on in the same
//! line, a *rider* a wall whose end rests on the body of a held wall, and a *carrier* a wall on
//! whose body an end of a held wall rests. They are found on the true baseline of a curved wall.
//!
//! | Gesture | Peer | Collinear peer | Rider | Carrier |
//! |---|---|---|---|---|
//! | end drag | stays | stays; dragging into it is refused | follows by length, or stays when its foot is past the new extent | never changes |
//! | end drag, toggled | shifts parallel to itself to the new corner; its far corners follow by length | the shared point slides | as above | as above |
//! | whole move | follows by length | stays | follows by length | never changes; the held end slides along it |
//! | whole move, toggled | unchanged | unchanged | unchanged | unchanged |
//! | typed length | stays | stays | as end drag | never changes |
//!
//! A wall that is not held never turns: it only gets longer or shorter along its own line, to keep
//! a corner that existed before. Pinned and curved walls that are not held never change. Ends with
//! a disallowed join, walls of other storeys and walls of other phases are never neighbors. A whole
//! move of one straight wall that has a neighbor is locked to the normal of the wall.

use std::collections::BTreeSet;

use arc_base::id::Identifier;
use arc_base::{Error, ObjectId, SessionId, TransactionId};
use arc_doc::{FieldPath, Snapshot, Txn, TxnLimits, TxnMeta, Value};
use archbuilder_model::join::{self, JOIN_TOLERANCE};
use archbuilder_model::transform::Xform;
use archbuilder_model::types::{self, WALL};
use archbuilder_model::wall::{JoinStyle, Wall};
use archbuilder_model::{phase, spatial};

use crate::error::codes;
use crate::modify::{moved_wall, shifted_inserts, start_shift};

/// The most walls one plan holds, and the most walls of a storey it looks at.
pub const MAX_WALLS: usize = crate::modify::MAX_OBJECTS;

/// How far past its own length a wall may be stretched to keep a corner, as a multiple of its
/// length; a corner farther away opens.
const MAX_STRETCH: f64 = 100.0;

/// An end that would move less than this stays where it is, in meters.
const UNMOVED: f64 = 1.0e-9;

type P = [f64; 2];

/// What is done to the held walls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Gesture {
    /// One end (0 the start, 1 the end) of the first held wall goes to a point; the ends of the
    /// other held walls at the same corner go with it. The end of a curved wall slides along its
    /// circle toward the point.
    End {
        /// The end that moves.
        end: usize,
        /// Where it goes.
        to: P,
    },
    /// The held walls move as a whole.
    Move(Xform),
    /// The length of the first held wall is set, along its line or its circle.
    Length {
        /// The end that stays (0 the start, 1 the end); see [`fixed_end`].
        fixed: usize,
        /// The new length along the baseline, in meters.
        length: f64,
    },
    /// The radius of the first held wall, a curved one, is set: both ends stay and the arc keeps
    /// its side. The walls standing on it follow along their own lines, or their corner opens;
    /// its doors and windows keep their place (the nearest point of the new arc).
    Radius(f64),
    /// The bulge of the first held wall is set (0 makes it straight), as [`Gesture::Radius`] sets
    /// a radius.
    Bulge(f64),
}

/// The input of [`plan`].
#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    /// The elements that are dragged or whose value is typed. The plan is about the walls among
    /// them; other elements only make the move one of several held elements, which is not locked.
    /// An end drag and a typed length need a wall first.
    pub held: &'a [ObjectId],
    /// What is done to them.
    pub gesture: Gesture,
    /// The attachment toggle: in an end drag the corner is taken along, in a whole move the
    /// neighbors are left. A typed length does not read it.
    pub toggled: bool,
}

/// A door, window or opening whose place along its wall is rewritten so that it stays where it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hosted {
    /// The door, window or opening.
    pub insert: ObjectId,
    /// The distance it stores after the gesture.
    pub distance: f64,
    /// The hand it takes under a reflection.
    pub hand: Option<u32>,
}

/// One wall that changes.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    /// The wall.
    pub wall: ObjectId,
    /// Whether it is one of the held walls; else it follows.
    pub held: bool,
    /// The wall before the gesture.
    pub old: Wall,
    /// The wall after it.
    pub new: Wall,
    /// Its doors, windows and openings whose stored place changes.
    pub hosted: Vec<Hosted>,
    /// How far the start of the wall moved along the wall itself: what its doors, windows and
    /// the regions of its faces give up to stay where they are. Zero for a wall that moves as a
    /// whole.
    pub shift: f64,
    /// Whether a reflection stores the wall end for end.
    pub reversed: bool,
}

/// Why a wall that is not held does not change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// It is pinned.
    Pinned,
    /// Its baseline is an arc.
    Curved,
}

/// A corner that the gesture opens or closes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Corner {
    /// Where: the corner before the gesture when it opens, after it when it closes.
    pub at: P,
    /// The two walls of the corner.
    pub walls: [ObjectId; 2],
    /// Whether it opens; else it closes.
    pub opens: bool,
    /// When it opens with a wall that never changes: why that wall stayed.
    pub kept: Option<Kept>,
}

/// The result of a gesture.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plan {
    /// The walls that change, the held ones first. Empty when the gesture changes nothing.
    pub changes: Vec<Change>,
    /// The corners that open or close.
    pub corners: Vec<Corner>,
    /// The displacement a whole move by a translation really makes (see `locked`).
    pub offset: Option<P>,
    /// Whether the move was locked to the normal of the held wall.
    pub locked: bool,
    /// The wall ends that kept their corner by following along their own line or by sliding
    /// along a carrier.
    pub kept: usize,
    /// Doors and windows that now open into another wall, as `[door or window, wall]`: said,
    /// not refused.
    pub meets: Vec<[String; 2]>,
}

impl Plan {
    /// The walls that are not held and change.
    #[must_use]
    pub fn follows(&self) -> usize {
        self.changes.iter().filter(|c| !c.held).count()
    }

    /// The corners that open.
    #[must_use]
    pub fn opens(&self) -> usize {
        self.corners.iter().filter(|c| c.opens).count()
    }

    /// The corners that close.
    #[must_use]
    pub fn closes(&self) -> usize {
        self.corners.len() - self.opens()
    }
}

/// Why a gesture has no result.
#[derive(Debug)]
pub enum Impossible {
    /// A held wall, or a door or window that would have to shift, is pinned.
    Pinned {
        /// Its name.
        name: String,
    },
    /// A wall would be left without a length, or turned end for end.
    TooShort {
        /// The wall.
        wall: ObjectId,
        /// Its name.
        name: String,
    },
    /// A held wall would lie on top of the wall that runs on in its line.
    Overlap {
        /// The name of the held wall.
        name: String,
        /// The wall it would cover.
        other: ObjectId,
        /// The name of that wall.
        other_name: String,
    },
    /// A door, window or opening would no longer fit in its wall.
    Cut {
        /// The name of the door, window or opening.
        name: String,
        /// The name of its wall.
        wall: String,
        /// The refusal of the fit rule, which tells the range the opening must lie in; a command
        /// returns this one.
        rule: Option<Box<Error>>,
    },
    /// The angle of a curved wall would leave the range its end can be slid or typed to
    /// ([`archbuilder_model::wall::SWEEP_RANGE`]).
    Sweep,
    /// Another rule of the model refuses the result.
    Rule(Error),
}

impl Impossible {
    /// The error a command returns for this reason; its message is the one line shown at the
    /// pointer.
    #[must_use]
    pub fn error(&self) -> Error {
        use archbuilder_model::error::codes as model;
        match self {
            Self::Pinned { name } => Error::new(model::PINNED).with_arg("name", name.clone()),
            Self::TooShort { name, .. } => {
                Error::new(model::WALL_TOO_SHORT).with_arg("name", name.clone())
            }
            Self::Overlap {
                name, other_name, ..
            } => Error::new(codes::WOULD_OVERLAP)
                .with_arg("name", name.clone())
                .with_arg("other", other_name.clone()),
            Self::Cut { name, wall, .. } => Error::new(codes::WOULD_CUT)
                .with_arg("name", name.clone())
                .with_arg("wall", wall.clone()),
            Self::Sweep => Error::new(codes::ARC_SWEEP),
            Self::Rule(error) => {
                // An error is not copied: the same code, message and arguments again.
                let again = Error::new(arc_base::ErrorCode {
                    code: error.code(),
                    category: error.category(),
                    message_id: error.message_id(),
                });
                let again = error
                    .arguments()
                    .iter()
                    .fold(again, |e, (k, v)| e.with_arg(k, v.clone()));
                error
                    .details()
                    .iter()
                    .fold(again, |e, (k, v)| e.with_detail(k, v.clone()))
            }
        }
    }

    /// The reason a rule's refusal stands for.
    pub(crate) fn of(error: Error) -> Self {
        use archbuilder_model::error::codes as model;
        let arg = |k: &str| match error.arguments().get(k) {
            Some(arc_base::error::Value::Text(t)) => t.clone(),
            _ => String::new(),
        };
        let code = error.code();
        if code == model::PINNED.code {
            Self::Pinned { name: arg("name") }
        } else if code == model::INSERT_OUTSIDE.code {
            Self::Cut {
                name: arg("name"),
                wall: arg("wall"),
                rule: Some(Box::new(error)),
            }
        } else {
            Self::Rule(error)
        }
    }
}

impl From<Impossible> for Error {
    fn from(reason: Impossible) -> Self {
        match reason {
            Impossible::Rule(error) => error,
            Impossible::Cut {
                rule: Some(error), ..
            } => *error,
            other => other.error(),
        }
    }
}

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn gap(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
/// The unit direction of the chord of `wall`; `None` when its ends coincide.
fn unit(wall: &Wall) -> Option<P> {
    let d = sub(wall.end, wall.start);
    let l = d[0].hypot(d[1]);
    (l > 0.0 && l.is_finite()).then(|| [d[0] / l, d[1] / l])
}
fn end_of(wall: &Wall, end: usize) -> P {
    if end == 0 { wall.start } else { wall.end }
}
fn with_end(wall: &Wall, end: usize, to: P) -> Wall {
    if end == 0 {
        Wall { start: to, ..*wall }
    } else {
        Wall { end: to, ..*wall }
    }
}
fn style_of(wall: &Wall, end: usize) -> JoinStyle {
    if end == 0 {
        wall.start_join
    } else {
        wall.end_join
    }
}
/// Whether a wall has no usable length (a length that is no number counts).
fn too_short(wall: &Wall) -> bool {
    let length = wall.length();
    length.is_nan() || length < types::MIN_WALL_LENGTH
}
/// Whether an end takes part in corners.
fn joins(wall: &Wall, end: usize) -> bool {
    style_of(wall, end) != JoinStyle::Disallowed
}
/// Whether `p` lies on the baseline of `body` between its ends, not at one of them.
fn on_body(body: &Wall, p: P) -> bool {
    join::baseline_distance(body, p) <= JOIN_TOLERANCE
        && gap(p, body.start) > JOIN_TOLERANCE
        && gap(p, body.end) > JOIN_TOLERANCE
}

/// Whether two straight walls lie on one line and share a stretch of it.
fn overlap(a: &Wall, b: &Wall) -> bool {
    let (Some(u), false, false) = (unit(a), a.is_arc(), b.is_arc()) else {
        return false;
    };
    let across = |q: P| {
        let r = sub(q, a.start);
        (u[0] * r[1] - u[1] * r[0]).abs()
    };
    if across(b.start) > JOIN_TOLERANCE || across(b.end) > JOIN_TOLERANCE {
        return false;
    }
    let (s, e) = (dot(sub(b.start, a.start), u), dot(sub(b.end, a.start), u));
    s.max(e).min(a.chord()) - s.min(e).max(0.0) > JOIN_TOLERANCE
}

/// How far a follower's end may go on the wall it follows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// Anywhere on its line: the corner of two ends, which both go there.
    Line,
    /// Only between its ends: the foot of a rider.
    Body,
}

/// The straight wall `cur` (which was `old`) with end `k` moved along its own line to `target`;
/// `None` when the lines do not meet there or the corner is too far. The wall may come out
/// turned round or without a length while its other end has yet to follow: that is tested when
/// everything has moved ([`Scene::finish`]).
fn follow(old: &Wall, cur: &Wall, k: usize, target: &Wall, reach: Reach) -> Option<Wall> {
    let point = end_of(cur, k);
    let q = join::baseline_hits(target, cur.start, sub(cur.end, cur.start))
        .into_iter()
        .min_by(|a, b| gap(*a, point).total_cmp(&gap(*b, point)))?;
    if gap(q, point) > MAX_STRETCH * old.length()
        || (reach == Reach::Body && join::baseline_distance(target, q) > JOIN_TOLERANCE)
    {
        return None;
    }
    // A foot that stays where it is leaves the wall as it is, to the last digit.
    if gap(q, point) <= UNMOVED {
        return Some(*cur);
    }
    Some(with_end(cur, k, q))
}

/// An end that meets a wall: the wall of the end, which end, the wall it meets and the point.
type Met = (usize, usize, usize, P);

/// One wall of the storeys the gesture works in.
struct Item {
    id: ObjectId,
    storey: Option<ObjectId>,
    phases: (Option<ObjectId>, Option<ObjectId>),
    old: Wall,
    new: Wall,
    /// Held, or a peer taken along with the dragged corner: it leads and never follows.
    led: bool,
    held: bool,
    kept: Option<Kept>,
    /// How far the start moved along the baseline, when it is not read from `old` and `new`.
    shift: Option<f64>,
    /// Left out as a follower: following would turn it end for end or leave it without a
    /// length, so it stays and no leading wall goes to a corner with it.
    out: bool,
}

impl Item {
    /// Whether the two walls can be neighbors: one storey, one phase.
    fn akin(&self, other: &Self) -> bool {
        self.storey == other.storey && self.phases == other.phases
    }

    /// Whether the wall may follow a held wall.
    fn free(&self) -> bool {
        !self.led && self.kept.is_none() && !self.out
    }
}

struct Scene {
    items: Vec<Item>,
    /// The indexes of the held walls, in the order of the request.
    held: Vec<usize>,
    /// The ends of followers that are placed: `(item, end)`.
    claimed: BTreeSet<(usize, usize)>,
    /// The ends of leading walls that went to a corner: `(item, end)`.
    cornered: BTreeSet<(usize, usize)>,
    /// The ends of leading walls that slid along a carrier.
    slid: usize,
    /// A leading wall that the corners it keeps would turn end for end.
    turned: Option<usize>,
}

fn name_of(snapshot: &Snapshot, id: ObjectId) -> String {
    spatial::get(snapshot, id)
        .and_then(|o| types::text(&o.values, 0).map(str::to_owned))
        .unwrap_or_default()
}

impl Item {
    fn of(snapshot: &Snapshot, object: &arc_doc::Object, held: bool) -> Option<Self> {
        let old = Wall::from_values(&object.values)?;
        Some(Self {
            id: object.id,
            storey: object.header.owner,
            phases: phase::own(snapshot, object),
            old,
            new: old,
            led: held,
            held,
            kept: if types::is_pinned(WALL, &object.values) {
                Some(Kept::Pinned)
            } else if old.is_arc() {
                Some(Kept::Curved)
            } else {
                None
            },
            shift: None,
            out: false,
        })
    }

    /// Whether the wall follows and comes out turned end for end or without a length.
    fn spoiled(&self) -> bool {
        !self.held
            && !self.led
            && !self.new.is_arc()
            && self.old != self.new
            && (too_short(&self.new)
                || dot(
                    sub(self.new.end, self.new.start),
                    sub(self.old.end, self.old.start),
                ) <= 0.0)
    }
}

impl Scene {
    /// The walls among `held` and the other walls of their storeys. A held wall that is pinned
    /// is refused unless `pinned` allows it.
    fn load(snapshot: &Snapshot, held: &[ObjectId], pinned: bool) -> Result<Self, Impossible> {
        if held.len() > MAX_WALLS {
            return Err(Impossible::Rule(crate::modify::invalid()));
        }
        let mut wanted = BTreeSet::new();
        let mut storeys = BTreeSet::new();
        let mut items = Vec::new();
        for id in held {
            if spatial::type_of(snapshot, *id).as_deref() != Some(WALL) || !wanted.insert(*id) {
                continue;
            }
            let item = spatial::get(snapshot, *id)
                .and_then(|o| Item::of(snapshot, &o, true))
                .ok_or_else(|| Impossible::Rule(Error::new(codes::KIND_MISMATCH)))?;
            if item.kept == Some(Kept::Pinned) && !pinned {
                return Err(Impossible::Pinned {
                    name: name_of(snapshot, *id),
                });
            }
            storeys.extend(item.storey);
            items.push(item);
        }
        let count = items.len();
        for storey in storeys {
            for object in spatial::walls(snapshot, storey).iter().take(MAX_WALLS) {
                if !wanted.contains(&object.id) {
                    items.extend(Item::of(snapshot, object, false));
                }
            }
        }
        Ok(Self {
            items,
            held: (0..count).collect(),
            claimed: BTreeSet::new(),
            cornered: BTreeSet::new(),
            slid: 0,
            turned: None,
        })
    }

    /// Whether the held wall `i` has a peer, a rider or a carrier that locks its move. A wall that
    /// runs along it (one embedded in the other) is none: the held wall slides along it.
    fn has_neighbor(&self, i: usize) -> bool {
        let own = &self.items[i];
        let along = |other: &Wall| {
            unit(&own.old)
                .zip(unit(other))
                .is_some_and(|(a, b)| (a[0] * b[1] - a[1] * b[0]).abs() < 1e-9)
        };
        self.items.iter().enumerate().any(|(j, other)| {
            if j == i || other.held || !own.akin(other) {
                return false;
            }
            let (a, b) = (&own.old, &other.old);
            let peer = (0..2).any(|e| {
                joins(a, e)
                    && (0..2)
                        .any(|k| joins(b, k) && gap(end_of(a, e), end_of(b, k)) <= JOIN_TOLERANCE)
            });
            peer || (!along(b)
                && (0..2).any(|e| {
                    (joins(a, e) && on_body(b, end_of(a, e)))
                        || (joins(b, e) && on_body(a, end_of(b, e)))
                }))
        })
    }

    /// The leading wall `i`, settled at `new`, with each end that rested on a carrier slid along
    /// it; the carrier never changes. See [`Scene::settle`] for `placed` and `reflects`.
    fn slide(
        &mut self,
        i: usize,
        old: &Wall,
        mut new: Wall,
        placed: Option<usize>,
        reflects: bool,
    ) -> Wall {
        let after = |e: usize| if reflects { 1 - e } else { e };
        for e in 0..2 {
            let t = after(e);
            if placed == Some(t)
                || !joins(old, e)
                || new.is_arc()
                || self.cornered.contains(&(i, t))
            {
                continue;
            }
            let point = end_of(old, e);
            let at = end_of(&new, t);
            // Where two carriers cross at the point, the end takes the one it slides least
            // along (then the lower point), whichever was made first.
            let slid = self
                .items
                .iter()
                .enumerate()
                .filter(|(j, other)| {
                    *j != i
                        && !other.led
                        && other.akin(&self.items[i])
                        && on_body(&other.old, point)
                })
                .filter_map(|(_, carrier)| {
                    join::baseline_hits(&carrier.new, new.start, sub(new.end, new.start))
                        .into_iter()
                        .min_by(|a, b| gap(*a, at).total_cmp(&gap(*b, at)))
                        // Only as far as the carrier reaches: past its end the corner opens.
                        .filter(|q| {
                            gap(*q, at) <= MAX_STRETCH * new.length()
                                && join::baseline_distance(&carrier.new, *q) <= JOIN_TOLERANCE
                        })
                })
                .min_by(|a, b| {
                    gap(*a, at)
                        .total_cmp(&gap(*b, at))
                        .then(a[0].total_cmp(&b[0]))
                        .then(a[1].total_cmp(&b[1]))
                })
                .map(|q| with_end(&new, t, q))
                .filter(|c| {
                    c.length() >= types::MIN_WALL_LENGTH
                        && dot(sub(c.end, c.start), sub(new.end, new.start)) > 0.0
                });
            if let Some(slid) = slid {
                new = slid;
                self.cornered.insert((i, t));
                self.slid += 1;
            }
        }
        new
    }

    /// Settles the leading wall `i` at `rigid`, where the motion alone puts it: the free walls
    /// whose ends met it follow by length and its own ends go to the corners they keep, an end
    /// that rested on a carrier slides along it, and its riders follow. `placed` is an end that
    /// stands where it must and takes no part; `reflects` says that the motion swapped the ends.
    fn settle(&mut self, i: usize, rigid: Wall, placed: Option<usize>, reflects: bool) {
        let old = self.items[i].old;
        let mut new = rigid;
        let after = |e: usize| if reflects { 1 - e } else { e };
        // The corners of two ends. The followers of one corner are read together, so the result
        // does not depend on the order of the walls; both ends are settled before any of them
        // follows, so that none comes to stand past an end that the other corner moves.
        let mut corners: Vec<Vec<(usize, usize)>> = Vec::new();
        for e in 0..2 {
            let t = after(e);
            if placed == Some(t) || !joins(&old, e) {
                continue;
            }
            let point = end_of(&old, e);
            // Leading walls that share the corner stay together: the corner goes where they go.
            let rigid_node = new.is_arc()
                || self.items.iter().enumerate().any(|(m, other)| {
                    m != i
                        && other.led
                        && other.akin(&self.items[i])
                        && (0..2).any(|k| {
                            joins(&other.old, k)
                                && gap(end_of(&other.old, k), point) <= JOIN_TOLERANCE
                        })
                });
            let peers: Vec<(usize, usize)> = (0..self.items.len())
                .filter(|j| *j != i && self.items[*j].free() && self.items[*j].akin(&self.items[i]))
                .flat_map(|j| [(j, 0), (j, 1)])
                .filter(|(j, k)| {
                    let other = &self.items[*j];
                    joins(&other.old, *k)
                        && !self.claimed.contains(&(*j, *k))
                        && gap(end_of(&other.old, *k), point) <= JOIN_TOLERANCE
                })
                .collect();
            if !rigid_node {
                // The end goes to the corner farthest outward along the wall; the other peers
                // then stand on its body.
                let outward = |q: P| {
                    let along = dot(sub(q, new.start), sub(new.end, new.start));
                    if t == 1 { along } else { -along }
                };
                let corner = peers
                    .iter()
                    .filter_map(|(j, k)| {
                        let other = &self.items[*j];
                        follow(&other.old, &other.new, *k, &new, Reach::Line)
                            .map(|moved| end_of(&moved, *k))
                    })
                    .max_by(|a, b| outward(*a).total_cmp(&outward(*b)));
                if let Some(corner) = corner {
                    new = with_end(&new, t, corner);
                    self.cornered.insert((i, t));
                }
            }
            corners.push(peers);
        }
        let new = self.slide(i, &old, new, placed, reflects);
        for (j, k) in corners.into_iter().flatten() {
            let other = &self.items[j];
            if let Some(moved) = follow(&other.old, &other.new, k, &new, Reach::Body) {
                self.items[j].new = moved;
                self.claimed.insert((j, k));
            }
        }
        // The riders: their feet follow as far as the wall now reaches.
        for j in 0..self.items.len() {
            if j == i || !self.items[j].free() || !self.items[j].akin(&self.items[i]) {
                continue;
            }
            for k in 0..2 {
                let other = &self.items[j];
                if !joins(&other.old, k)
                    || self.claimed.contains(&(j, k))
                    || !on_body(&old, end_of(&other.old, k))
                {
                    continue;
                }
                if let Some(moved) = follow(&other.old, &other.new, k, &new, Reach::Body) {
                    self.items[j].new = moved;
                    self.claimed.insert((j, k));
                }
            }
        }
        // The corners must not turn a straight wall end for end, or leave it without a length.
        if !new.is_arc()
            && (too_short(&new) || dot(sub(new.end, new.start), sub(rigid.end, rigid.start)) <= 0.0)
        {
            self.turned.get_or_insert(i);
        }
        self.items[i].new = new;
    }

    /// Moves end `end` of the first held wall toward `to`, or to the place `exact` gives it; the
    /// ends of the other held walls at that corner go with it.
    fn drag_end(
        &mut self,
        snapshot: &Snapshot,
        end: usize,
        to: P,
        exact: Option<Wall>,
        take_along: bool,
    ) -> Result<(), Impossible> {
        let first = self.held[0];
        let own = self.items[first].old;
        let at = end_of(&own, end);
        // The ends of the other held walls at that corner.
        let with: Vec<(usize, usize)> = self.held[1..]
            .iter()
            .filter(|&&h| joins(&own, end) && self.items[h].akin(&self.items[first]))
            .filter_map(|&h| {
                let other = &self.items[h].old;
                (0..2)
                    .find(|k| joins(other, *k) && gap(end_of(other, *k), at) <= JOIN_TOLERANCE)
                    .map(|k| (h, k))
            })
            .collect();
        // The end of a curved wall stays on its circle, so a curved wall among the held ones
        // says where the corner goes: the others follow it there.
        let curved = with.iter().find(|(h, _)| self.items[*h].old.is_arc());
        let moved = match (exact, curved) {
            (Some(wall), _) => wall,
            (None, _) if own.is_arc() => own.end_slid(end, to).ok_or(Impossible::Sweep)?,
            (None, Some(&(h, k))) => {
                let slid = self.items[h].old.end_slid(k, to).ok_or(Impossible::Sweep)?;
                with_end(&own, end, end_of(&slid, k))
            }
            (None, None) => with_end(&own, end, to),
        };
        let target = end_of(&moved, end);
        // An end dragged to where it is changes nothing, to the last digit.
        if exact.is_none() && gap(target, at) <= UNMOVED {
            return Ok(());
        }
        // The ends that move: the first held wall's, and those of the other held walls there.
        let mut moving = vec![(first, end, moved)];
        for (h, k) in with {
            let item = &self.items[h];
            let wall = if item.old.is_arc() {
                item.old.end_slid(k, target).ok_or(Impossible::Sweep)?
            } else {
                with_end(&item.old, k, target)
            };
            // Two curved walls end on different circles: the corner cannot go with both.
            if gap(end_of(&wall, k), target) > JOIN_TOLERANCE {
                return Err(Impossible::Rule(
                    Error::new(codes::CORNER_APART)
                        .with_arg("name", name_of(snapshot, self.items[first].id))
                        .with_arg("other", name_of(snapshot, item.id)),
                ));
            }
            moving.push((h, k, wall));
        }
        // The peers of the corner, before anything moves.
        let peers: Vec<(usize, usize)> = if take_along && joins(&own, end) {
            (0..self.items.len())
                .filter(|j| self.items[*j].free() && self.items[*j].akin(&self.items[first]))
                .flat_map(|j| [(j, 0), (j, 1)])
                .filter(|(j, k)| {
                    let other = &self.items[*j].old;
                    joins(other, *k) && gap(end_of(other, *k), at) <= JOIN_TOLERANCE
                })
                .collect()
        } else {
            Vec::new()
        };
        for (j, _) in &peers {
            self.items[*j].led = true;
        }
        for (h, k, wall) in moving {
            let old = self.items[h].old;
            if too_short(&wall) {
                return Err(Impossible::TooShort {
                    wall: self.items[h].id,
                    name: name_of(snapshot, self.items[h].id),
                });
            }
            // A door keeps its distance from the end that stays.
            self.items[h].shift = Some(if k == 0 {
                old.length() - wall.length()
            } else {
                0.0
            });
            self.settle_riders(h, wall);
        }
        for (j, k) in peers {
            let old = self.items[j].old;
            let Some(u) = unit(&old) else { continue };
            let delta = sub(target, end_of(&old, k));
            let along = dot(delta, u);
            let across = [delta[0] - u[0] * along, delta[1] - u[1] * along];
            let shifted = Wall {
                start: [old.start[0] + across[0], old.start[1] + across[1]],
                end: [old.end[0] + across[0], old.end[1] + across[1]],
                ..old
            };
            let rigid = with_end(&shifted, k, target);
            if rigid.length() < types::MIN_WALL_LENGTH
                || dot(sub(rigid.end, rigid.start), sub(old.end, old.start)) <= 0.0
            {
                return Err(Impossible::TooShort {
                    wall: self.items[j].id,
                    name: name_of(snapshot, self.items[j].id),
                });
            }
            self.settle(j, rigid, Some(k), false);
        }
        Ok(())
    }

    /// Puts the held wall `i` at `new` and lets its riders follow; nothing else changes.
    fn settle_riders(&mut self, i: usize, new: Wall) {
        // Both ends are placed: no corner follows and no end slides.
        let old = self.items[i].old;
        self.items[i].new = new;
        for j in 0..self.items.len() {
            if j == i || !self.items[j].free() || !self.items[j].akin(&self.items[i]) {
                continue;
            }
            for k in 0..2 {
                let other = &self.items[j];
                if joins(&other.old, k)
                    && !self.claimed.contains(&(j, k))
                    && on_body(&old, end_of(&other.old, k))
                    && let Some(moved) = follow(&other.old, &other.new, k, &new, Reach::Body)
                {
                    self.items[j].new = moved;
                    self.claimed.insert((j, k));
                }
            }
        }
    }

    /// Moves the held walls by `xf`; returns the translation really made and whether it was
    /// locked to the normal of the one held wall.
    fn move_whole(&mut self, xf: &Xform, leave: bool, alone: bool) -> (Option<P>, bool) {
        let mut xf = *xf;
        let mut locked = false;
        if let (Xform::Translate(d), [only], false, true) = (xf, self.held.as_slice(), leave, alone)
        {
            let own = self.items[*only].old;
            if let (Some(u), false, true) = (unit(&own), own.is_arc(), self.has_neighbor(*only)) {
                let across = d[0] * -u[1] + d[1] * u[0];
                xf = Xform::Translate([-u[1] * across, u[0] * across]);
                locked = true;
            }
        }
        // A held wall that rests on a wall that does not lead settles last: the wall it rests on
        // may follow another held wall first, and the foot slides along it as it then is. So
        // the result does not depend on the order in which the walls were selected.
        let rests = |h: &usize| {
            let own = &self.items[*h];
            (0..2).any(|e| {
                joins(&own.old, e)
                    && self.items.iter().enumerate().any(|(j, other)| {
                        j != *h
                            && !other.led
                            && own.akin(other)
                            && on_body(&other.old, end_of(&own.old, e))
                    })
            })
        };
        let mut order = self.held.clone();
        order.sort_by_key(rests);
        for h in order {
            let old = self.items[h].old;
            let rigid = moved_wall(&old, &xf);
            if leave {
                self.items[h].new = rigid;
            } else {
                self.settle(h, rigid, None, xf.reflects());
            }
            // A start that slid along a neighbor moves the doors of the wall with it.
            self.items[h].shift = Some(start_shift(&rigid, &self.items[h].new));
        }
        let offset = match xf {
            Xform::Translate(d) => Some(d),
            _ => None,
        };
        (offset, locked)
    }

    /// The corners of the changed walls with their geometry after the gesture (`new`) or before
    /// it: `(wall, end, other wall, point)`.
    fn corners(&self, new: bool, reflects: bool) -> Vec<(usize, usize, usize, P)> {
        let of = |item: &Item| if new { item.new } else { item.old };
        // A reflection stores a held wall with its ends swapped: its end is named as it was.
        let named = |item: &Item, e: usize| {
            if new && reflects && item.held {
                1 - e
            } else {
                e
            }
        };
        let met = |a: &Wall, e: usize, b: &Wall| {
            let p = end_of(a, e);
            joins(a, e)
                && ((0..2).any(|k| joins(b, k) && gap(p, end_of(b, k)) <= JOIN_TOLERANCE)
                    || on_body(b, p))
        };
        let changed = |item: &Item| item.old != item.new;
        let mut out = Vec::new();
        for (i, a) in self.items.iter().enumerate().filter(|(_, a)| changed(a)) {
            let wa = of(a);
            for (j, b) in self.items.iter().enumerate() {
                if i == j || apart(&wa, if new { &b.new } else { &b.old }) || !a.akin(b) {
                    continue;
                }
                let wb = of(b);
                for e in 0..2 {
                    if met(&wa, e, &wb) {
                        out.push((i, named(a, e), j, end_of(&wa, e)));
                    }
                    // The ends of a changed wall are read when its own turn comes.
                    if !changed(b) && met(&wb, e, &wa) {
                        out.push((j, named(b, e), i, end_of(&wb, e)));
                    }
                }
            }
        }
        out
    }

    /// The corners that open or close.
    fn turned_corners(&self, reflects: bool) -> Vec<Corner> {
        let (before, after) = (self.corners(false, reflects), self.corners(true, reflects));
        let mut out: Vec<Corner> = Vec::new();
        let mut note = |c: &Met, opens: bool| {
            let (a, b) = (&self.items[c.0], &self.items[c.2]);
            let walls = [a.id.min(b.id), a.id.max(b.id)];
            // The two ends of one corner are one corner.
            if out
                .iter()
                .any(|o| o.walls == walls && o.opens == opens && gap(o.at, c.3) <= JOIN_TOLERANCE)
            {
                return;
            }
            let kept = [a, b]
                .iter()
                .filter(|w| !w.held)
                .find_map(|w| w.kept)
                .filter(|_| opens);
            out.push(Corner {
                at: c.3,
                walls,
                opens,
                kept,
            });
        };
        // A corner opens when an end meets none of the walls it met, and closes when an end
        // meets a wall and met none of those it meets now. An end that still meets one of its
        // walls (a peer that now stands on the body of the held wall, a corner of three that is
        // now the corner of two) opened nothing; an end that leaves one wall for another opens
        // the one corner and closes the other.
        let end = |c: &Met| (c.0, c.1);
        let stays = |c: &Met, then: &[Met]| then.iter().any(|d| end(d) == end(c) && d.2 == c.2);
        // Of the walls an end met at one point, the held one names the corner: the others
        // there were at the same corner and are not named again.
        let lost = |from: &[Met], to: &[Met]| {
            let at_end = |c: &Met, ask: &dyn Fn(&Met) -> bool| {
                from.iter().any(|d| end(d) == end(c) && ask(d))
            };
            from.iter()
                .filter(|c| !at_end(c, &|d| stays(d, to)))
                .filter(|c| self.items[c.2].held || !at_end(c, &|d| self.items[d.2].held))
                .copied()
                .collect::<Vec<_>>()
        };
        for c in lost(&before, &after) {
            note(&c, true);
        }
        for c in lost(&after, &before) {
            note(&c, false);
        }
        out
    }

    /// The refusal of a held wall that would come to lie on the wall that ran on in its line.
    fn covered(&self, snapshot: &Snapshot) -> Option<Impossible> {
        for &h in &self.held {
            let own = &self.items[h];
            if own.old == own.new {
                continue;
            }
            let covered = self.items.iter().enumerate().find(|(k, other)| {
                *k != h
                    && own.akin(other)
                    && (0..2).any(|e| {
                        joins(&own.old, e)
                            && (0..2).any(|k| {
                                joins(&other.old, k)
                                    && gap(end_of(&own.old, e), end_of(&other.old, k))
                                        <= JOIN_TOLERANCE
                            })
                    })
                    && !overlap(&own.old, &other.old)
                    && overlap(&own.new, &other.new)
            });
            if let Some((_, other)) = covered {
                return Some(Impossible::Overlap {
                    name: name_of(snapshot, own.id),
                    other: other.id,
                    other_name: name_of(snapshot, other.id),
                });
            }
        }
        None
    }

    /// The checks and the result.
    fn finish(
        mut self,
        snapshot: &Snapshot,
        xf: Option<&Xform>,
        checked: bool,
        placed: Vec<Hosted>,
    ) -> Result<Plan, Impossible> {
        let reflect = xf.filter(|x| x.reflects());
        // A wall that follows and would be turned end for end, or left without a length, stays
        // as it was and its corners open. This is asked when both its ends have followed, so
        // the answer does not depend on which followed first.
        for j in 0..self.items.len() {
            if self.items[j].spoiled() {
                self.items[j].new = self.items[j].old;
                self.claimed.retain(|(wall, _)| *wall != j);
            }
        }
        if let Some(item) = self.turned.map(|i| &self.items[i]) {
            return Err(Impossible::TooShort {
                wall: item.id,
                name: name_of(snapshot, item.id),
            });
        }
        if let Some(covered) = self.covered(snapshot) {
            return Err(covered);
        }
        let mut changes = Vec::new();
        for item in &self.items {
            if item.old == item.new {
                continue;
            }
            if too_short(&item.new) {
                return Err(Impossible::TooShort {
                    wall: item.id,
                    name: name_of(snapshot, item.id),
                });
            }
            let shift = item
                .shift
                .unwrap_or_else(|| start_shift(&item.old, &item.new));
            let turned = reflect.filter(|_| item.held);
            let hosted = if item.held && !placed.is_empty() {
                placed.clone()
            } else if shift == 0.0 && turned.is_none() {
                Vec::new()
            } else {
                // A reflection measures from the other end of the wall as it was.
                let reference = if turned.is_some() {
                    &item.old
                } else {
                    &item.new
                };
                shifted_inserts(snapshot, item.id, reference, shift, turned)
                    .map_err(Impossible::of)?
                    .into_iter()
                    .map(|(insert, distance, hand)| Hosted {
                        insert,
                        distance,
                        // A bare opening has no hand.
                        hand: turned
                            .filter(|_| {
                                spatial::type_of(snapshot, insert).as_deref()
                                    != Some(types::WALL_OPENING)
                            })
                            .map(|_| hand),
                    })
                    .collect()
            };
            changes.push(Change {
                wall: item.id,
                held: item.held,
                old: item.old,
                new: item.new,
                hosted,
                shift,
                reversed: turned.is_some(),
            });
        }
        changes.sort_by_key(|c| !c.held);
        let meets = if checked {
            rules(snapshot, &changes).map_err(Impossible::of)?
        } else {
            Vec::new()
        };
        Ok(Plan {
            corners: self.turned_corners(reflect.is_some()),
            changes,
            offset: None,
            locked: false,
            // A foot that stayed where it was followed nothing.
            kept: self.slid
                + self
                    .claimed
                    .iter()
                    .filter(|(j, k)| {
                        let item = &self.items[*j];
                        gap(end_of(&item.old, *k), end_of(&item.new, *k)) > 0.0
                    })
                    .count(),
            meets,
        })
    }
}

/// Writes the changes of a plan to a transaction.
///
/// # Errors
/// The errors of the transaction.
pub fn write(txn: &mut Txn, changes: &[Change]) -> arc_base::Result<()> {
    for change in changes {
        let (old, new) = (&change.old, &change.new);
        for (field, before, after) in [
            ("start_x", old.start[0], new.start[0]),
            ("start_y", old.start[1], new.start[1]),
            ("end_x", old.end[0], new.end[0]),
            ("end_y", old.end[1], new.end[1]),
        ] {
            if before.to_bits() != after.to_bits() {
                txn.modify(
                    change.wall,
                    FieldPath::new(field),
                    Some(types::length(after)),
                )?;
            }
        }
        if old.bulge.to_bits() != new.bulge.to_bits() {
            txn.modify(
                change.wall,
                FieldPath::new("bulge"),
                (new.bulge != 0.0).then_some(Value::F64(new.bulge)),
            )?;
        }
        if old.location != new.location {
            txn.modify(
                change.wall,
                FieldPath::new("location_line"),
                Some(Value::Enum(new.location.code())),
            )?;
        }
        for (field, before, after) in [
            ("start_join", old.start_join, new.start_join),
            ("end_join", old.end_join, new.end_join),
        ] {
            if before != after {
                txn.modify(
                    change.wall,
                    FieldPath::new(field),
                    Some(Value::Enum(after.code())),
                )?;
            }
        }
        // The regions of the faces keep their place, as the doors and windows do.
        let reversed = change.reversed.then(|| old.length());
        crate::face::keep_place(txn, change.wall, change.shift, reversed)?;
        for hosted in &change.hosted {
            txn.modify(
                hosted.insert,
                FieldPath::new("distance"),
                Some(types::length(hosted.distance)),
            )?;
            if let Some(hand) = hosted.hand {
                txn.modify(
                    hosted.insert,
                    FieldPath::new("hand"),
                    Some(Value::Enum(hand)),
                )?;
            }
        }
    }
    Ok(())
}

/// Runs the rules a command runs on `changes`, in a transaction that is thrown away.
pub(crate) fn rules(snapshot: &Snapshot, changes: &[Change]) -> arc_base::Result<Vec<[String; 2]>> {
    if changes.is_empty() {
        return Ok(Vec::new());
    }
    let meta = TxnMeta::new(TransactionId::from_u128(0), SessionId::from_u128(0));
    let mut txn = Txn::new(snapshot, meta, TxnLimits::default());
    write(&mut txn, changes)?;
    if let Some(error) =
        archbuilder_model::group::direct_member_edits(txn.base(), txn.snapshot(), txn.touched())
            .into_iter()
            .next()
    {
        return Err(error);
    }
    let meets = crate::modify::rules_of(&txn)?;
    // The stages of a commit (field bounds, references, the validators of the types), into a
    // cell that is thrown away.
    let cell = arc_doc::SnapshotCell::new(snapshot.clone());
    let limits = arc_base::Limits::DEFAULT;
    arc_doc::commit(txn, &arc_doc::CommitHooks::new(&cell, &limits))?;
    Ok(meets)
}

/// Whether the baselines of two walls are too far apart to meet: their boxes in plan, with the
/// arc of a curved one, do not come within the join tolerance. Cheap, and true of nearly every
/// pair of walls of a storey.
fn apart(a: &Wall, b: &Wall) -> bool {
    let reach = |w: &Wall, k: usize| {
        // An arc lies within its sagitta of its chord.
        let pad = w.bulge.abs() * w.chord() / 2.0 + JOIN_TOLERANCE;
        (
            w.start[k].min(w.end[k]) - pad,
            w.start[k].max(w.end[k]) + pad,
        )
    };
    (0..2).any(|k| {
        let ((alo, ahi), (blo, bhi)) = (reach(a, k), reach(b, k));
        alo > bhi || blo > ahi
    })
}

/// The result of a gesture on the held walls, or why it is impossible. The commands and the
/// preview on the canvas both call this; see the module notes for what each neighbor does.
///
/// # Errors
/// [`Impossible`]: a held wall is pinned, a wall would be left without a length, a held wall
/// would cover the wall that ran on in its line, a door or window would be cut, the angle of a
/// curved wall would leave its range, or another rule of the model refuses.
pub fn plan(snapshot: &Snapshot, request: &Request<'_>) -> Result<Plan, Impossible> {
    plan_with(snapshot, request, true, false)
}

/// [`plan`]; with `checked` false the rules of the model are left to the caller, who runs them on
/// its own transaction once everything else it moves is written. `others` says that more is held
/// than `request.held` names.
pub(crate) fn plan_with(
    snapshot: &Snapshot,
    request: &Request<'_>,
    checked: bool,
    others: bool,
) -> Result<Plan, Impossible> {
    // A wall that would follow and come out turned end for end, or without a length, stays as
    // it is. A leading wall must then not have gone to a corner with it either, so the plan is
    // made again without that wall as a follower, until a round names no wall that is new (a
    // wall left out may still change by another way, and is then put back at the end). Each
    // round but the last adds a wall to the set, so there are no more rounds than walls.
    let mut left_out: BTreeSet<ObjectId> = BTreeSet::new();
    loop {
        let (scene, rest) = moved(snapshot, request, others, &left_out)?;
        let before = left_out.len();
        left_out.extend(scene.items.iter().filter(|i| i.spoiled()).map(|i| i.id));
        if left_out.len() == before {
            return rest.finish(scene, snapshot, checked);
        }
    }
}

/// What a gesture leaves beside the scene.
#[derive(Default)]
struct Rest {
    offset: Option<P>,
    locked: bool,
    motion: Option<Xform>,
    /// The doors and windows of the held wall, when the gesture places them itself.
    placed: Vec<Hosted>,
}

impl Rest {
    fn finish(self, scene: Scene, snapshot: &Snapshot, checked: bool) -> Result<Plan, Impossible> {
        if scene.held.is_empty() {
            return Ok(Plan::default());
        }
        let mut plan = scene.finish(snapshot, self.motion.as_ref(), checked, self.placed)?;
        plan.offset = self.offset;
        plan.locked = self.locked;
        Ok(plan)
    }
}

/// The wall `own` with the radius or the bulge of `gesture`, between the same ends.
fn curved(own: Wall, gesture: Gesture) -> Result<Wall, Impossible> {
    Ok(match gesture {
        Gesture::Bulge(bulge) if !bulge.is_finite() => {
            return Err(Impossible::Rule(crate::modify::invalid()));
        }
        Gesture::Bulge(bulge) if bulge.abs() < archbuilder_model::floor::MIN_BULGE => {
            Wall { bulge: 0.0, ..own }
        }
        Gesture::Bulge(bulge) => Wall { bulge, ..own },
        Gesture::Radius(_) if own.arc().is_none() => {
            return Err(Impossible::Rule(Error::new(codes::NOT_AN_ARC)));
        }
        // A radius so large that the wall would be stored straight is refused, too.
        Gesture::Radius(radius) => own
            .with_radius(radius)
            .filter(|w| w.is_arc())
            .ok_or_else(|| Impossible::Rule(Error::new(codes::ARC_RADIUS)))?,
        _ => own,
    })
}

/// The scene of `request` after its gesture, with the walls `left_out` not following.
fn moved(
    snapshot: &Snapshot,
    request: &Request<'_>,
    others: bool,
    left_out: &BTreeSet<ObjectId>,
) -> Result<(Scene, Rest), Impossible> {
    let mut scene = Scene::load(snapshot, request.held, false)?;
    for item in &mut scene.items {
        item.out = left_out.contains(&item.id);
    }
    // An end drag and a typed length are about the first held element, which must be a wall.
    let first = |scene: &Scene| {
        scene
            .items
            .first()
            .filter(|item| item.held && request.held.first() == Some(&item.id))
            .map(|item| item.old)
            .ok_or_else(|| Impossible::Rule(Error::new(codes::KIND_MISMATCH)))
    };
    let mut rest = Rest::default();
    match request.gesture {
        Gesture::End { end, to } => {
            first(&scene)?;
            if end > 1 || !to.iter().all(|v| v.is_finite()) {
                return Err(Impossible::Rule(crate::modify::invalid()));
            }
            scene.drag_end(snapshot, end, to, None, request.toggled)?;
        }
        Gesture::Length { fixed, length } => {
            let own = first(&scene)?;
            if fixed > 1 || !length.is_finite() {
                return Err(Impossible::Rule(crate::modify::invalid()));
            }
            if length < types::MIN_WALL_LENGTH {
                return Err(Impossible::TooShort {
                    wall: request.held[0],
                    name: name_of(snapshot, request.held[0]),
                });
            }
            let exact = match (own.arc(), unit(&own)) {
                (Some(a), _) => own
                    .with_sweep(fixed, length / a.radius)
                    .ok_or(Impossible::Sweep)?,
                (None, Some(u)) => {
                    let s = if fixed == 0 { length } else { -length };
                    let from = end_of(&own, fixed);
                    with_end(&own, 1 - fixed, [from[0] + u[0] * s, from[1] + u[1] * s])
                }
                (None, None) => return Err(Impossible::Rule(Error::new(codes::KIND_MISMATCH))),
            };
            let to = end_of(&exact, 1 - fixed);
            scene.drag_end(snapshot, 1 - fixed, to, Some(exact), false)?;
        }
        Gesture::Radius(_) | Gesture::Bulge(_) => {
            let own = first(&scene)?;
            let curved = curved(own, request.gesture)?;
            if curved.sweep().abs() > archbuilder_model::wall::SWEEP_RANGE.1 {
                return Err(Impossible::Sweep);
            }
            rest.placed = archbuilder_model::insert::hosted(snapshot, request.held[0])
                .iter()
                .map(|(object, item)| Hosted {
                    insert: object.id,
                    distance: archbuilder_model::insert::Insert::stored_distance(
                        snapshot,
                        object,
                        curved.distance_of(own.point_at(item.distance)),
                    ),
                    hand: None,
                })
                .collect();
            let h = scene.held[0];
            scene.items[h].shift = Some(0.0);
            scene.settle_riders(h, curved);
        }
        Gesture::Move(xf) => {
            if !xf.is_finite() {
                return Err(Impossible::Rule(crate::modify::invalid()));
            }
            if scene.held.is_empty() {
                return Ok((scene, rest));
            }
            // A door or window whose wall is held goes with it and is no element of its own
            // here, and an element named twice is one.
            let distinct: BTreeSet<ObjectId> = request.held.iter().copied().collect();
            let own = distinct
                .iter()
                .filter(|id| {
                    !spatial::get(snapshot, **id)
                        .and_then(|o| o.header.owner)
                        .is_some_and(|host| {
                            distinct.contains(&host)
                                && spatial::type_of(snapshot, host).as_deref() == Some(WALL)
                        })
                })
                .count();
            let alone = own == 1 && !others;
            (rest.offset, rest.locked) = scene.move_whole(&xf, request.toggled, alone);
            rest.motion = Some(xf);
        }
    }
    Ok((scene, rest))
}

/// What decides which end stays when a length is typed; see [`fixed_end`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FixedHint {
    /// The end whose handle was dragged or clicked: the other end stays.
    pub handle: Option<usize>,
    /// The end whose pin mark was clicked: it stays.
    pub pin: Option<usize>,
    /// The point of the click that selected the wall: the end farther from it stays.
    pub click: Option<P>,
}

/// The end of `wall` that stays when its length is typed (0 the start, 1 the end). The first
/// match wins: the end opposite the dragged or clicked handle; the end whose pin mark was
/// clicked; the joined end when only one is joined; the end farther from the click that selected
/// the wall; the start. `None` when `wall` is no wall.
#[must_use]
pub fn fixed_end(snapshot: &Snapshot, wall: ObjectId, hint: &FixedHint) -> Option<usize> {
    if let Some(end) = hint.handle {
        return Some(1 - end.min(1));
    }
    if let Some(end) = hint.pin {
        return Some(end.min(1));
    }
    let scene = Scene::load(snapshot, &[wall], true).ok()?;
    if scene.held.is_empty() {
        return None;
    }
    let own = &scene.items[0];
    let joined = |e: usize| {
        let p = end_of(&own.old, e);
        joins(&own.old, e)
            && scene.items.iter().skip(1).any(|other| {
                own.akin(other)
                    && ((0..2).any(|k| {
                        joins(&other.old, k) && gap(p, end_of(&other.old, k)) <= JOIN_TOLERANCE
                    }) || on_body(&other.old, p))
            })
    };
    match (joined(0), joined(1), hint.click) {
        (true, false, _) => Some(0),
        (false, true, _) => Some(1),
        (_, _, Some(c)) => Some(usize::from(gap(c, own.old.end) > gap(c, own.old.start))),
        _ => Some(0),
    }
}

/// Where a wall may be split and what a split there leaves; see [`split_plan`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SplitPlan {
    /// The distance of the cut from the start of the wall, along its baseline.
    pub at: f64,
    /// The lengths of the two pieces.
    pub lengths: [f64; 2],
    /// The point of the cut.
    pub point: P,
}

/// What splitting `wall` at the distance `at` from its start (with a gap of `gap` between the
/// pieces) leaves, or why it is refused: too close to an end ([`Impossible::TooShort`]) or inside
/// a door, window or opening ([`Impossible::Cut`]). The split command and its marker on the canvas
/// both ask this.
///
/// # Errors
/// See above; [`Impossible::Rule`] when `wall` is no wall.
pub fn split_plan(
    snapshot: &Snapshot,
    wall: ObjectId,
    at: f64,
    gap: f64,
) -> Result<SplitPlan, Impossible> {
    let own = spatial::get(snapshot, wall)
        .filter(|_| spatial::type_of(snapshot, wall).as_deref() == Some(WALL))
        .and_then(|o| Wall::from_values(&o.values))
        .ok_or_else(|| Impossible::Rule(Error::new(codes::KIND_MISMATCH)))?;
    let length = own.length();
    let (low, high) = (at - gap / 2.0, at + gap / 2.0);
    if !(low >= types::MIN_WALL_LENGTH && length - high >= types::MIN_WALL_LENGTH) {
        return Err(Impossible::TooShort {
            wall,
            name: name_of(snapshot, wall),
        });
    }
    // The same room an opening needs at a wall's end (the fit rule's side clearance).
    let clear = archbuilder_model::insert::SIDE_CLEARANCE;
    if let Some((object, _)) = archbuilder_model::insert::hosted(snapshot, wall)
        .iter()
        .find(|(_, item)| {
            let (from, to) = item.extent();
            to + clear > low && from - clear < high
        })
    {
        return Err(Impossible::Cut {
            name: types::text(&object.values, 0)
                .unwrap_or_default()
                .to_owned(),
            wall: name_of(snapshot, wall),
            rule: None,
        });
    }
    Ok(SplitPlan {
        at,
        lengths: [low, length - high],
        point: own.point_at(at),
    })
}
