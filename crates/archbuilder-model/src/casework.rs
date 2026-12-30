//! Made-to-measure cabinets: columns beside each other, each with cells over each other that hold
//! shelves, drawers or a hanging rail behind doors or open. From the design come the panels it is
//! built of, the list they are cut by, how they lie on the boards, and the fittings.
//!
//! A cabinet stands with its front at y = 0 and its left side at x = 0; all sizes are in meters.

use serde::{Deserialize, Serialize};

/// The most columns of a cabinet.
pub const MOST_COLUMNS: usize = 8;
/// The most cells of a cabinet.
pub const MOST_CELLS: usize = 32;
/// The most shelves or drawers of a cell.
pub const MOST_IN_CELL: u32 = 12;
/// The widths, the depths and the heights a cabinet may have.
pub const WIDTH_RANGE: (f64, f64) = (0.2, 6.0);
/// See [`WIDTH_RANGE`].
pub const DEPTH_RANGE: (f64, f64) = (0.12, 1.2);
/// See [`WIDTH_RANGE`].
pub const HEIGHT_RANGE: (f64, f64) = (0.2, 3.2);
/// The thicknesses of its boards.
pub const BOARD_RANGE: (f64, f64) = (0.01, 0.04);
/// The heights of its plinth.
pub const PLINTH_RANGE: (f64, f64) = (0.0, 0.4);
/// The thickness of the back and of the bottoms of the drawers.
pub const BACK: f64 = 0.008;
/// The free space around a door or the front of a drawer.
const GAP: f64 = 0.0015;
/// How far a loose shelf stays behind the front of the body.
const SHELF_BACK: f64 = 0.02;
/// How far the plinth stands back.
const PLINTH_BACK: f64 = 0.05;
/// The room a drawer needs on either side for its runner, under it and behind it.
const RUNNER: f64 = 0.013;
const UNDER: f64 = 0.02;
const BEHIND: f64 = 0.05;
/// The least a cell must be wide and high inside.
const LEAST: f64 = 0.05;
/// The diameter of a hanging rail and how far under the top of its cell it hangs.
const RAIL: f64 = 0.025;
const RAIL_UNDER: f64 = 0.06;

/// What a cell holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Inside {
    /// Loose shelves; none leaves it empty.
    #[default]
    Shelves,
    /// Drawers over each other.
    Drawers,
    /// A rail to hang clothes on.
    Rail,
}

/// A cell of a column.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cell {
    /// Its share of the height of the column.
    #[serde(rename = "h")]
    pub share: f64,
    /// What it holds.
    #[serde(rename = "k", default)]
    pub inside: Inside,
    /// The number of shelves or drawers.
    #[serde(rename = "n", default)]
    pub count: u32,
    /// Its doors: none, one or two.
    #[serde(rename = "d", default)]
    pub doors: u32,
}

/// A column, its cells from the top down.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    /// Its share of the width.
    #[serde(rename = "w")]
    pub share: f64,
    /// Its cells.
    #[serde(rename = "c")]
    pub cells: Vec<Cell>,
}

/// A cabinet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cabinet {
    /// Its width.
    pub width: f64,
    /// Its depth with the doors.
    pub depth: f64,
    /// Its height with the plinth.
    pub height: f64,
    /// The height of the plinth; 0 for one that hangs or stands on its bottom.
    pub plinth: f64,
    /// The thickness of the boards.
    pub board: f64,
    /// Its columns from the left.
    pub columns: Vec<Column>,
}

impl Default for Cabinet {
    fn default() -> Self {
        let cell = |share, inside, count, doors| Cell {
            share,
            inside,
            count,
            doors,
        };
        Self {
            width: 1.8,
            depth: 0.6,
            height: 2.2,
            plinth: 0.08,
            board: 0.018,
            columns: vec![
                Column {
                    share: 1.0,
                    cells: vec![
                        cell(1.0, Inside::Shelves, 0, 2),
                        cell(4.0, Inside::Rail, 0, 2),
                    ],
                },
                Column {
                    share: 1.0,
                    cells: vec![
                        cell(3.0, Inside::Shelves, 3, 2),
                        cell(2.0, Inside::Drawers, 3, 0),
                    ],
                },
            ],
        }
    }
}

