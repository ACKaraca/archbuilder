//! What the viewport draws for a wall: the triangles of its derived solid, flat shaded. The solid
//! is derived here from the wall's authored data and the elevation of its storey's level
//! ([`archbuilder_model::wall::Wall::solid`]); nothing of it is stored. The mesh holds project
//! coordinates; the scene uploads it relative to the wall's start point at its base, so
//! single-precision display coordinates stay exact far from the project origin.
//!
//! The solid is that of the wall's joined footprint ([`archbuilder_model::join`]), derived from the
//! walls of its storey, with the openings of the wall's doors and windows cut
//! ([`archbuilder_model::insert::wall_solid`]). A change of the wall re-extracts it, and so does a change of its storey or
//! of the level of its storey, or of any wall on its storey ([`dependents`]): the solid stands at
//! the level's elevation and its ends follow the walls it meets.

use arc_base::math::Point3;
use std::collections::{BTreeMap, BTreeSet};

use arc_base::{Cancel, Color, Limits, ObjectId, Result, Tolerance};
use arc_doc::events::Changes;
use arc_doc::{Object, Snapshot};
use arc_gpu::{Extraction, MeshInstance, MeshItem, RenderItem};
use arc_mesh::TriMesh;
use archbuilder_model::cleanup::PieceClass;
use archbuilder_model::element_type::TypeKind;
use archbuilder_model::spatial;
use archbuilder_model::types::{
    DOOR, FAMILY_INSERT, FLOOR, LEVEL, STOREY, WALL, WALL_OPENING, WINDOW,
};
use archbuilder_model::wall::Wall;

use crate::finish::instance;
use crate::material_panel::cover;
use archbuilder_model::material::Class as Material;

/// The color of a wall (linear RGB).
pub const COLOR: Color = Color {
    r: 0.62,
    g: 0.58,
    b: 0.50,
    a: 1.0,
};

/// The color of the finish layers of a wall: lighter than its core.
pub const FINISH_COLOR: Color = Color {
    r: 0.80,
    g: 0.77,
    b: 0.70,
    a: 1.0,
};

/// The color of the layers of a wall that are neither core nor finish.
pub const OTHER_COLOR: Color = Color {
    r: 0.72,
    g: 0.66,
    b: 0.46,
    a: 1.0,
};

/// The color of a curtain panel of glass (linear RGB).
pub(crate) const GLAZING: Color = Color {
    r: 0.45,
    g: 0.68,
    b: 0.80,
    a: 1.0,
};

/// The kind of material a solid of a curtain wall looks like.
const fn curtain_finish(class: archbuilder_model::curtain::Class) -> Material {
    use archbuilder_model::curtain::Class;
    match class {
        Class::Glass => Material::Glass,
        Class::Solid => Material::Finish,
        Class::Mullion | Class::Frame | Class::Handle => Material::Metal,
        Class::Leaf => Material::Wood,
    }
}

/// The color of a solid of a curtain wall (linear RGB).
fn curtain_color(class: archbuilder_model::curtain::Class) -> Color {
    use archbuilder_model::curtain::Class;
    let (r, g, b) = match class {
        Class::Glass => return GLAZING,
        Class::Solid => (0.70, 0.70, 0.68),
        Class::Mullion | Class::Frame => (0.28, 0.30, 0.33),
        Class::Leaf => (0.60, 0.50, 0.38),
        Class::Handle => (0.80, 0.80, 0.82),
    };
    Color { r, g, b, a: 1.0 }
}

