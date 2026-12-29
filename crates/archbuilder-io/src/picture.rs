//! Pictures of a 3D view and videos of a walk as files: the background behind the drawn model, PNG
//! and JPEG, and AVI with one JPEG for each frame (Motion JPEG), which needs no video encoder and
//! plays in the players of the operating systems.
//!
//! The window draws the pictures. `archbuilder.view.save_image` and
//! `archbuilder.view.save_video` name what it is asked for; without a window they are refused.

use std::io::{Seek, SeekFrom, Write};
use std::path::Path;

use arc_base::{Error, Result};
use arc_command::error::codes::PATH_IO;
use arc_command::{CommandSpec, Context, Permission, Registry, UndoBehavior};
use archbuilder_commands::export_file;
use archbuilder_model::sun;
use image::{ExtendedColorType, ImageEncoder};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::error::codes;

/// The identifier of the command that saves the 3D view as a picture.
pub const SAVE_IMAGE: &str = "archbuilder.view.save_image";
/// The identifier of the command that saves the walk of the 3D view as a video.
pub const SAVE_VIDEO: &str = "archbuilder.view.save_video";
/// The identifier of the command that saves the 3D view as a page for the browser.
pub const SAVE_PRESENTATION: &str = "archbuilder.view.save_presentation";

/// The range of a side of a picture, in pixels.
pub const SIDE_RANGE: (u32, u32) = (16, 8192);
/// The range of the frames of a video in a second.
pub const RATE_RANGE: (u32, u32) = (1, 60);
/// The quality of a JPEG picture, of 100.
const QUALITY: u8 = 92;
/// The largest video: the lengths in the file have 32 bits, and players read them signed.
const MAX_VIDEO: u64 = (1 << 31) - 1;

/// What is behind the model.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Background {
    /// A clear sky over a plain ground.
    #[default]
    Sky,
    /// White.
    White,
    /// Nothing: a PNG picture shows through where there is no model, a JPEG one is white there.
    Transparent,
}

/// How a picture is drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Rendering {
    /// As the view on the screen.
    #[default]
    View,
    /// Photorealistic, with grain left in dim corners: a quick look.
    Draft,
    /// Photorealistic.
    Photo,
    /// Photorealistic, with four times the work.
    Fine,
}

impl Rendering {
    /// The paths of light of each pixel; `None` for a picture as on the screen.
    #[must_use]
    pub const fn paths(self) -> Option<crate::photo::Paths> {
        match self {
            Self::View => None,
            Self::Draft => Some(crate::photo::Paths(16)),
            Self::Photo => Some(crate::photo::Paths(64)),
            Self::Fine => Some(crate::photo::Paths(256)),
        }
    }
}

/// Parameters of `archbuilder.view.save_image`.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveImage {
    /// The file to write (`.png` or `.jpg`).
    #[schemars(length(min = 1, max = 4095))]
    pub path: String,
    /// The width in pixels; 1920 by default.
    #[serde(default = "width")]
    pub width: u32,
    /// The height in pixels; 1080 by default.
    #[serde(default = "height")]
    pub height: u32,
    /// What is behind the model.
    #[serde(default)]
    pub background: Background,
    /// Whether the picture is as on the screen or photorealistic, with the light of the sun, the
    /// sky and the lamps.
    #[serde(default)]
    pub rendering: Rendering,
    /// Whether the picture shows everything around the eye, for viewers of 360° pictures. Such a
    /// picture is photorealistic and half as high as wide.
    #[serde(default)]
    pub around: bool,
    /// The hour of the sun in a photorealistic picture, 24-hour `HH:MM`; the one of the view when
    /// absent.
    #[serde(default)]
    pub time: Option<String>,
    /// Its day, `YYYY-MM-DD`; the one of the view when absent.
    #[serde(default)]
    pub date: Option<String>,
    /// The part of the sky that clouds cover in a photorealistic picture, 0 to 1.
    #[serde(default)]
    pub clouds: f64,
    /// A file with a picture of the sky all around (`.hdr`, `.png` or `.jpg`, twice as wide as
    /// high), which stands behind a photorealistic picture and lights it. Its sun is turned to
    /// where the sun stands.
    #[serde(default)]
    pub sky: Option<String>,
    /// How far that picture is turned to the left from there, in degrees.
    #[serde(default)]
    pub sky_turn: f64,
    /// A photograph (`.png` or `.jpg`) the model is put in: the picture takes its shape, and the
    /// ground in it the shadow of the model.
    #[serde(default)]
    pub photo: Option<String>,
    /// The elevation of the ground in that photograph, in meters.
    #[serde(default)]
    pub ground: f64,
    /// The camera in place of that of the viewport: the eye, the point it looks at and the
    /// vertical field of view in radians.
    #[serde(default)]
    pub camera: Option<TakenFrom>,
}

