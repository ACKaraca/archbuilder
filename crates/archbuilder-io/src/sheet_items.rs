//! What a sheet draws besides its viewports (AB-SHEET-006, AB-ANNO-012): a schedule as a table, a
//! north arrow and a graphic scale bar. Everything is derived from the snapshot being published,
//! so the PDF and the sheet preview draw the same; see [`archbuilder_model::sheet::Item`].
//!
//! A schedule is drawn from [`archbuilder_model::schedule::table`] with every row and a total row.
//! When the table is taller than the tallest column the item allows, its rows continue in a next
//! column to the right and each column repeats the header.

use arc_base::math::{Point2, Transform2, Vector2};
use arc_base::{Color, ObjectId, Result, Tolerance};
use arc_doc::Snapshot;
use arc_draft::plot::{Item, ItemKind};
use arc_draft::text_layout::{HAlign, VAlign};
use arc_geom::{Polyline2, PolylineVertex};
use archbuilder_model::bilingual::Second;
use archbuilder_model::plan::legend;
use archbuilder_model::schedule::Cell;
use archbuilder_model::schedule::{self, Schedule};
use archbuilder_model::sheet::{self, ItemKind as Kind};
use archbuilder_model::sheet_layout::{GAP, PAD, ROW, SKETCH, TEXT, TITLE, cell_text, cut};
pub use archbuilder_model::sheet_layout::{Grid, grid, rows_per_block};
use archbuilder_model::{drawing, sheet_layout, spatial, underlay};

use crate::publish::{
    Letters, Note, ink, labels, line, polyline, printed, rectangle, shift, text_block, text_items,
};

/// The items of the schedule `item` placed on a sheet: its name, then each column of the table
/// with the repeated header.
pub(crate) fn schedule_items(
    snapshot: &Snapshot,
    fonts: &Letters,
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
    let units = archbuilder_model::spatial::unit_settings(snapshot);
    let g = grid(&table, height, separator, language, total_label, &units);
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
    let per = rows_per_block(height);
    for (b, body) in g.blocks.iter().enumerate() {
        let top = item.y - TITLE;
        // Rows are counted for the header and the body, in whole row heights.
        #[expect(clippy::cast_precision_loss, reason = "a count of rows")]
        let bottom = top - ROW * (body.len() + 1) as f64;
        // The colors lie under the lines; the total row has none.
        let rows = table.rows.get(b * per..).unwrap_or_default();
        let rows = rows.get(..body.len()).unwrap_or(rows);
        items.extend(backgrounds(source, (left, top - ROW), &g.widths, rows)?);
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
            for (column, (text, w)) in row.iter().zip(&g.widths).enumerate() {
                let row = n.checked_sub(1).and_then(|n| rows.get(n));
                let look = row.and_then(|r| r.looks.get(column).copied());
                let look = look.unwrap_or_default();
                let mut pen = ink(0.0, 0.1);
                if let Some(color) = look.text.or_else(|| look.background.and_then(over)) {
                    pen.color = color;
                }
                items.extend(text_items(
                    fonts,
                    source,
                    &cut(text),
                    TEXT,
                    (x + PAD / 2.0, row_top - ROW + 1.4),
                    pen,
                    notes,
                )?);
                if let Some(Cell::Shape(points)) = row.and_then(|r| r.cells.get(column)) {
                    let at = (x + PAD / 2.0, row_top - ROW);
                    items.extend(sketch(source, at, points)?);
                }
                x += w;
            }
        }
        left += width + GAP;
    }
    Ok(items)
}

/// The sketch `points`, in a box three wide and one high, in the row whose bottom is at `y`.
fn sketch(source: ObjectId, (x, y): (f64, f64), points: &[[f64; 2]]) -> Result<Vec<Item>> {
    let scale = SKETCH / 3.0;
    let low = y + (ROW - scale) / 2.0;
    points
        .iter()
        .zip(points.iter().skip(1))
        .map(|(a, b)| {
            line(
                source,
                (x + a[0] * scale, low + a[1] * scale),
                (x + b[0] * scale, low + b[1] * scale),
                ink(0.0, 0.25),
            )
        })
        .collect()
}

