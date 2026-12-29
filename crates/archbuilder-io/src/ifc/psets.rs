//! Standard property sets with the data types of their IFC4 templates. A property is written
//! only when ArchBuilder knows its value and the value satisfies the rule of the template's
//! measure type (a positive length is greater than zero, a count is finite); a set with no
//! property is not written.

use arc_base::ObjectId;
use arc_base::id::Identifier;
use arc_doc::Snapshot;
use arc_io_ifc::write::{Element, Measure, Property, PropertySet, PropertyValue};
use archbuilder_model::phase::{self, Status};

/// The `Status` of `PEnum_ElementStatus` of every element of a phased document: what it is when
/// the work of the last phase is done. It goes into the element's common property set, or into one
/// of its own when the element has none.
pub(super) fn phase_status(snapshot: &Snapshot, elements: &mut [Element]) {
    let phases = phase::all(snapshot);
    let Some(last) = phases.len().checked_sub(1) else {
        return;
    };
    // Without a setting, the phasing of a view is that of the last phase.
    let Some(phasing) = phase::Phasing::of_values(snapshot, "", &[]) else {
        return;
    };
    let items: Vec<String> = ["NEW", "EXISTING", "DEMOLISH", "TEMPORARY"]
        .map(str::to_owned)
        .to_vec();
    for element in elements {
        let id = ObjectId::from_u128(element.id);
        // The covering of a painted region has the phase of its wall.
        let id = archbuilder_model::spatial::get(snapshot, id)
            .filter(|o| {
                archbuilder_model::spatial::type_of(snapshot, o.id).as_deref()
                    == Some(archbuilder_model::types::FACE_REGION)
            })
            .and_then(|o| archbuilder_model::face_region::Region::of(&o))
            .map_or(id, |region| region.host);
        let status = match phasing.status(snapshot, id) {
            Some(Status::New) if last > 0 => "NEW",
            Some(Status::Existing | Status::New) => "EXISTING",
            Some(Status::Demolished | Status::Past) => "DEMOLISH",
            Some(Status::Temporary) => "TEMPORARY",
            Some(Status::Future) | None => continue,
        };
        let property = Property::new(
            "Status",
            PropertyValue::Enumerated {
                enumeration: "PEnum_ElementStatus".to_owned(),
                items: items.clone(),
                values: vec![status.to_owned()],
            },
        );
        match element
            .property_sets
            .iter_mut()
            .find(|s| s.name.starts_with("Pset_") && s.name.ends_with("Common"))
        {
            Some(set) => set.properties.push(property),
            None => element
                .property_sets
                .push(PropertySet::new("ArchBuilder_Phasing", vec![property])),
        }
    }
}

/// A measure property; `None` when `value` breaks the rule of `measure`.
pub(super) fn measure(name: &str, measure: Measure, value: f64) -> Option<Property> {
    PropertyValue::measure(measure, value)
        .ok()
        .map(|v| Property::new(name, v))
}

/// A count property (`IfcCountMeasure`) of `n`.
pub(super) fn count(name: &str, n: usize) -> Option<Property> {
    measure(
        name,
        Measure::Count,
        f64::from(u32::try_from(n).unwrap_or(u32::MAX)),
    )
}

/// An `IfcBoolean` property.
pub(super) fn flag(name: &str, value: bool) -> Option<Property> {
    Some(Property::new(name, PropertyValue::Boolean(value)))
}

/// The `FireRating` of `object`, whose minutes are at `slot`: a label, which the sets of walls,
/// doors and windows have in common.
pub(super) fn fire_rating(object: &arc_doc::Object, slot: usize) -> Option<Property> {
    let minutes = archbuilder_model::egress::rating(object, slot)?;
    PropertyValue::label(&minutes.to_string())
        .ok()
        .map(|v| Property::new("FireRating", v))
}

/// An `IfcIdentifier` property; `None` for an empty text or one the type refuses.
pub(super) fn identifier(name: &str, text: &str) -> Option<Property> {
    if text.is_empty() {
        return None;
    }
    PropertyValue::identifier(text)
        .ok()
        .map(|v| Property::new(name, v))
}

/// Adds the set `name` of the known `properties` to `element`; nothing when none is known.
pub(super) fn attach(element: &mut Element, name: &str, properties: Vec<Option<Property>>) {
    let properties: Vec<Property> = properties.into_iter().flatten().collect();
    if !properties.is_empty() {
        element
            .property_sets
            .push(PropertySet::new(name, properties));
    }
}
