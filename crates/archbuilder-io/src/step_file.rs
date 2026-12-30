//! STEP files (ISO 10303-21 with the schema of ISO 10303-214) of a mesh scene: every closed body is
//! a solid with plane faces, a body that is not closed is a surface, and each has its name and its
//! color. Triangles in one plane are one face.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

use arc_base::Tolerance;
use arc_base::math::{Point3, Vector3};
use arc_io_mesh::{Material, MeshScene};

/// The prefixes of the meter the format knows, by the meters in a unit.
fn unit(meters: f64) -> Option<&'static str> {
    [(1.0, "$"), (0.01, ".CENTI."), (0.001, ".MILLI.")]
        .into_iter()
        .find(|(m, _)| (m - meters).abs() < m * 1.0e-9)
        .map(|(_, prefix)| prefix)
}

/// A string of the file: letters outside of ASCII are written by their code.
fn quoted(text: &str) -> String {
    let mut out = String::from("'");
    for c in text.chars() {
        match c {
            '\'' => out.push_str("''"),
            '\\' => out.push_str("\\\\"),
            ' '..='~' => out.push(c),
            c if c.is_control() => out.push(' '),
            c if u32::from(c) <= 0xffff => {
                let _ = write!(out, "\\X2\\{:04X}\\X0\\", u32::from(c));
            }
            c => {
                let _ = write!(out, "\\X4\\{:08X}\\X0\\", u32::from(c));
            }
        }
    }
    out.push('\'');
    out
}

/// A number, which must have a point.
fn real(v: f64) -> String {
    let text = format!("{v:.9}");
    let text = text.trim_end_matches('0');
    if text == "-0." {
        "0.".to_owned()
    } else {
        text.to_owned()
    }
}

fn list(ids: &[usize]) -> String {
    let all: Vec<String> = ids.iter().map(|i| format!("#{i}")).collect();
    all.join(",")
}

struct File {
    text: String,
    last: usize,
}

impl File {
    fn add(&mut self, entity: &str) -> usize {
        self.last += 1;
        let _ = writeln!(self.text, "#{}={entity};", self.last);
        self.last
    }

    fn point(&mut self, p: Point3) -> usize {
        let [x, y, z] = [p.x, p.y, p.z].map(real);
        self.add(&format!("CARTESIAN_POINT('',({x},{y},{z}))"))
    }

    fn direction(&mut self, d: Vector3) -> usize {
        let [x, y, z] = [d.x, d.y, d.z].map(real);
        self.add(&format!("DIRECTION('',({x},{y},{z}))"))
    }

    fn placement(&mut self, at: Point3, axis: Vector3, across: Vector3) -> usize {
        let (at, axis, across) = (self.point(at), self.direction(axis), self.direction(across));
        self.add(&format!("AXIS2_PLACEMENT_3D('',#{at},#{axis},#{across})"))
    }
}

/// The root of `k` in a forest of joined sets.
fn root(parents: &mut [usize], mut k: usize) -> usize {
    while parents[k] != k {
        parents[k] = parents[parents[k]];
        k = parents[k];
    }
    k
}

/// A plane face: its normal and its loops, the outer one first.
struct Face {
    normal: Vector3,
    loops: Vec<Vec<usize>>,
}

/// A connected body.
struct Body {
    faces: Vec<Face>,
    closed: bool,
}

type Edges = HashMap<(usize, usize), Vec<usize>>;

/// Corners closer than the tolerance are one; triangles without an area are left out.
fn welded(
    positions: &[Point3],
    triangles: &[[u32; 3]],
    scale: f64,
) -> (Vec<Point3>, Vec<[usize; 3]>) {
    let step = Tolerance::DEFAULT.linear * scale;
    let mut known: HashMap<[i64; 3], usize> = HashMap::new();
    let mut points = Vec::new();
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a cell of the grid of the tolerance"
    )]
    let places: Vec<usize> = positions
        .iter()
        .map(|p| {
            let key = [p.x, p.y, p.z].map(|v| (v / step).round() as i64);
            *known.entry(key).or_insert_with(|| {
                points.push(*p);
                points.len() - 1
            })
        })
        .collect();
    let corners = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|i| usize::try_from(i).ok().and_then(|i| places.get(i).copied()));
        let t = [a?, b?, c?];
        (t[0] != t[1] && t[1] != t[2] && t[2] != t[0]).then_some(t)
    };
    let triangles = triangles.iter().filter_map(corners).collect();
    (points, triangles)
}

