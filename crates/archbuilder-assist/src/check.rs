//! What is wrong with a plan, its figures, and how good it is.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::brief::{BuildingType, Shape, UnitShare};
use crate::core::Protection;
use crate::geom::{Mm, Side, meters, square_meters};
use crate::plan::{
    BuildingPlan, Cell, Door, DoorKind, Finding, Metrics, Plan, Severity, StoreyPlan, Use,
};
use crate::program;
use crate::rules::Rules;
use crate::villa;
use crate::walls::{self, clear_rect};
use crate::wings;

/// The thickness of a floor with its finishes, taken from the storey height.
const FLOOR: Mm = 300;
/// The least length of facade that takes a window.
const FACADE: Mm = 900;
/// The ratio of the long to the short side from which a room is a passage.
const SLENDER: f64 = 3.2;

/// Checks a plan against the rules. A finding of the weight `Error` means the plan must not be
/// built like this.
#[must_use]
pub fn check(plan: &Plan, rules: &Rules) -> Vec<Finding> {
    let mut out = Vec::new();
    for (b, building) in plan.buildings.iter().enumerate() {
        for (k, storey) in building.storeys.iter().enumerate() {
            let mut at = Checker {
                rules,
                out: &mut out,
                building: b,
                storey: k,
            };
            at.rooms(plan, storey, &building.blind);
            at.doors(storey, k == 0);
            at.protection(plan, building, storey);
            at.ways(plan, building, storey, k);
        }
        let mut at = Checker {
            rules,
            out: &mut out,
            building: b,
            storey: 0,
        };
        at.building(plan, building);
    }
    // Every storey has as many dwellings as the others, and a long room list takes more storeys.
    let storeys = plan.buildings.first().map_or(0, |b| b.storeys.len());
    let storeys = u32::try_from(storeys).unwrap_or(u32::MAX);
    let units = match plan.brief.building_type {
        BuildingType::Apartment => plan.metrics.units,
        BuildingType::Estate => plan.metrics.units / plan.brief.buildings.max(1),
        _ => plan.brief.units,
    };
    let main_rooms = match plan.brief.main_rooms {
        0 => 0,
        _ => plan.metrics.main_rooms,
    };
    // Without a number, one is enough.
    let least = u32::from(plan.brief.shops);
    let shops = match plan.brief.shop_count {
        0 => plan.metrics.shops.min(least),
        _ => plan.metrics.shops / plan.brief.buildings.max(1),
    };
    // One for everybody who works there.
    let staff = match plan.brief.building_type {
        BuildingType::Office => plan.brief.occupants,
        _ => 0,
    };
    let desks = plan.metrics.desks.min(staff);
    let units = if plan.brief.units_asked {
        units
    } else {
        plan.brief.units
    };
    for (rule, value, limit) in [
        ("brief.shops", shops, plan.brief.shop_count.max(least)),
        ("brief.main_rooms", main_rooms, plan.brief.main_rooms),
        ("brief.desks", desks, staff),
        ("brief.storeys", storeys, plan.brief.storeys),
        ("brief.units", units, plan.brief.units),
    ] {
        if value != limit {
            out.push(Finding {
                rule: rule.to_owned(),
                severity: Severity::Warning,
                value: f64::from(value),
                limit: f64::from(limit),
                building: 0,
                storey: 0,
                cell: None,
                room: None,
                verified: true,
            });
        }
    }
    out.extend(shops_elsewhere(plan));
    out.extend(entrance_elsewhere(plan));
    let wish = plan.brief.gross_area * f64::from(plan.brief.buildings);
    let off = (plan.metrics.gross_area - wish).abs();
    if plan.brief.area_asked && off > 0.2 * wish {
        out.push(Finding {
            rule: "brief.gross_area".to_owned(),
            severity: Severity::Warning,
            value: plan.metrics.gross_area,
            limit: wish,
            building: 0,
            storey: 0,
            cell: None,
            room: None,
            verified: true,
        });
    }
    out.extend(form(plan, rules));
    out.extend(left_out(plan));
    for finding in &mut out {
        let storey = plan.buildings.get(finding.building);
        let storey = storey.and_then(|b| b.storeys.get(finding.storey));
        let cell = storey.zip(finding.cell).and_then(|(s, c)| s.cells.get(c));
        let named = cell.map(|c| format!("{} {}", c.name, c.number).trim().to_owned());
        finding.room = named.or(finding.room.take());
    }
    out
}

/// The shops that are not on the side of the street, where the brief gives it.
fn shops_elsewhere(plan: &Plan) -> Vec<Finding> {
    let mut out = Vec::new();
    let known = plan.brief.street_asked;
    for (building, b) in plan.buildings.iter().enumerate().filter(|_| known) {
        let off = |s: &StoreyPlan| Some(s.shops_off(plan.brief.street));
        for cell in b.storeys.first().and_then(off).unwrap_or_default() {
            out.push(Finding {
                rule: "brief.shops_street".to_owned(),
                severity: Severity::Warning,
                value: 0.0,
                limit: 1.0,
                building,
                storey: 0,
                cell: Some(cell),
                room: None,
                verified: true,
            });
        }
    }
    out
}

