//! What the project is allowed and asked to be, and what the model makes of it.
//!
//! - Development ratios: the share of the plot a building stands on and the counted floor area
//!   over the plot, each against a limit. The counted area is that of the storeys above the
//!   ground at the outer faces of their walls, or that of the areas of an area scheme with a
//!   factor for each use.
//! - Units: the rooms added up by department, which is how dwellings are kept apart.
//! - The room program: how many rooms of a name are wanted, how large, and beside which others.
//!
//! The targets are kept with the project as text; every figure is derived and never stored.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::ObjectId;
use arc_doc::Snapshot;
use serde::{Deserialize, Serialize};

use crate::family::library;
use crate::family::loaded::{self, Component};
use crate::floor::{self, signed_area};
use crate::land_shares::Land;
use crate::names::{fold, same};
use crate::room::{self, Entry, State};
use crate::types::{
    self, COMPONENT, ELEVATOR, FLOOR, PROJECT, PROPERTY_LINE, ROOM, SITE_REGION, STAIR, STOREY,
    WALL, project,
};
use crate::wall::Wall;
use crate::{area, cleanup, loads, quantity, site_region, spatial, topo};

/// The longest text the project keeps, in bytes.
pub const MAX_BYTES: u64 = 32_768;
/// The most lines of a room program, and the most factors.
pub const MAX_LINES: usize = 200;
/// The longest name in the targets, in characters.
const MAX_NAME: usize = 100;
/// The largest plot, in square meters.
const MAX_PLOT: f64 = 1.0e9;
/// The length of boundary two rooms share to be beside each other, in meters.
const BESIDE: f64 = 0.5;
/// The thickest wall between two rooms that are beside each other, in meters.
const BETWEEN: f64 = 0.8;
/// How far apart the points are at which a boundary is looked across, in meters.
const STEP: f64 = 0.1;

/// One line of the room program.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Line {
    /// The name of the rooms, also with a number behind it.
    pub room: String,
    /// The department they are in; empty for any.
    pub department: String,
    /// How many are wanted.
    pub count: u32,
    /// The least area of each, in square meters; zero for none.
    pub area: f64,
    /// The name of the rooms each must be beside; empty for none.
    pub beside: String,
}

/// The entry of the plot in the land register.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Plot {
    /// The town and the quarter.
    pub town: String,
    /// The map sheet.
    pub map: String,
    /// The block.
    pub block: String,
    /// The parcel.
    pub parcel: String,
}

impl Plot {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// What the project is held against.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Targets {
    /// The area of the plot in square meters; zero takes the closed property lines.
    pub plot: f64,
    /// The largest share of the plot a building stands on, 0 to 1; zero for no limit.
    pub coverage: f64,
    /// The largest counted floor area over the plot; zero for no limit.
    pub ratio: f64,
    /// The most storeys above the ground; zero for no limit.
    pub storeys: u32,
    /// The name of the area scheme whose areas are counted; empty for the storeys themselves.
    pub scheme: String,
    /// The part of an area that counts, by its use; a use without a factor counts whole.
    pub factors: BTreeMap<String, f64>,
    /// Whether the storeys below the ground count as well.
    pub below: bool,
    /// The room program.
    pub program: Vec<Line>,
    /// The entry of the plot in the land register.
    #[serde(skip_serializing_if = "Plot::is_empty")]
    pub entry: Plot,
    /// The shares of the plot that go with the units.
    #[serde(skip_serializing_if = "Land::is_empty")]
    pub land: Land,
}

impl Targets {
    /// The targets of the project of `snapshot`.
    #[must_use]
    pub fn of(snapshot: &Snapshot) -> Self {
        spatial::objects(snapshot, PROJECT)
            .first()
            .and_then(|p| Self::parse(types::text(&p.values, project::TARGETS)?))
            .unwrap_or_default()
    }

