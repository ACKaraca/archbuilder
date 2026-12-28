//! Room colour schemes: the view setting `color_scheme` of a plan names what colours the rooms,
//! and the legend gives each distinct value of the storey, or each range of a measure, its colour.
//!
//! The other settings are `color_scheme.bands` (the numbers between two ranges, in base units,
//! separated by `;`), `color_scheme.colors` (one line per own colour: the key of its entry, a tab
//! and `#rrggbb`) and `color_scheme.legend` (`x,y`: the upper left corner of the legend on the
//! sheet, in millimeters). What cannot be read is as if it were not set.

use std::collections::BTreeMap;

use arc_base::{Color, ObjectId};
use arc_doc::Snapshot;

use crate::expr::Evaluated;
use crate::schedule::{self, Category, Cell, Measure};
use crate::units::UnitSettings;
use crate::{parameter, spatial, variable, view_settings};

/// The view setting that names the scheme.
pub const VIEW_SETTING: &str = "color_scheme";
/// The view setting of the numbers between the ranges.
pub const BANDS: &str = "color_scheme.bands";
/// The view setting of the own colours.
pub const COLORS: &str = "color_scheme.colors";
/// The view setting of the place of the legend on the sheet.
pub const LEGEND: &str = "color_scheme.legend";
/// The most numbers between ranges.
pub const MAX_BANDS: usize = 20;

/// The colours, in the order the sorted values take them; a thirteenth value starts again.
const PALETTE: [[f32; 3]; 12] = [
    [0.90, 0.35, 0.30],
    [0.25, 0.55, 0.85],
    [0.35, 0.70, 0.35],
    [0.95, 0.65, 0.15],
    [0.60, 0.40, 0.75],
    [0.15, 0.70, 0.70],
    [0.90, 0.50, 0.70],
    [0.60, 0.65, 0.20],
    [0.55, 0.35, 0.25],
    [0.45, 0.50, 0.60],
    [0.95, 0.80, 0.30],
    [0.30, 0.35, 0.70],
];
/// The colours of the lowest and the highest range.
const RAMP: [[f32; 3]; 2] = [[0.98, 0.86, 0.45], [0.08, 0.32, 0.55]];
/// How much of the colour shows over the paper.
const OPACITY: f32 = 0.35;
/// The most distinct numbers without a unit that are coloured one by one.
const FEW: usize = 12;

/// What the rooms are coloured by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum By {
    /// The room's name.
    Name,
    /// The room's department.
    Department,
    /// A column of the room schedule.
    Field(&'static str),
    /// A project parameter.
    Parameter(ObjectId),
}

impl By {
    /// The word kept in the view.
    #[must_use]
    pub fn word(&self) -> String {
        match self {
            Self::Name => "name".to_owned(),
            Self::Department => "department".to_owned(),
            Self::Field(key) => (*key).to_owned(),
            Self::Parameter(id) => format!("parameter:{id}"),
        }
    }

    /// The scheme named by `word`.
    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        if let Some(id) = word.strip_prefix("parameter:") {
            return id.parse().ok().map(Self::Parameter);
        }
        match word {
            "name" => Some(Self::Name),
            "department" => Some(Self::Department),
            _ => fields().find(|key| *key == word).map(Self::Field),
        }
    }

    /// What the value measures.
    #[must_use]
    pub fn measure(&self) -> Measure {
        match self {
            Self::Field(key) => {
                schedule::column(Category::Rooms, key).map_or(Measure::Text, |c| c.measure)
            }
            _ => Measure::Text,
        }
    }
}

/// The columns of the room schedule a scheme can take, without the name and the department.
pub fn fields() -> impl Iterator<Item = &'static str> {
    // On one plan every room has the same storey and building.
    Category::Rooms
        .columns()
        .iter()
        .map(|c| c.key)
        .filter(|key| {
            !matches!(
                *key,
                "name" | "department" | "storey" | "building" | schedule::COUNT
            )
        })
}

/// How a plan colours its rooms.
#[derive(Debug, Clone, PartialEq)]
pub struct Scheme {
    /// What colours them.
    pub by: By,
    /// The numbers between two ranges, rising, in base units; empty for ranges by themselves.
    pub bands: Vec<f64>,
    /// The own colours by the key of their entry.
    pub colors: BTreeMap<String, Color>,
    /// The upper left corner of the legend on the sheet, in millimeters; `None` for right of the
    /// drawing.
    pub place: Option<[f64; 2]>,
}

/// One line of the legend.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// What an own colour is kept by; it stays the same in every language.
    pub key: String,
    /// The value the rooms share, as written in the legend.
    pub value: String,
    /// Their colour.
    pub color: Color,
    /// The rooms.
    pub rooms: Vec<ObjectId>,
}

/// The rising numbers written in `text`.
#[must_use]
pub fn bands(text: &str) -> Option<Vec<f64>> {
    let out: Vec<f64> = text
        .split(';')
        .map(|v| v.trim().parse().ok().filter(|v: &f64| v.is_finite()))
        .collect::<Option<_>>()?;
    (out.len() <= MAX_BANDS && out.is_sorted_by(|a, b| a < b)).then_some(out)
}

