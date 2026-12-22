//! Furniture for the rooms of a plan: groups of pieces that belong together (a bed with its
//! nightstands, a table with its chairs), set against a wall or free in the room, clear of the
//! doors and with space to use them. A group that does not fit is left out.

use std::collections::BTreeSet;

use crate::geom::{Mm, Rect, Side};
use crate::plan::{Cell, StoreyPlan, Use};
use crate::{walls, walls::clear_rect};

/// The families of the starter library that are placed.
pub const FAMILIES: [&str; 23] = [
    "bed_single",
    "bed_double",
    "nightstand",
    "wardrobe",
    "desk",
    "office_chair",
    "chair",
    "dining_table",
    "round_table",
    "sofa_two",
    "sofa_three",
    "armchair",
    "coffee_table",
    "tv_unit",
    "bookshelf",
    "wc",
    "washbasin",
    "shower",
    "bathtub",
    "base_cabinet",
    "sink_unit",
    "cooker",
    "refrigerator",
];
/// The space a door needs on both of its sides.
pub const DOOR: Mm = 950;
/// The steps in which places are tried.
const STEP: Mm = 50;

/// The width and depth of a family's first type.
fn size(family: &str) -> [Mm; 2] {
    match family {
        "bed_single" => [900, 2000],
        "bed_double" => [1600, 2000],
        "nightstand" => [450, 400],
        "wardrobe" => [1200, 600],
        "desk" => [1400, 700],
        "chair" => [450, 500],
        "dining_table" => [1600, 900],
        "round_table" => [1100, 1100],
        "sofa_two" => [1600, 900],
        "sofa_three" => [2200, 900],
        "armchair" => [850, 850],
        "coffee_table" => [1100, 600],
        "tv_unit" => [1600, 400],
        "bookshelf" => [800, 300],
        "wc" => [380, 680],
        "washbasin" => [600, 460],
        "shower" => [900, 900],
        "bathtub" => [1700, 750],
        "sink_unit" => [800, 600],
        "refrigerator" => [600, 650],
        "base_cabinet" => [400, 600],
        // Office chair, cooker.
        _ => [600, 600],
    }
}

/// A piece of furniture on a storey.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Piece {
    /// The library family.
    pub family: &'static str,
    /// The insertion point: the front left corner.
    pub at: [Mm; 2],
    /// Quarter turns to the left.
    pub turns: u8,
    /// What it covers.
    pub rect: Rect,
}

