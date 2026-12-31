//! The window that sets how the open 3D view is displayed: visual style, edges, smooth lines, the
//! transparency of faces, silhouettes, shadows, fading with depth and light. The view shows each change at once; only `OK` writes
//! them, in one undo step, and closing the window any other way brings back what was there.

use std::cell::RefCell;

use arc_app::application::TabId;
use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_model::explode::{MAX_GAP, MAX_MOVE};
use archbuilder_model::model_view::VisualStyle;
use archbuilder_model::sun;
use archbuilder_model::view_look::{Fade, Look, MAX_LIGHT, Strengths};

use crate::properties::kit;

/// The line weights offered for silhouettes, in millimeters.
const WEIGHTS: [f64; 8] = [0.25, 0.35, 0.5, 0.7, 1.0, 1.4, 2.0, 3.0];
/// The weight silhouettes get when they are switched on.
const WEIGHT: f64 = 0.7;

pub(crate) struct Message {
    pub(crate) message_id: &'static str,
}

const TITLE: Message = Message {
    message_id: "ab-display-title",
};
const STYLE: Message = Message {
    message_id: "ab-display-style",
};
const EDGES: Message = Message {
    message_id: "ab-display-edges",
};
const SMOOTH: Message = Message {
    message_id: "ab-display-smooth",
};
const TRANSPARENCY: Message = Message {
    message_id: "ab-display-transparency",
};
const SILHOUETTES: Message = Message {
    message_id: "ab-display-silhouettes",
};
const WEIGHT_LABEL: Message = Message {
    message_id: "ab-display-silhouette-weight",
};
const EDGES_ALWAYS: Message = Message {
    message_id: "ab-display-edges-always",
};
const NO_FACES: Message = Message {
    message_id: "ab-display-no-faces",
};
const FACES_HIDE: Message = Message {
    message_id: "ab-display-faces-hide",
};
const LOCKED: Message = Message {
    message_id: "ab-display-locked",
};
const UNSAVED: Message = Message {
    message_id: "ab-display-unsaved",
};
const MODEL: Message = Message {
    message_id: "ab-display-model",
};
const SHADOW_GROUP: Message = Message {
    message_id: "ab-display-shadow-group",
};
const SHADOWS: Message = Message {
    message_id: "ab-display-shadows",
};
const CORNERS: Message = Message {
    message_id: "ab-display-corners",
};
const SHADOW_STRENGTH: Message = Message {
    message_id: "ab-display-shadow-strength",
};
const DEPTH_GROUP: Message = Message {
    message_id: "ab-display-depth-group",
};
const FADE: Message = Message {
    message_id: "ab-display-fade",
};
const FADE_START: Message = Message {
    message_id: "ab-display-fade-start",
};
const FADE_END: Message = Message {
    message_id: "ab-display-fade-end",
};
const FADE_STRENGTH: Message = Message {
    message_id: "ab-display-fade-strength",
};
const LIGHT_GROUP: Message = Message {
    message_id: "ab-display-light-group",
};
const SUNLIGHT: Message = Message {
    message_id: "ab-display-sunlight",
};
const SUN_STRENGTH: Message = Message {
    message_id: "ab-display-sun-strength",
};
const SKY_STRENGTH: Message = Message {
    message_id: "ab-display-sky-strength",
};
const SUN_TIME: Message = Message {
    message_id: "ab-display-time",
};
const SUN_DATE: Message = Message {
    message_id: "ab-display-date",
};
const LATITUDE: Message = Message {
    message_id: "ab-display-latitude",
};
const LONGITUDE: Message = Message {
    message_id: "ab-display-longitude",
};
const UTC_OFFSET: Message = Message {
    message_id: "ab-display-utc-offset",
};
const OWN_COLORS: Message = Message {
    message_id: "ab-display-own-colors",
};
const SEE_THROUGH: Message = Message {
    message_id: "ab-display-see-through",
};
const SUN_PATH: Message = Message {
    message_id: "ab-display-sun-path",
};
const RUN_DAY: Message = Message {
    message_id: "ab-display-run-day",
};
const STOP: Message = Message {
    message_id: "ab-display-stop-day",
};
const NO_SUN: Message = Message {
    message_id: "ab-display-no-sun",
};
const NIGHT: Message = Message {
    message_id: "ab-display-night",
};
const PRESET: Message = Message {
    message_id: "ab-display-preset",
};
const NO_EDGES: Message = Message {
    message_id: "ab-display-no-edges",
};
const ALWAYS_SUNLIT: Message = Message {
    message_id: "ab-display-always-sunlit",
};
const AUTO_EXPOSURE: Message = Message {
    message_id: "ab-display-exposure-auto",
};
const EXPOSURE: Message = Message {
    message_id: "ab-display-exposure",
};
const PRESET_CHOOSE: Message = Message {
    message_id: "ab-display-preset-choose",
};
const PRESET_WHITE: Message = Message {
    message_id: "ab-display-preset-white",
};
const PRESET_LINES: Message = Message {
    message_id: "ab-display-preset-lines",
};
const PRESET_HAND: Message = Message {
    message_id: "ab-display-preset-hand",
};
const PRESET_SUN: Message = Message {
    message_id: "ab-display-preset-sun",
};
const PRESET_DIAGRAM: Message = Message {
    message_id: "ab-display-preset-diagram",
};
const WHITE: Message = Message {
    message_id: "ab-display-white",
};
const ENTOURAGE: Message = Message {
    message_id: "ab-display-entourage",
};
const HAND: Message = Message {
    message_id: "ab-display-hand",
};
const NO_HAND: Message = Message {
    message_id: "ab-display-no-hand",
};
const APART: Message = Message {
    message_id: "ab-display-apart",
};
const STOREYS: Message = Message {
    message_id: "ab-display-apart-storeys",
};
const TOPS: Message = Message {
    message_id: "ab-display-apart-tops",
};
const MOVED: Message = Message {
    message_id: "ab-display-moved",
};
const BY: Message = Message {
    message_id: "ab-display-apart-by",
};
const MOVE: Message = Message {
    message_id: "ab-display-apart-move",
};
const BACK: Message = Message {
    message_id: "ab-display-apart-back",
};
const BACK_ALL: Message = Message {
    message_id: "ab-display-apart-back-all",
};
const PICK: Message = Message {
    message_id: "ab-display-apart-pick",
};
const SAVE_FIRST: Message = Message {
    message_id: "ab-display-apart-save-first",
};
const OK: Message = Message {
    message_id: "ab-display-ok",
};
const CANCEL: Message = Message {
    message_id: "ab-display-cancel",
};

