//! Single lines a drawing shows another way: hidden, broken, in another weight or color.
//!
//! A plan view, section or elevation keeps a list of stretches of lines, each of one element. The
//! drawing is made first and then its lines that lie on a stretch take the look of it, so the
//! model and every other view stay as they are. A stretch is found again by the element and by
//! where the line lies in the drawing: when the element moved or changed there, the stretch is
//! kept and does nothing.

use std::collections::BTreeMap;

use arc_base::{Color, ObjectId};
use arc_doc::{ColorValue, Object, Snapshot};
use arc_draft::appearance::{Source, Sourced};
use arc_draft::display::{Primitive, Shape};
use arc_geom::Curve2;
use arc_view::{BackLink, PrimitiveKind, ViewResult};
use serde::{Deserialize, Serialize};

use crate::graphics::{LineType, WEIGHT_RANGE, parse_color};
use crate::plan::{AREA_KEY, curve, flatten};
use crate::types::{self, MODEL_VIEW, PLAN_VIEW, model_view, plan_view};
use crate::{crop, spatial};

/// The name of the field in both view records.
pub const FIELD: &str = "linework";
/// The most bytes of the stretches of a view.
pub const MAX_BYTES: u64 = 262_144;
/// The most stretches of a view.
pub const MAX_LINES: usize = 1_000;
/// How far a line may lie from a stretch and still be the same, in meters.
const SAME: f64 = 1.0e-3;

/// How a line is drawn; what is `None` stays as the drawing has it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Look {
    /// Whether it is not drawn at all.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// The color as `#rrggbb`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// The line weight on the sheet, in millimeters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight: Option<f64>,
    /// The name of a [`LineType`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
}

impl Look {
    fn line(&self) -> Option<LineType> {
        let name = self.line.as_deref()?;
        LineType::ALL.into_iter().find(|t| t.name() == name)
    }

    /// Whether it changes something and holds only what a line can have.
    #[must_use]
    pub fn sound(&self) -> bool {
        *self != Self::default()
            && self
                .color
                .as_deref()
                .is_none_or(|c| parse_color(c).is_some())
            && self
                .weight
                .is_none_or(|w| (WEIGHT_RANGE.0..=WEIGHT_RANGE.1).contains(&w))
            && (self.line.is_none() || self.line().is_some())
    }
}

/// A stretch of a line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Line {
    /// The element whose line it is.
    pub element: ObjectId,
    /// Where it starts in the drawing, in meters.
    pub from: [f64; 2],
    /// Where it ends.
    pub to: [f64; 2],
    /// The middle of a curve, which is taken whole; `None` for a straight line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub middle: Option<[f64; 2]>,
    /// How it is drawn.
    pub look: Look,
}

fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) <= SAME
}

