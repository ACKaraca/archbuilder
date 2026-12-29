//! What a run is built from: spools cut to stock lengths; the parts of a run and the pieces that
//! join it to others with their marks, the bars they are cut from and the flat patterns of ducts.

use std::collections::BTreeMap;

use arc_base::{ObjectId, Result};
use arc_doc::Snapshot;
use arc_geom::Polyhedron;

use crate::fitting::{self, Joint, JointKind};
use crate::run::{self, Derived, Domain, Run, Shape, distance, simplified};
use crate::spatial;

/// The solids that go with the run `id` besides its own body: its hangers and the pieces that
/// join it to other runs.
///
/// # Errors
/// The solid kernel's errors.
pub fn extras(snapshot: &Snapshot, id: ObjectId) -> Result<Vec<Polyhedron>> {
    let mut out = crate::hanger::solids(snapshot, id)?;
    for joint in fitting::joints(snapshot).iter().filter(|j| j.run.id == id) {
        out.extend(joint.solids()?);
    }
    Ok(out)
}

/// The pieces the path of `d` is cut into: each straight segment in lengths of `stock` meters
/// and what remains.
#[must_use]
pub fn spools(d: &Derived, stock: f64) -> Vec<f64> {
    let mut out = Vec::new();
    for w in d.run.path.windows(2) {
        let mut left = (w[1][0] - w[0][0])
            .hypot(w[1][1] - w[0][1])
            .hypot(w[1][2] - w[0][2]);
        while left > 1.0e-6 && stock > 0.0 && out.len() < 100_000 {
            out.push(left.min(stock));
            left -= stock;
        }
    }
    out
}

/// The saw kerf between two pieces cut from one bar, in meters.
const KERF: f64 = 0.003;
/// The seam added to the girth of a duct, in meters.
const SEAM: f64 = 0.01;
/// The most parts of one snapshot.
const MAX_PARTS: usize = 100_000;
/// The least length of a straight piece, in meters.
const LEAST: f64 = 0.001;
/// The least turn that asks for an elbow, in radians.
const LEAST_TURN: f64 = 0.01;
/// The largest turn a gore of a round elbow takes, in radians.
const GORE: f64 = std::f64::consts::PI / 6.0;

/// The length runs of `domain` are made or bought in, in meters.
#[must_use]
pub const fn stock(domain: Domain) -> f64 {
    match domain {
        Domain::Duct => 1.5,
        Domain::Pipe => 6.0,
        Domain::Tray | Domain::Conduit => 3.0,
    }
}

/// What a part of a run is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PartKind {
    /// A straight piece.
    Straight,
    /// An elbow that turns by `angle` radians on the centerline radius `radius`. `on_edge` turns
    /// the height of the section, else its width.
    Elbow {
        /// The turn, in radians.
        angle: f64,
        /// The radius of the centerline, in meters; zero is a plain miter.
        radius: f64,
        /// Whether the height of the section is in the plane of the turn.
        on_edge: bool,
    },
    /// A taper to a section `to` meters wide and high.
    Transition {
        /// The width and height it goes to.
        to: (f64, f64),
        /// The shape it goes to.
        shape: Shape,
    },
    /// The piece where a branch leaves a run.
    Tee {
        /// The width and height of the branch.
        branch: (f64, f64),
        /// The shape of the branch.
        shape: Shape,
    },
    /// What joins two runs of one size.
    Coupling,
}

/// Equal parts of the runs under one mark.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    /// The mark: a letter for what it carries and a number, `D3`.
    pub mark: String,
    /// What it carries.
    pub domain: Domain,
    /// Its cross section.
    pub shape: Shape,
    /// The width and height of the section without insulation; the diameter twice when round.
    pub section: (f64, f64),
    /// What it is.
    pub kind: PartKind,
    /// The length along the centerline, in meters.
    pub length: f64,
    /// How many there are.
    pub count: usize,
    /// The runs they belong to.
    pub runs: Vec<ObjectId>,
}

