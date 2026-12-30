//! The window of the construction programme: the tasks as bars over the days, what each builds,
//! and the building as it stands on a day.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Sense, Ui, Vec2, pos2, vec2};
use archbuilder_commands::programme::{
    PROGRAMME_DRAFT, PROGRAMME_DRAW, PROGRAMME_EXPORT, PROGRAMME_SET,
};
use archbuilder_model::programme::{
    self, BUILT, MAX_DAYS, MAX_TASKS, Programme, Span, Task, date_of, day_of,
};
use archbuilder_model::{spatial, types, units};
use serde_json::json;

use crate::performance_window::{Message, Say};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-programme-title",
};
const EMPTY: Message = Message {
    message_id: "ab-programme-empty",
};
const START: Message = Message {
    message_id: "ab-programme-start",
};
const WEEK: Message = Message {
    message_id: "ab-programme-week",
};
const DRAFT: Message = Message {
    message_id: "ab-programme-draft",
};
const ADD: Message = Message {
    message_id: "ab-programme-add",
};
const NEW_TASK: Message = Message {
    message_id: "ab-programme-new-task",
};
const SAVE: Message = Message {
    message_id: "ab-programme-save",
};
const REVERT: Message = Message {
    message_id: "ab-programme-revert",
};
const EXPORT: Message = Message {
    message_id: "ab-programme-export",
};
const UNSOUND: Message = Message {
    message_id: "ab-programme-broken",
};
const LEFT: Message = Message {
    message_id: "ab-programme-left",
};
const DAY: Message = Message {
    message_id: "ab-programme-day",
};
const PLAY: Message = Message {
    message_id: "ab-programme-play",
};
const STOP: Message = Message {
    message_id: "ab-programme-stop",
};
const ALL: Message = Message {
    message_id: "ab-programme-all",
};
const NOW: Message = Message {
    message_id: "ab-programme-now",
};
const NAME: Message = Message {
    message_id: "ab-programme-name",
};
const DAYS: Message = Message {
    message_id: "ab-programme-days",
};
const NOT_BEFORE: Message = Message {
    message_id: "ab-programme-not-before",
};
const AFTER: Message = Message {
    message_id: "ab-programme-after",
};
const NONE: Message = Message {
    message_id: "ab-programme-none",
};
const STOREY: Message = Message {
    message_id: "ab-programme-storey",
};
const EVERY_STOREY: Message = Message {
    message_id: "ab-programme-every-storey",
};
const KINDS: Message = Message {
    message_id: "ab-programme-kinds",
};
const TAKE: Message = Message {
    message_id: "ab-programme-take",
};
const TAKEN: Message = Message {
    message_id: "ab-programme-taken",
};
const GIVE_BACK: Message = Message {
    message_id: "ab-programme-give-back",
};
const DELETE: Message = Message {
    message_id: "ab-programme-delete",
};
const WEEKDAYS: Message = Message {
    message_id: "ab-programme-weekdays",
};

/// The seconds the whole programme plays in.
const PLAYED: f64 = 20.0;
/// The most names shown of what is being done.
const NAMES: usize = 4;

const HOLIDAYS: Message = Message {
    message_id: "ab-programme-holidays",
};
const HOLIDAYS_HINT: Message = Message {
    message_id: "ab-programme-holidays-hint",
};
const HOLIDAYS_ADD: Message = Message {
    message_id: "ab-programme-holidays-add",
};
const DRAW: Message = Message {
    message_id: "ab-programme-draw",
};
const REMOVES: Message = Message {
    message_id: "ab-programme-removes",
};

/// What the document has, read once for each state of it.
struct Read {
    snapshot: Snapshot,
    kept: Programme,
    storeys: Vec<(ObjectId, String)>,
    /// The elements that are built.
    all: usize,
}

/// What is worked out from the typed programme.
struct Derived {
    of: Programme,
    spans: Vec<Span>,
    builds: BTreeMap<ObjectId, usize>,
}

struct Window {
    open: bool,
    read: Option<Read>,
    typed: Programme,
    /// The holidays as they are being typed.
    holidays: String,
    derived: Option<Derived>,
    /// The number of the task in the form.
    shown: Option<u32>,
    /// The day the building is shown on; none for all of it.
    day: Option<f64>,
    playing: bool,
    /// The day the hidden elements were last worked out for.
    sent: Option<i64>,
}

