//! The joints of the textures of materials ([`crate::texture::Texture`]) as lines on the faces an
//! elevation, a section or a 3D view on a sheet sees: courses of brick, tiles, boards. They lie
//! where the texture has them in 3D: along the face and up its slope, on level faces along x and y.

use std::collections::BTreeMap;

use arc_base::math::{Point3, Vector3};
use arc_base::{Color, Limits, Tolerance};
use arc_mesh::TriMesh;
use arc_view::{Geometry, Part, ViewDirection, ViewResult};

use super::join_key;
use crate::material::{Library, Pattern};
use crate::texture::Texture;

/// The sub-object keys of the parts that carry the joints of an element, one for each part.
pub const JOINT_KEY: u32 = 3_000_000;
/// The closest two joints are drawn on paper, in millimeters; closer courses are thinned out.
const CLOSEST: f64 = 0.8;
/// Of how many courses one is left before the face stays plain.
const THINNEST: i64 = 4;
/// The key of the part that carries the tiles of a wall.
const TILE_KEY: u32 = JOINT_KEY + 1_000_000;
/// The most joints of one element.
const MOST: usize = 20_000;
/// How far the third corner of the sliver that carries a joint lies below the face, in meters.
const DEPTH: f64 = 1.0e-4;

type P2 = [f64; 2];

/// The joints of a texture in one repeat of it, all from 0 to 1.
struct Bond {
    /// The levels of the joints that run through.
    rows: Vec<f64>,
    /// The places of the upright joints that run through.
    columns: Vec<f64>,
    /// The joints between.
    pieces: Vec<[P2; 2]>,
}

/// `count` even steps.
fn steps(count: u8) -> Vec<f64> {
    (0..count)
        .map(|k| f64::from(k) / f64::from(count))
        .collect()
}

impl Bond {
    /// The joints of `texture`; `None` for one without.
    fn of(texture: Texture) -> Option<Self> {
        // Upright joints of `courses` courses, at the places `at` gives for each.
        let courses = |count: u8, at: &dyn Fn(u8) -> Vec<f64>| Self {
            rows: steps(count),
            columns: Vec::new(),
            pieces: (0..count)
                .flat_map(|row| {
                    let (low, high) = (
                        f64::from(row) / f64::from(count),
                        f64::from(row + 1) / f64::from(count),
                    );
                    at(row).into_iter().map(move |x| [[x, low], [x, high]])
                })
                .collect(),
        };
        let running = |count: u8| {
            move |row: u8| {
                let half = if row.is_multiple_of(2) {
                    0.5 / f64::from(count)
                } else {
                    0.0
                };
                steps(count).into_iter().map(|x| x + half).collect()
            }
        };
        let grid = |rows: u8, columns: u8| Self {
            rows: steps(rows),
            columns: steps(columns),
            pieces: Vec::new(),
        };
        Some(match texture {
            Texture::Brick => courses(16, &running(4)),
            Texture::Block => courses(4, &running(2)),
            Texture::Tile => grid(2, 2),
            Texture::Planks => courses(8, &|row| vec![crate::texture::board_end(row)]),
            Texture::Stone => courses(4, &|row| crate::texture::stone_ends(row).to_vec()),
            Texture::RoofTile => grid(4, 4),
            Texture::Seam => grid(0, 2),
            Texture::Parquet => {
                let strip = |x: f64, y: f64, k: u8, upright: bool| {
                    let at = f64::from(k) / 8.0;
                    if upright {
                        [[x + at, y], [x + at, y + 0.5]]
                    } else {
                        [[x, y + at], [x + 0.5, y + at]]
                    }
                };
                Self {
                    pieces: [
                        (0.0, 0.0, true),
                        (0.5, 0.5, true),
                        (0.5, 0.0, false),
                        (0.0, 0.5, false),
                    ]
                    .into_iter()
                    .flat_map(|(x, y, up)| (1..4).map(move |k| strip(x, y, k, up)))
                    .collect(),
                    ..grid(2, 2)
                }
            }
            Texture::None
            | Texture::Concrete
            | Texture::Plaster
            | Texture::Gravel
            | Texture::Grass
            | Texture::Picture => return None,
        })
    }
}

impl Bond {
    /// The lines of a surface pattern and the size of one repeat in meters; `None` for a
    /// pattern that draws none on a face.
    fn of_pattern(pattern: Pattern) -> Option<(Self, P2)> {
        let texture = match pattern {
            Pattern::Brick => Texture::Brick,
            Pattern::Tile => Texture::Tile,
            Pattern::Wood => Texture::Planks,
            Pattern::Steel => Texture::Seam,
            _ => return None,
        };
        Some((Self::of(texture)?, texture.size()))
    }
}

/// The joints of a material: those of its texture, the size of one repeat and its turn.
struct Joints {
    bond: Bond,
    size: P2,
    turn: (f64, f64),
}

