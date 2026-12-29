//! The window of earthquake and wind: the forces on every floor, how far the floors move against
//! each other and what makes the building irregular. The check is worked out again after every
//! change of the model while the window is open, and never stored.

use std::cell::RefCell;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use arc_app::shell::{Action, PanelContext};
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Pos2, Sense, Stroke, Ui, Vec2};
use archbuilder_commands::lateral::LATERAL_SET;
use archbuilder_commands::structure::OBJECT_SELECT;
use archbuilder_model::lateral::ground::Verdict;
use archbuilder_model::lateral::{self, Check, Finding, Level, Rules};
use archbuilder_model::units;

use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-lateral-title",
};
const RUNNING: Message = Message {
    message_id: "ab-lateral-running",
};
const FAILED: Message = Message {
    message_id: "ab-lateral-failed",
};
const NONE: Message = Message {
    message_id: "ab-lateral-none",
};
const PERIOD: Message = Message {
    message_id: "ab-lateral-period",
};
const WEIGHT: Message = Message {
    message_id: "ab-lateral-weight",
};
const QUAKE: Message = Message {
    message_id: "ab-lateral-quake",
};
const WIND: Message = Message {
    message_id: "ab-lateral-wind",
};
const LEVELS: Message = Message {
    message_id: "ab-lateral-levels",
};
const LEVEL_LINE: Message = Message {
    message_id: "ab-lateral-level-line",
};
const UNNAMED: Message = Message {
    message_id: "ab-lateral-unnamed",
};
const DRIFT: Message = Message {
    message_id: "ab-lateral-drift",
};
const SWAY: Message = Message {
    message_id: "ab-lateral-sway",
};
const TORSION: Message = Message {
    message_id: "ab-lateral-torsion",
};
const FORCES: Message = Message {
    message_id: "ab-lateral-forces",
};
const GOOD: Message = Message {
    message_id: "ab-lateral-good",
};
const SELECT: Message = Message {
    message_id: "ab-lateral-select",
};
const RULES: Message = Message {
    message_id: "ab-lateral-rules",
};
const CRACKED: Message = Message {
    message_id: "ab-lateral-cracked",
};
const TERRAIN: Message = Message {
    message_id: "ab-lateral-terrain",
};
const KEEP: Message = Message {
    message_id: "ab-lateral-keep",
};
const COPY: Message = Message {
    message_id: "ab-lateral-copy",
};
const LIMITS: Message = Message {
    message_id: "ab-lateral-limits",
};
const MODES: Message = Message {
    message_id: "ab-lateral-modes",
};
const MODE: Message = Message {
    message_id: "ab-lateral-mode",
};
const MODE_LINE: Message = Message {
    message_id: "ab-lateral-mode-line",
};
const RESPONSE: Message = Message {
    message_id: "ab-lateral-response",
};
const RAISED: Message = Message {
    message_id: "ab-lateral-raised",
};
const SHEAR: Message = Message {
    message_id: "ab-lateral-shear",
};
const SWING: Message = Message {
    message_id: "ab-lateral-swing",
};
const SNOW: Message = Message {
    message_id: "ab-lateral-snow-load",
};
const GROUND: Message = Message {
    message_id: "ab-lateral-ground",
};
const GROUND_NONE: Message = Message {
    message_id: "ab-lateral-ground-none",
};
const GROUND_LINE: Message = Message {
    message_id: "ab-lateral-ground-line",
};
const GROUND_PILES: Message = Message {
    message_id: "ab-lateral-ground-piles",
};
const GROUND_NOTE: Message = Message {
    message_id: "ab-lateral-ground-note",
};
/// The terrains, by their number.
const TERRAINS: [Message; 5] = [
    Message {
        message_id: "ab-lateral-sea",
    },
    Message {
        message_id: "ab-lateral-lakes",
    },
    Message {
        message_id: "ab-lateral-open",
    },
    Message {
        message_id: "ab-lateral-suburbs",
    },
    Message {
        message_id: "ab-lateral-city",
    },
];

