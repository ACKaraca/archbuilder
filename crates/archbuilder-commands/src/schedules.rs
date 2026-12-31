//! The commands of schedules (saved tables of doors, windows, rooms or walls, see
//! [`archbuilder_model::schedule`]): `archbuilder.schedule.create`, `update`, `delete`,
//! `set_cell` (the two-way edit of one column of some elements), `table` (the derived rows, cells
//! and totals), `select` (the elements of a row become the selection) and `export_csv`.
//!
//! `create`, `update`, `delete` and `set_cell` are each one transaction, so one undo step; the
//! others read. A schedule is named by its identifier or its name.

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::Snapshot;
use archbuilder_model::element_type as et;
use archbuilder_model::expr::DataType;
use archbuilder_model::schedule::{self as sched, Category, Edit, Field, Look, Rule, Schedule};
use archbuilder_model::sheet::{self, Item, ItemKind, Sheet};
use archbuilder_model::sheet_layout as layout;
use archbuilder_model::types::{self, SCHEDULE};
use archbuilder_model::{names, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::codes;
use crate::structure::{
    SelectMode, SelectObjects, SetProperty, create, ensure_valid, expect, select_objects,
    set_property,
};

/// The identifier of the create command.
pub const SCHEDULE_CREATE: &str = "archbuilder.schedule.create";
/// The identifier of the update command.
pub const SCHEDULE_UPDATE: &str = "archbuilder.schedule.update";
/// The identifier of the delete command.
pub const SCHEDULE_DELETE: &str = "archbuilder.schedule.delete";
/// The identifier of the cell edit command.
pub const SCHEDULE_SET_CELL: &str = "archbuilder.schedule.set_cell";
/// The identifier of the table command.
pub const SCHEDULE_TABLE: &str = "archbuilder.schedule.table";
/// The identifier of the row selection command.
pub const SCHEDULE_SELECT: &str = "archbuilder.schedule.select";
/// The identifier of the CSV export command.
pub const SCHEDULE_EXPORT_CSV: &str = "archbuilder.schedule.export_csv";

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// The elements a schedule lists, as a parameter.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CategoryParam {
    /// Doors.
    Doors,
    /// Windows.
    Windows,
    /// Rooms.
    Rooms,
    /// Walls.
    Walls,
    /// Areas of area schemes.
    Areas,
    /// Electrical circuits.
    Circuits,
    /// Structural columns.
    StructuralColumns,
    /// Beams and braces.
    Framing,
    /// Reinforcement sets.
    Rebar,
    /// Floors.
    Floors,
    /// Roofs drawn by their footprint.
    Roofs,
    /// Ceilings.
    Ceilings,
    /// Stairs.
    Stairs,
    /// Ramps.
    Ramps,
    /// Railings.
    Railings,
    /// Components.
    Components,
    /// Foundations.
    Foundations,
    /// Ducts, pipes and trays.
    Runs,
    /// The material takeoff.
    Materials,
    /// Concept masses.
    Masses,
    /// The sheets.
    Sheets,
    /// The plans, sections, elevations and 3D views.
    Views,
    /// The revisions.
    Revisions,
    /// The members of selection sets.
    Members,
    /// The bending schedule of the reinforcing bars.
    BarList,
    /// The steel connections.
    Connections,
    /// The work items of the bill of quantities.
    Bill,
    /// The parts of ducts, pipes and trays with their marks.
    RunParts,
    /// The bars pipes, trays and conduits are cut from.
    CutList,
    /// The finishes of the rooms with their amounts.
    Finishes,
    /// The hangers of ducts, pipes and trays with their rods and loads.
    Hangers,
    /// What the unit prices are made of.
    PriceAnalysis,
    /// The labor, the materials and the machines the bill needs.
    Resources,
    /// The interim payments work by work.
    Payments,
    /// The formwork of concrete and the scaffolds.
    Formwork,
    /// The tiles of rooms and the panels of ceilings.
    Tiles,
    /// The members of frames, beam systems and trusses by length.
    MemberCuts,
    /// The panels of masses.
    Panels,
}

