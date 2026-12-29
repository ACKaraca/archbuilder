//! The datums of a section or elevation drawing (AB-DATUM-007, AB-DATUM-010, AB-VIEW-002,
//! AB-VIEW-003): each level of the view's building as a thin line across the view with a head
//! (a small triangle and the label `name  elevation`) at its right end, and each grid the view's
//! line crosses as an upright line with a bubble and its label above the highest level.
//!
//! The lines are primitives of the view's own coordinates (x along the line, y the elevation, in
//! meters); the labels are [`DatumText`]s, because the unit and the decimal separator that write
//! the elevation belong to the consumer. Sizes are millimeters on paper times the view's scale.

use arc_base::math::Point2;
use arc_base::{Dimension, ObjectId, Quantity};
use arc_doc::Snapshot;
use arc_draft::display::{Primitive, Shape};
use arc_geom::{Curve2, Polyline2, PolylineVertex};

use crate::annotation::primitive;
use crate::crop::Crop;
use crate::model_view::ModelView;
use crate::types::{self, level};
use crate::units::{UnitKind, UnitSettings};
use crate::view::PlanView;
use crate::{datum, spatial};

/// How far a level line reaches past the sides of the drawing, in millimeters on paper.
const OVERHANG: f64 = 6.0;
/// How far the end of a view line may move the marks of the levels from the drawing.
const FAR: f64 = 12.0;
/// The size of the head triangle and the text height, in millimeters on paper.
const TRIANGLE: f64 = 3.0;
const TEXT: f64 = 2.5;
/// The radius of a grid bubble, in millimeters on paper.
const BUBBLE: f64 = 4.0;
/// The lineweight of datum lines, in millimeters.
const LINEWEIGHT: f64 = 0.13;
const SEGMENTS: usize = 24;
/// The dash-dot pattern of a grid line, in millimeters on paper: dash, gap, dot, gap.
// shortcut: the dashes are separate strokes (arc-draft linetypes need a linetype record per
// document); use a linetype record when sections are drawn from the document's own styles.
const DASH_DOT: [f64; 4] = [6.0, 1.5, 0.5, 1.5];
const MAX_DATUMS: usize = 1_000;

/// A text of a datum: where it is, how big and what it says.
#[derive(Debug, Clone, PartialEq)]
pub struct DatumText {
    /// The level or grid record the text belongs to.
    pub source: ObjectId,
    /// The anchor, in the view's coordinates in meters.
    pub at: [f64; 2],
    /// The text height in meters of the view.
    pub height: f64,
    /// The name of the level or the label of the grid.
    pub name: String,
    /// The elevation of a level in meters; `None` for a grid label.
    pub elevation: Option<f64>,
    /// Whether `at` is the center of the text (a grid label) rather than its baseline start (a
    /// level head).
    pub centered: bool,
    /// Whether the text ends at `at` (the head at the left end of a level line) rather than
    /// starting there.
    pub right: bool,
    /// The turn of the text about `at`, in radians.
    pub rotation: f64,
    /// Whether it steps back: printed and shown gray (a room name on a services plan).
    pub muted: bool,
}

impl DatumText {
    /// The text in the project's `unit` with `separator` as decimal separator: a level reads
    /// `Floor 1  +3.000` ([`level_text`]), a grid its label.
    #[must_use]
    pub fn text(&self, unit: impl Into<UnitSettings>, separator: char) -> String {
        self.elevation.map_or_else(
            || self.name.clone(),
            |z| level_text(&self.name, z, unit, separator),
        )
    }
}

/// The head text of the level `name` at `z` meters: `Floor 1  +3.000`, with the project's unit,
/// every decimal kept and no unit symbol, `\u{b1}` for zero.
#[must_use]
pub fn level_text(name: &str, z: f64, unit: impl Into<UnitSettings>, separator: char) -> String {
    let sign = if z > 1e-9 {
        "+"
    } else if z < -1e-9 {
        ""
    } else {
        "\u{b1}"
    };
    let value = unit
        .into()
        .format(UnitKind::Length)
        .map(|mut f| {
            f.trailing_zeros = true;
            f.show_symbol = false;
            f
        })
        .and_then(|f| {
            f.format(Quantity::new(z, Dimension::LENGTH), separator)
                .ok()
        })
        .unwrap_or_default();
    if name.is_empty() {
        return format!("{sign}{value}");
    }
    format!("{name}  {sign}{value}")
}

/// The datums of one drawing.
#[derive(Debug, Default)]
pub struct Datums {
    /// The lines, triangles and bubbles.
    pub primitives: Vec<Primitive>,
    /// The level heads and grid labels.
    pub texts: Vec<DatumText>,
}

