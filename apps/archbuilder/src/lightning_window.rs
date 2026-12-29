//! The window of the protection against lightning: whether each building needs it, the conductors a
//! level asks for and what the ground makes of them, and buttons that place or remove them.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, RichText, Ui, Vec2};
use archbuilder_commands::lightning::PLACE as PLACE_COMMAND;
use archbuilder_model::lightning::{
    self, Layout, Level, Part, RESISTANCE as OHMS, SOIL_RANGE, STRIKES_RANGE, Shape, Site,
};
use archbuilder_model::units;

use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-lightning-title",
};
const NONE: Message = Message {
    message_id: "ab-lightning-none",
};
const STRIKES: Message = Message {
    message_id: "ab-lightning-strikes",
};
const AROUND: Message = Message {
    message_id: "ab-lightning-around",
};
const AROUND_HIGHER: Message = Message {
    message_id: "ab-lightning-around-higher",
};
const AROUND_EQUAL: Message = Message {
    message_id: "ab-lightning-around-equal",
};
const AROUND_ALONE: Message = Message {
    message_id: "ab-lightning-around-alone",
};
const AROUND_HILL: Message = Message {
    message_id: "ab-lightning-around-hill",
};
const BUILD: Message = Message {
    message_id: "ab-lightning-build",
};
const BUILD_METAL: Message = Message {
    message_id: "ab-lightning-build-metal",
};
const BUILD_USUAL: Message = Message {
    message_id: "ab-lightning-build-usual",
};
const BUILD_WOOD: Message = Message {
    message_id: "ab-lightning-build-wood",
};
const INSIDE: Message = Message {
    message_id: "ab-lightning-inside",
};
const INSIDE_LITTLE: Message = Message {
    message_id: "ab-lightning-inside-little",
};
const INSIDE_USUAL: Message = Message {
    message_id: "ab-lightning-inside-usual",
};
const INSIDE_VALUABLE: Message = Message {
    message_id: "ab-lightning-inside-valuable",
};
const INSIDE_ONLY: Message = Message {
    message_id: "ab-lightning-inside-only",
};
const PEOPLE: Message = Message {
    message_id: "ab-lightning-people",
};
const PEOPLE_NONE: Message = Message {
    message_id: "ab-lightning-people-none",
};
const PEOPLE_USUAL: Message = Message {
    message_id: "ab-lightning-people-usual",
};
const PEOPLE_CROWD: Message = Message {
    message_id: "ab-lightning-people-crowd",
};
const AFTER: Message = Message {
    message_id: "ab-lightning-after",
};
const AFTER_NONE: Message = Message {
    message_id: "ab-lightning-after-none",
};
const AFTER_SERVICE: Message = Message {
    message_id: "ab-lightning-after-service",
};
const AFTER_HARM: Message = Message {
    message_id: "ab-lightning-after-harm",
};
const BUILDING: Message = Message {
    message_id: "ab-lightning-building",
};
const NEEDED: Message = Message {
    message_id: "ab-lightning-needed",
};
const MORE: Message = Message {
    message_id: "ab-lightning-more",
};
const NOT_NEEDED: Message = Message {
    message_id: "ab-lightning-not-needed",
};
const LEVEL: Message = Message {
    message_id: "ab-lightning-level",
};
const SOIL: Message = Message {
    message_id: "ab-lightning-soil",
};
const SIZES: Message = Message {
    message_id: "ab-lightning-sizes",
};
const LAYOUT: Message = Message {
    message_id: "ab-lightning-layout",
};
const RESISTANCE: Message = Message {
    message_id: "ab-lightning-resistance",
};
const RADIUS: Message = Message {
    message_id: "ab-lightning-radius",
};
const APART: Message = Message {
    message_id: "ab-lightning-apart",
};
const TOO_MANY: Message = Message {
    message_id: "ab-lightning-too-many",
};
const PLACE: Message = Message {
    message_id: "ab-lightning-place",
};
const REMOVE: Message = Message {
    message_id: "ab-lightning-remove",
};
const LIMITS: Message = Message {
    message_id: "ab-lightning-limits",
};

