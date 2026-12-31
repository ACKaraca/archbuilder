//! The window of a plan view's range and underlay, with a side sketch of the planes.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::view::VIEW_SET_RANGE;
use archbuilder_model::plan_range::{self, Anchor, Bound, Range};
use archbuilder_model::{spatial, types, units, view};

use crate::performance_window::{Message, Say};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-range-title",
};
const NO_PLAN: Message = Message {
    message_id: "ab-range-no-plan",
};
const TOP: Message = Message {
    message_id: "ab-range-top",
};
const CUT: Message = Message {
    message_id: "ab-range-cut",
};
const BOTTOM: Message = Message {
    message_id: "ab-range-bottom",
};
const DEPTH: Message = Message {
    message_id: "ab-range-depth",
};
const OFFSET: Message = Message {
    message_id: "ab-range-offset",
};
const ASSOCIATED: Message = Message {
    message_id: "ab-range-associated",
};
const ABOVE: Message = Message {
    message_id: "ab-range-above",
};
const BELOW: Message = Message {
    message_id: "ab-range-below",
};
const UNLIMITED: Message = Message {
    message_id: "ab-range-unlimited",
};
const WRONG: Message = Message {
    message_id: "ab-range-wrong",
};
const UNDERLAY: Message = Message {
    message_id: "ab-range-underlay",
};
const BASE: Message = Message {
    message_id: "ab-range-underlay-base",
};
const UNDER_TOP: Message = Message {
    message_id: "ab-range-underlay-top",
};
const NEXT: Message = Message {
    message_id: "ab-range-underlay-next",
};
const NONE: Message = Message {
    message_id: "ab-range-underlay-none",
};
const LOOK: Message = Message {
    message_id: "ab-range-underlay-look",
};
const DOWN: Message = Message {
    message_id: "ab-range-look-down",
};
const UP: Message = Message {
    message_id: "ab-range-look-up",
};
const OK: Message = Message {
    message_id: "ab-range-ok",
};
const APPLY: Message = Message {
    message_id: "ab-range-apply",
};
const CANCEL: Message = Message {
    message_id: "ab-range-cancel",
};

struct Draft {
    view: ObjectId,
    cut: f64,
    /// Top, bottom and depth.
    planes: [Bound; 3],
    base: Option<ObjectId>,
    unlimited: bool,
    up: bool,
    /// The underlay as the window found it: unchanged, it is not written.
    was: (Option<ObjectId>, bool, bool),
}

#[derive(Default)]
struct Window {
    open: bool,
    /// The view asked for; else the open plan.
    asked: Option<ObjectId>,
    draft: Option<Draft>,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window::default());
}

/// Opens the window for `view`, or for the open plan.
pub fn open(view: Option<ObjectId>) {
    WINDOW.with_borrow_mut(|w| {
        *w = Window {
            open: true,
            asked: view,
            draft: None,
        };
    });
}

