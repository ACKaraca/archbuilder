//! `archbuilder.underlay.add`, `reload`, `trace`, `align` and `set`: a DXF or DWG drawing, a PNG or JPEG
//! picture or a page of a PDF file laid under the plans ([`archbuilder_model::underlay`]). A drawing is mapped to drafting
//! objects in a document of its own, and the lines those draw are what the record keeps; of a
//! picture it keeps the file. The read of the file needs the `file_read` permission class.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Mutex};

use arc_base::math::Point2;
use arc_base::{Error, ObjectId, Result, Tolerance};
use arc_command::prompt::{
    Accept, PointDims, Prompt, PromptInput, PromptMachine, PromptState, Step,
};
use arc_command::{
    CommandSpec, Context, IdParam, Invocation, Invoker, Permission, Registry, Session, Surface,
};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, FieldPath, Object, Snapshot, TypeRegistry, Value};
use arc_draft::clip::Piece;
use arc_draft::display::{DisplayOptions, Lists, Primitive, Shape, space_list};
use arc_draft::fonts::{FontRegistry, Fonts};
use arc_draft::stroke_font::{BUILTIN_NAME, builtin};
use arc_draft::text;
use arc_draft::types::entity;
use arc_draft_dxf::plan::{ImportOptions, Plan, plan_with_report};
use arc_draft_dxf::units::meters_of_code;
use arc_geom::{Curve2, CurveFlatten};
use arc_io_dxf::model::{EntityKind, Hatch, HatchBoundary, HatchLoop, HatchVertex};
use arc_io_dxf::{Entity, ReadOptions};
use archbuilder_model::link::angle;
use archbuilder_model::sheet::{Item, ItemKind, Sheet};
use archbuilder_model::spatial;
use archbuilder_model::types::{self, STOREY, UNDERLAY, sheet_item, underlay as field};
use archbuilder_model::underlay::{
    self, Block, Drawing, MAX_HIDDEN, MAX_LAYERS, MAX_PATHS, MAX_POINTS, Path as Line, Picture,
    Place, SCALE_RANGE, Text,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::pdf_page::Stroke;

/// The identifier of the command that lays a drawing under the plans.
pub const UNDERLAY_ADD: &str = "archbuilder.underlay.add";
/// The identifier of the command that reads an underlay's file again.
pub const UNDERLAY_RELOAD: &str = "archbuilder.underlay.reload";
/// The identifier of the command that reads the lines of a picture into an underlay of lines.
pub const UNDERLAY_TRACE: &str = "archbuilder.underlay.trace";
/// The kind of an underlay whose lines are read from a picture or a page.
pub const TRACED: &str = "traced";
/// The identifier of the command that moves, turns and scales an underlay by picked points.
pub const UNDERLAY_ALIGN: &str = "archbuilder.underlay.align";
/// The identifier of the command that sets the layers and the plans an underlay is shown in.
pub const UNDERLAY_SET: &str = "archbuilder.underlay.set";

/// How far a drawn line may lie from its curve, in meters.
const CHORD: f64 = 0.002;
/// A drawing whose middle is farther than this from the origin of its file, in meters, is brought
/// to the origin of the project.
const FAR: f64 = 1000.0;

/// The width a picture is laid out with when none is given, in meters.
const PICTURE_WIDTH: f64 = 20.0;
/// The scale a page of a PDF file is taken to be drawn at when no width is given.
const PAGE_SCALE: f64 = 100.0;

/// The unit of the lengths in a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FileUnit {
    /// Millimeters.
    Millimeter,
    /// Centimeters.
    Centimeter,
    /// Decimeters.
    Decimeter,
    /// Meters.
    Meter,
    /// Inches.
    Inch,
    /// Feet.
    Foot,
}

impl FileUnit {
    fn meters(self) -> f64 {
        match self {
            Self::Millimeter => 0.001,
            Self::Centimeter => 0.01,
            Self::Decimeter => 0.1,
            Self::Meter => 1.0,
            Self::Inch => 0.0254,
            Self::Foot => 0.3048,
        }
    }
}

/// Parameters of `archbuilder.underlay.add`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddUnderlay {
    /// The drawing (`.dxf` or `.dwg`) the picture (`.png` or `.jpg`) or the
    /// PDF file.
    pub path: String,
    /// The name; the file name when absent.
    #[serde(default)]
    pub name: Option<String>,
    /// The storey whose plans show it; every plan when absent.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The unit of the file; what the file states when absent, or a guess from the size of the
    /// drawing when it states none.
    #[serde(default)]
    pub unit: Option<FileUnit>,
    /// The width of a picture in meters; 20 when absent, and for a page of a PDF file 100 times
    /// its width on paper.
    #[serde(default)]
    pub width: Option<f64>,
    /// The page of a PDF file, counted from 1; the first when absent.
    #[serde(default)]
    pub page: Option<u32>,
    /// Where the origin of the drawing goes, `[x, y]` in meters.
    #[serde(default)]
    pub position: Option<[f64; 2]>,
    /// The turn in degrees counterclockwise.
    #[serde(default)]
    pub rotation: Option<f64>,
}

/// Parameters of `archbuilder.underlay.reload`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReloadUnderlay {
    /// The underlay; the selected one, or the only one, when absent.
    #[serde(default)]
    pub underlay: Option<IdParam>,
    /// A new place of the file; the recorded one when absent.
    #[serde(default)]
    pub path: Option<String>,
    /// The unit of the file, as in `archbuilder.underlay.add`.
    #[serde(default)]
    pub unit: Option<FileUnit>,
    /// The page of a PDF file; the one it shows when absent.
    #[serde(default)]
    pub page: Option<u32>,
}

/// Parameters of `archbuilder.underlay.trace`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TraceUnderlay {
    /// The underlay with the picture; the selected one, or the only one, when absent.
    #[serde(default)]
    pub underlay: Option<IdParam>,
    /// Where its file is; the recorded path when absent.
    #[serde(default)]
    pub path: Option<String>,
}

/// Parameters of `archbuilder.underlay.align`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AlignUnderlay {
    /// The underlay; the selected one, or the only one, when absent.
    #[serde(default)]
    pub underlay: Option<IdParam>,
    /// Two points of the drawing where it lies now and, without `length`, the two points they go
    /// to, `[x, y]` in meters.
    pub points: Vec<Vec<f64>>,
    /// The true distance of the two points in meters: scales the drawing about the first.
    #[serde(default)]
    pub length: Option<f64>,
}

