//! `archbuilder.view.color_rooms`: colours the rooms of a plan view by name, department, area or
//! any other value, in own colours when they are given, and places the legend on the sheet.

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use archbuilder_model::color_scheme::{self, By};
use archbuilder_model::{spatial, view};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;

/// The identifier of the colour scheme command.
pub const VIEW_COLOR_ROOMS: &str = "archbuilder.view.color_rooms";

/// The farthest a legend lies from the corner of the sheet, in millimeters.
const FARTHEST: f64 = 10_000.0;

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Parameters of `archbuilder.view.color_rooms`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ColorRooms {
    /// The plan view; else the one shown, else the plan of the storey.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// `name`, `department`, another column of the room schedule such as `area` or
    /// `floor_finish`, `parameter:` and the identifier of a project parameter, or `none`. Without
    /// any other parameter an absent one steps through none, name and department.
    #[serde(default)]
    #[schemars(length(max = 64))]
    pub by: Option<String>,
    /// The numbers between two ranges, rising, in base units (meters, square meters); an empty
    /// list for ranges by themselves.
    #[serde(default)]
    #[schemars(length(max = 20))]
    pub bands: Option<Vec<f64>>,
    /// Own colours, added to those the view has.
    #[serde(default)]
    #[schemars(length(max = 200))]
    pub colors: Vec<OwnColor>,
    /// The upper left corner of the legend on the sheet, `[x, y]` in millimeters; an empty list
    /// for right of the drawing.
    #[serde(default)]
    #[schemars(length(max = 2))]
    pub legend: Option<Vec<f64>>,
}

/// The own colour of one line of the legend.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OwnColor {
    /// The `key` of the line.
    #[schemars(length(min = 1, max = 256))]
    pub key: String,
    /// The colour, `#rrggbb`; absent for the colour it gets by itself.
    #[serde(default)]
    #[schemars(length(min = 7, max = 7))]
    pub color: Option<String>,
}

/// One line of the legend.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LegendLine {
    /// What an own colour names the line by.
    pub key: String,
    /// The value the rooms share.
    pub value: String,
    /// Their colour as red, green and blue from 0 to 1.
    pub color: [f32; 3],
    /// How many rooms have it.
    pub rooms: usize,
}

/// What `archbuilder.view.color_rooms` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Colored {
    /// The view written.
    pub view: IdParam,
    /// The scheme now shown, as the parameter `by`.
    pub by: String,
    /// The legend of the view's storey.
    pub legend: Vec<LegendLine>,
}

fn color_rooms(ctx: &mut Context<'_>, p: ColorRooms) -> Result<Colored> {
    let id = crate::sun::view_of(ctx, p.view)?;
    let old = color_scheme::of_view(ctx.txn()?.snapshot(), id);
    let bad = |what: &str| Error::new(codes::VALUE_INVALID).with_arg("field", what.to_owned());
    let kept = old.as_ref().map(|s| s.by.clone());
    let steps = p.bands.is_none() && p.colors.is_empty() && p.legend.is_none();
    let by = match p.by.as_deref() {
        None if !steps => kept.clone(),
        None => match kept {
            None => Some(By::Name),
            Some(By::Name) => Some(By::Department),
            Some(_) => None,
        },
        Some("none") => None,
        Some(word) => Some(By::parse(word).ok_or_else(|| bad("by"))?),
    };
    if by.is_none() && !steps {
        return Err(bad("by"));
    }
    if let Some(By::Parameter(parameter)) = &by {
        let known = spatial::type_of(ctx.txn()?.snapshot(), *parameter);
        if known.as_deref() != Some(archbuilder_model::types::PARAMETER) {
            return Err(bad("by"));
        }
    }
    let word = by.as_ref().map(By::word);
    let mut set = |key: &str, value: Option<&str>| crate::view::set_setting(ctx, id, key, value);
    set(color_scheme::VIEW_SETTING, word.as_deref())?;
    // Another value has other ranges and other lines.
    let same = by == old.as_ref().map(|s| s.by.clone());
    if let Some(bands) = p.bands {
        let text: Vec<String> = bands.iter().map(f64::to_string).collect();
        let text = text.join(";");
        if !text.is_empty() && color_scheme::bands(&text).is_none() {
            return Err(bad("bands"));
        }
        set(
            color_scheme::BANDS,
            Some(text.as_str()).filter(|t| !t.is_empty()),
        )?;
    } else if !same {
        set(color_scheme::BANDS, None)?;
    }
    let mut colors = old.filter(|_| same).map(|s| s.colors).unwrap_or_default();
    for own in p.colors {
        if own.key.contains(['\n', '\t']) {
            return Err(bad("colors"));
        }
        match own.color {
            Some(color) => {
                let color = color_scheme::color_of(&color).ok_or_else(|| bad("colors"))?;
                colors.insert(own.key, color);
            }
            None => {
                colors.remove(&own.key);
            }
        }
    }
    let text = color_scheme::colors_text(&colors);
    set(
        color_scheme::COLORS,
        Some(text.as_str()).filter(|t| !t.is_empty()),
    )?;
    if let Some(place) = p.legend {
        let text = match place.as_slice() {
            [] => None,
            [x, y] if x.abs() <= FARTHEST && y.abs() <= FARTHEST => Some(format!("{x},{y}")),
            _ => return Err(bad("legend")),
        };
        set(color_scheme::LEGEND, text.as_deref())?;
    }
    let snapshot = ctx.txn()?.snapshot();
    let storey = spatial::get(snapshot, id)
        .and_then(|o| view::levels_of(snapshot, &o))
        .map(|(storey, _, _)| storey);
    let legend = color_scheme::of_view(snapshot, id)
        .zip(storey)
        .map(|(scheme, storey)| color_scheme::legend(snapshot, storey, &scheme, '.'))
        .unwrap_or_default();
    Ok(Colored {
        view: IdParam(id),
        by: word.unwrap_or_else(|| "none".to_owned()),
        legend: legend
            .into_iter()
            .map(|e| LegendLine {
                key: e.key,
                value: e.value,
                color: [e.color.r, e.color.g, e.color.b],
                rooms: e.rooms.len(),
            })
            .collect(),
    })
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        VIEW_COLOR_ROOMS,
        Msg {
            message_id: "ab-cmd-view-color-rooms-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-view-color-rooms-description",
        }
        .message_id,
        color_rooms,
    ))
}