fn between(a: [f64; 2], b: [f64; 2], t: f64) -> [f64; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// The part of the straight line from `a` to `b` that lies on the one from `c` to `d`, as parts of
/// the way.
fn shared((a, b): ([f64; 2], [f64; 2]), (c, d): ([f64; 2], [f64; 2])) -> Option<(f64, f64)> {
    let v = [b[0] - a[0], b[1] - a[1]];
    let length = v[0].hypot(v[1]);
    if length <= SAME {
        return None;
    }
    let place = |p: [f64; 2]| {
        let w = [p[0] - a[0], p[1] - a[1]];
        let off = (w[0] * v[1] - w[1] * v[0]).abs() / length;
        (off <= SAME).then(|| (w[0] * v[0] + w[1] * v[1]) / (length * length))
    };
    let (s, t) = (place(c)?, place(d)?);
    let (from, to) = (s.min(t).max(0.0), s.max(t).min(1.0));
    ((to - from) * length > SAME).then_some((from, to))
}

impl Line {
    /// Whether it can be kept.
    #[must_use]
    pub fn sound(&self) -> bool {
        self.look.sound()
            && self
                .from
                .iter()
                .chain(&self.to)
                .chain(self.middle.iter().flatten())
                .all(|v| v.is_finite())
            && (self.middle.is_some() || !near(self.from, self.to))
    }

    /// Whether it lies on `other`, in full or in part.
    #[must_use]
    pub fn meets(&self, other: &Self) -> bool {
        self.element == other.element
            && match (self.middle, other.middle) {
                (None, None) => shared((self.from, self.to), (other.from, other.to)).is_some(),
                (Some(m), Some(n)) => near(m, n) && self.ends_at(other.from, other.to),
                _ => false,
            }
    }

    fn ends_at(&self, a: [f64; 2], b: [f64; 2]) -> bool {
        (near(self.from, a) && near(self.to, b)) || (near(self.from, b) && near(self.to, a))
    }

    /// Whether all of it lies on `other`.
    fn within(&self, other: &Self) -> bool {
        self.meets(other)
            && (self.middle.is_some()
                || shared((self.from, self.to), (other.from, other.to))
                    .is_some_and(|(s, t)| s <= 1.0e-6 && t >= 1.0 - 1.0e-6))
    }
}

/// The position of the field in the record of a view of type `type_key`.
#[must_use]
pub fn slot(type_key: &str) -> Option<usize> {
    match type_key {
        PLAN_VIEW => Some(plan_view::LINEWORK),
        MODEL_VIEW => Some(model_view::LINEWORK),
        _ => None,
    }
}

/// The stretches the view record `view` keeps; a dependent view has those of its parent.
#[must_use]
pub fn of_view(snapshot: &Snapshot, view: &Object) -> Vec<Line> {
    let view = crop::effective(snapshot, view);
    spatial::type_of(snapshot, view.id)
        .and_then(|key| types::text(&view.values, slot(&key)?).map(str::to_owned))
        .and_then(|text| serde_json::from_str(&text).ok())
        .filter(|l: &Vec<Line>| l.len() <= MAX_LINES && l.iter().all(Line::sound))
        .unwrap_or_default()
}

/// The field's text for `lines`; `None` when there are none, or more than a view keeps.
#[must_use]
pub fn text(lines: &[Line]) -> Option<String> {
    if lines.is_empty() || lines.len() > MAX_LINES {
        return None;
    }
    serde_json::to_string(lines).ok()
}

/// `kept` with `new` over it: a stretch that a new one covers is dropped.
#[must_use]
pub fn over(mut kept: Vec<Line>, new: Vec<Line>) -> Vec<Line> {
    kept.retain(|old| !new.iter().any(|n| old.within(n)));
    kept.extend(new);
    kept
}

/// The straight edges `c` is made of; `None` for a curve.
fn edges(c: &Curve2) -> Option<Vec<([f64; 2], [f64; 2])>> {
    let straight = match c {
        Curve2::Segment(_) => true,
        Curve2::Polyline(line) => line
            .vertices()
            .iter()
            .all(|v| v.bulge == 0.0 && v.start_width == 0.0 && v.end_width == 0.0),
        _ => false,
    };
    straight.then(|| {
        flatten(c)
            .windows(2)
            .filter_map(|w| Some((*w.first()?, *w.get(1)?)))
            .collect()
    })
}

/// The start, the end and the middle of a curve.
fn marks(c: &Curve2) -> Option<[[f64; 2]; 3]> {
    let points = flatten(c);
    Some([
        *points.first()?,
        *points.last()?,
        *points.get(points.len() / 2)?,
    ])
}

/// The curve of a line of the drawing that can be drawn another way.
fn drawn_line<'a>(p: &'a Primitive, link: &BackLink) -> Option<&'a Curve2> {
    let line = matches!(link.kind, PrimitiveKind::Line)
        || (link.kind == PrimitiveKind::Symbol && link.sub_key < AREA_KEY);
    match &p.shape {
        Shape::Stroke { curve, drawn: None } if line => Some(curve),
        _ => None,
    }
}

/// `p` in the look `look`; `None` when it is hidden.
fn dressed(p: &Primitive, look: &Look) -> Option<Primitive> {
    if look.hidden {
        return None;
    }
    let source = Source::Object;
    let mut out = p.clone();
    if let Some([r, g, b]) = look.color.as_deref().and_then(parse_color) {
        let value = ColorValue {
            rgba: Color::from_srgb8([r, g, b, 255]),
            source: None,
        };
        out.color = Some(Sourced { value, source });
    }
    if let Some(weight) = look.weight {
        let value = Some(weight);
        out.lineweight = Some(Sourced { value, source });
    }
    if let Some(line) = look.line() {
        let value = Some(line.id());
        out.linetype = Some(Sourced { value, source });
    }
    Some(out)
}

