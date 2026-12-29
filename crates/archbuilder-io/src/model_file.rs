//! Mesh files as links: reads an OBJ, STL, glTF or GLB file into one mesh in the coordinates and
//! the unit of the file, with the color of its material at each vertex.

use std::io::Read;
use std::path::{Component, Path, PathBuf};

use arc_base::math::{Matrix4, Transform3};
use arc_base::{Error, Limits, Result};
use arc_command::Context;
use arc_io_mesh::{MeshScene, ReadOptions, Transform, gltf, obj, stl};
use arc_mesh::{AttributeKey, Channel, TriMesh, TriMeshBuilder};

use crate::error::codes;

/// The extensions of the mesh files that can be linked.
pub const EXTENSIONS: [&str; 4] = ["obj", "stl", "gltf", "glb"];
/// The most triangles a linked mesh file may have.
const MAX_TRIANGLES: usize = 2_000_000;
/// The most bytes read of a file beside the one named: a material library or a buffer.
const MAX_BESIDE: u64 = 1 << 30;
/// How deep the parts of a file may be nested.
const MAX_DEPTH: usize = 64;
/// The largest size in meters a model is taken to have: a larger one is in centimeters or, when
/// it is still larger, in millimeters.
const IN_METERS: f64 = 50.0;
const IN_CENTIMETERS: f64 = 300.0;

/// A mesh file read.
pub(crate) struct Model {
    /// The mesh in the file's coordinates.
    pub mesh: TriMesh,
    /// The meters one unit of the file is: what the format says, else a guess by its size.
    pub scale: f64,
    /// Whether the second axis points up: by the format, else by what most files of it do.
    pub y_up: bool,
}

/// The extension of the file name `path` when it is one of a mesh file, in lower case.
pub(crate) fn extension(path: &Path) -> Option<String> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    EXTENSIONS
        .contains(&extension.as_str())
        .then_some(extension)
}

fn unreadable() -> Error {
    Error::new(codes::LINK_UNREADABLE)
}

fn bytes_of(ctx: &Context<'_>, path: &Path, limit: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    ctx.open_read(path)?
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| Error::new(arc_command::error::codes::PATH_IO).with_source(e))?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limit {
        return Err(unreadable());
    }
    Ok(bytes)
}

/// The path of the file `name` that the file `of` names beside it; `None` for one that leads out
/// of its folder.
fn beside(of: &Path, name: &str) -> Option<PathBuf> {
    // A name in an address has its spaces and letters written as `%20`.
    let mut plain = Vec::new();
    let mut rest = name.trim().as_bytes();
    while let Some((first, after)) = rest.split_first() {
        let code = after
            .get(..2)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok())
            .filter(|_| *first == b'%');
        plain.push(code.unwrap_or(*first));
        rest = if code.is_some() {
            after.get(2..).unwrap_or_default()
        } else {
            after
        };
    }
    let name = String::from_utf8(plain).ok()?.replace('\\', "/");
    let name = Path::new(&name);
    name.components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
        .then(|| of.with_file_name("").join(name))
}

/// Reads the mesh file at `path` with the extension `extension`.
///
/// # Errors
/// `ab.io.link_unreadable` for a file that is none or too large, `ab.io.link_empty` for one
/// without a face, and the path codes of the context.
pub(crate) fn read(ctx: &Context<'_>, path: &Path, extension: &str) -> Result<Model> {
    let limits = *ctx.limits();
    let bytes = bytes_of(ctx, path, limits.input_bytes)?;
    let mut options = ReadOptions::with_limits(limits);
    // A file beside it that is not there, or may not be read, leaves the model without colors.
    let near = |name: &str| bytes_of(ctx, &beside(path, name)?, MAX_BESIDE).ok();
    let wrong = |e: Error| unreadable().with_source(e);
    let (scene, linear) = match extension {
        "obj" => {
            let library = library_of(&bytes).and_then(|name| near(&name));
            let read = obj::read(&bytes, library.as_deref(), &mut options).map_err(wrong)?;
            (read.scene, false)
        }
        "stl" => (stl::read(&bytes, &mut options).map_err(wrong)?.scene, false),
        _ => {
            let read = gltf::read(&bytes, near, &mut options).map_err(wrong)?;
            (read.scene, true)
        }
    };
    let mesh = joined(&scene, linear, &limits)?;
    if mesh.triangle_count() == 0 {
        return Err(Error::new(codes::LINK_EMPTY));
    }
    if mesh.triangle_count() > MAX_TRIANGLES {
        return Err(unreadable());
    }
    let size = mesh.bounding_box();
    let size = size.max() - size.min();
    let largest = size.x.max(size.y).max(size.z);
    let scale = if linear || largest <= IN_METERS {
        1.0
    } else if largest <= IN_CENTIMETERS {
        0.01
    } else {
        0.001
    };
    Ok(Model {
        mesh,
        scale,
        y_up: extension != "stl",
    })
}

