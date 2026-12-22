//! The assistance panel: a building from a sentence or from nothing, a conversation with a
//! connected model about the open document, and the settings of the provider.
//!
//! Requests run on a thread of their own ([`Job`]) against a snapshot. What comes back is a
//! proposal that a person reviews ([`review::Review`]); only Apply changes the document, as one
//! undo step.

mod form;
mod review;
mod settings;

use std::error::Error as _;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use arc_app::application::TabId;
use arc_app::shell::{Panel, PanelContext};
use arc_base::error::Value;
use arc_base::{Cancel, Error, ObjectId, Result};
use arc_doc::Snapshot;
use arc_ui::Localize;
use arc_ui::egui::{self, RichText, ScrollArea, TextEdit, Ui};
use arc_ui::quantity::error_text;
use archbuilder_assist::Brief;
use archbuilder_assist::agent::design::from_brief;
use archbuilder_assist::agent::log::Entry;
use archbuilder_assist::agent::sentence::{Reading, read};
use archbuilder_assist::agent::{
    Agent, Budget, Conversation, Event, Outcome, Reach, Stopped, Task,
};
use archbuilder_assist::provider::http::{Http, Timeouts};
use archbuilder_assist::provider::{Client, Provider, ProviderConfig};

use form::{Form, Options};
use review::{Review, Verdict};
pub use settings::register;

/// A message of the application.
struct Message {
    message_id: &'static str,
}

const TAB_DESIGN: Message = Message {
    message_id: "ab-assist-tab-design",
};
const TAB_CHAT: Message = Message {
    message_id: "ab-assist-tab-chat",
};
const TAB_SETTINGS: Message = Message {
    message_id: "ab-assist-tab-settings",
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
const NO_MODEL: Message = Message {
    message_id: "ab-assist-no-model",
};
const CONNECT: Message = Message {
    message_id: "ab-assist-connect",
};
const ONLY_SELECTION: Message = Message {
    message_id: "ab-assist-only-selection",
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
const YOU: Message = Message {
    message_id: "ab-assist-you",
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
const LOG_FAILED: Message = Message {
    message_id: "ab-assist-log-failed",
};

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
    /// The end, with the conversation it went on with.
    Done(Box<Result<Outcome>>, Option<Conversation>),
    /// The log could not be written.
    LogFailed,
}

/// A request on its thread. Dropping it stops the request.
struct Job {
    news: Receiver<News>,
    cancel: Cancel,
    progress: Option<(usize, usize)>,
    /// The tool that runs, for the working line.
    tool: Option<String>,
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
            tool: None,
            tokens: 0,
        }
    }
}

impl Job {
    /// What runs, how far it is, and the button that stops it.
    fn show(&self, ui: &mut Ui, localize: &dyn Localize) {
        ui.horizontal_wrapped(|ui| {
            ui.spinner();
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
            if let Some(tool) = &self.tool {
                ui.weak(tool.replace('_', " "));
            }
            if ui.button(say(localize, &STOP, &[])).clicked() {
                self.cancel.cancel();
            }
        });
        // shortcut: draws every frame while a job runs, because the event loop has no timed
        // repaint; when it gets one, ask for ten frames a second.
        ui.ctx().request_repaint();
    }
}

/// Who said a line of the conversation.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Who {
    Person,
    Assistant,
    /// The application: what became of a request or a proposal.
    Note,
}

/// What belongs to one document.
#[derive(Default)]
struct Talk {
    conversation: Conversation,
    lines: Vec<(Who, String)>,
    job: Option<Job>,
    review: Option<Review>,
    /// The layouts to choose from.
    options: Option<Options>,
    /// What was read from the sentence of the design.
    reading: Option<Reading>,
    /// Whether the window of a designed building was closed without a decision.
    hidden: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Design,
    Chat,
    Settings,
}

/// The panel.
pub struct AssistPanel {
    page: Page,
    /// What to design; empty for the usual house.
    sentence: String,
    form: Form,
    /// The request being written.
    question: String,
    only_selection: bool,
    talks: Vec<(TabId, Talk)>,
    settings: settings::Form,
    /// Gives every request other identifiers.
    asked: u64,
}

impl Default for AssistPanel {
    fn default() -> Self {
        Self {
            page: Page::Design,
            sentence: String::new(),
            form: Form::default(),
            question: String::new(),
            only_selection: false,
            talks: Vec::new(),
            settings: settings::Form::default(),
            asked: 0,
        }
    }
}

