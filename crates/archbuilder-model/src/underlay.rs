//! An underlay (`archbuilder.underlay`): a drawing file laid under the plans of one storey, or of
//! every storey, to trace or to compare. The record keeps the file's path and the lines, fills
//! and texts read from it, flattened to lines, so the document opens without the file; a reload
//! reads the file again. It is part of no quantity and no export of the model.

use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex};

use arc_base::bitmap::Bitmap;
use arc_base::math::Point2;
use arc_base::{Color, ObjectId, Tolerance};
use arc_doc::{GeometryBytes, Object, Snapshot, Value};
use arc_draft::display::{Primitive, Shape};
use arc_draft::image::{Adjust, ImageSource, Placed};
use arc_geom::{Curve2, Loop2, Polyline2, PolylineVertex, Region, RegionPart};
use arc_view::{ClassStyles, LineStyle, SourceObject, Symbol, ViewResult, VisibilityClass};

use crate::cleanup::{Store, cached};
use crate::spatial;
use crate::transform::Xform;
use crate::types::{self, UNDERLAY, underlay as field};

/// The name and version of the encoding of a stored drawing.
pub const ENCODING: (&str, u32) = ("archbuilder.underlay", 1);
/// The range of the factor on the size the file states.
pub const SCALE_RANGE: (f64, f64) = (1.0e-4, 1.0e4);
/// The longest list of hidden layers, in bytes.
pub const MAX_HIDDEN: u64 = 1 << 16;
/// The most paths of a stored drawing; the reader reports what is beyond them.
pub const MAX_PATHS: usize = 400_000;
/// The most points of a stored drawing.
pub const MAX_POINTS: usize = 4_000_000;
/// The most layers of a stored drawing.
pub const MAX_LAYERS: usize = 4096;

/// Starts the texts of a stored drawing. A picture starts with its width, which is not negative.
const TEXTS: f64 = -1.0;
/// Starts the blocks of a stored drawing.
const BLOCKS: f64 = -2.0;

/// A line or the boundary of a fill, in meters from the origin of the drawing.
#[derive(Debug, Clone, PartialEq)]
pub struct Path {
    /// The position of its layer in [`Drawing::layers`].
    pub layer: u16,
    /// The color in the file.
    pub color: [u8; 3],
    /// The width in hundredths of a millimeter on paper; 0 when the file gives none.
    pub weight: u8,
    /// Whether the area is filled; the path is closed then.
    pub filled: bool,
    /// The points.
    pub points: Vec<[f32; 2]>,
}

/// A picture: a PNG or JPEG file with the size it is laid out in.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// The width and the height in meters.
    pub size: [f64; 2],
    /// The bytes of the file.
    pub file: Vec<u8>,
}

/// A text of the file, which is drawn by some of the paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Text {
    /// The first of its paths and how many there are; they follow each other.
    pub paths: (u32, u32),
    /// What it says.
    pub text: String,
}

/// A block of the file that its name tells to be a piece of furniture, drawn by some of the paths.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// The first of its paths and how many there are; they follow each other.
    pub paths: (u32, u32),
    /// Its turn in radians.
    pub angle: f32,
    /// Its name.
    pub name: String,
}

/// The positions of the paths `(first, many)` names.
#[must_use]
pub fn range((first, many): (u32, u32)) -> Option<std::ops::Range<usize>> {
    let from = usize::try_from(first).ok()?;
    Some(from..from.checked_add(usize::try_from(many).ok()?)?)
}