    /// The targets in the text of the project record, when they are sound.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        serde_json::from_str::<Self>(text).ok().filter(Self::valid)
    }

    /// The text the project record keeps.
    #[must_use]
    pub fn to_text(&self) -> Option<String> {
        serde_json::to_string(self).ok()
    }

    /// Whether every number is in range and nothing is too long.
    #[must_use]
    pub fn valid(&self) -> bool {
        let name = |s: &str| s.chars().count() <= MAX_NAME;
        (0.0..=MAX_PLOT).contains(&self.plot)
            && (0.0..=1.0).contains(&self.coverage)
            && (0.0..=100.0).contains(&self.ratio)
            && self.storeys <= 1000
            && name(&self.scheme)
            && self.factors.len() <= MAX_LINES
            && self
                .factors
                .iter()
                .all(|(k, v)| name(k) && (0.0..=10.0).contains(v))
            && [&self.entry.town, &self.entry.map]
                .into_iter()
                .chain([&self.entry.block, &self.entry.parcel])
                .all(|s| name(s))
            && self.land.valid()
            && self.program.len() <= MAX_LINES
            && self.program.iter().all(|l| {
                !l.room.trim().is_empty()
                    && [&l.room, &l.department, &l.beside]
                        .into_iter()
                        .all(|s| name(s))
                    && l.count <= 100_000
                    && (0.0..=1.0e6).contains(&l.area)
            })
    }

    /// The part of an area of the use `usage` that counts.
    fn factor(&self, usage: Option<&str>) -> f64 {
        let key = fold(usage.unwrap_or_default());
        self.factors
            .iter()
            .find(|(k, _)| fold(k) == key)
            .map_or(1.0, |(_, v)| *v)
    }
}

/// One storey of the area table, in square meters.
#[derive(Debug, Clone, PartialEq)]
pub struct StoreyArea {
    /// The storey.
    pub storey: ObjectId,
    /// Its name, behind the building's where there are several.
    pub name: String,
    /// Whether it is below the ground.
    pub below: bool,
    /// The area at the outer faces of its walls.
    pub built: f64,
    /// The part of it that counts.
    pub counted: f64,
    /// The rooms.
    pub net: f64,
}

/// The development ratios.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Ratios {
    /// The plot in square meters; zero when neither a closed property line nor a size is given.
    pub plot: f64,
    /// What the buildings stand on: the lowest storey above the ground of each.
    pub footprint: f64,
    /// The storeys from the lowest up, building by building; those without walls are left out.
    pub storeys: Vec<StoreyArea>,
    /// The most storeys above the ground in one building.
    pub high: usize,
    /// The parking stalls drawn on the site.
    pub stalls: usize,
}

impl Ratios {
    /// The share of the plot the buildings stand on.
    #[must_use]
    pub fn coverage(&self) -> Option<f64> {
        (self.plot > 0.0).then(|| self.footprint / self.plot)
    }

    /// The counted area.
    #[must_use]
    pub fn counted(&self) -> f64 {
        self.storeys.iter().map(|s| s.counted).sum()
    }

    /// The counted area over the plot.
    #[must_use]
    pub fn ratio(&self) -> Option<f64> {
        (self.plot > 0.0).then(|| self.counted() / self.plot)
    }

    /// The limits of `targets` that are passed: `coverage`, `ratio`, `storeys`.
    #[must_use]
    pub fn passed(&self, targets: &Targets) -> Vec<&'static str> {
        // Half a figure of the second decimal is no breach.
        let over = |value: Option<f64>, limit: f64| {
            limit > 0.0 && value.is_some_and(|v| v > limit + 0.000_5)
        };
        [
            ("coverage", over(self.coverage(), targets.coverage)),
            ("ratio", over(self.ratio(), targets.ratio)),
            (
                "storeys",
                targets.storeys > 0
                    && u32::try_from(self.high).map_or(true, |n| n > targets.storeys),
            ),
        ]
        .into_iter()
        .filter_map(|(name, over)| over.then_some(name))
        .collect()
    }
}

/// The area inside the closed property lines.
fn plot(snapshot: &Snapshot) -> f64 {
    spatial::objects(snapshot, PROPERTY_LINE)
        .iter()
        .filter_map(|o| topo::measure(&topo::line_points(&o.values)?).area)
        .sum()
}

/// The least area of a courtyard, in square meters: what is smaller is a shaft.
const LEAST_COURT: f64 = 4.0;

