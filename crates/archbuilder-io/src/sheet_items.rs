//! What a sheet draws besides its viewports (AB-SHEET-006, AB-ANNO-012): a schedule as a table, a
//! north arrow and a graphic scale bar. Everything is derived from the snapshot being published,
//! so the PDF and the sheet preview draw the same; see [`archbuilder_model::sheet::Item`].
//!
//! A schedule is drawn from [`archbuilder_model::schedule::table`] with every row and a total row.
//! When the table is taller than the tallest column the item allows, its rows continue in a next
//! column to the right and each column repeats the header.

use arc_base::math::{Point2, Transform2};
use arc_base::{ObjectId, Result};
use arc_doc::Snapshot;
use arc_draft::fonts::Fonts;
use arc_draft::plot::{Item, ItemKind};
use arc_draft::text_layout::{HAlign, VAlign};
use archbuilder_model::schedule::{self, Cell, Schedule, Table};
use archbuilder_model::sheet::{self, ItemKind as Kind};
use archbuilder_model::{drawing, spatial};

use crate::publish::{Note, cut, ink, line, polyline, rectangle, shift, text_block, text_items};

/// The height of a table row, in millimeters.
const ROW: f64 = 5.0;
/// The height of the schedule's name above the table, in millimeters.
const TITLE: f64 = 7.0;
/// The text height of a table, in millimeters.
const TEXT: f64 = 2.5;
/// The width of one character of table text and the padding of a cell, in millimeters.
const CHAR: f64 = 1.6;
const PAD: f64 = 3.0;
/// The gap between two columns of one schedule, in millimeters.
const GAP: f64 = 6.0;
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
const HEADERS: [(&str, &str, &str); 24] = [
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
fn header(key: &str, language: &str) -> String {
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

fn cell_text(cell: &Cell, separator: char) -> String {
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

/// The items of the schedule `item` placed on a sheet: its name, then each column of the table
/// with the repeated header.
pub(crate) fn schedule_items(
    snapshot: &Snapshot,
    fonts: &Fonts,
    source: ObjectId,
    item: &sheet::Item,
    separator: char,
    (language, total_label): (&str, &str),
    notes: &mut Vec<Note>,
) -> Result<Vec<Item>> {
    let Some(object) = item.schedule.and_then(|s| spatial::get(snapshot, s)) else {
        return Ok(Vec::new());
    };
    let definition = Schedule::of(&object);
    // A schedule that cannot be evaluated draws its name only.
    let Ok(table) = schedule::table(snapshot, &definition) else {
        return text_items(
            fonts,
            source,
            &cut(&definition.name),
            4.5,
            (item.x, item.y - 5.0),
            ink(0.0, 0.1),
            notes,
        );
    };
    let height = if item.size > 0.0 {
        item.size
    } else {
        sheet::DEFAULT_COLUMN_HEIGHT
    };
    let g = grid(&table, height, separator, language, total_label);
    let mut items = text_items(
        fonts,
        source,
        &cut(&table.name),
        4.5,
        (item.x, item.y - 5.0),
        ink(0.0, 0.1),
        notes,
    )?;
    let width: f64 = g.widths.iter().sum();
    let (thin, thick) = (ink(0.0, 0.1), ink(0.0, 0.35));
    let mut left = item.x;
    for body in &g.blocks {
        let top = item.y - TITLE;
        // Rows are counted for the header and the body, in whole row heights.
        #[expect(clippy::cast_precision_loss, reason = "a count of rows")]
        let bottom = top - ROW * (body.len() + 1) as f64;
        items.push(rectangle(
            source,
            (left, left + width),
            (bottom, top),
            thick,
        )?);
        items.push(line(
            source,
            (left, top - ROW),
            (left + width, top - ROW),
            thick,
        )?);
        let mut x = left;
        for (i, w) in g.widths.iter().enumerate() {
            if i > 0 {
                items.push(line(source, (x, bottom), (x, top), thin)?);
            }
            x += w;
        }
        for (n, row) in std::iter::once(&g.header).chain(body.iter()).enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "a count of rows")]
            let row_top = top - ROW * n as f64;
            if n > 1 {
                items.push(line(
                    source,
                    (left, row_top),
                    (left + width, row_top),
                    thin,
                )?);
            }
            let mut x = left;
            for (text, w) in row.iter().zip(&g.widths) {
                items.extend(text_items(
                    fonts,
                    source,
                    &cut(text),
                    TEXT,
                    (x + PAD / 2.0, row_top - ROW + 1.4),
                    ink(0.0, 0.1),
                    notes,
                )?);
                x += w;
            }
        }
        left += width + GAP;
    }
    Ok(items)
}

