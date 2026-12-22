//! Dwellings between a corridor and a facade. The living room goes through to an open kitchen
//! behind it; the bedrooms are along the facade; between them and the entrance is a hall with the
//! wet rooms along the corridor.

use crate::brief::{FullBrief, UnitShare};
use crate::geom::{Mm, Rect, Side};
use crate::names;
use crate::plan::{Balcony, DoorKind, StoreyPlan, Use};
use crate::spine::{Bay, fill};
use crate::walls::At;

/// The depth from the corridor to the facade.
pub const DEPTH: Mm = 8000;
/// The depth of the strip with the entrance and the wet rooms.
const WET: Mm = 2400;
/// The far edge of the hall.
const HALL: Mm = 3700;
/// The width of the entrance.
const ENTRY: Mm = 1700;
/// The width of the bathroom that belongs to the main bedroom.
const ENSUITE: Mm = 2000;
/// The depth of a balcony.
pub const BALCONY: Mm = 1500;

/// The widths a dwelling of `bedrooms` may have: wanted, least and largest.
#[must_use]
pub fn widths(bedrooms: u32) -> Bay {
    let (want, min, max) = match bedrooms {
        0 => (5600, 5300, 6500),
        1 => (7800, 7500, 9000),
        2 => (11_000, 10_500, 12_800),
        3 => (14_500, 13_800, 16_400),
        _ => (17_600, 16_900, 19_600),
    };
    Bay::new(Use::Living, "", want, min, max)
}

/// How many dwellings of each size make `units`, in the order of `mix` (largest remainder).
#[must_use]
pub fn apportion(units: u32, mix: &[UnitShare]) -> Vec<u32> {
    let exact: Vec<f64> = mix.iter().map(|s| s.share * f64::from(units)).collect();
    let mut counts: Vec<u32> = exact
        .iter()
        .map(|e| {
            (0..=units)
                .rev()
                .find(|n| f64::from(*n) <= *e + 1e-9)
                .unwrap_or(0)
        })
        .collect();
    let mut order: Vec<usize> = (0..mix.len()).collect();
    let rest = |i: usize, counts: &[u32]| {
        exact.get(i).copied().unwrap_or(0.0) - f64::from(counts.get(i).copied().unwrap_or(0))
    };
    order.sort_by(|a, b| rest(*b, &counts).total_cmp(&rest(*a, &counts)));
    let mut missing = units.saturating_sub(counts.iter().sum());
    for i in order.iter().cycle() {
        if missing == 0 || mix.is_empty() {
            break;
        }
        if let Some(n) = counts.get_mut(*i) {
            *n += 1;
            missing -= 1;
        }
    }
    counts
}

/// The row a dwelling is in: `u` runs along the corridor from `x`, `v` from the corridor to the
/// facade.
#[derive(Debug, Clone, Copy)]
pub struct Row {
    /// The west end of the dwelling.
    pub x: Mm,
    /// The width of the dwelling.
    pub width: Mm,
    /// The edge of the corridor.
    pub y: Mm,
    /// Whether the facade is to the north.
    pub north: bool,
    /// Whether the living room is at the east end.
    pub mirrored: bool,
}

impl Row {
    fn rect(&self, u: [Mm; 2], v: [Mm; 2]) -> Rect {
        let x = |u: Mm| {
            if self.mirrored {
                self.x + self.width - u
            } else {
                self.x + u
            }
        };
        let y = |v: Mm| if self.north { self.y + v } else { self.y - v };
        Rect::new(x(u[0]), y(v[0]), x(u[1]), y(v[1]))
    }

    /// The end of a wall along x that is nearer to `u` = 0.
    fn low(&self) -> At {
        if self.mirrored { At::High } else { At::Low }
    }

    fn high(&self) -> At {
        if self.mirrored { At::Low } else { At::High }
    }
}

/// Adds a dwelling with its doors; `corridor` is the cell its entrance door is reached from.
pub fn dwelling(
    brief: &FullBrief,
    s: &mut StoreyPlan,
    row: &Row,
    bedrooms: u32,
    unit: u32,
    corridor: usize,
) {
    let t = |en, tr| brief.text(en, tr);
    let id = Some(unit);
    if bedrooms == 0 {
        studio(brief, s, row, unit, corridor);
        return;
    }
    let w = row.width;
    // The living side takes what the bedrooms do not need.
    let beds = bedroom_bays(brief, bedrooms);
    let want: Mm = beds.iter().map(|b| b.want).sum();
    let living = (w - want).clamp(4000, 5300);
    let mut living = living;
    let bed_widths = loop {
        if let Some(widths) = fill(&beds, w - living) {
            break widths;
        }
        living += 100;
        if living > w {
            break Vec::new();
        }
    };
    let main = bedrooms > 1;
    let end = if main { w - ENSUITE } else { w };
    let hall = s.add(
        row.rect([living, end], [WET, HALL]),
        Use::Hall,
        t("Hall", "Hol"),
        id,
        None,
    );
    let room = Some(s.room_of(hall));
    let entry = s.add(
        row.rect([living, living + ENTRY], [0, WET]),
        Use::Hall,
        t("Entrance", "Antre"),
        id,
        room,
    );
    let salon = s.add(
        row.rect([0, living], [WET, DEPTH]),
        Use::Living,
        t("Living room", "Salon"),
        id,
        None,
    );
    let kitchen = s.add(
        row.rect([0, living], [0, WET]),
        Use::Kitchen,
        t("Kitchen", "Mutfak"),
        id,
        None,
    );
    s.door(corridor, entry, 1000, DoorKind::Single, At::Middle);
    s.door(hall, salon, 900, DoorKind::Single, At::Middle);
    s.door(salon, kitchen, 2400, DoorKind::Opening, At::Middle);
    let mut u = living;
    let last = bed_widths.len().saturating_sub(1);
    for (i, (bay, width)) in beds.iter().zip(&bed_widths).enumerate() {
        let cell = s.add(
            row.rect([u, u + width], [HALL, DEPTH]),
            Use::Bedroom,
            &bay.name,
            id,
            None,
        );
        if main && i == last {
            // The main bedroom reaches back to its own bathroom beside the end of the hall.
            let room = Some(s.room_of(cell));
            let part = s.add(
                row.rect([end, w], [WET, HALL]),
                Use::Bedroom,
                &bay.name,
                id,
                room,
            );
            let bath = s.add(
                row.rect([end, w], [0, WET]),
                Use::Bath,
                t("Ensuite bathroom", "Ebeveyn banyosu"),
                id,
                None,
            );
            s.door(hall, part, 900, DoorKind::Single, At::Middle);
            s.door(part, bath, 800, DoorKind::Single, At::Middle);
        } else {
            s.door(hall, cell, 900, DoorKind::Single, row.low());
        }
        u += width;
    }
    wet_rooms(brief, s, row, [living + ENTRY, end], unit, hall);
    if brief.balconies {
        s.balconies.push(balcony(row, living, salon));
    }
}

