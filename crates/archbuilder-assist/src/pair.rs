//! Floors with two dwellings, left and right of a stair hall. Each has its living room to the
//! south and bedrooms and wet rooms to the north, with a hall between them.

use arc_base::{Error, Result};

use crate::apartment::elevators;
use crate::brief::{FullBrief, Shape};
use crate::core::{Core, FIRE_DOOR, Protection};
use crate::error::codes;
use crate::geom::{Axes, Mm, Rect, Side, mm, round_up};
use crate::names;
use crate::plan::{Balcony, BuildingPlan, DoorKind, ElevatorPlan, StoreyPlan, Use};
use crate::rules::Rules;
use crate::spine::{Bay, fill};
use crate::units::{BALCONY, apportion};
use crate::walls::At;

/// The depth of the southern rooms.
const SOUTH: Mm = 4700;
/// The depth of the hall in a dwelling.
const HALL: Mm = 1400;
/// The depth of the landing in front of the stair and the elevator.
const LANDING: Mm = 1700;
/// The width of the way in on the ground storey; above it is the toilet of the west dwelling.
const PASSAGE: Mm = 1700;
/// How far the main bedroom reaches past the end of the hall.
const DOOR_ZONE: Mm = 1300;
/// Grid lines run in the inner leaf of the outer walls.
const GRID: Mm = 250;

/// The rows of rooms of one dwelling, from the gable to the middle of the block.
struct Half {
    south: Vec<Bay>,
    north: Vec<Bay>,
    south_widths: Vec<Mm>,
    north_widths: Vec<Mm>,
    width: Mm,
}

/// Lays out a block with two dwellings on each floor.
///
/// # Errors
/// `ab.assist.no_layout` when the rooms of a dwelling cannot be arranged.
pub fn pair(brief: &FullBrief, rules: &Rules) -> Result<BuildingPlan> {
    let count = usize::try_from(brief.storeys).unwrap_or(1);
    let height = mm(brief.storey_height);
    let width = rules.mm("stair.min_width.residential").max(1200);
    // A door that withstands fire needs a landing behind it. There is no place for a lobby here.
    let protected = Protection::of(brief, rules, count).doors;
    let landing = if protected { width } else { 0 };
    let core = Core {
        protected,
        ..Core::new(brief, rules, width, landing, elevators(brief, rules).min(1))
    };
    let half_core = core.width() / 2;
    let depth = SOUTH + LANDING + core.stair.cell_depth;
    let sizes: Vec<u32> = apportion(2, &brief.unit_mix)
        .iter()
        .zip(&brief.unit_mix)
        .flat_map(|(n, share)| std::iter::repeat_n(share.bedrooms, *n as usize))
        .collect();
    let halves: Vec<Half> = sizes
        .iter()
        .filter_map(|b| half(brief, *b, half_core))
        .collect();
    let [west, east] = halves.as_slice() else {
        return Err(Error::new(codes::NO_LAYOUT).with_detail("reason", "dwelling"));
    };
    let length = west.width + east.width;
    let core_x = west.width - half_core;
    let landing = SOUTH + LANDING;
    let storeys = (0..count)
        .map(|k| {
            let mut s = StoreyPlan {
                name: names::storey(brief, k),
                elevation: height * Mm::try_from(k).unwrap_or(0),
                height,
                ..StoreyPlan::default()
            };
            let hall = stair_hall(brief, &core, &mut s, core_x, depth, k == 0);
            let first = 2 * u32::try_from(k).unwrap_or(0);
            let frame = Frame {
                length,
                depth,
                half_core,
                hall,
            };
            frame.dwelling(brief, &mut s, west, false, first, k == 0);
            frame.dwelling(brief, &mut s, east, true, first + 1, false);
            s.number_rooms(100 * u32::try_from(k + 1).unwrap_or(1) + 1);
            s
        })
        .collect();
    let stair = Rect::new(core_x, landing, core_x + core.stair.cell_width, depth);
    let stairs = (0..count.saturating_sub(1))
        .map(|k| core.stair.in_cell(k, stair, Side::South, true))
        .collect();
    let lift = Rect::new(
        stair.x1,
        landing,
        core_x + core.width(),
        landing + core.shaft[1],
    );
    let has_lift = core.elevators > 0;
    let elevators = has_lift
        .then(|| ElevatorPlan {
            center: lift.center(),
            to: [lift.center()[0], landing - 1000],
            car: [core.car[0], core.car[1]],
            door: core.car[2],
        })
        .into_iter()
        .collect();
    Ok(BuildingPlan {
        name: brief.name.clone(),
        origin: [0, 0],
        turn: 0,
        footprint: Rect::new(0, 0, length, depth),
        storeys,
        stairs,
        elevators,
        shafts: core
            .riser(&Axes {
                at: [core_x, landing],
                along: Side::East,
                facade: Side::North,
            })
            .into_iter()
            .collect(),
        roof: brief.roof,
        shape: Shape::Bar,
        court: None,
        blind: Vec::new(),
        grid_x: vec![GRID, core_x, core_x + core.width(), length - GRID],
        grid_y: vec![GRID, SOUTH, SOUTH + HALL, depth - GRID],
    })
}

