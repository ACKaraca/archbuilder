//! The building as the structure and the services read it from the document: walls with their
//! openings, rooms with their use and the stairs, lifts and shafts, all turned so that most walls
//! run along x or y.

use std::sync::Arc;

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};
use archbuilder_model::wall::Wall;
use archbuilder_model::{elevator, insert, network, opening, phase, room, spatial, stair, types};

use super::Scene;
use crate::outside;
use crate::plan::Use;

/// A point in the turned frame, in meters.
pub(super) type P = [f64; 2];

/// Walls lower than this are parapets and screens, not walls of a storey.
const PARAPET: f64 = 1.8;

/// The turn between the document's axes and the building's.
#[derive(Clone, Copy)]
pub(super) struct Frame {
    cos: f64,
    sin: f64,
}

impl Frame {
    /// The point of the document in the turned frame.
    pub(super) fn local(self, p: [f64; 2]) -> P {
        round([
            p[0] * self.cos + p[1] * self.sin,
            p[1] * self.cos - p[0] * self.sin,
        ])
    }

    /// The angle of the turn, in radians.
    pub(super) fn turn(self) -> f64 {
        self.sin.atan2(self.cos)
    }

    /// The point in the document.
    pub(super) fn world(self, p: P) -> [f64; 2] {
        round([
            p[0] * self.cos - p[1] * self.sin,
            p[0] * self.sin + p[1] * self.cos,
        ])
    }
}

fn round(p: [f64; 2]) -> [f64; 2] {
    // Tenths of a millimetre, so that a turn and back gives the same point.
    p.map(|v| (v * 10_000.0).round() / 10_000.0)
}

/// An opening of a wall, as distances along it.
pub(super) struct Hole {
    pub from: f64,
    pub to: f64,
    pub window: bool,
}

/// A straight piece of a wall, by its middle line.
pub(super) struct Seg {
    pub id: ObjectId,
    pub a: P,
    pub b: P,
    pub thickness: f64,
    pub height: f64,
    pub holes: Vec<Hole>,
    /// The unit vector toward the inside when the wall is part of the facade.
    pub inward: Option<P>,
    /// Whether the piece is the whole wall.
    pub whole: bool,
}

impl Seg {
    pub(super) fn length(&self) -> f64 {
        dist(self.a, self.b)
    }

    pub(super) fn dir(&self) -> P {
        let l = self.length().max(1.0e-9);
        [(self.b[0] - self.a[0]) / l, (self.b[1] - self.a[1]) / l]
    }

    /// The distance along the piece and the distance from its line of the point `p`.
    pub(super) fn project(&self, p: P) -> (f64, f64) {
        let d = self.dir();
        let v = [p[0] - self.a[0], p[1] - self.a[1]];
        (v[0] * d[0] + v[1] * d[1], (v[0] * d[1] - v[1] * d[0]).abs())
    }

    /// The nearest point of the middle line.
    pub(super) fn nearest(&self, p: P) -> P {
        let t = self.project(p).0.clamp(0.0, self.length());
        self.at(t)
    }

    pub(super) fn at(&self, t: f64) -> P {
        let d = self.dir();
        round([self.a[0] + d[0] * t, self.a[1] + d[1] * t])
    }
}

pub(super) struct Area {
    pub use_: Use,
    /// The dwelling or department.
    pub unit: Option<String>,
    pub polygon: Vec<P>,
    /// Courts and other closed loops of walls inside the outline.
    pub holes: Vec<Vec<P>>,
}

impl Area {
    pub(super) fn contains(&self, p: P) -> bool {
        inside(&self.polygon, p) && !self.holes.iter().any(|h| inside(h, p))
    }
}

pub(super) struct Level {
    pub id: ObjectId,
    pub elevation: f64,
    pub height: f64,
    /// Whether a level of the building is above.
    pub roofed: bool,
    pub walls: Vec<Seg>,
    pub rooms: Vec<Area>,
    /// Stairs, lifts and shafts.
    pub voids: Vec<(Use, Vec<P>)>,
    /// Where sanitary objects take their pipes.
    pub fixtures: Vec<P>,
}

