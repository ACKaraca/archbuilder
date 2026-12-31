//! PDF publishing of a plan set (AB-SHEET-010, AB-SHEET-011): [`publish_pdf`] draws each sheet of
//! one document snapshot at true scale and writes the sheets as one PDF, one page each.
//!
//! The function is pure: a snapshot in, file bytes out, with no clock and no file access, so the
//! window and the headless command line write the same bytes for the same document revision. The
//! snapshot is the frozen revision; the viewports are all drawn from it
//! ([`archbuilder_model::drawing::view_drawing`]), never from a later one.
//!
//! A view's coordinates are meters; a sheet is in millimeters. A viewport maps a model point `p`
//! to `center + k * (p - c)` with `k = 1000 / scale` and `c` the center of the drawn extent, so a
//! 100 mm line of a 1:100 plan measures 1 mm on the page. Lines keep their sheet weights and are
//! written as vectors. The text of the title block and of the viewport titles is outline text of
//! the bundled Noto Sans, embedded as a subset in the file, so Turkish characters show and can be
//! searched. Plan colors are tuned for a dark screen; on paper a line is inked by its lightness
//! reversed and a fill is a light tone of its screen tone, both in neutral gray.
//!
//! One bookmark per sheet is written through `WriteOptions::outline`.

use std::borrow::Cow;
use std::path::Path;

use arc_base::math::{Matrix3, Point2, Transform2, Vector2};
use arc_base::{Cancel, Color, Error, Limits, ObjectId, Result, Tolerance};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry};
use arc_doc::{Header, Object, Snapshot};
use arc_draft::display::{Primitive, Shape, transform_shape};
use arc_draft::fonts::{BUNDLED_OUTLINE_FAMILY, Fonts, Substitutions};
use arc_draft::image::ImageSource;
use arc_draft::plot::{Item, ItemKind, PlotStream};
use arc_draft::plot_style::{DEFAULT_LINEWEIGHT_MM, EndStyle, JoinStyle, Pen};
use arc_draft::text::{Paragraph, Run};
use arc_draft::text_layout::{
    Columns, HAlign, LayoutOptions, RunKind, TextInput, TextStyle, VAlign, layout,
};
use arc_geom::{Curve2, Polyline2, PolylineVertex};
use arc_io_pdf::{OutlineEntry, WriteOptions, write_pdf, write_svg};
use archbuilder_model::annotation;
use archbuilder_model::bilingual::{Second, Words};
use archbuilder_model::color_scheme;
use archbuilder_model::drawing::{ViewDrawing, view_drawing};
use archbuilder_model::ground_map;
use archbuilder_model::room::State;
use archbuilder_model::room_labels;
use archbuilder_model::sheet::{self, Placed, Sheet};
use archbuilder_model::spatial;
use archbuilder_model::types::{self, project};
use archbuilder_model::underlay::Pictures;
use archbuilder_model::units::UnitSettings;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::time::iso8601;

pub(crate) use archbuilder_model::sheet_layout::BLOCK_HEIGHT;
pub use archbuilder_model::sheet_layout::BORDER;
use archbuilder_model::title_block::{Area, Parts};

/// The options of [`publish_pdf`].
#[derive(Debug, Clone)]
pub struct PublishOptions {
    /// The sheets to publish, in the order given; `None` publishes every sheet in number order.
    pub sheets: Option<Vec<ObjectId>>,
    /// The language of the title block labels: `tr` for Turkish, anything else English.
    pub language: String,
    /// The limits the file is written under.
    pub limits: Limits,
}

impl Default for PublishOptions {
    fn default() -> Self {
        Self {
            sheets: None,
            language: "en".to_owned(),
            limits: Limits::DEFAULT,
        }
    }
}

/// A publication: the file and what it froze.
#[derive(Debug, Clone)]
pub struct Published {
    /// The PDF file.
    pub bytes: Vec<u8>,
    /// The document revision every sheet was drawn from.
    pub revision: u64,
    /// The numbers of the sheets published, in page order.
    pub sheets: Vec<String>,
    /// The BLAKE3 checksum of the file in hexadecimal.
    pub checksum: String,
    /// The viewports left out because their view has no drawing any more or is empty.
    pub skipped: usize,
}

pub(crate) struct Labels {
    project: &'static str,
    project_number: &'static str,
    client: &'static str,
    sheet: &'static str,
    sheet_number: &'static str,
    date: &'static str,
    scale: &'static str,
    issued_by: &'static str,
    /// The decimal separator of measured values in annotations.
    pub separator: char,
    /// The words that stand for the area of a room whose walls do not enclose it.
    unenclosed: &'static str,
    redundant: &'static str,
    pub total: &'static str,
    language: &'static str,
    /// The most pixels of the colors of a 3D view.
    pixels: u32,
}

/// The most pixels of the colors of a 3D view in a file.
const FILE_PIXELS: u32 = 6_000_000;
/// The most in the sheet window, which draws the sheet again after every change.
const WINDOW_PIXELS: u32 = 600_000;

impl Labels {
    /// The words that are written on sheets.
    fn texts(&self) -> [&'static str; 11] {
        [
            self.project,
            self.project_number,
            self.client,
            self.sheet,
            self.sheet_number,
            self.date,
            self.scale,
            self.issued_by,
            self.unenclosed,
            self.redundant,
            self.total,
        ]
    }
}

pub(crate) fn labels(language: &str) -> Labels {
    if language.to_ascii_lowercase().starts_with("tr") {
        Labels {
            project: "Proje",
            project_number: "Proje no",
            client: "Yapı sahibi",
            sheet: "Pafta",
            sheet_number: "Pafta no",
            date: "Tarih",
            scale: "Ölçek",
            issued_by: "Hazırlayan",
            separator: ',',
            unenclosed: "(kapalı değil)",
            redundant: "(fazla)",
            total: "Toplam",
            language: "tr",
            pixels: FILE_PIXELS,
        }
    } else {
        Labels {
            project: "Project",
            project_number: "Project no.",
            client: "Client",
            sheet: "Sheet",
            sheet_number: "Sheet no.",
            date: "Date",
            scale: "Scale",
            issued_by: "Issued by",
            separator: '.',
            unenclosed: "(not enclosed)",
            redundant: "(redundant)",
            total: "Total",
            language: "en",
            pixels: FILE_PIXELS,
        }
    }
}

/// A text of a sheet or view as the person wrote it, kept next to its outline glyphs so that a
/// file format with text entities (DXF) can write the characters instead of the outlines.
#[derive(Debug, Clone)]
pub(crate) struct Note {
    /// The object the text belongs to.
    pub source: ObjectId,
    /// The characters; lines are separated by `\n`.
    pub text: String,
    /// The height in the units of `placement`.
    pub height: f64,
    /// Text space to the drawing: the origin is the anchor, rotation and position included.
    pub placement: Transform2,
    /// The horizontal anchor.
    pub halign: HAlign,
    /// The vertical anchor.
    pub valign: VAlign,
    /// The color.
    pub color: Color,
}

pub(crate) fn ink(gray: f32, width: f64) -> Pen {
    Pen {
        color: Color::new(gray, gray, gray, 1.0),
        width,
        cap: EndStyle::Butt,
        join: JoinStyle::Miter,
        linetype: None,
        linetype_overridden: false,
    }
}

pub(crate) fn polyline(points: &[(f64, f64)], closed: bool) -> Result<Curve2> {
    let vertices = points
        .iter()
        .map(|(x, y)| PolylineVertex::new(Point2::new(*x, *y), 0.0))
        .collect();
    Ok(Curve2::Polyline(Polyline2::new(vertices, closed)?))
}

fn stroke(source: ObjectId, curve: Curve2, pen: Pen) -> Item {
    Item {
        source,
        part: 0,
        layer: None,
        clip: None,
        kind: ItemKind::Stroke {
            curve,
            pieces: None,
            pen,
        },
    }
}

pub(crate) fn rectangle(source: ObjectId, x: (f64, f64), y: (f64, f64), pen: Pen) -> Result<Item> {
    let corners = [(x.0, y.0), (x.1, y.0), (x.1, y.1), (x.0, y.1)];
    Ok(stroke(source, polyline(&corners, true)?, pen))
}

pub(crate) fn line(source: ObjectId, a: (f64, f64), b: (f64, f64), pen: Pen) -> Result<Item> {
    Ok(stroke(source, polyline(&[a, b], false)?, pen))
}

pub(crate) fn shift(x: f64, y: f64) -> Transform2 {
    Transform2::from_matrix_unchecked(Matrix3::new(1.0, 0.0, x, 0.0, 1.0, y, 0.0, 0.0, 1.0))
}

/// A text placed at `at` and turned about it by `rotation` radians.
fn turned(at: Point2, rotation: f64) -> Transform2 {
    let (sin, cos) = rotation.sin_cos();
    Transform2::from_matrix_unchecked(Matrix3::new(cos, -sin, at.x, sin, cos, at.y, 0.0, 0.0, 1.0))
}

