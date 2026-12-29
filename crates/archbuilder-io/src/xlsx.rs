//! `archbuilder.schedule.export_xlsx`: a schedule as a spreadsheet workbook of one sheet, with
//! the lines of the CSV export. Texts are inline strings, so none is read as a formula. A hidden
//! last column names the elements of each row.
//!
//! `archbuilder.schedule.import_xlsx` reads such a workbook again: by that column it finds the row
//! of the schedule wherever the line went, and sets the cells whose text differs from what an
//! export would write now.

use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::Path;

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_io_common::ReadOptions;
use arc_io_common::xml::{Event, XmlReader, split_qualified_name};
use arc_io_common::zip::{Method, ZipArchive, write_archive};
use archbuilder_commands::{export_file, schedules};
use archbuilder_model::schedule::{Edit, Measure, Table, export_lines, unit_of};
use archbuilder_model::units::{UnitKind, UnitSettings};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::issue::{attribute, nodes};

/// The identifier of the export.
pub const SCHEDULE_EXPORT_XLSX: &str = "archbuilder.schedule.export_xlsx";

/// The identifier of the import.
pub const SCHEDULE_IMPORT_XLSX: &str = "archbuilder.schedule.import_xlsx";
/// The heading of the hidden column with the elements of a row.
const ELEMENTS: &str = "ArchBuilder ID";
/// The longest text a cell of a workbook holds.
const MAX_CELL: usize = 32_767;
/// The most columns and rows read.
const MAX_COLUMNS: usize = 1000;
const MAX_ROWS: usize = 200_000;

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

const LABEL: Msg = Msg {
    message_id: "ab-cmd-schedule-export-xlsx-label",
};
const DESCRIPTION: Msg = Msg {
    message_id: "ab-cmd-schedule-export-xlsx-description",
};

/// Parameters of `archbuilder.schedule.export_xlsx`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportXlsx {
    /// The schedule: its identifier or name.
    pub schedule: String,
    /// The `.xlsx` file.
    pub path: String,
}

/// What the export wrote.
#[derive(Debug, Serialize, JsonSchema)]
pub struct XlsxExported {
    /// The rows of the table.
    pub rows: usize,
    /// The size of the file.
    pub bytes: usize,
}

const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const RELATIONS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006";
const TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";

/// Lines of (text, is a number): one sheet.
pub(crate) type Lines = Vec<Vec<(String, bool)>>;

/// The workbook holding the named sheets, in order.
pub(crate) fn workbook(sheets: &[(&str, &Lines)]) -> Result<Vec<u8>> {
    workbook_hiding(sheets, None)
}

/// The workbook holding the named sheets, with the column `hidden`, counted from one, hidden.
fn workbook_hiding(sheets: &[(&str, &Lines)], hidden: Option<usize>) -> Result<Vec<u8>> {
    let columns = hidden.map_or_else(String::new, |n| {
        format!("<cols><col min=\"{n}\" max=\"{n}\" width=\"0\" hidden=\"1\"/></cols>")
    });
    let relation = |id: usize, kind: &str, target: &str| {
        format!("<Relationship Id=\"rId{id}\" Type=\"{RELATIONS}/{kind}\" Target=\"{target}\"/>")
    };
    let relations = |inner: &str| {
        format!("{HEAD}<Relationships xmlns=\"{PACKAGE}/relationships\">{inner}</Relationships>")
    };
    let (mut overrides, mut names, mut inner) = (String::new(), String::new(), String::new());
    let mut parts: Vec<(String, String)> = Vec::new();
    for (i, (name, lines)) in sheets.iter().enumerate() {
        let n = i + 1;
        let mut rows = String::new();
        for line in *lines {
            rows.push_str("<row>");
            for (text, number) in line {
                if *number && text.parse::<f64>().is_ok_and(f64::is_finite) {
                    rows.push_str(&format!("<c><v>{text}</v></c>"));
                } else {
                    rows.push_str(&format!(
                        "<c t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
                        crate::issue::escape(text)
                    ));
                }
            }
            rows.push_str("</row>");
        }
        overrides.push_str(&format!(
            "<Override PartName=\"/xl/worksheets/sheet{n}.xml\" ContentType=\"{TYPE}.worksheet+xml\"/>"
        ));
        names.push_str(&format!(
            "<sheet name=\"{}\" sheetId=\"{n}\" r:id=\"rId{n}\"/>",
            crate::issue::escape(name)
        ));
        inner.push_str(&relation(
            n,
            "worksheet",
            &format!("worksheets/sheet{n}.xml"),
        ));
        parts.push((
            format!("xl/worksheets/sheet{n}.xml"),
            format!("{HEAD}<worksheet xmlns=\"{MAIN}\">{columns}<sheetData>{rows}</sheetData></worksheet>"),
        ));
    }
    let types = format!(
        "{HEAD}<Types xmlns=\"{PACKAGE}/content-types\">\
         <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
         <Override PartName=\"/xl/workbook.xml\" ContentType=\"{TYPE}.sheet.main+xml\"/>\
         {overrides}</Types>"
    );
    let book = format!(
        "{HEAD}<workbook xmlns=\"{MAIN}\" xmlns:r=\"{RELATIONS}\"><sheets>{names}</sheets></workbook>"
    );
    let root = relations(&relation(1, "officeDocument", "xl/workbook.xml"));
    let inner = relations(&inner);
    let mut entries = vec![
        ("[Content_Types].xml", types.as_bytes()),
        ("_rels/.rels", root.as_bytes()),
        ("xl/workbook.xml", book.as_bytes()),
        ("xl/_rels/workbook.xml.rels", inner.as_bytes()),
    ];
    entries.extend(parts.iter().map(|(n, t)| (n.as_str(), t.as_bytes())));
    write_archive(&entries, Method::Deflate)
}

