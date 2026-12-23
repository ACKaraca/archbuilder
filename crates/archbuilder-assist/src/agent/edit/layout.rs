//! The rooms of a storey with what is on each of their sides, read from the walls.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::ObjectId;
use arc_doc::Snapshot;
use archbuilder_model::floor::{self, Face};
use archbuilder_model::insert::{self, Insert};
use archbuilder_model::wall::Wall;
use archbuilder_model::{room, separation, spatial, types};
use schemars::JsonSchema;
use serde::Deserialize;

use super::uses;
use crate::outside;
use crate::plan::Use;

/// A point or a vector in meters.
pub(super) type P = [f64; 2];

/// The part of a side that must be free of rooms to count as a facade.
const FACADE: f64 = 0.4;
/// The least length in which two rooms are neighbors.
const SHARED: f64 = 0.05;

pub(super) fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}

pub(super) fn plus(a: P, b: P, by: f64) -> P {
    [a[0] + b[0] * by, a[1] + b[1] * by]
}

pub(super) fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

pub(super) fn length(a: P) -> f64 {
    a[0].hypot(a[1])
}

/// The direction of a vector; none for a very short one.
pub(super) fn unit(a: P) -> Option<P> {
    let l = length(a);
    (l > 1e-9).then(|| [a[0] / l, a[1] / l])
}

/// The corners of the rectangle around points.
pub(super) fn bounds(points: &[P]) -> (P, P) {
    if points.is_empty() {
        return ([0.0; 2], [0.0; 2]);
    }
    points
        .iter()
        .fold(([f64::MAX; 2], [f64::MIN; 2]), |(l, h), p| {
            (
                [l[0].min(p[0]), l[1].min(p[1])],
                [h[0].max(p[0]), h[1].max(p[1])],
            )
        })
}

/// The extents of points along two directions, from `from`.
pub(super) fn extents(points: &[P], from: P, u: P, n: P) -> [(f64, f64); 2] {
    [u, n].map(|d| {
        points
            .iter()
            .map(|p| dot(sub(*p, from), d))
            .fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(v), h.max(v)))
    })
}

/// The direction of a shape that is nearest to east: that of most of its sides, which stand at
/// right angles in a turned building too.
pub(super) fn axis(polygon: &[P]) -> P {
    let n = polygon.len();
    // Four times the angle is the same for all sides at right angles.
    let sum = (0..n).fold([0.0; 2], |s, k| {
        let d = sub(polygon[(k + 1) % n], polygon[k]);
        let angle = 4.0 * d[1].atan2(d[0]);
        plus(s, [angle.cos(), angle.sin()], length(d))
    });
    let angle = sum[1].atan2(sum[0]) / 4.0;
    if angle.abs() < 1e-6 {
        [1.0, 0.0]
    } else {
        [angle.cos(), angle.sin()]
    }
}

/// `p` along the axis `u` and across it.
pub(super) fn local(p: P, u: P) -> P {
    [dot(p, u), dot(p, [-u[1], u[0]])]
}

/// The point that [`local`] gave.
pub(super) fn world(p: P, u: P) -> P {
    [p[0] * u[0] - p[1] * u[1], p[0] * u[1] + p[1] * u[0]]
}

/// The size of a shape along its axis and across it.
pub(super) fn size(polygon: &[P]) -> P {
    let u = axis(polygon);
    let (low, high) = bounds(&polygon.iter().map(|p| local(*p, u)).collect::<Vec<_>>());
    sub(high, low)
}

/// The distance from `from` to the boundary of the polygon in direction `d`.
pub(super) fn depth(polygon: &[P], from: P, d: P) -> f64 {
    let n = polygon.len();
    (0..n)
        .filter_map(|k| {
            let (a, b) = (polygon[k], polygon[(k + 1) % n]);
            let along = unit(sub(b, a))?;
            let normal = [along[1], -along[0]];
            let speed = dot(d, normal);
            if speed < 1e-6 {
                return None;
            }
            let far = dot(sub(a, from), normal) / speed;
            let at = dot(sub(plus(from, d, far), a), along);
            (far > 1e-3 && at > -1e-6 && at < length(sub(b, a)) + 1e-6).then_some(far)
        })
        .fold(f64::INFINITY, f64::min)
}

/// Whether `p` is inside the polygon.
pub(super) fn inside(polygon: &[P], p: P) -> bool {
    floor::Boundary {
        loops: vec![polygon.to_vec()],
        bulges: Vec::new(),
    }
    .contains(p)
}

/// A side of the plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum Side {
    /// Toward +y.
    North,
    /// Toward -y.
    South,
    /// Toward +x.
    East,
    /// Toward -x.
    West,
}

