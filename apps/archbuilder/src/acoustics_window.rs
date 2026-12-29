//! The window of the room acoustics: how long a sound rings in a room with what covers it, what is
//! wanted for its use, and how much is to be added.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::structure::PROPERTY_SET;
use archbuilder_model::acoustics::{self, Cover, OCTAVES, Purpose, Room, Wanted};
use archbuilder_model::units;

use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;
use crate::tiling_window::length;

const TITLE: Message = Message {
    message_id: "ab-acoustics-title",
};
const NONE: Message = Message {
    message_id: "ab-acoustics-none",
};
const ROOM: Message = Message {
    message_id: "ab-acoustics-room",
};
const PURPOSE: Message = Message {
    message_id: "ab-acoustics-purpose",
};
const FLOOR: Message = Message {
    message_id: "ab-acoustics-floor",
};
const WALL: Message = Message {
    message_id: "ab-acoustics-wall",
};
const CEILING: Message = Message {
    message_id: "ab-acoustics-ceiling",
};
const OPENINGS: Message = Message {
    message_id: "ab-acoustics-openings",
};
const PEOPLE: Message = Message {
    message_id: "ab-acoustics-people",
};
const PANELS: Message = Message {
    message_id: "ab-acoustics-panels",
};
const FINISHES: Message = Message {
    message_id: "ab-acoustics-finishes",
};
const VOLUME: Message = Message {
    message_id: "ab-acoustics-volume",
};
const TIME: Message = Message {
    message_id: "ab-acoustics-time",
};
const TIME_FREE: Message = Message {
    message_id: "ab-acoustics-time-free",
};
const ABSORPTION: Message = Message {
    message_id: "ab-acoustics-absorption",
};
const GOOD: Message = Message {
    message_id: "ab-acoustics-good",
};
const DULL: Message = Message {
    message_id: "ab-acoustics-dull",
};
const MISSING: Message = Message {
    message_id: "ab-acoustics-missing",
};
const FILL: Message = Message {
    message_id: "ab-acoustics-fill",
};
const BY_OCTAVE: Message = Message {
    message_id: "ab-acoustics-octaves",
};
const OCTAVE: Message = Message {
    message_id: "ab-acoustics-octave",
};
const SECONDS: Message = Message {
    message_id: "ab-acoustics-seconds",
};
const LIMITS: Message = Message {
    message_id: "ab-acoustics-limits",
};

const fn cover_message(cover: Cover) -> Message {
    match cover {
        Cover::Plaster => Message {
            message_id: "ab-acoustics-cover-plaster",
        },
        Cover::Concrete => Message {
            message_id: "ab-acoustics-cover-concrete",
        },
        Cover::Brick => Message {
            message_id: "ab-acoustics-cover-brick",
        },
        Cover::Tile => Message {
            message_id: "ab-acoustics-cover-tile",
        },
        Cover::Parquet => Message {
            message_id: "ab-acoustics-cover-parquet",
        },
        Cover::Vinyl => Message {
            message_id: "ab-acoustics-cover-vinyl",
        },
        Cover::Carpet => Message {
            message_id: "ab-acoustics-cover-carpet",
        },
        Cover::ThickCarpet => Message {
            message_id: "ab-acoustics-cover-thick-carpet",
        },
        Cover::Gypsum => Message {
            message_id: "ab-acoustics-cover-gypsum",
        },
        Cover::WoodPanel => Message {
            message_id: "ab-acoustics-cover-wood-panel",
        },
        Cover::Glass => Message {
            message_id: "ab-acoustics-cover-glass",
        },
        Cover::MineralCeiling => Message {
            message_id: "ab-acoustics-cover-mineral-ceiling",
        },
        Cover::Perforated => Message {
            message_id: "ab-acoustics-cover-perforated",
        },
        Cover::Panel => Message {
            message_id: "ab-acoustics-cover-panel",
        },
        Cover::Curtain => Message {
            message_id: "ab-acoustics-cover-curtain",
        },
    }
}