impl From<CategoryParam> for Category {
    fn from(c: CategoryParam) -> Self {
        match c {
            CategoryParam::Doors => Self::Doors,
            CategoryParam::Windows => Self::Windows,
            CategoryParam::Rooms => Self::Rooms,
            CategoryParam::Walls => Self::Walls,
            CategoryParam::Areas => Self::Areas,
            CategoryParam::Circuits => Self::Circuits,
            CategoryParam::StructuralColumns => Self::StructuralColumns,
            CategoryParam::Framing => Self::Framing,
            CategoryParam::Rebar => Self::Rebar,
            CategoryParam::Floors => Self::Floors,
            CategoryParam::Roofs => Self::Roofs,
            CategoryParam::Ceilings => Self::Ceilings,
            CategoryParam::Stairs => Self::Stairs,
            CategoryParam::Ramps => Self::Ramps,
            CategoryParam::Railings => Self::Railings,
            CategoryParam::Components => Self::Components,
            CategoryParam::Foundations => Self::Foundations,
            CategoryParam::Runs => Self::Runs,
            CategoryParam::Materials => Self::Materials,
            CategoryParam::Masses => Self::Masses,
            CategoryParam::Sheets => Self::Sheets,
            CategoryParam::Views => Self::Views,
            CategoryParam::Revisions => Self::Revisions,
            CategoryParam::MemberCuts => Self::MemberCuts,
            CategoryParam::Panels => Self::Panels,
            CategoryParam::BarList => Self::BarList,
            CategoryParam::Connections => Self::Connections,
            CategoryParam::Bill => Self::Bill,
            CategoryParam::RunParts => Self::RunParts,
            CategoryParam::CutList => Self::CutList,
            CategoryParam::Finishes => Self::Finishes,
            CategoryParam::Hangers => Self::Hangers,
            CategoryParam::PriceAnalysis => Self::PriceAnalysis,
            CategoryParam::Resources => Self::Resources,
            CategoryParam::Payments => Self::Payments,
            CategoryParam::Formwork => Self::Formwork,
            CategoryParam::Tiles => Self::Tiles,
            CategoryParam::Members => Self::Members,
        }
    }
}

/// The result type of a calculated field.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ResultParam {
    /// A number.
    Number,
    /// A text.
    Text,
    /// A truth value.
    Boolean,
}

/// A column: the key of a built-in field of the category, or a calculated field.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum FieldParam {
    /// A built-in field by its key.
    Key(String),
    /// A calculated field: its key (a formula identifier), the formula over the other fields'
    /// keys, and its result type (a number by default).
    Calculated {
        /// The key and heading.
        key: String,
        /// The formula, in the bounded expression language.
        formula: String,
        /// The result type.
        #[serde(default)]
        result: Option<ResultParam>,
    },
}

impl From<FieldParam> for Field {
    fn from(f: FieldParam) -> Self {
        match f {
            FieldParam::Key(k) => Self::built_in(&k),
            FieldParam::Calculated {
                key,
                formula,
                result,
            } => Self::calculated(
                &key,
                formula.trim(),
                match result {
                    None | Some(ResultParam::Number) => DataType::Number,
                    Some(ResultParam::Text) => DataType::Text,
                    Some(ResultParam::Boolean) => DataType::Boolean,
                },
            ),
        }
    }
}

/// A color rule: rows for which `when` is true stand out.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RuleParam {
    /// A formula over the fields' keys, in meters and square meters: `area < 9`.
    #[schemars(length(min = 1, max = 2048))]
    pub when: String,
    /// The key of the column that is colored; the whole row by default.
    #[serde(default)]
    pub column: Option<String>,
    /// The color of the text, `#rrggbb`.
    #[serde(default)]
    pub text: Option<String>,
    /// The color behind the text, `#rrggbb`.
    #[serde(default)]
    pub background: Option<String>,
    /// Bold text.
    #[serde(default)]
    pub bold: bool,
}

fn rules_of(rules: Vec<RuleParam>) -> Result<Vec<Rule>> {
    let color = |text: Option<String>| {
        text.filter(|t| !t.is_empty())
            .map(|t| crate::material::parse_color(&t))
            .transpose()
    };
    rules
        .into_iter()
        .map(|r| {
            Ok(Rule {
                when: r.when.trim().to_owned(),
                column: r.column.filter(|c| !c.is_empty()),
                look: Look {
                    text: color(r.text)?,
                    background: color(r.background)?,
                    bold: r.bold,
                },
            })
        })
        .collect()
}

