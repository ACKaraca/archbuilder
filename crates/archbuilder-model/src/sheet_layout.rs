//! The layout of a schedule on a sheet: the table as a grid of text with the width of each column
//! and the extent the item takes, in sheet millimeters. The published sheet draws from this
//! layout (the sheet items of `archbuilder-io`) and the sheet commands measure with it, so an item is
//! kept inside the frame by the size it is drawn at.

use crate::schedule::{self, Cell, Schedule, Table};
use crate::sheet::{self, Item, ItemKind};
use crate::spatial;
use arc_doc::Snapshot;

/// The most characters of a value on a sheet; longer text is cut.
pub const MAX_VALUE_CHARS: usize = 48;

/// The text cut to [`MAX_VALUE_CHARS`] characters.
#[must_use]
pub fn cut(text: &str) -> String {
    text.chars().take(MAX_VALUE_CHARS).collect()
}

/// The height of a table row, in millimeters.
pub const ROW: f64 = 5.0;
/// The height of the schedule's name above the table, in millimeters.
pub const TITLE: f64 = 7.0;
/// The text height of a table, in millimeters.
pub const TEXT: f64 = 2.5;
/// The width of one character of table text, in millimeters.
pub const CHAR: f64 = 1.6;
/// The padding of a cell, in millimeters.
pub const PAD: f64 = 3.0;
/// The gap between two columns of one schedule, in millimeters.
pub const GAP: f64 = 6.0;
/// The most columns a schedule is split into.
const MAX_BLOCKS: usize = 64;

/// A schedule laid out as a grid of text: the header and the body rows of each block.
#[derive(Debug, Clone, PartialEq)]
pub struct Grid {
    /// The width of each table column, in millimeters.
    pub widths: Vec<f64>,
    /// The header cells.
    pub header: Vec<String>,
    /// The body rows of each block, in order; the last block ends with the total row.
    pub blocks: Vec<Vec<Vec<String>>>,
}

/// The headers of the built-in columns on paper: key, English, Turkish (the texts of the schedule
/// panel's catalog; the file writer has no catalog of its own).
const HEADERS: [(&str, &str, &str); 26] = [
    ("scheme", "Area scheme", "Alan şeması"),
    ("usage", "Use", "Kullanım"),
    ("area", "Area", "Alan"),
    ("base_finish", "Base finish", "Süpürgelik"),
    ("ceiling_finish", "Ceiling finish", "Tavan kaplaması"),
    ("count", "Count", "Adet"),
    ("department", "Department", "Birim"),
    ("floor_finish", "Floor finish", "Zemin kaplaması"),
    ("gross_area", "Gross area", "Brüt alan"),
    ("gross_volume", "Gross volume", "Brüt hacim"),
    ("height", "Height", "Yükseklik"),
    ("length", "Length", "Uzunluk"),
    ("mark", "Mark", "İşaret"),
    ("name", "Name", "Ad"),
    ("number", "Number", "Numara"),
    ("operation", "Operation", "Açılış"),
    ("perimeter", "Perimeter", "Çevre"),
    ("side_area", "Side area", "Yan yüz alanı"),
    ("sill", "Sill", "Denizlik"),
    ("storey", "Storey", "Kat"),
    ("thickness", "Thickness", "Kalınlık"),
    ("type", "Type", "Tür"),
    ("volume", "Volume", "Hacim"),
    ("wall", "Wall", "Duvar"),
    ("wall_finish", "Wall finish", "Duvar kaplaması"),
    ("width", "Width", "Genişlik"),
];

/// The header of the column `key` in `language` (`tr` for Turkish, else English).
pub fn header(key: &str, language: &str) -> String {
    HEADERS.iter().find(|(k, ..)| *k == key).map_or_else(
        || title_case(key),
        |(_, en, tr)| {
            if language.to_ascii_lowercase().starts_with("tr") {
                (*tr).to_owned()
            } else {
                (*en).to_owned()
            }
        },
    )
}

fn title_case(key: &str) -> String {
    let mut out = String::new();
    for (i, word) in key.split('_').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out
}

/// The text of a cell with `separator` as the decimal separator of a number.
#[must_use]
pub fn cell_text(cell: &Cell, separator: char) -> String {
    let text = cell.display();
    if separator != '.' && matches!(cell, Cell::Number(_)) {
        text.replace('.', &separator.to_string())
    } else {
        text
    }
}

