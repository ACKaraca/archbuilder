//! Title block types of a project (`archbuilder.title_block`): where the block stands on the
//! paper, rows of the user's own and a logo. A sheet names one; a sheet that names none has the
//! built-in block. Every block shows the project, the sheet, its number, date and scale, the client
//! and who issued it; the rows and the logo stand beside or above that.

use std::sync::{Arc, Mutex};

use arc_base::ObjectId;
use arc_base::bitmap::Bitmap;
use arc_doc::{
    Bound, FieldDecl, GeometryBytes, GeometryEncoding, Object, Snapshot, Value, ValueType,
};

use crate::cleanup::{Store, cached};
use crate::sheet::Sheet;
use crate::sheet_layout::{BLOCK_HEIGHT, BLOCK_WIDTH, frame};
use crate::spatial;
use crate::types::{self, SHEET, TITLE_BLOCK, title_block as at};

/// The most bytes of all rows.
pub const MAX_ROWS_BYTES: u64 = 8192;
/// The most rows that are drawn.
pub const MAX_ROWS: usize = 40;
/// The most bytes of the file of a logo.
pub const MAX_LOGO: usize = 8 << 20;
/// The words in braces a row can hold, each replaced by what the project or the sheet says.
pub const WORDS: [&str; 11] = [
    "project",
    "project_number",
    "client",
    "address",
    "author",
    "organization",
    "sheet",
    "sheet_number",
    "date",
    "scale",
    "sheet_count",
];

/// The width of a block along the side of the paper, in millimeters.
const SIDE_WIDTH: f64 = 70.0;
/// The height of a cell of such a block.
const SIDE_CELL: f64 = 12.0;
/// The height of a row above a block in the corner.
const CORNER_ROW: f64 = 7.0;
/// The height of the logo in a block along the side and in the corner.
const LOGO_HEIGHT: f64 = 30.0;
/// The least width of a column of rows in a block along the bottom.
const COLUMN: f64 = 60.0;
/// The least height of a row; more rows than fit are left out.
const LEAST_ROW: f64 = 4.0;

coded! {
    /// Where a title block stands on the paper.
    Place {
        /// In the lower right corner.
        #[default]
        Corner = 0, "corner";
        /// Along the whole right side.
        Side = 1, "side";
        /// Along the whole bottom.
        Bottom = 2, "bottom";
    }
}

/// The authored settings of a title block type.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TitleBlock {
    /// The name.
    pub name: String,
    /// Where it stands.
    pub place: Place,
    /// The rows of the user's own, one per line, each `label: value` or a value alone.
    pub rows: String,
    /// Whether it has a logo.
    pub logo: bool,
}

impl TitleBlock {
    /// The settings of a record.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Self {
        let text = |at| types::text(values, at).unwrap_or_default().to_owned();
        Self {
            name: text(at::NAME),
            place: match values.get(at::PLACE) {
                Some(Some(Value::Enum(code))) => Place::from_code(*code),
                _ => Place::default(),
            },
            rows: text(at::ROWS),
            logo: matches!(values.get(at::LOGO), Some(Some(Value::Geometry(_)))),
        }
    }

    /// The label and the value of every row that is drawn.
    #[must_use]
    pub fn rows(&self) -> Vec<(&str, &str)> {
        self.rows
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .take(MAX_ROWS)
            .map(|line| match line.split_once(':') {
                Some((label, value)) => (label.trim(), value.trim()),
                None => ("", line),
            })
            .collect()
    }
}

/// The fields of the record.
#[must_use]
pub fn fields() -> Vec<FieldDecl> {
    vec![
        types::name_field("identity"),
        FieldDecl::new(
            "place",
            ValueType::Enum(
                Place::ALL
                    .iter()
                    .map(|p| arc_doc::EnumVariant::new(p.name(), p.code()))
                    .collect(),
            ),
        )
        .with_default(Value::Enum(Place::Corner.code()))
        .in_aspect("data"),
        FieldDecl::new("rows", ValueType::String)
            .optional()
            .with_bound(Bound::Length {
                max: MAX_ROWS_BYTES,
            })
            .in_aspect("data"),
        FieldDecl::new(
            "logo",
            ValueType::Geometry(GeometryEncoding {
                name: crate::texture::ENCODING.0.to_owned(),
                version: crate::texture::ENCODING.1,
            }),
        )
        .optional()
        .in_aspect("data"),
    ]
}

