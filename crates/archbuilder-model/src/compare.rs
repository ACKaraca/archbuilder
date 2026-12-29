//! The figures a design is held against others by: area, cost, energy and carbon of the model as it
//! is shown. Worked out, never stored.

use arc_doc::Snapshot;

use crate::performance::{self, Settings};
use crate::targets::{self, Targets};
use crate::types::MASS;
use crate::{design_option, mass, spatial, work_item};

/// The figures of a model; areas in square meters.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Figures {
    /// The most storeys above the ground in one building.
    pub storeys: usize,
    /// What the buildings stand on.
    pub footprint: f64,
    /// The area of all storeys, with the masses of an option or, without walls, of all masses.
    pub area: f64,
    /// The area of the rooms.
    pub net: f64,
    /// Whether masses are in the areas.
    pub of_masses: bool,
    /// The priced items of the bill together; `None` without one.
    pub cost: Option<f64>,
    /// The energy bought in a year for each square meter of the rooms, in kilowatt hours; `None`
    /// without enclosed rooms.
    pub energy: Option<f64>,
    /// The carbon dioxide of the materials in kilograms; `None` without any.
    pub carbon: Option<f64>,
    /// The carbon dioxide of the energy of one year in kilograms; `None` without enclosed rooms.
    pub yearly: Option<f64>,
}

/// The figures of `snapshot`.
#[must_use]
pub fn figures(snapshot: &Snapshot) -> Figures {
    let ratios = targets::ratios(snapshot, &Targets::of(snapshot));
    let mut out = Figures {
        storeys: ratios.high,
        footprint: ratios.footprint,
        area: ratios.storeys.iter().map(|s| s.built).sum(),
        net: ratios.storeys.iter().map(|s| s.net).sum(),
        ..Figures::default()
    };
    // Masses count where they are all there is, and where they are what an option proposes; others
    // beside walls are the buildings around.
    let alone = out.area <= 0.0;
    let masses: Vec<_> = spatial::objects(snapshot, MASS)
        .iter()
        .filter(|o| mass::Mass::from_values(&o.values).is_some_and(|m| !m.void))
        .filter(|o| alone || design_option::own(snapshot, o).is_some())
        .cloned()
        .collect();
    let masses: Vec<&arc_doc::Object> = masses.iter().map(AsRef::as_ref).collect();
    let plans: Vec<f64> = mass::plans(snapshot, &masses)
        .iter()
        .map(|(_, _, region)| crate::bodies::area(region))
        .collect();
    out.of_masses = !plans.is_empty();
    out.storeys = out.storeys.max(plans.len());
    out.footprint += plans.first().copied().unwrap_or(0.0);
    out.area += plans.iter().sum::<f64>();
    let amounts: Vec<f64> = work_item::lines(snapshot)
        .iter()
        .filter(|l| l.item.price > 0.0)
        .filter_map(work_item::Line::amount)
        .collect();
    out.cost = (!amounts.is_empty()).then(|| amounts.iter().sum());
    let settings = Settings::of(snapshot);
    let (year, rooms) = performance::energy(snapshot, &settings);
    if !rooms.is_empty() {
        out.energy = Some(year.intensity(&settings));
        out.yearly = Some(year.carbon(&settings));
    }
    let carbon: f64 = performance::carbon(snapshot).iter().map(|m| m.carbon).sum();
    out.carbon = (carbon > 0.0).then_some(carbon);
    out
}
