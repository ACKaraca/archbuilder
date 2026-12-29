//! The analysis of a unit price: the labor, the material and the machines one unit of a work
//! takes, with their prices, and what is added for overhead and profit. The analysis stands in
//! the work item ([`crate::work_item`]) and gives its price. Times the quantities of the bill it
//! says what the whole building needs.

use std::collections::BTreeMap;

use arc_doc::Snapshot;
use serde::{Deserialize, Serialize};

use crate::defaults::turkish;
use crate::names::fold;
use crate::schedule::Cell;
use crate::work_item::{self, AMOUNT_RANGE, Line};

/// The longest text of one analysis.
pub const MAX_BYTES: u64 = 256 * 1024;
/// The most parts of one analysis.
pub const MOST_PARTS: usize = 200;
/// The most that is added for overhead and profit, in percent.
pub const MOST_PROFIT: f64 = 200.0;
/// What is added for overhead and profit when nobody says otherwise, in percent.
pub const USUAL_PROFIT: f64 = 25.0;
/// The longest text of a part, in characters.
const LONGEST: usize = 512;

/// What a part is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartKind {
    /// Hours of work.
    Labor,
    /// Something that is built in or used up.
    #[default]
    Material,
    /// Hours of a machine.
    Machine,
}

impl PartKind {
    /// Every kind in the order of an analysis.
    pub const ALL: [Self; 3] = [Self::Labor, Self::Material, Self::Machine];

    /// Its word in the document.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Labor => "labor",
            Self::Material => "material",
            Self::Machine => "machine",
        }
    }

    /// Its name in `language`.
    #[must_use]
    pub fn label(self, language: &str) -> &'static str {
        let (en, tr) = match self {
            Self::Labor => ("Labor", "İşçilik"),
            Self::Material => ("Material", "Malzeme"),
            Self::Machine => ("Machine", "Makine"),
        };
        if turkish(language) { tr } else { en }
    }
}

/// What one unit of a work takes of one thing.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Part {
    /// What it is.
    pub kind: PartKind,
    /// Its code in the list of prices; may be empty.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub code: String,
    /// Its name.
    pub name: String,
    /// The unit it is counted by, such as `h` or `kg`.
    pub unit: String,
    /// How much of it one unit of the work takes.
    pub amount: f64,
    /// The price of one unit of it.
    pub price: f64,
}

impl Part {
    /// What it adds to the price of the work.
    #[must_use]
    pub fn cost(&self) -> f64 {
        self.amount * self.price
    }

    /// What tells it from the others: its code, or its name without one, within its kind.
    #[must_use]
    pub fn key(&self) -> (PartKind, String) {
        let word = if self.code.trim().is_empty() {
            &self.name
        } else {
            &self.code
        };
        (self.kind, fold(word.trim()))
    }
}

/// The analysis of a unit price.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Analysis {
    /// What one unit of the work takes.
    pub parts: Vec<Part>,
    /// What is added for overhead and profit, in percent.
    pub profit: f64,
}

impl Default for Analysis {
    fn default() -> Self {
        Self {
            parts: Vec::new(),
            profit: USUAL_PROFIT,
        }
    }
}

/// An amount of money to the cent.
#[must_use]
pub fn cents(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

impl Analysis {
    /// The analysis the text of a record says.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }

    /// The text for the record; `None` when it cannot be kept.
    #[must_use]
    pub fn write(&self) -> Option<String> {
        serde_json::to_string(self)
            .ok()
            .filter(|t| self.sound() && t.len() as u64 <= MAX_BYTES)
    }

    /// Whether it can be kept: names, amounts and prices in their range.
    #[must_use]
    pub fn sound(&self) -> bool {
        let text = |t: &str| t.chars().count() <= LONGEST && !t.contains(char::is_control);
        let amount = |v: f64| (AMOUNT_RANGE.0..=AMOUNT_RANGE.1).contains(&v);
        self.parts.len() <= MOST_PARTS
            && (0.0..=MOST_PROFIT).contains(&self.profit)
            && self.parts.iter().all(|p| {
                !p.name.trim().is_empty()
                    && text(&p.name)
                    && text(&p.code)
                    && text(&p.unit)
                    && amount(p.amount)
                    && amount(p.price)
            })
            && amount(self.price())
    }

    /// What the parts of `kind` cost.
    #[must_use]
    pub fn cost(&self, kind: PartKind) -> f64 {
        let of = self.parts.iter().filter(|p| p.kind == kind);
        of.map(Part::cost).sum()
    }

    /// What all parts cost.
    #[must_use]
    pub fn direct(&self) -> f64 {
        self.parts.iter().map(Part::cost).sum()
    }

    /// The price of one unit of the work, to the cent.
    #[must_use]
    pub fn price(&self) -> f64 {
        cents(self.direct() * (1.0 + self.profit / 100.0))
    }
}

/// How much of one thing the whole bill needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Need {
    /// The thing with the amount of the whole bill and the price of the first analysis.
    pub part: Part,
    /// What it costs, without overhead and profit.
    pub cost: f64,
    /// Whether the analyses have more than one price for it.
    pub differs: bool,
    /// The work items that take it.
    pub items: Vec<arc_base::ObjectId>,
}