/// Parameters of `archbuilder.schedule.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateSchedule {
    /// The name; unused by the other schedules.
    #[schemars(length(min = 1, max = 256))]
    pub name: String,
    /// The elements listed.
    pub category: CategoryParam,
    /// The columns; the category's default fields when absent.
    #[serde(default)]
    #[schemars(length(max = 64))]
    pub fields: Option<Vec<FieldParam>>,
    /// The filter: a formula over the fields' keys that is true for the elements listed.
    #[serde(default)]
    #[schemars(length(max = 2048))]
    pub filter: Option<String>,
    /// The sort keys, a leading `-` for descending.
    #[serde(default)]
    #[schemars(length(max = 8))]
    pub sort: Option<Vec<String>>,
    /// The key of the field the rows are grouped by, with totals per group.
    #[serde(default)]
    pub group: Option<String>,
    /// One row per element (the default), else equal rows are aggregated with a count.
    #[serde(default)]
    pub itemized: Option<bool>,
    /// The color rules, in order; a later one wins. An empty list takes them away.
    #[serde(default)]
    #[schemars(length(max = 32))]
    pub rules: Option<Vec<RuleParam>>,
    /// The key of the field whose values become columns, such as `storey`; an empty text goes
    /// back to a list.
    #[serde(default)]
    pub across: Option<String>,
    /// The key of the column summed under each of those values; the elements are counted without
    /// one. An empty text counts again.
    #[serde(default)]
    pub across_sum: Option<String>,
}

/// What `archbuilder.schedule.create` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ScheduleMade {
    /// The schedule.
    pub schedule: IdParam,
}

/// The identifier of the command that puts schedules on as many sheets as they need.
pub const SCHEDULE_PLACE_ALL: &str = "archbuilder.schedule.place_all";

/// One list of `archbuilder.schedule.place_all`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListToPlace {
    /// The name of the new schedule.
    #[schemars(length(min = 1, max = 256))]
    pub name: String,
    /// The elements listed.
    pub category: CategoryParam,
    /// Only the elements of the building of this name (doors, windows and rooms).
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub building: Option<String>,
}

/// Parameters of `archbuilder.schedule.place_all`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlaceAll {
    /// The lists, in the order they are placed; one without a row is not made.
    #[schemars(length(min = 1, max = 64))]
    pub lists: Vec<ListToPlace>,
    /// The name of the sheets.
    #[schemars(length(max = 256))]
    pub sheet_name: String,
    /// What a sheet number starts with (`A-`).
    #[schemars(length(min = 1, max = 16))]
    pub prefix: String,
    /// The first sheet number after the prefix; numbers that are taken are passed over.
    #[schemars(range(max = 100000))]
    pub first: u32,
}

/// What `archbuilder.schedule.place_all` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SchedulesPlaced {
    /// The new sheets.
    pub sheets: Vec<IdParam>,
    /// The new schedules.
    pub schedules: Vec<IdParam>,
}

/// The lists as items on a `paper` sheet with the width each is drawn with, and the room there is.
type Measured = ([f64; 2], Vec<(Item, f64)>);

/// The size of each of `lists` as drawn in columns as tall as `paper` takes above the title block.
fn measure(snapshot: &Snapshot, lists: &[ObjectId], paper: &str) -> Result<Measured> {
    let (width, height) =
        sheet::paper(paper).ok_or_else(|| Error::new(codes::SHEET_SIZE_INVALID))?;
    let room = [
        width - 2.0 * (layout::BORDER + AROUND),
        height - 2.0 * (layout::BORDER + AROUND) - layout::BLOCK_HEIGHT,
    ];
    let lists = lists.iter().map(|id| {
        let item = Item {
            file: None,
            kind: ItemKind::Schedule,
            x: layout::BORDER + AROUND,
            y: height - layout::BORDER - AROUND,
            schedule: Some(*id),
            viewport: None,
            size: room[1],
            order: 0,
        };
        let [x0, _, x1, _] = layout::extent(snapshot, &item);
        (item, x1 - x0)
    });
    Ok((room, lists.collect()))
}