/// What a panel is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// A side of the body.
    Side,
    /// The top.
    Top,
    /// The bottom.
    Bottom,
    /// An upright panel between two columns.
    Divider,
    /// A panel between two cells.
    Fixed,
    /// A loose shelf.
    Shelf,
    /// The back.
    Back,
    /// The plinth.
    Plinth,
    /// A door.
    Door,
    /// The front of a drawer.
    DrawerFront,
    /// A side of a drawer.
    DrawerSide,
    /// The front or back board of the box of a drawer.
    DrawerEnd,
    /// The bottom of a drawer.
    DrawerBottom,
}

/// The boards panels are cut from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stock {
    /// Those of the body.
    Body,
    /// Those of the doors and fronts.
    Front,
    /// The thin ones.
    Thin,
}

impl Kind {
    /// Its name in reports.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Side => "side",
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::Divider => "divider",
            Self::Fixed => "fixed_shelf",
            Self::Shelf => "shelf",
            Self::Back => "back",
            Self::Plinth => "plinth",
            Self::Door => "door",
            Self::DrawerFront => "drawer_front",
            Self::DrawerSide => "drawer_side",
            Self::DrawerEnd => "drawer_end",
            Self::DrawerBottom => "drawer_bottom",
        }
    }

    /// The board it is cut from.
    #[must_use]
    pub const fn stock(self) -> Stock {
        match self {
            Self::Door | Self::DrawerFront => Stock::Front,
            Self::Back | Self::DrawerBottom => Stock::Thin,
            _ => Stock::Body,
        }
    }

    /// The length of its edges that show, for a panel of `length` by `width`.
    #[must_use]
    pub fn band(self, length: f64, width: f64) -> f64 {
        match self {
            Self::Door | Self::DrawerFront => 2.0 * (length + width),
            Self::Back | Self::DrawerBottom | Self::Plinth => 0.0,
            _ => length,
        }
    }
}

impl Stock {
    /// Its name in reports.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Body => "body",
            Self::Front => "front",
            Self::Thin => "thin",
        }
    }
}

/// A span along an axis.
type Span = (f64, f64);

/// A panel at its place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Panel {
    /// What it is.
    pub kind: Kind,
    /// Its spans along the width, the depth and the height.
    pub at: [Span; 3],
    /// Its size along the grain and across it.
    pub cut: [f64; 2],
    /// Its thickness.
    pub thick: f64,
    /// Whether it is drawn: the boxes of the drawers are only cut.
    pub shown: bool,
}

/// The fittings of a cabinet.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Fittings {
    /// Hinges of doors.
    pub hinges: u32,
    /// Handles of doors and drawers.
    pub handles: u32,
    /// Pairs of runners of drawers.
    pub runners: u32,
    /// Pins under loose shelves.
    pub pins: u32,
    /// The length of the hanging rails.
    pub rail: f64,
}

impl Fittings {
    /// Adds `other`.
    pub fn add(&mut self, other: &Self) {
        self.hinges += other.hinges;
        self.handles += other.handles;
        self.runners += other.runners;
        self.pins += other.pins;
        self.rail += other.rail;
    }
}

/// What a cabinet is built of.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Made {
    /// The panels.
    pub panels: Vec<Panel>,
    /// The hanging rails and the handles, as boxes: their spans along the three axes.
    pub metal: Vec<[Span; 3]>,
    /// The fittings.
    pub fittings: Fittings,
}

/// The hinges of a door `high` meters high.
fn hinges(high: f64) -> u32 {
    match high {
        h if h <= 0.9 => 2,
        h if h <= 1.6 => 3,
        h if h <= 2.0 => 4,
        _ => 5,
    }
}

fn within(v: f64, (low, high): Span) -> bool {
    (low..=high).contains(&v)
}

/// The spans `shares` take of `whole` with `between` from one to the next.
fn split(whole: Span, shares: &[f64], between: f64) -> Vec<Span> {
    #[allow(clippy::cast_precision_loss, reason = "a handful of cells")]
    let gaps = shares.len().saturating_sub(1) as f64 * between;
    let free = whole.1 - whole.0 - gaps;
    let sum: f64 = shares.iter().sum();
    let mut at = whole.0;
    shares
        .iter()
        .map(|s| {
            let from = at;
            at += free * s / sum + between;
            (from, at - between)
        })
        .collect()
}

