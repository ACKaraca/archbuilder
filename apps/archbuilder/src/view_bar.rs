//! The bar along the bottom of the viewport: what the open view shows and how, one button each.
//! Only what applies to the view is shown. A setting of a saved view is written by its command,
//! one undo step; the default 3D view's and the temporary ones last for the session.

use arc_app::application::TabId;
use arc_app::shell::{Action, PanelContext, ShellAction};
use arc_base::ObjectId;
use arc_doc::{Snapshot, Value};
use arc_ui::egui::{self, PopupCloseBehavior, Ui};
use arc_ui::{Intent, Localize};
use archbuilder_commands::view::{VIEW_SET, VIEW_SET_SETTING};
use archbuilder_commands::view_scale::{VIEW_FORGET_SCALE, VIEW_SET_SCALE};
use archbuilder_model::model_view::{self, VisualStyle};
use archbuilder_model::view::{self, Detail};
use archbuilder_model::view_look;
use archbuilder_model::{graphics, spatial, types, view_settings};

use crate::display_dialog::Shown;
use crate::properties::kit;
use crate::shortcuts::ui as cmd;

/// The named setting that draws the crop rectangle of a plan view.
pub const CROP_FRAME: &str = "crop.frame";

struct Message {
    message_id: &'static str,
}

const SCALE: Message = Message {
    message_id: "ab-view-bar-scale",
};
const CUSTOM: Message = Message {
    message_id: "ab-view-bar-scale-custom",
};
const APPLY: Message = Message {
    message_id: "ab-view-bar-scale-apply",
};
const FORGET: Message = Message {
    message_id: "ab-view-bar-scale-forget",
};
const DETAIL: Message = Message {
    message_id: "ab-view-bar-detail",
};
const COARSE: Message = Message {
    message_id: "ab-detail-level-coarse",
};
const MEDIUM: Message = Message {
    message_id: "ab-detail-level-medium",
};
const FINE: Message = Message {
    message_id: "ab-detail-level-fine",
};
const ALL_OPTIONS: Message = Message {
    message_id: "ab-style-menu-all",
};
const STYLE_HINT: Message = Message {
    message_id: "ab-style-menu-hint",
};
const SUN: Message = Message {
    message_id: "ab-view-bar-sun",
};
const SUN_MENU: Message = Message {
    message_id: "ab-view-bar-sun-menu",
};
const SUN_SETTINGS: Message = Message {
    message_id: "ab-view-bar-sun-settings",
};
const SUN_PATH: Message = Message {
    message_id: "ab-display-sun-path",
};
const SHADOWS: Message = Message {
    message_id: "ab-view-bar-shadows",
};
const CORNERS: Message = Message {
    message_id: "ab-view-bar-corners",
};
const SILHOUETTES: Message = Message {
    message_id: "ab-view-bar-silhouettes",
};
const EDGES: Message = Message {
    message_id: "ab-view-bar-edges",
};
const SECTION_BOX: Message = Message {
    message_id: "ab-view-bar-section-box",
};
const CROP: Message = Message {
    message_id: "ab-view-bar-crop",
};
const FRAME: Message = Message {
    message_id: "ab-view-bar-crop-frame",
};
const UNDERLAY: Message = Message {
    message_id: "ab-view-bar-underlay",
};
const ROOMS: Message = Message {
    message_id: "ab-view-bar-rooms",
};
const GRIDS: Message = Message {
    message_id: "ab-view-bar-grids",
};
const LEVELS: Message = Message {
    message_id: "ab-view-bar-levels",
};
const TEMPORARY: Message = Message {
    message_id: "ab-view-bar-temporary",
};
const HIDE: Message = Message {
    message_id: "ab-menu-hide",
};
const ISOLATE: Message = Message {
    message_id: "ab-menu-isolate",
};
const HIDE_KIND: Message = Message {
    message_id: "ab-menu-hide-kind",
};
const ISOLATE_KIND: Message = Message {
    message_id: "ab-menu-isolate-kind",
};
const RESET: Message = Message {
    message_id: "ab-menu-unhide-all",
};
const REVEAL: Message = Message {
    message_id: "ab-view-bar-reveal",
};
const TEMPLATE: Message = Message {
    message_id: "ab-view-bar-template",
};