/// The camera of a photograph.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TakenFrom {
    /// The eye, in meters.
    pub eye: [f64; 3],
    /// The point it looks at.
    pub target: [f64; 3],
    /// The vertical field of view in radians.
    pub fov: f64,
}

/// Parameters of `archbuilder.view.save_presentation`.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SavePresentation {
    /// The file to write (`.html`).
    #[schemars(length(min = 1, max = 4095))]
    pub path: String,
    /// The width of the pictures in pixels; 1280 by default.
    #[serde(default = "page_width")]
    pub width: u32,
    /// The height of the pictures in pixels; 720 by default.
    #[serde(default = "page_height")]
    pub height: u32,
    /// What is behind the model; a page has no transparency, so that is white.
    #[serde(default)]
    pub background: Background,
}

fn page_width() -> u32 {
    1280
}

fn page_height() -> u32 {
    720
}

/// Parameters of `archbuilder.view.save_video`.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveVideo {
    /// The file to write (`.avi`).
    #[schemars(length(min = 1, max = 4095))]
    pub path: String,
    /// The width in pixels; 1920 by default.
    #[serde(default = "width")]
    pub width: u32,
    /// The height in pixels; 1080 by default.
    #[serde(default = "height")]
    pub height: u32,
    /// The frames in a second; 25 by default.
    #[serde(default = "rate")]
    pub rate: u32,
    /// What is behind the model; a video has no transparency, so that is white.
    #[serde(default)]
    pub background: Background,
}

fn width() -> u32 {
    1920
}

fn height() -> u32 {
    1080
}

fn rate() -> u32 {
    25
}

fn invalid() -> Error {
    Error::new(codes::PICTURE_INVALID)
}

fn io(error: std::io::Error) -> Error {
    Error::new(PATH_IO).with_source(error)
}

fn has_extension(path: &str, names: &[&str]) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|e| names.iter().any(|n| e.eq_ignore_ascii_case(n)))
}

fn sides_fit(width: u32, height: u32) -> bool {
    let side = SIDE_RANGE.0..=SIDE_RANGE.1;
    side.contains(&width) && side.contains(&height)
}

impl SaveImage {
    /// Refuses what no picture can have.
    ///
    /// # Errors
    /// `ab.io.picture_invalid`.
    pub fn check(&self) -> Result<()> {
        let time = self.time.as_deref();
        let date = self.date.as_deref();
        (sides_fit(self.width, self.height)
            && has_extension(&self.path, &["png", "jpg", "jpeg"])
            && time.is_none_or(|t| sun::parse_time(t).is_some())
            && date.is_none_or(|d| sun::parse_date(d).is_some())
            && (0.0..=1.0).contains(&self.clouds)
            && (-360.0..=360.0).contains(&self.sky_turn)
            && self.ground.abs() < 1.0e4)
            .then_some(())
            .ok_or_else(invalid)
    }
}