impl Cabinet {
    /// Whether it can be built: every size in its range and every cell with some room inside.
    #[must_use]
    pub fn valid(&self) -> bool {
        let cells: usize = self.columns.iter().map(|c| c.cells.len()).sum();
        let shares = || {
            let cells = self.columns.iter().flat_map(|c| &c.cells).map(|c| c.share);
            self.columns.iter().map(|c| c.share).chain(cells)
        };
        let sound = within(self.width, WIDTH_RANGE)
            && within(self.depth, DEPTH_RANGE)
            && within(self.height, HEIGHT_RANGE)
            && within(self.plinth, PLINTH_RANGE)
            && within(self.board, BOARD_RANGE)
            && (1..=MOST_COLUMNS).contains(&self.columns.len())
            && cells <= MOST_CELLS
            && self.columns.iter().all(|c| !c.cells.is_empty())
            && shares().all(|s| (0.01..=100.0).contains(&s))
            && self.columns.iter().flat_map(|c| &c.cells).all(|c| {
                c.doors <= 2
                    && c.count <= MOST_IN_CELL
                    && (c.inside != Inside::Drawers || c.count > 0)
            });
        sound
            && self.places().iter().all(|(cell, [x, z])| {
                let least = match cell.inside {
                    // A drawer needs its front, its runner and a little depth.
                    Inside::Drawers => f64::from(cell.count) * 0.08,
                    Inside::Shelves => f64::from(cell.count + 1) * LEAST,
                    Inside::Rail => 0.3,
                };
                x.1 - x.0 >= LEAST * 2.0 && z.1 - z.0 >= least.max(LEAST)
            })
    }

    /// The depths the body begins and its back begins at.
    fn body(&self) -> Span {
        (self.board, self.depth - BACK)
    }

    /// The inside of the columns along the width.
    fn columns_at(&self) -> Vec<Span> {
        let shares: Vec<f64> = self.columns.iter().map(|c| c.share).collect();
        split((self.board, self.width - self.board), &shares, self.board)
    }

    /// The inside of a column along the height.
    fn inner(&self) -> Span {
        (self.plinth + self.board, self.height - self.board)
    }

    /// Every cell with its inside along the width and the height.
    #[must_use]
    pub fn places(&self) -> Vec<(Cell, [Span; 2])> {
        let mut out = Vec::new();
        for (column, x) in self.columns.iter().zip(self.columns_at()) {
            // From the bottom up.
            let cells: Vec<Cell> = column.cells.iter().rev().copied().collect();
            let shares: Vec<f64> = cells.iter().map(|c| c.share).collect();
            for (cell, z) in cells
                .into_iter()
                .zip(split(self.inner(), &shares, self.board))
            {
                out.push((cell, [x, z]));
            }
        }
        out
    }

    /// The panels and fittings it is built of.
    #[must_use]
    pub fn made(&self) -> Made {
        let (t, w, h) = (self.board, self.width, self.height);
        let (front, back) = self.body();
        let deep = (front, back);
        let depth = back - front;
        let inner = self.inner();
        let mut out = Made::default();
        let mut add = |kind, at: [Span; 3], cut| {
            out.panels.push(Panel {
                kind,
                at,
                cut,
                thick: t,
                shown: true,
            });
        };
        for x in [(0.0, t), (w - t, w)] {
            add(Kind::Side, [x, deep, (0.0, h)], [h, depth]);
        }
        let across = (t, w - t);
        let wide = w - 2.0 * t;
        add(Kind::Top, [across, deep, (h - t, h)], [wide, depth]);
        let bottom = (self.plinth, self.plinth + t);
        add(Kind::Bottom, [across, deep, bottom], [wide, depth]);
        if self.plinth > 0.0 {
            let at = (front + PLINTH_BACK, front + PLINTH_BACK + t);
            add(
                Kind::Plinth,
                [across, at, (0.0, self.plinth)],
                [wide, self.plinth],
            );
        }
        for pair in self.columns_at().windows(2) {
            let x = (pair[0].1, pair[1].0);
            add(Kind::Divider, [x, deep, inner], [inner.1 - inner.0, depth]);
        }
        let places = self.places();
        for pair in places.windows(2) {
            let ([x, below], [other, _]) = (pair[0].1, pair[1].1);
            // Only between cells of one column.
            if (x.0 - other.0).abs() < 1.0e-9 {
                let z = (below.1, below.1 + t);
                add(Kind::Fixed, [x, deep, z], [x.1 - x.0, depth]);
            }
        }
        out.panels.push(Panel {
            kind: Kind::Back,
            at: [(0.0, w), (back, self.depth), (self.plinth, h)],
            cut: [h - self.plinth, w],
            thick: BACK,
            shown: true,
        });
        for (cell, place) in places {
            self.fill(cell, place, &mut out);
        }
        out
    }

