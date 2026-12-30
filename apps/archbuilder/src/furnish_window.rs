//! The window that furnishes rooms: the rooms with what they are used for, and the buttons that
//! set out their furniture or take it away. It is worked out on a copy beside the window and then
//! made in the document as one undo step.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use arc_app::application::TabId;
use arc_app::shell::PanelContext;
use arc_base::{Cancel, Error, ObjectId, Result};
use arc_doc::Snapshot;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_assist::agent::furnishing::{self, LeftOut};
use archbuilder_assist::agent::{ApplyOptions, Applying, Proposal};
use archbuilder_assist::plan::Use;
use archbuilder_model::{spatial, types, units};

use crate::assist::review::{advance, begin};
use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-furnish-title",
};
const ABOUT: Message = Message {
    message_id: "ab-furnish-about",
};
const NO_ROOMS: Message = Message {
    message_id: "ab-furnish-no-rooms",
};
const ALL: Message = Message {
    message_id: "ab-furnish-all",
};
const NONE: Message = Message {
    message_id: "ab-furnish-none",
};
const SELECTED: Message = Message {
    message_id: "ab-furnish-selected",
};
const NO_USE: Message = Message {
    message_id: "ab-furnish-no-use",
};
const MAKE: Message = Message {
    message_id: "ab-furnish-make",
};
const CLEAR: Message = Message {
    message_id: "ab-furnish-clear",
};
const WORKING: Message = Message {
    message_id: "ab-furnish-working",
};
const DONE: Message = Message {
    message_id: "ab-furnish-done",
};
const NOTHING: Message = Message {
    message_id: "ab-furnish-nothing",
};
const NO_SPACE: Message = Message {
    message_id: "ab-furnish-no-space",
};
const SHAPE: Message = Message {
    message_id: "ab-furnish-shape",
};

type Rooms = Vec<(ObjectId, Option<Use>)>;
type Done = Result<(Option<Proposal>, Vec<(ObjectId, LeftOut)>)>;

/// The furniture being worked out.
struct Job {
    done: Receiver<Done>,
    cancel: Cancel,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

#[derive(Default)]
struct Window {
    open: bool,
    /// The tab the state below is of.
    tab: Option<TabId>,
    /// The rooms that are ticked.
    chosen: BTreeMap<ObjectId, bool>,
    /// The uses set here where the name does not tell the wanted one.
    uses: BTreeMap<ObjectId, Use>,
    job: Option<Job>,
    applying: Option<(Applying, Cancel)>,
    /// What the last run came to: a line, and the rooms left out.
    end: Option<(String, Vec<(ObjectId, LeftOut)>)>,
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
    fn start(
        &mut self,
        cx: &PanelContext<'_>,
        snapshot: Snapshot,
        rooms: Rooms,
        ctx: &egui::Context,
    ) {
        self.asked += 1;
        let seed = cx.app.product().headless().clock.now_unix_millis() ^ (self.asked << 48);
        let (send, done) = channel();
        let cancel = Cancel::new();
        let (stop, language, ctx) = (cancel.clone(), cx.language.to_owned(), ctx.clone());
        std::thread::spawn(move || {
            let done = archbuilder_commands::registry().and_then(|registry| {
                furnishing::furnish(&registry, &snapshot, &language, seed, &rooms, &stop)
            });
            // The window may have been closed meanwhile.
            let _ = send.send(done);
            ctx.request_repaint();
        });
        self.end = None;
        self.job = Some(Job { done, cancel });
    }

    /// Begins to place the furniture when it is worked out.
    fn follow(&mut self, cx: &PanelContext<'_>, tab: TabId, say: &Say<'_>) {
        let Some(job) = &self.job else {
            return;
        };
        let done = match job.done.try_recv() {
            Ok(done) => done,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(Error::new(arc_base::error::codes::CANCELLED)),
        };
        self.job = None;
        let begun = done.and_then(|(proposal, left)| {
            let options = ApplyOptions {
                group: "furnish",
                only: None,
                review_set: None,
                cancel: Cancel::new(),
            };
            let begun = proposal.map(|p| begin(cx, tab, &p, &options)).transpose()?;
            Ok((begun, left))
        });
        match begun {
            Ok((applying, left)) => {
                let line = if applying.is_some() { &DONE } else { &NOTHING };
                self.end = Some((say.text(line), left));
                self.applying = applying;
            }
            Err(error) => self.failed(&error, cx),
        }
    }

    fn failed(&mut self, error: &Error, cx: &PanelContext<'_>) {
        self.end = Some((crate::assist::error_line(error, cx.localize), Vec::new()));
    }

    fn apply(&mut self, ui: &Ui, cx: &PanelContext<'_>, tab: TabId) {
        let Some((applying, cancel)) = &mut self.applying else {
            return;
        };
        let Some(done) = advance(ui, cx, tab, (applying, cancel)) else {
            return;
        };
        self.applying = None;
        if let Err(error) = done {
            self.failed(&error, cx);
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
            *w = Window {
                open: true,
                tab: Some(tab),
                asked: w.asked,
                ..Window::default()
            };
        }
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        w.follow(cx, tab, &say);
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-furnish"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 16.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                tall(ui, |ui| body(ui, cx, w, &snapshot, &say));
            });
        w.open = stays;
    });
}

