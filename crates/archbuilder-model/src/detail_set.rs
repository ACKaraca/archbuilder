//! Sets of detail items on their own, without the view they were drawn in: what the detail
//! library keeps in a file and places again, and what a view becomes when it is detached from the
//! model. Every anchor is a free point, so nothing in a set refers to an element.

use std::collections::HashMap;

use arc_base::{Cancel, Limits, ObjectId, Tolerance};
use arc_doc::Snapshot;
use arc_draft::display::{Primitive, Shape};
use arc_geom::{BooleanOp, Curve2, RegionPart};
use serde::{Deserialize, Serialize};

use crate::annotation::{
    self, Align, Anchor, Annotation, Hold, Kind, MAX_ANCHORS, Style, TagShape,
};
use crate::floor::Boundary;
use crate::schedule::{Measure, number_text};
use crate::{drawing, plan, room_labels, spatial};

/// The most items of a set.
pub const MAX_ITEMS: usize = 8_000;
/// The view setting of a detached drawing: the view it was made from and what that drew then.
pub const SOURCE_SETTING: &str = "source";
/// The text of a detail line that is drawn dashed.
pub const DASHED: &str = "dashed";
/// The pattern of a region that is filled like `solid` and has no line around it.
pub const FILL: &str = "fill";
/// How often a filled part is halved until an item can hold it.
const HALVINGS: u32 = 12;
/// The range of the weight of a detail line, in millimeters.
pub const WEIGHT_RANGE: (f64, f64) = (0.05, 2.0);
/// Ends of lines this near, in meters, are one point.
const JOINED: f64 = 1.0e-6;

/// The kinds a set holds.
const KINDS: [Kind; 8] = [
    Kind::Dimension,
    Kind::Text,
    Kind::Line,
    Kind::Region,
    Kind::Mask,
    Kind::Insulation,
    Kind::BreakLine,
    Kind::Component,
];

/// One item: an annotation of [`KINDS`] on free points, lengths in meters.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Item {
    /// The name of its kind ([`Kind::name`]).
    pub kind: String,
    /// Its points.
    pub points: Vec<[f64; 2]>,
    /// Its text, the pattern of a region, the shape of a component or `dashed` for a line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// How a dimension is measured ([`Style::name`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// Its offset, width or size; the weight of a line in millimeters.
    pub offset: f64,
    /// Its turn, in radians.
    pub rotation: f64,
    /// Where a text wraps or how far apart a component repeats.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wrap: Option<f64>,
    /// The top left of a text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<[f64; 2]>,
    /// Whether a text has a leader to its first point.
    pub leader: bool,
}

impl Item {
    fn line(points: Vec<[f64; 2]>, weight: f64, dashed: bool) -> Self {
        Self {
            kind: Kind::Line.name().to_owned(),
            points,
            text: dashed.then(|| DASHED.to_owned()),
            offset: weight.clamp(WEIGHT_RANGE.0, WEIGHT_RANGE.1),
            ..Self::default()
        }
    }

    fn note(text: String, at: [f64; 2]) -> Self {
        Self {
            kind: Kind::Text.name().to_owned(),
            text: Some(text),
            position: Some(at),
            ..Self::default()
        }
    }

    /// What `a` is without the model: its anchors at the points they are on now. `None` for a
    /// kind that says nothing without its elements.
    #[must_use]
    pub fn of(snapshot: &Snapshot, a: &Annotation) -> Option<Self> {
        if !KINDS.contains(&a.kind) {
            return None;
        }
        Some(Self {
            kind: a.kind.name().to_owned(),
            points: a
                .anchors
                .iter()
                .map(|n| annotation::resolve(snapshot, n).unwrap_or(n.at))
                .collect(),
            text: a.text.clone(),
            style: (a.kind == Kind::Dimension).then(|| a.style.name().to_owned()),
            offset: a.offset,
            rotation: a.rotation,
            wrap: a.wrap,
            position: a.position,
            leader: a.leader,
        })
    }

