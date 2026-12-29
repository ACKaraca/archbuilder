//! The assistance panel: one conversation in which a building is designed and edited, with a
//! model when one is connected and without one for what works without it.
//!
//! Requests run on a thread of their own ([`Job`]) against a snapshot. What comes back is a
//! proposal that a person reviews ([`review::Review`]); only Apply changes the document, as one
//! undo step.

mod drawing;
mod form;
mod markdown;
pub(crate) mod review;
mod route;
mod settings;
mod store;
mod trace;

use std::collections::BTreeSet;
use std::error::Error as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use arc_app::application::TabId;
use arc_app::shell::{Action, Panel, PanelContext};
use arc_base::error::Value;
use arc_base::{Cancel, Error, ObjectId, Result};
use arc_command::Registry;
use arc_doc::{Document, Snapshot};
use arc_ui::controls::hairline;
use arc_ui::egui::{self, Align, Key, Modifiers, RichText, ScrollArea, TextEdit, Ui};
use arc_ui::quantity::error_text;
use arc_ui::theme::tokens;
use arc_ui::{Intent, Localize};
use archbuilder_assist::Brief;
use archbuilder_assist::agent::codes::STALE;
use archbuilder_assist::agent::design::from_brief;
use archbuilder_assist::agent::log::Entry;
use archbuilder_assist::agent::offline::edit_without_model;
use archbuilder_assist::agent::sentence::{Reading, read};
use archbuilder_assist::agent::traced::{Tracing, from_underlay};
use archbuilder_assist::agent::{
    Agent, Budget, Conversation, Event, Outcome, Proposal, Reach, Stopped, Task,
};
use archbuilder_assist::provider::http::{Http, Timeouts};
use archbuilder_assist::provider::{Client, Provider, ProviderConfig};
use archbuilder_model::{health, spatial, types, validate};

use crate::properties::kit;
use drawing::Floor;
use form::{Form, Options};
use review::{Review, Verdict};
use route::{Route, route};
pub use settings::register;
use store::{Cite, Line, Step, Who};
use trace::TraceForm;

/// A message of the application.
struct Message {
    message_id: &'static str,
}

const PERSON: Message = Message {
    message_id: "ab-assist-person",
};
const DESIGN_HINT: Message = Message {
    message_id: "ab-assist-design-hint",
};
const DESIGN_EXAMPLE: Message = Message {
    message_id: "ab-assist-design-example",
};
const DESIGN: Message = Message {
    message_id: "ab-assist-design",
};
const DESIGN_WITH_MODEL: Message = Message {
    message_id: "ab-assist-design-with-model",
};
const ANY_BUILDING: Message = Message {
    message_id: "ab-assist-any-building",
};
const ASK_EXAMPLE: Message = Message {
    message_id: "ab-assist-ask-example",
};
const SEND: Message = Message {
    message_id: "ab-assist-send",
};
const STOP: Message = Message {
    message_id: "ab-assist-stop",
};
const NEW_TALK: Message = Message {
    message_id: "ab-assist-new-conversation",
};
const CONNECT: Message = Message {
    message_id: "ab-assist-connect",
};
const WORKING: Message = Message {
    message_id: "ab-assist-working",
};
const FINISHING: Message = Message {
    message_id: "ab-assist-finishing",
};
const STEPS: Message = Message {
    message_id: "ab-assist-steps",
};
const TOKENS: Message = Message {
    message_id: "ab-assist-tokens",
};
const ASSISTANT: Message = Message {
    message_id: "ab-assist-assistant",
};
const EARLY: Message = Message {
    message_id: "ab-assist-stopped-early",
};
const REFUSED: Message = Message {
    message_id: "ab-assist-stopped-refused",
};
const CANCELLED: Message = Message {
    message_id: "ab-assist-stopped-by-you",
};
const APPLIED: Message = Message {
    message_id: "ab-assist-applied",
};
const UNDONE: Message = Message {
    message_id: "ab-assist-undone",
};
const GIVEN_BACK: Message = Message {
    message_id: "ab-assist-given-back",
};
const NOT_GIVEN_BACK: Message = Message {
    message_id: "ab-assist-not-given-back",
};
const DISCARDED: Message = Message {
    message_id: "ab-assist-discarded",
};
const UNDERSTOOD: Message = Message {
    message_id: "ab-assist-understood",
};
const NOT_UNDERSTOOD: Message = Message {
    message_id: "ab-assist-not-understood",
};
const USUAL_HOUSE: Message = Message {
    message_id: "ab-assist-usual-house",
};
const SHOW_DESIGN: Message = Message {
    message_id: "ab-assist-show-design",
};
const DESIGN_WINDOW: Message = Message {
    message_id: "ab-assist-proposal",
};
const DESIGN_FORM: Message = Message {
    message_id: "ab-assist-design-form",
};
const DESIGNED: Message = Message {
    message_id: "ab-assist-designed",
};
const LOG_FAILED: Message = Message {
    message_id: "ab-assist-log-failed",
};
const KEEP_FAILED: Message = Message {
    message_id: "ab-assist-keep-failed",
};
const SETTINGS: Message = Message {
    message_id: "ab-assist-settings",
};
const BACK: Message = Message {
    message_id: "ab-assist-back",
};
const HELP: Message = Message {
    message_id: "ab-assist-without-model",
};
const SCOPE: Message = Message {
    message_id: "ab-assist-scope",
};
const SCOPE_ALL: Message = Message {
    message_id: "ab-assist-scope-all",
};
const SCOPE_SELECTION: Message = Message {
    message_id: "ab-assist-scope-selection",
};
const SCOPE_STOREY: Message = Message {
    message_id: "ab-assist-scope-storey",
};
const EMPTY: Message = Message {
    message_id: "ab-assist-empty",
};
const STEPS_TAKEN: Message = Message {
    message_id: "ab-assist-steps-taken",
};
const STEP_OVERVIEW: Message = Message {
    message_id: "ab-assist-step-overview",
};
const STEP_PLAN: Message = Message {
    message_id: "ab-assist-step-plan",
};
const STEP_FIND: Message = Message {
    message_id: "ab-assist-step-find",
};
const STEP_OBJECT: Message = Message {
    message_id: "ab-assist-step-object",
};
const STEP_LOCATE: Message = Message {
    message_id: "ab-assist-step-locate",
};
const STEP_COMMANDS: Message = Message {
    message_id: "ab-assist-step-commands",
};
const STEP_DESIGN: Message = Message {
    message_id: "ab-assist-step-design",
};
const STEP_COMPLETE: Message = Message {
    message_id: "ab-assist-step-complete",
};
const STEP_ROOM_SIZE: Message = Message {
    message_id: "ab-assist-step-room-size",
};
const STEP_ROOM_SPLIT: Message = Message {
    message_id: "ab-assist-step-room-split",
};
const STEP_ROOM_MERGE: Message = Message {
    message_id: "ab-assist-step-room-merge",
};
const STEP_ROOM_CHANGE: Message = Message {
    message_id: "ab-assist-step-room-change",
};
const STEP_ROOM_DOOR: Message = Message {
    message_id: "ab-assist-step-room-door",
};
const STEP_WALL_MOVE: Message = Message {
    message_id: "ab-assist-step-wall-move",
};
const STEP_WALLS: Message = Message {
    message_id: "ab-assist-step-walls",
};
const STEP_OPENINGS: Message = Message {
    message_id: "ab-assist-step-openings",
};
const STEP_STOREY_ADD: Message = Message {
    message_id: "ab-assist-step-storey-add",
};
const STEP_STOREY_REMOVE: Message = Message {
    message_id: "ab-assist-step-storey-remove",
};
const STEP_STOREY_HEIGHT: Message = Message {
    message_id: "ab-assist-step-storey-height",
};
const STEP_ROOF: Message = Message {
    message_id: "ab-assist-step-roof",
};
const STEP_BALCONY: Message = Message {
    message_id: "ab-assist-step-balcony",
};
const STEP_BALCONY_CHANGE: Message = Message {
    message_id: "ab-assist-step-balcony-change",
};
const STEP_SHOPS: Message = Message {
    message_id: "ab-assist-step-shops",
};
const STEP_STAIRS: Message = Message {
    message_id: "ab-assist-step-stairs",
};
const STEP_OUTLINE: Message = Message {
    message_id: "ab-assist-step-outline",
};
const STEP_FURNISH: Message = Message {
    message_id: "ab-assist-step-furnish",
};
const STEP_TAKE_BACK: Message = Message {
    message_id: "ab-assist-step-take-back",
};
const STEP_CHECK: Message = Message {
    message_id: "ab-assist-step-check",
};
const STEP_FINISH: Message = Message {
    message_id: "ab-assist-step-finish",
};
const STEP_OTHER: Message = Message {
    message_id: "ab-assist-step-other",
};
const EMPTY_EXAMPLES: [Message; 3] = [
    Message {
        message_id: "ab-assist-example-house",
    },
    Message {
        message_id: "ab-assist-example-apartment",
    },
    Message {
        message_id: "ab-assist-example-school",
    },
];
const BUILDING_EXAMPLES: [Message; 4] = [
    Message {
        message_id: "ab-assist-example-storey",
    },
    Message {
        message_id: "ab-assist-example-windows",
    },
    Message {
        message_id: "ab-assist-example-small-rooms",
    },
    Message {
        message_id: "ab-assist-example-drawings",
    },
];
const SELECTION_EXAMPLES: [Message; 3] = [
    Message {
        message_id: "ab-assist-example-describe",
    },
    Message {
        message_id: "ab-assist-example-move",
    },
    Message {
        message_id: "ab-assist-example-delete",
    },
];

