//! Steady heating and cooling loads of rooms, from their boundary walls, windows and doors,
//! what the materials of the layers conduct, and the data of the space.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot, Value};

use crate::curtain::Class;
use crate::element_type::{Layers, TypeKind, type_of};
use crate::floor::{self, inside, signed_area};
use crate::insert::{Insert, Kind};
use crate::material::Library;
use crate::room::{self, State};
use crate::types::{self, SPACE, STOREY, space as slot};
use crate::wall::Wall;
use crate::{curtain, names, spatial};

/// The resistance of the inside and outside surfaces of a wall, in square meters kelvin per watt.
const SURFACES: f64 = 0.13 + 0.04;
/// The U-value of a wall whose type gives no layers with a known material.
const PLAIN_WALL: f64 = 1.5;
/// What warming or cooling a cubic meter of air per hour takes per kelvin, in watts.
const AIR: f64 = 0.33;
/// The heat a person gives off at rest, sensible and latent together, in watts.
pub const PERSON: f64 = 120.0;
/// The share of the sun on a window that passes it.
const GLASS: f64 = 0.6;
/// The peak summer sun on a window facing north, east, south and west, in watts per square meter.
const SUN: [f64; 4] = [130.0, 500.0, 350.0, 500.0];

/// The peak summer sun on level glass, in watts per square meter.
const SUN_ABOVE: f64 = 750.0;

/// What a person says about the use of a room.
#[derive(Debug, Clone, PartialEq)]
pub struct Space {
    /// The room.
    pub room: Option<ObjectId>,
    /// The thermal zone, by name.
    pub zone: Option<String>,
    /// The people in it; `None` takes one per 10 square meters.
    pub people: Option<i64>,
    /// Lighting in watts per square meter.
    pub lighting: f64,
    /// Equipment in watts per square meter.
    pub equipment: f64,
    /// The winter temperature inside.
    pub heating: f64,
    /// The summer temperature inside.
    pub cooling: f64,
    /// Air changes per hour.
    pub air_changes: f64,
}

impl Default for Space {
    fn default() -> Self {
        Self {
            room: None,
            zone: None,
            people: None,
            lighting: 8.0,
            equipment: 10.0,
            heating: 20.0,
            cooling: 26.0,
            air_changes: 0.5,
        }
    }
}

impl Space {
    /// The data of the record `object`.
    #[must_use]
    pub fn of(object: &Object) -> Self {
        let v = &object.values;
        let default = Self::default();
        let number = |at: usize, or: f64| match v.get(at) {
            Some(Some(Value::F64(n))) => *n,
            _ => or,
        };
        Self {
            room: match v.get(slot::ROOM) {
                Some(Some(Value::Reference(id))) => Some(*id),
                _ => None,
            },
            zone: types::text(v, slot::ZONE)
                .map(str::trim)
                .filter(|z| !z.is_empty())
                .map(str::to_owned),
            people: match v.get(slot::PEOPLE) {
                Some(Some(Value::I64(n))) => Some(*n),
                _ => None,
            },
            lighting: number(slot::LIGHTING, default.lighting),
            equipment: number(slot::EQUIPMENT, default.equipment),
            heating: number(slot::HEATING, default.heating),
            cooling: number(slot::COOLING, default.cooling),
            air_changes: number(slot::AIR_CHANGES, default.air_changes),
        }
    }

    /// The record's values, in field order.
    #[must_use]
    pub fn values(&self) -> Vec<Option<Value>> {
        vec![
            self.room.map(Value::Reference),
            self.zone.clone().map(Value::String),
            self.people.map(Value::I64),
            Some(Value::F64(self.lighting)),
            Some(Value::F64(self.equipment)),
            Some(Value::F64(self.heating)),
            Some(Value::F64(self.cooling)),
            Some(Value::F64(self.air_changes)),
        ]
    }
}

