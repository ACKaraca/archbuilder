//! gbXML for energy analysis: each enclosed room as a space with its floor, ceiling or roof and
//! wall surfaces, the doors and windows on the walls, what the surfaces are made of layer by
//! layer, and what throws a shadow on the building.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use arc_base::id::Identifier;
use arc_base::{ObjectId, Result};
use arc_command::{CommandSpec, Context, Permission, Registry, UndoBehavior};
use archbuilder_model::element_type::{Layers, TypeKind, type_of};
use archbuilder_model::insert::{self, Kind};
use archbuilder_model::material::Library;
use archbuilder_model::room::{self, Entry};
use archbuilder_model::wall::Wall;
use archbuilder_model::{floor, loads, phase, roof, shading, spatial, types};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::issue::{Msg, escape};

/// Writes the rooms as gbXML.
pub const EXPORT_GBXML: &str = "archbuilder.file.export_gbxml";

/// The reach from a room's face through a wall to what lies behind it, in meters.
const BEHIND: f64 = 0.6;

/// How far the top of a slab may lie from the floor or ceiling of a room it is the build of, and
/// the eaves of a roof from the ceiling under it, in meters.
const SLAB_REACH: f64 = 0.8;
const ROOF_REACH: f64 = 1.5;

/// Parameters of `archbuilder.file.export_gbxml`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportGbxml {
    /// The `.xml` file.
    pub path: String,
}

/// What the export wrote.
#[derive(Debug, Serialize, JsonSchema)]
pub struct GbxmlExported {
    /// The spaces.
    pub spaces: usize,
    /// The surfaces.
    pub surfaces: usize,
    /// The doors and windows.
    pub openings: usize,
    /// The builds of walls, slabs and roofs with their layers.
    pub constructions: usize,
    /// The faces that throw a shadow.
    pub shades: usize,
    /// Materials of those layers without a conductivity: an analysis cannot count with them.
    pub incomplete: Vec<String>,
    /// Rooms left out because they are not enclosed.
    pub skipped: usize,
}

type P2 = [f64; 2];

fn inside(polygon: &[P2], p: P2) -> bool {
    let mut odd = false;
    for (i, a) in polygon.iter().enumerate() {
        let b = polygon[(i + 1) % polygon.len()];
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        {
            odd = !odd;
        }
    }
    odd
}

/// `polygon` wound counterclockwise, or clockwise for a hole.
fn wound(polygon: &[P2], hole: bool) -> Vec<P2> {
    let twice: f64 = polygon
        .iter()
        .zip(polygon.iter().cycle().skip(1))
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum();
    let mut out = polygon.to_vec();
    if (twice > 0.0) == hole {
        out.reverse();
    }
    out
}

fn geometry(points: &[[f64; 3]]) -> String {
    let mut out = String::from("<PlanarGeometry><PolyLoop>");
    for p in points {
        out.push_str("<CartesianPoint>");
        for v in p {
            let _ = write!(out, "<Coordinate>{v:.4}</Coordinate>");
        }
        out.push_str("</CartesianPoint>");
    }
    out.push_str("</PolyLoop></PlanarGeometry>");
    out
}

/// A door or window of a storey: its centre in plan, width, sill, height and type.
struct Hole {
    center: P2,
    width: f64,
    sill: f64,
    height: f64,
    kind: &'static str,
}

fn holes(snapshot: &arc_doc::Snapshot, storey: ObjectId) -> Vec<Hole> {
    let mut out = Vec::new();
    for wall in spatial::walls(snapshot, storey) {
        let at = |i: usize| types::meters(&wall.values, i);
        let (Some(x0), Some(y0), Some(x1), Some(y1)) = (
            at(types::wall::START_X),
            at(types::wall::START_Y),
            at(types::wall::END_X),
            at(types::wall::END_Y),
        ) else {
            continue;
        };
        let length = (x1 - x0).hypot(y1 - y0);
        if length < 1e-6 {
            continue;
        }
        // shortcut: openings of an arc wall are placed on its chord; project onto the arc when
        // curved facades have to be exact.
        for (_, item) in insert::hosted(snapshot, wall.id) {
            let t = item.distance / length;
            out.push(Hole {
                center: [x0 + (x1 - x0) * t, y0 + (y1 - y0) * t],
                width: item.width,
                sill: item.sill,
                height: item.height,
                kind: match item.kind {
                    Kind::Door => "NonSlidingDoor",
                    Kind::Window => "FixedWindow",
                    _ => "Air",
                },
            });
        }
    }
    out
}

