//! The cables and what they lie in ([`archbuilder_model::cable`]): `archbuilder.cable.report`
//! tells their ways and how full each tray and conduit is, `archbuilder.cable.size_trays` gives
//! the trays and conduits the size they need, and `archbuilder.file.export_cables` writes the
//! list of cables.

use std::path::Path;

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::FieldPath;
use archbuilder_model::cable::{self, Service};
use archbuilder_model::types::length;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::programme::cell;
use crate::structure::{ensure_valid, language};

/// The identifier of the query of the cables and trays.
pub const CABLE_REPORT: &str = "archbuilder.cable.report";
/// The identifier of the command that sizes the trays and conduits.
pub const CABLE_SIZE_TRAYS: &str = "archbuilder.cable.size_trays";
/// Writes the list of cables to a file.
pub const EXPORT_CABLES: &str = "archbuilder.file.export_cables";

/// No parameters.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct NoParams {}

/// Parameters of `archbuilder.cable.size_trays`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SizeTrays {
    /// Whether trays and conduits larger than needed get smaller too.
    pub shrink: bool,
}

/// Parameters of `archbuilder.file.export_cables`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportCables {
    /// The CSV file to write.
    pub path: String,
}

/// A cable.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CableReport {
    /// The circuit, or the device at its end.
    pub element: IdParam,
    /// Its name.
    pub name: String,
    /// What it comes from.
    pub from: String,
    /// `power`, `data` or `alarm`.
    pub service: &'static str,
    /// Its conductors.
    pub kind: String,
    /// Its length in meters.
    pub length: f64,
    /// The trays and conduits it lies in.
    pub runs: Vec<IdParam>,
}

/// A tray or conduit.
#[derive(Debug, Serialize, JsonSchema)]
pub struct TrayReport {
    /// The run.
    pub run: IdParam,
    /// Its name.
    pub name: String,
    /// Its size.
    pub size: String,
    /// The most cables side by side in it.
    pub cables: usize,
    /// How much they fill, in percent.
    pub fill: f64,
    /// How much they may fill, in percent.
    pub allowed: f64,
    /// The standard width or diameter it needs in meters, a fifth left free; none when the
    /// largest is too small.
    pub needed: Option<f64>,
    /// Whether cables of power and of data lie in it together.
    pub mixed: bool,
}

/// What `archbuilder.cable.report` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CablesReport {
    /// The cables.
    pub cables: Vec<CableReport>,
    /// The trays and conduits, the fullest first.
    pub trays: Vec<TrayReport>,
}

/// What `archbuilder.cable.size_trays` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct TraysSized {
    /// The runs that got another size.
    pub changed: Vec<IdParam>,
    /// The runs whose cables do not fit the largest standard size.
    pub too_small: Vec<IdParam>,
}

/// The list written.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CablesExported {
    /// How many cables it has.
    pub cables: usize,
    /// Their length in meters.
    pub length: f64,
}

fn report(ctx: &Context<'_>) -> CablesReport {
    let found = cable::report(ctx.snapshot());
    CablesReport {
        cables: found
            .cables
            .into_iter()
            .map(|c| CableReport {
                element: IdParam(c.id),
                name: c.name,
                from: c.from,
                service: c.service.name(),
                kind: c.kind,
                length: c.length,
                runs: c.runs.into_iter().map(IdParam).collect(),
            })
            .collect(),
        trays: found
            .runs
            .into_iter()
            .map(|r| TrayReport {
                run: IdParam(r.run),
                name: r.name,
                size: r.size,
                cables: r.cables,
                fill: r.share * 100.0,
                allowed: r.allowed * 100.0,
                needed: r.needed,
                mixed: r.mixed,
            })
            .collect(),
    }
}

fn size(ctx: &mut Context<'_>, p: &SizeTrays) -> Result<TraysSized> {
    let mut out = TraysSized {
        changed: Vec::new(),
        too_small: Vec::new(),
    };
    for r in cable::report(ctx.snapshot()).runs {
        // Without a cable there is nothing to size by.
        if r.cables == 0 {
            continue;
        }
        let Some(needed) = r.needed else {
            out.too_small.push(IdParam(r.run));
            continue;
        };
        if needed > r.has + 1.0e-6 || (p.shrink && needed < r.has - 1.0e-6) {
            let field = if r.conduit { "diameter" } else { "width" };
            ctx.txn()?
                .modify(r.run, FieldPath::new(field), Some(length(needed)))?;
            out.changed.push(IdParam(r.run));
        }
    }
    ensure_valid(ctx)?;
    Ok(out)
}

fn export(ctx: &mut Context<'_>, p: ExportCables) -> Result<CablesExported> {
    let found = cable::report(ctx.snapshot());
    if found.cables.is_empty() {
        return Err(Error::new(codes::CABLES_NONE));
    }
    let turkish = language(ctx).starts_with("tr");
    let mut text = String::from(if turkish {
        "\u{feff}No;Tür;Nereden;Nereye;Kablo;Uzunluk (m);Tava ve borular\r\n"
    } else {
        "\u{feff}No;Kind;From;To;Cable;Length (m);Trays and conduits\r\n"
    });
    let names: std::collections::BTreeMap<_, _> = found
        .runs
        .iter()
        .map(|r| (r.run, r.name.as_str()))
        .collect();
    for (i, c) in found.cables.iter().enumerate() {
        let service = match (c.service, turkish) {
            (Service::Power, false) => "Power",
            (Service::Power, true) => "Kuvvet",
            (Service::Data, false) => "Data",
            (Service::Data, true) => "Veri",
            (Service::Alarm, false) => "Fire alarm",
            (Service::Alarm, true) => "Yangın algılama",
        };
        let runs: Vec<&str> = c
            .runs
            .iter()
            .filter_map(|r| names.get(r).copied())
            .collect();
        text.push_str(&format!(
            "{};{service};{};{};{};{:.1};{}\r\n",
            i + 1,
            cell(&c.from),
            cell(&c.name),
            cell(&c.kind),
            c.length,
            cell(&runs.join(", ")),
        ));
    }
    crate::export_file::write(ctx, Path::new(&p.path), text.as_bytes())?;
    Ok(CablesExported {
        cables: found.cables.len(),
        length: found.cables.iter().map(|c| c.length).sum(),
    })
}

/// A message identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Msg {
        message_id: "ab-cmd-cable-report-label",
    };
    let description = Msg {
        message_id: "ab-cmd-cable-report-description",
    };
    registry.register(
        CommandSpec::new(
            CABLE_REPORT,
            label.message_id,
            description.message_id,
            |ctx: &mut Context<'_>, _: NoParams| Ok(report(ctx)),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    let label = Msg {
        message_id: "ab-cmd-cable-size-label",
    };
    let description = Msg {
        message_id: "ab-cmd-cable-size-description",
    };
    registry.register(CommandSpec::new(
        CABLE_SIZE_TRAYS,
        label.message_id,
        description.message_id,
        |ctx: &mut Context<'_>, p: SizeTrays| size(ctx, &p),
    ))?;
    let label = Msg {
        message_id: "ab-cmd-export-cables-label",
    };
    let description = Msg {
        message_id: "ab-cmd-export-cables-description",
    };
    registry.register(
        CommandSpec::new(
            EXPORT_CABLES,
            label.message_id,
            description.message_id,
            export,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileWrite]),
    )
}
