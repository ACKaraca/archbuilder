//! Mesh export: the triangles of the elements of a document as OBJ with its MTL, binary STL or
//! glTF 2.0 (JSON or GLB), written by `arc-io-mesh`. Nothing is stored; every solid is derived
//! from the records the way the viewport derives it, so the file shows what the model shows.
//!
//! Each element is one object (OBJ), one node (glTF) or a part of the one solid (STL binary);
//! its name is the element's name and its identifier, and a glTF node also carries them as
//! `extras`. A mesh cannot carry parameters, types, layers, quantities or relations, nor the
//! elements without a body; the loss report names each of those.
//!
//! No function in this crate panics; a solid that cannot be derived or meshed is reported and the
//! export goes on with the rest.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use arc_base::math::{Point3, Vector3};
use arc_base::{Cancel, Error, Limits, ObjectId, Result, Tolerance};
use arc_doc::{Object, Snapshot};
use arc_geom::Polyhedron;
use arc_io_common::loss::{
    Argument, Direction, LossHeader, LossItem, LossReport, LossSummary, Reason,
};
use arc_io_mesh::{
    AlphaMode, Encoding, ImageSource, Material, MeshGroup, MeshPart, MeshScene, Node, Preserved,
    TextureMap, Transform, WriteOptions, WriteOutput, gltf, obj, stl,
};
use arc_mesh::{AttributeKey, Channel, NormalWeighting, TriMesh};
use archbuilder_model::cleanup::{self, PieceClass};
use archbuilder_model::element_type::{Layers, TypeKind, type_of};
use archbuilder_model::family::def::{Detail, ViewKind};
use archbuilder_model::insert::{self, Insert, Role};
use archbuilder_model::material::{Library, element_material, part_material};
use archbuilder_model::stair_frame::Build;
use archbuilder_model::texture::{self, Covering};
use archbuilder_model::types::{
    BEAM, BEAM_SYSTEM, CEILING, COLUMN, COMPONENT, CONNECTION, DOOR, DORMER, ELEVATOR, FLOOR,
    FLOOR_EDGE, FOUNDATION, RAILING, RAMP, REBAR, REFERENCE_PLANE, ROOF, ROOF_EDGE, ROOF_EXTRUSION,
    ROOM, SELECTION_SET, STAIR, TRUSS, WALL, WINDOW, WORK_PLANE,
};
use archbuilder_model::wall::Wall;
use archbuilder_model::{spatial, types};

use crate::error::reasons;

/// The format of a mesh file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeshFormat {
    /// Wavefront OBJ, with an MTL material library beside it.
    Obj,
    /// Binary STL: one solid for all elements, without names or colors.
    Stl,
    /// glTF 2.0 JSON with its buffer embedded.
    Gltf,
    /// glTF 2.0 in one binary container.
    Glb,
    /// `OpenUSD` text.
    Usda,
    /// STEP: solids with plane faces.
    Step,
}

impl MeshFormat {
    /// The format a file extension names, ignoring case.
    #[must_use]
    pub fn of_extension(extension: &str) -> Option<Self> {
        match extension.to_ascii_lowercase().as_str() {
            "obj" => Some(Self::Obj),
            "stl" => Some(Self::Stl),
            "gltf" => Some(Self::Gltf),
            "glb" => Some(Self::Glb),
            "usda" | "usd" => Some(Self::Usda),
            "step" | "stp" => Some(Self::Step),
            _ => None,
        }
    }

    /// The name of the format in a loss report.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Obj => "obj",
            Self::Stl => "stl",
            Self::Gltf | Self::Glb => "gltf",
            Self::Usda => "usd",
            Self::Step => "step",
        }
    }

    const fn is_gltf(self) -> bool {
        matches!(self, Self::Gltf | Self::Glb)
    }

    /// Whether the file holds nodes with linear colors instead of plain meshes.
    const fn has_nodes(self) -> bool {
        self.is_gltf() || matches!(self, Self::Usda)
    }

    const fn records_unit(self) -> bool {
        self.has_nodes() || matches!(self, Self::Step)
    }

    /// Whether the images over the materials go along.
    const fn has_images(self) -> bool {
        self.is_gltf() || matches!(self, Self::Obj)
    }
}

/// The unit coordinates are written in. glTF is always in meters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Unit {
    /// Meters, the unit of the model.
    #[default]
    Meter,
    /// Centimeters.
    Centimeter,
    /// Millimeters.
    Millimeter,
    /// International feet.
    Foot,
    /// International inches.
    Inch,
}

impl Unit {
    /// How many of this unit make a meter.
    #[must_use]
    pub const fn per_meter(self) -> f64 {
        match self {
            Self::Meter => 1.0,
            Self::Centimeter => 100.0,
            Self::Millimeter => 1000.0,
            Self::Foot => 1.0 / 0.3048,
            Self::Inch => 1.0 / 0.0254,
        }
    }

    /// How many meters it has.
    #[must_use]
    pub const fn meters(self) -> f64 {
        match self {
            Self::Meter => 1.0,
            Self::Centimeter => 0.01,
            Self::Millimeter => 0.001,
            Self::Foot => 0.3048,
            Self::Inch => 0.0254,
        }
    }
}

/// What the caller decides about a mesh export.
#[derive(Debug, Clone)]
pub struct MeshOptions {
    /// The format.
    pub format: MeshFormat,
    /// The unit of the coordinates.
    pub unit: Unit,
    /// The only elements to write; `None` writes the whole model.
    pub only: Option<BTreeSet<ObjectId>>,
    /// Elements to leave out: the ones a caller's view does not show.
    pub hidden: BTreeSet<ObjectId>,
    /// One object for the whole model, split only by material, instead of one per element.
    pub merge: bool,
    /// Whether materials (colors) are written.
    pub materials: bool,
    /// The name of the MTL file the OBJ names in its `mtllib` statement.
    pub mtl_name: String,
    /// The originating system of the loss report.
    pub application: String,
    /// The time stamp of the loss report, an ISO 8601 date and time.
    pub timestamp: String,
    /// The file name of the loss report.
    pub file_name: String,
    /// The limits of the meshes.
    pub limits: Limits,
    /// Cancels the export between elements.
    pub cancel: Cancel,
}

impl Default for MeshOptions {
    fn default() -> Self {
        Self {
            format: MeshFormat::Obj,
            unit: Unit::Meter,
            only: None,
            hidden: BTreeSet::new(),
            merge: false,
            materials: true,
            mtl_name: String::new(),
            application: String::new(),
            timestamp: String::new(),
            file_name: String::new(),
            limits: Limits::DEFAULT,
            cancel: Cancel::new(),
        }
    }
}

/// A finished mesh export.
#[derive(Debug, Clone)]
pub struct MeshExport {
    /// The bytes of the file.
    pub bytes: Vec<u8>,
    /// The bytes of the MTL library of an OBJ file with materials.
    pub mtl: Option<Vec<u8>>,
    /// The images the MTL library names, by their file names; a glTF file holds its own.
    pub images: Vec<(String, Vec<u8>)>,
    /// The elements written.
    pub elements: usize,
    /// The triangles written.
    pub triangles: usize,
    /// The bounding box of the written positions, in the unit of the file.
    pub bounds: Option<[[f64; 3]; 2]>,
    /// The loss report: the writer's items and what a mesh cannot carry.
    pub report: LossReport,
}

