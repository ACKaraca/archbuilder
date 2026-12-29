//! Walls along arcs: two faces around one center, and what interrupts them.

use std::f64::consts::TAU;

use super::{
    Kind, LAYER, Meaning, NEAR, OPENING, Opening, P, PASSAGE, Run, SAME, SHORTEST, Seg, Span,
    Swing, THICKNESS, Wall, common, far, merged, sub,
};

/// The flattest and the tightest arc of a wall.
const RADIUS: (f64, f64) = (0.5, 200.0);
/// The least turn of an arc.
const LEAST: f64 = 0.12;

/// An arc of the plan, counterclockwise from `span.0` to `span.1`.
#[derive(Debug, Clone, Copy)]
pub(super) struct Bow {
    pub center: P,
    pub radius: f64,
    pub span: Span,
    pub layer: u16,
    pub role: Option<Meaning>,
}

impl Bow {
    fn point(&self, angle: f64) -> P {
        at(self.center, self.radius, angle)
    }
}

fn at(center: P, radius: f64, angle: f64) -> P {
    let (s, c) = angle.sin_cos();
    [center[0] + radius * c, center[1] + radius * s]
}

fn angle_of(center: P, p: P) -> f64 {
    let d = sub(p, center);
    d[1].atan2(d[0])
}

/// The circle through three points.
fn circle(a: P, m: P, b: P) -> Option<(P, f64)> {
    let (u, v) = (sub(m, a), sub(b, a));
    let cross = 2.0 * (u[0] * v[1] - u[1] * v[0]);
    if cross.abs() < 1.0e-9 {
        return None;
    }
    let (uu, vv) = (u[0] * u[0] + u[1] * u[1], v[0] * v[0] + v[1] * v[1]);
    let center = [
        a[0] + (v[1] * uu - u[1] * vv) / cross,
        a[1] + (u[0] * vv - v[0] * uu) / cross,
    ];
    Some((center, far(center, a)))
}

/// The arcs in the line `points` with the positions of the points they start and end at: at least
/// three pieces of one length that turn alike.
pub(super) fn arcs(points: &[P]) -> Vec<(usize, usize, P, f64, Span)> {
    let turn = |k: usize| {
        let (u, v) = (
            sub(points[k + 1], points[k]),
            sub(points[k + 2], points[k + 1]),
        );
        (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1])
    };
    let length = |k: usize| far(points[k], points[k + 1]);
    let mut out = Vec::new();
    let mut from = 0;
    while from + 3 < points.len() {
        let first = turn(from);
        let mut to = from + 2;
        if (0.004..0.7).contains(&first.abs()) {
            while to + 1 < points.len()
                && (turn(to - 1) - first).abs() < 0.004 + first.abs() * 0.08
                && (length(to) - length(from)).abs() < 0.004 + length(from) * 0.05
            {
                to += 1;
            }
        }
        if to - from < 3 {
            from += 1;
            continue;
        }
        let found = circle(points[from], points[from.midpoint(to)], points[to]);
        let sound = found.filter(|(center, radius)| {
            (RADIUS.0..=RADIUS.1).contains(radius)
                && points[from..=to]
                    .iter()
                    .all(|p| (far(*p, *center) - radius).abs() < 0.01 + radius * 0.001)
        });
        if let Some((center, radius)) = sound {
            #[allow(clippy::cast_precision_loss, reason = "a few hundred pieces")]
            let sweep = (first.abs() * (to - from) as f64).min(TAU);
            let start = if first > 0.0 { from } else { to };
            let a = angle_of(center, points[start]);
            if sweep >= LEAST {
                out.push((from, to, center, radius, (a, a + sweep)));
                from = to;
                continue;
            }
        }
        from += 1;
    }
    out
}

/// The faces around one center, by their radius.
struct Ring {
    center: P,
    faces: Vec<(f64, Vec<Span>)>,
}

