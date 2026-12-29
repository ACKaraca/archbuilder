//! A narrow house of two or more storeys, also between two neighbours: rooms to the street and
//! to the garden, and the stair with the bathrooms between them. No room needs a window in a side
//! wall.

use crate::brief::{FullBrief, Shape};
use crate::geom::{Mm, Rect, Side, mm, round_up};
use crate::names;
use crate::plan::{BuildingPlan, DoorKind, StoreyPlan, Use};
use crate::plot::Lot;
use crate::point::{Dwelling, Map};
use crate::rules::Rules;
use crate::spine::{Bay, fill};
use crate::stairs::{self, StairFit};
use crate::walls::{At, EXTERIOR, PARTITION};

/// The stair begins this far from the outer face of the side wall.
const SKEW: Mm = 300;
/// The depth of the hall in front of the stair.
const HALL: Mm = 1300;
/// The width of the passage beside the stair.
const PASSAGE: Mm = 1300;
/// The width of the entrance.
const ENTRANCE: Mm = 1700;
/// The least of a wall that a door takes, with the walls beside it.
const DOOR: Mm = 1150;
/// The width of the bathroom at the street of a very narrow house.
const FRONT_BATH: Mm = 1950;
/// The least width of a bedroom at an outer wall, clear 2.5 m.
const BEDROOM: Mm = 2950;
/// The least clear area of a bedroom, mm².
const BEDROOM_AREA: Mm = 9_200_000;
/// The least clear area of a bathroom, mm².
const BATH_AREA: Mm = 3_050_000;
/// From this width on there are two bedrooms side by side.
const TWO_ROOMS: Mm = 2 * BEDROOM;
/// From this width on the garden side takes two bedrooms.
const TWO_BEHIND: Mm = 6900;
/// How far the passage reaches between them.
const REACH: Mm = 1250;
/// From this width on there is a room beside the kitchen.
const THREE_ROOMS: Mm = 7700;
/// The least width of a bathroom beside the passage.
const WET: Mm = 1950;
/// Where the walls of a room take their part of its width or depth.
const WALLS: Mm = EXTERIOR + PARTITION / 2;
/// A good width and depth.
const BEST: [Mm; 2] = [6600, 13_000];
/// Grid lines run in the inner leaf of the outer walls.
const GRID: Mm = 250;

/// A house that has not been drawn yet.
#[derive(Debug, Clone)]
pub struct Sketch {
    size: [Mm; 2],
    /// Whether the neighbour is at the side of the stair, and at the other one.
    borders: [bool; 2],
}

/// The edges of the rooms.
struct Frame {
    width: Mm,
    fit: StairFit,
    /// The end of the stair across the house.
    stair: Mm,
    /// The end of the passage.
    way: Mm,
    /// Depths: the street rooms, the hall, the stair, the garden rooms.
    y: [Mm; 5],
}

impl Sketch {
    /// The area of a storey in square millimetres.
    #[must_use]
    pub fn area(&self) -> Mm {
        self.size[0] * self.size[1]
    }

    /// How far the size is from a good one.
    #[must_use]
    pub fn off(&self) -> Mm {
        ((self.size[0] - BEST[0]).abs() + (self.size[1] - BEST[1]).abs()) / 100
    }

    /// The houses for a lot.
    #[must_use]
    pub fn all(lot: &Lot) -> Vec<Self> {
        let mut out = Vec::new();
        for w in lot.widths([5500, BEST[0], 9500]) {
            for d in Lot::sizes(lot.depth, [11_600, BEST[1], 14_400]) {
                out.push(Self {
                    size: [w, d],
                    borders: [lot.borders > 0, lot.borders > 1],
                });
            }
        }
        out
    }

