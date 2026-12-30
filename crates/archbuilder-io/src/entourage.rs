//! The people and trees that give a picture of a building its size: one person in every larger
//! room, a few before the building, and trees beside and behind it as the picture looks at it.
//! They stand in pictures only, are no elements and are counted nowhere.

use arc_base::Limits;
use arc_base::math::{Point3, Vector3};
use arc_doc::Snapshot;
use arc_mesh::TriMesh;
use archbuilder_model::site_region::{ground, height};
use archbuilder_model::{model_view, room, spatial, topo};

use crate::photo::{Scene, Skin};

/// The least area of a room someone stands in, in square meters.
const ROOM: f64 = 8.0;
/// The most figures of a picture.
const MOST: usize = 200;
/// The sides of a round part.
const SIDES: u32 = 20;
/// The rings of a ball between its poles.
const RINGS: u32 = 11;
/// The color of a person, linear.
const PERSON: [f64; 3] = [0.30, 0.32, 0.36];
/// The colors of a trunk and of leaves, linear.
const TRUNK: [f64; 3] = [0.16, 0.10, 0.06];
const LEAVES: [f64; 3] = [0.17, 0.27, 0.11];

/// A person or a tree.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Figure {
    /// Whether it is a tree.
    tree: bool,
    /// Where it stands.
    foot: [f64; 3],
    /// How tall it is, in meters.
    tall: f64,
}

impl Figure {
    /// The corners of the space it takes.
    pub(crate) fn corners(&self) -> [[f64; 3]; 8] {
        let wide = if self.tree { self.tall * 0.34 } else { 0.3 };
        std::array::from_fn(|k| {
            let side = |bit: usize| if k & bit == 0 { -wide } else { wide };
            [
                self.foot[0] + side(1),
                self.foot[1] + side(2),
                self.foot[2] + if k & 4 == 0 { 0.0 } else { self.tall },
            ]
        })
    }

    /// Whether it stands whole in the box `section`.
    fn inside(&self, section: [[f64; 3]; 2]) -> bool {
        let [lo, hi] = section;
        self.corners()
            .iter()
            .all(|c| (0..2).all(|k| c[k] > lo[k] && c[k] < hi[k]))
            && self.foot[2] > lo[2] - 0.01
            && self.foot[2] + self.tall < hi[2]
    }
}

/// The figures of a picture whose right hand points along `right`; those that `section` would cut
/// are left out.
pub(crate) fn figures(
    snapshot: &Snapshot,
    right: [f64; 3],
    section: Option<[[f64; 3]; 2]>,
) -> Vec<Figure> {
    let mut all = Vec::new();
    for building in spatial::buildings(snapshot) {
        for storey in spatial::storeys(snapshot, building.id) {
            for entry in room::of_storey(snapshot, storey.storey.id) {
                let polygon = &entry.footprint.polygon;
                let middle = room::interior_point(polygon)
                    .filter(|_| entry.area().is_some_and(|a| a >= ROOM));
                let Some(middle) = middle else {
                    continue;
                };
                // Where the middle of the room is cut away, someone stands toward a corner.
                let corners = polygon
                    .iter()
                    .map(|c| [0, 1].map(|k: usize| c[k] + (middle[k] - c[k]) * 0.4))
                    .filter(|p| topo::contains(polygon, *p));
                let tall = if all.len() % 2 == 0 { 1.75 } else { 1.65 };
                all.extend(
                    std::iter::once(middle)
                        .chain(corners)
                        .map(|p| Figure {
                            tree: false,
                            foot: [p[0], p[1], entry.base],
                            tall,
                        })
                        .find(|f| section.is_none_or(|s| f.inside(s))),
                );
            }
        }
    }
    let long = right[0].hypot(right[1]);
    if let Some((lo, hi)) = model_view::bounds(snapshot, None).filter(|_| long > 1.0e-6) {
        let r = [right[0] / long, right[1] / long];
        // Toward the eye.
        let t = [r[1], -r[0]];
        let extent = |v: [f64; 2]| {
            let along = [
                [lo[0], lo[1]],
                [hi[0], lo[1]],
                [hi[0], hi[1]],
                [lo[0], hi[1]],
            ]
            .map(|p| p[0] * v[0] + p[1] * v[1]);
            along
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                    (a.min(*v), b.max(*v))
                })
        };
        let ((left, end), (back, front)) = (extent(r), extent(t));
        let ground = ground(snapshot);
        let mut stand = |tree: bool, x: f64, y: f64, tall: f64| {
            let p = [x * r[0] + y * t[0], x * r[1] + y * t[1]];
            let foot = [p[0], p[1], height(&ground, p)];
            all.push(Figure { tree, foot, tall });
        };
        let part = |share: f64| left + (end - left) * share;
        for (x, y, tall) in [
            (left - 4.0, f64::midpoint(back, front), 6.5),
            (end + 3.5, back + (front - back) * 0.3, 7.5),
            (part(0.22), back - 6.0, 10.0),
            (part(0.8), back - 8.0, 9.0),
        ] {
            stand(true, x, y, tall);
        }
        for (x, y, tall) in [
            (part(0.24), front + 2.2, 1.78),
            (part(0.24) + 0.75, front + 2.4, 1.66),
            (part(0.82), front + 3.0, 1.72),
        ] {
            stand(false, x, y, tall);
        }
    }
    all.retain(|f| section.is_none_or(|s| f.inside(s)));
    all.truncate(MOST);
    all
}

