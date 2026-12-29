//! How the rooms feel, the wind of the place and the sun on the facades:
//! `archbuilder.analysis.comfort`, `archbuilder.analysis.wind` and
//! `archbuilder.analysis.facade_sun`.

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::Snapshot;
use archbuilder_commands::loads::quoted;
use archbuilder_commands::performance::ReportParams;
use archbuilder_model::climate::{Air, CLASSES, SECTORS};
use archbuilder_model::coordinates::Coordinates;
use archbuilder_model::hourly::comfort::{self, Comfort};
use archbuilder_model::performance::Settings;
use archbuilder_model::sunshine::{self, Sunny};
use archbuilder_model::weather::Weather;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::issue::Msg;
use crate::weather::PeakLoad;

/// The identifier of the report on how the rooms feel.
pub const ANALYSIS_COMFORT: &str = "archbuilder.analysis.comfort";
/// The identifier of the report on the wind.
pub const ANALYSIS_WIND: &str = "archbuilder.analysis.wind";
/// The identifier of the report on the sun on the facades.
pub const ANALYSIS_FACADE_SUN: &str = "archbuilder.analysis.facade_sun";

/// How the rooms of `snapshot` feel over the year of its weather, with everything that has a
/// shape in the way of the sun; `None` without weather or when `go_on` said no.
///
/// # Errors
/// The limits of the mesh of the model.
pub fn rooms(
    snapshot: &Snapshot,
    settings: &Settings,
    go_on: &dyn Fn() -> bool,
) -> Result<Option<Vec<Comfort>>> {
    let Some(weather) = Weather::of(snapshot) else {
        return Ok(None);
    };
    crate::daylight::among(snapshot, &[], |hidden| {
        comfort::of(snapshot, settings, &weather, hidden, go_on)
    })
}

/// The hours of sun on the outside walls and windows on `date` (month from 1, day), with
/// everything that has a shape in the way; `None` when `go_on` said no.
///
/// # Errors
/// The limits of the mesh of the model.
pub fn facade_sun(
    snapshot: &Snapshot,
    date: (u32, u32),
    go_on: &dyn Fn() -> bool,
) -> Result<Option<Vec<Sunny>>> {
    let latitude =
        Weather::of(snapshot).map_or_else(|| Settings::of(snapshot).latitude, |w| w.latitude);
    crate::daylight::among(snapshot, &[], |hidden| {
        sunshine::of(snapshot, latitude, date, hidden, go_on)
    })
}

/// How one room feels.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RoomComfort {
    /// The room.
    pub room: Option<IdParam>,
    /// Its number and name.
    pub name: String,
    /// The floor area in square meters.
    pub area: f64,
    /// Without cooling: the share of the hours of warm days over the adaptive limit.
    pub too_warm: f64,
    /// Without cooling: by how much and how long, in kelvin hours.
    pub excess: f64,
    /// Without cooling: the hours of the nights over 26 degrees.
    pub warm_nights: u32,
    /// Without cooling: the highest temperature felt, in degrees Celsius.
    pub warmest: f64,
    /// When that is.
    pub warmest_at: PeakLoad,
    /// Heated and cooled: the share of the hours of the day with a mean vote within half a point.
    pub comfortable: f64,
    /// The mean vote farthest from neutral, from -3 (cold) to 3 (hot).
    pub vote: f64,
    /// The share of people it does not please then, in percent.
    pub displeased: f64,
}

/// What `archbuilder.analysis.comfort` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ComfortReport {
    /// The rooms by storey and number.
    pub rooms: Vec<RoomComfort>,
    /// The rooms as CSV.
    pub csv: String,
}

fn feel(ctx: &Context<'_>) -> Result<ComfortReport> {
    ctx.checkpoint()?;
    let go_on = || ctx.checkpoint().is_ok();
    let found = rooms(ctx.snapshot(), &Settings::of(ctx.snapshot()), &go_on)?;
    ctx.checkpoint()?;
    let found = found.ok_or_else(|| Error::new(codes::NO_WEATHER))?;
    let mut csv = String::from(
        "room,area_m2,too_warm_share,excess_kh,warm_night_hours,warmest_c,comfortable_share,mean_vote,displeased_percent\n",
    );
    let rooms = found
        .into_iter()
        .map(|c| {
            csv.push_str(&format!(
                "{},{:.2},{:.3},{:.0},{},{:.1},{:.3},{:.2},{:.0}\n",
                quoted(&c.name),
                c.area,
                c.over,
                c.excess,
                c.nights,
                c.warmest.power,
                c.within,
                c.vote,
                c.displeased
            ));
            RoomComfort {
                room: c.room.map(IdParam),
                name: c.name,
                area: c.area,
                too_warm: c.over,
                excess: c.excess,
                warm_nights: c.nights,
                warmest: c.warmest.power,
                warmest_at: c.warmest.into(),
                comfortable: c.within,
                vote: c.vote,
                displeased: c.displeased,
            }
        })
        .collect();
    Ok(ComfortReport { rooms, csv })
}

