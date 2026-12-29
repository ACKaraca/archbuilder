//! Buildings designed from a room list: offices, schools, health centres, public buildings,
//! hotels and student residences. Every storey has corridors with a row of rooms on both sides, or
//! on the outer side of a slim building with wings; the stairs, the elevators and the toilets are
//! at the same place on every storey, and the entrance hall is in the middle of the row at the
//! street.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::{Error, Result};

use crate::brief::{BuildingType, FullBrief, RoomWish, Shape, StoreyWish};
use crate::check::{corridor_rule, dead_end, egress_rules, load_rule, longest_way};
use crate::core::Core;
use crate::error::codes;
use crate::geom::{Axes, Mm, Rect, Rng, Side, mm, round_up, square_meters};
use crate::names;
use crate::plan::{BuildingPlan, DoorKind, Plan, StoreyPlan, Use};
use crate::rules::Rules;
use crate::spine::{Bay, fill};
use crate::walls::{At, EXTERIOR, PARTY};
use crate::wings::{self, Section, Wings};

/// Grid lines run in the inner leaf of the outer walls.
const GRID: Mm = 250;
/// The most storeys added when the rooms do not fit in the storeys asked for.
const MORE_STOREYS: usize = 4;
/// The bathroom of a guest room, along and across the corridor.
const BATH: [Mm; 2] = [1950, 2400];
/// The area from which a room gets a door with two leaves.
const LARGE: f64 = 60.0;

/// The least depth of a row of rooms in a small building.
const ROW: Mm = 4500;
/// The gross area, m², below which a building is small.
const SMALL: f64 = 400.0;
/// The area of an open office for one desk, m².
const DESK: f64 = 5.0;
/// The area of a room for servers, m².
const SERVERS: f64 = 11.0;
/// The least width of a room.
const LEAST: Mm = 2400;
/// The length from which a hall gets a second door in a building with wings.
const LONG_HALL: Mm = 12_000;

/// How many of a room.
#[derive(Clone, Copy)]
enum Count {
    /// So many in the building, or on each storey for a room that every storey has.
    Fixed(usize),
    /// So many that they take this share of the rooms' area.
    Share(f64),
}

/// A line of the room list.
struct Line {
    use_: Use,
    name: (&'static str, &'static str),
    storey: StoreyWish,
    count: Count,
    /// The area of one, m².
    area: f64,
}

/// What a building type is made of.
struct Program {
    /// The depth of a row of rooms.
    band: Mm,
    /// The clear width of the corridor.
    corridor: Mm,
    stair: Mm,
    /// The part of the gross area that is rooms.
    efficiency: f64,
    lines: &'static [Line],
    /// What fills a row that the list leaves open: on the ground storey and above.
    spare: [&'static [(Use, &'static str, &'static str)]; 2],
}

const fn line(
    use_: Use,
    name: (&'static str, &'static str),
    storey: StoreyWish,
    count: Count,
    area: f64,
) -> Line {
    Line {
        use_,
        name,
        storey,
        count,
        area,
    }
}

use Count::{Fixed, Share};
use StoreyWish::{All, Any, Ground, Upper};

const SCHOOL: Program = Program {
    band: 7200,
    corridor: 2400,
    stair: 1500,
    efficiency: 0.68,
    lines: &[
        line(
            Use::Lobby,
            ("Entrance hall", "Giriş holü"),
            Ground,
            Fixed(1),
            58.0,
        ),
        line(
            Use::MultiPurpose,
            ("Multi-purpose hall", "Çok amaçlı salon"),
            Ground,
            Fixed(1),
            115.0,
        ),
        line(
            Use::Office,
            ("Teachers' room", "Öğretmenler odası"),
            Ground,
            Fixed(1),
            43.0,
        ),
        line(
            Use::Office,
            ("Head's office", "Müdür odası"),
            Ground,
            Fixed(1),
            24.0,
        ),
        line(Use::Library, ("Library", "Kütüphane"), Any, Fixed(1), 86.0),
        line(
            Use::Classroom,
            ("Classroom", "Derslik"),
            Any,
            Share(0.62),
            57.0,
        ),
        line(
            Use::Laboratory,
            ("Laboratory", "Laboratuvar"),
            Upper,
            Share(0.06),
            72.0,
        ),
    ],
    spare: [
        &[
            (Use::Classroom, "Workshop", "Atölye"),
            (Use::MultiPurpose, "Canteen", "Kantin"),
            (Use::Office, "Guidance office", "Rehberlik"),
        ],
        &[
            (Use::Classroom, "Study room", "Etüt odası"),
            (Use::Classroom, "Music room", "Müzik odası"),
            (Use::Classroom, "Art room", "Resim atölyesi"),
        ],
    ],
};

const CLINIC: Program = Program {
    band: 6000,
    corridor: 2200,
    stair: 1500,
    efficiency: 0.66,
    lines: &[
        line(
            Use::Lobby,
            ("Entrance and registration", "Giriş ve kayıt"),
            Ground,
            Fixed(1),
            48.0,
        ),
        line(
            Use::Laboratory,
            ("Laboratory", "Laboratuvar"),
            Ground,
            Fixed(1),
            30.0,
        ),
        line(
            Use::Waiting,
            ("Waiting area", "Bekleme"),
            All,
            Fixed(1),
            32.0,
        ),
        line(
            Use::Consulting,
            ("Consulting room", "Muayene odası"),
            Any,
            Share(0.50),
            18.0,
        ),
        line(
            Use::Laboratory,
            ("Treatment room", "Tedavi odası"),
            Any,
            Share(0.15),
            24.0,
        ),
        line(
            Use::Office,
            ("Staff room", "Personel odası"),
            Any,
            Fixed(1),
            22.0,
        ),
        line(Use::Archive, ("Archive", "Arşiv"), Any, Fixed(1), 16.0),
    ],
    spare: [
        &[
            (Use::Consulting, "Emergency room", "Acil müdahale"),
            (Use::Storage, "Medical store", "Tıbbi depo"),
            (Use::Consulting, "Vaccination room", "Aşı odası"),
        ],
        &[
            (Use::Meeting, "Meeting room", "Toplantı odası"),
            (Use::Office, "Administration", "İdare"),
            (Use::Consulting, "Consulting room", "Muayene odası"),
        ],
    ],
};

const PUBLIC: Program = Program {
    band: 7200,
    corridor: 2400,
    stair: 1500,
    efficiency: 0.66,
    lines: &[
        line(
            Use::Lobby,
            ("Entrance hall", "Giriş holü"),
            Ground,
            Fixed(1),
            86.0,
        ),
        line(
            Use::OpenOffice,
            ("Service hall", "Hizmet salonu"),
            Ground,
            Fixed(1),
            100.0,
        ),
        line(
            Use::MultiPurpose,
            ("Multi-purpose hall", "Çok amaçlı salon"),
            Ground,
            Fixed(1),
            120.0,
        ),
        line(Use::Office, ("Office", "Ofis"), Any, Share(0.45), 22.0),
        line(
            Use::Meeting,
            ("Meeting room", "Toplantı odası"),
            Any,
            Share(0.12),
            40.0,
        ),
        line(Use::Archive, ("Archive", "Arşiv"), Any, Share(0.05), 22.0),
    ],
    spare: [
        &[
            (Use::Waiting, "Waiting area", "Bekleme alanı"),
            (Use::MultiPurpose, "Exhibition area", "Sergi alanı"),
            (Use::Office, "Information office", "Danışma"),
        ],
        &[
            (Use::OpenOffice, "Open office", "Açık ofis"),
            (Use::Library, "Reading room", "Okuma salonu"),
            (Use::Meeting, "Council room", "Meclis salonu"),
        ],
    ],
};

const HOTEL: Program = Program {
    band: 7500,
    corridor: 1700,
    stair: 1500,
    efficiency: 0.70,
    lines: &[
        line(Use::Lobby, ("Lobby", "Lobi"), Ground, Fixed(1), 75.0),
        line(
            Use::MultiPurpose,
            ("Restaurant", "Restoran"),
            Ground,
            Fixed(1),
            110.0,
        ),
        line(
            Use::Technical,
            ("Hotel kitchen", "Otel mutfağı"),
            Ground,
            Fixed(1),
            45.0,
        ),
        line(Use::Office, ("Office", "Ofis"), Ground, Fixed(1), 20.0),
        line(
            Use::GuestRoom,
            ("Guest room", "Oda"),
            Upper,
            Share(0.74),
            28.0,
        ),
    ],
    spare: [
        &[
            (Use::Meeting, "Meeting room", "Toplantı salonu"),
            (Use::Waiting, "Lounge", "Lounge"),
            (Use::MultiPurpose, "Fitness room", "Fitness salonu"),
        ],
        &[(Use::Waiting, "Lounge", "Kat salonu")],
    ],
};

const DORMITORY: Program = Program {
    band: 6600,
    corridor: 1700,
    stair: 1500,
    efficiency: 0.68,
    lines: &[
        line(
            Use::Lobby,
            ("Entrance hall", "Giriş holü"),
            Ground,
            Fixed(1),
            45.0,
        ),
        line(
            Use::MultiPurpose,
            ("Dining hall", "Yemekhane"),
            Ground,
            Fixed(1),
            80.0,
        ),
        line(
            Use::Office,
            ("Management", "Yönetim"),
            Ground,
            Fixed(1),
            18.0,
        ),
        line(
            Use::Classroom,
            ("Study room", "Etüt odası"),
            All,
            Fixed(1),
            40.0,
        ),
        line(Use::GuestRoom, ("Room", "Oda"), Any, Share(0.62), 23.0),
        line(
            Use::Storage,
            ("Laundry", "Çamaşırhane"),
            All,
            Fixed(1),
            14.0,
        ),
    ],
    spare: [
        &[
            (Use::Waiting, "Common room", "Ortak oda"),
            (Use::MultiPurpose, "Games room", "Oyun salonu"),
        ],
        &[(Use::Waiting, "Common room", "Ortak oda")],
    ],
};

const OFFICE: Program = Program {
    band: 6300,
    corridor: 1800,
    stair: 1500,
    efficiency: 0.70,
    lines: &[
        line(Use::Lobby, ("Lobby", "Giriş holü"), Ground, Fixed(1), 45.0),
        line(
            Use::Office,
            ("Reception", "Danışma"),
            Ground,
            Fixed(1),
            17.0,
        ),
        line(
            Use::Kitchen,
            ("Kitchenette", "Çay ocağı"),
            All,
            Fixed(1),
            14.0,
        ),
        line(
            Use::OpenOffice,
            ("Open office", "Açık ofis"),
            Any,
            Share(0.48),
            78.0,
        ),
        line(Use::Office, ("Office", "Ofis"), Any, Share(0.22), 17.0),
        line(
            Use::Meeting,
            ("Meeting room", "Toplantı odası"),
            Any,
            Share(0.12),
            28.0,
        ),
        line(Use::Archive, ("Archive", "Arşiv"), Any, Share(0.04), 15.0),
    ],
    spare: [
        &[
            (Use::Meeting, "Conference room", "Konferans salonu"),
            (Use::Waiting, "Visitors' lounge", "Ziyaretçi salonu"),
            (Use::MultiPurpose, "Cafeteria", "Kafeterya"),
        ],
        &[
            (Use::OpenOffice, "Open office", "Açık ofis"),
            (Use::Meeting, "Project room", "Proje odası"),
            (Use::Waiting, "Break room", "Dinlenme odası"),
        ],
    ],
};

const PROGRAMS: [&Program; 6] = [&SCHOOL, &CLINIC, &PUBLIC, &HOTEL, &DORMITORY, &OFFICE];

/// The room list of a building type.
fn program(kind: BuildingType) -> &'static Program {
    match kind {
        BuildingType::School => &SCHOOL,
        BuildingType::Clinic => &CLINIC,
        BuildingType::Public => &PUBLIC,
        BuildingType::Hotel => &HOTEL,
        BuildingType::Dormitory => &DORMITORY,
        _ => &OFFICE,
    }
}

