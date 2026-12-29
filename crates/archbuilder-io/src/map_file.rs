//! Map files as links: reads a GeoJSON file into the buildings, roads, waters, greens and parcel
//! lines around a site, in meters east and north of a place near its middle.
//!
//! What a feature is and how high it stands is read from its properties by the keys of open map
//! data (`building`, `height`, `building:levels`, `highway`, `waterway`, `natural`, `landuse`,
//! `leisure`). An area without any of them is drawn by its outline, as a parcel is.

use arc_base::{Error, Limits, Result, Tolerance};
use arc_geom::solid_gen::prism;
use arc_mesh::{AttributeKey, Channel, TriMesh, TriMeshBuilder};
use archbuilder_model::floor::Boundary;
use archbuilder_model::geo;
use serde_json::{Map as Object, Value};

use crate::error::codes;

type P = [f64; 2];

/// The extensions of the map files that can be linked.
pub const EXTENSIONS: [&str; 2] = ["geojson", "json"];
/// The most features read of a file.
const MAX_FEATURES: usize = 50_000;
/// The most points of all features.
const MAX_POINTS: usize = 1_000_000;
/// The height of a storey and of a building that says neither its height nor its storeys, in
/// meters.
const STOREY: f64 = 3.0;
const PLAIN_HEIGHT: f64 = 6.0;
/// The tallest building taken from a file.
const TALLEST: f64 = 1_000.0;
/// How thick what lies on the ground is drawn.
const THIN: f64 = 0.02;
/// The width of the line of a parcel.
const LINE: f64 = 0.3;

/// What a feature is.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    /// From the lower to the upper height.
    Building(f64, f64),
    /// The width when it is a line.
    Road(f64),
    Water(f64),
    Green,
    /// Only its outline is drawn.
    Outline,
}

impl Kind {
    /// The color, and how high above the ground it lies: what lies over another is drawn over it.
    const fn look(self) -> ([f32; 4], f64) {
        match self {
            Self::Building(..) => ([0.86, 0.85, 0.82, 1.0], 0.0),
            Self::Road(_) => ([0.52, 0.53, 0.55, 1.0], 0.06),
            Self::Water(_) => ([0.45, 0.66, 0.85, 1.0], 0.04),
            Self::Green => ([0.62, 0.77, 0.52, 1.0], 0.02),
            Self::Outline => ([0.72, 0.30, 0.20, 1.0], 0.08),
        }
    }

    const fn width(self) -> f64 {
        match self {
            Self::Road(w) | Self::Water(w) => w,
            _ => LINE,
        }
    }
}

enum Shape {
    /// The outer ring and its holes.
    Area(Vec<Vec<P>>),
    Line(Vec<P>),
}

/// A map read.
pub(crate) struct Map {
    /// What the coordinates are read against: a longitude and latitude, or an easting and northing.
    pub at: P,
    /// Whether the file is in degrees.
    pub degrees: bool,
    /// The middle of what it shows, in meters from `at`.
    pub middle: P,
    features: Vec<(Kind, Shape)>,
}

fn unreadable() -> Error {
    Error::new(codes::LINK_UNREADABLE)
}

fn number(value: &Value) -> Option<f64> {
    let text = match value {
        Value::Number(n) => return n.as_f64().filter(|v| v.is_finite()),
        Value::String(text) => text.trim().replace(',', "."),
        _ => return None,
    };
    let end = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(text.len());
    text.get(..end)?
        .parse()
        .ok()
        .filter(|v: &f64| v.is_finite())
}

/// What the feature with the properties `tags` is.
fn kind_of(tags: Option<&Object<String, Value>>) -> Kind {
    let word = |key: &str| {
        let value = tags?.get(key)?;
        let word = value.as_str().map(str::to_ascii_lowercase);
        word.or_else(|| value.as_bool().map(|b| b.to_string()))
            .filter(|w| !matches!(w.as_str(), "" | "no" | "false"))
    };
    let size = |keys: &[&str]| {
        keys.iter()
            .find_map(|k| number(tags?.get(*k)?))
            .filter(|v| (0.0..=TALLEST).contains(v))
    };
    let storeys = |keys: &[&str]| size(keys).map(|n| n * STOREY);
    let height = size(&["height", "building:height", "Height", "yukseklik"])
        .or_else(|| storeys(&["building:levels", "levels", "num_floors", "kat_adedi"]));
    let part = word("building").or_else(|| word("building:part"));
    if part.is_some() || height.is_some_and(|h| h > 0.0) && word("highway").is_none() {
        let low = size(&["min_height"])
            .or_else(|| storeys(&["building:min_level"]))
            .unwrap_or(0.0);
        let high = height.filter(|h| *h > low + 0.1);
        return Kind::Building(low, high.unwrap_or(low + PLAIN_HEIGHT));
    }
    let width = size(&["width"]).filter(|w| (0.3..=100.0).contains(w));
    if let Some(road) = word("highway") {
        let usual = match road.as_str() {
            "motorway" | "trunk" => 14.0,
            "primary" => 12.0,
            "secondary" | "tertiary" => 9.0,
            "service" | "track" => 4.0,
            "footway" | "path" | "steps" | "cycleway" | "corridor" => 2.0,
            _ => 6.0,
        };
        return Kind::Road(width.unwrap_or(usual));
    }
    if word("railway").is_some() {
        return Kind::Road(width.unwrap_or(3.0));
    }
    let natural = word("natural");
    if word("waterway").is_some()
        || word("water").is_some()
        || matches!(natural.as_deref(), Some("water" | "coastline"))
    {
        return Kind::Water(width.unwrap_or(3.0));
    }
    let land = word("landuse");
    if matches!(
        natural.as_deref(),
        Some("wood" | "grassland" | "scrub" | "heath")
    ) || matches!(
        land.as_deref(),
        Some("grass" | "forest" | "meadow" | "orchard" | "vineyard" | "recreation_ground")
    ) || matches!(
        word("leisure").as_deref(),
        Some("park" | "garden" | "pitch" | "playground")
    ) {
        return Kind::Green;
    }
    Kind::Outline
}