/// The room around the lists and between them, in millimeters.
const AROUND: f64 = 8.0;

#[allow(clippy::too_many_lines, reason = "one block per step of the layout")]
fn place_all(ctx: &mut Context<'_>, p: PlaceAll) -> Result<SchedulesPlaced> {
    let owner = project(ctx)?;
    let mut out = SchedulesPlaced {
        sheets: Vec::new(),
        schedules: Vec::new(),
    };
    let mut made = Vec::new();
    for list in p.lists {
        let mut s = Schedule::new(&list.name, list.category.into());
        s.filter = list
            .building
            .map(|b| format!("building == \"{}\"", b.replace(['\\', '"'], "")));
        if sched::table(ctx.snapshot(), &s)?.rows.is_empty() {
            continue;
        }
        let id = create(ctx, SCHEDULE, Some(owner), s.values())?;
        out.schedules.push(IdParam(id));
        made.push(id);
    }
    if made.is_empty() {
        return Ok(out);
    }
    // The smallest paper that takes all on one sheet, else the smallest that takes each list.
    let total = |lists: &[(Item, f64)]| lists.iter().map(|(_, w)| w + AROUND).sum::<f64>() - AROUND;
    let widest = |lists: &[(Item, f64)]| lists.iter().fold(0.0_f64, |m, (_, w)| m.max(*w));
    let mut chosen = None;
    for paper in ["A3", "A2", "A1"] {
        let (room, lists) = measure(ctx.snapshot(), &made, paper)?;
        if total(&lists) <= room[0] {
            chosen = Some((paper, room, lists));
            break;
        }
    }
    if chosen.is_none() {
        for paper in ["A2", "A1", "A0"] {
            let (room, lists) = measure(ctx.snapshot(), &made, paper)?;
            if widest(&lists) <= room[0] || paper == "A0" {
                chosen = Some((paper, room, lists));
                break;
            }
        }
    }
    let Some((paper, room, lists)) = chosen else {
        return Ok(out);
    };
    let taken: Vec<String> = spatial::objects(ctx.snapshot(), types::SHEET)
        .iter()
        .filter_map(|o| Sheet::from_values(&o.values).map(|s| s.number))
        .collect();
    let mut number = p.first;
    let (mut used, mut order) = (0.0, 0);
    // shortcut: a list wider than an A0 sheet runs off it; split it by storey when one does.
    for (mut item, width) in lists {
        if out.sheets.is_empty() || used + width > room[0] {
            while taken.iter().any(|t| *t == format!("{}{number}", p.prefix)) {
                number += 1;
            }
            let sheet = crate::sheet::make(
                ctx,
                crate::sheet::CreateSheet {
                    number: format!("{}{number}", p.prefix),
                    name: Some(p.sheet_name.clone()),
                    paper: Some(paper.to_owned()),
                    width: None,
                    height: None,
                    portrait: false,
                    date: None,
                },
            )?;
            out.sheets.push(sheet.sheet);
            number += 1;
            (used, order) = (0.0, 0);
        }
        item.x += used;
        item.order = order;
        let on = out.sheets.last().map(|s| s.0);
        create(ctx, types::SHEET_ITEM, on, item.values())?;
        used += width + AROUND;
        order += 1;
    }
    ensure_valid(ctx)?;
    Ok(out)
}

/// Parameters of `archbuilder.schedule.update`; only the given settings change.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateSchedule {
    /// The schedule, by identifier or name.
    pub schedule: String,
    /// The new name.
    #[serde(default)]
    #[schemars(length(min = 1, max = 256))]
    pub name: Option<String>,
    /// The columns.
    #[serde(default)]
    #[schemars(length(max = 64))]
    pub fields: Option<Vec<FieldParam>>,
    /// The filter; an empty text lists every element.
    #[serde(default)]
    #[schemars(length(max = 2048))]
    pub filter: Option<String>,
    /// The sort keys; an empty list clears the sort.
    #[serde(default)]
    #[schemars(length(max = 8))]
    pub sort: Option<Vec<String>>,
    /// The grouping field; an empty text clears the grouping.
    #[serde(default)]
    pub group: Option<String>,
    /// Itemized or aggregated.
    #[serde(default)]
    pub itemized: Option<bool>,
    /// The color rules, in order; a later one wins. An empty list takes them away.
    #[serde(default)]
    #[schemars(length(max = 32))]
    pub rules: Option<Vec<RuleParam>>,
    /// The key of the field whose values become columns, such as `storey`; an empty text goes
    /// back to a list.
    #[serde(default)]
    pub across: Option<String>,
    /// The key of the column summed under each of those values; the elements are counted without
    /// one. An empty text counts again.
    #[serde(default)]
    pub across_sum: Option<String>,
}

