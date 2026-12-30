//! The floor tool: the prompts of `archbuilder.floor.create` (or of `archbuilder.floor.add_hole`)
//! behind the viewport and the command line, without any windowing. [`FloorTool`] owns a command
//! line; its methods take the pieces of the outside world in [`Env`] and run the commands
//! through the runner the caller gives, so the window and the tests drive the same code.
//!
//! In the walls mode (the start) a click on a wall picks it and Enter makes the floor; a click
//! inside a closed loop of joined walls, with nothing picked yet, picks the whole loop and makes
//! the floor at once (a roof, or a floor on the exterior face, takes the walls around the whole
//! building instead: [`FloorTool::whole`]). The keyword `sketch` switches to the sketch mode, where points are clicked
//! or typed and Enter (or `close`) closes the boundary; `walls` switches back. After a floor is
//! made the tool asks for the next one, in the same mode. Escape steps out one level at a time:
//! the first one cancels only the segment that follows the pointer and keeps the points placed
//! (they stay editable, `undo` still removes the last), the second discards the sketch or the
//! picks and asks again, the third ends the tool. The shape and the values given for it stay for
//! the next element; [`OutlineBox`] is the value box of a shape's second point. A hole is a sketch of its own, in the selected
//! floor.
//!
//! The same tool runs `archbuilder.roof.create` ([`FloorTool::begin_roof`]): the picks, the sketch
//! and the keywords are those of a floor, and the walls are picked on their exterior faces.

use std::collections::BTreeMap;

use crate::running::{Change, Running};
use arc_base::{Error, ObjectId, Result};
use arc_command::prompt::{Accept, Point, PromptInput};
use arc_command::{CommandLine, LineStep, Submitted, Target};
use arc_ui::{OptionControl, PromptControls};
use archbuilder_commands::ceiling::CEILING_CREATE;
use archbuilder_commands::floor::{FLOOR_ADD_HOLE, FLOOR_CREATE};
use archbuilder_commands::opening::{SHAFT_CREATE, VERTICAL_OPENING_CREATE};
use archbuilder_commands::outline;
use archbuilder_commands::roof::ROOF_CREATE;
use archbuilder_model::element_type::TypeKind;
use archbuilder_model::floor;
use archbuilder_model::spatial;
use archbuilder_model::units::UnitSettings;
use serde_json::{Map, Value};

use crate::wall_tool::{Env, Measure, Runner, Typed, ValueBox};

/// The state of the floor tool of one tab.
#[derive(Debug, Default)]
pub struct FloorTool {
    line: CommandLine,
    state: Option<State>,
    error: Option<Error>,
    /// The first Escape cancelled the segment that follows the pointer; the next answer brings
    /// it back.
    band_off: bool,
    /// How many answers of the prompt in progress the tool gave again itself.
    replayed: usize,
    /// The elements this run of the tool made and Undo has not taken back.
    made: usize,
    /// Whether Undo asked for the last element back.
    undo_wanted: bool,
    /// The answers there were when a type was picked and not yet used: a thickness among them
    /// gives way to the type's.
    retyped: Option<usize>,
}

/// What the tool is doing.
#[derive(Debug, Clone, PartialEq)]
pub struct State {
    /// The storey the floor goes on.
    pub storey: ObjectId,
    /// The elevation of the storey's level, where clicks land.
    pub elevation: f64,
    /// The floor that gets a hole, for the hole tool.
    pub hole_in: Option<ObjectId>,
    /// Whether the next floor starts as a sketch (the mode the last one ended in).
    pub sketch: bool,
    /// Whether the tool makes roofs instead of floors.
    pub roof: bool,
    /// The command a floor-like tool makes its elements with: floors, roofs, ceilings, shafts or
    /// vertical openings; the hole tool runs `archbuilder.floor.add_hole`.
    pub command: &'static str,
    /// The floor, roof or ceiling a vertical opening is cut in.
    pub host: Option<ObjectId>,
    /// A floor's or ceiling's offset from the level, or a roof's base offset, in meters.
    pub offset: Option<f64>,
    /// A roof's overhang in meters.
    pub overhang: Option<f64>,
}