/// The colored cells of `rows`, the first of which starts at `(left, top)`.
fn backgrounds(
    source: ObjectId,
    (left, mut top): (f64, f64),
    widths: &[f64],
    rows: &[archbuilder_model::schedule::Row],
) -> Result<Vec<Item>> {
    let mut out = Vec::new();
    for row in rows {
        let mut x = left;
        for (look, w) in row.looks.iter().zip(widths) {
            if let Some(color) = look.background {
                out.extend(filled(source, (x, x + w), (top - ROW, top), color)?);
            }
            x += w;
        }
        top -= ROW;
    }
    Ok(out)
}

/// White for text over a dark `background`; black, the usual color, reads on the others.
fn over(background: Color) -> Option<Color> {
    let luminance = 0.2126 * background.r + 0.7152 * background.g + 0.0722 * background.b;
    // At this luminance black and white have the same contrast.
    (luminance < 0.179).then_some(Color::WHITE)
}

/// A rectangle filled with the color `color`.
fn filled(
    source: ObjectId,
    (x0, x1): (f64, f64),
    (y0, y1): (f64, f64),
    color: Color,
) -> Result<Option<Item>> {
    let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
    let arc_geom::Curve2::Polyline(region) = polyline(&corners, true)? else {
        return Ok(None);
    };
    let mut pen = ink(0.0, 0.0);
    pen.color = color;
    Ok(Some(Item {
        source,
        part: 0,
        layer: None,
        clip: None,
        kind: ItemKind::Fill { region, pen },
    }))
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
    fonts: &Letters,
    source: ObjectId,
    item: &sheet::Item,
    notes: &mut Vec<Note>,
) -> Result<Vec<Item>> {
    let h = if item.size > 0.0 {
        item.size
    } else {
        sheet::DEFAULT_ARROW_HEIGHT
    };
    let angle = spatial::get(snapshot, source)
        .and_then(|o| o.header.owner)
        .map_or(0.0, |on| sheet::north_angle(snapshot, on));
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

/// The single-line diagram, the riser diagram or the isometric of a system with its top left corner at `item.x, item.y`.
fn single_line_items(
    snapshot: &Snapshot,
    fonts: &Letters,
    source: ObjectId,
    item: &sheet::Item,
    notes: &mut Vec<Note>,
) -> Result<Vec<Item>> {
    let diagram = archbuilder_model::sheet_layout::diagram(snapshot, item);
    let at = |p: [f64; 2]| (item.x + p[0], item.y + p[1]);
    let mut items = Vec::new();
    for [a, b] in diagram.lines {
        items.push(Item {
            source,
            part: 0,
            layer: None,
            clip: None,
            kind: ItemKind::Stroke {
                curve: polyline(&[at(a), at(b)], false)?,
                pieces: None,
                pen: ink(0.0, 0.25),
            },
        });
    }
    for (p, text) in diagram.texts {
        let (x, y) = at(p);
        items.extend(text_block(
            fonts,
            source,
            &text,
            2.5,
            (shift(x, y), HAlign::Left, VAlign::Middle),
            ink(0.0, 0.1),
            notes,
        )?);
    }
    Ok(items)
}

/// The keynotes of the sheet with their top left corner at `item.x, item.y`.
fn keynote_items(
    snapshot: &Snapshot,
    fonts: &Letters,
    source: ObjectId,
    item: &sheet::Item,
    language: &str,
    notes: &mut Vec<Note>,
) -> Result<Vec<Item>> {
    let Some(viewport) = item.viewport else {
        return Ok(Vec::new());
    };
    let mut items = Vec::new();
    let list = archbuilder_model::keynote::list(snapshot, viewport, item.size, language);
    for ([x, y], text, height) in &list.texts {
        items.extend(text_block(
            fonts,
            source,
            text,
            *height,
            (shift(item.x + x, item.y + y), HAlign::Left, VAlign::Middle),
            ink(0.0, 0.1),
            notes,
        )?);
    }
    Ok(items)
}

/// The figures of the project or the last payment with their top left corner at `item.x, item.y`.
fn figure_items(
    snapshot: &Snapshot,
    fonts: &Letters,
    source: ObjectId,
    item: &sheet::Item,
    language: &str,
    notes: &mut Vec<Note>,
) -> Result<Vec<Item>> {
    let drawn = if item.kind == Kind::Payment {
        archbuilder_model::payment::table(snapshot, item.size, language)
    } else {
        archbuilder_model::figures::table(snapshot, item.size, language)
    };
    let mut items = Vec::new();
    for [a, b] in drawn.lines {
        let at = |p: [f64; 2]| (item.x + p[0], item.y + p[1]);
        items.push(line(source, at(a), at(b), ink(0.0, 0.1))?);
    }
    for ([x, y], right, text, height) in drawn.texts {
        let side = if right { HAlign::Right } else { HAlign::Left };
        items.extend(text_block(
            fonts,
            source,
            &cut(&text),
            height,
            (shift(item.x + x, item.y + y), side, VAlign::Middle),
            ink(0.0, 0.1),
            notes,
        )?);
    }
    Ok(items)
}

/// The setting out of the columns with its top left corner at `item.x, item.y`.
fn column_items(
    snapshot: &Snapshot,
    fonts: &Letters,
    source: ObjectId,
    item: &sheet::Item,
    language: &str,
    notes: &mut Vec<Note>,
) -> Result<Vec<Item>> {
    use archbuilder_model::column_details::{Side, table};
    let drawn = match item.schedule {
        Some(road) => archbuilder_model::road_profile::drawing(snapshot, road, item.size, language),
        None if item.kind == Kind::Drains => {
            archbuilder_model::drain_section::drawing(snapshot, item.size, language)
        }
        None if item.kind == Kind::Hardware => {
            archbuilder_model::hardware::table(snapshot, item.size, language)
        }
        None => table(snapshot, item.size, language),
    };
    let at = |p: [f64; 2]| (item.x + p[0], item.y + p[1]);
    let mut items = Vec::new();
    for (points, weight) in drawn.lines {
        let points: Vec<_> = points.into_iter().map(at).collect();
        items.push(Item {
            source,
            part: 0,
            layer: None,
            clip: None,
            kind: ItemKind::Stroke {
                curve: polyline(&points, false)?,
                pieces: None,
                pen: ink(0.0, weight),
            },
        });
    }
    for (p, side, text, height) in drawn.texts {
        let (x, y) = at(p);
        let side = match side {
            Side::Left => HAlign::Left,
            Side::Middle => HAlign::Center,
            Side::Right => HAlign::Right,
        };
        items.extend(text_block(
            fonts,
            source,
            &cut(&text),
            height,
            (shift(x, y), side, VAlign::Middle),
            ink(0.0, 0.1),
            notes,
        )?);
    }
    Ok(items)
}

/// The legend with its top left corner at `item.x, item.y`.
fn legend_items(
    snapshot: &Snapshot,
    fonts: &Letters,
    source: ObjectId,
    item: &sheet::Item,
    language: &str,
    notes: &mut Vec<Note>,
) -> Result<Vec<Item>> {
    let Some(viewport) = item.viewport else {
        return Ok(Vec::new());
    };
    let drawn = legend::legend(&legend::keys(snapshot, viewport), language);
    let to_sheet = shift(item.x, item.y);
    let mut items = Vec::new();
    for (curve, color, width) in drawn.strokes {
        let mut pen = ink(0.0, width);
        if color != Color::BLACK {
            pen.color = printed(color);
        }
        items.push(Item {
            source,
            part: 0,
            layer: None,
            clip: None,
            kind: ItemKind::Stroke {
                curve: curve.transformed(&to_sheet, &Tolerance::DEFAULT)?,
                pieces: None,
                pen,
            },
        });
    }
    for ([x, y], text, height) in drawn.texts {
        items.extend(text_block(
            fonts,
            source,
            text,
            height,
            (shift(item.x + x, item.y + y), HAlign::Left, VAlign::Middle),
            ink(0.0, 0.1),
            notes,
        )?);
    }
    Ok(items)
}

/// A graphic scale bar centered at `item.x, item.y` that measures true length at the scale of the
/// viewport it names: `length` meters of the model are `length * 1000 / scale` millimeters.
pub(crate) fn scale_bar_items(
    snapshot: &Snapshot,
    fonts: &Letters,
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

/// The distance from a marker to its label on paper, in millimeters: past the 4 mm circle of an
/// elevation.
const LABEL_GAP: f64 = 5.0;

/// The marker labels of the plan view `view`: `detail/sheet` next to each section or elevation
/// marker whose view is placed on a sheet.
pub(crate) fn marker_items(
    snapshot: &Snapshot,
    fonts: &Letters,
    view: ObjectId,
    to_sheet: &Transform2,
    notes: &mut Vec<Note>,
) -> Result<Vec<Item>> {
    let mut items = Vec::new();
    for label in sheet::marker_labels(snapshot, view) {
        let p = to_sheet.transform_point(&Point2::new(label.at[0], label.at[1]));
        let away = to_sheet
            .transform_vector(&Vector2::new(label.away[0], label.away[1]))
            .normalize()
            * LABEL_GAP;
        // The side of the label that looks at the marker.
        let side = |v: f64| (v / LABEL_GAP * 2.0).trunc();
        let h = match side(away.x) {
            s if s > 0.0 => HAlign::Left,
            s if s < 0.0 => HAlign::Right,
            _ => HAlign::Center,
        };
        let v = match side(away.y) {
            s if s > 0.0 => VAlign::Baseline,
            s if s < 0.0 => VAlign::Top,
            _ => VAlign::Middle,
        };
        items.extend(text_block(
            fonts,
            label.view,
            &label.text,
            2.5,
            (shift(p.x + away.x, p.y + away.y), h, v),
            ink(0.0, 0.1),
            notes,
        )?);
    }
    Ok(items)
}

/// An imported picture or drawing: the picture cut to its shown part, or the lines and fills of
/// the drawing cut to it.
#[allow(clippy::too_many_lines, reason = "one kind of content after the other")]
fn file_items(snapshot: &Snapshot, source: ObjectId, item: &sheet::Item) -> Result<Vec<Item>> {
    let (Some(object), Some(shape), Some(corners)) =
        (spatial::get(snapshot, source), item.file, item.corners())
    else {
        return Ok(Vec::new());
    };
    let point = |[x, y]: [f64; 2]| Point2::new(x, y);
    if let Some(pixels) = underlay::item_pixels(&object) {
        let [o, x, y] = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]].map(|s| point(item.point_of(s)));
        let outline = corners
            .iter()
            .map(|c| PolylineVertex::new(point(*c), 0.0))
            .collect();
        // Crops of a damaged file may leave nothing to show: the item is left out, not the sheet.
        let Ok(boundary) = Polyline2::new(outline, true) else {
            return Ok(Vec::new());
        };
        return Ok(vec![Item {
            source,
            part: 0,
            layer: None,
            clip: None,
            kind: ItemKind::Image {
                image: arc_draft::image::Placed {
                    path: source.to_string(),
                    boundary,
                    position: o,
                    width: x - o,
                    height: y - o,
                    adjust: arc_draft::image::Adjust::default(),
                },
                opacity: 1.0,
                pixels: Some(pixels),
            },
        }]);
    }
    let Some(content) = underlay::item_drawing(&object.values) else {
        return Ok(Vec::new());
    };
    let Some((lo, hi)) = content.bounds() else {
        return Ok(Vec::new());
    };
    let size = [(hi[0] - lo[0]).max(1.0e-9), (hi[1] - lo[1]).max(1.0e-9)];
    let [left, bottom, right, top] = shape.crop;
    let window = [[left, bottom], [1.0 - right, 1.0 - top]];
    let whole = shape.crop == [0.0; 4];
    let mut out = Vec::new();
    for path in &content.paths {
        let shares: Vec<[f64; 2]> = path
            .points
            .iter()
            .map(|p| {
                [
                    (f64::from(p[0]) - lo[0]) / size[0],
                    (f64::from(p[1]) - lo[1]) / size[1],
                ]
            })
            .collect();
        // White lines of a drawing made on a dark screen are black on paper.
        let [r, g, b] = if path.color.iter().all(|c| *c > 220) {
            [0; 3]
        } else {
            path.color
        };
        let mut pen = ink(
            0.0,
            f64::from(if path.weight == 0 { 13 } else { path.weight }) / 100.0,
        );
        pen.color = Color::from_srgb8([r, g, b, 255]);
        let on_sheet = |shares: &[[f64; 2]], closed: bool| {
            let points: Vec<(f64, f64)> = shares.iter().map(|s| item.point_of(*s).into()).collect();
            polyline(&points, closed)
        };
        if path.filled {
            let shares = if whole {
                shares
            } else {
                clipped_area(shares, window)
            };
            if shares.len() < 3 {
                continue;
            }
            // A fill that cannot be built is left out, not the whole drawing.
            if let Ok(arc_geom::Curve2::Polyline(region)) = on_sheet(&shares, true) {
                out.push(Item {
                    source,
                    part: 0,
                    layer: None,
                    clip: None,
                    kind: ItemKind::Fill { region, pen },
                });
            }
            continue;
        }
        let pieces = if whole {
            vec![shares]
        } else {
            clipped_line(&shares, window)
        };
        for piece in pieces.iter().filter(|p| p.len() > 1) {
            if let Ok(curve) = on_sheet(piece, false) {
                out.push(Item {
                    source,
                    part: 0,
                    layer: None,
                    clip: None,
                    kind: ItemKind::Stroke {
                        curve,
                        pieces: None,
                        pen,
                    },
                });
            }
        }
    }
    Ok(out)
}

