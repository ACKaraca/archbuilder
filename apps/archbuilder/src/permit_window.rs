//! The window of the permit drawings: the entry of the plot in the land register, what the set still
//! needs, and the button that draws what is missing and lays it out on sheets. The drawings are
//! worked out on a copy beside the window and then made in the document as one undo step.

use std::cell::RefCell;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use arc_app::application::TabId;
use arc_app::shell::{Action, PanelContext};
use arc_base::{Cancel, Error, Result};
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_assist::agent::design::permit;
use archbuilder_assist::agent::{ApplyOptions, Applying, Proposal};
use archbuilder_commands::targets::SET_TARGETS;
use archbuilder_model::targets::{Plot, Targets};
use archbuilder_model::{sheet, spatial, types, units};

use crate::assist::review::{advance, begin};
use crate::performance_window::{Message, Say};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-permit-title",
};
const ABOUT: Message = Message {
    message_id: "ab-permit-about",
};
const ENTRY: Message = Message {
    message_id: "ab-permit-entry",
};
const TOWN: Message = Message {
    message_id: "ab-permit-town",
};
const MAP: Message = Message {
    message_id: "ab-permit-map",
};
const BLOCK: Message = Message {
    message_id: "ab-permit-block",
};
const PARCEL: Message = Message {
    message_id: "ab-permit-parcel",
};
const KEEP: Message = Message {
    message_id: "ab-permit-keep",
};
const NO_LINE: Message = Message {
    message_id: "ab-permit-no-line",
};
const NO_LIMITS: Message = Message {
    message_id: "ab-permit-no-limits",
};
const NO_BUILDING: Message = Message {
    message_id: "ab-permit-no-building",
};
const MAKE: Message = Message {
    message_id: "ab-permit-make",
};
const DONE: Message = Message {
    message_id: "ab-permit-done",
};
const NOTHING: Message = Message {
    message_id: "ab-permit-nothing",
};
const STOP: Message = Message {
    message_id: "ab-permit-stop",
};
const WORKING: Message = Message {
    message_id: "ab-permit-working",
};
const STEPS: Message = Message {
    message_id: "ab-permit-steps",
};

/// What the work beside the window tells it.
enum News {
    Progress(usize, usize),
    Done(Result<Option<Proposal>>),
}

/// The drawings being worked out.
struct Job {
    news: Receiver<News>,
    cancel: Cancel,
    progress: Option<(usize, usize)>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// What the last run came to.
enum End {
    Made,
    Nothing,
    Failed(String),
}

#[derive(Default)]
struct Window {
    open: bool,
    /// The tab the state below is of.
    tab: Option<TabId>,
    job: Option<Job>,
    applying: Option<(Applying, Cancel)>,
    end: Option<End>,
    /// The entry of the project, and that in the fields.
    kept: Option<Plot>,
    entry: Plot,
    /// How many runs were started, for the seeds.
    asked: u64,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window::default());
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
}

impl Window {
    fn start(&mut self, cx: &PanelContext<'_>, snapshot: Snapshot, ctx: &egui::Context) {
        self.asked += 1;
        let seed = cx.app.product().headless().clock.now_unix_millis() ^ (self.asked << 48);
        let (send, news) = channel();
        let cancel = Cancel::new();
        let (stop, language, ctx) = (cancel.clone(), cx.language.to_owned(), ctx.clone());
        std::thread::spawn(move || {
            let progress = |done: usize, all: usize| {
                // The window may have been closed meanwhile.
                let _ = send.send(News::Progress(done, all));
                ctx.request_repaint();
            };
            let done = archbuilder_commands::registry().and_then(|registry| {
                permit(
                    &registry,
                    &snapshot,
                    &language,
                    seed,
                    &stop,
                    Some(&progress),
                )
            });
            let _ = send.send(News::Done(done));
            ctx.request_repaint();
        });
        self.end = None;
        self.job = Some(Job {
            news,
            cancel,
            progress: None,
        });
    }

