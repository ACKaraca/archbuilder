//! The assistant: a model that works on a copy of the document with a fixed set of tools.
//!
//! [`Agent::run`] sends a request to a [`Provider`], runs the tools the model calls and returns an
//! [`Outcome`]: an answer, and a [`Proposal`] when something would change. The document itself is
//! untouched until a person has [`apply`] run the proposal. What the model may do is decided in
//! `policy` and in [`Reach`], not in the instructions.

mod closing;
pub mod codes;
pub mod design;
mod edit;
pub mod furnishing;
mod history;
pub mod log;
pub mod offline;
pub mod policy;
pub mod query;
pub mod sentence;
pub mod texts;
pub mod tools;
pub mod traced;
mod walk;
pub mod work;

use std::collections::{BTreeMap, BTreeSet};

use arc_base::{Cancel, ObjectId, Result};
use arc_command::Registry;
use arc_doc::Snapshot;
use serde::Serialize;
use serde_json::Value;

use crate::provider::{Message, Provider, Reply, Request, Stop, ToolResult, Usage};
use archbuilder_model::spatial;
use design::Design;
use history::History;
pub use history::{UndoStep, Undone};
use policy::Known;
use tools::{Citation, MAX_ANSWER, Step, Toolbox, problems};
use work::Workspace;
pub use work::{
    Applied, ApplyOptions, Applying, Call, Proposal, Reach, Touched, apply, review_set,
};

/// The instructions of the assistant.
const PROMPT: &str = include_str!("prompt.md");

/// Where a run ends by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    /// The turns of the model.
    pub turns: u32,
    /// The tool calls.
    pub tool_calls: u32,
    /// The tokens read and written.
    pub tokens: u64,
    /// The objects a proposal touches.
    pub objects: usize,
    /// How often a finished proposal with new errors goes back to the model.
    pub revisions: u32,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            turns: 60,
            tool_calls: 200,
            tokens: 1_500_000,
            objects: 50_000,
            revisions: 3,
        }
    }
}

/// Why a run ended before the model was done.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stopped {
    /// The most turns.
    Turns,
    /// The most tool calls.
    ToolCalls,
    /// The most tokens.
    Tokens,
    /// The answer was cut at its length limit.
    Length,
    /// The provider declined to answer.
    Refused,
    /// Another reason the provider gave.
    Other(String),
}

/// What happens during a run.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A piece of the answer.
    Text(String),
    /// A tool starts.
    Tool {
        /// Its name.
        name: String,
        /// Its input.
        input: Value,
    },
    /// The tool is done.
    Result {
        /// Its name.
        name: String,
        /// Whether it worked.
        ok: bool,
    },
    /// The tokens so far.
    Usage(Usage),
}

/// The conversation with the model. It only grows, except that a request that failed leaves no
/// trace.
#[derive(Debug, Clone, Default)]
pub struct Conversation {
    messages: Vec<Message>,
    known: Known,
    notes: Vec<String>,
    /// What the answers without a model need of the ones before.
    offline: offline::Memory,
    /// Its applied proposals.
    history: History,
    /// The brief of the last design and its walls.
    designed: Option<(crate::Brief, BTreeSet<ObjectId>)>,
    /// What was taken back for the open proposal.
    taken: Option<history::Taken>,
    /// What the last run used and sent, also when it failed.
    pub last: Trace,
}

impl Conversation {
    /// Tells the model with the next request what became of its last proposal.
    pub fn note(&mut self, text: impl Into<String>) {
        self.notes.push(text.into());
    }

    /// Whether nothing was said yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }
}

/// A request with the state it is about.
pub struct Task<'a> {
    /// What the person wrote.
    pub text: &'a str,
    /// The document.
    pub snapshot: &'a Snapshot,
    /// The selected objects.
    pub selection: &'a [ObjectId],
    /// What may be changed; the number of objects comes from the budget.
    pub reach: Reach,
    /// The interface language (`en`, `tr`), in which new objects are named when the project has
    /// none yet.
    pub language: &'a str,
    /// The seed of new identifiers.
    pub seed: u64,
    /// The last proposal when it is still open: the run goes on from it, and the new proposal
    /// holds its changes and the new ones.
    pub earlier: Option<&'a Proposal>,
}