/// A room, its number and name together, and its name.
type RoomRow = (ObjectId, String, String);

/// The storeys with their rooms: the number and name together, and the name.
fn storeys(snapshot: &Snapshot) -> Vec<(String, Vec<RoomRow>)> {
    spatial::buildings(snapshot)
        .iter()
        .flat_map(|b| spatial::storeys(snapshot, b.id))
        .map(|s| {
            let mut rooms: Vec<_> = spatial::children(snapshot, types::ROOM, s.storey.id)
                .iter()
                .map(|o| {
                    let text = |f| types::text(&o.values, f).unwrap_or_default().to_owned();
                    let (number, name) = (text(types::room::NUMBER), text(types::room::NAME));
                    (o.id, format!("{number} {name}").trim().to_owned(), name)
                })
                .collect();
            rooms.sort_by(|a, b| a.1.cmp(&b.1));
            let name = types::text(&s.storey.values, 0).unwrap_or_default();
            (name.to_owned(), rooms)
        })
        .filter(|(_, rooms)| !rooms.is_empty())
        .collect()
}

fn body(
    ui: &mut Ui,
    cx: &mut PanelContext<'_>,
    w: &mut Window,
    snapshot: &Snapshot,
    say: &Say<'_>,
) {
    let storeys = storeys(snapshot);
    if storeys.is_empty() {
        kit::note(ui, &say.text(&NO_ROOMS));
        return;
    }
    kit::note(ui, &say.text(&ABOUT));
    let selected: Vec<ObjectId> = cx
        .view
        .as_ref()
        .map_or_else(Vec::new, |v| v.selection().to_vec());
    let all = || storeys.iter().flat_map(|s| &s.1);
    let in_view = all().any(|r| selected.contains(&r.0));
    ui.horizontal_wrapped(|ui| {
        let mut tick = |of: &dyn Fn(ObjectId) -> bool| {
            w.chosen = all().map(|r| (r.0, of(r.0))).collect();
        };
        if ui.button(say.text(&ALL)).clicked() {
            tick(&|_| true);
        }
        if ui.button(say.text(&NONE)).clicked() {
            tick(&|_| false);
        }
        if ui
            .add_enabled(in_view, egui::Button::new(say.text(&SELECTED)))
            .clicked()
        {
            tick(&|id| selected.contains(&id));
        }
    });
    let choices = furnishing::choices();
    let mut rooms = Rooms::new();
    for (storey, list) in &storeys {
        kit::muted(ui, storey);
        for (id, label, name) in list {
            let use_ = w.uses.get(id).copied().or(furnishing::of_name(name));
            let ticked = w.chosen.entry(*id).or_insert(false);
            ui.horizontal(|ui| {
                ui.checkbox(ticked, label);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let text = use_.map_or_else(
                        || say.text(&NO_USE),
                        |u| furnishing::name(u, cx.language).to_owned(),
                    );
                    kit::combo(("ab-furnish-use", *id))
                        .width(130.0)
                        .selected_text(text)
                        .show_ui(ui, |ui| {
                            for choice in &choices {
                                let name = furnishing::name(*choice, cx.language);
                                if ui.selectable_label(use_ == Some(*choice), name).clicked() {
                                    w.uses.insert(*id, *choice);
                                }
                            }
                        });
                });
            });
            if *ticked {
                rooms.push((*id, use_));
            }
        }
    }
    ui.separator();
    buttons(ui, cx, w, (snapshot, rooms), say);
    let Some((line, left)) = &w.end else {
        return;
    };
    if w.applying.is_none() {
        kit::note(ui, line);
    }
    for (id, why) in left {
        let Some((_, label, _)) = all().find(|r| r.0 == *id) else {
            continue;
        };
        let line = match why {
            LeftOut::NoSpace => &NO_SPACE,
            LeftOut::Shape => &SHAPE,
        };
        kit::note(ui, &say.with(line, &[("name", label.clone())]));
    }
}

fn buttons(
    ui: &mut Ui,
    cx: &mut PanelContext<'_>,
    w: &mut Window,
    (snapshot, rooms): (&Snapshot, Rooms),
    say: &Say<'_>,
) {
    if w.job.is_some() || w.applying.is_some() {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new());
            ui.label(say.text(&WORKING));
        });
        return;
    }
    let known: Rooms = rooms.iter().copied().filter(|r| r.1.is_some()).collect();
    if kit::primary(ui, &say.text(&MAKE), !known.is_empty()).clicked() {
        w.start(cx, snapshot.clone(), known, ui.ctx());
    } else if ui
        .add_enabled(!rooms.is_empty(), egui::Button::new(say.text(&CLEAR)))
        .clicked()
    {
        let empty = rooms.into_iter().map(|r| (r.0, None)).collect();
        w.start(cx, snapshot.clone(), empty, ui.ctx());
    }
}
