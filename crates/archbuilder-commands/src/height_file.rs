//! Height files: the ground around a project from a grid of heights, an ESRI ASCII grid (`.asc`)
//! or a tile of heights whose name says its corner, such as `N41E028.hgt`.
//!
//! The heights become points around the origin of the project, thinned to what a terrain holds.

use std::path::Path;

use arc_base::{Error, Result};
use arc_doc::Snapshot;
use archbuilder_model::coordinates::Coordinates;
use archbuilder_model::geo::Locator;

use crate::error::codes;

type P = [f64; 2];

/// The extensions of the height files.
pub const EXTENSIONS: [&str; 2] = ["asc", "hgt"];
/// The largest height file, in bytes.
pub const MAX_BYTES: u64 = 64 * 1024 * 1024;
/// How far from the origin the ground is taken when the caller does not say, and at most, in
/// meters.
const RADIUS: f64 = 300.0;
const FARTHEST: f64 = 20_000.0;
/// The most points made of a file.
const POINTS: usize = 4_000;

/// The heights of a file, by rows from north to south.
#[derive(Debug)]
struct Heights {
    columns: usize,
    rows: usize,
    /// The most westerly and most northerly point.
    corner: P,
    step: P,
    degrees: bool,
    values: Vec<Option<f64>>,
}

/// Whether `path` is named as a height file.
#[must_use]
pub fn is_height_file(path: &Path) -> bool {
    let extension = path.extension().and_then(|e| e.to_str());
    extension.is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

fn unreadable() -> Error {
    Error::new(codes::HEIGHT_FILE)
}

/// The latitude and longitude of the south-west corner that the name of a tile says.
fn tile_corner(name: &str) -> Option<P> {
    let name = name.to_ascii_uppercase();
    let sign = |c: &str| match c {
        "N" | "E" => Some(1.0),
        "S" | "W" => Some(-1.0),
        _ => None,
    };
    let latitude: f64 = name.get(1..3)?.parse().ok()?;
    let longitude: f64 = name.get(4..7)?.parse().ok()?;
    Some([
        sign(name.get(3..4)?)? * longitude,
        sign(name.get(..1)?)? * latitude,
    ])
}

fn tile(name: &str, bytes: &[u8]) -> Option<Heights> {
    let [west, south] = tile_corner(name)?;
    let side = (bytes.len() / 2).isqrt();
    if side < 2 || side * side * 2 != bytes.len() {
        return None;
    }
    let values = bytes
        .chunks_exact(2)
        .map(|b| {
            let height = i16::from_be_bytes([*b.first()?, *b.get(1)?]);
            (height > -1_000).then(|| f64::from(height))
        })
        .collect();
    let step = 1.0 / f64::from(u32::try_from(side - 1).ok()?);
    Some(Heights {
        columns: side,
        rows: side,
        corner: [west, south + 1.0],
        step: [step; 2],
        degrees: true,
        values,
    })
}

fn grid(text: &str) -> Option<Heights> {
    let mut words = text.split_ascii_whitespace().peekable();
    let mut head = std::collections::BTreeMap::new();
    while let Some(key) = words.next_if(|w| w.starts_with(|c: char| c.is_ascii_alphabetic())) {
        let value: f64 = words.next()?.replace(',', ".").parse().ok()?;
        head.insert(key.to_ascii_lowercase(), value);
    }
    let get = |key: &str| head.get(key).copied().filter(|v| v.is_finite());
    let count = |key: &str| {
        let n = get(key).filter(|n| (2.0..=100_000.0).contains(n))?;
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "bounded right above"
        )]
        Some(n as usize)
    };
    let (columns, rows) = (count("ncols")?, count("nrows")?);
    let step = [
        get("cellsize").or_else(|| get("dx"))?,
        get("cellsize").or_else(|| get("dy"))?,
    ];
    if step.iter().any(|s| *s <= 0.0) {
        return None;
    }
    let first = |corner: &str, center: &str, step: f64| {
        get(center).or_else(|| get(corner).map(|v| v + step / 2.0))
    };
    let west = first("xllcorner", "xllcenter", step[0])?;
    let south = first("yllcorner", "yllcenter", step[1])?;
    let none = get("nodata_value").unwrap_or(-9999.0);
    let values: Vec<Option<f64>> = words
        .map(|w| {
            let height: Option<f64> = w.replace(',', ".").parse().ok();
            height.filter(|h| h.is_finite() && (h - none).abs() > 1.0e-6)
        })
        .collect();
    if values.len() != columns.checked_mul(rows)? {
        return None;
    }
    let north = south + step[1] * f64::from(u32::try_from(rows - 1).ok()?);
    Some(Heights {
        columns,
        rows,
        corner: [west, north],
        step,
        degrees: west.abs() <= 180.0 && north.abs() <= 90.0 && step[0] < 0.1,
        values,
    })
}

