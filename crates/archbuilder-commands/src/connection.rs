//! `archbuilder.connection.*` puts steel connections on the selected columns and beams: base and
//! cap plates, end and fin plates, angle cleats, haunches, splices, gussets and stiffeners. They are edited through
//! `archbuilder.property.set` and leave with their host.

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use archbuilder_model::connection::{BeamEnd, Connection, ConnectionKind, parts};
use archbuilder_model::spatial;
use archbuilder_model::structural;
use archbuilder_model::types::CONNECTION;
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

/// The identifier of the angle-cleat command.
pub const ANGLE_CLEAT: &str = "archbuilder.connection.angle_cleat";
/// The identifier of the haunch command.
pub const HAUNCH: &str = "archbuilder.connection.haunch";
/// The identifier of the splice command.
pub const SPLICE: &str = "archbuilder.connection.splice";
/// The identifier of the gusset command.
pub const GUSSET: &str = "archbuilder.connection.gusset";
/// The identifier of the stiffener command.
pub const STIFFENER: &str = "archbuilder.connection.stiffener";
/// The identifier of the cap-plate command.
pub const CAP_PLATE: &str = "archbuilder.connection.cap_plate";

/// The most hosts one call connects.
const MAX_HOSTS: usize = 500;

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

/// Parameters of the connection commands.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConnectionParams {
    /// Steel columns for a base or cap plate, steel beams else, both for a splice or stiffeners;
    /// without them the selected ones.
    #[serde(default)]
    pub hosts: Option<Vec<IdParam>>,
    /// `start`, `end` or `both` (default; `end` for a splice). The start of a column is its foot.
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
    /// The length of a haunch, of half a splice or of a gusset beyond the end; for stiffeners the
    /// distance from the end. Without it from the section.
    #[serde(default)]
    pub reach: Option<QuantityParam>,
    /// The throat of the welds.
    #[serde(default)]
    pub weld: Option<QuantityParam>,
}

/// The ends of a member that `at_end` names for a connection of `kind`.
fn ends_of(kind: ConnectionKind, at_end: Option<&str>) -> Result<&'static [BeamEnd]> {
    Ok(match (kind, at_end) {
        (ConnectionKind::BasePlate, _) => &[BeamEnd::Start],
        (ConnectionKind::CapPlate, _) | (ConnectionKind::Splice, None) => &[BeamEnd::End],
        (_, Some("start")) => &[BeamEnd::Start],
        (_, Some("end")) => &[BeamEnd::End],
        (_, None | Some("both")) => &BeamEnd::ALL,
        _ => return Err(invalid()),
    })
}

fn connect(
    ctx: &mut Context<'_>,
    p: &ConnectionParams,
    kind: ConnectionKind,
) -> Result<MembersCreated> {
    let snapshot = ctx.snapshot();
    let ids: Vec<ObjectId> = match &p.hosts {
        Some(list) => list.iter().map(|IdParam(id)| *id).collect(),
        None => ctx.selection().to_vec(),
    };
    // Steel members only.
    let hosts: Vec<ObjectId> = ids
        .into_iter()
        .filter(|id| {
            spatial::type_of(snapshot, *id).is_some_and(|k| kind.hosts().contains(&k.as_str()))
        })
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
    let ends = ends_of(kind, p.at_end.as_deref())?;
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
                reach: meters(&p.reach, d.reach)?,
                weld: p.weld.as_ref().map(|_| meters(&p.weld, 0.0)).transpose()?,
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
#[allow(clippy::too_many_lines, reason = "one entry per connection")]
pub fn register(registry: &mut Registry) -> Result<()> {
    let kinds: [(&str, ConnectionKind, Msg, Msg); 9] = [
        (
            BASE_PLATE,
            ConnectionKind::BasePlate,
            Msg {
                message_id: "ab-cmd-base-plate-label",
            },
            Msg {
                message_id: "ab-cmd-base-plate-description",
            },
        ),
        (
            END_PLATE,
            ConnectionKind::EndPlate,
            Msg {
                message_id: "ab-cmd-end-plate-label",
            },
            Msg {
                message_id: "ab-cmd-end-plate-description",
            },
        ),
        (
            FIN_PLATE,
            ConnectionKind::FinPlate,
            Msg {
                message_id: "ab-cmd-fin-plate-label",
            },
            Msg {
                message_id: "ab-cmd-fin-plate-description",
            },
        ),
        (
            ANGLE_CLEAT,
            ConnectionKind::AngleCleat,
            Msg {
                message_id: "ab-cmd-angle-cleat-label",
            },
            Msg {
                message_id: "ab-cmd-angle-cleat-description",
            },
        ),
        (
            HAUNCH,
            ConnectionKind::Haunch,
            Msg {
                message_id: "ab-cmd-haunch-label",
            },
            Msg {
                message_id: "ab-cmd-haunch-description",
            },
        ),
        (
            SPLICE,
            ConnectionKind::Splice,
            Msg {
                message_id: "ab-cmd-splice-label",
            },
            Msg {
                message_id: "ab-cmd-splice-description",
            },
        ),
        (
            GUSSET,
            ConnectionKind::Gusset,
            Msg {
                message_id: "ab-cmd-gusset-label",
            },
            Msg {
                message_id: "ab-cmd-gusset-description",
            },
        ),
        (
            STIFFENER,
            ConnectionKind::Stiffener,
            Msg {
                message_id: "ab-cmd-stiffener-label",
            },
            Msg {
                message_id: "ab-cmd-stiffener-description",
            },
        ),
        (
            CAP_PLATE,
            ConnectionKind::CapPlate,
            Msg {
                message_id: "ab-cmd-cap-plate-label",
            },
            Msg {
                message_id: "ab-cmd-cap-plate-description",
            },
        ),
    ];
    for (id, kind, label, description) in kinds {
        registry.register(CommandSpec::new(
            id,
            label.message_id,
            description.message_id,
            move |ctx: &mut Context<'_>, p: ConnectionParams| connect(ctx, &p, kind),
        ))?;
    }
    Ok(())
}