/// Pieces that stand together, in a frame with x along the wall and the wall at y = depth.
#[derive(Clone, Default)]
struct Group {
    width: Mm,
    depth: Mm,
    /// The free space to use it, in front.
    front: Mm,
    /// Whether it would stand before a window.
    tall: bool,
    /// The family, its lower left corner and whether it is turned around.
    pieces: Vec<(&'static str, [Mm; 2], bool)>,
}

impl Group {
    /// Pieces side by side with their backs on one line.
    fn row(families: &[&'static str], gap: Mm, front: Mm) -> Self {
        let depth = families.iter().map(|f| size(f)[1]).max().unwrap_or(0);
        let mut x = 0;
        let mut pieces = Vec::new();
        for family in families {
            let [w, d] = size(family);
            pieces.push((*family, [x, depth - d], false));
            x += w + gap;
        }
        Self {
            width: x - gap,
            depth,
            front,
            tall: false,
            pieces,
        }
    }

    fn tall(mut self) -> Self {
        self.tall = true;
        self
    }

    /// A desk with a chair in front of it.
    fn desk() -> Self {
        Self {
            width: 1400,
            depth: 1200,
            front: 300,
            tall: false,
            pieces: vec![("desk", [0, 500], false), ("office_chair", [400, 0], true)],
        }
    }

    /// A counter with the seller behind it, at the wall.
    fn counter() -> Self {
        Self {
            width: 1400,
            depth: 1300,
            front: 900,
            tall: false,
            pieces: vec![("desk", [0, 0], true), ("office_chair", [400, 700], false)],
        }
    }

    /// A sofa with a low table.
    fn sofa() -> Self {
        Self {
            width: 2200,
            depth: 1900,
            front: 400,
            tall: false,
            pieces: vec![
                ("sofa_three", [0, 1000], false),
                ("coffee_table", [550, 0], false),
            ],
        }
    }

    /// `tables` tables in a row with chairs on both long sides.
    fn table(tables: Mm) -> Self {
        let mut pieces = Vec::new();
        for t in 0..tables {
            let x = 1600 * t;
            pieces.push(("dining_table", [x, 400], false));
            for c in [250, 900] {
                pieces.push(("chair", [x + c, 0], true));
                pieces.push(("chair", [x + c, 1200], false));
            }
        }
        Self {
            width: 1600 * tables,
            depth: 1700,
            front: 0,
            tall: false,
            pieces,
        }
    }

    /// A round table with two chairs.
    fn round() -> Self {
        Self {
            width: 1100,
            depth: 1900,
            front: 0,
            tall: false,
            pieces: vec![
                ("round_table", [0, 400], false),
                ("chair", [325, 0], true),
                ("chair", [325, 1400], false),
            ],
        }
    }

    /// The places of the pieces with the group's lower left corner at `at` after `turns` quarter
    /// turns.
    fn placed(&self, at: [Mm; 2], turns: u8) -> Vec<Piece> {
        let (w, d) = (self.width, self.depth);
        let turned = |[x, y]: [Mm; 2]| match turns {
            0 => [at[0] + x, at[1] + y],
            1 => [at[0] + d - y, at[1] + x],
            2 => [at[0] + w - x, at[1] + d - y],
            _ => [at[0] + y, at[1] + w - x],
        };
        self.pieces
            .iter()
            .map(|(family, [x, y], around)| {
                let [pw, pd] = size(family);
                let (a, b) = (turned([*x, *y]), turned([x + pw, y + pd]));
                // The insertion point of a piece that is turned around is its other corner.
                Piece {
                    family,
                    at: if *around { b } else { a },
                    turns: (turns + if *around { 2 } else { 0 }) % 4,
                    rect: Rect::new(a[0], a[1], b[0], b[1]),
                }
            })
            .collect()
    }
}

/// Where along a wall a group is tried first.
#[derive(Clone, Copy)]
enum Place {
    Middle,
    /// The nearer corner.
    Corner,
    /// Across from a piece.
    Across(Rect),
}

/// A room that is being furnished.
struct Room {
    rect: Rect,
    /// The sides with a window or without a wall, where nothing tall stands.
    outer: BTreeSet<Side>,
    /// What must stay free: doors, and the space in front of what stands already.
    free: Vec<Rect>,
    pieces: Vec<Piece>,
}

fn turns_of(side: Side) -> u8 {
    match side {
        Side::North => 0,
        Side::West => 1,
        Side::South => 2,
        Side::East => 3,
    }
}

const SIDES: [Side; 4] = [Side::North, Side::South, Side::West, Side::East];

impl Room {
    /// The side with the widest door in it that leads outside, and the space of that door.
    fn entrance(&self) -> Option<(Side, Rect)> {
        let r = &self.rect;
        let doors = self.outer.iter().flat_map(|side| {
            let through = move |f: &&Rect| match side {
                Side::North => f.y0 < r.y1 && f.y1 > r.y1,
                Side::South => f.y0 < r.y0 && f.y1 > r.y0,
                Side::West => f.x0 < r.x0 && f.x1 > r.x0,
                Side::East => f.x0 < r.x1 && f.x1 > r.x1,
            };
            let near = |f: &&Rect| f.x0 < r.x1 && f.x1 > r.x0 && f.y0 < r.y1 && f.y1 > r.y0;
            let found = self.free.iter().filter(near).filter(through);
            found.map(|f| (*side, *f))
        });
        doors.max_by_key(|(side, f)| {
            if side.vertical() {
                f.depth()
            } else {
                f.width()
            }
        })
    }

    fn fits(&self, body: &Rect, front: &Rect) -> bool {
        let r = &self.rect;
        let inside = |b: &Rect| b.x0 >= r.x0 && b.x1 <= r.x1 && b.y0 >= r.y0 && b.y1 <= r.y1;
        inside(body)
            && inside(front)
            && !self.free.iter().any(|f| f.overlaps(body))
            && !self
                .pieces
                .iter()
                .any(|p| p.rect.overlaps(body) || p.rect.overlaps(front))
    }

