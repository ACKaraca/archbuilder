//! The plot a building stands on: how far it is to its boundary, and how far it should be.

use arc_base::{Error, ObjectId};
use arc_doc::Snapshot;
use archbuilder_model::floor::Floor;
use archbuilder_model::roof::Derived;
use archbuilder_model::wall::Wall;
use archbuilder_model::{spatial, topo, types};

use super::layout::{P, Side, bounds, depth, dot, inside, plus, sub};
use super::roof::footprints;
use super::round;
use super::slide::column_outline;
use crate::agent::tools::Toolbox;
use crate::complete::site;
use crate::error::codes;
use crate::rules::Rules;

/// Less than this is no matter of the plot.
const NEAR: f64 = 0.02;

/// The outline of the plot around `middle`.
pub(super) fn around(snapshot: &Snapshot, middle: P) -> Option<Vec<P>> {
    spatial::objects(snapshot, types::PROPERTY_LINE)
        .iter()
        .filter_map(|o| topo::line_points(&o.values))
        .find(|p: &Vec<P>| inside(p, middle))
}

/// The distances the rules want on each side of [`Side::ALL`].
pub(super) fn yards(rules: &Rules, street: P, storeys: usize) -> [f64; 4] {
    let above = u32::try_from(storeys.saturating_sub(4)).unwrap_or(0);
    let more = rules.num("setback.per_storey_above_4") * f64::from(above);
    Side::ALL.map(|s| match dot(s.direction(), street) {
        d if d > 0.5 => rules.num("setback.front"),
        d if d < -0.5 => rules.num("setback.rear") + more,
        _ => rules.num("setback.side") + more,
    })
}

/// The way in direction `n` from the farthest of the points to the boundary; 0 on or beyond it.
pub(super) fn free(plot: &[P], points: &[P], n: P) -> f64 {
    let last = points.iter().map(|p| dot(*p, n)).fold(f64::MIN, f64::max);
    if points.is_empty() {
        return f64::INFINITY;
    }
    let (low, high) = bounds(points);
    let middle = [0, 1].map(|i| f64::midpoint(low[i], high[i]));
    // From a little inside, where a point on the boundary has a clear side.
    let way = |p: &P| {
        let from = plus(*p, sub(middle, *p), 0.01);
        if inside(plot, from) {
            (depth(plot, from, n) - dot(sub(*p, from), n)).max(0.0)
        } else {
            0.0
        }
    };
    points
        .iter()
        .filter(|p| dot(**p, n) > last - 0.05)
        .map(way)
        .fold(f64::INFINITY, f64::min)
}

/// What a wall, a roof, a floor or a column covers.
fn covered(snapshot: &Snapshot, object: &arc_doc::Object, key: &str) -> Option<Vec<P>> {
    match key {
        types::WALL => Some(Wall::of(snapshot, object)?.plain_footprint().to_vec()),
        types::ROOF => Some(Derived::of(snapshot, object).ok()?.surface.outline),
        types::COLUMN => column_outline(snapshot, object),
        // Ways lead to the street.
        _ if site::is_paving(snapshot, object) => None,
        _ => {
            let boundary = Floor::from_values(&object.values)?.boundary_in(snapshot)?;
            boundary.loops.into_iter().next()
        }
    }
}

