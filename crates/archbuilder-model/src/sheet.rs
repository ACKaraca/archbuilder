//! Sheets, viewports and publications (AB-SHEET-001, -002, -005, -010).
//!
//! A **sheet** is a sheet of paper in millimeters with a number and a name, owned by the project.
//! A **viewport** places one plan, section or elevation view on a sheet: its position is the center
//! of the drawn extent on the sheet in millimeters, and the drawing is at the view's own scale
//! ([`crate::drawing`]). A model view appears in at most one viewport of the document. The detail
//! number of a viewport is its rank among the viewports of its sheet in the order they were
//! placed, so numbers are unique, run from 1 without gaps and are derived, never stored. A
//! **publication** records the document revision a publication froze, with the sheets and the
//! file written. Everything a sheet draws is derived at publication from that revision.

use std::sync::Arc;

use arc_base::{Error, ObjectId};
use arc_doc::{Object, Snapshot, Value};

use crate::error::codes;
use crate::spatial;
use crate::types::{
    self, MAX_SHEETS, PLAN_VIEW, PUBLICATION, SHEET, SHEET_ITEM, SHEET_SIZE_RANGE, SHEET_VIEWPORT,
    publication, sheet, sheet_item, sheet_viewport,
};

/// An ISO 216 A paper size: its name and its width and height in millimeters, landscape.
pub const PAPERS: [(&str, f64, f64); 5] = [
    ("A0", 1189.0, 841.0),
    ("A1", 841.0, 594.0),
    ("A2", 594.0, 420.0),
    ("A3", 420.0, 297.0),
    ("A4", 297.0, 210.0),
];

/// The name of a sheet that is not an ISO size.
pub const CUSTOM: &str = "Custom";

/// The width and height of the ISO paper `name` (`A1`, in any case), landscape, in millimeters.
#[must_use]
pub fn paper(name: &str) -> Option<(f64, f64)> {
    PAPERS
        .iter()
        .find(|(n, ..)| n.eq_ignore_ascii_case(name.trim()))
        .map(|(_, w, h)| (*w, *h))
}

/// Whether `width` and `height` are a sheet size the document accepts.
#[must_use]
pub fn size_is_valid(width: f64, height: f64) -> bool {
    let (lo, hi) = SHEET_SIZE_RANGE;
    [width, height]
        .iter()
        .all(|v| v.is_finite() && (lo..=hi).contains(v))
}

/// The name of the paper of `width` by `height` (either way up): the ISO name, else [`CUSTOM`].
#[must_use]
pub fn paper_name(width: f64, height: f64) -> &'static str {
    let (long, short) = (width.max(height), width.min(height));
    PAPERS
        .iter()
        .find(|(_, w, h)| (w - long).abs() < 0.5 && (h - short).abs() < 0.5)
        .map_or(CUSTOM, |(n, ..)| n)
}

/// The authored settings of a sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    /// The number.
    pub number: String,
    /// The name.
    pub name: String,
    /// The name of the paper size.
    pub paper: String,
    /// The width in millimeters.
    pub width: f64,
    /// The height in millimeters.
    pub height: f64,
    /// The date, `YYYY-MM-DD`, or empty.
    pub date: String,
}

fn real(values: &[Option<Value>], at: usize) -> Option<f64> {
    match values.get(at) {
        Some(Some(Value::F64(v))) if v.is_finite() => Some(*v),
        _ => None,
    }
}

fn owned_text(values: &[Option<Value>], at: usize) -> String {
    types::text(values, at).unwrap_or_default().to_owned()
}

impl Sheet {
    /// A landscape sheet of the ISO paper `paper`, `None` for a name that is not an A size.
    #[must_use]
    pub fn iso(number: &str, name: &str, paper: &str) -> Option<Self> {
        let (width, height) = self::paper(paper)?;
        Some(Self::sized(number, name, width, height))
    }