/// The area of the courtyards of `storey`: what walls enclose with no floor, no room, no stair and
/// no elevator in it. A storey without any floor has none, as nothing tells them from rooms.
fn courts(snapshot: &Snapshot, storey: ObjectId) -> f64 {
    let floors: Vec<floor::Boundary> = spatial::children(snapshot, FLOOR, storey)
        .iter()
        .filter_map(|o| floor::Derived::of(snapshot, o))
        .map(|d| d.boundary)
        .collect();
    if floors.is_empty() {
        return 0.0;
    }
    let walls: Vec<_> = spatial::children(snapshot, WALL, storey)
        .iter()
        .filter_map(|o| Some((o.id, Wall::of(snapshot, o)?)))
        .collect();
    let mut inside: Vec<[f64; 2]> = spatial::children(snapshot, ROOM, storey)
        .iter()
        .filter_map(|o| room::Room::from_values(&o.values))
        .map(|r| r.point)
        .collect();
    // A stair starts on one storey and passes the next.
    for key in [STAIR, ELEVATOR] {
        for object in spatial::objects(snapshot, key) {
            let rings = crate::pick::outline(snapshot, &[], object.id);
            inside.extend(rings.iter().flatten().map(|p| [p[0], p[1]]));
        }
    }
    room::enclosed_regions(&walls)
        .regions
        .into_iter()
        .filter(|(at, _)| !floors.iter().any(|f| f.contains(*at)))
        .map(|(_, loops)| floor::Boundary::polygons(loops))
        .filter(|region| !inside.iter().any(|p| region.contains(*p)))
        .map(|region| region.area())
        .filter(|area| *area >= LEAST_COURT)
        .sum()
}

/// The area `storey` covers. Walls that stand free inside a ring of others are under it already.
fn built_area(snapshot: &Snapshot, storey: ObjectId) -> f64 {
    let rings = cleanup::storey_footprint(snapshot, storey);
    let bounds: Vec<_> = rings
        .iter()
        .map(|r| floor::Boundary::polygons(vec![r.clone()]))
        .collect();
    let within = |k: usize| {
        rings[k].first().is_some_and(|p| {
            bounds
                .iter()
                .enumerate()
                .any(|(other, b)| other != k && b.contains(*p))
        })
    };
    let covered: f64 = (0..rings.len())
        .filter(|k| !within(*k))
        .map(|k| signed_area(&rings[k]).abs())
        .sum();
    covered - courts(snapshot, storey)
}

/// The parking bays placed as components, such as those of a garage.
fn bays(snapshot: &Snapshot) -> usize {
    let bays = ["parking_bay", "parking_bay_accessible"].map(library::family_id);
    spatial::objects(snapshot, COMPONENT)
        .iter()
        .filter_map(|o| Component::of(o))
        .filter_map(|c| loaded::family_of(snapshot, c.family_type))
        .filter(|f| bays.contains(f))
        .count()
}

/// The ratios of the model with `targets`. A courtyard is not built over.
#[must_use]
pub fn ratios(snapshot: &Snapshot, targets: &Targets) -> Ratios {
    let scheme = area::schemes(snapshot)
        .into_iter()
        .find(|(_, s)| !targets.scheme.is_empty() && same(&s.name, &targets.scheme))
        .map(|(id, _)| id);
    let buildings = spatial::buildings(snapshot);
    let mut out = Ratios {
        plot: if targets.plot > 0.0 {
            targets.plot
        } else {
            plot(snapshot)
        },
        stalls: spatial::objects(snapshot, SITE_REGION)
            .iter()
            .filter_map(|o| site_region::Region::from_values(&o.values))
            .map(|r| r.stall_count())
            .sum::<usize>()
            + bays(snapshot),
        ..Ratios::default()
    };
    for building in &buildings {
        let mut above = 0;
        for level in spatial::storeys(snapshot, building.id) {
            let storey = level.storey.id;
            let built = built_area(snapshot, storey);
            if built <= 0.0 {
                continue;
            }
            let below = level.elevation() < -0.01;
            if !below {
                if above == 0 {
                    out.footprint += built;
                }
                above += 1;
            }
            let counted = match scheme {
                _ if below && !targets.below => 0.0,
                Some(id) => area::of_storey(snapshot, storey, Some(id))
                    .iter()
                    .filter_map(|e| {
                        Some(e.square_meters()? * targets.factor(e.area.usage.as_deref()))
                    })
                    .sum(),
                None => built,
            };
            let own = types::text(&level.storey.values, types::storey::NAME).unwrap_or_default();
            let of = types::text(&building.values, types::building::NAME).unwrap_or_default();
            out.storeys.push(StoreyArea {
                storey,
                name: if buildings.len() > 1 {
                    format!("{of} · {own}")
                } else {
                    own.to_owned()
                },
                below,
                built,
                counted,
                net: room::of_storey(snapshot, storey)
                    .iter()
                    .filter_map(|e| room::net_area(snapshot, e))
                    .sum(),
            });
        }
        out.high = out.high.max(above);
    }
    out
}