/// The parts of the line `points` inside the box `[lo, hi]`.
fn clipped_line(points: &[[f64; 2]], [lo, hi]: [[f64; 2]; 2]) -> Vec<Vec<[f64; 2]>> {
    let mut out: Vec<Vec<[f64; 2]>> = Vec::new();
    for (a, b) in points.iter().zip(points.iter().skip(1)) {
        let (mut from, mut to) = (0.0_f64, 1.0_f64);
        for axis in 0..2 {
            let d = b[axis] - a[axis];
            for (p, q) in [(-d, a[axis] - lo[axis]), (d, hi[axis] - a[axis])] {
                if p == 0.0 {
                    if q < 0.0 {
                        to = -1.0;
                    }
                } else if p < 0.0 {
                    from = from.max(q / p);
                } else {
                    to = to.min(q / p);
                }
            }
        }
        if from > to {
            continue;
        }
        let at = |t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        let (start, end) = (at(from), at(to));
        match out.last_mut() {
            Some(piece) if piece.last() == Some(&start) => piece.push(end),
            _ => out.push(vec![start, end]),
        }
    }
    out
}

/// The area `points` cut to the box `[lo, hi]`.
fn clipped_area(mut points: Vec<[f64; 2]>, [lo, hi]: [[f64; 2]; 2]) -> Vec<[f64; 2]> {
    for (axis, limit, keep_above) in [
        (0, lo[0], true),
        (0, hi[0], false),
        (1, lo[1], true),
        (1, hi[1], false),
    ] {
        let inside = |p: &[f64; 2]| {
            if keep_above {
                p[axis] >= limit
            } else {
                p[axis] <= limit
            }
        };
        let mut next = Vec::with_capacity(points.len());
        for (i, p) in points.iter().enumerate() {
            let before = points[(i + points.len() - 1) % points.len()];
            if inside(p) != inside(&before) {
                let t = (limit - before[axis]) / (p[axis] - before[axis]);
                next.push([
                    before[0] + (p[0] - before[0]) * t,
                    before[1] + (p[1] - before[1]) * t,
                ]);
            }
            if inside(p) {
                next.push(*p);
            }
        }
        points = next;
    }
    points
}

