//! Moving a side of a room, and cutting a stretch out of a wall. Both keep the walls around
//! joined.

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};
use archbuilder_model::join::JOIN_TOLERANCE;
use archbuilder_model::wall::Wall;
use archbuilder_model::{elevator, opening, room, spatial, stair, structural, types};
use serde_json::json;

use super::layout::{Edge, Layout, P, Region, Side, dot, extents, inside, length, plus, sub, unit};
use super::{id_of, round};
use crate::agent::tools::Toolbox;

/// What a room keeps at least when a wall moves into it.
const KEEP: f64 = 0.5;
/// The space between an opening and the next wall.
const CLEAR: f64 = 0.1;
/// The least width a window keeps when its wall gets shorter.
const NARROWEST: f64 = 0.6;
/// How deep the free floor at the foot and at the top of a stair is.
const FOOT: f64 = 0.8;
/// How the free floor beside a stair is called.
const FLOOR: &str = "the floor";
/// Walls within this distance of a line of a side are part of it: they differ in thickness.
pub(super) const ONE_LINE: f64 = 0.35;

/// Something no wall can move over.
pub(super) struct Obstacle {
    pub(super) name: String,
    /// Its outline.
    pub(super) points: Vec<P>,
    /// Whether nobody can walk there: not the free floor beside a stair.
    pub(super) solid: bool,
}

impl Obstacle {
    pub(super) fn refusal(&self) -> String {
        let verb = if self.solid { "stands" } else { "is" };
        format!("{} {verb} where the wall would go", self.name)
    }
}

/// A door that lost its place in its wall, with the rooms it joins.
pub(super) struct Homeless {
    name: String,
    width: f64,
    kind: Option<ObjectId>,
    rooms: [Option<ObjectId>; 2],
    opening: bool,
}

/// A straight side of a region: edges one after the other on one line.
#[derive(Debug, Clone)]
pub(super) struct Run {
    pub(super) edges: Vec<Edge>,
    /// The walls at its start and its end; none where it is cut out of a longer side.
    pub(super) before: Option<ObjectId>,
    pub(super) after: Option<ObjectId>,
}

impl Run {
    pub(super) fn length(&self) -> f64 {
        self.edges.iter().map(Edge::length).sum()
    }

    /// From its start to its end, with the ends of walls between its edges.
    pub(super) fn long(&self) -> f64 {
        match (self.edges.first(), self.edges.last()) {
            (Some(first), Some(last)) => dot(sub(last.b, first.a), first.direction()),
            _ => 0.0,
        }
    }

    pub(super) fn side(&self) -> Side {
        self.edges.first().map_or(Side::North, Edge::side)
    }

    /// The stretch between two distances from its start.
    pub(super) fn part(&self, (from, to): (f64, f64)) -> Self {
        let Some(first) = self.edges.first() else {
            return self.clone();
        };
        let (origin, u) = (first.a, first.direction());
        let along = |p: P| dot(sub(p, origin), u);
        let end = self.edges.last().map_or(0.0, |e| along(e.b));
        let edges = self
            .edges
            .iter()
            .filter(|e| along(e.b) > from + 1e-6 && along(e.a) < to - 1e-6)
            .map(|e| Edge {
                a: plus(e.a, u, (from - along(e.a)).max(0.0)),
                b: plus(e.b, u, (to - along(e.b)).min(0.0)),
                ..*e
            })
            .collect();
        Self {
            edges,
            before: self.before.filter(|_| from < 1e-6),
            after: self.after.filter(|_| to > end - 1e-6),
        }
    }

    /// The walls, each once.
    fn walls(&self) -> Vec<ObjectId> {
        let mut out: Vec<ObjectId> = self.edges.iter().map(|e| e.wall).collect();
        out.dedup();
        out
    }
}

