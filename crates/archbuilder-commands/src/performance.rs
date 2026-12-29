//! The yearly figures of the building.
//!
//! - `archbuilder.analysis.settings`: the climate, the equipment and the glass the project is
//!   reckoned with.
//! - `archbuilder.analysis.energy`: the energy of a year by month and by room, also as CSV.
//! - `archbuilder.analysis.carbon`: the carbon of the materials and of the yearly energy, also as
//!   CSV.

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::{FieldPath, Value};
use archbuilder_model::performance::{self, Settings};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::loads::quoted;
use crate::run::project;
use crate::structure::ensure_valid;

/// The identifier of the command that sets what the yearly figures are reckoned with.
pub const ANALYSIS_SETTINGS: &str = "archbuilder.analysis.settings";
/// The identifier of the energy report.
pub const ANALYSIS_ENERGY: &str = "archbuilder.analysis.energy";
/// The identifier of the carbon report.
pub const ANALYSIS_CARBON: &str = "archbuilder.analysis.carbon";

/// Parameters of `archbuilder.analysis.settings`; only what is given changes.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetAnalysis {
    /// Degrees north.
    #[serde(default)]
    pub latitude: Option<f64>,
    /// The mean temperature outside in January.
    #[serde(default)]
    pub january: Option<f64>,
    /// The mean temperature outside in July.
    #[serde(default)]
    pub july: Option<f64>,
    /// The share of the sun that comes through the sky in January, 0.05 to 0.8.
    #[serde(default)]
    pub winter_sun: Option<f64>,
    /// The share of the sun that comes through the sky in July, 0.05 to 0.8.
    #[serde(default)]
    pub summer_sun: Option<f64>,
    /// U-value of windows.
    #[serde(default)]
    pub window_u: Option<f64>,
    /// U-value of doors.
    #[serde(default)]
    pub door_u: Option<f64>,
    /// U-value of the roof.
    #[serde(default)]
    pub roof_u: Option<f64>,
    /// U-value of the lowest floor.
    #[serde(default)]
    pub floor_u: Option<f64>,
    /// The share of the year people, lighting and equipment are at work, 0 to 1.
    #[serde(default)]
    pub in_use: Option<f64>,
    /// Warm water per person and year, in kilowatt hours.
    #[serde(default)]
    pub water: Option<f64>,
    /// The heat a unit of energy gives.
    #[serde(default)]
    pub heating_yield: Option<f64>,
    /// The cold a unit of electricity gives.
    #[serde(default)]
    pub cooling_yield: Option<f64>,
    /// Kilograms of carbon dioxide per kilowatt hour of the energy that heats.
    #[serde(default)]
    pub heat_carbon: Option<f64>,
    /// Kilograms of carbon dioxide per kilowatt hour of electricity.
    #[serde(default)]
    pub power_carbon: Option<f64>,
    /// The light the glass of the windows lets through, 0 to 1.
    #[serde(default)]
    pub glass: Option<f64>,
    /// The height the daylight is wanted at, over the floor, in meters.
    #[serde(default)]
    pub desk: Option<f64>,
    /// The heat a meter around a window lets through beside its area, in watts per kelvin.
    #[serde(default)]
    pub bridge_window: Option<f64>,
    /// The heat a meter of outside wall lets through where the floors meet it.
    #[serde(default)]
    pub bridge_edge: Option<f64>,
    /// How much colder the rooms may be at night, in kelvin; the hourly figures only.
    #[serde(default)]
    pub night: Option<f64>,
    /// The share of the sun blinds keep out when it is strong, 0 to 1; the hourly figures only.
    #[serde(default)]
    pub blinds: Option<f64>,
    /// The times an hour open windows change the air of a room; the comfort only.
    #[serde(default)]
    pub open_air: Option<f64>,
    /// What people do, in met, 0.8 to 4; the comfort only.
    #[serde(default)]
    pub activity: Option<f64>,
    /// What people wear on cold days, in clo; the comfort only.
    #[serde(default)]
    pub winter_clothes: Option<f64>,
    /// What people wear on warm days, in clo; the comfort only.
    #[serde(default)]
    pub summer_clothes: Option<f64>,
}

/// What `archbuilder.analysis.settings` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SetAnalysisResult {
    /// Whether anything changed.
    pub changed: bool,
}

fn set(ctx: &mut Context<'_>, p: &SetAnalysis) -> Result<SetAnalysisResult> {
    let before = Settings::of(ctx.snapshot());
    let mut new = before;
    for (value, given) in [
        (&mut new.latitude, p.latitude),
        (&mut new.january, p.january),
        (&mut new.july, p.july),
        (&mut new.winter_sun, p.winter_sun),
        (&mut new.summer_sun, p.summer_sun),
        (&mut new.window_u, p.window_u),
        (&mut new.door_u, p.door_u),
        (&mut new.roof_u, p.roof_u),
        (&mut new.floor_u, p.floor_u),
        (&mut new.in_use, p.in_use),
        (&mut new.water, p.water),
        (&mut new.heating_yield, p.heating_yield),
        (&mut new.cooling_yield, p.cooling_yield),
        (&mut new.heat_carbon, p.heat_carbon),
        (&mut new.power_carbon, p.power_carbon),
        (&mut new.glass, p.glass),
        (&mut new.desk, p.desk),
        (&mut new.bridge_window, p.bridge_window),
        (&mut new.bridge_edge, p.bridge_edge),
        (&mut new.night, p.night),
        (&mut new.blinds, p.blinds),
        (&mut new.open_air, p.open_air),
        (&mut new.activity, p.activity),
        (&mut new.winter_clothes, p.winter_clothes),
        (&mut new.summer_clothes, p.summer_clothes),
    ] {
        *value = given.unwrap_or(*value);
    }
    let text = new
        .to_text()
        .filter(|_| new.valid())
        .ok_or_else(|| Error::new(arc_command::error::codes::PARAMS_INVALID))?;
    let changed = new != before;
    if changed {
        let id = project(ctx.snapshot())?;
        let value = Some(Value::String(text));
        ctx.txn()?
            .modify(id, FieldPath::new("performance"), value)?;
        ensure_valid(ctx)?;
    }
    Ok(SetAnalysisResult { changed })
}

