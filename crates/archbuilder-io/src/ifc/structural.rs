//! Columns as `IfcColumn`, beams and purlins, ties and braces as `IfcBeam` or `IfcMember`: each an
//! extrusion of its section with a type that carries the section as a material profile set.

use arc_base::ObjectId;
use arc_base::id::Identifier;
use arc_base::math::{Point2, Point3, Vector3};
use arc_doc::Object;
use arc_io_ifc::write::{
    Body, Element, ElementKind, ElementType, Placement, Profile, ProfileShape, Quantity,
    QuantitySet, QuantityValue, derived_id, role,
};
use archbuilder_model::foundation::{Foundation, FoundationKind};
use archbuilder_model::profile::{Section, Shape};
use archbuilder_model::structural::{self, Beam, BeamUsage};
use archbuilder_model::types::{COLUMN, FOUNDATION};

use super::{Mapper, WORLD, brep, name_of, profile, psets};
use crate::error::reasons;

/// The role of the type of a section in [`derived_id`]; the index is the kind of its occurrences.
const SECTION_TYPE: u32 = role::CALLER_FIRST + 16;

/// The role of a pile of a cap in [`derived_id`].
const PILE: u32 = role::CALLER_FIRST + 17;
const FOOTING_SET: &str = "Qto_FootingBaseQuantities";

/// The section as a profile of the exchange format.
fn shape(s: &Section) -> ProfileShape {
    match s.shape {
        Shape::Rect => ProfileShape::Rectangle {
            width: s.width,
            depth: s.depth,
        },
        Shape::Round => ProfileShape::Circle {
            radius: s.width / 2.0,
        },
        Shape::I => ProfileShape::IShape {
            width: s.width,
            depth: s.depth,
            web: s.web,
            flange: s.flange,
            fillet: (s.radius > 0.0).then_some(s.radius),
        },
        Shape::Rhs => ProfileShape::HollowRectangle {
            width: s.width,
            depth: s.depth,
            wall: s.web,
        },
        Shape::Chs => ProfileShape::HollowCircle {
            radius: s.width / 2.0,
            wall: s.web,
        },
        Shape::Channel | Shape::Angle | Shape::Tee => ProfileShape::Outline(
            s.loops()
                .first()
                .map(|ring| ring.iter().map(|p| Point2::new(p[0], p[1])).collect())
                .unwrap_or_default(),
        ),
    }
}

