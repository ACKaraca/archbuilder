//! The lines a picture of a plan shows: thick dark parts become the outlines of walls and
//! columns, thin ones lines along their middle, doors' arcs true arcs. Lines that are nearly
//! square to each other are brought to it, because a pixel is wider than the tolerance walls are
//! recognized with.

use arc_base::bitmap::Bitmap;

/// A pixel darker than this is ink, once the paper is white.
const INK: u8 = 170;
/// The side of the squares the brightness of the paper is measured in, in pixels.
const PAPER: usize = 128;
/// The thinnest dark part that is a wall, in meters and in pixels.
const THICK: (f64, usize) = (0.06, 5);
/// Lines connected to nothing larger than this are letters and signs, in meters.
const SIGN: f64 = 0.45;
/// How far a line may lie from its pixels, in pixels.
const OFF: f64 = 1.2;
/// The turn in radians from which a bend is a corner and not a part of an arc.
const CORNER: f64 = 0.66;

type P = [f64; 2];

/// A line of the picture.
pub(crate) struct Line {
    /// Whether it bounds a thick part, and is closed then.
    pub filled: bool,
    /// The points in pixels from the lower left corner.
    pub points: Vec<P>,
}

/// A picture of ink and paper.
struct Ink {
    wide: usize,
    high: usize,
    on: Vec<bool>,
}

impl Ink {
    fn at(&self, x: isize, y: isize) -> bool {
        match (usize::try_from(x), usize::try_from(y)) {
            (Ok(x), Ok(y)) if x < self.wide && y < self.high => self.on[y * self.wide + x],
            _ => false,
        }
    }

    /// The ink of `image`; `None` when it has no pixels.
    fn of(image: &Bitmap) -> Option<Self> {
        let (wide, high) = (
            usize::try_from(image.width()).ok()?,
            usize::try_from(image.height()).ok()?,
        );
        let mut gray: Vec<u8> = image
            .rgba()
            .chunks_exact(4)
            .map(|p| {
                let [r, g, b, a] = [p[0], p[1], p[2], p[3]].map(u32::from);
                let v = (r * 299 + g * 587 + b * 114) / 1000;
                // On white paper.
                u8::try_from((v * a + 255 * (255 - a)) / 255).unwrap_or(u8::MAX)
            })
            .collect();
        if gray.len() != wide * high || gray.is_empty() {
            return None;
        }
        let dark = gray.iter().filter(|v| **v < 128).count();
        if dark * 2 > gray.len() {
            gray.iter_mut().for_each(|v| *v = 255 - *v);
        }
        let paper = paper(&gray, wide, high);
        let on = gray
            .iter()
            .enumerate()
            .map(|(k, v)| {
                let paper = paper[k / wide / PAPER * wide.div_ceil(PAPER) + k % wide / PAPER];
                u32::from(*v) * 255 < u32::from(INK) * u32::from(paper)
            })
            .collect();
        Some(Self { wide, high, on })
    }

    /// The parts that hold a square of `side` pixels.
    fn thick(&self, side: usize) -> Self {
        // Runs of at least `side` in both directions hold squares: shrink, then grow again.
        let shrunk = self.along(side, true).turned().along(side, true).turned();
        shrunk
            .along(side, false)
            .turned()
            .along(side, false)
            .turned()
    }

    fn turned(&self) -> Self {
        let mut on = vec![false; self.on.len()];
        for (y, row) in self.on.chunks_exact(self.wide).enumerate() {
            for (x, v) in row.iter().enumerate() {
                on[x * self.high + y] = *v;
            }
        }
        Self {
            wide: self.high,
            high: self.wide,
            on,
        }
    }