/// The main entrance of one building when it is not on the side of the street. The value is the
/// direction it faces and the limit that of the street, in degrees from north.
fn entrance_elsewhere(plan: &Plan) -> Option<Finding> {
    let degrees = |side: Side| match side {
        Side::North => 0.0,
        Side::East => 90.0,
        Side::South => 180.0,
        Side::West => 270.0,
    };
    let [building] = plan.buildings.as_slice() else {
        return None;
    };
    // A side entrance is usual for dwellings: it is told when the brief names the street.
    if plan.brief.building_type.residential() && !plan.brief.street_asked {
        return None;
    }
    let ground = building.storeys.first()?;
    let ways = [DoorKind::Single, DoorKind::Double];
    let doors = ground.doors.iter();
    let doors = doors.filter(|d| d.to.is_none() && ways.contains(&d.kind));
    let doors = doors.filter_map(|d| Some((d, d.side?, ground.cells.get(d.from)?.use_)));
    let doors: Vec<_> = doors.filter(|(.., use_)| *use_ != Use::Shop).collect();
    let hall = |use_: Use| use_ == Use::Lobby;
    let halls = doors.iter().any(|d| hall(d.2));
    let main = |d: &&(&Door, Side, Use)| !halls || hall(d.2);
    let street = plan.brief.street;
    if doors
        .iter()
        .filter(main)
        .any(|(_, side, _)| *side == street)
    {
        return None;
    }
    let (door, side, _) = doors.iter().find(main)?;
    Some(Finding {
        rule: "brief.entrance_street".to_owned(),
        severity: Severity::Warning,
        value: degrees(*side),
        limit: degrees(street),
        building: 0,
        storey: 0,
        cell: Some(door.from),
        room: None,
        verified: true,
    })
}

/// The rooms of the list of a house that the house does not have.
fn left_out(plan: &Plan) -> Vec<Finding> {
    let house = plan.brief.building_type == BuildingType::House && plan.brief.buildings == 1;
    let Some(mut building) = plan.buildings.first().filter(|_| house).cloned() else {
        return Vec::new();
    };
    let finding = |name: String| Finding {
        rule: "brief.rooms".to_owned(),
        severity: Severity::Warning,
        value: 0.0,
        limit: 1.0,
        building: 0,
        storey: 0,
        cell: None,
        room: Some(name),
        verified: true,
    };
    let missing = villa::matched(&plan.brief, &mut building).into_iter();
    missing.map(finding).collect()
}

/// The form that was asked for, and the size of the site.
fn form(plan: &Plan, rules: &Rules) -> Vec<Finding> {
    let warning = |rule: &str, value: f64, limit: f64, verified: bool| Finding {
        rule: rule.to_owned(),
        severity: Severity::Warning,
        value,
        limit,
        building: 0,
        storey: 0,
        cell: None,
        room: None,
        verified,
    };
    let mut out = Vec::new();
    let made = plan.metrics.shape;
    if ![Shape::Automatic, made].contains(&plan.brief.shape) {
        out.push(warning("brief.shape", 0.0, 1.0, true));
    }
    let storeys = plan.buildings.first().map_or(0, |b| b.storeys.len());
    let room = wings::room_on_site(&plan.brief, rules, storeys);
    if let (Some(site), Some(room)) = (plan.brief.site, room) {
        let ends = |axis: usize| {
            // A plot is turned with the building on it.
            let far = |b: &BuildingPlan| {
                let around = crate::emit::site_rect(b);
                let f = b.footprint;
                match (plan.buildings.len(), axis) {
                    (1, 0) => f.x1,
                    (1, _) => f.y1,
                    (_, 0) => around.x1,
                    _ => around.y1,
                }
            };
            plan.buildings.iter().map(far).max().unwrap_or(0)
        };
        let checked = rules.verified("setback.side") && rules.verified("setback.front");
        let [along, away] = if plan.brief.street.vertical() {
            [room[1], room[0]]
        } else {
            room
        };
        for (rule, size, room, site) in [
            ("site.width", ends(0), along, site.width),
            ("site.depth", ends(1), away, site.depth),
        ] {
            if size > room {
                // The site it would need, with the distances to its edges.
                out.push(warning(rule, site + meters(size - room), site, checked));
            }
        }
    }
    out
}

struct Checker<'a> {
    rules: &'a Rules,
    out: &'a mut Vec<Finding>,
    building: usize,
    storey: usize,
}

