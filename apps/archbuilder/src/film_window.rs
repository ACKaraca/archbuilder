//! The window that saves the open 3D view as a picture and its walk as a video: size, background,
//! how long the walk takes and the buttons that play and save it. The choices stay for the
//! session; the time is the view's.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::walk::VIEW_SET_WALK;
use archbuilder_io::picture::{SAVE_IMAGE, SAVE_PRESENTATION, SAVE_VIDEO};
use archbuilder_model::walk::SECONDS_RANGE;

use crate::display_dialog::Shown;
use crate::properties::kit;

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
/// The sizes offered, in pixels.
const SIZES: [(u32, u32); 6] = [
    (1280, 720),
    (1920, 1080),
    (2560, 1440),
    (3840, 2160),
    (2048, 2048),
    (1080, 1920),
];

#[derive(Clone, Copy)]
struct Choice {
    open: bool,
    size: usize,
    background: usize,
    rendering: usize,
    /// Whether the picture shows everything around the eye.
    around: bool,
    /// The time being typed or dragged, until it is written.
    seconds: Option<f64>,
}

thread_local! {
    static CHOICE: RefCell<Choice> = const {
        RefCell::new(Choice { open: false, size: 1, background: 0, rendering: 0, around: false, seconds: None })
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

type Say<'a> = &'a dyn Fn(&Message, &[(&str, arc_base::error::Value)]) -> String;

/// Draws the window while it is open and the viewport shows a 3D view.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>, shown: Option<&Shown>) {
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
fn sized(command: &str, choice: Choice) -> Intent {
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
        started.push(
            sized(SAVE_IMAGE, *choice)
                .with("rendering", rendering)
                .with("around", choice.around),
        );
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
        started.push(sized(SAVE_VIDEO, *choice));
    }
}