    /// Along the rows: with `shrink` the pixels that start a run of `side`, else every pixel
    /// with one of the `side` pixels up to it on.
    fn along(&self, side: usize, shrink: bool) -> Self {
        let mut on = vec![false; self.on.len()];
        for (from, to) in (self.on.chunks_exact(self.wide)).zip(on.chunks_exact_mut(self.wide)) {
            let mut run = 0;
            if shrink {
                for x in (0..self.wide).rev() {
                    run = if from[x] { run + 1 } else { 0 };
                    to[x] = run >= side;
                }
            } else {
                for x in 0..self.wide {
                    run = if from[x] { side } else { run.saturating_sub(1) };
                    to[x] = run > 0;
                }
            }
        }
        Self {
            wide: self.wide,
            high: self.high,
            on,
        }
    }

    /// The boundaries of what is on, along the edges of the pixels, each closed.
    fn outlines(&self) -> Vec<Vec<P>> {
        const STEPS: [(isize, isize); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
        let signed = |v: usize| isize::try_from(v).unwrap_or(isize::MAX);
        let (wide, high) = (signed(self.wide), signed(self.high));
        let mut seen = vec![false; self.on.len()];
        let mut out = Vec::new();
        for y in 0..high {
            for x in 0..wide {
                let top = |x: isize, y: isize| self.at(x, y) && !self.at(x, y - 1);
                let Ok(k) = usize::try_from(y * wide + x) else {
                    continue;
                };
                if !top(x, y) || seen[k] {
                    continue;
                }
                // Along the edge with the ink on the right hand.
                let (mut at, mut way) = ((x, y), 0_usize);
                let mut ring: Vec<P> = Vec::new();
                loop {
                    if way == 0
                        && let Ok(k) = usize::try_from(at.1 * wide + at.0)
                    {
                        if seen[k] {
                            break;
                        }
                        seen[k] = true;
                    }
                    let (dx, dy) = STEPS[way];
                    at = (at.0 + dx, at.1 + dy);
                    // The pixels ahead, on the right and on the left of the way.
                    let (right, left) = match way {
                        0 => ((0, 0), (0, -1)),
                        1 => ((-1, 0), (0, 0)),
                        2 => ((-1, -1), (-1, 0)),
                        _ => ((0, -1), (-1, -1)),
                    };
                    let on = |d: (isize, isize)| self.at(at.0 + d.0, at.1 + d.1);
                    let next = if !on(right) {
                        (way + 1) % 4
                    } else if on(left) {
                        (way + 3) % 4
                    } else {
                        way
                    };
                    if next != way {
                        #[allow(clippy::cast_precision_loss, reason = "a place in a picture")]
                        ring.push([at.0 as f64, at.1 as f64]);
                        way = next;
                    }
                }
                out.push(ring);
            }
        }
        out
    }

    /// The pixels in the middle of the lines, by the thinning of Zhang and Suen.
    fn thinned(mut self) -> Self {
        let (wide, high) = (self.wide, self.high);
        // A frame of paper, so that every pixel has its neighbors.
        for (k, v) in self.on.iter_mut().enumerate() {
            let (x, y) = (k % wide, k / wide);
            *v &= x > 0 && y > 0 && x + 1 < wide && y + 1 < high;
        }
        let mut left: Vec<usize> = (0..self.on.len()).filter(|k| self.on[*k]).collect();
        loop {
            let before = left.len();
            for second in [false, true] {
                let gone: Vec<usize> = left
                    .iter()
                    .copied()
                    .filter(|k| {
                        let n = around(*k, wide).map(|k| self.on[k]);
                        let many = n.iter().filter(|v| **v).count();
                        let turns = (0..8).filter(|i| !n[*i] && n[(i + 1) % 8]).count();
                        let sides = if second {
                            !(n[0] && n[2] && n[6]) && !(n[0] && n[4] && n[6])
                        } else {
                            !(n[0] && n[2] && n[4]) && !(n[2] && n[4] && n[6])
                        };
                        (2..=6).contains(&many) && turns == 1 && sides
                    })
                    .collect();
                for k in gone {
                    self.on[k] = false;
                }
                left.retain(|k| self.on[*k]);
            }
            if left.len() == before {
                return self;
            }
        }
    }

    /// The lines of a thinned picture from one end or crossing to the next, in the pixels'
    /// middles, without those of pieces smaller than `sign`.
    fn paths(&self, sign: f64) -> Vec<Vec<P>> {
        let wide = self.wide;
        let point = |k: usize| {
            #[allow(clippy::cast_precision_loss, reason = "a place in a picture")]
            [(k % wide) as f64 + 0.5, (k / wide) as f64 + 0.5]
        };
        // A step to the side comes before one across.
        let next = |k: usize| {
            let n = around(k, wide);
            let sides = [0, 2, 4, 6].map(|i| self.on[n[i]].then_some(n[i]));
            let across = [1, 3, 5, 7].map(|i| {
                let beside = self.on[n[i - 1]] || self.on[n[(i + 1) % 8]];
                (self.on[n[i]] && !beside).then_some(n[i])
            });
            sides
                .into_iter()
                .chain(across)
                .flatten()
                .collect::<Vec<_>>()
        };
        let mut out = Vec::new();
        let mut known = vec![false; self.on.len()];
        for start in (0..self.on.len()).filter(|k| self.on[*k]) {
            if known[start] {
                continue;
            }
            // One connected piece.
            known[start] = true;
            let mut piece = vec![start];
            let mut at = 0;
            while let Some(k) = piece.get(at).copied() {
                at += 1;
                for n in next(k) {
                    if !std::mem::replace(&mut known[n], true) {
                        piece.push(n);
                    }
                }
            }
            let (lo, hi) = piece.iter().fold(
                ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
                |(lo, hi), k| {
                    let p = point(*k);
                    (
                        [lo[0].min(p[0]), lo[1].min(p[1])],
                        [hi[0].max(p[0]), hi[1].max(p[1])],
                    )
                },
            );
            if (hi[0] - lo[0]).max(hi[1] - lo[1]) < sign {
                continue;
            }
            let mut walked = std::collections::HashSet::new();
            let nodes = piece.iter().copied().filter(|k| next(*k).len() != 2);
            // A closed line has no end: it starts anywhere.
            let starts: Vec<usize> = nodes.chain(piece.first().copied()).collect();
            for from in starts {
                for first in next(from) {
                    if !walked.insert((from, first)) {
                        continue;
                    }
                    let (mut last, mut here) = (from, first);
                    let mut line = vec![point(from), point(here)];
                    while let [a, b] = next(here).as_slice()
                        && here != from
                    {
                        let ahead = if *a == last { *b } else { *a };
                        if !walked.insert((here, ahead)) {
                            break;
                        }
                        (last, here) = (here, ahead);
                        line.push(point(here));
                    }
                    walked.insert((here, last));
                    out.push(line);
                }
            }
        }
        out
    }
}

/// The eight neighbors of the pixel `k`, from the one above it clockwise.
fn around(k: usize, wide: usize) -> [usize; 8] {
    [
        k - wide,
        k - wide + 1,
        k + 1,
        k + wide + 1,
        k + wide,
        k + wide - 1,
        k - 1,
        k - wide - 1,
    ]
}

/// How bright the paper is in each square: a photo is darker at a side.
fn paper(gray: &[u8], wide: usize, high: usize) -> Vec<u8> {
    let across = wide.div_ceil(PAPER);
    let mut counts = vec![[0_u32; 256]; across * high.div_ceil(PAPER)];
    for (k, v) in gray.iter().enumerate() {
        counts[k / wide / PAPER * across + k % wide / PAPER][usize::from(*v)] += 1;
    }
    counts
        .iter()
        .map(|counts| {
            let brighter = counts.iter().sum::<u32>() / 10;
            let mut seen = 0;
            let at = (0..=255_u8).rev().find(|v| {
                seen += counts[usize::from(*v)];
                seen > brighter
            });
            // A square full of ink is no dark paper.
            at.filter(|v| *v > 80).unwrap_or(255)
        })
        .collect()
}

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}

