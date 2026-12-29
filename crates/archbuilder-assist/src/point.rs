//! Point blocks for narrow plots: one or two dwellings on each floor around one stair.
//!
//! There are three of them. In a *single* the dwelling goes from the street to the garden past a
//! stair at one side. In a *through* block two such dwellings share a stair in the middle. In a
//! *front and back* block one dwelling is toward the street and one toward the garden, and the
//! stair is at a side of the building. The first two need no windows in the side walls, so they
//! also stand between neighbours.

use crate::apartment::elevators;
use crate::brief::{FullBrief, Shape};
use crate::core::{Core, FIRE_DOOR, Protection};
use crate::geom::{Axes, Mm, Rect, Side, mm, round_up};
use crate::names;
use crate::plan::{Balcony, BuildingPlan, DoorKind, ElevatorPlan, StairPlan, StoreyPlan, Use};
use crate::plot::Lot;
use crate::rules::Rules;
use crate::spine::{Bay, fill};
use crate::units::BALCONY;
use crate::walls::{At, EXTERIOR, PARTITION, PARTY};

/// The width of a hall between a wall of the core and a light one.
const HALL: Mm = 1400;
/// The depth of a landing between two walls.
const LANDING: Mm = 1700;
/// The same where one of them is an outer wall.
const LANDING_AT_FACADE: Mm = 2000;
/// How far a hall reaches between two bedrooms, so that both doors fit.
const REACH: Mm = 1250;
/// The width of the entrance, the toilet and the store beside a stair without an elevator.
const NICHE: Mm = 1500;
/// The least width of a bedroom at an outer wall, clear 2.5 m.
const BEDROOM: Mm = 2950;
/// The least clear area of a bedroom, mm².
const BEDROOM_AREA: Mm = 9_200_000;
/// The least of a wall that a door and its frame take, with the walls beside it.
const DOOR: Mm = 1150;
/// How much more an outer wall takes from a room than one of the core.
const SKEW: Mm = EXTERIOR - PARTY / 2;
/// The same in steps of the stair.
const SINGLE_SKEW: Mm = 300;
/// Grid lines run in the inner leaf of the outer walls.
const GRID: Mm = 250;

/// The kinds of point blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Single,
    Through,
    FrontAndBack,
}

/// A block that has not been drawn yet, so that many sizes can be compared.
#[derive(Debug, Clone)]
pub struct Sketch {
    kind: Kind,
    size: [Mm; 2],
    /// Bedrooms of each dwelling of a floor.
    beds: Vec<u32>,
    /// Whether the neighbour is at the side of the stair, and at the other one.
    borders: [bool; 2],
}

impl Sketch {
    /// Dwellings on a floor.
    #[must_use]
    pub fn per_floor(&self) -> u32 {
        u32::try_from(self.beds.len()).unwrap_or(1)
    }

    /// Dwellings of a floor that look to the street.
    #[must_use]
    pub fn toward_street(&self) -> u32 {
        match self.kind {
            Kind::FrontAndBack => 1,
            _ => self.per_floor(),
        }
    }

    /// The area of a floor in square millimetres.
    #[must_use]
    pub fn area(&self) -> Mm {
        self.size[0] * self.size[1]
    }

    /// Bedrooms of each dwelling of a floor.
    #[must_use]
    pub fn beds(&self) -> &[u32] {
        &self.beds
    }
}

/// The stair, and the elevator beside it.
struct Well {
    core: Core,
    /// The width of a store of the building where an elevator would be.
    store: Mm,
    /// How deep the stair is with an inner wall behind its half landing.
    deep: Mm,
}

impl Well {
    fn of(brief: &FullBrief, rules: &Rules, kind: Kind) -> Self {
        let storeys = usize::try_from(brief.storeys).unwrap_or(1);
        let width = rules.mm("stair.min_width.residential").max(1200);
        // A door that withstands fire needs a landing behind it.
        let protected = Protection::of(brief, rules, storeys).doors;
        let landing = if protected { 900 } else { 0 };
        let lifts = elevators(brief, rules).min(1);
        let core = Core {
            protected,
            ..Core::new(brief, rules, width, landing, lifts)
        };
        // Between two dwellings the kitchens need the width in front of the core.
        let store = if lifts == 0 && kind == Kind::Through {
            core.shaft[0]
        } else {
            0
        };
        Self {
            core,
            store,
            deep: core.stair.cell_depth - SKEW / 100 * 100,
        }
    }

