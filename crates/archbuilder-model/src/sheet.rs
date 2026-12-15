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
    self, MAX_SHEETS, PUBLICATION, SHEET, SHEET_SIZE_RANGE, SHEET_VIEWPORT, publication, sheet,
    sheet_viewport,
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
}

impl Viewport {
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

/// The rules of a viewport that one record cannot hold: it shows a view with a 2D drawing, and no
/// other viewport shows the same view.
pub(crate) fn viewport_problem(snapshot: &Snapshot, object: &Object) -> Option<Error> {
    let viewport = Viewport::from_values(&object.values)?;
    if !crate::drawing::is_drawable(snapshot, viewport.view) {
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