/// What is read from a drawing file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drawing {
    /// The point of the file, in meters, that is the origin here: a drawing far from the origin of
    /// its file keeps small coordinates.
    pub base: [f64; 2],
    /// The names of the layers.
    pub layers: Vec<String>,
    /// The lines and fills in drawing order.
    pub paths: Vec<Path>,
    /// What the texts among the paths say.
    pub texts: Vec<Text>,
    /// The blocks among the paths that are furniture.
    pub blocks: Vec<Block>,
    /// The picture, whose lower left corner is the origin. Its outline is the only path.
    pub picture: Option<Picture>,
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }

    fn pair(&mut self) -> Option<[f64; 2]> {
        let pair = [
            f64::from_le_bytes(self.take()?),
            f64::from_le_bytes(self.take()?),
        ];
        pair.iter().all(|v| v.is_finite()).then_some(pair)
    }

    fn count(&mut self, max: usize, least: usize) -> Option<usize> {
        let n = usize::try_from(u32::from_le_bytes(self.take()?)).ok()?;
        // What is left bounds the count before anything is reserved.
        (n <= max && n.checked_mul(least)? <= self.0.len()).then_some(n)
    }
}

impl Drawing {
    /// The drawing of `picture`, whose only layer has the name `name`.
    #[must_use]
    pub fn of_picture(picture: Picture, name: String) -> Self {
        #[allow(
            clippy::cast_possible_truncation,
            reason = "the size of a picture on a plan"
        )]
        let [w, h] = picture.size.map(|v| v as f32);
        Self {
            base: [0.0; 2],
            layers: vec![name],
            paths: vec![Path {
                layer: 0,
                color: [128; 3],
                weight: 0,
                filled: false,
                points: vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h], [0.0, 0.0]],
            }],
            texts: Vec::new(),
            blocks: Vec::new(),
            picture: Some(picture),
        }
    }

    /// The bytes a record keeps.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX).to_le_bytes();
        let mut out = Vec::new();
        let (lo, hi) = self.bounds().unwrap_or_default();
        for v in self.base.iter().chain(&lo).chain(&hi) {
            out.extend(v.to_le_bytes());
        }
        out.extend(count(self.layers.len()));
        for name in &self.layers {
            out.extend(count(name.len()));
            out.extend(name.as_bytes());
        }
        out.extend(count(self.paths.len()));
        for p in &self.paths {
            out.extend(p.layer.to_le_bytes());
            out.extend(p.color);
            out.extend([p.weight, u8::from(p.filled)]);
            out.extend(count(p.points.len()));
            for [x, y] in &p.points {
                out.extend(x.to_le_bytes());
                out.extend(y.to_le_bytes());
            }
        }
        if !self.texts.is_empty() {
            out.extend(TEXTS.to_le_bytes());
            out.extend(count(self.texts.len()));
            for text in &self.texts {
                out.extend(text.paths.0.to_le_bytes());
                out.extend(text.paths.1.to_le_bytes());
                out.extend(count(text.text.len()));
                out.extend(text.text.as_bytes());
            }
        }
        if !self.blocks.is_empty() {
            out.extend(BLOCKS.to_le_bytes());
            out.extend(count(self.blocks.len()));
            for block in &self.blocks {
                out.extend(block.paths.0.to_le_bytes());
                out.extend(block.paths.1.to_le_bytes());
                out.extend(block.angle.to_le_bytes());
                out.extend(count(block.name.len()));
                out.extend(block.name.as_bytes());
            }
        }
        if let Some(picture) = &self.picture {
            for v in picture.size {
                out.extend(v.to_le_bytes());
            }
            out.extend(&picture.file);
        }
        out
    }

    /// The drawing `bytes` hold; `None` when they are damaged or beyond a limit.
    #[must_use]
    #[allow(clippy::cognitive_complexity, reason = "one step after the other")]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let mut r = Reader(bytes);
        let mut out = Self {
            base: r.pair()?,
            ..Self::default()
        };
        // The corners, which `bounds` works out again.
        let _corners = (r.pair()?, r.pair()?);
        for _ in 0..r.count(MAX_LAYERS, 4)? {
            let n = r.count(usize::MAX, 1)?;
            let (name, rest) = r.0.split_at_checked(n)?;
            out.layers.push(std::str::from_utf8(name).ok()?.to_owned());
            r.0 = rest;
        }
        let mut total = 0;
        for _ in 0..r.count(MAX_PATHS, 11)? {
            let layer = u16::from_le_bytes(r.take()?);
            let color = r.take()?;
            let [weight, filled] = r.take()?;
            let n = r.count(MAX_POINTS, 8)?;
            total += n;
            if usize::from(layer) >= out.layers.len() || total > MAX_POINTS {
                return None;
            }
            let mut points = Vec::with_capacity(n);
            for _ in 0..n {
                let p = [f32::from_le_bytes(r.take()?), f32::from_le_bytes(r.take()?)];
                if !p.iter().all(|v| v.is_finite()) {
                    return None;
                }
                points.push(p);
            }
            out.paths.push(Path {
                layer,
                color,
                weight,
                filled: filled != 0,
                points,
            });
        }
        if let Some(rest) = r.0.strip_prefix(&TEXTS.to_le_bytes()) {
            r.0 = rest;
            for _ in 0..r.count(MAX_PATHS, 12)? {
                let (first, many) = (u32::from_le_bytes(r.take()?), u32::from_le_bytes(r.take()?));
                let end = usize::try_from(first.checked_add(many)?).ok()?;
                let n = r.count(usize::MAX, 1)?;
                let (text, rest) = r.0.split_at_checked(n)?;
                r.0 = rest;
                if end > out.paths.len() {
                    return None;
                }
                out.texts.push(Text {
                    paths: (first, many),
                    text: std::str::from_utf8(text).ok()?.to_owned(),
                });
            }
        }
        if let Some(rest) = r.0.strip_prefix(&BLOCKS.to_le_bytes()) {
            r.0 = rest;
            for _ in 0..r.count(MAX_PATHS, 16)? {
                let paths = (u32::from_le_bytes(r.take()?), u32::from_le_bytes(r.take()?));
                let angle = f32::from_le_bytes(r.take()?);
                let n = r.count(usize::MAX, 1)?;
                let (name, rest) = r.0.split_at_checked(n)?;
                r.0 = rest;
                if range(paths)?.end > out.paths.len() || !angle.is_finite() {
                    return None;
                }
                out.blocks.push(Block {
                    paths,
                    angle,
                    name: std::str::from_utf8(name).ok()?.to_owned(),
                });
            }
        }
        // The rest is a picture.
        if !r.0.is_empty() {
            let size = r.pair()?;
            if !size.iter().all(|v| *v > 0.0) || r.0.is_empty() {
                return None;
            }
            out.picture = Some(Picture {
                size,
                file: r.0.to_vec(),
            });
        }
        Some(out)
    }

    /// The lowest and highest corner.
    #[must_use]
    pub fn bounds(&self) -> Option<([f64; 2], [f64; 2])> {
        let mut points = self
            .paths
            .iter()
            .flat_map(|p| &p.points)
            .map(|p| p.map(f64::from));
        let first = points.next()?;
        Some(points.fold((first, first), |(lo, hi), p| {
            (
                [lo[0].min(p[0]), lo[1].min(p[1])],
                [hi[0].max(p[0]), hi[1].max(p[1])],
            )
        }))
    }
}

