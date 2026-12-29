//! Regions of the site (`archbuilder.site_region`): lawns, pavings and roads as an outline with a
//! material laid on the terrain, and rows of parking stalls along a line. Also the setback of a
//! property line: the outline the building has to stay inside. All of it is derived on demand;
//! the records keep only what was drawn.

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot, Value};

use crate::landscape::Works;
use crate::road::Road;
use crate::spatial;
use crate::terrain::{Piece, Plane};
use crate::topo::{self, MAX_CORNERS, Pad};
use crate::transform::Xform;
use crate::types::{self, SITE_REGION, TERRAIN, property_line, site_region as field};

/// The range of the width and the depth of a parking stall, in meters.
pub const STALL_RANGE: (f64, f64) = (1.0, 30.0);
/// The range of the angle between a stall and its row, in radians.
pub const ANGLE_RANGE: (f64, f64) = (
    std::f64::consts::FRAC_PI_6,
    5.0 * std::f64::consts::FRAC_PI_6,
);
/// The free strip beside an accessible stall, in meters.
pub const AISLE: f64 = 1.2;
/// The most stalls of one row.
pub const MAX_STALLS: usize = 500;
/// The range of a setback, in meters.
pub const SETBACK_RANGE: (f64, f64) = (0.0, 500.0);

/// The stalls of a parking row.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stalls {
    /// The width of a stall, square to its sides.
    pub width: f64,
    /// The length of a stall along its sides.
    pub depth: f64,
    /// The angle between the row and the sides of the stalls, in radians.
    pub angle: f64,
    /// How many stalls from the start of the row are accessible: each has a marked free strip
    /// beside it.
    pub accessible: usize,
}

/// The authored data of a site region.
#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    /// The outline without a repeated end; the start and the end of the row for a parking row,
    /// whose stalls lie to the left of it.
    pub points: Vec<[f64; 2]>,
    /// The material's name; may be empty.
    pub material: String,
    /// The stalls, for a parking row.
    pub stalls: Option<Stalls>,
    /// The road along `points`, which are its axis then.
    pub road: Option<Road>,
    /// The places of a road with a height of their own: how far along the axis, and the height.
    pub heights: Vec<[f64; 2]>,
    /// The pavers and the watering.
    pub works: Works,
}