/// Where along the line `a`–`b` (as a length from `a`) the segment `p`–`q` crosses it; `None`
/// when it does not cross within both.
#[must_use]
pub fn crossing(a: [f64; 2], b: [f64; 2], p: [f64; 2], q: [f64; 2]) -> Option<f64> {
    let d = [b[0] - a[0], b[1] - a[1]];
    let e = [q[0] - p[0], q[1] - p[1]];
    let den = d[0] * e[1] - d[1] * e[0];
    if den.abs() < 1e-12 {
        return None;
    }
    let w = [p[0] - a[0], p[1] - a[1]];
    let t = (w[0] * e[1] - w[1] * e[0]) / den;
    let u = (w[0] * d[1] - w[1] * d[0]) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then(|| t * d[0].hypot(d[1]))
}

fn stroke(source: ObjectId, points: &[[f64; 2]], closed: bool) -> Option<Primitive> {
    let vertices = points
        .iter()
        .map(|p| PolylineVertex::new(Point2::new(p[0], p[1]), 0.0))
        .collect();
    let curve = Curve2::Polyline(Polyline2::new(vertices, closed).ok()?);
    Some(primitive(
        source,
        Shape::Stroke { curve, drawn: None },
        0,
        // A screen color, whose lightness is turned over on paper: a mid gray, so that a datum
        // stays behind the lines of the building.
        arc_base::Color::new(0.55, 0.55, 0.55, 1.0),
        LINEWEIGHT,
    ))
}

/// The strokes of the dash-dot line from `a` to `b` with the pattern scaled by `m` (meters per
/// millimeter on paper); the line is cut short at `b`.
fn dash_dot(source: ObjectId, a: [f64; 2], b: [f64; 2], m: f64) -> Vec<Primitive> {
    let length = (b[0] - a[0]).hypot(b[1] - a[1]);
    let mut out = Vec::new();
    if length <= 0.0 || m <= 0.0 {
        return out;
    }
    let at = |s: f64| {
        [
            a[0] + (b[0] - a[0]) * s / length,
            a[1] + (b[1] - a[1]) * s / length,
        ]
    };
    let (mut s, mut k) = (0.0, 0);
    while s < length && out.len() < MAX_DATUMS {
        let piece = DASH_DOT[k % 4] * m;
        if k % 2 == 0 {
            out.extend(stroke(source, &[at(s), at((s + piece).min(length))], false));
        }
        s += piece;
        k += 1;
    }
    out
}

/// The stretches of the cut of `settings` in plan: where each starts along the line, and its ends.
fn cuts(settings: &ModelView) -> Vec<(f64, [f64; 2], [f64; 2])> {
    let path = settings.path();
    settings
        .stretches()
        .iter()
        .zip(path.chunks_exact(2))
        .filter_map(|((from, _, _), ends)| Some((*from, *ends.first()?, *ends.get(1)?)))
        .collect()
}

/// The levels of `building` a section or elevation draws: a cropped one has those inside its crop.
fn levels_shown(
    snapshot: &Snapshot,
    building: Option<ObjectId>,
    settings: &ModelView,
) -> Vec<std::sync::Arc<arc_doc::Object>> {
    building
        .map(|b| spatial::levels(snapshot, b))
        .unwrap_or_default()
        .into_iter()
        .filter(|l| {
            let z = types::meters(&l.values, level::ELEVATION).unwrap_or(0.0);
            !settings.crop
                || (settings.bottom.is_none_or(|b| z >= b - 1.0e-6)
                    && settings.top.is_none_or(|t| z <= t + 1.0e-6))
        })
        .take(MAX_DATUMS)
        .collect()
}

/// The frames and names of the callouts of `view`; `m` is a millimeter on paper.
fn callout_marks(snapshot: &Snapshot, view: ObjectId, (m, height): (f64, f64), out: &mut Datums) {
    for (object, [low, high]) in crate::model_view::callouts(snapshot, view) {
        let corners = [low, [high[0], low[1]], high, [low[0], high[1]], low];
        for side in corners.windows(2) {
            if let [a, b] = side {
                out.primitives.extend(dash_dot(object.id, *a, *b, m));
            }
        }
        out.texts.push(DatumText {
            source: object.id,
            at: [low[0], high[1] + 0.8 * m],
            height,
            name: crate::sheet::reference_label(snapshot, object.id)
                .or_else(|| types::text(&object.values, 0).map(str::to_owned))
                .unwrap_or_default(),
            elevation: None,
            centered: false,
            right: false,
            rotation: 0.0,
            muted: false,
        });
    }
}

