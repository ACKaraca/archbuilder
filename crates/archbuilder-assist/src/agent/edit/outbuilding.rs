//! What is built onto or beside a house: garage, carport, terrace, veranda, pool and garden walls.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::ObjectId;
use arc_doc::Snapshot;
use archbuilder_model::element_type::{self, TypeKind};
use archbuilder_model::family::loaded::Component;
use archbuilder_model::floor::{self, Floor};
use archbuilder_model::insert;
use archbuilder_model::names::fold;
use archbuilder_model::plan::SITE_VIEW;
use archbuilder_model::roof::Roof;
use archbuilder_model::view::{self, PlanView};
use archbuilder_model::wall::Wall;
use archbuilder_model::{annotation, crop, spatial, types, view_settings};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::furnish::Contents;
use super::furnish::footprint;
use super::layout::{Edge, Layout, P, Side, bounds, dot, inside, plus};
use super::roof::{footprints, strip};
use super::{id_of, ids, openings, plot, round, uses};
use crate::agent::Answer;
use crate::agent::query::stored_fields;
use crate::agent::tools::{Toolbox, read, tool};
use crate::catalog::Catalog;
use crate::complete::site::{self, Rect};
use crate::docs::CHAINS;
use crate::geom::meters;
use crate::outside::{self, Kind, Outbuilding, floor_outline};
use crate::plan::Use;
use crate::provider::Tool;
use crate::rules::Rules;