/// The rows that fit one column of `height` millimeters, at least one.
#[must_use]
pub fn rows_per_block(height: f64) -> usize {
    let fit = ((height - TITLE - ROW) / ROW).floor();
    if fit.is_finite() && fit >= 1.0 {
        // The height is bounded by the sheet, so the cast cannot overflow.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a small positive count"
        )]
        let n = fit.min(100_000.0) as usize;
        n
    } else {
        1
    }
}

/// The grid of `table` split into columns of at most `height` millimeters, with the total row.
#[must_use]
pub fn grid(
    table: &Table,
    height: f64,
    separator: char,
    language: &str,
    total_label: &str,
) -> Grid {
    let header: Vec<String> = table
        .columns
        .iter()
        .map(|c| header(&c.key, language))
        .collect();
    let mut rows: Vec<Vec<String>> = table
        .rows
        .iter()
        .map(|r| r.cells.iter().map(|c| cell_text(c, separator)).collect())
        .collect();
    let mut total: Vec<String> = table
        .total
        .sums
        .iter()
        .map(|s| {
            s.map(|v| cell_text(&Cell::Number(v), separator))
                .unwrap_or_default()
        })
        .collect();
    if let Some(first) = total.first_mut()
        && first.is_empty()
    {
        *first = format!("{total_label} ({})", table.total.count);
    }
    rows.push(total);
    let widths = (0..header.len())
        .map(|i| {
            let longest = std::iter::once(&header)
                .chain(rows.iter())
                .map(|r| r.get(i).map_or(0, |t| cut(t).chars().count()))
                .max()
                .unwrap_or(0);
            // A count of characters is small enough for the conversion to be exact.
            #[expect(clippy::cast_precision_loss, reason = "a count of characters")]
            let n = longest as f64;
            n * CHAR + PAD
        })
        .collect();
    let per = rows_per_block(height);
    let blocks = rows
        .chunks(per)
        .take(MAX_BLOCKS)
        .map(<[_]>::to_vec)
        .collect();
    Grid {
        widths,
        header,
        blocks,
    }
}

/// The distance of the sheet border from the edge of the paper, in millimeters.
pub const BORDER: f64 = 10.0;

/// The frame of a sheet `width` by `height`: min x, min y, max x, max y.
#[must_use]
pub fn frame(width: f64, height: f64) -> [f64; 4] {
    [BORDER, BORDER, width - BORDER, height - BORDER]
}

/// The extent of `item` as min x, min y, max x, max y in millimeters, as it is drawn: a schedule
/// from its left and top over its columns, a north arrow around its center, any other item as the
/// point it is anchored at. The widest of the English and Turkish headers is taken, so the answer
/// does not depend on the language the sheet is published in.
#[must_use]
pub fn extent(snapshot: &Snapshot, item: &Item) -> [f64; 4] {
    let point = [item.x, item.y, item.x, item.y];
    match item.kind {
        ItemKind::NorthArrow => {
            let h = if item.size > 0.0 {
                item.size
            } else {
                sheet::DEFAULT_ARROW_HEIGHT
            };
            [
                item.x - h / 2.0,
                item.y - h / 2.0,
                item.x + h / 2.0,
                item.y + h / 2.0,
            ]
        }
        ItemKind::Schedule => {
            let Some(object) = item.schedule.and_then(|s| spatial::get(snapshot, s)) else {
                return point;
            };
            let Ok(table) = schedule::table(snapshot, &Schedule::of(&object)) else {
                return point;
            };
            let height = if item.size > 0.0 {
                item.size
            } else {
                sheet::DEFAULT_COLUMN_HEIGHT
            };
            let (en, tr) = (
                grid(&table, height, '.', "en", ""),
                grid(&table, height, ',', "tr", ""),
            );
            let width = |g: &Grid| g.widths.iter().sum::<f64>();
            let g = if width(&tr) > width(&en) { tr } else { en };
            let tallest = g.blocks.first().map_or(0, Vec::len);
            // Counts of columns and rows are small enough for the conversions to be exact.
            #[expect(clippy::cast_precision_loss, reason = "counts of columns and rows")]
            let (columns, rows) = (g.blocks.len() as f64, (tallest + 1) as f64);
            let w = columns * width(&g) + (columns - 1.0).max(0.0) * GAP;
            [item.x, item.y - TITLE - ROW * rows, item.x + w, item.y]
        }
        ItemKind::ScaleBar => point,
    }
}
