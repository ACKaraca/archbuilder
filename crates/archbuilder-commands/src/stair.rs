//! `archbuilder.stair.create`: a stair on a storey, and the prompts that ask for it.
//!
//! A stair is its authored data ([`archbuilder_model::stair::Stair`]): the start (the middle of
//! the first riser) and the direction of the first run, the shape (straight, an L or U turn with a
//! landing or with winders, or a spiral, each but the first to the left or to the right), the
//! width, the inner radius of a spiral, the tread depth, the highest riser
//! and the waist. Everything else is derived from the storey's level and the level above. The
//! direction is given by `to` (a point the first run heads toward) or `direction` (an angle);
//! without either the stair runs along the x axis. One call is one transaction, one undo step;
//! a stair the levels cannot carry (no level above, too few risers) is refused by the model's
//! rules.
//!
//! The prompt machine ([`StairPrompts`]) asks for the start point and then the direction point;
//! the keywords `straight`, `l_turn`, `u_turn`, `l_winder`, `u_winder` and `spiral` change the
//! shape (all but the first then ask for the side), `width`, `tread` and, for a spiral, `radius`
//! ask for a length. Every prompt shows the riser count and height the
//! storey gives.

use std::str::FromStr;
use std::sync::Arc;

use arc_base::{Error, ObjectId, Result};
use arc_command::prompt::{
    Accept, KeywordOption, PointDims, Prompt, PromptInput, PromptMachine, PromptState, Step,
};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use arc_doc::Snapshot;
use archbuilder_model::stair::{
    DEFAULT_MAX_RISER, DEFAULT_RADIUS, DEFAULT_TREAD, DEFAULT_WAIST, DEFAULT_WIDTH, Layout, Placed,
    Shape, Stair, Turn,
};
use archbuilder_model::stair_frame::Build;
use archbuilder_model::types::{
    self, LEVEL, STAIR, STAIR_RADIUS_RANGE, STAIR_WIDTH_RANGE, TREAD_RANGE,
};
use archbuilder_model::units::{decimal_separator, length_text};
use archbuilder_model::{defaults, names, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

use crate::error::codes;
use crate::structure::{LANGUAGE_SETTING, create, ensure_valid, expect, language};

/// The identifier of the create-stair command.
pub const STAIR_CREATE: &str = "archbuilder.stair.create";

/// The identifier of the create-stair-by-sketch command.
pub const STAIR_CREATE_SKETCH: &str = "archbuilder.stair.create_sketch";

/// A stair shape as a command parameter.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ShapeParam {
    /// One run.
    Straight,
    /// Two runs at a right angle with a landing.
    LTurn,
    /// Two runs side by side in opposite directions with a landing.
    UTurn,
    /// Two runs at a right angle with winders in place of the landing.
    LWinder,
    /// Two runs side by side in opposite directions with winders in place of the landing.
    UWinder,
    /// Steps around a center.
    Spiral,
}

impl ShapeParam {
    /// The shape a keyword of the prompts names.
    fn of_keyword(word: &str) -> Option<Self> {
        Some(match word {
            "straight" => Self::Straight,
            "l_turn" => Self::LTurn,
            "u_turn" => Self::UTurn,
            "l_winder" => Self::LWinder,
            "u_winder" => Self::UWinder,
            "spiral" => Self::Spiral,
            _ => return None,
        })
    }
}

impl From<ShapeParam> for Shape {
    fn from(shape: ShapeParam) -> Self {
        match shape {
            ShapeParam::Straight => Self::Straight,
            ShapeParam::LTurn => Self::LTurn,
            ShapeParam::UTurn => Self::UTurn,
            ShapeParam::LWinder => Self::LWinder,
            ShapeParam::UWinder => Self::UWinder,
            ShapeParam::Spiral => Self::Spiral,
        }
    }
}

/// The side of a turn as a command parameter.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TurnParam {
    /// To the left, seen walking up.
    Left,
    /// To the right.
    Right,
}

