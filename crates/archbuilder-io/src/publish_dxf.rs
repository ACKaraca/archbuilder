//! DXF publishing (AB-SHEET-012, subset): [`publish_dxf`] writes one sheet as a DXF file in paper
//! space at true scale, or one plan view in model space at 1:1 in meters, through `arc-io-dxf`.
//!
//! The drawing is the one the PDF publication draws ([`crate::publish`]): the same sheet layout,
//! the same view drawings and annotations. Only the output differs. Each line, fill and point is
//! an entity on the layer the project gives to its element category ([`cad_layers`]); texts are
//! `TEXT` or `MTEXT` entities in the style named after the bundled font, not outlines; the
//! dimensions of plan annotations are the lines and texts the view draws for them. The function is
//! pure like [`crate::publish::publish_pdf`]: a snapshot in, file bytes and a loss report out.
//!
//! A sheet is in millimeters (`$INSUNITS` 4) and its entities are in paper space; a plan view is in
//! meters (`$INSUNITS` 6) in model space, with the line weights of a sheet. Several sheets go into
//! one file as its layouts. Pictures are PNG files beside the drawing, which names them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use arc_base::{Cancel, Color, Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry};
use arc_doc::{Header, Snapshot};
use arc_draft::clip::Piece;
use arc_draft::fonts::BUNDLED_OUTLINE_FAMILY;
use arc_draft::plot::{Item, ItemKind};
use arc_draft::plot_style::Pen;
use arc_draft::text_layout::{HAlign, VAlign};
use arc_geom::{Curve2, CurveFlatten, Loop2, Polyline2};
use arc_io_common::loss::{Argument, LossItem, LossReport, Reason};
use arc_io_dxf::model::{
    AppId, Arc, Block, BlockBegin, BlockRecord, Circle, Dictionary, DictionaryEntry, DimStyle,
    Hatch, HatchBoundary, HatchLoop, HatchVertex, Head, Layer, Layout, Line, Linetype, LwPolyline,
    LwVertex, MText, Point, SeqEnd, Table, TableEntry, Tables, Text, TextStyle, VPort,
};
use arc_io_dxf::{
    Drawing, Entity, EntityKind, Group, Handle, Object, ObjectKind, Version, WriteOptions, write,
};
use archbuilder_model::cad_layers::{self, Layers};
use archbuilder_model::drawing::view_drawing;
use archbuilder_model::sheet::{self, Sheet};
use archbuilder_model::types;
use archbuilder_model::{names, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::{codes, reasons};
use crate::publish::{Labels, Letters, Note, labels, sheet_stream, view_items};
use crate::publish_dxf_pictures::{Pictures, picture_objects};
use crate::time::iso8601;

/// The name of the text style: the bundled font's family.
pub const TEXT_STYLE: &str = BUNDLED_OUTLINE_FAMILY;
/// The font file the text style names.
const FONT_FILE: &str = "NotoSans-Regular.ttf";
/// The lineweights the format allows, in hundredths of a millimeter.
const LINEWEIGHTS: [i16; 24] = [
    0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200,
    211,
];
/// The `$INSUNITS` code of millimeters and of meters.
const MILLIMETERS: i64 = 4;
const METERS: i64 = 6;

/// What to publish: sheets or one plan view.
#[derive(Debug, Clone)]
pub enum Target {
    /// A sheet, in paper space in millimeters.
    Sheet(ObjectId),
    /// Several sheets, each a layout in paper space in millimeters.
    Sheets(Vec<ObjectId>),
    /// A plan view, in model space in meters.
    Plan(ObjectId),
}

/// The file format of a publication of this module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Dxf,
    Dwg,
}

/// The options of [`publish_dxf`] and [`publish_dwg`].
#[derive(Debug, Clone)]
pub struct DxfOptions {
    /// What to publish.
    pub target: Target,
    /// The language of the title block labels: `tr` for Turkish, anything else English.
    pub language: String,
    /// What the names of the picture files begin with; without it pictures are left out.
    pub pictures: Option<String>,
}

/// A DXF or DWG publication.
#[derive(Debug, Clone)]
pub struct PublishedDxf {
    /// The file.
    pub bytes: Vec<u8>,
    /// The document revision the drawing was made from.
    pub revision: u64,
    /// The picture files the drawing names, to be written beside it.
    pub pictures: Vec<(String, Vec<u8>)>,
    /// The numbers of the sheets published; empty for a plan view.
    pub sheets: Vec<String>,
    /// The BLAKE3 checksum of the file in hexadecimal.
    pub checksum: String,
    /// The viewports left out because their view draws nothing.
    pub skipped: usize,
    /// The entities written.
    pub entities: usize,
    /// What the file does not carry, with the writer's own items.
    pub report: LossReport,
}

#[derive(Default)]
struct Counts {
    flattened: i64,
    unbounded: i64,
    dashes: i64,
    colored: i64,
    texts: i64,
    pictures: i64,
}

/// The entities of a drawing being collected.
struct Sink<'a> {
    snapshot: &'a Snapshot,
    paper: bool,
    /// The chord tolerance of a flattened curve, in the units of the file.
    chord: f64,
    entities: Vec<Entity>,
    layers: &'a Layers,
    /// The layers in use, with their colors.
    used: BTreeMap<String, i16>,
    parts: BTreeMap<ObjectId, &'static str>,
    pictures: Pictures,
    elements: BTreeSet<ObjectId>,
    counts: Counts,
}

