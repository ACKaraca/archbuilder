//! The sun of a plan view: `archbuilder.view.sun` turns the shadows of a place, date and time on,
//! changes them, or turns them off when called with nothing on a view that shows them.
//! `archbuilder.sun.study` draws a sheet of such plans: a row for each day, a column for each time.

use std::sync::Arc;

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use archbuilder_model::crop::Crop;
use archbuilder_model::sheet_layout::{BLOCK_HEIGHT, BORDER};
use archbuilder_model::sun::{self, Setting};
use archbuilder_model::types::{self, GRID, PLAN_VIEW, SHEET, STOREY};
use archbuilder_model::view::PlanView;
use archbuilder_model::{defaults, model_view, plan, sheet, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::model_view::free_name;
use crate::structure::{create, ensure_valid, expect, language};

/// The identifier of the sun command.
pub const VIEW_SUN: &str = "archbuilder.view.sun";
/// The identifier of the shadow-study command.
pub const SUN_STUDY: &str = "archbuilder.sun.study";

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
    let view = view_of(ctx, p.view)?;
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
    let base = old.unwrap_or_default();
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

/// Parameters of `archbuilder.sun.study`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SunStudy {
    /// The storey whose level the shadows fall on; else the lowest one.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The days, `YYYY-MM-DD`; else an equinox and both solstices.
    #[serde(default)]
    #[schemars(length(min = 1, max = 4))]
    pub dates: Option<Vec<String>>,
    /// The clock times, `HH:MM`; else 09:00, 12:00 and 15:00.
    #[serde(default)]
    #[schemars(length(min = 1, max = 5))]
    pub times: Option<Vec<String>>,
    /// Degrees north; else as in the first plan with shadows.
    #[serde(default)]
    pub latitude: Option<f64>,
    /// Degrees east; else as in the first plan with shadows.
    #[serde(default)]
    pub longitude: Option<f64>,
    /// Hours the clock is ahead of universal time; else as in the first plan with shadows.
    #[serde(default)]
    pub utc_offset: Option<f64>,
}

/// What `archbuilder.sun.study` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct StudyDrawn {
    /// The sheet.
    pub sheet: IdParam,
    /// The plans, day by day.
    pub views: Vec<IdParam>,
}

/// The paper of a study.
const PAPER: &str = "A2";
/// The scales a study takes, the largest that fits.
const SCALES: [f64; 9] = [
    50.0, 100.0, 200.0, 250.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0,
];
/// The room a title takes under its plan, in millimeters.
const TITLE: f64 = 16.0;
/// The space around the building in the plans, in meters.
const AROUND: f64 = 8.0;

/// A new sheet for a study, with the first free number.
fn study_sheet(ctx: &mut Context<'_>, tongue: &str) -> Result<IdParam> {
    let used = spatial::objects(ctx.snapshot(), SHEET);
    let (name, number) = (1..100_000)
        .map(|n| defaults::shadow_sheet(tongue, n))
        .find(|(_, n)| {
            !used
                .iter()
                .any(|s| types::text(&s.values, types::sheet::NUMBER) == Some(n))
        })
        .unwrap_or_default();
    let sheet = crate::sheet::CreateSheet {
        number,
        name: Some(name.to_owned()),
        paper: Some(PAPER.to_owned()),
        width: None,
        height: None,
        portrait: false,
        date: None,
    };
    Ok(crate::sheet::make(ctx, sheet)?.sheet)
}

