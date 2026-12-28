//! The leaves of a layered wall or floor: its core, and each layer outside the core as an element
//! of its own, where it stands now. `archbuilder.element.split_layers` makes them.

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};

use crate::element_type::{Function, Layer, Layers, TypeKind, type_of};
use crate::types;
use crate::wall::Wall;
use crate::{cleanup, spatial};

type P = [f64; 2];

/// One leaf of a wall or floor.
#[derive(Debug, Clone, PartialEq)]
pub struct Leaf {
    /// Its layers.
    pub layers: Layers,
    /// How far its first layer lies from the exterior face of the wall or the top of the floor.
    pub depth: f64,
    /// Whether it holds the core: the element itself, which keeps its identifier.
    pub core: bool,
}

/// The leaves of `layers` in order. A layer thinner than `least` goes with its neighbor toward the
/// core, so no leaf is thinner. Fewer than two when there is nothing to split.
#[must_use]
pub fn of_layers(layers: &Layers, least: f64) -> Vec<Leaf> {
    let (start, end) = layers.core;
    let count = layers.layers.len();
    if start >= end || end > count {
        return Vec::new();
    }
    // Groups of layer indexes before the core, the core with what is too thin to stand alone
    // beside it, and those after it.
    let group = |indexes: &mut dyn Iterator<Item = usize>| -> (Vec<Vec<usize>>, Vec<usize>) {
        let mut done = Vec::new();
        let mut open: Vec<usize> = Vec::new();
        for k in indexes {
            open.push(k);
            let thick: f64 = open
                .iter()
                .filter_map(|k| layers.layers.get(*k))
                .map(|l| l.thickness)
                .sum();
            if thick >= least - 1.0e-9 {
                done.push(std::mem::take(&mut open));
            }
        }
        (done, open)
    };
    let (before, near_before) = group(&mut (0..start));
    let (mut after, near_after) = group(&mut (end..count).rev());
    after.reverse();
    let core: Vec<usize> = near_before
        .into_iter()
        .chain(start..end)
        .chain(near_after.into_iter().rev())
        .collect();
    let at = before.len();
    let mut groups = before;
    groups.push(core);
    groups.extend(after);
    let mut depth = 0.0;
    groups
        .into_iter()
        .enumerate()
        .map(|(n, mut indexes)| {
            indexes.sort_unstable();
            let list: Vec<Layer> = indexes
                .iter()
                .filter_map(|k| layers.layers.get(*k).cloned())
                .collect();
            let first = indexes.first().copied().unwrap_or(0);
            let core = if n == at {
                (start - first, end - first)
            } else {
                // A membrane is no core.
                let solid = list
                    .iter()
                    .position(|l| l.function != Function::Membrane)
                    .unwrap_or(0);
                (solid, solid + 1)
            };
            let leaf = Leaf {
                layers: Layers { layers: list, core },
                depth,
                core: n == at,
            };
            depth += leaf.layers.total();
            leaf
        })
        .collect()
}

/// The wall leaves of the wall record `object`, each with the ends of its middle line: the line
/// runs as far as its layer does with the corners cleaned. `None` for a wall that cannot be
/// split: curved, leaning, stacked, a curtain wall, one with a sketched profile, bands or painted
/// faces, or one whose type does not give its layers.
#[must_use]
pub fn of_wall(snapshot: &Snapshot, object: &Object) -> Option<Vec<(Leaf, [P; 2])>> {
    let wall = Wall::from_values(&object.values)?;
    let ty = type_of(snapshot, TypeKind::Wall, &object.values)?;
    let layers = Layers::from_values(&ty.values)?;
    let has = |at: usize| matches!(object.values.get(at), Some(Some(arc_doc::Value::List(l))) if !l.is_empty());
    if wall.bulge != 0.0
        || wall.lean != [0.0, 0.0]
        || has(types::wall::PROFILE)
        || has(types::wall::BANDS)
        || !crate::element_type::StackEntry::of(&ty.values).is_empty()
        || crate::curtain::Derived::of(snapshot, object).is_some()
        || !crate::face_region::slabs(snapshot, object).is_empty()
        || (layers.total() - wall.thickness).abs() > 1.0e-6
    {
        return None;
    }
    let length = wall.length();
    if length <= 0.0 {
        return None;
    }
    let u = [
        (wall.end[0] - wall.start[0]) / length,
        (wall.end[1] - wall.start[1]) / length,
    ];
    let storey = cleanup::storey_layers(snapshot, object.header.owner?);
    let index = storey.ids.iter().position(|id| *id == object.id)?;
    let (_, high) = wall.extent();
    let leaves = of_layers(&layers, types::MIN_WALL_THICKNESS)
        .into_iter()
        .map(|leaf| {
            let side = high - leaf.depth - leaf.layers.total() / 2.0;
            let along = storey
                .layout
                .polys
                .iter()
                .filter(|p| p.wall == index)
                .filter_map(|p| reach(&p.points, wall.start, u, side))
                .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
                .filter(|(from, to)| to - from > crate::layered::MIN_LAYER)
                .unwrap_or((0.0, length));
            let at = |s: f64| {
                [
                    wall.start[0] + u[0] * s - u[1] * side,
                    wall.start[1] + u[1] * s + u[0] * side,
                ]
            };
            (leaf, [at(along.0), at(along.1)])
        })
        .collect();
    Some(leaves)
}

