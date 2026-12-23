//! `archbuilder.wall.draw`: walls in one of the shapes of [`archbuilder_model::shape`], one wall
//! per segment in one transaction, joined by the rules of walls drawn one by one.

use std::sync::Arc;

use arc_base::{Error, Result};
use arc_command::prompt::{
    Accept, KeywordOption, PointDims, Prompt, PromptInput, PromptMachine, PromptState, Step,
};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use arc_doc::{FieldPath, Value};
use archbuilder_model::shape::{self, MAX_SIDES, MIN_SIDES, Segment, Shape};
use archbuilder_model::units::{decimal_separator, length_text};
use archbuilder_model::wall::JoinStyle;
use archbuilder_model::{spatial, types};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

use crate::error::codes;
use crate::structure::{LANGUAGE_SETTING, ensure_valid};
use crate::wall::{self, CreateWall, LocationLineParam, Msg, Shown, WallCreated};

/// The identifier of the command that draws walls in a shape.
pub const WALL_DRAW: &str = "archbuilder.wall.draw";

/// The sides of a polygon when none are given.
pub const DEFAULT_SIDES: u32 = 6;

/// The most a shape is offset or its corners rounded, in meters.
const MAX_REACH: f64 = 1_000.0;

/// A shape of `archbuilder.wall.draw` and what its points are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DrawShape {
    /// A corner and the corner across from it.
    Rectangle,
    /// The center and a corner.
    Polygon,
    /// The center and the middle of a side.
    PolygonOutside,
    /// The center and a point on the circle.
    Circle,
    /// The center, the start and the direction of the end; the shorter arc.
    ArcCenter,
}

impl DrawShape {
    /// Every shape.
    pub const ALL: [Self; 5] = [
        Self::Rectangle,
        Self::Polygon,
        Self::PolygonOutside,
        Self::Circle,
        Self::ArcCenter,
    ];

    /// The name the parameter takes.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Rectangle => "rectangle",
            Self::Polygon => "polygon",
            Self::PolygonOutside => "polygon_outside",
            Self::Circle => "circle",
            Self::ArcCenter => "arc_center",
        }
    }

    /// The points that define the shape.
    #[must_use]
    pub fn points(self) -> usize {
        match self {
            Self::ArcCenter => 3,
            _ => 2,
        }
    }

    /// Whether the shape has straight corners a radius can round.
    #[must_use]
    pub fn has_corners(self) -> bool {
        matches!(self, Self::Rectangle | Self::Polygon | Self::PolygonOutside)
    }
}

/// The baselines of the walls of a shape, for the command and for the preview of it: the shape
/// through `points`, moved `offset` outward (to the left of an open shape) and its corners rounded
/// by `radius`. `None` when that gives no walls.
#[must_use]
pub fn path(
    shape: DrawShape,
    points: &[[f64; 2]],
    sides: u32,
    offset: f64,
    radius: f64,
) -> Option<Vec<Segment>> {
    let drawn = match (shape, points) {
        (DrawShape::Rectangle, &[corner, opposite]) => Shape::Rectangle { corner, opposite },
        (DrawShape::Polygon | DrawShape::PolygonOutside, &[center, through]) => Shape::Polygon {
            center,
            through,
            sides,
            circumscribed: shape == DrawShape::PolygonOutside,
        },
        (DrawShape::Circle, &[center, through]) => Shape::Circle { center, through },
        (DrawShape::ArcCenter, &[center, from, toward]) => Shape::CenterArc {
            center,
            from,
            toward,
            counterclockwise: (from[0] - center[0]) * (toward[1] - center[1])
                >= (from[1] - center[1]) * (toward[0] - center[0]),
        },
        _ => return None,
    };
    let closed = drawn.is_closed();
    let mut segments = drawn.segments()?;
    if offset != 0.0 {
        segments = shape::offset(&segments, offset, closed)?;
    }
    if shape.has_corners() {
        segments = shape::fillet(&segments, radius, closed)?;
    }
    Some(segments)
}

