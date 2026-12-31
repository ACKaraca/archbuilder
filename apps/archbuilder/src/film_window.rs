//! The window that saves the open 3D view as a picture and its walk as a video: size, background,
//! how long the walk takes and the buttons that play and save it. The choices stay for the
//! session; the time is the view's.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use arc_app::shell::{Action, PanelContext};
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::walk::VIEW_SET_WALK;
use archbuilder_io::picture::{SAVE_IMAGE, SAVE_PRESENTATION, SAVE_VIDEO};
use archbuilder_model::walk::SECONDS_RANGE;

use crate::display_dialog::Shown;
use crate::properties::kit;
use archbuilder_model::model_view::VisualStyle;

struct Message {
    message_id: &'static str,
}

const TITLE: Message = Message {
    message_id: "ab-film-title",
};
const SIZE: Message = Message {
    message_id: "ab-film-size",
};
const BACKGROUND: Message = Message {
    message_id: "ab-film-background",
};
const HINT: Message = Message {
    message_id: "ab-film-hint",
};
const SAVE_PICTURE: Message = Message {
    message_id: "ab-film-save-picture",
};
const AROUND: Message = Message {
    message_id: "ab-film-around",
};
const AROUND_HINT: Message = Message {
    message_id: "ab-film-around-hint",
};
const PAGE: Message = Message {
    message_id: "ab-film-page",
};
const PAGE_HINT: Message = Message {
    message_id: "ab-film-page-note",
};
const SAVE_PAGE: Message = Message {
    message_id: "ab-film-save-page",
};
const WALK: Message = Message {
    message_id: "ab-film-walk",
};
const NONE: Message = Message {
    message_id: "ab-film-walk-none",
};
const CAMERAS: Message = Message {
    message_id: "ab-film-cameras",
};
const SECONDS: Message = Message {
    message_id: "ab-film-seconds",
};
const ADD: Message = Message {
    message_id: "ab-tool-add-camera",
};
const REMOVE: Message = Message {
    message_id: "ab-film-remove-camera",
};
const PLAY: Message = Message {
    message_id: "ab-tool-play",
};
const SAVE_MOVIE: Message = Message {
    message_id: "ab-film-save-video",
};
const BACKGROUNDS: [(&str, Message); 3] = [
    (
        "sky",
        Message {
            message_id: "ab-film-sky",
        },
    ),
    (
        "white",
        Message {
            message_id: "ab-film-white",
        },
    ),
    (
        "transparent",
        Message {
            message_id: "ab-film-transparent",
        },
    ),
];
const RENDERING: Message = Message {
    message_id: "ab-film-rendering",
};
const RENDER: Message = Message {
    message_id: "ab-film-render",
};
const RENDER_HINT: Message = Message {
    message_id: "ab-film-render-hint",
};
/// The place of "photo" in [`RENDERINGS`].
const PHOTO: usize = 2;
const PHOTO_HINT: Message = Message {
    message_id: "ab-film-photo-hint",
};
const RENDERINGS: [(&str, Message); 4] = [
    (
        "view",
        Message {
            message_id: "ab-film-as-view",
        },
    ),
    (
        "draft",
        Message {
            message_id: "ab-film-draft",
        },
    ),
    (
        "photo",
        Message {
            message_id: "ab-film-photo",
        },
    ),
    (
        "fine",
        Message {
            message_id: "ab-film-fine",
        },
    ),
];
const CLOUDS: Message = Message {
    message_id: "ab-film-clouds",
};
const HOUR: Message = Message {
    message_id: "ab-film-hour",
};
const OWN_HOUR: Message = Message {
    message_id: "ab-film-own-hour",
};
const SKY_FILE: Message = Message {
    message_id: "ab-film-sky-file",
};
#[cfg(windows)]
const SKY_CHOOSE: Message = Message {
    message_id: "ab-film-sky-choose",
};
const SKY_TURN: Message = Message {
    message_id: "ab-film-sky-turn",
};
const SKY_HINT: Message = Message {
    message_id: "ab-film-sky-hint",
};
/// The sizes offered, in pixels.
const SIZES: [(u32, u32); 6] = [
    (1280, 720),
    (1920, 1080),
    (2560, 1440),
    (3840, 2160),
    (2048, 2048),
    (1080, 1920),
];

