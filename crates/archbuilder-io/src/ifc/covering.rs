//! A painted region of a wall's side as an `IfcCovering` of the predefined type `CLADDING`, one
//! for each region of which something shows, named after its material. Its `GlobalId` is made
//! from the region's identifier. The body is what shows of the region, as the thin solids of
//! [`face_region::slabs`] (one for each facet of a curved wall, in one representation); the
//! quantity is `Qto_CoveringBaseQuantities.NetArea`, the area the takeoff counts for the region.
//! The covering is contained in the storey of its wall.
//!
//! The pinned writer has no covering that covers an element and no material for an element
//! without a layered type, so two relations are added to the file it wrote, the way
//! [`super::split_buildings`] adds buildings: an `IfcRelCoversBldgElements` from each wall to
//! its coverings, and an `IfcRelAssociatesMaterial` from each covering to the `IfcMaterial` of
//! its name (the one the file has, or a new one).
//!
//! The wall is written as without regions: the area of its own finish on a painted side is
//! not reduced in the file, and the loss report says so for each such wall.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_base::id::Identifier;
use arc_doc::Object;
use arc_io_ifc::write::{
    Element, ElementKind, OutputSchema, Quantity, QuantitySet, QuantityValue, derived_id,
    global_id, role,
};
use archbuilder_model::face_region;

use super::{Mapper, WORLD, brep, step_text};
use crate::error::reasons;

/// The role of the relation from a wall to its coverings in [`derived_id`].
const COVERS: u32 = role::CALLER_FIRST + 8;
/// The role of the relation from a covering to its material.
const MATERIAL: u32 = role::CALLER_FIRST + 9;

/// A covering that was written: the wall it covers, its own identifier and its material.
pub(super) struct Cover {
    wall: u128,
    covering: u128,
    material: String,
}

impl Mapper<'_> {
    /// The painted regions of the wall `object` of which something shows, as coverings.
    pub(super) fn face_regions(&mut self, object: &Object, storey: ObjectId, level: f64) {
        self.painted.insert(object.id);
        let slabs = face_region::slabs(self.snapshot, object);
        let mut written = 0;
        let mut dropped = 0;
        for painted in face_region::painted(self.snapshot, object) {
            let area = painted.area.unwrap_or(0.0);
            // A region without a material only divides the face, and one of which nothing
            // shows has nothing to write.
            if painted.material.is_empty() || area <= 0.0 {
                continue;
            }
            let solids = slabs
                .iter()
                .filter(|slab| slab.region == painted.region)
                .map(|slab| &slab.solid);
            let Some(body) = brep(solids, &WORLD, level).filter(|body| !body_is_empty(body)) else {
                dropped += 1;
                continue;
            };
            let id = painted.region.as_u128();
            let mut element = Element::new(
                id,
                ElementKind::Covering,
                &painted.material,
                storey.as_u128(),
            );
            element.predefined_type = Some("CLADDING".to_owned());
            element.body = Some(body);
            element.quantity_sets.push(QuantitySet::new(
                "Qto_CoveringBaseQuantities",
                vec![Quantity::new("NetArea", QuantityValue::Area(area))],
            ));
            self.elements.push(element);
            self.exported += 1;
            self.covers.push(Cover {
                wall: object.id.as_u128(),
                covering: id,
                material: painted.material,
            });
            written += 1;
        }
        if written > 0 {
            self.lose_n(
                reasons::FACE_REGION_FINISH_NOT_REDUCED,
                "IFCWALL",
                object,
                written,
            );
        }
        if dropped > 0 {
            self.lose_n(
                reasons::FACE_REGION_NOT_WRITTEN,
                "IFCCOVERING",
                object,
                dropped,
            );
        }
    }
}

fn body_is_empty(body: &arc_io_ifc::write::Body) -> bool {
    matches!(body, arc_io_ifc::write::Body::Brep { faces, .. } if faces.is_empty())
}

// shortcut: the two relations are records added to the written file, because the writer of
// `arc-io-ifc` has no covering that covers an element (`IfcRelCoversBldgElements`) and no
// material for an element without a layered type (`IfcRelAssociatesMaterial` to an
// `IfcMaterial`); move them into the writer when it has both (the nearest open issue of the
// foundation is arc-core#123, IFC schema support).
/// Adds the relations of `covers` to the file the writer made, one record per line: what each
/// wall is covered by, and the material of each covering. A file in which a wall or a covering
/// is not found stays as it is.
pub(super) fn relate(bytes: Vec<u8>, covers: &[Cover], schema: OutputSchema) -> Vec<u8> {
    if covers.is_empty() {
        return bytes;
    }
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return bytes;
    };
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    let number =
        |line: &str| -> Option<u64> { line.strip_prefix('#')?.split('=').next()?.parse().ok() };
    // The first text of a record: the `GlobalId` of a rooted entity, the name of a material.
    let first_text = |line: &str| line.split('\'').nth(1).map(str::to_owned);
    let mut rooted: BTreeMap<String, u64> = BTreeMap::new();
    let mut materials: BTreeMap<String, u64> = BTreeMap::new();
    // The owner history the writer gives its relations, if any.
    let mut history = "$".to_owned();
    for line in &lines {
        let Some((n, text)) = number(line).zip(first_text(line)) else {
            continue;
        };
        if line.contains("=IFCWALL") || line.contains("=IFCCOVERING(") {
            rooted.insert(text, n);
        } else if line.contains("=IFCMATERIAL(") {
            materials.insert(text, n);
        } else if line.contains("=IFCRELCONTAINEDINSPATIALSTRUCTURE(")
            && let Some(token) = line.split(',').nth(1)
        {
            token.clone_into(&mut history);
        }
    }
    let mut next = lines.iter().filter_map(|l| number(l)).max().unwrap_or(0);
    let mut added = Vec::new();
    let mut by_wall: BTreeMap<u128, Vec<u64>> = BTreeMap::new();
    for cover in covers {
        let Some(&covering) = rooted.get(&global_id(cover.covering)) else {
            return bytes;
        };
        by_wall.entry(cover.wall).or_default().push(covering);
        let name = step_text(&cover.material);
        let material = match materials.get(&name) {
            Some(&material) => material,
            None => {
                next += 1;
                // IFC2X3 has the name of a material only.
                added.push(if schema == OutputSchema::Ifc2x3 {
                    format!("#{next}=IFCMATERIAL('{name}');")
                } else {
                    format!("#{next}=IFCMATERIAL('{name}',$,$);")
                });
                materials.insert(name, next);
                next
            }
        };
        next += 1;
        added.push(format!(
            "#{next}=IFCRELASSOCIATESMATERIAL('{}',{history},$,$,(#{covering}),#{material});",
            global_id(derived_id(cover.covering, MATERIAL, 0))
        ));
    }
    for (wall, coverings) in by_wall {
        let Some(&host) = rooted.get(&global_id(wall)) else {
            return bytes;
        };
        let list: Vec<String> = coverings.iter().map(|n| format!("#{n}")).collect();
        next += 1;
        added.push(format!(
            "#{next}=IFCRELCOVERSBLDGELEMENTS('{}',{history},$,$,#{host},({}));",
            global_id(derived_id(wall, COVERS, 0)),
            list.join(",")
        ));
    }
    let Some(end) = lines.iter().rposition(|l| l.starts_with("ENDSEC;")) else {
        return bytes;
    };
    lines.splice(end..end, added);
    lines.join("\n").into_bytes()
}