/// Where an underlay lies.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    /// Where the origin of the drawing is, in project coordinates.
    pub at: [f64; 2],
    /// The turn in radians, counterclockwise.
    pub rotation: f64,
    /// The factor on the size the file states.
    pub scale: f64,
}

impl Place {
    /// The place in the record `values`.
    #[must_use]
    pub fn of(values: &[Option<Value>]) -> Self {
        let length = |at| types::meters(values, at).unwrap_or(0.0);
        Self {
            at: [length(field::X), length(field::Y)],
            rotation: match values.get(field::ROTATION) {
                Some(Some(Value::Quantity(q))) => q.value(),
                _ => 0.0,
            },
            scale: match values.get(field::SCALE) {
                Some(Some(Value::F64(v))) if *v > 0.0 => *v,
                _ => 1.0,
            },
        }
    }

    /// The point `p` of the drawing in project coordinates.
    #[must_use]
    pub fn point(&self, p: [f64; 2]) -> [f64; 2] {
        let (s, c) = self.rotation.sin_cos();
        let [x, y] = p.map(|v| v * self.scale);
        [self.at[0] + x * c - y * s, self.at[1] + x * s + y * c]
    }
}

/// The names of the layers the record `values` does not draw.
#[must_use]
pub fn hidden_layers(values: &[Option<Value>]) -> Vec<&str> {
    types::text(values, field::HIDDEN)
        .unwrap_or_default()
        .lines()
        .collect()
}

