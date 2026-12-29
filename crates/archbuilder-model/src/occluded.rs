//! Takes the parts of a section or elevation that nothing of can be seen out of the drawing
//! before its hidden lines are found. The time that takes grows with the edges times the faces
//! before and behind them, and in a building most of both are behind the outer walls.
//!
//! The nearest surface is sampled in a grid of about a million cells. A part is left out when in
//! every cell of its rectangle, and in the cells around it, a surface lies nearer to the viewer
//! than all of the part. What is seen through a gap narrower than a cell may be left out too; a
//! cell is a few centimeters, less than a line's width on paper at the usual scales.

use std::cell::RefCell;
use std::collections::HashMap;

use arc_base::math::Point3;
use arc_base::{Limits, ObjectId, Result, Tolerance};
use arc_mesh::TriMesh;
use arc_view::{Geometry, Part, SourceObject, ViewDef, ViewSource};

/// The most cells of the grid and the smallest side of one, in meters.
const CELLS: f64 = 1.0e6;
const FINEST: f64 = 0.02;

/// A source without the parts nobody sees.
pub(crate) struct Seen<'a> {
    source: &'a dyn ViewSource,
    ids: Vec<ObjectId>,
    made: RefCell<HashMap<ObjectId, SourceObject>>,
    shapes: Vec<Shape>,
}

impl Seen<'_> {
    /// The triangles of everything the view shows, hidden or not, in view coordinates.
    pub(crate) fn triangles(&self) -> impl Iterator<Item = &[Point3; 3]> {
        self.shapes.iter().flat_map(|s| &s.triangles)
    }
}

impl ViewSource for Seen<'_> {
    fn objects(&self, _: &ViewDef) -> Result<Vec<ObjectId>> {
        Ok(self.ids.clone())
    }

    fn object(&self, id: ObjectId, def: &ViewDef) -> Result<Option<SourceObject>> {
        // One that was not kept was refused or has nothing to draw: its own source says which.
        match self.made.borrow_mut().remove(&id) {
            Some(object) => Ok(Some(object)),
            None => self.source.object(id, def),
        }
    }
}

/// A part in view coordinates.
struct Shape {
    object: ObjectId,
    part: usize,
    triangles: Vec<[Point3; 3]>,
    low: Point3,
    high: Point3,
}

impl Shape {
    fn of(object: ObjectId, part: usize, geometry: &Geometry, def: &ViewDef) -> Option<Self> {
        let owned;
        let mesh = match geometry {
            Geometry::Mesh(mesh) => mesh,
            Geometry::Solid(solid) => {
                owned =
                    TriMesh::from_polyhedron(solid, &Tolerance::DEFAULT, &Limits::DEFAULT).ok()?;
                &owned
            }
            _ => return None,
        };
        let points: Vec<Point3> = mesh
            .positions()
            .iter()
            .map(|p| def.direction.to_view(*p))
            .collect();
        let first = points.first().copied()?;
        let (mut low, mut high) = (first, first);
        for p in &points {
            if ![p.x, p.y, p.z].iter().all(|c| c.is_finite()) {
                return None;
            }
            low = Point3::new(low.x.min(p.x), low.y.min(p.y), low.z.min(p.z));
            high = Point3::new(high.x.max(p.x), high.y.max(p.y), high.z.max(p.z));
        }
        let at = |v: u32| points.get(usize::try_from(v).ok()?).copied();
        let triangles = mesh
            .triangles()
            .iter()
            .filter_map(|t| Some([at(t[0])?, at(t[1])?, at(t[2])?]))
            .collect();
        Some(Self {
            object,
            part,
            triangles,
            low,
            high,
        })
    }
}

/// The nearest surface in each cell.
pub(crate) struct Nearest {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) cell: f64,
    pub(crate) columns: usize,
    rows: usize,
    pub(crate) depth: Vec<f64>,
    /// The number each surface was added with.
    who: Vec<u32>,
}

