//! Detached houses. With an upper storey the house has a middle block with entrance, hall and
//! stair, and one or two wings of rooms; every room opens to the hall, and the bathroom is above
//! the toilet. A house with the form of an L has one more room south of the west wing on every
//! storey. On one storey the living rooms are at one end and a short hall leads to the
//! bedrooms.

use arc_base::{Error, Result};

use crate::brief::{FullBrief, Shape};
use crate::error::codes;
use crate::geom::{Mm, Rect, Rng, Side, mm, round_up};
use crate::names;
use crate::plan::{BuildingPlan, DoorKind, StoreyPlan, Use};
use crate::rules::Rules;
use crate::spine::{Bay, fill};
use crate::stairs::{self, StairFit};
use crate::walls::{At, EXTERIOR, PARTITION};
use crate::wings;

/// The width of the middle block: entrance and toilet side by side, two flights at the back.
const MIDDLE: Mm = 2700;
/// The width of the entrance beside the toilet.
const ENTRANCE: Mm = 1500;
/// The depth of the entrance, the toilet and the bathroom.
const WET: Mm = 2200;
/// The part of a room's side that must be on the hall for its door.
const DOOR_ZONE: Mm = 1150;
/// The width of a bathroom that belongs to one bedroom.
const ENSUITE: Mm = 2100;
/// The most rooms a large house on one storey gets beside its bedrooms.
const EXTRA_ROOMS: usize = 4;
/// Rooms get a bathroom of their own from this wing width.
const WIDE: Mm = 5300;
/// The least clear area of a bedroom, a little over the common minimum of 9 m².
const BEDROOM: Mm = 9_300_000;
/// How much more an outer wall takes from the middle block than a partition.
const SKEW: Mm = EXTERIOR - PARTITION / 2;
/// The width of the passage to the south part of an L.
const PASSAGE: Mm = 1300;
/// How far that part stands out at least and at most.
const SOUTH: [Mm; 2] = [3800, 6500];
/// The least width of a wing.
const WING: Mm = 3000;
/// Grid lines run in the inner leaf of the outer walls.
const GRID: Mm = 250;

/// Lays out a house.
///
/// # Errors
/// `ab.assist.no_layout` when the bedrooms do not fit in the storeys.
pub fn house(brief: &FullBrief, rules: &Rules, rng: &mut Rng) -> Result<BuildingPlan> {
    wings::choose(brief, rules, rng, |shape, limit, _, rng| {
        let l = match shape {
            Shape::Bar => false,
            Shape::L => true,
            _ => return Err(no_layout("shape")),
        };
        let plan = if brief.storeys == 1 {
            bungalow(brief, l, rng)?
        } else {
            two_wings(brief, rules, l, rng)?
        };
        if !wings::fits(&plan, limit) {
            return Err(no_layout("site"));
        }
        Ok(if rng.flip() {
            plan.mirrored(true)
        } else {
            plan
        })
    })
}

fn no_layout(reason: &str) -> Error {
    Error::new(codes::NO_LAYOUT).with_detail("reason", reason.to_owned())
}

/// The sizes of a house with a stair.
struct Frame {
    /// The edges of the west wing, the middle block and the east wing (0 wide when there is none).
    x: [Mm; 4],
    depth: Mm,
    fit: StairFit,
    rows: usize,
    /// Edges of the rows of rooms in the wings, from 0 to `depth`.
    y: Vec<Mm>,
    /// How far the west wing goes on to the south in a house with the form of an L; else 0.
    south: Mm,
}

impl Frame {
    fn wings(&self) -> usize {
        if self.x[2] < self.x[3] { 2 } else { 1 }
    }

    /// The rectangle of a room: wing 0 is west, row 0 is south.
    fn slot(&self, wing: usize, row: usize) -> Option<Rect> {
        let (x0, x1) = if wing == 0 {
            (self.x[0], self.x[1])
        } else {
            (self.x[2], self.x[3])
        };
        Some(Rect::new(x0, *self.y.get(row)?, x1, *self.y.get(row + 1)?))
    }

    /// Where the stair meets the hall.
    fn stair_edge(&self) -> Mm {
        self.depth - self.fit.cell_depth
    }