impl From<TurnParam> for Turn {
    fn from(turn: TurnParam) -> Self {
        match turn {
            TurnParam::Left => Self::Left,
            TurnParam::Right => Self::Right,
        }
    }
}

/// Parameters of `archbuilder.stair.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateStair {
    /// The storey; else the storey of the selection, else the lowest storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The middle of the first riser, `[x, y]` in meters.
    pub start: [f64; 2],
    /// A point the first run heads toward.
    #[serde(default)]
    pub to: Option<[f64; 2]>,
    /// The direction of the first run as an angle, used without `to`, read as rotate reads its
    /// angle: a JSON number is radians, a text number such as `"90"` is degrees, and a text with
    /// a unit says its own.
    #[serde(default)]
    pub direction: Option<QuantityParam>,
    /// The shape; straight when absent.
    #[serde(default)]
    pub shape: Option<ShapeParam>,
    /// The side the stair turns to; left when absent. A straight stair does not read it.
    #[serde(default)]
    pub turn: Option<TurnParam>,
    /// The width; 1 m when absent.
    #[serde(default)]
    pub width: Option<QuantityParam>,
    /// The tread depth; 0.28 m when absent.
    #[serde(default)]
    pub tread: Option<QuantityParam>,
    /// The highest riser; 0.18 m when absent.
    #[serde(default)]
    pub max_riser: Option<QuantityParam>,
    /// The waist thickness; 0.15 m when absent.
    #[serde(default)]
    pub waist: Option<QuantityParam>,
    /// The radius of the inner edge of a spiral; 0.1 m when absent.
    #[serde(default)]
    pub radius: Option<QuantityParam>,
    /// The level the stair arrives at; else the level above the storey.
    #[serde(default)]
    pub top_level: Option<IdParam>,
    /// The name; else the first free `Stair <n>` of the storey.
    #[serde(default)]
    pub name: Option<String>,
}

/// Parameters of `archbuilder.stair.create_sketch`: a stair along sketched run lines.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateStairSketch {
    /// The storey; else the storey of the selection, else the lowest storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The run lines, each `[[x0, y0], [x1, y1]]` in meters: the walking line of one straight run
    /// from the middle of its first riser. A landing is made between each two runs.
    pub runs: Vec<[[f64; 2]; 2]>,
    /// The width; 1 m when absent.
    #[serde(default)]
    pub width: Option<QuantityParam>,
    /// The tread depth; 0.28 m when absent.
    #[serde(default)]
    pub tread: Option<QuantityParam>,
    /// The highest riser; 0.18 m when absent.
    #[serde(default)]
    pub max_riser: Option<QuantityParam>,
    /// The waist thickness; 0.15 m when absent.
    #[serde(default)]
    pub waist: Option<QuantityParam>,
    /// The least clear height above treads and landings the headroom check reports below; 2 m
    /// when absent.
    #[serde(default)]
    pub headroom: Option<QuantityParam>,
    /// The level the stair arrives at; else the level above the storey.
    #[serde(default)]
    pub top_level: Option<IdParam>,
    /// The name; else the first free `Stair <n>` of the storey.
    #[serde(default)]
    pub name: Option<String>,
}

/// What `archbuilder.stair.create` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct StairCreated {
    /// The new stair.
    pub stair: IdParam,
    /// Its storey.
    pub storey: IdParam,
    /// The riser count.
    pub risers: usize,
    /// The riser height in meters.
    pub riser: f64,
    /// The horizontal length of each run in meters.
    pub runs: Vec<f64>,
    /// The stride `2R + T` in meters.
    pub stride: f64,
    /// Whether the stride lies in the comfortable range.
    pub stride_ok: bool,
    /// The volume of the concrete in cubic meters.
    pub volume: f64,
}

