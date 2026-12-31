//! The names and icons of the visual styles, and the floating windows that are drawn with the
//! viewport.

use arc_app::shell::PanelContext;
use arc_ui::egui::Ui;
use archbuilder_model::model_view::VisualStyle;

struct Message {
    message_id: &'static str,
}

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
    crate::material_browser::show(ui, cx);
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
    crate::in_place_window::show(ui, cx);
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

/// The windows that go with the open 3D view: its display options, film, results and analyses.
/// The button of its visual style is in [`crate::view_bar`].
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    crate::properties::kit::write_numbers(ui.ctx(), cx.language);
    let shown = crate::interaction::shown_3d().filter(|s| cx.tab == Some(s.tab));
    crate::display_dialog::show(ui, cx, shown.as_ref());
    crate::film_window::show(ui, cx, shown.as_ref());
    crate::results_window::show(ui, cx, shown.as_ref());
    windows(ui, cx);
}
