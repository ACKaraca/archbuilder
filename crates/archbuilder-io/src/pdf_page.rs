//! Pages of a PDF file as pictures, for underlays and for printers that take pictures, and as the
//! lines and texts they are drawn with. This is the only place that knows the reader, `hayro`
//! (`docs/architecture/interoperability.md` says why).

use std::io::Cursor;

use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, Paint, SoftMask, TransformExt, interpret_page,
};
use hayro::hayro_syntax::Pdf;
use hayro::hayro_syntax::object::{Dict, String as PdfString};
use hayro::kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape, flatten};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings, render};

/// Points of a PDF page per inch, and pixels per inch of its picture.
const POINTS: f32 = 72.0;
const PIXELS: f32 = 200.0;
/// The longest side of a picture in pixels: a sheet of 841 by 1189 mm at 170 pixels per inch.
const MAX_SIDE: f32 = 8000.0;
/// The same for paper: a sheet of 841 by 594 mm at 300 pixels per inch.
const PRINT_PIXELS: f32 = 300.0;
const PRINT_MAX_SIDE: f32 = 10_000.0;
/// The stack of the thread that draws a page: forms and patterns nest.
const STACK: usize = 64 << 20;

/// A page of a PDF file.
pub struct Page {
    /// The width on paper in meters.
    pub width: f64,
    /// The height on paper in meters.
    pub height: f64,
    /// How many pages the file has.
    pub pages: usize,
    /// The page as a PNG file.
    pub png: Vec<u8>,
}

/// The page `number`, counted from 1, of the PDF file `file`; `None` when the file cannot be read
/// or has no such page.
pub(crate) fn page(file: Vec<u8>, number: usize) -> Option<Page> {
    picture(file, number, (PIXELS, MAX_SIDE))
}

/// Like [`page`], as fine as paper wants it.
#[must_use]
pub fn print_page(file: Vec<u8>, number: usize) -> Option<Page> {
    picture(file, number, (PRINT_PIXELS, PRINT_MAX_SIDE))
}

fn picture(file: Vec<u8>, number: usize, fine: (f32, f32)) -> Option<Page> {
    // A thread of its own: a fault of the reader on a damaged file ends that thread only.
    std::thread::Builder::new()
        .name("pdf-page".to_owned())
        .stack_size(STACK)
        .spawn(move || draw(file, number, fine))
        .ok()?
        .join()
        .ok()?
}

fn draw(file: Vec<u8>, number: usize, (pixels, most): (f32, f32)) -> Option<Page> {
    let pdf = Pdf::new(file).ok()?;
    let pages = pdf.pages();
    let page = pages.get(number.checked_sub(1)?)?;
    let (width, height) = page.render_dimensions();
    let longest = width.max(height);
    if !(width >= 1.0 && height >= 1.0 && longest.is_finite()) {
        return None;
    }
    let scale = (pixels / POINTS).min(most / longest);
    let pixmap = render(
        page,
        &RenderCache::new(),
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: WHITE,
        },
    );
    // On white every pixel is opaque, so its color is as it is.
    let size = (u32::from(pixmap.width()), u32::from(pixmap.height()));
    let rgba = image::RgbaImage::from_raw(size.0, size.1, pixmap.data_as_u8_slice().to_vec())?;
    let mut png = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(rgba)
        .into_rgb8()
        .write_to(&mut png, image::ImageFormat::Png)
        .ok()?;
    Some(Page {
        width: f64::from(width) / f64::from(POINTS) * 0.0254,
        height: f64::from(height) / f64::from(POINTS) * 0.0254,
        pages: pages.len(),
        png: png.into_inner(),
    })
}

/// How far a drawn line may lie from its curve, in points.
const CHORD: f64 = 0.05;

/// A line or the boundary of a fill of a page.
pub(crate) struct Stroke {
    /// The name of its layer in the file, or its pen where the file names none.
    pub layer: String,
    pub color: [u8; 3],
    /// The width in hundredths of a millimeter.
    pub weight: f64,
    pub filled: bool,
    /// Its points in page widths from the lower left corner.
    pub points: Vec<[f64; 2]>,
}

impl Stroke {
    /// The same line without its points.
    pub fn like(&self) -> Self {
        Self {
            layer: self.layer.clone(),
            points: Vec::new(),
            ..*self
        }
    }
}