/// Parameters of `archbuilder.underlay.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetUnderlay {
    /// The underlay; the selected one, or the only one, when absent.
    #[serde(default)]
    pub underlay: Option<IdParam>,
    /// The layers that are not drawn; every other one is. Unchanged when absent.
    #[serde(default)]
    pub hidden: Option<Vec<String>>,
    /// The only storey whose plans show it.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// `true` shows it in the plans of every storey.
    #[serde(default)]
    pub everywhere: Option<bool>,
}

/// What the commands that read a file return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Laid {
    /// The underlay.
    pub underlay: IdParam,
    /// The lines and fills it holds.
    pub paths: usize,
    /// The names of its layers.
    pub layers: Vec<String>,
    /// Meters per unit of the file.
    pub meters_per_unit: f64,
    /// How many pages the file has: 1 but for a PDF file.
    pub pages: usize,
    /// Whether the unit is a guess: the file states none.
    pub unit_guessed: bool,
    /// Width and height in meters.
    pub size: [f64; 2],
    /// What the reader or the record could not keep: objects of the file that are not mapped,
    /// images, and lines beyond the limits.
    pub dropped: u64,
    /// Whether the drawing differs from what the record held before.
    pub changed: bool,
}

/// What the commands that place an underlay return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Placed {
    /// The underlay.
    pub underlay: IdParam,
}

/// A drawing read from a file.
struct FromFile {
    kind: &'static str,
    drawing: Drawing,
    meters: f64,
    pages: usize,
    guessed: bool,
    dropped: u64,
}

/// Gives the filled three- and four-cornered areas among `entities`, which the drafting objects
/// have no kind for, the form of a solid hatch.
fn quads_as_hatches(entities: &mut [Entity]) {
    for entity in entities {
        let (EntityKind::Solid(quad) | EntityKind::Trace(quad)) = &entity.kind else {
            continue;
        };
        // The file lists the corners across: first, second, fourth, third.
        let mut corners = vec![quad.p1, quad.p2, quad.p4, quad.p3];
        corners.dedup();
        let vertices = corners.iter().map(|p| HatchVertex {
            location: [p[0], p[1]],
            bulge: 0.0,
        });
        entity.kind = EntityKind::Hatch(Hatch {
            pattern_name: "SOLID".to_owned(),
            solid: 1,
            loops: vec![HatchLoop {
                flags: 3,
                boundary: HatchBoundary::Polyline {
                    has_bulge: false,
                    closed: true,
                    vertices: vertices.collect(),
                },
                sources: Vec::new(),
            }],
            ..Hatch::default()
        });
    }
}

fn unreadable(e: Error) -> Error {
    Error::new(codes::UNDERLAY_UNREADABLE).with_source(e)
}

/// The document holding the drafting objects of `plan`, and their space.
fn drafted(plan: Plan) -> Result<(Snapshot, ObjectId)> {
    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct Empty {}
    const IMPORT: &str = "archbuilder.underlay.import_scratch";
    let mut types = TypeRegistry::new();
    arc_draft::register_types(&mut types)?;
    arc_doc::link::register(&mut types)?;
    let mut registry = Registry::new();
    arc_draft::register_commands(&mut registry)?;
    let space: Arc<Mutex<Option<ObjectId>>> = Arc::default();
    let target = Arc::clone(&space);
    registry.register(
        CommandSpec::new(
            IMPORT,
            "ab-cmd-underlay-add-label",
            "ab-cmd-underlay-add-description",
            move |ctx: &mut Context<'_>, _: Empty| {
                let space = target.lock().ok().and_then(|s| *s);
                let space = space.ok_or_else(|| Error::new(codes::UNDERLAY_UNREADABLE))?;
                arc_draft_dxf::apply(ctx, space, &plan).map(|_| ())
            },
        )
        .with_permissions([Permission::Read, Permission::Edit]),
    )?;
    let config = DocumentConfig {
        workers: 0,
        ..DocumentConfig::default()
    };
    let document = Document::open(
        Snapshot::empty(Arc::new(types)),
        Arc::new(Evaluators::new()),
        config,
    )?;
    let session = Session::new(Surface::Ui, [Permission::Read, Permission::Edit]);
    let run = |command: &str, params| {
        Invoker::new(&registry).invoke(&document, &session, Invocation::new(command, params))
    };
    // A space without a unit takes the numbers of the file as they are.
    let made = run(
        "core.draft.space.create",
        serde_json::json!({"name": "Model", "kind": "model", "unit": "unitless"}),
    )?;
    let id: ObjectId = made.value["id"]
        .as_str()
        .and_then(|id| id.parse().ok())
        .ok_or_else(|| Error::new(codes::UNDERLAY_UNREADABLE))?;
    if let Ok(mut slot) = space.lock() {
        *slot = Some(id);
    }
    run(IMPORT, serde_json::json!({}))?;
    Ok((document.snapshot(), id))
}

/// The points of `curve`, whose unit is `meters`; empty for a curve without an end.
fn flatten(curve: &Curve2, meters: f64) -> Vec<Point2> {
    curve.flatten(CHORD / meters, 0.2, 4096).unwrap_or_default()
}

/// The lines of `primitive`, each with whether it is filled; `None` when it is not drawn here.
fn lines_of(primitive: &Primitive, meters: f64) -> Option<Vec<(Vec<Point2>, bool)>> {
    let polyline = |line: &arc_geom::Polyline2| flatten(&Curve2::Polyline(line.clone()), meters);
    Some(match &primitive.shape {
        Shape::Stroke { curve, drawn: None } => vec![(flatten(curve, meters), false)],
        Shape::Stroke {
            drawn: Some(pieces),
            ..
        } => pieces
            .iter()
            .filter_map(|p| match p {
                Piece::Curve(c) => Some((flatten(c, meters), false)),
                Piece::Point(_) => None,
            })
            .collect(),
        Shape::Fill(line) => vec![(polyline(line), true)],
        Shape::Region(region) => region
            .parts()
            .iter()
            .flat_map(|part| {
                // shortcut: a fill with holes is drawn as its outlines, until a path has holes.
                let filled = part.holes().is_empty();
                std::iter::once(part.outer())
                    .chain(part.holes())
                    .map(move |l| {
                        let mut points: Vec<Point2> = Vec::new();
                        for curve in l.curves() {
                            points.extend(flatten(curve, meters));
                        }
                        (points, filled)
                    })
            })
            .collect(),
        Shape::Point(_) | Shape::Mask(_) => Vec::new(),
        Shape::Image(_) | Shape::Glyphs { .. } => return None,
    })
}

