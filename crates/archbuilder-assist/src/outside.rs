//! What is built onto or beside a house: garages, terraces, pools and garden walls. Each is a
//! selection set whose name tells what it is, so that what works on the house itself can leave
//! its parts alone, and so that it can be changed and removed as one.

use std::collections::BTreeSet;

use arc_base::ObjectId;
use arc_doc::Snapshot;
use archbuilder_model::floor::Floor;
use archbuilder_model::{selection, spatial, types};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What the names of the sets start with, in English and in Turkish.
const MARK: [&str; 2] = ["Outbuilding: ", "Ek yapı: "];

/// What an outbuilding is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A closed garage with a door for cars, a room and a driveway to the street.
    Garage,
    /// A roof on posts for a car, with a driveway to the street.
    Carport,
    /// A paved place in front of a room, with a door to it.
    Terrace,
    /// A terrace with a roof on posts.
    Veranda,
    /// A pool in the garden.
    Pool,
    /// A low wall that stands free in the garden, along a side of the house.
    GardenWall,
    /// A wall on the plot line, open where paths and driveways cross it.
    BoundaryWall,
}

impl Kind {
    const ALL: [Self; 7] = [
        Self::Garage,
        Self::Carport,
        Self::Terrace,
        Self::Veranda,
        Self::Pool,
        Self::GardenWall,
        Self::BoundaryWall,
    ];

    /// Its name in the language of the model.
    #[must_use]
    pub fn name(self, turkish: bool) -> &'static str {
        let (en, tr) = match self {
            Self::Garage => ("Garage", "Garaj"),
            Self::Carport => ("Carport", "Araç sundurması"),
            Self::Terrace => ("Terrace", "Teras"),
            Self::Veranda => ("Veranda", "Veranda"),
            Self::Pool => ("Pool", "Havuz"),
            Self::GardenWall => ("Garden wall", "Bahçe duvarı"),
            Self::BoundaryWall => ("Boundary wall", "Sınır duvarı"),
        };
        if turkish { tr } else { en }
    }
}

/// An outbuilding that stands.
#[derive(Debug, Clone)]
pub struct Outbuilding {
    /// Its selection set.
    pub id: ObjectId,
    /// Its name without the mark.
    pub name: String,
    /// What it is.
    pub kind: Kind,
    /// Its elements.
    pub parts: Vec<ObjectId>,
}

/// The name of the set for an outbuilding called `name`.
#[must_use]
pub fn set_name(name: &str, turkish: bool) -> String {
    format!("{}{name}", MARK[usize::from(turkish)])
}

/// Whether `name` is one that an outbuilding gets, with or without a number.
pub(crate) fn is_name(name: &str) -> bool {
    kind_of(name).is_some()
}

fn kind_of(name: &str) -> Option<Kind> {
    let bare = name
        .trim_end_matches(|c: char| c.is_ascii_digit())
        .trim_end();
    Kind::ALL
        .into_iter()
        .find(|k| [false, true].iter().any(|t| k.name(*t) == bare))
}

/// The outbuildings of the document, by name.
#[must_use]
pub fn all(snapshot: &Snapshot) -> Vec<Outbuilding> {
    selection::all(snapshot)
        .iter()
        .filter_map(|set| {
            let name = types::text(&set.values, types::selection_set::NAME)?;
            let name = MARK.iter().find_map(|m| name.strip_prefix(m))?;
            Some(Outbuilding {
                id: set.id,
                name: name.to_owned(),
                kind: kind_of(name)?,
                parts: selection::members(&set.values),
            })
        })
        .collect()
}

/// The outline of a floor.
pub(crate) fn floor_outline(snapshot: &Snapshot, id: ObjectId) -> Option<Vec<[f64; 2]>> {
    let object = spatial::get(snapshot, id)?;
    let floor = Floor::from_values(&object.values)?;
    floor.boundary_in(snapshot)?.loops.into_iter().next()
}

/// How many cars the garages and carports have space for.
pub(crate) fn car_places(snapshot: &Snapshot) -> usize {
    /// The floor a car takes with the way around it.
    const CAR: f64 = 14.0;
    let named = |id: &ObjectId, name: &str| {
        spatial::get(snapshot, *id).is_some_and(|o| types::text(&o.values, 0) == Some(name))
    };
    all(snapshot)
        .iter()
        .filter(|o| matches!(o.kind, Kind::Garage | Kind::Carport))
        .filter_map(|o| {
            let slab = o.parts.iter().filter(|p| named(p, &o.name));
            let area = slab
                .filter_map(|p| floor_outline(snapshot, *p))
                .map(|l| archbuilder_model::floor::signed_area(&l).abs())
                .next()?;
            Some(
                (1..9)
                    .take_while(|k| area >= f64::from(*k) * CAR)
                    .count()
                    .max(1),
            )
        })
        .sum()
}

/// The parts of all outbuildings.
#[must_use]
pub fn parts(snapshot: &Snapshot) -> BTreeSet<ObjectId> {
    all(snapshot).into_iter().flat_map(|o| o.parts).collect()
}
