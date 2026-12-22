//! What a sentence without a model has to know of the plan before it becomes a call.

use arc_base::ObjectId;
use arc_doc::Snapshot;
use archbuilder_model::railing::Railing;
use archbuilder_model::roof::Roof;
use archbuilder_model::{floor, spatial, types};

use super::layout::{Layout, P, Side, bounds, inside, local, sub};
use super::openings::site;

/// A door, a window or an opening with the rooms at its wall.
#[derive(Debug, Clone)]
pub(in crate::agent) struct Found {
    pub(in crate::agent) id: ObjectId,
    pub(in crate::agent) name: String,
    /// `door`, `window` or `opening`.
    pub(in crate::agent) kind: &'static str,
    pub(in crate::agent) width: f64,
    pub(in crate::agent) height: f64,
    pub(in crate::agent) sill: f64,
    /// How it opens, as `edit_openings` names it.
    pub(in crate::agent) operation: &'static str,
    pub(in crate::agent) rooms: Vec<ObjectId>,
    /// The side of the facade it is in.
    pub(in crate::agent) facade: Option<&'static str>,
}

/// The doors, windows and openings of a storey.
pub(in crate::agent) fn openings(snapshot: &Snapshot, storey: ObjectId) -> Vec<Found> {
    let layout = Layout::read(snapshot, storey);
    layout
        .hosted
        .iter()
        .map(|h| {
            let site = site(&layout, h);
            Found {
                id: h.id,
                name: h.name.clone(),
                kind: h.kind,
                width: h.item.width,
                height: h.item.height,
                sill: h.item.sill,
                operation: h.item.operation.name(),
                rooms: site
                    .rooms
                    .iter()
                    .filter_map(|r| layout.regions[*r].room.as_ref().map(|n| n.id))
                    .collect(),
                facade: site.facade.map(super::layout::Side::name),
            }
        })
        .collect()
}

/// The clear size of a room along x and y, and the rooms beside it with the side they are on.
pub(in crate::agent) fn room(
    snapshot: &Snapshot,
    storey: ObjectId,
    id: ObjectId,
) -> Option<(P, Vec<(ObjectId, &'static str)>)> {
    let layout = Layout::read(snapshot, storey);
    let at = layout.of_room(id).ok()?;
    let mut beside = Vec::new();
    for edge in &layout.regions[at].edges {
        for across in layout.across(at, edge) {
            let room = across.region.and_then(|r| layout.regions[r].room.as_ref());
            if let Some(room) = room.filter(|r| r.id != id) {
                let found = (room.id, edge.side().name());
                if !beside.contains(&found) {
                    beside.push(found);
                }
            }
        }
    }
    Some((layout.regions[at].size(), beside))
}

/// The walls around a room with the side they are on.
pub(in crate::agent) fn walls(
    snapshot: &Snapshot,
    storey: ObjectId,
    id: ObjectId,
) -> Vec<(ObjectId, &'static str)> {
    let layout = Layout::read(snapshot, storey);
    let Ok(at) = layout.of_room(id) else {
        return Vec::new();
    };
    let edges = &layout.regions[at].edges;
    edges.iter().map(|e| (e.wall, e.side().name())).collect()
}

/// The walls of a storey with nothing behind them.
pub(in crate::agent) fn outer_walls(snapshot: &Snapshot, storey: ObjectId) -> Vec<ObjectId> {
    let layout = Layout::read(snapshot, storey);
    let mut out = Vec::new();
    for (at, region) in layout.regions.iter().enumerate() {
        for edge in &region.edges {
            let across = layout.across(at, edge);
            if across.iter().any(|a| a.region.is_none()) {
                out.push(edge.wall);
            }
        }
    }
    out
}

/// The sides on which a room has an outer wall.
pub(in crate::agent) fn outer_sides(
    snapshot: &Snapshot,
    storey: ObjectId,
    room: ObjectId,
) -> Vec<&'static str> {
    let layout = Layout::read(snapshot, storey);
    let Ok(at) = layout.of_room(room) else {
        return Vec::new();
    };
    let outer = |side: &Side| {
        let mut edges = layout.regions[at].edges.iter();
        edges.any(|e| e.side() == *side && layout.across(at, e).iter().any(|a| a.region.is_none()))
    };
    let sides = Side::ALL.into_iter().filter(outer);
    sides.map(Side::name).collect()
}

/// Where a shape is in the plan.
pub(in crate::agent) struct Stand {
    pub(in crate::agent) room: Option<ObjectId>,
    /// The rooms around it, those with a door between first.
    pub(in crate::agent) beside: Vec<ObjectId>,
    /// The side of the building; none in its middle.
    pub(in crate::agent) side: Option<&'static str>,
}