/// The straight sides of a region, in order.
pub(super) fn runs(region: &Region) -> Vec<Run> {
    let edges = &region.edges;
    let n = edges.len();
    let goes_on = |a: &Edge, b: &Edge| {
        dot(a.outward(), b.outward()) > 0.9999 && dot(sub(b.a, a.b), a.outward()).abs() < ONE_LINE
    };
    let Some(first) = (0..n).find(|k| !goes_on(&edges[(k + n - 1) % n], &edges[*k])) else {
        return Vec::new();
    };
    let mut out: Vec<Vec<Edge>> = Vec::new();
    for k in 0..n {
        let edge = edges[(first + k) % n];
        match out.last_mut() {
            Some(run) if run.last().is_some_and(|l| goes_on(l, &edge)) => run.push(edge),
            _ => out.push(vec![edge]),
        }
    }
    let count = out.len();
    (0..count)
        .filter_map(|k| {
            Some(Run {
                before: Some(out[(k + count - 1) % count].last()?.wall),
                after: Some(out[(k + 1) % count].first()?.wall),
                edges: out[k].clone(),
            })
        })
        .collect()
}

/// Whether `p` is on the baseline of the wall.
fn on(wall: &Wall, p: P) -> bool {
    archbuilder_model::join::baseline_distance(wall, p) <= JOIN_TOLERANCE
}

fn straight(layout: &Layout, id: ObjectId) -> Result<&Wall, String> {
    let wall = layout
        .wall(id)
        .ok_or("a room separation line is there, not a wall")?;
    if wall.is_arc() {
        return Err(format!("{} is curved", layout.wall_name(id)));
    }
    Ok(wall)
}

fn direction(wall: &Wall) -> P {
    unit(sub(wall.end, wall.start)).unwrap_or([1.0, 0.0])
}

/// A point on the wall between two distances from its start that is far from every other wall, so
/// that a pick there finds it.
fn clear_point(layout: &Layout, id: ObjectId, wall: &Wall, (from, to): (f64, f64)) -> P {
    let gap = |p: P| {
        layout
            .walls
            .iter()
            .filter(|(o, _)| **o != id)
            .map(|(_, (_, w))| archbuilder_model::join::baseline_distance(w, p))
            .fold(f64::MAX, f64::min)
    };
    (1..20)
        .map(|k| wall.point_at(from + (to - from) * f64::from(k) / 20.0))
        .max_by(|a, b| gap(*a).total_cmp(&gap(*b)))
        .unwrap_or(wall.start)
}

/// Where a line across the wall `id` at a right angle, or at another clear angle, meets it: the
/// distance from the start of its baseline to the baseline of the wall `at`.
fn meets(layout: &Layout, id: ObjectId, at: ObjectId) -> Result<f64, String> {
    let (wall, other) = (straight(layout, id)?, straight(layout, at)?);
    let (d, o) = (direction(wall), direction(other));
    let normal = [-o[1], o[0]];
    let speed = dot(d, normal);
    if speed.abs() < 0.1 {
        return Err(format!(
            "{} and {} meet at no clear angle",
            layout.wall_name(id),
            layout.wall_name(at)
        ));
    }
    Ok(dot(sub(other.start, wall.start), normal) / speed)
}

/// The corners of the section of a column in plan.
pub(super) fn column_outline(snapshot: &Snapshot, object: &Object) -> Option<Vec<P>> {
    let column = structural::Column::from_values(&object.values)?;
    let section = structural::section(snapshot, column.section)?;
    let (sin, cos) = column.rotation.sin_cos();
    let (u, v) = ([cos, sin], [-sin, cos]);
    let center = column.center(&section);
    let (a, b) = (section.width / 2.0, section.depth / 2.0);
    let corners = [(a, b), (-a, b), (-a, -b), (a, -b)];
    Some(
        corners
            .map(|(a, b)| plus(plus(center, u, a), v, b))
            .to_vec(),
    )
}