fn say(localize: &dyn Localize, message: &Message, args: &[(&str, Value)]) -> String {
    localize
        .message(message.message_id, args)
        .unwrap_or_else(|| message.message_id.to_owned())
}

fn count(n: usize) -> Value {
    Value::from(i64::try_from(n).unwrap_or(i64::MAX))
}

/// What a job tells the panel.
enum News {
    /// Steps done and all steps.
    Progress(usize, usize),
    /// What the run of a model does.
    Event(Event),
    /// The end, with the conversation it went on with, the problems the changes would cause and
    /// the storeys they are drawn on.
    Done(
        Box<Result<Outcome>>,
        Option<Box<Conversation>>,
        Vec<Error>,
        Vec<Floor>,
    ),
    /// The sentence needs a model.
    NeedsModel,
    /// The log could not be written.
    LogFailed,
}

/// A request on its thread. Dropping it stops the request.
struct Job {
    news: Receiver<News>,
    cancel: Cancel,
    progress: Option<(usize, usize)>,
    steps: Vec<Step>,
    tokens: u64,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl Job {
    fn start(work: impl FnOnce(&Sender<News>, &Cancel) + Send + 'static) -> Self {
        let (send, news) = channel();
        let cancel = Cancel::new();
        let stop = cancel.clone();
        std::thread::spawn(move || work(&send, &stop));
        Self {
            news,
            cancel,
            progress: None,
            steps: Vec::new(),
            tokens: 0,
        }
    }

    /// The steps so far, what runs, how far it is, and the button that stops it.
    fn show(&self, ui: &mut Ui, localize: &dyn Localize) {
        steps(ui, &self.steps);
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::Spinner::new().color(tokens(ui).colors.accent));
            ui.label(match self.progress {
                // The changes are made: the document takes them in and the building is checked.
                Some((done, all)) if done >= all => say(localize, &FINISHING, &[]),
                Some((done, all)) => say(
                    localize,
                    &STEPS,
                    &[("done", count(done)), ("all", count(all))],
                ),
                None => say(localize, &WORKING, &[]),
            });
            if self.tokens > 0 {
                let tokens = i64::try_from(self.tokens).unwrap_or(i64::MAX);
                ui.weak(say(localize, &TOKENS, &[("count", Value::from(tokens))]));
            }
            if kit::action(ui, "stop", &say(localize, &STOP, &[]), true).clicked() {
                self.cancel.cancel();
            }
        });
        // shortcut: draws every frame while a job runs, because the event loop has no timed
        // repaint; when it gets one, ask for ten frames a second.
        ui.ctx().request_repaint();
    }
}

fn steps(ui: &mut Ui, steps: &[Step]) {
    for step in steps {
        let c = tokens(ui).colors;
        let (mark, color) = match step.ok {
            Some(true) => ("check", c.success),
            Some(false) => ("close", c.error),
            None => ("more", c.text_muted),
        };
        kit::remark(
            ui,
            mark,
            color,
            egui::RichText::new(&step.text).color(c.text_muted),
        );
    }
}

/// A step of the model in plain words.
fn step_text(
    name: &str,
    input: &serde_json::Value,
    registry: &Registry,
    snapshot: Option<&Snapshot>,
    localize: &dyn Localize,
) -> String {
    let text = |key: &str| input.get(key).and_then(serde_json::Value::as_str);
    let message = match name {
        "model_overview" => &STEP_OVERVIEW,
        "find_objects" | "storey_plan" => {
            if let Some(storey) = text("storey") {
                let named = storey.parse::<ObjectId>().ok().and_then(|id| {
                    let object = spatial::get(snapshot?, id)?;
                    types::text(&object.values, 0).map(str::to_owned)
                });
                let storey = Value::from(named.unwrap_or_else(|| storey.to_owned()));
                return say(localize, &STEP_PLAN, &[("storey", storey)]);
            }
            &STEP_FIND
        }
        "object_details" => &STEP_OBJECT,
        "locate" => &STEP_LOCATE,
        "list_commands" | "describe_command" => &STEP_COMMANDS,
        "run_command" => {
            let label = text("command")
                .and_then(|id| registry.get(id))
                .and_then(|spec| localize.message(spec.label(), &[]));
            match label {
                Some(label) => return label,
                None => &STEP_OTHER,
            }
        }
        "design_building" => &STEP_DESIGN,
        "complete_project" => &STEP_COMPLETE,
        "resize_room" => &STEP_ROOM_SIZE,
        "split_room" => &STEP_ROOM_SPLIT,
        "merge_rooms" => &STEP_ROOM_MERGE,
        "change_room" => &STEP_ROOM_CHANGE,
        "convert_to_shops" => &STEP_SHOPS,
        "connect_rooms" => &STEP_ROOM_DOOR,
        "move_wall" => &STEP_WALL_MOVE,
        "change_walls" => &STEP_WALLS,
        "edit_openings" => &STEP_OPENINGS,
        "add_storey" => &STEP_STOREY_ADD,
        "remove_storey" => &STEP_STOREY_REMOVE,
        "set_storey_height" => &STEP_STOREY_HEIGHT,
        "replace_roof" => &STEP_ROOF,
        "add_balcony" => &STEP_BALCONY,
        "change_balcony" => &STEP_BALCONY_CHANGE,
        "edit_stairs" => &STEP_STAIRS,
        "extend_building" => &STEP_OUTLINE,
        "furnish_rooms" | "edit_furniture" => &STEP_FURNISH,
        "take_back" | "undo_applied" => &STEP_TAKE_BACK,
        "check" => &STEP_CHECK,
        "finish" => &STEP_FINISH,
        _ => &STEP_OTHER,
    };
    say(localize, message, &[])
}

/// What the request may change.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Scope {
    #[default]
    All,
    Selection,
    Storey,
}

/// What belongs to one document.
#[derive(Default)]
struct Talk {
    conversation: Conversation,
    lines: Vec<Line>,
    /// The file the lines are kept for.
    file: Option<PathBuf>,
    /// Whether the lines changed since they were kept.
    dirty: bool,
    job: Option<Job>,
    review: Option<Review>,
    /// The proposal the running request goes on from; it is open again when the request fails.
    held: Option<Review>,
    /// The layouts to choose from.
    options: Option<Options>,
    /// What was read from the sentence of the design.
    reading: Option<Reading>,
    /// Whether the window of a designed building was closed without a decision.
    hidden: bool,
    /// Whether the design being made goes into the document without being asked about: the sample.
    sample: bool,
    /// Scroll to the newest line.
    scroll: bool,
}