thread_local! {
    static WINDOW: RefCell<Window> = const { RefCell::new(Window {
        open: false,
        read: None,
        typed: Programme {
            start: String::new(),
            week: [true, true, true, true, true, true, false],
            holidays: Vec::new(),
            tasks: Vec::new(),
        },
        holidays: String::new(),
        derived: None,
        shown: None,
        day: None,
        playing: false,
        sent: None,
    }) };
    /// What the views are to leave out, until they take it.
    static WAITING: RefCell<Option<BTreeSet<ObjectId>>> = const { RefCell::new(None) };
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| {
        if w.open {
            w.close();
        } else {
            w.open = true;
        }
    });
}

/// What is not built yet on the day of the window, when that changed since the last call.
pub fn take_waiting() -> Option<BTreeSet<ObjectId>> {
    WAITING.take()
}

impl Window {
    fn close(&mut self) {
        self.open = false;
        self.read = None;
        self.derived = None;
        self.show_all();
    }

    fn show_all(&mut self) {
        self.playing = false;
        self.day = None;
        if self.sent.take().is_some() {
            WAITING.set(Some(BTreeSet::new()));
        }
    }

    fn read(&mut self, snapshot: &Snapshot) {
        if self
            .read
            .as_ref()
            .is_some_and(|r| r.snapshot.ptr_eq(snapshot))
        {
            return;
        }
        let kept = programme::of(snapshot);
        // What is typed stays while something else in the model changes.
        if self.read.as_ref().is_none_or(|r| r.kept != kept) {
            self.typed = kept.clone();
            self.holidays = programme::holidays_text(&kept.holidays);
            if self.typed.start.is_empty() {
                self.typed.start = today();
            }
        }
        self.derived = None;
        self.read = Some(Read {
            snapshot: snapshot.clone(),
            storeys: spatial::buildings(snapshot)
                .iter()
                .flat_map(|b| spatial::storeys(snapshot, b.id))
                .map(|s| {
                    let name = types::text(&s.storey.values, 0).unwrap_or_default();
                    (s.storey.id, name.to_owned())
                })
                .collect(),
            all: BUILT
                .iter()
                .map(|k| spatial::objects(snapshot, k).len())
                .sum(),
            kept,
        });
    }

    fn derive(&mut self) {
        let Some(read) = &self.read else {
            return;
        };
        if self.derived.as_ref().is_some_and(|d| d.of == self.typed) {
            return;
        }
        // What is half typed keeps the last days that were right.
        if self.typed.sound() || self.derived.is_none() {
            self.derived = Some(Derived {
                spans: self.typed.spans(),
                builds: self.typed.builds(&read.snapshot),
                of: self.typed.clone(),
            });
            self.sent = self.sent.map(|_| i64::MIN);
        }
    }

    /// Tells the views what is not there on the shown day.
    fn send(&mut self) {
        let (Some(day), Some(derived)) = (self.day, &self.derived) else {
            return;
        };
        #[allow(clippy::cast_possible_truncation, reason = "a day of a calendar")]
        let day = day.floor() as i64;
        if self.sent != Some(day) {
            self.sent = Some(day);
            let mut hidden = programme::waiting(&derived.builds, &derived.spans, day);
            hidden.append(&mut derived.of.gone(&derived.spans, day));
            WAITING.set(Some(hidden));
        }
    }
}

/// The present day as year-month-day.
pub(crate) fn today() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    programme::text_of(i64::try_from(seconds / 86_400).unwrap_or(0))
}

/// `day` as it is written in the language of the numbers.
fn written(day: i64, say: &Say<'_>) -> String {
    let (y, m, d) = date_of(day);
    if say.separator == ',' {
        format!("{d:02}.{m:02}.{y}")
    } else {
        format!("{y}-{m:02}-{d:02}")
    }
}

/// Draws the window while it is open.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    WINDOW.with_borrow_mut(|w| {
        if !w.open {
            return;
        }
        let snapshot = cx
            .tab
            .and_then(|tab| Some(cx.app.tab(tab).ok()?.document().snapshot()));
        let Some(snapshot) = snapshot else {
            w.close();
            return;
        };
        w.read(&snapshot);
        w.derive();
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let selected: Vec<ObjectId> = cx.view.as_ref().map_or_else(Vec::new, |v| {
            v.selection()
                .iter()
                .copied()
                .filter(|id| spatial::type_of(&snapshot, *id).is_some_and(|k| BUILT.contains(&&*k)))
                .collect()
        });
        let mut started = Vec::new();
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-programme"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(true)
            .default_width(row * 26.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                head(ui, w, &say, &mut started);
                if w.typed.tasks.is_empty() {
                    kit::note(ui, &say.text(&EMPTY));
                    return;
                }
                chart(ui, w, &say);
                days(ui, w, &say);
                form(ui, w, &selected, &say);
            });
        w.send();
        if !stays {
            w.close();
        }
        cx.actions.extend(started);
    });
}