/// What a page is drawn with.
#[derive(Default)]
pub(crate) struct Lines {
    pub strokes: Vec<Stroke>,
    /// The texts with their outlines, visible or not: a scanned page may carry its words unseen.
    pub texts: Vec<(String, Vec<Stroke>)>,
    /// The height in page widths.
    pub height: f64,
    /// How many lines were left out for the limit.
    pub dropped: u64,
}

/// The lines and texts of the page `number`, counted from 1, of the PDF file `file`, at most
/// `most` lines; `None` as for [`page`].
pub(crate) fn lines(file: Vec<u8>, number: usize, most: usize) -> Option<Lines> {
    std::thread::Builder::new()
        .name("pdf-lines".to_owned())
        .stack_size(STACK)
        .spawn(move || {
            let pdf = Pdf::new(file).ok()?;
            let page = pdf.pages().get(number.checked_sub(1)?)?;
            let (width, height) = page.render_dimensions();
            if !(width >= 1.0 && height >= 1.0 && width.max(height).is_finite()) {
                return None;
            }
            let size = [f64::from(width), f64::from(height)];
            let mut reader = LineReader {
                out: Lines {
                    height: size[1] / size[0],
                    ..Lines::default()
                },
                size,
                most,
                layers: Vec::new(),
                end: None,
            };
            let mut context = Context::new(
                page.initial_transform(true).to_kurbo(),
                Rect::new(0.0, 0.0, size[0], size[1]),
                &InterpreterCache::new(),
                page.xref(),
                InterpreterSettings::default(),
            );
            interpret_page(page, &mut context, &mut reader);
            Some(reader.out)
        })
        .ok()?
        .join()
        .ok()?
}

/// Takes down what a page draws.
struct LineReader {
    out: Lines,
    size: [f64; 2],
    most: usize,
    /// The names of the marked contents that are open; `None` for one that is no layer.
    layers: Vec<Option<String>>,
    /// Where the last glyph ended, and its height.
    end: Option<(Point, Point, f64)>,
}

impl LineReader {
    fn layer(&self) -> Option<String> {
        self.layers.iter().rev().find_map(Clone::clone)
    }

    fn strokes(&self, path: &BezPath, stroke: impl Fn(Vec<[f64; 2]>) -> Stroke) -> Vec<Stroke> {
        let mut rings: Vec<Vec<Point>> = Vec::new();
        flatten(path, CHORD, |el| match el {
            PathEl::MoveTo(p) => rings.push(vec![p]),
            PathEl::LineTo(p) => {
                if let Some(ring) = rings.last_mut() {
                    ring.push(p);
                }
            }
            PathEl::ClosePath => {
                if let Some(ring) = rings.last_mut()
                    && let Some(first) = ring.first().copied()
                {
                    ring.push(first);
                }
            }
            _ => {}
        });
        let [w, h] = self.size;
        rings
            .into_iter()
            .filter(|r| r.len() > 1)
            // What lies beside the page is not seen.
            .filter(|r| (r.iter()).any(|p| (0.0..=w).contains(&p.x) && (0.0..=h).contains(&p.y)))
            .map(|r| stroke(r.iter().map(|p| [p.x / w, (h - p.y) / w]).collect()))
            .collect()
    }

    fn add(&mut self, strokes: Vec<Stroke>) {
        for stroke in strokes {
            if self.out.strokes.len() < self.most {
                self.out.strokes.push(stroke);
            } else {
                self.out.dropped += 1;
            }
        }
    }
}

fn color_of(paint: &Paint<'_>) -> Option<[u8; 3]> {
    match paint {
        Paint::Color(color) => {
            let [r, g, b, _] = color.to_rgba().to_rgba8();
            Some([r, g, b])
        }
        Paint::Pattern(_) => None,
    }
}