/// What the window starts with for the view (or storey) `id`.
fn read(snapshot: &Snapshot, id: ObjectId) -> Option<Draft> {
    let object = spatial::get(snapshot, id)?;
    let settings = view::settings_of(snapshot, &object)?;
    let planned = spatial::type_of(snapshot, id).as_deref() == Some(types::PLAN_VIEW);
    let stored = |key| planned.then(|| plan_range::setting(&object, key)).flatten();
    let mut base = stored(plan_range::UNDERLAY_BASE).and_then(|b| b.parse().ok());
    // The older switch shows the storey below.
    if planned && settings.underlay && stored(plan_range::UNDERLAY_BASE).is_none() {
        let storey = crate::plan_state::storey_of(snapshot, id)?.0;
        let below = plan_range::underlay(snapshot, &object, storey).0;
        let building = spatial::get(snapshot, storey)?.header.owner?;
        base = spatial::storeys(snapshot, building)
            .into_iter()
            .find(|s| below.contains(&s.storey.id))
            .and_then(|s| Some(s.level.as_ref()?.id));
    }
    let unlimited = stored(plan_range::UNDERLAY_TOP) == Some("unlimited");
    let up = stored(plan_range::UNDERLAY_LOOK) == Some("up");
    Some(Draft {
        view: id,
        cut: settings.cut,
        planes: plan_range::bounds(&object, &settings),
        base,
        unlimited,
        up,
        was: (base, unlimited, up),
    })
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
        let target = w.asked.or_else(|| {
            cx.tab
                .and_then(|t| crate::plan_state::current_in(t, &snapshot))
        });
        if w.draft.as_ref().is_none_or(|d| Some(d.view) != target) {
            w.draft = target.and_then(|id| read(&snapshot, id));
        }
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        let mut stays = true;
        let mut done = false;
        let mut made = None;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-plan-range"))
            .open(&mut stays)
            .resizable(false)
            .default_width(row * 15.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                let Some(draft) = w.draft.as_mut() else {
                    kit::note(ui, &say.text(&NO_PLAN));
                    return;
                };
                let wrong = form(ui, draft, &snapshot, &say);
                ui.horizontal(|ui| {
                    let valid = wrong.is_none();
                    let ok = kit::primary(ui, &say.text(&OK), valid).clicked() && valid;
                    done = ok || ui.button(say.text(&CANCEL)).clicked();
                    let apply = ui
                        .add_enabled(valid, egui::Button::new(say.text(&APPLY)))
                        .clicked();
                    if ok || apply {
                        made = Some(intent(draft));
                        draft.was = (draft.base, draft.unlimited, draft.up);
                    }
                });
            });
        w.open = stays && !done;
        cx.actions.extend(made.map(Action::Intent));
    });
}

fn intent(d: &Draft) -> Intent {
    let [top, bottom, depth] = d.planes;
    let planes = Intent::new(VIEW_SET_RANGE)
        .with("view", d.view.to_string())
        .with("cut", d.cut)
        .with("top", top.text())
        .with("bottom", bottom.text())
        .with("depth", depth.text());
    if (d.base, d.unlimited, d.up) == d.was {
        return planes;
    }
    planes
        .with(
            "underlay_base",
            d.base.map_or_else(|| "none".to_owned(), |b| b.to_string()),
        )
        .with(
            "underlay_top",
            if d.unlimited { "unlimited" } else { "next" },
        )
        .with("underlay_look", if d.up { "up" } else { "down" })
}

/// The rows and the sketch; the plane that is out of order, when one is.
fn form(ui: &mut Ui, d: &mut Draft, snapshot: &Snapshot, say: &Say<'_>) -> Option<&'static str> {
    let storey = crate::plan_state::storey_of(snapshot, d.view)?.0;
    let building = spatial::get(snapshot, storey)?.header.owner?;
    let levels: Vec<(ObjectId, String)> = spatial::levels(snapshot, building)
        .iter()
        .map(|l| {
            (
                l.id,
                types::text(&l.values, 0).unwrap_or_default().to_owned(),
            )
        })
        .collect();
    let name = |a: Anchor| match a {
        Anchor::Associated => say.text(&ASSOCIATED),
        Anchor::Above => say.text(&ABOVE),
        Anchor::Below => say.text(&BELOW),
        Anchor::Unlimited => say.text(&UNLIMITED),
        Anchor::Level(id) => levels
            .iter()
            .find(|l| l.0 == id)
            .map(|l| l.1.clone())
            .unwrap_or_default(),
    };
    let anchors: Vec<Anchor> = [
        Anchor::Associated,
        Anchor::Above,
        Anchor::Below,
        Anchor::Unlimited,
    ]
    .into_iter()
    .chain(levels.iter().map(|l| Anchor::Level(l.0)))
    .collect();
    for (k, label) in [(0, &TOP), (1, &BOTTOM), (2, &DEPTH)] {
        // The cut stands between the top and the bottom.
        if k == 1 {
            kit::field(ui, &say.text(&CUT), |ui, id| {
                ui.label(name(Anchor::Associated));
                offset(ui, &mut d.cut, say).labelled_by(id);
            });
        }
        let Some(plane) = d.planes.get_mut(k) else {
            continue;
        };
        kit::field(ui, &say.text(label), |ui, id| {
            kit::combo(("range-plane", k))
                .selected_text(name(plane.anchor))
                .show_ui(ui, |ui| {
                    for a in &anchors {
                        ui.selectable_value(&mut plane.anchor, *a, name(*a));
                    }
                });
            ui.add_enabled_ui(plane.anchor != Anchor::Unlimited, |ui| {
                offset(ui, &mut plane.offset, say).labelled_by(id);
            });
        });
    }
    let range = Range::of(snapshot, storey, d.cut, d.planes);
    sketch(ui, &range, say);
    let wrong = range.wrong();
    if let Some(wrong) = wrong {
        kit::note(ui, &say.with(&WRONG, &[("plane", wrong.to_owned())]));
    }
    kit::section(ui, "range-underlay", &say.text(&UNDERLAY), |ui| {
        let none = say.text(&NONE);
        kit::field(ui, &say.text(&BASE), |ui, _| {
            kit::combo("underlay-base")
                .selected_text(
                    d.base
                        .map_or_else(|| none.clone(), |b| name(Anchor::Level(b))),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut d.base, None, &none);
                    for (id, level) in &levels {
                        ui.selectable_value(&mut d.base, Some(*id), level);
                    }
                });
        });
        ui.add_enabled_ui(d.base.is_some(), |ui| {
            kit::field(ui, &say.text(&UNDER_TOP), |ui, _| {
                ui.selectable_value(&mut d.unlimited, false, say.text(&NEXT));
                ui.selectable_value(&mut d.unlimited, true, say.text(&UNLIMITED));
            });
            kit::field(ui, &say.text(&LOOK), |ui, _| {
                ui.selectable_value(&mut d.up, false, say.text(&DOWN));
                ui.selectable_value(&mut d.up, true, say.text(&UP));
            });
        });
    });
    wrong
}