impl Side {
    pub(super) const ALL: [Self; 4] = [Self::North, Self::East, Self::South, Self::West];

    /// The side a direction points to.
    pub(super) fn of(d: P) -> Self {
        // A building turned by just 45 degrees still has four sides.
        let d = [d[0] + 1e-3 * d[1], d[1] - 1e-3 * d[0]];
        if d[0].abs() > d[1].abs() {
            if d[0] > 0.0 { Self::East } else { Self::West }
        } else if d[1] > 0.0 {
            Self::North
        } else {
            Self::South
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::North => "north",
            Self::South => "south",
            Self::East => "east",
            Self::West => "west",
        }
    }

    /// The direction the side is in.
    pub(super) fn direction(self) -> P {
        match self {
            Self::North => [0.0, 1.0],
            Self::South => [0.0, -1.0],
            Self::East => [1.0, 0.0],
            Self::West => [-1.0, 0.0],
        }
    }

    /// Whether the side lies along x from the middle.
    pub(super) fn along_x(self) -> bool {
        matches!(self, Self::East | Self::West)
    }
}

/// A stretch of the boundary of a region, on the face of a wall. The region is on its left.
#[derive(Debug, Clone, Copy)]
pub(super) struct Edge {
    pub(super) wall: ObjectId,
    pub(super) a: P,
    pub(super) b: P,
}

impl Edge {
    pub(super) fn direction(&self) -> P {
        unit(sub(self.b, self.a)).unwrap_or([1.0, 0.0])
    }

    /// Away from the region.
    pub(super) fn outward(&self) -> P {
        let d = self.direction();
        [d[1], -d[0]]
    }

    pub(super) fn length(&self) -> f64 {
        length(sub(self.b, self.a))
    }

    pub(super) fn side(&self) -> Side {
        Side::of(self.outward())
    }
}

/// The room of a region.
#[derive(Debug, Clone)]
pub(super) struct Named {
    pub(super) id: ObjectId,
    pub(super) label: String,
    pub(super) name: String,
    pub(super) point: P,
    /// The dwelling, in a building with several.
    pub(super) home: Option<String>,
}

/// A space closed by walls.
#[derive(Debug, Clone)]
pub(super) struct Region {
    /// The room placed in it.
    pub(super) room: Option<Named>,
    /// The corners at the faces of the walls, counterclockwise.
    pub(super) polygon: Vec<P>,
    /// The net area.
    pub(super) area: f64,
    pub(super) edges: Vec<Edge>,
}

impl Region {
    pub(super) fn label(&self) -> String {
        match &self.room {
            Some(room) => room.label.clone(),
            None => format!("a space without a room ({:.1} m²)", self.area),
        }
    }

    /// The size from west to east and from south to north, along its own sides.
    pub(super) fn size(&self) -> P {
        size(&self.polygon)
    }

    /// The clear distance from `from`, on its boundary, to the boundary across in direction `d`.
    pub(super) fn depth(&self, from: P, d: P) -> f64 {
        depth(&self.polygon, from, d)
    }
}

/// What is on the other side of a stretch of an edge.
#[derive(Debug, Clone, Copy)]
pub(super) struct Across {
    /// The region; none is the outside.
    pub(super) region: Option<usize>,
    /// The stretch, from the start of the edge.
    pub(super) span: (f64, f64),
}

/// A door, a window or an opening in a wall.
#[derive(Debug, Clone)]
pub(super) struct Hosted {
    pub(super) id: ObjectId,
    pub(super) wall: ObjectId,
    pub(super) kind: &'static str,
    pub(super) name: String,
    pub(super) item: Insert,
    /// Its middle on the baseline of the wall.
    pub(super) at: P,
}

/// A storey with its walls and the spaces between them.
pub(super) struct Layout {
    pub(super) storey: ObjectId,
    pub(super) walls: BTreeMap<ObjectId, (String, Wall)>,
    pub(super) regions: Vec<Region>,
    pub(super) hosted: Vec<Hosted>,
}

/// A closed space, before its room is known.
fn closed(r: &floor::WallRegion, by_id: &BTreeMap<ObjectId, Wall>) -> Region {
    let chain: Vec<(ObjectId, Wall)> = r
        .walls
        .iter()
        .flatten()
        .filter_map(|id| by_id.get(id).map(|w| (*id, *w)))
        .collect();
    let corners = floor::vertices_of_walls(&chain, Face::Interior, 0.0).unwrap_or_default();
    let n = corners.len();
    let edges = (0..n)
        .filter_map(|k| {
            Some(Edge {
                wall: corners[k].edge?.wall,
                a: corners[k].point,
                b: corners[(k + 1) % n].point,
            })
        })
        .filter(|e| e.length() > 1e-6)
        .collect();
    let polygon: Vec<P> = if n == 0 {
        r.polygon.clone()
    } else {
        corners.iter().map(|v| v.point).collect()
    };
    Region {
        room: None,
        area: floor::signed_area(&polygon),
        polygon,
        edges,
    }
}