/// The angle and the anchor of a text that is to stand at `rotation`: one that would stand on its
/// head keeps its place and is turned around in it.
fn readable(rotation: f64, (halign, valign): (HAlign, VAlign)) -> (f64, HAlign, VAlign) {
    if rotation.cos() > -1.0e-6 {
        return (rotation, halign, valign);
    }
    let halign = match halign {
        HAlign::Left => HAlign::Right,
        HAlign::Right => HAlign::Left,
        other => other,
    };
    let valign = match valign {
        VAlign::Baseline | VAlign::Bottom => VAlign::Top,
        VAlign::Top => VAlign::Baseline,
        other => other,
    };
    (rotation + std::f64::consts::PI, halign, valign)
}

/// How far `t` turns, counterclockwise in radians.
fn turn_of(t: &Transform2) -> f64 {
    t.matrix()[(1, 0)].atan2(t.matrix()[(0, 0)])
}

/// How high each of two lines is that stand in the place of one.
const STACKED: f64 = 0.62;

/// The fonts of a sheet and the words of its second language.
#[derive(Default)]
pub(crate) struct Letters {
    pub fonts: Fonts,
    pub words: Option<Words>,
    /// Whether the texts stand in the rows of a table.
    pub tight: bool,
}

impl Letters {
    /// The letters of the sheets of `snapshot` whose labels are `l`.
    pub fn of(snapshot: &Snapshot, l: &Labels) -> Self {
        let mut words = Words::of(snapshot, l.language);
        if let Some(words) = &mut words {
            let second = Second::of(snapshot).language;
            if second.starts_with("tr") || second.starts_with("en") {
                for (from, to) in l.texts().into_iter().zip(labels(&second).texts()) {
                    words.add(from, to);
                }
            }
        }
        Self {
            words,
            ..Self::default()
        }
    }

    /// `text` and its second language in one line; `text` itself without one.
    pub fn joined(&self, text: &str) -> String {
        match self.words.as_ref().and_then(|w| Some((w, w.get(text)?))) {
            Some((words, second)) if words.alone => second,
            Some((_, second)) => format!("{text} / {second}"),
            None => text.to_owned(),
        }
    }

    /// What is written for `text` when a second language has it, and whether that is two lines in
    /// the place of one.
    fn both(&self, text: &str, valign: VAlign) -> Option<(String, bool)> {
        let words = self.words.as_ref()?;
        let whole = if text.contains('\n') {
            words.written(text)
        } else {
            words.get(text)
        };
        if let Some(second) = whole {
            if words.alone {
                return Some((second, false));
            }
            let one = !text.contains('\n') && !second.contains('\n');
            let stacked = one && (self.tight || valign == VAlign::Baseline);
            return Some((format!("{text}\n{second}"), stacked));
        }
        if !text.contains('\n') {
            return None;
        }
        let mut found = false;
        let mut lines = Vec::new();
        for line in text.lines() {
            let second = words.get(line);
            found |= second.is_some();
            if second.is_none() || !words.alone {
                lines.push(line.to_owned());
            }
            lines.extend(second);
        }
        found.then(|| (lines.join("\n"), false))
    }
}

/// The outline glyph items of `text` with its baseline start at `(x, y)` millimeters.
pub(crate) fn text_items(
    fonts: &Letters,
    source: ObjectId,
    text: &str,
    height: f64,
    at: (f64, f64),
    pen: Pen,
    notes: &mut Vec<Note>,
) -> Result<Vec<Item>> {
    text_block(
        fonts,
        source,
        text,
        height,
        (shift(at.0, at.1), HAlign::Left, VAlign::Baseline),
        pen,
        notes,
    )
}