/// Adds the panels and bars of the glass roof or the cladding of `object`; whether it has any.
/// The pieces of one kind are one body.
pub(crate) fn skin(
    extraction: &mut Extraction,
    snapshot: &Snapshot,
    object: &Object,
    origin: Point3,
) -> Result<bool> {
    use archbuilder_model::curtain::Class;
    use archbuilder_model::skin;
    let Some(made) = skin::Skin::of(snapshot, object).filter(|s| !s.pieces.is_empty()) else {
        return Ok(false);
    };
    let material = skin::type_of(snapshot, object).map_or_else(String::new, |t| t.material);
    let library = archbuilder_model::material::Library::of(snapshot);
    for class in [Class::Glass, Class::Solid, Class::Mullion] {
        let meshes = made
            .pieces
            .iter()
            .filter(|p| p.class == class)
            .map(|p| TriMesh::from_polyhedron(&p.solid, &Tolerance::DEFAULT, &Limits::DEFAULT))
            .collect::<Result<Vec<_>>>()?;
        if meshes.is_empty() {
            continue;
        }
        let mesh = together(meshes)?;
        if class == Class::Solid {
            cover(
                extraction,
                snapshot,
                &library,
                &material,
                curtain_color(class),
                (mesh, origin),
            )?;
            continue;
        }
        let geometry = extraction.add_geometry(mesh, origin);
        extraction.items.push(RenderItem::Mesh(MeshItem {
            geometry,
            origin,
            instances: vec![instance(curtain_color(class), curtain_finish(class))],
        }));
    }
    Ok(true)
}

/// The storey of each wall extracted, so that the deletion of a wall, which the snapshot no longer
/// holds, still names the storey whose other walls join differently now.
static OWNERS: std::sync::Mutex<BTreeMap<ObjectId, ObjectId>> =
    std::sync::Mutex::new(BTreeMap::new());

/// The wall of each door and window extracted, so that the deletion of an insert, which the
/// snapshot no longer holds, still names the wall whose opening closes.
static HOSTS: std::sync::Mutex<BTreeMap<ObjectId, ObjectId>> =
    std::sync::Mutex::new(BTreeMap::new());

/// Remembers the wall that hosts the insert `insert`.
pub fn remember_host(insert: ObjectId, wall: ObjectId) {
    if let Ok(mut hosts) = HOSTS.lock() {
        if hosts.len() >= MAX_OWNERS {
            hosts.clear();
        }
        hosts.insert(insert, wall);
    }
}

/// The most walls whose storey is remembered.
const MAX_OWNERS: usize = 1_000_000;

/// `bodies` in one mesh: the scene draws no edge at the seams of bodies that touch in one, so the
/// bands of a layer show as one body.
fn together(bodies: Vec<TriMesh>) -> Result<TriMesh> {
    let (mut positions, mut triangles) = (Vec::new(), Vec::new());
    for body in bodies {
        let first = u32::try_from(positions.len()).unwrap_or(u32::MAX);
        positions.extend_from_slice(body.positions());
        let moved = body.triangles().iter();
        triangles.extend(moved.map(|t| t.map(|v| v.saturating_add(first))));
    }
    TriMesh::new(positions, triangles, &Limits::DEFAULT)
}

