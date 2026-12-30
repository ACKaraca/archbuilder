//! The window of rain and waste water: what each gutter, open slab, drain and stack carries and
//! what is wrong with it, what the calculation goes by, and the buttons that make downpipes and
//! give the pipes their size. The figures are worked out again after every change of the model
//! while the window is open, and never stored.

use std::cell::RefCell;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::drainage::{DRAINAGE_DOWNPIPES, DRAINAGE_SET, DRAINAGE_SITE};
use archbuilder_commands::sizing::SYSTEM_SIZE;
use archbuilder_commands::structure::OBJECT_SELECT;
use archbuilder_model::drainage::{
    self, Catchment, Drain, FALL_RANGE, Finding, INTENSITY_RANGE, PIPE_RANGE, Rain, Rules,
    USAGE_RANGE, YEARLY_RANGE,
};
use archbuilder_model::site_drain::{COVER_RANGE, OFFSET_RANGE};
use archbuilder_model::units;

use crate::performance_window::{Message, Say};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-drainage-title",
};
const RUNNING: Message = Message {
    message_id: "ab-drainage-running",
};
const FAILED: Message = Message {
    message_id: "ab-drainage-failed",
};
const RAIN: Message = Message {
    message_id: "ab-drainage-rain",
};
const NO_RAIN: Message = Message {
    message_id: "ab-drainage-no-rain",
};
const RAIN_LINE: Message = Message {
    message_id: "ab-drainage-rain-line",
};
const EAVES_LINE: Message = Message {
    message_id: "ab-drainage-eaves-line",
};
const GUTTER_PARTS: Message = Message {
    message_id: "ab-drainage-gutter-parts",
};
const SLAB_PARTS: Message = Message {
    message_id: "ab-drainage-slab-parts",
};
const GUTTER_SMALL: Message = Message {
    message_id: "ab-drainage-gutter-small",
};
const CISTERN: Message = Message {
    message_id: "ab-drainage-cistern",
};
const DOWNPIPES: Message = Message {
    message_id: "ab-drainage-downpipes",
};
const DRAINS: Message = Message {
    message_id: "ab-drainage-drains",
};
const NO_DRAINS: Message = Message {
    message_id: "ab-drainage-no-drains",
};
const DRAIN_LINE: Message = Message {
    message_id: "ab-drainage-drain-line",
};
const DRAIN_PARTS: Message = Message {
    message_id: "ab-drainage-drain-parts",
};
const UPRIGHT_PARTS: Message = Message {
    message_id: "ab-drainage-upright-parts",
};
const UNVENTED_LINE: Message = Message {
    message_id: "ab-drainage-unvented-line",
};
const SMALL: Message = Message {
    message_id: "ab-drainage-small",
};
const FLAT: Message = Message {
    message_id: "ab-drainage-flat",
};
const RISING: Message = Message {
    message_id: "ab-drainage-rising",
};
const NO_VENT: Message = Message {
    message_id: "ab-drainage-no-vent",
};
const SIZE: Message = Message {
    message_id: "ab-drainage-size",
};
const SITE: Message = Message {
    message_id: "ab-drainage-site",
};
const SITE_SOIL: Message = Message {
    message_id: "ab-drainage-site-soil",
};
const SITE_RAIN: Message = Message {
    message_id: "ab-drainage-site-rain",
};
const SITE_OFFSET: Message = Message {
    message_id: "ab-drainage-site-offset",
};
const SITE_COVER: Message = Message {
    message_id: "ab-drainage-site-cover",
};
const SITE_LAY: Message = Message {
    message_id: "ab-drainage-site-lay",
};
const SITE_HINT: Message = Message {
    message_id: "ab-drainage-site-hint",
};
const RULES: Message = Message {
    message_id: "ab-drainage-rules",
};
const INTENSITY: Message = Message {
    message_id: "ab-drainage-intensity",
};
const PIPE: Message = Message {
    message_id: "ab-drainage-pipe",
};
const YEARLY: Message = Message {
    message_id: "ab-drainage-yearly",
};
const USAGE: Message = Message {
    message_id: "ab-drainage-usage",
};
const USAGE_HINT: Message = Message {
    message_id: "ab-drainage-usage-hint",
};
const FALL: Message = Message {
    message_id: "ab-drainage-fall",
};
const KEEP: Message = Message {
    message_id: "ab-drainage-keep",
};
const COPY: Message = Message {
    message_id: "ab-drainage-copy",
};
const LIMITS: Message = Message {
    message_id: "ab-drainage-limits",
};

