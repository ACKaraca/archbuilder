//! Kitchens: which walls of a room take the units, and what stands where along them.
//!
//! The units run along one wall, or around one or two corners of the room. Doors and windows
//! that reach below the worktop keep their place free, the sink goes under a window when there is
//! one, the hob keeps away from the sink and the refrigerator stands at the far end. The rest is
//! filled with cabinets of the widths they are sold in.

use arc_doc::Snapshot;

use crate::room::Entry;
use crate::tiling::{self, Sheet};

type P = [f64; 2];

/// The depth of the units and of the wall cabinets, in meters.
pub const DEPTH: f64 = 0.6;
/// The depth of the wall cabinets.
pub const WALL_DEPTH: f64 = 0.35;
/// The height of the worktop.
pub const WORKTOP: f64 = 0.9;
/// The top of the wall cabinets and of the tall units.
pub const TOP: f64 = 2.15;
/// The bottom of the wall cabinets.
const UNDER: f64 = 1.45;
/// The length of a corner unit on either wall, and of a wall cabinet in a corner.
pub const CORNER: f64 = 0.9;
/// See [`CORNER`].
pub const WALL_CORNER: f64 = 0.65;
/// The room a door beside the corner needs in front of its wall.
const PASSAGE: f64 = 0.95;
/// The longest run along one wall.
const LONGEST: f64 = 4.8;
/// The steps the widths of cabinets go in.
const STEP: f64 = 0.05;
/// The widths of cabinets in [`STEP`]s.
const WIDTHS: [usize; 9] = [6, 8, 9, 10, 12, 14, 16, 18, 20];
/// The widths of cabinets, pull-outs and filler panels.
const NARROW: [usize; 13] = [1, 2, 3, 4, 6, 8, 9, 10, 12, 14, 16, 18, 20];

/// How the units run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shape {
    /// Whatever fits best.
    #[default]
    Auto,
    /// Along one wall.
    Line,
    /// Around a corner.
    Corner,
    /// Around two corners.
    TwoCorners,
}

/// What is wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools, reason = "independent wishes")]
pub struct Wanted {
    /// How the units run.
    pub shape: Shape,
    /// A refrigerator at the end.
    pub refrigerator: bool,
    /// A dishwasher beside the sink.
    pub dishwasher: bool,
    /// The oven in a tall unit, else under the hob.
    pub tall_oven: bool,
    /// Cabinets on the wall.
    pub wall_cabinets: bool,
}

/// What a unit is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Unit {
    /// A cabinet with a door.
    Base,
    /// A cabinet with two doors.
    BaseDouble,
    /// A cabinet with drawers.
    Drawers,
    /// A panel that closes a gap.
    Filler,
    /// A cabinet in a corner.
    Corner,
    /// The sink.
    Sink,
    /// The dishwasher.
    Dishwasher,
    /// The hob over an oven.
    Hob,
    /// The hob over drawers.
    HobDrawers,
    /// The oven in a tall unit.
    TallOven,
    /// The refrigerator.
    Refrigerator,
    /// A cabinet on the wall.
    Wall,
    /// A cabinet on the wall with two doors.
    WallDouble,
    /// A cabinet on the wall in a corner.
    WallCorner,
    /// The hood over the hob.
    Hood,
}

impl Unit {
    /// Every unit with its family in the library.
    pub const ALL: [(Self, &'static str); 15] = [
        (Self::Base, "kitchen_base"),
        (Self::BaseDouble, "kitchen_base_double"),
        (Self::Drawers, "kitchen_drawers"),
        (Self::Filler, "kitchen_filler"),
        (Self::Corner, "kitchen_corner"),
        (Self::Sink, "kitchen_sink"),
        (Self::Dishwasher, "kitchen_dishwasher"),
        (Self::Hob, "kitchen_hob_oven"),
        (Self::HobDrawers, "kitchen_hob"),
        (Self::TallOven, "kitchen_tall_oven"),
        (Self::Refrigerator, "refrigerator"),
        (Self::Wall, "kitchen_wall"),
        (Self::WallDouble, "kitchen_wall_double"),
        (Self::WallCorner, "kitchen_wall_corner"),
        (Self::Hood, "kitchen_hood"),
    ];

    /// The family in the library.
    #[must_use]
    pub fn family(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(u, _)| *u == self)
            .map_or("kitchen_base", |(_, k)| k)
    }

