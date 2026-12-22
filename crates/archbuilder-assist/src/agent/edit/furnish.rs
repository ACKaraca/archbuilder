//! Furniture of rooms: set out by use, taken away, and set out again where an edit moved a wall
//! or a door into it.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::ObjectId;
use arc_doc::Snapshot;
use archbuilder_model::family::library;
use archbuilder_model::family::loaded::{self, Component};
use archbuilder_model::{spatial, types};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::layout::{
    Edge, Hosted, Layout, P, Region, Side, axis, bounds, depth, dot, inside, length, local, plus,
    sub, unit, world,
};
use super::stairs::use_of;
use super::{openings, uses};
use crate::agent::Answer;
use crate::agent::tools::{Toolbox, read, tool};
use crate::furniture::{self, DOOR};
use crate::geom::{self, Mm, Rect, mm};
use crate::plan::Use;
use crate::provider::Tool;

/// A piece this near to a wall stands against it.
const NEAR: f64 = 0.1;
/// How far a piece may reach over the edge of its room.
const SLACK: f64 = 0.03;
/// A device with its middle this near to a wall hangs on it.
const ON_WALL: f64 = 0.3;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FurnishRooms {
    /// The rooms, by number, name or identifier; every room of the storey when empty.
    #[serde(default)]
    rooms: Vec<String>,
    /// The storey; every storey when both are left out.
    #[serde(default)]
    storey: Option<String>,
    /// Only takes the furniture away.
    #[serde(default)]
    clear: bool,
}

pub(super) fn tools() -> Vec<Tool> {
    vec![tool::<FurnishRooms>(
        "furnish_rooms",
        "Sets out furniture that fits the use of the rooms, which their names tell, clear of the \
         doors; what stood there before is replaced. With `clear` it only takes the furniture \
         away.",
    )]
}

/// The pieces of a storey and the room each stands in, before an edit.
pub(super) struct Contents {
    pub(super) pieces: BTreeMap<ObjectId, ObjectId>,
    doors: BTreeSet<ObjectId>,
    /// The shape of each room.
    shapes: BTreeMap<ObjectId, Vec<P>>,
}

/// Whether each side of a piece stands against the boundary of a room.
fn against(polygon: &[P], (low, high): (P, P)) -> [bool; 4] {
    let middle = [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0];
    [
        [low[0] - NEAR, middle[1]],
        [high[0] + NEAR, middle[1]],
        [middle[0], low[1] - NEAR],
        [middle[0], high[1] + NEAR],
    ]
    .map(|p| !inside(polygon, p))
}

/// The rectangle a piece covers, turned as the piece is.
pub(super) fn footprint(snapshot: &Snapshot, component: &Component) -> Vec<P> {
    let straight = Component {
        origin: [0.0; 2],
        rotation: 0.0,
        ..component.clone()
    };
    let (sin, cos) = component.rotation.sin_cos();
    loaded::outline(snapshot, &straight)
        .iter()
        .map(|p| plus(component.origin, world(*p, [cos, sin]), 1.0))
        .collect()
}

/// The rectangle around a piece along the axis `u` of its room.
fn outline(snapshot: &Snapshot, component: &Component, u: P) -> (P, P) {
    let points = footprint(snapshot, component);
    bounds(&points.iter().map(|p| local(*p, u)).collect::<Vec<_>>())
}

/// Whether the component is furniture, sanitary ware or a kitchen unit of the library.
fn is_furniture(snapshot: &Snapshot, component: &Component) -> bool {
    let family = loaded::family_types(snapshot)
        .into_iter()
        .find(|t| t.id == component.family_type)
        .and_then(|t| spatial::get(snapshot, t.family))
        .and_then(|o| loaded::Loaded::of(&o));
    family.is_some_and(|f| {
        library::FAMILIES
            .iter()
            .filter(|(_, group, ..)| matches!(*group, "furniture" | "sanitary" | "kitchen"))
            .any(|(key, ..)| library::family_id(key) == f.family)
    })
}

/// The furniture of a storey: the English name of its family and what it covers.
pub(in crate::agent) fn standing(
    snapshot: &Snapshot,
    storey: ObjectId,
) -> Vec<(ObjectId, String, Vec<P>)> {
    let names = families(snapshot, false);
    let mut known = BTreeMap::new();
    spatial::children(snapshot, types::COMPONENT, storey)
        .into_iter()
        .filter_map(|o| Some((o.id, Component::of(&o)?)))
        .filter(|(_, c)| {
            *known
                .entry(c.family_type)
                .or_insert_with(|| is_furniture(snapshot, c))
        })
        .map(|(id, c)| {
            let name = names.get(&c.family_type).cloned().unwrap_or_default();
            (id, name, footprint(snapshot, &c))
        })
        .collect()
}