/// The panel.
#[derive(Default)]
pub struct AssistPanel {
    /// What to design in the form; empty for the usual house.
    sentence: String,
    form: Form,
    /// Whether the design form is open.
    designing: bool,
    /// The window that makes elements from an underlay.
    trace: TraceForm,
    /// The request being written.
    question: String,
    scope: Scope,
    talks: Vec<(TabId, Talk)>,
    /// Whether the settings are shown instead of the conversation.
    settings_open: bool,
    settings: settings::Form,
    /// Gives every request other identifiers.
    asked: u64,
}

/// Which words of the sentence are in the design, and which are not.
fn understood(ui: &mut Ui, cx: &PanelContext<'_>, reading: &Reading, usual: bool) {
    for (read, line) in readings(cx.localize, reading, usual) {
        if read {
            kit::remark(ui, "success", cx.colors.success, line);
        } else {
            kit::remark(ui, "warning", cx.colors.warning, line);
        }
    }
}

/// The lines about what was read, and whether each is good news.
fn readings(localize: &dyn Localize, reading: &Reading, usual: bool) -> Vec<(bool, String)> {
    let list = |words: &[String]| [("words", Value::from(words.join(" · ")))];
    let mut out = Vec::new();
    if !reading.understood.is_empty() {
        let line = say(localize, &UNDERSTOOD, &list(&reading.understood));
        out.push((true, line));
    }
    if !reading.ignored.is_empty() {
        let line = say(localize, &NOT_UNDERSTOOD, &list(&reading.ignored));
        out.push((false, line));
        if reading.understood.is_empty() && usual {
            out.push((false, say(localize, &USUAL_HOUSE, &[])));
        }
    }
    out
}

/// A request to a model with everything its thread needs.
struct Ask {
    config: ProviderConfig,
    text: String,
    snapshot: Snapshot,
    selection: Vec<ObjectId>,
    reach: Reach,
    language: String,
    seed: u64,
    conversation: Conversation,
    /// The proposal that was open; the answer goes on from it.
    earlier: Option<Proposal>,
    clock: Arc<dyn arc_command::Clock>,
    /// The log and whether it holds the texts.
    log: Option<(PathBuf, bool)>,
}

impl Ask {
    fn run(mut self, send: &Sender<News>, cancel: &Cancel) {
        let done = self.answer(send, cancel);
        let now = self.clock.now_unix_millis();
        if let Some((path, texts)) = &self.log {
            let name = self.config.model.clone();
            let entry = match &done {
                Ok(outcome) => Entry::of(now, name, outcome, texts.then_some(self.text.as_str())),
                Err(error) => Entry::failed(now, name, &self.conversation.last, error),
            };
            if entry.append(path).is_err() {
                let _ = send.send(News::LogFailed);
            }
        }
        let problems = new_problems(&self.snapshot, &done);
        let floors = drawing::floors(&self.snapshot, &done);
        let talk = Some(Box::new(self.conversation));
        let news = News::Done(Box::new(done), talk, problems, floors);
        let _ = send.send(news);
    }

    fn answer(&mut self, send: &Sender<News>, cancel: &Cancel) -> Result<Outcome> {
        let client = Client::new(self.config.clone(), Http::new(Timeouts::default()))?;
        let registry = archbuilder_commands::registry()?;
        let agent = Agent {
            provider: &client as &dyn Provider,
            registry: &registry,
            budget: Budget::default(),
        };
        let task = Task {
            text: &self.text,
            snapshot: &self.snapshot,
            selection: &self.selection,
            reach: std::mem::take(&mut self.reach),
            language: &self.language,
            seed: self.seed,
            earlier: self.earlier.as_ref(),
        };
        agent.run(&mut self.conversation, &task, cancel, &mut |event| {
            let _ = send.send(News::Event(event));
        })
    }
}

/// The warnings and defects the changes of `done` would add to `base`.
fn new_problems(base: &Snapshot, done: &Result<Outcome>) -> Vec<Error> {
    let Ok(outcome) = done else { return Vec::new() };
    let base = outcome.undone.as_ref().map_or(base, |u| &u.base);
    let new = outcome.findings.as_ref().and_then(|f| f["new"].as_i64());
    let (Some(after), Some(1..)) = (&outcome.preview, new) else {
        return Vec::new();
    };
    let list = |snapshot: &Snapshot| {
        let warnings = validate::register_of_model(snapshot)
            .into_iter()
            .map(|w| (w.error, w.objects));
        let audit = health::audit(snapshot)
            .findings
            .into_iter()
            .map(|f| (f.error, f.objects));
        warnings
            .chain(audit)
            .map(|(error, mut objects)| {
                objects.sort();
                ((error.code(), objects), error)
            })
            .collect::<Vec<_>>()
    };
    let before: BTreeSet<_> = list(base).into_iter().map(|(key, _)| key).collect();
    list(after)
        .into_iter()
        .filter(|(key, _)| !before.contains(key))
        .map(|(_, error)| error)
        .collect()
}

/// Equal texts once, with how often they come.
fn counted(texts: impl Iterator<Item = String>) -> Vec<String> {
    let mut found: Vec<(String, usize)> = Vec::new();
    for text in texts {
        match found.iter_mut().find(|(t, _)| *t == text) {
            Some((_, n)) => *n += 1,
            None => found.push((text, 1)),
        }
    }
    found
        .into_iter()
        .map(|(text, n)| match n {
            1 => text,
            n => format!("{text} (×{n})"),
        })
        .collect()
}

/// The house of the start screen: two storeys with every part, the same each time.
fn sample_house() -> Brief {
    Brief {
        storeys: Some(2),
        gross_area: Some(180.0),
        bedrooms: Some(3),
        seed: Some(7),
        ..Brief::default()
    }
}

/// The job that makes a building without a model.
fn design(snapshot: Snapshot, brief: Brief, language: String, seed: u64) -> Job {
    Job::start(move |send, cancel| {
        let progress = |done: usize, all: usize| {
            let _ = send.send(News::Progress(done, all));
        };
        let outcome = archbuilder_commands::registry().and_then(|registry| {
            from_brief(
                &registry,
                &snapshot,
                &brief,
                &language,
                seed,
                cancel,
                Some(&progress),
            )
        });
        let problems = new_problems(&snapshot, &outcome);
        let floors = drawing::floors(&snapshot, &outcome);
        let _ = send.send(News::Done(Box::new(outcome), None, problems, floors));
    })
}

/// The job that makes elements from the lines of an underlay.
fn trace(snapshot: Snapshot, ask: Tracing, language: String, seed: u64) -> Job {
    Job::start(move |send, cancel| {
        let progress = |done: usize, all: usize| {
            let _ = send.send(News::Progress(done, all));
        };
        let outcome = archbuilder_commands::registry().and_then(|registry| {
            let on = Some(&progress as &dyn Fn(usize, usize));
            from_underlay(&registry, &snapshot, &ask, &language, seed, cancel, on)
        });
        let problems = new_problems(&snapshot, &outcome);
        let floors = drawing::floors(&snapshot, &outcome);
        let _ = send.send(News::Done(Box::new(outcome), None, problems, floors));
    })
}

/// The most applied proposals whose undo step is known.
const MAX_STEPS: usize = 100;