pub(in crate::agent) fn stand(snapshot: &Snapshot, storey: ObjectId, shape: &[P]) -> Stand {
    let layout = Layout::read(snapshot, storey);
    let (low, high) = bounds(shape);
    let middle = [
        f64::midpoint(low[0], high[0]),
        f64::midpoint(low[1], high[1]),
    ];
    let at = layout
        .regions
        .iter()
        .position(|r| inside(&r.polygon, middle));
    let id = |k: usize| layout.regions[k].room.as_ref().map(|r| r.id);
    let (mut doors, mut walls) = (Vec::new(), Vec::new());
    if let Some(at) = at {
        for edge in &layout.regions[at].edges {
            for across in layout.across(at, edge) {
                let Some(room) = across.region.and_then(id) else {
                    continue;
                };
                let way = layout
                    .along(edge, across.span)
                    .iter()
                    .any(|h| h.kind != "window");
                if way { &mut doors } else { &mut walls }.push(room);
            }
        }
    }
    let mut beside: Vec<ObjectId> = Vec::new();
    // Behind a door is where people come from; the walls count when there is none.
    for room in if doors.is_empty() { walls } else { doors } {
        if !beside.contains(&room) {
            beside.push(room);
        }
    }
    let all: Vec<P> = layout
        .regions
        .iter()
        .flat_map(|r| r.polygon.iter().copied())
        .collect();
    let (from, to) = bounds(&all);
    // From -1 at one side of the building to 1 at the other.
    let off = [0, 1].map(|i| (2.0 * middle[i] - from[i] - to[i]) / (to[i] - from[i]).max(0.01));
    let main = if off[0].abs() > off[1].abs() {
        [off[0], 0.0]
    } else {
        [0.0, off[1]]
    };
    let far = off[0].abs().max(off[1].abs()) > 0.25;
    Stand {
        room: at.and_then(id),
        beside,
        side: far.then(|| super::layout::Side::of(main).name()),
    }
}

/// A balcony, the room it belongs to, and its size along the facade and out of it.
#[derive(Debug, Clone)]
pub(in crate::agent) struct Balcony {
    pub(in crate::agent) floor: ObjectId,
    pub(in crate::agent) room: ObjectId,
    pub(in crate::agent) side: &'static str,
    pub(in crate::agent) size: (f64, f64),
}

/// The balconies of a storey: slabs with a railing on them, close in front of a room.
pub(in crate::agent) fn balconies(snapshot: &Snapshot, storey: ObjectId) -> Vec<Balcony> {
    let layout = Layout::read(snapshot, storey);
    let guards: Vec<P> = spatial::children(snapshot, types::RAILING, storey)
        .iter()
        .filter_map(|r| {
            Railing::from_values(&r.values)?
                .path
                .first()
                .map(|p| p.point)
        })
        .map(|p| [p[0], p[1]])
        .collect();
    let mut out = Vec::new();
    for object in spatial::children(snapshot, types::FLOOR, storey) {
        let slab = floor::Floor::from_values(&object.values)
            .and_then(|f| f.boundary_in(snapshot)?.loops.into_iter().next());
        let Some(slab) = slab.filter(|s| guards.iter().any(|g| inside(s, *g))) else {
            continue;
        };
        let under = |p: &P| inside(&slab, *p);
        if layout.regions.iter().any(|r| r.polygon.iter().any(under)) {
            continue;
        }
        let mut best: Option<(f64, Balcony)> = None;
        for region in &layout.regions {
            let Some(room) = &region.room else { continue };
            for edge in &region.edges {
                let place = |u: P| {
                    let all: Vec<P> = slab.iter().map(|p| local(sub(*p, edge.a), u)).collect();
                    let (low, high) = bounds(&all);
                    (low[0], high[0])
                };
                let (along, out) = (place(edge.direction()), place(edge.outward()));
                let middle = f64::midpoint(along.0, along.1);
                // No wall is thicker than this.
                let close = (0.0..0.8).contains(&out.0) && (0.0..=edge.length()).contains(&middle);
                if close && best.as_ref().is_none_or(|(d, _)| out.0 < *d) {
                    let found = Balcony {
                        floor: object.id,
                        room: room.id,
                        side: edge.side().name(),
                        size: (along.1 - along.0, out.1 - out.0),
                    };
                    best = Some((out.0, found));
                }
            }
        }
        out.extend(best.map(|(_, b)| b));
    }
    out
}

/// The shape of the largest roof on the storeys, as `replace_roof` names it, its pitch in degrees
/// and its overhang.
pub(in crate::agent) fn roof(
    snapshot: &Snapshot,
    storeys: &[ObjectId],
) -> Option<(&'static str, f64, f64)> {
    let roof = storeys
        .iter()
        .flat_map(|s| spatial::children(snapshot, types::ROOF, *s))
        .filter_map(|o| Roof::from_values(&o.values))
        .max_by_key(|r| r.edges.len())?;
    let slopes: Vec<f64> = roof.edges.iter().filter_map(|e| e.slope).collect();
    let pitch = slopes.iter().copied().reduce(f64::max)?.to_degrees();
    let shape = match slopes.len() {
        _ if pitch < 5.0 => "flat",
        1 => "shed",
        n if n == roof.edges.len() => "hip",
        _ => "gable",
    };
    Some((shape, pitch, roof.overhang))
}