/// The joints of the materials of a document, by the join key of the parts made of them.
pub(super) struct Surfaces {
    by_key: BTreeMap<u64, Joints>,
    scale: f64,
}

/// The part of the segment `a`–`b` inside the counterclockwise triangle `t`.
fn inside(t: &[P2; 3], a: P2, b: P2) -> Option<(P2, P2)> {
    let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
    for (s, e) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
        let side = |p: P2| (e[0] - s[0]) * (p[1] - s[1]) - (e[1] - s[1]) * (p[0] - s[0]);
        let (f, g) = (side(a), side(b));
        if f <= 0.0 && g <= 0.0 {
            return None;
        }
        if f < 0.0 {
            lo = lo.max(f / (f - g));
        } else if g < 0.0 {
            hi = hi.min(f / (f - g));
        }
    }
    let at = |k: f64| [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k];
    (hi - lo > 1.0e-6).then(|| (at(lo), at(hi)))
}

/// The whole numbers from `lo` to `hi`; none when there are too many to draw.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a repeat number is far below the range of i64"
)]
fn repeats(lo: f64, hi: f64) -> std::ops::Range<i64> {
    let (from, to) = (lo.floor(), hi.floor());
    if from.is_finite() && to.is_finite() && to - from < 10_000.0 && from.abs() < 1.0e9 {
        from as i64..to as i64 + 1
    } else {
        0..0
    }
}

/// How many courses one drawn joint stands for when `count` lie in `size` meters.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "a handful of courses"
)]
fn thinned(size: f64, count: usize, scale: f64) -> i64 {
    let apart = size / count.max(1) as f64 * 1000.0 / scale;
    (CLOSEST / apart).ceil().clamp(1.0, 1.0e6) as i64
}

impl Joints {
    /// The joints on the triangle `t` in repeats of the texture.
    fn on(&self, t: &[P2; 3], scale: f64, mut put: impl FnMut(P2, P2)) {
        let span = |axis: usize| {
            t.iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                    (lo.min(p[axis]), hi.max(p[axis]))
                })
        };
        let (x, y) = (span(0), span(1));
        let mut lines = |through: &[f64], axis: usize| {
            let step = thinned(self.size[axis], through.len(), scale);
            if step > THINNEST {
                return step;
            }
            let (across, along) = if axis == 0 { (x, y) } else { (y, x) };
            let count = i64::try_from(through.len()).unwrap_or(1);
            for repeat in repeats(across.0, across.1) {
                for (k, at) in (0_i64..).zip(through) {
                    if (repeat * count + k).rem_euclid(step) != 0 {
                        continue;
                    }
                    #[expect(clippy::cast_precision_loss, reason = "a repeat number is small")]
                    let at = repeat as f64 + at;
                    let ends = [along.0 - 1.0, along.1 + 1.0];
                    let [a, b] = ends.map(|v| if axis == 0 { [at, v] } else { [v, at] });
                    put(a, b);
                }
            }
            step
        };
        let rows = lines(&self.bond.rows, 1);
        lines(&self.bond.columns, 0);
        if rows > 1 || self.bond.pieces.is_empty() {
            return;
        }
        for (i, j) in repeats(x.0, x.1).flat_map(|i| repeats(y.0, y.1).map(move |j| (i, j))) {
            #[expect(clippy::cast_precision_loss, reason = "a repeat number is small")]
            let (i, j) = (i as f64, j as f64);
            // A joint of a moved course may reach into the next repeat.
            for [a, b] in &self.bond.pieces {
                put([a[0] + i, a[1] + j], [b[0] + i, b[1] + j]);
            }
        }
    }
}

impl Surfaces {
    /// The joints of `library` for a drawing at one to `scale`.
    pub(super) fn of(library: &Library, scale: f64) -> Self {
        let by_key = library
            .iter()
            .filter_map(|(_, m)| {
                // The joints of the texture lie where 3D has them; a material without any
                // shows those of its surface pattern.
                let (bond, [wide, high]) = Bond::of(m.texture)
                    .map(|b| (b, m.texture.size()))
                    .or_else(|| Bond::of_pattern(m.extra.surface_pattern))?;
                let factor = if m.texture_size > 0.0 {
                    m.texture_size / wide
                } else {
                    1.0
                };
                Some((
                    join_key(&m.name),
                    Joints {
                        bond,
                        size: [wide * factor, high * factor],
                        turn: m.texture_angle.sin_cos(),
                    },
                ))
            })
            .collect();
        Self { by_key, scale }
    }

    /// Adds the joints of the faces of `parts` that look at the viewer of `facing`, or of every
    /// face without one: one part for each that has any. A part without a join key is of the
    /// material `outer`.
    pub(super) fn add(
        &self,
        parts: &mut Vec<Part>,
        outer: Option<&str>,
        facing: Option<ViewDirection>,
    ) {
        if self.by_key.is_empty() {
            return;
        }
        let mut room = MOST;
        let outer = outer.map(join_key);
        let made: Vec<Part> = (JOINT_KEY..)
            .zip(parts.iter())
            .filter_map(|(key, part)| {
                let joints = self.by_key.get(&part.join.or(outer)?)?;
                let mesh = self.lines(joints, &part.geometry, facing, &mut room)?;
                Some(Part::new(key, Geometry::Mesh(mesh)))
            })
            .collect();
        parts.extend(made);
    }

