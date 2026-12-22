//! A brief from a sentence, without a model: numbers with their units and the words of building
//! types, in English and Turkish.
//!
//! What the sentence does not say stays open in the brief, so an empty text gives the brief of the
//! usual house.

use crate::brief::{Brief, BuildingType, RoofKind, SiteBrief, UnitShare};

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
            "sağlık",
            "health",
            "poliklinik",
            "medical",
        ],
    ),
    (
        BuildingType::School,
        &[
            "okul",
            "ilkokul",
            "ortaokul",
            "lise",
            "school",
            "kreş",
            "kindergarten",
        ],
    ),
    (BuildingType::Office, &["ofis", "office", "büro"]),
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
    (
        BuildingType::Estate,
        &[
            "sitesi",
            "konut sites",
            "estate",
            "housing develop",
            "housing complex",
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
            "cottage",
            "bungalov",
            "bungalow",
        ],
    ),
];

/// What a number counts.
enum Unit {
    Area,
    Bedrooms,
    Occupants,
    Dwellings,
    Buildings,
    Storeys,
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
        &["blok", "blocks", "bina", "buildings", "houses"],
    ),
    (
        Unit::Storeys,
        &["kat", "storey", "story", "stories", "floor"],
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
];

const NUMBERS: &[(&str, f64)] = &[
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
fn number(text: &str) -> Option<f64> {
    let mut groups = text.split(['.', ',']);
    let first = groups.next()?;
    let rest: Vec<&str> = groups.collect();
    if !rest.is_empty() && first != "0" && rest.iter().all(|g| g.len() == 3) {
        return text.replace(['.', ','], "").parse().ok();
    }
    text.replace(',', ".").parse().ok()
}

/// `turkish` tells the number `on` from the English word.
fn tokens(text: &str, turkish: bool) -> Vec<Token> {
    let text = lower(text);
    let mut out = Vec::new();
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
            }
        } else if c.is_alphanumeric() {
            let mut word = String::new();
            while let Some(&d) = chars.peek() {
                if !d.is_alphanumeric() {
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
                }
                (Some((_, value)), _) => out.push(Token::Number(*value)),
                (None, _) => out.push(Token::Word(word)),
            }
        } else {
            if !c.is_whitespace() {
                out.push(Token::Mark(c));
            }
            chars.next();
        }
    }
    out
}

/// Whether the words at `at` start with `phrase` (one or two word starts).
fn starts(tokens: &[Token], at: usize, phrase: &str) -> bool {
    phrase.split(' ').enumerate().all(|(i, start)| {
        matches!(tokens.get(at + i), Some(Token::Word(w)) if
            // The two letters of "ev" start many other words.
            if start == "ev" { ["ev", "evi", "evin", "evim"].contains(&w.as_str()) } else { w.starts_with(start) })
    })
}

fn any(tokens: &[Token], phrases: &[&str]) -> bool {
    (0..tokens.len()).any(|at| phrases.iter().any(|p| starts(tokens, at, p)))
}

/// A whole number of at least 1.
fn whole(value: f64) -> Option<u32> {
    if value.fract() != 0.0 || !(1.0..=100_000.0).contains(&value) {
        return None;
    }
    format!("{value:.0}").parse().ok()
}

/// Reads what the text says about a building. Without a word for the language, names are in
/// `language` (`en`, `tr`).
#[must_use]
pub fn brief_from_text(text: &str, language: &str) -> Brief {
    let turkish = lower(text)
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| TURKISH.iter().any(|t| w.starts_with(t)))
        || text.contains(['ğ', 'ş', 'ı', 'İ', 'Ğ', 'Ş']);
    let tokens = tokens(text, turkish);
    let named = TYPES
        .iter()
        .find(|(kind, words)| {
            // "Site" is a plot in English and an estate in Turkish.
            any(&tokens, words)
                || (*kind == BuildingType::Estate && turkish && any(&tokens, &["site"]))
        })
        .map(|(kind, _)| *kind);
    let mut brief = Brief {
        building_type: named.unwrap_or_default(),
        language: Some(
            if turkish || language.starts_with("tr") {
                "tr"
            } else {
                "en"
            }
            .to_owned(),
        ),
        ..Brief::default()
    };
    let mut mix: Vec<(u32, f64)> = Vec::new();
    for (at, token) in tokens.iter().enumerate() {
        if let Token::Number(value) = token {
            quantity(&tokens, at, *value, &mut brief, &mut mix);
        }
    }
    dwellings(&mut brief, &mix, named.is_none());
    roof_and_balconies(&tokens, &mut brief);
    brief
}

