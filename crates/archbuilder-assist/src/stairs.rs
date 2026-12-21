//! Sizes of a stair with two flights and a half landing, and its place in a cell.

use crate::geom::{Mm, Rect, Side, round_up};
use crate::plan::StairPlan;
use crate::walls::{EXTERIOR, PARTITION, PARTY};

/// The gap between the two flights.
const GAP: Mm = 100;
/// The least of two risers and a tread; under 600 a stair is flagged as uncomfortable.
const STRIDE: Mm = 605;
/// The clearance around the opening in the floor above.
const CLEAR: Mm = 50;

/// The size of a two flight stair and of the cell around it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StairFit {
    /// The number of risers.
    pub risers: Mm,
    /// The width of a flight.
    pub width: Mm,
    /// The tread.
    pub tread: Mm,
    /// The width of the cell across the flights.
    pub cell_width: Mm,
    /// The depth of the cell along the flights.
    pub cell_depth: Mm,
    /// The distance from the cell edge at the foot to the first riser.
    pub foot: Mm,
}

/// Fits a stair for a storey `height`. `landing` is the free floor in front of the foot inside
/// the cell; `tread` is the least tread. The number of risers is even, so both flights are of one
/// length, and a low riser gets a deeper tread to keep a comfortable stride. `party` says whether the walls beside it are the thick ones. The half landing is
/// at a facade.
#[must_use]
pub fn fit(height: Mm, width: Mm, tread: Mm, max_riser: Mm, landing: Mm, party: bool) -> StairFit {
    let max_riser = max_riser.max(1);
    let risers = round_up((height + max_riser - 1) / max_riser, 2).max(4);
    let tread = tread.max(round_up(STRIDE - 2 * height / risers, 5));
    let run = (risers / 2 - 1) * tread;
    let side = if party { PARTY / 2 } else { PARTITION / 2 };
    let foot = side + landing;
    StairFit {
        risers,
        width,
        tread,
        cell_width: round_up(2 * width + GAP + 2 * side + 2 * CLEAR, 100),
        cell_depth: round_up(foot + run + width + CLEAR + EXTERIOR, 100),
        foot,
    }
}

impl StairFit {
    /// The stair in `cell`, climbing away from the side `foot` of the cell. A deeper cell gets
    /// more floor in front of the stair. `first_low` puts the first flight at the lower x.
    #[must_use]
    pub fn in_cell(&self, storey: usize, cell: Rect, foot: Side, first_low: bool) -> StairPlan {
        let surplus = (cell.depth() - self.cell_depth).max(0);
        let margin = (cell.width() - 2 * self.width - GAP) / 2;
        let x = if first_low {
            cell.x0 + margin + self.width / 2
        } else {
            cell.x1 - margin - self.width / 2
        };
        let north = foot != Side::North;
        let (y, to) = if north {
            let y = cell.y0 + self.foot + surplus;
            (y, y + 1000)
        } else {
            let y = cell.y1 - self.foot - surplus;
            (y, y - 1000)
        };
        StairPlan {
            storey,
            start: [x, y],
            to: [x, to],
            // Climbing north, the flight at the higher x is on the right.
            turn_left: first_low != north,
            width: self.width,
            tread: self.tread,
            risers: self.risers,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_three_meter_storey_has_eighteen_risers_at_175() {
        let f = fit(3000, 1000, 280, 175, 0, false);
        assert_eq!((f.risers, f.cell_width), (18, 2300));
        assert_eq!(f.cell_depth, 3800);
        let s = f.in_cell(0, Rect::new(0, 0, 2300, 4000), Side::South, true);
        assert_eq!((s.start, s.turn_left), ([600, 250], false));
        let low = fit(3000, 1200, 270, 160, 0, false);
        assert_eq!((low.risers, low.tread), (20, 305));
        let s = f.in_cell(0, Rect::new(0, 0, 2300, 4000), Side::North, true);
        assert_eq!((s.start, s.turn_left), ([600, 3750], true));
    }
}