fn study(ctx: &mut Context<'_>, p: SunStudy) -> Result<StudyDrawn> {
    let invalid = || Error::new(codes::VALUE_INVALID);
    let tongue = language(ctx);
    let snapshot = ctx.snapshot();
    let base = spatial::objects(snapshot, PLAN_VIEW)
        .iter()
        .find_map(|v| sun::of_view(snapshot, v.id))
        .unwrap_or_default();
    let base = Setting {
        latitude: p.latitude.unwrap_or(base.latitude),
        longitude: p.longitude.unwrap_or(base.longitude),
        utc_offset: p.utc_offset.unwrap_or(base.utc_offset),
        ..base
    };
    let year = base.date.0;
    let dates = match &p.dates {
        None => vec![(year, 3, 21), (year, 6, 21), (year, 12, 21)],
        Some(list) => list
            .iter()
            .map(|d| sun::parse_date(d).ok_or_else(invalid))
            .collect::<Result<_>>()?,
    };
    let times = match &p.times {
        None => vec![(9, 0), (12, 0), (15, 0)],
        Some(list) => list
            .iter()
            .map(|t| sun::parse_time(t).ok_or_else(invalid))
            .collect::<Result<_>>()?,
    };
    if !base.valid() || !(1..=4).contains(&dates.len()) || !(1..=5).contains(&times.len()) {
        return Err(invalid());
    }
    let storey = match p.storey {
        Some(id) => Arc::new(expect(snapshot, id.0, STOREY)?),
        None => spatial::lowest_storey(snapshot)
            .ok_or_else(|| Error::new(codes::KIND_MISMATCH).with_arg("expected", STOREY))?,
    };
    let (lo, hi) = model_view::bounds(snapshot, storey.header.owner)
        .ok_or_else(|| Error::new(codes::NOTHING_SELECTED))?;
    let crop = Crop::new(
        [lo[0] - AROUND, lo[1] - AROUND],
        [hi[0] + AROUND, hi[1] + AROUND],
    )
    .ok_or_else(invalid)?;

    let (width, height) =
        sheet::paper(PAPER).ok_or_else(|| Error::new(codes::SHEET_SIZE_INVALID))?;
    // At most five columns and four rows.
    let count = |n: usize| u8::try_from(n).map_or(1.0, f64::from);
    let cell = [
        (width - 2.0 * BORDER) / count(times.len()),
        (height - 2.0 * BORDER - BLOCK_HEIGHT) / count(dates.len()),
    ];
    let fits = |s: &f64| {
        let mm = 1000.0 / s;
        (hi[0] - lo[0] + 2.0 * AROUND) * mm <= cell[0] - TITLE / 4.0
            && (hi[1] - lo[1] + 2.0 * AROUND) * mm <= cell[1] - TITLE
    };
    let scale = SCALES.into_iter().find(fits).unwrap_or(10000.0);

    let grids = spatial::objects(snapshot, GRID);
    let grids: Vec<ObjectId> = grids.iter().map(|g| g.id).collect();
    let sheet = study_sheet(ctx, &tongue)?;
    let mut views = Vec::new();
    for (row, date) in dates.iter().enumerate() {
        for (column, time) in times.iter().enumerate() {
            let used = spatial::children(ctx.snapshot(), PLAN_VIEW, storey.id);
            let title = free_name(&used, 1, |n| {
                defaults::shadow_view(&tongue, *date, *time, n)
            });
            let mut view = PlanView::new(&title);
            view.scale = scale;
            // Seen from above everything, down to the paving.
            view.cut = 999.0;
            view.top = Some(1000.0);
            view.depth = -5.0;
            view.hidden = grids.clone();
            let mut values = view.values();
            values.resize(values.len().max(types::plan_view::CROP + 1), None);
            if let Some(slot) = values.get_mut(types::plan_view::CROP) {
                *slot = Some(crop.value());
            }
            let view = create(ctx, PLAN_VIEW, Some(storey.id), values)?;
            let setting = Setting {
                date: *date,
                time: *time,
                ..base
            };
            crate::view::set_setting(ctx, view, sun::VIEW_SETTING, Some(&setting.to_text()))?;
            // The building with its roofs, without what is inside.
            crate::view::set_setting(ctx, view, plan::SITE_VIEW, Some("shadows"))?;
            let place = crate::sheet::PlaceView {
                sheet,
                view: IdParam(view),
                x: Some(BORDER + cell[0] * (count(column) + 0.5)),
                y: Some(height - BORDER - cell[1] * (count(row) + 0.5) + TITLE / 4.0),
                title: None,
                duplicate: false,
            };
            crate::sheet::place_view(ctx, place)?;
            views.push(IdParam(view));
        }
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(vec![sheet.0]);
    Ok(StudyDrawn { sheet, views })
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
    ))?;
    registry.register(CommandSpec::new(
        SUN_STUDY,
        Msg {
            message_id: "ab-cmd-sun-study-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-sun-study-description",
        }
        .message_id,
        study,
    ))
}
