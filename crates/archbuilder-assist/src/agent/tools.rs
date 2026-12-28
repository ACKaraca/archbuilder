//! The tools of the model. They answer with JSON, or with a sentence that says what was wrong.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::{Cancel, ObjectId};
use arc_command::{Invocation, Registry, Session};
use arc_doc::{Severity, Snapshot};
use archbuilder_model::insert::Insert;
use archbuilder_model::room::Room;
use archbuilder_model::wall::Wall;
use archbuilder_model::{health, spatial, types, validate};
use schemars::{JsonSchema, Schema, schema_for};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use super::design::{self, Design};
use super::edit;
use super::history::History;
use super::offline::differences;
use super::policy::{Known, allowed, invented};
use super::query::{self, Find};
use super::texts;
use super::work::{Reach, Workspace};
use crate::complete::{self, Part};
use crate::provider::Tool;
use crate::{Brief, Rules};

/// The most a tool answers, in bytes.
pub const MAX_ANSWER: usize = 20_000;
/// The name the selection of the application has in `$found`.
const SELECTION: &str = "selection";

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Nothing {}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UndoApplied {
    /// How many applied proposals, counted from the last one; 1 when left out.
    steps: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Details {
    /// The identifier of the object.
    object: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListCommands {
    /// Words that the identifier or the description contains, for example `door` or `sheet`. All
    /// commands when absent.
    #[serde(default)]
    search: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DescribeCommand {
    /// The identifier of the command.
    command: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RunCommand {
    /// The identifier of the command.
    command: String,
    /// Its parameters. `{"$found": "f1"}` stands for the list of identifiers of an earlier answer.
    #[serde(default)]
    params: serde_json::Map<String, Value>,
    /// The objects for a command that works on the selection, such as
    /// `archbuilder.object.delete`: a list of identifiers or `{"$found": "f1"}`. The selection of
    /// the application when absent.
    #[serde(default)]
    selection: Option<Value>,
}

/// A place on an object.
#[derive(Debug, Clone, Copy, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Place {
    /// The start of a wall.
    Start,
    /// The middle of a wall, a door, a window, a room or a component.
    #[default]
    Middle,
    /// The end of a wall.
    End,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Locate {
    /// The object to start from.
    #[serde(default)]
    object: Option<String>,
    /// Where on the object.
    #[serde(default)]
    at: Place,
    /// A known point `[x, y]` in meters to start from instead of an object; `[0, 0]` always is one.
    #[serde(default)]
    point: Option<[f64; 2]>,
    /// Meters to go in the direction of the wall, from its start to its end; east from a point.
    #[serde(default)]
    along: f64,
    /// Meters to go to the left of that direction, which is the exterior side of a wall; north from
    /// a point.
    #[serde(default)]
    left: f64,
    /// Meters to go east (+x) after that.
    #[serde(default)]
    east: f64,
    /// Meters to go north (+y) after that.
    #[serde(default)]
    north: f64,
    /// The size to the east of a rectangle whose south-west corner is the point.
    #[serde(default)]
    width: Option<f64>,
    /// The size to the north of that rectangle.
    #[serde(default)]
    depth: Option<f64>,
}

/// Objects an answer is about.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Cited {
    /// What they are, in a few words.
    label: String,
    /// The name of an earlier answer, for example `f1`.
    #[serde(default)]
    found: Option<String>,
    /// Identifiers of single objects.
    #[serde(default)]
    objects: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Finish {
    /// The answer to the person: what was found or what the proposal changes.
    summary: String,
    /// What was assumed because the request left it open.
    #[serde(default)]
    assumptions: Vec<String>,
    /// The objects the answer is about; the person can select them.
    #[serde(default)]
    citations: Vec<Cited>,
}

/// Objects the answer is about.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Citation {
    /// What they are.
    pub label: String,
    /// The objects.
    pub objects: Vec<ObjectId>,
}

/// The end of a run as the model declared it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Finished {
    /// The answer.
    pub summary: String,
    /// The assumptions.
    pub assumptions: Vec<String>,
    /// The objects it is about.
    pub citations: Vec<Citation>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CompleteProject {
    /// The parts to add.
    parts: Vec<Part>,
    /// The building; every building when absent.
    #[serde(default)]
    building: Option<String>,
    /// The size of the site along x and y in meters, when the request gives it.
    #[serde(default)]
    site: Option<[f64; 2]>,
    /// The rule set: `default` or `tr`.
    #[serde(default)]
    rules: Option<String>,
}

pub(super) fn tool<T: JsonSchema>(name: &str, description: &str) -> Tool {
    let schema: Schema = schema_for!(T);
    let mut schema = schema.to_value();
    if let Some(map) = schema.as_object_mut() {
        map.remove("$schema");
        map.remove("title");
        map.entry("properties").or_insert_with(|| json!({}));
    }
    Tool {
        name: name.to_owned(),
        description: description.to_owned(),
        schema,
    }
}

/// The tools, always the same and in the same order.
#[must_use]
pub fn all() -> Vec<Tool> {
    let mut tools = vec![
        tool::<Nothing>(
            "model_overview",
            "The project at a glance: buildings and storeys with their levels, element counts by \
             kind and storey, views, sheets, schedules, selection sets and project parameters.",
        ),
        tool::<Find>(
            "find_objects",
            "Finds objects by kind, storey and conditions. Answers with the count and the sums of \
             lengths, areas and volumes over all matches, optionally for each value of a field, and \
             lists the objects. `found` names the matches for later calls. Lengths are in meters, \
             areas in square meters, volumes in cubic meters.",
        ),
        tool::<Details>(
            "object_details",
            "Everything stored about one object: its fields, quantities and parameters, its type, \
             what it stands in and what it holds, and the rooms of a door or window.",
        ),
        tool::<Locate>(
            "locate",
            "Gives a point on or beside an object or a known point, and the four corners of a \
             rectangle there when width and depth are given.",
        ),
        tool::<ListCommands>(
            "list_commands",
            "Lists the commands that change or read the model.",
        ),
        tool::<DescribeCommand>(
            "describe_command",
            "What a command does and the JSON schema of its parameters.",
        ),
        tool::<RunCommand>(
            "run_command",
            "Runs a command on the working copy. A command that changes something becomes an item \
             of the proposal. Answers with the result and the objects created, changed and deleted.",
        ),
        tool::<Brief>(
            "design_building",
            "Designs a whole building from a brief and makes it in the working copy: storeys, \
             walls, doors, windows, rooms, floors, stairs, elevators, roof, dimensions, views, \
             sheets and schedules. Every field may be left out; fill in what the request says, \
             nothing else. Another `seed` gives another plan. A second call replaces everything \
             done in this run before. When the request names the rooms of an office, school, \
             clinic, public building, hotel, student residence or of one house, list them in \
             `rooms`; when it gives the whole list, set `only_these_rooms`. In a house a bathroom \
             or dressing room beside a bedroom has the name of that bedroom in `of`, and `side` is \
             the side of the site a room looks to; `street` is the side the street is at. The plot in `site` is a limit: what is \
             left open is chosen so that it fits, and what cannot fit is refused with changes to \
             the brief that do fit; call again with one of them and tell the user. Answers with \
             the completed brief, the figures, the rooms with their areas and the findings of the rule set.",
        ),
        tool::<CompleteProject>(
            "complete_project",
            "Adds what a standing building still needs for a complete project: `site` (plot, \
             terrain, access, parking, planting), `structure` (columns, beams, foundations), \
             `services` (water, waste water, heating or air, electricity) and `drawings` (views, \
             dimensions, tags, schedules, sheets). It works for any building, also one that was \
             drawn by hand, and keeps what is there. `design_building` adds these parts by itself.",
        ),
        tool::<Nothing>(
            "take_back",
            "Undoes what the last tool changed in the working copy and removes it from the proposal.",
        ),
        tool::<UndoApplied>(
            "undo_applied",
            "Takes back the last proposal of this conversation that the person already applied, as \
             the Undo of the application does. For \"undo it, it was better before\" about a \
             change that is in the model; `steps` takes back several. The changes of an open \
             proposal are dropped as well: when only those should go, use `take_back`. Refused \
             when the person changed the model since, with what would be lost. The answer has the \
             model as it is then: go on from that, not from what earlier answers said.",
        ),
        tool::<Nothing>(
            "check",
            "The problems of the model as it is with your changes, grouped by cause: walls, rooms, \
             floors, stairs, openings, types, annotations and broken references. Tells which ones \
             are new since your changes and which ones they solved.",
        ),
        tool::<Finish>("finish", "Ends the work with the answer to the person."),
    ];
    // After `complete_project`: the tools that make a building, then those that change it.
    let at = tools
        .iter()
        .position(|t| t.name == "take_back")
        .unwrap_or(0);
    tools.splice(at..at, edit::tools());
    tools
}

/// The tools with what they work on.
pub struct Toolbox<'a> {
    /// The commands.
    pub registry: &'a Registry,
    /// The session of the assistant: it can only read and edit.
    pub session: Session,
    /// The copy.
    pub workspace: Workspace,
    /// What may be changed.
    pub reach: Reach,
    /// The selection of the application.
    pub selection: Vec<ObjectId>,
    /// Stops a command.
    pub cancel: Cancel,
    /// The coordinates the model may use.
    pub known: Known,
    /// The matches of earlier answers.
    pub found: BTreeMap<String, Vec<ObjectId>>,
    /// The language in which new objects are named.
    pub language: &'a str,
    /// The building of `design_building`.
    pub design: Option<Design>,
    /// Each tool that changed something.
    pub(super) steps: Vec<Step>,
    /// Set by `finish`.
    pub finished: Option<Finished>,
    /// Whether the running tool may move the walls between dwellings.
    pub(super) across_dwellings: bool,
    /// The rooms the running tool may not make smaller.
    pub(super) keep: Vec<ObjectId>,
    /// The applied proposals of the conversation.
    pub(super) applied: History,
    /// How many of them this run took back.
    pub(super) undone: usize,
}

use super::Answer;

/// A tool that changed something.
pub(super) struct Step {
    /// The calls there were before it.
    pub(super) before: usize,
    pub(super) tool: String,
    /// What it said it did.
    pub(super) done: Vec<String>,
}

/// Whether a tool changes the model when it is not refused.
pub(super) fn edits(name: &str) -> bool {
    super::edit::tools().iter().any(|t| t.name == name) && name != "storey_plan"
}

pub(super) fn read<T: DeserializeOwned>(input: &Value) -> Result<T, String> {
    serde_json::from_value(input.clone()).map_err(|e| format!("the input does not fit: {e}"))
}

pub(super) fn object_id(text: &str) -> Result<ObjectId, String> {
    text.trim()
        .parse()
        .map_err(|_| format!("{text} is not an identifier"))
}

impl Toolbox<'_> {
    /// Runs a tool.
    ///
    /// # Errors
    /// A sentence for the model.
    pub fn call(&mut self, name: &str, input: &Value) -> Answer {
        let before = self.workspace.calls.len();
        let answer = self.answer(name, input)?;
        // What one tool did is taken back as one.
        if name != "take_back" && name != "design_building" && self.workspace.calls.len() > before {
            let said = &answer["done"];
            let one = said.as_str().map(str::to_owned);
            let many = said.as_array().into_iter().flatten();
            let many = many.filter_map(|t| Some(t.as_str()?.to_owned()));
            self.steps.push(Step {
                before,
                tool: name.to_owned(),
                done: one.into_iter().chain(many).collect(),
            });
        }
        self.known.learn(&answer);
        Ok(answer)
    }

    fn answer(&mut self, name: &str, input: &Value) -> Answer {
        Ok(match name {
            "model_overview" => {
                read::<Nothing>(input)?;
                let mut overview = query::overview(&self.workspace.snapshot());
                overview["facts"] = self.facts();
                overview
            }
            "find_objects" => self.find(&read(input)?)?,
            "object_details" => {
                let id = object_id(&read::<Details>(input)?.object)?;
                query::details(&self.workspace.snapshot(), id)
                    .ok_or_else(|| "there is no such object".to_owned())?
            }
            "locate" => self.locate(&read(input)?)?,
            "list_commands" => self.list(read::<ListCommands>(input)?.search.as_deref()),
            "describe_command" => self.describe(&read::<DescribeCommand>(input)?.command)?,
            "run_command" => self.run(read(input)?)?,
            "design_building" => self.design(read(input)?)?,
            "complete_project" => self.complete(&read(input)?)?,
            "take_back" => {
                read::<Nothing>(input)?;
                self.take_back()?
            }
            "undo_applied" => self.undo_applied(read::<UndoApplied>(input)?.steps.unwrap_or(1))?,
            "check" => {
                read::<Nothing>(input)?;
                problems(self.workspace.base(), &self.workspace.snapshot())
            }
            "finish" => self.finish(read(input)?)?,
            other => self
                .edit_tool(other, input)
                .ok_or_else(|| format!("there is no tool {other}"))??,
        })
    }

    fn undo_applied(&mut self, steps: usize) -> Answer {
        let mut left = self.applied.clone();
        let (gone, before) = left.back(steps)?;
        self.workspace
            .go_to(&before)
            .map_err(|e| texts::explain(&e))?;
        self.applied = left;
        self.undone += steps;
        // They name objects that may not be there any more.
        self.found.clear();
        self.steps.clear();
        self.design = None;
        Ok(json!({
            "taken_back": gone,
            "applied_proposals_left": self.applied.len(),
            "facts": self.facts(),
            "model_now": query::overview(&before),
        }))
    }

    fn take_back(&mut self) -> Answer {
        let Some(Step {
            before: count,
            tool,
            ..
        }) = self.steps.pop()
        else {
            if self.design.take().is_none() {
                return Err("there is no change to take back".to_owned());
            }
            self.workspace.restart().map_err(|e| texts::explain(&e))?;
            return Ok(json!({ "taken_back": "design_building" }));
        };
        let of = match self.workspace.calls.get(count..) {
            Some([first, ..]) if first.initial => {
                return Err("there is no change to take back".to_owned());
            }
            Some([first, rest @ ..]) if tool == "run_command" || rest.is_empty() => {
                first.command.clone()
            }
            _ => tool,
        };
        self.back_to(count)?;
        Ok(json!({ "taken_back": of }))
    }

    pub(super) fn matches(&self, name: &str) -> Result<Vec<ObjectId>, String> {
        if name == SELECTION {
            return Ok(self.selection.clone());
        }
        self.found.get(name).cloned().ok_or_else(|| {
            format!(
                "there is no earlier answer {name}; there are {}",
                self.found
                    .keys()
                    .map(String::as_str)
                    .chain([SELECTION])
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
    }

    fn find(&mut self, search: &Find) -> Answer {
        let within = search
            .within
            .as_deref()
            .map(|name| self.matches(name))
            .transpose()?;
        let (mut answer, ids) = query::find(&self.workspace.snapshot(), search, within.as_deref())?;
        let name = format!("f{}", self.found.len() + 1);
        answer["found"] = json!(name);
        self.found.insert(name, ids);
        Ok(answer)
    }

    fn list(&self, search: Option<&str>) -> Value {
        let words: Vec<String> = search
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        let mut commands: Vec<(bool, Value)> = self
            .registry
            .iter()
            .filter(|spec| allowed(spec))
            .filter_map(|spec| {
                let description = texts::text(spec.description());
                let hay = format!("{} {}", spec.id(), description).to_lowercase();
                let hit = words.iter().all(|w| hay.contains(w));
                // Without a search the short label keeps the whole list in one answer.
                hit.then(|| {
                    let text = if words.is_empty() {
                        texts::text(spec.label())
                    } else {
                        description
                    };
                    let named = words.iter().all(|w| spec.id().contains(w.as_str()));
                    (!named, json!([spec.id(), text]))
                })
            })
            .collect();
        // What carries the words in its name comes before what only mentions them.
        commands.sort_by_key(|c| c.0);
        let commands: Vec<Value> = commands.into_iter().map(|c| c.1).collect();
        json!({ "commands": commands })
    }

    fn spec(&self, id: &str) -> Result<&arc_command::CommandSpec, String> {
        self.registry
            .get(id)
            .map(AsRef::as_ref)
            .filter(|spec| allowed(spec))
            .ok_or_else(|| format!("the command {id} is not available"))
    }

    fn describe(&self, id: &str) -> Answer {
        let spec = self.spec(id)?;
        Ok(json!({
            "command": spec.id(),
            "description": texts::text(spec.description()),
            "changes_the_model": spec.permissions().contains(&arc_command::Permission::Edit),
            "params": spec.params_schema(),
            "examples": spec.examples(),
        }))
    }

    /// The parameters with `$found` replaced by the identifiers it stands for.
    pub(super) fn expand(&self, value: Value) -> Result<Value, String> {
        Ok(match value {
            Value::Object(map) => {
                if let (1, Some(Value::String(name))) = (map.len(), map.get("$found")) {
                    let ids = self.matches(name)?;
                    return Ok(ids.iter().map(ToString::to_string).collect());
                }
                Value::Object(
                    map.into_iter()
                        .map(|(k, v)| Ok((k, self.expand(v)?)))
                        .collect::<Result<_, String>>()?,
                )
            }
            Value::Array(list) => Value::Array(
                list.into_iter()
                    .map(|v| self.expand(v))
                    .collect::<Result<_, String>>()?,
            ),
            other => other,
        })
    }

    fn run(&mut self, call: RunCommand) -> Answer {
        let params = self.expand(Value::Object(call.params))?;
        let spec = self.spec(&call.command)?;
        if let Some(coordinate) = invented(spec, &params, &self.known) {
            return Err(format!(
                "the coordinate {coordinate} comes neither from a tool nor from the request; use \
                 `locate` to get a point"
            ));
        }
        let selection = match call.selection {
            Some(objects) => serde_json::from_value(self.expand(objects)?)
                .map_err(|e| format!("the selection is not a list of identifiers: {e}"))?,
            None => self.selection.clone(),
        };
        let snapshot = self.workspace.snapshot();
        let invocation = Invocation {
            selection,
            cancel: self.cancel.clone(),
            initial: snapshot.revision() == 0 && snapshot.is_empty(),
            ..Invocation::new(spec.id(), params)
        };
        let (value, diagnostics, call) = self
            .workspace
            .run(self.registry, &self.session, &self.reach, invocation)
            .map_err(|e| texts::explain(&e))?;
        let mut answer = json!({ "result": value });
        let deletes = call.is_some_and(|c| !c.deleted.is_empty());
        let touched: Vec<ObjectId> = call
            .into_iter()
            .flat_map(|c| c.created.iter().chain(&c.changed))
            .map(|t| t.id)
            .collect();
        if let Some(call) = call {
            let brief = |list: &[super::work::Touched]| {
                json!({
                    "count": list.len(),
                    "objects": list.iter().take(40).collect::<Vec<_>>(),
                })
            };
            for (key, list) in [
                ("created", &call.created),
                ("changed", &call.changed),
                ("deleted", &call.deleted),
            ] {
                if !list.is_empty() {
                    answer[key] = brief(list);
                }
            }
        }
        if let Some((why, points)) = self.in_front_of_a_door(&snapshot, &touched) {
            self.workspace.take_back().map_err(|e| texts::explain(&e))?;
            self.known.learn(&json!(points));
            return Err(why);
        }
        if !diagnostics.is_empty() {
            answer["warnings"] = diagnostics
                .iter()
                .take(20)
                .map(|d| texts::explain(&d.error))
                .collect();
        }
        if deletes {
            let dropped = self.drop_orphans(&snapshot);
            if dropped > 0 {
                answer["tags_and_dimensions_without_an_element"] = json!(dropped);
            }
        }
        Ok(answer)
    }

    fn design(&mut self, brief: Brief) -> Answer {
        if self.reach.scope.is_some() {
            return Err("the request is limited to a part of the model".to_owned());
        }
        let one =
            brief.building_type == crate::BuildingType::House && brief.buildings.unwrap_or(1) == 1;
        if brief.building_type.residential() && !one && !brief.rooms.is_empty() {
            return Err(
                "`rooms` is for one house and for buildings with a room list, not for several \
                 dwellings: give `bedrooms` or `unit_mix`, design, and then change rooms with \
                 `split_room`, `resize_room` or `change_room`"
                    .to_owned(),
            );
        }
        let brief = Brief {
            language: brief.language.or_else(|| Some(self.language.to_owned())),
            ..brief
        };
        self.workspace.restart().map_err(|e| texts::explain(&e))?;
        // The commands name what the brief does not, in its language.
        self.language = match brief.language.as_deref() {
            Some(l) if l.starts_with("tr") => "tr",
            _ => "en",
        };
        self.session = super::work::session(self.language).map_err(|e| texts::explain(&e))?;
        self.design = None;
        self.steps.clear();
        let done = design::design(
            &mut self.workspace,
            self.registry,
            &self.session,
            &brief,
            true,
            &self.cancel,
            None,
        );
        match done {
            Ok(design) => {
                let answer = json!({
                    "facts": self.facts(),
                    "brief": design.brief,
                    "metrics": design.metrics,
                    "rooms": design.rooms,
                    "not_as_asked": differences(design.brief.turkish, &design),
                    "findings": design.findings,
                    "parts": design.parts,
                    "skipped": design.skipped.len(),
                    "commands": self.workspace.calls.len(),
                });
                self.design = Some(design);
                Ok(answer)
            }
            Err(error) => {
                self.workspace.restart().map_err(|e| texts::explain(&e))?;
                Err(texts::explain(&error))
            }
        }
    }

    fn complete(&mut self, ask: &CompleteProject) -> Answer {
        let explain = |e: arc_base::Error| texts::explain(&e);
        let snapshot = self.workspace.snapshot();
        let buildings: Vec<ObjectId> = match &ask.building {
            Some(id) => vec![object_id(id)?],
            None => spatial::buildings(&snapshot).iter().map(|b| b.id).collect(),
        };
        let rules = Rules::named(ask.rules.as_deref().unwrap_or("default")).map_err(explain)?;
        let finish = complete::Finish {
            parts: &ask.parts,
            rules: &rules,
            turkish: self.language.starts_with("tr"),
            site: ask.site,
            street: None,
            buildings: Some(&buildings),
        };
        let before = self.workspace.calls.len();
        let report = design::finish(
            &mut self.workspace,
            self.registry,
            &self.session,
            &self.reach,
            finish,
            &self.cancel,
        );
        match report {
            Ok(report) => Ok(json!({
                "parts": report.parts,
                "skipped": report.skipped,
                "commands": self.workspace.calls.len() - before,
            })),
            Err(error) => {
                while self.workspace.calls.len() > before {
                    self.workspace.take_back().map_err(explain)?;
                }
                Err(explain(error))
            }
        }
    }

    /// Brings a drawing set up to date after an edit that changed what it shows: how large the
    /// building is, its storeys, or what the schedules list.
    pub(super) fn redraw(&mut self, base: &Snapshot, answer: &mut Map<String, Value>) {
        let drawn = !spatial::objects(base, types::SHEET_VIEWPORT).is_empty();
        if !drawn
            || complete::drawings::shape(base)
                == complete::drawings::shape(&self.workspace.snapshot())
        {
            return;
        }
        let ask = CompleteProject {
            building: None,
            parts: vec![Part::Drawings],
            rules: None,
            site: None,
        };
        let said = match self.complete(&ask) {
            Ok(_) => "brought up to date: plans, sheets, numbering and schedules".to_owned(),
            Err(error) => {
                format!("not brought up to date ({error}); try `complete_project` with `drawings`")
            }
        };
        answer.insert("drawings".into(), json!(said));
    }

    fn locate(&self, ask: &Locate) -> Answer {
        let snapshot = self.workspace.snapshot();
        let (base, direction) = match (&ask.object, ask.point) {
            (Some(id), None) => place(&snapshot, object_id(id)?, ask.at)?,
            (None, Some(point)) => {
                if let Some(value) = point.iter().find(|v| !self.known.has(**v)) {
                    return Err(format!(
                        "the coordinate {value} comes neither from a tool nor from the request"
                    ));
                }
                (point, [1.0, 0.0])
            }
            _ => return Err("give either an object or a point".to_owned()),
        };
        let point = [
            base[0] + direction[0] * ask.along - direction[1] * ask.left + ask.east,
            base[1] + direction[1] * ask.along + direction[0] * ask.left + ask.north,
        ]
        .map(tidy);
        let mut answer = json!({ "point": point });
        if let (Some(width), Some(depth)) = (ask.width, ask.depth) {
            if width.min(depth) <= 0.0 {
                return Err("width and depth must be above 0".to_owned());
            }
            let ([x, y], far) = (point, [tidy(point[0] + width), tidy(point[1] + depth)]);
            answer["rectangle"] = json!([[x, y], [far[0], y], far, [x, far[1]]]);
        }
        Ok(answer)
    }

    fn finish(&mut self, end: Finish) -> Answer {
        let snapshot = self.workspace.snapshot();
        let mut citations = Vec::new();
        for cited in end.citations {
            let mut objects = match &cited.found {
                Some(name) => self.matches(name)?,
                None => Vec::new(),
            };
            for id in &cited.objects {
                objects.push(object_id(id)?);
            }
            if let Some(id) = objects
                .iter()
                .find(|id| spatial::get(&snapshot, **id).is_none())
            {
                return Err(format!("the cited object {id} does not exist"));
            }
            citations.push(Citation {
                label: cited.label,
                objects,
            });
        }
        self.finished = Some(Finished {
            summary: end.summary,
            assumptions: end.assumptions,
            citations,
        });
        Ok(json!({ "ok": true }))
    }
}

/// Rounded to a hundredth of a millimetre.
fn tidy(value: f64) -> f64 {
    (value * 1e5).round() / 1e5
}

/// A point on an object and the direction of its wall.
fn place(snapshot: &Snapshot, id: ObjectId, at: Place) -> Result<([f64; 2], [f64; 2]), String> {
    let object = spatial::get(snapshot, id).ok_or("there is no such object")?;
    let on = |wall: &Wall, distance: f64| {
        let d = [wall.end[0] - wall.start[0], wall.end[1] - wall.start[1]];
        let length = d[0].hypot(d[1]).max(f64::MIN_POSITIVE);
        let unit = [d[0] / length, d[1] / length];
        (
            [
                wall.start[0] + unit[0] * distance,
                wall.start[1] + unit[1] * distance,
            ],
            unit,
        )
    };
    if let Some(wall) = Wall::of(snapshot, &object) {
        let length = (wall.end[0] - wall.start[0]).hypot(wall.end[1] - wall.start[1]);
        return Ok(on(
            &wall,
            match at {
                Place::Start => 0.0,
                Place::Middle => length / 2.0,
                Place::End => length,
            },
        ));
    }
    if let Some(item) = Insert::of(snapshot, &object) {
        let wall = object
            .header
            .owner
            .and_then(|host| spatial::get(snapshot, host))
            .and_then(|host| Wall::of(snapshot, &host))
            .ok_or("its wall cannot be read")?;
        return Ok(on(&wall, item.distance));
    }
    if spatial::type_of(snapshot, id).as_deref() == Some(types::ROOM)
        && let Some(room) = Room::from_values(&object.values)
    {
        return Ok((room.point, [1.0, 0.0]));
    }
    let fields = query::stored_fields(snapshot, &object);
    let number = |key: &str| fields.get(key).and_then(Value::as_f64);
    if let (Some(x), Some(y)) = (number("x"), number("y")) {
        return Ok(([x, y], [1.0, 0.0]));
    }
    fields
        .values()
        .find_map(|v| match v.as_array().map(Vec::as_slice) {
            Some([x, y, ..]) => Some(([x.as_f64()?, y.as_f64()?], [1.0, 0.0])),
            _ => None,
        })
        .ok_or_else(|| "this kind of object has no point".to_owned())
}

struct Problem {
    severity: &'static str,
    text: String,
    objects: BTreeSet<ObjectId>,
    count: usize,
    new: usize,
}

/// Every problem of a snapshot: its key, what it is and the objects.
fn list_problems(snapshot: &Snapshot) -> Vec<(String, &'static str, String, Vec<ObjectId>)> {
    let severity = |s: Severity| match s {
        Severity::Error => "error",
        Severity::Warning => "warning",
    };
    let warnings = validate::register_of_model(snapshot)
        .into_iter()
        .map(|w| (w.severity, w.error, w.objects));
    let audit = health::audit(snapshot)
        .findings
        .into_iter()
        .map(|f| (f.severity, f.error, f.objects));
    let ways = super::walk::problems(snapshot)
        .into_iter()
        .chain(edit::plot::problems(snapshot))
        .map(|(error, objects)| (Severity::Warning, error, objects));
    warnings
        .chain(audit)
        .chain(ways)
        .map(|(s, error, objects)| {
            (
                error.code().to_owned(),
                severity(s),
                texts::explain(&error),
                objects,
            )
        })
        .collect()
}

fn identity(code: &str, objects: &[ObjectId]) -> String {
    let mut ids: Vec<String> = objects.iter().map(ToString::to_string).collect();
    ids.sort();
    format!("{code} {}", ids.join(" "))
}

/// The problems of `after` grouped by cause, compared with those of `base`.
#[must_use]
pub fn problems(base: &Snapshot, after: &Snapshot) -> Value {
    let before: BTreeSet<String> = list_problems(base)
        .iter()
        .map(|(code, _, _, objects)| identity(code, objects))
        .collect();
    let mut still = BTreeSet::new();
    let mut groups: BTreeMap<String, Problem> = BTreeMap::new();
    for (code, severity, text, objects) in list_problems(after) {
        let key = identity(&code, &objects);
        let group = groups.entry(code).or_insert_with(|| Problem {
            severity,
            text,
            objects: BTreeSet::new(),
            count: 0,
            new: 0,
        });
        group.count += 1;
        group.new += usize::from(!before.contains(&key));
        group.objects.extend(objects);
        still.insert(key);
    }
    let list: Vec<Value> = groups
        .iter()
        .map(|(code, p)| {
            json!({
                "code": code,
                "severity": p.severity,
                "first": p.text,
                "count": p.count,
                "new": p.new,
                "objects": p.objects.iter().take(40).map(ToString::to_string).collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({
        "problems": list,
        "new": groups.values().map(|p| p.new).sum::<usize>(),
        "new_errors": groups
            .values()
            .filter(|p| p.severity == "error")
            .map(|p| p.new)
            .sum::<usize>(),
        "solved": before.difference(&still).count(),
    })
}
