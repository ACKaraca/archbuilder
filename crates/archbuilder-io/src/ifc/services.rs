//! Building services: a pipe run is an `IfcPipeSegment` with its swept body as one faceted B-rep.
//! Ducts, trays and conduits have no entity in the writer yet and are named in the loss report.

use arc_base::ObjectId;
use arc_base::id::Identifier;
use arc_io_ifc::write::{Element, ElementKind, Quantity, QuantitySet, QuantityValue};
use archbuilder_model::run::{self, Domain};
use archbuilder_model::{spatial, types};

use super::{Mapper, WORLD, brep, name_of};
use crate::error::reasons;

impl Mapper<'_> {
    /// The services of one storey.
    pub(super) fn services(&mut self, storey: ObjectId, level: f64) {
        for object in spatial::children(self.snapshot, types::RUN, storey) {
            let kind = run::Run::from_values(&object.values).map(|r| r.domain);
            let entity = match kind {
                Some(Domain::Duct) => "IFCDUCTSEGMENT",
                Some(Domain::Pipe) => "IFCPIPESEGMENT",
                Some(Domain::Tray | Domain::Conduit) => "IFCCABLECARRIERSEGMENT",
                None => "IFCDISTRIBUTIONFLOWELEMENT",
            };
            let Some(d) = run::derived(self.snapshot, &object) else {
                self.lose(reasons::NOT_EXPORTED, entity, &object);
                continue;
            };
            let body = d
                .run
                .solids(d.base)
                .ok()
                .and_then(|solids| brep(&solids, &WORLD, level));
            if d.run.domain != Domain::Pipe {
                self.lose(reasons::NOT_EXPORTED, entity, &object);
                continue;
            }
            let mut element = Element::new(
                object.id.as_u128(),
                ElementKind::PipeSegment,
                &name_of(&object),
                storey.as_u128(),
            );
            element.predefined_type = Some("RIGIDSEGMENT".to_owned());
            if body.is_none() {
                self.lose(reasons::BODY_NOT_EXPORTED, entity, &object);
            }
            element.body = body;
            element.quantity_sets.push(QuantitySet::new(
                "Qto_PipeSegmentBaseQuantities",
                vec![Quantity::new(
                    "Length",
                    QuantityValue::Length(d.run.length()),
                )],
            ));
            self.elements.push(element);
            self.exported += 1;
        }
    }
}
