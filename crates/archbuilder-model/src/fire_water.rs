//! Water against fire: where sprinkler heads and hose cabinets go, what flow, pressure and store
//! of water they ask for, and which rooms they leave out.
//!
//! The figures follow the methods of EN 12845 for sprinklers and EN 671 for hose reels: a hazard
//! class gives the density, the area that burns, the area of a head and how long the water has to
//! last. Everything is read from the model; only [`Rules`] are kept. It is a help for the
//! designer and never a statement of compliance.

use std::collections::BTreeSet;

use arc_base::ObjectId;
use arc_doc::Snapshot;
use serde::{Deserialize, Serialize};

use crate::family::loaded::{self, Component};
use crate::floor::Boundary;
use crate::pick::segment_distance;
use crate::pressure::{self, Circuit};
use crate::room::{self, Entry, State};
use crate::run::Class;
use crate::types::{self, COMPONENT, project};
use crate::{spatial, travel};

type P = [f64; 2];

/// The longest text the rules are kept as.
pub const MAX_BYTES: u64 = 512;
/// The flows of a hose reel allowed, in litres per minute.
pub const HOSE_RANGE: (f64, f64) = (30.0, 1000.0);
/// How many hose reels may be counted at once.
pub const HOSES_RANGE: (u32, u32) = (0, 6);
/// How far a hose may reach, in meters.
pub const REACH_RANGE: (f64, f64) = (10.0, 60.0);
/// The pressure from which on a terminal of fire water is a hose, in pascals, when its family does
/// not say what it is.
const HOSE_PRESSURE: f64 = 200_000.0;
/// The least distance of a head to a wall, in meters.
const WALL: f64 = 0.1;
/// The grid the coverage is looked at on, in meters.
const LOOK: f64 = 0.4;
/// The clear width of the way with a hose, in meters.
const WAY: f64 = 0.6;
/// Rooms smaller than this are left out, in square meters.
const LEAST_ROOM: f64 = 1.5;
/// The most heads of one room.
const MOST: usize = 5_000;

/// How much there is to burn, by the classes of EN 12845.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hazard {
    /// Little that burns, in small rooms: offices and schools.
    Light,
    /// Ordinary hazard, group 1: homes, hotels, hospitals.
    #[default]
    Ordinary1,
    /// Group 2: garages, workshops, laboratories.
    Ordinary2,
    /// Group 3: shops, department stores, small stores.
    Ordinary3,
    /// Group 4: cinemas, theaters, large halls.
    Ordinary4,
    /// High hazard of a process.
    High,
}

impl Hazard {
    /// All classes.
    pub const ALL: [Self; 6] = [
        Self::Light,
        Self::Ordinary1,
        Self::Ordinary2,
        Self::Ordinary3,
        Self::Ordinary4,
        Self::High,
    ];

