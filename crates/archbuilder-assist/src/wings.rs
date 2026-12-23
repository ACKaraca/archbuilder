//! Buildings with wings: the corridors and the rows of rooms of an L, a U, a T and a ring, and
//! which form suits a brief.
//!
//! Every wing is a corridor with a row of rooms on its outer side and, in a deep building, one
//! toward the court. Where a wing meets another, the first rooms of the inner row have the other
//! wing in front of them: that end of the row is dark and takes toilets and stores.

use arc_base::{Error, Result};

use crate::brief::{BuildingType, FullBrief, Shape};
use crate::check::{egress_rules, longest_way};
use crate::error::codes;
use crate::geom::{Axes, Mm, Rect, Rng, Side, mm};
use crate::plan::{BuildingPlan, DoorKind, StoreyPlan, Use};
use crate::rules::Rules;
use crate::walls::At;

/// The largest side of a building that `automatic` leaves straight.
const LONG: Mm = 60_000;
/// The least that a wing stands out from the wing it meets.
const ARM: Mm = 5000;

/// A row of rooms beside a corridor.
#[derive(Debug, Clone, Copy)]
pub struct Strip {
    /// Its axes: along the corridor, and to the facade.
    pub axes: Axes,
    /// How long it is.
    pub length: Mm,
    /// How much of its start and of its end has no facade.
    pub dark: [Mm; 2],
}

impl Strip {
    /// The axes that begin at the start or at the end of the row.
    #[must_use]
    pub fn from(&self, end: bool) -> Axes {
        if end {
            self.axes.reversed(self.length)
        } else {
            self.axes
        }
    }

    /// The dark part at the start or at the end.
    #[must_use]
    pub fn dark_at(&self, end: bool) -> Mm {
        self.dark[usize::from(end)]
    }
}

/// The corridors and rows of a storey.
#[derive(Debug, Clone)]
pub struct Wings {
    /// The width and depth of the whole.
    pub size: [Mm; 2],
    /// The corridors, which are one room.
    pub corridors: Vec<Rect>,
    /// The ends of corridors at the outside.
    pub exits: Vec<(usize, Side)>,
    /// The rows; the first one is along the street.
    pub strips: Vec<Strip>,
    /// Where stairs can stand, the first ones first: a row, and whether at its end.
    pub stairs: Vec<(usize, bool)>,
    /// The closed court.
    pub court: Option<Rect>,
    /// The lines of the walls along the corridors.
    pub lines: [Vec<Mm>; 2],
}

/// The measures of a wing.
#[derive(Debug, Clone, Copy)]
pub struct Section {
    /// The depth of the outer row.
    pub outer: Mm,
    /// The corridor with its walls.
    pub corridor: Mm,
    /// The depth of the row toward the court; none when the corridor is at the court.
    pub inner: Mm,
}

impl Section {
    /// The depth of a wing.
    #[must_use]
    pub fn depth(&self) -> Mm {
        self.outer + self.corridor + self.inner
    }

    /// The least width and depth of a building; `court` is the least width of a court.
    #[must_use]
    pub fn least(&self, shape: Shape, court: Mm) -> [Mm; 2] {
        let d = self.depth();
        match shape {
            Shape::U => [2 * d + court, d + ARM],
            Shape::Courtyard => [2 * d + court; 2],
            Shape::T => [self.corridor + 2 * (self.inner + ARM), d + ARM],
            _ => [d + ARM; 2],
        }
    }

    /// The part of the width times the depth that is outside, without a closed court.
    #[must_use]
    pub fn open(&self, shape: Shape, [a, h]: [Mm; 2]) -> Mm {
        let d = self.depth();
        match shape {
            Shape::Courtyard | Shape::Bar | Shape::Automatic => 0,
            Shape::U => (a - 2 * d) * (h - d),
            Shape::L | Shape::T => (a - d) * (h - d),
        }
    }