    /// The depth and the height of its type.
    #[must_use]
    pub const fn size(self) -> (f64, f64) {
        match self {
            Self::Refrigerator => (0.65, 1.85),
            Self::TallOven => (DEPTH, TOP),
            Self::Corner => (CORNER, WORKTOP),
            Self::Wall | Self::WallDouble => (WALL_DEPTH, TOP - UNDER),
            Self::WallCorner => (WALL_CORNER, TOP - UNDER),
            Self::Hood => (0.5, TOP - UNDER),
            _ => (DEPTH, WORKTOP),
        }
    }
}

/// A unit at its place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    /// What it is.
    pub unit: Unit,
    /// Its width in meters.
    pub width: f64,
    /// The middle of its back on the wall.
    pub at: P,
    /// The direction from the wall into the room.
    pub inward: P,
}

/// Units along one wall, from left to right seen from the room.
#[derive(Debug, Clone, Copy)]
struct Leg<'a> {
    sheet: &'a Sheet,
    from: f64,
    to: f64,
    /// Whether a corner unit begins at `from`, and whether one ends at `to`.
    corners: (bool, bool),
}

impl Leg<'_> {
    fn length(&self) -> f64 {
        self.to - self.from
    }

    /// The part between the corner units.
    fn inner(&self) -> (f64, f64) {
        let of = |corner: bool| if corner { CORNER } else { 0.0 };
        (self.from + of(self.corners.0), self.to - of(self.corners.1))
    }
}

/// The openings of a wall: from left to right, and from bottom to top.
fn openings(sheet: &Sheet) -> impl Iterator<Item = ((f64, f64), (f64, f64))> + '_ {
    sheet.loops.iter().skip(1).filter_map(|ring| {
        let (a, b) = (ring.first()?, ring.get(2)?);
        Some(((a[0], b[0]), (a[1], b[1])))
    })
}

fn length_of(sheet: &Sheet) -> f64 {
    sheet
        .loops
        .first()
        .and_then(|r| r.get(1))
        .map_or(0.0, |p| p[0])
}

fn height_of(sheet: &Sheet) -> f64 {
    sheet
        .loops
        .first()
        .and_then(|r| r.get(2))
        .map_or(0.0, |p| p[1])
}

/// The parts of `from..to` that `taken` leaves free.
fn free(from: f64, to: f64, mut taken: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    taken.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut out, mut at) = (Vec::new(), from);
    for (a, b) in taken {
        if a > at {
            out.push((at, a.min(to)));
        }
        at = at.max(b);
    }
    if to > at {
        out.push((at, to));
    }
    out.retain(|(a, b)| b - a > 1.0e-6);
    out
}

/// Whether the walls `a` and then `b` meet in a square corner of the room.
fn square(a: &Sheet, b: &Sheet) -> bool {
    let (Some((_, u, _)), Some((_, v, _))) = (a.foot, b.foot) else {
        return false;
    };
    (u[0] * v[0] + u[1] * v[1]).abs() < 0.02 && u[0] * v[1] - u[1] * v[0] < 0.0
}

/// Where units can stand along each wall: what is no door, no low window and no way through a
/// door beside the corner.
fn stretches(sheets: &[Sheet]) -> Vec<Vec<(f64, f64)>> {
    let n = sheets.len();
    let low = |s: &Sheet| -> Vec<(f64, f64)> {
        openings(s)
            .filter(|(_, z)| z.0 < WORKTOP - 0.01)
            .map(|(x, _)| x)
            .collect()
    };
    (0..n)
        .map(|k| {
            let (before, here, after) =
                (&sheets[(k + n - 1) % n], &sheets[k], &sheets[(k + 1) % n]);
            let length = length_of(here);
            let mut taken: Vec<(f64, f64)> = low(here)
                .into_iter()
                .map(|(a, b)| (a - STEP, b + STEP))
                .collect();
            let end = length_of(before);
            if low(before).iter().any(|(_, b)| *b > end - DEPTH - STEP) {
                taken.push((0.0, PASSAGE));
            }
            if low(after).iter().any(|(a, _)| *a < DEPTH + STEP) {
                taken.push((length - PASSAGE, length));
            }
            free(0.0, length, taken)
        })
        .collect()
}

