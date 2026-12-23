//! Sockets, switches, boards, lights and radiators follow the walls and the rooms of an edit: what
//! hung on a wall that is gone goes to the nearest one of its room, and every room keeps a light
//! with a switch.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_doc::Snapshot;
use archbuilder_model::family::library;
use archbuilder_model::family::loaded::{self, Component};
use archbuilder_model::{circuit, room, run, spatial, types};
use serde_json::json;

use super::furnish::{Contents, footprint, is_furniture};
use super::layout::{
    Layout, P, Region, axis, bounds, dot, inside, length, local, plus, sub, unit, world,
};
use super::{id_of, uses};
use crate::agent::tools::Toolbox;
use crate::complete::services::ceiling;
use crate::plan::Use;

/// A device with its middle this near to a wall hangs on it.
const ON_WALL: f64 = 0.3;
/// What is free beside a device, and between it and a door.
const BESIDE: f64 = 0.1;
/// A pipe that ends in the outline of a device, or this near to it, is joined to it.
const JOINED: f64 = 0.005;
/// A pipe leaves its device in a bend this near to its end.
const LEAD: f64 = 0.165;

/// A device: its middle and half of what it covers along a wall.
struct Device {
    id: ObjectId,
    component: Component,
    shape: Vec<P>,
    middle: P,
    half: f64,
}

impl Device {
    fn read(snapshot: &Snapshot, id: ObjectId) -> Option<Self> {
        let component = Component::of(&*spatial::get(snapshot, id)?)?;
        if is_furniture(snapshot, &component) {
            return None;
        }
        let shape = footprint(snapshot, &component);
        let (low, high) = bounds(&shape);
        Some(Self {
            id,
            component,
            shape,
            middle: [
                f64::midpoint(low[0], high[0]),
                f64::midpoint(low[1], high[1]),
            ],
            half: (high[0] - low[0]).max(high[1] - low[1]) / 2.0,
        })
    }

    /// How far the sides of a room are, when it hangs on one of them; and which way that looks.
    fn on_wall(&self, shape: &[P]) -> Option<(f64, P)> {
        nearest_side(shape, self.middle)
            .filter(|(far, ..)| *far <= self.half.max(ON_WALL))
            .map(|(far, _, out)| (far, out))
    }

    /// Whether the end of a pipe is joined to it.
    fn holds(&self, p: Option<&[f64; 3]>) -> bool {
        p.map(|p| [p[0], p[1]]).is_some_and(|p| {
            inside(&self.shape, p)
                || nearest_side(&self.shape, p).is_some_and(|(far, ..)| far <= JOINED)
        })
    }

    /// The pipes and ducts that end at it.
    fn pipes(&self, snapshot: &Snapshot) -> Vec<(ObjectId, Vec<[f64; 3]>)> {
        let Some(storey) = self.component.storey else {
            return Vec::new();
        };
        spatial::children(snapshot, types::RUN, storey)
            .iter()
            .filter_map(|o| Some((o.id, run::Run::from_values(&o.values)?.path)))
            .filter(|(_, path)| self.holds(path.first()) || self.holds(path.last()))
            .collect()
    }
}

/// Whether the edit takes the device along by itself: it hung on a wall of the room or is a light.
pub(super) fn follows(snapshot: &Snapshot, id: ObjectId, shape: &[P]) -> bool {
    Device::read(snapshot, id)
        .is_some_and(|d| d.on_wall(shape).is_some() || is(snapshot, &d.component, "luminaire"))
}

/// The nearest place on the line from `a` to `b`, `margin` from its ends: its distance, the place
/// and the way outward.
fn nearest(a: P, b: P, margin: f64, to: P) -> Option<(f64, P, P)> {
    let (d, long) = (unit(sub(b, a))?, length(sub(b, a)));
    (long >= 2.0 * margin).then(|| {
        let p = plus(a, d, dot(sub(to, a), d).clamp(margin, long - margin));
        (length(sub(to, p)), p, [d[1], -d[0]])
    })
}

fn nearest_side(shape: &[P], to: P) -> Option<(f64, P, P)> {
    let ends = shape.iter().zip(shape.iter().cycle().skip(1));
    ends.filter_map(|(a, b)| nearest(*a, *b, 0.0, to))
        .min_by(|x, y| x.0.total_cmp(&y.0))
}

/// Whether the component is of the library family `key`.
fn is(snapshot: &Snapshot, component: &Component, key: &str) -> bool {
    loaded::family_types(snapshot)
        .into_iter()
        .find(|t| t.id == component.family_type)
        .and_then(|t| loaded::Loaded::of(&*spatial::get(snapshot, t.family)?))
        .is_some_and(|f| f.family == library::family_id(key))
}