/// Parameters of `archbuilder.wall.draw`. The wall values are those of `archbuilder.wall.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DrawWalls {
    /// The shape.
    pub shape: DrawShape,
    /// The points that define it, in meters, project coordinates.
    #[schemars(length(max = 3))]
    pub points: Vec<[f64; 2]>,
    /// The sides of a polygon; 6 when absent.
    #[serde(default)]
    pub sides: Option<u32>,
    /// How far the walls are moved outward from the drawn shape (to the left of an arc), in
    /// meters; negative moves inward.
    #[serde(default)]
    pub offset: Option<f64>,
    /// The radius that rounds the corners of a rectangle or polygon, in meters.
    #[serde(default)]
    pub radius: Option<f64>,
    /// Whether the walls join their neighbors at their ends; true when absent.
    #[serde(default)]
    pub join: Option<bool>,
    /// The storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The wall type: its identifier or name.
    #[serde(default, rename = "type")]
    #[schemars(length(max = 256))]
    pub wall_type: Option<String>,
    /// The thickness.
    #[serde(default)]
    pub thickness: Option<QuantityParam>,
    /// The height above the base; unconnected at the top.
    #[serde(default)]
    pub height: Option<QuantityParam>,
    /// The level the wall's top is constrained to.
    #[serde(default)]
    pub top_level: Option<IdParam>,
    /// The base's distance above the storey's level.
    #[serde(default)]
    pub base_offset: Option<QuantityParam>,
    /// Which line of the wall the shape is. A closed shape reads it against the enclosed side.
    #[serde(default)]
    pub location_line: Option<LocationLineParam>,
    /// Whether the walls are flipped. A closed shape is not flipped: its exterior faces out.
    #[serde(default)]
    pub flip: Option<bool>,
}

/// What `archbuilder.wall.draw` returns: the walls and the values of the last one.
#[derive(Debug, Serialize, JsonSchema)]
pub struct WallsDrawn {
    /// The new walls, in drawing order.
    pub walls: Vec<IdParam>,
    /// The thickness in meters.
    pub thickness: f64,
    /// The wall type.
    #[serde(rename = "type")]
    pub wall_type: IdParam,
    /// The height in meters.
    pub height: f64,
    /// The level the top is constrained to, when it is.
    pub top_level: Option<IdParam>,
    /// Whether the walls were flipped.
    pub flip: bool,
    /// The location line.
    pub location_line: LocationLineParam,
    /// The sides of a polygon.
    pub sides: u32,
    /// The offset in meters.
    pub offset: f64,
    /// The corner radius in meters.
    pub radius: f64,
    /// Whether the walls join at their ends.
    pub join: bool,
}

fn draw(ctx: &mut Context<'_>, p: DrawWalls) -> Result<WallsDrawn> {
    let segments = path(
        p.shape,
        &p.points,
        p.sides.unwrap_or(DEFAULT_SIDES),
        p.offset.unwrap_or(0.0).clamp(-MAX_REACH, MAX_REACH),
        p.radius.unwrap_or(0.0),
    )
    .ok_or_else(|| Error::new(codes::WALL_SHAPE))?;
    let flip = p.flip.unwrap_or(false) && p.shape == DrawShape::ArcCenter;
    let mut walls = Vec::with_capacity(segments.len());
    let mut last: Option<WallCreated> = None;
    for segment in segments {
        let made = wall::create_wall(
            ctx,
            CreateWall {
                start: segment.start,
                end: segment.end,
                storey: p.storey,
                wall_type: p.wall_type.clone(),
                thickness: p.thickness.clone(),
                height: p.height.clone(),
                top_level: p.top_level,
                base_offset: p.base_offset.clone(),
                location_line: p.location_line,
                name: None,
                flip: Some(flip),
                close_to: None,
                arc: None,
                bulge: Some(segment.bulge),
                through: None,
            },
        )?;
        walls.push(made.wall);
        last = Some(made);
    }
    let last = last.ok_or_else(|| Error::new(codes::WALL_SHAPE))?;
    if p.join == Some(false) {
        let txn = ctx.txn()?;
        for IdParam(id) in &walls {
            for field in ["start_join", "end_join"] {
                txn.modify(
                    *id,
                    FieldPath::new(field),
                    Some(Value::Enum(JoinStyle::Disallowed.code())),
                )?;
            }
        }
        ensure_valid(ctx)?;
    }
    Ok(WallsDrawn {
        walls,
        thickness: last.thickness,
        wall_type: last.wall_type,
        height: last.height,
        top_level: last.top_level,
        flip: last.flip,
        location_line: last.location_line,
        sides: p.sides.unwrap_or(DEFAULT_SIDES),
        offset: p.offset.unwrap_or(0.0),
        radius: p.radius.unwrap_or(0.0),
        join: p.join.unwrap_or(true),
    })
}

const KEY_OFFSET: Msg = Msg {
    message_id: "ab-keyword-wall-offset",
};
const KEY_RADIUS: Msg = Msg {
    message_id: "ab-keyword-wall-radius",
};
const KEY_JOIN: Msg = Msg {
    message_id: "ab-keyword-wall-join",
};
const KEY_SIDES: Msg = Msg {
    message_id: "ab-keyword-wall-sides",
};
const PROMPT_OFFSET: Msg = Msg {
    message_id: "ab-prompt-wall-offset",
};
const PROMPT_RADIUS: Msg = Msg {
    message_id: "ab-prompt-wall-radius",
};
const PROMPT_SIDES: Msg = Msg {
    message_id: "ab-prompt-wall-sides",
};

