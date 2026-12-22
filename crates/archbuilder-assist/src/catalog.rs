//! Element types by role. Type names are in the language the project was made in, so a type is
//! found by its layers, never by its name.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_doc::Snapshot;
use archbuilder_model::element_type::{self, Exposure, InsertType, Layers, TypeKind, WallType};
use archbuilder_model::insert::Operation;

/// The types of a document by role.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    ids: BTreeMap<&'static str, ObjectId>,
}

/// A type's identifier with its number of layers and its thickness.
type Entry = (ObjectId, usize, f64);

impl Catalog {
    /// Reads the types of `snapshot`.
    #[must_use]
    pub fn read(snapshot: &Snapshot) -> Self {
        let mut outer: Vec<Entry> = Vec::new();
        let mut inner: Vec<Entry> = Vec::new();
        for object in element_type::of_kind(snapshot, TypeKind::Wall) {
            if let Some(t) = WallType::from_values(&object.values) {
                let entry = (object.id, t.layers.layers.len(), t.layers.total());
                if entry.1 == 0 || entry.2 <= 0.0 {
                    continue;
                }
                match t.exposure {
                    Exposure::Interior => inner.push(entry),
                    Exposure::Exterior => outer.push(entry),
                }
            }
        }
        let layered = |kind| -> Vec<Entry> {
            element_type::of_kind(snapshot, kind)
                .iter()
                .filter_map(|o| {
                    let layers = Layers::from_values(&o.values)?;
                    Some((o.id, layers.layers.len(), layers.total()))
                })
                .filter(|e| e.1 > 0)
                .collect()
        };
        let floors = layered(TypeKind::Floor);
        let roofs = layered(TypeKind::Roof);
        let mut ids = BTreeMap::new();
        let mut put = |role: &'static str, entry: Option<&Entry>| {
            if let Some(e) = entry {
                ids.insert(role, e.0);
            }
        };
        let thickest = |list: &[Entry]| {
            list.iter()
                .filter(|e| e.1 > 1)
                .max_by(|a, b| a.2.total_cmp(&b.2))
                .copied()
        };
        put("wall.exterior", thickest(&outer).as_ref().or(outer.first()));
        put(
            "wall.partition",
            inner.iter().min_by(|a, b| a.2.total_cmp(&b.2)),
        );
        put(
            "wall.party",
            outer
                .iter()
                .chain(&inner)
                .filter(|e| e.1 == 1)
                .min_by(|a, b| (a.2 - 0.2).abs().total_cmp(&(b.2 - 0.2).abs())),
        );
        put("floor.slab", floors.iter().max_by_key(|e| e.1));
        put("floor.plain", floors.iter().min_by_key(|e| e.1));
        put("roof.pitched", roofs.iter().max_by_key(|e| e.1));
        put("roof.flat", roofs.iter().min_by_key(|e| e.1));
        let door = element_type::of_kind(snapshot, TypeKind::Door)
            .into_iter()
            .find(|o| {
                InsertType::from_values(&o.values)
                    .is_some_and(|t| t.operation == Operation::SingleSwing)
            });
        if let Some(door) = door {
            ids.insert("door.single", door.id);
        }
        Self { ids }
    }

    /// The type for `role`; `None` when the document has nothing that fits it.
    #[must_use]
    pub fn get(&self, role: &str) -> Option<ObjectId> {
        self.ids.get(role).copied()
    }
}