/// The room that a building of a type is counted by, in English: the name of its line.
fn main_room(kind: BuildingType) -> &'static str {
    match kind {
        BuildingType::School => "Classroom",
        BuildingType::Clinic => "Consulting room",
        BuildingType::Hotel => "Guest room",
        BuildingType::Dormitory => "Room",
        _ => "Office",
    }
}

/// How many people a main room is for, in the types where their number tells how many there are.
#[must_use]
pub fn people_in_a_room(kind: BuildingType) -> Option<u32> {
    match kind {
        BuildingType::School => Some(30),
        BuildingType::Hotel | BuildingType::Dormitory => Some(2),
        _ => None,
    }
}

/// Whether a line of the room list has the main rooms.
fn is_main(kind: BuildingType, line: &Line) -> bool {
    line.name.0 == main_room(kind)
}

/// How many main rooms a plan has.
#[must_use]
pub fn main_rooms(plan: &Plan) -> usize {
    let kind = plan.brief.building_type;
    let Some(line) = program(kind).lines.iter().find(|l| is_main(kind, l)) else {
        return 0;
    };
    if kind.residential() && kind != BuildingType::Dormitory {
        return 0;
    }
    let name = plan.brief.text(line.name.0, line.name.1);
    let mut rooms = BTreeSet::new();
    for (b, building) in plan.buildings.iter().enumerate() {
        for (k, storey) in building.storeys.iter().enumerate() {
            for cell in &storey.cells {
                // Several of them have their number behind the name.
                let same = cell
                    .name
                    .strip_prefix(name)
                    .is_some_and(|rest| rest.trim().chars().all(|c| c.is_ascii_digit()));
                if cell.use_ == line.use_ && same {
                    rooms.insert((b, k, cell.room));
                }
            }
        }
    }
    rooms.len()
}

/// How much smaller or larger than usual the halls are in a building of `rooms` m² of rooms.
fn hall_size(rooms: f64) -> f64 {
    (rooms / 1800.0).sqrt().clamp(0.6, 1.2)
}

/// The gross area, m², that a building with so many main rooms has.
#[must_use]
pub fn area_for(kind: BuildingType, main_rooms: u32, storeys: u32) -> f64 {
    let program = program(kind);
    let main = |l: &&Line| is_main(kind, l);
    let main_area =
        f64::from(main_rooms) * program.lines.iter().find(main).map_or(20.0, |l| l.area);
    let halls = hall_size(main_area * 1.6);
    let mut fixed = 0.0;
    let mut share = 0.0;
    for line in program.lines.iter().filter(|l| !main(l)) {
        match line.count {
            Count::Fixed(n) => {
                let times = if line.storey == All { storeys } else { 1 };
                let scale = if line.area > 40.0 { halls } else { 1.0 };
                fixed += line.area * scale * f64::from(times) * whole_number(n);
            }
            Count::Share(s) => share += s,
        }
    }
    (main_area + fixed) / (1.0 - share) / program.efficiency
}

fn whole_number(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

/// The widths of the toilets beside the stair, the same on every storey.
fn toilets(brief: &FullBrief, compact: bool) -> Vec<Bay> {
    let t = |en, tr| brief.text(en, tr);
    if is_small(brief) {
        let asked = wishes(brief).into_iter().filter(|w| w.use_ == Use::Wc);
        let mut asked: Vec<Bay> = asked
            .flat_map(|w| {
                // A row is so deep that a toilet is no wider than its door and basin need.
                let wide = crate::furniture::is_accessible(&w.name);
                let width = match w.area {
                    a if a > 12.0 => 2600,
                    _ if wide => 2000,
                    _ => 1500,
                };
                std::iter::repeat_n(Bay::fixed(Use::Wc, &w.name, width), w.count)
            })
            .take(6)
            .collect();
        if !asked.is_empty() {
            let all = |b: &Bay| crate::furniture::is_accessible(&b.name);
            if !brief.only_these_rooms && asked.iter().all(all) {
                asked.push(Bay::fixed(Use::Wc, "WC", 1500));
            }
            return asked;
        }
        return vec![
            Bay::fixed(Use::Wc, "WC", 1500),
            Bay::fixed(Use::Wc, t("Accessible WC", "Engelli WC"), 2000),
        ];
    }
    // One cabin and basin each serve up to thirty people on a storey.
    let few = is_staffed(brief) && brief.occupants <= 30 * brief.storeys.max(1);
    let width = if compact || few { 1800 } else { 2600 };
    let mut bays = vec![
        Bay::fixed(Use::Wc, t("WC women", "WC kadın"), width),
        Bay::fixed(Use::Wc, t("WC men", "WC erkek"), width),
        Bay::fixed(Use::Wc, t("Accessible WC", "Engelli WC"), 2000),
    ];
    if brief.building_type == BuildingType::Dormitory {
        bays.push(Bay::fixed(Use::Bath, t("Showers", "Duşlar"), 3300));
    }
    bays
}

/// A small straight building of a given size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Compact {
    /// Along the corridor.
    pub length: Mm,
    /// Across it.
    pub depth: Mm,
    /// Whether the corridor runs away from the street, with the entrance hall at its end.
    pub turned: bool,
    /// How many of its ends stand against a neighbour.
    pub borders: usize,
}