    /// The width of the entrance beside a stair that has nothing beside it.
    fn niche(&self) -> Mm {
        if self.lift() || self.store > 0 {
            0
        } else {
            NICHE
        }
    }

    fn lift(&self) -> bool {
        self.core.elevators > 0
    }

    /// The width of the stair and of the elevator.
    fn width(&self) -> Mm {
        self.core.width() + self.store
    }

    /// The stair and the elevator from the landing on, `u` across the flights and `v` along them.
    fn cells(&self, brief: &FullBrief, s: &mut StoreyPlan, landing: usize, a: &Axes, skew: Mm) {
        let t = |en, tr| brief.text(en, tr);
        let wide = self.core.stair.cell_width + skew;
        let room = Some(s.room_of(landing));
        let stair = s.add(
            a.rect([0, wide], [0, self.deep]),
            Use::Stair,
            t("Stair", "Merdiven"),
            None,
            room.filter(|_| !self.core.protected),
        );
        if self.core.protected {
            let (from, to) = if s.elevation == 0 {
                (stair, landing)
            } else {
                (landing, stair)
            };
            s.door(from, to, FIRE_DOOR, DoorKind::Fire, At::Middle);
        }
        if self.store > 0 {
            let rect = a.rect([wide, wide + self.store], [0, self.deep]);
            let store = s.add(rect, Use::Storage, t("Store", "Ortak depo"), None, None);
            s.door(landing, store, 900, DoorKind::Single, At::Middle);
        }
        if self.lift() {
            let [w, d] = self.core.shaft;
            let lift = s.add(
                a.rect([wide, wide + w], [0, d]),
                Use::Elevator,
                t("Lift", "Asansör"),
                None,
                None,
            );
            s.door(
                landing,
                lift,
                self.core.car[2],
                DoorKind::Sliding,
                At::Middle,
            );
            s.add(
                a.rect([wide, wide + w], [d, self.deep]),
                Use::Services,
                t("Services", "Tesisat"),
                None,
                None,
            );
        }
    }

    fn stairs(&self, storeys: usize, a: &Axes, skew: Mm) -> Vec<StairPlan> {
        let wide = self.core.stair.cell_width;
        let cell = Rect::new(skew, 0, skew + wide, self.deep);
        (0..storeys.saturating_sub(1))
            .map(|k| {
                let stair = self.core.stair.in_cell(k, cell, Side::South, true);
                StairPlan {
                    start: a.point(stair.start[0], stair.start[1]),
                    to: a.point(stair.to[0], stair.to[1]),
                    turn_left: stair.turn_left != a.left_handed(),
                    ..stair
                }
            })
            .collect()
    }

    fn elevator(&self, a: &Axes, skew: Mm) -> Vec<ElevatorPlan> {
        let [w, d] = self.core.shaft;
        let u = self.core.stair.cell_width + skew + w / 2;
        let lift = ElevatorPlan {
            center: a.point(u, d / 2),
            to: a.point(u, -1000),
            car: [self.core.car[0], self.core.car[1]],
            door: self.core.car[2],
        };
        self.lift().then_some(lift).into_iter().collect()
    }

    fn riser(&self, a: &Axes, skew: Mm) -> Vec<Rect> {
        self.core.riser(&a.moved(skew)).into_iter().collect()
    }
}

/// How deep the parts of a dwelling from the street to the garden are.
#[derive(Clone, Copy)]
struct Depths {
    front: Mm,
    middle: Mm,
    back: Mm,
}

impl Depths {
    /// Shares a depth out; `back` is the least depth of the bedrooms.
    fn of(well: &Well, depth: Mm, back: Mm) -> Option<Self> {
        let middle = LANDING + well.deep;
        let bays = [
            Bay::new(Use::Living, "", 4600, 3700, 5600),
            Bay::new(Use::Bedroom, "", 3800, back, 4600),
        ];
        let widths = fill(&bays, depth - middle)?;
        Some(Self {
            front: *widths.first()?,
            middle,
            back: *widths.get(1)?,
        })
    }
}

/// The axes of a dwelling: `u` from the core to the side of the building, `v` from its facade
/// inward.
#[derive(Clone, Copy)]
pub(crate) struct Map {
    x: Mm,
    /// Whether `u` runs toward smaller x.
    west: bool,
    /// The depth of the building when `v` runs from the garden to the street.
    from_back: Option<Mm>,
}

