//! Buildings designed from a room list: offices, schools, health centres, public buildings,
//! hotels and student residences. Every storey has a corridor with a row of rooms on both sides;
//! the stairs, the elevators and the toilets are in the north row at the same place on every
//! storey, and the entrance hall is in the middle of the south row.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::{Error, Result};

use crate::brief::{BuildingType, FullBrief, StoreyWish};
use crate::check::{corridor_rule, egress_rules, load_rule, longest_way};
use crate::core::Core;
use crate::error::codes;
use crate::geom::{Mm, Rect, Rng, Side, mm, round_up, square_meters};
use crate::names;
use crate::plan::{BuildingPlan, DoorKind, Plan, StoreyPlan, Use};
use crate::rules::Rules;
use crate::spine::{Bay, fill};
use crate::walls::{At, EXTERIOR, PARTY};

/// Grid lines run in the inner leaf of the outer walls.
const GRID: Mm = 250;
/// The most storeys added when the rooms do not fit in the storeys asked for.
const MORE_STOREYS: usize = 4;
/// The bathroom of a guest room, along and across the corridor.
const BATH: [Mm; 2] = [1950, 2400];
/// The area from which a room gets a door with two leaves.
const LARGE: f64 = 60.0;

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
fn toilets(brief: &FullBrief) -> Vec<Bay> {
    let t = |en, tr| brief.text(en, tr);
    let mut bays = vec![
        Bay::fixed(Use::Wc, t("WC women", "WC kadın"), 2600),
        Bay::fixed(Use::Wc, t("WC men", "WC erkek"), 2600),
        Bay::fixed(Use::Wc, t("Accessible WC", "Engelli WC"), 2000),
    ];
    if brief.building_type == BuildingType::Dormitory {
        bays.push(Bay::fixed(Use::Bath, t("Showers", "Duşlar"), 3300));
    }
    bays
}

/// The frame every storey has.
struct Frame {
    program: &'static Program,
    core: Option<Core>,
    /// How many stairs there are: near the middle, at both ends, or at both ends and in the
    /// middle.
    stairs: Mm,
    toilets: Vec<Bay>,
    /// What a storey of guest rooms has in their place.
    instead: [Bay; 2],
    length: Mm,
    /// The edges of the corridor and the north facade.
    y: [Mm; 3],
}

impl Frame {
    fn core_width(&self) -> Mm {
        self.core.map_or(0, |c| c.width())
    }

    fn second_width(&self) -> Mm {
        match self.core {
            Some(core) if self.stairs > 1 => core.stair.cell_width,
            _ => 0,
        }
    }

    /// A room of about this area in a row.
    fn bay(&self, use_: Use, name: &str, area: f64) -> Bay {
        // The clear depth of a row, and the walls beside a room.
        let clear = self.y[0] - EXTERIOR - PARTY / 2;
        let least = if use_ == Use::GuestRoom { 3700 } else { 2400 };
        let want = round_up(mm(area) * 1000 / clear + 150, 100).max(least);
        Bay::new(use_, name, want, (want * 9 / 10).max(least), want * 14 / 10)
    }

    /// Where the stair in the middle of three begins.
    fn middle(&self) -> Option<Mm> {
        let x = (self.length - self.second_width()) / 2 / 100 * 100;
        (self.stairs == 3).then_some(x)
    }

    /// Where the stairs after the first begin.
    fn others(&self) -> Vec<Mm> {
        let end = (self.stairs > 1).then_some(self.length - self.second_width());
        self.middle().into_iter().chain(end).collect()
    }

    fn fixed(&self) -> Mm {
        let toilets: Mm = self.toilets.iter().map(|b| b.want).sum();
        self.core_width() + (self.stairs - 1).max(0) * self.second_width() + toilets
    }

    /// Where the core begins: at the west end when there are two stairs, else near the middle.
    fn core_x(&self) -> Mm {
        if self.stairs != 1 {
            0
        } else {
            (self.length - self.fixed()) / 2 / 300 * 300
        }
    }

    /// The parts of the rows that are free for rooms, as start and end: south, north-west,
    /// north-east.
    fn parts(&self) -> [(Mm, Mm); 3] {
        let core = self.core_x();
        let end = core + self.fixed() - (self.stairs - 1).max(0) * self.second_width();
        if let Some(middle) = self.middle() {
            let past = middle + self.second_width();
            return [
                (0, self.length),
                (end, middle),
                (past, self.length - self.second_width()),
            ];
        }
        [
            (0, self.length),
            (0, core),
            (end, self.length - self.second_width()),
        ]
    }
}