impl Layout {
    pub(super) fn read(snapshot: &Snapshot, storey: ObjectId) -> Self {
        // A garage or a garden wall is not of the house: to its rooms it is outside.
        Self::without(snapshot, storey, &outside::parts(snapshot))
    }

    /// The storey as if the walls and rooms in `beside` were not there.
    pub(super) fn without(
        snapshot: &Snapshot,
        storey: ObjectId,
        beside: &BTreeSet<ObjectId>,
    ) -> Self {
        let mut walls = BTreeMap::new();
        let mut hosted = Vec::new();
        for object in spatial::walls(snapshot, storey) {
            if beside.contains(&object.id) {
                continue;
            }
            let Some(wall) = Wall::of(snapshot, &object) else {
                continue;
            };
            for (item, data) in insert::hosted(snapshot, object.id) {
                let key = spatial::type_of(snapshot, item.id).unwrap_or_default();
                hosted.push(Hosted {
                    id: item.id,
                    wall: object.id,
                    kind: match data.kind {
                        insert::Kind::Window => "window",
                        _ if key == types::DOOR || key == types::FAMILY_INSERT => "door",
                        _ => "opening",
                    },
                    name: types::text(&item.values, 0).unwrap_or_default().to_owned(),
                    at: wall.point_at(data.distance),
                    item: data,
                });
            }
            let name = types::text(&object.values, 0).unwrap_or_default();
            walls.insert(object.id, (name.to_owned(), wall));
        }
        let mut bounds = separation::room_bounds(snapshot, storey);
        bounds.retain(|(id, _)| !beside.contains(id));
        let found = floor::regions(&bounds).unwrap_or_default();
        let by_id: BTreeMap<ObjectId, Wall> = bounds.iter().copied().collect();
        let mut regions: Vec<Region> = found.iter().map(|r| closed(r, &by_id)).collect();
        for entry in room::of_storey(snapshot, storey) {
            if beside.contains(&entry.id) {
                continue;
            }
            let Some(at) = floor::smallest_around(&found, entry.room.point) else {
                continue;
            };
            let region = &mut regions[at];
            region.area = entry.area().unwrap_or(region.area);
            // Of two rooms in one space the first counts.
            region.room.get_or_insert_with(|| Named {
                id: entry.id,
                label: super::label(&entry.room),
                name: entry.room.name.clone(),
                point: entry.room.point,
                home: entry.room.department,
            });
        }
        // Departments are dwellings where people live in them.
        let lived = regions.iter().filter_map(|r| r.room.as_ref()).any(|r| {
            r.home.is_some()
                && matches!(
                    uses::of_name(&r.name),
                    Some(Use::Living | Use::Bedroom | Use::Kitchen)
                )
        });
        if !lived {
            for room in regions.iter_mut().filter_map(|r| r.room.as_mut()) {
                room.home = None;
            }
        }
        Self {
            storey,
            walls,
            regions,
            hosted,
        }
    }

    /// Gives the rooms the areas of the room schedule, where shafts are taken off.
    pub(super) fn as_scheduled(&mut self, snapshot: &Snapshot) {
        for entry in room::of_storey(snapshot, self.storey) {
            let own = |r: &&mut Region| r.room.as_ref().is_some_and(|n| n.id == entry.id);
            if let (Some(region), Some(area)) = (
                self.regions.iter_mut().find(own),
                room::net_area(snapshot, &entry),
            ) {
                region.area = area;
            }
        }
    }

    /// The region of a room.
    pub(super) fn of_room(&self, id: ObjectId) -> Result<usize, String> {
        let at = self
            .regions
            .iter()
            .position(|r| r.room.as_ref().is_some_and(|n| n.id == id))
            .ok_or("the room is not closed by walls, so its shape is not known")?;
        if self.regions[at].edges.is_empty() {
            return Err("the shape of the room cannot be read from its walls".to_owned());
        }
        Ok(at)
    }

    /// Why the wall at an edge stays: a room behind it is of another dwelling, or of all.
    pub(super) fn border(&self, at: usize, edge: &Edge) -> Option<String> {
        let home = |k: usize| self.regions[k].room.as_ref().map(|r| &r.home);
        let own = home(at)?;
        let other = self
            .across(at, edge)
            .into_iter()
            .filter_map(|a| a.region)
            .find(|k| home(*k).is_some_and(|h| h != own))?;
        Some(format!(
            "{} is not of the same dwelling, and the wall to it moves only with \
             `from_neighbor_dwelling`",
            self.regions[other].label()
        ))
    }