/// The datums of the section or elevation record `view` with settings `settings`. `drawn` is the
/// box of what the view already draws (min, max), so the level lines cover all of it; `None` for
/// an empty drawing, which draws the span of the view's line.
#[must_use]
pub fn datums(
    snapshot: &Snapshot,
    view: &arc_doc::Object,
    settings: &ModelView,
    drawn: Option<([f64; 2], [f64; 2])>,
) -> Datums {
    let mut out = Datums::default();
    let width = settings.width();
    let building = view.header.owner;
    if width <= 0.0 {
        return out;
    }
    let m = settings.scale / 1000.0;
    let (x0, x1) = drawn.map_or((0.0, width), |(lo, hi)| {
        // Across the view, and never far from what it shows.
        let far = FAR * m;
        (
            lo[0].min(0.0).max(lo[0] - far),
            hi[0].max(width).min(hi[0] + far),
        )
    });
    let (tri, height) = (TRIANGLE * m, TEXT * m);
    let (start, end) = (x0 - OVERHANG * m, x1 + OVERHANG * m);
    let levels = levels_shown(snapshot, building, settings);
    // The bubbles stand above the roof.
    let mut top = drawn.map_or(f64::NEG_INFINITY, |(_, hi)| hi[1]);
    for l in &levels {
        let z = types::meters(&l.values, level::ELEVATION).unwrap_or(0.0);
        top = top.max(z);
        let name = types::text(&l.values, level::NAME).unwrap_or_default();
        // shortcut: the text's length is estimated (0.6 of its height a character, the elevation
        // as 9 characters) so the line can underline it; measure it when fonts reach the model.
        let reach = (name.chars().count() + 11) as f64 * 0.6 * height;
        let head = |x: f64, sign: f64| {
            [
                [x, z],
                [x - sign * 0.6 * tri, z + tri],
                [x + sign * 0.6 * tri, z + tri],
            ]
        };
        out.primitives.extend(stroke(
            l.id,
            &[[start - 0.6 * tri - reach, z], [end + 0.6 * tri + reach, z]],
            false,
        ));
        out.primitives.extend(stroke(l.id, &head(end, 1.0), true));
        out.primitives.extend(stroke(l.id, &head(start, 1.0), true));
        // The same text at both ends: it starts right of the head at the right end and ends left
        // of the head at the left end.
        for (x, right) in [(end + 0.6 * tri + m, false), (start - 0.6 * tri - m, true)] {
            out.texts.push(DatumText {
                source: l.id,
                at: [x, z + 0.8 * m],
                height,
                name: name.to_owned(),
                elevation: Some(z),
                centered: false,
                right,
                rotation: 0.0,
                muted: false,
            });
        }
    }
    callout_marks(snapshot, view.id, (m, height), &mut out);
    let Some(building) = building else {
        return out;
    };
    let radius = BUBBLE * m;
    let stretches = cuts(settings);
    for object in datum::grids(snapshot, building).iter().take(MAX_DATUMS) {
        let Some(grid) = datum::Grid::from_values(&object.values)
            .filter(|_| !settings.hidden.contains(&object.id))
        else {
            continue;
        };
        let line = grid.polyline();
        // Where the grid crosses a stretch of the cut.
        let Some(x) = stretches.iter().find_map(|(from, a, b)| {
            line.windows(2)
                .find_map(|w| crossing(*a, *b, *w.first()?, *w.get(1)?))
                .map(|x| from + x)
        }) else {
            continue;
        };
        let (low, high) = datum::grid_extent(snapshot, object);
        // A view of a part of the height shows that part of the grid.
        let low = settings.bottom.map_or(low, |b| low.max(b));
        let high = settings.top.map_or(high, |t| high.min(t)).max(top);
        let (low, high) = (low - m, high + 2.0 * m);
        out.primitives
            .extend(dash_dot(object.id, [x, low], [x, high], m));
        let center = [x, high + radius];
        let ring: Vec<[f64; 2]> = (0..SEGMENTS)
            .map(|k| {
                let t = std::f64::consts::TAU * k as f64 / SEGMENTS as f64;
                [center[0] + radius * t.cos(), center[1] + radius * t.sin()]
            })
            .collect();
        out.primitives.extend(stroke(object.id, &ring, true));
        out.texts.push(DatumText {
            source: object.id,
            at: center,
            height,
            name: grid.label.clone(),
            elevation: None,
            centered: true,
            right: false,
            rotation: 0.0,
            muted: false,
        });
    }
    out
}

/// The part of the segment from `a` to `b` inside `crop`, and whether each end was cut off.
pub(crate) fn clipped(
    a: [f64; 2],
    b: [f64; 2],
    crop: &Crop,
) -> Option<([f64; 2], [f64; 2], bool, bool)> {
    let d = [b[0] - a[0], b[1] - a[1]];
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for axis in 0..2 {
        for (p, q) in [
            (-d[axis], a[axis] - crop.min[axis]),
            (d[axis], crop.max[axis] - a[axis]),
        ] {
            if p.abs() < 1e-12 {
                if q < 0.0 {
                    return None;
                }
            } else if p < 0.0 {
                t0 = t0.max(q / p);
            } else {
                t1 = t1.min(q / p);
            }
        }
    }
    let at = |t: f64| [a[0] + d[0] * t, a[1] + d[1] * t];
    (t0 < t1).then(|| (at(t0), at(t1), t0 > 0.0, t1 < 1.0))
}

