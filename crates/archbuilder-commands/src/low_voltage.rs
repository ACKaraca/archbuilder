//! Low voltage ([`archbuilder_model::low_voltage`]): `archbuilder.low_voltage.lay_out` places
//! data and television outlets, wireless access points and the fire alarm with their cabinets
//! and panel, and `archbuilder.low_voltage.report` counts devices, ports, loops and cable.

use std::collections::BTreeMap;

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::Snapshot;
use archbuilder_model::low_voltage::{self, Finding, Kind, Seat, Wanted};
use archbuilder_model::{ceiling, fire_water, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::family_project::{LoadLibrary, load_library};
use crate::fire_water::{against, place};
use crate::structure::ensure_valid;

/// The identifier of the command that places the devices.
pub const LOW_VOLTAGE_LAY_OUT: &str = "archbuilder.low_voltage.lay_out";
/// The identifier of the query of the devices and cables.
pub const LOW_VOLTAGE_REPORT: &str = "archbuilder.low_voltage.report";

/// How far under the storey above a device hangs where there is no ceiling, in meters.
const UNDER_SLAB: f64 = 0.25;

/// Parameters of `archbuilder.low_voltage.lay_out`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct LayOut {
    /// The storeys; all with rooms when absent.
    pub storeys: Option<Vec<IdParam>>,
    /// Whether storeys without data and television outlets get them, with the data cabinet.
    #[serde(default = "yes")]
    pub data: bool,
    /// Whether storeys without wireless access points get them.
    #[serde(default = "yes")]
    pub wireless: bool,
    /// Whether storeys without detectors, call points and sirens get them, with the panel.
    #[serde(default = "yes")]
    pub alarm: bool,
}

const fn yes() -> bool {
    true
}

/// What `archbuilder.low_voltage.lay_out` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LaidOut {
    /// The new devices.
    pub components: Vec<IdParam>,
    /// How many there are of each library family.
    pub families: BTreeMap<&'static str, usize>,
}

/// No parameters.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct NoParams {}

/// A data cabinet or an alarm panel.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CenterReport {
    /// The component.
    pub component: IdParam,
    /// Its mark, else the name of its storey.
    pub name: String,
    /// `data` or `alarm`.
    pub kind: &'static str,
    /// The devices that lead to it.
    pub devices: usize,
    /// The switches of 24 ports, or the loops of the alarm.
    pub units: usize,
    /// The cable, in meters.
    pub cable: f64,
    /// The longest cable to an outlet, in meters; 0 for an alarm.
    pub longest: f64,
}

/// Something to look at.
#[derive(Debug, Serialize, JsonSchema)]
pub struct FindingReport {
    /// `uncovered`, `long_cable`, `far_from_call_point`, `no_cabinet` or `no_panel`.
    pub finding: &'static str,
    /// The room or device.
    pub element: IdParam,
    /// Its name.
    pub name: String,
    /// The share left out in percent, or the length in meters.
    pub value: Option<f64>,
}

/// What `archbuilder.low_voltage.report` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LowVoltageReport {
    /// The cabinets and panels.
    pub centers: Vec<CenterReport>,
    /// What is wrong.
    pub findings: Vec<FindingReport>,
}

/// The library family of a kind, its width, depth and height, and how high its middle hangs on
/// a wall, all in meters.
const fn family(kind: Kind) -> (&'static str, [f64; 3], f64) {
    match kind {
        Kind::Data => ("data_outlet", [0.08, 0.04, 0.08], 0.3),
        Kind::Television => ("tv_outlet", [0.08, 0.04, 0.08], 0.3),
        Kind::Wireless => ("access_point", [0.2, 0.2, 0.04], 2.3),
        Kind::Camera => ("camera", [0.1, 0.2, 0.1], 2.3),
        Kind::Cabinet => ("data_cabinet", [0.6, 0.45, 0.6], 1.6),
        Kind::Smoke => ("smoke_detector", [0.1, 0.1, 0.05], 2.3),
        Kind::Heat => ("heat_detector", [0.1, 0.1, 0.05], 2.3),
        Kind::Call => ("fire_alarm_button", [0.1, 0.05, 0.1], 1.3),
        Kind::Siren => ("siren", [0.12, 0.08, 0.12], 2.2),
        Kind::Panel => ("fire_alarm_panel", [0.4, 0.12, 0.5], 1.5),
    }
}

