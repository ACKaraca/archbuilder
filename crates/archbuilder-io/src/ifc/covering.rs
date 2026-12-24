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
//! not reduced in the file, and the loss report says so for each such wall. A region of a
//! leaning wall (its solid stands on the upright face) and one of a face other than the two
//! sides (the top, the ends: no area is derived there) are not written and are reported.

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
        let leaning = archbuilder_model::wall::Wall::of(self.snapshot, object)
            .is_some_and(|wall| wall.lean != [0.0, 0.0]);
        for painted in face_region::painted(self.snapshot, object) {
            // A region without a material only divides the face, and one of which nothing
            // shows has nothing to write.
            if painted.material.is_empty() || painted.area.is_some_and(|area| area <= 0.0) {
                continue;
            }
            let Some(area) = painted.area.filter(|_| !leaning) else {
                dropped += 1;
                continue;
            };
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
// `IfcMaterial`); move them into the writer when it has both (arc-core#182).
/// Adds the relations of `covers` to the file the writer made, one record per line: what each
/// wall is covered by, and the material of each covering. A covering whose record, or whose
/// wall's, is not found in the file gets none: the walls of those are returned, one for each
/// such covering.
pub(super) fn relate(
    bytes: Vec<u8>,
    covers: &[Cover],
    schema: OutputSchema,
) -> (Vec<u8>, Vec<u128>) {
    if covers.is_empty() {
        return (bytes, Vec::new());
    }
    let all = || covers.iter().map(|cover| cover.wall).collect();
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return (bytes, all());
    };
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    let number =
        |line: &str| -> Option<u64> { line.strip_prefix('#')?.split('=').next()?.parse().ok() };
    // The first text of a record as it is written, to its closing apostrophe (a doubled one
    // is an apostrophe in the text): the `GlobalId` of a rooted entity, the name of a material.
    let first_text = |line: &str| -> Option<String> {
        let rest = &line[line.find('\'')? + 1..];
        let mut end = 0;
        loop {
            end += rest[end..].find('\'')?;
            if !rest[end + 1..].starts_with('\'') {
                return Some(rest[..end].to_owned());
            }
            end += 2;
        }
    };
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
    let mut unrelated = Vec::new();
    for cover in covers {
        let (Some(&covering), true) = (
            rooted.get(&global_id(cover.covering)),
            rooted.contains_key(&global_id(cover.wall)),
        ) else {
            unrelated.push(cover.wall);
            continue;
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
            continue;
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
        return (bytes, all());
    };
    lines.splice(end..end, added);
    (lines.join("\n").into_bytes(), unrelated)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cover(wall: u128, covering: u128, material: &str) -> Cover {
        Cover {
            wall,
            covering,
            material: material.to_owned(),
        }
    }

    /// A file of one wall, one or two coverings and the materials named.
    fn file(coverings: &[u128], materials: &[&str]) -> Vec<u8> {
        let mut lines = vec![
            "DATA;".to_owned(),
            format!("#1=IFCWALL('{}',#9,'W');", global_id(1)),
            "#2=IFCRELCONTAINEDINSPATIALSTRUCTURE('x',#9,$,$,(#1),#8);".to_owned(),
        ];
        for (k, id) in coverings.iter().enumerate() {
            lines.push(format!(
                "#{}=IFCCOVERING('{}',#9,'C');",
                10 + k,
                global_id(*id)
            ));
        }
        for (k, name) in materials.iter().enumerate() {
            lines.push(format!(
                "#{}=IFCMATERIAL('{}',$,$);",
                20 + k,
                step_text(name)
            ));
        }
        lines.push("ENDSEC;".to_owned());
        lines.join("\n").into_bytes()
    }

    fn related(covers: &[Cover], bytes: Vec<u8>) -> (String, Vec<u128>) {
        let (bytes, unrelated) = relate(bytes, covers, OutputSchema::Ifc4);
        (String::from_utf8(bytes).unwrap_or_default(), unrelated)
    }

    #[test]
    fn a_material_is_found_by_its_whole_name_and_only_by_it() {
        // A material whose name goes on after an apostrophe is not the material of its start.
        let (text, _) = related(&[cover(1, 5, "Tile")], file(&[5], &["Tile's edge"]));
        assert!(text.contains("=IFCMATERIAL('Tile',$,$);"), "{text}");
        assert!(text.contains(",(#10),#21);"), "{text}");
        // The material the file has is used, also with letters outside ASCII, which are
        // written in one run.
        for name in ["Tile's edge", "Alçı", "Döşeme \u{1F600}"] {
            let (text, unrelated) = related(&[cover(1, 5, name)], file(&[5], &[name]));
            assert_eq!(text.matches("=IFCMATERIAL(").count(), 1, "{text}");
            assert!(text.contains(",(#10),#20);"), "{text}");
            assert!(unrelated.is_empty());
        }
        assert_eq!(step_text("Alçı"), "Al\\X2\\00E70131\\X0\\");
    }

    #[test]
    fn a_covering_that_is_not_in_the_file_is_left_out_alone_and_named() {
        // The covering 6 and the wall 2 are not in the file: the covering 5 of the wall 1 is
        // related all the same, and the walls of the other two are returned.
        let covers = [
            cover(1, 5, "Tile"),
            cover(1, 6, "Tile"),
            cover(2, 5, "Tile"),
        ];
        let (text, unrelated) = related(&covers, file(&[5], &[]));
        assert_eq!(unrelated, [1, 2]);
        assert_eq!(text.matches("=IFCRELCOVERSBLDGELEMENTS(").count(), 1);
        assert!(text.contains(",#9,$,$,#1,(#10));"), "{text}");
        assert_eq!(text.matches("=IFCRELASSOCIATESMATERIAL(").count(), 1);
    }
}
