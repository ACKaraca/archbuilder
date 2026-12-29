//! A house from a list of rooms. A hall runs through the house with a row of rooms at each side;
//! the stair is at one end of it, in the same place on every storey, and the main room can take
//! the whole other end. So every room is reached from the hall and has a facade. The bathroom and
//! the dressing room of a bedroom are cut out of its own bay and are reached from it only.

use crate::brief::{Brief, FullBrief, RoomWish, Shape, StoreyWish};
use crate::furniture::is_accessible;
use crate::geom::{Mm, Rect, Side, mm, round_up, square_meters};
use crate::names;
use crate::plan::{BuildingPlan, Cell, DoorKind, StoreyPlan, Use};
use crate::plot::Lot;
use crate::rules::Rules;
use crate::spine::{Bay, fill};
use crate::stairs::{self, StairFit};
use crate::walls::{self, At, EXTERIOR, PARTITION};

/// The width of the hall between two light walls.
const HALL: Mm = 1400;
/// The same where a wheelchair turns.
const WIDE_HALL: Mm = 1600;
/// What the hall is wider for where it has an outer wall, without a row of rooms at the street.
const AT_STREET: Mm = 250;
/// The width of the entrance, and with the toilet and the cloakroom beside it.
const ENTRANCE: Mm = 1800;
const ENTRANCE_AND_WC: Mm = 3300;
/// The depth of that toilet.
const WC_DEPTH: Mm = 2100;
/// The stair begins this far from the outer face of the end wall.
const SKEW: Mm = 300;
/// The least of a wall that a door takes, with the walls beside it.
const DOOR: Mm = 1150;
/// The width of the strip with the bathroom of a bedroom, and of a dressing room alone.
const SUITE: Mm = 2200;
const DRESSING: Mm = 1800;
/// The depth of the way into a bedroom beside its bathroom, and of a dressing room there.
const WAY_IN: Mm = 1300;
const DRESSING_DEPTH: Mm = 1700;
/// Where the walls of a row take their part of its depth, and of the width of a room.
const WALLS: Mm = EXTERIOR + PARTITION / 2;
/// The depths of the rows that are tried.
const DEPTHS: [Mm; 5] = [3300, 3700, 4100, 4500, 5000];
/// The most rooms of a storey that are shared out over the rows.
const MOST: usize = 11;
/// Grid lines run in the inner leaf of the outer walls.
const GRID: Mm = 250;
/// A room is as large as asked when it has this part of the area.
const NEARLY: f64 = 0.85;

/// A room that is not placed yet.
#[derive(Debug, Clone)]
struct Room {
    use_: Use,
    name: String,
    /// The clear area in square meters.
    area: f64,
    /// Whether the brief gives the area.
    asked: bool,
    /// The least and the largest width of its bay.
    least: Mm,
    most: Mm,
    side: Option<Side>,
    /// A kitchen that is open to the main room.
    open: bool,
    bath: Option<String>,
    dressing: Option<String>,
}

impl Room {
    fn new(use_: Use, name: &str, main: bool) -> Self {
        let (area, least, most) = match use_ {
            Use::Living if main => (28.0, 3900, 9500),
            Use::Living | Use::MultiPurpose => (17.0, 3300, 6500),
            Use::Kitchen => (11.0, 2400, 4600),
            Use::Bedroom | Use::GuestRoom if main => (15.0, 3200, 5800),
            Use::Bedroom | Use::GuestRoom => (12.0, 2950, 5000),
            Use::Bath => (5.5, 2000, 3000),
            Use::Wc => (2.5, 1300, 1700),
            Use::Storage | Use::Technical | Use::Archive => (5.0, 1500, 3400),
            _ => (9.5, 2500, 4800),
        };
        Self {
            use_,
            name: name.to_owned(),
            area,
            asked: false,
            least,
            most,
            side: None,
            open: false,
            bath: None,
            dressing: None,
        }
    }

    /// Whether it is where all wash; a sauna is not.
    fn washes(&self) -> bool {
        self.use_ == Use::Bath && !says(&self.name, &["sauna", "hamam", "steam", "buhar"])
    }

    fn sleeps(&self) -> bool {
        sleeps(self.use_)
    }

    /// The part of the bay that the rooms of the bedroom take.
    fn strip(&self) -> Mm {
        match (&self.bath, &self.dressing) {
            (Some(_), _) => SUITE,
            (None, Some(_)) => DRESSING,
            _ => 0,
        }
    }

    /// The bay of the room in a row of a depth.
    fn bay(&self, depth: Mm) -> Bay {
        let clear = (depth - WALLS).max(1000);
        let mut want = mm(self.area) * 1000 / clear + PARTITION;
        // The way in beside the bathroom is a part of the room.
        if self.bath.is_some() && self.dressing.is_none() {
            want -= (SUITE - PARTITION) * WAY_IN / clear;
        }
        let want = round_up(want, 50);
        let (mut least, mut most) = (self.least, self.most);
        if self.asked {
            least = least.max(want * 9 / 10).min(want.max(least));
            most = most.min((want * 5 / 4).max(least));
        }
        let strip = self.strip();
        Bay::new(
            self.use_,
            &self.name,
            want + strip,
            least + strip,
            most + strip,
        )
    }
}

/// Whether a name has one of the words.
fn says(name: &str, words: &[&str]) -> bool {
    let name = name.to_lowercase();
    words.iter().any(|w| name.contains(w))
}

/// Whether a name is that of the main bedroom.
fn is_main(name: &str) -> bool {
    says(name, &["main", "master", "ebeveyn", "parents"]) && !says(name, &["grandparents"])
}

/// Whether the bedroom `name` is the one that a room is said to belong to.
fn is_of(name: &str, of: &str) -> bool {
    let (name, of) = (name.trim().to_lowercase(), of.trim().to_lowercase());
    !of.is_empty() && (name == of || name.contains(&of) || is_main(&name) && is_main(&of))
}

/// The name of the bedroom a room belongs to. A dressing room or a "master bathroom" without one
/// belongs to the main bedroom.
fn owner(wish: &RoomWish) -> Option<&str> {
    let words: &[&str] = match wish.use_ {
        Use::Storage => &["dressing", "walk-in", "giyinme"],
        Use::Bath => &["master", "ebeveyn", "parents", "en suite", "ensuite"],
        _ => &[],
    };
    let implied = wish.name.as_deref().is_some_and(|name| says(name, words));
    wish.of.as_deref().or(implied.then_some("main bedroom"))
}

