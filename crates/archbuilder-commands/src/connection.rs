//! `archbuilder.connection.base_plate`, `.end_plate` and `.fin_plate` put bolted steel
//! connections on the selected columns and beams. They are edited through
//! `archbuilder.property.set` and leave with their host.

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use archbuilder_model::connection::{BeamEnd, Connection, ConnectionKind, parts};
use archbuilder_model::spatial;
use archbuilder_model::structural;
use archbuilder_model::types::{BEAM, COLUMN, CONNECTION};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::structural::{MembersCreated, next_name};
use crate::structure::{create, ensure_valid, language};

/// The identifier of the base-plate command.
pub const BASE_PLATE: &str = "archbuilder.connection.base_plate";
/// The identifier of the end-plate command.
pub const END_PLATE: &str = "archbuilder.connection.end_plate";
/// The identifier of the fin-plate command.
pub const FIN_PLATE: &str = "archbuilder.connection.fin_plate";

/// The most hosts one call connects.
const MAX_HOSTS: usize = 500;

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

/// Parameters of the connection commands.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConnectionParams {
    /// Steel columns for a base plate, steel beams else; without them the selected ones.
    #[serde(default)]
    pub hosts: Option<Vec<IdParam>>,
    /// `start`, `end` or `both` (default), for beams.
    #[serde(default)]
    pub at_end: Option<String>,
    /// The plate thickness.
    #[serde(default)]
    pub thickness: Option<QuantityParam>,
    /// The plate width; without it from the section.
    #[serde(default)]
    pub width: Option<QuantityParam>,
    /// The plate height; without it from the section.
    #[serde(default)]
    pub height: Option<QuantityParam>,
    /// The bolt diameter.
    #[serde(default)]
    pub bolt_diameter: Option<QuantityParam>,
    /// Bolt rows.
    #[serde(default)]
    pub rows: Option<i64>,
    /// Bolt columns.
    #[serde(default)]
    pub columns: Option<i64>,
}

fn connect(
    ctx: &mut Context<'_>,
    p: &ConnectionParams,
    kind: ConnectionKind,
) -> Result<MembersCreated> {
    let host_key = if kind == ConnectionKind::BasePlate {
        COLUMN
    } else {
        BEAM
    };
    let snapshot = ctx.snapshot();
    let ids: Vec<ObjectId> = match &p.hosts {
        Some(list) => list.iter().map(|IdParam(id)| *id).collect(),
        None => ctx.selection().to_vec(),
    };
    // Steel members only.
    let hosts: Vec<ObjectId> = ids
        .into_iter()
        .filter(|id| spatial::type_of(snapshot, *id).as_deref() == Some(host_key))
        .filter(|id| {
            spatial::get(snapshot, *id)
                .and_then(|o| structural::body(snapshot, &o))
                .is_some_and(|b| b.section.class == archbuilder_model::profile::Material::Steel)
        })
        .take(MAX_HOSTS)
        .collect();
    if hosts.is_empty() {
        return Err(Error::new(crate::error::codes::NOTHING_SELECTED));
    }
    let ends: &[BeamEnd] = match (kind, p.at_end.as_deref()) {
        (ConnectionKind::BasePlate, _) | (_, Some("start")) => &[BeamEnd::Start],
        (_, Some("end")) => &[BeamEnd::End],
        (_, None | Some("both")) => &BeamEnd::ALL,
        _ => return Err(invalid()),
    };
    let meters = |q: &Option<QuantityParam>, default: f64| -> Result<f64> {
        q.as_ref()
            .map_or(Ok(default), |q| crate::length(ctx, q).map(|q| q.value()))
    };
    let mut sets = Vec::new();
    for host in hosts {
        let d = Connection::new(host, kind);
        for end in ends {
            sets.push(Connection {
                end: *end,
                thickness: meters(&p.thickness, d.thickness)?,
                width: meters(&p.width, d.width)?,
                height: meters(&p.height, d.height)?,
                bolt: meters(&p.bolt_diameter, d.bolt)?,
                rows: p.rows.unwrap_or(d.rows),
                columns: p.columns.unwrap_or(d.columns),
                ..d.clone()
            });
        }
    }
    let tongue = language(ctx);
    let mut members = Vec::with_capacity(sets.len());
    for set in sets {
        if !set.sizes_ok() {
            return Err(invalid());
        }
        let snapshot = ctx.txn()?.snapshot();
        let storey = spatial::get(snapshot, set.host)
            .and_then(|o| o.header.owner)
            .ok_or_else(invalid)?;
        let name = next_name(snapshot, CONNECTION, storey, &tongue);
        let id = create(ctx, CONNECTION, Some(storey), set.values(&name))?;
        let snapshot = ctx.txn()?.snapshot();
        if spatial::get(snapshot, id).is_none_or(|o| parts(snapshot, &o).is_none()) {
            return Err(Error::new(
                archbuilder_model::error::codes::STRUCTURE_INVALID,
            ));
        }
        members.push(id);
    }
    ensure_valid(ctx)?;
    Ok(MembersCreated {
        members: members.into_iter().map(IdParam).collect(),
    })
}

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let text = |m: Msg| m.message_id;
    registry.register(CommandSpec::new(
        BASE_PLATE,
        text(Msg {
            message_id: "ab-cmd-base-plate-label",
        }),
        text(Msg {
            message_id: "ab-cmd-base-plate-description",
        }),
        |ctx: &mut Context<'_>, p: ConnectionParams| connect(ctx, &p, ConnectionKind::BasePlate),
    ))?;
    registry.register(CommandSpec::new(
        END_PLATE,
        text(Msg {
            message_id: "ab-cmd-end-plate-label",
        }),
        text(Msg {
            message_id: "ab-cmd-end-plate-description",
        }),
        |ctx: &mut Context<'_>, p: ConnectionParams| connect(ctx, &p, ConnectionKind::EndPlate),
    ))?;
    registry.register(CommandSpec::new(
        FIN_PLATE,
        text(Msg {
            message_id: "ab-cmd-fin-plate-label",
        }),
        text(Msg {
            message_id: "ab-cmd-fin-plate-description",
        }),
        |ctx: &mut Context<'_>, p: ConnectionParams| connect(ctx, &p, ConnectionKind::FinPlate),
    ))
}
