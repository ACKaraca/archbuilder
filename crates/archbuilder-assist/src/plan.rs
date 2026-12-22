//! The plan: storeys of rectangular cells that tile a footprint, with doors, stairs, elevators
//! and balconies. Everything is in integer millimetres; walls and windows are derived.

use arc_base::{Error, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::brief::{FullBrief, RoofKind, Shape, UnitShare};
use crate::error::codes;
use crate::geom::{Mm, Rect, Side};
use crate::walls::At;

/// What a cell is for.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Use {
    /// Living and dining.
    Living,
    /// Kitchen.
    Kitchen,
    /// Bedroom.
    Bedroom,
    /// Bathroom.
    Bath,
    /// Toilet, or a block of toilets.
    Wc,
    /// Hall inside a dwelling.
    Hall,
    /// Common corridor.
    Corridor,
    /// Stair well.
    Stair,
    /// Elevator well.
    Elevator,
    /// Riser of the building services.
    Services,
    /// Storage.
    Storage,
    /// Entrance hall.
    Lobby,
    /// Office for one to three people.
    Office,
    /// Open work floor, also a public service hall.
    OpenOffice,
    /// Meeting room.
    Meeting,
    /// Classroom, study room.
    Classroom,
    /// Laboratory or treatment room.
    Laboratory,
    /// Library.
    Library,
    /// Hall for gatherings, also a dining hall.
    MultiPurpose,
    /// Consulting room.
    Consulting,
    /// Waiting area.
    Waiting,
    /// Guest room or shared bedroom.
    GuestRoom,
    /// Archive.
    Archive,
    /// Technical room.
    Technical,
    /// Shop, entered from the street.
    Shop,
    /// The lobby in front of a protected stair.
    FireLobby,
    /// The well that brings air into a fire lobby.
    AirShaft,
}

impl Use {
    /// Whether people stay in the room, so that it needs a facade.
    #[must_use]
    pub fn is_habitable(self) -> bool {
        !matches!(
            self,
            Self::Kitchen
                | Self::Bath
                | Self::Wc
                | Self::Hall
                | Self::Corridor
                | Self::Stair
                | Self::Elevator
                | Self::Services
                | Self::Storage
                | Self::Archive
                | Self::Technical
                | Self::FireLobby
                | Self::AirShaft
        )
    }

    /// Whether the room is walked through to reach others, or serves all of them.
    #[must_use]
    pub fn is_common(self) -> bool {
        matches!(
            self,
            Self::Corridor
                | Self::Stair
                | Self::Elevator
                | Self::Services
                | Self::Lobby
                | Self::FireLobby
                | Self::AirShaft
        )
    }

    /// Whether the room is a well that is closed on every storey.
    #[must_use]
    pub fn is_core(self) -> bool {
        matches!(
            self,
            Self::Stair | Self::Elevator | Self::Services | Self::FireLobby | Self::AirShaft
        )
    }

    /// Whether the room has water.
    #[must_use]
    pub fn is_wet(self) -> bool {
        matches!(self, Self::Bath | Self::Wc | Self::Kitchen)
    }
}

/// A rectangle of floor with one use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Cell {
    /// The rectangle, to the middle of inner walls and to the outer face of outer walls.
    pub rect: Rect,
    /// What it is for.
    #[serde(rename = "use")]
    pub use_: Use,
    /// The name on the drawings.
    pub name: String,
    /// The room number.
    pub number: String,
    /// The dwelling or tenant; cells of different ones get a party wall between them.
    pub unit: Option<u32>,
    /// Cells of a storey with the same value are one room: no wall between them.
    pub room: u32,
}

/// How a door opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DoorKind {
    /// One leaf.
    Single,
    /// One leaf of a type that withstands fire.
    Fire,
    /// Two leaves.
    Double,
    /// Sliding leaves.
    Sliding,
    /// An opening without a leaf.
    Opening,
}

/// A door between two cells, or from a cell to the outside.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Door {
    /// The index of the cell the door is reached from.
    pub from: usize,
    /// The index of the cell it leads to; `None` is outside.
    pub to: Option<usize>,
    /// The side of `from` for a door to the outside.
    pub side: Option<Side>,
    /// The width.
    pub width: Mm,
    /// How it opens.
    pub kind: DoorKind,
    /// Where on the common edge it is.
    pub at: At,
}

/// A slab in front of the facade.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Balcony {
    /// The slab; one long side is on the facade.
    pub rect: Rect,
    /// The cell whose door leads to it.
    pub cell: usize,
    /// The side of the cell it is on.
    pub side: Side,
}

