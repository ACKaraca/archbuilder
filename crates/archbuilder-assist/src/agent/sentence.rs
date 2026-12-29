//! A brief from a sentence, without a model: numbers with their units and the words of building
//! types, in English and Turkish.
//!
//! What the sentence does not say stays open in the brief, so an empty text gives the brief of the
//! usual house. [`read`] also tells which words had a meaning and which had none.

use std::ops::Range;

use crate::brief::{Attached, Brief, BuildingType, Layout, RoofKind, Shape, SiteBrief, UnitShare};
use crate::geom::Side;

/// A piece of the text.
#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    Word(String),
    Mark(char),
}

/// The words that tell a type, the most special type first. Each is the start of a word, or of
/// two words in a row.
const TYPES: &[(BuildingType, &[&str])] = &[
    (
        BuildingType::Dormitory,
        &[
            "öğrenci yurdu",
            "öğrenci yurt",
            "yurdu",
            "yurt",
            "dormitor",
            "student residence",
            "student housing",
            "student hous",
        ],
    ),
    (BuildingType::Hotel, &["otel", "hotel"]),
    (
        BuildingType::Clinic,
        &[
            "klinik",
            "clinic",
            "sağlık merkez",
            "sağlık ocağı",
            "sağlık",
            "health cent",
            "health",
            "medical cent",
            "poliklinik",
            "medical",
            "hastane",
            "hospital",
        ],
    ),
    (
        BuildingType::School,
        &[
            "okul",
            "ilkokul",
            "ortaokul",
            "lise",
            "primary school",
            "elementary school",
            "secondary school",
            "middle school",
            "high school",
            "school",
            "kreş",
            "kindergarten",
        ],
    ),
    (
        BuildingType::Public,
        &[
            "kamu",
            "belediye",
            "public",
            "municipal",
            "town hall",
            "city hall",
            "idare",
            "administra",
        ],
    ),
    (BuildingType::Office, &["ofis", "office", "büro"]),
    (
        BuildingType::Estate,
        &[
            "sitesi",
            "konut sites",
            "estate",
            "housing develop",
            "housing complex",
            "housing estate",
            "toplu konut",
        ],
    ),
    (
        BuildingType::Apartment,
        &[
            "apartman",
            "apartment",
            "daire",
            "flats",
            "block of",
            "residential block",
            "condomin",
        ],
    ),
    (
        BuildingType::House,
        &[
            "ev",
            "villa",
            "house",
            "home",
            "konut",
            "müstakil",
            "ikiz",
            "twin hous",
            "semi detached",
            "detached",
            "town hous",
            "townhous",
            "row hous",
            "terraced hous",
            "sıra ev",
            "cottage",
            "bungalov",
            "bungalow",
        ],
    ),
];

/// Words that mean houses also where the text names an estate.
const HOUSES: &[&str] = &[
    "villa",
    "müstakil",
    "ikiz",
    "twin hous",
    "semi detached",
    "detached",
    "town hous",
    "townhous",
    "row hous",
    "terraced hous",
    "sıra ev",
    "cottage",
    "bungalov",
    "bungalow",
    "ev",
    "house",
];
const TWINS: &[&str] = &["ikiz", "twin hous", "semi detached"];
/// One building against the borders of its plot, and one that is free on all sides.
const TO_BOTH_BORDERS: &[&str] = &[
    "bitişik niz",
    "bitişik",
    "2 komşu",
    "komşular aras",
    "between neighbo",
    "between 2 neighbo",
    "party wall",
    "terraced",
];
const TO_ONE_BORDER: &[&str] = &["ikiz niz", "blok niz", "semi detached"];
const FREE: &[&str] = &["ayrık niz", "ayrık"];
const ROWS: &[&str] = &[
    "sıra ev",
    "town hous",
    "townhous",
    "row hous",
    "terraced hous",
];

/// Words that say nothing about the building, whole.
const FILLERS: &[&str] = &[
    "arsa",
    "arsada",
    "arsaya",
    "parsel",
    "parselde",
    "parsele",
    "neighbours",
    "neighbors",
    "a",
    "an",
    "the",
    "of",
    "with",
    "and",
    "for",
    "in",
    "on",
    "at",
    "to",
    "per",
    "each",
    "every",
    "design",
    "make",
    "create",
    "build",
    "draw",
    "please",
    "me",
    "i",
    "want",
    "need",
    "building",
    "buildings",
    "plot",
    "site",
    "m",
    "new",
    "bir",
    "ve",
    "ile",
    "için",
    "her",
    "bana",
    "lütfen",
    "tasarla",
    "çiz",
    "yap",
    "oluştur",
    "istiyorum",
    "olan",
    "olsun",
    "oluşan",
    "bulunan",
    "içeren",
    "sahip",
    "bina",
    "binası",
    "adet",
    "tane",
    "toplam",
    "total",
    "arsa",
    "arsada",
    "arsaya",
    "üzerine",
    "projesi",
    "proje",
    "de",
    "da",
    "x",
    "blok",
    "yeni",
    "katta",
    "has",
    "around",
    "that",
    "is",
    "one",
    "roof",
    "çatı",
    "centre",
    "center",
    "merkez",
    "merkezi",
];

/// What a number counts.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Unit {
    Area,
    Bedrooms,
    Occupants,
    Dwellings,
    Buildings,
    Storeys,
    /// The rooms the building is for.
    Rooms,
}

impl Unit {
    /// Whether a building of this type is designed after such a number.
    fn counts_in(self, kind: BuildingType) -> bool {
        use BuildingType as T;
        match self {
            Self::Area | Self::Storeys => true,
            Self::Bedrooms => kind.residential() && kind != T::Dormitory,
            Self::Occupants => {
                matches!(kind, T::School | T::Office | T::Hotel | T::Dormitory)
            }
            Self::Dwellings => matches!(kind, T::Apartment | T::Estate),
            Self::Buildings => matches!(kind, T::House | T::Estate),
            Self::Rooms => !matches!(kind, T::Apartment | T::Estate),
        }
    }
}

/// The starts of the words after a number, the more special first.
const UNITS: &[(Unit, &[&str])] = &[
    (
        Unit::Area,
        &["m2", "m²", "metrekare", "sqm", "square m", "sq m"],
    ),
    (Unit::Bedrooms, &["yatak oda", "bedroom"]),
    (
        Unit::Occupants,
        &[
            "öğrenci",
            "student",
            "pupil",
            "kişi",
            "people",
            "person",
            "çalışan",
            "employee",
            "yatak",
            "bed",
            "desk",
            "masa",
            "çalışma mas",
            "workplace",
            "workstation",
        ],
    ),
    (
        Unit::Dwellings,
        &[
            "daire",
            "flats",
            "apartments",
            "dwelling",
            "konut",
            "unit",
            "bağımsız",
        ],
    ),
    (
        Unit::Buildings,
        &[
            "blok",
            "blocks",
            "bina",
            "buildings",
            "houses",
            "homes",
            "villa",
            "müstakil",
            "ikiz",
            "twin hous",
            "semi detached",
            "detached",
            "town hous",
            "townhous",
            "row hous",
            "terraced hous",
            "sıra ev",
            "cottages",
            "bungalov",
            "bungalows",
            "ev",
        ],
    ),
    (
        Unit::Storeys,
        &["kat", "storey", "story", "stories", "floor", "level"],
    ),
    (
        Unit::Rooms,
        &[
            "derslik",
            "sınıf",
            "classroom",
            "class",
            "muayene oda",
            "muayene",
            "examination room",
            "exam room",
            "consulting room",
            "guest room",
            "room",
            "oda",
            "ofis oda",
            "ofis",
            "office",
        ],
    ),
];

