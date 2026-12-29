//! Which layer of a DXF or DWG file each part of a drawing goes to, with the color of the layer.
//! A project keeps only what differs from the usual layers.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::types::{self, project};
use crate::view::Category;
use crate::{names, spatial};

/// The most bytes of the changed layers in the project record.
pub const MAX_BYTES: u64 = 16_384;
/// The longest name of a layer, in characters.
pub const MAX_NAME: usize = 100;
/// The layer every drawing has, which nothing else may be called.
const BASE: &str = "0";

/// The parts of a drawing with their usual layers: the key, the layer and its color as an index
/// of the color table of the format. What is no part of its own goes to the last one.
pub const USUAL: [(&str, &str, i16); 25] = [
    ("wall", "A-WALL", 7),
    ("floor", "A-FLOOR", 8),
    ("roof", "A-ROOF", 30),
    ("ceiling", "A-CLNG", 9),
    ("door", "A-DOOR", 3),
    ("window", "A-WINDOW", 4),
    ("stair", "A-STAIR", 6),
    ("ramp", "A-RAMP", 6),
    ("railing", "A-RAIL", 6),
    ("opening", "A-OPEN", 8),
    ("room", "A-ROOM", 2),
    ("component", "A-COMP", 9),
    ("column", "S-COLS", 1),
    ("framing", "S-BEAM", 3),
    ("connection", "S-CONN", 6),
    ("foundation", "S-FNDN", 4),
    ("rebar", "S-RBAR", 1),
    ("duct", "M-DUCT", 5),
    ("pipe", "P-PIPE", 4),
    ("electrical", "E-ELEC", 30),
    ("site", "C-SITE", 94),
    ("grid", "A-GRID", 5),
    (ANNOTATION, "A-ANNO", 1),
    (SHEET, "A-TITLE", 7),
    (OTHER, "A-OTHER", 7),
];
/// The key of dimensions, texts, tags and details.
pub const ANNOTATION: &str = "annotation";
/// The key of the frame, the title block and the titles of a sheet.
pub const SHEET: &str = "sheet";
/// The key of everything else.
pub const OTHER: &str = "other";

/// The layers of a project, one for each row of [`USUAL`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layers(Vec<(String, i16)>);

impl Default for Layers {
    fn default() -> Self {
        Self(
            USUAL
                .iter()
                .map(|(_, layer, color)| ((*layer).to_owned(), *color))
                .collect(),
        )
    }
}

/// Whether a layer can be called `name` and have `color`.
#[must_use]
pub fn sound(name: &str, color: i16) -> bool {
    (1..=255).contains(&color)
        && !name.is_empty()
        && name.trim() == name
        && name != BASE
        && name.chars().count() <= MAX_NAME
        && !name
            .chars()
            .any(|c| c.is_control() || "<>/\\\":;?*|,=`".contains(c))
}

impl Layers {
    /// The layers of the project of `snapshot`.
    #[must_use]
    pub fn of(snapshot: &Snapshot) -> Self {
        spatial::project(snapshot)
            .and_then(|p| types::text(&p.values, project::CAD_LAYERS).map(Self::parse))
            .unwrap_or_default()
    }

    /// The layers a text of the project states; a row that cannot be used is the usual one.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut out = Self::default();
        let changed: BTreeMap<String, (String, i16)> =
            serde_json::from_str(text).unwrap_or_default();
        for (key, (name, color)) in changed {
            out.set(&key, name, color);
        }
        out
    }

    /// Puts the part `key` on the layer `name`; whether there is such a part and the layer can be
    /// used.
    pub fn set(&mut self, key: &str, name: String, color: i16) -> bool {
        let row = USUAL
            .iter()
            .position(|(k, ..)| *k == key)
            .and_then(|at| self.0.get_mut(at));
        match row {
            Some(row) if sound(&name, color) => {
                *row = (name, color);
                true
            }
            _ => false,
        }
    }

    /// The layer of the part `key` with its color; the last one for a part that is none.
    #[must_use]
    pub fn get(&self, key: &str) -> (&str, i16) {
        let at = USUAL
            .iter()
            .position(|(k, ..)| *k == key)
            .unwrap_or(USUAL.len() - 1);
        self.0.get(at).map_or((BASE, 7), |(name, first)| {
            // A file tells layers apart without their case, and a layer has one color: parts that
            // share a layer have the name and the color of the first of them.
            self.0
                .iter()
                .find(|(n, _)| names::same(n, name))
                .map_or((name, *first), |(n, c)| (n, *c))
        })
    }

    /// The text the project keeps: what differs from the usual layers, or nothing.
    #[must_use]
    pub fn to_text(&self) -> Option<String> {
        let changed: BTreeMap<&str, &(String, i16)> = USUAL
            .iter()
            .zip(&self.0)
            .filter(|((_, name, color), row)| (*name, *color) != (row.0.as_str(), row.1))
            .map(|((key, ..), row)| (*key, row))
            .collect();
        (!changed.is_empty())
            .then(|| serde_json::to_string(&changed).ok())
            .flatten()
    }
}

/// The key of the part of a drawing that the object `id` of `snapshot` makes.
#[must_use]
pub fn part_of(snapshot: &Snapshot, id: ObjectId) -> &'static str {
    let Some(kind) = spatial::type_of(snapshot, id) else {
        return OTHER;
    };
    match kind.as_str() {
        types::GRID => "grid",
        types::CONNECTION => "connection",
        types::ANNOTATION => ANNOTATION,
        types::SHEET | types::SHEET_VIEWPORT => SHEET,
        types::TERRAIN | types::PAD | types::PROPERTY_LINE | types::SITE_REGION => "site",
        kind => spatial::get(snapshot, id)
            .and_then(|o| Category::of_element(kind, &o.values))
            .map_or(OTHER, Category::key),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;

    #[test]
    fn every_category_has_a_layer_and_only_changes_are_kept() {
        for category in Category::ALL.into_iter().chain(Category::STRUCTURAL) {
            assert!(USUAL.iter().any(|(k, ..)| *k == category.key()));
        }
        let mut layers = Layers::default();
        assert_eq!(layers.to_text(), None);
        assert!(layers.set("wall", "Duvar".into(), 1));
        assert!(layers.set("door", "duvar".into(), 5));
        for (name, color) in [("a/b", 1), ("", 1), ("0", 1), ("X", 0), ("X", 256)] {
            assert!(!layers.set("wall", name.into(), color), "{name} {color}");
        }
        assert!(!layers.set("nothing", "X".into(), 1));
        let again = Layers::parse(&layers.to_text().unwrap());
        assert_eq!(again, layers);
        // One layer, whatever its case, with one color.
        assert_eq!(again.get("wall"), ("Duvar", 1));
        assert_eq!(again.get("door"), ("Duvar", 1));
        assert_eq!(again.get("window"), ("A-WINDOW", 4));
        assert_eq!(Layers::parse("not json"), Layers::default());
    }
}
