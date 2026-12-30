//! Door hardware: the sets of hinges, locks, handles, closers, panic bars and thresholds that a
//! project defines once and gives to its doors and windows, and the list of what they add up to.
//! The project keeps the sets as JSON; a door names its set.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};
use serde::{Deserialize, Serialize};

use crate::column_details::{Drawn, Side};
use crate::defaults::turkish;
use crate::element_type::{Exposure, WallType};
use crate::names::same;
use crate::schedule::natural;
use crate::types::{self, DOOR, PROJECT, WINDOW, insert, project};
use crate::{phase, spatial};

/// The most bytes the sets of a project take.
pub const MAX_BYTES: u64 = 65_536;
/// The most sets, and the most items of one.
pub const MOST: usize = 200;
/// The most pieces of an item on one door.
pub const MOST_PIECES: u32 = 100;
/// The longest name, in characters.
pub const NAME: usize = 200;

/// What an item is: its key and its name in English and Turkish.
pub const KINDS: [(&str, [&str; 2]); 12] = [
    ("hinge", ["Hinge", "Menteşe"]),
    ("lock", ["Lock", "Kilit"]),
    ("cylinder", ["Cylinder", "Barel"]),
    ("handle", ["Handle", "Kapı kolu"]),
    ("pull", ["Pull handle", "Çekme kolu"]),
    ("closer", ["Closer", "Kapı kapatıcı"]),
    ("panic_bar", ["Panic bar", "Panik bar"]),
    ("bolt", ["Bolt", "Sürgü"]),
    ("threshold", ["Threshold", "Eşik"]),
    ("seal", ["Seal", "Conta"]),
    ("stop", ["Stop", "Stoper"]),
    ("other", ["Other", "Diğer"]),
];

/// The name of the kind `key`.
#[must_use]
pub fn kind_name(key: &str, language: &str) -> &'static str {
    let [.., last] = &KINDS;
    let (_, names) = KINDS.iter().find(|(k, _)| *k == key).unwrap_or(last);
    names[usize::from(turkish(language))]
}

/// One item of a set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    /// What it is, a key of [`KINDS`].
    pub kind: String,
    /// How many of it one door takes.
    pub count: u32,
    /// The product, its size or its standard.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub product: String,
    /// The finish.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub finish: String,
}

/// What a door is fitted with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Set {
    /// The name.
    pub name: String,
    /// The items.
    pub items: Vec<Item>,
}

impl Set {
    fn sound(&self) -> bool {
        let short = |t: &str| t.chars().count() <= NAME;
        !self.name.trim().is_empty()
            && short(&self.name)
            && self.items.len() <= MOST
            && self.items.iter().all(|i| {
                KINDS.iter().any(|(k, _)| *k == i.kind)
                    && (1..=MOST_PIECES).contains(&i.count)
                    && short(&i.product)
                    && short(&i.finish)
            })
    }
}

fn sound(sets: &[Set]) -> bool {
    sets.len() <= MOST
        && sets.iter().all(Set::sound)
        && sets
            .iter()
            .enumerate()
            .all(|(i, a)| sets.iter().skip(i + 1).all(|b| !same(&a.name, &b.name)))
}

/// The sets of the project of `snapshot`.
#[must_use]
pub fn sets(snapshot: &Snapshot) -> Vec<Set> {
    spatial::objects(snapshot, PROJECT)
        .first()
        .and_then(|p| serde_json::from_str(types::text(&p.values, project::HARDWARE)?).ok())
        .filter(|s: &Vec<Set>| sound(s))
        .unwrap_or_default()
}

/// The text `sets` are kept as; `None` when one is not valid or two have the same name.
#[must_use]
pub fn sets_text(sets: &[Set]) -> Option<String> {
    sound(sets)
        .then(|| serde_json::to_string(sets).ok())
        .flatten()
        .filter(|t| t.len() as u64 <= MAX_BYTES)
}

/// The name of the set the door or window `object` has.
#[must_use]
pub fn of(object: &Object) -> Option<&str> {
    types::text(&object.values, insert::HARDWARE)
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

/// What a door asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// It closes a room inside.
    Inside,
    /// It leads out of the building.
    Entrance,
    /// It holds back a fire, so it closes by itself.
    Fire,
}