/// The walls the units stand along; none when no wall has room.
#[allow(
    clippy::too_many_lines,
    reason = "one search over the walls and their corners"
)]
fn legs<'a>(sheets: &'a [Sheet], shape: Shape) -> Vec<Leg<'a>> {
    let n = sheets.len();
    let open = stretches(sheets);
    let near = 1.0e-3;
    let first = |k: usize| open[k].first().copied().filter(|s| s.0 < near);
    let last = |k: usize| {
        open[k]
            .last()
            .copied()
            .filter(|s| s.1 > length_of(&sheets[k]) - near)
    };
    let least = CORNER + 0.6;
    let window = |k: usize, (a, b): (f64, f64)| {
        openings(&sheets[k]).any(|(x, z)| z.0 >= WORKTOP - 0.01 && x.0 < b && x.1 > a)
    };
    let mut found: Vec<(f64, Vec<Leg<'a>>)> = Vec::new();
    for k in 0..n {
        let (next, third) = ((k + 1) % n, (k + 2) % n);
        for s in &open[k] {
            // From the end that lies at a corner of the room.
            let long = (s.1 - s.0).min(LONGEST);
            let (from, to) = if s.0 < near {
                (s.0, s.0 + long)
            } else {
                (s.1 - long, s.1)
            };
            let score = long.min(3.6) + if window(k, (from, to)) { 0.8 } else { 0.0 };
            if matches!(shape, Shape::Auto | Shape::Line) && long >= 1.4 {
                found.push((
                    score,
                    vec![Leg {
                        sheet: &sheets[k],
                        from,
                        to,
                        corners: (false, false),
                    }],
                ));
            }
        }
        if n < 3 || !square(&sheets[k], &sheets[next]) {
            continue;
        }
        let (Some(a), Some(b)) = (last(k), first(next)) else {
            continue;
        };
        let (la, lb) = ((a.1 - a.0).min(LONGEST), (b.1 - b.0).min(LONGEST));
        if la < least {
            continue;
        }
        let one = Leg {
            sheet: &sheets[k],
            from: a.1 - la,
            to: a.1,
            corners: (false, true),
        };
        let bright = |k: usize, leg: &Leg<'_>| {
            if window(k, (leg.from, leg.to)) {
                0.8
            } else {
                0.0
            }
        };
        if lb >= least && matches!(shape, Shape::Auto | Shape::Corner) {
            let two = Leg {
                sheet: &sheets[next],
                from: b.0,
                to: b.0 + lb,
                corners: (true, false),
            };
            let light = f64::max(bright(k, &one), bright(next, &two));
            // The corner itself holds little, so a long wall is as good.
            let score = (la + lb - CORNER).min(4.4) + light;
            found.push((score, vec![one, two]));
        }
        let whole = length_of(&sheets[next]);
        if n > 3
            && matches!(shape, Shape::Auto | Shape::TwoCorners)
            && square(&sheets[next], &sheets[third])
            && open[next].len() == 1
            && b.1 > whole - near
            && whole >= 2.0 * CORNER + 0.8
            && let Some(c) = first(third)
            && (c.1 - c.0) >= least
            // The legs face each other: a person needs room between them.
            && whole >= 2.0 * DEPTH + 1.0
        {
            let lc = (c.1 - c.0).min(LONGEST);
            let (middle, three) = (
                Leg {
                    sheet: &sheets[next],
                    from: 0.0,
                    to: whole,
                    corners: (true, true),
                },
                Leg {
                    sheet: &sheets[third],
                    from: c.0,
                    to: c.0 + lc,
                    corners: (true, false),
                },
            );
            let light = bright(next, &middle);
            // A small room is better without a third wall of units.
            let score = (la + whole + lc - 2.0 * CORNER).min(4.6) - 0.6 + light;
            found.push((score, vec![one, middle, three]));
        }
    }
    let mut best: Option<(f64, Vec<Leg<'a>>)> = None;
    for one in found {
        if best.as_ref().is_none_or(|b| one.0 > b.0 + near) {
            best = Some(one);
        }
    }
    best.map(|b| b.1).unwrap_or_default()
}