/// The outline glyph items of `text` (one paragraph per line) placed by `placement` in sheet
/// millimeters and anchored by its alignment.
pub(crate) fn text_block(
    fonts: &Letters,
    source: ObjectId,
    text: &str,
    height: f64,
    (placement, halign, valign): (Transform2, HAlign, VAlign),
    pen: Pen,
    notes: &mut Vec<Note>,
) -> Result<Vec<Item>> {
    let (text, height, placement, valign) = match fonts.both(text, valign) {
        None => (Cow::Borrowed(text), height, placement, valign),
        Some((both, false)) => (Cow::Owned(both), height, placement, valign),
        Some((both, true)) => {
            // Two small lines take the place of the one, about its middle.
            let up = match valign {
                VAlign::Baseline => 0.35,
                VAlign::Bottom => 0.5,
                VAlign::Top => -0.5,
                VAlign::Middle => 0.0,
            };
            let placement = placement * shift(0.0, up * height);
            (
                Cow::Owned(both),
                STACKED * height,
                placement,
                VAlign::Middle,
            )
        }
    };
    let paragraphs: Vec<Paragraph> = text
        .lines()
        .map(|line| Paragraph {
            runs: vec![Run {
                text: line
                    .chars()
                    .map(|c| if c.is_control() { ' ' } else { c })
                    .collect(),
                ..Run::default()
            }],
            ..Paragraph::default()
        })
        .collect();
    if paragraphs
        .iter()
        .all(|p| p.runs.iter().all(|r| r.text.trim().is_empty()))
    {
        return Ok(Vec::new());
    }
    notes.push(Note {
        source,
        text: paragraphs
            .iter()
            .map(|p| p.runs.iter().map(|r| r.text.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n"),
        height,
        placement,
        halign,
        valign,
        color: pen.color,
    });
    let style = TextStyle {
        font: Some(BUNDLED_OUTLINE_FAMILY.to_owned()),
        ..TextStyle::default()
    };
    let input = TextInput {
        paragraphs: &paragraphs,
        height,
        width: 0.0,
        halign,
        valign,
        columns: Columns::default(),
        style: &style,
    };
    let laid = layout(
        &input,
        &Substitutions::default(),
        &fonts.fonts,
        &LayoutOptions {
            tolerance: Tolerance::DEFAULT,
            max_items: 100_000,
        },
    )?;
    let mut items = Vec::new();
    for run in laid.runs {
        match run.kind {
            RunKind::Outline { font, size, glyphs } => items.push(Item {
                source,
                part: 0,
                layer: None,
                clip: None,
                kind: ItemKind::Glyphs {
                    font,
                    size,
                    glyphs,
                    placement,
                    pen,
                },
            }),
            RunKind::Stroke(curves) => {
                for curve in curves {
                    let curve = curve.transformed(&placement, &Tolerance::DEFAULT)?;
                    items.push(stroke(source, curve, ink(0.0, 0.1 * height)));
                }
            }
        }
    }
    Ok(items)
}

pub(crate) use archbuilder_model::sheet_layout::cut;

/// The title block: the project information and the number, name and date of the sheet.
/// The room of a title block value, below its label, in millimeters.
const VALUE_ROOM: f64 = 6.6;
/// The text height under which a value is wrapped onto one more line instead of shrunk.
const READABLE: f64 = 2.2;

/// `text` in at most `lines` lines of about the same length, broken at spaces where one is near.
fn wrapped(text: &str, lines: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut at = 0;
    for left in (1..=lines).rev() {
        let want = (chars.len() - at).div_ceil(left);
        let mut end = at + want;
        if left > 1
            && end < chars.len()
            && let Some(space) = chars[at..=end].iter().rposition(|c| *c == ' ')
            && space > want / 2
        {
            end = at + space + 1;
        }
        let line: String = chars[at..end.min(chars.len())].iter().collect();
        if !line.trim().is_empty() {
            out.push(line.trim().to_owned());
        }
        at = end.min(chars.len());
    }
    out
}

/// The width of one line of `text` for a text height of 1, as it is laid out.
fn unit_width(fonts: &Letters, text: &str) -> Result<f64> {
    let paragraphs = [Paragraph {
        runs: vec![Run {
            text: text.chars().filter(|c| !c.is_control()).collect(),
            ..Run::default()
        }],
        ..Paragraph::default()
    }];
    let style = TextStyle {
        font: Some(BUNDLED_OUTLINE_FAMILY.to_owned()),
        ..TextStyle::default()
    };
    let laid = layout(
        &TextInput {
            paragraphs: &paragraphs,
            height: 1.0,
            width: 0.0,
            halign: HAlign::Left,
            valign: VAlign::Baseline,
            columns: Columns::default(),
            style: &style,
        },
        &Substitutions::default(),
        &fonts.fonts,
        &LayoutOptions {
            tolerance: Tolerance::DEFAULT,
            max_items: 100_000,
        },
    )?;
    Ok(laid.bounds.map_or(0.0, |(lo, hi)| hi.x - lo.x))
}

/// All of `text` in a cell `width` wide: at `height` when it fits, else smaller and on up to three
/// lines. Nothing is cut off.
fn fitted(fonts: &Letters, text: &str, height: f64, width: f64) -> Result<(String, f64)> {
    let mut best = (text.to_owned(), 0.0);
    for count in 1..=3_u8 {
        let lines = wrapped(text, usize::from(count));
        let mut widest = 0.0_f64;
        for line in &lines {
            widest = widest.max(unit_width(fonts, line)?);
        }
        let mut size = height.min(width / widest.max(f64::EPSILON));
        if lines.len() > 1 {
            size = size.min(VALUE_ROOM / (1.6 * f64::from(count)));
        }
        if size > best.1 {
            best = (lines.join("\n"), size);
        }
        if best.1 >= READABLE {
            break;
        }
    }
    Ok(best)
}

/// The scale denominator a view is drawn at.
fn view_scale(snapshot: &Snapshot, view: ObjectId) -> Option<f64> {
    let view = spatial::get(snapshot, view)?;
    archbuilder_model::view::settings_of(snapshot, &view)
        .map(|s| s.scale)
        .or_else(|| {
            archbuilder_model::model_view::ModelView::from_values(&view.values).map(|v| v.scale)
        })
}

/// The scales of the drawings on a sheet, each once.
fn scales(snapshot: &Snapshot, sheet: ObjectId) -> String {
    let mut scales: Vec<f64> = archbuilder_model::sheet::viewports(snapshot, sheet)
        .iter()
        .filter_map(|v| view_scale(snapshot, v.viewport.view))
        .collect();
    scales.sort_by(f64::total_cmp);
    scales.dedup();
    let scales: Vec<String> = scales.iter().map(|s| format!("1:{s}")).collect();
    let mut out = scales.join(", ");
    // Dimensions written without their unit have it named here.
    let plain = archbuilder_model::sheet::viewports(snapshot, sheet)
        .iter()
        .any(|v| annotation::units_hidden(snapshot, v.viewport.view));
    if plain {
        let unit = spatial::unit_settings(snapshot).length;
        if let Some(symbol) = unit.unit().map(|u| u.symbol) {
            out = format!("{out} ({symbol})");
        }
    }
    out
}

/// The revisions with a cloud on this sheet, the latest on top, above the title block.
fn revisions(
    snapshot: &Snapshot,
    fonts: &Letters,
    id: ObjectId,
    paper: &Sheet,
    (left, right, mut foot): (f64, f64, f64),
    notes: &mut Vec<Note>,
) -> Result<Vec<Item>> {
    let width = right - left;
    let (thin, value_pen) = (ink(0.0, 0.25), ink(0.0, 0.1));
    let mut items = Vec::new();
    for r in archbuilder_model::revision::on_sheet(snapshot, id) {
        if foot + 6.0 > paper.height - BORDER {
            break;
        }
        items.push(rectangle(id, (left, right), (foot, foot + 6.0), thin)?);
        for (value, at, wide) in [
            (r.number, left, 16.0),
            (r.date, left + 16.0, 24.0),
            (r.description, left + 40.0, width - 40.0),
        ] {
            let (value, height) = fitted(fonts, &fonts.joined(&value), 3.0, wide - 3.0)?;
            items.extend(text_block(
                fonts,
                id,
                &value,
                height,
                (shift(at + 1.5, foot + 1.0), HAlign::Left, VAlign::Bottom),
                value_pen,
                notes,
            )?);
        }
        foot += 6.0;
    }
    Ok(items)
}

/// A label and a value in the rectangle `area`: above each other, or in a low one side by side.
fn title_cell(
    fonts: &Letters,
    id: ObjectId,
    (label, value, height): (&str, &str, f64),
    area: Area,
    notes: &mut Vec<Note>,
) -> Result<Vec<Item>> {
    let [x0, y0, x1, y1] = area;
    let high = y1 - y0;
    let (label, value) = (&*fonts.joined(label), &*fonts.joined(value));
    let (label_pen, value_pen) = (ink(0.35, 0.1), ink(0.0, 0.1));
    let mut items = Vec::new();
    let beside = high < 9.0;
    let mut left = x0 + 1.5;
    if !label.is_empty() {
        let (at, wide) = if beside {
            ((left, y0 + high / 2.0 - 0.8), (x1 - x0) * 0.35 - 2.0)
        } else {
            ((left, y1 - 3.4), x1 - x0 - 3.0)
        };
        let (label, size) = fitted(fonts, label, 2.2_f64.min(high * 0.5), wide)?;
        items.extend(text_items(fonts, id, &label, size, at, label_pen, notes)?);
        if beside {
            left = x0 + (x1 - x0) * 0.35;
        }
    }
    let height = if beside {
        height.min(high * 0.5)
    } else {
        height
    };
    let (value, height) = fitted(fonts, value, height, x1 - left - 1.5)?;
    // One line stands on its baseline; several are stacked from the foot of the cell.
    let (anchor, y) = if value.contains('\n') {
        (VAlign::Bottom, y0 + 1.0_f64.min(high * 0.1))
    } else if beside {
        (VAlign::Baseline, y0 + (high - height * 0.7) / 2.0)
    } else {
        (VAlign::Baseline, y0 + 2.0)
    };
    items.extend(text_block(
        fonts,
        id,
        &value,
        height,
        (shift(left, y), HAlign::Left, anchor),
        value_pen,
        notes,
    )?);
    Ok(items)
}

/// What the project and the sheet `id` say, by the words of
/// [`archbuilder_model::title_block::WORDS`].
fn title_words(snapshot: &Snapshot, id: ObjectId, paper: &Sheet) -> [(&'static str, String); 11] {
    let info = spatial::project(snapshot);
    let field = |at: usize| {
        info.as_ref()
            .and_then(|p| types::text(&p.values, at))
            .unwrap_or_default()
            .to_owned()
    };
    let date = if paper.date.is_empty() {
        field(project::ISSUE_DATE)
    } else {
        paper.date.clone()
    };
    let values = [
        field(project::NAME),
        field(project::NUMBER),
        field(project::CLIENT),
        field(project::ADDRESS),
        field(project::AUTHOR),
        field(project::ORGANIZATION),
        paper.name.clone(),
        paper.number.clone(),
        date,
        scales(snapshot, id),
        sheet::sheets(snapshot).len().to_string(),
    ];
    let mut words = archbuilder_model::title_block::WORDS.into_iter();
    values.map(|value| (words.next().unwrap_or_default(), value))
}

/// The label, the value, its height and the cell of each part of the built-in block in `area`.
fn standard_cells<'a>(
    l: &Labels,
    words: &'a [(&'static str, String); 11],
    parts: &Parts,
) -> [(&'static str, String, f64, Area); 7] {
    let word = |name: &str| -> &'a str {
        words
            .iter()
            .find(|(n, _)| *n == name)
            .map_or("", |(_, v)| v.as_str())
    };
    let joined = |names: [&str; 2]| {
        names
            .map(word)
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let project_line = if word("project_number").is_empty() {
        word("project").to_owned()
    } else {
        format!(
            "{}  ({}: {})",
            word("project"),
            l.project_number,
            word("project_number")
        )
    };
    let [left, bottom, right, top] = parts.standard;
    let (width, height) = (right - left, top - bottom);
    let (split, row) = (left + width * 0.62, height / 3.0);
    let half = (split + right) / 2.0;
    let (first, second) = (bottom + 2.0 * row, bottom + row);
    let mut cells = [
        (l.project, project_line, 4.5, [left, first, split, top]),
        (
            l.sheet_number,
            word("sheet_number").to_owned(),
            6.0,
            [split, first, right, top],
        ),
        (
            l.sheet,
            word("sheet").to_owned(),
            5.0,
            [left, second, split, first],
        ),
        (
            l.date,
            word("date").to_owned(),
            4.0,
            [split, second, half, first],
        ),
        (
            l.scale,
            word("scale").to_owned(),
            4.0,
            [half, second, right, first],
        ),
        (
            l.client,
            joined(["client", "address"]),
            3.5,
            [left, bottom, split, second],
        ),
        (
            l.issued_by,
            joined(["author", "organization"]),
            3.5,
            [split, bottom, right, second],
        ),
    ];
    if parts.stacked {
        // From the top: client, issued by, project, sheet, date, scale and the number at the foot.
        let one = height / 7.0;
        for (cell, from_foot) in cells.iter_mut().zip([4.0, 0.0, 3.0, 2.0, 1.0, 6.0, 5.0]) {
            let y = bottom + one * from_foot;
            cell.3 = [left, y, right, y + one];
        }
    }
    cells
}

fn title_block(
    snapshot: &Snapshot,
    fonts: &Letters,
    id: ObjectId,
    paper: &Sheet,
    l: &Labels,
    notes: &mut Vec<Note>,
) -> Result<Vec<Item>> {
    let named = archbuilder_model::title_block::of_sheet(snapshot, id);
    let block = named.as_ref().map(|(_, b)| b.clone()).unwrap_or_default();
    let parts = Parts::new(paper.width, paper.height, &block);
    let words = title_words(snapshot, id, paper);
    let (thin, thick) = (ink(0.0, 0.25), ink(0.0, 0.5));
    let mut items = Vec::new();
    for (label, value, height, area) in standard_cells(l, &words, &parts) {
        items.push(frame_of(id, area, thin)?);
        items.extend(title_cell(fonts, id, (label, &value, height), area, notes)?);
    }
    for ((label, value), area) in block.rows().into_iter().zip(&parts.rows) {
        let filled = |text: &str| {
            words.iter().fold(text.to_owned(), |text, (word, value)| {
                text.replace(&format!("{{{word}}}"), value)
            })
        };
        items.push(frame_of(id, *area, thin)?);
        items.extend(title_cell(
            fonts,
            id,
            (&filled(label), &filled(value), 3.5),
            *area,
            notes,
        )?);
    }
    if let (Some(area), Some((named, _))) = (parts.logo, &named) {
        items.push(frame_of(id, area, thin)?);
        items.extend(logo_item(snapshot, *named, area)?);
    }
    // A strip is framed whole, also where nothing stands in it.
    let outer = if parts.stacked {
        parts.area(paper.height)
    } else {
        parts.standard
    };
    items.push(frame_of(id, outer, thick)?);
    items.extend(revisions(
        snapshot,
        fonts,
        id,
        paper,
        parts.revisions(),
        notes,
    )?);
    Ok(items)
}

fn frame_of(id: ObjectId, [x0, y0, x1, y1]: Area, pen: Pen) -> Result<Item> {
    rectangle(id, (x0, x1), (y0, y1), pen)
}

/// The logo of the title block type `block`, as large as `area` allows and centered in it.
fn logo_item(snapshot: &Snapshot, block: ObjectId, area: Area) -> Result<Option<Item>> {
    let Some(pixels) = archbuilder_model::title_block::logo(snapshot, block) else {
        return Ok(None);
    };
    let [x0, y0, x1, y1] = area;
    let (wide, high) = (f64::from(pixels.width()), f64::from(pixels.height()));
    let k = ((x1 - x0 - 3.0) / wide).min((y1 - y0 - 3.0) / high);
    if k <= 0.0 {
        return Ok(None);
    }
    let (wide, high) = (wide * k, high * k);
    let (x, y) = ((x0 + x1 - wide) / 2.0, (y0 + y1 - high) / 2.0);
    let corners = [(x, y), (x + wide, y), (x + wide, y + high), (x, y + high)];
    let vertices = corners
        .iter()
        .map(|(x, y)| PolylineVertex::new(Point2::new(*x, *y), 0.0))
        .collect();
    Ok(Some(Item {
        source: block,
        part: 0,
        layer: None,
        clip: None,
        kind: ItemKind::Image {
            image: arc_draft::image::Placed {
                path: block.to_string(),
                boundary: Polyline2::new(vertices, true)?,
                position: Point2::new(x, y),
                width: Vector2::new(wide, 0.0),
                height: Vector2::new(0.0, high),
                adjust: arc_draft::image::Adjust::default(),
            },
            opacity: 1.0,
            pixels: Some(pixels),
        },
    }))
}

/// The ink of a screen color on paper: a line is the lightness reversed, a fill a light tone.
fn paper_gray(color: Color, fill: bool) -> f32 {
    let lightness = ((color.r + color.g + color.b) / 3.0).clamp(0.0, 1.0);
    if fill {
        1.0 - 0.8 * (1.0 - lightness)
    } else {
        1.0 - lightness
    }
}

/// A line reads darker on paper than on a dark screen: the values of its hue taken as printed.
pub(crate) fn printed(color: Color) -> Color {
    let byte = |v: f32| {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a color channel in [0, 1]"
        )]
        let out = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        out
    };
    Color::from_srgb8([byte(color.r), byte(color.g), byte(color.b), 255])
}