    /// The name in commands.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Ordinary1 => "ordinary1",
            Self::Ordinary2 => "ordinary2",
            Self::Ordinary3 => "ordinary3",
            Self::Ordinary4 => "ordinary4",
            Self::High => "high",
        }
    }

    /// The class named `text`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|h| h.name() == text)
    }

    /// The water on a square meter, in millimeters per minute.
    #[must_use]
    pub const fn density(self) -> f64 {
        match self {
            Self::Light => 2.25,
            Self::High => 7.5,
            _ => 5.0,
        }
    }

    /// The area that burns at once, in square meters.
    #[must_use]
    pub const fn area(self) -> f64 {
        match self {
            Self::Light => 84.0,
            Self::Ordinary1 => 72.0,
            Self::Ordinary2 => 144.0,
            Self::Ordinary3 => 216.0,
            Self::Ordinary4 => 360.0,
            Self::High => 260.0,
        }
    }

    /// The largest area of one head, in square meters.
    #[must_use]
    pub const fn per_head(self) -> f64 {
        match self {
            Self::Light => 21.0,
            Self::High => 9.0,
            _ => 12.0,
        }
    }

    /// The largest distance between two heads, in meters; to a wall it is half of it.
    #[must_use]
    pub const fn spacing(self) -> f64 {
        match self {
            Self::Light => 4.6,
            Self::High => 3.7,
            _ => 4.0,
        }
    }

    /// The size number of a head: litres per minute at one bar.
    #[must_use]
    pub const fn factor(self) -> f64 {
        match self {
            Self::Light => 57.0,
            _ => 80.0,
        }
    }

    /// The least pressure at a head, in bar.
    const fn least_bar(self) -> f64 {
        match self {
            Self::Light => 0.7,
            Self::High => 0.5,
            _ => 0.35,
        }
    }

    /// How long the water has to last, in minutes.
    #[must_use]
    pub const fn minutes(self) -> f64 {
        match self {
            Self::Light => 30.0,
            Self::High => 90.0,
            _ => 60.0,
        }
    }

    /// The flow of a head, in litres per minute.
    #[must_use]
    pub fn head_flow(self) -> f64 {
        (self.density() * self.per_head()).max(self.factor() * self.least_bar().sqrt())
    }

    /// The pressure a head needs for its flow, in pascals.
    #[must_use]
    pub fn head_pressure(self) -> f64 {
        (self.head_flow() / self.factor()).powi(2) * 100_000.0
    }

    /// The heads that open at once.
    #[must_use]
    pub fn open_heads(self) -> f64 {
        (self.area() / self.per_head()).ceil()
    }
}

/// What the calculation goes by.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    /// The hazard class.
    pub hazard: Hazard,
    /// The flow of a hose reel, in litres per minute.
    pub hose: f64,
    /// The hose reels used at once.
    pub hoses: u32,
    /// How far a hose reaches along the way, in meters.
    pub reach: f64,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            hazard: Hazard::default(),
            hose: 100.0,
            hoses: 2,
            reach: 30.0,
        }
    }
}

impl Rules {
    /// Whether the project can keep them.
    #[must_use]
    pub fn valid(&self) -> bool {
        (HOSE_RANGE.0..=HOSE_RANGE.1).contains(&self.hose)
            && (HOSES_RANGE.0..=HOSES_RANGE.1).contains(&self.hoses)
            && (REACH_RANGE.0..=REACH_RANGE.1).contains(&self.reach)
    }

    /// The most that flows at once to terminals that would take `heads` and `hoses` litres per
    /// second together if all of them were open.
    #[must_use]
    pub fn at_once(&self, heads: f64, hoses: f64) -> f64 {
        let open = self.hazard.open_heads() * self.hazard.head_flow() / 60.0;
        heads.min(open) + hoses.min(f64::from(self.hoses) * self.hose / 60.0)
    }
}

/// The rules of the project; the usual ones when it has none.
#[must_use]
pub fn of(snapshot: &Snapshot) -> Rules {
    spatial::project(snapshot)
        .and_then(|p| serde_json::from_str(types::text(&p.values, project::FIRE_WATER)?).ok())
        .filter(Rules::valid)
        .unwrap_or_default()
}

/// Whether a terminal of fire water with the kind `named` and the pressure it needs is a hose.
#[must_use]
pub fn is_hose(named: &str, pressure: Option<f64>) -> bool {
    match named.trim() {
        n if n.eq_ignore_ascii_case("HOSEREEL") => true,
        n if n.eq_ignore_ascii_case("SPRINKLER") => false,
        _ => pressure.is_some_and(|p| p >= HOSE_PRESSURE),
    }
}

