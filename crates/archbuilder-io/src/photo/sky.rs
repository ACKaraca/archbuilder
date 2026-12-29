//! The sky of a photorealistic picture: clouds that are worked out, and a picture of a sky all
//! around, which stands behind the model and lights it.

use std::f64::consts::{PI, TAU};
use std::path::Path;

use arc_base::{Error, Result};
use image::ImageFormat;

use super::{V, add, bright, dot, linear, mix, mul};
use crate::error::codes;

/// The largest file of a sky, in bytes.
const MOST: u64 = 512 << 20;
/// The most pixels along the picture of a sky.
const WIDEST: u32 = 8192;
/// The brightest a spot of a picture is taken, in times its mean: the sun is a light of its own.
const BRIGHTEST: f64 = 30.0;

/// A picture of the sky all around (equirectangular), as bright as light.
#[derive(Debug, Clone)]
pub struct Backdrop {
    size: [usize; 2],
    /// The colors row by row from straight up, linear; level ground under them gets a light of one.
    pixels: Vec<[f32; 3]>,
    /// The part of the way around at which its brightest spot stands.
    peak: f64,
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "a color needs no more than single precision"
)]
fn single(v: V) -> [f32; 3] {
    v.map(|v| v as f32)
}

#[allow(clippy::cast_precision_loss, reason = "a few thousand pixels")]
fn float(n: usize) -> f64 {
    n as f64
}

fn wrong() -> Error {
    Error::new(codes::SKY_INVALID)
}

impl Backdrop {
    /// Reads the picture in the file `path`: HDR (Radiance), PNG or JPEG, twice as wide as high.
    ///
    /// # Errors
    /// `ab.io.sky_invalid` for a file that cannot be read or is no picture all around.
    pub fn read(path: &Path) -> Result<Self> {
        let length = std::fs::metadata(path).map_err(|e| wrong().with_source(e))?;
        if length.len() > MOST {
            return Err(wrong());
        }
        let bytes = std::fs::read(path).map_err(|e| wrong().with_source(e))?;
        let format = image::guess_format(&bytes).map_err(|e| wrong().with_source(e))?;
        let mut reader = image::ImageReader::with_format(std::io::Cursor::new(&bytes), format);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(WIDEST);
        limits.max_image_height = Some(WIDEST / 2);
        reader.limits(limits);
        let read = reader.decode().map_err(|e| wrong().with_source(e))?;
        let read = read.into_rgb32f();
        let (width, height) = read.dimensions();
        let color = |p: &image::Rgb<f32>| {
            let c = p.0.map(|v| {
                if v.is_finite() {
                    f64::from(v).max(0.0)
                } else {
                    0.0
                }
            });
            if format == ImageFormat::Hdr {
                c
            } else {
                c.map(linear)
            }
        };
        let size = [width, height].map(|v| usize::try_from(v).unwrap_or(0));
        Self::new(size, read.pixels().map(color).collect())
    }

    /// The sky of `colors`, linear, row by row from straight up.
    fn new([width, height]: [usize; 2], mut colors: Vec<V>) -> Result<Self> {
        if width < 2 || width != 2 * height || colors.len() != width * height {
            return Err(wrong());
        }
        // The sky is what stands over the horizon: each pixel by its size and by how steeply its
        // light falls on level ground.
        let weight = |k: usize| {
            let up = PI * (0.5 - (float(k / width) + 0.5) / float(height));
            (up.sin().max(0.0) * up.cos(), up.cos())
        };
        let light = |colors: &[V], of: fn((f64, f64)) -> f64| {
            let each = colors.iter().enumerate();
            each.map(|(k, c)| bright(*c) * of(weight(k))).sum::<f64>()
        };
        let whole: f64 = (0..colors.len()).map(|k| weight(k).1).sum();
        let most = BRIGHTEST * light(&colors, |w| w.1) / whole;
        if !most.is_finite() || most <= 0.0 {
            return Err(wrong());
        }
        // Many pixels are as bright as can be in a common picture: the middle of them all.
        let peak = colors.iter().map(|c| bright(*c)).fold(0.0, f64::max);
        let mut toward = [0.0, 0.0];
        for (k, c) in colors.iter_mut().enumerate() {
            let own = bright(*c);
            if own >= 0.98 * peak {
                let (sin, cos) = (TAU * float(k % width) / float(width)).sin_cos();
                toward = [toward[0] + cos * weight(k).1, toward[1] + sin * weight(k).1];
            }
            if own > most {
                *c = mul(*c, most / own);
            }
        }
        // One pixel is this large a part of the sky.
        let pixel = TAU / float(width) * PI / float(height);
        let ground = light(&colors, |w| w.0) * pixel;
        if ground <= 0.0 {
            return Err(wrong());
        }
        Ok(Self {
            size: [width, height],
            pixels: colors
                .into_iter()
                .map(|c| single(mul(c, 1.0 / ground)))
                .collect(),
            peak: (toward[1].atan2(toward[0]) / TAU).rem_euclid(1.0),
        })
    }

    /// The color toward `d`, with the brightest spot under the sun, which stands toward `sun`, and
    /// the picture turned to the left by `turn` radians.
    pub(super) fn from(&self, d: V, sun: V, turn: f64) -> V {
        // Going right in the picture is going clockwise seen from above.
        let around = |d: V| -d[1].atan2(d[0]) / TAU;
        let [width, height] = self.size;
        let x = (around(d) - around(sun) + self.peak + turn / TAU).rem_euclid(1.0) * float(width);
        let y = (0.5 - d[2].clamp(-1.0, 1.0).asin() / PI) * float(height) - 0.5;
        let (x, y) = (x.max(0.0), y.clamp(0.0, float(height - 1)));
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "within the picture"
        )]
        let (column, row) = (x as usize, y as usize);
        let at = |c: usize, r: usize| {
            let place = r.min(height - 1) * width + c % width;
            let found = self.pixels.get(place).copied().unwrap_or_default();
            found.map(f64::from)
        };
        let across = |r| mix(at(column, r), at(column + 1, r), x.fract());
        mix(across(row), across(row + 1), y.fract())
    }
}

