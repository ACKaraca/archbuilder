//! IFC import (AB-IO-007): `archbuilder.file.import_ifc` reads an IFC2X3, IFC4 or IFC4X3 file with
//! `arc-io-ifc` and maps it into the document in one transaction, so one undo step takes the
//! whole import back.
//!
//! - Spatial structure: the project's information, the site, buildings and storeys (as levels
//!   with plan views).
//! - Walls (an extruded rectangle with its layer set usage), doors and windows (hosted by the wall
//!   the file's void and fill relationships name), slabs (floors), coverings of type `CEILING`
//!   (ceilings), spaces (rooms) and grids.
//! - Everything else is a foreign element ([`archbuilder_model::types::FOREIGN_ELEMENT`]): the
//!   source class, the predefined type, the data of the source and its mesh. Property sets,
//!   quantity sets, classification and material of every object are kept beside it as a foreign
//!   data row, and the source `GlobalId` is its entry in the source map of the document
//!   (ADR 0007); the export writes them back.
//! - The original file and the loss report are kept as document-level foreign data rows.
//!
//! No geometry is matched by proximity: a door's wall is the one the file says. Re-importing a
//! file into a document that holds its products matches them by `GlobalId` and does not make them
//! again.

mod apply;
pub mod choice;
pub mod data;
pub(crate) mod export;
mod geom;
mod map;
pub(crate) mod own;
mod plan;
mod read;

use std::io::Read as _;
use std::path::Path;

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, Permission, Registry, UndoBehavior};
use arc_io_common::loss::LossLog;
use arc_io_ifc::TablesSource;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub(crate) use apply::decode_global_id;
use map::MapOptions;
use read::open;

use crate::error::{codes, reasons};

/// The identifier of the import command.
pub const IMPORT_IFC: &str = "archbuilder.file.import_ifc";
/// The identifier of the query of what an IFC file holds.
pub const IFC_CONTENTS: &str = "archbuilder.file.ifc_contents";

/// The largest original file kept in the document, in bytes.
pub const MAX_KEPT_SOURCE: usize = 64 * 1024 * 1024;

struct Message {
    message_id: &'static str,
}

const LABEL: Message = Message {
    message_id: "ab-io-command-import-ifc-label",
};
const DESCRIPTION: Message = Message {
    message_id: "ab-io-command-import-ifc-description",
};

/// Parameters of `archbuilder.file.import_ifc`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportParams {
    /// The IFC file (`.ifc`, or `.ifczip`), inside the session's read roots.
    #[schemars(length(min = 1, max = 4095))]
    pub path: String,
    /// Keep the original file in the document (on by default; files over 64 MiB are never kept).
    #[serde(default)]
    pub keep_source: Option<bool>,
    /// The `GlobalId`s of the storeys to take; all when absent.
    #[serde(default)]
    #[schemars(length(max = 1000))]
    pub storeys: Option<Vec<String>>,
    /// What the products of a class become, where it is not the usual.
    #[serde(default)]
    #[schemars(length(max = 1000))]
    pub rules: Vec<choice::Rule>,
}

/// The counts of one entity class.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ClassCount {
    /// The class in the schema's spelling.
    pub class: String,
    /// Products of the class in the file.
    pub seen: u64,
    /// Mapped to native elements.
    pub native: u64,
    /// Kept as foreign elements.
    pub foreign: u64,
    /// Not carried: listed in the loss report as dropped.
    pub lost: u64,
    /// Matched to objects the document already has by `GlobalId`.
    pub matched: u64,
    /// Left out by a choice.
    pub left_out: u64,
}

/// What `archbuilder.file.import_ifc` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Imported {
    /// The name of the file read.
    pub file: String,
    /// The schema of the file.
    pub schema: String,
    /// The products of the file.
    pub products: u64,
    /// Products mapped to native elements.
    pub native: u64,
    /// Products kept as foreign elements.
    pub foreign: u64,
    /// Products not carried.
    pub lost: u64,
    /// Products matched to objects the document already has.
    pub matched: u64,
    /// Products left out by a choice.
    pub left_out: u64,
    /// The buildings made.
    pub buildings: u64,
    /// The storeys made.
    pub storeys: u64,
    /// The types made.
    pub types: u64,
    /// The counts per class.
    pub classes: Vec<ClassCount>,
    /// The loss report, in the form of `schemas/loss-report.schema.json`.
    pub report: serde_json::Value,
}