/// The drawing of the record `values`.
#[must_use]
pub fn drawing(values: &[Option<Value>]) -> Option<Drawing> {
    match values.get(field::DRAWING) {
        Some(Some(Value::Geometry(bytes))) => Drawing::decode(&bytes.0),
        _ => None,
    }
}

/// The value a record keeps of `drawing`.
#[must_use]
pub fn drawing_value(drawing: &Drawing) -> Value {
    Value::Geometry(GeometryBytes(drawing.encode()))
}

/// The four corners of the placed drawing.
#[must_use]
pub fn corners(values: &[Option<Value>]) -> Vec<[f64; 2]> {
    let place = Place::of(values);
    let Some(Some(Value::Geometry(bytes))) = values.get(field::DRAWING) else {
        return Vec::new();
    };
    // Read from the head of the record: the lines of a large drawing take a while.
    let mut head = Reader(&bytes.0);
    head.pair()
        .and_then(|_| head.pair().zip(head.pair()))
        .map_or_else(Vec::new, |(a, b)| {
            [a, [b[0], a[1]], b, [a[0], b[1]]]
                .map(|p| place.point(p))
                .to_vec()
        })
}

/// The record `values` moved in plan by `xf`; `None` for a mirror.
#[must_use]
pub fn moved(values: &[Option<Value>], xf: &Xform) -> Option<Vec<Option<Value>>> {
    if matches!(xf, Xform::Mirror { .. }) {
        return None;
    }
    let place = Place::of(values);
    let to = xf.point(place.at);
    let ahead = xf.point([
        place.at[0] + place.rotation.cos(),
        place.at[1] + place.rotation.sin(),
    ]);
    let mut out = values.to_vec();
    *out.get_mut(field::X)? = Some(types::length(to[0]));
    *out.get_mut(field::Y)? = Some(types::length(to[1]));
    *out.get_mut(field::ROTATION)? = Some(crate::link::angle(
        (ahead[1] - to[1]).atan2(ahead[0] - to[0]),
    ));
    Some(out)
}

/// The underlays the plans of `storey` show.
#[must_use]
pub fn of_storey(snapshot: &Snapshot, storey: ObjectId) -> Vec<Arc<Object>> {
    spatial::objects(snapshot, UNDERLAY)
        .into_iter()
        .filter(|o| match o.values.get(field::STOREY) {
            Some(Some(Value::Reference(s))) => *s == storey,
            _ => true,
        })
        .collect()
}

static SEGMENTS: Store<Vec<[[f64; 2]; 2]>> = Mutex::new(Vec::new());

/// The straight pieces of the shown layers of the underlays of `storey` within `reach` of `at`, at
/// most `max`: what the pointer snaps to. `unseen` (sorted) names what the view does not show.
#[must_use]
pub fn segments_near(
    snapshot: &Snapshot,
    storey: ObjectId,
    unseen: &[ObjectId],
    (at, reach): ([f64; 2], f64),
    max: usize,
) -> Vec<[[f64; 2]; 2]> {
    let mut out = Vec::new();
    for object in of_storey(snapshot, storey) {
        if unseen.binary_search(&object.id).is_ok() {
            continue;
        }
        let left = max - out.len().min(max);
        out.extend(near(&object, at, reach, left));
    }
    out
}

/// At most `max` straight pieces of the shown layers of the underlay `object` whose box is within
/// `reach` of `at`.
#[must_use]
pub fn near(object: &Arc<Object>, at: [f64; 2], reach: f64, max: usize) -> Vec<[[f64; 2]; 2]> {
    let deps = vec![Arc::clone(object)];
    let all = cached(&SEGMENTS, object.id, 0, deps, || segments(object));
    let close = |s: &&[[f64; 2]; 2]| {
        (0..2)
            .all(|i| s[0][i].min(s[1][i]) - reach <= at[i] && at[i] <= s[0][i].max(s[1][i]) + reach)
    };
    all.iter().filter(close).take(max).copied().collect()
}

