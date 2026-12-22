//! The legend of a plan's room colour scheme, floating over the viewport.

use arc_app::shell::PanelContext;
use arc_ui::egui::{self, Align2, Color32, Id, Sense, Ui, vec2};
use archbuilder_model::color_scheme;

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
    egui::Area::new(Id::unique("ab-color-legend"))
        .pivot(Align2::RIGHT_BOTTOM)
        .fixed_pos(area.right_bottom() - vec2(12.0, 12.0))
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                for entry in entries {
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                        let c = entry.color;
                        let color = egui::Rgba::from_rgb(c.r, c.g, c.b);
                        ui.painter().rect_filled(rect, 2.0, Color32::from(color));
                        ui.label(format!("{} ({})", entry.value, entry.rooms.len()));
                    });
                }
            });
        });
}