fn sides(t: [usize; 3]) -> [(usize, usize); 3] {
    [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]
}

fn cross(points: &[Point3], t: [usize; 3]) -> Vector3 {
    (points[t[1]] - points[t[0]]).cross(&(points[t[2]] - points[t[0]]))
}

/// The closed ways along `edges`. A way that meets itself is cut there, so no loop has a corner
/// twice.
fn loops(edges: &[(usize, usize)]) -> Vec<Vec<usize>> {
    let mut from: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (a, b) in edges {
        from.entry(*a).or_default().push(*b);
    }
    let mut out = Vec::new();
    while let Some(start) = from.iter().find(|(_, to)| !to.is_empty()).map(|(a, _)| *a) {
        let mut way = vec![start];
        while let Some(next) = way.last().and_then(|at| from.get_mut(at)?.pop()) {
            if let Some(k) = way.iter().position(|v| *v == next) {
                out.push(way.split_off(k));
            }
            way.push(next);
        }
        // An edge that leads nowhere belongs to no loop.
    }
    out
}

/// The connected bodies of a mesh with faces as large as they can be.
fn bodies(points: &[Point3], triangles: &[[usize; 3]], scale: f64) -> Vec<Body> {
    let mut edges: Edges = HashMap::new();
    for (k, t) in triangles.iter().enumerate() {
        for (a, b) in sides(*t) {
            edges.entry((a, b)).or_default().push(k);
        }
    }
    // The one triangle on the other side of an edge.
    let over = |(a, b): (usize, usize)| match (edges.get(&(a, b)), edges.get(&(b, a))) {
        (Some(one), Some(other)) if one.len() == 1 => match other.as_slice() {
            [k] => Some(*k),
            _ => None,
        },
        _ => None,
    };
    let normals: Vec<Vector3> = triangles.iter().map(|t| cross(points, *t)).collect();
    let least = Tolerance::DEFAULT.linear * scale;
    // A sliver has no direction of its own.
    let sliver = |k: usize| {
        let long = sides(triangles[k])
            .iter()
            .map(|(a, b)| (points[*b] - points[*a]).norm())
            .fold(0.0, f64::max);
        normals[k].norm() <= least * long
    };
    let mut whole: Vec<usize> = (0..triangles.len()).collect();
    let mut plane: Vec<usize> = (0..triangles.len()).collect();
    for (k, t) in triangles.iter().enumerate() {
        let mut lies = !sliver(k);
        for side in sides(*t) {
            let Some(other) = over(side) else { continue };
            let (a, b) = (root(&mut whole, k), root(&mut whole, other));
            whole[a] = b;
            let (n, m) = (normals[k], normals[other]);
            let level = n.dot(&m) > 0.0 && n.cross(&m).norm() <= 1.0e-6 * n.norm() * m.norm();
            // A sliver goes to its first neighbor.
            let flat = !lies || (level && !sliver(other));
            if flat {
                lies = true;
                let (a, b) = (root(&mut plane, k), root(&mut plane, other));
                plane[a] = b;
            }
        }
    }
    let mut grouped: BTreeMap<usize, BTreeMap<usize, Vec<usize>>> = BTreeMap::new();
    for k in 0..triangles.len() {
        let (body, face) = (root(&mut whole, k), root(&mut plane, k));
        grouped
            .entry(body)
            .or_default()
            .entry(face)
            .or_default()
            .push(k);
    }
    grouped
        .into_values()
        .map(|groups| {
            let closed = groups
                .values()
                .flatten()
                .all(|k| sides(triangles[*k]).into_iter().all(|s| over(s).is_some()));
            let faces: Vec<(Vector3, Vec<(usize, usize)>)> = groups
                .values()
                .map(|group| {
                    let of = root(&mut plane, group[0]);
                    let edge = group.iter().flat_map(|k| sides(triangles[*k]));
                    let edge =
                        edge.filter(|s| over(*s).is_none_or(|other| root(&mut plane, other) != of));
                    let normal: Vector3 = group.iter().map(|k| normals[*k]).sum();
                    (normal, edge.collect())
                })
                .collect();
            Body {
                faces: faced(points, faces, least),
                closed,
            }
        })
        .collect()
}