/// What `archbuilder.analysis.wind` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct WindReport {
    /// The hours of the year without wind.
    pub calm: u32,
    /// The hours from each of the sixteen directions, the first from north, then clockwise, in
    /// each class of speed: up to 2, 4, 6, 8, 11 m/s and more.
    pub hours: [[u32; CLASSES]; SECTORS],
    /// The direction the wind comes from most in winter, spring, summer and autumn, in degrees
    /// from north.
    pub most: [Option<f64>; 4],
    /// The mean relative humidity of each month, in percent.
    pub humidity: [f64; 12],
}

/// The direction of a sector of the rose, in degrees from north.
fn degrees(sector: usize) -> f64 {
    u32::try_from(sector).map_or(0.0, f64::from) * 22.5
}

fn wind(ctx: &Context<'_>) -> Result<WindReport> {
    let air = Air::of(ctx.snapshot()).ok_or_else(|| Error::new(codes::NO_WIND))?;
    let year = air.rose(None);
    Ok(WindReport {
        calm: year.calm,
        hours: year.hours,
        most: [0, 1, 2, 3].map(|s| air.rose(Some(s)).most().map(degrees)),
        humidity: air.damp,
    })
}

/// Parameters of `archbuilder.analysis.facade_sun`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FacadeSunParams {
    /// The month from 1; March when absent.
    #[serde(default)]
    pub month: Option<u32>,
    /// The day of the month; the 21st when absent.
    #[serde(default)]
    pub day: Option<u32>,
}

/// The sun of one room.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RoomSun {
    /// The room.
    pub room: Option<IdParam>,
    /// Its number and name.
    pub name: String,
    /// The hours of sun on the window that gets the most; absent without a window.
    pub hours: Option<f64>,
    /// Whether that is an hour and a half or more.
    pub enough: bool,
}

/// What `archbuilder.analysis.facade_sun` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct FacadeSunReport {
    /// The mean hours of sun on the walls to the north, east, south and west.
    pub sides: [f64; 4],
    /// The outside wall areas of these sides, in square meters.
    pub areas: [f64; 4],
    /// The rooms by storey and number.
    pub rooms: Vec<RoomSun>,
}

fn sun(ctx: &Context<'_>, p: &FacadeSunParams) -> Result<FacadeSunReport> {
    ctx.checkpoint()?;
    let date = (p.month.unwrap_or(3), p.day.unwrap_or(21));
    if !(1..=12).contains(&date.0) || !(1..=31).contains(&date.1) {
        return Err(Error::new(codes::NO_SUCH_DAY));
    }
    let go_on = || ctx.checkpoint().is_ok();
    let found = facade_sun(ctx.snapshot(), date, &go_on)?;
    ctx.checkpoint()?;
    let found = found.unwrap_or_default();
    let sides = sunshine::by_side(&found, Coordinates::of(ctx.snapshot()).true_north);
    Ok(FacadeSunReport {
        sides: sides.map(|s| s.0),
        areas: sides.map(|s| s.1),
        rooms: found
            .into_iter()
            .map(|r| RoomSun {
                room: r.room.map(IdParam),
                name: r.name,
                hours: r.hours,
                enough: r.hours.is_some_and(|h| h >= sunshine::LEAST),
            })
            .collect(),
    })
}

/// Registers the reports of this module (they read only).
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            ANALYSIS_COMFORT,
            Msg {
                message_id: "ab-cmd-analysis-comfort-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-analysis-comfort-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, _: ReportParams| feel(ctx),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    registry.register(
        CommandSpec::new(
            ANALYSIS_WIND,
            Msg {
                message_id: "ab-cmd-analysis-wind-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-analysis-wind-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, _: ReportParams| wind(ctx),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    registry.register(
        CommandSpec::new(
            ANALYSIS_FACADE_SUN,
            Msg {
                message_id: "ab-cmd-analysis-facade-sun-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-analysis-facade-sun-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, p: FacadeSunParams| sun(ctx, &p),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
