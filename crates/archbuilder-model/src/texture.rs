//! What a material looks like close up: a pattern made here from the color of the material, or a
//! picture of the user. The pattern repeats over the faces that show the material in 3D; drawings
//! show its joints ([`crate::plan`]) and keep the cut pattern ([`crate::material::Pattern`]).

use std::sync::{Arc, Mutex};

use arc_base::bitmap::Bitmap;
use arc_base::{Color, ObjectId};
use arc_doc::{Snapshot, Value};

use crate::cleanup::{Store, cached};
use crate::material::{Material, field};
use crate::spatial;

/// The name and version of the encoding of a picture: the bytes of a PNG or JPEG file.
pub const ENCODING: (&str, u32) = ("archbuilder.picture", 1);
/// The width of one repeat, in meters; zero is the usual width of the texture.
pub const SIZE_RANGE: (f64, f64) = (0.0, 100.0);
/// The most bytes of the file of a picture.
pub const MAX_FILE: usize = 32 << 20;
/// The widest and highest a picture is drawn, in pixels; a larger one is halved.
const MAX_SIDE: u32 = 2048;
/// The width of the patterns made here, in pixels.
const SIDE: u32 = 512;

coded! {
    /// What covers the faces of a material in 3D.
    Texture {
        /// The plain color.
        #[default]
        None = 0, "none";
        /// Bricks in running bond.
        Brick = 1, "brick";
        /// Large blocks in running bond.
        Block = 2, "block";
        /// Square tiles.
        Tile = 3, "tile";
        /// Boards side by side.
        Planks = 4, "planks";
        /// Squares of strips that change direction.
        Parquet = 5, "parquet";
        /// Stones of different length in courses.
        Stone = 6, "stone";
        /// Cast concrete.
        Concrete = 7, "concrete";
        /// Rough plaster.
        Plaster = 8, "plaster";
        /// Curved roof tiles.
        RoofTile = 9, "roof_tile";
        /// Metal sheets with standing seams.
        Seam = 10, "seam";
        /// Gravel.
        Gravel = 11, "gravel";
        /// Grass.
        Grass = 12, "grass";
        /// The picture of the material.
        Picture = 13, "picture";
    }
}

impl Texture {
    /// The usual width and height of one repeat, in meters.
    pub(crate) const fn size(self) -> [f64; 2] {
        match self {
            Self::Block => [0.8, 0.8],
            Self::Tile | Self::Parquet => [0.6, 0.6],
            Self::Planks => [1.6, 1.2],
            Self::Stone => [1.6, 1.0],
            Self::Concrete => [2.0, 2.0],
            Self::RoofTile => [0.8, 1.2],
            Self::None
            | Self::Brick
            | Self::Plaster
            | Self::Seam
            | Self::Gravel
            | Self::Grass
            | Self::Picture => [1.0, 1.0],
        }
    }
}

/// What covers the faces of a material: the pixels and the map from meters along and up the face
/// to them, 0 to 1 from the left and from the top.
#[derive(Debug, Clone)]
pub struct Covering {
    /// The pixels; the same allocation for every element of the material.
    pub pixels: Arc<Bitmap>,
    /// The rows of the map of `(along, up, 1)`.
    pub place: [[f32; 3]; 2],
}

static PIXELS: Store<Option<(Arc<Bitmap>, [f64; 2])>> = Mutex::new(Vec::new());

/// What covers the faces of the material `id`; `None` for the plain color, and for a picture that
/// cannot be read.
#[must_use]
pub fn covering(snapshot: &Snapshot, id: ObjectId) -> Option<Covering> {
    let object = spatial::get(snapshot, id)?;
    let material = Material::of(&object);
    if material.texture == Texture::None {
        return None;
    }
    let kept = cached(&PIXELS, id, 0, vec![Arc::clone(&object)], || {
        if material.texture == Texture::Picture {
            let Some(Some(Value::Geometry(file))) = object.values.get(field::PICTURE) else {
                return None;
            };
            let picture = shrunk(crate::underlay::pixels(&file.0)?);
            let high = f64::from(picture.height()) / f64::from(picture.width());
            return Some((Arc::new(picture), [1.0, high]));
        }
        let size = material.texture.size();
        made(material.texture, material.color).map(|b| (Arc::new(b), size))
    });
    let (pixels, [wide, high]) = kept.as_ref().clone()?;
    let factor = if material.texture_size > 0.0 {
        material.texture_size / wide
    } else {
        1.0
    };
    Some(Covering {
        pixels,
        place: place([wide * factor, high * factor], material.texture_angle),
    })
}

