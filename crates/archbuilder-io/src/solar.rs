//! The electricity of the solar panels, with everything that has a shape in the way of the sun:
//! `archbuilder.solar.report`.

use arc_base::{Error, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::Snapshot;
use arc_mesh::TriMesh;
use archbuilder_model::mass::{self, Mass};
use archbuilder_model::performance::Settings;
use archbuilder_model::solar::{self, Field};
use archbuilder_model::spatial;
use archbuilder_model::types::MASS;
use archbuilder_model::wall::inside_outline;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::issue::Msg;

/// Identifier of the report.
pub const SOLAR_REPORT: &str = "archbuilder.solar.report";
/// The share usually lost to heat, dirt, cables and the inverter.
pub const LOSSES: f64 = 0.14;

/// What the panels of `snapshot` make, by where they face. `go_on` is asked between panels and
/// ends the work when it says no.
///
/// # Errors
/// The limits of the mesh of the model.
pub fn fields(snapshot: &Snapshot, losses: f64, go_on: &dyn Fn() -> bool) -> Result<Vec<Field>> {
    let settings = Settings::of(snapshot);
    // Masses stand for the buildings around; one over the panels is the building's own.
    let panels = solar::panels(snapshot);
    let around: Vec<TriMesh> = spatial::objects(snapshot, MASS)
        .iter()
        .filter(|o| {
            Mass::from_values(&o.values).is_some_and(|m| {
                !m.void
                    && !panels.iter().any(|p| {
                        let [x, y, _] = p.points[0];
                        inside_outline(&m.points, [x, y])
                    })
            })
        })
        .filter_map(|o| Some(mass::body(snapshot, o)?.0))
        .collect();
    crate::daylight::among(snapshot, &around, |hidden| {
        solar::fields(snapshot, &settings, losses, hidden, go_on)
    })
}

/// Parameters of `archbuilder.solar.report`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SolarParams {
    /// What is lost to heat, dirt, cables and the inverter, in percent; 14 when absent.
    #[serde(default)]
    pub losses: Option<f64>,
}

/// The panels that face one way.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SolarField {
    /// The panels.
    pub panels: Vec<IdParam>,
    /// Their peak power in kilowatts.
    pub power: f64,
    /// Where they face, in degrees clockwise from true north.
    pub azimuth: f64,
    /// Their lean from level in degrees.
    pub tilt: f64,
    /// The electricity in each month, in kilowatt hours.
    pub made: [f64; 12],
    /// The share of the sun the model around keeps away, in percent.
    pub shade: f64,
}

/// What `archbuilder.solar.report` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SolarReport {
    /// The panels by where they face, the most electricity first.
    pub fields: Vec<SolarField>,
    /// The peak power in kilowatts.
    pub power: f64,
    /// The electricity of a year, in kilowatt hours.
    pub made: f64,
    /// The electricity the building uses in a year, in kilowatt hours.
    pub used: f64,
    /// Kilograms of carbon dioxide the electricity made spares in a year.
    pub carbon: f64,
}

fn report(ctx: &Context<'_>, p: &SolarParams) -> Result<SolarReport> {
    let losses = p.losses.map_or(LOSSES, |l| l / 100.0);
    if !(0.0..=0.9).contains(&losses) {
        return Err(Error::new(PARAMS_INVALID));
    }
    ctx.checkpoint()?;
    let found = fields(ctx.snapshot(), losses, &|| ctx.checkpoint().is_ok())?;
    ctx.checkpoint()?;
    let settings = Settings::of(ctx.snapshot());
    let made = found.iter().map(Field::yearly).sum();
    Ok(SolarReport {
        power: found.iter().map(|f| f.power).sum(),
        made,
        used: solar::used(ctx.snapshot(), &settings),
        carbon: made * settings.power_carbon,
        fields: found
            .into_iter()
            .map(|f| SolarField {
                power: f.power,
                azimuth: f.azimuth.to_degrees(),
                tilt: f.tilt.to_degrees(),
                made: f.made,
                shade: f.shade * 100.0,
                panels: f.panels.into_iter().map(IdParam).collect(),
            })
            .collect(),
    })
}

/// Registers `archbuilder.solar.report` (reads only).
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            SOLAR_REPORT,
            Msg {
                message_id: "ab-cmd-solar-report-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-solar-report-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, p: SolarParams| report(ctx, &p),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