/// The nearest lineweight code of a width in millimeters.
fn lineweight(width: f64) -> i16 {
    let hundredths = if width.is_finite() {
        width * 100.0
    } else {
        0.0
    };
    LINEWEIGHTS
        .into_iter()
        .min_by(|a, b| {
            (f64::from(*a) - hundredths)
                .abs()
                .total_cmp(&(f64::from(*b) - hundredths).abs())
        })
        .unwrap_or(0)
}

/// A color as the 24 bits of the format.
#[expect(clippy::cast_possible_truncation, reason = "values in 0..=255")]
fn true_color(color: Color) -> i32 {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as i32;
    (byte(color.r) << 16) | (byte(color.g) << 8) | byte(color.b)
}

/// Whether the color has a hue of its own, which a layer cannot give.
fn has_hue(color: Color) -> bool {
    color.r.max(color.g).max(color.b) - color.r.min(color.g).min(color.b) > 0.05
}

fn degrees(radians: f64) -> f64 {
    radians.to_degrees().rem_euclid(360.0)
}

impl Sink<'_> {
    fn push(&mut self, source: ObjectId, kind: EntityKind, pen: Option<&Pen>) -> &mut Entity {
        let snapshot = self.snapshot;
        let part = *self
            .parts
            .entry(source)
            .or_insert_with(|| cad_layers::part_of(snapshot, source));
        if part != cad_layers::SHEET && part != cad_layers::ANNOTATION {
            self.elements.insert(source);
        }
        let (layer, color) = self.layers.get(part);
        if !self.used.contains_key(layer) {
            self.used.insert(layer.to_owned(), color);
        }
        let mut entity = Entity::new(kind);
        entity.props.layer = layer.to_owned();
        entity.props.lineweight = Some(lineweight(pen.map_or(0.0, |p| p.width)));
        entity.props.paper_space = self.paper;
        if let Some(pen) = pen.filter(|p| has_hue(p.color)) {
            entity.props.true_color = Some(true_color(pen.color));
        }
        self.entities.push(entity);
        let last = self.entities.len() - 1;
        &mut self.entities[last]
    }

    fn curve(&mut self, source: ObjectId, curve: &Curve2, pen: &Pen) {
        let z = |p: arc_base::math::Point2| [p.x, p.y, 0.0];
        match curve {
            Curve2::Segment(s) => {
                let kind = EntityKind::Line(Line {
                    start: z(s.start()),
                    end: z(s.end()),
                });
                self.push(source, kind, Some(pen));
            }
            Curve2::Circle(c) => {
                let kind = EntityKind::Circle(Circle {
                    center: z(c.center()),
                    radius: c.radius(),
                });
                self.push(source, kind, Some(pen));
            }
            Curve2::Arc(a) => {
                let (from, to) = if a.sweep() >= 0.0 {
                    (a.start_angle(), a.start_angle() + a.sweep())
                } else {
                    (a.start_angle() + a.sweep(), a.start_angle())
                };
                let kind = EntityKind::Arc(Arc {
                    center: z(a.center()),
                    radius: a.radius(),
                    start_angle: degrees(from),
                    end_angle: degrees(to),
                });
                self.push(source, kind, Some(pen));
            }
            Curve2::Polyline(p) => self.polyline(source, p, pen),
            Curve2::Ray(_) | Curve2::Line(_) => self.counts.unbounded += 1,
            Curve2::Ellipse(_) | Curve2::EllipticalArc(_) | Curve2::Nurbs(_) => {
                match curve.flatten(self.chord, 0.2, 4096) {
                    Ok(points) => {
                        self.counts.flattened += 1;
                        let vertices = points
                            .iter()
                            .map(|p| LwVertex {
                                location: [p.x, p.y],
                                ..LwVertex::default()
                            })
                            .collect();
                        let kind = EntityKind::LwPolyline(LwPolyline {
                            flags: 0,
                            vertices,
                            ..LwPolyline::default()
                        });
                        self.push(source, kind, Some(pen));
                    }
                    Err(_) => self.counts.unbounded += 1,
                }
            }
        }
    }

    fn polyline(&mut self, source: ObjectId, p: &Polyline2, pen: &Pen) {
        let vertices = p
            .vertices()
            .iter()
            .map(|v| LwVertex {
                location: [v.point.x, v.point.y],
                bulge: (v.bulge != 0.0).then_some(v.bulge),
                ..LwVertex::default()
            })
            .collect();
        let kind = EntityKind::LwPolyline(LwPolyline {
            flags: i16::from(p.is_closed()),
            vertices,
            ..LwPolyline::default()
        });
        self.push(source, kind, Some(pen));
    }

    /// The vertices of a loop: curves other than segments are flattened.
    fn loop_vertices(&mut self, l: &Loop2) -> Vec<HatchVertex> {
        let mut out = Vec::new();
        for curve in l.curves() {
            let points = match curve {
                Curve2::Segment(s) => vec![s.start(), s.end()],
                other => {
                    self.counts.flattened += 1;
                    other.flatten(self.chord, 0.2, 4096).unwrap_or_default()
                }
            };
            let keep = points.len().saturating_sub(1);
            out.extend(points.iter().take(keep).map(|p| HatchVertex {
                location: [p.x, p.y],
                bulge: 0.0,
            }));
        }
        out
    }

    fn hatch(&mut self, source: ObjectId, loops: Vec<HatchLoop>, pen: &Pen) {
        let kind = EntityKind::Hatch(Hatch {
            pattern_name: "SOLID".to_owned(),
            solid: 1,
            associative: 0,
            style: Some(0),
            pattern_type: Some(1),
            loops,
            ..Hatch::default()
        });
        self.push(source, kind, None).props.true_color = Some(true_color(pen.color));
    }

    /// The entities of `items` and `notes`.
    fn collect(&mut self, items: &[Item], notes: &[Note]) -> Vec<Entity> {
        for item in items {
            self.item(item);
        }
        for note in notes {
            self.note(note);
        }
        std::mem::take(&mut self.entities)
    }

    fn item(&mut self, item: &Item) {
        match &item.kind {
            ItemKind::Point { at, pen } => {
                let kind = EntityKind::Point(Point {
                    location: [at.x, at.y, 0.0],
                    ..Point::default()
                });
                self.push(item.source, kind, Some(pen));
            }
            ItemKind::Stroke { curve, pieces, pen } => {
                if pen.color.r > 0.05 && !has_hue(pen.color) {
                    self.counts.colored += 1;
                }
                match pieces {
                    None => self.curve(item.source, curve, pen),
                    Some(pieces) => {
                        self.counts.dashes += 1;
                        for piece in pieces {
                            match piece {
                                Piece::Curve(c) => self.curve(item.source, c, pen),
                                Piece::Point(at) => {
                                    let kind = EntityKind::Point(Point {
                                        location: [at.x, at.y, 0.0],
                                        ..Point::default()
                                    });
                                    self.push(item.source, kind, Some(pen));
                                }
                            }
                        }
                    }
                }
            }
            // DXF has no covering fill: a masking region keeps only its boundary.
            ItemKind::Fill { .. } if item.part == archbuilder_model::annotation::MASK_PART => {}
            ItemKind::Fill { region, pen } => {
                let vertices = region
                    .vertices()
                    .iter()
                    .map(|v| HatchVertex {
                        location: [v.point.x, v.point.y],
                        bulge: v.bulge,
                    })
                    .collect();
                let outer = HatchLoop {
                    flags: 1,
                    boundary: HatchBoundary::Polyline {
                        has_bulge: true,
                        closed: true,
                        vertices,
                    },
                    sources: Vec::new(),
                };
                self.hatch(item.source, vec![outer], pen);
            }
            ItemKind::RegionFill { region, pen } => {
                for part in region.parts() {
                    let mut loops = Vec::new();
                    let outer = std::iter::once((1, part.outer()));
                    for (flags, l) in outer.chain(part.holes().iter().map(|h| (0, h))) {
                        let vertices = self.loop_vertices(l);
                        loops.push(HatchLoop {
                            flags,
                            boundary: HatchBoundary::Polyline {
                                has_bulge: false,
                                closed: true,
                                vertices,
                            },
                            sources: Vec::new(),
                        });
                    }
                    self.hatch(item.source, loops, pen);
                }
            }
            // The outlines of text are replaced by the text entities of the notes.
            ItemKind::Mask { .. } | ItemKind::Glyphs { .. } => {}
            ItemKind::Image {
                image,
                opacity,
                pixels,
            } => {
                let made = pixels
                    .as_ref()
                    .and_then(|p| self.pictures.place(image, *opacity, p));
                match made {
                    Some(made) => {
                        self.push(item.source, EntityKind::Image(made), None);
                    }
                    None => self.counts.pictures += 1,
                }
            }
        }
    }

    /// A text entity of `note`: `TEXT` for one line, `MTEXT` for several.
    fn note(&mut self, note: &Note) {
        self.counts.texts += 1;
        let at = note
            .placement
            .transform_point(&arc_base::math::Point2::new(0.0, 0.0));
        let m = note.placement.matrix();
        let rotation = degrees(m[(1, 0)].atan2(m[(0, 0)]));
        let point = [at.x, at.y, 0.0];
        let multi = note.text.contains('\n');
        let kind = if multi {
            let column = match note.halign {
                HAlign::Left => 0,
                HAlign::Center => 1,
                HAlign::Right => 2,
            };
            let row = match note.valign {
                VAlign::Top => 0,
                VAlign::Middle => 1,
                VAlign::Baseline | VAlign::Bottom => 2,
            };
            EntityKind::MText(MText {
                insert: point,
                height: note.height,
                attachment: Some(1 + column + 3 * row),
                style: Some(TEXT_STYLE.to_owned()),
                rotation: Some(rotation),
                text: note
                    .text
                    .replace('\\', "\\\\")
                    .replace('{', "\\{")
                    .replace('}', "\\}")
                    .replace('\n', "\\P"),
                ..MText::default()
            })
        } else {
            let (horizontal, vertical) = (
                match note.halign {
                    HAlign::Left => 0,
                    HAlign::Center => 1,
                    HAlign::Right => 2,
                },
                match note.valign {
                    VAlign::Baseline => 0,
                    VAlign::Bottom => 1,
                    VAlign::Middle => 2,
                    VAlign::Top => 3,
                },
            );
            let aligned = horizontal != 0 || vertical != 0;
            EntityKind::Text(Text {
                insert: point,
                height: note.height,
                value: note.text.clone(),
                rotation: Some(rotation),
                style: Some(TEXT_STYLE.to_owned()),
                horizontal: aligned.then_some(horizontal),
                align: aligned.then_some(point),
                vertical: aligned.then_some(vertical),
                ..Text::default()
            })
        };
        self.push(note.source, kind, None);
    }
}