/// The grids of the plan view record `view` of a storey at `level`: each grid that reaches the
/// level as a dash-dot line with its bubbles and labels, with the view's own extents and heads,
/// cut at its crop.
#[must_use]
pub fn plan_grids(
    snapshot: &Snapshot,
    view: &arc_doc::Object,
    settings: &PlanView,
    level: f64,
) -> Datums {
    let mut out = Datums::default();
    let building = view
        .header
        .owner
        .and_then(|s| spatial::get(snapshot, s))
        .and_then(|s| s.header.owner);
    let Some(building) = building.filter(|_| !crate::crop::is_drafting(snapshot, view.id)) else {
        return out;
    };
    let crop = crate::crop::of(&view.values);
    let m = settings.scale / 1000.0;
    let (radius, height) = (BUBBLE * m, TEXT * m);
    for object in datum::grids(snapshot, building).iter().take(MAX_DATUMS) {
        if settings.hidden.contains(&object.id) || !datum::shows_at(snapshot, object, level) {
            continue;
        }
        let Some(grid) = datum::Grid::from_values(&object.values) else {
            continue;
        };
        let over = settings.datum_views.iter().find(|d| d.datum == object.id);
        let Some(shown) = grid.in_view(over) else {
            continue;
        };
        // The first and last points drawn, each with the direction that leaves the line there.
        let mut ends: [Option<([f64; 2], [f64; 2])>; 2] = [None, None];
        for w in shown.line.windows(2) {
            let (Some(&a), Some(&b)) = (w.first(), w.get(1)) else {
                continue;
            };
            let part = match &crop {
                Some(crop) => clipped(a, b, crop),
                None => Some((a, b, false, false)),
            };
            let Some((p, q, _, _)) = part else {
                continue;
            };
            out.primitives.extend(dash_dot(object.id, p, q, m));
            let length = (q[0] - p[0]).hypot(q[1] - p[1]);
            if length > 0.0 {
                let u = [(q[0] - p[0]) / length, (q[1] - p[1]) / length];
                ends[0].get_or_insert((p, [-u[0], -u[1]]));
                ends[1] = Some((q, u));
            }
        }
        for (on, end) in [shown.head_start, shown.head_end].into_iter().zip(ends) {
            let Some((at, outward)) = end.filter(|_| on) else {
                continue;
            };
            let center = [at[0] + outward[0] * radius, at[1] + outward[1] * radius];
            let ring: Vec<[f64; 2]> = (0..SEGMENTS)
                .map(|k| {
                    let t = std::f64::consts::TAU * k as f64 / SEGMENTS as f64;
                    [center[0] + radius * t.cos(), center[1] + radius * t.sin()]
                })
                .collect();
            out.primitives.extend(stroke(object.id, &ring, true));
            out.texts.push(DatumText {
                source: object.id,
                at: center,
                height,
                name: grid.label.clone(),
                elevation: None,
                centered: true,
                right: false,
                rotation: 0.0,
                muted: false,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use arc_base::id::Identifier;

    use super::*;

    #[test]
    fn a_grid_is_found_where_it_crosses_the_view_line() {
        // A line along x from 0 to 10 is crossed by a north-south grid at x = 4.
        let x = crossing([0.0, 0.0], [10.0, 0.0], [4.0, -5.0], [4.0, 5.0]);
        assert!(x.is_some_and(|x| (x - 4.0).abs() < 1e-12));
        assert!(crossing([0.0, 0.0], [10.0, 0.0], [12.0, -5.0], [12.0, 5.0]).is_none());
        assert!(crossing([0.0, 0.0], [10.0, 0.0], [0.0, 1.0], [10.0, 1.0]).is_none());
    }

    #[test]
    fn a_level_reads_with_its_sign_and_every_decimal() {
        let head = |z| DatumText {
            source: ObjectId::from_u128(1),
            at: [0.0, 0.0],
            height: 0.1,
            name: "Floor 1".to_owned(),
            elevation: Some(z),
            centered: false,
            right: false,
            rotation: 0.0,
            muted: false,
        };
        let unit = crate::units::LengthUnit::default();
        assert_eq!(head(3.0).text(unit, '.'), "Floor 1  +3.000");
        assert_eq!(head(0.0).text(unit, ','), "Floor 1  \u{b1}0,000");
        assert_eq!(head(-1.5).text(unit, '.'), "Floor 1  -1.500");
    }
}
