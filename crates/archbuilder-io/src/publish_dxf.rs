//! DXF publishing (AB-SHEET-012, subset): [`publish_dxf`] writes one sheet as a DXF file in paper
//! space at true scale, or one plan view in model space at 1:1 in meters, through `arc-io-dxf`.
//!
//! The drawing is the one the PDF publication draws ([`crate::publish`]): the same sheet layout,
//! the same view drawings and annotations. Only the output differs. Each line, fill and point is
//! an entity on the layer of the element category that produced it ([`LAYER_TABLE`]); texts are
//! `TEXT` or `MTEXT` entities in the style named after the bundled font, not outlines; the
//! dimensions of plan annotations are the lines and texts the view draws for them. The function is
//! pure like [`crate::publish::publish_pdf`]: a snapshot in, file bytes and a loss report out.
//!
//! A sheet is in millimeters (`$INSUNITS` 4) and its entities are in paper space; a plan view is in
//! meters (`$INSUNITS` 6) in model space, with the line weights of a sheet.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use arc_base::{Cancel, Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry};
use arc_doc::{Header, Snapshot};
use arc_draft::clip::Piece;
use arc_draft::fonts::{BUNDLED_OUTLINE_FAMILY, Fonts};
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
use archbuilder_model::drawing::view_drawing;
use archbuilder_model::sheet::{self, Sheet};
use archbuilder_model::spatial;
use archbuilder_model::types::{self, DOOR, FLOOR, GRID, ROOF, ROOM, STAIR, WALL, WINDOW};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::{codes, reasons};
use crate::publish::{Note, labels, sheet_stream, view_items};
use crate::time::iso8601;

/// The layer of an element category and its color (an index of the format's color table): the
/// default layer mapping. A source that is no row of the table is on [`OTHER_LAYER`]; the sheet's
/// border, title block and viewport titles (the `sheet` and `sheet_viewport` rows) share one layer.
pub const LAYER_TABLE: [(&str, &str, i16); 18] = [
    (WALL, "A-WALL", 7),
    (DOOR, "A-DOOR", 3),
    (WINDOW, "A-WINDOW", 4),
    (FLOOR, "A-FLOOR", 8),
    (ROOF, "A-ROOF", 30),
    (STAIR, "A-STAIR", 6),
    (ROOM, "A-ROOM", 2),
    (types::COLUMN, "S-COLS", 1),
    (types::BEAM, "S-BEAM", 3),
    (types::FOUNDATION, "S-FNDN", 4),
    (types::BEAM_SYSTEM, "S-BEAM", 3),
    (types::TRUSS, "S-BEAM", 3),
    (types::REBAR, "S-RBAR", 1),
    (types::CONNECTION, "S-CONN", 6),
    (GRID, "A-GRID", 5),
    (types::ANNOTATION, "A-ANNO", 1),
    (types::SHEET, "A-TITLE", 7),
    (types::SHEET_VIEWPORT, "A-TITLE", 7),
];

/// The layer of every other element category.
pub const OTHER_LAYER: &str = "A-OTHER";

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

/// What to publish: one sheet or one plan view.
#[derive(Debug, Clone, Copy)]
pub enum Target {
    /// A sheet, in paper space in millimeters.
    Sheet(ObjectId),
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
}

/// A DXF or DWG publication.
#[derive(Debug, Clone)]
pub struct PublishedDxf {
    /// The file.
    pub bytes: Vec<u8>,
    /// The document revision the drawing was made from.
    pub revision: u64,
    /// The number of the sheet published; empty for a plan view.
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
    owner: Handle,
    /// The chord tolerance of a flattened curve, in the units of the file.
    chord: f64,
    entities: Vec<Entity>,
    layers: BTreeSet<&'static str>,
    kinds: BTreeMap<ObjectId, &'static str>,
    elements: BTreeSet<ObjectId>,
    counts: Counts,
}