/// The pieces of the edge from `a` to `b` in turn, each with the look of the last stretch over it.
fn pieces<'a>(
    (a, b): ([f64; 2], [f64; 2]),
    lines: &[&'a Line],
) -> Vec<([f64; 2], [f64; 2], Option<&'a Look>)> {
    let over: Vec<((f64, f64), &Look)> = lines
        .iter()
        .filter(|l| l.middle.is_none())
        .filter_map(|l| Some((shared((a, b), (l.from, l.to))?, &l.look)))
        .collect();
    let mut cuts: Vec<f64> = over.iter().flat_map(|((s, t), _)| [*s, *t]).collect();
    cuts.extend([0.0, 1.0]);
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|x, y| (*x - *y).abs() < 1.0e-9);
    let mut out: Vec<([f64; 2], [f64; 2], Option<&Look>)> = Vec::new();
    for w in cuts.windows(2) {
        let [s, t] = *w else { continue };
        let mid = f64::midpoint(s, t);
        let look = over
            .iter()
            .rev()
            .find(|((from, to), _)| *from <= mid && mid <= *to)
            .map(|(_, look)| *look);
        // Dashes run on over a place where only another stretch ends.
        match out.last_mut() {
            Some(last) if last.2 == look => last.1 = between(a, b, t),
            _ => out.push((between(a, b, s), between(a, b, t), look)),
        }
    }
    out
}

/// Draws the lines of `result` that lie on `lines` as those say.
pub fn apply(result: &mut ViewResult, lines: &[Line]) {
    if lines.is_empty() {
        return;
    }
    let mut of: BTreeMap<ObjectId, Vec<&Line>> = BTreeMap::new();
    for line in lines {
        of.entry(line.element).or_default().push(line);
    }
    let primitives = std::mem::take(&mut result.list.primitives);
    let links = std::mem::take(&mut result.links);
    for (primitive, link) in primitives.into_iter().zip(links) {
        let mut put = |p: Primitive| {
            result.list.primitives.push(p);
            result.links.push(link.clone());
        };
        let found = of
            .get(&link.source)
            .and_then(|own| Some((own, drawn_line(&primitive, &link)?)));
        let Some((own, line)) = found else {
            put(primitive);
            continue;
        };
        let Some(edges) = edges(line) else {
            let look = marks(line).and_then(|[a, b, m]| {
                own.iter()
                    .rev()
                    .find(|l| l.middle.is_some_and(|n| near(m, n)) && l.ends_at(a, b))
            });
            match look {
                Some(l) => dressed(&primitive, &l.look).into_iter().for_each(put),
                None => put(primitive),
            }
            continue;
        };
        let cut: Vec<_> = edges.into_iter().flat_map(|e| pieces(e, own)).collect();
        if cut.iter().all(|(.., look)| look.is_none()) {
            put(primitive);
            continue;
        }
        for (a, b, look) in cut {
            let piece = look.map_or_else(|| Some(primitive.clone()), |l| dressed(&primitive, l));
            if let (Some(mut piece), Some(curve)) = (piece, curve(&[a, b], false)) {
                piece.shape = Shape::Stroke { curve, drawn: None };
                put(piece);
            }
        }
    }
}

/// The line of a drawing under a point.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    /// Where it runs, for showing it.
    pub path: Vec<[f64; 2]>,
    /// The start and the end.
    pub ends: [[f64; 2]; 2],
    /// The middle of a curve.
    pub middle: Option<[f64; 2]>,
    /// Every element that has a line there.
    pub elements: Vec<ObjectId>,
}

impl Hit {
    /// The stretches that give all of it, or only the part between two points near it, `look`.
    #[must_use]
    pub fn lines(&self, part: Option<[[f64; 2]; 2]>, look: &Look) -> Vec<Line> {
        let [a, b] = self.ends;
        let length = (b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2);
        let on = |p: [f64; 2]| {
            let t = ((p[0] - a[0]) * (b[0] - a[0]) + (p[1] - a[1]) * (b[1] - a[1])) / length;
            between(a, b, t.clamp(0.0, 1.0))
        };
        let [from, to] = match part {
            Some([p, q]) if self.middle.is_none() => [on(p), on(q)],
            _ => [a, b],
        };
        self.elements
            .iter()
            .map(|element| Line {
                element: *element,
                from,
                to,
                middle: self.middle,
                look: look.clone(),
            })
            .collect()
    }
}