/// A line of the file before the drawing has its origin.
struct Raw {
    layer: u16,
    color: [u8; 3],
    weight: u8,
    filled: bool,
    points: Vec<[f64; 2]>,
}

/// What the drafting object that draws `primitive` says, when it is a text.
fn said(snapshot: &Snapshot, primitive: &Primitive) -> Option<String> {
    let id = *primitive.path.last().unwrap_or(&primitive.source);
    let object = spatial::get(snapshot, id)?;
    let text = match spatial::type_of(snapshot, id)?.as_str() {
        text::TEXT => types::text(&object.values, text::field::CONTENT)?.to_owned(),
        text::RICH_TEXT => {
            let paragraphs = text::paragraphs_of(&object.values);
            let lines = paragraphs
                .iter()
                .map(|p| p.runs.iter().map(|r| r.text.as_str()).collect::<String>());
            lines.collect::<Vec<_>>().join("\n")
        }
        _ => return None,
    };
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// The block reference that draws `primitive` and whose name tells a piece of furniture, the
/// outermost first, with its turn and name.
fn furniture(snapshot: &Snapshot, primitive: &Primitive) -> Option<(ObjectId, f32, String)> {
    let mut turn = 0.0;
    for id in std::iter::once(&primitive.source).chain(&primitive.path) {
        if spatial::type_of(snapshot, *id)? != arc_draft::types::BLOCK_REF {
            return None;
        }
        let object = spatial::get(snapshot, *id)?;
        if let Some(Some(Value::F64(v))) = object.values.get(entity::REF_ROTATION) {
            turn += v;
        }
        let Some(Some(Value::Reference(block))) = object.values.get(entity::KIND) else {
            return None;
        };
        let block = spatial::get(snapshot, *block)?;
        let name = types::text(&block.values, arc_draft::types::table::NAME)?;
        if archbuilder_model::recognize::family_of(name).is_some() {
            #[allow(clippy::cast_possible_truncation, reason = "a turn")]
            let turn = turn.rem_euclid(std::f64::consts::TAU) as f32;
            return Some((*id, turn, name.to_owned()));
        }
    }
    None
}

/// The lines of a file, in meters of the file.
struct FileLines {
    lines: Vec<Raw>,
    layers: Vec<String>,
    texts: Vec<Text>,
    blocks: Vec<Block>,
    dropped: u64,
    meters: f64,
}

/// The points of a line without repeated ones; `None` when too few are left.
fn cleaned(points: impl Iterator<Item = [f64; 2]>, filled: bool) -> Option<Vec<[f64; 2]>> {
    let mut points: Vec<_> = points.filter(|p| p.iter().all(|v| v.is_finite())).collect();
    points.dedup();
    if filled && points.len() > 1 && points.first() == points.last() {
        points.pop();
    }
    (points.len() >= if filled { 3 } else { 2 }).then_some(points)
}

/// The lines the drafting objects of `space` draw, in meters, the names of their layers and how
/// many primitives were left out.
#[allow(clippy::too_many_lines, reason = "one step after the other")]
fn raw_lines(
    ctx: &Context<'_>,
    snapshot: &Snapshot,
    space: ObjectId,
    unit: Option<f64>,
) -> Result<FileLines> {
    // Every text is drawn with the stroke font: the record keeps lines, not fonts.
    let mut strokes = FontRegistry::default();
    strokes.add_stroke(BUILTIN_NAME, builtin()?);
    let options = DisplayOptions {
        fonts: Fonts {
            provider: Arc::new(strokes),
            ..Fonts::default()
        },
        ..DisplayOptions::default()
    };
    let list = space_list(snapshot, Lists::Direct, space, &options)?;
    ctx.checkpoint()?;
    let meters = unit.unwrap_or_else(|| guess(&list.primitives));
    let mut layers: Vec<String> = Vec::new();
    let mut known: HashMap<ObjectId, u16> = HashMap::new();
    let mut nameless = None;
    let (mut out, mut dropped, mut total) = (Vec::new(), 0_u64, 0_usize);
    let mut texts: Vec<Text> = Vec::new();
    let mut blocks: Vec<Block> = Vec::new();
    let mut in_block: Option<ObjectId> = None;
    let mut last: Option<(&Primitive, Option<usize>)> = None;
    for (n, primitive) in list.primitives.iter().enumerate() {
        if n % 1024 == 0 {
            ctx.checkpoint()?;
        }
        let Some(lines) = lines_of(primitive, meters) else {
            dropped += 1;
            continue;
        };
        let mut add = |name: String| {
            // Beyond the limit the last layer takes the rest.
            if layers.len() < MAX_LAYERS {
                layers.push(name);
            }
            u16::try_from(layers.len() - 1).unwrap_or(u16::MAX)
        };
        let layer = match primitive.layers.first() {
            Some(id) => *known.entry(*id).or_insert_with(|| {
                let name = spatial::get(snapshot, *id).and_then(|o| {
                    types::text(&o.values, arc_draft::types::layer::NAME).map(str::to_owned)
                });
                add(name.unwrap_or_else(|| "0".to_owned()))
            }),
            None => *nameless.get_or_insert_with(|| add("0".to_owned())),
        };
        let color = primitive
            .color
            .as_ref()
            .map_or([255; 4], |c| c.value.rgba.to_srgb8());
        let [r, g, b, _] = color;
        let weight = primitive
            .lineweight
            .as_ref()
            .and_then(|w| w.value)
            .map_or(0, hundredths);
        // The primitives of one object follow each other.
        let same = last.filter(|(p, _)| p.source == primitive.source && p.path == primitive.path);
        let text = same.map_or_else(
            || {
                said(snapshot, primitive).map(|text| {
                    texts.push(Text {
                        paths: (index(out.len()), 0),
                        text,
                    });
                    texts.len() - 1
                })
            },
            |(_, text)| text,
        );
        last = Some((primitive, text));
        let block = furniture(snapshot, primitive);
        let id = block.as_ref().map(|b| b.0);
        if id != in_block {
            blocks.extend(block.map(|(_, angle, name)| Block {
                paths: (index(out.len()), 0),
                angle,
                name,
            }));
            in_block = id;
        }
        for (points, filled) in lines {
            let scaled = points.iter().map(|p| [p.x * meters, p.y * meters]);
            let Some(points) = cleaned(scaled, filled) else {
                continue;
            };
            if out.len() >= MAX_PATHS || total + points.len() > MAX_POINTS {
                dropped += 1;
                continue;
            }
            total += points.len();
            out.push(Raw {
                layer,
                color: [r, g, b],
                weight,
                filled,
                points,
            });
        }
        if let Some(text) = text.and_then(|at| texts.get_mut(at)) {
            text.paths.1 = index(out.len()) - text.paths.0;
        }
        if let Some(block) = blocks.last_mut().filter(|_| in_block.is_some()) {
            block.paths.1 = index(out.len()) - block.paths.0;
        }
    }
    texts.retain(|t| t.paths.1 > 0);
    blocks.retain(|b| b.paths.1 > 0);
    Ok(FileLines {
        lines: out,
        layers,
        texts,
        blocks,
        dropped,
        meters,
    })
}

/// A count of paths, which [`MAX_PATHS`] bounds.
fn index(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to the range of the type first"
)]
fn hundredths(millimeters: f64) -> u8 {
    (millimeters * 100.0).round().clamp(0.0, 255.0) as u8
}