/// What is asked of the pipes outside.
struct Site {
    soil: bool,
    rain: bool,
    offset: f64,
    cover: f64,
}

impl Default for Site {
    fn default() -> Self {
        Self {
            soil: true,
            rain: true,
            offset: 1.5,
            cover: 0.8,
        }
    }
}

/// What was worked out of one model.
struct Figures {
    rules: Rules,
    rain: Vec<Rain>,
    drains: Vec<Drain>,
    unvented: Vec<(ObjectId, String, f64)>,
}

struct Outcome {
    of: Snapshot,
    /// `None` when the work broke off.
    figures: Option<Figures>,
}

#[derive(Default)]
struct Window {
    open: bool,
    running: Option<(Snapshot, Receiver<Outcome>)>,
    outcome: Option<Outcome>,
    /// The rules being typed, and those of the project they were read from.
    typed: Option<(Rules, Rules)>,
    site: Site,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window::default());
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
}

impl Window {
    /// Takes finished figures, and starts new ones when the last are of another model.
    fn follow(&mut self, snapshot: &Snapshot, ctx: &egui::Context) {
        if let Some((of, done)) = &self.running {
            match done.try_recv() {
                Ok(outcome) => self.outcome = Some(outcome),
                // The work broke off: say so, and do not start it again on the same model.
                Err(TryRecvError::Disconnected) => {
                    self.outcome = Some(Outcome {
                        of: of.clone(),
                        figures: None,
                    });
                }
                Err(TryRecvError::Empty) => return,
            }
            self.running = None;
        }
        if self.outcome.as_ref().is_some_and(|o| o.of.ptr_eq(snapshot)) {
            return;
        }
        let (send, done) = channel();
        let (of, ctx) = (snapshot.clone(), ctx.clone());
        self.running = Some((of.clone(), done));
        std::thread::spawn(move || {
            let (drains, unvented) = drainage::drains(&of);
            let figures = Some(Figures {
                rules: drainage::of(&of),
                rain: drainage::rain(&of).0,
                drains,
                unvented,
            });
            // The window may have been closed meanwhile.
            let _ = send.send(Outcome { of, figures });
            ctx.request_repaint();
        });
    }

    fn close(&mut self) {
        *self = Self::default();
    }
}

/// Draws the window while it is open and the tab shows a plan or a 3D view.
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
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let selected: Vec<ObjectId> = cx
            .view
            .as_ref()
            .map_or_else(Vec::new, |v| v.selection().to_vec());
        let mut started = Vec::new();
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-drainage"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 15.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                w.follow(&snapshot, ui.ctx());
                let Some(outcome) = &w.outcome else {
                    kit::note(ui, &say.text(&RUNNING));
                    return;
                };
                let Some(figures) = &outcome.figures else {
                    kit::note(ui, &say.text(&FAILED));
                    return;
                };
                rain(ui, figures, &selected, &say, &mut started);
                ui.separator();
                drains(ui, figures, &selected, &say, &mut started);
                ui.separator();
                outside(ui, &mut w.site, &say, &mut started);
                rules(ui, &mut w.typed, figures.rules, &say, &mut started);
                if ui.button(say.text(&COPY)).clicked() {
                    ui.ctx().copy_text(table(figures, &say));
                }
                kit::note(ui, &say.text(&LIMITS));
            });
        if !stays {
            w.close();
        }
        cx.actions.extend(started.into_iter().map(Action::Start));
    });
}

fn select(id: ObjectId) -> Intent {
    Intent::new(OBJECT_SELECT).with("objects", vec![id.to_string()])
}