/// The rooms of one department.
#[derive(Debug, Clone, PartialEq)]
pub struct Unit {
    /// The department; empty for the rooms without one.
    pub name: String,
    /// The rooms.
    pub rooms: Vec<ObjectId>,
    /// Their area.
    pub net: f64,
    /// Their area to the center lines of the walls.
    pub gross: f64,
}

/// The enclosed rooms added up by department, in the order of the names.
#[must_use]
pub fn units(snapshot: &Snapshot) -> Vec<Unit> {
    let mut found: BTreeMap<String, Unit> = BTreeMap::new();
    for entry in entries(snapshot) {
        let name = entry.room.department.clone().unwrap_or_default();
        let q = quantity::room(snapshot, &entry);
        let unit = found.entry(fold(&name)).or_insert_with(|| Unit {
            name,
            rooms: Vec::new(),
            net: 0.0,
            gross: 0.0,
        });
        unit.rooms.push(entry.id);
        unit.net += q.net_area.unwrap_or(0.0);
        unit.gross += q.gross_area.unwrap_or(0.0);
    }
    found.into_values().collect()
}

fn entries(snapshot: &Snapshot) -> Vec<Entry> {
    spatial::objects(snapshot, STOREY)
        .iter()
        .flat_map(|s| room::of_storey(snapshot, s.id))
        .filter(|e| e.state() == State::Enclosed)
        .collect()
}

/// What the model has of a line of the program.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Found {
    /// The rooms of the name.
    pub rooms: Vec<ObjectId>,
    /// Their area.
    pub area: f64,
    /// The people in them: those of their spaces, else one per ten square meters.
    pub people: i64,
    /// Those smaller than wanted.
    pub small: Vec<ObjectId>,
    /// Those not beside the room they should be.
    pub apart: Vec<ObjectId>,
}

impl Found {
    /// Whether the model has what `line` wants.
    #[must_use]
    pub fn meets(&self, line: &Line) -> bool {
        u32::try_from(self.rooms.len()).is_ok_and(|n| n >= line.count)
            && self.small.is_empty()
            && self.apart.is_empty()
    }
}

/// Whether the room `name` is a `wanted`: the same name, or with a number behind it.
pub(crate) fn is_called(name: &str, wanted: &str) -> bool {
    let name = fold(name);
    let bare = name.trim_end_matches(|c: char| c.is_ascii_digit() || c.is_whitespace());
    let wanted = fold(wanted);
    name == wanted || (!bare.is_empty() && bare == wanted)
}

/// The rooms of `entries` that share [`BESIDE`] of boundary with `entry` across a wall.
fn neighbors(entry: &Entry, entries: &[&Entry]) -> BTreeSet<ObjectId> {
    let mut shared: BTreeMap<ObjectId, f64> = BTreeMap::new();
    let others: Vec<_> = entries
        .iter()
        .filter(|e| e.id != entry.id)
        .map(|e| (e.id, e.footprint.boundary()))
        .collect();
    let own = entry.footprint.boundary();
    for ring in &own.loops {
        for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            let d = [b[0] - a[0], b[1] - a[1]];
            let length = d[0].hypot(d[1]);
            if length < 1.0e-6 {
                continue;
            }
            let mut normal = [d[1] / length, -d[0] / length];
            let middle = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
            if own.contains([middle[0] + normal[0] * 0.001, middle[1] + normal[1] * 0.001]) {
                normal = [-normal[0], -normal[1]];
            }
            let mut at = STEP / 2.0;
            while at < length {
                let p = [a[0] + d[0] / length * at, a[1] + d[1] / length * at];
                let mut out = 0.05;
                while out <= BETWEEN {
                    let q = [p[0] + normal[0] * out, p[1] + normal[1] * out];
                    if let Some((id, _)) = others.iter().find(|(_, o)| o.contains(q)) {
                        *shared.entry(*id).or_default() += STEP;
                        break;
                    }
                    out += 0.05;
                }
                at += STEP;
            }
        }
    }
    shared
        .into_iter()
        .filter(|(_, length)| *length >= BESIDE - 1.0e-6)
        .map(|(id, _)| id)
        .collect()
}