    /// The panels in and before the cell at `x` and `z`.
    #[allow(clippy::too_many_lines, reason = "one step after the other")]
    fn fill(&self, cell: Cell, [x, z]: [Span; 2], out: &mut Made) {
        let t = self.board;
        let (front, back) = self.body();
        let (wide, high) = (x.1 - x.0, z.1 - z.0);
        // A front covers half of the panels around its cell, and all of an outer one.
        let half = |v: f64, edge: f64, side: f64| {
            let by = if (v + side * t - edge).abs() < 1.0e-6 {
                t
            } else {
                t / 2.0
            };
            v + side * (by - GAP)
        };
        let fx = (half(x.0, 0.0, -1.0), half(x.1, self.width, 1.0));
        let fz = (half(z.0, self.plinth, -1.0), half(z.1, self.height, 1.0));
        let mut plate = |kind, at: [Span; 3], cut| {
            out.panels.push(Panel {
                kind,
                at,
                cut,
                thick: t,
                shown: true,
            });
        };
        let mut handles: Vec<[Span; 3]> = Vec::new();
        match cell.inside {
            Inside::Shelves => {
                let deep = (front + SHELF_BACK, back);
                let shares = vec![1.0; cell.count as usize + 1];
                for pair in split(z, &shares, t).windows(2) {
                    let at = [(x.0 + 0.001, x.1 - 0.001), deep, (pair[0].1, pair[1].0)];
                    plate(Kind::Shelf, at, [wide - 0.002, deep.1 - deep.0]);
                    out.fittings.pins += 4;
                }
            }
            Inside::Rail => {
                let (y, top) = (f64::midpoint(front, back), z.1 - RAIL_UNDER);
                out.metal
                    .push([x, (y - RAIL / 2.0, y + RAIL / 2.0), (top - RAIL, top)]);
                out.fittings.rail += wide;
            }
            Inside::Drawers => {
                // Behind doors the fronts stay inside.
                let hidden = cell.doors > 0;
                let (fx, fz) = if hidden {
                    ((x.0 + 2.0 * GAP, x.1 - 2.0 * GAP), z)
                } else {
                    (fx, fz)
                };
                let y = if hidden {
                    (front + 0.01, front + 0.01 + t)
                } else {
                    (0.0, t)
                };
                let shares = vec![1.0; cell.count as usize];
                for f in split(fz, &shares, 2.0 * GAP) {
                    let cut = [fx.1 - fx.0, f.1 - f.0];
                    plate(Kind::DrawerFront, [fx, y, f], cut);
                    handles.push(handle(f64::midpoint(fx.0, fx.1), f.1 - 0.04, y.0, false));
                    out.fittings.runners += 1;
                }
                // Their boxes, all of one size.
                let (long, over) = (back - y.1 - BEHIND, high / f64::from(cell.count));
                let (box_wide, box_high) = (wide - 2.0 * RUNNER, (over - 2.0 * UNDER).min(0.25));
                let none = [(0.0, 0.0); 3];
                for _ in 0..cell.count {
                    for (kind, thick, cut, times) in [
                        (Kind::DrawerSide, t, [long, box_high], 2),
                        (Kind::DrawerEnd, t, [box_wide - 2.0 * t, box_high], 2),
                        (Kind::DrawerBottom, BACK, [long, box_wide], 1),
                    ] {
                        out.panels.extend(std::iter::repeat_n(
                            Panel {
                                kind,
                                at: none,
                                cut,
                                thick,
                                shown: false,
                            },
                            times,
                        ));
                    }
                }
            }
        }
        if cell.doors > 0 {
            let mut plate = |at: [Span; 3], cut| {
                out.panels.push(Panel {
                    kind: Kind::Door,
                    at,
                    cut,
                    thick: t,
                    shown: true,
                });
            };
            let shares = vec![1.0; cell.doors as usize];
            let leaves = split(fx, &shares, 2.0 * GAP);
            for (k, leaf) in leaves.iter().enumerate() {
                let tall = fz.1 - fz.0;
                plate([*leaf, (0.0, t), fz], [tall, leaf.1 - leaf.0]);
                // The hinges are outside: a single door opens at its right edge.
                let edge = if k == 0 { leaf.1 - 0.04 } else { leaf.0 + 0.04 };
                let middle =
                    f64::midpoint(fz.0, fz.1).clamp(fz.0 + 0.1, (fz.1 - 0.1).max(fz.0 + 0.1));
                handles.push(handle(edge, middle, 0.0, true));
                out.fittings.hinges += hinges(tall);
            }
        }
        out.fittings.handles += u32::try_from(handles.len()).unwrap_or(0);
        out.metal.extend(handles);
    }
}

