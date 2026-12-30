//! The wall tool: the chain of `archbuilder.wall.create` prompts behind the viewport and the
//! command line, without any windowing. [`Tool`] owns a command line and the state of the chain;
//! its methods take the pieces of the outside world (document, session, selection) in [`Env`] and
//! run the commands through the runner the caller gives, so the window and the tests drive the
//! same code.
//!
//! A chain is a run of walls from one start point: each wall is one `archbuilder.wall.create`
//! (one undo step per wall), and when a wall is placed the next one starts at its end with the
//! same storey, type, height and location line. The type is the one picked in the type selector
//! ([`crate::tool_type`]); a thickness typed at the prompt gives the wall a type of that thickness. The chain ends on Enter or Escape (the walls
//! already placed stay; the segment in progress is dropped), and when a wall ends at the start of
//! the chain after at least two walls (the `close` keyword, a typed or a clicked point).

use std::collections::BTreeMap;

use crate::running::{Change, Running};
use arc_base::{Error, ObjectId, Result};
use arc_command::prompt::{Point, PromptInput};
use arc_command::{
    CommandLine, Invocation, LineStep, Outcome, Registry, Session, Submitted, Target,
};
use arc_doc::{Document, Snapshot};
use archbuilder_commands::wall::{WALL_CREATE, point_of};
use archbuilder_commands::wall_draw::{self, DrawShape, WALL_DRAW};
use archbuilder_model::element_type::TypeKind;
use archbuilder_model::shape;
use archbuilder_model::spatial;
use archbuilder_model::types::{DEFAULT_THICKNESS, DOOR, MIN_WALL_LENGTH, STOREY, WINDOW};
use archbuilder_model::units::UnitSettings;
use serde_json::{Map, Value};

mod shapes;

use shapes::ShapeOptions;
pub(crate) use shapes::shapes;
pub(crate) use shapes::{Measure, Typed, ValueBox};
pub use shapes::{VALUE_PROMPT, shape_word};

/// What the tool reads from the outside: the commands, the document, the session (with the
/// context units for typed lengths), the selection and the seed of the next invocation.
pub struct Env<'a> {
    /// The product's commands, for the prompts.
    pub registry: &'a Registry,
    /// The document.
    pub document: &'a Document,
    /// The session the command line runs in.
    pub session: &'a Session,
    /// The selection.
    pub selection: &'a [ObjectId],
    /// The seed of the invocation.
    pub seed: u64,
}

/// Runs an invocation of a document command.
pub type Runner<'r> = &'r mut dyn FnMut(Invocation) -> Result<Outcome>;

/// The options and position of the chain being drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct Chain {
    /// The storey the walls stand on.
    pub storey: ObjectId,
    /// The elevation of the storey's level, where clicks land.
    pub elevation: f64,
    /// The start of the first wall, once placed.
    pub start: Option<[f64; 2]>,
    /// The end of the last wall placed: where the next one starts.
    pub end: Option<[f64; 2]>,
    /// The walls placed so far.
    pub walls: usize,
    /// The walls of the run of lines from `start`: a shape drawn or chosen starts it over.
    pub run: usize,
    /// The thickness of the next wall, in meters: its type's.
    pub thickness: f64,
    /// The thickness typed for the next wall, until a wall has it in its type.
    pub typed_thickness: Option<f64>,
    /// The thickness of the layers outside the core of the next wall's type, on the exterior
    /// and the interior side.
    pub core: [f64; 2],
    /// The type of the next wall: the type picked in the type selector, or the type the last
    /// wall got (a typed thickness gives a wall a type of that thickness).
    pub wall_type: Option<String>,
    /// The type picked in the type selector when the chain last looked; a new pick replaces
    /// `wall_type`.
    pub picked: Option<String>,
    /// The height of the next wall, once a wall carried it (unconnected walls only).
    pub height: Option<f64>,
    /// The level the next wall's top is constrained to, once a wall carried it.
    pub top_level: Option<String>,
    /// The location line of the next wall, once a wall carried it.
    pub location: Option<String>,
    /// Whether the next wall is flipped, once a wall carried it.
    pub flip: bool,
    /// The offset of the next wall's base from the storey's level, in meters.
    pub base_offset: Option<f64>,
    /// The height of the top above its level, where chosen.
    pub top_offset: Option<f64>,
    /// Whether the walls bound rooms, where chosen.
    pub room_bounding: Option<bool>,
    /// The start of each wall placed, in order: where the chain goes back to on undo. A shape
    /// drawn counts as one wall here and leaves no start.
    pub trail: Vec<Option<[f64; 2]>>,
    /// The shape being drawn and its options; one wall at a time without one.
    pub shape: ShapeOptions,
    /// A point behind the end of the last wall, and that end: where a tangent arc leaves.
    pub leaves: Option<[[f64; 2]; 2]>,
    /// The points the shape being drawn starts from.
    pub lead: Vec<[f64; 2]>,
}