fn pen_of(p: &Primitive, fill: bool) -> Pen {
    let base = p.color.as_ref().map_or(Color::WHITE, |c| c.value.rgba);
    let transparency = p.transparency.as_ref().map_or(0.0, |t| t.value);
    let gray = paper_gray(base, fill);
    let mut pen = ink(gray, 0.0);
    // What has a hue of its own (a room colour scheme, the line of a system) prints as it is;
    // the rest in gray.
    let spread = base.r.max(base.g).max(base.b) - base.r.min(base.g).min(base.b);
    if spread > 0.12 {
        pen.color = if fill { base } else { printed(base) };
    }
    // Narrowing to the file's precision is the intent: an opacity needs no more.
    #[expect(clippy::cast_possible_truncation, reason = "an opacity in [0, 1]")]
    let opacity = (1.0 - transparency.clamp(0.0, 1.0)) as f32;
    pen.color.a = base.a * opacity;
    pen.width = p
        .lineweight
        .as_ref()
        .and_then(|w| w.value)
        .filter(|w| w.is_finite() && *w >= 0.0)
        .unwrap_or(DEFAULT_LINEWEIGHT_MM);
    pen
}

/// The item of a primitive placed on the sheet; `None` for a shape the page does not draw.
fn placed_item(p: &Primitive, to_sheet: &Transform2) -> Result<Option<Item>> {
    let tol = Tolerance::DEFAULT;
    let kind = match transform_shape(&p.shape, to_sheet, &tol)? {
        Shape::Point(at) => ItemKind::Point {
            at,
            pen: pen_of(p, false),
        },
        Shape::Stroke { curve, drawn } => ItemKind::Stroke {
            curve,
            pieces: drawn,
            pen: pen_of(p, false),
        },
        Shape::Fill(region) => ItemKind::Fill {
            region,
            pen: pen_of(p, true),
        },
        Shape::Region(region) => ItemKind::RegionFill {
            region,
            pen: pen_of(p, true),
        },
        Shape::Image(image) => ItemKind::Image {
            image,
            opacity: 1.0,
            pixels: None,
        },
        Shape::Mask(_) | Shape::Glyphs { .. } => return Ok(None),
    };
    Ok(Some(Item {
        source: p.source,
        part: p.part,
        layer: None,
        clip: None,
        kind,
    }))
}

/// The items of the view `view` drawn as `drawing`, mapped by `to_sheet` (`k` sheet units per
/// view meter): its primitives and, for a plan view, its dimensions, notes and tags.
pub(crate) fn view_items(
    snapshot: &Snapshot,
    fonts: &Letters,
    l: &Labels,
    (view, drawing): (&Object, &ViewDrawing),
    (to_sheet, k): (&Transform2, f64),
    (notes, failed): (&mut Vec<Note>, &mut Vec<ObjectId>),
) -> Result<Vec<Item>> {
    let mut items = Vec::new();
    let pictures = Pictures {
        snapshot: snapshot.clone(),
        lines_only: false,
    };
    for p in &drawing.primitives {
        match placed_item(p, to_sheet) {
            Ok(Some(mut item)) => {
                if let ItemKind::Image { image, pixels, .. } = &mut item.kind {
                    *pixels = pictures.image(&image.path);
                }
                items.push(item);
            }
            Ok(None) => {}
            Err(_) => failed.push(p.source),
        }
    }
    // The level heads and grid labels of a section or elevation, as texts.
    let unit = spatial::unit_settings(snapshot);
    for t in &drawing.texts {
        let at = to_sheet.transform_point(&Point2::new(t.at[0], t.at[1]));
        let (halign, valign) = if t.centered {
            (HAlign::Center, VAlign::Middle)
        } else if t.right {
            (HAlign::Right, VAlign::Baseline)
        } else {
            (HAlign::Left, VAlign::Baseline)
        };
        let (rotation, halign, valign) = readable(t.rotation + turn_of(to_sheet), (halign, valign));
        items.extend(text_block(
            fonts,
            t.source,
            &t.text(unit, l.separator),
            t.height * k,
            (turned(at, rotation), halign, valign),
            ink(if t.muted { 0.35 } else { 0.0 }, 0.1),
            notes,
        )?);
    }
    if spatial::type_of(snapshot, view.id).as_deref() == Some(types::PLAN_VIEW) {
        items.extend(room_label_items(
            snapshot,
            fonts,
            l,
            (view.id, &unit),
            k,
            to_sheet,
            notes,
        )?);
        items.extend(crate::sheet_items::marker_items(
            snapshot, fonts, view.id, to_sheet, notes,
        )?);
    }
    // Plans, sections and elevations: empty for any other view.
    items.extend(annotation_items(
        snapshot,
        fonts,
        l.separator,
        view.id,
        to_sheet,
        k,
        (notes, failed),
    )?);
    Ok(items)
}

/// The legend of a plan's room colour scheme and of its map of the ground, with its upper left corner at `at` unless the view
/// has a place for it: a swatch and a value per line. Its items name the view as their source.
fn legend_items(
    snapshot: &Snapshot,
    fonts: &Letters,
    (view, separator): (&Object, char),
    at: (f64, f64),
    notes: &mut Vec<Note>,
) -> Result<Vec<Item>> {
    let source = view.id;
    let rooms = color_scheme::of_view(snapshot, view.id)
        .zip(archbuilder_model::view::levels_of(snapshot, view));
    let mut lines: Vec<(arc_base::Color, String)> = Vec::new();
    let mut at = at;
    if let Some((scheme, (storey, ..))) = rooms {
        at = scheme.place.map_or(at, |[x, y]| (x, y));
        lines.extend(
            color_scheme::legend(snapshot, storey, &scheme, separator)
                .into_iter()
                .map(|e| (e.color, e.value)),
        );
    }
    if let Some(map) = ground_map::of_view(snapshot, view.id) {
        let terrains = ground_map::terrains(snapshot, view);
        lines.extend(
            ground_map::classes(snapshot, &terrains, &map, separator)
                .into_iter()
                .map(|c| {
                    let value = format!("{} ({:.0} m²)", c.value, c.area);
                    (ground_map::on_paper(c.color), value)
                }),
        );
    }
    let mut items = Vec::new();
    let mut y = at.1 - SWATCH;
    for (color, value) in lines {
        let swatch = [(0.0, 0.0), (5.0, 0.0), (5.0, SWATCH), (0.0, SWATCH)];
        let vertices = swatch
            .iter()
            .map(|(dx, dy)| PolylineVertex::new(Point2::new(at.0 + dx, y + dy), 0.0))
            .collect();
        let mut pen = ink(0.0, 0.0);
        pen.color = color;
        items.push(Item {
            source,
            part: 0,
            layer: None,
            clip: None,
            kind: ItemKind::Fill {
                region: Polyline2::new(vertices, true)?,
                pen,
            },
        });
        items.extend(text_items(
            fonts,
            source,
            &cut(&value),
            3.0,
            (at.0 + 7.0, y + 0.5),
            ink(0.0, 0.1),
            notes,
        )?);
        y -= 5.5;
    }
    Ok(items)
}