    /// The hall and, in the same room, the stair at the end of it.
    fn hall(&self, brief: &FullBrief, s: &mut StoreyPlan) -> usize {
        let [_, a, b, _] = self.x;
        let hall = s.add(
            Rect::new(a, WET, b, self.stair_edge()),
            Use::Hall,
            brief.text("Hall", "Hol"),
            Some(0),
            None,
        );
        s.add(
            Rect::new(a, self.stair_edge(), b, self.depth),
            Use::Stair,
            brief.text("Stair", "Merdiven"),
            Some(0),
            Some(s.room_of(hall)),
        );
        hall
    }
}

fn two_wings(brief: &FullBrief, rules: &Rules, l: bool, rng: &mut Rng) -> Result<BuildingPlan> {
    let storeys = usize::try_from(brief.storeys).unwrap_or(2).max(2);
    let height = mm(brief.storey_height);
    let bedrooms = usize::try_from(brief.bedrooms).unwrap_or(3);
    let frame = if l {
        // One bedroom of each upper storey is in the south part.
        let area = brief.gross_area;
        let rest = FullBrief {
            gross_area: area * 0.74,
            ..brief.clone()
        };
        let beds = bedrooms.saturating_sub(storeys - 1).max(1);
        let mut frame = frame(&rest, rules, beds, storeys, height, rng);
        for x in frame.x.iter_mut().skip(1) {
            *x += PASSAGE;
        }
        let floor = mm(area) * 1000 / Mm::try_from(storeys).unwrap_or(1);
        let rest = floor - frame.x[3] * frame.depth;
        frame.south = (rest / frame.x[1] / 100 * 100).clamp(SOUTH[0], SOUTH[1]);
        frame
    } else {
        frame(brief, rules, bedrooms, storeys, height, rng)
    };
    // Upper storeys first: what does not fit there goes to the ground storey.
    let capacity = frame.wings() * frame.rows + usize::from(l);
    let mut left = bedrooms;
    let mut per_storey = vec![0];
    for k in 1..storeys {
        let share = left.div_ceil(storeys - k).min(capacity);
        per_storey.push(share);
        left -= share;
    }
    if left + 1 > frame.rows || (left > 0 && frame.wings() < 2) {
        return Err(no_layout("bedrooms"));
    }
    let mut first = 1;
    let mut plans = Vec::new();
    for (k, n) in per_storey.into_iter().enumerate() {
        let mut storey = StoreyPlan {
            name: names::storey(brief, k),
            elevation: height * Mm::try_from(k).unwrap_or(0),
            height,
            ..StoreyPlan::default()
        };
        if k == 0 {
            ground(brief, &frame, left, &mut storey);
        } else {
            upper(brief, &frame, n, first, &mut storey);
            first += n;
        }
        storey.number_rooms(100 * u32::try_from(k + 1).unwrap_or(1) + 1);
        plans.push(storey);
    }
    let [_, a, b, length] = frame.x;
    let skew = if frame.wings() == 2 { 0 } else { SKEW };
    let cell = Rect::new(a, frame.stair_edge(), b - skew, frame.depth);
    let stairs = (0..storeys - 1)
        .map(|k| frame.fit.in_cell(k, cell, Side::South, true))
        .collect();
    let mut grid_x = vec![GRID, a];
    if frame.wings() == 2 {
        grid_x.push(b);
    }
    grid_x.push(length - GRID);
    Ok(BuildingPlan {
        name: brief.name.clone(),
        origin: [0, 0],
        turn: 0,
        footprint: Rect::new(0, 0, length, frame.depth),
        storeys: plans,
        stairs,
        elevators: Vec::new(),
        shafts: Vec::new(),
        roof: brief.roof,
        shape: Shape::Bar,
        court: None,
        blind: Vec::new(),
        grid_x,
        grid_y: vec![GRID, frame.stair_edge(), frame.depth - GRID],
    }
    .with_south(frame.south))
}

impl BuildingPlan {
    /// The plan of an L whose south part was laid out below y = 0, moved up to it.
    fn with_south(self, south: Mm) -> Self {
        if south == 0 {
            return self;
        }
        let mut plan = self.raised(south);
        plan.shape = Shape::L;
        plan.footprint.y0 = 0;
        plan.grid_y.insert(0, GRID);
        if let Some(y) = plan.grid_y.get_mut(1) {
            *y = south;
        }
        plan
    }
}

