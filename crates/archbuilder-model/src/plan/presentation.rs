//! What makes a section or an elevation a drawing to show: the shadows the sun throws on the
//! faces it sees, far lines that fade, and a heavy line around what stands free.
//!
//! The nearest surface is sampled in a grid of cells of a centimeter and more, and so is what the
//! sun sees; the shadows are the outlines of the cells between the two, straightened. A shadow is
//! therefore off by up to a cell, a fraction of a line's width on paper at the usual scales.
//!
//! shortcut: glass throws a shadow like a wall, and what lies before the cut throws none.

use arc_base::math::{Point2, Point3, Vector3};
use arc_base::{Color, ObjectId, Tolerance};
use arc_doc::ColorValue;
use arc_draft::appearance::{Source, Sourced};
use arc_draft::display::{Primitive, Shape};
use arc_geom::{Curve2, Loop2, Region, RegionPart, Segment2};
use arc_view::{PrimitiveKind, ViewDef, ViewResult, VisibilityClass};

use super::curve;
use crate::occluded::{Nearest, index};
use crate::view_look::{Drawn, Fade};

/// The most cells of a grid and the smallest side of one, in meters.
const CELLS: f64 = 2.0e6;
const FINEST: f64 = 0.01;
/// How far a surface lies before another to throw a shadow on it, in meters.
const BEFORE: f64 = 0.01;
/// The smallest shadow on paper, in square millimeters, and the most outlines.
const SPECK: f64 = 0.4;
const OUTLINES: usize = 4_000;
/// How much farther the surface beside an edge lies for the edge to stand free, in meters.
const FREE: f64 = 1.0;
/// The weight of the line around a part of the building before another, of that around the whole.
const PART: f64 = 0.6;
/// The color of a shadow and its opacity at full strength: the tint of the shadows of a plan.
const SHADE: Color = Color::new(0.2, 0.22, 0.3, 0.5);

type P2 = [f64; 2];
type Triangle = [Point3; 3];

/// The surfaces a drawing sees, in view coordinates, sampled.
pub(super) struct Surfaces {
    triangles: Vec<Triangle>,
    grid: Nearest,
}

/// `triangle` below the height `cut`: none, one or two triangles.
fn below(triangle: &Triangle, cut: f64) -> impl Iterator<Item = Triangle> + use<> {
    let mut kept: Vec<Point3> = Vec::with_capacity(4);
    for (a, b) in [
        (triangle[0], triangle[1]),
        (triangle[1], triangle[2]),
        (triangle[2], triangle[0]),
    ] {
        if a.z <= cut {
            kept.push(a);
        }
        if (a.z <= cut) != (b.z <= cut) {
            kept.push(a + (b - a) * ((cut - a.z) / (b.z - a.z)));
        }
    }
    let at = move |k: usize| kept.get(k).copied();
    (1..3).filter_map(move |k| Some([at(0)?, at(k)?, at(k + 1)?]))
}

/// The upward normal of `triangle`, not of unit length.
fn normal([a, b, c]: &Triangle) -> Vector3 {
    (b - a).cross(&(c - a))
}