/// Draws one viewport: the view's drawing at its scale, and its title line. `None` when the view
/// draws nothing.
#[allow(clippy::too_many_lines, reason = "the steps share the viewport")]
fn viewport_items(
    snapshot: &Snapshot,
    fonts: &Letters,
    l: &Labels,
    placed: &Placed,
    cancel: &Cancel,
    (notes, failed): (&mut Vec<Note>, &mut Vec<ObjectId>),
) -> Result<Option<(Vec<Item>, [f64; 4])>> {
    let Some(view) = spatial::get(snapshot, placed.viewport.view) else {
        return Ok(None);
    };
    let Some(drawing) = view_drawing(snapshot, &view, cancel) else {
        return Ok(None);
    };
    let turn = placed.viewport.turn(snapshot);
    let Some((lo, hi)) = drawing
        .bounds_turned(turn)
        .or_else(|| annotation_bounds(snapshot, view.id, turn))
    else {
        return Ok(None);
    };
    if !(drawing.scale.is_finite() && drawing.scale > 0.0) {
        return Ok(None);
    }
    // Meters of the view to millimeters of the sheet.
    let k = 1000.0 / drawing.scale;
    let (cx, cy) = ((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0);
    let (sin, cos) = turn.sin_cos();
    let to_sheet = Transform2::from_matrix_unchecked(Matrix3::new(
        k * cos,
        -k * sin,
        placed.viewport.x - k * cx,
        k * sin,
        k * cos,
        placed.viewport.y - k * cy,
        0.0,
        0.0,
        1.0,
    ));
    let mut items = Vec::new();
    if placed.viewport.colored
        && let Some(whole) = drawing.bounds()
        && let Some((image, pixels)) =
            crate::view_picture::of_view(snapshot, &view, whole, drawing.scale, l.pixels)
        && let Ok(image) = image.transformed(&to_sheet, &Tolerance::DEFAULT)
    {
        items.push(Item {
            source: view.id,
            part: 0,
            layer: None,
            clip: None,
            kind: ItemKind::Image {
                image,
                opacity: 1.0,
                pixels: Some(pixels),
            },
        });
    }
    items.extend(view_items(
        snapshot,
        fonts,
        l,
        (&*view, &drawing),
        (&to_sheet, k),
        (&mut *notes, &mut *failed),
    )?);
    items.extend(legend_items(
        snapshot,
        fonts,
        (&view, l.separator),
        (
            placed.viewport.x + k * (hi[0] - lo[0]) / 2.0 + 8.0,
            placed.viewport.y + k * (hi[1] - lo[1]) / 2.0 - 0.5,
        ),
        notes,
    )?);
    // The title line under the drawing: number, title, scale.
    let (left, right) = (
        placed.viewport.x - k * (hi[0] - lo[0]) / 2.0,
        placed.viewport.x + k * (hi[0] - lo[0]) / 2.0,
    );
    let base = placed.viewport.y - k * (hi[1] - lo[1]) / 2.0 - 8.0;
    let title = if placed.viewport.title.is_empty() {
        types::text(&view.values, 0).unwrap_or_default().to_owned()
    } else {
        placed.viewport.title.clone()
    };
    let scale = if (drawing.scale - drawing.scale.round()).abs() < 1e-9 {
        format!("1:{}", drawing.scale.round())
    } else {
        format!("1:{}", drawing.scale)
    };
    let source = placed.object.id;
    items.extend(text_items(
        fonts,
        source,
        &format!("{}  {}", placed.detail, fonts.joined(&cut(&title))),
        4.5,
        (left, base),
        ink(0.0, 0.1),
        notes,
    )?);
    items.extend(text_items(
        fonts,
        source,
        &scale,
        3.0,
        (left, base - 4.5),
        ink(0.2, 0.1),
        notes,
    )?);
    items.push(line(
        source,
        (left, base - 1.5),
        (right.max(left + 20.0), base - 1.5),
        ink(0.0, 0.35),
    )?);
    let half = (k * (hi[0] - lo[0]) / 2.0, k * (hi[1] - lo[1]) / 2.0);
    let frame = [
        placed.viewport.x - half.0,
        placed.viewport.y - half.1,
        placed.viewport.x + half.0,
        placed.viewport.y + half.1,
    ];
    Ok(Some((items, frame)))
}

/// The box of the annotations of a view that draws nothing else (a drafting view).
fn annotation_bounds(
    snapshot: &Snapshot,
    view: ObjectId,
    turn: f64,
) -> Option<([f64; 2], [f64; 2])> {
    let notes = annotation::drawing(snapshot, view, '.');
    ViewDrawing {
        source_revision: 0,
        scale: 1.0,
        primitives: annotation::primitives(&notes),
        texts: Vec::new(),
    }
    .bounds_turned(turn)
}

/// The room labels of the plan view `view` (name and number, area or state), centered on each
/// room's point, from the same function the window reads ([`room_labels::labels`]). They print
/// black like the annotation texts; `k` sheet millimeters per view meter.
fn room_label_items(
    snapshot: &Snapshot,
    fonts: &Letters,
    l: &Labels,
    (view, unit): (ObjectId, &UnitSettings),
    k: f64,
    to_sheet: &Transform2,
    notes: &mut Vec<Note>,
) -> Result<Vec<Item>> {
    let state_text = |s: State| match s {
        State::Redundant => l.redundant.to_owned(),
        State::Unenclosed => l.unenclosed.to_owned(),
        State::Enclosed => String::new(),
    };
    let mut items = Vec::new();
    for label in room_labels::labels(snapshot, view) {
        // A label beside its room has a thin leader to it.
        if let Some(line) = room_labels::leader_primitive(&label)
            && let Some(item) = placed_item(&line, to_sheet)?
        {
            items.push(item);
        }
        let at = to_sheet.transform_point(&Point2::new(label.at[0], label.at[1]));
        items.extend(text_block(
            fonts,
            label.room,
            &label.text(unit, l.separator, &state_text),
            label.height * k,
            (shift(at.x, at.y), HAlign::Center, VAlign::Middle),
            ink(0.0, 0.1),
            notes,
        )?);
    }
    Ok(items)
}

/// The dimensions, text notes and tags of the plan view `view`, from the same headless drawing the
/// window shows ([`annotation::drawing`]), placed on the sheet by `to_sheet` (`k` sheet
/// millimeters per view meter). Orphaned annotations print in gray.
fn annotation_items(
    snapshot: &Snapshot,
    fonts: &Letters,
    separator: char,
    view: ObjectId,
    to_sheet: &Transform2,
    k: f64,
    (out, failed): (&mut Vec<Note>, &mut Vec<ObjectId>),
) -> Result<Vec<Item>> {
    let notes = annotation::drawing(snapshot, view, separator);
    let mut items = Vec::new();
    for p in &annotation::primitives(&notes) {
        match placed_item(p, to_sheet) {
            Ok(Some(item)) => items.push(item),
            Ok(None) => {}
            Err(_) => failed.push(p.source),
        }
    }
    for t in &notes.texts {
        let at = to_sheet.transform_point(&Point2::new(t.at[0], t.at[1]));
        let (halign, valign) = match t.align {
            annotation::Align::Center => (HAlign::Center, VAlign::Middle),
            annotation::Align::TopLeft => (HAlign::Left, VAlign::Top),
        };
        let (rotation, halign, valign) = readable(t.rotation + turn_of(to_sheet), (halign, valign));
        let placement = turned(at, rotation);
        let gray = if t.orphaned { 0.5 } else { 0.0 };
        items.extend(text_block(
            fonts,
            t.annotation,
            &t.text,
            t.height * k,
            (placement, halign, valign),
            ink(gray, 0.1),
            out,
        )?);
    }
    Ok(items)
}

/// A sheet as drawn: its plot stream, and the texts the stream has as outlines.
pub(crate) struct Built {
    pub stream: PlotStream,
    pub notes: Vec<Note>,
    /// The drawn extent of each viewport: min x, min y, max x, max y in millimeters.
    pub frames: Vec<(ObjectId, [f64; 4])>,
}

/// The texts of all sheets of `snapshot` in `language`, each once with the sheet it is met on
/// first and what the second language has for it.
pub(crate) fn sheet_texts(
    snapshot: &Snapshot,
    language: &str,
) -> Result<Vec<(String, String, Option<String>)>> {
    let l = Labels {
        pixels: WINDOW_PIXELS,
        ..labels(language)
    };
    let letters = Letters::of(snapshot, &l);
    // The texts are read as they stand without the second language.
    let plain = Letters::default();
    let mut met = std::collections::HashSet::new();
    let mut out = Vec::new();
    for object in sheet::sheets(snapshot) {
        let Some(paper) = Sheet::from_values(&object.values) else {
            continue;
        };
        let cancel = Cancel::new();
        let built = sheet_stream(snapshot, &plain, object.id, &paper, &l, &cancel, &mut 0)?;
        for note in built.notes {
            for line in note.text.lines().map(str::trim) {
                // The number of a drawing stands before its title.
                let line = line.split_once("  ").map_or(line, |(_, title)| title);
                if line.chars().filter(|c| c.is_alphabetic()).count() > 1
                    && met.insert(line.to_owned())
                {
                    let second = letters.words.as_ref().and_then(|w| w.get(line));
                    out.push((line.to_owned(), paper.label(), second));
                }
            }
        }
    }
    Ok(out)
}

/// The plot stream of one sheet: border, title block and viewports.
pub(crate) fn sheet_stream(
    snapshot: &Snapshot,
    fonts: &Letters,
    id: ObjectId,
    paper: &Sheet,
    l: &Labels,
    cancel: &Cancel,
    skipped: &mut usize,
) -> Result<Built> {
    let mut items = Vec::new();
    let mut failed = Vec::new();
    let mut notes = Vec::new();
    let mut frames = Vec::new();
    let mut over = crate::sheet_items::sheet_item_items(
        snapshot,
        fonts,
        id,
        l.separator,
        (l.language, l.total),
        &mut notes,
    )?;
    // Imported files sent to the back lie under the views.
    let back: Vec<ObjectId> = sheet::items(snapshot, id)
        .iter()
        .filter(|(_, i)| i.kind == sheet::ItemKind::File && i.order <= 0)
        .map(|(o, _)| o.id)
        .collect();
    if !back.is_empty() {
        let (under, rest) = over.into_iter().partition(|i| back.contains(&i.source));
        items = under;
        over = rest;
    }
    for placed in sheet::viewports(snapshot, id) {
        match viewport_items(
            snapshot,
            fonts,
            l,
            &placed,
            cancel,
            (&mut notes, &mut failed),
        )? {
            Some((more, frame)) => {
                items.extend(more);
                frames.push((placed.object.id, frame));
            }
            None => *skipped += 1,
        }
    }
    items.extend(over);
    items.push(rectangle(
        id,
        (BORDER, paper.width - BORDER),
        (BORDER, paper.height - BORDER),
        ink(0.0, 0.5),
    )?);
    items.extend(title_block(snapshot, fonts, id, paper, l, &mut notes)?);
    failed.sort();
    failed.dedup();
    Ok(Built {
        stream: PlotStream {
            width: paper.width,
            height: paper.height,
            paper_color: Color::WHITE,
            area: [
                Point2::new(0.0, 0.0),
                Point2::new(paper.width, paper.height),
            ],
            clips: Vec::new(),
            items,
            failed,
        },
        notes,
        frames,
    })
}

/// A text of the preview: the characters with where and how they are placed.
#[derive(Debug, Clone)]
pub struct PreviewText {
    /// The characters; lines are separated by `\n`.
    pub text: String,
    /// The anchor in millimeters from the lower left corner of the page.
    pub at: [f64; 2],
    /// The text height in millimeters.
    pub height_mm: f64,
    /// The rotation, counterclockwise, in radians.
    pub rotation_rad: f64,
    /// The horizontal anchor.
    pub halign: HAlign,
    /// The vertical anchor.
    pub valign: VAlign,
    /// The color.
    pub color: Color,
}

/// The height of a swatch of the colour legend, in millimeters.
const SWATCH: f64 = 3.5;

/// A viewport or a sheet item of the preview, with where it is: what the window picks and moves.
#[derive(Debug, Clone)]
pub struct Handle {
    /// The viewport record or the sheet item record.
    pub id: ObjectId,
    /// Whether it is a viewport (else a sheet item).
    pub viewport: bool,
    /// Whether it is the colour legend of a plan, whose identifier is then the view.
    pub legend: bool,
    /// Whether it lies under the viewports: an imported file sent to the back.
    pub under: bool,
    /// The extent it covers: min x, min y, max x, max y in millimeters from the lower left.
    pub rect: [f64; 4],
    /// Its authored position, in millimeters (the one `set_view` and `set_item` take).
    pub at: [f64; 2],
}

/// A picture of the preview.
#[derive(Debug, Clone)]
pub struct PreviewPicture {
    /// Its corners in millimeters from the lower left corner of the page, from its own lower left
    /// counterclockwise.
    pub corners: [[f64; 2]; 4],
    /// The share of the width and, from the bottom, the height of the picture at each corner.
    pub shares: [[f64; 2]; 4],
    /// The pixels.
    pub pixels: std::sync::Arc<arc_base::bitmap::Bitmap>,
    /// An imported picture over the views: it covers their lines, as it does on paper.
    pub front: bool,
}

/// What a sheet looks like on screen: the page in millimeters, its lines, filled regions and
/// texts, flattened, and the viewports and items that can be moved.
#[derive(Debug, Clone, Default)]
pub struct Preview {
    /// The page width in millimeters.
    pub width: f64,
    /// The page height in millimeters.
    pub height: f64,
    /// The lines: points in millimeters from the lower left corner, gray (0 black), width in mm.
    pub lines: Vec<(Vec<[f64; 2]>, f32, f64)>,
    /// The filled regions: the loops of each (the outer loop first, then its holes) in
    /// millimeters from the lower left corner, and the color.
    pub fills: Vec<(Vec<Vec<[f64; 2]>>, Color)>,
    /// The texts.
    pub texts: Vec<PreviewText>,
    /// The logo of the title block: its rectangle in millimeters and its pixels.
    pub logo: Option<(Area, std::sync::Arc<arc_base::bitmap::Bitmap>)>,
    /// The other pictures: the colors of 3D views, and the scans and pictures that lie in views.
    pub pictures: Vec<PreviewPicture>,
    /// The viewports and sheet items, in drawing order.
    pub handles: Vec<Handle>,
}

/// The points of the closed `curve`, without the point that closes it again.
fn loop_points(curve: &Curve2) -> Vec<[f64; 2]> {
    use arc_geom::CurveFlatten;
    let mut points: Vec<[f64; 2]> = curve
        .flatten(0.05, 0.2, 4096)
        .map(|p| p.iter().map(|p| [p.x, p.y]).collect())
        .unwrap_or_default();
    if points.len() > 1 && points.first() == points.last() {
        points.pop();
    }
    points
}

/// The flattened loops of a region part: the outer loop, then its holes.
fn part_loops(part: &arc_geom::RegionPart) -> Vec<Vec<[f64; 2]>> {
    use arc_geom::CurveFlatten;
    std::iter::once(part.outer())
        .chain(part.holes())
        .map(|l| {
            // Each edge gives its points but the last, which starts the next.
            l.curves()
                .iter()
                .flat_map(|c| {
                    let mut points: Vec<[f64; 2]> = c
                        .flatten(0.05, 0.2, 4096)
                        .map(|p| p.iter().map(|p| [p.x, p.y]).collect())
                        .unwrap_or_default();
                    points.pop();
                    points
                })
                .collect()
        })
        .collect()
}

/// The viewports and items of `sheet` with where they are and what they cover.
fn handles(
    snapshot: &Snapshot,
    sheet: ObjectId,
    frames: &[(ObjectId, [f64; 4])],
    covers: &std::collections::BTreeMap<ObjectId, [f64; 4]>,
) -> Vec<Handle> {
    let placed = sheet::viewports(snapshot, sheet);
    let mut out: Vec<Handle> = frames
        .iter()
        .filter_map(|(id, rect)| {
            let p = placed.iter().find(|p| p.object.id == *id)?;
            Some(Handle {
                id: *id,
                viewport: true,
                legend: false,
                under: false,
                rect: *rect,
                at: [p.viewport.x, p.viewport.y],
            })
        })
        .collect();
    for (record, item) in sheet::items(snapshot, sheet) {
        if let Some(rect) = covers.get(&record.id) {
            out.push(Handle {
                id: record.id,
                viewport: false,
                legend: false,
                under: item.kind == sheet::ItemKind::File && item.order <= 0,
                rect: *rect,
                at: [item.x, item.y],
            });
        }
    }
    for p in &placed {
        let view = p.viewport.view;
        if let Some(rect) = covers.get(&view)
            && color_scheme::of_view(snapshot, view).is_some()
        {
            out.push(Handle {
                id: view,
                viewport: false,
                legend: true,
                under: false,
                rect: *rect,
                at: [rect[0], rect[3]],
            });
        }
    }
    out
}

/// The texts of a preview; each counts for what its source covers.
fn preview_texts(notes: &[Note], cover: &mut impl FnMut(ObjectId, [f64; 2])) -> Vec<PreviewText> {
    notes
        .iter()
        .map(|n| {
            let m = n.placement.matrix();
            let at = n.placement.transform_point(&Point2::new(0.0, 0.0));
            cover(n.source, [at.x, at.y]);
            PreviewText {
                text: n.text.clone(),
                at: [at.x, at.y],
                height_mm: n.height,
                rotation_rad: m[(1, 0)].atan2(m[(0, 0)]),
                halign: n.halign,
                valign: n.valign,
                color: n.color,
            }
        })
        .collect()
}

/// The preview of `sheet` as the publication would draw it from `snapshot`.
///
/// # Errors
/// `ab.io.publish_sheet_unknown` for an object that is not a sheet, and the errors of drawing.
#[allow(clippy::too_many_lines, reason = "the steps share the page")]
pub fn preview(snapshot: &Snapshot, sheet: ObjectId, language: &str) -> Result<Preview> {
    use arc_geom::CurveFlatten;
    let object = spatial::get(snapshot, sheet)
        .filter(|o| spatial::type_of(snapshot, o.id).as_deref() == Some(types::SHEET))
        .ok_or_else(|| Error::new(codes::PUBLISH_SHEET_UNKNOWN))?;
    let paper =
        Sheet::from_values(&object.values).ok_or_else(|| Error::new(codes::PUBLISH_FAILED))?;
    let mut skipped = 0;
    let l = Labels {
        pixels: WINDOW_PIXELS,
        ..labels(language)
    };
    let built = sheet_stream(
        snapshot,
        &Letters::of(snapshot, &l),
        sheet,
        &paper,
        &l,
        &Cancel::new(),
        &mut skipped,
    )?;
    // What each sheet item covers: the box of everything drawn with its record as the source.
    let mut covers: std::collections::BTreeMap<ObjectId, [f64; 4]> =
        std::collections::BTreeMap::new();
    let mut cover = |id: ObjectId, p: [f64; 2]| {
        let r = covers.entry(id).or_insert([p[0], p[1], p[0], p[1]]);
        *r = [
            r[0].min(p[0]),
            r[1].min(p[1]),
            r[2].max(p[0]),
            r[3].max(p[1]),
        ];
    };
    let mut lines = Vec::new();
    let mut fills = Vec::new();
    let mut logo = None;
    let mut pictures = Vec::new();
    let block = archbuilder_model::title_block::of_sheet(snapshot, sheet).map(|(id, _)| id);
    for item in &built.stream.items {
        match &item.kind {
            ItemKind::Image {
                image,
                pixels: Some(pixels),
                ..
            } if Some(item.source) == block => {
                let (p, w, h) = (image.position, image.width, image.height);
                logo = Some(([p.x, p.y, p.x + w.x, p.y + h.y], pixels.clone()));
            }
            ItemKind::Image {
                image,
                pixels: Some(pixels),
                ..
            } => {
                let (p, w, h) = (image.position, image.width, image.height);
                let mut corners = [p, p + w, p + w + h, p + h];
                // A cut picture shows its boundary alone.
                if let [a, b, c, d] = image.boundary.vertices()
                    && !image.is_whole()
                {
                    corners = [a.point, b.point, c.point, d.point];
                }
                let front = spatial::get(snapshot, item.source)
                    .filter(|_| {
                        spatial::type_of(snapshot, item.source).as_deref()
                            == Some(types::SHEET_ITEM)
                    })
                    .and_then(|o| sheet::Item::from_values(&o.values))
                    .is_some_and(|i| i.order > 0);
                // An imported picture is picked and moved by what it shows.
                if spatial::type_of(snapshot, item.source).as_deref() == Some(types::SHEET_ITEM) {
                    for q in corners {
                        cover(item.source, [q.x, q.y]);
                    }
                }
                pictures.push(PreviewPicture {
                    shares: corners.map(|q| image.unit(q)),
                    corners: corners.map(|q| [q.x, q.y]),
                    pixels: pixels.clone(),
                    front,
                });
            }
            ItemKind::Stroke { curve, pieces, pen } => {
                let curves: Vec<&Curve2> = match pieces {
                    Some(pieces) => pieces
                        .iter()
                        .filter_map(|p| match p {
                            arc_draft::clip::Piece::Curve(c) => Some(c),
                            arc_draft::clip::Piece::Point(_) => None,
                        })
                        .collect(),
                    None => vec![curve],
                };
                for c in curves {
                    if let Ok(points) = c.flatten(0.05, 0.2, 4096) {
                        let points: Vec<[f64; 2]> = points.iter().map(|p| [p.x, p.y]).collect();
                        for p in &points {
                            cover(item.source, *p);
                        }
                        lines.push((points, pen.color.r, pen.width));
                    }
                }
            }
            ItemKind::Fill { region, pen } => {
                let outer = loop_points(&Curve2::Polyline(region.clone()));
                for p in &outer {
                    cover(item.source, *p);
                }
                fills.push((vec![outer], pen.color));
            }
            ItemKind::RegionFill { region, pen } => {
                for part in region.parts() {
                    let loops = part_loops(part);
                    for p in loops.iter().flatten() {
                        cover(item.source, *p);
                    }
                    fills.push((loops, pen.color));
                }
            }
            ItemKind::Point { .. }
            | ItemKind::Mask { .. }
            | ItemKind::Glyphs { .. }
            | ItemKind::Image { .. } => {}
        }
    }
    let texts = preview_texts(&built.notes, &mut cover);
    let handles = handles(snapshot, sheet, &built.frames, &covers);
    Ok(Preview {
        width: paper.width,
        height: paper.height,
        lines,
        fills,
        texts,
        logo,
        pictures,
        handles,
    })
}

/// Publishes the sheets of `snapshot` as one PDF with a page and a bookmark per sheet.
///
/// # Errors
/// `ab.io.publish_no_sheets` when there is nothing to publish, `ab.io.publish_sheet_unknown` for
/// an identifier that is not a sheet, `ab.io.publish_failed` when a sheet cannot be drawn or the
/// file cannot be written, and the limit and cancel errors of `arc-io-pdf`.
pub fn publish_pdf(snapshot: &Snapshot, options: &PublishOptions) -> Result<Published> {
    let all = sheet::sheets(snapshot);
    let chosen: Vec<_> = match &options.sheets {
        None => all,
        Some(ids) => {
            let mut out = Vec::new();
            for id in ids {
                let found = spatial::get(snapshot, *id)
                    .filter(|o| spatial::type_of(snapshot, o.id).as_deref() == Some(types::SHEET))
                    .ok_or_else(|| Error::new(codes::PUBLISH_SHEET_UNKNOWN))?;
                out.push(found);
            }
            out
        }
    };
    if chosen.is_empty() {
        return Err(Error::new(codes::PUBLISH_NO_SHEETS));
    }
    let l = labels(&options.language);
    let fonts = Letters::of(snapshot, &l);
    let cancel = Cancel::new();
    let mut views: Vec<ObjectId> = chosen
        .iter()
        .flat_map(|s| sheet::viewports(snapshot, s.id))
        .map(|p| p.viewport.view)
        .collect();
    views.sort_unstable();
    views.dedup();
    archbuilder_model::drawing::prepare(snapshot, &views, &cancel);
    let mut skipped = 0;
    let mut streams = Vec::new();
    let mut numbers = Vec::new();
    for object in &chosen {
        let paper =
            Sheet::from_values(&object.values).ok_or_else(|| Error::new(codes::PUBLISH_FAILED))?;
        streams.push(
            sheet_stream(
                snapshot,
                &fonts,
                object.id,
                &paper,
                &l,
                &cancel,
                &mut skipped,
            )?
            .stream,
        );
        numbers.push(paper.number);
    }
    let project_name = spatial::project(snapshot)
        .and_then(|p| types::text(&p.values, types::project::NAME).map(str::to_owned));
    let mut write = WriteOptions {
        limits: options.limits,
        title: project_name.filter(|n| !n.chars().any(char::is_control)),
        outline: numbers
            .iter()
            .enumerate()
            .map(|(page, number)| OutlineEntry::new(number.clone(), page))
            .collect(),
        ..WriteOptions::default()
    };
    let refs: Vec<&PlotStream> = streams.iter().collect();
    let out = write_pdf(&refs, &mut write)?;
    let bytes = out.bytes;
    let checksum = blake3::hash(&bytes).to_hex().to_string();
    Ok(Published {
        bytes,
        revision: snapshot.revision(),
        sheets: numbers,
        checksum,
        skipped,
    })
}

/// One sheet of `snapshot` as an SVG drawing of its paper size.
///
/// # Errors
/// `ab.io.publish_sheet_unknown` for an identifier that is not a sheet, `ab.io.publish_failed`
/// when it cannot be drawn, and the limit errors of `arc-io-pdf`.
pub fn publish_svg(
    snapshot: &Snapshot,
    sheet: ObjectId,
    language: &str,
    limits: Limits,
) -> Result<Vec<u8>> {
    let object = spatial::get(snapshot, sheet)
        .filter(|o| spatial::type_of(snapshot, o.id).as_deref() == Some(types::SHEET))
        .ok_or_else(|| Error::new(codes::PUBLISH_SHEET_UNKNOWN))?;
    let paper =
        Sheet::from_values(&object.values).ok_or_else(|| Error::new(codes::PUBLISH_FAILED))?;
    let l = labels(language);
    let stream = sheet_stream(
        snapshot,
        &Letters::of(snapshot, &l),
        object.id,
        &paper,
        &l,
        &Cancel::new(),
        &mut 0,
    )?
    .stream;
    let mut write = WriteOptions {
        limits,
        title: Some(paper.number).filter(|n| !n.chars().any(char::is_control)),
        ..WriteOptions::default()
    };
    Ok(write_svg(&stream, &mut write)?.bytes)
}

/// The identifier of the SVG export.
pub const EXPORT_SVG: &str = "archbuilder.file.export_svg";

/// Parameters of `archbuilder.file.export_svg`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SvgParams {
    /// The file to write, inside the session's write roots.
    #[schemars(length(min = 1, max = 4095))]
    pub path: String,
    /// The sheet, by number, name or identifier; the first in number order by default.
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub sheet: Option<String>,
    /// The language of the title block labels; that of the project by default.
    #[serde(default)]
    #[schemars(length(max = 16))]
    pub language: Option<String>,
}