/// The handles of the structure of a drawing.
pub(crate) struct Handles(u64);

impl Handles {
    pub(crate) fn next(&mut self) -> Handle {
        self.0 += 1;
        Handle(self.0)
    }
}

/// A layout of the drawing: its name and what is on it.
struct Page {
    name: String,
    entities: Vec<Entity>,
}

fn head(h: &mut Handles, owner: Handle) -> Head {
    Head {
        handle: Some(h.next()),
        owner: Some(owner),
        app_groups: Vec::new(),
    }
}

fn table<T>(h: &mut Handles) -> Table<T> {
    Table {
        head: head(h, Handle(0)),
        extras: Vec::new(),
        xdata: Vec::new(),
        entries: Vec::new(),
    }
}

fn entry<T>(h: &mut Handles, owner: Handle, name: &str, data: T) -> TableEntry<T> {
    TableEntry {
        head: head(h, owner),
        name: name.to_owned(),
        flags: 0,
        data,
        extras: Vec::new(),
        xdata: Vec::new(),
    }
}

fn owner_of<T>(t: &Table<T>) -> Handle {
    t.head.handle.unwrap_or_default()
}

/// The tables of a drawing but its blocks: applications, viewports, styles, line types and layers.
fn tables(h: &mut Handles, layers: &BTreeMap<String, i16>) -> Tables {
    let mut tables = Tables::default();
    let mut appids: Table<AppId> = table(h);
    let owner = owner_of(&appids);
    appids
        .entries
        .push(entry(h, owner, "ACAD", AppId::default()));
    tables.appids = Some(appids);
    let mut vports: Table<VPort> = table(h);
    let owner = owner_of(&vports);
    vports.entries.push(entry(
        h,
        owner,
        "*Active",
        VPort {
            upper_right: [1.0, 1.0],
            direction: [0.0, 0.0, 1.0],
            height: 1.0,
            aspect: 1.0,
            lens: 50.0,
            ..VPort::default()
        },
    ));
    tables.vports = Some(vports);
    let mut styles: Table<TextStyle> = table(h);
    let owner = owner_of(&styles);
    for (name, font) in [("Standard", "txt"), (TEXT_STYLE, FONT_FILE)] {
        styles.entries.push(entry(
            h,
            owner,
            name,
            TextStyle {
                width_factor: 1.0,
                font: font.to_owned(),
                ..TextStyle::default()
            },
        ));
    }
    tables.styles = Some(styles);
    let mut linetypes: Table<Linetype> = table(h);
    let owner = owner_of(&linetypes);
    for name in ["ByBlock", "ByLayer", "Continuous"] {
        linetypes.entries.push(entry(
            h,
            owner,
            name,
            Linetype {
                description: if name == "Continuous" {
                    "Solid line".to_owned()
                } else {
                    String::new()
                },
                alignment: 65,
                ..Linetype::default()
            },
        ));
    }
    tables.linetypes = Some(linetypes);
    tables.layers = Some(layer_table(h, layers));
    let mut dimstyles: Table<DimStyle> = table(h);
    let owner = owner_of(&dimstyles);
    dimstyles
        .entries
        .push(entry(h, owner, "Standard", DimStyle::default()));
    tables.dimstyles = Some(dimstyles);
    tables
}