fn segments(object: &Object) -> Vec<[[f64; 2]; 2]> {
    let place = Place::of(&object.values);
    let mut out = Vec::new();
    for (_, path) in shown(&object.values, &drawing(&object.values).unwrap_or_default()) {
        let points: Vec<[f64; 2]> = path
            .points
            .iter()
            .map(|p| place.point(p.map(f64::from)))
            .collect();
        out.extend(points.windows(2).map(|w| [w[0], w[1]]));
        if let ([first, .., last], true) = (points.as_slice(), path.filled) {
            out.push([*last, *first]);
        }
    }
    out
}

/// The paths of the shown layers of `drawing`, each with its position.
fn shown<'a>(
    values: &[Option<Value>],
    drawing: &'a Drawing,
) -> impl Iterator<Item = (u32, &'a Path)> + use<'a> {
    let hidden = hidden_layers(values);
    let shown: Vec<bool> = drawing
        .layers
        .iter()
        .map(|name| !hidden.contains(&name.as_str()))
        .collect();
    (0_u32..)
        .zip(&drawing.paths)
        .filter(move |(_, p)| shown.get(usize::from(p.layer)) == Some(&true))
}

/// The color of the file halfway to a middle gray: readable on a dark screen and on paper, and
/// weaker than the model.
fn faint([r, g, b]: [u8; 3]) -> Color {
    // Black and white both mean "the other color than the background".
    if r.abs_diff(g).max(g.abs_diff(b)).max(r.abs_diff(b)) < 24 {
        return Color::from_srgb8([128, 128, 128, 255]);
    }
    let mix = |v: u8| v.midpoint(128);
    Color::from_srgb8([mix(r), mix(g), mix(b), 255])
}

/// What a plan draws of the underlay `object`: one symbol for each path of a shown layer, whose
/// key is the position of the path.
pub(crate) fn source(object: &Object) -> Option<SourceObject> {
    let drawing = drawing(&object.values)?;
    let place = Place::of(&object.values);
    let mut out = SourceObject::new("underlay", ClassStyles::default());
    // A view draws neighbors of one style in one go and refuses thousands of changes of style.
    let mut paths: Vec<_> = shown(&object.values, &drawing).collect();
    paths.sort_by_key(|(_, p)| (!p.filled, p.color, p.weight));
    for (key, path) in paths {
        let vertices = path
            .points
            .iter()
            .map(|p| {
                let [x, y] = place.point(p.map(f64::from));
                PolylineVertex::new(Point2::new(x, y), 0.0)
            })
            .collect();
        let Ok(line) = Polyline2::new(vertices, path.filled) else {
            continue;
        };
        let weight = if path.weight == 0 { 13 } else { path.weight };
        let style =
            LineStyle::solid(faint(path.color)).with_lineweight(Some(f64::from(weight) / 100.0));
        out.symbols.push(
            Symbol::new(Curve2::Polyline(line), VisibilityClass::Visible, key)
                .with_style(Some(style)),
        );
    }
    Some(out)
}

/// The most pixels of a picture.
pub const MAX_PIXELS: u64 = 100_000_000;

/// The pixels of the PNG or JPEG file `file`; `None` when it is neither, damaged or too large.
#[must_use]
pub fn pixels(file: &[u8]) -> Option<Bitmap> {
    let reader = image::ImageReader::new(std::io::Cursor::new(file))
        .with_guessed_format()
        .ok()?;
    // The head alone tells the size, before the pixels are read.
    let (width, height) = reader.into_dimensions().ok()?;
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return None;
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(file))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MAX_PIXELS * 8);
    reader.limits(limits);
    let rgba = reader.decode().ok()?.into_rgba8();
    Bitmap::new(rgba.width(), rgba.height(), rgba.into_raw())
}

static PIXELS: Store<Option<Arc<Bitmap>>> = Mutex::new(Vec::new());