/// The rooms of a brief by storey.
#[derive(Debug, Clone)]
struct Program {
    storeys: Vec<Vec<Room>>,
    /// Whether there is a toilet at the entrance, and its name.
    wc: Option<String>,
    wheelchair: bool,
}

/// The name of a room without a name of its own.
fn usual(brief: &FullBrief, use_: Use) -> String {
    let (en, tr) = match use_ {
        Use::Living => ("Family room", "Aile odası"),
        Use::Kitchen => ("Kitchen", "Mutfak"),
        Use::Bedroom => ("Bedroom", "Yatak odası"),
        Use::GuestRoom => ("Guest room", "Misafir odası"),
        Use::Bath => ("Bathroom", "Banyo"),
        Use::Wc => ("WC", "WC"),
        Use::Office => ("Study", "Çalışma odası"),
        Use::Storage => ("Storage", "Depo"),
        _ => ("Room", "Oda"),
    };
    brief.text(en, tr).to_owned()
}

/// How many bedrooms the rooms of a brief have, with those it only counts.
#[must_use]
pub fn bedrooms(asked: &Brief) -> usize {
    let listed: u32 = asked
        .rooms
        .iter()
        .filter(|w| matches!(w.use_, Use::Bedroom | Use::GuestRoom))
        .map(|w| w.count.unwrap_or(1))
        .sum();
    let listed = listed.max(asked.bedrooms.unwrap_or(0));
    let open = asked.only_these_rooms != Some(true) && listed == 0;
    usize::try_from(if open { 3 } else { listed }).unwrap_or(3)
}

/// The rooms of a brief while they are read.
struct Listing<'a> {
    asked: &'a Brief,
    brief: &'a FullBrief,
    /// How many storeys the house has.
    count: usize,
    rooms: Vec<(Room, StoreyWish)>,
    /// The rooms that belong to a bedroom, and whether it is a bathroom.
    attached: Vec<(&'a RoomWish, bool)>,
    beds: usize,
    wc: Option<String>,
    wheelchair: bool,
}

impl<'a> Listing<'a> {
    fn t(&self, en: &'static str, tr: &'static str) -> &'static str {
        self.brief.text(en, tr)
    }

    /// The main bedroom is the one that is called so, or that has rooms of its own.
    fn chief(&self, wish: &RoomWish) -> bool {
        let name = wish.name.as_deref().unwrap_or("").to_lowercase();
        let of = |o: &RoomWish| o.of.as_ref().is_some_and(|of| of.to_lowercase() == name);
        matches!(wish.use_, Use::Bedroom | Use::GuestRoom)
            && !name.is_empty()
            && (is_main(&name) || self.asked.rooms.iter().any(of))
    }

    fn bedroom(&self, n: usize) -> String {
        if n == 0 {
            self.t("Main bedroom", "Ebeveyn yatak odası").to_owned()
        } else {
            names::numbered(self.t("Bedroom", "Yatak odası"), n + 1)
        }
    }

    fn has(&self, of: impl Fn(&Room) -> bool) -> bool {
        self.rooms.iter().any(|(r, _)| of(r))
    }

    fn read(&mut self, wish: &'a RoomWish) {
        let own = wish.name.as_deref().unwrap_or("");
        let accessible = is_accessible(own);
        self.wheelchair |= accessible;
        let n = usize::try_from(wish.count.unwrap_or(1)).unwrap_or(1);
        if owner(wish).is_some() {
            let bath = matches!(wish.use_, Use::Bath | Use::Wc);
            self.attached.extend((0..n).map(|_| (wish, bath)));
            return;
        }
        if wish.use_ == Use::Wc && self.wc.is_none() && wish.storey != StoreyWish::Upper {
            self.wc = Some(wish.name.clone().unwrap_or_else(|| "WC".to_owned()));
            if n == 1 {
                return;
            }
        }
        let guest = says(own, &["guest", "misafir", "konuk"]);
        let chief = self.chief(wish);
        let sleeps = matches!(wish.use_, Use::Bedroom | Use::GuestRoom);
        for i in 0..n {
            let main = match wish.use_ {
                Use::Living => !self.has(|r| r.use_ == Use::Living),
                _ => sleeps && (self.beds == 0 || chief) && !guest,
            };
            let name = match &wish.name {
                Some(name) if n > 1 => names::numbered(name, i + 1),
                Some(name) => name.clone(),
                None => match wish.use_ {
                    Use::Living if main => self.t("Living room", "Salon").to_owned(),
                    Use::Bedroom => self.bedroom(self.beds),
                    use_ => usual(self.brief, use_),
                },
            };
            let mut room = Room::new(wish.use_, &name, main);
            if sleeps && !guest && !chief {
                self.beds += 1;
            }
            if let Some(area) = wish.area {
                room.area = area;
                room.asked = true;
                room.most = room.most.max(mm(area) * 1000 / 3300);
            }
            if accessible {
                room.least = room.least.max(2600);
                room.area = room.area.max(7.0);
                room.most = room.most.max(3600);
            }
            room.side = wish.side;
            room.open = wish.use_ == Use::Kitchen && says(&name, &["open", "açık", "amerikan"]);
            let storey = match wish.storey {
                StoreyWish::Any if guest && self.count > 1 => StoreyWish::Ground,
                storey => storey,
            };
            self.rooms.push((room, storey));
        }
    }

    /// Adds what every house has, and the bedrooms that are only counted.
    fn complete(&mut self) {
        if !self.brief.only_these_rooms {
            for (use_, en, tr) in [
                (Use::Living, "Living room", "Salon"),
                (Use::Kitchen, "Kitchen", "Mutfak"),
            ] {
                if !self.has(|r| r.use_ == use_) {
                    let room = Room::new(use_, self.t(en, tr), true);
                    self.rooms.push((room, StoreyWish::Any));
                }
            }
        }
        let sleeping = self.rooms.iter().filter(|r| r.0.sleeps()).count();
        for _ in sleeping..bedrooms(self.asked) {
            let room = Room::new(Use::Bedroom, &self.bedroom(self.beds), self.beds == 0);
            self.rooms.push((room, StoreyWish::Any));
            self.beds += 1;
        }
    }

    /// Of two bathrooms for all, the second one is better at the main bedroom.
    fn second_bath(&mut self) -> Option<()> {
        let free = |(_, r): &(usize, &(Room, StoreyWish))| r.0.washes() && r.1 == StoreyWish::Any;
        let second = self.rooms.iter().enumerate().filter(free).nth(1);
        let Some((second, _)) = second.filter(|_| self.attached.is_empty() && self.beds > 1) else {
            return Some(());
        };
        let (bath, _) = self.rooms.remove(second);
        let own = |w: &RoomWish| w.name.as_ref() == Some(&bath.name);
        let name = if self.asked.rooms.iter().any(own) {
            bath.name
        } else {
            self.t("En suite", "E. banyosu").to_owned()
        };
        let main = self.rooms.iter_mut().find(|r| r.0.sleeps())?;
        main.0.bath = Some(name);
        Some(())
    }

    /// Gives the bedrooms the rooms that belong to them.
    fn attach(&mut self) -> Option<()> {
        for (wish, bath) in std::mem::take(&mut self.attached) {
            let of = owner(wish).unwrap_or("");
            let usual = if bath {
                self.t("En suite", "E. banyosu")
            } else {
                self.t("Dressing room", "Giyinme odası")
            };
            // The bedroom of that name, else the main one, else the first.
            let find = |fits: &dyn Fn(&str) -> bool| {
                let mut rooms = self.rooms.iter();
                rooms.position(|(r, _)| r.sleeps() && fits(&r.name))
            };
            let at = find(&|name| name.to_lowercase() == of.trim().to_lowercase())
                .or_else(|| find(&|name| is_of(name, of)))
                .or_else(|| find(&is_main))
                .or_else(|| find(&|_| true))?;
            let (room, _) = self.rooms.get_mut(at)?;
            let place = if bath {
                &mut room.bath
            } else {
                &mut room.dressing
            };
            if place.is_some() {
                return None;
            }
            *place = Some(wish.name.clone().unwrap_or_else(|| usual.to_owned()));
        }
        Some(())
    }
}