fn apart(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The points of a grid of `step` over the box of `points`, each half a step from its sides.
fn grid(points: &[P], step: P) -> Vec<P> {
    let low = |k: usize| points.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min);
    let high = |k: usize| {
        points
            .iter()
            .map(|p| p[k])
            .fold(f64::NEG_INFINITY, f64::max)
    };
    let line = |k: usize| -> Vec<f64> {
        let (lo, length) = (low(k), high(k) - low(k));
        if !length.is_finite() || length <= 0.0 {
            return Vec::new();
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "bounded by the most heads of a room"
        )]
        let n = (length / step[k] - 1.0e-6).ceil().clamp(1.0, 5_000.0) as u32;
        let each = length / f64::from(n);
        (0..n).map(|i| lo + each * (f64::from(i) + 0.5)).collect()
    };
    let ys = line(1);
    line(0)
        .into_iter()
        .flat_map(|x| ys.iter().map(move |y| [x, *y]))
        .take(MOST * 200)
        .collect()
}

/// How far `p` is from the nearest edge of `loops`.
fn to_edge(loops: &[Vec<P>], p: P) -> f64 {
    loops
        .iter()
        .flat_map(|l| l.iter().zip(l.iter().cycle().skip(1)))
        .map(|(a, b)| segment_distance(*a, *b, p))
        .fold(f64::INFINITY, f64::min)
}

/// Half the diagonal of the largest field of a head.
fn reach_of(hazard: Hazard) -> f64 {
    hazard.spacing() * std::f64::consts::FRAC_1_SQRT_2
}

/// The points of `boundary` that lie farther than `reach` from every one of `heads`, on the grid
/// it is looked at with, and the number of all points.
pub(crate) fn uncovered(boundary: &Boundary, reach: f64, heads: &[P]) -> (Vec<P>, usize) {
    let reach = reach + 0.01;
    let all: Vec<P> = boundary
        .loops
        .first()
        .map(|outer| grid(outer, [LOOK; 2]))
        .unwrap_or_default()
        .into_iter()
        .filter(|p| boundary.contains(*p))
        .collect();
    let count = all.len();
    let open = all
        .into_iter()
        .filter(|p| !heads.iter().any(|h| apart(*h, *p) <= reach))
        .collect();
    (open, count)
}

/// Where the heads of a room with `boundary` go: a grid along its longest wall, and one more head
/// in each corner of the room the grid leaves out.
#[must_use]
pub fn heads(boundary: &Boundary, hazard: Hazard) -> Vec<P> {
    spread(boundary, hazard.spacing(), hazard.per_head())
}