    /// The annotation it becomes `by` farther; `None` when it is none that can be.
    #[must_use]
    pub fn annotation(&self, by: [f64; 2]) -> Option<Annotation> {
        let kind = KINDS.into_iter().find(|k| k.name() == self.kind)?;
        let (least, most) = match kind {
            Kind::Text => (0, 1),
            Kind::Dimension | Kind::Line => (2, MAX_ANCHORS),
            Kind::Region | Kind::Mask => (3, MAX_ANCHORS),
            Kind::Component => (1, MAX_ANCHORS),
            _ => (2, 2),
        };
        let style = match &self.style {
            Some(name) => Style::ALL.into_iter().find(|s| s.name() == name)?,
            None => Style::default(),
        };
        let moved = |p: [f64; 2]| [p[0] + by[0], p[1] + by[1]];
        let points: Vec<[f64; 2]> = self.points.iter().copied().map(moved).collect();
        let position = self.position.map(moved);
        let within = |v: f64, (lo, hi): (f64, f64)| v.is_finite() && (lo..=hi).contains(&v);
        let sound = (least..=most).contains(&points.len())
            && points
                .iter()
                .chain(position.iter())
                .flatten()
                .all(|v| within(*v, annotation::COORDINATE_RANGE))
            && within(self.offset, annotation::OFFSET_RANGE)
            && self.rotation.is_finite()
            && self.wrap.is_none_or(|w| within(w, annotation::WRAP_RANGE))
            && self
                .text
                .as_ref()
                .is_none_or(|t| t.len() as u64 <= annotation::MAX_TEXT)
            && match kind {
                Kind::Text => position.is_some() && self.text.is_some(),
                Kind::Component => self
                    .text
                    .as_deref()
                    .is_some_and(|t| crate::detail_shape::of_key(t).is_some()),
                _ => true,
            };
        sound.then(|| Annotation {
            kind,
            anchors: points.into_iter().map(Anchor::free).collect(),
            style,
            rotation: self.rotation,
            offset: self.offset,
            text: self.text.clone(),
            wrap: self.wrap,
            position,
            leader: self.leader,
            shape: TagShape::Box,
            hold: Hold::Free,
            held: Vec::new(),
        })
    }
}

/// The items among the annotations `ids`, moved so that the lower left of their points is zero.
#[must_use]
pub fn copied(snapshot: &Snapshot, ids: &[ObjectId]) -> Vec<Item> {
    let mut items: Vec<Item> = ids
        .iter()
        .filter(|id| spatial::type_of(snapshot, **id).as_deref() == Some(crate::types::ANNOTATION))
        .filter_map(|id| spatial::get(snapshot, *id))
        .filter_map(|o| Annotation::from_values(&o.values))
        .filter_map(|a| Item::of(snapshot, &a))
        // Another project does not have the components of this one.
        .flat_map(|i| {
            let own = i.kind == Kind::Component.name()
                && i.text
                    .as_deref()
                    .and_then(crate::detail_part::name_of)
                    .is_some();
            if own {
                crate::detail_part::loose(snapshot, &i)
            } else {
                vec![i]
            }
        })
        .take(MAX_ITEMS)
        .collect();
    let low = items
        .iter()
        .flat_map(|i| i.points.iter().chain(i.position.iter()))
        .fold([f64::MAX; 2], |l, p| [l[0].min(p[0]), l[1].min(p[1])]);
    for item in &mut items {
        for p in item.points.iter_mut().chain(item.position.iter_mut()) {
            *p = [p[0] - low[0], p[1] - low[1]];
        }
    }
    items
}

/// The lines `items` draw, in meters: for a small picture of a set.
#[must_use]
pub fn outlines(items: &[Item]) -> Vec<Vec<[f64; 2]>> {
    items
        .iter()
        .filter(|i| i.kind != Kind::Text.name())
        .flat_map(|i| {
            let shape = i.text.as_deref().and_then(crate::detail_shape::of_key);
            match shape.zip(i.points.first()) {
                Some((shape, at)) if i.kind == Kind::Component.name() && i.points.len() == 1 => {
                    let (sin, cos) = i.rotation.sin_cos();
                    crate::detail_shape::pieces(shape.key, i.offset)
                        .into_iter()
                        .map(|p| {
                            p.points
                                .iter()
                                .map(|q| {
                                    [
                                        at[0] + q[0] * cos - q[1] * sin,
                                        at[1] + q[0] * sin + q[1] * cos,
                                    ]
                                })
                                .collect()
                        })
                        .collect()
                }
                _ => {
                    let mut line = i.points.clone();
                    if i.kind == Kind::Region.name() || i.kind == Kind::Mask.name() {
                        line.extend(i.points.first().copied());
                    }
                    vec![line]
                }
            }
        })
        .collect()
}