impl Program {
    fn of(asked: &Brief, brief: &FullBrief, count: usize) -> Option<Self> {
        let mut all = Listing {
            asked,
            brief,
            count,
            rooms: Vec::new(),
            attached: Vec::new(),
            beds: 0,
            wc: None,
            wheelchair: false,
        };
        all.beds = usize::from(asked.rooms.iter().any(|w| all.chief(w)));
        for wish in &asked.rooms {
            all.read(wish);
        }
        all.complete();
        all.second_bath()?;
        all.attach()?;
        let shared = all.has(|r| r.sleeps() && r.bath.is_none());
        if (shared || !all.has(|r| r.bath.is_some())) && !all.has(Room::washes) {
            let room = Room::new(Use::Bath, all.t("Bathroom", "Banyo"), false);
            all.rooms.push((room, StoreyWish::Any));
        }
        if count > 1 && all.wc.is_none() && !ground_bath(&all.rooms) {
            all.wc = Some("WC".to_owned());
        }
        Some(Self {
            storeys: share(all.rooms, count),
            wc: all.wc,
            wheelchair: all.wheelchair,
        })
    }
}

fn ground_bath(rooms: &[(Room, StoreyWish)]) -> bool {
    let wet = |r: &Room| r.washes() || r.use_ == Use::Wc;
    rooms
        .iter()
        .any(|(r, s)| wet(r) && *s == StoreyWish::Ground)
}

/// The rooms of each storey: what the brief says, the day below and the night above, and what
/// may be anywhere where there is most place.
fn share(rooms: Vec<(Room, StoreyWish)>, count: usize) -> Vec<Vec<Room>> {
    let mut out: Vec<Vec<Room>> = vec![Vec::new(); count];
    let sum = |list: &Vec<Room>| -> Mm { list.iter().map(|r| r.bay(4100).want).sum() };
    let mut open = Vec::new();
    for (room, storey) in rooms {
        let day = room.use_ == Use::Kitchen
            || room.use_ == Use::Living && !out.iter().flatten().any(|r| r.use_ == Use::Living);
        match storey {
            StoreyWish::All => out.iter_mut().for_each(|l| l.push(room.clone())),
            _ if count == 1 || storey == StoreyWish::Ground || day && storey == StoreyWish::Any => {
                out.iter_mut().take(1).for_each(|l| l.push(room.clone()));
            }
            _ => open.push((room, storey)),
        }
    }
    // Bedrooms first, then the bathrooms where they are, and the rest where place is left.
    let night = |r: &Room| (!r.sleeps(), !r.washes());
    open.sort_by_key(|(r, storey)| (night(r), *storey == StoreyWish::Any));
    for (room, storey) in open {
        let above = storey == StoreyWish::Upper || room.sleeps() || room.washes();
        let lacks_bath = |l: &Vec<Room>| {
            let beds = l.iter().filter(|r| r.sleeps() && r.bath.is_none()).count();
            beds > 0 && !l.iter().any(Room::washes)
        };
        let bath = room.washes();
        let list = out
            .iter_mut()
            .skip(usize::from(above))
            .min_by_key(|l| (bath && !lacks_bath(l), sum(l)));
        if let Some(list) = list {
            list.push(room);
        }
    }
    out
}

/// A house whose rooms have their places.
#[derive(Debug, Clone)]
pub struct Sketch {
    /// How far it is from what is wished for.
    pub cost: Mm,
    program: Program,
    /// Whether the hall runs away from the street, so that its end is the entrance.
    away: bool,
    /// Whether it is mirrored along the hall's sides or ends to meet a wished side.
    flip: bool,
    length: Mm,
    depths: [Mm; 2],
    hall: Mm,
    /// The part of the length the main room takes at the end; 0 when it is in a row.
    end: Mm,
    /// The row of the stair: 0 is the one toward the street or, with the entrance at the end of
    /// the hall, the south one.
    stair: usize,
    fit: StairFit,
    /// The rooms of the two rows by storey, from the stair on.
    rows: Vec<[Vec<Place>; 2]>,
    borders: usize,
}

#[derive(Debug, Clone)]
enum Place {
    Stair,
    Entrance,
    Room(usize),
}

