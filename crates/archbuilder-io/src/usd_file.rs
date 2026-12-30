//! `OpenUSD` text files (`.usda`) of a mesh scene: one transform for each element with the name,
//! the identifier and the kind of the element, its meshes, and a preview material for each color.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use arc_io_mesh::MeshScene;

/// A string of the file.
fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// What a scene is called and how large its unit is in meters.
pub struct Head<'a> {
    /// The name of the project.
    pub project: &'a str,
    /// The program that writes it.
    pub application: &'a str,
    /// The meters in a unit.
    pub meters: f64,
}

fn materials(out: &mut String, scene: &MeshScene) {
    out.push_str("    def Scope \"Materials\"\n    {\n");
    for (k, m) in scene.materials.iter().enumerate() {
        let [r, g, b, a] = m.base_color_factor.unwrap_or([0.7, 0.7, 0.7, 1.0]);
        let _ = write!(
            out,
            r#"        def Material "m{k}" (
            displayName = {name}
        )
        {{
            token outputs:surface.connect = </Model/Materials/m{k}/surface.outputs:surface>

            def Shader "surface"
            {{
                uniform token info:id = "UsdPreviewSurface"
                color3f inputs:diffuseColor = ({r}, {g}, {b})
                float inputs:metallic = {metal}
                float inputs:opacity = {a}
                float inputs:roughness = {rough}
                token outputs:surface
            }}
        }}
"#,
            name = quoted(&m.name),
            metal = m.metallic_factor.unwrap_or(0.0),
            rough = m.roughness_factor.unwrap_or(0.8),
        );
    }
    out.push_str("    }\n");
}

/// The text of `scene`, whose nodes are the elements. The model stays Z up, as the format allows.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    reason = "points are in single precision"
)]
pub fn write(scene: &MeshScene, head: &Head<'_>) -> String {
    let mut out = String::from("#usda 1.0\n(\n");
    let _ = write!(
        out,
        "    defaultPrim = \"Model\"\n    doc = {}\n    metersPerUnit = {}\n    upAxis = \"Z\"\n)\n\n",
        quoted(head.application),
        head.meters
    );
    let _ = write!(
        out,
        "def Xform \"Model\" (\n    displayName = {}\n    kind = \"assembly\"\n)\n{{\n",
        quoted(head.project)
    );
    if !scene.materials.is_empty() {
        materials(&mut out, scene);
    }
    let places: BTreeMap<&str, usize> = scene
        .materials
        .iter()
        .enumerate()
        .map(|(k, m)| (m.name.as_str(), k))
        .collect();
    let elements = scene.nodes.iter().filter_map(|n| Some((n, n.mesh?)));
    for (k, (node, group)) in elements.enumerate() {
        let _ = write!(
            out,
            "\n    def Xform \"e{k}\" (\n        displayName = {}\n        kind = \"component\"\n",
            quoted(&node.name)
        );
        let extras = node.preserved.extras.as_deref();
        let extras = extras.and_then(|e| serde_json::from_str::<serde_json::Value>(e).ok());
        if let Some(own) = extras.as_ref().and_then(|e| e.get("archbuilder")) {
            out.push_str("        customData = {\n            dictionary archbuilder = {\n");
            for key in ["id", "kind", "name"] {
                if let Some(value) = own.get(key).and_then(|v| v.as_str()) {
                    let _ = writeln!(out, "                string {key} = {}", quoted(value));
                }
            }
            out.push_str("            }\n        }\n");
        }
        out.push_str("    )\n    {\n");
        let parts = scene
            .mesh_groups
            .get(group)
            .map(|g| g.primitives.as_slice());
        let parts = parts.unwrap_or_default().iter();
        for (n, part) in parts.filter_map(|p| scene.meshes.get(*p)).enumerate() {
            let bound = part.material.as_deref().and_then(|m| places.get(m));
            let schema = if bound.is_some() {
                " (\n            prepend apiSchemas = [\"MaterialBindingAPI\"]\n        )"
            } else {
                ""
            };
            let _ = write!(out, "        def Mesh \"part{n}\"{schema}\n        {{\n");
            out.push_str("            uniform bool doubleSided = 1\n");
            let mut low = [f64::INFINITY; 3];
            let mut high = [f64::NEG_INFINITY; 3];
            let mut points = String::new();
            for p in part.mesh.positions() {
                for (i, v) in [p.x, p.y, p.z].into_iter().enumerate() {
                    low[i] = low[i].min(v);
                    high[i] = high[i].max(v);
                }
                let _ = write!(points, "({}, {}, {}), ", p.x as f32, p.y as f32, p.z as f32);
            }
            if !points.is_empty() {
                let [a, b] = [low, high].map(|c| c.map(|v| v as f32));
                let _ = writeln!(
                    out,
                    "            float3[] extent = [({}, {}, {}), ({}, {}, {})]",
                    a[0], a[1], a[2], b[0], b[1], b[2]
                );
            }
            let triangles = part.mesh.triangles();
            let counts = vec!["3"; triangles.len()].join(", ");
            let _ = writeln!(out, "            int[] faceVertexCounts = [{counts}]");
            let corners: Vec<String> = triangles.iter().flatten().map(u32::to_string).collect();
            let _ = writeln!(
                out,
                "            int[] faceVertexIndices = [{}]",
                corners.join(", ")
            );
            let _ = writeln!(
                out,
                "            point3f[] points = [{}]",
                points.trim_end_matches(", ")
            );
            out.push_str("            uniform token subdivisionScheme = \"none\"\n");
            if let Some(m) = bound {
                let _ = writeln!(
                    out,
                    "            rel material:binding = </Model/Materials/m{m}>"
                );
            }
            out.push_str("        }\n");
        }
        out.push_str("    }\n");
    }
    out.push_str("}\n");
    out
}
