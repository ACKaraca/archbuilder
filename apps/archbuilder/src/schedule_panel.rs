//! The schedule panel: one saved schedule of the active document as a table
//! ([`archbuilder_model::schedule::table`], recomputed when the document changes). A schedule is
//! chosen in the panel or by selecting it in the project browser. Editing a cell in place sends
//! `archbuilder.schedule.set_cell` (the value of a type changes the type, and every element of
//! it); a refused edit leaves the cell as it was and the shell shows the reason. Moving to
//! another row selects that row's elements (`archbuilder.schedule.select`). A computed or
//! measured cell is not editable. The text of a cell and the intent of an edit are plain
//! functions ([`cell_text`], [`edit_intent`]).

use arc_app::shell::{Action, Panel, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::egui::{self, Ui};
use arc_ui::{CellLook, ColumnInfo, Intent, Localize, Sort, TableCommands, TableSource, TableView};
use archbuilder_commands::schedules::{SCHEDULE_CREATE, SCHEDULE_SELECT, SCHEDULE_SET_CELL};
use archbuilder_commands::work_item::{BILL_CREATE, WORK_ITEM_DELETE, WORK_ITEM_SAVE};
use archbuilder_model::schedule::{self as sched, Category, Cell, Measure, Schedule, Table};
use archbuilder_model::units::{UnitKind, UnitSettings};

use crate::properties::kit::{self, Row};
use crate::schedule_settings::{self, Settings};
use crate::sheet_panel::tint_color;

/// A message of the application.
pub(crate) struct Message {
    pub(crate) message_id: &'static str,
}

const NONE: Message = Message {
    message_id: "ab-schedules-none",
};
const NONE_HINT: Message = Message {
    message_id: "ab-schedules-none-hint",
};
const COUNT: Message = Message {
    message_id: "ab-schedules-count",
};
const SAVE_XLSX: Message = Message {
    message_id: "ab-schedules-save-xlsx",
};
const LOAD_XLSX: Message = Message {
    message_id: "ab-schedules-load-xlsx",
};
const ITEM_ADD: Message = Message {
    message_id: "ab-bill-add-item",
};
const PRICES: Message = Message {
    message_id: "ab-prices-open",
};
const ITEM_DELETE: Message = Message {
    message_id: "ab-bill-delete-item",
};
const ADD: Message = Message {
    message_id: "ab-schedules-add",
};
const NEW: [(Category, Message); 38] = [
    (
        Category::PriceAnalysis,
        Message {
            message_id: "ab-schedules-new-price-analysis",
        },
    ),
    (
        Category::Resources,
        Message {
            message_id: "ab-schedules-new-resources",
        },
    ),
    (
        Category::Payments,
        Message {
            message_id: "ab-schedules-new-payments",
        },
    ),
    (
        Category::Hangers,
        Message {
            message_id: "ab-schedules-new-hangers",
        },
    ),
    (
        Category::Tiles,
        Message {
            message_id: "ab-schedules-new-tiles",
        },
    ),
    (
        Category::MemberCuts,
        Message {
            message_id: "ab-schedules-new-member-cuts",
        },
    ),
    (
        Category::Panels,
        Message {
            message_id: "ab-schedules-new-panels",
        },
    ),
    (
        Category::Formwork,
        Message {
            message_id: "ab-schedules-new-formwork",
        },
    ),
    (
        Category::Finishes,
        Message {
            message_id: "ab-schedules-new-finishes",
        },
    ),
    (
        Category::RunParts,
        Message {
            message_id: "ab-schedules-new-run-parts",
        },
    ),
    (
        Category::CutList,
        Message {
            message_id: "ab-schedules-new-cut-list",
        },
    ),
    (
        Category::Bill,
        Message {
            message_id: "ab-schedules-new-bill",
        },
    ),
    (
        Category::Connections,
        Message {
            message_id: "ab-schedules-new-connections",
        },
    ),
    (
        Category::BarList,
        Message {
            message_id: "ab-schedules-new-bar-list",
        },
    ),
    (
        Category::Members,
        Message {
            message_id: "ab-schedules-new-members",
        },
    ),
    (
        Category::Sheets,
        Message {
            message_id: "ab-schedules-new-sheets",
        },
    ),
    (
        Category::Views,
        Message {
            message_id: "ab-schedules-new-views",
        },
    ),
    (
        Category::Revisions,
        Message {
            message_id: "ab-schedules-new-revisions",
        },
    ),
    (
        Category::Masses,
        Message {
            message_id: "ab-schedules-new-masses",
        },
    ),
    (
        Category::Materials,
        Message {
            message_id: "ab-schedules-new-materials",
        },
    ),
    (
        Category::Floors,
        Message {
            message_id: "ab-schedules-new-floors",
        },
    ),
    (
        Category::Roofs,
        Message {
            message_id: "ab-schedules-new-roofs",
        },
    ),
    (
        Category::Ceilings,
        Message {
            message_id: "ab-schedules-new-ceilings",
        },
    ),
    (
        Category::Stairs,
        Message {
            message_id: "ab-schedules-new-stairs",
        },
    ),
    (
        Category::Ramps,
        Message {
            message_id: "ab-schedules-new-ramps",
        },
    ),
    (
        Category::Railings,
        Message {
            message_id: "ab-schedules-new-railings",
        },
    ),
    (
        Category::Components,
        Message {
            message_id: "ab-schedules-new-components",
        },
    ),
    (
        Category::Foundations,
        Message {
            message_id: "ab-schedules-new-foundations",
        },
    ),
    (
        Category::Runs,
        Message {
            message_id: "ab-schedules-new-runs",
        },
    ),
    (
        Category::StructuralColumns,
        Message {
            message_id: "ab-schedules-new-structural-columns",
        },
    ),
    (
        Category::Framing,
        Message {
            message_id: "ab-schedules-new-framing",
        },
    ),
    (
        Category::Rebar,
        Message {
            message_id: "ab-schedules-new-rebar",
        },
    ),
    (
        Category::Circuits,
        Message {
            message_id: "ab-schedules-new-circuits",
        },
    ),
    (
        Category::Areas,
        Message {
            message_id: "ab-schedules-new-areas",
        },
    ),
    (
        Category::Doors,
        Message {
            message_id: "ab-schedules-new-doors",
        },
    ),
    (
        Category::Windows,
        Message {
            message_id: "ab-schedules-new-windows",
        },
    ),
    (
        Category::Rooms,
        Message {
            message_id: "ab-schedules-new-rooms",
        },
    ),
    (
        Category::Walls,
        Message {
            message_id: "ab-schedules-new-walls",
        },
    ),
];
const KEYS: Message = Message {
    message_id: "ab-schedules-keys",
};
const TABLE: Message = Message {
    message_id: "ab-schedules-table",
};
/// The size of the table window and the width of the dock column left of the viewport, in points.
const WINDOW_WIDTH: f32 = 760.0;
const WINDOW_HEIGHT: f32 = 320.0;
const LEFT_COLUMN: f32 = 330.0;
const TOTAL: Message = Message {
    message_id: "ab-schedules-total",
};
const COLUMNS: [(&str, Message); 132] = [
    (
        "room",
        Message {
            message_id: "ab-schedule-col-room",
        },
    ),
    (
        "surface",
        Message {
            message_id: "ab-schedule-col-surface",
        },
    ),
    (
        "size",
        Message {
            message_id: "ab-schedule-col-size",
        },
    ),
    (
        "warp",
        Message {
            message_id: "ab-schedule-col-warp",
        },
    ),
    (
        "total_area",
        Message {
            message_id: "ab-schedule-col-total-area",
        },
    ),
    (
        "tile_size",
        Message {
            message_id: "ab-schedule-col-tile-size",
        },
    ),
    (
        "whole_tiles",
        Message {
            message_id: "ab-schedule-col-whole-tiles",
        },
    ),
    (
        "cut_tiles",
        Message {
            message_id: "ab-schedule-col-cut-tiles",
        },
    ),
    (
        "tiles",
        Message {
            message_id: "ab-schedule-col-tiles",
        },
    ),
    (
        "narrowest",
        Message {
            message_id: "ab-schedule-col-narrowest",
        },
    ),
    (
        "joints",
        Message {
            message_id: "ab-schedule-col-joints",
        },
    ),
    (
        "soffit",
        Message {
            message_id: "ab-schedule-col-soffit",
        },
    ),
    (
        "sides",
        Message {
            message_id: "ab-schedule-col-sides",
        },
    ),
    (
        "formwork",
        Message {
            message_id: "ab-schedule-col-formwork",
        },
    ),
    (
        "falsework",
        Message {
            message_id: "ab-schedule-col-falsework",
        },
    ),
    (
        "scaffold",
        Message {
            message_id: "ab-schedule-col-scaffold",
        },
    ),
    (
        "work",
        Message {
            message_id: "ab-schedule-col-bill-work",
        },
    ),
    (
        "payment",
        Message {
            message_id: "ab-schedule-col-bill-payment",
        },
    ),
    (
        "done_before",
        Message {
            message_id: "ab-schedule-col-done-before",
        },
    ),
    (
        "done_now",
        Message {
            message_id: "ab-schedule-col-done-now",
        },
    ),
    (
        "done",
        Message {
            message_id: "ab-schedule-col-done",
        },
    ),
    (
        "done_share",
        Message {
            message_id: "ab-schedule-col-done-share",
        },
    ),
    (
        "amount_now",
        Message {
            message_id: "ab-schedule-col-amount-now",
        },
    ),
    (
        "rooms",
        Message {
            message_id: "ab-schedule-col-rooms",
        },
    ),
    (
        "wall_area",
        Message {
            message_id: "ab-schedule-col-wall-area",
        },
    ),
    (
        "opening_area",
        Message {
            message_id: "ab-schedule-col-opening-area",
        },
    ),
    (
        "base_length",
        Message {
            message_id: "ab-schedule-col-base-length",
        },
    ),
    (
        "heating_pipe",
        Message {
            message_id: "ab-schedule-col-heating-pipe",
        },
    ),
    (
        "heating_circuits",
        Message {
            message_id: "ab-schedule-col-heating-circuits",
        },
    ),
    (
        "heating_output",
        Message {
            message_id: "ab-schedule-col-heating-output",
        },
    ),
    (
        "depth",
        Message {
            message_id: "ab-schedule-col-depth",
        },
    ),
    (
        "clear_width",
        Message {
            message_id: "ab-schedule-col-clear-width",
        },
    ),
    (
        "code",
        Message {
            message_id: "ab-schedule-col-code",
        },
    ),
    (
        "unit",
        Message {
            message_id: "ab-schedule-col-unit",
        },
    ),
    (
        "quantity",
        Message {
            message_id: "ab-schedule-col-quantity",
        },
    ),
    (
        "unit_price",
        Message {
            message_id: "ab-schedule-col-unit-price",
        },
    ),
    (
        "amount",
        Message {
            message_id: "ab-schedule-col-amount",
        },
    ),
    (
        "chapter",
        Message {
            message_id: "ab-schedule-col-chapter",
        },
    ),
    (
        "source",
        Message {
            message_id: "ab-schedule-col-source",
        },
    ),
    (
        "measure",
        Message {
            message_id: "ab-schedule-col-measure",
        },
    ),
    (
        "filter",
        Message {
            message_id: "ab-schedule-col-filter",
        },
    ),
    (
        "factor",
        Message {
            message_id: "ab-schedule-col-factor",
        },
    ),
    (
        "total",
        Message {
            message_id: "ab-schedule-col-total",
        },
    ),
    (
        "bolt",
        Message {
            message_id: "ab-schedule-col-bolt",
        },
    ),
    (
        "bolts",
        Message {
            message_id: "ab-schedule-col-bolts",
        },
    ),
    (
        "weld",
        Message {
            message_id: "ab-schedule-col-weld",
        },
    ),
    (
        "position",
        Message {
            message_id: "ab-schedule-col-position",
        },
    ),
    (
        "shape",
        Message {
            message_id: "ab-schedule-col-shape",
        },
    ),
    (
        "shape_code",
        Message {
            message_id: "ab-schedule-col-shape-code",
        },
    ),
    (
        "grade",
        Message {
            message_id: "ab-schedule-col-grade",
        },
    ),
    (
        "size_a",
        Message {
            message_id: "ab-schedule-col-size-a",
        },
    ),
    (
        "size_b",
        Message {
            message_id: "ab-schedule-col-size-b",
        },
    ),
    (
        "size_c",
        Message {
            message_id: "ab-schedule-col-size-c",
        },
    ),
    (
        "angle",
        Message {
            message_id: "ab-schedule-col-angle",
        },
    ),
    (
        "radius",
        Message {
            message_id: "ab-schedule-col-radius",
        },
    ),
    (
        "thread",
        Message {
            message_id: "ab-schedule-col-thread",
        },
    ),
    (
        "rod",
        Message {
            message_id: "ab-schedule-col-rod",
        },
    ),
    (
        "channel",
        Message {
            message_id: "ab-schedule-col-channel",
        },
    ),
    (
        "hanger_load",
        Message {
            message_id: "ab-schedule-col-hanger-load",
        },
    ),
    (
        "stock",
        Message {
            message_id: "ab-schedule-col-stock",
        },
    ),
    (
        "pieces",
        Message {
            message_id: "ab-schedule-col-pieces",
        },
    ),
    (
        "rest",
        Message {
            message_id: "ab-schedule-col-rest",
        },
    ),
    (
        "total_length",
        Message {
            message_id: "ab-schedule-col-total-length",
        },
    ),
    (
        "kind",
        Message {
            message_id: "ab-schedule-col-kind",
        },
    ),
    (
        "scale",
        Message {
            message_id: "ab-schedule-col-scale",
        },
    ),
    (
        "sheet",
        Message {
            message_id: "ab-schedule-col-sheet",
        },
    ),
    (
        "date",
        Message {
            message_id: "ab-schedule-col-date",
        },
    ),
    (
        "paper",
        Message {
            message_id: "ab-schedule-col-paper",
        },
    ),
    (
        "revision",
        Message {
            message_id: "ab-schedule-col-revision",
        },
    ),
    (
        "title_block",
        Message {
            message_id: "ab-schedule-col-title-block",
        },
    ),
    (
        "issued",
        Message {
            message_id: "ab-schedule-col-issued",
        },
    ),
    (
        "material",
        Message {
            message_id: "ab-schedule-col-material",
        },
    ),
    (
        "class",
        Message {
            message_id: "ab-schedule-col-class",
        },
    ),
    (
        "cost",
        Message {
            message_id: "ab-schedule-col-cost",
        },
    ),
    (
        "carbon",
        Message {
            message_id: "ab-schedule-col-carbon",
        },
    ),
    (
        "panel",
        Message {
            message_id: "ab-schedule-col-panel",
        },
    ),
    (
        "slot",
        Message {
            message_id: "ab-schedule-col-slot",
        },
    ),
    (
        "phase",
        Message {
            message_id: "ab-schedule-col-phase",
        },
    ),
    (
        "load",
        Message {
            message_id: "ab-schedule-col-load",
        },
    ),
    (
        "demand",
        Message {
            message_id: "ab-schedule-col-demand",
        },
    ),
    (
        "voltage",
        Message {
            message_id: "ab-schedule-col-voltage",
        },
    ),
    (
        "current",
        Message {
            message_id: "ab-schedule-col-current",
        },
    ),
    (
        "breaker",
        Message {
            message_id: "ab-schedule-col-breaker",
        },
    ),
    (
        "curve",
        Message {
            message_id: "ab-schedule-col-curve",
        },
    ),
    (
        "residual",
        Message {
            message_id: "ab-schedule-col-residual",
        },
    ),
    (
        "wire",
        Message {
            message_id: "ab-schedule-col-wire",
        },
    ),
    (
        "drop",
        Message {
            message_id: "ab-schedule-col-drop",
        },
    ),
    (
        "scheme",
        Message {
            message_id: "ab-schedule-col-scheme",
        },
    ),
    (
        "usage",
        Message {
            message_id: "ab-schedule-col-usage",
        },
    ),
    (
        "mark",
        Message {
            message_id: "ab-schedule-col-mark",
        },
    ),
    (
        "type",
        Message {
            message_id: "ab-schedule-col-type",
        },
    ),
    (
        "width",
        Message {
            message_id: "ab-schedule-col-width",
        },
    ),
    (
        "height",
        Message {
            message_id: "ab-schedule-col-height",
        },
    ),
    (
        "sill",
        Message {
            message_id: "ab-schedule-col-sill",
        },
    ),
    (
        "area",
        Message {
            message_id: "ab-schedule-col-area",
        },
    ),
    (
        "section",
        Message {
            message_id: "ab-schedule-col-section",
        },
    ),
    (
        "keynote",
        Message {
            message_id: "ab-schedule-col-keynote",
        },
    ),
    (
        "description",
        Message {
            message_id: "ab-schedule-col-description",
        },
    ),
    (
        "mass",
        Message {
            message_id: "ab-schedule-col-mass",
        },
    ),
    (
        "host",
        Message {
            message_id: "ab-schedule-col-host",
        },
    ),
    (
        "diameter",
        Message {
            message_id: "ab-schedule-col-diameter",
        },
    ),
    (
        "bars",
        Message {
            message_id: "ab-schedule-col-bars",
        },
    ),
    (
        "storey",
        Message {
            message_id: "ab-schedule-col-storey",
        },
    ),
    (
        "building",
        Message {
            message_id: "ab-schedule-col-building",
        },
    ),
    (
        "set",
        Message {
            message_id: "ab-schedule-col-set",
        },
    ),
    (
        "wall",
        Message {
            message_id: "ab-schedule-col-wall",
        },
    ),
    (
        "count",
        Message {
            message_id: "ab-schedule-col-count",
        },
    ),
    (
        "operation",
        Message {
            message_id: "ab-schedule-col-operation",
        },
    ),
    (
        "phase_status",
        Message {
            message_id: "ab-schedule-col-phase-status",
        },
    ),
    (
        "hardware",
        Message {
            message_id: "ab-schedule-col-hardware",
        },
    ),
    (
        "length",
        Message {
            message_id: "ab-schedule-col-length",
        },
    ),
    (
        "thickness",
        Message {
            message_id: "ab-schedule-col-thickness",
        },
    ),
    (
        "side_area",
        Message {
            message_id: "ab-schedule-col-side-area",
        },
    ),
    (
        "volume",
        Message {
            message_id: "ab-schedule-col-volume",
        },
    ),
    (
        "shared",
        Message {
            message_id: "ab-schedule-col-shared",
        },
    ),
    (
        "gross_volume",
        Message {
            message_id: "ab-schedule-col-gross-volume",
        },
    ),
    (
        "number",
        Message {
            message_id: "ab-schedule-col-number",
        },
    ),
    (
        "name",
        Message {
            message_id: "ab-schedule-col-name",
        },
    ),
    (
        "department",
        Message {
            message_id: "ab-schedule-col-department",
        },
    ),
    (
        "fire_zone",
        Message {
            message_id: "ab-schedule-col-fire-zone",
        },
    ),
    (
        "floor_finish",
        Message {
            message_id: "ab-schedule-col-floor-finish",
        },
    ),
    (
        "wall_finish",
        Message {
            message_id: "ab-schedule-col-wall-finish",
        },
    ),
    (
        "ceiling_finish",
        Message {
            message_id: "ab-schedule-col-ceiling-finish",
        },
    ),
    (
        "base_finish",
        Message {
            message_id: "ab-schedule-col-base-finish",
        },
    ),
    (
        "gross_area",
        Message {
            message_id: "ab-schedule-col-gross-area",
        },
    ),
    (
        "perimeter",
        Message {
            message_id: "ab-schedule-col-perimeter",
        },
    ),
    (
        "serial",
        Message {
            message_id: "ab-schedule-col-serial",
        },
    ),
    (
        "installed",
        Message {
            message_id: "ab-schedule-col-installed",
        },
    ),
    (
        "warranty",
        Message {
            message_id: "ab-schedule-col-warranty",
        },
    ),
    (
        "last_service",
        Message {
            message_id: "ab-schedule-col-last-service",
        },
    ),
    (
        "outdoor",
        Message {
            message_id: "ab-schedule-col-outdoor",
        },
    ),
    (
        "next_service",
        Message {
            message_id: "ab-schedule-col-next-service",
        },
    ),
];

/// The name of the column `key`; the key itself for a calculated one.
pub(crate) fn column_name(localize: &dyn Localize, key: &str) -> String {
    COLUMNS
        .iter()
        .find(|(k, _)| *k == key)
        .map_or_else(|| key.to_owned(), |(_, m)| say(localize, m.message_id))
}

pub(crate) fn say(localize: &dyn Localize, id: &str) -> String {
    localize.message(id, &[]).unwrap_or_else(|| id.to_owned())
}

/// The text of a cell in the project's units.
#[must_use]
pub fn cell_text(units: &UnitSettings, measure: Measure, cell: &Cell, separator: char) -> String {
    let kind = match measure {
        Measure::Length => Some(UnitKind::Length),
        Measure::Area => Some(UnitKind::Area),
        Measure::Volume => Some(UnitKind::Volume),
        _ => None,
    };
    match (cell, kind) {
        (Cell::Number(v), Some(kind)) => units.text(kind, *v, separator),
        (Cell::Error(code), _) => format!("#{code}"),
        (cell, _) => archbuilder_model::sheet_layout::cell_text(cell, separator),
    }
}

/// The intent of editing the cell of `row` and `column` of `table` to `text`: a length is read in
/// the project's units; `None` when the row or column does not exist.
#[must_use]
pub fn edit_intent(
    units: &UnitSettings,
    schedule: ObjectId,
    table: &Table,
    row: usize,
    column: usize,
    text: &str,
    separator: char,
) -> Option<Intent> {
    let (row, column) = (table.rows.get(row)?, table.columns.get(column)?);
    let value = match column.measure {
        Measure::Length => units
            .parse(UnitKind::Length, text, separator)
            .map_or_else(|| serde_json::Value::from(text), serde_json::Value::from),
        _ => serde_json::Value::from(text),
    };
    Some(
        Intent::new(SCHEDULE_SET_CELL)
            .with("schedule", schedule.to_string())
            .with("elements", arc_ui::object_list(&row.elements))
            .with("column", column.key.clone())
            .with("value", value),
    )
}

/// The rows whose text sizes a column.
const SIZING_ROWS: usize = 200;

/// The width of a column that shows `header` over `cells`, in logical points: about seven points
/// a character, within 80 to 320 (the view lets the person drag it from there).
#[allow(
    clippy::cast_precision_loss,
    reason = "a count of at most a few hundred"
)]
fn column_width<'a>(header: &str, cells: impl IntoIterator<Item = &'a String>) -> f32 {
    let chars = cells
        .into_iter()
        .map(|c| c.chars().count())
        .chain([header.chars().count()])
        .max()
        .unwrap_or(0);
    (chars as f32 * 7.0 + 16.0).clamp(80.0, 320.0)
}