/// The nearest place to `to` on a wall of the region for something `half` wide to both sides,
/// clear of doors, windows and what is `taken`; and the way outward.
fn free_place(
    layout: &Layout,
    region: &Region,
    (to, half): (P, f64),
    taken: &[(P, f64)],
) -> Option<(P, P)> {
    let margin = half + BESIDE;
    let mut free: Vec<(f64, P, P)> = Vec::new();
    for edge in &region.edges {
        if layout.wall(edge.wall).is_none() {
            continue;
        }
        let d = edge.direction();
        let mut spans: Vec<(f64, f64)> = vec![(0.0, edge.length())];
        let inserts = layout.hosted.iter().filter(|h| h.wall == edge.wall);
        let others = taken
            .iter()
            .filter(|(p, _)| dot(sub(*p, edge.a), edge.outward()).abs() < ON_WALL);
        let cuts = inserts
            .map(|h| (h.at, h.item.width / 2.0))
            .chain(others.copied());
        for (at, w) in cuts {
            let at = dot(sub(at, edge.a), d);
            spans = spans
                .into_iter()
                .flat_map(|(a, b)| [(a, b.min(at - w)), (a.max(at + w), b)])
                .filter(|(a, b)| b > a)
                .collect();
        }
        free.extend(
            spans
                .iter()
                .filter_map(|(a, b)| nearest(plus(edge.a, d, *a), plus(edge.a, d, *b), margin, to)),
        );
    }
    free.into_iter()
        .min_by(|x, y| x.0.total_cmp(&y.0))
        .map(|(_, p, out)| (p, out))
}