/// The drawing around `pages`: tables, the spaces, the layouts and the header. The one page of a
/// drawing that is not on paper is the model space.
fn drawing(
    mut pages: Vec<Page>,
    layers: &BTreeMap<String, i16>,
    paper: bool,
    pictures: &Pictures,
) -> Drawing {
    let extents = pages.first().and_then(|p| extents_of(&p.entities));
    let mut h = Handles(0x0F);
    let root = h.next();
    let model = h.next();
    let mut model_entities = Vec::new();
    if !paper {
        model_entities = pages.drain(..).flat_map(|p| p.entities).collect();
        // A drawing always has a layout.
        pages.push(Page {
            name: "Layout1".to_owned(),
            entities: Vec::new(),
        });
    }
    let papers: Vec<Handle> = pages.iter().map(|_| h.next()).collect();
    let mut tables = tables(&mut h, layers);
    let mut spaces_of = vec![("*Model_Space".to_owned(), model)];
    for (k, record) in papers.iter().enumerate() {
        let name = match k {
            0 => "*Paper_Space".to_owned(),
            k => format!("*Paper_Space{}", k - 1),
        };
        spaces_of.push((name, *record));
    }
    let (records, mut blocks) = spaces(&mut h, &spaces_of);
    tables.block_records = Some(records);
    let names: Vec<&str> = pages.iter().map(|p| p.name.as_str()).collect();
    let mut objects = layout_objects(&mut h, (root, model), &names, &papers);
    let owned = |entities: Vec<Entity>, owner: Handle| {
        entities.into_iter().map(move |mut e| {
            e.head.owner = Some(owner);
            e
        })
    };
    // The entities section holds the model and the first layout; the others are in their blocks.
    let mut entities: Vec<Entity> = owned(model_entities, model).collect();
    for (k, (page, record)) in pages.into_iter().zip(&papers).enumerate() {
        let on_page = owned(page.entities, *record);
        match blocks.get_mut(k + 1).filter(|_| k > 0) {
            Some(block) => block.entities.extend(on_page),
            None => entities.extend(on_page),
        }
    }
    let members = blocks.iter_mut().flat_map(|b| &mut b.entities);
    let classes = picture_objects(
        &mut h,
        pictures,
        entities.iter_mut().chain(members),
        &mut objects,
    );
    let header = header(paper, extents);
    Drawing {
        version: Version::R2018,
        header,
        tables,
        blocks,
        entities,
        objects,
        classes,
        ..Drawing::default()
    }
}