/// What `archbuilder.file.export_svg` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ExportedSvg {
    /// The bytes written.
    pub bytes: usize,
}

/// The day of a time, `YYYY-MM-DD`.
pub(crate) fn iso_date(millis: u64) -> String {
    iso8601(millis).chars().take(10).collect()
}

/// The language of a sheet: the one asked for, else that of the project, else of the interface.
pub(crate) fn sheet_language(ctx: &Context<'_>, asked: Option<String>) -> String {
    asked
        .or_else(|| spatial::language(ctx.snapshot()).map(str::to_owned))
        .or_else(|| {
            ctx.setting("app.language")
                .and_then(|v| v.as_str().map(str::to_owned))
        })
        .unwrap_or_default()
}

fn svg_command(ctx: &mut Context<'_>, p: SvgParams) -> Result<ExportedSvg> {
    ctx.checkpoint()?;
    let id = match &p.sheet {
        Some(name) => sheet::find(ctx.snapshot(), name),
        None => sheet::sheets(ctx.snapshot()).first().map(|s| s.id),
    }
    .ok_or_else(|| Error::new(codes::PUBLISH_SHEET_UNKNOWN))?;
    let language = sheet_language(ctx, p.language);
    let bytes = publish_svg(ctx.snapshot(), id, &language, *ctx.limits())?;
    archbuilder_commands::export_file::write(ctx, Path::new(&p.path), &bytes)?;
    Ok(ExportedSvg { bytes: bytes.len() })
}