/// The materials: a stable name, the color as linear RGB and the opacity. The names are
/// identifiers, not messages, so a file reads the same in every language.
const MATERIALS: [(&str, [f32; 3], f32); 34] = [
    ("terrain", [0.52, 0.45, 0.32], 1.0),
    ("structure.concrete", [0.55, 0.55, 0.53], 1.0),
    ("structure.steel", [0.35, 0.40, 0.48], 1.0),
    ("structure.timber", [0.60, 0.42, 0.22], 1.0),
    ("wall.core", [0.62, 0.58, 0.50], 1.0),
    ("wall.finish", [0.80, 0.77, 0.70], 1.0),
    ("wall.layer", [0.72, 0.66, 0.46], 1.0),
    ("wall", [0.62, 0.58, 0.50], 1.0),
    ("curtain.glass", [0.45, 0.68, 0.80], 0.35),
    ("curtain.panel", [0.70, 0.70, 0.68], 1.0),
    ("curtain.frame", [0.28, 0.30, 0.33], 1.0),
    ("door.leaf", [0.45, 0.27, 0.12], 1.0),
    ("door.handle", [0.85, 0.70, 0.20], 1.0),
    ("window.glass", [0.45, 0.72, 0.92], 0.35),
    ("insert.frame", [0.80, 0.78, 0.72], 1.0),
    ("insert.surround", [0.88, 0.86, 0.81], 1.0),
    ("floor", [0.60, 0.70, 0.80], 1.0),
    ("floor_edge", [0.62, 0.62, 0.60], 1.0),
    ("roof", [0.62, 0.28, 0.20], 1.0),
    ("roof.fascia", [0.80, 0.78, 0.72], 1.0),
    ("roof.gutter", [0.45, 0.48, 0.52], 1.0),
    ("dormer.wall", [0.78, 0.74, 0.68], 1.0),
    ("dormer.roof", [0.55, 0.30, 0.25], 1.0),
    ("ceiling", [0.86, 0.82, 0.72], 1.0),
    ("stair", [0.72, 0.70, 0.66], 1.0),
    ("railing", [0.25, 0.27, 0.30], 1.0),
    ("ramp", [0.72, 0.70, 0.66], 1.0),
    ("elevator.car", [0.55, 0.58, 0.62], 1.0),
    ("family.component", [0.7, 0.68, 0.62], 1.0),
    ("service.duct", [0.45, 0.55, 0.65], 1.0),
    ("service.pipe", [0.40, 0.45, 0.50], 1.0),
    ("service.tray", [0.55, 0.50, 0.40], 1.0),
    ("service.conduit", [0.50, 0.50, 0.55], 1.0),
    ("generic", [0.70, 0.70, 0.70], 1.0),
];

/// The solids of one element, each with the material it is drawn with.
type Bodies = Vec<(Cow<'static, str>, Polyhedron)>;

/// The kinds that have a body, in the order they are written.
const BODY_KINDS: [&str; 24] = [
    CONNECTION,
    REBAR,
    BEAM_SYSTEM,
    TRUSS,
    FOUNDATION,
    types::TERRAIN,
    COLUMN,
    BEAM,
    types::RUN,
    WALL,
    DOOR,
    WINDOW,
    FLOOR,
    FLOOR_EDGE,
    ROOF,
    ROOF_EXTRUSION,
    ROOF_EDGE,
    DORMER,
    CEILING,
    STAIR,
    RAMP,
    RAILING,
    ELEVATOR,
    COMPONENT,
];

/// The kinds that are not geometry, with what the report says of each: rooms are volumes of air,
/// the others are drawing aids and lists.
const BODYLESS: [&str; 14] = [
    types::MASS,
    types::LINK,
    types::UNDERLAY,
    types::PAD,
    types::PROPERTY_LINE,
    types::SITE_REGION,
    types::SEPARATION,
    types::AREA,
    types::ANNOTATION,
    ROOM,
    types::GRID,
    REFERENCE_PLANE,
    WORK_PLANE,
    SELECTION_SET,
];

/// An element with its meshes.
struct Entry {
    id: Option<ObjectId>,
    key: &'static str,
    label: String,
    parts: Vec<(Cow<'static, str>, TriMesh)>,
}

/// A loss of the export, before it is a report item.
struct Loss {
    reason: Reason,
    kind: String,
    object: Option<ObjectId>,
    name: String,
    count: i64,
}

fn name_of(object: &Object) -> String {
    types::text(&object.values, 0)
        .unwrap_or_default()
        .to_owned()
}

/// The name of an element in the file: its name and its identifier. The characters an OBJ name
/// cannot hold (comment, continuation, line breaks) become underscores.
fn label(name: &str, id: ObjectId) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if matches!(c, '#' | '\\') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    // An element without a name starts with its identifier: an OBJ name has no space at its ends.
    format!("{} [{id}]", clean.trim()).trim().to_owned()
}

fn curtain_material(class: archbuilder_model::curtain::Class) -> &'static str {
    use archbuilder_model::curtain::Class;
    match class {
        Class::Glass => "curtain.glass",
        Class::Solid => "curtain.panel",
        Class::Mullion | Class::Frame => "curtain.frame",
        Class::Leaf => "door.leaf",
        Class::Handle => "door.handle",
    }
}

/// The panels and bars of a glass roof or a cladding.
fn skin(snapshot: &Snapshot, object: &Object) -> Bodies {
    archbuilder_model::skin::Skin::of(snapshot, object)
        .unwrap_or_default()
        .pieces
        .into_iter()
        .map(|p| (curtain_material(p.class).into(), p.solid))
        .collect()
}

fn insert_material(role: Role, window: bool) -> &'static str {
    match role {
        Role::Frame => "insert.frame",
        Role::Panel => "door.leaf",
        Role::Glass if window => "window.glass",
        Role::Glass => "window.glass",
        Role::Handle => "door.handle",
        Role::Surround => "insert.surround",
    }
}

fn storey_elevation(snapshot: &Snapshot, object: &Object) -> f64 {
    object
        .header
        .owner
        .and_then(|id| spatial::get(snapshot, id))
        .map_or(0.0, |s| spatial::storey_elevation(snapshot, &s))
}