/// The `widths` that fill `length` as far as whole cabinets can, with the fewest of them.
fn fill(length: f64, widths: &[usize]) -> Vec<f64> {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a few meters in steps"
    )]
    let steps = ((length / STEP + 1.0e-6).floor().max(0.0) as usize).min(400);
    // The fewest cabinets for every length, with the last of them.
    let mut best: Vec<Option<(usize, usize)>> = vec![None; steps + 1];
    best[0] = Some((0, 0));
    for at in 1..=steps {
        for w in widths.iter().filter(|w| **w <= at) {
            if let Some((count, _)) = best[at - w]
                && best[at].is_none_or(|b| count < b.0)
            {
                best[at] = Some((count + 1, *w));
            }
        }
    }
    let mut at = (0..=steps).rev().find(|k| best[*k].is_some()).unwrap_or(0);
    let mut out = Vec::new();
    while let Some((_, w)) = best[at].filter(|_| at > 0) {
        #[allow(clippy::cast_precision_loss, reason = "at most twenty steps")]
        out.push(w as f64 * STEP);
        at -= w;
    }
    out
}

/// How much of a gap whole cabinets fill.
fn filled(length: f64) -> f64 {
    fill(length, &WIDTHS).iter().sum()
}

/// A run of units along a leg with its place.
type Run = Vec<(Unit, f64, f64)>;

/// `things` in this order between `from` and `to`; the free length goes in front of the thing
/// `wide` names (after the last when it is the count), but the sink stands under `window`.
fn row(from: f64, to: f64, things: &[(Unit, f64)], wide: usize, window: Option<f64>) -> Run {
    let taken: f64 = things.iter().map(|t| t.1).sum();
    let mut rest = (to - from - taken).max(0.0);
    let mut gaps = vec![0.0; things.len() + 1];
    if let (Some(center), Some(sink)) = (window, things.iter().position(|t| t.0 == Unit::Sink)) {
        let before: f64 = things[..sink].iter().map(|t| t.1).sum();
        let wanted = center - things[sink].1 / 2.0 - from - before;
        // Its cabinets stand between the sink and what is left of it.
        gaps[sink] = filled(wanted.clamp(0.0, rest));
        rest -= gaps[sink];
    }
    // A worktop between the sink and the hob comes first, then beside the hob.
    let hob = things
        .iter()
        .position(|t| matches!(t.0, Unit::Hob | Unit::HobDrawers));
    if let Some(hob) = hob
        && hob == wide
        && rest >= 1.0
    {
        gaps[hob + 1] = filled((rest * 0.4).min(0.9));
        rest -= gaps[hob + 1];
    }
    gaps[wide] += rest;
    let mut out = Vec::new();
    let mut at = from;
    let cabinets = |out: &mut Run, at: &mut f64, gap: f64| {
        for (k, w) in fill(gap, &NARROW).into_iter().enumerate() {
            let unit = match (k % 2, w >= 0.69) {
                _ if w < 0.14 => Unit::Filler,
                (1, _) if w >= 0.4 => Unit::Drawers,
                (_, true) => Unit::BaseDouble,
                _ => Unit::Base,
            };
            out.push((unit, *at, w));
            *at += w;
        }
    };
    for (k, gap) in gaps.iter().enumerate() {
        cabinets(&mut out, &mut at, *gap);
        if let Some((unit, w)) = things.get(k) {
            out.push((*unit, at, *w));
            at += w;
        }
    }
    out
}

/// The row seen in a mirror between `from` and `to`.
fn mirrored(run: Run, from: f64, to: f64) -> Run {
    let mut out: Run = run
        .into_iter()
        .map(|(u, at, w)| (u, from + to - at - w, w))
        .collect();
    out.reverse();
    out
}

/// The middle of the first window over the worktop between `from` and `to`.
fn window(sheet: &Sheet, from: f64, to: f64) -> Option<f64> {
    openings(sheet)
        .filter(|(x, z)| z.0 >= WORKTOP - 0.01 && x.0 < to && x.1 > from)
        .map(|(x, _)| f64::midpoint(x.0.max(from), x.1.min(to)))
        .next()
}

