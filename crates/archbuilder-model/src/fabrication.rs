//! What a run is built from: hangers with their rods up to the structure above, and spools cut
//! to stock lengths.

use arc_base::Result;
use arc_doc::Snapshot;
use arc_geom::Polyhedron;

use crate::floor::{FLOOR_SLOTS, Floor};
use crate::run::{Derived, sweep};
use crate::types::FLOOR;
use crate::{spatial, topo};

/// The rod of a hanger with nothing above it, in meters.
const LOOSE_ROD: f64 = 0.3;
/// Half the side of a rod.
const ROD: f64 = 0.006;

/// One hanger: where its strap holds the run and how long its rod is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hanger {
    /// The top of the run under the hanger.
    pub point: [f64; 3],
    /// Up to the underside of the floor above; a short rod when there is none.
    pub rod: f64,
}

/// The hangers of `d`.
#[must_use]
pub fn hangers(snapshot: &Snapshot, d: &Derived) -> Vec<Hanger> {
    let points = d.run.hangers();
    if points.is_empty() {
        return Vec::new();
    }
    // The underside and outline of every floor.
    let floors: Vec<(f64, Vec<[f64; 2]>)> = spatial::objects(snapshot, FLOOR)
        .into_iter()
        .filter_map(|o| {
            let storey = spatial::get(snapshot, o.header.owner?)?;
            let floor = Floor::read(&o.values, FLOOR_SLOTS)?;
            let under =
                spatial::storey_elevation(snapshot, &storey) + floor.top_offset - floor.thickness;
            let outline = floor.boundary_in(snapshot)?.loops.first()?.clone();
            Some((under, outline))
        })
        .collect();
    let half = d.run.outer().1 / 2.0;
    points
        .into_iter()
        .map(|p| {
            let top = p[2] + d.base + half;
            let above = floors
                .iter()
                .filter(|(under, outline)| *under > top && topo::contains(outline, [p[0], p[1]]))
                .map(|(under, _)| under - top)
                .fold(f64::INFINITY, f64::min);
            Hanger {
                point: [p[0], p[1], top],
                rod: if above.is_finite() { above } else { LOOSE_ROD },
            }
        })
        .collect()
}

/// The rods of the hangers of `d` as solids.
///
/// # Errors
/// The solid kernel's errors.
pub fn rods(snapshot: &Snapshot, d: &Derived) -> Result<Vec<Polyhedron>> {
    let square = [[-ROD, -ROD], [ROD, -ROD], [ROD, ROD], [-ROD, ROD]];
    hangers(snapshot, d)
        .into_iter()
        .filter_map(|h| {
            let up = [h.point[0], h.point[1], h.point[2] + h.rod];
            sweep(&[h.point, up], &square)
        })
        .collect()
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