/// What a view draws, as detail items.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Detached {
    /// The items.
    pub items: Vec<Item>,
    /// How many pictures, colored areas and symbols could not become one.
    pub left_out: usize,
    /// The scale of the view.
    pub scale: f64,
}

impl Detached {
    /// The setting [`SOURCE_SETTING`] of a drawing made of this one from `view`.
    #[must_use]
    pub fn source(&self, view: ObjectId) -> String {
        format!("{view} {:016x}", self.digest())
    }

    /// A number for what is drawn, the same in every run and on every machine (FNV-1a).
    fn digest(&self) -> u64 {
        let text = serde_json::to_string(&self.items).unwrap_or_default();
        text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        })
    }
}

/// A line on its way: its weight in thousandths of a millimeter and whether it is dashed.
type Pen = (i64, bool);
/// A point in steps of [`JOINED`].
type Step = (i64, i64);

/// Lines put together where one goes on from another.
#[derive(Default)]
struct Chains {
    done: Vec<(Pen, Vec<[f64; 2]>)>,
    ends: HashMap<(Pen, Step), usize>,
}

impl Chains {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "coordinates are at most 1e5 m, a step 1e-6 m"
    )]
    fn step(p: [f64; 2]) -> Step {
        (
            (p[0] / JOINED).round() as i64,
            (p[1] / JOINED).round() as i64,
        )
    }

    /// Adds a line behind the one that ends where it starts.
    fn add(&mut self, pen: Pen, points: &[[f64; 2]]) {
        let (Some(first), Some(last)) = (points.first(), points.last()) else {
            return;
        };
        let open = self.ends.remove(&(pen, Self::step(*first)));
        let fits = open.filter(|at| {
            self.done
                .get(*at)
                .is_some_and(|(_, l)| l.len() + points.len() - 1 <= MAX_ANCHORS)
        });
        let at = match fits.and_then(|at| self.done.get_mut(at).map(|l| (at, l))) {
            Some((at, (_, line))) => {
                line.extend(points.iter().skip(1));
                at
            }
            None => {
                for part in points.chunks(MAX_ANCHORS - 1) {
                    self.done.push((pen, part.to_vec()));
                }
                // Parts share their ends.
                let parts = points.len().div_ceil(MAX_ANCHORS - 1);
                let from = self.done.len() - parts;
                for k in from + 1..self.done.len() {
                    let next = self.done.get(k).and_then(|(_, l)| l.first().copied());
                    if let (Some(p), Some((_, line))) = (next, self.done.get_mut(k - 1)) {
                        line.push(p);
                    }
                }
                self.done.len() - 1
            }
        };
        self.ends.insert((pen, Self::step(*last)), at);
    }
}

fn weight(p: &Primitive) -> f64 {
    p.lineweight
        .as_ref()
        .and_then(|w| w.value)
        .unwrap_or(annotation::LINEWEIGHT)
}

/// The points of `curve` without repeated ones.
fn points_of(curve: &Curve2) -> Vec<[f64; 2]> {
    let mut points = plan::flatten(curve);
    points.dedup_by(|a, b| near(*a, *b));
    points
}

fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < JOINED
}

fn is_tint(p: &Primitive) -> bool {
    p.color.as_ref().is_some_and(|c| c.value.rgba.a < 1.0)
        || p.transparency.as_ref().is_some_and(|t| t.value > 0.0)
}

/// The outline of `curves` without a point twice in a row.
fn outline(curves: &[Curve2]) -> Vec<[f64; 2]> {
    let mut points: Vec<[f64; 2]> = curves.iter().flat_map(points_of).collect();
    points.dedup_by(|a, b| near(*a, *b));
    if points.len() > 3
        && points
            .first()
            .zip(points.last())
            .is_some_and(|(a, b)| near(*a, *b))
    {
        points.pop();
    }
    points
}