impl Map {
    /// The axes of the building itself.
    pub(crate) const PLAIN: Self = Self {
        x: 0,
        west: false,
        from_back: None,
    };

    fn rect(&self, u: [Mm; 2], v: [Mm; 2]) -> Rect {
        let x = |u: Mm| if self.west { self.x - u } else { self.x + u };
        let y = |v: Mm| self.from_back.map_or(v, |d| d - v);
        Rect::new(x(u[0]), y(v[0]), x(u[1]), y(v[1]))
    }

    /// The end of a wall along `u` or `v` at the low or the high coordinate.
    fn end(flipped: bool, high: bool) -> At {
        if flipped == high { At::Low } else { At::High }
    }

    fn at_u(&self, high: bool) -> At {
        Self::end(self.west, high)
    }

    fn at_v(&self, high: bool) -> At {
        Self::end(self.from_back.is_some(), high)
    }

    fn facade(&self) -> Side {
        if self.from_back.is_some() {
            Side::North
        } else {
            Side::South
        }
    }
}

/// The rooms of a dwelling, one after the other.
pub(crate) struct Dwelling<'a> {
    brief: &'a FullBrief,
    pub(crate) s: &'a mut StoreyPlan,
    map: Map,
    unit: u32,
    /// The number of the next bedroom; the main one is 1.
    pub(crate) next: usize,
}

impl<'a> Dwelling<'a> {
    pub(crate) fn new(brief: &'a FullBrief, s: &'a mut StoreyPlan, map: Map, unit: u32) -> Self {
        Self {
            brief,
            s,
            map,
            unit,
            next: 1,
        }
    }

    pub(crate) fn t(&self, en: &'static str, tr: &'static str) -> &'static str {
        if self.brief.turkish { tr } else { en }
    }

    pub(crate) fn cell(
        &mut self,
        u: [Mm; 2],
        v: [Mm; 2],
        use_: Use,
        name: &str,
        room: Option<u32>,
    ) -> usize {
        let rect = self.map.rect(u, v);
        self.s.add(rect, use_, name, Some(self.unit), room)
    }

    pub(crate) fn door(&mut self, from: usize, to: usize, width: Mm, at: At) {
        self.s.door(from, to, width, DoorKind::Single, at);
    }

    /// A bedroom's name: the main bedroom, or a number.
    pub(crate) fn bedroom(&mut self, main: bool) -> String {
        if main {
            return self.t("Main bedroom", "Ebeveyn yatak odası").to_owned();
        }
        self.next += 1;
        names::numbered(self.t("Bedroom", "Yatak odası"), self.next)
    }

    fn living(&mut self, u: [Mm; 2], v: [Mm; 2]) -> usize {
        let name = self.t("Living room", "Salon");
        let cell = self.cell(u, v, Use::Living, name, None);
        if self.brief.balconies {
            let rect = self
                .map
                .rect([u[0] + 400, u[1] - 400], [v[0] - BALCONY, v[0]]);
            let side = self.map.facade();
            self.s.balconies.push(Balcony { rect, cell, side });
        }
        cell
    }

    /// Wet rooms and stores in a row along `v`, each with its door from `from`.
    fn row(&mut self, u: [Mm; 2], v: [Mm; 2], bays: &[Bay], from: usize) -> Option<()> {
        let mut at = v[0];
        for (bay, w) in bays.iter().zip(fill(bays, v[1] - v[0])?) {
            let cell = self.cell(u, [at, at + w], bay.use_, &bay.name, None);
            let (width, end) = if bay.use_ == Use::Bedroom {
                (900, self.map.at_v(false))
            } else {
                (800, At::Middle)
            };
            self.door(from, cell, width, end);
            at += w;
        }
        Some(())
    }

    /// The same along `u`.
    fn along(&mut self, u: [Mm; 2], v: [Mm; 2], bays: &[Bay], from: usize) -> Option<()> {
        let mut at = u[0];
        for (bay, w) in bays.iter().zip(fill(bays, u[1] - u[0])?) {
            let cell = self.cell([at, at + w], v, bay.use_, &bay.name, None);
            self.door(from, cell, 800, At::Middle);
            at += w;
        }
        Some(())
    }

    fn wc(&self) -> Bay {
        Bay::new(Use::Wc, "WC", 1300, 1200, 1700)
    }

    fn bath(&self) -> Bay {
        Bay::new(Use::Bath, self.t("Bathroom", "Banyo"), 2100, 1850, 3100)
    }

    fn store(&self) -> Bay {
        Bay::new(
            Use::Storage,
            self.t("Laundry", "Çamaşır odası"),
            1700,
            1300,
            3200,
        )
    }
}