pub(crate) fn next_stair_name(snapshot: &Snapshot, storey: ObjectId, language: &str) -> String {
    let used = spatial::children(snapshot, STAIR, storey);
    let taken = |name: &str| {
        used.iter()
            .any(|f| types::text(&f.values, 0).is_some_and(|n| names::same(n, name)))
    };
    (used.len() + 1..)
        .map(|n| defaults::stair(language, n))
        .find(|name| !taken(name))
        .unwrap_or_default()
}

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

fn create_stair(ctx: &mut Context<'_>, p: CreateStair) -> Result<StairCreated> {
    let storey = crate::wall::storey_for(ctx, p.storey)?.id;
    let meters = |ctx: &Context<'_>, param: &Option<QuantityParam>, default: f64| match param {
        Some(param) => crate::length(ctx, param).map(|q| q.value()),
        None => Ok(default),
    };
    if !p.start.iter().all(|v| v.is_finite()) {
        return Err(invalid());
    }
    let direction = match (&p.to, &p.direction) {
        (Some(to), _) => {
            let d = [to[0] - p.start[0], to[1] - p.start[1]];
            if !d.iter().all(|v| v.is_finite()) || d[0].hypot(d[1]) < 1.0e-6 {
                return Err(invalid());
            }
            d[1].atan2(d[0])
        }
        (None, Some(param)) => crate::angle(ctx, param)?,
        (None, None) => 0.0,
    };
    if !direction.is_finite() {
        return Err(invalid());
    }
    let top_level = match p.top_level {
        Some(IdParam(id)) => Some(expect(ctx.snapshot(), id, LEVEL)?.id),
        None => level_over(ctx.snapshot(), storey),
    };
    let stair = Stair {
        shape: p.shape.map_or(Shape::Straight, Into::into),
        turn: p.turn.map_or(Turn::Left, Into::into),
        start: p.start,
        direction,
        width: meters(ctx, &p.width, DEFAULT_WIDTH)?,
        tread: meters(ctx, &p.tread, DEFAULT_TREAD)?,
        max_riser: meters(ctx, &p.max_riser, DEFAULT_MAX_RISER)?,
        waist: meters(ctx, &p.waist, DEFAULT_WAIST)?,
        railings: [true, true],
        top_level,
        radius: meters(ctx, &p.radius, DEFAULT_RADIUS)?,
        build: Build::default(),
    };
    let tongue = language(ctx);
    let name = match p.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        Some(name) => name.to_owned(),
        None => next_stair_name(ctx.snapshot(), storey, &tongue),
    };
    let id = create(ctx, STAIR, Some(storey), stair.values(&name))?;
    ensure_valid(ctx)?;
    let placed = {
        let txn = ctx.txn()?;
        spatial::get(txn.snapshot(), id).and_then(|o| Placed::of(txn.snapshot(), &o))
    };
    let layout = placed
        .and_then(|p| p.layout.ok())
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    ctx.set_selection_after(vec![id]);
    Ok(StairCreated {
        stair: IdParam(id),
        storey: IdParam(storey),
        risers: layout.risers,
        riser: layout.riser,
        runs: layout.runs.iter().map(|r| r.length).collect(),
        stride: layout.stride(),
        stride_ok: layout.stride_ok(),
        volume: layout.volume(),
    })
}

/// The level above `storey`, which a new stair is tied to: it follows that level when the level
/// moves, also past others.
fn level_over(snapshot: &Snapshot, storey: ObjectId) -> Option<ObjectId> {
    let storey = spatial::get(snapshot, storey)?;
    spatial::level_above(snapshot, &storey).map(|l| l.id)
}