fn head(ui: &mut Ui, w: &mut Window, say: &Say<'_>, started: &mut Vec<Action>) {
    ui.horizontal_wrapped(|ui| {
        let label = ui.label(say.text(&START));
        ui.add(
            kit::edit(&mut w.typed.start)
                .char_limit(10)
                .desired_width(90.0),
        )
        .labelled_by(label.id);
        ui.label(say.text(&WEEK));
        let names = say.text(&WEEKDAYS);
        for (on, name) in w.typed.week.iter_mut().zip(names.split_whitespace()) {
            ui.toggle_value(on, name);
        }
    });
    let good = holidays(ui, w, say);
    let kept = w.read.as_ref().map(|r| r.kept.clone()).unwrap_or_default();
    let sound = w.typed.sound() && good;
    let changed = w.typed != kept && !(kept.tasks.is_empty() && w.typed.tasks.is_empty());
    ui.horizontal_wrapped(|ui| {
        if w.typed.tasks.is_empty() && kept.tasks.is_empty() {
            let ready = day_of(&w.typed.start).is_some();
            if kit::primary(ui, &say.text(&DRAFT), ready).clicked() {
                let start = w.typed.start.trim();
                started.push(Action::Intent(
                    Intent::new(PROGRAMME_DRAFT).with("start", start),
                ));
            }
        }
        if w.typed.tasks.len() < MAX_TASKS && ui.button(say.text(&ADD)).clicked() {
            let id = w.typed.tasks.iter().map(|t| t.id).max().unwrap_or(0) + 1;
            // It goes behind the task in the form.
            let at = w
                .typed
                .tasks
                .iter()
                .position(|t| Some(t.id) == w.shown)
                .map_or(w.typed.tasks.len(), |k| k + 1);
            w.typed.tasks.insert(
                at,
                Task {
                    id,
                    name: say.text(&NEW_TASK),
                    days: 5,
                    after: w.shown.into_iter().collect(),
                    ..Task::default()
                },
            );
            w.shown = Some(id);
        }
        if changed {
            if kit::primary(ui, &say.text(&SAVE), sound).clicked() {
                started.push(Action::Intent(kept_as(&w.typed)));
            }
            if ui.button(say.text(&REVERT)).clicked() {
                w.typed.clone_from(&kept);
                w.holidays = programme::holidays_text(&kept.holidays);
                if w.typed.start.is_empty() {
                    w.typed.start = today();
                }
            }
        } else if !kept.tasks.is_empty() {
            if ui.button(say.text(&EXPORT)).clicked() {
                started.push(Action::Start(Intent::new(PROGRAMME_EXPORT)));
            }
            if ui.button(say.text(&DRAW)).clicked() {
                started.push(Action::Intent(Intent::new(PROGRAMME_DRAW)));
            }
        }
    });
    if !sound && !w.typed.tasks.is_empty() {
        kit::note(ui, &say.text(&UNSOUND));
    }
    if let (Some(derived), Some(read)) = (&w.derived, &w.read) {
        let left = read.all.saturating_sub(derived.builds.len());
        if left > 0 && !w.typed.tasks.is_empty() {
            kit::note(ui, &say.with(&LEFT, &[("count", left.to_string())]));
        }
    }
}