fn rect_of((low, high): (P, P)) -> Rect {
    Rect::new(mm(low[0]), mm(low[1]), mm(high[0]), mm(high[1]))
}

/// The largest rectangle in a region with right angles, along its axis `u`.
fn clear_rect(region: &Region, u: P) -> Option<(P, P)> {
    let square = region.edges.iter().all(|e| {
        let d = local(e.direction(), u);
        d[0].abs() < 1e-3 || d[1].abs() < 1e-3
    });
    if !square {
        return None;
    }
    let polygon: Vec<P> = region.polygon.iter().map(|p| local(*p, u)).collect();
    let lines = |axis: usize| {
        let mut out: Vec<f64> = polygon.iter().map(|p| p[axis]).collect();
        out.sort_by(f64::total_cmp);
        out.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
        out
    };
    let (xs, ys) = (lines(0), lines(1));
    let free = |i: usize, j: usize| {
        inside(
            &polygon,
            [(xs[i] + xs[i + 1]) / 2.0, (ys[j] + ys[j + 1]) / 2.0],
        )
    };
    let mut best: Option<(f64, (P, P))> = None;
    for i in 0..xs.len() {
        for k in i + 1..xs.len() {
            for j in 0..ys.len() {
                for l in j + 1..ys.len() {
                    let area = (xs[k] - xs[i]) * (ys[l] - ys[j]);
                    if best.is_none_or(|(b, _)| area > b + 1e-6)
                        && (i..k).all(|x| (j..l).all(|y| free(x, y)))
                    {
                        best = Some((area, ([xs[i], ys[j]], [xs[k], ys[l]])));
                    }
                }
            }
        }
    }
    best.map(|(_, r)| r)
}

/// The space on both sides of the doors and openings of a layout, along the axis `u`.
fn door_space(layout: &Layout, u: P, only: impl Fn(&ObjectId) -> bool) -> Vec<(P, P)> {
    layout
        .hosted
        .iter()
        .filter(|h| h.kind != "window" && only(&h.id))
        .filter_map(|h| {
            let floor = layout.door_floor(h, geom::meters(DOOR))?;
            Some(bounds(&floor.map(|p| local(p, u))))
        })
        .collect()
}

fn overlap(a: (P, P), b: (P, P), slack: f64) -> bool {
    (0..2).all(|i| a.0[i] + slack < b.1[i] && b.0[i] + slack < a.1[i])
}

/// The sides of the clear space with a window or without a wall behind.
fn outer(layout: &Layout, at: usize, (low, high): (P, P), u: P) -> BTreeSet<geom::Side> {
    let region = &layout.regions[at];
    let middle = [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0];
    let on = |side: Side, edge: &&Edge| {
        let face = if side.along_x() {
            [if side == Side::East { high[0] } else { low[0] }, middle[1]]
        } else {
            [
                middle[0],
                if side == Side::North { high[1] } else { low[1] },
            ]
        };
        Side::of(local(edge.outward(), u)) == side
            && dot(sub(local(edge.a, u), face), side.direction()).abs() < 1e-3
    };
    Side::ALL
        .into_iter()
        .filter(|side| {
            let edges: Vec<&Edge> = region.edges.iter().filter(|e| on(*side, e)).collect();
            let length: f64 = edges.iter().map(|e| e.length()).sum();
            let long = if side.along_x() {
                high[1] - low[1]
            } else {
                high[0] - low[0]
            };
            length + 0.3 < long
                || edges.iter().any(|e| {
                    layout.across(at, e).iter().any(|a| a.region.is_none())
                        || layout
                            .along(e, (0.0, e.length()))
                            .iter()
                            .any(|h| h.kind == "window")
                })
        })
        .map(|side| match side {
            Side::North => geom::Side::North,
            Side::South => geom::Side::South,
            Side::East => geom::Side::East,
            Side::West => geom::Side::West,
        })
        .collect()
}

