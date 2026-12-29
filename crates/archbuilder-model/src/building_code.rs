//! The sizes a building code asks for: rooms of a dwelling, clear heights, halls and corridors,
//! stairs, doors, railings, daylight and the elevator, held against the model.
//!
//! The built-in values are those of the zoning regulation for planned areas of Türkiye
//! (Planlı Alanlar İmar Yönetmeliği), read in its text of 1 July 2026; each finding names its
//! article. A town may ask for more. The result is a help for the designer and never a statement
//! of compliance.
//!
//! shortcut: the use of a room follows from its name and a dwelling is the rooms of one
//! department; a building whose rooms have no department is one dwelling.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};

use crate::insert::{self, Kind};
use crate::names::fold;
use crate::room::{self, Entry, State};
use crate::types::{ELEVATOR, RAILING, STAIR};
use crate::wall::Wall;
use crate::{elevator, headroom, loads, railing, spatial, stair, types};

/// Half a millimeter is no breach.
const NEAR: f64 = 5.0e-4;
/// Walls that face each other for at least this length make a hall narrow; a niche does not.
const FACING: f64 = 1.0;

/// What the project adds to the regulation.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rules {
    /// Whether the buildings are public or commercial and not homes; without it a building with
    /// no bedroom is.
    pub public: Option<bool>,
    /// The least window area as a part of the floor of a living room or bedroom; the regulation
    /// asks for none, so zero leaves it out.
    pub window: f64,
    /// The least headroom over a stair; the regulation gives none, so zero leaves it out.
    pub headroom: f64,
}

/// What is not as it is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Topic {
    /// The dwelling has no room of a kind it needs.
    Missing,
    /// No room of its kind in the dwelling is large enough.
    Area,
    /// No room of its kind in the dwelling is wide enough.
    Side,
    /// A room is too low.
    Height,
    /// A hall or corridor is too narrow.
    Hall,
    /// A living room or bedroom has no window to the outside.
    Light,
    /// The windows of a room are too small.
    Window,
    /// A stair is too narrow.
    StairWidth,
    /// The steps of a stair are too high.
    Riser,
    /// The steps of a stair are too short.
    Tread,
    /// Two risers and a tread are not a comfortable stride.
    Stride,
    /// There is too little room over a stair.
    Headroom,
    /// A door is too narrow.
    Door,
    /// A door is too low.
    DoorHeight,
    /// No way into the building is wide enough.
    Entrance,
    /// A railing is too low.
    Railing,
    /// The openings of a railing are too wide.
    Gap,
    /// The building needs an elevator.
    Elevator,
}

impl Topic {
    /// The article of the regulation; empty for what the project asks itself.
    #[must_use]
    pub fn article(self) -> &'static str {
        match self {
            Self::Missing | Self::Area | Self::Side | Self::Hall => "29",
            Self::Height => "28",
            Self::Light => "32",
            Self::StairWidth | Self::Riser | Self::Tread | Self::Stride => "31",
            Self::Door | Self::DoorHeight | Self::Entrance => "39",
            Self::Railing | Self::Gap => "38",
            Self::Elevator => "34",
            Self::Window | Self::Headroom => "",
        }
    }

    /// Whether the value may not be larger than what is asked; else not smaller.
    #[must_use]
    pub fn at_most(self) -> bool {
        matches!(self, Self::Riser | Self::Gap)
    }
}

/// One finding.
#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    /// What is wrong.
    pub topic: Topic,
    /// The element it is about.
    pub object: ObjectId,
    /// Its name; for a missing room the kind of room, one of `living`, `bedroom`, `kitchen`,
    /// `bath` and `wc`.
    pub name: String,
    /// The value found, where there is one.
    pub value: Option<f64>,
    /// The value asked for.
    pub asked: f64,
    /// Where it is, in meters.
    pub at: [f64; 3],
}

/// The use of a room as far as the regulation tells rooms apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Use {
    Living,
    Bedroom,
    Kitchen,
    Bath,
    Wc,
    Hall,
    /// Rooms nobody stays in: 2.20 m high is enough.
    Low,
    Other,
}