fn far(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The positions among `points` of the line that lies no farther than `off` from them.
fn simple(points: &[P], off: f64) -> Vec<usize> {
    let mut keep = vec![0];
    let mut open = vec![(0, points.len().saturating_sub(1))];
    while let Some((from, to)) = open.pop() {
        let (a, b) = (points[from], points[to]);
        let d = sub(b, a);
        let long = d[0].hypot(d[1]);
        let away = |p: P| {
            let q = sub(p, a);
            if long < 1.0e-9 {
                q[0].hypot(q[1])
            } else {
                (d[0] * q[1] - d[1] * q[0]).abs() / long
            }
        };
        let most = (from + 1..to)
            .map(|k| (k, away(points[k])))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        match most {
            Some((k, far)) if far > off => {
                open.push((k, to));
                open.push((from, k));
            }
            _ => keep.push(to),
        }
    }
    keep.dedup();
    keep
}

/// The closed line through `ring` without its small steps.
fn simple_ring(mut ring: Vec<P>, off: f64) -> Vec<P> {
    // A corner is what lies farthest in some direction.
    let first = (0..ring.len()).min_by(|a, b| {
        let along = |k: usize| ring[k][0] * 0.8 + ring[k][1] * 0.6;
        along(*a).total_cmp(&along(*b))
    });
    let Some(first) = first else {
        return ring;
    };
    ring.rotate_left(first);
    let corner = ring[0];
    let across =
        (0..ring.len()).max_by(|a, b| far(ring[*a], corner).total_cmp(&far(ring[*b], corner)));
    let across = across.unwrap_or(0);
    ring.push(corner);
    let mut out: Vec<P> = simple(&ring[..=across], off)
        .into_iter()
        .map(|k| ring[k])
        .collect();
    out.extend(
        simple(&ring[across..], off)
            .into_iter()
            .skip(1)
            .map(|k| ring[across + k]),
    );
    out.pop();
    out
}

/// The turn at `b` on the way from `a` to `c`, from 0 to π.
fn bend(a: P, b: P, c: P) -> f64 {
    let (u, v) = (sub(b, a), sub(c, b));
    (u[0] * v[1] - u[1] * v[0])
        .atan2(u[0] * v[0] + u[1] * v[1])
        .abs()
}

/// `points` cut where they turn sharply: a door leaf and its arc are drawn in one go.
pub(crate) fn cut(points: &[P]) -> Vec<Vec<P>> {
    let mut out = Vec::new();
    let mut from = 0;
    for k in 1..points.len().saturating_sub(1) {
        if bend(points[k - 1], points[k], points[k + 1]) > CORNER {
            out.push(points[from..=k].to_vec());
            from = k;
        }
    }
    out.push(points[from..].to_vec());
    out
}

/// The arc through the pixels `line` as points on it; `None` when they do not lie on one.
fn arc(line: &[P]) -> Option<Vec<P>> {
    const PIECES: usize = 16;
    let (a, b) = (*line.first()?, *line.last()?);
    let m = *line.get(line.len() / 2)?;
    let chord = far(a, b);
    if line.len() < 12 || chord < 6.0 {
        return None;
    }
    // The circle through the ends that fits the rest best: its center is on their middle line.
    let mid = [a[0].midpoint(b[0]), a[1].midpoint(b[1])];
    let up = [-(b[1] - a[1]) / chord, (b[0] - a[0]) / chord];
    let half = chord / 2.0;
    let (mut sum, mut all) = (0.0, 0.0);
    for p in line {
        let q = sub(*p, mid);
        let h = q[0] * up[0] + q[1] * up[1];
        // |q - c·up|² = half² + c² gives c for every point; the high ones count most.
        sum += (q[0] * q[0] + q[1] * q[1] - half * half) * h;
        all += 2.0 * h * h;
    }
    let sagitta = (m[0] - mid[0]) * up[0] + (m[1] - mid[1]) * up[1];
    if sagitta.abs() < 3.0 || all < 1.0 {
        return None;
    }
    let center = [mid[0] + up[0] * sum / all, mid[1] + up[1] * sum / all];
    let radius = far(center, a);
    if line.iter().any(|p| (far(*p, center) - radius).abs() > 1.5) {
        return None;
    }
    let turn = |p: P| (p[1] - center[1]).atan2(p[0] - center[0]);
    let start = turn(a);
    let mut sweep = (turn(b) - start).rem_euclid(std::f64::consts::TAU);
    if (turn(m) - start).rem_euclid(std::f64::consts::TAU) > sweep {
        sweep -= std::f64::consts::TAU;
    }
    #[allow(clippy::cast_precision_loss, reason = "a small count")]
    let at = |k: usize| start + sweep * k as f64 / PIECES as f64;
    Some(
        (0..=PIECES)
            .map(|k| {
                [
                    center[0] + radius * at(k).cos(),
                    center[1] + radius * at(k).sin(),
                ]
            })
            .collect(),
    )
}

/// The direction most lines have, up to a quarter turn, from -45° to 45°.
fn main_turn(lines: &[(Line, bool)]) -> f64 {
    const PARTS: usize = 900;
    let quarter = std::f64::consts::FRAC_PI_2;
    let all: Vec<(f64, f64)> = segments(lines)
        .map(|(a, b)| {
            (
                far(a, b),
                (b[1] - a[1]).atan2(b[0] - a[0]).rem_euclid(quarter),
            )
        })
        .filter(|(long, _)| *long > 20.0)
        .collect();
    let mut sums = vec![0.0; PARTS];
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "a part of a quarter turn"
    )]
    let part = |turn: f64| (turn / quarter * PARTS as f64) as usize % PARTS;
    for (long, turn) in &all {
        for near in [PARTS - 1, 0, 1] {
            sums[(part(*turn) + near) % PARTS] += long;
        }
    }
    let Some(best) = (0..PARTS).max_by(|a, b| sums[*a].total_cmp(&sums[*b])) else {
        return 0.0;
    };
    #[allow(clippy::cast_precision_loss, reason = "a part of a quarter turn")]
    let middle = (best as f64 + 0.5) / PARTS as f64 * quarter;
    let off = |turn: f64| (turn - middle + quarter / 2.0).rem_euclid(quarter) - quarter / 2.0;
    let (sum, long) = all
        .iter()
        .map(|(long, turn)| (*long, off(*turn)))
        .filter(|(_, off)| off.abs() < 0.006)
        .fold((0.0, 0.0), |(s, l), (long, off)| (s + off * long, l + long));
    if long == 0.0 {
        return 0.0;
    }
    let turn = middle + sum / long;
    if turn > quarter / 2.0 {
        turn - quarter
    } else {
        turn
    }
}