    /// The width that gives a storey of `area` when the depth of the building is `ratio` percent
    /// of the width.
    #[must_use]
    pub fn width(&self, shape: Shape, area: Mm, ratio: Mm) -> Mm {
        let d = self.depth();
        // The wings across, and how many squares of the corners they have in common.
        let (across, along) = match shape {
            Shape::U => (2, 1),
            Shape::Courtyard => (2, 2),
            _ => (1, 1),
        };
        (area / d + across * along * d) * 100 / (100 * along + across * ratio)
    }

    /// The parts of a building of this form.
    #[must_use]
    pub fn wings(&self, shape: Shape, [a, h]: [Mm; 2]) -> Wings {
        use Side::{East, North, South, West};
        let (b, i, d) = (self.outer, self.inner, self.depth());
        let far = b + self.corridor;
        let strip = |at: [Mm; 2], along, facade, length, dark| Strip {
            axes: Axes { at, along, facade },
            length,
            dark,
        };
        let deep = i > 0;
        let mut corridors = vec![Rect::new(0, b, a, far)];
        let mut exits = vec![(0, West), (0, East)];
        let mut strips = vec![strip([0, b], East, South, a, [0, 0])];
        let mut court = None;
        let mut lines = [vec![b, far], vec![b, far]];
        let stairs = match shape {
            Shape::U => {
                corridors.push(Rect::new(b, far, far, h));
                corridors.push(Rect::new(a - far, far, a - b, h));
                exits.extend([(1, North), (2, North)]);
                strips.push(strip([b, far], North, West, h - far, [0, 0]));
                strips.push(strip([a - b, far], North, East, h - far, [0, 0]));
                lines[0].extend([a - far, a - b]);
                if deep {
                    strips.push(strip([far, far], East, North, a - 2 * far, [i, i]));
                    strips.push(strip([far, d], North, East, h - d, [0, 0]));
                    strips.push(strip([a - far, d], North, West, h - d, [0, 0]));
                    vec![(3, false), (3, true), (4, true), (5, true)]
                } else {
                    vec![(1, false), (2, false), (1, true), (2, true)]
                }
            }
            Shape::Courtyard => {
                corridors.push(Rect::new(b, far, far, h - far));
                corridors.push(Rect::new(a - far, far, a - b, h - far));
                corridors.push(Rect::new(0, h - far, a, h - b));
                exits.extend([(3, West), (3, East)]);
                strips.push(strip([0, h - b], East, North, a, [0, 0]));
                strips.push(strip([b, far], North, West, h - 2 * far, [0, 0]));
                strips.push(strip([a - b, far], North, East, h - 2 * far, [0, 0]));
                lines[0].extend([a - far, a - b]);
                lines[1].extend([h - far, h - b]);
                court = Some(Rect::new(d, d, a - d, h - d));
                if deep {
                    strips.push(strip([far, far], East, North, a - 2 * far, [i, i]));
                    strips.push(strip([far, h - far], East, South, a - 2 * far, [i, i]));
                    strips.push(strip([far, d], North, East, h - 2 * d, [0, 0]));
                    strips.push(strip([a - far, d], North, West, h - 2 * d, [0, 0]));
                    vec![(4, false), (5, true), (4, true), (5, false)]
                } else {
                    vec![(2, false), (3, true), (3, false), (2, true)]
                }
            }
            Shape::T => {
                let c = (a - self.corridor) / 200 * 100;
                let e = c + self.corridor;
                corridors.push(Rect::new(c, far, e, h));
                exits.push((1, North));
                strips.push(strip([e, far], East, North, a - e, [i, 0]));
                strips.push(strip([c, far], West, North, c, [i, 0]));
                strips.push(strip([e, d], North, East, h - d, [0, 0]));
                strips.push(strip([c, d], North, West, h - d, [0, 0]));
                lines[0] = vec![c, e];
                vec![(1, false), (1, true), (2, true), (3, true)]
            }
            _ => {
                corridors.push(Rect::new(b, far, far, h));
                exits.push((1, North));
                strips.push(strip([b, far], North, West, h - far, [0, 0]));
                let row = if deep {
                    strips.push(strip([far, far], East, North, a - far, [i, 0]));
                    strips.push(strip([far, d], North, East, h - d, [0, 0]));
                    [2, 3]
                } else {
                    [0, 1]
                };
                let mut ends = [(row[0], true), (row[1], true)];
                // The end of the longer arm first.
                if h > a {
                    ends.reverse();
                }
                let first = if deep { (2, false) } else { (1, false) };
                vec![first, ends[0], ends[1]]
            }
        };
        Wings {
            size: [a, h],
            corridors,
            exits,
            strips,
            stairs,
            court,
            lines,
        }
    }
}

