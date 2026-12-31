//! How the open section or elevation is presented: its shadows, its far lines and the heavy line
//! around the building ([`archbuilder_model::view_look::Drawn`]), in the visibility panel.

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};
use arc_ui::egui::{self, Ui};
use arc_ui::{Intent, Localize};
use archbuilder_commands::graphics::SET_PRESENTATION;
use archbuilder_model::graphics;
use archbuilder_model::view_look::{self, Drawn, SILHOUETTE_RANGE};

use crate::display_dialog::Message;
use crate::graphics_panel::say;
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-presentation",
};
const OUTLINE: Message = Message {
    message_id: "ab-presentation-outline",
};
const SHADOWS: Message = Message {
    message_id: "ab-presentation-shadows",
};
const STRENGTH: Message = Message {
    message_id: "ab-presentation-strength",
};
const SUN: Message = Message {
    message_id: "ab-presentation-sun",
};
const SUN_HINT: Message = Message {
    message_id: "ab-presentation-sun-hint",
};
const NIGHT: Message = Message {
    message_id: "ab-presentation-night",
};
const FADE: Message = Message {
    message_id: "ab-presentation-fade",
};
const FADE_START: Message = Message {
    message_id: "ab-presentation-fade-start",
};
const FADE_END: Message = Message {
    message_id: "ab-presentation-fade-end",
};
const FADE_STRENGTH: Message = Message {
    message_id: "ab-presentation-fade-strength",
};
const LOCKED: Message = Message {
    message_id: "ab-presentation-locked",
};

/// The outline a drawing gets first, in millimeters.
const WEIGHT: f64 = 0.7;

/// What the panel remembers of the drawing while its values change.
#[derive(Debug, Default)]
pub struct PresentationPanel {
    /// The view, what it stored when the values were read, what was last sent and what is shown.
    draft: Option<(ObjectId, Drawn, Drawn, Drawn)>,
}

/// The command that presents `view` as `look`.
pub(crate) fn intent(view: ObjectId, look: &Drawn) -> Intent {
    let fade = look.fade.unwrap_or_default();
    let set = Intent::new(SET_PRESENTATION)
        .with("view", view.to_string())
        .with("outline", look.outline.unwrap_or(0.0))
        .with("shadows", look.shadows)
        .with("shadow_strength", look.strength)
        .with("fade", look.fade.map_or(0, |f| f.strength))
        .with("fade_start", fade.start)
        .with("fade_end", fade.end)
        .with("sun", look.sun.is_some());
    let Some(sun) = look.sun else {
        return set;
    };
    let ((year, month, day), (hour, minute)) = (sun.date, sun.time);
    set.with("latitude", sun.latitude)
        .with("longitude", sun.longitude)
        .with("date", format!("{year:04}-{month:02}-{day:02}"))
        .with("time", format!("{hour:02}:{minute:02}"))
        .with("utc_offset", sun.utc_offset)
}

impl PresentationPanel {
    /// Draws the section of the view.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        localize: &dyn Localize,
        (snapshot, view): (&Snapshot, &Object),
        separator: char,
        actions: &mut Vec<Intent>,
    ) {
        let Some(stored) = view_look::drawn(snapshot, view) else {
            return;
        };
        let (_, _, sent, look) = match &mut self.draft {
            Some(d) if d.0 == view.id && d.1 == stored => d,
            draft => draft.insert((view.id, stored, stored, stored)),
        };
        let text = |m: &Message| say(localize, m.message_id);
        kit::section(ui, "graphics-presentation", &text(&TITLE), |ui| {
            // A template that sets the display sets this too.
            let locked = graphics::controls(snapshot, view, "style");
            if locked {
                kit::note(ui, &text(&LOCKED));
            }
            ui.add_enabled_ui(!locked, |ui| {
                options(ui, look, &text, separator);
            });
        });
        // A value that is still dragged is not one step of the history for each place it passes.
        if look != sent && !ui.input(|i| i.pointer.any_down()) {
            actions.push(intent(view.id, look));
            *sent = *look;
        }
    }
}

/// The choices of a drawing.
fn options(ui: &mut Ui, look: &mut Drawn, text: &dyn Fn(&Message) -> String, separator: char) {
    let percent = |ui: &mut Ui, value: &mut u8, from: u8, name: &Message| {
        kit::field(ui, &text(name), |ui, label| {
            ui.add(egui::Slider::new(value, from..=100))
                .labelled_by(label)
                .changed()
        })
    };
    let mut on = look.outline.is_some();
    if ui.checkbox(&mut on, text(&OUTLINE)).changed() {
        look.outline = on.then_some(WEIGHT);
    }
    if let Some(weight) = &mut look.outline {
        ui.add(
            egui::Slider::new(weight, SILHOUETTE_RANGE.0..=SILHOUETTE_RANGE.1)
                .step_by(0.05)
                .suffix(" mm")
                .custom_formatter(move |v, _| {
                    format!("{v:.2}").replace('.', &separator.to_string())
                })
                .custom_parser(|t| t.trim().replace(',', ".").parse().ok()),
        );
    }
    ui.checkbox(&mut look.shadows, text(&SHADOWS));
    if look.shadows {
        percent(ui, &mut look.strength, 1, &STRENGTH);
        let mut on = look.sun.is_some();
        if ui
            .checkbox(&mut on, text(&SUN))
            .on_hover_text(text(&SUN_HINT))
            .changed()
        {
            look.sun = on.then(|| view_look::Look::default().sun);
        }
        if let Some(sun) = &mut look.sun {
            crate::display_dialog::sun_options(ui, sun, text, separator);
            if sun.position().altitude <= 0.0 {
                kit::note(ui, &text(&NIGHT));
            }
        }
    }
    let mut on = look.fade.is_some();
    if ui.checkbox(&mut on, text(&FADE)).changed() {
        look.fade = on.then(view_look::Fade::default);
    }
    if let Some(fade) = &mut look.fade {
        if percent(ui, &mut fade.start, 0, &FADE_START) {
            fade.end = fade.end.max(fade.start);
        }
        if percent(ui, &mut fade.end, 0, &FADE_END) {
            fade.start = fade.start.min(fade.end);
        }
        percent(ui, &mut fade.strength, 1, &FADE_STRENGTH);
    }
}
