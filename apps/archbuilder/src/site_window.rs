//! The window of the building site: buttons that place cranes, offices, stores and the fence, what
//! the cranes reach and lift, and the set-up and clearance in the construction programme.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, RichText, Ui, Vec2};
use archbuilder_commands::family_project::COMPONENT_PLACE;
use archbuilder_commands::landscape::ENCLOSE;
use archbuilder_commands::site_works::PROGRAMME as PROGRAMME_COMMAND;
use archbuilder_commands::structure::OBJECT_SELECT;
use archbuilder_model::site_works::{self, Lifts, Report};
use archbuilder_model::types::PROPERTY_LINE;
use archbuilder_model::{spatial, units};

use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-site-works-title",
};
const PLACE: Message = Message {
    message_id: "ab-site-works-place",
};
const CRANE: Message = Message {
    message_id: "ab-site-works-crane",
};
const OFFICE: Message = Message {
    message_id: "ab-site-works-office",
};
const STORE: Message = Message {
    message_id: "ab-site-works-store",
};
const FENCE: Message = Message {
    message_id: "ab-site-works-fence",
};
const DRAW: Message = Message {
    message_id: "ab-site-works-draw",
};
const ALONG: Message = Message {
    message_id: "ab-site-works-along",
};
const CRANES: Message = Message {
    message_id: "ab-site-works-cranes",
};
const NO_CRANE: Message = Message {
    message_id: "ab-site-works-no-crane",
};
const MOST: Message = Message {
    message_id: "ab-site-works-most",
};
const FAR: Message = Message {
    message_id: "ab-site-works-far",
};
const ROW: Message = Message {
    message_id: "ab-site-works-row",
};
const LOW: Message = Message {
    message_id: "ab-site-works-low",
};
const MEET: Message = Message {
    message_id: "ab-site-works-meet",
};
const COVERED: Message = Message {
    message_id: "ab-site-works-covered",
};
const LOADS: Message = Message {
    message_id: "ab-site-works-loads",
};
const ALL_LIFTED: Message = Message {
    message_id: "ab-site-works-all-lifted",
};
const LACKS: Message = Message {
    message_id: "ab-site-works-lacks",
};
const LACK: Message = Message {
    message_id: "ab-site-works-lack",
};
const PROGRAMME: Message = Message {
    message_id: "ab-site-works-programme",
};
const PROGRAMME_HINT: Message = Message {
    message_id: "ab-site-works-programme-hint",
};
const LIMITS: Message = Message {
    message_id: "ab-site-works-limits",
};

/// The loads listed at most.
const MOST_ROWS: usize = 200;

struct Window {
    open: bool,
    lifts: Lifts,
    found: Option<(Snapshot, Lifts, Report)>,
    line: Option<ObjectId>,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window {
        open: false,
        lifts: Lifts::default(),
        found: None,
        line: None,
    });
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| {
        w.open = !w.open;
        w.found = None;
    });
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
            w.open = false;
            return;
        };
        let current = |f: &(Snapshot, Lifts, Report)| f.0.ptr_eq(&snapshot) && f.1 == w.lifts;
        if !w.found.as_ref().is_some_and(current) {
            w.line = (spatial::objects(&snapshot, PROPERTY_LINE).first()).map(|o| o.id);
            let report = site_works::check(&snapshot, &w.lifts);
            w.found = Some((snapshot, w.lifts, report));
        }
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let mut made = None;
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-site-works"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 16.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                tall(ui, |ui| {
                    placing(ui, w, &say, &mut made);
                    ui.separator();
                    ui.strong(say.text(&CRANES));
                    results(ui, w, &say, &mut made);
                    ui.separator();
                    if ui.button(say.text(&PROGRAMME)).clicked() {
                        let start = crate::programme_window::today();
                        made = Some(Action::Intent(
                            Intent::new(PROGRAMME_COMMAND).with("start", start),
                        ));
                    }
                    kit::note(ui, &say.text(&PROGRAMME_HINT));
                });
            });
        w.open = stays;
        cx.actions.extend(made);
    });
}