/// The 3D view a viewport shows and how it is displayed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shown {
    /// The tab.
    pub tab: TabId,
    /// The saved view; `None` for the default 3D view, whose display lasts for the session.
    pub view: Option<ObjectId>,
    /// The visual style.
    pub style: VisualStyle,
    /// The rest.
    pub look: Look,
    /// Whether the view's template sets the display.
    pub locked: bool,
}

/// The open window.
struct Draft {
    /// The view as it was when the window opened.
    before: Shown,
    style: VisualStyle,
    look: Look,
    /// The weight silhouettes get back when they are switched off and on.
    weight: f64,
    /// The fading that comes back the same way.
    fade: Fade,
    /// The minute of the day while the sun runs through it.
    running: Option<f64>,
    /// How far the button moves the selected elements, in meters.
    by: [f64; 3],
}

/// The displays of a presentation: the name, the style and what the look sets. The place and the
/// time of the sun and how far the building is taken apart stay.
fn presets() -> [(&'static Message, VisualStyle, Look); 5] {
    let plain = Look::default();
    [
        (
            &PRESET_WHITE,
            VisualStyle::Shaded,
            Look {
                white: true,
                sunlight: true,
                shadows: true,
                corners: true,
                strengths: Strengths {
                    shadow: 45,
                    ..Strengths::default()
                },
                ..plain
            },
        ),
        (
            &PRESET_LINES,
            VisualStyle::HiddenLine,
            Look {
                silhouettes: Some(0.7),
                ..plain
            },
        ),
        (
            &PRESET_HAND,
            VisualStyle::HiddenLine,
            Look { hand: 60, ..plain },
        ),
        (
            &PRESET_SUN,
            VisualStyle::Shaded,
            Look {
                sunlight: true,
                shadows: true,
                corners: true,
                ..plain
            },
        ),
        (
            &PRESET_DIAGRAM,
            VisualStyle::ConsistentColors,
            Look {
                edges: true,
                silhouettes: Some(1.0),
                ..plain
            },
        ),
    ]
}

thread_local! {
    static OPEN: RefCell<Option<Draft>> = const { RefCell::new(None) };
}

/// Opens the window for the 3D view `shown`.
pub fn open(shown: Shown) {
    OPEN.set(Some(Draft {
        before: shown,
        style: shown.style,
        look: shown.look,
        weight: shown.look.silhouettes.unwrap_or(WEIGHT),
        fade: shown.look.fade.unwrap_or_default(),
        running: None,
        by: [0.0; 3],
    }));
}

/// What the window shows for the view `view` of `tab` before it is confirmed.
pub fn preview(tab: TabId, view: Option<ObjectId>) -> Option<(VisualStyle, Look)> {
    OPEN.with_borrow(|open| {
        open.as_ref()
            .filter(|d| (d.before.tab, d.before.view) == (tab, view))
            .map(|d| (d.style, d.look))
    })
}

/// The parameters of the command that sets `style` and `look`.
fn intent(style: VisualStyle, look: &Look) -> Intent {
    let fade = look.fade.unwrap_or_default();
    let (year, month, day) = look.sun.date;
    let (hour, minute) = look.sun.time;
    Intent::new(crate::shortcuts::ui::VIEW_DISPLAY)
        .with("style", style.name())
        .with("edges", look.edges)
        .with("smooth", look.smooth)
        .with("transparency", look.transparency)
        .with("silhouettes", look.silhouettes.unwrap_or(0.0))
        .with("shadows", look.shadows)
        .with("corners", look.corners)
        .with("fade", look.fade.map_or(0, |f| f.strength))
        .with("fade_start", fade.start)
        .with("fade_end", fade.end)
        .with("sunlight", look.sunlight)
        .with("sun_strength", look.strengths.sun)
        .with("sky_strength", look.strengths.sky)
        .with("shadow_strength", look.strengths.shadow)
        .with("latitude", look.sun.latitude)
        .with("longitude", look.sun.longitude)
        .with("date", format!("{year:04}-{month:02}-{day:02}"))
        .with("time", format!("{hour:02}:{minute:02}"))
        .with("utc_offset", look.sun.utc_offset)
        .with("exposure", look.exposure.unwrap_or(0))
        .with("white", look.white)
        .with("hand", look.hand)
        .with("explode_storeys", look.explode.storeys)
        .with("explode_tops", look.explode.tops)
        .with("entourage", look.entourage)
}

/// Draws the window while it is open. `shown` is the 3D view of the viewport: another view, or a
/// drawing, closes the window.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>, shown: Option<&Shown>) {
    crate::sun_path::follow(shown.map(|s| {
        let look = preview(s.tab, s.view).map_or(s.look, |(_, look)| look);
        look.sun
    }));
    OPEN.with_borrow_mut(|open| {
        let Some(draft) = open else {
            return;
        };
        let same = shown.is_some_and(|s| *s == draft.before);
        let key = |key| {
            ui.ctx()
                .input_mut(|i| i.consume_key(egui::Modifiers::NONE, key))
        };
        if !same || key(egui::Key::Escape) {
            *open = None;
            ui.ctx().request_repaint();
            return;
        }
        let localize = cx.localize;
        let say = |m: &Message| {
            localize
                .message(m.message_id, &[])
                .unwrap_or_else(|| m.message_id.to_owned())
        };
        let separator = archbuilder_model::units::decimal_separator(cx.language);
        let width = arc_ui::theme::tokens(ui).metrics.row_height * 14.0;
        let mut stays = true;
        let mut decided = None;
        let selected = cx.view.as_ref().map(|v| v.selection().to_vec());
        let selected = selected.unwrap_or_default();
        let mut moves = None;
        let was = (draft.style, draft.look);
        egui::Window::new(say(&TITLE))
            .id(egui::Id::unique("ab-display"))
            .open(&mut stays)
            .collapsible(false)
            .resizable(false)
            .default_width(width)
            // Beside the view, over the panels at its left when there are any, so the change shows.
            .default_pos(ui.max_rect().left_top() + Vec2::new(-width - 32.0, 16.0))
            .show(ui.ctx(), |ui| {
                if draft.before.locked {
                    kit::note(ui, &say(&LOCKED));
                }
                // All groups open are higher than a small screen; the buttons stay in sight.
                egui::ScrollArea::vertical()
                    .max_height((ui.ctx().content_rect().height() - 290.0).max(160.0))
                    .show(ui, |ui| {
                        ui.add_enabled_ui(!draft.before.locked, |ui| {
                            preset_options(ui, draft, &say);
                            kit::section(ui, "display-model", &say(&MODEL), |ui| {
                                options(ui, draft, &say, separator);
                            });
                            light_options(ui, draft, &say, separator);
                            apart_options(ui, draft, &say, separator);
                        });
                        moves = move_options(ui, draft, &selected, &say, separator);
                    });
                if draft.before.view.is_none() {
                    kit::note(ui, &say(&UNSAVED));
                }
                kit::line_with(
                    ui,
                    |ui| {
                        if kit::primary(ui, &say(&OK), !draft.before.locked).clicked() {
                            decided = Some(true);
                        }
                        if ui.button(say(&CANCEL)).clicked() {
                            decided = Some(false);
                        }
                    },
                    |_| {},
                );
            });
        if was != (draft.style, draft.look) {
            ui.ctx().request_repaint();
        }
        cx.actions.extend(moves.map(Action::Start));
        if decided == Some(true)
            && (draft.style, draft.look) != (draft.before.style, draft.before.look)
        {
            cx.actions
                .push(Action::Start(intent(draft.style, &draft.look)));
        }
        if decided.is_some() || !stays {
            *open = None;
            ui.ctx().request_repaint();
        }
    });
}