impl Part {
    /// The size of the section as text, in millimeters: `400 x 200`, or the diameter.
    #[must_use]
    pub fn size_text(&self) -> String {
        let text = |(w, h): (f64, f64), shape: Shape| {
            let (w, h) = (w * 1000.0, h * 1000.0);
            if shape == Shape::Round {
                format!("\u{d8} {w:.0}")
            } else {
                format!("{w:.0} x {h:.0}")
            }
        };
        let own = text(self.section, self.shape);
        match self.kind {
            PartKind::Transition { to: other, shape }
            | PartKind::Tee {
                branch: other,
                shape,
            } => format!("{own} / {}", text(other, shape)),
            _ => own,
        }
    }

    /// The distance around the section, in meters.
    fn girth(&self) -> f64 {
        let (w, h) = self.section;
        match self.shape {
            Shape::Round => std::f64::consts::PI * w,
            Shape::Oval => {
                let small = w.min(h);
                std::f64::consts::PI * small + 2.0 * (w.max(h) - small)
            }
            Shape::Rect | Shape::Ladder => 2.0 * (w + h),
        }
    }

    /// The sheet metal one duct part takes, in square meters; `None` for other parts.
    #[must_use]
    pub fn sheet(&self) -> Option<f64> {
        let plain = matches!(self.kind, PartKind::Straight | PartKind::Elbow { .. });
        (self.domain == Domain::Duct && plain).then(|| self.girth() * self.length)
    }
}

/// The width and height of the section of `run` without insulation.
fn section(run: &Run) -> (f64, f64) {
    if run.shape == Shape::Round {
        (run.diameter, run.diameter)
    } else {
        (run.width, run.height)
    }
}

/// One part of a run in its place: what it is, its length and its ends on the path, above the
/// storey's level. Both ends of an elbow are the corner of the path.
type Piece = (PartKind, f64, [[f64; 3]; 2]);

/// The elbow of `run` between the directions `a` and `b` and the length it takes of each side,
/// `room` meters at the most; `None` for a turn no elbow makes.
fn bend(run: &Run, a: [f64; 3], b: [f64; 3], room: f64) -> Option<(PartKind, f64)> {
    let (w, h) = section(run);
    let along = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]).clamp(-1.0, 1.0);
    let angle = along.acos();
    if !(LEAST_TURN..=std::f64::consts::PI - 0.1).contains(&angle) {
        return None;
    }
    // The turn is about the vertical when the normal of its plane is.
    let up = (a[0] * b[1] - a[1] * b[0]).abs() / angle.sin();
    let on_edge = run.shape != Shape::Round && up < 0.7;
    let deep = if on_edge { h } else { w };
    let wished = match run.domain {
        Domain::Duct | Domain::Tray => deep,
        Domain::Pipe => 1.5 * deep,
        Domain::Conduit => 6.0 * deep,
    };
    let half = (angle / 2.0).tan();
    // A radius under half the depth has no throat: such a turn is a plain miter.
    let radius = wished.min(room / half);
    let radius = if radius < deep / 2.0 { 0.0 } else { radius };
    let kind = PartKind::Elbow {
        angle,
        radius,
        on_edge,
    };
    Some((kind, radius * half))
}

