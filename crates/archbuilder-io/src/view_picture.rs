//! The colors of a 3D view on a sheet: a picture of its faces that lies under its line drawing.

use std::sync::{Arc, Mutex};

use arc_base::bitmap::Bitmap;
use arc_base::math::{Point2, Vector2};
use arc_base::{Limits, ObjectId};
use arc_doc::{Object, Snapshot};
use arc_draft::image::{Adjust, Placed};
use arc_geom::{Polyline2, PolylineVertex};
use arc_mesh::TriMesh;
use archbuilder_model::coordinates::Coordinates;
use archbuilder_model::material::Library;
use archbuilder_model::plan::pictorial::{self, Seen};
use archbuilder_model::types;

use crate::entourage::{self, Figure};
use crate::mesh::Look;
use crate::photo::{Cover, Scene, Shading, Skin, shaded};

/// The pixels of a millimeter of paper, 200 to an inch, while the picture may have that many.
const PIXELS_PER_MM: f64 = 200.0 / 25.4;
/// From how far ahead of the drawing a view without perspective is looked at, in meters.
const AWAY: f64 = 10_000.0;
/// How near to the eye a perspective begins, as a part of the distance to the origin; the line
/// drawing begins there too.
const NEAR: f64 = 0.04;
/// How far the ground is drawn below its place, in meters.
const SUNK: f64 = 0.003;
/// How much of what is behind people is seen through them.
const PEOPLE_CLEAR: f64 = 0.35;
/// The most pictures kept.
const KEPT: usize = 8;

/// A picture that was made: of which line drawing, and how large it was to be.
struct Made {
    view: ObjectId,
    drawing: Arc<arc_view::ViewResult>,
    most: u32,
    figures: Vec<Figure>,
    picture: Arc<Bitmap>,
}

static MADE: Mutex<Vec<Made>> = Mutex::new(Vec::new());

/// The faces of what `seen` shows, with their colors.
fn scene(snapshot: &Snapshot, seen: &Seen) -> Option<Scene> {
    let library = Library::of(snapshot);
    let (mut positions, mut triangles) = (Vec::new(), Vec::new());
    let (mut skins, mut skin_of) = (Vec::new(), Vec::new());
    let clear = 1.0 - f64::from(seen.look.transparency.min(100)) / 100.0;
    let mut put = |id: ObjectId, mesh: &TriMesh, look: Look, sunk: f64| {
        let (Ok(first), Ok(skin)) = (u32::try_from(positions.len()), u32::try_from(skins.len()))
        else {
            return;
        };
        let by = seen.moved.get(&id).copied().unwrap_or_default();
        let by = arc_base::math::Vector3::new(by[0], by[1], by[2] - sunk);
        positions.extend(mesh.positions().iter().map(|p| p + by));
        for t in mesh.triangles() {
            triangles.push(t.map(|i| first.saturating_add(i)));
            skin_of.push(skin);
        }
        skins.push(Skin {
            color: if seen.look.white {
                [0.85; 3]
            } else {
                look.color.map(f64::from)
            },
            opacity: f64::from(look.opacity) * clear,
            cover: look.covering.filter(|_| !seen.look.white).map(|c| Cover {
                pixels: c.pixels,
                place: c.place.map(|r| r.map(f64::from)),
                origin: [by.x, by.y, by.z],
            }),
            lamp: false,
        });
    };
    for id in &seen.shown {
        // Paving lies in the ground with its top level with it, and is to be seen.
        let ground =
            archbuilder_model::spatial::type_of(snapshot, *id).as_deref() == Some(types::TERRAIN);
        for (mesh, look) in crate::mesh::colored(snapshot, &library, *id).unwrap_or_default() {
            put(*id, &mesh, look, if ground { SUNK } else { 0.0 });
        }
    }
    for (id, mesh) in &seen.bodies {
        for (color, part) in archbuilder_model::link::by_color(mesh) {
            let [r, g, b, opacity] = color.unwrap_or([0.7, 0.7, 0.7, 1.0]);
            let look = Look {
                color: [r, g, b],
                opacity,
                covering: None,
            };
            put(*id, &part, look, 0.0);
        }
    }
    Some(Scene {
        mesh: TriMesh::new(positions, triangles, &Limits::DEFAULT).ok()?,
        skins,
        skin_of,
        lamps: Vec::new(),
        sun: archbuilder_model::sun::toward(Coordinates::of(snapshot).true_north, &seen.look.sun),
        section: seen.section,
        sky: false,
        air: crate::photo::Air::default(),
    })
}

/// The whole number of pixels nearest to `count`, at least one.
fn pixels(count: f64) -> u32 {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to what a picture can have"
    )]
    let whole = count.round().clamp(1.0, 20_000.0) as u32;
    whole
}

/// The part of the drawing from `lo` to `hi`, wide enough for `figures` too.
fn around(
    seen: &Seen,
    figures: &[Figure],
    (mut lo, mut hi): ([f64; 2], [f64; 2]),
) -> ([f64; 2], [f64; 2]) {
    for corner in figures.iter().flat_map(Figure::corners) {
        let d = [0, 1, 2].map(|k: usize| corner[k] - seen.origin[k]);
        let [x, y, z] = seen
            .axes
            .map(|a| a.iter().zip(&d).map(|(a, d)| a * d).sum::<f64>());
        let zoom = match seen.eye {
            // What stands at the side of the eye or behind it widens nothing.
            Some(eye) if z > eye * 0.5 => continue,
            Some(eye) => eye / (eye - z),
            None => 1.0,
        };
        for (k, v) in [x * zoom, y * zoom].into_iter().enumerate() {
            lo[k] = lo[k].min(v);
            hi[k] = hi[k].max(v);
        }
    }
    (lo, hi)
}