/// A bar handle about `x` and `z` before a front at `y`.
fn handle(x: f64, z: f64, y: f64, upright: bool) -> [Span; 3] {
    let (a, b) = if upright {
        (0.005, 0.07)
    } else {
        (0.07, 0.005)
    };
    // A hair before the front, so that the faces do not meet.
    [(x - a, x + a), (y - 0.025, y - 0.001), (z - b, z + b)]
}

/// Panels of one size in the list they are cut by.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    /// The board.
    pub stock: Stock,
    /// The thickness.
    pub thick: f64,
    /// What it is.
    pub kind: Kind,
    /// The size along the grain and across it.
    pub cut: [f64; 2],
    /// How many there are.
    pub count: usize,
}

/// The list the panels of `cabinets` are cut by: the largest first in each board.
#[must_use]
pub fn pieces(panels: &[Panel]) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    for p in panels {
        let stock = p.kind.stock();
        let same = |q: &&mut Piece| {
            q.stock == stock
                && q.kind == p.kind
                && (q.thick - p.thick).abs() < 5.0e-5
                && q.cut.iter().zip(p.cut).all(|(a, b)| (a - b).abs() < 5.0e-5)
        };
        if let Some(q) = out.iter_mut().find(same) {
            q.count += 1;
        } else {
            out.push(Piece {
                stock,
                thick: p.thick,
                kind: p.kind,
                cut: p.cut,
                count: 1,
            });
        }
    }
    let area = |p: &Piece| p.cut[0] * p.cut[1];
    out.sort_by(|a, b| {
        (a.stock, b.thick)
            .partial_cmp(&(b.stock, a.thick))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(area(b).total_cmp(&area(a)))
    });
    out
}

/// The boards that are bought.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Board {
    /// The length, along the grain.
    pub length: f64,
    /// The width.
    pub width: f64,
    /// What the saw takes.
    pub saw: f64,
    /// Whether panels may lie across the grain.
    pub turn: bool,
}

impl Default for Board {
    fn default() -> Self {
        Self {
            length: 2.8,
            width: 2.1,
            saw: 0.004,
            turn: true,
        }
    }
}

impl Board {
    /// Whether it can be cut.
    #[must_use]
    pub fn valid(&self) -> bool {
        within(self.length, (0.3, 6.0))
            && within(self.width, (0.3, 3.0))
            && within(self.saw, (0.0, 0.02))
    }
}

/// A piece on a board: its place in [`pieces`], its corner and its size along the board.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Laid {
    /// The index of the piece.
    pub piece: usize,
    /// The corner.
    pub at: [f64; 2],
    /// The size along the length and the width of the board.
    pub size: [f64; 2],
}

/// A board with what is cut from it.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    /// What it is for.
    pub stock: Stock,
    /// Its thickness.
    pub thick: f64,
    /// The pieces.
    pub laid: Vec<Laid>,
}

