//! Whether people can walk through a building: every room is reached from an entrance or a stair,
//! no main room only through a bedroom or a bathroom or from outside, no stair and no furniture is in
//! front of a door, and no elevator stands in a room of another use.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use arc_base::{Error, ObjectId};
use arc_doc::Snapshot;
use archbuilder_model::insert::{self, Kind};
use archbuilder_model::names::fold;
use archbuilder_model::separation::Separation;
use archbuilder_model::stair::{Layout, Placed};
use archbuilder_model::wall::Wall;
use archbuilder_model::{elevator, room, spatial, types};

use super::edit::{standing, uses::of_name};
use crate::error::codes;
use crate::plan::Use;

type P = [f64; 2];

/// The distance between two points that are looked at.
const STEP: f64 = 0.1;
/// Half the width of a person.
const BODY: f64 = 0.25;
/// Under less than this nobody walks.
const HEADROOM: f64 = 2.0;
/// How far from its wall a door needs free floor.
const FRONT: f64 = 0.45;
/// The most points of one room.
const POINTS: usize = 40_000;

/// A room, or a part of it that a stair separates from the rest.
type Node = (usize, usize);

/// A room with its floor, and the parts it falls into when a stair stands in it.
struct Space {
    id: ObjectId,
    label: String,
    use_: Option<Use>,
    /// A room others do not walk through.
    private: bool,
    entry: room::Entry,
    /// The part of each free point; none for a room without a stair.
    parts: Option<BTreeMap<(i64, i64), usize>>,
}

impl Space {
    /// The part of the room at `p`; `None` when nobody can stand there.
    fn part(&self, p: P) -> Option<usize> {
        let Some(parts) = &self.parts else {
            return Some(0);
        };
        let [x, y] = cell(p);
        let near = (-5..=5).flat_map(|i| (-5..=5).map(move |j| (i, j)));
        near.filter_map(|(i, j)| Some((i * i + j * j, *parts.get(&(x + i, y + j))?)))
            .min()
            .map(|(_, part)| part)
    }
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "a plan is smaller than i64"
)]
fn cell(p: P) -> [i64; 2] {
    p.map(|v| (v / STEP).round() as i64)
}

#[allow(
    clippy::cast_precision_loss,
    reason = "a plan is smaller than 2^52 steps"
)]
fn point(x: i64, y: i64) -> P {
    [x as f64 * STEP, y as f64 * STEP]
}

fn inside(polygon: &[P], p: P) -> bool {
    archbuilder_model::topo::contains(polygon, p)
}

