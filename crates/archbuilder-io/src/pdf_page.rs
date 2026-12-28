//! Pages of a PDF file as pictures, for underlays and for printers that take pictures. This is the only place that knows the reader,
//! `hayro` (`docs/architecture/interoperability.md` says why).

use std::io::Cursor;

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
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