/// The space data of every room that has some.
#[must_use]
pub fn spaces(snapshot: &Snapshot) -> BTreeMap<ObjectId, (ObjectId, Space)> {
    spatial::objects(snapshot, SPACE)
        .iter()
        .filter_map(|o| {
            let space = Space::of(o);
            space.room.map(|room| (room, (o.id, space)))
        })
        .collect()
}

/// The design conditions of the building.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Design {
    /// The winter temperature outside.
    pub winter: f64,
    /// The summer temperature outside.
    pub summer: f64,
    /// U-value of windows.
    pub window: f64,
    /// U-value of doors.
    pub door: f64,
    /// U-value of the roof over the top storey.
    pub roof: f64,
    /// U-value of the floor under the lowest storey.
    pub floor: f64,
}

impl Default for Design {
    fn default() -> Self {
        Self {
            winter: -3.0,
            summer: 33.0,
            window: 1.4,
            door: 1.8,
            roof: 0.3,
            floor: 0.5,
        }
    }
}

/// The load of one room.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Load {
    /// The room.
    pub room: Option<ObjectId>,
    /// Its number and name.
    pub name: String,
    /// Its zone.
    pub zone: Option<String>,
    /// Floor area in square meters.
    pub area: f64,
    /// Outside wall area with its openings, in square meters.
    pub wall_area: f64,
    /// Window area in outside walls.
    pub window_area: f64,
    /// Heat lost through the envelope in winter, in watts.
    pub transmission: f64,
    /// Heat lost with the air in winter.
    pub ventilation: f64,
    /// The heating load.
    pub heating: f64,
    /// The sun through the windows.
    pub solar: f64,
    /// People, lighting and equipment.
    pub internal: f64,
    /// The cooling load.
    pub cooling: f64,
    /// Whether a wall without known materials took the assumed U-value.
    pub assumed: bool,
    /// What the envelope, the roof and the ground let through, in watts per kelvin.
    pub conductance: f64,
    /// What the air takes along, in watts per kelvin.
    pub air: f64,
    /// The people in the room.
    pub people: f64,
    /// The windows and glass panels in its outside walls.
    pub windows: Vec<Opening>,
    /// The length of its outside walls.
    pub edge: f64,
    /// Its outside walls.
    pub facade: Vec<Stretch>,
    /// The air in it, in cubic meters.
    pub volume: f64,
}

/// A stretch of an outside wall along a room.
#[derive(Debug, Clone, PartialEq)]
pub struct Stretch {
    /// Where it begins, on the outside face of the wall.
    pub from: [f64; 2],
    /// Where it ends.
    pub to: [f64; 2],
    /// The direction to the outside.
    pub normal: [f64; 2],
    /// The elevation of its foot.
    pub base: f64,
    /// Its height.
    pub height: f64,
    /// The wall.
    pub wall: ObjectId,
    /// The thickness of the wall.
    pub depth: f64,
}

/// Glass in an outside wall of a room.
#[derive(Debug, Clone, PartialEq)]
pub struct Opening {
    /// The middle of its width, on the outside face of the wall.
    pub middle: [f64; 2],
    /// The direction to the outside.
    pub normal: [f64; 2],
    /// The width.
    pub width: f64,
    /// The height.
    pub height: f64,
    /// The elevation of its lower edge.
    pub sill: f64,
    /// The thickness of the wall it is in.
    pub depth: f64,
    /// The wall it is in.
    pub wall: ObjectId,
}

