//! Stairs from their treads: lines at equal steps, side by side or one after the other, and the
//! line that is walked along with its arrow.

use super::{Direction, Label, NEAR, P, Seg, Span, directions, far, sub, turned};

/// The least and the greatest depth of a tread.
const TREAD: (f64, f64) = (0.2, 0.42);
/// The least and the greatest width of a flight.
const WIDTH: (f64, f64) = (0.6, 4.0);
/// The most treads of a flight.
const MOST: usize = 30;

/// A stair.
#[derive(Debug, Clone, PartialEq)]
pub struct Stair {
    /// The walking line of each flight, from its first riser to its last, upwards.
    pub runs: Vec<[P; 2]>,
    /// The width of the flights.
    pub width: f64,
    /// The depth of a tread.
    pub tread: f64,
    /// The risers the plan shows.
    pub risers: usize,
    /// Whether an arrow or a word says which way goes up.
    pub sure: bool,
}

/// Treads in one row.
#[derive(Debug, Clone)]
struct Flight {
    ends: [P; 2],
    width: f64,
    tread: f64,
    lines: usize,
}

/// The flights among `segments`; `least` is how many lines make one.
fn flights(segments: &[Seg], least: usize) -> Vec<Flight> {
    let mut out: Vec<Flight> = Vec::new();
    for angle in directions(segments.iter()) {
        let view = Direction::of(angle);
        // Each line across a flight with what it spans.
        let mut lines: Vec<(Span, f64)> = segments
            .iter()
            .filter(|s| turned(s.angle, angle) < super::PARALLEL)
            .map(|s| {
                let ((s0, d0), (s1, d1)) = (view.see(s.a), view.see(s.b));
                ((s0.min(s1), s0.max(s1)), d0.midpoint(d1))
            })
            .filter(|(s, _)| (WIDTH.0..=WIDTH.1).contains(&(s.1 - s.0)))
            .collect();
        lines.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut taken = vec![false; lines.len()];
        for first in 0..lines.len() {
            if taken[first] {
                continue;
            }
            let (span, start) = lines[first];
            // The lines with the same span, each at another height.
            let mut row: Vec<(usize, f64)> = vec![(first, start)];
            for (k, (s, d)) in lines.iter().enumerate().skip(first + 1) {
                let last = row.last().map_or(start, |r| r.1);
                if d - last > TREAD.1 + 0.02 {
                    break;
                }
                let alike = (s.0 - span.0).abs() < 0.06 && (s.1 - span.1).abs() < 0.06;
                if alike && !taken[k] && d - last > NEAR {
                    row.push((k, *d));
                }
            }
            // The longest part with one step.
            let mut best = (0, 0);
            let mut from = 0;
            while from + 1 < row.len() {
                let step = row[from + 1].1 - row[from].1;
                let mut to = from + 1;
                while to + 1 < row.len() && (row[to + 1].1 - row[to].1 - step).abs() < 0.015 {
                    to += 1;
                }
                if (TREAD.0..=TREAD.1).contains(&step) && to - from > best.1 - best.0 {
                    best = (from, to);
                }
                from = to;
            }
            let count = best.1 - best.0 + 1;
            if best.1 == 0 || count < least || count > MOST {
                continue;
            }
            for (k, _) in &row[best.0..=best.1] {
                taken[*k] = true;
            }
            let (low, high) = (row[best.0].1, row[best.1].1);
            let middle = span.0.midpoint(span.1);
            #[allow(clippy::cast_precision_loss, reason = "at most thirty")]
            let tread = (high - low) / (count - 1) as f64;
            out.push(Flight {
                ends: [view.point(middle, low), view.point(middle, high)],
                width: span.1 - span.0,
                tread,
                lines: count,
            });
        }
    }
    out
}

/// A line that is walked along, from where it starts to its arrow.
struct Way {
    points: Vec<P>,
    /// Whether an arrow is at its end.
    arrow: bool,
}