pub(crate) type Say<'a> = &'a dyn Fn(&Message) -> String;

/// A choice that is on or off, gray with the reason where it does not apply. Whether it changed.
fn check(ui: &mut Ui, say: Say<'_>, on: &mut bool, text: &Message, why: Why) -> bool {
    let made = ui.add_enabled(why.is_ok(), egui::Checkbox::new(on, say(text)));
    let changed = made.changed();
    if let Err(why) = why {
        made.on_disabled_hover_text(say(why));
    }
    changed
}

/// Whether an option applies, or why it does not.
type Why = Result<(), &'static Message>;

/// A percentage from `range`, gray with the reason where it does not apply. Whether it changed.
fn percent(
    ui: &mut Ui,
    say: Say<'_>,
    value: &mut u8,
    range: std::ops::RangeInclusive<u8>,
    text: &Message,
    why: Why,
) -> bool {
    kit::field(ui, &say(text), |ui, label| {
        let made = ui
            .add_enabled(why.is_ok(), egui::Slider::new(value, range))
            .labelled_by(label);
        let changed = made.changed();
        if let Err(why) = why {
            made.on_disabled_hover_text(say(why));
        }
        changed
    })
}

/// Shadows, depth and light.
fn light_options(ui: &mut Ui, draft: &mut Draft, say: Say<'_>, separator: char) {
    let faces: Why = match draft.style {
        VisualStyle::Wireframe => Err(&NO_FACES),
        VisualStyle::HiddenLine => Err(&FACES_HIDE),
        _ => Ok(()),
    };
    let look = &mut draft.look;
    kit::section(ui, "display-shadows", &say(&SHADOW_GROUP), |ui| {
        check(ui, say, &mut look.shadows, &SHADOWS, faces);
        let strength = &mut look.strengths.shadow;
        ui.add_enabled_ui(look.shadows, |ui| {
            percent(ui, say, strength, 0..=100, &SHADOW_STRENGTH, faces);
        });
        let opaque = if look.transparency > 0 {
            Err(&SEE_THROUGH)
        } else {
            Ok(())
        };
        check(ui, say, &mut look.corners, &CORNERS, faces.and(opaque));
    });
    kit::fold(ui, "display-depth", &say(&DEPTH_GROUP), false, |ui| {
        let mut on = look.fade.is_some();
        let mut changed = check(ui, say, &mut on, &FADE, faces);
        ui.add_enabled_ui(on, |ui| {
            let fade = &mut draft.fade;
            if percent(ui, say, &mut fade.start, 0..=100, &FADE_START, faces) {
                fade.end = fade.end.max(fade.start);
                changed = true;
            }
            if percent(ui, say, &mut fade.end, 0..=100, &FADE_END, faces) {
                fade.start = fade.start.min(fade.end);
                changed = true;
            }
            changed |= percent(ui, say, &mut fade.strength, 1..=100, &FADE_STRENGTH, faces);
        });
        if changed {
            look.fade = on.then_some(draft.fade);
        }
    });
    let lit = match draft.style {
        VisualStyle::ConsistentColors => Err(&OWN_COLORS),
        _ => faces,
    };
    kit::fold(ui, "display-light", &say(&LIGHT_GROUP), false, |ui| {
        let realistic = draft.style == VisualStyle::Realistic;
        let mut sunlit = look.sunlight || realistic;
        let choice = if realistic { Err(&ALWAYS_SUNLIT) } else { lit };
        if check(ui, say, &mut sunlit, &SUNLIGHT, choice) {
            look.sunlight = sunlit;
        }
        let strengths = &mut look.strengths;
        ui.add_enabled_ui(sunlit, |ui| {
            percent(
                ui,
                say,
                &mut strengths.sun,
                0..=MAX_LIGHT,
                &SUN_STRENGTH,
                lit,
            );
            percent(
                ui,
                say,
                &mut strengths.sky,
                0..=MAX_LIGHT,
                &SKY_STRENGTH,
                lit,
            );
        });
        if realistic {
            exposure(ui, say, &mut look.exposure);
        }
        let mut path = crate::sun_path::on();
        if check(ui, say, &mut path, &SUN_PATH, Ok(())) {
            crate::sun_path::set(path);
        }
        let used = faces.is_ok() && (look.shadows || (look.sunlight && lit.is_ok()));
        let shown = ui.add_enabled_ui(used || path, |ui| {
            run_day(ui, &mut draft.running, &mut look.sun, say);
            sun_options(ui, &mut look.sun, say, separator);
        });
        let used = used || path;
        if !used {
            shown.response.on_disabled_hover_text(say(&NO_SUN));
        } else if look.sun.position().altitude <= 0.0 {
            kit::note(ui, &say(&NIGHT));
        }
    });
}

