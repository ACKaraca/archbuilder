//! The scene of a photorealistic picture: the faces the open 3D view draws, with their colors and
//! images, and the lamps among the elements shown.

use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use arc_app::product::Product;
use arc_base::math::{Point3, Vector3};
use arc_base::{Cancel, Error, Limits, ObjectId, Result};
use arc_doc::{Object, Snapshot};
use arc_geom::view::{Projection, ViewFrame};
use arc_gpu::extract::{Extraction, Extractor};
use arc_gpu::{MeshItem, RenderItem};
use arc_mesh::TriMesh;
use archbuilder_io::photo::{Air, Cover, Lamp, Scene, Skin, Surface, View};
use archbuilder_model::family::loaded::Component;
use archbuilder_model::spatial;
use archbuilder_model::types::{COMPONENT, ROOM, is_element};

use crate::extract_insert::GLASS;

/// The extractors of the application, by the type of object they draw.
static EXTRACTORS: OnceLock<HashMap<String, Extractor>> = OnceLock::new();

/// Keeps the extractors of `product`: a picture shows what the viewport does.
pub fn keep_extractors(product: &Product) {
    EXTRACTORS.get_or_init(|| {
        let mut all = HashMap::new();
        for entry in product.extractors() {
            if let Ok(f) = entry.factory.create().downcast::<Extractor>() {
                all.extend(
                    entry
                        .types
                        .iter()
                        .map(|t| (t.clone(), Extractor::clone(&f))),
                );
            }
        }
        all
    });
}

/// What of the model a picture shows.
pub struct Shown {
    pub hidden: BTreeSet<ObjectId>,
    pub isolated: Option<BTreeSet<ObjectId>>,
    /// The unit vector toward the sun.
    pub sun: [f64; 3],
    pub section: Option<[[f64; 3]; 2]>,
    pub sky: bool,
    pub air: Air,
}

/// The camera of `frame`.
pub fn view(frame: &ViewFrame) -> View {
    let axis = |v: Vector3| [v.x, v.y, v.z];
    let (perspective, half) = match frame.projection() {
        Projection::Perspective { vertical_fov } => (true, (vertical_fov / 2.0).tan()),
        Projection::Orthographic { height } => (false, height / 2.0),
    };
    // Without perspective the picture begins where the viewport's does, not at the eye.
    let eye = if perspective {
        frame.eye()
    } else {
        frame.eye() + frame.forward() * frame.near()
    };
    View {
        eye: [eye.x, eye.y, eye.z],
        axes: [axis(frame.forward()), axis(frame.right()), axis(frame.up())],
        half,
        perspective,
        around: false,
    }
}

/// The faces put together.
#[derive(Default)]
struct Faces {
    positions: Vec<Point3>,
    triangles: Vec<[u32; 3]>,
    skins: Vec<Skin>,
    skin_of: Vec<u32>,
}

impl Faces {
    /// Adds the instances of `item`, whose mesh is `mesh` with positions relative to `origin`.
    fn add(
        &mut self,
        (mesh, origin): (&TriMesh, Point3),
        item: &MeshItem,
        (cover, lamp): (Option<&Cover>, bool),
    ) {
        for instance in &item.instances {
            let c = instance.color;
            // Vertices and skins are counted with 32 bits; the mesh refuses more triangles.
            let (Ok(first), Ok(skin)) = (
                u32::try_from(self.positions.len()),
                u32::try_from(self.skins.len()),
            ) else {
                return;
            };
            // The screen draws panes solid; light goes through them.
            let pane = cover.is_none() && c == GLASS;
            self.skins.push(Skin {
                color: [c.r, c.g, c.b].map(|v| f64::from(v).clamp(0.0, 1.0)),
                opacity: if pane { 0.2 } else { f64::from(c.a) },
                cover: cover.cloned(),
                lamp,
                surface: Some(Surface {
                    roughness: f64::from(instance.finish.roughness),
                    metallic: f64::from(instance.finish.metallic),
                    emission: f64::from(instance.finish.emission),
                }),
            });
            let rows = instance.transform.map(|r| r.map(f64::from));
            self.positions.extend(mesh.positions().iter().map(|p| {
                let p = p - origin;
                let [x, y, z] = rows.map(|[x, y, z, t]| x * p.x + y * p.y + z * p.z + t);
                item.origin + Vector3::new(x, y, z)
            }));
            for t in mesh.triangles() {
                self.triangles.push(t.map(|i| first.saturating_add(i)));
                self.skin_of.push(skin);
            }
        }
    }

    /// The box around the vertices from `first` on.
    fn around(&self, first: usize) -> Option<[[f64; 3]; 2]> {
        let mut points = self.positions.get(first..)?.iter().map(|p| [p.x, p.y, p.z]);
        let start = points.next()?;
        Some(points.fold([start, start], |[lo, hi], p| {
            [
                [0, 1, 2].map(|k| f64::min(lo[k], p[k])),
                [0, 1, 2].map(|k| f64::max(hi[k], p[k])),
            ]
        }))
    }
}

/// The light of the lamp `object`, without its place; `None` for what gives no light.
fn lamp(snapshot: &Snapshot, object: &Object) -> Option<Lamp> {
    let component = Component::of(object)?;
    let light = archbuilder_model::electric::light(snapshot, &component)?;
    let turn = component.rotation + light.across();
    Some(Lamp {
        at: [0.0; 3],
        flux: light.flux,
        kelvin: light.kelvin,
        beam: light.beam,
        spread: light.spread.map(|s| (s, turn)),
    })
}