/// The straight pieces and elbows of `d`, in order, without what the pieces at its start and its
/// end take of it.
fn cut(d: &Derived, taken: [f64; 2]) -> Vec<Piece> {
    let run = &d.run;
    let path = simplified(&run.path);
    // The direction and length of each segment.
    let segments: Vec<([f64; 3], f64)> = path
        .windows(2)
        .filter_map(|p| {
            let [a, b] = p else { return None };
            let length = distance(*a, *b);
            (length > LEAST).then(|| (std::array::from_fn(|k| (b[k] - a[k]) / length), length))
        })
        .collect();
    // An elbow may take half of the shorter segment beside it.
    let elbows: Vec<Option<(PartKind, f64)>> = segments
        .windows(2)
        .map(|s| {
            let [(a, la), (b, lb)] = s else { return None };
            bend(run, *a, *b, la.min(*lb) / 2.0)
        })
        .collect();
    let mut out = Vec::new();
    let length = stock(run.domain);
    for (k, ((along, whole), start)) in segments.iter().zip(&path).enumerate() {
        let at = |s: f64| std::array::from_fn(|i| start[i] + along[i] * s);
        let before = k.checked_sub(1).and_then(|k| elbows.get(k)?.as_ref());
        let after = elbows.get(k).and_then(Option::as_ref);
        let last = k + 1 == segments.len();
        let first = if k == 0 { taken[0] } else { 0.0 };
        let mut from = before.map_or(first, |e| e.1);
        let end = whole - after.map_or(if last { taken[1] } else { 0.0 }, |e| e.1);
        while end - from > LEAST && out.len() < MAX_PARTS {
            let piece = (end - from).min(length);
            out.push((PartKind::Straight, piece, [at(from), at(from + piece)]));
            from += piece;
        }
        if let Some((kind @ PartKind::Elbow { angle, radius, .. }, _)) = after {
            out.push((*kind, angle * radius, [at(*whole); 2]));
        }
    }
    out
}

/// The part a joint is, the section and shape it starts with, its length and what it takes of its
/// run and of the other one.
fn joint_part(j: &Joint) -> (PartKind, Shape, (f64, f64), f64, [f64; 2]) {
    let (own, other) = (&j.run.run, &j.other.run);
    let plain = (own.shape, section(own));
    match j.kind {
        JointKind::Coupling => (PartKind::Coupling, plain.0, plain.1, 0.0, [0.0; 2]),
        JointKind::Elbow => {
            let room = own.length().min(other.length()) / 2.0;
            let frames = j.other_end.and_then(|end| {
                let (a, b) = (own.end_frame(0.0, j.end)?, other.end_frame(0.0, end)?);
                bend(own, a.inward.map(|v| -v), b.inward, room)
            });
            match frames {
                Some((kind @ PartKind::Elbow { angle, radius, .. }, takes)) => {
                    (kind, plain.0, plain.1, angle * radius, [takes; 2])
                }
                _ => (PartKind::Coupling, plain.0, plain.1, 0.0, [0.0; 2]),
            }
        }
        JointKind::Transition => (
            PartKind::Transition {
                to: plain.1,
                shape: plain.0,
            },
            other.shape,
            section(other),
            j.length,
            [j.takes(), 0.0],
        ),
        JointKind::Tee => (
            PartKind::Tee {
                branch: plain.1,
                shape: plain.0,
            },
            other.shape,
            section(other),
            0.0,
            [j.takes(), 0.0],
        ),
    }
}

/// Where one part of a run is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    /// The part (its place in the list of parts).
    pub part: usize,
    /// The storey of its run.
    pub storey: Option<ObjectId>,
    /// Its ends above the storey's level; the corner of the path twice for an elbow.
    pub ends: [[f64; 3]; 2],
}

/// The parts of the runs of `set`, or of every run: equal parts under one mark, by what they
/// carry, their section and length, the largest first. Demolished runs have none.
#[must_use]
pub fn parts(snapshot: &Snapshot, set: Option<ObjectId>) -> Vec<Part> {
    parts_in_place(snapshot, set).0
}