/// The points of the ground within `radius` of the origin of the project, from the height file
/// `bytes` named as `path`. `at` is the latitude and longitude of the survey point; without it the
/// coordinate system of the project or a linked map says where the project stands. Heights are
/// from the height of the survey point when the project has one, else from the ground at the origin.
///
/// # Errors
/// `ab.cmd.height_file` for a file that cannot be read, `ab.cmd.place_unknown` when nothing says
/// where the project stands, `ab.cmd.height_far` when the file has no height near it.
pub fn points(
    snapshot: &Snapshot,
    path: &Path,
    bytes: &[u8],
    at: Option<P>,
    radius: Option<f64>,
) -> Result<Vec<[f64; 3]>> {
    let is_tile = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("hgt"));
    let heights = if is_tile {
        let name = path.file_stem().and_then(|n| n.to_str());
        name.and_then(|n| tile(n, bytes))
    } else {
        std::str::from_utf8(bytes).ok().and_then(grid)
    };
    let heights = heights.ok_or_else(unreadable)?;
    let radius = radius.unwrap_or(RADIUS);
    if !(1.0..=FARTHEST).contains(&radius) {
        return Err(Error::new(codes::HEIGHT_FAR));
    }
    let project = Coordinates::of(snapshot);
    let place: Box<dyn Fn(P) -> Option<P>> = if heights.degrees {
        let locator = Locator::of(
            snapshot,
            at.map(|[latitude, longitude]| [longitude, latitude]),
        )
        .ok_or_else(|| Error::new(codes::PLACE_UNKNOWN))?;
        Box::new(move |p| Some(locator.internal_of(p)))
    } else {
        let map = project
            .map
            .ok_or_else(|| Error::new(codes::PLACE_UNKNOWN))?;
        let project = project.clone();
        Box::new(move |[e, n]| project.internal_of([e, n, map[2]]).map(|p| [p[0], p[1]]))
    };
    let mut near: Vec<(usize, usize, [f64; 3])> = Vec::new();
    for (row, line) in heights.values.chunks(heights.columns).enumerate() {
        let y = heights.corner[1] - heights.step[1] * f64::from(u32::try_from(row).unwrap_or(0));
        for (column, height) in line.iter().enumerate() {
            let x =
                heights.corner[0] + heights.step[0] * f64::from(u32::try_from(column).unwrap_or(0));
            if let (Some(height), Some(p)) = (height, place([x, y]))
                && p[0].abs() <= radius
                && p[1].abs() <= radius
            {
                near.push((row, column, [p[0], p[1], *height]));
            }
        }
    }
    let nearest = near
        .iter()
        .min_by(|a, b| a.2[0].hypot(a.2[1]).total_cmp(&b.2[0].hypot(b.2[1])));
    let ground = nearest.map(|n| n.2[2]);
    let ground = ground.ok_or_else(|| Error::new(codes::HEIGHT_FAR))?;
    let zero = project
        .map
        .filter(|m| m[2].abs() > f64::EPSILON)
        .map_or(ground, |m| m[2] - project.survey[2]);
    // Every so many rows and columns, so that a terrain can hold them.
    let stride = near.len().div_ceil(POINTS).max(1);
    let stride = (1..=stride).find(|s| s * s >= stride).unwrap_or(stride);
    let out: Vec<[f64; 3]> = near
        .iter()
        .filter(|(row, column, _)| row % stride == 0 && column % stride == 0)
        .map(|(_, _, [x, y, z])| [*x, *y, z - zero])
        .collect();
    if out.len() < 3 || heights.rows < 2 {
        return Err(Error::new(codes::HEIGHT_FAR));
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::*;

    #[test]
    fn a_tile_is_read_from_its_north_west_corner() {
        let bytes: Vec<u8> = [10_i16, 20, 30, -32768]
            .iter()
            .flat_map(|h| h.to_be_bytes())
            .collect();
        let read = tile("n41e028", &bytes).unwrap();
        assert_eq!(read.corner, [28.0, 42.0]);
        assert_eq!(read.values, [Some(10.0), Some(20.0), Some(30.0), None]);
        assert!(tile("hello", &bytes).is_none());
        assert_eq!(tile_corner("S03W071"), Some([-71.0, -3.0]));
    }

    #[test]
    fn a_grid_says_the_middles_of_its_cells() {
        let text = "ncols 3\nnrows 2\nxllcorner 500000\nyllcorner 4500000\ncellsize 10\n\
                    NODATA_value -9999\n1 2 3\n4 -9999 6\n";
        let read = grid(text).unwrap();
        assert_eq!(read.corner, [500_005.0, 4_500_015.0]);
        assert!(!read.degrees);
        assert_eq!(read.values.get(4), Some(&None));
        assert!(grid("ncols 3\nnrows 2\n1 2 3").is_none());
    }
}