/// The least part of a picture that is bright, in percent, for it to count as a drawing on paper.
const PAPER: usize = 50;
/// The darkest a color of white paper is, of 255.
const PAPER_WHITE: u8 = 200;

/// A drawing on paper as its lines alone: the paper becomes transparent and black a middle gray, so
/// that lines of any theme stay readable over it. A photograph stays as it is.
fn ink(picture: Bitmap) -> Bitmap {
    let over_white = |c: u8, a: u8| {
        let (c, a) = (u32::from(c), u32::from(a));
        u8::try_from((c * a + 255 * (255 - a)) / 255).unwrap_or(u8::MAX)
    };
    let (width, height) = (picture.width(), picture.height());
    let mut rgba = picture.rgba().to_vec();
    let mut bright = 0_usize;
    for pixel in rgba.chunks_exact_mut(4) {
        if let [r, g, b, a] = pixel {
            [*r, *g, *b] = [*r, *g, *b].map(|c| over_white(c, *a));
            bright += usize::from((*r).min(*g).min(*b) >= PAPER_WHITE);
        }
    }
    if bright * 100 < rgba.len() / 4 * PAPER {
        return picture;
    }
    for pixel in rgba.chunks_exact_mut(4) {
        if let [r, g, b, a] = pixel {
            let least = (*r).min(*g).min(*b);
            let strength = 255 - (u32::from(least) * 255 / u32::from(PAPER_WHITE)).min(255);
            // What is left of the color once the white is taken out, lifted to a middle gray.
            let own = u32::from(255 - least).max(1);
            [*r, *g, *b] = [*r, *g, *b]
                .map(|c| u8::try_from(128 + u32::from(c - least) * 127 / own).unwrap_or(u8::MAX));
            *a = u8::try_from(strength).unwrap_or(u8::MAX);
        }
    }
    Bitmap::new(width, height, rgba).unwrap_or(picture)
}

/// The pixels of the picture of an imported file on a sheet, `None` for a CAD drawing.
#[must_use]
pub fn item_pixels(object: &Arc<Object>) -> Option<Arc<Bitmap>> {
    let deps = vec![Arc::clone(object)];
    let kept = cached(&PIXELS, object.id, 2, deps, || {
        let picture = item_drawing(&object.values)?.picture?;
        pixels(&picture.file).map(Arc::new)
    });
    kept.as_ref().clone()
}

/// The drawing of the sheet item record `values`.
#[must_use]
pub fn item_drawing(values: &[Option<Value>]) -> Option<Drawing> {
    match values.get(types::sheet_item::DRAWING) {
        Some(Some(Value::Geometry(bytes))) => Drawing::decode(&bytes.0),
        _ => None,
    }
}

/// The pictures of the underlays of a snapshot, by the identifiers of their records.
#[derive(Debug)]
pub struct Pictures {
    /// The project.
    pub snapshot: Snapshot,
    /// Whether a drawing on white paper gives its lines alone, for a view that is not white.
    pub lines_only: bool,
}

impl ImageSource for Pictures {
    fn image(&self, path: &str) -> Option<Arc<Bitmap>> {
        let object = spatial::get(&self.snapshot, path.parse().ok()?)?;
        let deps = vec![Arc::clone(&object)];
        let kept = cached(&PIXELS, object.id, u64::from(self.lines_only), deps, || {
            let picture = pixels(&drawing(&object.values)?.picture?.file)?;
            Some(Arc::new(if self.lines_only {
                ink(picture)
            } else {
                picture
            }))
        });
        kept.as_ref().clone()
    }
}

/// The pictures in `result`, which are drawn before its lines. They follow what has a back-link:
/// a click on a picture goes to what is drawn over it.
#[must_use]
pub fn laid_pictures(result: &ViewResult) -> &[Primitive] {
    let linked = result.links.len();
    result.list.primitives.get(linked..).unwrap_or_default()
}