/// The parts as [`parts`] gives them, and where each one is.
#[must_use]
#[allow(clippy::too_many_lines, reason = "one list of parts, kind by kind")]
pub fn parts_in_place(snapshot: &Snapshot, set: Option<ObjectId>) -> (Vec<Part>, Vec<Place>) {
    #[allow(clippy::cast_possible_truncation, reason = "sizes are a few meters")]
    let mm = |v: f64| (v * 1000.0).round() as i64;
    let members = set.map(|id| {
        spatial::get(snapshot, id)
            .map(|s| crate::selection::members(&s.values))
            .unwrap_or_default()
    });
    let joints = fitting::joints(snapshot);
    let joined: Vec<_> = joints.iter().map(|j| (j, joint_part(j))).collect();
    let mut taken: BTreeMap<ObjectId, [f64; 2]> = BTreeMap::new();
    for (j, (.., takes)) in &joined {
        let mut take = |id: ObjectId, end: usize, length: f64| {
            if let Some(at) = taken.entry(id).or_default().get_mut(end) {
                *at = length;
            }
        };
        take(j.run.id, j.end, takes[0]);
        if let Some(end) = j.other_end {
            take(j.other.id, end, takes[1]);
        }
    }
    let mut pieces: Vec<(Shape, (f64, f64), Piece, Derived)> = Vec::new();
    for d in run::all(snapshot) {
        if members.as_ref().is_some_and(|m| !m.contains(&d.id))
            || crate::phase::is_demolished(snapshot, d.id)
        {
            continue;
        }
        let ends = taken.get(&d.id).copied().unwrap_or_default();
        for piece in cut(&d, ends) {
            pieces.push((d.run.shape, section(&d.run), piece, d.clone()));
        }
    }
    for (j, (kind, shape, section, length, _)) in &joined {
        if members.as_ref().is_some_and(|m| !m.contains(&j.run.id)) {
            continue;
        }
        let Some(frame) = j.run.run.end_frame(0.0, j.end) else {
            continue;
        };
        let piece = (*kind, *length, [frame.point; 2]);
        pieces.push((*shape, *section, piece, j.run.clone()));
    }
    pieces.truncate(MAX_PARTS);
    let total = pieces.len();
    let mut found: BTreeMap<_, (Part, Vec<Place>)> = BTreeMap::new();
    for (shape, section, (kind, length, ends), d) in pieces {
        let turn = match kind {
            PartKind::Straight => (0, 0, 0, 0),
            PartKind::Elbow {
                angle,
                radius,
                on_edge,
            } => (
                1,
                mm(angle.to_degrees() / 100.0),
                mm(radius),
                u32::from(on_edge),
            ),
            PartKind::Transition { to, shape } => (2, mm(to.0), mm(to.1), shape.code()),
            PartKind::Tee { branch, shape } => (3, mm(branch.0), mm(branch.1), shape.code()),
            PartKind::Coupling => (4, 0, 0, 0),
        };
        let key = (
            d.run.domain.code(),
            shape.code(),
            std::cmp::Reverse((mm(section.0), mm(section.1))),
            turn,
            std::cmp::Reverse(mm(length)),
        );
        let (part, places) = found.entry(key).or_insert_with(|| {
            let part = Part {
                mark: String::new(),
                domain: d.run.domain,
                shape,
                section,
                kind,
                length,
                count: 0,
                runs: Vec::new(),
            };
            (part, Vec::new())
        });
        part.count += 1;
        places.push(Place {
            part: 0,
            storey: d.storey,
            ends,
        });
        if part.runs.last() != Some(&d.id) {
            part.runs.push(d.id);
        }
    }
    let mut out = Vec::with_capacity(found.len());
    let mut all = Vec::with_capacity(total);
    let mut numbers = BTreeMap::new();
    for (mut part, mut places) in found.into_values() {
        let letter = match part.domain {
            Domain::Duct => 'D',
            Domain::Pipe => 'P',
            Domain::Tray => 'T',
            Domain::Conduit => 'C',
        };
        let n = numbers.entry(letter).or_insert(0_usize);
        *n += 1;
        part.mark = format!("{letter}{n}");
        for place in &mut places {
            place.part = out.len();
        }
        out.push(part);
        all.append(&mut places);
    }
    (out, all)
}

/// One bar of stock and the pieces cut from it.
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    /// The part whose section the bar has (its place in the list of parts).
    pub like: usize,
    /// The length of the bar, in meters.
    pub stock: f64,
    /// The parts cut from it (their places in the list of parts), the longest first.
    pub pieces: Vec<usize>,
    /// What remains, in meters.
    pub rest: f64,
}