/// One of the rules: its label, its parameter, its unit, its decimals and its place.
type Rule = (
    Message,
    &'static str,
    f64,
    usize,
    fn(&mut Rules) -> &mut f64,
);

const FIELDS: [Rule; 13] = [
    (
        Message {
            message_id: "ab-lateral-short",
        },
        "short",
        1.0,
        2,
        |r| &mut r.short,
    ),
    (
        Message {
            message_id: "ab-lateral-long",
        },
        "long",
        1.0,
        2,
        |r| &mut r.long,
    ),
    (
        Message {
            message_id: "ab-lateral-behavior",
        },
        "behavior",
        1.0,
        1,
        |r| &mut r.behavior,
    ),
    (
        Message {
            message_id: "ab-lateral-overstrength",
        },
        "overstrength",
        1.0,
        1,
        |r| &mut r.overstrength,
    ),
    (
        Message {
            message_id: "ab-lateral-importance",
        },
        "importance",
        1.0,
        1,
        |r| &mut r.importance,
    ),
    (
        Message {
            message_id: "ab-lateral-live",
        },
        "live",
        0.001,
        2,
        |r| &mut r.live,
    ),
    (
        Message {
            message_id: "ab-lateral-share",
        },
        "share",
        1.0,
        2,
        |r| &mut r.share,
    ),
    (
        Message {
            message_id: "ab-lateral-finishes",
        },
        "finishes",
        0.001,
        2,
        |r| &mut r.finishes,
    ),
    (
        Message {
            message_id: "ab-lateral-allowed",
        },
        "drift",
        1.0,
        4,
        |r| &mut r.drift,
    ),
    (
        Message {
            message_id: "ab-lateral-speed",
        },
        "wind",
        1.0,
        1,
        |r| &mut r.wind,
    ),
    (
        Message {
            message_id: "ab-lateral-snow",
        },
        "snow",
        0.001,
        2,
        |r| &mut r.snow,
    ),
    (
        Message {
            message_id: "ab-lateral-bearing",
        },
        "bearing",
        0.001,
        0,
        |r| &mut r.bearing,
    ),
    (
        Message {
            message_id: "ab-lateral-bearing-quake",
        },
        "bearing_quake",
        0.001,
        0,
        |r| &mut r.bearing_quake,
    ),
];

/// What is said of a finding.
const fn told(finding: Finding) -> Message {
    match finding {
        Finding::Torsion => Message {
            message_id: "ab-lateral-finding-torsion",
        },
        Finding::Soft => Message {
            message_id: "ab-lateral-finding-soft",
        },
        Finding::Weak => Message {
            message_id: "ab-lateral-finding-weak",
        },
        Finding::Open => Message {
            message_id: "ab-lateral-finding-open",
        },
        Finding::Notched => Message {
            message_id: "ab-lateral-finding-notched",
        },
        Finding::Hanging => Message {
            message_id: "ab-lateral-finding-hanging",
        },
        Finding::Drift => Message {
            message_id: "ab-lateral-finding-drift",
        },
    }
}

/// What is said of a foundation.
const fn borne(verdict: Verdict) -> Message {
    match verdict {
        Verdict::Good => Message {
            message_id: "ab-lateral-ground-good",
        },
        Verdict::Pressed => Message {
            message_id: "ab-lateral-ground-pressed",
        },
        Verdict::Tips => Message {
            message_id: "ab-lateral-ground-tips",
        },
        Verdict::Piles => Message {
            message_id: "ab-lateral-ground-on-piles",
        },
    }
}

/// What was worked out of one model.
struct Read {
    rules: Rules,
    /// `None` without a frame that stands.
    check: Option<Check>,
}

struct Outcome {
    of: Snapshot,
    /// `None` when the work broke off.
    read: Option<Read>,
}

