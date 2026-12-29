//! What the lines of a floor plan mean: walls from pairs of parallel lines and arcs, doors and
//! windows from what interrupts them, columns from closed outlines, stairs from treads, furniture
//! from blocks, names of rooms and heights from texts, and which plan of a drawing is of which
//! storey. It reads lines and names only, changes nothing, and says of every result whether it is
//! sure.

use std::collections::BTreeMap;

use curve::{Around, Bow};

use arc_doc::Value;

use crate::underlay::{self, Place};

mod curve;
mod notes;
mod pieces;
mod plans;
mod stairs;

pub use notes::level;
pub use pieces::{Piece, family_of};
pub use plans::{Plan, floor_of, floors_of, over};
pub use stairs::Stair;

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
    /// Stairs.
    Stair,
    /// Furniture and fixtures.
    Furniture,
    /// Nothing of the building: dimensions, hatches, frames.
    Ignored,
}

/// The parts of layer names that tell their meaning, English and Turkish, the first match wins.
const WORDS: [(Meaning, &[&str]); 8] = [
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
            "GRID",
            "AKS",
            "AXIS",
            "DEFPOINTS",
            "TITLE",
            "ANTET",
            "FRAME",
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
    (Meaning::Stair, &["STAIR", "STRS", "MERDIVEN", "MERDİVEN"]),
    (
        Meaning::Furniture,
        &[
            "FURN",
            "MOBILYA",
            "MOBİLYA",
            "TEFRIS",
            "TEFRİŞ",
            "PLUMB",
            "SANITARY",
            "VITRIFIYE",
            "VİTRİFİYE",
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
    /// The tangent of a quarter of the turn of an arc from the start to the end, positive
    /// counterclockwise; 0 for a straight wall.
    pub bulge: f64,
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
    /// The height written beside it.
    pub height: Option<f64>,
    /// The height of the sill written beside a window.
    pub sill: Option<f64>,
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
    /// The stairs.
    pub stairs: Vec<Stair>,
    /// The furniture and fixtures.
    pub pieces: Vec<Piece>,
    /// The height most marks of levels state for the floor.
    pub level: Option<f64>,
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
    bows: Vec<Bow>,
}

/// The straight pieces of `trace`.
fn pieces_of(trace: &Trace, role: Option<Meaning>) -> impl Iterator<Item = Seg> {
    let closing = trace
        .filled
        .then(|| Some([*trace.points.last()?, *trace.points.first()?]))
        .flatten();
    trace
        .points
        .windows(2)
        .filter_map(|w| <[P; 2]>::try_from(w).ok())
        .chain(closing)
        .filter(|[a, b]| far(*a, *b) > 0.04)
        .map(move |[a, b]| Seg {
            a,
            b,
            angle: (b[1] - a[1])
                .atan2(b[0] - a[0])
                .rem_euclid(std::f64::consts::PI),
            layer: trace.layer,
            role,
        })
}

fn lines_of(traces: &[Trace], role: &dyn Fn(u16) -> Option<Meaning>) -> Lines {
    let mut segments: Vec<Seg> = Vec::new();
    let mut swings = Vec::new();
    let mut columns: Vec<Column> = Vec::new();
    let mut bows = Vec::new();
    for trace in traces {
        let role = role(trace.layer);
        if matches!(
            role,
            Some(Meaning::Ignored | Meaning::Name | Meaning::Stair | Meaning::Furniture)
        ) {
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
        let arcs = curve::arcs(&trace.points);
        for (_, _, center, radius, span) in &arcs {
            bows.push(Bow {
                center: *center,
                radius: *radius,
                span: *span,
                layer: trace.layer,
                role,
            });
        }
        if arcs.is_empty() {
            segments.extend(pieces_of(trace, role));
            continue;
        }
        // What is left between the arcs is straight.
        let mut from = 0;
        let ends = arcs.iter().map(|(a, b, ..)| (*a, *b));
        for (to, next) in ends.chain([(trace.points.len() - 1, 0)]) {
            let rest = Trace {
                filled: false,
                points: trace.points[from..=to].to_vec(),
                ..*trace
            };
            segments.extend(pieces_of(&rest, role));
            from = next;
        }
    }
    Lines {
        segments,
        swings,
        columns,
        bows,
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

/// The length of `walls`, those that lie on each other once: the lines of a hatch or of the
/// layers of a wall are read as several.
fn score(walls: &[Run]) -> f64 {
    // Lines of dimensions and furniture are as far apart as thick walls.
    let mut usual: Vec<&Run> = walls.iter().filter(|w| w.thickness < 0.45).collect();
    usual.sort_by(|a, b| far(b.a, b.b).total_cmp(&far(a.a, a.b)));
    let mut told: Vec<&Run> = Vec::new();
    for wall in usual {
        let middle = [0, 1].map(|k| f64::midpoint(wall.a[k], wall.b[k]));
        let on = |o: &&Run| {
            let ((s0, d), (s1, _), (s, here)) =
                (o.view.see(o.a), o.view.see(o.b), o.view.see(middle));
            let along = o.view.see(wall.b).1 - o.view.see(wall.a).1;
            along.abs() < 0.1 * far(wall.a, wall.b)
                && (s0.min(s1)..=s0.max(s1)).contains(&s)
                && (here - d).abs() < o.thickness + wall.thickness
        };
        if !told.iter().any(on) {
            told.push(wall);
        }
    }
    told.iter().map(|w| far(w.a, w.b)).sum()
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

/// What a drawing holds, where it lies, in meters.
#[derive(Debug, Clone, Default)]
pub struct Sheet {
    /// The lines.
    pub traces: Vec<Trace>,
    /// The texts.
    pub labels: Vec<Label>,
    /// The names of the layers.
    pub layers: Vec<String>,
    /// The blocks that are furniture by their names, with their turn and points.
    blocks: Vec<pieces::Drawn>,
}

impl Found {
    /// Moves everything by `by`.
    pub fn shift(&mut self, by: P) {
        let go = |p: &mut P| {
            p[0] += by[0];
            p[1] += by[1];
        };
        for w in &mut self.walls {
            go(&mut w.start);
            go(&mut w.end);
        }
        for p in self.openings.iter_mut().flat_map(|o| o.swing.iter_mut()) {
            p.iter_mut().for_each(go);
        }
        self.columns.iter_mut().for_each(|c| go(&mut c.at));
        self.names.iter_mut().for_each(|n| go(&mut n.at));
        self.pieces.iter_mut().for_each(|p| go(&mut p.at));
        for run in self.stairs.iter_mut().flat_map(|s| &mut s.runs) {
            run.iter_mut().for_each(go);
        }
    }
}

impl Sheet {
    /// The drawing of the underlay `values` without its hidden layers. `None` when it holds no
    /// lines.
    #[must_use]
    pub fn of_underlay(values: &[Option<Value>]) -> Option<Self> {
        let drawing = underlay::drawing(values).filter(|d| d.picture.is_none())?;
        let place = Place::of(values);
        let hidden = underlay::hidden_layers(values);
        let point = |p: &[f32; 2]| place.point(p.map(f64::from));
        let shown = |layer: u16| {
            let name = drawing.layers.get(usize::from(layer));
            name.is_some_and(|n| !hidden.contains(&n.as_str()))
        };
        let mut spoken = vec![false; drawing.paths.len()];
        let mut out = Self::default();
        for text in &drawing.texts {
            let range = underlay::range(text.paths)?;
            let paths = drawing.paths.get(range.clone())?;
            spoken.get_mut(range)?.fill(true);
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
                out.labels.push(Label {
                    layer,
                    at: point(&[lo[0].midpoint(hi[0]), lo[1].midpoint(hi[1])]),
                    text: text.text.clone(),
                });
            }
        }
        for block in &drawing.blocks {
            let range = underlay::range(block.paths)?;
            let paths = drawing.paths.get(range.clone())?;
            let Some(family) = family_of(&block.name) else {
                continue;
            };
            spoken.get_mut(range)?.fill(true);
            let points: Vec<P> = paths
                .iter()
                .filter(|p| shown(p.layer))
                .flat_map(|p| p.points.iter().map(point))
                .collect();
            if !points.is_empty() {
                out.blocks.push(pieces::Drawn {
                    family: Some(family),
                    angle: f64::from(block.angle) + place.rotation,
                    points,
                });
            }
        }
        out.traces = drawing
            .paths
            .iter()
            .zip(spoken)
            .filter(|(p, spoken)| !spoken && shown(p.layer))
            .map(|(p, _)| Trace {
                layer: p.layer,
                filled: p.filled,
                points: p.points.iter().map(point).collect(),
            })
            .collect();
        out.layers = drawing.layers;
        Some(out)
    }

    /// What the layer `layer` stands for: what `given` says of its name, else the name itself.
    fn role(&self, given: &BTreeMap<String, Meaning>, layer: u16) -> Option<Meaning> {
        let name = self.layers.get(usize::from(layer))?;
        given.get(name).copied().or_else(|| meaning_of(name))
    }

    /// The plans whose titles name storeys, the lowest first.
    #[must_use]
    pub fn plans(&self, given: &BTreeMap<String, Meaning>) -> Vec<Plan> {
        plans::plans(&self.traces, &self.labels, &|l| self.role(given, l))
    }

    /// What lies in `area`.
    #[must_use]
    pub fn part(&self, area: &[f64; 4]) -> Self {
        let within = |points: &[P]| points.iter().all(|p| plans::holds(area, *p));
        Self {
            traces: (self.traces.iter())
                .filter(|t| within(&t.points))
                .cloned()
                .collect(),
            labels: (self.labels.iter())
                .filter(|l| plans::holds(area, l.at))
                .cloned()
                .collect(),
            layers: self.layers.clone(),
            blocks: (self.blocks.iter())
                .filter(|b| within(&b.points))
                .cloned()
                .collect(),
        }
    }

    /// What the lines and texts show. `given` are the meanings of layers a person chose; the
    /// names of the others tell theirs.
    #[must_use]
    pub fn found(&self, given: &BTreeMap<String, Meaning>) -> Found {
        let role = |layer: u16| self.role(given, layer);
        let mut out = built(self, &role);
        notes::heights(&mut out.openings, &out.walls, &self.labels);
        out.level = notes::usual_level(&self.labels);
        out.names = names(&self.labels, &role);
        let of = |wanted: Meaning| {
            self.traces
                .iter()
                .filter(move |t| role(t.layer) == Some(wanted))
        };
        let named = of(Meaning::Stair).next().is_some();
        // Without a layer of stairs their treads are among the lines nobody has named.
        let traces: Vec<&Trace> = if named {
            of(Meaning::Stair).collect()
        } else {
            self.traces
                .iter()
                .filter(|t| role(t.layer).is_none())
                .collect()
        };
        let treads: Vec<Seg> = traces.iter().flat_map(|t| pieces_of(t, None)).collect();
        if treads.len() <= MAX_RAILS {
            let lines: Vec<&[P]> = traces.iter().map(|t| t.points.as_slice()).collect();
            out.stairs = stairs::stairs(&treads, &lines, &self.labels, named);
        }
        let turn = out
            .walls
            .iter()
            .filter(|w| w.bulge == 0.0)
            .max_by(|a, b| a.length().total_cmp(&b.length()))
            .map_or(0.0, |w| {
                (w.end[1] - w.start[1]).atan2(w.end[0] - w.start[0])
            });
        let loose: Vec<&[P]> = of(Meaning::Furniture)
            .map(|t| t.points.as_slice())
            .collect();
        for drawn in self.blocks.iter().chain(&pieces::things(&loose, turn)) {
            if let Some(piece) = pieces::piece(drawn, &out.walls)
                && out.pieces.iter().all(|p| far(p.at, piece.at) > 0.1)
            {
                out.pieces.push(piece);
            }
        }
        out.unused = unused(&self.traces, &self.layers, &out);
        out
    }
}

/// The names of rooms among `labels`.
fn names(labels: &[Label], role: &dyn Fn(u16) -> Option<Meaning>) -> Vec<Name> {
    let named = labels.iter().any(|l| role(l.layer) == Some(Meaning::Name));
    let right = |label: &&Label| {
        let role = role(label.layer);
        if named {
            role == Some(Meaning::Name)
        } else {
            role.is_none()
        }
    };
    labels
        .iter()
        .filter(right)
        .filter(|l| floor_of(&l.text).is_none())
        .filter_map(|label| {
            room_name(&label.text).map(|(name, number)| Name {
                at: label.at,
                name,
                number,
            })
        })
        .collect()
}

/// The walls, openings and columns of `sheet`.
fn built(sheet: &Sheet, role: &dyn Fn(u16) -> Option<Meaning>) -> Found {
    let Lines {
        segments,
        swings,
        columns,
        bows,
    } = lines_of(&sheet.traces, role);
    let layers = &sheet.layers;
    let wall = |r: Option<Meaning>| r == Some(Meaning::Wall);
    let sure = segments.iter().any(|s| wall(s.role)) || bows.iter().any(|b| wall(b.role));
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
    let faces: Vec<Bow> = bows
        .iter()
        .filter(|b| {
            if sure {
                wall(b.role)
            } else {
                b.role.is_none() && guessed.is_none_or(|g| g == b.layer)
            }
        })
        .copied()
        .collect();
    let around = Around {
        swings: &swings,
        bows: &bows,
        segments: &segments,
        told: segments.iter().any(|s| s.role == Some(Meaning::Window))
            || bows.iter().any(|b| b.role == Some(Meaning::Window)),
    };
    let mut arcs = curve::walls(&faces, &around, sure);
    curve::meet(&mut walls, &arcs);
    curve::end_on(&mut arcs, &walls);
    // Without a layer of walls an arc has to go on from a wall: many things are round.
    arcs.retain(|(w, _)| {
        sure || walls.iter().any(|r| {
            let near = |p: P| far(p, w.start).min(far(p, w.end)) < w.thickness + r.thickness;
            near(r.a) || near(r.b)
        })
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
                height: None,
                sill: None,
            });
        }
        out.walls.push(Wall {
            start: run.a,
            end: run.b,
            thickness: run.thickness,
            sure,
            bulge: 0.0,
        });
    }
    for (wall, openings) in arcs {
        let k = out.walls.len();
        out.walls.push(wall);
        out.openings
            .extend(openings.into_iter().map(|o| Opening { wall: k, ..o }));
    }
    out
}

/// What the drawing of the underlay `values` shows where it lies, without its hidden layers.
/// `given` as for [`Sheet::found`]. `None` when it holds no lines.
#[must_use]
pub fn of_underlay(values: &[Option<Value>], given: &BTreeMap<String, Meaning>) -> Option<Found> {
    Some(Sheet::of_underlay(values)?.found(given))
}

/// The lines that lie on nothing found, by layer.
fn unused(traces: &[Trace], layers: &[String], found: &Found) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for trace in traces {
        let on = |p: &P| {
            found
                .walls
                .iter()
                .any(|w| w.reaches(*p, w.thickness * 0.5 + 0.1))
                || found
                    .columns
                    .iter()
                    .any(|c| far(*p, c.at) < c.size[0].hypot(c.size[1]) / 2.0 + 0.05)
                || found.openings.iter().any(|o| {
                    let Some(w) = found.walls.get(o.wall) else {
                        return false;
                    };
                    let at = w.point(o.at);
                    far(*p, at) < o.width * 1.15 + w.thickness
                })
                || found.stairs.iter().any(|s| {
                    let flat = |r: &[P; 2]| Wall {
                        start: r[0],
                        end: r[1],
                        thickness: s.width,
                        sure: true,
                        bulge: 0.0,
                    };
                    s.runs.iter().any(|r| flat(r).reaches(*p, s.width + 0.3))
                })
                || found.pieces.iter().any(|f| far(*p, f.at) < 2.5)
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
    #![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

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

        fn sheet(&self, labels: &[(&str, P, &str)]) -> super::Sheet {
            let at = |l: &str| self.1.iter().position(|n| n == l).unwrap();
            super::Sheet {
                traces: self.0.clone(),
                labels: labels
                    .iter()
                    .map(|(layer, at_, text)| Label {
                        layer: u16::try_from(at(layer)).unwrap(),
                        at: *at_,
                        text: (*text).to_owned(),
                    })
                    .collect(),
                layers: self.1.clone(),
                blocks: Vec::new(),
            }
        }

        fn found(&self) -> Found {
            self.sheet(&[]).found(&BTreeMap::new())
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

    #[test]
    fn lines_that_make_walls_on_each_other_do_not_hide_the_pen_of_the_walls() {
        let mut s = house("0.62 mm", "0.25 mm");
        for d in [0.0, 0.15, 0.3] {
            let ([x, y], [u, v]) = ([d, d], [8.7 - d, 5.6 - d]);
            s.line("0.22 mm", &[[x, y], [u, y], [u, v], [x, v], [x, y]]);
        }
        let found = s.found();
        assert_eq!(found.guessed.as_deref(), Some("0.62 mm"));
        is_house(&found);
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

    fn arc(center: P, r: f64, from: f64, to: f64) -> Vec<P> {
        (0..=24)
            .map(|k| {
                let a = from + (to - from) * f64::from(k) / 24.0;
                [center[0] + r * a.cos(), center[1] + r * a.sin()]
            })
            .collect()
    }

    #[test]
    fn two_arcs_are_a_round_wall_that_meets_the_straight_ones() {
        use std::f64::consts::{FRAC_PI_2, PI};
        let mut s = Sheet(Vec::new(), Vec::new());
        // Two parallel walls joined by a half circle.
        for x in [0.0, 0.2, 5.8, 6.0] {
            s.line("DUVAR", &[[x, 0.0], [x, 4.0]]);
        }
        s.line("DUVAR", &arc([3.0, 4.0], 3.0, 0.0, PI));
        s.line("DUVAR", &arc([3.0, 4.0], 2.8, 0.0, PI));
        let found = s.found();
        // An arc wall turns less than a half circle, so this one is two.
        assert_eq!(found.walls.len(), 4, "{:#?}", found.walls);
        let round = found.walls.iter().find(|w| w.bulge != 0.0).unwrap();
        assert!(
            (round.bulge.abs() - (PI / 8.0).tan()).abs() < 0.02,
            "{round:?}"
        );
        assert!((round.thickness - 0.2).abs() < 0.005);
        let (center, r) = round.circle().unwrap();
        assert!(far(center, [3.0, 4.0]) < 0.03 && (r - 2.9).abs() < 0.02);
        // The arc of a door is no wall.
        s.line("DUVAR", &arc([1.0, 1.0], 0.9, 0.0, FRAC_PI_2));
        assert_eq!(s.found().walls.len(), 4);
    }

    #[test]
    fn treads_with_an_arrow_are_a_stair() {
        let mut s = house("DUVAR", "PENCERE");
        // Two flights side by side, nine treads each, up the left one and back down the right.
        for k in 0..9 {
            let y = 1.0 + 0.28 * f64::from(k);
            s.line("MERDIVEN", &[[5.8, y], [6.9, y]]);
            s.line("MERDIVEN", &[[7.0, y], [8.1, y]]);
        }
        s.line(
            "MERDIVEN",
            &[[6.35, 0.9], [6.35, 3.8], [7.55, 3.8], [7.55, 0.9]],
        );
        s.line("MERDIVEN", &[[7.45, 1.1], [7.55, 0.9], [7.65, 1.1]]);
        let found = s.found();
        is_house(&found);
        let [stair] = found.stairs.as_slice() else {
            panic!("{:#?}", found.stairs);
        };
        assert!(stair.sure && stair.risers == 18);
        assert!((stair.tread - 0.28).abs() < 0.005 && (stair.width - 1.1).abs() < 0.01);
        assert!(far(stair.runs[0][0], [6.35, 1.0]) < 0.02, "{stair:?}");
        assert!(far(stair.runs[1][1], [7.55, 1.0]) < 0.02, "{stair:?}");
        assert!(found.unused.is_empty(), "{:?}", found.unused);
        // The word at the start of the arrow turns it round.
        let turned = s.sheet(&[("MERDIVEN", [6.35, 0.6], "İNİŞ")]);
        let turned = turned.found(&BTreeMap::new());
        assert!(far(turned.stairs[0].runs[0][0], [7.55, 1.0]) < 0.02);
    }

    #[test]
    fn furniture_stands_with_its_back_to_the_wall() {
        let mut s = house("DUVAR", "PENCERE");
        // A bed on the west wall by its size, its head to the wall.
        s.line(
            "MOBILYA",
            &[
                [0.32, 2.0],
                [2.32, 2.0],
                [2.32, 3.6],
                [0.32, 3.6],
                [0.32, 2.0],
            ],
        );
        let mut sheet = s.sheet(&[]);
        sheet.blocks.push(pieces::Drawn {
            family: family_of("Wc_01"),
            angle: 0.0,
            points: vec![[6.0, 0.3], [6.38, 0.3], [6.38, 0.98], [6.0, 0.98]],
        });
        let found = sheet.found(&BTreeMap::new());
        let of = |f: &str| found.pieces.iter().find(|p| p.family == f).unwrap();
        let quarter = std::f64::consts::FRAC_PI_2;
        let bed = of("bed_double");
        assert!(
            !bed.sure && (bed.rotation - quarter).abs() < 0.01,
            "{bed:?}"
        );
        assert!(far(bed.at, [2.32, 2.0]) < 0.03, "{bed:?}");
        // The south wall is behind the toilet, so it is turned half round.
        let wc = of("wc");
        assert!(
            wc.sure && (wc.rotation - 2.0 * quarter).abs() < 0.01,
            "{wc:?}"
        );
        assert!(far(wc.at, [6.38, 0.98]) < 0.03, "{wc:?}");
        assert_eq!(family_of("Yatak odası dolabı"), Some("wardrobe"));
        assert_eq!(family_of("KAPI-90"), None);
    }

    #[test]
    fn written_sizes_are_the_heights_of_openings() {
        let s = house("DUVAR", "PENCERE");
        let sheet = s.sheet(&[
            ("PENCERE", [1.75, -0.5], "150/140"),
            ("PENCERE", [1.75, -0.8], "P=90"),
            ("kapi", [5.0, 2.6], "90/210"),
            ("kapi", [2.0, 3.0], "+3.20"),
        ]);
        let found = sheet.found(&BTreeMap::new());
        let of = |kind| found.openings.iter().find(|o| o.kind == kind).unwrap();
        let window = of(Kind::Window);
        assert_eq!((window.height, window.sill), (Some(1.4), Some(0.9)));
        assert_eq!(of(Kind::Door).height, Some(2.1));
        assert_eq!(found.level, Some(3.2));
    }

    #[test]
    fn plans_beside_each_other_lie_over_each_other() {
        let mut s = house("DUVAR", "PENCERE");
        let first = s.0.clone();
        for t in first {
            s.0.push(Trace {
                points: t.points.iter().map(|p| [p[0] + 20.0, p[1] + 1.5]).collect(),
                ..t
            });
        }
        let sheet = s.sheet(&[
            ("DUVAR", [4.0, -2.0], "ZEMİN KAT PLANI"),
            ("DUVAR", [24.0, -0.5], "1. KAT PLANI"),
            ("DUVAR", [2.0, 3.0], "±0.00"),
            ("DUVAR", [22.0, 4.5], "+3.10"),
        ]);
        let plans = sheet.plans(&BTreeMap::new());
        let got: Vec<_> = plans.iter().map(|p| (p.floor, p.level)).collect();
        assert_eq!(got, [(0, Some(0.0)), (1, Some(3.1))]);
        let [a, mut b] = [0, 1].map(|k| sheet.part(&plans[k].area).found(&BTreeMap::new()));
        is_house(&a);
        b.shift(over(&a, &b));
        assert!((0..5).all(|k| far(a.walls[k].start, b.walls[k].start) < 0.02));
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
