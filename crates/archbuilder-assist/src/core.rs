//! Building cores: the stair, the elevators and the riser, in a row of rooms beside a corridor.

use crate::brief::{BuildingType, FullBrief};
use crate::geom::{Axes, Mm, Rect, Side, mm, round_up};
use crate::plan::{DoorKind, ElevatorPlan, StairPlan, StoreyPlan, Use};
use crate::rules::Rules;
use crate::stairs::{self, StairFit};
use crate::walls::{self, At, PARTY};

/// The clearance between an elevator car and its shaft.
const CAR_CLEARANCE: Mm = 150;
/// The least lobby in front of a stair that is worth making.
const LOBBY: Mm = 1500;
/// The width of the well that brings air into a fire lobby.
const AIR: Mm = 800;
/// The width of the way to the building services beside the elevators: their doors may be neither
/// beside the flights of a stair, nor in a protected stair, nor in its lobby.
const PASSAGE: Mm = 1200;

/// The width of the doors that withstand fire.
pub const FIRE_DOOR: Mm = 1000;

/// What the height of a building asks of its stairs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Protection {
    /// The doors of the stairs withstand fire.
    pub doors: bool,
    /// There is a lobby with its own air in front of the stairs.
    pub lobby: bool,
    /// An elevator for the fire service opens to such a lobby.
    pub elevator: bool,
}

impl Protection {
    /// For a building of `storeys` storeys; a house has none.
    #[must_use]
    pub fn of(brief: &FullBrief, rules: &Rules, storeys: usize) -> Self {
        let height = mm(brief.storey_height) * Mm::try_from(storeys).unwrap_or(0);
        let above = |rule: &str| height > rules.mm(rule);
        let house = brief.building_type == BuildingType::House;
        let asked = brief.protected_stairs && storeys > 1;
        Self {
            doors: !house && (asked || above("fire.protected.height")),
            lobby: !house && (asked || above("fire.lobby.height")),
            elevator: !house && above("fire.elevator.height"),
        }
    }
}

/// The wells for the air of the fire lobbies, as openings in the floors.
pub fn air(storeys: &[StoreyPlan]) -> impl Iterator<Item = Rect> {
    storeys.first().into_iter().flat_map(|s| {
        let wells = s.cells.iter().filter(|c| c.use_ == Use::AirShaft);
        wells.map(|c| walls::clear_rect(s, c))
    })
}

/// The size of a core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Core {
    /// The stair.
    pub stair: StairFit,
    /// The number of elevators beside it.
    pub elevators: Mm,
    /// The width and depth of one elevator cell.
    pub shaft: [Mm; 2],
    /// The width and depth of the car, and the width of its door.
    pub car: [Mm; 3],
    /// Whether the doors of the stair withstand fire.
    pub protected: bool,
    /// The depth of the lobby with its own air between the corridor and the stair; 0 for none.
    pub lobby: Mm,
    /// Whether the first elevator opens to the lobby, for the fire service.
    pub fire_elevator: bool,
    /// The width of the way to the building services beside the elevators, where they are not
    /// reached from the stair or its hall.
    pub passage: Mm,
    /// Whether the stair stands in the corridor without a wall or a door between them.
    pub open: bool,
}

impl Core {
    /// A core for a storey height, with flights `width` wide and a `landing` inside the stair cell, where the
    /// stair arrives: as deep as a flight is wide, or 0 when the floor in front serves as one.
    #[must_use]
    pub fn new(brief: &FullBrief, rules: &Rules, width: Mm, landing: Mm, elevators: Mm) -> Self {
        let riser = if elevators > 0 {
            rules.mm("stair.max_riser.elevator")
        } else {
            rules.mm("stair.max_riser.no_elevator")
        };
        let stair = stairs::fit(
            mm(brief.storey_height),
            width,
            280,
            riser.max(150),
            landing,
            true,
        );
        let car = [
            rules.mm("elevator.car.width").max(1000),
            rules.mm("elevator.car.depth").max(1000),
            rules.mm("elevator.car.door").max(800),
        ];
        Self {
            stair,
            elevators,
            shaft: [
                car[0] + 2 * CAR_CLEARANCE + PARTY,
                car[1] + 2 * CAR_CLEARANCE + PARTY,
            ],
            car,
            protected: false,
            lobby: 0,
            fire_elevator: false,
            passage: 0,
            open: false,
        }
    }