/// The workbook of one schedule table, with the column names of `language`.
///
/// # Errors
/// The limit errors of the archive writer.
pub fn schedule_workbook(table: &Table, units: &UnitSettings, language: &str) -> Result<Vec<u8>> {
    let mut lines = export_lines(table, units, language);
    // Only a schedule with something to edit is read again.
    if !table.columns.iter().any(|c| c.edit != Edit::Read) {
        return workbook(&[("Schedule", &lines)]);
    }
    let elements = table.rows.iter().map(|r| {
        let ids: Vec<String> = r.elements.iter().map(ToString::to_string).collect();
        ids.join(" ")
    });
    for (line, ids) in lines
        .iter_mut()
        .zip([ELEMENTS.to_owned()].into_iter().chain(elements))
    {
        // A row of more elements than a cell holds cannot be read again.
        let ids = if ids.len() > MAX_CELL {
            String::new()
        } else {
            ids
        };
        line.push((ids, false));
    }
    workbook_hiding(&[("Schedule", &lines)], Some(table.columns.len() + 1))
}

pub(crate) fn export(ctx: &mut Context<'_>, p: ExportXlsx) -> Result<XlsxExported> {
    ctx.checkpoint()?;
    let table = schedules::table_of(ctx, &p.schedule)?;
    let units = archbuilder_model::spatial::unit_settings(ctx.snapshot());
    let language = ctx
        .setting("app.language")
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default();
    let bytes = schedule_workbook(&table, &units, &language)?;
    export_file::write(ctx, Path::new(&p.path), &bytes)?;
    Ok(XlsxExported {
        rows: table.rows.len(),
        bytes: bytes.len(),
    })
}

/// Parameters of `archbuilder.schedule.import_xlsx`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportXlsx {
    /// The schedule: its identifier or name.
    pub schedule: String,
    /// The `.xlsx` file an export of the schedule made.
    pub path: String,
}

/// What the import changed.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct XlsxImported {
    /// The cells that were set.
    pub cells: usize,
    /// The elements that changed.
    pub changed: usize,
    /// The rows of the file whose elements are no longer a row of the schedule.
    pub missing: usize,
    /// The cells that differ in columns the model works out itself; they stay as they are.
    pub derived: usize,
}

/// The column of a cell reference such as `AB12`, counted from zero.
fn column_of(reference: &str) -> Option<usize> {
    let letters = reference
        .bytes()
        .take_while(u8::is_ascii_uppercase)
        .take(4)
        .fold(0, |n, b| n * 26 + usize::from(b - b'A') + 1);
    letters.checked_sub(1).filter(|c| *c < MAX_COLUMNS)
}

/// The texts of a shared strings part, in order.
fn shared_strings(data: &[u8], options: &ReadOptions) -> Result<Vec<String>> {
    let mut reader = XmlReader::new(data, options)?;
    let mut out: Vec<String> = Vec::new();
    let (mut text, mut phonetic) = (false, false);
    while let Some(event) = reader.next_event()? {
        match event {
            Event::Start(e) => match split_qualified_name(&e.name).1 {
                "si" => out.push(String::new()),
                "t" => text = true,
                "rPh" => phonetic = true,
                _ => {}
            },
            Event::End(name) => match split_qualified_name(&name).1 {
                "t" => text = false,
                "rPh" => phonetic = false,
                _ => {}
            },
            Event::Text(t) if text && !phonetic => {
                if let Some(last) = out.last_mut() {
                    last.push_str(&t);
                }
            }
            Event::Text(_) => {}
        }
    }
    Ok(out)
}