type Choices = [(f64, Message)];
const AROUNDS: &Choices = &[
    (0.25, AROUND_HIGHER),
    (0.5, AROUND_EQUAL),
    (1.0, AROUND_ALONE),
    (2.0, AROUND_HILL),
];
const BUILDS: &Choices = &[(0.5, BUILD_METAL), (1.0, BUILD_USUAL), (2.0, BUILD_WOOD)];
const INSIDES: &Choices = &[
    (0.5, INSIDE_LITTLE),
    (1.0, INSIDE_USUAL),
    (2.0, INSIDE_VALUABLE),
    (3.0, INSIDE_ONLY),
];
const PEOPLES: &Choices = &[(0.5, PEOPLE_NONE), (3.0, PEOPLE_USUAL), (7.0, PEOPLE_CROWD)];
const AFTERS: &Choices = &[(1.0, AFTER_NONE), (5.0, AFTER_SERVICE), (10.0, AFTER_HARM)];

struct Window {
    open: bool,
    site: Site,
    level: Level,
    soil: f64,
    read: Option<(Snapshot, Vec<Shape>)>,
    laid: Option<(Level, f64, Vec<Option<Layout>>)>,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window {
        open: false,
        site: Site::default(),
        level: Level::default(),
        soil: 100.0,
        read: None,
        laid: None,
    });
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| {
        w.open = !w.open;
        w.read = None;
        w.laid = None;
    });
}

impl Window {
    fn derive(&mut self, snapshot: &Snapshot) {
        if !self.read.as_ref().is_some_and(|r| r.0.ptr_eq(snapshot)) {
            let first = self.read.is_none();
            let shapes = lightning::shapes(snapshot);
            if first {
                // The strongest a building needs.
                let needed = shapes.iter().filter_map(|s| s.need(&self.site).level);
                self.level = needed.min_by_key(|l| l.code()).unwrap_or_default();
            }
            self.read = Some((snapshot.clone(), shapes));
            self.laid = None;
        }
        #[expect(clippy::float_cmp, reason = "the very value typed")]
        let same = (self.laid.as_ref()).is_some_and(|l| l.0 == self.level && l.1 == self.soil);
        if let Some((_, shapes)) = &self.read
            && !same
        {
            let lay = |s| lightning::lay(snapshot, s, self.level, self.soil);
            self.laid = Some((self.level, self.soil, shapes.iter().map(lay).collect()));
        }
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
            w.open = false;
            return;
        };
        w.derive(&snapshot);
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let mut made = None;
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-lightning"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 17.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                tall(ui, |ui| {
                    if w.read.as_ref().is_none_or(|r| r.1.is_empty()) {
                        kit::note(ui, &say.text(&NONE));
                    } else {
                        need(ui, w, &say);
                        ui.separator();
                        made = layout(ui, w, &say);
                    }
                    kit::note(ui, &say.text(&LIMITS));
                });
            });
        w.open = stays;
        cx.actions.extend(made);
    });
}

fn choice(ui: &mut Ui, say: &Say<'_>, title: &Message, value: &mut f64, all: &Choices) {
    let is = |v: f64, now: f64| (v - now).abs() < 1.0e-9;
    kit::field(ui, &say.text(title), |ui, label| {
        let now = all.iter().find(|c| is(c.0, *value));
        kit::combo(title.message_id)
            .selected_text(now.map(|c| say.text(&c.1)).unwrap_or_default())
            .show_ui(ui, |ui| {
                for (v, message) in all {
                    ui.selectable_value(value, *v, say.text(message));
                }
            })
            .response
            .labelled_by(label);
    });
}

fn number(ui: &mut Ui, title: &str, value: &mut f64, range: (f64, f64), speed: f64) {
    kit::field(ui, title, |ui, label| {
        let field = kit::number(value).range(range.0..=range.1).speed(speed);
        ui.add(field.max_decimals(1)).labelled_by(label);
    });
}