/// The reports take no parameters.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReportParams {}

/// The year of one room, in kilowatt hours.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RoomYear {
    /// The room.
    pub room: IdParam,
    /// Its number and name.
    pub name: String,
    /// Floor area in square meters.
    pub area: f64,
    /// The heat needed.
    pub heating: f64,
    /// The heat to take away.
    pub cooling: f64,
    /// Whether a wall without known materials took an assumed U-value.
    pub assumed: bool,
}

/// What `archbuilder.analysis.energy` returns, in kilowatt hours a year.
#[derive(Debug, Serialize, JsonSchema)]
pub struct EnergyReport {
    /// The rooms by storey and number.
    pub rooms: Vec<RoomYear>,
    /// The heat needed in each month.
    pub heating: [f64; 12],
    /// The heat to take away in each month.
    pub cooling: [f64; 12],
    /// The energy bought for heating and warm water.
    pub bought_heat: f64,
    /// The electricity bought for cooling.
    pub bought_cooling: f64,
    /// The electricity of the lighting.
    pub lighting: f64,
    /// The electricity of the equipment.
    pub equipment: f64,
    /// The energy bought per square meter of floor.
    pub intensity: f64,
    /// Kilograms of carbon dioxide of the energy bought.
    pub carbon: f64,
    /// The rooms as CSV.
    pub csv: String,
}

fn energy(ctx: &Context<'_>) -> EnergyReport {
    let settings = Settings::of(ctx.snapshot());
    let (all, rooms) = performance::energy(ctx.snapshot(), &settings);
    let [bought_heat, bought_cooling, lighting, equipment] = all.bought(&settings);
    let mut csv = String::from("room,area_m2,heating_kwh,cooling_kwh\n");
    let rooms = rooms
        .into_iter()
        .filter_map(|year| {
            let row = RoomYear {
                room: IdParam(year.room?),
                heating: year.heating.iter().sum(),
                cooling: year.cooling.iter().sum(),
                name: year.name,
                area: year.area,
                assumed: year.assumed,
            };
            csv.push_str(&format!(
                "{},{:.2},{:.0},{:.0}\n",
                quoted(&row.name),
                row.area,
                row.heating,
                row.cooling
            ));
            Some(row)
        })
        .collect();
    EnergyReport {
        rooms,
        heating: all.heating,
        cooling: all.cooling,
        bought_heat,
        bought_cooling,
        lighting,
        equipment,
        intensity: all.intensity(&settings),
        carbon: all.carbon(&settings),
        csv,
    }
}

/// The carbon of one material.
#[derive(Debug, Serialize, JsonSchema)]
pub struct MaterialCarbon {
    /// The material; the type key for windows and doors.
    pub material: String,
    /// The number of elements.
    pub elements: usize,
    /// The mass in kilograms.
    pub mass: f64,
    /// The carbon dioxide equivalent in kilograms.
    pub carbon: f64,
    /// Whether the density or the carbon factor of the material is missing.
    pub unknown: bool,
}

/// What `archbuilder.analysis.carbon` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CarbonReport {
    /// The materials, the largest first.
    pub materials: Vec<MaterialCarbon>,
    /// Kilograms of carbon dioxide equivalent of all of them.
    pub embodied: f64,
    /// The same per square meter of the enclosed rooms.
    pub per_area: f64,
    /// Kilograms of carbon dioxide of the energy of one year.
    pub yearly: f64,
    /// The materials as CSV.
    pub csv: String,
}

fn carbon(ctx: &Context<'_>) -> CarbonReport {
    let settings = Settings::of(ctx.snapshot());
    let (all, _) = performance::energy(ctx.snapshot(), &settings);
    let mut csv = String::from("material,elements,mass_kg,carbon_kg\n");
    let materials: Vec<MaterialCarbon> = performance::carbon(ctx.snapshot())
        .into_iter()
        .map(|m| {
            csv.push_str(&format!(
                "{},{},{:.0},{:.0}\n",
                quoted(&m.material),
                m.elements,
                m.mass,
                m.carbon
            ));
            MaterialCarbon {
                material: m.material,
                elements: m.elements,
                mass: m.mass,
                carbon: m.carbon,
                unknown: m.unknown,
            }
        })
        .collect();
    let embodied = materials.iter().map(|m| m.carbon).sum();
    CarbonReport {
        embodied,
        per_area: if all.area > 0.0 {
            embodied / all.area
        } else {
            0.0
        },
        yearly: all.carbon(&settings),
        materials,
        csv,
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
    registry.register(CommandSpec::new(
        ANALYSIS_SETTINGS,
        Msg {
            message_id: "ab-cmd-analysis-settings-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-analysis-settings-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, p: SetAnalysis| set(ctx, &p),
    ))?;
    registry.register(
        CommandSpec::new(
            ANALYSIS_ENERGY,
            Msg {
                message_id: "ab-cmd-analysis-energy-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-analysis-energy-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, _: ReportParams| Ok(energy(ctx)),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    registry.register(
        CommandSpec::new(
            ANALYSIS_CARBON,
            Msg {
                message_id: "ab-cmd-analysis-carbon-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-analysis-carbon-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, _: ReportParams| Ok(carbon(ctx)),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