    /// The body and the free space of a group against `side`, `along` from its lower end.
    fn against(&self, group: &Group, side: Side, along: Mm) -> (Rect, Rect) {
        let r = &self.rect;
        let (w, d, f) = (group.width, group.depth, group.front);
        match side {
            Side::North | Side::South => {
                let (x0, x1) = (r.x0 + along, r.x0 + along + w);
                if side == Side::North {
                    let y = r.y1 - d;
                    (Rect::new(x0, y, x1, r.y1), Rect::new(x0, y - f, x1, y))
                } else {
                    let y = r.y0 + d;
                    (Rect::new(x0, r.y0, x1, y), Rect::new(x0, y, x1, y + f))
                }
            }
            Side::West | Side::East => {
                let (y0, y1) = (r.y0 + along, r.y0 + along + w);
                if side == Side::West {
                    let x = r.x0 + d;
                    (Rect::new(r.x0, y0, x, y1), Rect::new(x, y0, x + f, y1))
                } else {
                    let x = r.x1 - d;
                    (Rect::new(x, y0, r.x1, y1), Rect::new(x - f, y0, x, y1))
                }
            }
        }
    }

    fn put(&mut self, group: &Group, body: Rect, front: Rect, turns: u8) {
        self.pieces.extend(group.placed([body.x0, body.y0], turns));
        self.free.push(front);
    }

    /// Sets a group against the wall of one of `sides`: in the middle of it, or in its corner.
    fn wall(&mut self, group: &Group, sides: &[Side], middle: bool) -> Option<Side> {
        self.wall_at(
            group,
            sides,
            if middle { Place::Middle } else { Place::Corner },
        )
    }

    fn wall_at(&mut self, group: &Group, sides: &[Side], place: Place) -> Option<Side> {
        for &side in sides {
            if group.tall && self.outer.contains(&side) {
                continue;
            }
            let long = if side.vertical() {
                self.rect.depth()
            } else {
                self.rect.width()
            };
            let spare = long - group.width;
            if spare < 0 {
                continue;
            }
            let steps = 0..=spare / STEP;
            let mut places: Vec<Mm> = steps.map(|k| k * STEP).chain([spare]).collect();
            match place {
                Place::Middle => places.sort_by_key(|p| (p - spare / 2).abs()),
                Place::Corner => places.sort_by_key(|p| (*p).min(spare - p)),
                Place::Across(rect) => {
                    let [x, y] = rect.center();
                    let middle = if side.vertical() {
                        y - self.rect.y0
                    } else {
                        x - self.rect.x0
                    };
                    places.sort_by_key(|p| (p + group.width / 2 - middle).abs());
                }
            }
            for along in places {
                let (body, front) = self.against(group, side, along);
                if self.fits(&body, &front) {
                    self.put(group, body, front, turns_of(side));
                    return Some(side);
                }
            }
        }
        None
    }

    /// The first of `groups` that fits against a wall.
    fn first(&mut self, groups: &[Group], sides: &[Side], middle: bool) -> Option<Side> {
        groups.iter().find_map(|g| self.wall(g, sides, middle))
    }

    /// Sets a group free in the room with `margin` around it, as far as it can be from what
    /// stands there.
    fn center(&mut self, group: &Group, margin: Mm) -> bool {
        let mut best: Option<(Mm, Rect, u8)> = None;
        let r = self.rect;
        for turns in [0, 1] {
            let (w, d) = if turns == 0 {
                (group.width, group.depth)
            } else {
                (group.depth, group.width)
            };
            let (w, d) = (w + 2 * margin, d + 2 * margin);
            let mut y = r.y0;
            while y + d <= r.y1 {
                let mut x = r.x0;
                while x + w <= r.x1 {
                    let body = Rect::new(x, y, x + w, y + d);
                    if self.fits(&body, &body) {
                        let [cx, cy] = body.center();
                        let near = self
                            .pieces
                            .iter()
                            .map(|p| {
                                let [px, py] = p.rect.center();
                                (px - cx).abs() + (py - cy).abs()
                            })
                            .min()
                            // Alone, it stands in the middle.
                            .unwrap_or_else(|| {
                                let [mx, my] = r.center();
                                -(mx - cx).abs() - (my - cy).abs()
                            });
                        if best.is_none_or(|(b, ..)| near > b) {
                            best = Some((near, body, turns));
                        }
                    }
                    x += 2 * STEP;
                }
                y += 2 * STEP;
            }
        }
        let Some((_, body, turns)) = best else {
            return false;
        };
        let at = [body.x0 + margin, body.y0 + margin];
        self.pieces.extend(group.placed(at, turns));
        true
    }