/// The gutters, slabs and eaves.
fn rain(
    ui: &mut Ui,
    figures: &Figures,
    selected: &[ObjectId],
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) {
    kit::muted(ui, say.text(&RAIN));
    if figures.rain.is_empty() {
        kit::note(ui, &say.text(&NO_RAIN));
        return;
    }
    let height = arc_ui::theme::tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("drainage-rain")
        .max_height(height * 6.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for r in &figures.rain {
                let numbers = [
                    ("area", say.number(r.area, 0)),
                    ("flow", say.number(r.flow, 2)),
                    ("pipes", r.pipes.len().to_string()),
                    (
                        "needed",
                        r.needed.map_or_else(|| "–".to_owned(), |n| n.to_string()),
                    ),
                    ("length", say.number(r.length, 1)),
                    ("capacity", say.number(r.capacity, 2)),
                    ("reach", say.number(r.reach, 2)),
                ];
                let (line, parts) = match r.kind {
                    Catchment::Gutter if r.needed.is_none() => (&RAIN_LINE, Some(&GUTTER_SMALL)),
                    Catchment::Gutter => (&RAIN_LINE, Some(&GUTTER_PARTS)),
                    Catchment::Slab => (&RAIN_LINE, Some(&SLAB_PARTS)),
                    Catchment::Eaves => (&EAVES_LINE, None),
                };
                let note = say.with(line, &numbers);
                let row = kit::Row {
                    label: &r.name,
                    icon: (!r.enough).then_some("warnings"),
                    note: &note,
                    selected: selected.contains(&r.element),
                    ..kit::Row::default()
                };
                let mut response = kit::row(ui, &row, |_| {});
                if let Some(parts) = parts {
                    response = response.on_hover_text(say.with(parts, &numbers));
                }
                if response.clicked() {
                    started.push(select(r.element));
                }
            }
        });
    if let Some(volume) = drainage::cistern(&figures.rules, &figures.rain) {
        kit::note(
            ui,
            &say.with(&CISTERN, &[("volume", say.number(volume, 1))]),
        );
    }
    let bare = |r: &Rain| r.kind == Catchment::Gutter && r.pipes.is_empty() && r.needed.is_some();
    if kit::primary(ui, &say.text(&DOWNPIPES), figures.rain.iter().any(bare)).clicked() {
        started.push(Intent::new(DRAINAGE_DOWNPIPES));
    }
}

fn told(finding: Finding, say: &Say<'_>) -> String {
    say.text(match finding {
        Finding::Small => &SMALL,
        Finding::Flat => &FLAT,
        Finding::Rising => &RISING,
        Finding::Unvented | Finding::NoVent => &NO_VENT,
    })
}

/// The drains and stacks.
fn drains(
    ui: &mut Ui,
    figures: &Figures,
    selected: &[ObjectId],
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) {
    kit::muted(ui, say.text(&DRAINS));
    if figures.drains.is_empty() {
        kit::note(ui, &say.text(&NO_DRAINS));
        return;
    }
    let height = arc_ui::theme::tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("drainage-drains")
        .max_height(height * 7.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (id, name, length) in &figures.unvented {
                let note = say.with(&UNVENTED_LINE, &[("length", say.number(*length, 1))]);
                let row = kit::Row {
                    label: name,
                    icon: Some("warnings"),
                    note: &note,
                    selected: selected.contains(id),
                    ..kit::Row::default()
                };
                if kit::row(ui, &row, |_| {}).clicked() {
                    started.push(select(*id));
                }
            }
            for d in &figures.drains {
                let numbers = [
                    ("flow", say.number(d.flow, 2)),
                    ("diameter", say.number(d.diameter * 1000.0, 0)),
                    ("capacity", say.number(d.capacity, 2)),
                    ("units", say.number(d.units, 1)),
                    ("fall", say.number(d.fall.unwrap_or(0.0) * 100.0, 1)),
                ];
                let note = say.with(&DRAIN_LINE, &numbers);
                let row = kit::Row {
                    label: &d.name,
                    icon: (!d.findings.is_empty()).then_some("warnings"),
                    note: &note,
                    selected: selected.contains(&d.run),
                    ..kit::Row::default()
                };
                let parts = if d.fall.is_some() {
                    &DRAIN_PARTS
                } else {
                    &UPRIGHT_PARTS
                };
                let lines: Vec<String> = d
                    .findings
                    .iter()
                    .map(|f| told(*f, say))
                    .chain([say.with(parts, &numbers)])
                    .collect();
                if kit::row(ui, &row, |_| {})
                    .on_hover_text(lines.join("\n"))
                    .clicked()
                {
                    started.push(select(d.run));
                }
            }
        });
    if ui.button(say.text(&SIZE)).clicked() {
        started.push(Intent::new(SYSTEM_SIZE));
    }
}