/// The whole number of `value`, at least zero and at most `most`.
pub(crate) fn index(value: f64, most: usize) -> usize {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "held between zero and the size of the grid, a few thousand"
    )]
    let i = value.clamp(0.0, most as f64) as usize;
    i
}

impl Nearest {
    fn new(shapes: &[Shape]) -> Option<Self> {
        let fold = |of: fn(&Shape) -> f64, pick: fn(f64, f64) -> f64, start: f64| {
            shapes.iter().map(of).fold(start, pick)
        };
        let low = [
            fold(|s| s.low.x, f64::min, f64::INFINITY),
            fold(|s| s.low.y, f64::min, f64::INFINITY),
        ];
        let high = [
            fold(|s| s.high.x, f64::max, f64::NEG_INFINITY),
            fold(|s| s.high.y, f64::max, f64::NEG_INFINITY),
        ];
        Self::over(low, high, CELLS, FINEST)
    }

    /// A grid over the rectangle from `low` to `high` with at most about `cells` cells, none
    /// smaller than `finest`; `None` for a rectangle without an area.
    pub(crate) fn over([x, y]: [f64; 2], high: [f64; 2], cells: f64, finest: f64) -> Option<Self> {
        let (width, height) = (high[0] - x, high[1] - y);
        if !(width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0) {
            return None;
        }
        // A long and flat drawing has no more than the number of cells in a row either.
        let cell = (width * height / cells)
            .sqrt()
            .max(width.max(height) / 10_000.0)
            .max(finest);
        let columns = index((width / cell).ceil(), 20_000).max(1);
        let rows = index((height / cell).ceil(), 20_000).max(1);
        Some(Self {
            x,
            y,
            cell,
            columns,
            rows,
            depth: vec![f64::NEG_INFINITY; columns.checked_mul(rows)?],
            who: vec![0; columns.checked_mul(rows)?],
        })
    }

    /// The width and the height of the grid.
    #[expect(clippy::cast_precision_loss, reason = "the number of a cell is small")]
    pub(crate) fn size(&self) -> (f64, f64) {
        (
            self.columns as f64 * self.cell,
            self.rows as f64 * self.cell,
        )
    }

    /// The cell with the point `x`, `y`.
    pub(crate) fn cell(&self, x: f64, y: f64) -> Option<usize> {
        let (column, row) = ((x - self.x) / self.cell, (y - self.y) / self.cell);
        if !(column >= 0.0 && row >= 0.0) {
            return None;
        }
        let (column, row) = (index(column, self.columns), index(row, self.rows));
        (column < self.columns && row < self.rows).then_some(row * self.columns + column)
    }

    /// The middle of the surface in `cell`, with the number of the surface.
    #[expect(clippy::cast_precision_loss, reason = "the number of a cell is small")]
    pub(crate) fn at(&self, cell: usize) -> Option<(Point3, u32)> {
        let z = self.depth.get(cell).copied().filter(|z| z.is_finite())?;
        let (column, row) = (cell % self.columns, cell / self.columns);
        let x = self.x + (column as f64 + 0.5) * self.cell;
        let y = self.y + (row as f64 + 0.5) * self.cell;
        Some((Point3::new(x, y, z), *self.who.get(cell)?))
    }

