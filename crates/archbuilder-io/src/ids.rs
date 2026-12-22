//! Information requirements checks: an IDS 1.0 file is checked against the model as it exports to
//! IFC (or against a given IFC file), and each failing element is named.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

use arc_base::id::Identifier;
use arc_base::{Cancel, Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_io_ifc::ids::Status;
use arc_io_ifc::write::global_id;
use arc_io_ifc::{Parameter, ReadOptions, read};
use archbuilder_model::{spatial, types};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::ifc::{ExportOptions, export_ifc};
use crate::issue::Msg;

/// The identifier of the check.
pub const CHECK_IDS: &str = "archbuilder.model.check_ids";
/// The most failing elements one specification lists.
const MAX_FAILURES: usize = 500;

/// Parameters of the check.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckIds {
    /// The `.ids` file.
    pub path: String,
    /// An IFC file to check instead of the model.
    #[serde(default)]
    pub ifc: Option<String>,
}

/// A requirement an element does not meet.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Unmet {
    /// The element of the model, when the failing object is one.
    pub element: Option<IdParam>,
    /// The `GlobalId` of the failing object.
    pub global_id: Option<String>,
    /// The kind of requirement (`attribute`, `property`, ...).
    pub facet: &'static str,
    /// Why it fails.
    pub reason: String,
}

/// The result of one specification.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Specification {
    /// Its name.
    pub name: String,
    /// Whether it is satisfied.
    pub passed: bool,
    /// The objects it applies to.
    pub applicable: usize,
    /// The number of failures.
    pub failure_count: usize,
    /// A reason that belongs to no object.
    pub reason: Option<String>,
    /// The first failures.
    pub failures: Vec<Unmet>,
}

/// The result of a check.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Checked {
    /// Whether every specification is satisfied.
    pub passed: bool,
    /// One result per specification.
    pub specifications: Vec<Specification>,
}

fn bytes_of(ctx: &Context<'_>, path: &str) -> Result<Vec<u8>> {
    let handle = ctx.open_read(Path::new(path))?;
    let limit = ctx.limits().input_bytes;
    let mut bytes = Vec::new();
    handle
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| Error::new(arc_command::error::codes::PATH_IO).with_source(e))?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limit {
        return Err(Error::new(codes::IDS_UNREADABLE));
    }
    Ok(bytes)
}

fn check_ids(ctx: &mut Context<'_>, p: CheckIds) -> Result<Checked> {
    ctx.checkpoint()?;
    let limits = *ctx.limits();
    let cancel = Cancel::new();
    let unreadable = |e: Error| Error::new(codes::IDS_UNREADABLE).with_source(e);
    let ids =
        arc_io_ifc::ids::read(&bytes_of(ctx, &p.path)?, &limits, &cancel).map_err(unreadable)?;
    let ifc = match &p.ifc {
        Some(path) => bytes_of(ctx, path)?,
        None => export_ifc(ctx.snapshot(), &ExportOptions::default())?.bytes,
    };
    let mut options = ReadOptions::with_limits(limits);
    let file = read(&ifc, &mut options).map_err(unreadable)?.file;
    let report = ids.check(&file, &limits, &cancel)?;
    let snapshot = ctx.snapshot();
    let elements: BTreeMap<String, ObjectId> = types::ELEMENTS
        .iter()
        .flat_map(|k| spatial::objects(snapshot, k))
        .map(|o| (global_id(o.id.as_u128()), o.id))
        .collect();
    let specifications: Vec<Specification> = report
        .specifications
        .into_iter()
        .map(|s| Specification {
            passed: s.status == Status::Pass,
            name: s.name,
            applicable: s.applicable,
            failure_count: s.failure_count,
            reason: s.reason,
            failures: s
                .failures
                .into_iter()
                .take(MAX_FAILURES)
                .map(|f| {
                    let guid = file
                        .instance(f.instance)
                        .and_then(|i| i.records.first())
                        .and_then(|r| match r.parameters.first() {
                            Some(Parameter::Text(t)) if t.len() == 22 => Some(t.clone()),
                            _ => None,
                        });
                    Unmet {
                        element: guid
                            .as_ref()
                            .and_then(|g| elements.get(g))
                            .map(|&id| IdParam(id)),
                        global_id: guid,
                        facet: f.facet,
                        reason: f.reason,
                    }
                })
                .collect(),
        })
        .collect();
    Ok(Checked {
        passed: specifications.iter().all(|s| s.passed),
        specifications,
    })
}

/// Registers `archbuilder.model.check_ids` (reads the model and the files).
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            CHECK_IDS,
            Msg {
                message_id: "ab-cmd-check-ids-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-check-ids-description",
            }
            .message_id,
            check_ids,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileRead]),
    )
}

/// Checks and gives the failing elements per failed specification, for the issues.
pub(crate) fn failures(
    ctx: &mut Context<'_>,
    path: String,
) -> Result<Vec<(String, String, Vec<ObjectId>)>> {
    let checked = check_ids(ctx, CheckIds { path, ifc: None })?;
    Ok(checked
        .specifications
        .into_iter()
        .filter(|s| !s.passed)
        .map(|s| {
            let note = s
                .reason
                .clone()
                .or_else(|| s.failures.first().map(|f| f.reason.clone()))
                .unwrap_or_default();
            let mut ids: Vec<ObjectId> = s
                .failures
                .iter()
                .filter_map(|f| f.element.as_ref().map(|e| e.0))
                .collect();
            ids.sort_unstable();
            ids.dedup();
            (s.name, note, ids)
        })
        .collect())
}