/// The table and what it needs to be drawn.
struct Shown {
    units: UnitSettings,
    table: Table,
    headers: Vec<String>,
    language: String,
}

impl TableSource for Shown {
    fn row_count(&self) -> usize {
        self.table.rows.len()
    }
    fn column_count(&self) -> usize {
        self.table.columns.len()
    }
    fn column(&self, index: usize) -> Option<ColumnInfo> {
        let name = self.headers.get(index)?.clone();
        let rows = self.table.rows.len().min(SIZING_ROWS);
        let cells = self.cells(0..rows, index..index + 1);
        // The amounts are nil until prices are typed in: they need room from the start.
        let money = self.table.columns.get(index)?.key == "amount";
        let least = if money { 120.0 } else { 0.0 };
        Some(ColumnInfo {
            width: column_width(&name, cells.iter().flatten()).max(least),
            name,
            sortable: false,
        })
    }
    fn cells(
        &self,
        rows: std::ops::Range<usize>,
        columns: std::ops::Range<usize>,
    ) -> Vec<Vec<String>> {
        rows.map(|r| {
            columns
                .clone()
                .map(
                    |c| match (self.table.rows.get(r), self.table.columns.get(c)) {
                        (Some(row), Some(col)) => row
                            .cells
                            .get(c)
                            .map(|cell| {
                                let separator =
                                    archbuilder_model::units::decimal_separator(&self.language);
                                cell_text(&self.units, col.measure, cell, separator)
                            })
                            .unwrap_or_default(),
                        _ => String::new(),
                    },
                )
                .collect()
        })
        .collect()
    }
    fn look(&self, row: usize, column: usize) -> CellLook {
        let look = self.table.rows.get(row).and_then(|r| r.looks.get(column));
        look.map_or_else(CellLook::default, |l| CellLook {
            text: l.text.map(tint_color),
            background: l.background.map(tint_color),
            strong: l.bold,
        })
    }
    fn sorted(&self) -> Option<Sort> {
        None
    }
    fn accepts(&self, row: usize, column: usize, _: &str) -> bool {
        self.editable(row, column)
    }
    fn editable(&self, row: usize, column: usize) -> bool {
        row < self.table.rows.len()
            && self
                .table
                .columns
                .get(column)
                .is_some_and(|c| !c.calculated && c.edit != sched::Edit::Read)
    }
}

