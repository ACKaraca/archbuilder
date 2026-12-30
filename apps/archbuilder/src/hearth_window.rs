//! The window of the fireplace and the pool: their sizes and the buttons that ask where they go.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::hearth::{FIREPLACE_PLACE, POOL_CREATE};
use archbuilder_model::units;

use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-hearth-title",
};
const FIREPLACE: Message = Message {
    message_id: "ab-hearth-fireplace",
};
const MOUTH_WIDTH: Message = Message {
    message_id: "ab-hearth-mouth-width",
};
const MOUTH_HEIGHT: Message = Message {
    message_id: "ab-hearth-mouth-height",
};
const DEPTH: Message = Message {
    message_id: "ab-hearth-depth",
};
const CHIMNEY: Message = Message {
    message_id: "ab-hearth-chimney",
};
const AIR: Message = Message {
    message_id: "ab-hearth-air",
};
const PLACE: Message = Message {
    message_id: "ab-hearth-place",
};
const PLACE_HINT: Message = Message {
    message_id: "ab-hearth-place-hint",
};
const POOL: Message = Message {
    message_id: "ab-hearth-pool",
};
const POOL_DEPTH: Message = Message {
    message_id: "ab-hearth-pool-depth",
};
const THICKNESS: Message = Message {
    message_id: "ab-hearth-thickness",
};
const BELOW: Message = Message {
    message_id: "ab-hearth-below",
};
const TURNOVER: Message = Message {
    message_id: "ab-hearth-turnover",
};
const DRAW: Message = Message {
    message_id: "ab-hearth-draw",
};
const DRAW_HINT: Message = Message {
    message_id: "ab-hearth-draw-hint",
};
const STEPS: Message = Message {
    message_id: "ab-hearth-steps",
};
const LIMITS: Message = Message {
    message_id: "ab-hearth-limits",
};

struct Window {
    open: bool,
    /// The width and height of the mouth and the depth of the fireplace, in meters.
    fireplace: [f64; 3],
    chimney: bool,
    /// The depth of the pool, its walls and how far the water stays below the edge, in meters.
    pool: [f64; 3],
    turnover: f64,
    steps: bool,
}

thread_local! {
    static WINDOW: RefCell<Window> = const {
        RefCell::new(Window {
            open: false,
            fireplace: [0.8, 0.65, 0.65],
            chimney: true,
            pool: [1.5, 0.25, 0.1],
            turnover: 6.0,
            steps: true,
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
        if cx.tab.is_none() {
            w.open = false;
            return;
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
            .id(egui::Id::unique("ab-hearth"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 15.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                tall(ui, |ui| made = body(ui, w, &say));
            });
        w.open = stays;
        cx.actions.extend(made);
    });
}

fn number(ui: &mut Ui, title: &str, value: &mut f64, range: (f64, f64), speed: f64) {
    kit::field(ui, title, |ui, label| {
        let field = kit::number(value).range(range.0..=range.1).speed(speed);
        ui.add(field.max_decimals(3)).labelled_by(label);
    });
}

fn body(ui: &mut Ui, w: &mut Window, say: &Say<'_>) -> Option<Action> {
    kit::muted(ui, say.text(&FIREPLACE));
    let [width, height, depth] = &mut w.fireplace;
    number(ui, &say.text(&MOUTH_WIDTH), width, (0.3, 3.0), 0.01);
    number(ui, &say.text(&MOUTH_HEIGHT), height, (0.3, 2.0), 0.01);
    number(ui, &say.text(&DEPTH), depth, (0.45, 1.5), 0.01);
    ui.checkbox(&mut w.chimney, say.text(&CHIMNEY));
    let air = *width * *height * archbuilder_commands::hearth::DRAFT * 3600.0;
    ui.label(say.with(&AIR, &[("air", say.number(air, 0))]));
    let place = kit::primary(ui, &say.text(&PLACE), true)
        .on_hover_text(say.text(&PLACE_HINT))
        .clicked();
    ui.separator();
    kit::muted(ui, say.text(&POOL));
    let [deep, thick, below] = &mut w.pool;
    number(ui, &say.text(&POOL_DEPTH), deep, (0.3, 6.0), 0.01);
    number(ui, &say.text(&THICKNESS), thick, (0.1, 1.0), 0.01);
    number(ui, &say.text(&BELOW), below, (0.0, 0.29), 0.01);
    number(ui, &say.text(&TURNOVER), &mut w.turnover, (0.5, 48.0), 0.1);
    ui.checkbox(&mut w.steps, say.text(&STEPS));
    let draw = kit::primary(ui, &say.text(&DRAW), true)
        .on_hover_text(say.text(&DRAW_HINT))
        .clicked();
    kit::note(ui, &say.text(&LIMITS));
    if place {
        let [width, height, depth] = w.fireplace;
        return Some(Action::Start(
            Intent::new(FIREPLACE_PLACE)
                .with("width", width)
                .with("height", height)
                .with("depth", depth)
                .with("no_chimney", !w.chimney),
        ));
    }
    let [depth, thickness, below] = w.pool;
    draw.then(|| {
        Action::Start(
            Intent::new(POOL_CREATE)
                .with("depth", depth)
                .with("thickness", thickness)
                .with("below", below)
                .with("turnover", w.turnover)
                .with("steps", w.steps),
        )
    })
}
