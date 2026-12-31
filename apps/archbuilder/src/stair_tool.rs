//! The stair tool: the prompts of `archbuilder.stair.create` (and, with the same machinery, those
//! of the railing and ramp commands) behind the viewport and the command line, without any
//! windowing. A click gives the start, a second click the direction of the
//! first run; the keywords change the shape, the turn, the width and the tread. The stair is
//! created in one step and the tool asks for the next one, until Escape or Enter. A refusal (no
//! level above the storey, too few risers) is kept as the pending error and the tool keeps
//! waiting.
//!
//! The same machinery runs the prompts of one-shot commands a button starts (floor slope, roof by
//! extrusion, selection sets): [`StairTool::begin_once`] starts them with given parameters, and
//! the tool ends once the command ran.

use std::collections::BTreeMap;

use arc_base::{Error, ObjectId, Result};
use arc_command::prompt::{Accept, Point, PromptInput};
use arc_command::{CommandLine, LineStep, Submitted, Target};
use archbuilder_commands::detail::DETAIL_COMPONENT;
use archbuilder_commands::measure::MEASURE;
use archbuilder_commands::outline;
use archbuilder_commands::roof_extrusion::PROFILE_PROMPT;
use archbuilder_commands::spaces::SEPARATION_CREATE;
use archbuilder_commands::stair::{STAIR_CREATE, previewed};

use crate::running::Change;
use archbuilder_model::spatial;
use archbuilder_model::stair::Stair;
use serde_json::{Map, Value};

use crate::floor_tool::{give, is_shape_word, kept};
use crate::wall_tool::{Env, Runner};

/// What the railing or ramp the tool would make looks like in plan, as the pointer is now: the
/// lines to draw, in project coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct Sketch {
    /// The lines of the preview; a line that is closed repeats its first point.
    pub lines: Vec<Vec<[f64; 2]>>,
}