/// The state of the wall tool of one tab.
#[derive(Debug, Default)]
pub struct Tool {
    line: CommandLine,
    chain: Option<Chain>,
    error: Option<Error>,
    /// The last placed wall was taken back and the host must undo its transaction.
    undo_wanted: bool,
    /// The pointer on the plane of the chain, where typed values grow toward.
    pointer: Option<[f64; 2]>,
    /// What was typed in the value box.
    typed: Option<Typed>,
    /// What a click would pick or make (the line of a pick, the faces of a fillet), and how far
    /// from the pointer it is looked for, in meters.
    hovered: Vec<shape::Segment>,
    /// What the view does not show, sorted: a pick passes over it.
    except: Vec<ObjectId>,
    /// A wall already stands where the hovered pick would put one.
    taken: bool,
    /// Why the wall under the pointer cannot give a rounded corner.
    reason: Option<Error>,
    /// The click of the pick being made, then with the wall it gave.
    aimed: Option<[f64; 2]>,
    last_pick: Option<([f64; 2], ObjectId)>,
    beside: Option<[f64; 2]>,
    reach: f64,
    /// The project's units and decimal mark, for the value box.
    units: Option<(UnitSettings, char)>,
}

pub(crate) fn target<'a>(env: &'a Env<'_>, localized: &'a BTreeMap<String, String>) -> Target<'a> {
    Target {
        registry: env.registry,
        document: env.document,
        session: env.session,
        selection: env.selection,
        localized,
        seed: env.seed,
    }
}

/// The storey the selection names (a selected storey, a selected level's storey or a selected
/// wall's storey), else the lowest storey, with the elevation of its level: where walls are drawn.
#[must_use]
pub fn storey_for(snapshot: &Snapshot, selection: &[ObjectId]) -> Option<(ObjectId, f64)> {
    let from_selection = selection.iter().find_map(|id| {
        let object = spatial::get(snapshot, *id)?;
        match spatial::type_of(snapshot, *id)?.as_str() {
            STOREY => Some(object),
            k if archbuilder_model::types::is_storey_element(k) => {
                spatial::get(snapshot, object.header.owner?)
            }
            DOOR | WINDOW => spatial::get(
                snapshot,
                spatial::get(snapshot, object.header.owner?)?.header.owner?,
            ),
            _ => spatial::objects(snapshot, STOREY)
                .into_iter()
                .find(|s| spatial::level_of(snapshot, s).is_some_and(|l| l.id == *id)),
        }
    });
    let storey = from_selection.or_else(|| spatial::lowest_storey(snapshot))?;
    let elevation = spatial::storey_elevation(snapshot, &storey);
    Some((storey.id, elevation))
}

/// The storey new elements go to: the storey of the plan view the session shows (the open view
/// wins over the selection), else [`storey_for`] (the selection's, then the lowest).
#[must_use]
pub fn working_storey(
    snapshot: &Snapshot,
    selection: &[ObjectId],
    session: &Session,
) -> Option<(ObjectId, f64)> {
    let view = session
        .setting(archbuilder_commands::annotation::VIEW_SETTING)
        .and_then(|v| v.as_str().and_then(|s| s.parse::<ObjectId>().ok()));
    view.and_then(|v| crate::plan_state::storey_of(snapshot, v))
        .or_else(|| storey_for(snapshot, selection))
}

impl Env<'_> {
    /// The storey new elements go to (see [`working_storey`]).
    #[must_use]
    pub fn storey(&self) -> Option<(ObjectId, f64)> {
        working_storey(&self.document.snapshot(), self.selection, self.session)
    }
}

impl Tool {
    /// An idle tool.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The command line, for the prompt and the options it shows.
    #[must_use]
    pub fn line(&self) -> &CommandLine {
        &self.line
    }

    /// The chain being drawn.
    #[must_use]
    pub fn chain(&self) -> Option<&Chain> {
        self.chain.as_ref()
    }

    /// The error a click or a rejected answer left, taken once.
    pub fn take_error(&mut self) -> Option<Error> {
        self.error.take()
    }