/// The title block types of the project, by name.
#[must_use]
pub fn all(snapshot: &Snapshot) -> Vec<Arc<Object>> {
    let mut found = spatial::objects(snapshot, TITLE_BLOCK);
    found.sort_by_key(|o| {
        types::text(&o.values, at::NAME)
            .unwrap_or_default()
            .to_lowercase()
    });
    found
}

/// The title block type that `sheet` names.
#[must_use]
pub fn of_sheet(snapshot: &Snapshot, sheet: ObjectId) -> Option<(ObjectId, TitleBlock)> {
    let object = spatial::get(snapshot, sheet)
        .filter(|o| spatial::type_of(snapshot, o.id).as_deref() == Some(SHEET))?;
    let Some(Some(Value::Reference(id))) = object.values.get(types::sheet::TITLE_BLOCK) else {
        return None;
    };
    let block = spatial::get(snapshot, *id)?;
    Some((*id, TitleBlock::from_values(&block.values)))
}

static PIXELS: Store<Option<Arc<Bitmap>>> = Mutex::new(Vec::new());

/// The pixels of the logo of the title block type `id`.
#[must_use]
pub fn logo(snapshot: &Snapshot, id: ObjectId) -> Option<Arc<Bitmap>> {
    let object = spatial::get(snapshot, id)?;
    let kept = cached(&PIXELS, id, 0, vec![Arc::clone(&object)], || {
        let Some(Some(Value::Geometry(GeometryBytes(file)))) = object.values.get(at::LOGO) else {
            return None;
        };
        crate::underlay::pixels(file).map(|p| Arc::new(crate::texture::shrunk(p)))
    });
    kept.as_ref().clone()
}

/// A rectangle on the paper: min x, min y, max x, max y in millimeters.
pub type Area = [f64; 4];

/// The parts of a title block on a sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct Parts {
    /// What the project and the sheet say: a grid, or cells above each other when `stacked`.
    pub standard: Area,
    /// Whether the cells of `standard` stand above each other.
    pub stacked: bool,
    /// The logo.
    pub logo: Option<Area>,
    /// The rows, as many as fit.
    pub rows: Vec<Area>,
}

impl Parts {
    /// The parts of the block `block` on a sheet of `width` by `height` millimeters.
    #[must_use]
    pub fn new(width: f64, height: f64, block: &TitleBlock) -> Self {
        let [x0, y0, x1, y1] = frame(width, height);
        let count = block.rows().len();
        let grid = [
            x1 - BLOCK_WIDTH.min(x1 - x0),
            y0,
            x1,
            y0 + BLOCK_HEIGHT.min(y1 - y0),
        ];
        let logo_high = if block.logo { LOGO_HEIGHT } else { 0.0 };
        match block.place {
            Place::Side => {
                let left = x1 - SIDE_WIDTH.min(x1 - x0);
                let standard = [left, y0, x1, y0 + (7.0 * SIDE_CELL).min(y1 - y0)];
                let logo = Some([left, (y1 - logo_high).max(standard[3]), x1, y1])
                    .filter(|a| block.logo && a[3] - a[1] >= LEAST_ROW);
                let top = logo.map_or(y1, |a| a[1]);
                Self {
                    standard,
                    stacked: true,
                    logo,
                    // The free part of the strip is under the rows, so they hang from the top.
                    rows: hang((left, x1), (standard[3], top), count, SIDE_CELL),
                }
            }
            Place::Bottom if grid[0] - x0 >= COLUMN / 2.0 => {
                let square = BLOCK_HEIGHT.min((grid[0] - x0) / 2.0);
                let logo = block
                    .logo
                    .then_some([x0, grid[1], x0 + 1.5 * square, grid[3]]);
                let from = logo.map_or(x0, |a| a[2]);
                Self {
                    standard: grid,
                    stacked: false,
                    logo,
                    rows: columns([from, grid[1], grid[0], grid[3]], count),
                }
            }
            // A paper with no room beside the grid has the rows above it.
            Place::Corner | Place::Bottom => {
                let room = (y1 - grid[3] - logo_high).max(0.0);
                let rows_high = (count_of(count) * CORNER_ROW).min(room);
                let top = grid[3] + rows_high;
                let logo =
                    Some([grid[0], top, x1, top + logo_high]).filter(|a| block.logo && a[3] <= y1);
                Self {
                    standard: grid,
                    stacked: false,
                    logo,
                    rows: hang((grid[0], x1), (grid[3], top), count, CORNER_ROW),
                }
            }
        }
    }

    /// Where the list of revisions starts, upward, with its left and right.
    #[must_use]
    pub fn revisions(&self) -> (f64, f64, f64) {
        let [left, _, right, mut top] = self.standard;
        if !self.stacked {
            // Above what stands on the grid.
            for a in self.rows.iter().chain(&self.logo) {
                if a[0] >= left - 1e-6 {
                    top = top.max(a[3]);
                }
            }
        }
        (left, right, top)
    }

