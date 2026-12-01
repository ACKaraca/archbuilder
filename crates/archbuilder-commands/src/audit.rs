//! The model health commands: `archbuilder.model.audit` (the integrity audit of the document),
//! `archbuilder.model.audit.repair` (clears the references the audit may repair, in one
//! transaction) and `archbuilder.model.performance` (what the tables of the document retain and
//! what the derivation of each kind costs).
//!
//! The audit and the performance report change nothing and are not undo steps. A repair is one
//! transaction and the file on disk is untouched until the document is saved; a repair that would
//! break a rule of the model is refused and leaves the document as it was. A document that holds a
//! dangling reference commits nothing — every commit checks the references — so the repair is the
//! way out of one, and undoing it would restore that state and is refused.

use std::collections::BTreeMap;

use arc_base::Result;
use arc_command::{CommandSpec, Context, Permission, Registry, UndoBehavior};
use arc_doc::Severity;
use archbuilder_model::health::{self, Audit, Finding, Performance};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value as Json;

use crate::stats::NoParams;

/// A message of the catalog, named by identifier.
struct MessageId {
    message_id: &'static str,
}

/// The identifier of the integrity audit command.
pub const AUDIT: &str = "archbuilder.model.audit";

/// The identifier of the command that repairs what the audit may repair.
pub const AUDIT_REPAIR: &str = "archbuilder.model.audit.repair";

/// The identifier of the performance report command.
pub const PERFORMANCE: &str = "archbuilder.model.performance";

/// One finding of the audit report.
#[derive(Debug, Serialize, JsonSchema)]
pub struct FindingReport {
    /// What it is about: `reference` or `schema`.
    pub kind: String,
    /// `error` for a defect of the document, `warning` for a note about it.
    pub severity: String,
    /// The stable code of the finding.
    pub code: String,
    /// The identifier of its message.
    pub message_id: String,
    /// The arguments the message names.
    pub arguments: BTreeMap<String, Json>,
    /// The elements involved, the first one the finding is about.
    pub objects: Vec<String>,
    /// The field the repair clears, when the finding can be repaired.
    pub field: Option<String>,
}

/// How many findings one kind has.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CountReport {
    /// The kind: `reference` or `schema`.
    pub kind: String,
    /// The findings of that kind.
    pub count: usize,
}

/// The report of `archbuilder.model.audit`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct AuditReport {
    /// Whether the document passed the audit.
    pub clean: bool,
    /// The objects audited.
    pub objects: usize,
    /// The findings, by kind and then in the order of the objects.
    pub findings: Vec<FindingReport>,
    /// The findings of each kind that has one.
    pub counts: Vec<CountReport>,
    /// The findings a repair clears.
    pub repairs: usize,
}

/// One field a repair cleared.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RepairChange {
    /// The object whose field was cleared.
    pub object: String,
    /// The field.
    pub field: String,
}

/// The report of `archbuilder.model.audit.repair`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RepairReport {
    /// The fields the command cleared, in one transaction.
    pub changes: Vec<RepairChange>,
    /// The findings before the repair.
    pub before: usize,
    /// The findings after it.
    pub after: usize,
}

/// What one table of the document holds.
#[derive(Debug, Serialize, JsonSchema)]
pub struct TableReport {
    /// The type key of the table (`archbuilder.wall`).
    pub kind: String,
    /// The objects it holds.
    pub objects: usize,
    /// The encoded size of its objects in bytes, scaled from `measured` of them.
    pub bytes: usize,
    /// How many objects the report encoded.
    pub measured: usize,
}

/// Instances and size of one element type.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LargestReport {
    /// The type key of the instances.
    pub kind: String,
    /// The type's name; empty for instances without a type.
    pub type_name: String,
    /// The instances.
    pub instances: usize,
    /// The encoded size of the instances measured, in bytes.
    pub bytes: usize,
}

/// What deriving one kind of element costs.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CostReport {
    /// The type key of the kind.
    pub kind: String,
    /// The elements of the kind in the document.
    pub objects: usize,
    /// How many of them the report measured.
    pub measured: usize,
    /// The time the measured derivations took, in microseconds.
    pub micros: u64,
}

/// The report of `archbuilder.model.performance`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PerformanceReport {
    /// The objects of the document.
    pub objects: usize,
    /// The encoded size of the objects, in bytes.
    pub bytes: usize,
    /// Every table that holds an object, by type key.
    pub tables: Vec<TableReport>,
    /// The element types with the most bytes, largest first.
    pub largest: Vec<LargestReport>,
    /// The plan views.
    pub views: usize,
    /// The measured cost of each kind's derivation, slowest first.
    pub costs: Vec<CostReport>,
}