/// The straight pieces of the lines that are no arcs.
fn segments(lines: &[(Line, bool)]) -> impl Iterator<Item = (P, P)> {
    lines.iter().filter(|(_, arc)| !arc).flat_map(|(line, _)| {
        let closing = line
            .filled
            .then(|| Some((*line.points.last()?, *line.points.first()?)));
        let pairs = line.points.windows(2).map(|w| (w[0], w[1]));
        pairs.chain(closing.flatten())
    })
}

/// Brings the lines that are nearly along the picture or across it to one line each: the faces
/// of a wall go on behind its openings.
fn square(lines: &mut [(Line, bool)]) {
    let turn = main_turn(lines);
    let turned = |p: &mut P, by: f64| {
        let (s, c) = by.sin_cos();
        *p = [p[0] * c - p[1] * s, p[0] * s + p[1] * c];
    };
    let points = |lines: &mut [(Line, bool)], by: f64| {
        for (line, _) in lines {
            line.points.iter_mut().for_each(|p| turned(p, by));
        }
    };
    points(lines, -turn);
    // Whether the piece from `a` to `b` keeps its coordinate `axis`.
    let level = |a: P, b: P, axis: usize| {
        let long = (a[1 - axis] - b[1 - axis]).abs();
        long > 4.0 && (a[axis] - b[axis]).abs() <= (long * 0.02).clamp(1.5, 4.0)
    };
    let rails = [0, 1].map(|axis| {
        let mut all: Vec<(f64, f64)> = segments(lines)
            .filter(|(a, b)| level(*a, *b, axis))
            .map(|(a, b)| (a[axis].midpoint(b[axis]), far(a, b)))
            .collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut rails: Vec<(f64, f64)> = Vec::new();
        for (at, long) in all {
            match rails.last_mut() {
                Some((rail, sum)) if at - *rail < 1.8 => {
                    *rail = (*rail * *sum + at * long) / (*sum + long);
                    *sum += long;
                }
                _ => rails.push((at, long)),
            }
        }
        rails
    });
    for (line, _) in lines.iter_mut().filter(|(_, arc)| !arc) {
        let old = line.points.clone();
        let n = old.len();
        for (k, p) in line.points.iter_mut().enumerate() {
            let before = if k > 0 {
                Some(old[k - 1])
            } else {
                line.filled.then(|| old[n - 1])
            };
            let after = if k + 1 < n {
                Some(old[k + 1])
            } else {
                line.filled.then(|| old[0])
            };
            for axis in [0, 1] {
                let beside = [before, after]
                    .into_iter()
                    .flatten()
                    .find(|other| level(old[k], *other, axis));
                let Some(other) = beside else {
                    continue;
                };
                let middle = old[k][axis].midpoint(other[axis]);
                let rail = rails[axis]
                    .iter()
                    .min_by(|a, b| (a.0 - middle).abs().total_cmp(&(b.0 - middle).abs()));
                if let Some((rail, _)) = rail.filter(|(rail, _)| (rail - middle).abs() < 3.0) {
                    p[axis] = *rail;
                }
            }
        }
        line.points.dedup();
    }
    points(lines, turn);
}