fn turned(center: (f64, f64), angle: f64, p: (f64, f64)) -> (f64, f64) {
    let (sin, cos) = angle.sin_cos();
    (
        center.0 + p.0 * cos - p.1 * sin,
        center.1 + p.0 * sin + p.1 * cos,
    )
}

/// A north arrow centered at `item.x, item.y` that points to true north.
pub(crate) fn north_arrow_items(
    snapshot: &Snapshot,
    fonts: &Fonts,
    source: ObjectId,
    item: &sheet::Item,
    notes: &mut Vec<Note>,
) -> Result<Vec<Item>> {
    let h = if item.size > 0.0 {
        item.size
    } else {
        sheet::DEFAULT_ARROW_HEIGHT
    };
    let angle = sheet::north_angle(snapshot);
    let at = (item.x, item.y);
    let outline: Vec<(f64, f64)> = [(0.0, 0.5), (-0.15, -0.5), (0.0, -0.25), (0.15, -0.5)]
        .iter()
        .map(|(x, y)| turned(at, angle, (x * h, y * h)))
        .collect();
    let mut items = vec![Item {
        source,
        part: 0,
        layer: None,
        clip: None,
        kind: ItemKind::Stroke {
            curve: polyline(&outline, true)?,
            pieces: None,
            pen: ink(0.0, 0.35),
        },
    }];
    // The right half of the arrow is filled, the usual way to read its direction.
    let half: Vec<(f64, f64)> = [(0.0, 0.5), (0.15, -0.5), (0.0, -0.25)]
        .iter()
        .map(|(x, y)| turned(at, angle, (x * h, y * h)))
        .collect();
    if let arc_geom::Curve2::Polyline(region) = polyline(&half, true)? {
        items.push(Item {
            source,
            part: 0,
            layer: None,
            clip: None,
            kind: ItemKind::Fill {
                region,
                pen: ink(0.0, 0.0),
            },
        });
    }
    let n = turned(at, angle, (0.0, 0.5 * h + 3.0));
    items.extend(text_block(
        fonts,
        source,
        "N",
        3.5,
        (shift(n.0, n.1), HAlign::Center, VAlign::Middle),
        ink(0.0, 0.1),
        notes,
    )?);
    Ok(items)
}

/// A graphic scale bar centered at `item.x, item.y` that measures true length at the scale of the
/// viewport it names: `length` meters of the model are `length * 1000 / scale` millimeters.
pub(crate) fn scale_bar_items(
    snapshot: &Snapshot,
    fonts: &Fonts,
    source: ObjectId,
    item: &sheet::Item,
    separator: char,
    notes: &mut Vec<Note>,
) -> Result<Vec<Item>> {
    let Some(scale) = item
        .viewport
        .and_then(|v| spatial::get(snapshot, v))
        .and_then(|v| sheet::Viewport::from_values(&v.values))
        .and_then(|v| drawing::view_scale(snapshot, v.view))
    else {
        return Ok(Vec::new());
    };
    let (length, parts) = bar_length(item.size, scale);
    let width = length * 1000.0 / scale;
    let (left, bottom) = (item.x - width / 2.0, item.y);
    let mut items = vec![rectangle(
        source,
        (left, left + width),
        (bottom, bottom + 2.0),
        ink(0.0, 0.25),
    )?];
    let step = width / f64::from(parts);
    let mut text = |at: f64, t: &str| {
        text_block(
            fonts,
            source,
            t,
            2.5,
            (shift(at, bottom + 3.0), HAlign::Center, VAlign::Baseline),
            ink(0.0, 0.1),
            notes,
        )
    };
    for k in 0..parts {
        let x = left + step * f64::from(k);
        if k % 2 == 0 {
            let corners = [
                (x, bottom),
                (x + step, bottom),
                (x + step, bottom + 2.0),
                (x, bottom + 2.0),
            ];
            if let arc_geom::Curve2::Polyline(region) = polyline(&corners, true)? {
                items.push(Item {
                    source,
                    part: 0,
                    layer: None,
                    clip: None,
                    kind: ItemKind::Fill {
                        region,
                        pen: ink(0.0, 0.0),
                    },
                });
            }
        }
        let value = length * f64::from(k) / f64::from(parts);
        items.extend(text(x, &cell_text(&Cell::Number(value), separator))?);
    }
    let unit = format!("{} m", cell_text(&Cell::Number(length), separator));
    items.extend(text(left + width, &unit)?);
    Ok(items)
}