/// The names of the families by the record of their types.
fn families(snapshot: &Snapshot, turkish: bool) -> BTreeMap<ObjectId, String> {
    let name = |of: ObjectId| {
        let family = loaded::Loaded::of(&*spatial::get(snapshot, of)?)?;
        let known = library::FAMILIES
            .iter()
            .find(|(key, ..)| library::family_id(key) == family.family);
        Some(known.map_or(family.name, |(.., en, tr)| {
            if turkish { *tr } else { *en }.to_owned()
        }))
    };
    loaded::family_types(snapshot)
        .into_iter()
        .filter_map(|t| Some((t.id, name(t.family)?)))
        .collect()
}

/// `Chair, 2 × Nightstand`.
fn counted(names: &[String]) -> String {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for name in names {
        *counts.entry(name).or_insert(0) += 1;
    }
    let one = |(name, n): (&str, usize)| match n {
        1 => name.to_owned(),
        _ => format!("{n} × {name}"),
    };
    counts.into_iter().map(one).collect::<Vec<_>>().join(", ")
}

/// Whether a shape covers the floor that a door, or an opening, needs.
fn blocks(layout: &Layout, h: &Hosted, shape: &[P]) -> bool {
    let (Some(wall), true) = (layout.wall(h.wall), h.kind != "window") else {
        return false;
    };
    let u = wall.tangent_at(h.item.distance);
    let own = |points: &[P]| bounds(&points.iter().map(|p| local(*p, u)).collect::<Vec<_>>());
    layout
        .door_floor(h, geom::meters(DOOR))
        .is_some_and(|floor| overlap(own(&floor), own(shape), SLACK))
}

