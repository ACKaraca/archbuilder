//! Solar panels ([`archbuilder_model::solar`]): `archbuilder.solar.place` lays them on the slopes
//! of roofs and in rows on flat ones. What they make is told by `archbuilder.solar.report`, which
//! needs the shape of the whole model.

use std::collections::BTreeMap;

use arc_base::{Dimension, Error, ObjectId, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use archbuilder_model::expr::{Evaluated, Stored};
use archbuilder_model::family::library::solar::{KEY, PARAMETERS};
use archbuilder_model::family::loaded::{self, Component};
use archbuilder_model::performance::Settings;
use archbuilder_model::solar::{self, Layout, Seat};
use archbuilder_model::spatial;
use archbuilder_model::types::{COMPONENT, FLOOR, ROOF};
use archbuilder_model::weather::Weather;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::family_project::{LoadLibrary, load_library, resolve_type};
use crate::structure::{create, ensure_valid};

/// Identifier of the command that lays panels on roofs.
pub const SOLAR_PLACE: &str = "archbuilder.solar.place";

struct Message {
    message_id: &'static str,
}

/// How a panel lies.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Orientation {
    /// The way more power fits.
    #[default]
    Best,
    /// The long side up the slope.
    Upright,
    /// The long side along the eaves.
    Lying,
}

/// Parameters of `archbuilder.solar.place`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlaceSolar {
    /// The roofs and slabs; the selected ones when absent, else every roof, else the slabs open
    /// to the sky.
    #[serde(default)]
    pub hosts: Option<Vec<IdParam>>,
    /// A type of the panel family by identifier or name; the library's panels when absent.
    #[serde(default, rename = "type")]
    pub panel: Option<String>,
    /// Without `type`: the larger panels of the library.
    #[serde(default)]
    pub large: bool,
    /// Without `type`: which way the panels lie.
    #[serde(default)]
    pub orientation: Orientation,
    /// The clear edge around the panels; 0.3 m when absent.
    #[serde(default)]
    pub margin: Option<QuantityParam>,
    /// The gap between panels; 20 mm when absent.
    #[serde(default)]
    pub gap: Option<QuantityParam>,
    /// A flat roof: how the panels lean from level; 15° when absent.
    #[serde(default)]
    pub tilt: Option<QuantityParam>,
    /// A flat roof: where the panels face, clockwise from true north; toward the equator along
    /// the building when absent.
    #[serde(default)]
    pub azimuth: Option<QuantityParam>,
    /// A flat roof: the clear way between rows; when absent, wide enough that no row shades the
    /// next at noon on the shortest day.
    #[serde(default)]
    pub rows: Option<QuantityParam>,
    /// The least a slope gets from the sun to be used, in percent of the best lean; 85 when
    /// absent.
    #[serde(default)]
    pub least: Option<f64>,
    /// The most peak power to lay, in kilowatts.
    #[serde(default)]
    pub most: Option<f64>,
    /// Only take the panels off these roofs.
    #[serde(default)]
    pub remove: bool,
}

/// What `archbuilder.solar.place` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SolarPlaced {
    /// The panels.
    pub panels: Vec<IdParam>,
    /// Their peak power together, in kilowatts.
    pub power: f64,
}

fn invalid() -> Error {
    Error::new(PARAMS_INVALID)
}

fn hosts(ctx: &Context<'_>, given: Option<&Vec<IdParam>>) -> Result<Vec<ObjectId>> {
    let is = |id: &ObjectId| {
        matches!(
            spatial::type_of(ctx.snapshot(), *id).as_deref(),
            Some(ROOF | FLOOR)
        )
    };
    if let Some(ids) = given {
        return if !ids.is_empty() && ids.iter().all(|i| is(&i.0)) {
            Ok(ids.iter().map(|i| i.0).collect())
        } else {
            Err(invalid())
        };
    }
    let selected: Vec<ObjectId> = ctx.selection().iter().copied().filter(is).collect();
    Ok(if selected.is_empty() {
        solar::hosts(ctx.snapshot())
    } else {
        selected
    })
}

/// The panel types to try, with their sizes and peak power.
fn choices(ctx: &mut Context<'_>, p: &PlaceSolar) -> Result<Vec<(ObjectId, [f64; 2], f64)>> {
    let library = LoadLibrary {
        category: None,
        families: vec![KEY.to_owned()],
    };
    load_library(ctx, library)?;
    let snapshot = ctx.txn()?.snapshot();
    let all = solar::types(snapshot);
    let found: Vec<_> = if let Some(text) = &p.panel {
        let id = resolve_type(snapshot, text)?.id;
        all.into_iter().filter(|t| t.0 == id).collect()
    } else {
        // The library's types, whatever they were made since: the small ones are under 2 m long.
        all.into_iter()
            .filter(|(_, size, _)| (size[0].max(size[1]) > 2.0) == p.large)
            .filter(|(_, size, _)| match p.orientation {
                Orientation::Best => true,
                Orientation::Upright => size[1] >= size[0],
                Orientation::Lying => size[0] > size[1],
            })
            .collect()
    };
    if found.is_empty() {
        return Err(Error::new(codes::KIND_MISMATCH));
    }
    Ok(found)
}

