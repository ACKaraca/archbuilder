//! What the lines of a floor plan mean: walls from pairs of parallel lines, doors and windows from
//! what interrupts them, columns from closed outlines and names of rooms from texts. It reads
//! lines and names only, changes nothing, and says of every result whether it is sure.

use std::collections::BTreeMap;

use arc_doc::Value;

use crate::underlay::{self, Place};

/// What the lines of a layer stand for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Meaning {
    /// Walls.
    Wall,
    /// Doors.
    Door,
    /// Windows.
    Window,
    /// Columns.
    Column,
    /// Texts that name rooms.
    Name,
    /// Nothing of the building: dimensions, furniture, hatches, frames.
    Ignored,
}

/// The parts of layer names that tell their meaning, English and Turkish, the first match wins.
const WORDS: [(Meaning, &[&str]); 6] = [
    (
        Meaning::Ignored,
        &[
            "DIM",
            "OLCU",
            "OLÇU",
            "ÖLÇÜ",
            "HATCH",
            "TARAMA",
            "PATT",
            "FURN",
            "MOBILYA",
            "MOBİLYA",
            "TEFRIS",
            "TEFRİŞ",
            "GRID",
            "AKS",
            "AXIS",
            "DEFPOINTS",
            "TITLE",
            "ANTET",
            "FRAME",
            "STAIR",
            "STRS",
            "MERDIVEN",
            "MERDİVEN",
            "PLUMB",
            "SANITARY",
            "VITRIFIYE",
            "VİTRİFİYE",
            "ELEC",
            "ELEKTRIK",
            "ELEKTRİK",
            "FLOR",
            "CEIL",
            "TAVAN",
            "SECTION",
            "KESIT",
            "KESİT",
        ],
    ),
    (Meaning::Door, &["DOOR", "KAPI"]),
    (
        Meaning::Window,
        &["WIND", "GLAZ", "PENCERE", "DOGRAMA", "DOĞRAMA"],
    ),
    (Meaning::Column, &["COLS", "COLUMN", "KOLON"]),
    (Meaning::Wall, &["WALL", "DUVAR"]),
    (
        Meaning::Name,
        &["ROOM", "ODA", "MAHAL", "AREA-IDEN", "SPACE"],
    ),
];

/// The meaning the name of a layer tells.
#[must_use]
pub fn meaning_of(layer: &str) -> Option<Meaning> {
    let upper = layer.to_uppercase();
    WORDS
        .iter()
        .find(|(_, words)| words.iter().any(|w| upper.contains(w)))
        .map(|(meaning, _)| *meaning)
}

/// A line of the plan, in meters.
#[derive(Debug, Clone, PartialEq)]
pub struct Trace {
    /// The position of its layer.
    pub layer: u16,
    /// Whether it bounds a fill, and is closed then.
    pub filled: bool,
    /// Its points.
    pub points: Vec<[f64; 2]>,
}

/// A text of the plan.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    /// The position of its layer.
    pub layer: u16,
    /// Its middle, in meters.
    pub at: [f64; 2],
    /// The text.
    pub text: String,
}

/// A wall by its center line.
#[derive(Debug, Clone, PartialEq)]
pub struct Wall {
    /// The start.
    pub start: [f64; 2],
    /// The end.
    pub end: [f64; 2],
    /// The thickness.
    pub thickness: f64,
    /// Whether its lines are on a layer of walls.
    pub sure: bool,
}

/// What an opening holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A door.
    Door,
    /// A window.
    Window,
    /// Nothing: a passage.
    Passage,
}

/// A door or a window.
#[derive(Debug, Clone, PartialEq)]
pub struct Opening {
    /// The position of its wall in [`Found::walls`].
    pub wall: usize,
    /// What it is.
    pub kind: Kind,
    /// The distance of its middle from the start of the wall.
    pub at: f64,
    /// Its width.
    pub width: f64,
    /// The hinge of a door, and where the open leaf ends.
    pub swing: Option<[[f64; 2]; 2]>,
    /// Whether an arc, or lines on a layer of its kind, tell it.
    pub sure: bool,
}

/// A column.
#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    /// The middle.
    pub at: [f64; 2],
    /// Width and depth.
    pub size: [f64; 2],
    /// The turn of the width in radians.
    pub rotation: f64,
}

/// The name of a room.
#[derive(Debug, Clone, PartialEq)]
pub struct Name {
    /// Where it stands.
    pub at: [f64; 2],
    /// The name.
    pub name: String,
    /// The number written with it.
    pub number: Option<String>,
}

/// What was recognized.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Found {
    /// The walls.
    pub walls: Vec<Wall>,
    /// The doors and windows.
    pub openings: Vec<Opening>,
    /// The columns.
    pub columns: Vec<Column>,
    /// The names of rooms and where they stand.
    pub names: Vec<Name>,
    /// The layer the walls were taken from because it looks most like walls.
    pub guessed: Option<String>,
    /// How many lines of each layer nothing was made of.
    pub unused: BTreeMap<String, usize>,
}

/// The thinnest and the thickest wall.
const THICKNESS: (f64, f64) = (0.065, 0.62);
/// How much the faces of the pieces of one wall may differ.
const SAME: f64 = 0.03;
/// The thickest layer between two others of one wall.
const LAYER: f64 = 0.16;
/// How far apart lines may be that are meant to lie on each other.
const NEAR: f64 = 0.012;
/// The turn, in radians, up to which two lines count as parallel.
const PARALLEL: f64 = 0.01;
/// The shortest wall.
const SHORTEST: f64 = 0.25;
/// The shortest wall that is not square to the others.
const ASKEW: f64 = 0.8;
/// The widest interruption of a wall where another wall or a column meets it.
const JUNCTION: f64 = 0.72;
/// The widest gap in a wall that is a passage and not the end of the wall.
const PASSAGE: f64 = 3.2;
/// The narrowest and the widest door or window.
const OPENING: (f64, f64) = (0.35, 6.0);
/// The most layers that are tried for the walls.
const MAX_LAYERS_TRIED: usize = 24;
/// The most lines of a direction that are compared.
const MAX_RAILS: usize = 20_000;