/// The items of one sheet item.
fn items_of(
    snapshot: &Snapshot,
    fonts: &Letters,
    (id, item): (ObjectId, &sheet::Item),
    separator: char,
    texts: (&str, &str),
    notes: &mut Vec<Note>,
) -> Result<Vec<Item>> {
    match item.kind {
        Kind::Schedule => schedule_items(snapshot, fonts, id, item, separator, texts, notes),
        Kind::NorthArrow => north_arrow_items(snapshot, fonts, id, item, notes),
        Kind::ScaleBar => scale_bar_items(snapshot, fonts, id, item, separator, notes),
        Kind::SingleLine | Kind::Risers | Kind::Isometric | Kind::Programme => {
            single_line_items(snapshot, fonts, id, item, notes)
        }
        Kind::Keynotes => keynote_items(snapshot, fonts, id, item, texts.0, notes),
        Kind::Legend => legend_items(snapshot, fonts, id, item, texts.0, notes),
        Kind::Columns | Kind::Road | Kind::Drains | Kind::Hardware => {
            column_items(snapshot, fonts, id, item, texts.0, notes)
        }
        Kind::Figures | Kind::Payment => figure_items(snapshot, fonts, id, item, texts.0, notes),
        Kind::File => file_items(snapshot, id, item),
    }
}

