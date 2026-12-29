//! The isometric of a system: its runs seen at thirty degrees with their sizes and lengths, and
//! what stands in them, to a scale that fits a sheet. Derived from the runs, never stored.

use std::collections::BTreeSet;

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::circuit::Diagram;
use crate::family::loaded::Component;
use crate::network::Network;
use crate::{riser, spatial};

/// The scales a system is drawn at, the largest first.
const SCALES: [f64; 7] = [20.0, 25.0, 50.0, 100.0, 200.0, 500.0, 1000.0];
/// The room for the drawing on an A3 sheet, in millimeters.
const ROOM: [f64; 2] = [370.0, 205.0];
/// The room around it for the texts, in millimeters.
const EDGE: f64 = 8.0;
/// The shortest line that takes a text, in millimeters.
const SHORT: f64 = 9.0;
/// Half the size of the sign of a component, in millimeters.
const SIGN: f64 = 1.3;

/// Where a point of the building lies in the isometric, in meters: x to the upper right, y to
/// the upper left and z up.
fn seen([x, y, z]: [f64; 3]) -> [f64; 2] {
    let (sin, cos) = std::f64::consts::FRAC_PI_6.sin_cos();
    [(x - y) * cos, (x + y) * sin + z]
}

/// The isometric of `system`, in millimeters from its top left corner with y up; empty for a
/// system without runs.
#[must_use]
pub fn diagram(snapshot: &Snapshot, system: ObjectId) -> Diagram {
    let net = Network::of(snapshot);
    let runs: Vec<_> = net
        .runs
        .iter()
        .filter(|d| d.system.as_ref().is_some_and(|s| s.id == system))
        .collect();
    let mut out = Diagram::default();
    let points = runs.iter().flat_map(|d| d.world_path()).map(seen);
    let bounds = points.fold(None, |found: Option<[f64; 4]>, p| {
        let b = found.unwrap_or([p[0], p[1], p[0], p[1]]);
        Some([
            b[0].min(p[0]),
            b[1].min(p[1]),
            b[2].max(p[0]),
            b[3].max(p[1]),
        ])
    });
    let (Some([x0, y0, x1, y1]), Some(name)) = (
        bounds,
        runs.first()
            .and_then(|d| Some(d.system.as_ref()?.name.clone())),
    ) else {
        return out;
    };
    let fits = |s: f64| (x1 - x0) * 1000.0 / s <= ROOM[0] && (y1 - y0) * 1000.0 / s <= ROOM[1];
    let scale = SCALES.into_iter().find(|s| fits(*s)).unwrap_or(1000.0);
    let k = 1000.0 / scale;
    let top = -EDGE - 6.0;
    let at = |p: [f64; 3]| {
        let q = seen(p);
        [(q[0] - x0) * k + EDGE, top + (q[1] - y1) * k]
    };
    out.width = (x1 - x0) * k + 2.0 * EDGE + 24.0;
    out.height = (y1 - y0) * k + 2.0 * EDGE + 6.0;
    out.texts
        .push(([0.0, -3.0], format!("{name}  1:{scale:.0}")));
    for d in &runs {
        let size = d.run.size_text();
        for pair in d.world_path().windows(2) {
            let (a, b) = (at(pair[0]), at(pair[1]));
            out.lines.push([a, b]);
            let long = (pair[0][0] - pair[1][0])
                .hypot(pair[0][1] - pair[1][1])
                .hypot(pair[0][2] - pair[1][2]);
            if (a[0] - b[0]).hypot(a[1] - b[1]) >= SHORT {
                let middle = [
                    f64::midpoint(a[0], b[0]) + 1.0,
                    f64::midpoint(a[1], b[1]) + 1.8,
                ];
                out.texts.push((middle, format!("{size}  {long:.2} m")));
            }
        }
    }
    let ids: BTreeSet<ObjectId> = runs.iter().map(|d| d.id).collect();
    let mut done = BTreeSet::new();
    let ports = |(i, j): &(usize, usize)| Some((net.ports.get(*i)?, net.ports.get(*j)?));
    for (a, b) in net.links.iter().filter_map(ports) {
        let (run, other) = if ids.contains(&a.element) {
            (a, b)
        } else {
            (b, a)
        };
        if !ids.contains(&run.element) || !other.connector || !done.insert(other.element) {
            continue;
        }
        let p = at(other.point);
        for [from, to] in [[[-1.0, -1.0], [1.0, 1.0]], [[-1.0, 1.0], [1.0, -1.0]]] {
            let end = |d: [f64; 2]| [p[0] + d[0] * SIGN, p[1] + d[1] * SIGN];
            out.lines.push([end(from), end(to)]);
        }
        let component = spatial::get(snapshot, other.element).and_then(|o| Component::of(&o));
        if let Some(c) = component {
            let name = if c.name.is_empty() {
                riser::kind_of(snapshot, &c)
            } else {
                c.name.clone()
            };
            out.texts.push(([p[0] + 2.0, p[1] - 2.4], name));
        }
    }
    out
}