fn say(localize: &dyn Localize, message: &Message) -> String {
    localize
        .message(message.message_id, &[])
        .unwrap_or_else(|| message.message_id.to_owned())
}

/// `1:100`, `1:2.5`.
fn scale_text(scale: f64) -> String {
    format!("1:{scale}")
}

/// The drop-down of the scale of `view` (a view or a storey for its default view): the usual
/// scales, the project's own, and a field for another one, which the project then keeps.
pub(crate) fn scale_choice(
    ui: &mut Ui,
    localize: &dyn Localize,
    snapshot: &Snapshot,
    view: ObjectId,
    current: f64,
    enabled: bool,
) -> Vec<Intent> {
    let mut out = Vec::new();
    let set = |scale: f64| {
        Intent::new(VIEW_SET_SCALE)
            .with("view", view.to_string())
            .with("scale", scale)
    };
    ui.add_enabled_ui(enabled, |ui| {
        let combo = kit::combo(("ab-view-scale", view))
            .selected_text(scale_text(current))
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .height(520.0)
            .show_ui(ui, |ui| {
                let mut row = |ui: &mut Ui, scale: f64| {
                    let on = (scale - current).abs() < 1.0e-9;
                    if ui.selectable_label(on, scale_text(scale)).clicked() {
                        if !on {
                            out.push(set(scale));
                        }
                        ui.close();
                    }
                };
                for scale in view::SCALES {
                    row(ui, scale);
                }
                let kept = view::custom_scales(snapshot);
                let mut forget = None;
                if !kept.is_empty() {
                    ui.separator();
                }
                for scale in kept {
                    ui.horizontal(|ui| {
                        row(ui, scale);
                        let label = format!("{} {}", say(localize, &FORGET), scale_text(scale));
                        if kit::tool(ui, "close", &label, true).clicked() {
                            forget = Some(scale);
                        }
                    });
                }
                if let Some(scale) = forget {
                    out.push(Intent::new(VIEW_FORGET_SCALE).with("scale", scale));
                }
                ui.separator();
                let typed = ui.scope_id().with(("ab-view-scale-typed", view));
                let mut text = ui.data(|d| d.get_temp::<String>(typed)).unwrap_or_default();
                ui.horizontal(|ui| {
                    let label = ui.label(say(localize, &CUSTOM));
                    let field = ui
                        .add(kit::edit(&mut text).desired_width(64.0).char_limit(12))
                        .labelled_by(label.id);
                    let entered =
                        field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (ui.button(say(localize, &APPLY)).clicked() || entered)
                        && let Some(scale) = typed_scale(&text)
                    {
                        out.push(set(scale));
                        text.clear();
                        ui.close();
                    }
                });
                ui.data_mut(|d| d.insert_temp(typed, text));
            });
        combo.response.on_hover_text(say(localize, &SCALE));
    });
    out
}

/// The scale a person types: `30`, `1:30` or `2,5`, inside the range of a view.
fn typed_scale(text: &str) -> Option<f64> {
    let text = text.trim();
    let number = text
        .strip_prefix("1:")
        .unwrap_or(text)
        .trim()
        .replace(',', ".");
    let (lo, hi) = types::VIEW_SCALE_RANGE;
    number.parse::<f64>().ok().filter(|s| (lo..=hi).contains(s))
}

/// An icon that is on or off; whether it was pressed.
fn switch(
    ui: &mut Ui,
    cx: &PanelContext<'_>,
    icon: &str,
    name: &Message,
    enabled: bool,
    on: bool,
) -> bool {
    kit::toggle(ui, icon, &say(cx.localize, name), enabled, on).clicked()
}

/// What the bar draws of one view.
struct Bar<'a> {
    snapshot: &'a Snapshot,
    tab: TabId,
}