const fn purpose_message(purpose: Purpose) -> Message {
    match purpose {
        Purpose::Free => Message {
            message_id: "ab-acoustics-for-free",
        },
        Purpose::Music => Message {
            message_id: "ab-acoustics-for-music",
        },
        Purpose::Speech => Message {
            message_id: "ab-acoustics-for-speech",
        },
        Purpose::Teaching => Message {
            message_id: "ab-acoustics-for-teaching",
        },
        Purpose::Inclusive => Message {
            message_id: "ab-acoustics-for-inclusive",
        },
        Purpose::Sport => Message {
            message_id: "ab-acoustics-for-sport",
        },
        Purpose::Passing => Message {
            message_id: "ab-acoustics-for-passing",
        },
        Purpose::Staying => Message {
            message_id: "ab-acoustics-for-staying",
        },
        Purpose::Working => Message {
            message_id: "ab-acoustics-for-working",
        },
        Purpose::Loud => Message {
            message_id: "ab-acoustics-for-loud",
        },
    }
}

#[derive(Default)]
struct Window {
    open: bool,
    read: Option<Snapshot>,
    rooms: Vec<Room>,
    chosen: Option<ObjectId>,
    selected: Option<ObjectId>,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window::default());
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| {
        w.open = !w.open;
        w.read = None;
        w.selected = None;
        w.rooms.clear();
    });
}

impl Window {
    /// Reads the rooms again after a change; what was tried in the window stays.
    fn read(&mut self, snapshot: &Snapshot) {
        if self.read.as_ref().is_some_and(|s| s.ptr_eq(snapshot)) {
            return;
        }
        let before = std::mem::replace(&mut self.rooms, acoustics::rooms(snapshot));
        for room in &mut self.rooms {
            if let Some(old) = before.iter().find(|r| r.id == room.id) {
                room.purpose = old.purpose;
                room.people = old.people;
                room.panels = old.panels;
                let read = room.read;
                for ((cover, was), read) in room.covers.iter_mut().zip(old.covers).zip(read) {
                    if !read {
                        *cover = was;
                    }
                }
            }
        }
        self.read = Some(snapshot.clone());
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
        w.read(&snapshot);
        // A room selected in the drawing is the one looked at.
        let selected = (cx.view.as_ref()).and_then(|v| v.selection().first().copied());
        if selected != w.selected {
            w.selected = selected;
            if w.rooms.iter().any(|r| Some(r.id) == selected) {
                w.chosen = selected;
            }
        }
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let mut made = Vec::new();
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-acoustics"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 16.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                tall(ui, |ui| made = body(ui, w, &say));
            });
        w.open = stays;
        cx.actions.extend(made);
    });
}