/// Whether the ray meets the box between `lo` and `hi`.
fn enters(lo: [f64; 3], hi: [f64; 3], origin: [f64; 3], direction: [f64; 3]) -> bool {
    let (mut near, mut far) = (0.0_f64, f64::INFINITY);
    for k in 0..3 {
        if direction[k] == 0.0 {
            if origin[k] < lo[k] || origin[k] > hi[k] {
                return false;
            }
            continue;
        }
        let (a, b) = (
            (lo[k] - origin[k]) / direction[k],
            (hi[k] - origin[k]) / direction[k],
        );
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    near <= far
}

/// Where the ray crosses a triangle, as a multiple of `direction`; `None` when it misses it.
fn crossing([a, b, c]: [Point3; 3], origin: Point3, direction: Vector3) -> Option<f64> {
    let (u, v) = (b - a, c - a);
    let p = direction.cross(&v);
    let det = u.dot(&p);
    if det == 0.0 {
        return None;
    }
    let s = origin - a;
    let q = s.cross(&u);
    let (x, y, t) = (s.dot(&p) / det, direction.dot(&q) / det, v.dot(&q) / det);
    (x >= 0.0 && y >= 0.0 && x + y <= 1.0 && t >= 0.0).then_some(t)
}

/// The box around the bodies of an element, lowest and highest corner; `None` without a body.
type Extent = Option<([f64; 3], [f64; 3])>;

/// The boxes of the elements of one state of the document.
static EXTENTS: Mutex<Option<(Snapshot, HashMap<ObjectId, Extent>)>> = Mutex::new(None);

/// The solids of the element `id`, none for one without a body.
fn solids_of(snapshot: &Snapshot, id: ObjectId) -> Bodies {
    spatial::get(snapshot, id)
        .zip(spatial::type_of(snapshot, id))
        .and_then(|(object, key)| bodies(snapshot, &key, &object).ok().flatten())
        .unwrap_or_default()
}

fn extent(snapshot: &Snapshot, id: ObjectId) -> Extent {
    solids_of(snapshot, id)
        .iter()
        .map(|(_, solid)| {
            let b = solid.bounding_box();
            let (lo, hi) = (b.min(), b.max());
            ([lo.x, lo.y, lo.z], [hi.x, hi.y, hi.z])
        })
        .reduce(|(lo, hi), (l, h)| {
            (
                [0, 1, 2].map(|k: usize| lo[k].min(l[k])),
                [0, 1, 2].map(|k: usize| hi[k].max(h[k])),
            )
        })
}

/// Those of `candidates` whose box the ray enters. The bodies of a large project take about a
/// second to derive, so the boxes are derived on all processors and kept until the document changes.
fn on_ray(
    snapshot: &Snapshot,
    candidates: &[ObjectId],
    origin: [f64; 3],
    direction: [f64; 3],
) -> Vec<ObjectId> {
    let mut kept = EXTENTS
        .lock()
        .ok()
        .and_then(|mut held| held.take())
        .filter(|(of, _)| of.ptr_eq(snapshot))
        .map(|(_, boxes)| boxes)
        .unwrap_or_default();
    let missing: Vec<ObjectId> = candidates
        .iter()
        .copied()
        .filter(|id| !kept.contains_key(id))
        .collect();
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let next = AtomicUsize::new(0);
    let derive = || {
        let mut out = Vec::new();
        while let Some(id) = missing.get(next.fetch_add(1, Ordering::Relaxed)) {
            out.push((*id, extent(snapshot, *id)));
        }
        out
    };
    let found: Vec<(ObjectId, Extent)> = std::thread::scope(|scope| {
        let helpers = if missing.len() < 64 { 0 } else { threads - 1 };
        let running: Vec<_> = (0..helpers).map(|_| scope.spawn(derive)).collect();
        let mut out = derive();
        for helper in running {
            out.extend(helper.join().unwrap_or_default());
        }
        out
    });
    kept.extend(found);
    let entered = candidates
        .iter()
        .copied()
        .filter(|id| {
            kept.get(id)
                .copied()
                .flatten()
                .is_some_and(|(lo, hi)| enters(lo, hi, origin, direction))
        })
        .collect();
    if let Ok(mut held) = EXTENTS.lock() {
        *held = Some((snapshot.clone(), kept));
    }
    entered
}

/// The element of `candidates` whose body the ray from `origin` along `direction` enters first,
/// with the distance as a multiple of `direction`. A candidate without a body is passed over.
#[must_use]
pub fn first_hit(
    snapshot: &Snapshot,
    candidates: &[ObjectId],
    origin: [f64; 3],
    direction: [f64; 3],
) -> Option<(ObjectId, f64)> {
    let mut best: Option<(ObjectId, f64)> = None;
    for id in on_ray(snapshot, candidates, origin, direction) {
        for (_, solid) in solids_of(snapshot, id) {
            let Ok(mesh) = mesh_of(&solid, 1.0, &Limits::DEFAULT) else {
                continue;
            };
            let points = mesh.positions();
            for t in mesh.triangles() {
                let [Some(a), Some(b), Some(c)] = t.map(|k| points.get(k as usize)) else {
                    continue;
                };
                if let Some(at) = crossing([*a, *b, *c], origin.into(), direction.into())
                    && best.is_none_or(|(_, d)| at < d)
                {
                    best = Some((id, at));
                }
            }
        }
    }
    best
}

/// The solids of `object`, which is of the kind `key`. `Ok(None)` for a record that is not
/// readable (nothing to draw, as in the viewport).
#[allow(
    clippy::too_many_lines,
    clippy::cognitive_complexity,
    reason = "one arm for each kind with a body"
)]
fn bodies(snapshot: &Snapshot, key: &str, object: &Object) -> Result<Option<Bodies>> {
    let mut out: Bodies = Vec::new();
    match key {
        WALL => {
            let Some(wall) = Wall::of(snapshot, object) else {
                return Ok(None);
            };
            let _ = wall;
            if let Some(curtain) = archbuilder_model::curtain::Derived::of(snapshot, object) {
                for piece in curtain.solids()? {
                    out.push((curtain_material(piece.class).into(), piece.solid));
                }
                return Ok(Some(out));
            }
            let pieces = cleanup::wall_pieces(snapshot, object)
                .and_then(Result::ok)
                .filter(|p| !p.is_empty());
            match pieces {
                Some(pieces) => {
                    for piece in pieces {
                        let material = match piece.class {
                            PieceClass::Core => "wall.core",
                            PieceClass::Finish => "wall.finish",
                            PieceClass::Other => "wall.layer",
                        };
                        out.push((material.into(), piece.solid));
                    }
                }
                None => match insert::wall_solid(snapshot, object) {
                    Some(solid) => out.push(("wall".into(), solid?)),
                    None => return Ok(None),
                },
            }
            out.extend(skin(snapshot, object));
        }
        DOOR | WINDOW => {
            let Some(host) = object
                .header
                .owner
                .and_then(|id| spatial::get(snapshot, id))
            else {
                return Ok(None);
            };
            let (Some(item), Some(wall)) =
                (Insert::of(snapshot, object), Wall::of(snapshot, &host))
            else {
                return Ok(None);
            };
            let elevation = storey_elevation(snapshot, &host);
            for (role, solid) in insert::pieces(&wall, elevation, &item)? {
                out.push((insert_material(role, key == WINDOW).into(), solid));
            }
        }
        FLOOR => {
            let Some(floor) = archbuilder_model::floor::Derived::of(snapshot, object) else {
                return Ok(None);
            };
            let solid = match cleanup::floor_solid(snapshot, object) {
                Some(Ok(solid)) => solid,
                _ => floor.solid()?,
            };
            out.push(("floor".into(), solid));
        }
        FLOOR_EDGE => {
            let Some(derived) = archbuilder_model::floor_edge::Derived::of(snapshot, object) else {
                return Ok(None);
            };
            if let Some(solid) = derived.solid()? {
                out.push(("floor_edge".into(), solid));
            }
        }
        ROOF => {
            let Ok(derived) = archbuilder_model::roof::Derived::of(snapshot, object) else {
                return Ok(None);
            };
            out.extend(skin(snapshot, object));
            if out.is_empty() {
                out.push(("roof".into(), derived.solid_cut()?.0));
            }
        }
        ROOF_EXTRUSION => {
            let Ok(derived) = archbuilder_model::roof_extrusion::Derived::of(snapshot, object)
            else {
                return Ok(None);
            };
            out.extend(skin(snapshot, object));
            if out.is_empty() {
                out.push(("roof".into(), derived.solid()?));
            }
        }
        ROOF_EDGE => {
            let Some(derived) = archbuilder_model::roof_edge::Derived::of(snapshot, object) else {
                return Ok(None);
            };
            if let Some(solid) = derived.solid()? {
                let material = match derived.element.role {
                    archbuilder_model::roof_edge::Role::Fascia => "roof.fascia",
                    archbuilder_model::roof_edge::Role::Gutter => "roof.gutter",
                };
                out.push((material.into(), solid));
            }
        }
        types::TERRAIN => {
            let Ok(solid) = archbuilder_model::topo::solid(snapshot, object) else {
                return Ok(None);
            };
            out.push(("terrain".into(), solid));
        }
        DORMER => {
            use archbuilder_model::dormer::PartKind;
            let Ok(derived) = archbuilder_model::dormer::Derived::of(snapshot, object) else {
                return Ok(None);
            };
            for (kind, solid) in derived.parts {
                let material = match kind {
                    PartKind::Roof => "dormer.roof",
                    PartKind::Front | PartKind::Cheek => "dormer.wall",
                    PartKind::Frame => "insert.frame",
                    PartKind::Glass => "window.glass",
                };
                out.push((material.into(), solid));
            }
        }
        CEILING => {
            let Some(shared) = spatial::get(snapshot, object.id) else {
                return Ok(None);
            };
            let Some(derived) = archbuilder_model::ceiling::derived(snapshot, &shared) else {
                return Ok(None);
            };
            out.push(("ceiling".into(), derived.solid()?));
        }
        STAIR => {
            let Some(placed) = archbuilder_model::stair::Placed::of(snapshot, object) else {
                return Ok(None);
            };
            let Ok(layout) = &placed.layout else {
                return Ok(None);
            };
            if layout.stair.build.framed() {
                let [carrying, boards] = layout.framed_solids(placed.base)?;
                out.extend(carrying.into_iter().map(|s| ("stair".into(), s)));
                out.extend(boards.into_iter().map(|s| ("treads".into(), s)));
            } else {
                let solids = layout.solids(placed.base)?.into_iter();
                out.extend(solids.map(|s| ("stair".into(), s)));
            }
            out.extend(
                layout
                    .railing_solids(placed.base)?
                    .into_iter()
                    .map(|s| ("railing".into(), s)),
            );
        }
        RAMP => {
            let Some(placed) = archbuilder_model::ramp::Placed::of(snapshot, object) else {
                return Ok(None);
            };
            let Ok(layout) = &placed.layout else {
                return Ok(None);
            };
            out.push(("ramp".into(), layout.solid(placed.base)?));
        }
        RAILING => {
            let Ok(derived) = archbuilder_model::railing::Derived::of(snapshot, object) else {
                return Ok(None);
            };
            out.extend(derived.solids()?.into_iter().map(|s| ("railing".into(), s)));
        }
        COMPONENT => {
            // The solids a family shows in 3D, each named by its slot until `dress`.
            let Some(component) = archbuilder_model::family::loaded::Component::of(object) else {
                return Ok(None);
            };
            let placed = archbuilder_model::family::loaded::place(snapshot, &component)?;
            // The shared nested children are elements of their own; a mesh has no aggregation, so
            // they go with their parent.
            let shared = placed.shared.into_iter().flat_map(|c| c.solids);
            out.extend(
                placed
                    .solids
                    .into_iter()
                    .chain(shared)
                    .filter(|s| s.shown.at(Detail::High, ViewKind::ThreeD))
                    .map(|s| (Cow::Owned(s.material), s.solid)),
            );
        }
        COLUMN | BEAM | FOUNDATION | BEAM_SYSTEM | TRUSS | REBAR | CONNECTION => {
            use archbuilder_model::profile::Material;
            let Some(body) = archbuilder_model::structural::body(snapshot, object) else {
                return Ok(None);
            };
            let material = match body.section.class {
                Material::Concrete => "structure.concrete",
                Material::Steel | Material::Aluminium => "structure.steel",
                Material::Timber => "structure.timber",
            };
            out.extend(body.solids.into_iter().map(|s| (material.into(), s)));
        }
        types::RUN => {
            let Some(d) = archbuilder_model::run::derived(snapshot, object) else {
                return Ok(None);
            };
            let material = match d.run.domain {
                archbuilder_model::run::Domain::Duct => "service.duct",
                archbuilder_model::run::Domain::Pipe => "service.pipe",
                archbuilder_model::run::Domain::Tray => "service.tray",
                archbuilder_model::run::Domain::Conduit => "service.conduit",
            };
            let mut solids = d.run.solids(d.base)?;
            solids.extend(archbuilder_model::fabrication::extras(snapshot, d.id)?);
            out.extend(solids.into_iter().map(|s| (material.into(), s)));
        }
        ELEVATOR => {
            let Some(derived) = archbuilder_model::elevator::derived(snapshot, object) else {
                return Ok(None);
            };
            let solids = derived.solids()?.into_iter();
            out.extend(solids.map(|s| ("elevator.car".into(), s)));
        }
        _ => return Ok(None),
    }
    Ok(Some(out))
}