/// The faces from their edges, without the corners inside straight edges.
fn faced(points: &[Point3], faces: Vec<(Vector3, Vec<(usize, usize)>)>, least: f64) -> Vec<Face> {
    let mut near: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (a, b) in faces.iter().flat_map(|f| &f.1) {
        for (a, b) in [(*a, *b), (*b, *a)] {
            let list = near.entry(a).or_default();
            if !list.contains(&b) {
                list.push(b);
            }
        }
    }
    let straight = |v: usize| match near.get(&v).map(Vec::as_slice) {
        Some([a, b]) => {
            let (d, e) = (points[v] - points[*a], points[*b] - points[v]);
            d.dot(&e) > 0.0 && d.cross(&e).norm() <= least * d.norm().max(e.norm())
        }
        _ => false,
    };
    faces
        .into_iter()
        .filter_map(|(normal, edges)| {
            let normal = normal.try_normalize(0.0)?;
            let area = |l: &Vec<usize>| -> f64 {
                let from = points[l[0]];
                let parts = l
                    .windows(2)
                    .map(|w| (points[w[0]] - from).cross(&(points[w[1]] - from)));
                parts.sum::<Vector3>().norm()
            };
            let mut loops: Vec<Vec<usize>> = loops(&edges)
                .into_iter()
                .map(|l| l.into_iter().filter(|v| !straight(*v)).collect())
                .filter(|l: &Vec<usize>| l.len() > 2)
                .collect();
            loops.sort_by(|a, b| area(b).total_cmp(&area(a)));
            (!loops.is_empty()).then_some(Face { normal, loops })
        })
        .collect()
}

/// Writes a body and gives its solid or its surface.
fn body(file: &mut File, points: &[Point3], body: &Body, name: &str) -> usize {
    let mut corners: HashMap<usize, (usize, usize)> = HashMap::new();
    let mut curves: HashMap<(usize, usize), usize> = HashMap::new();
    let mut faces = Vec::new();
    for face in &body.faces {
        let mut bounds = Vec::new();
        for (n, l) in face.loops.iter().enumerate() {
            let mut edges = Vec::new();
            for (k, a) in l.iter().enumerate() {
                let b = l[(k + 1) % l.len()];
                let (low, high) = (*a.min(&b), *a.max(&b));
                let curve = if let Some(curve) = curves.get(&(low, high)) {
                    *curve
                } else {
                    for v in [low, high] {
                        if let Entry::Vacant(corner) = corners.entry(v) {
                            let at = file.point(points[v]);
                            let vertex = file.add(&format!("VERTEX_POINT('',#{at})"));
                            corner.insert((at, vertex));
                        }
                    }
                    let (from, to) = (corners[&low], corners[&high]);
                    let along = points[high] - points[low];
                    let long = along.norm();
                    let direction = file.direction(along / long);
                    let vector = file.add(&format!("VECTOR('',#{direction},1.)"));
                    let line = file.add(&format!("LINE('',#{},#{vector})", from.0));
                    let curve =
                        file.add(&format!("EDGE_CURVE('',#{},#{},#{line},.T.)", from.1, to.1));
                    curves.insert((low, high), curve);
                    curve
                };
                let way = if *a == low { ".T." } else { ".F." };
                edges.push(file.add(&format!("ORIENTED_EDGE('',*,*,#{curve},{way})")));
            }
            let edges = file.add(&format!("EDGE_LOOP('',({}))", list(&edges)));
            let kind = if n == 0 {
                "FACE_OUTER_BOUND"
            } else {
                "FACE_BOUND"
            };
            bounds.push(file.add(&format!("{kind}('',#{edges},.T.)")));
        }
        let first = &face.loops[0];
        let across = points[first[1]] - points[first[0]];
        let across = across - face.normal * across.dot(&face.normal);
        let place = file.placement(points[first[0]], face.normal, across / across.norm());
        let plane = file.add(&format!("PLANE('',#{place})"));
        faces.push(file.add(&format!(
            "ADVANCED_FACE('',({}),#{plane},.T.)",
            list(&bounds)
        )));
    }
    let (faces, name) = (list(&faces), quoted(name));
    if body.closed {
        let shell = file.add(&format!("CLOSED_SHELL('',({faces}))"));
        file.add(&format!("MANIFOLD_SOLID_BREP({name},#{shell})"))
    } else {
        let shell = file.add(&format!("OPEN_SHELL('',({faces}))"));
        file.add(&format!("SHELL_BASED_SURFACE_MODEL({name},(#{shell}))"))
    }
}