impl Compact {
    /// Draws the building; `None` when the rooms or the stairs do not fit.
    #[must_use]
    pub fn build(self, brief: &FullBrief, rules: &Rules) -> Option<BuildingPlan> {
        let storeys = usize::try_from(brief.storeys).unwrap_or(1);
        // One stair where the ways to it are short enough, else one at each end.
        let sets: &[&[usize]] = if storeys > 1 {
            &[&[0], &[0, 1]]
        } else {
            &[&[]]
        };
        let mut plan = sets.iter().find_map(|stairs| {
            let plan = self.filled(brief, rules, storeys, stairs)?;
            (stairs.len() != 1 || one_stair_will_do(brief, rules, &plan)).then_some(plan)
        })?;
        plan.blind = [Side::West, Side::East]
            .into_iter()
            .take(self.borders)
            .collect();
        Some(if self.turned { plan.turned() } else { plan })
    }

    /// The depths of the row without the stair and of the one with it, which is as deep as the
    /// stair needs; the other one takes the rest.
    fn rows(self, program: &Program, core: Option<&Core>, corridor: Mm) -> Option<[Mm; 2]> {
        let rows = self.depth - corridor - PARTY;
        let stair = core.map_or(0, |c| c.lobby + c.stair.cell_depth);
        let band = (rows / 2 / 50 * 50).max(stair).min(program.band);
        let front = rows - band;
        let fits = core.is_none_or(|c| c.lobby == 0) && (ROW..=program.band).contains(&front);
        fits.then_some([front, band])
    }

    /// The stairs and the toilets take more of a small storey, so there are as many rooms as
    /// there is place for.
    fn filled(
        self,
        brief: &FullBrief,
        rules: &Rules,
        storeys: usize,
        stairs: &[usize],
    ) -> Option<BuildingPlan> {
        let form = (Shape::Bar, None, false, self.turned);
        (8..=20).rev().step_by(2).find_map(|share| {
            let mut rng = Rng::new(brief.seed);
            let rooms = FullBrief {
                gross_area: brief.gross_area * f64::from(share) / 20.0,
                area_asked: brief.area_asked || brief.gross_area < SMALL,
                ..brief.clone()
            };
            arrange(&rooms, rules, storeys, stairs, form, Some(self), &mut rng)
        })
    }
}

/// What every storey of a building has in common, whatever its form.
struct Frame {
    program: &'static Program,
    core: Option<Core>,
    toilets: Vec<Bay>,
    /// What a storey of guest rooms has in their place.
    instead: [Bay; 2],
    /// The depth of a row of rooms.
    band: Mm,
    /// The same of the row at the street of a straight building.
    front: Mm,
    /// The width of the corridor with its walls.
    corridor: Mm,
    /// The size, when it is given.
    compact: Option<Compact>,
    /// Whether the corridor runs away from the street, with the entrance hall at its end.
    turned: bool,
    /// Whether the only stair is at the end of the building.
    at_end: bool,
}

/// Where everything stands on a storey: the parts of the rows that are free for rooms, and the
/// fixed parts between them.
struct Layout {
    shape: Shape,
    size: [Mm; 2],
    court: Option<Rect>,
    corridors: Vec<Rect>,
    exits: Vec<(usize, Side)>,
    /// The entrance hall is in the first one.
    free: Vec<(Axes, Mm)>,
    core: Axes,
    /// The stairs after the first.
    stairs: Vec<Axes>,
    toilets: Axes,
    /// Whether another wing stands in front of the toilets.
    unlit: bool,
    /// Ends of rows without a facade, and what is there.
    dark: Vec<(Axes, Vec<Bay>)>,
    grid: [Vec<Mm>; 2],
}

impl Frame {
    /// A room of about this area in a row.
    fn bay(&self, use_: Use, name: &str, area: f64) -> Bay {
        // The clear depth of a row, and the walls beside a room.
        let clear = self.band - EXTERIOR - PARTY / 2;
        let least = if use_ == Use::GuestRoom { 3700 } else { LEAST };
        let want = round_up(mm(area) * 1000 / clear + 150, 100).max(least);
        // Three rooms side by side are the least a small building can do with.
        let narrow = if self.at_end { 75 } else { 90 };
        let min = (want * narrow / 100).max(least);
        let most = if self.at_end { 12 } else { 14 };
        Bay::new(use_, name, want, min, want * most / 10)
    }

    fn depth(&self) -> Mm {
        self.front + self.corridor + self.band
    }

    /// What the row with the stairs of a compact building has left over is of use too.
    fn settle(&mut self, brief: &FullBrief, stairs: usize) {
        match (self.compact, stairs) {
            (Some(compact), 1) => self.put_at_end(brief, compact.length),
            (Some(compact), 2) => {
                let rest = compact.length - self.fixed(2);
                if (1..LEAST).contains(&rest) {
                    self.fill_rest(brief, rest);
                }
            }
            _ => {}
        }
    }

    /// Beside the stair and the toilets of a small building there is no place for a room at both
    /// sides: they go to an end, and what is left there is a store.
    fn put_at_end(&mut self, brief: &FullBrief, length: Mm) {
        let rest = length - self.fixed(1) - 450;
        let Some(core) = &mut self.core else { return };
        if !(0..2 * LEAST).contains(&rest) || !is_small(brief) {
            return;
        }
        // The outer wall is thicker.
        core.stair.cell_width += 450;
        self.at_end = true;
        if rest < LEAST {
            self.fill_rest(brief, rest);
        }
    }

    /// What is too narrow for a room is a store, or makes the last toilet wider.
    fn fill_rest(&mut self, brief: &FullBrief, rest: Mm) {
        if let (0..1400, Some(last)) = (rest, self.toilets.last_mut()) {
            *last = Bay::fixed(last.use_, &last.name, last.want + rest);
        } else {
            let name = brief.text("Cleaning room", "Temizlik odası");
            self.toilets.push(Bay::fixed(Use::Storage, name, rest));
        }
    }

    /// The core, the toilets and the other stairs in a row.
    fn fixed(&self, stairs: Mm) -> Mm {
        let toilets: Mm = self.toilets.iter().map(|b| b.want).sum();
        let (core, stair) = self
            .core
            .map_or((0, 0), |c| (c.width(), c.stair.cell_width));
        core + (stairs - 1).max(0) * stair + toilets
    }

    /// A straight building with so many stairs: near the middle, at both ends, or at both ends
    /// and in the middle.
    fn bar(&self, length: Mm, stairs: Mm) -> Layout {
        let [ya, yb] = [self.front, self.front + self.corridor];
        let row = |x: Mm, north: bool| Axes {
            at: [x, if north { yb } else { ya }],
            along: Side::East,
            facade: if north { Side::North } else { Side::South },
        };
        let stair = self.core.map_or(0, |c| c.stair.cell_width);
        let core = if stairs == 1 && !self.at_end {
            (length - self.fixed(1)) / 2 / 300 * 300
        } else {
            0
        };
        let toilets = core + self.core.map_or(0, |c| c.width());
        let end = core + self.fixed(1);
        let middle = (length - stair) / 2 / 100 * 100;
        let (free, stairs) = match stairs {
            0 => (vec![(0, 0), (end, length)], vec![]),
            1 => (vec![(0, core), (end, length)], vec![]),
            2 => (vec![(0, 0), (end, length - stair)], vec![length - stair]),
            _ => (
                vec![(end, middle), (middle + stair, length - stair)],
                vec![middle, length - stair],
            ),
        };
        let depth = self.depth();
        Layout {
            shape: Shape::Bar,
            size: [length, depth],
            court: None,
            corridors: vec![Rect::new(0, ya, length, yb)],
            // None at a neighbour, nor beside an entrance hall at the end.
            exits: [Side::West, Side::East]
                .into_iter()
                .skip(
                    self.compact
                        .map_or(0, |c| c.borders)
                        .max(usize::from(self.turned)),
                )
                .map(|side| (0, side))
                .collect(),
            free: std::iter::once((row(0, false), length))
                .chain(free.into_iter().map(|(a, b)| (row(a, true), b - a)))
                .collect(),
            core: row(core, true),
            stairs: stairs.into_iter().map(|x| row(x, true)).collect(),
            toilets: row(toilets, true),
            unlit: false,
            dark: Vec::new(),
            grid: [grid(length, &[]), vec![GRID, ya, yb, depth - GRID]],
        }
    }