impl Surfaces {
    /// The surfaces of `triangles` that `def` sees; `None` when there are none.
    pub(super) fn of<'a>(
        triangles: impl Iterator<Item = &'a Triangle>,
        def: &ViewDef,
    ) -> Option<Self> {
        let triangles: Vec<Triangle> = triangles
            .flat_map(|t| below(t, def.range.cut))
            .filter(|t| t.iter().any(|p| p.z >= def.range.bottom))
            .collect();
        let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in triangles.iter().flatten() {
            low = [low[0].min(p.x), low[1].min(p.y)];
            high = [high[0].max(p.x), high[1].max(p.y)];
        }
        if let Some(crop) = &def.crop {
            let b = crop.parts().first()?.outer().bounding_box();
            low = [low[0].max(b.min().x), low[1].max(b.min().y)];
            high = [high[0].min(b.max().x), high[1].min(b.max().y)];
        }
        let mut grid = Nearest::over(low, high, CELLS, FINEST)?;
        for (k, t) in (0..).zip(&triangles) {
            grid.add(t, k);
        }
        Some(Self { triangles, grid })
    }

    fn triangle(&self, k: u32) -> Option<&Triangle> {
        self.triangles.get(usize::try_from(k).ok()?)
    }

    /// The nearest and the farthest surface.
    fn range(&self) -> (f64, f64) {
        self.grid
            .depth
            .iter()
            .filter(|z| z.is_finite())
            .fold((f64::NEG_INFINITY, f64::INFINITY), |(near, far), z| {
                (near.max(*z), far.min(*z))
            })
    }

    /// Which cells lie in shade for light from `toward`, in view coordinates.
    fn shade(&self, toward: Vector3) -> Option<Vec<bool>> {
        // The view from the sun: `toward` points at it like the z axis of the view at the viewer.
        let across = if toward.x.abs() < 0.9 {
            Vector3::x()
        } else {
            Vector3::y()
        };
        let u = toward.cross(&across).normalize();
        let v = toward.cross(&u);
        let seen =
            |p: Point3| Point3::new(p.coords.dot(&u), p.coords.dot(&v), p.coords.dot(&toward));
        let (near, far) = self.range();
        let g = &self.grid;
        let (wide, high) = g.size();
        let (mut low, mut top) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for x in [g.x, g.x + wide] {
            for y in [g.y, g.y + high] {
                for z in [near, far] {
                    let p = seen(Point3::new(x, y, z));
                    low = [low[0].min(p.x), low[1].min(p.y)];
                    top = [top[0].max(p.x), top[1].max(p.y)];
                }
            }
        }
        let lit: Vec<Triangle> = self.triangles.iter().map(|t| t.map(seen)).collect();
        let mut map = Nearest::over(low, top, CELLS, FINEST)?;
        for (k, t) in (0..).zip(&lit) {
            map.add(t, k);
        }
        let shaded = |cell: usize| {
            let Some((at, k)) = g.at(cell) else {
                return false;
            };
            let Some(n) = self.triangle(k).map(normal) else {
                return false;
            };
            // The inside of a cut body lies under its section.
            if n.z <= 0.0 {
                return false;
            }
            if n.dot(&toward) <= 1.0e-9 {
                return true;
            }
            let p = seen(at);
            let Some(hit) = map.cell(p.x, p.y).and_then(|c| map.at(c)) else {
                return false;
            };
            let Some(t) = lit.get(usize::try_from(hit.1).unwrap_or(usize::MAX)) else {
                return false;
            };
            // Where the sun's own ray meets the surface, not the middle of the cell it falls in.
            let n = normal(t);
            let z = t[0].z - (n.x * (p.x - t[0].x) + n.y * (p.y - t[0].y)) / n.z;
            let (lowest, highest) = t.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, p| {
                (a.0.min(p.z), a.1.max(p.z))
            });
            z.clamp(lowest, highest) > p.z + BEFORE
        };
        let rough: Vec<bool> = (0..g.depth.len()).map(shaded).collect();
        // A row of single cells along an edge is no shadow: each cell follows most of the nine
        // around it.
        let columns = g.columns;
        let at = |cell: Option<usize>| cell.and_then(|c| rough.get(c)).is_some_and(|v| *v);
        Some(
            (0..rough.len())
                .map(|cell| {
                    if !g.depth.get(cell).is_some_and(|z| z.is_finite()) {
                        return false;
                    }
                    let column = cell % columns;
                    let row = |c: Option<usize>| {
                        usize::from(at(c))
                            + usize::from(column > 0 && at(c.and_then(|c| c.checked_sub(1))))
                            + usize::from(column + 1 < columns && at(c.map(|c| c + 1)))
                    };
                    let around = row(cell.checked_sub(columns))
                        + row(Some(cell))
                        + row(Some(cell + columns));
                    // At the edge of the grid the missing cells follow the cell itself.
                    let whole = column > 0
                        && column + 1 < columns
                        && cell >= columns
                        && cell + columns < rough.len();
                    if whole { around >= 5 } else { at(Some(cell)) }
                })
                .collect(),
        )
    }
}