/// The thickness of a wall in the garden.
const WALL: f64 = 0.2;
/// The paved edge around a pool, and its depth.
const COPING: f64 = 0.6;
const POOL_DEPTH: f64 = 1.5;
/// How far paving lies under the ground floor.
const GROUND: f64 = 0.02;
/// The way from a garage to a street that is not known.
const DRIVE: f64 = 5.5;
/// The width a car takes on a way.
const TRACK: f64 = 1.9;
/// The gate left where nothing leads through a wall around the plot.
const GATE: f64 = 3.0;
/// The widest gate, the narrowest one a car drives through, and the widest with one leaf.
const GATES: [f64; 3] = [6.0, 2.2, 1.3];
/// The gate of a forecourt that is wider than any gate.
const WIDE_GATE: f64 = 5.0;
/// The frame of a gate: its posts, and what is above it.
const POST: f64 = 0.06;
const RAIL: f64 = 0.02;
/// The greatest distance between two posts.
const POSTS: f64 = 4.0;
/// The places a refusal names.
const NEXT: usize = 3;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddOutbuilding {
    /// What to build.
    kind: Kind,
    /// The side of the house it is on: `north`, `south`, `east` or `west`; the best one when
    /// absent. A `boundary_wall` stands on that side of the plot, on all sides when absent.
    #[serde(default)]
    side: Option<Side>,
    /// Only for a terrace or a veranda: the room it is in front of, by number, name or identifier;
    /// the living room when absent.
    #[serde(default)]
    room: Option<String>,
    /// In meters. Garage and carport: the side with the entry for the car. Terrace and veranda:
    /// along the house. Pool: the shorter side of the water. The usual size that fits when absent.
    #[serde(default)]
    width: Option<f64>,
    /// In meters. Garage and carport: the way the car drives in. Terrace and veranda: out from the
    /// house. Pool: the longer side of the water. Garden wall: its length.
    #[serde(default)]
    length: Option<f64>,
    /// The height of the walls or posts in meters; 2.5 for a roof, 1.8 for a boundary wall and 1.2
    /// for a garden wall when absent.
    #[serde(default)]
    height: Option<f64>,
    /// How many meters it stands away from the house. 0 builds it onto the house, as garage,
    /// carport, terrace and veranda are when absent.
    #[serde(default)]
    distance: Option<f64>,
    /// The building, by name or identifier, when there are several.
    #[serde(default)]
    building: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ChangeOutbuilding {
    /// Which one, by the name that `add_outbuilding` gave it; may be left out when there is one.
    #[serde(default)]
    outbuilding: Option<String>,
    /// Takes it away.
    #[serde(default)]
    remove: bool,
    /// The side of the house it goes to.
    #[serde(default)]
    side: Option<Side>,
    /// The new width in meters, as in `add_outbuilding`.
    #[serde(default)]
    width: Option<f64>,
    /// The new length in meters, as in `add_outbuilding`.
    #[serde(default)]
    length: Option<f64>,
    /// The new height of the walls or posts in meters.
    #[serde(default)]
    height: Option<f64>,
    /// How many meters it stands away from the house from now on; 0 builds it onto the house.
    #[serde(default)]
    distance: Option<f64>,
}

pub(super) fn tools() -> Vec<Tool> {
    vec![
        tool::<AddOutbuilding>(
            "add_outbuilding",
            "Builds something onto or beside the house, complete in one call: a garage or a \
             carport with a driveway to the street, a terrace or a veranda with a door to it, a \
             pool, a garden wall, or a wall around the plot. It finds the place itself, keeps to \
             the plot and clear of paths, parking and entrances, and gives it foundations where \
             the house has them. `kind` alone is enough. A second call builds a second one; what \
             stands is changed with `change_outbuilding`.",
        ),
        tool::<ChangeOutbuilding>(
            "change_outbuilding",
            "Gives a garage, carport, terrace, veranda, pool or wall that `add_outbuilding` made \
             another size, side or distance from the house, or takes it away with everything that \
             belongs to it. What is not given stays as it is. Windows that a garage took the place \
             of come back with `edit_openings` only.",
        ),
    ]
}

/// An outbuilding as it stands, in the sizes of `add_outbuilding`.
pub(in crate::agent) struct Standing {
    pub(in crate::agent) name: String,
    pub(in crate::agent) kind: Kind,
    pub(in crate::agent) side: Option<&'static str>,
    pub(in crate::agent) width: Option<f64>,
    pub(in crate::agent) length: Option<f64>,
    pub(in crate::agent) height: Option<f64>,
    pub(in crate::agent) distance: Option<f64>,
}

/// A piece of an outer wall of a room: the region, its edge and the span on it.
type OuterWall = (usize, Edge, (f64, f64));

/// What is wanted, from a new request or from one that stands.
#[derive(Debug, Clone)]
struct Wish {
    kind: Kind,
    side: Option<Side>,
    room: Option<ObjectId>,
    width: Option<f64>,
    length: Option<f64>,
    height: Option<f64>,
    distance: Option<f64>,
    /// Where the old one stood.
    near: Option<P>,
    name: String,
}

impl Wish {
    fn car(&self) -> bool {
        matches!(self.kind, Kind::Garage | Kind::Carport)
    }

    fn sitting(&self) -> bool {
        matches!(self.kind, Kind::Terrace | Kind::Veranda)
    }

    fn attached(&self) -> bool {
        self.distance
            .map_or(self.car() || self.sitting(), |d| d < 0.01)
    }

    /// The sizes to try, width and length; what was asked for stays.
    fn sizes(&self, room: f64) -> Vec<(f64, f64)> {
        let usual: &[(f64, f64)] = match self.kind {
            Kind::Garage => &[(3.5, 6.0), (3.2, 5.5), (3.0, 5.5), (2.8, 5.2)],
            Kind::Carport => &[(3.5, 5.5), (3.0, 5.5), (2.8, 5.0)],
            Kind::Terrace | Kind::Veranda => &[(5.0, 3.0), (5.0, 2.5), (5.0, 2.0), (3.0, 2.0)],
            Kind::Pool => &[(4.0, 8.0), (3.5, 7.0), (3.0, 6.0), (2.5, 5.0), (2.0, 4.0)],
            Kind::GardenWall | Kind::BoundaryWall => {
                &[(WALL, 8.0), (WALL, 6.0), (WALL, 4.0), (WALL, 2.0)]
            }
        };
        let mut out: Vec<(f64, f64)> = Vec::new();
        for (w, l) in usual {
            let w = if self.sitting() { w.min(room) } else { *w };
            let size = (self.width.unwrap_or(w), self.length.unwrap_or(*l));
            if !out.contains(&size) {
                out.push(size);
            }
        }
        out
    }
}

/// A straight part of the facade in plan, along an axis.
#[derive(Debug, Clone, Copy)]
struct Facade {
    side: Side,
    /// How far out its outer face and the line its wall is drawn on are.
    face: f64,
    line: f64,
    span: (f64, f64),
    /// Where the walls of a garage can join it: the span of the lines of its walls.
    joins: (f64, f64),
}

/// An opening of the house and what it means to its room.
struct Opening {
    id: ObjectId,
    name: String,
    room: String,
    door: bool,
    /// Whether the room has no other window.
    only: bool,
    side: Side,
    at: P,
    half: f64,
}

/// What is there on the ground.
struct Ground {
    storey: ObjectId,
    level: f64,
    height: f64,
    /// The outline of the plot; none in a model without one.
    plot: Option<Vec<P>>,
    house: Vec<Vec<P>>,
    around: Rect,
    facades: Vec<Facade>,
    openings: Vec<Opening>,
    /// What keeps its place, with its name.
    taken: Vec<(String, Vec<P>)>,
    paving: Vec<Vec<P>>,
    /// The paving of the garden, which makes room for what is built: rectangles that cover it.
    laid: Vec<(ObjectId, Vec<Rect>)>,
    bays: Vec<Bay>,
    /// Where the paths to the entrances start.
    doors: Vec<P>,
    /// The garages, and the walls around the plot.
    closed: Vec<Vec<P>>,
    fence: Vec<Vec<P>>,
    plants: Vec<(ObjectId, Vec<P>)>,
    street: P,
    /// The usual distance from the boundary on each side of [`Side::ALL`].
    yards: [f64; 4],
    founded: bool,
}

/// A place for a car in the garden, or a car.
struct Bay {
    id: ObjectId,
    rect: Rect,
    /// Where a car stands before it drives in.
    front: P,
}

/// A place that works.
#[derive(Debug, Clone)]
struct Spot {
    kind: Kind,
    rect: Rect,
    side: Side,
    facade: Option<Facade>,
    drive: Option<Rect>,
    /// The windows it hides, by index.
    hidden: Vec<usize>,
    plants: Vec<ObjectId>,
    /// The parking spaces it takes away, by index, and where the paving goes.
    bays: Vec<usize>,
    cut: Vec<Rect>,
    size: (f64, f64),
    price: f64,
}

/// The coordinate along a facade that looks to `n`.
fn tangent(n: P, p: P) -> f64 {
    if n[0].abs() > 0.5 { p[1] } else { p[0] }
}

/// The rectangle between two distances out and two places along a side.
fn rect(n: P, out: (f64, f64), along: (f64, f64)) -> Option<Rect> {
    let point = |o: f64, t: f64| {
        if n[0].abs() > 0.5 {
            [n[0] * o, t]
        } else {
            [t, n[1] * o]
        }
    };
    Rect::of([point(out.0, along.0), point(out.1, along.1)])
}

/// How far a rectangle reaches in direction `n`, and along it.
fn reach(r: Rect, n: P) -> ((f64, f64), (f64, f64)) {
    let range = |f: &dyn Fn(P) -> f64| {
        let v = r.corners().map(f);
        (
            v.iter().copied().fold(f64::MAX, f64::min),
            v.iter().copied().fold(f64::MIN, f64::max),
        )
    };
    (range(&|p| dot(p, n)), range(&|p| tangent(n, p)))
}

/// Whether a wall stands on the edge of the plot in direction `n`.
fn fences(wall: &[P], plot: Rect, n: P) -> bool {
    Rect::of(wall.iter().copied()).is_some_and(|r| {
        let ((low, high), _) = reach(r, n);
        high - low < 2.0 * WALL && reach(plot, n).0.1 - high < WALL
    })
}

/// Steps from `a` to `b`, both ends included.
fn steps(a: f64, b: f64, every: f64) -> impl Iterator<Item = f64> {
    let first = std::iter::successors(Some(a), move |v| Some(v + every));
    first
        .take_while(move |v| *v < b - 1e-6)
        .chain((b > a - 1e-6).then_some(b))
}

/// Whether a rectangle and a polygon share more than an edge.
fn hits(r: Rect, polygon: &[P]) -> bool {
    let r = r.grown(-0.02);
    if r.x1 <= r.x0 || r.y1 <= r.y0 {
        return false;
    }
    let (low, high) = bounds(polygon);
    if low[0] >= r.x1 || high[0] <= r.x0 || low[1] >= r.y1 || high[1] <= r.y0 {
        return false;
    }
    polygon.iter().any(|p| r.contains(*p))
        || steps(r.x0, r.x1, 0.4).any(|x| steps(r.y0, r.y1, 0.4).any(|y| inside(polygon, [x, y])))
}

/// The side of a rectangle's edge that starts at the corner `k`.
const EDGES: [Side; 4] = [Side::South, Side::East, Side::North, Side::West];

impl Ground {
    /// Whether a body may stand at `body`, built onto `facade` or free, and at what price.
    fn check(
        &self,
        wish: &Wish,
        body: Rect,
        (side, facade): (Side, Option<Facade>),
        size: (f64, f64),
    ) -> Result<Spot, String> {
        if let Some(plot) = &self.plot
            && !body.grown(-0.01).corners().iter().all(|p| inside(plot, *p))
        {
            return Err("the edge of the plot".to_owned());
        }
        if self.house.iter().any(|h| hits(body, h)) {
            return Err("the house".to_owned());
        }
        if let Some((name, _)) = self.taken.iter().find(|(_, t)| hits(body, t)) {
            return Err(name.clone());
        }
        // A garage takes the place of the wall there; anything else stays inside it.
        if wish.kind != Kind::Garage && self.fence.iter().any(|f| hits(body, f)) {
            return Err("the wall around the plot".to_owned());
        }
        let n = side.direction();
        let along = reach(body, n).1;
        let mut hidden = Vec::new();
        for (k, o) in self.openings.iter().enumerate() {
            let there = o.side == side && {
                let t = tangent(n, o.at);
                t + o.half > along.0 && t - o.half < along.1
            };
            let near = facade.is_some_and(|f| (dot(o.at, n) - f.face).abs() < 0.6);
            if wish.kind == Kind::Garage && there && near {
                if o.door {
                    return Err(o.name.clone());
                }
                if o.only {
                    return Err(format!("the only window of {}", o.room));
                }
                hidden.push(k);
            }
        }
        let drive = if wish.car() {
            Some(self.drive(body)?)
        } else {
            None
        };
        let (bays, cut) = self.clear(wish, body, drive)?;
        let plants: Vec<ObjectId> = self
            .plants
            .iter()
            .filter(|(_, p)| hits(body, p) || drive.is_some_and(|d| hits(d, p)))
            .map(|(id, _)| *id)
            .collect();
        #[allow(clippy::cast_precision_loss, reason = "a few windows and plants")]
        let mut price = (hidden.len() * 10 + plants.len() + bays.len() * 3) as f64;
        price += self.paved(body) * 2.0;
        // What stands already keeps its place.
        if wish.near.is_none() {
            price += self
                .short_yards(wish.kind, body)
                .iter()
                .map(|(_, free, usual)| usual - free)
                .sum::<f64>();
        }
        Ok(Spot {
            kind: wish.kind,
            rect: body,
            side,
            facade,
            drive,
            hidden,
            plants,
            bays,
            cut,
            size,
            price,
        })
    }

    /// How much of the paving outside the parking spaces a body takes, in square meters.
    fn paved(&self, body: Rect) -> f64 {
        let over = |r: &Rect| {
            let width = r.x1.min(body.x1) - r.x0.max(body.x0);
            let depth = r.y1.min(body.y1) - r.y0.max(body.y0);
            width.max(0.0) * depth.max(0.0)
        };
        let all: f64 = self.laid.iter().flat_map(|l| &l.1).map(over).sum();
        all - self.bays.iter().map(|b| over(&b.rect)).sum::<f64>()
    }

    /// What makes room for a body: the parking spaces under it, under its drive and those no car
    /// reaches any more, by index, and the rectangles where the paving goes. Paving and cars are
    /// no reason against it, but the entrances keep their path.
    fn clear(
        &self,
        wish: &Wish,
        body: Rect,
        drive: Option<Rect>,
    ) -> Result<(Vec<usize>, Vec<Rect>), String> {
        let ground = body.grown(-0.02);
        let under = |r: Rect| r.overlaps(ground) || drive.is_some_and(|d| d.overlaps(r));
        let over = self.paved(ground) > 0.01;
        if wish.kind == Kind::GardenWall {
            return if over {
                Err("the paving".to_owned())
            } else if self.bays.iter().any(|b| under(b.rect)) {
                Err("a parking space".to_owned())
            } else {
                Ok((Vec::new(), Vec::new()))
            };
        }
        // Over a terrace one walks on.
        let blocks = |p: &P| self.reaches(*p, None) && !self.reaches(*p, Some(body.grown(0.6)));
        if over && !wish.sitting() && self.doors.iter().any(blocks) {
            return Err("the path to the entrance".to_owned());
        }
        let bays: Vec<usize> = (0..self.bays.len())
            .filter(|&k| {
                let b = &self.bays[k];
                let cut = Some(body.grown(TRACK));
                under(b.rect) || over && self.reaches(b.front, None) && !self.reaches(b.front, cut)
            })
            .collect();
        let gone = bays.iter().map(|k| self.bays[*k].rect);
        Ok((bays.clone(), gone.chain([body]).chain(drive).collect()))
    }

    /// Whether paving leads from a place to the street, without what is `cut` out.
    fn reaches(&self, from: P, cut: Option<Rect>) -> bool {
        let mut open: Vec<Rect> = self.laid.iter().flat_map(|l| l.1.clone()).collect();
        let far = |r: Rect| reach(r, self.street).0.1;
        let street = open.iter().copied().map(far).fold(f64::MIN, f64::max);
        if let Some(cut) = cut {
            open = open.into_iter().flat_map(|r| r.without(cut)).collect();
        }
        let (mut there, mut rest): (Vec<_>, Vec<_>) =
            open.into_iter().partition(|r| r.grown(0.05).contains(from));
        while let Some(r) = there.pop() {
            if far(r) > street - 0.05 {
                return true;
            }
            // Side by side, not only corner to corner.
            let beside = |o: &Rect| {
                let width = r.x1.min(o.x1) - r.x0.max(o.x0);
                let depth = r.y1.min(o.y1) - r.y0.max(o.y0);
                width.min(depth) > -1e-3 && width.max(depth) > 0.05
            };
            let (next, others) = rest.into_iter().partition(beside);
            there.extend::<Vec<Rect>>(next);
            rest = others;
        }
        false
    }

    /// The sides on which something with a roof is nearer to the boundary than usual: the distance
    /// there, and the usual one.
    fn short_yards(&self, kind: Kind, body: Rect) -> Vec<(Side, f64, f64)> {
        let roofed = matches!(kind, Kind::Garage | Kind::Carport | Kind::Veranda);
        let Some(plot) = self.plot.as_ref().filter(|_| roofed) else {
            return Vec::new();
        };
        let sides = Side::ALL.into_iter().zip(self.yards);
        sides
            .map(|(s, usual)| (s, plot::free(plot, &body.corners(), s.direction()), usual))
            .filter(|(_, free, usual)| free + 0.005 < *usual)
            .collect()
    }

    /// What opens the wall around the plot on the side `n`: garages that stand there, and the ways
    /// to the street.
    fn crossings(&self, n: P) -> Vec<Rect> {
        let ways = self.paving.iter().filter(|_| dot(n, self.street) > 0.5);
        self.closed
            .iter()
            .chain(ways)
            .flat_map(|p| {
                let far = p.iter().map(|p| dot(*p, n)).fold(f64::MIN, f64::max);
                let near = p.iter().map(|p| dot(*p, n)).fold(f64::MAX, f64::min);
                // One outline can meet the line in several places: a drive and a path.
                let edges = p.iter().zip(p.iter().cycle().skip(1));
                edges
                    .filter(move |(a, b)| dot(**a, n).min(dot(**b, n)) > far - 0.01)
                    .filter_map(move |(a, b)| {
                        let (a, b) = (tangent(n, *a), tangent(n, *b));
                        rect(n, (near, far), (a.min(b), a.max(b)))
                    })
            })
            .collect()
    }

    /// The way from the street side of a garage to the paving that is there, or to the street.
    fn drive(&self, body: Rect) -> Result<Rect, String> {
        let n = self.street;
        let ((_, from), along) = reach(body, n);
        let far = match &self.plot {
            Some(plot) => plot.iter().map(|p| dot(*p, n)).fold(f64::MIN, f64::max),
            None => from + DRIVE,
        };
        // A car needs the middle of the way.
        let middle = f64::midpoint(along.0, along.1);
        let track = (middle - TRACK / 2.0, middle + TRACK / 2.0);
        let mut to = far;
        for o in steps(from, far, 0.1) {
            let line = rect(n, (o, o + 0.1), track).map(|r| r.grown(-0.03));
            let paved = line.is_some_and(|l| {
                [l.corners().to_vec(), vec![l.middle()]]
                    .concat()
                    .iter()
                    .all(|p| {
                        // The garage takes the place of a parking space on the way to it.
                        !self.bays.iter().any(|b| b.rect.contains(*p))
                            && self.paving.iter().any(|q| inside(q, *p))
                    })
            });
            if paved {
                to = o;
                break;
            }
        }
        let way = rect(n, (from, to.max(from)), along).ok_or("the way to the street")?;
        let paving = |name: &str, t: &[P]| self.paving.iter().any(|p| p == t) && !name.is_empty();
        if self.house.iter().any(|h| hits(way, h)) {
            return Err("the house, which is in the way to the street".to_owned());
        }
        match self
            .taken
            .iter()
            .find(|(name, t)| !paving(name, t) && hits(way, t))
        {
            Some((name, _)) => Err(format!("{name}, which is in the way to the street")),
            None => Ok(way),
        }
    }

    /// Where the middle of what is built onto a side should be along it: in front of the garden
    /// door, else of the largest window; a garage as near to the street as the facade goes.
    fn wanted(&self, wish: &Wish, side: Side, span: (f64, f64)) -> f64 {
        let n = side.direction();
        if let Some(p) = wish.near {
            return tangent(n, p);
        }
        if wish.car() && dot(n, self.street).abs() < 0.5 {
            let to = tangent(n, self.street);
            return if to < 0.0 { span.0 } else { span.1 };
        }
        self.openings
            .iter()
            .filter(|o| wish.sitting() && o.side == side)
            .filter(|o| (span.0..=span.1).contains(&tangent(n, o.at)))
            .max_by(|a, b| {
                (a.door, a.half)
                    .partial_cmp(&(b.door, b.half))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map_or(f64::midpoint(span.0, span.1), |o| tangent(n, o.at))
    }

    /// The best place on a side for one size, or what is most in the way there.
    fn place(
        &self,
        wish: &Wish,
        side: Side,
        size: (f64, f64),
        rooms: &[(Side, (f64, f64))],
    ) -> Result<Spot, String> {
        let n = side.direction();
        let (w, l) = size;
        let rim = if wish.kind == Kind::Pool {
            2.0 * COPING
        } else {
            0.0
        };
        let shapes: Vec<(f64, f64)> = match wish.kind {
            Kind::Garage | Kind::Carport if dot(n, self.street).abs() < 0.5 => vec![(l, w)],
            Kind::Pool => vec![(l + rim, w + rim), (w + rim, l + rim)],
            Kind::GardenWall | Kind::BoundaryWall => vec![(l, WALL)],
            _ => vec![(w, l)],
        };
        let mut best: Option<Spot> = None;
        let mut why: BTreeMap<String, usize> = BTreeMap::new();
        let mut look = |body: Option<Rect>, facade: Option<Facade>, off: f64| {
            let Some(body) = body else { return };
            if best.as_ref().is_some_and(|b| off * 0.2 >= b.price) {
                return;
            }
            match self.check(wish, body, (side, facade), size) {
                Ok(mut spot) => {
                    spot.price += off * 0.2;
                    if best.as_ref().is_none_or(|b| spot.price < b.price - 1e-9) {
                        best = Some(spot);
                    }
                }
                Err(reason) => *why.entry(reason).or_insert(0) += 1,
            }
        };
        for (along, out) in shapes {
            if wish.attached() {
                for f in self.facades.iter().filter(|f| f.side == side) {
                    let own: Vec<(f64, f64)> = if wish.sitting() {
                        rooms.iter().filter(|r| r.0 == side).map(|r| r.1).collect()
                    } else {
                        vec![f.span]
                    };
                    for span in own {
                        if span.0 < f.span.0 - 0.01 || span.1 > f.span.1 + 0.01 {
                            continue;
                        }
                        let wanted = self.wanted(wish, side, span);
                        let field = if wish.kind == Kind::Garage {
                            f.joins
                        } else {
                            f.span
                        };
                        for t in steps(field.0, field.1 - along, 0.1) {
                            let shared = (t + along).min(span.1) - t.max(span.0);
                            if shared < (span.1 - span.0).min(along) * 0.9 {
                                continue;
                            }
                            let body = rect(n, (f.face, f.face + out), (t, t + along));
                            look(body, Some(*f), (t + along / 2.0 - wanted).abs());
                        }
                    }
                }
            } else {
                let field = self
                    .plot
                    .as_ref()
                    .and_then(|p| Rect::of(p.iter().copied()))
                    .unwrap_or_else(|| self.around.grown(12.0));
                let (house, span) = reach(self.around, n);
                let (edge, across) = reach(field, n);
                let wanted = self.wanted(wish, side, span);
                let last = edge.1 - out;
                let gaps: Vec<f64> = match wish.distance {
                    Some(d) => vec![house.1 + d],
                    None => steps(house.1 + 1.0, last, 0.25).collect(),
                };
                for from in gaps {
                    for t in steps(across.0, across.1 - along, 0.25) {
                        let off = (t + along / 2.0 - wanted).abs() + (from - house.1 - 2.0).abs();
                        look(rect(n, (from, from + out), (t, t + along)), None, off);
                    }
                }
            }
        }
        best.ok_or_else(|| {
            why.into_iter()
                .max_by_key(|w| w.1)
                .map_or("the edge of the plot".to_owned(), |w| w.0)
        })
    }

    /// The sides in the order that suits the kind, with the price of each.
    fn sides(&self, wish: &Wish) -> Vec<(Side, f64)> {
        Side::ALL
            .into_iter()
            .filter(|s| wish.side.is_none_or(|w| w == *s))
            .map(|s| {
                let toward = dot(s.direction(), self.street);
                let price = match wish.kind {
                    Kind::Garage | Kind::Carport if toward > 0.5 => 15.0,
                    Kind::Garage | Kind::Carport if toward < -0.5 => 30.0,
                    Kind::Pool | Kind::Terrace | Kind::Veranda if toward > 0.5 => 8.0,
                    _ => 0.0,
                };
                (s, price)
            })
            .collect()
    }

    fn find(&self, wish: &Wish, rooms: &[(Side, (f64, f64))]) -> Result<Spot, String> {
        let long = rooms.iter().map(|r| r.1.1 - r.1.0).fold(0.0, f64::max);
        let long = if long > 0.5 {
            (long * 10.0).floor() / 10.0
        } else {
            5.0
        };
        let mut why = String::new();
        // A smaller one of the usual sizes first where a larger one takes paving away, or parking
        // for anything but a car.
        let sizes = wish.sizes(long);
        let tries = [false, true].map(|cut| sizes.iter().map(move |s| (cut, *s)));
        for (cut, size) in tries.into_iter().flatten() {
            let mut best: Option<Spot> = None;
            for (side, price) in self.sides(wish) {
                match self.place(wish, side, size, rooms) {
                    Ok(spot)
                        if !cut
                            && (!wish.car() && !spot.bays.is_empty()
                                || self.paved(spot.rect) > 0.05) => {}
                    Ok(mut spot) => {
                        spot.price += price;
                        if best.as_ref().is_none_or(|b| spot.price < b.price) {
                            best = Some(spot);
                        }
                    }
                    Err(reason) => why = reason,
                }
            }
            if let Some(best) = best {
                return Ok(best);
            }
        }
        Err(why)
    }
}

/// The rectangles of a paving with straight sides along the axes.
pub(super) fn plain_paving(snapshot: &Snapshot, id: ObjectId) -> Option<Vec<Rect>> {
    let object = spatial::get(snapshot, id).filter(|f| site::is_paving(snapshot, f))?;
    let loops = Floor::from_values(&object.values)?
        .boundary_in(snapshot)?
        .loops;
    let along = |l: &Vec<P>| {
        let mut edges = l.iter().zip(l.iter().cycle().skip(1));
        edges.all(|(a, b)| (a[0] - b[0]).abs() < 1e-4 || (a[1] - b[1]).abs() < 1e-4)
    };
    loops.iter().all(along).then(|| site::pieces(&loops))
}

/// The size of an outbuilding in words.
fn told(kind: Kind, (w, l): (f64, f64)) -> String {
    match kind {
        Kind::GardenWall | Kind::BoundaryWall => format!("{} m", round(l)),
        _ => format!("{} × {} m", round(w), round(l)),
    }
}

impl Toolbox<'_> {
    pub(super) fn add_outbuilding(&mut self, input: &Value) -> Answer {
        let ask: AddOutbuilding = read(input)?;
        usable(ask.kind, [ask.width, ask.length, ask.height, ask.distance])?;
        let building = self.building(ask.building.as_deref())?;
        let storey = self.at_ground(building)?;
        let room = match &ask.room {
            Some(room) => {
                let name = self.name_of(storey);
                Some(self.room(room, Some(&name))?.0)
            }
            None => None,
        };
        let taken: Vec<String> = outside::all(&self.workspace.snapshot())
            .into_iter()
            .map(|o| o.name)
            .collect();
        let bare = ask.kind.name(self.turkish());
        let name = std::iter::once(bare.to_owned())
            .chain((2..).map(|k| format!("{bare} {k}")))
            .find(|n| !taken.contains(n))
            .unwrap_or_default();
        let wish = Wish {
            kind: ask.kind,
            side: ask.side,
            room,
            width: ask.width,
            length: ask.length,
            height: ask.height,
            distance: ask.distance,
            near: None,
            name,
        };
        self.edit(|t| t.build_outside(building, &wish, "added"))
    }

    pub(super) fn change_outbuilding(&mut self, input: &Value) -> Answer {
        let ask: ChangeOutbuilding = read(input)?;
        let snapshot = self.workspace.snapshot();
        let mut all = outside::all(&snapshot);
        if let Some(wanted) = &ask.outbuilding {
            let low = wanted.to_lowercase();
            let is = |o: &Outbuilding| {
                o.name.to_lowercase() == low
                    || o.id.to_string() == *wanted
                    || json!(o.kind) == json!(low)
            };
            let names: Vec<String> = all.iter().map(|o| o.name.clone()).collect();
            all.retain(is);
            if all.is_empty() && !names.is_empty() {
                return Err(format!(
                    "there is no outbuilding {wanted}; there are: {}",
                    names.join(", ")
                ));
            }
        }
        let old = match all.as_slice() {
            [one] => one.clone(),
            [] => {
                return Err("there is no outbuilding; `add_outbuilding` makes one".to_owned());
            }
            many => {
                let names: Vec<&str> = many.iter().map(|o| o.name.as_str()).collect();
                return Err(format!("say which outbuilding: {}", names.join(", ")));
            }
        };
        let sizes = [ask.width, ask.length, ask.height, ask.distance];
        if ask.remove == (ask.side.is_some() || sizes.iter().any(Option::is_some)) {
            return Err(
                "give a new width, length, height, side or distance, or `remove`".to_owned(),
            );
        }
        if ask.remove {
            return self.edit(|t| {
                t.take_down(&old)?;
                let mut answer = Map::new();
                answer.insert("done".into(), json!(format!("{} removed", old.name)));
                Ok(answer)
            });
        }
        usable(old.kind, sizes)?;
        let building = self.house_of(&old)?;
        let ground = self.ground(building, Some(&old))?;
        let mut wish = self
            .as_built(&ground, &old)
            .ok_or("the outbuilding is no longer as it was made; remove it and add a new one")?;
        if ask.side.is_some_and(|s| Some(s) != wish.side) {
            wish.near = None;
        }
        wish.side = ask.side.or(wish.side);
        wish.width = ask.width.or(wish.width);
        wish.length = ask.length.or(wish.length);
        wish.height = ask.height.or(wish.height);
        wish.distance = ask.distance.or(wish.distance);
        self.edit(|t| {
            t.take_down(&old)?;
            t.build_outside(building, &wish, "changed")
        })
    }

    /// The building an outbuilding belongs to.
    fn house_of(&self, one: &Outbuilding) -> Result<ObjectId, String> {
        let snapshot = self.workspace.snapshot();
        let storey = one
            .parts
            .iter()
            .filter_map(|p| spatial::get(&snapshot, *p)?.header.owner)
            .find(|o| spatial::type_of(&snapshot, *o).as_deref() == Some(types::STOREY))
            .ok_or("nothing is left of the outbuilding; add a new one")?;
        self.building_of(storey)
    }

    /// The outbuildings that stand; a size that cannot be told is left out.
    pub(in crate::agent) fn standing_outside(&self) -> Vec<Standing> {
        outside::all(&self.workspace.snapshot())
            .into_iter()
            .map(|one| {
                let wish = self
                    .house_of(&one)
                    .and_then(|building| self.ground(building, Some(&one)))
                    .ok()
                    .and_then(|ground| self.as_built(&ground, &one));
                let of = |get: fn(&Wish) -> Option<f64>| wish.as_ref().and_then(get);
                Standing {
                    side: wish.as_ref().and_then(|w| w.side).map(Side::name),
                    width: of(|w| w.width),
                    length: of(|w| w.length),
                    height: of(|w| w.height),
                    distance: of(|w| w.distance),
                    kind: one.kind,
                    name: one.name,
                }
            })
            .collect()
    }

    /// The side the street is on, or the one across from it.
    pub(in crate::agent) fn street_side(&self, across: bool) -> Option<&'static str> {
        let rules = Rules::named("default").ok()?;
        let [x, y] = site::toward_street(&self.workspace.snapshot(), &rules);
        let side = Side::of(if across { [-x, -y] } else { [x, y] });
        Some(side.name())
    }

    /// Whether a storey is the one on the ground.
    pub(in crate::agent) fn on_ground(&self, storey: ObjectId) -> bool {
        let building = self.building_of(storey);
        building.and_then(|b| self.at_ground(b)) == Ok(storey)
    }

    /// The storey that stands on the ground.
    fn at_ground(&self, building: ObjectId) -> Result<ObjectId, String> {
        self.stack(building)
            .iter()
            .find(|f| f.rooms && f.elevation > -1.0)
            .map(|f| f.id)
            .ok_or_else(|| "the building has no storey with rooms".to_owned())
    }

    /// Erases an outbuilding with its set.
    fn take_down(&mut self, old: &Outbuilding) -> Result<(), String> {
        self.erase(old.parts.clone())?;
        self.act(
            "archbuilder.set.delete",
            json!({ "set": old.id.to_string() }),
        )
        .map(|_| ())
    }

    /// What is on the ground around the house, without the outbuilding `but`.
    fn ground(&self, building: ObjectId, but: Option<&Outbuilding>) -> Result<Ground, String> {
        let snapshot = self.workspace.snapshot();
        let storey = self.at_ground(building)?;
        let stack = self.stack(building);
        let at = stack.iter().position(|f| f.id == storey).unwrap_or(0);
        let layout = self.layout(storey);
        let mut house = footprints(self, storey);
        let around = Rect::of(house.iter().flatten().copied())
            .ok_or("the outer walls of the house are not closed")?;
        let gone: BTreeSet<ObjectId> = but.iter().flat_map(|o| o.parts.clone()).collect();
        let mut taken: Vec<(String, Vec<P>)> = Vec::new();
        let (mut paving, mut laid) = (Vec::new(), Vec::new());
        let beside = outside::parts(&snapshot);
        for floor in self.elements(storey, |k| k == types::FLOOR) {
            let Some(points) = floor_outline(&snapshot, floor).filter(|_| !gone.contains(&floor))
            else {
                continue;
            };
            let paved =
                spatial::get(&snapshot, floor).is_some_and(|f| site::is_paving(&snapshot, &f));
            // The slab of the house itself.
            if !paved && house.iter().any(|h| h.iter().all(|p| on(&points, *p))) {
                continue;
            }
            if paved {
                paving.push(points.clone());
                if let Some(rects) =
                    plain_paving(&snapshot, floor).filter(|_| !beside.contains(&floor))
                {
                    laid.push((floor, rects));
                    continue;
                }
            }
            let name = self.name_of(floor);
            let name = if paved {
                format!("the paving {name}")
            } else {
                name
            };
            taken.push((name, points));
        }
        // Balconies and other parts of the storey above that stand out.
        if let Some(above) = stack.get(at + 1).filter(|f| f.rooms) {
            house.extend(footprints(self, above.id));
            for floor in self.elements(above.id, |k| k == types::FLOOR) {
                if let Some(points) = floor_outline(&snapshot, floor)
                    && points.iter().any(|p| !around.grown(0.05).contains(*p))
                {
                    taken.push((self.name_of(floor), points));
                }
            }
        }
        let rules = Rules::named(if self.turkish() { "tr" } else { "default" })
            .map_err(|_| "the plot has no outline")?;
        let (plants, bays) = self.planted(storey);
        let (mut closed, mut fence) = (Vec::new(), Vec::new());
        for (kind, name, points) in outlines(&snapshot, but) {
            if kind == Kind::BoundaryWall {
                fence.push(points);
                continue;
            }
            if kind == Kind::Garage {
                closed.push(points.clone());
            }
            taken.push((name, points));
        }
        let plot = plot::around(&snapshot, around.middle());
        let street = site::toward_street(&snapshot, &rules);
        let above = stack.iter().filter(|f| f.rooms && f.elevation > -1.0);
        Ok(Ground {
            storey,
            level: stack[at].elevation,
            height: self.height_of(&stack, at),
            plot,
            facades: facades(&layout),
            openings: self.openings_of(&layout),
            house,
            around,
            taken,
            paving,
            laid,
            bays,
            doors: site::entrances(&snapshot, building)
                .iter()
                .map(|e| plus(e.at, e.out, 0.5))
                .collect(),
            closed,
            fence,
            plants,
            street,
            yards: plot::yards(&rules, street, above.count()),
            founded: !self.elements(storey, |k| k == types::FOUNDATION).is_empty(),
        })
    }

    /// The plants on a storey, and the places for cars.
    fn planted(&self, storey: ObjectId) -> (Vec<(ObjectId, Vec<P>)>, Vec<Bay>) {
        let snapshot = self.workspace.snapshot();
        let (mut plants, mut bays) = (Vec::new(), Vec::new());
        for id in self.elements(storey, |k| k == types::COMPONENT) {
            let Some(piece) = spatial::get(&snapshot, id)
                .as_deref()
                .and_then(Component::of)
            else {
                continue;
            };
            let points = footprint(&snapshot, &piece);
            match site::family_key(&snapshot, &piece) {
                Some("tree_broadleaf" | "tree_conifer" | "shrub") => plants.push((id, points)),
                Some(key @ ("parking_bay" | "parking_bay_accessible" | "car")) => {
                    let x = site::bay_width(key == "parking_bay_accessible") / 2.0;
                    let y = -site::AISLE / 2.0;
                    let (sin, cos) = piece.rotation.sin_cos();
                    let front = plus(piece.origin, [x * cos - y * sin, x * sin + y * cos], 1.0);
                    bays.extend(Rect::of(points).map(|rect| Bay { id, rect, front }));
                }
                _ => {}
            }
        }
        (plants, bays)
    }

    fn openings_of(&self, layout: &Layout) -> Vec<Opening> {
        let sites: Vec<_> = layout
            .hosted
            .iter()
            .map(|h| (h, openings::site(layout, h)))
            .collect();
        sites
            .iter()
            .filter_map(|(h, s)| {
                let room = *s.rooms.first()?;
                let windows = sites
                    .iter()
                    .filter(|(o, t)| {
                        o.kind == "window" && t.facade.is_some() && t.rooms.contains(&room)
                    })
                    .count();
                Some(Opening {
                    id: h.id,
                    name: h.name.clone(),
                    room: layout.regions[room].label(),
                    door: h.kind != "window",
                    only: windows < 2,
                    side: s.facade?,
                    at: h.at,
                    half: h.item.width / 2.0,
                })
            })
            .collect()
    }

    /// The outer walls of the room a terrace belongs to, as places along each side.
    fn terrace_room(&self, layout: &Layout, wish: &Wish) -> Result<Vec<Vec<OuterWall>>, String> {
        let outer = |at: usize| -> Vec<OuterWall> {
            layout.regions[at]
                .edges
                .iter()
                .filter(|e| wish.side.is_none_or(|s| s == e.side()))
                .flat_map(|e| layout.across(at, e).into_iter().map(move |a| (*e, a)))
                .filter(|(_, a)| a.region.is_none())
                .map(|(e, a)| (at, e, a.span))
                .collect()
        };
        if let Some(room) = wish.room {
            let at = layout.of_room(room)?;
            let found = outer(at);
            return if found.is_empty() {
                Err(format!(
                    "{} has no outer wall there; leave `side` out to take the wall it has",
                    layout.regions[at].label()
                ))
            } else {
                Ok(vec![found])
            };
        }
        let rank = |at: usize| {
            let name = layout.regions[at].room.as_ref().map(|r| r.name.as_str());
            match name.and_then(uses::of_name) {
                Some(Use::Living) => 0,
                Some(Use::Kitchen) => 1,
                Some(Use::Bedroom) => 2,
                Some(_) => 3,
                None => 4,
            }
        };
        let mut rooms: Vec<usize> = (0..layout.regions.len()).collect();
        rooms.sort_by_key(|r| rank(*r));
        let found: Vec<_> = rooms
            .into_iter()
            .map(outer)
            .filter(|f| !f.is_empty())
            .collect();
        if found.is_empty() {
            return Err("no room has an outer wall on that side; take another side".to_owned());
        }
        Ok(found)
    }

    /// Where an outbuilding goes, and the outer walls of the room it belongs to.
    fn spot(&self, ground: &Ground, wish: &Wish) -> Result<(Spot, Vec<OuterWall>), String> {
        let layout = self.layout(ground.storey);
        // The living room first; the next room where that has no place.
        let groups = if wish.sitting() {
            self.terrace_room(&layout, wish)?
        } else {
            vec![Vec::new()]
        };
        let spans = |rooms: &[OuterWall]| -> Vec<(Side, (f64, f64))> {
            rooms
                .iter()
                .map(|(_, e, s)| {
                    let n = e.side().direction();
                    let ends = [s.0, s.1].map(|t| tangent(n, plus(e.a, e.direction(), t)));
                    (e.side(), (ends[0].min(ends[1]), ends[0].max(ends[1])))
                })
                .collect()
        };
        let mut why = String::new();
        for rooms in &groups {
            match ground.find(wish, &spans(rooms)) {
                Ok(spot) => return Ok((spot, rooms.clone())),
                Err(reason) if why.is_empty() => why = reason,
                Err(_) => {}
            }
        }
        Err(next_places(ground, wish, &spans(&groups.concat()), &why))
    }

    fn build_outside(
        &mut self,
        building: ObjectId,
        wish: &Wish,
        word: &str,
    ) -> Result<Map<String, Value>, String> {
        let ground = self.ground(building, None)?;
        if let Some(h) = wish.height
            && h > ground.height
            && !matches!(wish.kind, Kind::GardenWall | Kind::BoundaryWall)
        {
            return Err(format!(
                "the height is at most {} m, that of the storey beside it",
                round(ground.height)
            ));
        }
        let mut before: BTreeSet<ObjectId> = self.things(ground.storey);
        let mut answer = Map::new();
        let mut also: Vec<String> = Vec::new();
        let mut way: Option<(Spot, Contents)> = None;
        if wish.kind == Kind::BoundaryWall {
            answer = self.boundary(&ground, wish)?;
        } else {
            let (spot, rooms) = self.spot(&ground, wish)?;
            for k in &spot.hidden {
                let o = &ground.openings[*k];
                also.push(format!(
                    "{} of {} was behind it and is gone",
                    o.name, o.room
                ));
            }
            let contents = self.contents(ground.storey);
            let gone = spot.hidden.iter().map(|k| ground.openings[*k].id);
            self.erase(gone.collect())?;
            also.extend(self.clear_garden(&ground, wish, &spot)?);
            before = self.things(ground.storey);
            self.put_up(&ground, wish, &spot, &mut answer)?;
            if wish.sitting() && spot.facade.is_some() {
                let door = self.terrace_door(&ground, &spot, &rooms)?;
                answer.insert("door".into(), json!(door));
            }
            for (side, free, usual) in ground.short_yards(wish.kind, spot.rect) {
                also.push(format!(
                    "{} is {} m from the boundary of the plot on the {} side; {usual} m are \
                     usual there at least",
                    wish.name,
                    round(free),
                    side.name()
                ));
            }
            answer.insert("side".into(), json!(spot.side.name()));
            answer.insert("size".into(), json!(told(wish.kind, spot.size)));
            let gap = reach(spot.rect, spot.side.direction()).0.0
                - reach(ground.around, spot.side.direction()).0.1;
            if spot.facade.is_none() {
                answer.insert("distance_from_the_house".into(), json!(round(gap)));
            }
            if let Some(face) = spot.facade.map(|f| f.face)
                && matches!(wish.kind, Kind::Garage | Kind::Carport | Kind::Veranda)
            {
                self.widen_views(building, &ground, &spot, face)?;
            }
            if let Some(d) = spot.drive {
                let ((a, b), _) = reach(d, ground.street);
                answer.insert("driveway_m".into(), json!(round(b - a)));
            }
            way = (wish.kind == Kind::Garage && spot.facade.is_some()).then_some((spot, contents));
        }
        let now = self.things(ground.storey);
        let mut parts: Vec<ObjectId> = now.difference(&before).copied().collect();
        // The door in the wall of the house goes with the garage, the furniture set out again
        // for it does not.
        if let Some((spot, contents)) = way
            && let Some((door, notes)) = self.garage_way(&ground, &spot, &contents)
        {
            parts.push(door);
            also.splice(0..0, notes);
        }
        let made = self.act(
            "archbuilder.set.create",
            json!({
                "name": outside::set_name(&wish.name, self.turkish()), "objects": ids(&parts),
            }),
        )?;
        if matches!(
            wish.kind,
            Kind::BoundaryWall | Kind::GardenWall | Kind::Pool
        ) {
            self.only_in_site_plan(ground.storey, &parts)?;
        }
        answer.insert("outbuilding".into(), json!(wish.name));
        answer.insert("id".into(), made["set"].clone());
        answer.insert("done".into(), json!(format!("{} {word}", wish.name)));
        if wish.kind != Kind::BoundaryWall && self.open_boundaries(building)? {
            also.push("the wall around the plot opens where the driveway crosses it".to_owned());
        }
        if !also.is_empty() {
            answer.insert("also".into(), json!(also));
        }
        Ok(answer)
    }

    /// Takes away the plants, the parking spaces and the paving where an outbuilding comes. Plants
    /// and parking spaces are told with the furniture.
    fn clear_garden(
        &mut self,
        ground: &Ground,
        wish: &Wish,
        spot: &Spot,
    ) -> Result<Vec<String>, String> {
        let bays = spot.bays.iter().map(|k| ground.bays[*k].id);
        self.erase(bays.chain(spot.plants.iter().copied()).collect())?;
        let mut told = Vec::new();
        if wish.car() && !spot.bays.is_empty() {
            told.push(format!(
                "{} stands at the place of the parking space, and the car goes into it",
                wish.name
            ));
        }
        let laid = ground.laid.iter();
        let mut cut = false;
        for (id, rects) in laid.filter(|_| !matches!(wish.kind, Kind::GardenWall)) {
            cut |= self.cut_paving(ground.storey, *id, rects, &spot.cut)?;
        }
        if cut {
            told.push(format!("the paving is cut where {} stands", wish.name));
        }
        Ok(told)
    }

    /// Leaves the places `cut` out of a paving. Says whether anything was there.
    pub(super) fn cut_paving(
        &mut self,
        storey: ObjectId,
        id: ObjectId,
        rects: &[Rect],
        cut: &[Rect],
    ) -> Result<bool, String> {
        if !rects.iter().any(|r| cut.iter().any(|c| c.overlaps(*r))) {
            return Ok(false);
        }
        let rest: Vec<Rect> = cut.iter().fold(rects.to_vec(), |rest, c| {
            rest.into_iter().flat_map(|r| r.without(*c)).collect()
        });
        self.lay_paving(storey, id, &rest).map(|()| true)
    }

    /// Gives a paving the shape of `rects`; a part that hangs on nothing is one of its own.
    pub(super) fn lay_paving(
        &mut self,
        storey: ObjectId,
        id: ObjectId,
        rects: &[Rect],
    ) -> Result<(), String> {
        // A strip that is left over is no paving to stand on.
        let mut parts = site::united(rects);
        parts.retain(|(outline, _)| floor::signed_area(outline).abs() > 1.0);
        let mut parts = parts.into_iter();
        let Some((outline, holes)) = parts.next() else {
            return self.erase(vec![id]);
        };
        let vertices: Vec<Value> = std::iter::once(&outline)
            .chain(&holes)
            .enumerate()
            .flat_map(|(k, l)| {
                l.iter()
                    .map(move |p| json!({ "loop_index": k, "point": p, "bulge": 0.0 }))
            })
            .collect();
        self.act(
            "archbuilder.floor.edit_boundary",
            json!({ "floor": id.to_string(), "vertices": vertices }),
        )?;
        for (points, holes) in parts {
            let paving = self.paving()?;
            let mut params = json!({
                "storey": storey.to_string(), "points": points, "holes": holes, "type": paving,
                "offset": -GROUND,
            });
            strip(&mut params);
            self.act("archbuilder.floor.create", params)?;
        }
        Ok(())
    }

    /// The floor plans of the house would no longer fit their sheets with the whole garden on them.
    fn only_in_site_plan(&mut self, storey: ObjectId, parts: &[ObjectId]) -> Result<(), String> {
        let snapshot = self.workspace.snapshot();
        let (site, plans): (Vec<_>, Vec<_>) = view::of_storey(&snapshot, storey)
            .into_iter()
            .partition(|v| view_settings::of_view(&snapshot, v.id, SITE_VIEW).is_some());
        let shown: Vec<ObjectId> = parts
            .iter()
            .copied()
            .filter(|p| spatial::type_of(&snapshot, *p).as_deref() != Some(types::PAD))
            .flat_map(|p| {
                let gates = insert::hosted(&snapshot, p).into_iter().map(|(d, _)| d.id);
                gates.chain([p]).collect::<Vec<_>>()
            })
            .collect();
        for plan in plans.iter().filter(|_| !site.is_empty()) {
            self.act(
                "archbuilder.view.hide_elements",
                json!({ "view": plan.id.to_string(), "objects": ids(&shown) }),
            )?;
        }
        Ok(())
    }

    /// What an outbuilding can be made of: the elements of the storey and the level ground.
    fn things(&self, storey: ObjectId) -> BTreeSet<ObjectId> {
        let snapshot = self.workspace.snapshot();
        self.elements(storey, |_| true)
            .into_iter()
            .chain(spatial::objects(&snapshot, types::PAD).iter().map(|p| p.id))
            .collect()
    }

    /// Builds the walls around the plot again when a driveway or a garage now stands in them.
    fn open_boundaries(&mut self, building: ObjectId) -> Result<bool, String> {
        let there = self.ground(building, None)?;
        let Some(field) = there
            .plot
            .iter()
            .flatten()
            .copied()
            .map(|p| Rect::of([p]))
            .fold(None, |all: Option<Rect>, r| {
                all.map_or(r, |a| r.map(|r| a.union(r)))
            })
        else {
            return Ok(false);
        };
        let blocked = Side::ALL.iter().any(|s| {
            let n = s.direction();
            let mut walls = there.fence.iter().filter(|w| fences(w, field, n));
            walls.any(|w| there.crossings(n).iter().any(|r| hits(*r, w)))
        });
        if !blocked {
            return Ok(false);
        }
        for old in outside::all(&self.workspace.snapshot()) {
            if old.kind == Kind::BoundaryWall
                && let Some(wish) = self.as_built(&there, &old)
            {
                self.take_down(&old)?;
                self.build_outside(building, &wish, "changed")?;
            }
        }
        Ok(true)
    }

    fn slab(
        &mut self,
        storey: ObjectId,
        points: &[P],
        (kind, top): (Option<Value>, f64),
        name: Option<&str>,
    ) -> Result<ObjectId, String> {
        let mut params = json!({
            "storey": storey.to_string(), "points": points, "type": kind, "offset": top,
            "name": name,
        });
        strip(&mut params);
        id_of(&self.act("archbuilder.floor.create", params)?, "floor")
    }

    /// The floor type `name`, made with one layer when the document has none.
    fn finish_type(
        &mut self,
        (name, material): (&str, &str),
        (class, color): (&str, &str),
    ) -> Result<Option<Value>, String> {
        let snapshot = self.workspace.snapshot();
        let floors = element_type::of_kind(&snapshot, TypeKind::Floor);
        let named = |o: &arc_doc::Object| types::text(&o.values, 0) == Some(name);
        if let Some(found) = floors.iter().find(|t| named(t)) {
            return Ok(Some(json!(found.id.to_string())));
        }
        let Some(base) = floors.first() else {
            return Ok(None);
        };
        let known = spatial::objects(&snapshot, types::MATERIAL);
        if !known
            .iter()
            .any(|m| types::text(&m.values, 0) == Some(material))
        {
            self.act(
                "archbuilder.material.create",
                json!({ "name": material, "class": class, "color": color }),
            )?;
        }
        let made = self.act(
            "archbuilder.type.duplicate",
            json!({ "type": base.id.to_string(), "name": name }),
        )?;
        self.act(
            "archbuilder.type.set",
            json!({
                "type": made["type"],
                "layers": [{ "function": "finish", "material": material, "thickness": 0.1 }],
                "core": [0, 1],
            }),
        )?;
        Ok(Some(made["type"].clone()))
    }

    fn paving(&mut self) -> Result<Option<Value>, String> {
        let turkish = self.turkish();
        let material = if turkish {
            "Beton parke"
        } else {
            "Concrete paving"
        };
        self.finish_type(
            (site::paving_name(turkish), material),
            ("concrete", "#a8a69f"),
        )
    }

    /// Builds it at its place.
    fn put_up(
        &mut self,
        ground: &Ground,
        wish: &Wish,
        spot: &Spot,
        answer: &mut Map<String, Value>,
    ) -> Result<(), String> {
        let kinds = Catalog::read(&self.workspace.snapshot());
        let plain = kinds.get("floor.plain").map(|id| json!(id.to_string()));
        let body = spot.rect;
        let height = wish.height.unwrap_or(match wish.kind {
            Kind::GardenWall => 1.2,
            _ => 2.5_f64.min(ground.height),
        });
        match wish.kind {
            Kind::Garage => {
                self.level_ground(body, ground.level - 0.3)?;
                self.slab(
                    ground.storey,
                    &body.corners(),
                    (plain, 0.0),
                    Some(&wish.name),
                )?;
                let door = self.garage_walls(ground, spot, height, wish)?;
                answer.insert("door".into(), json!(self.name_of(door)));
                self.flat_roof(ground, spot, height)?;
            }
            Kind::Carport | Kind::Terrace | Kind::Veranda => {
                let paving = self.paving()?;
                let name = Some(wish.name.as_str());
                self.slab(ground.storey, &body.corners(), (paving, -GROUND), name)?;
                if wish.kind != Kind::Terrace {
                    self.posts(ground, spot, height)?;
                    self.flat_roof(ground, spot, height)?;
                }
                self.measure(ground, spot, &[])?;
            }
            Kind::Pool => {
                self.pool(ground, body, wish, plain)?;
                self.measure(ground, spot, &[])?;
            }
            Kind::GardenWall | Kind::BoundaryWall => {
                let n = spot.side.direction();
                let (out, along) = reach(body, n);
                let line = f64::midpoint(out.0, out.1);
                let mut walls = Vec::new();
                let crossing: Vec<Rect> = ground
                    .taken
                    .iter()
                    .filter_map(|(_, t)| Rect::of(t.iter().copied()))
                    .collect();
                for part in Self::open_parts(&crossing, n, line, along) {
                    walls.push(self.garden_wall(ground, n, line, (part, WALL), height)?);
                }
                self.found(ground, "under_walls", &walls, 0.4)?;
            }
        }
        if let Some(way) = spot.drive {
            let ((a, b), _) = reach(way, ground.street);
            if b - a > 0.05 {
                let paving = self.paving()?;
                self.slab(ground.storey, &way.corners(), (paving, -GROUND), None)?;
            }
        }
        if matches!(wish.kind, Kind::Garage | Kind::Carport | Kind::Veranda) {
            answer.insert("height".into(), json!(round(height)));
        }
        Ok(())
    }

    /// Cuts the ground to a level surface where there is one.
    fn level_ground(&mut self, r: Rect, elevation: f64) -> Result<(), String> {
        if spatial::objects(&self.workspace.snapshot(), types::TERRAIN).is_empty() {
            return Ok(());
        }
        self.act(
            "archbuilder.pad.create",
            json!({ "points": r.corners(), "elevation": elevation }),
        )
        .map(|_| ())
    }

    /// Footings under walls or columns where the house has foundations.
    fn found(
        &mut self,
        ground: &Ground,
        what: &str,
        hosts: &[ObjectId],
        width: f64,
    ) -> Result<(), String> {
        if !ground.founded || hosts.is_empty() {
            return Ok(());
        }
        let mut params = json!({
            "storey": ground.storey.to_string(), "hosts": ids(hosts), "width": width,
        });
        if what == "under_columns" {
            params["length"] = json!(width);
            params["thickness"] = json!(0.4);
        }
        self.act(&format!("archbuilder.footing.{what}"), params)
            .map(|_| ())
    }

    /// The walls of a garage with its door and its room. Gives the door.
    fn garage_walls(
        &mut self,
        ground: &Ground,
        spot: &Spot,
        height: f64,
        wish: &Wish,
    ) -> Result<ObjectId, String> {
        let kinds = Catalog::read(&self.workspace.snapshot());
        let kind = kinds
            .get("wall.party")
            .or(kinds.get("wall.exterior"))
            .map(|id| id.to_string());
        let c = spot.rect.corners();
        let mut walls = Vec::new();
        let mut front = None;
        for (k, side) in EDGES.into_iter().enumerate() {
            let n = side.direction();
            if spot
                .facade
                .is_some_and(|f| dot(f.side.direction(), n) < -0.5)
            {
                continue;
            }
            // Up to the line of the wall it is built onto, so that they join.
            let reached = |p: P| match spot.facade {
                Some(f) if (dot(p, f.side.direction()) - f.face).abs() < 1e-6 => {
                    plus(p, f.side.direction(), f.line - f.face)
                }
                _ => p,
            };
            // Clockwise, so that the outer face is outside.
            let mut params = json!({
                "start": reached(c[(k + 1) % 4]), "end": reached(c[k]),
                "storey": ground.storey.to_string(), "type": kind, "height": height,
                "location_line": "exterior",
                "thickness": if kind.is_none() { Some(WALL) } else { None },
            });
            strip(&mut params);
            let wall = id_of(&self.act("archbuilder.wall.create", params)?, "wall")?;
            if dot(n, ground.street) > 0.5 {
                front = Some(wall);
            }
            walls.push(wall);
        }
        self.found(ground, "under_walls", &walls, 0.5)?;
        let front = front.ok_or("the garage has no side to the street")?;
        let snapshot = self.workspace.snapshot();
        let wall = spatial::get(&snapshot, front)
            .and_then(|o| Wall::of(&snapshot, &o))
            .ok_or("the wall is gone")?;
        // The clear space between the walls beside the door.
        let (_, along) = reach(spot.rect, ground.street);
        let thick = |low: bool| {
            let to = if low { -1.0 } else { 1.0 };
            let onto = spot
                .facade
                .is_some_and(|f| tangent(ground.street, f.side.direction()) * to < -0.5);
            if onto { 0.0 } else { wall.thickness }
        };
        let clear = (along.0 + thick(true), along.1 - thick(false));
        let width = (((clear.1 - clear.0 - 0.2) * 10.0 + 1e-6).floor() / 10.0).min(3.0);
        let middle = f64::midpoint(clear.0, clear.1);
        let distance = (middle - tangent(ground.street, wall.start)).abs();
        let door = self.act(
            "archbuilder.door.place",
            json!({
                "wall": front.to_string(), "distance": distance, "width": width,
                "height": 2.2_f64.min(height - 0.2), "operation": "sliding",
            }),
        )?;
        self.measure(ground, spot, &walls)?;
        let mut params = json!({
            "storey": ground.storey.to_string(), "points": [spot.rect.middle()],
            "name": wish.name, "number": self.free_number(ground.storey),
        });
        strip(&mut params);
        self.act("archbuilder.room.place", params)?;
        id_of(&door, "insert")
    }

    /// A door from the hall, a utility room or the kitchen into the garage built onto it; one that
    /// withstands fire when the document has such a type. Gives what followed as well.
    fn garage_way(
        &mut self,
        ground: &Ground,
        spot: &Spot,
        before: &Contents,
    ) -> Option<(ObjectId, Vec<String>)> {
        let layout = self.layout(ground.storey);
        let middle = spot.rect.middle();
        let garage = (layout.regions.iter()).position(|r| inside(&r.polygon, middle))?;
        let rank = |at: usize| {
            let name = &layout.regions[at].room.as_ref()?.name;
            Some(match uses::of_name(name)? {
                Use::Hall | Use::Lobby => 0,
                Use::Technical => 1,
                Use::Kitchen => 2,
                _ => return None,
            })
        };
        let mut rooms: Vec<(u8, usize)> = (0..layout.regions.len())
            .filter(|at| *at != garage)
            .filter_map(|at| Some((rank(at)?, at)))
            .collect();
        rooms.sort_unstable();
        let fire = spatial::objects(&self.workspace.snapshot(), types::DOOR_TYPE)
            .iter()
            .find_map(|t| {
                let name = fold(types::text(&t.values, 0)?);
                let is = ["Fire door", "Yangın kapısı"].map(|n| name.starts_with(&fold(n)));
                Some((
                    t.id,
                    is.contains(&true)
                        .then(|| types::meters(&t.values, types::insert_type::WIDTH))??,
                ))
            });
        let blocked = self.obstacles(ground.storey);
        rooms.into_iter().find_map(|(_, at)| {
            self.attempt(|t| {
                let width = fire.map_or(0.9, |f| f.1);
                let door = t.hang(&layout, at, Some(garage), false, width)?;
                if let Some((kind, _)) = fire {
                    t.act(
                        "archbuilder.type.assign",
                        json!({ "type": kind.to_string(), "objects": [door.to_string()] }),
                    )?;
                }
                let now = t.layout(ground.storey);
                let made = now.hosted.iter().find(|h| h.id == door);
                let floor = made.and_then(|h| Rect::of(now.door_floor(h, 0.9)?));
                if floor.is_none_or(|f| blocked.iter().any(|o| hits(f, &o.points))) {
                    // Never told: the next room is tried.
                    return Err(String::new());
                }
                let mut notes = vec![format!(
                    "{} leads from {} into the garage",
                    t.name_of(door),
                    layout.regions[at].label()
                )];
                notes.extend(t.refit(ground.storey, before)?);
                Ok((door, notes))
            })
            .ok()
        })
    }

    /// Dimensions beside what is built, in the plan that shows it when that has some: its length,
    /// and its width where no driveway is. Those of a pool
    /// or a terrace are in the site plan: the plan of the house does not draw them.
    fn measure(&mut self, ground: &Ground, spot: &Spot, walls: &[ObjectId]) -> Result<(), String> {
        let snapshot = self.workspace.snapshot();
        let views = view::of_storey(&snapshot, ground.storey);
        let site = |v: ObjectId| view_settings::of_view(&snapshot, v, SITE_VIEW).is_some();
        let flat = matches!(spot.kind, Kind::Pool | Kind::Terrace);
        let flat = flat && views.iter().any(|v| site(v.id));
        let Some((view, scale)) = views
            .iter()
            .filter(|v| {
                if flat {
                    site(v.id)
                } else {
                    crop::parent(&snapshot, v).is_none()
                }
            })
            .filter(|v| {
                annotation::of_view(&snapshot, v.id)
                    .iter()
                    .any(|e| e.annotation.kind == annotation::Kind::Dimension)
            })
            .find_map(|v| Some((v.id, PlanView::from_values(&v.values)?.scale)))
        else {
            return Ok(());
        };
        let [chain, _] = CHAINS.map(|c| meters(c) * scale);
        let chain = if flat { 0.004 * scale } else { chain };
        // Of a pool the water counts, beyond its paved edge.
        let (chain, body) = if spot.kind == Kind::Pool {
            (COPING + chain, spot.rect.grown(-COPING))
        } else {
            (chain, spot.rect)
        };
        let car = matches!(spot.kind, Kind::Garage | Kind::Carport);
        let corners = body.corners();
        let onto = spot.facade.map(|f| f.side.direction());
        for (k, side) in EDGES.into_iter().enumerate() {
            let n = side.direction();
            let house = onto.is_some_and(|o| dot(o, n) < -0.5);
            let drive = |n: P| car && dot(n, ground.street) > 0.5;
            // One of two sides that are across from each other.
            let twin = onto.is_none_or(|o| dot(o, n).abs() < 0.5)
                && matches!(side, Side::East | Side::South)
                && !drive([-n[0], -n[1]]);
            if house || twin || drive(n) {
                continue;
            }
            let on = |p: P| {
                walls.iter().find_map(|id| {
                    let wall = Wall::of(&snapshot, &*spatial::get(&snapshot, *id)?)?;
                    [("start", wall.start), ("end", wall.end)]
                        .iter()
                        .find(|(_, q)| near(*q, p))
                        .map(|(role, _)| json!({ "object": id.to_string(), "role": role }))
                })
            };
            let anchors = [corners[k], corners[(k + 1) % 4]]
                .map(|p| on(p).unwrap_or_else(|| json!({ "role": "free", "at": p })));
            let upright = n[0].abs() > 0.5;
            self.act(
                "archbuilder.annotation.dimension",
                json!({
                    "view": view.to_string(), "style": "linear", "anchors": anchors,
                    "rotation": if upright { std::f64::consts::FRAC_PI_2 } else { 0.0 },
                    // Up, or to the left of an upright one.
                    "offset": if upright { -n[0] } else { n[1] } * chain,
                }),
            )?;
        }
        Ok(())
    }

    /// Elevations, sections and grid lines reach past what is built onto the house, as far as they
    /// reach past the house on its other sides.
    fn widen_views(
        &mut self,
        building: ObjectId,
        ground: &Ground,
        spot: &Spot,
        face: f64,
    ) -> Result<(), String> {
        let snapshot = self.workspace.snapshot();
        let ends: Vec<P> = [types::GRID, types::MODEL_VIEW]
            .iter()
            .flat_map(|k| spatial::children(&snapshot, k, building))
            .flat_map(|o| {
                let fields = stored_fields(&snapshot, &o);
                let number = |k: &str| fields.get(k).and_then(Value::as_f64);
                ["start", "end"]
                    .map(|e| Some([number(&format!("{e}_x"))?, number(&format!("{e}_y"))?]))
            })
            .flatten()
            .collect();
        let past = |s: Side| {
            let n = s.direction();
            ends.iter().map(|p| dot(*p, n)).fold(f64::MIN, f64::max) - reach(ground.around, n).0.1
        };
        let usual = Side::ALL.map(past).into_iter().fold(f64::MAX, f64::min);
        let n = spot.side.direction();
        let by = reach(spot.rect, n).0.1 - face - (past(spot.side) - usual);
        if ends.is_empty() || by < 0.05 {
            return Ok(());
        }
        // Not the grid lines along the facade itself.
        self.move_lines(building, (n, face + 0.8), by)
    }

    /// A flat roof that falls away from the house.
    fn flat_roof(&mut self, ground: &Ground, spot: &Spot, height: f64) -> Result<(), String> {
        let kinds = Catalog::read(&self.workspace.snapshot());
        let level: Vec<usize> = (0..4).filter(|k| EDGES[*k] != spot.side).collect();
        let mut params = json!({
            "storey": ground.storey.to_string(), "points": spot.rect.corners(),
            "slope": "1 deg", "overhang": 0.0, "base_offset": height, "gables": level,
            "type": kinds.get("roof.flat").map(|id| id.to_string()),
        });
        strip(&mut params);
        self.act("archbuilder.roof.create", params).map(|_| ())
    }

    /// Posts under the sides of a roof that are not on the house, with a beam on them.
    fn posts(&mut self, ground: &Ground, spot: &Spot, height: f64) -> Result<(), String> {
        const HALF: f64 = 0.075;
        let n = spot.side.direction();
        let (out, along) = reach(spot.rect, n);
        let mut rows = vec![out.1 - HALF];
        if spot.facade.is_none() {
            rows.push(out.0 + HALF);
        }
        let (a, b) = (along.0 + HALF, along.1 - HALF);
        let parts = ((b - a) / POSTS).ceil().max(1.0);
        let point = |o: f64, t: f64| rect(n, (o, o), (t, t)).map(Rect::middle);
        let storey = ground.storey.to_string();
        let mut posts = Vec::new();
        for row in rows {
            for t in steps(a, b, (b - a) / parts) {
                let made = self.act(
                    "archbuilder.column.create",
                    json!({
                        "storey": storey, "at": point(row, t), "section": "15x15",
                        "height": height,
                    }),
                )?;
                posts.push(id_of(&made, "member")?);
            }
            self.act(
                "archbuilder.beam.create",
                json!({
                    "storey": storey, "start": point(row, a), "end": point(row, b), "z": height,
                    "section": "15x20",
                }),
            )?;
        }
        self.found(ground, "under_columns", &posts, 0.6)
    }

    /// A basin in the ground with water and a paved edge.
    fn pool(
        &mut self,
        ground: &Ground,
        body: Rect,
        wish: &Wish,
        plain: Option<Value>,
    ) -> Result<(), String> {
        let water = body.grown(-COPING);
        let basin = water.grown(WALL);
        self.level_ground(basin, ground.level - POOL_DEPTH - WALL)?;
        self.slab(ground.storey, &basin.corners(), (plain, -POOL_DEPTH), None)?;
        let middle = water.grown(WALL / 2.0).corners();
        for k in 0..4 {
            self.act(
                "archbuilder.wall.create",
                json!({
                    "start": middle[k], "end": middle[(k + 1) % 4], "thickness": WALL,
                    "storey": ground.storey.to_string(), "height": POOL_DEPTH - 0.12,
                    "base_offset": -POOL_DEPTH,
                }),
            )?;
        }
        let paving = self.paving()?;
        let mut params = json!({
            "storey": ground.storey.to_string(), "points": body.corners(),
            "holes": [water.corners()], "type": paving, "offset": -GROUND, "name": wish.name,
        });
        strip(&mut params);
        self.act("archbuilder.floor.create", params)?;
        let name = if self.turkish() { "Su" } else { "Water" };
        let surface = self.finish_type((name, name), ("generic", "#7fb7d6"))?;
        self.slab(ground.storey, &water.corners(), (surface, -0.15), None)?;
        Ok(())
    }

    /// The parts of a garden wall between the paths and other things that cross it.
    fn open_parts(crossing: &[Rect], n: P, line: f64, span: (f64, f64)) -> Vec<(f64, f64)> {
        let mut cuts: Vec<(f64, f64)> = crossing
            .iter()
            .map(|r| reach(*r, n))
            .filter(|(out, _)| out.0 < line + WALL && out.1 > line - WALL)
            .map(|(_, along)| along)
            .collect();
        cuts.push((span.1, span.1));
        cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut from = span.0;
        let mut out = Vec::new();
        for (low, high) in cuts {
            if low.min(span.1) - from > 0.3 {
                out.push((from, low.min(span.1)));
            }
            from = from.max(high);
        }
        out
    }

    fn garden_wall(
        &mut self,
        ground: &Ground,
        n: P,
        line: f64,
        ((a, b), thickness): ((f64, f64), f64),
        height: f64,
    ) -> Result<ObjectId, String> {
        let point = |t: f64| rect(n, (line, line), (t, t)).map(Rect::middle);
        let made = self.act(
            "archbuilder.wall.create",
            json!({
                "start": point(a), "end": point(b), "thickness": thickness, "height": height,
                "storey": ground.storey.to_string(),
            }),
        )?;
        id_of(&made, "wall")
    }

    /// A gate in the opening `cut` of the wall around the plot: a door between two thin posts.
    fn gate(
        &mut self,
        ground: &Ground,
        n: P,
        line: f64,
        cut: (f64, f64),
        height: f64,
    ) -> Result<(), String> {
        let frame = self.garden_wall(ground, n, line, (cut, POST), height)?;
        let wide = cut.1 - cut.0;
        self.act(
            "archbuilder.door.place",
            json!({
                "wall": frame.to_string(), "distance": wide / 2.0, "width": wide - 2.0 * POST,
                "height": height - RAIL,
                "operation": if wide > GATES[1] {
                    "sliding"
                } else if wide > GATES[2] {
                    "double_swing"
                } else {
                    "single_swing"
                },
            }),
        )
        .map(|_| ())
    }

    /// The walls on the plot line.
    fn boundary(&mut self, ground: &Ground, wish: &Wish) -> Result<Map<String, Value>, String> {
        let plot = ground.plot.as_ref().ok_or(
            "the model has no plot; `complete_project` with `site` makes one, or take a \
             garden_wall",
        )?;
        let area = Rect::of(plot.iter().copied()).ok_or("the plot has no outline")?;
        let square = |p: &P| {
            let c = area.corners();
            c.iter().any(|c| near(*p, *c))
        };
        if !plot.iter().all(square) {
            return Err("the plot is not a rectangle; take a garden_wall on each side".to_owned());
        }
        let height = wish.height.unwrap_or(1.8);
        let mut walls = Vec::new();
        let mut gates = Vec::new();
        let stands = |s: &Side| ground.fence.iter().any(|w| fences(w, area, s.direction()));
        let mut sides = Side::ALL.to_vec();
        sides.retain(|s| wish.side.is_none_or(|w| w == *s) && !stands(s));
        if sides.is_empty() {
            return Err("the wall around the plot stands already".to_owned());
        }
        for side in sides {
            let n = side.direction();
            let (out, along) = reach(area, n);
            let line = out.1 - WALL / 2.0;
            // The walls of the other two sides end at these.
            let along = if wish.side.is_none() {
                (along.0 + WALL / 2.0, along.1 - WALL / 2.0)
            } else {
                along
            };
            let mut parts = Self::open_parts(&ground.crossings(n), n, line, along);
            if dot(n, ground.street) > 0.5 && parts == [along] {
                let m = f64::midpoint(along.0, along.1);
                parts = vec![(along.0, m - GATE / 2.0), (m + GATE / 2.0, along.1)];
            }
            for k in 1..parts.len() {
                let (mut from, mut to) = (parts[k - 1].1, parts[k].0);
                // What stands on the plot line itself, such as a garage, closes the wall.
                let garages = ground.closed.iter();
                let built = garages
                    .filter_map(|g| Rect::of(g.iter().copied()))
                    .any(|g| {
                        let (out, along) = reach(g, n);
                        out.1 > line - WALL && along.0 < to - 0.01 && along.1 > from + 0.01
                    });
                if built {
                    continue;
                }
                // A paved forecourt is closed up to its gate.
                if to - from > GATES[0] {
                    let m = f64::midpoint(from, to);
                    (from, to) = (m - WIDE_GATE / 2.0, m + WIDE_GATE / 2.0);
                    (parts[k - 1].1, parts[k].0) = (from, to);
                }
                self.gate(ground, n, line, (from, to), height)?;
                gates.push(json!({ "side": side.name(), "width": round(to - from) }));
            }
            for part in parts {
                walls.push(self.garden_wall(ground, n, line, (part, WALL), height)?);
            }
        }
        self.found(ground, "under_walls", &walls, 0.4)?;
        let mut answer = Map::new();
        answer.insert("height".into(), json!(round(height)));
        answer.insert("walls".into(), json!(walls.len()));
        if !gates.is_empty() {
            answer.insert("gates".into(), json!(gates));
        }
        Ok(answer)
    }

    /// The door from the room to its terrace: the one that is there, or a new one.
    fn terrace_door(
        &mut self,
        ground: &Ground,
        spot: &Spot,
        rooms: &[OuterWall],
    ) -> Result<String, String> {
        let n = spot.side.direction();
        let along = reach(spot.rect, n).1;
        let there = |o: &&Opening| {
            o.side == spot.side && {
                let t = tangent(n, o.at);
                t > along.0 && t < along.1
            }
        };
        if let Some(door) = ground.openings.iter().filter(there).find(|o| o.door) {
            return Ok(door.name.clone());
        }
        let (_, edge, span) = rooms
            .iter()
            .filter(|(_, e, _)| e.side() == spot.side)
            .max_by(|a, b| (a.2.1 - a.2.0).total_cmp(&(b.2.1 - b.2.0)))
            .ok_or("the wall is gone")?;
        let window = ground
            .openings
            .iter()
            .filter(there)
            .max_by(|a, b| a.half.total_cmp(&b.half));
        let ends = [along.0, along.1].map(|t| {
            let p = if n[0].abs() > 0.5 {
                [edge.a[0], t]
            } else {
                [t, edge.a[1]]
            };
            dot(super::layout::sub(p, edge.a), edge.direction())
        });
        let from = ends[0].min(ends[1]);
        let door = self.balcony_door(
            ground.storey,
            edge,
            *span,
            (from, along.1 - along.0),
            window.map(|w| w.id),
        )?;
        Ok(self.name_of(door))
    }

    /// The rectangle an outbuilding covers, without its driveway.
    fn body(&self, old: &Outbuilding) -> Option<Rect> {
        let snapshot = self.workspace.snapshot();
        let of = |key: &str| -> Vec<Vec<P>> {
            old.parts
                .iter()
                .filter(|p| spatial::type_of(&snapshot, **p).as_deref() == Some(key))
                .filter_map(|p| {
                    let object = spatial::get(&snapshot, *p)?;
                    match key {
                        types::WALL => {
                            Some(Wall::of(&snapshot, &object)?.plain_footprint().to_vec())
                        }
                        types::ROOF => Roof::from_values(&object.values)?.footprint_in(&snapshot),
                        _ => floor_outline(&snapshot, *p),
                    }
                })
                .collect()
        };
        let key = match old.kind {
            Kind::GardenWall | Kind::BoundaryWall => types::WALL,
            Kind::Terrace | Kind::Pool => types::FLOOR,
            Kind::Garage | Kind::Carport | Kind::Veranda => types::ROOF,
        };
        Rect::of(of(key).into_iter().flatten())
    }

    /// The wish that an outbuilding answers as it stands.
    fn as_built(&self, ground: &Ground, old: &Outbuilding) -> Option<Wish> {
        let snapshot = self.workspace.snapshot();
        let of = |key: &str| -> Vec<ObjectId> {
            old.parts
                .iter()
                .copied()
                .filter(|p| spatial::type_of(&snapshot, *p).as_deref() == Some(key))
                .collect()
        };
        let walls: Vec<Wall> = of(types::WALL)
            .iter()
            .filter_map(|w| Wall::of(&snapshot, &*spatial::get(&snapshot, *w)?))
            .collect();
        let roof = of(types::ROOF)
            .first()
            .and_then(|r| Roof::from_values(&spatial::get(&snapshot, *r)?.values));
        let mut wish = Wish {
            kind: old.kind,
            side: None,
            room: None,
            width: None,
            length: None,
            height: roof
                .as_ref()
                .map(|r| r.base_offset)
                .or(walls.first().map(|w| w.height)),
            distance: None,
            near: None,
            name: old.name.clone(),
        };
        if old.kind == Kind::BoundaryWall {
            let n = |s: Side| s.direction();
            let field = Rect::of(ground.plot.as_ref()?.iter().copied())?;
            let on = |s: &Side| {
                walls.iter().any(|w| {
                    [w.start, w.end]
                        .iter()
                        .all(|p| (dot(*p, n(*s)) - reach(field, n(*s)).0.1).abs() < WALL)
                })
            };
            let sides: Vec<Side> = Side::ALL.into_iter().filter(on).collect();
            wish.side = <[Side; 1]>::try_from(sides).ok().map(|[s]| s);
            return Some(wish);
        }
        let body = self.body(old)?;
        // It is on the side where it is farthest from the house.
        let gap = |s: Side| {
            let n = s.direction();
            reach(body, n).0.0 - reach(ground.around, n).0.1
        };
        let onto = ground.facades.iter().find(|f| {
            let n = f.side.direction();
            let (out, along) = reach(body, n);
            (out.0 - f.face).abs() < 0.05 && along.0 < f.span.1 && along.1 > f.span.0
        });
        let side = onto.map_or_else(
            || {
                Side::ALL
                    .into_iter()
                    .max_by(|a, b| gap(*a).total_cmp(&gap(*b)))
            },
            |f| Some(f.side),
        )?;
        let n = side.direction();
        let (out, along) = reach(body, n);
        let (deep, long) = (out.1 - out.0, along.1 - along.0);
        let rim = 2.0 * COPING;
        (wish.width, wish.length) = match old.kind {
            Kind::Garage | Kind::Carport if dot(n, ground.street).abs() < 0.5 => {
                (Some(deep), Some(long))
            }
            Kind::Pool => (Some(deep.min(long) - rim), Some(deep.max(long) - rim)),
            Kind::GardenWall => (None, Some(long)),
            _ => (Some(long), Some(deep)),
        };
        wish.distance = Some(if onto.is_some() { 0.0 } else { gap(side) });
        wish.side = Some(side);
        wish.near = Some(body.middle());
        Some(wish)
    }

    /// The outbuildings on a storey for its plan.
    pub(super) fn outbuildings_on(&self, storey: ObjectId) -> Vec<String> {
        let snapshot = self.workspace.snapshot();
        outside::all(&snapshot)
            .into_iter()
            .filter(|o| {
                o.parts.iter().any(|p| {
                    spatial::get(&snapshot, *p).is_some_and(|o| o.header.owner == Some(storey))
                })
            })
            .map(|o| o.name)
            .collect()
    }

    /// The parts of all outbuildings, and those of them that stand at or before the facade whose
    /// inner face is at `cut` and go along with it. The ways from those to the street, last, only
    /// get longer or shorter.
    pub(super) fn carried(
        &self,
        building: ObjectId,
        (side, cut, by): (Side, f64, f64),
    ) -> Result<[Vec<ObjectId>; 3], String> {
        let all = outside::all(&self.workspace.snapshot());
        if all.is_empty() {
            return Ok([Vec::new(), Vec::new(), Vec::new()]);
        }
        let n = side.direction();
        let ground = self.ground(building, None)?;
        let last = ground.plot.iter().flatten().map(|p| dot(*p, n));
        let last = last.fold(f64::MIN, f64::max);
        let mut out = [Vec::new(), Vec::new(), Vec::new()];
        let face = reach(ground.around, n).0.1;
        for old in all {
            out[0].extend(old.parts.iter().copied());
            let Some(body) = self.body(&old).filter(|_| old.kind != Kind::BoundaryWall) else {
                continue;
            };
            let (deep, _) = reach(body, n);
            if deep.0 < cut {
                continue;
            }
            if deep.0 > face + 0.05 {
                let gap = deep.0 - face;
                if by > gap - 0.05 {
                    return Err(format!(
                        "{} is in the way: {} m are free up to it",
                        old.name,
                        round(gap)
                    ));
                }
                continue;
            }
            if ground.plot.is_some() && deep.1 + by > last + 0.01 {
                return Err(format!(
                    "{} would leave the plot; make it smaller, put it elsewhere or remove it \
                     first with `change_outbuilding`",
                    old.name
                ));
            }
            let snapshot = self.workspace.snapshot();
            // A door goes along with its wall.
            let parts = old.parts.into_iter();
            let parts =
                parts.filter(|p| spatial::type_of(&snapshot, *p).as_deref() != Some(types::DOOR));
            let (ways, rest): (Vec<_>, Vec<_>) = parts.partition(|p| {
                dot(n, ground.street) > 0.5
                    && spatial::type_of(&snapshot, *p).as_deref() == Some(types::FLOOR)
                    && spatial::get(&snapshot, *p).is_some_and(|f| site::is_paving(&snapshot, &f))
            });
            out[1].extend(rest);
            out[2].extend(ways);
        }
        Ok(out)
    }
}

fn near(a: P, b: P) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < 0.01
}