thread_local! {
    /// The undo steps of applied proposals, the last first.
    static UNDO_STEPS: std::cell::RefCell<Vec<arc_base::TransactionId>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Whether the undo step that ends with `txn` is an applied proposal: the name of its last command
/// says nothing about it.
pub fn applied_step(txn: arc_base::TransactionId) -> bool {
    UNDO_STEPS.with_borrow(|steps| steps.contains(&txn))
}

/// What a model is told about a proposal that was left.
const NOT_APPLIED: &str = "The last proposal was not applied; the model is as before it.";

impl Talk {
    fn push(&mut self, line: Line) {
        self.lines.push(line);
        self.dirty = true;
        self.scroll = true;
    }

    fn note(&mut self, text: String) {
        self.push(Line::new(Who::Note, text));
    }

    /// Notes what went wrong.
    fn fail(&mut self, text: String) {
        let mut line = Line::new(Who::Note, text);
        line.failed = true;
        self.push(line);
    }

    /// Brings back the conversation of the file the document is in, and keeps it there.
    fn keep(&mut self, data: &Path, path: Option<&Path>, localize: &dyn Localize) {
        let Some(path) = path else { return };
        if self.file.as_deref() != Some(path) {
            if self.file.is_none() && self.lines.is_empty() {
                self.lines = store::load(data, path);
                self.scroll = true;
                if let Some(said) = said_before(&self.lines) {
                    self.conversation.note(said);
                }
            } else {
                self.dirty = true;
            }
            self.file = Some(path.to_owned());
        }
        if std::mem::take(&mut self.dirty) && store::save(data, path, &self.lines).is_err() {
            let line = say(localize, &KEEP_FAILED, &[]);
            self.lines.push(Line::new(Who::Note, line));
        }
    }

    /// Takes in what the job sent.
    fn listen(&mut self, localize: &dyn Localize, registry: &Registry, document: &Document) {
        let Some(job) = &mut self.job else { return };
        loop {
            match job.news.try_recv() {
                Ok(News::Progress(done, all)) => job.progress = Some((done, all)),
                Ok(News::Event(Event::Text(text))) => match self.lines.last_mut() {
                    Some(line) if line.who == Who::Assistant => line.text.push_str(&text),
                    _ => self.lines.push(Line::new(Who::Assistant, text)),
                },
                Ok(News::Event(Event::Tool { name, input })) => {
                    // Text after a tool is a new paragraph.
                    if let Some(line) = self.lines.last_mut()
                        && line.who == Who::Assistant
                        && !line.text.ends_with('\n')
                    {
                        line.text.push_str("\n\n");
                    }
                    job.steps.push(Step {
                        text: step_text(
                            &name,
                            &input,
                            registry,
                            Some(&document.snapshot()),
                            localize,
                        ),
                        ok: None,
                    });
                }
                Ok(News::Event(Event::Result { ok, .. })) => {
                    if let Some(step) = job.steps.last_mut() {
                        step.ok = Some(ok);
                    }
                }
                Ok(News::Event(Event::Usage(usage))) => job.tokens = usage.total(),
                Ok(News::LogFailed) => {
                    let line = say(localize, &LOG_FAILED, &[]);
                    self.lines.push(Line::new(Who::Note, line));
                }
                Ok(News::NeedsModel) => {
                    self.job = None;
                    self.review = self.held.take();
                    let mut line = Line::new(Who::Assistant, say(localize, &HELP, &[]));
                    line.connect = true;
                    self.push(line);
                    return;
                }
                Ok(News::Done(done, conversation, problems, floors)) => {
                    match conversation {
                        Some(conversation) => self.conversation = *conversation,
                        // A new design does not go on from the open proposal.
                        None if done.is_ok() && self.held.is_some() => {
                            self.conversation.note(NOT_APPLIED);
                        }
                        None => {}
                    }
                    let steps = std::mem::take(&mut job.steps);
                    self.job = None;
                    let problems = counted(problems.iter().map(|e| error_text(e, localize)));
                    let mut done = *done;
                    let undone = done.as_mut().map_or(Ok(0), |outcome| {
                        let undone = self.conversation.take_back(document, outcome);
                        self.conversation.designed(outcome);
                        undone
                    });
                    self.done(done, floors, steps, problems, localize);
                    match undone {
                        Ok(0) => {}
                        Ok(n) => self.note(say(localize, &UNDONE, &[("count", count(n))])),
                        Err(error) => self.note(error_line(&error, localize)),
                    }
                    if self.review.is_none() {
                        self.give_back(document, localize);
                    }
                    return;
                }
                Err(TryRecvError::Empty) => return,
                // The thread ended without an answer.
                Err(TryRecvError::Disconnected) => {
                    self.job = None;
                    self.review = self.held.take();
                    self.note(say(localize, &EARLY, &[]));
                    return;
                }
            }
        }
    }

    /// Notes what became of the proposal.
    fn settle(&mut self, verdict: &Verdict, cx: &PanelContext<'_>, tab: TabId) {
        let Some(review) = &self.review else { return };
        let (line, note, entry) = verdict.tell(review, cx, cx.localize);
        let applied = review.chosen();
        if matches!(verdict, Verdict::Applied(Err(_))) {
            self.fail(line);
        } else {
            self.note(line);
        }
        if let Some(note) = note {
            match (verdict, applied) {
                (Verdict::Applied(Ok(applied)), Some(proposal)) => {
                    let step = applied.undo.as_ref();
                    if let Some(step) = step {
                        UNDO_STEPS.with_borrow_mut(|steps| {
                            steps.truncate(MAX_STEPS - 1);
                            steps.insert(0, step.last());
                        });
                    }
                    self.conversation.applied(&proposal, step, &note);
                }
                _ => self.conversation.note(note),
            }
        }
        if let (Some(entry), Some((path, _)), false) =
            (&entry, settings::log(cx.app), self.conversation.is_empty())
            && entry.append(&path).is_err()
        {
            self.note(say(cx.localize, &LOG_FAILED, &[]));
        }
        if entry.is_some() {
            self.review = None;
            self.options = None;
            if let Ok(open) = cx.app.tab(tab) {
                self.give_back(open.document(), cx.localize);
            }
        }
    }

    /// Without the new proposal, what was taken back for it is in the document again.
    fn give_back(&mut self, document: &Document, localize: &dyn Localize) {
        match self.conversation.give_back(document) {
            Ok(0) => {}
            Ok(n) => self.note(say(localize, &GIVEN_BACK, &[("count", count(n))])),
            Err(error) if error.code() == STALE.code => {
                self.note(say(localize, &NOT_GIVEN_BACK, &[]));
            }
            Err(error) => self.note(error_line(&error, localize)),
        }
    }

    fn done(
        &mut self,
        done: Result<Outcome>,
        floors: Vec<Floor>,
        steps: Vec<Step>,
        problems: Vec<String>,
        localize: &dyn Localize,
    ) {
        self.dirty = true;
        self.scroll = true;
        let held = self.held.take();
        let outcome = match done {
            Ok(outcome) => outcome,
            Err(error) => {
                self.review = held;
                let cancelled = error.category() == arc_base::Category::Cancelled;
                let text = if cancelled {
                    say(localize, &CANCELLED, &[])
                } else {
                    error_line(&error, localize)
                };
                let mut line = Line::new(Who::Note, text);
                line.failed = !cancelled;
                line.steps = steps;
                self.push(line);
                return;
            }
        };
        let made = outcome.answer.is_empty() || outcome.trace.turns == 0;
        let answer = if outcome.design.is_some() && made && !self.sample {
            let designed = say(localize, &DESIGNED, &[]);
            format!("{designed}\n\n{}", outcome.answer)
                .trim_end()
                .to_owned()
        } else {
            outcome.answer.clone()
        };
        let said = self
            .lines
            .last()
            .is_some_and(|l| l.who == Who::Assistant && l.text.trim() == answer.trim());
        let more =
            !steps.is_empty() || !outcome.citations.is_empty() || !outcome.assumptions.is_empty();
        if !said && (!answer.is_empty() || more) {
            self.push(Line::new(Who::Assistant, answer));
        }
        if let Some(line) = self.lines.last_mut().filter(|l| l.who == Who::Assistant) {
            line.steps = steps;
            line.assumptions.clone_from(&outcome.assumptions);
            line.cites = outcome
                .citations
                .iter()
                .map(|c| Cite {
                    label: c.label.clone(),
                    objects: c.objects.iter().map(ToString::to_string).collect(),
                })
                .collect();
        }
        match &outcome.stopped {
            None => {}
            Some(Stopped::Refused) => self.note(say(localize, &REFUSED, &[])),
            Some(_) => self.note(say(localize, &EARLY, &[])),
        }
        self.review = Review::of(outcome, floors, problems);
        self.hidden = false;
    }

    /// Hands the chosen part of the open proposal to the next request, which goes on from it.
    fn hold_proposal(&mut self) -> Option<Proposal> {
        self.held = self.review.take();
        self.options = None;
        self.held.as_ref()?.chosen()
    }

    /// The proposal that is open when something else begins; it is not applied.
    fn leave_proposal(&mut self, document: &Document, localize: &dyn Localize) {
        if self.review.take().is_some() {
            self.conversation.note(NOT_APPLIED);
        }
        self.options = None;
        self.give_back(document, localize);
    }
}

/// What a model is told about a conversation that was kept from before.
fn said_before(lines: &[Line]) -> Option<String> {
    let mut said: Vec<String> = lines
        .iter()
        .rev()
        .filter(|l| l.who != Who::Note)
        .take(6)
        .map(|l| {
            let who = if l.who == Who::Person {
                "The person"
            } else {
                "You"
            };
            let text: String = l.text.chars().take(400).collect();
            format!("{who} said: {text}")
        })
        .collect();
    said.reverse();
    (!said.is_empty()).then(|| {
        format!(
            "This conversation is older than this session of the application. {}",
            said.join("\n")
        )
    })
}

/// The text of an error; for a building that could not be made, with the reason.
pub(crate) fn error_line(error: &Error, localize: &dyn Localize) -> String {
    let text = error_text(error, localize);
    match error.source().and_then(|s| s.downcast_ref::<Error>()) {
        Some(cause) => format!("{text} {}", error_text(cause, localize)),
        None => text,
    }
}

fn zoom(cx: &mut PanelContext<'_>, objects: &[String]) {
    cx.actions.push(Action::Line(arc_ui::LineAction::Invoke(
        Intent::new(crate::shortcuts::ui::ZOOM_TO).with("objects", objects.to_vec()),
    )));
}

/// Who says what follows.
fn speaker(ui: &mut Ui, name: &str) {
    let t = tokens(ui);
    let text = RichText::new(name).family(arc_ui::fonts::semibold());
    ui.label(text.size(t.metrics.text_small).color(t.colors.text_muted));
}

/// One line of the conversation; true when its button to connect a model was clicked.
fn line(ui: &mut Ui, cx: &mut PanelContext<'_>, line: &Line) -> bool {
    let localize = cx.localize;
    let mut connect = false;
    let t = tokens(ui);
    ui.add_space(t.metrics.margin);
    if !line.steps.is_empty() {
        let title = say(
            localize,
            &STEPS_TAKEN,
            &[("count", count(line.steps.len()))],
        );
        egui::CollapsingHeader::new(RichText::new(title).weak())
            .id_salt(ui.next_auto_id())
            .icon(kit::fold_mark)
            .show(ui, |ui| steps(ui, &line.steps));
    }
    match line.who {
        Who::Person => {
            // An accent bar beside the words of the person; the answers stand free.
            let said = egui::Frame::new()
                .inner_margin(egui::Margin {
                    left: egui::Margin::from(t.metrics.padding_x + t.metrics.indicator).left,
                    ..egui::Margin::ZERO
                })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    speaker(ui, &say(localize, &PERSON, &[]));
                    ui.label(&line.text);
                });
            let mut bar = said.response.rect;
            bar.max.x = bar.min.x + t.metrics.indicator;
            ui.painter().rect_filled(bar, 0.0, t.colors.accent);
        }
        Who::Assistant => {
            speaker(ui, &say(localize, &ASSISTANT, &[]));
            markdown::show(ui, line.text.trim());
        }
        Who::Note => {
            if line.failed {
                kit::remark(ui, "error", t.colors.error, &line.text);
            } else {
                let text = RichText::new(&line.text).color(t.colors.text_muted);
                kit::remark(ui, "info", t.colors.info, text);
            }
        }
    }
    if !line.assumptions.is_empty() {
        kit::muted(ui, say(localize, &review::ASSUMPTIONS, &[]));
        for assumption in &line.assumptions {
            kit::note(ui, &format!("• {assumption}"));
        }
    }
    for cite in &line.cites {
        let label = say(
            localize,
            &review::SHOW_OBJECTS,
            &[
                ("label", Value::from(cite.label.clone())),
                ("count", count(cite.objects.len())),
            ],
        );
        if kit::action(ui, "isolate", &label, true).clicked() {
            zoom(cx, &cite.objects);
        }
    }
    if line.connect && kit::action(ui, "link", &say(localize, &CONNECT, &[]), true).clicked() {
        connect = true;
    }
    connect
}