/// Meters per unit of a drawing that states none, from its size: a building is some tens of
/// meters, so thousands of units are millimeters and hundreds are centimeters.
fn guess(primitives: &[Primitive]) -> f64 {
    let mut size = [(f64::INFINITY, f64::NEG_INFINITY); 2];
    for (points, _) in primitives.iter().filter_map(|p| lines_of(p, 1.0)).flatten() {
        for p in points {
            for (range, v) in size.iter_mut().zip([p.x, p.y]) {
                *range = (range.0.min(v), range.1.max(v));
            }
        }
    }
    let longest = size.iter().map(|(lo, hi)| hi - lo).fold(0.0, f64::max);
    if longest > 5000.0 {
        0.001
    } else if longest > 300.0 {
        0.01
    } else {
        1.0
    }
}

/// Where the origin of the drawing goes in the file: its own origin, or whole meters near the
/// middle of the lines when they are far from it.
fn base_of(lines: &[Raw]) -> [f64; 2] {
    let middle = |axis: usize| {
        let mut all: Vec<f64> = lines
            .iter()
            .filter_map(|l| l.points.first().map(|p| p[axis]))
            .collect();
        let at = all.len() / 2;
        if at >= all.len() {
            return 0.0;
        }
        // The median: a stray line far away does not move it.
        *all.select_nth_unstable_by(at, f64::total_cmp).1
    };
    let at = [middle(0), middle(1)];
    if at.iter().any(|v| v.abs() > FAR) {
        at.map(f64::round)
    } else {
        [0.0; 2]
    }
}

/// The picture `file` read from `path`, `width` meters wide.
fn picture(path: &Path, file: Vec<u8>, kind: &'static str, width: Option<f64>) -> Result<FromFile> {
    let pixels = underlay::pixels(&file).ok_or_else(|| Error::new(codes::UNDERLAY_UNREADABLE))?;
    let meters = width.unwrap_or(PICTURE_WIDTH) / f64::from(pixels.width());
    let size = [pixels.width(), pixels.height()].map(|side| f64::from(side) * meters);
    let name = path.file_stem().map(|n| n.to_string_lossy().into_owned());
    Ok(FromFile {
        kind,
        drawing: Drawing::of_picture(Picture { size, file }, name.unwrap_or_default()),
        meters,
        pages: 1,
        guessed: width.is_none(),
        dropped: 0,
    })
}

/// The bytes of a file, one more than the limit at most.
pub(crate) fn content(ctx: &Context<'_>, path: &Path) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    ctx.open_read(path)?
        .take(ctx.limits().input_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| Error::new(arc_command::error::codes::PATH_IO).with_source(e))?;
    Ok(bytes)
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "coordinates near the origin of the drawing"
)]
fn read(
    ctx: &Context<'_>,
    path: &str,
    unit: Option<FileUnit>,
    base: Option<[f64; 2]>,
    (width, page): (Option<f64>, u32),
) -> Result<FromFile> {
    let path = Path::new(path);
    let bytes = content(ctx, path)?;
    if bytes.starts_with(b"\x89PNG") || bytes.starts_with(b"\xFF\xD8\xFF") {
        let kind = if bytes.starts_with(b"\xFF") {
            "jpeg"
        } else {
            "png"
        };
        return picture(path, bytes, kind, width);
    }
    // Some files have a line of their own before the mark.
    if bytes
        .get(..1024.min(bytes.len()))
        .is_some_and(|head| head.windows(5).any(|w| w == b"%PDF-"))
    {
        let page = crate::pdf_page::page(bytes, usize::try_from(page).unwrap_or(0));
        ctx.checkpoint()?;
        let page = page.ok_or_else(|| Error::new(codes::UNDERLAY_UNREADABLE))?;
        let wide = width.unwrap_or(page.width * PAGE_SCALE);
        return Ok(FromFile {
            pages: page.pages,
            guessed: width.is_none(),
            ..picture(path, page.png, "pdf", Some(wide))?
        });
    }
    // The content tells the formats apart: a DWG file starts with its version, "AC10…".
    let kind = if bytes.starts_with(b"AC10") {
        "dwg"
    } else {
        "dxf"
    };
    let mut options = ReadOptions::with_limits(*ctx.limits());
    let mut output = if kind == "dwg" {
        arc_io_dwg::read(&bytes, &mut options)
    } else {
        arc_io_dxf::read(&bytes, &mut options)
    }
    .map_err(unreadable)?;
    drop(bytes);
    ctx.checkpoint()?;
    quads_as_hatches(&mut output.drawing.entities);
    for block in &mut output.drawing.blocks {
        quads_as_hatches(&mut block.entities);
    }
    let plan = plan_with_report(
        &output.drawing,
        &ImportOptions {
            target_unit: arc_draft::types::SpaceUnit::Unitless,
            limits: *ctx.limits(),
            ..ImportOptions::default()
        },
        &output.report,
    );
    let stated = unit
        .map(FileUnit::meters)
        .or_else(|| meters_of_code(plan.source_unit));
    let lost = plan.report.summary.dropped + plan.report.summary.failed;
    let (snapshot, space) = drafted(plan).map_err(unreadable)?;
    ctx.checkpoint()?;
    let FileLines {
        lines,
        layers,
        texts,
        blocks,
        dropped,
        meters,
    } = raw_lines(ctx, &snapshot, space, stated)?;
    if lines.is_empty() {
        return Err(Error::new(codes::UNDERLAY_EMPTY));
    }
    let base = base.unwrap_or_else(|| base_of(&lines));
    let paths = lines
        .into_iter()
        .map(|l| Line {
            layer: l.layer,
            color: l.color,
            weight: l.weight,
            filled: l.filled,
            points: l
                .points
                .iter()
                .map(|p| [(p[0] - base[0]) as f32, (p[1] - base[1]) as f32])
                .collect(),
        })
        .collect();
    Ok(FromFile {
        kind,
        drawing: Drawing {
            base,
            layers,
            paths,
            texts,
            blocks,
            picture: None,
        },
        meters,
        pages: 1,
        guessed: stated.is_none(),
        dropped: lost + dropped,
    })
}

