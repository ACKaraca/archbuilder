//! Warm water pipes in the floors of rooms. A room keeps how it is heated ([`Heating`]); its
//! circuits, their lengths, heat, flow and pressure loss are worked out from its shape and never
//! stored.
//!
//! The pipes go around a tree of square cells two spacings wide, so that every flow lies beside a
//! return, whatever the shape of the room. The heat follows the characteristic lines of
//! EN 1264-2 for pipes in a wet screed 45 mm over the pipe, with the factor of the pipe diameter
//! left at 1.
//!
//! shortcut: the lead between the manifold and a circuit is counted along the walls' directions
//! but not drawn; draw it when leads through halls have to heat them too.

use std::collections::{BTreeMap, BTreeSet};

use arc_doc::Object;
use serde::{Deserialize, Serialize};

use crate::types;

type P = [f64; 2];
type Cell = (i32, i32);

/// The longest text a room keeps for its heating, in bytes.
pub const MAX_BYTES: u64 = 512;
/// The distances between pipes, in meters.
pub const SPACING_RANGE: (f64, f64) = (0.05, 0.4);
/// The distances from the walls.
pub const MARGIN_RANGE: (f64, f64) = (0.05, 1.0);
/// The outer diameters of a pipe.
pub const PIPE_RANGE: (f64, f64) = (0.01, 0.025);
/// The temperatures of the water on its way out, in °C.
pub const WATER_RANGE: (f64, f64) = (25.0, 60.0);
/// How much colder it comes back, in kelvin.
pub const DROP_RANGE: (f64, f64) = (2.0, 15.0);
/// The resistances of the covering on the floor, in m²K/W.
pub const COVER_RANGE: (f64, f64) = (0.0, 0.15);
/// The longest a circuit may be, in meters.
pub const LONGEST_RANGE: (f64, f64) = (30.0, 200.0);
/// The warmest a floor people stay on may be, in °C.
pub const WARMEST: f64 = 29.0;
/// The largest pressure loss of a circuit that a small pump overcomes, in kilopascals.
pub const MOST_LOSS: f64 = 25.0;
const MAX_CELLS: i32 = 40_000;

/// How a floor is heated; lengths in meters, temperatures in °C.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Heating {
    /// The distance between pipes.
    pub spacing: f64,
    /// The distance of the outer pipes from the walls.
    pub margin: f64,
    /// The outer diameter of the pipe; its wall is 2 mm.
    pub pipe: f64,
    /// The temperature of the water on its way out.
    pub water: f64,
    /// How much colder it comes back, in kelvin.
    pub drop: f64,
    /// The resistance of the covering on the floor, in m²K/W.
    pub cover: f64,
    /// The longest a circuit may be with its leads.
    pub longest: f64,
    /// Where the manifold is in the plan; the circuits start in a corner without one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manifold: Option<P>,
}

impl Default for Heating {
    fn default() -> Self {
        Self {
            spacing: 0.15,
            margin: 0.1,
            pipe: 0.016,
            water: 40.0,
            drop: 5.0,
            cover: 0.05,
            longest: 100.0,
            manifold: None,
        }
    }
}

impl Heating {
    /// Whether every number is in its range.
    #[must_use]
    pub fn valid(&self) -> bool {
        [
            (self.spacing, SPACING_RANGE),
            (self.margin, MARGIN_RANGE),
            (self.pipe, PIPE_RANGE),
            (self.water, WATER_RANGE),
            (self.drop, DROP_RANGE),
            (self.cover, COVER_RANGE),
            (self.longest, LONGEST_RANGE),
        ]
        .iter()
        .all(|(v, (low, high))| (*low..=*high).contains(v))
            && self
                .manifold
                .is_none_or(|p| p.iter().all(|v| v.abs() < 1.0e6))
    }