/// The arcs of `bows` by their centers, their spans counted from one angle on.
fn rings<'a>(bows: impl Iterator<Item = &'a Bow>) -> Vec<Ring> {
    let mut out: Vec<(Ring, f64)> = Vec::new();
    for bow in bows {
        // Flattened arcs give their center to a part of their radius only.
        let near = |r: &Ring| far(r.center, bow.center) < 0.03 + bow.radius * 0.004;
        let k = out.iter().position(|(r, _)| near(r)).unwrap_or_else(|| {
            let ring = Ring {
                center: bow.center,
                faces: Vec::new(),
            };
            out.push((ring, bow.span.0));
            out.len() - 1
        });
        let (ring, zero) = &mut out[k];
        let from = (bow.span.0 - *zero + 1.0e-3).rem_euclid(TAU) - 1.0e-3 + *zero;
        let span = (from, from + bow.span.1 - bow.span.0);
        match ring
            .faces
            .iter_mut()
            .find(|(r, _)| (*r - bow.radius).abs() < NEAR)
        {
            Some((_, spans)) => spans.push(span),
            None => ring.faces.push((bow.radius, vec![span])),
        }
    }
    let mut rings: Vec<Ring> = out.into_iter().map(|(r, _)| r).collect();
    for ring in &mut rings {
        ring.faces.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (radius, spans) in &mut ring.faces {
            *spans = merged(std::mem::take(spans), NEAR / *radius);
        }
    }
    rings
}

/// What tells the openings of arc walls.
pub(super) struct Around<'a> {
    pub swings: &'a [Swing],
    pub bows: &'a [Bow],
    pub segments: &'a [Seg],
    /// Whether windows have a layer of their own.
    pub told: bool,
}

impl Around<'_> {
    /// What is in the gap `gap` of the wall around `center` between the radii `r`.
    fn hole(&self, center: P, r: Span, gap: Span) -> Option<(Kind, Option<[P; 2]>, bool)> {
        let mid = r.0.midpoint(r.1);
        let width = (gap.1 - gap.0) * mid;
        if !(OPENING.0..=OPENING.1).contains(&width) {
            return None;
        }
        let jambs = [at(center, mid, gap.0), at(center, mid, gap.1)];
        let reach = 0.15 + (r.1 - r.0);
        let leaf = self.swings.iter().find_map(|s| {
            let k = jambs.iter().position(|j| far(*j, s.center) < reach)?;
            let other = jambs[1 - k];
            let [a, b] = s.ends;
            let (closed, open) = if far(a, other) < far(b, other) {
                (a, b)
            } else {
                (b, a)
            };
            (far(closed, other) < reach + width * 0.5).then_some([s.center, open])
        });
        if leaf.is_some() {
            return Some((Kind::Door, leaf, true));
        }
        let middle = at(center, mid, gap.0.midpoint(gap.1));
        let close = (r.1 - r.0).max(width * 0.2);
        let role = |wanted: Option<Meaning>| {
            self.bows
                .iter()
                .filter(|b| b.role == wanted)
                .any(|b| far(b.point(b.span.0.midpoint(b.span.1)), middle) < close)
                || self.segments.iter().filter(|s| s.role == wanted).any(|s| {
                    let m = [s.a[0].midpoint(s.b[0]), s.a[1].midpoint(s.b[1])];
                    far(m, middle) < close && far(s.a, s.b) > width * 0.6
                })
        };
        if role(Some(Meaning::Door)) {
            Some((Kind::Door, None, true))
        } else if role(Some(Meaning::Window)) {
            Some((Kind::Window, None, true))
        } else if !self.told && role(None) {
            Some((Kind::Window, None, false))
        } else {
            (width <= PASSAGE).then_some((Kind::Passage, None, false))
        }
    }

    /// Windows drawn between the faces of a wall that go on over them.
    fn inside(&self, center: P, r: Span, whole: Span, gaps: &[Span]) -> Vec<Span> {
        let mut out: Vec<Span> = Vec::new();
        for bow in self.bows {
            let within = bow.role == Some(Meaning::Window)
                && far(bow.center, center) < 0.03 + bow.radius * 0.004
                && bow.radius > r.0 - SAME
                && bow.radius < r.1 + SAME;
            if !within {
                continue;
            }
            let from = (bow.span.0 - whole.0 + 1.0e-3).rem_euclid(TAU) - 1.0e-3 + whole.0;
            let span = (from, from + bow.span.1 - bow.span.0);
            let width = (span.1 - span.0) * r.0.midpoint(r.1);
            let free = gaps
                .iter()
                .chain(&out)
                .all(|g| g.1 <= span.0 + 0.01 || g.0 >= span.1 - 0.01);
            if free
                && span.1 < whole.1 - 0.001
                && span.0 > whole.0 + 0.001
                && (OPENING.0..=OPENING.1).contains(&width)
            {
                out.push(span);
            }
        }
        out
    }
}