fn pen([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

impl<'a> Device<'a> for LineReader {
    fn draw_path(&mut self, path: &BezPath, props: DrawProps<'a>, mode: &DrawMode) {
        let path = props.transform * path.clone();
        let layer = self.layer();
        let color = color_of(&props.paint);
        let shown = color.unwrap_or([128; 3]);
        let (filled, line) = match mode {
            DrawMode::Fill(_) => (true, None),
            DrawMode::Stroke(line) => (false, Some(line)),
            DrawMode::FillAndStroke(_, line) => (true, Some(line)),
            DrawMode::Invisible => return,
        };
        // White areas hide what is under them.
        if filled && shown.iter().any(|v| *v < 250) {
            let name = layer.clone().unwrap_or_else(|| match color {
                Some(color) => format!("fill {}", pen(color)),
                None => "pattern".to_owned(),
            });
            let fills = self.strokes(&path, |points| Stroke {
                layer: name.clone(),
                color: shown,
                weight: 0.0,
                filled: true,
                points,
            });
            self.add(fills);
        }
        if let Some(line) = line {
            let wide = f64::from(line.line_width) * props.transform.determinant().abs().sqrt();
            let hundredths = wide / f64::from(POINTS) * 2540.0;
            let dashed = if line.dash_array.is_empty() {
                ""
            } else {
                " - -"
            };
            let name = layer
                .unwrap_or_else(|| format!("{:.2} mm {}{dashed}", hundredths / 100.0, pen(shown)));
            let lines = self.strokes(&path, |points| Stroke {
                layer: name.clone(),
                color: shown,
                weight: hundredths,
                filled: false,
                points,
            });
            self.add(lines);
        }
    }

    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        let color = color_of(&props.paint).unwrap_or_default();
        let layer = self.layer().unwrap_or_else(|| "text".to_owned());
        for placed in run.glyphs() {
            let at: Affine = props.transform * placed.transform();
            let (outline, wide) = match &**placed {
                Glyph::Outline(g) => (at * g.outline(), g.advance_width()),
                Glyph::Type3(g) => (BezPath::new(), g.advance_width()),
            };
            let said = match placed.as_unicode() {
                Some(BfString::Char(c)) => c.to_string(),
                Some(BfString::String(s)) => s,
                None => continue,
            };
            let start = at * Point::ORIGIN;
            let high = (at * Point::new(0.0, 1000.0) - start).hypot();
            let end = at * Point::new(f64::from(wide.unwrap_or(500.0)), 0.0);
            // A glyph goes on where the last one of its size ended, or starts another text.
            let gap = self.end.and_then(|(from, to, size)| {
                let along = (to - from).hypot();
                let ahead = (end - start).hypot();
                let straight = (to - from).cross(end - start).abs() <= 0.02 * along * ahead;
                let off = start - to;
                let far = off.hypot();
                (straight && (size - high).abs() < 0.05 * high && far < 1.2 * high)
                    .then_some(far)
                    .filter(|_| {
                        let side = (to - from).cross(off).abs();
                        side <= 0.1 * high * along
                    })
            });
            self.end = Some((start, end, high));
            // The outline, or the line it stands on when it has none.
            let drawn = if outline.bounding_box().area() > 0.0 {
                outline
            } else {
                let mut line = BezPath::new();
                line.move_to(start);
                line.line_to(end);
                line
            };
            let strokes = self.strokes(&drawn, |points| Stroke {
                layer: layer.clone(),
                color,
                weight: 0.0,
                filled: false,
                points,
            });
            match (gap, self.out.texts.last_mut()) {
                (Some(gap), Some((text, all))) => {
                    if gap > 0.2 * high && !text.ends_with(' ') {
                        text.push(' ');
                    }
                    text.push_str(&said);
                    all.extend(strokes);
                }
                _ if strokes.is_empty() => self.end = None,
                _ => self.out.texts.push((said, strokes)),
            }
        }
    }

    fn begin_marked_content(&mut self, tag: &[u8], properties: Option<&Dict<'_>>) {
        let name = (tag == b"OC")
            .then(|| properties?.get::<PdfString<'_>>(b"Name".as_slice()))
            .flatten()
            .map(|name| text_of(name.as_ref()))
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty());
        self.layers.push(name);
    }

    fn end_marked_content(&mut self) {
        self.layers.pop();
    }

    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn pop_clip(&mut self) {}
    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<SoftMask<'a>>,
        _: BlendMode,
        _: bool,
        _: bool,
    ) {
    }
    fn pop_transparency_group(&mut self) {}
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
}

/// A text string of a PDF file: UTF-16 or UTF-8 with a mark, else one byte a character.
fn text_of(bytes: &[u8]) -> String {
    if let Some(wide) = bytes.strip_prefix(b"\xFE\xFF") {
        let units: Vec<u16> = (wide.chunks_exact(2))
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    let plain = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    std::str::from_utf8(plain).map_or_else(
        |_| plain.iter().map(|b| char::from(*b)).collect(),
        str::to_owned,
    )
}
