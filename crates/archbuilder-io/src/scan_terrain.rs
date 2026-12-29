//! `archbuilder.terrain.from_scan`: a terrain from the points of a linked scan. The plan is laid
//! out in square cells and the lowest point of each stands for it; what rises from its
//! surroundings more steeply than ground does — buildings, trees, cars — is left out, so the
//! terrain runs through under it.

use std::path::Path;

use arc_base::math::Point3;
use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry};
use archbuilder_commands::site::add_terrain;
use archbuilder_model::link::{is_scan, placement, scan_shift};
use archbuilder_model::spatial;
use archbuilder_model::topo::{self, MAX_POINTS, Terrain};
use archbuilder_model::types::{LINK, link as field, text};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::cloud;
use crate::error::codes;

/// The identifier of the command.
pub const FROM_SCAN: &str = "archbuilder.terrain.from_scan";

/// The range of the size of a cell, in meters.
const CELL_RANGE: (f64, f64) = (0.1, 1000.0);
/// The smallest cell of a scan without a size given, in meters.
const LEAST_CELL: f64 = 0.5;
/// The most cells looked at, those without points included.
const MAX_CELLS: usize = 250_000;
/// How far over its surroundings the ground may stand, in meters, and how much more per meter of
/// distance.
const RISE: (f64, f64) = (0.3, 0.35);
/// Half of the widest thing that is taken off the ground, in meters.
const WIDEST: f64 = 25.0;

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Parameters of `archbuilder.terrain.from_scan`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FromScan {
    /// The linked scan; the selected one, or the only one, when absent.
    #[serde(default)]
    pub link: Option<IdParam>,
    /// Where its file is now; the place the link names when absent.
    #[serde(default)]
    #[schemars(length(max = 4096))]
    pub path: Option<String>,
    /// The name of the terrain.
    #[serde(default)]
    pub name: Option<String>,
    /// The distance between two points of the terrain in meters; as small as the terrain can hold
    /// when absent, but not under half a meter.
    #[serde(default)]
    pub spacing: Option<f64>,
    /// Whether what stands on the ground is kept too, as part of the surface.
    #[serde(default)]
    pub everything: bool,
}

/// What the command returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Surveyed {
    /// The new terrain.
    pub element: IdParam,
    /// Its points.
    pub points: usize,
    /// The distance between them in meters.
    pub spacing: f64,
    /// The cells left out because something stands on them.
    pub left_out: usize,
}

/// The lowest point of each cell of a plan.
struct Grid {
    columns: usize,
    rows: usize,
    cell: f64,
    lowest: Vec<Option<[f64; 3]>>,
}

