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
use crate::model_view::ModelView;
use crate::types::{self, level};
use crate::units::{UnitKind, UnitSettings};
use crate::{datum, spatial};

/// How far a level line reaches past the sides of the drawing, in millimeters on paper.
const OVERHANG: f64 = 6.0;
/// The size of the head triangle and the text height, in millimeters on paper.
const TRIANGLE: f64 = 3.0;
const TEXT: f64 = 2.5;
/// The radius of a grid bubble, in millimeters on paper.
const BUBBLE: f64 = 4.0;
/// The lineweight of datum lines, in millimeters.
const LINEWEIGHT: f64 = 0.13;
const SEGMENTS: usize = 24;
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
        // Like the primitives of a view's own drawing, a screen color: white prints as black.
        arc_base::Color::WHITE,
        LINEWEIGHT,
    ))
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
    let Some((a, b)) = settings.line else {
        return out;
    };
    let width = settings.width();
    let building = view.header.owner;
    if width <= 0.0 {
        return out;
    }
    let m = settings.scale / 1000.0;
    let (x0, x1) = drawn.map_or((0.0, width), |(lo, hi)| (lo[0].min(0.0), hi[0].max(width)));
    let (tri, height) = (TRIANGLE * m, TEXT * m);
    let end = x1 + OVERHANG * m;
    let levels: Vec<_> = building
        .map(|b| spatial::levels(snapshot, b))
        .unwrap_or_default()
        .into_iter()
        .take(MAX_DATUMS)
        .collect();
    let mut top = f64::NEG_INFINITY;
    for l in &levels {
        let z = types::meters(&l.values, level::ELEVATION).unwrap_or(0.0);
        top = top.max(z);
        let name = types::text(&l.values, level::NAME).unwrap_or_default();
        // shortcut: the text's length is estimated (0.6 of its height a character, the elevation
        // as 9 characters) so the line can underline it; measure it when fonts reach the model.
        let reach = (name.chars().count() + 11) as f64 * 0.6 * height;
        let head = [end, z];
        let triangle = [head, [end - 0.6 * tri, z + tri], [end + 0.6 * tri, z + tri]];
        out.primitives.extend(stroke(
            l.id,
            &[[x0 - OVERHANG * m, z], [end + 0.6 * tri + reach, z]],
            false,
        ));
        out.primitives.extend(stroke(l.id, &triangle, true));
        out.texts.push(DatumText {
            source: l.id,
            at: [end + 0.6 * tri + m, z + 0.8 * m],
            height,
            name: name.to_owned(),
            elevation: Some(z),
            centered: false,
        });
    }
    let Some(building) = building else {
        return out;
    };
    let radius = BUBBLE * m;
    for object in datum::grids(snapshot, building).iter().take(MAX_DATUMS) {
        let Some(grid) = datum::Grid::from_values(&object.values) else {
            continue;
        };
        let Some(x) = grid
            .polyline()
            .windows(2)
            .find_map(|w| crossing(a, b, *w.first()?, *w.get(1)?))
        else {
            continue;
        };
        let (low, high) = datum::grid_extent(snapshot, object);
        let (low, high) = (low - m, high.max(top) + 2.0 * m);
        out.primitives
            .extend(stroke(object.id, &[[x, low], [x, high]], false));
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
        });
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
        };
        let unit = crate::units::LengthUnit::default();
        assert_eq!(head(3.0).text(unit, '.'), "Floor 1  +3.000");
        assert_eq!(head(0.0).text(unit, ','), "Floor 1  \u{b1}0,000");
        assert_eq!(head(-1.5).text(unit, '.'), "Floor 1  -1.500");
    }
}
