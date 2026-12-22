//! Building cores: the stair, the elevators and the riser, in a row of rooms beside a corridor.

use crate::brief::FullBrief;
use crate::geom::{Axes, Mm, Rect, Side, mm};
use crate::plan::{DoorKind, ElevatorPlan, StairPlan, StoreyPlan, Use};
use crate::rules::Rules;
use crate::stairs::{self, StairFit};
use crate::walls::{At, PARTY};

/// The clearance between an elevator car and its shaft.
const CAR_CLEARANCE: Mm = 150;
/// The least lobby in front of a stair that is worth making.
const LOBBY: Mm = 1500;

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
}

impl Core {
    /// A core for a storey height, with flights `width` wide and a landing inside the stair cell.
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
        }
    }

    /// The same stair without elevators.
    #[must_use]
    pub fn plain(self) -> Self {
        Self {
            elevators: 0,
            ..self
        }
    }

    /// The width of the core.
    #[must_use]
    pub fn width(&self) -> Mm {
        self.stair.cell_width + self.elevators * self.shaft[0]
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
        if foot > 0 {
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
            None,
        );
        s.door(front, stair, 1000, DoorKind::Single, At::Middle);
        let back = self.shaft[1];
        for i in 0..self.elevators {
            let u = a + i * self.shaft[0];
            let elevator = s.add(
                axes.rect([u, u + self.shaft[0]], [0, back]),
                Use::Elevator,
                t("Lift", "Asansör"),
                None,
                None,
            );
            // The landing doors are openings in the shaft wall.
            s.door(
                corridor,
                elevator,
                self.car[2],
                DoorKind::Sliding,
                At::Middle,
            );
        }
        if self.elevators > 0 {
            let services = s.add(
                axes.rect([a, self.width()], [back, depth]),
                Use::Services,
                t("Services", "Tesisat"),
                None,
                None,
            );
            let from = if foot > back + 800 { front } else { stair };
            let near = if axes.facade.upward() {
                At::Low
            } else {
                At::High
            };
            s.door(from, services, 800, DoorKind::Single, near);
        }
    }

    /// Where the stair cell begins, from the corridor.
    fn foot(&self, depth: Mm) -> Mm {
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
                ElevatorPlan {
                    center: axes.point(u, self.shaft[1] / 2),
                    to: axes.point(u, -1000),
                    car: [self.car[0], self.car[1]],
                    door: self.car[2],
                }
            })
            .collect()
    }

    /// The riser of the building services behind the elevators.
    #[must_use]
    pub fn riser(&self, axes: &Axes) -> Option<Rect> {
        let u = self.stair.cell_width + self.shaft[0] - PARTY / 2 - 100;
        let v = self.shaft[1] + PARTY / 2 + 100;
        (self.elevators > 0).then(|| axes.rect([u - 600, u], [v, v + 900]))
    }
}