/// The starts of words that are only Turkish; one of them makes the names Turkish.
const TURKISH: &[&str] = &[
    "kat",
    "daire",
    "bir",
    "iki",
    "üç",
    "dört",
    "beş",
    "altı",
    "yedi",
    "sekiz",
    "dokuz",
    "tasarla",
    "oluştur",
    "çiz",
    "yap",
    "bina",
    "konut",
    "apartman",
    "ofis",
    "okul",
    "otel",
    "yurt",
    "yurdu",
    "metrekare",
    "yatak",
    "oda",
    "arsa",
    "balkon",
    "çatı",
    "müstakil",
    "projesi",
    "avlu",
    "merdiven",
    "dükkan",
    "mağaza",
    "korunumlu",
    "planlı",
];

pub(super) const NUMBERS: &[(&str, f64)] = &[
    ("tek", 1.0),
    ("bir", 1.0),
    ("iki", 2.0),
    ("üç", 3.0),
    ("dört", 4.0),
    ("beş", 5.0),
    ("altı", 6.0),
    ("yedi", 7.0),
    ("sekiz", 8.0),
    ("dokuz", 9.0),
    ("on", 10.0),
    ("yirmi", 20.0),
    ("otuz", 30.0),
    ("kırk", 40.0),
    ("elli", 50.0),
    ("yüz", 100.0),
    ("single", 1.0),
    ("one", 1.0),
    ("two", 2.0),
    ("three", 3.0),
    ("four", 4.0),
    ("five", 5.0),
    ("six", 6.0),
    ("seven", 7.0),
    ("eight", 8.0),
    ("nine", 9.0),
    ("ten", 10.0),
    ("twelve", 12.0),
    ("fifteen", 15.0),
    ("twenty", 20.0),
    ("thirty", 30.0),
    ("forty", 40.0),
    ("fifty", 50.0),
    ("hundred", 100.0),
];

fn lower(text: &str) -> String {
    // The capital I of a Turkish word is ı, of an English one i; both spellings are only needed
    // for the starts of words that have neither.
    text.replace('İ', "i").to_lowercase()
}

/// A number with its thousands and decimal marks: `1.200` and `1,200` are 1200, `3,5` is 3.5.
pub(super) fn number(text: &str) -> Option<f64> {
    let mut groups = text.split(['.', ',']);
    let first = groups.next()?;
    let rest: Vec<&str> = groups.collect();
    if !rest.is_empty() && first != "0" && rest.iter().all(|g| g.len() == 3) {
        return text.replace(['.', ','], "").parse().ok();
    }
    text.replace(',', ".").parse().ok()
}

/// `turkish` tells the number `on` from the English word.
fn tokens(text: &str, turkish: bool) -> (Vec<Token>, Vec<String>) {
    let text = lower(text);
    let mut out = Vec::new();
    let mut texts: Vec<String> = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_ascii_digit() {
            let mut digits = String::new();
            while let Some(&d) = chars.peek() {
                let mut after = chars.clone();
                after.next();
                let mark = matches!(d, '.' | ',') && after.peek().is_some_and(char::is_ascii_digit);
                if !d.is_ascii_digit() && !mark {
                    break;
                }
                digits.push(d);
                chars.next();
            }
            if let Some(value) = number(&digits) {
                out.push(Token::Number(value));
                texts.push(digits);
            }
        } else if c.is_alphanumeric() {
            let mut word = String::new();
            while let Some(&d) = chars.peek() {
                if !d.is_alphanumeric() {
                    break;
                }
                // The x of 8x20 is a word of its own.
                if word == "x" && d.is_ascii_digit() && matches!(out.last(), Some(Token::Number(_)))
                {
                    break;
                }
                word.push(d);
                chars.next();
            }
            // "on iki" and "twenty four" are one number.
            let named = NUMBERS
                .iter()
                .find(|(w, _)| *w == word && (turkish || *w != "on"));
            match (named, out.last_mut()) {
                (Some((_, value)), Some(Token::Number(before)))
                    if *before >= 10.0 && *before % 10.0 == 0.0 && *value < 10.0 =>
                {
                    *before += value;
                    if let Some(text) = texts.last_mut() {
                        text.push(' ');
                        text.push_str(&word);
                    }
                }
                (Some((_, value)), _) => {
                    out.push(Token::Number(*value));
                    texts.push(word);
                }
                (None, _) => {
                    out.push(Token::Word(word.clone()));
                    texts.push(word);
                }
            }
        } else {
            if !c.is_whitespace() {
                out.push(Token::Mark(c));
                texts.push(c.to_string());
            }
            chars.next();
        }
    }
    (out, texts)
}

/// The forms of the Turkish word for a house; its two letters start many other words.
const EV: &[&str] = &[
    "ev", "evi", "evin", "evim", "evler", "evleri", "evlik", "evden", "evli",
];

/// Whether the words at `at` start with `phrase` (one or two word starts).
fn starts(tokens: &[Token], at: usize, phrase: &str) -> bool {
    phrase
        .split(' ')
        .enumerate()
        .all(|(i, start)| match tokens.get(at + i) {
            Some(Token::Word(w)) if start == "ev" => EV.contains(&w.as_str()),
            Some(Token::Word(w)) => w.starts_with(start),
            // "two" was read as a number.
            Some(Token::Number(n)) => start == "2" && (n - 2.0).abs() < f64::EPSILON,
            _ => false,
        })
}

/// The text with what was read of it.
struct Reader {
    tokens: Vec<Token>,
    texts: Vec<String>,
    /// Whether each token had a meaning.
    used: Vec<bool>,
    /// What the numbers counted, and where that stands.
    units: Vec<(Unit, Range<usize>)>,
    mix: Vec<(u32, f64)>,
    brief: Brief,
}

impl Reader {
    fn mark(&mut self, range: Range<usize>, used: bool) {
        for at in range {
            if let Some(mark) = self.used.get_mut(at) {
                *mark = used;
            }
        }
    }

    fn has(&self, phrases: &[&str]) -> bool {
        (0..self.tokens.len()).any(|at| phrases.iter().any(|p| starts(&self.tokens, at, p)))
    }