/// Collects the shapes of a file as it gives them.
#[derive(Default)]
struct Reader {
    features: Vec<(Kind, Shape)>,
    points: usize,
}

impl Reader {
    fn line(&mut self, value: &Value) -> Option<Vec<P>> {
        let line: Option<Vec<P>> = value
            .as_array()?
            .iter()
            .map(|p| Some([p.get(0)?.as_f64()?, p.get(1)?.as_f64()?]))
            .collect();
        let line = line?;
        self.points += line.len();
        (line.iter().flatten().all(|v| v.is_finite())).then_some(line)
    }

    fn area(&mut self, kind: Kind, rings: &Value) -> Option<()> {
        let mut out = Vec::new();
        for ring in rings.as_array()? {
            let mut ring = self.line(ring)?;
            if ring.first() == ring.last() {
                ring.pop();
            }
            if ring.len() >= 3 {
                out.push(ring);
            }
        }
        if kind == Kind::Outline {
            for mut ring in out {
                ring.extend(ring.first().copied());
                self.features.push((kind, Shape::Line(ring)));
            }
        } else if !out.is_empty() {
            self.features.push((kind, Shape::Area(out)));
        }
        Some(())
    }

    /// Reads a geometry; one that is not what it says it is, is left out.
    fn geometry(&mut self, kind: Kind, geometry: &Value) -> Option<()> {
        let parts = geometry.get("coordinates");
        match geometry.get("type")?.as_str()? {
            "Polygon" => self.area(kind, parts?),
            "MultiPolygon" => {
                for part in parts?.as_array()? {
                    self.area(kind, part);
                }
                Some(())
            }
            "LineString" => {
                let line = self.line(parts?)?;
                self.features.push((kind, Shape::Line(line)));
                Some(())
            }
            "MultiLineString" => {
                for part in parts?.as_array()? {
                    let line = self.line(part)?;
                    self.features.push((kind, Shape::Line(line)));
                }
                Some(())
            }
            "GeometryCollection" => {
                // The depth of the file is bounded by its reader.
                for part in geometry.get("geometries")?.as_array()? {
                    self.geometry(kind, part);
                }
                Some(())
            }
            _ => None,
        }
    }
}

/// Reads the GeoJSON text `bytes`.
///
/// # Errors
/// `ab.io.link_unreadable` for bytes that are no GeoJSON or hold too much, `ab.io.link_empty` when
/// nothing in it can be drawn.
pub(crate) fn read(bytes: &[u8]) -> Result<Map> {
    let file: Value = serde_json::from_slice(bytes).map_err(|_| unreadable())?;
    let mut reader = Reader::default();
    let one = [&file];
    let features: Vec<&Value> = match file.get("type").and_then(Value::as_str) {
        Some("FeatureCollection") => file
            .get("features")
            .and_then(Value::as_array)
            .ok_or_else(unreadable)?
            .iter()
            .collect(),
        Some(_) => one.to_vec(),
        None => return Err(unreadable()),
    };
    if features.len() > MAX_FEATURES {
        return Err(unreadable());
    }
    for feature in features {
        let kind = kind_of(feature.get("properties").and_then(Value::as_object));
        let geometry = match feature.get("geometry") {
            Some(geometry) => geometry,
            None => feature,
        };
        reader.geometry(kind, geometry);
        if reader.points > MAX_POINTS || reader.features.len() > MAX_FEATURES {
            return Err(unreadable());
        }
    }
    let mut features = reader.features;
    let points = |features: &[(Kind, Shape)]| {
        let all = features.iter().flat_map(|(_, shape)| match shape {
            Shape::Area(rings) => rings.iter().flatten().copied().collect::<Vec<P>>(),
            Shape::Line(line) => line.clone(),
        });
        all.fold(None, |found: Option<(P, P)>, p| {
            let (lo, hi) = found.unwrap_or((p, p));
            Some((
                [lo[0].min(p[0]), lo[1].min(p[1])],
                [hi[0].max(p[0]), hi[1].max(p[1])],
            ))
        })
    };
    let (lo, hi) = points(&features).ok_or_else(|| Error::new(codes::LINK_EMPTY))?;
    let degrees = lo[0] >= -180.0 && hi[0] <= 180.0 && lo[1] >= -85.0 && hi[1] <= 85.0;
    // A round place: the file with a building more is read against the same one.
    let round = if degrees { 100.0 } else { 0.001 };
    let at = [0, 1].map(|k: usize| (f64::midpoint(lo[k], hi[k]) * round).round() / round);
    let to = |p: P| {
        if degrees {
            geo::beside(at, p)
        } else {
            [p[0] - at[0], p[1] - at[1]]
        }
    };
    for (_, shape) in &mut features {
        match shape {
            Shape::Area(rings) => rings.iter_mut().flatten().for_each(|p| *p = to(*p)),
            Shape::Line(line) => line.iter_mut().for_each(|p| *p = to(*p)),
        }
    }
    let (lo, hi) = (to(lo), to(hi));
    Ok(Map {
        at,
        degrees,
        middle: [f64::midpoint(lo[0], hi[0]), f64::midpoint(lo[1], hi[1])],
        features,
    })
}