/// Adds the pictures of the underlays `shown` to `result`, cut to `crop`.
pub(crate) fn pictures(
    snapshot: &Snapshot,
    shown: impl Iterator<Item = ObjectId>,
    crop: Option<&Region>,
    result: &mut ViewResult,
) {
    for object in shown.filter_map(|id| spatial::get(snapshot, id)) {
        let Some(drawing) = drawing(&object.values) else {
            continue;
        };
        let Some(picture) = &drawing.picture else {
            continue;
        };
        if self::shown(&object.values, &drawing).next().is_none() {
            continue;
        }
        let place = Place::of(&object.values);
        let [w, h] = picture.size;
        let at = |p| {
            let [x, y] = place.point(p);
            Point2::new(x, y)
        };
        let corners = [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]].map(at);
        let line = |mut points: Vec<Point2>| {
            let first = points.first().copied();
            points.dedup();
            points.pop_if(|last| Some(*last) == first);
            let vertices = points.into_iter().map(|p| PolylineVertex::new(p, 0.0));
            Polyline2::new(vertices.collect(), true).ok()
        };
        let Some(whole) = line(corners.to_vec()) else {
            continue;
        };
        let boundaries: Vec<Polyline2> = match crop {
            None => vec![whole],
            Some(crop) => Loop2::new(vec![Curve2::Polyline(whole)], &Tolerance::DEFAULT)
                .and_then(|outer| Region::new(vec![RegionPart::new(outer, Vec::new())]))
                .and_then(|r| {
                    arc_geom::boolean(
                        &r,
                        crop,
                        arc_geom::BooleanOp::Intersection,
                        &Tolerance::DEFAULT,
                        &arc_base::Limits::DEFAULT,
                    )
                })
                .ok()
                .flatten()
                .iter()
                .flat_map(Region::parts)
                .filter_map(|part| {
                    line(
                        part.outer()
                            .curves()
                            .iter()
                            .flat_map(crate::plan::flatten)
                            .map(|[x, y]| Point2::new(x, y))
                            .collect(),
                    )
                })
                .collect(),
        };
        for boundary in boundaries {
            let placed = Placed {
                path: object.id.to_string(),
                boundary,
                position: corners[0],
                width: corners[1] - corners[0],
                height: corners[3] - corners[0],
                adjust: Adjust {
                    fade: PICTURE_FADE,
                    ..Adjust::default()
                },
            };
            result.list.primitives.push(crate::annotation::primitive(
                object.id,
                Shape::Image(placed),
                0,
                Color::WHITE,
                0.0,
            ));
        }
    }
}

/// How much weaker than its file a picture is drawn, in percent.
const PICTURE_FADE: u8 = 40;

/// The most outlines drawn as one fill: a view refuses a drawing of thousands of separate fills,
/// and an outline that cannot be filled takes those it is drawn with along.
const FILLS_TOGETHER: usize = 128;