/// Whether a point is in a polygon or on its edge.
fn on(polygon: &[P], p: P) -> bool {
    [[0.05, 0.05], [0.05, -0.05], [-0.05, 0.05], [-0.05, -0.05]]
        .iter()
        .any(|d| inside(polygon, plus(p, *d, 1.0)))
}

/// The least width and length of a kind.
fn least(kind: Kind) -> (f64, f64) {
    match kind {
        Kind::Garage => (2.6, 4.5),
        Kind::Carport => (2.4, 4.0),
        Kind::Terrace | Kind::Veranda => (1.5, 1.2),
        Kind::Pool => (1.5, 2.0),
        Kind::GardenWall | Kind::BoundaryWall => (0.1, 0.5),
    }
}

/// The sizes up to the one that is wanted, the largest first and no slit before a square one.
fn smaller(wish: &Wish) -> Vec<(f64, f64)> {
    if wish.car() {
        let open = Wish {
            width: None,
            length: None,
            ..wish.clone()
        };
        return open.sizes(f64::MAX);
    }
    let least = least(wish.kind);
    let usual = wish.sizes(f64::MAX).first().copied().unwrap_or(least);
    let down = |from: f64, to: f64| -> Vec<f64> {
        let step = ((from - to) / 5.0).ceil().max(1.0) / 2.0;
        let steps = std::iter::successors(Some(from), |v| Some(v - step));
        let mut all: Vec<f64> = steps.take_while(|v| *v > to + 1e-6).collect();
        all.push(to);
        all
    };
    let widths = if wish.kind == Kind::GardenWall {
        vec![WALL]
    } else {
        down(usual.0, least.0)
    };
    let mut out: Vec<(f64, f64)> = Vec::new();
    for width in widths {
        out.extend(down(usual.1, least.1).into_iter().map(|l| (width, l)));
    }
    let worth = |(w, l): &(f64, f64)| w * l * w.min(*l);
    out.sort_by(|a, b| worth(b).total_cmp(&worth(a)));
    out
}