/// Takes the number at `at` in with the unit that follows it.
fn quantity(tokens: &[Token], at: usize, value: f64, brief: &mut Brief, mix: &mut Vec<(u32, f64)>) {
    let next = at + 1;
    let before = |back: usize| at.checked_sub(back).and_then(|i| tokens.get(i));
    match (tokens.get(next), tokens.get(next + 1)) {
        // 3+1: three bedrooms and a living room.
        (Some(Token::Mark('+')), Some(Token::Number(_))) => {
            let count = match (before(1), before(2)) {
                (Some(Token::Number(n)), _) => *n,
                (Some(Token::Word(w)), Some(Token::Number(n)))
                    if ["adet", "tane"].contains(&w.as_str()) =>
                {
                    *n
                }
                _ => 1.0,
            };
            if value.fract() == 0.0 && (0.0..=8.0).contains(&value) {
                mix.push((whole(value).unwrap_or(0), count));
            }
            return;
        }
        // 20 x 30: the plot.
        (Some(Token::Word(x)), Some(Token::Number(depth))) if x == "x" => {
            brief.site = Some(SiteBrief {
                width: value,
                depth: *depth,
            });
            return;
        }
        (Some(Token::Mark('×' | '*')), Some(Token::Number(depth))) => {
            brief.site = Some(SiteBrief {
                width: value,
                depth: *depth,
            });
            return;
        }
        _ => {}
    }
    match (before(1), before(2)) {
        // Ground + 4 storeys.
        (Some(Token::Mark('+')), Some(Token::Word(w)))
            if ["zemin", "ground", "z", "g"].contains(&w.as_str()) =>
        {
            brief.storeys = whole(value + 1.0);
            return;
        }
        // The 1 of 3+1 and the depth of a plot were read with the number before.
        (Some(Token::Mark('+' | '×' | '*')), Some(Token::Number(_))) => return,
        (Some(Token::Word(x)), Some(Token::Number(_))) if x == "x" => return,
        (Some(Token::Word(w)), _) if w.starts_with("yüksekli") || w == "height" => {
            brief.storey_height = Some(value);
            return;
        }
        _ => {}
    }
    // "20 adet daire", "5-storey", "4 yeni blok": one word or mark may stand between.
    let kind = |i: usize| {
        UNITS
            .iter()
            .find(|(_, words)| words.iter().any(|p| starts(tokens, i, p)))
    };
    let far = || match tokens.get(next) {
        Some(Token::Number(_)) | None => None,
        Some(_) => kind(next + 1),
    };
    match kind(next).or_else(far).map(|(unit, _)| unit) {
        Some(Unit::Area) => brief.gross_area = Some(value),
        Some(Unit::Bedrooms) => brief.bedrooms = whole(value),
        Some(Unit::Occupants) => brief.occupants = whole(value),
        Some(Unit::Dwellings) => brief.units = whole(value),
        Some(Unit::Buildings) => brief.buildings = whole(value),
        Some(Unit::Storeys) => brief.storeys = whole(value),
        None => {}
    }
}

/// What the dwelling sizes and numbers mean for the type. `open` is true when no word named it.
fn dwellings(brief: &mut Brief, mix: &[(u32, f64)], open: bool) {
    use BuildingType as T;
    if brief.buildings.is_some_and(|n| n > 1)
        && matches!(brief.building_type, T::House | T::Apartment)
    {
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

fn roof_and_balconies(tokens: &[Token], brief: &mut Brief) {
    if any(tokens, &["düz çatı", "teras çatı", "flat roof"]) {
        brief.roof = Some(RoofKind::Flat);
    } else if any(
        tokens,
        &[
            "kırma",
            "eğimli çatı",
            "beşik",
            "pitched",
            "hipped",
            "sloped roof",
        ],
    ) {
        brief.roof = Some(RoofKind::Pitched);
    }
    if any(tokens, &["balkonsuz", "no balcon", "without balcon"]) {
        brief.balconies = Some(false);
    } else if any(tokens, &["balkon", "balcon"]) {
        brief.balconies = Some(true);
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
        let empty = brief_from_text("", "tr");
        assert_eq!(
            empty,
            Brief {
                language: Some("tr".to_owned()),
                ..Brief::default()
            }
        );
    }
}