/// What the model has of every line of the program of `targets`, in their order.
#[must_use]
pub fn program(snapshot: &Snapshot, targets: &Targets) -> Vec<Found> {
    if targets.program.is_empty() {
        return Vec::new();
    }
    let entries = entries(snapshot);
    let spaces = loads::spaces(snapshot);
    let storey = |e: &Entry| spatial::get(snapshot, e.id).and_then(|o| o.header.owner);
    targets
        .program
        .iter()
        .map(|line| {
            let mut found = Found::default();
            for entry in &entries {
                let department = entry.room.department.as_deref().unwrap_or_default();
                if !is_called(&entry.room.name, &line.room)
                    || !(line.department.trim().is_empty() || same(department, &line.department))
                {
                    continue;
                }
                let area = room::net_area(snapshot, entry).unwrap_or(0.0);
                found.rooms.push(entry.id);
                found.area += area;
                #[expect(clippy::cast_possible_truncation, reason = "a small whole number")]
                let usual = (area / 10.0).ceil() as i64;
                found.people += spaces
                    .get(&entry.id)
                    .and_then(|(_, s)| s.people)
                    .unwrap_or(usual);
                if area < line.area - 0.005 {
                    found.small.push(entry.id);
                }
                if !line.beside.trim().is_empty() {
                    let own = storey(entry);
                    let near: Vec<&Entry> = entries
                        .iter()
                        .filter(|e| {
                            e.id != entry.id
                                && is_called(&e.room.name, &line.beside)
                                && storey(e) == own
                        })
                        .collect();
                    if neighbors(entry, &near).is_empty() {
                        found.apart.push(entry.id);
                    }
                }
            }
            found
        })
        .collect()
}

/// The number and the name of the room `id`.
#[must_use]
pub fn room_name(snapshot: &Snapshot, id: ObjectId) -> String {
    spatial::get(snapshot, id)
        .filter(|o| spatial::type_of(snapshot, o.id).as_deref() == Some(ROOM))
        .and_then(|o| room::Room::from_values(&o.values))
        .map_or_else(String::new, |r| match r.number {
            Some(number) => format!("{number} {}", r.name),
            None => r.name,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_come_back_from_their_text_and_bad_ones_do_not() {
        let mut targets = Targets {
            plot: 500.0,
            coverage: 0.4,
            ratio: 1.6,
            program: vec![Line {
                room: "Yatak Odası".to_owned(),
                count: 2,
                area: 9.0,
                ..Line::default()
            }],
            ..Targets::default()
        };
        targets.factors.insert("Balkon".to_owned(), 0.5);
        let text = targets.to_text().unwrap_or_default();
        assert_eq!(Targets::parse(&text), Some(targets.clone()));
        assert!((targets.factor(Some("BALKON ")) - 0.5).abs() < 1.0e-12);
        assert!((targets.factor(None) - 1.0).abs() < 1.0e-12);
        targets.coverage = 1.5;
        assert_eq!(Targets::parse(&targets.to_text().unwrap_or_default()), None);
        assert_eq!(Targets::parse("{\"plots\":1}"), None);
    }

    #[test]
    fn a_number_behind_the_name_is_the_same_kind_of_room() {
        assert!(is_called("Yatak Odası 2", "yatak odası"));
        assert!(is_called("Bedroom", "Bedroom"));
        assert!(!is_called("Bathroom", "Bedroom"));
        assert!(!is_called("101", ""));
        assert!(is_called("Hall 2", "Hall 2"));
    }
}