impl Toolbox<'_> {
    /// Splits the wall at `at` meters from its start. Gives the piece at the start and the piece
    /// at the end.
    fn cut(
        &mut self,
        storey: ObjectId,
        id: ObjectId,
        at: f64,
    ) -> Result<(ObjectId, ObjectId), String> {
        let layout = self.layout(storey);
        let wall = straight(&layout, id)?;
        // The distance is measured from the end that is nearer to the pick.
        let pick = clear_point(&layout, id, wall, (0.0, wall.length() * 0.45));
        let done = self.act(
            "archbuilder.wall.split",
            json!({ "at": pick, "distance": at, "storey": storey.to_string() }),
        )?;
        let new = done["created"][0]
            .as_str()
            .and_then(|id| id.parse().ok())
            .ok_or("the wall was not split")?;
        Ok((id, new))
    }

    /// The piece of the wall between two distances from its start, cut out of the wall where it
    /// goes on beyond them.
    pub(super) fn piece(
        &mut self,
        storey: ObjectId,
        id: ObjectId,
        (from, to): (f64, f64),
    ) -> Result<ObjectId, String> {
        let length = straight(&self.layout(storey), id)?.length();
        let mut piece = id;
        if to < length - 0.02 {
            piece = self.cut(storey, id, to)?.0;
        }
        if from > 0.02 {
            piece = self.cut(storey, piece, from)?.1;
        }
        Ok(piece)
    }

    /// What stands on a storey that no wall can move over: stairs with the floor in front of
    /// them and the openings above them, elevators, shafts, columns.
    pub(super) fn obstacles(&self, storey: ObjectId) -> Vec<Obstacle> {
        self.obstacles_but(storey, &[])
    }

    /// [`Self::obstacles`] without some objects.
    pub(super) fn obstacles_but(&self, storey: ObjectId, skip: &[ObjectId]) -> Vec<Obstacle> {
        let snapshot = self.workspace.snapshot();
        let Some(object) = spatial::get(&snapshot, storey) else {
            return Vec::new();
        };
        let level = spatial::storey_elevation(&snapshot, &object);
        let mut out = Vec::new();
        let mut add = |name: String, points: Vec<P>| {
            if !points.is_empty() {
                let solid = !name.starts_with(FLOOR);
                out.push(Obstacle {
                    name,
                    points,
                    solid,
                });
            }
        };
        // The floor a person needs before the first step or after the last one.
        let floor = |at: P, d: P, width: f64| {
            let across = [-d[1] * width / 2.0, d[0] * width / 2.0];
            [(1.0, 0.0), (1.0, FOOT), (-1.0, FOOT), (-1.0, 0.0)]
                .map(|(k, far)| plus(plus(at, across, k), d, far))
                .to_vec()
        };
        for stair in spatial::objects(&snapshot, types::STAIR) {
            let Some(placed) = stair::Placed::of(&snapshot, &stair) else {
                continue;
            };
            if skip.contains(&stair.id) {
                continue;
            }
            let name = self.name_of(stair.id);
            let here = stair.header.owner == Some(storey);
            let Ok(run) = &placed.layout else {
                if here {
                    add(name, placed.outline());
                }
                continue;
            };
            if here {
                add(name.clone(), run.footprint());
                if let Some(first) = run.runs.first() {
                    let back = [-first.dir[0], -first.dir[1]];
                    let foot = floor(first.start, back, placed.stair.width);
                    add(format!("{FLOOR} in front of {name}"), foot);
                }
            } else if (placed.base + run.height - level).abs() < 0.1 {
                let (at, d) = run.arrival();
                add(format!("the opening above {name}"), run.opening());
                let head = floor(at, d, placed.stair.width);
                add(format!("{FLOOR} at the top of {name}"), head);
            }
        }
        for span in elevator::spans(&snapshot)
            .into_iter()
            .chain(opening::shafts(&snapshot))
        {
            if !skip.contains(&span.id) && span.z.0 < level + 0.5 && span.z.1 > level - 0.5 {
                add(self.name_of(span.id), span.outline);
            }
        }
        for column in spatial::children(&snapshot, types::COLUMN, storey) {
            if !skip.contains(&column.id) {
                let points = column_outline(&snapshot, &column).unwrap_or_default();
                add(self.name_of(column.id), points);
            }
        }
        out
    }

    /// How far a side can move outward by `by` (inward when negative); refuses with the reason.
    /// A facade moves only with the whole building (`whole`).
    fn room_to_move(
        &self,
        layout: &Layout,
        at: usize,
        run: &Run,
        by: f64,
        whole: bool,
    ) -> Result<(), String> {
        let region = &layout.regions[at];
        let side = run.side().name();
        for edge in &run.edges {
            let wall = straight(layout, edge.wall)?;
            let n = edge.outward();
            for across in layout.across(at, edge) {
                let next = match across.region {
                    Some(j) => &layout.regions[j],
                    None if whole && by > 0.0 => continue,
                    None if whole => region,
                    None => {
                        return Err(format!(
                            "the {side} side of {} is a facade; `extend_building` moves the facade",
                            region.label()
                        ));
                    }
                };
                for k in [0.02, 0.25, 0.5, 0.75, 0.98] {
                    let t = across.span.0 + (across.span.1 - across.span.0) * k;
                    let from = plus(edge.a, edge.direction(), t);
                    let (free, whose) = if by > 0.0 {
                        let face = plus(from, n, wall.thickness);
                        (next.depth(face, n), next)
                    } else {
                        (region.depth(from, [-n[0], -n[1]]), region)
                    };
                    if free - by.abs() < KEEP {
                        return Err(format!(
                            "{} is only {} m deep there, so its wall cannot move {} m into it",
                            whose.label(),
                            round(free),
                            round(by.abs())
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    /// Whether the person wants the room of a region as large as it is.
    pub(super) fn keeps_size(&self, layout: &Layout, at: usize) -> bool {
        let room = layout.regions[at].room.as_ref();
        room.is_some_and(|r| self.keep.contains(&r.id))
    }

    /// Refuses a move of a side with the reason: no space, a slanting wall at an end, or something
    /// in the way. A facade moves only with the whole building, which takes `along` what stands
    /// in it.
    pub(super) fn may_slide(
        &self,
        layout: &Layout,
        at: usize,
        run: &Run,
        by: f64,
        along: Option<&[ObjectId]>,
    ) -> Result<(), String> {
        if along.is_none() && !self.across_dwellings {
            let mut stays = run.edges.iter().filter_map(|e| layout.border(at, e));
            if let Some(why) = stays.next() {
                return Err(why);
            }
        }
        let gives = run.edges.iter().flat_map(|e| layout.across(at, e));
        let gives = gives.filter_map(|a| if by > 0.0 { a.region } else { Some(at) });
        if let Some(kept) = gives.into_iter().find(|j| self.keeps_size(layout, *j)) {
            return Err(format!("{} keeps its size", layout.regions[kept].label()));
        }
        self.room_to_move(layout, at, run, by, along.is_some())?;
        let u = run.edges.first().map_or([1.0, 0.0], Edge::direction);
        for id in [run.before, run.after].into_iter().flatten() {
            if dot(direction(straight(layout, id)?), u).abs() > 1e-3 {
                return Err(format!(
                    "{} does not meet the wall that would move at a right angle",
                    layout.wall_name(id)
                ));
            }
        }
        self.clear_way(layout, run, by, along.unwrap_or_default())
    }

    /// Moves a side of the region `at` outward by `by` meters, inward when negative. The rooms
    /// behind it give or take the space. Gives what else had to move.
    pub(super) fn slide(
        &mut self,
        layout: &Layout,
        at: usize,
        run: &Run,
        by: f64,
    ) -> Result<Vec<String>, String> {
        let storey = layout.storey;
        let (Some(first), Some(last)) = (run.edges.first(), run.edges.last()) else {
            return Err("the side has no wall".to_owned());
        };
        let (u, n) = (first.direction(), first.outward());
        self.may_slide(layout, at, run, by, None)?;
        let (mut notes, homeless) = self.carry_openings(layout, run, by)?;
        // The corners on the baseline of the walls that move, and the walls that go on there.
        let corner = |edge: &Edge, end: P, at: Option<ObjectId>| -> Result<P, String> {
            let wall = straight(layout, edge.wall)?;
            let d = direction(wall);
            let t = match at {
                Some(at) => meets(layout, edge.wall, at)?,
                None => dot(sub(end, wall.start), d),
            };
            Ok(plus(wall.start, d, t))
        };
        let corners = [
            (
                corner(first, first.a, run.before)?,
                run.before.unwrap_or(first.wall),
            ),
            (
                corner(last, last.b, run.after)?,
                run.after.unwrap_or(last.wall),
            ),
        ];
        let mut pieces = run.walls();
        for (k, (point, _)) in corners.iter().enumerate() {
            let at = if k == 0 { 0 } else { pieces.len() - 1 };
            let now = self.layout(storey);
            let wall = *straight(&now, pieces[at])?;
            let t = dot(sub(*point, wall.start), direction(&wall));
            // The part of the wall on the side of the room's own stretch moves.
            let forward = (dot(direction(&wall), u) > 0.0) == (k == 0);
            pieces[at] = if forward && t > 0.02 {
                self.cut(storey, pieces[at], t)?.1
            } else if !forward && t < wall.length() - 0.02 {
                self.cut(storey, pieces[at], t)?.0
            } else {
                pieces[at]
            };
        }
        self.shift(&pieces, [n[0] * by, n[1] * by])?;
        for (point, side) in corners {
            self.close_step(storey, point, plus(point, n, by), side)?;
        }
        self.seat_rooms(layout, at, run, by)?;
        notes.extend(self.rehang(storey, homeless)?);
        self.ways_kept(layout)?;
        Ok(notes)
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one pass over the openings: reached, moved, taken out"
    )]
    /// Doors and windows in the walls that end at a moving side stay in their rooms: those the
    /// side would reach move along. A door without another place in its wall is taken out and
    /// given back, for [`Self::rehang`] once the walls stand.
    pub(super) fn carry_openings(
        &mut self,
        layout: &Layout,
        run: &Run,
        by: f64,
    ) -> Result<(Vec<String>, Vec<Homeless>), String> {
        let mut homeless = Vec::new();
        let (Some(first), Some(last)) = (run.edges.first(), run.edges.last()) else {
            return Ok((Vec::new(), homeless));
        };
        let (u, n) = (first.direction(), first.outward());
        let thick = run
            .edges
            .iter()
            .filter_map(|e| layout.wall(e.wall))
            .map(|w| w.thickness)
            .fold(0.0, f64::max);
        let long = dot(sub(last.b, first.a), u);
        let place = |p: P| dot(sub(p, first.a), n);
        let mut notes = Vec::new();
        // Those farthest from the side go first, so that they do not run into each other.
        let mut hosted: Vec<&super::layout::Hosted> = layout
            .hosted
            .iter()
            .filter(|h| {
                let t = dot(sub(h.at, first.a), u);
                let across = layout
                    .wall(h.wall)
                    .is_some_and(|w| !w.is_arc() && dot(direction(w), u).abs() < 1e-3);
                across && t > -0.6 && t < long + 0.6
            })
            .collect();
        hosted.sort_by(|a, b| (place(b.at) * by).total_cmp(&(place(a.at) * by)));
        let mut placed: Vec<(ObjectId, f64, f64)> = Vec::new();
        let here = self.workspace.snapshot();
        // Another side of the same edit may have taken one out already.
        for h in hosted
            .into_iter()
            .filter(|h| spatial::get(&here, h.id).is_some())
        {
            let (at, half) = (place(h.at), h.item.width / 2.0);
            // Beyond the wall for a side that moves outward, before it for one that moves inward.
            let (reached, to) = if by > 0.0 {
                let to = by + thick + CLEAR + half;
                (at > thick / 2.0 && at < to, to)
            } else {
                let to = by - CLEAR - half;
                (at < thick / 2.0 && at > to, to)
            };
            if !reached {
                placed.push((h.wall, at - half, at + half));
                continue;
            }
            let rooms = |p: P, half: f64| -> Vec<Option<usize>> {
                let reach = layout.wall(h.wall).map_or(0.2, |w| w.thickness) + 0.1;
                [-half, half]
                    .iter()
                    .flat_map(|e| [-reach, reach].map(|r| plus(plus(p, n, *e), u, r)))
                    .map(|q| layout.regions.iter().position(|r| inside(&r.polygon, q)))
                    .collect()
            };
            let same = |to: f64, half: f64| {
                let p = plus(h.at, n, to - at);
                let free = placed
                    .iter()
                    .chain(
                        &layout
                            .hosted
                            .iter()
                            .filter(|o| o.id != h.id && o.wall == h.wall)
                            .map(|o| {
                                let (c, w) = (place(o.at), o.item.width / 2.0);
                                (o.wall, c - w, c + w)
                            })
                            .collect::<Vec<_>>(),
                    )
                    .all(|(w, low, high)| {
                        *w != h.wall || to + half + CLEAR < *low || to - half - CLEAR > *high
                    });
                free && rooms(p, half) == rooms(h.at, half)
            };
            // The nearest place beyond the side, between the other doors of the wall.
            let next = |half: f64| {
                let to = to + by.signum() * (half - h.item.width / 2.0);
                (0..80)
                    .map(|k| to + f64::from(k) * 0.05 * by.signum())
                    .find(|to| same(*to, half))
            };
            // A window without one gets narrower.
            let less = (0..40)
                .map(|k| h.item.width - f64::from(k) * 0.1)
                .take_while(|w| *w >= NARROWEST && h.kind == "window")
                .find_map(|w| Some((next(w / 2.0)?, w)));
            if let Some((to, width)) = less.or_else(|| Some((next(half)?, h.item.width))) {
                let wall = straight(layout, h.wall)?;
                let step = (to - at) * dot(direction(wall), n);
                self.set(&[h.id], "distance", json!(h.item.distance + step))?;
                notes.push(format!("{} moved {} m", h.name, round((to - at).abs())));
                if width < h.item.width {
                    self.narrow(h.id, width)?;
                    notes.push(format!("{} is only {} m wide now", h.name, round(width)));
                }
                placed.push((h.wall, to - width / 2.0, to + width / 2.0));
            } else if h.kind != "window" {
                let on = rooms(h.at, half);
                let room = |k: usize| -> Option<ObjectId> {
                    Some(layout.regions[on[k]?].room.as_ref()?.id)
                };
                let snapshot = self.workspace.snapshot();
                homeless.push(Homeless {
                    name: h.name.clone(),
                    width: h.item.width,
                    kind: spatial::get(&snapshot, h.id)
                        .and_then(|o| {
                            archbuilder_model::element_type::type_of_object(&snapshot, &o)
                        })
                        .map(|(_, t)| t.id),
                    rooms: [room(0), room(1)],
                    opening: h.kind == "opening",
                });
                self.erase(vec![h.id])?;
            } else {
                return Err(format!(
                    "{} would stand in the wall and has no other place",
                    h.name
                ));
            }
        }
        Ok((notes, homeless))
    }

    /// Gives doors that lost their place another one in a wall between the same two rooms.
    pub(super) fn rehang(
        &mut self,
        storey: ObjectId,
        doors: Vec<Homeless>,
    ) -> Result<Vec<String>, String> {
        let mut notes = Vec::new();
        for door in doors {
            let none = |why: &str| {
                format!(
                    "{} would no longer open into its room and has no other place{why}",
                    door.name
                )
            };
            let [a, b] = door.rooms;
            let Some((a, b)) = a.or(b).zip(Some(b.filter(|_| a.is_some()))) else {
                return Err(none(""));
            };
            let now = self.layout(storey);
            let (at, to) = (now.of_room(a)?, b.map(|b| now.of_room(b)).transpose()?);
            let made = self
                .hang(&now, at, to, door.opening, door.width)
                .map_err(|e| none(&format!(": {e}")))?;
            if let Some(kind) = door.kind {
                self.act(
                    "archbuilder.type.assign",
                    json!({ "type": kind.to_string(), "objects": [made.to_string()] }),
                )?;
            }
            self.set(&[made], "name", json!(door.name))?;
            notes.push(format!(
                "{} is now at another place between the same rooms",
                door.name
            ));
        }
        Ok(notes)
    }

    /// Refuses when a stair, an elevator, a shaft or a column stands where the side would go.
    fn clear_way(
        &self,
        layout: &Layout,
        run: &Run,
        by: f64,
        along: &[ObjectId],
    ) -> Result<(), String> {
        let obstacles = self.obstacles_but(layout.storey, along);
        for edge in &run.edges {
            let n = edge.outward();
            let thick = layout.wall(edge.wall).map_or(0.0, |w| w.thickness);
            let (near, far) = if by > 0.0 {
                (thick, thick + by)
            } else {
                (by, 0.0)
            };
            let long = edge.length();
            if let Some(o) = obstacles.iter().find(|o| {
                let [(l, r), (low, high)] = extents(&o.points, edge.a, edge.direction(), n);
                l + 0.02 < long && r > 0.02 && low + 0.02 < far && high > near + 0.02
            }) {
                return Err(o.refusal());
            }
        }
        Ok(())
    }

    /// Closes the step a moved wall leaves in a line: the walls that stayed at `old` are joined
    /// to `new` by a wall like `like`, or by that wall itself.
    pub(super) fn close_step(
        &mut self,
        storey: ObjectId,
        old: P,
        new: P,
        like: ObjectId,
    ) -> Result<(), String> {
        let now = self.layout(storey);
        let stays = now.walls.values().any(|(_, w)| on(w, old));
        let closed = now.walls.values().any(|(_, w)| on(w, old) && on(w, new));
        if !stays || closed || length(sub(old, new)) <= JOIN_TOLERANCE {
            return Ok(());
        }
        let wall = *straight(&now, like)?;
        let forward = dot(direction(&wall), sub(old, new)) > 0.0;
        let (start, end) = if forward { (new, old) } else { (old, new) };
        let snapshot = self.workspace.snapshot();
        let object = spatial::get(&snapshot, like).ok_or("a wall is gone")?;
        let mut params = json!({
            "start": start,
            "end": end,
            "storey": storey.to_string(),
            "location_line": wall.location.name(),
            "base_offset": wall.base_offset,
        });
        if let Some((_, t)) = archbuilder_model::element_type::type_of_object(&snapshot, &object) {
            params["type"] = json!(t.id.to_string());
        }
        match Wall::top_level(&object.values) {
            Some(top) => params["top_level"] = json!(top.to_string()),
            None => params["height"] = json!(wall.height),
        }
        let step = id_of(&self.act("archbuilder.wall.create", params)?, "wall")?;
        // One wall instead of two, where they can be one.
        let now = self.layout(storey);
        let (Some(a), Some(b)) = (now.wall(like), now.wall(step)) else {
            return Ok(());
        };
        let merge = json!({
            "first": clear_point(&now, like, a, (0.0, a.length())),
            "other": clear_point(&now, step, b, (0.0, b.length())),
            "storey": storey.to_string(),
        });
        let _ = self.attempt(|t| t.act("archbuilder.wall.merge", merge));
        Ok(())
    }

    /// Keeps the placement point of every room beside a moved side in its room.
    pub(super) fn seat_rooms(
        &mut self,
        old: &Layout,
        at: usize,
        run: &Run,
        by: f64,
    ) -> Result<(), String> {
        let now = self.layout(old.storey);
        // A point of each room beside the wall after the move.
        let mut wanted: Vec<(ObjectId, P)> = Vec::new();
        let mut want = |region: &Region, p: P| {
            if let Some(room) = &region.room
                && !wanted.iter().any(|(id, ..)| *id == room.id)
            {
                wanted.push((room.id, p));
            }
        };
        for edge in &run.edges {
            let n = edge.outward();
            let thick = old.wall(edge.wall).map_or(0.0, |w| w.thickness);
            for across in old.across(at, edge) {
                let middle = f64::midpoint(across.span.0, across.span.1);
                let face = plus(edge.a, edge.direction(), middle);
                want(&old.regions[at], plus(face, n, by - 0.1));
                if let Some(j) = across.region {
                    want(&old.regions[j], plus(face, n, by + thick + 0.1));
                }
            }
        }
        let snapshot = self.workspace.snapshot();
        for (id, probe) in wanted {
            // The move of the wall may have put the room back in its space already.
            let Some(point) = spatial::get(&snapshot, id)
                .and_then(|object| room::Room::from_values(&object.values))
                .map(|room| room.point)
            else {
                continue;
            };
            let region = now
                .regions
                .iter()
                .find(|r| inside(&r.polygon, probe))
                .ok_or("the rooms beside the wall would not be closed any more")?;
            if !inside(&region.polygon, point) {
                let to = room::pole_of(std::slice::from_ref(&region.polygon))
                    .ok_or("a room has no place for its label")?;
                self.shift(&[id], sub(to, point))?;
            }
        }
        Ok(())
    }

    /// Takes the wall away between the regions `a` and `b`. Gives the length that was opened.
    pub(super) fn open_between(
        &mut self,
        layout: &Layout,
        a: usize,
        b: usize,
    ) -> Result<f64, String> {
        let region = &layout.regions[a];
        let n = region.edges.len();
        let mut opened = 0.0;
        // From the last to the first, so that the pieces of one wall keep their distances.
        let mut cuts: Vec<(ObjectId, f64, f64)> = Vec::new();
        for (k, edge) in region.edges.iter().enumerate() {
            for across in layout.across(a, edge) {
                if across.region != Some(b) {
                    continue;
                }
                let wall = straight(layout, edge.wall)?;
                let other = &layout.regions[b];
                // The wall that ends the stretch: that of the region whose corner is there.
                let ends = |t: f64, start: bool| -> Result<f64, String> {
                    let own = if start {
                        t < 0.02
                    } else {
                        t > edge.length() - 0.02
                    };
                    let neighbor = if own {
                        region.edges[if start { (k + n - 1) % n } else { (k + 1) % n }].wall
                    } else {
                        let m = other.edges.len();
                        let p = plus(edge.a, edge.direction(), t);
                        let hit = (0..m)
                            .find(|i| {
                                let f = &other.edges[*i];
                                f.wall == edge.wall
                                    && dot(sub(if start { f.b } else { f.a }, p), edge.direction())
                                        .abs()
                                        < 0.02
                            })
                            .ok_or("the end of the wall between the rooms was not found")?;
                        other.edges[if start {
                            (hit + 1) % m
                        } else {
                            (hit + m - 1) % m
                        }]
                        .wall
                    };
                    if neighbor == edge.wall {
                        return Err("the wall between the rooms has no clear end".to_owned());
                    }
                    meets(layout, edge.wall, neighbor)
                };
                let (s, e) = (ends(across.span.0, true)?, ends(across.span.1, false)?);
                let (from, to) = (s.min(e).max(0.0), s.max(e).min(wall.length()));
                cuts.push((edge.wall, from, to));
                opened += across.span.1 - across.span.0;
            }
        }
        if cuts.is_empty() {
            return Err(format!(
                "there is no wall between {} and {}",
                region.label(),
                layout.regions[b].label()
            ));
        }
        cuts.sort_by(|x, y| y.1.total_cmp(&x.1));
        for (wall, from, to) in cuts {
            let piece = self.piece(layout.storey, wall, (from, to))?;
            self.act(
                "archbuilder.wall.delete",
                json!({ "walls": [piece.to_string()] }),
            )?;
        }
        Ok(opened)
    }
}