impl SavePresentation {
    /// Refuses what no page can have.
    ///
    /// # Errors
    /// `ab.io.picture_invalid`.
    pub fn check(&self) -> Result<()> {
        (sides_fit(self.width, self.height) && has_extension(&self.path, &["html", "htm"]))
            .then_some(())
            .ok_or_else(invalid)
    }
}

impl SaveVideo {
    /// Refuses what no video can have.
    ///
    /// # Errors
    /// `ab.io.picture_invalid`.
    pub fn check(&self) -> Result<()> {
        (sides_fit(self.width, self.height)
            && (RATE_RANGE.0..=RATE_RANGE.1).contains(&self.rate)
            && has_extension(&self.path, &["avi"]))
        .then_some(())
        .ok_or_else(invalid)
    }
}

/// What the camera of a picture looks at, for the sky behind it: the sine of the angle its middle
/// looks up, and the tangent of half its vertical field of view (zero: orthographic).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Horizon {
    /// The upward part of the direction the camera looks in, from -1 to 1.
    pub up: f64,
    /// The tangent of half the vertical field of view.
    pub half: f64,
}

/// The color of the sky, or of the ground, `rise` (from -1 to 1) above the horizon.
fn sky(rise: f64) -> [f64; 3] {
    let mix = |a: [f64; 3], b: [f64; 3], k: f64| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k);
    let horizon = [226.0, 236.0, 244.0];
    if rise >= 0.0 {
        mix(horizon, [92.0, 142.0, 205.0], rise.min(1.0).powf(0.6))
    } else {
        // A short haze, then ground.
        mix(horizon, [186.0, 184.0, 176.0], (-rise * 12.0).min(1.0))
    }
}

/// Puts `background` behind a picture drawn with a transparent one (premultiplied RGBA, 8 bits),
/// `width` pixels wide. A transparent picture gets plain, not premultiplied, colors.
pub fn lay_behind(rgba: &mut [u8], width: u32, background: Background, horizon: Horizon) {
    let row = width as usize * 4;
    if row == 0 {
        return;
    }
    let rows = rgba.len() / row;
    #[allow(clippy::cast_precision_loss, reason = "a few thousand rows")]
    let height = rows as f64;
    let level = (1.0 - horizon.up * horizon.up).max(0.0).sqrt();
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to a byte"
    )]
    let byte = |v: f64| v.round().clamp(0.0, 255.0) as u8;
    for (y, line) in rgba.chunks_exact_mut(row).enumerate() {
        #[allow(clippy::cast_precision_loss, reason = "a few thousand rows")]
        let at = 1.0 - 2.0 * (y as f64 + 0.5) / height;
        let color = match background {
            Background::White => [255.0; 3],
            Background::Transparent => [0.0; 3],
            // The sky of an orthographic view runs over the picture.
            Background::Sky if horizon.half <= 0.0 => sky((at + 1.0) / 2.0),
            Background::Sky => {
                let rise = horizon.up + level * at * horizon.half;
                sky(rise / (1.0 + (at * horizon.half).powi(2)).sqrt())
            }
        };
        for pixel in line.chunks_exact_mut(4) {
            let a = f64::from(pixel[3]) / 255.0;
            if background == Background::Transparent {
                if a > 0.0 {
                    for c in &mut pixel[..3] {
                        *c = byte(f64::from(*c) / a);
                    }
                }
                continue;
            }
            for (c, behind) in pixel.iter_mut().zip(color) {
                *c = byte(f64::from(*c) + behind * (1.0 - a));
            }
            pixel[3] = 255;
        }
    }
}

/// The picture (plain RGBA, 8 bits) as a JPEG file; what is transparent becomes white.
///
/// # Errors
/// `ab.io.picture_invalid` when the size does not fit the pixels.
pub fn jpeg(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>> {
    let rgb: Vec<u8> = rgba
        .chunks_exact(4)
        .flat_map(|p| {
            let a = u32::from(p[3]);
            [p[0], p[1], p[2]].map(|c| {
                u8::try_from((u32::from(c) * a + 255 * (255 - a)) / 255).unwrap_or(u8::MAX)
            })
        })
        .collect();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, QUALITY)
        .encode(&rgb, width, height, ExtendedColorType::Rgb8)
        .map_err(|e| invalid().with_source(e))?;
    Ok(out)
}