/// What a run gave.
#[derive(Debug, Clone, Serialize)]
pub struct Outcome {
    /// The answer.
    pub answer: String,
    /// What the model assumed.
    pub assumptions: Vec<String>,
    /// The objects the answer is about.
    pub citations: Vec<Citation>,
    /// The changes, when there are any.
    pub proposal: Option<Proposal>,
    /// The problems of the model with the changes, as the tool `check` reports them.
    pub findings: Option<Value>,
    /// The building, when the run designed one.
    pub design: Option<Design>,
    /// The document as it would be with every change.
    #[serde(skip)]
    pub preview: Option<Snapshot>,
    /// The applied proposals the run took back; [`Conversation::take_back`] does it in the
    /// document.
    pub undone: Option<Undone>,
    /// Why the run ended early.
    pub stopped: Option<Stopped>,
    /// What it took.
    pub trace: Trace,
}

impl Outcome {
    fn empty() -> Self {
        Self {
            answer: String::new(),
            assumptions: Vec::new(),
            citations: Vec::new(),
            proposal: None,
            findings: None,
            design: None,
            preview: None,
            undone: None,
            stopped: None,
            trace: Trace::default(),
        }
    }
}

/// What a run used and sent.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Trace {
    /// The tokens.
    pub usage: Usage,
    /// The turns.
    pub turns: u32,
    /// How often each tool was called.
    pub tools: BTreeMap<String, u32>,
    /// The bytes of the request, the instructions and the tool answers.
    pub sent_bytes: usize,
}

/// Runs requests.
pub struct Agent<'a> {
    /// The model.
    pub provider: &'a dyn Provider,
    /// The commands.
    pub registry: &'a Registry,
    /// Where a run ends.
    pub budget: Budget,
}

/// The state of one run.
struct Run<'a, 'e> {
    toolbox: Toolbox<'a>,
    budget: Budget,
    outcome: Outcome,
    calls: u32,
    revisions: u32,
    request: &'a str,
    /// Whether the interface is in Turkish.
    turkish: bool,
    /// Why the last edit was refused, until one succeeds.
    refused: Option<String>,
    on: &'e mut dyn FnMut(Event),
}