/// Up to two places with the back of a piece at a wall of the region `at`, clear of the doors and
/// of `others`, the nearest to `wanted` first and those under a window last: its insertion point
/// and its rotation in degrees.
fn against_walls(
    snapshot: &Snapshot,
    layout: &Layout,
    at: usize,
    (piece, wanted): (&Component, P),
    others: &[Vec<P>],
) -> Vec<(P, f64)> {
    let region = &layout.regions[at];
    let straight = Component {
        origin: [0.0; 2],
        rotation: 0.0,
        ..piece.clone()
    };
    let (low, high) = bounds(&footprint(snapshot, &straight));
    let half = (high[0] - low[0]) / 2.0;
    let mut found: Vec<(bool, f64, P, f64)> = Vec::new();
    for edge in &region.edges {
        let (d, out) = (edge.direction(), edge.outward());
        // Its left to right along the wall, its back outward.
        let right = [out[1], -out[0]];
        let turn = right[1].atan2(right[0]);
        let mut t = half + SLACK;
        while t + half + SLACK < edge.length() {
            let back = plus(edge.a, d, t);
            let middle = plus(back, out, (low[1] - high[1]) / 2.0);
            let origin = plus(
                plus(back, right, -f64::midpoint(low[0], high[0])),
                out,
                -high[1] - 0.01,
            )
            .map(|v| (v * 1000.0).round() / 1000.0);
            let shape = footprint(
                snapshot,
                &Component {
                    origin,
                    rotation: turn,
                    ..piece.clone()
                },
            );
            let own =
                |points: &[P]| bounds(&points.iter().map(|p| local(*p, right)).collect::<Vec<_>>());
            let free = shape
                .iter()
                .all(|p| inside(&region.polygon, plus(*p, sub(middle, *p), 0.02)))
                && !layout.hosted.iter().any(|h| blocks(layout, h, &shape))
                && !others.iter().any(|o| overlap(own(o), own(&shape), SLACK));
            if free {
                let window = layout
                    .along(edge, (t - half, t + half))
                    .iter()
                    .any(|h| h.kind == "window");
                let turn = turn.to_degrees().round();
                found.push((window, length(sub(middle, wanted)), origin, turn));
            }
            t += 0.1;
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut out: Vec<(P, f64)> = Vec::new();
    for (_, _, p, turn) in found {
        if out.iter().all(|(q, _)| length(sub(p, *q)) > 1.0) {
            out.push((p, turn));
        }
        if out.len() == 2 {
            break;
        }
    }
    out
}

/// What can happen to a piece, by its place in the lists of [`Toolbox::furnished`].
const PLACED: usize = 0;
const AGAIN: usize = 1;
const MOVED: usize = 2;
const GONE: usize = 3;

/// How far the pieces `lost` go to stand against the walls of `now` as they did against those of
/// `was`; none when they would not all go the same way, would leave a row, or do not all fit there,
/// clear of `doors` and of the pieces that stay.
fn along_with(
    (was, now): (&[P], &[P]),
    lost: &[(P, P)],
    stay: &[(P, P)],
    doors: &[(P, P)],
) -> Option<P> {
    // The distance to the wall, from the middle of the side.
    let gap = |polygon: &[P], (low, high): (P, P), k: usize| {
        let middle = [
            f64::midpoint(low[0], high[0]),
            f64::midpoint(low[1], high[1]),
        ];
        let d = Side::ALL[k].direction();
        let half = if d[0] == 0.0 {
            high[1] - low[1]
        } else {
            high[0] - low[0]
        } / 2.0;
        depth(polygon, middle, d) - half
    };
    let mut by: Option<P> = None;
    for piece in lost {
        let mut own = [0.0; 2];
        for k in 0..4 {
            let old = gap(was, *piece, k);
            if old < NEAR {
                own = plus(own, Side::ALL[k].direction(), gap(now, *piece, k) - old);
            }
        }
        let first = *by.get_or_insert(own);
        if !own.iter().all(|v| v.is_finite()) || length(sub(own, first)) > 1e-3 {
            return None;
        }
    }
    let by = by?;
    // A row, as in a kitchen, stays together.
    if lost
        .iter()
        .any(|l| stay.iter().any(|s| overlap(*l, *s, -NEAR)))
    {
        return None;
    }
    let fits = lost.iter().all(|(low, high)| {
        let (low, high) = (plus(*low, by, 1.0), plus(*high, by, 1.0));
        [
            [low[0] + SLACK, low[1] + SLACK],
            [high[0] - SLACK, low[1] + SLACK],
            [high[0] - SLACK, high[1] - SLACK],
            [low[0] + SLACK, high[1] - SLACK],
        ]
        .iter()
        .all(|c| inside(now, *c))
            && stay
                .iter()
                .chain(doors)
                .all(|o| !overlap(*o, (low, high), SLACK))
    });
    fits.then_some(by)
}

impl Toolbox<'_> {
    /// What was placed, moved and taken away since `before` on the storeys that were there, room
    /// by room, as the model has it.
    pub(super) fn furnished(&self, before: &Snapshot) -> Vec<String> {
        let now = self.workspace.snapshot();
        let turkish = self.turkish();
        let mut out = Vec::new();
        for storey in spatial::objects(before, types::STOREY) {
            if spatial::get(&now, storey.id).is_none() {
                continue;
            }
            let read = |s: &Snapshot| -> BTreeMap<ObjectId, Component> {
                spatial::children(s, types::COMPONENT, storey.id)
                    .iter()
                    .filter_map(|o| Some((o.id, Component::of(o)?)))
                    .collect()
            };
            let (old, new) = (read(before), read(&now));
            if old == new {
                continue;
            }
            let mut rooms: BTreeMap<String, [Vec<String>; 4]> = BTreeMap::new();
            let mut tell = |s: &Snapshot, list: Vec<(&Component, usize)>| {
                if list.is_empty() {
                    return;
                }
                let (layout, names) = (Layout::read(s, storey.id), families(s, turkish));
                for (piece, part) in list {
                    let (low, high) = outline(s, piece, [1.0, 0.0]);
                    let middle = [
                        f64::midpoint(low[0], high[0]),
                        f64::midpoint(low[1], high[1]),
                    ];
                    let region = layout.regions.iter().find(|r| inside(&r.polygon, middle));
                    let room = region.map_or_else(
                        || if turkish { "Bahçe" } else { "Garden" }.to_owned(),
                        Region::label,
                    );
                    let name = names.get(&piece.family_type).cloned().unwrap_or_default();
                    rooms.entry(room).or_default()[part].push(name);
                }
            };
            let missing = old.iter().filter(|(id, _)| !new.contains_key(id));
            tell(before, missing.map(|(_, c)| (c, GONE)).collect());
            let far = |a: f64, b: f64| (a - b).abs() > 1e-3;
            let other = new.iter().filter_map(|(id, c)| match old.get(id) {
                None => Some((c, PLACED)),
                Some(o) => (far(o.origin[0], c.origin[0])
                    || far(o.origin[1], c.origin[1])
                    || far(o.rotation, c.rotation))
                .then_some((c, MOVED)),
            });
            tell(&now, other.collect());
            for (room, mut told) in rooms {
                for name in std::mem::take(&mut told[PLACED]) {
                    let was = told[GONE].iter().position(|g| *g == name);
                    if let Some(at) = was {
                        told[GONE].swap_remove(at);
                    }
                    told[if was.is_some() { AGAIN } else { PLACED }].push(name);
                }
                let mut parts = Vec::new();
                for (names, part) in told.iter().zip(0..) {
                    let names = Some(counted(names)).filter(|n| !n.is_empty());
                    parts.extend(names.map(|names| match part {
                        PLACED => format!("placed {names}"),
                        AGAIN => format!("set out again {names}"),
                        MOVED => format!("moved {names}"),
                        _ => format!("taken away {names}"),
                    }));
                }
                if !parts.is_empty() {
                    out.push(format!("{room}: {}", parts.join("; ")));
                }
            }
        }
        out
    }

    /// The furniture and the doors of a storey as they are.
    pub(super) fn contents(&self, storey: ObjectId) -> Contents {
        let snapshot = self.workspace.snapshot();
        let layout = self.layout(storey);
        let mut pieces = BTreeMap::new();
        for object in spatial::children(&snapshot, types::COMPONENT, storey) {
            let Some(component) = Component::of(&object) else {
                continue;
            };
            let (low, high) = outline(&snapshot, &component, [1.0, 0.0]);
            let middle = [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0];
            let room = layout
                .regions
                .iter()
                .filter(|r| inside(&r.polygon, middle))
                .find_map(|r| r.room.as_ref());
            if let Some(room) = room {
                pieces.insert(object.id, room.id);
            }
        }
        Contents {
            pieces,
            doors: layout.hosted.iter().map(|h| h.id).collect(),
            shapes: layout
                .regions
                .iter()
                .filter_map(|r| Some((r.room.as_ref()?.id, r.polygon.clone())))
                .collect(),
        }
    }

    /// Sets the furniture of a room out again where a wall or a new door is now in its way, and
    /// takes out what has no space. Says what else is in the way.
    pub(super) fn refit(
        &mut self,
        storey: ObjectId,
        before: &Contents,
    ) -> Result<Vec<String>, String> {
        let snapshot = self.workspace.snapshot();
        let layout = self.layout(storey);
        let mut out = Vec::new();
        for (at, region) in layout.regions.iter().enumerate() {
            let Some(room) = &region.room else { continue };
            let u = axis(&region.polygon);
            let own = |p: &[P]| -> Vec<P> { p.iter().map(|p| local(*p, u)).collect() };
            let polygon = own(&region.polygon);
            let doors = door_space(&layout, u, |id| !before.doors.contains(id));
            let shape = before.shapes.get(&room.id).map(|s| own(s));
            let mut hit = Vec::new();
            // What stands against a wall that moved, or in its way, and what does not.
            let (mut lost, mut stay) = (Vec::new(), Vec::new());
            for (id, _) in before.pieces.iter().filter(|(_, r)| **r == room.id) {
                let Some(component) = spatial::get(&snapshot, *id)
                    .as_deref()
                    .and_then(Component::of)
                else {
                    continue;
                };
                let (low, high) = outline(&snapshot, &component, u);
                let corners = [
                    [low[0] + SLACK, low[1] + SLACK],
                    [high[0] - SLACK, low[1] + SLACK],
                    [high[0] - SLACK, high[1] - SLACK],
                    [low[0] + SLACK, high[1] - SLACK],
                ];
                // What reaches into a wall by itself, a box or a riser, is not in its way.
                let outside = |p: &[P]| corners.iter().filter(|c| !inside(p, **c)).count();
                // It stands in the room that is new there.
                let theirs = layout.regions.iter().any(|r| {
                    r.room
                        .as_ref()
                        .is_some_and(|r| !before.shapes.contains_key(&r.id))
                        && outside(&own(&r.polygon)) == 0
                });
                if theirs {
                    continue;
                }
                let furniture = is_furniture(&snapshot, &component);
                let in_way = outside(&polygon) > shape.as_deref().map_or(0, outside)
                    || doors.iter().any(|d| overlap(*d, (low, high), SLACK));
                if in_way {
                    hit.push((*id, furniture));
                }
                // A piece that stood against a wall that is gone.
                let alone = shape.as_ref().is_some_and(|old| {
                    let now = against(&polygon, (low, high));
                    let was = against(old, (low, high));
                    was.iter().zip(now).any(|(was, now)| *was && !now)
                });
                if furniture {
                    let list = if in_way || alone {
                        &mut lost
                    } else {
                        &mut stay
                    };
                    list.push((*id, (low, high)));
                }
            }
            if hit.is_empty() && lost.is_empty() {
                continue;
            }
            let places = |list: &[(ObjectId, (P, P))]| list.iter().map(|l| l.1).collect::<Vec<_>>();
            let follow = shape.as_ref().and_then(|was| {
                let doors = door_space(&layout, u, |_| true);
                along_with((was, &polygon), &places(&lost), &places(&stay), &doors)
            });
            if let Some(by) = follow {
                let ids: Vec<ObjectId> = lost.iter().map(|l| l.0).collect();
                self.shift(&ids, world(by, u))?;
                hit.retain(|(_, furniture)| !furniture);
                lost.clear();
            }
            let use_ = uses::of_name(&room.name);
            let set = match use_ {
                Some(use_) if !lost.is_empty() => self
                    .furnish(&layout, at, use_, before)?
                    .is_some_and(|n| n > 0),
                _ => false,
            };
            let (pieces, rest): (Vec<_>, Vec<_>) = hit.into_iter().partition(|(_, f)| *f);
            if !set {
                self.erase(pieces.into_iter().map(|(id, _)| id).collect())?;
            }
            if !rest.is_empty() {
                let names = families(&snapshot, self.turkish());
                let rest: Vec<String> = rest
                    .iter()
                    .filter_map(|(id, _)| {
                        let piece = Component::of(&*spatial::get(&snapshot, *id)?)?;
                        names.get(&piece.family_type).cloned()
                    })
                    .collect();
                out.push(format!(
                    "a wall or a door of {} is now in the way of {}",
                    room.label,
                    counted(&rest)
                ));
            }
        }
        Ok(out)
    }

    /// Replaces the furniture of the region `at` by that of a room of the use. None when its
    /// shape cannot be furnished.
    fn furnish(
        &mut self,
        layout: &Layout,
        at: usize,
        use_: Use,
        before: &Contents,
    ) -> Result<Option<usize>, String> {
        let region = &layout.regions[at];
        let u = axis(&region.polygon);
        let Some(clear) = clear_rect(region, u) else {
            return Ok(None);
        };
        let stairs = self
            .stairs_at(layout.storey)
            .into_iter()
            .map(|b| bounds(&b.corners().map(|p| local(p, u))));
        let free: Vec<Rect> = door_space(layout, u, |_| true)
            .into_iter()
            .chain(stairs)
            .map(rect_of)
            .collect();
        // One eats on the storey with the kitchen.
        let dines = (0..layout.regions.len()).any(|k| use_of(layout, k) == Some(Use::Kitchen));
        let sides = outer(layout, at, clear, u);
        let pieces = furniture::of_room(rect_of(clear), sides, free, (use_, dines));
        // What stands there stays where nothing else would fit.
        if pieces.is_empty() {
            return Ok(Some(0));
        }
        self.empty(region, before)?;
        let wanted: BTreeSet<&str> = pieces.iter().map(|p| p.family).collect();
        let loaded = self.act(
            "archbuilder.family.load_library",
            json!({ "families": wanted }),
        )?;
        let type_of = |key: &str| {
            loaded["families"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|f| f["key"] == key)
                .map(|f| f["types"][0]["id"].clone())
        };
        let point = |p: [Mm; 2]| world(p.map(geom::meters), u);
        for piece in &pieces {
            self.act(
                "archbuilder.component.place",
                json!({
                    "storey": layout.storey.to_string(),
                    "type": type_of(piece.family),
                    "point": point(piece.at),
                    "rotation": f64::from(piece.turns) * std::f64::consts::FRAC_PI_2 + u[1].atan2(u[0]),
                }),
            )?;
        }
        Ok(Some(pieces.len()))
    }

    /// Takes the furniture of a region away. Gives the number of pieces.
    pub(super) fn empty(&mut self, region: &Region, before: &Contents) -> Result<usize, String> {
        let snapshot = self.workspace.snapshot();
        let Some(room) = &region.room else {
            return Ok(0);
        };
        let pieces: Vec<ObjectId> = before
            .pieces
            .iter()
            .filter(|(_, r)| **r == room.id)
            .map(|(id, _)| *id)
            .filter(|id| {
                spatial::get(&snapshot, *id)
                    .as_deref()
                    .and_then(Component::of)
                    .is_some_and(|c| is_furniture(&snapshot, &c))
            })
            .collect();
        let count = pieces.len();
        self.erase(pieces)?;
        Ok(count)
    }

    /// The outlines of what is no furniture on a storey: lights, sockets, radiators.
    pub(super) fn outlines(&self, storey: ObjectId) -> Vec<Vec<P>> {
        let snapshot = self.workspace.snapshot();
        spatial::children(&snapshot, types::COMPONENT, storey)
            .iter()
            .filter_map(|o| Component::of(o))
            .filter(|c| !is_furniture(&snapshot, c))
            .map(|c| footprint(&snapshot, &c))
            .collect()
    }

    /// Hangs the sockets, switches and boards whose wall is gone, or has a new door there, on
    /// the nearest free wall of `room`. They keep their circuits.
    pub(super) fn rehang_devices(
        &mut self,
        storey: ObjectId,
        room: ObjectId,
        before: &Contents,
    ) -> Result<Vec<String>, String> {
        let snapshot = self.workspace.snapshot();
        let layout = self.layout(storey);
        let region = &layout.regions[layout.of_room(room)?];
        let mut taken: Vec<P> = Vec::new();
        let mut moved = 0;
        for (id, old) in &before.pieces {
            if *old != room && spatial::get(&snapshot, *old).is_some() {
                continue;
            }
            let device = spatial::get(&snapshot, *id)
                .and_then(|o| Component::of(&o))
                .filter(|c| !is_furniture(&snapshot, c));
            let (Some(device), Some(shape)) = (device, before.shapes.get(old)) else {
                continue;
            };
            let (low, high) = bounds(&footprint(&snapshot, &device));
            let middle = [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0];
            let half = (high[0] - low[0]).max(high[1] - low[1]) / 2.0;
            // The nearest place on a side from `a` to `b`, its distance and the way outward.
            let nearest = |a: P, b: P, margin: f64| -> Option<(f64, P, P)> {
                let (d, long) = (unit(sub(b, a))?, length(sub(b, a)));
                (long >= 2.0 * margin).then(|| {
                    let t = dot(sub(middle, a), d).clamp(margin, long - margin);
                    let p = plus(a, d, t);
                    (length(sub(middle, p)), p, [d[1], -d[0]])
                })
            };
            let by_distance = |x: &(f64, P, P), y: &(f64, P, P)| x.0.total_cmp(&y.0);
            let side = |shape: &[P]| {
                let ends = shape.iter().zip(shape.iter().cycle().skip(1));
                ends.filter_map(|(a, b)| nearest(*a, *b, 0.0))
                    .min_by(by_distance)
            };
            let (Some(was), Some(is)) = (side(shape), side(&region.polygon)) else {
                continue;
            };
            // What hangs on no wall is a light.
            if was.0 > half.max(ON_WALL) {
                continue;
            }
            let hidden = layout.hosted.iter().any(|h| {
                !before.doors.contains(&h.id)
                    && h.kind == "door"
                    && length(sub(h.at, middle)) < h.item.width / 2.0 + half
            });
            if is.0 < was.0 + 0.05 && !hidden {
                continue;
            }
            let margin = half + 0.1;
            let mut free: Vec<(f64, P, P)> = Vec::new();
            for edge in &region.edges {
                let d = edge.direction();
                let mut spans: Vec<(f64, f64)> = vec![(0.0, edge.length())];
                for h in layout.hosted.iter().filter(|h| h.wall == edge.wall) {
                    let at = dot(sub(h.at, edge.a), d);
                    let cut = (at - h.item.width / 2.0, at + h.item.width / 2.0);
                    spans = spans
                        .into_iter()
                        .flat_map(|(a, b)| [(a, b.min(cut.0)), (a.max(cut.1), b)])
                        .filter(|(a, b)| b > a)
                        .collect();
                }
                free.extend(spans.iter().filter_map(|(a, b)| {
                    nearest(plus(edge.a, d, *a), plus(edge.a, d, *b), margin)
                }));
            }
            let to = free
                .into_iter()
                .filter(|(_, p, _)| taken.iter().all(|t| length(sub(*t, *p)) > margin))
                .min_by(by_distance);
            let Some((_, at, out)) = to else { continue };
            taken.push(at);
            let turn = out[1].atan2(out[0]) - was.2[1].atan2(was.2[0]);
            if turn.abs() > 1e-6 {
                self.act(
                    "archbuilder.modify.rotate",
                    json!({ "objects": [id.to_string()], "base": middle, "angle": turn }),
                )?;
            }
            self.shift(&[*id], sub(plus(at, out, -was.0), middle))?;
            moved += 1;
        }
        Ok(if moved > 0 {
            vec![format!("{moved} devices hang on another wall now")]
        } else {
            Vec::new()
        })
    }

    /// Why a piece of furniture among `touched`, new or moved since `before`, cannot stay: it is in
    /// front of a door. With the insertion points that work instead.
    pub(in crate::agent) fn in_front_of_a_door(
        &self,
        before: &Snapshot,
        touched: &[ObjectId],
    ) -> Option<(String, Vec<P>)> {
        let now = self.workspace.snapshot();
        let piece_in = |s: &Snapshot, id: ObjectId| {
            let object = spatial::get(s, id)?;
            Component::of(&object).filter(|c| is_furniture(s, c))
        };
        for &id in touched {
            let Some(piece) = piece_in(&now, id) else {
                continue;
            };
            let shape = footprint(&now, &piece);
            if piece_in(before, id).is_some_and(|old| footprint(before, &old) == shape) {
                continue;
            }
            let Some(storey) = spatial::get(&now, id).and_then(|o| o.header.owner) else {
                continue;
            };
            let layout = self.layout(storey);
            let (low, high) = bounds(&shape);
            let middle = [
                f64::midpoint(low[0], high[0]),
                f64::midpoint(low[1], high[1]),
            ];
            let Some(at) = layout
                .regions
                .iter()
                .position(|r| inside(&r.polygon, middle))
            else {
                continue;
            };
            let door = layout.hosted.iter().find(|h| {
                openings::site(&layout, h).rooms.contains(&at) && blocks(&layout, h, &shape)
            });
            let Some(door) = door else { continue };
            let names = families(&now, self.turkish());
            let why = format!(
                "{} would stand in front of the door {} in {}",
                names.get(&piece.family_type).cloned().unwrap_or_default(),
                door.name,
                layout.regions[at].label()
            );
            let others: Vec<Vec<P>> = spatial::children(&now, types::COMPONENT, storey)
                .iter()
                .filter(|o| o.id != id)
                .filter_map(|o| Component::of(o))
                .filter(|c| is_furniture(&now, c))
                .map(|c| footprint(&now, &c))
                .collect();
            let places = against_walls(&now, &layout, at, (&piece, middle), &others);
            if places.is_empty() {
                return Some((
                    format!("{why}; no wall there has space for it clear of the doors"),
                    Vec::new(),
                ));
            }
            let list: Vec<String> = places
                .iter()
                .map(|(p, turn)| format!("point [{}, {}] with rotation \"{turn} deg\"", p[0], p[1]))
                .collect();
            return Some((
                format!("{why}. What works there: {}", list.join("; ")),
                places.into_iter().map(|p| p.0).collect(),
            ));
        }
        None
    }

    /// Furnishes a room by `use_`, or by its name.
    pub(super) fn furnish_room(
        &mut self,
        storey: ObjectId,
        room: ObjectId,
        use_: Option<Use>,
    ) -> Result<(), String> {
        let layout = self.layout(storey);
        let at = layout.of_room(room)?;
        let label = layout.regions[at].label();
        let named = layout.regions[at]
            .room
            .as_ref()
            .and_then(|r| uses::of_name(&r.name));
        let Some(use_) = use_.or(named) else {
            return Err(format!(
                "the name of {label} does not tell its use; give it one with `change_room`"
            ));
        };
        let before = self.contents(storey);
        match self.furnish(&layout, at, use_, &before)? {
            Some(0) => Err(format!("{label} has no space for furniture of its use")),
            Some(_) => Ok(()),
            None => Err(format!("{label} has walls that are not at right angles")),
        }
    }

    pub(super) fn furnish_rooms(&mut self, input: &Value) -> Answer {
        let ask: FurnishRooms = read(input)?;
        let rooms = self.rooms(&ask.rooms, ask.storey.as_deref())?;
        self.edit(|t| {
            let (mut done, mut left_out) = (0, Vec::new());
            for (room, storey) in rooms {
                if ask.clear {
                    let layout = t.layout(storey);
                    let before = t.contents(storey);
                    let at = layout.of_room(room)?;
                    done += t.empty(&layout.regions[at], &before)?;
                } else {
                    match t.furnish_room(storey, room, None) {
                        Ok(()) => done += 1,
                        Err(reason) => left_out.push(reason),
                    }
                }
            }
            if done == 0 {
                return Err(if left_out.is_empty() {
                    "there is no furniture in these rooms".to_owned()
                } else {
                    left_out.join("; ")
                });
            }
            let mut answer = Map::new();
            if !left_out.is_empty() {
                answer.insert("left_out".into(), json!(left_out));
            }
            Ok(answer)
        })
    }
}