    /// A building with wings and stairs at some of the places for them; `None` when a row is too short for what is in it.
    fn winged(
        &self,
        brief: &FullBrief,
        wings: &Wings,
        shape: Shape,
        places: &[usize],
    ) -> Option<Layout> {
        let t = |en, tr| brief.text(en, tr);
        let stair = self.core.map_or(0, |c| c.stair.cell_width);
        let toilets: Mm = self.toilets.iter().map(|b| b.want).sum();
        // What each end of each row has.
        let mut taken = vec![[0; 2]; wings.strips.len()];
        let mut core = None;
        let mut others = Vec::new();
        let mut dark = Vec::new();
        let mut toilets_at = None;
        // The toilets are at the first place, also without a stair.
        let mut order: Vec<(usize, bool, Option<bool>)> = std::iter::once(&0)
            .chain(places.iter().skip(1))
            .filter_map(|i| Some((*i, *wings.stairs.get(*i)?)))
            .map(|(i, (row, end))| (row, end, Some(i == 0)))
            .collect();
        for row in 0..wings.strips.len() {
            for end in [false, true] {
                if !order.iter().any(|&(r, e, _)| (r, e) == (row, end)) {
                    order.push((row, end, None));
                }
            }
        }
        for (row, end, first) in order {
            let strip = wings.strips.get(row)?;
            let (axes, unlit) = (strip.from(end), strip.dark_at(end));
            let mut u = 0;
            if first == Some(true) {
                // The toilets in the dark corner, else beside the stair.
                let width = self.core.map_or(0, |c| c.width());
                let (at, stair_at) = if unlit > 0 { (0, toilets) } else { (width, 0) };
                toilets_at = Some(axes.moved(at));
                core = Some(axes.moved(stair_at));
                u = toilets + width;
            } else {
                if unlit > 0 {
                    let half = unlit / 2;
                    let store = Bay::fixed(Use::Storage, t("Store", "Depo"), half);
                    let plant = t("Technical room", "Teknik oda");
                    dark.push((
                        axes,
                        vec![store, Bay::fixed(Use::Technical, plant, unlit - half)],
                    ));
                    u = unlit;
                }
                if first.is_some() {
                    others.push(axes.moved(u));
                    u += stair;
                }
            }
            *taken.get_mut(row)?.get_mut(usize::from(end))? = u;
        }
        let free: Vec<(Axes, Mm)> = wings
            .strips
            .iter()
            .zip(&taken)
            .map(|(s, [a, b])| (s.axes.moved(*a), s.length - a - b))
            .collect();
        if free.iter().any(|(_, length)| *length < 0) {
            return None;
        }
        let [a, h] = wings.size;
        Some(Layout {
            shape,
            size: wings.size,
            court: wings.court,
            corridors: wings.corridors.clone(),
            exits: wings.exits.clone(),
            free,
            core: core?,
            stairs: others,
            toilets: toilets_at?,
            unlit: wings
                .stairs
                .first()
                .and_then(|(row, end)| Some(wings.strips.get(*row)?.dark_at(*end)))?
                > 0,
            dark,
            grid: [grid(a, &wings.lines[0]), grid(h, &wings.lines[1])],
        })
    }
}

/// Grid lines: both outer walls, the walls along the corridors, and between them a regular grid
/// of about 6.6 m.
fn grid(length: Mm, walls: &[Mm]) -> Vec<Mm> {
    let mut lines = vec![0, length];
    lines.extend(walls);
    lines.sort_unstable();
    let mut out = Vec::new();
    for pair in lines.windows(2) {
        let &[a, b] = pair else { continue };
        let spans = ((b - a + 3300) / 6600).max(1);
        out.extend((0..spans).map(|i| (a + (b - a) * i / spans / 50 * 50).max(GRID)));
    }
    out.push(length - GRID);
    out
}

/// Lays out a building from its room list.
///
/// # Errors
/// `ab.assist.program_too_large` when the rooms do not fit in a building of a size people can
/// leave in time, also with more storeys.
pub fn building(brief: &FullBrief, rules: &Rules, rng: &mut Rng) -> Result<BuildingPlan> {
    wings::choose(brief, rules, rng, |shape, limit, turned, rng| {
        formed(brief, rules, (shape, turned), limit, rng)
    })
}

/// A building of one form that keeps to a width and depth; `turned` when its west side will be the
/// one at the street.
fn formed(
    brief: &FullBrief,
    rules: &Rules,
    (shape, turned): (Shape, bool),
    limit: Option<[Mm; 2]>,
    rng: &mut Rng,
) -> Result<BuildingPlan> {
    let asked = usize::try_from(brief.storeys).unwrap_or(1).max(1);
    let shuffle = rng.next_u64();
    for storeys in asked..=asked + MORE_STOREYS {
        let least = match storeys {
            1 => 0,
            2 | 3 => 1,
            _ => 2,
        };
        // Where the ways are too long in wings of the seed's proportions, a square is tried.
        let sets = wings::stair_sets(shape, least).into_iter();
        let tries = sets.flat_map(|places| {
            let square = (shape != Shape::Bar).then(|| (places.clone(), true));
            std::iter::once((places, false)).chain(square)
        });
        for (places, square) in tries {
            let stairs = places.len();
            let mut order = Rng::new(shuffle);
            let form = (shape, limit, square, turned);
            let plan = arrange(brief, rules, storeys, &places, form, None, &mut order);
            let Some(plan) = plan.filter(|p| wings::fits(p, limit)) else {
                continue;
            };
            let [_, two_way] = egress_rules(brief.building_type);
            let near = stairs < 2
                || (longest_way(&plan) <= rules.mm(two_way)
                    && dead_end(&plan) <= rules.mm("egress.dead_end"));
            if near && (stairs != 1 || one_stair_will_do(brief, rules, &plan)) {
                // An entrance hall at the west end stays there.
                let at_end = turned && shape == Shape::Bar;
                return Ok(if rng.flip() {
                    plan.mirrored(!at_end)
                } else {
                    plan
                });
            }
        }
    }
    Err(Error::new(codes::PROGRAM_TOO_LARGE).with_detail("storeys", i64::from(brief.storeys)))
}

fn one_stair_will_do(brief: &FullBrief, rules: &Rules, plan: &BuildingPlan) -> bool {
    let [single, _] = egress_rules(brief.building_type);
    let floor = plan.storeys.iter().skip(1).map(StoreyPlan::area).max();
    let people =
        square_meters(floor.unwrap_or(0)) / rules.num(load_rule(brief.building_type)).max(1.0);
    people <= rules.num("exit.persons_one") && longest_way(plan) <= rules.mm(single)
}

/// The stair and the elevators of a building with so many storeys and stairs.
fn core_of(
    brief: &FullBrief,
    rules: &Rules,
    program: &Program,
    (storeys, stairs): (usize, usize),
    compact: bool,
) -> Option<Core> {
    let count = f64::from(u32::try_from(storeys).unwrap_or(1));
    let elevators = i64::from(
        count >= rules.num("elevator.min_storeys")
            // The storeys of a building for the public can be reached without steps.
            || storeys > 1,
    ) + i64::from(count >= 6.0 && brief.gross_area > 5000.0);
    let stair = program.stair.max(rules.mm("stair.min_width.public"));
    // Between the two storeys of a small building the corridor is the landing of the stair.
    let open = compact && storeys == 2 && is_small(brief) && !brief.protected_stairs;
    let landing = if open { 0 } else { stair };
    let mut core = (storeys > 1).then(|| Core {
        open,
        ..Core::new(brief, rules, stair, landing, elevators)
    });
    if let (Some(core), true, 2..) = (&mut core, compact, stairs) {
        // The stairs at the ends stand clear of the outer walls, which are thicker.
        core.stair.cell_width += 450;
    }
    core
}

