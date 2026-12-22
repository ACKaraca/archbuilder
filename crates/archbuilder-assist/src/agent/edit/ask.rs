//! What a sentence without a model has to know of the plan before it becomes a call.

use arc_base::ObjectId;
use arc_doc::Snapshot;
use archbuilder_model::roof::Roof;
use archbuilder_model::{spatial, types};

use super::layout::{Layout, P};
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