/// Lays the pieces out in strips over the boards, which a panel saw can cut from edge to edge.
/// Gives the boards and the pieces larger than a board.
#[must_use]
pub fn sheets(pieces: &[Piece], board: &Board) -> (Vec<Sheet>, Vec<usize>) {
    struct Strip {
        sheet: usize,
        at: f64,
        high: f64,
        used: f64,
    }
    let mut left = Vec::new();
    let mut todo: Vec<(usize, [f64; 2])> = Vec::new();
    let fits = |s: [f64; 2]| s[0] <= board.length + 1.0e-9 && s[1] <= board.width + 1.0e-9;
    for (k, p) in pieces.iter().enumerate() {
        let [a, b] = p.cut;
        let ways: &[[f64; 2]] = if board.turn {
            // Long pieces make low strips.
            &[[a.max(b), a.min(b)], [a.min(b), a.max(b)]]
        } else {
            &[[a, b]]
        };
        match ways.iter().find(|s| fits(**s)) {
            Some(size) => todo.extend(std::iter::repeat_n((k, *size), p.count)),
            None => left.push(k),
        }
    }
    todo.sort_by(|a, b| b.1[1].total_cmp(&a.1[1]).then(b.1[0].total_cmp(&a.1[0])));
    let mut out: Vec<Sheet> = Vec::new();
    let mut strips: Vec<Strip> = Vec::new();
    for (k, size) in todo {
        let Some(p) = pieces.get(k) else { continue };
        let same = |s: &Sheet| s.stock == p.stock && (s.thick - p.thick).abs() < 5.0e-5;
        let room = strips.iter().position(|s| {
            out.get(s.sheet).is_some_and(same)
                && s.high + 1.0e-9 >= size[1]
                && s.used + size[0] <= board.length + 1.0e-9
        });
        let at = room.unwrap_or_else(|| {
            let end = |n: usize| {
                let of = strips.iter().filter(|s| s.sheet == n);
                of.map(|s| s.at + s.high + board.saw).fold(0.0, f64::max)
            };
            let open = (0..out.len()).find(|n| {
                out.get(*n).is_some_and(same) && end(*n) + size[1] <= board.width + 1.0e-9
            });
            let sheet = open.unwrap_or(out.len());
            let at = end(sheet);
            if open.is_none() {
                out.push(Sheet {
                    stock: p.stock,
                    thick: p.thick,
                    laid: Vec::new(),
                });
            }
            strips.push(Strip {
                sheet,
                at,
                high: size[1],
                used: 0.0,
            });
            strips.len() - 1
        });
        if let Some(strip) = strips.get_mut(at)
            && let Some(sheet) = out.get_mut(strip.sheet)
        {
            sheet.laid.push(Laid {
                piece: k,
                at: [strip.used, strip.at],
                size,
            });
            strip.used += size[0] + board.saw;
        }
    }
    out.sort_by_key(|s| s.stock);
    (out, left)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panels_fill_the_cabinet_and_do_not_meet() {
        let c = Cabinet::default();
        assert!(c.valid());
        let made = c.made();
        let shown: Vec<&Panel> = made.panels.iter().filter(|p| p.shown).collect();
        for p in &shown {
            for (span, whole) in p.at.iter().zip([c.width, c.depth, c.height]) {
                assert!(
                    span.0 > -1.0e-9 && span.1 < whole + 1.0e-9 && span.0 < span.1,
                    "{p:?}"
                );
            }
            let mut sizes = p.at.map(|s| s.1 - s.0);
            sizes.sort_by(f64::total_cmp);
            let mut cut = [p.thick, p.cut[0], p.cut[1]];
            cut.sort_by(f64::total_cmp);
            for (a, b) in sizes.iter().zip(cut) {
                assert!((a - b).abs() < 1.0e-9, "{p:?}");
            }
        }
        for (k, a) in shown.iter().enumerate() {
            for b in shown.iter().skip(k + 1) {
                let both =
                    a.at.iter()
                        .zip(b.at)
                        .all(|(p, q)| p.1.min(q.1) - p.0.max(q.0) > 1.0e-6);
                assert!(!both, "{a:?} {b:?}");
            }
        }
        // Six doors, three drawers and three loose shelves.
        let f = made.fittings;
        assert_eq!((f.handles, f.runners, f.pins), (9, 3, 12));
        assert!(f.rail > 0.8 && f.hinges >= 12);
    }

    #[test]
    fn pieces_lie_on_the_boards_without_meeting() {
        let list = pieces(&Cabinet::default().made().panels);
        let board = Board::default();
        for board in [
            board,
            Board {
                turn: false,
                ..board
            },
        ] {
            let (sheets, left) = sheets(&list, &board);
            assert!(left.is_empty());
            let laid: usize = sheets.iter().map(|s| s.laid.len()).sum();
            assert_eq!(laid, list.iter().map(|p| p.count).sum::<usize>());
            for s in &sheets {
                for (k, a) in s.laid.iter().enumerate() {
                    assert!(a.at[0] + a.size[0] < board.length + 1.0e-6);
                    assert!(a.at[1] + a.size[1] < board.width + 1.0e-6);
                    for b in s.laid.iter().skip(k + 1) {
                        let meet = [0, 1].iter().all(|i| {
                            (a.at[*i] + a.size[*i]).min(b.at[*i] + b.size[*i])
                                - a.at[*i].max(b.at[*i])
                                > 1.0e-6
                        });
                        assert!(!meet, "{a:?} {b:?}");
                    }
                }
            }
        }
        let small = Board {
            length: 1.0,
            ..board
        };
        assert!(!sheets(&list, &small).1.is_empty());
    }
}