fn arrange(
    brief: &FullBrief,
    rules: &Rules,
    storeys: usize,
    places: &[usize],
    (shape, limit, square, turned): (Shape, Option<[Mm; 2]>, bool, bool),
    compact: Option<Compact>,
    rng: &mut Rng,
) -> Option<BuildingPlan> {
    let program = program(brief.building_type);
    let core = core_of(
        brief,
        rules,
        program,
        (storeys, places.len()),
        compact.is_some(),
    );
    let shallow = shallow(brief, program, storeys);
    let deep = |c: &Core| (c.lobby + c.stair.cell_depth).max(shallow);
    let core = core.map(|c| c.guarded(brief, rules, storeys, (deep(&c), true)));
    let band = core.as_ref().map_or(shallow, deep);
    let width = program
        .corridor
        .max(rules.mm(corridor_rule(brief.building_type)));
    let [front, band] = match compact {
        Some(compact) => compact.rows(program, core.as_ref(), width)?,
        None => [band, band],
    };
    // As wide as the toilets.
    let instead = if compact.is_some() {
        [3700, 1900]
    } else {
        [4600, 2600]
    };
    let mut frame = Frame {
        front,
        compact,
        turned: turned && shape == Shape::Bar,
        at_end: false,
        toilets: toilets(brief, compact.is_some()),
        instead: [
            Bay::fixed(Use::GuestRoom, brief.text("Guest room", "Oda"), instead[0]),
            Bay::fixed(
                Use::Storage,
                brief.text("Linen room", "Kat ofisi"),
                instead[1],
            ),
        ],
        program,
        core,
        band,
        corridor: width + PARTY,
    };
    frame.settle(brief, places.len());
    let bays = share_out(brief, &frame, storeys);
    // The length the area asks for, and no less than the fullest storey needs.
    let floor = mm(brief.gross_area) * 1000 / Mm::try_from(storeys).unwrap_or(1);
    let need = bays
        .iter()
        .map(|list| list.iter().map(|b| b.want).sum::<Mm>())
        .max()
        .unwrap_or(0);
    let turn = rng.flip();
    let filled = |ground: Layout| {
        // The special rooms that fill a row are there once.
        let mut special = BTreeSet::new();
        let rows: Option<Vec<_>> = bays
            .iter()
            .enumerate()
            .map(|(k, list)| rows(brief, &frame, &ground, list, k == 0, turn, &mut special))
            .collect();
        let mut rows = rows?;
        number(&mut rows);
        Some(assemble(brief, &frame, &ground, &rows))
    };
    if let Some(compact) = compact {
        let one = Mm::try_from(places.len()).unwrap_or(0);
        return (compact.length >= frame.fixed(one))
            .then(|| filled(frame.bar(compact.length, one)))
            .flatten();
    }
    if shape != Shape::Bar {
        let height = mm(brief.storey_height) * Mm::try_from(storeys).unwrap_or(1);
        let court = wings::court_width(rules, height);
        // About as deep as wide.
        let ratio = 70 + 10 * Mm::try_from(rng.below(7)).unwrap_or(0);
        let ratio = if square { 100 } else { ratio };
        let sizes = Sizes {
            floor,
            need,
            court,
            ratio,
            limit,
        };
        return frame.layouts(brief, shape, places, &sizes).find_map(filled);
    }
    let stairs = Mm::try_from(places.len()).unwrap_or(0);
    let [single, two_way] = egress_rules(brief.building_type);
    let way = rules.mm(if stairs == 1 { single } else { two_way });
    // From the far corner of a room halfway between the stairs, or between the exits at the ends.
    let longest = (stairs - 1).max(1) * (2 * way - 2 * band - 6000);
    let longest = longest.clamp(24_000, 84_000);
    let start = round_up(
        (floor / frame.depth()).max((need + frame.fixed(stairs)) / 2),
        300,
    );
    (0..60)
        .map(|i| start + 300 * i)
        .take_while(|length| *length <= longest)
        .find_map(|length| filled(frame.bar(length, stairs)))
}

/// What the size of a building with wings follows from.
struct Sizes {
    /// The area of a storey.
    floor: Mm,
    /// The widths of the rooms of the fullest storey, one after the other.
    need: Mm,
    court: Mm,
    /// The depth in percent of the width.
    ratio: Mm,
    limit: Option<[Mm; 2]>,
}

impl Frame {
    /// Buildings of a form, larger and larger: first with rooms on both sides of the corridors,
    /// or only on the outer side when the storey is too small for that.
    fn layouts<'a>(
        &'a self,
        brief: &'a FullBrief,
        shape: Shape,
        places: &'a [usize],
        sizes: &'a Sizes,
    ) -> impl Iterator<Item = Layout> + 'a {
        let deep = Section {
            outer: self.band,
            corridor: self.corridor,
            inner: self.band,
        };
        let slim = Section {
            // The wall at the court is thicker than one between rooms.
            corridor: self.corridor + EXTERIOR - PARTY / 2,
            inner: 0,
            ..deep
        };
        let area = |s: &Section| {
            let size = s.least(shape, sizes.court);
            let rects = s.wings(shape, size);
            let court = rects.court.map_or(0, |c| c.area());
            size[0] * size[1] - court - s.open(shape, size)
        };
        let sections = if shape != Shape::T && area(&deep) > sizes.floor * 11 / 10 {
            [slim, deep]
        } else {
            [deep, slim]
        };
        let sections = sections
            .into_iter()
            .filter(move |s| shape != Shape::T || s.inner > 0);
        sections.flat_map(move |section| {
            let [w, d] = section.least(shape, sizes.court);
            let width = section.width(shape, sizes.floor, sizes.ratio);
            let start = [
                round_up(width, 300),
                round_up(width * sizes.ratio / 100, 300),
            ];
            // Every way to share the growth out over the two directions, up to the limit.
            (0..160).filter_map(move |i| {
                let mut size = [
                    (start[0] + 300 * ((i + 1) / 2)).max(round_up(w, 300)),
                    (start[1] + 300 * (i / 2)).max(round_up(d, 300)),
                ];
                if let Some(limit) = sizes.limit {
                    let over = [0, 1].map(|k| (size[k] - limit[k] / 100 * 100).max(0));
                    size = [size[0] - over[0] + over[1], size[1] - over[1] + over[0]];
                    if size[0] < w || size[1] < d || size[0] > limit[0] || size[1] > limit[1] {
                        return None;
                    }
                }
                let ground = self.winged(brief, &section.wings(shape, size), shape, places)?;
                let free: Mm = ground.free.iter().map(|(_, length)| length).sum();
                (free * 10 >= sizes.need * 9).then_some(ground)
            })
        })
    }
}

/// Rooms of a kind that a building gets.
struct Entry {
    use_: Use,
    name: String,
    storey: StoreyWish,
    count: usize,
    /// The area of one, m².
    area: f64,
}

/// The rooms the brief names. One without a name is called as the list of the type calls it.
fn wishes(brief: &FullBrief) -> Vec<Entry> {
    let lines = program(brief.building_type).lines;
    let entry = |wish: &RoomWish| {
        let same = |l: &&Line| match &wish.name {
            Some(name) => is_called(l, name),
            None => l.use_ == wish.use_,
        };
        let line = lines.iter().find(same);
        // A room that is usual elsewhere has its name from there.
        let mut elsewhere = PROGRAMS.iter().flat_map(|p| p.lines);
        let named = line.or_else(|| elsewhere.find(|l| l.use_ == wish.use_));
        let usual = named.map_or(brief.text("Room", "Mahal"), |l| {
            brief.text(l.name.0, l.name.1)
        });
        Entry {
            use_: wish.use_,
            name: wish.name.clone().unwrap_or_else(|| usual.to_owned()),
            storey: match (wish.storey, line) {
                (Any, Some(l)) if l.storey != Upper => l.storey,
                (storey, _) => storey,
            },
            count: usize::try_from(wish.count.unwrap_or(1)).unwrap_or(1),
            area: wish.area.unwrap_or_else(|| {
                if wish.name.as_deref().is_some_and(has_servers) {
                    return SERVERS;
                }
                let like = lines.iter().find(|l| l.use_ == wish.use_);
                line.or(like).map_or(20.0, |l| l.area)
            }),
        }
    };
    brief.rooms.iter().map(entry).collect()
}