impl Checker<'_> {
    fn add(&mut self, severity: Severity, rule: &str, value: f64, limit: f64, cell: Option<usize>) {
        self.out.push(Finding {
            rule: rule.to_owned(),
            severity,
            value,
            limit,
            building: self.building,
            storey: self.storey,
            cell,
            room: None,
            verified: self.rules.verified(rule),
        });
    }

    fn least(&mut self, rule: &str, value: f64, cell: Option<usize>) {
        let limit = self.rules.num(rule);
        if value + 1e-6 < limit {
            self.add(Severity::Error, rule, value, limit, cell);
        }
    }

    fn most(&mut self, rule: &str, value: f64, cell: Option<usize>) {
        let limit = self.rules.num(rule);
        if value > limit + 1e-6 {
            self.add(Severity::Error, rule, value, limit, cell);
        }
    }

    /// Sizes, facades and heights of the rooms.
    fn rooms(&mut self, plan: &Plan, storey: &StoreyPlan, blind: &[Side]) {
        let residential = plan.brief.building_type.residential();
        let mut done = BTreeSet::new();
        for (i, cell) in storey.cells.iter().enumerate() {
            let clear = clear_rect(storey, cell);
            let narrow = meters(clear.width().min(clear.depth()));
            // Not the bay in front of a stair, which is as deep as the row leaves it.
            let first = done.insert(cell.room);
            let corridor = storey.cells.iter().find(|c| c.room == cell.room);
            let same = corridor.is_some_and(|c| c.name == cell.name);
            if cell.use_ == Use::Corridor && same {
                self.least(corridor_rule(plan.brief.building_type), narrow, Some(i));
            }
            if cell.use_ == Use::Hall {
                self.least("hall.min_width", narrow, Some(i));
            }
            if cell.use_ == Use::Corridor || !first {
                continue;
            }
            let cells = storey.room_cells(cell.room);
            let parts = || cells.iter().filter_map(|i| storey.cells.get(*i));
            let area = square_meters(parts().map(|c| clear_rect(storey, c).area()).sum());
            let widest = parts()
                .map(|c| clear_rect(storey, c))
                .map(|r| r.width().min(r.depth()))
                .max()
                .map_or(0.0, meters);
            let room = match cell.use_ {
                Use::Living if residential => "living",
                Use::Bedroom => "bedroom",
                Use::Kitchen => "kitchen",
                Use::Bath => "bath",
                Use::Wc if residential => "wc",
                _ => "",
            };
            if !room.is_empty() {
                self.least(&format!("room.{room}.min_area"), area, Some(i));
                self.least(&format!("room.{room}.min_width"), widest, Some(i));
            }
            if cell.use_.is_habitable() && !cell.use_.is_common() {
                let facade = parts()
                    .flat_map(|c| {
                        Side::ALL.map(|s| {
                            if blind.contains(&s) {
                                Vec::new()
                            } else {
                                walls::facade(storey, c, s)
                            }
                        })
                    })
                    .flatten()
                    .map(|(lo, hi)| hi - lo)
                    .max()
                    .unwrap_or(0);
                if facade < FACADE {
                    self.add(
                        Severity::Error,
                        "room.facade",
                        meters(facade),
                        meters(FACADE),
                        Some(i),
                    );
                }
                let long = parts()
                    .map(|c| clear_rect(storey, c))
                    .map(|r| meters(r.width().max(r.depth())))
                    .fold(0.0, f64::max);
                if cells.len() == 1 && long / widest.max(0.1) > SLENDER {
                    self.add(
                        Severity::Warning,
                        "room.proportion",
                        long / widest.max(0.1),
                        SLENDER,
                        Some(i),
                    );
                }
            }
        }
        self.least(
            "clear_height.habitable",
            meters(storey.height - FLOOR),
            None,
        );
    }

    /// Every door has a place in its wall, and every room is reached from the stair or the outside
    /// without walking through a bedroom or a bathroom.
    fn doors(&mut self, storey: &StoreyPlan, ground: bool) {
        let runs = walls::walls(storey);
        let mut taken = vec![Vec::new(); runs.len()];
        let mut ways: Vec<(u32, u32)> = Vec::new();
        let mut reached: BTreeSet<u32> = storey
            .cells
            .iter()
            .filter(|c| c.use_ == Use::Stair)
            .map(|c| c.room)
            .collect();
        let balconies: Vec<_> = storey.balconies.iter().map(walls::balcony_door).collect();
        for door in storey.doors.iter().chain(&balconies) {
            let seat = walls::door_edge(storey, door)
                .and_then(|edge| walls::seat(&runs, &taken, edge, door));
            let Some((wall, at, width)) = seat else {
                self.add(
                    Severity::Error,
                    "door.place",
                    0.0,
                    meters(door.width),
                    Some(door.from),
                );
                continue;
            };
            if let Some(t) = taken.get_mut(wall) {
                t.push((at - width / 2, at + width / 2));
            }
            match door.to {
                Some(to) => ways.push((storey.room_of(door.from), storey.room_of(to))),
                None if ground && door.kind != DoorKind::Sliding => {
                    reached.insert(storey.room_of(door.from));
                }
                None => {}
            }
        }
        let use_of = |room: u32| {
            storey
                .cells
                .iter()
                .find(|c| c.room == room)
                .map_or(Use::Storage, |c| c.use_)
        };
        let mut open: Vec<u32> = reached.iter().copied().collect();
        while let Some(room) = open.pop() {
            for &(a, b) in &ways {
                let next = if a == room {
                    b
                } else if b == room {
                    a
                } else {
                    continue;
                };
                let through = match use_of(room) {
                    Use::Bath | Use::Wc | Use::Services => false,
                    // A dressing room leads on to the bathroom of its bedroom.
                    Use::Storage => use_of(next) == Use::Bath,
                    Use::Bedroom => matches!(use_of(next), Use::Bath | Use::Wc | Use::Storage),
                    _ => true,
                };
                if through && reached.insert(next) {
                    open.push(next);
                }
            }
        }
        let mut done = BTreeSet::new();
        for (i, cell) in storey.cells.iter().enumerate() {
            if !matches!(cell.use_, Use::Elevator | Use::Services | Use::AirShaft)
                && done.insert(cell.room)
                && !reached.contains(&cell.room)
            {
                self.add(Severity::Error, "room.access", 0.0, 1.0, Some(i));
            }
        }
    }

    /// The doors, the lobbies and the fire service elevator of protected stairs.
    fn protection(&mut self, plan: &Plan, building: &BuildingPlan, storey: &StoreyPlan) {
        let count = building.storeys.len();
        let needs = Protection::of(&plan.brief, self.rules, count);
        if !needs.doors && !needs.lobby {
            return;
        }
        // The doors of a cell, with the cells on the other side.
        let beside = |i: usize| {
            storey.doors.iter().filter_map(move |d| match d.to {
                Some(to) if to == i => Some((d, d.from)),
                Some(to) if d.from == i => Some((d, to)),
                _ => None,
            })
        };
        let is = |i: usize, use_: Use| storey.cells.get(i).is_some_and(|c| c.use_ == use_);
        let cells = storey.cells.iter().enumerate();
        for (i, _) in cells.clone().filter(|(_, c)| c.use_ == Use::Stair) {
            if beside(i).any(|(d, _)| d.kind != DoorKind::Fire) {
                self.least("fire.door.minutes", 0.0, Some(i));
            }
            if needs.lobby && !beside(i).all(|(_, other)| is(other, Use::FireLobby)) {
                // Only asked for, a lobby is a wish.
                let top = building
                    .storeys
                    .last()
                    .map_or(0, |s| s.elevation + s.height);
                let must = top > self.rules.mm("fire.lobby.height");
                let severity = if must {
                    Severity::Error
                } else {
                    Severity::Warning
                };
                let limit = self.rules.num("fire.lobby.area");
                self.add(severity, "fire.lobby.area", 0.0, limit, Some(i));
            }
        }
        let mut served = false;
        for (i, cell) in cells.filter(|(_, c)| c.use_ == Use::FireLobby) {
            let clear = clear_rect(storey, cell);
            let elevator = beside(i).any(|(_, other)| is(other, Use::Elevator));
            served |= elevator;
            let [area, most, depth] = if elevator {
                [
                    "fire.lobby.elevator_area",
                    "fire.lobby.elevator_max_area",
                    "fire.lobby.elevator_depth",
                ]
            } else {
                ["fire.lobby.area", "fire.lobby.max_area", "fire.lobby.depth"]
            };
            self.least(area, square_meters(clear.area()), Some(i));
            self.most(most, square_meters(clear.area()), Some(i));
            // The way from the corridor to the stair is along the side the well takes.
            let along = storey
                .cells
                .iter()
                .filter(|c| c.use_ == Use::AirShaft)
                .find_map(|c| cell.rect.shared_edge(&c.rect))
                .map_or(0, |(side, ..)| {
                    if side.vertical() {
                        clear.depth()
                    } else {
                        clear.width()
                    }
                });
            self.least(depth, meters(along), Some(i));
        }
        if needs.elevator && !served {
            let height = building
                .storeys
                .last()
                .map_or(0, |s| s.elevation + s.height);
            self.most("fire.elevator.height", meters(height), None);
        }
    }

    /// The distance to the exits, along walls, from the far corner of each room.
    fn ways(&mut self, plan: &Plan, building: &BuildingPlan, storey: &StoreyPlan, k: usize) {
        if plan.brief.building_type == BuildingType::House {
            return;
        }
        let [single, two] = egress_rules(plan.brief.building_type);
        // The door of a shop is no way out for the others.
        let of_shop = |i: usize| storey.cells.get(i).is_some_and(|c| c.use_ == Use::Shop);
        let doors = storey.doors.iter();
        let doors = doors.filter(|d| d.to.is_none() && !of_shop(d.from));
        let doors = doors.count();
        let ways_out = if k == 0 { doors } else { building.stairs_on(k) };
        let limit = if ways_out > 1 { two } else { single };
        for (i, way) in ways(storey, k == 0) {
            if let Some(inside) = way.inside {
                self.most("egress.residential.in_dwelling", meters(inside), Some(i));
            }
            let unit = storey.cells.get(i).and_then(|c| c.unit);
            let limit = if unit.is_some_and(|u| storey.shops().any(|s| s == u)) {
                "egress.public.single"
            } else {
                limit
            };
            self.most(limit, meters(way.outside), Some(i));
        }
        if ways_out > 1 && building.court.is_none() {
            let end = dead_end_on(storey, k == 0);
            self.most("egress.dead_end", meters(end), None);
        }
    }

    fn building(&mut self, plan: &Plan, building: &BuildingPlan) {
        let residential = plan.brief.building_type.residential();
        let house = plan.brief.building_type == BuildingType::House;
        let storeys = building.storeys.len();
        let width = if house {
            "stair.min_width.dwelling"
        } else if residential {
            "stair.min_width.residential"
        } else {
            "stair.min_width.public"
        };
        for stair in &building.stairs {
            self.least(width, meters(stair.width), None);
            self.least("stair.min_tread", meters(stair.tread), None);
        }
        let count = f64::from(u32::try_from(storeys).unwrap_or(u32::MAX));
        if !house
            && count >= self.rules.num("elevator.min_storeys")
            && building.elevators.is_empty()
        {
            let limit = self.rules.num("elevator.min_storeys");
            self.add(Severity::Error, "elevator.min_storeys", count, limit, None);
        }
        let stairs = building.stairs_on(1);
        if storeys < 2 || house || stairs > 1 {
            return;
        }
        if residential {
            let top = building
                .storeys
                .last()
                .map_or(0, |s| s.elevation + s.height);
            self.most("residential.one_stair.max_height", meters(top), None);
        } else {
            let load = self.rules.num(load_rule(plan.brief.building_type)).max(1.0);
            let largest = building.storeys.iter().skip(1).map(StoreyPlan::area).max();
            let people = square_meters(largest.unwrap_or(0)) / load;
            self.most("exit.persons_one", people, None);
        }
    }
}