/// A number from 0 to 1 for a corner of a grid, always the same.
fn chance(x: i64, y: i64) -> f64 {
    let mut z = x.cast_unsigned().wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ y.cast_unsigned().wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    #[allow(clippy::cast_precision_loss, reason = "53 bits")]
    let part = (z >> 11) as f64 / 9_007_199_254_740_992.0;
    part
}

/// Chance numbers that change smoothly over the plane.
fn waves([x, y]: [f64; 2]) -> f64 {
    let ease = |v: f64| v * v * (3.0 - 2.0 * v);
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a sky of a few hundred cells"
    )]
    let (i, j) = (x.floor() as i64, y.floor() as i64);
    let (u, v) = (ease(x - x.floor()), ease(y - y.floor()));
    let along = |j: i64| chance(i, j) * (1.0 - u) + chance(i + 1, j) * u;
    along(j) * (1.0 - v) + along(j + 1) * v
}

/// How thick the clouds are toward `d` when they cover the part `cover` of the sky: 0 to 1.
pub(super) fn thick(d: V, cover: f64) -> f64 {
    if cover <= 0.0 || d[2] <= 0.0 {
        return 0.0;
    }
    // Where the way meets a layer of clouds that sinks a little toward the horizon.
    let mut at = [d[0], d[1]].map(|v| 1.7 * v / (d[2] + 0.09) + 40.0);
    let (mut sum, mut size) = (0.0, 0.5);
    for _ in 0..5 {
        sum += size * waves(at);
        size *= 0.5;
        // Each finer layer is turned, so that the grid does not show.
        at = [1.6 * at[0] + 1.2 * at[1], 1.6 * at[1] - 1.2 * at[0]];
    }
    let from = 0.72 - 0.62 * cover;
    let k = ((sum - from) / 0.24).clamp(0.0, 1.0);
    let haze = (d[2] / 0.06).min(1.0);
    k * k * (3.0 - 2.0 * k) * haze.max(cover * cover)
}

/// The color of clouds as thick as `thick` toward `d`, in the light of the sky `around` and of the
/// sun, which gives `shine` from `sun`.
pub(super) fn cloud(d: V, thick: f64, around: V, (sun, shine): (V, V)) -> V {
    let near = dot(d, sun).max(0.0);
    // Thin clouds let the sun through, most beside it; thick ones are gray below.
    let lit = (0.10 + 0.15 * near.powi(24)) * (1.0 - 0.6 * thick);
    let gray = bright(around) * (0.95 - 0.35 * thick);
    add(mul(shine, lit), [gray * 0.96, gray, gray * 1.08])
}

/// The part of the light of the sun that clouds over the part `cover` of the sky leave.
pub(super) fn left(cover: f64) -> f64 {
    // Few clouds seldom stand before it, a closed cover always does.
    let k = ((cover - 0.35) / 0.55).clamp(0.0, 1.0);
    1.0 - k * k * (3.0 - 2.0 * k)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "test code")]
mod tests {
    use super::*;

    #[test]
    fn more_clouds_cover_more_of_the_sky_and_take_the_sun_away() {
        let covered = |cover: f64| {
            let ways = (0..2000).map(|k| {
                let up = 0.15 + 0.85 * f64::from(k) / 2000.0;
                let turn = f64::from(k) * 2.399;
                let level = (1.0 - up * up).sqrt();
                thick([level * turn.cos(), level * turn.sin(), up], cover)
            });
            ways.filter(|t| *t > 0.5).count()
        };
        let all = [0.0, 0.3, 0.6, 1.0].map(covered);
        assert_eq!(all[0], 0);
        assert!(
            all[0] < all[1] && all[1] < all[2] && all[2] < all[3],
            "{all:?}"
        );
        assert!(all[1] < 900 && all[3] > 1700, "{all:?}");
        assert!(left(0.3) > 0.999 && left(1.0) < 0.001);
    }

    #[test]
    fn a_picture_of_the_sky_turns_its_sun_to_the_sun_and_gives_the_ground_one_light() {
        // Gray, with a bright spot a quarter of the way around and halfway up.
        let mut colors = vec![[0.2; 3]; 64 * 32];
        colors[8 * 64 + 16] = [90.0; 3];
        let sky = Backdrop::new([64, 32], colors).unwrap();
        let sun = [0.5, 0.5, 0.5_f64.sqrt()];
        let toward = |d: V| bright(sky.from(d, sun, 0.0));
        assert!(toward(sun) > 5.0 * toward([-0.5, -0.5, 0.5_f64.sqrt()]));
        assert!(toward([0.5, -0.5, 0.5_f64.sqrt()]) < 0.5 * toward(sun));
        // The light on level ground, added up over the sky.
        let mut sum = 0.0;
        for i in 0..200 {
            let up = (f64::from(i) + 0.5) / 200.0;
            let level = (1.0_f64 - up * up).sqrt();
            for k in 0..200 {
                let turn = TAU * f64::from(k) / 200.0;
                sum += toward([level * turn.cos(), level * turn.sin(), up]) * up;
            }
        }
        let light = sum * TAU / 40_000.0;
        assert!((light - 1.0).abs() < 0.1, "{light}");
        assert!(Backdrop::new([4, 4], vec![[1.0; 3]; 16]).is_err());
        assert!(Backdrop::new([4, 2], vec![[0.0; 3]; 8]).is_err());
    }
}