/// One storey.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct StoreyPlan {
    /// The name.
    pub name: String,
    /// The height of the floor above the ground floor.
    pub elevation: Mm,
    /// Floor to floor height.
    pub height: Mm,
    /// The cells.
    pub cells: Vec<Cell>,
    /// The doors.
    pub doors: Vec<Door>,
    /// The balconies.
    pub balconies: Vec<Balcony>,
}

/// A stair with two flights and a half landing, from `storey` to the next one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct StairPlan {
    /// The storey it starts on.
    pub storey: usize,
    /// The middle of the first riser.
    pub start: [Mm; 2],
    /// A point in the direction of the first flight.
    pub to: [Mm; 2],
    /// Whether the second flight is to the left of the first.
    pub turn_left: bool,
    /// The width of a flight.
    pub width: Mm,
    /// The tread.
    pub tread: Mm,
    /// The number of risers.
    pub risers: Mm,
}

/// An elevator that serves every storey.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ElevatorPlan {
    /// The middle of the car.
    pub center: [Mm; 2],
    /// A point in front of the door.
    pub to: [Mm; 2],
    /// The width and depth of the car.
    pub car: [Mm; 2],
    /// The width of the door.
    pub door: Mm,
}

/// One building.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BuildingPlan {
    /// The name.
    pub name: String,
    /// Where the footprint's own origin is on the site.
    pub origin: [Mm; 2],
    /// The bounding rectangle of the storeys.
    pub footprint: Rect,
    /// The storeys, ground storey first.
    pub storeys: Vec<StoreyPlan>,
    /// The stairs.
    pub stairs: Vec<StairPlan>,
    /// The elevators.
    pub elevators: Vec<ElevatorPlan>,
    /// The risers of the building services.
    pub shafts: Vec<Rect>,
    /// The form of the roof.
    pub roof: RoofKind,
    /// The form of the plan.
    pub shape: Shape,
    /// The open court inside a ring of four wings.
    pub court: Option<Rect>,
    /// The sides against the next house of a row, which have no windows.
    pub blind: Vec<Side>,
    /// The x coordinates of the grid lines.
    pub grid_x: Vec<Mm>,
    /// The y coordinates of the grid lines.
    pub grid_y: Vec<Mm>,
}

/// How much a finding weighs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Good to know.
    Info,
    /// Should be looked at.
    Warning,
    /// The plan must not be built like this.
    Error,
}

/// What a check found.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Finding {
    /// The key of the rule.
    pub rule: String,
    /// The weight.
    pub severity: Severity,
    /// The value of the plan.
    pub value: f64,
    /// The limit of the rule.
    pub limit: f64,
    /// The building.
    pub building: usize,
    /// The storey.
    pub storey: usize,
    /// The cell, when the finding is about one.
    pub cell: Option<usize>,
    /// The name and the number of its room.
    pub room: Option<String>,
    /// Whether the limit was read in its source.
    pub verified: bool,
}

/// The figures of a plan.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Metrics {
    /// Gross area of all storeys and buildings, m².
    pub gross_area: f64,
    /// Area of the rooms without corridors and cores, m².
    pub net_area: f64,
    /// Net area by gross area.
    pub efficiency: f64,
    /// Dwellings.
    pub units: u32,
    /// Shops.
    pub shops: u32,
    /// The mix of dwelling sizes reached.
    pub mix: Vec<UnitShare>,
    /// Rooms.
    pub rooms: u32,
    /// Storeys of the highest building.
    pub storeys: u32,
    /// Buildings.
    pub buildings: u32,
    /// The rooms the building is for: classrooms, guest rooms, consulting rooms, offices.
    pub main_rooms: u32,
    /// Parking spaces the rules ask for.
    pub parking_needed: u32,
    /// People the building is laid out for.
    pub occupants: u32,
    /// The longest way to a stair or an exit, m.
    pub travel_max: f64,
    /// Stairs.
    pub stairs: u32,
    /// Elevators.
    pub elevators: u32,
    /// The form of the plan of the first building.
    pub shape: Shape,
}