type P = [f64; 2];
type Span = (f64, f64);
/// Which lines can be faces of walls.
type Faces<'a> = &'a dyn Fn(&Seg) -> bool;

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}

fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn far(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// A straight piece of a line of the plan.
#[derive(Debug, Clone, Copy)]
struct Seg {
    a: P,
    b: P,
    /// The direction between 0 and π.
    angle: f64,
    layer: u16,
    role: Option<Meaning>,
}

/// The arc of a door: its center and its two ends.
#[derive(Debug, Clone, Copy)]
struct Swing {
    center: P,
    ends: [P; 2],
}

/// The arc `points` lie on, when they are the quarter a door leaf turns through.
fn swing(points: &[P]) -> Option<Swing> {
    if points.len() < 5 {
        return None;
    }
    let (a, m, b) = (
        *points.first()?,
        *points.get(points.len() / 2)?,
        *points.last()?,
    );
    // The center of the circle through the ends and a point between them.
    let (u, v) = (sub(m, a), sub(b, a));
    let cross = 2.0 * (u[0] * v[1] - u[1] * v[0]);
    if cross.abs() < 1.0e-6 {
        return None;
    }
    let (uu, vv) = (dot(u, u), dot(v, v));
    let center = [
        a[0] + (v[1] * uu - u[1] * vv) / cross,
        a[1] + (u[0] * vv - v[0] * uu) / cross,
    ];
    let radius = far(center, a);
    let sweep = {
        let (p, q) = (sub(a, center), sub(b, center));
        (dot(p, q) / (radius * radius)).clamp(-1.0, 1.0).acos()
    };
    ((0.35..=1.6).contains(&radius)
        && (0.7..=1.75).contains(&sweep)
        && points
            .iter()
            .all(|p| (far(*p, center) - radius).abs() < 0.01 + radius * 0.01))
    .then_some(Swing {
        center,
        ends: [a, b],
    })
}

/// The rectangle `points` bound: its middle, its sides and the turn of the first.
fn rectangle(points: &[P]) -> Option<Column> {
    let mut p = points.to_vec();
    if p.len() == 5 && far(p[0], p[4]) < NEAR {
        p.pop();
    }
    let [a, b, c, d] = p.as_slice() else {
        return None;
    };
    let (w, h) = (far(*a, *b), far(*b, *c));
    let square = dot(sub(*b, *a), sub(*c, *b)).abs() < 0.02 * w * h;
    (square && far(*a, *d) > 0.9 * h && far(*c, *d) > 0.9 * w).then(|| Column {
        at: [(a[0] + c[0]) / 2.0, (a[1] + c[1]) / 2.0],
        size: [w, h],
        rotation: (b[1] - a[1]).atan2(b[0] - a[0]),
    })
}

/// The lines that lie on one infinite line.
#[derive(Debug, Clone)]
struct Rail {
    d: f64,
    spans: Vec<Span>,
}

fn merged(mut spans: Vec<Span>, gap: f64) -> Vec<Span> {
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<Span> = Vec::new();
    for (lo, hi) in spans {
        match out.last_mut() {
            Some(last) if lo <= last.1 + gap => last.1 = last.1.max(hi),
            _ => out.push((lo, hi)),
        }
    }
    out
}

fn common(a: &[Span], b: &[Span]) -> Vec<Span> {
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    while let (Some(p), Some(q)) = (a.get(i), b.get(j)) {
        let (lo, hi) = (p.0.max(q.0), p.1.min(q.1));
        if hi > lo {
            out.push((lo, hi));
        }
        if p.1 < q.1 { i += 1 } else { j += 1 }
    }
    out
}

fn without(a: &[Span], b: &[Span]) -> Vec<Span> {
    let mut out = Vec::new();
    for &(mut lo, hi) in a {
        for &(from, to) in b {
            if to <= lo || from >= hi {
                continue;
            }
            if from > lo {
                out.push((lo, from));
            }
            lo = lo.max(to);
        }
        if hi > lo {
            out.push((lo, hi));
        }
    }
    out
}

fn covered(spans: &[Span], (lo, hi): Span) -> f64 {
    let inside: f64 = spans
        .iter()
        .map(|s| (s.1.min(hi) - s.0.max(lo)).max(0.0))
        .sum();
    inside / (hi - lo).max(1.0e-9)
}

/// Lines of one direction, seen along it.
struct Direction {
    along: P,
    across: P,
}

impl Direction {
    fn of(angle: f64) -> Self {
        let (s, c) = angle.sin_cos();
        Self {
            along: [c, s],
            across: [-s, c],
        }
    }

    fn see(&self, p: P) -> (f64, f64) {
        (dot(p, self.along), dot(p, self.across))
    }

    fn point(&self, s: f64, d: f64) -> P {
        [
            self.along[0] * s + self.across[0] * d,
            self.along[1] * s + self.across[1] * d,
        ]
    }

    /// The rails of `segments`, by their distance.
    fn rails<'a>(&self, segments: impl Iterator<Item = &'a Seg>) -> Vec<Rail> {
        let mut seen: Vec<(f64, Span)> = segments
            .filter_map(|seg| {
                let ((s0, d0), (s1, d1)) = (self.see(seg.a), self.see(seg.b));
                ((d0 - d1).abs() < NEAR).then(|| (d0.midpoint(d1), (s0.min(s1), s0.max(s1))))
            })
            .collect();
        seen.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out: Vec<Rail> = Vec::new();
        for (d, span) in seen {
            match out.last_mut() {
                Some(rail) if d - rail.d < NEAR / 2.0 => rail.spans.push(span),
                _ => out.push(Rail {
                    d,
                    spans: vec![span],
                }),
            }
        }
        for rail in &mut out {
            rail.spans = merged(std::mem::take(&mut rail.spans), NEAR);
        }
        out
    }
}