/// The severity of a finding, as the report names it.
fn severity(severity: Severity) -> String {
    match severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
    }
    .to_owned()
}

/// The report of one finding.
fn finding_report(finding: &Finding) -> FindingReport {
    FindingReport {
        kind: finding.kind.name().to_owned(),
        severity: severity(finding.severity),
        code: finding.error.code().to_owned(),
        message_id: finding.error.message_id().to_owned(),
        arguments: finding
            .error
            .arguments()
            .iter()
            .map(|(name, value)| {
                (
                    (*name).to_owned(),
                    serde_json::to_value(value).unwrap_or(Json::Null),
                )
            })
            .collect(),
        objects: finding.objects.iter().map(ToString::to_string).collect(),
        field: finding
            .repair
            .as_ref()
            .map(|repair| repair.field.to_string()),
    }
}

/// The counts of the audit.
fn counts(audit: &Audit) -> Vec<CountReport> {
    audit
        .counts()
        .into_iter()
        .map(|(kind, count)| CountReport {
            kind: kind.name().to_owned(),
            count,
        })
        .collect()
}

/// The report of the audit of `ctx`'s document.
fn audit_report(ctx: &mut Context<'_>) -> AuditReport {
    let audit = health::audit(ctx.snapshot());
    let repairs = audit.repairs().len();
    AuditReport {
        clean: audit.is_clean(),
        objects: audit.objects,
        findings: audit.findings.iter().map(finding_report).collect(),
        counts: counts(&audit),
        repairs,
    }
}

/// `archbuilder.model.audit`: the integrity audit of the document.
fn audit(ctx: &mut Context<'_>, _: NoParams) -> Result<AuditReport> {
    Ok(audit_report(ctx))
}

/// `archbuilder.model.audit.repair`: clears every reference the audit may repair, in one
/// transaction, and reports the fields it cleared and the findings that remain.
fn repair(ctx: &mut Context<'_>, _: NoParams) -> Result<RepairReport> {
    let found = health::audit(ctx.snapshot());
    let before = found.findings.len();
    let repairs: Vec<(arc_base::ObjectId, arc_doc::FieldPath)> = found
        .repairs()
        .iter()
        .map(|repair| (repair.object, repair.field.clone()))
        .collect();
    let mut changes = Vec::new();
    if !repairs.is_empty() {
        for (object, field) in repairs {
            changes.push(RepairChange {
                object: object.to_string(),
                field: field.to_string(),
            });
            ctx.txn()?.modify(object, field, None)?;
        }
        crate::structure::ensure_valid(ctx)?;
    }
    let after = if changes.is_empty() {
        before
    } else {
        health::audit(ctx.txn()?.snapshot()).findings.len()
    };
    Ok(RepairReport {
        changes,
        before,
        after,
    })
}

/// The report of the performance of `ctx`'s document.
fn performance_report(report: &Performance) -> PerformanceReport {
    PerformanceReport {
        objects: report.objects,
        bytes: report.bytes,
        tables: report
            .tables
            .iter()
            .map(|table| TableReport {
                kind: table.kind.clone(),
                objects: table.objects,
                bytes: table.bytes,
                measured: table.measured,
            })
            .collect(),
        largest: report
            .largest
            .iter()
            .map(|largest| LargestReport {
                kind: largest.kind.clone(),
                type_name: largest.type_name.clone(),
                instances: largest.instances,
                bytes: largest.bytes,
            })
            .collect(),
        views: report.views,
        costs: report
            .costs
            .iter()
            .map(|cost| CostReport {
                kind: cost.kind.clone(),
                objects: cost.objects,
                measured: cost.measured,
                micros: cost.micros,
            })
            .collect(),
    }
}

/// `archbuilder.model.performance`: the size and the derivation cost of the document.
fn performance(ctx: &mut Context<'_>, _: NoParams) -> Result<PerformanceReport> {
    Ok(performance_report(&health::performance(ctx.snapshot())))
}

/// Registers the model health commands.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            AUDIT,
            MessageId {
                message_id: "ab-cmd-audit-label",
            }
            .message_id,
            MessageId {
                message_id: "ab-cmd-audit-description",
            }
            .message_id,
            audit,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    registry.register(
        CommandSpec::new(
            AUDIT_REPAIR,
            MessageId {
                message_id: "ab-cmd-audit-repair-label",
            }
            .message_id,
            MessageId {
                message_id: "ab-cmd-audit-repair-description",
            }
            .message_id,
            repair,
        )
        .with_permissions([Permission::Edit]),
    )?;
    registry.register(
        CommandSpec::new(
            PERFORMANCE,
            MessageId {
                message_id: "ab-cmd-performance-label",
            }
            .message_id,
            MessageId {
                message_id: "ab-cmd-performance-description",
            }
            .message_id,
            performance,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