    /// How the room `object` is heated.
    #[must_use]
    pub fn of(object: &Object) -> Option<Self> {
        let text = types::text(&object.values, types::room::HEATING)?;
        serde_json::from_str::<Self>(text).ok().filter(Self::valid)
    }

    /// The heat a square meter gives to a room of the temperature `room`, in watts, with pipes
    /// `spacing` apart.
    fn output(&self, spacing: f64, room: f64) -> f64 {
        let (warm, back) = (self.water - room, self.water - self.drop - room);
        if back <= 0.1 {
            return 0.0;
        }
        let over = self.drop / (warm / back).ln();
        // The screed over the pipe and the covering beside bare screed of 1 W/(mK).
        let (surface, over_pipe) = (1.0 / 10.8, 0.045);
        let covering = (surface + over_pipe) / (surface + over_pipe / 1.2 + self.cover);
        let known = [(0.0, 1.23), (0.05, 1.188), (0.1, 1.156), (0.15, 1.134)];
        let apart = known
            .windows(2)
            .find(|w| self.cover <= w[1].0)
            .map_or(1.134, |w| {
                w[0].1 + (w[1].1 - w[0].1) * (self.cover - w[0].0) / (w[1].0 - w[0].0)
            });
        6.7 * covering * apart.powf(1.0 - spacing / 0.075) * over
    }
}

/// A circuit of a floor.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Circuit {
    /// The way of its pipe, from the flow to the return, without the lead.
    pub points: Vec<P>,
    /// The length of the pipe with its lead to the manifold and back, in meters.
    pub length: f64,
    /// The water that runs through it, in liters an hour.
    pub flow: f64,
    /// The pressure it loses, in kilopascals.
    pub loss: f64,
}

/// The heating of a floor worked out.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Laid {
    /// The circuits.
    pub circuits: Vec<Circuit>,
    /// The pipe of all of them, in meters.
    pub length: f64,
    /// The heat the floor gives, in watts.
    pub output: f64,
    /// The temperature of the floor, in °C.
    pub surface: f64,
}

/// The cells of a floor and what they are measured with.
struct Cells {
    turn: (f64, f64),
    /// The corner of cell (0, 0) in the turned plan.
    from: P,
    /// The size of a cell.
    size: P,
    free: BTreeSet<Cell>,
    /// The loops in the turned plan.
    loops: Vec<Vec<P>>,
}

fn turned((sin, cos): (f64, f64), p: P) -> P {
    [p[0] * cos + p[1] * sin, p[1] * cos - p[0] * sin]
}

/// Whether `p` is within the first of `loops` and none of the others.
fn inside(loops: &[Vec<P>], p: P) -> bool {
    loops
        .iter()
        .enumerate()
        .all(|(k, l)| crate::wall::inside_outline(l, p) == (k == 0))
}

fn segment(loops: &[Vec<P>]) -> impl Iterator<Item = (P, P)> + '_ {
    loops
        .iter()
        .flat_map(|l| (0..l.len()).map(move |k| (l[k], l[(k + 1) % l.len()])))
}

fn count(v: usize) -> f64 {
    f64::from(u32::try_from(v).unwrap_or(u32::MAX))
}

