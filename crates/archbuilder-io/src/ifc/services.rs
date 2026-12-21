//! Building services: a run is one segment (duct, pipe or cable carrier) with its swept body as
//! one faceted B-rep, and each system an `IfcDistributionSystem` of its written parts.

use arc_base::ObjectId;
use arc_base::id::Identifier;
use arc_io_ifc::write::{
    Element, ElementKind, Group, GroupKind, Quantity, QuantitySet, QuantityValue, WriteModel,
};
use archbuilder_model::run::{self, Class, Domain, Shape};
use archbuilder_model::{spatial, types};

use super::{Mapper, WORLD, brep, name_of};
use crate::error::reasons;

/// The `IfcDistributionSystemEnum` value of a system class.
const fn predefined(class: Class) -> &'static str {
    match class {
        Class::Supply | Class::Return | Class::Outside => "VENTILATION",
        Class::Exhaust => "EXHAUST",
        Class::ColdWater => "DOMESTICCOLDWATER",
        Class::HotWater | Class::Circulation => "DOMESTICHOTWATER",
        Class::HeatingSupply | Class::HeatingReturn => "HEATING",
        Class::ChilledSupply | Class::ChilledReturn => "CHILLEDWATER",
        Class::Soil => "DRAINAGE",
        Class::Rain => "RAINWATER",
        Class::Vent => "VENT",
        Class::Gas => "GAS",
        Class::Fire => "FIREPROTECTION",
        Class::Power => "ELECTRICAL",
        Class::Lighting => "LIGHTING",
        Class::Data => "DATA",
        Class::FireAlarm => "SIGNAL",
    }
}

impl Mapper<'_> {
    /// The services of one storey.
    pub(super) fn services(&mut self, storey: ObjectId, level: f64) {
        for object in spatial::children(self.snapshot, types::RUN, storey) {
            let Some(d) = run::derived(self.snapshot, &object) else {
                self.lose(reasons::NOT_EXPORTED, "IFCDISTRIBUTIONFLOWELEMENT", &object);
                continue;
            };
            let (kind, entity, predefined_type, set) = match d.run.domain {
                Domain::Duct => (
                    ElementKind::DuctSegment,
                    "IFCDUCTSEGMENT",
                    "RIGIDSEGMENT",
                    "Qto_DuctSegmentBaseQuantities",
                ),
                Domain::Pipe => (
                    ElementKind::PipeSegment,
                    "IFCPIPESEGMENT",
                    "RIGIDSEGMENT",
                    "Qto_PipeSegmentBaseQuantities",
                ),
                Domain::Tray | Domain::Conduit => (
                    ElementKind::CableCarrierSegment,
                    "IFCCABLECARRIERSEGMENT",
                    match (d.run.domain, d.run.shape) {
                        (Domain::Conduit, _) => "CONDUITSEGMENT",
                        (_, Shape::Ladder) => "CABLELADDERSEGMENT",
                        _ => "CABLETRAYSEGMENT",
                    },
                    "Qto_CableCarrierSegmentBaseQuantities",
                ),
            };
            let mut element = Element::new(
                object.id.as_u128(),
                kind,
                &name_of(&object),
                storey.as_u128(),
            );
            element.predefined_type = Some(predefined_type.to_owned());
            element.body = d
                .run
                .solids(d.base)
                .ok()
                .and_then(|solids| brep(&solids, &WORLD, level));
            if element.body.is_none() {
                self.lose(reasons::BODY_NOT_EXPORTED, entity, &object);
            }
            element.quantity_sets.push(QuantitySet::new(
                set,
                vec![Quantity::new(
                    "Length",
                    QuantityValue::Length(d.run.length()),
                )],
            ));
            self.elements.push(element);
            self.exported += 1;
        }
    }

    /// Each system as an `IfcDistributionSystem` of the parts that are in the file.
    pub(super) fn systems(&mut self, model: &mut WriteModel) {
        let written: std::collections::BTreeSet<u128> =
            model.elements.iter().map(|e| e.id).collect();
        for system in spatial::objects(self.snapshot, types::SYSTEM) {
            let Some(record) = run::System::of(&system) else {
                continue;
            };
            let members: Vec<u128> = spatial::objects(self.snapshot, types::RUN)
                .iter()
                .filter(|o| {
                    run::Run::from_values(&o.values).is_some_and(|r| r.system == Some(system.id))
                })
                .map(|o| o.id.as_u128())
                .filter(|id| written.contains(id))
                .collect();
            if members.is_empty() {
                self.lose(reasons::NOT_EXPORTED, "IFCDISTRIBUTIONSYSTEM", &system);
                continue;
            }
            let mut group = Group::new(system.id.as_u128(), &record.name, members);
            group.kind = GroupKind::DistributionSystem {
                predefined_type: Some(predefined(record.class).to_owned()),
            };
            model.groups.push(group);
        }
    }
}