/// The part with the loops `loops`, the outer one first, as polygons without holes that an item
/// can hold: cut in halves until each is. `false` when some of it is left out.
fn pieces(loops: Vec<Vec<[f64; 2]>>, depth: u32, out: &mut Vec<Item>) -> bool {
    let Some(outer) = loops.first().filter(|l| l.len() >= 3) else {
        return false;
    };
    if loops.len() == 1 && outer.len() <= MAX_ANCHORS {
        out.push(Item {
            kind: Kind::Region.name().to_owned(),
            points: outer.clone(),
            text: Some(FILL.to_owned()),
            ..Item::default()
        });
        return true;
    }
    if depth == 0 {
        return false;
    }
    let ends = |l: &[[f64; 2]], k: usize| {
        l.iter()
            .fold((f64::MAX, f64::MIN), |b, p| (b.0.min(p[k]), b.1.max(p[k])))
    };
    let all = [ends(outer, 0), ends(outer, 1)];
    // Through the first hole, so that it is gone from both halves.
    let within = loops.get(1).unwrap_or(outer);
    let axis = usize::from(all[1].1 - all[1].0 > all[0].1 - all[0].0);
    let (from, to) = ends(within, axis);
    let middle = f64::midpoint(from, to);
    let Ok(whole) = Boundary::polygons(loops.clone()).region() else {
        return false;
    };
    let mut complete = true;
    for half in [(all[axis].0 - 1.0, middle), (middle, all[axis].1 + 1.0)] {
        let mut sides = [
            (all[0].0 - 1.0, all[0].1 + 1.0),
            (all[1].0 - 1.0, all[1].1 + 1.0),
        ];
        if let Some(side) = sides.get_mut(axis) {
            *side = half;
        }
        let [(x0, x1), (y0, y1)] = sides;
        let cut = Boundary::polygons(vec![vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]])
            .region()
            .ok()
            .and_then(|b| {
                arc_geom::boolean(
                    &whole,
                    &b,
                    BooleanOp::Intersection,
                    &Tolerance::DEFAULT,
                    &Limits::DEFAULT,
                )
                .ok()
            });
        match cut {
            Some(Some(region)) => {
                for part in region.parts() {
                    complete &= pieces(loops_of(part), depth - 1, out);
                }
            }
            Some(None) => {}
            None => complete = false,
        }
    }
    complete
}

fn loops_of(part: &RegionPart) -> Vec<Vec<[f64; 2]>> {
    std::iter::once(part.outer())
        .chain(part.holes())
        .map(|l| outline(l.curves()))
        .collect()
}

/// Puts `p` among the regions or lines; `false` for what has no detail item.
fn take(p: &Primitive, regions: &mut Vec<Item>, lines: &mut Chains) -> bool {
    match &p.shape {
        Shape::Stroke { curve, drawn } => {
            #[expect(clippy::cast_possible_truncation, reason = "a few millimeters")]
            let pen = ((weight(p) * 1000.0).round() as i64, drawn.is_some());
            let points = points_of(curve);
            if points.len() > 1 {
                lines.add(pen, &points);
            }
            true
        }
        Shape::Fill(line) if !is_tint(p) => pieces(
            vec![outline(&[Curve2::Polyline(line.clone())])],
            HALVINGS,
            regions,
        ),
        Shape::Region(region) if !is_tint(p) => {
            let mut all = true;
            for part in region.parts() {
                all &= pieces(loops_of(part), HALVINGS, regions);
            }
            all
        }
        // It covers what the drawing no longer has.
        Shape::Mask(_) => true,
        _ => false,
    }
}

/// The texts of the rooms, grids, levels, tags and marks of the view.
fn texts(
    snapshot: &Snapshot,
    view: ObjectId,
    drawn: &drawing::ViewDrawing,
    separator: char,
) -> Vec<Item> {
    let units = spatial::unit_settings(snapshot);
    let mut out = Vec::new();
    // A note stands at the top left of its text.
    let mut centered = |text: String, at: [f64; 2], height: f64| {
        let widest = text.lines().map(|l| l.chars().count()).max().unwrap_or(0);
        let up = 0.6 * height * text.lines().count() as f64;
        let left = annotation::text_width(widest, height) / 2.0;
        if !text.trim().is_empty() {
            out.push(Item::note(text, [at[0] - left, at[1] + up]));
        }
    };
    for t in &drawn.texts {
        let text = t.text(units, separator);
        let half = annotation::text_width(text.chars().count(), t.height) / 2.0;
        let at = if t.centered {
            t.at
        } else {
            let side = if t.right { -half } else { half };
            [t.at[0] + side, t.at[1] + t.height / 2.0]
        };
        centered(text, at, t.height);
    }
    for l in room_labels::labels(snapshot, view) {
        let area = l
            .area
            .map(|a| number_text(&units, Measure::Area, a, separator));
        let parts = [Some(l.name.clone()), l.number.clone(), area];
        let text: Vec<String> = parts
            .into_iter()
            .flatten()
            .filter(|t| !t.is_empty())
            .collect();
        centered(text.join("\n"), l.at, l.height);
    }
    out
}