    /// A sheet of `width` by `height` millimeters.
    #[must_use]
    pub fn sized(number: &str, name: &str, width: f64, height: f64) -> Self {
        Self {
            number: number.to_owned(),
            name: name.to_owned(),
            paper: paper_name(width, height).to_owned(),
            width,
            height,
            date: String::new(),
        }
    }

    /// The settings of a sheet record; `None` when its size cannot be read.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        Some(Self {
            number: owned_text(values, sheet::NUMBER),
            name: owned_text(values, sheet::NAME),
            paper: owned_text(values, sheet::PAPER),
            width: real(values, sheet::WIDTH)?,
            height: real(values, sheet::HEIGHT)?,
            date: owned_text(values, sheet::DATE),
        })
    }

    /// The values of a sheet record.
    #[must_use]
    pub fn values(&self) -> Vec<Option<Value>> {
        let text = |s: &str| (!s.is_empty()).then(|| Value::String(s.to_owned()));
        vec![
            Some(Value::String(self.number.clone())),
            text(&self.name),
            text(&self.paper),
            Some(Value::F64(self.width)),
            Some(Value::F64(self.height)),
            text(&self.date),
        ]
    }

    /// What lists show for the sheet: its number and its name.
    #[must_use]
    pub fn label(&self) -> String {
        if self.name.is_empty() {
            self.number.clone()
        } else {
            format!("{} {}", self.number, self.name)
        }
    }
}

/// The turns of a drawing on its sheet, in radians: half a turn to either side.
pub const ROTATION_RANGE: (f64, f64) = (-std::f64::consts::PI, std::f64::consts::PI);

/// The authored settings of a viewport.
#[derive(Debug, Clone, PartialEq)]
pub struct Viewport {
    /// The view shown.
    pub view: ObjectId,
    /// The x of the center of the drawn extent on the sheet, in millimeters.
    pub x: f64,
    /// The y of the center of the drawn extent on the sheet, in millimeters.
    pub y: f64,
    /// The title; empty takes the view's name.
    pub title: String,
    /// The order of placing on the sheet.
    pub order: i64,
    /// How far the drawing is turned on the sheet, counterclockwise, in radians.
    pub rotation: f64,
    /// Whether a 3D view has its colors under its lines.
    pub colored: bool,
}

impl Viewport {
    /// How far the drawing is turned on the paper, counterclockwise, in radians: by the viewport
    /// itself, and for a plan oriented to true north so that true north is up before that.
    #[must_use]
    pub fn turn(&self, snapshot: &Snapshot) -> f64 {
        self.rotation + crate::coordinates::plan_rotation(snapshot, self.view)
    }

    /// The settings of a viewport record.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        let view = match values.get(sheet_viewport::VIEW) {
            Some(Some(Value::Reference(id))) => *id,
            _ => return None,
        };
        Some(Self {
            view,
            x: real(values, sheet_viewport::X)?,
            y: real(values, sheet_viewport::Y)?,
            title: owned_text(values, sheet_viewport::TITLE),
            order: match values.get(sheet_viewport::ORDER) {
                Some(Some(Value::I64(n))) => *n,
                _ => 0,
            },
            rotation: match values.get(sheet_viewport::ROTATION) {
                Some(Some(Value::Quantity(q))) if q.value().is_finite() => q.value(),
                _ => 0.0,
            },
            colored: matches!(
                values.get(sheet_viewport::COLORED),
                Some(Some(Value::Bool(true)))
            ),
        })
    }

    /// The values of a viewport record.
    #[must_use]
    pub fn values(&self) -> Vec<Option<Value>> {
        vec![
            Some(Value::Reference(self.view)),
            Some(Value::F64(self.x)),
            Some(Value::F64(self.y)),
            (!self.title.is_empty()).then(|| Value::String(self.title.clone())),
            Some(Value::I64(self.order)),
            (self.rotation != 0.0).then(|| types::angle(self.rotation)),
            self.colored.then_some(Value::Bool(true)),
        ]
    }
}