/// Opens a closed court to the building: a glass door from the corridor, else from the room that
/// has the most of its facade there.
// shortcut: a court with dwellings on all its sides has no common way in; needs a passage in a row.
pub fn court_door(storey: &mut StoreyPlan, court: Option<Rect>) {
    let Some(court) = court else { return };
    let best = storey
        .cells
        .iter()
        .enumerate()
        .filter(|(_, c)| c.unit.is_none() && (c.use_ == Use::Corridor || c.use_.is_habitable()))
        .filter_map(|(i, c)| {
            let (side, lo, hi) = c.rect.shared_edge(&court)?;
            Some((c.use_ == Use::Corridor, hi - lo, i, side))
        })
        .max_by_key(|(corridor, length, i, _)| (*corridor, *length, usize::MAX - i));
    if let Some((_, _, cell, side)) = best {
        storey.outer_door(cell, side, 1800, DoorKind::Sliding, At::Middle);
    }
}

/// The places of the stairs to try, the fewest first, as numbers into [`Wings::stairs`]; the first
/// place always has one. For a bar only how many there are counts.
#[must_use]
pub fn stair_sets(shape: Shape, least: usize) -> Vec<Vec<usize>> {
    let most = match shape {
        Shape::Bar => return (least..=3).map(|n| (0..n).collect()).collect(),
        Shape::L => 3,
        _ => 4,
    };
    let of = |set: u32| -> Vec<usize> { (0..most).filter(|i| set >> i & 1 == 1).collect() };
    let mut sets: Vec<Vec<usize>> = (1..1_u32 << most).step_by(2).map(of).collect();
    sets.sort_by_key(Vec::len);
    sets.retain(|s| s.len() >= least);
    if least == 0 {
        sets.insert(0, Vec::new());
    }
    sets
}

/// The corridor that a row runs along at its origin.
#[must_use]
pub fn corridor_at(corridors: &[Rect], axes: &Axes) -> usize {
    let [x, y] = axes.point(1, -1);
    let there = |r: &Rect| (r.x0..=r.x1).contains(&x) && (r.y0..=r.y1).contains(&y);
    corridors.iter().position(there).unwrap_or(0)
}

/// How large a building may be on its site, along the street and away from it; `None` when the brief has none.
#[must_use]
pub fn room_on_site(brief: &FullBrief, rules: &Rules, storeys: usize) -> Option<[Mm; 2]> {
    let [width, depth] = brief.plot()?;
    let above = Mm::try_from(storeys).unwrap_or(0).saturating_sub(4).max(0);
    let more = above * rules.mm("setback.per_storey_above_4");
    let wall = |rule: &str| rules.mm(rule) + more;
    let sides = Mm::try_from(2 - brief.borders()).unwrap_or(2);
    Some([
        // Nothing is left free at a side that is built up to the border.
        mm(width) - sides * wall("setback.side"),
        mm(depth) - rules.mm("setback.front") - wall("setback.rear"),
    ])
}

/// The least width of a court between walls of this height.
#[must_use]
pub fn court_width(rules: &Rules, height: Mm) -> Mm {
    let share = mm(rules.num("court.width_per_height")) * height / 1000;
    rules.mm("court.min_width").max(share)
}