struct Choice {
    open: bool,
    size: usize,
    background: usize,
    rendering: usize,
    /// Whether the picture shows everything around the eye.
    around: bool,
    /// The part of the sky that clouds cover, in percent.
    clouds: f64,
    /// The hour of the sun, unless it is the one of the view.
    hour: Option<f64>,
    /// The file with a picture of the sky, and how far it is turned, in degrees.
    sky: String,
    turn: f64,
    /// The file being chosen beside the window.
    choosing: Option<Receiver<Option<PathBuf>>>,
    /// The time being typed or dragged, until it is written.
    seconds: Option<f64>,
}

thread_local! {
    static CHOICE: RefCell<Choice> = const {
        RefCell::new(Choice { open: false, size: 1, background: 0, rendering: 0, around: false, clouds: 0.0, hour: None,
            sky: String::new(), turn: 0.0, choosing: None, seconds: None })
    };
}

thread_local! {
    static PLAYING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Says whether a walk plays: the names of the levels are not drawn over it.
pub fn set_playing(playing: bool) {
    PLAYING.set(playing);
}

/// Whether a walk plays.
pub fn playing() -> bool {
    PLAYING.get()
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    CHOICE.with_borrow_mut(|c| c.open = !c.open);
}

/// The button of the realistic view that opens the window on a photorealistic picture.
fn render_button(ui: &Ui, cx: &PanelContext<'_>, shown: &Shown) {
    if CHOICE.with_borrow(|c| c.open) {
        return;
    }
    let say = |m: &Message| {
        cx.localize
            .message(m.message_id, &[])
            .unwrap_or_else(|| m.message_id.to_owned())
    };
    let margin = arc_ui::theme::tokens(ui).metrics.margin;
    egui::Area::new(egui::Id::unique(("ab-render", shown.tab)))
        .pivot(egui::Align2::RIGHT_BOTTOM)
        .fixed_pos(ui.max_rect().right_bottom() - Vec2::splat(margin))
        .show(ui.ctx(), |ui| {
            if ui
                .button(say(&RENDER))
                .on_hover_text(say(&RENDER_HINT))
                .clicked()
            {
                CHOICE.with_borrow_mut(|c| {
                    c.open = true;
                    c.rendering = PHOTO;
                });
            }
        });
}

type Say<'a> = &'a dyn Fn(&Message, &[(&str, arc_base::error::Value)]) -> String;

/// Draws the window while it is open and the viewport shows a 3D view.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>, shown: Option<&Shown>) {
    if let Some(shown) = shown.filter(|s| s.style == VisualStyle::Realistic) {
        render_button(ui, cx, shown);
    }
    CHOICE.with_borrow_mut(|choice| {
        let Some(shown) = shown.filter(|_| choice.open) else {
            choice.open = false;
            return;
        };
        let localize = cx.localize;
        let say = |m: &Message, args: &[(&str, arc_base::error::Value)]| {
            localize
                .message(m.message_id, args)
                .unwrap_or_else(|| m.message_id.to_owned())
        };
        let walk = shown.view.and_then(|id| {
            let snapshot = cx.app.tab(shown.tab).ok()?.document().snapshot();
            archbuilder_model::model_view::settings(&snapshot, id)?.walk
        });
        let mut started = Vec::new();
        let mut stays = true;
        let width = arc_ui::theme::tokens(ui).metrics.row_height * 14.0;
        egui::Window::new(say(&TITLE, &[]))
            .id(egui::Id::unique("ab-film"))
            .open(&mut stays)
            .collapsible(false)
            .resizable(false)
            .default_width(width)
            .default_pos(ui.max_rect().left_top() + Vec2::new(16.0, 16.0))
            .show(ui.ctx(), |ui| {
                picture(ui, choice, &say, &mut started);
                kit::section(ui, "film-walk", &say(&WALK, &[]), |ui| {
                    let view = shown.view.map(|v| v.to_string());
                    walked(ui, choice, (walk.as_ref(), view), &say, &mut started);
                });
                kit::section(ui, "film-page", &say(&PAGE, &[]), |ui| {
                    kit::note(ui, &say(&PAGE_HINT, &[]));
                    if kit::primary(ui, &say(&SAVE_PAGE, &[]), true).clicked() {
                        let background = BACKGROUNDS.get(choice.background).map_or("sky", |b| b.0);
                        started.push(Intent::new(SAVE_PRESENTATION).with("background", background));
                    }
                });
            });
        choice.open = stays;
        cx.actions.extend(started.into_iter().map(Action::Start));
    });
}