fn target<'a>(env: &'a Env<'_>, localized: &'a BTreeMap<String, String>) -> Target<'a> {
    Target {
        registry: env.registry,
        document: env.document,
        session: env.session,
        selection: env.selection,
        localized,
        seed: env.seed,
    }
}

impl FloorTool {
    /// An idle tool.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The sketched shape being given: its keyword, the sides of a polygon and its first point.
    #[must_use]
    pub fn shape(&self) -> Option<(&str, u32, Option<[f64; 2]>)> {
        outline::given(self.line.active()?.answers().iter().map(|a| &a.input))
    }

    /// The command line, for the prompt and the options it shows.
    #[must_use]
    pub fn line(&self) -> &CommandLine {
        &self.line
    }

    /// What the tool is doing, while it runs.
    #[must_use]
    pub fn state(&self) -> Option<&State> {
        self.state.as_ref()
    }

    /// Whether the segment that follows the pointer is cancelled (by Escape) until the next answer.
    #[must_use]
    pub fn band_off(&self) -> bool {
        self.band_off
    }

    /// The error a click or a rejected answer left, taken once.
    pub fn take_error(&mut self) -> Option<Error> {
        self.error.take()
    }

    /// True while a command of the line is asking.
    #[must_use]
    pub fn running(&self) -> bool {
        self.state.is_some() && self.line.active().is_some()
    }

    /// The mode and the points of the prompt in progress: whether it is a sketch, and the points
    /// answered since the mode was last chosen (in the walls mode, the picks).
    #[must_use]
    pub fn progress(&self) -> (bool, Vec<[f64; 2]>) {
        let Some(session) = self.line.active() else {
            return (false, Vec::new());
        };
        let mut sketch = session.preset().get("mode").and_then(Value::as_str) == Some("sketch")
            || self.state.as_ref().is_some_and(|s| s.hole_in.is_some());
        let mut points = Vec::new();
        for answer in session.answers() {
            match &answer.input {
                PromptInput::Point(p) => points.push([p.x, p.y]),
                PromptInput::Keyword(k) if k == "sketch" => {
                    sketch = true;
                    points.clear();
                }
                PromptInput::Keyword(k) if k == "undo" => {
                    points.pop();
                }
                PromptInput::Keyword(k) if k == "walls" => {
                    sketch = false;
                    points.clear();
                }
                _ => {}
            }
        }
        (sketch, points)
    }

    /// How many answers of the prompt in progress the tool gave again itself.
    #[must_use]
    pub fn replayed(&self) -> usize {
        self.replayed
    }

    /// The elements Undo can still take back one by one while the tool runs.
    #[must_use]
    pub fn made(&self) -> usize {
        self.made
    }

    /// Whether an element was taken back since the last call, so the host must undo its
    /// transaction; taken once.
    pub fn take_undo(&mut self) -> bool {
        std::mem::take(&mut self.undo_wanted)
    }

    /// A type was picked in the type selector: the prompt starts again with it while no point of
    /// the floor was given yet; otherwise the next floor takes it.
    ///
    /// # Errors
    /// The errors of the command line.
    pub fn retype(&mut self, env: &Env<'_>, run: Runner<'_>) -> Result<()> {
        if self.state.as_ref().is_none_or(|s| s.hole_in.is_some()) {
            return Ok(());
        }
        let mut keep = self.answers();
        self.retyped = Some(keep.len());
        if !self.progress().1.is_empty() {
            return Ok(());
        }
        let replayed = self.replayed - self.drop_retyped(&mut keep);
        self.line.cancel();
        self.next(env, run)?;
        give(&mut self.line, env, run, keep);
        self.replayed = replayed;
        Ok(())
    }

    /// Leaves out of `answers` the thickness given before a type was picked. Returns how many of
    /// those left out the tool had given itself.
    fn drop_retyped(&mut self, answers: &mut Vec<PromptInput>) -> usize {
        let Some(mut upto) = self.retyped.take() else {
            return 0;
        };
        let (mut at, mut own) = (0, 0);
        while at < upto.min(answers.len()) {
            if matches!(&answers[at], PromptInput::Keyword(k) if k == "thickness") {
                let end = (at + 2).min(answers.len());
                own += end.min(self.replayed).saturating_sub(at);
                answers.drain(at..end);
                upto = upto.saturating_sub(2);
            } else {
                at += 1;
            }
        }
        own
    }