    /// Puts a triangle with its number in the cells whose middle it covers.
    #[expect(clippy::cast_precision_loss, reason = "the number of a cell is small")]
    pub(crate) fn add(&mut self, triangle: &[Point3; 3], number: u32) {
        let p = triangle.map(|p| {
            [
                (p.x - self.x) / self.cell - 0.5,
                (p.y - self.y) / self.cell - 0.5,
                p.z,
            ]
        });
        let area =
            (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
        if area.is_nan() || area.abs() < 1.0e-6 {
            return;
        }
        let gx = ((p[1][2] - p[0][2]) * (p[2][1] - p[0][1])
            - (p[2][2] - p[0][2]) * (p[1][1] - p[0][1]))
            / area;
        let gy = ((p[2][2] - p[0][2]) * (p[1][0] - p[0][0])
            - (p[1][2] - p[0][2]) * (p[2][0] - p[0][0]))
            / area;
        let low = p[0][1].min(p[1][1]).min(p[2][1]);
        let high = p[0][1].max(p[1][1]).max(p[2][1]);
        for row in index(low.ceil(), self.rows)..index(high.floor() + 1.0, self.rows) {
            let y = row as f64;
            let (mut from, mut to) = (f64::INFINITY, f64::NEG_INFINITY);
            for (a, b) in [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])] {
                if (a[1] <= y) == (b[1] <= y) {
                    continue;
                }
                let x = a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
                (from, to) = (from.min(x), to.max(x));
            }
            if from > to {
                continue;
            }
            let start = row * self.columns;
            let cells = start + index(from.ceil(), self.columns)
                ..start + index(to.floor() + 1.0, self.columns);
            let (Some(depths), Some(numbers)) = (
                self.depth.get_mut(cells.clone()),
                self.who.get_mut(cells.clone()),
            ) else {
                continue;
            };
            let z = p[0][2] + gy * (y - p[0][1]) - gx * p[0][0];
            for (i, (depth, who)) in depths.iter_mut().zip(numbers).enumerate() {
                let x = (cells.start - start + i) as f64;
                let z = z + gx * x;
                if z > *depth {
                    (*depth, *who) = (z, number);
                }
            }
        }
    }

    /// Whether a surface lies before all of the shape, and before what is around it.
    fn hides(&self, shape: &Shape) -> bool {
        let column = |x: f64| ((x - self.x) / self.cell).floor();
        let row = |y: f64| ((y - self.y) / self.cell).floor();
        let (left, right) = (column(shape.low.x) - 1.0, column(shape.high.x) + 2.0);
        let (bottom, top) = (row(shape.low.y) - 1.0, row(shape.high.y) + 2.0);
        // At the edge of the drawing nothing is around it.
        let inside = |v: f64, most: usize| {
            (v >= 0.0)
                .then(|| index(v, most + 1))
                .filter(|v| *v <= most)
        };
        let (Some(left), Some(right), Some(bottom), Some(top)) = (
            inside(left, self.columns),
            inside(right, self.columns),
            inside(bottom, self.rows),
            inside(top, self.rows),
        ) else {
            return false;
        };
        let nearest = shape.high.z + self.cell;
        (bottom..top).all(|row| {
            let start = row * self.columns;
            self.depth
                .get(start + left..start + right)
                .is_some_and(|cells| cells.iter().all(|z| *z > nearest))
        })
    }
}