/// The outlines of the cells that are `on` in a grid of `columns`, by the corners of the cells:
/// counterclockwise around them, clockwise around the holes in them.
#[expect(clippy::cast_precision_loss, reason = "the number of a cell is small")]
fn outlines(on: &[bool], columns: usize) -> Vec<Vec<P2>> {
    let rows = on.len() / columns.max(1);
    let is = |x: i64, y: i64| {
        let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
            return false;
        };
        x < columns && on.get(y * columns + x).is_some_and(|v| *v)
    };
    // The step out of a corner with the cell at its left: east, north, west, south.
    const WAYS: [(i64, i64); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
    let edge = |x: i64, y: i64, way: usize| {
        let (left, right) = match way {
            0 => ((x, y), (x, y - 1)),
            1 => ((x - 1, y), (x, y)),
            2 => ((x - 1, y - 1), (x - 1, y)),
            _ => ((x, y - 1), (x - 1, y - 1)),
        };
        is(left.0, left.1) && !is(right.0, right.1)
    };
    let mut out = Vec::new();
    // Every outline has an edge that runs east.
    let mut walked = vec![false; on.len() + columns];
    let slot = |x: i64, y: i64| Some(usize::try_from(y).ok()? * columns + usize::try_from(x).ok()?);
    for row in 0..=rows {
        for column in 0..columns {
            let (Ok(x0), Ok(y0)) = (i64::try_from(column), i64::try_from(row)) else {
                continue;
            };
            let free = slot(x0, y0)
                .and_then(|s| walked.get(s))
                .is_some_and(|w| !*w);
            if !free || !edge(x0, y0, 0) {
                continue;
            }
            let (mut x, mut y, mut way) = (x0, y0, 0);
            let mut ring: Vec<P2> = Vec::new();
            // It cannot be longer than all edges of all cells.
            for _ in 0..on.len().saturating_mul(4) + 4 {
                if way == 0
                    && let Some(w) = slot(x, y).and_then(|s| walked.get_mut(s))
                {
                    *w = true;
                }
                (x, y) = (x + WAYS[way].0, y + WAYS[way].1);
                // Around a corner where two cells touch the outline stays at its own cell.
                let Some(next) = [1, 0, 3]
                    .iter()
                    .map(|t| (way + t) % 4)
                    .find(|w| edge(x, y, *w))
                else {
                    break;
                };
                if next != way {
                    ring.push([x as f64, y as f64]);
                }
                way = next;
                if (x, y, way) == (x0, y0, 0) {
                    break;
                }
            }
            if ring.len() >= 4 {
                out.push(ring);
            }
        }
    }
    out
}

/// Twice the area in `ring`, positive counterclockwise.
fn double_area(ring: &[P2]) -> f64 {
    let next = ring.iter().cycle().skip(1);
    ring.iter()
        .zip(next)
        .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
        .sum()
}

/// `ring` with the corners that lie within `within` of the line past them left out.
pub(crate) fn straightened(ring: &[P2], within: f64) -> Vec<P2> {
    let Some(first) = ring.first() else {
        return Vec::new();
    };
    let mut path = ring.to_vec();
    path.push(*first);
    let last = path.len() - 1;
    let from = |a: P2, b: P2| (a[0] - b[0]).hypot(a[1] - b[1]);
    let far = (0..last)
        .max_by(|a, b| {
            let d = |k: &usize| path.get(*k).map_or(0.0, |p| from(*p, *first));
            d(a).total_cmp(&d(b))
        })
        .unwrap_or(0);
    let mut keep = vec![false; path.len()];
    for k in [0, far, last] {
        if let Some(k) = keep.get_mut(k) {
            *k = true;
        }
    }
    let mut spans = vec![(0, far), (far, last)];
    while let Some((s, e)) = spans.pop() {
        let (Some(a), Some(b)) = (path.get(s).copied(), path.get(e).copied()) else {
            continue;
        };
        let worst = (s + 1..e)
            .filter_map(|k| Some((k, crate::linework::distance(a, b, *path.get(k)?))))
            .max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((k, d)) = worst
            && d > within
        {
            if let Some(k) = keep.get_mut(k) {
                *k = true;
            }
            spans.extend([(s, k), (k, e)]);
        }
    }
    let kept = path.iter().zip(&keep).take(last);
    kept.filter(|(_, k)| **k).map(|(p, _)| *p).collect()
}