    /// The same core protected against fire as a building of `storeys` storeys needs it, in a row
    /// of rooms of a `depth`. A lobby makes a row that `grows` deeper; in another one that is too
    /// shallow there is none.
    #[must_use]
    pub fn guarded(
        self,
        brief: &FullBrief,
        rules: &Rules,
        storeys: usize,
        (depth, grows): (Mm, bool),
    ) -> Self {
        let needs = Protection::of(brief, rules, storeys);
        let lobby = rules
            .mm("fire.lobby.depth")
            .max(rules.mm("fire.lobby.elevator_depth"))
            + PARTY;
        let lobby = if needs.lobby && (grows || lobby + self.stair.cell_depth <= depth) {
            lobby
        } else {
            0
        };
        let mut core = Self {
            protected: needs.doors || needs.lobby,
            lobby,
            fire_elevator: needs.elevator && lobby > 0 && self.elevators > 0,
            ..self
        };
        // The room behind the elevators begins beside the flights, so its door cannot be there.
        if core.elevators > 0 && !core.behind(depth) {
            core.passage = PASSAGE;
        }
        if core.fire_elevator {
            let area = rules.mm("fire.elevator.car_area") * 1000;
            let deep = (area + core.car[0] - 1) / core.car[0].max(1);
            let more = (round_up(deep, 50) - core.car[1]).max(0);
            core.car[1] += more;
            core.shaft[1] += more;
        }
        core
    }

    /// The same stair without elevators.
    #[must_use]
    pub fn plain(self) -> Self {
        Self {
            elevators: 0,
            fire_elevator: false,
            passage: 0,
            ..self
        }
    }

    /// The width of the core.
    #[must_use]
    pub fn width(&self) -> Mm {
        self.stair.cell_width + self.elevators * self.shaft[0] + self.passage
    }

    /// Whether the building services are reached from the widened corridor in front of the stair.
    fn behind(&self, depth: Mm) -> bool {
        self.lobby == 0 && self.foot(depth) > self.shaft[1] + 800
    }

    /// Where the elevator `i` begins, from the corridor.
    fn elevator_at(&self, i: Mm) -> Mm {
        if i == 0 && self.fire_elevator {
            self.lobby
        } else {
            0
        }
    }

    /// Adds the core's cells to a storey, from `u` = 0 on, between the corridor and the facade
    /// at `v` = `depth`. In front of the stair the corridor widens to a lobby when there is room.
    pub fn cells(
        &self,
        brief: &FullBrief,
        s: &mut StoreyPlan,
        corridor: usize,
        axes: &Axes,
        depth: Mm,
    ) {
        let t = |en, tr| brief.text(en, tr);
        let a = self.stair.cell_width;
        let foot = self.foot(depth);
        let mut front = corridor;
        if self.lobby > 0 {
            s.add(
                axes.rect([0, AIR], [0, foot]),
                Use::AirShaft,
                t("Pressurization shaft", "Basınçlandırma şaftı"),
                None,
                None,
            );
            let end = if self.fire_elevator {
                a + self.shaft[0]
            } else {
                a
            };
            front = s.add(
                axes.rect([AIR, end], [0, foot]),
                Use::FireLobby,
                t("Fire lobby", "Yangın güvenlik holü"),
                None,
                None,
            );
        } else if foot > 0 {
            let room = Some(s.room_of(corridor));
            front = s.add(
                axes.rect([0, a], [0, foot]),
                Use::Corridor,
                if self.elevators > 0 {
                    t("Lift lobby", "Asansör holü")
                } else {
                    t("Stair hall", "Merdiven holü")
                },
                None,
                room,
            );
        }
        let stair = s.add(
            axes.rect([0, a], [foot, depth]),
            Use::Stair,
            t("Stair", "Merdiven"),
            None,
            self.open.then(|| s.room_of(corridor)),
        );
        if self.protected {
            // The leaves open the way people leave: into the stair, and out of it on the ground.
            let lobby = (self.lobby > 0).then_some((corridor, front));
            for (from, to) in lobby.into_iter().chain([(front, stair)]) {
                let (from, to) = if s.elevation == 0 {
                    (to, from)
                } else {
                    (from, to)
                };
                s.door(from, to, FIRE_DOOR, DoorKind::Fire, At::Middle);
            }
        } else if !self.open {
            s.door(front, stair, 1000, DoorKind::Single, At::Middle);
        }
        for i in 0..self.elevators {
            let u = a + i * self.shaft[0];
            let v = self.elevator_at(i);
            let elevator = s.add(
                axes.rect([u, u + self.shaft[0]], [v, v + self.shaft[1]]),
                Use::Elevator,
                t("Lift", "Asansör"),
                None,
                None,
            );
            // The landing doors are openings in the shaft wall.
            let from = if v > 0 { front } else { corridor };
            s.door(from, elevator, self.car[2], DoorKind::Sliding, At::Middle);
        }
        if self.passage > 0 {
            self.services(brief, s, corridor, axes, depth);
        } else if self.elevators > 0 {
            let back = self.shaft[1];
            let services = s.add(
                axes.rect([a, self.width()], [back, depth]),
                Use::Services,
                t("Services", "Tesisat"),
                None,
                None,
            );
            // Without the way beside the elevators there is a hall in front of the stair, or its
            // landing is as deep as they are.
            let from = if self.behind(depth) { front } else { stair };
            let near = if axes.facade.upward() {
                At::Low
            } else {
                At::High
            };
            s.door(from, services, 800, DoorKind::Single, near);
        }
    }

