//! Columns as `IfcColumn`, beams and purlins, ties and braces as `IfcBeam` or `IfcMember`: each an
//! extrusion of its section with a type that carries the section as a material profile set.

use arc_base::ObjectId;
use arc_base::id::Identifier;
use arc_base::math::{Point2, Point3, Vector3};
use arc_doc::Object;
use arc_io_ifc::write::{
    BarDimensions, Body, Element, ElementKind, ElementType, Placement, Profile, ProfileShape,
    Quantity, QuantitySet, QuantityValue, derived_id, role,
};
use archbuilder_model::connection;
use archbuilder_model::foundation::{Foundation, FoundationKind};
use archbuilder_model::framing::{self, Role};
use archbuilder_model::profile::{Section, Shape};
use archbuilder_model::rebar::{self, BarLayout, Rebar};
use archbuilder_model::structural::{self, Beam, BeamUsage};
use archbuilder_model::types::{BEAM_SYSTEM, COLUMN, CONNECTION, FOUNDATION, REBAR, TRUSS};

use super::{Mapper, WORLD, brep, name_of, profile, psets};
use crate::error::reasons;

/// The role of the type of a section in [`derived_id`]; the index is the kind of its occurrences.
const SECTION_TYPE: u32 = role::CALLER_FIRST + 16;