/// A door, a window or a panel of a curtain wall: the place of its middle along the wall, its
/// width and height, its lower edge over the foot of the wall, and what it is.
struct Hole {
    along: f64,
    width: f64,
    height: f64,
    sill: f64,
    kind: Filling,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filling {
    Glass,
    Door,
    Panel,
}

/// The openings of the wall `id`: its doors and windows, or the panels of a curtain wall.
fn holes(
    snapshot: &Snapshot,
    object: &Object,
    inserts: &[(Option<ObjectId>, Insert)],
) -> Vec<Hole> {
    if let Some(derived) = curtain::Derived::of(snapshot, object) {
        let solid = |kind: &curtain::PanelKind| match kind {
            curtain::PanelKind::Solid => Filling::Panel,
            curtain::PanelKind::Door => Filling::Door,
            _ => Filling::Glass,
        };
        return derived
            .panels
            .iter()
            .filter(|p| p.kind != curtain::PanelKind::Empty)
            .map(|p| Hole {
                along: f64::midpoint(p.u.0, p.u.1),
                width: p.width(),
                height: p.height(),
                sill: p.w.0,
                kind: solid(&p.kind),
            })
            .collect();
    }
    inserts
        .iter()
        .filter(|(host, _)| *host == Some(object.id))
        .map(|(_, i)| Hole {
            along: i.distance,
            width: i.width,
            height: i.height,
            sill: i.sill,
            kind: if i.kind == Kind::Window {
                Filling::Glass
            } else {
                Filling::Door
            },
        })
        .collect()
}

/// The U-value of `layers` in W/(m²K): the surfaces and each layer's thickness over its
/// material's conductivity; `None` when a material is unknown.
#[must_use]
pub fn conductance(library: &Library, layers: &Layers) -> Option<f64> {
    let mut resistance = SURFACES;
    for layer in layers.layers.iter().filter(|l| l.thickness > 0.0) {
        let conductivity = library.get(&layer.material)?.conductivity;
        if conductivity <= 0.0 {
            return None;
        }
        resistance += layer.thickness / conductivity;
    }
    (resistance > SURFACES).then(|| 1.0 / resistance)
}

/// The U-value of the wall record `object`; `None` without layers or when a material is unknown.
fn u_value(snapshot: &Snapshot, library: &Library, object: &Object) -> Option<f64> {
    let layers = type_of(snapshot, TypeKind::Wall, &object.values)
        .and_then(|t| Layers::from_values(&t.values))?;
    conductance(library, &layers)
}

/// The quarter a wall faces: 0 north, 1 east, 2 south, 3 west.
fn facing(normal: [f64; 2]) -> usize {
    if normal[1].abs() >= normal[0].abs() {
        if normal[1] >= 0.0 { 0 } else { 2 }
    } else if normal[0] >= 0.0 {
        1
    } else {
        3
    }
}

/// One stretch of a room's boundary that lies on a wall.
struct Side {
    wall: ObjectId,
    from: [f64; 2],
    to: [f64; 2],
    normal: [f64; 2],
    /// A point just past the wall.
    beyond: [f64; 2],
}

/// The wall of `walls` that the stretch `a` to `b` of a room's boundary lies on.
fn along_wall(a: [f64; 2], b: [f64; 2], walls: &[(ObjectId, Wall)]) -> Option<&(ObjectId, Wall)> {
    let length = (b[0] - a[0]).hypot(b[1] - a[1]);
    if length <= 0.0 {
        return None;
    }
    let along = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
    let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    walls.iter().find(|(_, w)| {
        let d = [w.end[0] - w.start[0], w.end[1] - w.start[1]];
        let n = d[0].hypot(d[1]);
        if n <= 0.0 || (along[0] * d[1] - along[1] * d[0]).abs() / n > 0.02 {
            return false;
        }
        let t = ((mid[0] - w.start[0]) * d[0] + (mid[1] - w.start[1]) * d[1]) / (n * n);
        let gap = ((mid[0] - w.start[0]) * d[1] - (mid[1] - w.start[1]) * d[0]).abs() / n;
        (-0.05..=1.05).contains(&t) && gap <= w.thickness + 0.02
    })
}

/// The identifier of the wall of `walls` that the stretch `a` to `b` of a room's boundary lies on.
#[must_use]
pub fn wall_along(a: [f64; 2], b: [f64; 2], walls: &[(ObjectId, Wall)]) -> Option<ObjectId> {
    along_wall(a, b, walls).map(|(id, _)| *id)
}

/// The boundary of `loops` (outer first) against `walls`.
fn sides(loops: &[&Vec<[f64; 2]>], walls: &[(ObjectId, Wall)]) -> Vec<Side> {
    let within = |p: [f64; 2]| {
        loops.first().is_some_and(|l| inside(l, p)) && !loops.iter().skip(1).any(|l| inside(l, p))
    };
    let mut out = Vec::new();
    for polygon in loops {
        let turn = signed_area(polygon).signum();
        for k in 0..polygon.len() {
            let (Some(&a), Some(&b)) = (polygon.get(k), polygon.get((k + 1) % polygon.len()))
            else {
                continue;
            };
            let length = (b[0] - a[0]).hypot(b[1] - a[1]);
            if length < 0.05 {
                continue;
            }
            let along = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
            let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            let mut normal = [along[1] * turn, -along[0] * turn];
            if within([mid[0] + normal[0] * 0.02, mid[1] + normal[1] * 0.02]) {
                normal = [-normal[0], -normal[1]];
            }
            let wall = along_wall(a, b, walls);
            if let Some((id, w)) = wall {
                let past = w.thickness + 0.1;
                out.push(Side {
                    wall: *id,
                    from: a,
                    to: b,
                    normal,
                    beyond: [mid[0] + normal[0] * past, mid[1] + normal[1] * past],
                });
            }
        }
    }
    out
}

/// The walls along the boundary of the room `print`: each with the length of the stretch and a
/// point just past the wall.
pub(crate) fn beyond(
    print: &room::Footprint,
    walls: &[(ObjectId, Wall)],
) -> Vec<(ObjectId, f64, [f64; 2])> {
    let loops: Vec<&Vec<[f64; 2]>> = std::iter::once(&print.polygon)
        .chain(print.holes.iter())
        .collect();
    sides(&loops, walls)
        .into_iter()
        .map(|s| {
            let length = (s.to[0] - s.from[0]).hypot(s.to[1] - s.from[1]);
            (s.wall, length, s.beyond)
        })
        .collect()
}

/// What the outside walls of one storey are made of.
struct Shell<'a> {
    snapshot: &'a Snapshot,
    library: &'a Library,
    design: &'a Design,
    walls: &'a [(ObjectId, Wall)],
    /// The elevation of the storey.
    level: f64,
    /// Each door and window with the wall that owns it.
    inserts: &'a [(Option<ObjectId>, Insert)],
}