/// A viewport of a sheet with its record and its detail number.
#[derive(Debug, Clone)]
pub struct Placed {
    /// The viewport record.
    pub object: Arc<Object>,
    /// Its settings.
    pub viewport: Viewport,
    /// The detail number on its sheet, from 1.
    pub detail: usize,
}

/// The sheet set named `name`, and the sheets it still has, in its order.
#[must_use]
pub fn set_of(snapshot: &Snapshot, name: &str) -> Option<(ObjectId, Vec<ObjectId>)> {
    let set = spatial::objects(snapshot, crate::types::SHEET_SET)
        .into_iter()
        .find(|o| {
            crate::types::text(&o.values, 0).is_some_and(|n| crate::names::same(n, name.trim()))
        })?;
    let members = match set.values.get(1) {
        Some(Some(Value::List(items))) => items
            .iter()
            .filter_map(|item| match item {
                Value::Record(fields) => match fields.first() {
                    Some(Some(Value::Reference(id))) => Some(*id),
                    _ => None,
                },
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    Some((set.id, members))
}

/// Every sheet of the document in number order (by the folded number, then by identifier).
#[must_use]
pub fn sheets(snapshot: &Snapshot) -> Vec<Arc<Object>> {
    let mut found = spatial::objects(snapshot, SHEET);
    found.truncate(MAX_SHEETS);
    found.sort_by(|a, b| {
        crate::names::fold(types::text(&a.values, sheet::NUMBER).unwrap_or_default())
            .cmp(&crate::names::fold(
                types::text(&b.values, sheet::NUMBER).unwrap_or_default(),
            ))
            .then(a.id.cmp(&b.id))
    });
    found
}

/// The sheet a command parameter names: an identifier, else a number or a name compared by the
/// folded form (the number first, as it is what a person types).
#[must_use]
pub fn find(snapshot: &Snapshot, reference: &str) -> Option<ObjectId> {
    let all = sheets(snapshot);
    if let Ok(id) = reference.trim().parse::<ObjectId>() {
        return all.iter().find(|o| o.id == id).map(|o| o.id);
    }
    let by = |at| {
        all.iter()
            .find(|o| types::text(&o.values, at).is_some_and(|t| crate::names::same(t, reference)))
    };
    by(sheet::NUMBER).or_else(|| by(sheet::NAME)).map(|o| o.id)
}

/// The viewports of `sheet` in the order they were placed, with their detail numbers.
#[must_use]
pub fn viewports(snapshot: &Snapshot, sheet: ObjectId) -> Vec<Placed> {
    let mut found: Vec<(Arc<Object>, Viewport)> =
        spatial::children(snapshot, SHEET_VIEWPORT, sheet)
            .into_iter()
            .filter_map(|o| Viewport::from_values(&o.values).map(|v| (o, v)))
            .collect();
    found.sort_by(|a, b| a.1.order.cmp(&b.1.order).then(a.0.id.cmp(&b.0.id)));
    found
        .into_iter()
        .enumerate()
        .map(|(i, (object, viewport))| Placed {
            object,
            viewport,
            detail: i + 1,
        })
        .collect()
}

/// The viewport that shows `view`, anywhere in the document.
#[must_use]
pub fn viewport_of_view(snapshot: &Snapshot, view: ObjectId) -> Option<Arc<Object>> {
    spatial::objects(snapshot, SHEET_VIEWPORT)
        .into_iter()
        .find(|o| matches!(o.values.get(sheet_viewport::VIEW), Some(Some(Value::Reference(v))) if *v == view))
}

/// The next order number for a viewport placed on `sheet`.
#[must_use]
pub fn next_order(snapshot: &Snapshot, sheet: ObjectId) -> i64 {
    viewports(snapshot, sheet)
        .iter()
        .map(|p| p.viewport.order)
        .max()
        .map_or(1, |o| o.saturating_add(1))
}

/// What a sheet item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    /// A schedule drawn as a table.
    Schedule,
    /// An arrow that points to true north.
    NorthArrow,
    /// A graphic scale that measures true length at the scale of a viewport.
    ScaleBar,
    /// The single-line diagram of the panels and their circuits.
    SingleLine,
    /// The riser diagram of the services ([`crate::riser`]).
    Risers,
    /// The isometric of a system ([`crate::isometric`]).
    Isometric,
    /// The keynotes the views on the sheet show, with their texts.
    Keynotes,
    /// The symbols and systems of the service plans on the sheet.
    Legend,
    /// The development ratios and the areas of the project.
    Figures,
    /// The setting out of the columns by storey.
    Columns,
    /// The long section and the cross sections of a road.
    Road,
    /// The long sections of the drains in the ground ([`crate::drain_section`]).
    Drains,
    /// The sets of door hardware with their totals ([`crate::hardware`]).
    Hardware,
    /// The bar chart of the construction programme ([`crate::programme`]).
    Programme,
    /// The certificate of the last interim payment ([`crate::payment`]).
    Payment,
    /// A picture, a page of a PDF file or a CAD drawing read from a file.
    File,
}

impl ItemKind {
    /// The stored name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Schedule => "schedule",
            Self::NorthArrow => "north_arrow",
            Self::ScaleBar => "scale_bar",
            Self::SingleLine => "single_line",
            Self::Risers => "risers",
            Self::Isometric => "isometric",
            Self::Keynotes => "keynotes",
            Self::Legend => "legend",
            Self::Figures => "figures",
            Self::Columns => "columns",
            Self::Road => "road",
            Self::Drains => "drains",
            Self::Hardware => "hardware",
            Self::Payment => "payment",
            Self::Programme => "programme",
            Self::File => "file",
        }
    }

    /// The kind stored as `name`.
    #[must_use]
    pub fn of_name(name: &str) -> Option<Self> {
        [
            Self::Schedule,
            Self::NorthArrow,
            Self::ScaleBar,
            Self::SingleLine,
            Self::Risers,
            Self::Isometric,
            Self::Keynotes,
            Self::Legend,
            Self::Figures,
            Self::Columns,
            Self::Road,
            Self::Drains,
            Self::Hardware,
            Self::Payment,
            Self::Programme,
            Self::File,
        ]
        .into_iter()
        .find(|k| k.name() == name)
    }
}

