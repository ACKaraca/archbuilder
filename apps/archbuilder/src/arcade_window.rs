//! The window of arcades and surrounds: the design of a row of columns with arches, seen from the
//! front, and what stands out around the selected doors and windows.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_ui::Intent;
use arc_ui::egui::{self, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};
use archbuilder_commands::arcades::{
    ARCADE_CHANGE, ARCADE_CREATE, ARCH as INSERT_ARCH, SURROUND, arcade_of,
};
use archbuilder_model::arcade::{
    Arcade, Arch, COVER_RANGE, CROWN_RANGE, MOST_BAYS, SIZE_RANGE, SPRING_RANGE,
};
use archbuilder_model::bend::RADIUS_RANGE;
use archbuilder_model::insert::RISE_RANGE;
use archbuilder_model::surround::{DEPTH_RANGE, Faces, Surround, Top, WIDTH_RANGE};
use archbuilder_model::{spatial, types, units};

use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-arcade-title",
};
const ARCADE: Message = Message {
    message_id: "ab-arcade-row",
};
const BAYS: Message = Message {
    message_id: "ab-arcade-bays",
};
const ARCH: Message = Message {
    message_id: "ab-arcade-arch",
};
const ROUND: Message = Message {
    message_id: "ab-arcade-arch-round",
};
const SEGMENT: Message = Message {
    message_id: "ab-arcade-arch-segment",
};
const POINTED: Message = Message {
    message_id: "ab-arcade-arch-pointed",
};
const FLAT: Message = Message {
    message_id: "ab-arcade-arch-flat",
};
const COLUMNS: Message = Message {
    message_id: "ab-arcade-round-columns",
};
const SIZE: Message = Message {
    message_id: "ab-arcade-size",
};
const SPRING: Message = Message {
    message_id: "ab-arcade-spring",
};
const CROWN: Message = Message {
    message_id: "ab-arcade-crown",
};
const COVER: Message = Message {
    message_id: "ab-arcade-cover",
};
const COVER_HINT: Message = Message {
    message_id: "ab-arcade-cover-hint",
};
const CURVE: Message = Message {
    message_id: "ab-arcade-curve",
};
const CURVE_HINT: Message = Message {
    message_id: "ab-arcade-curve-hint",
};
const PLACE: Message = Message {
    message_id: "ab-arcade-place",
};
const PLACE_HINT: Message = Message {
    message_id: "ab-arcade-place-hint",
};
const CHANGE: Message = Message {
    message_id: "ab-arcade-change",
};
const TAKE: Message = Message {
    message_id: "ab-arcade-take",
};
const BAD: Message = Message {
    message_id: "ab-arcade-bad",
};
const AROUND: Message = Message {
    message_id: "ab-surround-title",
};
const WIDTH: Message = Message {
    message_id: "ab-surround-width",
};
const DEPTH: Message = Message {
    message_id: "ab-surround-depth",
};
const TOP: Message = Message {
    message_id: "ab-surround-top",
};
const PLAIN: Message = Message {
    message_id: "ab-surround-top-plain",
};
const CORNICE: Message = Message {
    message_id: "ab-surround-top-cornice",
};
const PEDIMENT: Message = Message {
    message_id: "ab-surround-top-pediment",
};
const FACES: Message = Message {
    message_id: "ab-surround-faces",
};
const OUTSIDE: Message = Message {
    message_id: "ab-surround-outside",
};
const INSIDE: Message = Message {
    message_id: "ab-surround-inside",
};
const BOTH: Message = Message {
    message_id: "ab-surround-both",
};
const SILL: Message = Message {
    message_id: "ab-surround-sill",
};
const KEYSTONE: Message = Message {
    message_id: "ab-surround-keystone",
};
const SAME_TYPE: Message = Message {
    message_id: "ab-surround-same-type",
};
const APPLY: Message = Message {
    message_id: "ab-surround-apply",
};
const REMOVE: Message = Message {
    message_id: "ab-surround-remove",
};
const CHOOSE: Message = Message {
    message_id: "ab-surround-choose",
};

const BOW: Message = Message {
    message_id: "ab-surround-bow",
};
const HALF: Message = Message {
    message_id: "ab-surround-half",
};
const RISE: Message = Message {
    message_id: "ab-surround-rise",
};
const BOW_APPLY: Message = Message {
    message_id: "ab-surround-bow-apply",
};
const STRAIGHT: Message = Message {
    message_id: "ab-surround-straight",
};
const BOW_HINT: Message = Message {
    message_id: "ab-surround-bow-hint",
};

const ARCHES: [(Arch, &str, &Message); 4] = [
    (Arch::Round, "round", &ROUND),
    (Arch::Segment, "segment", &SEGMENT),
    (Arch::Pointed, "pointed", &POINTED),
    (Arch::Flat, "flat", &FLAT),
];
const TOPS: [(Top, &str, &Message); 3] = [
    (Top::Plain, "plain", &PLAIN),
    (Top::Cornice, "cornice", &CORNICE),
    (Top::Pediment, "pediment", &PEDIMENT),
];
const SIDES: [(Faces, &str, &Message); 3] = [
    (Faces::Outside, "outside", &OUTSIDE),
    (Faces::Inside, "inside", &INSIDE),
    (Faces::Both, "both", &BOTH),
];