impl Bar<'_> {
    /// Scale and detail level of a saved view or a storey's default view.
    fn scale_and_detail(
        &self,
        ui: &mut Ui,
        cx: &mut PanelContext<'_>,
        view: ObjectId,
        scale: f64,
        detail: Detail,
    ) {
        let locked = |field| {
            spatial::get(self.snapshot, view)
                .is_some_and(|o| graphics::controls(self.snapshot, &o, field))
        };
        let chosen = scale_choice(
            ui,
            cx.localize,
            self.snapshot,
            view,
            scale,
            !locked("scale"),
        );
        cx.actions.extend(chosen.into_iter().map(Action::Intent));
        let levels = [("coarse", &COARSE), ("medium", &MEDIUM), ("fine", &FINE)];
        let current = levels.iter().find(|(n, _)| *n == detail.name());
        ui.add_enabled_ui(!locked("detail"), |ui| {
            let combo = kit::combo(("ab-view-detail", view))
                .selected_text(current.map_or_else(String::new, |(_, m)| say(cx.localize, m)))
                .show_ui(ui, |ui| {
                    for (name, message) in levels {
                        let on = name == detail.name();
                        if ui.selectable_label(on, say(cx.localize, message)).clicked() && !on {
                            cx.actions.push(set_field(view, "detail", name.into()));
                        }
                    }
                });
            combo.response.on_hover_text(say(cx.localize, &DETAIL));
        });
    }

    fn template(&self, ui: &mut Ui, cx: &PanelContext<'_>, view: ObjectId) {
        let Some(object) = spatial::get(self.snapshot, view) else {
            return;
        };
        let key = spatial::type_of(self.snapshot, view).unwrap_or_default();
        let name = graphics::slots(&key)
            .and_then(|[at, ..]| match object.values.get(at) {
                Some(Some(Value::Reference(id))) => spatial::get(self.snapshot, *id),
                _ => None,
            })
            .and_then(|t| types::text(&t.values, 0).map(str::to_owned));
        if let Some(name) = name {
            kit::muted(ui, format!("{} {name}", say(cx.localize, &TEMPLATE)));
        }
    }

    fn plan(&self, ui: &mut Ui, cx: &mut PanelContext<'_>, id: ObjectId) {
        let Some(object) = spatial::get(self.snapshot, id) else {
            return;
        };
        let Some(settings) = view::settings_of(self.snapshot, &object) else {
            return;
        };
        self.scale_and_detail(ui, cx, id, settings.scale, settings.detail);
        if switch(ui, cx, "underlay", &UNDERLAY, true, settings.underlay) {
            cx.actions
                .push(set_field(id, "underlay", (!settings.underlay).into()));
        }
        let record = spatial::type_of(self.snapshot, id).as_deref() == Some(types::PLAN_VIEW);
        let cropped = record && archbuilder_model::crop::of(&object.values).is_some();
        if switch(ui, cx, "crop-draw", &CROP, true, cropped) {
            // Off removes the rectangle (undo brings it back); on asks for one to be drawn.
            cx.actions.push(if cropped {
                Action::Intent(
                    Intent::new(archbuilder_commands::crop::VIEW_SET_CROP)
                        .with("view", id.to_string())
                        .with("remove", true),
                )
            } else {
                Action::Start(Intent::new(archbuilder_commands::crop::VIEW_DRAW_CROP))
            });
        }
        let framed = record
            && view_settings::of_view(self.snapshot, id, CROP_FRAME).as_deref() == Some("true");
        if switch(ui, cx, "crop-frame", &FRAME, cropped, framed) {
            let set = Intent::new(VIEW_SET_SETTING)
                .with("view", id.to_string())
                .with("key", CROP_FRAME);
            cx.actions.push(Action::Intent(if framed {
                set
            } else {
                set.with("value", "true")
            }));
        }
        self.template(ui, cx, id);
    }

    /// A section or elevation.
    fn drawing(&self, ui: &mut Ui, cx: &mut PanelContext<'_>, id: ObjectId) {
        let Some(object) = spatial::get(self.snapshot, id) else {
            return;
        };
        let Some(settings) = model_view::effective(self.snapshot, &object) else {
            return;
        };
        self.scale_and_detail(ui, cx, id, settings.scale, settings.detail);
        if let Some(look) = view_look::drawn(self.snapshot, &object) {
            let free = !graphics::controls(self.snapshot, &object, "style");
            let mut new = look;
            if switch(ui, cx, "sun-study", &SUN, free, look.sun.is_some()) {
                new.sun = look.sun.is_none().then(|| view_look::Look::default().sun);
                // The sun shows by the shadows it casts.
                new.shadows |= new.sun.is_some();
            }
            let settings_label = say(cx.localize, &SUN_SETTINGS);
            if kit::tool(ui, "view-graphics", &settings_label, true).clicked() {
                cx.actions.push(Action::Shell(ShellAction::ShowPanel(
                    crate::GRAPHICS.into(),
                )));
            }
            if switch(ui, cx, "shadows", &SHADOWS, free, look.shadows) {
                new.shadows = !look.shadows;
            }
            if switch(
                ui,
                cx,
                "silhouettes",
                &SILHOUETTES,
                free,
                look.outline.is_some(),
            ) {
                new.outline = look.outline.is_none().then_some(0.7);
            }
            if new != look {
                cx.actions
                    .push(Action::Intent(crate::presentation_panel::intent(id, &new)));
            }
        }
        if switch(ui, cx, "crop-draw", &CROP, true, settings.crop) {
            cx.actions
                .push(set_field(id, "crop", (!settings.crop).into()));
        }
        self.template(ui, cx, id);
    }

    /// A saved 3D view or the default one.
    fn solid(&self, ui: &mut Ui, cx: &mut PanelContext<'_>, shown: Shown) {
        if let Some(id) = shown.view
            && let Some(object) = spatial::get(self.snapshot, id)
            && let Some(settings) = model_view::effective(self.snapshot, &object)
        {
            self.scale_and_detail(ui, cx, id, settings.scale, settings.detail);
        }
        let (style, look) = crate::display_dialog::preview(shown.tab, shown.view)
            .unwrap_or((shown.style, shown.look));
        let free = !shown.locked;
        self.style_menu(ui, cx, shown, style);
        let display = |name: &str, value: serde_json::Value| {
            let mut intent = Intent::new(cmd::VIEW_DISPLAY);
            intent.params.insert(name.to_owned(), value);
            Action::Start(intent)
        };
        if switch(ui, cx, "sun-study", &SUN, free, look.sunlight) {
            cx.actions
                .push(display("sunlight", (!look.sunlight).into()));
        }
        kit::menu(ui, "more", &say(cx.localize, &SUN_MENU), |ui| {
            let settings = egui::Button::new(say(cx.localize, &SUN_SETTINGS));
            if ui.add_enabled(free, settings).clicked() {
                crate::display_dialog::open(shown);
                ui.close();
            }
            let on = crate::sun_path::on();
            if ui
                .selectable_label(on, say(cx.localize, &SUN_PATH))
                .clicked()
            {
                crate::sun_path::set(!on);
                ui.close();
            }
        });
        if switch(ui, cx, "shadows", &SHADOWS, free, look.shadows) {
            cx.actions.push(display("shadows", (!look.shadows).into()));
        }
        if switch(ui, cx, "soft-corners", &CORNERS, free, look.corners) {
            cx.actions.push(display("corners", (!look.corners).into()));
        }
        let outlined = look.silhouettes.is_some();
        if switch(ui, cx, "silhouettes", &SILHOUETTES, free, outlined) {
            let weight = if outlined { 0.0 } else { 0.7 };
            cx.actions.push(display("silhouettes", weight.into()));
        }
        let edged = style == VisualStyle::ShadedEdges
            || (style == VisualStyle::ConsistentColors && look.edges);
        let shaded = matches!(style, VisualStyle::Shaded | VisualStyle::ShadedEdges);
        let can = free && (shaded || style == VisualStyle::ConsistentColors);
        if switch(ui, cx, "style-shaded-edges", &EDGES, can, edged) {
            cx.actions.push(if shaded {
                let to = if edged {
                    VisualStyle::Shaded
                } else {
                    VisualStyle::ShadedEdges
                };
                Action::Start(Intent::new(cmd::VIEW_STYLE).with("style", to.name()))
            } else {
                display("edges", (!look.edges).into())
            });
        }
        let boxed = shown.view.is_some_and(|id| {
            model_view::settings(self.snapshot, id).is_some_and(|v| v.section_box)
        });
        if switch(ui, cx, "section-box", &SECTION_BOX, true, boxed) {
            cx.actions
                .push(Action::Start(Intent::new(cmd::SECTION_BOX)));
        }
        let extras = crate::plan_state::extras_shown(self.tab, self.snapshot);
        let mut set = crate::plan_state::extras(self.tab);
        let before = set;
        if switch(ui, cx, "room", &ROOMS, true, extras.rooms) {
            set.rooms = !extras.rooms;
        }
        if switch(ui, cx, "grid", &GRIDS, true, extras.grids) {
            set.grids = !extras.grids;
        }
        if switch(ui, cx, "level-lines", &LEVELS, true, extras.levels) {
            set.levels = !extras.levels;
        }
        if set != before {
            crate::plan_state::set_extras(self.tab, set);
            ui.ctx().request_repaint();
        }
        if let Some(id) = shown.view {
            self.template(ui, cx, id);
        }
    }

    fn style_menu(
        &self,
        ui: &mut Ui,
        cx: &mut PanelContext<'_>,
        shown: Shown,
        current: VisualStyle,
    ) {
        let localize = cx.localize;
        let word = |id: &str| localize.message(id, &[]).unwrap_or_else(|| id.to_owned());
        let (name, icon) = crate::style_menu::face(current);
        let button = kit::action(ui, icon, &word(name), !shown.locked)
            .on_hover_text(say(localize, &STYLE_HINT));
        let mut chosen = None;
        egui::Popup::menu(&button).show(|ui| {
            // The rows take the whole width there is.
            ui.set_max_width(ui.spacing().interact_size.y * 9.0);
            for style in VisualStyle::ALL {
                let (name, icon) = crate::style_menu::face(style);
                let row = kit::Row {
                    label: &word(name),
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
                label: &say(localize, &ALL_OPTIONS),
                ..kit::Row::default()
            };
            if kit::row(ui, &row, |_| {}).clicked() {
                crate::display_dialog::open(shown);
                ui.close();
            }
        });
        if let Some(style) = chosen.filter(|s| *s != current) {
            cx.actions.push(Action::Start(
                Intent::new(cmd::VIEW_STYLE).with("style", style.name()),
            ));
        }
    }

    /// Temporary hide and isolate, and showing what is hidden.
    fn temporary(&self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let (hiding, revealing) = crate::interaction::temporary_state();
        let selected = cx
            .view
            .as_deref()
            .is_some_and(|v| !v.selection().is_empty());
        let label = say(cx.localize, &TEMPORARY);
        let button = kit::toggle(ui, "hide", &label, true, hiding);
        egui::Popup::menu(&button).show(|ui| {
            for (name, command, enabled) in [
                (&HIDE, cmd::HIDE, selected),
                (&ISOLATE, cmd::ISOLATE, selected),
                (&HIDE_KIND, cmd::HIDE_KIND, selected),
                (&ISOLATE_KIND, cmd::ISOLATE_KIND, selected),
                (&RESET, cmd::RESET_VISIBILITY, hiding),
            ] {
                let item = egui::Button::new(say(cx.localize, name));
                if ui.add_enabled(enabled, item).clicked() {
                    cx.actions.push(Action::Start(Intent::new(command)));
                    ui.close();
                }
            }
        });
        if switch(ui, cx, "reveal-hidden", &REVEAL, true, revealing) {
            cx.actions.push(Action::Start(Intent::new(cmd::REVEAL)));
        }
    }
}