/// What the works of `lines` with an analysis need, by kind and then by code and name.
#[must_use]
pub fn needs(lines: &[Line]) -> Vec<Need> {
    let mut found: BTreeMap<(PartKind, String), Need> = BTreeMap::new();
    for line in lines {
        let (Some(analysis), Some(quantity)) = (&line.item.analysis, line.quantity) else {
            continue;
        };
        for part in &analysis.parts {
            let amount = part.amount * quantity;
            let need = found.entry(part.key()).or_insert_with(|| Need {
                part: Part {
                    amount: 0.0,
                    ..part.clone()
                },
                cost: 0.0,
                differs: false,
                items: Vec::new(),
            });
            need.part.amount += amount;
            need.cost += amount * part.price;
            need.differs |= (need.part.price - part.price).abs() > 1.0e-9;
            if need.items.last() != Some(&line.id) {
                need.items.push(line.id);
            }
        }
    }
    found.into_values().collect()
}

type Cells = Vec<(BTreeMap<&'static str, Cell>, Vec<arc_base::ObjectId>)>;

fn text(t: &str) -> Cell {
    if t.is_empty() {
        Cell::Empty
    } else {
        Cell::Text(t.to_owned())
    }
}

/// The rows of the analyses for a schedule: the parts of every work, then its overhead and
/// profit, so that the sum of a work is its price.
pub(crate) fn rows(snapshot: &Snapshot, language: &str) -> Cells {
    let mut out = Cells::new();
    for line in work_item::lines(snapshot) {
        let Some(analysis) = &line.item.analysis else {
            continue;
        };
        let work = format!("{} {}", line.item.code, line.item.description);
        let work = format!("{} ({})", work.trim(), line.item.unit);
        let mut parts: Vec<&Part> = analysis.parts.iter().collect();
        parts.sort_by_key(|p| p.kind);
        for p in parts {
            out.push((
                BTreeMap::from([
                    ("work", text(&work)),
                    ("kind", text(p.kind.label(language))),
                    ("code", text(&p.code)),
                    ("description", text(&p.name)),
                    ("unit", text(&p.unit)),
                    ("quantity", Cell::Number(p.amount)),
                    ("unit_price", Cell::Number(p.price)),
                    ("amount", Cell::Number(p.cost())),
                ]),
                vec![line.id],
            ));
        }
        let added = if turkish(language) {
            "Genel gider ve kâr"
        } else {
            "Overhead and profit"
        };
        out.push((
            BTreeMap::from([
                ("work", text(&work)),
                ("kind", text(added)),
                ("unit", text("%")),
                ("quantity", Cell::Number(analysis.profit)),
                ("amount", Cell::Number(analysis.price() - analysis.direct())),
            ]),
            vec![line.id],
        ));
    }
    out
}

/// The rows of what the whole bill needs, for a schedule.
pub(crate) fn need_rows(snapshot: &Snapshot, language: &str) -> Cells {
    needs(&work_item::lines(snapshot))
        .into_iter()
        .map(|n| {
            let price = if n.differs && n.part.amount > 0.0 {
                n.cost / n.part.amount
            } else {
                n.part.price
            };
            let cells = BTreeMap::from([
                ("kind", text(n.part.kind.label(language))),
                ("code", text(&n.part.code)),
                ("description", text(&n.part.name)),
                ("unit", text(&n.part.unit)),
                ("quantity", Cell::Number(n.part.amount)),
                ("unit_price", Cell::Number(price)),
                ("amount", Cell::Number(cents(n.cost))),
            ]);
            (cells, n.items)
        })
        .collect()
}