    fn frame(&self, brief: &FullBrief, rules: &Rules) -> Option<Frame> {
        let [width, depth] = self.size;
        let flight = rules.mm("stair.min_width.dwelling").max(1000);
        let riser = rules.mm("stair.max_riser.no_elevator").max(150);
        let tread = rules.mm("stair.min_tread").max(270);
        let fit = stairs::fit(mm(brief.storey_height), flight, tread, riser, 0, false);
        let run = (fit.risers / 2 - 1) * fit.tread;
        let deep = round_up(fit.foot + run + flight + PARTITION, 50);
        // The smaller bedroom at the street.
        let clear = if width < TWO_ROOMS {
            width - FRONT_BATH - WALLS
        } else {
            width / 2 / 50 * 50 - WALLS
        };
        let least = round_up(BEDROOM_AREA / clear.max(1) + WALLS, 50).max(3200);
        let bays = [
            Bay::new(Use::Kitchen, "", 3800, least, 4800),
            Bay::new(Use::Living, "", 4500, 3500, 5600),
        ];
        let rows = fill(&bays, depth - HALL - deep)?;
        let front = *rows.first()?;
        let stair = SKEW + fit.cell_width;
        Some(Frame {
            width,
            fit,
            stair,
            way: stair + PASSAGE,
            y: [0, front, front + HALL, front + HALL + deep, depth],
        })
    }

    /// Draws the house; `None` when its rooms do not fit.
    #[must_use]
    pub fn build(&self, brief: &FullBrief, rules: &Rules) -> Option<BuildingPlan> {
        let count = usize::try_from(brief.storeys).unwrap_or(2);
        if count < 2 {
            return None;
        }
        let f = self.frame(brief, rules)?;
        let height = mm(brief.storey_height);
        let mut left = usize::try_from(brief.bedrooms).unwrap_or(3);
        let mut beds = vec![0];
        for k in 1..count {
            let share = left.div_ceil(count - k).min(f.bedrooms());
            beds.push(share);
            left -= share;
        }
        if left > usize::from(f.width >= THREE_ROOMS) {
            return None;
        }
        let mut storeys = Vec::new();
        let mut next = 0;
        for (k, beds) in beds.into_iter().enumerate() {
            let mut s = StoreyPlan {
                name: names::storey(brief, k),
                elevation: height * Mm::try_from(k).unwrap_or(0),
                height,
                ..StoreyPlan::default()
            };
            let mut d = Dwelling::new(brief, &mut s, Map::PLAIN, 0);
            if k == 0 {
                f.ground(&mut d, left > 0)?;
            } else {
                d.next = next.max(1);
                f.upper(&mut d, beds, next == 0)?;
                next += beds;
            }
            s.number_rooms(100 * u32::try_from(k + 1).unwrap_or(1) + 1);
            storeys.push(s);
        }
        let cell = Rect::new(SKEW, f.y[2], f.stair, f.y[3]);
        let mut blind = Vec::new();
        for (side, border) in [Side::West, Side::East].into_iter().zip(self.borders) {
            blind.extend(border.then_some(side));
        }
        let [width, depth] = self.size;
        Some(BuildingPlan {
            name: brief.name.clone(),
            origin: [0, 0],
            turn: 0,
            footprint: Rect::new(0, 0, width, depth),
            stairs: (0..count - 1)
                .map(|k| f.fit.in_cell(k, cell, Side::South, true))
                .collect(),
            storeys,
            elevators: Vec::new(),
            shafts: Vec::new(),
            roof: brief.roof,
            shape: Shape::Bar,
            court: None,
            blind,
            grid_x: vec![GRID, f.way, width - GRID],
            grid_y: vec![GRID, f.y[1], f.y[3], depth - GRID],
        })
    }
}

impl Frame {
    /// How many bedrooms an upper storey takes.
    fn bedrooms(&self) -> usize {
        let front = if self.width < TWO_ROOMS { 1 } else { 2 };
        front + if self.two_behind() { 2 } else { 1 }
    }

    fn two_behind(&self) -> bool {
        self.width >= TWO_BEHIND && self.y[4] - self.y[3] >= REACH + 2900
    }

    /// The end of the hall when the last room at the street begins at `split`.
    fn hall_end(&self, split: Mm) -> Mm {
        let end = (split + DOOR).max(self.way);
        if self.width - end < 1200 {
            self.width
        } else {
            end
        }
    }