/// Refuses sizes nobody can use.
fn usable(kind: Kind, [width, length, height, distance]: [Option<f64>; 4]) -> Result<(), String> {
    let least = least(kind);
    for (what, value, (low, high)) in [
        ("width", width, (least.0, 30.0)),
        ("length", length, (least.1, 100.0)),
        (
            "height",
            height,
            match kind {
                Kind::GardenWall | Kind::BoundaryWall => (0.3, 4.0),
                _ => (2.1, 6.0),
            },
        ),
        ("distance", distance, (0.0, 200.0)),
    ] {
        if value.is_some_and(|v| !(low..=high).contains(&v)) {
            return Err(format!("its {what} is between {low} and {high} m"));
        }
    }
    Ok(())
}

/// The straight parts of the facade that run along an axis, each as long as it goes.
fn facades(layout: &Layout) -> Vec<Facade> {
    let mut out: Vec<Facade> = Vec::new();
    for (at, region) in layout.regions.iter().enumerate() {
        for edge in &region.edges {
            let side = edge.side();
            let n = side.direction();
            let Some(wall) = layout.wall(edge.wall).filter(|w| !w.is_arc()) else {
                continue;
            };
            if dot(edge.outward(), n) < 0.9999 {
                continue;
            }
            for a in layout
                .across(at, edge)
                .iter()
                .filter(|a| a.region.is_none())
            {
                let ends =
                    [a.span.0, a.span.1].map(|t| tangent(n, plus(edge.a, edge.direction(), t)));
                // The walls at its ends belong to it too.
                let span = (
                    ends[0].min(ends[1]) - wall.thickness,
                    ends[0].max(ends[1]) + wall.thickness,
                );
                let ends = [wall.start, wall.end].map(|p| tangent(n, p));
                let joins = (ends[0].min(ends[1]), ends[0].max(ends[1]));
                let face = dot(edge.a, n) + wall.thickness;
                let same = out.iter_mut().find(|f| {
                    f.side == side
                        && (f.face - face).abs() < 0.01
                        && f.span.0 <= span.1
                        && f.span.1 >= span.0
                });
                match same {
                    Some(f) => {
                        f.span = (f.span.0.min(span.0), f.span.1.max(span.1));
                        f.joins = (f.joins.0.min(joins.0), f.joins.1.max(joins.1));
                    }
                    None => out.push(Facade {
                        side,
                        face,
                        line: dot(wall.start, n),
                        span,
                        joins,
                    }),
                }
            }
        }
    }
    out
}