    /// True while a command of the line is asking.
    #[must_use]
    pub fn active(&self) -> bool {
        self.line.active().is_some()
    }

    /// Starts a chain of curtain walls: the first curtain wall type of the document (one is made
    /// when there is none) is the type of the walls drawn.
    ///
    /// # Errors
    /// The errors of the type command and of [`Self::begin`].
    pub fn begin_curtain(&mut self, env: &Env<'_>, run: Runner<'_>) -> Result<()> {
        let snapshot = env.document.snapshot();
        let id = match archbuilder_commands::curtain::first_type(&snapshot) {
            Some(id) => id,
            None => {
                let outcome = run(Invocation::new(
                    archbuilder_commands::curtain::CURTAIN_TYPE,
                    serde_json::json!({}),
                ))?;
                outcome
                    .value
                    .get("type")
                    .and_then(Value::as_str)
                    .and_then(|t| t.parse().ok())
                    .ok_or_else(|| Error::new(archbuilder_commands::error::codes::NO_BUILDING))?
            }
        };
        crate::tool_type::choose(TypeKind::Wall, id);
        self.begin(env, run)
    }

    /// Takes the project's units and decimal mark; called once a frame.
    pub fn frame(&mut self, units: UnitSettings, separator: char) {
        self.units = Some((units, separator));
        if let Some(typed) = &mut self.typed {
            typed.fresh = false;
        }
    }

    /// Starts a chain: the start-point prompt of the first wall, on the storey of the selection
    /// or the lowest storey.
    ///
    /// # Errors
    /// `ab.cmd.no_building` without a storey; the errors of the command line.
    pub fn begin(&mut self, env: &Env<'_>, run: Runner<'_>) -> Result<()> {
        self.line.cancel();
        self.chain = None;
        let (storey, elevation) = env
            .storey()
            .ok_or_else(|| Error::new(archbuilder_commands::error::codes::NO_BUILDING))?;
        self.line.set_last_point(None)?;
        self.chain = Some(Chain {
            storey,
            elevation,
            start: None,
            end: None,
            walls: 0,
            run: 0,
            thickness: DEFAULT_THICKNESS,
            typed_thickness: None,
            core: [0.0, 0.0],
            wall_type: None,
            picked: None,
            height: None,
            top_level: None,
            location: None,
            flip: false,
            base_offset: None,
            top_offset: None,
            room_bounding: None,
            trail: Vec::new(),
            shape: ShapeOptions::default(),
            leaves: None,
            lead: Vec::new(),
        });
        self.next(env, run)
    }

    /// Starts arc walls: the tool on arcs by their ends.
    ///
    /// # Errors
    /// As [`Self::begin`].
    pub fn begin_arc(&mut self, env: &Env<'_>, run: Runner<'_>) -> Result<()> {
        self.begin(env, run)?;
        self.choose(env, run, (Some(DrawShape::ArcEnds), true))
    }

    /// Goes on with arcs by their ends from the start of the wall being drawn: what the keyword
    /// `arc` of the wall prompt means in the window.
    fn arcs(&mut self, env: &Env<'_>, run: Runner<'_>) -> Result<()> {
        let from = self
            .points()
            .first()
            .copied()
            .or_else(|| self.chain.as_ref().and_then(|c| c.end));
        self.choose(env, run, (Some(DrawShape::ArcEnds), true))?;
        match from {
            Some(from) => self.answer(env, run, from),
            None => Ok(()),
        }
    }

    /// Whether `text` answers the prompt with its keyword `arc`.
    fn asks_arc(&self, text: &str) -> bool {
        self.line
            .active()
            .and_then(|s| s.prompt())
            .is_some_and(|p| {
                p.keyword_options().any(|o| {
                    o.id == "arc"
                        && (text.eq_ignore_ascii_case("arc")
                            || o.shortcut.is_some_and(|c| {
                                text.eq_ignore_ascii_case(c.encode_utf8(&mut [0; 4]))
                            }))
                })
            })
    }