/// The rooms of a brief for `people`: open offices without an area have a desk for everybody who
/// works there, in as many rooms of the usual size as that takes when no number is given.
#[must_use]
pub fn with_desks(kind: BuildingType, rooms: &[RoomWish], people: u32) -> Vec<RoomWish> {
    let open = |w: &RoomWish| w.use_ == Use::OpenOffice && w.area.is_none();
    let given = desks_in(rooms.iter().filter(|w| !open(w)));
    let count = rooms.iter().filter(|w| open(w));
    let count: u32 = count.map(|w| w.count.unwrap_or(1)).sum();
    let all = f64::from(people) - given;
    let mut rooms = rooms.to_vec();
    if kind != BuildingType::Office || count == 0 || all <= 0.0 {
        return rooms;
    }
    // A little more than they need, as a room of a list has no other to make up for it.
    let one = all * 1.3 * DESK / f64::from(count);
    let usual = OFFICE.lines.iter().find(|l| l.use_ == Use::OpenOffice);
    let usual = usual.map_or(one, |l| l.area);
    for wish in rooms.iter_mut().filter(|w| open(w)) {
        let parts = match wish.count {
            None => whole((one / usual).ceil()),
            Some(_) => 1,
        };
        wish.area = Some((one / whole_number(parts)).clamp(12.0, 600.0));
        if parts > 1 {
            wish.count = u32::try_from(parts).ok();
        }
    }
    rooms
}

/// How many desks the open offices of a list with their areas have.
fn desks_in<'a>(rooms: impl Iterator<Item = &'a RoomWish>) -> f64 {
    rooms
        .filter(|w| w.use_ == Use::OpenOffice)
        .map(|w| w.area.unwrap_or(0.0) * f64::from(w.count.unwrap_or(1)) / DESK)
        .sum()
}

fn is_called(line: &Line, name: &str) -> bool {
    let name = name.trim().to_lowercase();
    [line.name.0, line.name.1]
        .iter()
        .any(|n| n.to_lowercase() == name)
}

/// Whether a wish stands for a usual room: one of that name, or of a kind there is one of.
fn takes_the_place(wish: &Entry, line: &Line) -> bool {
    let once = matches!(
        wish.use_,
        Use::Lobby | Use::MultiPurpose | Use::Library | Use::Waiting | Use::OpenOffice
    );
    let kitchen = wish.use_ == Use::Kitchen && line.name.0.to_lowercase().contains("kitchen");
    is_called(line, &wish.name) || kitchen || (once && wish.use_ == line.use_)
}

/// Whether the rooms of an office follow from the people who work in it.
fn is_staffed(brief: &FullBrief) -> bool {
    let rows = !brief.only_these_rooms && brief.main_rooms == 0;
    brief.building_type == BuildingType::Office && brief.occupants > 0 && rows
}

/// How many of a usual room an office for `people` has, and the area of one: the work rooms get
/// what the others leave, which stay in proportion to the people. `None` is as usual.
fn staffed(line: &Line, people: f64, most: f64) -> Option<(usize, f64)> {
    // In a compact building the entrance hall has the reception, and one kitchenette is enough.
    let compact = most < f64::MAX;
    match line.name.0 {
        "Reception" if compact => Some((0, line.area)),
        "Office" if compact && people < 30.0 => Some((0, line.area)),
        "Office" => Some((whole(people / 12.0), line.area.min(most))),
        "Meeting room" => {
            let all = people.clamp(14.0, 400.0);
            let one = line.area.min(most * 1.3);
            let count = whole((all / one).ceil());
            Some((count, (all / whole_number(count)).max(12.0)))
        }
        "Archive" => Some((1, (people * 0.3).clamp(9.0, line.area))),
        _ => None,
    }
}

/// Whether a room is for servers, which need no more than a few racks do.
fn has_servers(name: &str) -> bool {
    let name = name.to_lowercase();
    ["server", "sunucu"].iter().any(|w| name.contains(w))
}

/// The desks of an office with the furniture it gets.
#[must_use]
pub fn desks(plan: &Plan) -> u32 {
    let storeys = plan.buildings.iter().flat_map(|b| &b.storeys);
    let count = storeys.map(|s| {
        let pieces = crate::furniture::pieces(s);
        let desks = pieces.iter().filter(|p| p.family == "desk");
        desks
            .filter(|p| {
                let work = |c: &&crate::plan::Cell| matches!(c.use_, Use::Office | Use::OpenOffice);
                s.cells
                    .iter()
                    .filter(work)
                    .any(|c| c.rect.contains(p.rect.center()))
            })
            .count()
    });
    u32::try_from(count.sum::<usize>()).unwrap_or(u32::MAX)
}

/// The room list of a building with `rooms` m² of rooms: the usual one with the wishes in the
/// place of what they name, or the wishes alone. Toilets have their own place. No usual room is
/// larger than `most` m².
fn room_list(brief: &FullBrief, rooms: f64, most: f64, storeys: usize) -> Vec<Entry> {
    let wishes = wishes(brief);
    let kind = brief.building_type;
    let small = is_small(brief);
    let halls = if small {
        (rooms / 1800.0).sqrt().clamp(0.25, 1.0)
    } else {
        hall_size(rooms)
    };
    let mut list = Vec::new();
    let people = is_staffed(brief).then(|| f64::from(brief.occupants));
    // Those who have no desk in the open offices that are asked for.
    let without = people.map(|p| p - desks_in(brief.rooms.iter()));
    let mut work = None;
    // What a small building does without: the special rooms, once they take too much of it.
    let mut fixed = 0.0;
    for l in program(kind).lines {
        let taken = |w: &Entry| takes_the_place(w, l);
        if l.use_ == Use::OpenOffice && without.is_some_and(|n| n >= 1.0) {
            work = Some(l);
            continue;
        }
        if wishes.iter().any(taken) || (brief.only_these_rooms && l.use_ != Use::Lobby) {
            continue;
        }
        // A small practice has its patients wait at the entrance, and sends out its samples.
        let practice = small && most < f64::MAX && kind == BuildingType::Clinic;
        if practice && l.use_ == Use::Laboratory && matches!(l.count, Count::Fixed(_)) {
            continue;
        }
        let once = people.is_some() && most < f64::MAX && l.use_ == Use::Kitchen;
        let storey = if once || practice && l.use_ == Use::Waiting {
            Ground
        } else {
            l.storey
        };
        let main = is_main(kind, l);
        let count = match l.count {
            _ if brief.main_rooms > 0 && main => {
                // Above the ground storey of a hotel one stands in the place of the toilets.
                let beside = match kind {
                    BuildingType::Hotel => storeys.saturating_sub(1),
                    _ => 0,
                };
                let all = usize::try_from(brief.main_rooms).unwrap_or(1);
                all.saturating_sub(beside)
            }
            Count::Fixed(n) => n,
            Count::Share(share) if small && !main && share * rooms < l.area * 0.7 => 0,
            Count::Share(share) => whole(share * rooms / l.area.min(most)),
        };
        let hall = l.area > 40.0 && matches!(l.count, Count::Fixed(_));
        let area = l.area.min(most) * if hall { halls } else { 1.0 };
        let (count, area) = people
            .and_then(|people| staffed(l, people, most))
            .unwrap_or((count, area));
        if small && !main && matches!(l.count, Count::Fixed(_)) {
            if l.use_ != Use::Lobby && fixed + area > 0.4 * rooms {
                continue;
            }
            fixed += area;
        }
        list.push(Entry {
            use_: l.use_,
            name: brief.text(l.name.0, l.name.1).to_owned(),
            storey,
            count,
            area,
        });
    }
    list.extend(wishes.into_iter().filter(|w| w.use_ != Use::Wc));
    if let (Some(people), Some(l)) = (without, work) {
        let some = brief.rooms.iter().any(|w| w.use_ == Use::OpenOffice);
        let times = |e: &Entry| if e.storey == All { storeys } else { 1 } * e.count;
        let used: f64 = list.iter().map(|e| e.area * whole_number(times(e))).sum();
        let least = people * DESK;
        // Beside open offices that are asked for only what is missing, with a little to spare.
        let (all, count) = if some {
            let all = (1.3 * least).max(12.0);
            (all, whole((all / l.area).ceil()))
        } else {
            let all = (rooms - used).max(least);
            (all, whole(all / l.area).max(storeys))
        };
        list.push(Entry {
            use_: l.use_,
            name: brief.text(l.name.0, l.name.1).to_owned(),
            storey: l.storey,
            count,
            area: all / whole_number(count),
        });
    }
    list
}

/// The least depth of the rows. Small rooms in a deep row would be corridors themselves.
fn shallow(brief: &FullBrief, program: &Program, storeys: usize) -> Mm {
    if !is_small(brief) {
        return program.band;
    }
    let rooms = brief.gross_area * program.efficiency;
    let list = room_list(brief, rooms, f64::MAX, storeys);
    let count: usize = list.iter().map(|e| e.count).sum();
    let sum: f64 = list.iter().map(|e| e.area * whole_number(e.count)).sum();
    let side = mm((sum / whole_number(count.max(1))).sqrt() * 1.1) + EXTERIOR;
    round_up(side, 100).clamp(4500, program.band)
}