/// The authored settings of a sheet item (a schedule, a north arrow, a scale bar or a legend).
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// What it is.
    pub kind: ItemKind,
    /// The x on the sheet, in millimeters: the left of a schedule, legend or list, else the center of
    /// the symbol.
    pub x: f64,
    /// The y on the sheet, in millimeters: the top of a schedule, legend or list, else the center of
    /// the symbol.
    pub y: f64,
    /// The schedule, the road or the system shown.
    pub schedule: Option<ObjectId>,
    /// The viewport whose scale a scale bar measures; for a legend and for keynotes, any viewport of the sheet.
    pub viewport: Option<ObjectId>,
    /// A schedule's tallest column, a north arrow's height and the width of a list of keynotes in millimeters; a scale bar's
    /// length in meters of the model (0: a round length that fits).
    pub size: f64,
    /// The order of placing on the sheet; an imported file at 0 or below lies under the views.
    pub order: i64,
    /// The shape of an imported file (kind [`ItemKind::File`]).
    pub file: Option<FileShape>,
}

/// How an imported file lies on its sheet. Its `size` is the width of the whole content in
/// millimeters and `x`, `y` are the middle of the whole content, so cutting leaves it in place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FileShape {
    /// The height of the content per unit of width.
    pub aspect: f64,
    /// How far it is turned, counterclockwise, in radians.
    pub rotation: f64,
    /// The shares cut off at the left, bottom, right and top.
    pub crop: [f64; 4],
}