/// Marks the JPEG file `jpeg` as a picture all around, `width` pixels wide, for the viewers that
/// turn in it: the Photo Sphere properties as XMP, right after the start of the file.
#[must_use]
pub fn marked_around(jpeg: &[u8], width: u32) -> Vec<u8> {
    let height = width / 2;
    let xmp = format!(
        "http://ns.adobe.com/xap/1.0/\0<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF \
         xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description \
         rdf:about=\"\" xmlns:GPano=\"http://ns.google.com/photos/1.0/panorama/\" \
         GPano:ProjectionType=\"equirectangular\" GPano:UsePanoramaViewer=\"True\" \
         GPano:CroppedAreaImageWidthPixels=\"{width}\" \
         GPano:CroppedAreaImageHeightPixels=\"{height}\" \
         GPano:FullPanoWidthPixels=\"{width}\" GPano:FullPanoHeightPixels=\"{height}\" \
         GPano:CroppedAreaLeftPixels=\"0\" GPano:CroppedAreaTopPixels=\"0\"/></rdf:RDF></x:xmpmeta>"
    );
    // The length counts itself; the text is far shorter than its limit.
    let length = u16::try_from(xmp.len() + 2).unwrap_or(u16::MAX);
    let (start, rest) = jpeg.split_at(jpeg.len().min(2));
    let mut out = start.to_vec();
    out.extend([0xff, 0xe1]);
    out.extend(length.to_be_bytes());
    out.extend(xmp.as_bytes());
    out.extend(rest);
    out
}

/// The picture (plain RGBA, 8 bits) as a PNG file.
pub(crate) fn png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(rgba, width, height, ExtendedColorType::Rgba8)
        .map_err(|e| invalid().with_source(e))?;
    Ok(out)
}

/// Writes the picture (plain RGBA, 8 bits) to `path`, as JPEG or PNG by its extension; a JPEG
/// picture `around` the eye is marked as one.
///
/// # Errors
/// As [`jpeg`], and those of [`export_file::write_path`].
pub fn write_image(
    path: &Path,
    rgba: &[u8],
    (width, height): (u32, u32),
    around: bool,
) -> Result<()> {
    let bytes = if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("png"))
    {
        png(rgba, width, height)?
    } else if around {
        marked_around(&jpeg(rgba, width, height)?, width)
    } else {
        jpeg(rgba, width, height)?
    };
    export_file::write_path(path, &bytes)
}

/// A video that is being written: an AVI file with a JPEG picture for each frame.
pub struct Video<W> {
    out: W,
    /// Where each frame begins, from the start of the frame list, and its length.
    index: Vec<(u32, u32)>,
    /// The bytes written.
    at: u64,
    size: (u32, u32),
    rate: u32,
}

/// The bytes before the first frame.
const HEADER: usize = 224;
/// Where the frame list begins: the offsets of the index count from its type.
const MOVI: u64 = 220;

impl<W: Write + Seek> Video<W> {
    /// Starts a video of `width` by `height` pixels with `rate` frames a second.
    ///
    /// # Errors
    /// `cmd.path.io`.
    pub fn new(mut out: W, (width, height): (u32, u32), rate: u32) -> Result<Self> {
        // The header says how many frames there are: it is written last.
        out.write_all(&[0; HEADER]).map_err(io)?;
        Ok(Self {
            out,
            index: Vec::new(),
            at: HEADER as u64,
            size: (width, height),
            rate,
        })
    }