    /// The rectangle around all of it; a strip along the side counts whole.
    #[must_use]
    pub fn area(&self, height: f64) -> Area {
        let mut area = self.standard;
        for a in self.rows.iter().chain(&self.logo) {
            area = [
                area[0].min(a[0]),
                area[1].min(a[1]),
                area[2].max(a[2]),
                area[3].max(a[3]),
            ];
        }
        if self.stacked {
            area[3] = frame(0.0, height)[3];
        }
        area
    }
}

/// A count of rows, small enough to be exact.
#[expect(clippy::cast_precision_loss, reason = "at most MAX_ROWS")]
const fn count_of(n: usize) -> f64 {
    n as f64
}

/// `count` rows of at most `high` from the top of the range `(bottom, top)` downward.
fn hang(
    (left, right): (f64, f64),
    (bottom, top): (f64, f64),
    count: usize,
    high: f64,
) -> Vec<Area> {
    if count == 0 {
        return Vec::new();
    }
    let high = high.min((top - bottom) / count_of(count)).max(LEAST_ROW);
    (0..count)
        .map(|k| top - high * count_of(k))
        .take_while(|y| y - high >= bottom - 1e-6)
        .map(|y| [left, y - high, right, y])
        .collect()
}

/// `count` cells in columns over the whole of `area`, filled column by column.
fn columns([x0, y0, x1, y1]: Area, count: usize) -> Vec<Area> {
    let most = (1..=MAX_ROWS)
        .take_while(|n| count_of(*n) * COLUMN <= x1 - x0)
        .last()
        .unwrap_or(1);
    // Three to a column, as in the grid beside them, before they get lower.
    let used = count.div_ceil(3).clamp(1, most);
    let per = count.div_ceil(used).max(3);
    let (wide, high) = ((x1 - x0) / count_of(used), (y1 - y0) / count_of(per));
    if high < LEAST_ROW {
        return columns([x0, y0, x1, y1], count - 1);
    }
    (0..count)
        .map(|k| {
            let left = x0 + wide * count_of(k / per);
            let top = y1 - high * count_of(k % per);
            [left, top - high, left + wide, top]
        })
        .collect()
}

/// The parts of the title block of `sheet`, whose settings are `paper`.
#[must_use]
pub fn parts(snapshot: &Snapshot, sheet: ObjectId, paper: &Sheet) -> Parts {
    let block = of_sheet(snapshot, sheet).map_or_else(TitleBlock::default, |(_, block)| block);
    Parts::new(paper.width, paper.height, &block)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parts_of_every_block_stay_in_the_frame_and_apart() {
        for (width, height) in [
            (841.0, 594.0),
            (297.0, 210.0),
            (210.0, 297.0),
            (100.0, 100.0),
        ] {
            for place in Place::ALL {
                for (count, logo) in [(0, false), (1, true), (7, true), (40, true)] {
                    let block = TitleBlock {
                        name: String::new(),
                        place,
                        rows: "Mimar: {author}\n".repeat(count),
                        logo,
                    };
                    let parts = Parts::new(width, height, &block);
                    let [x0, y0, x1, y1] = frame(width, height);
                    let mut all = vec![parts.standard];
                    all.extend(parts.logo);
                    all.extend(&parts.rows);
                    for (k, a) in all.iter().enumerate() {
                        assert!(
                            a[0] >= x0 - 1e-6
                                && a[1] >= y0 - 1e-6
                                && a[2] <= x1 + 1e-6
                                && a[3] <= y1 + 1e-6
                                && a[2] > a[0]
                                && a[3] > a[1],
                            "{width} {place:?} {count}: {a:?}"
                        );
                        for b in all.iter().take(k) {
                            let over = a[2].min(b[2]) - a[0].max(b[0]) > 1e-6
                                && a[3].min(b[3]) - a[1].max(b[1]) > 1e-6;
                            assert!(!over, "{width} {place:?} {count}: {a:?} over {b:?}");
                        }
                    }
                    if width > 800.0 {
                        assert_eq!(parts.rows.len(), count, "{place:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_row_is_a_label_and_a_value() {
        let block = TitleBlock {
            rows: "Architect: {author}\n\n  Not for construction \n".into(),
            ..TitleBlock::default()
        };
        assert_eq!(
            block.rows(),
            [("Architect", "{author}"), ("", "Not for construction")]
        );
    }
}