/// Parameters of `archbuilder.schedule.delete`, `table` and `export_csv`'s reading half.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteSchedule {
    /// The schedule, by identifier or name.
    pub schedule: String,
}

/// Parameters of `archbuilder.schedule.set_cell`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetCell {
    /// The schedule, by identifier or name.
    pub schedule: String,
    /// The elements of the row (an aggregated row has several).
    #[schemars(length(min = 1, max = 100000))]
    pub elements: Vec<IdParam>,
    /// The key of the column.
    pub column: String,
    /// The value as `archbuilder.property.set` takes it: a text, a number in meters or a name.
    pub value: serde_json::Value,
}

/// What `archbuilder.schedule.set_cell` returns.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct CellSet {
    /// How many elements changed: those named when the value belongs to each element, and every
    /// element of the type when the value belongs to the type.
    pub changed: usize,
    /// The types that were edited, when the value belongs to the type.
    pub types: Vec<IdParam>,
}

/// Parameters of `archbuilder.schedule.select`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SelectRow {
    /// The schedule, by identifier or name.
    pub schedule: String,
    /// The row, counted from zero in the order of `archbuilder.schedule.table`.
    pub row: usize,
    /// The combination with the selection; the elements replace it by default.
    #[serde(default)]
    pub mode: SelectMode,
}

/// Parameters of `archbuilder.schedule.export_csv`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportCsv {
    /// The schedule, by identifier or name.
    pub schedule: String,
    /// The file to write, inside the session's write roots; without it the CSV text is returned.
    #[serde(default)]
    #[schemars(length(min = 1, max = 4095))]
    pub path: Option<String>,
}

/// What `archbuilder.schedule.export_csv` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CsvExported {
    /// The name of the file written, without its directory.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The rows written, without the header and the totals.
    pub rows: usize,
    /// The bytes of the CSV.
    pub bytes: usize,
    /// The CSV text, when no path was given.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub csv: Option<String>,
}

/// The schedule a parameter names: an identifier, else a name compared by the folded form.
fn resolve(ctx: &Context<'_>, reference: &str) -> Result<Schedule> {
    let snapshot = ctx.snapshot();
    if let Ok(id) = reference.trim().parse::<ObjectId>() {
        let object = expect(snapshot, id, SCHEDULE)?;
        return Ok(Schedule::of(&object));
    }
    sched::all(snapshot)
        .into_iter()
        .find(|s| names::same(&s.name, reference))
        .ok_or_else(|| Error::new(codes::SCHEDULE_UNKNOWN).with_arg("name", reference.trim()))
}

fn project(ctx: &Context<'_>) -> Result<ObjectId> {
    spatial::project(ctx.snapshot())
        .map(|p| p.id)
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))
}

fn make(ctx: &mut Context<'_>, p: CreateSchedule) -> Result<ScheduleMade> {
    let owner = project(ctx)?;
    let mut s = Schedule::new(&p.name, p.category.into());
    if let Some(fields) = p.fields {
        s.fields = fields.into_iter().map(Field::from).collect();
    }
    s.filter = p
        .filter
        .map(|f| f.trim().to_owned())
        .filter(|f| !f.is_empty());
    s.sort = p.sort.unwrap_or_default();
    s.group = p.group.filter(|g| !g.is_empty());
    s.itemized = p.itemized.unwrap_or(true);
    s.rules = rules_of(p.rules.unwrap_or_default())?;
    s.across = p.across.filter(|k| !k.is_empty());
    s.across_sum = p.across_sum.filter(|k| !k.is_empty());
    let id = create(ctx, SCHEDULE, Some(owner), s.values())?;
    ensure_valid(ctx)?;
    Ok(ScheduleMade {
        schedule: IdParam(id),
    })
}