/// The layer of an object type.
fn layer_of_type(kind: Option<&str>) -> &'static str {
    kind.and_then(|k| LAYER_TABLE.iter().find(|(t, _, _)| *t == k))
        .map_or(OTHER_LAYER, |(_, layer, _)| layer)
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

/// A gray level in 0..=1 as a color byte.
#[expect(clippy::cast_possible_truncation, reason = "a value in 0..=255")]
fn gray_byte(gray: f32) -> i32 {
    (gray.clamp(0.0, 1.0) * 255.0).round() as i32
}

fn degrees(radians: f64) -> f64 {
    radians.to_degrees().rem_euclid(360.0)
}

impl Sink<'_> {
    fn layer_of(&mut self, source: ObjectId) -> &'static str {
        let snapshot = self.snapshot;
        let layer = *self
            .kinds
            .entry(source)
            .or_insert_with(|| layer_of_type(spatial::type_of(snapshot, source).as_deref()));
        if layer != "A-TITLE" && layer != "A-ANNO" {
            self.elements.insert(source);
        }
        layer
    }

    fn push(&mut self, source: ObjectId, kind: EntityKind, width: f64) -> &mut Entity {
        let layer = self.layer_of(source);
        self.layers.insert(layer);
        let mut entity = Entity::new(kind);
        entity.props.layer = layer.to_owned();
        entity.props.lineweight = Some(lineweight(width));
        entity.props.paper_space = self.paper;
        entity.head.owner = Some(self.owner);
        self.entities.push(entity);
        let last = self.entities.len() - 1;
        &mut self.entities[last]
    }

    fn curve(&mut self, source: ObjectId, curve: &Curve2, width: f64) {
        let z = |p: arc_base::math::Point2| [p.x, p.y, 0.0];
        match curve {
            Curve2::Segment(s) => {
                let kind = EntityKind::Line(Line {
                    start: z(s.start()),
                    end: z(s.end()),
                });
                self.push(source, kind, width);
            }
            Curve2::Circle(c) => {
                let kind = EntityKind::Circle(Circle {
                    center: z(c.center()),
                    radius: c.radius(),
                });
                self.push(source, kind, width);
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
                self.push(source, kind, width);
            }
            Curve2::Polyline(p) => self.polyline(source, p, width),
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
                        self.push(source, kind, width);
                    }
                    Err(_) => self.counts.unbounded += 1,
                }
            }
        }
    }

    fn polyline(&mut self, source: ObjectId, p: &Polyline2, width: f64) {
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
        self.push(source, kind, width);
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
        let gray = gray_byte(pen.color.r);
        let entity = self.push(source, kind, 0.0);
        entity.props.true_color = Some((gray << 16) | (gray << 8) | gray);
    }

    fn item(&mut self, item: &Item) {
        match &item.kind {
            ItemKind::Point { at, pen } => {
                let kind = EntityKind::Point(Point {
                    location: [at.x, at.y, 0.0],
                    ..Point::default()
                });
                self.push(item.source, kind, pen.width);
            }
            ItemKind::Stroke { curve, pieces, pen } => {
                if pen.color.r > 0.05 {
                    self.counts.colored += 1;
                }
                match pieces {
                    None => self.curve(item.source, curve, pen.width),
                    Some(pieces) => {
                        self.counts.dashes += 1;
                        for piece in pieces {
                            match piece {
                                Piece::Curve(c) => self.curve(item.source, c, pen.width),
                                Piece::Point(at) => {
                                    let kind = EntityKind::Point(Point {
                                        location: [at.x, at.y, 0.0],
                                        ..Point::default()
                                    });
                                    self.push(item.source, kind, pen.width);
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
            ItemKind::Image { .. } => self.counts.pictures += 1,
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
        self.push(note.source, kind, 0.0);
    }
}

/// The handles of the structure of a drawing.
struct Handles(u64);

impl Handles {
    fn next(&mut self) -> Handle {
        self.0 += 1;
        Handle(self.0)
    }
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

/// The drawing around `entities`: tables, the two spaces, the layouts and the header.
fn drawing(
    entities: Vec<Entity>,
    layers: &BTreeSet<&'static str>,
    paper: bool,
    extents: Option<([f64; 2], [f64; 2])>,
) -> Drawing {
    let mut h = Handles(0x0F);
    let root = h.next();
    let model = h.next();
    let paper_record = h.next();
    let mut tables = Tables::default();
    let mut appids: Table<AppId> = table(&mut h);
    let owner = owner_of(&appids);
    appids
        .entries
        .push(entry(&mut h, owner, "ACAD", AppId::default()));
    tables.appids = Some(appids);
    let mut vports: Table<VPort> = table(&mut h);
    let owner = owner_of(&vports);
    vports.entries.push(entry(
        &mut h,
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
    let mut styles: Table<TextStyle> = table(&mut h);
    let owner = owner_of(&styles);
    for (name, font) in [("Standard", "txt"), (TEXT_STYLE, FONT_FILE)] {
        styles.entries.push(entry(
            &mut h,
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
    let mut linetypes: Table<Linetype> = table(&mut h);
    let owner = owner_of(&linetypes);
    for name in ["ByBlock", "ByLayer", "Continuous"] {
        linetypes.entries.push(entry(
            &mut h,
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
    let layer_table = layer_table(&mut h, layers);
    tables.layers = Some(layer_table);
    let mut dimstyles: Table<DimStyle> = table(&mut h);
    let owner = owner_of(&dimstyles);
    dimstyles
        .entries
        .push(entry(&mut h, owner, "Standard", DimStyle::default()));
    tables.dimstyles = Some(dimstyles);
    let (records, blocks) = spaces(&mut h, (model, paper_record));
    tables.block_records = Some(records);
    let objects = layout_objects(&mut h, (root, model, paper_record));
    let mut entities = entities;
    for e in &mut entities {
        e.head.owner = Some(if paper { paper_record } else { model });
    }
    let header = header(paper, extents);
    Drawing {
        version: Version::R2018,
        header,
        tables,
        blocks,
        entities,
        objects,
        ..Drawing::default()
    }
}

/// The layer table: layer `0` and the layers in use, each with its color from [`LAYER_TABLE`].
fn layer_table(h: &mut Handles, layers: &BTreeSet<&'static str>) -> Table<Layer> {
    let mut layer_table: Table<Layer> = table(h);
    let owner = owner_of(&layer_table);
    let mut names = BTreeMap::new();
    names.insert("0", 7);
    for name in layers {
        let color = LAYER_TABLE
            .iter()
            .find(|(_, l, _)| l == name)
            .map_or(7, |(_, _, c)| *c);
        names.insert(*name, color);
    }
    for (name, color) in names {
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

/// The block records and the empty blocks of model space and paper space.
fn spaces(
    h: &mut Handles,
    (model, paper_record): (Handle, Handle),
) -> (Table<BlockRecord>, Vec<Block>) {
    let mut records: Table<BlockRecord> = table(h);
    let owner = owner_of(&records);
    let mut blocks = Vec::new();
    for (name, record) in [("*Model_Space", model), ("*Paper_Space", paper_record)] {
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

/// The dictionaries and layouts of the two spaces.
fn layout_objects(
    h: &mut Handles,
    (root, model, paper_record): (Handle, Handle, Handle),
) -> Vec<Object> {
    let layouts = h.next();
    let (model_layout, paper_layout) = (h.next(), h.next());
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
    vec![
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
                entries: vec![owned("Layout1", paper_layout), owned("Model", model_layout)],
                ..Dictionary::default()
            }),
        ),
        object(model_layout, layouts, layout("Model", 0, model)),
        object(paper_layout, layouts, layout("Layout1", 1, paper_record)),
    ]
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

fn publish_as(snapshot: &Snapshot, options: &DxfOptions, format: Format) -> Result<PublishedDxf> {
    let fonts = Fonts::default();
    let cancel = Cancel::new();
    let l = labels(&options.language);
    let mut skipped = 0;
    let mut viewports = 0;
    let (paper, sheets, items, notes, chord) = match options.target {
        Target::Sheet(id) => {
            let object = spatial::get(snapshot, id)
                .filter(|o| spatial::type_of(snapshot, o.id).as_deref() == Some(types::SHEET))
                .ok_or_else(|| Error::new(codes::PUBLISH_SHEET_UNKNOWN))?;
            let sheet = Sheet::from_values(&object.values)
                .ok_or_else(|| Error::new(codes::PUBLISH_FAILED))?;
            viewports = sheet::viewports(snapshot, id).len();
            let built = sheet_stream(snapshot, &fonts, id, &sheet, &l, &cancel, &mut skipped)?;
            (
                true,
                vec![sheet.number],
                built.stream.items,
                built.notes,
                0.01,
            )
        }
        Target::Plan(id) => {
            let unknown = || Error::new(codes::PUBLISH_VIEW_UNKNOWN);
            let view = spatial::get(snapshot, id)
                .filter(|o| is_exportable(snapshot, o.id))
                .ok_or_else(unknown)?;
            let drawn = view_drawing(snapshot, &view, &cancel)
                .filter(|d| d.bounds().is_some())
                .ok_or_else(unknown)?;
            let (mut notes, mut failed) = (Vec::new(), Vec::new());
            let identity = arc_base::math::Transform2::identity();
            let items = view_items(
                snapshot,
                &fonts,
                &l,
                (&view, &drawn),
                (&identity, 1.0),
                (&mut notes, &mut failed),
            )?;
            (false, Vec::new(), items, notes, 0.00001)
        }
    };
    let mut sink = Sink {
        snapshot,
        paper,
        owner: Handle(0),
        chord,
        entities: Vec::new(),
        layers: BTreeSet::new(),
        kinds: BTreeMap::new(),
        elements: BTreeSet::new(),
        counts: Counts::default(),
    };
    for item in &items {
        sink.item(item);
    }
    for note in &notes {
        sink.note(note);
    }
    let extents = extents_of(&sink.entities);
    let (counts, elements, layers, entities) =
        (sink.counts, sink.elements.len(), sink.layers, sink.entities);
    let count = entities.len();
    let built = drawing(entities, &layers, paper, extents);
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
    add_losses(&mut report, (&counts, elements), (viewports, skipped));
    let checksum = blake3::hash(&bytes).to_hex().to_string();
    Ok(PublishedDxf {
        bytes,
        revision: snapshot.revision(),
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
    /// The number of the sheet published; empty for a plan view.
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

fn publish_command(
    ctx: &mut Context<'_>,
    p: PublishDxfParams,
    format: Format,
) -> Result<PublishedDxfResult> {
    ctx.checkpoint()?;
    let target = match (p.sheet, p.view) {
        (Some(reference), None) => sheet::find(ctx.snapshot(), &reference)
            .map(Target::Sheet)
            .ok_or_else(|| Error::new(codes::PUBLISH_SHEET_UNKNOWN))?,
        (None, Some(IdParam(id))) => Target::Plan(id),
        // Neither: the plan view the application shows, as File > Export > DXF has no choice to make.
        (None, None) => ctx
            .setting(archbuilder_commands::annotation::VIEW_SETTING)
            .and_then(|v| v.as_str().and_then(|s| s.parse().ok()))
            .filter(|id| is_exportable(ctx.snapshot(), *id))
            .map(Target::Plan)
            .ok_or_else(|| Error::new(codes::PUBLISH_DXF_TARGET))?,
        (Some(_), Some(_)) => return Err(Error::new(codes::PUBLISH_DXF_TARGET)),
    };
    let path = Path::new(&p.path);
    let file = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_owned();
    let language = crate::publish::sheet_language(ctx, p.language);
    let mut published = publish_as(ctx.snapshot(), &DxfOptions { target, language }, format)?;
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
    Ok(PublishedDxfResult {
        file,
        bytes: u64::try_from(published.bytes.len()).unwrap_or(u64::MAX),
        revision: published.revision,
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
