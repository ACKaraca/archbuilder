//! The layout of a schedule on a sheet: the table as a grid of text with the width of each column
//! and the extent the item takes, in sheet millimeters. The published sheet draws from this
//! layout (the sheet items of `archbuilder-io`) and the sheet commands measure with it, so an item is
//! kept inside the frame by the size it is drawn at.

use crate::schedule::{self, Cell, Schedule, Table};
use crate::sheet::{self, Item, ItemKind};
use crate::spatial;
use crate::units::UnitSettings;
use arc_base::ObjectId;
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
/// The width of the sketch of a bar shape in a cell, in millimeters.
pub const SKETCH: f64 = 10.5;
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
pub(crate) const HEADERS: [(&str, &str, &str); 128] = [
    ("serial", "Serial number", "Seri no"),
    ("installed", "Installed", "Montaj tarihi"),
    ("warranty", "Warranty until", "Garanti bitişi"),
    ("last_service", "Last service", "Son bakım"),
    ("next_service", "Next service", "Sonraki bakım"),
    ("room", "Room", "Mahal"),
    ("surface", "Surface", "Yüzey"),
    ("size", "Sides (mm)", "Kenarlar (mm)"),
    ("warp", "Warp", "Burulma"),
    ("total_area", "Total area", "Toplam alan"),
    ("tile_size", "Tile (cm)", "Karo (cm)"),
    ("whole_tiles", "Whole tiles", "Tam karo"),
    ("cut_tiles", "Cut tiles", "Kesilen karo"),
    ("tiles", "Tiles to buy", "Alınacak karo"),
    ("narrowest", "Narrowest cut", "En dar kesim"),
    ("joints", "Joints", "Derz"),
    ("soffit", "Underside", "Alt yüz"),
    ("sides", "Sides", "Yan yüzler"),
    ("formwork", "Formwork", "Kalıp"),
    ("falsework", "Falsework", "Kalıp iskelesi"),
    ("scaffold", "Scaffold", "Cephe iskelesi"),
    ("code", "Item no.", "Poz no"),
    ("unit", "Unit", "Birim"),
    ("quantity", "Quantity", "Miktar"),
    ("unit_price", "Unit price", "Birim fiyat"),
    ("amount", "Amount", "Tutar"),
    ("chapter", "Chapter", "Bölüm"),
    ("work", "Work", "İş kalemi"),
    ("payment", "Payment", "Hakediş no"),
    ("done_before", "Done before", "Önceki miktar"),
    ("done_now", "Done now", "Bu dönem"),
    ("done", "Done in all", "Toplam yapılan"),
    ("done_share", "Done (%)", "Gerçekleşme (%)"),
    ("amount_now", "Amount now", "Bu hakediş tutarı"),
    ("source", "Measured from", "Metraj kaynağı"),
    ("measure", "Measured", "Ölçülen"),
    ("filter", "Filter", "Süzgeç"),
    ("factor", "Factor", "Katsayı"),
    ("total", "Total", "Toplam"),
    ("keynote", "Keynote", "Açıklama anahtarı"),
    ("description", "Description", "Açıklama"),
    ("material", "Material", "Malzeme"),
    ("class", "Class", "Sınıf"),
    ("cost", "Cost", "Maliyet"),
    ("carbon", "Carbon (kg CO2e)", "Karbon (kg CO2e)"),
    ("wall_area", "Wall area", "Duvar alanı"),
    ("opening_area", "Opening area", "Boşluk alanı"),
    ("base_length", "Skirting length", "Süpürgelik uzunluğu"),
    ("heating_pipe", "Heating pipe", "Isıtma borusu"),
    ("heating_circuits", "Heating circuits", "Isıtma devresi"),
    ("heating_output", "Floor heat (W)", "Yerden ısı (W)"),
    ("depth", "Depth", "Derinlik"),
    ("clear_width", "Clear width", "Net genişlik"),
    ("rooms", "Rooms", "Mahaller"),
    ("scheme", "Area scheme", "Alan şeması"),
    ("usage", "Use", "Kullanım"),
    ("area", "Area", "Alan"),
    ("building", "Building", "Bina"),
    ("base_finish", "Base finish", "Süpürgelik"),
    ("ceiling_finish", "Ceiling finish", "Tavan kaplaması"),
    ("count", "Count", "Adet"),
    ("department", "Department", "Birim"),
    ("fire_zone", "Fire zone", "Yangın bölgesi"),
    ("floor_finish", "Floor finish", "Zemin kaplaması"),
    ("gross_area", "Gross area", "Brüt alan"),
    ("gross_volume", "Gross volume", "Brüt hacim"),
    ("height", "Height", "Yükseklik"),
    ("length", "Length", "Uzunluk"),
    ("mark", "Mark", "İşaret"),
    ("name", "Name", "Ad"),
    ("number", "Number", "Numara"),
    ("operation", "Operation", "Açılış"),
    ("phase_status", "Status", "Durum"),
    ("perimeter", "Perimeter", "Çevre"),
    ("side_area", "Side area", "Yan yüz alanı"),
    ("sill", "Sill", "Denizlik"),
    ("storey", "Storey", "Kat"),
    ("thickness", "Thickness", "Kalınlık"),
    ("type", "Type", "Tip"),
    ("volume", "Volume", "Hacim"),
    ("wall", "Wall", "Duvar"),
    ("wall_finish", "Wall finish", "Duvar kaplaması"),
    ("width", "Width", "Genişlik"),
    ("panel", "Panel", "Pano"),
    ("slot", "Slot", "Göz"),
    ("phase", "Phase", "Faz"),
    ("load", "Load (VA)", "Güç (VA)"),
    ("voltage", "Voltage (V)", "Gerilim (V)"),
    ("current", "Current (A)", "Akım (A)"),
    ("breaker", "Breaker (A)", "Sigorta (A)"),
    ("curve", "Curve", "Eğri"),
    ("residual", "Residual current (mA)", "Kaçak akım (mA)"),
    ("wire", "Wire (mm2)", "Kesit (mm2)"),
    ("kind", "Kind", "Tür"),
    ("scale", "Scale", "Ölçek"),
    ("sheet", "Sheet", "Pafta"),
    ("date", "Date", "Tarih"),
    ("paper", "Paper", "Kâğıt"),
    ("revision", "Revision", "Revizyon"),
    ("title_block", "Title block", "Antet"),
    ("issued", "Issued", "Yayımlandı"),
    ("section", "Section", "Kesit"),
    ("set", "Set", "Küme"),
    ("mass", "Mass (kg)", "Kütle (kg)"),
    ("position", "Position", "Poz"),
    ("shape", "Shape", "Şekil"),
    ("shape_code", "Shape code", "Şekil kodu"),
    ("diameter", "Diameter", "Çap"),
    ("grade", "Grade", "Sınıf"),
    ("bars", "Bars", "Çubuk sayısı"),
    ("size_a", "a", "a"),
    ("size_b", "b", "b"),
    ("size_c", "c", "c"),
    ("total_length", "Total length", "Toplam uzunluk"),
    ("angle", "Angle (°)", "Açı (°)"),
    ("radius", "Radius", "Yarıçap"),
    ("stock", "Bar", "Boy"),
    ("thread", "Rod", "Çubuk"),
    ("rod", "Rod length", "Çubuk boyu"),
    ("channel", "Channel length", "Profil boyu"),
    ("hanger_load", "Load (kN)", "Yük (kN)"),
    ("pieces", "Pieces", "Parçalar"),
    ("rest", "Rest", "Kalan"),
    ("host", "Element", "Eleman"),
    ("bolt", "Bolt", "Bulon çapı"),
    ("bolts", "Bolts", "Bulon sayısı"),
    ("weld", "Weld", "Kaynak kalınlığı"),
    ("drop", "Voltage drop (%)", "Gerilim düşümü (%)"),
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

/// The name of a column of a table: the value it stands for, else that of its field.
fn title(column: &crate::schedule::TableColumn, language: &str) -> String {
    column
        .title
        .clone()
        .unwrap_or_else(|| header(&column.key, language))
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

/// `row` with the list of pieces in cell `at` in as many rows as it needs.
fn continued(mut row: Vec<String>, at: usize) -> Vec<Vec<String>> {
    let mut lines: Vec<String> = Vec::new();
    for piece in row.get(at).map_or("", String::as_str).split(" + ") {
        match lines.last_mut() {
            Some(l) if l.chars().count() + piece.chars().count() + 4 < MAX_VALUE_CHARS => {
                l.push_str(" + ");
                l.push_str(piece);
            }
            Some(l) => {
                l.push_str(" +");
                lines.push(piece.to_owned());
            }
            None => lines.push(piece.to_owned()),
        }
    }
    let blank = vec![String::new(); row.len()];
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        if let Some(cell) = row.get_mut(at) {
            *cell = line;
        }
        out.push(std::mem::replace(&mut row, blank.clone()));
    }
    out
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
    units: &UnitSettings,
) -> Grid {
    let header: Vec<String> = table
        .columns
        .iter()
        .map(|c| match schedule::unit_of(units, c.measure) {
            Some(u) => format!("{} ({})", title(c, language), u.symbol),
            None => title(c, language),
        })
        .collect();
    let number = |i: usize, v: f64| {
        let measure = table
            .columns
            .get(i)
            .map_or(schedule::Measure::Number, |c| c.measure);
        schedule::number_text(units, measure, v, separator)
    };
    let mut rows: Vec<Vec<String>> = table
        .rows
        .iter()
        .map(|r| {
            r.cells
                .iter()
                .enumerate()
                .map(|(i, c)| match c {
                    Cell::Number(v) => number(i, *v),
                    c => cell_text(c, separator),
                })
                .collect()
        })
        .collect();
    // No piece of a bar may be missing on paper: its pieces go on in the rows below.
    if let Some(at) = table.columns.iter().position(|c| c.key == "pieces") {
        rows = rows.into_iter().flat_map(|r| continued(r, at)).collect();
    }
    let mut total: Vec<String> = table
        .total
        .sums
        .iter()
        .enumerate()
        .map(|(i, s)| s.map(|v| number(i, v)).unwrap_or_default())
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
            let sketch = table
                .rows
                .iter()
                .any(|r| matches!(r.cells.get(i), Some(Cell::Shape(_))));
            (n * CHAR).max(if sketch { SKETCH } else { 0.0 }) + PAD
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

/// The width of the title block, in millimeters (less on a narrow sheet).
pub const BLOCK_WIDTH: f64 = 180.0;
/// The height of the title block, in millimeters.
pub const BLOCK_HEIGHT: f64 = 36.0;

/// The room kept around a drawing, and under it for its title, in millimeters.
const MARGIN: f64 = 5.0;
const UNDER: f64 = 14.0;
/// The step in which free places on a sheet are looked for, in millimeters.
const STEP: f64 = 10.0;

/// Half the width and half the height of the drawing of `view` on paper, in millimeters,
/// turned by `turn` radians.
fn half_size(snapshot: &Snapshot, view: arc_base::ObjectId, turn: f64) -> Option<(f64, f64)> {
    let object = spatial::get(snapshot, view)?;
    let drawing = crate::drawing::view_drawing(snapshot, &object, &arc_base::Cancel::new())?;
    let (lo, hi) = drawing.bounds_turned(turn)?;
    let mm = 1000.0 / drawing.scale / 2.0;
    Some(((hi[0] - lo[0]) * mm, (hi[1] - lo[1]) * mm))
}

/// The viewports whose drawing reaches over the frame of their sheet: the sheet's number, the
/// viewport and the name of its view.
#[must_use]
pub fn outside_frame(snapshot: &Snapshot) -> Vec<(String, arc_base::ObjectId, String)> {
    let mut out = Vec::new();
    for object in spatial::objects(snapshot, crate::types::SHEET) {
        let Some(paper) = sheet::Sheet::from_values(&object.values) else {
            continue;
        };
        let [x0, y0, x1, y1] = frame(paper.width, paper.height);
        for placed in sheet::viewports(snapshot, object.id) {
            let v = &placed.viewport;
            let Some((w, h)) = half_size(snapshot, v.view, v.turn(snapshot)) else {
                continue;
            };
            // Less than a printed line's width over the frame is not seen.
            let over = (x0 - (v.x - w))
                .max(v.x + w - x1)
                .max(y0 - (v.y - h))
                .max(v.y + h - y1);
            if over > 0.5 {
                let name = spatial::get(snapshot, v.view)
                    .and_then(|o| crate::types::text(&o.values, 0).map(str::to_owned))
                    .unwrap_or_default();
                out.push((paper.number.clone(), placed.object.id, name));
            }
        }
    }
    out
}

/// Where the center of the drawing of `view` goes on `sheet` when no place is given: within the
/// frame and clear of the title block, the drawings and the items already there, as near the
/// center of the paper as it can. Where the sheet has no such place, the one that covers the
/// least; a drawing larger than the frame is centered.
#[must_use]
pub fn free_place(
    snapshot: &Snapshot,
    sheet: arc_base::ObjectId,
    paper: &sheet::Sheet,
    view: arc_base::ObjectId,
) -> (f64, f64) {
    let center = (paper.width / 2.0, paper.height / 2.0);
    let around = |x: f64, y: f64, (w, h): (f64, f64)| {
        [
            x - w - MARGIN,
            y - h - UNDER,
            x + w + MARGIN,
            y + h + MARGIN,
        ]
    };
    let turn = crate::coordinates::plan_rotation(snapshot, view);
    let size = half_size(snapshot, view, turn).unwrap_or((0.0, 0.0));
    let [x0, y0, x1, y1] = frame(paper.width, paper.height);
    let mut taken = vec![title_area(snapshot, sheet, paper)];
    for placed in sheet::viewports(snapshot, sheet) {
        let v = &placed.viewport;
        taken.push(around(
            v.x,
            v.y,
            half_size(snapshot, v.view, v.turn(snapshot)).unwrap_or((0.0, 0.0)),
        ));
    }
    taken.extend(
        sheet::items(snapshot, sheet)
            .iter()
            .map(|(_, item)| extent(snapshot, item)),
    );
    // The places of the center that keep the drawing in the frame, the nearest to the center first.
    let places = |from: f64, to: f64, middle: f64| {
        if to < from {
            return vec![middle];
        }
        let mut out = vec![middle.clamp(from, to), from, to];
        let mut at = from + STEP;
        while at < to && out.len() < 1_000 {
            out.push(at);
            at += STEP;
        }
        out
    };
    let columns = places(x0 + size.0 + MARGIN, x1 - size.0 - MARGIN, center.0);
    let rows = places(y0 + size.1 + UNDER, y1 - size.1 - MARGIN, center.1);
    let covered = |x: f64, y: f64| -> f64 {
        let a = around(x, y, size);
        taken
            .iter()
            .map(|b| {
                let w = (a[2].min(b[2]) - a[0].max(b[0])).max(0.0);
                let h = (a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
                w * h
            })
            .sum()
    };
    let mut best = (f64::INFINITY, f64::INFINITY, center);
    for x in &columns {
        for y in &rows {
            let cost = (covered(*x, *y), (x - center.0).hypot(y - center.1));
            if cost.0 < best.0 - 1.0e-6 || (cost.0 <= best.0 + 1.0e-6 && cost.1 < best.1) {
                best = (cost.0, cost.1, (*x, *y));
            }
        }
    }
    best.2
}

/// Where the top left corner of the legend of the sheet of `viewport` goes: clear of the frame,
/// the title block, the drawings and the items there, as near beside the top of that drawing as
/// it can. Where the sheet has no such place, the one that covers the least.
#[must_use]
pub fn legend_place(
    snapshot: &Snapshot,
    sheet: arc_base::ObjectId,
    paper: &sheet::Sheet,
    viewport: arc_base::ObjectId,
) -> (f64, f64) {
    let (w, h) = legend_size(snapshot, viewport);
    let [x0, y0, x1, y1] = frame(paper.width, paper.height);
    let mut taken = vec![title_area(snapshot, sheet, paper)];
    let mut beside = (x0, y1);
    for placed in sheet::viewports(snapshot, sheet) {
        let v = &placed.viewport;
        let (a, b) = half_size(snapshot, v.view, v.turn(snapshot)).unwrap_or((0.0, 0.0));
        let size = [2.0 * a, 2.0 * b];
        taken.push(viewport_box(size, [v.x, v.y], title_length(snapshot, v)));
        if placed.object.id == viewport {
            beside = (v.x + a + MARGIN, v.y + b);
        }
    }
    let items = sheet::items(snapshot, sheet);
    taken.extend(items.iter().map(|(_, item)| item_box(snapshot, item)));
    let steps = |from: f64, to: f64, wanted: f64| {
        let mut out = vec![wanted.clamp(from, to.max(from)), from, to.max(from)];
        let mut at = from + STEP;
        while at < to && out.len() < 1_000 {
            out.push(at);
            at += STEP;
        }
        out
    };
    let columns = steps(x0 + MARGIN, x1 - MARGIN - w, beside.0);
    let rows = steps(y0 + MARGIN + h, y1 - MARGIN, beside.1);
    let mut best = (f64::INFINITY, f64::INFINITY, (x0 + MARGIN, y1 - MARGIN));
    for x in &columns {
        for y in &rows {
            let covered: f64 = taken
                .iter()
                .map(|b| {
                    let over_x = ((x + w + MARGIN).min(b[2]) - (x - MARGIN).max(b[0])).max(0.0);
                    let over_y = ((y + MARGIN).min(b[3]) - (y - h - MARGIN).max(b[1])).max(0.0);
                    over_x * over_y
                })
                .sum();
            let away = (x - beside.0).hypot(y - beside.1);
            if covered < best.0 - 1.0e-6 || (covered <= best.0 + 1.0e-6 && away < best.1) {
                best = (covered, away, (*x, *y));
            }
        }
    }
    best.2
}

/// The size of a north arrow's letter above it, of a scale bar's figures above it and of the
/// parts of a title block row, in millimeters.
const LETTER: f64 = 6.0;
const REVISION: f64 = 6.0;
/// The width of one character of a title under a drawing, in millimeters.
const TITLE_CHAR: f64 = 2.5;
/// Boxes that reach less than this into each other do not print over each other.
const TOUCH: f64 = 0.5;

/// What a view draws as `viewport` turns it: the width and height of its lines in meters, its scale, and the
/// millimetres of paper its texts add to the width. `None` when it draws nothing.
#[must_use]
pub fn drawn(snapshot: &Snapshot, viewport: &sheet::Viewport) -> Option<([f64; 2], f64, f64)> {
    let (view, turn) = (viewport.view, viewport.turn(snapshot));
    let object = spatial::get(snapshot, view)?;
    let drawing = crate::drawing::view_drawing(snapshot, &object, &arc_base::Cancel::new())?;
    let (lo, hi) = drawing.bounds_turned(turn)?;
    // Texts are not in the bounds, and a level head sticks out past its line. The drawing stays
    // centred on its lines, so both sides take the reach of the longer one. A text keeps its size
    // on paper at any scale.
    let centre = f64::midpoint(lo[0], hi[0]);
    let mut half = (hi[0] - lo[0]) / 2.0;
    for text in drawing
        .texts
        .iter()
        .filter(|t| !t.centered && t.rotation == 0.0 && turn == 0.0)
    {
        // The elevation adds a gap and a figure such as "+6,000".
        let chars = text.name.chars().count() + text.elevation.map_or(0, |_| 8);
        // A count of characters is small enough for the conversion to be exact.
        #[expect(clippy::cast_precision_loss, reason = "a count of characters")]
        let reach = chars as f64 * 0.6 * text.height;
        let end = text.at[0] + if text.right { -reach } else { reach };
        half = half.max((end - centre).abs());
    }
    let past = (2.0 * half - (hi[0] - lo[0])) * 1000.0 / drawing.scale;
    (drawing.scale > 0.0).then(|| ([hi[0] - lo[0], hi[1] - lo[1]], drawing.scale, past))
}

/// The box a viewport takes with its title line: the drawing of `size` millimeters centered at
/// `at`, and `title` characters under it from its left edge.
#[must_use]
pub fn viewport_box([w, h]: [f64; 2], [x, y]: [f64; 2], title: usize) -> [f64; 4] {
    // A count of characters is small enough for the conversion to be exact.
    #[expect(clippy::cast_precision_loss, reason = "a count of characters")]
    let text = title as f64 * TITLE_CHAR;
    let left = x - w / 2.0;
    [
        left,
        y - h / 2.0 - UNDER,
        left + w.max(20.0).max(text),
        y + h / 2.0,
    ]
}

/// The characters of the title line of a viewport.
#[must_use]
pub fn title_length(snapshot: &Snapshot, viewport: &sheet::Viewport) -> usize {
    let name = if viewport.title.is_empty() {
        spatial::get(snapshot, viewport.view)
            .and_then(|o| crate::types::text(&o.values, 0).map(str::to_owned))
            .unwrap_or_default()
    } else {
        viewport.title.clone()
    };
    // With the detail number and the space after it.
    cut(&name).chars().count() + 3
}

/// The title block of a sheet with the revisions listed above it.
#[must_use]
pub fn title_area(snapshot: &Snapshot, sheet: ObjectId, paper: &sheet::Sheet) -> [f64; 4] {
    let parts = crate::title_block::parts(snapshot, sheet, paper);
    let mut area = parts.area(paper.height);
    // A count of revisions is small enough for the conversion to be exact.
    #[expect(clippy::cast_precision_loss, reason = "a count of revisions")]
    let rows = crate::revision::on_sheet(snapshot, sheet).len() as f64;
    let (_, _, foot) = parts.revisions();
    area[3] = area[3].max(foot + rows * REVISION);
    area
}

/// The box of an item as it is printed: [`extent`], with the bar of a scale bar and the letter of
/// a north arrow.
#[must_use]
pub fn item_box(snapshot: &Snapshot, item: &Item) -> [f64; 4] {
    match item.kind {
        ItemKind::NorthArrow => {
            let [x0, y0, x1, y1] = extent(snapshot, item);
            [x0, y0, x1, y1 + LETTER]
        }
        ItemKind::ScaleBar => {
            let scale = item
                .viewport
                .and_then(|v| spatial::get(snapshot, v))
                .and_then(|v| sheet::Viewport::from_values(&v.values))
                .and_then(|v| crate::drawing::view_scale(snapshot, v.view));
            let Some(scale) = scale else {
                return extent(snapshot, item);
            };
            let length = if item.size > 0.0 {
                item.size
            } else {
                sheet::round_length(scale)
            };
            let half = length * 500.0 / scale;
            [
                item.x - half - LETTER / 2.0,
                item.y,
                item.x + half + LETTER,
                item.y + LETTER,
            ]
        }
        _ => extent(snapshot, item),
    }
}

/// Whether two boxes print over each other.
#[must_use]
pub fn overlap(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a[2].min(b[2]) - a[0].max(b[0]) > TOUCH && a[3].min(b[3]) - a[1].max(b[1]) > TOUCH
}

/// Whether a box reaches over the frame.
#[must_use]
pub fn over_frame([x0, y0, x1, y1]: [f64; 4], paper: &sheet::Sheet) -> bool {
    let [a, b, c, d] = frame(paper.width, paper.height);
    (a - x0).max(x1 - c).max(b - y0).max(y1 - d) > TOUCH
}

/// What is wrong with the layout of the drawing set, in words: sheets without content, views that
/// draw nothing, and views, tables, symbols and title blocks that print over each other or over
/// the frame.
#[must_use]
pub fn faults(snapshot: &Snapshot) -> Vec<String> {
    let mut out = Vec::new();
    for object in sheet::sheets(snapshot) {
        let Some(paper) = sheet::Sheet::from_values(&object.values) else {
            continue;
        };
        let number = &paper.number;
        let mut boxes = vec![(
            "the title block".to_owned(),
            title_area(snapshot, object.id, &paper),
        )];
        let viewports = sheet::viewports(snapshot, object.id);
        let items = sheet::items(snapshot, object.id);
        if viewports.is_empty()
            && !items.iter().any(|(_, i)| {
                matches!(
                    i.kind,
                    ItemKind::Schedule
                        | ItemKind::SingleLine
                        | ItemKind::Risers
                        | ItemKind::Isometric
                        | ItemKind::Figures
                        | ItemKind::Payment
                        | ItemKind::Programme
                        | ItemKind::Columns
                        | ItemKind::Drains
                        | ItemKind::Hardware
                        | ItemKind::Road
                        | ItemKind::File
                )
            })
        {
            out.push(format!("{number}: an empty sheet"));
        }
        for placed in viewports {
            let v = &placed.viewport;
            let name = spatial::get(snapshot, v.view)
                .and_then(|o| crate::types::text(&o.values, 0).map(str::to_owned))
                .unwrap_or_default();
            let Some(([w, h], scale, past)) = drawn(snapshot, v) else {
                out.push(format!("{number}: {name} draws nothing"));
                continue;
            };
            let size = [w * 1000.0 / scale + past, h * 1000.0 / scale];
            boxes.push((
                name,
                viewport_box(size, [v.x, v.y], title_length(snapshot, v)),
            ));
        }
        boxes.extend(
            items
                .iter()
                .map(|(_, item)| (item.kind.name().to_owned(), item_box(snapshot, item))),
        );
        for (i, (name, area)) in boxes.iter().enumerate() {
            if i > 0 && over_frame(*area, &paper) {
                out.push(format!("{number}: {name} reaches over the frame"));
            }
            for (other, b) in boxes.iter().take(i) {
                if overlap(area, b) {
                    out.push(format!("{number}: {name} over {other}"));
                }
            }
        }
    }
    out
}

/// The frame of a sheet `width` by `height`: min x, min y, max x, max y.
#[must_use]
pub fn frame(width: f64, height: f64) -> [f64; 4] {
    [BORDER, BORDER, width - BORDER, height - BORDER]
}

/// The extent of `item` as min x, min y, max x, max y in millimeters, as it is drawn: a schedule
/// or a legend from its left and top, a north arrow around its center, any other item as the
/// point it is anchored at. The widest of the English and Turkish headers is taken, so the answer
/// does not depend on the language the sheet is published in.
#[must_use]
pub fn extent(snapshot: &Snapshot, item: &Item) -> [f64; 4] {
    let point = [item.x, item.y, item.x, item.y];
    match item.kind {
        ItemKind::File => item.corners().map_or(point, |corners| {
            corners.iter().fold(
                [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
                |[x0, y0, x1, y1], [x, y]| [x0.min(*x), y0.min(*y), x1.max(*x), y1.max(*y)],
            )
        }),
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
            let units = spatial::unit_settings(snapshot);
            let (en, tr) = (
                // With the labels of the total row, which can be the widest cell of its column.
                grid(&table, height, '.', "en", "Total", &units),
                grid(&table, height, ',', "tr", "Toplam", &units),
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
        ItemKind::SingleLine | ItemKind::Risers | ItemKind::Isometric | ItemKind::Programme => {
            let d = diagram(snapshot, item);
            [item.x, item.y - d.height, item.x + d.width, item.y]
        }
        ItemKind::Keynotes => {
            let Some(viewport) = item.viewport else {
                return point;
            };
            let [en, tr] =
                ["en", "tr"].map(|l| crate::keynote::list(snapshot, viewport, item.size, l).height);
            let width = crate::keynote::list_width(item.size);
            [item.x, item.y - en.max(tr), item.x + width, item.y]
        }
        ItemKind::Figures | ItemKind::Payment => {
            let table = if item.kind == ItemKind::Payment {
                crate::payment::table
            } else {
                crate::figures::table
            };
            let [en, tr] = ["en", "tr"].map(|l| table(snapshot, item.size, l));
            let height = en.height.max(tr.height);
            [item.x, item.y - height, item.x + en.width, item.y]
        }
        ItemKind::Columns => {
            let d = crate::column_details::table(snapshot, item.size, "en");
            [item.x, item.y - d.height, item.x + d.width, item.y]
        }
        ItemKind::Drains => {
            let d = crate::drain_section::drawing(snapshot, item.size, "en");
            [item.x, item.y - d.height, item.x + d.width, item.y]
        }
        ItemKind::Hardware => {
            let d = crate::hardware::table(snapshot, item.size, "en");
            [item.x, item.y - d.height, item.x + d.width, item.y]
        }
        ItemKind::Road => {
            let Some(road) = item.schedule else {
                return point;
            };
            let d = crate::road_profile::drawing(snapshot, road, item.size, "en");
            [item.x, item.y - d.height, item.x + d.width, item.y]
        }
        ItemKind::Legend => {
            let (w, h) = item
                .viewport
                .map_or((0.0, 0.0), |v| legend_size(snapshot, v));
            [item.x, item.y - h, item.x + w, item.y]
        }
    }
}

/// The diagram that `item` shows, from its top left corner; empty for an item of another kind.
#[must_use]
pub fn diagram(snapshot: &Snapshot, item: &Item) -> crate::circuit::Diagram {
    match (item.kind, item.schedule) {
        (ItemKind::SingleLine, _) => crate::circuit::diagram(snapshot),
        (ItemKind::Risers, _) => crate::riser::diagram(snapshot),
        (ItemKind::Programme, _) => crate::programme::chart(snapshot, item.size),
        (ItemKind::Isometric, Some(system)) => crate::isometric::diagram(snapshot, system),
        _ => crate::circuit::Diagram::default(),
    }
}

/// The width and height of the legend of the sheet of `viewport`, in the wider language.
fn legend_size(snapshot: &Snapshot, viewport: arc_base::ObjectId) -> (f64, f64) {
    let keys = crate::plan::legend::keys(snapshot, viewport);
    let [en, tr] = ["en", "tr"].map(|l| crate::plan::legend::legend(&keys, l));
    (en.width.max(tr.width), en.height)
}