/// Automatic exposure, or one by hand.
fn exposure(ui: &mut Ui, say: Say<'_>, value: &mut Option<u16>) {
    let mut automatic = value.is_none();
    if check(ui, say, &mut automatic, &AUTO_EXPOSURE, Ok(())) {
        *value = (!automatic).then_some(100);
    }
    if let Some(percent) = value {
        kit::field(ui, &say(&EXPOSURE), |ui, label| {
            let (min, max) = archbuilder_model::view_look::EXPOSURE_RANGE;
            ui.add(egui::Slider::new(percent, min..=max))
                .labelled_by(label);
        });
    }
}

/// The button that runs the sun through its day, and the step of this frame.
fn run_day(ui: &mut Ui, running: &mut Option<f64>, sun: &mut sun::Setting, say: Say<'_>) {
    /// Minutes of the day in a second.
    const SPEED: f64 = 75.0;
    let text = if running.is_some() { &STOP } else { &RUN_DAY };
    if ui.button(say(text)).clicked() {
        *running = if running.is_some() { None } else { Some(0.0) };
    }
    let Some(minute) = running else {
        return;
    };
    let way = sun::day(0.0, sun);
    let (Some((first, _)), Some((last, _))) = (way.first(), way.last()) else {
        *running = None;
        return;
    };
    let step = f64::from(ui.input(|i| i.stable_dt).min(0.2)) * SPEED;
    let next = (*minute + step).max(f64::from(*first));
    if next > f64::from(*last) {
        *running = None;
        return;
    }
    *minute = next;
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a minute of the day"
    )]
    let whole = next as u32;
    sun.time = (whole / 60, whole % 60);
    ui.ctx().request_repaint();
}

