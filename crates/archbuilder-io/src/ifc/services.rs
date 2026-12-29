//! Building services: a run is one segment (duct, pipe or cable carrier) with its swept body as
//! one faceted B-rep, and each system an `IfcDistributionSystem` of its written parts.

use arc_base::ObjectId;
use arc_base::id::Identifier;
use arc_base::math::Point3;
use arc_doc::Snapshot;
use arc_io_ifc::write::{
    Element, ElementKind, FlowDirection, Group, GroupKind, Port, Quantity, QuantitySet,
    QuantityValue, WriteModel,
};
use archbuilder_model::loads;
use archbuilder_model::network::{self, FittingKind, Network};
use archbuilder_model::run::{self, Class, Derived, Domain, Shape};
use archbuilder_model::{fitting, hanger, spatial, types};

use super::{Mapper, WORLD, brep, name_of};
use crate::error::reasons;

/// The number of the hangers among the derived parts of a run.
const HANGERS: usize = 900;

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
            self.hangers(&object, &d, storey, level);
        }
    }

    /// The hangers of a run: one member with the rods up to the structure above. The writer has no
    /// accessory, so it says what it is as its object type.
    fn hangers(&mut self, object: &arc_doc::Object, d: &Derived, storey: ObjectId, level: f64) {
        if hanger::of_run(self.snapshot, d.id).is_empty() {
            return;
        }
        let body = hanger::solids(self.snapshot, d.id)
            .ok()
            .and_then(|solids| brep(&solids, &WORLD, level));
        let Some(body) = body else {
            return self.lose(reasons::BODY_NOT_EXPORTED, "IFCMEMBER", object);
        };
        let mut element = Element::new(
            derived_id(object.id.as_u128(), HANGERS),
            ElementKind::Member,
            &format!("{} hangers", name_of(object)),
            storey.as_u128(),
        );
        element.predefined_type = Some("HANGER".to_owned());
        element.body = Some(body);
        self.elements.push(element);
    }

    /// The thermal zones as `IfcZone` groups of their rooms' spaces.
    fn zones(&mut self, model: &mut WriteModel) {
        let written: std::collections::BTreeSet<u128> =
            model.elements.iter().map(|e| e.id).collect();
        let mut zones: Vec<(String, u128, Vec<u128>)> = Vec::new();
        for (room, (record, space)) in loads::spaces(self.snapshot) {
            let Some(name) = space.zone.filter(|_| written.contains(&room.as_u128())) else {
                continue;
            };
            match zones.iter_mut().find(|z| loads::same_zone(&z.0, &name)) {
                Some(zone) => zone.2.push(room.as_u128()),
                None => zones.push((name, derived_id(record.as_u128(), 1), vec![room.as_u128()])),
            }
        }
        for (name, id, members) in zones {
            let mut group = Group::new(id, &name, members);
            group.kind = GroupKind::Zone;
            model.groups.push(group);
        }
    }

    /// The derived fittings, the ports of what is joined with their connections, and each system
    /// as an `IfcDistributionSystem` of the parts that are in the file.
    pub(super) fn systems(&mut self, model: &mut WriteModel) {
        self.zones(model);
        let network = Network::of(self.snapshot);
        if network.ports.is_empty() {
            return;
        }
        let joints = fitting::joints(self.snapshot);
        for fitting in &network.fittings {
            let Some(storey) = network
                .runs
                .iter()
                .find(|d| d.id == fitting.run)
                .and_then(|d| d.storey)
            else {
                continue;
            };
            let kind = match fitting.domain {
                Domain::Duct => ElementKind::DuctFitting,
                Domain::Pipe => ElementKind::PipeFitting,
                Domain::Tray | Domain::Conduit => ElementKind::CableCarrierFitting,
            };
            let (predefined, name) = match fitting.kind {
                FittingKind::Elbow => ("BEND", "Elbow"),
                FittingKind::Tee => ("JUNCTION", "Tee"),
                FittingKind::Transition => ("TRANSITION", "Transition"),
            };
            // The body of a bend within a run is part of the mitered sweep of the run.
            let mut element = Element::new(
                derived_id(fitting.run.as_u128(), 1000 + fitting.index),
                kind,
                &format!("{name} {}", fitting.index + 1),
                storey.as_u128(),
            );
            element.predefined_type = Some(predefined.to_owned());
            let level = spatial::get(self.snapshot, storey)
                .map_or(0.0, |s| spatial::storey_elevation(self.snapshot, &s));
            element.body = joints
                .iter()
                .find(|j| j.fitting == Some((fitting.run, fitting.index)))
                .and_then(|j| j.solids().ok())
                .filter(|solids| !solids.is_empty())
                .and_then(|solids| brep(&solids, &WORLD, level));
            model.elements.push(element);
            self.exported += 1;
        }
        connect(self.snapshot, &network, model);
        let written: std::collections::BTreeSet<u128> =
            model.elements.iter().map(|e| e.id).collect();
        let connected = network.connected();
        for system in spatial::objects(self.snapshot, types::SYSTEM) {
            let Some(record) = run::System::of(&system) else {
                continue;
            };
            let own: Vec<ObjectId> = network
                .runs
                .iter()
                .filter(|d| d.run.system == Some(system.id))
                .map(|d| d.id)
                .collect();
            // The runs of the system, what is joined to them that is not another run, and their
            // fittings.
            let members: Vec<u128> = connected
                .iter()
                .filter(|set| own.iter().any(|id| set.contains(id)))
                .flatten()
                .filter(|id| own.contains(id) || !network.runs.iter().any(|d| d.id == **id))
                .map(|id| id.as_u128())
                .chain(
                    network
                        .fittings
                        .iter()
                        .filter(|f| own.contains(&f.run))
                        .map(|f| derived_id(f.run.as_u128(), 1000 + f.index)),
                )
                .filter(|id| written.contains(id))
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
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

/// A stable identifier for the `index`th thing derived from `element`.
fn derived_id(element: u128, index: usize) -> u128 {
    element
        .wrapping_add((index as u128 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15_F39C_C060_5CED_C835))
}

/// Gives the written element of `element` a port at `point` (project coordinates).
fn port(
    snapshot: &Snapshot,
    model: &mut WriteModel,
    (element, index, point): (ObjectId, usize, [f64; 3]),
    (domain, flow): (&str, FlowDirection),
) -> Option<u128> {
    let level = spatial::get(snapshot, element)
        .and_then(|o| o.header.owner)
        .and_then(|s| spatial::get(snapshot, s))
        .map_or(0.0, |s| spatial::storey_elevation(snapshot, &s));
    let written = model
        .elements
        .iter_mut()
        .find(|e| e.id == element.as_u128())?;
    let placement = written.placement;
    let (x, z) = (placement.ref_direction, placement.axis);
    let y = z.cross(&x);
    let d = Point3::new(point[0], point[1], point[2] - level) - placement.origin;
    let local = Point3::new(d.dot(&x), d.dot(&y), d.dot(&z));
    let id = derived_id(element.as_u128(), index);
    let mut made = Port::new(id, &format!("Port {}", index + 1), local);
    made.flow = flow;
    made.predefined_type = Some(domain.to_uppercase());
    written.ports.push(made);
    Some(id)
}

/// The ports of the ends and connectors of `network`, and the connections between those that
/// meet; a run that ends on another gives that one a port where they meet.
fn connect(snapshot: &Snapshot, network: &Network, model: &mut WriteModel) {
    let flows: std::collections::BTreeMap<(ObjectId, usize), FlowDirection> =
        network::equipment(snapshot)
            .into_iter()
            .flat_map(|(id, connectors, _)| {
                connectors.into_iter().enumerate().map(move |(i, c)| {
                    let flow = match c.flow.as_str() {
                        "in" => FlowDirection::Sink,
                        "out" => FlowDirection::Source,
                        _ => FlowDirection::SourceAndSink,
                    };
                    ((id, i), flow)
                })
            })
            .collect();
    let ids: Vec<Option<u128>> = network
        .ports
        .iter()
        .map(|p| {
            let flow = if p.connector {
                flows
                    .get(&(p.element, p.index))
                    .copied()
                    .unwrap_or_default()
            } else {
                FlowDirection::NotDefined
            };
            port(
                snapshot,
                model,
                (p.element, p.index, p.point),
                (p.domain, flow),
            )
        })
        .collect();
    let id = |i: usize| ids.get(i).copied().flatten();
    for (i, j) in &network.links {
        if let (Some(a), Some(b)) = (id(*i), id(*j)) {
            model.connections.push((a, b));
        }
    }
    for (k, (i, main)) in network.tees.iter().enumerate() {
        let Some(p) = network.ports.get(*i) else {
            continue;
        };
        let at = (*main, 2 + k, p.point);
        if let (Some(a), Some(b)) = (
            id(*i),
            port(snapshot, model, at, (p.domain, FlowDirection::NotDefined)),
        ) {
            model.connections.push((a, b));
        }
    }
}