/// `command` with the size and the background that are chosen.
fn sized(command: &str, choice: &Choice) -> Intent {
    let (width, height) = SIZES.get(choice.size).copied().unwrap_or((1920, 1080));
    let background = BACKGROUNDS.get(choice.background).map_or("sky", |b| b.0);
    Intent::new(command)
        .with("width", width)
        .with("height", height)
        .with("background", background)
}

fn picture(ui: &mut Ui, choice: &mut Choice, say: Say<'_>, started: &mut Vec<Intent>) {
    let size = |at: usize| {
        SIZES
            .get(at)
            .map_or_else(String::new, |(w, h)| format!("{w} \u{d7} {h}"))
    };
    kit::field(ui, &say(&SIZE, &[]), |ui, label| {
        kit::combo("ab-film-size")
            .width(120.0)
            .selected_text(size(choice.size))
            .show_ui(ui, |ui| {
                for at in 0..SIZES.len() {
                    ui.selectable_value(&mut choice.size, at, size(at));
                }
            })
            .response
            .labelled_by(label);
    });
    let mut choose = |id: &str, label: &Message, names: &[(&str, Message)], at: &mut usize| {
        let name = |at: usize| names.get(at).map_or_else(String::new, |(_, m)| say(m, &[]));
        kit::field(ui, &say(label, &[]), |ui, label| {
            kit::combo(id)
                .selected_text(name(*at))
                .show_ui(ui, |ui| {
                    for k in 0..names.len() {
                        ui.selectable_value(at, k, name(k));
                    }
                })
                .response
                .labelled_by(label);
        });
    };
    choose(
        "ab-film-background",
        &BACKGROUND,
        &BACKGROUNDS,
        &mut choice.background,
    );
    choose(
        "ab-film-rendering",
        &RENDERING,
        &RENDERINGS,
        &mut choice.rendering,
    );
    ui.checkbox(&mut choice.around, say(&AROUND, &[]));
    let traced = choice.around || choice.rendering != 0;
    if traced {
        air(ui, choice, say);
    }
    let hint = if choice.around {
        &AROUND_HINT
    } else if choice.rendering == 0 {
        &HINT
    } else {
        &PHOTO_HINT
    };
    kit::note(ui, &say(hint, &[]));
    if kit::primary(ui, &say(&SAVE_PICTURE, &[]), true).clicked() {
        let rendering = RENDERINGS.get(choice.rendering).map_or("view", |r| r.0);
        let mut intent = sized(SAVE_IMAGE, choice)
            .with("rendering", rendering)
            .with("around", choice.around);
        if traced {
            intent = intent.with("clouds", choice.clouds / 100.0);
            if let Some(hour) = choice.hour {
                intent = intent.with("time", clock(hour));
            }
            let sky = choice.sky.trim();
            if !sky.is_empty() {
                intent = intent.with("sky", sky).with("sky_turn", choice.turn);
            }
        }
        started.push(intent);
    }
}

/// The hour `hour` of the day as `HH:MM`.
pub(crate) fn clock(hour: f64) -> String {
    let minutes = (hour.clamp(0.0, 23.99) * 60.0).round();
    format!("{:02.0}:{:02.0}", (minutes / 60.0).floor(), minutes % 60.0)
}