/// One repeat of the texture of `material`, for a picture of it outside any face; `None` for the
/// plain color and for a picture of the user.
#[must_use]
pub fn repeat(material: &Material) -> Option<Bitmap> {
    let plain = matches!(material.texture, Texture::None | Texture::Picture);
    (!plain)
        .then(|| made(material.texture, material.color))
        .flatten()
}

/// The map to an image of `size` meters that is turned by `angle` counterclockwise.
#[expect(
    clippy::cast_possible_truncation,
    reason = "places on an image are in single precision"
)]
fn place([wide, high]: [f64; 2], angle: f64) -> [[f32; 3]; 2] {
    let (sin, cos) = angle.sin_cos();
    [
        [cos / wide, sin / wide, 0.0],
        [sin / high, -cos / high, 1.0],
    ]
    .map(|row| row.map(|v| v as f32))
}

/// `picture` halved until it is not larger than a covering is drawn.
pub(crate) fn shrunk(mut picture: Bitmap) -> Bitmap {
    while picture.width().max(picture.height()) > MAX_SIDE {
        match picture.half() {
            Some(half) => picture = half,
            None => break,
        }
    }
    picture
}

/// A number from 0 to 1 that belongs to a cell.
fn chance(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = x.cast_unsigned().wrapping_mul(0x9E37_79B1)
        ^ y.cast_unsigned().wrapping_mul(0x85EB_CA77)
        ^ seed.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    f32::from(u16::try_from((h ^ (h >> 15)) >> 16).unwrap_or(0)) / 65535.0
}

/// The cell of `x` and the place in it.
#[expect(clippy::cast_possible_truncation, reason = "cells of one image")]
fn cell(x: f32) -> (i32, f32) {
    (x.floor() as i32, x - x.floor())
}

/// Smooth noise from 0 to 1 with `cells` cells over the image, which repeats.
fn noise(at: [f32; 2], cells: [i16; 2], seed: u32) -> f32 {
    let (x, fx) = cell(at[0] * f32::from(cells[0]));
    let (y, fy) = cell(at[1] * f32::from(cells[1]));
    let value = |dx: i32, dy: i32| {
        chance(
            (x + dx).rem_euclid(i32::from(cells[0])),
            (y + dy).rem_euclid(i32::from(cells[1])),
            seed,
        )
    };
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let row = |dy| mix(value(0, dy), value(1, dy), ease(fx));
    mix(row(0), row(1), ease(fy))
}

/// Noise of several sizes, from 0 to 1.
fn rough(at: [f32; 2], seed: u32) -> f32 {
    0.5 * noise(at, [8, 8], seed)
        + 0.3 * noise(at, [32, 32], seed + 1)
        + 0.2 * noise(at, [128, 128], seed + 2)
}

/// Whether a place in a cell of `size` meters is within half of `joint` of its edge.
fn on_joint([x, y]: [f32; 2], [wide, high]: [f32; 2], joint: f32) -> bool {
    let near = |t: f32, side: f32| t.min(1.0 - t) * side < joint / 2.0;
    near(x, wide) || near(y, high)
}

/// Where the boards of the `row`th row from below end, 0 to 1 along the repeat.
pub(crate) fn board_end(row: u8) -> f64 {
    // The rows of an image count from its top.
    f64::from(1.0 - chance(7 - i32::from(row), 0, 5)).rem_euclid(1.0)
}

/// Where the stones of the `row`th course from below end, 0 to 1 along the repeat.
pub(crate) fn stone_ends(row: u8) -> [f64; 3] {
    let row = 3 - i32::from(row);
    let from = f64::from(chance(row, 2, 17));
    let [first, second] = stones(row).map(f64::from);
    [0.0, first, second].map(|at| (at - from).rem_euclid(1.0))
}