/// FNV-1a over the drawing as stored: the same file content gives the same hash.
fn hash_of(value: &Value) -> String {
    let hash = match value {
        Value::Geometry(stored) => stored.0.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
        }),
        _ => 0,
    };
    format!("{hash:016x}")
}

fn laid(id: ObjectId, file: FromFile, changed: bool) -> Laid {
    let (lo, hi) = file.drawing.bounds().unwrap_or_default();
    Laid {
        underlay: IdParam(id),
        paths: file.drawing.paths.len(),
        layers: file.drawing.layers,
        meters_per_unit: file.meters,
        pages: file.pages,
        unit_guessed: file.guessed,
        size: [hi[0] - lo[0], hi[1] - lo[1]],
        dropped: file.dropped,
        changed,
    }
}

fn add(ctx: &mut Context<'_>, p: AddUnderlay) -> Result<Laid> {
    ctx.checkpoint()?;
    let invalid = || Error::new(codes::UNDERLAY_INVALID);
    let [x, y] = p.position.unwrap_or_default();
    let turn = p.rotation.unwrap_or(0.0).to_radians();
    let fits = |w: f64| (0.01..=100_000.0).contains(&w);
    if ![x, y, turn].iter().all(|v| v.is_finite()) || !p.width.is_none_or(fits) {
        return Err(invalid());
    }
    let storey = p.storey.map(|s| s.0);
    if storey.is_some_and(|s| spatial::type_of(ctx.snapshot(), s).as_deref() != Some(STOREY)) {
        return Err(invalid());
    }
    let site = spatial::site(ctx.snapshot()).ok_or_else(|| Error::new(codes::NO_STRUCTURE))?;
    let file = read(ctx, &p.path, p.unit, None, (p.width, p.page.unwrap_or(1)))?;
    let name = crate::link::name_for(ctx, UNDERLAY, p.name, &p.path);
    let stored = underlay::drawing_value(&file.drawing);
    let mut values = vec![None; field::PINNED + 1];
    values[field::NAME] = Some(Value::String(name));
    values[field::PATH] = Some(Value::String(p.path));
    values[field::KIND] = Some(Value::String(file.kind.to_owned()));
    values[field::HASH] = Some(Value::String(hash_of(&stored)));
    values[field::X] = Some(types::length(x));
    values[field::Y] = Some(types::length(y));
    values[field::ROTATION] = Some(angle(turn));
    values[field::SCALE] = Some(Value::F64(1.0));
    values[field::DRAWING] = Some(stored);
    values[field::STOREY] = storey.map(Value::Reference);
    values[field::PAGE] = (file.kind == "pdf").then(|| Value::I64(p.page.unwrap_or(1).into()));
    let id = archbuilder_commands::structure::create_record(ctx, UNDERLAY, site.id, values)?;
    ctx.set_selection_after(vec![id]);
    Ok(laid(id, file, true))
}

/// The identifier of the command that puts a file on a sheet.
pub const SHEET_IMPORT: &str = "archbuilder.sheet.import";
/// The identifier of the command that reads the file of an imported item again.
pub const SHEET_RELOAD_ITEM: &str = "archbuilder.sheet.reload_item";

/// Parameters of `archbuilder.sheet.import`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportOnSheet {
    /// The sheet.
    pub sheet: IdParam,
    /// A PNG or JPEG picture, a PDF file, or a DXF or DWG drawing.
    #[schemars(length(min = 1, max = 4095))]
    pub path: String,
    /// The page of a PDF file, from 1.
    #[serde(default)]
    pub page: Option<u32>,
    /// The x of the middle, in millimeters; the middle of the sheet by default.
    #[serde(default)]
    pub x: Option<f64>,
    /// The y of the middle, in millimeters.
    #[serde(default)]
    pub y: Option<f64>,
    /// The width on the sheet, in millimeters; by default the file fills half the sheet.
    #[serde(default)]
    pub width: Option<f64>,
}

/// Parameters of `archbuilder.sheet.reload_item`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReloadItem {
    /// The imported item.
    pub item: IdParam,
    /// Another file; the one it was read from by default.
    #[serde(default)]
    #[schemars(length(min = 1, max = 4095))]
    pub path: Option<String>,
    /// Another page of a PDF file.
    #[serde(default)]
    pub page: Option<u32>,
}

/// What `archbuilder.sheet.import` and `reload_item` return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SheetImported {
    /// The item.
    pub item: IdParam,
    /// The pages of a PDF file.
    pub pages: usize,
}