/// A piece of a wall between its two faces.
#[derive(Debug, Clone, Copy)]
struct Band {
    d: Span,
    s: Span,
}

/// Leaves out lines that repeat at one distance: treads, tiles and hatches.
fn without_patterns(rails: &mut Vec<Rail>) {
    let mut repeated = vec![false; rails.len()];
    let mut from = 0;
    while from + 2 < rails.len() {
        let step = rails[from + 1].d - rails[from].d;
        let mut to = from + 1;
        while to + 1 < rails.len()
            && ((rails[to + 1].d - rails[to].d) - step).abs() < 0.004 + 0.02 * step
            && !common(&rails[to].spans, &rails[to + 1].spans).is_empty()
        {
            to += 1;
        }
        if to - from >= 4 && step < 1.0 {
            repeated[from..=to].fill(true);
        }
        from = to.max(from + 1);
    }
    let mut at = repeated.iter();
    rails.retain(|_| !at.next().copied().unwrap_or_default());
}

/// The pieces of walls between `rails`. Every face bounds one wall only, so the space between two
/// walls is none.
fn bands(rails: &[Rail]) -> Vec<Band> {
    let mut out: Vec<Band> = Vec::new();
    let mut used: Vec<Vec<Span>> = vec![Vec::new(); rails.len()];
    for (i, low) in rails.iter().enumerate() {
        let mut open = without(&low.spans, &merged(used[i].clone(), 0.0));
        for (j, high) in rails.iter().enumerate().skip(i + 1) {
            let t = high.d - low.d;
            if t > THICKNESS.1 || open.is_empty() {
                break;
            }
            let shared = common(&open, &high.spans);
            if t < THICKNESS.0 {
                // A line close to this face: the layer of a wall, whose core is what is wider.
                open = without(&open, &shared);
                continue;
            }
            for span in shared.iter().filter(|s| s.1 - s.0 > 0.05) {
                out.push(Band {
                    d: (low.d, high.d),
                    s: *span,
                });
                used[j].push(*span);
            }
            open = without(&open, &shared);
        }
    }
    out
}

/// Walls of layers: bands side by side become one, and a line close to a face is the face.
fn whole(mut bands: Vec<Band>, rails: &[Rail]) -> Vec<Band> {
    let overlap = |a: Span, b: Span| {
        (a.1.min(b.1) - a.0.max(b.0)).max(0.0) / (a.1 - a.0).min(b.1 - b.0).max(1.0e-9)
    };
    let mut at = 0;
    while at < bands.len() {
        let one = bands[at];
        let beside = bands.iter().enumerate().position(|(k, other)| {
            k > at
                && other.d.0 - one.d.1 < LAYER
                && one.d.0 - other.d.1 < LAYER
                && one.d.1.max(other.d.1) - one.d.0.min(other.d.0) <= THICKNESS.1
                // At a corner the layers end one after the other.
                && overlap(one.s, other.s) > 0.6
                && (one.s.0 - other.s.0).abs() < THICKNESS.1 + 0.1
                && (one.s.1 - other.s.1).abs() < THICKNESS.1 + 0.1
        });
        if let Some(k) = beside {
            let other = bands.swap_remove(k);
            bands[at] = Band {
                d: (one.d.0.min(other.d.0), one.d.1.max(other.d.1)),
                s: (one.s.0.min(other.s.0), one.s.1.max(other.s.1)),
            };
        } else {
            at += 1;
        }
    }
    for band in &mut bands {
        for _ in 0..3 {
            for rail in rails {
                let out = band.d.0 - rail.d;
                let up = rail.d - band.d.1;
                let close = |gap: f64| gap > 0.004 && gap < THICKNESS.0;
                if (close(out) || close(up))
                    && band.d.1 - band.d.0 + out.max(up) <= THICKNESS.1
                    && covered(&rail.spans, band.s) > 0.8
                {
                    if close(out) {
                        band.d.0 = rail.d;
                    } else {
                        band.d.1 = rail.d;
                    }
                }
            }
        }
    }
    bands
}

/// Whether the line `l` reaches out of `s`.
fn goes_on(l: Span, s: Span) -> bool {
    l.0 < s.0 - SAME || l.1 > s.1 + SAME
}

/// An opening seen along its wall.
struct Hole {
    s: Span,
    kind: Kind,
    swing: Option<[P; 2]>,
    sure: bool,
}

/// What the lines tell about the interruption `s` of the wall between `d`.
fn hole(view: &Direction, d: Span, s: Span, swings: &[Swing], inner: &Inner<'_>) -> Option<Hole> {
    let width = s.1 - s.0;
    if !(OPENING.0..=OPENING.1).contains(&width) {
        return None;
    }
    let reach = 0.12 + (d.1 - d.0) * 0.5;
    let leaf = swings.iter().find_map(|swing| {
        let (at, depth) = view.see(swing.center);
        if depth < d.0 - reach || depth > d.1 + reach {
            return None;
        }
        // One end of the arc is the closed leaf, in the wall; the other the open one.
        let depth_of = |p: P| (view.see(p).1 - d.0.midpoint(d.1)).abs();
        let [mut open, mut closed] = swing.ends;
        if depth_of(open) < depth_of(closed) {
            std::mem::swap(&mut open, &mut closed);
        }
        // The leaf turns at one jamb and closes at the other, or in the middle with two leaves.
        let near = |a: f64, b: f64| (a - b).abs() < 0.15;
        let to = view.see(closed).0;
        let fits = [(s.0, s.1), (s.1, s.0)].iter().any(|(jamb, other)| {
            near(at, *jamb) && (near(to, *other) || near(to, s.0.midpoint(s.1)))
        });
        fits.then_some([swing.center, open])
    });
    if leaf.is_some() {
        return Some(Hole {
            s,
            kind: Kind::Door,
            swing: leaf,
            sure: true,
        });
    }
    let lines = |role: Option<Meaning>| {
        inner
            .rails(view, role)
            .iter()
            .any(|r| r.d > d.0 - 0.05 && r.d < d.1 + 0.05 && covered(&r.spans, s) > 0.75)
    };
    let (kind, sure) = if lines(Some(Meaning::Door)) {
        (Kind::Door, true)
    } else if lines(Some(Meaning::Window)) {
        (Kind::Window, true)
    } else if !inner.told && lines(None) {
        (Kind::Window, false)
    } else {
        return None;
    };
    Some(Hole {
        s,
        kind,
        swing: None,
        sure,
    })
}