/// The distance from `p` to the boundary of a polygon.
fn distance(polygon: &[P], p: P) -> f64 {
    let next = polygon.iter().cycle().skip(1);
    polygon
        .iter()
        .zip(next)
        .map(|(a, b)| {
            let d = [b[0] - a[0], b[1] - a[1]];
            let l = d[0] * d[0] + d[1] * d[1];
            let t = if l > 0.0 {
                (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (p[0] - a[0] - t * d[0]).hypot(p[1] - a[1] - t * d[1])
        })
        .fold(f64::INFINITY, f64::min)
}

/// What a stair takes from the floor it stands on: its runs up to where one can walk under them.
fn foot(layout: &Layout) -> Vec<Vec<P>> {
    let mut out: Vec<Vec<P>> = layout
        .runs
        .iter()
        .filter(|run| run.base < HEADROOM)
        .map(|run| {
            let rise = layout.riser / layout.stair.tread.max(0.01);
            let mut low = *run;
            low.length = run.length.min((HEADROOM - run.base) / rise.max(0.01));
            layout.run_corners(&low)
        })
        .collect();
    if layout.landing.len() > 2 && layout.landing_top < HEADROOM {
        out.push(layout.landing.clone());
    }
    let low = layout.landings.iter().filter(|(_, top)| *top < HEADROOM);
    out.extend(low.map(|(corners, _)| corners.clone()));
    out
}

/// A storey with its rooms, and the stairs on it.
struct Floor {
    spaces: Vec<Space>,
    /// What stairs take from the floor.
    taken: Vec<Vec<P>>,
    /// Where stairs begin or end: a step away from the first or last riser.
    stairs: Vec<P>,
    links: BTreeMap<Node, BTreeSet<Node>>,
    /// The parts of rooms with a door to the outside.
    doors_out: BTreeSet<Node>,
    /// The doors with a stair in front of them, and the room it stands in.
    shut: Vec<(ObjectId, String, String)>,
    /// The furniture on the storey: its name and what it covers.
    furniture: Vec<(ObjectId, String, Vec<P>)>,
    /// The doors with furniture in front of them: the door, its name and the piece.
    behind: Vec<(ObjectId, String, usize)>,
}

impl Floor {
    fn read(snapshot: &Snapshot, storey: ObjectId, stairs: &[(Option<ObjectId>, Placed)]) -> Self {
        let level = spatial::get(snapshot, storey)
            .and_then(|s| spatial::level_of(snapshot, &s))
            .map(|l| l.id);
        let (mut taken, mut ends) = (Vec::new(), Vec::new());
        for (from, placed) in stairs {
            let Ok(layout) = &placed.layout else { continue };
            let step = |p: P, d: P, by: f64| [p[0] + d[0] * by, p[1] + d[1] * by];
            if *from == Some(storey) {
                taken.extend(foot(layout));
                if let Some(run) = layout.runs.first() {
                    ends.push(step(run.start, run.dir, -0.4));
                }
            }
            if placed.top_level.is_some() && placed.top_level == level {
                taken.push(layout.opening());
                let (at, d) = layout.arrival();
                ends.push(step(at, d, 0.4));
            }
        }
        let spaces = room::of_storey(snapshot, storey)
            .into_iter()
            .filter(|e| e.state() == room::State::Enclosed)
            .map(|entry| {
                let number = entry.room.number.as_deref().unwrap_or_default();
                let use_ = of_name(&entry.room.name);
                let private = matches!(
                    use_,
                    Some(Use::Bedroom | Use::GuestRoom | Use::Bath | Use::Wc | Use::Storage)
                );
                Space {
                    id: entry.id,
                    label: format!("{} {number}", entry.room.name).trim().to_owned(),
                    use_,
                    private: private || fold(&entry.room.name).contains("sauna"),
                    parts: parts(&entry, &taken),
                    entry,
                }
            })
            .collect();
        let mut floor = Self {
            spaces,
            taken,
            stairs: ends,
            links: BTreeMap::new(),
            doors_out: BTreeSet::new(),
            shut: Vec::new(),
            furniture: standing(snapshot, storey),
            behind: Vec::new(),
        };
        floor.walls(snapshot, storey);
        for line in spatial::children(snapshot, types::SEPARATION, storey) {
            if let Some(line) = Separation::from_values(&line.values) {
                floor.open(&line.as_wall());
            }
        }
        floor
    }

    fn at(&self, p: P) -> Option<usize> {
        self.spaces
            .iter()
            .position(|s| s.entry.footprint.boundary().contains(p))
    }

    fn node(&self, p: P) -> Option<Node> {
        let at = self.at(p)?;
        Some((at, self.spaces.get(at)?.part(p)?))
    }

    fn link(&mut self, a: Node, b: Node) {
        self.links.entry(a).or_default().insert(b);
        self.links.entry(b).or_default().insert(a);
    }

    /// The rooms on both sides of every door and opening.
    fn walls(&mut self, snapshot: &Snapshot, storey: ObjectId) {
        for object in spatial::walls(snapshot, storey) {
            let Some(wall) = Wall::of(snapshot, &object) else {
                continue;
            };
            for (hosted, item) in insert::hosted(snapshot, object.id) {
                if item.kind == Kind::Window || item.sill > 0.3 || item.width < 0.5 {
                    continue;
                }
                let at = wall.point_at(item.distance);
                let Some(across) = across(&wall, item.distance) else {
                    continue;
                };
                let along = [-across[1], across[0]];
                let mut sides = [None; 2];
                let mut outside = false;
                let mut blocked = None;
                for (side, sign) in sides.iter_mut().zip([1.0, -1.0]) {
                    let to = |by: f64, u: f64| {
                        let by = by * sign;
                        [
                            at[0] + across[0] * by + along[0] * u,
                            at[1] + across[1] * by + along[1] * u,
                        ]
                    };
                    // The face of the wall is where its room begins.
                    let face = (1..=14).map(|k| f64::from(k) * 0.05);
                    let Some((face, room)) = face
                        .map(|by| (by, self.at(to(by, 0.0))))
                        .find_map(|(by, room)| Some((by, room?)))
                    else {
                        outside = true;
                        continue;
                    };
                    let front = [-0.3, 0.0, 0.3].map(|u| to(face + FRONT, u * item.width));
                    let on_stair = |p: &P| self.taken.iter().any(|t| inside(t, *p));
                    let part = self
                        .spaces
                        .get(room)
                        .and_then(|s| s.part(to(face + FRONT, 0.0)));
                    if front.iter().any(on_stair) {
                        blocked = self.spaces.get(room).map(|s| s.label.clone());
                    }
                    let near = |p: &Vec<P>| {
                        [0.15, 0.3, FRONT].iter().any(|by| {
                            [-0.35, 0.0, 0.35]
                                .iter()
                                .any(|u| inside(p, to(face + by, u * item.width)))
                        })
                    };
                    let piece = self.furniture.iter().position(|(.., p)| near(p));
                    if let Some(piece) = piece {
                        let name = types::text(&hosted.values, 0).unwrap_or_default();
                        self.behind.push((hosted.id, name.to_owned(), piece));
                    }
                    *side = part.map(|part| (room, part));
                }
                if let Some(room) = blocked {
                    let name = types::text(&hosted.values, 0).unwrap_or_default();
                    self.shut.push((hosted.id, name.to_owned(), room));
                }
                match sides {
                    [Some(a), Some(b)] => self.link(a, b),
                    [Some(a), None] | [None, Some(a)] if outside => {
                        self.doors_out.insert(a);
                    }
                    _ => {}
                }
            }
        }
    }

    /// The rooms on both sides of a separation line are open to each other.
    fn open(&mut self, line: &Wall) {
        let length = line.length();
        for share in [0.1, 0.3, 0.5, 0.7, 0.9] {
            let at = line.point_at(length * share);
            let Some(n) = across(line, length * share) else {
                continue;
            };
            let side = |by: f64| self.node([at[0] + n[0] * by, at[1] + n[1] * by]);
            if let (Some(a), Some(b)) = (side(0.35), side(-0.35)) {
                self.link(a, b);
            }
        }
    }

    /// Where one gets from `starts`; not through rooms that `private` holds for.
    fn reached(&self, starts: &BTreeSet<Node>, private: impl Fn(usize) -> bool) -> BTreeSet<Node> {
        let mut seen = starts.clone();
        let mut next: VecDeque<Node> = starts.iter().copied().collect();
        while let Some(node) = next.pop_front() {
            if private(node.0) && !starts.contains(&node) {
                continue;
            }
            for other in self.links.get(&node).into_iter().flatten() {
                if seen.insert(*other) {
                    next.push_back(*other);
                }
            }
        }
        seen
    }

    fn check(&self, lowest: bool, out: &mut Vec<(Error, Vec<ObjectId>)>) {
        for (door, name, room) in &self.shut {
            let error = Error::new(codes::DOOR_AT_STAIR)
                .with_arg("door", name.clone())
                .with_arg("room", room.clone());
            out.push((error, vec![*door]));
        }
        for (door, name, piece) in &self.behind {
            let Some((id, what, _)) = self.furniture.get(*piece) else {
                continue;
            };
            let error = Error::new(codes::DOOR_BEHIND_FURNITURE)
                .with_arg("door", name.clone())
                .with_arg("what", what.clone());
            out.push((error, vec![*door, *id]));
        }
        let mut starts: BTreeSet<Node> = if lowest {
            self.doors_out.clone()
        } else {
            BTreeSet::new()
        };
        let use_of = |node: &Node| self.spaces.get(node.0).and_then(|s| s.use_);
        let entrance = |node: &Node| {
            matches!(
                use_of(node),
                Some(Use::Hall | Use::Corridor | Use::Lobby | Use::Stair)
            )
        };
        // A dwelling is entered by its hall: a door to the terrace does not make up for one inside.
        if starts.iter().any(entrance) {
            let halls = starts.iter().copied().filter(entrance).collect();
            let inside = self.reached(&halls, |_| false);
            starts.retain(|node| {
                let home = matches!(
                    use_of(node),
                    Some(Use::Living | Use::Kitchen | Use::Bedroom)
                );
                let alone = self.links.get(node).is_none_or(BTreeSet::is_empty);
                entrance(node) || !(home && (alone || inside.contains(node)))
            });
        }
        if starts.is_empty() {
            starts = self.stairs.iter().filter_map(|p| self.node(*p)).collect();
        }
        // Nothing to walk from: a part of a building that is still being drawn.
        if starts.is_empty() {
            return;
        }
        let private = |i: usize| self.spaces.get(i).is_some_and(|s| s.private);
        let all = self.reached(&starts, |_| false);
        let common = self.reached(&starts, private);
        let holds = |set: &BTreeSet<Node>, i: usize| set.iter().any(|n| n.0 == i);
        for (i, space) in self.spaces.iter().enumerate() {
            let shaft = matches!(
                space.use_,
                Some(Use::Services | Use::Elevator | Use::AirShaft | Use::Technical)
            );
            if shaft {
                continue;
            }
            if !holds(&all, i) {
                let error =
                    Error::new(codes::ROOM_NOT_REACHED).with_arg("room", space.label.clone());
                out.push((error, vec![space.id]));
            } else if !holds(&common, i) && !private(i) {
                let through = self
                    .links
                    .iter()
                    .filter(|(node, _)| node.0 == i)
                    .flat_map(|(_, to)| to)
                    .find(|n| private(n.0) && all.contains(n))
                    .and_then(|n| self.spaces.get(n.0));
                let error = Error::new(codes::ROOM_THROUGH_PRIVATE)
                    .with_arg("room", space.label.clone())
                    .with_arg("through", through.map_or("", |s| &s.label).to_owned());
                out.push((error, vec![space.id]));
            }
        }
    }
}

/// The direction across a wall at a distance from its start.
fn across(wall: &Wall, distance: f64) -> Option<P> {
    let [a, b] = [distance - 0.01, distance + 0.01].map(|d| wall.point_at(d));
    let d = [b[0] - a[0], b[1] - a[1]];
    let l = d[0].hypot(d[1]);
    (l > 1e-6).then(|| [-d[1] / l, d[0] / l])
}

/// The parts a room falls into: free points that one can walk between.
fn parts(entry: &room::Entry, taken: &[Vec<P>]) -> Option<BTreeMap<(i64, i64), usize>> {
    let loops = entry.footprint.loops();
    let outer = loops.first()?;
    let (low, high) = outer
        .iter()
        .fold(([f64::MAX; 2], [f64::MIN; 2]), |(l, h), p| {
            (
                [l[0].min(p[0]), l[1].min(p[1])],
                [h[0].max(p[0]), h[1].max(p[1])],
            )
        });
    let here: Vec<&Vec<P>> = taken
        .iter()
        .filter(|t| {
            let over =
                |k: usize| t.iter().any(|p| p[k] > low[k]) && t.iter().any(|p| p[k] < high[k]);
            over(0) && over(1)
        })
        .collect();
    if here.is_empty() {
        return None;
    }
    let ([x0, y0], [x1, y1]) = (cell(low), cell(high));
    let count = usize::try_from((x1 - x0 + 1) * (y1 - y0 + 1)).unwrap_or(usize::MAX);
    if count > POINTS {
        return None;
    }
    let boundary = entry.footprint.boundary();
    let free = |p: P| {
        boundary.contains(p)
            && loops.iter().all(|l| distance(l, p) >= BODY - 0.01)
            && here
                .iter()
                .all(|t| !inside(t, p) && distance(t, p) >= BODY - 0.01)
    };
    let mut open: BTreeSet<(i64, i64)> = (x0..=x1)
        .flat_map(|x| (y0..=y1).map(move |y| (x, y)))
        .filter(|(x, y)| free(point(*x, *y)))
        .collect();
    let mut out = BTreeMap::new();
    let mut part = 0;
    while let Some(first) = open.pop_first() {
        let mut next = vec![first];
        while let Some((x, y)) = next.pop() {
            out.insert((x, y), part);
            for near in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                if open.remove(&near) {
                    next.push(near);
                }
            }
        }
        part += 1;
    }
    Some(out)
}

/// Elevators that stand in a room of another use.
fn elevators(snapshot: &Snapshot, floors: &[Floor], out: &mut Vec<(Error, Vec<ObjectId>)>) {
    for object in spatial::objects(snapshot, types::ELEVATOR) {
        let Some(lift) = elevator::derived(snapshot, &object) else {
            continue;
        };
        let outline = lift.elevator.shaft_outline();
        #[allow(clippy::cast_precision_loss, reason = "a shaft has a few corners")]
        let n = outline.len().max(1) as f64;
        let middle = [0, 1].map(|k| outline.iter().map(|p| p[k]).sum::<f64>() / n);
        for floor in floors {
            let level = floor.spaces.first().map_or(f64::MAX, |s| s.entry.base);
            if level < lift.base - 0.5 || level > lift.top + 0.5 {
                continue;
            }
            let space = floor.at(middle).and_then(|i| floor.spaces.get(i));
            let fits = |u: Use| {
                matches!(
                    u,
                    Use::Elevator
                        | Use::Stair
                        | Use::Hall
                        | Use::Corridor
                        | Use::Lobby
                        | Use::FireLobby
                        | Use::Services
                )
            };
            if let Some(space) = space.filter(|s| s.use_.is_some_and(|u| !fits(u))) {
                let error =
                    Error::new(codes::ELEVATOR_IN_ROOM).with_arg("room", space.label.clone());
                out.push((error, vec![object.id, space.id]));
            }
        }
    }
}

/// What is wrong with the ways through the buildings of `snapshot`.
pub(super) fn problems(snapshot: &Snapshot) -> Vec<(Error, Vec<ObjectId>)> {
    let stairs: Vec<(Option<ObjectId>, Placed)> = spatial::objects(snapshot, types::STAIR)
        .iter()
        .filter_map(|o| Some((o.header.owner, Placed::of(snapshot, o)?)))
        .collect();
    let mut out = Vec::new();
    for building in spatial::buildings(snapshot) {
        let mut lowest = true;
        let mut floors = Vec::new();
        for storey in spatial::storeys(snapshot, building.id) {
            let floor = Floor::read(snapshot, storey.storey.id, &stairs);
            if floor.spaces.is_empty() {
                continue;
            }
            floor.check(lowest, &mut out);
            lowest = false;
            floors.push(floor);
        }
        elevators(snapshot, &floors, &mut out);
    }
    out
}