impl Sketch {
    /// The area of a storey in square millimetres.
    #[must_use]
    pub fn area(&self) -> Mm {
        self.length * (self.depths[0] + self.hall + self.depths[1])
    }

    /// The houses for the rooms of a brief, the best first. `side` gives the side of a plan with
    /// its street to the south for one of the site.
    #[must_use]
    pub fn all(asked: &Brief, brief: &FullBrief, rules: &Rules, lot: &Lot) -> Vec<Self> {
        let count = usize::try_from(brief.storeys).unwrap_or(1).max(1);
        let Some(program) = Program::of(asked, brief, count) else {
            return Vec::new();
        };
        if program.storeys.iter().any(|l| l.len() > MOST) {
            return Vec::new();
        }
        let flight = rules.mm("stair.min_width.dwelling").max(1000);
        let riser = rules.mm("stair.max_riser.no_elevator").max(150);
        let tread = rules.mm("stair.min_tread").max(270);
        let fit = stairs::fit(mm(brief.storey_height), flight, tread, riser, 0, false);
        let hall = if program.wheelchair { WIDE_HALL } else { HALL };
        let mut out = Vec::new();
        for away in [false, true] {
            // The rows stand against the neighbours then.
            if away && lot.borders > 0 {
                continue;
            }
            let mut program = program.clone();
            let mut inside = program.clone();
            if let Some(ground) = inside.storeys.first_mut() {
                let wc = inside.wc.take();
                ground.extend(wc.map(|name| Room::new(Use::Wc, &name, false)));
            }
            // The entrance leads into the hall then, and has no toilet beside it.
            if away {
                program = inside.clone();
            }
            let (most, deep) = if away {
                (lot.depth, lot.width)
            } else {
                (lot.width, lot.depth)
            };
            for a in std::iter::once(0).chain(DEPTHS) {
                // Where hardly any depth is left, a row as deep as can be.
                let rest = deep - hall - AT_STREET;
                let rest = (a == 0 && rest < 5000).then_some(rest);
                for b in DEPTHS.into_iter().chain(rest) {
                    // A shallow house has its hall at the street and one row behind it.
                    let (program, hall) = if a == 0 {
                        (&inside, hall + AT_STREET)
                    } else {
                        (&program, hall)
                    };
                    let uneven = if a == 0 { away } else { (a - b).abs() > 900 };
                    if uneven || a + b + hall > deep {
                        continue;
                    }
                    for at_end in [false, true] {
                        for stair in [0, 1] {
                            let base = Self {
                                cost: 0,
                                program: program.clone(),
                                away,
                                flip: false,
                                length: 0,
                                depths: [a, b],
                                hall,
                                end: Mm::from(at_end),
                                stair,
                                fit,
                                rows: Vec::new(),
                                borders: lot.borders,
                            };
                            out.extend(base.sized(brief, most, lot.borders > 1 && lot.given));
                        }
                    }
                }
            }
        }
        out.sort_by_key(|s| s.cost);
        out
    }

    /// The side a wished side of the site is in the drawing of this house.
    fn local(&self, brief: &FullBrief, side: Side) -> Side {
        let mut side = brief.toward_street(side);
        if self.away {
            side = side.turned();
        }
        // Mirrored along the street: the ends of the hall, or its rows.
        let along = if self.away {
            !side.vertical()
        } else {
            side.vertical()
        };
        if self.flip && along {
            side.opposite()
        } else {
            side
        }
    }

    /// The house in a few lengths up to `most`; `exact` when it goes from border to border.
    fn sized(self, brief: &FullBrief, most: Mm, exact: bool) -> Vec<Self> {
        let count = self.program.storeys.len();
        if count > 1
            && self
                .depths
                .get(self.stair)
                .is_none_or(|d| *d < self.fit.cell_depth)
        {
            return Vec::new();
        }
        let ground = self.program.storeys.first();
        let main = ground
            .and_then(|l| l.iter().find(|r| r.use_ == Use::Living))
            .cloned();
        let deep = self.depths[0] + self.hall + self.depths[1];
        let mut at_end = 0;
        if self.end > 0 {
            let Some(main) = &main else { return Vec::new() };
            let area = mm(main.area) * 1000;
            at_end = round_up(area / (deep - 2 * EXTERIOR) + WALLS, 100).clamp(3900, 6500);
        }
        let rows = if self.shallow() { 1 } else { 2 };
        let mean = (self.depths[0] + self.depths[1]) / rows;
        let needs = (0..count).map(|k| {
            let rooms = self.program.storeys.get(k).into_iter().flatten();
            let mut sum: Mm = rooms
                .filter(|r| {
                    !(k == 0 && at_end > 0 && Some(&r.name) == main.as_ref().map(|m| &m.name))
                })
                .map(|r| r.bay(mean).want)
                .sum();
            sum += if count > 1 {
                self.fit.cell_width + SKEW
            } else {
                0
            };
            if k == 0 {
                sum += rows * at_end
                    + if self.away || rows == 1 {
                        0
                    } else {
                        self.entrance()
                    };
            }
            sum / rows
        });
        let need = round_up(needs.max().unwrap_or(0), 100);
        let mut lengths: Vec<Mm> = if exact {
            vec![most]
        } else {
            [94, 100, 107, 116]
                .iter()
                .map(|p| need * p / 10_000 * 100)
                .collect()
        };
        lengths.push(most / 100 * 100);
        lengths.retain(|l| (6000..=most).contains(l) && *l <= need * 13 / 10);
        lengths.dedup();
        let mut out = Vec::new();
        for length in lengths {
            for flip in [false, true] {
                let mut sketch = Self {
                    length,
                    flip,
                    end: at_end,
                    ..self.clone()
                };
                if sketch.arranged(brief).is_some() {
                    out.push(sketch);
                }
            }
        }
        out
    }

    /// Whether there is no row of rooms at the street.
    fn shallow(&self) -> bool {
        self.depths[0] == 0
    }

    fn entrance(&self) -> Mm {
        if self.program.wc.is_some() {
            ENTRANCE_AND_WC
        } else {
            ENTRANCE
        }
    }