/// The look of a color.
fn style(file: &mut File, material: &Material) -> usize {
    let [r, g, b] = material
        .diffuse
        .unwrap_or([0.7; 3])
        .map(|v| real(f64::from(v)));
    let color = file.add(&format!(
        "COLOUR_RGB({},{r},{g},{b})",
        quoted(&material.name)
    ));
    let fill = file.add(&format!("FILL_AREA_STYLE_COLOUR('',#{color})"));
    let area = file.add(&format!("FILL_AREA_STYLE('',(#{fill}))"));
    let mut sides = vec![file.add(&format!("SURFACE_STYLE_FILL_AREA(#{area})"))];
    let opacity = f64::from(material.opacity.unwrap_or(1.0));
    if opacity < 1.0 {
        let clear = file.add(&format!(
            "SURFACE_STYLE_TRANSPARENT({})",
            real(1.0 - opacity)
        ));
        sides.push(file.add(&format!(
            "SURFACE_STYLE_RENDERING_WITH_PROPERTIES(.NORMAL_SHADING.,#{color},(#{clear}))"
        )));
    }
    let side = file.add(&format!("SURFACE_SIDE_STYLE('',({}))", list(&sides)));
    let usage = file.add(&format!("SURFACE_STYLE_USAGE(.BOTH.,#{side})"));
    file.add(&format!("PRESENTATION_STYLE_ASSIGNMENT((#{usage}))"))
}

/// What a file is called.
pub struct Head<'a> {
    /// The name of the project.
    pub project: &'a str,
    /// The program that writes it.
    pub application: &'a str,
    /// The time, an ISO 8601 date and time.
    pub time: &'a str,
    /// The name of the file.
    pub file: &'a str,
    /// The meters in a unit: 1, 0.01 or 0.001.
    pub meters: f64,
}

