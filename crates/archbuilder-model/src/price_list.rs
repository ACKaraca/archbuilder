//! The price library of a project: lists of priced works read from files, and bills of quantities
//! kept as they were. A list has prices only; a kept bill has the quantity of each work as well.
//! The bill of the model ([`crate::work_item`]) is compared with any of them.

use std::collections::BTreeMap;

use arc_doc::Snapshot;
use serde::{Deserialize, Serialize};

use crate::names::{fold, same};
use crate::types::{self, project};
use crate::work_item::{self, AMOUNT_RANGE};
use crate::{schedule, spatial};

/// The longest text of all lists.
pub const MAX_BYTES: u64 = 8 * 1024 * 1024;
/// The most lists of a project and the most prices of a list.
pub const MOST: (usize, usize) = (30, 30_000);
/// The longest text in a list, in characters.
const LONGEST: usize = 2048;

/// The price of one work.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Price {
    /// Its code.
    #[serde(rename = "c")]
    pub code: String,
    /// What is done.
    #[serde(rename = "t", default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// The unit it is paid by.
    #[serde(rename = "u", default, skip_serializing_if = "String::is_empty")]
    pub unit: String,
    /// The price of one unit.
    #[serde(rename = "p")]
    pub price: f64,
    /// The quantity in a kept bill.
    #[serde(rename = "q", default, skip_serializing_if = "Option::is_none")]
    pub quantity: Option<f64>,
}

/// A list of prices or a kept bill.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PriceList {
    /// Its name.
    pub name: String,
    /// The day it was read or kept, as year-month-day.
    #[serde(default)]
    pub date: String,
    /// Its prices.
    pub prices: Vec<Price>,
}

/// The lists of the project in the order they came.
#[must_use]
pub fn all(snapshot: &Snapshot) -> Vec<PriceList> {
    spatial::project(snapshot)
        .and_then(|p| {
            let text = types::text(&p.values, project::PRICE_LISTS)?.to_owned();
            serde_json::from_str::<Vec<PriceList>>(&text).ok()
        })
        .unwrap_or_default()
}

/// Whether the project can keep `lists`: names apart, codes, and prices in their range.
#[must_use]
pub fn sound(lists: &[PriceList]) -> bool {
    let text = |t: &str| t.chars().count() <= LONGEST && !t.contains(char::is_control);
    let amount = |v: f64| (AMOUNT_RANGE.0..=AMOUNT_RANGE.1).contains(&v);
    let apart = |k: usize, l: &PriceList| lists.iter().skip(k + 1).all(|o| !same(&o.name, &l.name));
    lists.len() <= MOST.0
        && lists.iter().enumerate().all(|(k, l)| {
            !l.name.trim().is_empty()
                && text(&l.name)
                && text(&l.date)
                && l.prices.len() <= MOST.1
                && apart(k, l)
                && l.prices.iter().all(|p| {
                    !p.code.trim().is_empty()
                        && text(&p.code)
                        && text(&p.text)
                        && text(&p.unit)
                        && amount(p.price)
                        && p.quantity.is_none_or(amount)
                })
        })
}

/// The cells of the lines of a comma, semicolon or tab separated text.
#[must_use]
pub fn cells(text: &str) -> Vec<Vec<String>> {
    let head: String = text.lines().take(20).collect();
    let part = [';', '\t', ',']
        .into_iter()
        .max_by_key(|c| (head.matches(*c).count(), *c != ','))
        .unwrap_or(';');
    let (mut rows, mut row, mut cell) = (Vec::new(), Vec::new(), String::new());
    let mut quoted = false;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted || cell.is_empty() => quoted = !quoted,
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            '\r' if !quoted => {}
            c if c == part && !quoted => row.push(std::mem::take(&mut cell)),
            c => cell.push(if c.is_control() { ' ' } else { c }),
        }
    }
    row.push(cell);
    rows.push(row);
    rows
}

/// The number in `text`, a comma or a point before its decimals; `comma` says that the commas of
/// the file are decimal ones.
fn number(text: &str, comma: bool) -> Option<f64> {
    let digits: String = text
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, ',' | '.' | '-'))
        .collect();
    let (thousand, decimal) = if comma { ('.', ',') } else { (',', '.') };
    let plain = digits.replace(thousand, "").replace(decimal, ".");
    plain.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Whether the decimals of `text` come after a comma: it is the last mark of the number and not