/// A dwelling from the street to the garden beside a core.
struct Half {
    /// Where the rooms in front of and behind the core begin, below 0.
    from: Mm,
    /// The outer face of the side wall.
    to: Mm,
    /// Where the dwelling's door is: 0, or the start of the entrance beside the stair.
    door: Mm,
    depths: Depths,
    beds: u32,
    /// Whether the side wall may have windows.
    open: bool,
    /// How much of the kitchen on the ground storey the way in from the street takes.
    passage: Mm,
}

impl Half {
    /// The edge between the kitchen and the living room, the same on every storey.
    fn kitchen(&self) -> Mm {
        // With an entrance beside the stair the kitchen has a door of its own.
        let wide = if self.door < 0 {
            self.door + DOOR + 50
        } else {
            Mm::MIN
        };
        let least = self.from
            + if self.passage > 0 {
                self.passage + 1760
            } else {
                3000
            };
        // The hall keeps a door to the living room.
        let most = (HALL - DOOR).min(self.to - 3600);
        least.max(wide).min(most)
    }

    fn build(&self, d: &mut Dwelling<'_>, landing: usize) -> Option<()> {
        let Depths { front, middle, .. } = self.depths;
        let yb = front + middle;
        let name = d.t("Hall", "Hol");
        let hall = d.cell([0, HALL], [front, yb + REACH], Use::Hall, name, None);
        let mut entry = hall;
        if self.door < 0 {
            let room = Some(d.s.room_of(hall));
            let name = d.t("Entrance", "Antre");
            let v = [front, front + LANDING];
            entry = d.cell([self.door, 0], v, Use::Hall, name, room);
            let bays = [d.wc(), d.store()];
            d.row([self.door, 0], [front + LANDING, yb], &bays, hall)?;
        }
        d.door(landing, entry, 1000, At::Middle);

        let k = self.kitchen();
        let living = d.living([k, self.to], [0, front]);
        let ground = d.s.elevation == 0;
        let start = self.from + if ground { self.passage } else { 0 };
        let name = d.t("Kitchen", "Mutfak");
        let kitchen = d.cell([start, k], [0, front], Use::Kitchen, name, None);
        d.door(hall, living, 900, At::Middle);
        if self.door < 0 {
            d.door(entry, kitchen, 900, At::Middle);
        } else {
            let at = d.map.at_v(true);
            d.s.door(living, kitchen, 1500, DoorKind::Opening, at);
        }
        let garden = self.bedrooms(d, hall);
        self.beside(d, hall, living, garden)
    }

    /// The two rooms toward the garden: behind the core, and beside it. One of them goes on behind
    /// the end of the hall. Returns the one beside the core.
    fn bedrooms(&self, d: &mut Dwelling<'_>, hall: usize) -> usize {
        let Depths {
            front,
            middle,
            back,
        } = self.depths;
        let (yb, depth) = (front + middle, front + middle + back);
        let end = yb + REACH;
        let behind_core = -self.from >= BEDROOM;
        // Each room as its larger and its smaller part.
        let (inner, outer): (Parts, Parts) = if !behind_core {
            (
                [
                    Some(([self.from, HALL], [end, depth])),
                    Some(([self.from, 0], [yb, end])),
                ],
                [Some(([HALL, self.to], [yb, depth])), None],
            )
        } else if self.to - HALL >= BEDROOM {
            (
                [Some(([self.from, 0], [yb, depth])), None],
                [
                    Some(([HALL, self.to], [yb, depth])),
                    Some(([0, HALL], [end, depth])),
                ],
            )
        } else {
            (
                [Some(([self.from, 0], [yb, depth])), None],
                [
                    Some(([0, self.to], [end, depth])),
                    Some(([HALL, self.to], [yb, end])),
                ],
            )
        };
        let area = |parts: &Parts| -> Mm {
            let of = |(u, v): &Part| (u[1] - u[0]) * (v[1] - v[0]);
            parts.iter().flatten().map(of).sum()
        };
        let main = area(&inner) > area(&outer);
        let mut cells = [0, 0];
        for ((parts, main), cell) in [(inner, main), (outer, !main)].iter().zip(&mut cells) {
            let name = d.bedroom(*main);
            let mut room = None;
            for (u, v) in parts.iter().flatten() {
                let part = d.cell(*u, *v, Use::Bedroom, &name, room);
                // The door is beside the end of the hall.
                if v[0] == yb {
                    *cell = part;
                }
                room = Some(d.s.room_of(part));
            }
            d.door(hall, *cell, 900, At::Middle);
        }
        cells[1]
    }