/// The identifier of the publish command.
pub const PUBLISH_PDF: &str = "archbuilder.file.publish_pdf";

/// Parameters of `archbuilder.file.publish_pdf`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PublishParams {
    /// The file to write, inside the session's write roots.
    #[schemars(length(min = 1, max = 4095))]
    pub path: String,
    /// The sheets to publish, in page order, each by number, name or identifier; every sheet in
    /// number order by default.
    #[serde(default)]
    #[schemars(length(max = 10000))]
    pub sheets: Option<Vec<String>>,
    /// The language of the title block labels (`tr` or `en`); that of the project by default.
    #[serde(default)]
    #[schemars(length(max = 16))]
    pub language: Option<String>,
    /// A saved sheet set to publish, instead of `sheets`.
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub set: Option<String>,
    /// Writes one file per sheet, each named after `path` and the sheet's number.
    #[serde(default)]
    pub separate: bool,
}

/// What `archbuilder.file.publish_pdf` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PublishedPdf {
    /// The name of the file written, without its directory.
    pub file: String,
    /// The names of every file written: one, or one per sheet.
    pub files: Vec<String>,
    /// The bytes written.
    pub bytes: u64,
    /// The document revision the sheets were drawn from, recorded in the publication.
    pub revision: u64,
    /// The numbers of the sheets published.
    pub sheets: Vec<String>,
    /// The BLAKE3 checksum of the file.
    pub checksum: String,
    /// The viewports left out because their view draws nothing.
    pub skipped: usize,
    /// The publication record.
    pub publication: IdParam,
}