fn layout(ctx: &Context<'_>, p: &PlaceSolar) -> Result<Layout> {
    let meters = |q: Option<&QuantityParam>| -> Result<Option<f64>> {
        q.map(|q| crate::length(ctx, q).map(|q| q.value()))
            .transpose()
    };
    let angle = |q: Option<&QuantityParam>| -> Result<Option<f64>> {
        q.map(|q| ctx.quantity(q, Dimension::ANGLE).map(|q| q.value()))
            .transpose()
    };
    let layout = Layout {
        size: [1.0, 1.0],
        margin: meters(p.margin.as_ref())?.unwrap_or(0.3),
        gap: meters(p.gap.as_ref())?.unwrap_or(0.02),
        tilt: angle(p.tilt.as_ref())?.unwrap_or(15.0_f64.to_radians()),
        azimuth: angle(p.azimuth.as_ref())?,
        rows: meters(p.rows.as_ref())?,
        least: p.least.unwrap_or(85.0) / 100.0,
    };
    if !layout.valid() || p.most.is_some_and(|m| !m.is_finite() || m <= 0.0) {
        return Err(invalid());
    }
    Ok(layout)
}

fn place(ctx: &mut Context<'_>, p: PlaceSolar) -> Result<SolarPlaced> {
    let hosts = hosts(ctx, p.hosts.as_ref())?;
    let layout = layout(ctx, &p)?;
    for host in &hosts {
        for id in solar::standing_on(ctx.txn()?.snapshot(), *host) {
            ctx.txn()?.delete(id)?;
        }
    }
    if p.remove {
        ensure_valid(ctx)?;
        return Ok(SolarPlaced {
            panels: Vec::new(),
            power: 0.0,
        });
    }
    let choices = choices(ctx, &p)?;
    let settings = Settings::of(ctx.snapshot());
    let weather = Weather::of(ctx.snapshot());
    let latitude = weather.as_ref().map_or(settings.latitude, |w| w.latitude);
    let year = solar::year(&settings, weather.as_ref());
    let mut made = Vec::new();
    let mut power = 0.0;
    for host in hosts {
        ctx.checkpoint()?;
        let snapshot = ctx.txn()?.snapshot().clone();
        let storey = spatial::get(&snapshot, host)
            .and_then(|o| o.header.owner)
            .ok_or_else(invalid)?;
        let level = spatial::get(&snapshot, storey)
            .map_or(0.0, |s| spatial::storey_elevation(&snapshot, &s));
        let best = choices
            .iter()
            .map(|(id, size, watts)| {
                let layout = Layout {
                    size: *size,
                    ..layout
                };
                let seats = solar::seats(&snapshot, host, &layout, &year, latitude);
                (*id, *watts, seats)
            })
            .max_by(|a, b| {
                #[expect(clippy::cast_precision_loss, reason = "a small count")]
                let whole = |c: &(ObjectId, f64, Vec<Seat>)| c.1 * c.2.len() as f64;
                whole(a).total_cmp(&whole(b))
            });
        let Some((family_type, watts, seats)) = best else {
            continue;
        };
        for seat in seats {
            if made.len() >= solar::MAX_PANELS
                || p.most.is_some_and(|m| power + watts / 1000.0 > m + 1.0e-9)
            {
                break;
            }
            power += watts / 1000.0;
            let lean = Stored::Literal(Evaluated::Number(seat.tilt));
            let panel = Component {
                work_plane: None,
                id: storey,
                storey: Some(storey),
                name: String::new(),
                family_type,
                offset: seat.at[2] - level,
                origin: [seat.at[0], seat.at[1]],
                rotation: seat.rotation,
                mirror: false,
                values: BTreeMap::from([(PARAMETERS[4].to_owned(), lean)]),
            };
            made.push(create(ctx, COMPONENT, Some(storey), panel.record())?);
        }
    }
    if made.is_empty() {
        return Err(Error::new(codes::NO_SOLAR));
    }
    ensure_valid(ctx)?;
    loaded::check_components(ctx.txn()?.snapshot(), Some(&made))?;
    ctx.set_selection_after(made.clone());
    Ok(SolarPlaced {
        panels: made.into_iter().map(IdParam).collect(),
        power,
    })
}

/// Registers the command of this module.
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Message {
        message_id: "ab-cmd-solar-place-label",
    };
    let description = Message {
        message_id: "ab-cmd-solar-place-description",
    };
    registry.register(CommandSpec::new(
        SOLAR_PLACE,
        label.message_id,
        description.message_id,
        place,
    ))
}