/// The landing with the stair, the elevator and the riser; returns the landing's cell.
fn stair_hall(
    brief: &FullBrief,
    core: &Core,
    s: &mut StoreyPlan,
    x: Mm,
    depth: Mm,
    ground: bool,
) -> usize {
    let t = |en, tr| brief.text(en, tr);
    let landing = SOUTH + LANDING;
    let end = x + core.width();
    let hall = s.add(
        Rect::new(x, SOUTH, end, landing),
        Use::Corridor,
        t("Stair hall", "Merdiven holü"),
        None,
        None,
    );
    let room = Some(s.room_of(hall));
    let stair_end = x + core.stair.cell_width;
    let stair = s.add(
        Rect::new(x, landing, stair_end, depth),
        Use::Stair,
        t("Stair", "Merdiven"),
        None,
        room.filter(|_| !core.protected),
    );
    if core.protected {
        let (from, to) = if ground { (stair, hall) } else { (hall, stair) };
        s.door(from, to, FIRE_DOOR, DoorKind::Fire, At::Middle);
    }
    if ground {
        let way_in = s.add(
            Rect::new(x - PASSAGE, SOUTH, x, depth),
            Use::Corridor,
            t("Entrance hall", "Bina girişi"),
            None,
            room,
        );
        s.outer_door(way_in, Side::North, 1200, DoorKind::Single, At::Middle);
    }
    if core.elevators > 0 {
        let back = landing + core.shaft[1];
        let lift = s.add(
            Rect::new(stair_end, landing, end, back),
            Use::Elevator,
            t("Lift", "Asansör"),
            None,
            None,
        );
        s.door(hall, lift, core.car[2], DoorKind::Sliding, At::Middle);
        s.add(
            Rect::new(stair_end, back, end, depth),
            Use::Services,
            t("Services", "Tesisat"),
            None,
            None,
        );
    }
    hall
}

/// Finds the arrangement of a dwelling's rooms with the shortest facade.
fn half(brief: &FullBrief, bedrooms: u32, half_core: Mm) -> Option<Half> {
    let t = |en, tr| brief.text(en, tr);
    let bed = |n: usize| {
        let name = names::numbered(t("Bedroom", "Yatak odası"), n);
        Bay::new(Use::Bedroom, &name, 3300, 3000, 4000)
    };
    let kitchen = Bay::new(Use::Kitchen, t("Kitchen", "Mutfak"), 3000, 2600, 4200);
    let living = Bay::new(Use::Living, t("Living room", "Salon"), 5500, 5300, 7000);
    let main = Bay::new(
        Use::Bedroom,
        t("Main bedroom", "Ebeveyn yatak odası"),
        3600,
        3400,
        4400,
    );
    let bath = Bay::new(Use::Bath, t("Bathroom", "Banyo"), 2200, 2000, 2800);
    let wc = Bay::fixed(Use::Wc, "WC", PASSAGE);
    let mut free: Vec<Bay> = (2..=usize::try_from(bedrooms).unwrap_or(1))
        .map(bed)
        .collect();
    free.push(kitchen);
    let storage = Bay::new(Use::Storage, t("Storage", "Kiler"), 1500, 1200, 3000);
    let sum = |row: &[Bay], f: fn(&Bay) -> Mm| row.iter().map(f).sum::<Mm>();
    let mut best: Option<(Mm, Half)> = None;
    for mask in 0_u32..(1 << free.len()) {
        let side = |bit: u32| {
            free.iter()
                .enumerate()
                .filter(move |(i, _)| (mask >> i) & 1 == bit)
                .map(|(_, b)| b.clone())
        };
        for extra in [None, Some(storage.clone())] {
            let mut south: Vec<Bay> = side(1).collect();
            south.push(living.clone());
            let mut north = vec![main.clone()];
            north.extend(side(0));
            north.push(bath.clone());
            let penalty = if extra.is_some() { 600 } else { 0 };
            north.extend(extra);
            north.push(wc.clone());
            let low = sum(&south, |b| b.min).max(sum(&north, |b| b.min) + half_core);
            let high = sum(&south, |b| b.max).min(sum(&north, |b| b.max) + half_core);
            let want = (sum(&south, |b| b.want) + sum(&north, |b| b.want) + half_core) / 2;
            let width = round_up(want.clamp(low, high.max(low)), 100);
            let fitting = fill(&south, width).zip(fill(&north, width - half_core));
            let Some((south_widths, north_widths)) = fitting else {
                continue;
            };
            if best.as_ref().is_none_or(|(c, _)| width + penalty < *c) {
                let half = Half {
                    south,
                    north,
                    south_widths,
                    north_widths,
                    width,
                };
                best = Some((width + penalty, half));
            }
        }
    }
    best.map(|(_, half)| half)
}

