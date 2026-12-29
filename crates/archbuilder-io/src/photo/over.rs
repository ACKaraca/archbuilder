//! The model in a photograph: the photograph shows where the model does not, and the ground in it
//! takes the shadow of the model.

use std::io::Cursor;
use std::path::Path;

use arc_base::{Error, Result};
use image::ImageDecoder;

use super::{
    Dice, Heaven, LIFT, Panes, Scene, Tracer, Tree, V, View, add, bright, linear, mul, unit,
};
use crate::error::codes;

/// The largest photograph that is read, in bytes and in pixels a side.
const MOST: u64 = 100 << 20;
const WIDEST: u32 = 16_384;
/// The part of the light on the ground that comes from the sun.
const SUN: f64 = 0.6;
/// The ways from the ground to the sky that are tried.
const WAYS: u32 = 32;
/// How far from the camera the ground still takes a shadow, in meters.
const FAR: f64 = 500.0;

/// A photograph: its size in pixels and its opaque RGBA in sRGB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Photograph {
    /// The width.
    pub width: u32,
    /// The height.
    pub height: u32,
    /// The pixels, row by row from the top.
    pub rgba: Vec<u8>,
}

fn wrong() -> Error {
    Error::new(codes::PHOTO_INVALID)
}

impl Photograph {
    /// Reads the photograph at `path`, upright, and no side longer than `longest` pixels.
    ///
    /// # Errors
    /// `ab.io.photo_invalid` for a file that cannot be read or is no picture.
    pub fn read(path: &Path, longest: u32) -> Result<Self> {
        let length = std::fs::metadata(path).map_err(|e| wrong().with_source(e))?;
        if length.len() > MOST {
            return Err(wrong());
        }
        let bytes = std::fs::read(path).map_err(|e| wrong().with_source(e))?;
        let mut reader = image::ImageReader::new(Cursor::new(&bytes))
            .with_guessed_format()
            .map_err(|e| wrong().with_source(e))?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(WIDEST);
        limits.max_image_height = Some(WIDEST);
        reader.limits(limits);
        let mut decoder = reader.into_decoder().map_err(|e| wrong().with_source(e))?;
        // A phone writes the picture as its sensor lies and says how to turn it.
        let turned = decoder.orientation().ok();
        let mut read =
            image::DynamicImage::from_decoder(decoder).map_err(|e| wrong().with_source(e))?;
        if let Some(turned) = turned {
            read.apply_orientation(turned);
        }
        if read.width().max(read.height()) > longest {
            read = read.resize(longest, longest, image::imageops::FilterType::Triangle);
        }
        let read = read.into_rgba8();
        let (width, height) = read.dimensions();
        if width == 0 || height == 0 {
            return Err(wrong());
        }
        Ok(Self {
            width,
            height,
            rgba: read.into_raw(),
        })
    }

    /// Lays this photograph behind `drawn`, a picture of `scene` from `view` with its own size.
    /// The plane at the elevation `ground` takes the shadow.
    #[must_use]
    pub fn behind(&self, drawn: &[u8], scene: &Scene, view: &View, ground: f64) -> Vec<u8> {
        let tracer = Tracer {
            scene,
            tree: Tree::new(&scene.mesh),
            panes: Panes::new(scene),
            heaven: Heaven::new(unit(scene.sun), &scene.air),
        };
        let row = usize::try_from(self.width).unwrap_or(0) * 4;
        let mut out = self.rgba.clone();
        if row == 0 || drawn.len() != out.len() {
            return out;
        }
        let workers = std::thread::available_parallelism().map_or(2, usize::from);
        let rows = out.len() / row;
        let share = rows.div_ceil(workers.max(1)).max(1);
        std::thread::scope(|threads| {
            for (part, (out, drawn)) in out
                .chunks_mut(share * row)
                .zip(drawn.chunks(share * row))
                .enumerate()
            {
                let tracer = &tracer;
                threads.spawn(move || {
                    for (k, (o, d)) in out.chunks_mut(4).zip(drawn.chunks(4)).enumerate() {
                        let at = (part * share * row) / 4 + k;
                        self.pixel(tracer, view, ground, at, (o, d));
                    }
                });
            }
        });
        out
    }

    fn pixel(
        &self,
        tracer: &Tracer<'_>,
        view: &View,
        ground: f64,
        at: usize,
        (out, drawn): (&mut [u8], &[u8]),
    ) {
        let cover = f64::from(drawn[3]) / 255.0;
        let light = if cover < 0.999 {
            self.light(tracer, view, ground, u64::try_from(at).unwrap_or(0))
        } else {
            1.0
        };
        for k in 0..3 {
            let under = linear(f64::from(out[k]) / 255.0) * light;
            let over = linear(f64::from(drawn[k]) / 255.0);
            out[k] = super::byte(super::curved(under + (over - under) * cover));
        }
        out[3] = 255;
    }

    /// The part of the light that reaches the ground behind the pixel `at` past the model.
    fn light(&self, tracer: &Tracer<'_>, view: &View, ground: f64, at: u64) -> f64 {
        let (width, height) = (f64::from(self.width), f64::from(self.height));
        let part = |v: u64| f64::from(u32::try_from(v).unwrap_or(0)) + 0.5;
        let (x, y) = (
            part(at % u64::from(self.width)),
            part(at / u64::from(self.width)),
        );
        let [forward, right, up] = view.axes;
        let across = (2.0 * x - width) / height * view.half;
        let down = (1.0 - 2.0 * y / height) * view.half;
        let d = unit(add(forward, add(mul(right, across), mul(up, down))));
        let far = (ground - view.eye[2]) / d[2];
        if !far.is_finite() || far <= 0.0 || far > FAR {
            return 1.0;
        }
        let from: V = add(view.eye, mul(d, far));
        let from = [from[0], from[1], ground + LIFT];
        let open = |to: V| bright(tracer.passes(from, to, f64::INFINITY, false)).min(1.0);
        let sun = unit(tracer.scene.sun);
        // Without a sun over the horizon all the light is that of the sky.
        let (direct, whole) = if sun[2] > 0.02 {
            (SUN * open(sun), 1.0 - SUN)
        } else {
            (0.0, 1.0)
        };
        let mut dice = Dice::new(at, 0);
        let sky: f64 = (0..WAYS).map(|_| open(dice.about([0.0, 0.0, 1.0]))).sum();
        direct + whole * sky / f64::from(WAYS)
    }
}
