//! The window of the thermal bridges: the junctions of the building by their loss, the section
//! of the chosen one in the colors of its temperatures, and the button that takes their factors
//! into the energy calculation.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_ui::Intent;
use arc_ui::egui::{self, Color32, Ui, Vec2};
use archbuilder_commands::performance::ANALYSIS_SETTINGS;
use archbuilder_model::thermal_bridge::{self, Junction, Kind, Picture, Report};
use archbuilder_model::units;

use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;
use crate::worked::Worked;

const TITLE: Message = Message {
    message_id: "ab-bridges-title",
};
const RUNNING: Message = Message {
    message_id: "ab-bridges-running",
};
const FAILED: Message = Message {
    message_id: "ab-bridges-failed",
};
const NONE: Message = Message {
    message_id: "ab-bridges-none",
};
const UNKNOWN: Message = Message {
    message_id: "ab-bridges-unknown",
};
const SUM: Message = Message {
    message_id: "ab-bridges-sum",
};
const ROW: Message = Message {
    message_id: "ab-bridges-row",
};
const SURFACE: Message = Message {
    message_id: "ab-bridges-surface",
};
const MOLD: Message = Message {
    message_id: "ab-bridges-mold",
};
const COLORS: Message = Message {
    message_id: "ab-bridges-colors",
};
const TAKE: Message = Message {
    message_id: "ab-bridges-take",
};
const TAKE_HINT: Message = Message {
    message_id: "ab-bridges-take-hint",
};
const LIMITS: Message = Message {
    message_id: "ab-bridges-limits",
};

const fn kind_message(kind: Kind) -> Message {
    match kind {
        Kind::Slab => Message {
            message_id: "ab-bridges-floor-edge",
        },
        Kind::Balcony => Message {
            message_id: "ab-bridges-balcony",
        },
        Kind::Corner => Message {
            message_id: "ab-bridges-corner",
        },
        Kind::Window => Message {
            message_id: "ab-bridges-window",
        },
    }
}

type Key = (Kind, (String, Option<String>));

struct Window {
    open: bool,
    chosen: Option<Key>,
    worked: Worked<Report>,
    /// The section drawn and what it was drawn from.
    texture: Option<(Picture, egui::TextureHandle)>,
}

thread_local! {
    static WINDOW: RefCell<Window> = const {
        RefCell::new(Window {
            open: false,
            chosen: None,
            worked: Worked::new(),
            texture: None,
        })
    };
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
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
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let selected: Vec<ObjectId> = cx
            .view
            .as_ref()
            .map_or_else(Vec::new, |v| v.selection().to_vec());
        let mut made = Vec::new();
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-bridges"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 18.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                let Window {
                    worked,
                    chosen,
                    texture,
                    ..
                } = w;
                let Some(done) = worked.follow(&snapshot, ui.ctx(), thermal_bridge::report) else {
                    kit::note(ui, &say.text(&RUNNING));
                    return;
                };
                let Some(report) = done else {
                    kit::note(ui, &say.text(&FAILED));
                    return;
                };
                tall(ui, |ui| {
                    body(ui, report, (chosen, texture), &selected, &say, &mut made);
                });
            });
        w.open = stays;
        cx.actions.extend(made);
    });
}