    /// The rooms along the hall, toward the side of the building.
    fn beside(&self, d: &mut Dwelling<'_>, hall: usize, living: usize, room: usize) -> Option<()> {
        /// How deep the wet rooms are where another row stands behind them.
        const INNER: Mm = 2300;
        let front = self.depths.front;
        let yb = front + self.depths.middle;
        let wide = self.to - HALL;
        let mut bays = vec![d.bath()];
        if self.door == 0 {
            bays.insert(0, d.wc());
        }
        if self.beds > 2 {
            if !self.open || wide < BEDROOM {
                return None;
            }
            let clear = wide - PARTITION / 2 - EXTERIOR;
            let least = round_up(BEDROOM_AREA / clear + PARTITION, 50).max(2700);
            let name = d.bedroom(false);
            bays.push(Bay::new(Use::Bedroom, &name, least + 200, least, 4400));
            if fill(&bays, yb - front).is_none() {
                bays.remove(0);
            }
            return d.row([HALL, self.to], [front, yb], &bays, hall);
        }
        bays.push(d.store());
        if wide <= INNER + 1300 {
            return d.row([HALL, self.to], [front, yb], &bays, hall);
        }
        // What is far from the hall belongs to the rooms in front of it and behind it.
        d.row([HALL, HALL + INNER], [front, yb], &bays, hall)?;
        let far = [HALL + INNER, self.to];
        let name = d.t("En suite", "E. banyosu");
        let suite = d.cell(far, [yb - INNER, yb], Use::Bath, name, None);
        d.door(room, suite, 800, At::Middle);
        let name = d.t("Pantry", "Kiler");
        let store = d.cell(far, [front, yb - INNER], Use::Storage, name, None);
        d.door(living, store, 800, At::Middle);
        Some(())
    }
}

/// A rectangle by its intervals along `u` and along `v`.
type Part = ([Mm; 2], [Mm; 2]);
/// A room of one or two rectangles.
type Parts = [Option<Part>; 2];

/// A dwelling along the street or the garden, with the stair at a side of the building.
struct Flat {
    width: Mm,
    /// The depth of the rooms at the facade.
    row: Mm,
    /// Where the other dwelling begins, beside the core.
    half: Mm,
    /// Where the core ends.
    core: Mm,
    beds: u32,
    /// The depth of the entrance, the toilet and the store beside a stair without an elevator.
    niche: Mm,
}

/// The depth of the hall of a [`Flat`].
const FLAT_HALL: Mm = 1500;