/// The materials a file can name besides [`MATERIALS`]: the document's materials, by the name
/// written in the file.
type Shades = BTreeMap<String, Look>;

/// How a material looks: its shading color, its opacity and the texture over it.
#[derive(Clone)]
pub(crate) struct Look {
    pub(crate) color: [f32; 3],
    pub(crate) opacity: f32,
    pub(crate) covering: Option<Covering>,
}

/// The look of the material `name` of a file.
fn look_of(name: &str, shades: &Shades) -> Look {
    shades.get(name).cloned().unwrap_or_else(|| {
        let (color, opacity) = MATERIALS
            .iter()
            .find(|(n, _, _)| *n == name)
            .map_or(([0.7; 3], 1.0), |&(_, c, a)| (c, a));
        Look {
            color,
            opacity,
            covering: None,
        }
    })
}

/// The name a material of the document takes in the file (no spaces, which OBJ cannot hold).
fn material_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_whitespace() || c.is_control() || matches!(c, '#' | '\\') {
                '_'
            } else {
                c
            }
        })
        .collect();
    format!("material.{clean}")
}

/// Renames the parts of a layered element to the materials of its layers, where the document has
/// a material of that name: each piece of a wall by its own layer, a floor, roof or ceiling by
/// the outer layer of its type. An element of one material takes that, but for its railings.
fn dress(
    snapshot: &Snapshot,
    key: &str,
    object: &Object,
    library: &Library,
    shades: &mut Shades,
    bodies: &mut Bodies,
) {
    let mut named = |part: &mut Cow<'static, str>, layer: &str| {
        if let Some(name) = shaded(snapshot, library, shades, layer) {
            *part = Cow::Owned(name);
        }
    };
    if key == COMPONENT {
        for (part, _) in bodies.iter_mut() {
            let slot = std::mem::replace(part, "family.component".into());
            named(part, &part_material(object, &slot));
        }
        return;
    }
    if types::material_slot(key).is_some() {
        let own = element_material(snapshot, key, object);
        for (part, _) in bodies.iter_mut().filter(|(p, _)| p != "railing") {
            if part == "treads" {
                named(part, Build::treads_of(&object.values, &own));
            } else {
                named(part, &own);
            }
        }
        return;
    }
    let kind = match key {
        WALL => {
            // The pieces come in the order of `bodies`: one part for each cleaned piece.
            let Some(pieces) = cleanup::wall_pieces(snapshot, object)
                .and_then(Result::ok)
                .filter(|p| p.len() == bodies.len())
            else {
                return;
            };
            for (piece, (part, _)) in pieces.iter().zip(bodies) {
                if let Some(layer) =
                    cleanup::layer_materials_in(snapshot, object, piece.segment).get(piece.layer)
                {
                    named(part, layer);
                }
            }
            return;
        }
        FLOOR => TypeKind::Floor,
        ROOF | ROOF_EXTRUSION => TypeKind::Roof,
        CEILING => TypeKind::Ceiling,
        _ => return,
    };
    let outer = type_of(snapshot, kind, &object.values)
        .and_then(|t| Layers::from_values(&t.values))
        .and_then(|l| l.layers.into_iter().find(|l| l.thickness > 1.0e-9));
    if let Some(outer) = outer {
        for (part, _) in bodies {
            named(part, &outer.material);
        }
    }
}