impl BuildingPlan {
    /// The number of stairs that reach storey `k` from above or below.
    #[must_use]
    pub fn stairs_on(&self, k: usize) -> usize {
        let from = |k: usize| self.stairs.iter().filter(|s| s.storey == k).count();
        from(k).max(k.checked_sub(1).map_or(0, from))
    }
}

/// The rule for the width of corridors: buildings people sleep in, or others.
pub(crate) fn corridor_rule(kind: BuildingType) -> &'static str {
    if kind.residential() || matches!(kind, BuildingType::Hotel | BuildingType::Dormitory) {
        "corridor.min_width.residential"
    } else {
        "corridor.min_width.public"
    }
}

pub(crate) fn load_rule(kind: BuildingType) -> &'static str {
    match kind {
        BuildingType::Office => "load.office",
        BuildingType::School => "load.school",
        BuildingType::Clinic => "load.clinic",
        BuildingType::Hotel => "load.hotel",
        BuildingType::Dormitory => "load.dormitory",
        _ => "load.public",
    }
}

pub(crate) fn egress_rules(kind: BuildingType) -> [&'static str; 2] {
    match kind {
        BuildingType::Office => ["egress.office.single", "egress.office.two_way"],
        BuildingType::School => ["egress.school.single", "egress.school.two_way"],
        BuildingType::Clinic => ["egress.clinic.single", "egress.clinic.two_way"],
        BuildingType::Hotel => ["egress.hotel.single", "egress.hotel.two_way"],
        BuildingType::Dormitory => ["egress.dormitory.single", "egress.dormitory.two_way"],
        BuildingType::Public => ["egress.public.single", "egress.public.two_way"],
        _ => ["egress.residential.single", "egress.residential.two_way"],
    }
}