struct Message {
    message_id: &'static str,
}

/// One file per sheet, named after `path` and the sheet's number; `options` is left naming
/// every one of those sheets.
fn one_per_sheet(
    snapshot: &Snapshot,
    path: &Path,
    options: &mut PublishOptions,
) -> Result<Vec<(String, Vec<u8>)>> {
    let all = options
        .sheets
        .clone()
        .unwrap_or_else(|| sheet::sheets(snapshot).iter().map(|s| s.id).collect());
    let stem = path
        .file_stem()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let mut singles: Vec<(String, Vec<u8>)> = Vec::new();
    for id in &all {
        options.sheets = Some(vec![*id]);
        let one = publish_pdf(snapshot, options)?;
        let number: String = one
            .sheets
            .iter()
            .flat_map(|n| n.chars())
            .map(|c| {
                if c.is_alphanumeric() || "-_.".contains(c) {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let name = format!("{stem}-{number}.pdf");
        if singles.iter().any(|(n, _)| *n == name) {
            return Err(Error::new(codes::PUBLISH_FAILED));
        }
        singles.push((name, one.bytes));
    }
    options.sheets = Some(all);
    Ok(singles)
}

fn publish_command(ctx: &mut Context<'_>, p: PublishParams) -> Result<PublishedPdf> {
    let password = crate::pdf_lock::take();
    ctx.checkpoint()?;
    let path = Path::new(&p.path);
    let file = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_owned();
    let language = sheet_language(ctx, p.language);
    let sheets = p
        .sheets
        .map(|names| {
            names
                .iter()
                .map(|n| sheet::find(ctx.snapshot(), n))
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| Error::new(codes::PUBLISH_SHEET_UNKNOWN))
        })
        .transpose()?;
    let sheets = match p.set {
        Some(name) if sheets.is_none() => Some(
            sheet::set_of(ctx.snapshot(), &name)
                .ok_or_else(|| Error::new(codes::PUBLISH_SHEET_UNKNOWN))?
                .1,
        ),
        Some(_) => return Err(Error::new(codes::PUBLISH_SHEET_UNKNOWN)),
        None => sheets,
    };
    let mut options = PublishOptions {
        sheets,
        language,
        limits: *ctx.limits(),
    };
    let mut singles = if p.separate {
        one_per_sheet(ctx.snapshot(), path, &mut options)?
    } else {
        Vec::new()
    };
    let mut published = publish_pdf(ctx.snapshot(), &options)?;
    if let Some(password) = &password {
        for (_, bytes) in &mut singles {
            *bytes = crate::pdf_lock::lock(bytes, password)?;
        }
        published.bytes = crate::pdf_lock::lock(&published.bytes, password)?;
        published.checksum = blake3::hash(&published.bytes).to_hex().to_string();
    }
    // The command's own snapshot is a candidate one revision above the document it started from;
    // the publication froze the document's revision.
    published.revision = ctx.txn()?.base().revision();
    let project =
        spatial::project(ctx.snapshot()).ok_or_else(|| Error::new(codes::NO_STRUCTURE))?;
    let id: ObjectId = ctx.new_id();
    let record = sheet::Publication {
        file: file.clone(),
        revision: published.revision,
        date: iso_date(ctx.now_unix_millis()),
        sheets: published.sheets.clone(),
        checksum: published.checksum.clone(),
    };
    let header = Header {
        owner: Some(project.id),
        ..Header::default()
    };
    ctx.txn()?
        .create(types::PUBLICATION, id, header, record.values())?;
    let mut files = Vec::new();
    if p.separate {
        for (name, bytes) in singles {
            archbuilder_commands::export_file::write(ctx, &path.with_file_name(&name), &bytes)?;
            files.push(name);
        }
    } else {
        archbuilder_commands::export_file::write(ctx, path, &published.bytes)?;
        files.push(file.clone());
    }
    Ok(PublishedPdf {
        file,
        files,
        bytes: u64::try_from(published.bytes.len()).unwrap_or(u64::MAX),
        revision: published.revision,
        sheets: published.sheets,
        checksum: published.checksum,
        skipped: published.skipped,
        publication: IdParam(id),
    })
}

/// Registers `archbuilder.file.publish_pdf`: it writes the file and records the publication in
/// one undoable transaction (the file stays when the record is undone).
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            PUBLISH_PDF,
            Message {
                message_id: "ab-io-command-publish-pdf-label",
            }
            .message_id,
            Message {
                message_id: "ab-io-command-publish-pdf-description",
            }
            .message_id,
            publish_command,
        )
        .with_permissions([Permission::Read, Permission::Edit, Permission::FileWrite]),
    )?;
    registry.register(
        CommandSpec::new(
            EXPORT_SVG,
            Message {
                message_id: "ab-io-command-export-svg-label",
            }
            .message_id,
            Message {
                message_id: "ab-io-command-export-svg-description",
            }
            .message_id,
            svg_command,
        )
        .with_undo(arc_command::UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileWrite]),
    )
}
