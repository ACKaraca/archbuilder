//! The viewport panel, whose tab names what it shows: the 3D view, or the plan view with
//! its scale and detail level, or the saved 3D view, section or elevation with its scale. The viewport itself is the shell's.

use arc_app::shell::{Action, Panel, PanelContext, ViewportPanel};
use arc_ui::Intent;
use arc_ui::egui::{self, Ui};

/// A message of the application.
struct Message {
    message_id: &'static str,
}

const HEADER_3D: Message = Message {
    message_id: "ab-viewport-3d",
};
const HEADER_MODEL: Message = Message {
    message_id: "ab-viewport-model",
};
const HEADER_PLAN: Message = Message {
    message_id: "ab-viewport-plan",
};
const DETAILS: [(&str, Message); 3] = [
    (
        "coarse",
        Message {
            message_id: "ab-detail-level-coarse",
        },
    ),
    (
        "medium",
        Message {
            message_id: "ab-detail-level-medium",
        },
    ),
    (
        "fine",
        Message {
            message_id: "ab-detail-level-fine",
        },
    ),
];
const HEADER_UPDATING: Message = Message {
    message_id: "ab-viewport-updating",
};

/// The viewport with the name of its view.
pub struct HeaderViewport {
    inner: ViewportPanel,
    title: Option<String>,
    /// The sheet shown in the drawing area.
    sheets: crate::sheet_panel::SheetsBranch,
}

impl HeaderViewport {
    /// A viewport whose clicks select through `select`.
    #[must_use]
    pub fn new(select: &str) -> Self {
        let mut inner = ViewportPanel::new();
        inner.commands.select = select.into();
        Self {
            inner,
            title: None,
            sheets: crate::sheet_panel::SheetsBranch::default(),
        }
    }
}

/// F4 and Shift+F4 over the view step through what the pointer can snap to.
fn next_snap(ui: &mut Ui, cx: &mut PanelContext<'_>) {
    // A function key types nothing: it works while the command line has the focus.
    if !ui.rect_contains_pointer(ui.available_rect_before_wrap()) {
        return;
    }
    // Shift first: a key asked for without modifiers also matches with Shift.
    let step = ui.input_mut(|i| {
        if i.consume_key(egui::Modifiers::SHIFT, egui::Key::F4) {
            -1
        } else {
            i32::from(i.consume_key(egui::Modifiers::NONE, egui::Key::F4))
        }
    });
    if step != 0 {
        cx.actions.push(Action::Start(
            Intent::new(crate::shortcuts::ui::NEXT_SNAP).with("step", step),
        ));
    }
}

/// Arrow keys over the view nudge the selection; without one they keep turning the view.
fn arrow_nudge(ui: &mut Ui, cx: &mut PanelContext<'_>) {
    if !crate::interaction::nudgeable()
        || !ui.rect_contains_pointer(ui.available_rect_before_wrap())
        || ui.ctx().text_edit_focused()
    {
        return;
    }
    let (x, y) = ui.input_mut(|i| {
        // With a modifier the keys stay the view's (Shift pans).
        if i.modifiers.any() {
            return (0, 0);
        }
        let mut count =
            |key| i32::try_from(i.count_and_consume_key(egui::Modifiers::NONE, key)).unwrap_or(0);
        (
            count(egui::Key::ArrowRight) - count(egui::Key::ArrowLeft),
            count(egui::Key::ArrowUp) - count(egui::Key::ArrowDown),
        )
    });
    if (x, y) != (0, 0) {
        cx.actions.push(Action::Start(
            Intent::new(crate::shortcuts::ui::NUDGE)
                .with("x", x)
                .with("y", y),
        ));
    }
}

impl Panel for HeaderViewport {
    fn flush(&self) -> bool {
        true
    }

    fn title(&self) -> Option<String> {
        self.title.clone()
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let open = cx.tab.and_then(|tab| {
            let snapshot = cx.app.tab(tab).ok()?.document().snapshot();
            Some((tab, snapshot))
        });
        let Some((tab, snapshot)) = open else {
            self.view(ui, cx);
            return;
        };
        // A view or sheet that was deleted gives way to its neighbor.
        if let Some(next) = crate::view_tabs::sync(tab, &snapshot) {
            crate::view_tabs::show_item(cx, tab, next);
        }
        crate::view_tabs::strip(ui, cx, tab, &snapshot);
        if let crate::view_tabs::Item::Sheet(sheet) = crate::view_tabs::list(tab).1 {
            // The sheet covers the viewport, which is not drawn beneath it.
            let name = crate::view_tabs::face(
                &snapshot,
                cx.localize,
                crate::view_tabs::Item::Sheet(sheet),
            )
            .0;
            self.retitle(ui, name);
            crate::style_menu::show(ui, cx);
            let area = ui.available_rect_before_wrap();
            ui.allocate_rect(area, egui::Sense::hover());
            self.sheets.in_area(ui, cx, &snapshot, sheet, area);
            return;
        }
        // The bar stands under the viewport; its height is that of the frame before.
        let id = ui.scope_id().with("ab-view-bar-height");
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        let height = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(row);
        let mut area = ui.available_rect_before_wrap();
        let mut bar = area;
        area.max.y = (area.max.y - height).max(area.min.y);
        bar.min.y = area.max.y;
        let mut view = ui.new_child(egui::UiBuilder::new().max_rect(area));
        view.set_clip_rect(area.intersect(ui.clip_rect()));
        self.view(&mut view, cx);
        let mut below = ui.new_child(egui::UiBuilder::new().max_rect(bar));
        crate::view_bar::show(&mut below, cx, tab, &snapshot);
        let used = below.min_rect().height().max(row);
        if (used - height).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(id, used));
            ui.ctx().request_repaint();
        }
        ui.allocate_rect(area.union(bar), egui::Sense::hover());
    }
}