/// The lines of `traces` that cross treads, the end with an arrow last.
fn ways(traces: &[&[P]], flights: &[Flight]) -> Vec<Way> {
    let on = |p: P| {
        flights.iter().any(|f| {
            let d = sub(f.ends[1], f.ends[0]);
            let n = d[0].hypot(d[1]);
            let v = sub(p, f.ends[0]);
            let along = (v[0] * d[0] + v[1] * d[1]) / n;
            let off = (v[0] * d[1] - v[1] * d[0]).abs() / n;
            along > -f.width && along < n + f.width && off < f.width * 0.3
        })
    };
    let long = |points: &[P]| -> f64 { points.windows(2).map(|w| far(w[0], w[1])).sum() };
    let walked = |points: &&[P]| {
        long(points) > 0.8
            && points.len() < 12
            && far(points[0], points[points.len() - 1]) > 0.1
            && points.windows(2).all(|w| {
                let m = [w[0][0].midpoint(w[1][0]), w[0][1].midpoint(w[1][1])];
                on(m) || far(w[0], w[1]) < 2.5
            })
            && flights.iter().any(|f| {
                // It runs with a flight, not across it.
                points.windows(2).any(|w| {
                    let (u, v) = (sub(w[1], w[0]), sub(f.ends[1], f.ends[0]));
                    let (a, b) = (u[0].hypot(u[1]), v[0].hypot(v[1]));
                    let m = [w[0][0].midpoint(w[1][0]), w[0][1].midpoint(w[1][1])];
                    let cos = (u[0] * v[0] + u[1] * v[1]).abs() / (a * b).max(1.0e-9);
                    cos > 0.98 && a > f.tread * 1.5 && on(m)
                })
            })
    };
    let heads: Vec<P> = traces
        .iter()
        .filter(|t| t.len() >= 2 && long(t) < 1.2 && !walked(t))
        .flat_map(|t| t.iter().copied())
        .collect();
    let mut out = Vec::new();
    for t in traces.iter().filter(|t| walked(t)) {
        let mut points = t.to_vec();
        // An arrow is short lines at an end, or the last piece of the line itself bent back.
        let near = |p: P| heads.iter().filter(|h| far(**h, p) < 0.3).count();
        let (a, b) = (near(points[0]), near(points[points.len() - 1]));
        if a > b {
            points.reverse();
        }
        out.push(Way {
            arrow: a != b,
            points,
        });
    }
    out
}

/// What the words say of the way: up from their place, or down from it.
fn word(text: &str) -> Option<bool> {
    let t = text.to_uppercase();
    let is = |all: &[&str]| {
        t.split(|c: char| !c.is_alphabetic())
            .any(|w| all.contains(&w))
    };
    if is(&["ÇIKIŞ", "CIKIS", "ÇIK", "YUKARI", "UP"]) {
        Some(true)
    } else if is(&["İNİŞ", "INIS", "INIŞ", "İN", "AŞAĞI", "ASAGI", "DN", "DOWN"]) {
        Some(false)
    } else {
        None
    }
}

/// How far along `way` the point nearest to `p` is, and how far it is off.
fn along(way: &[P], p: P) -> (f64, f64) {
    let mut done = 0.0;
    let mut best = (0.0, f64::INFINITY);
    for w in way.windows(2) {
        let d = sub(w[1], w[0]);
        let n = d[0].hypot(d[1]).max(1.0e-9);
        let v = sub(p, w[0]);
        let t = ((v[0] * d[0] + v[1] * d[1]) / n).clamp(0.0, n);
        let off = far(p, [w[0][0] + d[0] * t / n, w[0][1] + d[1] * t / n]);
        if off < best.1 {
            best = (done + t, off);
        }
        done += n;
    }
    best
}

/// Flights that belong to one stair: their ends lie no farther apart than a landing.
fn together(flights: Vec<Flight>) -> Vec<Vec<Flight>> {
    let mut out: Vec<Vec<Flight>> = Vec::new();
    for flight in flights {
        let near = |o: &Flight| {
            let reach = flight.width.max(o.width) * 1.5 + 0.3;
            let close = flight
                .ends
                .iter()
                .any(|a| o.ends.iter().any(|b| far(*a, *b) < reach));
            close && (flight.width - o.width).abs() < 0.25
        };
        let (mut own, rest): (Vec<_>, Vec<_>) = out.into_iter().partition(|g| g.iter().any(near));
        out = rest;
        let mut group = vec![flight];
        group.extend(own.drain(..).flatten());
        out.push(group);
    }
    out
}