/// The lines that can tell what is in an opening, by the meaning of their layer. `None` stands for
/// layers without one.
struct Inner<'a> {
    segments: &'a [Seg],
    /// Whether windows have a layer of their own.
    told: bool,
    angle: f64,
    kept: std::cell::RefCell<BTreeMap<u8, std::rc::Rc<Vec<Rail>>>>,
}

impl Inner<'_> {
    fn rails(&self, view: &Direction, role: Option<Meaning>) -> std::rc::Rc<Vec<Rail>> {
        let key = match role {
            Some(Meaning::Door) => 1,
            Some(Meaning::Window) => 2,
            _ => 0,
        };
        std::rc::Rc::clone(self.kept.borrow_mut().entry(key).or_insert_with(|| {
            let of = self
                .segments
                .iter()
                .filter(|s| s.role == role && turned(s.angle, self.angle) < PARALLEL);
            std::rc::Rc::new(view.rails(of))
        }))
    }
}

/// The angle between two directions.
fn turned(a: f64, b: f64) -> f64 {
    let d = (a - b).abs() % std::f64::consts::PI;
    d.min(std::f64::consts::PI - d)
}

/// The directions of `segments`, the longest first.
fn directions<'a>(segments: impl Iterator<Item = &'a Seg>) -> Vec<f64> {
    let mut all: Vec<(f64, f64)> = segments.map(|s| (far(s.a, s.b), s.angle)).collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out: Vec<f64> = Vec::new();
    for (length, angle) in all {
        if length < 0.2 || out.len() >= 64 {
            break;
        }
        if out.iter().all(|o| turned(*o, angle) > PARALLEL) {
            out.push(angle);
        }
    }
    out
}

/// A wall while it is put together, with its holes from its start.
struct Run {
    a: P,
    b: P,
    thickness: f64,
    holes: Vec<Hole>,
    view: Direction,
}

/// Openings drawn between two jambs in the faces `d` of a wall that go on over them. `jambs` are
/// the lines across the walls and what they span.
fn between_jambs(
    view: &Direction,
    d: Span,
    whole: Span,
    jambs: &[(f64, Span)],
    holes: &[Hole],
    swings: &[Swing],
    inner: &Inner<'_>,
) -> Vec<Hole> {
    let mut out = Vec::new();
    let mut across: Vec<f64> = jambs
        .iter()
        .filter(|(s, span)| {
            // A sill or a frame may reach out of the wall.
            span.0 < d.0 + SAME
                && span.1 > d.1 - SAME
                && span.1 - span.0 < d.1 - d.0 + 0.3
                && *s > whole.0 + 0.05
                && *s < whole.1 - 0.05
        })
        .map(|(s, _)| *s)
        .collect();
    across.sort_by(f64::total_cmp);
    across.dedup_by(|a, b| (*a - *b).abs() < NEAR);
    for pair in across.windows(2) {
        let s = (pair[0], pair[1]);
        let free = holes
            .iter()
            .all(|h| h.s.1 <= s.0 + NEAR || h.s.0 >= s.1 - NEAR);
        if !free {
            continue;
        }
        let between = (d.0 + 0.07, d.1 - 0.07);
        let glass = inner.rails(view, None).iter().any(|r| {
            // A line that goes on in the wall is one of its layers.
            let ends = r
                .spans
                .iter()
                .all(|l| l.1 <= s.0 + SAME || l.0 >= s.1 - SAME || !goes_on(*l, s));
            r.d > between.0 && r.d < between.1 && ends && covered(&r.spans, s) > 0.75
        });
        let found = hole(view, d, s, swings, inner);
        out.extend(found.filter(|h| h.sure || glass));
    }
    out
}

/// The jambs of the walls along `angle`, each with its place along them and its span across: short
/// lines, often drawn layer by layer.
fn jambs(angle: f64, all: &[Seg]) -> Vec<(f64, Span)> {
    let square = angle + std::f64::consts::FRAC_PI_2;
    Direction::of(square)
        .rails(all.iter().filter(|s| turned(s.angle, square) < PARALLEL))
        .iter()
        .flat_map(|r| {
            // Where a wall meets another the layers interrupt the other's face a little.
            let spans = merged(r.spans.clone(), SAME);
            spans.into_iter().map(|span| (-r.d, span))
        })
        .filter(|(_, span)| span.1 - span.0 < THICKNESS.1 + 0.1)
        .collect()
}