/// The builds the surfaces are of: the type records with layers, and the slabs and roofs by
/// their outlines.
struct Builds<'a> {
    snapshot: &'a arc_doc::Snapshot,
    /// The slabs and roofs with a type: the type, the plan, whether it is a roof and the height
    /// of the top; a roof has that of its eaves.
    slabs: Vec<(ObjectId, Vec<Vec<P2>>, bool, f64)>,
    /// The types some surface is of.
    used: BTreeSet<ObjectId>,
}

impl<'a> Builds<'a> {
    fn of(snapshot: &'a arc_doc::Snapshot) -> Self {
        let mut slabs = Vec::new();
        for object in spatial::objects(snapshot, types::FLOOR) {
            if phase::is_demolished(snapshot, object.id) {
                continue;
            }
            if let Some(t) = layered(snapshot, TypeKind::Floor, &object)
                && let Some(d) = floor::Derived::of(snapshot, &object)
            {
                slabs.push((t, d.boundary.flattened(0.05), false, d.top));
            }
        }
        for object in spatial::objects(snapshot, types::ROOF) {
            if phase::is_demolished(snapshot, object.id) {
                continue;
            }
            if let Some(t) = layered(snapshot, TypeKind::Roof, &object)
                && let Ok(d) = roof::Derived::of(snapshot, &object)
            {
                slabs.push((t, vec![d.surface.outline.clone()], true, d.surface.base));
            }
        }
        Self {
            snapshot,
            slabs,
            used: BTreeSet::new(),
        }
    }

    /// The build of the wall that the face `a` to `b` lies on.
    fn wall(&mut self, a: P2, b: P2, walls: &[(ObjectId, Wall)]) -> Option<ObjectId> {
        let wall = spatial::get(self.snapshot, loads::wall_along(a, b, walls)?)?;
        let found = layered(self.snapshot, TypeKind::Wall, &wall)?;
        self.used.insert(found);
        Some(found)
    }

    /// The build of what lies at the height `z` over or under `p`: the slab or roof whose top is
    /// nearest to it.
    fn slab(&mut self, p: P2, z: f64) -> Option<ObjectId> {
        let holds = |loops: &[Vec<P2>]| {
            loops.first().is_some_and(|l| inside(l, p))
                && !loops.iter().skip(1).any(|h| inside(h, p))
        };
        let found = self
            .slabs
            .iter()
            .filter(|(_, loops, slopes, top)| {
                (top - z).abs() <= if *slopes { ROOF_REACH } else { SLAB_REACH } && holds(loops)
            })
            .min_by(|a, b| (a.3 - z).abs().total_cmp(&(b.3 - z).abs()))?
            .0;
        self.used.insert(found);
        Some(found)
    }

    /// The constructions, layers and materials of the types in use.
    fn text(&self) -> (String, Vec<String>) {
        let library = Library::of(self.snapshot);
        let (mut constructions, mut lists) = (String::new(), String::new());
        // A material of gbXML has its thickness with it.
        let mut materials: BTreeMap<(String, u64), usize> = BTreeMap::new();
        for id in &self.used {
            let Some(record) = spatial::get(self.snapshot, *id) else {
                continue;
            };
            let Some(layers) = Layers::from_values(&record.values) else {
                continue;
            };
            let key = id.as_u128();
            let u = loads::conductance(&library, &layers).map_or_else(String::new, |u| {
                format!("<U-value unit=\"WPerSquareMeterK\">{u:.4}</U-value>")
            });
            let _ = writeln!(
                constructions,
                "<Construction id=\"co-{key:032x}\">{u}<LayerId layerIdRef=\"la-{key:032x}\"/><Name>{}</Name></Construction>",
                escape(types::text(&record.values, 0).unwrap_or_default())
            );
            let _ = write!(lists, "<Layer id=\"la-{key:032x}\">");
            for layer in layers.layers.iter().filter(|l| l.thickness > 0.0) {
                let next = materials.len() + 1;
                let n = *materials
                    .entry((layer.material.clone(), layer.thickness.to_bits()))
                    .or_insert(next);
                let _ = write!(lists, "<MaterialId materialIdRef=\"ma-{n}\"/>");
            }
            lists.push_str("</Layer>\n");
        }
        let mut out = constructions + &lists;
        let mut incomplete = BTreeSet::new();
        for ((name, thickness), n) in &materials {
            let thickness = f64::from_bits(*thickness);
            let known = library.get(name).filter(|m| m.conductivity > 0.0);
            if known.is_none() {
                incomplete.insert(name.clone());
            }
            let _ = write!(
                out,
                "<Material id=\"ma-{n}\"><Name>{}</Name><Thickness unit=\"Meters\">{thickness:.4}</Thickness>",
                escape(name)
            );
            if let Some(m) = known {
                let _ = write!(
                    out,
                    "<R-value unit=\"SquareMeterKPerW\">{:.4}</R-value><Conductivity unit=\"WPerMeterK\">{:.4}</Conductivity><Density unit=\"KgPerCubicM\">{:.1}</Density><SpecificHeat unit=\"JPerKgK\">{:.0}</SpecificHeat>",
                    thickness / m.conductivity,
                    m.conductivity,
                    m.density,
                    m.heat_capacity
                );
            }
            out.push_str("</Material>\n");
        }
        (out, incomplete.into_iter().collect())
    }
}

