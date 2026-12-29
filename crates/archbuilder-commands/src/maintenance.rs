//! The upkeep of the equipment ([`archbuilder_model::maintenance`]): `archbuilder.maintenance.set`
//! keeps what is known of components, `archbuilder.maintenance.report` lists the services by the
//! day they are due.

use arc_base::{Error, ObjectId, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::{FieldPath, Value};
use archbuilder_model::maintenance::{MAX_BYTES, Upkeep, served};
use archbuilder_model::types::COMPONENT;
use archbuilder_model::{programme, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::loads::quoted;
use crate::structure::{ensure_valid, expect};

/// The identifier of the command that keeps the upkeep of components.
pub const MAINTENANCE_SET: &str = "archbuilder.maintenance.set";
/// The identifier of the list of the services.
pub const MAINTENANCE_REPORT: &str = "archbuilder.maintenance.report";

/// Parameters of `archbuilder.maintenance.set`; what is absent stays, an empty text or a zero
/// takes a value away. Dates are written as `2026-12-31`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SetUpkeep {
    /// The components; else the selected ones.
    #[schemars(length(max = 10000))]
    pub components: Option<Vec<IdParam>>,
    /// The serial number.
    #[schemars(length(max = 512))]
    pub serial: Option<String>,
    /// The day of the installation.
    pub installed: Option<String>,
    /// The last day of the warranty.
    pub warranty: Option<String>,
    /// The months between two services, 1 to 600.
    pub months: Option<u32>,
    /// The day of the last service.
    pub last: Option<String>,
    /// What to know when serving it.
    #[schemars(length(max = 512))]
    pub note: Option<String>,
}

/// What `archbuilder.maintenance.set` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct UpkeepSet {
    /// The components changed.
    pub components: usize,
}

/// The components of `given`, else those selected.
fn chosen(ctx: &Context<'_>, given: Option<Vec<IdParam>>) -> Result<Vec<ObjectId>> {
    let ids: Vec<ObjectId> = match given {
        Some(list) => {
            for IdParam(id) in &list {
                expect(ctx.snapshot(), *id, COMPONENT)?;
            }
            list.into_iter().map(|IdParam(id)| id).collect()
        }
        None => ctx
            .selection()
            .iter()
            .copied()
            .filter(|id| spatial::type_of(ctx.snapshot(), *id).as_deref() == Some(COMPONENT))
            .collect(),
    };
    if ids.is_empty() {
        return Err(Error::new(codes::NOTHING_SELECTED));
    }
    Ok(ids)
}

fn set(ctx: &mut Context<'_>, p: SetUpkeep) -> Result<UpkeepSet> {
    let ids = chosen(ctx, p.components)?;
    let trimmed = |t: String| Some(t.trim().to_owned()).filter(|t| !t.is_empty());
    for id in &ids {
        let mut upkeep = Upkeep::of(&expect(ctx.snapshot(), *id, COMPONENT)?);
        for (slot, given) in [(&mut upkeep.serial, &p.serial), (&mut upkeep.note, &p.note)] {
            if let Some(text) = given {
                *slot = trimmed(text.clone()).unwrap_or_default();
            }
        }
        for (slot, given) in [
            (&mut upkeep.installed, &p.installed),
            (&mut upkeep.warranty, &p.warranty),
            (&mut upkeep.last, &p.last),
        ] {
            if let Some(text) = given {
                *slot = trimmed(text.clone());
            }
        }
        if let Some(months) = p.months {
            upkeep.months = Some(months).filter(|m| *m > 0);
        }
        let text = upkeep.to_text();
        if !upkeep.sound() || text.as_ref().is_some_and(|t| t.len() as u64 > MAX_BYTES) {
            return Err(Error::new(PARAMS_INVALID));
        }
        ctx.txn()?
            .modify(*id, FieldPath::new("upkeep"), text.map(Value::String))?;
    }
    ensure_valid(ctx)?;
    Ok(UpkeepSet {
        components: ids.len(),
    })
}

/// Parameters of `archbuilder.maintenance.report`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ReportServices {
    /// Only services due on this day or before, as `2026-12-31`; every known one without it.
    pub until: Option<String>,
}

/// One component and its upkeep.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ServiceLine {
    /// The component.
    pub component: IdParam,
    /// Its mark.
    pub mark: String,
    /// The name of its type.
    #[serde(rename = "type")]
    pub kind: String,
    /// The room it stands in.
    pub room: Option<String>,
    /// The serial number.
    pub serial: String,
    /// The day of the installation.
    pub installed: Option<String>,
    /// The last day of the warranty.
    pub warranty: Option<String>,
    /// The day of the last service.
    pub last: Option<String>,
    /// The day of the next service.
    pub next: Option<String>,
    /// What to know when serving it.
    pub note: String,
}

/// What `archbuilder.maintenance.report` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Services {
    /// The components, those due first in front.
    pub components: Vec<ServiceLine>,
    /// The same as CSV.
    pub csv: String,
}

fn report(ctx: &mut Context<'_>, p: ReportServices) -> Result<Services> {
    let until = match p.until.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        Some(text) => Some(programme::day_of(text).ok_or_else(|| Error::new(PARAMS_INVALID))?),
        None => None,
    };
    let mut csv =
        String::from("mark,type,room,serial,installed,warranty,last_service,next_service,note\n");
    let components: Vec<ServiceLine> = served(ctx.snapshot(), None)
        .into_iter()
        .filter(|s| until.is_none_or(|u| s.upkeep.next().is_some_and(|n| n <= u)))
        .map(|s| ServiceLine {
            component: IdParam(s.id),
            mark: s.mark,
            kind: s.kind,
            room: s.room,
            next: s.upkeep.next_text(),
            serial: s.upkeep.serial,
            installed: s.upkeep.installed,
            warranty: s.upkeep.warranty,
            last: s.upkeep.last,
            note: s.upkeep.note,
        })
        .collect();
    for c in &components {
        let optional = |t: &Option<String>| t.clone().unwrap_or_default();
        let cells = [
            quoted(&c.mark),
            quoted(&c.kind),
            quoted(&optional(&c.room)),
            quoted(&c.serial),
            optional(&c.installed),
            optional(&c.warranty),
            optional(&c.last),
            optional(&c.next),
            quoted(&c.note),
        ];
        csv.push_str(&cells.join(","));
        csv.push('\n');
    }
    Ok(Services { components, csv })
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    struct Msg {
        message_id: &'static str,
    }
    registry.register(CommandSpec::new(
        MAINTENANCE_SET,
        Msg {
            message_id: "ab-cmd-maintenance-set-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-maintenance-set-description",
        }
        .message_id,
        set,
    ))?;
    registry.register(
        CommandSpec::new(
            MAINTENANCE_REPORT,
            Msg {
                message_id: "ab-cmd-maintenance-report-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-maintenance-report-description",
            }
            .message_id,
            report,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