/// The walls of one direction.
fn runs(angle: f64, faces: &[Seg], all: &[Seg], swings: &[Swing], columns: &[Column]) -> Vec<Run> {
    let view = Direction::of(angle);
    let mut rails = view.rails(faces.iter().filter(|s| turned(s.angle, angle) < PARALLEL));
    if rails.len() > MAX_RAILS {
        return Vec::new();
    }
    without_patterns(&mut rails);
    let mut bands = whole(bands(&rails), &rails);
    bands.sort_by(|a, b| a.d.0.total_cmp(&b.d.0).then(a.s.0.total_cmp(&b.s.0)));
    let inner = Inner {
        segments: all,
        told: all.iter().any(|s| s.role == Some(Meaning::Window)),
        angle,
        kept: std::cell::RefCell::default(),
    };
    let jambs = jambs(angle, all);
    let crossed = |d: Span, s: Span| {
        columns.iter().any(|c| {
            let (at, depth) = view.see(c.at);
            let half = c.size[0].max(c.size[1]) / 2.0 + 0.05;
            depth + half > d.0 && depth - half < d.1 && at - half <= s.0 && at + half >= s.1
        })
    };
    let mut out = Vec::new();
    let mut taken = vec![false; bands.len()];
    for first in 0..bands.len() {
        if taken[first] {
            continue;
        }
        // At the end of a wall a thin layer can be missing; the longest piece has them all.
        let mut d = bands[first].d;
        let start = d;
        let mut longest = 0.0;
        let mut line: Vec<Span> = Vec::new();
        for (k, band) in bands.iter().enumerate().skip(first) {
            if band.d.0 - start.0 > SAME {
                break;
            }
            if !taken[k] && (band.d.1 - start.1).abs() < SAME {
                taken[k] = true;
                line.push(band.s);
                if band.s.1 - band.s.0 > longest {
                    longest = band.s.1 - band.s.0;
                    d = band.d;
                }
            }
        }
        let line = merged(line, NEAR);
        let mut pieces = line.into_iter();
        let Some(mut whole) = pieces.next() else {
            continue;
        };
        let mut holes: Vec<Hole> = Vec::new();
        let mut finish = |whole: Span, holes: Vec<Hole>| {
            let middle = d.0.midpoint(d.1);
            out.push(Run {
                a: view.point(whole.0, middle),
                b: view.point(whole.1, middle),
                thickness: d.1 - d.0,
                holes,
                view: Direction::of(angle),
            });
        };
        for next in pieces {
            let gap = (whole.1, next.0);
            let found = hole(&view, d, gap, swings, &inner).or_else(|| {
                let ends = |at: f64| {
                    let across = |(s, span): &(f64, Span)| {
                        (s - at).abs() < SAME
                            && (span.0 - d.0).abs() < SAME
                            && (span.1 - d.1).abs() < SAME
                    };
                    jambs.iter().any(across)
                };
                // A wall on the other side of a corridor ends at the corridor's own wall.
                let bare = (JUNCTION..PASSAGE).contains(&(gap.1 - gap.0));
                (bare && (ends(gap.0) || ends(gap.1))).then_some(Hole {
                    s: gap,
                    kind: Kind::Passage,
                    swing: None,
                    sure: false,
                })
            });
            if found.is_none() && gap.1 - gap.0 > JUNCTION && !crossed(d, gap) {
                finish(whole, std::mem::take(&mut holes));
                whole = next;
                continue;
            }
            holes.extend(found);
            whole.1 = next.1;
        }
        let more = between_jambs(&view, d, whole, &jambs, &holes, swings, &inner);
        holes.extend(more);
        finish(whole, holes);
    }
    out
}

/// Brings the ends of the walls onto the center lines of the walls they meet.
fn meet(runs: &mut [Run]) {
    let lines: Vec<(P, P, f64)> = runs.iter().map(|r| (r.a, r.b, r.thickness)).collect();
    for (k, run) in runs.iter_mut().enumerate() {
        for end in 0..2 {
            let p = if end == 0 { lines[k].0 } else { lines[k].1 };
            let along = run.view.along;
            let hit = lines
                .iter()
                .enumerate()
                .filter(|(o, _)| *o != k)
                .filter_map(|(_, (a, b, t))| {
                    let v = sub(*b, *a);
                    let length = far(*a, *b);
                    let cross = along[0] * v[1] - along[1] * v[0];
                    if cross.abs() < 0.2 * length {
                        return None;
                    }
                    let w = sub(*a, p);
                    let go = (w[0] * v[1] - w[1] * v[0]) / cross;
                    let on = (w[0] * along[1] - w[1] * along[0]) / cross * length;
                    let slant = length / cross.abs();
                    let reach = (t + run.thickness) * 0.5 * slant + 0.08;
                    // Two walls alike that end here are a corner, whatever else comes close.
                    let ends = on < reach || on > length - reach;
                    let corner = ends && (t - run.thickness).abs() < SAME;
                    (go.abs() < reach && on > -reach && on < length + reach)
                        .then_some((!corner, go))
                })
                .min_by(|a, b| a.0.cmp(&b.0).then(a.1.abs().total_cmp(&b.1.abs())));
            if let Some((_, go)) = hit {
                let to = [p[0] + along[0] * go, p[1] + along[1] * go];
                if end == 0 {
                    run.a = to;
                } else {
                    run.b = to;
                }
            }
        }
    }
}

/// Whether the wall `a` ends on `b` or `b` on `a`.
fn touch(a: &Run, b: &Run) -> bool {
    let on = |p: P, r: &Run| {
        let length = far(r.a, r.b).max(1.0e-9);
        let at = (dot(sub(p, r.a), sub(r.b, r.a)) / length).clamp(0.0, length);
        let foot = [
            r.a[0] + (r.b[0] - r.a[0]) * at / length,
            r.a[1] + (r.b[1] - r.a[1]) * at / length,
        ];
        far(p, foot) < 0.05 + r.thickness * 0.5
    };
    on(a.a, b) || on(a.b, b) || on(b.a, a) || on(b.b, a)
}

/// The walls that belong together by length: lines that only look like a wall touch few others.
fn connected(runs: Vec<Run>) -> Vec<Run> {
    let mut group: Vec<usize> = (0..runs.len()).collect();
    fn root(group: &mut [usize], mut k: usize) -> usize {
        while group[k] != k {
            group[k] = group[group[k]];
            k = group[k];
        }
        k
    }
    for i in 0..runs.len() {
        for j in i + 1..runs.len() {
            if touch(&runs[i], &runs[j]) {
                let (a, b) = (root(&mut group, i), root(&mut group, j));
                group[a] = b;
            }
        }
    }
    let mut total = vec![0.0; runs.len()];
    for (k, run) in runs.iter().enumerate() {
        total[root(&mut group, k)] += far(run.a, run.b);
    }
    let most = total.iter().copied().fold(0.0, f64::max);
    runs.into_iter()
        .enumerate()
        .filter(|(k, _)| total[root(&mut group, *k)] > 0.2 * most)
        .map(|(_, run)| run)
        .collect()
}