    /// The hall, the stair and the passage as one room, and what is left beside the hall as a
    /// part of `corner`. Returns the hall and the passage.
    fn hall(&self, d: &mut Dwelling<'_>, end: Mm, corner: usize) -> [usize; 2] {
        let [_, y1, y2, y3, _] = self.y;
        let name = d.t("Hall", "Hol");
        let hall = d.cell([0, end], [y1, y2], Use::Hall, name, None);
        let room = Some(d.s.room_of(hall));
        let stair = d.t("Stair", "Merdiven");
        d.cell([0, self.stair], [y2, y3], Use::Stair, stair, room);
        let passage = d.cell([self.stair, self.way], [y2, y3], Use::Hall, name, room);
        if let (true, Some(cell)) = (end < self.width, d.s.cells.get(corner).cloned()) {
            let u = [end, self.width];
            d.cell(u, [y1, y2], cell.use_, &cell.name, Some(cell.room));
        }
        [hall, passage]
    }

    fn ground(&self, d: &mut Dwelling<'_>, guest: bool) -> Option<()> {
        let [_, y1, y2, y3, y4] = self.y;
        let w = self.width;
        let v = [0, y1];
        let name = d.t("Entrance", "Antre");
        let entrance = d.cell([0, ENTRANCE], v, Use::Hall, name, None);
        let side = Side::South;
        d.s.outer_door(entrance, side, 1000, DoorKind::Single, At::Middle);
        let mut split = (w / 2 / 50 * 50).max(self.way - DOOR);
        let mut end = w;
        let mut study = None;
        if w >= THREE_ROOMS {
            split = w - (3000 + (w - THREE_ROOMS) / 3 / 50 * 50);
            end = split;
            let (use_, name) = if guest {
                (Use::Bedroom, d.t("Guest room", "Misafir odası"))
            } else {
                (Use::Office, d.t("Study", "Çalışma odası"))
            };
            study = Some(d.cell([split, w], v, use_, name, None));
        }
        let name = d.t("Kitchen", "Mutfak");
        let kitchen = d.cell([ENTRANCE, end], v, Use::Kitchen, name, None);
        let last = study.unwrap_or(kitchen);
        let [hall, passage] = self.hall(d, self.hall_end(split), last);
        let opening = DoorKind::Opening;
        d.s.door(entrance, hall, 1100, opening, At::Middle);
        d.door(hall, kitchen, 900, At::Middle);
        if let Some(study) = study {
            d.door(hall, study, 900, At::Middle);
        }

        let name = d.t("Living room", "Salon");
        let living = d.cell([0, w], [y3, y4], Use::Living, name, None);
        d.door(passage, living, 900, At::Middle);
        let garden = (living, Side::North);
        d.s.outer_door(garden.0, garden.1, 1800, DoorKind::Sliding, At::Middle);
        // Beside the passage: the toilet, and a place to eat or a store.
        let beside = w - self.way;
        let wc_end = if beside > 3000 { self.way + 1700 } else { w };
        let after = y2 + 1500;
        let wc = d.cell([self.way, wc_end], [y2, after], Use::Wc, "WC", None);
        d.door(passage, wc, 800, At::Low);
        let v = [after, y3];
        if beside >= 2400 {
            let room = Some(d.s.room_of(living));
            let name = d.t("Dining", "Yemek");
            let dining = d.cell([self.way, w], v, Use::Living, name, room);
            if wc_end < w {
                let name = d.t("Pantry", "Kiler");
                let u = [wc_end, w];
                let store = d.cell(u, [y2, after], Use::Storage, name, None);
                d.door(dining, store, 800, At::Middle);
            }
        } else {
            let name = d.t("Laundry", "Çamaşır odası");
            let store = d.cell([self.way, w], v, Use::Storage, name, None);
            d.door(passage, store, 800, At::Middle);
        }
        Some(())
    }

    /// An upper storey; `main` says whether the main bedroom is on it.
    fn upper(&self, d: &mut Dwelling<'_>, beds: usize, main: bool) -> Option<()> {
        let [_, y1, _, y3, y4] = self.y;
        let w = self.width;
        let v = [0, y1];
        let narrow = w < TWO_ROOMS;
        let split = if narrow { FRONT_BATH } else { w / 2 / 50 * 50 };
        // The garden side has its rooms first, the main bedroom among them.
        let two = self.two_behind() && beds + 1 >= self.bedrooms();
        let behind = if two { 2 } else { 1 };
        let mut left = beds;
        let mut room = |d: &mut Dwelling<'_>, main: bool| {
            if left > 0 {
                left -= 1;
                return (Use::Bedroom, d.bedroom(main));
            }
            let name = if main {
                (Use::Living, d.t("Family room", "Aile odası"))
            } else {
                (Use::Office, d.t("Study", "Çalışma odası"))
            };
            (name.0, name.1.to_owned())
        };
        let back: Vec<_> = (0..behind)
            .map(|i| room(d, i == 0 && (main || beds == 0)))
            .collect();