/// Whether `p` lies in `ring`.
fn within(ring: &[P2], p: P2) -> bool {
    let next = ring.iter().cycle().skip(1);
    ring.iter().zip(next).fold(false, |inside, (a, b)| {
        let crosses = (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
        inside != crosses
    })
}

/// The region of the cells that are `on`, for a drawing at one to `scale`.
fn region(on: &[bool], grid: &Nearest, scale: f64) -> Option<Region> {
    let speck = SPECK * (scale / 1000.0).powi(2) / (grid.cell * grid.cell);
    let mut rings: Vec<(f64, Vec<P2>)> = outlines(on, grid.columns)
        .into_iter()
        .map(|ring| (double_area(&ring) / 2.0, ring))
        .filter(|(area, _)| area.abs() > speck)
        .collect();
    rings.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
    rings.truncate(OUTLINES);
    let mut parts: Vec<(Vec<P2>, Loop2, Vec<Loop2>)> = Vec::new();
    for (area, ring) in rings {
        let points: Vec<Point2> = straightened(&ring, 0.8)
            .iter()
            .map(|p| Point2::new(grid.x + p[0] * grid.cell, grid.y + p[1] * grid.cell))
            .collect();
        let next = points.iter().cycle().skip(1);
        let curves: Option<Vec<Curve2>> = points
            .iter()
            .zip(next)
            .map(|(a, b)| Segment2::new(*a, *b).ok().map(Curve2::Segment))
            .collect();
        let Some(made) = curves.and_then(|c| Loop2::new(c, &Tolerance::DEFAULT).ok()) else {
            continue;
        };
        if area > 0.0 {
            parts.push((ring, made, Vec::new()));
        } else if let Some(p) = ring.first()
            // The smallest around it: the larger ones come first.
            && let Some((.., holes)) = parts.iter_mut().rev().find(|(outer, ..)| {
                // A hole may touch its outline at a corner, never at the middle of its edge.
                let mid = ring.get(1).map_or(*p, |q| [f64::midpoint(p[0], q[0]), f64::midpoint(p[1], q[1])]);
                within(outer, [mid[0] + 1.0e-3, mid[1] + 1.0e-3])
            })
        {
            holes.push(made);
        }
    }
    let parts: Vec<RegionPart> = parts
        .into_iter()
        .map(|(_, outer, holes)| RegionPart::new(outer, holes))
        .collect();
    Region::new(parts).ok()
}

/// How a stretch of a line is drawn.
#[derive(Clone, Copy, PartialEq)]
struct Stretch {
    /// The factor of the weight of the outline; `None` keeps the line's own weight.
    outline: Option<f64>,
    /// How deep it lies, in twentieths from the nearest to the farthest surface.
    depth: u8,
}

/// Reads lines against the surfaces beside them.
struct Beside<'a> {
    grid: &'a Nearest,
    range: (f64, f64),
}

impl Beside<'_> {
    /// How the line through `p` across the direction `side` is drawn.
    fn at(&self, p: P2, side: P2) -> Stretch {
        let z = |k: f64| {
            let k = k * self.grid.cell;
            self.grid
                .cell(p[0] + side[0] * k, p[1] + side[1] * k)
                .and_then(|c| self.grid.depth.get(c).copied())
                .unwrap_or(f64::NEG_INFINITY)
        };
        let (a, b) = (z(1.6), z(-1.6));
        let (near, far) = (a.max(b), a.min(b));
        let outline = if near.is_finite() && !far.is_finite() {
            Some(1.0)
        } else if near - far > FREE {
            Some(PART)
        } else {
            None
        };
        let (first, last) = self.range;
        let share = if near.is_finite() && first > last {
            ((first - near) / (first - last)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a number from 0 to 20"
        )]
        let depth = (share * 20.0).round() as u8;
        Stretch { outline, depth }
    }

    /// The stretches of the line from `a` to `b`.
    fn along(&self, a: P2, b: P2) -> Vec<(P2, P2, Stretch)> {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx.hypot(dy);
        if length <= 0.0 {
            return Vec::new();
        }
        let side = [-dy / length, dx / length];
        let steps = index((length / (self.grid.cell * 4.0)).ceil(), 2_000).max(1);
        #[expect(clippy::cast_precision_loss, reason = "a small number")]
        let on = |k: usize| {
            let t = k as f64 / steps as f64;
            [a[0] + dx * t, a[1] + dy * t]
        };
        let mut out: Vec<(P2, P2, Stretch)> = Vec::new();
        for k in 0..steps {
            let (p, q) = (on(k), on(k + 1));
            let mid = [f64::midpoint(p[0], q[0]), f64::midpoint(p[1], q[1])];
            let stretch = self.at(mid, side);
            match out.last_mut() {
                Some(last) if last.2 == stretch => last.1 = q,
                _ => out.push((p, q, stretch)),
            }
        }
        out
    }
}