/// Whether the usual special rooms would take most of the area that was asked for.
fn is_small(brief: &FullBrief) -> bool {
    brief.only_these_rooms || (brief.area_asked && brief.gross_area < SMALL)
}

/// The gross area, m², of a building with these rooms alone.
#[must_use]
pub fn area_of(kind: BuildingType, rooms: &[RoomWish], storeys: u32) -> f64 {
    let sum: f64 = rooms
        .iter()
        .map(|r| {
            let times = if r.storey == All { storeys } else { 1 };
            r.area.unwrap_or(20.0) * f64::from(r.count.unwrap_or(1)) * f64::from(times)
        })
        .sum();
    (sum + 12.0) / program(kind).efficiency
}

/// The rooms of every storey, without the toilets.
fn share_out(brief: &FullBrief, frame: &Frame, storeys: usize) -> Vec<Vec<Bay>> {
    let rooms = brief.gross_area * frame.program.efficiency;
    // No usual room takes more than a third of a row in a compact building.
    let most = frame
        .compact
        .map_or(f64::MAX, |c| square_meters(c.length * frame.front / 3));
    let mut lists: Vec<Vec<Bay>> = vec![Vec::new(); storeys];
    let mut loose: Vec<(Bay, bool)> = Vec::new();
    for entry in room_list(brief, rooms, most, storeys) {
        for _ in 0..entry.count {
            let mut bay = frame.bay(entry.use_, &entry.name, entry.area);
            if is_staffed(brief) && bay.use_ == Use::OpenOffice {
                // The work rooms take what the row has for them.
                bay.min = bay.min.min(3000);
            }
            match entry.storey {
                StoreyWish::Ground => lists
                    .first_mut()
                    .into_iter()
                    .for_each(|l| l.push(bay.clone())),
                StoreyWish::All => lists.iter_mut().for_each(|l| l.push(bay.clone())),
                StoreyWish::Upper => loose.push((bay, storeys > 1)),
                StoreyWish::Any => loose.push((bay, false)),
            }
        }
    }
    if let (Some(first), Some(Compact { borders: 2, .. })) = (lists.first_mut(), frame.compact) {
        // Between two neighbours the ends of the corridor are no way out.
        let name = brief.text("Second entrance", "İkinci giriş");
        first.push(Bay::fixed(Use::Lobby, name, 2400));
    }
    // The widest first, where most room is left.
    loose.sort_by_key(|(b, upper)| (!upper, -b.want));
    for (bay, upper) in loose {
        let first = usize::from(upper);
        let used = |l: &Vec<Bay>| l.iter().map(|b| b.want).sum::<Mm>();
        if let Some(list) = lists.iter_mut().skip(first).min_by_key(|l| used(l)) {
            list.push(bay);
        }
    }
    lists
}

/// A number rounded to the nearest whole one, at least one.
fn whole(value: f64) -> usize {
    (1..=2000)
        .find(|n| f64::from(*n) + 0.5 > value)
        .map_or(2000, |n: u32| usize::try_from(n).unwrap_or(1))
}

/// The rooms of a storey with their widths, by the free part of a row they are in.
type Rows = Vec<Vec<(Bay, Mm)>>;

/// The rooms of a row that take what is left of its length: the work rooms where there are any,
/// and never the servers.
fn stretched(row: &[Bay], staffed: bool, length: Mm) -> Vec<Bay> {
    let work = staffed && row.iter().any(|b| b.use_ == Use::OpenOffice);
    let keeps =
        |b: &Bay| has_servers(&b.name) && row.len() > 1 || work && b.use_ != Use::OpenOffice;
    let stretch = |b: &Bay| {
        if keeps(b) {
            b.clone()
        } else {
            Bay::new(b.use_, &b.name, b.want, b.min, (b.want * 2).max(length))
        }
    };
    row.iter().map(stretch).collect()
}

/// Puts the rooms of a storey in its rows and makes them fill the rows; `None` when they do not
/// fit.
fn rows(
    brief: &FullBrief,
    f: &Frame,
    g: &Layout,
    list: &[Bay],
    ground: bool,
    turn: bool,
    special: &mut BTreeSet<&'static str>,
) -> Option<Rows> {
    let staffed = is_staffed(brief);
    let mut left: Vec<Mm> = g.free.iter().map(|(_, length)| *length).collect();
    let mut rows: Vec<Vec<Bay>> = vec![Vec::new(); left.len()];
    let mut order: Vec<&Bay> = list.iter().collect();
    // The entrance hall first, so that it is at the street; then the widest.
    order.sort_by_key(|b| (b.use_ != Use::Lobby, -b.want));
    for bay in order {
        let entrance = |b: &Bay| b.use_ == Use::Lobby;
        let pick = if entrance(bay) && !rows.first().is_some_and(|r| r.iter().any(entrance)) {
            0
        } else {
            (0..left.len())
                .filter(|i| left.get(*i).is_some_and(|l| *l >= bay.min))
                .max_by_key(|i| left.get(*i))?
        };
        rows.get_mut(pick)?.push(bay.clone());
        *left.get_mut(pick)? -= if f.at_end || staffed && bay.use_ == Use::OpenOffice {
            bay.min
        } else {
            bay.want
        };
    }
    let spare = if is_small(brief) || staffed {
        &[]
    } else {
        *f.program.spare.get(usize::from(!ground))?
    };
    // More of the main rooms, when their number is open.
    let more = f.program.lines.iter().find(|l| {
        let there = l.storey != Upper || !ground || g.shape != Shape::Bar;
        let open = brief.main_rooms == 0 && !brief.only_these_rooms;
        let kind = if staffed {
            l.use_ == Use::OpenOffice
        } else {
            is_main(brief.building_type, l)
        };
        open && there && kind
    });
    let mut out: Rows = vec![Vec::new(); rows.len()];
    for ((row, &(_, length)), done) in rows.iter_mut().zip(&g.free).zip(&mut out) {
        if length == 0 {
            continue;
        }
        let most = |row: &[Bay]| row.iter().map(|b| b.max).sum::<Mm>();
        let least = |row: &[Bay]| row.iter().map(|b| b.min).sum::<Mm>();
        let widths = loop {
            if let Some(widths) = fill(row, length) {
                break widths;
            }
            let open = length - most(row);
            let next = spare.iter().find(|(_, name, _)| !special.contains(name));
            let next = next.map(|(use_, en, tr)| {
                let want = open.clamp(2800, 9000);
                (*en, Bay::new(*use_, brief.text(en, tr), want, 2600, 9600))
            });
            let next = next.or_else(|| {
                let l = more?;
                let name = brief.text(l.name.0, l.name.1);
                let bay = if staffed && open < 4000 {
                    let name = brief.text("Office", "Ofis");
                    Bay::new(Use::Office, name, open.clamp(2600, 4000), 2600, 4800)
                } else if staffed {
                    Bay::new(l.use_, name, open.clamp(2800, 9000), 2600, 9600)
                } else {
                    f.bay(l.use_, name, l.area)
                };
                Some((l.name.0, bay))
            });
            // The many rows of a building with wings take the same rooms again.
            let next = next.or_else(|| {
                let (use_, en, tr) = spare.iter().cycle().nth(special.len() + row.len())?;
                let want = open.clamp(2800, 9000);
                let bay = Bay::new(*use_, brief.text(en, tr), want, 2600, 9600);
                (g.shape != Shape::Bar).then_some((*en, bay))
            });
            let fits = |b: &Bay| open > 0 && least(row) + b.min <= length;
            let Some((name, bay)) = next.filter(|(_, b)| fits(b)) else {
                // No room for one more, or none that is of use: the rooms take what is left.
                break fill(&stretched(row, staffed, length), length)?;
            };
            special.insert(name);
            row.push(bay);
        };
        let mut named: Vec<(Bay, Mm)> = row.iter().cloned().zip(widths).collect();
        // Rooms of a kind side by side.
        named.sort_by(|a, b| (a.0.use_, &a.0.name).cmp(&(b.0.use_, &b.0.name)));
        if turn {
            named.reverse();
        }
        if let Some(at) = named.iter().position(|(b, _)| b.use_ == Use::Lobby) {
            let lobby = named.remove(at);
            let mut x = 0;
            let middle = if f.turned { 0 } else { (length - lobby.1) / 2 };
            let at = named.iter().take_while(|(_, w)| {
                x += w;
                x - w / 2 < middle
            });
            let at = at.count();
            named.insert(at, lobby);
        }
        *done = named;
    }
    Some(out)
}

