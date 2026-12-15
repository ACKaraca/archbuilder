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
//! One bookmark per sheet is added to the file (see [`add_bookmarks`]).

use std::fmt::Write as _;

use std::io::Write;
use std::path::Path;

use arc_base::math::{Matrix3, Point2, Transform2};
use arc_base::{Cancel, Color, Error, Limits, ObjectId, Result, Tolerance};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry};
use arc_doc::{Header, Object, Snapshot};
use arc_draft::display::{Primitive, Shape};
use arc_draft::fonts::{BUNDLED_OUTLINE_FAMILY, Fonts, Substitutions};
use arc_draft::plot::{Item, ItemKind, PlotStream};
use arc_draft::plot_style::{DEFAULT_LINEWEIGHT_MM, EndStyle, JoinStyle, Pen};
use arc_draft::text::{Paragraph, Run};
use arc_draft::text_layout::{
    Columns, HAlign, LayoutOptions, RunKind, TextInput, TextStyle, VAlign, layout,
};
use arc_geom::{Curve2, Polyline2, PolylineVertex};
use arc_io_pdf::{WriteOptions, write_pdf};
use archbuilder_model::annotation;
use archbuilder_model::drawing::{ViewDrawing, view_drawing};
use archbuilder_model::sheet::{self, Placed, Sheet};
use archbuilder_model::spatial;
use archbuilder_model::types::{self, project};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::time::iso8601;