    /// Carries the values in effect to the chain, so that a prompt started over keeps them.
    fn keep_options(&mut self) {
        let prompt = self.line.active().and_then(|s| s.prompt());
        let (Some(chain), Some(args)) = (&mut self.chain, prompt.map(|p| &p.message.args)) else {
            return;
        };
        let number = |key: &str| args.get(key).and_then(|v| v.parse::<f64>().ok());
        if let Some(t) = number("thickness_m")
            && t.to_bits() != chain.thickness.to_bits()
        {
            chain.typed_thickness = Some(t);
        }
        match args.get("bound").map(String::as_str) {
            Some("level") => {
                chain.top_level = args.get("top_level").cloned();
                chain.height = None;
            }
            Some("free") => {
                chain.top_level = None;
                chain.height = number("height_m");
            }
            _ => {}
        }
        // "face" is the message's word for a pick against a face, not a location line.
        if let Some(location) = args.get("location").filter(|l| *l != "face") {
            chain.location = Some(location.clone());
        }
        chain.flip = args.get("flip").is_some_and(|f| f == "true");
        chain.shape.join = args.get("join").is_none_or(|j| j != "false");
        chain.shape.offset = number("offset_m").unwrap_or(chain.shape.offset);
        chain.shape.radius = number("radius_m").unwrap_or(chain.shape.radius);
        chain.shape.sides = args
            .get("sides")
            .and_then(|v| v.parse().ok())
            .unwrap_or(chain.shape.sides);
    }

    /// Starts the prompts of the next wall with the options the chain carries.
    fn next(&mut self, env: &Env<'_>, run: Runner<'_>) -> Result<()> {
        self.typed = None;
        let snapshot = env.document.snapshot();
        let Some(chain) = &mut self.chain else {
            return Ok(());
        };
        let picked = crate::tool_type::current_param(&snapshot, TypeKind::Wall);
        if picked != chain.picked || chain.wall_type.is_none() {
            chain.wall_type.clone_from(&picked);
            if picked != chain.picked {
                chain.typed_thickness = None;
            }
            chain.picked = picked;
        }
        // The thickness and core of the type, for the prompt and the preview.
        if let Some(t) = chain
            .wall_type
            .as_deref()
            .and_then(|id| id.parse().ok())
            .and_then(|id| spatial::get(&snapshot, id))
            .and_then(|t| archbuilder_model::element_type::Layers::from_values(&t.values))
        {
            chain.thickness = t.total();
            chain.core = t.core_offsets();
        }
        // A typed thickness wins over the type's: it gives the wall a type of one layer.
        if let Some(typed) = chain.typed_thickness {
            chain.thickness = typed;
            chain.core = [0.0; 2];
        }
        let chain = &*chain;
        let mut preset = Map::new();
        preset.insert("storey".into(), Value::from(chain.storey.to_string()));
        if let Some(end) = chain.end {
            preset.insert("start".into(), Value::from(end.to_vec()));
        }
        if let Some(wall_type) = &chain.wall_type {
            preset.insert("type".into(), Value::from(wall_type.as_str()));
        }
        if chain.wall_type.is_some() || chain.typed_thickness.is_some() {
            preset.insert("thickness".into(), Value::from(chain.thickness));
        }
        if let Some(level) = &chain.top_level {
            preset.insert("top_level".into(), Value::from(level.as_str()));
        } else if let Some(height) = chain.height {
            preset.insert("height".into(), Value::from(height));
        }
        if chain.flip {
            preset.insert("flip".into(), Value::from(true));
        }
        if let Some(offset) = chain.base_offset {
            preset.insert("base_offset".into(), Value::from(offset));
        }
        if let Some(location) = &chain.location {
            preset.insert("location_line".into(), Value::from(location.as_str()));
        }
        if let (Some(offset), true) = (chain.top_offset, chain.top_level.is_some()) {
            preset.insert("top_offset".into(), Value::from(offset));
        }
        if let Some(bounds) = chain.room_bounding {
            preset.insert("room_bounding".into(), Value::from(bounds));
        }
        if let (Some(start), true) = (chain.start, chain.run >= 2) {
            preset.insert("close_to".into(), Value::from(start.to_vec()));
        }
        let command = chain.shape.preset(&mut preset, chain.leaves);
        let picks = chain.shape.drawn.and_then(DrawShape::picks).is_some();
        if (picks || chain.shape.drawn == Some(DrawShape::Fillet)) && !self.except.is_empty() {
            let except: Vec<String> = self.except.iter().map(ToString::to_string).collect();
            preset.insert("except".into(), Value::from(except));
        }
        let lead = preset
            .get("points")
            .and_then(Value::as_array)
            .map(|p| p.iter().filter_map(|v| point_of(Some(v))).collect())
            .unwrap_or_default();
        if let Some(chain) = &mut self.chain {
            chain.lead = lead;
        }
        let localized = BTreeMap::new();
        let step = LineStep::Start { command, preset };
        let result = self.line.drive(&target(env, &localized), step, run);
        if let Err(error) = result {
            // A start that fails ends the chain.
            self.chain = None;
            return Err(error);
        }
        self.follow(env, run, result)
    }