/// What stands on the floor along each leg.
#[allow(clippy::too_many_lines, reason = "one unit after the other")]
fn floor_units(legs: &[Leg<'_>], wanted: Wanted) -> Option<Vec<Run>> {
    let hob = if wanted.tall_oven {
        Unit::HobDrawers
    } else {
        Unit::Hob
    };
    let mut tall = Vec::new();
    if wanted.refrigerator {
        tall.push((Unit::Refrigerator, 0.6));
    }
    if wanted.tall_oven {
        tall.push((Unit::TallOven, 0.6));
    }
    let sink = |dishwasher: bool| {
        let mut out = vec![(Unit::Sink, 0.8)];
        if dishwasher && wanted.dishwasher {
            out.push((Unit::Dishwasher, 0.6));
        }
        out
    };
    let sum = |things: &[(Unit, f64)]| things.iter().map(|t| t.1).sum::<f64>();
    match legs {
        [one] => {
            let (from, to) = one.inner();
            let light = window(one.sheet, from, to);
            // What does not fit is left out: the dishwasher first, then the tall units.
            for (tall, dishwasher) in [(&tall[..], true), (&tall[..], false), (&[][..], false)] {
                let mut things = tall.to_vec();
                things.extend(sink(dishwasher));
                things.push((hob, 0.6));
                if sum(&things) <= to - from + 1.0e-6 {
                    let wide = things.len() - 1;
                    return Some(vec![row(from, to, &things, wide, light)]);
                }
            }
            None
        }
        [_, _] | [_, _, _] => {
            // The sink where the light is, else in the middle or on the longer wall.
            let bright = |leg: &Leg<'_>| {
                let (from, to) = leg.inner();
                to - from >= 0.8 && window(leg.sheet, from, to).is_some()
            };
            let longer = usize::from(legs[1].length() > legs[0].length());
            let wet = if legs.len() == 3 {
                1
            } else {
                (0..2).find(|k| bright(&legs[*k])).unwrap_or(longer)
            };
            let room = |k: usize| {
                let (from, to) = legs[k].inner();
                to - from
            };
            // The hob beside it, on the wall with more room; the tall units at the far end.
            let hot = (0..legs.len())
                .filter(|k| *k != wet)
                .max_by(|a, b| room(*a).total_cmp(&room(*b)))?;
            let ends = [0, legs.len() - 1];
            let far = ends
                .into_iter()
                .filter(|k| {
                    let own = if *k == wet {
                        0.8
                    } else if *k == hot {
                        0.6
                    } else {
                        0.0
                    };
                    room(*k) >= own + sum(&tall) - 1.0e-6
                })
                .max_by(|a, b| {
                    let spare = |k: usize| room(k) - if k == wet { 1.4 } else { 0.6 };
                    spare(*a).total_cmp(&spare(*b))
                });
            let mut out = Vec::new();
            for (k, leg) in legs.iter().enumerate() {
                let (from, to) = leg.inner();
                // Laid from the free end toward the corner; the last leg the other way around.
                let turned = k > 0 && k == legs.len() - 1;
                let mut things = Vec::new();
                if far == Some(k) {
                    things.extend(tall.iter().copied());
                }
                let mut light = None;
                if k == wet {
                    let left = to - from - sum(&things);
                    if left < 0.8 - 1.0e-6 {
                        return None;
                    }
                    things.extend(sink(left >= 1.4 - 1.0e-6));
                    light =
                        window(leg.sheet, from, to).map(|c| if turned { from + to - c } else { c });
                } else if k == hot {
                    if to - from - sum(&things) < 0.6 - 1.0e-6 {
                        return None;
                    }
                    things.push((hob, 0.6));
                }
                let wide = if k == hot {
                    things.len() - 1
                } else {
                    things.len()
                };
                let run = row(from, to, &things, wide, light);
                out.push(if turned { mirrored(run, from, to) } else { run });
            }
            Some(out)
        }
        _ => None,
    }
}

/// The cabinets on the wall over `run`, with the hood over the hob.
fn wall_units(leg: &Leg<'_>, run: &Run, corners: (bool, bool)) -> Run {
    let mut taken: Vec<(f64, f64)> = openings(leg.sheet)
        .filter(|(_, z)| z.0 < TOP && z.1 > UNDER)
        .map(|(x, _)| (x.0 - 0.02, x.1 + 0.02))
        .collect();
    let mut out = Vec::new();
    for (unit, at, w) in run {
        match unit {
            Unit::Refrigerator | Unit::TallOven => taken.push((*at, at + w)),
            Unit::Hob | Unit::HobDrawers => {
                let blocked = taken.iter().any(|(a, b)| *a < at + w && *b > *at);
                if !blocked {
                    out.push((Unit::Hood, *at, *w));
                }
                taken.push((*at, at + w));
            }
            _ => {}
        }
    }
    // Where no cabinet goes around the corner, those of one wall end before the other wall's.
    let cut = |own: bool, corner: bool| match (own, corner) {
        (false, _) => 0.0,
        (true, true) => WALL_CORNER,
        (true, false) => WALL_DEPTH,
    };
    let from = leg.from + cut(leg.corners.0, corners.0);
    let to = leg.to - cut(leg.corners.1, corners.1);
    for (a, b) in free(from, to, taken) {
        let mut at = a;
        for w in fill(b - a, &NARROW[2..]) {
            let unit = if w >= 0.69 {
                Unit::WallDouble
            } else {
                Unit::Wall
            };
            out.push((unit, at, w));
            at += w;
        }
    }
    out
}