    /// Finds the best rows of every storey.
    fn arranged(&mut self, brief: &FullBrief) -> Option<()> {
        let count = self.program.storeys.len();
        let mut cost = 0;
        let mut rows = Vec::new();
        for k in 0..count {
            let (best, places) = self.storey(brief, k)?;
            cost += best;
            rows.push(places);
        }
        self.rows = rows;
        let deep = self.depths[0] + self.hall + self.depths[1];
        // Long houses have long halls; a house as deep as wide has short walls.
        cost += (self.length * 100 / deep - 130).max(0) / 2;
        cost += if self.shallow() {
            // Rooms at both sides of a hall are better where there is place for them.
            60 * Mm::try_from(count).unwrap_or(1)
        } else {
            (self.depths[0] - self.depths[1]).abs() / 100
        };
        cost += (self.length - self.end - 6000).max(0) / 150;
        self.cost = cost / Mm::try_from(count).unwrap_or(1);
        Some(())
    }

    /// The bays of a row and the length they have to fill.
    fn bays(&self, k: usize, row: usize, places: &[Place]) -> Option<Vec<Bay>> {
        let depth = *self.depths.get(row)?;
        let rooms = self.program.storeys.get(k)?;
        let last = places.len().saturating_sub(1);
        places
            .iter()
            .enumerate()
            .map(|(at, p)| {
                Some(match p {
                    Place::Stair => Bay::fixed(Use::Stair, "", self.fit.cell_width + SKEW),
                    Place::Entrance => Bay::fixed(Use::Hall, "", self.entrance()),
                    Place::Room(i) => {
                        let room = rooms.get(*i)?;
                        let mut bay = room.bay(depth);
                        if self.shallow() {
                            // All rooms of a storey share one facade.
                            let least = match bay.use_ {
                                Use::Living => 3500,
                                // The outer wall takes a part of the last one.
                                Use::Bedroom | Use::GuestRoom if at == last => 2950,
                                Use::Bedroom | Use::GuestRoom => 2650,
                                Use::Kitchen => 2250,
                                Use::Bath => 1700,
                                _ => bay.min,
                            };
                            bay.min = bay.min.min(least + room.strip());
                        }
                        bay
                    }
                })
            })
            .collect()
    }

    fn storey(&self, brief: &FullBrief, k: usize) -> Option<(Mm, [Vec<Place>; 2])> {
        let rooms = self.program.storeys.get(k)?;
        let is = |use_: Use| rooms.iter().position(|r| r.use_ == use_);
        let level = Level {
            rooms,
            sides: (rooms.iter())
                .map(|r| r.side.map(|s| self.local(brief, s)))
                .collect(),
            main: is(Use::Living).filter(|_| k == 0),
            kitchen: is(Use::Kitchen),
            at_end: k == 0 && self.end > 0,
            garden: (!self.away).then_some(1),
        };
        // The end with the stair and the entrance is no place for the main room.
        if level.main.and_then(|i| level.side(i)) == Some(Side::West) {
            return None;
        }
        let free: Vec<usize> = (0..rooms.len())
            .filter(|i| !(level.at_end && Some(*i) == level.main))
            .collect();
        let length = self.length - if level.at_end { self.end } else { 0 };
        let mut best: Option<(Mm, [Vec<Place>; 2])> = None;
        let all = 1_u32 << free.len();
        let least = if self.shallow() { all - 1 } else { 0 };
        for mask in least..all {
            let mut rows: [Vec<usize>; 2] = [Vec::new(), Vec::new()];
            for (bit, i) in free.iter().enumerate() {
                rows[usize::from(mask >> bit & 1 == 1)].push(*i);
            }
            let Some(cost) = level.cost(&rows) else {
                continue;
            };
            let mut row = 0;
            let places = rows.map(|list| {
                let mut places: Vec<Place> = Vec::new();
                if self.program.storeys.len() > 1 && row == self.stair {
                    places.push(Place::Stair);
                }
                if k == 0 && !self.away && !self.shallow() && row == 0 {
                    places.push(Place::Entrance);
                }
                places.extend(level.ordered(list).into_iter().map(Place::Room));
                row += 1;
                places
            });
            let Some(stretch) = self.stretch(k, &places, length) else {
                continue;
            };
            if best.as_ref().is_none_or(|b| cost + stretch < b.0) {
                best = Some((cost + stretch, places));
            }
        }
        best
    }

    /// How far the bays of the rows are from the widths their rooms want.
    fn stretch(&self, k: usize, places: &[Vec<Place>; 2], length: Mm) -> Option<Mm> {
        let mut cost = 0;
        for (row, list) in places.iter().enumerate() {
            if self.depths[row] == 0 {
                continue;
            }
            let bays = self.bays(k, row, list)?;
            for (bay, width) in bays.iter().zip(fill(&bays, length)?) {
                cost += (width - bay.want).abs() * 60 / bay.want.max(1);
            }
        }
        Some(cost)
    }
}

/// The rooms of a storey while they are shared out to the rows.
struct Level<'a> {
    rooms: &'a [Room],
    /// The wished sides in the drawing.
    sides: Vec<Option<Side>>,
    main: Option<usize>,
    kitchen: Option<usize>,
    /// Whether the main room is the end of the house.
    at_end: bool,
    /// The row at the garden, unless an end of the house is there.
    garden: Option<usize>,
}