/// The scene of `snapshot` as `shown`.
///
/// # Errors
/// `base.cancelled`, and those of a mesh with too many triangles.
pub fn scene(snapshot: &Snapshot, shown: &Shown, stop: &AtomicBool) -> Result<Scene> {
    let cancel = &Cancel::new();
    let extractors = EXTRACTORS.get();
    let mut faces = Faces::default();
    let mut lamps = Vec::new();
    for (_, object) in snapshot.iter() {
        if stop.load(Ordering::Relaxed) {
            return Err(Error::new(arc_base::error::codes::CANCELLED));
        }
        let Some(key) = spatial::type_of(snapshot, object.id) else {
            continue;
        };
        let key = key.as_ref();
        // The colored bodies of rooms are signs, not things.
        if !is_element(key)
            || key == ROOM
            || shown.hidden.contains(&object.id)
            || shown
                .isolated
                .as_ref()
                .is_some_and(|l| !l.contains(&object.id))
        {
            continue;
        }
        let Some(extract) = extractors.and_then(|e| e.get(key)) else {
            continue;
        };
        // What the viewport cannot draw either is not in the picture.
        let Ok(extraction) = extract(snapshot, object, cancel) else {
            continue;
        };
        let light = (key == COMPONENT).then(|| lamp(snapshot, object)).flatten();
        let first = faces.positions.len();
        gather(&mut faces, extraction, light.is_some());
        if let Some((light, [lo, hi])) = light.zip(faces.around(first)) {
            let middle = |k: usize| f64::midpoint(lo[k], hi[k]);
            let z = if light.beam.is_some() {
                lo[2] - 0.01
            } else {
                middle(2)
            };
            lamps.push(Lamp {
                at: [middle(0), middle(1), z],
                ..light
            });
        }
    }
    Ok(Scene {
        mesh: TriMesh::new(faces.positions, faces.triangles, &Limits::DEFAULT)?,
        skins: faces.skins,
        skin_of: faces.skin_of,
        lamps,
        sun: shown.sun,
        section: shown.section,
        sky: shown.sky,
        air: shown.air.clone(),
    })
}

/// What is drawn of each element whose box the ray (a point and a direction) meets, as one mesh in
/// the project; none of those that `hidden` names.
pub fn meshes_on(
    snapshot: &Snapshot,
    hidden: &[ObjectId],
    (o, d): ([f64; 3], [f64; 3]),
) -> Vec<TriMesh> {
    let extractors = EXTRACTORS.get();
    let mut out = Vec::new();
    for (_, object) in snapshot.iter() {
        let Some(key) = spatial::type_of(snapshot, object.id) else {
            continue;
        };
        let key = key.as_ref();
        if !is_element(key) || key == ROOM || hidden.contains(&object.id) {
            continue;
        }
        let Some(extraction) = extractors
            .and_then(|e| e.get(key))
            .and_then(|extract| extract(snapshot, object, &Cancel::new()).ok())
        else {
            continue;
        };
        let mut faces = Faces::default();
        gather(&mut faces, extraction, false);
        let met = faces.around(0).is_some_and(|[lo, hi]| {
            let (mut near, mut far) = (f64::NEG_INFINITY, f64::INFINITY);
            for k in 0..3 {
                let (a, b) = ((lo[k] - o[k]) / d[k], (hi[k] - o[k]) / d[k]);
                if d[k].abs() > 1.0e-12 {
                    near = near.max(a.min(b));
                    far = far.min(a.max(b));
                } else if o[k] < lo[k] || o[k] > hi[k] {
                    return false;
                }
            }
            near <= far + 1.0e-9
        });
        if met && let Ok(mesh) = TriMesh::new(faces.positions, faces.triangles, &Limits::DEFAULT) {
            out.push(mesh);
        }
    }
    out
}

/// Adds the faces of `extraction`.
fn gather(faces: &mut Faces, extraction: Extraction, lamp: bool) {
    // The handles of an extraction are given in the order its meshes were added.
    let mut again = Extraction::default();
    let meshes: Vec<_> = extraction
        .geometries
        .into_iter()
        .map(|(mesh, origin)| again.add_geometry(mesh, origin))
        .collect();
    let mesh = |item: &MeshItem| {
        let at = meshes.iter().position(|id| *id == item.geometry)?;
        again
            .geometries
            .get(at)
            .map(|(mesh, origin)| (mesh, *origin))
    };
    for item in &extraction.items {
        match item {
            RenderItem::Mesh(item) => {
                if let Some(mesh) = mesh(item) {
                    faces.add(mesh, item, (None, lamp));
                }
            }
            RenderItem::Surface(surface) => {
                if let Some(mesh) = mesh(&surface.mesh) {
                    let o = surface.mesh.origin;
                    let cover = Cover {
                        pixels: std::sync::Arc::clone(&surface.pixels),
                        place: surface.place.map(|r| r.map(f64::from)),
                        origin: [o.x, o.y, o.z],
                    };
                    faces.add(mesh, &surface.mesh, (Some(&cover), lamp));
                }
            }
            _ => {}
        }
    }
}