/// The width of an imported file that states none, in millimeters.
pub const DEFAULT_FILE_WIDTH: f64 = 100.0;
/// The least share of the width or height a cut leaves.
pub const LEAST_SHOWN: f64 = 0.02;

/// The tallest column of a schedule when none is given, in millimeters.
pub const DEFAULT_COLUMN_HEIGHT: f64 = 200.0;
/// The height of a north arrow when none is given, in millimeters.
pub const DEFAULT_ARROW_HEIGHT: f64 = 25.0;

fn reference(values: &[Option<Value>], at: usize) -> Option<ObjectId> {
    match values.get(at) {
        Some(Some(Value::Reference(id))) => Some(*id),
        _ => None,
    }
}

impl Item {
    /// The settings of a sheet item record.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        Some(Self {
            kind: ItemKind::of_name(&owned_text(values, sheet_item::KIND))?,
            x: real(values, sheet_item::X)?,
            y: real(values, sheet_item::Y)?,
            schedule: reference(values, sheet_item::SCHEDULE),
            viewport: reference(values, sheet_item::VIEWPORT),
            size: real(values, sheet_item::SIZE).unwrap_or(0.0),
            order: match values.get(sheet_item::ORDER) {
                Some(Some(Value::I64(n))) => *n,
                _ => 0,
            },
            file: FileShape::from_values(values),
        })
    }

    /// The sheet point (millimeters) of the share `(u, v)` of the width and height of an imported
    /// file, from its own lower left corner.
    #[must_use]
    pub fn point_of(&self, [u, v]: [f64; 2]) -> [f64; 2] {
        let Some(f) = self.file else {
            return [self.x, self.y];
        };
        let w = self.width_mm();
        let (dx, dy) = ((u - 0.5) * w, (v - 0.5) * w * f.aspect);
        let (s, c) = f.rotation.sin_cos();
        [self.x + dx * c - dy * s, self.y + dx * s + dy * c]
    }

    /// The share of width and height under the sheet point `p`: the inverse of [`Item::point_of`].
    #[must_use]
    pub fn share_at(&self, p: [f64; 2]) -> [f64; 2] {
        let Some(f) = self.file else {
            return [0.5; 2];
        };
        let w = self.width_mm();
        let (dx, dy) = (p[0] - self.x, p[1] - self.y);
        let (s, c) = f.rotation.sin_cos();
        [
            (dx * c + dy * s) / w + 0.5,
            (-dx * s + dy * c) / (w * f.aspect) + 0.5,
        ]
    }

    /// The width of the whole content of an imported file, in millimeters.
    #[must_use]
    pub fn width_mm(&self) -> f64 {
        if self.size > 0.0 {
            self.size
        } else {
            DEFAULT_FILE_WIDTH
        }
    }

    /// The corners of the part of an imported file that shows, counterclockwise from its own
    /// lower left, in millimeters.
    #[must_use]
    pub fn corners(&self) -> Option<[[f64; 2]; 4]> {
        let [l, b, r, t] = self.file?.crop;
        Some([[l, b], [1.0 - r, b], [1.0 - r, 1.0 - t], [l, 1.0 - t]].map(|s| self.point_of(s)))
    }

    /// The values of a sheet item record, without those of an imported file.
    #[must_use]
    pub fn values(&self) -> Vec<Option<Value>> {
        vec![
            Some(Value::String(self.kind.name().to_owned())),
            Some(Value::F64(self.x)),
            Some(Value::F64(self.y)),
            self.schedule.map(Value::Reference),
            self.viewport.map(Value::Reference),
            (self.size > 0.0).then_some(Value::F64(self.size)),
            Some(Value::I64(self.order)),
        ]
    }
}