/// The time, date and place of the sun.
pub(crate) fn sun_options(ui: &mut Ui, sun: &mut sun::Setting, say: Say<'_>, separator: char) {
    /// Minutes between two steps of the time slider.
    const STEP: u32 = 5;
    kit::field(ui, &say(&SUN_TIME), |ui, label| {
        let mut minutes = sun.time.0 * 60 + sun.time.1;
        let slider = egui::Slider::new(&mut minutes, 0..=24 * 60 - STEP)
            .step_by(f64::from(STEP))
            .custom_formatter(|v, _| {
                #[allow(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "the minutes of a day"
                )]
                let v = v.max(0.0) as u32;
                format!("{:02}:{:02}", v / 60, v % 60)
            })
            .custom_parser(|text| {
                sun::parse_time(text).map(|(hour, minute)| f64::from(hour * 60 + minute))
            });
        if ui.add(slider).labelled_by(label).changed() {
            sun.time = (minutes / 60, minutes % 60);
        }
    });
    kit::field(ui, &say(&SUN_DATE), |ui, label| {
        let (mut year, mut month, mut day) = sun.date;
        let mut changed = false;
        let mut number = |ui: &mut Ui, field: egui::DragValue<'_>| {
            changed |= ui.add(field.speed(0.1)).labelled_by(label).changed();
        };
        number(ui, kit::number(&mut day).range(1..=31));
        number(ui, kit::number(&mut month).range(1..=12));
        number(
            ui,
            kit::number(&mut year)
                .range(1900..=2100)
                .custom_formatter(|v, _| format!("{v:.0}")),
        );
        if changed {
            // A day the month does not have becomes its last one.
            while day > 28 && sun::parse_date(&format!("{year}-{month}-{day}")).is_none() {
                day -= 1;
            }
            sun.date = (year, month, day);
        }
    });
    let mut number = |text: &Message, value: &mut f64, limits: (f64, f64), speed: f64| {
        kit::field(ui, &say(text), |ui, label| {
            let field = kit::number(value)
                .range(limits.0..=limits.1)
                .speed(speed)
                .max_decimals(4)
                .custom_formatter(move |v, _| v.to_string().replace('.', &separator.to_string()))
                .custom_parser(|text| text.trim().replace(',', ".").parse().ok());
            ui.add(field).labelled_by(label);
        });
    };
    number(&LATITUDE, &mut sun.latitude, (-90.0, 90.0), 0.1);
    number(&LONGITUDE, &mut sun.longitude, (-180.0, 180.0), 0.1);
    number(&UTC_OFFSET, &mut sun.utc_offset, (-12.0, 14.0), 0.02);
}