fn create_stair_sketch(ctx: &mut Context<'_>, p: CreateStairSketch) -> Result<StairCreated> {
    use archbuilder_model::stair::{MAX_RUN_LINES, RunLine, run_values};
    let storey = crate::wall::storey_for(ctx, p.storey)?.id;
    let meters = |ctx: &Context<'_>, param: &Option<QuantityParam>, default: f64| match param {
        Some(param) => crate::length(ctx, param).map(|q| q.value()),
        None => Ok(default),
    };
    if p.runs.is_empty() || p.runs.len() > MAX_RUN_LINES {
        return Err(invalid());
    }
    let lines: Vec<RunLine> = p
        .runs
        .iter()
        .map(|r| RunLine {
            from: r[0],
            to: r[1],
        })
        .collect();
    let first = lines[0];
    let d = [first.to[0] - first.from[0], first.to[1] - first.from[1]];
    if lines
        .iter()
        .any(|l| !l.from.iter().chain(&l.to).all(|v| v.is_finite()))
        || d[0].hypot(d[1]) < 1.0e-6
    {
        return Err(invalid());
    }
    let top_level = match p.top_level {
        Some(IdParam(id)) => Some(expect(ctx.snapshot(), id, LEVEL)?.id),
        None => level_over(ctx.snapshot(), storey),
    };
    let stair = Stair {
        shape: Shape::Sketch,
        turn: Turn::Left,
        start: first.from,
        direction: d[1].atan2(d[0]),
        width: meters(ctx, &p.width, DEFAULT_WIDTH)?,
        tread: meters(ctx, &p.tread, DEFAULT_TREAD)?,
        max_riser: meters(ctx, &p.max_riser, DEFAULT_MAX_RISER)?,
        waist: meters(ctx, &p.waist, DEFAULT_WAIST)?,
        railings: [true, true],
        top_level,
        radius: DEFAULT_RADIUS,
        build: Build::default(),
    };
    let tongue = language(ctx);
    let name = match p.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        Some(name) => name.to_owned(),
        None => next_stair_name(ctx.snapshot(), storey, &tongue),
    };
    let mut values = stair.values(&name);
    values.resize(types::stair::HEADROOM + 1, None);
    values[types::stair::RUNS] = Some(run_values(&lines));
    if p.headroom.is_some() {
        values[types::stair::HEADROOM] = Some(types::length(meters(ctx, &p.headroom, 2.0)?));
    }
    let id = create(ctx, STAIR, Some(storey), values)?;
    ensure_valid(ctx)?;
    let placed = {
        let txn = ctx.txn()?;
        spatial::get(txn.snapshot(), id).and_then(|o| Placed::of(txn.snapshot(), &o))
    };
    // A sketch that the levels cannot carry (too few risers for its runs) is refused here.
    let layout = placed
        .and_then(|p| p.layout.ok())
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    ctx.set_selection_after(vec![id]);
    Ok(StairCreated {
        stair: IdParam(id),
        storey: IdParam(storey),
        risers: layout.risers,
        riser: layout.riser,
        runs: layout.runs.iter().map(|r| r.length).collect(),
        stride: layout.stride(),
        stride_ok: layout.stride_ok(),
        volume: layout.volume(),
    })
}

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

const PROMPT_START: Msg = Msg {
    message_id: "ab-prompt-stair-start",
};
const PROMPT_DIRECTION: Msg = Msg {
    message_id: "ab-prompt-stair-direction",
};
const PROMPT_TURN: Msg = Msg {
    message_id: "ab-prompt-stair-turn",
};
const PROMPT_TURN_AGAIN: Msg = Msg {
    message_id: "ab-prompt-stair-turn-again",
};
const PROMPT_WIDTH: Msg = Msg {
    message_id: "ab-prompt-stair-width",
};
const PROMPT_TREAD: Msg = Msg {
    message_id: "ab-prompt-stair-tread",
};
const KEY_STRAIGHT: Msg = Msg {
    message_id: "ab-keyword-stair-straight",
};
const KEY_L: Msg = Msg {
    message_id: "ab-keyword-stair-l-turn",
};
const KEY_U: Msg = Msg {
    message_id: "ab-keyword-stair-u-turn",
};
const KEY_L_WINDER: Msg = Msg {
    message_id: "ab-keyword-stair-l-winder",
};
const KEY_U_WINDER: Msg = Msg {
    message_id: "ab-keyword-stair-u-winder",
};
const KEY_SPIRAL: Msg = Msg {
    message_id: "ab-keyword-stair-spiral",
};
const KEY_RADIUS: Msg = Msg {
    message_id: "ab-keyword-stair-radius",
};
const PROMPT_RADIUS: Msg = Msg {
    message_id: "ab-prompt-stair-radius",
};
const KEY_LEFT: Msg = Msg {
    message_id: "ab-keyword-stair-left",
};
const KEY_RIGHT: Msg = Msg {
    message_id: "ab-keyword-stair-right",
};
const KEY_WIDTH: Msg = Msg {
    message_id: "ab-keyword-stair-width",
};
const KEY_TREAD: Msg = Msg {
    message_id: "ab-keyword-stair-tread",
};

