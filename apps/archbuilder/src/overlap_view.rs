//! The hatch of bodies that share space without being joined, on screen only
//! (`docs/product/editing-behavior.md`, section 7): for each overlap that is still to be
//! answered, the outline of the shared space in plan and thin lines across it. A pair that was
//! left apart on purpose has none. These are overlays of the viewport: a sheet, a PDF and a DXF
//! never have them.

use arc_base::ObjectId;
use arc_base::math::Point3;
use arc_doc::Snapshot;
use arc_ui::ProductOverlay;
use archbuilder_model::bodies;

/// The distance between two lines of the hatch, in meters.
const SPACING: f64 = 0.05;
/// The most lines of all hatches together; past it the overlaps keep their outlines only.
const MAX_LINES: usize = 4_000;
/// The least distance between two lines on screen, in pixels: closer they run together into a
/// solid band over the drawing.
const MIN_GAP: f64 = 6.0;

type P = [f64; 2];

/// The stretches of the line `y = x + offset` inside the closed outline `outline`, as pairs of
/// points (the even-odd rule, so a dented outline is hatched only inside).
fn across(outline: &[P], offset: f64) -> Vec<(P, P)> {
    // The line in the form p = (t, t + offset); a crossing with an edge is where the edge
    // changes sides of it.
    let side = |p: &P| p[1] - p[0] - offset;
    let mut at: Vec<f64> = Vec::new();
    for k in 0..outline.len() {
        let (a, b) = (&outline[k], &outline[(k + 1) % outline.len()]);
        let (sa, sb) = (side(a), side(b));
        if (sa > 0.0) != (sb > 0.0) {
            let t = sa / (sa - sb);
            at.push(a[0] + (b[0] - a[0]) * t);
        }
    }
    at.sort_by(f64::total_cmp);
    at.chunks_exact(2)
        .map(|x| ([x[0], x[0] + offset], [x[1], x[1] + offset]))
        .collect()
}

/// The hatch of one overlap: its two bodies, and the outline of the shared space at its top
/// with the lines across it.
#[derive(Debug, Clone)]
pub struct Hatch {
    /// The two bodies.
    pub bodies: [ObjectId; 2],
    /// The overlays.
    pub overlays: Vec<ProductOverlay>,
}

/// The hatches of the overlaps of `snapshot` that are still to be answered, one for each pair.
/// A view shows the hatch of a pair only when it shows both bodies ([`shown`]).
#[must_use]
pub fn hatches(snapshot: &Snapshot) -> Vec<Hatch> {
    let mut all = Vec::new();
    let mut lines = 0;
    // By the prisms around the bodies: no layer of a wall is derived on the interface thread.
    let marks = bodies::marks(snapshot);
    for overlap in marks.iter().filter(|o| !o.left) {
        let mut out = Vec::new();
        let z = overlap.z.1;
        let point = |p: &P| Point3::new(p[0], p[1], z);
        for outline in &overlap.plan {
            let mut ring: Vec<Point3> = outline.iter().map(point).collect();
            ring.extend(ring.first().copied());
            out.push(ProductOverlay::Path {
                points: ring,
                dashed: false,
            });
            let offsets = outline.iter().map(|p| p[1] - p[0]);
            let (low, high) = offsets.fold((f64::MAX, f64::MIN), |(l, h), o| (l.min(o), h.max(o)));
            let mut offset = (low / SPACING).ceil() * SPACING;
            while offset < high && lines < MAX_LINES {
                for (a, b) in across(outline, offset) {
                    out.push(ProductOverlay::Path {
                        points: vec![point(&a), point(&b)],
                        dashed: false,
                    });
                    lines += 1;
                }
                offset += SPACING;
            }
        }
        all.push(Hatch {
            bodies: [overlap.first, overlap.second],
            overlays: out,
        });
    }
    all
}

/// The overlays of the hatches whose two bodies the view shows: a body that is hidden in the
/// view, by its filter, its phase, its category or for the moment, or that the plan does not
/// draw (another storey, outside the crop), has no hatch there.
#[must_use]
pub fn shown(hatches: &[Hatch], shows: &dyn Fn(ObjectId) -> bool) -> Vec<ProductOverlay> {
    hatches
        .iter()
        .filter(|h| h.bodies.iter().all(|id| shows(*id)))
        .flat_map(|h| h.overlays.iter().cloned())
        .collect()
}

/// The part of `overlays` to draw at `ppu` pixels per meter: the outlines alone where the lines
/// across them would run together.
pub fn at_scale(overlays: &[ProductOverlay], ppu: f64) -> impl Iterator<Item = &ProductOverlay> {
    let lines = SPACING * std::f64::consts::FRAC_1_SQRT_2 * ppu >= MIN_GAP;
    overlays.iter().filter(move |o| {
        lines || !matches!(o, ProductOverlay::Path { points, .. } if points.len() == 2)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_that_would_run_together_are_left_out() {
        let path = |n: usize| ProductOverlay::Path {
            points: vec![Point3::new(0.0, 0.0, 0.0); n],
            dashed: false,
        };
        let hatch = [path(5), path(2), path(2)];
        assert_eq!(at_scale(&hatch, 50.0).count(), 1);
        assert_eq!(at_scale(&hatch, 400.0).count(), 3);
    }

    #[test]
    fn the_lines_of_a_hatch_lie_inside_the_outline() {
        // A square of 0.4 m: the diagonal through its middle crosses it from corner to corner.
        let square = [[0.0, 0.0], [0.4, 0.0], [0.4, 0.4], [0.0, 0.4]];
        assert_eq!(across(&square, 0.0), [([0.0, 0.0], [0.4, 0.4])]);
        assert!(across(&square, 1.0).is_empty());
        // An L: a line across the dent is drawn in two stretches.
        let dented = [
            [0.0, 0.0],
            [3.0, 0.0],
            [3.0, 1.0],
            [1.0, 1.0],
            [1.0, 3.0],
            [0.0, 3.0],
        ];
        let stretches = across(&dented, 0.5);
        assert_eq!(stretches.len(), 1);
        assert_eq!(across(&dented, -1.5).len(), 1);
        assert_eq!(across(&dented, 0.0).len(), 1);
    }
}