/// Whether `text` can name a room: words, not a measure or a mark.
fn names_room(text: &str) -> bool {
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    let digits = text.chars().filter(char::is_ascii_digit).count();
    letters >= 2 && letters > digits * 2 && text.chars().count() <= 60
}

/// The name of a room in the lines of `text`, with a number at its start or its end.
fn room_name(text: &str) -> Option<(String, Option<String>)> {
    // On a line of its own, or beside the name.
    let alone = |l: &&str| (2..=5).contains(&l.len()) && l.bytes().all(|b| b.is_ascii_digit());
    if let Some(number) = text.lines().map(str::trim).find(alone) {
        let name = text.lines().map(str::trim).find(|l| names_room(l))?;
        return Some((name.to_owned(), Some(number.to_owned())));
    }
    text.lines().find_map(name_in)
}

fn name_in(line: &str) -> Option<(String, Option<String>)> {
    let mut words: Vec<&str> = line.split_whitespace().collect();
    let is_number = |w: &str| w.len() > 1 && w.starts_with(|c: char| c.is_ascii_digit());
    let number = if words.last().is_some_and(|w| is_number(w)) {
        words.pop()
    } else if words.first().is_some_and(|w| is_number(w)) {
        Some(words.remove(0))
    } else {
        None
    };
    let number = number.map(|n| n.trim_end_matches(['-', '.', ':']).to_owned());
    let name = words.join(" ");
    names_room(&name).then_some((name, number))
}

/// The lines of a plan, sorted by what they can be.
struct Lines {
    segments: Vec<Seg>,
    swings: Vec<Swing>,
    columns: Vec<Column>,
}

fn lines_of(traces: &[Trace], role: &dyn Fn(u16) -> Option<Meaning>) -> Lines {
    let mut segments: Vec<Seg> = Vec::new();
    let mut swings = Vec::new();
    let mut columns: Vec<Column> = Vec::new();
    for trace in traces {
        let role = role(trace.layer);
        if role == Some(Meaning::Ignored) || role == Some(Meaning::Name) {
            continue;
        }
        if let Some(found) = swing(&trace.points) {
            swings.push(found);
            continue;
        }
        let box_ = rectangle(&trace.points)
            .filter(|c| c.size.iter().all(|v| (0.14..=1.6).contains(v)))
            .filter(|_| {
                role == Some(Meaning::Column) || role != Some(Meaning::Wall) && trace.filled
            });
        if let Some(column) = box_ {
            if columns.iter().all(|c| far(c.at, column.at) > 0.05) {
                columns.push(column);
            }
            continue;
        }
        if role == Some(Meaning::Column) {
            continue;
        }
        let closing = trace
            .filled
            .then(|| Some([*trace.points.last()?, *trace.points.first()?]))
            .flatten();
        let pieces = trace
            .points
            .windows(2)
            .filter_map(|w| <[P; 2]>::try_from(w).ok())
            .chain(closing);
        for [a, b] in pieces {
            if far(a, b) > 0.04 {
                let angle = (b[1] - a[1])
                    .atan2(b[0] - a[0])
                    .rem_euclid(std::f64::consts::PI);
                segments.push(Seg {
                    a,
                    b,
                    angle,
                    layer: trace.layer,
                    role,
                });
            }
        }
    }
    Lines {
        segments,
        swings,
        columns,
    }
}

/// The walls between `faces`, their openings told by the lines `others`.
fn walls_of(faces: &[Seg], others: &[Seg], swings: &[Swing], columns: &[Column]) -> Vec<Run> {
    let directions = directions(faces.iter());
    let Some(main) = directions.first().copied() else {
        return Vec::new();
    };
    let mut walls: Vec<Run> = Vec::new();
    for angle in directions {
        // The lines between two layers at a corner lie askew and are short.
        let square = (turned(angle, main) % std::f64::consts::FRAC_PI_2)
            .min((turned(angle, main) - std::f64::consts::FRAC_PI_2).abs())
            < PARALLEL;
        let least = |r: &Run| if square { r.thickness * 0.6 } else { ASKEW };
        let found = runs(angle, faces, others, swings, columns);
        walls.extend(found.into_iter().filter(|r| far(r.a, r.b) >= least(r)));
    }
    meet(&mut walls);
    walls.retain(|r| far(r.a, r.b) >= SHORTEST);
    // Again without the pieces that turned out to be no walls: some end on those.
    let mut walls = connected(walls);
    meet(&mut walls);
    walls
}