impl HeaderViewport {
    fn retitle(&mut self, ui: &Ui, text: String) {
        if self.title.as_deref() != Some(text.as_str()) {
            // The tab was drawn before the panel: it says so in the next frame.
            self.title = Some(text);
            ui.ctx().request_repaint();
        }
    }

    /// The viewport of the view the tab shows.
    fn view(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        arrow_nudge(ui, cx);
        next_snap(ui, cx);
        let ground = arc_ui::theme::tokens(ui).colors.viewport;
        crate::annotation_view::set_ground(ground.to_array());
        crate::component_picker::show(ui, cx);
        crate::detail_picker::show(ui, cx);
        crate::color_legend::show(ui, cx);
        crate::versions::show(ui, cx);
        crate::interaction::set_pixels_per_point(ui.ctx().pixels_per_point());
        crate::style_menu::show(ui, cx);
        let text = cx.tab.and_then(|tab| {
            let snapshot = cx.app.tab(tab).ok()?.document().snapshot();
            let id = crate::plan_state::current_in(tab, &snapshot)?;
            let settings = archbuilder_model::view::settings_of(
                &snapshot,
                archbuilder_model::spatial::get(&snapshot, id)?.as_ref(),
            )?;
            let args = [
                ("name", arc_base::error::Value::Text(settings.name)),
                (
                    "scale",
                    arc_base::error::Value::Text(format!("{:.0}", settings.scale)),
                ),
                (
                    "detail",
                    arc_base::error::Value::Text(
                        DETAILS
                            .iter()
                            .find(|(name, _)| *name == settings.detail.name())
                            .and_then(|(_, m)| cx.localize.message(m.message_id, &[]))
                            .unwrap_or_else(|| settings.detail.name().to_owned()),
                    ),
                ),
            ];
            let title = cx.localize.message(HEADER_PLAN.message_id, &args)?;
            if crate::extract_view::is_regenerating(&snapshot, id) {
                let updating = cx.localize.message(HEADER_UPDATING.message_id, &[])?;
                Some(format!("{title} — {updating}"))
            } else {
                Some(title)
            }
        });
        // A saved 3D view, section or elevation is named with its scale.
        let text = text.or_else(|| {
            let tab = cx.tab?;
            let snapshot = cx.app.tab(tab).ok()?.document().snapshot();
            let id = crate::plan_state::model_in(tab, &snapshot)?;
            let settings = archbuilder_model::model_view::settings(&snapshot, id)?;
            let args = [
                ("name", arc_base::error::Value::Text(settings.name)),
                (
                    "scale",
                    arc_base::error::Value::Text(format!("{:.0}", settings.scale)),
                ),
            ];
            cx.localize.message(HEADER_MODEL.message_id, &args)
        });
        let text = text.unwrap_or_else(|| {
            cx.localize
                .message(HEADER_3D.message_id, &[])
                .unwrap_or_else(|| HEADER_3D.message_id.to_owned())
        });
        self.retitle(ui, text);
        // The viewport's pointer events carry none of these; the tab's controller reads them here.
        let size = ui.available_size();
        crate::interaction::note_window(
            f64::from(ui.ctx().pixels_per_point()),
            ui.input(|i| i.modifiers),
            [f64::from(size.x), f64::from(size.y)],
            ui.input(|i| i.focused),
            ui.input(|i| i.key_down(egui::Key::Space)),
            // The command line takes the key from the events; what arrived still holds it.
            ui.input(|i| {
                i.raw.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::Key {
                            key: egui::Key::Escape,
                            pressed: true,
                            ..
                        }
                    )
                })
            }),
        );
        self.inner.show(ui, cx);
        if let Some(after) = crate::interaction::repaint_after() {
            ui.ctx().request_repaint_after(after);
        }
    }
}