fn import_on_sheet(ctx: &mut Context<'_>, p: ImportOnSheet) -> Result<SheetImported> {
    ctx.checkpoint()?;
    let invalid = || Error::new(codes::UNDERLAY_INVALID);
    let paper = spatial::get(ctx.snapshot(), p.sheet.0)
        .filter(|o| spatial::type_of(ctx.snapshot(), o.id).as_deref() == Some(types::SHEET))
        .and_then(|o| Sheet::from_values(&o.values))
        .ok_or_else(invalid)?;
    let fits = |v: f64| v.is_finite() && v.abs() <= 100_000.0;
    let (x, y) = (
        p.x.unwrap_or(paper.width / 2.0),
        p.y.unwrap_or(paper.height / 2.0),
    );
    if !(fits(x) && fits(y) && p.width.is_none_or(|w| fits(w) && w >= 1.0)) {
        return Err(invalid());
    }
    let page = p.page.unwrap_or(1);
    let file = read(ctx, &p.path, None, None, (None, page))?;
    let (lo, hi) = file.drawing.bounds().ok_or_else(invalid)?;
    let (wide, high) = ((hi[0] - lo[0]).max(1.0e-9), (hi[1] - lo[1]).max(1.0e-9));
    // Half of the frame, whichever side is the tighter.
    let width = p.width.unwrap_or_else(|| {
        (paper.width / 2.0)
            .min(paper.height / 2.0 * wide / high)
            .max(1.0)
    });
    let item = Item {
        kind: ItemKind::File,
        x,
        y,
        schedule: None,
        viewport: None,
        size: width,
        order: archbuilder_model::sheet::next_item_order(ctx.snapshot(), p.sheet.0),
        file: None,
    };
    let mut values = item.values();
    values.resize(sheet_item::CROP + 4, None);
    values[sheet_item::PATH] = Some(Value::String(p.path));
    values[sheet_item::PAGE] = (file.kind == "pdf").then(|| Value::I64(page.into()));
    values[sheet_item::DRAWING] = Some(underlay::drawing_value(&file.drawing));
    let id =
        archbuilder_commands::structure::create_record(ctx, types::SHEET_ITEM, p.sheet.0, values)?;
    ctx.set_selection_after(vec![id]);
    Ok(SheetImported {
        item: IdParam(id),
        pages: file.pages,
    })
}

fn reload_item(ctx: &mut Context<'_>, p: ReloadItem) -> Result<SheetImported> {
    ctx.checkpoint()?;
    let invalid = || Error::new(codes::UNDERLAY_INVALID);
    let object = spatial::get(ctx.snapshot(), p.item.0).ok_or_else(invalid)?;
    let values = &object.values;
    if spatial::type_of(ctx.snapshot(), object.id).as_deref() != Some(types::SHEET_ITEM)
        || values.get(sheet_item::DRAWING).is_none_or(Option::is_none)
    {
        return Err(invalid());
    }
    let recorded = types::text(values, sheet_item::PATH).unwrap_or_default();
    let path = p.path.unwrap_or_else(|| recorded.to_owned());
    let page = p.page.unwrap_or(match values.get(sheet_item::PAGE) {
        Some(Some(Value::I64(n))) => u32::try_from(*n).unwrap_or(1),
        _ => 1,
    });
    let file = read(ctx, &path, None, None, (None, page))?;
    let stored = underlay::drawing_value(&file.drawing);
    let txn = ctx.txn()?;
    txn.modify(p.item.0, FieldPath::new("path"), Some(Value::String(path)))?;
    txn.modify(
        p.item.0,
        FieldPath::new("page"),
        (file.kind == "pdf").then(|| Value::I64(page.into())),
    )?;
    txn.modify(p.item.0, FieldPath::new("drawing"), Some(stored))?;
    Ok(SheetImported {
        item: p.item,
        pages: file.pages,
    })
}

/// The fewest lines of a page that are a plan and not a frame around a scanned one.
const PAGE_LINES: usize = 8;

/// The lines of `picture`: those the page `page` of the PDF file `file` is drawn with, else those
/// its pixels show. The first path is the edge of the picture.
#[allow(clippy::cast_possible_truncation, reason = "coordinates on a picture")]
fn lines_shown(picture: &Picture, page: Option<(Vec<u8>, u32)>) -> Result<(Drawing, u64)> {
    let [wide, high] = picture.size;
    // As the first path keeps it, so that a reload works out the same places.
    let wide = f64::from(wide as f32);
    let read = page.and_then(|(file, page)| {
        crate::pdf_page::lines(file, usize::try_from(page).ok()?, MAX_PATHS / 2)
    });
    // Another file may be there by now.
    let read = read.filter(|l| (l.height - high / wide).abs() < 0.01);
    let mut out = Drawing::of_picture(picture.clone(), "frame".to_owned());
    out.picture = None;
    let (mut total, mut dropped) = (0, 0);
    let mut add = |out: &mut Drawing, stroke: Stroke, points: Vec<[f64; 2]>| {
        let known = out.layers.iter().position(|l| *l == stroke.layer);
        let layer = known.unwrap_or_else(|| {
            if out.layers.len() < MAX_LAYERS {
                out.layers.push(stroke.layer);
            }
            out.layers.len() - 1
        });
        let Some(points) = cleaned(points.into_iter(), stroke.filled) else {
            return;
        };
        if out.paths.len() >= MAX_PATHS || total + points.len() > MAX_POINTS {
            dropped += 1;
            return;
        }
        total += points.len();
        out.paths.push(Line {
            layer: u16::try_from(layer).unwrap_or(u16::MAX),
            color: stroke.color,
            weight: hundredths(stroke.weight / 100.0),
            filled: stroke.filled,
            points: points
                .iter()
                .map(|p| p.map(|v| (v * wide) as f32))
                .collect(),
        });
    };
    let mut read = read.unwrap_or_default();
    if read.strokes.len() >= PAGE_LINES {
        for mut stroke in std::mem::take(&mut read.strokes) {
            let points = std::mem::take(&mut stroke.points);
            if stroke.filled || points.len() < 5 {
                add(&mut out, stroke, points);
            } else {
                for part in crate::trace::cut(&points) {
                    add(&mut out, stroke.like(), part);
                }
            }
        }
    } else {
        let pixels = underlay::pixels(&picture.file)
            .ok_or_else(|| Error::new(codes::UNDERLAY_UNREADABLE))?;
        let across = f64::from(pixels.width());
        let lines = crate::trace::lines(&pixels, wide / across);
        for line in lines {
            let stroke = Stroke {
                layer: if line.filled { "walls" } else { "lines" }.to_owned(),
                color: [0; 3],
                weight: 0.0,
                filled: line.filled,
                points: Vec::new(),
            };
            let points = line.points.iter().map(|p| p.map(|v| v / across)).collect();
            add(&mut out, stroke, points);
        }
    }
    let lines = out.paths.len();
    for (text, strokes) in read.texts {
        let first = out.paths.len();
        for mut stroke in strokes {
            let points = std::mem::take(&mut stroke.points);
            add(&mut out, stroke, points);
        }
        let text = text.trim();
        if out.paths.len() > first && !text.is_empty() {
            out.texts.push(Text {
                paths: (index(first), index(out.paths.len() - first)),
                text: text.to_owned(),
            });
        }
    }
    if lines < 2 {
        return Err(Error::new(codes::UNDERLAY_EMPTY));
    }
    Ok((out, dropped + read.dropped))
}