fn offset(ui: &mut Ui, value: &mut f64, say: &Say<'_>) -> egui::Response {
    ui.add(
        kit::number(value)
            .prefix(format!("{} ", say.text(&OFFSET)))
            .suffix(" m")
            .speed(0.01)
            .range(-1000.0..=1000.0),
    )
}

/// The planes seen from the side, to scale, with the primary range and the depth below it colored.
fn sketch(ui: &mut Ui, r: &Range, say: &Say<'_>) {
    let t = arc_ui::theme::tokens(ui);
    let row = t.metrics.row_height;
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), row * 6.0),
        egui::Sense::hover(),
    );
    // An unlimited plane is drawn a little past the others.
    let span = |z: f64| z.clamp(r.cut - 8.0, r.cut + 8.0);
    let high = span(r.top).max(r.cut) + 0.3;
    let low = span(r.depth).min(r.bottom.max(r.cut - 8.0)) - 0.3;
    #[expect(clippy::cast_possible_truncation, reason = "a share of the sketch")]
    let y = |z: f64| {
        let share = ((high - span(z)) / (high - low).max(0.1)).clamp(0.0, 1.0);
        rect.top() + rect.height() * share as f32
    };
    let painter = ui.painter_at(rect);
    let right = rect.right() - row * 4.0;
    let band = |from: f64, to: f64, color: egui::Color32| {
        let area =
            egui::Rect::from_min_max(egui::pos2(rect.left(), y(from)), egui::pos2(right, y(to)));
        painter.rect_filled(area, 0.0, color);
    };
    let accent = t.colors.accent;
    band(r.top, r.bottom, accent.gamma_multiply(0.25));
    band(r.bottom, r.depth, accent.gamma_multiply(0.1));
    // From the lowest plane up: a name that would lie on the one below it goes above that.
    let mut below = f32::INFINITY;
    for (z, label, width) in [
        (r.depth, &DEPTH, 1.0),
        (r.bottom, &BOTTOM, 1.0),
        (r.cut, &CUT, 2.5),
        (r.top, &TOP, 1.0),
    ] {
        below = y(z).min(below - row * 0.5);
        painter.hline(
            rect.left()..=right,
            y(z),
            egui::Stroke::new(width, t.colors.text_muted),
        );
        painter.text(
            egui::pos2(right + 6.0, below),
            egui::Align2::LEFT_CENTER,
            say.text(label),
            egui::TextStyle::Small.resolve(ui.style()),
            t.colors.text_muted,
        );
    }
}