/// Lays out a building from its room list.
///
/// # Errors
/// `ab.assist.program_too_large` when the rooms do not fit in a building of a length people can
/// leave in time, also with more storeys.
pub fn building(brief: &FullBrief, rules: &Rules, rng: &mut Rng) -> Result<BuildingPlan> {
    let asked = usize::try_from(brief.storeys).unwrap_or(1).max(1);
    let shuffle = rng.next_u64();
    for storeys in asked..=asked + MORE_STOREYS {
        let stairs = match storeys {
            1 => 0..=0,
            2 | 3 => 1..=3,
            _ => 2..=3,
        };
        for stairs in stairs {
            let Some(plan) = arrange(brief, rules, storeys, stairs, &mut Rng::new(shuffle)) else {
                continue;
            };
            let [_, two_way] = egress_rules(brief.building_type);
            let near = stairs < 2 || longest_way(&plan) <= rules.mm(two_way);
            if near && (stairs != 1 || one_stair_will_do(brief, rules, &plan)) {
                return Ok(if rng.flip() {
                    plan.mirrored(true)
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

fn arrange(
    brief: &FullBrief,
    rules: &Rules,
    storeys: usize,
    stairs: Mm,
    rng: &mut Rng,
) -> Option<BuildingPlan> {
    let program = program(brief.building_type);
    let count = f64::from(u32::try_from(storeys).unwrap_or(1));
    let elevators = i64::from(
        count >= rules.num("elevator.min_storeys")
            // The storeys of a building for the public can be reached without steps.
            || storeys > 1,
    ) + i64::from(count >= 6.0 && brief.gross_area > 5000.0);
    let stair = program.stair.max(rules.mm("stair.min_width.public"));
    let core = (storeys > 1).then(|| Core::new(brief, rules, stair, 900, elevators));
    let band = core.map_or(0, |c| c.stair.cell_depth).max(program.band);
    let width = program
        .corridor
        .max(rules.mm(corridor_rule(brief.building_type)));
    let depth = 2 * band + width + PARTY;
    let mut frame = Frame {
        toilets: toilets(brief),
        instead: [
            Bay::fixed(Use::GuestRoom, brief.text("Guest room", "Oda"), 4600),
            Bay::fixed(Use::Storage, brief.text("Linen room", "Kat ofisi"), 2600),
        ],
        program,
        core,
        stairs,
        length: 0,
        y: [band, band + width + PARTY, depth],
    };
    let bays = share_out(brief, &frame, storeys);
    // The length the area asks for, and no less than the fullest storey needs.
    let floor = mm(brief.gross_area) * 1000 / Mm::try_from(storeys).unwrap_or(1);
    let need = bays
        .iter()
        .map(|list| list.iter().map(|b| b.want).sum::<Mm>())
        .max()
        .unwrap_or(0);
    let [single, two_way] = egress_rules(brief.building_type);
    let way = rules.mm(if stairs == 1 { single } else { two_way });
    // From the far corner of a room halfway between the stairs, or between the exits at the ends.
    let longest = (stairs - 1).max(1) * (2 * way - 2 * band - 6000);
    let longest = longest.clamp(24_000, 84_000);
    frame.length = round_up((floor / depth).max((need + frame.fixed()) / 2), 300);
    let turn = rng.flip();
    for _ in 0..60 {
        if frame.length > longest {
            return None;
        }
        // The special rooms that fill a row are there once.
        let mut special = BTreeSet::new();
        let rows: Option<Vec<_>> = bays
            .iter()
            .enumerate()
            .map(|(k, list)| rows(brief, &frame, list, k == 0, turn, &mut special))
            .collect();
        if let Some(mut rows) = rows {
            number(&mut rows);
            return Some(assemble(brief, &frame, &rows));
        }
        frame.length += 300;
    }
    None
}

/// The rooms of every storey, without the toilets.
fn share_out(brief: &FullBrief, frame: &Frame, storeys: usize) -> Vec<Vec<Bay>> {
    let program = frame.program;
    let rooms = brief.gross_area * program.efficiency;
    let mut lists: Vec<Vec<Bay>> = vec![Vec::new(); storeys];
    let mut loose: Vec<(Bay, bool)> = Vec::new();
    let wishes = brief.rooms.iter().map(|wish| {
        let name = wish.name.clone();
        let name = name.unwrap_or_else(|| brief.text("Room", "Mahal").to_owned());
        let count = usize::try_from(wish.count.unwrap_or(1)).unwrap_or(1);
        (
            wish.use_,
            name,
            wish.storey,
            count,
            wish.area.unwrap_or(20.0),
        )
    });
    let lines = program.lines.iter().map(|l| {
        let shared = |share: f64| whole(share * rooms / l.area);
        let count = match l.count {
            _ if brief.main_rooms > 0 && is_main(brief.building_type, l) => {
                // Above the ground storey of a hotel one stands in the place of the toilets.
                let beside = match brief.building_type {
                    BuildingType::Hotel => storeys.saturating_sub(1),
                    _ => 0,
                };
                let all = usize::try_from(brief.main_rooms).unwrap_or(1);
                all.saturating_sub(beside)
            }
            Count::Fixed(n) => n,
            Count::Share(share) => shared(share),
        };
        let name = brief.text(l.name.0, l.name.1).to_owned();
        let hall = l.area > 40.0 && matches!(l.count, Count::Fixed(_));
        let area = l.area * if hall { hall_size(rooms) } else { 1.0 };
        (l.use_, name, l.storey, count, area)
    });
    for (use_, name, storey, count, area) in lines.chain(wishes) {
        for _ in 0..count {
            let bay = frame.bay(use_, &name, area);
            match storey {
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

type Rows = [Vec<(Bay, Mm)>; 3];

/// Puts the rooms of a storey in its rows and makes them fill the rows; `None` when they do not
/// fit.
fn rows(
    brief: &FullBrief,
    f: &Frame,
    list: &[Bay],
    ground: bool,
    turn: bool,
    special: &mut BTreeSet<&'static str>,
) -> Option<Rows> {
    let parts = f.parts();
    let mut rows: [Vec<Bay>; 3] = Default::default();
    let mut left = parts.map(|(a, b)| b - a);
    let mut order: Vec<&Bay> = list.iter().collect();
    // The entrance hall first, so that it is in the south row; then the widest.
    order.sort_by_key(|b| (b.use_ != Use::Lobby, -b.want));
    for bay in order {
        let pick = if bay.use_ == Use::Lobby {
            0
        } else {
            (0..3)
                .filter(|i| left.get(*i).is_some_and(|l| *l >= bay.min))
                .max_by_key(|i| left.get(*i))?
        };
        rows.get_mut(pick)?.push(bay.clone());
        *left.get_mut(pick)? -= bay.want;
    }
    let spare = f.program.spare.get(usize::from(!ground))?;
    // More of the main rooms, when their number is open.
    let more = f.program.lines.iter().find(|l| {
        let there = l.storey != Upper || !ground;
        brief.main_rooms == 0 && there && is_main(brief.building_type, l)
    });
    let mut out: Rows = Default::default();
    for ((row, (a, b)), done) in rows.iter_mut().zip(parts).zip(&mut out) {
        let length = b - a;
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
                Some((
                    l.name.0,
                    f.bay(l.use_, brief.text(l.name.0, l.name.1), l.area),
                ))
            });
            let fits = |b: &Bay| open > 0 && least(row) + b.min <= length;
            let Some((name, bay)) = next.filter(|(_, b)| fits(b)) else {
                // No room for one more, or none that is of use: the rooms take what is left.
                let bays: Vec<Bay> = row
                    .iter()
                    .map(|b| Bay::new(b.use_, &b.name, b.want, b.min, (b.want * 2).max(length)))
                    .collect();
                break fill(&bays, length)?;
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
            let middle = (length - lobby.1) / 2;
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

fn assemble(brief: &FullBrief, f: &Frame, rows: &[Rows]) -> BuildingPlan {
    let height = mm(brief.storey_height);
    let [ya, yb, depth] = f.y;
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
            storey(brief, f, rows, k, &mut s);
            s
        })
        .collect();
    let count = storeys.len();
    let core_x = f.core_x();
    let mut stairs = Vec::new();
    if let Some(core) = f.core {
        stairs.extend(core.stairs(count, core_x, [yb, depth]));
        for x in f.others() {
            stairs.extend(core.stairs(count, x, [yb, depth]));
        }
    }
    // A regular grid of about 6.6 m.
    let spans = ((f.length + 3300) / 6600).max(1);
    let grid_x = (0..=spans)
        .map(|i| (f.length * i / spans / 50 * 50).clamp(GRID, f.length - GRID))
        .collect();
    BuildingPlan {
        name: brief.name.clone(),
        origin: [0, 0],
        footprint: Rect::new(0, 0, f.length, depth),
        storeys,
        stairs,
        elevators: f.core.map_or_else(Vec::new, |c| c.elevators(core_x, yb)),
        shafts: f
            .core
            .and_then(|c| c.riser(core_x, yb))
            .into_iter()
            .collect(),
        roof: brief.roof,
        blind: Vec::new(),
        grid_x,
        grid_y: vec![GRID, ya, yb, depth - GRID],
    }
}

fn storey(brief: &FullBrief, f: &Frame, rows: &Rows, k: usize, s: &mut StoreyPlan) {
    let t = |en, tr| brief.text(en, tr);
    let [ya, yb, depth] = f.y;
    let corridor = s.add(
        Rect::new(0, ya, f.length, yb),
        Use::Corridor,
        t("Corridor", "Koridor"),
        None,
        None,
    );
    if k == 0 {
        s.outer_door(corridor, Side::West, 1500, DoorKind::Double, At::Middle);
        s.outer_door(corridor, Side::East, 1500, DoorKind::Double, At::Middle);
    }
    for ((row, (start, _)), north) in rows.iter().zip(f.parts()).zip([false, true, true]) {
        let y = if north { [yb, depth] } else { [0, ya] };
        let mut x = start;
        for (bay, width) in row {
            let [x0, x1] = [x, x + width];
            if bay.use_ == Use::GuestRoom && brief.building_type == BuildingType::Hotel {
                guest_room(
                    brief,
                    s,
                    bay,
                    Rect::new(x0, y[0], x1, y[1]),
                    north,
                    corridor,
                );
            } else {
                room(s, bay, [x0, x1], y, north, corridor);
            }
            x += width;
        }
    }
    let core_x = f.core_x();
    if let Some(core) = f.core {
        core.cells(brief, s, corridor, core_x, [yb, depth]);
        for x in f.others() {
            let stair = Core {
                elevators: 0,
                ..core
            };
            stair.cells(brief, s, corridor, x, [yb, depth]);
        }
    }
    let mut x = core_x + f.core_width();
    let hotel = brief.building_type == BuildingType::Hotel;
    let beside = if hotel && k > 0 {
        &f.instead[..]
    } else {
        &f.toilets
    };
    for bay in beside {
        let r = Rect::new(x, yb, x + bay.want, depth);
        if hotel && bay.use_ == Use::GuestRoom {
            guest_room(brief, s, bay, r, true, corridor);
        } else {
            room(s, bay, [r.x0, r.x1], [yb, depth], true, corridor);
        }
        x += bay.want;
    }
    s.number_rooms(100 * u32::try_from(k + 1).unwrap_or(1) + 1);
}

/// One room with its door to the corridor.
fn room(
    s: &mut StoreyPlan,
    bay: &Bay,
    [x0, x1]: [Mm; 2],
    [y0, y1]: [Mm; 2],
    north: bool,
    corridor: usize,
) {
    let cell = s.add(Rect::new(x0, y0, x1, y1), bay.use_, &bay.name, None, None);
    let area = square_meters(s.cells.get(cell).map_or(0, |c| c.rect.area()));
    if bay.use_ == Use::Lobby {
        // Open to the corridor, and the main entrance.
        s.door(corridor, cell, 3000, DoorKind::Opening, At::Middle);
        if s.elevation == 0 {
            let side = if north { Side::North } else { Side::South };
            s.outer_door(cell, side, 1800, DoorKind::Double, At::Middle);
        }
    } else if bay.use_ == Use::Waiting && area < LARGE {
        s.door(corridor, cell, 1800, DoorKind::Opening, At::Middle);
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
    r: Rect,
    north: bool,
    corridor: usize,
) {
    let split = if north {
        r.y0 + BATH[1]
    } else {
        r.y1 - BATH[1]
    };
    let (back, front) = if north {
        ([r.y0, split], [split, r.y1])
    } else {
        ([split, r.y1], [r.y0, split])
    };
    let cell = s.add(
        Rect::new(r.x0, front[0], r.x1, front[1]),
        bay.use_,
        &bay.name,
        None,
        None,
    );
    let room = Some(s.room_of(cell));
    let way = s.add(
        Rect::new(r.x0 + BATH[0], back[0], r.x1, back[1]),
        bay.use_,
        &bay.name,
        None,
        room,
    );
    let bath = s.add(
        Rect::new(r.x0, back[0], r.x0 + BATH[0], back[1]),
        Use::Bath,
        brief.text("Bathroom", "Banyo"),
        None,
        None,
    );
    s.door(corridor, way, 1000, DoorKind::Single, At::Middle);
    s.door(way, bath, 800, DoorKind::Single, At::Middle);
}