impl Flat {
    fn build(&self, d: &mut Dwelling<'_>, landing: usize) -> Option<()> {
        let (w, row) = (self.width, self.row);
        let back = row + FLAT_HALL;
        // The room at the far end, beside the hall: a bedroom, or the kitchen of a small dwelling.
        let small = self.beds < 2;
        let end = if small {
            (w - self.core - 2100).clamp(2200, 2700)
        } else {
            let area = BEDROOM_AREA / (self.half - row - PARTITION) + EXTERIOR + PARTITION;
            (3000 + (w - 11_000) / 6).clamp(round_up(area, 50), 3600)
        };
        let to = w - end;
        let name = d.t("Hall", "Hol");
        let hall = d.cell([0, to], [row, back], Use::Hall, name, None);
        let mut entry = hall;
        if self.niche > 0 {
            let v = [back, back + self.niche];
            let room = Some(d.s.room_of(hall));
            let name = d.t("Entrance", "Antre");
            entry = d.cell([0, LANDING_AT_FACADE], v, Use::Hall, name, room);
            let bays = [d.wc(), d.store()];
            d.along([LANDING_AT_FACADE, self.core], v, &bays, hall)?;
        }
        d.door(landing, entry, 1000, At::Middle);

        // At the facade; the hall keeps a door to the last room.
        let corner = end + DOOR;
        let kitchen = Bay::new(Use::Kitchen, d.t("Kitchen", "Mutfak"), 2900, 2400, 3500);
        let living = Bay::new(Use::Living, d.t("Living room", "Salon"), 4800, 4200, 6200);
        let main = d.bedroom(true);
        let main = Bay::new(Use::Bedroom, &main, corner + 100, corner, 4900.max(corner));
        let mut bays = vec![living, main];
        if !small {
            bays.insert(0, kitchen);
        }
        for _ in 2..self.beds {
            let name = d.bedroom(false);
            bays.insert(2, Bay::new(Use::Bedroom, &name, 3000, 2900, 3500));
        }
        let widths = fill(&bays, w)?;
        let mut u = 0;
        for (bay, width) in bays.iter().zip(widths) {
            let span = [u, u + width];
            u += width;
            let (cell, at) = if bay.use_ == Use::Living {
                (d.living(span, [0, row]), At::Middle)
            } else {
                let cell = d.cell(span, [0, row], bay.use_, &bay.name, None);
                (cell, d.map.at_u(false))
            };
            d.door(hall, cell, 900, at);
        }
        let (use_, name) = if small {
            (Use::Kitchen, d.t("Kitchen", "Mutfak").to_owned())
        } else {
            (Use::Bedroom, d.bedroom(false))
        };
        let cell = d.cell([to, w], [row, self.half], use_, &name, None);
        d.door(hall, cell, 900, At::Middle);

        // Between the core and that room.
        let rooms = [d.wc(), d.bath(), d.store()];
        let sets: [&[Bay]; 3] = if self.niche > 0 {
            [&rooms[1..], &rooms[1..2], &[]]
        } else {
            [&rooms, &rooms[..2], &rooms[1..2]]
        };
        let v = [back, self.half];
        let bays = sets
            .into_iter()
            .find(|set| fill(set, to - self.core).is_some())?;
        d.along([self.core, to], v, bays, hall)
    }
}

impl Sketch {
    /// Every block that suits a lot, for each number of bedrooms in `beds`; the sizes that are
    /// best without a limit first.
    #[must_use]
    pub fn all(brief: &FullBrief, rules: &Rules, lot: &Lot, beds: &[[u32; 2]]) -> Vec<Self> {
        let sides: &[[bool; 2]] = match lot.borders {
            0 => &[[false, false]],
            1 => &[[false, true], [true, false]],
            _ => &[[true, true]],
        };
        let mut out = Vec::new();
        for &[a, b] in beds {
            let (least, n) = (a.min(b), a.max(b));
            if least == 0 || n > 3 {
                continue;
            }
            for &borders in sides {
                for kind in [Kind::FrontAndBack, Kind::Through, Kind::Single] {
                    // The rooms along the sides have no other windows.
                    if match kind {
                        Kind::FrontAndBack => lot.borders > 0,
                        Kind::Single => least < 2 || n > 2 && borders[1] || a != b,
                        Kind::Through => least < 2 || borders[0] && a > 2 || borders[1] && b > 2,
                    } {
                        continue;
                    }
                    let well = Well::of(brief, rules, kind);
                    let dwellings = if kind == Kind::Single {
                        vec![a]
                    } else {
                        vec![a, b]
                    };
                    let (widths, depths) = Self::ranges(&well, kind, n);
                    for w in lot.widths(widths) {
                        for d in Lot::sizes(lot.depth, depths) {
                            out.push(Self {
                                kind,
                                size: [w, d],
                                beds: dwellings.clone(),
                                borders,
                            });
                        }
                    }
                }
            }
        }
        out
    }

    /// The least, the best and the largest width and depth of a kind of block.
    fn ranges(well: &Well, kind: Kind, beds: u32) -> ([Mm; 3], [Mm; 3]) {
        let core = well.width();
        let along = LANDING + well.deep;
        let beside = LANDING_AT_FACADE + well.deep;
        let three = beds > 2;
        match kind {
            Kind::Single => {
                let from = core + well.niche() + SINGLE_SKEW + HALL;
                let widths = if three {
                    [from + BEDROOM, from + 3500, from + 4600]
                } else {
                    [from + 1950, from + 3000, from + 5200]
                };
                (widths, [along + 7000, along + 8400, along + 9600])
            }
            Kind::Through => {
                let least = core + 2 * (HALL + BEDROOM);
                let widths = [least, least + 1000, least + 4000];
                (widths, [along + 7850, along + 8800, along + 9800])
            }
            Kind::FrontAndBack => {
                let widths = match beds {
                    0 | 1 => [beside + 4050, beside + 4800, beside + 5600],
                    2 => [beside + 4850, beside + 6600, beside + 8700],
                    _ => [beside + 7600, beside + 9000, beside + 11_000],
                };
                let band = 2 * FLAT_HALL + well.width() + well.niche();
                (widths, [band + 6900, band + 8500, band + 10_000])
            }
        }
    }