/// Numbers the rooms that have a name in common, from the ground storey up and from west to east.
fn number(rows: &mut [Rows]) {
    let mut all: BTreeMap<String, usize> = BTreeMap::new();
    let bays = |rows: &mut [Rows], each: &mut dyn FnMut(&mut Bay)| {
        let list = rows.iter_mut().flatten().flatten();
        list.for_each(|(bay, _)| each(bay));
    };
    bays(rows, &mut |bay| {
        *all.entry(bay.name.clone()).or_default() += 1
    });
    let mut next: BTreeMap<String, usize> = BTreeMap::new();
    bays(rows, &mut |bay| {
        let plain = matches!(bay.use_, Use::GuestRoom | Use::Office | Use::Archive);
        if !plain && all.get(&bay.name).is_some_and(|n| *n > 1) {
            let n = next.entry(bay.name.clone()).or_default();
            *n += 1;
            bay.name = names::numbered(&bay.name, *n);
        }
    });
}

fn assemble(brief: &FullBrief, f: &Frame, g: &Layout, rows: &[Rows]) -> BuildingPlan {
    let height = mm(brief.storey_height);
    let storeys: Vec<StoreyPlan> = rows
        .iter()
        .enumerate()
        .map(|(k, rows)| {
            let mut s = StoreyPlan {
                name: names::storey(brief, k),
                elevation: height * Mm::try_from(k).unwrap_or(0),
                height,
                ..StoreyPlan::default()
            };
            storey(brief, f, g, rows, k, &mut s);
            s
        })
        .collect();
    let count = storeys.len();
    let core = f.core.iter();
    let stairs = core.flat_map(|core| {
        std::iter::once(&g.core)
            .chain(&g.stairs)
            .flat_map(|axes| core.stairs(count, axes, f.band))
    });
    let riser = f.core.and_then(|c| c.riser(&g.core)).into_iter();
    let shafts = riser.chain(crate::core::air(&storeys)).collect();
    BuildingPlan {
        name: brief.name.clone(),
        origin: [0, 0],
        turn: 0,
        footprint: Rect::new(0, 0, g.size[0], g.size[1]),
        stairs: stairs.collect(),
        storeys,
        elevators: f.core.map_or_else(Vec::new, |c| c.elevators(&g.core)),
        shafts,
        roof: brief.roof,
        shape: g.shape,
        court: g.court,
        blind: Vec::new(),
        grid_x: g.grid[0].clone(),
        grid_y: g.grid[1].clone(),
    }
}

fn storey(brief: &FullBrief, f: &Frame, g: &Layout, rows: &Rows, k: usize, s: &mut StoreyPlan) {
    let corridor = corridors(brief, s, &g.corridors);
    if k == 0 {
        for (i, side) in &g.exits {
            s.outer_door(corridor + i, *side, 1500, DoorKind::Double, At::Middle);
        }
    }
    let hotel = brief.building_type == BuildingType::Hotel;
    let put = |s: &mut StoreyPlan, axes: &Axes, bay: &Bay, width: Mm| {
        let from = g.corridor_at(axes, corridor);
        let front = g.shape == Shape::Bar && axes.facade == Side::South;
        let depth = if front { f.front } else { f.band };
        if hotel && bay.use_ == Use::GuestRoom {
            guest_room(brief, s, bay, (axes, width, depth), from);
        } else {
            // Without wings the exits are nearer, and only the longest halls need it.
            let two = g.shape != Shape::Bar || width >= 2 * LONG_HALL;
            room(s, bay, (axes, width, depth), from, two);
        }
        axes.moved(width)
    };
    for (row, (axes, _)) in rows.iter().zip(&g.free) {
        let mut axes = *axes;
        for (bay, width) in row {
            axes = put(s, &axes, bay, *width);
        }
    }
    if let Some(core) = f.core {
        core.cells(brief, s, g.corridor_at(&g.core, corridor), &g.core, f.band);
        for axes in &g.stairs {
            let from = g.corridor_at(axes, corridor);
            core.plain().cells(brief, s, from, axes, f.band);
        }
    }
    // In the dark corner of a winged hotel no guest room can stand in the place of the toilets.
    let service = Bay::fixed(Use::Storage, brief.text("Store", "Depo"), f.instead[0].want);
    let swapped = [service, f.instead[1].clone()];
    let beside = match (hotel && k > 0, g.unlit) {
        (true, false) => &f.instead[..],
        (true, true) => &swapped,
        _ => &f.toilets,
    };
    let mut axes = g.toilets;
    for bay in beside {
        axes = put(s, &axes, bay, bay.want);
    }
    for (axes, bays) in &g.dark {
        let mut axes = *axes;
        for bay in bays {
            axes = put(s, &axes, bay, bay.want);
        }
    }
    if k == 0 {
        wings::court_door(s, g.court);
    }
    if f.turned {
        // The entrance hall is at the end of the corridor, toward the street.
        let hall = s.cells.iter().position(|c| c.use_ == Use::Lobby);
        let doors = s.doors.iter_mut();
        for door in doors.filter(|d| d.to.is_none() && Some(d.from) == hall) {
            door.side = Some(Side::West);
        }
    }
    s.number_rooms(100 * u32::try_from(k + 1).unwrap_or(1) + 1);
}

/// Adds the corridors as one room; the index of the first one.
pub(crate) fn corridors(brief: &FullBrief, s: &mut StoreyPlan, rects: &[Rect]) -> usize {
    let first = s.cells.len();
    for rect in rects {
        let room = (s.cells.len() > first).then(|| s.room_of(first));
        let name = brief.text("Corridor", "Koridor");
        s.add(*rect, Use::Corridor, name, None, room);
    }
    first
}

impl Layout {
    /// The corridor cell that a row runs along.
    fn corridor_at(&self, axes: &Axes, first: usize) -> usize {
        first + wings::corridor_at(&self.corridors, axes)
    }
}

/// The place of a room: the axes from its own start, its width and the depth of the row.
type Place<'a> = (&'a Axes, Mm, Mm);

/// One room with its door to the corridor; `two` when a long hall gets two of them.
fn room(
    s: &mut StoreyPlan,
    bay: &Bay,
    (axes, width, depth): Place<'_>,
    corridor: usize,
    two: bool,
) {
    let rect = axes.rect([0, width], [0, depth]);
    let cell = s.add(rect, bay.use_, &bay.name, None, None);
    let area = square_meters(rect.area());
    if bay.use_ == Use::Lobby {
        // Open to the corridor, and the main entrance.
        let opening = 3000.min(width - 600);
        s.door(corridor, cell, opening, DoorKind::Opening, At::Middle);
        if s.elevation == 0 {
            let leaves = 1800.min(width - 900);
            s.outer_door(cell, axes.facade, leaves, DoorKind::Double, At::Middle);
        }
    } else if bay.use_ == Use::Waiting && area < LARGE {
        s.door(corridor, cell, 1800, DoorKind::Opening, At::Middle);
    } else if two && width >= LONG_HALL {
        // Two ways out of a long hall.
        s.door(corridor, cell, 1500, DoorKind::Double, At::Low);
        s.door(corridor, cell, 1500, DoorKind::Double, At::High);
    } else if area >= LARGE && bay.use_ != Use::Classroom {
        s.door(corridor, cell, 1500, DoorKind::Double, At::Middle);
    } else {
        let width = if matches!(bay.use_, Use::Storage | Use::Archive | Use::Wc) {
            900
        } else {
            1000
        };
        s.door(corridor, cell, width, DoorKind::Single, At::Low);
    }
}

/// A guest room with its bathroom beside the way in.
fn guest_room(
    brief: &FullBrief,
    s: &mut StoreyPlan,
    bay: &Bay,
    (axes, width, depth): Place<'_>,
    corridor: usize,
) {
    let cell = s.add(
        axes.rect([0, width], [BATH[1], depth]),
        bay.use_,
        &bay.name,
        None,
        None,
    );
    let room = Some(s.room_of(cell));
    let way = s.add(
        axes.rect([BATH[0], width], [0, BATH[1]]),
        bay.use_,
        &bay.name,
        None,
        room,
    );
    let bath = s.add(
        axes.rect([0, BATH[0]], [0, BATH[1]]),
        Use::Bath,
        brief.text("Bathroom", "Banyo"),
        None,
        None,
    );
    s.door(corridor, way, 1000, DoorKind::Single, At::Middle);
    s.door(way, bath, 800, DoorKind::Single, At::Middle);
}