fn body(ui: &mut Ui, w: &mut Window, say: &Say<'_>) -> Vec<Action> {
    if !w.rooms.iter().any(|r| Some(r.id) == w.chosen) {
        // The first with something wanted, else the first.
        let aimed = w.rooms.iter().find(|r| r.purpose != Purpose::Free);
        w.chosen = aimed.or(w.rooms.first()).map(|r| r.id);
    }
    let names: Vec<(ObjectId, String)> = w.rooms.iter().map(|r| (r.id, r.name.clone())).collect();
    let Some(room) = w.rooms.iter_mut().find(|r| Some(r.id) == w.chosen) else {
        kit::note(ui, &say.text(&NONE));
        return Vec::new();
    };
    let mut chosen = room.id;
    kit::field(ui, &say.text(&ROOM), |ui, label| {
        kit::combo("ab-acoustics-room")
            .selected_text(room.name.as_str())
            .show_ui(ui, |ui| {
                for (id, name) in &names {
                    ui.selectable_value(&mut chosen, *id, name);
                }
            })
            .response
            .labelled_by(label);
    });
    let words = [
        ("volume", say.number(room.volume, 1)),
        ("height", say.number(room.height, 2)),
    ];
    kit::note(ui, &say.with(&VOLUME, &words));
    kit::field(ui, &say.text(&PURPOSE), |ui, label| {
        kit::combo("ab-acoustics-purpose")
            .selected_text(say.text(&purpose_message(room.purpose)))
            .show_ui(ui, |ui| {
                for purpose in Purpose::ALL {
                    let text = say.text(&purpose_message(purpose));
                    ui.selectable_value(&mut room.purpose, purpose, text);
                }
            })
            .response
            .labelled_by(label);
    });
    for (k, message) in [&FLOOR, &WALL, &CEILING, &OPENINGS].into_iter().enumerate() {
        let (Some(area), Some(cover)) = (room.areas.get(k), room.covers.get_mut(k)) else {
            continue;
        };
        let title = say.with(message, &[("area", say.number(*area, 1))]);
        kit::field(ui, &title, |ui, label| {
            kit::combo(("ab-acoustics-cover", k))
                .selected_text(say.text(&cover_message(*cover)))
                .show_ui(ui, |ui| {
                    for one in Cover::ALL {
                        ui.selectable_value(cover, one, say.text(&cover_message(one)));
                    }
                })
                .response
                .labelled_by(label);
        });
    }
    length(ui, &say.text(&PEOPLE), &mut room.people, (0.0, 5000.0), 1.0);
    length(ui, &say.text(&PANELS), &mut room.panels, (0.0, 5000.0), 1.0);
    results(ui, room, say);
    let mut made = Vec::new();
    if ui.button(say.text(&FINISHES)).clicked() {
        made = finishes(room, say);
    }
    kit::note(ui, &say.text(&LIMITS));
    w.chosen = Some(chosen);
    made
}

/// Writes the chosen coverings to the finishes of the room.
fn finishes(room: &Room, say: &Say<'_>) -> Vec<Action> {
    ["floor_finish", "wall_finish", "ceiling_finish"]
        .into_iter()
        .zip(room.covers)
        .map(|(field, cover)| {
            Action::Intent(
                Intent::new(PROPERTY_SET)
                    .with("objects", vec![room.id.to_string()])
                    .with("field", field)
                    .with("value", say.text(&cover_message(cover))),
            )
        })
        .collect()
}

fn results(ui: &mut Ui, room: &mut Room, say: &Say<'_>) {
    let sound = room.sound();
    let bad = arc_ui::theme::tokens(ui).colors.error;
    let time = say.number(sound.middle, 2);
    let line = match sound.wanted {
        Wanted::Nothing => say.with(&TIME_FREE, &[("value", time)]),
        Wanted::Time(t) => {
            let wanted = say.number(t, 2);
            say.with(&TIME, &[("value", time), ("wanted", wanted)])
        }
        Wanted::Absorption(least) => {
            ui.label(say.with(&TIME_FREE, &[("value", time)]));
            let words = [
                ("value", say.number(sound.absorption, 1)),
                ("wanted", say.number(least * room.volume, 1)),
            ];
            say.with(&ABSORPTION, &words)
        }
    };
    if sound.good {
        ui.label(line);
        if sound.wanted != Wanted::Nothing {
            kit::note(ui, &say.text(&GOOD));
        }
    } else {
        ui.colored_label(bad, line);
        if sound.missing > 0.5 {
            let area = say.number(sound.missing, 0);
            ui.label(say.with(&MISSING, &[("area", area)]));
            if ui.button(say.text(&FILL)).clicked() {
                room.panels += sound.missing.ceil();
            }
        } else {
            ui.label(say.text(&DULL));
        }
    }
    kit::fold(
        ui,
        "acoustics-octaves",
        &say.text(&BY_OCTAVE),
        false,
        |ui| {
            for (hertz, time) in OCTAVES.into_iter().zip(sound.times) {
                let label = say.with(&OCTAVE, &[("hertz", hertz.to_string())]);
                let time = say.with(&SECONDS, &[("value", say.number(time, 2))]);
                ui.label(format!("{label}: {time}"));
            }
        },
    );
}