fn frame(
    brief: &FullBrief,
    rules: &Rules,
    bedrooms: usize,
    storeys: usize,
    height: Mm,
    rng: &mut Rng,
) -> Frame {
    let width = rules.mm("stair.min_width.dwelling").max(1200);
    let riser = rules.mm("stair.max_riser.no_elevator").max(150);
    let fit = stairs::fit(height, width, 280, riser, 0, false);
    let floor = mm(brief.gross_area) * 1000 / Mm::try_from(storeys).unwrap_or(1);
    let per_upper = bedrooms.div_ceil(storeys - 1);
    let one_wing = per_upper <= 2 && floor < 62_000_000;
    // Without an east wing the outer wall is on the middle block's side.
    let middle = MIDDLE.max(fit.cell_width) + if one_wing { SKEW } else { 0 };
    let rows = if per_upper > 4 { 3 } else { 2 };
    let wings = if one_wing { 1 } else { 2 };
    let zone = if rows == 3 { 5000 } else { 2 * DOOR_ZONE + 200 };
    let least = WET + zone + fit.cell_depth;
    // About five to four, a little different for each seed.
    let ratio = 118 + Mm::try_from(rng.below(4)).unwrap_or(0) * 6;
    let depth = if one_wing {
        least
    } else {
        (isqrt(floor * 100 / ratio) / 100 * 100).clamp(least, least.max(11_500))
    };
    let edge = depth - fit.cell_depth;
    let y = if rows == 3 {
        vec![0, WET + DOOR_ZONE, edge - DOOR_ZONE, depth]
    } else {
        let split = (WET + (edge - WET) / 2) / 100 * 100;
        // Of a single wing's two rooms, the south one is the living room.
        let least = WET + DOOR_ZONE + if one_wing { 150 } else { 0 };
        vec![0, split.max(least).min(edge - DOOR_ZONE), depth]
    };
    let [west, least_east] = wing_widths(&y, per_upper, wings);
    let least_west = west.max(if one_wing { 4500 } else { 3600 });
    let least_length = middle + least_west + if one_wing { 0 } else { least_east };
    let length = (floor / depth / 100 * 100).clamp(least_length, 19_000.max(least_length));
    let wide = length - middle;
    let west = if one_wing {
        wide
    } else {
        (wide * 54 / 100 / 100 * 100).clamp(least_west, wide - least_east)
    };
    Frame {
        x: [0, west, west + middle, length],
        depth,
        fit,
        rows,
        y,
        south: 0,
    }
}

/// The rows of rooms with the deepest first.
fn by_depth(y: &[Mm]) -> Vec<usize> {
    let mut rows: Vec<usize> = (0..y.len().saturating_sub(1)).collect();
    let deep = |r: &usize| y.get(r + 1).zip(y.get(*r)).map_or(0, |(b, a)| a - b);
    rows.sort_by_key(deep);
    rows
}

/// The least widths of the west and the east wing for bedrooms of a good size.
fn wing_widths(y: &[Mm], bedrooms: usize, wings: usize) -> [Mm; 2] {
    let mut least = [WING, WING];
    let slots = by_depth(y)
        .into_iter()
        .flat_map(|row| (0..wings).map(move |wing| (wing, row)));
    for (wing, row) in slots.take(bedrooms) {
        let depth = y.get(row + 1).zip(y.get(row)).map_or(0, |(b, a)| b - a);
        let clear = (depth - EXTERIOR - PARTITION / 2).max(1000);
        let width = EXTERIOR + PARTITION / 2 + round_up(BEDROOM / clear, 50);
        if let Some(w) = least.get_mut(wing) {
            *w = round_up(width, 100).max(*w);
        }
    }
    least
}

/// The integer square root.
fn isqrt(v: Mm) -> Mm {
    v.max(0).isqrt()
}