    /// Adds the next frame, a JPEG file.
    ///
    /// # Errors
    /// `ab.io.video_too_long` past 2 GB, `cmd.path.io`.
    pub fn frame(&mut self, jpeg: &[u8]) -> Result<()> {
        let too_long = || Error::new(codes::VIDEO_TOO_LONG);
        let length = u32::try_from(jpeg.len()).map_err(|_| too_long())?;
        let from = u32::try_from(self.at - MOVI).map_err(|_| too_long())?;
        let padded = 8 + u64::from(length) + u64::from(length % 2);
        // The index that follows has 16 bytes for each frame.
        let index = 8 + 16 * (self.index.len() as u64 + 1);
        if self.at + padded + index > MAX_VIDEO {
            return Err(too_long());
        }
        self.out.write_all(b"00dc").map_err(io)?;
        self.out.write_all(&length.to_le_bytes()).map_err(io)?;
        self.out.write_all(jpeg).map_err(io)?;
        if length % 2 == 1 {
            self.out.write_all(&[0]).map_err(io)?;
        }
        self.at += padded;
        self.index.push((from, length));
        Ok(())
    }

    /// Writes the index and the header, and ends the file.
    ///
    /// # Errors
    /// `cmd.path.io`.
    pub fn finish(mut self) -> Result<()> {
        // `frame` keeps every length below 2 GB.
        let short = |v: u64| u32::try_from(v).unwrap_or(u32::MAX);
        let frames = short(self.index.len() as u64);
        let mut index = Vec::with_capacity(8 + self.index.len() * 16);
        index.extend(b"idx1");
        index.extend((frames * 16).to_le_bytes());
        for (from, length) in &self.index {
            index.extend(b"00dc");
            // Every frame is complete in itself.
            for v in [0x10, *from, *length] {
                index.extend(v.to_le_bytes());
            }
        }
        self.out.write_all(&index).map_err(io)?;
        let largest = self.index.iter().map(|f| f.1).max().unwrap_or(0);
        let total = short(self.at + index.len() as u64);
        let (width, height) = self.size;
        let mut h: Vec<u8> = Vec::with_capacity(HEADER);
        let mut put = |name: &[u8; 4], numbers: &[u32]| {
            h.extend(name);
            for v in numbers {
                h.extend(v.to_le_bytes());
            }
        };
        put(b"RIFF", &[total - 8]);
        put(b"AVI ", &[]);
        put(b"LIST", &[192]);
        put(b"hdrl", &[]);
        put(
            b"avih",
            &[
                56,
                1_000_000 / self.rate,
                largest.saturating_mul(self.rate),
                0,
                0x10,
                frames,
                0,
                1,
                largest,
                width,
                height,
                0,
                0,
                0,
                0,
            ],
        );
        put(b"LIST", &[116]);
        put(b"strl", &[]);
        put(b"strh", &[56]);
        put(b"vids", &[]);
        put(
            b"MJPG",
            &[
                0,
                0,
                0,
                1,
                self.rate,
                0,
                frames,
                largest,
                u32::MAX,
                0,
                0,
                (height << 16) | width,
            ],
        );
        put(b"strf", &[40, 40, width, height, (24 << 16) | 1]);
        put(b"MJPG", &[width * height * 3, 0, 0, 0, 0]);
        put(b"LIST", &[short(self.at - MOVI)]);
        put(b"movi", &[]);
        debug_assert_eq!(h.len(), HEADER, "the header has its fixed length");
        self.out.seek(SeekFrom::Start(0)).map_err(io)?;
        self.out.write_all(&h).map_err(io)?;
        self.out.flush().map_err(io)
    }
}