struct Window {
    open: bool,
    design: Option<Arcade>,
    around: Option<Surround>,
    same_type: bool,
    /// The rise of an arched top in the field, and whether it is half a circle instead.
    rise: (f64, bool),
}

thread_local! {
    static WINDOW: RefCell<Window> = const {
        RefCell::new(Window {
            open: false,
            design: None,
            around: None,
            same_type: false,
            rise: (0.3, true),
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
        // An arcade is one element: only the first ones of a large selection are looked at.
        let one = selected
            .iter()
            .take(16)
            .find_map(|id| Some((*id, arcade_of(&snapshot, *id)?)));
        let framed = selected.iter().any(|id| {
            spatial::type_of(&snapshot, *id)
                .is_some_and(|key| [types::DOOR, types::WINDOW].contains(&key.as_str()))
        });
        let mut made = Vec::new();
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-arcades"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 16.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                tall(ui, |ui| {
                    kit::fold(ui, "ab-arcade-row", &say.text(&ARCADE), true, |ui| {
                        let design = w.design.get_or_insert_with(Arcade::default);
                        made.extend(arcade(ui, design, one, &say));
                    });
                    kit::fold(ui, "ab-surround-bow", &say.text(&BOW), false, |ui| {
                        made.extend(bow(ui, &mut w.rise, &mut w.same_type, framed, &say));
                    });
                    kit::fold(ui, "ab-surround", &say.text(&AROUND), true, |ui| {
                        let around = w.around.get_or_insert_with(Surround::default);
                        made.extend(frame(ui, around, &mut w.same_type, framed, &say));
                    });
                });
            });
        w.open = stays;
        cx.actions.extend(made);
    });
}

fn number(ui: &mut Ui, title: &str, value: &mut f64, range: (f64, f64)) -> egui::Response {
    kit::field(ui, title, |ui, label| {
        let field = kit::number(value).range(range.0..=range.1).speed(0.01);
        ui.add(field.max_decimals(3)).labelled_by(label)
    })
}

fn choice<T: Copy + PartialEq>(
    ui: &mut Ui,
    title: &Message,
    value: &mut T,
    all: &[(T, &str, &Message)],
    say: &Say<'_>,
) {
    let now = all.iter().find(|(v, ..)| v == value);
    kit::field(ui, &say.text(title), |ui, label| {
        let _ = kit::combo(title.message_id)
            .selected_text(now.map_or_else(String::new, |(.., name)| say.text(name)))
            .show_ui(ui, |ui| {
                for (v, _, name) in all {
                    ui.selectable_value(value, *v, say.text(name));
                }
            })
            .response
            .labelled_by(label);
    });
}