/// Where the first and the second of the three stones in the course `row` end.
fn stones(row: i32) -> [f32; 2] {
    [
        0.22 + 0.16 * chance(row, 3, 17),
        0.6 + 0.14 * chance(row, 4, 17),
    ]
}

/// How bright the texture is at a place of the image, 1 for the color of the material; `None` on
/// a joint.
fn shade(texture: Texture, at: [f32; 2]) -> Option<f32> {
    let [x, y] = at;
    let grain = rough(at, 1);
    // A course of `count` equal pieces, every other one moved by half a piece.
    let bond = |count: i16, courses: i16, size: [f32; 2], joint: f32| {
        let (row, v) = cell(y * f32::from(courses));
        let shift = if row.rem_euclid(2) == 0 { 0.0 } else { 0.5 };
        let (column, u) = cell(x * f32::from(count) + shift);
        let piece = chance(column.rem_euclid(i32::from(count)), row, 7);
        (!on_joint([u, v], size, joint)).then_some(0.78 + 0.3 * piece + 0.2 * (grain - 0.5))
    };
    match texture {
        Texture::None | Texture::Picture => Some(1.0),
        Texture::Brick => bond(4, 16, [0.25, 0.0625], 0.01),
        Texture::Block => bond(2, 4, [0.4, 0.2], 0.01),
        Texture::Tile => {
            let ((column, u), (row, v)) = (cell(x * 2.0), cell(y * 2.0));
            (!on_joint([u, v], [0.3, 0.3], 0.004))
                .then_some(0.95 + 0.08 * chance(column, row, 3) + 0.06 * (grain - 0.5))
        }
        Texture::Planks => {
            let (row, v) = cell(y * 8.0);
            let (_, u) = cell(x + chance(row, 0, 5));
            let fibre = noise([x, y], [8, 256], 11);
            (!on_joint([u, v], [1.6, 0.15], 0.003))
                .then_some(0.75 + 0.3 * chance(row, 1, 5) + 0.25 * (fibre - 0.5))
        }
        Texture::Parquet => {
            let ((column, u), (row, v)) = (cell(x * 2.0), cell(y * 2.0));
            let turned = (column + row).rem_euclid(2) == 1;
            let (along, across) = if turned { (v, u) } else { (u, v) };
            let (strip, w) = cell(across * 4.0);
            let fibre = if turned {
                noise([x, y], [256, 16], 13)
            } else {
                noise([x, y], [16, 256], 13)
            };
            let piece = chance(column * 2 + row, strip, 9);
            (!on_joint([along, w], [0.3, 0.075], 0.002))
                .then_some(0.78 + 0.28 * piece + 0.2 * (fibre - 0.5))
        }
        Texture::Stone => {
            let (row, v) = cell(y * 4.0);
            let from = chance(row, 2, 17);
            let along = (x + from).fract();
            // Three stones in a course, the joints at a place of their own.
            let [first, second] = stones(row);
            let (stone, start, end) = if along < first {
                (0, 0.0, first)
            } else if along < second {
                (1, first, second)
            } else {
                (2, second, 1.0)
            };
            let u = (along - start) / (end - start);
            (!on_joint([u, v], [(end - start) * 1.6, 0.25], 0.014))
                .then_some(0.72 + 0.35 * chance(stone, row, 19) + 0.45 * (grain - 0.5))
        }
        Texture::Concrete => Some(0.96 + 0.25 * (grain - 0.5)),
        Texture::Plaster => {
            Some(0.97 + 0.22 * (noise(at, [128, 128], 21) - 0.5) + 0.1 * (grain - 0.5))
        }
        Texture::RoofTile => {
            let ((column, u), (row, v)) = (cell(x * 4.0), cell(y * 4.0));
            let round = (u * std::f32::consts::PI).sin();
            // The lower edge of a tile lies over the next one and shades it.
            let under = if v < 0.12 { 0.55 } else { 1.0 };
            Some(under * (0.5 + 0.5 * round) * (0.9 + 0.25 * chance(column, row, 23)))
        }
        Texture::Seam => {
            let (_, u) = cell(x * 2.0);
            Some(if u < 0.03 {
                1.25
            } else if u < 0.06 {
                0.55
            } else {
                0.97 + 0.06 * (grain - 0.5)
            })
        }
        Texture::Gravel => {
            let (column, row) = (x * 24.0, y * 24.0);
            let ((cx, _), (cy, _)) = (cell(column), cell(row));
            let mut near = (f32::MAX, 0.0);
            for (dx, dy) in (-1..=1_i16).flat_map(|dx| (-1..=1_i16).map(move |dy| (dx, dy))) {
                let (gx, gy) = (cx + i32::from(dx), cy + i32::from(dy));
                let (wx, wy) = (gx.rem_euclid(24), gy.rem_euclid(24));
                let px = column.floor() + f32::from(dx) + chance(wx, wy, 29);
                let py = row.floor() + f32::from(dy) + chance(wx, wy, 31);
                let far = (px - column).hypot(py - row);
                if far < near.0 {
                    near = (far, chance(wx, wy, 37));
                }
            }
            Some((1.15 - 0.7 * near.0) * (0.65 + 0.6 * near.1))
        }
        Texture::Grass => {
            Some(0.55 + 0.5 * noise(at, [128, 48], 41) + 0.35 * noise(at, [16, 16], 43))
        }
    }
}