impl Grid {
    /// Lays `points` out in cells of the size `cell`; `None` when there are too many of them.
    fn new(points: &[[f64; 3]], cell: f64) -> Option<Self> {
        let (low, high) = bounds(points);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a cast of a float saturates, and the product is checked"
        )]
        let at = |v: f64, k: usize| ((v - low[k]) / cell).floor().max(0.0) as usize;
        let (columns, rows) = (at(high[0], 0) + 1, at(high[1], 1) + 1);
        let count = columns.checked_mul(rows).filter(|n| *n <= MAX_CELLS)?;
        let mut lowest: Vec<Option<[f64; 3]>> = vec![None; count];
        for p in points {
            if let Some(slot) = lowest.get_mut(at(p[1], 1) * columns + at(p[0], 0))
                && slot.is_none_or(|old| p[2] < old[2])
            {
                *slot = Some(*p);
            }
        }
        Some(Self {
            columns,
            rows,
            cell,
            lowest,
        })
    }

    fn filled(&self) -> usize {
        self.lowest.iter().flatten().count()
    }

    /// For each cell the least (`sign` 1) or the greatest (-1) of `z` in the square of `reach`
    /// cells around it.
    fn around(&self, z: &[f64], reach: usize, sign: f64) -> Vec<f64> {
        let line = |from: &[f64], step: usize, count: usize, start: usize| -> Vec<f64> {
            (0..count)
                .map(|k| {
                    (k.saturating_sub(reach)..(k + reach + 1).min(count))
                        .filter_map(|j| from.get(start + j * step))
                        .fold(f64::INFINITY, |m, v| m.min(v * sign))
                        * sign
                })
                .collect()
        };
        let across: Vec<f64> = (0..self.rows)
            .flat_map(|r| line(z, 1, self.columns, r * self.columns))
            .collect();
        let mut out = vec![0.0; z.len()];
        for c in 0..self.columns {
            for (r, v) in line(&across, self.columns, self.rows, c)
                .into_iter()
                .enumerate()
            {
                if let Some(slot) = out.get_mut(r * self.columns + c) {
                    *slot = v;
                }
            }
        }
        out
    }

    /// Takes away the cells whose point does not lie on the ground; returns how many.
    fn clear(&mut self) -> usize {
        let before = self.filled();
        self.clear_pits();
        // An empty cell neither lowers nor raises what is around it.
        let mut reach = 1;
        loop {
            #[allow(clippy::cast_precision_loss, reason = "a small count")]
            let far = reach as f64 * self.cell;
            let z = |empty: f64| -> Vec<f64> {
                self.lowest
                    .iter()
                    .map(|p| p.map_or(empty, |p| p[2]))
                    .collect()
            };
            let eroded: Vec<f64> = self
                .around(&z(f64::INFINITY), reach, 1.0)
                .into_iter()
                .map(|v| if v.is_finite() { v } else { f64::NEG_INFINITY })
                .collect();
            let opened = self.around(&eroded, reach, -1.0);
            let most = RISE.0 + RISE.1 * far;
            for (slot, under) in self.lowest.iter_mut().zip(opened) {
                if slot.is_some_and(|p| under.is_finite() && p[2] - under > most) {
                    *slot = None;
                }
            }
            if far >= WIDEST || reach >= self.columns.max(self.rows) {
                break;
            }
            reach *= 2;
        }
        before - self.filled()
    }

    /// Takes away single points far under all those around them, which are errors of the scanner.
    fn clear_pits(&mut self) {
        let (columns, rows, cell) = (self.columns, self.rows, self.cell);
        let z = |k: usize| self.lowest.get(k).copied().flatten().map(|p| p[2]);
        let gone: Vec<usize> = (0..self.lowest.len())
            .filter(|&k| {
                let Some(own) = z(k) else { return false };
                let (r, c) = (k / columns, k % columns);
                let mut near = (r.saturating_sub(1)..(r + 2).min(rows))
                    .flat_map(|i| {
                        (c.saturating_sub(1)..(c + 2).min(columns)).map(move |j| i * columns + j)
                    })
                    .filter(|j| *j != k)
                    .filter_map(z)
                    .peekable();
                near.peek().is_some() && near.all(|v| v - own > 1.0 + cell)
            })
            .collect();
        for k in gone {
            if let Some(slot) = self.lowest.get_mut(k) {
                *slot = None;
            }
        }
    }
}

fn bounds(points: &[[f64; 3]]) -> ([f64; 2], [f64; 2]) {
    points.iter().fold(
        ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
        |(lo, hi), p| {
            (
                [lo[0].min(p[0]), lo[1].min(p[1])],
                [hi[0].max(p[0]), hi[1].max(p[1])],
            )
        },
    )
}

/// The ground under `points` as at most [`MAX_POINTS`] of them: with the size of the cells and how
/// many were left out. `spacing` is the size asked for.
fn ground(
    points: &[[f64; 3]],
    spacing: Option<f64>,
    everything: bool,
) -> Option<(Vec<[f64; 3]>, f64, usize)> {
    let (low, high) = bounds(points);
    #[allow(clippy::cast_precision_loss, reason = "a small count")]
    let most = MAX_POINTS as f64;
    let area = (high[0] - low[0]) * (high[1] - low[1]);
    let mut cell = spacing
        .unwrap_or_else(|| (area / most).sqrt().max(LEAST_CELL))
        .clamp(CELL_RANGE.0, CELL_RANGE.1);
    loop {
        if let Some(mut grid) = Grid::new(points, cell) {
            let left = if everything { 0 } else { grid.clear() };
            if grid.filled() <= MAX_POINTS {
                return Some((grid.lowest.into_iter().flatten().collect(), cell, left));
            }
        }
        // Too fine for one terrain.
        cell *= 1.2;
        if cell > CELL_RANGE.1 * 10.0 {
            return None;
        }
    }
}