/// The picture of the 3D view record `view` over the part of its drawing from `lo` to `hi`, in
/// the coordinates of the drawing, with at most `most` pixels; `scale` is that of the view.
/// `None` for another view and for one that shows nothing.
pub(crate) fn of_view(
    snapshot: &Snapshot,
    view: &Arc<Object>,
    (lo, hi): ([f64; 2], [f64; 2]),
    scale: f64,
    most: u32,
) -> Option<(Placed, Arc<Bitmap>)> {
    let sized = |lo: [f64; 2], hi: [f64; 2]| (hi[0] - lo[0], hi[1] - lo[1]);
    let (w, h) = sized(lo, hi);
    if !(w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite()) {
        return None;
    }
    // The drawing is made anew only when what it reads changed, and so is the picture.
    let drawing = pictorial::build_pictorial(snapshot, view, &arc_base::Cancel::new())?;
    let seen = pictorial::seen(snapshot, view, |_| false)?;
    let figures = if seen.look.entourage {
        entourage::figures(snapshot, seen.axes[0], seen.section)
    } else {
        Vec::new()
    };
    let (lo, hi) = around(&seen, &figures, (lo, hi));
    let (w, h) = sized(lo, hi);
    let known = MADE.lock().ok().and_then(|all| {
        all.iter()
            .find(|m| {
                m.view == view.id
                    && m.most == most
                    && m.figures == figures
                    && Arc::ptr_eq(&m.drawing, &drawing)
            })
            .map(|m| m.picture.clone())
    });
    let picture = match known {
        Some(picture) => picture,
        None => {
            let picture = Arc::new(draw(snapshot, view, (lo, [w, h]), scale, most, &figures)?);
            if let Ok(mut all) = MADE.lock() {
                all.retain(|m| !(m.view == view.id && m.most == most));
                if all.len() >= KEPT {
                    all.remove(0);
                }
                all.push(Made {
                    view: view.id,
                    drawing,
                    most,
                    figures,
                    picture: picture.clone(),
                });
            }
            picture
        }
    };
    let corners = [lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]];
    let vertices = corners
        .iter()
        .map(|p| PolylineVertex::new(Point2::new(p[0], p[1]), 0.0))
        .collect();
    let image = Placed {
        path: String::new(),
        boundary: Polyline2::new(vertices, true).ok()?,
        position: Point2::new(lo[0], lo[1]),
        width: Vector2::new(w, 0.0),
        height: Vector2::new(0.0, h),
        adjust: Adjust {
            transparent: true,
            ..Adjust::default()
        },
    };
    Some((image, picture))
}

fn draw(
    snapshot: &Snapshot,
    view: &Arc<Object>,
    (lo, [w, h]): ([f64; 2], [f64; 2]),
    scale: f64,
    most: u32,
    figures: &[Figure],
) -> Option<Bitmap> {
    let seen = pictorial::seen(snapshot, view, |key| {
        matches!(
            key,
            types::FAMILY_INSERT | types::FOREIGN_ELEMENT | types::LINK
        )
    })?;
    let mut scene = scene(snapshot, &seen)?;
    if !figures.is_empty() {
        let look = (seen.look.white, PEOPLE_CLEAR);
        entourage::add(&mut scene, figures, seen.axes[0], look);
    }
    let fine = PIXELS_PER_MM * 1000.0 / scale;
    let per_meter = fine.min((f64::from(most) / (w * h)).sqrt());
    let size = (pixels(w * per_meter), pixels(h * per_meter));
    let [right, up, back] = seen.axes;
    let along =
        |x: f64, y: f64, z: f64| [0, 1, 2].map(|k: usize| right[k] * x + up[k] * y + back[k] * z);
    let from = |v: [f64; 3]| [0, 1, 2].map(|k: usize| seen.origin[k] + v[k]);
    let ray = |column: u32, row: u32| {
        let x = lo[0] + w * (f64::from(column) + 0.5) / f64::from(size.0);
        let y = lo[1] + h * (1.0 - (f64::from(row) + 0.5) / f64::from(size.1));
        match seen.eye {
            Some(eye) => {
                let way = along(x, y, -eye);
                let long = way.iter().map(|v| v * v).sum::<f64>().sqrt();
                let start = along(x * NEAR, y * NEAR, eye * (1.0 - NEAR));
                (from(start), way.map(|v| v / long))
            }
            None => (from(along(x, y, AWAY)), back.map(|v| -v)),
        }
    };
    let look = &seen.look;
    let part = |percent: u8| f64::from(percent) / 100.0;
    let shading = Shading {
        sky: look
            .sunlight
            .then(|| [part(look.strengths.sun), part(look.strengths.sky)]),
        shadow: if look.shadows {
            part(look.strengths.shadow)
        } else {
            0.0
        },
    };
    Bitmap::new(size.0, size.1, shaded(&scene, shading, size, ray))
}
