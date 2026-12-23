//! Furniture for the rooms of a plan: groups of pieces that belong together (a bed with its
//! nightstands, a table with its chairs), set against a wall or free in the room, clear of the
//! doors and with space to use them. A group that does not fit is left out.

use std::collections::BTreeSet;

use crate::geom::{Mm, Rect, Side};
use crate::plan::{Cell, StoreyPlan, Use};
use crate::{walls, walls::clear_rect};

/// The families of the starter library that are placed.
pub const FAMILIES: [&str; 27] = [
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
    "reception_desk",
    "sauna_bench",
    "server_rack",
    "wc",
    "washbasin",
    "shower",
    "bathtub",
    "base_cabinet",
    "sink_unit",
    "cooker",
    "refrigerator",
    "washing_machine",
];
/// The space a door needs on both of its sides.
pub const DOOR: Mm = 950;
/// The same in a room that the door opens out of.
const PASSAGE: Mm = 600;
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
        "reception_desk" => [1800, 800],
        "sauna_bench" => [1800, 1000],
        "server_rack" => [600, 1000],
        "wc" => [380, 680],
        "washbasin" => [600, 460],
        "shower" => [900, 900],
        "bathtub" => [1700, 750],
        "sink_unit" => [800, 600],
        "refrigerator" => [600, 650],
        "base_cabinet" => [400, 600],
        // Office chair, cooker, washing machine.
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

    /// The desk of a reception with a seat behind it, and `front` before it.
    fn reception(front: Mm) -> Self {
        Self {
            width: 1800,
            depth: 1400,
            front,
            tall: false,
            pieces: vec![
                ("reception_desk", [0, 0], false),
                ("office_chair", [600, 800], false),
            ],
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
    /// Whether a living room is where the dwelling eats.
    dines: bool,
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

    /// Sets every group against a wall, beside a corner, a door or another one; nothing when they
    /// do not all fit.
    fn all(&mut self, groups: &[Group], sides: &[Side]) -> bool {
        let Some((group, rest)) = groups.split_first() else {
            return true;
        };
        for &side in sides {
            let ends = |r: &Rect| {
                if side.vertical() {
                    [r.y0, r.y1]
                } else {
                    [r.x0, r.x1]
                }
            };
            let [from, to] = ends(&self.rect);
            let spare = to - from - group.width;
            let taken = self.free.iter().chain(self.pieces.iter().map(|p| &p.rect));
            let beside = taken.map(ends).flat_map(|[a, b]| [a - group.width, b]);
            let mut places: Vec<Mm> = beside.map(|at| at - from).chain([0, spare]).collect();
            places.retain(|at| (0..=spare).contains(at));
            places.sort_unstable();
            places.dedup();
            for along in places {
                let (body, front) = self.against(group, side, along);
                if !self.fits(&body, &front) {
                    continue;
                }
                let (pieces, free) = (self.pieces.len(), self.free.len());
                self.put(group, body, front, turns_of(side));
                if self.all(rest, sides) {
                    return true;
                }
                self.pieces.truncate(pieces);
                self.free.truncate(free);
            }
        }
        false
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

    /// Whether a circle of this size is free of furniture.
    fn has_circle(&self, size: Mm) -> bool {
        let (r, half) = (self.rect, size / 2);
        let at = |low: Mm, high: Mm| (low + half..=high - half).step_by(50);
        let clear = |x: Mm, y: Mm| {
            self.pieces.iter().all(|p| {
                let dx = (p.rect.x0 - x).max(x - p.rect.x1).max(0);
                let dy = (p.rect.y0 - y).max(y - p.rect.y1).max(0);
                dx * dx + dy * dy >= half * half
            })
        };
        at(r.x0, r.x1).any(|x| at(r.y0, r.y1).any(|y| clear(x, y)))
    }

    /// Puts a group at the wall across from the entrance, where a visitor sees it.
    fn facing_entrance(&mut self, group: &Group, inner: &[Side]) {
        let front = self.entrance();
        if let Some((side, door)) = front.filter(|(s, _)| !self.outer.contains(&s.opposite())) {
            self.wall_at(group, &[side.opposite()], Place::Across(door));
        }
        if self.pieces.is_empty() {
            let mut sides = inner.to_vec();
            sides.retain(|s| front.is_none_or(|(f, _)| f != *s));
            self.wall(group, &sides, true);
        }
    }

    /// A desk for who comes in, and seats to wait on.
    fn reception(&mut self, inner: &[Side]) {
        self.facing_entrance(&Group::reception(1000), inner);
        if self.pieces.is_empty() {
            self.facing_entrance(&Group::reception(700), &SIDES);
        }
        let seats = [
            Group::sofa(),
            Group::row(&["chair", "chair", "chair"], 100, 600),
            Group::row(&["chair", "chair"], 100, 500),
        ];
        self.first(&seats, inner, false);
    }

    /// Desks that face each other, up to three side by side: as many as the room takes.
    fn workplaces(&mut self) {
        let before = self.pieces.len();
        let mut best = Vec::new();
        for n in 1..=3 {
            let pairs = (0..n).flat_map(|i| {
                let x = 1400 * i;
                [
                    ("desk", [x, 500], false),
                    ("office_chair", [x + 400, 0], true),
                    ("desk", [x, 1200], true),
                    ("office_chair", [x + 400, 1800], false),
                ]
            });
            let group = Group {
                width: 1400 * n,
                depth: 2400,
                pieces: pairs.collect(),
                ..Group::desk()
            };
            for across in [
                self.rect.width() > self.rect.depth(),
                self.rect.width() <= self.rect.depth(),
            ] {
                self.rows(&group, [600, 1000], 24 / n, across);
                let placed = self.pieces.split_off(before);
                if placed.len() > best.len() {
                    best = placed;
                }
            }
        }
        self.pieces.extend(best);
    }

    /// Fills the room with rows of a group, with `aisle` between and around them.
    fn grid(&mut self, group: &Group, aisle: [Mm; 2], most: Mm) {
        // Rows stand across the long side, as a class looks along it.
        self.rows(group, aisle, most, self.rect.width() > self.rect.depth());
    }

    /// The same with the side the rows stand across; `across` for the width of the room.
    fn rows(&mut self, group: &Group, aisle: [Mm; 2], most: Mm, across: bool) {
        let r = self.rect;
        let count = |long: Mm, size: Mm, aisle: Mm| (long - aisle).max(0) / (size + aisle);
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
    pieces_clear(storey, &[])
}

/// The space of an outer door in the middle and of the width given, on both of its sides.
pub(crate) fn gate(side: Side, fixed: Mm, (at, width): (Mm, Mm)) -> Rect {
    let half = width / 2 + 50;
    if side.vertical() {
        Rect::new(fixed - DOOR, at - half, fixed + DOOR, at + half)
    } else {
        Rect::new(at - half, fixed - DOOR, at + half, fixed + DOOR)
    }
}

/// The furniture of a storey, clear of the `gates` too.
pub(crate) fn pieces_clear(storey: &StoreyPlan, gates: &[Rect]) -> Vec<Piece> {
    let mut doors = doors(storey, &outward(storey));
    doors.extend(gates);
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
            } else if ["Laundry", "Çamaşır"]
                .iter()
                .any(|n| cell.name.starts_with(n))
            {
                let row = [3, 2, 1].map(|n| Group::row(&["washing_machine"].repeat(n), 0, 700));
                let most = usize::from(cell.unit.is_some()) * 2;
                room.first(row.get(most..).unwrap_or(&[]), &SIDES, false);
            } else if let Some(special) = Special::of(&cell.name, cell.use_, cell.rect.area()) {
                special.furnish(&mut room, cell.use_);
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

/// Rooms whose name says more than their use.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Special {
    Servers,
    Sauna,
    Reception,
    /// Tables to eat at.
    Meals,
    /// Where the staff rests.
    Break,
    Cinema,
    /// A couch for the patient, never a table to sit around.
    Treatment,
    Laboratory,
    /// A bathroom or toilet in which a wheelchair turns.
    Accessible,
    Dressing,
    /// Sofas around low tables.
    Lounge,
}

const ACCESSIBLE: &[&str] = &[
    "accessible",
    "wheelchair",
    "disabled",
    "engelli",
    "erişilebilir",
];

/// Whether a wheelchair turns in a room of this name.
#[must_use]
pub fn is_accessible(name: &str) -> bool {
    let name = name.to_lowercase();
    ACCESSIBLE.iter().any(|w| name.contains(w))
}

/// The words of the names, in both languages.
const SPECIAL: [(Special, &[&str]); 11] = [
    (Special::Accessible, ACCESSIBLE),
    (Special::Dressing, &["dressing", "walk-in", "giyinme"]),
    (Special::Servers, &["server", "sunucu"]),
    (Special::Sauna, &["sauna"]),
    (
        Special::Reception,
        &[
            "reception",
            "registration",
            "danışma",
            "resepsiyon",
            "kayıt",
        ],
    ),
    (Special::Meals, &["breakfast", "kahvaltı"]),
    (
        Special::Break,
        &[
            "staff room",
            "staff lounge",
            "break room",
            "personel odası",
            "dinlenme odası",
            "personel dinlenme",
        ],
    ),
    (Special::Cinema, &["cinema", "sinema"]),
    (
        Special::Treatment,
        &["treatment", "tedavi", "x-ray", "röntgen"],
    ),
    (Special::Laboratory, &["laboratory", "laboratuvar"]),
    (
        Special::Lounge,
        &[
            "lounge",
            "common room",
            "ortak oda",
            "kat salonu",
            "ziyaretçi salonu",
            "dinlenme salonu",
            "dinlenme alanı",
        ],
    ),
];

impl Special {
    /// What a room of this name, use and area is.
    fn of(name: &str, use_: Use, area: Mm) -> Option<Self> {
        let name = name.to_lowercase();
        let called = |(_, words): &&(Self, &[&str])| words.iter().any(|w| name.contains(w));
        let (special, _) = SPECIAL.iter().find(called)?;
        // Wet rooms, corridors and the like keep the furniture of their use.
        let fits = match special {
            Self::Sauna => true,
            Self::Laboratory => use_ == Use::Laboratory && area < 45_000_000,
            Self::Accessible => matches!(use_, Use::Bath | Use::Wc),
            Self::Dressing => use_ == Use::Storage,
            _ => {
                use_.is_habitable()
                    || matches!(
                        use_,
                        Use::Lobby | Use::Technical | Use::Storage | Use::Services
                    )
            }
        };
        fits.then_some(*special)
    }

    #[allow(clippy::too_many_lines, reason = "one arm for each kind of room")]
    fn furnish(self, room: &mut Room, use_: Use) {
        let row = Group::row;
        let area = room.rect.area() / 1_000_000;
        let mut inner = SIDES;
        inner.sort_by_key(|s| room.outer.contains(s));
        let shelf = row(&["bookshelf", "bookshelf"], 0, 600).tall();
        match self {
            Self::Servers => {
                let racks = [6, 5, 4, 3, 2, 1].map(|n| row(&["server_rack"].repeat(n), 0, 900));
                room.first(&racks, &inner, false);
            }
            Self::Sauna => {
                let benches = [3, 2, 1].map(|n| row(&["sauna_bench"].repeat(n), 0, 500));
                for _ in 0..2 {
                    room.first(&benches, &inner, false);
                }
            }
            Self::Reception => room.reception(&inner),
            Self::Meals => {
                room.grid(&Group::table(1), [700, 700], 12);
                if room.pieces.is_empty() {
                    let _ = room.center(&Group::table(1), 100) || room.center(&Group::round(), 50);
                }
            }
            Self::Accessible => accessible(room, use_ == Use::Bath),
            Self::Dressing => {
                let wardrobes = [3, 2, 1].map(|n| row(&["wardrobe"].repeat(n), 0, 600).tall());
                for side in inner {
                    room.first(&wardrobes, &[side], false);
                }
            }
            Self::Lounge => {
                room.wall(&shelf, &inner, false);
                let seats = [
                    Group::sofa(),
                    row(&["sofa_two"], 0, 600),
                    row(&["armchair"], 0, 300),
                ];
                for i in 0..(area / 9).clamp(1, 6) {
                    // Armchairs between the sofas.
                    let from = if i % 3 == 2 { 2 } else { 0 };
                    room.first(seats.get(from..).unwrap_or(&[]), &SIDES, i == 0);
                }
                for _ in 0..(area / 25).min(3) {
                    room.center(&Group::round(), 500);
                }
            }
            Self::Break => {
                let sofas = [Group::sofa(), row(&["sofa_two"], 0, 600)];
                for _ in 0..(area / 25).clamp(1, 3) {
                    room.first(&sofas, &inner, false);
                }
                for _ in 0..(area / 18).clamp(1, 4) {
                    let _ = room.center(&Group::table(1), 200) || room.center(&Group::round(), 100);
                }
                room.wall(&row(&["wardrobe"], 0, 600).tall(), &inner, false);
            }
            Self::Cinema => {
                let sofas = [2, 1].map(|n| row(&["sofa_three"].repeat(n), 0, 600));
                if let Some(side) = room.first(&sofas, &inner, true) {
                    let sofa = room.pieces.first().map_or(room.rect, |p| p.rect);
                    let screen = [2, 1].map(|n| row(&["tv_unit"].repeat(n), 0, 300));
                    let across = Place::Across(sofa);
                    let _ = (screen.iter())
                        .any(|s| room.wall_at(s, &[side.opposite()], across).is_some());
                }
            }
            Self::Treatment => desks(room, &SIDES, &inner, true),
            Self::Laboratory => {
                room.wall(&shelf, &inner, false);
                room.wall(&row(&["washbasin"], 0, 500), &inner, false);
                for _ in 0..3 {
                    room.wall(&Group::desk(), &SIDES, false);
                }
            }
        }
    }
}

/// The furniture of one room: `rect` is its clear space, `outer` the sides with windows or without
/// a wall, `free` what must stay clear. `dines` tells whether one eats in a living room.
#[must_use]
pub fn of_room(
    rect: Rect,
    outer: BTreeSet<Side>,
    free: Vec<Rect>,
    (use_, dines): (Use, bool),
) -> Vec<Piece> {
    let mut room = Room {
        rect,
        outer,
        free,
        dines,
        pieces: Vec::new(),
    };
    furnish(&mut room, use_, false);
    room.pieces
}

/// Whether rooms of a use get furniture at all.
#[must_use]
pub fn has_furniture(use_: Use) -> bool {
    let usual = Rect::new(0, 0, 6500, 5500);
    !of_room(usual, BTreeSet::new(), Vec::new(), (use_, true)).is_empty()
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
        dines: dines(storey, cell),
        pieces: Vec::new(),
    }
}

/// Whether a dwelling eats in this living room: the largest beside its kitchen, without a dining
/// room.
fn dines(storey: &StoreyPlan, cell: &Cell) -> bool {
    let mut unit = storey.cells.iter().filter(|c| c.unit == cell.unit);
    let better = |c: &Cell| {
        c.use_ == Use::Living
            && (["Dining", "Yemek"].contains(&&*c.name) || c.rect.area() > cell.rect.area())
    };
    unit.clone().any(|c| c.use_ == Use::Kitchen) && !unit.any(better)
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

/// The doors, by their number, that open out of a bathroom or toilet: where the fixtures have no
/// place beside a leaf that opens into it.
#[must_use]
pub fn outward(storey: &StoreyPlan) -> Vec<usize> {
    let inward = doors(storey, &[]);
    let lacks = |cell: &Cell, doors: &[Rect]| {
        let mut room = room(storey, cell, doors);
        if let Some(Special::Accessible) = Special::of(&cell.name, cell.use_, 0) {
            // The leaf never takes the place in which a wheelchair turns.
            return !accessible_fits(&mut room, cell.use_ == Use::Bath);
        }
        furnish(&mut room, cell.use_, false);
        let has = |f: &str| room.pieces.iter().any(|p| p.family == f);
        let washes = cell.use_ != Use::Bath || has("shower") || has("bathtub");
        !(washes && has("wc") && has("washbasin"))
    };
    let wet = storey.cells.iter().enumerate();
    wet.filter(|(_, c)| matches!(c.use_, Use::Bath | Use::Wc))
        .filter(|(_, c)| lacks(c, &inward))
        .flat_map(|(i, c)| {
            let all = storey.doors.iter().enumerate();
            let into: Vec<usize> = all.filter(|(_, d)| d.to == Some(i)).map(|d| d.0).collect();
            let better = !lacks(c, &doors(storey, &into));
            into.into_iter().filter(move |_| better)
        })
        .collect()
}

/// The space the doors of a storey need, on both of their sides. Those that open `out` of the
/// room they lead to need less in it.
fn doors(storey: &StoreyPlan, out: &[usize]) -> Vec<Rect> {
    let runs = walls::walls(storey);
    let balconies: Vec<_> = storey.balconies.iter().map(walls::balcony_door).collect();
    storey
        .doors
        .iter()
        .chain(&balconies)
        .enumerate()
        .filter_map(|(i, door)| {
            let edge = walls::door_edge(storey, door)?;
            let (_, at, width) = walls::seat(&runs, &[], edge, door)?;
            let (side, fixed, ..) = edge;
            let half = width / 2 + 50;
            // The door leads toward its side.
            let into = if out.contains(&i) { PASSAGE } else { DOOR };
            let [low, high] = if side.upward() {
                [DOOR, into]
            } else {
                [into, DOOR]
            };
            Some(if side.vertical() {
                Rect::new(fixed - low, at - half, fixed + high, at + half)
            } else {
                Rect::new(at - half, fixed - low, at + half, fixed + high)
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
            if !(room.dines && area >= 12 && sofa_and_table(room, &inner)) {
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
                    let _ =
                        room.center(&Group::table(1), 300) || room.center(&Group::table(1), 100);
                }
            }
            if area >= 24 {
                // A way stays free around the chairs at the table.
                let tables = room.pieces.iter().filter(|p| p.family == "dining_table");
                let around = tables.filter_map(|p| p.rect.inset(-1000));
                room.free.extend(around.collect::<Vec<_>>());
                room.wall(&row(&["armchair"], 0, 300), &all, false);
            }
        }
        Use::Kitchen => kitchen(room, &all, area),
        Use::Bath => bath(room, &short, &all),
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
            room.workplaces();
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
        Use::Library => library(room, &shelf, area),
        // The counter faces the entrance, away from the windows; shelves along the other walls.
        Use::Shop => {
            room.facing_entrance(&Group::counter(), &inner);
            for _ in 0..4 {
                room.wall(&shelf, &inner, false);
            }
            // Shelves back to back stand free in a large shop.
            if area >= 30 {
                room.grid(&island(), [1200, 1200], 8);
            }
        }
        Use::Archive => {
            for _ in 0..6 {
                room.wall(&shelf, &inner, false);
            }
        }
        Use::MultiPurpose => room.grid(&Group::table(2), [900, 900], 16),
        Use::Waiting => {
            // A seat for each 2 m², in rows across from each other.
            let chairs = [6, 4, 2].map(|n| row(&["chair"].repeat(n), 100, 700));
            let rows = usize::try_from((area / 12).clamp(1, 3)).unwrap_or(1);
            for side in all.into_iter().take(rows) {
                room.first(&chairs, &[side], true);
            }
            if area >= 30 {
                room.center(&Group::sofa(), 300);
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

/// A sofa with the television and the dining table beside them, not between them; in a small room
/// the television is at the wall beside the sofa. Nothing when they have no place together.
fn sofa_and_table(room: &mut Room, sides: &[Side]) -> bool {
    let sofas = [
        Group::sofa(),
        Group::row(&["sofa_three"], 0, 600),
        Group::row(&["sofa_two"], 0, 600),
    ];
    let tables = [
        (Group::table(1), 300),
        (Group::table(1), 100),
        (Group::round(), 200),
    ];
    let tv = Group::row(&["tv_unit"], 0, 300);
    for across in [true, false] {
        for sofa in &sofas {
            for (table, margin) in &tables {
                for &side in sides {
                    let (long, deep) = if side.vertical() {
                        (room.rect.depth(), room.rect.width())
                    } else {
                        (room.rect.width(), room.rect.depth())
                    };
                    let spare = long - sofa.width;
                    for along in [0, spare, spare / 2] {
                        let (body, front) = room.against(sofa, side, along);
                        if spare < 0 || !room.fits(&body, &front) {
                            continue;
                        }
                        let free = room.free.len();
                        room.put(sofa, body, front, turns_of(side));
                        let view = Group {
                            depth: deep,
                            ..sofa.clone()
                        };
                        let view = room.against(&view, side, along).0;
                        let mut beside = SIDES.to_vec();
                        beside.retain(|s| s.vertical() != side.vertical());
                        let done = if across {
                            let at = Place::Across(body);
                            let seen = room.wall_at(&tv, &[side.opposite()], at).is_some();
                            room.free.push(view);
                            seen && room.center(table, *margin)
                        } else {
                            room.center(table, *margin) && room.wall(&tv, &beside, false).is_some()
                        };
                        if done {
                            return true;
                        }
                        room.pieces.clear();
                        room.free.truncate(free);
                    }
                }
            }
        }
    }
    false
}

/// Shelves along the walls and tables to read at.
fn library(room: &mut Room, shelf: &Group, area: Mm) {
    for _ in 0..(area / 6).clamp(4, 14) {
        room.wall(shelf, &SIDES, false);
    }
    // Shelves back to back stand in one half of a large library, tables in the other.
    let whole = room.rect;
    if area >= 40 {
        let Rect { x0, y0, x1, y1 } = whole;
        let (x, y) = ((x0 + x1) / 2, (y0 + y1) / 2);
        let halves = if whole.width() > whole.depth() {
            [Rect::new(x0, y0, x, y1), Rect::new(x, y0, x1, y1)]
        } else {
            [Rect::new(x0, y0, x1, y), Rect::new(x0, y, x1, y1)]
        };
        room.rect = halves[0];
        room.grid(&island(), [1200, 1200], 12);
        room.rect = halves[1];
    }
    room.grid(&Group::table(1), [900, 900], 8);
    room.rect = whole;
}

/// Shelves back to back.
fn island() -> Group {
    let mut island = Group::row(&["bookshelf", "bookshelf"], 0, 0);
    island.pieces.extend([
        ("bookshelf", [0, 300], true),
        ("bookshelf", [800, 300], true),
    ]);
    island.depth = 600;
    island
}

/// A toilet with free space beside it, a basin, a shower without a tub in a bathroom, and a place
/// in which a wheelchair turns.
fn accessible(room: &mut Room, washes: bool) {
    if accessible_fits(room, washes) {
        return;
    }
    let one = |family: &'static str, front| Group::row(&[family], 0, front);
    let sets = [
        vec![one("shower", 400), one("wc", 500), one("washbasin", 450)],
        vec![one("shower", 300), one("wc", 450), one("washbasin", 250)],
        vec![one("wc", 450), one("washbasin", 250)],
    ];
    let from = if washes { 0 } else { 2 };
    let _ = sets.iter().skip(from).any(|set| room.all(set, &SIDES));
}

/// The same, or nothing when they have no place together.
fn accessible_fits(room: &mut Room, washes: bool) -> bool {
    /// The free space beside the toilet, and what it keeps from the wall at its other side.
    const BESIDE: Mm = 900;
    const WALL: Mm = 260;
    const TURN: Mm = 1500;
    let toilet = |low: bool| Group {
        width: WALL + 380 + BESIDE,
        depth: 680,
        front: 600,
        tall: false,
        pieces: vec![("wc", [if low { WALL } else { BESIDE }, 0], false)],
    };
    let one = |family: &'static str| Group::row(&[family], 0, 500);
    // The wall with the door comes last: columns stand in the walls of a corridor.
    let r = room.rect;
    let mut sides = SIDES;
    sides.sort_by_key(|side| {
        room.free.iter().any(|f| match side {
            Side::North => f.y0 < r.y1 && r.y1 < f.y1,
            Side::South => f.y0 < r.y0 && r.y0 < f.y1,
            Side::West => f.x0 < r.x0 && r.x0 < f.x1,
            Side::East => f.x0 < r.x1 && r.x1 < f.x1,
        })
    });
    for toilet in [toilet(true), toilet(false)] {
        for side in sides {
            let long = if side.vertical() {
                room.rect.depth()
            } else {
                room.rect.width()
            };
            let spare = long - toilet.width;
            for along in [0, spare] {
                let (body, front) = room.against(&toilet, side, along);
                if spare < 0 || !room.fits(&body, &front) {
                    continue;
                }
                let kept = room.free.len();
                room.put(&toilet, body, front, turns_of(side));
                // Nothing else stands beside the toilet.
                room.free.push(body);
                let mut rest = vec![one("washbasin")];
                if washes {
                    rest.push(one("shower"));
                }
                if room.all(&rest, &sides) && room.has_circle(TURN) {
                    return true;
                }
                room.pieces.clear();
                room.free.truncate(kept);
            }
        }
    }
    false
}

/// The tub or the shower at the longest wall that takes it, a toilet and a basin; no bathroom is
/// without one of them where they can stand together.
fn bath(room: &mut Room, short: &[Side], all: &[Side]) {
    let one = |family: &'static str, front| Group::row(&[family], 0, front);
    let empty = (room.pieces.clone(), room.free.clone());
    if room
        .first(&[one("bathtub", 500), one("shower", 400)], all, false)
        .is_some()
        && room.wall(&one("wc", 500), all, false).is_some()
        && room
            .first(&[450, 250].map(|f| one("washbasin", f)), all, false)
            .is_some()
    {
        return;
    }
    (room.pieces, room.free) = empty;
    let sets = [
        ("bathtub", 500, 500, 450),
        ("shower", 400, 500, 450),
        ("shower", 400, 450, 250),
    ];
    let sets = sets
        .map(|(wash, front, wc, basin)| [one(wash, front), one("wc", wc), one("washbasin", basin)]);
    if !sets.iter().any(|set| room.all(set, all)) {
        toilet(room, short, all);
    }
}

/// One toilet, at a short wall where it can, and then a basin.
fn toilet(room: &mut Room, short: &[Side], all: &[Side]) {
    let set = |front| [("wc", 450), ("washbasin", front)].map(|(f, d)| Group::row(&[f], 0, d));
    let wc = |front: Mm| Group::row(&["wc"], 0, front);
    let empty = (room.pieces.clone(), room.free.clone());
    let _ = room.wall(&wc(500), short, true).is_some()
        || room.wall(&wc(500), all, true).is_some()
        || room.wall(&wc(450), all, false).is_some();
    let basins = [450, 250].map(|front| Group::row(&["washbasin"], 0, front));
    if room.first(&basins, all, false).is_none() {
        let placed = std::mem::replace(&mut room.pieces, empty.0);
        let used = std::mem::replace(&mut room.free, empty.1);
        if !(room.all(&set(450), all) || room.all(&set(250), all)) {
            (room.pieces, room.free) = (placed, used);
        }
    }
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
        // The refrigerator is the deepest.
        if room
            .first(&[900, 850].map(|front| row(run, 0, front)), all, false)
            .is_some()
        {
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
                    let (all, doors) = (pieces(storey), doors(storey, &outward(storey)));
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

    #[test]
    fn rooms_are_furnished_by_what_their_name_says() {
        let brief: Brief = serde_json::from_value(serde_json::json!({
            "building_type": "clinic", "storeys": 2, "gross_area": 900,
            "rooms": [
                {"use": "laboratory", "name": "X-ray room", "area": 20},
                {"use": "technical", "name": "Server room"},
                {"use": "multi_purpose", "name": "Breakfast room", "area": 24},
                {"use": "bath", "name": "Sauna", "area": 9},
            ],
        }))
        .unwrap();
        let rules = crate::rules::Rules::named("default").unwrap();
        let plan = crate::plan_with(&brief, &rules).unwrap();
        for (name, has) in [
            ("X-ray room", "bed_single"),
            ("Treatment room", "bed_single"),
            ("Server room", "server_rack"),
            ("Breakfast room", "dining_table"),
            ("Sauna", "sauna_bench"),
            ("Entrance and registration", "reception_desk"),
            ("Staff room", "dining_table"),
            ("Archive", "bookshelf"),
        ] {
            let mut found = false;
            for storey in &plan.buildings[0].storeys {
                let all = pieces(storey);
                for cell in storey.cells.iter().filter(|c| c.name.starts_with(name)) {
                    let here = all.iter().filter(|p| cell.rect.contains(p.rect.center()));
                    let here: Vec<&str> = here.map(|p| p.family).collect();
                    assert!(here.contains(&has), "{name}: {here:?}");
                    let table = here.iter().any(|f| f.ends_with("_table"));
                    assert!(!(has == "bed_single" && table), "{name}: {here:?}");
                    found = true;
                }
            }
            assert!(found, "no {name}");
        }
    }

    /// Every bathroom, toilet, kitchen and laundry of a dwelling has what makes it one, and every
    /// dwelling a table to eat at.
    #[test]
    fn dwellings_have_their_fixtures() {
        for (kind, more) in [
            ("house", "{}"),
            ("house", r#"{"shape":"l","storeys":1}"#),
            (
                "house",
                r#"{"attached":"row","site":{"width":6,"depth":25}}"#,
            ),
            (
                "house",
                r#"{"attached":"twin","site":{"width":11,"depth":22}}"#,
            ),
            ("apartment", "{}"),
            ("apartment", r#"{"units":10,"storeys":5}"#),
            ("apartment", r#"{"units":24,"storeys":3,"shape":"l"}"#),
            (
                "apartment",
                r#"{"units":4,"storeys":4,"site":{"width":15,"depth":25}}"#,
            ),
            (
                "apartment",
                r#"{"attached":"row","site":{"width":9,"depth":26}}"#,
            ),
            (
                "apartment",
                r#"{"attached":"row","site":{"width":14,"depth":26}}"#,
            ),
            ("hotel", "{}"),
        ] {
            for rules in ["default", "tr"] {
                let mut brief: serde_json::Value = serde_json::from_str(more).unwrap();
                brief["building_type"] = kind.into();
                brief["rules"] = rules.into();
                brief["language"] = "en".into();
                let brief: Brief = serde_json::from_value(brief).unwrap();
                let plan = crate::plan(&brief).unwrap();
                for storey in plan.buildings.iter().flat_map(|b| &b.storeys) {
                    let all = pieces(storey);
                    let has = |room: u32, families: &[&str]| {
                        let own = |p: &Piece| {
                            let mut cells = storey.cells.iter().filter(|c| c.room == room);
                            cells.any(|c| c.rect.contains(p.rect.center()))
                        };
                        all.iter().any(|p| families.contains(&p.family) && own(p))
                    };
                    for cell in &storey.cells {
                        let need: &[&[&str]] = match cell.use_ {
                            Use::Bath => &[&["shower", "bathtub"], &["wc"], &["washbasin"]],
                            Use::Wc => &[&["wc"], &["washbasin"]],
                            Use::Kitchen => &[&["sink_unit"], &["cooker"], &["refrigerator"]],
                            Use::Storage if cell.name == "Laundry" => &[&["washing_machine"]],
                            Use::Living if kind == "apartment" => {
                                &[&["dining_table", "round_table"]]
                            }
                            _ => &[],
                        };
                        for one in need {
                            let name = &cell.name;
                            assert!(
                                has(cell.room, one),
                                "{more} {rules}: {name} without {one:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}