    /// Whether one of the phrases is in the text; all of them are marked as read.
    fn any(&mut self, phrases: &[&str]) -> bool {
        let mut found = false;
        for at in 0..self.tokens.len() {
            for phrase in phrases {
                if starts(&self.tokens, at, phrase) {
                    self.mark(at..at + phrase.split(' ').count(), true);
                    found = true;
                }
            }
        }
        found
    }

    /// The runs of words with or without a meaning, as they were written; the words that never
    /// have one are left out of those without.
    fn phrases(&self, used: bool) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut open = false;
        for ((token, text), mark) in self.tokens.iter().zip(&self.texts).zip(&self.used) {
            let filler = !mark
                && match token {
                    Token::Mark(_) => true,
                    Token::Word(w) => FILLERS.contains(&w.as_str()),
                    // "bir" is a number and an article.
                    Token::Number(_) => FILLERS.contains(&text.to_lowercase().as_str()),
                };
            if *mark != used || filler {
                open = false;
                continue;
            }
            match out.last_mut() {
                Some(phrase) if open => {
                    if !matches!(token, Token::Mark(_)) && !phrase.ends_with('+') {
                        phrase.push(' ');
                    }
                    phrase.push_str(text);
                }
                _ => out.push(text.clone()),
            }
            open = true;
        }
        out
    }
}

/// What a text says about a building.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Reading {
    /// The brief, with everything open that the text does not say.
    pub brief: Brief,
    /// The parts of the text that are in the brief.
    pub understood: Vec<String>,
    /// The parts that are not.
    pub ignored: Vec<String>,
}

/// A whole number of at least 1.
fn whole(value: f64) -> Option<u32> {
    if value.fract() != 0.0 || !(1.0..=100_000.0).contains(&value) {
        return None;
    }
    format!("{value:.0}").parse().ok()
}

/// The brief of [`read`].
#[must_use]
pub fn brief_from_text(text: &str, language: &str) -> Brief {
    read(text, language).brief
}

/// Reads what the text says about a building. Without a word for the language, names are in
/// `language` (`en`, `tr`).
#[must_use]
pub fn read(text: &str, language: &str) -> Reading {
    let turkish = lower(text)
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| TURKISH.iter().any(|t| w.starts_with(t)) || EV.contains(&w))
        || text.contains(['ğ', 'ş', 'ı', 'İ', 'Ğ', 'Ş']);
    let (tokens, texts) = tokens(text, turkish);
    let mut r = Reader {
        used: vec![false; tokens.len()],
        tokens,
        texts,
        units: Vec::new(),
        mix: Vec::new(),
        brief: Brief {
            language: Some(
                if turkish || language.starts_with("tr") {
                    "tr"
                } else {
                    "en"
                }
                .to_owned(),
            ),
            ..Brief::default()
        },
    };
    let mut named = TYPES.iter().find_map(|(kind, words)| {
        // "Site" is a plot in English and an estate in Turkish.
        let site = *kind == BuildingType::Estate && turkish && r.any(&["site"]);
        // An office in a house is a room of it.
        if *kind == BuildingType::Office && r.has(HOUSES) && !r.has(&["building"]) {
            return None;
        }
        (r.any(words) || site).then_some(*kind)
    });
    // A site of villas is not an estate of blocks.
    if named == Some(BuildingType::Estate) && r.any(HOUSES) {
        named = Some(BuildingType::House);
        r.brief.buildings = Some(DEFAULT_HOUSES);
    }
    r.brief.building_type = named.unwrap_or_default();
    for at in 0..r.tokens.len() {
        if let Some(&Token::Number(value)) = r.tokens.get(at) {
            quantity(&mut r, at, value);
        }
    }
    if !stands(&mut r) && named.is_none_or(|kind| kind == BuildingType::House) {
        houses(&mut r);
    }
    street(&mut r);
    layout(&mut r);
    shops(&mut r, named.is_none());
    dwellings(&mut r, named.is_none());
    shape(&mut r);
    roof_and_balconies(&mut r);
    // A number of something the type is not designed after was not taken in.
    let kind = r.brief.building_type;
    for (unit, range) in r.units.clone() {
        if !unit.counts_in(kind) {
            r.mark(range, false);
        }
    }
    Reading {
        understood: r.phrases(true),
        ignored: r.phrases(false),
        brief: r.brief,
    }
}

/// Whether a word of the text names a kind of building.
#[must_use]
pub fn names_a_building(text: &str) -> bool {
    let turkish = text.contains(['ğ', 'ş', 'ı', 'İ', 'Ğ', 'Ş']);
    // Read as both languages: lower case differs only in the dotted and dotless i.
    [turkish, !turkish].into_iter().any(|turkish| {
        let (tokens, _) = tokens(text, turkish);
        (0..tokens.len()).any(|at| {
            TYPES
                .iter()
                .any(|(_, words)| words.iter().any(|w| starts(&tokens, at, w)))
        })
    })
}

/// The houses of a site whose number is open.
const DEFAULT_HOUSES: u32 = 8;

/// How one building stands on its plot. Whether the text says it.
fn stands(r: &mut Reader) -> bool {
    // On a narrow plot a town house is one house, not a row of them.
    let one = r.brief.buildings.is_none() && r.brief.site.is_some_and(|s| s.width < 15.0);
    let attached = if r.any(FREE) {
        Attached::Detached
    } else if r.has(&["ikiz niz", "blok niz"]) || one && r.has(TWINS) {
        r.any(TO_ONE_BORDER);
        r.any(TWINS);
        Attached::Twin
    } else if r.has(&[
        "bitişik niz",
        "between 2 neighbo",
        "between neighbo",
        "2 komşu",
    ]) || r.brief.buildings.is_none() && r.has(TO_BOTH_BORDERS) && !r.has(ROWS)
        || one && r.has(ROWS)
    {
        r.any(TO_BOTH_BORDERS);
        r.any(ROWS);
        Attached::Row
    } else {
        return false;
    };
    r.brief.attached = Some(attached);
    true
}

const LAYOUTS: &[(Layout, &[&str])] = &[
    (
        Layout::Court,
        &[
            "ortak avlu",
            "avlu",
            "around a court",
            "around a common court",
            "around a garden",
            "courtyard",
        ],
    ),
    (
        Layout::Arc,
        &["yay", "hilal", "kavis", "arc", "crescent", "curve"],
    ),
    (
        Layout::Zigzag,
        &["zikzak", "zigzag", "zig zag", "balıksırtı", "herringbone"],
    ),
];