    /// Draws the block; `None` when its rooms do not fit.
    #[must_use]
    pub fn build(&self, brief: &FullBrief, rules: &Rules) -> Option<BuildingPlan> {
        let well = Well::of(brief, rules, self.kind);
        let count = usize::try_from(brief.storeys).unwrap_or(1);
        let height = mm(brief.storey_height);
        let mut storeys = Vec::new();
        for k in 0..count {
            let mut s = StoreyPlan {
                name: names::storey(brief, k),
                elevation: height * Mm::try_from(k).unwrap_or(0),
                height,
                ..StoreyPlan::default()
            };
            let first = self.per_floor() * u32::try_from(k).unwrap_or(0);
            match self.kind {
                Kind::Single => self.single(brief, &well, &mut s, first)?,
                Kind::Through => self.through(brief, &well, &mut s, first)?,
                Kind::FrontAndBack => self.front_and_back(brief, &well, &mut s, first)?,
            }
            s.number_rooms(100 * u32::try_from(k + 1).unwrap_or(1) + 1);
            storeys.push(s);
        }
        let (axes, skew) = self.well_axes(&well)?;
        let [w, d] = self.size;
        let (u0, u1) = (axes.point(0, 0), axes.point(well.width() + skew, well.deep));
        let lines = |axis: usize, end: Mm| {
            let mut lines = vec![GRID, u0[axis], u1[axis], end - GRID];
            lines.sort_unstable();
            lines.dedup_by(|b, a| *b - *a < 1000);
            lines
        };
        let mut blind = Vec::new();
        for (side, border) in [Side::West, Side::East].into_iter().zip(self.borders) {
            blind.extend(border.then_some(side));
        }
        Some(BuildingPlan {
            name: brief.name.clone(),
            origin: [0, 0],
            turn: 0,
            footprint: Rect::new(0, 0, w, d),
            stairs: well.stairs(count, &axes, skew),
            elevators: well.elevator(&axes, skew),
            shafts: well.riser(&axes, skew),
            storeys,
            roof: brief.roof,
            shape: Shape::Bar,
            court: None,
            blind,
            grid_x: lines(0, w),
            grid_y: lines(1, d),
        })
    }

    /// The axes of the stair and the elevator, and how much of the stair an outer wall takes.
    fn well_axes(&self, well: &Well) -> Option<(Axes, Mm)> {
        let [w, d] = self.size;
        Some(match self.kind {
            Kind::FrontAndBack => {
                let (row, niche) = Self::rows(well, d)?;
                let axes = Axes {
                    at: [LANDING_AT_FACADE, row + FLAT_HALL + niche],
                    along: Side::North,
                    facade: Side::East,
                };
                (axes, 0)
            }
            kind => {
                let depths = self.depths(well)?;
                let single = kind == Kind::Single;
                let x = if single { 0 } else { (w - well.width()) / 2 };
                let axes = Axes {
                    at: [x, depths.front + LANDING],
                    along: Side::East,
                    facade: Side::North,
                };
                (axes, if single { SINGLE_SKEW } else { 0 })
            }
        })
    }

    /// The depth of the rooms at the facades of a block with a front and a back, and that of the
    /// niche beside its stair.
    fn rows(well: &Well, depth: Mm) -> Option<(Mm, Mm)> {
        let niche = well.niche();
        let row = (depth - 2 * FLAT_HALL - well.width() - niche) / 2;
        (3300..=5600).contains(&row).then_some((row, niche))
    }

    fn depths(&self, well: &Well) -> Option<Depths> {
        let from = well.width() + SINGLE_SKEW + well.niche();
        let wide = self.kind == Kind::Single && self.size[0] - from >= HALL + BEDROOM;
        // Behind the end of the hall a bedroom has to be wide enough.
        let back = if wide { 3300 } else { REACH + 2900 };
        Depths::of(well, self.size[1], back)
    }