fn need(ui: &mut Ui, w: &mut Window, say: &Say<'_>) {
    let site = &mut w.site;
    number(
        ui,
        &say.text(&STRIKES),
        &mut site.strikes,
        STRIKES_RANGE,
        0.1,
    );
    choice(ui, say, &AROUND, &mut site.around, AROUNDS);
    choice(ui, say, &BUILD, &mut site.build, BUILDS);
    choice(ui, say, &INSIDE, &mut site.inside, INSIDES);
    choice(ui, say, &PEOPLE, &mut site.people, PEOPLES);
    choice(ui, say, &AFTER, &mut site.after, AFTERS);
    let shapes = w.read.iter().flat_map(|r| &r.1);
    for (k, shape) in shapes.enumerate() {
        let need = shape.need(&w.site);
        ui.add_space(4.0);
        ui.strong(say.with(
            &BUILDING,
            &[
                ("number", (k + 1).to_string()),
                ("height", say.number(shape.high(), 1)),
                ("area", say.number(need.area, 0)),
            ],
        ));
        let mut words = vec![
            ("takes", say.number(need.takes, 4)),
            ("may", say.number(need.may, 4)),
        ];
        match need.level {
            Some(level) => {
                words.push(("level", level.code().to_string()));
                ui.label(say.with(&NEEDED, &words));
                if need.catch > Level::One.catches() {
                    wrong(ui, &say.text(&MORE));
                }
            }
            None => {
                ui.label(say.with(&NOT_NEEDED, &words));
            }
        }
    }
}

fn wrong(ui: &mut Ui, text: &str) {
    let color = arc_ui::theme::tokens(ui).colors.error;
    ui.label(RichText::new(text).color(color));
}

fn layout(ui: &mut Ui, w: &mut Window, say: &Say<'_>) -> Option<Action> {
    ui.horizontal(|ui| {
        ui.label(say.text(&LEVEL));
        for level in Level::ALL {
            ui.radio_value(&mut w.level, level, level.code().to_string());
        }
    });
    number(ui, &say.text(&SOIL), &mut w.soil, SOIL_RANGE, 1.0);
    let level = w.level;
    ui.label(say.with(
        &SIZES,
        &[
            ("mesh", say.number(level.mesh(), 0)),
            ("spacing", say.number(level.spacing(), 0)),
            ("sphere", say.number(level.sphere(), 0)),
        ],
    ));
    let laid = w.laid.iter().flat_map(|l| &l.2);
    let mut any = false;
    for laid in laid {
        ui.add_space(4.0);
        let Some(laid) = laid else {
            wrong(ui, &say.text(&TOO_MANY));
            continue;
        };
        any = true;
        let all = [
            Part::Roof,
            Part::Terminal,
            Part::Down,
            Part::Ring,
            Part::Rod,
        ];
        let length: f64 = all.iter().map(|p| laid.length(*p)).sum();
        ui.label(say.with(
            &LAYOUT,
            &[
                ("terminals", laid.count(Part::Terminal).to_string()),
                ("downs", laid.count(Part::Down).to_string()),
                ("rods", laid.count(Part::Rod).to_string()),
                ("length", say.number(length, 0)),
            ],
        ));
        for (message, value, limit, holds) in [
            (&RESISTANCE, laid.resistance, OHMS, laid.resistance <= OHMS),
            (&RADIUS, laid.radius, laid.reach, laid.radius >= laid.reach),
        ] {
            let words = [
                ("value", say.number(value, 1)),
                ("limit", say.number(limit, 1)),
            ];
            let text = say.with(message, &words);
            if holds {
                ui.label(text);
            } else {
                wrong(ui, &text);
            }
        }
        ui.label(say.with(&APART, &[("value", say.number(laid.apart, 2))]));
    }
    let mut made = None;
    ui.horizontal(|ui| {
        if kit::primary(ui, &say.text(&PLACE), any).clicked() {
            made = Some(Action::Intent(
                Intent::new(PLACE_COMMAND)
                    .with("level", level.code())
                    .with("soil", w.soil),
            ));
        }
        if ui.button(say.text(&REMOVE)).clicked() {
            made = Some(Action::Intent(
                Intent::new(PLACE_COMMAND).with("remove", true),
            ));
        }
    });
    made
}
