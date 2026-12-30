//! The window of the work plane: the plane of the open view, and another one by name, from the
//! face of the selected element or as the one the selected element was drawn in.

use std::cell::RefCell;

use arc_app::application::TabId;
use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::{Snapshot, Value};
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::datum::{WORK_PLANE_SET, WORK_PLANE_SHOW};
use archbuilder_model::datum::{self, FaceSide};
use archbuilder_model::model_view::{self, ModelView};
use archbuilder_model::{spatial, types, units};

use crate::performance_window::{Message, Say};
use crate::properties::kit;
use crate::shortcuts::ui::{OPEN_VIEW, PICK_ELEMENT, PICK_FACE};

const TITLE: Message = Message {
    message_id: "ab-plane-title",
};
const CURRENT: Message = Message {
    message_id: "ab-plane-current",
};
const UNSET: Message = Message {
    message_id: "ab-plane-unset",
};
const BY_NAME: Message = Message {
    message_id: "ab-plane-by-name",
};
const BY_FACE: Message = Message {
    message_id: "ab-plane-by-face",
};
const FACE_HINT: Message = Message {
    message_id: "ab-plane-face-hint",
};
const BY_ELEMENT: Message = Message {
    message_id: "ab-plane-by-element",
};
const SET: Message = Message {
    message_id: "ab-plane-set",
};
const SHOW: Message = Message {
    message_id: "ab-plane-show",
};
const ASK: Message = Message {
    message_id: "ab-plane-ask",
};
const EDGE_ON: Message = Message {
    message_id: "ab-plane-edge-on",
};
const PICK_A_FACE: Message = Message {
    message_id: "ab-tool-pick-face",
};
const PICK_AN_ELEMENT: Message = Message {
    message_id: "ab-tool-pick-element",
};
const EXTERIOR: Message = Message {
    message_id: "ab-plane-exterior",
};
const INTERIOR: Message = Message {
    message_id: "ab-plane-interior",
};
const TOP: Message = Message {
    message_id: "ab-plane-top",
};
const BOTTOM: Message = Message {
    message_id: "ab-plane-bottom",
};

#[derive(Default)]
struct Window {
    open: bool,
    named: Option<ObjectId>,
    face: Option<FaceSide>,
    /// A tool waits for a plane.
    asked: bool,
    /// A plane was just picked: open when the view sees it edge-on.
    offer: bool,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window::default());
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| {
        w.open = !w.open;
        w.asked = false;
    });
}

/// Opens the window for a tool that needs a plane.
pub fn ask() {
    WINDOW.with_borrow_mut(|w| (w.open, w.asked) = (true, true));
}

/// Opens the window after a pick if the open view sees the plane edge-on.
pub fn offer_views() {
    WINDOW.with_borrow_mut(|w| w.offer = true);
}

/// The views that look at the plane of `view` when `view` itself sees it edge-on: the drawings
/// facing it and the 3D views.
fn facing(snapshot: &Snapshot, tab: TabId, view: ObjectId) -> Vec<ObjectId> {
    let Some((_, plane)) = datum::of_view(snapshot, view) else {
        return Vec::new();
    };
    let n = plane.normal;
    let across = |x: f64, y: f64, z: f64| n[0] * x + n[1] * y + n[2] * z;
    let seen = if crate::plan_state::current_in(tab, snapshot).is_some() {
        Some(across(0.0, 0.0, 1.0))
    } else {
        crate::interaction::side_plane(tab, snapshot)
            .map(|p| across(p.normal.x, p.normal.y, p.normal.z))
    };
    if seen.is_none_or(|s| s.abs() > 0.1) {
        return Vec::new();
    }
    spatial::objects(snapshot, types::MODEL_VIEW)
        .iter()
        .filter(|o| o.id != view && model_view::is_model_view(snapshot, o.id))
        .filter(|o| {
            let Some(settings) = ModelView::from_values(&o.values) else {
                return false;
            };
            match settings.line.filter(|_| settings.is_drawing()) {
                Some((a, b)) => {
                    let width = settings.width().max(1.0e-9);
                    across((b[1] - a[1]) / width, (a[0] - b[0]) / width, 0.0).abs() > 0.9
                }
                None => !settings.is_drawing(),
            }
        })
        .map(|o| o.id)
        .collect()
}

fn name_of(snapshot: &Snapshot, id: ObjectId) -> String {
    spatial::get(snapshot, id)
        .and_then(|o| types::text(&o.values, 0).map(str::to_owned))
        .unwrap_or_default()
}