/// The triangles of `solid` with every coordinate multiplied by `scale`.
fn mesh_of(solid: &Polyhedron, scale: f64, limits: &Limits) -> Result<TriMesh> {
    let mesh = TriMesh::from_polyhedron(solid, &Tolerance::DEFAULT, limits)?;
    let positions = mesh
        .positions()
        .iter()
        .map(|p| Point3::new(p.x * scale, p.y * scale, p.z * scale))
        .collect();
    TriMesh::new(positions, mesh.triangles().to_vec(), limits)
}

/// `mesh`, with its lengths multiplied by `scale`, with the places of `covering` on its faces.
fn laid(mesh: &TriMesh, scale: f64, covering: &Covering, limits: &Limits) -> Result<TriMesh> {
    let mesh = mesh.with_normals(NormalWeighting::Flat, 0.0, &Tolerance::DEFAULT, limits)?;
    let place = covering.place.map(|row| row.map(f64::from));
    #[allow(
        clippy::cast_possible_truncation,
        reason = "places on an image are in single precision"
    )]
    let places = mesh
        .positions()
        .iter()
        .zip(mesh.normals().unwrap_or_default())
        .map(|(p, n)| {
            let at = [p.x, p.y, p.z].map(|v| v / scale);
            let [x, y] = crate::photo::on_face(at, n.map(f64::from));
            place.map(|r| (r[0] * x + r[1] * y + r[2]) as f32)
        })
        .collect();
    mesh.into_builder()
        .channel(AttributeKey::Uv(0), Channel::Vec2(places))
        .build(limits)
}

/// The images over the materials of `shades`, as PNG files by the name of their material.
fn images_of(shades: &Shades) -> Result<BTreeMap<&str, Vec<u8>>> {
    let covered = shades
        .iter()
        .filter_map(|(name, look)| Some((name.as_str(), look.covering.as_ref()?)));
    covered
        .map(|(name, c)| {
            let p = &c.pixels;
            Ok((name, crate::picture::png(p.rgba(), p.width(), p.height())?))
        })
        .collect()
}