impl Agent<'_> {
    /// The first request of a run as it would be sent.
    #[must_use]
    pub fn request(&self, conversation: &Conversation, task: &Task<'_>) -> Request {
        let mut messages = conversation.messages.clone();
        messages.push(Message::User(opening(conversation, task, true)));
        self.asking(messages)
    }

    fn asking(&self, messages: Vec<Message>) -> Request {
        Request {
            system: PROMPT.to_owned(),
            messages,
            tools: tools::all(),
        }
    }

    /// Runs a request to its end.
    ///
    /// # Errors
    /// The errors of the provider, `base.cancelled` when it was stopped, and the errors of making
    /// the copy. The conversation is then as it was before.
    pub fn run(
        &self,
        conversation: &mut Conversation,
        task: &Task<'_>,
        cancel: &Cancel,
        on: &mut dyn FnMut(Event),
    ) -> Result<Outcome> {
        let mark = conversation.messages.len();
        let mut known = conversation.known.clone();
        known.learn_text(task.text);
        let tools = |earlier| {
            let known = known.clone();
            toolbox(
                self.registry,
                task,
                earlier,
                self.budget.objects,
                known,
                cancel,
            )
        };
        let (mut toolbox, kept) = match tools(task.earlier) {
            // The document changed since the proposal was made: the run starts without it.
            Err(_) if task.earlier.is_some() && !cancel.is_cancelled() => (tools(None)?, false),
            made => (made?, true),
        };
        toolbox.applied = conversation.history.clone();
        let opening = opening(conversation, task, kept);
        let sent_bytes = opening.len() + PROMPT.len();
        let mut messages = conversation.messages.clone();
        messages.push(Message::User(opening));
        let mut request = self.asking(messages);
        let mut run = Run {
            toolbox,
            budget: self.budget,
            outcome: Outcome {
                trace: Trace {
                    sent_bytes,
                    ..Trace::default()
                },
                ..Outcome::empty()
            },
            calls: 0,
            revisions: 0,
            request: task.text,
            turkish: task.language.starts_with("tr"),
            refused: None,
            on,
        };
        let done = self.turns(&mut run, &mut request, cancel);
        conversation.last = run.outcome.trace.clone();
        done?;
        // A declined request is not kept: the provider would decline the next one as well.
        if matches!(
            run.outcome.stopped,
            Some(Stopped::Refused | Stopped::Other(_))
        ) {
            request.messages.truncate(mark);
        }
        conversation.messages = request.messages;
        conversation.known = std::mem::take(&mut run.toolbox.known);
        conversation.notes.clear();
        if let Some(stopped) = &run.outcome.stopped {
            conversation.note(format!("The run before was stopped early: {stopped:?}."));
        }
        Ok(run.finish())
    }

    /// Takes turns until the model is done or the budget is spent.
    fn turns(&self, run: &mut Run<'_, '_>, request: &mut Request, cancel: &Cancel) -> Result<()> {
        while run.outcome.stopped.is_none() && run.toolbox.finished.is_none() {
            if let Some(limit) = run.spent() {
                run.outcome.stopped = Some(limit);
                break;
            }
            let reply = self.provider.complete(request, cancel, &mut |text| {
                (run.on)(Event::Text(text.to_owned()));
            })?;
            if !run.turn(reply, &mut request.messages, cancel)? {
                break;
            }
        }
        Ok(())
    }
}

/// The tools on a fresh copy of the document of `task` with the changes of `earlier`.
fn toolbox<'a>(
    registry: &'a Registry,
    task: &Task<'a>,
    earlier: Option<&'a Proposal>,
    objects: usize,
    known: Known,
    cancel: &Cancel,
) -> Result<Toolbox<'a>> {
    // The commands of the open proposal run again in the language they ran in.
    // Else new objects are named as those of the project are, whoever asks.
    let language = earlier.map_or_else(
        || spatial::language(task.snapshot).unwrap_or(task.language),
        |p| &p.language,
    );
    let session = work::session(language)?;
    let mut workspace = Workspace::new(task.snapshot, task.seed)?;
    let mut steps = Vec::new();
    if let Some(earlier) = earlier {
        workspace.replay(registry, &session, earlier, cancel)?;
        let initial = workspace.calls.iter().take_while(|c| c.initial).count();
        if initial < workspace.calls.len() {
            steps.push(Step {
                before: initial,
                tool: "the last proposal".to_owned(),
                done: Vec::new(),
            });
        }
    }
    Ok(Toolbox {
        registry,
        session,
        workspace,
        reach: Reach {
            objects,
            ..task.reach.clone()
        },
        selection: task.selection.to_vec(),
        cancel: cancel.clone(),
        known,
        found: BTreeMap::new(),
        language,
        design: None,
        steps,
        finished: None,
        across_dwellings: false,
        keep: Vec::new(),
        applied: History::default(),
        undone: 0,
    })
}

/// What a tool answered: its result, or the sentence that says what was wrong.
pub type Answer = std::result::Result<Value, String>;