    /// Fills the room with rows of a group, with `aisle` between and around them.
    fn grid(&mut self, group: &Group, aisle: [Mm; 2], most: Mm) {
        let r = self.rect;
        let count = |long: Mm, size: Mm, aisle: Mm| (long - aisle).max(0) / (size + aisle);
        let across = r.width() > r.depth();
        // Rows stand across the long side, as a class looks along it.
        let (w, d, turns) = if across {
            (group.depth, group.width, 3)
        } else {
            (group.width, group.depth, 0)
        };
        let [ax, ay] = if across { [aisle[1], aisle[0]] } else { aisle };
        let (nx, ny) = (count(r.width(), w, ax), count(r.depth(), d, ay));
        if nx == 0 || ny == 0 {
            return;
        }
        let (sx, sy) = (
            (r.width() - nx * w - (nx - 1) * ax) / 2,
            (r.depth() - ny * d - (ny - 1) * ay) / 2,
        );
        let mut placed = 0;
        for i in 0..nx {
            for j in 0..ny {
                let at = [r.x0 + sx + i * (w + ax), r.y0 + sy + j * (d + ay)];
                let body = Rect::new(at[0], at[1], at[0] + w, at[1] + d);
                if placed < most && self.fits(&body, &body) {
                    self.pieces.extend(group.placed(at, turns));
                    placed += 1;
                }
            }
        }
    }
}

/// The furniture of a storey; it stays the same when the storey does.
#[must_use]
pub fn pieces(storey: &StoreyPlan) -> Vec<Piece> {
    let doors = doors(storey);
    storey
        .cells
        .iter()
        .flat_map(|cell| {
            let mut room = room(storey, cell, &doors);
            // A room of two parts: the smaller one is the way in, or the dining part.
            let small = storey
                .cells
                .iter()
                .any(|c| c.room == cell.room && c.rect.area() > cell.rect.area());
            let dining = cell.use_ == Use::Living && ["Dining", "Yemek"].contains(&&*cell.name);
            if dining {
                let _ = [2, 1].iter().any(|n| room.center(&Group::table(*n), 400));
            } else if !(cell.name.starts_with("Fitness")
                || small && matches!(cell.use_, Use::Bedroom | Use::GuestRoom | Use::Shop))
            {
                let shared = ["Room", "Oda"].contains(&&*cell.name);
                furnish(&mut room, cell.use_, shared);
            }
            room.pieces
        })
        .collect()
}

/// The furniture of one room: `rect` is its clear space, `outer` the sides with windows or without
/// a wall, `free` what must stay clear.
#[must_use]
pub fn of_room(rect: Rect, outer: BTreeSet<Side>, free: Vec<Rect>, use_: Use) -> Vec<Piece> {
    let mut room = Room {
        rect,
        outer,
        free,
        pieces: Vec::new(),
    };
    furnish(&mut room, use_, false);
    room.pieces
}

/// Whether rooms of a use get furniture at all.
#[must_use]
pub fn has_furniture(use_: Use) -> bool {
    let usual = Rect::new(0, 0, 6500, 5500);
    !of_room(usual, BTreeSet::new(), Vec::new(), use_).is_empty()
}

fn room(storey: &StoreyPlan, cell: &Cell, doors: &[Rect]) -> Room {
    let rect = clear_rect(storey, cell);
    let mut outer = BTreeSet::new();
    let mut free = doors.to_vec();
    for side in SIDES {
        let (_, lo, hi) = cell.rect.side(side);
        let mut covered = 0;
        for other in &storey.cells {
            let Some((s, a, b)) = cell.rect.shared_edge(&other.rect) else {
                continue;
            };
            if s != side {
                continue;
            }
            covered += b - a;
            // A part of the same room goes on here: no wall to stand against.
            if other.room == cell.room {
                free.push(strip(&rect, side, a, b));
                outer.insert(side);
            }
        }
        if covered < hi - lo {
            outer.insert(side);
        }
    }
    Room {
        rect,
        outer,
        free,
        pieces: Vec::new(),
    }
}

/// The part of a room within reach of a door along `side`.
fn strip(rect: &Rect, side: Side, a: Mm, b: Mm) -> Rect {
    match side {
        Side::North => Rect::new(a, rect.y1 - DOOR, b, rect.y1),
        Side::South => Rect::new(a, rect.y0, b, rect.y0 + DOOR),
        Side::West => Rect::new(rect.x0, a, rect.x0 + DOOR, b),
        Side::East => Rect::new(rect.x1 - DOOR, a, rect.x1, b),
    }
}

/// The space the doors of a storey need, on both of their sides.
fn doors(storey: &StoreyPlan) -> Vec<Rect> {
    let runs = walls::walls(storey);
    let balconies: Vec<_> = storey.balconies.iter().map(walls::balcony_door).collect();
    storey
        .doors
        .iter()
        .chain(&balconies)
        .filter_map(|door| {
            let edge = walls::door_edge(storey, door)?;
            let (_, at, width) = walls::seat(&runs, &[], edge, door)?;
            let (side, fixed, ..) = edge;
            let half = width / 2 + 50;
            Some(if side.vertical() {
                Rect::new(fixed - DOOR, at - half, fixed + DOOR, at + half)
            } else {
                Rect::new(at - half, fixed - DOOR, at + half, fixed + DOOR)
            })
        })
        .collect()
}

#[allow(clippy::too_many_lines, reason = "one arm for each kind of room")]
fn furnish(room: &mut Room, use_: Use, shared: bool) {
    let area = room.rect.area() / 1_000_000;
    let (long, short) = if room.rect.width() >= room.rect.depth() {
        ([Side::North, Side::South], [Side::West, Side::East])
    } else {
        ([Side::West, Side::East], [Side::North, Side::South])
    };
    let all = [long[0], long[1], short[0], short[1]];
    // Walls without windows first.
    let mut inner = all;
    inner.sort_by_key(|s| room.outer.contains(s));
    let row = Group::row;
    let shelf = row(&["bookshelf", "bookshelf"], 0, 600).tall();
    match use_ {
        Use::Bedroom if area >= 11 => {
            let beds = [
                row(&["nightstand", "bed_double", "nightstand"], 50, 600),
                row(&["bed_double", "nightstand"], 50, 600),
                row(&["bed_double"], 0, 600),
                row(&["bed_single"], 0, 600),
            ];
            room.first(&beds, &inner, true);
            let wardrobes = [
                row(&["wardrobe", "wardrobe"], 0, 600).tall(),
                row(&["wardrobe"], 0, 600).tall(),
            ];
            room.first(&wardrobes, &all, false);
        }
        Use::Bedroom => {
            let beds = [
                row(&["nightstand", "bed_single"], 50, 500),
                row(&["bed_single"], 0, 500),
            ];
            room.first(&beds, &inner, false);
            room.wall(&row(&["wardrobe"], 0, 600).tall(), &all, false);
            room.wall(&Group::desk(), &all, false);
        }
        Use::Living => {
            // The rest of a large room is for the table.
            let sofas = [
                Group::sofa(),
                row(&["sofa_three"], 0, 600),
                row(&["sofa_two"], 0, 600),
                row(&["armchair"], 0, 300),
            ];
            if let Some(side) = room.first(&sofas, &inner, area < 20) {
                let sofa = room.pieces.first().map_or(room.rect, |p| p.rect);
                let tv = row(&["tv_unit"], 0, 300);
                room.wall_at(&tv, &[side.opposite()], Place::Across(sofa));
            }
            if area >= 20 {
                let _ = room.center(&Group::table(1), 300) || room.center(&Group::table(1), 100);
            }
            if area >= 24 {
                room.wall(&row(&["armchair"], 0, 300), &all, false);
            }
        }
        Use::Kitchen => kitchen(room, &all, area),
        Use::Bath => {
            let basins = [450, 250].map(|front| row(&["washbasin"], 0, front));
            // The tub needs the longest wall, but no bathroom is without a toilet.
            let spare = (room.pieces.clone(), room.free.clone());
            room.first(
                &[row(&["bathtub"], 0, 500), row(&["shower"], 0, 400)],
                &all,
                false,
            );
            if room.wall(&row(&["wc"], 0, 500), &all, false).is_none() {
                (room.pieces, room.free) = spare;
                room.wall(&row(&["wc"], 0, 450), &all, false);
            }
            room.first(&basins, &all, false);
        }
        // One for all, or one for wheelchairs.
        Use::Wc if area < 8 || room.rect.width().min(room.rect.depth()) < 2200 => {
            toilet(room, &short, &all);
        }
        Use::Wc => {
            let line = |family: &'static str, gap: Mm| {
                [4, 3, 2].map(|n| row(&[family].repeat(n), gap, 800))
            };
            let side = room.first(&line("wc", 520), &long, false);
            if let Some(side) = side {
                room.first(&line("washbasin", 200), &[side.opposite()], false);
            } else {
                toilet(room, &short, &all);
            }
        }
        Use::Office | Use::Consulting | Use::Laboratory if area < 40 => {
            desks(room, &all, &inner, use_ == Use::Consulting);
        }
        // A shared room: a bed, a wardrobe and a desk for each of two.
        Use::GuestRoom if shared => {
            for _ in 0..2 {
                room.wall(&row(&["bed_single", "nightstand"], 50, 500), &inner, false);
            }
            for _ in 0..2 {
                room.wall(&row(&["wardrobe"], 0, 600).tall(), &all, false);
            }
            for _ in 0..2 {
                room.wall(&Group::desk(), &all, false);
            }
        }
        Use::GuestRoom => {
            let double = row(&["nightstand", "bed_double", "nightstand"], 50, 600);
            room.first(&[double, row(&["bed_double"], 0, 600)], &inner, true);
            room.wall(&row(&["wardrobe"], 0, 600).tall(), &all, false);
            room.wall(&Group::desk(), &all, false);
            if area >= 24 {
                room.wall(&row(&["armchair"], 0, 300), &all, false);
            }
        }
        Use::Meeting => {
            for tables in [4, 3, 2, 1] {
                if room.center(&Group::table(tables), 700) {
                    break;
                }
            }
        }
        Use::Office | Use::OpenOffice | Use::Laboratory => {
            room.wall(&shelf, &inner, false);
            let mut pair = Group::desk();
            // Two desks face each other.
            pair.pieces.extend([
                ("desk", [0, 1200], true),
                ("office_chair", [400, 1800], false),
            ]);
            pair.depth = 2400;
            room.grid(&pair, [600, 1000], 24);
        }
        Use::Classroom => {
            let mut bench = Group::desk();
            bench.pieces = vec![
                ("desk", [0, 500], false),
                ("chair", [150, 0], true),
                ("chair", [800, 0], true),
            ];
            room.grid(&bench, [500, 400], 18);
        }
        Use::Library => {
            for _ in 0..4 {
                room.wall(&shelf, &all, false);
            }
            room.grid(&Group::table(1), [900, 900], 6);
        }
        // The counter faces the entrance, away from the windows; shelves along the other walls.
        Use::Shop => {
            let counter = Group::counter();
            let front = room.entrance();
            if let Some((side, door)) = front.filter(|(s, _)| !room.outer.contains(&s.opposite())) {
                room.wall_at(&counter, &[side.opposite()], Place::Across(door));
            }
            if room.pieces.is_empty() {
                let mut sides = inner.to_vec();
                sides.retain(|s| front.is_none_or(|(f, _)| f != *s));
                room.wall(&counter, &sides, true);
            }
            for _ in 0..4 {
                room.wall(&shelf, &inner, false);
            }
        }
        Use::MultiPurpose => room.grid(&Group::table(2), [900, 900], 16),
        Use::Waiting => {
            let chairs = [6, 4, 2].map(|n| row(&["chair"].repeat(n), 100, 700));
            for side in all {
                room.first(&chairs, &[side], true);
            }
        }
        Use::Lobby => {
            for side in inner {
                room.wall(&Group::sofa(), &[side], true);
            }
        }
        _ => {}
    }
}

/// One toilet, at a short wall where it can, and then a basin.
fn toilet(room: &mut Room, short: &[Side], all: &[Side]) {
    let wc = |front: Mm| Group::row(&["wc"], 0, front);
    let _ = room.wall(&wc(500), short, true).is_some()
        || room.wall(&wc(500), all, true).is_some()
        || room.wall(&wc(450), all, false).is_some();
    let basins = [450, 250].map(|front| Group::row(&["washbasin"], 0, front));
    room.first(&basins, all, false);
}

/// The kitchen units along a wall, and a table in a large kitchen.
fn kitchen(room: &mut Room, all: &[Side], area: Mm) {
    let row = Group::row;
    // One worktop: the cabinets close the gaps between the others.
    let runs = [
        &[1, 2, 2][..],
        &[1, 2, 1],
        &[1, 1, 1],
        &[0, 2, 0],
        &[0, 1, 0],
        &[0, 0, 0],
    ]
    .map(|cabinets| {
        let units = ["refrigerator", "sink_unit", "cooker"];
        let with = units.iter().zip(cabinets);
        with.flat_map(|(unit, n)| std::iter::once(*unit).chain(vec!["base_cabinet"; *n]))
            .collect::<Vec<_>>()
    });
    let small = vec!["sink_unit", "cooker"];
    for run in runs.iter().chain([&small]) {
        if room.wall(&row(run, 0, 900), all, false).is_some() {
            break;
        }
    }
    if area >= 9 {
        let _ = room.center(&Group::table(1), 300) || room.center(&Group::round(), 50);
    }
}

/// The desks of an office, or what a consulting room needs.
fn desks(room: &mut Room, all: &[Side], inner: &[Side], consulting: bool) {
    let row = Group::row;
    let area = room.rect.area() / 1_000_000;
    if consulting {
        room.wall(&row(&["bed_single"], 0, 500), inner, false);
        room.wall(&row(&["washbasin"], 0, 500), inner, false);
        room.wall(&row(&["base_cabinet"], 0, 500), inner, false);
    } else {
        room.wall(&row(&["bookshelf", "bookshelf"], 0, 600).tall(), all, false);
    }
    let desks = if consulting {
        1
    } else {
        (area / 10).clamp(1, 3)
    };
    for _ in 0..desks {
        room.wall(&Group::desk(), all, false);
    }
    if consulting {
        room.wall(&row(&["chair", "chair"], 100, 500), all, false);
    } else if area >= 14 {
        room.center(&Group::round(), 300);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;
    use crate::brief::{Brief, BuildingType};
    use archbuilder_model::family::library;

    #[test]
    fn pieces_have_the_size_of_the_type_that_is_placed() {
        for family in FAMILIES {
            let definition = library::definition(family, false).unwrap().unwrap();
            // A document lists the types by name, and the first one is placed.
            let first = definition.types.iter().map(|t| &t.name).min().unwrap();
            let sizes: Vec<Mm> = first.split('x').map(|v| v.parse().unwrap()).collect();
            // A round one has a diameter and a height.
            let depth = if sizes.len() < 3 { sizes[0] } else { sizes[1] };
            assert_eq!([sizes[0], depth], size(family), "{family}");
        }
    }

    #[test]
    fn furniture_stands_in_its_room_clear_of_doors_and_of_each_other() {
        for kind in BuildingType::ALL {
            let brief = Brief {
                building_type: *kind,
                ..Brief::default()
            };
            let plan = crate::plan(&brief).unwrap();
            for building in &plan.buildings {
                for storey in &building.storeys {
                    let (all, doors) = (pieces(storey), doors(storey));
                    for (i, piece) in all.iter().enumerate() {
                        let inside = storey.cells.iter().any(|c| {
                            let r = clear_rect(storey, c);
                            let p = piece.rect;
                            r.x0 <= p.x0 && p.x1 <= r.x1 && r.y0 <= p.y0 && p.y1 <= r.y1
                        });
                        assert!(inside, "{kind:?} {piece:?}");
                        assert!(!doors.iter().any(|d| d.overlaps(&piece.rect)));
                        // A chair goes under its table.
                        let seat = |f: &str| f.contains("chair");
                        assert!(!all.iter().skip(i + 1).any(|o| {
                            o.rect.overlaps(&piece.rect) && !seat(o.family) && !seat(piece.family)
                        }));
                    }
                    let count = |f: &str| all.iter().filter(|p| p.family == f).count();
                    let rooms = |u: Use| {
                        let of = storey.cells.iter().filter(|c| c.use_ == u);
                        of.map(|c| c.room).collect::<BTreeSet<_>>().len()
                    };
                    let beds = count("bed_double") + count("bed_single");
                    let sleeping = rooms(Use::Bedroom) + rooms(Use::GuestRoom);
                    assert!(beds >= sleeping, "{kind:?} {beds} {sleeping}");
                    assert!(count("wc") >= rooms(Use::Bath) + rooms(Use::Wc), "{kind:?}");
                    assert!(count("sink_unit") >= rooms(Use::Kitchen), "{kind:?}");
                    assert!(count("sofa_three") >= rooms(Use::Living), "{kind:?}");
                }
            }
        }
    }
}