fn ground(brief: &FullBrief, f: &Frame, bedrooms: usize, s: &mut StoreyPlan) {
    let unit = Some(0);
    let t = |en, tr| brief.text(en, tr);
    let [_, a, b, _] = f.x;
    let hall = f.hall(brief, s);
    let entrance = s.add(
        Rect::new(a, 0, a + ENTRANCE, WET),
        Use::Hall,
        t("Entrance", "Antre"),
        unit,
        Some(s.room_of(hall)),
    );
    let wc = s.add(
        Rect::new(a + ENTRANCE, 0, b, WET),
        Use::Wc,
        "WC",
        unit,
        None,
    );
    s.outer_door(entrance, Side::South, 1000, DoorKind::Single, At::Middle);
    s.door(hall, wc, 800, DoorKind::Single, At::Middle);
    // The west wing: living to the south, dining or kitchen to the north.
    if let (Some(south), Some(north)) = (f.slot(0, 0), f.slot(0, f.rows - 1)) {
        let living = Rect::new(south.x0, 0, south.x1, north.y0);
        let name = if f.south > 0 {
            t("Sitting room", "Oturma odası")
        } else {
            t("Living room", "Salon")
        };
        let one = s.add(living, Use::Living, name, unit, None);
        if f.south > 0 {
            south_room(brief, s, south.x1, f.south, one);
        }
        s.door(entrance, one, 900, DoorKind::Single, At::High);
        if f.wings() == 1 {
            let kitchen = s.add(north, Use::Kitchen, t("Kitchen", "Mutfak"), unit, None);
            s.door(hall, kitchen, 900, DoorKind::Single, At::Low);
            s.door(one, kitchen, 1200, DoorKind::Opening, At::Middle);
        } else {
            let same = Some(s.room_of(one));
            let dining = s.add(north, Use::Living, t("Dining", "Yemek"), unit, same);
            s.outer_door(dining, Side::North, 1800, DoorKind::Sliding, At::Middle);
        }
    }
    if f.wings() < 2 {
        return;
    }
    // The east wing: the kitchen toward the garden, bedrooms or a study toward the street.
    for row in 0..f.rows {
        let Some(rect) = f.slot(1, row) else { continue };
        if row + 1 == f.rows {
            let kitchen = s.add(rect, Use::Kitchen, t("Kitchen", "Mutfak"), unit, None);
            s.door(hall, kitchen, 900, DoorKind::Single, At::Low);
        } else {
            let (use_, name) = if row < bedrooms {
                (Use::Bedroom, t("Guest room", "Misafir odası"))
            } else if row == 0 {
                (Use::Office, t("Study", "Çalışma odası"))
            } else {
                (Use::Storage, t("Laundry", "Çamaşır odası"))
            };
            let cell = s.add(rect, use_, name, unit, None);
            s.door(
                hall,
                cell,
                900,
                DoorKind::Single,
                toward_middle(row, f.rows),
            );
        }
    }
}