/// The rooms every dwelling has, with the least narrow side and area.
const DWELLING: [(Use, &str, f64, f64); 5] = [
    (Use::Living, "living", 3.0, 12.0),
    (Use::Bedroom, "bedroom", 2.5, 9.0),
    (Use::Kitchen, "kitchen", 1.5, 3.3),
    (Use::Bath, "bath", 1.5, 3.0),
    (Use::Wc, "wc", 1.0, 1.2),
];

pub(crate) fn use_of(name: &str) -> Use {
    let name = fold(name);
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    let word = |words: &[&str]| {
        name.split(|c: char| !c.is_alphanumeric())
            .any(|p| words.contains(&p))
    };
    if word(&["wc"]) || has(&["toilet", "tuvalet", "lavabo"]) {
        Use::Wc
    } else if has(&["bath", "banyo", "shower", "duş"]) {
        Use::Bath
    } else if has(&["corridor", "koridor", "antre", "entrance", "giriş"])
        || word(&["hol", "hall", "holü"])
    {
        Use::Hall
    } else if has(&["kitchen", "mutfak"]) && !has(&["living", "salon", "oturma"]) {
        Use::Kitchen
    } else if has(&["bedroom", "yatak"]) {
        Use::Bedroom
    } else if has(&["living", "salon", "oturma", "yaşam"]) {
        Use::Living
    } else if has(&[
        "garage",
        "garaj",
        "storage",
        "store",
        "depo",
        "kiler",
        "pantry",
        "kömürlük",
        "otopark",
        "parking",
        "boiler",
        "kazan",
        "teknik",
        "technical",
        "shaft",
        "şaft",
        "tesisat",
    ]) {
        Use::Low
    } else {
        Use::Other
    }
}

/// The narrow side of a room: twice the distance of its deepest point from the walls.
fn narrow_side(entry: &Entry) -> Option<f64> {
    let loops = entry.footprint.loops();
    let p = room::pole_of(&loops)?;
    edges(&loops)
        .map(|[a, b]| {
            let d = [b[0] - a[0], b[1] - a[1]];
            let long = d[0] * d[0] + d[1] * d[1];
            let t = if long > 0.0 {
                (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / long).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (a[0] + d[0] * t - p[0]).hypot(a[1] + d[1] * t - p[1])
        })
        .min_by(f64::total_cmp)
        .map(|d| 2.0 * d)
}

fn edges(loops: &[Vec<[f64; 2]>]) -> impl Iterator<Item = [[f64; 2]; 2]> + '_ {
    loops.iter().flat_map(|l| {
        l.iter()
            .zip(l.iter().cycle().skip(1))
            .map(|(a, b)| [*a, *b])
    })
}

/// The least distance between two parallel walls of a room that face each other for a while.
fn hall_width(entry: &Entry) -> Option<f64> {
    let boundary = entry.footprint.boundary();
    let edges: Vec<_> = edges(&boundary.loops).collect();
    let mut least: Option<f64> = None;
    for (i, [a, b]) in edges.iter().enumerate() {
        let d = [b[0] - a[0], b[1] - a[1]];
        let long = d[0].hypot(d[1]);
        if long < FACING {
            continue;
        }
        let u = [d[0] / long, d[1] / long];
        for [p, q] in edges.iter().skip(i + 1) {
            let along = |c: &[f64; 2]| (c[0] - a[0]) * u[0] + (c[1] - a[1]) * u[1];
            let away = |c: &[f64; 2]| (c[1] - a[1]) * u[0] - (c[0] - a[0]) * u[1];
            let (from, to) = (
                along(p).min(along(q)).max(0.0),
                along(p).max(along(q)).min(long),
            );
            let (near, far) = (away(p), away(q));
            if to - from < FACING || (near - far).abs() > 0.01 || near.abs() < 0.01 {
                continue;
            }
            // What lies between them is the room, not a wall.
            let (t, h) = (f64::midpoint(from, to), near / 2.0);
            let middle = [a[0] + u[0] * t - u[1] * h, a[1] + u[1] * t + u[0] * h];
            if boundary.contains(middle) {
                least = Some(least.map_or(near.abs(), |l| l.min(near.abs())));
            }
        }
    }
    least
}