impl FileShape {
    fn from_values(values: &[Option<Value>]) -> Option<Self> {
        let Some(Some(Value::Geometry(bytes))) = values.get(sheet_item::DRAWING) else {
            return None;
        };
        // The corners stand at the head of the stored drawing: see `underlay::Drawing::encode`.
        let at = |i: usize| {
            let part = bytes.0.get(i * 8..)?.first_chunk::<8>()?;
            Some(f64::from_le_bytes(*part)).filter(|v| v.is_finite())
        };
        let (wide, high) = (at(4)? - at(2)?, at(5)? - at(3)?);
        let aspect = if wide > 0.0 && high > 0.0 {
            high / wide
        } else {
            1.0
        };
        let rotation = match values.get(sheet_item::ROTATION) {
            Some(Some(Value::Quantity(q))) if q.value().is_finite() => q.value(),
            _ => 0.0,
        };
        let crop = std::array::from_fn(|i| {
            real(values, sheet_item::CROP + i).map_or(0.0, |v| v.clamp(0.0, 1.0 - LEAST_SHOWN))
        });
        Some(Self {
            aspect,
            rotation,
            crop,
        })
    }
}

/// The items of `sheet` in the order they were placed.
#[must_use]
pub fn items(snapshot: &Snapshot, sheet: ObjectId) -> Vec<(Arc<Object>, Item)> {
    let mut found: Vec<(Arc<Object>, Item)> = spatial::children(snapshot, SHEET_ITEM, sheet)
        .into_iter()
        .filter_map(|o| Item::from_values(&o.values).map(|v| (o, v)))
        .collect();
    found.sort_by(|a, b| a.1.order.cmp(&b.1.order).then(a.0.id.cmp(&b.0.id)));
    found
}

/// The next order number for an item placed on `sheet`.
#[must_use]
pub fn next_item_order(snapshot: &Snapshot, sheet: ObjectId) -> i64 {
    items(snapshot, sheet)
        .iter()
        .map(|(_, i)| i.order)
        .max()
        // Never 0 or less: that is the place of a file under the views.
        .map_or(1, |o| o.saturating_add(1).max(1))
}

/// The rules of a sheet item that one record cannot hold: a schedule item shows a schedule and a
/// scale bar measures a viewport of its own sheet.
pub(crate) fn item_problem(snapshot: &Snapshot, object: &Object) -> Option<Error> {
    let item = Item::from_values(&object.values)?;
    let ok = match item.kind {
        ItemKind::Schedule | ItemKind::Road | ItemKind::Isometric => {
            let wanted = match item.kind {
                ItemKind::Road => types::SITE_REGION,
                ItemKind::Isometric => types::SYSTEM,
                _ => types::SCHEDULE,
            };
            item.schedule
                .and_then(|id| spatial::type_of(snapshot, id))
                .is_some_and(|key| key == wanted)
        }
        ItemKind::NorthArrow
        | ItemKind::SingleLine
        | ItemKind::Risers
        | ItemKind::Figures
        | ItemKind::Payment
        | ItemKind::Programme
        | ItemKind::Drains
        | ItemKind::Hardware
        | ItemKind::Columns => true,
        ItemKind::ScaleBar | ItemKind::Legend | ItemKind::Keynotes => item
            .viewport
            .and_then(|v| spatial::get(snapshot, v))
            .is_some_and(|v| v.header.owner == object.header.owner),
        ItemKind::File => item.file.is_some(),
    };
    (!ok).then(|| Error::new(codes::SHEET_ITEM_INVALID))
}

/// Where the viewport that shows `view` is: its detail number and the number of its sheet.
#[must_use]
pub fn reference_of(snapshot: &Snapshot, view: ObjectId) -> Option<(usize, String)> {
    let viewport = viewport_of_view(snapshot, view)?;
    let sheet = viewport.header.owner?;
    let detail = viewports(snapshot, sheet)
        .iter()
        .find(|p| p.object.id == viewport.id)?
        .detail;
    let number = types::text(&spatial::get(snapshot, sheet)?.values, sheet::NUMBER)?.to_owned();
    Some((detail, number))
}

/// What a marker of `view` shows: `detail/sheet`, `None` while the view is on no sheet.
#[must_use]
pub fn reference_label(snapshot: &Snapshot, view: ObjectId) -> Option<String> {
    reference_of(snapshot, view).map(|(detail, number)| format!("{detail}/{number}"))
}

