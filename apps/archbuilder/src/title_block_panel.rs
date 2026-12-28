//! The window of the title block types: a list, and the name, the place, the rows and the logo of
//! the chosen one. **Save** sends `archbuilder.title_block.save`.

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::title_block::{
    SHEET_SET_TITLE_BLOCK, TITLE_BLOCK_DELETE, TITLE_BLOCK_SAVE,
};
use archbuilder_io::title_block::TITLE_BLOCK_SET_LOGO;
use archbuilder_model::title_block::{self, Place, TitleBlock, WORDS};

use crate::properties::kit;

struct Message {
    message_id: &'static str,
}

/// The title of the window, and of the menu that opens it.
pub const TITLE: &str = Message {
    message_id: "ab-title-block-title",
}
.message_id;
const NEW: Message = Message {
    message_id: "ab-title-block-new",
};
const NONE: Message = Message {
    message_id: "ab-title-block-none",
};
const NAME: Message = Message {
    message_id: "ab-title-block-name",
};
const PLACE: Message = Message {
    message_id: "ab-title-block-place",
};
const ROWS: Message = Message {
    message_id: "ab-title-block-rows",
};
const ROWS_HINT: Message = Message {
    message_id: "ab-title-block-rows-hint",
};
const LOGO: Message = Message {
    message_id: "ab-title-block-logo",
};
const LOGO_REMOVE: Message = Message {
    message_id: "ab-title-block-logo-remove",
};
const SAVE: Message = Message {
    message_id: "ab-title-block-save",
};
const USE_ON_ALL: Message = Message {
    message_id: "ab-title-block-use-on-all",
};
const DELETE: Message = Message {
    message_id: "ab-title-block-delete",
};
const PLACES: [(Place, Message); 3] = [
    (
        Place::Corner,
        Message {
            message_id: "ab-title-block-place-corner",
        },
    ),
    (
        Place::Side,
        Message {
            message_id: "ab-title-block-place-side",
        },
    ),
    (
        Place::Bottom,
        Message {
            message_id: "ab-title-block-place-bottom",
        },
    ),
];

/// The open window: the chosen type with its settings as the document has them and as edited.
#[derive(Default)]
pub struct Editor {
    chosen: Option<(ObjectId, TitleBlock)>,
    draft: TitleBlock,
    /// The name of a type that was asked for and is chosen once it exists.
    wanted: Option<String>,
}

/// `word` with the first number that makes a name not in use.
fn new_name(snapshot: &Snapshot, word: &str) -> String {
    (1..)
        .map(|n| format!("{word} {n}"))
        .find(|n| archbuilder_commands::title_block::find(snapshot, n).is_err())
        .unwrap_or_default()
}

impl Editor {
    /// Takes the type `id` from the document; what is being edited stays when only it changed.
    fn follow(&mut self, all: &[(ObjectId, TitleBlock)], id: Option<ObjectId>) {
        let found = all.iter().find(|(o, _)| Some(*o) == id).or(all.last());
        if self.chosen.as_ref() != found {
            self.draft = found.map(|(_, b)| b.clone()).unwrap_or_default();
            self.chosen = found.cloned();
        }
    }

