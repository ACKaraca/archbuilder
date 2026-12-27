//! The window that sets how the open 3D view is displayed: visual style, edges, smooth lines, the
//! transparency of faces and silhouettes. The view shows each change at once; only `OK` writes
//! them, in one undo step, and closing the window any other way brings back what was there.

use std::cell::RefCell;

use arc_app::application::TabId;
use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_model::model_view::VisualStyle;
use archbuilder_model::view_look::Look;

use crate::properties::kit;

/// The line weights offered for silhouettes, in millimeters.
const WEIGHTS: [f64; 8] = [0.25, 0.35, 0.5, 0.7, 1.0, 1.4, 2.0, 3.0];
/// The weight silhouettes get when they are switched on.
const WEIGHT: f64 = 0.7;

struct Message {
    message_id: &'static str,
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
    Intent::new(crate::shortcuts::ui::VIEW_DISPLAY)
        .with("style", style.name())
        .with("edges", look.edges)
        .with("smooth", look.smooth)
        .with("transparency", look.transparency)
        .with("silhouettes", look.silhouettes.unwrap_or(0.0))
}

/// Draws the window while it is open. `shown` is the 3D view of the viewport: another view, or a
/// drawing, closes the window.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>, shown: Option<&Shown>) {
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
                ui.add_enabled_ui(!draft.before.locked, |ui| {
                    options(ui, draft, &say, separator);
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

fn options(ui: &mut Ui, draft: &mut Draft, say: &dyn Fn(&Message) -> String, separator: char) {
    kit::field(ui, &say(&STYLE), |ui, label| {
        let name = |style| {
            let (id, _) = crate::style_menu::face(style);
            say(&Message { message_id: id })
        };
        kit::combo("ab-display-style")
            .selected_text(name(draft.style))
            .show_ui(ui, |ui| {
                for style in VisualStyle::ALL {
                    ui.selectable_value(&mut draft.style, style, name(style));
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
        _ => Ok(()),
    };
    let mut on = match draft.style {
        VisualStyle::Shaded => false,
        VisualStyle::ConsistentColors => draft.look.edges,
        _ => true,
    };
    let check = |ui: &mut Ui, on: &mut bool, text: &Message, why: Result<(), &Message>| {
        let made = ui.add_enabled(why.is_ok(), egui::Checkbox::new(on, say(text)));
        match why {
            Ok(()) => made.changed(),
            Err(why) => {
                made.on_disabled_hover_text(say(why));
                false
            }
        }
    };
    if check(ui, &mut on, &EDGES, edges) {
        match draft.style {
            VisualStyle::Shaded | VisualStyle::ShadedEdges if on => {
                draft.style = VisualStyle::ShadedEdges;
            }
            VisualStyle::Shaded | VisualStyle::ShadedEdges => draft.style = VisualStyle::Shaded,
            _ => draft.look.edges = on,
        }
    }
    check(ui, &mut draft.look.smooth, &SMOOTH, Ok(()));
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
    if check(ui, &mut on, &SILHOUETTES, contours) {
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