impl Level {
    /// The distance from `p` to the middle line of the nearest wall, less half its thickness.
    pub(super) fn wall_gap(&self, p: P) -> f64 {
        self.walls
            .iter()
            .map(|w| dist(p, w.nearest(p)) - w.thickness / 2.0)
            .fold(f64::INFINITY, f64::min)
    }

    /// Whether the storey reaches the point.
    pub(super) fn covers(&self, p: P) -> bool {
        if self.wall_gap(p) < 0.3
            || self.rooms.iter().any(|r| r.contains(p))
            || self.voids.iter().any(|v| inside(&v.1, p))
        {
            return true;
        }
        if !self.rooms.is_empty() {
            return false;
        }
        // Without rooms: walls on all four sides.
        let hit = |d: P| {
            self.walls
                .iter()
                .any(|w| crosses(p, [p[0] + d[0] * 1.0e4, p[1] + d[1] * 1.0e4], w.a, w.b))
        };
        [[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0]]
            .into_iter()
            .all(hit)
    }

    /// The lower left and upper right corner of the walls.
    pub(super) fn bounds(&self) -> (P, P) {
        let mut low = [f64::INFINITY; 2];
        let mut high = [f64::NEG_INFINITY; 2];
        for p in self.walls.iter().flat_map(|w| [w.a, w.b]) {
            low = [low[0].min(p[0]), low[1].min(p[1])];
            high = [high[0].max(p[0]), high[1].max(p[1])];
        }
        (low, high)
    }
}

pub(super) struct Block {
    pub id: ObjectId,
    pub frame: Frame,
    /// The storeys that have walls, from the ground up.
    pub levels: Vec<Level>,
}

impl Block {
    /// Whether the building is one to live in: it has kitchens and bedrooms.
    pub(super) fn dwelling(&self) -> bool {
        let count = |u: Use| {
            self.levels
                .iter()
                .flat_map(|l| &l.rooms)
                .filter(|r| r.use_ == u)
                .count()
        };
        count(Use::Kitchen) > 0 && count(Use::Bedroom) >= count(Use::Office)
    }
}