fn needs_window<P>(_: &mut Context<'_>, _: P) -> Result<()> {
    Err(Error::new(codes::PICTURE_NEEDS_WINDOW))
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    struct Msg {
        message_id: &'static str,
    }
    registry.register(
        CommandSpec::new(
            SAVE_IMAGE,
            Msg {
                message_id: "ab-io-command-save-image-label",
            }
            .message_id,
            Msg {
                message_id: "ab-io-command-save-image-description",
            }
            .message_id,
            needs_window::<SaveImage>,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileWrite]),
    )?;
    registry.register(
        CommandSpec::new(
            SAVE_VIDEO,
            Msg {
                message_id: "ab-io-command-save-video-label",
            }
            .message_id,
            Msg {
                message_id: "ab-io-command-save-video-description",
            }
            .message_id,
            needs_window::<SaveVideo>,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileWrite]),
    )?;
    registry.register(
        CommandSpec::new(
            SAVE_PRESENTATION,
            Msg {
                message_id: "ab-io-command-save-presentation-label",
            }
            .message_id,
            Msg {
                message_id: "ab-io-command-save-presentation-description",
            }
            .message_id,
            needs_window::<SavePresentation>,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileWrite]),
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "test code")]

    use super::*;

    #[test]
    fn a_picture_all_around_stays_a_picture_and_says_what_it_is() {
        let plain = jpeg(&[200, 100, 50, 255].repeat(32 * 16), 32, 16).unwrap();
        let marked = marked_around(&plain, 32);
        let read = image::load_from_memory(&marked).unwrap();
        assert_eq!((read.width(), read.height()), (32, 16));
        let length = usize::from(u16::from_be_bytes([marked[4], marked[5]]));
        assert_eq!(marked[4 + length..], plain[2..]);
        let text = String::from_utf8_lossy(&marked[6..4 + length]).into_owned();
        assert!(text.contains("GPano:FullPanoHeightPixels=\"16\""), "{text}");
    }

    #[test]
    fn a_video_has_its_frames_where_the_index_says() {
        let mut file = std::io::Cursor::new(Vec::new());
        let frames: Vec<Vec<u8>> = (1..=3u8)
            .map(|k| jpeg(&[k * 60, 0, 0, 255].repeat(32 * 16), 32, 16).unwrap())
            .collect();
        let mut video = Video::new(&mut file, (32, 16), 25).unwrap();
        for f in &frames {
            video.frame(f).unwrap();
        }
        video.finish().unwrap();
        let bytes = file.into_inner();
        let number = |at: usize| {
            usize::try_from(u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())).unwrap()
        };
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(number(4), bytes.len() - 8);
        // The lists hold each other exactly.
        assert_eq!(&bytes[12..16], b"LIST");
        let movi = 20 + number(16);
        assert_eq!(&bytes[movi..movi + 4], b"LIST");
        assert_eq!(&bytes[movi + 8..movi + 12], b"movi");
        let index = movi + 8 + number(movi + 4);
        assert_eq!(&bytes[index..index + 4], b"idx1");
        assert_eq!(number(index + 4), 48);
        for (k, frame) in frames.iter().enumerate() {
            let entry = index + 8 + 16 * k;
            let (from, length) = (movi + 8 + number(entry + 8), number(entry + 12));
            assert_eq!(&bytes[from..from + 4], b"00dc");
            assert_eq!(&bytes[from + 8..from + 8 + length], frame.as_slice());
        }
    }

    #[test]
    fn the_background_fills_what_the_model_leaves_open() {
        let level = Horizon { up: 0.0, half: 0.5 };
        // One column: sky, half covered by black, ground.
        let picture = [
            [0, 0, 0, 0],
            [0, 0, 0, 128],
            [10, 20, 30, 255],
            [0, 0, 0, 0],
        ]
        .concat();
        let mut on_sky = picture.clone();
        lay_behind(&mut on_sky, 1, Background::Sky, level);
        assert!(on_sky[2] > on_sky[0], "blue above");
        assert!(on_sky[12] >= on_sky[14], "ground below");
        assert_eq!(on_sky[8..12], [10, 20, 30, 255]);
        let mut on_white = picture.clone();
        lay_behind(&mut on_white, 1, Background::White, level);
        assert_eq!(on_white[4..8], [127, 127, 127, 255]);
        let mut open = [100, 50, 0, 128].to_vec();
        lay_behind(&mut open, 1, Background::Transparent, level);
        assert_eq!(open, [199, 100, 0, 128]);
    }
}