/// The colour written as `#rrggbb`.
#[must_use]
pub fn color_of(text: &str) -> Option<Color> {
    let [r, g, b] = crate::graphics::parse_color(text)?;
    Some(Color::from_srgb8([r, g, b, 255]))
}

/// The own colours as the setting keeps them.
#[must_use]
pub fn colors_text(colors: &BTreeMap<String, Color>) -> String {
    let lines: Vec<String> = colors
        .iter()
        .map(|(key, c)| {
            let [r, g, b, _] = c.to_srgb8();
            format!("{key}\t#{r:02x}{g:02x}{b:02x}")
        })
        .collect();
    lines.join("\n")
}

/// The scheme of the plan view `view`, when it has one.
#[must_use]
pub fn of_view(snapshot: &Snapshot, view: ObjectId) -> Option<Scheme> {
    let get = |key| view_settings::of_view(snapshot, view, key);
    let by = By::parse(&get(VIEW_SETTING)?)?;
    let colors = get(COLORS).unwrap_or_default();
    Some(Scheme {
        by,
        bands: get(BANDS).and_then(|t| bands(&t)).unwrap_or_default(),
        colors: colors
            .lines()
            .filter_map(|line| {
                let (key, color) = line.rsplit_once('\t')?;
                Some((key.to_owned(), color_of(color)?))
            })
            .collect(),
        place: get(LEGEND).and_then(|t| {
            let (x, y) = t.split_once(',')?;
            let read = |v: &str| v.parse().ok().filter(|v: &f64| v.is_finite());
            Some([read(x)?, read(y)?])
        }),
    })
}

/// The value of every room of `storey` for `by`, with what it measures.
fn values(snapshot: &Snapshot, storey: ObjectId, by: &By) -> Vec<(ObjectId, Cell)> {
    let entries = crate::room::of_storey(snapshot, storey);
    let text = |t: Option<String>| t.map_or(Cell::Empty, Cell::Text);
    match by {
        By::Name => entries
            .into_iter()
            .map(|e| (e.id, text(Some(e.room.name))))
            .collect(),
        By::Department => entries
            .into_iter()
            .map(|e| (e.id, text(e.room.department)))
            .collect(),
        By::Field(key) => schedule::room_cells(snapshot, storey, key),
        By::Parameter(id) => {
            let variables = variable::evaluate(snapshot).unwrap_or_default();
            entries
                .into_iter()
                .filter_map(|e| {
                    let object = spatial::get(snapshot, e.id)?;
                    let rows = parameter::evaluate(snapshot, &object, &variables).ok()?;
                    let row = rows.into_iter().find(|r| r.parameter.id == *id)?;
                    row.stored.as_ref()?;
                    let cell = match row.value {
                        Evaluated::Number(v) => Cell::Number(v),
                        Evaluated::Bool(b) => Cell::Bool(b),
                        Evaluated::Text(t) => Cell::Text(t),
                    };
                    Some((e.id, cell))
                })
                .collect()
        }
    }
}

/// The numbers between ranges that split `from..=to` into about five, at round numbers of a unit
/// that is `scale` base units.
pub(crate) fn round_bands(from: f64, to: f64, scale: f64) -> Vec<f64> {
    let (from, to) = (from / scale, to / scale);
    let raw = (to - from) / 5.0;
    if !raw.is_finite() || raw <= 1.0e-9 {
        return Vec::new();
    }
    let ten = 10.0_f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|k| k * ten)
        .find(|s| *s >= raw)
        .unwrap_or(10.0 * ten);
    let first = (from / step).floor() + 1.0;
    (0..MAX_BANDS)
        .map(|n| {
            #[allow(clippy::cast_precision_loss, reason = "a small count")]
            let at = (first + n as f64) * step;
            at
        })
        .take_while(|v| *v < to)
        .map(|v| v * scale)
        .collect()
}

/// The legend of the rooms on `storey`: by value, or by range for a measure. A room without a
/// value stays uncoloured, and a range without rooms is left out.
#[must_use]
pub fn legend(
    snapshot: &Snapshot,
    storey: ObjectId,
    scheme: &Scheme,
    separator: char,
) -> Vec<Entry> {
    let values = values(snapshot, storey, &scheme.by);
    let mut numbers: Vec<f64> = values
        .iter()
        .filter_map(|(_, c)| match c {
            Cell::Number(v) if v.is_finite() => Some(*v),
            _ => None,
        })
        .collect();
    numbers.sort_by(f64::total_cmp);
    numbers.dedup_by(|a, b| schedule::plain(*a) == schedule::plain(*b));
    let measure = scheme.by.measure();
    let units = spatial::unit_settings(snapshot);
    let ranged = !scheme.bands.is_empty()
        || matches!(measure, Measure::Length | Measure::Area | Measure::Volume)
        || numbers.len() > FEW;
    let mut out = if let (true, Some(low), Some(high)) = (ranged, numbers.first(), numbers.last()) {
        let unit = schedule::unit_of(&units, measure);
        let bands = if scheme.bands.is_empty() {
            round_bands(*low, *high, unit.map_or(1.0, |u| u.scale))
        } else {
            scheme.bands.clone()
        };
        ranges(&values, &bands, (&units, measure), separator)
    } else {
        distinct(snapshot, &values, separator)
    };
    for entry in &mut out {
        if let Some(own) = scheme.colors.get(&entry.key) {
            entry.color = Color::new(own.r, own.g, own.b, OPACITY);
        }
    }
    out
}