fn selected(cx: &PanelContext<'_>) -> Vec<ObjectId> {
    cx.view
        .as_deref()
        .map(|v| v.selection().to_vec())
        .unwrap_or_default()
}

/// The storey of the plan view the tab shows.
pub(crate) fn active_storey(tab: TabId, snapshot: &Snapshot) -> Option<ObjectId> {
    let view = crate::plan_state::current_in(tab, snapshot)?;
    crate::plan_state::storey_of(snapshot, view).map(|(storey, _)| storey)
}

impl AssistPanel {
    fn talk(&mut self, tab: TabId) -> &mut Talk {
        let at = self
            .talks
            .iter()
            .position(|(t, _)| *t == tab)
            .unwrap_or_else(|| {
                self.talks.push((tab, Talk::default()));
                self.talks.len() - 1
            });
        &mut self.talks[at].1
    }

    fn seed(&mut self, cx: &PanelContext<'_>) -> u64 {
        self.asked += 1;
        cx.app.product().headless().clock.now_unix_millis() ^ (self.asked << 48)
    }

    /// Answers `text`: with the model, with a new design or with an edit without a model.
    fn send(&mut self, tab: TabId, cx: &mut PanelContext<'_>, text: String) {
        let Ok(document) = cx.app.tab(tab).map(|t| t.document()) else {
            return;
        };
        let snapshot = document.snapshot();
        let config = settings::provider(cx.app).and_then(|config| {
            config
                .map(|c| self.settings.with_saved_key(cx.app, c))
                .transpose()
        });
        let config = match config {
            Ok(config) => config,
            Err(error) => {
                let line = error_line(&error, cx.localize);
                self.talk(tab).fail(line);
                None
            }
        };
        let built = !spatial::objects(&snapshot, types::WALL).is_empty();
        let to = route(&text, cx.language, built, config.is_some());
        let again = self.talk(tab).conversation.design_again(&text).is_some();
        if to == Route::Design && !again {
            let reading = read(&text, cx.language);
            let brief = reading.brief.clone();
            self.start_design(tab, cx, text, reading, brief);
            return;
        }
        let selection = match self.scope {
            Scope::Storey => active_storey(tab, &snapshot).into_iter().collect(),
            _ => selected(cx),
        };
        let reach = Reach {
            scope: (self.scope != Scope::All && !selection.is_empty())
                .then(|| selection.iter().copied().collect()),
            ..Reach::default()
        };
        let seed = self.seed(cx);
        let clock = Arc::clone(&cx.app.product().headless().clock);
        let log = settings::log(cx.app);
        let language = cx.language.to_owned();
        let talk = self.talk(tab);
        talk.hidden &= !again;
        talk.push(Line::new(Who::Person, text.clone()));
        talk.conversation.look_at(document);
        talk.job = Some(if let (Route::Model, Some(config)) = (to, config) {
            let earlier = talk.hold_proposal();
            let ask = Ask {
                config,
                text,
                snapshot,
                selection,
                reach,
                language,
                seed,
                conversation: talk.conversation.clone(),
                earlier,
                clock,
                log,
            };
            Job::start(move |send, cancel| ask.run(send, cancel))
        } else {
            let earlier = talk.hold_proposal();
            let mut conversation = talk.conversation.clone();
            Job::start(move |send, cancel| {
                let task = Task {
                    text: &text,
                    snapshot: &snapshot,
                    selection: &selection,
                    reach,
                    language: &language,
                    seed,
                    earlier: earlier.as_ref(),
                };
                let mut on = |event| {
                    let _ = send.send(News::Event(event));
                };
                let done = archbuilder_commands::registry().and_then(|registry| {
                    edit_without_model(&registry, &mut conversation, &task, cancel, &mut on)
                });
                let news = match done.transpose() {
                    Some(done) => {
                        let problems = new_problems(&snapshot, &done);
                        let floors = drawing::floors(&snapshot, &done);
                        News::Done(
                            Box::new(done),
                            Some(Box::new(conversation)),
                            problems,
                            floors,
                        )
                    }
                    None => News::NeedsModel,
                };
                let _ = send.send(news);
            })
        });
    }

