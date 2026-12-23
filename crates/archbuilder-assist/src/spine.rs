//! Rows of rooms along a line: how a length is shared out.

use crate::geom::Mm;
use crate::plan::Use;

/// A room in a row, before its width is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bay {
    /// What it is for.
    pub use_: Use,
    /// The name on the drawings.
    pub name: String,
    /// The width it should have.
    pub want: Mm,
    /// The least width.
    pub min: Mm,
    /// The largest width.
    pub max: Mm,
}

impl Bay {
    /// A bay whose width may change between two limits.
    #[must_use]
    pub fn new(use_: Use, name: &str, want: Mm, min: Mm, max: Mm) -> Self {
        Self {
            use_,
            name: name.to_owned(),
            want: want.clamp(min, max.max(min)),
            min,
            max: max.max(min),
        }
    }

    /// A bay of one width.
    #[must_use]
    pub fn fixed(use_: Use, name: &str, width: Mm) -> Self {
        Self::new(use_, name, width, width, width)
    }
}

/// Widths that fill `length` exactly, in steps of 100 mm where the length allows it. `None` when
/// the bays cannot be made that short or that long.
#[must_use]
pub fn fill(bays: &[Bay], length: Mm) -> Option<Vec<Mm>> {
    let mut widths: Vec<Mm> = bays.iter().map(|b| b.want).collect();
    for _ in 0..64 {
        let delta = length - widths.iter().sum::<Mm>();
        if delta == 0 {
            return Some(widths);
        }
        let room: Vec<Mm> = bays
            .iter()
            .zip(&widths)
            .map(|(b, w)| if delta > 0 { b.max - w } else { w - b.min })
            .collect();
        let total: Mm = room.iter().sum();
        if total < delta.abs() {
            return None;
        }
        let mut given = 0;
        for (w, r) in widths.iter_mut().zip(&room) {
            let share = (delta.abs() * r / total / 100 * 100).min(*r);
            *w += share * delta.signum();
            given += share;
        }
        if given == 0 {
            // Less than one step for each: the bay with the most room takes it.
            let (i, r) = room.iter().enumerate().max_by_key(|(_, r)| **r)?;
            let share = delta.abs().min(*r);
            *widths.get_mut(i)? += share * delta.signum();
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_fills_its_length_within_the_limits() {
        let bays = [
            Bay::fixed(Use::Stair, "s", 2300),
            Bay::new(Use::Bedroom, "a", 3400, 3000, 5000),
            Bay::new(Use::Bedroom, "b", 3400, 3000, 4000),
        ];
        let w = fill(&bays, 10_000).unwrap();
        assert_eq!(w.iter().sum::<Mm>(), 10_000);
        assert_eq!(w[0], 2300);
        assert!(w[1] <= 5000 && w[2] <= 4000);
        assert_eq!(fill(&bays, 8300).unwrap(), vec![2300, 3000, 3000]);
        assert!(fill(&bays, 8200).is_none() && fill(&bays, 11_400).is_none());
    }
}