/// The days no work is done on besides those of the week; whether they are all days.
fn holidays(ui: &mut Ui, w: &mut Window, say: &Say<'_>) -> bool {
    kit::field(ui, &say.text(&HOLIDAYS), |ui, label| {
        ui.add(kit::edit(&mut w.holidays).char_limit(12_000))
            .labelled_by(label)
            .on_hover_text(say.text(&HOLIDAYS_HINT));
    });
    let read = programme::holidays_of(&w.holidays);
    let good = read.is_some();
    if let Some(read) = read {
        w.typed.holidays = read;
    }
    if let Some((first, last)) = w.derived.as_ref().and_then(ends) {
        let missing: Vec<(i64, i64)> = programme::fixed_holidays(first, last)
            .into_iter()
            .filter(|(d, _)| (first..last).contains(d))
            .filter(|(d, _)| !w.typed.holidays.iter().any(|(a, b)| (a..=b).contains(&d)))
            .collect();
        if good && !missing.is_empty() && ui.button(say.text(&HOLIDAYS_ADD)).clicked() {
            w.typed.holidays.extend(missing);
            w.typed.holidays.sort_unstable();
            w.holidays = programme::holidays_text(&w.typed.holidays);
        }
    }
    good
}

/// The command that keeps `programme`.
fn kept_as(programme: &Programme) -> Intent {
    let ids = |all: &[ObjectId]| all.iter().map(ToString::to_string).collect::<Vec<_>>();
    let tasks: Vec<_> = programme
        .tasks
        .iter()
        .map(|t| {
            json!({
                "id": t.id,
                "name": t.name.trim(),
                "days": t.days,
                "after": t.after,
                "not_before": t.not_before.trim(),
                "kinds": t.kinds,
                "storey": t.storey.map(|s| s.to_string()),
                "elements": ids(&t.elements),
                "removes": t.removes,
            })
        })
        .collect();
    Intent::new(PROGRAMME_SET)
        .with("start", programme.start.trim())
        .with("week", json!(programme.week))
        .with(
            "holidays",
            json!([programme::holidays_text(&programme.holidays)]),
        )
        .with("tasks", json!(tasks))
}

/// The first and the last day of the work.
fn ends(derived: &Derived) -> Option<(i64, i64)> {
    let first = derived.spans.iter().map(|s| s.start).min()?;
    let last = derived.spans.iter().map(|s| s.end).max()?;
    Some((first, last.max(first + 1)))
}

/// The tasks one under the other, each with its bar over the days.
#[allow(clippy::cast_precision_loss, reason = "days of a calendar on a screen")]
#[allow(clippy::too_many_lines, reason = "one step after the other")]
fn chart(ui: &mut Ui, w: &mut Window, say: &Say<'_>) {
    let Some(derived) = &w.derived else {
        return;
    };
    let Some((first, last)) = ends(derived) else {
        return;
    };
    let t = arc_ui::theme::tokens(ui);
    let row = t.metrics.row_height;
    let names = row * 8.0;
    let font = egui::TextStyle::Body.resolve(ui.style());
    let small = egui::TextStyle::Small.resolve(ui.style());
    let width = (ui.available_width() - names - row).max(row * 8.0);
    let scale = width / (last - first) as f32;
    let spans: BTreeMap<u32, Span> = derived
        .of
        .tasks
        .iter()
        .map(|t| t.id)
        .zip(derived.spans.iter().copied())
        .collect();
    let day = w.day;
    let mut picked = None;
    // The months over the bars.
    let (band, _) = ui.allocate_exact_size(vec2(names + width, row), Sense::hover());
    let mut free = band.left() + names;
    for at in first..last {
        let (_, _, d) = date_of(at);
        let x = band.left() + names + (at - first) as f32 * scale;
        if (at == first || d == 1) && x >= free {
            let text = written(at, say);
            let shown = ui.painter().text(
                pos2(x, band.center().y),
                egui::Align2::LEFT_CENTER,
                text,
                small.clone(),
                t.colors.text_muted,
            );
            free = shown.right() + row * 0.5;
        }
    }
    egui::ScrollArea::vertical()
        .id_salt("programme-tasks")
        .max_height(row * 10.0)
        .auto_shrink([false, true])
        .show_rows(ui, row, w.typed.tasks.len(), |ui, rows| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for task in w.typed.tasks.get(rows).unwrap_or_default() {
                let (rect, response) =
                    ui.allocate_exact_size(vec2(names + width, row), Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, &task.name)
                });
                if response.clicked() {
                    picked = Some(task.id);
                }
                let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
                if w.shown == Some(task.id) {
                    painter.rect_filled(rect, 0.0, t.colors.selection);
                } else if response.hovered() {
                    painter.rect_filled(rect, 0.0, t.colors.hover);
                }
                let from = rect.left() + names;
                painter
                    .with_clip_rect(
                        egui::Rect::from_min_max(rect.min, pos2(from - 4.0, rect.bottom()))
                            .intersect(ui.clip_rect()),
                    )
                    .text(
                        pos2(rect.left() + 4.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        &task.name,
                        font.clone(),
                        t.colors.text,
                    );
                let Some(span) = spans.get(&task.id) else {
                    continue;
                };
                let x = |d: i64| from + (d - first) as f32 * scale;
                let color = if span.critical {
                    t.colors.warning
                } else {
                    t.colors.accent
                };
                if span.end == span.start {
                    painter.circle_filled(pos2(x(span.start), rect.center().y), row * 0.2, color);
                } else {
                    let bar = egui::Rect::from_min_max(
                        pos2(x(span.start), rect.top() + row * 0.25),
                        pos2(
                            x(span.end).max(x(span.start) + 2.0),
                            rect.bottom() - row * 0.25,
                        ),
                    );
                    painter.rect_filled(bar, 2.0, color);
                }
                if let Some(day) = day {
                    #[allow(
                        clippy::cast_possible_truncation,
                        reason = "days on a chart a few meters wide"
                    )]
                    let at = from + (day - first as f64) as f32 * scale;
                    painter.vline(at, rect.y_range(), (1.0, t.colors.text));
                }
                response.on_hover_text(format!(
                    "{}\n{} – {}",
                    task.name,
                    written(span.start, say),
                    written((span.end - 1).max(span.start), say)
                ));
            }
        });
    if picked.is_some() {
        w.shown = picked;
    }
}