/// How several buildings are laid out and how far all are turned: "avlu etrafında 6 blok",
/// "20 derece dönük".
fn layout(r: &mut Reader) {
    let kind = r.brief.building_type;
    let many = r.brief.buildings.unwrap_or(1) > 1;
    if kind == BuildingType::Estate || kind == BuildingType::House && many {
        r.brief.layout = LAYOUTS
            .iter()
            .find_map(|(layout, words)| r.any(words).then_some(*layout));
        if r.brief.layout.is_some() {
            r.any(&[
                "etrafında",
                "çevresinde",
                "boyunca",
                "biçiminde",
                "şeklinde",
            ]);
        }
    }
    const TURNED: &[&str] = &[
        "dönük", "döndür", "çevril", "açı", "turned", "rotated", "angle", "skew",
    ];
    let at = |phrases: &[&str], i: usize| phrases.iter().any(|p| starts(&r.tokens, i, p));
    let found =
        (0..r.tokens.len()).find_map(|i| {
            let Some(Token::Number(value)) = r.tokens.get(i) else {
                return None;
            };
            // "turned 20 degrees", "20 derece açılı", "20 derece sağa dönük".
            let near = i.saturating_sub(3)..(i + 5).min(r.tokens.len());
            let turned = near.clone().find(|k| at(TURNED, *k))?;
            let right = near.clone().any(|k| at(&["sağa", "clockwise"], k));
            (at(&["derece", "degree"], i + 1) && value.fract() == 0.0 && *value <= 90.0)
                .then_some((i.min(turned)..(i + 1).max(turned) + 1, *value, right))
        });
    if let Some((range, value, right)) = found {
        #[allow(clippy::cast_possible_truncation, reason = "at most 90")]
        let turn = value as i32;
        r.brief.turn = Some(if right { -turn } else { turn });
        r.mark(range, true);
    }
}

const STREET: &[&str] = &["yol", "cadde", "sokak", "sokağ", "street", "road"];
const SIDES: &[(Side, &[&str])] = &[
    (Side::South, &["güney", "south"]),
    (Side::North, &["kuzey", "north"]),
    (Side::East, &["doğu", "east"]),
    (Side::West, &["batı", "west"]),
];
/// Words between a street and its side, or after them.
const LOOKS: &[&str] = &[
    "taraf", "cephe", "yön", "bak", "var", "geç", "side", "facing", "faces", "runs", "of", "along",
];

/// On which side the street is: "yol güneyde", "a street to the north".
fn street(r: &mut Reader) {
    let at = |phrases: &[&str], i: usize| phrases.iter().any(|p| starts(&r.tokens, i, p));
    let level = |i: usize| at(&["level"], i);
    let same = |a: usize, b: usize| {
        let between = r.tokens.get(a.min(b)..a.max(b)).unwrap_or_default();
        let ends = |t: &Token| matches!(t, Token::Mark(',' | ';' | '.') | Token::Number(_));
        a.abs_diff(b) <= 4 && !between.iter().any(ends)
    };
    let count = r.tokens.len();
    let found = (0..count)
        .filter(|i| at(STREET, *i) && !level(i + 1))
        .flat_map(|i| (0..count).map(move |k| (i, k)))
        .filter(|(i, k)| same(*i, *k))
        .filter_map(|(i, k)| {
            let (side, _) = SIDES.iter().find(|(_, words)| at(words, k))?;
            Some((i.min(k), i.max(k), *side))
        })
        .min_by_key(|(from, to, _)| to - from);
    let Some((from, mut to, side)) = found else {
        return;
    };
    while at(LOOKS, to + 1) {
        to += 1;
    }
    r.brief.street = Some(side);
    r.mark(from..to + 1, true);
}

/// How the houses stand, and how many there are at least.
fn houses(r: &mut Reader) {
    let least = if r.any(TWINS) {
        r.brief.attached = Some(Attached::Twin);
        2
    } else if r.any(ROWS) {
        r.brief.attached = Some(Attached::Row);
        4
    } else {
        return;
    };
    r.brief.buildings = Some(r.brief.buildings.unwrap_or(least).max(2));
}

/// The unit that starts at `i` and where it ends.
fn unit_at(tokens: &[Token], i: usize) -> Option<(Unit, usize)> {
    UNITS.iter().find_map(|(unit, words)| {
        let phrase = words.iter().find(|p| starts(tokens, i, p))?;
        Some((*unit, i + phrase.split(' ').count()))
    })
}

/// The depth of a plot whose width stands before `at`, and where it ends: "x 30", "m x 30 m",
/// "by 30", "'e 30 metre".
fn plot_at(tokens: &[Token], at: usize, turkish: bool) -> Option<(f64, usize)> {
    let word = |i: usize| match tokens.get(i) {
        Some(Token::Word(w)) => w.as_str(),
        _ => "",
    };
    let unit = |i: usize| {
        usize::from(["m", "mt", "metre", "meter", "meters", "metres"].contains(&word(i)))
    };
    let mark = |i: usize, marks: &[char]| matches!(tokens.get(i), Some(Token::Mark(c)) if marks.contains(c));
    let mut i = at + unit(at);
    if mark(i, &['×', '*']) || ["x", "by"].contains(&word(i)) {
        i += 1;
    } else if turkish {
        i += usize::from(mark(i, &['\'', '’']));
        if !["e", "a", "ye", "ya", "metreye"].contains(&word(i)) {
            return None;
        }
        i += 1;
    } else {
        return None;
    }
    match tokens.get(i) {
        Some(Token::Number(depth)) => Some((*depth, i + 1 + unit(i + 1))),
        _ => None,
    }
}

/// Whether the word at `at` is a shop. "Store" is also the start of a storey.
fn shop_at(tokens: &[Token], at: usize) -> bool {
    let word = |w: &str| {
        ["shop", "shops", "store", "stores"].contains(&w)
            || w.starts_with("dükkan")
            || w.starts_with("mağaza")
    };
    matches!(tokens.get(at), Some(Token::Word(w)) if word(w))
}

/// Where the shops stand that the text names.
const BELOW: &[&str] = &[
    "zemin kat",
    "zemin",
    "giriş kat",
    "ground floor",
    "ground storey",
    "ground level",
    "street level",
];

/// Takes a number of shops in: "6 dükkan", "2 adet dükkan", "two ground floor shops".
fn shop_count(r: &mut Reader, at: usize, value: f64) -> bool {
    let next = at + 1;
    let place = BELOW.iter().find(|p| starts(&r.tokens, next, p));
    let other = matches!(r.tokens.get(next), Some(Token::Word(_)));
    let other = usize::from(other && unit_at(&r.tokens, next).is_none());
    let far = next + place.map_or(other, |p| p.split(' ').count());
    let Some(shop) = [next, far].into_iter().find(|i| shop_at(&r.tokens, *i)) else {
        return false;
    };
    // "Altı" is six and also the storey below: "altı dükkan olan apartman".
    let six = r.texts.get(at).is_some_and(|t| t == "altı") && !r.has(BELOW);
    if !six {
        r.brief.shop_count = whole(value);
    }
    r.mark(at..shop + 1, six || whole(value).is_some());
    true
}