/// Maps `bytes` and writes the result into the open transaction of `ctx`.
///
/// # Errors
/// `ab.io.import_unreadable` for a file the reader refuses, and the errors of the transaction.
#[allow(clippy::too_many_lines, reason = "one import from open to result")]
pub fn import_bytes(
    ctx: &mut Context<'_>,
    bytes: &[u8],
    file: &str,
    keep_source: bool,
    choice: &choice::Choice,
) -> Result<Imported> {
    let limits = *ctx.limits();
    let cancel = arc_base::Cancel::new();
    let source = open(bytes, &limits, &cancel).map_err(|e| {
        if e.code().starts_with("io.") {
            Error::new(codes::IMPORT_UNREADABLE).with_source(e)
        } else {
            e
        }
    })?;
    // Without any tables the views are empty and nothing would be mapped. The tables of IFC4X3
    // stand in for IFC4 and IFC2X3 in a build without their own; the reader then reports the
    // records it could not map, and the import adds the fallback item below.
    let source_tables = source.file.tables_source();
    if source_tables == TablesSource::Absent {
        return Err(Error::new(codes::IMPORT_TABLES_MISSING)
            .with_arg("schema", source.file.schema.identifier().to_owned()));
    }
    ctx.checkpoint()?;
    let snapshot = ctx.snapshot().clone();
    let bound = apply::bound(&snapshot);
    let known = |gid: &str| apply::is_known(&snapshot, &bound, gid);
    let plan = map::map(
        &source,
        &MapOptions {
            limits,
            cancel,
            known: &known,
            choice,
        },
    )?;
    ctx.checkpoint()?;
    let mut report = plan.report.clone();
    report.header.file_name = Some(file.to_owned());
    if source_tables == TablesSource::Ifc4x3Fallback {
        let mut log = LossLog::bounded();
        log.add(reasons::IMPORT_SCHEMA_FALLBACK, "IFC", None, 1);
        let header = report.header.clone();
        read::merge(&mut report, log.finish(header));
    }
    if choice.is_usual()
        && let Some(made) = own::restore(ctx, bytes)?
    {
        let count = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
        report
            .items
            .retain(|i| i.reason == reasons::IMPORT_SCHEMA_FALLBACK.code);
        report.summary = arc_io_common::loss::LossSummary::default();
        report.summary.mapped = made.elements;
        return Ok(Imported {
            file: file.to_owned(),
            schema: plan.schema.clone(),
            products: made.elements,
            native: made.elements.saturating_sub(made.foreign),
            foreign: made.foreign,
            lost: 0,
            matched: made.reused,
            left_out: 0,
            buildings: count(made.buildings),
            storeys: count(made.storeys),
            types: count(made.types),
            classes: Vec::new(),
            report: serde_json::to_value(&report)
                .map_err(|e| Error::new(arc_command::error::codes::PATH_IO).with_source(e))?,
        });
    }
    let original = (keep_source && bytes.len() <= MAX_KEPT_SOURCE).then_some(bytes);
    let applied = apply::apply(ctx, &plan, file, original, &mut report)?;
    let report_json = serde_json::to_value(&report)
        .map_err(|e| Error::new(arc_command::error::codes::PATH_IO).with_source(e))?;
    // A door or window the model refused in its wall became a foreign element.
    let mut tally = plan.tally.clone();
    for (class, _) in &applied.refused {
        if let Some(t) = tally.get_mut(&class.to_uppercase()) {
            t.native = t.native.saturating_sub(1);
            t.foreign += 1;
        }
    }
    let mut classes: Vec<ClassCount> = tally
        .iter()
        .map(|(class, t)| ClassCount {
            class: source
                .file
                .tables()
                .and_then(|tables| tables.entity(class))
                .map_or_else(|| class.clone(), |e| e.name.to_owned()),
            seen: t.seen,
            native: t.native,
            foreign: t.foreign,
            lost: t.lost,
            matched: t.matched,
            left_out: t.left_out,
        })
        .collect();
    classes.sort_by(|a, b| a.class.cmp(&b.class));
    let sum = |f: fn(&plan::Tally) -> u64| tally.values().map(f).sum::<u64>();
    let count = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
    Ok(Imported {
        file: file.to_owned(),
        schema: plan.schema.clone(),
        products: sum(|t| t.seen),
        native: sum(|t| t.native),
        foreign: sum(|t| t.foreign),
        lost: sum(|t| t.lost),
        matched: sum(|t| t.matched),
        left_out: sum(|t| t.left_out),
        buildings: count(applied.buildings),
        storeys: count(applied.storeys),
        types: count(applied.types),
        classes,
        report: report_json,
    })
}

/// The name and the bytes of a file to read.
fn file_of(ctx: &mut Context<'_>, path: &str) -> Result<(String, Vec<u8>)> {
    ctx.checkpoint()?;
    let path = Path::new(path);
    let file = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_owned();
    let handle = ctx.open_read(path)?;
    let limit = ctx.limits().input_bytes;
    let mut bytes = Vec::new();
    handle
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| Error::new(arc_command::error::codes::PATH_IO).with_source(e))?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limit {
        return Err(Error::new(codes::IMPORT_UNREADABLE));
    }
    Ok((file, bytes))
}

fn import_command(ctx: &mut Context<'_>, p: ImportParams) -> Result<Imported> {
    let (file, bytes) = file_of(ctx, &p.path)?;
    let choice = choice::Choice::new(p.storeys, &p.rules);
    import_bytes(ctx, &bytes, &file, p.keep_source.unwrap_or(true), &choice)
}

/// Registers `archbuilder.file.import_ifc` (permission classes `read`, `edit` and `file_read`;
/// undoable: one undo step for the whole import) and the query of what a file holds into
/// `registry`.
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            IMPORT_IFC,
            LABEL.message_id,
            DESCRIPTION.message_id,
            import_command,
        )
        .with_permissions([Permission::Read, Permission::Edit, Permission::FileRead]),
    )?;
    let label = Message {
        message_id: "ab-io-command-ifc-contents-label",
    };
    let description = Message {
        message_id: "ab-io-command-ifc-contents-description",
    };
    registry.register(
        CommandSpec::new(
            IFC_CONTENTS,
            label.message_id,
            description.message_id,
            choice::contents_command,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileRead]),
    )
}