/// The type of `object` when it has layers.
fn layered(
    snapshot: &arc_doc::Snapshot,
    kind: TypeKind,
    object: &arc_doc::Object,
) -> Option<ObjectId> {
    let found = type_of(snapshot, kind, &object.values)?;
    Layers::from_values(&found.values)
        .is_some_and(|l| l.total() > 0.0)
        .then_some(found.id)
}

struct Writer {
    surfaces: String,
    count: usize,
    openings: usize,
}

impl Writer {
    fn surface(
        &mut self,
        (kind, build): (&str, Option<ObjectId>),
        spaces: &[&str],
        points: &[[f64; 3]],
        openings: &str,
    ) {
        self.count += 1;
        let n = self.count;
        let _ = write!(
            self.surfaces,
            "<Surface id=\"su-{n}\" surfaceType=\"{kind}\"{}><Name>{kind} {n}</Name>",
            build.map_or_else(String::new, |b| {
                format!(" constructionIdRef=\"co-{:032x}\"", b.as_u128())
            })
        );
        for space in spaces {
            let _ = write!(self.surfaces, "<AdjacentSpaceId spaceIdRef=\"{space}\"/>");
        }
        let _ = writeln!(self.surfaces, "{}{openings}</Surface>", geometry(points));
    }

    /// The doors and windows that stand in the wall behind the face `a` to `b`.
    fn openings_on(&mut self, a: P2, b: P2, base: f64, top: f64, holes: &[Hole]) -> String {
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        let along = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
        let mut out = String::new();
        for hole in holes {
            let d = [hole.center[0] - a[0], hole.center[1] - a[1]];
            let t = d[0] * along[0] + d[1] * along[1];
            let off = (d[0] * along[1] - d[1] * along[0]).abs();
            if !(0.0..=length).contains(&t) || off > BEHIND {
                continue;
            }
            let (from, to) = (
                (t - hole.width / 2.0).max(0.0),
                (t + hole.width / 2.0).min(length),
            );
            let (low, high) = (base + hole.sill, (base + hole.sill + hole.height).min(top));
            let p = |s: f64, z: f64| [a[0] + along[0] * s, a[1] + along[1] * s, z];
            self.openings += 1;
            let _ = write!(
                out,
                "<Opening id=\"op-{}\" openingType=\"{}\">{}</Opening>",
                self.openings,
                hole.kind,
                geometry(&[p(from, low), p(to, low), p(to, high), p(from, high)])
            );
        }
        out
    }
}

fn height(snapshot: &arc_doc::Snapshot, entry: &Entry) -> f64 {
    room::shape(snapshot, entry).map_or_else(|| (entry.top - entry.base).max(0.0), |s| s.height)
}