    /// The room of the building services beside and behind the elevators, with its door to the
    /// corridor.
    fn services(
        &self,
        brief: &FullBrief,
        s: &mut StoreyPlan,
        corridor: usize,
        axes: &Axes,
        depth: Mm,
    ) {
        let name = brief.text("Services", "Tesisat");
        let a = self.stair.cell_width;
        let (first, last) = (a + self.shaft[0], a + self.elevators * self.shaft[0]);
        let (back, top) = (self.shaft[1], self.elevator_at(0) + self.shaft[1]);
        let way = s.add(
            axes.rect([last, self.width()], [0, top]),
            Use::Services,
            name,
            None,
            None,
        );
        let room = Some(s.room_of(way));
        let mut rest = vec![axes.rect([a, self.width()], [top, depth])];
        if top > back && last > first {
            rest.push(axes.rect([first, last], [back, top]));
        }
        for rect in rest {
            s.add(rect, Use::Services, name, None, room);
        }
        s.door(corridor, way, 800, DoorKind::Single, At::Middle);
    }

    /// Where the stair cell begins, from the corridor.
    fn foot(&self, depth: Mm) -> Mm {
        if self.lobby > 0 {
            return self.lobby;
        }
        let rest = depth - self.stair.cell_depth;
        if rest >= LOBBY { rest } else { 0 }
    }

    /// The stairs of all storeys for a core.
    #[must_use]
    pub fn stairs(&self, storeys: usize, axes: &Axes, depth: Mm) -> Vec<StairPlan> {
        let cell = Rect::new(0, self.foot(depth), self.stair.cell_width, depth);
        (0..storeys.saturating_sub(1))
            .map(|k| {
                let stair = self.stair.in_cell(k, cell, Side::South, true);
                let point = |[u, v]: [Mm; 2]| axes.point(u, v);
                StairPlan {
                    start: point(stair.start),
                    to: point(stair.to),
                    turn_left: stair.turn_left != axes.left_handed(),
                    ..stair
                }
            })
            .collect()
    }

    /// The elevators of a core, with their doors to the corridor.
    #[must_use]
    pub fn elevators(&self, axes: &Axes) -> Vec<ElevatorPlan> {
        (0..self.elevators)
            .map(|i| {
                let u = self.stair.cell_width + i * self.shaft[0] + self.shaft[0] / 2;
                let v = self.elevator_at(i);
                ElevatorPlan {
                    center: axes.point(u, v + self.shaft[1] / 2),
                    to: axes.point(u, v - 1000),
                    car: [self.car[0], self.car[1]],
                    door: self.car[2],
                }
            })
            .collect()
    }

    /// The riser of the building services behind the elevators.
    #[must_use]
    pub fn riser(&self, axes: &Axes) -> Option<Rect> {
        let end = if self.passage > 0 {
            self.width()
        } else {
            self.stair.cell_width + self.shaft[0]
        };
        let u = end - PARTY / 2 - 100;
        let v = self.elevator_at(0) + self.shaft[1] + PARTY / 2 + 100;
        (self.elevators > 0).then(|| axes.rect([u - 600, u], [v, v + 900]))
    }
}