/// The page of a PDF file the record `values` shows.
fn page_of(values: &[Option<Value>]) -> Option<u32> {
    match values.get(field::PAGE) {
        Some(Some(Value::I64(n))) => u32::try_from(*n).ok(),
        _ => None,
    }
}

fn trace(ctx: &mut Context<'_>, p: TraceUnderlay) -> Result<Laid> {
    ctx.checkpoint()?;
    let object = target(ctx, p.underlay)?;
    let old =
        underlay::drawing(&object.values).ok_or_else(|| Error::new(codes::UNDERLAY_INVALID))?;
    let page = page_of(&object.values);
    let from = |drawing, dropped| FromFile {
        kind: TRACED,
        drawing,
        meters: 1.0,
        pages: 1,
        guessed: false,
        dropped,
    };
    let Some(picture) = &old.picture else {
        return Ok(laid(object.id, from(old, 0), false));
    };
    let path = types::text(&object.values, field::PATH).unwrap_or_default();
    let path = p.path.as_deref().unwrap_or(path);
    // Without the file the picture the record keeps tells the lines.
    let file = page.and_then(|page| Some((content(ctx, Path::new(path)).ok()?, page)));
    let (drawing, dropped) = lines_shown(picture, file)?;
    ctx.checkpoint()?;
    let stored = underlay::drawing_value(&drawing);
    let site = spatial::site(ctx.snapshot()).ok_or_else(|| Error::new(codes::NO_STRUCTURE))?;
    let mut values = object.values.clone();
    let name = crate::link::name_for(ctx, UNDERLAY, None, path);
    for (at, value) in [
        (field::NAME, Value::String(name)),
        (field::KIND, Value::String(TRACED.to_owned())),
        (field::HASH, Value::String(hash_of(&stored))),
        (field::DRAWING, stored),
    ] {
        *values
            .get_mut(at)
            .ok_or_else(|| Error::new(codes::UNDERLAY_INVALID))? = Some(value);
    }
    if let Some(hidden) = values.get_mut(field::HIDDEN) {
        *hidden = None;
    }
    let id = archbuilder_commands::structure::create_record(ctx, UNDERLAY, site.id, values)?;
    ctx.set_selection_after(vec![id]);
    Ok(laid(id, from(drawing, dropped), true))
}

fn target(ctx: &Context<'_>, given: Option<IdParam>) -> Result<Arc<Object>> {
    named(ctx.snapshot(), ctx.selection(), given.map(|id| id.0))
        .ok_or_else(|| Error::new(codes::UNDERLAY_INVALID))
}

/// The underlay `given`, else the selected one, else the only one.
#[must_use]
pub fn named(
    snapshot: &Snapshot,
    selection: &[ObjectId],
    given: Option<ObjectId>,
) -> Option<Arc<Object>> {
    crate::link::named(snapshot, UNDERLAY, selection, given)
}

fn reload(ctx: &mut Context<'_>, p: ReloadUnderlay) -> Result<Laid> {
    ctx.checkpoint()?;
    let object = target(ctx, p.underlay)?;
    let id = object.id;
    let recorded = types::text(&object.values, field::PATH)
        .unwrap_or_default()
        .to_owned();
    let path = p.path.unwrap_or_else(|| recorded.clone());
    // The drawing keeps the origin it had, so it stays where it was placed.
    let old = underlay::drawing(&object.values).unwrap_or_default();
    let traced = types::text(&object.values, field::KIND) == Some(TRACED);
    let width = match &old.picture {
        Some(picture) => Some(picture.size[0]),
        // The edge of the picture is the first of the lines read from it.
        None if traced => (old.paths.first()).and_then(|p| Some(f64::from(p.points.get(1)?[0]))),
        None => None,
    };
    let page = p.page.or_else(|| page_of(&object.values)).unwrap_or(1);
    let mut file = read(ctx, &path, p.unit, Some(old.base), (width, page))?;
    let paged = file.kind == "pdf";
    if traced && let Some(picture) = &file.drawing.picture {
        let pdf = if paged {
            Some((content(ctx, Path::new(&path))?, page))
        } else {
            None
        };
        (file.drawing, file.dropped) = lines_shown(picture, pdf)?;
        file.kind = TRACED;
    }
    let stored = underlay::drawing_value(&file.drawing);
    let hash = hash_of(&stored);
    let changed = types::text(&object.values, field::HASH) != Some(hash.as_str());
    let txn = ctx.txn()?;
    if path != recorded {
        txn.modify(id, FieldPath::new("path"), Some(Value::String(path)))?;
        let kind = Some(Value::String(file.kind.to_owned()));
        txn.modify(id, FieldPath::new("kind"), kind)?;
    }
    let page = paged.then(|| Value::I64(page.into()));
    if object.values.get(field::PAGE) != Some(&page) {
        txn.modify(id, FieldPath::new("page"), page)?;
    }
    if changed {
        txn.modify(id, FieldPath::new("hash"), Some(Value::String(hash)))?;
        txn.modify(id, FieldPath::new("drawing"), Some(stored))?;
    }
    Ok(laid(id, file, changed))
}

fn align(ctx: &mut Context<'_>, p: AlignUnderlay) -> Result<Placed> {
    let invalid = || Error::new(codes::UNDERLAY_INVALID);
    let object = target(ctx, p.underlay)?;
    let points: Vec<[f64; 2]> = p
        .points
        .iter()
        .map(|v| match v.as_slice() {
            [x, y] | [x, y, _] if x.is_finite() && y.is_finite() => Ok([*x, *y]),
            _ => Err(invalid()),
        })
        .collect::<Result<_>>()?;
    let least = Tolerance::DEFAULT.linear;
    let along = |a: [f64; 2], b: [f64; 2]| {
        let d = [b[0] - a[0], b[1] - a[1]];
        let length = d[0].hypot(d[1]);
        (length > least)
            .then(|| (length, d[1].atan2(d[0])))
            .ok_or_else(invalid)
    };
    let (from, to, factor, turn) = match (points.as_slice(), p.length) {
        ([a, b], Some(length)) if length.is_finite() && length > least => {
            (*a, *a, length / along(*a, *b)?.0, 0.0)
        }
        ([a, b, c, d], None) => {
            let (old, new) = (along(*a, *b)?, along(*c, *d)?);
            (*a, *c, new.0 / old.0, new.1 - old.1)
        }
        _ => return Err(invalid()),
    };
    let place = Place::of(&object.values);
    let scale = place.scale * factor;
    if !(SCALE_RANGE.0..=SCALE_RANGE.1).contains(&scale) {
        return Err(invalid());
    }
    let moved = Place {
        at: to,
        rotation: turn,
        scale: factor,
    };
    let at = moved.point([place.at[0] - from[0], place.at[1] - from[1]]);
    let txn = ctx.txn()?;
    for (name, value) in [
        ("x", types::length(at[0])),
        ("y", types::length(at[1])),
        ("rotation", angle(place.rotation + turn)),
        ("scale", Value::F64(scale)),
    ] {
        txn.modify(object.id, FieldPath::new(name), Some(value))?;
    }
    Ok(Placed {
        underlay: IdParam(object.id),
    })
}