/// The extraction of a wall: its solid as one mesh.
///
/// # Errors
/// The solid kernel's errors for a wall whose data it cannot make a solid of (a record read
/// from a damaged file); the shell shows the wall as failed to extract.
pub fn extract_wall(snapshot: &Snapshot, object: &Object, _cancel: &Cancel) -> Result<Extraction> {
    let Some(wall) = Wall::of(snapshot, object) else {
        return Ok(Extraction::default());
    };
    let storey = object
        .header
        .owner
        .and_then(|id| spatial::get(snapshot, id));
    let elevation = storey
        .as_ref()
        .map_or(0.0, |s| spatial::storey_elevation(snapshot, s));
    if let (Some(owner), Ok(mut owners)) = (object.header.owner, OWNERS.lock()) {
        if owners.len() >= MAX_OWNERS {
            owners.clear();
        }
        owners.insert(object.id, owner);
    }
    let origin = Point3::new(wall.start[0], wall.start[1], elevation + wall.base_offset);
    let mut extraction = Extraction::default();
    // A curtain wall is its panels and mullions, not a wall body.
    if let Some(curtain) = archbuilder_model::curtain::Derived::of(snapshot, object) {
        for piece in curtain.solids()? {
            let mesh =
                TriMesh::from_polyhedron(&piece.solid, &Tolerance::DEFAULT, &Limits::DEFAULT)?;
            let geometry = extraction.add_geometry(mesh, origin);
            extraction.items.push(RenderItem::Mesh(MeshItem {
                geometry,
                origin,
                instances: vec![instance(
                    curtain_color(piece.class),
                    curtain_finish(piece.class),
                )],
            }));
        }
        return Ok(extraction);
    }
    // The layers, cleaned at the joins, the openings and the slabs; the plain solid of the wall
    // when they cannot be made.
    let pieces = archbuilder_model::cleanup::wall_pieces(snapshot, object).and_then(Result::ok);
    // A wall that joins and cuts leave nothing of shows nothing.
    if pieces.as_ref().is_some_and(Vec::is_empty)
        && !archbuilder_model::bodies::takers(snapshot, object.id).is_empty()
    {
        return Ok(extraction);
    }
    let Some(pieces) = pieces.filter(|p| !p.is_empty()) else {
        let Some(solid) = archbuilder_model::insert::wall_solid(snapshot, object) else {
            return Ok(Extraction::default());
        };
        let mesh = TriMesh::from_polyhedron(&solid?, &Tolerance::DEFAULT, &Limits::DEFAULT)?;
        let geometry = extraction.add_geometry(mesh, origin);
        extraction.items.push(RenderItem::Mesh(MeshItem {
            geometry,
            origin,
            instances: vec![MeshInstance::new(COLOR)],
        }));
        return Ok(extraction);
    };
    let materials = archbuilder_model::material::Library::of(snapshot);
    let segments = pieces.iter().map(|p| p.segment).max().map_or(0, |s| s + 1);
    let stacks: Vec<Vec<String>> = (0..segments)
        .map(|k| archbuilder_model::cleanup::layer_materials_in(snapshot, object, k))
        .collect();
    // The bodies of one layer: a layer is raised in bands where the openings change.
    let mut bodies: BTreeMap<(usize, usize), (&str, Color, Vec<TriMesh>)> = BTreeMap::new();
    for piece in &pieces {
        let color = match piece.class {
            PieceClass::Core => COLOR,
            PieceClass::Finish => FINISH_COLOR,
            PieceClass::Other => OTHER_COLOR,
        };
        let name = stacks.get(piece.segment).and_then(|m| m.get(piece.layer));
        let mesh = TriMesh::from_polyhedron(&piece.solid, &Tolerance::DEFAULT, &Limits::DEFAULT)?;
        bodies
            .entry((piece.segment, piece.layer))
            .or_insert_with(|| (name.map_or("", String::as_str), color, Vec::new()))
            .2
            .push(mesh);
    }
    for (name, color, meshes) in bodies.into_values() {
        let body = (together(meshes)?, origin);
        cover(&mut extraction, snapshot, &materials, name, color, body)?;
    }
    // The painted regions of the faces, in the color of their material.
    for slab in archbuilder_model::face_region::slabs(snapshot, object) {
        let mesh = TriMesh::from_polyhedron(&slab.solid, &Tolerance::DEFAULT, &Limits::DEFAULT)?;
        cover(
            &mut extraction,
            snapshot,
            &materials,
            &slab.material,
            FINISH_COLOR,
            (mesh, origin),
        )?;
    }
    skin(&mut extraction, snapshot, object, origin)?;
    Ok(extraction)
}