fn update(ctx: &mut Context<'_>, p: UpdateSchedule) -> Result<ScheduleMade> {
    let mut s = resolve(ctx, &p.schedule)?;
    let recomputed = p.rules.is_some() || p.fields.is_some() || p.filter.is_some();
    if let Some(name) = p.name {
        s.name = name.trim().to_owned();
    }
    if let Some(fields) = p.fields {
        s.fields = fields.into_iter().map(Field::from).collect();
    }
    if let Some(filter) = p.filter {
        s.filter = Some(filter.trim().to_owned()).filter(|f| !f.is_empty());
    }
    if let Some(sort) = p.sort {
        s.sort = sort;
    }
    if let Some(group) = p.group {
        s.group = Some(group).filter(|g| !g.is_empty());
    }
    if let Some(itemized) = p.itemized {
        s.itemized = itemized;
    }
    if let Some(rules) = p.rules {
        s.rules = rules_of(rules)?;
    }
    if let Some(across) = p.across {
        s.across = Some(across).filter(|k| !k.is_empty());
    }
    if let Some(sum) = p.across_sum {
        s.across_sum = Some(sum).filter(|k| !k.is_empty());
    }
    if recomputed {
        // A filter or a rule that no row can answer would leave the table empty.
        sched::table(ctx.snapshot(), &s)?;
    }
    let values = s.values();
    let txn = ctx.txn()?;
    for (i, value) in values.into_iter().enumerate() {
        let name = match i {
            sched::field::NAME => "name",
            sched::field::FIELDS => "fields",
            sched::field::FILTER => "filter",
            sched::field::SORT => "sort",
            sched::field::GROUP => "group",
            sched::field::ITEMIZED => "itemized",
            sched::field::RULES => "rules",
            sched::field::ACROSS => "across",
            sched::field::ACROSS_SUM => "across_sum",
            _ => continue,
        };
        txn.modify(s.id, arc_doc::FieldPath::new(name), value)?;
    }
    ensure_valid(ctx)?;
    Ok(ScheduleMade {
        schedule: IdParam(s.id),
    })
}

fn delete(ctx: &mut Context<'_>, p: DeleteSchedule) -> Result<()> {
    let s = resolve(ctx, &p.schedule)?;
    let limits = *ctx.limits();
    let txn = ctx.txn()?;
    txn.delete(s.id)?;
    txn.apply_delete_rules(&limits)?;
    ensure_valid(ctx)
}

/// The table of the schedule `reference`.
/// The table of the schedule named or identified by `schedule`.
///
/// # Errors
/// The schedule is not in the document, or its table cannot be derived.
pub fn table_of(ctx: &Context<'_>, reference: &str) -> Result<sched::Table> {
    sched::table(ctx.snapshot(), &resolve(ctx, reference)?)
}

fn cell_json(cell: &sched::Cell) -> serde_json::Value {
    match cell {
        sched::Cell::Empty => serde_json::Value::Null,
        sched::Cell::Text(t) => json!(t),
        sched::Cell::Number(v) => json!(v),
        sched::Cell::Bool(b) => json!(b),
        sched::Cell::Error(e) => json!({ "error": e }),
        sched::Cell::Shape(points) => json!({ "line": points }),
    }
}

fn measure_name(m: sched::Measure) -> &'static str {
    match m {
        sched::Measure::Text => "text",
        sched::Measure::Length => "length",
        sched::Measure::Area => "area",
        sched::Measure::Volume => "volume",
        sched::Measure::Count => "count",
        sched::Measure::Number => "number",
        sched::Measure::Bool => "boolean",
    }
}

fn totals_json(t: &sched::Totals) -> serde_json::Value {
    json!({ "group": t.group, "count": t.count, "sums": t.sums })
}