/// The points of the linked scan `link` in project coordinates, read from its file: the selected
/// one, or the only one, when absent; `path` when the file is not where the link names it.
pub(crate) fn points_of(
    ctx: &mut Context<'_>,
    link: Option<IdParam>,
    path: Option<String>,
) -> Result<Vec<[f64; 3]>> {
    let mut scans = spatial::objects(ctx.snapshot(), LINK);
    scans.retain(|o| is_scan(&o.values));
    let wanted = link.map(|id| id.0).or_else(|| {
        let selected = |id: &&ObjectId| scans.iter().any(|o| o.id == **id);
        ctx.selection().iter().find(selected).copied()
    });
    let link = match wanted {
        Some(id) => scans.into_iter().find(|o| o.id == id),
        None => scans.pop().filter(|_| scans.is_empty()),
    }
    .ok_or_else(|| Error::new(codes::LINK_NONE))?;
    let (Some(path), Some(shift)) = (
        path.or_else(|| text(&link.values, field::PATH).map(str::to_owned)),
        scan_shift(&link.values),
    ) else {
        return Err(Error::new(codes::SCAN_UNREADABLE));
    };
    let path = Path::new(&path);
    let extension = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut check = || ctx.checkpoint();
    let cloud = cloud::read(
        ctx.open_read(path)?,
        &extension,
        Some(shift),
        cloud::MAX_POINTS,
        &mut check,
    )?;
    let place = placement(&link.values);
    Ok(cloud
        .points
        .iter()
        .map(|p| {
            let [x, y, z] = p.map(f64::from);
            let p = place.transform_point(&Point3::new(x, y, z));
            [p.x, p.y, p.z]
        })
        .collect())
}

fn from_scan(ctx: &mut Context<'_>, p: FromScan) -> Result<Surveyed> {
    if p.spacing
        .is_some_and(|s| !(CELL_RANGE.0..=CELL_RANGE.1).contains(&s))
    {
        return Err(
            Error::new(archbuilder_commands::error::codes::VALUE_INVALID)
                .with_arg("field", "spacing"),
        );
    }
    let points = points_of(ctx, p.link, p.path)?;
    let (points, spacing, left_out) =
        ground(&points, p.spacing, p.everything).ok_or_else(|| Error::new(codes::SCAN_EMPTY))?;
    let count = points.len();
    let terrain = Terrain {
        points,
        depth: topo::DEFAULT_DEPTH,
        interval: topo::DEFAULT_INTERVAL,
        material: String::new(),
    };
    Ok(Surveyed {
        element: IdParam(add_terrain(ctx, p.name, &terrain)?),
        points: count,
        spacing,
        left_out,
    })
}

/// Registers the command.
///
/// # Errors
/// `cmd.duplicate` when it is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            FROM_SCAN,
            Msg {
                message_id: "ab-io-command-terrain-scan-label",
            }
            .message_id,
            Msg {
                message_id: "ab-io-command-terrain-scan-description",
            }
            .message_id,
            from_scan,
        )
        .with_permissions([Permission::Read, Permission::Edit, Permission::FileRead]),
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]
    use super::*;

    #[test]
    fn a_house_and_a_tree_are_taken_off_a_slope() {
        // 60 x 40 m rising 10 % along x, a house 10 x 8 m and 6 m high, a tree, and one point an
        // error put 20 m under the ground.
        let slope = |x: f64| 0.1 * x;
        let mut points = Vec::new();
        for i in 0..240 {
            for j in 0..160 {
                let (x, y) = (f64::from(i) * 0.25, f64::from(j) * 0.25);
                let house = (20.0..30.0).contains(&x) && (15.0..23.0).contains(&y);
                let tree = (x - 45.0).hypot(y - 10.0) < 2.0;
                let z = if house {
                    8.0
                } else if tree {
                    slope(x) + 4.0
                } else {
                    slope(x)
                };
                points.push([x, y, z]);
            }
        }
        points.push([10.1, 30.1, -20.0]);
        let (ground_points, cell, left) = ground(&points, Some(1.0), false).unwrap();
        assert!((cell - 1.0).abs() < 1.0e-9);
        assert!(left > 80, "{left}");
        assert!(
            ground_points
                .iter()
                .all(|p| (p[2] - slope(p[0])).abs() < 0.2),
        );
        let (all, ..) = ground(&points, Some(1.0), true).unwrap();
        assert!(all.iter().any(|p| (p[2] - 8.0).abs() < 1.0e-9));
        // A spacing too fine for one terrain grows until it fits.
        let (many, cell, _) = ground(&points, Some(0.1), false).unwrap();
        assert!(
            many.len() <= MAX_POINTS && cell > 0.5,
            "{} {cell}",
            many.len()
        );
    }
}