/// Points over a room with `boundary` no farther apart than `most`, each with a field of at most
/// `area` square meters: see [`heads`].
#[must_use]
pub fn spread(boundary: &Boundary, most: f64, area: f64) -> Vec<P> {
    let Some(outer) = boundary.loops.first() else {
        return Vec::new();
    };
    let turn = longest_edge(outer);
    let (s, c) = turn.sin_cos();
    let into = |p: P| [p[0] * c + p[1] * s, p[1] * c - p[0] * s];
    let back = |p: P| [p[0] * c - p[1] * s, p[0] * s + p[1] * c];
    let turned: Vec<P> = outer.iter().map(|p| into(*p)).collect();
    // The grid with the fewest heads whose fields are not larger than a head may have.
    let side = |k: usize| {
        let all = turned.iter().map(|p| p[k]);
        all.clone().fold(f64::NEG_INFINITY, f64::max) - all.fold(f64::INFINITY, f64::min)
    };
    let (wide, deep) = (side(0), side(1));
    let best = (1..=40_u32)
        .map(|n| wide / f64::from(n))
        .filter(|x| *x <= most + 1.0e-9)
        .map(|x| {
            let y = most.min(area / x);
            (
                (wide / x).round() * (deep / y - 1.0e-6).ceil().max(1.0),
                [x, y],
            )
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or([most, area / most], |b| b.1);
    let mut out: Vec<P> = grid(&turned, best)
        .into_iter()
        .map(back)
        .filter(|p| boundary.contains(*p) && to_edge(&boundary.loops, *p) >= WALL)
        .take(MOST)
        .collect();
    while out.len() < MOST {
        let (open, count) = uncovered(boundary, most * std::f64::consts::FRAC_1_SQRT_2, &out);
        // What is left of a corner is smaller than the points it is looked at with.
        if open.len() * 200 <= count {
            break;
        }
        let far = |p: &P| {
            let near = out.iter().map(|h| apart(*h, *p)).fold(100.0, f64::min);
            near.min(to_edge(&boundary.loops, *p) * 4.0)
        };
        let next = open
            .iter()
            .filter(|p| to_edge(&boundary.loops, **p) >= WALL)
            .max_by(|a, b| far(a).total_cmp(&far(b)))
            .copied();
        let Some(next) = next else {
            break;
        };
        out.push(next);
    }
    out
}

/// The direction of the longest edge of `ring`, between 0 and a quarter turn.
#[must_use]
pub fn longest_edge(ring: &[P]) -> f64 {
    ring.iter()
        .zip(ring.iter().cycle().skip(1))
        .max_by(|(a, b), (c, d)| apart(**a, **b).total_cmp(&apart(**c, **d)))
        .map_or(0.0, |(a, b)| {
            let turn = (b[1] - a[1]).atan2(b[0] - a[0]);
            let quarter = std::f64::consts::FRAC_PI_2;
            let rest = turn.rem_euclid(quarter);
            // Just under a quarter turn is no turn.
            if quarter - rest < 1.0e-6 { 0.0 } else { rest }
        })
}

/// The rooms of `storey` that water is laid to.
#[must_use]
pub fn rooms(snapshot: &Snapshot, storey: ObjectId) -> Vec<Entry> {
    room::of_storey(snapshot, storey)
        .into_iter()
        .filter(|r| r.state() == State::Enclosed && r.area().is_some_and(|a| a >= LEAST_ROOM))
        .collect()
}

/// A room the water does not reach well.
#[derive(Debug, Clone, PartialEq)]
pub struct Lack {
    /// The room.
    pub room: ObjectId,
    /// Its name.
    pub name: String,
    /// The share of its floor farther from a head than it may be; 1 without a head.
    pub open: f64,
    /// The heads it needs and those it has.
    pub needed: usize,
    /// The heads it has.
    pub there: usize,
    /// The longest way from it to a hose cabinet when that is too far, in meters; infinite
    /// without a way.
    pub far: Option<f64>,
}

/// The fire water of one storey.
#[derive(Debug, Clone, PartialEq)]
pub struct Floor {
    /// The storey.
    pub storey: ObjectId,
    /// Its name.
    pub name: String,
    /// The area of its rooms, in square meters.
    pub area: f64,
    /// The sprinkler heads on it.
    pub heads: usize,
    /// The hose cabinets on it.
    pub cabinets: usize,
    /// The rooms with too little.
    pub lacks: Vec<Lack>,
}

/// What the calculation gives.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    /// What it went by.
    pub rules: Rules,
    /// The storeys with rooms, from the lowest up.
    pub floors: Vec<Floor>,
    /// The flow of the heads that open at once, in litres per minute.
    pub head_flow: f64,
    /// The flow of the hoses used at once, in litres per minute.
    pub hose_flow: f64,
    /// The water to be kept, in cubic meters.
    pub store: f64,
    /// The networks of fire water with the pressure they need at their source.
    pub circuits: Vec<Circuit>,
}

/// The heads and cabinets of a storey: where they are, and whether they are a cabinet.
#[must_use]
pub fn terminals(snapshot: &Snapshot, storey: ObjectId) -> Vec<(ObjectId, P, bool)> {
    spatial::children(snapshot, COMPONENT, storey)
        .iter()
        .filter_map(|o| {
            let component = Component::of(o)?;
            let resolved = loaded::resolve(snapshot, &component).ok()?;
            let header = &resolved.definition.header;
            (header.category == crate::family::def::Category::Sprinkler
                && !header.ifc_type.eq_ignore_ascii_case("FIREEXTINGUISHER"))
            .then(|| {
                let hose = is_hose(&header.ifc_type, None);
                (o.id, component.origin, hose)
            })
        })
        .collect()
}

fn floor_of(snapshot: &Snapshot, storey: &spatial::StoreyLevel, rules: &Rules) -> Option<Floor> {
    let id = storey.storey.id;
    let rooms = rooms(snapshot, id);
    if rooms.is_empty() {
        return None;
    }
    let all = terminals(snapshot, id);
    let of = |hose: bool| -> Vec<P> { all.iter().filter(|t| t.2 == hose).map(|t| t.1).collect() };
    let (heads_there, cabinets) = (of(false), of(true));
    let boundaries: Vec<Boundary> = rooms.iter().map(|r| r.footprint.boundary()).collect();
    let far = if cabinets.is_empty() {
        vec![None; rooms.len()]
    } else {
        travel::farthest(snapshot, id, WAY, &boundaries, &cabinets)
    };
    let lacks = rooms
        .iter()
        .zip(&boundaries)
        .zip(far)
        .filter_map(|((r, boundary), far)| {
            let inside: Vec<P> = heads_there
                .iter()
                .copied()
                .filter(|p| boundary.contains(*p))
                .collect();
            let needed = heads(boundary, rules.hazard).len();
            let (open, count) = uncovered(boundary, reach_of(rules.hazard), &inside);
            #[expect(clippy::cast_precision_loss, reason = "a count of points")]
            let open = open.len() as f64 / count.max(1) as f64;
            let far = far.filter(|f| *f > rules.reach);
            // A storey without any head has no sprinklers; that is not a finding of each room.
            let bare = heads_there.is_empty() || open <= 0.02;
            (!bare || far.is_some()).then(|| Lack {
                room: r.id,
                name: r.room.name.clone(),
                open: if heads_there.is_empty() { 0.0 } else { open },
                needed,
                there: inside.len(),
                far,
            })
        })
        .collect();
    Some(Floor {
        storey: id,
        name: types::text(&storey.storey.values, types::storey::NAME)
            .unwrap_or_default()
            .to_owned(),
        area: rooms.iter().filter_map(Entry::area).sum(),
        heads: heads_there.len(),
        cabinets: cabinets.len(),
        lacks,
    })
}

/// The fire water of the project.
#[must_use]
pub fn report(snapshot: &Snapshot) -> Report {
    let rules = of(snapshot);
    let floors: Vec<Floor> = spatial::buildings(snapshot)
        .iter()
        .flat_map(|b| spatial::storeys(snapshot, b.id))
        .filter_map(|s| floor_of(snapshot, &s, &rules))
        .collect();
    let all = |count: fn(&Floor) -> usize| {
        let sum: usize = floors.iter().map(count).sum();
        f64::from(u32::try_from(sum).unwrap_or(u32::MAX))
    };
    let head_flow = rules.hazard.open_heads().min(all(|f| f.heads)) * rules.hazard.head_flow();
    let hose_flow = f64::from(rules.hoses).min(all(|f| f.cabinets)) * rules.hose;
    let circuits = pressure::circuits(snapshot, None, &pressure::Options::default())
        .into_iter()
        .filter(|c| c.class == Some(Class::Fire))
        .collect();
    Report {
        rules,
        floors,
        head_flow,
        hose_flow,
        store: (head_flow + hose_flow) * rules.hazard.minutes() / 1000.0,
        circuits,
    }
}

/// Where hose cabinets go on `storey`, so that every room lies within the reach of a hose: points
/// on the walls of corridors and halls, else of any room, each with the direction into the room.
#[must_use]
pub fn cabinets(snapshot: &Snapshot, storey: ObjectId, rules: &Rules) -> Vec<(P, P)> {
    within_reach(snapshot, storey, rules.reach)
}

/// Whether the room is one that people pass through: a corridor, hall or stair.
pub(crate) fn is_common(room: &Entry) -> bool {
    const WORDS: [&str; 9] = [
        "corridor", "koridor", "hall", "hol", "lobby", "lobi", "landing", "stair", "merdiven",
    ];
    let name = crate::names::fold(&room.room.name);
    WORDS.iter().any(|w| name.contains(w))
}

/// Places on the walls of `room` clear of doors, windows and what stands or hangs there: a point
/// on the wall and the direction into the room.
#[must_use]
pub fn wall_places(room: &Entry, taken: &[(P, f64)]) -> Vec<(P, P)> {
    let boundary = room.footprint.boundary();
    let ring = &room.footprint.polygon;
    let mut out = Vec::new();
    for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        let long = apart(*a, *b);
        if long < 1.0 {
            continue;
        }
        for t in [0.5, 0.2, 0.8] {
            let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            let mut inward = [-(b[1] - a[1]) / long, (b[0] - a[0]) / long];
            if !boundary.contains([p[0] + inward[0] * 0.3, p[1] + inward[1] * 0.3]) {
                inward = [-inward[0], -inward[1]];
            }
            if taken.iter().all(|(d, half)| apart(*d, p) > half + 0.5) {
                out.push((p, inward));
            }
        }
    }
    out
}