fn upper(brief: &FullBrief, f: &Frame, bedrooms: usize, first: usize, s: &mut StoreyPlan) {
    let unit = Some(0);
    let t = |en, tr| brief.text(en, tr);
    let [_, a, b, _] = f.x;
    let hall = f.hall(brief, s);
    let bath = s.add(
        Rect::new(a, 0, b, WET),
        Use::Bath,
        t("Bathroom", "Banyo"),
        unit,
        None,
    );
    s.door(hall, bath, 800, DoorKind::Single, At::Middle);
    // In an L a passage along the hall leads to the main bedroom in the south part.
    let (mut bedrooms, mut first) = (bedrooms, first);
    let mut passage = None;
    if let (true, Some(south)) = (f.south > 0, f.slot(0, 0)) {
        let rect = Rect::new(a - PASSAGE, 0, a, south.y1);
        let way = s.add(
            rect,
            Use::Hall,
            t("Hall", "Hol"),
            unit,
            Some(s.room_of(hall)),
        );
        let rect = Rect::new(0, -f.south, a, 0);
        let name = main_name(brief, first);
        if bedrooms == 0 {
            let name = t("Family room", "Aile odası");
            let cell = s.add(rect, Use::Living, name, unit, None);
            s.door(way, cell, 900, DoorKind::Single, At::Middle);
        } else if a >= WIDE {
            with_bathroom(brief, f, s, way, (0, f.rows), rect, &name);
        } else {
            let cell = s.add(rect, Use::Bedroom, &name, unit, None);
            s.door(way, cell, 900, DoorKind::Single, At::Middle);
        }
        bedrooms = bedrooms.saturating_sub(1);
        first += 1;
        passage = Some(way);
    }
    // Bedrooms take the largest rooms, the main bedroom the largest of them.
    let slots = by_depth(&f.y)
        .into_iter()
        .flat_map(|row| (0..f.wings()).map(move |wing| (wing, row)));
    for (i, (wing, row)) in slots.enumerate() {
        let Some(mut rect) = f.slot(wing, row) else {
            continue;
        };
        let beside = passage.filter(|_| (wing, row) == (0, 0));
        let hall = beside.unwrap_or(hall);
        if beside.is_some() {
            rect.x1 -= PASSAGE;
        }
        if i < bedrooms {
            let name = main_name(brief, first + i);
            if rect.width() >= WIDE && (row == 0 || row + 1 == f.rows) {
                with_bathroom(brief, f, s, hall, (wing, row), rect, &name);
                continue;
            }
            let cell = s.add(rect, Use::Bedroom, &name, unit, None);
            s.door(
                hall,
                cell,
                900,
                DoorKind::Single,
                toward_middle(row, f.rows),
            );
        } else {
            // The largest room left over is for the family when it is large enough.
            let large = rect.width().min(rect.depth()) >= 3500 && rect.area() >= 15_500_000;
            let (use_, name) = if i == bedrooms && large {
                (Use::Living, t("Family room", "Aile odası"))
            } else if i <= bedrooms + 1 {
                (Use::Office, t("Study", "Çalışma odası"))
            } else {
                (Use::Office, t("Hobby room", "Hobi odası"))
            };
            let cell = s.add(rect, use_, name, unit, None);
            s.door(
                hall,
                cell,
                900,
                DoorKind::Single,
                toward_middle(row, f.rows),
            );
        }
    }
}

/// The name of bedroom `n`; the first one is the main bedroom.
fn main_name(brief: &FullBrief, n: usize) -> String {
    let t = |en, tr| brief.text(en, tr);
    if n == 1 {
        t("Main bedroom", "Ebeveyn yatak odası").to_owned()
    } else {
        names::numbered(t("Bedroom", "Yatak odası"), n)
    }
}

/// The living room in the south part of an L, open to the room behind it and to the garden.
fn south_room(brief: &FullBrief, s: &mut StoreyPlan, width: Mm, south: Mm, behind: usize) {
    let rect = Rect::new(0, -south, width, 0);
    let name = brief.text("Living room", "Salon");
    let room = s.add(rect, Use::Living, name, Some(0), None);
    s.door(behind, room, 1800, DoorKind::Opening, At::Middle);
    s.outer_door(room, Side::South, 1800, DoorKind::Sliding, At::Middle);
}

/// Doors of the south rooms are at the north end of the wall they share with the hall, and the
/// other way round, so that the walls of the room stay free for furniture.
fn toward_middle(row: usize, rows: usize) -> At {
    if row == 0 {
        At::High
    } else if row + 1 == rows {
        At::Low
    } else {
        At::Middle
    }
}

/// A wide corner bedroom: beside the hall a strip with the room's own bathroom at the facade and
/// the way in behind it.
fn with_bathroom(
    brief: &FullBrief,
    f: &Frame,
    s: &mut StoreyPlan,
    hall: usize,
    (wing, row): (usize, usize),
    rect: Rect,
    name: &str,
) {
    const WAY_IN: Mm = 1300;
    let unit = Some(0);
    let (strip, main) = if wing == 0 {
        (rect.x1 - ENSUITE, (rect.x0, rect.x1 - ENSUITE))
    } else {
        (rect.x0, (rect.x0 + ENSUITE, rect.x1))
    };
    let cell = s.add(
        Rect::new(main.0, rect.y0, main.1, rect.y1),
        Use::Bedroom,
        name,
        unit,
        None,
    );
    // The way in touches the hall between the bathroom of the storey and the stair.
    let (way, bath) = if row == 0 || row == f.rows {
        let y = rect.y1 - WAY_IN;
        ((y, rect.y1), (rect.y0, y))
    } else {
        let y = rect.y0 + WAY_IN;
        ((rect.y0, y), (y, rect.y1))
    };
    let entry = s.add(
        Rect::new(strip, way.0, strip + ENSUITE, way.1),
        Use::Bedroom,
        name,
        unit,
        Some(s.room_of(cell)),
    );
    let bathroom = s.add(
        Rect::new(strip, bath.0, strip + ENSUITE, bath.1),
        Use::Bath,
        brief.text("En suite", "E. banyosu"),
        unit,
        None,
    );
    s.door(
        hall,
        entry,
        900,
        DoorKind::Single,
        toward_middle(row, f.rows),
    );
    s.door(entry, bathroom, 800, DoorKind::Single, At::Middle);
}