    /// Draws the window; whether it stays open.
    pub fn show(&mut self, ui: &Ui, cx: &mut PanelContext<'_>, snapshot: &Snapshot) -> bool {
        let all: Vec<_> = title_block::all(snapshot)
            .iter()
            .map(|o| (o.id, TitleBlock::from_values(&o.values)))
            .collect();
        let localize = cx.localize;
        let say = |m: &Message| {
            localize
                .message(m.message_id, &[])
                .unwrap_or_else(|| m.message_id.to_owned())
        };
        let mut open = true;
        let mut send = None;
        let made = self
            .wanted
            .as_ref()
            .and_then(|name| all.iter().find(|(_, b)| b.name == *name))
            .map(|(id, _)| *id);
        if made.is_some() {
            self.wanted = None;
        }
        self.follow(&all, made.or(self.chosen.as_ref().map(|(id, _)| *id)));
        egui::Window::new(say(&Message { message_id: TITLE }))
            .id(egui::Id::unique("ab-title-blocks"))
            .open(&mut open)
            .collapsible(false)
            .default_width(360.0)
            .default_pos(ui.max_rect().right_top() + Vec2::splat(24.0))
            .show(ui.ctx(), |ui| {
                if all.is_empty() {
                    kit::muted(ui, say(&NONE));
                }
                for (id, block) in &all {
                    let row = kit::Row {
                        label: &block.name,
                        icon: Some("sheet"),
                        selected: self.chosen.as_ref().is_some_and(|(c, _)| c == id),
                        ..kit::Row::default()
                    };
                    if kit::row(ui, &row, |_| {}).clicked() {
                        self.follow(&all, Some(*id));
                    }
                }
                if kit::action(ui, "plus", &say(&NEW), true).clicked() {
                    let name = new_name(snapshot, &say(&Message { message_id: TITLE }));
                    send = Some(Intent::new(TITLE_BLOCK_SAVE).with("name", name.clone()));
                    self.wanted = Some(name);
                }
                let Some((id, saved)) = self.chosen.clone() else {
                    return;
                };
                ui.separator();
                send = self.form(ui, &say, (id, &saved)).or(send.take());
            });
        cx.actions.extend(send.map(Action::Intent));
        open
    }

    fn form(
        &mut self,
        ui: &mut Ui,
        say: &dyn Fn(&Message) -> String,
        (id, saved): (ObjectId, &TitleBlock),
    ) -> Option<Intent> {
        let draft = &mut self.draft;
        let mut send = None;
        kit::field(ui, &say(&NAME), |ui, label| {
            ui.add(kit::edit(&mut draft.name)).labelled_by(label);
        });
        let place_name = |place: Place| {
            PLACES
                .iter()
                .find(|(p, _)| *p == place)
                .map_or_else(String::new, |(_, m)| say(m))
        };
        kit::field(ui, &say(&PLACE), |ui, label| {
            kit::combo("ab-title-block-place")
                .selected_text(place_name(draft.place))
                .show_ui(ui, |ui| {
                    for (place, m) in &PLACES {
                        ui.selectable_value(&mut draft.place, *place, say(m));
                    }
                })
                .response
                .labelled_by(label);
        });
        let label = ui.label(say(&ROWS)).id;
        ui.add(
            egui::TextEdit::multiline(&mut draft.rows)
                .desired_rows(5)
                .desired_width(f32::INFINITY)
                .char_limit(usize::try_from(title_block::MAX_ROWS_BYTES / 4).unwrap_or(usize::MAX)),
        )
        .labelled_by(label);
        kit::muted(ui, say(&ROWS_HINT));
        // A word goes to the end of the rows.
        ui.horizontal_wrapped(|ui| {
            for word in WORDS {
                let word = format!("{{{word}}}");
                if ui.small_button(&word).clicked() {
                    draft.rows.push_str(&word);
                }
            }
        });
        ui.horizontal(|ui| {
            if ui.button(say(&LOGO)).clicked() {
                send = Some(Intent::new(TITLE_BLOCK_SET_LOGO).with("title_block", id.to_string()));
            }
            if saved.logo && ui.button(say(&LOGO_REMOVE)).clicked() {
                send = Some(
                    Intent::new(TITLE_BLOCK_SAVE)
                        .with("title_block", id.to_string())
                        .with("name", saved.name.clone())
                        .with("without_logo", true),
                );
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            let ready = draft != saved && !draft.name.trim().is_empty();
            if kit::primary(ui, &say(&SAVE), ready).clicked() {
                send = Some(
                    Intent::new(TITLE_BLOCK_SAVE)
                        .with("title_block", id.to_string())
                        .with("name", draft.name.clone())
                        .with("place", draft.place.name())
                        .with("rows", draft.rows.clone()),
                );
            }
            if ui.button(say(&USE_ON_ALL)).clicked() {
                send = Some(Intent::new(SHEET_SET_TITLE_BLOCK).with("title_block", id.to_string()));
            }
            if kit::danger(ui, &say(&DELETE)).clicked() {
                send = Some(Intent::new(TITLE_BLOCK_DELETE).with("title_block", id.to_string()));
            }
        });
        send
    }
}