    /// Designs a building for `brief` without a model; `text` is what the person asked.
    fn start_design(
        &mut self,
        tab: TabId,
        cx: &PanelContext<'_>,
        text: String,
        reading: Reading,
        brief: Brief,
    ) {
        let Ok(document) = cx.app.tab(tab).map(|t| t.document()) else {
            return;
        };
        let localize = cx.localize;
        let seed = self.seed(cx);
        let brief = Brief {
            seed: brief.seed.or(Some(seed % 1_000_000)),
            language: brief.language.clone().or(Some(cx.language.to_owned())),
            ..brief
        };
        let found = Options::of(brief);
        let talk = self.talk(tab);
        talk.leave_proposal(document, localize);
        let snapshot = document.snapshot();
        talk.push(Line::new(Who::Person, text));
        for (_, line) in readings(localize, &reading, true) {
            talk.note(line);
        }
        talk.reading = Some(reading);
        talk.hidden = false;
        match found {
            Ok(options) => {
                let brief = options.brief();
                talk.options = Some(options);
                talk.job = Some(design(snapshot, brief, cx.language.to_owned(), seed));
            }
            Err(error) => talk.fail(error_line(&error, localize)),
        }
    }

    /// The window in which a building is described with words and fields.
    fn design_form(&mut self, ui: &Ui, cx: &mut PanelContext<'_>, tab: TabId) {
        if !self.designing {
            return;
        }
        let localize = cx.localize;
        let busy = self.talk(tab).job.is_some();
        let connected = matches!(settings::provider(cx.app), Ok(Some(_)));
        let screen = ui.ctx().content_rect();
        let mut open = true;
        let (mut design, mut with_model) = (false, false);
        egui::Window::new(say(localize, &DESIGN_FORM, &[]))
            .id(egui::Id::unique("archbuilder-assist-form"))
            .open(&mut open)
            .collapsible(false)
            .default_width(380.0)
            .default_pos(screen.center() - egui::vec2(190.0, 160.0))
            .show(ui.ctx(), |ui| {
                let gap = tokens(ui).metrics.margin;
                kit::note(ui, &say(localize, &DESIGN_HINT, &[]));
                ui.add(
                    TextEdit::multiline(&mut self.sentence)
                        .hint_text(say(localize, &DESIGN_EXAMPLE, &[]))
                        .desired_rows(3)
                        .desired_width(f32::INFINITY),
                );
                let words = read(&self.sentence, cx.language);
                understood(ui, cx, &words, self.form.is_open());
                ui.add_space(gap);
                self.form.show(ui, localize);
                ui.add_space(gap);
                kit::line_with(
                    ui,
                    |ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        design = kit::primary(ui, &say(localize, &DESIGN, &[]), !busy).clicked();
                        if connected {
                            let button = egui::Button::new(say(localize, &DESIGN_WITH_MODEL, &[]));
                            with_model = ui.add_enabled(!busy, button).clicked();
                        }
                    },
                    |_| {},
                );
            });
        let text = self.sentence.trim().to_owned();
        if design {
            let reading = read(&text, cx.language);
            let brief = self.form.over(reading.brief.clone());
            let text = if text.is_empty() {
                say(localize, &DESIGN, &[])
            } else {
                text
            };
            self.start_design(tab, cx, text, reading, brief);
        } else if with_model {
            let text = if text.is_empty() {
                say(localize, &ANY_BUILDING, &[])
            } else {
                text
            };
            self.send(tab, cx, text);
        }
        self.designing = open && !design && !with_model;
    }

    /// The window that makes elements from an underlay, and the job it starts.
    fn trace_form(&mut self, ui: &Ui, cx: &mut PanelContext<'_>, tab: TabId) {
        let Ok(document) = cx.app.tab(tab).map(|t| t.document()) else {
            return;
        };
        let asked = crate::chrome::take_trace_request();
        if !asked && !self.trace.open {
            return;
        }
        let (localize, snapshot) = (cx.localize, document.snapshot());
        if asked {
            let active = active_storey(tab, &snapshot);
            self.trace.open_on(&snapshot, &selected(cx), active);
        }
        let idle = self.talk(tab).job.is_none();
        let shown = self.trace.show(ui, localize, &snapshot, idle);
        if let Some(id) = self.trace.picture.take() {
            let read = Intent::new(archbuilder_io::underlay::UNDERLAY_TRACE);
            let read = read.with("underlay", id.to_string());
            cx.actions
                .push(Action::Line(arc_ui::LineAction::Invoke(read)));
        }
        let Some((ask, name)) = shown else {
            return;
        };
        let seed = self.seed(cx);
        let talk = self.talk(tab);
        talk.leave_proposal(document, localize);
        let title = say(localize, &trace::TITLE, &[]);
        talk.push(Line::new(Who::Person, format!("{title}: {name}")));
        talk.reading = None;
        talk.hidden = false;
        talk.job = Some(trace(snapshot, ask, cx.language.to_owned(), seed));
    }

    /// A designed building in a window over the drawing: the layouts and the decision at the
    /// left, a storey of the chosen one as large as there is room for it.
    fn window(&mut self, ui: &Ui, cx: &mut PanelContext<'_>, tab: TabId) {
        let localize = cx.localize;
        let talk = self.talk(tab);
        let designed = talk.review.as_ref().is_some_and(Review::is_design);
        if talk.hidden || (!designed && talk.options.is_none()) {
            return;
        }
        let screen = ui.ctx().content_rect();
        let size = screen.size() * egui::vec2(0.72, 0.72);
        let mut open = true;
        let mut verdict = None;
        let mut other = None;
        egui::Window::new(say(localize, &DESIGN_WINDOW, &[]))
            .id(egui::Id::unique("archbuilder-assist-design"))
            .open(&mut open)
            .collapsible(false)
            .default_size(size)
            .min_size([480.0, 320.0])
            .default_pos(screen.center() - size / 2.0)
            .show(ui.ctx(), |ui| {
                let busy = talk.job.is_some();
                egui::Panel::left("archbuilder-assist-choices")
                    .default_size(300.0)
                    .show(ui, |ui| {
                        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                            if let Some(reading) = &talk.reading
                                && !readings(localize, reading, false).is_empty()
                            {
                                understood(ui, cx, reading, false);
                                ui.separator();
                            }
                            if let Some(job) = &talk.job {
                                job.show(ui, localize);
                            }
                            if let Some(review) = &mut talk.review {
                                verdict = review.choices(ui, cx, tab);
                                ui.separator();
                            }
                            if let Some(options) = &mut talk.options {
                                other = options.show(ui, localize, !busy);
                            }
                        });
                    });
                egui::CentralPanel::default().show(ui, |ui| {
                    if let Some(review) = &mut talk.review {
                        review.drawing(ui, cx);
                    } else if let Some(plan) = talk.options.as_ref().and_then(Options::plan) {
                        let tall = ui.available_height();
                        form::sketch(ui, plan, tall);
                    }
                });
            });
        // Escape discards, like the button.
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            if talk.review.is_some() {
                verdict = Some(Verdict::Discarded);
            } else {
                open = false;
            }
        }
        if !open {
            talk.hidden = true;
        }
        if let Some(verdict) = verdict {
            talk.settle(&verdict, cx, tab);
        }
        if let Some(brief) = other
            && let Ok(document) = cx.app.tab(tab).map(|t| t.document())
        {
            let seed = self.seed(cx);
            let talk = self.talk(tab);
            talk.review = None;
            let language = cx.language.to_owned();
            talk.job = Some(design(document.snapshot(), brief, language, seed));
        }
    }

    /// The conversation, the newest at the bottom, and the open proposal below it.
    fn conversation(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>, tab: TabId) {
        let localize = cx.localize;
        let built = cx
            .app
            .tab(tab)
            .is_ok_and(|t| !spatial::objects(&t.document().snapshot(), types::WALL).is_empty());
        let examples: &[Message] = if !selected(cx).is_empty() {
            &SELECTION_EXAMPLES
        } else if built {
            &BUILDING_EXAMPLES
        } else {
            &EMPTY_EXAMPLES
        };
        let mut example = None;
        let mut connect = false;
        // The plan of a proposal is drawn after its answer and must not push the answer away.
        let follow = self.talk(tab).review.as_ref().is_none_or(Review::is_design);
        ScrollArea::vertical()
            .id_salt("archbuilder-assist")
            .auto_shrink(false)
            // In a low dock it would else lie over the buttons of the proposal.
            .min_scrolled_height(0.0)
            .stick_to_bottom(follow)
            .show(ui, |ui| {
                kit::padded(ui, |ui| {
                    let talk = self.talk(tab);
                    if talk.lines.is_empty() && talk.job.is_none() {
                        kit::note(ui, &say(localize, &EMPTY, &[]));
                        ui.add_space(tokens(ui).metrics.spacing);
                        for message in examples {
                            let text = say(localize, message, &[]);
                            if kit::chip(ui, &text).clicked() {
                                example = Some(text);
                            }
                        }
                    }
                    let asked = talk.lines.iter().rposition(|l| l.who == Who::Person);
                    let mut asked_at = None;
                    for (index, said) in talk.lines.iter().enumerate() {
                        let shown = ui.push_id(index, |ui| line(ui, cx, said));
                        connect |= shown.inner;
                        if Some(index) == asked && index + 1 < talk.lines.len() {
                            asked_at = Some(shown.response.rect);
                        }
                    }
                    if let Some(job) = &talk.job {
                        ui.add_space(tokens(ui).metrics.margin);
                        job.show(ui, localize);
                    } else if let Some(review) = &mut talk.review
                        && !review.is_design()
                    {
                        let t = tokens(ui);
                        ui.add_space(t.metrics.margin);
                        let block = egui::Frame::new()
                            .stroke(hairline(&t))
                            .corner_radius(t.metrics.radius_control)
                            .inner_margin(t.metrics.margin);
                        block.show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            review.details(ui, cx);
                        });
                    }
                    if std::mem::take(&mut talk.scroll) {
                        // An open proposal stands under the answer and is often higher than the panel.
                        match asked_at.filter(|_| talk.job.is_none() && talk.review.is_some()) {
                            Some(rect) => ui.scroll_to_rect(rect, Some(Align::TOP)),
                            None => ui.scroll_to_cursor(Some(Align::BOTTOM)),
                        }
                    }
                })
            });
        self.settings_open |= connect;
        if let Some(text) = example {
            self.send(tab, cx, text);
        }
    }

    /// The decision on the open proposal, the scope and the field to write in.
    #[allow(clippy::too_many_lines, reason = "the decision and one composed field")]
    fn input(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>, tab: TabId) {
        let localize = cx.localize;
        let talk = self.talk(tab);
        let busy = talk.job.is_some();
        let designed = talk.review.as_ref().is_some_and(Review::is_design);
        if designed || talk.options.is_some() {
            if talk.hidden
                && kit::action(ui, "eye", &say(localize, &SHOW_DESIGN, &[]), true).clicked()
            {
                talk.hidden = false;
            }
        } else if let Some(review) = &mut talk.review
            && let Some(verdict) = review.decide(ui, cx, tab)
        {
            talk.settle(&verdict, cx, tab);
        }
        let snapshot = cx.app.tab(tab).ok().map(|t| t.document().snapshot());
        let storey = snapshot.and_then(|s| active_storey(tab, &s));
        let picked = selected(cx).len();
        if (self.scope == Scope::Selection && picked == 0)
            || (self.scope == Scope::Storey && storey.is_none())
        {
            self.scope = Scope::All;
        }
        let name = |scope: Scope| match scope {
            Scope::All => say(localize, &SCOPE_ALL, &[]),
            Scope::Selection => say(localize, &SCOPE_SELECTION, &[("count", count(picked))]),
            Scope::Storey => say(localize, &SCOPE_STOREY, &[]),
        };
        let field = egui::Id::unique("archbuilder-assist-question");
        // Enter sends; with Shift the field takes it as a new line. The keys of the event count:
        // Shift can be up again when the frame is drawn.
        let entered = ui.memory(|m| m.has_focus(field))
            && ui.input_mut(|i| {
                let before = i.events.len();
                i.events.retain(|event| {
                !matches!(event, egui::Event::Key { key: Key::Enter, pressed: true, modifiers, .. }
                        if modifiers.is_none())
            });
                i.events.len() < before
            });
        let mut sent = false;
        let ready = !busy && !self.question.trim().is_empty();
        // One field: the question over the scope and the button that sends it.
        let t = tokens(ui);
        let m = &t.metrics;
        let outline = if ui.memory(|m| m.has_focus(field)) {
            egui::Stroke::new(m.focus_stroke, t.colors.focus)
        } else {
            egui::Stroke::new(m.stroke, t.colors.border)
        };
        let frame = egui::Frame::new()
            .fill(t.colors.field)
            .corner_radius(m.radius_control)
            .inner_margin(m.spacing);
        let composed = frame.show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("archbuilder-assist-question")
                .max_height(m.row_height * 4.0)
                .show(ui, |ui| {
                    ui.add(
                        TextEdit::multiline(&mut self.question)
                            .id(field)
                            .frame(egui::Frame::new().inner_margin(m.spacing))
                            .hint_text(say(localize, &ASK_EXAMPLE, &[]))
                            .return_key(egui::KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
                            .desired_rows(2)
                            .desired_width(f32::INFINITY),
                    );
                });
            kit::line_with(
                ui,
                |ui| {
                    sent = kit::primary(ui, &say(localize, &SEND, &[]), ready).clicked()
                        || (entered && ready);
                },
                |ui| {
                    let label = say(localize, &SCOPE, &[]);
                    kit::combo("archbuilder-assist-scope")
                        .width(ui.available_width().min(m.row_height * 7.0))
                        .selected_text(name(self.scope))
                        .show_ui(ui, |ui| {
                            for (scope, there) in [
                                (Scope::All, true),
                                (Scope::Selection, picked > 0),
                                (Scope::Storey, storey.is_some()),
                            ] {
                                if there {
                                    ui.selectable_value(&mut self.scope, scope, name(scope));
                                }
                            }
                        })
                        .response
                        .on_hover_text(label);
                },
            );
        });
        ui.painter().rect_stroke(
            composed.response.rect,
            m.radius_control,
            outline,
            egui::StrokeKind::Inside,
        );
        if sent {
            let text = std::mem::take(&mut self.question).trim().to_owned();
            self.send(tab, cx, text);
            ui.memory_mut(|m| m.request_focus(field));
        }
    }
}