impl Level<'_> {
    fn side(&self, i: usize) -> Option<Side> {
        self.sides.get(i).copied().flatten()
    }

    /// What is wrong with the rows; `None` when they are no plan at all.
    fn cost(&self, rows: &[Vec<usize>; 2]) -> Option<Mm> {
        let row_of = |i: usize| usize::from(rows[1].contains(&i));
        // A kitchen that is open to the main room is beside it.
        let open = |i: &usize| !self.at_end && self.rooms.get(*i).is_some_and(|r| r.open);
        let pair = self.kitchen.filter(open).zip(self.main);
        if pair.is_some_and(|(kitchen, main)| row_of(kitchen) != row_of(main)) {
            return None;
        }
        let mut cost = 0;
        for i in rows.iter().flatten() {
            let room = self.rooms.get(*i)?;
            let row = row_of(*i);
            let here = if row == 0 { Side::South } else { Side::North };
            if self.side(*i).is_some_and(|s| !s.vertical() && s != here) {
                if Some(*i) == self.main {
                    return None;
                }
                cost += 60;
            }
            // Without a wish the day is at the garden and the wet rooms at the other side.
            let away = self.garden.is_some_and(|garden| row != garden);
            if away && Some(*i) == self.main && self.side(*i).is_none() {
                cost += 15;
            }
            let wet = matches!(room.use_, Use::Bath | Use::Storage | Use::Wc);
            if wet && row == self.garden.unwrap_or(0) {
                cost += 3;
            }
        }
        Some(cost)
    }

    /// A row from the stair on: what is near the entrance, then the kitchen, the main room last.
    fn ordered(&self, mut row: Vec<usize>) -> Vec<usize> {
        let with_main = self.main.is_some_and(|m| self.at_end || row.contains(&m));
        let (last, before) = if self.at_end {
            (self.kitchen, None)
        } else {
            (self.main, self.kitchen)
        };
        row.sort_by_key(|i| {
            let room = self.rooms.get(*i);
            let rank = match room.map(|r| r.use_) {
                _ if Some(*i) == last => 9,
                _ if with_main && Some(*i) == before => 8,
                Some(Use::Wc) => 0,
                Some(Use::Bath) => 1,
                Some(Use::Storage) => 2,
                _ if self.side(*i) == Some(Side::East) => 7,
                _ => 4,
            };
            (rank, room.is_some_and(|r| r.strip() > 0))
        });
        row
    }
}

/// The parts of a bay across the row, by their distance from the hall.
struct Row {
    index: usize,
    /// The edge at the hall and the depth.
    edge: Mm,
    depth: Mm,
}

impl Row {
    fn rect(&self, u: [Mm; 2], [near, far]: [Mm; 2]) -> Rect {
        if self.index == 0 {
            Rect::new(u[0], self.edge - far, u[1], self.edge - near)
        } else {
            Rect::new(u[0], self.edge + near, u[1], self.edge + far)
        }
    }

    fn facade(&self) -> Side {
        if self.index == 0 {
            Side::South
        } else {
            Side::North
        }
    }
}

impl Sketch {
    /// Draws the house with its street to the south; `None` when a room is less than was asked.
    #[must_use]
    pub fn build(&self, brief: &FullBrief) -> Option<BuildingPlan> {
        let height = mm(brief.storey_height);
        let deep = self.depths[0] + self.hall + self.depths[1];
        let rows = [
            Row {
                index: 0,
                edge: self.depths[0],
                depth: self.depths[0],
            },
            Row {
                index: 1,
                edge: self.depths[0] + self.hall,
                depth: self.depths[1],
            },
        ];
        let mut storeys = Vec::new();
        for (k, places) in self.rows.iter().enumerate() {
            let mut s = StoreyPlan {
                name: names::storey(brief, k),
                elevation: height * Mm::try_from(k).unwrap_or(0),
                height,
                ..StoreyPlan::default()
            };
            self.draw(brief, k, places, &rows, &mut s)?;
            s.number_rooms(100 * u32::try_from(k + 1).unwrap_or(1) + 1);
            storeys.push(s);
        }
        let row = rows.get(self.stair)?;
        let cell = row.rect([SKEW, SKEW + self.fit.cell_width], [0, row.depth]);
        let foot = row.facade().opposite();
        let mut blind = vec![Side::West, Side::East];
        blind.truncate(self.borders);
        let mut plan = BuildingPlan {
            name: brief.name.clone(),
            origin: [0, 0],
            turn: 0,
            footprint: Rect::new(0, 0, self.length, deep),
            stairs: (1..storeys.len())
                .map(|k| self.fit.in_cell(k - 1, cell, foot, true))
                .collect(),
            storeys,
            elevators: Vec::new(),
            shafts: Vec::new(),
            roof: brief.roof,
            shape: Shape::Bar,
            court: None,
            blind,
            grid_x: vec![GRID, self.length - GRID],
            grid_y: if self.shallow() {
                vec![GRID, rows[1].edge, deep - GRID]
            } else {
                vec![GRID, rows[0].edge, rows[1].edge, deep - GRID]
            },
        };
        if self.away {
            plan = plan.turned();
        }
        Some(if self.flip { plan.mirrored(true) } else { plan })
    }

    /// From where to where the bays of the rows go.
    fn spans(&self, k: usize, places: &[Vec<Place>; 2], length: Mm) -> Option<[Vec<[Mm; 2]>; 2]> {
        let mut spans = [Vec::new(), Vec::new()];
        for (row, list) in places.iter().enumerate() {
            if self.depths[row] == 0 {
                continue;
            }
            let mut at = 0;
            for w in fill(&self.bays(k, row, list)?, length)? {
                spans[row].push([at, at + w]);
                at += w;
            }
        }
        Some(spans)
    }