/// Faces being gathered.
#[derive(Default)]
struct Faces {
    positions: Vec<Point3>,
    triangles: Vec<[u32; 3]>,
}

impl Faces {
    /// Rings of points around an axis, closed at both ends by the first and the last ring.
    fn rings(&mut self, rings: &[(Point3, f64)], [u, v]: [Vector3; 2]) {
        let first = u32::try_from(self.positions.len()).unwrap_or(u32::MAX);
        for (middle, radius) in rings {
            for k in 0..SIDES {
                let (sin, cos) =
                    (f64::from(k) * std::f64::consts::TAU / f64::from(SIDES)).sin_cos();
                self.positions.push(middle + (u * cos + v * sin) * *radius);
            }
        }
        let count = u32::try_from(rings.len()).unwrap_or(0);
        for ring in 1..count {
            for k in 0..SIDES {
                let at = |ring: u32, k: u32| first + ring * SIDES + k % SIDES;
                let (a, b) = (at(ring - 1, k), at(ring - 1, k + 1));
                let (c, d) = (at(ring, k + 1), at(ring, k));
                self.triangles.extend([[a, b, c], [a, c, d]]);
            }
        }
        for k in 1..SIDES - 1 {
            let last = first + count.saturating_sub(1) * SIDES;
            self.triangles.push([first, first + k + 1, first + k]);
            self.triangles.push([last, last + k, last + k + 1]);
        }
    }

    /// A round part from `a` to `b`, as thick as the radii at its ends.
    fn limb(&mut self, a: Point3, b: Point3, radii: [f64; 2]) {
        let axis = b - a;
        // Every part stands more than it lies, so x is never along it.
        let u = axis.cross(&Vector3::x()).normalize();
        let v = axis.normalize().cross(&u);
        self.rings(&[(a, radii[0]), (b, radii[1])], [u, v]);
    }

    /// A ball, `tall` times as high as wide.
    fn ball(&mut self, middle: Point3, radius: f64, tall: f64) {
        let rings: Vec<(Point3, f64)> = (0..=RINGS + 1)
            .map(|k| {
                let turn = f64::from(k) * std::f64::consts::PI / f64::from(RINGS + 1);
                let rise = -radius * tall * turn.cos();
                (
                    middle + Vector3::z() * rise,
                    // The poles stay a hair wide, so that no face has no area.
                    radius * turn.sin().max(0.02),
                )
            })
            .collect();
        self.rings(&rings, [Vector3::x(), Vector3::y()]);
    }
}

/// A person in mid step with the shoulders along `right`.
fn person(faces: &mut Faces, figure: &Figure, right: [f64; 2]) {
    let k = figure.tall / 1.75;
    let at = |x: f64, y: f64, z: f64| {
        Point3::new(
            figure.foot[0] + (x * right[0] - y * right[1]) * k,
            figure.foot[1] + (x * right[1] + y * right[0]) * k,
            figure.foot[2] + z * k,
        )
    };
    for side in [-1.0, 1.0] {
        faces.limb(
            at(side * 0.13, side * 0.08, 0.0),
            at(side * 0.08, 0.0, 0.88),
            [0.045 * k, 0.085 * k],
        );
        faces.limb(
            at(side * 0.27, -side * 0.06, 0.78),
            at(side * 0.19, 0.0, 1.42),
            [0.032 * k, 0.05 * k],
        );
    }
    faces.limb(at(0.0, 0.0, 0.82), at(0.0, 0.0, 1.42), [0.14 * k, 0.18 * k]);
    faces.limb(at(0.0, 0.0, 1.40), at(0.0, 0.0, 1.55), [0.10 * k, 0.05 * k]);
    faces.ball(at(0.0, 0.0, 1.635), 0.088 * k, 1.3);
}