    /// Takes what a line step led to: a wall that was placed continues the chain; a rejected
    /// answer or a refused wall is kept as the pending error, and the prompt starts again from
    /// the end of the last wall placed.
    fn follow(&mut self, env: &Env<'_>, run: Runner<'_>, result: Result<Submitted>) -> Result<()> {
        let progress = |tool: &Self| (tool.chain.as_ref().map(|c| c.walls), tool.points());
        let before = progress(self);
        let followed = self.follow_result(env, run, result);
        // The values were for the point just taken; an option leaves them.
        if progress(self) != before {
            self.typed = None;
        }
        followed
    }

    fn follow_result(
        &mut self,
        env: &Env<'_>,
        run: Runner<'_>,
        result: Result<Submitted>,
    ) -> Result<()> {
        match result {
            Err(error) if self.chain.is_some() => {
                self.error = Some(error);
                self.line.cancel();
                self.next(env, run)
            }
            Err(error) => Err(error),
            Ok(Submitted::Rejected { error, .. }) => {
                if let Some(typed) = &mut self.typed {
                    typed.refuse(&error);
                }
                self.error = Some(error);
                Ok(())
            }
            Ok(Submitted::Ran(outcome)) if outcome.command == WALL_CREATE => {
                self.placed(&outcome.value);
                self.next(env, run)
            }
            Ok(Submitted::Ran(outcome)) if outcome.command == WALL_DRAW => {
                self.drawn(&outcome.value);
                self.next(env, run)
            }
            Ok(Submitted::Cancelled | Submitted::Idle) => {
                self.chain = None;
                Ok(())
            }
            // The next point is asked for.
            Ok(_) => Ok(()),
        }
    }

    /// The type and height options a placed wall leaves for the next one.
    fn carry(chain: &mut Chain, wall: &Value) {
        chain.thickness = wall
            .get("thickness")
            .and_then(Value::as_f64)
            .unwrap_or(chain.thickness);
        chain.wall_type = wall.get("type").and_then(Value::as_str).map(str::to_owned);
        chain.typed_thickness = None;
        chain.top_level = wall
            .get("top_level")
            .and_then(Value::as_str)
            .map(str::to_owned);
        chain.height = wall
            .get("height")
            .and_then(Value::as_f64)
            .filter(|_| chain.top_level.is_none());
        chain.flip = wall.get("flip").and_then(Value::as_bool).unwrap_or(false);
        chain.base_offset = wall
            .get("base_offset")
            .and_then(Value::as_f64)
            .filter(|v| v.to_bits() != 0.0_f64.to_bits());
        chain.shape.join = wall.get("join").and_then(Value::as_bool).unwrap_or(true);
        chain.leaves =
            wall.get("leaves")
                .and_then(Value::as_array)
                .and_then(|p| match p.as_slice() {
                    [tail, end] => Some([point_of(Some(tail))?, point_of(Some(end))?]),
                    _ => None,
                });
        chain.location = wall
            .get("location_line")
            .and_then(Value::as_str)
            .map(str::to_owned);
    }

    /// A wall was placed: the chain carries its options and ends when it closed.
    fn placed(&mut self, wall: &Value) {
        let Some(chain) = &mut self.chain else {
            return;
        };
        let start = point_of(wall.get("start"));
        let end = point_of(wall.get("end"));
        chain.start = chain.start.or(start);
        chain.end = end;
        chain.walls += 1;
        chain.run += 1;
        chain.trail.push(start);
        Self::carry(chain, wall);
        // Walls drawn one at a time do not chain.
        if !chain.shape.chained {
            chain.start = None;
            chain.end = None;
            chain.run = 0;
        }
        if let (Some(first), Some(end), true) = (chain.start, end, chain.run >= 2)
            && wall_draw::near(first, end)
        {
            self.chain = None;
        }
    }

    /// A click at `at` (project coordinates, on the storey's level plane).
    ///
    /// # Errors
    /// The errors of the command line.
    pub fn click(&mut self, env: &Env<'_>, run: Runner<'_>, at: [f64; 2]) -> Result<()> {
        // A typed value holds against the click, as the preview shows.
        if self.typed.is_some() {
            if !self.is_fillet() {
                self.pointer = Some(at);
                return self.place_value(env, run);
            }
            if !self.take_radius(env, run)? {
                return Ok(());
            }
        }
        self.answer(env, run, at)
    }