/// The units of a kitchen in the room `entry`; none when no wall has room for a sink and a hob.
#[must_use]
pub fn plan(snapshot: &Snapshot, entry: &Entry, wanted: Wanted) -> Vec<Placed> {
    lay(&tiling::wall_sheets(snapshot, entry, None), wanted)
}

fn lay(sheets: &[Sheet], wanted: Wanted) -> Vec<Placed> {
    let legs = legs(sheets, wanted.shape);
    let Some(runs) = floor_units(&legs, wanted) else {
        // An automatic choice falls back on a single wall.
        return if wanted.shape == Shape::Auto {
            lay(
                sheets,
                Wanted {
                    shape: Shape::Line,
                    ..wanted
                },
            )
        } else {
            Vec::new()
        };
    };
    let mut out = Vec::new();
    let mut put = |leg: &Leg<'_>, unit: Unit, at: f64, width: f64| {
        if let Some((foot, u, _)) = leg.sheet.foot {
            let x = at + width / 2.0;
            out.push(Placed {
                unit,
                width,
                at: [foot[0] + u[0] * x, foot[1] + u[1] * x],
                inward: [u[1], -u[0]],
            });
        }
    };
    let high = wanted.wall_cabinets && sheets.iter().all(|s| height_of(s) >= TOP);
    // A wall cabinet goes around a corner that no window reaches into.
    let around: Vec<bool> = legs
        .windows(2)
        .map(|pair| {
            let clear = |leg: &Leg<'_>, from: f64, to: f64| {
                !openings(leg.sheet)
                    .any(|(x, z)| z.0 < TOP && z.1 > UNDER && x.0 < to && x.1 > from)
            };
            let (a, b) = (&pair[0], &pair[1]);
            clear(a, a.to - WALL_CORNER, a.to) && clear(b, b.from, b.from + WALL_CORNER)
        })
        .collect();
    for (k, (leg, run)) in legs.iter().zip(&runs).enumerate() {
        for (unit, at, width) in run {
            put(leg, *unit, *at, *width);
        }
        if leg.corners.1 {
            put(leg, Unit::Corner, leg.to - CORNER, CORNER);
        }
        if high {
            let before = k > 0 && around[k - 1];
            let after = around.get(k).copied().unwrap_or(false);
            for (unit, at, width) in wall_units(leg, run, (before, after)) {
                put(leg, unit, at, width);
            }
            if after {
                put(leg, Unit::WallCorner, leg.to - WALL_CORNER, WALL_CORNER);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The walls of a room of 4 by 3 m seen from inside, clockwise from the north wall.
    fn room(openings: &[(usize, f64, f64, f64, f64)]) -> Vec<Sheet> {
        let feet = [
            ([0.0, 3.0], [1.0, 0.0], 4.0),
            ([4.0, 3.0], [0.0, -1.0], 3.0),
            ([4.0, 0.0], [-1.0, 0.0], 4.0),
            ([0.0, 0.0], [0.0, 1.0], 3.0),
        ];
        feet.iter()
            .enumerate()
            .map(|(k, (foot, u, long))| {
                let ring = |a: f64, b: f64, c: f64, d: f64| vec![[a, c], [b, c], [b, d], [a, d]];
                let mut loops = vec![ring(0.0, *long, 0.0, 2.7)];
                for (wall, a, b, low, top) in openings {
                    if *wall == k {
                        loops.push(ring(*a, *b, *low, *top));
                    }
                }
                Sheet {
                    loops,
                    angle: 0.0,
                    origin: None,
                    foot: Some((*foot, *u, 0.0)),
                    wall: None,
                }
            })
            .collect()
    }

    const ALL: Wanted = Wanted {
        shape: Shape::Auto,
        refrigerator: true,
        dishwasher: true,
        tall_oven: false,
        wall_cabinets: true,
    };

    /// The stretch of the wall a unit takes, as its two ends in plan.
    fn ends(p: &Placed) -> [P; 2] {
        let u = [-p.inward[1], p.inward[0]];
        let h = p.width / 2.0;
        [
            [p.at[0] - u[0] * h, p.at[1] - u[1] * h],
            [p.at[0] + u[0] * h, p.at[1] + u[1] * h],
        ]
    }

    #[test]
    fn cabinets_fill_what_whole_ones_can() {
        assert!(fill(0.29, &WIDTHS).is_empty());
        for (length, sum) in [(0.3, 0.3), (0.55, 0.5), (1.37, 1.35), (2.4, 2.4)] {
            assert!((filled(length) - sum).abs() < 1e-9, "{length}");
        }
    }

    #[test]
    fn the_sink_stands_under_the_window_and_no_unit_before_a_door() {
        // A window in the north wall, a door in the east wall beside its corner with the south.
        let sheets = room(&[(0, 1.2, 2.4, 1.0, 2.2), (1, 1.9, 2.8, 0.0, 2.1)]);
        for shape in [Shape::Auto, Shape::Line, Shape::Corner] {
            let units = lay(&sheets, Wanted { shape, ..ALL });
            for unit in [Unit::Sink, Unit::Hob, Unit::Refrigerator, Unit::Dishwasher] {
                let count = units.iter().filter(|p| p.unit == unit).count();
                assert_eq!(count, 1, "{shape:?} {unit:?}");
            }
            let sink = units.iter().find(|p| p.unit == Unit::Sink);
            assert!(
                sink.is_some_and(|p| (p.at[0] - 1.8).abs() < 0.2 && p.at[1] > 2.9),
                "{shape:?} {sink:?}"
            );
            for p in &units {
                for e in ends(p) {
                    assert!((-1e-6..=4.0 + 1e-6).contains(&e[0]), "{p:?}");
                    assert!((-1e-6..=3.0 + 1e-6).contains(&e[1]), "{p:?}");
                    // The door from 0.2 to 1.1 m above the south wall.
                    assert!(e[0] < 3.9 || !(0.25..1.05).contains(&e[1]), "{p:?}");
                }
                if matches!(p.unit, Unit::Wall | Unit::WallDouble) && p.at[1] > 2.9 {
                    let e = ends(p);
                    let (a, b) = (e[0][0].min(e[1][0]), e[0][0].max(e[1][0]));
                    assert!(b < 1.2 || a > 2.4, "over the window: {p:?}");
                }
            }
        }
    }

    #[test]
    fn units_on_the_floor_stand_beside_each_other() {
        let sheets = room(&[(0, 1.2, 2.4, 1.0, 2.2)]);
        for shape in [Shape::Line, Shape::Corner, Shape::TwoCorners] {
            let units = lay(&sheets, Wanted { shape, ..ALL });
            assert!(!units.is_empty(), "{shape:?}");
            let floor: Vec<_> = units
                .iter()
                .filter(|p| {
                    !matches!(
                        p.unit,
                        Unit::Wall | Unit::WallDouble | Unit::WallCorner | Unit::Hood
                    )
                })
                .collect();
            let corners = floor.iter().filter(|p| p.unit == Unit::Corner).count();
            let wanted = match shape {
                Shape::TwoCorners => 2,
                Shape::Corner => 1,
                _ => 0,
            };
            assert_eq!(corners, wanted, "{shape:?}");
            for (k, a) in floor.iter().enumerate() {
                for b in &floor[k + 1..] {
                    let same = (a.inward[0] - b.inward[0]).abs() < 1e-9
                        && (a.inward[1] - b.inward[1]).abs() < 1e-9;
                    let apart = (a.at[0] - b.at[0]).hypot(a.at[1] - b.at[1]);
                    assert!(
                        !same || apart > (a.width + b.width) / 2.0 - 1e-6,
                        "{a:?} {b:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_room_without_a_free_wall_gets_nothing() {
        let doors: Vec<_> = (0..4)
            .map(|k| (k, 0.7, if k % 2 == 0 { 3.3 } else { 2.3 }, 0.0, 2.1))
            .collect();
        assert!(lay(&room(&doors), ALL).is_empty());
    }
}