/// The bars the straight pieces of pipes, trays and conduits of `parts` are cut from: each piece
/// from the first bar it fits. Ducts are made to length and need none.
#[must_use]
pub fn bars(parts: &[Part]) -> Vec<Bar> {
    let same = |a: &Part, b: &Part| {
        a.domain == b.domain
            && a.shape == b.shape
            && (a.section.0 - b.section.0).abs() < LEAST / 2.0
            && (a.section.1 - b.section.1).abs() < LEAST / 2.0
    };
    let mut out: Vec<Bar> = Vec::new();
    // Where the bars of the section at hand begin; the parts of a section follow each other.
    let mut start = 0;
    for (k, part) in parts.iter().enumerate() {
        if part.kind != PartKind::Straight || part.domain == Domain::Duct {
            continue;
        }
        if out
            .get(start)
            .and_then(|b| parts.get(b.like))
            .is_some_and(|p| !same(p, part))
        {
            start = out.len();
        }
        let stock = stock(part.domain);
        for _ in 0..part.count {
            let fits = out
                .iter_mut()
                .skip(start)
                .find(|b| b.rest + 1.0e-6 >= part.length);
            if let Some(bar) = fits {
                bar.pieces.push(k);
                bar.rest = (bar.rest - part.length - KERF).max(0.0);
            } else {
                let rest = stock - part.length;
                out.push(Bar {
                    like: k,
                    stock,
                    pieces: vec![k],
                    rest: if rest > KERF { rest - KERF } else { 0.0 },
                });
            }
        }
    }
    out
}

/// A flat piece of sheet metal: cut along the outline and bent along the folds, in meters from
/// its lower left corner.
#[derive(Debug, Clone, PartialEq)]
pub struct Blank {
    /// How many one part takes.
    pub count: usize,
    /// The closed outline, without its first point again.
    pub outline: Vec<[f64; 2]>,
    /// The fold lines.
    pub folds: Vec<[[f64; 2]; 2]>,
}

impl Blank {
    fn new(count: usize, mut outline: Vec<[f64; 2]>, folds: Vec<[[f64; 2]; 2]>) -> Self {
        let low = outline
            .iter()
            .fold([f64::INFINITY; 2], |l, p| [l[0].min(p[0]), l[1].min(p[1])]);
        for p in &mut outline {
            *p = [p[0] - low[0], p[1] - low[1]];
        }
        Self {
            count,
            outline,
            folds,
        }
    }

    fn plate(count: usize, w: f64, h: f64) -> Self {
        Self::new(
            count,
            vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]],
            Vec::new(),
        )
    }

    /// The width and height of the plate it is cut from.
    #[must_use]
    pub fn size(&self) -> (f64, f64) {
        self.outline.iter().fold((0.0, 0.0), |(w, h), p| {
            (f64::max(w, p[0]), f64::max(h, p[1]))
        })
    }
}