impl Cells {
    /// The cells of a floor bounded by `loops` whose longest walls run along `angle`.
    fn new(loops: &[Vec<P>], angle: f64, h: &Heating) -> Option<Self> {
        let whole = |angle: f64| {
            let turn = angle.sin_cos();
            let loops: Vec<Vec<P>> = loops
                .iter()
                .map(|l| l.iter().map(|p| turned(turn, *p)).collect())
                .collect();
            let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
            for p in loops.iter().flatten() {
                for k in 0..2 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            (turn, loops, lo, hi)
        };
        let mut seen = whole(angle);
        // The long runs go along the longer way of the room.
        if seen.3[1] - seen.2[1] > seen.3[0] - seen.2[0] {
            seen = whole(angle + std::f64::consts::FRAC_PI_2);
        }
        let (turn, loops, lo, hi) = seen;
        let edge = h.margin - h.spacing / 2.0;
        let from = lo.map(|v| v + edge);
        let mut size = [0.0; 2];
        let mut counts = [0_i32; 2];
        for k in 0..2 {
            let room = hi[k] - lo[k] - 2.0 * edge;
            let wide = 2.0 * h.spacing;
            if room.is_nan() || room < 0.8 * wide {
                return None;
            }
            // Pipes a little closer or farther, so that they reach both walls alike.
            let near = (room / wide).round().max(1.0);
            let cells = if room / near > 1.2 * wide {
                near + 1.0
            } else {
                near
            };
            size[k] = room / cells;
            #[allow(clippy::cast_possible_truncation, reason = "bounded below")]
            {
                counts[k] = cells.min(1.0e6) as i32;
            }
        }
        if counts[0].checked_mul(counts[1])? > MAX_CELLS {
            return None;
        }
        let mut out = Self {
            turn,
            from,
            size,
            free: BTreeSet::new(),
            loops,
        };
        let clear = 0.9 * h.margin;
        for i in 0..counts[0] {
            for j in 0..counts[1] {
                let free = [(0, 0), (1, 0), (0, 1), (1, 1)].iter().all(|(a, b)| {
                    let p = out.node((2 * i + a, 2 * j + b));
                    inside(&out.loops, p)
                        && segment(&out.loops)
                            .all(|(a, b)| crate::pick::segment_distance(a, b, p) >= clear)
                });
                if free {
                    out.free.insert((i, j));
                }
            }
        }
        Some(out)
    }

    /// Where the pipe node `at` is in the turned plan; a cell has two each way.
    fn node(&self, at: Cell) -> P {
        [
            self.from[0] + (f64::from(at.0) + 0.5) * self.size[0] / 2.0,
            self.from[1] + (f64::from(at.1) + 0.5) * self.size[1] / 2.0,
        ]
    }

    fn back(&self, p: P) -> P {
        turned((-self.turn.0, self.turn.1), p)
    }

    /// Whether pipes can go from the cell `a` to the one `b` beside it.
    fn open(&self, a: Cell, b: Cell) -> bool {
        let across = |of: Cell, side: i32| {
            if a.0 == b.0 {
                (2 * of.0 + side, 2 * of.1 + i32::from(b.1 > a.1))
            } else {
                (2 * of.0 + i32::from(b.0 > a.0), 2 * of.1 + side)
            }
        };
        let other = |of: Cell, side: i32| {
            if a.0 == b.0 {
                (2 * of.0 + side, 2 * of.1 + i32::from(b.1 < a.1))
            } else {
                (2 * of.0 + i32::from(b.0 < a.0), 2 * of.1 + side)
            }
        };
        (0..2).all(|side| {
            let (p, q) = (self.node(across(a, side)), self.node(other(b, side)));
            segment(&self.loops).all(|(c, d)| !crate::wall::segments_meet(p, q, c, d))
        })
    }

    /// The free cells in groups of at most `most` that hang together.
    fn groups(&self, most: usize) -> Vec<BTreeSet<Cell>> {
        let mut out = Vec::new();
        for whole in self.connected(&self.free) {
            let parts = whole.len().div_ceil(most.max(1));
            // Row by row, back and forth: neighbors in this order touch.
            let mut order: Vec<Cell> = whole.into_iter().collect();
            order.sort_by_key(|(i, j)| (*j, if j % 2 == 0 { *i } else { -*i }));
            let size = order.len().div_ceil(parts.max(1));
            for part in order.chunks(size.max(1)) {
                out.extend(self.connected(&part.iter().copied().collect()));
            }
        }
        out
    }

    fn connected(&self, cells: &BTreeSet<Cell>) -> Vec<BTreeSet<Cell>> {
        let mut left = cells.clone();
        let mut out = Vec::new();
        while let Some(first) = left.pop_first() {
            let (mut group, mut next) = (BTreeSet::from([first]), vec![first]);
            while let Some(at) = next.pop() {
                for b in beside(at) {
                    if left.contains(&b) && self.open(at, b) {
                        left.remove(&b);
                        group.insert(b);
                        next.push(b);
                    }
                }
            }
            out.push(group);
        }
        out
    }

    /// The closed way of a pipe around a tree of the cells of `group`.
    fn around(&self, group: &BTreeSet<Cell>) -> Vec<Cell> {
        // The long runs first, then the connections nearest to one end of the room.
        let mut edges: Vec<(bool, Cell, Cell)> = Vec::new();
        for (i, j) in group {
            for (across, b) in [(false, (i + 1, *j)), (true, (*i, j + 1))] {
                if group.contains(&b) && self.open((*i, *j), b) {
                    edges.push((across, (*i, *j), b));
                }
            }
        }
        edges.sort_unstable();
        let mut root: BTreeMap<Cell, Cell> = group.iter().map(|c| (*c, *c)).collect();
        let mut tree: BTreeSet<(Cell, Cell)> = BTreeSet::new();
        for (_, a, b) in edges {
            let (ra, rb) = (top(&mut root, a), top(&mut root, b));
            if ra != rb {
                root.insert(ra, rb);
                tree.insert((a, b));
                tree.insert((b, a));
            }
        }
        // With the tree on the left, the way around it is one closed ring.
        let next = |(x, y): Cell| {
            let cell = (x.div_euclid(2), y.div_euclid(2));
            let (step, turn) = match (x.rem_euclid(2), y.rem_euclid(2)) {
                (0, 0) => ((0, -1), (1, 0)),
                (1, 0) => ((1, 0), (0, 1)),
                (1, 1) => ((0, 1), (-1, 0)),
                _ => ((-1, 0), (0, -1)),
            };
            let toward = (cell.0 + step.0, cell.1 + step.1);
            let way = if tree.contains(&(cell, toward)) {
                step
            } else {
                turn
            };
            (x + way.0, y + way.1)
        };
        let Some(first) = group.first() else {
            return Vec::new();
        };
        let start = (2 * first.0, 2 * first.1);
        let mut out = vec![start];
        let mut at = next(start);
        while at != start && out.len() <= 4 * group.len() {
            out.push(at);
            at = next(at);
        }
        out
    }
}

fn beside((i, j): Cell) -> [Cell; 4] {
    [(i + 1, j), (i - 1, j), (i, j + 1), (i, j - 1)]
}

fn top(root: &mut BTreeMap<Cell, Cell>, mut at: Cell) -> Cell {
    while let Some(up) = root.get(&at).copied().filter(|up| *up != at) {
        let above = root.get(&up).copied().unwrap_or(up);
        root.insert(at, above);
        at = up;
    }
    at
}

fn far(a: P, b: P) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// The heating of a floor bounded by `loops` with its longest walls along `angle`, in a room kept
/// at `room` °C; `None` when no pipe fits.
#[must_use]
pub fn lay(loops: &[Vec<P>], angle: f64, h: &Heating, room: f64) -> Option<Laid> {
    let cells = Cells::new(loops, angle, h).filter(|c| !c.free.is_empty())?;
    let manifold = h.manifold.map(|p| turned(cells.turn, p));
    let node = [cells.size[0] / 2.0, cells.size[1] / 2.0];
    let around = 2.0 * (node[0] + node[1]);
    // The lead there and back along the walls, as long as from the middle of the floor.
    let lead =
        |to: P| manifold.map_or(0.0, |m| 2.0 * ((m[0] - to[0]).abs() + (m[1] - to[1]).abs()));
    let middle = {
        let n = count(cells.free.len());
        let sum = cells.free.iter().fold([0.0; 2], |s, c| {
            let p = cells.node((2 * c.0, 2 * c.1));
            [s[0] + p[0], s[1] + p[1]]
        });
        [sum[0] / n, sum[1] / n]
    };
    let net = (h.longest - lead(middle)).max(0.3 * h.longest);
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a positive number below the longest circuit over the least cell"
    )]
    let most = (net / around).floor().max(1.0) as usize;
    let spacing = f64::midpoint(node[0], node[1]);
    let square = h.output(spacing, room);
    let mut out = Laid {
        surface: room + (square / 8.92).powf(1.0 / 1.1),
        ..Laid::default()
    };
    for group in cells.groups(most) {
        let ring = cells.around(&group);
        let points: Vec<P> = ring.iter().map(|n| cells.node(*n)).collect();
        // Cut open where it is nearest to the manifold.
        let near = manifold.map_or(0, |m| {
            let of = |k: &usize| far(points[*k], m);
            (0..points.len())
                .min_by(|a, b| of(a).total_cmp(&of(b)))
                .unwrap_or(0)
        });
        let way: Vec<P> = (0..points.len())
            .map(|k| points[(near + k) % points.len()])
            .collect();
        let Some(start) = way.first() else {
            continue;
        };
        let length = way.windows(2).map(|w| far(w[0], w[1])).sum::<f64>() + lead(*start);
        let heat = square * count(group.len()) * cells.size[0] * cells.size[1];
        // A tenth more goes down into the floor.
        let flow = 1.1 * heat / (4186.0 * h.drop) * 3600.0;
        out.length += length;
        out.output += heat;
        out.circuits.push(Circuit {
            points: corners(&way).into_iter().map(|p| cells.back(p)).collect(),
            length,
            flow,
            loss: loss(flow, h.pipe - 0.004, length),
        });
    }
    Some(out)
}