/// The texts of the cells of a sheet, by row and column.
fn cells(data: &[u8], strings: &[String], options: &ReadOptions) -> Result<Vec<Vec<String>>> {
    let mut reader = XmlReader::new(data, options)?;
    let mut rows: Vec<Vec<String>> = Vec::new();
    let (mut at, mut shared, mut reading) = (0, false, false);
    let mut value = String::new();
    while let Some(event) = reader.next_event()? {
        match event {
            Event::Start(e) => {
                let attribute = |name: &str| {
                    let found = e.attributes.iter().find(|a| a.name == name);
                    found.map(|a| a.value.as_str())
                };
                match split_qualified_name(&e.name).1 {
                    "row" if rows.len() >= MAX_ROWS => return Err(unreadable()),
                    "row" => rows.push(Vec::new()),
                    "c" => {
                        let next = rows.last().map_or(0, Vec::len);
                        at = attribute("r").and_then(column_of).unwrap_or(next);
                        shared = attribute("t") == Some("s");
                        value.clear();
                    }
                    "v" | "t" => reading = true,
                    _ => {}
                }
            }
            Event::Text(t) if reading => value.push_str(&t),
            Event::Text(_) => {}
            Event::End(name) => match split_qualified_name(&name).1 {
                "v" | "t" => reading = false,
                "c" if at < MAX_COLUMNS => {
                    let text = if shared {
                        let index = value.trim().parse::<usize>().ok();
                        index
                            .and_then(|i| strings.get(i))
                            .cloned()
                            .unwrap_or_default()
                    } else {
                        std::mem::take(&mut value)
                    };
                    if let Some(row) = rows.last_mut() {
                        if row.len() <= at {
                            row.resize(at + 1, String::new());
                        }
                        if let Some(cell) = row.get_mut(at) {
                            *cell = text;
                        }
                    }
                }
                _ => {}
            },
        }
    }
    Ok(rows)
}

fn unreadable() -> Error {
    Error::new(codes::XLSX_UNREADABLE)
}

/// The cells of the first sheet of a workbook.
pub(crate) fn first_sheet(bytes: &[u8], options: &ReadOptions) -> Result<Vec<Vec<String>>> {
    let mut archive = ZipArchive::open(bytes, options)?;
    let names: Vec<String> = archive.entries().iter().map(|e| e.name.clone()).collect();
    let mut part = |name: &str| -> Result<Option<Vec<u8>>> {
        match names.iter().position(|n| n == name) {
            Some(i) => archive.read_entry(i).map(Some),
            None => Ok(None),
        }
    };
    let book = part("xl/workbook.xml")?.ok_or_else(unreadable)?;
    let id = nodes(&book, options)?
        .iter()
        .find(|n| {
            n.path
                .last()
                .is_some_and(|n| split_qualified_name(n).1 == "sheet")
        })
        .and_then(|n| attribute(n, "r:id").map(str::to_owned));
    let relations = part("xl/_rels/workbook.xml.rels")?.ok_or_else(unreadable)?;
    let target = nodes(&relations, options)?
        .iter()
        .find(|n| id.is_some() && attribute(n, "Id") == id.as_deref())
        .and_then(|n| attribute(n, "Target").map(str::to_owned))
        .ok_or_else(unreadable)?;
    let path = target
        .strip_prefix('/')
        .map_or_else(|| format!("xl/{target}"), str::to_owned);
    let strings = match part("xl/sharedStrings.xml")? {
        Some(data) => shared_strings(&data, options)?,
        None => Vec::new(),
    };
    let sheet = part(&path)?.ok_or_else(unreadable)?;
    cells(&sheet, &strings, options)
}

/// Whether the text `new` of a file says something else than `old`, which is a number or a text.
fn differs(old: &(String, bool), new: &str) -> bool {
    let number = |s: &str| s.trim().replace(',', ".").parse::<f64>().ok();
    if old.1 {
        return match (number(&old.0), number(new)) {
            (Some(a), Some(b)) => (a - b).abs() > 1.0e-9 * a.abs().max(1.0),
            // A number that was taken out is no new number.
            _ => !new.trim().is_empty(),
        };
    }
    old.0.trim() != new.trim()
}

/// One cell to set: the place in the file for a message, the elements, the column and the value.
struct Change {
    line: usize,
    elements: Vec<ObjectId>,
    column: String,
    title: String,
    value: serde_json::Value,
}