/// Turns the outlines of the filled paths in `result` into fills, neighbors of one color into one.
/// An outline that the crop of the view cut open stays an outline.
pub(crate) fn fill(snapshot: &Snapshot, result: &mut ViewResult) {
    let mut filled: BTreeMap<ObjectId, HashSet<u32>> = BTreeMap::new();
    let primitives = std::mem::take(&mut result.list.primitives);
    let links = std::mem::take(&mut result.links);
    let mut parts: Vec<RegionPart> = Vec::new();
    for (mut primitive, link) in primitives.into_iter().zip(links) {
        let keys = filled.entry(link.source).or_insert_with(|| {
            spatial::get(snapshot, link.source)
                .and_then(|o| drawing(&o.values))
                .map(|d| {
                    (0_u32..)
                        .zip(&d.paths)
                        .filter_map(|(key, path)| path.filled.then_some(key))
                        .collect()
                })
                .unwrap_or_default()
        });
        let outline = match &primitive.shape {
            Shape::Stroke {
                curve: curve @ Curve2::Polyline(line),
                ..
            } if line.is_closed() && keys.contains(&link.sub_key) => {
                Loop2::new(vec![curve.clone()], &Tolerance::DEFAULT).ok()
            }
            _ => None,
        };
        if let Some(outer) = outline {
            let part = RegionPart::new(outer, Vec::new());
            let joins = parts.len() < FILLS_TOGETHER
                && result.list.primitives.last().is_some_and(|last| {
                    matches!(last.shape, Shape::Region(_))
                        && last.source == primitive.source
                        && last.color == primitive.color
                });
            if !joins {
                parts.clear();
            }
            parts.push(part);
            if let Ok(region) = Region::new(parts.clone()) {
                primitive.shape = Shape::Region(region);
                if joins {
                    result.list.primitives.pop();
                    result.links.pop();
                }
            }
        }
        result.list.primitives.push(primitive);
        result.links.push(link);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;

    #[test]
    fn paper_becomes_transparent_and_a_photograph_stays() {
        let of = |pixels: &[[u8; 4]]| Bitmap::new(4, 1, pixels.concat()).unwrap();
        let (white, black, clear) = ([255; 4], [0, 0, 0, 255], [0; 4]);
        let scan = ink(of(&[white, clear, black, [240, 240, 235, 255]]));
        let alpha = |at: usize| scan.rgba()[at * 4 + 3];
        assert_eq!([alpha(0), alpha(1), alpha(2), alpha(3)], [0, 0, 255, 0]);
        assert_eq!(scan.rgba()[8..11], [128; 3]);
        let photo = of(&[white, black, [90, 120, 60, 255], black]);
        assert_eq!(ink(photo.clone()).rgba(), photo.rgba());
    }

    fn sample() -> Drawing {
        Drawing {
            base: [500_000.0, 0.0],
            layers: vec!["WALLS".into(), "Möbel".into()],
            paths: vec![
                Path {
                    layer: 0,
                    color: [255, 0, 0],
                    weight: 50,
                    filled: false,
                    points: vec![[0.0, 0.0], [4.0, 0.0], [4.0, 3.0]],
                },
                Path {
                    layer: 1,
                    color: [0, 0, 255],
                    weight: 0,
                    filled: true,
                    points: vec![[1.0, 1.0], [2.0, 1.0], [2.0, 2.0]],
                },
            ],
            texts: vec![Text {
                paths: (1, 1),
                text: "Çocuk odası".into(),
            }],
            blocks: vec![Block {
                paths: (0, 1),
                angle: 0.5,
                name: "YATAK".into(),
            }],
            picture: None,
        }
    }

    #[test]
    fn a_drawing_reads_back_and_damaged_bytes_are_refused() {
        let drawing = sample();
        let bytes = drawing.encode();
        assert_eq!(Drawing::decode(&bytes), Some(drawing.clone()));
        let mut beyond = drawing.clone();
        beyond.texts[0].paths.1 = 2;
        assert_eq!(Drawing::decode(&beyond.encode()), None);
        assert_eq!(drawing.bounds(), Some(([0.0, 0.0], [4.0, 3.0])));
        let without = Drawing {
            texts: Vec::new(),
            blocks: Vec::new(),
            ..drawing.clone()
        };
        let whole = without.encode();
        assert_eq!(Drawing::decode(&whole), Some(without));
        // Each part that can be missing starts where the one before it ends.
        let mut plain = drawing.clone();
        plain.blocks.clear();
        let ends = [whole.len(), plain.encode().len()];
        for cut in (0..bytes.len()).filter(|c| !ends.contains(c)) {
            assert_eq!(Drawing::decode(&bytes[..cut]), None, "{cut}");
        }
        let mut huge = bytes.clone();
        huge[48..52].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(Drawing::decode(&huge), None);
        let mut layer = drawing;
        layer.paths[0].layer = 2;
        assert_eq!(Drawing::decode(&layer.encode()), None);
    }

    #[test]
    fn a_place_scales_turns_and_moves() {
        let place = Place {
            at: [10.0, 20.0],
            rotation: std::f64::consts::FRAC_PI_2,
            scale: 2.0,
        };
        let [x, y] = place.point([1.0, 0.0]);
        assert!((x - 10.0).abs() < 1e-12 && (y - 22.0).abs() < 1e-12);
    }
}