/// `way` without the points it goes straight through.
fn corners(way: &[P]) -> Vec<P> {
    let mut out: Vec<P> = Vec::new();
    for p in way {
        if let [.., a, b] = out[..]
            && ((b[0] - a[0]) * (p[1] - b[1]) - (b[1] - a[1]) * (p[0] - b[0])).abs() < 1.0e-9
        {
            out.pop();
        }
        out.push(*p);
    }
    out
}

/// The pressure water of 35 °C loses in a smooth pipe with bends, in kilopascals: `flow` liters an
/// hour through the inner diameter `inside` over `length`.
fn loss(flow: f64, inside: f64, length: f64) -> f64 {
    let speed = flow / 3.6e6 / (std::f64::consts::PI / 4.0 * inside * inside);
    let turbulence = speed * inside / 0.72e-6;
    let friction = if turbulence < 2300.0 {
        64.0 / turbulence.max(1.0)
    } else {
        0.3164 / turbulence.powf(0.25)
    };
    1.3 * friction * length / inside * 994.0 * speed * speed / 2.0 / 1000.0
}

/// The heating of the room `entry` as it is kept; `None` for a room without one.
#[must_use]
pub fn of_room(snapshot: &arc_doc::Snapshot, entry: &crate::room::Entry) -> Option<Laid> {
    let heating = Heating::of(&*crate::spatial::get(snapshot, entry.id)?)?;
    let sheet = crate::tiling::floor_sheet(entry)?;
    let room = crate::loads::spaces(snapshot)
        .get(&entry.id)
        .map_or(crate::loads::Space::default().heating, |(_, s)| s.heating);
    lay(&sheet.loops, sheet.angle, &heating, room)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "test code")]