/// The layer table: layer `0` and the layers in use, each with its color.
fn layer_table(h: &mut Handles, layers: &BTreeMap<String, i16>) -> Table<Layer> {
    let mut layer_table: Table<Layer> = table(h);
    let owner = owner_of(&layer_table);
    let used = layers.iter().map(|(name, color)| (name.as_str(), *color));
    for (name, color) in std::iter::once(("0", 7)).chain(used) {
        layer_table.entries.push(entry(
            h,
            owner,
            name,
            Layer {
                color,
                linetype: "Continuous".to_owned(),
                lineweight: Some(-3),
                ..Layer::default()
            },
        ));
    }
    layer_table
}

/// The block records and the empty blocks of the spaces.
fn spaces(h: &mut Handles, spaces: &[(String, Handle)]) -> (Table<BlockRecord>, Vec<Block>) {
    let mut records: Table<BlockRecord> = table(h);
    let owner = owner_of(&records);
    let mut blocks = Vec::new();
    for (name, record) in spaces {
        let record = *record;
        let mut e = entry(h, owner, name, BlockRecord::default());
        e.head.handle = Some(record);
        records.entries.push(e);
        let structural = |kind| {
            let mut e = Entity::new(kind);
            e.head.handle = None;
            e.head.owner = Some(record);
            e
        };
        blocks.push(Block {
            begin: structural(EntityKind::Block(BlockBegin {
                name: name.to_owned(),
                ..BlockBegin::default()
            })),
            entities: Vec::new(),
            end: structural(EntityKind::BlockEnd(SeqEnd::default())),
        });
    }
    (records, blocks)
}

/// The dictionaries and layouts of the spaces.
fn layout_objects(
    h: &mut Handles,
    (root, model): (Handle, Handle),
    names: &[&str],
    papers: &[Handle],
) -> Vec<Object> {
    let layouts = h.next();
    let model_layout = h.next();
    let object = |handle: Handle, owner: Handle, kind: ObjectKind| {
        let mut o = Object::new(kind);
        o.head.handle = Some(handle);
        o.head.owner = Some(owner);
        o
    };
    let owned = |name: &str, handle: Handle| DictionaryEntry {
        name: name.to_owned(),
        handle,
        hard_owner: true,
    };
    let layout = |name: &str, order: i16, record: Handle| {
        ObjectKind::Layout(Layout {
            name: name.to_owned(),
            flags: 1,
            tab_order: order,
            block_record: Some(record),
            ..Layout::default()
        })
    };
    let mut listed = Vec::new();
    let mut made = Vec::new();
    for (order, (name, record)) in (1..).zip(names.iter().zip(papers)) {
        let handle = h.next();
        listed.push(owned(name, handle));
        made.push(object(handle, layouts, layout(name, order, *record)));
    }
    listed.push(owned("Model", model_layout));
    let mut out = vec![
        object(
            root,
            Handle(0),
            ObjectKind::Dictionary(Dictionary {
                cloning: Some(1),
                entries: vec![owned("ACAD_LAYOUT", layouts)],
                ..Dictionary::default()
            }),
        ),
        object(
            layouts,
            root,
            ObjectKind::Dictionary(Dictionary {
                cloning: Some(1),
                entries: listed,
                ..Dictionary::default()
            }),
        ),
        object(model_layout, layouts, layout("Model", 0, model)),
    ];
    out.extend(made);
    out
}

/// The header: the unit, the measurement system and the extents of the drawing.
fn header(
    paper: bool,
    extents: Option<([f64; 2], [f64; 2])>,
) -> Vec<arc_io_dxf::model::HeaderVariable> {
    let units = if paper { MILLIMETERS } else { METERS };
    let mut header = vec![
        var("$INSUNITS", Group::int(70, units)),
        var("$MEASUREMENT", Group::int(70, 1)),
    ];
    if let Some((lo, hi)) = extents {
        let (min, max) = if paper {
            ("$PEXTMIN", "$PEXTMAX")
        } else {
            ("$EXTMIN", "$EXTMAX")
        };
        for (name, p) in [(min, lo), (max, hi)] {
            header.push(arc_io_dxf::model::HeaderVariable {
                name: name.to_owned(),
                values: vec![
                    Group::double(10, p[0]),
                    Group::double(20, p[1]),
                    Group::double(30, 0.0),
                ],
            });
        }
    }
    header
}

fn var(name: &str, group: Group) -> arc_io_dxf::model::HeaderVariable {
    arc_io_dxf::model::HeaderVariable {
        name: name.to_owned(),
        values: vec![group],
    }
}

fn loss_item(reason: Reason, count: i64) -> Option<LossItem> {
    (count > 0).then(|| LossItem {
        outcome: reason.outcome,
        severity: reason.severity,
        source_id: None,
        record_kind: None,
        object_id: None,
        reason: reason.code.to_owned(),
        message_id: reason.message_id.to_owned(),
        arguments: BTreeMap::from([("count".to_owned(), Argument::Int(count))]),
    })
}