#[derive(Default)]
struct Window {
    open: bool,
    running: Option<(Snapshot, Receiver<Outcome>)>,
    outcome: Option<Outcome>,
    /// The floor that is shown.
    shown: usize,
    /// The rules being typed, and those of the project they were read from.
    typed: Option<(Rules, Rules)>,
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
                        read: None,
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
            let read = Some(Read {
                rules: lateral::of(&of),
                check: lateral::check(&of),
            });
            // The window may have been closed meanwhile.
            let _ = send.send(Outcome { of, read });
            ctx.request_repaint();
        });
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
            *w = Window::default();
            return;
        };
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let mut started = Vec::new();
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-lateral"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 16.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                tall(ui, |ui| {
                    w.follow(&snapshot, ui.ctx());
                    let Some(outcome) = &w.outcome else {
                        kit::note(ui, &say.text(&RUNNING));
                        return;
                    };
                    let Some(read) = &outcome.read else {
                        kit::note(ui, &say.text(&FAILED));
                        return;
                    };
                    match &read.check {
                        None => {
                            kit::note(ui, &say.text(&NONE));
                        }
                        Some(check) => results(ui, check, &mut w.shown, &say, &mut started),
                    }
                    ui.separator();
                    rules(ui, &mut w.typed, read.rules, &say, &mut started);
                    kit::note(ui, &say.text(&LIMITS));
                })
            });
        if !stays {
            *w = Window::default();
        }
        cx.actions.extend(started.into_iter().map(Action::Start));
    });
}

/// A pair along x and along y.
fn pair(values: [f64; 2], by: f64, decimals: usize, say: &Say<'_>) -> [(&'static str, String); 2] {
    [
        ("x", say.number(values[0] * by, decimals)),
        ("y", say.number(values[1] * by, decimals)),
    ]
}

/// The name of a floor.
fn name(level: &Level, say: &Say<'_>) -> String {
    if level.name.is_empty() {
        say.with(&UNNAMED, &[("z", say.number(level.z, 2))])
    } else {
        level.name.clone()
    }
}

/// The figures of the building, its floors and what the chosen one does.
fn results(
    ui: &mut Ui,
    check: &Check,
    shown: &mut usize,
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) {
    let weight = say.number(check.weight() / 1000.0, 0);
    kit::muted(ui, say.with(&WEIGHT, &[("weight", weight)]));
    kit::muted(ui, say.with(&PERIOD, &pair(check.period, 1.0, 2, say)));
    kit::muted(ui, say.with(&QUAKE, &pair(check.quake, 0.001, 0, say)));
    kit::muted(ui, say.with(&WIND, &pair(check.wind, 0.001, 0, say)));
    let snow = say.number(check.snow / 1000.0, 0);
    kit::muted(ui, say.with(&SNOW, &[("snow", snow)]));
    *shown = (*shown).min(check.levels.len().saturating_sub(1));
    building(ui, check, *shown);
    kit::muted(ui, say.text(&LEVELS));
    let height = arc_ui::theme::tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("lateral-levels")
        .max_height(height * 6.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (k, level) in check.levels.iter().enumerate().rev() {
                let most = level.drift[0].max(level.drift[1]) * 1000.0;
                let force = level.quake[0].max(level.quake[1]) / 1000.0;
                let numbers = [
                    ("force", say.number(force, 0)),
                    ("drift", say.number(most, 1)),
                ];
                let row = kit::Row {
                    label: &name(level, say),
                    icon: (!level.findings.is_empty()).then_some("warnings"),
                    note: &say.with(&LEVEL_LINE, &numbers),
                    selected: k == *shown,
                    ..kit::Row::default()
                };
                if kit::row(ui, &row, |_| {}).clicked() {
                    *shown = k;
                }
            }
        });
    let Some(level) = check.levels.get(*shown) else {
        return;
    };
    kit::muted(ui, say.with(&FORCES, &pair(level.wind, 0.001, 0, say)));
    kit::muted(ui, say.with(&DRIFT, &pair(level.drift, 1000.0, 1, say)));
    kit::muted(ui, say.with(&SWAY, &pair(level.sway, 1000.0, 2, say)));
    kit::muted(ui, say.with(&TORSION, &pair(level.torsion, 1.0, 2, say)));
    kit::muted(ui, say.with(&SHEAR, &pair(level.shear, 0.001, 0, say)));
    kit::muted(ui, say.with(&SWING, &pair(level.swing, 1000.0, 1, say)));
    if level.findings.is_empty() {
        kit::note(ui, &say.text(&GOOD));
    }
    for finding in &level.findings {
        kit::note(ui, &say.text(&told(*finding)));
    }
    if ui.button(say.text(&COPY)).clicked() {
        ui.ctx().copy_text(table(check, say));
    }
    if !level.hanging.is_empty() && ui.button(say.text(&SELECT)).clicked() {
        let ids: Vec<String> = level.hanging.iter().map(ToString::to_string).collect();
        started.push(Intent::new(OBJECT_SELECT).with("objects", ids));
    }
    modes(ui, check, say);
    ground(ui, check, say, started);
}