/// The choice of a presentation, which sets the options under it.
fn preset_options(ui: &mut Ui, draft: &mut Draft, say: Say<'_>) {
    let presets = presets().map(|(name, style, look)| {
        let look = Look {
            sun: draft.look.sun,
            explode: draft.look.explode,
            ..look
        };
        (name, style, look)
    });
    let now = (draft.style, draft.look);
    let current = presets
        .iter()
        .find(|(_, style, look)| (*style, *look) == now)
        .map_or(&PRESET_CHOOSE, |(name, ..)| name);
    kit::field(ui, &say(&PRESET), |ui, label| {
        kit::combo("ab-display-preset")
            .selected_text(say(current))
            .show_ui(ui, |ui| {
                for (name, style, look) in presets {
                    if ui
                        .selectable_label((style, look) == now, say(name))
                        .clicked()
                    {
                        (draft.style, draft.look) = (style, look);
                        draft.weight = look.silhouettes.unwrap_or(draft.weight);
                    }
                }
            })
            .response
            .labelled_by(label);
    });
}

/// A length in meters from `range`.
fn meters(
    ui: &mut Ui,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    separator: char,
) -> egui::Response {
    ui.add(
        kit::number(value)
            .range(range)
            .speed(0.05)
            .max_decimals(2)
            .custom_formatter(move |v, _| {
                let v = (v * 100.0).round() / 100.0;
                v.to_string().replace('.', &separator.to_string())
            })
            .custom_parser(|text| text.trim().replace(',', ".").parse().ok()),
    )
}

/// How far the building is taken apart.
fn apart_options(ui: &mut Ui, draft: &mut Draft, say: Say<'_>, separator: char) {
    let explode = &mut draft.look.explode;
    kit::fold(ui, "display-apart", &say(&APART), false, |ui| {
        for (text, value) in [(&STOREYS, &mut explode.storeys), (&TOPS, &mut explode.tops)] {
            kit::field(ui, &say(text), |ui, label| {
                meters(ui, value, 0.0..=MAX_GAP, separator).labelled_by(label);
            });
        }
    });
}

/// Moving the `selected` elements by hand, written at once. It is the view's own, also when a
/// template sets the rest.
fn move_options(
    ui: &mut Ui,
    draft: &mut Draft,
    selected: &[ObjectId],
    say: Say<'_>,
    separator: char,
) -> Option<Intent> {
    let mut out = None;
    kit::fold(ui, "display-moved", &say(&MOVED), false, |ui| {
        let Some(view) = draft.before.view else {
            kit::note(ui, &say(&SAVE_FIRST));
            return;
        };
        kit::field(ui, &say(&BY), |ui, label| {
            for value in &mut draft.by {
                meters(ui, value, -MAX_MOVE..=MAX_MOVE, separator).labelled_by(label);
            }
        });
        let mut button = |ui: &mut Ui, text, elements: Option<&[ObjectId]>, by: [f64; 3]| {
            let ready = elements.is_none_or(|e| !e.is_empty());
            let made = ui
                .add_enabled(ready, egui::Button::new(say(text)))
                .on_disabled_hover_text(say(&PICK));
            if made.clicked() {
                let ids = elements.unwrap_or_default().iter();
                let ids: Vec<String> = ids.map(ToString::to_string).collect();
                out = Some(
                    Intent::new(archbuilder_commands::graphics::DISPLACE)
                        .with("view", view.to_string())
                        .with("elements", ids)
                        .with("offset", by.to_vec()),
                );
            }
        };
        ui.horizontal_wrapped(|ui| {
            button(ui, &MOVE, Some(selected), draft.by);
            button(ui, &BACK, Some(selected), [0.0; 3]);
            button(ui, &BACK_ALL, None, [0.0; 3]);
        });
    });
    out
}

