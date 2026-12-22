//! Building cores: the stair, the elevators and the riser, in the row of rooms north of a
//! corridor.

use crate::brief::FullBrief;
use crate::geom::{Mm, Rect, Side, mm};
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

    /// The width of the core.
    #[must_use]
    pub fn width(&self) -> Mm {
        self.stair.cell_width + self.elevators * self.shaft[0]
    }

    /// Adds the core's cells to a storey, from `x` on, between the corridor's edge `y0` and the
    /// facade `y1`. In front of the stair the corridor widens to a lobby when there is room.
    pub fn cells(
        &self,
        brief: &FullBrief,
        s: &mut StoreyPlan,
        corridor: usize,
        x: Mm,
        [y0, y1]: [Mm; 2],
    ) {
        let t = |en, tr| brief.text(en, tr);
        let a = x + self.stair.cell_width;
        let foot = self.foot(y0, y1);
        let mut front = corridor;
        if foot > y0 {
            let room = Some(s.room_of(corridor));
            front = s.add(
                Rect::new(x, y0, a, foot),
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
            Rect::new(x, foot, a, y1),
            Use::Stair,
            t("Stair", "Merdiven"),
            None,
            None,
        );
        s.door(front, stair, 1000, DoorKind::Single, At::Middle);
        let depth = self.shaft[1];
        for i in 0..self.elevators {
            let x = a + i * self.shaft[0];
            let elevator = s.add(
                Rect::new(x, y0, x + self.shaft[0], y0 + depth),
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
                Rect::new(a, y0 + depth, x + self.width(), y1),
                Use::Services,
                t("Services", "Tesisat"),
                None,
                None,
            );
            let from = if foot > y0 + depth + 800 {
                front
            } else {
                stair
            };
            s.door(from, services, 800, DoorKind::Single, At::Low);
        }
    }

    /// Where the stair cell begins.
    fn foot(&self, y0: Mm, y1: Mm) -> Mm {
        let rest = y1 - y0 - self.stair.cell_depth;
        if rest >= LOBBY { y0 + rest } else { y0 }
    }

    /// The stairs of all storeys for a core at `x`.
    #[must_use]
    pub fn stairs(&self, storeys: usize, x: Mm, [y0, y1]: [Mm; 2]) -> Vec<StairPlan> {
        let cell = Rect::new(x, self.foot(y0, y1), x + self.stair.cell_width, y1);
        (0..storeys.saturating_sub(1))
            .map(|k| self.stair.in_cell(k, cell, Side::South, true))
            .collect()
    }

    /// The elevators for a core at `x`, with their doors to the corridor.
    #[must_use]
    pub fn elevators(&self, x: Mm, y0: Mm) -> Vec<ElevatorPlan> {
        (0..self.elevators)
            .map(|i| {
                let x = x + self.stair.cell_width + i * self.shaft[0] + self.shaft[0] / 2;
                ElevatorPlan {
                    center: [x, y0 + self.shaft[1] / 2],
                    to: [x, y0 - 1000],
                    car: [self.car[0], self.car[1]],
                    door: self.car[2],
                }
            })
            .collect()
    }

    /// The riser of the building services behind the elevators.
    #[must_use]
    pub fn riser(&self, x: Mm, y0: Mm) -> Option<Rect> {
        let x = x + self.stair.cell_width + self.shaft[0] - PARTY / 2 - 100;
        let y = y0 + self.shaft[1] + PARTY / 2 + 100;
        (self.elevators > 0).then(|| Rect::new(x - 600, y, x, y + 900))
    }
}