/// The way from the farthest corner of a room to the stair or the outside.
struct Way {
    /// Up to the dwelling's door, for a room of a dwelling.
    inside: Option<Mm>,
    /// The rest.
    outside: Mm,
}

/// A door on the way out.
struct Node {
    /// The rooms on its two sides.
    rooms: [Option<u32>; 2],
    /// The cells on its two sides.
    cells: [Option<usize>; 2],
    at: [Mm; 2],
    /// Whether it is the door of a dwelling.
    entrance: bool,
    /// The shortest way from it to a stair or to the outside.
    far: Option<Mm>,
}

fn apart(a: [Mm; 2], b: [Mm; 2]) -> Mm {
    (a[0] - b[0]).abs() + (a[1] - b[1]).abs()
}

/// The doors of a storey with their ways to an exit.
fn nodes(storey: &StoreyPlan, ground: bool) -> Vec<Node> {
    let runs = walls::walls(storey);
    let none = vec![Vec::new(); runs.len()];
    let of = |i: usize| storey.cells.get(i);
    let mut nodes: Vec<Node> = Vec::new();
    for door in &storey.doors {
        let Some((edge, (_, at, _))) = walls::door_edge(storey, door)
            .and_then(|edge| Some((edge, walls::seat(&runs, &none, edge, door)?)))
        else {
            continue;
        };
        let (from, to) = (of(door.from), door.to.and_then(of));
        let stair = |c: Option<&Cell>| c.is_some_and(|c| c.use_ == Use::Stair);
        let exit = stair(from) || stair(to) || (door.to.is_none() && ground);
        nodes.push(Node {
            rooms: [from.map(|c| c.room), to.map(|c| c.room)],
            cells: [Some(door.from), door.to],
            at: if edge.0.vertical() {
                [edge.1, at]
            } else {
                [at, edge.1]
            },
            entrance: from.is_some_and(|f| to.is_some_and(|t| f.unit != t.unit)),
            far: exit.then_some(0),
        });
    }
    // Corridors that meet are one room; a way from one to another goes through where they meet.
    let corridor = |c: &Cell| c.use_ == Use::Corridor;
    for (i, a) in storey.cells.iter().enumerate().filter(|(_, c)| corridor(c)) {
        for (j, b) in storey.cells.iter().enumerate().skip(i + 1) {
            if a.room != b.room {
                continue;
            }
            if let Some((side, lo, hi)) = a.rect.shared_edge(&b.rect) {
                let (at, middle) = (a.rect.side(side).0, (lo + hi) / 2);
                nodes.push(Node {
                    rooms: [Some(a.room), None],
                    cells: [Some(i), Some(j)],
                    at: if side.vertical() {
                        [at, middle]
                    } else {
                        [middle, at]
                    },
                    entrance: false,
                    far: None,
                });
            }
        }
    }
    let far = shortest(
        &links(storey, &nodes),
        nodes.iter().map(|n| n.far).collect(),
    );
    for (node, far) in nodes.iter_mut().zip(far) {
        node.far = far;
    }
    nodes
}