/// `bytes` in base 64 with padding.
pub(crate) fn base64(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let byte = |k: usize| u32::from(three.get(k).copied().unwrap_or(0));
        let bits = byte(0) << 16 | byte(1) << 8 | byte(2);
        for k in 0..4_u32 {
            let sign = usize::try_from(bits >> (18 - 6 * k) & 63).unwrap_or(0);
            if usize::try_from(k).is_ok_and(|k| k <= three.len()) {
                out.push(SIGNS.get(sign).map_or('=', |s| char::from(*s)));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// One mesh of `meshes`, which share a material.
pub(crate) fn join(meshes: &[&TriMesh], limits: &Limits) -> Result<TriMesh> {
    let mut positions = Vec::new();
    let mut triangles = Vec::new();
    for mesh in meshes {
        let base = u32::try_from(positions.len()).map_err(|_| {
            Error::new(arc_io_mesh::codes::LIMIT_EXCEEDED).with_arg("limit", "array_length")
        })?;
        positions.extend_from_slice(mesh.positions());
        triangles.extend(
            mesh.triangles()
                .iter()
                .map(|t| [t[0] + base, t[1] + base, t[2] + base]),
        );
    }
    TriMesh::new(positions, triangles, limits)
}

/// The sRGB encoding of a linear color component, for the MTL library, whose colors are meant for
/// display as they are.
fn srgb(linear: f32) -> f32 {
    if linear <= 0.003_130_8 {
        12.92 * linear
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    }
}

/// The material `name` as the file writes it, under the image `image`: a file name for an MTL
/// library, a data URI for glTF.
fn material_of(name: &str, gltf_file: bool, shades: &Shades, image: Option<String>) -> Material {
    let Look {
        mut color,
        opacity: alpha,
        ..
    } = look_of(name, shades);
    if image.is_some() {
        // The readers multiply the image by the color.
        color = [1.0; 3];
    }
    if gltf_file {
        Material {
            name: name.to_owned(),
            base_color_factor: Some([color[0], color[1], color[2], alpha]),
            metallic_factor: Some(0.0),
            roughness_factor: Some(0.8),
            alpha_mode: Some(if alpha < 1.0 {
                AlphaMode::Blend
            } else {
                AlphaMode::Opaque
            }),
            double_sided: true,
            base_color_texture: image.map(ImageSource::Uri),
            ..Material::default()
        }
    } else {
        let encoded = color.map(srgb);
        Material {
            name: name.to_owned(),
            diffuse: Some(encoded),
            ambient: Some(encoded.map(|c| c * 0.4)),
            specular: Some([0.1; 3]),
            opacity: Some(alpha),
            textures: image
                .map(|file| TextureMap {
                    slot: "map_Kd".to_owned(),
                    value: file,
                })
                .into_iter()
                .collect(),
            ..Material::default()
        }
    }
}

/// The element identity as the `extras` of a glTF node, in canonical form.
fn extras(entry: &Entry, name: &str) -> Preserved {
    let value = serde_json::json!({
        "archbuilder": { "id": entry.id.map(|i| i.to_string()), "kind": entry.key, "name": name }
    });
    Preserved {
        extensions: None,
        extras: serde_json::to_string(&value).ok(),
    }
}

/// Makes the scene of a collected set of elements.
fn scene_of(
    entries: &[Entry],
    options: &MeshOptions,
    project: &str,
    shades: &Shades,
    images: &BTreeMap<&str, String>,
) -> Result<MeshScene> {
    let gltf_file = options.format.has_nodes();
    let mut scene = MeshScene::default();
    let used: BTreeSet<&str> = entries
        .iter()
        .flat_map(|e| e.parts.iter().map(|(m, _)| m.as_ref()))
        .collect();
    if options.materials {
        scene.materials = used
            .iter()
            .map(|m| material_of(m, gltf_file, shades, images.get(m).cloned()))
            .collect();
    }
    let material = |name: &str| options.materials.then(|| name.to_owned());
    // The element's parts, or the parts of everything when merged: one per material.
    let merged;
    let entries: &[Entry] = if options.merge {
        let mut by_material: BTreeMap<Cow<'static, str>, Vec<&TriMesh>> = BTreeMap::new();
        for entry in entries {
            for (m, mesh) in &entry.parts {
                by_material.entry(m.clone()).or_default().push(mesh);
            }
        }
        let mut parts = Vec::new();
        for (m, meshes) in by_material {
            parts.push((m, TriMesh::merge(meshes, &options.limits)?));
        }
        merged = [Entry {
            id: None,
            key: "archbuilder.project",
            label: project.to_owned(),
            parts,
        }];
        &merged
    } else {
        entries
    };
    let mut children = Vec::new();
    for entry in entries {
        let mut primitives = Vec::new();
        for (m, mesh) in &entry.parts {
            primitives.push(scene.meshes.len());
            scene.meshes.push(MeshPart {
                name: entry.label.clone(),
                mesh: mesh.clone(),
                material: material(m.as_ref()),
                preserved: Preserved::default(),
            });
        }
        if gltf_file && !primitives.is_empty() {
            scene.mesh_groups.push(MeshGroup {
                name: entry.label.clone(),
                primitives,
                preserved: Preserved::default(),
            });
            children.push(scene.nodes.len() + 1);
            scene.nodes.push(Node {
                name: entry.label.clone(),
                mesh: Some(scene.mesh_groups.len() - 1),
                preserved: if options.merge {
                    Preserved::default()
                } else {
                    extras(entry, &entry.label)
                },
                ..Node::default()
            });
        }
    }
    if gltf_file {
        // The model is Z up and glTF is Y up: one root node turns the model, so positions stay
        // the model's own. Its children are the elements.
        let root = Node {
            name: project.to_owned(),
            transform: Transform::Trs {
                translation: [0.0; 3],
                rotation: [
                    -std::f32::consts::FRAC_1_SQRT_2,
                    0.0,
                    0.0,
                    std::f32::consts::FRAC_1_SQRT_2,
                ],
                scale: [1.0; 3],
            },
            children: Vec::new(),
            ..Node::default()
        };
        // Node 0 is the root; the element nodes were numbered from 1 above.
        let mut nodes = vec![root];
        nodes.append(&mut scene.nodes);
        if let Some(first) = nodes.first_mut() {
            first.children = children;
        }
        scene.nodes = nodes;
        scene.roots = vec![0];
    }
    Ok(scene)
}

/// The element count, triangle count and bounds of a scene.
fn measure(scene: &MeshScene) -> (usize, [[f64; 3]; 2]) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let mut triangles = 0;
    for part in &scene.meshes {
        triangles += part.mesh.triangle_count();
        for p in part.mesh.positions() {
            for (k, v) in [p.x, p.y, p.z].into_iter().enumerate() {
                lo[k] = lo[k].min(v);
                hi[k] = hi[k].max(v);
            }
        }
    }
    (triangles, [lo, hi])
}

/// An element, its kind and the meshes of its parts.
pub(crate) type ElementMeshes = (std::sync::Arc<Object>, &'static str, Vec<TriMesh>);

/// Each element of `snapshot` that has a shape, with its kind and the closed meshes of its
/// parts in meters. An element whose body fails is left out.
///
/// # Errors
/// The mesh's limits.
pub(crate) fn element_meshes(snapshot: &Snapshot, limits: &Limits) -> Result<Vec<ElementMeshes>> {
    element_meshes_of(snapshot, limits, |_| true)
}

/// [`element_meshes`] of the elements `wanted` takes.
pub(crate) fn element_meshes_of(
    snapshot: &Snapshot,
    limits: &Limits,
    wanted: impl Fn(arc_base::ObjectId) -> bool,
) -> Result<Vec<ElementMeshes>> {
    let mut out = Vec::new();
    for key in BODY_KINDS {
        for object in spatial::objects(snapshot, key) {
            if !wanted(object.id) {
                continue;
            }
            if let Ok(Some(parts)) = bodies(snapshot, key, &object) {
                let meshes = parts
                    .into_iter()
                    .map(|(_, solid)| mesh_of(&solid, 1.0, limits))
                    .collect::<Result<Vec<_>>>()?;
                out.push((object, static_key(key), meshes));
            }
        }
    }
    for object in spatial::objects(snapshot, types::FOREIGN_ELEMENT) {
        if wanted(object.id)
            && let Some(mesh) = archbuilder_model::foreign::mesh(&object.values)
        {
            out.push((object, types::FOREIGN_ELEMENT, vec![mesh]));
        }
    }
    for object in spatial::objects(snapshot, types::LINK) {
        // The frame of a scan is no body.
        if !wanted(object.id) || archbuilder_model::link::is_scan(&object.values) {
            continue;
        }
        if let Some(mesh) = archbuilder_model::link::placed(&object.values) {
            out.push((object, types::LINK, vec![mesh]));
        }
    }
    Ok(out)
}

/// The look of the material `layer` of the library put into `shades`: its name in the file.
fn shaded(
    snapshot: &Snapshot,
    library: &Library,
    shades: &mut Shades,
    layer: &str,
) -> Option<String> {
    let material = library.get(layer)?;
    let name = material_name(&material.name);
    shades.entry(name.clone()).or_insert_with(|| {
        let c = material.shade();
        Look {
            color: [c.r, c.g, c.b],
            opacity: c.a,
            covering: library
                .id(layer)
                .and_then(|id| texture::covering(snapshot, id)),
        }
    });
    Some(name)
}

/// The panels of the mass `object` in meters with the name of their material in the file.
fn mass_panels(
    snapshot: &Snapshot,
    library: &Library,
    shades: &mut Shades,
    object: &Object,
) -> Option<(Cow<'static, str>, TriMesh)> {
    let (mesh, material) = archbuilder_model::panels::mesh(snapshot, object)?;
    let name = shaded(snapshot, library, shades, &material);
    Some((name.map_or("panel".into(), Cow::Owned), mesh))
}

fn scaled(mesh: &TriMesh, scale: f64, limits: &Limits) -> Result<TriMesh> {
    let positions = mesh
        .positions()
        .iter()
        .map(|p| Point3::new(p.x * scale, p.y * scale, p.z * scale))
        .collect();
    TriMesh::new(positions, mesh.triangles().to_vec(), limits)
}

/// The meshes of the element `id` in meters, each with the look of its material;
/// `None` for an element without a body of its own kind.
pub(crate) fn colored(
    snapshot: &Snapshot,
    library: &Library,
    id: ObjectId,
) -> Option<Vec<(TriMesh, Look)>> {
    let object = spatial::get(snapshot, id)?;
    let key = spatial::type_of(snapshot, id)?;
    if *key == *types::MASS {
        let mut shades = Shades::new();
        let (name, mesh) = mass_panels(snapshot, library, &mut shades, &object)?;
        return Some(vec![(mesh, look_of(&name, &shades))]);
    }
    let key = *BODY_KINDS.iter().find(|k| ***k == *key)?;
    let mut parts = bodies(snapshot, key, &object).ok()??;
    let mut shades = Shades::new();
    dress(snapshot, key, &object, library, &mut shades, &mut parts);
    let meshes = parts.into_iter().filter_map(|(name, solid)| {
        let mesh = mesh_of(&solid, 1.0, &Limits::DEFAULT).ok()?;
        Some((mesh, look_of(&name, &shades)))
    });
    Some(meshes.collect())
}

/// Everything of `snapshot` that has a shape but its links, as one mesh in meters.
///
/// # Errors
/// The mesh's limits.
pub(crate) fn model_mesh(snapshot: &Snapshot, limits: &Limits) -> Result<TriMesh> {
    let all = element_meshes(snapshot, limits)?;
    let meshes: Vec<&TriMesh> = all
        .iter()
        .filter(|(_, key, _)| *key != types::LINK)
        .flat_map(|(_, _, m)| m)
        .collect();
    join(&meshes, limits)
}

/// Writes the elements of `snapshot` as a mesh file.
///
/// # Errors
/// `ab.io.mesh_unit_unsupported` for glTF in another unit than meters, `ab.io.mesh_empty` when
/// no element has a body to write, and the `io.mesh.*` codes and `base.cancelled` of the writers.
#[allow(clippy::too_many_lines, reason = "collect, report, write: one pass")]
#[allow(clippy::cognitive_complexity, reason = "one step after the other")]
pub fn export_mesh(snapshot: &Snapshot, options: &MeshOptions) -> Result<MeshExport> {
    if options.format.is_gltf() && options.unit != Unit::Meter {
        return Err(Error::new(crate::error::codes::MESH_UNIT_UNSUPPORTED));
    }
    let scale = options.unit.per_meter();
    let wanted = |id: ObjectId| {
        !options.hidden.contains(&id) && options.only.as_ref().is_none_or(|only| only.contains(&id))
    };
    let mut losses: Vec<Loss> = Vec::new();
    let mut entries: Vec<Entry> = Vec::new();
    let mut inserts = 0_i64;
    let library = Library::of(snapshot);
    let mut shades = Shades::new();
    let textured = options.materials && options.format.has_images();
    for key in BODY_KINDS {
        for object in spatial::objects(snapshot, key) {
            options.cancel.check()?;
            if !wanted(object.id) {
                continue;
            }
            let name = name_of(&object);
            let found = bodies(snapshot, key, &object).map(|found| {
                found.map(|mut parts| {
                    if !library.is_empty() {
                        dress(snapshot, key, &object, &library, &mut shades, &mut parts);
                    }
                    parts
                })
            });
            let derived = found.and_then(|found| {
                found
                    .map(|parts| {
                        parts
                            .into_iter()
                            .map(|(m, solid)| {
                                let mesh = mesh_of(&solid, scale, &options.limits)?;
                                let look = shades.get(m.as_ref()).filter(|_| textured);
                                let mesh = match look.and_then(|l| l.covering.as_ref()) {
                                    Some(c) => laid(&mesh, scale, c, &options.limits)?,
                                    None => mesh,
                                };
                                Ok((m, mesh))
                            })
                            .collect::<Result<Vec<_>>>()
                    })
                    .transpose()
            });
            match derived {
                Ok(Some(parts)) => {
                    let parts: Vec<_> = parts
                        .into_iter()
                        .filter(|(_, m)| m.triangle_count() > 0)
                        .collect();
                    if parts.is_empty() {
                        continue;
                    }
                    if key == DOOR || key == WINDOW {
                        inserts += 1;
                    }
                    entries.push(Entry {
                        id: Some(object.id),
                        key: static_key(key),
                        label: label(&name, object.id),
                        parts,
                    });
                }
                Ok(None) => {}
                Err(_) => losses.push(Loss {
                    reason: reasons::MESH_BODY_FAILED,
                    kind: key.to_owned(),
                    object: Some(object.id),
                    name,
                    count: 1,
                }),
            }
        }
    }
    // Foreign elements: their stored mesh is their body.
    for object in spatial::objects(snapshot, types::FOREIGN_ELEMENT) {
        options.cancel.check()?;
        if !wanted(object.id) {
            continue;
        }
        let name = name_of(&object);
        let mesh = archbuilder_model::foreign::mesh(&object.values)
            .and_then(|m| scaled(&m, scale, &options.limits).ok());
        match mesh {
            Some(mesh) if mesh.triangle_count() > 0 => entries.push(Entry {
                id: Some(object.id),
                key: types::FOREIGN_ELEMENT,
                label: label(&name, object.id),
                parts: vec![("foreign".into(), mesh)],
            }),
            _ => losses.push(Loss {
                reason: reasons::MESH_BODY_FAILED,
                kind: types::FOREIGN_ELEMENT.to_owned(),
                object: Some(object.id),
                name,
                count: 1,
            }),
        }
    }
    // Of a mass only its panels are something to build.
    let mut paneled = BTreeSet::new();
    // A mesh file placed in the project is furniture or a surrounding: it goes along, in its
    // colors.
    for object in spatial::objects(snapshot, types::LINK) {
        options.cancel.check()?;
        if !wanted(object.id)
            || types::text(&object.values, types::link::KIND)
                != Some(archbuilder_model::link::MODEL)
        {
            continue;
        }
        let Some(mesh) = archbuilder_model::link::placed(&object.values) else {
            continue;
        };
        let mut parts = Vec::new();
        for (color, part) in archbuilder_model::link::by_color(&mesh) {
            let [r, g, b, opacity] = color.unwrap_or([0.7, 0.7, 0.7, 1.0]);
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "from 0 to 255"
            )]
            let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            let name = format!(
                "model-{:02x}{:02x}{:02x}{:02x}",
                byte(r),
                byte(g),
                byte(b),
                byte(opacity)
            );
            shades.entry(name.clone()).or_insert(Look {
                color: [r, g, b],
                opacity,
                covering: None,
            });
            parts.push((Cow::Owned(name), scaled(&part, scale, &options.limits)?));
        }
        paneled.insert(object.id);
        entries.push(Entry {
            id: Some(object.id),
            key: types::LINK,
            label: label(&name_of(&object), object.id),
            parts,
        });
    }
    for object in spatial::objects(snapshot, types::MASS) {
        options.cancel.check()?;
        if !wanted(object.id) {
            continue;
        }
        let Some((material, mesh)) = mass_panels(snapshot, &library, &mut shades, &object) else {
            continue;
        };
        let mesh = scaled(&mesh, scale, &options.limits)?;
        let look = shades.get(material.as_ref()).filter(|_| textured);
        let mesh = match look.and_then(|l| l.covering.as_ref()) {
            Some(c) => laid(&mesh, scale, c, &options.limits)?,
            None => mesh,
        };
        paneled.insert(object.id);
        entries.push(Entry {
            id: Some(object.id),
            key: types::MASS,
            label: label(&name_of(&object), object.id),
            parts: vec![(material, mesh)],
        });
    }
    let hosted = spatial::objects(snapshot, types::FAMILY_INSERT)
        .iter()
        .filter(|o| wanted(o.id))
        .count();
    if hosted > 0 {
        losses.push(Loss {
            reason: reasons::MESH_HOSTED_FAMILY_NOT_EXPORTED,
            kind: types::FAMILY_INSERT.to_owned(),
            object: None,
            name: String::new(),
            count: i64::try_from(hosted).unwrap_or(i64::MAX),
        });
    }
    for key in BODYLESS {
        let count = spatial::objects(snapshot, key)
            .iter()
            .filter(|o| wanted(o.id) && !paneled.contains(&o.id))
            .count();
        if count > 0 {
            losses.push(Loss {
                reason: reasons::MESH_OBJECT_NOT_EXPORTED,
                kind: key.to_owned(),
                object: None,
                name: String::new(),
                count: i64::try_from(count).unwrap_or(i64::MAX),
            });
        }
    }
    if entries.is_empty() {
        return Err(Error::new(crate::error::codes::MESH_EMPTY));
    }
    let count = i64::try_from(entries.len()).unwrap_or(i64::MAX);
    losses.push(Loss {
        reason: reasons::MESH_PARAMETERS_NOT_CARRIED,
        kind: "archbuilder".to_owned(),
        object: None,
        name: String::new(),
        count,
    });
    losses.push(Loss {
        reason: reasons::MESH_RELATIONS_NOT_CARRIED,
        kind: "archbuilder".to_owned(),
        object: None,
        name: String::new(),
        count: inserts.max(1),
    });
    losses.push(Loss {
        reason: reasons::MESH_CURVES_FACETED,
        kind: "archbuilder".to_owned(),
        object: None,
        name: String::new(),
        count,
    });
    let covered = shades.values().filter(|l| l.covering.is_some()).count();
    if options.materials && !textured && covered > 0 {
        losses.push(Loss {
            reason: reasons::MESH_IMAGES_NOT_CARRIED,
            kind: options.format.name().to_owned(),
            object: None,
            name: String::new(),
            count: i64::try_from(covered).unwrap_or(i64::MAX),
        });
    }
    if !options.format.records_unit() {
        losses.push(Loss {
            reason: reasons::MESH_UNIT_NOT_RECORDED,
            kind: options.format.name().to_owned(),
            object: None,
            name: String::new(),
            count: 1,
        });
    }
    let project = spatial::project(snapshot)
        .map(|p| name_of(&p))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "ArchBuilder".to_owned());
    let images = if textured {
        images_of(&shades)?
    } else {
        BTreeMap::new()
    };
    let stem = options.mtl_name.trim_end_matches(".mtl");
    let named: BTreeMap<&str, String> = (1..)
        .zip(&images)
        .map(|(n, (material, png))| {
            let place = if options.format.is_gltf() {
                format!("data:image/png;base64,{}", base64(png))
            } else {
                format!("{stem}_{n}.png")
            };
            (*material, place)
        })
        .collect();
    let scene = scene_of(&entries, options, &project, &shades, &named)?;
    let (triangles, bounds) = measure(&scene);
    let mut write_options = WriteOptions {
        cancel: options.cancel.clone(),
        mtl_name: (options.format == MeshFormat::Obj && options.materials)
            .then(|| options.mtl_name.clone())
            .filter(|n| !n.is_empty()),
        ..WriteOptions::default()
    };
    let written = match options.format {
        MeshFormat::Obj => obj::write(&scene, &mut write_options)?,
        MeshFormat::Stl => {
            write_options.encoding = Encoding::BinaryLittleEndian;
            stl::write(&scene, &mut write_options)?
        }
        MeshFormat::Gltf => gltf::write(&scene, &mut write_options)?,
        MeshFormat::Glb => {
            write_options.encoding = Encoding::BinaryLittleEndian;
            gltf::write(&scene, &mut write_options)?
        }
        MeshFormat::Usda | MeshFormat::Step => WriteOutput {
            bytes: text_file(&scene, options, &project)?.into_bytes(),
            mtl: None,
            buffer: None,
            report: LossReport {
                header: LossHeader::new(options.format.name(), "", Direction::Export, None),
                summary: LossSummary::default(),
                items: Vec::new(),
                truncated: false,
            },
        },
    };
    let mut report = written.report;
    report.header.file_name = Some(options.file_name.clone());
    report.header.application = Some(options.application.clone());
    report.header.time = Some(options.timestamp.clone());
    add_losses(&mut report, &losses);
    Ok(MeshExport {
        bytes: written.bytes,
        images: if options.format == MeshFormat::Obj && written.mtl.is_some() {
            named.into_values().zip(images.into_values()).collect()
        } else {
            Vec::new()
        },
        mtl: written.mtl,
        elements: if options.merge { 1 } else { entries.len() },
        triangles,
        bounds: (triangles > 0).then_some(bounds),
        report,
    })
}