/// The vibration modes and the response of the spectrum.
fn modes(ui: &mut Ui, check: &Check, say: &Say<'_>) {
    kit::fold(ui, "lateral-modes", &say.text(&MODES), false, |ui| {
        kit::muted(
            ui,
            say.with(&RESPONSE, &pair(check.response, 0.001, 0, say)),
        );
        if check.raised.iter().any(|v| *v > 1.0) {
            kit::muted(ui, say.with(&RAISED, &pair(check.raised, 1.0, 2, say)));
        }
        let height = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::ScrollArea::vertical()
            .id_salt("lateral-modes")
            .max_height(height * 6.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for (k, mode) in (1..).zip(check.main_modes()) {
                    let [x, y, turn] = mode.mass.map(|v| say.number(v * 100.0, 0));
                    let row = kit::Row {
                        label: &say.with(
                            &MODE,
                            &[
                                ("number", format!("{k}")),
                                ("period", say.number(mode.period, 3)),
                            ],
                        ),
                        note: &say.with(&MODE_LINE, &[("x", x), ("y", y), ("turn", turn)]),
                        ..kit::Row::default()
                    };
                    kit::row(ui, &row, |_| {});
                }
            });
    });
}

/// The foundations, those that fail first; a click selects one.
fn ground(ui: &mut Ui, check: &Check, say: &Say<'_>, started: &mut Vec<Intent>) {
    kit::fold(ui, "lateral-ground", &say.text(&GROUND), false, |ui| {
        if check.ground.is_empty() {
            kit::note(ui, &say.text(&GROUND_NONE));
            return;
        }
        let mut all: Vec<_> = check.ground.iter().collect();
        all.sort_by(|a, b| {
            let well = |v| matches!(v, Verdict::Good | Verdict::Piles);
            well(a.verdict)
                .cmp(&well(b.verdict))
                .then(b.pressure.total_cmp(&a.pressure))
        });
        let height = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::ScrollArea::vertical()
            .id_salt("lateral-ground")
            .max_height(height * 6.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for base in all {
                    let load = say.number(base.load.iter().sum::<f64>() / 1000.0, 0);
                    let note = if base.verdict == Verdict::Piles {
                        say.with(&GROUND_PILES, &[("load", load)])
                    } else {
                        let numbers = [
                            ("load", load),
                            ("pressure", say.number(base.pressure / 1000.0, 0)),
                            ("quake", say.number(base.quake / 1000.0, 0)),
                        ];
                        say.with(&GROUND_LINE, &numbers)
                    };
                    let bad = matches!(base.verdict, Verdict::Pressed | Verdict::Tips);
                    let row = kit::Row {
                        label: &base.name,
                        icon: bad.then_some("warnings"),
                        note: &note,
                        ..kit::Row::default()
                    };
                    let row = kit::row(ui, &row, |_| {});
                    if row.on_hover_text(say.text(&borne(base.verdict))).clicked() {
                        let ids = vec![base.foundation.to_string()];
                        started.push(Intent::new(OBJECT_SELECT).with("objects", ids));
                    }
                }
            });
        kit::note(ui, &say.text(&GROUND_NOTE));
    });
}