/// A house on one storey.
fn bungalow(brief: &FullBrief, l: bool, rng: &mut Rng) -> Result<BuildingPlan> {
    let area = mm(brief.gross_area) * 1000;
    let bedrooms = usize::try_from(brief.bedrooms).unwrap_or(2);
    let (south, corridor, north) = match area / 1_000_000 {
        ..=89 => (4000, 1300, 3300),
        90..=139 => (4200, 1300, 3600),
        _ => (4600, 1400, 4000),
    };
    let depth = south + corridor + north;
    let main = if l { area * 4 / 5 } else { area };
    let want = main / depth / 100 * 100;
    // A large house on one storey gets more rooms, not only larger ones.
    let mut extra = 0;
    let (south_row, north_row, living, east) = loop {
        let ([south, north], least) = bedroom_wing(brief, bedrooms, extra)?;
        let most = |row: &[Bay]| row.iter().map(|b| b.max).sum::<Mm>();
        let most = most(&south).min(most(&north)).max(least);
        let living = (want - least).clamp(4300, 7000);
        let east = (want - living).clamp(least, most);
        if east + living + 300 >= want || extra == EXTRA_ROOMS {
            break (south, north, living, east);
        }
        extra += 1;
    };
    let (Some(south_widths), Some(north_widths)) = (fill(&south_row, east), fill(&north_row, east))
    else {
        return Err(no_layout("bedrooms"));
    };
    let length = living + east;
    let (ya, yb) = (south, south + corridor);
    let mut s = StoreyPlan {
        name: names::storey(brief, 0),
        elevation: 0,
        height: mm(brief.storey_height),
        ..StoreyPlan::default()
    };
    let part = if l {
        ((area - length * depth) / living / 100 * 100).clamp(SOUTH[0], SOUTH[1])
    } else {
        0
    };
    let (hall, kitchen) = day_rooms(brief, &mut s, [living, length], [ya, yb, depth], part);
    let room = Some(s.room_of(hall));
    let unit = Some(0);
    let mut x = living;
    for (bay, w) in south_row.iter().zip(&south_widths) {
        let cell = s.add(Rect::new(x, 0, x + w, ya), bay.use_, &bay.name, unit, None);
        s.door(hall, cell, 900, DoorKind::Single, At::Low);
        x += w;
    }
    x = living;
    for (bay, w) in north_row.iter().zip(&north_widths) {
        let rect = Rect::new(x, yb, x + w, depth);
        if bay.use_ == Use::Hall {
            let entrance = s.add(rect, Use::Hall, &bay.name, unit, room);
            s.outer_door(entrance, Side::North, 1000, DoorKind::Single, At::Middle);
            s.door(entrance, kitchen, 900, DoorKind::Single, At::High);
        } else {
            let small = bay.use_.is_wet() || bay.use_ == Use::Storage;
            let cell = s.add(rect, bay.use_, &bay.name, unit, None);
            let width = if small { 800 } else { 900 };
            s.door(hall, cell, width, DoorKind::Single, At::Low);
        }
        x += w;
    }
    s.number_rooms(101);
    let plan = BuildingPlan {
        name: brief.name.clone(),
        origin: [0, 0],
        turn: 0,
        footprint: Rect::new(0, 0, length, depth),
        storeys: vec![s],
        stairs: Vec::new(),
        elevators: Vec::new(),
        shafts: Vec::new(),
        roof: brief.roof,
        shape: Shape::Bar,
        court: None,
        blind: Vec::new(),
        grid_x: vec![GRID, living, length - GRID],
        grid_y: vec![GRID, ya, yb, depth - GRID],
    }
    .with_south(part);
    // The street is to the north or to the south.
    Ok(if rng.flip() {
        plan.mirrored(false)
    } else {
        plan
    })
}