fn body(
    ui: &mut Ui,
    report: &Report,
    (chosen, texture): (
        &mut Option<Key>,
        &mut Option<(Picture, egui::TextureHandle)>,
    ),
    selected: &[ObjectId],
    say: &Say<'_>,
    made: &mut Vec<Action>,
) {
    if report.junctions.is_empty() {
        kit::note(ui, &say.text(&NONE));
    } else {
        let loss: f64 = report.junctions.iter().map(Junction::loss).sum();
        let share = loss / (report.envelope + loss).max(1.0e-9) * 100.0;
        let sum = [
            ("loss", say.number(loss, 1)),
            ("share", say.number(share, 0)),
        ];
        ui.strong(say.with(&SUM, &sum));
    }
    if report.unknown {
        kit::note(ui, &say.text(&UNKNOWN));
    }
    let key = |j: &Junction| (j.kind, j.types.clone());
    let mut started = Vec::new();
    for j in &report.junctions {
        let words = [
            ("psi", say.number(j.psi, 2)),
            ("length", say.number(j.length, 1)),
            ("loss", say.number(j.loss(), 1)),
        ];
        let label = format!("{} · {}", say.text(&kind_message(j.kind)), j.types.0);
        let icon = (j.surface < report.needed).then_some("warnings");
        let before = started.len();
        let note = say.with(&ROW, &words);
        crate::low_voltage_window::element(
            ui,
            (j.wall, &label, &note),
            icon,
            selected,
            &mut started,
        );
        if started.len() > before {
            *chosen = Some(key(j));
        }
    }
    made.extend(started.into_iter().map(Action::Start));
    let shown = report
        .junctions
        .iter()
        .find(|j| chosen.as_ref() == Some(&key(j)))
        .or(report.junctions.first());
    if let Some(j) = shown {
        ui.separator();
        section(ui, j, report.needed, texture, say);
    }
    ui.separator();
    let ready = report.factors.iter().any(Option::is_some);
    if kit::primary(ui, &say.text(&TAKE), ready)
        .on_hover_text(say.text(&TAKE_HINT))
        .clicked()
    {
        let mut intent = Intent::new(ANALYSIS_SETTINGS);
        for (name, factor) in ["bridge_window", "bridge_edge"].iter().zip(report.factors) {
            if let Some(v) = factor {
                intent = intent.with(name, (v * 1000.0).round() / 1000.0);
            }
        }
        made.push(Action::Intent(intent));
    }
    kit::note(ui, &say.text(&LIMITS));
}

/// The section of a junction and its coldest surface.
fn section(
    ui: &mut Ui,
    j: &Junction,
    needed: f64,
    texture: &mut Option<(Picture, egui::TextureHandle)>,
    say: &Say<'_>,
) {
    if texture.as_ref().is_none_or(|t| t.0 != j.picture) {
        let width = j.picture.width.max(1);
        let pixels: Vec<Color32> = j.picture.cells.iter().map(|t| color(*t)).collect();
        let image = egui::ColorImage::new([width, pixels.len() / width], pixels);
        let made = ui
            .ctx()
            .load_texture("ab-bridge", image, egui::TextureOptions::LINEAR);
        *texture = Some((j.picture.clone(), made));
    }
    let title = match &j.types.1 {
        Some(other) => format!(
            "{} · {} · {other}",
            say.text(&kind_message(j.kind)),
            j.types.0
        ),
        None => format!("{} · {}", say.text(&kind_message(j.kind)), j.types.0),
    };
    kit::muted(ui, title);
    if let Some((_, texture)) = texture {
        let most = ui.available_width().min(260.0);
        #[expect(clippy::cast_possible_truncation, reason = "a size on the screen")]
        let ratio = j.picture.ratio as f32;
        let size = if ratio >= 1.0 {
            Vec2::new(most, most / ratio)
        } else {
            Vec2::new(most * ratio, most)
        };
        ui.add(egui::Image::new((texture.id(), size)).alt_text(say.text(&COLORS)));
        kit::muted(ui, say.text(&COLORS));
    }
    let words = [
        ("surface", say.number(j.surface, 2)),
        ("needed", say.number(needed, 2)),
    ];
    if j.surface < needed {
        let error = arc_ui::theme::tokens(ui).colors.error;
        ui.colored_label(error, say.with(&MOLD, &words));
    } else {
        ui.label(say.with(&SURFACE, &words));
    }
}

/// From blue over white to red; clear for air.
fn color(t: Option<f64>) -> Color32 {
    let Some(t) = t else {
        return Color32::TRANSPARENT;
    };
    const STOPS: [[f64; 3]; 5] = [
        [40.0, 60.0, 160.0],
        [90.0, 170.0, 225.0],
        [240.0, 240.0, 215.0],
        [245.0, 165.0, 75.0],
        [190.0, 35.0, 35.0],
    ];
    let along = t.clamp(0.0, 1.0) * 4.0;
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "between 0 and 3, and between 0 and 255"
    )]
    let (k, byte) = (along.floor().min(3.0) as usize, |v: f64| v.round() as u8);
    let part = along - along.floor().min(3.0);
    let [Some(a), Some(b)] = [STOPS.get(k), STOPS.get(k + 1)] else {
        return Color32::TRANSPARENT;
    };
    let [r, g, blue] = [0, 1, 2].map(|i| byte(a[i] + (b[i] - a[i]) * part));
    Color32::from_rgb(r, g, blue)
}