/// The prompts of `archbuilder.stair.create`.
#[derive(Debug)]
pub struct StairPrompts;

/// What the prompts have read so far.
#[derive(Debug, Clone)]
struct Scan {
    shape: ShapeParam,
    turn: TurnParam,
    width: f64,
    tread: f64,
    radius: f64,
    start: Option<[f64; 2]>,
}

fn pick(turkish: bool, english: char, tr: char) -> char {
    if turkish { tr } else { english }
}

impl Scan {
    fn params(
        &self,
        start: [f64; 2],
        to: [f64; 2],
        preset: &Map<String, Json>,
    ) -> Map<String, Json> {
        let mut params = Map::new();
        params.insert("start".into(), Json::from(start.to_vec()));
        params.insert("to".into(), Json::from(to.to_vec()));
        params.insert(
            "shape".into(),
            serde_json::to_value(self.shape).unwrap_or(Json::Null),
        );
        params.insert(
            "turn".into(),
            serde_json::to_value(self.turn).unwrap_or(Json::Null),
        );
        params.insert("width".into(), Json::from(self.width));
        params.insert("tread".into(), Json::from(self.tread));
        if self.shape == ShapeParam::Spiral {
            params.insert("radius".into(), Json::from(self.radius));
        }
        if let Some(storey) = preset.get("storey") {
            params.insert("storey".into(), storey.clone());
        }
        params
    }

    /// The layout the storey gives this stair, when it has one.
    fn layout(&self, snapshot: &Snapshot, storey: Option<&arc_doc::Object>) -> Option<Layout> {
        let storey = storey?;
        let base = spatial::storey_elevation(snapshot, storey);
        let top = spatial::level_above(snapshot, storey)
            .and_then(|l| types::meters(&l.values, types::level::ELEVATION))?;
        let stair = Stair {
            shape: self.shape.into(),
            turn: self.turn.into(),
            start: [0.0, 0.0],
            direction: 0.0,
            width: self.width,
            tread: self.tread,
            radius: self.radius,
            build: Build::default(),
            max_riser: DEFAULT_MAX_RISER,
            waist: DEFAULT_WAIST,
            railings: [true, true],
            top_level: None,
        };
        Layout::new(&stair, top - base).ok()
    }
}