impl Shell<'_> {
    /// The watts per kelvin through the outside walls of `entry`, `height` high; adds their
    /// areas and the sun through their windows to `load`.
    fn walls(&self, entry: &room::Entry, height: f64, load: &mut Load) -> f64 {
        let level = self.level;
        let (snapshot, library, design) = (self.snapshot, self.library, self.design);
        let (walls, inserts) = (self.walls, self.inserts);
        let loops: Vec<&Vec<[f64; 2]>> = std::iter::once(&entry.footprint.polygon)
            .chain(entry.footprint.holes.iter())
            .collect();
        let sides = sides(&loops, walls);
        let beyond: Vec<[f64; 2]> = sides.iter().map(|s| s.beyond).collect();
        let outside = room::footprints(walls, &beyond);
        // Watts per kelvin through the envelope.
        let mut through = 0.0;
        for (side, _) in sides
            .iter()
            .zip(&outside)
            .filter(|(_, print)| print.state == State::Unenclosed)
        {
            let length = (side.to[0] - side.from[0]).hypot(side.to[1] - side.from[1]);
            let gross = length * height;
            let mut openings = 0.0;
            let record = spatial::get(snapshot, side.wall);
            let wall = walls.iter().find(|(id, _)| *id == side.wall);
            let holes = record
                .as_ref()
                .map(|o| holes(snapshot, o, inserts))
                .unwrap_or_default();
            for hole in holes {
                let Some((_, w)) = wall else {
                    continue;
                };
                let d = [w.end[0] - w.start[0], w.end[1] - w.start[1]];
                let n = d[0].hypot(d[1]).max(1.0e-9);
                let at = [
                    w.start[0] + d[0] / n * hole.along,
                    w.start[1] + d[1] / n * hole.along,
                ];
                let t = ((at[0] - side.from[0]) * (side.to[0] - side.from[0])
                    + (at[1] - side.from[1]) * (side.to[1] - side.from[1]))
                    / (length * length);
                if !(0.0..=1.0).contains(&t) {
                    continue;
                }
                let opening = hole.width * hole.height;
                openings += opening;
                match hole.kind {
                    Filling::Glass => {
                        load.window_area += opening;
                        load.solar += opening * GLASS * SUN[facing(side.normal)];
                        through += opening * design.window;
                        load.windows.push(Opening {
                            middle: [0, 1].map(|k| {
                                side.from[k]
                                    + (side.to[k] - side.from[k]) * t
                                    + side.normal[k] * w.thickness
                            }),
                            normal: side.normal,
                            width: hole.width,
                            height: hole.height,
                            sill: level + w.base_offset + hole.sill,
                            depth: w.thickness,
                            wall: side.wall,
                        });
                    }
                    Filling::Door | Filling::Panel => through += opening * design.door,
                }
            }
            let u = record.as_ref().and_then(|o| {
                // What is left of a curtain wall is its frame.
                if curtain::is_curtain(snapshot, o) {
                    Some(design.window)
                } else {
                    u_value(snapshot, library, o)
                }
            });
            load.assumed |= u.is_none();
            through += (gross - openings).max(0.0) * u.unwrap_or(PLAIN_WALL);
            load.wall_area += gross;
            load.edge += length;
            let thickness = wall.map_or(0.0, |(_, w)| w.thickness);
            let face = |p: [f64; 2]| [0, 1].map(|k| p[k] + side.normal[k] * thickness);
            load.facade.push(Stretch {
                from: face(side.from),
                to: face(side.to),
                normal: side.normal,
                base: level,
                height,
                wall: side.wall,
                depth: thickness,
            });
        }
        through
    }
}