/// Runs tools by name without a model, as a script or a test does. A refused call is an answer and
/// the next one still runs. Coordinates written in the text of `task` or in an earlier answer may
/// be used, as with a model.
///
/// # Errors
/// The errors of making the copy and of the earlier proposal; `base.cancelled`.
pub fn run_tools(
    registry: &Registry,
    task: &Task<'_>,
    calls: &[(String, Value)],
    cancel: &Cancel,
) -> Result<(Vec<Answer>, Outcome)> {
    let mut known = Known::default();
    known.learn_text(task.text);
    let objects = Budget::default().objects;
    let toolbox = toolbox(registry, task, task.earlier, objects, known, cancel)?;
    let mut run = Run {
        toolbox,
        budget: Budget::default(),
        outcome: Outcome::empty(),
        calls: 0,
        revisions: 0,
        request: task.text,
        turkish: task.language.starts_with("tr"),
        refused: None,
        on: &mut |_| {},
    };
    let mut answers = Vec::with_capacity(calls.len());
    for (name, input) in calls {
        cancel.check()?;
        answers.push(run.call(name, input));
    }
    Ok((answers, run.finish()))
}

/// The request with the state the model has to know.
/// `kept` says whether the open proposal of `task` is in the working copy.
fn opening(conversation: &Conversation, task: &Task<'_>, kept: bool) -> String {
    let mut facts = conversation.notes.clone();
    match task.earlier {
        Some(earlier) if kept => facts.push(format!(
            "The last proposal is still open: its {} changes are in the working copy, and the \
             next proposal holds them and what you change now. When the person wants something \
             else in its place, `take_back` removes them.",
            earlier.items.len()
        )),
        Some(_) => facts.push(
            "The last proposal was not applied and does not fit the model any more; the working \
             copy is without it."
                .to_owned(),
        ),
        None => {}
    }
    facts.push(format!(
        "Revision {} of the model is open; the working copy starts from it.",
        task.snapshot.revision()
    ));
    // The tools and the names in the model are partly English, which small models slide into.
    let language = if task.language == "tr" {
        "Turkish"
    } else {
        "English"
    };
    facts.push(format!(
        "The interface is in {language}. The answer, the summary, the assumptions and the labels \
         of citations are in the language the person writes in."
    ));
    if !task.selection.is_empty() {
        facts.push(format!(
            "{} objects are selected; `selection` names them in `within` and `$found`.",
            task.selection.len()
        ));
    }
    if let Some(scope) = &task.reach.scope {
        facts.push(format!(
            "Only {} objects and what stands on them may change; other changes are refused.",
            scope.len()
        ));
    }
    if !task.reach.protected.is_empty() {
        facts.push(format!(
            "{} objects are protected; changes to them are refused.",
            task.reach.protected.len()
        ));
    }
    format!(
        "<state>\n{}\n</state>\n\n{}",
        facts.join("\n"),
        task.text.trim()
    )
}

/// The problems of the working copy, compared with the document.
fn findings_of(workspace: &Workspace) -> Value {
    problems(workspace.base(), &workspace.snapshot())
}

/// The answer as text, cut when it is too long.
fn cut(answer: &Value) -> String {
    let mut text = answer.to_string();
    if text.len() > MAX_ANSWER {
        let mut at = MAX_ANSWER;
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        text.truncate(at);
        text.push_str("\n[cut: the answer was longer; ask for less]");
    }
    text
}

impl Run<'_, '_> {
    fn spent(&self) -> Option<Stopped> {
        if self.outcome.trace.turns >= self.budget.turns {
            Some(Stopped::Turns)
        } else if self.calls >= self.budget.tool_calls {
            Some(Stopped::ToolCalls)
        } else if self.outcome.trace.usage.total() >= self.budget.tokens {
            Some(Stopped::Tokens)
        } else {
            None
        }
    }