    /// What the next floor, roof or ceiling gets; `None` for the tools of openings.
    #[must_use]
    pub fn values(&self) -> Option<Running> {
        let state = self.state.as_ref().filter(|s| s.hole_in.is_none())?;
        let kind = if state.roof {
            TypeKind::Roof
        } else if state.command == CEILING_CREATE {
            TypeKind::Ceiling
        } else if state.command == FLOOR_CREATE {
            TypeKind::Floor
        } else {
            return None;
        };
        let mut out = Running::new(kind, state.storey);
        if state.roof {
            out.base_offset = Some(state.offset.unwrap_or(0.0));
            out.overhang = Some(state.overhang.unwrap_or(ROOF_OVERHANG));
        } else {
            out.offset = Some(state.offset.unwrap_or(0.0));
        }
        Some(out)
    }

    /// Changes the options of the next element, keeping what was already given.
    ///
    /// # Errors
    /// The errors of the command line.
    pub fn adjust(&mut self, env: &Env<'_>, run: Runner<'_>, changes: &[Change]) -> Result<()> {
        if changes.is_empty() {
            return Ok(());
        }
        let snapshot = env.document.snapshot();
        let answers = self.answers();
        let Some(state) = &mut self.state else {
            return Ok(());
        };
        for change in changes {
            match change {
                Change::Storey(id) => {
                    if let Some(storey) = spatial::get(&snapshot, *id) {
                        state.storey = *id;
                        state.elevation = spatial::storey_elevation(&snapshot, &storey);
                    }
                }
                Change::Offset(v) | Change::BaseOffset(v) => state.offset = Some(*v),
                Change::Overhang(v) => state.overhang = Some(*v),
                _ => {}
            }
        }
        self.line.cancel();
        self.next(env, run)?;
        self.give_again(env, run, answers);
        Ok(())
    }

    fn give_again(&mut self, env: &Env<'_>, run: Runner<'_>, answers: Vec<PromptInput>) {
        give(&mut self.line, env, run, answers);
        self.replayed = self.answers().len();
    }

    /// Starts the tool on the storey of the selection (else the lowest); with `hole_in`, the
    /// sketch of a hole in that floor.
    ///
    /// # Errors
    /// `ab.cmd.no_building` without a storey; the errors of the command line.
    pub fn begin(
        &mut self,
        env: &Env<'_>,
        run: Runner<'_>,
        hole_in: Option<ObjectId>,
    ) -> Result<()> {
        self.line.cancel();
        self.state = None;
        self.made = 0;
        let (storey, elevation) = env
            .storey()
            .ok_or_else(|| Error::new(archbuilder_commands::error::codes::NO_BUILDING))?;
        self.line.set_last_point(None)?;
        self.state = Some(State {
            storey,
            elevation,
            hole_in,
            sketch: false,
            roof: false,
            command: FLOOR_CREATE,
            host: None,
            offset: None,
            overhang: None,
        });
        self.next(env, run)
    }

    /// Starts the tool for the elements of `command` (ceilings, shafts or vertical openings) on
    /// the storey of the selection (else the lowest); a vertical opening is cut in `host`.
    ///
    /// # Errors
    /// `ab.cmd.no_building` without a storey; the errors of the command line.
    pub fn begin_for(
        &mut self,
        env: &Env<'_>,
        run: Runner<'_>,
        command: &'static str,
        host: Option<ObjectId>,
    ) -> Result<()> {
        self.line.cancel();
        self.state = None;
        self.made = 0;
        let (storey, elevation) = env
            .storey()
            .ok_or_else(|| Error::new(archbuilder_commands::error::codes::NO_BUILDING))?;
        self.line.set_last_point(None)?;
        self.state = Some(State {
            storey,
            elevation,
            hole_in: None,
            // A shaft and a vertical opening are sketches; the prompts know it.
            sketch: command != CEILING_CREATE,
            roof: false,
            command,
            host,
            offset: None,
            overhang: None,
        });
        self.next(env, run)
    }