/// The words that count the storeys at `at..end` from the ground storey or the shops up: "zeminde
/// dükkan, üstünde 4 kat", "4 storeys above the ground floor".
fn above_the_ground(r: &Reader, at: usize, end: usize) -> Option<Range<usize>> {
    let shops = (0..r.tokens.len()).any(|i| shop_at(&r.tokens, i));
    if !shops && !r.has(BELOW) {
        return None;
    }
    let is = |i: usize, words: &[&str]| words.iter().any(|w| starts(&r.tokens, i, w));
    if let Some(before) = at.checked_sub(1)
        && is(before, &["üstü", "üzeri", "above"])
        // "arsa üzerinde 4 kat" stands on the plot.
        && !before.checked_sub(1).is_some_and(|i| is(i, &["arsa", "parsel"]))
    {
        return Some(before..at);
    }
    if let Some(over) = at.checked_sub(2)
        && is(over, &["above", "over", "on top"])
        && is(over + 1, &["it", "them", "this", "that", "these", "of"])
    {
        return Some(over..at);
    }
    let ground = |i: usize| is(i, &["ground"]) && !is(i, BELOW);
    let level = ground(end + 1) || is(end + 1, &["the"]) && ground(end + 2);
    (is(end, &["above"]) && !level).then_some(end..end + 1)
}

/// The words around another number for a design: "üç dükkan yapabilir misin?".
const ASKING: &[&str] = &[
    "yap",
    "yapabilir",
    "yapalım",
    "yapın",
    "yapar",
    "mi",
    "mı",
    "misin",
    "mısın",
    "misiniz",
    "mısınız",
    "miyiz",
    "mıyız",
    "olsun",
    "olabilir",
    "olur",
    "mu",
    "lütfen",
    "istiyorum",
    "peki",
    "ama",
    "de",
    "da",
    "yerine",
    "toplam",
    "şimdi",
    "yeniden",
    "tekrar",
    "tasarla",
    "can",
    "could",
    "would",
    "you",
    "we",
    "i",
    "make",
    "it",
    "have",
    "there",
    "be",
    "with",
    "want",
    "need",
    "like",
    "to",
    "please",
    "instead",
    "of",
    "the",
    "design",
    "again",
    "should",
    "let",
    "s",
    "but",
    "ok",
    "and",
    "ve",
    "in",
    "on",
    "total",
    "now",
];
/// Whole words: "3 dükkanı" and "3 daireye" are about some that stand.
const DWELLING: &[&str] = &[
    "daire",
    "daireli",
    "konut",
    "flat",
    "flats",
    "apartments",
    "dwellings",
    "units",
];
const SHOP: &[&str] = &[
    "dükkan",
    "dükkanlı",
    "mağaza",
    "mağazalı",
    "shop",
    "shops",
    "store",
    "stores",
];

/// `brief` with the number of shops or dwellings that `text` wants instead, when that is all it
/// says: "üç dükkan yapabilir misin?", "8 yerine 10 daire olsun".
#[must_use]
pub fn with_other_numbers(text: &str, brief: &Brief) -> Option<Brief> {
    if !matches!(
        brief.building_type,
        BuildingType::Apartment | BuildingType::Estate
    ) {
        return None;
    }
    // "On" is ten in Turkish.
    [true, false].into_iter().find_map(|turkish| {
        let (tokens, texts) = tokens(text, turkish);
        let word = |i: usize, list: &[&str]| matches!(tokens.get(i), Some(Token::Word(w)) if list.contains(&w.as_str()));
        let mut out = brief.clone();
        let mut at = 0;
        while let Some(token) = tokens.get(at) {
            let place = BELOW.iter().find(|p| starts(&tokens, at, p));
            at += match token {
                Token::Number(value) => {
                    let unit = at + 1 + usize::from(word(at + 1, &["adet", "tane"]));
                    let (homes, shops) = (word(unit, DWELLING), word(unit, SHOP));
                    let end = if homes || shops { unit + 1 } else { at + 1 };
                    let old = word(end, &["yerine"])
                        || at >= 2 && word(at - 2, &["instead"]) && word(at - 1, &["of"]);
                    // "Bir dükkan yap" is one more of them.
                    let article = texts.get(at).is_some_and(|t| t == "bir");
                    if !old && (article || !homes && !shops) {
                        return None;
                    }
                    if homes && !old {
                        out.units = Some(whole(*value)?);
                    } else if shops && !old {
                        out.shops = Some(true);
                        out.shop_count = Some(whole(*value)?);
                    }
                    end - at
                }
                Token::Mark(',' | '.' | '?' | '!' | '\'' | '’') => 1,
                Token::Word(_) if word(at, ASKING) => 1,
                _ => place?.split(' ').count(),
            };
        }
        (out != *brief).then_some(out)
    })
}

/// Whether there are shops, which a block of dwellings has on its ground storey. `open` is true
/// when no word named the type.
fn shops(r: &mut Reader, open: bool) {
    let at: Vec<usize> = (0..r.tokens.len())
        .filter(|at| shop_at(&r.tokens, *at))
        .collect();
    if at.is_empty() {
        return;
    }
    let none = r.any(&["dükkansız", "mağazasız", "no shop", "without shop"]);
    r.brief.shops = Some(!none);
    for at in at {
        r.mark(at..at + 1, true);
    }
    r.any(BELOW);
    r.any(&["altı", "below", "underneath"]);
    if open && !none {
        r.brief.building_type = BuildingType::Apartment;
    }
}