/// one of thousands.
fn has_comma(text: &str) -> bool {
    text.rfind(',').is_some_and(|at| {
        let after = text[at + 1..].trim();
        let digits = after.chars().take_while(char::is_ascii_digit).count();
        text.rfind('.').is_none_or(|point| point < at) && (digits != 3 || text.contains('.'))
    })
}

/// The words over the columns of a list: code, description, unit and price.
const WORDS: [&[&str]; 4] = [
    &["poz", "code", "kod", "item", "no", "sıra"],
    &[
        "tanım",
        "açıklama",
        "description",
        "cinsi",
        "imalat",
        "adı",
        "work",
    ],
    &["birim", "birimi", "ölçü birimi", "unit"],
    &["fiyat", "price", "rate", "cost", "tutar"],
];

/// The columns of a list by the words in its heading.
fn heading(row: &[String]) -> Option<[Option<usize>; 4]> {
    let mut found = [None; 4];
    // The price first: `birim fiyat` is no unit.
    for want in [3, 2, 1, 0] {
        let words = WORDS.get(want)?;
        let mut at = None;
        for word in *words {
            let hit = row.iter().position(|cell| {
                let cell = fold(cell);
                let taken = |k: usize| found.contains(&Some(k));
                let k = row.iter().position(|c| fold(c) == cell);
                !k.is_some_and(taken)
                    && if want == 2 || want == 0 {
                        cell.split_whitespace().next().is_some_and(|w| {
                            w.trim_matches(|c: char| !c.is_alphanumeric()) == fold(word)
                        })
                    } else {
                        cell.contains(&fold(word))
                    }
            });
            at = at.or(hit);
        }
        if let Some(slot) = found.get_mut(want) {
            *slot = at;
        }
    }
    (found[0].is_some() && found[3].is_some()).then_some(found)
}

/// The prices in the `rows` of a table: by the words in its heading, else the code first, then
/// the description and the unit, and the price in the last column.
#[must_use]
pub fn read(rows: &[Vec<String>]) -> Vec<Price> {
    let named = rows
        .iter()
        .take(30)
        .enumerate()
        .find_map(|(k, row)| Some((k + 1, heading(row)?)));
    let (from, columns) = named.unwrap_or((0, [Some(0), Some(1), Some(2), None]));
    let price_of = |row: &[String]| -> Option<String> {
        match columns[3] {
            Some(k) => row.get(k).cloned(),
            None => row
                .get(3..)?
                .iter()
                .rev()
                .find(|c| !c.trim().is_empty())
                .cloned(),
        }
    };
    let rows: Vec<&Vec<String>> = rows.iter().skip(from).collect();
    let comma = rows
        .iter()
        .filter_map(|r| price_of(r))
        .any(|t| has_comma(&t));
    let mut seen = std::collections::BTreeSet::new();
    rows.into_iter()
        .filter_map(|row| {
            let cell = |k: usize| {
                let text = columns.get(k).copied().flatten().and_then(|k| row.get(k));
                let text = text.map_or("", |t| t.trim());
                let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
                joined.chars().take(LONGEST).collect::<String>()
            };
            let price = number(&price_of(row)?, comma)?;
            let code = cell(0);
            (!code.is_empty()
                && (AMOUNT_RANGE.0..=AMOUNT_RANGE.1).contains(&price)
                && seen.insert(fold(&code)))
            .then(|| Price {
                code,
                text: cell(1),
                unit: cell(2),
                price,
                quantity: None,
            })
        })
        .take(MOST.1)
        .collect()
}

/// The bill of the model as a list to keep.
#[must_use]
pub fn of_bill(snapshot: &Snapshot) -> Vec<Price> {
    let clean = |t: &str| t.replace(char::is_control, " ");
    work_item::lines(snapshot)
        .into_iter()
        .filter(|l| !l.item.code.is_empty())
        .map(|l| Price {
            code: clean(&l.item.code),
            text: clean(&l.item.description),
            unit: clean(&l.item.unit),
            price: l.item.price,
            quantity: Some(l.quantity.unwrap_or(0.0)),
        })
        .collect()
}