    /// Starts the tool for roofs on the storey of the selection (else the lowest).
    ///
    /// # Errors
    /// `ab.cmd.no_building` without a storey; the errors of the command line.
    pub fn begin_roof(&mut self, env: &Env<'_>, run: Runner<'_>) -> Result<()> {
        self.line.cancel();
        self.state = None;
        self.made = 0;
        let (storey, elevation) = env
            .storey()
            .ok_or_else(|| Error::new(archbuilder_commands::error::codes::NO_BUILDING))?;
        self.line.set_last_point(None)?;
        self.state = Some(State {
            storey,
            elevation,
            hole_in: None,
            sketch: false,
            roof: true,
            command: ROOF_CREATE,
            host: None,
            offset: None,
            overhang: None,
        });
        self.next(env, run)
    }

    fn next(&mut self, env: &Env<'_>, run: Runner<'_>) -> Result<()> {
        self.replayed = 0;
        self.retyped = None;
        let Some(state) = &self.state else {
            return Ok(());
        };
        let mut preset = Map::new();
        preset.insert("storey".into(), Value::from(state.storey.to_string()));
        if let Some(offset) = state.offset {
            let key = if state.roof { "base_offset" } else { "offset" };
            preset.insert(key.into(), Value::from(offset));
        }
        if let Some(overhang) = state.overhang {
            preset.insert("overhang".into(), Value::from(overhang));
        }
        let command = match state.hole_in {
            Some(floor) => {
                preset.insert("floor".into(), Value::from(floor.to_string()));
                FLOOR_ADD_HOLE
            }
            None if state.roof => {
                if state.sketch {
                    preset.insert("mode".into(), Value::from("sketch"));
                }
                let snapshot = env.document.snapshot();
                if let Some(t) = crate::tool_type::current_param(
                    &snapshot,
                    archbuilder_model::element_type::TypeKind::Roof,
                ) {
                    preset.insert("type".into(), Value::from(t));
                }
                ROOF_CREATE
            }
            None if state.command == CEILING_CREATE => {
                if state.sketch {
                    preset.insert("mode".into(), Value::from("sketch"));
                }
                let snapshot = env.document.snapshot();
                if let Some(t) = crate::tool_type::current_param(
                    &snapshot,
                    archbuilder_model::element_type::TypeKind::Ceiling,
                ) {
                    preset.insert("type".into(), Value::from(t));
                }
                CEILING_CREATE
            }
            None if state.command == SHAFT_CREATE => {
                preset.insert("mode".into(), Value::from("sketch"));
                SHAFT_CREATE
            }
            None if state.command == VERTICAL_OPENING_CREATE => {
                preset.insert("mode".into(), Value::from("sketch"));
                if let Some(host) = state.host {
                    preset.insert("host".into(), Value::from(host.to_string()));
                }
                VERTICAL_OPENING_CREATE
            }
            None => {
                if state.sketch {
                    preset.insert("mode".into(), Value::from("sketch"));
                }
                let snapshot = env.document.snapshot();
                if let Some(t) = crate::tool_type::current_param(
                    &snapshot,
                    archbuilder_model::element_type::TypeKind::Floor,
                ) {
                    preset.insert("type".into(), Value::from(t));
                }
                FLOOR_CREATE
            }
        };
        let localized = BTreeMap::new();
        let step = LineStep::Start { command, preset };
        let result = self.line.drive(&target(env, &localized), step, run);
        self.follow(env, run, result)
    }

    /// Takes what a line step led to: a floor made starts the next one, a hole ends the tool, a
    /// rejected answer is kept as the pending error, a failed run ends the tool.
    fn follow(&mut self, env: &Env<'_>, run: Runner<'_>, result: Result<Submitted>) -> Result<()> {
        match result {
            Err(error) => {
                self.state = None;
                Err(error)
            }
            Ok(Submitted::Rejected { error, .. }) => {
                self.error = Some(error);
                Ok(())
            }
            Ok(Submitted::Ran(outcome))
                if [
                    FLOOR_CREATE,
                    ROOF_CREATE,
                    CEILING_CREATE,
                    SHAFT_CREATE,
                    VERTICAL_OPENING_CREATE,
                ]
                .contains(&outcome.command.as_str()) =>
            {
                self.next(env, run)
            }
            Ok(Submitted::Ran(_) | Submitted::Cancelled | Submitted::Idle) => {
                self.state = None;
                Ok(())
            }
            Ok(_) => Ok(()),
        }
    }