    fn draw(
        &self,
        brief: &FullBrief,
        k: usize,
        places: &[Vec<Place>; 2],
        rows: &[Row; 2],
        s: &mut StoreyPlan,
    ) -> Option<()> {
        let unit = Some(0);
        let rooms = self.program.storeys.get(k)?;
        let deep = rows[1].edge + rows[1].depth;
        let at_end = if k == 0 { self.end } else { 0 };
        let length = self.length - at_end;
        let spans = self.spans(k, places, length)?;
        // The hall ends behind the last door; what is left of it belongs to the last room.
        let last = |row: usize| match (places[row].last(), spans[row].last()) {
            (Some(Place::Room(i)), Some([from, _])) => rooms.get(*i).map(|r| (*i, *from, r)),
            _ => None,
        };
        let door =
            [0, 1].map(|row| last(row).map_or(length, |(_, from, r)| from + r.strip() + DOOR));
        let end = if self.shallow() {
            door[1]
        } else {
            door[0].max(door[1])
        };
        let taker = [0, 1]
            .into_iter()
            .filter_map(&last)
            .filter(|(_, _, r)| r.use_.is_habitable())
            .min_by_key(|(_, _, r)| (r.use_ != Use::Living, !r.sleeps()))
            .map(|(i, ..)| i)
            .filter(|_| at_end == 0 && length - end >= 1200);
        let end = if taker.is_some() { end } else { length };
        let across = [rows[0].edge, rows[1].edge];
        let hall = s.add(
            Rect::new(0, across[0], end, across[1]),
            Use::Hall,
            brief.text("Hall", "Hol"),
            unit,
            None,
        );
        if k == 0 && self.away {
            s.outer_door(hall, Side::West, 1000, DoorKind::Single, At::Middle);
        } else if k == 0 && self.shallow() {
            let at = At::Near(self.fit.cell_width);
            s.outer_door(hall, Side::South, 1000, DoorKind::Single, at);
        }
        let mut main = None;
        let mut kitchen = None;
        if at_end > 0 {
            let room = rooms.iter().find(|r| r.use_ == Use::Living)?;
            let rect = Rect::new(length, 0, self.length, deep);
            let cell = s.add(rect, room.use_, &room.name, unit, None);
            s.door(hall, cell, 900, DoorKind::Single, At::Middle);
            main = Some((cell, room));
        }
        for (row, (list, spans)) in rows.iter().zip(places.iter().zip(&spans)) {
            for (place, u) in list.iter().zip(spans) {
                match place {
                    Place::Stair => {
                        let name = brief.text("Stair", "Merdiven");
                        let room = Some(s.room_of(hall));
                        s.add(row.rect(*u, [0, row.depth]), Use::Stair, name, unit, room);
                    }
                    Place::Entrance => self.way_in(brief, row, *u, hall, s),
                    Place::Room(i) => {
                        let room = rooms.get(*i)?;
                        let cell = place_room(brief, row, *u, room, hall, s);
                        if taker == Some(*i) {
                            let rect = Rect::new(end, across[0], length, across[1]);
                            let same = Some(s.room_of(cell));
                            s.add(rect, room.use_, &room.name, unit, same);
                        }
                        if room.use_ == Use::Living && k == 0 && main.is_none() {
                            main = Some((cell, room));
                        }
                        if room.use_ == Use::Kitchen {
                            kitchen = Some((cell, room));
                        }
                    }
                }
            }
        }
        if let (Some((main, _)), Some((kitchen, room))) = (main, kitchen) {
            let rect = |i: usize| s.cells.get(i).map(|c| c.rect);
            let wall = rect(main)?.shared_edge(&rect(kitchen)?);
            if let (true, Some((_, lo, hi))) = (room.open, wall) {
                let wide = 2400.min(hi - lo - 900);
                s.door(main, kitchen, wide, DoorKind::Opening, At::Middle);
            } else if room.open {
                return None;
            }
        }
        if let Some((cell, room)) = main {
            let side = self.garden_side(brief, s.cells.get(cell)?.rect, room)?;
            s.outer_door(cell, side, 1800, DoorKind::Sliding, At::Middle);
        }
        let kept = |r: &Room| {
            let cell = s.cells.iter().find(|c| c.name == r.name);
            !r.asked || cell.is_some_and(|c| area_of(s, c.room) >= NEARLY * r.area)
        };
        rooms.iter().all(kept).then_some(())
    }

    /// Where the main room opens to the garden: its wished side, else away from the street.
    fn garden_side(&self, brief: &FullBrief, rect: Rect, room: &Room) -> Option<Side> {
        let deep = self.depths[0] + self.hall + self.depths[1];
        let wished = room.side.map(|s| self.local(brief, s));
        let garden = if self.away { Side::East } else { Side::North };
        let outer = |side: &Side| match side {
            Side::West => false,
            Side::East => rect.x1 == self.length && self.borders < 2,
            Side::South => rect.y0 == 0,
            Side::North => rect.y1 == deep,
        };
        let sides = [Side::North, Side::South, Side::East];
        wished.into_iter().chain([garden]).chain(sides).find(outer)
    }

    /// The entrance with the toilet and the cloakroom beside it.
    fn way_in(&self, brief: &FullBrief, row: &Row, u: [Mm; 2], hall: usize, s: &mut StoreyPlan) {
        let unit = Some(0);
        let name = brief.text("Entrance", "Antre");
        let split = u[0] + ENTRANCE;
        let rect = row.rect([u[0], split], [0, row.depth]);
        let entrance = s.add(rect, Use::Hall, name, unit, None);
        s.outer_door(entrance, row.facade(), 1000, DoorKind::Single, At::Middle);
        s.door(entrance, hall, 1100, DoorKind::Opening, At::Middle);
        let Some(wc) = &self.program.wc else { return };
        let inner = row.depth - WC_DEPTH;
        let rect = row.rect([split, u[1]], [inner, row.depth]);
        let wc = s.add(rect, Use::Wc, wc, unit, None);
        let name = brief.text("Cloakroom", "Vestiyer");
        let rect = row.rect([split, u[1]], [0, inner]);
        let cloaks = s.add(rect, Use::Storage, name, unit, None);
        s.door(entrance, wc, 800, DoorKind::Single, At::Middle);
        s.door(entrance, cloaks, 800, DoorKind::Single, At::Middle);
    }
}

/// Draws a room in its bay, with its door from the hall and the rooms that belong to it.
fn place_room(
    brief: &FullBrief,
    row: &Row,
    u: [Mm; 2],
    room: &Room,
    hall: usize,
    s: &mut StoreyPlan,
) -> usize {
    let unit = Some(0);
    let single = DoorKind::Single;
    let inner = row.depth - WC_DEPTH;
    if room.use_ == Use::Wc && inner >= 1200 {
        // A row is deeper than a toilet needs: the coats hang in front of it.
        let rect = row.rect(u, [0, inner]);
        let name = brief.text("Cloakroom", "Vestiyer");
        let cloaks = s.add(rect, Use::Hall, name, unit, None);
        s.door(hall, cloaks, 900, DoorKind::Opening, At::Middle);
        let rect = row.rect(u, [inner, row.depth]);
        let wc = s.add(rect, Use::Wc, &room.name, unit, None);
        s.door(cloaks, wc, 800, single, At::Middle);
        return wc;
    }
    let strip = u[0] + room.strip();
    let all = [0, row.depth];
    let cell = s.add(
        row.rect([strip, u[1]], all),
        room.use_,
        &room.name,
        unit,
        None,
    );
    let beside = [u[0], strip];
    let mut entry = cell;
    match (&room.bath, &room.dressing) {
        (Some(bath), None) => {
            let same = Some(s.room_of(cell));
            let rect = row.rect(beside, [0, WAY_IN]);
            entry = s.add(rect, room.use_, &room.name, unit, same);
            let bath = s.add(
                row.rect(beside, [WAY_IN, row.depth]),
                Use::Bath,
                bath,
                unit,
                None,
            );
            s.door(entry, bath, 800, single, At::Middle);
        }
        (Some(bath), Some(dressing)) => {
            let rect = row.rect(beside, [0, DRESSING_DEPTH]);
            let dressing = s.add(rect, Use::Storage, dressing, unit, None);
            s.door(cell, dressing, 800, single, At::Middle);
            let rect = row.rect(beside, [DRESSING_DEPTH, row.depth]);
            let bath = s.add(rect, Use::Bath, bath, unit, None);
            s.door(cell, bath, 800, single, At::Middle);
        }
        (None, Some(dressing)) => {
            let dressing = s.add(row.rect(beside, all), Use::Storage, dressing, unit, None);
            s.door(cell, dressing, 800, single, At::Middle);
        }
        (None, None) => {}
    }
    // A kitchen that is open to the main room is reached from there.
    if !room.open {
        let small = room.use_.is_wet() || room.use_ == Use::Storage;
        let at = if entry == cell { At::Low } else { At::Middle };
        s.door(hall, entry, if small { 800 } else { 900 }, single, at);
    }
    cell
}