/// How far `p` is from the straight line from `a` to `b`.
#[must_use]
pub fn distance(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> f64 {
    let v = [b[0] - a[0], b[1] - a[1]];
    let square = v[0] * v[0] + v[1] * v[1];
    let t = if square > 0.0 {
        (((p[0] - a[0]) * v[0] + (p[1] - a[1]) * v[1]) / square).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let on = between(a, b, t);
    (p[0] - on[0]).hypot(p[1] - on[1])
}

/// The line of `results` nearest to `at` within `aperture` meters, among those of the elements
/// that `shown` takes.
#[must_use]
pub fn pick(
    results: &[&ViewResult],
    at: [f64; 2],
    aperture: f64,
    shown: &dyn Fn(ObjectId) -> bool,
) -> Option<Hit> {
    let lines = || {
        results
            .iter()
            .flat_map(|r| r.list.primitives.iter().zip(&r.links))
            .filter_map(|(p, link)| Some((drawn_line(p, link)?, link.source)))
    };
    let mut best: Option<(f64, Hit)> = None;
    for (line, source) in lines() {
        let straight = edges(line);
        let paths = match &straight {
            Some(edges) => edges.iter().map(|(a, b)| vec![*a, *b]).collect(),
            None => vec![flatten(line)],
        };
        for path in paths {
            let near = path
                .windows(2)
                .filter_map(|w| Some(distance(*w.first()?, *w.get(1)?, at)))
                .fold(f64::INFINITY, f64::min);
            if near > aperture || best.as_ref().is_some_and(|(d, _)| *d <= near) || !shown(source) {
                continue;
            }
            let (Some(a), Some(b)) = (path.first(), path.last()) else {
                continue;
            };
            let hit = Hit {
                ends: [*a, *b],
                middle: straight
                    .is_none()
                    .then(|| marks(line))
                    .flatten()
                    .map(|m| m[2]),
                path: path.clone(),
                elements: vec![source],
            };
            best = Some((near, hit));
        }
    }
    let (_, mut hit) = best?;
    // Two elements that touch have a line each at the same place.
    for (line, source) in lines() {
        let there = match (hit.middle, edges(line)) {
            (None, Some(edges)) => edges
                .into_iter()
                .any(|e| shared((hit.ends[0], hit.ends[1]), e).is_some()),
            (Some(m), None) => marks(line).is_some_and(|[.., n]| near(m, n)),
            _ => false,
        };
        if there && !hit.elements.contains(&source) {
            hit.elements.push(source);
        }
    }
    Some(hit)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]
    use arc_base::id::Identifier as _;

    use super::*;

    fn line(from: [f64; 2], to: [f64; 2], weight: f64) -> Line {
        Line {
            element: ObjectId::from_u128(7),
            from,
            to,
            middle: None,
            look: Look {
                weight: Some(weight),
                ..Look::default()
            },
        }
    }

    #[test]
    fn an_edge_is_cut_where_stretches_lie_on_it_and_the_last_one_wins() {
        let (first, last) = (
            line([1.0, 0.0], [3.0, 0.0], 0.5),
            line([4.0, 0.0], [2.0, 0.0], 0.7),
        );
        let beside = line([0.0, 0.1], [4.0, 0.1], 1.0);
        let cut = pieces(([0.0, 0.0], [4.0, 0.0]), &[&first, &last, &beside]);
        let found: Vec<_> = cut
            .iter()
            .map(|(a, b, look)| (a[0], b[0], look.and_then(|l| l.weight)))
            .collect();
        assert_eq!(
            found,
            [
                (0.0, 1.0, None),
                (1.0, 2.0, Some(0.5)),
                (2.0, 4.0, Some(0.7))
            ]
        );
    }

    #[test]
    fn a_new_stretch_takes_the_place_of_those_it_covers() {
        let old = vec![
            line([1.0, 0.0], [2.0, 0.0], 0.5),
            line([3.0, 0.0], [5.0, 0.0], 0.5),
        ];
        let kept = over(old, vec![line([0.0, 0.0], [4.0, 0.0], 0.2)]);
        assert_eq!(kept.len(), 2);
        assert_eq!(kept.first().unwrap().to, [5.0, 0.0]);
        let back: Vec<Line> = serde_json::from_str(&text(&kept).unwrap()).unwrap();
        assert_eq!(back, kept);
    }
}