/// Which words of the sentence are in the design, and which are not.
fn understood(ui: &mut Ui, cx: &PanelContext<'_>, reading: &Reading, usual: bool) {
    let list = |words: &[String]| [("words", Value::from(words.join(" · ")))];
    if !reading.understood.is_empty() {
        let line = say(cx.localize, &UNDERSTOOD, &list(&reading.understood));
        ui.colored_label(cx.colors.info, line);
    }
    if !reading.ignored.is_empty() {
        let line = say(cx.localize, &NOT_UNDERSTOOD, &list(&reading.ignored));
        ui.colored_label(cx.colors.warning, line);
        if reading.understood.is_empty() && usual {
            ui.colored_label(cx.colors.warning, say(cx.localize, &USUAL_HOUSE, &[]));
        }
    }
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
    clock: Arc<dyn arc_command::Clock>,
    /// The log and whether it holds the texts.
    log: Option<(std::path::PathBuf, bool)>,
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
        let _ = send.send(News::Done(Box::new(done), Some(self.conversation)));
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
        };
        agent.run(&mut self.conversation, &task, cancel, &mut |event| {
            let _ = send.send(News::Event(event));
        })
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
        let _ = send.send(News::Done(Box::new(outcome), None));
    })
}

impl Talk {
    /// Takes in what the job sent.
    fn listen(&mut self, localize: &dyn Localize) {
        let Some(job) = &mut self.job else { return };
        loop {
            match job.news.try_recv() {
                Ok(News::Progress(done, all)) => job.progress = Some((done, all)),
                Ok(News::Event(Event::Text(text))) => match self.lines.last_mut() {
                    Some((Who::Assistant, line)) => line.push_str(&text),
                    _ => self.lines.push((Who::Assistant, text)),
                },
                Ok(News::Event(Event::Tool { name, .. })) => {
                    // Text after a tool is a new paragraph.
                    if let Some((Who::Assistant, line)) = self.lines.last_mut()
                        && !line.ends_with('\n')
                    {
                        line.push('\n');
                    }
                    job.tool = Some(name);
                }
                Ok(News::Event(Event::Result { .. })) => job.tool = None,
                Ok(News::Event(Event::Usage(usage))) => job.tokens = usage.total(),
                Ok(News::LogFailed) => {
                    self.lines
                        .push((Who::Note, say(localize, &LOG_FAILED, &[])));
                }
                Ok(News::Done(done, conversation)) => {
                    if let Some(conversation) = conversation {
                        self.conversation = conversation;
                    }
                    self.job = None;
                    self.done(*done, localize);
                    return;
                }
                Err(TryRecvError::Empty) => return,
                // The thread ended without an answer.
                Err(TryRecvError::Disconnected) => {
                    self.job = None;
                    self.lines.push((Who::Note, say(localize, &EARLY, &[])));
                    return;
                }
            }
        }
    }

    /// Notes what became of the proposal.
    fn settle(&mut self, verdict: &Verdict, cx: &PanelContext<'_>) {
        let Some(review) = &self.review else { return };
        let (line, note, entry) = verdict.tell(review, cx, cx.localize);
        self.lines.push((Who::Note, line));
        if let Some(note) = note {
            self.conversation.note(note);
        }
        if let (Some(entry), Some((path, _)), false) =
            (&entry, settings::log(cx.app), self.conversation.is_empty())
            && entry.append(&path).is_err()
        {
            self.lines
                .push((Who::Note, say(cx.localize, &LOG_FAILED, &[])));
        }
        if entry.is_some() {
            self.review = None;
            self.options = None;
        }
    }

    fn done(&mut self, done: Result<Outcome>, localize: &dyn Localize) {
        match done {
            Ok(outcome) => {
                if !outcome.answer.is_empty()
                    && self.lines.last().is_none_or(|(who, line)| {
                        *who != Who::Assistant || line.trim() != outcome.answer.trim()
                    })
                {
                    self.lines.push((Who::Assistant, outcome.answer.clone()));
                }
                match &outcome.stopped {
                    None => {}
                    Some(Stopped::Refused) => {
                        self.lines.push((Who::Note, say(localize, &REFUSED, &[])));
                    }
                    Some(_) => self.lines.push((Who::Note, say(localize, &EARLY, &[]))),
                }
                self.review = Review::of(outcome);
                self.hidden = false;
            }
            Err(error) => {
                let text = if error.category() == arc_base::Category::Cancelled {
                    say(localize, &CANCELLED, &[])
                } else {
                    error_line(&error, localize)
                };
                self.lines.push((Who::Note, text));
            }
        }
    }
}