/// Takes the number at `at` in with the unit that follows it.
fn quantity(r: &mut Reader, at: usize, value: f64) {
    // The 1 of 3+1 and the depth of a plot were read with the number before.
    if r.used.get(at) == Some(&true) {
        return;
    }
    let turkish = r.brief.language.as_deref() == Some("tr");
    if let Some((depth, end)) = plot_at(&r.tokens, at + 1, turkish) {
        r.brief.site = Some(SiteBrief {
            width: value,
            depth,
        });
        r.mark(at..end, true);
        return;
    }
    if shop_count(r, at, value) {
        return;
    }
    let tokens = &r.tokens;
    let next = at + 1;
    let before = |back: usize| at.checked_sub(back).and_then(|i| tokens.get(i));
    // 3+1: three bedrooms and a living room.
    if let (Some(Token::Mark('+')), Some(Token::Number(_))) =
        (tokens.get(next), tokens.get(next + 1))
    {
        let (count, from) = match (before(1), before(2)) {
            (Some(Token::Number(n)), _) => (*n, at - 1),
            (Some(Token::Word(w)), Some(Token::Number(n)))
                if ["adet", "tane"].contains(&w.as_str()) =>
            {
                (*n, at - 2)
            }
            _ => (1.0, at),
        };
        if value.fract() == 0.0 && (0.0..=8.0).contains(&value) {
            r.mix.push((whole(value).unwrap_or(0), count));
            r.mark(from..next + 2, true);
        }
        return;
    }
    match (before(1), before(2)) {
        // Ground + 4 storeys.
        (Some(Token::Mark('+')), Some(Token::Word(w)))
            if ["zemin", "ground", "z", "g"].contains(&w.as_str()) =>
        {
            r.brief.storeys = whole(value + 1.0);
            let kat = starts(tokens, next, "kat") || starts(tokens, next, "stor");
            r.mark(at - 2..next + usize::from(kat), true);
            return;
        }
        (Some(Token::Mark('+')), Some(Token::Number(_))) => return,
        (Some(Token::Word(w)), _) if w.starts_with("yüksekli") || w == "height" => {
            r.brief.storey_height = Some(value);
            let kat = at >= 2 && (starts(tokens, at - 2, "kat") || starts(tokens, at - 2, "stor"));
            r.mark(at - 1 - usize::from(kat)..next, true);
            return;
        }
        _ => {}
    }
    // "20 adet daire", "5-storey", "4 yeni blok": one word or mark may stand between.
    let far = || match tokens.get(next) {
        Some(Token::Number(_) | Token::Mark(',' | '.' | ';')) | None => None,
        Some(_) => unit_at(tokens, next + 1),
    };
    let Some((unit, end)) = unit_at(tokens, next).or_else(far) else {
        return;
    };
    let brief = &mut r.brief;
    let taken = match unit {
        Unit::Area => {
            brief.gross_area = Some(value).filter(|v| *v > 0.0);
            value > 0.0
        }
        _ => {
            let number = whole(value);
            // "5 odalı ev": the living room is one of them.
            let house = brief.building_type == BuildingType::House;
            let field = match unit {
                Unit::Bedrooms => &mut brief.bedrooms,
                Unit::Occupants => &mut brief.occupants,
                Unit::Dwellings => &mut brief.units,
                Unit::Buildings => &mut brief.buildings,
                Unit::Rooms if house => &mut brief.bedrooms,
                Unit::Rooms => &mut brief.main_rooms,
                _ => &mut brief.storeys,
            };
            if number.is_some() {
                *field = match unit {
                    Unit::Rooms if house => number.map(|n| n.saturating_sub(1).max(1)),
                    _ => number,
                };
            }
            number.is_some()
        }
    };
    if let (Unit::Storeys, true, Some(words)) = (unit, taken, above_the_ground(r, at, end)) {
        r.brief.storeys = whole(value + 1.0);
        r.mark(words, true);
    }
    r.mark(at..end, taken);
    if taken {
        r.units.push((unit, at..end));
    }
}

/// What the dwelling sizes and numbers mean for the type. `open` is true when no word named it.
fn dwellings(r: &mut Reader, open: bool) {
    use BuildingType as T;
    let (brief, mix) = (&mut r.brief, &r.mix);
    if brief.buildings.is_some_and(|n| n > 1) && brief.building_type == T::Apartment {
        brief.building_type = T::Estate;
    } else if open && (brief.units.is_some_and(|n| n > 1) || brief.storeys.is_some_and(|n| n > 3)) {
        brief.building_type = T::Apartment;
    }
    let total: f64 = mix.iter().map(|(_, n)| n).sum();
    match brief.building_type {
        T::House => {
            if let Some((bedrooms, _)) = mix.first() {
                brief.bedrooms = Some((*bedrooms).max(1));
            }
            brief.units = None;
        }
        T::Apartment | T::Estate => {
            brief.unit_mix = mix
                .iter()
                .map(|(bedrooms, n)| UnitShare {
                    bedrooms: (*bedrooms).min(4),
                    share: n / total,
                })
                .collect();
            if let (true, Some(bedrooms)) = (mix.is_empty(), brief.bedrooms.take()) {
                brief.unit_mix = vec![UnitShare {
                    bedrooms: bedrooms.min(4),
                    share: 1.0,
                }];
            }
            // "4 of 2+1 and 8 of 3+1" says how many there are.
            let counts = whole(total);
            if brief.units.is_none() && mix.iter().any(|(_, n)| *n > 1.0) {
                brief.units = counts;
            }
        }
        _ => {}
    }
}

/// The words that make a letter the form of a plan.
const SHAPED: &[&str] = &[
    "shape", "plan", "form", "şekl", "şekil", "biçim", "tip", "type",
];

/// The form of the plan, and whether the stairs are protected.
fn shape(r: &mut Reader) {
    for at in 0..r.tokens.len() {
        let Some(Token::Word(letter)) = r.tokens.get(at) else {
            continue;
        };
        let shape = match letter.as_str() {
            "l" => Shape::L,
            "u" => Shape::U,
            "t" => Shape::T,
            _ => continue,
        };
        // "L-shaped", "U planlı".
        let dash = matches!(r.tokens.get(at + 1), Some(Token::Mark(_)));
        let next = at + 1 + usize::from(dash);
        if SHAPED.iter().any(|w| starts(&r.tokens, next, w)) {
            r.mark(at..next + 1, true);
            r.brief.shape = shape;
        }
    }
    let court = r.any(&["courtyard", "inner court", "iç avlu", "avlu"]);
    // The court between the blocks is not one inside each of them.
    if court && r.brief.shape == Shape::Automatic && r.brief.layout != Some(Layout::Court) {
        r.brief.shape = Shape::Courtyard;
    }
    if r.any(&["linear", "bar shape", "doğrusal", "çubuk"]) && r.brief.shape == Shape::Automatic {
        r.brief.shape = Shape::Bar;
    }
    if r.any(&[
        "yangın merdiven",
        "korunumlu",
        "yangın güvenlik hol",
        "fire stair",
        "fire escape",
        "protected stair",
        "enclosed stair",
        "fire lobb",
    ]) {
        r.brief.protected_stairs = Some(true);
    }
}