/// What the door `object` asks for: by its fire resistance, then by the rooms on its two sides, and
/// by its wall where there are no rooms.
#[must_use]
pub fn need(snapshot: &Snapshot, object: &Object) -> Need {
    if matches!(object.values.get(insert::FIRE_RATING), Some(Some(arc_doc::Value::I64(m))) if *m > 0)
    {
        return Need::Fire;
    }
    let rooms = crate::insert::relation(snapshot, object).unwrap_or_default();
    match (rooms.from, rooms.to) {
        (Some(_), Some(_)) => return Need::Inside,
        (None, None) => {}
        _ => return Need::Entrance,
    }
    let outside = object
        .header
        .owner
        .and_then(|w| spatial::get(snapshot, w))
        .and_then(|w| match w.values.get(types::wall::WALL_TYPE) {
            Some(Some(arc_doc::Value::Reference(t))) => spatial::get(snapshot, *t),
            _ => None,
        })
        .and_then(|t| WallType::from_values(&t.values))
        .is_some_and(|t| t.exposure == Exposure::Exterior);
    if outside {
        Need::Entrance
    } else {
        Need::Inside
    }
}

/// The set to start with for `need`. The products name standards, not makes.
#[must_use]
pub fn starter(need: Need, language: &str) -> Set {
    let tr = turkish(language);
    let item = |kind: &str, count: u32, [en, own]: [&str; 2]| Item {
        kind: kind.to_owned(),
        count,
        product: if tr { own } else { en }.to_owned(),
        finish: String::new(),
    };
    let (name, items) = match need {
        Need::Inside => (
            ["Inside door", "İç kapı"],
            vec![
                item("hinge", 3, ["EN 1935", "EN 1935"]),
                item("lock", 1, ["Mortice lock EN 12209", "Gömme kilit EN 12209"]),
                item("handle", 1, ["Lever pair EN 1906", "Kol takımı EN 1906"]),
                item("stop", 1, ["Floor stop", "Zemin stoperi"]),
            ],
        ),
        Need::Entrance => (
            ["Entrance door", "Giriş kapısı"],
            vec![
                item("hinge", 4, ["EN 1935", "EN 1935"]),
                item(
                    "lock",
                    1,
                    ["Multi-point lock EN 15685", "Çok noktalı kilit EN 15685"],
                ),
                item("cylinder", 1, ["EN 1303", "EN 1303"]),
                item(
                    "handle",
                    1,
                    ["Security handle EN 1906", "Güvenlikli kol EN 1906"],
                ),
                item("threshold", 1, ["Aluminium", "Alüminyum"]),
                item("seal", 1, ["Around the frame", "Kasa çevresi"]),
            ],
        ),
        Need::Fire => (
            ["Fire door", "Yangın kapısı"],
            vec![
                item(
                    "hinge",
                    3,
                    ["EN 1935, fire tested", "EN 1935, yangın dayanımlı"],
                ),
                item("lock", 1, ["Fire lock EN 12209", "Yangın kilidi EN 12209"]),
                item("closer", 1, ["EN 1154", "EN 1154"]),
                item("panic_bar", 1, ["EN 1125", "EN 1125"]),
                item(
                    "seal",
                    1,
                    [
                        "Swelling and smoke seal",
                        "Isıyla genleşen fitil ve duman fitili",
                    ],
                ),
            ],
        ),
    };
    Set {
        name: name[usize::from(tr)].to_owned(),
        items,
    }
}

/// The doors and windows that share a set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// The set; without items when the project has none of that name.
    pub set: Set,
    /// Whether the project has it.
    pub known: bool,
    /// The doors and windows, with their marks.
    pub on: Vec<(ObjectId, String)>,
}

/// What the project needs in all.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// The sets, those of the project first.
    pub groups: Vec<Group>,
    /// The doors without a set, with their marks.
    pub without: Vec<(ObjectId, String)>,
    /// The items of all doors and windows together, with their number.
    pub totals: Vec<Item>,
}

