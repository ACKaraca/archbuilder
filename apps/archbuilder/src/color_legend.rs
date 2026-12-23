//! The legend of a plan's room colour scheme, floating over the viewport.

use arc_app::shell::PanelContext;
use arc_ui::egui::{self, Align2, Color32, Id, Sense, Ui};
use archbuilder_model::color_scheme;

use crate::properties::kit;

/// Draws the legend of the plan the tab shows, when it has a colour scheme with rooms in it.
pub fn show(ui: &mut Ui, cx: &mut PanelContext<'_>) {
    let Some(entries) = cx.tab.and_then(|tab| {
        let snapshot = cx.app.tab(tab).ok()?.document().snapshot();
        let id = crate::plan_state::current_in(tab, &snapshot)?;
        let by = color_scheme::of_view(&snapshot, id)?;
        let view = archbuilder_model::spatial::get(&snapshot, id)?;
        let (storey, _, _) = archbuilder_model::view::levels_of(&snapshot, &view)?;
        Some(color_scheme::legend(&snapshot, storey, by))
    }) else {
        return;
    };
    if entries.is_empty() {
        return;
    }
    let area = ui.max_rect();
    let m = arc_ui::theme::tokens(ui).metrics;
    egui::Area::new(Id::unique("ab-color-legend"))
        .pivot(Align2::RIGHT_BOTTOM)
        .fixed_pos(area.right_bottom() - egui::Vec2::splat(m.margin))
        .show(ui.ctx(), |ui| {
            let frame = egui::Frame::popup(ui.style()).inner_margin(m.margin);
            frame.show(ui, |ui| {
                let grid = egui::Grid::new("ab-color-legend-rows").min_col_width(0.0);
                grid.spacing(egui::vec2(m.padding_x, m.spacing))
                    .show(ui, |ui| {
                        for entry in entries {
                            let size = egui::Vec2::splat(m.icon * 0.75);
                            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                            let c = entry.color;
                            let color = egui::Rgba::from_rgb(c.r, c.g, c.b);
                            ui.painter()
                                .rect_filled(rect, m.radius_small, Color32::from(color));
                            ui.label(&entry.value);
                            // The counts stand under each other at the end.
                            let end = egui::Layout::right_to_left(egui::Align::Center);
                            ui.with_layout(end, |ui| {
                                kit::muted(ui, entry.rooms.len().to_string());
                            });
                            ui.end_row();
                        }
                    });
            });
        });
}