fn extents_of(entities: &[Entity]) -> Option<([f64; 2], [f64; 2])> {
    let mut lo = [f64::MAX; 2];
    let mut hi = [f64::MIN; 2];
    let mut any = false;
    let mut take = |p: [f64; 2]| {
        any = true;
        for i in 0..2 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    };
    for e in entities {
        match &e.kind {
            EntityKind::Line(l) => {
                take([l.start[0], l.start[1]]);
                take([l.end[0], l.end[1]]);
            }
            EntityKind::LwPolyline(p) => p.vertices.iter().for_each(|v| take(v.location)),
            EntityKind::Circle(c) => {
                take([c.center[0] - c.radius, c.center[1] - c.radius]);
                take([c.center[0] + c.radius, c.center[1] + c.radius]);
            }
            EntityKind::Arc(a) => {
                take([a.center[0] - a.radius, a.center[1] - a.radius]);
                take([a.center[0] + a.radius, a.center[1] + a.radius]);
            }
            EntityKind::Point(p) => take([p.location[0], p.location[1]]),
            EntityKind::Text(t) => take([t.insert[0], t.insert[1]]),
            EntityKind::MText(t) => take([t.insert[0], t.insert[1]]),
            _ => {}
        }
    }
    any.then_some((lo, hi))
}

/// Adds what the file does not carry to `report`.
fn add_losses(
    report: &mut LossReport,
    (counts, elements): (&Counts, usize),
    (viewports, skipped): (usize, usize),
) {
    let losses = [
        (reasons::DXF_CURVE_FLATTENED, counts.flattened),
        (reasons::DXF_CURVE_UNBOUNDED, counts.unbounded),
        (reasons::DXF_DASHES_SPLIT, counts.dashes),
        (reasons::DXF_STROKE_COLOR, counts.colored),
        (reasons::DXF_TEXT_LAYOUT, counts.texts),
        (reasons::DXF_PICTURE, counts.pictures),
        (
            reasons::DXF_VIEWPORT_BOUND,
            i64::try_from(viewports.saturating_sub(skipped)).unwrap_or(i64::MAX),
        ),
        (
            reasons::DXF_VIEW_SKIPPED,
            i64::try_from(skipped).unwrap_or(i64::MAX),
        ),
        (
            reasons::DXF_ELEMENT_DATA,
            i64::try_from(elements).unwrap_or(i64::MAX),
        ),
    ];
    for (reason, n) in losses {
        if let Some(item) = loss_item(reason, n) {
            match item.outcome {
                arc_io_common::loss::Outcome::Approximated => report.summary.approximated += 1,
                _ => report.summary.dropped += 1,
            }
            report.items.push(item);
        }
    }
}

/// Publishes one sheet or plan view of `snapshot` as a DXF file.
///
/// # Errors
/// `ab.io.publish_sheet_unknown` for an object that is not a sheet, `ab.io.publish_view_unknown`
/// for one that is not a plan view that draws something, `ab.io.publish_failed` when a sheet cannot
/// be drawn, and the errors of `arc-io-dxf`'s writer.
pub fn publish_dxf(snapshot: &Snapshot, options: &DxfOptions) -> Result<PublishedDxf> {
    publish_as(snapshot, options, Format::Dxf)
}

/// Publishes what [`publish_dxf`] does as a DWG file of the same version. The file is read again
/// after the write, and the report names what it does not hold.
///
/// # Errors
/// Those of [`publish_dxf`], and those of `arc-io-dwg`'s writer.
pub fn publish_dwg(snapshot: &Snapshot, options: &DxfOptions) -> Result<PublishedDxf> {
    publish_as(snapshot, options, Format::Dwg)
}

/// The name of the layout of a sheet: what a layout can be called, and no other is.
fn layout_name(sheet: &Sheet, taken: &[Page]) -> String {
    let text = format!("{} {}", sheet.number, sheet.name);
    let clean: String = text
        .chars()
        .map(|c| {
            if c.is_control() || "<>/\\\":;?*|,=`".contains(c) {
                '-'
            } else {
                c
            }
        })
        .take(200)
        .collect();
    let clean = clean.trim();
    let free = |n: &String| {
        !n.is_empty() && !names::same(n, "Model") && !taken.iter().any(|p| names::same(&p.name, n))
    };
    std::iter::once(clean.to_owned())
        .chain((2..=taken.len() + 3).map(|k| format!("{clean} ({k})")))
        .find(free)
        .unwrap_or_else(|| "Layout1".to_owned())
}

/// The sheets of a publication as they are drawn, one after the other.
fn sheet_pages(
    sink: &mut Sink<'_>,
    ids: &[ObjectId],
    (fonts, l): (&Letters, &Labels),
    (viewports, skipped): (&mut usize, &mut usize),
) -> Result<(Vec<Page>, Vec<String>)> {
    let snapshot = sink.snapshot;
    let (mut pages, mut numbers) = (Vec::new(), Vec::new());
    for id in ids {
        let object = spatial::get(snapshot, *id)
            .filter(|o| spatial::type_of(snapshot, o.id).as_deref() == Some(types::SHEET))
            .ok_or_else(|| Error::new(codes::PUBLISH_SHEET_UNKNOWN))?;
        let sheet =
            Sheet::from_values(&object.values).ok_or_else(|| Error::new(codes::PUBLISH_FAILED))?;
        *viewports += sheet::viewports(snapshot, *id).len();
        let built = sheet_stream(snapshot, fonts, *id, &sheet, l, &Cancel::new(), skipped)?;
        let name = layout_name(&sheet, &pages);
        numbers.push(sheet.number);
        let entities = sink.collect(&built.stream.items, &built.notes);
        pages.push(Page { name, entities });
    }
    Ok((pages, numbers))
}