/// The role of a pile of a cap in [`derived_id`].
const PILE: u32 = role::CALLER_FIRST + 17;
/// The role of a member of a beam system or truss in [`derived_id`].
const PIECE: u32 = role::CALLER_FIRST + 18;
/// The role of a further plate of a connection in [`derived_id`].
const PLATE: u32 = role::CALLER_FIRST + 20;
/// The role of a bar of a set in [`derived_id`].
const BAR: u32 = role::CALLER_FIRST + 19;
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
        // The holes of a slab unit are in the bodies, not in its named profile.
        Shape::Channel | Shape::Angle | Shape::Tee | Shape::Deck | Shape::Cored => {
            ProfileShape::Outline(
                s.loops()
                    .first()
                    .map(|ring| ring.iter().map(|p| Point2::new(p[0], p[1])).collect())
                    .unwrap_or_default(),
            )
        }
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
                if key == CONNECTION {
                    self.connection(&object, storey, level);
                } else if key == REBAR {
                    self.reinforcement(&object, storey, level);
                } else if key == BEAM_SYSTEM || key == TRUSS {
                    self.framing(&object, storey, level);
                } else if key == FOUNDATION {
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
            FoundationKind::RetainingWall => {
                (ElementKind::Wall, "SOLIDWALL", "Qto_WallBaseQuantities")
            }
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

    /// The plates of a connection, each an `IfcPlate`; the schema writer has no fasteners, so the
    /// bolts are reported.
    fn connection(&mut self, object: &Object, storey: ObjectId, level: f64) {
        let Some(parts) = connection::parts(self.snapshot, object) else {
            return self.lose(reasons::NOT_EXPORTED, "IFCPLATE", object);
        };
        // Several plates are one assembly, as they come from the shop.
        let assembly = parts.plates.len() > 1;
        if assembly {
            self.elements.push(Element::new(
                object.id.as_u128(),
                ElementKind::ElementAssembly,
                &name_of(object),
                storey.as_u128(),
            ));
        }
        for (k, plate) in (0_u32..).zip(&parts.plates) {
            let Some(solid) = brep(&plate.solids, &WORLD, level) else {
                return self.lose(reasons::BODY_NOT_EXPORTED, "IFCPLATE", object);
            };
            let id = object.id.as_u128();
            let (id, name) = if !assembly {
                (id, name_of(object))
            } else {
                (
                    derived_id(id, PLATE, k),
                    format!("{} {}", name_of(object), k + 1),
                )
            };
            let mut element = Element::new(id, ElementKind::Plate, &name, storey.as_u128());
            element.body = Some(solid);
            element.host = assembly.then_some(object.id.as_u128());
            self.elements.push(element);
            self.exported += 1;
        }
        if parts.bolts.is_empty() {
            return;
        }
        self.lose(reasons::BOLTS_NOT_EXPORTED, "IFCMECHANICALFASTENER", object);
    }

    /// Each bar of a set as an `IfcReinforcingBar` with its diameter and cut length.
    fn reinforcement(&mut self, object: &Object, storey: ObjectId, level: f64) {
        let set = Rebar::from_values(&object.values);
        let list = rebar::bars(self.snapshot, object);
        let Some(set) = set.filter(|_| !list.is_empty()) else {
            return self.lose(reasons::NOT_EXPORTED, "IFCREINFORCINGBAR", object);
        };
        let area = std::f64::consts::PI * set.diameter * set.diameter / 4.0;
        for (k, bar) in list.iter().enumerate() {
            let segments = rebar::bar_solids(bar, set.diameter);
            let solids: Vec<_> = segments.iter().flat_map(|s| &s.solids).collect();
            let Some(solid) = brep(solids, &WORLD, level) else {
                return self.lose(reasons::BODY_NOT_EXPORTED, "IFCREINFORCINGBAR", object);
            };
            let index = u32::try_from(k).unwrap_or(0);
            let mut element = Element::new(
                derived_id(object.id.as_u128(), BAR, index),
                ElementKind::ReinforcingBar,
                &format!("{} {}", name_of(object), k + 1),
                storey.as_u128(),
            );
            let predefined = if set.layout == BarLayout::Ties {
                "LIGATURE"
            } else {
                "MAIN"
            };
            element.predefined_type = Some(predefined.to_owned());
            element.body = Some(solid);
            element.bar = Some(BarDimensions::new(set.diameter, area, bar.length));
            element.quantity_sets.push(QuantitySet::new(
                "Qto_ReinforcingElementBaseQuantities",
                vec![
                    Quantity::new("Length", QuantityValue::Length(bar.length)),
                    Quantity::new(
                        "Weight",
                        QuantityValue::Weight(bar.length * area * rebar::DENSITY),
                    ),
                ],
            ));
            self.elements.push(element);
            self.exported += 1;
        }
    }

    /// The members of a beam system as joists; a truss as an `IfcElementAssembly` of its chords
    /// and web members.
    fn framing(&mut self, object: &Object, storey: ObjectId, level: f64) {
        let pieces = framing::pieces(self.snapshot, object);
        if pieces.is_empty() {
            return self.lose(reasons::NOT_EXPORTED, "IFCBEAM", object);
        }
        let id = object.id.as_u128();
        let assembly = pieces.iter().any(|p| p.role != Role::Joist);
        let truss = pieces.iter().any(|p| p.role == Role::Chord);
        if assembly {
            let mut element = Element::new(
                id,
                ElementKind::ElementAssembly,
                &name_of(object),
                storey.as_u128(),
            );
            element.predefined_type = Some(if truss { "TRUSS" } else { "NOTDEFINED" }.to_owned());
            self.elements.push(element);
        }
        for (k, piece) in pieces.iter().enumerate() {
            let Some(body) = framing::piece_body(self.snapshot, piece) else {
                return self.lose(reasons::BODY_NOT_EXPORTED, "IFCMEMBER", object);
            };
            let (kind, predefined, set) = match piece.role {
                Role::Joist => (ElementKind::Beam, "JOIST", "Qto_BeamBaseQuantities"),
                Role::Chord => (ElementKind::Member, "CHORD", "Qto_MemberBaseQuantities"),
                Role::Web | Role::Nogging => {
                    (ElementKind::Member, "MEMBER", "Qto_MemberBaseQuantities")
                }
                Role::Rafter => (ElementKind::Member, "RAFTER", "Qto_MemberBaseQuantities"),
                Role::Purlin => (ElementKind::Member, "PURLIN", "Qto_MemberBaseQuantities"),
                Role::Post => (ElementKind::Member, "POST", "Qto_MemberBaseQuantities"),
                Role::Stud => (ElementKind::Member, "STUD", "Qto_MemberBaseQuantities"),
                Role::Plate => (ElementKind::Member, "PLATE", "Qto_MemberBaseQuantities"),
                Role::Ridge | Role::Hip => (ElementKind::Beam, "BEAM", "Qto_BeamBaseQuantities"),
                Role::Plank => (ElementKind::Beam, "HOLLOWCORE", "Qto_BeamBaseQuantities"),
                Role::Sheet => (ElementKind::Plate, "SHEET", "Qto_PlateBaseQuantities"),
                Role::Header => (ElementKind::Beam, "LINTEL", "Qto_BeamBaseQuantities"),
            };
            let index = u32::try_from(k).unwrap_or(0);
            let mut element = Element::new(
                derived_id(id, PIECE, index),
                kind,
                &format!("{} {}", name_of(object), k + 1),
                storey.as_u128(),
            );
            element.predefined_type = Some(predefined.to_owned());
            element.host = assembly.then_some(id);
            self.prismatic(element, piece.section, &body, set, level);
        }
    }

    /// Writes a member: its section's type, its extrusion (its faces where it is bent or leans)
    /// and its base quantities.
    fn prismatic(
        &mut self,
        mut element: Element,
        section_id: ObjectId,
        body: &structural::Body,
        quantities: &str,
        level: f64,
    ) {
        let section = &body.section;
        let material = if section.material.is_empty() {
            section.class.name()
        } else {
            &section.material
        };
        let kind = element.kind;
        let index = match kind {
            ElementKind::Column => 0,
            ElementKind::Member => 1,
            _ => 2,
        };
        let type_id = derived_id(section_id.as_u128(), SECTION_TYPE, index);
        if !self.types.iter().any(|t| t.id == type_id) {
            let mut element_type = ElementType::new(type_id, kind, &section.name);
            element_type.predefined_type = element.predefined_type.clone();
            element_type.profile = Some(Profile::new(&section.name, material, shape(section)));
            self.types.push(element_type);
        }
        element.element_type = Some(type_id);
        let (from, to, u) = body.frame;
        let axis = to - from;
        if body.path.is_empty() && !body.shaped {
            element.placement =
                Placement::new(Point3::new(from.x, from.y, from.z - level), axis, u);
            let mut loops = section.loops().into_iter();
            let outer = loops.next().unwrap_or_default();
            element.body = Some(Body::Extrusion {
                outer: profile(&outer, true),
                holes: loops.map(|h| profile(&h, false)).collect(),
                direction: Vector3::z(),
                depth: axis.norm(),
            });
        } else {
            // A bent beam, a leaning column with level ends, a capital, a hole: their faces.
            element.body = brep(&body.solids, &WORLD, level);
        }
        let mut measured = vec![
            Quantity::new("NetVolume", QuantityValue::Volume(body.volume)),
            Quantity::new("NetWeight", QuantityValue::Weight(body.mass())),
        ];
        // The quantity set of a plate has neither.
        if kind != ElementKind::Plate {
            measured.insert(
                0,
                Quantity::new("Length", QuantityValue::Length(body.length)),
            );
            measured.insert(
                1,
                Quantity::new("CrossSectionArea", QuantityValue::Area(body.area)),
            );
        }
        element
            .quantity_sets
            .push(QuantitySet::new(quantities, measured));
        self.elements.push(element);
        self.exported += 1;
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
            (
                _,
                Some(BeamUsage::Brace | BeamUsage::Purlin | BeamUsage::Tie | BeamUsage::Shoring),
            ) => (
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
                match usage {
                    Some(BeamUsage::Joist) => "JOIST",
                    Some(BeamUsage::Lintel) => "LINTEL",
                    _ => "BEAM",
                },
                "Pset_BeamCommon",
                "Qto_BeamBaseQuantities",
            ),
        };
        let Some(body) = structural::body(self.snapshot, object) else {
            let kind = if key == COLUMN {
                "IFCCOLUMN"
            } else {
                "IFCBEAM"
            };
            return self.lose(reasons::NOT_EXPORTED, kind, object);
        };
        let section_id = Beam::from_values(&object.values)
            .map(|b| b.section)
            .or_else(|| structural::Column::from_values(&object.values).map(|c| c.section))
            .unwrap_or(object.id);
        let mut element = Element::new(
            object.id.as_u128(),
            kind,
            &name_of(object),
            storey.as_u128(),
        );
        element.predefined_type = Some(predefined.to_owned());
        psets::attach(&mut element, set, vec![psets::flag("LoadBearing", true)]);
        self.prismatic(element, section_id, &body, quantities, level);
    }
}