fn word<T: PartialEq>(value: &T, all: &[(T, &'static str, &Message)]) -> &'static str {
    all.iter()
        .find(|(v, ..)| v == value)
        .map_or("", |(_, word, _)| word)
}

fn arcade(
    ui: &mut Ui,
    a: &mut Arcade,
    one: Option<(ObjectId, Arcade)>,
    say: &Say<'_>,
) -> Option<Action> {
    choice(ui, &ARCH, &mut a.arch, &ARCHES, say);
    kit::field(ui, &say.text(&BAYS), |ui, label| {
        ui.add(kit::number(&mut a.bays).range(1..=MOST_BAYS))
            .labelled_by(label)
    });
    number(ui, &say.text(&SIZE), &mut a.size, SIZE_RANGE);
    number(ui, &say.text(&SPRING), &mut a.spring, SPRING_RANGE);
    number(ui, &say.text(&CROWN), &mut a.crown, CROWN_RANGE);
    number(ui, &say.text(&COVER), &mut a.cover, COVER_RANGE).on_hover_text(say.text(&COVER_HINT));
    let widest = RADIUS_RANGE.1;
    number(ui, &say.text(&CURVE), &mut a.curve, (-widest, widest))
        .on_hover_text(say.text(&CURVE_HINT));
    ui.checkbox(&mut a.round, say.text(&COLUMNS));
    // The line that is drawn gives the length; the picture shows bays of three meters.
    let shown = match one {
        Some((_, of)) => Arcade {
            length: of.length,
            ..*a
        },
        None => Arcade {
            #[allow(clippy::cast_precision_loss, reason = "at most forty")]
            length: (3.0_f64.max(a.size + 1.0) * a.bays.max(1) as f64).min(if a.curve == 0.0 {
                f64::INFINITY
            } else {
                2.0 * a.curve.abs()
            }),
            ..*a
        },
    };
    picture(ui, &shown);
    if !shown.valid() {
        let error = arc_ui::theme::tokens(ui).colors.error;
        ui.colored_label(error, say.text(&BAD));
    }
    let design = serde_json::json!({
        "bays": a.bays, "arch": word(&a.arch, &ARCHES), "round": a.round, "size": a.size,
        "spring": a.spring, "crown": a.crown, "cover": a.cover, "curve": a.curve,
    });
    let mut out = None;
    if kit::primary(ui, &say.text(&PLACE), true)
        .on_hover_text(say.text(&PLACE_HINT))
        .clicked()
    {
        let intent = Intent::new(ARCADE_CREATE).with("design", design.clone());
        out = Some(Action::Start(intent));
    }
    ui.horizontal_wrapped(|ui| {
        let take = egui::Button::new(say.text(&TAKE));
        if ui.add_enabled(one.is_some(), take).clicked()
            && let Some((_, of)) = one
        {
            *a = of;
        }
        let change = egui::Button::new(say.text(&CHANGE));
        let other = one.is_some_and(|(_, of)| of != shown && shown.valid());
        if ui.add_enabled(other, change).clicked()
            && let Some((id, _)) = one
        {
            let intent = Intent::new(ARCADE_CHANGE)
                .with("component", id.to_string())
                .with("design", design);
            out = Some(Action::Intent(intent));
        }
    });
    out
}

/// The arcade from the front.
fn picture(ui: &mut Ui, a: &Arcade) {
    if !a.valid() {
        return;
    }
    let tokens = arc_ui::theme::tokens(ui);
    let stroke = Stroke::new(1.0, tokens.colors.text);
    let row = tokens.metrics.row_height;
    let (w, h) = (a.plan()[0], a.height() + archbuilder_model::arcade::SLAB);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), row * 5.0), Sense::hover());
    #[allow(clippy::cast_possible_truncation, reason = "a place on the screen")]
    let at = |x: f64, z: f64| {
        let scale = (f64::from(rect.width() - 8.0) / w).min(f64::from(rect.height() - 8.0) / h);
        pos2(
            rect.center().x + ((x - w / 2.0) * scale) as f32,
            rect.bottom() - 4.0 - (z * scale) as f32,
        )
    };
    for body in a.bodies() {
        let line = if let Some((foot, along)) = body.stands {
            let place = |p: &[f64; 2]| at(foot[0] + along[0] * p[0], p[1]);
            body.outline.iter().map(place).collect()
        } else {
            let xs = body.outline.iter().map(|p| p[0]);
            let low = xs.clone().fold(f64::INFINITY, f64::min);
            let high = xs.fold(f64::NEG_INFINITY, f64::max);
            let [z0, z1] = body.span;
            vec![at(low, z0), at(high, z0), at(high, z1), at(low, z1)]
        };
        ui.painter().add(Shape::closed_line(line, stroke));
    }
}

/// The arched top of the selected doors and windows.
fn bow(
    ui: &mut Ui,
    (rise, half): &mut (f64, bool),
    same_type: &mut bool,
    framed: bool,
    say: &Say<'_>,
) -> Option<Action> {
    ui.checkbox(half, say.text(&HALF));
    if !*half {
        number(ui, &say.text(&RISE), rise, RISE_RANGE);
    }
    ui.checkbox(same_type, say.text(&SAME_TYPE));
    kit::note(ui, &say.text(if framed { &BOW_HINT } else { &CHOOSE }));
    let base = Intent::new(INSERT_ARCH).with("same_type", *same_type);
    let mut out = None;
    if kit::primary(ui, &say.text(&BOW_APPLY), framed).clicked() {
        let arched = base.clone();
        out = Some(Action::Intent(if *half {
            arched
        } else {
            arched.with("rise", *rise)
        }));
    }
    let straight = egui::Button::new(say.text(&STRAIGHT));
    if ui.add_enabled(framed, straight).clicked() {
        out = Some(Action::Intent(base.with("rise", 0.0)));
    }
    out
}

fn frame(
    ui: &mut Ui,
    s: &mut Surround,
    same_type: &mut bool,
    framed: bool,
    say: &Say<'_>,
) -> Option<Action> {
    number(ui, &say.text(&WIDTH), &mut s.width, WIDTH_RANGE);
    number(ui, &say.text(&DEPTH), &mut s.depth, DEPTH_RANGE);
    choice(ui, &TOP, &mut s.top, &TOPS, say);
    choice(ui, &FACES, &mut s.faces, &SIDES, say);
    ui.checkbox(&mut s.sill, say.text(&SILL));
    ui.checkbox(&mut s.keystone, say.text(&KEYSTONE));
    ui.checkbox(same_type, say.text(&SAME_TYPE));
    if !framed {
        kit::note(ui, &say.text(&CHOOSE));
    }
    let base = Intent::new(SURROUND).with("same_type", *same_type);
    let mut out = None;
    if kit::primary(ui, &say.text(&APPLY), framed && s.valid()).clicked() {
        let intent = base
            .clone()
            .with("width", s.width)
            .with("depth", s.depth)
            .with("top", word(&s.top, &TOPS))
            .with("faces", word(&s.faces, &SIDES))
            .with("sill", s.sill)
            .with("keystone", s.keystone);
        out = Some(Action::Intent(intent));
    }
    let remove = egui::Button::new(say.text(&REMOVE));
    if ui.add_enabled(framed, remove).clicked() {
        out = Some(Action::Intent(base.with("remove", true)));
    }
    out
}