/// The fewest places on the walls of `storey` found from which every room lies within `reach`
/// along the way: see [`cabinets`].
#[must_use]
pub fn within_reach(snapshot: &Snapshot, storey: ObjectId, reach: f64) -> Vec<(P, P)> {
    const MOST_TRIED: usize = 40;
    let rooms = rooms(snapshot, storey);
    let boundaries: Vec<Boundary> = rooms.iter().map(|r| r.footprint.boundary()).collect();
    let mut from: Vec<&Entry> = rooms.iter().filter(|r| is_common(r)).collect();
    if from.is_empty() {
        from = rooms.iter().collect();
    }
    let taken = taken(snapshot, storey);
    let tried: Vec<(P, P)> = from
        .into_iter()
        .flat_map(|room| wall_places(room, &taken))
        .collect();
    let step = tried.len().div_ceil(MOST_TRIED).max(1);
    let tried: Vec<(P, P)> = tried.into_iter().step_by(step).collect();
    // The rooms each of them reaches, by a point in front of it.
    let reached: Vec<BTreeSet<usize>> = tried
        .iter()
        .map(|(p, n)| {
            let front = [p[0] + n[0] * 0.5, p[1] + n[1] * 0.5];
            travel::farthest(snapshot, storey, WAY, &boundaries, &[front])
                .into_iter()
                .enumerate()
                .filter(|(_, far)| far.is_some_and(|f| f <= reach))
                .map(|(i, _)| i)
                .collect()
        })
        .collect();
    let mut left: BTreeSet<usize> = (0..rooms.len()).collect();
    let mut out = Vec::new();
    while !left.is_empty() {
        let best = reached
            .iter()
            .zip(&tried)
            .map(|(r, at)| (r.intersection(&left).count(), r, at))
            .filter(|(n, ..)| *n > 0)
            // The first of equals.
            .reduce(|a, b| if b.0 > a.0 { b } else { a });
        let Some((_, rooms, at)) = best else {
            break;
        };
        out.push(*at);
        left.retain(|i| !rooms.contains(i));
    }
    out
}

