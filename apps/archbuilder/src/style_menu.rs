//! The button of the open 3D view that says how it is displayed and changes it: a menu with the
//! visual styles, over the lower left corner of the viewport.

use arc_app::shell::{Action, PanelContext};
use arc_ui::Intent;
use arc_ui::egui::{self, Align2, Id, Ui};
use archbuilder_model::model_view::VisualStyle;

use crate::properties::kit;

struct Message {
    message_id: &'static str,
}

const HINT: Message = Message {
    message_id: "ab-style-menu-hint",
};

/// The name and the icon of a style, as its button in the View tab has them.
fn face(style: VisualStyle) -> (Message, &'static str) {
    match style {
        VisualStyle::Wireframe => (
            Message {
                message_id: "ab-tool-style-wireframe",
            },
            "style-wireframe",
        ),
        VisualStyle::HiddenLine => (
            Message {
                message_id: "ab-tool-style-hidden-line",
            },
            "style-hidden-line",
        ),
        VisualStyle::Shaded => (
            Message {
                message_id: "ab-tool-style-shaded",
            },
            "style-shaded",
        ),
        VisualStyle::ShadedEdges => (
            Message {
                message_id: "ab-tool-style-shaded-with-edges",
            },
            "style-shaded-edges",
        ),
        VisualStyle::ConsistentColors => (
            Message {
                message_id: "ab-tool-style-consistent-colors",
            },
            "style-consistent",
        ),
    }
}

/// Draws the button while the tab shows a 3D view: plans, sections and elevations are drawings
/// without a visual style.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    let Some(current) = cx.tab.and_then(|_| crate::interaction::shown_style()) else {
        return;
    };
    let localize = cx.localize;
    let say = |m: &Message| {
        localize
            .message(m.message_id, &[])
            .unwrap_or_else(|| m.message_id.to_owned())
    };
    let m = arc_ui::theme::tokens(ui).metrics;
    let mut chosen = None;
    egui::Area::new(Id::unique("ab-style-menu"))
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(ui.max_rect().left_bottom() + egui::vec2(m.margin, -m.margin))
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style())
                .inner_margin(0.0)
                .show(ui, |ui| {
                    let (name, icon) = face(current);
                    let button = kit::action(ui, icon, &say(&name), true).on_hover_text(say(&HINT));
                    egui::Popup::menu(&button).show(|ui| {
                        for style in VisualStyle::ALL {
                            let (name, icon) = face(style);
                            let row = kit::Row {
                                label: &say(&name),
                                icon: Some(icon),
                                selected: style == current,
                                ..kit::Row::default()
                            };
                            if kit::row(ui, &row, |_| {}).clicked() {
                                chosen = Some(style);
                                ui.close();
                            }
                        }
                    });
                });
        });
    if let Some(style) = chosen.filter(|s| *s != current) {
        cx.actions.push(Action::Start(
            Intent::new(crate::shortcuts::ui::VIEW_STYLE).with("style", style.name()),
        ));
    }
}
