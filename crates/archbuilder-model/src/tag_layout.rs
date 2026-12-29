//! Tags moved apart: a place for each tag of a view where its text covers no other text, and no
//! line of the drawing when that can be helped, as near to its element as possible.

use std::collections::{HashMap, HashSet};

use arc_base::{Cancel, ObjectId};
use arc_doc::Snapshot;
use arc_draft::display::Shape;

use crate::annotation::{self, Align, Annotation, Kind};
use crate::room_labels::{self, segment_meets};
use crate::{drawing, plan, spatial};

/// A box: low x, low y, high x, high y.
type Box2 = [f64; 4];

/// The directions a tag is tried in around its element, and the rings of places.
const DIRECTIONS: u32 = 16;
const RINGS: u32 = 7;
/// How often all tags are gone through: a tag that moves away frees a place for others.
const ROUNDS: usize = 3;
/// What covering a text or crossing a line costs, in heights of the text of distance.
const COVERED: f64 = 1000.0;
const CROSSED: f64 = 3.0;
/// The most lines that count: a tag on a hatch is no worse than one on a few walls.
const MOST_CROSSED: usize = 5;

/// The lines of a drawing by the squares they pass.
struct Lines {
    size: f64,
    lines: Vec<([f64; 2], [f64; 2])>,
    squares: HashMap<(i64, i64), Vec<u32>>,
}

impl Lines {
    fn new(size: f64) -> Self {
        Self {
            size,
            lines: Vec::new(),
            squares: HashMap::new(),
        }
    }

    /// The squares of a box, none for one that is too large to be walked.
    fn squares(&self, b: Box2) -> impl Iterator<Item = (i64, i64)> + use<> {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "coordinates of a drawing are at most 1e5 m, squares at least 1e-3 m"
        )]
        let [x0, y0, x1, y1] = b.map(|v| (v / self.size).floor() as i64);
        (x0..=x1).flat_map(move |x| (y0..=y1).map(move |y| (x, y)))
    }

    fn add(&mut self, a: [f64; 2], b: [f64; 2]) {
        let Ok(at) = u32::try_from(self.lines.len()) else {
            return;
        };
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        if !length.is_finite() {
            return;
        }
        self.lines.push((a, b));
        // Square by square along the line; a very long one is taken in larger steps.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped"
        )]
        let steps = (length / self.size * 2.0).ceil().clamp(1.0, 4096.0) as u32;
        let mut last = None;
        for k in 0..=steps {
            let t = f64::from(k) / f64::from(steps);
            let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            let square = self.squares([p[0], p[1], p[0], p[1]]).next();
            if let Some(square) = square.filter(|_| square != last) {
                self.squares.entry(square).or_default().push(at);
            }
            last = square;
        }
    }

    /// How many lines meet `b`, up to [`MOST_CROSSED`].
    fn meeting(&self, b: Box2) -> usize {
        let grown = [
            b[0] - self.size,
            b[1] - self.size,
            b[2] + self.size,
            b[3] + self.size,
        ];
        let mut seen = HashSet::new();
        for square in self.squares(grown) {
            for at in self.squares.get(&square).into_iter().flatten() {
                let line = usize::try_from(*at).ok().and_then(|i| self.lines.get(i));
                if line.is_some_and(|(p, q)| segment_meets(*p, *q, b)) {
                    seen.insert(*at);
                    if seen.len() >= MOST_CROSSED {
                        return MOST_CROSSED;
                    }
                }
            }
        }
        seen.len()
    }
}

fn overlap(a: Box2, b: Box2) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// The box around `points`.
fn around(points: impl IntoIterator<Item = [f64; 2]>) -> Option<Box2> {
    points.into_iter().fold(None, |b: Option<Box2>, [x, y]| {
        let [x0, y0, x1, y1] = b.unwrap_or([x, y, x, y]);
        Some([x0.min(x), y0.min(y), x1.max(x), y1.max(y)])
    })
}

/// The box of a text as it is turned.
fn text_box(t: &annotation::Text) -> Option<Box2> {
    let widest = t.text.lines().map(|l| l.chars().count()).max()?;
    let width = annotation::text_width(widest, t.height);
    let height = 1.2 * t.height * t.text.lines().count() as f64;
    let (x0, y1) = match t.align {
        Align::Center => (-width / 2.0, height / 2.0),
        Align::TopLeft => (0.0, 0.0),
    };
    let (sin, cos) = t.rotation.sin_cos();
    around(
        [
            (x0, y1),
            (x0 + width, y1),
            (x0, y1 - height),
            (x0 + width, y1 - height),
        ]
        .map(|(x, y)| [t.at[0] + x * cos - y * sin, t.at[1] + x * sin + y * cos]),
    )
}

/// The box of what `drawing` draws of texts and of the lines around them.
fn extent(drawing: &annotation::Drawing) -> Option<Box2> {
    let texts = drawing.texts.iter().filter_map(text_box);
    let strokes = drawing
        .strokes
        .iter()
        .filter_map(|s| around(plan::flatten(&s.curve)));
    around(
        texts
            .chain(strokes)
            .flat_map(|b| [[b[0], b[1]], [b[2], b[3]]]),
    )
}

struct Tag {
    id: ObjectId,
    /// The point of its element.
    base: [f64; 2],
    offset: [f64; 2],
    /// Its box about its middle.
    half: Box2,
    height: f64,
}

impl Tag {
    fn at(&self, offset: [f64; 2]) -> Box2 {
        let (x, y) = (self.base[0] + offset[0], self.base[1] + offset[1]);
        let [x0, y0, x1, y1] = self.half;
        [x0 + x, y0 + y, x1 + x, y1 + y]
    }