impl Region {
    /// The region of a record's values.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        let width = types::meters(values, field::STALL_WIDTH).unwrap_or(0.0);
        let stalls = (width > 0.0).then(|| Stalls {
            width,
            depth: types::meters(values, field::STALL_DEPTH).unwrap_or(width),
            angle: Some(crate::structural::radians(values, field::STALL_ANGLE))
                .filter(|a| (ANGLE_RANGE.0..=ANGLE_RANGE.1).contains(a))
                .unwrap_or(std::f64::consts::FRAC_PI_2),
            accessible: match values.get(field::ACCESSIBLE) {
                Some(Some(Value::I64(n))) => usize::try_from(*n).unwrap_or(0),
                _ => 0,
            },
        });
        Some(Self {
            points: topo::rows::<2>(values, field::POINTS, MAX_CORNERS)?,
            material: types::text(values, field::MATERIAL)
                .unwrap_or_default()
                .to_owned(),
            stalls,
            road: Road::from_values(values),
            heights: topo::rows::<2>(values, field::HEIGHTS, crate::road::MAX_HEIGHTS)
                .unwrap_or_default(),
            works: Works::from_values(values),
        })
    }

    /// The values of the record named `name`.
    #[must_use]
    pub fn values(&self, name: &str) -> Vec<Option<Value>> {
        let mut out = vec![None; field::PINNED + 1];
        out[field::NAME] = Some(Value::String(name.to_owned()));
        out[field::POINTS] = Some(topo::list(&self.points));
        out[field::MATERIAL] =
            (!self.material.is_empty()).then(|| Value::String(self.material.clone()));
        if let Some(s) = self.stalls {
            out[field::STALL_WIDTH] = Some(types::length(s.width));
            out[field::STALL_DEPTH] = Some(types::length(s.depth));
            out[field::STALL_ANGLE] = Some(types::angle(s.angle));
            out[field::ACCESSIBLE] =
                Some(Value::I64(i64::try_from(s.accessible).unwrap_or_default()));
        }
        if let Some(road) = self.road {
            road.write(&mut out);
        }
        if !self.heights.is_empty() {
            out.resize(field::HEIGHTS + 1, None);
            out[field::HEIGHTS] = Some(topo::list(&self.heights));
        }
        if self.works != Works::default()
            && let Ok(text) = serde_json::to_string(&self.works)
        {
            out.resize(field::WORKS + 1, None);
            out[field::WORKS] = Some(Value::String(text));
        }
        out
    }

    /// The region moved in plan by `xf`; a mirrored row keeps its stalls on their side.
    #[must_use]
    pub fn moved(&self, xf: &Xform) -> Self {
        let mut out = self.clone();
        out.points = self.points.iter().map(|p| xf.point(*p)).collect();
        if self.stalls.is_some()
            && let [a, b] = self.points[..]
        {
            // The left of the row before the move, seen after it.
            let left = xf.point([a[0] - (b[1] - a[1]), a[1] + (b[0] - a[0])]);
            let (p, q) = (xf.point(a), xf.point(b));
            let side = (q[0] - p[0]) * (left[1] - p[1]) - (q[1] - p[1]) * (left[0] - p[0]);
            if side < 0.0 {
                out.points.reverse();
            }
        }
        out
    }

    /// Whether the region can be drawn: an outline that encloses an area, or a row with room for
    /// a stall.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        if let Some(road) = &self.road {
            return self.points.len() > 1
                && road.is_valid()
                && pad(self.outline()).triangles().is_ok();
        }
        match self.stalls {
            Some(s) => {
                self.points.len() == 2
                    && s.width >= STALL_RANGE.0
                    && s.depth >= STALL_RANGE.0
                    && self.stall_count() > 0
            }
            None => pad(self.points.clone()).triangles().is_ok(),
        }
    }

    /// The row's start, its direction, the vector along the side of a stall, and the width of a
    /// plain stall and of the strip beside an accessible one, along the row.
    #[expect(clippy::type_complexity, reason = "read in three places of this file")]
    fn row(&self) -> Option<([f64; 2], [f64; 2], [f64; 2], f64, f64)> {
        let s = self.stalls?;
        let [a, b] = self.points[..] else {
            return None;
        };
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        if length <= 1.0e-9 {
            return None;
        }
        let u = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
        let (sin, cos) = s.angle.sin_cos();
        let side = [
            (u[0] * cos - u[1] * sin) * s.depth,
            (u[1] * cos + u[0] * sin) * s.depth,
        ];
        Some((a, u, side, s.width / sin, AISLE / sin))
    }

    /// Where the lines between the stalls stand along the row, from 0, with whether the strip
    /// after each is a stall (`true`) or the free strip of an accessible one.
    fn marks(&self) -> Vec<(f64, bool)> {
        let (Some((_, _, _, width, aisle)), Some(stalls)) = (self.row(), self.stalls) else {
            return Vec::new();
        };
        let length = topo::measure(&self.points).length + 1.0e-6;
        let mut out = Vec::new();
        let mut at = 0.0;
        for k in 0..MAX_STALLS {
            let free = if k < stalls.accessible { aisle } else { 0.0 };
            if at + width + free > length {
                break;
            }
            out.push((at, true));
            at += width;
            if free > 0.0 {
                out.push((at, false));
                at += free;
            }
        }
        if !out.is_empty() {
            // The line that ends the row.
            out.push((at, false));
        }
        out
    }

    /// How many stalls the row holds; 0 for a region.
    #[must_use]
    pub fn stall_count(&self) -> usize {
        self.marks().iter().filter(|m| m.1).count()
    }

    /// The outline in plan, without a repeated end.
    #[must_use]
    pub fn outline(&self) -> Vec<[f64; 2]> {
        if let Some(road) = &self.road {
            return road.outline(&self.points);
        }
        if self.stalls.is_none() {
            return self.points.clone();
        }
        let (Some((a, u, side, ..)), Some(&(end, _))) = (self.row(), self.marks().last()) else {
            return self.points.clone();
        };
        let b = [a[0] + u[0] * end, a[1] + u[1] * end];
        vec![
            a,
            b,
            [b[0] + side[0], b[1] + side[1]],
            [a[0] + side[0], a[1] + side[1]],
        ]
    }

    /// The painted lines of a parking row: the sides of the stalls and the hatching of the free
    /// strips, and the lines of the works of any region. The row itself and its far side stay open.
    #[must_use]
    pub fn paint(&self) -> Vec<[[f64; 2]; 2]> {
        let mut out = self.works.lines(&self.outline());
        let Some((a, u, side, ..)) = self.row() else {
            return out;
        };
        let at = |along: f64, deep: f64| {
            [
                a[0] + u[0] * along + side[0] * deep,
                a[1] + u[1] * along + side[1] * deep,
            ]
        };
        let marks = self.marks();
        out.extend(marks.iter().map(|&(t, _)| [at(t, 0.0), at(t, 1.0)]));
        for pair in marks.windows(2) {
            if let [(from, false), (to, _)] = pair {
                const STRIPES: u32 = 5;
                for k in 0..STRIPES {
                    let low = f64::from(k) / f64::from(STRIPES);
                    out.push([at(*from, low), at(*to, low + 1.0 / f64::from(STRIPES))]);
                }
            }
        }
        out
    }

    /// The area in plan.
    #[must_use]
    pub fn area(&self) -> f64 {
        topo::area(&self.outline()).abs()
    }
}