/// Puts the flights in the order they are walked, each from its foot to its head; the flag says
/// whether the plan tells the way.
fn walked(mut group: Vec<Flight>, ways: &[Way], labels: &[Label]) -> (Vec<Flight>, bool) {
    let crosses = |w: &&Way| {
        group
            .iter()
            .filter(|f| {
                f.ends
                    .iter()
                    .all(|e| along(&w.points, *e).1 < f.width * 0.5)
            })
            .count()
    };
    let way = ways
        .iter()
        .filter(|w| crosses(w) > 0)
        .max_by_key(|w| (crosses(w), w.arrow));
    let foot = way.map(|w| w.points[0]);
    let said = labels
        .iter()
        .filter_map(|l| Some((word(&l.text)?, l.at)))
        .filter(|(_, at)| {
            group
                .iter()
                .any(|f| f.ends.iter().any(|e| far(*e, *at) < f.width + 1.0))
        })
        .min_by(|a, b| {
            let d = |p: P| foot.map_or(0.0, |f| far(f, p));
            d(a.1).total_cmp(&d(b.1))
        });
    if let Some(way) = way {
        for f in &mut group {
            let [a, b] = f.ends.map(|e| along(&way.points, e).0);
            if a > b {
                f.ends.reverse();
            }
        }
        group.sort_by(|a, b| {
            let at = |f: &Flight| along(&way.points, f.ends[0]).0;
            at(a).total_cmp(&at(b))
        });
        // An arrow that starts at the word "down" points down.
        let ends = [way.points[0], way.points[way.points.len() - 1]];
        let down = said.is_some_and(|(up, at)| {
            let from_foot = far(at, ends[0]) <= far(at, ends[1]);
            up != from_foot
        });
        if down {
            turned_round(&mut group);
        }
        return (group, way.arrow || said.is_some());
    }
    // Without a line the flights follow each other over their nearest ends.
    if let [a, b] = group.as_mut_slice() {
        let pairs = [(0, 0), (0, 1), (1, 0), (1, 1)];
        let near = pairs
            .into_iter()
            .min_by(|x, y| {
                let d = |(i, j): (usize, usize)| far(a.ends[i], b.ends[j]);
                d(*x).total_cmp(&d(*y))
            })
            .unwrap_or((1, 0));
        // Side by side both pairs of ends are as near: the landing is at the far end.
        if near.0 == 0 {
            a.ends.reverse();
        }
        if near.1 == 1 {
            b.ends.reverse();
        }
    } else if group.len() > 2 {
        return (Vec::new(), false);
    }
    if let Some((up, at)) = said {
        let first = group.first().map_or(at, |f| f.ends[0]);
        let last = group.last().map_or(at, |f| f.ends[1]);
        if (far(at, first) <= far(at, last)) != up {
            turned_round(&mut group);
        }
    }
    (group, said.is_some())
}

fn turned_round(group: &mut [Flight]) {
    group.reverse();
    for f in group {
        f.ends.reverse();
    }
}

/// The stairs that `segments` and `traces` show. `named` says that they are on a layer of stairs;
/// other lines need more treads to be one.
pub(super) fn stairs(
    segments: &[Seg],
    traces: &[&[P]],
    labels: &[Label],
    named: bool,
) -> Vec<Stair> {
    let flights = flights(segments, if named { 3 } else { 6 });
    let ways = ways(traces, &flights);
    let mut out = Vec::new();
    for group in together(flights) {
        let (group, sure) = walked(group, &ways, labels);
        // Lines without a layer are a stair only when something says which way it goes.
        if group.is_empty() || !(named || sure) {
            continue;
        }
        #[allow(clippy::cast_precision_loss, reason = "a few flights")]
        let mean = |of: fn(&Flight) -> f64| group.iter().map(of).sum::<f64>() / group.len() as f64;
        out.push(Stair {
            width: mean(|f| f.width),
            tread: mean(|f| f.tread),
            risers: group.iter().map(|f| f.lines).sum(),
            runs: group.iter().map(|f| f.ends).collect(),
            sure,
        });
    }
    out
}