/// The flat patterns of a duct part; none for other parts, for miters, collars and couplings, for
/// the elbows of oval ducts and for tapers that are not between rectangles.
///
/// The girth of a straight piece and of a round gore has a seam of 10 mm. Flanges and the seams
/// of the plates of a rectangular elbow are not added: they are the shop's.
#[must_use]
pub fn blanks(part: &Part) -> Vec<Blank> {
    if part.domain != Domain::Duct {
        return Vec::new();
    }
    let (w, h) = part.section;
    match (part.kind, part.shape) {
        // The straight pieces beside it are cut at an angle.
        (PartKind::Elbow { radius, .. }, _) if radius < LEAST => Vec::new(),
        (PartKind::Straight, shape) => {
            let mut blank = Blank::plate(1, part.girth() + SEAM, part.length);
            if shape == Shape::Rect {
                blank.folds = [w, w + h, 2.0 * w + h, 2.0 * (w + h)]
                    .map(|x| [[x, 0.0], [x, part.length]])
                    .to_vec();
            }
            vec![blank]
        }
        (
            PartKind::Elbow {
                angle,
                radius,
                on_edge,
            },
            Shape::Rect,
        ) => {
            let (deep, other) = if on_edge { (h, w) } else { (w, h) };
            let (inside, outside) = ((radius - deep / 2.0).max(0.0), radius + deep / 2.0);
            let steps = 24_u32;
            let at = |r: f64, k: u32| {
                let a = angle * f64::from(k) / f64::from(steps);
                [r * a.cos(), r * a.sin()]
            };
            let mut cheek: Vec<[f64; 2]> = (0..=steps).map(|k| at(outside, k)).collect();
            if inside > LEAST {
                cheek.extend((0..=steps).rev().map(|k| at(inside, k)));
            } else {
                cheek.push([0.0, 0.0]);
            }
            let mut out = vec![
                Blank::new(2, cheek, Vec::new()),
                Blank::plate(1, outside * angle, other),
            ];
            if inside > LEAST {
                out.push(Blank::plate(1, inside * angle, other));
            }
            out
        }
        // Two pairs of leaning sides.
        (
            PartKind::Transition {
                to,
                shape: Shape::Rect,
            },
            Shape::Rect,
        ) => {
            let side = |a: f64, b: f64, across: f64| {
                let deep = part.length.hypot(across / 2.0);
                let half = (a - b) / 2.0;
                let outline = vec![[0.0, 0.0], [a, 0.0], [a - half, deep], [half, deep]];
                Blank::new(2, outline, Vec::new())
            };
            vec![side(w, to.0, h - to.1), side(h, to.1, w - to.0)]
        }
        (PartKind::Elbow { angle, radius, .. }, Shape::Round) => {
            // Half a gore at each end and whole ones between them.
            let whole = (1_u32..12)
                .find(|n| angle / f64::from(*n) <= GORE)
                .unwrap_or(12);
            let half = angle / f64::from(whole) / 2.0;
            let steps = 24_u32;
            let edge = |k: u32| {
                let turn = std::f64::consts::TAU * f64::from(k) / f64::from(steps);
                [
                    part.girth() * f64::from(k) / f64::from(steps),
                    (radius - w / 2.0 * turn.cos()) * half.tan(),
                ]
            };
            let seamed = |low: f64| {
                let mut outline: Vec<[f64; 2]> = (0..=steps).map(edge).collect();
                // The seam runs straight on from the throat.
                if let Some(last) = outline.last().copied() {
                    outline.push([last[0] + SEAM, last[1]]);
                }
                let back: Vec<[f64; 2]> =
                    outline.iter().rev().map(|p| [p[0], p[1] * low]).collect();
                outline.extend(back);
                outline
            };
            let mut out = vec![Blank::new(2, seamed(0.0), Vec::new())];
            if whole > 1 {
                let middle = usize::try_from(whole - 1).unwrap_or(1);
                out.push(Blank::new(middle, seamed(-1.0), Vec::new()));
            }
            out
        }
        _ => Vec::new(),
    }
}

/// The height of a page of flat patterns as a part of its width.
pub const PAGE: f64 = 0.55;
/// The most pages of flat patterns.
pub const MAX_PAGES: usize = 40;

/// A flat pattern in its place on a page.
#[derive(Debug, Clone, PartialEq)]
pub struct Laid {
    /// The part (its place in the list of parts).
    pub part: usize,
    /// The pattern.
    pub blank: Blank,
    /// Its lower left corner, from the upper left corner of the page, in meters.
    pub at: [f64; 2],
}