/// The color of the joints of a texture, sRGB.
const fn joint(texture: Texture) -> [f32; 3] {
    match texture {
        Texture::Planks | Texture::Parquet => [0.16, 0.11, 0.07],
        Texture::Tile => [0.62, 0.61, 0.59],
        _ => [0.70, 0.68, 0.64],
    }
}

/// One repeat of `texture` for a material of the linear `color`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "sides are small, and channels are clamped to a byte"
)]
fn made(texture: Texture, color: Color) -> Option<Bitmap> {
    let [wide, high] = texture.size();
    let height = (f64::from(SIDE) * high / wide).round() as u32;
    let [r, g, b, _] = color.to_srgb8();
    let base = [r, g, b].map(|c| f32::from(c) / 255.0);
    let mut rgba = Vec::with_capacity(SIDE as usize * height as usize * 4);
    for row in 0..height {
        for column in 0..SIDE {
            let at = [
                (column as f32 + 0.5) / SIDE as f32,
                (row as f32 + 0.5) / height as f32,
            ];
            let pixel = match shade(texture, at) {
                Some(bright) => base.map(|c| c * bright),
                None => joint(texture),
            };
            rgba.extend(pixel.map(|c| (c * 255.0).round().clamp(0.0, 255.0) as u8));
            rgba.push(255);
        }
    }
    Bitmap::new(SIDE, height, rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes every pattern to the folder `AB_TEXTURES` names, to look at.
    #[test]
    fn every_texture_is_made_and_repeats() {
        for texture in Texture::ALL {
            let image = made(texture, Color::new(0.4, 0.2, 0.1, 1.0)).unwrap();
            let plain = matches!(texture, Texture::None | Texture::Picture);
            let first = image.rgba().get(..4).unwrap();
            let one = image.rgba().chunks_exact(4).all(|p| p == first);
            assert_eq!(one, plain, "{texture:?}");
            for seed in [0.0, 0.31, 0.77] {
                // Noise goes on over the edge of the image.
                let (a, b) = (rough([0.0, seed], 1), rough([0.999_999, seed], 1));
                assert!((a - b).abs() < 0.01, "{a} {b}");
            }
            if let Ok(folder) = std::env::var("AB_TEXTURES") {
                let file = std::path::Path::new(&folder).join(format!("{}.png", texture.name()));
                image::save_buffer(
                    file,
                    image.rgba(),
                    image.width(),
                    image.height(),
                    image::ColorType::Rgba8,
                )
                .unwrap();
            }
        }
    }

    #[test]
    fn a_turned_image_has_its_edge_along_the_turn() {
        let [across, down] = place([2.0, 1.0], std::f64::consts::FRAC_PI_2);
        let of = |row: [f32; 3], x: f32, y: f32| row[0] * x + row[1] * y + row[2];
        // Up the face is along the image after a quarter turn.
        assert!((of(across, 0.0, 2.0) - 1.0).abs() < 1e-6);
        assert!((of(down, 0.0, 2.0) - 1.0).abs() < 1e-6);
        assert!((of(down, -1.0, 0.0)).abs() < 1e-6);
    }
}