    /// Answers the point prompt with `at`.
    fn answer(&mut self, env: &Env<'_>, run: Runner<'_>, at: [f64; 2]) -> Result<()> {
        let picking = self.picking();
        let Some(prompt) = self.line.active().and_then(|s| s.prompt()) else {
            return Ok(());
        };
        if !prompt
            .accepts
            .iter()
            .any(|a| matches!(a, arc_command::prompt::Accept::Point { .. }))
        {
            return Ok(());
        }
        // A pick answers with a point beside what it found within the pointer's reach, and with
        // nothing there says so.
        let at = if picking {
            if !self.hover(&env.document.snapshot(), at, self.reach) {
                let faces = self.picks_faces();
                let nothing = || archbuilder_commands::wall_draw::nothing_to_pick(faces);
                self.error = Some(self.reason.take().unwrap_or_else(nothing));
                return Ok(());
            }
            if self.taken {
                let there = archbuilder_commands::error::codes::WALL_THERE;
                self.error = Some(Error::new(there));
                return Ok(());
            }
            self.aimed = Some(at);
            self.beside.unwrap_or(at)
        } else {
            at
        };
        let input = PromptInput::Point(Point {
            x: at[0],
            y: at[1],
            z: None,
        });
        // A refused corner keeps the radius and the first click.
        let first = self.points().first().copied().filter(|_| self.is_fillet());
        if first.is_some() {
            self.keep_options();
        }
        let localized = BTreeMap::new();
        let result = self
            .line
            .drive(&target(env, &localized), LineStep::Answer(input), run);
        self.follow(env, run, result)?;
        match first {
            Some(first) if self.error.is_some() && self.points().is_empty() => {
                self.answer(env, run, first)
            }
            _ => Ok(()),
        }
    }

    /// A line the user typed. While the tool asks, empty text (Enter) ends the chain; otherwise
    /// the text answers the prompt (a point, a distance or a keyword). With nothing active, a
    /// line naming the wall command starts a chain and any other line goes to the command line.
    ///
    /// # Errors
    /// The errors of the command line.
    pub fn text(&mut self, env: &Env<'_>, run: Runner<'_>, text: &str) -> Result<()> {
        let mut text = text.trim();
        // Enter draws a path that has walls.
        if text.is_empty() && self.path_can_end() {
            text = "done";
        }
        if self.active() {
            if let Some(shape) = shapes::shape_named(text) {
                return self.choose(env, run, shape);
            }
            if self.asks_arc(text) {
                return self.arcs(env, run);
            }
            if text.is_empty() {
                // Enter at a value prompt keeps the value in effect; at a point prompt it ends
                // the chain.
                if self
                    .line
                    .active()
                    .and_then(|s| s.prompt())
                    .is_some_and(|p| {
                        !p.accepts
                            .iter()
                            .any(|a| matches!(a, arc_command::prompt::Accept::Point { .. }))
                    })
                {
                    let localized = BTreeMap::new();
                    let result =
                        self.line
                            .drive(&target(env, &localized), LineStep::Submit(""), run);
                    return self.follow(env, run, result);
                }
                self.stop();
                return Ok(());
            }
            let localized = BTreeMap::new();
            let result = self
                .line
                .drive(&target(env, &localized), LineStep::Submit(text), run);
            return self.follow(env, run, result);
        }
        if is_wall_word(text) {
            return self.begin(env, run);
        }
        let localized = BTreeMap::new();
        let result = self
            .line
            .drive(&target(env, &localized), LineStep::Submit(text), run);
        self.follow(env, run, result)
    }

    /// Steps back one answer of the active command.
    ///
    /// # Errors
    /// The errors of the command line.
    pub fn back(&mut self, env: &Env<'_>, run: Runner<'_>) -> Result<()> {
        if !self.active() {
            return Ok(());
        }
        self.typed = None;
        // Nothing answered in the segment in progress: take back the last wall placed. The host
        // undoes its transaction ([`Self::take_undo`]) and the chain goes on from that wall's start.
        let answered = self.line.active().is_some_and(|s| !s.answers().is_empty());
        if !answered && let Some(chain) = self.chain.as_mut().filter(|c| c.walls > 0) {
            let from = chain.trail.pop().flatten().filter(|_| chain.shape.chained);
            chain.walls -= 1;
            chain.run = chain.run.saturating_sub(1);
            chain.end = from;
            chain.leaves = None;
            if chain.walls == 0 {
                chain.start = None;
                chain.end = None;
            }
            let last = chain.end.map(|p| Point {
                x: p[0],
                y: p[1],
                z: None,
            });
            self.undo_wanted = true;
            self.line.cancel();
            self.line.set_last_point(last)?;
            return self.next(env, run);
        }
        let localized = BTreeMap::new();
        let result = self
            .line
            .drive(&target(env, &localized), LineStep::Back, run);
        self.follow(env, run, result)
    }