    /// Takes what the work tells, and begins to apply the drawings when they are worked out.
    fn follow(&mut self, cx: &PanelContext<'_>, tab: TabId) {
        let Some(job) = &mut self.job else {
            return;
        };
        let done = loop {
            match job.news.try_recv() {
                Ok(News::Progress(done, all)) => job.progress = Some((done, all)),
                Ok(News::Done(done)) => break done,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    break Err(Error::new(arc_base::error::codes::CANCELLED));
                }
            }
        };
        self.job = None;
        let begun = done.and_then(|proposal| {
            let options = ApplyOptions {
                group: "permit",
                only: None,
                review_set: None,
                cancel: Cancel::new(),
            };
            proposal.map(|p| begin(cx, tab, &p, &options)).transpose()
        });
        match begun {
            Ok(Some(applying)) => self.applying = Some(applying),
            Ok(None) => self.end = Some(End::Nothing),
            Err(error) => self.failed(&error, cx),
        }
    }

    fn failed(&mut self, error: &Error, cx: &PanelContext<'_>) {
        self.end = Some(End::Failed(crate::assist::error_line(error, cx.localize)));
    }

    fn apply(&mut self, ui: &Ui, cx: &PanelContext<'_>, tab: TabId) {
        let Some((applying, cancel)) = &mut self.applying else {
            return;
        };
        let Some(done) = advance(ui, cx, tab, (applying, cancel)) else {
            return;
        };
        self.applying = None;
        match done {
            Ok(_) => self.end = Some(End::Made),
            Err(error) => self.failed(&error, cx),
        }
    }
}

/// Draws the window while it is open.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    WINDOW.with_borrow_mut(|w| {
        // Commands that began to run are run to the end, also when the window was closed.
        if let (Some(tab), true) = (w.tab, w.applying.is_some()) {
            w.apply(ui, cx, tab);
        }
        if !w.open {
            w.job = None;
            w.end = None;
            return;
        }
        let snapshot = cx
            .tab
            .and_then(|tab| Some((tab, cx.app.tab(tab).ok()?.document().snapshot())));
        let Some((tab, snapshot)) = snapshot else {
            w.open = false;
            return;
        };
        if w.applying.is_none() && w.tab != Some(tab) {
            w.tab = Some(tab);
            w.job = None;
            w.end = None;
        }
        w.follow(cx, tab);
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let targets = Targets::of(&snapshot);
        // The entry changed elsewhere, or was undone: the fields follow.
        if w.kept.as_ref() != Some(&targets.entry) {
            w.entry = targets.entry.clone();
            w.kept = Some(targets.entry.clone());
        }
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-permit"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 14.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| body(ui, cx, w, (&snapshot, &targets), &say));
        w.open = stays;
    });
}

fn body(
    ui: &mut Ui,
    cx: &mut PanelContext<'_>,
    w: &mut Window,
    (snapshot, targets): (&Snapshot, &Targets),
    say: &Say<'_>,
) {
    kit::note(ui, &say.text(&ABOUT));
    kit::muted(ui, say.text(&ENTRY));
    let of = &mut w.entry;
    for (name, value) in [
        (&TOWN, &mut of.town),
        (&MAP, &mut of.map),
        (&BLOCK, &mut of.block),
        (&PARCEL, &mut of.parcel),
    ] {
        kit::field(ui, &say.text(name), |ui, label| {
            ui.add(kit::edit(value).char_limit(100)).labelled_by(label);
        });
    }
    let changed = w.entry != targets.entry;
    if ui
        .add_enabled(changed, egui::Button::new(say.text(&KEEP)))
        .clicked()
    {
        let of = &w.entry;
        cx.actions.push(Action::Start(
            Intent::new(SET_TARGETS)
                .with("town", of.town.clone())
                .with("map", of.map.clone())
                .with("block", of.block.clone())
                .with("parcel", of.parcel.clone()),
        ));
    }
    ui.separator();
    let some = |key| !spatial::objects(snapshot, key).is_empty();
    if !some(types::PROPERTY_LINE) {
        kit::note(ui, &say.text(&NO_LINE));
    }
    if targets.coverage <= 0.0 && targets.ratio <= 0.0 {
        kit::note(ui, &say.text(&NO_LIMITS));
    }
    let walls = some(types::WALL);
    if !walls {
        kit::note(ui, &say.text(&NO_BUILDING));
    }
    if let Some(job) = &w.job {
        let mut stop = false;
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new());
            let text = match job.progress {
                Some((done, all)) if done < all => {
                    let numbers = [("done", done.to_string()), ("all", all.to_string())];
                    say.with(&STEPS, &numbers)
                }
                _ => say.text(&WORKING),
            };
            ui.label(text);
            stop = ui.button(say.text(&STOP)).clicked();
        });
        if stop {
            w.job = None;
        }
    } else {
        // What is typed and not saved yet would be missing from the sheet.
        let ready = walls && !changed && w.applying.is_none();
        if kit::primary(ui, &say.text(&MAKE), ready).clicked() {
            w.start(cx, snapshot.clone(), ui.ctx());
        }
    }
    let text = match &w.end {
        Some(End::Made) => {
            let count = sheet::sheets(snapshot).len().to_string();
            say.with(&DONE, &[("count", count)])
        }
        Some(End::Nothing) => say.text(&NOTHING),
        Some(End::Failed(text)) => text.clone(),
        None => return,
    };
    kit::note(ui, &text);
}