/// The objects of `source` for the view `def` without the parts nobody sees.
///
/// # Errors
/// As [`ViewSource::objects`].
pub(crate) fn seen<'a>(source: &'a dyn ViewSource, def: &ViewDef) -> Result<Seen<'a>> {
    let ids = source.objects(def)?;
    let mut made = HashMap::new();
    let mut shapes = Vec::new();
    for id in &ids {
        let Ok(Some(object)) = source.object(*id, def) else {
            continue;
        };
        // What the view does not show hides nothing.
        if def.overrides.of(*id, &object.category).visible != Some(false) {
            let parts = object.parts.iter().enumerate();
            shapes.extend(parts.filter_map(|(k, p)| Shape::of(*id, k, &p.geometry, def)));
        }
        made.insert(*id, object);
    }
    let cut = def.range.cut;
    if let Some(mut nearest) = Nearest::new(&shapes) {
        for triangle in shapes.iter().flat_map(|s| &s.triangles) {
            if triangle.iter().all(|p| p.z <= cut) {
                nearest.add(triangle, 0);
            }
        }
        let mut hidden: HashMap<ObjectId, Vec<usize>> = HashMap::new();
        for shape in shapes.iter().filter(|s| s.high.z < cut) {
            if nearest.hides(shape) {
                hidden.entry(shape.object).or_default().push(shape.part);
            }
        }
        for (id, parts) in hidden {
            if let Some(object) = made.get_mut(&id) {
                let old = std::mem::take(&mut object.parts);
                let kept = old.into_iter().enumerate();
                object.parts = kept
                    .filter(|(k, _)| !parts.contains(k))
                    .map(|(_, part): (usize, Part)| part)
                    .collect();
            }
        }
    }
    Ok(Seen {
        source,
        ids,
        made: RefCell::new(made),
        shapes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use arc_base::Cancel;
    use arc_base::math::{Point2, Vector3};
    use arc_view::{ClassStyles, LineStyle, PlanRange, ViewDirection, VisibilityClass, build_view};

    /// Boxes by their corners, one object each, seen from the south.
    struct Boxes(Vec<[[f64; 3]; 2]>);

    impl ViewSource for Boxes {
        fn objects(&self, _: &ViewDef) -> Result<Vec<ObjectId>> {
            use arc_base::id::Identifier;
            Ok((1..=self.0.len() as u128)
                .map(ObjectId::from_u128)
                .collect())
        }

        fn object(&self, id: ObjectId, _: &ViewDef) -> Result<Option<SourceObject>> {
            use arc_base::id::Identifier;
            let [a, b] = self.0[usize::try_from(id.as_u128()).unwrap() - 1];
            let style = LineStyle::solid(arc_base::Color::new(0.0, 0.0, 0.0, 1.0));
            let styles = ClassStyles::default().with(VisibilityClass::Beyond, Some(style));
            let (tolerance, limits) = (Tolerance::DEFAULT, Limits::DEFAULT);
            let corners = [Point2::new(a[0], a[1]), Point2::new(b[0], b[1])];
            let base = arc_view::crop_rectangle(corners[0], corners[1], &tolerance)?;
            let solid = arc_geom::prism(&base, a[2], b[2] - a[2], 0.01, &tolerance, &limits)?;
            Ok(Some(
                SourceObject::new("box", styles).with_part(Part::new(0, Geometry::Solid(solid))),
            ))
        }
    }

    #[test]
    fn the_drawing_is_the_same_without_the_parts_nobody_sees() {
        let front = |x0: f64, x1: f64, z0: f64, z1: f64| [[x0, 0.0, z0], [x1, 0.3, z1]];
        let source = Boxes(vec![
            // A wall with a window opening, and a sloped view of nothing before it.
            front(0.0, 4.0, 0.0, 3.0),
            front(5.0, 9.0, 0.0, 3.0),
            front(4.0, 5.0, 0.0, 1.0),
            front(4.0, 5.0, 2.0, 3.0),
            // Behind the wall, behind the opening, above the wall, and beside it.
            [[1.0, 2.0, 0.5], [2.0, 3.0, 1.5]],
            [[3.5, 2.0, 0.5], [5.5, 3.0, 1.5]],
            [[7.0, 2.0, 0.5], [8.0, 3.0, 4.0]],
            [[8.5, 2.0, 0.5], [9.5, 3.0, 1.0]],
        ]);
        let mut def = ViewDef::plan(PlanRange::new(0.0, -100.0, None));
        def.direction = ViewDirection::frame(
            Point3::new(0.0, -1.0, 0.0),
            Vector3::new(1.0, 0.0, 0.0),
            Vector3::new(0.0, 0.0, 1.0),
        )
        .unwrap();
        let build =
            |s: &dyn ViewSource| build_view(&def, s, &Tolerance::DEFAULT, &Cancel::new()).unwrap();
        let whole = build(&source);
        let seen = seen(&source, &def).unwrap();
        let parts: Vec<usize> = seen
            .ids
            .iter()
            .map(|i| seen.made.borrow()[i].parts.len())
            .collect();
        assert_eq!(parts, [1, 1, 1, 1, 0, 1, 1, 1]);
        let less = build(&seen);
        assert!(whole.list.primitives.len() > 4);
        assert_eq!(
            format!("{:?}", whole.list.primitives),
            format!("{:?}", less.list.primitives)
        );
    }
}