/// A file of the formats that are written here.
fn text_file(scene: &MeshScene, options: &MeshOptions, project: &str) -> Result<String> {
    let (application, meters) = (options.application.as_str(), options.unit.meters());
    if options.format == MeshFormat::Usda {
        let head = crate::usd_file::Head {
            project,
            application,
            meters,
        };
        return Ok(crate::usd_file::write(scene, &head));
    }
    let head = crate::step_file::Head {
        project,
        application,
        time: &options.timestamp,
        file: &options.file_name,
        meters,
    };
    crate::step_file::write(scene, &head)
        .ok_or_else(|| Error::new(crate::error::codes::MESH_UNIT_UNSUPPORTED))
}

/// The key of a body kind as a static string, for the entry.
fn static_key(key: &str) -> &'static str {
    BODY_KINDS.into_iter().find(|k| *k == key).unwrap_or("")
}

/// Adds `losses` to the writer's report, ordered like the report's own items.
fn add_losses(report: &mut LossReport, losses: &[Loss]) {
    for loss in losses {
        let count = u64::try_from(loss.count.max(1)).unwrap_or(1);
        match loss.reason.outcome {
            arc_io_common::loss::Outcome::Approximated => report.summary.approximated += count,
            _ => report.summary.dropped += count,
        }
        let mut arguments = BTreeMap::new();
        arguments.insert("count".to_owned(), Argument::Int(loss.count));
        arguments.insert("name".to_owned(), Argument::Text(loss.name.clone()));
        report.items.push(LossItem {
            outcome: loss.reason.outcome,
            severity: loss.reason.severity,
            source_id: None,
            record_kind: Some(loss.kind.clone()),
            object_id: loss.object.map(|o| o.to_string()),
            reason: loss.reason.code.to_owned(),
            message_id: loss.reason.message_id.to_owned(),
            arguments,
        });
    }
    report.items.sort_by(|a, b| {
        (&a.reason, &a.record_kind, &a.object_id).cmp(&(&b.reason, &b.record_kind, &b.object_id))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_become_base_64() {
        for (bytes, text) in [
            (&b""[..], ""),
            (b"f", "Zg=="),
            (b"fo", "Zm8="),
            (b"foo", "Zm9v"),
            (b"foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(bytes), text);
        }
    }

    #[test]
    fn a_label_is_a_name_an_obj_file_can_hold() {
        let id: ObjectId = "016f5e66-e800-707f-a77f-d3d48b345342".parse().unwrap();
        assert_eq!(label("", id), format!("[{id}]"));
        assert_eq!(label(" Door #2\n", id), format!("Door _2_ [{id}]"));
    }
}