/// The nodes that can be reached from each node through one cell or room, with their distance.
fn links(storey: &StoreyPlan, nodes: &[Node]) -> Vec<Vec<(usize, Mm)>> {
    let mut rooms: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (i, cell) in storey.cells.iter().enumerate() {
        rooms.entry(cell.room).or_default().push(i);
    }
    let mut beside: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, node) in nodes.iter().enumerate() {
        for cell in node.cells.iter().flatten() {
            beside.entry(*cell).or_default().push(i);
        }
    }
    // The cells of the room of a cell. Only the rooms with several corridors have a way around a
    // corner.
    let around = |i: usize| {
        let cell = storey.cells.get(i);
        let all = cell.and_then(|c| rooms.get(&c.room)).into_iter().flatten();
        all.copied().filter(move |j| {
            let pair = cell.zip(storey.cells.get(*j));
            i == *j
                || pair.is_some_and(|(a, b)| {
                    a.use_ != Use::Corridor || a.rect.shared_edge(&b.rect).is_some()
                })
        })
    };
    nodes
        .iter()
        .map(|node| {
            let cells = node.cells.iter().flatten().flat_map(|c| around(*c));
            cells
                .filter_map(|c| beside.get(&c))
                .flatten()
                .filter_map(|i| Some((*i, apart(node.at, nodes.get(*i)?.at))))
                .collect()
        })
        .collect()
}