/// How far a point outside the polygon is from it.
fn beyond(plot: &[P], p: P) -> f64 {
    let ends = plot.iter().zip(plot.iter().cycle().skip(1));
    ends.map(|(a, b)| {
        let d = [b[0] - a[0], b[1] - a[1]];
        let long = dot(d, d);
        let t = if long > 0.0 {
            (dot([p[0] - a[0], p[1] - a[1]], d) / long).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let q = plus(*a, d, t);
        (p[0] - q[0]).hypot(p[1] - q[1])
    })
    .fold(f64::INFINITY, f64::min)
}

/// The parts of the buildings that reach over the boundary of their plot.
pub(in crate::agent) fn problems(snapshot: &Snapshot) -> Vec<(Error, Vec<ObjectId>)> {
    let mut out = Vec::new();
    if spatial::objects(snapshot, types::PROPERTY_LINE).is_empty() {
        return out;
    }
    for building in spatial::buildings(snapshot) {
        let middle = site::footprint(snapshot, building.id).map(site::Rect::middle);
        let Some(plot) = middle.and_then(|m| around(snapshot, m)) else {
            continue;
        };
        for storey in spatial::children(snapshot, types::STOREY, building.id) {
            for key in [types::WALL, types::ROOF, types::FLOOR, types::COLUMN] {
                for object in spatial::children(snapshot, key, storey.id) {
                    let over = covered(snapshot, &object, key)
                        .into_iter()
                        .flatten()
                        .filter(|p| !inside(&plot, *p))
                        .map(|p| beyond(&plot, p))
                        .fold(0.0, f64::max);
                    if over > NEAR {
                        let name = types::text(&object.values, 0).unwrap_or_default();
                        let error = Error::new(codes::BEYOND_PLOT)
                            .with_arg("element", name.to_owned())
                            .with_arg("by", round(over));
                        out.push((error, vec![object.id]));
                    }
                }
            }
        }
    }
    out
}

impl Toolbox<'_> {
    /// How far the roof stands out over the facade in direction `n`.
    fn eaves(&self, stack: &[super::storeys::Floor], n: P) -> f64 {
        let snapshot = self.workspace.snapshot();
        let beside = crate::outside::parts(&snapshot);
        let last = |points: &[P]| points.iter().map(|p| dot(*p, n)).fold(f64::MIN, f64::max);
        stack
            .iter()
            .flat_map(|f| spatial::children(&snapshot, types::ROOF, f.id))
            .filter(|r| !beside.contains(&r.id))
            .filter_map(|r| Derived::of(&snapshot, &r).ok())
            .map(|r| last(&r.surface.outline) - last(&r.surface.footprint))
            .fold(0.0, f64::max)
    }

    /// Refuses to move a facade over the boundary of the plot; says when it comes
    /// nearer to it than usual.
    pub(super) fn keep_to_plot(
        &self,
        building: ObjectId,
        side: Side,
        (n, by): (P, f64),
    ) -> Result<Option<String>, String> {
        let snapshot = self.workspace.snapshot();
        let stack = self.stack(building);
        let points: Vec<P> = stack
            .iter()
            .filter(|f| f.rooms)
            .flat_map(|f| footprints(self, f.id).concat())
            .collect();
        if by <= 0.0 || points.is_empty() {
            return Ok(None);
        }
        let (low, high) = bounds(&points);
        let middle = [
            f64::midpoint(low[0], high[0]),
            f64::midpoint(low[1], high[1]),
        ];
        let Some(plot) = around(&snapshot, middle) else {
            return Ok(None);
        };
        let rules = Rules::named(if self.turkish() { "tr" } else { "default" })
            .map_err(|_| "the plot has no outline")?;
        let above = stack.iter().filter(|f| f.rooms && f.elevation > -1.0);
        let street = site::toward_street(&snapshot, &rules);
        let at = Side::ALL.iter().position(|s| *s == side).unwrap_or(0);
        let usual = yards(&rules, street, above.count())[at];
        let there = free(&plot, &points, n);
        if by > there + 0.005 {
            let kept = (there - usual).max(0.0);
            return Err(format!(
                "the {} side would leave the plot: up to its boundary {} m are free there, and {} \
                 m with the usual distance of {usual} m from it",
                side.name(),
                round(there),
                round(kept)
            ));
        }
        let now = there - by;
        let over = self.eaves(&stack, n) - now;
        if over > NEAR {
            return Ok(Some(format!(
                "the {} side is now {} m from the boundary of the plot, and the roof reaches {} m \
                 over it; {usual} m are usual there at least",
                side.name(),
                round(now),
                round(over)
            )));
        }
        Ok((now + 0.005 < usual).then(|| {
            format!(
                "the {} side is now {} m from the boundary of the plot; {usual} m are usual there \
                 at least",
                side.name(),
                round(now)
            )
        }))
    }
}