mod tests {
    use super::*;

    fn rectangle(w: f64, d: f64) -> Vec<Vec<P>> {
        vec![vec![[0.0, 0.0], [w, 0.0], [w, d], [0.0, d]]]
    }

    /// The pipes stay in the room, `margin` from its walls, and none runs over another.
    fn check(laid: &Laid, loops: &[Vec<P>], margin: f64) {
        let mut seen = BTreeSet::new();
        for circuit in &laid.circuits {
            for w in circuit.points.windows(2) {
                let long = far(w[0], w[1]);
                let mut at = 0.0;
                while at < long {
                    let p = [0, 1].map(|k| w[0][k] + (w[1][k] - w[0][k]) * at / long);
                    assert!(inside(loops, p), "{p:?}");
                    let clear = segment(loops)
                        .map(|(a, b)| crate::pick::segment_distance(a, b, p))
                        .fold(f64::MAX, f64::min);
                    assert!(clear >= 0.89 * margin, "{clear}");
                    at += 0.05;
                }
            }
            for p in &circuit.points {
                #[allow(clippy::cast_possible_truncation, reason = "millimeters")]
                let key = p.map(|v| (v * 1000.0).round() as i64);
                assert!(seen.insert(key), "{p:?} twice");
            }
        }
    }

    #[test]
    fn a_room_is_covered_by_one_pipe_at_its_spacing() {
        let loops = rectangle(4.0, 3.0);
        let h = Heating::default();
        let laid = lay(&loops, 0.0, &h, 20.0).unwrap();
        check(&laid, &loops, h.margin);
        assert_eq!(laid.circuits.len(), 1);
        // 12 m² at 15 cm take about 80 m less the strip at the walls.
        assert!((72.0..84.0).contains(&laid.length), "{}", laid.length);
        // 40/35 °C water under tiles or parquet of 0.05 m²K/W: some 75 W/m².
        let square = laid.output / 11.8;
        assert!((60.0..90.0).contains(&square), "{square}");
        assert!((25.0..WARMEST).contains(&laid.surface), "{}", laid.surface);
        let circuit = &laid.circuits[0];
        assert!((120.0..220.0).contains(&circuit.flow), "{}", circuit.flow);
        assert!(
            circuit.loss > 5.0 && circuit.loss < 40.0,
            "{}",
            circuit.loss
        );
    }