#[allow(clippy::too_many_lines, reason = "one walk over the storeys and rooms")]
fn document(snapshot: &arc_doc::Snapshot) -> (String, GbxmlExported) {
    let mut writer = Writer {
        surfaces: String::new(),
        count: 0,
        openings: 0,
    };
    let mut builds = Builds::of(snapshot);
    let (mut spaces, mut skipped) = (0, 0);
    let mut buildings = String::new();
    for building in spatial::buildings(snapshot) {
        let storeys = spatial::storeys(snapshot, building.id);
        let mut body = String::new();
        let mut area = 0.0;
        let mut levels = String::new();
        for (level, storey) in storeys.iter().enumerate() {
            let id = storey.storey.id;
            let name = types::text(&storey.storey.values, types::storey::NAME).unwrap_or_default();
            let _ = writeln!(
                levels,
                "<BuildingStorey id=\"st-{:032x}\"><Name>{}</Name><Level>{:.4}</Level></BuildingStorey>",
                id.as_u128(),
                escape(name),
                storey.elevation()
            );
            let entries = room::of_storey(snapshot, id);
            let rooms: Vec<(String, &Entry, Vec<P2>)> = entries
                .iter()
                .filter(|e| e.area().is_some())
                .map(|e| {
                    let id = format!("sp-{:032x}", e.id.as_u128());
                    (id, e, wound(&e.footprint.polygon, false))
                })
                .collect();
            skipped += entries.len() - rooms.len();
            let holes = holes(snapshot, id);
            let walls = floor::storey_walls(snapshot, id);
            for (i, (space, entry, outline)) in rooms.iter().enumerate() {
                let Some(net) = entry.area() else {
                    continue;
                };
                let (base, top) = (entry.base, entry.base + height(snapshot, entry));
                spaces += 1;
                area += net;
                let floor: Vec<[f64; 3]> =
                    outline.iter().rev().map(|p| [p[0], p[1], base]).collect();
                let _ = writeln!(
                    body,
                    "<Space id=\"{space}\" buildingStoreyIdRef=\"st-{:032x}\"><Name>{}</Name><Area>{net:.3}</Area><Volume>{:.3}</Volume>{}</Space>",
                    id.as_u128(),
                    escape(&entry.room.name),
                    net * (top - base),
                    geometry(&floor)
                );
                let low = if level == 0 {
                    "SlabOnGrade"
                } else {
                    "InteriorFloor"
                };
                let build = builds.slab(entry.room.point, base);
                writer.surface((low, build), &[space], &floor, "");
                let high = if level + 1 == storeys.len() {
                    "Roof"
                } else {
                    "Ceiling"
                };
                let ceiling: Vec<[f64; 3]> = outline.iter().map(|p| [p[0], p[1], top]).collect();
                let build = builds.slab(entry.room.point, top);
                writer.surface((high, build), &[space], &ceiling, "");
                let loops = std::iter::once(outline.clone())
                    .chain(entry.footprint.holes.iter().map(|h| wound(h, true)));
                for edge_loop in loops {
                    for (k, &a) in edge_loop.iter().enumerate() {
                        let b = edge_loop[(k + 1) % edge_loop.len()];
                        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
                        if length < 0.01 {
                            continue;
                        }
                        let behind = [
                            (a[0] + b[0]) / 2.0 + (b[1] - a[1]) / length * BEHIND,
                            (a[1] + b[1]) / 2.0 - (b[0] - a[0]) / length * BEHIND,
                        ];
                        // shortcut: a wall with no room behind it counts as exterior, and a
                        // wall shared by two rooms is written once, with the first room's extent.
                        let other = rooms.iter().position(|(_, _, p)| inside(p, behind));
                        let (kind, adjacent): (&str, Vec<&str>) = match other {
                            Some(j) if j < i => continue,
                            Some(j) if j > i => {
                                ("InteriorWall", vec![space.as_str(), rooms[j].0.as_str()])
                            }
                            _ => ("ExteriorWall", vec![space.as_str()]),
                        };
                        let openings = writer.openings_on(a, b, base, top, &holes);
                        let face = [
                            [a[0], a[1], base],
                            [b[0], b[1], base],
                            [b[0], b[1], top],
                            [a[0], a[1], top],
                        ];
                        let build = builds.wall(a, b, &walls);
                        writer.surface((kind, build), &adjacent, &face, &openings);
                    }
                }
            }
        }
        let name = types::text(&building.values, 0).unwrap_or_default();
        let _ = write!(
            buildings,
            "<Building id=\"bl-{:032x}\" buildingType=\"Unknown\"><Name>{}</Name><Area>{area:.3}</Area>\n{levels}{body}</Building>\n",
            building.id.as_u128(),
            escape(name)
        );
    }
    let surfaces = writer.count;
    if spaces > 0 {
        for shade in shading::of(snapshot) {
            writer.surface(("Shade", None), &[], &shade.points, "");
        }
    }
    let project = spatial::project(snapshot);
    let title = project
        .as_ref()
        .and_then(|p| types::text(&p.values, 0))
        .unwrap_or_default();
    let (materials, incomplete) = builds.text();
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <gbXML xmlns=\"http://www.gbxml.org/schema\" version=\"6.01\" temperatureUnit=\"C\" \
         lengthUnit=\"Meters\" areaUnit=\"SquareMeters\" volumeUnit=\"CubicMeters\" \
         useSIUnitsForResults=\"true\">\n<Campus id=\"campus\"><Location><Name>{}</Name></Location>\n\
         {buildings}{}</Campus>\n{}</gbXML>\n",
        escape(title),
        writer.surfaces,
        materials
    );
    let report = GbxmlExported {
        spaces,
        surfaces,
        constructions: builds.used.len(),
        shades: writer.count - surfaces,
        incomplete,
        openings: writer.openings,
        skipped,
    };
    (xml, report)
}

fn export(ctx: &mut Context<'_>, p: ExportGbxml) -> Result<GbxmlExported> {
    ctx.checkpoint()?;
    let (xml, report) = document(&ctx.snapshot().clone());
    archbuilder_commands::export_file::write(ctx, Path::new(&p.path), xml.as_bytes())?;
    Ok(report)
}

pub(crate) fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            EXPORT_GBXML,
            Msg {
                message_id: "ab-cmd-export-gbxml-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-export-gbxml-description",
            }
            .message_id,
            export,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileWrite]),
    )
}