    /// The landing; on the ground storey the building is entered here.
    fn landing(brief: &FullBrief, s: &mut StoreyPlan, rect: Rect, way_in: Option<Rect>) -> usize {
        let name = brief.text("Stair hall", "Merdiven holü");
        let landing = s.add(rect, Use::Corridor, name, None, None);
        let ground = s.elevation == 0;
        match way_in {
            _ if !ground => {}
            None => s.outer_door(landing, Side::West, 1200, DoorKind::Single, At::Middle),
            Some(rect) => {
                let name = brief.text("Entrance hall", "Bina girişi");
                let room = Some(s.room_of(landing));
                let way = s.add(rect, Use::Corridor, name, None, room);
                s.outer_door(way, Side::South, 1200, DoorKind::Single, At::Middle);
            }
        }
        landing
    }

    fn single(&self, brief: &FullBrief, well: &Well, s: &mut StoreyPlan, unit: u32) -> Option<()> {
        let depths = self.depths(well)?;
        let (axes, skew) = self.well_axes(well)?;
        let core = well.width() + skew;
        let front = depths.front;
        // Between neighbours the way in is from the street.
        let passage = if self.borders[0] {
            LANDING_AT_FACADE
        } else {
            0
        };
        let way_in = (passage > 0).then(|| Rect::new(0, 0, passage, front));
        let rect = Rect::new(0, front, core, front + LANDING);
        let landing = Self::landing(brief, s, rect, way_in);
        well.cells(brief, s, landing, &axes, skew);
        let door = -well.niche();
        let x = core - door;
        let half = Half {
            from: -x,
            to: self.size[0] - x,
            door,
            depths,
            beds: *self.beds.first()?,
            open: !self.borders[1],
            passage,
        };
        let map = Map {
            x,
            west: false,
            from_back: None,
        };
        half.build(&mut Dwelling::new(brief, s, map, unit), landing)
    }

    fn through(
        &self,
        brief: &FullBrief,
        well: &Well,
        s: &mut StoreyPlan,
        first: u32,
    ) -> Option<()> {
        let depths = self.depths(well)?;
        let (axes, _) = self.well_axes(well)?;
        let (w, core, front) = (self.size[0], well.width(), depths.front);
        let x = axes.at[0];
        let middle = x + core / 2;
        let way_in = Rect::new(middle - LANDING / 2, 0, middle + LANDING / 2, front);
        let rect = Rect::new(x, front, x + core, front + LANDING);
        let landing = Self::landing(brief, s, rect, Some(way_in));
        well.cells(brief, s, landing, &axes, 0);
        for (i, (beds, border)) in (0..).zip(self.beds.iter().zip(self.borders)) {
            let west = i == 0;
            let edge = if west { x } else { x + core };
            let half = Half {
                from: -core / 2,
                to: if west { edge } else { w - edge },
                door: 0,
                depths,
                beds: *beds,
                open: !border,
                passage: LANDING / 2,
            };
            let map = Map {
                x: edge,
                west,
                from_back: None,
            };
            half.build(&mut Dwelling::new(brief, s, map, first + i), landing)?;
        }
        Some(())
    }

    fn front_and_back(
        &self,
        brief: &FullBrief,
        well: &Well,
        s: &mut StoreyPlan,
        first: u32,
    ) -> Option<()> {
        let [w, d] = self.size;
        let (row, niche) = Self::rows(well, d)?;
        let (axes, _) = self.well_axes(well)?;
        let y = axes.at[1];
        let rect = Rect::new(0, y, LANDING_AT_FACADE, y + well.width());
        let landing = Self::landing(brief, s, rect, None);
        well.cells(brief, s, landing, &axes, 0);
        for (i, beds) in (0..).zip(&self.beds) {
            let front = i == 0;
            let flat = Flat {
                width: w,
                row,
                half: if front { d / 2 } else { d - d / 2 },
                core: LANDING_AT_FACADE + well.deep,
                beds: *beds,
                niche: if front { niche } else { 0 },
            };
            let map = Map {
                x: 0,
                west: false,
                from_back: (!front).then_some(d),
            };
            flat.build(&mut Dwelling::new(brief, s, map, first + i), landing)?;
        }
        Some(())
    }
}
