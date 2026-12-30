//! The window of the low voltage: the data cabinets and alarm panels with their devices, ports,
//! loops and cable, what is left out, and the button that places the devices.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::low_voltage::LOW_VOLTAGE_LAY_OUT;
use archbuilder_commands::structure::OBJECT_SELECT;
use archbuilder_model::low_voltage::{self, Finding, Report};
use archbuilder_model::units;

use crate::performance_window::{Message, Say};
use crate::properties::kit;
use crate::worked::Worked;

const TITLE: Message = Message {
    message_id: "ab-low-voltage-title",
};
const RUNNING: Message = Message {
    message_id: "ab-low-voltage-running",
};
const FAILED: Message = Message {
    message_id: "ab-low-voltage-failed",
};
const NONE: Message = Message {
    message_id: "ab-low-voltage-none",
};
const NO_ROOMS: Message = Message {
    message_id: "ab-low-voltage-no-rooms",
};
const DATA_CENTER: Message = Message {
    message_id: "ab-low-voltage-data-center",
};
const ALARM_CENTER: Message = Message {
    message_id: "ab-low-voltage-alarm-center",
};
const DATA_VALUE: Message = Message {
    message_id: "ab-low-voltage-data-value",
};
const ALARM_VALUE: Message = Message {
    message_id: "ab-low-voltage-alarm-value",
};
const FINDINGS: Message = Message {
    message_id: "ab-low-voltage-findings",
};
const UNCOVERED: Message = Message {
    message_id: "ab-low-voltage-uncovered",
};
const LONG: Message = Message {
    message_id: "ab-low-voltage-long",
};
const FAR: Message = Message {
    message_id: "ab-low-voltage-far",
};
const NO_CABINET: Message = Message {
    message_id: "ab-low-voltage-no-cabinet",
};
const NO_PANEL: Message = Message {
    message_id: "ab-low-voltage-no-panel",
};
const DATA: Message = Message {
    message_id: "ab-low-voltage-data",
};
const WIRELESS: Message = Message {
    message_id: "ab-low-voltage-wireless",
};
const ALARM: Message = Message {
    message_id: "ab-low-voltage-alarm",
};
const LAY_OUT: Message = Message {
    message_id: "ab-low-voltage-lay-out",
};
const LAY_OUT_HINT: Message = Message {
    message_id: "ab-low-voltage-lay-out-hint",
};
const LIMITS: Message = Message {
    message_id: "ab-low-voltage-limits",
};

struct Window {
    open: bool,
    worked: Worked<Report>,
    data: bool,
    wireless: bool,
    alarm: bool,
}

impl Window {
    const fn new() -> Self {
        Self {
            open: false,
            worked: Worked::new(),
            data: true,
            wireless: true,
            alarm: true,
        }
    }
}

thread_local! {
    static WINDOW: RefCell<Window> = const { RefCell::new(Window::new()) };
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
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
            *w = Window::new();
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
            .id(egui::Id::unique("ab-low-voltage"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 16.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                let Some(done) = w.worked.follow(&snapshot, ui.ctx(), low_voltage::report) else {
                    kit::note(ui, &say.text(&RUNNING));
                    return;
                };
                let Some(report) = done else {
                    kit::note(ui, &say.text(&FAILED));
                    return;
                };
                if !report.rooms {
                    kit::note(ui, &say.text(&NO_ROOMS));
                    return;
                }
                centers(ui, report, &selected, &say, &mut started);
                findings(ui, report, &selected, &say, &mut started);
                ui.separator();
                for (on, label) in [
                    (&mut w.data, &DATA),
                    (&mut w.wireless, &WIRELESS),
                    (&mut w.alarm, &ALARM),
                ] {
                    ui.checkbox(on, say.text(label));
                }
                let ready = w.data || w.wireless || w.alarm;
                if kit::primary(ui, &say.text(&LAY_OUT), ready)
                    .on_hover_text(say.text(&LAY_OUT_HINT))
                    .clicked()
                {
                    started.push(
                        Intent::new(LOW_VOLTAGE_LAY_OUT)
                            .with("data", w.data)
                            .with("wireless", w.wireless)
                            .with("alarm", w.alarm),
                    );
                }
                kit::note(ui, &say.text(&LIMITS));
            });
        if !stays {
            *w = Window::new();
        }
        cx.actions.extend(started.into_iter().map(Action::Start));
    });
}

/// One row that selects the element `id` when it is clicked.
pub(crate) fn element(
    ui: &mut Ui,
    (id, label, note): (ObjectId, &str, &str),
    icon: Option<&'static str>,
    selected: &[ObjectId],
    started: &mut Vec<Intent>,
) {
    let row = kit::Row {
        label,
        icon,
        note,
        selected: selected.contains(&id),
        ..kit::Row::default()
    };
    if kit::row(ui, &row, |_| {}).on_hover_text(note).clicked() {
        started.push(Intent::new(OBJECT_SELECT).with("objects", vec![id.to_string()]));
    }
}

fn centers(
    ui: &mut Ui,
    report: &Report,
    selected: &[ObjectId],
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) {
    if report.centers.is_empty() {
        kit::note(ui, &say.text(&NONE));
    }
    for c in &report.centers {
        let (label, value) = if c.alarm {
            (&ALARM_CENTER, &ALARM_VALUE)
        } else {
            (&DATA_CENTER, &DATA_VALUE)
        };
        let label = say.with(label, &[("name", c.name.clone())]);
        let note = say.with(
            value,
            &[
                ("count", c.devices.values().sum::<usize>().to_string()),
                ("units", c.units.to_string()),
                ("cable", say.number(c.cable, 0)),
                ("longest", say.number(c.longest, 0)),
            ],
        );
        element(ui, (c.id, &label, &note), None, selected, started);
    }
}

fn findings(
    ui: &mut Ui,
    report: &Report,
    selected: &[ObjectId],
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) {
    if report.findings.is_empty() {
        return;
    }
    kit::muted(ui, say.text(&FINDINGS));
    let height = arc_ui::theme::tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("low-voltage-findings")
        .max_height(height * 6.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for finding in &report.findings {
                let (id, name, note) = match finding {
                    Finding::Uncovered(id, name, open) => {
                        let open = say.number(open * 100.0, 0);
                        (id, name, say.with(&UNCOVERED, &[("open", open)]))
                    }
                    Finding::Long(id, name, long) => {
                        let long = say.number(*long, 0);
                        (id, name, say.with(&LONG, &[("long", long)]))
                    }
                    Finding::Far(id, name) => (id, name, say.text(&FAR)),
                    Finding::NoCenter(id, name, true) => (id, name, say.text(&NO_PANEL)),
                    Finding::NoCenter(id, name, false) => (id, name, say.text(&NO_CABINET)),
                };
                element(ui, (*id, name, &note), Some("warnings"), selected, started);
            }
        });
}