/// A complete design, before it is a document.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Plan {
    /// The brief it answers.
    pub brief: FullBrief,
    /// The rule set.
    pub rules: String,
    /// The seed it was made with.
    pub seed: u64,
    /// How many minutes the doors of protected stairs withstand fire.
    pub fire_door_minutes: f64,
    /// The buildings.
    pub buildings: Vec<BuildingPlan>,
    /// The border of the plot, when the first building has its place on it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plot: Option<Rect>,
    /// The figures.
    pub metrics: Metrics,
    /// What the checks found.
    pub findings: Vec<Finding>,
}

impl StoreyPlan {
    /// Adds a cell and returns its index. `room` joins it to a room; without one it is a room of
    /// its own.
    pub fn add(
        &mut self,
        rect: Rect,
        use_: Use,
        name: &str,
        unit: Option<u32>,
        room: Option<u32>,
    ) -> usize {
        let next = self.cells.iter().map(|c| c.room + 1).max().unwrap_or(0);
        self.cells.push(Cell {
            rect,
            use_,
            name: name.to_owned(),
            number: String::new(),
            unit,
            room: room.unwrap_or(next),
        });
        self.cells.len() - 1
    }

    /// The room of a cell; 0 for an index out of range.
    #[must_use]
    pub fn room_of(&self, index: usize) -> u32 {
        self.cells.get(index).map_or(0, |c| c.room)
    }

    /// Adds a door between two cells.
    pub fn door(&mut self, from: usize, to: usize, width: Mm, kind: DoorKind, at: At) {
        self.doors.push(Door {
            from,
            to: Some(to),
            side: None,
            width,
            kind,
            at,
        });
    }

    /// Adds a door to the outside.
    pub fn outer_door(&mut self, from: usize, side: Side, width: Mm, kind: DoorKind, at: At) {
        self.doors.push(Door {
            from,
            to: None,
            side: Some(side),
            width,
            kind,
            at,
        });
    }

    /// Numbers the rooms from `first`, in the order of their first cell.
    pub fn number_rooms(&mut self, first: u32) {
        let mut seen: Vec<u32> = Vec::new();
        for cell in &mut self.cells {
            let at = seen
                .iter()
                .position(|r| *r == cell.room)
                .unwrap_or_else(|| {
                    seen.push(cell.room);
                    seen.len() - 1
                });
            cell.number = (first + u32::try_from(at).unwrap_or(0)).to_string();
        }
    }

    /// The room of cell `index` as the indices of its cells.
    #[must_use]
    pub fn room_cells(&self, room: u32) -> Vec<usize> {
        self.cells
            .iter()
            .enumerate()
            .filter(|(_, c)| c.room == room)
            .map(|(i, _)| i)
            .collect()
    }

    /// The outline of the storey, counter-clockwise from its lowest left corner. Empty when the
    /// cells do not form one closed region.
    #[must_use]
    pub fn outline(&self) -> Vec<[Mm; 2]> {
        self.outlines().into_iter().next().unwrap_or_default()
    }

    /// The outline of the storey, and clockwise those of the courts inside it.
    #[must_use]
    pub fn outlines(&self) -> Vec<Vec<[Mm; 2]>> {
        outlines(&self.cells.iter().map(|c| c.rect).collect::<Vec<_>>())
    }

    /// The gross area in square millimetres.
    #[must_use]
    pub fn area(&self) -> Mm {
        self.cells.iter().map(|c| c.rect.area()).sum()
    }
}

impl BuildingPlan {
    /// Whether the way in is on the north side and no shop looks south.
    pub(crate) fn back_to_front(&self) -> bool {
        let Some(ground) = self.storeys.first() else {
            return false;
        };
        let use_of = |i: usize| ground.cells.get(i).map(|c| c.use_);
        let ways = [Use::Lobby, Use::Hall, Use::Corridor, Use::Stair];
        let main = ground
            .doors
            .iter()
            .filter(|d| d.to.is_none() && use_of(d.from).is_some_and(|u| ways.contains(&u)))
            .max_by_key(|d| d.width);
        ground.shops().next().is_none() && main.is_some_and(|d| d.side == Some(Side::North))
    }

    /// The plan moved up by `by`, away from the x axis.
    #[must_use]
    pub fn raised(mut self, by: Mm) -> Self {
        let rect = |r: &mut Rect| {
            r.y0 += by;
            r.y1 += by;
        };
        rect(&mut self.footprint);
        self.court.iter_mut().chain(&mut self.shafts).for_each(rect);
        for storey in &mut self.storeys {
            storey.cells.iter_mut().for_each(|c| rect(&mut c.rect));
            storey.balconies.iter_mut().for_each(|b| rect(&mut b.rect));
        }
        for stair in &mut self.stairs {
            stair.start[1] += by;
            stair.to[1] += by;
        }
        for elevator in &mut self.elevators {
            elevator.center[1] += by;
            elevator.to[1] += by;
        }
        self.grid_y.iter_mut().for_each(|y| *y += by);
        self
    }