/// What the view `view` draws now as items without the model; `None` for a view without a drawing.
#[must_use]
pub fn of_view(snapshot: &Snapshot, view: ObjectId, separator: char) -> Option<Detached> {
    let object = spatial::get(snapshot, view)?;
    let drawn = drawing::view_drawing(snapshot, &object, &Cancel::new())?;
    let mut left_out = 0;
    let (mut regions, mut lines) = (Vec::new(), Chains::default());
    for p in &drawn.primitives {
        left_out += usize::from(!take(p, &mut regions, &mut lines));
    }
    let mut notes = texts(snapshot, view, &drawn, separator);
    let mut kept = Vec::new();
    // Annotations stay what they are where they can; the others are taken as they are drawn.
    let shown = annotation::drawing(snapshot, view, separator);
    let mut whole = std::collections::HashSet::new();
    for id in shown
        .strokes
        .iter()
        .map(|s| s.annotation)
        .chain(shown.texts.iter().map(|t| t.annotation))
    {
        let a = spatial::get(snapshot, id).and_then(|o| Annotation::from_values(&o.values));
        if let Some(item) = a
            .filter(|_| !whole.contains(&id))
            .and_then(|a| Item::of(snapshot, &a))
        {
            whole.insert(id);
            kept.push(item);
        }
    }
    let rest = annotation::Drawing {
        strokes: shown
            .strokes
            .iter()
            .filter(|s| !whole.contains(&s.annotation))
            .cloned()
            .collect(),
        fills: shown
            .fills
            .iter()
            .filter(|f| !whole.contains(&f.annotation))
            .cloned()
            .collect(),
        ..annotation::Drawing::default()
    };
    for p in annotation::primitives(&rest) {
        left_out += usize::from(!take(&p, &mut regions, &mut lines));
    }
    for t in shown
        .texts
        .iter()
        .filter(|t| !whole.contains(&t.annotation))
    {
        let widest = t.text.lines().map(|l| l.chars().count()).max().unwrap_or(0);
        let half = annotation::text_width(widest, t.height) / 2.0;
        let up = 0.6 * t.height * t.text.lines().count() as f64;
        let at = match t.align {
            Align::Center => [t.at[0] - half, t.at[1] + up],
            Align::TopLeft => t.at,
        };
        if !t.text.trim().is_empty() {
            notes.push(Item::note(t.text.clone(), at));
        }
    }
    let mut items = regions;
    items.extend(
        lines
            .done
            .into_iter()
            .filter(|(_, l)| l.len() > 1)
            .map(|((w, dashed), l)| Item::line(l, w as f64 / 1000.0, dashed)),
    );
    items.extend(kept);
    items.extend(notes);
    Some(Detached {
        items,
        left_out,
        scale: drawn.scale,
    })
}

/// The view a detached drawing was made from, and whether that one draws something else now;
/// `None` for a view that is no detached drawing. Without its view it is not changed, but
/// [`Source::view`] is `None`.
#[must_use]
pub fn source(snapshot: &Snapshot, view: ObjectId, separator: char) -> Option<Source> {
    let text = crate::view_settings::of_view(snapshot, view, SOURCE_SETTING)?;
    let (id, digest) = text.split_once(' ')?;
    let from = id
        .parse::<ObjectId>()
        .ok()
        .filter(|id| spatial::get(snapshot, *id).is_some());
    let changed = from
        .and_then(|id| of_view(snapshot, id, separator))
        .is_some_and(|d| format!("{:016x}", d.digest()) != digest);
    Some(Source {
        view: from,
        changed,
    })
}

/// Where a detached drawing comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Source {
    /// The view, while the project has it.
    pub view: Option<ObjectId>,
    /// Whether it draws something else than when the drawing was made.
    pub changed: bool,
}
