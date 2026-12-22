//! Drops what a 2D drawing cannot show, once for every output (window, PDF, DXF): segments
//! shorter than the paper resolves, repeated segments, and the pieces of one line, which are
//! joined. Only lines of the same look and the same kind of element are joined.

use std::collections::BTreeMap;

use arc_base::math::Point2;
use arc_doc::Snapshot;
use arc_draft::clip::Piece;
use arc_draft::display::{Primitive, Shape};
use arc_geom::{Curve2, Segment2};

use crate::spatial;

/// The shortest line that prints, in paper meters (0.1 mm).
const SHORTEST: f64 = 1.0e-4;
/// How far apart two lines or line ends may lie and still be one on paper, in paper meters.
const SAME: f64 = 2.0e-5;

/// A segment on its line: the positions along it and the points they stand for.
struct Span {
    at: [f64; 2],
    ends: [Point2; 2],
    index: usize,
}

/// The straight segment `curve` is, when it is one.
fn straight(curve: &Curve2) -> Option<[Point2; 2]> {
    match curve {
        Curve2::Segment(s) => Some([s.start(), s.end()]),
        Curve2::Polyline(line) => match line.vertices() {
            [a, b] if a.bulge == 0.0 && a.start_width == 0.0 && a.end_width == 0.0 => {
                Some([a.point, b.point])
            }
            _ => None,
        },
        _ => None,
    }
}

/// The segments a primitive draws; `None` for one that draws anything else.
fn segments(p: &Primitive) -> Option<Vec<[Point2; 2]>> {
    let Shape::Stroke { curve, drawn } = &p.shape else {
        return None;
    };
    match drawn {
        None => straight(curve).map(|s| vec![s]),
        Some(pieces) => pieces
            .iter()
            .map(|piece| match piece {
                Piece::Curve(curve) => straight(curve),
                Piece::Point(_) => None,
            })
            .collect(),
    }
}

/// Files the segment `ends` under the line it lies on.
fn add(
    groups: &mut BTreeMap<(String, i64, i64), Vec<Span>>,
    look: &str,
    ends: [Point2; 2],
    index: usize,
    same: f64,
) {
    let d = ends[1] - ends[0];
    let length = d.norm();
    if length <= 0.0 || !length.is_finite() {
        return;
    }
    let mut u = d / length;
    if u.x < -1.0e-9 || (u.x.abs() <= 1.0e-9 && u.y < 0.0) {
        u = -u;
    }
    let offset = u.x * ends[0].y - u.y * ends[0].x;
    let along = ends.map(|e| u.dot(&e.coords));
    let (at, ends) = if along[0] <= along[1] {
        (along, ends)
    } else {
        ([along[1], along[0]], [ends[1], ends[0]])
    };
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a key; coordinates are far inside the range"
    )]
    let key = (
        look.to_owned(),
        (u.y.atan2(u.x) * 1.0e4).round() as i64,
        (offset / same).round() as i64,
    );
    groups
        .entry(key)
        .or_default()
        .push(Span { at, ends, index });
}

/// Tidies the segments of `primitives`, drawn at 1:`scale`; everything else stays.
pub(crate) fn lines(snapshot: &Snapshot, primitives: &mut Vec<Primitive>, scale: f64) {
    let (shortest, same) = (SHORTEST * scale, SAME * scale);
    let mut groups: BTreeMap<(String, i64, i64), Vec<Span>> = BTreeMap::new();
    // What is not a segment stays as it is.
    let mut keep = vec![true; primitives.len()];
    for (index, p) in primitives.iter().enumerate() {
        let Some(found) = segments(p) else {
            continue;
        };
        keep[index] = false;
        let look = format!(
            "{:?}{:?}{:?}{:?}{}{}",
            spatial::type_of(snapshot, p.source),
            p.color.as_ref().map(|c| &c.value),
            p.linetype.as_ref().map(|c| &c.value),
            p.lineweight.as_ref().map(|c| &c.value),
            p.continuous,
            p.draw_order,
        );
        for ends in found {
            add(&mut groups, &look, ends, index, same);
        }
    }
    let mut joined: BTreeMap<usize, Vec<Segment2>> = BTreeMap::new();
    for mut spans in groups.into_values() {
        spans.sort_by(|a, b| a.at[0].total_cmp(&b.at[0]).then(a.index.cmp(&b.index)));
        let mut spans = spans.into_iter();
        let Some(mut run) = spans.next() else {
            continue;
        };
        let mut emit = |run: &Span| {
            if run.at[1] - run.at[0] >= shortest
                && let Ok(segment) = Segment2::new(run.ends[0], run.ends[1])
            {
                joined.entry(run.index).or_default().push(segment);
            }
        };
        for next in spans {
            if next.at[0] <= run.at[1] + same {
                if next.at[1] > run.at[1] {
                    run.at[1] = next.at[1];
                    run.ends[1] = next.ends[1];
                }
            } else {
                emit(&run);
                run = next;
            }
        }
        emit(&run);
    }
    let mut out = Vec::with_capacity(primitives.len());
    for (index, p) in primitives.drain(..).enumerate() {
        if keep.get(index).copied().unwrap_or(true) {
            out.push(p);
            continue;
        }
        for segment in joined.remove(&index).unwrap_or_default() {
            let mut one = p.clone();
            one.shape = Shape::Stroke {
                curve: Curve2::Segment(segment),
                drawn: None,
            };
            out.push(one);
        }
    }
    *primitives = out;
}