/// The walls of a drawing that names no layer for them, and the layer they are on: the one whose
/// lines make the longest walls, or every line when it holds the most of them.
fn likely(segments: &[Seg], built: &dyn Fn(Faces<'_>) -> Vec<Run>) -> (Vec<Run>, Option<u16>) {
    let mut lengths: BTreeMap<u16, f64> = BTreeMap::new();
    for s in segments.iter().filter(|s| s.role.is_none()) {
        *lengths.entry(s.layer).or_default() += far(s.a, s.b);
    }
    let mut layers: Vec<(u16, f64)> = lengths.into_iter().collect();
    layers.sort_by(|a, b| b.1.total_cmp(&a.1));
    if layers.len() < 2 {
        return (built(&|s| s.role.is_none()), None);
    }
    // Lines of dimensions and furniture are as far apart as thick walls.
    let score = |walls: &[Run]| -> f64 {
        let usual = walls.iter().filter(|w| w.thickness < 0.45);
        usual.map(|w| far(w.a, w.b)).sum()
    };
    let best = layers
        .iter()
        .take(MAX_LAYERS_TRIED)
        .map(|(layer, _)| (built(&|s| s.role.is_none() && s.layer == *layer), *layer))
        .max_by(|a, b| score(&a.0).total_cmp(&score(&b.0)));
    match best {
        Some((walls, layer)) if !walls.is_empty() => (walls, Some(layer)),
        _ => (built(&|s| s.role.is_none()), None),
    }
}

/// What the drawing of the underlay `values` shows where it lies, without its hidden layers.
/// `given` as for [`recognize`]. `None` when it holds no lines.
#[must_use]
pub fn of_underlay(values: &[Option<Value>], given: &BTreeMap<String, Meaning>) -> Option<Found> {
    let drawing = underlay::drawing(values).filter(|d| d.picture.is_none())?;
    let place = Place::of(values);
    let hidden = underlay::hidden_layers(values);
    let point = |p: &[f32; 2]| place.point(p.map(f64::from));
    let shown = |layer: u16| {
        let name = drawing.layers.get(usize::from(layer));
        name.is_some_and(|n| !hidden.contains(&n.as_str()))
    };
    let mut of_text = vec![false; drawing.paths.len()];
    let mut labels = Vec::new();
    for text in &drawing.texts {
        let from = usize::try_from(text.paths.0).ok()?;
        let to = from + usize::try_from(text.paths.1).ok()?;
        let paths = drawing.paths.get(from..to)?;
        of_text.get_mut(from..to)?.fill(true);
        let mut points = paths.iter().flat_map(|p| &p.points);
        let first = *points.next()?;
        let (lo, hi) = points.fold((first, first), |(lo, hi), p| {
            (
                [lo[0].min(p[0]), lo[1].min(p[1])],
                [hi[0].max(p[0]), hi[1].max(p[1])],
            )
        });
        let layer = paths.first()?.layer;
        if shown(layer) {
            labels.push(Label {
                layer,
                at: point(&[lo[0].midpoint(hi[0]), lo[1].midpoint(hi[1])]),
                text: text.text.clone(),
            });
        }
    }
    let traces: Vec<Trace> = drawing
        .paths
        .iter()
        .zip(of_text)
        .filter(|(p, of_text)| !of_text && shown(p.layer))
        .map(|(p, _)| Trace {
            layer: p.layer,
            filled: p.filled,
            points: p.points.iter().map(point).collect(),
        })
        .collect();
    Some(recognize(&traces, &labels, &drawing.layers, given))
}

/// What the lines `traces` and the texts `labels` on `layers` show. `given` are the meanings of
/// layers a person chose; the names of the others tell theirs.
#[must_use]
pub fn recognize(
    traces: &[Trace],
    labels: &[Label],
    layers: &[String],
    given: &BTreeMap<String, Meaning>,
) -> Found {
    let role = |layer: u16| {
        let name = layers.get(usize::from(layer))?;
        given.get(name).copied().or_else(|| meaning_of(name))
    };
    let Lines {
        segments,
        swings,
        columns,
    } = lines_of(traces, &role);
    let sure = segments.iter().any(|s| s.role == Some(Meaning::Wall));
    // Lines on the layer of the walls can only tell a window there when no other layer does.
    let mut others: Vec<Seg> = segments.clone();
    for seg in &mut others {
        if seg.role == Some(Meaning::Wall) {
            seg.role = None;
        }
    }
    let built = |faces: &dyn Fn(&Seg) -> bool| {
        let faces: Vec<Seg> = segments.iter().filter(|s| faces(s)).copied().collect();
        walls_of(&faces, &others, &swings, &columns)
    };
    let (mut walls, guessed) = if sure {
        (built(&|s| s.role == Some(Meaning::Wall)), None)
    } else {
        likely(&segments, &built)
    };
    walls.sort_by(|a, b| {
        (a.a[0].total_cmp(&b.a[0]))
            .then(a.a[1].total_cmp(&b.a[1]))
            .then(a.b[0].total_cmp(&b.b[0]))
            .then(a.b[1].total_cmp(&b.b[1]))
    });
    let mut out = Found {
        guessed: guessed.and_then(|l| layers.get(usize::from(l)).cloned()),
        columns,
        ..Found::default()
    };
    for (k, run) in walls.iter().enumerate() {
        let start = run.view.see(run.a).0;
        for hole in &run.holes {
            out.openings.push(Opening {
                wall: k,
                kind: hole.kind,
                at: hole.s.0.midpoint(hole.s.1) - start,
                width: hole.s.1 - hole.s.0,
                swing: hole.swing,
                sure: hole.sure,
            });
        }
        out.walls.push(Wall {
            start: run.a,
            end: run.b,
            thickness: run.thickness,
            sure,
        });
    }
    let named = labels.iter().any(|l| role(l.layer) == Some(Meaning::Name));
    for label in labels {
        let role = role(label.layer);
        let right = if named {
            role == Some(Meaning::Name)
        } else {
            role.is_none()
        };
        if let Some((name, number)) = room_name(&label.text).filter(|_| right) {
            out.names.push(Name {
                at: label.at,
                name,
                number,
            });
        }
    }
    out.unused = unused(traces, layers, &out);
    out
}

/// The lines that lie on nothing found, by layer.
fn unused(traces: &[Trace], layers: &[String], found: &Found) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for trace in traces {
        let on = |p: &P| {
            found.walls.iter().any(|w| {
                let length = far(w.start, w.end).max(1.0e-9);
                let at = dot(sub(*p, w.start), sub(w.end, w.start)) / length;
                let reach = w.thickness * 0.5 + 0.1;
                let foot = [
                    w.start[0] + (w.end[0] - w.start[0]) * at / length,
                    w.start[1] + (w.end[1] - w.start[1]) * at / length,
                ];
                at > -reach && at < length + reach && far(*p, foot) < reach
            }) || found
                .columns
                .iter()
                .any(|c| far(*p, c.at) < c.size[0].hypot(c.size[1]) / 2.0 + 0.05)
                || found.openings.iter().any(|o| {
                    let Some(w) = found.walls.get(o.wall) else {
                        return false;
                    };
                    let part = o.at / far(w.start, w.end).max(1.0e-9);
                    let at = [
                        w.start[0] + (w.end[0] - w.start[0]) * part,
                        w.start[1] + (w.end[1] - w.start[1]) * part,
                    ];
                    far(*p, at) < o.width * 1.15 + w.thickness
                })
        };
        let ends = trace.points.first().zip(trace.points.last());
        if !ends.is_some_and(|(a, b)| on(a) && on(b)) && swing(&trace.points).is_none() {
            let name = layers.get(usize::from(trace.layer)).cloned();
            *out.entry(name.unwrap_or_default()).or_insert(0) += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;

    struct Sheet(Vec<Trace>, Vec<String>);

    impl Sheet {
        fn line(&mut self, layer: &str, points: &[P]) {
            let at = self.1.iter().position(|l| l == layer).unwrap_or_else(|| {
                self.1.push(layer.to_owned());
                self.1.len() - 1
            });
            self.0.push(Trace {
                layer: u16::try_from(at).unwrap(),
                filled: false,
                points: points.to_vec(),
            });
        }

        fn found(&self) -> Found {
            recognize(&self.0, &[], &self.1, &BTreeMap::new())
        }
    }

    /// Two rooms of 4 m by 5 m: outer walls of 0.3 m, a partition of 0.1 m with a door of 0.9 m,
    /// and a window of 1.5 m in the south wall.
    fn house(wall: &str, glass: &str) -> Sheet {
        let mut s = Sheet(Vec::new(), Vec::new());
        s.line(
            wall,
            &[[0.0, 0.0], [1.0, 0.0], [1.0, 0.3], [0.3, 0.3], [0.3, 5.3]],
        );
        s.line(
            wall,
            &[[0.3, 5.3], [4.3, 5.3], [4.3, 3.0], [4.4, 3.0], [4.4, 5.3]],
        );
        s.line(
            wall,
            &[[4.4, 5.3], [8.4, 5.3], [8.4, 0.3], [4.4, 0.3], [4.4, 2.1]],
        );
        s.line(
            wall,
            &[[4.4, 2.1], [4.3, 2.1], [4.3, 0.3], [2.5, 0.3], [2.5, 0.0]],
        );
        s.line(
            wall,
            &[[2.5, 0.0], [8.7, 0.0], [8.7, 5.6], [0.0, 5.6], [0.0, 0.0]],
        );
        for y in [0.0, 0.12, 0.18, 0.3] {
            s.line(glass, &[[1.0, y], [2.5, y]]);
        }
        let arc: Vec<P> = (0..=16)
            .map(|k| {
                let a = std::f64::consts::FRAC_PI_2 * f64::from(k) / 16.0;
                [4.4 + 0.9 * a.sin(), 2.1 + 0.9 * a.cos()]
            })
            .collect();
        s.line("kapi", &arc);
        s.line("kapi", &[[4.4, 2.1], [5.3, 2.1]]);
        s
    }

    fn is_house(found: &Found) {
        assert_eq!(found.walls.len(), 5, "{:#?}", found.walls);
        let near = |a: f64, b: f64| (a - b).abs() < 0.02;
        let partition = found.walls.iter().position(|w| near(w.thickness, 0.1));
        let partition = partition.unwrap();
        let w = &found.walls[partition];
        assert!(near(w.start[0], 4.35) && near((w.start[1] - w.end[1]).abs(), 5.3));
        assert_eq!(found.openings.len(), 2, "{:#?}", found.openings);
        let of = |kind| found.openings.iter().find(|o| o.kind == kind).unwrap();
        let door = of(Kind::Door);
        assert!(door.wall == partition && near(door.width, 0.9) && near(door.at, 2.4));
        assert!(door.swing.is_some());
        let window = of(Kind::Window);
        assert!(
            near(window.width, 1.5) && near(window.at, 1.6),
            "{window:?}"
        );
    }

    #[test]
    fn a_plan_with_layers_becomes_walls_and_openings() {
        let found = house("DUVAR", "PENCERE").found();
        is_house(&found);
        assert!(found.walls.iter().all(|w| w.sure));
        assert!(found.openings.iter().all(|o| o.sure));
        assert!(found.unused.is_empty(), "{:?}", found.unused);
    }

    #[test]
    fn a_plan_without_layers_does_too() {
        let mut plan = house("0", "0");
        // A stair and a table are no walls.
        for k in 0..12 {
            let x = 5.4 + 0.24 * f64::from(k);
            plan.line("0", &[[x, 4.0], [x, 5.0]]);
        }
        plan.line(
            "0",
            &[[1.0, 2.6], [1.4, 2.6], [1.4, 3.6], [1.0, 3.6], [1.0, 2.6]],
        );
        let found = plan.found();
        is_house(&found);
        assert!(
            found.unused.get("0").is_some_and(|n| *n == 13),
            "{:?}",
            found.unused
        );
    }

    #[test]
    fn a_wall_of_layers_is_one_wall() {
        let mut s = Sheet(Vec::new(), Vec::new());
        for y in [0.0, 0.02, 0.155, 0.205, 0.34, 0.36] {
            s.line("WALLS", &[[0.0, y], [6.0, y]]);
        }
        let found = s.found();
        assert_eq!(found.walls.len(), 1, "{:?}", found.walls);
        assert!((found.walls[0].thickness - 0.36).abs() < 0.001);
    }

    #[test]
    fn layers_and_texts_are_told_by_their_words() {
        assert_eq!(meaning_of("A-WALL-FULL"), Some(Meaning::Wall));
        assert_eq!(meaning_of("dış duvar"), Some(Meaning::Wall));
        assert_eq!(meaning_of("DUVAR TARAMA"), Some(Meaning::Ignored));
        assert_eq!(meaning_of("0"), None);
        let name = |text| room_name(text).map(|(name, number)| (name, number.unwrap_or_default()));
        let is = |name: &str, number: &str| Some((name.to_owned(), number.to_owned()));
        assert_eq!(name("Yatak odası 1"), is("Yatak odası 1", ""));
        assert_eq!(name("Salon  103\n25.38 m²"), is("Salon", "103"));
        assert_eq!(name("WC\n102\n1.96 m²"), is("WC", "102"));
        assert_eq!(name("Derslik 3\n107"), is("Derslik 3", "107"));
        assert_eq!(name("Z04 -\nHOL"), is("HOL", ""));
        assert!(name("K101").is_none() && name("12.50 m²").is_none());
    }
}