    /// The plan with x and y in each other's place, so that what ran along x runs along y.
    #[must_use]
    pub fn turned(mut self) -> Self {
        let point = |[x, y]: [Mm; 2]| [y, x];
        let rect = |r: Rect| Rect::new(r.y0, r.x0, r.y1, r.x1);
        let side = |s: Side| match s {
            Side::West => Side::South,
            Side::South => Side::West,
            Side::East => Side::North,
            Side::North => Side::East,
        };
        self.footprint = rect(self.footprint);
        self.court = self.court.map(rect);
        for storey in &mut self.storeys {
            for door in &mut storey.doors {
                door.side = door.side.map(side);
            }
            for cell in &mut storey.cells {
                cell.rect = rect(cell.rect);
            }
            for balcony in &mut storey.balconies {
                balcony.rect = rect(balcony.rect);
                balcony.side = side(balcony.side);
            }
        }
        for stair in &mut self.stairs {
            stair.start = point(stair.start);
            stair.to = point(stair.to);
            stair.turn_left = !stair.turn_left;
        }
        for elevator in &mut self.elevators {
            elevator.center = point(elevator.center);
            elevator.to = point(elevator.to);
        }
        self.shafts = self.shafts.into_iter().map(rect).collect();
        std::mem::swap(&mut self.grid_x, &mut self.grid_y);
        self
    }

    /// The plan mirrored in x (`across_x`) or in y about the middle of the footprint.
    #[must_use]
    pub fn mirrored(mut self, across_x: bool) -> Self {
        let sum = if across_x {
            self.footprint.x0 + self.footprint.x1
        } else {
            self.footprint.y0 + self.footprint.y1
        };
        let axis = usize::from(!across_x);
        let point = |mut p: [Mm; 2]| {
            if let Some(c) = p.get_mut(axis) {
                *c = sum - *c;
            }
            p
        };
        let rect = |r: Rect| {
            let (a, b) = (point([r.x0, r.y0]), point([r.x1, r.y1]));
            Rect::new(a[0], a[1], b[0], b[1])
        };
        let side = |s: Side| {
            if s.vertical() == across_x {
                s.opposite()
            } else {
                s
            }
        };
        for storey in &mut self.storeys {
            for door in &mut storey.doors {
                let edge = door.side.or_else(|| {
                    let to = storey.cells.get(door.to?)?;
                    let from = storey.cells.get(door.from)?;
                    Some(from.rect.shared_edge(&to.rect)?.0)
                });
                // A place along the mirrored axis changes ends.
                if edge.is_some_and(|s| s.vertical() != across_x) {
                    door.at = match door.at {
                        At::Low => At::High,
                        At::High => At::Low,
                        At::Middle => At::Middle,
                        At::Near(c) => At::Near(sum - c),
                    };
                }
                door.side = door.side.map(side);
            }
            for cell in &mut storey.cells {
                cell.rect = rect(cell.rect);
            }
            for balcony in &mut storey.balconies {
                balcony.rect = rect(balcony.rect);
                balcony.side = side(balcony.side);
            }
        }
        for stair in &mut self.stairs {
            stair.start = point(stair.start);
            stair.to = point(stair.to);
            stair.turn_left = !stair.turn_left;
        }
        for elevator in &mut self.elevators {
            elevator.center = point(elevator.center);
            elevator.to = point(elevator.to);
        }
        for shaft in &mut self.shafts {
            *shaft = rect(*shaft);
        }
        self.court = self.court.map(rect);
        for blind in &mut self.blind {
            *blind = side(*blind);
        }
        let grid = if across_x {
            &mut self.grid_x
        } else {
            &mut self.grid_y
        };
        for line in grid.iter_mut() {
            *line = sum - *line;
        }
        grid.sort_unstable();
        self
    }
}