/// The panel.
#[derive(Default)]
pub struct SchedulePanel {
    /// The schedule chosen in the panel.
    chosen: Option<ObjectId>,
    /// The schedule last selected outside the panel: it is followed when it changes.
    selected: Option<ObjectId>,
    /// The name of a schedule asked for here, to show it once it exists.
    created: Option<String>,
    /// The schedule the table window was last opened for.
    windowed: Option<ObjectId>,
    /// Whether the table window is open: it opens when another schedule is chosen.
    window_open: bool,
    /// The open settings window.
    settings: Option<Settings>,
    view: TableView,
    /// The row the elements of which were last selected.
    row: Option<usize>,
    /// Whether the next frame opens the editor of the clicked cell.
    open_editor: bool,
    /// The table of the snapshot it was derived from.
    cache: Option<(Snapshot, ObjectId, Option<Shown>)>,
}

impl SchedulePanel {
    fn shown(
        &mut self,
        snapshot: &Snapshot,
        id: ObjectId,
        localize: &dyn Localize,
        language: &str,
    ) -> Option<&Shown> {
        let fresh = self.cache.as_ref().is_some_and(|(s, i, shown)| {
            s.ptr_eq(snapshot) && *i == id && shown.as_ref().is_none_or(|s| s.language == language)
        });
        if !fresh {
            let shown = sched::all(snapshot)
                .into_iter()
                .find(|s| s.id == id)
                .and_then(|s| sched::table(snapshot, &s).ok())
                .map(|table| (archbuilder_model::spatial::unit_settings(snapshot), table))
                .map(|(units, table)| Shown {
                    units,
                    headers: table
                        .columns
                        .iter()
                        .map(|c| {
                            let name = c
                                .title
                                .clone()
                                .unwrap_or_else(|| column_name(localize, &c.key));
                            match sched::unit_of(&units, c.measure) {
                                Some(u) => format!("{name} ({})", u.symbol),
                                None => name,
                            }
                        })
                        .collect(),
                    table,
                    language: language.to_owned(),
                });
            self.cache = Some((snapshot.clone(), id, shown));
        }
        self.cache.as_ref().and_then(|(_, _, s)| s.as_ref())
    }
}