    #[test]
    fn an_l_shape_a_column_and_a_turned_room_stay_covered_and_long_pipes_are_divided() {
        let h = Heating {
            manifold: Some([0.0, 0.0]),
            ..Heating::default()
        };
        let mut l = vec![vec![
            [0.0, 0.0],
            [7.0, 0.0],
            [7.0, 3.0],
            [3.0, 3.0],
            [3.0, 6.0],
            [0.0, 6.0],
        ]];
        l.push(vec![[1.0, 1.0], [1.4, 1.0], [1.4, 1.4], [1.0, 1.4]]);
        let laid = lay(&l, 0.0, &h, 20.0).unwrap();
        check(&laid, &l, h.margin);
        assert!(laid.circuits.len() >= 2);
        assert!(laid.circuits.iter().all(|c| c.length < 1.15 * h.longest));
        // 30 m² less the column at 15 cm.
        assert!(laid.length > 160.0, "{}", laid.length);
        let (sin, cos) = 0.5_f64.sin_cos();
        let slanted: Vec<Vec<P>> = rectangle(5.0, 3.0)
            .iter()
            .map(|r| {
                r.iter()
                    .map(|p| [p[0] * cos - p[1] * sin, p[0] * sin + p[1] * cos])
                    .collect()
            })
            .collect();
        check(&lay(&slanted, 0.5, &h, 20.0).unwrap(), &slanted, h.margin);
    }

    #[test]
    fn a_closet_has_no_room_for_a_pipe_and_cold_water_gives_no_heat() {
        let h = Heating::default();
        assert_eq!(lay(&rectangle(0.3, 0.3), 0.0, &h, 20.0), None);
        let cold = Heating {
            water: 25.0,
            ..h.clone()
        };
        let laid = lay(&rectangle(3.0, 3.0), 0.0, &cold, 20.0).unwrap();
        assert!(laid.output.abs() < 1e-9);
        assert!(!Heating { spacing: 0.0, ..h }.valid());
    }
}