/// The living room and the kitchen at one end, and the hall behind them.
fn day_rooms(
    brief: &FullBrief,
    s: &mut StoreyPlan,
    [living, length]: [Mm; 2],
    [ya, yb, depth]: [Mm; 3],
    south: Mm,
) -> (usize, usize) {
    let unit = Some(0);
    let t = |en, tr| brief.text(en, tr);
    let hall = s.add(
        Rect::new(living, ya, length, yb),
        Use::Hall,
        t("Hall", "Hol"),
        unit,
        None,
    );
    let salon = s.add(
        Rect::new(0, 0, living, yb),
        Use::Living,
        if south > 0 {
            t("Dining room", "Yemek odası")
        } else {
            t("Living room", "Salon")
        },
        unit,
        None,
    );
    let kitchen = s.add(
        Rect::new(0, yb, living, depth),
        Use::Kitchen,
        t("Kitchen", "Mutfak"),
        unit,
        None,
    );
    s.door(hall, salon, 900, DoorKind::Single, At::Middle);
    s.door(salon, kitchen, 1500, DoorKind::Opening, At::Middle);
    if south > 0 {
        south_room(brief, s, living, south, salon);
    } else {
        s.outer_door(salon, Side::South, 1800, DoorKind::Sliding, At::Middle);
    }
    (hall, kitchen)
}

/// The south and the north row beside the hall and the least length they have in common.
fn bedroom_wing(brief: &FullBrief, bedrooms: usize, extra: usize) -> Result<([Vec<Bay>; 2], Mm)> {
    let t = |en, tr| brief.text(en, tr);
    let rooms = bedrooms + extra;
    let bed = |i: usize| {
        if i >= bedrooms {
            let (use_, name) = match i - bedrooms {
                0 => (Use::Office, t("Study", "Çalışma odası")),
                1 => (Use::Living, t("Family room", "Aile odası")),
                2 => (Use::Office, t("Hobby room", "Hobi odası")),
                _ => (Use::Bedroom, t("Guest room", "Misafir odası")),
            };
            return Bay::new(use_, name, 4000, 3300, 5600);
        }
        let name = if i == 0 {
            t("Main bedroom", "Ebeveyn yatak odası").to_owned()
        } else {
            names::numbered(t("Bedroom", "Yatak odası"), i + 1)
        };
        Bay::new(Use::Bedroom, &name, 3300, 3100, 5200)
    };
    let total = |row: &[Bay]| row.iter().map(|b| b.want).sum::<Mm>();
    let mut best: Option<([Vec<Bay>; 2], Mm)> = None;
    for in_south in 1..=rooms {
        let south: Vec<Bay> = (0..in_south).map(bed).collect();
        let mut north = vec![
            Bay::fixed(Use::Hall, t("Entrance", "Antre"), 1700),
            Bay::new(Use::Bath, t("Bathroom", "Banyo"), 2100, 2000, 2700),
        ];
        north.extend((in_south..rooms).map(bed));
        let extras = [
            Bay::new(Use::Wc, "WC", 1300, 1200, 1700),
            Bay::new(
                Use::Storage,
                t("Laundry", "Çamaşır odası"),
                1700,
                1400,
                2600,
            ),
            Bay::new(Use::Storage, t("Storage", "Depo"), 1700, 1400, 3600),
        ];
        for (i, extra) in extras.into_iter().enumerate() {
            if total(&north) + extra.min <= total(&south) {
                north.insert((2 + i).min(north.len()), extra);
            }
        }
        let length = total(&south).max(total(&north));
        if best.as_ref().is_none_or(|(_, l)| length < *l) {
            best = Some(([south, north], length));
        }
    }
    best.ok_or_else(|| no_layout("bedrooms"))
}