/// What the doors and windows that are not demolished are fitted with.
#[must_use]
pub fn report(snapshot: &Snapshot) -> Report {
    let mut out = Report {
        groups: sets(snapshot)
            .into_iter()
            .map(|set| Group {
                set,
                known: true,
                on: Vec::new(),
            })
            .collect(),
        ..Report::default()
    };
    for key in [DOOR, WINDOW] {
        for o in spatial::objects(snapshot, key) {
            if phase::is_demolished(snapshot, o.id) {
                continue;
            }
            let own = (
                o.id,
                types::text(&o.values, 0).unwrap_or_default().to_owned(),
            );
            let Some(name) = of(&o) else {
                if key == DOOR {
                    out.without.push(own);
                }
                continue;
            };
            match out.groups.iter_mut().find(|g| same(&g.set.name, name)) {
                Some(group) => group.on.push(own),
                None => out.groups.push(Group {
                    set: Set {
                        name: name.to_owned(),
                        items: Vec::new(),
                    },
                    known: false,
                    on: vec![own],
                }),
            }
        }
    }
    let by_mark = |a: &(ObjectId, String), b: &(ObjectId, String)| natural(&a.1, &b.1);
    out.without.sort_by(by_mark);
    let place = |kind: &str| KINDS.iter().position(|(k, _)| *k == kind);
    let mut totals: BTreeMap<(Option<usize>, String, String), Item> = BTreeMap::new();
    for group in &mut out.groups {
        group.on.sort_by(by_mark);
        let doors = u32::try_from(group.on.len()).unwrap_or(u32::MAX);
        for item in &group.set.items {
            let key = (place(&item.kind), item.product.clone(), item.finish.clone());
            let total = totals.entry(key).or_insert_with(|| Item {
                count: 0,
                ..item.clone()
            });
            total.count = total.count.saturating_add(item.count.saturating_mul(doors));
        }
    }
    out.totals = totals.into_values().filter(|t| t.count > 0).collect();
    out
}

/// The width of the table on a sheet when none is given, and the narrowest one, in millimeters.
pub const DEFAULT_WIDTH: f64 = 180.0;
const NARROWEST: f64 = 120.0;
const ROW: f64 = 5.5;
const TEXT: f64 = 2.3;
const TITLE: f64 = 3.5;

/// The list of the sets with their doors, and the totals, as a table on a sheet.
#[must_use]
pub fn table(snapshot: &Snapshot, size: f64, language: &str) -> Drawn {
    let tr = turkish(language);
    let t = |en: &'static str, own: &'static str| if tr { own } else { en };
    let width = if size > 0.0 {
        size.max(NARROWEST)
    } else {
        DEFAULT_WIDTH
    };
    let mut out = Drawn {
        width,
        ..Drawn::default()
    };
    // The columns: kind, product, finish and the number at the right edge.
    let at = [1.5, width * 0.22, width * 0.62, width - 1.5];
    let mut y = -TITLE;
    out.texts.push((
        [0.0, y],
        Side::Left,
        t("Door hardware", "Kapı donanımı").to_owned(),
        TITLE,
    ));
    y -= ROW;
    let report = report(snapshot);
    let parts = report
        .groups
        .iter()
        .filter(|g| !g.on.is_empty())
        .map(|g| (g.set.name.clone(), Some(&g.on), g.set.items.as_slice()))
        .chain([(
            t("Total", "Toplam").to_owned(),
            None,
            report.totals.as_slice(),
        )]);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a count of letters on a sheet"
    )]
    let letters = ((width / (TEXT * 0.62)) as usize).max(20);
    for (name, doors, items) in parts {
        let head = match doors {
            Some(on) => format!("{name}  ({} {})", on.len(), t("pcs", "adet")),
            None => name,
        };
        out.texts
            .push(([at[0], y - ROW / 2.0], Side::Left, head, TEXT * 1.2));
        y -= ROW;
        if let Some(on) = doors {
            let marks: Vec<&str> = on
                .iter()
                .map(|d| d.1.as_str())
                .filter(|m| !m.is_empty())
                .collect();
            for line in wrapped(&marks, letters) {
                out.texts
                    .push(([at[0], y - ROW / 2.0], Side::Left, line, TEXT));
                y -= ROW;
            }
        }
        let top = y;
        out.lines.push((vec![[0.0, y], [width, y]], 0.25));
        for item in items {
            let cells = [
                kind_name(&item.kind, language).to_owned(),
                item.product.clone(),
                item.finish.clone(),
                item.count.to_string(),
            ];
            for (k, (x, text)) in at.into_iter().zip(cells).enumerate() {
                if !text.is_empty() {
                    let side = if k == 3 { Side::Right } else { Side::Left };
                    out.texts.push(([x, y - ROW / 2.0], side, text, TEXT));
                }
            }
            y -= ROW;
            out.lines.push((vec![[0.0, y], [width, y]], 0.13));
        }
        for x in [0.0, width] {
            out.lines.push((vec![[x, top], [x, y]], 0.13));
        }
        y -= ROW * 0.6;
    }
    out.height = -y;
    out
}

/// `marks` with commas between, in lines of at most `letters` characters.
fn wrapped(marks: &[&str], letters: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for mark in marks {
        match out.last_mut() {
            Some(line) if line.chars().count() + mark.chars().count() + 2 <= letters => {
                line.push_str(", ");
                line.push_str(mark);
            }
            _ => out.push((*mark).to_owned()),
        }
    }
    out
}