impl Panel for AssistPanel {
    fn flush(&self) -> bool {
        true
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let localize = cx.localize;
        self.talks.retain(|(tab, _)| cx.app.tab(*tab).is_ok());
        if let Some(tab) = cx.tab {
            self.talk(tab);
        }
        let data = crate::data_dir();
        let registry = &cx.app.product().headless().registry;
        for (tab, talk) in &mut self.talks {
            let Ok(open) = cx.app.tab(*tab) else { continue };
            talk.keep(&data, open.path(), localize);
            talk.listen(localize, registry, open.document());
            if talk.sample
                && talk.job.is_none()
                && let Some(review) = talk.review.as_mut()
            {
                talk.sample = false;
                talk.hidden = true;
                if let Some(verdict) = review.apply_all(cx, *tab) {
                    talk.settle(&verdict, cx, *tab);
                }
            }
            let review = talk.review.as_mut();
            if let Some(verdict) = review.and_then(|r| r.advance(ui, cx, *tab)) {
                talk.settle(&verdict, cx, *tab);
            }
            talk.keep(&data, open.path(), localize);
        }
        if let Some(tab) = cx.tab {
            self.window(ui, cx, tab);
            self.designing |= crate::chrome::take_design_request();
            if let Some(label) = crate::chrome::take_sample_request() {
                let text = localize.message(label, &[]).unwrap_or_default();
                let reading = read("", cx.language);
                self.start_design(tab, cx, text, reading, sample_house());
                self.talk(tab).sample = true;
            }
            self.design_form(ui, cx, tab);
            self.trace_form(ui, cx, tab);
        }
        if self.settings_open {
            kit::header(
                ui,
                |_| {},
                |ui| {
                    let back = kit::action(ui, "chevron-left", &say(localize, &BACK, &[]), true);
                    if back.clicked() {
                        self.settings_open = false;
                    }
                },
            );
        } else if let Some(tab) = cx.tab {
            let (mut settings, mut fresh, mut form) = (false, false, false);
            let idle = self.talk(tab).job.is_none();
            kit::header(
                ui,
                |ui| {
                    settings =
                        kit::tool(ui, "settings", &say(localize, &SETTINGS, &[]), true).clicked();
                    fresh = kit::tool(ui, "new", &say(localize, &NEW_TALK, &[]), idle).clicked();
                },
                |ui| {
                    let label = say(localize, &DESIGN_FORM, &[]);
                    form = kit::action(ui, "mass-build", &label, true).clicked();
                },
            );
            self.designing |= form;
            self.settings_open = settings;
            if fresh {
                let talk = self.talk(tab);
                *talk = Talk {
                    file: talk.file.take(),
                    dirty: true,
                    ..Talk::default()
                };
            }
        }
        if self.settings_open {
            ScrollArea::vertical()
                .id_salt("archbuilder-assist-settings")
                .auto_shrink(false)
                .show(ui, |ui| self.settings.show(ui, cx));
            return;
        }
        let Some(tab) = cx.tab else { return };
        egui::Panel::bottom("archbuilder-assist-input")
            .resizable(false)
            .frame(egui::Frame::new().inner_margin(tokens(ui).metrics.margin))
            .show(ui, |ui| self.input(ui, cx, tab));
        self.conversation(ui, cx, tab);
    }
}