    /// Takes a reply in and runs its tools. False when the model is done.
    fn turn(&mut self, reply: Reply, messages: &mut Vec<Message>, cancel: &Cancel) -> Result<bool> {
        self.outcome.trace.turns += 1;
        self.outcome.trace.usage.add(reply.usage);
        (self.on)(Event::Usage(self.outcome.trace.usage));
        match &reply.stop {
            Stop::Refused => self.outcome.stopped = Some(Stopped::Refused),
            Stop::Other(reason) => self.outcome.stopped = Some(Stopped::Other(reason.clone())),
            Stop::Length => self.outcome.stopped = Some(Stopped::Length),
            Stop::Done | Stop::Tools => {}
        }
        if matches!(reply.stop, Stop::Refused | Stop::Other(_)) {
            return Ok(false);
        }
        if !reply.text.trim().is_empty() {
            self.outcome.answer.clone_from(&reply.text);
        }
        let runs = reply.stop == Stop::Tools;
        let calls = reply.calls.clone();
        messages.push(Message::Assistant(reply));
        if calls.is_empty() {
            return Ok(false);
        }
        let mut results = Vec::with_capacity(calls.len());
        for call in &calls {
            cancel.check()?;
            let answer = if !runs {
                Err("not run: the turn was cut at the length limit".to_owned())
            } else if let Some(reason) = &call.malformed {
                Err(reason.clone())
            } else if self.toolbox.finished.is_some() {
                Err("not run: the work was finished before".to_owned())
            } else if self.calls >= self.budget.tool_calls {
                Err("not run: no tool calls are left".to_owned())
            } else {
                self.call(&call.name, &call.input)
            };
            cancel.check()?;
            let (content, is_error) = match answer {
                Ok(value) => (cut(&value), false),
                Err(text) => (cut(&Value::String(text)), true),
            };
            self.outcome.trace.sent_bytes += content.len();
            results.push(ToolResult {
                id: call.id.clone(),
                content,
                is_error,
            });
        }
        messages.push(Message::Results(results));
        Ok(true)
    }

    fn call(&mut self, name: &str, input: &Value) -> std::result::Result<Value, String> {
        self.calls += 1;
        *self.outcome.trace.tools.entry(name.to_owned()).or_default() += 1;
        (self.on)(Event::Tool {
            name: name.to_owned(),
            input: input.clone(),
        });
        let steps = self.toolbox.workspace.calls.len();
        let mut answer = self.toolbox.call(name, input);
        match &answer {
            Err(reason) if tools::edits(name) => self.refused = Some(reason.clone()),
            Ok(_) if self.toolbox.workspace.calls.len() != steps => self.refused = None,
            _ => {}
        }
        // A proposal that breaks the model goes back a few times before a person sees it.
        if self.toolbox.finished.is_some()
            && !self.toolbox.workspace.calls.is_empty()
            && self.revisions < self.budget.revisions
        {
            let found = findings_of(&self.toolbox.workspace);
            if found["new_errors"].as_u64().unwrap_or(0) > 0 {
                self.revisions += 1;
                self.toolbox.finished = None;
                answer = Err(format!(
                    "the changes cause new errors; correct them or take them back, then finish: {}",
                    found["problems"]
                ));
            }
        }
        (self.on)(Event::Result {
            name: name.to_owned(),
            ok: answer.is_ok(),
        });
        answer
    }

    fn finish(mut self) -> Outcome {
        self.outcome.proposal = self.toolbox.workspace.proposal(self.toolbox.language);
        self.outcome.undone = (self.toolbox.undone > 0).then(|| Undone {
            steps: self.toolbox.undone,
            base: self.toolbox.workspace.base().clone(),
        });
        if self.outcome.proposal.is_some() {
            self.outcome.design = self.toolbox.design.take();
            self.outcome.preview = Some(self.toolbox.workspace.snapshot());
            self.outcome.findings = Some(findings_of(&self.toolbox.workspace));
        }
        // The last text of a run that was cut is a sentence from the middle of the work.
        let limit = matches!(
            self.outcome.stopped,
            Some(Stopped::Turns | Stopped::ToolCalls | Stopped::Tokens)
        );
        if limit && self.toolbox.finished.is_none() {
            self.outcome.answer = closing::cut_short(
                &self.toolbox,
                self.turkish,
                self.request,
                self.refused.as_deref(),
            );
        }
        if let Some(end) = self.toolbox.finished {
            self.outcome.answer = end.summary;
            self.outcome.assumptions = end.assumptions;
            self.outcome.citations = end.citations;
        }
        self.outcome
    }
}