/// The range over which the line `side` to the left of the line from `from` along `u` lies in the
/// polygon `points`, as distances from `from`.
fn reach(points: &[P], from: P, u: P, side: f64) -> Option<(f64, f64)> {
    let local: Vec<P> = points
        .iter()
        .map(|p| {
            let d = [p[0] - from[0], p[1] - from[1]];
            [d[0] * u[0] + d[1] * u[1], d[1] * u[0] - d[0] * u[1] - side]
        })
        .collect();
    let next = local.iter().cycle().skip(1);
    let mut found: Option<(f64, f64)> = None;
    for (a, b) in local.iter().zip(next) {
        if (a[1] < 0.0) != (b[1] < 0.0) {
            let s = a[0] + (b[0] - a[0]) * a[1] / (a[1] - b[1]);
            found = Some(found.map_or((s, s), |(l, h)| (l.min(s), h.max(s))));
        }
    }
    found
}

/// The leaves of the floor record `object`; `None` when its type does not give its layers.
#[must_use]
pub fn of_floor(snapshot: &Snapshot, object: &Object) -> Option<Vec<Leaf>> {
    let ty = type_of(snapshot, TypeKind::Floor, &object.values)?;
    let layers = Layers::from_values(&ty.values)?;
    let thickness = types::meters(&object.values, types::floor::THICKNESS)?;
    ((layers.total() - thickness).abs() <= 1.0e-6)
        .then(|| of_layers(&layers, types::THICKNESS_RANGE.0))
}

/// Whether the element `id` can be split into more than one leaf.
#[must_use]
pub fn can_split(snapshot: &Snapshot, id: ObjectId) -> bool {
    let Some(object) = spatial::get(snapshot, id) else {
        return false;
    };
    match spatial::type_of(snapshot, id).as_deref() {
        Some(types::WALL) => of_wall(snapshot, &object).is_some_and(|l| l.len() > 1),
        Some(types::FLOOR) => of_floor(snapshot, &object).is_some_and(|l| l.len() > 1),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thin_layers_go_with_their_neighbor_toward_the_core() {
        let layer = |f, t| Layer::new(f, "x", t);
        let layers = Layers {
            layers: vec![
                layer(Function::Finish, 0.004),
                layer(Function::Thermal, 0.05),
                layer(Function::Membrane, 0.0),
                layer(Function::Structure, 0.2),
                layer(Function::Membrane, 0.0),
                layer(Function::Finish, 0.015),
                layer(Function::Finish, 0.002),
            ],
            core: (3, 4),
        };
        let leaves = of_layers(&layers, 0.01);
        let shape: Vec<(usize, (usize, usize), bool)> = leaves
            .iter()
            .map(|l| (l.layers.layers.len(), l.layers.core, l.core))
            .collect();
        assert_eq!(
            shape,
            [(2, (0, 1), false), (3, (1, 2), true), (2, (0, 1), false)]
        );
        let depths: Vec<f64> = leaves.iter().map(|l| l.depth).collect();
        assert!((depths[1] - 0.054).abs() < 1e-9 && (depths[2] - 0.254).abs() < 1e-9);
    }
}