fn options(ui: &mut Ui, draft: &mut Draft, say: Say<'_>, separator: char) {
    kit::field(ui, &say(&STYLE), |ui, label| {
        let name = |style| {
            let (id, _) = crate::style_menu::face(style);
            say(&Message { message_id: id })
        };
        kit::combo("ab-display-style")
            .selected_text(name(draft.style))
            .show_ui(ui, |ui| {
                for style in VisualStyle::ALL {
                    let chosen = ui.selectable_value(&mut draft.style, style, name(style));
                    if chosen.changed() && style == VisualStyle::Realistic {
                        draft.look.shadows = true;
                        draft.look.corners = true;
                        draft.look.sunlight = true;
                    }
                }
            })
            .response
            .labelled_by(label);
    });
    let faces = match draft.style {
        VisualStyle::Wireframe => Err(&NO_FACES),
        VisualStyle::HiddenLine => Err(&FACES_HIDE),
        _ => Ok(()),
    };
    // Lit faces with and without edges are two styles; the other styles with edges always draw them.
    let edges = match draft.style {
        VisualStyle::Wireframe | VisualStyle::HiddenLine => Err(&EDGES_ALWAYS),
        VisualStyle::Realistic => Err(&NO_EDGES),
        _ => Ok(()),
    };
    let mut on = match draft.style {
        VisualStyle::Shaded | VisualStyle::Realistic => false,
        VisualStyle::ConsistentColors => draft.look.edges,
        _ => true,
    };
    if check(ui, say, &mut on, &EDGES, edges) {
        match draft.style {
            VisualStyle::Shaded | VisualStyle::ShadedEdges if on => {
                draft.style = VisualStyle::ShadedEdges;
            }
            VisualStyle::Shaded | VisualStyle::ShadedEdges => draft.style = VisualStyle::Shaded,
            _ => draft.look.edges = on,
        }
    }
    check(ui, say, &mut draft.look.smooth, &SMOOTH, Ok(()));
    check(ui, say, &mut draft.look.white, &WHITE, faces);
    check(ui, say, &mut draft.look.entourage, &ENTOURAGE, faces);
    let hand = match draft.style {
        VisualStyle::Wireframe => Err(&NO_HAND),
        _ => Ok(()),
    };
    percent(ui, say, &mut draft.look.hand, 0..=100, &HAND, hand);
    kit::field(ui, &say(&TRANSPARENCY), |ui, label| {
        let slider = egui::Slider::new(&mut draft.look.transparency, 0..=100);
        let made = ui.add_enabled(faces.is_ok(), slider).labelled_by(label);
        if let Err(why) = faces {
            made.on_disabled_hover_text(say(why));
        }
    });
    let contours = match draft.style {
        VisualStyle::Wireframe => Err(&NO_FACES),
        _ => Ok(()),
    };
    let mut on = draft.look.silhouettes.is_some();
    if check(ui, say, &mut on, &SILHOUETTES, contours) {
        draft.look.silhouettes = on.then_some(draft.weight);
    }
    kit::field(ui, &say(&WEIGHT_LABEL), |ui, label| {
        let text = |w: f64| w.to_string().replace('.', &separator.to_string());
        ui.add_enabled_ui(contours.is_ok() && on, |ui| {
            kit::combo("ab-display-weight")
                .selected_text(text(draft.weight))
                .show_ui(ui, |ui| {
                    for w in WEIGHTS {
                        if ui.selectable_value(&mut draft.weight, w, text(w)).clicked() {
                            draft.look.silhouettes = Some(w);
                        }
                    }
                })
                .response
                .labelled_by(label);
        });
    });
}