/// The leaves of a tree: balls about its crown.
fn crown(faces: &mut Faces, figure: &Figure) {
    let t = figure.tall;
    let [x, y, z] = figure.foot;
    for (dx, dy, dz, r) in [
        (0.0, 0.0, 0.78, 0.21),
        (-0.15, 0.04, 0.60, 0.18),
        (0.15, -0.05, 0.62, 0.18),
        (0.03, 0.14, 0.58, 0.18),
        (-0.03, -0.14, 0.56, 0.17),
        (0.0, 0.0, 0.48, 0.17),
    ] {
        let middle = Point3::new(x + dx * t, y + dy * t, z + dz * t);
        faces.ball(middle, r * t, 1.0);
    }
}

/// Adds `figures` to `scene`; people let `clear` of the light through, from 0 to 1.
pub(crate) fn add(
    scene: &mut Scene,
    figures: &[Figure],
    right: [f64; 3],
    (white, clear): (bool, f64),
) {
    let long = right[0].hypot(right[1]).max(1.0e-9);
    let right = [right[0] / long, right[1] / long];
    let (mut people, mut trunks, mut leaves) =
        (Faces::default(), Faces::default(), Faces::default());
    for f in figures {
        if f.tree {
            let foot = Point3::from(f.foot);
            let top = foot + Vector3::z() * (0.6 * f.tall);
            trunks.limb(foot, top, [0.022 * f.tall, 0.012 * f.tall]);
            crown(&mut leaves, f);
        } else {
            person(&mut people, f, right);
        }
    }
    let mut positions = scene.mesh.positions().to_vec();
    let mut triangles = scene.mesh.triangles().to_vec();
    let mut skins = scene.skins.clone();
    let mut skin_of = scene.skin_of.clone();
    for (faces, color, opacity) in [
        (people, PERSON, 1.0 - clear),
        (trunks, TRUNK, 1.0),
        (leaves, LEAVES, 1.0),
    ] {
        let (Ok(first), Ok(skin)) = (u32::try_from(positions.len()), u32::try_from(skins.len()))
        else {
            return;
        };
        positions.extend(faces.positions);
        for t in faces.triangles {
            triangles.push(t.map(|i| first.saturating_add(i)));
            skin_of.push(skin);
        }
        skins.push(Skin {
            color: if white { [0.85; 3] } else { color },
            opacity,
            cover: None,
            lamp: false,
            surface: None,
        });
    }
    // A model too large for its figures is shown without them.
    if let Ok(mesh) = TriMesh::new(positions, triangles, &Limits::DEFAULT) {
        *scene = Scene {
            mesh,
            skins,
            skin_of,
            ..scene.clone()
        };
    }
}

/// Puts the people and trees of `snapshot` in `scene`, seen by an eye whose right hand points
/// along `right`.
pub fn people(snapshot: &Snapshot, scene: &mut Scene, right: [f64; 3]) {
    let found = figures(snapshot, right, scene.section);
    add(scene, &found, right, (false, 0.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figures_have_closed_bodies_of_their_height() {
        let mut faces = Faces::default();
        let figure = Figure {
            tree: false,
            foot: [2.0, 3.0, 0.5],
            tall: 1.75,
        };
        person(&mut faces, &figure, [0.0, 1.0]);
        let tops = faces.positions.iter().map(|p| p.z);
        assert!((tops.clone().fold(f64::MIN, f64::max) - 2.25).abs() < 0.02);
        assert!((tops.fold(f64::MAX, f64::min) - 0.5).abs() < 0.02);
        // Every edge of a closed body belongs to two faces, once in each direction.
        let mut edges = std::collections::BTreeSet::new();
        for [a, b, c] in &faces.triangles {
            for e in [(*a, *b), (*b, *c), (*c, *a)] {
                assert!(edges.insert(e), "{e:?} twice");
            }
        }
        assert!(edges.iter().all(|(a, b)| edges.contains(&(*b, *a))));
        // The shoulders lie along the right hand, here along y.
        let y = faces.positions.iter().map(|p| (p.y - 3.0).abs());
        assert!(y.fold(0.0, f64::max) < 0.33);
        assert!(!figure.inside([[0.0, 2.9, 0.0], [9.0; 3]]));
        assert!(figure.inside([[0.0; 3], [9.0; 3]]));
    }
}