/// The plan, section or elevation `id` in the model space.
fn view_page(sink: &mut Sink<'_>, id: ObjectId, (fonts, l): (&Letters, &Labels)) -> Result<Page> {
    let snapshot = sink.snapshot;
    let unknown = || Error::new(codes::PUBLISH_VIEW_UNKNOWN);
    let view = spatial::get(snapshot, id)
        .filter(|o| is_exportable(snapshot, o.id))
        .ok_or_else(unknown)?;
    let drawn = view_drawing(snapshot, &view, &Cancel::new())
        .filter(|d| d.bounds().is_some())
        .ok_or_else(unknown)?;
    let (mut notes, mut failed) = (Vec::new(), Vec::new());
    let identity = arc_base::math::Transform2::identity();
    let items = view_items(
        snapshot,
        fonts,
        l,
        (&view, &drawn),
        (&identity, 1.0),
        (&mut notes, &mut failed),
    )?;
    Ok(Page {
        name: String::new(),
        entities: sink.collect(&items, &notes),
    })
}

fn publish_as(snapshot: &Snapshot, options: &DxfOptions, format: Format) -> Result<PublishedDxf> {
    let l = labels(&options.language);
    let (mut viewports, mut skipped) = (0, 0);
    let paper = !matches!(options.target, Target::Plan(_));
    let fonts = if paper {
        Letters::of(snapshot, &l)
    } else {
        Letters::default()
    };
    let layers = Layers::of(snapshot);
    let mut sink = Sink {
        snapshot,
        paper,
        chord: if paper { 0.01 } else { 0.00001 },
        entities: Vec::new(),
        layers: &layers,
        used: BTreeMap::new(),
        parts: BTreeMap::new(),
        pictures: Pictures::new(options.pictures.clone()),
        elements: BTreeSet::new(),
        counts: Counts::default(),
    };
    let one;
    let (pages, sheets) = match &options.target {
        Target::Plan(id) => (vec![view_page(&mut sink, *id, (&fonts, &l))?], Vec::new()),
        Target::Sheet(_) | Target::Sheets(_) => {
            let ids = match &options.target {
                Target::Sheets(ids) => ids.as_slice(),
                Target::Sheet(id) => {
                    one = [*id];
                    &one
                }
                Target::Plan(_) => &[],
            };
            if ids.is_empty() {
                return Err(Error::new(codes::PUBLISH_NO_SHEETS));
            }
            let counted = (&mut viewports, &mut skipped);
            sheet_pages(&mut sink, ids, (&fonts, &l), counted)?
        }
    };
    let count = pages.iter().map(|p| p.entities.len()).sum();
    let built = drawing(pages, &sink.used, paper, &sink.pictures);
    let (bytes, mut report) = match format {
        Format::Dxf => {
            let written = write(&built, &mut WriteOptions::for_version(Version::R2018))?;
            (written.bytes, written.report)
        }
        Format::Dwg => {
            let written = arc_io_dwg::write(&built, &arc_io_dwg::WriteOptions::default())?;
            (written.bytes, written.report)
        }
    };
    add_losses(
        &mut report,
        (&sink.counts, sink.elements.len()),
        (viewports, skipped),
    );
    let checksum = blake3::hash(&bytes).to_hex().to_string();
    Ok(PublishedDxf {
        bytes,
        revision: snapshot.revision(),
        pictures: sink.pictures.files()?,
        sheets,
        checksum,
        skipped,
        entities: count,
        report,
    })
}

/// The identifier of the publish command.
pub const PUBLISH_DXF: &str = "archbuilder.file.publish_dxf";

/// The identifier of the command that publishes the same as a DWG file.
pub const PUBLISH_DWG: &str = "archbuilder.file.publish_dwg";

/// Parameters of `archbuilder.file.publish_dxf` and `archbuilder.file.publish_dwg`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PublishDxfParams {
    /// The file to write, inside the session's write roots.
    #[schemars(length(min = 1, max = 4095))]
    pub path: String,
    /// The sheet to publish in paper space at true scale, by number, name or identifier; give
    /// this or `view`, or neither for the plan view the application shows.
    #[serde(default)]
    pub sheet: Option<String>,
    /// The sheet set to publish into one file, each sheet a layout; an empty text stands for every
    /// sheet of the project. Give this instead of `sheet` and `view`.
    #[serde(default)]
    #[schemars(length(max = 200))]
    pub set: Option<String>,
    /// The plan view, section or elevation to publish in model space in meters; give this or
    /// `sheet`.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// The language of the title block labels (`tr` or `en`); that of the project by default.
    #[serde(default)]
    #[schemars(length(max = 16))]
    pub language: Option<String>,
}

/// What `archbuilder.file.publish_dxf` and `archbuilder.file.publish_dwg` return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PublishedDxfResult {
    /// The name of the file written, without its directory.
    pub file: String,
    /// The bytes written.
    pub bytes: u64,
    /// The document revision the drawing was made from, recorded in the publication.
    pub revision: u64,
    /// The names of the picture files written beside it.
    pub pictures: Vec<String>,
    /// The numbers of the sheets published; empty for a plan view.
    pub sheets: Vec<String>,
    /// The BLAKE3 checksum of the file.
    pub checksum: String,
    /// The entities written.
    pub entities: usize,
    /// The viewports left out because their view draws nothing.
    pub skipped: usize,
    /// The number of loss items: what the file does not carry.
    pub losses: usize,
    /// The publication record.
    pub publication: IdParam,
}