fn pad(boundary: Vec<[f64; 2]>) -> Pad {
    Pad::flat(boundary, 0.0)
}

/// The surfaces of the terrains with their pads.
#[must_use]
pub fn ground(snapshot: &Snapshot) -> Vec<Piece> {
    spatial::objects(snapshot, TERRAIN)
        .iter()
        .filter_map(|t| topo::graded(snapshot, t).ok())
        .flat_map(|g| g.pieces)
        .collect()
}

/// The polygon `outline` laid on `ground`; level at 0 where there is no ground at all.
#[must_use]
pub fn laid(ground: &[Piece], outline: &[[f64; 2]]) -> Vec<Piece> {
    let triangles = pad(outline.to_vec()).triangles().unwrap_or_default();
    if ground.is_empty() {
        return triangles
            .into_iter()
            .map(|points| Piece {
                points,
                plane: Plane::level(0.0),
                upper: None,
            })
            .collect();
    }
    let bounds = |points: &[[f64; 2]]| {
        points.iter().fold(
            [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            |b, p| {
                [
                    b[0].min(p[0]),
                    b[1].min(p[1]),
                    b[2].max(p[0]),
                    b[3].max(p[1]),
                ]
            },
        )
    };
    let whole = bounds(outline);
    let near: Vec<&Piece> = ground
        .iter()
        .filter(|g| {
            let b = bounds(&g.points);
            b[0] <= whole[2] && b[2] >= whole[0] && b[1] <= whole[3] && b[3] >= whole[1]
        })
        .collect();
    triangles
        .iter()
        .flat_map(|t| {
            near.iter().filter_map(move |g| {
                let points = crate::terrain::clip_convex(&g.points, t);
                (points.len() > 2 && topo::area(&points) > 1.0e-6).then_some(Piece {
                    points,
                    plane: g.plane,
                    upper: None,
                })
            })
        })
        .collect()
}

/// The height of `ground` at `p`; 0 where there is none.
#[must_use]
pub fn height(ground: &[Piece], p: [f64; 2]) -> f64 {
    ground
        .iter()
        .find(|g| topo::contains(&g.points, p))
        .map_or(0.0, |g| g.plane.z(p))
}

/// The setback distances written in `text`, one per side in the order the sides were drawn; the
/// last one counts for the sides after it. Sides are parted by semicolons or spaces, and a comma
/// is a decimal separator. `None` when a part is not a distance.
#[must_use]
pub fn setbacks(text: &str) -> Option<Vec<f64>> {
    text.split(|c: char| c == ';' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .map(|s| {
            s.replace(',', ".")
                .parse::<f64>()
                .ok()
                .filter(|v| (SETBACK_RANGE.0..=SETBACK_RANGE.1).contains(v))
        })
        .collect()
}

/// The outline inside the closed line `points`, each side moved in by its distance; `None` when
/// nothing is left.
#[must_use]
pub fn inset(points: &[[f64; 2]], distances: &[f64]) -> Option<Vec<[f64; 2]>> {
    let last = *distances.last()?;
    let sign = topo::area(points).signum();
    let n = points.len();
    // Each side as a point of the moved line and its direction.
    let sides: Vec<([f64; 2], [f64; 2])> = (0..n)
        .filter_map(|k| {
            let (a, b) = (points.get(k)?, points.get((k + 1) % n)?);
            let length = (b[0] - a[0]).hypot(b[1] - a[1]);
            let d = distances.get(k).copied().unwrap_or(last) * sign;
            (length > 1.0e-6).then(|| {
                let u = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
                ([a[0] - u[1] * d, a[1] + u[0] * d], u)
            })
        })
        .collect();
    let m = sides.len();
    let mut out = Vec::with_capacity(m);
    for k in 0..m {
        let ((p, u), (q, v)) = (sides.get((k + m - 1) % m)?, sides.get(k)?);
        let den = u[0] * v[1] - u[1] * v[0];
        if den.abs() < 1.0e-6 {
            // Two sides on one line: the step between their distances.
            let along = (q[0] - p[0]) * u[0] + (q[1] - p[1]) * u[1];
            out.push([p[0] + u[0] * along, p[1] + u[1] * along]);
            out.push(*q);
            continue;
        }
        let t = ((q[0] - p[0]) * v[1] - (q[1] - p[1]) * v[0]) / den;
        out.push([p[0] + u[0] * t, p[1] + u[1] * t]);
    }
    let area = topo::area(&out) * sign;
    // A side that turned round lost its place between its neighbors.
    let kept = out.len() != m
        || (0..m).all(|k| {
            let (Some(a), Some(b), Some((_, u))) = (out.get(k), out.get((k + 1) % m), sides.get(k))
            else {
                return false;
            };
            (b[0] - a[0]) * u[0] + (b[1] - a[1]) * u[1] >= -1.0e-9
        });
    (area > 0.1 && kept).then_some(out)
}

/// The outline a building on the parcel of the property line `values` has to stay inside; `None`
/// without a setback or while the line does not close.
#[must_use]
pub fn setback_outline(values: &[Option<Value>]) -> Option<Vec<[f64; 2]>> {
    let distances = setbacks(types::text(values, property_line::SETBACK)?)?;
    inset(&parcel(values)?, &distances)
}

/// The corners of a property line that closes, without the repeated end.
#[must_use]
pub fn parcel(values: &[Option<Value>]) -> Option<Vec<[f64; 2]>> {
    let mut points = topo::line_points(values)?;
    topo::measure(&points).area?;
    points.pop();
    Some(points)
}

/// The walls of the building that stand on the parcel `line` and reach over its setback.
///
/// A wall lower than a storey (a garden wall) may stand anywhere.
#[must_use]
pub fn over_setback(snapshot: &Snapshot, line: &Object) -> Vec<ObjectId> {
    const LOW: f64 = 2.2;
    let (Some(parcel), Some(inside)) = (parcel(&line.values), setback_outline(&line.values)) else {
        return Vec::new();
    };
    spatial::objects(snapshot, types::WALL)
        .iter()
        .filter(|o| {
            let Some(w) = crate::wall::Wall::of(snapshot, o) else {
                return false;
            };
            let length = w.length();
            // The ends are left out by a hair, so a wall right on the setback is inside.
            w.height > LOW
                && [0.01, 0.5, 0.99].iter().any(|t| {
                    let p = w.point_at(length * t);
                    topo::contains(&parcel, p) && far_outside(&inside, p, w.thickness / 2.0)
                })
        })
        .map(|o| o.id)
        .collect()
}

/// Whether a disc of radius `r` around `p` reaches out of the polygon by more than a centimeter.
fn far_outside(polygon: &[[f64; 2]], p: [f64; 2], r: f64) -> bool {
    let n = polygon.len();
    let nearest = (0..n)
        .filter_map(|k| Some((polygon.get(k)?, polygon.get((k + 1) % n)?)))
        .map(|(a, b)| crate::pick::segment_distance(*a, *b, p))
        .fold(f64::INFINITY, f64::min);
    if topo::contains(polygon, p) {
        nearest < r - 0.01
    } else {
        nearest > 0.01 - r
    }
}

/// The regions of the document.
#[must_use]
pub fn regions(snapshot: &Snapshot) -> Vec<(ObjectId, Region)> {
    spatial::objects(snapshot, SITE_REGION)
        .iter()
        .filter_map(|o| Region::from_values(&o.values).map(|r| (o.id, r)))
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]
    use super::*;

    #[test]
    fn sides_move_in_by_their_own_distance() {
        let lot = [[0.0, 0.0], [20.0, 0.0], [20.0, 30.0], [0.0, 30.0]];
        let inside = inset(&lot, &setbacks("5; 3").unwrap()).unwrap();
        assert!((topo::area(&inside) - 14.0 * 22.0).abs() < 1.0e-9);
        // The same lot drawn the other way round.
        let other: Vec<_> = lot.iter().rev().copied().collect();
        assert!(topo::area(&inset(&other, &[3.0]).unwrap()) < 0.0);
        assert!(inset(&lot, &[10.5]).is_none());
        assert_eq!(setbacks("3,5 2"), Some(vec![3.5, 2.0]));
        assert_eq!(setbacks("3 m"), None);
    }

    #[test]
    fn a_row_holds_the_stalls_that_fit() {
        let mut row = Region {
            points: vec![[0.0, 0.0], [20.0, 0.0]],
            material: String::new(),
            road: None,
            heights: Vec::new(),
            works: crate::landscape::Works::default(),
            stalls: Some(Stalls {
                width: 2.5,
                depth: 5.0,
                angle: std::f64::consts::FRAC_PI_2,
                accessible: 0,
            }),
        };
        assert_eq!(row.stall_count(), 8);
        assert!((row.area() - 100.0).abs() < 1.0e-6);
        if let Some(s) = &mut row.stalls {
            s.accessible = 2;
        }
        // Two free strips of 1.2 m take the place of one stall.
        assert_eq!(row.stall_count(), 7);
        if let Some(s) = &mut row.stalls {
            (s.accessible, s.angle) = (0, std::f64::consts::FRAC_PI_4);
        }
        assert_eq!(row.stall_count(), 5);
    }
}