/// The walls along arcs between the faces `faces`, each with its openings, whose wall is yet to
/// be numbered.
pub(super) fn walls(faces: &[Bow], around: &Around<'_>, sure: bool) -> Vec<(Wall, Vec<Opening>)> {
    let mut out = Vec::new();
    for ring in rings(faces.iter()) {
        let mut used = vec![false; ring.faces.len()];
        for i in 0..ring.faces.len() {
            if used[i] {
                continue;
            }
            // The farthest face that is still of this wall, over its layers.
            let mut last = None;
            let mut reached = ring.faces[i].0;
            for (j, (radius, spans)) in ring.faces.iter().enumerate().skip(i + 1) {
                let whole = radius - ring.faces[i].0;
                let near = last.is_none() || radius - reached < LAYER;
                if whole > THICKNESS.1 || !near || common(&ring.faces[i].1, spans).is_empty() {
                    break;
                }
                reached = *radius;
                if whole >= THICKNESS.0 {
                    last = Some(j);
                }
            }
            let Some(j) = last else {
                continue;
            };
            used[i..=j].fill(true);
            let r = (ring.faces[i].0, ring.faces[j].0);
            let mut pieces = common(&ring.faces[i].1, &ring.faces[j].1).into_iter();
            let Some(mut whole) = pieces.next() else {
                continue;
            };
            let mut holes = Vec::new();
            for next in pieces {
                let gap = (whole.1, next.0);
                if let Some(found) = around.hole(ring.center, r, gap) {
                    holes.push((gap, found));
                    whole.1 = next.1;
                } else {
                    out.extend(made(&ring, r, whole, &std::mem::take(&mut holes), sure));
                    whole = next;
                }
            }
            let gaps: Vec<Span> = holes.iter().map(|h| h.0).collect();
            let more = around.inside(ring.center, r, whole, &gaps);
            holes.extend(more.into_iter().map(|s| (s, (Kind::Window, None, true))));
            out.extend(made(&ring, r, whole, &holes, sure));
        }
    }
    out
}

type Hole = (Span, (Kind, Option<[P; 2]>, bool));

/// The wall over `whole`; one that goes round more than half a circle is two.
fn made(
    ring: &Ring,
    r: Span,
    whole: Span,
    holes: &[Hole],
    sure: bool,
) -> Vec<(Wall, Vec<Opening>)> {
    let mid = r.0.midpoint(r.1);
    let sweep = whole.1 - whole.0;
    if sweep * mid < SHORTEST {
        return Vec::new();
    }
    let mut parts = vec![whole];
    if sweep > 3.0 {
        // Not through an opening.
        let half = whole.0.midpoint(whole.1);
        let cut = holes
            .iter()
            .find(|(s, _)| s.0 < half && s.1 > half)
            .map_or(half, |(s, _)| s.1 + 0.2 / mid);
        parts = vec![(whole.0, cut), (cut, whole.1)];
    }
    parts
        .into_iter()
        .map(|(from, to)| {
            let wall = Wall {
                start: at(ring.center, mid, from),
                end: at(ring.center, mid, to),
                thickness: r.1 - r.0,
                sure,
                bulge: ((to - from) / 4.0).tan(),
            };
            let openings = holes
                .iter()
                .filter(|(s, _)| s.0 >= from && s.1 <= to)
                .map(|(s, (kind, swing, sure))| Opening {
                    wall: 0,
                    kind: *kind,
                    at: (s.0.midpoint(s.1) - from) * mid,
                    width: 2.0 * mid * ((s.1 - s.0) / 2.0).sin(),
                    swing: *swing,
                    sure: *sure,
                    height: None,
                    sill: None,
                })
                .collect();
            (wall, openings)
        })
        .collect()
}

/// Brings the ends of the straight walls `runs` onto the center line of the arc walls they meet.
pub(super) fn meet(runs: &mut [Run], arcs: &[(Wall, Vec<Opening>)]) {
    for run in runs {
        for end in 0..2 {
            let p = if end == 0 { run.a } else { run.b };
            let along = run.view.along;
            let hit = arcs
                .iter()
                .filter_map(|(w, _)| {
                    let (center, radius) = w.circle()?;
                    let reach = (w.thickness + run.thickness) * 0.75 + 0.08;
                    // Where the line of the wall cuts the circle.
                    let d = sub(p, center);
                    let b = d[0] * along[0] + d[1] * along[1];
                    let c = d[0] * d[0] + d[1] * d[1] - radius * radius;
                    let root = (b * b - c).max(0.0).sqrt();
                    let go = [-b - root, -b + root]
                        .into_iter()
                        .min_by(|x, y| x.abs().total_cmp(&y.abs()))?;
                    let to = [p[0] + along[0] * go, p[1] + along[1] * go];
                    (go.abs() < reach && w.reaches(to, reach)).then_some((go, to))
                })
                .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()));
            if let Some((_, to)) = hit {
                if end == 0 {
                    run.a = to;
                } else {
                    run.b = to;
                }
            }
        }
    }
}