/// How much of a line at `depth` twentieths goes away.
fn faded(fade: Fade, depth: u8) -> f32 {
    let depth = f32::from(depth) * 5.0;
    let (start, end) = (f32::from(fade.start), f32::from(fade.end));
    let share = if depth <= start {
        0.0
    } else if depth >= end {
        1.0
    } else {
        (depth - start) / (end - start)
    };
    share * f32::from(fade.strength) / 100.0
}

/// Draws the outlines of `look` heavier and its far lines fainter.
fn dress(result: &mut ViewResult, surfaces: &Surfaces, look: &Drawn, scale: f64) {
    let beside = Beside {
        grid: &surfaces.grid,
        range: surfaces.range(),
    };
    let heavy = look.outline.map(|w| super::weight(w, scale));
    let primitives = std::mem::take(&mut result.list.primitives);
    let links = std::mem::take(&mut result.links);
    for (primitive, link) in primitives.into_iter().zip(links) {
        let ends = match &primitive.shape {
            Shape::Stroke {
                curve: Curve2::Segment(s),
                drawn: None,
            } if link.kind == PrimitiveKind::Line && link.class != VisibilityClass::Cut => {
                Some(([s.start().x, s.start().y], [s.end().x, s.end().y]))
            }
            _ => None,
        };
        let Some((a, b)) = ends else {
            result.list.primitives.push(primitive);
            result.links.push(link);
            continue;
        };
        // What does not differ stays one line, so its dashes run on.
        let mut pieces: Vec<(P2, P2, Option<f64>, f32)> = Vec::new();
        for (p, q, s) in beside.along(a, b) {
            let weight = heavy.zip(s.outline).map(|(w, part)| w * part);
            let faint = look.fade.map_or(0.0, |f| faded(f, s.depth));
            match pieces.last_mut() {
                Some(last) if last.2 == weight && (last.3 - faint).abs() < 1.0e-6 => last.1 = q,
                _ => pieces.push((p, q, weight, faint)),
            }
        }
        for (p, q, weight, faint) in pieces {
            let mut piece = primitive.clone();
            if (p, q) != (a, b) {
                let Some(curve) = curve(&[p, q], false) else {
                    continue;
                };
                piece.shape = Shape::Stroke { curve, drawn: None };
            }
            if let (Some(new), Some(width)) = (weight, &mut piece.lineweight) {
                width.value = Some(width.value.map_or(new, |old| old.max(new)));
            }
            if let Some(color) = &mut piece.color {
                color.value.rgba.a *= 1.0 - faint;
            }
            result.list.primitives.push(piece);
            result.links.push(link.clone());
        }
    }
}

/// Puts the shadows for light from `toward` under the drawing `result` of the view `view`.
fn cast(
    result: &mut ViewResult,
    surfaces: &Surfaces,
    (view, strength, scale): (ObjectId, u8, f64),
    toward: Vector3,
) {
    let made = surfaces
        .shade(toward)
        .and_then(|on| region(&on, &surfaces.grid, scale));
    let Some(region) = made else {
        return;
    };
    let source = Source::Object;
    let rgba = Color::new(
        SHADE.r,
        SHADE.g,
        SHADE.b,
        SHADE.a * f32::from(strength) / 100.0,
    );
    let primitive = Primitive {
        shape: Shape::Region(region),
        color: Some(Sourced {
            value: ColorValue { rgba, source: None },
            source,
        }),
        linetype: Some(Sourced {
            value: None,
            source,
        }),
        lineweight: Some(Sourced {
            value: None,
            source,
        }),
        transparency: Some(Sourced { value: 0.0, source }),
        linetype_scale: 1.0,
        continuous: false,
        layers: Vec::new(),
        draw_order: 0,
        source: view,
        path: Vec::new(),
        part: 0,
        annotation_scale: None,
    };
    // A drawing with a face to be in shadow has a line to take the link after.
    let Some(mut link) = result.links.first().cloned() else {
        return;
    };
    (link.source, link.sub_key, link.face) = (view, 0, None);
    (link.class, link.kind) = (VisibilityClass::Beyond, PrimitiveKind::Pattern);
    link.joined.clear();
    result.list.primitives.insert(0, primitive);
    result.links.insert(0, link);
}