    /// The places the tag is tried at, the nearest first.
    fn places(&self) -> Vec<[f64; 2]> {
        let (w, h) = (
            (self.half[2] - self.half[0]) / 2.0,
            (self.half[3] - self.half[1]) / 2.0,
        );
        let mut out = Vec::new();
        for ring in 1..=RINGS {
            // The tag stands beside its element: farther out where it is wide.
            let more = f64::from(ring) * self.height;
            for k in 0..DIRECTIONS {
                let angle = f64::from(k) * std::f64::consts::TAU / f64::from(DIRECTIONS)
                    + std::f64::consts::FRAC_PI_2;
                let (sin, cos) = angle.sin_cos();
                out.push([(w + more) * cos, (h + more) * sin]);
            }
        }
        out
    }
}

/// What the tag at `offset` costs among the boxes of the other texts.
fn cost(tag: &Tag, offset: [f64; 2], others: &[Box2], lines: &Lines) -> f64 {
    let own = tag.at(offset);
    let covered = others.iter().filter(|o| overlap(own, **o)).count() as f64;
    let crossed = lines.meeting(own) as f64;
    // Its leader runs through other texts.
    let end = [tag.base[0] + offset[0], tag.base[1] + offset[1]];
    let through = others
        .iter()
        .filter(|o| segment_meets(tag.base, end, **o))
        .count() as f64;
    covered * COVERED
        + crossed * CROSSED
        + through * CROSSED
        + offset[0].hypot(offset[1]) / tag.height
}

/// The new offsets of the tags `ids` of the view (all its tags without any) that have to move:
/// those that cover another text and, with `clear_lines`, those on a line of the drawing. A tag
/// that stands free stays where it is, and one that finds no better place too.
#[must_use]
pub fn arrange(
    snapshot: &Snapshot,
    view: ObjectId,
    ids: &[ObjectId],
    clear_lines: bool,
) -> Vec<(ObjectId, [f64; 2])> {
    let mut tags = tags_of(snapshot, view, ids);
    let Some(height) = tags.first().map(|t| t.height) else {
        return Vec::new();
    };
    let fixed: Vec<Box2> = annotation::drawing(snapshot, view, '.')
        .texts
        .iter()
        .filter(|t| tags.iter().all(|tag| tag.id != t.annotation))
        .filter_map(text_box)
        .chain(
            room_labels::labels(snapshot, view)
                .iter()
                .map(|l| l.bounds(l.at)),
        )
        .collect();
    // The whole view is drawn for them: only when a tag needs them.
    let lines = std::cell::LazyCell::new(|| model_lines(snapshot, view, height));
    let mut moved: HashSet<ObjectId> = HashSet::new();
    for _ in 0..ROUNDS {
        let mut changed = false;
        for i in 0..tags.len() {
            let mut others = fixed.clone();
            others.extend(
                tags.iter()
                    .enumerate()
                    .filter(|(k, _)| *k != i)
                    .map(|(_, t)| t.at(t.offset)),
            );
            let Some(tag) = tags.get_mut(i) else {
                continue;
            };
            let own = tag.at(tag.offset);
            let free =
                !(others.iter().any(|o| overlap(own, *o)) || clear_lines && lines.meeting(own) > 0);
            if free {
                continue;
            }
            let now = cost(tag, tag.offset, &others, &lines);
            let best = tag
                .places()
                .into_iter()
                .map(|p| (cost(tag, p, &others, &lines), p))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, place)) = best.filter(|b| b.0 < now - 1.0e-9) {
                tag.offset = place;
                moved.insert(tag.id);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    tags.into_iter()
        .filter(|t| moved.contains(&t.id))
        .map(|t| (t.id, t.offset))
        .collect()
}

/// The tags `ids` of the view, all of them without any.
fn tags_of(snapshot: &Snapshot, view: ObjectId, ids: &[ObjectId]) -> Vec<Tag> {
    let entries = annotation::of_view(snapshot, view);
    let chosen: Vec<&annotation::Entry> = entries
        .iter()
        .filter(|e| e.annotation.kind == Kind::Tag && (ids.is_empty() || ids.contains(&e.id)))
        .collect();
    let mut tags = Vec::new();
    for e in &chosen {
        let Some(anchor) = e.annotation.anchors.first() else {
            continue;
        };
        let base = annotation::resolve(snapshot, anchor).unwrap_or(anchor.at);
        // At its element a tag has no leader, so this is its text and its outline.
        let still = Annotation {
            position: None,
            ..e.annotation.clone()
        };
        let drawn = annotation::preview(snapshot, view, '.', e.id, still);
        let height = drawn.texts.first().map_or(0.0, |t| t.height);
        if let Some(b) = extent(&drawn).filter(|_| height > 0.0) {
            tags.push(Tag {
                id: e.id,
                base,
                offset: e.annotation.position.unwrap_or_default(),
                half: [
                    b[0] - base[0],
                    b[1] - base[1],
                    b[2] - base[0],
                    b[3] - base[1],
                ],
                height,
            });
        }
    }
    tags
}

/// The lines of the model as the view draws them.
fn model_lines(snapshot: &Snapshot, view: ObjectId, height: f64) -> Lines {
    let mut lines = Lines::new((height * 4.0).max(1.0e-3));
    let drawn = spatial::get(snapshot, view)
        .and_then(|v| drawing::view_drawing(snapshot, &v, &Cancel::new()));
    for p in drawn.iter().flat_map(|d| &d.primitives) {
        if let Shape::Stroke { curve, .. } = &p.shape {
            let points = plan::flatten(curve);
            for (a, b) in points.iter().zip(points.iter().skip(1)) {
                lines.add(*a, *b);
            }
        }
    }
    lines
}