/// What the two dwellings of a floor share.
struct Frame {
    length: Mm,
    depth: Mm,
    half_core: Mm,
    hall: usize,
}

impl Frame {
    /// Adds one dwelling. `u` runs from the gable to the middle of the block.
    fn dwelling(
        &self,
        brief: &FullBrief,
        s: &mut StoreyPlan,
        half: &Half,
        east: bool,
        unit: u32,
        passage: bool,
    ) {
        let t = |en, tr| brief.text(en, tr);
        let id = Some(unit);
        let rect = |u: [Mm; 2], y: [Mm; 2]| {
            let x = |u: Mm| if east { self.length - u } else { u };
            Rect::new(x(u[0]), y[0], x(u[1]), y[1])
        };
        let back = SOUTH + HALL;
        // The first room of each row reaches past the start of the hall, so that its door fits.
        let first = |row: &[Mm]| row.first().copied().unwrap_or(3400);
        let start = first(&half.north_widths).min(first(&half.south_widths)) - DOOR_ZONE;
        let end = half.width - self.half_core - if passage { PASSAGE } else { 0 };
        let hall = s.add(
            rect([start, end], [SOUTH, back]),
            Use::Hall,
            t("Hall", "Hol"),
            id,
            None,
        );
        s.door(
            self.hall_beside(s, passage),
            hall,
            1000,
            DoorKind::Single,
            At::Middle,
        );
        let mut kitchen = None;
        let mut living = None;
        let mut u = 0;
        for (bay, w) in half.north.iter().zip(&half.north_widths) {
            let area = rect([u, u + w], [back, self.depth]);
            if passage && bay.use_ == Use::Wc {
                break;
            }
            let cell = s.add(area, bay.use_, &bay.name, id, None);
            if u == 0 {
                // The main bedroom ends the hall.
                let room = Some(s.room_of(cell));
                let part = s.add(
                    rect([0, start], [SOUTH, back]),
                    Use::Bedroom,
                    &bay.name,
                    id,
                    room,
                );
                s.door(hall, part, 900, DoorKind::Single, At::Middle);
            } else {
                let width = if bay.use_ == Use::Bedroom || bay.use_ == Use::Kitchen {
                    900
                } else {
                    800
                };
                s.door(hall, cell, width, DoorKind::Single, At::Middle);
            }
            if bay.use_ == Use::Kitchen {
                kitchen = Some(cell);
            }
            u += w;
        }
        u = 0;
        for (bay, w) in half.south.iter().zip(&half.south_widths) {
            let cell = s.add(rect([u, u + w], [0, SOUTH]), bay.use_, &bay.name, id, None);
            let toward_middle = if east { At::Low } else { At::High };
            let at = if bay.use_ == Use::Living {
                At::Middle
            } else {
                toward_middle
            };
            s.door(hall, cell, 900, DoorKind::Single, at);
            if bay.use_ == Use::Living {
                living = Some(cell);
                if brief.balconies {
                    s.balconies.push(Balcony {
                        rect: rect([u + 400, u + w - 400], [-BALCONY, 0]),
                        cell,
                        side: Side::South,
                    });
                }
            } else if bay.use_ == Use::Kitchen {
                kitchen = Some(cell);
            }
            u += w;
        }
        if let (Some(kitchen), Some(living)) = (kitchen, living)
            && let (Some(a), Some(b)) = (s.cells.get(kitchen), s.cells.get(living))
            && a.rect.shared_edge(&b.rect).is_some()
        {
            s.door(living, kitchen, 1500, DoorKind::Opening, At::Middle);
        }
    }

    /// The common cell beside the dwelling's hall.
    fn hall_beside(&self, s: &StoreyPlan, passage: bool) -> usize {
        if passage {
            s.cells
                .iter()
                .enumerate()
                .filter(|(_, c)| c.use_ == Use::Corridor)
                .map(|(i, _)| i)
                .nth(1)
                .unwrap_or(self.hall)
        } else {
            self.hall
        }
    }
}