/// The cells of `sheet` that differ from `table`.
fn changes(
    sheet: &[Vec<String>],
    table: &Table,
    units: &UnitSettings,
) -> Result<(Vec<Change>, XlsxImported)> {
    let lines = export_lines(table, units, "en");
    let turkish = export_lines(table, units, "tr");
    let (english, turkish) = (lines.first(), turkish.first());
    let (Some(english), Some(turkish), Some(headings)) = (english, turkish, sheet.first()) else {
        return Err(unreadable());
    };
    let place = |title: &str| headings.iter().position(|h| h.trim() == title);
    let ids = place(ELEMENTS).ok_or_else(|| Error::new(codes::XLSX_FOREIGN))?;
    // The columns in the file, whatever their order and the language they were written in.
    let columns: Vec<Option<usize>> = english
        .iter()
        .zip(turkish)
        .map(|(en, tr)| place(&en.0).or_else(|| place(&tr.0)))
        .collect();
    let rows: BTreeMap<ObjectId, usize> = table
        .rows
        .iter()
        .enumerate()
        .flat_map(|(i, r)| r.elements.iter().map(move |id| (*id, i)))
        .collect();
    let mut out = Vec::new();
    let mut report = XlsxImported::default();
    for (line, cells) in sheet.iter().enumerate().skip(1) {
        let elements: Vec<ObjectId> = cells
            .get(ids)
            .map(|t| {
                t.split_whitespace()
                    .filter_map(|w| w.parse().ok())
                    .collect()
            })
            .unwrap_or_default();
        let Some(first) = elements.first() else {
            continue;
        };
        let found = rows.get(first).and_then(|i| {
            let row = table.rows.get(*i)?;
            let same = row.elements.len() == elements.len()
                && elements.iter().all(|e| rows.get(e) == Some(i));
            Some((row, lines.get(i + 1)?)).filter(|_| same)
        });
        let Some((row, old)) = found else {
            report.missing += 1;
            continue;
        };
        for ((column, at), old) in table.columns.iter().zip(&columns).zip(old) {
            let Some(new) = at.and_then(|at| cells.get(at)) else {
                continue;
            };
            if !differs(old, new) {
                continue;
            }
            if column.edit == Edit::Read {
                report.derived += 1;
                continue;
            }
            let new = new.trim();
            let value = match unit_of(units, column.measure) {
                Some(unit) => units
                    .parse(
                        match column.measure {
                            Measure::Area => UnitKind::Area,
                            Measure::Volume => UnitKind::Volume,
                            _ => UnitKind::Length,
                        },
                        &format!("{} {}", new.replace(',', "."), unit.symbol),
                        '.',
                    )
                    .map_or_else(|| new.into(), serde_json::Value::from),
                None => new.into(),
            };
            out.push(Change {
                line: line + 1,
                elements: row.elements.clone(),
                column: column.key.clone(),
                title: at
                    .and_then(|at| headings.get(at))
                    .cloned()
                    .unwrap_or_default(),
                value,
            });
        }
    }
    Ok((out, report))
}

fn import(ctx: &mut Context<'_>, p: ImportXlsx) -> Result<XlsxImported> {
    ctx.checkpoint()?;
    let table = schedules::table_of(ctx, &p.schedule)?;
    let units = archbuilder_model::spatial::unit_settings(ctx.snapshot());
    let handle = ctx.open_read(Path::new(&p.path))?;
    let limit = ctx.limits().input_bytes;
    let mut bytes = Vec::new();
    handle
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| Error::new(arc_command::error::codes::PATH_IO).with_source(e))?;
    let options = ReadOptions {
        limits: *ctx.limits(),
        cancel: arc_base::Cancel::new(),
    };
    let sheet = first_sheet(&bytes, &options).map_err(|e| unreadable().with_source(e))?;
    let (changes, mut report) = changes(&sheet, &table, &units)?;
    for change in changes {
        ctx.checkpoint()?;
        let done = schedules::set_cell(
            ctx,
            schedules::SetCell {
                schedule: p.schedule.clone(),
                elements: change.elements.into_iter().map(IdParam).collect(),
                column: change.column,
                value: change.value,
            },
        )
        .map_err(|e| {
            Error::new(codes::XLSX_CELL)
                .with_arg("row", change.line.to_string())
                .with_arg("column", change.title.as_str())
                .with_source(e)
        })?;
        report.cells += 1;
        report.changed += done.changed;
    }
    Ok(report)
}

/// Registers the export and the import.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            SCHEDULE_EXPORT_XLSX,
            LABEL.message_id,
            DESCRIPTION.message_id,
            export,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileWrite]),
    )?;
    registry.register(
        CommandSpec::new(
            SCHEDULE_IMPORT_XLSX,
            Msg {
                message_id: "ab-cmd-schedule-import-xlsx-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-schedule-import-xlsx-description",
            }
            .message_id,
            import,
        )
        .with_permissions([Permission::Read, Permission::Edit, Permission::FileRead]),
    )
}
