//! Concept masses: an outline drawn up by a height from a storey. A mass is a study volume, not
//! a building element; the floors it would hold are read from the storeys inside its height.

use arc_base::{ObjectId, Result};
use arc_doc::{Object, Snapshot, Value};
use arc_geom::Polyhedron;

use crate::floor::Boundary;
use crate::spatial;
use crate::types::{self, mass as field};

/// The least and greatest height of a mass, in meters.
pub const HEIGHT_RANGE: (f64, f64) = (0.5, 1000.0);
/// A storey closer than this to the top of a mass holds no floor of it.
const LEAST_STOREY: f64 = 0.1;

/// The authored fields of a mass.
#[derive(Debug, Clone, PartialEq)]
pub struct Mass {
    /// The name.
    pub name: String,
    /// The outline `[x, y]` in meters, closed implicitly.
    pub points: Vec<[f64; 2]>,
    /// The height, in meters.
    pub height: f64,
    /// The base above the storey's level, in meters.
    pub offset: f64,
}

impl Mass {
    /// The mass stored in `values`.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        Some(Self {
            name: types::text(values, field::NAME)
                .unwrap_or_default()
                .to_owned(),
            points: crate::topo::rows::<2>(values, field::POINTS, crate::topo::MAX_CORNERS)?,
            height: types::meters(values, field::HEIGHT)?,
            offset: types::meters(values, field::OFFSET).unwrap_or(0.0),
        })
    }

    /// The record's values.
    #[must_use]
    pub fn values(&self) -> Vec<Option<Value>> {
        let mut out = vec![None; field::PINNED + 1];
        out[field::NAME] = Some(Value::String(self.name.clone()));
        out[field::POINTS] = Some(crate::topo::list(&self.points));
        out[field::HEIGHT] = Some(types::length(self.height));
        out[field::OFFSET] = Some(types::length(self.offset));
        out
    }

    /// The area of the outline, in square meters.
    #[must_use]
    pub fn footprint(&self) -> f64 {
        let n = self.points.len();
        let twice: f64 = (0..n)
            .filter_map(|i| Some((self.points.get(i)?, self.points.get((i + 1) % n)?)))
            .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
            .sum();
        twice.abs() / 2.0
    }

    /// The prism, its base at `base`.
    ///
    /// # Errors
    /// An outline that crosses itself or encloses nothing.
    pub fn solid(&self, base: f64) -> Result<Polyhedron> {
        Boundary::polygons(vec![self.points.clone()]).solid(base + self.height, self.height)
    }
}

/// The elevation of the mass's base.
#[must_use]
pub fn base(snapshot: &Snapshot, object: &Object, mass: &Mass) -> f64 {
    let storey = object
        .header
        .owner
        .and_then(|id| spatial::get(snapshot, id));
    storey.map_or(0.0, |s| spatial::storey_elevation(snapshot, &s)) + mass.offset
}

/// The storeys that hold a floor of the mass, with their elevations, from the lowest.
#[must_use]
pub fn floors(snapshot: &Snapshot, object: &Object) -> Vec<(ObjectId, f64)> {
    let Some(mass) = Mass::from_values(&object.values) else {
        return Vec::new();
    };
    let building = object
        .header
        .owner
        .and_then(|id| spatial::get(snapshot, id))
        .and_then(|s| s.header.owner);
    let Some(building) = building else {
        return Vec::new();
    };
    let low = base(snapshot, object, &mass);
    spatial::storeys(snapshot, building)
        .into_iter()
        .map(|s| (s.storey.id, spatial::storey_elevation(snapshot, &s.storey)))
        .filter(|(_, e)| *e >= low - 1.0e-6 && *e < low + mass.height - LEAST_STOREY)
        .collect()
}