    /// Remembers the mode of the prompt in progress for the next floor.
    fn remember_mode(&mut self) {
        let (sketch, _) = self.progress();
        if let Some(state) = &mut self.state {
            state.sketch = sketch;
        }
    }

    /// The inputs answered so far in the prompt in progress.
    fn answers(&self) -> Vec<PromptInput> {
        self.line
            .active()
            .map(|s| s.answers().iter().map(|a| a.input.clone()).collect())
            .unwrap_or_default()
    }

    /// Takes a step of the line. When the command refuses what the step completed (a boundary
    /// that crosses itself, walls that do not meet), the error is kept as the pending one and the
    /// prompts start again with the answers given before the step, so nothing sketched is lost.
    fn drive(&mut self, env: &Env<'_>, run: Runner<'_>, step: LineStep<'_>) -> Result<()> {
        self.band_off = false;
        self.remember_mode();
        let mut before = self.answers();
        let replayed = self.replayed;
        let localized = BTreeMap::new();
        let result = self.line.drive(&target(env, &localized), step, run);
        match result {
            Err(error) if !before.is_empty() || self.state.is_some() => {
                // Only a run that failed after the prompts completed gets here with answers.
                self.error = Some(error);
                if before.is_empty() {
                    self.state = None;
                    return Ok(());
                }
                let replayed = replayed - self.drop_retyped(&mut before);
                self.next(env, run)?;
                for input in before {
                    let localized = BTreeMap::new();
                    let _ = self
                        .line
                        .drive(&target(env, &localized), LineStep::Answer(input), run);
                }
                self.replayed = replayed;
                Ok(())
            }
            other => {
                let made = matches!(other, Ok(Submitted::Ran(_)));
                if made {
                    self.drop_retyped(&mut before);
                }
                self.follow(env, run, other)?;
                if made && self.running() {
                    self.made += 1;
                    self.give_again(env, run, kept(&before));
                }
                Ok(())
            }
        }
    }

    fn answer(&mut self, env: &Env<'_>, run: Runner<'_>, input: PromptInput) -> Result<()> {
        self.drive(env, run, LineStep::Answer(input))
    }

    /// Whether a click inside takes the whole building instead of the room: roofs, and floors on
    /// the exterior face.
    #[must_use]
    pub fn whole(&self) -> bool {
        let command = self.state.as_ref().map(|s| s.command);
        command == Some(ROOF_CREATE)
            || command == Some(FLOOR_CREATE)
                && self.line.active().is_some_and(|session| {
                    let face = session.answers().iter().rev().find_map(|a| match &a.input {
                        PromptInput::Keyword(k) if k == "interior" || k == "exterior" => Some(k),
                        _ => None,
                    });
                    face.is_some_and(|k| k == "exterior")
                })
    }

    /// The storey whose walls are picked for an element on `storey`: a roof on a level without
    /// walls lies on the walls under it.
    #[must_use]
    pub fn walls_storey(&self, snapshot: &arc_doc::Snapshot, storey: ObjectId) -> ObjectId {
        if self
            .state
            .as_ref()
            .is_some_and(|s| s.command == ROOF_CREATE)
        {
            floor::roof_storey(snapshot, storey).0
        } else {
            storey
        }
    }