/// The length in meters of a scale bar of `size` (0: a round length that fits) at 1:`scale` and the
/// number of equal parts it is divided into.
#[must_use]
pub fn bar_length(size: f64, scale: f64) -> (f64, u32) {
    let length = if size > 0.0 {
        size
    } else {
        sheet::round_length(scale)
    };
    (length, 4)
}

/// The marker labels of the plan view `view`: `detail/sheet` next to each section or elevation
/// marker whose view is placed on a sheet.
pub(crate) fn marker_items(
    snapshot: &Snapshot,
    fonts: &Fonts,
    view: ObjectId,
    to_sheet: &Transform2,
    notes: &mut Vec<Note>,
) -> Result<Vec<Item>> {
    let mut items = Vec::new();
    for (source, at, label) in sheet::marker_labels(snapshot, view) {
        let p = to_sheet.transform_point(&Point2::new(at[0], at[1]));
        items.extend(text_block(
            fonts,
            source,
            &label,
            2.5,
            (shift(p.x + 2.0, p.y + 2.0), HAlign::Left, VAlign::Baseline),
            ink(0.0, 0.1),
            notes,
        )?);
    }
    Ok(items)
}

/// The items of every sheet item of `sheet`.
pub(crate) fn sheet_item_items(
    snapshot: &Snapshot,
    fonts: &Fonts,
    sheet_id: ObjectId,
    separator: char,
    texts: (&str, &str),
    notes: &mut Vec<Note>,
) -> Result<Vec<Item>> {
    let mut out = Vec::new();
    for (object, item) in sheet::items(snapshot, sheet_id) {
        out.extend(match item.kind {
            Kind::Schedule => {
                schedule_items(snapshot, fonts, object.id, &item, separator, texts, notes)?
            }
            Kind::NorthArrow => north_arrow_items(snapshot, fonts, object.id, &item, notes)?,
            Kind::ScaleBar => scale_bar_items(snapshot, fonts, object.id, &item, separator, notes)?,
        });
    }
    Ok(out)
}

/// A free place on `sheet_id` for a new item of `kind`, in sheet millimeters, so that nothing has
/// to be typed: a schedule at the top left (further right for each one already there), a north
/// arrow above the title block, a scale bar under the title line of `viewport`.
#[must_use]
pub fn default_position(
    snapshot: &Snapshot,
    sheet_id: ObjectId,
    kind: Kind,
    viewport: Option<ObjectId>,
) -> (f64, f64) {
    use crate::publish::{BLOCK_HEIGHT, BORDER};
    let (width, height) = spatial::get(snapshot, sheet_id)
        .and_then(|o| sheet::Sheet::from_values(&o.values))
        .map_or((841.0, 594.0), |s| (s.width, s.height));
    match kind {
        Kind::Schedule => {
            let placed = sheet::items(snapshot, sheet_id)
                .iter()
                .filter(|(_, i)| i.kind == Kind::Schedule)
                .count();
            // A count of items is small enough for the conversion to be exact.
            #[expect(clippy::cast_precision_loss, reason = "a count of items")]
            let n = placed as f64;
            (BORDER + 5.0 + 80.0 * n, height - BORDER - 5.0)
        }
        Kind::NorthArrow => (
            width - BORDER - 15.0,
            BORDER + BLOCK_HEIGHT + sheet::DEFAULT_ARROW_HEIGHT,
        ),
        Kind::ScaleBar => {
            let at = viewport
                .and_then(|v| spatial::get(snapshot, v))
                .and_then(|v| sheet::Viewport::from_values(&v.values))
                .and_then(|v| {
                    let view = spatial::get(snapshot, v.view)?;
                    let drawing = drawing::view_drawing(snapshot, &view, &arc_base::Cancel::new())?;
                    let (lo, hi) = drawing.bounds()?;
                    let k = 1000.0 / drawing.scale;
                    // The title line is 8 mm under the drawing and the scale text 4.5 mm lower.
                    Some((v.x, v.y - k * (hi[1] - lo[1]) / 2.0 - 8.0 - 12.0))
                });
            let (x, y) = at.unwrap_or((width / 2.0, BORDER + 10.0));
            (x, y.max(BORDER + 2.0))
        }
    }
}