/// A building with what the rules ask of it.
struct Building<'a> {
    snapshot: &'a Snapshot,
    rules: &'a Rules,
    rooms: Vec<Entry>,
    /// The levels, from the lowest.
    storeys: Vec<(ObjectId, f64)>,
    /// Whether it is public or commercial.
    public: bool,
    /// Whether all its rooms are one dwelling.
    single: bool,
    elevator: bool,
}

impl Building<'_> {
    fn on(&self, topic: Topic, entry: &Entry, value: Option<f64>, asked: f64) -> Finding {
        Finding {
            topic,
            object: entry.id,
            name: entry.room.name.clone(),
            value,
            asked,
            at: [entry.room.point[0], entry.room.point[1], entry.base],
        }
    }

    /// The rooms each dwelling needs. The regulation asks for one room of each kind of the size
    /// it gives, so a second, smaller bedroom is no breach.
    fn dwellings(&self, out: &mut Vec<Finding>) {
        let mut units: BTreeMap<String, Vec<(Use, &Entry)>> = BTreeMap::new();
        for entry in &self.rooms {
            let unit = fold(entry.room.department.as_deref().unwrap_or_default());
            // Beside named dwellings, rooms without one are common.
            if self.single || !unit.is_empty() {
                let used = use_of(&entry.room.name);
                units.entry(unit).or_default().push((used, entry));
            }
        }
        for rooms in units.values() {
            let of = |used: Use| rooms.iter().filter(move |r| r.0 == used).map(|r| r.1);
            // A shop or an office is no dwelling.
            let Some(first) = of(Use::Bedroom).next() else {
                continue;
            };
            let small = of(Use::Bedroom).count() + of(Use::Living).count() <= 3;
            for (used, name, side, area) in DWELLING {
                let found: Vec<&Entry> = of(used).collect();
                if found.is_empty() {
                    // The toilet of a small dwelling may be in its bath, and a kitchen in the
                    // living room is told by its name.
                    let kitchen = |e: &&Entry| {
                        let name = fold(&e.room.name);
                        name.contains("kitchen") || name.contains("mutfak")
                    };
                    let inside = (used == Use::Wc && small && of(Use::Bath).next().is_some())
                        || (used == Use::Kitchen && of(Use::Living).any(|e| kitchen(&e)));
                    if !inside {
                        let mut missing = self.on(Topic::Missing, first, None, area);
                        name.clone_into(&mut missing.name);
                        out.push(missing);
                    }
                    continue;
                }
                let fits = |value: Option<f64>, least: f64| value.is_none_or(|v| v >= least - NEAR);
                if found
                    .iter()
                    .any(|e| fits(e.area(), area) && fits(narrow_side(e), side))
                {
                    continue;
                }
                let largest = found
                    .iter()
                    .max_by(|a, b| a.area().unwrap_or(0.0).total_cmp(&b.area().unwrap_or(0.0)));
                if let Some(e) = largest {
                    if !fits(e.area(), area) {
                        out.push(self.on(Topic::Area, e, e.area(), area));
                    }
                    if !fits(narrow_side(e), side) {
                        out.push(self.on(Topic::Side, e, narrow_side(e), side));
                    }
                }
            }
        }
    }

    fn each_room(&self, windows: &BTreeMap<ObjectId, f64>, out: &mut Vec<Finding>) {
        for entry in &self.rooms {
            let used = use_of(&entry.room.name);
            let low = matches!(used, Use::Bath | Use::Wc | Use::Hall | Use::Low);
            let asked = if low { 2.2 } else { 2.6 };
            // Under a slope the height is left to the designer.
            let clear = room::shape(self.snapshot, entry)
                .and_then(|s| Some(s.flat_top()? - s.base))
                .filter(|h| *h < asked - NEAR);
            if clear.is_some() {
                out.push(self.on(Topic::Height, entry, clear, asked));
            }
            if used == Use::Hall {
                let narrow = hall_width(entry).filter(|w| *w < 1.2 - NEAR);
                if narrow.is_some() {
                    out.push(self.on(Topic::Hall, entry, narrow, 1.2));
                }
            }
            if matches!(used, Use::Living | Use::Bedroom) {
                let glass = windows.get(&entry.id).copied().unwrap_or(0.0);
                if glass <= 0.0 {
                    out.push(self.on(Topic::Light, entry, None, 0.0));
                } else if let Some(area) = entry.area().filter(|a| *a > 0.0)
                    && glass / area < self.rules.window - NEAR
                {
                    let part = Some(glass / area);
                    out.push(self.on(Topic::Window, entry, part, self.rules.window));
                }
            }
        }
    }

    fn doors(&self, out: &mut Vec<Finding>) {
        let unit = |id: ObjectId| {
            let entry = self.rooms.iter().find(|e| e.id == id)?;
            Some(fold(entry.room.department.as_deref().unwrap_or_default()))
        };
        let mut entrances: Vec<Finding> = Vec::new();
        for (index, (storey, level)) in self.storeys.iter().enumerate() {
            for object in spatial::walls(self.snapshot, *storey) {
                let Some(wall) = Wall::of(self.snapshot, &object) else {
                    continue;
                };
                for (hosted, item) in insert::hosted(self.snapshot, object.id) {
                    if item.kind != Kind::Door {
                        continue;
                    }
                    let [x, y] = wall.point_at(item.distance);
                    let found = |topic, value, asked| Finding {
                        topic,
                        object: hosted.id,
                        name: name_of(&hosted),
                        value: Some(value),
                        asked,
                        at: [x, y, level + item.sill],
                    };
                    if item.height < 2.1 - NEAR {
                        out.push(found(Topic::DoorHeight, item.height, 2.1));
                    }
                    let sides = insert::relation(self.snapshot, &hosted).unwrap_or_default();
                    let (Some(a), Some(b)) = (sides.from, sides.to) else {
                        let inside = sides.from.or(sides.to);
                        // Doors to a balcony or a garden are not ways into the building.
                        if inside.is_some() && self.is_ground(index) {
                            let asked = if self.single && !self.public {
                                1.0
                            } else {
                                1.5
                            };
                            entrances.push(found(Topic::Entrance, item.width, asked));
                        }
                        continue;
                    };
                    let asked = if self.public || unit(a) == unit(b) {
                        0.9
                    } else {
                        1.0
                    };
                    if item.width < asked - NEAR {
                        out.push(found(Topic::Door, item.width, asked));
                    }
                }
            }
        }
        // One of the doors to the outside is the entrance: the widest.
        let width = |f: &Finding| f.value.unwrap_or(0.0);
        if let Some(widest) = entrances
            .into_iter()
            .max_by(|a, b| width(a).total_cmp(&width(b)))
            && width(&widest) < widest.asked - NEAR
        {
            out.push(widest);
        }
    }

    /// Whether the storey at `index` is the lowest that is not below the ground.
    fn is_ground(&self, index: usize) -> bool {
        let ground = self.storeys.iter().position(|(_, z)| *z >= -0.01);
        ground == Some(index)
    }

    fn stairs(&self, out: &mut Vec<Finding>) {
        let of = |storey: &(ObjectId, f64)| spatial::children(self.snapshot, STAIR, storey.0);
        for object in self.storeys.iter().flat_map(of) {
            let Some(placed) = stair::Placed::of(self.snapshot, &object) else {
                continue;
            };
            let Ok(layout) = &placed.layout else {
                continue;
            };
            let [x, y] = placed.stair.start;
            let found = |topic, value, asked| Finding {
                topic,
                object: object.id,
                name: name_of(&object),
                value: Some(value),
                asked,
                at: [x, y, placed.base],
            };
            let width = match (self.public, self.single) {
                (true, _) => 1.5,
                (false, true) => 1.0,
                (false, false) => 1.2,
            };
            let riser = if self.elevator { 0.18 } else { 0.16 };
            if placed.stair.width < width - NEAR {
                out.push(found(Topic::StairWidth, placed.stair.width, width));
            }
            if layout.riser > riser + NEAR {
                out.push(found(Topic::Riser, layout.riser, riser));
            }
            let tread = layout.stair.tread;
            if tread < 0.27 - NEAR {
                out.push(found(Topic::Tread, tread, 0.27));
            }
            let stride = 2.0 * layout.riser + tread;
            if !(0.60 - NEAR..=0.64 + NEAR).contains(&stride) {
                let asked = if stride < 0.6 { 0.60 } else { 0.64 };
                out.push(found(Topic::Stride, stride, asked));
            }
            if self.rules.headroom > 0.0
                && let Some(least) = headroom::minimum(self.snapshot, &placed)
                && least.clear < self.rules.headroom - NEAR
            {
                out.push(found(Topic::Headroom, least.clear, self.rules.headroom));
            }
        }
    }

    fn railings(&self, out: &mut Vec<Finding>) {
        let of = |storey: &(ObjectId, f64)| spatial::children(self.snapshot, RAILING, storey.0);
        for object in self.storeys.iter().flat_map(of) {
            let Ok(derived) = railing::Derived::of(self.snapshot, &object) else {
                continue;
            };
            let at = derived
                .surface
                .first()
                .map_or([0.0; 3], |(p, _)| [p[0], p[1], derived.base + p[2]]);
            let found = |topic, value, asked| Finding {
                topic,
                object: object.id,
                name: name_of(&object),
                value: Some(value),
                asked,
                at,
            };
            if derived.kind.height < 1.1 - NEAR {
                out.push(found(Topic::Railing, derived.kind.height, 1.1));
            }
            let gap = derived.widest_gap();
            if gap > 0.1 + NEAR {
                out.push(found(Topic::Gap, gap, 0.1));
            }
        }
    }
}