/// The pipes around the building and on to the sewer.
fn outside(ui: &mut Ui, site: &mut Site, say: &Say<'_>, started: &mut Vec<Intent>) {
    kit::fold(ui, "drainage-site", &say.text(&SITE), false, |ui| {
        ui.checkbox(&mut site.soil, say.text(&SITE_SOIL));
        ui.checkbox(&mut site.rain, say.text(&SITE_RAIN));
        for (label, value, (low, high)) in [
            (&SITE_OFFSET, &mut site.offset, OFFSET_RANGE),
            (&SITE_COVER, &mut site.cover, COVER_RANGE),
        ] {
            kit::field(ui, &say.text(label), |ui, label| {
                let field = kit::number(value).range(low..=high).speed(0.05);
                ui.add(field.max_decimals(2)).labelled_by(label);
            });
        }
        let any = site.soil || site.rain;
        if kit::primary(ui, &say.text(&SITE_LAY), any).clicked() {
            started.push(
                Intent::new(DRAINAGE_SITE)
                    .with("soil", site.soil)
                    .with("rain", site.rain)
                    .with("offset", site.offset)
                    .with("cover", site.cover),
            );
        }
        kit::note(ui, &say.text(&SITE_HINT));
    });
}

/// What the calculation goes by; kept in the project with the button.
fn rules(
    ui: &mut Ui,
    typed: &mut Option<(Rules, Rules)>,
    kept: Rules,
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) {
    if typed.is_none_or(|(_, of)| of != kept) {
        *typed = Some((kept, kept));
    }
    let Some((now, _)) = typed else { return };
    kit::fold(ui, "drainage-rules", &say.text(&RULES), false, |ui| {
        for (label, value, (low, high), unit, decimals) in [
            (&INTENSITY, &mut now.intensity, INTENSITY_RANGE, 1.0, 0),
            (&PIPE, &mut now.pipe, PIPE_RANGE, 1000.0, 0),
            (&YEARLY, &mut now.yearly, YEARLY_RANGE, 1.0, 0),
            (&USAGE, &mut now.usage, USAGE_RANGE, 1.0, 2),
            (&FALL, &mut now.fall, FALL_RANGE, 100.0, 1),
        ] {
            kit::field(ui, &say.text(label), |ui, label| {
                let mut shown = *value * unit;
                let field = kit::number(&mut shown)
                    .range(low * unit..=high * unit)
                    .max_decimals(decimals);
                if ui.add(field).labelled_by(label).changed() {
                    *value = shown / unit;
                }
            });
        }
        kit::note(ui, &say.text(&USAGE_HINT));
        if kit::primary(ui, &say.text(&KEEP), *now != kept).clicked() {
            started.push(
                Intent::new(DRAINAGE_SET)
                    .with("intensity", now.intensity)
                    .with("pipe", now.pipe)
                    .with("yearly", now.yearly)
                    .with("usage", now.usage)
                    .with("fall", now.fall * 100.0),
            );
        }
    });
}

/// The figures as cells to paste into a table.
fn table(figures: &Figures, say: &Say<'_>) -> String {
    let mut out = String::new();
    for r in &figures.rain {
        let numbers = [r.area, r.flow, r.length, r.capacity].map(|v| say.number(v, 2));
        out.push_str(&format!(
            "{}\t{}\t{}\n",
            r.name,
            numbers.join("\t"),
            r.pipes.len()
        ));
    }
    for d in &figures.drains {
        let fall = d
            .fall
            .map_or_else(String::new, |f| say.number(f * 100.0, 2));
        let numbers = [d.units, d.flow, d.diameter * 1000.0, d.capacity].map(|v| say.number(v, 2));
        let found: Vec<String> = d.findings.iter().map(|f| told(*f, say)).collect();
        out.push_str(&format!(
            "{}\t{}\t{fall}\t{}\n",
            d.name,
            numbers.join("\t"),
            found.join(" ")
        ));
    }
    out
}