/// The state of the stair tool of one tab.
#[derive(Debug, Default)]
pub struct StairTool {
    line: CommandLine,
    /// The command whose prompts the tool runs.
    command: &'static str,
    storey: Option<(ObjectId, f64)>,
    error: Option<Error>,
    /// The shape, turn, width and tread of the last stair made, which the next one starts with.
    last: Map<String, Value>,
    /// What the palette chose for the command: its parameters.
    chosen: Map<String, Value>,
    /// The parameters of a one-shot command; `None` for the repeating stair, railing and ramp.
    once: Option<Map<String, Value>>,
    /// A railing or ramp type the tool gives what it creates (create similar): the parameter
    /// name and the type's identifier.
    similar: Option<(&'static str, String)>,
    /// The first Escape hid the shape that follows the pointer; the next answer brings it back.
    band_off: bool,
    /// How many answers of the prompt in progress the tool gave again itself.
    replayed: usize,
    /// The separation outlines this run of the tool made and Undo has not taken back.
    made: usize,
    /// Whether Undo asked for the last one back.
    undo_wanted: bool,
}

/// The outline and the walking line of the ramp from the foot `start` to the end of the run `to`,
/// with the width and the landings a new ramp starts with.
fn ramp_sketch(start: [f64; 2], to: [f64; 2]) -> Option<Sketch> {
    let (dx, dy) = (to[0] - start[0], to[1] - start[1]);
    let length = dx.hypot(dy);
    if length < archbuilder_model::ramp::LENGTH_RANGE.0 {
        return None;
    }
    let ramp = archbuilder_model::ramp::Ramp {
        start,
        direction: dy.atan2(dx),
        width: archbuilder_model::ramp::DEFAULT_WIDTH,
        length,
        landing_start: 0.0,
        landing_end: 0.0,
        thickness: archbuilder_model::ramp::DEFAULT_THICKNESS,
        form: archbuilder_model::ramp::Form::Slab,
        rise: None,
        top_level: None,
        ramp_type: None,
        slope: None,
        runs: Vec::new(),
        boundary: Vec::new(),
    };
    // Only the plan is drawn, so any height that makes a layout will do.
    let layout = archbuilder_model::ramp::Layout::new(&ramp, Some(1.0), 1.0).ok()?;
    let plan = layout.plan();
    let mut outline = plan.outline;
    outline.extend(outline.first().copied());
    Some(Sketch {
        lines: vec![outline, plan.walk],
    })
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

impl StairTool {
    /// An idle tool.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The command line, for the prompt it shows.
    #[must_use]
    pub fn line(&self) -> &CommandLine {
        &self.line
    }

    /// The storey and its level's elevation, while the tool runs.
    #[must_use]
    pub fn storey(&self) -> Option<(ObjectId, f64)> {
        self.storey
    }

    /// True while the tool asks for something.
    #[must_use]
    pub fn running(&self) -> bool {
        self.storey.is_some() && self.line.active().is_some()
    }

    /// The error a click left, taken once.
    pub fn take_error(&mut self) -> Option<Error> {
        self.error.take()
    }

    /// The stair the pointer at `at` would make as the direction point, once the start is given.
    #[must_use]
    pub fn preview(&self, env_snapshot: &arc_doc::Snapshot, at: [f64; 2]) -> Option<Stair> {
        let session = self.line.active()?;
        let pointer = PromptInput::Point(Point {
            x: at[0],
            y: at[1],
            z: None,
        });
        previewed(&session.preview(env_snapshot, Some(&pointer))?)
    }

    /// The points given so far.
    #[must_use]
    pub fn points(&self) -> Vec<[f64; 2]> {
        self.line.active().map_or_else(Vec::new, |session| {
            let points = session.answers().iter().filter_map(|a| match &a.input {
                PromptInput::Point(p) => Some([p.x, p.y]),
                _ => None,
            });
            points.collect()
        })
    }

    /// The preview of the railing or ramp the pointer at `at` would make as the next point: the
    /// path so far and the pointer for a railing or a measurement; the outline and the walking line
    /// of the ramp from its foot to the pointer; the run line and the boundary so far for a ramp by sketch.
    /// `None` for the stair, or before the first point.
    #[must_use]
    pub fn sketch(&self, snapshot: &arc_doc::Snapshot, at: [f64; 2]) -> Option<Sketch> {
        let session = self.line.active()?;
        let points = self.points();
        let sketching = session
            .answers()
            .iter()
            .any(|a| matches!(&a.input, PromptInput::Keyword(k) if k == "sketch"));
        match self.command {
            DETAIL_COMPONENT => self.shapes(snapshot, points, at),
            archbuilder_commands::detail_set::DETAIL_INSERT => self.items(at),
            c if !points.is_empty()
                && ([
                    archbuilder_commands::circulation::RAILING_CREATE,
                    MEASURE,
                    archbuilder_commands::walk::VIEW_CREATE_WALK,
                    archbuilder_commands::numbering::RENUMBER_ALONG,
                    archbuilder_commands::landscape::ENCLOSE,
                    archbuilder_commands::hearth::POOL_CREATE,
                    archbuilder_commands::seating::SEATING_PLACE,
                    archbuilder_commands::run::DUCT_CREATE,
                    archbuilder_commands::run::PIPE_CREATE,
                    archbuilder_commands::run::TRAY_CREATE,
                    archbuilder_commands::run::CONDUIT_CREATE,
                ]
                .contains(&c)
                    || crate::interaction::DETAILS.contains(&c)) =>
            {
                let mut path = points;
                path.push(at);
                Some(Sketch { lines: vec![path] })
            }
            c if c == archbuilder_commands::circulation::RAMP_CREATE => match points.as_slice() {
                [] => None,
                [start] => ramp_sketch(*start, at),
                [start, end, boundary @ ..] if sketching => {
                    let mut ring: Vec<[f64; 2]> = boundary.to_vec();
                    ring.push(at);
                    ring.extend(ring.first().copied());
                    Some(Sketch {
                        lines: vec![vec![*start, *end], ring],
                    })
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// The detail components the pointer at `at` would place after `points`.
    fn shapes(
        &self,
        snapshot: &arc_doc::Snapshot,
        points: Vec<[f64; 2]>,
        at: [f64; 2],
    ) -> Option<Sketch> {
        use archbuilder_model::detail_part::{look, places};
        let preset = self.once.as_ref()?;
        let shape = look(snapshot, preset.get("shape")?.as_str()?)?;
        let number = |key: &str| preset.get(key).and_then(Value::as_f64);
        let size = number("size").unwrap_or(shape.size);
        let mut path = points;
        path.push(at);
        let places = places(&shape, &path, size, number("spacing"));
        let lines = shape.at(size);
        let mut out = Vec::new();
        // A long repeat shows its first places only.
        for (at, angle) in places.into_iter().take(100) {
            let (sin, cos) = angle.sin_cos();
            out.extend(lines.iter().map(|p| {
                let place =
                    |[x, y]: &[f64; 2]| [at[0] + x * cos - y * sin, at[1] + x * sin + y * cos];
                p.points.iter().map(place).collect::<Vec<_>>()
            }));
        }
        Some(Sketch { lines: out })
    }

    /// The items of the kept detail with their origin at the pointer.
    fn items(&self, at: [f64; 2]) -> Option<Sketch> {
        let items = self.once.as_ref()?.get("items")?.clone();
        let items: Vec<archbuilder_model::detail_set::Item> = serde_json::from_value(items).ok()?;
        let mut lines = archbuilder_model::detail_set::outlines(&items);
        for p in lines.iter_mut().flatten() {
            *p = [p[0] + at[0], p[1] + at[1]];
        }
        Some(Sketch { lines })
    }

    /// Whether the tool makes one thing and ends, so that what it made is selected.
    #[must_use]
    pub fn selects(&self) -> bool {
        self.once.is_some() && self.command != DETAIL_COMPONENT
    }

    /// The command the tool runs, while it runs.
    #[must_use]
    pub fn command(&self) -> &'static str {
        if self.command.is_empty() {
            STAIR_CREATE
        } else {
            self.command
        }
    }

    /// Starts the tool for `command` (the stair, railing or ramp command) on the storey of the
    /// selection (else the lowest).
    ///
    /// # Errors
    /// `ab.cmd.no_building` without a storey; the errors of the command line.
    pub fn begin(&mut self, env: &Env<'_>, run: Runner<'_>, command: &'static str) -> Result<()> {
        self.similar = None;
        self.begin_with(env, run, command, None)
    }

    /// Starts the railing or ramp tool with the type `type_id` as the preset `key`
    /// (`railing_type` or `ramp_type`): create similar.
    ///
    /// # Errors
    /// As [`Self::begin`].
    pub fn begin_similar(
        &mut self,
        env: &Env<'_>,
        run: Runner<'_>,
        command: &'static str,
        key: &'static str,
        type_id: ObjectId,
    ) -> Result<()> {
        self.similar = Some((key, type_id.to_string()));
        // Values of an earlier run would win over the element to be alike.
        self.chosen.clear();
        self.begin_with(env, run, command, None)
    }

    /// Starts the prompts of `command` once, with the parameters `preset`; the tool ends when the
    /// command ran.
    ///
    /// # Errors
    /// `ab.cmd.no_building` without a storey; the errors of the command line.
    pub fn begin_once(
        &mut self,
        env: &Env<'_>,
        run: Runner<'_>,
        command: &'static str,
        preset: Map<String, Value>,
    ) -> Result<()> {
        self.similar = None;
        self.chosen.clear();
        self.begin_with(env, run, command, Some(preset))
    }

    fn begin_with(
        &mut self,
        env: &Env<'_>,
        run: Runner<'_>,
        command: &'static str,
        once: Option<Map<String, Value>>,
    ) -> Result<()> {
        if self.command != command {
            self.chosen.clear();
        }
        self.command = command;
        self.once = once;
        self.made = 0;
        self.line.cancel();
        let storey = env
            .storey()
            .ok_or_else(|| Error::new(archbuilder_commands::error::codes::NO_BUILDING))?;
        self.line.set_last_point(None)?;
        self.storey = Some(storey);
        self.next(env, run)
    }

    fn next(&mut self, env: &Env<'_>, run: Runner<'_>) -> Result<()> {
        self.replayed = 0;
        let Some((storey, _)) = self.storey else {
            return Ok(());
        };
        let preset = if let Some(once) = &self.once {
            let mut preset = once.clone();
            // A component takes the storey the palette shows.
            if self.command == archbuilder_commands::family_project::COMPONENT_PLACE {
                preset.insert("storey".into(), Value::from(storey.to_string()));
            }
            preset.extend(self.chosen.clone());
            preset
        } else {
            let mut preset = if self.command == STAIR_CREATE {
                self.last.clone()
            } else {
                Map::new()
            };
            // The detail commands draw in the view shown and those of `NO_STOREY` belong to none: they
            // take no storey, and a parameter a command does not know is refused.
            if self.command != MEASURE
                && !crate::interaction::DETAILS.contains(&self.command)
                && !crate::interaction::NO_STOREY.contains(&self.command)
            {
                preset.insert("storey".into(), Value::from(storey.to_string()));
            }
            if let Some((key, id)) = &self.similar {
                preset.insert((*key).into(), Value::from(id.clone()));
            }
            preset.extend(self.chosen.clone());
            preset
        };
        let localized = BTreeMap::new();
        let step = LineStep::Start {
            command: self.command,
            preset,
        };
        let result = self.line.drive(&target(env, &localized), step, run);
        if result.is_err() {
            self.stop();
        }
        result.map(|_| ())
    }

    /// Takes a step of the line: a stair made asks for the next one; a refusal is kept as the
    /// pending error and the tool starts again.
    fn step(&mut self, env: &Env<'_>, run: Runner<'_>, step: LineStep<'_>) -> Result<()> {
        self.band_off = false;
        let before = self.answers();
        let localized = BTreeMap::new();
        match self.line.drive(&target(env, &localized), step, run) {
            Err(error) => {
                self.error = Some(error);
                self.next(env, run)
            }
            Ok(Submitted::Rejected { error, .. }) => {
                self.error = Some(error);
                Ok(())
            }
            // Detail components are placed one after the other until Escape.
            Ok(Submitted::Ran(_)) if self.command == DETAIL_COMPONENT => self.next(env, run),
            Ok(Submitted::Ran(_)) if self.once.is_some() => {
                self.stop();
                Ok(())
            }
            Ok(Submitted::Ran(outcome)) => {
                self.remember(env, &outcome.value);
                self.next(env, run)?;
                // A separation shape stays for the next one.
                if self.command == SEPARATION_CREATE {
                    self.made += 1;
                    self.give_again(env, run, kept(&before));
                }
                Ok(())
            }
            Ok(Submitted::Cancelled | Submitted::Idle) => {
                self.stop();
                Ok(())
            }
            Ok(_) => Ok(()),
        }
    }

    /// Remembers the options of the stair the command made.
    fn remember(&mut self, env: &Env<'_>, value: &Value) {
        let snapshot = env.document.snapshot();
        let Some(object) = value
            .get("stair")
            .and_then(Value::as_str)
            .and_then(|s| s.parse().ok())
            .and_then(|id| archbuilder_model::spatial::get(&snapshot, id))
        else {
            return;
        };
        let Some(stair) = Stair::from_values(&object.values) else {
            return;
        };
        self.last = Map::new();
        self.last
            .insert("shape".into(), Value::from(stair.shape.name()));
        self.last
            .insert("turn".into(), Value::from(stair.turn.name()));
        self.last.insert("width".into(), Value::from(stair.width));
        self.last.insert("tread".into(), Value::from(stair.tread));
        if stair.shape == archbuilder_model::stair::Shape::Spiral {
            self.last.insert("radius".into(), Value::from(stair.radius));
        }
    }

    /// A click at `at` (project coordinates, on the storey's level plane).
    ///
    /// # Errors
    /// The errors of the command line.
    pub fn click(&mut self, env: &Env<'_>, run: Runner<'_>, at: [f64; 2]) -> Result<()> {
        let takes_point = self
            .line
            .active()
            .and_then(|s| s.prompt())
            .is_some_and(|p| {
                // A profile point is typed in its vertical plane; a click in plan is no answer.
                !p.key.starts_with(PROFILE_PROMPT)
                    && p.accepts.iter().any(|a| matches!(a, Accept::Point { .. }))
            });
        if !takes_point {
            return Ok(());
        }
        let point = PromptInput::Point(Point {
            x: at[0],
            y: at[1],
            z: None,
        });
        self.step(env, run, LineStep::Answer(point))
    }

    /// A line the user typed: empty text (Enter) at the start ends the tool and elsewhere takes
    /// the prompt's default; other text answers the prompt (a point, a keyword, a length).
    ///
    /// # Errors
    /// The errors of the command line.
    pub fn text(&mut self, env: &Env<'_>, run: Runner<'_>, text: &str) -> Result<()> {
        let text = text.trim();
        let defaulted = self
            .line
            .active()
            .and_then(|s| s.prompt())
            .is_some_and(|p| p.default.is_some());
        if text.is_empty() && !defaulted {
            // Enter with half a shape placed keeps it: the prompt says what is missing.
            if outline::given(self.answers().iter()).is_some_and(|s| s.2.is_some()) {
                return Ok(());
            }
            self.stop();
            return Ok(());
        }
        self.step(env, run, LineStep::Submit(text))
    }

    /// Takes back the last answer (Undo point).
    ///
    /// # Errors
    /// The errors of the command line.
    pub fn back(&mut self, env: &Env<'_>, run: Runner<'_>) -> Result<()> {
        // Nothing given for the next separation outline: take back the last one.
        if self.made > 0 && self.answers().len() <= self.replayed {
            self.made -= 1;
            self.undo_wanted = true;
            return Ok(());
        }
        self.step(env, run, LineStep::Back)
    }

    /// How many answers of the prompt in progress the tool gave again itself.
    #[must_use]
    pub fn replayed(&self) -> usize {
        self.replayed
    }

    /// The separation outlines Undo can still take back one by one while the tool runs.
    #[must_use]
    pub fn made(&self) -> usize {
        self.made
    }

    /// Whether one was taken back since the last call; taken once.
    pub fn take_undo(&mut self) -> bool {
        std::mem::take(&mut self.undo_wanted)
    }

    fn give_again(&mut self, env: &Env<'_>, run: Runner<'_>, answers: Vec<PromptInput>) {
        give(&mut self.line, env, run, answers);
        self.replayed = self.answers().len();
    }

    /// The inputs answered so far in the prompt in progress.
    fn answers(&self) -> Vec<PromptInput> {
        self.line
            .active()
            .map(|s| s.answers().iter().map(|a| a.input.clone()).collect())
            .unwrap_or_default()
    }

    /// Whether Escape hid the shape that follows the pointer.
    #[must_use]
    pub fn band_off(&self) -> bool {
        self.band_off
    }

    /// Escape in the separation tool, the step back of the floor tool: the first one with a shape
    /// begun hides it, the next drops the points and asks again, and with no point it ends the tool.
    ///
    /// # Errors
    /// The errors of the command line.
    pub fn escape(&mut self, env: &Env<'_>, run: Runner<'_>) -> Result<()> {
        let answers = self.answers();
        if !answers.iter().any(|a| matches!(a, PromptInput::Point(_))) {
            self.stop();
            return Ok(());
        }
        // A chain of lines draws nothing that follows the pointer.
        if !self.band_off && outline::given(answers.iter()).is_some() {
            self.band_off = true;
            return Ok(());
        }
        self.restart(env, run, true)
    }

    /// Drops what was begun and not placed and asks again, with the shape when `keep_shape`.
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
        let mut keep = kept(&self.answers());
        keep.retain(|a| keep_shape || !is_shape_word(a));
        self.line.cancel();
        self.next(env, run)?;
        self.give_again(env, run, keep);
        Ok(())
    }

    /// What the palette shows of the running command: its storey and chosen parameters.
    #[must_use]
    pub fn values(&self) -> Option<crate::running::Tool> {
        let (storey, _) = self.storey?;
        // What the next element is made with, not only what was chosen in this run.
        let mut chosen = match &self.once {
            Some(once) => once.clone(),
            None if self.command == STAIR_CREATE => self.last.clone(),
            None => Map::new(),
        };
        if let Some((key, id)) = &self.similar {
            chosen.insert((*key).into(), Value::from(id.clone()));
        }
        chosen.extend(self.chosen.clone());
        Some(crate::running::Tool {
            command: self.command,
            storey,
            chosen,
        })
    }

    /// Changes the storey or a parameter of the next element, keeping the points already given.
    ///
    /// # Errors
    /// The errors of the command line.
    pub fn adjust(&mut self, env: &Env<'_>, run: Runner<'_>, changes: &[Change]) -> Result<()> {
        if self.storey.is_none() || changes.is_empty() {
            return Ok(());
        }
        let points: Vec<PromptInput> = self
            .line
            .active()
            .into_iter()
            .flat_map(|s| s.answers().iter())
            .filter(|a| matches!(a.input, PromptInput::Point(_)))
            .map(|a| a.input.clone())
            .collect();
        for change in changes {
            match change {
                Change::Storey(id) => {
                    let snapshot = env.document.snapshot();
                    if let Some(storey) = spatial::get(&snapshot, *id) {
                        let elevation = spatial::storey_elevation(&snapshot, &storey);
                        self.storey = Some((*id, elevation));
                    }
                }
                Change::Param(name, value) => {
                    self.chosen.insert((*name).to_owned(), value.clone());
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
            self.step(env, run, LineStep::Answer(point))?;
        }
        Ok(())
    }

    /// Ends the tool. Stairs already made stay.
    pub fn stop(&mut self) {
        self.band_off = false;
        self.made = 0;
        self.line.cancel();
        self.storey = None;
    }
}