/// The distance of the sheet border from the edge of the paper, in millimeters.
pub const BORDER: f64 = 10.0;
/// The width of the title block, in millimeters (less on a narrow sheet).
pub(crate) const BLOCK_WIDTH: f64 = 180.0;
/// The height of the title block, in millimeters.
pub(crate) const BLOCK_HEIGHT: f64 = 36.0;
/// The most characters of a title block value; longer text is cut (the block has no room).
const MAX_VALUE_CHARS: usize = 48;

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
    issued_by: &'static str,
    /// The decimal separator of measured values in annotations.
    pub separator: char,
    total: &'static str,
    language: &'static str,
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
            issued_by: "Hazırlayan",
            separator: ',',
            total: "Toplam",
            language: "tr",
        }
    } else {
        Labels {
            project: "Project",
            project_number: "Project no.",
            client: "Client",
            sheet: "Sheet",
            sheet_number: "Sheet no.",
            date: "Date",
            issued_by: "Issued by",
            separator: '.',
            total: "Total",
            language: "en",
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

fn geometry_failure(source: &str) -> Error {
    Error::new(codes::PUBLISH_FAILED).with_arg("reason", source)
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

/// The outline glyph items of `text` with its baseline start at `(x, y)` millimeters.
pub(crate) fn text_items(
    fonts: &Fonts,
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
    fonts: &Fonts,
    source: ObjectId,
    text: &str,
    height: f64,
    (placement, halign, valign): (Transform2, HAlign, VAlign),
    pen: Pen,
    notes: &mut Vec<Note>,
) -> Result<Vec<Item>> {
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
        fonts,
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

pub(crate) fn cut(text: &str) -> String {
    text.chars().take(MAX_VALUE_CHARS).collect()
}

/// The title block: the project information and the number, name and date of the sheet.
fn title_block(
    snapshot: &Snapshot,
    fonts: &Fonts,
    id: ObjectId,
    paper: &Sheet,
    l: &Labels,
    notes: &mut Vec<Note>,
) -> Result<Vec<Item>> {
    let info = spatial::project(snapshot);
    let field = |at: usize| {
        info.as_ref()
            .and_then(|p| types::text(&p.values, at))
            .unwrap_or_default()
            .to_owned()
    };
    let width = BLOCK_WIDTH.min(paper.width - 2.0 * BORDER);
    let (right, bottom) = (paper.width - BORDER, BORDER);
    let (left, top) = (right - width, bottom + BLOCK_HEIGHT);
    let split = left + width * 0.62;
    let thin = ink(0.0, 0.25);
    let mut items = vec![rectangle(id, (left, right), (bottom, top), ink(0.0, 0.5))?];
    let row = BLOCK_HEIGHT / 3.0;
    items.push(line(id, (left, bottom + row), (right, bottom + row), thin)?);
    items.push(line(
        id,
        (left, bottom + 2.0 * row),
        (right, bottom + 2.0 * row),
        thin,
    )?);
    items.push(line(id, (split, bottom), (split, top), thin)?);
    let date = if paper.date.is_empty() {
        field(project::ISSUE_DATE)
    } else {
        paper.date.clone()
    };
    let project_name = field(project::NAME);
    let number = field(project::NUMBER);
    let project_line = if number.is_empty() {
        project_name
    } else {
        format!("{project_name}  ({}: {number})", l.project_number)
    };
    let issued = [field(project::AUTHOR), field(project::ORGANIZATION)]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    let client = [field(project::CLIENT), field(project::ADDRESS)]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    // (label, value, column left, row from the top, value height)
    let cells: [(&str, String, f64, usize, f64); 6] = [
        (l.project, project_line, left, 0, 4.5),
        (l.sheet_number, paper.number.clone(), split, 0, 6.0),
        (l.sheet, paper.name.clone(), left, 1, 5.0),
        (l.date, date, split, 1, 4.5),
        (l.client, client, left, 2, 3.5),
        (l.issued_by, issued, split, 2, 3.5),
    ];
    let label_pen = ink(0.35, 0.1);
    let value_pen = ink(0.0, 0.1);
    for (label, value, x, from_top, height) in cells {
        let row_bottom = bottom + (2.0 - f64::from(u8::try_from(from_top).unwrap_or(0))) * row;
        items.extend(text_items(
            fonts,
            id,
            label,
            2.2,
            (x + 1.5, row_bottom + row - 3.4),
            label_pen,
            notes,
        )?);
        items.extend(text_items(
            fonts,
            id,
            &cut(&value),
            height,
            (x + 1.5, row_bottom + 2.0),
            value_pen,
            notes,
        )?);
    }
    Ok(items)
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

fn pen_of(p: &Primitive, fill: bool) -> Pen {
    let base = p.color.as_ref().map_or(Color::WHITE, |c| c.value.rgba);
    let transparency = p.transparency.as_ref().map_or(0.0, |t| t.value);
    let gray = paper_gray(base, fill);
    let mut pen = ink(gray, 0.0);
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
    let kind = match &p.shape {
        Shape::Point(q) => ItemKind::Point {
            at: to_sheet * q,
            pen: pen_of(p, false),
        },
        Shape::Stroke { curve, drawn } => ItemKind::Stroke {
            curve: curve.transformed(to_sheet, &tol)?,
            pieces: match drawn {
                Some(pieces) => Some(
                    pieces
                        .iter()
                        .map(|piece| {
                            Ok(match piece {
                                arc_draft::clip::Piece::Point(q) => {
                                    arc_draft::clip::Piece::Point(to_sheet * q)
                                }
                                arc_draft::clip::Piece::Curve(c) => {
                                    arc_draft::clip::Piece::Curve(c.transformed(to_sheet, &tol)?)
                                }
                            })
                        })
                        .collect::<Result<Vec<_>>>()?,
                ),
                None => None,
            },
            pen: pen_of(p, false),
        },
        Shape::Fill(polyline) => ItemKind::Fill {
            region: match Curve2::Polyline(polyline.clone()).transformed(to_sheet, &tol)? {
                Curve2::Polyline(q) => q,
                _ => return Ok(None),
            },
            pen: pen_of(p, true),
        },
        Shape::Region(region) => ItemKind::RegionFill {
            region: region.transformed(to_sheet, &tol)?,
            pen: pen_of(p, true),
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
    fonts: &Fonts,
    separator: char,
    (view, drawing): (&Object, &ViewDrawing),
    (to_sheet, k): (&Transform2, f64),
    (notes, failed): (&mut Vec<Note>, &mut Vec<ObjectId>),
) -> Result<Vec<Item>> {
    let mut items = Vec::new();
    for p in &drawing.primitives {
        match placed_item(p, to_sheet) {
            Ok(Some(item)) => items.push(item),
            Ok(None) => {}
            Err(_) => failed.push(p.source),
        }
    }
    if spatial::type_of(snapshot, view.id).as_deref() == Some(types::PLAN_VIEW) {
        items.extend(annotation_items(
            snapshot,
            fonts,
            separator,
            view.id,
            to_sheet,
            k,
            (&mut *notes, &mut *failed),
        )?);
        items.extend(crate::sheet_items::marker_items(
            snapshot, fonts, view.id, to_sheet, notes,
        )?);
    }
    Ok(items)
}

/// Draws one viewport: the view's drawing at its scale, and its title line. `None` when the view
/// draws nothing.
fn viewport_items(
    snapshot: &Snapshot,
    fonts: &Fonts,
    separator: char,
    placed: &Placed,
    cancel: &Cancel,
    (notes, failed): (&mut Vec<Note>, &mut Vec<ObjectId>),
) -> Result<Option<Vec<Item>>> {
    let Some(view) = spatial::get(snapshot, placed.viewport.view) else {
        return Ok(None);
    };
    let Some(drawing) = view_drawing(snapshot, &view, cancel) else {
        return Ok(None);
    };
    let Some((lo, hi)) = drawing.bounds() else {
        return Ok(None);
    };
    if !(drawing.scale.is_finite() && drawing.scale > 0.0) {
        return Ok(None);
    }
    // Meters of the view to millimeters of the sheet.
    let k = 1000.0 / drawing.scale;
    let (cx, cy) = ((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0);
    let to_sheet = Transform2::from_matrix_unchecked(Matrix3::new(
        k,
        0.0,
        placed.viewport.x - k * cx,
        0.0,
        k,
        placed.viewport.y - k * cy,
        0.0,
        0.0,
        1.0,
    ));
    let mut items = view_items(
        snapshot,
        fonts,
        separator,
        (&*view, &drawing),
        (&to_sheet, k),
        (&mut *notes, &mut *failed),
    )?;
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
        &format!("{}  {}", placed.detail, cut(&title)),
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
    Ok(Some(items))
}

/// The dimensions, text notes and tags of the plan view `view`, from the same headless drawing the
/// window shows ([`annotation::drawing`]), placed on the sheet by `to_sheet` (`k` sheet
/// millimeters per view meter). Orphaned annotations print in gray.
fn annotation_items(
    snapshot: &Snapshot,
    fonts: &Fonts,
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
        let (sin, cos) = t.rotation.sin_cos();
        let placement = Transform2::from_matrix_unchecked(Matrix3::new(
            cos, -sin, at.x, sin, cos, at.y, 0.0, 0.0, 1.0,
        ));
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
}

/// The plot stream of one sheet: border, title block and viewports.
pub(crate) fn sheet_stream(
    snapshot: &Snapshot,
    fonts: &Fonts,
    id: ObjectId,
    paper: &Sheet,
    l: &Labels,
    cancel: &Cancel,
    skipped: &mut usize,
) -> Result<Built> {
    let mut items = Vec::new();
    let mut failed = Vec::new();
    let mut notes = Vec::new();
    for placed in sheet::viewports(snapshot, id) {
        match viewport_items(
            snapshot,
            fonts,
            l.separator,
            &placed,
            cancel,
            (&mut notes, &mut failed),
        )? {
            Some(more) => items.extend(more),
            None => *skipped += 1,
        }
    }
    items.extend(crate::sheet_items::sheet_item_items(
        snapshot,
        fonts,
        id,
        l.separator,
        (l.language, l.total),
        &mut notes,
    )?);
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
    })
}

/// What a sheet looks like on screen: the page in millimeters and its lines, flattened, each with
/// its gray level and width (outline text and fills are left out of the preview).
#[derive(Debug, Clone, Default)]
pub struct Preview {
    /// The page width in millimeters.
    pub width: f64,
    /// The page height in millimeters.
    pub height: f64,
    /// The lines: points in millimeters from the lower left corner, gray (0 black), width in mm.
    pub lines: Vec<(Vec<[f64; 2]>, f32, f64)>,
}

/// The preview of `sheet` as the publication would draw it from `snapshot`.
///
/// # Errors
/// `ab.io.publish_sheet_unknown` for an object that is not a sheet, and the errors of drawing.
pub fn preview(snapshot: &Snapshot, sheet: ObjectId, language: &str) -> Result<Preview> {
    use arc_geom::CurveFlatten;
    let object = spatial::get(snapshot, sheet)
        .filter(|o| spatial::type_of(snapshot, o.id).as_deref() == Some(types::SHEET))
        .ok_or_else(|| Error::new(codes::PUBLISH_SHEET_UNKNOWN))?;
    let paper =
        Sheet::from_values(&object.values).ok_or_else(|| Error::new(codes::PUBLISH_FAILED))?;
    let mut skipped = 0;
    let stream = sheet_stream(
        snapshot,
        &Fonts::default(),
        sheet,
        &paper,
        &labels(language),
        &Cancel::new(),
        &mut skipped,
    )?
    .stream;
    let mut lines = Vec::new();
    for item in &stream.items {
        if let ItemKind::Stroke { curve, pieces, pen } = &item.kind {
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
                    lines.push((
                        points.iter().map(|p| [p.x, p.y]).collect(),
                        pen.color.r,
                        pen.width,
                    ));
                }
            }
        }
    }
    Ok(Preview {
        width: paper.width,
        height: paper.height,
        lines,
    })
}

/// A PDF text string of `text`: UTF-16 in hexadecimal.
fn hex_string(text: &str) -> String {
    let mut out = String::from("<FEFF");
    for unit in text.encode_utf16() {
        let _ = write!(out, "{unit:04X}");
    }
    out + ">"
}

fn bad_pdf() -> Error {
    geometry_failure("pdf_structure")
}

fn number_after(text: &str, key: &str) -> Option<usize> {
    let at = text.rfind(key)? + key.len();
    text.get(at..)?.split_whitespace().next()?.parse().ok()
}

/// Adds one bookmark per page, titled `titles`, to a PDF that `arc-io-pdf` wrote, as an
/// incremental update: new outline objects, the catalog written again with a reference to them,
/// and a cross-reference section that points back to the original one. `arc-io-pdf` has no
/// outlines of its own.
///
/// # Errors
/// `ab.io.publish_failed` when the file is not shaped as `arc-io-pdf` writes it.
pub fn add_bookmarks(pdf: &[u8], titles: &[String]) -> Result<Vec<u8>> {
    let text = String::from_utf8_lossy(pdf);
    let size = number_after(&text, "/Size ").ok_or_else(bad_pdf)?;
    let previous = number_after(&text, "startxref").ok_or_else(bad_pdf)?;
    let kids_at = text.find("/Kids [").ok_or_else(bad_pdf)? + "/Kids [".len();
    let kids: Vec<&str> = text
        .get(kids_at..)
        .and_then(|t| t.split(']').next())
        .ok_or_else(bad_pdf)?
        .split(" 0 R")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if kids.len() != titles.len() || titles.is_empty() {
        return Err(bad_pdf());
    }
    let catalog_at = text.find("1 0 obj\n").ok_or_else(bad_pdf)? + "1 0 obj\n".len();
    let catalog_end = text
        .get(catalog_at..)
        .and_then(|t| t.find("\nendobj"))
        .ok_or_else(bad_pdf)?;
    let catalog = text
        .get(catalog_at..catalog_at + catalog_end)
        .ok_or_else(bad_pdf)?;
    let body = catalog.trim_end().strip_suffix(">>").ok_or_else(bad_pdf)?;
    let root = size;
    let first_item = size + 1;
    let last_item = size + titles.len();
    let mut out = pdf.to_vec();
    let mut offsets: Vec<(usize, usize)> = Vec::new();
    let mut object = |out: &mut Vec<u8>, number: usize, content: &str| {
        offsets.push((number, out.len()));
        out.extend_from_slice(format!("{number} 0 obj\n{content}\nendobj\n").as_bytes());
    };
    object(
        &mut out,
        1,
        &format!("{body} /Outlines {root} 0 R /PageMode /UseOutlines >>"),
    );
    object(
        &mut out,
        root,
        &format!(
            "<< /Type /Outlines /First {first_item} 0 R /Last {last_item} 0 R /Count {} >>",
            titles.len()
        ),
    );
    for (i, (title, page)) in titles.iter().zip(&kids).enumerate() {
        let number = first_item + i;
        let mut item = format!(
            "<< /Title {} /Parent {root} 0 R /Dest [{page} 0 R /Fit]",
            hex_string(title)
        );
        if i > 0 {
            let _ = write!(item, " /Prev {} 0 R", number - 1);
        }
        if number < last_item {
            let _ = write!(item, " /Next {} 0 R", number + 1);
        }
        object(&mut out, number, &format!("{item} >>"));
    }
    let xref = out.len();
    let mut section = String::from("xref\n");
    for (number, at) in &offsets {
        let _ = write!(section, "{number} 1\n{at:010} 00000 n \n");
    }
    let _ = write!(
        section,
        "trailer\n<< /Size {} /Root 1 0 R /Info 3 0 R /Prev {previous} >>\nstartxref\n{xref}\n%%EOF\n",
        last_item + 1
    );
    out.extend_from_slice(section.as_bytes());
    Ok(out)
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
    let fonts = Fonts::default();
    let l = labels(&options.language);
    let cancel = Cancel::new();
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
        ..WriteOptions::default()
    };
    let refs: Vec<&PlotStream> = streams.iter().collect();
    let out = write_pdf(&refs, &mut write)?;
    let bytes = add_bookmarks(&out.bytes, &numbers)?;
    let checksum = blake3::hash(&bytes).to_hex().to_string();
    Ok(Published {
        bytes,
        revision: snapshot.revision(),
        sheets: numbers,
        checksum,
        skipped,
    })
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
    /// The sheets to publish, in page order; every sheet in number order by default.
    #[serde(default)]
    #[schemars(length(max = 10000))]
    pub sheets: Option<Vec<IdParam>>,
    /// The language of the title block labels (`tr` or `en`); the interface language by default.
    #[serde(default)]
    #[schemars(length(max = 16))]
    pub language: Option<String>,
}

/// What `archbuilder.file.publish_pdf` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PublishedPdf {
    /// The name of the file written, without its directory.
    pub file: String,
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

fn publish_command(ctx: &mut Context<'_>, p: PublishParams) -> Result<PublishedPdf> {
    ctx.checkpoint()?;
    let path = Path::new(&p.path);
    let file = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_owned();
    let language = p.language.unwrap_or_else(|| {
        ctx.setting("app.language")
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default()
    });
    let options = PublishOptions {
        sheets: p
            .sheets
            .map(|s| s.into_iter().map(|IdParam(id)| id).collect()),
        language,
        limits: *ctx.limits(),
    };
    let mut published = publish_pdf(ctx.snapshot(), &options)?;
    // The command's own snapshot is a candidate one revision above the document it started from;
    // the publication froze the document's revision.
    published.revision = ctx.txn()?.base().revision();
    let project =
        spatial::project(ctx.snapshot()).ok_or_else(|| Error::new(codes::NO_STRUCTURE))?;
    let id: ObjectId = ctx.new_id();
    let record = sheet::Publication {
        file: file.clone(),
        revision: published.revision,
        date: iso8601(ctx.now_unix_millis()).chars().take(10).collect(),
        sheets: published.sheets.clone(),
        checksum: published.checksum.clone(),
    };
    let header = Header {
        owner: Some(project.id),
        ..Header::default()
    };
    ctx.txn()?
        .create(types::PUBLICATION, id, header, record.values())?;
    let mut target = ctx.create_write(path)?;
    target
        .write_all(&published.bytes)
        .and_then(|()| target.flush())
        .map_err(|e| Error::new(arc_command::error::codes::PATH_IO).with_source(e))?;
    Ok(PublishedPdf {
        file,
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
    )
}