fn placing(ui: &mut Ui, w: &Window, say: &Say<'_>, made: &mut Option<Action>) {
    ui.strong(say.text(&PLACE));
    ui.horizontal_wrapped(|ui| {
        for (message, key) in [
            (&CRANE, "tower_crane"),
            (&OFFICE, "site_office"),
            (&STORE, "site_store"),
        ] {
            if ui.button(say.text(message)).clicked() {
                let kind = format!("{}{key}", crate::component_picker::LIBRARY);
                *made = Some(Action::Start(
                    Intent::new(COMPONENT_PLACE).with("type", kind),
                ));
            }
        }
    });
    ui.strong(say.text(&FENCE));
    ui.horizontal_wrapped(|ui| {
        let intent = Intent::new(ENCLOSE).with("kind", "site");
        if ui.button(say.text(&DRAW)).clicked() {
            *made = Some(Action::Start(intent.clone()));
        }
        if let Some(line) = w.line
            && ui.button(say.text(&ALONG)).clicked()
        {
            *made = Some(Action::Intent(
                intent.with("property_line", line.to_string()),
            ));
        }
    });
}

fn tons(ui: &mut Ui, title: &str, value: &mut f64) {
    let mut shown = *value / 1000.0;
    kit::field(ui, title, |ui, label| {
        let field = kit::number(&mut shown).range(0.1..=500.0).speed(0.1);
        if ui.add(field.max_decimals(2)).labelled_by(label).changed() {
            *value = shown * 1000.0;
        }
    });
}

fn wrong(ui: &mut Ui, text: &str) {
    let color = arc_ui::theme::tokens(ui).colors.error;
    ui.label(RichText::new(text).color(color));
}

fn results(ui: &mut Ui, w: &mut Window, say: &Say<'_>, made: &mut Option<Action>) {
    let Some((_, _, report)) = &w.found else {
        return;
    };
    if report.cranes.is_empty() {
        kit::note(ui, &say.text(&NO_CRANE));
        return;
    }
    tons(ui, &say.text(&MOST), &mut w.lifts.most);
    tons(ui, &say.text(&FAR), &mut w.lifts.far);
    let name = |k: usize| {
        let given = report.cranes.get(k).map_or("", |c| c.name.as_str());
        if given.is_empty() {
            (k + 1).to_string()
        } else {
            given.to_owned()
        }
    };
    for (k, c) in report.cranes.iter().enumerate() {
        let words = [
            ("name", name(k)),
            ("reach", say.number(c.reach, 1)),
            ("height", say.number(c.top, 1)),
        ];
        if ui.link(say.with(&ROW, &words)).clicked() {
            *made = Some(select(c.id));
        }
    }
    for (k, lack) in &report.low {
        let words = [("name", name(*k)), ("value", say.number(*lack, 1))];
        wrong(ui, &say.with(&LOW, &words));
    }
    for [a, b] in &report.meet {
        wrong(ui, &say.with(&MEET, &[("a", name(*a)), ("b", name(*b))]));
    }
    let share = say.number(report.covered * 100.0, 0);
    ui.label(say.with(&COVERED, &[("value", share)]));
    if report.loads > 0 {
        let words = [
            ("count", report.loads.to_string()),
            ("mass", say.number(report.heaviest / 1000.0, 2)),
        ];
        ui.label(say.with(&LOADS, &words));
        if report.lacks.is_empty() {
            ui.label(say.text(&ALL_LIFTED));
        } else {
            lacking(ui, report, say, made);
        }
    }
    kit::note(ui, &say.text(&LIMITS));
}

fn lacking(ui: &mut Ui, report: &Report, say: &Say<'_>, made: &mut Option<Action>) {
    let count = report.lacks.len().to_string();
    wrong(ui, &say.with(&LACKS, &[("count", count)]));
    let height = arc_ui::theme::tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("site-works-lacks")
        .max_height(height * 6.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for load in report.lacks.iter().take(MOST_ROWS) {
                let words = [
                    ("mass", say.number(load.mass / 1000.0, 2)),
                    ("lifts", say.number(load.lifts / 1000.0, 2)),
                ];
                if ui.link(say.with(&LACK, &words)).clicked() {
                    *made = Some(select(load.id));
                }
            }
        });
}

fn select(id: ObjectId) -> Action {
    Action::Intent(Intent::new(OBJECT_SELECT).with("objects", vec![id.to_string()]))
}