/// The text of an error; for a building that could not be made, with the reason.
fn error_line(error: &Error, localize: &dyn Localize) -> String {
    let text = error_text(error, localize);
    match error.source().and_then(|s| s.downcast_ref::<Error>()) {
        Some(cause) => format!("{text} {}", error_text(cause, localize)),
        None => text,
    }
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

    /// Sends `text` to the connected model.
    fn ask(&mut self, tab: TabId, cx: &PanelContext<'_>, text: String) {
        let Ok(document) = cx.app.tab(tab).map(|t| t.document()) else {
            return;
        };
        let config = match settings::provider(cx.app) {
            Ok(Some(config)) => config,
            Ok(None) => return,
            Err(error) => {
                let line = error_line(&error, cx.localize);
                self.talk(tab).lines.push((Who::Note, line));
                return;
            }
        };
        let selection: Vec<ObjectId> = cx
            .view
            .as_deref()
            .map(|v| v.selection().to_vec())
            .unwrap_or_default();
        let reach = Reach {
            scope: (self.only_selection && !selection.is_empty())
                .then(|| selection.iter().copied().collect()),
            ..Reach::default()
        };
        let snapshot = document.snapshot();
        let seed = self.seed(cx);
        let clock = Arc::clone(&cx.app.product().headless().clock);
        let log = settings::log(cx.app);
        let talk = self.talk(tab);
        if talk.review.take().is_some() {
            talk.conversation
                .note("The last proposal was not applied; the model is as before it.");
        }
        talk.lines.push((Who::Person, text.clone()));
        let ask = Ask {
            config,
            text,
            snapshot,
            selection,
            reach,
            language: cx.language.to_owned(),
            seed,
            conversation: talk.conversation.clone(),
            clock,
            log,
        };
        talk.job = Some(Job::start(move |send, cancel| ask.run(send, cancel)));
    }

    fn design_page(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>, tab: TabId) {
        let localize = cx.localize;
        ui.label(say(localize, &DESIGN_HINT, &[]));
        ui.add(
            TextEdit::multiline(&mut self.sentence)
                .hint_text(say(localize, &DESIGN_EXAMPLE, &[]))
                .desired_rows(3)
                .desired_width(f32::INFINITY),
        );
        let reading = read(&self.sentence, cx.language);
        let words = reading.clone();
        let busy = self.talk(tab).job.is_some();
        let connected = matches!(settings::provider(cx.app), Ok(Some(_)));
        ui.horizontal_wrapped(|ui| {
            let button = egui::Button::new(RichText::new(say(localize, &DESIGN, &[])).strong());
            if ui.add_enabled(!busy, button).clicked()
                && let Ok(document) = cx.app.tab(tab).map(|t| t.document())
            {
                let brief = self.form.over(reading.brief);
                let seed = self.seed(cx);
                let brief = Brief {
                    seed: brief.seed.or(Some(seed % 1_000_000)),
                    language: brief.language.clone().or(Some(cx.language.to_owned())),
                    ..brief
                };
                let snapshot = document.snapshot();
                let found = Options::of(brief);
                let talk = self.talk(tab);
                talk.review = None;
                talk.reading = Some(words.clone());
                talk.hidden = false;
                match found {
                    Ok(options) => {
                        let brief = options.brief();
                        talk.options = Some(options);
                        talk.job = Some(design(snapshot, brief, cx.language.to_owned(), seed));
                    }
                    Err(error) => {
                        talk.options = None;
                        talk.lines.push((Who::Note, error_line(&error, localize)));
                    }
                }
            }
            if connected
                && ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(say(localize, &DESIGN_WITH_MODEL, &[])),
                    )
                    .clicked()
            {
                let text = if self.sentence.trim().is_empty() {
                    say(localize, &ANY_BUILDING, &[])
                } else {
                    self.sentence.trim().to_owned()
                };
                self.ask(tab, cx, text);
            }
        });
        // Below the buttons, so that these stay in place while the sentence is written.
        understood(ui, cx, &words, self.form.is_open());
        // Below the buttons: the panel can be low, and one click without input is enough.
        self.form.show(ui, localize);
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
                            if let Some(reading) = &talk.reading {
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
                                other = options.show(ui, localize, cx.colors, !busy);
                            }
                        });
                    });
                egui::CentralPanel::default().show(ui, |ui| {
                    if let Some(review) = &mut talk.review {
                        review.drawing(ui, cx);
                    } else if let Some(plan) = talk.options.as_ref().and_then(Options::plan) {
                        let tall = ui.available_height();
                        form::sketch(ui, plan, true, cx.colors, tall);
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
            talk.settle(&verdict, cx);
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

    fn chat_page(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>, tab: TabId) {
        let localize = cx.localize;
        if !matches!(settings::provider(cx.app), Ok(Some(_))) {
            ui.label(say(localize, &NO_MODEL, &[]));
            if ui.button(say(localize, &CONNECT, &[])).clicked() {
                self.page = Page::Settings;
            }
            return;
        }
        let field = ui.add(
            TextEdit::multiline(&mut self.question)
                .hint_text(say(localize, &ASK_EXAMPLE, &[]))
                .desired_rows(2)
                .desired_width(f32::INFINITY),
        );
        let entered = field.has_focus()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
        ui.checkbox(
            &mut self.only_selection,
            say(localize, &ONLY_SELECTION, &[]),
        );
        let busy = self.talk(tab).job.is_some();
        let ready = !busy && !self.question.trim().is_empty();
        ui.horizontal_wrapped(|ui| {
            let sent = ui
                .add_enabled(ready, egui::Button::new(say(localize, &SEND, &[])))
                .clicked();
            if sent || (entered && ready) {
                let text = std::mem::take(&mut self.question).trim().to_owned();
                self.ask(tab, cx, text);
            }
            let fresh = egui::Button::new(say(localize, &NEW_TALK, &[]));
            if ui.add_enabled(!busy, fresh).clicked() {
                *self.talk(tab) = Talk::default();
            }
        });
    }

    /// What runs and the proposal.
    fn progress_and_result(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>, tab: TabId) {
        let localize = cx.localize;
        let talk = self.talk(tab);
        let designed = talk.review.as_ref().is_some_and(Review::is_design);
        if designed || talk.options.is_some() {
            if talk.hidden && ui.button(say(localize, &SHOW_DESIGN, &[])).clicked() {
                talk.hidden = false;
            }
            return;
        }
        if let Some(job) = &talk.job {
            job.show(ui, localize);
        }
        if let Some(review) = &mut talk.review {
            if let Some(decision) = review.show(ui, cx, tab) {
                talk.settle(&decision, cx);
            }
            ui.separator();
        }
    }

    fn lines(&mut self, ui: &mut Ui, cx: &PanelContext<'_>, tab: TabId) {
        let localize = cx.localize;
        let talk = self.talk(tab);
        // The newest line first: it is what the person waits for.
        for (who, line) in talk.lines.iter().rev() {
            ui.add_space(4.0);
            match who {
                Who::Person => {
                    ui.weak(say(localize, &YOU, &[]));
                    ui.label(line);
                }
                Who::Assistant => {
                    ui.weak(say(localize, &ASSISTANT, &[]));
                    ui.label(line.trim());
                }
                Who::Note => {
                    ui.colored_label(cx.colors.info, line);
                }
            }
        }
    }
}

impl Panel for AssistPanel {
    fn show(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let localize = cx.localize;
        self.talks.retain(|(tab, _)| cx.app.tab(*tab).is_ok());
        for (tab, talk) in &mut self.talks {
            talk.listen(localize);
            let review = talk.review.as_mut();
            if let Some(verdict) = review.and_then(|r| r.advance(ui, cx, *tab)) {
                talk.settle(&verdict, cx);
            }
        }
        if let Some(tab) = cx.tab {
            self.window(ui, cx, tab);
        }
        ui.horizontal_wrapped(|ui| {
            for (page, name) in [
                (Page::Design, &TAB_DESIGN),
                (Page::Chat, &TAB_CHAT),
                (Page::Settings, &TAB_SETTINGS),
            ] {
                ui.selectable_value(&mut self.page, page, say(localize, name, &[]));
            }
        });
        ui.separator();
        ScrollArea::vertical()
            .id_salt("archbuilder-assist")
            .auto_shrink(false)
            .show(ui, |ui| {
                if self.page == Page::Settings {
                    self.settings.show(ui, cx);
                    return;
                }
                let Some(tab) = cx.tab else { return };
                // What waits for a decision comes first: the panel can be low.
                self.progress_and_result(ui, cx, tab);
                if self.page == Page::Design {
                    self.design_page(ui, cx, tab);
                } else {
                    self.chat_page(ui, cx, tab);
                }
                self.lines(ui, cx, tab);
            });
    }
}