impl Plan {
    /// A plan drawn with the street to the south, turned so that the street is at `side`.
    #[must_use]
    pub(crate) fn facing(mut self, side: Side) -> Self {
        let turn = side.vertical();
        let flip = side.upward();
        // Where a building or its plot is after the turn, still without the mirror.
        let turned = |r: Rect| {
            if turn {
                Rect::new(r.y0, r.x0, r.y1, r.x1)
            } else {
                r
            }
        };
        let axis = usize::from(!turn);
        self.buildings = std::mem::take(&mut self.buildings)
            .into_iter()
            .map(|b| {
                let mut b = b;
                if turn {
                    let blind = std::mem::take(&mut b.blind);
                    b = b.turned();
                    b.origin.reverse();
                    // Only the sides of a neighbor, which are west and east of the street.
                    b.blind = blind
                        .into_iter()
                        .map(|s| if s.upward() { Side::North } else { Side::South })
                        .collect();
                }
                if flip {
                    let f = b.footprint;
                    let ends = [f.x0 + f.x1, f.y0 + f.y1];
                    if let (Some(at), Some(sum)) = (b.origin.get_mut(axis), ends.get(axis)) {
                        *at = -*at - sum;
                    }
                    b = b.mirrored(turn);
                }
                b
            })
            .collect();
        // The first corner of the buildings stays where it was.
        for axis in 0..2 {
            let low = |b: &BuildingPlan| {
                let first = [b.footprint.x0, b.footprint.y0];
                Some(b.origin.get(axis)? + first.get(axis)?)
            };
            let least = self.buildings.iter().filter_map(low).min().unwrap_or(0);
            for at in self
                .buildings
                .iter_mut()
                .filter_map(|b| b.origin.get_mut(axis))
            {
                *at -= least;
            }
        }
        if let (Some(plot), Some(first)) = (self.plot, self.buildings.first()) {
            let (r, f) = (turned(plot), first.footprint);
            self.plot = Some(match (flip, turn) {
                (false, _) => r,
                (true, true) => Rect::new(f.x0 + f.x1 - r.x1, r.y0, f.x0 + f.x1 - r.x0, r.y1),
                (true, false) => Rect::new(r.x0, f.y0 + f.y1 - r.y1, r.x1, f.y0 + f.y1 - r.y0),
            });
        }
        if turn {
            self.brief.site = self.brief.site.map(crate::brief::SiteBrief::turned);
            for finding in &mut self.findings {
                let other = match finding.rule.as_str() {
                    "site.width" => "site.depth",
                    "site.depth" => "site.width",
                    _ => continue,
                };
                other.clone_into(&mut finding.rule);
            }
        }
        self.brief.street = Some(side);
        self
    }
}

/// The lines around rectangles that tile one region: the outer one counter-clockwise with the
/// inside on the left, then clockwise those of the holes; only the corners. Empty for more than
/// one region.
#[must_use]
pub fn outlines(rects: &[Rect]) -> Vec<Vec<[Mm; 2]>> {
    let mut edges = outer_edges(rects);
    let mut loops = Vec::new();
    while let Some(first) = edges.iter().min().copied() {
        let mut points = vec![first.0];
        let mut at = first.1;
        edges.retain(|e| *e != first);
        while at != first.0 {
            let Some(i) = edges.iter().position(|e| e.0 == at) else {
                return Vec::new();
            };
            let edge = edges.remove(i);
            points.push(at);
            at = edge.1;
        }
        // Another region goes around counter-clockwise too.
        if !loops.is_empty() && twice_area(&points) > 0 {
            return Vec::new();
        }
        loops.push(straighten(&points));
    }
    loops
}

/// Twice the area inside a line, negative when it goes around clockwise.
fn twice_area(points: &[[Mm; 2]]) -> Mm {
    let next = points.iter().cycle().skip(1);
    let cross = |(p, q): (&[Mm; 2], &[Mm; 2])| p[0] * q[1] - q[0] * p[1];
    points.iter().zip(next).map(cross).sum()
}

/// Unit edges covered by exactly one rectangle, directed with the inside on the left.
fn outer_edges(rects: &[Rect]) -> Vec<([Mm; 2], [Mm; 2])> {
    let mut xs: Vec<Mm> = rects.iter().flat_map(|r| [r.x0, r.x1]).collect();
    let mut ys: Vec<Mm> = rects.iter().flat_map(|r| [r.y0, r.y1]).collect();
    xs.sort_unstable();
    xs.dedup();
    ys.sort_unstable();
    ys.dedup();
    let covered = |x: Mm, y: Mm| {
        rects
            .iter()
            .any(|r| r.x0 <= x && x < r.x1 && r.y0 <= y && y < r.y1)
    };
    let mut edges = Vec::new();
    for x in xs.windows(2) {
        for y in ys.windows(2) {
            let (&[x0, x1], &[y0, y1]) = (x, y) else {
                continue;
            };
            if !covered(x0, y0) {
                continue;
            }
            if !covered(x0 - 1, y0) {
                edges.push(([x0, y1], [x0, y0]));
            }
            if !covered(x1, y0) {
                edges.push(([x1, y0], [x1, y1]));
            }
            if !covered(x0, y0 - 1) {
                edges.push(([x0, y0], [x1, y0]));
            }
            if !covered(x0, y1) {
                edges.push(([x1, y1], [x0, y1]));
            }
        }
    }
    edges
}