/// The name of the material library an OBJ file names.
fn library_of(bytes: &[u8]) -> Option<String> {
    bytes
        .split(|b| *b == b'\n')
        .find_map(|line| line.trim_ascii().strip_prefix(b"mtllib "))
        .map(|name| String::from_utf8_lossy(name).trim().to_owned())
}

fn matrix(transform: &Transform) -> Matrix4 {
    let mut m = Matrix4::identity();
    match *transform {
        Transform::Matrix(a) => {
            for (i, v) in a.iter().enumerate() {
                m[(i % 4, i / 4)] = f64::from(*v);
            }
        }
        Transform::Trs {
            translation,
            rotation,
            scale,
        } => {
            let [x, y, z, w] = rotation.map(f64::from);
            let turn = [
                [
                    1.0 - 2.0 * (y * y + z * z),
                    2.0 * (x * y - z * w),
                    2.0 * (x * z + y * w),
                ],
                [
                    2.0 * (x * y + z * w),
                    1.0 - 2.0 * (x * x + z * z),
                    2.0 * (y * z - x * w),
                ],
                [
                    2.0 * (x * z - y * w),
                    2.0 * (y * z + x * w),
                    1.0 - 2.0 * (x * x + y * y),
                ],
            ];
            for (r, row) in turn.iter().enumerate() {
                for (c, v) in row.iter().enumerate() {
                    m[(r, c)] = v * f64::from(scale[c]);
                }
                m[(r, 3)] = f64::from(translation[r]);
            }
        }
    }
    m
}

/// The parts of `scene` where its nodes place them, as one mesh with a color at each vertex.
/// `linear` says that the colors of the file are linear, not those of a screen.
fn joined(scene: &MeshScene, linear: bool, limits: &Limits) -> Result<TriMesh> {
    let mut placed: Vec<(usize, Matrix4)> = Vec::new();
    if scene.nodes.is_empty() {
        placed.extend((0..scene.meshes.len()).map(|i| (i, Matrix4::identity())));
    }
    let mut open: Vec<(usize, Matrix4, usize)> = (scene.roots.iter())
        .map(|r| (*r, Matrix4::identity(), 0))
        .collect();
    while let Some((at, parent, depth)) = open.pop() {
        let Some(node) = scene.nodes.get(at).filter(|_| depth < MAX_DEPTH) else {
            continue;
        };
        let here = parent * matrix(&node.transform);
        let group = node.mesh.and_then(|g| scene.mesh_groups.get(g));
        placed.extend(group.iter().flat_map(|g| &g.primitives).map(|p| (*p, here)));
        open.extend(node.children.iter().map(|c| (*c, here, depth + 1)));
    }
    let mut parts = Vec::new();
    for (at, place) in placed {
        let Some(part) = scene.meshes.get(at) else {
            continue;
        };
        let color = color_of(scene, part.material.as_deref(), linear);
        let mesh = part
            .mesh
            .transformed(&Transform3::from_matrix_unchecked(place))
            .map_err(|e| unreadable().with_source(e))?;
        let colors = vec![color; mesh.vertex_count()];
        parts.push(
            TriMeshBuilder::new(mesh.positions().to_vec(), mesh.triangles().to_vec())
                .channel(AttributeKey::Color, Channel::Vec4(colors))
                .build(limits)?,
        );
    }
    TriMesh::merge(&parts, limits)
}

/// The color of the material `name` of the scene, as a screen shows it.
fn color_of(scene: &MeshScene, name: Option<&str>, linear: bool) -> [f32; 4] {
    const PLAIN: [f32; 4] = [0.75, 0.75, 0.75, 1.0];
    let Some(material) = name.and_then(|n| scene.materials.iter().find(|m| m.name == n)) else {
        return PLAIN;
    };
    let [r, g, b, a] = material.base_color_factor.unwrap_or_else(|| {
        let [r, g, b] = material.diffuse.unwrap_or([PLAIN[0], PLAIN[1], PLAIN[2]]);
        [r, g, b, 1.0]
    });
    let screen = |v: f32| {
        let v = v.clamp(0.0, 1.0);
        if !linear {
            v
        } else if v <= 0.003_130_8 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        }
    };
    // Something a file says is not seen at all would not be found again.
    let clear = (a * material.opacity.unwrap_or(1.0)).clamp(0.1, 1.0);
    [screen(r), screen(g), screen(b), clear]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_beside_stays_in_its_folder() {
        let of = Path::new("/a/b/chair.gltf");
        assert_eq!(
            beside(of, "my%20parts/chair.bin"),
            Some(PathBuf::from("/a/b/my parts/chair.bin"))
        );
        for out in ["../x.bin", "/etc/passwd", "a/../../x", "%2e%2e/x"] {
            assert_eq!(beside(of, out), None, "{out}");
        }
    }
}