/// Lays a building out in the form of the brief, or in the first form that suits it. `lay` makes
/// a plan of a form that keeps to a width and depth, and is told whether the plan is then turned,
/// which brings its west side to the street.
///
/// # Errors
/// The refusal of the straight building when no form can be made.
pub fn choose(
    brief: &FullBrief,
    rules: &Rules,
    rng: &Rng,
    lay: impl Fn(Shape, Option<[Mm; 2]>, bool, &mut Rng) -> Result<BuildingPlan>,
) -> Result<BuildingPlan> {
    let storeys = usize::try_from(brief.storeys).unwrap_or(1);
    let room = room_on_site(brief, rules, storeys);
    let forms: &[Shape] = match (brief.shape, brief.building_type) {
        (Shape::Automatic, BuildingType::House) => &[Shape::Bar, Shape::L],
        (Shape::Automatic, _) => &[Shape::Bar, Shape::L, Shape::U, Shape::Courtyard],
        (Shape::Bar, _) => &[Shape::Bar],
        (Shape::L, _) => &[Shape::L, Shape::Bar],
        (Shape::U, _) => &[Shape::U, Shape::L, Shape::Bar],
        (Shape::Courtyard, _) => &[Shape::Courtyard, Shape::U, Shape::L, Shape::Bar],
        (Shape::T, _) => &[Shape::T, Shape::L, Shape::Bar],
    };
    // As it is, turned by a quarter, and larger than the site.
    let limits = match room {
        Some([w, d]) => vec![(Some([w, d]), false), (Some([d, w]), true), (None, false)],
        None => vec![(None, false)],
    };
    let mut best: Option<(Mm, BuildingPlan)> = None;
    let mut refused = Error::new(codes::NO_LAYOUT);
    for &shape in forms {
        let made = limits.iter().find_map(|&(limit, turn)| {
            match lay(shape, limit, turn, &mut rng.clone()) {
                Ok(plan) => Some(if turn { plan.turned() } else { plan }),
                Err(error) => {
                    refused = error;
                    None
                }
            }
        });
        let Some(plan) = made else { continue };
        let faults = faults(brief, rules, &plan);
        // A form that was asked for is made also where it is too large.
        if faults == 0 || brief.shape != Shape::Automatic {
            return Ok(plan);
        }
        if best.as_ref().is_none_or(|(f, _)| faults < *f) {
            best = Some((faults, plan));
        }
    }
    best.map(|(_, plan)| plan).ok_or(refused)
}

/// How far a plan is from what the brief and its site ask for; 0 when it suits.
fn faults(brief: &FullBrief, rules: &Rules, plan: &BuildingPlan) -> Mm {
    let size = [plan.footprint.width(), plan.footprint.depth()];
    let storeys = plan.storeys.len();
    let over = |limit: [Mm; 2]| (size[0] - limit[0]).max(0) + (size[1] - limit[1]).max(0);
    let site = room_on_site(brief, rules, storeys).map_or(0, over);
    let long = (size[0].max(size[1]) - LONG).max(0);
    let more = storeys.saturating_sub(usize::try_from(brief.storeys).unwrap_or(1));
    let more = Mm::try_from(more).unwrap_or(0);
    // Not a form that is much larger than what was asked for either.
    let gross: Mm = plan.storeys.iter().map(|s| s.area() / 1_000_000).sum();
    let spare = if brief.gross_area > 0.0 && brief.building_type != BuildingType::House {
        (gross * 1000 - mm(brief.gross_area) * 12 / 10).max(0) / 1000
    } else {
        0
    };
    // Nor one from which people cannot leave in time.
    let late = if brief.building_type == BuildingType::House {
        0
    } else {
        let [single, two] = egress_rules(brief.building_type);
        // A ground storey alone has an exit at both ends of its corridor.
        let limit = if storeys == 1 || plan.stairs_on(1) > 1 {
            two
        } else {
            single
        };
        (longest_way(plan) - rules.mm(limit)).max(0)
    };
    10 * (site + late) + 2 * long + more * 8000 + spare * 20
}

/// Whether a plan keeps to a width and depth.
#[must_use]
pub fn fits(plan: &BuildingPlan, limit: Option<[Mm; 2]>) -> bool {
    limit.is_none_or(|[w, d]| plan.footprint.width() <= w && plan.footprint.depth() <= d)
}
