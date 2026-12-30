//! The button of the open 3D view that says how it is displayed and changes it: a menu with the
//! visual styles and the window with all options ([`crate::display_dialog`]), over the lower left corner of the viewport.

use arc_app::shell::{Action, PanelContext};
use arc_ui::Intent;
use arc_ui::egui::{self, Align2, Id, Ui};
use archbuilder_model::model_view::VisualStyle;

use crate::properties::kit;

struct Message {
    message_id: &'static str,
}

const ALL_OPTIONS: Message = Message {
    message_id: "ab-style-menu-all",
};
const HINT: Message = Message {
    message_id: "ab-style-menu-hint",
};

/// The message of the name and the icon of a style, as its button in the View tab has them.
pub(crate) fn face(style: VisualStyle) -> (&'static str, &'static str) {
    let (name, icon) = match style {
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
        VisualStyle::Realistic => (
            Message {
                message_id: "ab-tool-style-realistic",
            },
            "style-realistic",
        ),
    };
    (name.message_id, icon)
}

/// The floating windows of the analyses, each drawn while it is open.
fn windows(ui: &Ui, cx: &mut PanelContext<'_>) {
    crate::find_window::show(ui, cx);
    crate::performance_window::show(ui, cx);
    crate::comfort_window::show(ui, cx);
    crate::maintenance_window::show(ui, cx);
    crate::compare_window::show(ui, cx);
    crate::scan_window::show(ui, cx);
    crate::electric_window::show(ui, cx);
    crate::pressure_window::show(ui, cx);
    crate::rebar_window::show(ui, cx);
    crate::egress_window::show(ui, cx);
    crate::publish_window::show(ui, cx);
    crate::macro_window::show(ui, cx);
    crate::library_window::show(ui, cx);
    crate::targets_window::show(ui, cx);
    crate::permit_window::show(ui, cx);
    crate::numbering_window::show(ui, cx);
    crate::tiling_window::show(ui, cx);
    crate::hardware_window::show(ui, cx);
    crate::heating_window::show(ui, cx);
    crate::match_window::show(ui, cx);
    crate::vehicle_window::show(ui, cx);
    crate::traffic_window::show(ui, cx);
    crate::acoustics_window::show(ui, cx);
    crate::landscape_window::show(ui, cx);
    crate::site_window::show(ui, cx);
    crate::lightning_window::show(ui, cx);
    crate::masonry_window::show(ui, cx);
    crate::frame_window::show(ui, cx);
    crate::envelope_window::show(ui, cx);
    crate::solar_window::show(ui, cx);
    crate::free_window::show(ui, cx);
    crate::lateral_window::show(ui, cx);
    crate::drainage_window::show(ui, cx);
    crate::fire_water_window::show(ui, cx);
    crate::gas_window::show(ui, cx);
    crate::seating_window::show(ui, cx);
    crate::lettering_window::show(ui, cx);
    crate::hearth_window::show(ui, cx);
    crate::escape_window::show(ui, cx);
    crate::radiator_window::show(ui, cx);
    crate::ventilation_window::show(ui, cx);
    crate::switch_window::show(ui, cx);
    crate::ifc_choice_window::show(ui, cx);
    crate::arcade_window::show(ui, cx);
    crate::type_panel::show_window(ui, cx);
    crate::cabinet_window::show(ui, cx);
    crate::furnish_window::show(ui, cx);
    crate::bridges_window::show(ui, cx);
    crate::plant_room_window::show(ui, cx);
    crate::low_voltage_window::show(ui, cx);
    crate::cable_window::show(ui, cx);
    crate::precast_window::show(ui, cx);
    crate::stair_window::show(ui, cx);
    crate::survey_window::show(ui, cx);
    crate::kitchen_window::show(ui, cx);
    crate::bilingual_window::show(ui, cx);
    crate::typical_window::show(ui, cx);
    crate::range_window::show(ui, cx);
    crate::plane_window::show(ui, cx);
    crate::clash_window::show(ui, cx);
    crate::programme_window::show(ui, cx);
    crate::key_table_window::show(ui, cx);
    crate::detail_window::show(ui, cx);
    crate::keynote_window::show(ui, cx);
    crate::ifc_data_window::show(ui, cx);
    crate::price_window::show(ui, cx);
    crate::graph_window::show(ui, cx);
}

/// Draws the button while the tab shows a 3D view: plans, sections and elevations are drawings
/// without a visual style.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    crate::properties::kit::write_numbers(ui.ctx(), cx.language);
    let shown = crate::interaction::shown_3d().filter(|s| cx.tab == Some(s.tab));
    crate::display_dialog::show(ui, cx, shown.as_ref());
    crate::film_window::show(ui, cx, shown.as_ref());
    crate::results_window::show(ui, cx, shown.as_ref());
    windows(ui, cx);
    let Some(shown) = shown else {
        return;
    };
    let current = crate::display_dialog::preview(shown.tab, shown.view)
        .map_or(shown.style, |(style, _)| style);
    let localize = cx.localize;
    let say = |id: &str| localize.message(id, &[]).unwrap_or_else(|| id.to_owned());
    let m = arc_ui::theme::tokens(ui).metrics;
    let mut chosen = None;
    egui::Area::new(Id::unique("ab-style-menu"))
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(ui.max_rect().left_bottom() + egui::vec2(m.margin, -m.margin))
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style())
                .inner_margin(0.0)
                .show(ui, |ui| {
                    // The area keeps the width of the last name.
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    let (name, icon) = face(current);
                    let button = kit::action(ui, icon, &say(name), !shown.locked)
                        .on_hover_text(say(HINT.message_id));
                    egui::Popup::menu(&button).show(|ui| {
                        for style in VisualStyle::ALL {
                            let (name, icon) = face(style);
                            let row = kit::Row {
                                label: &say(name),
                                icon: Some(icon),
                                selected: style == current,
                                ..kit::Row::default()
                            };
                            if kit::row(ui, &row, |_| {}).clicked() {
                                chosen = Some(style);
                                ui.close();
                            }
                        }
                        ui.separator();
                        let row = kit::Row {
                            label: &say(ALL_OPTIONS.message_id),
                            ..kit::Row::default()
                        };
                        if kit::row(ui, &row, |_| {}).clicked() {
                            crate::display_dialog::open(shown);
                            ui.close();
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