/// What takes the walls of a storey: the middles of the doors, windows and components, with half
/// the width of the opening.
#[must_use]
pub fn taken(snapshot: &Snapshot, storey: ObjectId) -> Vec<(P, f64)> {
    let things = spatial::children(snapshot, COMPONENT, storey);
    let things = things
        .iter()
        .filter_map(|o| Some((Component::of(o)?.origin, 0.0)));
    spatial::walls(snapshot, storey)
        .iter()
        .filter_map(|o| Some((o.id, crate::wall::Wall::of(snapshot, o)?)))
        .flat_map(|(id, wall)| {
            crate::insert::hosted(snapshot, id)
                .into_iter()
                .map(move |(_, i)| (wall.point_at(i.distance), i.width / 2.0))
        })
        .chain(things)
        .collect()
}

/// `p` moved a little along `line`, or across it, where it would hang on one of `taken` under the
/// same ceiling.
#[must_use]
pub fn beside(boundary: &Boundary, taken: &[P], p: P, line: P) -> P {
    const CLEAR: f64 = 0.45;
    let across = [-line[1], line[0]];
    [
        (line, 0.0),
        (line, 0.6),
        (line, -0.6),
        (across, 0.6),
        (across, -0.6),
    ]
    .into_iter()
    .map(|(d, by)| [p[0] + d[0] * by, p[1] + d[1] * by])
    .find(|q| {
        boundary.contains(*q)
            && to_edge(&boundary.loops, *q) >= WALL
            && taken.iter().all(|t| apart(*t, *q) >= CLEAR)
    })
    .unwrap_or(p)
}