#[cfg(test)]
mod tests {
    use archbuilder_assist::agent::design::from_brief;
    use archbuilder_assist::agent::sentence::brief_from_text;

    use super::*;

    #[test]
    fn every_example_works_without_a_model() {
        let registry = archbuilder_commands::registry().unwrap();
        let empty = Snapshot::empty(Arc::new(archbuilder_commands::types().unwrap()));
        let brief = brief_from_text("120 m² house", "en");
        let house = from_brief(&registry, &empty, &brief, "en", 1, &Cancel::new(), None)
            .unwrap()
            .preview
            .unwrap();
        let window = spatial::objects(&house, types::WINDOW)[0].id;
        for language in ["en-US", "tr-TR"] {
            let localizer = crate::localizer(&[language.to_owned()]).unwrap();
            for message in &EMPTY_EXAMPLES {
                let text = say(&localizer, message, &[]);
                assert_eq!(
                    route(&text, language, false, false),
                    Route::Design,
                    "{text}"
                );
            }
            for message in BUILDING_EXAMPLES.iter().chain(&SELECTION_EXAMPLES) {
                let text = say(&localizer, message, &[]);
                assert_eq!(route(&text, language, true, false), Route::Edit, "{text}");
                let task = Task {
                    text: &text,
                    snapshot: &house,
                    selection: &[window],
                    reach: Reach::default(),
                    language,
                    seed: 1,
                    earlier: None,
                };
                let mut conversation = Conversation::default();
                let done = edit_without_model(
                    &registry,
                    &mut conversation,
                    &task,
                    &Cancel::new(),
                    &mut |_| {},
                )
                .unwrap()
                .unwrap_or_else(|| panic!("{text}: not read"));
                assert!(!done.answer.is_empty(), "{text}");
            }
        }
    }

    /// A project with the applied design of `brief`, and the conversation about it.
    fn designed(brief: &Brief) -> (Registry, Document, Talk) {
        use arc_command::{Permission, Session, Surface};
        use archbuilder_assist::agent::{ApplyOptions, apply};

        let registry = archbuilder_commands::registry().unwrap();
        let document = Document::open(
            Snapshot::empty(Arc::new(archbuilder_commands::types().unwrap())),
            Arc::new(arc_doc::graph::Evaluators::new()),
            arc_doc::DocumentConfig::default(),
        )
        .unwrap();
        archbuilder_commands::install(&document);
        let (empty, cancel) = (document.snapshot(), Cancel::new());
        let made = from_brief(&registry, &empty, brief, "tr", 1, &cancel, None).unwrap();
        let session = Session::new(Surface::Ui, [Permission::Read, Permission::Edit]);
        let options = ApplyOptions {
            group: "assist",
            only: None,
            review_set: None,
            cancel,
        };
        let mut talk = Talk::default();
        talk.conversation.designed(&made);
        let proposal = made.proposal.unwrap();
        let applied = apply(&registry, &document, &session, &proposal, &options).unwrap();
        talk.conversation
            .applied(&proposal, applied.undo.as_ref(), "applied");
        (registry, document, talk)
    }

    /// Answers `text` as the panel does, without a model.
    fn ask(talk: &mut Talk, registry: &Registry, document: &Document, text: &'static str) {
        let localizer = crate::localizer(&["tr-TR".to_owned()]).unwrap();
        talk.conversation.look_at(document);
        let (snapshot, mut conversation) = (document.snapshot(), talk.conversation.clone());
        let earlier = talk.hold_proposal();
        talk.job = Some(Job::start(move |send, cancel| {
            let registry = archbuilder_commands::registry().unwrap();
            let task = Task {
                text,
                snapshot: &snapshot,
                selection: &[],
                reach: Reach::default(),
                language: "tr",
                seed: 2,
                earlier: earlier.as_ref(),
            };
            let done = edit_without_model(&registry, &mut conversation, &task, cancel, &mut |_| {});
            let done = Box::new(done.map(Option::unwrap));
            let _ = send.send(News::Done(
                done,
                Some(Box::new(conversation)),
                Vec::new(),
                Vec::new(),
            ));
        }));
        while talk.job.is_some() {
            talk.listen(&localizer, registry, document);
            std::thread::yield_now();
        }
    }

    fn walls(document: &Document) -> usize {
        spatial::objects(&document.snapshot(), types::WALL).len()
    }

    #[test]
    fn a_sentence_takes_the_applied_change_back_in_the_document() {
        let brief = brief_from_text("120 m² house", "en");
        let (registry, document, mut talk) = designed(&brief);
        assert!(walls(&document) > 0);
        ask(
            &mut talk,
            &registry,
            &document,
            "geri al, eskisi daha iyiydi",
        );
        assert_eq!(walls(&document), 0);
        assert!(talk.review.is_none());
        let said: Vec<&str> = talk.lines.iter().map(|l| l.text.as_str()).collect();
        assert!(
            said.last().is_some_and(|l| l.contains("Yinele")),
            "{said:?}"
        );
    }

    #[test]
    fn what_was_taken_back_for_a_discarded_design_comes_back() {
        let localizer = crate::localizer(&["tr-TR".to_owned()]).unwrap();
        let brief = Brief {
            parts: Some(Vec::new()),
            furnished: Some(false),
            ..brief_from_text("zeminde bir dükkan, üstünde 2 katta 4 daire", "tr")
        };
        let (registry, document, mut talk) = designed(&brief);
        let there = walls(&document);
        let last = |talk: &Talk| talk.lines.last().unwrap().text.clone();
        // Each proposal takes the place of the one before; the building is back without them.
        for text in ["iki dükkan yapabilir misin?", "4 yerine 6 daire olsun"] {
            ask(&mut talk, &registry, &document, text);
            assert!(talk.review.as_ref().is_some_and(Review::is_design));
            assert_eq!(walls(&document), 0, "{text}");
        }
        talk.leave_proposal(&document, &localizer);
        assert_eq!(walls(&document), there);
        assert!(last(&talk).contains("yeniden modelde"), "{}", last(&talk));

        // The conversation can take it back again. What the person does then is not lost.
        ask(
            &mut talk,
            &registry,
            &document,
            "iki dükkan yapabilir misin?",
        );
        assert_eq!(walls(&document), 0);
        document.redo().wait().unwrap();
        document.undo().wait().unwrap();
        let changed = document.snapshot().revision();
        talk.leave_proposal(&document, &localizer);
        assert_eq!(document.snapshot().revision(), changed);
        assert!(last(&talk).contains("getirilmedi"), "{}", last(&talk));
    }
}