    /// Whether a wall was taken back since the last call, so the host must undo its transaction;
    /// taken once.
    pub fn take_undo(&mut self) -> bool {
        std::mem::take(&mut self.undo_wanted)
    }

    /// Points the direct distance of a typed length along the line from the segment's start to
    /// `cursor`.
    pub fn aim(&mut self, cursor: [f64; 2]) {
        self.pointer = Some(cursor);
        let direction = self.line.base_point().and_then(|from| {
            let (dx, dy) = (cursor[0] - from.x, cursor[1] - from.y);
            (dx.hypot(dy) > MIN_WALL_LENGTH).then_some([dx, dy])
        });
        // A direction that is not finite is dropped; the line keeps the one it had.
        let _ = self.line.set_pointer_direction(direction);
    }

    /// Escape: a shape loses its last point; a chain of lines loses a start point clicked with no
    /// wall after it. With nothing to drop it ends the tool (the walls placed stay).
    ///
    /// # Errors
    /// The errors of the command line.
    pub fn escape(&mut self, env: &Env<'_>, run: Runner<'_>) -> Result<()> {
        let Some(chain) = &self.chain else {
            self.stop();
            return Ok(());
        };
        let points = self.points();
        let again: Vec<[f64; 2]> = if chain.shape.drawn.is_some() {
            // The points clicked, but the last.
            let clicked = points.get(chain.lead.len()..).unwrap_or_default();
            let Some((_, kept)) = clicked.split_last() else {
                self.stop();
                return Ok(());
            };
            kept.to_vec()
        } else if chain.end.is_none() && !points.is_empty() {
            Vec::new()
        } else {
            self.stop();
            return Ok(());
        };
        self.keep_options();
        self.restart(env, run, again)
    }

    /// Starts the prompt over and gives it the points of `again`.
    fn restart(&mut self, env: &Env<'_>, run: Runner<'_>, again: Vec<[f64; 2]>) -> Result<()> {
        self.line.cancel();
        self.line.set_last_point(None)?;
        self.next(env, run)?;
        for point in again {
            self.answer(env, run, point)?;
        }
        Ok(())
    }

    /// A type was picked in the type selector: the segment in progress takes it at once when no
    /// point of it was answered yet; otherwise the next wall does.
    ///
    /// # Errors
    /// The errors of the command line.
    pub fn retype(&mut self, env: &Env<'_>, run: Runner<'_>) -> Result<()> {
        let answered = self.line.active().is_some_and(|s| !s.answers().is_empty());
        if self.chain.is_none() || answered {
            return Ok(());
        }
        self.line.cancel();
        self.next(env, run)
    }

    /// What the next wall gets; `None` while no wall is being drawn.
    #[must_use]
    pub fn running(&self) -> Option<Running> {
        let chain = self.chain.as_ref()?;
        let args = self
            .line
            .active()
            .and_then(|s| s.prompt())
            .map(|p| &p.message.args);
        let arg = |name: &str| args.and_then(|a| a.get(name));
        let location = arg("location")
            .filter(|l| *l != "face")
            .or(chain.location.as_ref());
        let level = match arg("bound").map(String::as_str) {
            Some("level") => arg("top_level").and_then(|id| id.parse().ok()),
            Some(_) => None,
            None => chain.top_level.as_deref().and_then(|id| id.parse().ok()),
        };
        let mut out = Running::new(TypeKind::Wall, chain.storey);
        out.location = Some(location.map_or("center", String::as_str).to_owned());
        out.base_offset = Some(chain.base_offset.unwrap_or(0.0));
        out.top_offset = level.map(|_| chain.top_offset.unwrap_or(0.0));
        out.room_bounding = Some(chain.room_bounding);
        out.top_level = Some(level);
        out.height = arg("height_m")
            .and_then(|v| v.parse().ok())
            .or(chain.height);
        Some(out)
    }