/// The glass of the roofs over each room: its area in plan and the watts of sun through it. A pane
/// counts for the highest room under its middle.
fn glass_above(
    snapshot: &Snapshot,
    storeys: &[(f64, ObjectId, Vec<room::Entry>)],
) -> BTreeMap<ObjectId, (f64, f64)> {
    let mut out: BTreeMap<ObjectId, (f64, f64)> = BTreeMap::new();
    for key in [types::ROOF, types::ROOF_EXTRUSION] {
        for object in spatial::objects(snapshot, key) {
            // The skin is only made for a roof that names one.
            let Some(skin) = crate::skin::Skin::of(snapshot, &object) else {
                continue;
            };
            for piece in skin.pieces.iter().filter(|p| p.class == Class::Glass) {
                let solid = &piece.solid;
                let largest = (0..solid.faces().len())
                    .filter_map(|i| Some((solid.face_area(i)?, solid.face_normal(i)?)))
                    .filter(|(_, n)| n.z > 0.0)
                    .max_by(|a, b| a.0.total_cmp(&b.0));
                let Some((area, n)) = largest else { continue };
                let b = solid.bounding_box();
                let [x, y, z] = [0, 1, 2].map(|k| f64::midpoint(b.min()[k], b.max()[k]));
                let under = storeys
                    .iter()
                    .flat_map(|(.., rooms)| rooms)
                    .filter(|r| r.state() == State::Enclosed && r.base < z)
                    .filter(|r| {
                        inside(&r.footprint.polygon, [x, y])
                            && !r.footprint.holes.iter().any(|h| inside(h, [x, y]))
                    })
                    .max_by(|a, b| a.base.total_cmp(&b.base));
                if let Some(room) = under {
                    let sun = SUN_ABOVE * n.z
                        + SUN.get(facing([n.x, n.y])).copied().unwrap_or(0.0) * n.x.hypot(n.y);
                    let sum = out.entry(room.id).or_default();
                    sum.0 += area * n.z;
                    sum.1 += area * GLASS * sun;
                }
            }
        }
    }
    out
}