    /// A click at `at` (project coordinates, on the storey's level plane). In the walls mode it
    /// picks the wall under it, or the loop of walls around it when nothing is picked yet; in the
    /// sketch mode it is the next point.
    ///
    /// # Errors
    /// The errors of the command line.
    pub fn click(&mut self, env: &Env<'_>, run: Runner<'_>, at: [f64; 2]) -> Result<()> {
        let Some(prompt) = self.line.active().and_then(|s| s.prompt()) else {
            return Ok(());
        };
        if !prompt
            .accepts
            .iter()
            .any(|a| matches!(a, Accept::Point { .. }))
        {
            return Ok(());
        }
        let (sketch, points) = self.progress();
        let point = PromptInput::Point(Point {
            x: at[0],
            y: at[1],
            z: None,
        });
        if sketch {
            // A click on the first point closes the outline.
            let closes = points.len() >= 3
                && points
                    .first()
                    .is_some_and(|f| (f[0] - at[0]).hypot(f[1] - at[1]) < floor::MIN_EDGE);
            let input = if closes {
                PromptInput::Keyword("close".into())
            } else {
                point
            };
            return self.answer(env, run, input);
        }
        let Some(storey) = self.state.as_ref().map(|s| s.storey) else {
            return Ok(());
        };
        let snapshot = env.document.snapshot();
        // A ceiling is laid out like a room: the walls that bound rooms.
        let walls = if self
            .state
            .as_ref()
            .is_some_and(|s| s.command == CEILING_CREATE)
        {
            floor::room_walls(&snapshot, storey)
        } else {
            floor::storey_walls(&snapshot, self.walls_storey(&snapshot, storey))
        };
        if floor::wall_at(&walls, at).is_some() {
            return self.answer(env, run, point);
        }
        if points.is_empty()
            && self.whole()
            && let Some(picks) = floor::outline_picks(&walls, at)
        {
            for q in picks {
                let on = Point {
                    x: q[0],
                    y: q[1],
                    z: None,
                };
                self.answer(env, run, PromptInput::Point(on))?;
            }
            return self.answer(env, run, PromptInput::Keyword("done".into()));
        }
        if points.is_empty() && floor::loop_around(&walls, at).is_some() {
            self.answer(env, run, point)?;
            return self.answer(env, run, PromptInput::Keyword("done".into()));
        }
        // Neither a wall nor a closed loop of walls: tell the user, and wait for another click.
        if points.is_empty() {
            self.error = Some(Error::new(
                archbuilder_commands::error::codes::FLOOR_NO_LOOP,
            ));
        }
        Ok(())
    }

    /// A line the user typed. While the tool asks, empty text (Enter) finishes the floor when
    /// it has enough points or picks, else ends the tool; other text answers the prompt (a
    /// point, a distance or a keyword).
    ///
    /// # Errors
    /// The errors of the command line.
    pub fn text(&mut self, env: &Env<'_>, run: Runner<'_>, text: &str) -> Result<()> {
        let text = text.trim();
        if !self.running() {
            if is_floor_word(text) {
                return self.begin(env, run, None);
            }
            let localized = BTreeMap::new();
            let result = self
                .line
                .drive(&target(env, &localized), LineStep::Submit(text), run);
            return self.follow(env, run, result);
        }
        let takes_point = self
            .line
            .active()
            .and_then(|s| s.prompt())
            .is_some_and(|p| p.accepts.iter().any(|a| matches!(a, Accept::Point { .. })));
        if text.is_empty() && takes_point {
            // Enter with half a shape placed keeps it: the prompt says what is missing.
            if self.shape().is_some_and(|s| s.2.is_some()) {
                return Ok(());
            }
            let (sketch, points) = self.progress();
            return match (sketch, points.len()) {
                (true, n) if n >= 3 => self.answer(env, run, PromptInput::Keyword("close".into())),
                (false, n) if n >= 1 => self.answer(env, run, PromptInput::Keyword("done".into())),
                _ => {
                    self.stop();
                    Ok(())
                }
            };
        }
        self.drive(env, run, LineStep::Submit(text))
    }

    /// Steps back one answer of the active command.
    ///
    /// # Errors
    /// The errors of the command line.
    pub fn back(&mut self, env: &Env<'_>, run: Runner<'_>) -> Result<()> {
        if !self.running() {
            return Ok(());
        }
        self.band_off = false;
        // Nothing given for the next element: take back the last one. The host undoes its
        // transaction ([`Self::take_undo`]).
        if self.made > 0 && self.answers().len() <= self.replayed {
            self.made -= 1;
            self.undo_wanted = true;
            return Ok(());
        }
        let localized = BTreeMap::new();
        let result = self
            .line
            .drive(&target(env, &localized), LineStep::Back, run);
        let left = self.answers().len();
        self.retyped = self.retyped.map(|n| n.min(left));
        self.follow(env, run, result)
    }

