//! The sun of a plan view: `archbuilder.view.sun` turns the shadows of a place, date and time on,
//! changes them, or turns them off when called with nothing on a view that shows them.

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use archbuilder_model::spatial;
use archbuilder_model::sun::{self, Setting};
use archbuilder_model::types::PLAN_VIEW;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;

/// The identifier of the sun command.
pub const VIEW_SUN: &str = "archbuilder.view.sun";

/// What a view shows until a value is given: Istanbul at noon on the summer solstice.
const DEFAULT: Setting = Setting {
    latitude: 41.0,
    longitude: 29.0,
    date: (2026, 6, 21),
    time: (12, 0),
    utc_offset: 3.0,
};

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Parameters of `archbuilder.view.sun`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewSun {
    /// The plan view; else the one shown, else the plan of the storey.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// Degrees north.
    #[serde(default)]
    pub latitude: Option<f64>,
    /// Degrees east.
    #[serde(default)]
    pub longitude: Option<f64>,
    /// The day, `YYYY-MM-DD`.
    #[serde(default)]
    #[schemars(length(max = 10))]
    pub date: Option<String>,
    /// The clock time, `HH:MM`.
    #[serde(default)]
    #[schemars(length(max = 5))]
    pub time: Option<String>,
    /// Hours the clock is ahead of universal time.
    #[serde(default)]
    pub utc_offset: Option<f64>,
}

/// What `archbuilder.view.sun` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SunShown {
    /// The view written.
    pub view: IdParam,
    /// Whether the view shows shadows now.
    pub on: bool,
    /// Degrees from true north, clockwise.
    pub azimuth: Option<f64>,
    /// Degrees above the horizon; negative at night, when nothing casts a shadow.
    pub altitude: Option<f64>,
}

pub(crate) fn view_of(ctx: &mut Context<'_>, given: Option<IdParam>) -> Result<ObjectId> {
    let shown = ctx
        .setting(crate::annotation::VIEW_SETTING)
        .and_then(|v| v.as_str().and_then(|s| s.parse::<ObjectId>().ok()))
        .filter(|id| spatial::get(ctx.snapshot(), *id).is_some());
    let id = match given.map(|p| p.0).or(shown) {
        Some(id) => id,
        None => crate::wall::storey_for(ctx, None)?.id,
    };
    let id = crate::view::real_view(ctx, id)?;
    if spatial::type_of(ctx.txn()?.snapshot(), id).as_deref() != Some(PLAN_VIEW) {
        return Err(Error::new(codes::KIND_MISMATCH).with_arg("expected", PLAN_VIEW));
    }
    Ok(id)
}

fn view_sun(ctx: &mut Context<'_>, p: ViewSun) -> Result<SunShown> {
    let view = view_of(ctx, p.view.clone())?;
    let old = sun::of_view(ctx.txn()?.snapshot(), view);
    let bare = p.latitude.is_none()
        && p.longitude.is_none()
        && p.date.is_none()
        && p.time.is_none()
        && p.utc_offset.is_none();
    if bare && old.is_some() {
        crate::view::set_setting(ctx, view, sun::VIEW_SETTING, None)?;
        return Ok(SunShown {
            view: IdParam(view),
            on: false,
            azimuth: None,
            altitude: None,
        });
    }
    let base = old.unwrap_or(DEFAULT);
    let invalid = || Error::new(codes::VALUE_INVALID);
    let setting = Setting {
        latitude: p.latitude.unwrap_or(base.latitude),
        longitude: p.longitude.unwrap_or(base.longitude),
        date: match &p.date {
            Some(text) => sun::parse_date(text).ok_or_else(invalid)?,
            None => base.date,
        },
        time: match &p.time {
            Some(text) => sun::parse_time(text).ok_or_else(invalid)?,
            None => base.time,
        },
        utc_offset: p.utc_offset.unwrap_or(base.utc_offset),
    };
    if !setting.valid() {
        return Err(invalid());
    }
    crate::view::set_setting(ctx, view, sun::VIEW_SETTING, Some(&setting.to_text()))?;
    let at = setting.position();
    Ok(SunShown {
        view: IdParam(view),
        on: true,
        azimuth: Some(at.azimuth.to_degrees()),
        altitude: Some(at.altitude.to_degrees()),
    })
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        VIEW_SUN,
        Msg {
            message_id: "ab-cmd-view-sun-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-view-sun-description",
        }
        .message_id,
        view_sun,
    ))
}