        let left_room = if narrow {
            let name = d.t("Bathroom", "Banyo");
            d.cell([0, split], v, Use::Bath, name, None)
        } else {
            let (use_, name) = room(d, false);
            d.cell([0, split], v, use_, &name, None)
        };
        let (use_, name) = room(d, false);
        let right_room = d.cell([split, w], v, use_, &name, None);
        let [hall, passage] = self.hall(d, self.hall_end(split), right_room);
        d.door(hall, left_room, if narrow { 800 } else { 900 }, At::High);
        d.door(hall, right_room, 900, At::Low);

        let (use_, name) = back.first()?;
        let garden = if two {
            // The passage goes on between the two rooms; the first one turns behind its end.
            let end = y3 + REACH;
            let room = Some(d.s.room_of(hall));
            let hall_name = d.t("Hall", "Hol");
            let last = d.cell(
                [self.stair, self.way],
                [y3, end],
                Use::Hall,
                hall_name,
                room,
            );
            let (other, other_name) = back.get(1)?;
            let second = d.cell([0, self.stair], [y3, end], *other, other_name, None);
            let room = Some(d.s.room_of(second));
            d.cell([0, self.way], [end, y4], *other, other_name, room);
            let first = d.cell([self.way, w], [y3, y4], *use_, name, None);
            d.door(last, first, 900, At::Middle);
            d.door(last, second, 900, At::Middle);
            first
        } else {
            let first = d.cell([0, w], [y3, y4], *use_, name, None);
            d.door(passage, first, 900, At::Middle);
            first
        };
        self.wet(d, passage, garden, narrow)
    }

    /// The rooms beside the passage of an upper storey.
    fn wet(&self, d: &mut Dwelling<'_>, passage: usize, garden: usize, narrow: bool) -> Option<()> {
        let [_, _, y2, y3, _] = self.y;
        let w = self.width;
        let beside = w - self.way;
        let laundry = d.t("Laundry", "Çamaşır odası");
        if narrow || beside < WET {
            let store = d.cell([self.way, w], [y2, y3], Use::Storage, laundry, None);
            d.door(passage, store, 800, At::Middle);
            return Some(());
        }
        let bath = d.t("Bathroom", "Banyo");
        let suite = d.t("En suite", "E. banyosu");
        let half = (y3 - y2) / 2 / 50 * 50;
        if beside < 4000 {
            // Where two bathrooms would be too small there is one, and a laundry.
            let least = round_up(BATH_AREA / (beside - WALLS), 50) + PARTITION;
            let two = half >= least;
            let split = y2 + if two { half } else { least };
            let cell = d.cell([self.way, w], [y2, split], Use::Bath, bath, None);
            d.door(passage, cell, 800, At::Middle);
            let (from, use_, name) = if two {
                (garden, Use::Bath, suite)
            } else {
                (passage, Use::Storage, laundry)
            };
            let cell = d.cell([self.way, w], [split, y3], use_, name, None);
            d.door(from, cell, 800, At::Middle);
            return Some(());
        }
        let split = y2 + half;
        // Two rooms side by side: those at the passage, and those of the bedrooms.
        let far = self.way + beside / 2 / 50 * 50;
        let cell = d.cell([self.way, far], [y2, split], Use::Bath, bath, None);
        d.door(passage, cell, 800, At::Middle);
        let cell = d.cell([self.way, far], [split, y3], Use::Storage, laundry, None);
        d.door(passage, cell, 800, At::Middle);
        // The main bedroom has its bathroom behind the dressing room. The other bedrooms do not
        // touch this place.
        let least = round_up(BATH_AREA / (w - far - WALLS), 50) + PARTITION;
        let split = y2 + least.max(1800);
        let name = d.t("Dressing room", "Giyinme odası");
        let dressing = d.cell([far, w], [split, y3], Use::Storage, name, None);
        d.door(garden, dressing, 800, At::High);
        let cell = d.cell([far, w], [y2, split], Use::Bath, suite, None);
        d.door(dressing, cell, 800, At::High);
        Some(())
    }
}
