//! `archbuilder.schedule.export_xlsx`: a schedule as a spreadsheet workbook of one sheet, with
//! the lines of the CSV export. Texts are inline strings, so none is read as a formula.

use std::path::Path;

use arc_base::Result;
use arc_command::{CommandSpec, Context, Permission, Registry, UndoBehavior};
use arc_io_common::zip::{Method, write_archive};
use archbuilder_commands::{export_file, schedules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The identifier of the export.
pub const SCHEDULE_EXPORT_XLSX: &str = "archbuilder.schedule.export_xlsx";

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
            format!("{HEAD}<worksheet xmlns=\"{MAIN}\"><sheetData>{rows}</sheetData></worksheet>"),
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
pub fn schedule_workbook(
    table: &archbuilder_model::schedule::Table,
    units: &archbuilder_model::units::UnitSettings,
    language: &str,
) -> Result<Vec<u8>> {
    let lines = archbuilder_model::schedule::export_lines(table, units, language);
    workbook(&[("Schedule", &lines)])
}

fn export(ctx: &mut Context<'_>, p: ExportXlsx) -> Result<XlsxExported> {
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

/// Registers the export.
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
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
    )
}