    /// Changes the options of the next wall, keeping the points already given.
    ///
    /// # Errors
    /// The errors of the command line.
    pub fn adjust(&mut self, env: &Env<'_>, run: Runner<'_>, changes: &[Change]) -> Result<()> {
        if self.chain.is_none() || changes.is_empty() {
            return Ok(());
        }
        let height = self.running().and_then(|r| r.height);
        self.keep_options();
        let points: Vec<PromptInput> = self
            .line
            .active()
            .into_iter()
            .flat_map(|s| s.answers().iter())
            .filter(|a| matches!(a.input, PromptInput::Point(_)))
            .map(|a| a.input.clone())
            .collect();
        let snapshot = env.document.snapshot();
        let Some(chain) = &mut self.chain else {
            return Ok(());
        };
        for change in changes {
            match change {
                Change::Storey(id) => {
                    if let Some(storey) = spatial::get(&snapshot, *id) {
                        chain.storey = *id;
                        chain.elevation = spatial::storey_elevation(&snapshot, &storey);
                        // The level that held the top may lie below the new storey.
                        chain.top_level = None;
                    }
                }
                Change::BaseOffset(v) => chain.base_offset = Some(*v),
                Change::TopOffset(v) => chain.top_offset = Some(*v),
                Change::RoomBounding(on) => chain.room_bounding = *on,
                Change::TopLevel(Some(level)) => {
                    chain.top_level = Some(level.to_string());
                    chain.height = None;
                }
                Change::TopLevel(None) => {
                    chain.top_level = None;
                    chain.height = height;
                }
                Change::Height(v) => {
                    chain.top_level = None;
                    chain.height = Some(*v);
                }
                _ => {}
            }
        }
        self.line.cancel();
        self.next(env, run)?;
        for point in points {
            if self.line.active().is_none() {
                break;
            }
            let localized = BTreeMap::new();
            let step = LineStep::Answer(point);
            let result = self.line.drive(&target(env, &localized), step, run);
            self.follow(env, run, result)?;
        }
        Ok(())
    }

    /// Enter or Escape: drops the segment in progress and ends the chain. The walls already
    /// placed stay.
    pub fn stop(&mut self) {
        self.typed = None;
        self.line.cancel();
        self.chain = None;
    }
}

/// The arrow that marks the exterior face of a wall from `start` to `end` while it is drawn: the
/// exterior is on the left of that direction (see `Wall::extent`), `face` is the offset of the
/// exterior face from the baseline measured to the left. The polyline runs from the face at the
/// midpoint out to the tip, then back along both barbs; `None` for a segment without a length.
#[must_use]
pub fn exterior_cue(start: [f64; 2], end: [f64; 2], face: f64) -> Option<Vec<[f64; 2]>> {
    const REACH: f64 = 0.8;
    const BARB: f64 = 0.25;
    let (dx, dy) = (end[0] - start[0], end[1] - start[1]);
    let length = dx.hypot(dy);
    if length <= MIN_WALL_LENGTH {
        return None;
    }
    let (u, n) = ([dx / length, dy / length], [-dy / length, dx / length]);
    let at = |along: f64, across: f64| {
        [
            (start[0] + end[0]) / 2.0 + u[0] * along + n[0] * across,
            (start[1] + end[1]) / 2.0 + u[1] * along + n[1] * across,
        ]
    };
    let tip = at(0.0, face + REACH);
    Some(vec![
        at(0.0, face),
        tip,
        at(-BARB, face + REACH - BARB),
        tip,
        at(BARB, face + REACH - BARB),
    ])
}

/// Whether `text` names the wall command: its identifier or the word `wall` or `duvar`.
pub(crate) fn is_wall_word(text: &str) -> bool {
    [WALL_CREATE, "wall", "duvar"]
        .iter()
        .any(|w| text.eq_ignore_ascii_case(w))
}

#[cfg(test)]
mod cue_tests {
    use super::exterior_cue;

    #[test]
    fn the_cue_points_to_the_left_of_the_direction_and_flips_with_it() {
        let cue = exterior_cue([0.0, 0.0], [4.0, 0.0], 0.1).unwrap_or_default();
        assert_eq!((cue[0], cue[1]), ([2.0, 0.1], [2.0, 0.9]));
        // The reversed baseline (a flipped wall) puts the cue on the other side.
        let flipped = exterior_cue([4.0, 0.0], [0.0, 0.0], 0.1).unwrap_or_default();
        assert_eq!(flipped[1], [2.0, -0.9]);
        assert!(exterior_cue([1.0, 1.0], [1.0, 1.0], 0.0).is_none());
    }
}