    /// Escape, one level at a time. With points or picks in progress the first one cancels the
    /// segment that follows the pointer and keeps them; the second drops them (floors already
    /// made stay) and asks again; with nothing in progress it ends the tool.
    ///
    /// # Errors
    /// The errors of the command line.
    pub fn escape(&mut self, env: &Env<'_>, run: Runner<'_>) -> Result<()> {
        if self.progress().1.is_empty() {
            self.stop();
            return Ok(());
        }
        if !self.band_off {
            self.band_off = true;
            return Ok(());
        }
        self.restart(env, run, true)
    }

    /// Drops what was begun and not placed, and asks again with the values given, and with the
    /// shape when `keep_shape`.
    ///
    /// # Errors
    /// The errors of the command line.
    pub(crate) fn restart(
        &mut self,
        env: &Env<'_>,
        run: Runner<'_>,
        keep_shape: bool,
    ) -> Result<()> {
        self.band_off = false;
        self.remember_mode();
        let mut answers = self.answers();
        self.drop_retyped(&mut answers);
        let mut keep = kept(&answers);
        keep.retain(|a| keep_shape || !is_shape_word(a));
        self.line.cancel();
        self.next(env, run)?;
        self.give_again(env, run, keep);
        Ok(())
    }

    /// Ends the tool. A floor already made stays.
    pub fn stop(&mut self) {
        self.line.cancel();
        self.state = None;
        self.band_off = false;
        self.made = 0;
    }
}

/// The answers that hold for the next element: the shape and the values given for it.
pub(crate) fn kept(answers: &[PromptInput]) -> Vec<PromptInput> {
    let mut out = Vec::new();
    let mut answers = answers.iter();
    while let Some(answer) = answers.next() {
        let PromptInput::Keyword(word) = answer else {
            continue;
        };
        if outline::is_shape(word) {
            out.push(answer.clone());
        } else if matches!(
            word.as_str(),
            "sides" | "thickness" | "offset" | "slope" | "overhang" | "base" | "top"
        ) && let Some(value) = answers.next()
        {
            out.extend([answer.clone(), value.clone()]);
        }
    }
    out
}

pub(crate) fn is_shape_word(answer: &PromptInput) -> bool {
    matches!(answer, PromptInput::Keyword(k) if outline::is_shape(k))
}

/// Gives `answers` to the prompts of the command that just started.
pub(crate) fn give(
    line: &mut CommandLine,
    env: &Env<'_>,
    run: Runner<'_>,
    answers: Vec<PromptInput>,
) {
    for input in answers {
        if line.active().is_none() {
            return;
        }
        let localized = BTreeMap::new();
        // An answer the new prompts do not take is left out.
        let _ = line.drive(&target(env, &localized), LineStep::Answer(input), run);
    }
}

/// The value box of the second point of a rectangle, polygon or circle: the wall tool's, for the
/// shapes of the floor, ceiling, roof, shaft, opening and separation tools.
#[derive(Debug, Default)]
pub(crate) struct OutlineBox {
    typed: Option<Typed>,
    units: Option<(UnitSettings, char)>,
    /// Where the pointer is, which gives a typed size its direction.
    pointer: Option<[f64; 2]>,
    /// The shape whose second point is asked for, and its first point.
    shape: Option<(&'static str, [f64; 2])>,
}

impl OutlineBox {
    /// Takes the project's units; called once a frame.
    pub(crate) fn frame(&mut self, units: UnitSettings, separator: char) {
        self.units = Some((units, separator));
        if let Some(typed) = &mut self.typed {
            typed.fresh = false;
        }
    }