/// The building as it leans in the earthquake, much enlarged, from the side it moves most.
fn building(ui: &mut Ui, check: &Check, shown: usize) {
    let total: f64 = check.levels.iter().map(|l| l.height).sum();
    let bent = |axis: usize| -> f64 { check.levels.iter().map(|l| l.drift[axis] * l.height).sum() };
    let axis = usize::from(bent(1) > bent(0));
    let most = bent(axis);
    if total <= 0.0 || most <= 0.0 {
        return;
    }
    let t = arc_ui::theme::tokens(ui);
    let size = Vec2::new(ui.available_width(), t.metrics.row_height * 5.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let rect = rect.shrink(4.0);
    let (wide, lean) = (rect.width() * 0.3, rect.width() * 0.2);
    #[expect(clippy::cast_possible_truncation, reason = "a place on the screen")]
    let at = |moved: f64, z: f64| {
        Pos2::new(
            rect.left() + rect.width() * 0.2 + (moved / most) as f32 * lean,
            rect.bottom() - (z / total) as f32 * rect.height(),
        )
    };
    let side = Vec2::new(wide, 0.0);
    let quiet = Stroke::new(1.5, t.colors.text_muted);
    let mut below = at(0.0, 0.0);
    ui.painter().line_segment(
        [
            Pos2::new(rect.left(), below.y),
            Pos2::new(rect.right(), below.y),
        ],
        quiet,
    );
    let (mut moved, mut z) = (0.0, 0.0);
    for (k, level) in check.levels.iter().enumerate() {
        moved += level.drift[axis] * level.height;
        z += level.height;
        let here = at(moved, z);
        let color = if !level.findings.is_empty() {
            t.colors.warning
        } else if k == shown {
            t.colors.accent
        } else {
            t.colors.text_muted
        };
        let stroke = Stroke::new(if k == shown { 2.5 } else { 1.5 }, color);
        ui.painter().line_segment([below, here], stroke);
        ui.painter()
            .line_segment([below + side, here + side], stroke);
        ui.painter().line_segment([here, here + side], stroke);
        below = here;
    }
}

/// What the check goes by; kept in the project with the button.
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
    kit::fold(ui, "lateral-rules", &say.text(&RULES), false, |ui| {
        for (label, _, unit, decimals, place) in &FIELDS {
            kit::field(ui, &say.text(label), |ui, label| {
                let value = place(now);
                let mut shown = *value * unit;
                let field = kit::number(&mut shown).max_decimals(*decimals);
                if ui.add(field).labelled_by(label).changed() {
                    *value = shown / unit;
                }
            });
        }
        kit::muted(ui, say.text(&TERRAIN));
        for (code, label) in (0..).zip(&TERRAINS) {
            ui.radio_value(&mut now.terrain, code, say.text(label));
        }
        ui.checkbox(&mut now.cracked, say.text(&CRACKED));
        if kit::primary(ui, &say.text(&KEEP), *now != kept && now.valid()).clicked() {
            let mut sent = *now;
            let intent = Intent::new(LATERAL_SET)
                .with("terrain", sent.terrain)
                .with("cracked", sent.cracked);
            started.push(FIELDS.iter().fold(intent, |i, (_, name, unit, _, place)| {
                i.with(name, *place(&mut sent) * unit)
            }));
        }
    });
}

/// The figures as cells to paste into a table.
fn table(check: &Check, say: &Say<'_>) -> String {
    let mut out = String::new();
    for l in &check.levels {
        let mut cells = vec![name(l, say), say.number(l.z, 2)];
        cells.push(say.number(l.weight / 1000.0, 1));
        for (values, by, decimals) in [
            (l.quake, 0.001, 1),
            (l.wind, 0.001, 1),
            (l.drift, 1000.0, 2),
            (l.sway, 1000.0, 2),
            (l.torsion, 1.0, 2),
            (l.shear, 0.001, 1),
            (l.swing, 1000.0, 2),
        ] {
            cells.extend(values.map(|v| say.number(v * by, decimals)));
        }
        out.push_str(&cells.join("\t"));
        out.push('\n');
    }
    out
}