impl Panel for SchedulePanel {
    fn flush(&self) -> bool {
        true
    }

    #[allow(clippy::too_many_lines, reason = "the header, the list and the window")]
    fn show(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let Some(tab) = cx.tab.and_then(|t| cx.app.tab(t).ok()) else {
            return;
        };
        let snapshot = tab.document().snapshot();
        let all = sched::all(&snapshot);
        // A schedule selected in the project browser wins over the one chosen here.
        let selected = cx
            .view
            .as_deref()
            .and_then(|v| {
                v.selection()
                    .iter()
                    .find(|i| all.iter().any(|s| s.id == **i))
            })
            .copied();
        if selected != self.selected {
            self.selected = selected;
            if selected.is_some() {
                self.chosen = selected;
            }
        }
        if let Some(made) = self
            .created
            .as_ref()
            .and_then(|name| all.iter().find(|s| s.name == *name))
        {
            self.chosen = Some(made.id);
            self.created = None;
        }
        if !self.chosen.is_some_and(|c| all.iter().any(|s| s.id == c)) {
            self.chosen = all.first().map(|s| s.id);
        }
        let chosen = self.chosen;
        let (window_open, created) = (&mut self.window_open, &mut self.created);
        kit::header(
            ui,
            |ui| {
                let label = say(cx.localize, KEYS.message_id);
                if kit::action(ui, "keys", &label, true).clicked() {
                    crate::key_table_window::toggle();
                }
                let label = say(cx.localize, TABLE.message_id);
                let there = chosen.is_some();
                if kit::toggle(ui, "window-frame", &label, there, there && *window_open).clicked() {
                    *window_open = !*window_open;
                }
                kit::menu(ui, "plus", &say(cx.localize, ADD.message_id), |ui| {
                    for (category, message) in &NEW {
                        if ui.button(say(cx.localize, message.message_id)).clicked() {
                            let name = free_name(&all, &say(cx.localize, message.message_id));
                            // A project has one bill: asked for again, it is shown.
                            let bill = all.iter().find(|s| s.category == Category::Bill);
                            let (intent, name) = match (category, bill) {
                                (Category::Bill, Some(bill)) => {
                                    (Intent::new(BILL_CREATE), bill.name.clone())
                                }
                                (Category::Bill, None) => {
                                    (Intent::new(BILL_CREATE).with("name", name.clone()), name)
                                }
                                _ => (
                                    Intent::new(SCHEDULE_CREATE)
                                        .with("name", name.clone())
                                        .with("category", category.name()),
                                    name,
                                ),
                            };
                            *created = Some(name);
                            cx.actions.push(Action::Intent(intent));
                            ui.close();
                        }
                    }
                });
            },
            |ui| {
                let count = i64::try_from(all.len()).unwrap_or(i64::MAX);
                let count = [("count", arc_base::error::Value::Int(count))];
                let text = cx.localize.message(COUNT.message_id, &count);
                kit::line(ui, arc_ui::fonts::title(text.unwrap_or_default()));
            },
        );
        let Some(id) = self.chosen else {
            let title = say(cx.localize, NONE.message_id);
            kit::empty(ui, &title, &say(cx.localize, NONE_HINT.message_id), None);
            return;
        };
        egui::ScrollArea::vertical()
            .id_salt("ab-schedules")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for s in &all {
                    let row = Row {
                        label: &s.name,
                        icon: Some("schedule"),
                        selected: s.id == id,
                        ..Row::default()
                    };
                    if kit::row(ui, &row, |_| {}).clicked() {
                        self.chosen = Some(s.id);
                        self.window_open = true;
                    }
                }
            });
        // The table is in a window of its own, which can be dragged larger: the strip the panel
        // docks in is only a few rows high.
        if self.windowed != Some(id) {
            self.windowed = Some(id);
            self.window_open = true;
        }
        let Some(schedule) = all.iter().find(|s| s.id == id) else {
            return;
        };
        if let Some(settings) = &mut self.settings {
            let units = archbuilder_model::spatial::unit_settings(&snapshot);
            if !settings.show(ui, cx, &units, schedule) {
                self.settings = None;
            }
        }
        let mut open = self.window_open;
        egui::Window::new(schedule.name.as_str())
            .open(&mut open)
            .resizable(true)
            .default_size(egui::Vec2::new(WINDOW_WIDTH, WINDOW_HEIGHT))
            // Above the strip that holds the panel, clear of the left column.
            .default_pos(
                ui.max_rect().left_top() + egui::Vec2::new(LEFT_COLUMN, -WINDOW_HEIGHT - 40.0),
            )
            .show(ui.ctx(), |ui| self.table(ui, cx, &snapshot, schedule));
        self.window_open = open;
    }
}