/// The slider of the days, and the button that lets the building rise.
#[allow(clippy::cast_precision_loss, reason = "days of a calendar")]
fn days(ui: &mut Ui, w: &mut Window, say: &Say<'_>) {
    let Some((first, last)) = w.derived.as_ref().and_then(ends) else {
        return;
    };
    let (from, to) = (first as f64 - 1.0, last as f64);
    if w.playing {
        let step = f64::from(ui.input(|i| i.stable_dt)).min(0.2) * (to - from) / PLAYED;
        let day = w.day.unwrap_or(from) + step;
        w.playing = day < to;
        w.day = Some(day.min(to));
        ui.ctx().request_repaint();
    }
    ui.horizontal(|ui| {
        let pressed = if w.playing {
            ui.button(say.text(&STOP)).clicked()
        } else {
            kit::action(ui, "play", &say.text(&PLAY), true).clicked()
        };
        if pressed {
            w.playing = !w.playing;
            // From the start again once it is over.
            if w.playing && w.day.is_none_or(|d| d >= to) {
                w.day = Some(from);
            }
        }
        let mut day = w.day.unwrap_or(to);
        ui.spacing_mut().slider_width = (ui.available_width() * 0.5).max(80.0);
        let slider = egui::Slider::new(&mut day, from..=to).show_value(false);
        let moved = ui.add(slider).on_hover_text(say.text(&DAY));
        if moved.changed() {
            w.day = Some(day);
            w.playing = false;
        }
        if let Some(day) = w.day {
            #[allow(clippy::cast_possible_truncation, reason = "a day of a calendar")]
            let day = day.floor() as i64;
            ui.label(written(day.max(first), say));
            if ui.button(say.text(&ALL)).clicked() {
                w.show_all();
            }
        }
    });
    let (Some(day), Some(derived)) = (w.day, &w.derived) else {
        return;
    };
    #[allow(clippy::cast_possible_truncation, reason = "a day of a calendar")]
    let day = day.floor() as i64;
    let now: Vec<&str> = derived
        .of
        .tasks
        .iter()
        .zip(&derived.spans)
        .filter(|(_, s)| (s.start..s.end).contains(&day))
        .map(|(t, _)| t.name.as_str())
        .collect();
    let mut list = now
        .iter()
        .take(NAMES)
        .copied()
        .collect::<Vec<_>>()
        .join(", ");
    if now.len() > NAMES {
        list.push_str(" …");
    }
    kit::note(ui, &say.with(&NOW, &[("list", list)]));
}