impl StairPrompts {
    #[allow(
        clippy::too_many_lines,
        reason = "one pass over the answers of the prompt machine"
    )]
    fn scan(state: &PromptState<'_>) -> (Scan, Step) {
        let preset = state.preset;
        let language = state
            .setting(LANGUAGE_SETTING)
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        let turkish = language.starts_with("tr");
        let unit = spatial::unit_settings(state.snapshot);
        let text = |m: f64| length_text(m, unit, decimal_separator(&language));
        let number = |key: &str| preset.get(key).and_then(Json::as_f64);
        let mut scan = Scan {
            shape: preset
                .get("shape")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or(ShapeParam::Straight),
            turn: preset
                .get("turn")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or(TurnParam::Left),
            width: number("width").unwrap_or(DEFAULT_WIDTH),
            tread: number("tread").unwrap_or(DEFAULT_TREAD),
            radius: number("radius").unwrap_or(DEFAULT_RADIUS),
            start: None,
        };
        let storey = preset
            .get("storey")
            .and_then(Json::as_str)
            .and_then(|s| ObjectId::from_str(s).ok())
            .and_then(|id| spatial::get(state.snapshot, id))
            .or_else(|| spatial::lowest_storey(state.snapshot));
        let storey_name = storey
            .as_ref()
            .and_then(|s| types::text(&s.values, 0).map(str::to_owned))
            .unwrap_or_default();
        let ask = |scan: &Scan, key: String| {
            let layout = scan.layout(state.snapshot, storey.as_deref());
            let message = if scan.start.is_some() {
                &PROMPT_DIRECTION
            } else {
                &PROMPT_START
            };
            let mut options = vec![
                KeywordOption::new("straight", KEY_STRAIGHT.message_id)
                    .with_shortcut(pick(turkish, 's', 'z')),
                KeywordOption::new("l_turn", KEY_L.message_id).with_shortcut('l'),
                KeywordOption::new("u_turn", KEY_U.message_id).with_shortcut('u'),
                KeywordOption::new("l_winder", KEY_L_WINDER.message_id)
                    .with_shortcut(pick(turkish, 'i', 'k')),
                KeywordOption::new("u_winder", KEY_U_WINDER.message_id)
                    .with_shortcut(pick(turkish, 'n', 'b')),
                KeywordOption::new("spiral", KEY_SPIRAL.message_id)
                    .with_shortcut(pick(turkish, 'p', 's')),
                KeywordOption::new("width", KEY_WIDTH.message_id)
                    .with_shortcut(pick(turkish, 'w', 'g')),
                KeywordOption::new("tread", KEY_TREAD.message_id)
                    .with_shortcut(pick(turkish, 't', 'd')),
            ];
            if scan.shape == ShapeParam::Spiral {
                options.push(
                    KeywordOption::new("radius", KEY_RADIUS.message_id)
                        .with_shortcut(pick(turkish, 'r', 'y')),
                );
            }
            Prompt::new(
                key,
                message.message_id,
                Accept::Point {
                    dims: PointDims::Two,
                },
            )
            .or(Accept::keywords(options))
            .with_arg("storey", storey_name.as_str())
            .with_arg("shape", Shape::from(scan.shape).name())
            .with_arg(
                "turn",
                match scan.turn {
                    TurnParam::Left => "left",
                    TurnParam::Right => "right",
                },
            )
            .with_arg(
                "risers",
                layout
                    .as_ref()
                    .map_or_else(|| "?".to_owned(), |l| l.risers.to_string()),
            )
            .with_arg(
                "riser",
                layout
                    .as_ref()
                    .map_or_else(|| "?".to_owned(), |l| text(l.riser)),
            )
            .with_arg("width", text(scan.width))
            .with_arg("tread", text(scan.tread))
        };
        let mut at = 0;
        loop {
            let Some(answer) = state.answers.get(at) else {
                let prompt = ask(&scan, format!("point-{at}"));
                return (scan, Step::Ask(prompt));
            };
            at += 1;
            match &answer.input {
                PromptInput::Point(p) => match scan.start {
                    None => scan.start = Some([p.x, p.y]),
                    Some(start) => {
                        let params = scan.params(start, [p.x, p.y], preset);
                        return (scan, Step::Done(params));
                    }
                },
                PromptInput::Keyword(k) => match k.as_str() {
                    word if ShapeParam::of_keyword(word).is_some() => {
                        scan.shape = ShapeParam::of_keyword(word).unwrap_or(scan.shape);
                        if scan.shape == ShapeParam::Straight {
                            continue;
                        }
                        // Any other text is taken and the side is asked again, the prompt then
                        // naming the answer it could not use and the valid ones.
                        let mut stray: Option<String> = None;
                        loop {
                            let message = if stray.is_some() {
                                &PROMPT_TURN_AGAIN
                            } else {
                                &PROMPT_TURN
                            };
                            let prompt = Prompt::new(
                                format!("turn-{at}"),
                                message.message_id,
                                Accept::keywords([
                                    KeywordOption::new("left", KEY_LEFT.message_id)
                                        .with_shortcut(pick(turkish, 'l', 's')),
                                    KeywordOption::new("right", KEY_RIGHT.message_id)
                                        .with_shortcut(pick(turkish, 'r', 'a')),
                                ]),
                            )
                            .or(Accept::text())
                            .with_default(PromptInput::Keyword(
                                match scan.turn {
                                    TurnParam::Left => "left",
                                    TurnParam::Right => "right",
                                }
                                .to_owned(),
                            ))
                            .with_arg("typed", stray.clone().unwrap_or_default());
                            let Some(side) = state.answers.get(at) else {
                                return (scan, Step::Ask(prompt));
                            };
                            at += 1;
                            match &side.input {
                                PromptInput::Keyword(s) => {
                                    scan.turn = if s == "right" {
                                        TurnParam::Right
                                    } else {
                                        TurnParam::Left
                                    };
                                    break;
                                }
                                PromptInput::Text(t) => stray = Some(t.clone()),
                                _ => break,
                            }
                        }
                    }
                    "width" | "tread" | "radius" => {
                        let (message, range, now) = match k.as_str() {
                            "width" => (&PROMPT_WIDTH, STAIR_WIDTH_RANGE, scan.width),
                            "tread" => (&PROMPT_TREAD, TREAD_RANGE, scan.tread),
                            _ => (&PROMPT_RADIUS, STAIR_RADIUS_RANGE, scan.radius),
                        };
                        let prompt = Prompt::new(
                            format!("value-{at}"),
                            message.message_id,
                            Accept::Distance {
                                min: Some(range.0),
                                max: Some(range.1),
                            },
                        )
                        .with_default(PromptInput::Distance(now))
                        .with_arg("width", text(scan.width))
                        .with_arg("tread", text(scan.tread))
                        .with_arg("radius", text(scan.radius));
                        let Some(value) = state.answers.get(at) else {
                            return (scan, Step::Ask(prompt));
                        };
                        at += 1;
                        if let PromptInput::Distance(d) = value.input {
                            match k.as_str() {
                                "width" => scan.width = d,
                                "tread" => scan.tread = d,
                                _ => scan.radius = d,
                            }
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }
}

impl PromptMachine for StairPrompts {
    fn next(&self, state: &PromptState<'_>) -> Result<Step> {
        Ok(Self::scan(state).1)
    }

    fn check(&self, state: &PromptState<'_>, _: &Prompt, input: &PromptInput) -> Result<()> {
        // The direction point must lie away from the start.
        if let (PromptInput::Point(p), (Scan { start: Some(s), .. }, _)) =
            (input, Self::scan(state))
            && (p.x - s[0]).hypot(p.y - s[1]) < 1.0e-6
        {
            return Err(invalid());
        }
        Ok(())
    }

    /// The parameters the command would get with the pointer as the direction point: the host
    /// draws the stair they make.
    fn preview(&self, state: &PromptState<'_>, pointer: Option<&PromptInput>) -> Option<Json> {
        let (scan, _) = Self::scan(state);
        let (Some(start), Some(PromptInput::Point(p))) = (scan.start, pointer) else {
            return None;
        };
        if (p.x - start[0]).hypot(p.y - start[1]) < 1.0e-6 {
            return None;
        }
        Some(Json::Object(scan.params(start, [p.x, p.y], state.preset)))
    }
}

/// The stair the parameters of a preview make, when they make one: for drawing it before it is
/// created.
#[must_use]
pub fn previewed(params: &Json) -> Option<Stair> {
    let start = params.get("start")?.as_array()?;
    let to = params.get("to")?.as_array()?;
    let at = |a: &Vec<Json>, k: usize| a.get(k).and_then(Json::as_f64);
    let (sx, sy, tx, ty) = (at(start, 0)?, at(start, 1)?, at(to, 0)?, at(to, 1)?);
    let shape: ShapeParam = serde_json::from_value(params.get("shape")?.clone()).ok()?;
    let turn: TurnParam = serde_json::from_value(params.get("turn")?.clone()).ok()?;
    Some(Stair {
        shape: shape.into(),
        turn: turn.into(),
        start: [sx, sy],
        direction: (ty - sy).atan2(tx - sx),
        width: params.get("width")?.as_f64()?,
        tread: params.get("tread")?.as_f64()?,
        max_riser: DEFAULT_MAX_RISER,
        waist: DEFAULT_WAIST,
        railings: [true, true],
        top_level: None,
        radius: params
            .get("radius")
            .and_then(Json::as_f64)
            .unwrap_or(DEFAULT_RADIUS),
        build: Build::default(),
    })
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    const LABEL: Msg = Msg {
        message_id: "ab-cmd-stair-create-label",
    };
    const DESCRIPTION: Msg = Msg {
        message_id: "ab-cmd-stair-create-description",
    };
    registry.register(
        CommandSpec::new(
            STAIR_CREATE,
            LABEL.message_id,
            DESCRIPTION.message_id,
            |ctx: &mut Context<'_>, p: CreateStair| create_stair(ctx, p),
        )
        .with_prompt(Arc::new(StairPrompts)),
    )?;
    registry.register(
        CommandSpec::new(
            STAIR_CREATE_SKETCH,
            Msg {
                message_id: "ab-cmd-stair-create-sketch-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-stair-create-sketch-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, p: CreateStairSketch| create_stair_sketch(ctx, p),
        )
        .with_prompt(Arc::new(SketchPrompts)),
    )
}

/// The prompts of `archbuilder.stair.create_sketch`: the two ends of each run line, until Enter
/// after the first run.
#[derive(Debug)]
pub struct SketchPrompts;

impl PromptMachine for SketchPrompts {
    fn next(&self, state: &PromptState<'_>) -> Result<Step> {
        let points: Vec<[f64; 2]> = state
            .answers
            .iter()
            .filter_map(|a| match &a.input {
                PromptInput::Point(p) => Some([p.x, p.y]),
                _ => None,
            })
            .collect();
        let done = state
            .answers
            .iter()
            .any(|a| matches!(&a.input, PromptInput::Keyword(k) if k == "done"));
        if done && points.len() >= 2 {
            let mut params = state.preset.clone();
            let runs: Vec<Json> = points
                .chunks_exact(2)
                .map(|run| serde_json::json!([run[0], run[1]]))
                .collect();
            params.insert("runs".into(), Json::Array(runs));
            return Ok(Step::Done(params));
        }
        let message = if points.len().is_multiple_of(2) {
            Msg {
                message_id: "ab-prompt-stair-run-start",
            }
        } else {
            Msg {
                message_id: "ab-prompt-stair-run-end",
            }
        };
        let mut prompt = Prompt::new(
            format!("point-{}", state.answers.len()),
            message.message_id,
            Accept::Point {
                dims: PointDims::Two,
            },
        )
        .with_arg("run", (points.len() / 2 + 1).to_string());
        if points.len() >= 2 && points.len().is_multiple_of(2) {
            prompt = prompt
                .or(Accept::keywords([KeywordOption::new(
                    "done",
                    Msg {
                        message_id: "ab-keyword-railing-done",
                    }
                    .message_id,
                )
                .with_shortcut('d')]))
                .with_default(PromptInput::Keyword("done".to_owned()));
        }
        Ok(Step::Ask(prompt))
    }
}