fn roof_and_balconies(r: &mut Reader) {
    if r.any(&["düz çatı", "teras çatı", "flat roof"]) {
        r.brief.roof = Some(RoofKind::Flat);
    } else if r.any(&["beşik", "gable"]) {
        r.brief.roof = Some(RoofKind::Gable);
    } else if r.any(&[
        "kırma",
        "eğimli çatı",
        "pitched",
        "hipped",
        "hip roof",
        "sloped roof",
    ]) {
        r.brief.roof = Some(RoofKind::Pitched);
    }
    if r.any(&["balkonsuz", "no balcon", "without balcon"]) {
        r.brief.balconies = Some(false);
    } else if r.any(&["balkon", "balcon"]) {
        r.brief.balconies = Some(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences_in_both_languages_become_briefs() {
        let b = brief_from_text(
            "Bana 5 katlı, her katta asansörlü 20 daireli bir apartman tasarla, 2+1 ve 3+1",
            "en",
        );
        assert_eq!(
            (b.building_type, b.storeys, b.units, b.unit_mix.len()),
            (BuildingType::Apartment, Some(5), Some(20), 2)
        );
        assert_eq!(b.language.as_deref(), Some("tr"));
        let b = brief_from_text("İki katlı 180 m² villa, 4 yatak odalı, düz çatı", "en");
        assert_eq!(
            (b.building_type, b.storeys, b.gross_area, b.bedrooms, b.roof),
            (
                BuildingType::House,
                Some(2),
                Some(180.0),
                Some(4),
                Some(RoofKind::Flat)
            )
        );
        let b = brief_from_text(
            "A three-storey apartment building with 12 flats and no balconies on a 25 x 40 m plot",
            "tr",
        );
        assert_eq!(
            (b.building_type, b.storeys, b.units, b.balconies),
            (BuildingType::Apartment, Some(3), Some(12), Some(false))
        );
        assert_eq!(b.site.map(|s| (s.width, s.depth)), Some((25.0, 40.0)));
        let b = brief_from_text(
            "8 bloklu konut sitesi, her blok zemin+7 kat, 4 adet 1+1 ve 24 adet 3+1",
            "en",
        );
        assert_eq!(
            (b.building_type, b.buildings, b.storeys, b.units),
            (BuildingType::Estate, Some(8), Some(8), Some(28))
        );
        let b = brief_from_text("an office of 2.400 m2 on 4 floors for 150 people", "en");
        assert_eq!(
            (
                b.building_type,
                b.gross_area,
                b.storeys,
                b.occupants,
                b.language.as_deref()
            ),
            (
                BuildingType::Office,
                Some(2400.0),
                Some(4),
                Some(150),
                Some("en")
            )
        );
        let b = brief_from_text("on iki katlı otel, kat yüksekliği 3,3 m", "en");
        assert_eq!(
            (b.building_type, b.storeys, b.storey_height),
            (BuildingType::Hotel, Some(12), Some(3.3))
        );
        assert_eq!(
            brief_from_text("site on the hill, a home", "en").building_type,
            BuildingType::House
        );
        assert_eq!(brief_from_text("3+1 müstakil ev", "en").bedrooms, Some(3));
        for (text, storeys, rooms) in [
            ("1 storey primary school with 4 classrooms", 1, 4),
            ("3 storey primary school with 12 classrooms", 3, 12),
            ("3 katlı 12 derslikli ilkokul", 3, 12),
            ("2 katlı 14 odalı otel", 2, 14),
            ("a 2 storey clinic with 9 examination rooms", 2, 9),
            ("üç katlı ofis, 10 ofis odası", 3, 10),
        ] {
            let read = read(text, "en");
            assert_eq!(
                (read.brief.storeys, read.brief.main_rooms),
                (Some(storeys), Some(rooms)),
                "{text}"
            );
            assert_eq!(read.ignored, Vec::<String>::new(), "{text}");
        }
        let b = brief_from_text("60 yataklı otel", "en");
        assert_eq!((b.occupants, b.main_rooms), (Some(60), None));
        assert_eq!(
            brief_from_text("office with 50 desks", "en").occupants,
            Some(50)
        );
        let empty = brief_from_text("", "tr");
        assert_eq!(
            empty,
            Brief {
                language: Some("tr".to_owned()),
                ..Brief::default()
            }
        );
    }

    #[test]
    fn forms_and_protected_stairs_are_read() {
        use BuildingType::{Apartment, Hotel, House, Office, School};
        for (text, kind, shape, stairs) in [
            ("L şeklinde apartman", Apartment, Shape::L, None),
            ("avlulu ofis", Office, Shape::Courtyard, None),
            ("U planlı 12 derslikli okul", School, Shape::U, None),
            ("iç avlulu, U biçimli otel", Hotel, Shape::U, None),
            ("a hotel around a courtyard", Hotel, Shape::Courtyard, None),
            ("L-shaped house", House, Shape::L, None),
            ("U-shape school", School, Shape::U, None),
            ("T tipi ofis", Office, Shape::T, None),
            (
                "14 katlı yangın merdivenli apartman",
                Apartment,
                Shape::Automatic,
                Some(true),
            ),
            (
                "office with protected stairs",
                Office,
                Shape::Automatic,
                Some(true),
            ),
            ("lise", School, Shape::Automatic, None),
        ] {
            let r = read(text, "en");
            assert_eq!(
                (
                    r.brief.building_type,
                    r.brief.shape,
                    r.brief.protected_stairs
                ),
                (kind, shape, stairs),
                "{text}"
            );
            assert_eq!(r.ignored, Vec::<String>::new(), "{text}");
        }
        assert_eq!(
            read("beşik çatılı ev", "en").brief.roof,
            Some(RoofKind::Gable)
        );
    }

    #[test]
    fn shops_below_the_dwellings_are_read() {
        for (text, storeys, units, shops) in [
            ("altı dükkan olan 5 katlı apartman", Some(5), None, None),
            ("5 katlı apartman, altı dükkan", Some(5), None, None),
            ("altında dükkanlar olan 4 katlı bina", Some(4), None, None),
            ("zemin katta iki dükkan", None, None, Some(2)),
            (
                "zemin katında altı dükkan olan 5 katlı 20 daireli apartman",
                Some(5),
                Some(20),
                Some(6),
            ),
            ("2 adet dükkanlı 3 katlı bina", Some(3), None, Some(2)),
            ("6 dükkanlı bina", None, None, Some(6)),
            (
                "4-storey apartment building with shops on the ground floor",
                Some(4),
                None,
                None,
            ),
            (
                "5 storey block of flats with two ground floor shops",
                Some(5),
                None,
                Some(2),
            ),
            (
                "three storeys, 8 flats and 3 stores at street level",
                Some(3),
                Some(8),
                Some(3),
            ),
        ] {
            let r = read(text, "en");
            let b = &r.brief;
            assert_eq!(
                (b.building_type, b.storeys, b.units, b.shops, b.shop_count),
                (BuildingType::Apartment, storeys, units, Some(true), shops),
                "{text}"
            );
            assert_eq!(b.buildings, None, "{text}");
            assert_eq!(r.ignored, Vec::<String>::new(), "{text}");
        }
        let none = read("dükkansız 4 katlı apartman", "en").brief;
        assert_eq!(none.shops, Some(false));
        assert_eq!(read("4 storeys", "en").brief.shops, None);
    }

    #[test]
    fn storeys_above_the_ground_storey_are_counted_from_there() {
        for (text, storeys) in [
            ("Zeminde iki dükkan, üstünde 4 katta 8 daire", 5),
            ("zemin kat dükkan, üzerinde dört kat 8 daire", 5),
            (
                "2 shops on the ground floor, above them 4 storeys with 8 flats",
                5,
            ),
            ("two shops at street level and 4 storeys above, 8 flats", 5),
            ("4 storeys above the ground floor, 2 shops, 8 flats", 5),
            ("arsa üzerinde 4 katlı, zeminde iki dükkan, 8 daire", 4),
            ("4 storeys above ground with 2 shops and 8 flats", 4),
            ("zeminde iki dükkan olan 4 katlı 8 daireli apartman", 4),
        ] {
            let b = read(text, "en").brief;
            let said = (b.storeys, b.units, b.shop_count.is_some());
            assert_eq!(
                said,
                (Some(storeys), Some(8), !text.contains("zemin kat ")),
                "{text}"
            );
        }
    }

    #[test]
    fn another_number_of_shops_or_dwellings_is_read() {
        let brief = read("zeminde 2 dükkan olan 5 katlı 8 daireli apartman", "tr").brief;
        let other = |text| {
            let b = with_other_numbers(text, &brief)?;
            assert_eq!(b.storeys, Some(5));
            Some((b.shop_count?, b.units?))
        };
        for (text, numbers) in [
            ("üç dükkan yapabilir misin?", (3, 8)),
            ("Zeminde 3 dükkan olsun", (3, 8)),
            ("8 yerine 10 daire olsun", (2, 10)),
            ("8 daire yerine on daire yap", (2, 10)),
            ("can you make it three shops?", (3, 8)),
            ("10 flats instead of 8, please", (2, 10)),
        ] {
            assert_eq!(other(text), Some(numbers), "{text}");
        }
        for text in [
            "2 dükkan olsun",
            "3 dükkanı birleştir",
            "3 numaralı daireyi dükkan yap",
            "3. daireyi dükkan yap",
            "bir dükkan yap",
            "3 dükkana kapı ekle",
            "delete 3 shops",
            "her katta 3 daire olsun",
        ] {
            assert_eq!(other(text), None, "{text}");
        }
        let house = read("3 yatak odalı ev", "tr").brief;
        assert_eq!(with_other_numbers("üç dükkan olsun", &house), None);
    }

    #[test]
    fn the_side_of_the_street_is_read() {
        for (text, side) in [
            (
                "24 x 30 metre arsa, yol güneyde, zemin katta dükkanlar olan 4 katlı apartman",
                Side::South,
            ),
            ("2 katlı ev, arsanın kuzeyinde yol var", Side::North),
            ("doğu tarafı caddeye bakan 3 katlı apartman", Side::East),
            ("a two storey house with the street to the west", Side::West),
            (
                "an office building, the road runs along the east side",
                Side::East,
            ),
        ] {
            let r = read(text, "en");
            assert_eq!(r.brief.street, Some(side), "{text}");
        }
        let none = read(
            "4 storeys, shops at street level, a garden to the south",
            "en",
        );
        assert_eq!(none.brief.street, None);
    }

    #[test]
    fn villas_are_houses_on_a_site() {
        use Attached::{Row, Twin};
        for (text, buildings, attached) in [
            ("10 villalık site", 10, None),
            ("20 evlik site", 20, None),
            ("12 detached houses", 12, None),
            ("6 town houses", 6, Some(Row)),
            ("8 ikiz villa", 8, Some(Twin)),
            ("ikiz ev", 2, Some(Twin)),
            ("2 katlı 5 müstakil ev", 5, None),
        ] {
            let b = brief_from_text(text, "en");
            assert_eq!(
                (b.building_type, b.buildings, b.attached),
                (BuildingType::House, Some(buildings), attached),
                "{text}"
            );
        }
    }

    #[test]
    fn a_layout_and_a_turn_are_read() {
        use Layout::{Arc, Court, Zigzag};
        for (text, buildings, layout, turn) in [
            ("avlu etrafında 6 bloklu site", 6, Some(Court), None),
            (
                "zikzak yerleşimli 5 bloklu site, 15 derece dönük",
                5,
                Some(Zigzag),
                Some(15),
            ),
            ("8 detached houses along a crescent", 8, Some(Arc), None),
            (
                "an estate of 4 blocks turned 30 degrees clockwise",
                4,
                None,
                Some(-30),
            ),
        ] {
            let b = brief_from_text(text, "en");
            assert_eq!(
                (b.buildings, b.layout, b.turn),
                (Some(buildings), layout, turn),
                "{text}"
            );
            assert_eq!(b.shape, Shape::Automatic, "{text}");
        }
        // One building with a court is a form, and the slope of a roof is no turn.
        let one = brief_from_text("avlulu ofis, 30 derece eğimli çatı", "tr");
        assert_eq!((one.layout, one.turn), (None, None));
    }

    #[test]
    fn a_plot_and_its_neighbours_are_read() {
        use Attached::{Detached, Row, Twin};
        for (text, size, attached) in [
            ("8 e 20 arsaya bitişik nizam ev", (8.0, 20.0), Some(Row)),
            (
                "8x20 m parsel, ikiz nizam 2 katlı ev",
                (8.0, 20.0),
                Some(Twin),
            ),
            (
                "arsa 18'e 24 metre, 4 katlı apartman, ayrık nizam",
                (18.0, 24.0),
                Some(Detached),
            ),
            (
                "a terraced house on a plot of 7 by 22 m",
                (7.0, 22.0),
                Some(Row),
            ),
            (
                "a house between two neighbours, 6.5m x 20m",
                (6.5, 20.0),
                Some(Row),
            ),
            ("iki komşu arasında 8 x 20 ev", (8.0, 20.0), Some(Row)),
            ("4 storey apartment building on 20 × 30", (20.0, 30.0), None),
        ] {
            let b = brief_from_text(text, "en");
            assert_eq!(b.site.map(|s| (s.width, s.depth)), Some(size), "{text}");
            assert_eq!(
                (b.attached, b.buildings, b.occupants),
                (attached, None, None),
                "{text}"
            );
        }
        let b = brief_from_text("5 katlı apartman, arsa 18'e 24 metre", "tr");
        assert_eq!((b.storeys, b.units), (Some(5), None));
    }

    #[test]
    fn words_without_a_meaning_are_told() {
        let r = read(
            "0 storeys, a purple office for 40 people with 3 helipads",
            "en",
        );
        assert_eq!(r.brief.storeys, None);
        assert_eq!(r.understood, ["office", "40 people"]);
        assert_eq!(r.ignored, ["0 storeys", "purple", "3 helipads"]);
        let r = read("asdf qwerty", "en");
        assert_eq!((r.understood.len(), r.ignored.len()), (0, 1));
        // The names the panel gives the kinds.
        for text in [
            "Apartment building",
            "Housing estate",
            "Office building",
            "Health centre",
            "Public building",
            "Student residence",
            "Konut sitesi",
            "Ofis binası",
            "Sağlık merkezi",
            "Kamu binası",
            "Öğrenci yurdu",
        ] {
            let r = read(text, "tr");
            assert_eq!(r.ignored, Vec::<String>::new(), "{text}");
            assert_eq!(r.understood.len(), 1, "{text}");
        }
        let r = read("Bana 3 katlı 40 odalı bir otel tasarla lütfen", "en");
        assert_eq!((r.brief.storeys, r.brief.main_rooms), (Some(3), Some(40)));
        assert_eq!(r.ignored, Vec::<String>::new());
        // A clinic is not designed after its beds.
        assert_eq!(read("clinic with 20 beds", "en").ignored, ["20 beds"]);
    }
}