pub(super) fn dist(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub(super) fn inside(polygon: &[P], p: P) -> bool {
    let mut hit = false;
    let mut last = match polygon.last() {
        Some(l) => *l,
        None => return false,
    };
    for &q in polygon {
        if (q[1] > p[1]) != (last[1] > p[1])
            && p[0] < (last[0] - q[0]) * (p[1] - q[1]) / (last[1] - q[1]) + q[0]
        {
            hit = !hit;
        }
        last = q;
    }
    hit
}

fn crosses(a: P, b: P, c: P, d: P) -> bool {
    let side = |p: P, q: P, r: P| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    side(a, b, c) * side(a, b, d) <= 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}

/// The use of a room by its name, in either language. The words are in the letters that
/// [`fold`](archbuilder_model::names::fold) leaves: `i` for `ı`.
pub(super) fn use_of(name: &str) -> Use {
    let n = archbuilder_model::names::fold(name);
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    let word = |w: &str| n.split(|c: char| !c.is_alphanumeric()).any(|p| p == w);
    let table: [(Use, &[&str]); 20] = [
        (Use::Corridor, &["corridor", "koridor"]),
        (Use::Stair, &["stair", "merdiven"]),
        (Use::Elevator, &["elevator", "asansor", "asansör"]),
        (Use::Services, &["shaft", "şaft", "riser", "tesisat"]),
        (
            Use::Technical,
            &["technical", "teknik", "boiler", "kazan", "plant room"],
        ),
        (Use::Kitchen, &["kitchen", "mutfak"]),
        (Use::Bath, &["bath", "banyo", "shower", "duş"]),
        (Use::Wc, &["toilet", "tuvalet", "restroom"]),
        (
            Use::Meeting,
            &["meeting", "toplanti", "toplantı", "council", "meclis"],
        ),
        (
            Use::Classroom,
            &[
                "class",
                "derslik",
                "sinif",
                "sınıf",
                "study room",
                "etüt",
                "atöly",
                "workshop",
            ],
        ),
        (Use::Laboratory, &["laborator", "laboratuvar"]),
        (
            Use::Consulting,
            &[
                "consult",
                "muayene",
                "emergency",
                "acil",
                "vaccin",
                "treatment",
            ],
        ),
        (
            Use::Bedroom,
            &["bedroom", "yatak", "guest room", "misafir", "dormitory"],
        ),
        (
            Use::Storage,
            &[
                "storage",
                "store",
                "depo",
                "kiler",
                "archive",
                "arşiv",
                "laundry",
                "çamaşir",
                "dressing",
                "giyinme",
            ],
        ),
        (Use::Shop, &["shop", "dükkan", "mağaza"]),
        (Use::Lobby, &["lobby", "lobi"]),
        (
            Use::MultiPurpose,
            &["multi-purpose", "amaçli", "canteen", "kantin"],
        ),
        (Use::Waiting, &["waiting", "bekleme"]),
        (Use::Hall, &["hall", "antre", "entrance", "giriş"]),
        (
            Use::Office,
            &[
                "office",
                "ofis",
                "büro",
                "study",
                "çalişma",
                "çalışma",
                "idare",
                "administration",
            ],
        ),
    ];
    if word("wc") {
        return Use::Wc;
    }
    if word("lift") {
        return Use::Elevator;
    }
    let rest = if word("hol") || word("holü") {
        Use::Hall
    } else {
        Use::Living
    };
    table
        .iter()
        .find(|(_, words)| has(words))
        .map_or(rest, |(u, _)| *u)
}

/// The turn under which most wall length runs along an axis.
fn frame_of(walls: &[Wall]) -> Frame {
    let (mut x, mut y) = (0.0, 0.0);
    for w in walls {
        let (dx, dy) = (w.end[0] - w.start[0], w.end[1] - w.start[1]);
        let turn = 4.0 * dy.atan2(dx);
        x += dx.hypot(dy) * turn.cos();
        y += dx.hypot(dy) * turn.sin();
    }
    let angle: f64 = y.atan2(x) / 4.0;
    let angle = if angle.abs() < 1.0e-4 { 0.0 } else { angle };
    Frame {
        cos: angle.cos(),
        sin: angle.sin(),
    }
}

/// The buildings of the scene that have walls.
pub(super) fn blocks(scene: &Scene<'_>) -> Vec<Block> {
    scene
        .buildings
        .iter()
        .filter_map(|&id| block(scene, id))
        .collect()
}

/// Sorts by place, in millimeters. The document lists its objects by identifier, which differs from
/// run to run; what is made must not.
pub(super) fn by_place<T, const N: usize>(list: &mut [T], place: impl Fn(&T) -> [f64; N]) {
    #[allow(clippy::cast_possible_truncation, reason = "millimeters of a building")]
    list.sort_by_key(|item| place(item).map(|v| (v * 1000.0).round() as i64));
}

/// The buildings by name, as the sheets of a new design are numbered: A1 and E1 are one building.
pub(super) fn buildings(snapshot: &Snapshot) -> Vec<Arc<Object>> {
    let mut all = spatial::buildings(snapshot);
    all.sort_by_key(|b| types::text(&b.values, types::building::NAME).map(str::to_owned));
    all
}

/// An outline from its lowest corner on: a room's begins at one wall or another.
fn from_lowest(mut outline: Vec<P>) -> Vec<P> {
    let mut corners: Vec<(usize, P)> = outline.iter().copied().enumerate().collect();
    by_place(&mut corners, |c| c.1);
    if let Some((first, _)) = corners.first() {
        outline.rotate_left(*first);
    }
    outline
}

/// The ends of a wall, for its place.
pub(super) fn ends(wall: &Wall) -> [f64; 4] {
    let (a, b) = (wall.start, wall.end);
    [a[0], a[1], b[0], b[1]]
}

fn block(scene: &Scene<'_>, id: ObjectId) -> Option<Block> {
    let s = scene.snapshot;
    let storeys = spatial::storeys(s, id);
    let beside = outside::parts(s);
    let standing = |o: ObjectId| !phase::is_demolished(s, o) && !beside.contains(&o);
    let walls: Vec<Vec<(ObjectId, Wall)>> = storeys
        .iter()
        .map(|storey| {
            let mut walls: Vec<_> = spatial::walls(s, storey.storey.id)
                .iter()
                .filter(|o| standing(o.id))
                .filter_map(|o| Some((o.id, Wall::of(s, o)?)))
                .filter(|(_, w)| w.height >= PARAPET)
                .collect();
            by_place(&mut walls, |(_, w)| ends(w));
            walls
        })
        .collect();
    let all: Vec<Wall> = walls.iter().flatten().map(|(_, w)| *w).collect();
    if all.is_empty() {
        return None;
    }
    let frame = frame_of(&all);
    let shafts = opening::shafts(s);
    let pipes: Vec<(ObjectId, [f64; 3])> = network::equipment(s)
        .into_iter()
        .flat_map(|(o, list, _)| {
            list.into_iter()
                .filter(|c| c.domain == "pipe")
                .map(move |c| (o, c.point))
        })
        .collect();
    let mut levels = Vec::new();
    for (index, storey) in storeys.iter().enumerate() {
        let Some(list) = walls.get(index).filter(|l| !l.is_empty()) else {
            continue;
        };
        let elevation = storey.elevation();
        let above = storeys.get(index + 1).map(|n| n.elevation() - elevation);
        let height = above
            .filter(|h| *h > 1.0)
            .unwrap_or_else(|| spatial::default_wall_height(s, &storey.storey));
        let segs = segments(scene, list, frame);
        let mut rooms: Vec<Area> = room::of_storey(s, storey.storey.id)
            .into_iter()
            .filter(|e| e.footprint.polygon.len() > 2 && standing(e.id))
            .map(|e| Area {
                use_: use_of(&e.room.name),
                unit: e.room.department.clone(),
                polygon: from_lowest(
                    e.footprint
                        .polygon
                        .iter()
                        .map(|p| frame.local(*p))
                        .collect(),
                ),
                holes: e
                    .footprint
                    .holes
                    .iter()
                    .map(|h| h.iter().map(|p| frame.local(*p)).collect())
                    .collect(),
            })
            .collect();
        by_place(&mut rooms, |r| {
            r.polygon.first().copied().unwrap_or_default()
        });
        let mut fixtures: Vec<P> = pipes
            .iter()
            .filter(|(o, _)| {
                spatial::get(s, *o).is_some_and(|o| o.header.owner == Some(storey.storey.id))
                    && standing(*o)
            })
            .map(|(_, p)| frame.local([p[0], p[1]]))
            .collect();
        by_place(&mut fixtures, |p| *p);
        let mut level = Level {
            id: storey.storey.id,
            elevation,
            height,
            roofed: above.is_some(),
            walls: segs,
            rooms,
            voids: voids(scene, &storeys, index, height, &shafts, frame),
            fixtures,
        };
        facades(&mut level);
        levels.push(level);
    }
    Some(Block { id, frame, levels })
}

/// Marks the walls with nothing on one side, says which side is inside, and closes their corners.
fn facades(level: &mut Level) {
    let inward: Vec<Option<P>> = level
        .walls
        .iter()
        .map(|w| {
            let d = w.dir();
            let out = w.thickness / 2.0 + 0.2;
            // Several places, for one of them may meet a wall that crosses.
            let side = |sign: f64| {
                [0.3, 0.55, 0.8].iter().any(|t| {
                    let m = w.at(w.length() * t);
                    let p = [m[0] - d[1] * out * sign, m[1] + d[0] * out * sign];
                    if level.rooms.is_empty() {
                        level.covers(p)
                    } else {
                        level.rooms.iter().any(|r| r.contains(p))
                    }
                })
            };
            match (side(1.0), side(-1.0)) {
                (true, false) => Some([-d[1], d[0]]),
                (false, true) => Some([d[1], -d[0]]),
                _ => None,
            }
        })
        .collect();
    for (wall, inward) in level.walls.iter_mut().zip(inward) {
        wall.inward = inward;
    }
    // Around a corner that points inside, the outline leaves the square where two walls meet to
    // neither of them; the one that ends there takes it.
    let ends: Vec<P> = level
        .walls
        .iter()
        .map(|w| {
            let d = w.dir();
            let more = level
                .walls
                .iter()
                .filter(|o| o.inward.is_some() && o.project(w.b).1 < o.thickness)
                .filter(|o| (o.dir()[0] * d[0] + o.dir()[1] * d[1]).abs() < 0.1)
                .filter(|o| dist(o.a, w.b).min(dist(o.b, w.b)) < o.thickness)
                .map(|o| {
                    let to = [o.a[0] - w.b[0], o.a[1] - w.b[1]];
                    to[0] * d[0] + to[1] * d[1] + o.thickness / 2.0
                })
                .find(|e| *e > 0.05 && level.covers(w.at(w.length() + e - 0.02)));
            match (w.inward, more) {
                (Some(_), Some(e)) => w.at(w.length() + e),
                _ => w.b,
            }
        })
        .collect();
    for (wall, end) in level.walls.iter_mut().zip(ends) {
        wall.b = end;
    }
}

/// The straight pieces of the walls with their openings.
fn segments(scene: &Scene<'_>, list: &[(ObjectId, Wall)], frame: Frame) -> Vec<Seg> {
    let s = scene.snapshot;
    let standing = |o: ObjectId| !phase::is_demolished(s, o);
    list.iter()
        .flat_map(|(wall_id, wall)| {
            let holes = insert::hosted(s, *wall_id);
            let facets = wall.facets();
            let whole = facets.len() == 1;
            facets.into_iter().map(move |piece| {
                let corners = piece.plain_footprint();
                let middle = |p: [f64; 2]| {
                    // The wall's line may be a face; the footprint says where its middle is.
                    let (dx, dy) = (piece.end[0] - piece.start[0], piece.end[1] - piece.start[1]);
                    let l = dx.hypot(dy).max(1.0e-9);
                    let n = [-dy / l, dx / l];
                    let shift = corners
                        .iter()
                        .map(|c| (c[0] - piece.start[0]) * n[0] + (c[1] - piece.start[1]) * n[1])
                        .sum::<f64>()
                        / 4.0;
                    frame.local([p[0] + n[0] * shift, p[1] + n[1] * shift])
                };
                Seg {
                    id: *wall_id,
                    a: middle(piece.start),
                    b: middle(piece.end),
                    thickness: piece.thickness,
                    height: piece.height,
                    holes: holes
                        .iter()
                        .filter(|_| whole)
                        .filter(|(o, _)| standing(o.id))
                        .map(|(o, item)| {
                            let (from, to) = item.extent();
                            Hole {
                                from,
                                to,
                                window: spatial::type_of(s, o.id).as_deref() == Some(types::WINDOW),
                            }
                        })
                        .collect(),
                    inward: None,
                    whole,
                }
            })
        })
        .collect()
}

/// The stairs, lifts and shafts that take room on storey `index`.
fn voids(
    scene: &Scene<'_>,
    storeys: &[spatial::StoreyLevel],
    index: usize,
    height: f64,
    shafts: &[opening::ShaftSpan],
    frame: Frame,
) -> Vec<(Use, Vec<P>)> {
    let s = scene.snapshot;
    let standing = |o: ObjectId| !phase::is_demolished(s, o);
    let elevation = storeys
        .get(index)
        .map_or(0.0, spatial::StoreyLevel::elevation);
    let mut voids: Vec<(Use, Vec<P>)> = Vec::new();
    for o in spatial::objects(s, types::STAIR) {
        let Some(st) = stair::Stair::from_values(&o.values) else {
            continue;
        };
        let here = storeys
            .iter()
            .enumerate()
            .find(|(_, x)| o.header.owner == Some(x.storey.id));
        // A stair also takes the room of the storey it arrives at.
        if here.is_some_and(|(k, _)| k == index || k + 1 == index)
            && standing(o.id)
            && let Ok(layout) = stair::Layout::new(&st, height)
        {
            voids.push((
                Use::Stair,
                layout.footprint().iter().map(|p| frame.local(*p)).collect(),
            ));
        }
    }
    for o in spatial::objects(s, types::ELEVATOR) {
        if o.header
            .owner
            .is_some_and(|w| storeys.iter().any(|x| x.storey.id == w))
            && standing(o.id)
            && let Some(e) = elevator::Elevator::from_values(&o.values)
        {
            voids.push((
                Use::Elevator,
                e.shaft_outline().iter().map(|p| frame.local(*p)).collect(),
            ));
        }
    }
    for shaft in shafts {
        let owned = spatial::get(s, shaft.id)
            .and_then(|o| o.header.owner)
            .is_some_and(|w| storeys.iter().any(|x| x.storey.id == w));
        if owned && shaft.z.0 < elevation + height - 0.1 && shaft.z.1 > elevation + 0.1 {
            voids.push((
                Use::Services,
                shaft.outline.iter().map(|p| frame.local(*p)).collect(),
            ));
        }
    }
    voids
}

/// The rectangles an outline of straight wings is made of, the longest first: each is as large as
/// it can be, and together they cover what `contains` of the marks of the corners.
pub(super) fn rectangles<'p>(
    corners: impl Iterator<Item = &'p P> + Clone,
    contains: impl Fn(P) -> bool,
) -> Vec<(P, P)> {
    let marks = |a: usize| {
        let mut v: Vec<f64> = corners.clone().map(|p| p[a]).collect();
        v.sort_by(f64::total_cmp);
        v.dedup_by(|a, b| (*a - *b).abs() < 0.05);
        v
    };
    let (x, y) = (marks(0), marks(1));
    if x.len() < 2 || y.len() < 2 || x.len() * y.len() > 900 {
        return Vec::new();
    }
    let cell = |i: usize, j: usize| {
        contains([f64::midpoint(x[i], x[i + 1]), f64::midpoint(y[j], y[j + 1])])
    };
    let full =
        |i: (usize, usize), j: (usize, usize)| (i.0..i.1).all(|a| (j.0..j.1).all(|b| cell(a, b)));
    let mut found = Vec::new();
    for i0 in 0..x.len() - 1 {
        for i1 in i0 + 1..x.len() {
            for j0 in 0..y.len() - 1 {
                for j1 in j0 + 1..y.len() {
                    let largest = full((i0, i1), (j0, j1))
                        && !(i0 > 0 && full((i0 - 1, i0), (j0, j1)))
                        && !(i1 + 1 < x.len() && full((i1, i1 + 1), (j0, j1)))
                        && !(j0 > 0 && full((i0, i1), (j0 - 1, j0)))
                        && !(j1 + 1 < y.len() && full((i0, i1), (j1, j1 + 1)));
                    if largest {
                        found.push((i0, i1, j0, j1));
                    }
                }
            }
        }
    }
    let long = |r: &(usize, usize, usize, usize)| (x[r.1] - x[r.0]).max(y[r.3] - y[r.2]);
    found.sort_by(|a, b| long(b).total_cmp(&long(a)));
    let mut covered = std::collections::BTreeSet::new();
    found
        .into_iter()
        .filter(|r| {
            let mut new = false;
            for a in r.0..r.1 {
                for b in r.2..r.3 {
                    new |= covered.insert((a, b));
                }
            }
            new
        })
        .map(|r| ([x[r.0], y[r.2]], [x[r.1], y[r.3]]))
        .collect()
}