/// The lines of the picture `image`, a pixel of which is `meters` wide.
pub(crate) fn lines(image: &Bitmap, meters: f64) -> Vec<Line> {
    let Some(mut ink) = Ink::of(image) else {
        return Vec::new();
    };
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a size in pixels, within the picture"
    )]
    let side = ((THICK.0 / meters) as usize)
        .max(THICK.1)
        .min(ink.wide.max(ink.high));
    let thick = ink.thick(side);
    let mut out: Vec<(Line, bool)> = thick
        .outlines()
        .into_iter()
        .map(|ring| (simple_ring(ring, OFF), false))
        .filter(|(ring, _)| ring.len() > 2)
        .map(|(points, arc)| {
            let line = Line {
                filled: true,
                points,
            };
            (line, arc)
        })
        .collect();
    // The soft edge of a thick part is no line.
    let edge = thick.along(3, false).turned().along(3, false).turned();
    for (k, v) in ink.on.iter_mut().enumerate() {
        let (x, y) = (k % ink.wide, k / ink.wide);
        *v &= !edge.on[(y + 1).min(ink.high - 1) * ink.wide + (x + 1).min(ink.wide - 1)];
    }
    #[allow(clippy::cast_precision_loss, reason = "a size in pixels")]
    let high = ink.high as f64;
    for path in ink.thinned().paths(SIGN / meters) {
        if path.len() < 5 {
            continue;
        }
        let kept = simple(&path, OFF);
        let shape: Vec<P> = kept.iter().map(|k| path[*k]).collect();
        let mut from = 0;
        for part in cut(&shape) {
            let to = from + part.len() - 1;
            let pixels = &path[kept[from]..=kept[to]];
            from = to;
            let curved = arc(pixels);
            let arc = curved.is_some();
            let line = Line {
                filled: false,
                points: curved.unwrap_or(part),
            };
            out.push((line, arc));
        }
    }
    square(&mut out);
    out.into_iter()
        .map(|(mut line, _)| {
            line.points.iter_mut().for_each(|p| p[1] = high - p[1]);
            line
        })
        .filter(|l| l.points.len() > 1)
        .collect()
}