/// The sky of a photorealistic picture: the hour, the clouds and the file of a picture of it.
fn air(ui: &mut Ui, choice: &mut Choice, say: Say<'_>) {
    let mut own = choice.hour.is_some();
    if ui.checkbox(&mut own, say(&OWN_HOUR, &[])).changed() {
        choice.hour = own.then_some(12.0);
    }
    if let Some(hour) = &mut choice.hour {
        kit::field(ui, &say(&HOUR, &[]), |ui, label| {
            ui.add(
                egui::Slider::new(hour, 0.0..=23.75)
                    .step_by(0.25)
                    .custom_formatter(|v, _| clock(v))
                    .custom_parser(|text| {
                        let (hour, minute) = archbuilder_model::sun::parse_time(text.trim())?;
                        Some(f64::from(hour) + f64::from(minute) / 60.0)
                    }),
            )
            .labelled_by(label);
        });
    }
    if let Some(chosen) = &choice.choosing {
        match chosen.try_recv() {
            Ok(file) => {
                if let Some(file) = file {
                    choice.sky = file.display().to_string();
                }
                choice.choosing = None;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => choice.choosing = None,
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }
    kit::field(ui, &say(&SKY_FILE, &[]), |ui, label| {
        ui.add(kit::edit(&mut choice.sky).desired_width(ui.available_width()))
            .labelled_by(label);
    });
    #[cfg(windows)]
    if ui.button(say(&SKY_CHOOSE, &[])).clicked() && choice.choosing.is_none() {
        choice.choosing = Some(crate::library_window::aside(ui.ctx(), || {
            rfd::FileDialog::new()
                .add_filter("HDR, PNG, JPEG", &["hdr", "png", "jpg", "jpeg"])
                .pick_file()
        }));
    }
    let named = !choice.sky.trim().is_empty();
    let (label, value, range) = if named {
        (&SKY_TURN, &mut choice.turn, -180.0..=180.0)
    } else {
        (&CLOUDS, &mut choice.clouds, 0.0..=100.0)
    };
    kit::field(ui, &say(label, &[]), |ui, label| {
        ui.add(egui::Slider::new(value, range).max_decimals(0))
            .labelled_by(label);
    });
    if named {
        kit::note(ui, &say(&SKY_HINT, &[]));
    }
}

fn walked(
    ui: &mut Ui,
    choice: &mut Choice,
    (walk, view): (Option<&archbuilder_model::walk::Walk>, Option<String>),
    say: Say<'_>,
    started: &mut Vec<Intent>,
) {
    use crate::shortcuts::ui as words;
    let (Some(walk), Some(view)) = (walk, view) else {
        kit::note(ui, &say(&NONE, &[]));
        if ui.button(say(&ADD, &[])).clicked() {
            started.push(Intent::new(words::ADD_CAMERA));
        }
        return;
    };
    let count = i64::try_from(walk.cameras.len()).unwrap_or(0);
    kit::note(ui, &say(&CAMERAS, &[("count", count.into())]));
    let mut seconds = choice.seconds.unwrap_or(walk.seconds);
    let made = kit::field(ui, &say(&SECONDS, &[]), |ui, label| {
        ui.add(
            kit::number(&mut seconds)
                .range(SECONDS_RANGE.0..=SECONDS_RANGE.1)
                .speed(0.5)
                .max_decimals(1),
        )
        .labelled_by(label)
    });
    if made.changed() {
        choice.seconds = Some(seconds);
    }
    // Written once, when the drag or the typing ends.
    if !made.dragged()
        && !made.has_focus()
        && let Some(seconds) = choice.seconds.take()
        && (seconds - walk.seconds).abs() > 1e-6
    {
        started.push(
            Intent::new(VIEW_SET_WALK)
                .with("view", view.clone())
                .with("seconds", seconds),
        );
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button(say(&ADD, &[])).clicked() {
            started.push(Intent::new(words::ADD_CAMERA));
        }
        if ui.button(say(&REMOVE, &[])).clicked() {
            started.push(
                Intent::new(VIEW_SET_WALK)
                    .with("view", view)
                    .with("remove_last", true),
            );
        }
        if ui.button(say(&PLAY, &[])).clicked() {
            started.push(Intent::new(words::PLAY));
        }
    });
    if kit::primary(ui, &say(&SAVE_MOVIE, &[]), true).clicked() {
        started.push(sized(SAVE_VIDEO, choice));
    }
}