/// Where the components of `storey` stand or hang.
#[must_use]
pub fn components(snapshot: &Snapshot, storey: ObjectId) -> Vec<P> {
    spatial::children(snapshot, COMPONENT, storey)
        .iter()
        .filter_map(|o| Some(Component::of(o)?.origin))
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::*;

    fn boundary(points: &[P]) -> Boundary {
        Boundary::polygons(vec![points.to_vec()])
    }

    #[test]
    fn heads_keep_the_distances_of_their_class() {
        let room = boundary(&[[0.0, 0.0], [10.0, 0.0], [10.0, 7.0], [0.0, 7.0]]);
        // Three by two fields of 3.33 by 3.5 m, 11.7 square meters each.
        let ordinary = heads(&room, Hazard::Ordinary1);
        assert_eq!(ordinary.len(), 6);
        assert!(ordinary.iter().all(|p| (p[0] - 1.6666).abs() < 0.01
            || (p[0] - 5.0).abs() < 0.01
            || (p[0] - 8.3333).abs() < 0.01));
        // Four fields of 5 by 3.5 m are too long for a light hazard.
        assert_eq!(heads(&room, Hazard::Light).len(), 6);
        assert_eq!(
            heads(
                &boundary(&[[0.0; 2], [3.0, 0.0], [3.0, 3.0], [0.0, 3.0]]),
                Hazard::High
            )
            .len(),
            1
        );
    }

    #[test]
    fn a_room_with_a_corner_is_covered_whole() {
        let room = boundary(&[
            [0.0, 0.0],
            [12.0, 0.0],
            [12.0, 2.0],
            [2.0, 2.0],
            [2.0, 9.0],
            [0.0, 9.0],
        ]);
        let heads = heads(&room, Hazard::Ordinary2);
        let (open, count) = uncovered(&room, reach_of(Hazard::Ordinary2), &heads);
        assert!(open.len() * 200 <= count, "{heads:?} {open:?}");
        assert!(heads.len() <= 8, "{heads:?}");
    }

    #[test]
    fn the_water_of_an_ordinary_hazard_by_hand() {
        let hazard = Hazard::Ordinary1;
        // 5 mm/min on 12 square meters; six heads on 72.
        assert!((hazard.head_flow() - 60.0).abs() < 1e-9);
        assert!((hazard.head_pressure() - 56_250.0).abs() < 1.0);
        assert!((hazard.open_heads() - 6.0).abs() < 1e-9);
        let rules = Rules::default();
        assert!((rules.at_once(50.0, 10.0) * 60.0 - 560.0).abs() < 1e-6);
        assert!((rules.at_once(1.0, 0.0) - 1.0).abs() < 1e-9);
    }
}