const PROMPT_POINT: Msg = Msg {
    message_id: "ab-prompt-draw",
};

/// Which point the prompt asks for: the selector of its message.
fn step_name(shape: DrawShape, at: usize) -> &'static str {
    match (shape, at) {
        (DrawShape::Rectangle, 0) => "corner",
        (DrawShape::Rectangle, _) => "opposite",
        (_, 0) => "center",
        (DrawShape::Polygon, _) => "vertex",
        (DrawShape::PolygonOutside, _) => "side",
        (DrawShape::Circle, _) => "rim",
        (DrawShape::ArcCenter, 1) => "arc_start",
        (DrawShape::ArcCenter, _) => "arc_end",
    }
}

fn keywords(shape: DrawShape, turkish: bool) -> Vec<KeywordOption> {
    let key = |id: &str, message: &Msg, english: char, turkish_key: char| {
        KeywordOption::new(id, message.message_id).with_shortcut(if turkish {
            turkish_key
        } else {
            english
        })
    };
    let mut out = vec![
        key("thickness", &wall::KEY_THICKNESS, 't', 'k'),
        key("height", &wall::KEY_HEIGHT, 'h', 'y'),
        key("location", &wall::KEY_LOCATION, 'l', 'o'),
        key("offset", &KEY_OFFSET, 'o', 'e'),
    ];
    if shape.has_corners() {
        out.push(key("radius", &KEY_RADIUS, 'r', 'r'));
    }
    if matches!(shape, DrawShape::Polygon | DrawShape::PolygonOutside) {
        out.push(key("sides", &KEY_SIDES, 's', 'n'));
    }
    if shape == DrawShape::ArcCenter {
        out.push(key("flip", &wall::KEY_FLIP, 'f', 'ç'));
    }
    out.push(key("join", &KEY_JOIN, 'j', 'b'));
    out
}

fn points_of(value: Option<&Json>) -> Vec<[f64; 2]> {
    value
        .and_then(Json::as_array)
        .map(|list| {
            list.iter()
                .take(3)
                .filter_map(|p| wall::point_of(Some(p)))
                .collect()
        })
        .unwrap_or_default()
}

/// The prompt for the value of `keyword`, with the value in effect as its default.
fn value_prompt(keyword: &str, key: String, shown: &Shown, offset: f64, radius: f64) -> Prompt {
    let length = |key: String, message: &Msg, range: (f64, f64), now: f64| {
        Prompt::new(key, message.message_id, wall::distance(range))
            .with_default(PromptInput::Distance(now))
    };
    match keyword {
        "thickness" => length(
            key,
            &wall::PROMPT_THICKNESS,
            (types::MIN_WALL_THICKNESS, types::THICKNESS_RANGE.1),
            shown.meters.0,
        ),
        "height" => length(
            key,
            &wall::PROMPT_HEIGHT,
            types::HEIGHT_RANGE,
            shown.meters.1,
        ),
        "offset" => length(key, &PROMPT_OFFSET, (-MAX_REACH, MAX_REACH), offset),
        "radius" => length(key, &PROMPT_RADIUS, (0.0, MAX_REACH), radius),
        "sides" => Prompt::new(
            key,
            PROMPT_SIDES.message_id,
            Accept::Number {
                dimension: arc_base::Dimension::NONE,
                min: Some(f64::from(MIN_SIDES)),
                max: Some(f64::from(MAX_SIDES)),
                integer: true,
            },
        ),
        _ => wall::location_prompt(key, shown),
    }
}

/// Puts the answer to the value prompt of `keyword` among the options.
fn take_value(over: &mut Map<String, Json>, keyword: &str, input: &PromptInput) {
    match (keyword, input) {
        ("thickness" | "height" | "offset" | "radius", PromptInput::Distance(d)) => {
            over.insert(keyword.to_owned(), Json::from(*d));
        }
        ("sides", PromptInput::Number(n)) => {
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a whole number between the side limits"
            )]
            over.insert("sides".to_owned(), Json::from(n.value() as u32));
        }
        ("location", PromptInput::Keyword(l)) => {
            over.insert("location_line".to_owned(), Json::from(l.as_str()));
        }
        _ => {}
    }
}

/// The prompts of `archbuilder.wall.draw`: the points of the shape, with the options set on the
/// way.
#[derive(Debug)]
pub struct DrawPrompts;