/// Draws the window while it is open.
#[allow(clippy::too_many_lines, reason = "one block per way to set the plane")]
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    WINDOW.with_borrow_mut(|w| {
        if !w.open && !w.offer {
            return;
        }
        let snapshot = cx
            .tab
            .and_then(|tab| Some(cx.app.tab(tab).ok()?.document().snapshot()));
        let Some(snapshot) = snapshot else {
            w.open = false;
            return;
        };
        let view = cx.tab.and_then(|t| {
            crate::plan_state::current_in(t, &snapshot)
                .or_else(|| crate::plan_state::model_in(t, &snapshot))
        });
        let storey = view
            .and_then(|v| crate::plan_state::storey_of(&snapshot, v))
            .map(|s| s.0);
        let building = storey
            .and_then(|s| spatial::get(&snapshot, s)?.header.owner)
            .or_else(|| spatial::buildings(&snapshot).first().map(|b| b.id));
        let Some(building) = building else {
            w.open = false;
            return;
        };
        let others = view
            .zip(cx.tab)
            .map(|(v, tab)| facing(&snapshot, tab, v))
            .unwrap_or_default();
        // The pick's command has run by the next frame.
        if std::mem::take(&mut w.offer) && !others.is_empty() {
            w.open = true;
        }
        if !w.open {
            return;
        }
        let selected = cx
            .view
            .as_deref()
            .and_then(|v| v.selection().first().copied());
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        // A view's own plane, else a plan's level, else the building's active plane.
        let current = view
            .and_then(|v| datum::of_view(&snapshot, v))
            .map(|(o, _)| name_of(&snapshot, o.id))
            .or_else(|| {
                let storey = storey?;
                Some(name_of(&snapshot, storey))
            })
            .or_else(|| datum::active(&snapshot, building).map(|(o, _)| name_of(&snapshot, o.id)));
        let set = |key: &'static str, value: String| {
            let intent = Intent::new(WORK_PLANE_SET)
                .with("building", building.to_string())
                .with(key, value);
            match view {
                Some(view) => intent.with("view", view.to_string()),
                None => intent,
            }
        };
        let mut made = None;
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-work-plane"))
            .open(&mut stays)
            .resizable(false)
            .default_width(row * 13.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                if w.asked {
                    kit::note(ui, &say.text(&ASK));
                }
                ui.horizontal(|ui| {
                    for (label, command) in
                        [(&PICK_A_FACE, PICK_FACE), (&PICK_AN_ELEMENT, PICK_ELEMENT)]
                    {
                        if ui.button(say.text(label)).clicked() {
                            made = Some(Intent::new(command));
                        }
                    }
                });
                kit::field(ui, &say.text(&CURRENT), |ui, _| {
                    ui.label(current.unwrap_or_else(|| say.text(&UNSET)));
                });
                let names: Vec<ObjectId> = spatial::levels(&snapshot, building)
                    .into_iter()
                    .chain(
                        [types::GRID, types::REFERENCE_PLANE, types::WORK_PLANE]
                            .into_iter()
                            .flat_map(|k| spatial::children(&snapshot, k, building)),
                    )
                    .map(|o| o.id)
                    .collect();
                kit::field(ui, &say.text(&BY_NAME), |ui, _| {
                    kit::combo("plane-named")
                        .selected_text(w.named.map(|id| name_of(&snapshot, id)).unwrap_or_default())
                        .show_ui(ui, |ui| {
                            for id in &names {
                                ui.selectable_value(
                                    &mut w.named,
                                    Some(*id),
                                    name_of(&snapshot, *id),
                                );
                            }
                        });
                    let named = w.named.filter(|id| names.contains(id));
                    if ui
                        .add_enabled(named.is_some(), egui::Button::new(say.text(&SET)))
                        .clicked()
                    {
                        made = named.map(|id| set("target", id.to_string()));
                    }
                });
                let kind = selected.and_then(|id| spatial::type_of(&snapshot, id));
                let sides: Vec<FaceSide> = FaceSide::ALL
                    .into_iter()
                    .filter(|s| kind.as_deref().is_some_and(|k| s.on(k)))
                    .collect();
                let face = w
                    .face
                    .filter(|f| sides.contains(f))
                    .or_else(|| sides.first().copied());
                let side_name = |s: FaceSide| {
                    say.text(match s {
                        FaceSide::Exterior => &EXTERIOR,
                        FaceSide::Interior => &INTERIOR,
                        FaceSide::Top => &TOP,
                        FaceSide::Bottom => &BOTTOM,
                    })
                };
                kit::field(ui, &say.text(&BY_FACE), |ui, _| {
                    ui.add_enabled_ui(face.is_some(), |ui| {
                        kit::combo("plane-face")
                            .selected_text(face.map(side_name).unwrap_or_default())
                            .show_ui(ui, |ui| {
                                for s in &sides {
                                    if ui
                                        .selectable_label(face == Some(*s), side_name(*s))
                                        .clicked()
                                    {
                                        w.face = Some(*s);
                                    }
                                }
                            });
                        if ui.button(say.text(&SET)).clicked()
                            && let (Some(element), Some(face)) = (selected, face)
                        {
                            made =
                                Some(set("element", element.to_string()).with("face", face.name()));
                        }
                    });
                });
                if face.is_none() {
                    kit::note(ui, &say.text(&FACE_HINT));
                }
                // The plane a sketched element keeps.
                let drawn = selected
                    .and_then(|id| spatial::get(&snapshot, id))
                    .and_then(|o| {
                        o.values.iter().find_map(|v| match v {
                            Some(Value::Reference(to))
                                if spatial::type_of(&snapshot, *to).as_deref()
                                    == Some(types::WORK_PLANE) =>
                            {
                                Some(*to)
                            }
                            _ => None,
                        })
                    });
                kit::field(ui, &say.text(&BY_ELEMENT), |ui, _| {
                    ui.label(drawn.map(|id| name_of(&snapshot, id)).unwrap_or_default());
                    if ui
                        .add_enabled(drawn.is_some(), egui::Button::new(say.text(&SET)))
                        .clicked()
                    {
                        made = drawn.map(|id| set("target", id.to_string()));
                    }
                });
                if ui.button(say.text(&SHOW)).clicked() {
                    let show = Intent::new(WORK_PLANE_SHOW).with("building", building.to_string());
                    made = Some(match view {
                        Some(view) => show.with("view", view.to_string()),
                        None => show,
                    });
                }
                if !others.is_empty() {
                    kit::note(ui, &say.text(&EDGE_ON));
                    for id in &others {
                        if ui.button(name_of(&snapshot, *id)).clicked() {
                            made = Some(Intent::new(OPEN_VIEW).with("view", id.to_string()));
                        }
                    }
                }
            });
        w.open = stays;
        cx.actions.extend(made.map(Action::Intent));
    });
}