/// The label of a section or elevation marker that is placed on a sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct MarkerLabel {
    /// The section or elevation.
    pub view: ObjectId,
    /// The end of the section line or the middle of the elevation marker, in plan meters.
    pub at: [f64; 2],
    /// The unit direction in which the label stands off `at`, clear of the marker.
    pub away: [f64; 2],
    /// `detail/sheet`.
    pub text: String,
}

/// The labels of the markers of the sections and elevations of the building of the plan view
/// `plan` that are placed on a sheet: one past each end of a section line, by its arrows, where
/// no room name lies, and one behind an elevation marker.
#[must_use]
pub fn marker_labels(snapshot: &Snapshot, plan: ObjectId) -> Vec<MarkerLabel> {
    if crate::plan::unmarked(snapshot, plan) {
        return Vec::new();
    }
    let Some(building) = spatial::get(snapshot, plan)
        .and_then(|p| p.header.owner)
        .and_then(|storey| spatial::get(snapshot, storey))
        .and_then(|s| s.header.owner)
    else {
        return Vec::new();
    };
    let crop = spatial::get(snapshot, plan)
        .and_then(|p| crate::crop::of(&crate::crop::effective(snapshot, &p).values));
    crate::model_view::markers(snapshot, building, Some(plan))
        .iter()
        .filter_map(|o| {
            let view = crate::model_view::ModelView::from_values(&o.values)?;
            let path = view.path();
            let (a, b) = (*path.first()?, *path.last()?);
            let text = reference_label(snapshot, o.id)?;
            let label = |at, away| MarkerLabel {
                view: o.id,
                at,
                away,
                text: text.clone(),
            };
            let look = view.looking();
            Some(if view.kind == crate::model_view::ViewKind::Section {
                let along = [look[1], -look[0]];
                vec![label(a, [-along[0], -along[1]]), label(b, along)]
            } else {
                let middle = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                vec![label(middle, [-look[0], -look[1]])]
            })
        })
        .flatten()
        .filter(|l| crop.as_ref().is_none_or(|c| c.contains(l.at)))
        .collect()
}

/// The angle of a north arrow on `sheet`, counterclockwise from straight up, in radians: where
/// true north points in the first plan of the sheet, as that plan is turned there.
#[must_use]
pub fn north_angle(snapshot: &Snapshot, sheet: ObjectId) -> f64 {
    let turn = viewports(snapshot, sheet)
        .iter()
        .find(|p| spatial::type_of(snapshot, p.viewport.view).as_deref() == Some(PLAN_VIEW))
        .map_or(0.0, |p| p.viewport.turn(snapshot));
    crate::coordinates::Coordinates::of(snapshot).true_north + turn
}

/// A round length in meters for a scale bar at `scale` (1:`scale`) that is between 30 and 150 mm
/// on paper, from the 1-2-5 series.
#[must_use]
pub fn round_length(scale: f64) -> f64 {
    let mut length = 1.0e-3;
    for _ in 0..40 {
        for step in [1.0, 2.0, 5.0] {
            let candidate = length * step;
            if candidate * 1000.0 / scale >= 30.0 {
                return candidate;
            }
        }
        length *= 10.0;
    }
    length
}

/// The settings of a publication record.
#[derive(Debug, Clone, PartialEq)]
pub struct Publication {
    /// The name of the file written.
    pub file: String,
    /// The document revision that was frozen.
    pub revision: u64,
    /// The date, `YYYY-MM-DD`.
    pub date: String,
    /// The numbers of the sheets published.
    pub sheets: Vec<String>,
    /// The BLAKE3 checksum of the file, in hexadecimal.
    pub checksum: String,
}