fn distinct(snapshot: &Snapshot, cells: &[(ObjectId, Cell)], separator: char) -> Vec<Entry> {
    let turkish = spatial::language(snapshot) == Some("tr");
    let mut order: Vec<(String, String, f64, Vec<ObjectId>)> = Vec::new();
    for (id, cell) in cells {
        let key = cell.display();
        if key.trim().is_empty() {
            continue;
        }
        if let Some(found) = order.iter_mut().find(|(k, ..)| *k == key) {
            found.3.push(*id);
            continue;
        }
        let (value, rank) = match cell {
            Cell::Number(v) => (key.replace('.', &separator.to_string()), *v),
            Cell::Bool(b) => {
                let word = match (turkish, b) {
                    (true, true) => "Evet",
                    (true, false) => "Hayır",
                    (false, true) => "Yes",
                    (false, false) => "No",
                };
                (word.to_owned(), 0.0)
            }
            _ => (key.clone(), 0.0),
        };
        order.push((key, value, rank, vec![*id]));
    }
    order.sort_by(|a, b| a.2.total_cmp(&b.2).then_with(|| a.0.cmp(&b.0)));
    order
        .into_iter()
        .zip(PALETTE.iter().cycle())
        .map(|((key, value, _, rooms), [r, g, b])| Entry {
            key,
            value,
            color: Color::new(*r, *g, *b, OPACITY),
            rooms,
        })
        .collect()
}

fn ranges(
    cells: &[(ObjectId, Cell)],
    bands: &[f64],
    (units, measure): (&UnitSettings, Measure),
    separator: char,
) -> Vec<Entry> {
    let unit = schedule::unit_of(units, measure);
    let written = |v: f64| {
        schedule::plain(v / unit.map_or(1.0, |u| u.scale)).replace('.', &separator.to_string())
    };
    let symbol = unit.map_or_else(String::new, |u| format!(" {}", u.symbol));
    (0..=bands.len())
        .filter_map(|n| {
            let low = n.checked_sub(1).and_then(|n| bands.get(n)).copied();
            let high = bands.get(n).copied();
            let rooms: Vec<ObjectId> = cells
                .iter()
                .filter(|(_, c)| {
                    matches!(c, Cell::Number(v)
                        if low.is_none_or(|l| *v >= l) && high.is_none_or(|h| *v < h))
                })
                .map(|(id, _)| *id)
                .collect();
            if rooms.is_empty() {
                return None;
            }
            let value = match (low, high) {
                (Some(l), Some(h)) => format!("{} – {}{symbol}", written(l), written(h)),
                (Some(l), None) => format!("≥ {}{symbol}", written(l)),
                (None, Some(h)) => format!("< {}{symbol}", written(h)),
                // Every room has the same measure.
                (None, None) => cells.iter().find_map(|(_, c)| match c {
                    Cell::Number(v) => Some(format!(
                        "{}{symbol}",
                        schedule::number_text(units, measure, *v, separator)
                    )),
                    _ => None,
                })?,
            };
            #[allow(clippy::cast_precision_loss, reason = "a small count")]
            let t = n as f32 / bands.len().max(1) as f32;
            let [[a, b, c], [x, y, z]] = RAMP;
            Some(Entry {
                key: format!(
                    "{}..{}",
                    low.map(schedule::plain).unwrap_or_default(),
                    high.map(schedule::plain).unwrap_or_default()
                ),
                value,
                color: Color::new(a + (x - a) * t, b + (y - b) * t, c + (z - c) * t, OPACITY),
                rooms,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_split_at_round_numbers() {
        assert_eq!(
            round_bands(6.2, 31.0, 1.0),
            vec![10.0, 15.0, 20.0, 25.0, 30.0]
        );
        assert_eq!(round_bands(2.0, 2.0, 1.0), Vec::<f64>::new());
        // Square feet: round in the unit of the project.
        let feet = round_bands(10.0, 40.0, 0.092_903_04);
        assert!((feet[0] / 0.092_903_04 - 200.0).abs() < 1.0e-6, "{feet:?}");
        assert_eq!(bands("10; 20;40"), Some(vec![10.0, 20.0, 40.0]));
        assert_eq!(bands("20;10"), None);
        assert_eq!(bands("x"), None);
    }

    #[test]
    fn a_scheme_is_found_by_its_word() {
        for by in [By::Name, By::Department, By::Field("area")] {
            assert_eq!(By::parse(&by.word()), Some(by));
        }
        assert_eq!(By::parse("storey"), None);
        assert_eq!(By::parse("smell"), None);
    }
}