/// The walls to extract again after a commit: those of a storey that the commit changed or whose
/// level it changed (the elevation of the level places the solid), those of the storeys of walls
/// the commit created, changed or deleted (the ends of walls that meet follow each other), and
/// the walls whose top follows a changed level, the curtain walls of a changed wall type and those
/// with a panel of a changed door or window type. A deleted wall is gone from the snapshot, so its
/// storey is the one remembered when it was extracted; a deleted wall never extracted extracts
/// the walls of every storey again.
#[must_use]
#[allow(clippy::too_many_lines, reason = "one pass over the changed kinds")]
pub fn dependents(snapshot: &Snapshot, changes: &Changes) -> Vec<ObjectId> {
    let Changes::Listed(by_type) = changes else {
        return Vec::new();
    };
    let live = |key: &str| -> BTreeSet<ObjectId> {
        by_type
            .iter()
            .filter(|(k, _)| k.as_str() == key)
            .flat_map(|(_, g)| g.created.iter().chain(&g.modified).chain(&g.recreated))
            .copied()
            .collect()
    };
    let touched: BTreeSet<ObjectId> = [LEVEL, STOREY].into_iter().flat_map(live).collect();
    let mut changed_walls = live(WALL);
    // A wall type that changed: its curtain walls regenerate their grids.
    let retyped = live(archbuilder_model::types::WALL_TYPE);
    if !retyped.is_empty() {
        changed_walls.extend(
            spatial::objects(snapshot, WALL)
                .into_iter()
                .filter(|w| {
                    archbuilder_model::element_type::type_id(TypeKind::Wall, &w.values)
                        .into_iter()
                        .chain(archbuilder_model::skin::type_id(snapshot, w))
                        .any(|t| retyped.contains(&t))
                })
                .map(|w| w.id),
        );
    }
    // A door or window type that changed: the curtain walls with a panel of that type draw it again
    // (the wall record names the type in its override and does not change).
    let retyped_panels: BTreeSet<ObjectId> = [
        archbuilder_model::types::DOOR_TYPE,
        archbuilder_model::types::WINDOW_TYPE,
    ]
    .into_iter()
    .flat_map(live)
    .collect();
    if !retyped_panels.is_empty() {
        changed_walls.extend(
            spatial::objects(snapshot, WALL)
                .into_iter()
                .filter(|w| {
                    archbuilder_model::curtain::Derived::of(snapshot, w).is_some_and(|d| {
                        d.panels.iter().any(|p| {
                            p.type_ref
                                .as_ref()
                                .is_some_and(|(t, _)| retyped_panels.contains(t))
                        })
                    })
                })
                .map(|w| w.id),
        );
    }
    let changed_inserts: BTreeSet<ObjectId> = [DOOR, WINDOW, WALL_OPENING, FAMILY_INSERT]
        .into_iter()
        .flat_map(live)
        .collect();
    let deleted_of = |keys: &[&str]| -> Vec<ObjectId> {
        by_type
            .iter()
            .filter(|(k, _)| keys.contains(&k.as_str()))
            .flat_map(|(_, g)| g.deleted.iter().copied())
            .collect()
    };
    let deleted = deleted_of(&[WALL]);
    let deleted_inserts = deleted_of(&[DOOR, WINDOW, WALL_OPENING, FAMILY_INSERT]);
    // A slab that came, changed or went: the layers of the walls that meet it stop at it, or no
    // longer do. Slabs and walls of different storeys meet, so every wall extracts again.
    if !live(FLOOR).is_empty() || !deleted_of(&[FLOOR]).is_empty() {
        return spatial::objects(snapshot, WALL)
            .into_iter()
            .flat_map(|w| {
                let inserts: Vec<ObjectId> = [DOOR, WINDOW, WALL_OPENING, FAMILY_INSERT]
                    .into_iter()
                    .flat_map(|key| spatial::children(snapshot, key, w.id))
                    .map(|i| i.id)
                    .collect();
                std::iter::once(w.id).chain(inserts)
            })
            .collect();
    }
    if touched.is_empty()
        && changed_walls.is_empty()
        && deleted.is_empty()
        && changed_inserts.is_empty()
        && deleted_inserts.is_empty()
    {
        // No wall changed, but a join or a cut or a body a wall gives way to may have.
        return bonded(snapshot, changes);
    }
    let mut owners: BTreeSet<ObjectId> = changed_walls
        .iter()
        .filter_map(|w| spatial::get(snapshot, *w).and_then(|o| o.header.owner))
        .collect();
    let mut every_storey = false;
    if let Ok(known) = OWNERS.lock() {
        for id in &deleted {
            match known.get(id) {
                Some(owner) => {
                    owners.insert(*owner);
                }
                None => every_storey = true,
            }
        }
    } else {
        every_storey = !deleted.is_empty();
    }
    let on_storey = spatial::objects(snapshot, STOREY)
        .into_iter()
        .filter(|s| {
            every_storey
                || touched.contains(&s.id)
                || owners.contains(&s.id)
                || spatial::level_of(snapshot, s).is_some_and(|l| touched.contains(&l.id))
        })
        .flat_map(|s| spatial::walls(snapshot, s.id));
    // A wall whose top follows a changed level.
    let topped = spatial::objects(snapshot, WALL)
        .into_iter()
        .filter(|w| Wall::top_level(&w.values).is_some_and(|level| touched.contains(&level)));
    // The wall of an insert that changed or went: its opening is cut or closed.
    let hosts: Vec<ObjectId> = changed_inserts
        .iter()
        .filter_map(|i| spatial::get(snapshot, *i).and_then(|o| o.header.owner))
        .chain(
            HOSTS
                .lock()
                .map(|known| {
                    deleted_inserts
                        .iter()
                        .filter_map(|i| known.get(i).copied())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default(),
        )
        .filter(|w| spatial::get(snapshot, *w).is_some())
        .collect();
    let walls: BTreeSet<ObjectId> = on_storey.chain(topped).map(|w| w.id).chain(hosts).collect();
    // The inserts follow their wall: its ends, its base and its height place them.
    let inserts: Vec<ObjectId> = walls
        .iter()
        .flat_map(|w| {
            [DOOR, WINDOW, WALL_OPENING, FAMILY_INSERT]
                .into_iter()
                .flat_map(|key| spatial::children(snapshot, key, *w))
        })
        .map(|i| i.id)
        .collect();
    walls
        .into_iter()
        .chain(inserts)
        .chain(bonded(snapshot, changes))
        .collect()
}

/// The walls whose layers give way to another body by a join or a cut
/// (`archbuilder_model::bodies`) that changed, and those whose faces are painted: every wall
/// when a join, a cut or a face region was made, changed or
/// deleted (a deleted record no longer names its walls), else the walls of the records when a
/// column, a beam or a section changed.
fn bonded(snapshot: &Snapshot, changes: &Changes) -> Vec<ObjectId> {
    use archbuilder_model::types::{BEAM, BODY_CUT, BODY_JOIN, COLUMN, SECTION_TYPE};
    let Changes::Listed(by_type) = changes else {
        return Vec::new();
    };
    let any = |keys: &[&str]| {
        by_type.iter().any(|(key, g)| {
            keys.contains(&key.as_str())
                && !(g.created.is_empty()
                    && g.modified.is_empty()
                    && g.recreated.is_empty()
                    && g.deleted.is_empty())
        })
    };
    let is_wall = |id: &ObjectId| spatial::type_of(snapshot, *id).as_deref() == Some(WALL);
    // A face region likewise: one that was deleted no longer names its wall.
    if any(&[BODY_JOIN, BODY_CUT, archbuilder_model::types::FACE_REGION]) {
        return spatial::objects(snapshot, WALL)
            .iter()
            .map(|w| w.id)
            .collect();
    }
    if !any(&[COLUMN, BEAM, SECTION_TYPE]) {
        return Vec::new();
    }
    let joins = archbuilder_model::bodies::joins(snapshot);
    let cuts = archbuilder_model::bodies::cuts(snapshot);
    joins
        .iter()
        .flat_map(|j| [j.first, j.second])
        .chain(cuts.iter().map(|c| c.target))
        .filter(is_wall)
        .collect()
}