impl Publication {
    /// The settings of a publication record.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Self {
        Self {
            file: owned_text(values, publication::FILE),
            revision: match values.get(publication::REVISION) {
                Some(Some(Value::I64(n))) => u64::try_from(*n).unwrap_or(0),
                _ => 0,
            },
            date: owned_text(values, publication::DATE),
            sheets: owned_text(values, publication::SHEETS)
                .split("; ")
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect(),
            checksum: owned_text(values, publication::CHECKSUM),
        }
    }

    /// The values of a publication record.
    #[must_use]
    pub fn values(&self) -> Vec<Option<Value>> {
        let text = |s: String| (!s.is_empty()).then_some(Value::String(s));
        vec![
            Some(Value::String(self.file.clone())),
            Some(Value::I64(i64::try_from(self.revision).unwrap_or(i64::MAX))),
            text(self.date.clone()),
            text(self.sheets.join("; ")),
            text(self.checksum.clone()),
        ]
    }
}

/// Every publication record, oldest first (by revision, then identifier).
#[must_use]
pub fn publications(snapshot: &Snapshot) -> Vec<(Arc<Object>, Publication)> {
    let mut found: Vec<_> = spatial::objects(snapshot, PUBLICATION)
        .into_iter()
        .map(|o| {
            let p = Publication::from_values(&o.values);
            (o, p)
        })
        .collect();
    found.sort_by(|a, b| a.1.revision.cmp(&b.1.revision).then(a.0.id.cmp(&b.0.id)));
    found
}

/// The rules of the sheet record `object` of type `key` that one record cannot hold.
pub(crate) fn problem(snapshot: &Snapshot, key: &str, object: &Object) -> Option<Error> {
    match key {
        SHEET_VIEWPORT => viewport_problem(snapshot, object),
        SHEET_ITEM => item_problem(snapshot, object),
        _ => None,
    }
}

/// The rules of a viewport that one record cannot hold: it shows a view with a 2D drawing, and no
/// other viewport shows the same view.
pub(crate) fn viewport_problem(snapshot: &Snapshot, object: &Object) -> Option<Error> {
    let viewport = Viewport::from_values(&object.values)?;
    if !crate::drawing::is_placeable(snapshot, viewport.view) {
        return Some(Error::new(codes::VIEWPORT_VIEW_KIND));
    }
    let twice = spatial::objects(snapshot, SHEET_VIEWPORT).iter().any(|o| {
        o.id != object.id
            && matches!(o.values.get(sheet_viewport::VIEW), Some(Some(Value::Reference(v))) if *v == viewport.view)
    });
    twice.then(|| Error::new(codes::VIEW_ON_TWO_SHEETS))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]
    use arc_base::id::Identifier;

    use super::*;

    #[test]
    fn iso_papers_are_landscape_and_named_back() {
        assert_eq!(paper("a1"), Some((841.0, 594.0)));
        assert_eq!(paper("B5"), None);
        assert_eq!(paper_name(594.0, 841.0), "A1");
        assert_eq!(paper_name(500.0, 300.0), CUSTOM);
        assert!(size_is_valid(297.0, 210.0));
        assert!(!size_is_valid(10.0, 210.0) && !size_is_valid(f64::NAN, 210.0));
    }

    #[test]
    fn records_round_trip() {
        let sheet = Sheet::iso("A-101", "Zemin Kat Planı", "A3").unwrap();
        assert_eq!(Sheet::from_values(&sheet.values()), Some(sheet.clone()));
        let view = Viewport {
            view: ObjectId::from_u128(7),
            x: 10.5,
            y: 20.0,
            title: String::new(),
            order: 3,
            rotation: 0.5,
            colored: true,
        };
        assert_eq!(Viewport::from_values(&view.values()), Some(view));
        let p = Publication {
            file: "set.pdf".into(),
            revision: 42,
            date: "2026-01-02".into(),
            sheets: vec!["A-101".into(), "A-102".into()],
            checksum: "ab".into(),
        };
        assert_eq!(Publication::from_values(&p.values()), p);
    }
}