impl Mapper<'_> {
    /// The columns and beams of a storey.
    pub(super) fn structure(&mut self, storey: ObjectId, level: f64) {
        for key in structural::KINDS {
            for object in archbuilder_model::spatial::children(self.snapshot, key, storey) {
                if self.cancel.is_cancelled() {
                    return;
                }
                if key == FOUNDATION {
                    self.footing(&object, storey, level);
                } else {
                    self.member(key, &object, storey, level);
                }
            }
        }
    }

    /// A foundation as an `IfcFooting`, a raft as an `IfcSlab` of type `BASESLAB`, a pile and the
    /// piles of a cap as `IfcPile`.
    fn footing(&mut self, object: &Object, storey: ObjectId, level: f64) {
        let parts =
            Foundation::from_values(&object.values).zip(structural::body(self.snapshot, object));
        let Some((d, body)) = parts else {
            return self.lose(reasons::NOT_EXPORTED, "IFCFOOTING", object);
        };
        let (kind, predefined, set) = match d.kind {
            FoundationKind::Isolated => (ElementKind::Footing, "PAD_FOOTING", FOOTING_SET),
            FoundationKind::Strip => (ElementKind::Footing, "STRIP_FOOTING", FOOTING_SET),
            FoundationKind::PileCap => (ElementKind::Footing, "PILE_CAP", FOOTING_SET),
            FoundationKind::Raft => (ElementKind::Slab, "BASESLAB", "Qto_SlabBaseQuantities"),
            FoundationKind::Pile => (ElementKind::Pile, "BORED", "Qto_PileBaseQuantities"),
        };
        // A cap is its own element and each of its piles another.
        let own = if d.kind == FoundationKind::PileCap {
            1
        } else {
            body.solids.len()
        };
        let (cap, piles) = body.solids.split_at(own.min(body.solids.len()));
        let Some(solid) = brep(cap, &WORLD, level) else {
            return self.lose(reasons::BODY_NOT_EXPORTED, "IFCFOOTING", object);
        };
        let id = object.id.as_u128();
        let mut element = Element::new(id, kind, &name_of(object), storey.as_u128());
        element.predefined_type = Some(predefined.to_owned());
        element.body = Some(solid);
        let volume = if d.kind == FoundationKind::PileCap {
            body.area * d.thickness
        } else {
            body.volume
        };
        element.quantity_sets.push(QuantitySet::new(
            set,
            vec![Quantity::new("NetVolume", QuantityValue::Volume(volume))],
        ));
        self.elements.push(element);
        self.exported += 1;
        for (k, pile) in piles.iter().enumerate() {
            let Some(solid) = brep([pile], &WORLD, level) else {
                return self.lose(reasons::BODY_NOT_EXPORTED, "IFCPILE", object);
            };
            let index = u32::try_from(k).unwrap_or(0);
            let mut element = Element::new(
                derived_id(id, PILE, index),
                ElementKind::Pile,
                &format!("{} {}", name_of(object), k + 1),
                storey.as_u128(),
            );
            element.predefined_type = Some("BORED".to_owned());
            element.body = Some(solid);
            self.elements.push(element);
            self.exported += 1;
        }
    }

    fn member(&mut self, key: &str, object: &Object, storey: ObjectId, level: f64) {
        let usage = Beam::from_values(&object.values).map(|b| b.usage);
        let (kind, predefined, set, quantities) = match (key, usage) {
            (COLUMN, _) => (
                ElementKind::Column,
                "COLUMN",
                "Pset_ColumnCommon",
                "Qto_ColumnBaseQuantities",
            ),
            (_, Some(BeamUsage::Brace | BeamUsage::Purlin | BeamUsage::Tie)) => (
                ElementKind::Member,
                match usage {
                    Some(BeamUsage::Brace) => "BRACE",
                    Some(BeamUsage::Purlin) => "PURLIN",
                    _ => "MEMBER",
                },
                "Pset_MemberCommon",
                "Qto_MemberBaseQuantities",
            ),
            _ => (
                ElementKind::Beam,
                if usage == Some(BeamUsage::Joist) {
                    "JOIST"
                } else {
                    "BEAM"
                },
                "Pset_BeamCommon",
                "Qto_BeamBaseQuantities",
            ),
        };
        let Some(body) = structural::body(self.snapshot, object) else {
            return self.lose(reasons::NOT_EXPORTED, "IFCBEAM", object);
        };
        let section = &body.section;
        let material = if section.material.is_empty() {
            section.class.name()
        } else {
            &section.material
        };
        let index = match kind {
            ElementKind::Column => 0,
            ElementKind::Member => 1,
            _ => 2,
        };
        let section_id = Beam::from_values(&object.values)
            .map(|b| b.section)
            .or_else(|| structural::Column::from_values(&object.values).map(|c| c.section))
            .unwrap_or(object.id);
        let type_id = derived_id(section_id.as_u128(), SECTION_TYPE, index);
        if !self.types.iter().any(|t| t.id == type_id) {
            let mut element_type = ElementType::new(type_id, kind, &section.name);
            element_type.predefined_type = Some(predefined.to_owned());
            element_type.profile = Some(Profile::new(&section.name, material, shape(section)));
            self.types.push(element_type);
        }
        let mut element = Element::new(
            object.id.as_u128(),
            kind,
            &name_of(object),
            storey.as_u128(),
        );
        element.predefined_type = Some(predefined.to_owned());
        element.element_type = Some(type_id);
        let (from, to, u) = body.frame;
        let axis = to - from;
        element.placement = Placement::new(Point3::new(from.x, from.y, from.z - level), axis, u);
        let mut loops = section.loops().into_iter();
        let outer = loops.next().unwrap_or_default();
        element.body = Some(Body::Extrusion {
            outer: profile(&outer, true),
            holes: loops.map(|h| profile(&h, false)).collect(),
            direction: Vector3::z(),
            depth: axis.norm(),
        });
        psets::attach(&mut element, set, vec![psets::flag("LoadBearing", true)]);
        element.quantity_sets.push(QuantitySet::new(
            quantities,
            vec![
                Quantity::new("Length", QuantityValue::Length(body.length)),
                Quantity::new("CrossSectionArea", QuantityValue::Area(body.area)),
                Quantity::new("NetVolume", QuantityValue::Volume(body.volume)),
                Quantity::new("NetWeight", QuantityValue::Weight(body.mass())),
            ],
        ));
        self.elements.push(element);
        self.exported += 1;
    }
}