/// The loads of every enclosed room under `design`, by storey and number.
#[must_use]
pub fn of(snapshot: &Snapshot, design: &Design) -> Vec<Load> {
    let library = Library::of(snapshot);
    let data = spaces(snapshot);
    let mut storeys: Vec<(f64, ObjectId, Vec<room::Entry>)> = spatial::objects(snapshot, STOREY)
        .iter()
        .map(|s| {
            let level = spatial::storey_elevation(snapshot, s);
            (level, s.id, room::of_storey(snapshot, s.id))
        })
        .filter(|(.., rooms)| !rooms.is_empty())
        .collect();
    storeys.sort_by(|a, b| a.0.total_cmp(&b.0));
    let top = storeys.len().saturating_sub(1);
    let above = glass_above(snapshot, &storeys);
    let mut out = Vec::new();
    for (order, (level, storey, entries)) in storeys.iter().enumerate() {
        let walls = floor::room_walls(snapshot, *storey);
        // Each door and window with the wall that owns it.
        let inserts: Vec<(Option<ObjectId>, Insert)> = [types::DOOR, types::WINDOW]
            .iter()
            .flat_map(|key| spatial::objects(snapshot, key))
            .filter_map(|o| Insert::of(snapshot, &o).map(|i| (o.header.owner, i)))
            .collect();
        let shell = Shell {
            snapshot,
            library: &library,
            design,
            walls: &walls,
            level: *level,
            inserts: &inserts,
        };
        for entry in entries.iter().filter(|e| e.state() == State::Enclosed) {
            let space = data
                .get(&entry.id)
                .map_or_else(Space::default, |(_, s)| s.clone());
            let area = room::net_area(snapshot, entry).unwrap_or(0.0);
            let height = (entry.top - entry.base).max(0.0);
            let mut load = Load {
                room: Some(entry.id),
                name: entry.room.number.as_ref().map_or_else(
                    || entry.room.name.clone(),
                    |n| format!("{n} {}", entry.room.name),
                ),
                zone: space.zone.clone(),
                area,
                ..Load::default()
            };
            let mut through = shell.walls(entry, height, &mut load);
            let cold = space.heating - design.winter;
            let warm = (design.summer - space.cooling).max(0.0);
            let (glass, sun) = above.get(&entry.id).copied().unwrap_or_default();
            load.window_area += glass;
            load.solar += sun;
            through += glass * design.window;
            if order == top {
                through += (area - glass).max(0.0) * design.roof;
            }
            let ground = if order == 0 { area * design.floor } else { 0.0 };
            let air = AIR * space.air_changes * area * height;
            #[allow(
                clippy::cast_precision_loss,
                reason = "a number of people is far below the limit of the type"
            )]
            let people = space
                .people
                .map_or((area / 10.0).ceil(), |p| p.max(0) as f64);
            load.conductance = through + ground;
            load.air = air;
            load.people = people;
            load.volume = area * height;
            load.transmission = (through + ground) * cold;
            load.ventilation = air * cold;
            load.heating = (load.transmission + load.ventilation).max(0.0);
            load.internal = people * PERSON + area * (space.lighting + space.equipment);
            // shortcut: peak values added without storage or time of day; an hourly method when
            // loads drive equipment selection.
            load.cooling = through * warm + load.solar + load.internal + air * warm;
            out.push(load);
        }
    }
    out
}

/// Whether two zone names are the same zone.
#[must_use]
pub fn same_zone(a: &str, b: &str) -> bool {
    names::same(a, b)
}