impl DrawPrompts {
    /// The shape, its points so far and the next step.
    fn scan(state: &PromptState<'_>) -> Result<(DrawShape, Vec<[f64; 2]>, Step)> {
        let name = state.preset.get("shape").and_then(Json::as_str);
        let shape = DrawShape::ALL
            .into_iter()
            .find(|s| Some(s.name()) == name)
            .ok_or_else(|| Error::new(arc_command::error::codes::PARAMS_INVALID))?;
        let mut over = Map::new();
        let mut points = points_of(state.preset.get("points"));
        let number = |over: &Map<String, Json>, key: &str, or: f64| {
            over.get(key)
                .or_else(|| state.preset.get(key))
                .and_then(Json::as_f64)
                .unwrap_or(or)
        };
        let unit = spatial::unit_settings(state.snapshot);
        let separator = decimal_separator(
            state
                .setting(LANGUAGE_SETTING)
                .and_then(|v| v.as_str().map(str::to_owned))
                .as_deref()
                .unwrap_or_default(),
        );
        let mut at = 0;
        while points.len() < shape.points() {
            let shown = Shown::of(state, &over);
            let offset = number(&over, "offset", 0.0);
            let radius = number(&over, "radius", 0.0);
            let sides = number(&over, "sides", f64::from(DEFAULT_SIDES));
            let join = over
                .get("join")
                .or_else(|| state.preset.get("join"))
                .and_then(Json::as_bool)
                .unwrap_or(true);
            // The values in effect, for a host that draws a preview.
            let args = |prompt: Prompt| {
                shown
                    .arg(prompt)
                    .with_arg("offset", length_text(offset, unit, separator))
                    .with_arg("radius", length_text(radius, unit, separator))
                    .with_arg("shape", shape.name())
                    .with_arg("offset_m", offset.to_string())
                    .with_arg("radius_m", radius.to_string())
                    .with_arg("sides", sides.to_string())
                    .with_arg("join", join.to_string())
            };
            let Some(answer) = state.answers.get(at) else {
                let prompt = Prompt::new(
                    format!("point-{at}"),
                    PROMPT_POINT.message_id,
                    Accept::Point {
                        dims: PointDims::Two,
                    },
                )
                .or(Accept::keywords(keywords(shape, shown.turkish)))
                .with_arg("step", step_name(shape, points.len()));
                return Ok((shape, points, Step::Ask(args(prompt))));
            };
            at += 1;
            match &answer.input {
                PromptInput::Point(p) => points.push([p.x, p.y]),
                PromptInput::Keyword(k) if k == "flip" => {
                    over.insert("flip".to_owned(), Json::from(!shown.flip));
                }
                PromptInput::Keyword(k) if k == "join" => {
                    over.insert("join".to_owned(), Json::from(!join));
                }
                PromptInput::Keyword(k) => {
                    let ask = value_prompt(k, format!("value-{at}"), &shown, offset, radius);
                    let Some(value) = state.answers.get(at) else {
                        return Ok((shape, points, Step::Ask(args(ask))));
                    };
                    at += 1;
                    take_value(&mut over, k, &value.input);
                }
                _ => {}
            }
        }
        let mut params = over;
        if params.contains_key("height") {
            params.insert("top_level".to_owned(), Json::Null);
        }
        params.insert(
            "points".to_owned(),
            Json::from(points.iter().map(|p| p.to_vec()).collect::<Vec<_>>()),
        );
        Ok((shape, points, Step::Done(params)))
    }
}

impl PromptMachine for DrawPrompts {
    fn next(&self, state: &PromptState<'_>) -> Result<Step> {
        Ok(Self::scan(state)?.2)
    }

    fn check(&self, state: &PromptState<'_>, prompt: &Prompt, input: &PromptInput) -> Result<()> {
        let PromptInput::Point(p) = input else {
            return Ok(());
        };
        let (shape, mut points, _) = Self::scan(state)?;
        points.push([p.x, p.y]);
        let number = |name: &str| {
            prompt
                .message
                .args
                .get(name)
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(0.0)
        };
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a side count between the limits"
        )]
        let sides = number("sides") as u32;
        // The last point must give walls.
        if points.len() == shape.points()
            && path(
                shape,
                &points,
                sides,
                number("offset_m"),
                number("radius_m"),
            )
            .is_none()
        {
            return Err(Error::new(codes::WALL_SHAPE));
        }
        Ok(())
    }
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    const LABEL: Msg = Msg {
        message_id: "ab-cmd-wall-draw-label",
    };
    const DESCRIPTION: Msg = Msg {
        message_id: "ab-cmd-wall-draw-description",
    };
    registry.register(
        CommandSpec::new(
            WALL_DRAW,
            LABEL.message_id,
            DESCRIPTION.message_id,
            |ctx: &mut Context<'_>, p: DrawWalls| draw(ctx, p),
        )
        .with_prompt(Arc::new(DrawPrompts)),
    )
}