/// Brings the ends of the arc walls onto the ends of the straight walls they go over into.
pub(super) fn end_on(arcs: &mut [(Wall, Vec<Opening>)], runs: &[Run]) {
    for (wall, openings) in arcs {
        let Some((center, radius)) = wall.circle() else {
            continue;
        };
        let near = |p: P| {
            runs.iter()
                .flat_map(|r| [(r.a, r.thickness), (r.b, r.thickness)])
                .filter(|(q, t)| {
                    far(*q, p) < (t + wall.thickness) * 0.75 + 0.05
                        && (far(*q, center) - radius).abs() < 0.03 + radius * 0.002
                })
                .min_by(|a, b| far(a.0, p).total_cmp(&far(b.0, p)))
                .map(|(q, _)| q)
        };
        let turn = 4.0 * wall.bulge.atan();
        let ends = [near(wall.start), near(wall.end)];
        let moved = |from: P, to: Option<P>| {
            to.map_or(0.0, |to| {
                let d = angle_of(center, to) - angle_of(center, from);
                (d + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0
            })
        };
        let (first, last) = (moved(wall.start, ends[0]), moved(wall.end, ends[1]));
        let sweep = turn - first + last;
        if (first == 0.0 && last == 0.0) || sweep <= LEAST {
            continue;
        }
        wall.start = ends[0].unwrap_or(wall.start);
        wall.end = ends[1].unwrap_or(wall.end);
        wall.bulge = (sweep / 4.0).tan();
        for o in openings {
            o.at -= first * radius;
        }
    }
}

impl Wall {
    /// The center and the radius of an arc wall.
    #[must_use]
    pub fn circle(&self) -> Option<(P, f64)> {
        if self.bulge == 0.0 {
            return None;
        }
        let d = sub(self.end, self.start);
        let chord = d[0].hypot(d[1]);
        let radius = chord * (1.0 + self.bulge * self.bulge) / (4.0 * self.bulge.abs());
        // From the middle of the chord to the center, to the left of the line for a turn to it.
        let away = chord * (1.0 - self.bulge * self.bulge) / (4.0 * self.bulge);
        let middle = [
            self.start[0].midpoint(self.end[0]),
            self.start[1].midpoint(self.end[1]),
        ];
        (chord > 1.0e-9).then(|| {
            let n = [-d[1] / chord, d[0] / chord];
            ([middle[0] + n[0] * away, middle[1] + n[1] * away], radius)
        })
    }

    /// Its length along its line.
    #[must_use]
    pub fn length(&self) -> f64 {
        self.circle().map_or_else(
            || far(self.start, self.end),
            |(_, r)| 4.0 * self.bulge.atan().abs() * r,
        )
    }

    /// The point `along` its line from the start.
    #[must_use]
    pub fn point(&self, along: f64) -> P {
        if let Some((center, r)) = self.circle() {
            let from = angle_of(center, self.start);
            return at(center, r, from + along / r * self.bulge.signum());
        }
        let part = along / far(self.start, self.end).max(1.0e-9);
        [
            self.start[0] + (self.end[0] - self.start[0]) * part,
            self.start[1] + (self.end[1] - self.start[1]) * part,
        ]
    }

    /// Whether `p` is within `reach` of its line.
    #[must_use]
    pub fn reaches(&self, p: P, reach: f64) -> bool {
        if let Some((center, r)) = self.circle() {
            let sweep = 4.0 * self.bulge.atan();
            let from = angle_of(center, self.start);
            let turn = if sweep > 0.0 {
                (angle_of(center, p) - from).rem_euclid(TAU)
            } else {
                (from - angle_of(center, p)).rem_euclid(TAU)
            };
            let over = reach / r;
            return (far(p, center) - r).abs() < reach
                && (turn < sweep.abs() + over || turn > TAU - over);
        }
        let length = far(self.start, self.end).max(1.0e-9);
        let d = sub(self.end, self.start);
        let v = sub(p, self.start);
        let at = (v[0] * d[0] + v[1] * d[1]) / length;
        at > -reach && at < length + reach && far(p, self.point(at)) < reach
    }
}