    /// Follows the running line; what was typed goes with the shape it was for.
    pub(crate) fn follow(&mut self, line: Option<&CommandLine>, pointer: Option<[f64; 2]>) {
        let shape = line.and_then(CommandLine::active).and_then(|session| {
            let (word, _, first) = outline::given(session.answers().iter().map(|a| &a.input))?;
            session
                .prompt()
                .filter(|p| p.accepts.iter().any(|a| matches!(a, Accept::Point { .. })))?;
            let word = ["rectangle", "polygon", "circle"]
                .into_iter()
                .find(|w| *w == word)?;
            Some((word, first?))
        });
        if shape != self.shape {
            self.typed = None;
            self.shape = shape;
        }
        self.pointer = pointer;
    }
}

impl ValueBox for OutlineBox {
    fn units(&self) -> Option<(UnitSettings, char)> {
        self.units
    }

    fn typed(&self) -> Option<&Typed> {
        self.typed.as_ref()
    }

    fn typed_mut(&mut self) -> &mut Option<Typed> {
        &mut self.typed
    }

    fn measures(&self) -> &'static [Measure] {
        match self.shape {
            None => &[],
            Some(("rectangle", _)) => &[Measure::Width, Measure::Depth],
            Some(_) => &[Measure::Radius],
        }
    }

    fn measured(&self, to: [f64; 2]) -> Vec<Option<f64>> {
        let Some((_, from)) = self.shape else {
            return Vec::new();
        };
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        self.measures()
            .iter()
            .map(|m| {
                Some(match m {
                    Measure::Width => dx.abs(),
                    Measure::Depth => dy.abs(),
                    _ => dx.hypot(dy),
                })
            })
            .collect()
    }

    fn typed_point(&self) -> Result<Option<[f64; 2]>> {
        let (Some(_), Some((word, from))) = (&self.typed, self.shape) else {
            return Ok(None);
        };
        if let Some(point) = self.typed_as_point() {
            return Ok(Some(point));
        }
        let toward = self.pointer.unwrap_or([from[0] + 1.0, from[1] + 1.0]);
        self.sized(from, toward, word == "rectangle").map(Some)
    }
}

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

const fn msg(of: Msg) -> &'static str {
    of.message_id
}

/// The shape buttons of the options strip for an outline: the word a click submits, the button's
/// name and what it does, as in the wall tool.
const SHAPES: [(&str, &str, &str); 4] = [
    (
        "line",
        msg(Msg {
            message_id: "ab-wall-shape-line",
        }),
        msg(Msg {
            message_id: "ab-tip-outline-line",
        }),
    ),
    (
        "rectangle",
        msg(Msg {
            message_id: "ab-wall-shape-rectangle",
        }),
        msg(Msg {
            message_id: "ab-tip-outline-rectangle",
        }),
    ),
    (
        "polygon",
        msg(Msg {
            message_id: "ab-wall-shape-polygon",
        }),
        msg(Msg {
            message_id: "ab-tip-outline-polygon",
        }),
    ),
    (
        "circle",
        msg(Msg {
            message_id: "ab-wall-shape-circle",
        }),
        msg(Msg {
            message_id: "ab-tip-outline-circle",
        }),
    ),
];

/// The overhang of a roof whose tool was given none, in meters.
const ROOF_OVERHANG: f64 = 0.5;

/// Puts the shape buttons first in the strip, the one in use pressed, in place of the shape
/// keywords of the prompt. The circle is left out where the edges cannot be arcs.
pub(crate) fn shape_buttons(controls: &mut PromptControls, chosen: Option<&str>, circle: bool) {
    controls.options.retain(|o| !outline::is_shape(&o.id));
    let buttons = SHAPES
        .into_iter()
        .filter(|(word, ..)| circle || *word != "circle")
        .map(|(word, label, tip)| OptionControl {
            id: word.to_owned(),
            label: label.to_owned(),
            shortcut: None,
            tooltip: Some(tip.to_owned()),
            selected: chosen == Some(word),
        });
    controls.options.splice(0..0, buttons.collect::<Vec<_>>());
}

/// Whether `text` names the floor command: its identifier or the word `floor` or `doseme`.
fn is_floor_word(text: &str) -> bool {
    [FLOOR_CREATE, "floor", "slab", "döşeme", "doseme"]
        .iter()
        .any(|w| text.eq_ignore_ascii_case(w) || text.to_lowercase() == *w)
}