/// The flat patterns of `parts` in rows on pages `width` meters wide, with `gap` meters between
/// them and room for `label` meters by `gap` of text under each.
#[must_use]
pub fn pages(parts: &[Part], width: f64, (gap, label): (f64, f64)) -> Vec<Vec<Laid>> {
    let height = width * PAGE;
    let mut out: Vec<Vec<Laid>> = Vec::new();
    let mut page: Vec<Laid> = Vec::new();
    // The next free place in the row, the top of the row and its height.
    let (mut x, mut top, mut row) = (0.0, 0.0, 0.0);
    for (part, blank) in parts
        .iter()
        .enumerate()
        .flat_map(|(k, p)| blanks(p).into_iter().map(move |b| (k, b)))
    {
        let (w, h) = blank.size();
        let (cell, deep) = (w.max(label) + gap, h + 2.0 * gap);
        if x > 0.0 && x + cell > width {
            (x, top, row) = (0.0, top + row, 0.0);
        }
        if top > 0.0 && top + deep > height {
            out.push(std::mem::take(&mut page));
            (x, top, row) = (0.0, 0.0, 0.0);
            if out.len() == MAX_PAGES {
                return out;
            }
        }
        page.push(Laid {
            part,
            blank,
            // Its text stands above it.
            at: [x, -(top + 1.5 * gap + h)],
        });
        x += cell;
        row = f64::max(row, deep);
    }
    if !page.is_empty() {
        out.push(page);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use arc_base::id::Identifier;

    fn part(domain: Domain, shape: Shape, section: (f64, f64), kind: PartKind) -> Part {
        Part {
            mark: "D1".to_owned(),
            domain,
            shape,
            section,
            kind,
            length: 1.5,
            count: 1,
            runs: vec![ObjectId::from_u128(1)],
        }
    }

    #[test]
    fn a_straight_duct_unfolds_to_its_girth() {
        let p = part(Domain::Duct, Shape::Rect, (0.4, 0.2), PartKind::Straight);
        let found = blanks(&p);
        assert_eq!(found.len(), 1);
        let (w, h) = found[0].size();
        assert!((w - 1.21).abs() < 1.0e-9 && (h - 1.5).abs() < 1.0e-9);
        assert_eq!(found[0].folds.len(), 4);
        assert!((p.sheet().unwrap() - 1.8).abs() < 1.0e-9);
    }

    #[test]
    fn an_elbow_has_two_cheeks_a_heel_and_a_throat() {
        let turn = PartKind::Elbow {
            angle: std::f64::consts::FRAC_PI_2,
            radius: 0.4,
            on_edge: false,
        };
        let found = blanks(&part(Domain::Duct, Shape::Rect, (0.4, 0.2), turn));
        assert_eq!(found.iter().map(|b| b.count).collect::<Vec<_>>(), [2, 1, 1]);
        let heel = 0.6 * std::f64::consts::FRAC_PI_2;
        assert!((found[1].size().0 - heel).abs() < 1.0e-9);
        assert!((found[2].size().0 - heel / 3.0).abs() < 1.0e-9);
        // The cheek is a quarter of a ring.
        assert!((found[0].size().0 - 0.6).abs() < 1.0e-9);

        // A round one of 90 degrees: two ends of 15 degrees and two gores of 30.
        let round = blanks(&part(Domain::Duct, Shape::Round, (0.4, 0.4), turn));
        assert_eq!(round.iter().map(|b| b.count).collect::<Vec<_>>(), [2, 2]);
        let heel = 0.6 * 15.0_f64.to_radians().tan();
        assert!((round[0].size().1 - heel).abs() < 1.0e-9);
        assert!((round[1].size().1 - 2.0 * heel).abs() < 1.0e-9);
    }

    #[test]
    fn pieces_share_bars_of_their_section() {
        let mut long = part(Domain::Pipe, Shape::Round, (0.1, 0.1), PartKind::Straight);
        (long.length, long.count) = (4.0, 2);
        let mut short = long.clone();
        (short.length, short.count) = (1.9, 3);
        let mut thin = short.clone();
        thin.section = (0.05, 0.05);
        let found = bars(&[long, short, thin]);
        let cuts: Vec<Vec<usize>> = found.iter().map(|b| b.pieces.clone()).collect();
        assert_eq!(cuts, [vec![0, 1], vec![0, 1], vec![1], vec![2, 2, 2]]);
        assert!((found[0].rest - (0.1 - 2.0 * KERF)).abs() < 1.0e-9);
    }

    #[test]
    fn patterns_fill_rows_and_pages() {
        let p = part(Domain::Duct, Shape::Rect, (0.4, 0.2), PartKind::Straight);
        let found = pages(&vec![p; 7], 4.0, (0.1, 0.5));
        // Three beside each other; a second row does not fit into 2.2 m.
        assert_eq!(found.iter().map(Vec::len).collect::<Vec<_>>(), [3, 3, 1]);
        assert!((found[0][1].at[0] - 1.31).abs() < 1.0e-9);
    }
}