/// The text of `scene`; `None` when the format has no such unit.
#[must_use]
pub fn write(scene: &MeshScene, head: &Head<'_>) -> Option<String> {
    let prefix = unit(head.meters)?;
    let mut file = File {
        text: format!(
            "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME({},{},(''),(''),{},{},'');\n\
             FILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));\nENDSEC;\nDATA;\n",
            quoted(head.file),
            quoted(head.time),
            quoted(head.application),
            quoted(head.application),
        ),
        last: 0,
    };
    let f = &mut file;
    let context =
        f.add("APPLICATION_CONTEXT('core data for automotive mechanical design processes')");
    f.add(&format!(
        "APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#{context})"
    ));
    let name = quoted(head.project);
    let of = f.add(&format!("PRODUCT_CONTEXT('',#{context},'mechanical')"));
    let product = f.add(&format!("PRODUCT({name},{name},'',(#{of}))"));
    f.add(&format!(
        "PRODUCT_RELATED_PRODUCT_CATEGORY('part',$,(#{product}))"
    ));
    let formation = f.add(&format!("PRODUCT_DEFINITION_FORMATION('','',#{product})"));
    let design = f.add(&format!(
        "PRODUCT_DEFINITION_CONTEXT('part definition',#{context},'design')"
    ));
    let definition = f.add(&format!(
        "PRODUCT_DEFINITION('design','',#{formation},#{design})"
    ));
    let shape = f.add(&format!("PRODUCT_DEFINITION_SHAPE('','',#{definition})"));
    let length = f.add(&format!(
        "(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT({prefix},.METRE.))"
    ));
    let angle = f.add("(NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.))");
    let solid = f.add("(NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT())");
    let least = real(Tolerance::DEFAULT.linear / head.meters);
    let near = f.add(&format!(
        "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE({least}),#{length},'distance_accuracy_value','')"
    ));
    let space = f.add(&format!(
        "(GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{near})) \
         GLOBAL_UNIT_ASSIGNED_CONTEXT((#{length},#{angle},#{solid})) REPRESENTATION_CONTEXT('',''))"
    ));
    let mut items = vec![f.placement(Point3::origin(), Vector3::z(), Vector3::x())];
    let looks: BTreeMap<&str, usize> = scene
        .materials
        .iter()
        .map(|m| (m.name.as_str(), style(f, m)))
        .collect();
    let (mut styled, mut solids) = (Vec::new(), true);
    let scale = 1.0 / head.meters;
    for part in &scene.meshes {
        let (points, triangles) = welded(part.mesh.positions(), part.mesh.triangles(), scale);
        for one in bodies(&points, &triangles, scale) {
            if one.faces.is_empty() {
                continue;
            }
            solids &= one.closed;
            let id = body(f, &points, &one, &part.name);
            items.push(id);
            if let Some(look) = part.material.as_deref().and_then(|m| looks.get(m)) {
                styled.push(f.add(&format!("STYLED_ITEM('',(#{look}),#{id})")));
            }
        }
    }
    let kind = if solids {
        "ADVANCED_BREP_SHAPE_REPRESENTATION"
    } else {
        "SHAPE_REPRESENTATION"
    };
    let all = f.add(&format!("{kind}({name},({}),#{space})", list(&items)));
    f.add(&format!("SHAPE_DEFINITION_REPRESENTATION(#{shape},#{all})"));
    if !styled.is_empty() {
        f.add(&format!(
            "MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION('',({}),#{space})",
            list(&styled)
        ));
    }
    file.text.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    Some(file.text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cube with a square hole through it, from triangles with a needless corner in an edge.
    #[test]
    fn faces_in_one_plane_are_one_with_its_holes() {
        let ring = |s: f64, z: f64| {
            [[-s, -s], [s, -s], [s, s], [-s, s]].map(|[x, y]| Point3::new(x, y, z))
        };
        let mut points: Vec<Point3> = Vec::new();
        for (s, z) in [(2.0, 0.0), (1.0, 0.0), (2.0, 1.0), (1.0, 1.0)] {
            points.extend(ring(s, z));
        }
        let mut triangles: Vec<[u32; 3]> = Vec::new();
        let mut quad = |a: u32, b: u32, c: u32, d: u32| {
            triangles.extend([[a, b, c], [a, c, d]]);
        };
        for k in 0..4 {
            let n = (k + 1) % 4;
            quad(k, n, n + 8, k + 8);
            quad(n + 4, k + 4, k + 12, n + 12);
            quad(k + 8, n + 8, n + 12, k + 12);
            quad(n, k, k + 4, n + 4);
        }
        let (points, triangles) = welded(&points, &triangles, 1.0);
        let found = bodies(&points, &triangles, 1.0);
        assert_eq!(found.len(), 1);
        assert!(found[0].closed);
        let mut loops: Vec<usize> = found[0].faces.iter().map(|f| f.loops.len()).collect();
        loops.sort_unstable();
        assert_eq!(loops, [1, 1, 1, 1, 1, 1, 1, 1, 2, 2]);
        // Without a side it is a surface.
        let open = bodies(&points, &triangles[2..], 1.0);
        assert!(!open[0].closed);
    }

    #[test]
    fn words_and_numbers_are_written_as_the_format_wants() {
        assert_eq!(quoted("Kap\u{131} '1'"), "'Kap\\X2\\0131\\X0\\ ''1'''");
        assert_eq!([0.0, -1.5, 1.0e-12].map(real), ["0.", "-1.5", "0."]);
    }
}