fn set_field(view: ObjectId, field: &str, value: serde_json::Value) -> Action {
    Action::Intent(
        Intent::new(VIEW_SET)
            .with("view", view.to_string())
            .with("field", field)
            .with("value", value),
    )
}

/// Draws the bar of the view `tab` shows.
pub fn show(ui: &mut Ui, cx: &mut PanelContext<'_>, tab: TabId, snapshot: &Snapshot) {
    let bar = Bar { snapshot, tab };
    ui.horizontal_wrapped(|ui| {
        if let Some(id) = crate::plan_state::model_in(tab, snapshot)
            && model_view::settings(snapshot, id).is_some_and(|v| v.is_drawing())
        {
            bar.drawing(ui, cx, id);
        } else if let Some(shown) = crate::interaction::shown_3d().filter(|s| s.tab == tab) {
            bar.solid(ui, cx, shown);
        } else if let Some(id) = crate::plan_state::current_in(tab, snapshot) {
            bar.plan(ui, cx, id);
        }
        ui.separator();
        bar.temporary(ui, cx);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_scale_is_read_in_either_form_and_stays_in_range() {
        assert_eq!(typed_scale(" 1:30 "), Some(30.0));
        assert_eq!(typed_scale("2,5"), Some(2.5));
        for bad in ["", "0.5", "20000", "abc", "NaN", "inf"] {
            assert_eq!(typed_scale(bad), None, "{bad}");
        }
    }
}
