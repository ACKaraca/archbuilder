//! The weather of the place from a weather file, and the energy of the building hour by hour:
//! `archbuilder.weather.import`, `archbuilder.weather.remove` and `archbuilder.analysis.hourly`.

use std::io::Read as _;
use std::path::Path;

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::{FieldPath, Snapshot, Value};
use archbuilder_commands::performance::ReportParams;
use archbuilder_commands::run::project;
use archbuilder_commands::structure::ensure_valid;
use archbuilder_model::climate::Air;
use archbuilder_model::hourly::{self, Building, Hourly, Peak};
use archbuilder_model::performance::Settings;
use archbuilder_model::weather::{MAX_BYTES, MAX_FILE_BYTES, Weather, date_of};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::issue::Msg;

/// The identifier of the command that reads a weather file.
pub const WEATHER_IMPORT: &str = "archbuilder.weather.import";
/// The identifier of the command that takes the weather out of the project.
pub const WEATHER_REMOVE: &str = "archbuilder.weather.remove";
/// The identifier of the hourly energy report.
pub const ANALYSIS_HOURLY: &str = "archbuilder.analysis.hourly";

/// The year of the building hour by hour, with everything that has a shape in the way of the
/// sun; `None` without weather or when `go_on` said no.
///
/// # Errors
/// The limits of the mesh of the model.
pub fn building(
    snapshot: &Snapshot,
    settings: &Settings,
    go_on: &dyn Fn() -> bool,
) -> Result<Option<Building>> {
    let Some(weather) = Weather::of(snapshot) else {
        return Ok(None);
    };
    crate::daylight::among(snapshot, &[], |hidden| {
        hourly::building(snapshot, settings, &weather, hidden, go_on)
    })
}

/// Parameters of `archbuilder.weather.import`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WeatherFile {
    /// The weather file (EPW).
    pub path: String,
}

/// What the commands of the weather return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct WeatherKept {
    /// The place of the weather; absent when the project has none.
    pub place: Option<String>,
}

fn keep(
    ctx: &mut Context<'_>,
    weather: Option<&Weather>,
    air: Option<String>,
) -> Result<WeatherKept> {
    let text = weather.map(Weather::to_text);
    if text.as_ref().is_some_and(|t| t.len() as u64 > MAX_BYTES) {
        return Err(Error::new(crate::error::codes::WEATHER_FILE));
    }
    let id = project(ctx.snapshot())?;
    ctx.txn()?
        .modify(id, FieldPath::new("weather"), text.map(Value::String))?;
    ctx.txn()?
        .modify(id, FieldPath::new("air"), air.map(Value::String))?;
    ensure_valid(ctx)?;
    Ok(WeatherKept {
        place: weather.map(|w| w.place.clone()),
    })
}

fn import(ctx: &mut Context<'_>, p: &WeatherFile) -> Result<WeatherKept> {
    ctx.checkpoint()?;
    let mut bytes = Vec::new();
    ctx.open_read(Path::new(&p.path))?
        .take(MAX_FILE_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|e| Error::new(arc_command::error::codes::PATH_IO).with_source(e))?;
    let text = String::from_utf8_lossy(&bytes);
    let weather =
        Weather::read(&text).ok_or_else(|| Error::new(crate::error::codes::WEATHER_FILE))?;
    // A file may leave out the wind.
    let air = Air::read(&text).and_then(|a| a.to_text());
    keep(ctx, Some(&weather), air)
}

/// The most that is needed at once.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PeakLoad {
    /// In watts.
    pub power: f64,
    /// The month from 1.
    pub month: usize,
    /// The day of the month.
    pub day: usize,
    /// The hour from 0 to 23.
    pub hour: usize,
}

impl From<Peak> for PeakLoad {
    fn from(peak: Peak) -> Self {
        let (day, month) = date_of(peak.hour);
        Self {
            power: peak.power,
            month,
            day,
            hour: peak.hour % 24,
        }
    }
}

/// The year of a room or of the building.
#[derive(Debug, Serialize, JsonSchema)]
pub struct HourlyYear {
    /// The room; absent for the building.
    pub room: Option<IdParam>,
    /// Its number and name.
    pub name: String,
    /// The floor area in square meters.
    pub area: f64,
    /// The heat needed in each month, in kilowatt hours.
    pub heating: [f64; 12],
    /// The heat to take away in each month, in kilowatt hours.
    pub cooling: [f64; 12],
    /// The hour with the most heat needed.
    pub peak_heating: PeakLoad,
    /// The hour with the most heat to take away.
    pub peak_cooling: PeakLoad,
    /// The share of the sun on the windows that what stands around keeps away; 0 for the
    /// building.
    pub shade: f64,
}

fn told(found: Hourly) -> HourlyYear {
    HourlyYear {
        room: found.year.room.map(IdParam),
        name: found.year.name,
        area: found.year.area,
        heating: found.year.heating,
        cooling: found.year.cooling,
        peak_heating: found.heating.into(),
        peak_cooling: found.cooling.into(),
        shade: found.shade,
    }
}

/// What `archbuilder.analysis.hourly` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct HourlyReport {
    /// The place of the weather.
    pub place: String,
    /// All rooms together.
    pub building: HourlyYear,
    /// The rooms by storey and number.
    pub rooms: Vec<HourlyYear>,
    /// The energy bought per square meter of floor, in kilowatt hours.
    pub intensity: f64,
    /// Kilograms of carbon dioxide of the energy bought.
    pub carbon: f64,
    /// The heat needed and the heat to take away in every hour of the year, as CSV.
    pub csv: String,
}

/// The hours of `found` as CSV with their date, in watts.
#[must_use]
pub fn hours_csv(found: &Building) -> String {
    let mut out = String::from("month,day,hour,heating_w,cooling_w\n");
    for (k, [heating, cooling]) in found.load.iter().enumerate() {
        let (day, month) = date_of(k);
        out.push_str(&format!(
            "{month},{day},{},{heating:.0},{cooling:.0}\n",
            k % 24
        ));
    }
    out
}

fn report(ctx: &Context<'_>) -> Result<HourlyReport> {
    ctx.checkpoint()?;
    let settings = Settings::of(ctx.snapshot());
    let go_on = || ctx.checkpoint().is_ok();
    let found = building(ctx.snapshot(), &settings, &go_on)?;
    ctx.checkpoint()?;
    let found = found.ok_or_else(|| Error::new(crate::error::codes::NO_WEATHER))?;
    let csv = hours_csv(&found);
    Ok(HourlyReport {
        place: Weather::of(ctx.snapshot())
            .map(|w| w.place)
            .unwrap_or_default(),
        intensity: found.all.year.intensity(&settings),
        carbon: found.all.year.carbon(&settings),
        building: told(found.all),
        rooms: found.rooms.into_iter().map(told).collect(),
        csv,
    })
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            WEATHER_IMPORT,
            Msg {
                message_id: "ab-cmd-weather-import-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-weather-import-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, p: WeatherFile| import(ctx, &p),
        )
        .with_permissions([Permission::Read, Permission::Edit, Permission::FileRead]),
    )?;
    registry.register(CommandSpec::new(
        WEATHER_REMOVE,
        Msg {
            message_id: "ab-cmd-weather-remove-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-weather-remove-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, _: ReportParams| keep(ctx, None, None),
    ))?;
    registry.register(
        CommandSpec::new(
            ANALYSIS_HOURLY,
            Msg {
                message_id: "ab-cmd-analysis-hourly-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-analysis-hourly-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, _: ReportParams| report(ctx),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