/// The stored form of the list of hidden layers `names`: in the order of the file, each once.
fn hidden_value(object: &Object, names: &[String]) -> Result<Option<Value>> {
    let invalid = || Error::new(codes::UNDERLAY_INVALID);
    let layers = underlay::drawing(&object.values)
        .ok_or_else(invalid)?
        .layers;
    if names.iter().any(|name| !layers.contains(name)) {
        return Err(invalid());
    }
    let hidden: Vec<&str> = layers
        .iter()
        .filter(|name| names.contains(name))
        .map(String::as_str)
        .collect();
    let text = hidden.join("\n");
    if u64::try_from(text.len()).unwrap_or(u64::MAX) > MAX_HIDDEN {
        return Err(invalid());
    }
    Ok((!text.is_empty()).then_some(Value::String(text)))
}

fn set(ctx: &mut Context<'_>, p: SetUnderlay) -> Result<Placed> {
    let object = target(ctx, p.underlay)?;
    let storey = p.storey.map(|s| s.0);
    let everywhere = p.everywhere == Some(true);
    if storey.is_some_and(|s| {
        everywhere || spatial::type_of(ctx.snapshot(), s).as_deref() != Some(STOREY)
    }) {
        return Err(Error::new(codes::UNDERLAY_INVALID));
    }
    let hidden = p
        .hidden
        .map(|names| hidden_value(&object, &names))
        .transpose()?;
    let txn = ctx.txn()?;
    if let Some(value) = hidden {
        txn.modify(object.id, FieldPath::new("hidden_layers"), value)?;
    }
    if everywhere || storey.is_some() {
        let value = storey.map(Value::Reference);
        txn.modify(object.id, FieldPath::new("storey"), value)?;
    }
    Ok(Placed {
        underlay: IdParam(object.id),
    })
}

const ALIGN_PROMPTS: [Msg; 4] = [
    Msg {
        message_id: "ab-prompt-underlay-align-first",
    },
    Msg {
        message_id: "ab-prompt-underlay-align-second",
    },
    Msg {
        message_id: "ab-prompt-underlay-align-first-to",
    },
    Msg {
        message_id: "ab-prompt-underlay-align-second-to",
    },
];

/// The prompts of `archbuilder.underlay.align`: two points of the drawing, then where they go.
#[derive(Debug)]
struct AlignPrompts;

impl PromptMachine for AlignPrompts {
    fn next(&self, state: &PromptState<'_>) -> Result<Step> {
        let points: Vec<serde_json::Value> = state
            .answers
            .iter()
            .filter_map(|a| match &a.input {
                PromptInput::Point(p) => Some(serde_json::json!([p.x, p.y])),
                _ => None,
            })
            .collect();
        let Some(message) = ALIGN_PROMPTS.get(points.len()) else {
            let mut params = state.preset.clone();
            params.insert("points".into(), serde_json::Value::Array(points));
            return Ok(Step::Done(params));
        };
        Ok(Step::Ask(Prompt::new(
            format!("point-{}", points.len()),
            message.message_id,
            Accept::Point {
                dims: PointDims::Two,
            },
        )))
    }
}

/// A message of the catalog, named by identifier.
#[derive(Debug)]
struct Msg {
    message_id: &'static str,
}

/// Registers the underlay commands.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
#[allow(clippy::too_many_lines, reason = "one registration per command")]
pub fn register(registry: &mut Registry) -> Result<()> {
    let edit = [Permission::Read, Permission::Edit];
    let file = [Permission::Read, Permission::Edit, Permission::FileRead];
    registry.register(
        CommandSpec::new(
            UNDERLAY_ADD,
            Msg {
                message_id: "ab-cmd-underlay-add-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-underlay-add-description",
            }
            .message_id,
            add,
        )
        .with_permissions(file),
    )?;
    registry.register(
        CommandSpec::new(
            SHEET_IMPORT,
            Msg {
                message_id: "ab-cmd-sheet-import-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-sheet-import-description",
            }
            .message_id,
            import_on_sheet,
        )
        .with_permissions(file),
    )?;
    registry.register(
        CommandSpec::new(
            SHEET_RELOAD_ITEM,
            Msg {
                message_id: "ab-cmd-sheet-reload-item-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-sheet-reload-item-description",
            }
            .message_id,
            reload_item,
        )
        .with_permissions(file),
    )?;
    registry.register(
        CommandSpec::new(
            UNDERLAY_TRACE,
            Msg {
                message_id: "ab-cmd-underlay-trace-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-underlay-trace-description",
            }
            .message_id,
            trace,
        )
        .with_permissions(file),
    )?;
    registry.register(
        CommandSpec::new(
            UNDERLAY_RELOAD,
            Msg {
                message_id: "ab-cmd-underlay-reload-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-underlay-reload-description",
            }
            .message_id,
            reload,
        )
        .with_permissions(file),
    )?;
    registry.register(
        CommandSpec::new(
            UNDERLAY_ALIGN,
            Msg {
                message_id: "ab-cmd-underlay-align-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-underlay-align-description",
            }
            .message_id,
            align,
        )
        .with_prompt(Arc::new(AlignPrompts))
        .with_permissions(edit),
    )?;
    registry.register(
        CommandSpec::new(
            UNDERLAY_SET,
            Msg {
                message_id: "ab-cmd-underlay-set-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-underlay-set-description",
            }
            .message_id,
            set,
        )
        .with_permissions(edit),
    )
}