/// The fields of the chosen task.
#[allow(clippy::too_many_lines, reason = "one step after the other")]
fn form(ui: &mut Ui, w: &mut Window, selected: &[ObjectId], say: &Say<'_>) {
    let Some(at) = w.typed.tasks.iter().position(|t| Some(t.id) == w.shown) else {
        return;
    };
    let others: Vec<(u32, String)> = w
        .typed
        .tasks
        .iter()
        .filter(|t| Some(t.id) != w.shown)
        .map(|t| (t.id, t.name.clone()))
        .collect();
    let storeys = w.read.as_ref().map_or(&[][..], |r| &r.storeys);
    let task = &mut w.typed.tasks[at];
    ui.separator();
    kit::field(ui, &say.text(&NAME), |ui, label| {
        ui.add(kit::edit(&mut task.name).char_limit(200))
            .labelled_by(label);
    });
    kit::field(ui, &say.text(&DAYS), |ui, label| {
        ui.add(kit::number(&mut task.days).range(0..=MAX_DAYS).speed(0.1))
            .labelled_by(label);
    });
    kit::field(ui, &say.text(&NOT_BEFORE), |ui, label| {
        ui.add(kit::edit(&mut task.not_before).char_limit(10))
            .labelled_by(label);
    });
    kit::field(ui, &say.text(&AFTER), |ui, _| {
        let names: Vec<&str> = others
            .iter()
            .filter(|(id, _)| task.after.contains(id))
            .map(|(_, n)| n.as_str())
            .collect();
        let shown = if names.is_empty() {
            say.text(&NONE)
        } else {
            names.join(", ")
        };
        kit::combo("programme-after")
            .selected_text(shown)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| {
                for (id, name) in &others {
                    let mut on = task.after.contains(id);
                    if ui.checkbox(&mut on, name).changed() {
                        task.after.retain(|a| a != id);
                        if on {
                            task.after.push(*id);
                        }
                    }
                }
            });
    });
    kit::field(ui, &say.text(&STOREY), |ui, _| {
        let every = say.text(&EVERY_STOREY);
        let shown = storeys
            .iter()
            .find(|(id, _)| Some(*id) == task.storey)
            .map_or_else(|| every.clone(), |(_, n)| n.clone());
        kit::combo("programme-storey")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut task.storey, None, every);
                for (id, name) in storeys {
                    ui.selectable_value(&mut task.storey, Some(*id), name);
                }
            });
    });
    let kind_name = |key: &str| {
        crate::properties::kind_message(key)
            .map_or_else(|| key.to_owned(), |id| (say.message)(id, &[]))
    };
    kit::field(ui, &say.text(&KINDS), |ui, _| {
        let names: Vec<String> = task.kinds.iter().map(|k| kind_name(k)).collect();
        let shown = if names.is_empty() {
            say.text(&NONE)
        } else {
            names.join(", ")
        };
        kit::combo("programme-kinds")
            .selected_text(shown)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| {
                for key in BUILT {
                    let mut on = task.kinds.iter().any(|k| k == key);
                    if ui.checkbox(&mut on, kind_name(key)).changed() {
                        task.kinds.retain(|k| k != key);
                        if on {
                            task.kinds.push(key.to_owned());
                        }
                    }
                }
            });
    });
    ui.checkbox(&mut task.removes, say.text(&REMOVES));
    let mut gone = false;
    ui.horizontal_wrapped(|ui| {
        let words = [("count", selected.len().to_string())];
        let take = egui::Button::new(say.with(&TAKE, &words));
        if ui.add_enabled(!selected.is_empty(), take).clicked() {
            let new = selected.iter().filter(|id| !task.elements.contains(id));
            let new: Vec<ObjectId> = new.copied().collect();
            task.elements.extend(new);
        }
        if !task.elements.is_empty() {
            let words = [("count", task.elements.len().to_string())];
            kit::muted(ui, say.with(&TAKEN, &words));
            if ui.button(say.text(&GIVE_BACK)).clicked() {
                task.elements.clear();
            }
        }
        gone = kit::danger(ui, &say.text(&DELETE)).clicked();
    });
    let id = task.id;
    if gone {
        let task = w.typed.tasks.remove(at);
        // Those that waited for it wait for what it waited for.
        for other in &mut w.typed.tasks {
            if other.after.contains(&id) {
                other.after.retain(|a| *a != id);
                for a in &task.after {
                    if !other.after.contains(a) {
                        other.after.push(*a);
                    }
                }
            }
        }
        w.shown = None;
    } else {
        // An element is built once: by the task that took it last.
        let own = w.typed.tasks[at].elements.clone();
        for (k, other) in w.typed.tasks.iter_mut().enumerate() {
            if k != at && !other.elements.is_empty() {
                other.elements.retain(|e| !own.contains(e));
            }
        }
    }
}