fn name_of(object: &Object) -> String {
    types::text(&object.values, 0)
        .unwrap_or_default()
        .to_owned()
}

/// What of the buildings of the document is not as the regulation asks, in the order of the
/// buildings.
#[must_use]
pub fn check(snapshot: &Snapshot, rules: &Rules) -> Vec<Finding> {
    // The windows of each room to the outside, with the panels of curtain walls.
    let windows: BTreeMap<ObjectId, f64> = loads::of(snapshot, &loads::Design::default())
        .iter()
        .filter_map(|l| Some((l.room?, l.window_area)))
        .collect();
    let mut out = Vec::new();
    for object in spatial::buildings(snapshot) {
        let storeys: Vec<(ObjectId, f64)> = spatial::storeys(snapshot, object.id)
            .iter()
            .map(|s| (s.storey.id, s.elevation()))
            .collect();
        let rooms: Vec<Entry> = storeys
            .iter()
            .flat_map(|(id, _)| room::of_storey(snapshot, *id))
            .filter(|e| e.state() == State::Enclosed)
            .collect();
        let units: BTreeSet<String> = rooms
            .iter()
            .filter_map(|e| Some(fold(e.room.department.as_deref()?)))
            .collect();
        let lift = |o: &Arc<Object>| {
            elevator::derived(snapshot, o).is_some_and(|l| l.elevator.conveyor.is_none())
        };
        let public = rules
            .public
            .unwrap_or_else(|| !rooms.iter().any(|e| use_of(&e.room.name) == Use::Bedroom));
        let building = Building {
            snapshot,
            public,
            rules,
            single: !public && units.len() <= 1,
            elevator: storeys
                .iter()
                .any(|(id, _)| spatial::children(snapshot, ELEVATOR, *id).iter().any(lift)),
            rooms,
            storeys,
        };
        if !public {
            building.dwellings(&mut out);
        }
        building.each_room(&windows, &mut out);
        building.doors(&mut out);
        building.stairs(&mut out);
        building.railings(&mut out);
        // A storey below the ground counts as well, unless it has only cellars and plant.
        let used = building
            .storeys
            .iter()
            .filter(|(id, _)| {
                room::of_storey(snapshot, *id)
                    .iter()
                    .any(|e| e.state() == State::Enclosed && use_of(&e.room.name) != Use::Low)
            })
            .count();
        if used >= 4 && !building.single && !building.elevator {
            out.push(Finding {
                topic: Topic::Elevator,
                object: object.id,
                name: name_of(&object),
                value: None,
                asked: 0.0,
                at: building
                    .rooms
                    .first()
                    .map_or([0.0; 3], |e| [e.room.point[0], e.room.point[1], e.base]),
            });
        }
    }
    out
}
