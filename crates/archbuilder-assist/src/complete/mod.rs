//! What makes a building a complete project: its site, structure, services and drawings.
//!
//! Each part reads the building from the document, not from a plan, so it works for a building that
//! was just designed and for one that a person drew. It answers with ordinary commands.

pub mod drawings;
#[allow(
    dead_code,
    reason = "the services read more of it than the structure does"
)]
mod read;
pub mod services;
pub mod site;
pub mod structure;
pub mod tidy;

pub(crate) use structure::BEARING;

use arc_base::{ObjectId, Result};
use arc_doc::Snapshot;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Rules;
use crate::geom::Side;
use crate::plan::Finding;
use crate::steps::Step;

/// A part of a project that can be added to a building that stands.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    /// Plot, terrain, access, parking and planting around the buildings.
    Site,
    /// Columns, beams and foundations.
    Structure,
    /// Water, waste water, heating or air, and electricity.
    Services,
    /// The views, dimensions, tags, schedules and sheets that are missing.
    Drawings,
}

impl Part {
    /// Every part, in the order in which they are added.
    pub const ALL: [Self; 4] = [Self::Site, Self::Structure, Self::Services, Self::Drawings];

    /// The word for the part in a report.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Site => "site",
            Self::Structure => "structure",
            Self::Services => "services",
            Self::Drawings => "drawings",
        }
    }
}

/// What a part is made for.
#[derive(Clone, Copy)]
pub struct Scene<'a> {
    /// The document as it is before the part.
    pub snapshot: &'a Snapshot,
    /// The buildings to complete.
    pub buildings: &'a [ObjectId],
    /// The rule set.
    pub rules: &'a Rules,
    /// Whether names are Turkish; English otherwise.
    pub turkish: bool,
    /// The size of the site along x and y in meters, when it is known.
    pub site: Option<[f64; 2]>,
    /// The side of the street, when it is known.
    pub street: Option<Side>,
}

/// A part as commands.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Completion {
    /// The commands.
    pub steps: Vec<Step>,
    /// The figures, for the report and for the model: small, with units in the names.
    pub report: Value,
    /// What does not keep the rules.
    pub findings: Vec<Finding>,
}

/// What was done for a part.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Done {
    /// The part.
    pub part: Part,
    /// The figures.
    pub report: Value,
    /// What does not keep the rules.
    pub findings: Vec<Finding>,
}

/// The parts to add after a run, see [`crate::run::RunOptions::finish`].
#[derive(Clone, Copy)]
pub struct Finish<'a> {
    /// The parts.
    pub parts: &'a [Part],
    /// The rule set.
    pub rules: &'a Rules,
    /// Whether names are Turkish; English otherwise.
    pub turkish: bool,
    /// The size of the site along x and y in meters, when it is known.
    pub site: Option<[f64; 2]>,
    /// The side of the street, when it is known.
    pub street: Option<Side>,
    /// The buildings to complete; without them, those the steps made (`b0`, `b1`, …).
    pub buildings: Option<&'a [ObjectId]>,
}

/// The commands that add `part` to the buildings of `scene`. What a building already has is kept
/// and not made twice.
///
/// # Errors
/// The errors of reading the document.
pub fn complete(part: Part, scene: &Scene<'_>) -> Result<Completion> {
    match part {
        Part::Site => site::complete(scene),
        Part::Structure => structure::complete(scene),
        Part::Services => services::complete(scene),
        Part::Drawings => drawings::complete(scene),
    }
}