/// The shortest way from each node to the nodes that have a distance already.
fn shortest(next: &[Vec<(usize, Mm)>], mut far: Vec<Option<Mm>>) -> Vec<Option<Mm>> {
    for _ in 0..next.len() {
        let mut changed = false;
        for (i, next) in next.iter().enumerate() {
            let ways = next
                .iter()
                .filter_map(|(o, way)| Some((*far.get(*o)?)? + way));
            let best = ways.min();
            if let Some(own) = far.get_mut(i)
                && best.is_some_and(|b| own.is_none_or(|f| b < f))
            {
                *own = best;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    far
}

/// The longest way from a door on a corridor to the place from which two exits can be reached in
/// two directions. Corridors around a court have no dead ends.
fn dead_end_on(storey: &StoreyPlan, ground: bool) -> Mm {
    let nodes = nodes(storey, ground);
    let exits: Vec<usize> = (0..nodes.len())
        .filter(|i| nodes.get(*i).is_some_and(|n| n.far == Some(0)))
        .collect();
    let next = links(storey, &nodes);
    let ways: Vec<Vec<Option<Mm>>> = exits
        .iter()
        .map(|e| {
            let start = (0..nodes.len()).map(|i| (i == *e).then_some(0));
            shortest(&next, start.collect())
        })
        .collect();
    let way = |e: usize, i: usize| ways.get(e).and_then(|w| w.get(i).copied().flatten());
    let corridor = |n: &Node| {
        let mut cells = n
            .cells
            .iter()
            .flatten()
            .filter_map(|i| storey.cells.get(*i));
        cells.any(|c| c.use_ == Use::Corridor)
    };
    let doors = nodes.iter().enumerate();
    doors
        .filter(|(i, n)| n.rooms[1].is_some() && corridor(n) && !exits.contains(i))
        .filter_map(|(i, _)| {
            let pairs = (0..exits.len()).flat_map(|a| (0..a).map(move |b| (a, b)));
            pairs
                .filter_map(|(a, b)| {
                    let apart = way(a, *exits.get(b)?)?;
                    Some((way(a, i)? + way(b, i)? - apart) / 2)
                })
                .min()
        })
        .max()
        .unwrap_or(0)
}

/// The longest dead end of the storeys of a building.
#[must_use]
pub fn dead_end(building: &BuildingPlan) -> Mm {
    if building.court.is_some() {
        return 0;
    }
    let storeys = building.storeys.iter().enumerate();
    storeys
        .map(|(k, s)| dead_end_on(s, k == 0))
        .max()
        .unwrap_or(0)
}

/// The ways of the rooms of a storey, by the index of a cell of each.
fn ways(storey: &StoreyPlan, ground: bool) -> Vec<(usize, Way)> {
    let nodes = nodes(storey, ground);
    let of = |i: usize| storey.cells.get(i);
    let mut out = Vec::new();
    let mut done = BTreeSet::new();
    for (i, cell) in storey.cells.iter().enumerate() {
        // People do not stay in corridors and stores; what counts is the way from the rooms.
        if cell.use_.is_common() || cell.use_ == Use::Storage || !done.insert(cell.room) {
            continue;
        }
        let corners: Vec<[Mm; 2]> = storey
            .room_cells(cell.room)
            .into_iter()
            .filter_map(of)
            .flat_map(|c| {
                let r = clear_rect(storey, c);
                [[r.x0, r.y0], [r.x1, r.y0], [r.x0, r.y1], [r.x1, r.y1]]
            })
            .collect();
        // From each corner through the door that is best for it.
        let own = || nodes.iter().filter(|n| n.rooms.contains(&Some(cell.room)));
        let way = |corner: &[Mm; 2]| {
            own()
                .filter_map(|n| Some(n.far? + apart(*corner, n.at)))
                .min()
        };
        let Some(total) = corners.iter().filter_map(way).max() else {
            continue;
        };
        // The dwelling's own door divides the way.
        let entrance = cell.unit.and_then(|unit| {
            nodes
                .iter()
                .filter(|n| {
                    n.entrance
                        && storey
                            .cells
                            .iter()
                            .any(|c| c.unit == Some(unit) && n.rooms.contains(&Some(c.room)))
                })
                .filter_map(|n| n.far)
                .min()
        });
        let way = match entrance {
            Some(outside) => Way {
                inside: Some((total - outside).max(0)),
                outside,
            },
            None => Way {
                inside: None,
                outside: total,
            },
        };
        out.push((i, way));
    }
    out
}

/// The longest way from a dwelling's door, or from a common room, to a stair or an exit.
#[must_use]
pub fn longest_way(building: &BuildingPlan) -> Mm {
    let storeys = building.storeys.iter().enumerate();
    storeys
        .flat_map(|(k, s)| ways(s, k == 0))
        .map(|(_, w)| w.outside)
        .max()
        .unwrap_or(0)
}

/// The rooms of a plan by name: how many of each, and their least and largest area.
#[must_use]
pub fn rooms(plan: &Plan) -> Vec<String> {
    let mut all: BTreeMap<String, (usize, f64, f64)> = BTreeMap::new();
    // The stair stands in the hall of a house: how much of the hall is that.
    let mut stairs: BTreeMap<String, f64> = BTreeMap::new();
    for storey in plan.buildings.iter().flat_map(|b| &b.storeys) {
        let mut seen = BTreeSet::new();
        for cell in &storey.cells {
            if matches!(cell.use_, Use::Elevator | Use::AirShaft) || !seen.insert(cell.room) {
                continue;
            }
            let cells = storey.room_cells(cell.room);
            let sum = |of: &dyn Fn(&&Cell) -> bool| {
                let parts = cells.iter().filter_map(|i| storey.cells.get(*i));
                square_meters(parts.filter(of).map(|c| clear_rect(storey, c).area()).sum())
            };
            let area = sum(&|_| true);
            let name = cell
                .name
                .trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ');
            let stair = sum(&|c| c.use_ == Use::Stair && cell.use_ != Use::Stair);
            if stair > 0.0 {
                stairs.insert(name.to_owned(), stair);
            }
            let entry = all.entry(name.to_owned()).or_insert((0, area, area));
            *entry = (entry.0 + 1, entry.1.min(area), entry.2.max(area));
        }
    }
    all.into_iter()
        .map(|(name, (count, least, most))| {
            let area = if most - least < 0.1 {
                format!("{count} x {name}: {most:.1} m²")
            } else {
                format!("{count} x {name}: {least:.1} to {most:.1} m²")
            };
            match stairs.get(&name) {
                Some(stair) => format!("{area}, with {stair:.1} m² of stair"),
                None => area,
            }
        })
        .collect()
}

/// The figures of a plan.
#[must_use]
pub fn metrics(plan: &Plan, rules: &Rules) -> Metrics {
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let mut m = Metrics {
        shape: plan.buildings.first().map_or(Shape::Bar, |b| b.shape),
        ..Metrics::default()
    };
    let mut dwellings: BTreeMap<u32, u32> = BTreeMap::new();
    let mut trade = 0.0;
    m.buildings = count(plan.buildings.len());
    m.main_rooms = count(program::main_rooms(plan));
    for building in &plan.buildings {
        m.storeys = m.storeys.max(count(building.storeys.len()));
        m.stairs += count(building.stairs_on(0));
        m.elevators += count(building.elevators.len());
        let mut bedrooms: BTreeMap<(usize, u32), u32> = BTreeMap::new();
        for (k, storey) in building.storeys.iter().enumerate() {
            m.gross_area += square_meters(storey.area());
            let mut seen = BTreeSet::new();
            let shops: BTreeSet<u32> = storey.shops().collect();
            m.shops += count(shops.len());
            for cell in &storey.cells {
                if !cell.use_.is_common() {
                    m.net_area += square_meters(clear_rect(storey, cell).area());
                }
                if cell.use_ == Use::Shop {
                    trade += square_meters(cell.rect.area());
                }
                if !matches!(cell.use_, Use::Elevator | Use::AirShaft) && seen.insert(cell.room) {
                    m.rooms += 1;
                    if let Some(unit) = cell.unit.filter(|u| !shops.contains(u)) {
                        let house = plan.brief.building_type == BuildingType::House;
                        let n = bedrooms
                            .entry((if house { 0 } else { k }, unit))
                            .or_default();
                        *n += u32::from(cell.use_ == Use::Bedroom);
                    }
                }
            }
            if plan.brief.building_type != BuildingType::House {
                let far = ways(storey, k == 0)
                    .into_iter()
                    .map(|(_, w)| w.outside + w.inside.unwrap_or(0));
                m.travel_max = m.travel_max.max(far.max().map_or(0.0, meters));
            }
        }
        if plan.brief.building_type.residential() {
            for n in bedrooms.values() {
                *dwellings.entry(*n).or_default() += 1;
            }
        }
    }
    m.units = dwellings.values().sum();
    m.efficiency = m.net_area / m.gross_area.max(1.0);
    m.mix = dwellings
        .iter()
        .map(|(bedrooms, n)| UnitShare {
            bedrooms: *bedrooms,
            share: f64::from(*n) / f64::from(m.units.max(1)),
        })
        .collect();
    let people = if plan.brief.building_type.residential() {
        dwellings.iter().map(|(b, n)| f64::from((b + 1) * n)).sum()
    } else if plan.brief.occupants > 0 {
        f64::from(plan.brief.occupants)
    } else {
        m.net_area / rules.num(load_rule(plan.brief.building_type)).max(1.0)
    };
    m.occupants = whole(people);
    if plan.brief.building_type == BuildingType::Office {
        m.desks = program::desks(plan);
    }
    m.parking_needed = whole(if plan.brief.building_type.residential() {
        f64::from(m.units) * rules.num("parking.residential.per_unit")
            + trade / rules.num("parking.office.per_area").max(1.0)
    } else {
        m.gross_area / rules.num("parking.office.per_area").max(1.0)
    });
    m
}

/// A count rounded up.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to the range of the type first"
)]
fn whole(value: f64) -> u32 {
    (value - 1e-9).ceil().clamp(0.0, 1e6) as u32
}

/// How good a plan is: each term from 0 to 1, and the weighted total.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Score {
    /// The share of the gross area that is rooms.
    pub efficiency: f64,
    /// How close the dwelling sizes are to the wish.
    pub mix: f64,
    /// How compact the rooms are.
    pub proportions: f64,
    /// The share of rooms for people that have two facades or a wide one.
    pub daylight: f64,
    /// How close the area is to the wish.
    pub area: f64,
    /// The weighted total.
    pub total: f64,
}