/// The items of every sheet item of `sheet`.
pub(crate) fn sheet_item_items(
    snapshot: &Snapshot,
    fonts: &Letters,
    sheet_id: ObjectId,
    separator: char,
    texts: (&str, &str),
    notes: &mut Vec<Note>,
) -> Result<Vec<Item>> {
    let mut out = Vec::new();
    let second = fonts
        .words
        .as_ref()
        .map(|_| Second::of(snapshot).language)
        .filter(|l| l.starts_with("tr") || l.starts_with("en"));
    for (object, item) in sheet::items(snapshot, sheet_id) {
        let mut letters = Letters {
            words: fonts.words.clone(),
            tight: true,
            ..Letters::default()
        };
        // The tables know their own words in both languages: they are drawn once in each and the
        // texts in the same place belong together.
        if let (Some(words), Some(second)) = (&mut letters.words, &second) {
            let plain = Letters::default();
            let read = |texts: (&str, &str)| -> Result<Vec<Note>> {
                let mut read = Vec::new();
                items_of(
                    snapshot,
                    &plain,
                    (object.id, &item),
                    separator,
                    texts,
                    &mut read,
                )?;
                Ok(read)
            };
            let (first, second) = (read(texts)?, read((second, labels(second).total))?);
            if first.len() == second.len() {
                for (a, b) in first.iter().zip(&second) {
                    words.add(&a.text, &b.text);
                }
            }
        }
        out.extend(items_of(
            snapshot,
            &letters,
            (object.id, &item),
            separator,
            texts,
            notes,
        )?);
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
        Kind::SingleLine
        | Kind::Risers
        | Kind::Isometric
        | Kind::Figures
        | Kind::Columns
        | Kind::Drains
        | Kind::Hardware
        | Kind::Road
        | Kind::Programme
        | Kind::Payment => (BORDER + 5.0, height - BORDER - 5.0),
        Kind::File => (width / 2.0, height / 2.0),
        Kind::Keynotes => (
            width - BORDER - 5.0 - archbuilder_model::keynote::DEFAULT_WIDTH,
            height - BORDER - 5.0,
        ),
        Kind::Legend => spatial::get(snapshot, sheet_id)
            .and_then(|o| sheet::Sheet::from_values(&o.values))
            .zip(viewport)
            .map_or((BORDER + 5.0, height - BORDER - 5.0), |(paper, v)| {
                sheet_layout::legend_place(snapshot, sheet_id, &paper, v)
            }),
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