/// The clear area of a room, square meters.
fn area_of(s: &StoreyPlan, room: u32) -> f64 {
    let cells = s.cells.iter().filter(|c| c.room == room);
    cells
        .map(|c| square_meters(walls::clear_rect(s, c).area()))
        .sum()
}

/// Gives the rooms of a house the names of those that were asked for, and says which of these it
/// does not have.
#[must_use]
pub fn matched(brief: &FullBrief, building: &mut BuildingPlan) -> Vec<String> {
    let mut taken: Vec<(usize, u32)> = Vec::new();
    let mut missing = Vec::new();
    // The main bedroom first, so that it is the one with rooms of its own, and these last.
    let owns = |w: &RoomWish| {
        let name = w.name.as_deref().unwrap_or("");
        let named = |o: &RoomWish| owner(o).is_some_and(|of| is_of(name, of));
        sleeps(w.use_) && brief.rooms.iter().any(named)
    };
    let mut wishes: Vec<&RoomWish> = brief.rooms.iter().collect();
    wishes.sort_by_key(|w| (owner(w).is_some(), sleeps(w.use_) && !owns(w)));
    for wish in wishes {
        for i in 0..wish.count.unwrap_or(1) {
            let named = wish.name.as_deref().map(|name| match wish.count {
                Some(2..) => names::numbered(name, usize::try_from(i).unwrap_or(0) + 1),
                _ => name.to_owned(),
            });
            let found = best((wish, owns(wish)), named.as_deref(), building, &taken);
            let Some((k, room)) = found else {
                missing.push(named.unwrap_or_else(|| usual(brief, wish.use_)));
                continue;
            };
            taken.push((k, room));
            if let (Some(name), Some(storey)) = (named, building.storeys.get_mut(k)) {
                let cells = storey.cells.iter_mut().filter(|c| c.room == room);
                cells.for_each(|c| c.name.clone_from(&name));
            }
        }
    }
    missing
}

fn sleeps(use_: Use) -> bool {
    matches!(use_, Use::Bedroom | Use::GuestRoom)
}

/// The bedroom that a room is entered from, also through the dressing room.
fn bedroom_of(s: &StoreyPlan, room: u32) -> Option<&Cell> {
    let beside = |room: u32| {
        s.doors.iter().filter_map(move |d| {
            let ends = [d.from, d.to?];
            let mut cells = ends.iter().filter_map(|i| s.cells.get(*i));
            let here = cells.clone().any(|c| c.room == room);
            cells.find(|c| here && c.room != room)
        })
    };
    let direct = |room| beside(room).find(|c| sleeps(c.use_));
    let mut stores = beside(room).filter(|c| c.use_ == Use::Storage);
    direct(room).or_else(|| stores.find_map(|c| direct(c.room)))
}

/// The room that is nearest to a wish among those that are not taken; `owns` for a bedroom that
/// others belong to.
fn best(
    (wish, owns): (&RoomWish, bool),
    name: Option<&str>,
    building: &BuildingPlan,
    taken: &[(usize, u32)],
) -> Option<(usize, u32)> {
    let of = owner(wish);
    let named = |c: &Cell| sleeps(c.use_) && of.is_some_and(|of| is_of(&c.name, of));
    let known = (building.storeys.iter().flat_map(|s| &s.cells)).any(named);
    let mut found: Option<(f64, usize, u32)> = None;
    for (k, s) in building.storeys.iter().enumerate() {
        let here = match wish.storey {
            StoreyWish::Ground => k == 0,
            StoreyWish::Upper => k > 0 || building.storeys.len() == 1,
            _ => true,
        };
        for cell in s.cells.iter().filter(|_| here) {
            let like = cell.use_ == wish.use_ || sleeps(cell.use_) && sleeps(wish.use_);
            if !like || taken.contains(&(k, cell.room)) {
                continue;
            }
            let area = area_of(s, cell.room);
            if wish.area.is_some_and(|a| area < NEARLY * a) {
                continue;
            }
            // A wheelchair turns beside the fixtures.
            let clear = walls::clear_rect(s, cell);
            let narrow = clear.width().min(clear.depth()) < 2100;
            if narrow && wish.name.as_deref().is_some_and(is_accessible) && cell.use_.is_wet() {
                continue;
            }
            let bedroom = bedroom_of(s, cell.room).filter(|_| !sleeps(cell.use_));
            // It belongs to the bedroom that is named, when there is one of that name.
            if of.is_some() && !bedroom.is_some_and(|c| !known || named(c)) {
                continue;
            }
            let mut off = (area - wish.area.unwrap_or(area)).abs();
            off += if name == Some(cell.name.as_str()) {
                0.0
            } else {
                1000.0
            };
            let has_own = || {
                let beds = |c: &Cell| bedroom_of(s, c.room).is_some_and(|b| b.room == cell.room);
                s.cells.iter().any(|c| !sleeps(c.use_) && beds(c))
            };
            if bedroom.is_some() != of.is_some() || owns && !has_own() {
                off += 500.0;
            }
            if found.is_none_or(|(o, ..)| off < o) {
                found = Some((off, k, cell.room));
            }
        }
    }
    found.map(|(_, k, room)| (k, room))
}