impl Toolbox<'_> {
    /// Takes the devices of every storey that was in `base` along with the walls and rooms that
    /// changed since. Tells what could not follow.
    pub(super) fn devices_follow(&mut self, base: &Snapshot) -> Result<Vec<String>, String> {
        let mut notes = Vec::new();
        for storey in spatial::objects(base, types::STOREY) {
            let id = storey.id;
            let now = self.workspace.snapshot();
            if spatial::get(&now, id).is_none()
                || spatial::children(base, types::COMPONENT, id).is_empty()
            {
                continue;
            }
            let before = Contents::read(base, &Layout::read(base, id));
            let after = Contents::read(&now, &self.layout(id));
            if before.shapes == after.shapes && before.doors == after.doors {
                continue;
            }
            notes.extend(self.rehang_devices(id, &before)?);
            self.light_rooms(id, &before)?;
        }
        Ok(notes)
    }

    /// Hangs the devices whose wall is gone, or has a door there now, on the nearest free wall of
    /// their room, with their circuits; takes away what has no wall there. A light goes to the
    /// middle of a room that has no other.
    fn rehang_devices(
        &mut self,
        storey: ObjectId,
        before: &Contents,
    ) -> Result<Vec<String>, String> {
        let snapshot = self.workspace.snapshot();
        let layout = self.layout(storey);
        let mut taken: Vec<(P, f64)> = Vec::new();
        let mut lights: BTreeMap<usize, usize> = BTreeMap::new();
        let mut loose = Vec::new();
        for (id, old) in &before.pieces {
            let (Some(device), Some(shape)) =
                (Device::read(&snapshot, *id), before.shapes.get(old))
            else {
                continue;
            };
            let Some(at) = home_of(&layout, before, *old, device.middle) else {
                continue;
            };
            let region = &layout.regions[at];
            let within = inside(&region.polygon, device.middle);
            if is(&snapshot, &device.component, "luminaire") {
                let clear = nearest_side(&region.polygon, device.middle)
                    .is_some_and(|(far, ..)| far > device.half);
                let was =
                    nearest_side(shape, device.middle).is_some_and(|(far, ..)| far > device.half);
                if within && (clear || !was) {
                    *lights.entry(at).or_default() += 1;
                } else {
                    loose.push((device, at, None));
                }
                continue;
            }
            // What hangs on no wall stays: a drain, a pump.
            let Some(was) = device.on_wall(shape) else {
                continue;
            };
            let near = nearest_side(&region.polygon, device.middle)
                .is_some_and(|(far, ..)| far < was.0 + 0.05);
            let in_door = layout.hosted.iter().any(|h| {
                h.kind != "window"
                    && before
                        .doors
                        .get(&h.id)
                        .is_none_or(|p| length(sub(*p, h.at)) > 0.01)
                    && length(sub(h.at, device.middle)) < h.item.width / 2.0 + device.half
            });
            if (within || !inside(shape, device.middle)) && near && !in_door {
                taken.push((device.middle, device.half));
            } else {
                loose.push((device, at, Some(was)));
            }
        }
        let (mut moved, mut gone) = (0, Vec::new());
        for (device, at, was) in loose {
            let region = &layout.regions[at];
            let id = device.id;
            let Some((gap, looked)) = was else {
                // One light is enough, where the room has another.
                let hung = lights.entry(at).or_default();
                match room::pole_of(std::slice::from_ref(&region.polygon)) {
                    Some(to) if *hung == 0 => {
                        *hung += 1;
                        self.shift(&[id], sub(to, device.middle))?;
                    }
                    _ => gone.push(id),
                }
                continue;
            };
            let Some((to, out)) = free_place(&layout, region, (device.middle, device.half), &taken)
            else {
                gone.push(id);
                continue;
            };
            let to = plus(to, out, -gap);
            let turn = out[1].atan2(out[0]) - looked[1].atan2(looked[0]);
            if self
                .attempt(|t| t.hang_at(&device, (to, turn), region))
                .is_err()
            {
                gone.push(id);
                continue;
            }
            taken.push((to, device.half));
            moved += 1;
        }
        self.erase(gone)?;
        Ok((moved > 0)
            .then(|| format!("{moved} devices hang on another wall now"))
            .into_iter()
            .collect())
    }

    /// Moves a device with its middle to `to`, turned by `turn`. The pipes that end at it get a way
    /// from where it was, along the walls of the room.
    fn hang_at(
        &mut self,
        device: &Device,
        (to, turn): (P, f64),
        region: &Region,
    ) -> Result<(), String> {
        let u = axis(&region.polygon);
        let (sin, cos) = turn.sin_cos();
        let pipes = device.pipes(&self.workspace.snapshot());
        // The ends of a new pipe go to what stands there already.
        if turn.abs() > 1e-6 {
            self.act(
                "archbuilder.modify.rotate",
                json!({ "objects": [device.id.to_string()], "base": device.middle, "angle": turn }),
            )?;
        }
        self.shift(&[device.id], sub(to, device.middle))?;
        for (id, mut path) in pipes {
            let ends = [device.holds(path.first()), device.holds(path.last())];
            if !ends[0] {
                path.reverse();
            }
            let first = path[0];
            let lead = path
                .iter()
                .take_while(|p| {
                    ends == [true; 2] || length(sub([p[0], p[1]], [first[0], first[1]])) < LEAD
                })
                .count();
            let rest = path.split_off(lead);
            let old = path.last().copied();
            for p in &mut path {
                let own = sub([p[0], p[1]], device.middle);
                [p[0], p[1]] = plus(to, world(own, [cos, sin]), 1.0);
            }
            if let (Some([x, y, z]), Some(&[a, b, _]), false) = (old, path.last(), rest.is_empty())
            {
                let (now, was) = (local([a, b], u), local([x, y], u));
                let corners = [[now[0], was[1]], [was[0], now[1]]].map(|p| world(p, u));
                let [a, b] = corners
                    .into_iter()
                    .find(|p| inside(&region.polygon, *p))
                    .unwrap_or(corners[0]);
                path.extend([[a, b, z], [x, y, z]]);
            }
            path.extend(rest);
            if !ends[0] {
                path.reverse();
            }
            // It does not turn back on itself.
            while let Some(at) = path
                .windows(3)
                .position(|w| w[0] == w[1] || run::turn(w[0], w[1], w[2]) > 3.1)
            {
                path.remove(at + 1);
            }
            self.lay_run(id, &path)?;
        }
        Ok(())
    }

    /// Gives a light and a switch by the door to the rooms of a storey that are new or lost
    /// theirs, on the circuit of the lights beside, where the other rooms have some.
    fn light_rooms(&mut self, storey: ObjectId, before: &Contents) -> Result<(), String> {
        let snapshot = self.workspace.snapshot();
        let layout = self.layout(storey);
        let now = Contents::read(&snapshot, &layout);
        for key in ["luminaire", "light_switch"] {
            let known: Vec<Component> = spatial::children(&snapshot, types::COMPONENT, storey)
                .iter()
                .filter_map(|o| Component::of(o))
                .filter(|c| is(&snapshot, c, key))
                .collect();
            let Some(pattern) = known.first() else {
                return Ok(());
            };
            let has = |contents: &Contents, room: ObjectId| {
                known
                    .iter()
                    .any(|c| contents.pieces.get(&c.id) == Some(&room))
            };
            for region in &layout.regions {
                let Some(room) = &region.room else { continue };
                let new = !before.shapes.contains_key(&room.id);
                let bare = matches!(
                    uses::of_name(&room.name),
                    Some(Use::Elevator | Use::Services)
                );
                if bare || has(&now, room.id) || !(new || has(before, room.id)) {
                    continue;
                }
                let places: Vec<(P, f64)> = if key == "luminaire" {
                    let u = axis(&region.polygon);
                    let own = region.polygon.iter().map(|p| local(*p, u)).collect();
                    let turn = u[1].atan2(u[0]);
                    ceiling(own)
                        .into_iter()
                        .map(|p| (world(p, u), turn))
                        .collect()
                } else {
                    self.by_door(&snapshot, &layout, region, (pattern, &now))
                        .into_iter()
                        .collect()
                };
                for (at, turn) in places {
                    let straight = Component {
                        origin: [0.0; 2],
                        rotation: 0.0,
                        ..pattern.clone()
                    };
                    let (low, high) = bounds(&footprint(&snapshot, &straight));
                    let own = [
                        f64::midpoint(low[0], high[0]),
                        f64::midpoint(low[1], high[1]),
                    ];
                    let (sin, cos) = turn.sin_cos();
                    let made = self.act(
                        "archbuilder.component.place",
                        json!({
                            "storey": storey.to_string(),
                            "type": pattern.family_type.to_string(),
                            "point": sub(at, world(own, [cos, sin])),
                            "rotation": turn,
                            "offset": pattern.offset,
                        }),
                    )?;
                    self.onto_circuit(id_of(&made, "component")?, at, &known)?;
                }
            }
        }
        Ok(())
    }

    /// The place for a switch, like `pattern`, beside a door of the region: its middle and turn.
    fn by_door(
        &self,
        snapshot: &Snapshot,
        layout: &Layout,
        region: &Region,
        (pattern, now): (&Component, &Contents),
    ) -> Option<(P, f64)> {
        let (low, high) = bounds(&footprint(
            snapshot,
            &Component {
                origin: [0.0; 2],
                rotation: 0.0,
                ..pattern.clone()
            },
        ));
        let size = sub(high, low);
        let taken: Vec<(P, f64)> = now
            .pieces
            .keys()
            .filter_map(|id| Device::read(snapshot, *id))
            .map(|d| (d.middle, d.half))
            .collect();
        let door = layout
            .hosted
            .iter()
            .filter(|h| h.kind != "window")
            .find(|h| {
                region.edges.iter().any(|e| {
                    let t = dot(sub(h.at, e.a), e.direction());
                    e.wall == h.wall && t > 0.0 && t < e.length()
                })
            })?;
        let (at, out) = free_place(layout, region, (door.at, size[0] / 2.0), &taken)?;
        // The back of a device looks to the right of its length along the room.
        Some((plus(at, out, -size[1] / 2.0), out[0].atan2(-out[1])))
    }

    /// Puts a device on the circuit that feeds the nearest of `known`.
    fn onto_circuit(&mut self, id: ObjectId, at: P, known: &[Component]) -> Result<(), String> {
        let snapshot = self.workspace.snapshot();
        let all = circuit::all(&snapshot);
        let nearest = known
            .iter()
            .filter_map(|c| Some((c, all.iter().find(|a| a.loads.contains(&c.id))?)))
            .min_by(|(a, _), (b, _)| {
                length(sub(a.origin, at)).total_cmp(&length(sub(b.origin, at)))
            });
        let Some((_, circuit)) = nearest else {
            return Ok(());
        };
        let loads: Vec<String> = circuit
            .loads
            .iter()
            .chain([&id])
            .map(ToString::to_string)
            .collect();
        self.act(
            "archbuilder.circuit.set",
            json!({ "circuit": circuit.id.to_string(), "objects": loads }),
        )
        .map(|_| ())
    }
}

/// The region a device of the room `old` belongs to: a new room around it, else its own; when that
/// is gone, the one around it or the nearest.
fn home_of(layout: &Layout, before: &Contents, old: ObjectId, middle: P) -> Option<usize> {
    let around = layout
        .regions
        .iter()
        .position(|r| r.room.is_some() && inside(&r.polygon, middle));
    let new = around.filter(|at| {
        let room = layout.regions[*at].room.as_ref();
        room.is_some_and(|r| !before.shapes.contains_key(&r.id))
    });
    new.or_else(|| layout.of_room(old).ok())
        .or(around)
        .or_else(|| {
            let far = |r: &Region| nearest_side(&r.polygon, middle).map_or(f64::MAX, |s| s.0);
            (0..layout.regions.len())
                .filter(|k| layout.regions[*k].room.is_some())
                .min_by(|a, b| far(&layout.regions[*a]).total_cmp(&far(&layout.regions[*b])))
        })
}