fn straighten(points: &[[Mm; 2]]) -> Vec<[Mm; 2]> {
    let n = points.len();
    let mut out: Vec<[Mm; 2]> = Vec::with_capacity(n);
    for (i, p) in points.iter().enumerate() {
        let (Some(a), Some(b)) = (points.get((i + n - 1) % n), points.get((i + 1) % n)) else {
            continue;
        };
        if !((a[0] == p[0] && p[0] == b[0]) || (a[1] == p[1] && p[1] == b[1])) {
            out.push(*p);
        }
    }
    let start = (0..out.len())
        .min_by_key(|&i| out.get(i).copied())
        .unwrap_or(0);
    out.rotate_left(start);
    out
}

/// The rectangle around points; `None` when it has no area.
#[must_use]
pub fn bounds(points: &[[Mm; 2]]) -> Option<Rect> {
    let range = |axis: usize| {
        let values = || points.iter().filter_map(move |p| p.get(axis).copied());
        values().min().zip(values().max())
    };
    let ((x0, x1), (y0, y1)) = (range(0)?, range(1)?);
    (x0 < x1 && y0 < y1).then(|| Rect::new(x0, y0, x1, y1))
}

/// Checks the invariant of every storey: cells are real rectangles that do not overlap and form
/// one region without holes but the court; doors name existing cells that touch.
///
/// # Errors
/// `ab.assist.no_layout` with the storey and the cells.
pub fn check_tiling(building: &BuildingPlan) -> Result<()> {
    for storey in &building.storeys {
        let bad = |what: String| {
            Err(Error::new(codes::NO_LAYOUT)
                .with_detail("storey", storey.name.clone())
                .with_detail("reason", what))
        };
        for (i, a) in storey.cells.iter().enumerate() {
            if a.rect.width() <= 0 || a.rect.depth() <= 0 {
                return bad(format!("{} is empty", a.name));
            }
            if let Some(b) = storey
                .cells
                .iter()
                .skip(i + 1)
                .find(|b| a.rect.overlaps(&b.rect))
            {
                return bad(format!("{} overlaps {}", a.name, b.name));
            }
        }
        let loops = storey.outlines();
        let twice: Mm = loops.iter().map(|l| twice_area(l)).sum();
        let holes: Vec<Rect> = loops.iter().skip(1).filter_map(|l| bounds(l)).collect();
        let courts: Vec<Rect> = building.court.into_iter().collect();
        if holes != courts || twice != 2 * storey.area() || twice == 0 {
            return bad("the cells leave a gap".into());
        }
        for door in &storey.doors {
            let from = storey.cells.get(door.from);
            let touches = match door.to {
                None => door.side.is_some() && from.is_some(),
                Some(to) => from
                    .zip(storey.cells.get(to))
                    .is_some_and(|(a, b)| a.rect.shared_edge(&b.rect).is_some()),
            };
            if !touches {
                return bad(format!("door {} to {:?} has no wall", door.from, door.to));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_outline_of_an_l_has_six_corners() {
        let loops = outlines(&[Rect::new(0, 0, 10, 4), Rect::new(0, 4, 4, 10)]);
        assert_eq!(
            loops,
            vec![vec![[0, 0], [10, 0], [10, 4], [4, 4], [4, 10], [0, 10]]]
        );
        // Two pieces are refused, and a court has a line of its own.
        assert!(outlines(&[Rect::new(0, 0, 1, 1), Rect::new(5, 0, 6, 1)]).is_empty());
        let ring = [[0, 0, 9, 3], [0, 6, 9, 9], [0, 3, 3, 6], [6, 3, 9, 6]];
        let loops = outlines(&ring.map(|[a, b, c, d]| Rect::new(a, b, c, d)));
        assert_eq!(loops.len(), 2);
        assert_eq!(bounds(&loops[1]), Some(Rect::new(3, 3, 6, 6)));
    }
}