/// How high above the level of `storey` the underside over `at` is: that of the ceiling, or a little under
/// the storey above.
pub(crate) fn underside(snapshot: &Snapshot, storey: ObjectId, at: [f64; 2]) -> f64 {
    let level =
        spatial::get(snapshot, storey).map_or(0.0, |s| spatial::storey_elevation(snapshot, &s));
    let over = ceiling::of_storey(snapshot, storey);
    let ceiling = over
        .iter()
        .filter(|c| c.boundary.contains(at))
        .map(|c| c.underside_at(at))
        .reduce(f64::min);
    ceiling.map_or_else(
        || {
            let rooms = fire_water::rooms(snapshot, storey);
            let top = rooms.iter().map(|r| r.top).reduce(f64::min);
            top.map_or(2.5, |t| t - level - UNDER_SLAB)
        },
        |z| z - level,
    )
}

fn lay_out(ctx: &mut Context<'_>, p: LayOut) -> Result<LaidOut> {
    let snapshot = ctx.snapshot().clone();
    let storeys: Vec<ObjectId> = p.storeys.iter().flatten().map(|id| id.0).collect();
    let wanted = Wanted {
        data: p.data,
        wireless: p.wireless,
        alarm: p.alarm,
    };
    let seats: Vec<Seat> = spatial::buildings(&snapshot)
        .iter()
        .flat_map(|b| low_voltage::seats(&snapshot, b.id, &storeys, wanted))
        .collect();
    if seats.is_empty() {
        return Err(Error::new(codes::LOW_VOLTAGE_NOTHING));
    }
    let mut keys: Vec<String> = seats.iter().map(|s| family(s.kind).0.to_owned()).collect();
    keys.sort_unstable();
    keys.dedup();
    let library = LoadLibrary {
        category: None,
        families: keys,
    };
    let types: BTreeMap<String, ObjectId> = load_library(ctx, library)?
        .families
        .into_iter()
        .filter_map(|f| Some((f.key, f.types.first()?.id.0)))
        .collect();
    let mut out = LaidOut {
        components: Vec::new(),
        families: BTreeMap::new(),
    };
    for seat in &seats {
        ctx.checkpoint()?;
        let (key, [w, d, h], middle) = family(seat.kind);
        let family_type = types
            .get(key)
            .copied()
            .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let (at, turn, offset) = match seat.inward {
            Some(inward) => {
                let (at, turn) = against(seat.at, inward, d);
                (at, turn, middle - h / 2.0)
            }
            None => (seat.at, 0.0, underside(&snapshot, seat.storey, seat.at) - h),
        };
        let place_at = (at, turn, offset);
        let id = place(
            ctx,
            seat.storey,
            family_type,
            place_at,
            [w, d],
            BTreeMap::new(),
        )?;
        out.components.push(IdParam(id));
        *out.families.entry(key).or_default() += 1;
    }
    ensure_valid(ctx)?;
    Ok(out)
}

fn report(snapshot: &Snapshot) -> LowVoltageReport {
    let found = low_voltage::report(snapshot);
    LowVoltageReport {
        centers: found
            .centers
            .into_iter()
            .map(|c| CenterReport {
                component: IdParam(c.id),
                name: c.name,
                kind: if c.alarm { "alarm" } else { "data" },
                devices: c.devices.values().sum(),
                units: c.units,
                cable: c.cable,
                longest: c.longest,
            })
            .collect(),
        findings: found
            .findings
            .into_iter()
            .map(|f| {
                let (finding, id, name, value) = match f {
                    Finding::Uncovered(id, name, open) => {
                        ("uncovered", id, name, Some(open * 100.0))
                    }
                    Finding::Long(id, name, long) => ("long_cable", id, name, Some(long)),
                    Finding::Far(id, name) => ("far_from_call_point", id, name, None),
                    Finding::NoCenter(id, name, true) => ("no_panel", id, name, None),
                    Finding::NoCenter(id, name, false) => ("no_cabinet", id, name, None),
                };
                FindingReport {
                    finding,
                    element: IdParam(id),
                    name,
                    value,
                }
            })
            .collect(),
    }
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
        message_id: "ab-cmd-low-voltage-lay-out-label",
    };
    let description = Msg {
        message_id: "ab-cmd-low-voltage-lay-out-description",
    };
    registry.register(CommandSpec::new(
        LOW_VOLTAGE_LAY_OUT,
        label.message_id,
        description.message_id,
        lay_out,
    ))?;
    let label = Msg {
        message_id: "ab-cmd-low-voltage-report-label",
    };
    let description = Msg {
        message_id: "ab-cmd-low-voltage-report-description",
    };
    registry.register(
        CommandSpec::new(
            LOW_VOLTAGE_REPORT,
            label.message_id,
            description.message_id,
            |ctx: &mut Context<'_>, _: NoParams| Ok(report(ctx.snapshot())),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