/// The buttons that write the schedule `id` as a workbook and read it back.
fn workbook_buttons(ui: &mut Ui, cx: &mut PanelContext<'_>, id: ObjectId, table: &sched::Table) {
    let edits = table.columns.iter().any(|c| c.edit != sched::Edit::Read);
    let buttons = [
        (
            "export-data",
            SAVE_XLSX,
            archbuilder_io::xlsx::SCHEDULE_EXPORT_XLSX,
            true,
        ),
        (
            "import-data",
            LOAD_XLSX,
            archbuilder_io::xlsx::SCHEDULE_IMPORT_XLSX,
            edits,
        ),
    ];
    for (icon, message, command, shown) in buttons {
        let label = say(cx.localize, message.message_id);
        if shown && kit::action(ui, icon, &label, true).clicked() {
            cx.actions.push(Action::Intent(
                Intent::new(command).with("schedule", id.to_string()),
            ));
        }
    }
}

impl SchedulePanel {
    /// The table of the schedule `id`, editable in place.
    fn table(
        &mut self,
        ui: &mut Ui,
        cx: &mut PanelContext<'_>,
        snapshot: &Snapshot,
        schedule: &Schedule,
    ) {
        let id = schedule.id;
        let localize = cx.localize;
        let language = cx.language.to_owned();
        // The settings come first: they also repair a schedule that has no table.
        let label = say(localize, schedule_settings::TITLE.message_id);
        let mut settings = false;
        let mut button =
            |ui: &mut Ui| settings = kit::action(ui, "settings", &label, true).clicked();
        if self.shown(snapshot, id, localize, &language).is_none() {
            button(ui);
            if settings {
                self.settings = Some(Settings::new(schedule));
            }
            return;
        }
        let Some((_, _, Some(shown))) = self.cache.as_ref() else {
            return;
        };
        let totals = shown.table.total.count;
        let units = shown.units;
        let table = shown.table.clone();
        let current = self.view.cursor().and_then(|c| table.rows.get(c.row));
        ui.horizontal(|ui| {
            kit::muted(ui, format!("{}: {totals}", say(localize, TOTAL.message_id)));
            button(ui);
            if table.category == Category::Bill && bill_buttons(ui, cx, current) {
                // The rows move: a kept cursor would stand on another item.
                self.view = TableView::default();
            }
            workbook_buttons(ui, cx, id, &table);
        });
        if settings {
            self.settings = Some(Settings::new(schedule));
        }
        let separator = archbuilder_model::units::decimal_separator(&language);
        self.view.language = language;
        self.view.edit = Some("archbuilder.schedule.edit".to_owned());
        let commands = TableCommands {
            sort: String::new(),
            paste: String::new(),
        };
        let Some((_, _, Some(source))) = self.cache.as_ref() else {
            return;
        };
        // A click on a cell makes it a text field at once: typing, Ctrl+A and the other editing
        // keys then belong to it, not to the model. The table opens its editor on F2.
        if std::mem::take(&mut self.open_editor) {
            ui.input_mut(|i| {
                i.events.push(egui::Event::Key {
                    key: egui::Key::F2,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
            });
        }
        let top = ui.cursor().top() + ui.spacing().interact_size.y;
        let intent = self.view.show(ui, source, &commands, localize);
        let below_header = ui
            .input(|i| {
                i.pointer
                    .primary_clicked()
                    .then(|| i.pointer.interact_pos().filter(|_| !i.modifiers.shift))
                    .flatten()
            })
            .is_some_and(|p| p.y > top && ui.min_rect().contains(p));
        if below_header && !self.view.is_editing() && self.view.cursor().is_some() {
            self.open_editor = true;
            ui.ctx().request_repaint();
        }
        if let Some(intent) = intent
            && intent.command == "archbuilder.schedule.edit"
        {
            let edit = edited(&intent, |r, c, text| {
                edit_intent(&units, id, &table, r, c, text, separator)
            });
            cx.actions.extend(edit.map(Action::Intent));
        }
        // Moving to another row selects its elements.
        let row = self.view.cursor().map(|c| c.row);
        if row != self.row {
            self.row = row;
            if let Some(row) = row.filter(|r| *r < table.rows.len()) {
                cx.actions.push(Action::Intent(
                    Intent::new(SCHEDULE_SELECT)
                        .with("schedule", id.to_string())
                        .with("row", row),
                ));
            }
        }
    }
}

/// The buttons that add a work item to the bill of quantities and delete the one of the row
/// `current`; whether one was clicked.
fn bill_buttons(ui: &mut Ui, cx: &mut PanelContext<'_>, current: Option<&sched::Row>) -> bool {
    let label = say(cx.localize, ITEM_ADD.message_id);
    let added = kit::action(ui, "plus", &label, true).clicked();
    if added {
        cx.actions.push(Action::Intent(Intent::new(WORK_ITEM_SAVE)));
    }
    let label = say(cx.localize, PRICES.message_id);
    let library = kit::action(ui, "prices", &label, true).clicked();
    if library {
        crate::price_window::toggle();
    }
    let label = say(cx.localize, ITEM_DELETE.message_id);
    let button = kit::action(ui, "delete", &label, current.is_some());
    if let Some(row) = current.filter(|_| button.clicked()) {
        cx.actions.push(Action::Intent(
            Intent::new(WORK_ITEM_DELETE).with("items", arc_ui::object_list(&row.elements)),
        ));
    }
    added || library || button.clicked()
}

/// What `edit` makes of the row, the column and the text of an edited cell.
fn edited(
    intent: &Intent,
    edit: impl FnOnce(usize, usize, &str) -> Option<Intent>,
) -> Option<Intent> {
    let at = |k: &str| usize::try_from(intent.params.get(k)?.as_u64()?).ok();
    let text = intent.params.get("value").and_then(|v| v.as_str());
    edit(at("row")?, at("column")?, text.unwrap_or_default())
}

/// The first name `base`, `base 2`, ... that no schedule has.
fn free_name(all: &[sched::Schedule], base: &str) -> String {
    (1..)
        .take(10_000)
        .map(|n| {
            if n == 1 {
                base.to_owned()
            } else {
                format!("{base} {n}")
            }
        })
        .find(|name| {
            !all.iter()
                .any(|s| archbuilder_model::names::same(&s.name, name))
        })
        .unwrap_or_else(|| base.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_made_free() {
        let mut all = vec![sched::Schedule::new("Doors", Category::Doors)];
        assert_eq!(free_name(&all, "Doors"), "Doors 2");
        all.push(sched::Schedule::new("doors 2", Category::Doors));
        assert_eq!(free_name(&all, "Doors"), "Doors 3");
        assert_eq!(free_name(&all, "Rooms"), "Rooms");
    }

    #[test]
    fn a_column_is_as_wide_as_its_longest_text_within_bounds() {
        let texts = ["Door 1".to_owned(), "Single 900 \u{d7} 2100".to_owned()];
        assert!(column_width("Type", &texts) >= 17.0 * 7.0);
        assert!((column_width("Mark", &texts[..1]) - 80.0).abs() < 1e-6);
        let long = ["x".repeat(500)];
        assert!((column_width("Type", &long) - 320.0).abs() < 1e-6);
    }

    #[test]
    fn a_turkish_width_reads_and_shows_a_decimal_comma() {
        let units = UnitSettings::default();
        let table = Table {
            name: "Doors".to_owned(),
            category: Category::Doors,
            columns: vec![sched::TableColumn {
                key: "width".to_owned(),
                title: None,
                measure: Measure::Length,
                edit: sched::Edit::Field("width"),
                calculated: false,
                sum: false,
            }],
            rows: vec![sched::Row {
                elements: Vec::new(),
                group: None,
                cells: vec![Cell::Number(0.9)],
                looks: Vec::new(),
            }],
            groups: Vec::new(),
            total: sched::Totals {
                group: None,
                count: 1,
                sums: vec![None],
            },
        };
        let id = <ObjectId as arc_base::id::Identifier>::from_u128(1);
        let intent = edit_intent(&units, id, &table, 0, 0, "1,2", ',');
        assert_eq!(
            intent.and_then(|i| i.params.get("value").and_then(serde_json::Value::as_f64)),
            Some(1.2)
        );
        assert!(cell_text(&units, Measure::Length, &Cell::Number(0.9), ',').starts_with("0,9"));
    }
}