/// A work in the bill of the model beside the same one in other lists.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Compared {
    /// Its code.
    pub code: String,
    /// What is done.
    pub text: String,
    /// The unit it is paid by.
    pub unit: String,
    /// The quantity and the amount in the bill; none for a work that is no longer in it.
    pub now: Option<(f64, f64)>,
    /// The quantity and the amount in each list; none where the list does not have it. A list
    /// without quantities takes that of the bill.
    pub lists: Vec<Option<(f64, f64)>>,
}

fn cents(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// The bill of the model beside `lists`, by code. A work only a kept bill has comes too, one only
/// a price list has does not.
#[must_use]
pub fn compare(snapshot: &Snapshot, lists: &[&PriceList]) -> Vec<Compared> {
    let mut out: Vec<Compared> = work_item::lines(snapshot)
        .into_iter()
        .map(|l| Compared {
            now: Some((l.quantity.unwrap_or(0.0), l.amount().unwrap_or(0.0))),
            code: l.item.code,
            text: l.item.description,
            unit: l.item.unit,
            lists: vec![None; lists.len()],
        })
        .collect();
    let mut places: BTreeMap<String, usize> = out
        .iter()
        .enumerate()
        .map(|(k, c)| (fold(&c.code), k))
        .collect();
    for (n, list) in lists.iter().enumerate() {
        for price in &list.prices {
            let place = places.get(&fold(&price.code)).copied();
            let k = match (place, price.quantity) {
                (Some(k), _) => k,
                (None, Some(_)) => {
                    out.push(Compared {
                        code: price.code.clone(),
                        text: price.text.clone(),
                        unit: price.unit.clone(),
                        now: None,
                        lists: vec![None; lists.len()],
                    });
                    places.insert(fold(&price.code), out.len() - 1);
                    out.len() - 1
                }
                (None, None) => continue,
            };
            let Some(line) = out.get_mut(k) else {
                continue;
            };
            let quantity = price.quantity.or(line.now.map(|n| n.0)).unwrap_or(0.0);
            if let Some(slot) = line.lists.get_mut(n) {
                *slot = Some((quantity, cents(quantity * price.price)));
            }
        }
    }
    out.sort_by(|a, b| schedule::natural(&a.code, &b.code));
    out
}

/// The sums of a comparison: that of the bill, and for each list its own and how many works of
/// the bill it has no price for.
#[must_use]
pub fn sums(lines: &[Compared], lists: usize) -> (f64, Vec<(f64, usize)>) {
    let now = lines.iter().filter_map(|l| l.now).map(|n| n.1).sum();
    let each = (0..lists)
        .map(|k| {
            let at = |l: &Compared| l.lists.get(k).copied().flatten();
            let sum = lines.iter().filter_map(at).map(|n| n.1).sum();
            let missing = lines
                .iter()
                .filter(|l| l.now.is_some() && at(l).is_none())
                .count();
            (sum, missing)
        })
        .collect();
    (now, each)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]
    use super::*;

    #[test]
    fn a_list_is_read_with_the_marks_of_its_numbers() {
        let turkish = "\u{feff}2027 Fiyatları;;;\r\nPoz No;Yapılan işin cinsi;Birimi;Birim Fiyatı\r\n\
                       15.150.1005;\"Beton, C30/37\";m³;3.450,75\r\n15.180.1003;Kalıp;m²;1.250,00\r\n\
                       Not;;;\r\n";
        let read_turkish = read(&cells(turkish));
        assert_eq!(read_turkish.len(), 2);
        assert_eq!(read_turkish[0].code, "15.150.1005");
        assert_eq!(read_turkish[0].text, "Beton, C30/37");
        assert_eq!(read_turkish[0].unit, "m³");
        assert!((read_turkish[0].price - 3450.75).abs() < 1.0e-9);
        assert!((read_turkish[1].price - 1250.0).abs() < 1.0e-9);
        // Without a heading, and with points before the decimals.
        let plain = "A-1,Concrete,m3,\"1,250.50\"\nA-2,Formwork,m2,75\nA-2,Again,m2,80\n";
        let plain = read(&cells(plain));
        assert_eq!(plain.len(), 2);
        assert!((plain[0].price - 1250.5).abs() < 1.0e-9);
        assert!((plain[1].price - 75.0).abs() < 1.0e-9);
        assert!(read(&cells("nothing of use")).is_empty());
    }
}