/// The table as the command returns it: columns, rows with the elements of each, group totals
/// and the total.
fn table_json(table: &sched::Table) -> serde_json::Value {
    json!({
        "name": table.name,
        "category": table.category.name(),
        "columns": table.columns.iter().map(|c| json!({
            "key": c.key,
            "measure": measure_name(c.measure),
            "editable": !c.calculated && c.edit != Edit::Read,
            "calculated": c.calculated,
        })).collect::<Vec<_>>(),
        "rows": table.rows.iter().map(|r| json!({
            "elements": r.elements.iter().map(ToString::to_string).collect::<Vec<_>>(),
            "group": r.group,
            "cells": r.cells.iter().map(cell_json).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "groups": table.groups.iter().map(totals_json).collect::<Vec<_>>(),
        "total": totals_json(&table.total),
    })
}

fn table(ctx: &mut Context<'_>, p: DeleteSchedule) -> Result<serde_json::Value> {
    Ok(table_json(&table_of(ctx, &p.schedule)?))
}

fn select_row(ctx: &mut Context<'_>, p: SelectRow) -> Result<()> {
    let table = table_of(ctx, &p.schedule)?;
    let row = table.rows.get(p.row).ok_or_else(|| {
        Error::new(codes::SCHEDULE_ROW_UNKNOWN)
            .with_arg("row", i64::try_from(p.row).unwrap_or(i64::MAX))
    })?;
    // A row of the bill shows what it measures.
    let elements = if table.category == sched::Category::Bill {
        archbuilder_model::work_item::lines(ctx.snapshot())
            .into_iter()
            .filter(|l| row.elements.contains(&l.id))
            .flat_map(|l| l.elements)
            .collect()
    } else {
        row.elements.clone()
    };
    select_objects(
        ctx,
        SelectObjects {
            objects: elements.into_iter().map(IdParam).collect(),
            mode: p.mode,
            gesture: None,
        },
    )
}

fn export_csv(ctx: &mut Context<'_>, p: ExportCsv) -> Result<CsvExported> {
    ctx.checkpoint()?;
    let table = table_of(ctx, &p.schedule)?;
    let units = archbuilder_model::spatial::unit_settings(ctx.snapshot());
    let language = ctx
        .setting(crate::structure::LANGUAGE_SETTING)
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default();
    let text = sched::csv(&table, &units, &language);
    let (rows, bytes) = (table.rows.len(), text.len());
    let Some(path) = p.path else {
        return Ok(CsvExported {
            file: None,
            rows,
            bytes,
            csv: Some(text),
        });
    };
    let path = std::path::Path::new(&path);
    crate::export_file::write(ctx, path, text.as_bytes())?;
    Ok(CsvExported {
        file: path.file_name().and_then(|n| n.to_str()).map(str::to_owned),
        rows,
        bytes,
        csv: None,
    })
}

/// The type parameters a door or window type takes from a schedule column.
fn type_field(field: &str) -> bool {
    matches!(field, "width" | "height" | "frame_width" | "frame_depth")
}

/// Sets one cell of a schedule.
///
/// # Errors
/// `ab.cmd.schedule_cell_derived` and `ab.cmd.schedule_cell_computed` for a column that is worked
/// out; the errors of the edit of the element or its type.
pub fn set_cell(ctx: &mut Context<'_>, p: SetCell) -> Result<CellSet> {
    let s = resolve(ctx, &p.schedule)?;
    let field = s.fields.iter().find(|f| f.key == p.column).ok_or_else(|| {
        Error::new(archbuilder_model::error::codes::SCHEDULE_FIELD_UNKNOWN)
            .with_arg("field", p.column.as_str())
    })?;
    if field.calculated.is_some() {
        return Err(Error::new(codes::SCHEDULE_CELL_COMPUTED).with_arg("column", p.column.as_str()));
    }
    let ids: Vec<ObjectId> = p.elements.iter().map(|e| e.0).collect();
    let out = set_values(ctx, s.category, &ids, &p.column, &p.value)?;
    ensure_valid(ctx)?;
    Ok(out)
}

/// Sets the column `column` of a schedule of `category` for `elements`; the caller checks the model.
///
/// # Errors
/// `ab.cmd.schedule_cell_derived` for a column that is worked out; the errors of the edit.
pub(crate) fn set_values(
    ctx: &mut Context<'_>,
    category: sched::Category,
    elements: &[ObjectId],
    column: &str,
    value: &serde_json::Value,
) -> Result<CellSet> {
    let edit = sched::column(category, column).map_or(Edit::Read, |c| c.edit);
    let Edit::Field(name) = edit else {
        return Err(Error::new(codes::SCHEDULE_CELL_DERIVED).with_arg("column", column));
    };
    if category == sched::Category::Bill {
        for id in elements {
            crate::work_item::set_cell(ctx, *id, name, value)?;
        }
        return Ok(CellSet {
            changed: elements.len(),
            types: Vec::new(),
        });
    }
    let kind = sched::type_kind(category);
    let mut out = CellSet::default();
    let mut handled: Vec<ObjectId> = Vec::new();
    for &id in elements {
        let object = spatial::get(ctx.snapshot(), id)
            .filter(|_| {
                spatial::type_of(ctx.snapshot(), id).is_some_and(|key| category.lists(&key))
            })
            .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        // A value the type decides is edited on the type, once for all the elements that share it.
        let type_id = kind
            .filter(|k| et::is_copied(*k, name))
            .and_then(|k| et::type_id(k, &object.values))
            .filter(|t| spatial::get(ctx.snapshot(), *t).is_some());
        if let Some(t) = type_id {
            if !type_field(name) {
                return Err(Error::new(codes::SCHEDULE_CELL_DERIVED).with_arg("column", column));
            }
            if handled.contains(&t) {
                continue;
            }
            handled.push(t);
            let params = serde_json::from_value(json!({ "type": t.to_string(), name: value }))
                .map_err(|_| Error::new(codes::VALUE_INVALID))?;
            let done = crate::element_type::set_type(ctx, params)?;
            out.changed += done.instances;
            out.types.push(IdParam(t));
        } else {
            set_property(
                ctx,
                SetProperty {
                    objects: vec![IdParam(id)],
                    field: name.to_owned(),
                    value: value.clone(),
                    change: None,
                },
            )?;
            out.changed += 1;
        }
    }
    Ok(out)
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(spec(
        SCHEDULE_CREATE,
        Msg {
            message_id: "ab-cmd-schedule-create-label",
        },
        Msg {
            message_id: "ab-cmd-schedule-create-description",
        },
        make,
    ))?;
    registry.register(spec(
        SCHEDULE_PLACE_ALL,
        Msg {
            message_id: "ab-cmd-schedule-place-all-label",
        },
        Msg {
            message_id: "ab-cmd-schedule-place-all-description",
        },
        place_all,
    ))?;
    registry.register(spec(
        SCHEDULE_UPDATE,
        Msg {
            message_id: "ab-cmd-schedule-update-label",
        },
        Msg {
            message_id: "ab-cmd-schedule-update-description",
        },
        update,
    ))?;
    registry.register(spec(
        SCHEDULE_DELETE,
        Msg {
            message_id: "ab-cmd-schedule-delete-label",
        },
        Msg {
            message_id: "ab-cmd-schedule-delete-description",
        },
        delete,
    ))?;
    registry.register(spec(
        SCHEDULE_SET_CELL,
        Msg {
            message_id: "ab-cmd-schedule-set-cell-label",
        },
        Msg {
            message_id: "ab-cmd-schedule-set-cell-description",
        },
        set_cell,
    ))?;
    registry.register(
        spec(
            SCHEDULE_TABLE,
            Msg {
                message_id: "ab-cmd-schedule-table-label",
            },
            Msg {
                message_id: "ab-cmd-schedule-table-description",
            },
            table,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    registry.register(
        spec(
            SCHEDULE_SELECT,
            Msg {
                message_id: "ab-cmd-schedule-select-label",
            },
            Msg {
                message_id: "ab-cmd-schedule-select-description",
            },
            select_row,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    registry.register(
        spec(
            SCHEDULE_EXPORT_CSV,
            Msg {
                message_id: "ab-cmd-schedule-export-csv-label",
            },
            Msg {
                message_id: "ab-cmd-schedule-export-csv-description",
            },
            export_csv,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileWrite]),
    )
}

fn spec<P, R, F>(id: &str, label: Msg, description: Msg, run: F) -> CommandSpec
where
    P: serde::de::DeserializeOwned + JsonSchema,
    R: Serialize + JsonSchema,
    F: Fn(&mut Context<'_>, P) -> Result<R> + Send + Sync + 'static,
{
    CommandSpec::new(id, label.message_id, description.message_id, run)
}