/// Presents the drawing `result` of `view` as `look` says. `toward` is the direction to the sun in
/// view coordinates.
pub(super) fn apply(
    result: &mut ViewResult,
    surfaces: &Surfaces,
    look: &Drawn,
    (view, scale): (ObjectId, f64),
    toward: Vector3,
) {
    if look.outline.is_some() || look.fade.is_some() {
        dress(result, surfaces, look, scale);
    }
    if look.shadows {
        cast(result, surfaces, (view, look.strength, scale), toward);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]
    use super::*;

    #[test]
    fn outlines_go_around_cells_and_their_holes() {
        // A ring of cells around a hole, and a cell that touches it at a corner.
        let rows = ["###..", "#.#..", "###..", "...#."];
        let on: Vec<bool> = rows
            .iter()
            .flat_map(|r| r.chars().map(|c| c == '#'))
            .collect();
        let mut areas: Vec<f64> = outlines(&on, 5)
            .iter()
            .map(|r| double_area(r) / 2.0)
            .collect();
        areas.sort_by(f64::total_cmp);
        assert_eq!(areas, [-1.0, 1.0, 9.0]);
    }

    #[test]
    fn a_stair_of_cells_becomes_a_straight_line() {
        let size = 40;
        let on: Vec<bool> = (0..size * size).map(|k| k % size <= k / size).collect();
        let ring = outlines(&on, size).remove(0);
        assert!(ring.len() > size);
        assert!(
            straightened(&ring, 0.8).len() <= 6,
            "{:?}",
            straightened(&ring, 0.8)
        );
    }

    fn wall(x: (f64, f64), y: (f64, f64), z: f64) -> [Triangle; 2] {
        let p = |x, y| Point3::new(x, y, z);
        [
            [p(x.0, y.0), p(x.1, y.0), p(x.1, y.1)],
            [p(x.0, y.0), p(x.1, y.1), p(x.0, y.1)],
        ]
    }

    #[test]
    fn a_plate_before_a_wall_throws_its_shadow_down_to_the_right() {
        // A wall of ten by six meters with a plate of two by one, a meter before it.
        let triangles: Vec<Triangle> = [
            wall((0.0, 10.0), (0.0, 6.0), -5.0),
            wall((4.0, 6.0), (3.0, 4.0), -4.0),
        ]
        .concat();
        let mut def = ViewDef::plan(arc_view::PlanRange::new(0.0, -100.0, None));
        def.scale = 100.0;
        let surfaces = Surfaces::of(triangles.iter(), &def).unwrap();
        let on = surfaces
            .shade(Vector3::new(-1.0, 1.0, 1.0).normalize())
            .unwrap();
        let g = &surfaces.grid;
        let at = |x, y| on[g.cell(x, y).unwrap()];
        // The shadow of the plate lies one meter right and one down, where the plate is not.
        assert!(at(6.5, 2.5) && at(5.5, 2.5) && at(6.5, 2.9));
        assert!(!at(4.5, 2.5) && !at(5.0, 3.5) && !at(7.1, 2.5) && !at(6.5, 3.1));
        let region = region(&on, g, 100.0).unwrap();
        let area: f64 = region.parts().iter().map(|p| p.outer().signed_area()).sum();
        assert!((area - 2.0).abs() < 0.03, "{area}");
        // The plate stands free of the wall, the wall of the sky.
        let beside = Beside {
            grid: g,
            range: surfaces.range(),
        };
        assert_eq!(beside.at([4.0, 3.5], [1.0, 0.0]).outline, None);
        assert_eq!(beside.at([0.0, 3.5], [1.0, 0.0]).outline, Some(1.0));
        assert_eq!(
            (
                beside.at([5.0, 3.5], [1.0, 0.0]).depth,
                beside.at([1.0, 1.0], [1.0, 0.0]).depth
            ),
            (0, 20)
        );
    }
}