    /// The joints on `geometry` as slivers that stand in its faces: their upper edge is the joint,
    /// the other two lie below the face, which hides them.
    ///
    /// shortcut: a sliver costs three edges in the hidden line pass; give `arc_view::Part` lines
    /// of its own when large elevations need the time.
    fn lines(
        &self,
        joints: &Joints,
        geometry: &Geometry,
        facing: Option<ViewDirection>,
        room: &mut usize,
    ) -> Option<TriMesh> {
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
        let point = |k: u32| mesh.positions().get(usize::try_from(k).ok()?).copied();
        let (mut points, mut slivers) = (Vec::new(), Vec::new());
        for t in mesh.triangles() {
            let [Some(a), Some(b), Some(c)] = t.map(point) else {
                continue;
            };
            let normal = (b - a).cross(&(c - a));
            let area = normal.norm();
            if area < 1.0e-9 {
                continue;
            }
            let n = normal / area;
            if facing.is_some_and(|f| f.to_view(a + n).z - f.to_view(a).z < 0.05) {
                continue;
            }
            let level = n.x.hypot(n.y);
            let (right, up) = if level > 1.0e-6 {
                let along = Vector3::new(-n.y, n.x, 0.0) / level;
                (along, n.cross(&along))
            } else {
                (Vector3::x(), Vector3::y())
            };
            let ((sin, cos), [wide, high]) = (joints.turn, joints.size);
            let place = |p: Point3| {
                let (x, y) = (p.coords.dot(&right), p.coords.dot(&up));
                [(x * cos + y * sin) / wide, (y * cos - x * sin) / high]
            };
            let back = |[u, v]: P2| {
                let (u, v) = (u * wide, v * high);
                let (x, y) = (u * cos - v * sin, u * sin + v * cos);
                let flat = right * x + up * y;
                Point3::from(flat + n * a.coords.dot(&n))
            };
            // Level faces seen from below have x and y turning the other way round.
            let mut flat = [a, b, c].map(place);
            if right.cross(&up).dot(&n) < 0.0 {
                flat.swap(1, 2);
            }
            joints.on(&flat, self.scale, |p, q| {
                let Some((p, q)) = inside(&flat, p, q).filter(|_| *room > 0) else {
                    return;
                };
                let (p, q) = (back(p), back(q));
                let Ok(first) = u32::try_from(points.len()) else {
                    return;
                };
                *room -= 1;
                points.extend([p, q, p + (q - p) * 0.5 - n * DEPTH]);
                slivers.push([first, first + 1, first + 2]);
            });
        }
        if slivers.is_empty() {
            return None;
        }
        TriMesh::new(points, slivers, &Limits::DEFAULT).ok()
    }
}

/// The joints of tiles on a wall that look at the viewer of `facing`, as slivers like those of
/// [`Surfaces::lines`].
pub(super) fn tiles(joints: &[crate::tiling::WallJoint], facing: ViewDirection) -> Option<Part> {
    let (mut points, mut slivers) = (Vec::new(), Vec::new());
    for ([p, q], out) in joints.iter().take(MOST) {
        let n = Vector3::new(out[0], out[1], 0.0);
        let [p, q] = [p, q].map(|p| Point3::new(p[0], p[1], p[2]));
        if facing.to_view(p + n).z - facing.to_view(p).z < 0.05 {
            continue;
        }
        let first = u32::try_from(points.len()).ok()?;
        points.extend([p, q, p + (q - p) * 0.5 - n * DEPTH]);
        slivers.push([first, first + 1, first + 2]);
    }
    if slivers.is_empty() {
        return None;
    }
    let mesh = TriMesh::new(points, slivers, &Limits::DEFAULT).ok()?;
    Some(Part::new(TILE_KEY, Geometry::Mesh(mesh)))
}

/// Draws the joints in `result` thin and half as dark as the other lines of their elements.
pub(super) fn soften(result: &mut ViewResult, scale: f64) {
    let thin = super::weight(0.09, scale);
    for (primitive, link) in result.list.primitives.iter_mut().zip(&result.links) {
        if !(JOINT_KEY..super::AREA_KEY).contains(&link.sub_key) {
            continue;
        }
        if let Some(color) = &mut primitive.color {
            let c = color.value.rgba;
            let half = |v: f32| 0.5 + 0.5 * v;
            color.value.rgba = Color::new(half(c.r), half(c.g), half(c.b), c.a);
            color.value.source = None;
        }
        if let Some(width) = &mut primitive.lineweight {
            width.value = Some(thin);
        }
    }
}