    pub(super) fn wall(&self, id: ObjectId) -> Option<&Wall> {
        self.walls.get(&id).map(|(_, w)| w)
    }

    pub(super) fn wall_name(&self, id: ObjectId) -> String {
        self.walls
            .get(&id)
            .map_or_else(|| "a room separation line".to_owned(), |(n, _)| n.clone())
    }

    /// Whether a door, an opening or a separation line leads from the region to another one.
    pub(super) fn joined(&self, at: usize) -> bool {
        self.regions[at].edges.iter().any(|e| {
            let mut inner = self
                .across(at, e)
                .into_iter()
                .filter(|a| a.region.is_some());
            if self.walls.contains_key(&e.wall) {
                inner.any(|a| self.along(e, a.span).iter().any(|h| h.kind != "window"))
            } else {
                inner.next().is_some()
            }
        })
    }

    /// The halls and corridors beside a region.
    pub(super) fn halls(&self, at: usize) -> Vec<usize> {
        let mut out: Vec<usize> = self.regions[at]
            .edges
            .iter()
            .flat_map(|e| self.across(at, e))
            .filter_map(|a| a.region)
            .filter(|j| {
                let room = self.regions[*j].room.as_ref();
                matches!(
                    room.and_then(|r| uses::of_name(&r.name)),
                    Some(Use::Hall | Use::Corridor | Use::Lobby)
                )
            })
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// What is on the other side of an edge of the region `at`, in order.
    pub(super) fn across(&self, at: usize, edge: &Edge) -> Vec<Across> {
        let (d, l) = (edge.direction(), edge.length());
        let mut out: Vec<Across> = Vec::new();
        for (j, other) in self.regions.iter().enumerate() {
            for f in other.edges.iter().filter(|f| f.wall == edge.wall) {
                if (j == at && f.a == edge.a) || dot(d, f.direction()) > -0.9 {
                    continue;
                }
                let span = (
                    dot(sub(f.b, edge.a), d).max(0.0),
                    dot(sub(f.a, edge.a), d).min(l),
                );
                if span.1 - span.0 > SHARED {
                    out.push(Across {
                        region: Some(j),
                        span,
                    });
                }
            }
        }
        out.sort_by(|a, b| a.span.0.total_cmp(&b.span.0));
        let mut free = Vec::new();
        let mut at = 0.0;
        for span in out.iter().map(|a| a.span).chain([(l, l)]) {
            if span.0 - at > FACADE {
                free.push(Across {
                    region: None,
                    span: (at, span.0),
                });
            }
            at = span.1.max(at);
        }
        out.extend(free);
        out.sort_by(|a, b| a.span.0.total_cmp(&b.span.0));
        out
    }

    /// The openings along a stretch of an edge.
    pub(super) fn along(&self, edge: &Edge, span: (f64, f64)) -> Vec<&Hosted> {
        let d = edge.direction();
        self.hosted
            .iter()
            .filter(|h| h.wall == edge.wall)
            .filter(|h| {
                let t = dot(sub(h.at, edge.a), d);
                t > span.0 && t < span.1
            })
            .collect()
    }

    /// The floor that must stay free on both sides of a door, to `reach` from its wall.
    pub(super) fn door_floor(&self, h: &Hosted, reach: f64) -> Option<[P; 4]> {
        let u = self.wall(h.wall)?.tangent_at(h.item.distance);
        let n = [-u[1], u[0]];
        let half = h.item.width / 2.0 + 0.05;
        Some(
            [
                (half, reach),
                (half, -reach),
                (-half, -reach),
                (-half, reach),
            ]
            .map(|(a, b)| plus(plus(h.at, u, a), n, b)),
        )
    }

    /// What is on the two sides of a wall: on the left of its direction, and on the right.
    pub(super) fn sides(&self, wall: ObjectId) -> [Vec<String>; 2] {
        let mut out = [Vec::new(), Vec::new()];
        let Some(w) = self.wall(wall) else { return out };
        let Some(d) = unit(sub(w.end, w.start)) else {
            return out;
        };
        for region in &self.regions {
            for edge in region.edges.iter().filter(|e| e.wall == wall) {
                let list = &mut out[usize::from(dot(edge.direction(), d) < 0.0)];
                let label = region.label();
                if !list.contains(&label) {
                    list.push(label);
                }
            }
        }
        for list in &mut out {
            if list.is_empty() {
                list.push("outside".to_owned());
            }
        }
        out
    }
}