/// The strip of `width` along `line`: a rectangle for each of its pieces, longer by half the width
/// at each end so that the corners close.
fn strip(line: &[P], width: f64, z: f64, points: &mut Vec<[f64; 3]>, faces: &mut Vec<[u32; 3]>) {
    let h = width / 2.0;
    for (a, b) in line.iter().zip(line.iter().skip(1)) {
        let d = [b[0] - a[0], b[1] - a[1]];
        let long = d[0].hypot(d[1]);
        if long < 1.0e-6 {
            continue;
        }
        let (u, v) = (d[0] / long * h, d[1] / long * h);
        let first = u32::try_from(points.len()).unwrap_or(u32::MAX - 4);
        points.extend([
            [a[0] - u + v, a[1] - v - u, z],
            [b[0] + u + v, b[1] + v - u, z],
            [b[0] + u - v, b[1] + v + u, z],
            [a[0] - u - v, a[1] - v + u, z],
        ]);
        faces.extend([[first, first + 1, first + 2], [first, first + 2, first + 3]]);
    }
}

impl Map {
    /// The mesh of the map, with a color at each vertex. A building whose outline `own` takes is
    /// left out: it is the one the project draws itself.
    ///
    /// # Errors
    /// `ab.io.link_empty` when nothing can be drawn, and the limits of the mesh.
    pub fn mesh(&self, own: impl Fn(&[P]) -> bool, limits: &Limits) -> Result<TriMesh> {
        let mut positions = Vec::new();
        let mut faces = Vec::new();
        let mut colors = Vec::new();
        for (kind, shape) in &self.features {
            let (color, lift) = kind.look();
            match shape {
                Shape::Line(line) => {
                    strip(line, kind.width(), lift + THIN, &mut positions, &mut faces);
                }
                Shape::Area(rings) => {
                    let (low, high) = match kind {
                        Kind::Building(low, high) => (*low, *high),
                        _ => (lift, lift + THIN),
                    };
                    let building = matches!(kind, Kind::Building(..));
                    if building && rings.first().is_some_and(|ring| own(ring)) {
                        continue;
                    }
                    // An outline that crosses itself is no area.
                    let solid = Boundary::polygons(rings.clone())
                        .region()
                        .and_then(|region| {
                            prism(&region, low, high - low, 0.1, &Tolerance::DEFAULT, limits)
                        });
                    let mesh = solid
                        .and_then(|s| TriMesh::from_polyhedron(&s, &Tolerance::DEFAULT, limits));
                    let Ok(mesh) = mesh else {
                        continue;
                    };
                    let first = u32::try_from(positions.len()).unwrap_or(u32::MAX);
                    positions.extend(mesh.positions().iter().map(|p| [p.x, p.y, p.z]));
                    faces.extend(
                        (mesh.triangles().iter()).map(|t| t.map(|i| first.saturating_add(i))),
                    );
                }
            }
            colors.resize(positions.len(), color);
        }
        if faces.is_empty() {
            return Err(Error::new(codes::LINK_EMPTY));
        }
        let positions = positions.into_iter().map(Into::into).collect();
        TriMeshBuilder::new(positions, faces)
            .channel(AttributeKey::Color, Channel::Vec4(colors))
            .build(limits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_properties_say_what_a_feature_is() {
        let of = |text: &str| {
            kind_of(
                serde_json::from_str::<Value>(text)
                    .unwrap_or_default()
                    .as_object(),
            )
        };
        assert_eq!(
            of(r#"{"building": "yes", "height": "12,5 m"}"#),
            Kind::Building(0.0, 12.5)
        );
        assert_eq!(
            of(r#"{"building": true, "building:levels": "4"}"#),
            Kind::Building(0.0, 12.0)
        );
        assert_eq!(of(r#"{"highway": "residential"}"#), Kind::Road(6.0));
        assert_eq!(of(r#"{"natural": "water"}"#), Kind::Water(3.0));
        assert_eq!(of(r#"{"building": "no", "Ada": "101"}"#), Kind::Outline);
        assert_eq!(kind_of(None), Kind::Outline);
    }
}