fn bedroom_bays(brief: &FullBrief, bedrooms: u32) -> Vec<Bay> {
    let t = |en, tr| brief.text(en, tr);
    let count = usize::try_from(bedrooms).unwrap_or(1);
    let mut bays: Vec<Bay> = (2..=count)
        .map(|n| {
            let name = names::numbered(t("Bedroom", "Yatak odası"), n);
            Bay::new(Use::Bedroom, &name, 3000, 2900, 3500)
        })
        .collect();
    let (want, min, max) = if count == 1 {
        (3600, 3500, 4200)
    } else {
        (3500, 3300, 4200)
    };
    let name = if count == 1 {
        t("Bedroom", "Yatak odası")
    } else {
        t("Main bedroom", "Ebeveyn yatak odası")
    };
    bays.push(Bay::new(Use::Bedroom, name, want, min, max));
    bays
}

/// Bathroom, toilet and storage between the entrance and the end of the hall.
fn wet_rooms(
    brief: &FullBrief,
    s: &mut StoreyPlan,
    row: &Row,
    [from, to]: [Mm; 2],
    unit: u32,
    hall: usize,
) {
    let t = |en, tr| brief.text(en, tr);
    let bath = Bay::new(Use::Bath, t("Bathroom", "Banyo"), 2200, 1700, 2900);
    let wc = Bay::new(Use::Wc, "WC", 1300, 1200, 1700);
    let storage = Bay::new(Use::Storage, t("Storage", "Kiler"), 1800, 1200, 6000);
    let sets = [
        vec![bath.clone()],
        vec![wc.clone(), bath.clone()],
        vec![wc, bath, storage],
    ];
    let fitting = sets
        .into_iter()
        .rev()
        .find_map(|set| fill(&set, to - from).map(|widths| (set, widths)));
    let (set, widths) = fitting.unwrap_or_else(|| {
        let all = Bay::fixed(Use::Bath, t("Bathroom", "Banyo"), to - from);
        (vec![all], vec![to - from])
    });
    let mut u = from;
    for (bay, width) in set.iter().zip(widths) {
        let cell = s.add(
            row.rect([u, u + width], [0, WET]),
            bay.use_,
            &bay.name,
            Some(unit),
            None,
        );
        s.door(hall, cell, 800, DoorKind::Single, At::Middle);
        u += width;
    }
}

fn studio(brief: &FullBrief, s: &mut StoreyPlan, row: &Row, unit: u32, corridor: usize) {
    const BATH: Mm = 2000;
    let t = |en, tr| brief.text(en, tr);
    let id = Some(unit);
    let w = row.width;
    let room = s.add(
        row.rect([0, w], [WET, DEPTH]),
        Use::Living,
        t("Studio", "Stüdyo"),
        id,
        None,
    );
    let same = Some(s.room_of(room));
    s.add(
        row.rect([0, w - ENTRY - BATH], [0, WET]),
        Use::Kitchen,
        t("Kitchen", "Mutfak"),
        id,
        same,
    );
    let entry = s.add(
        row.rect([w - ENTRY, w], [0, WET]),
        Use::Hall,
        t("Entrance", "Antre"),
        id,
        None,
    );
    let bath = s.add(
        row.rect([w - ENTRY - BATH, w - ENTRY], [0, WET]),
        Use::Bath,
        t("Bathroom", "Banyo"),
        id,
        None,
    );
    s.door(corridor, entry, 1000, DoorKind::Single, At::Middle);
    s.door(entry, room, 900, DoorKind::Single, row.high());
    s.door(entry, bath, 800, DoorKind::Single, At::Middle);
    if brief.balconies {
        s.balconies.push(balcony(row, w.min(5000), room));
    }
}

/// A balcony along the living room, a little narrower than it.
fn balcony(row: &Row, living: Mm, cell: usize) -> Balcony {
    Balcony {
        rect: row.rect([400, living - 400], [DEPTH, DEPTH + BALCONY]),
        cell,
        side: if row.north { Side::North } else { Side::South },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_are_shared_out_by_largest_remainder() {
        let mix =
            [(1, 0.3), (2, 0.5), (3, 0.2)].map(|(bedrooms, share)| UnitShare { bedrooms, share });
        assert_eq!(apportion(4, &mix), vec![1, 2, 1]);
        assert_eq!(apportion(20, &mix), vec![6, 10, 4]);
        for n in 1..50 {
            assert_eq!(apportion(n, &mix).iter().sum::<u32>(), n);
        }
    }
}
