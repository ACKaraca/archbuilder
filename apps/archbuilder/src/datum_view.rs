//! The heads and labels of grids and the names of reference planes, drawn as overlays. In a plan
//! view a grid shows on the storeys its extent reaches, as a dash-dot line with a head (a ring
//! with the label) at each end that shows one, and a reference plane as a dashed line with its
//! name; in 3D the heads stand at the top of the grid. The drawing derives each frame from the
//! records ([`archbuilder_model::datum`]); hidden objects are left out.

use arc_base::math::Point3;
use arc_doc::Snapshot;
use arc_ui::{HAlign, LabelSize, OverlayColor, ProductOverlay, VAlign};
use archbuilder_model::datum::{self, Grid, RefPlane};
use archbuilder_model::spatial;
use archbuilder_model::types::{GRID, REFERENCE_PLANE};

/// The radius of a head, in meters.
pub const HEAD: f64 = 0.45;
const PLANE: OverlayColor = OverlayColor::Muted;
/// The height of a label in its head, in meters.
const HEAD_TEXT: f64 = 0.42;
/// The least radius of a head on the screen, in pixels, that holds its label; under it the label
/// stands alone, at the size of the interface.
const HEAD_PX: f64 = 8.0;
const SEGMENTS: usize = 24;
const MAX_DATUMS: usize = 2_000;

fn path(points: Vec<Point3>, dashed: bool, color: OverlayColor) -> ProductOverlay {
    ProductOverlay::Path { points, dashed }.colored(color)
}

/// A ring of radius [`HEAD`] around `center` at height `z`.
fn ring(center: [f64; 2], z: f64) -> Vec<Point3> {
    (0..=SEGMENTS)
        .map(|k| {
            #[expect(clippy::cast_precision_loss, reason = "a small count")]
            let a = std::f64::consts::TAU * k as f64 / SEGMENTS as f64;
            Point3::new(center[0] + HEAD * a.cos(), center[1] + HEAD * a.sin(), z)
        })
        .collect()
}

/// The label of a grid in its head at `at`, turned by `turn` in plan; a head without room for it
/// (`roomy` false) has the label alone, on a plate.
pub(crate) fn head_label(at: Point3, text: String, turn: f64, roomy: bool) -> ProductOverlay {
    ProductOverlay::AnchoredLabel {
        at,
        text,
        horizontal: HAlign::Center,
        vertical: VAlign::Middle,
        rotation: turn,
        size: if roomy {
            LabelSize::World(HEAD_TEXT)
        } else {
            LabelSize::Points(11.0)
        },
        plate: !roomy,
    }
    .colored(OverlayColor::Datum)
}

/// The outer points of the grid heads a plan at `level` shows, with the view's `overrides`.
pub(crate) fn heads(
    snapshot: &Snapshot,
    level: f64,
    overrides: &[archbuilder_model::view::DatumView],
) -> Vec<[f64; 2]> {
    spatial::objects(snapshot, GRID)
        .iter()
        .take(MAX_DATUMS)
        .filter(|o| datum::shows_at(snapshot, o, level))
        .filter_map(|o| {
            let over = overrides.iter().find(|d| d.datum == o.id);
            Grid::from_values(&o.values)?.in_view(over)
        })
        .flat_map(|g| {
            [
                (g.head_start, g.start, g.toward_start),
                (g.head_end, g.end, g.toward_end),
            ]
        })
        .map(|(on, end, dir)| {
            let reach = if on { 2.0 * HEAD } else { 0.0 };
            [end[0] + dir[0] * reach, end[1] + dir[1] * reach]
        })
        .collect()
}

/// The overlays of the datums of `snapshot`. `plan` is the view's storey and whether it is a plan
/// view; `hidden` says what is hidden; `overrides` are the grid extents and heads the plan view
/// sets itself.
#[must_use]
pub fn overlays(
    snapshot: &Snapshot,
    plan: Option<f64>,
    overrides: &[archbuilder_model::view::DatumView],
    hidden: &dyn Fn(arc_base::ObjectId) -> bool,
) -> Vec<ProductOverlay> {
    let mut out = Vec::new();
    let ppu = plan
        .and_then(|_| crate::room_view::shared().view())
        .map(|v| v.ppu);
    for object in spatial::objects(snapshot, GRID).iter().take(MAX_DATUMS) {
        let Some(g) = Grid::from_values(&object.values) else {
            continue;
        };
        if hidden(object.id) || plan.is_some_and(|level| !datum::shows_at(snapshot, object, level))
        {
            continue;
        }
        let (_, top) = datum::grid_extent(snapshot, object);
        let z = plan.map_or(top, |level| level + 3.05);
        // Only a plan view has its own extent and heads; the 3D view shows the grid whole.
        let over = plan.and_then(|_| overrides.iter().find(|d| d.datum == object.id));
        let Some(shown) = g.in_view(over) else {
            continue;
        };
        if plan.is_some() {
            out.push(path(
                shown
                    .line
                    .iter()
                    .map(|p| Point3::new(p[0], p[1], z))
                    .collect(),
                true,
                OverlayColor::Datum,
            ));
        }
        for (on, end, dir) in [
            (shown.head_start, shown.start, shown.toward_start),
            (shown.head_end, shown.end, shown.toward_end),
        ] {
            if !on {
                continue;
            }
            let center = [end[0] + dir[0] * HEAD, end[1] + dir[1] * HEAD];
            let at = Point3::new(center[0], center[1], z);
            let roomy = ppu.is_none_or(|p| HEAD * p >= HEAD_PX);
            if roomy {
                out.push(path(ring(center, z), false, OverlayColor::Datum));
            }
            out.push(head_label(at, g.label.clone(), 0.0, roomy));
        }
    }
    if let Some(level) = plan {
        for object in spatial::objects(snapshot, REFERENCE_PLANE)
            .iter()
            .take(MAX_DATUMS)
        {
            let Some(r) = RefPlane::from_values(&object.values) else {
                continue;
            };
            if hidden(object.id) {
                continue;
            }
            let z = level + 3.05;
            let line = r.line();
            out.push(path(
                line.iter().map(|p| Point3::new(p[0], p[1], z)).collect(),
                true,
                PLANE,
            ));
            out.push(
                ProductOverlay::Label {
                    at: Point3::new(r.start[0], r.start[1], z),
                    text: r.name,
                }
                .colored(PLANE),
            );
        }
    }
    out
}