/// Rates a plan. Rules are not part of it: a plan that breaks one is not offered at all.
#[must_use]
pub fn score(plan: &Plan) -> Score {
    let m = &plan.metrics;
    let efficiency = ((m.efficiency - 0.6) / 0.25).clamp(0.0, 1.0);
    let mix = if plan.brief.building_type.residential() && plan.brief.units > 1 {
        let off: f64 = plan
            .brief
            .unit_mix
            .iter()
            .map(|wish| {
                let got = m.mix.iter().find(|s| s.bedrooms == wish.bedrooms);
                (wish.share - got.map_or(0.0, |s| s.share)).abs()
            })
            .sum();
        (1.0 - off / 2.0).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let (mut shapes, mut light, mut n) = (0.0, 0.0, 0.0);
    for storey in plan.buildings.iter().flat_map(|b| &b.storeys) {
        for cell in storey.cells.iter().filter(|c| c.use_.is_habitable()) {
            let r = clear_rect(storey, cell);
            let (short, long) = (r.width().min(r.depth()), r.width().max(r.depth()));
            shapes += (meters(short) / meters(long.max(1)) / 0.6).min(1.0);
            let open: Mm = Side::ALL
                .iter()
                .flat_map(|s| walls::facade(storey, cell, *s))
                .map(|(lo, hi)| hi - lo)
                .sum();
            light += (meters(open) / meters(short.max(1))).min(1.0);
            n += 1.0;
        }
    }
    let n = f64::max(n, 1.0);
    let wish = plan.brief.gross_area * f64::from(plan.brief.buildings.max(1));
    let area = if wish > 0.0 {
        (1.0 - (m.gross_area - wish).abs() / wish).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let (proportions, daylight) = (shapes / n, light / n);
    Score {
        efficiency,
        mix,
        proportions,
        daylight,
        area,
        total: 0.30 * efficiency + 0.20 * mix + 0.20 * proportions + 0.15 * daylight + 0.15 * area,
    }
}