/// The walls and roofs of the outbuildings but one, from above; a wall around the plot is open at
/// its gates.
fn outlines(snapshot: &Snapshot, but: Option<&Outbuilding>) -> Vec<(Kind, String, Vec<P>)> {
    let outline = |part: ObjectId, open: bool| {
        let object = spatial::get(snapshot, part)?;
        match spatial::type_of(snapshot, part)?.as_str() {
            types::WALL if open && !insert::hosted(snapshot, part).is_empty() => None,
            types::WALL => Some(Wall::of(snapshot, &object)?.plain_footprint().to_vec()),
            types::ROOF => Roof::from_values(&object.values)?.footprint_in(snapshot),
            _ => None,
        }
    };
    let mut out = Vec::new();
    for other in outside::all(snapshot) {
        if but.is_none_or(|b| b.id != other.id) {
            let open = other.kind == Kind::BoundaryWall;
            let points = other.parts.iter().filter_map(|p| outline(*p, open));
            out.extend(points.map(|p| (other.kind, other.name.clone(), p)));
        }
    }
    out
}

/// A refusal that says what works instead.
fn next_places(ground: &Ground, wish: &Wish, rooms: &[(Side, (f64, f64))], why: &str) -> String {
    let mut found: Vec<String> = Vec::new();
    let tell = |spot: &Spot, side: Side, distance: Option<f64>| {
        let distance = match distance {
            Some(d) if d > 0.0 => format!(", distance {d}"),
            _ => String::new(),
        };
        format!(
            "side {}, width {}, length {}{distance}",
            side.name(),
            round(spot.size.0),
            round(spot.size.1)
        )
    };
    // The largest one on the side that is wanted, then on the others.
    let mut sides = Side::ALL.to_vec();
    sides.sort_by_key(|s| wish.side != Some(*s));
    let sizes = smaller(wish);
    for side in sides {
        let mut spots = sizes.iter().map(|s| ground.place(wish, side, *s, rooms));
        found.extend(
            spots
                .find_map(Result::ok)
                .map(|s| tell(&s, side, wish.distance)),
        );
    }
    found.truncate(NEXT);
    // Apart from the house.
    let apart = Wish {
        side: None,
        distance: None,
        width: None,
        length: None,
        near: None,
        ..wish.clone()
    };
    let tries = [
        apart.clone(),
        Wish {
            distance: Some(1.0),
            ..apart
        },
    ];
    let tries = tries
        .into_iter()
        .take(match (wish.attached(), found.is_empty()) {
            (true, _) => 2,
            (false, true) => 1,
            (false, false) => 0,
        });
    for other in tries {
        for side in Side::ALL {
            if found.len() == NEXT {
                continue;
            }
            let one = Wish {
                side: Some(side),
                ..other.clone()
            };
            let Ok(spot) = ground.find(&one, rooms) else {
                continue;
            };
            let text = tell(&spot, side, one.distance);
            if !found.contains(&text) {
                found.push(text);
            }
        }
    }
    if found.is_empty() {
        let (w, l) = least(wish.kind);
        format!(
            "there is no space for it on the plot, not even for {w} x {l} m; in the way is {why}. \
             Make the plot larger or take another kind"
        )
    } else {
        format!(
            "it does not fit there; in the way is {why}. What fits: {}",
            found.join("; ")
        )
    }
}
