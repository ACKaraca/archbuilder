//! Room colour schemes: the view setting `color_scheme` of a plan names what colours the rooms,
//! and the legend gives each distinct value of the storey its colour.

use std::collections::BTreeMap;

use arc_base::{Color, ObjectId};
use arc_doc::Snapshot;

/// The view setting that names the scheme.
pub const VIEW_SETTING: &str = "color_scheme";

/// The colours, in the order the sorted values take them; a thirteenth value starts again.
const PALETTE: [[f32; 3]; 12] = [
    [0.90, 0.35, 0.30],
    [0.25, 0.55, 0.85],
    [0.35, 0.70, 0.35],
    [0.95, 0.65, 0.15],
    [0.60, 0.40, 0.75],
    [0.15, 0.70, 0.70],
    [0.90, 0.50, 0.70],
    [0.60, 0.65, 0.20],
    [0.55, 0.35, 0.25],
    [0.45, 0.50, 0.60],
    [0.95, 0.80, 0.30],
    [0.30, 0.35, 0.70],
];
/// How much of the colour shows over the paper.
const OPACITY: f32 = 0.35;

/// What the rooms are coloured by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    /// The room's name.
    Name,
    /// The room's department.
    Department,
}

impl By {
    /// The word kept in the view.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Department => "department",
        }
    }

    /// The scheme named by `word`.
    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        [Self::Name, Self::Department]
            .into_iter()
            .find(|b| b.word() == word)
    }
}

/// One line of the legend.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The value the rooms share.
    pub value: String,
    /// Their colour.
    pub color: Color,
    /// The rooms.
    pub rooms: Vec<ObjectId>,
}

/// The scheme of the plan view `view`, when it has one.
#[must_use]
pub fn of_view(snapshot: &Snapshot, view: ObjectId) -> Option<By> {
    By::parse(&crate::view_settings::of_view(
        snapshot,
        view,
        VIEW_SETTING,
    )?)
}

/// The legend of the rooms on `storey`, by value; a room without a value stays uncoloured.
#[must_use]
pub fn legend(snapshot: &Snapshot, storey: ObjectId, by: By) -> Vec<Entry> {
    let mut values: BTreeMap<String, Vec<ObjectId>> = BTreeMap::new();
    for entry in crate::room::of_storey(snapshot, storey) {
        let value = match by {
            By::Name => Some(entry.room.name.clone()),
            By::Department => entry.room.department.clone(),
        };
        if let Some(value) = value.filter(|v| !v.trim().is_empty()) {
            values.entry(value).or_default().push(entry.id);
        }
    }
    values
        .into_iter()
        .enumerate()
        .map(|(at, (value, rooms))| {
            let [r, g, b] = PALETTE[at % PALETTE.len()];
            Entry {
                value,
                color: Color::new(r, g, b, OPACITY),
                rooms,
            }
        })
        .collect()
}