/// Whether the view can be exported on its own: a plan, section or elevation.
fn is_exportable(snapshot: &Snapshot, id: ObjectId) -> bool {
    spatial::type_of(snapshot, id).as_deref() == Some(types::PLAN_VIEW)
        || archbuilder_model::model_view::settings(snapshot, id).is_some_and(|s| s.is_drawing())
}

/// The sheets of the set `name`, or every sheet for an empty name.
fn sheets_of(snapshot: &Snapshot, name: &str) -> Result<Vec<ObjectId>> {
    if name.trim().is_empty() {
        return Ok(sheet::sheets(snapshot).iter().map(|s| s.id).collect());
    }
    sheet::set_of(snapshot, name.trim())
        .map(|(_, sheets)| sheets)
        .ok_or_else(|| Error::new(codes::PUBLISH_SHEET_UNKNOWN))
}

fn publish_command(
    ctx: &mut Context<'_>,
    p: PublishDxfParams,
    format: Format,
) -> Result<PublishedDxfResult> {
    ctx.checkpoint()?;
    let target = match (p.sheet, p.view, p.set) {
        (None, None, Some(set)) => Target::Sheets(sheets_of(ctx.snapshot(), &set)?),
        (Some(reference), None, None) => sheet::find(ctx.snapshot(), &reference)
            .map(Target::Sheet)
            .ok_or_else(|| Error::new(codes::PUBLISH_SHEET_UNKNOWN))?,
        (None, Some(IdParam(id)), None) => Target::Plan(id),
        // Neither: the plan view the application shows, as File > Export > DXF has no choice to make.
        (None, None, None) => ctx
            .setting(archbuilder_commands::annotation::VIEW_SETTING)
            .and_then(|v| v.as_str().and_then(|s| s.parse().ok()))
            .filter(|id| is_exportable(ctx.snapshot(), *id))
            .map(Target::Plan)
            .ok_or_else(|| Error::new(codes::PUBLISH_DXF_TARGET))?,
        _ => return Err(Error::new(codes::PUBLISH_DXF_TARGET)),
    };
    let path = Path::new(&p.path);
    let file = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_owned();
    let language = crate::publish::sheet_language(ctx, p.language);
    let stem = path.file_stem().and_then(|n| n.to_str());
    let options = DxfOptions {
        target,
        language,
        pictures: stem.map(str::to_owned),
    };
    let mut published = publish_as(ctx.snapshot(), &options, format)?;
    // The command's own snapshot is a candidate one revision above the document it started from;
    // the publication froze the document's revision.
    published.revision = ctx.txn()?.base().revision();
    let project =
        spatial::project(ctx.snapshot()).ok_or_else(|| Error::new(codes::NO_STRUCTURE))?;
    let id: ObjectId = ctx.new_id();
    let record = sheet::Publication {
        file: file.clone(),
        revision: published.revision,
        date: iso8601(ctx.now_unix_millis()).chars().take(10).collect(),
        sheets: published.sheets.clone(),
        checksum: published.checksum.clone(),
    };
    let header = Header {
        owner: Some(project.id),
        ..Header::default()
    };
    ctx.txn()?
        .create(types::PUBLICATION, id, header, record.values())?;
    archbuilder_commands::export_file::write(ctx, path, &published.bytes)?;
    for (name, bytes) in &published.pictures {
        archbuilder_commands::export_file::write(ctx, &path.with_file_name(name), bytes)?;
    }
    Ok(PublishedDxfResult {
        file,
        bytes: u64::try_from(published.bytes.len()).unwrap_or(u64::MAX),
        revision: published.revision,
        pictures: published.pictures.into_iter().map(|p| p.0).collect(),
        sheets: published.sheets,
        checksum: published.checksum,
        entities: published.entities,
        skipped: published.skipped,
        losses: published.report.items.len(),
        publication: IdParam(id),
    })
}

struct Message {
    message_id: &'static str,
}

const LABEL: Message = Message {
    message_id: "ab-io-command-publish-dxf-label",
};
const DESCRIPTION: Message = Message {
    message_id: "ab-io-command-publish-dxf-description",
};

const DWG_LABEL: Message = Message {
    message_id: "ab-io-command-publish-dwg-label",
};
const DWG_DESCRIPTION: Message = Message {
    message_id: "ab-io-command-publish-dwg-description",
};

/// Registers `archbuilder.file.publish_dxf` and `archbuilder.file.publish_dwg`: each writes the file and records the publication in
/// one undoable transaction (the file stays when the record is undone).
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            PUBLISH_DXF,
            LABEL.message_id,
            DESCRIPTION.message_id,
            |ctx: &mut Context<'_>, p| publish_command(ctx, p, Format::Dxf),
        )
        .with_permissions([Permission::Read, Permission::Edit, Permission::FileWrite]),
    )?;
    registry.register(
        CommandSpec::new(
            PUBLISH_DWG,
            DWG_LABEL.message_id,
            DWG_DESCRIPTION.message_id,
            |ctx: &mut Context<'_>, p| publish_command(ctx, p, Format::Dwg),
        )
        .with_permissions([Permission::Read, Permission::Edit, Permission::FileWrite]),
    )
}
