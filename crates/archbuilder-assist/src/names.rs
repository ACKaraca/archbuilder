//! Names on the drawings, in English and Turkish.

use crate::brief::FullBrief;

/// The name of the storey `index`, counted from the ground.
#[must_use]
pub fn storey(brief: &FullBrief, index: usize) -> String {
    match (index, brief.turkish) {
        (0, false) => "Ground floor".into(),
        (0, true) => "Zemin kat".into(),
        (n, false) => format!("Floor {n}"),
        (n, true) => format!("{n}. kat"),
    }
}

/// The name of the level of the roof.
#[must_use]
pub fn roof(brief: &FullBrief) -> &'static str {
    if brief.turkish { "Çatı" } else { "Roof" }
}

/// A numbered name such as `Bedroom 2`.
#[must_use]
pub fn numbered(name: &str, number: usize) -> String {
    format!("{name} {number}")
}
