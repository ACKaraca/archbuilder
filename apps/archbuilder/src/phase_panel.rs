//! The phases panel: the phases of the project in the order of work (rename, reorder, delete,
//! choose the one new elements are created in), the phase and phase filter of the open view, and
//! demolition and creation phase of the selected elements.

use arc_app::shell::{Action, Panel, PanelContext};
use arc_base::ObjectId;
use arc_ui::egui::{self, Ui};
use arc_ui::{Intent, Localize};
use archbuilder_commands::options::{
    ACCEPT, ASSIGN, CREATE, DELETE as OPTION_DELETE, EDIT, MAKE_PRIMARY, SET_CREATE, SHOW,
};
use archbuilder_commands::phase::{
    ELEMENT_DEMOLISH, ELEMENT_SET_PHASE, PHASE_CREATE, PHASE_DELETE, PHASE_SET, PHASE_SET_CURRENT,
    VIEW_SET_PHASE,
};
use archbuilder_model::design_option;
use archbuilder_model::phase::{self, FILTER_KEY, PHASE_KEY, PhaseFilter};
use archbuilder_model::{spatial, view_settings};

/// A message of the application.
struct Message {
    message_id: &'static str,
}

const START: Message = Message {
    message_id: "ab-phases-start",
};
const EMPTY: Message = Message {
    message_id: "ab-phases-empty",
};
const NEW: Message = Message {
    message_id: "ab-phases-new",
};
const CURRENT: Message = Message {
    message_id: "ab-phases-current",
};
const DELETE: Message = Message {
    message_id: "ab-phases-delete",
};
const EARLIER: Message = Message {
    message_id: "ab-phases-earlier",
};
const LATER: Message = Message {
    message_id: "ab-phases-later",
};
const VIEW_PHASE: Message = Message {
    message_id: "ab-phases-view-phase",
};
const VIEW_FILTER: Message = Message {
    message_id: "ab-phases-view-filter",
};
const LATEST: Message = Message {
    message_id: "ab-phases-view-latest",
};
const SELECTION: Message = Message {
    message_id: "ab-phases-selection",
};
const BUILT_IN: Message = Message {
    message_id: "ab-phases-built-in",
};
const DEMOLISH: Message = Message {
    message_id: "ab-phases-demolish",
};
const KEEP: Message = Message {
    message_id: "ab-phases-keep",
};
const FILTERS: [Message; 5] = [
    Message {
        message_id: "ab-phases-filter-all",
    },
    Message {
        message_id: "ab-phases-filter-complete",
    },
    Message {
        message_id: "ab-phases-filter-existing",
    },
    Message {
        message_id: "ab-phases-filter-demolition",
    },
    Message {
        message_id: "ab-phases-filter-new",
    },
];

const OPTIONS: Message = Message {
    message_id: "ab-options-title",
};
const NEW_SET: Message = Message {
    message_id: "ab-options-new-set",
};
const NEW_OPTION: Message = Message {
    message_id: "ab-options-new",
};
const EDIT_OPTION: Message = Message {
    message_id: "ab-options-edit",
};
const MAIN_MODEL: Message = Message {
    message_id: "ab-options-main",
};
const PRIMARY: Message = Message {
    message_id: "ab-options-primary",
};
const SET_PRIMARY: Message = Message {
    message_id: "ab-options-make-primary",
};
const MOVE_HERE: Message = Message {
    message_id: "ab-options-move-here",
};
const ACCEPT_PRIMARY: Message = Message {
    message_id: "ab-options-accept",
};

/// The design options: per set its alternatives, the shown one chosen, and where new elements go.
fn options(
    ui: &mut Ui,
    snapshot: &arc_doc::Snapshot,
    localize: &dyn Localize,
    run: &mut Vec<Intent>,
) {
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(say(localize, &OPTIONS));
        if ui.button(say(localize, &NEW_SET)).clicked() {
            run.push(Intent::new(SET_CREATE));
        }
    });
    let sets = design_option::sets(snapshot);
    if sets.is_empty() {
        return;
    }
    let editing = design_option::editing(snapshot);
    if ui
        .radio(editing.is_none(), say(localize, &MAIN_MODEL))
        .clicked()
    {
        run.push(Intent::new(EDIT));
    }
    let name = |o: &arc_doc::Object| {
        archbuilder_model::types::text(&o.values, 0)
            .unwrap_or_default()
            .to_owned()
    };
    for set in &sets {
        let id = set.id.to_string();
        let shown = design_option::shown(snapshot, set);
        ui.horizontal(|ui| {
            ui.strong(name(set));
            if ui.button(say(localize, &NEW_OPTION)).clicked() {
                run.push(Intent::new(CREATE).with("set", id.clone()));
            }
            if ui.button(say(localize, &ACCEPT_PRIMARY)).clicked() {
                run.push(Intent::new(ACCEPT).with("set", id.clone()));
            }
        });
        for option in design_option::of_set(snapshot, set.id) {
            let oid = option.id.to_string();
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(shown == Some(option.id), name(&option))
                    .clicked()
                {
                    run.push(Intent::new(SHOW).with("option", oid.clone()));
                }
                let edited = editing == Some(option.id);
                if ui.radio(edited, say(localize, &EDIT_OPTION)).clicked() {
                    run.push(Intent::new(EDIT).with("option", oid.clone()));
                }
                if ui.small_button(say(localize, &MOVE_HERE)).clicked() {
                    run.push(Intent::new(ASSIGN).with("option", oid.clone()));
                }
                if design_option::is_primary(&option) {
                    ui.weak(say(localize, &PRIMARY));
                } else {
                    if ui.small_button(say(localize, &SET_PRIMARY)).clicked() {
                        run.push(Intent::new(MAKE_PRIMARY).with("option", oid.clone()));
                    }
                    if ui.small_button(say(localize, &DELETE)).clicked() {
                        run.push(Intent::new(OPTION_DELETE).with("option", oid.clone()));
                    }
                }
            });
        }
    }
}

fn say(localize: &dyn Localize, message: &Message) -> String {
    localize
        .message(message.message_id, &[])
        .unwrap_or_else(|| message.message_id.to_owned())
}

/// The panel.
#[derive(Default)]
pub struct PhasePanel {
    /// The phase whose name is being typed, with the text so far.
    typing: Option<(ObjectId, String)>,
}

impl Panel for PhasePanel {
    #[allow(clippy::too_many_lines, reason = "one block per part of the panel")]
    fn show(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let Some(tab_id) = cx.tab else {
            return;
        };
        let Ok(tab) = cx.app.tab(tab_id) else {
            return;
        };
        let snapshot = tab.document().snapshot();
        let phases = phase::all(&snapshot);
        let localize = cx.localize;
        let mut run: Vec<Intent> = Vec::new();
        if phases.is_empty() {
            ui.label(say(localize, &EMPTY));
            if ui.button(say(localize, &START)).clicked() {
                cx.actions.push(Action::Intent(Intent::new(PHASE_CREATE)));
            }
            options(ui, &snapshot, localize, &mut run);
            cx.actions.extend(run.into_iter().map(Action::Intent));
            return;
        }
        let current = phase::current(&snapshot);
        egui::ScrollArea::vertical()
            .id_salt("ab-phases")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (at, p) in phases.iter().enumerate() {
                    let id = p.id.to_string();
                    ui.horizontal(|ui| {
                        if ui
                            .radio(current == Some(p.id), say(localize, &CURRENT))
                            .clicked()
                        {
                            run.push(Intent::new(PHASE_SET_CURRENT).with("phase", id.clone()));
                        }
                        let mut text = match &self.typing {
                            Some((typed, text)) if *typed == p.id => text.clone(),
                            _ => p.name.clone(),
                        };
                        let edit =
                            ui.add(egui::TextEdit::singleline(&mut text).desired_width(160.0));
                        if edit.changed() {
                            self.typing = Some((p.id, text.clone()));
                        }
                        if edit.lost_focus() && self.typing.take().is_some() && text != p.name {
                            run.push(
                                Intent::new(PHASE_SET)
                                    .with("phase", id.clone())
                                    .with("name", text),
                            );
                        }
                        for (label, to, enabled) in [
                            (&EARLIER, at, at > 0),
                            (&LATER, at + 2, at + 1 < phases.len()),
                        ] {
                            if ui
                                .add_enabled(enabled, egui::Button::new(say(localize, label)))
                                .clicked()
                            {
                                run.push(
                                    Intent::new(PHASE_SET)
                                        .with("phase", id.clone())
                                        .with("position", to),
                                );
                            }
                        }
                        if ui.button(say(localize, &DELETE)).clicked() {
                            run.push(Intent::new(PHASE_DELETE).with("phase", id.clone()));
                        }
                    });
                }
                if ui.button(say(localize, &NEW)).clicked() {
                    run.push(Intent::new(PHASE_CREATE));
                }
                let view = crate::plan_state::current(tab_id)
                    .filter(|v| spatial::get(&snapshot, *v).is_some());
                if let Some(view) = view {
                    ui.separator();
                    let shown = crate::plan_state::resolve(&snapshot, view);
                    let setting =
                        |key| shown.and_then(|v| view_settings::of_view(&snapshot, v, key));
                    let chosen = setting(PHASE_KEY);
                    let name = chosen
                        .as_deref()
                        .and_then(|c| phases.iter().find(|p| p.id.to_string() == c))
                        .map_or_else(|| say(localize, &LATEST), |p| p.name.clone());
                    let id = view.to_string();
                    ui.horizontal(|ui| {
                        ui.label(say(localize, &VIEW_PHASE));
                        egui::ComboBox::from_id_salt("ab-phases-view")
                            .selected_text(name)
                            .show_ui(ui, |ui| {
                                if ui.button(say(localize, &LATEST)).clicked() {
                                    run.push(
                                        Intent::new(VIEW_SET_PHASE)
                                            .with("view", id.clone())
                                            .with("latest", true),
                                    );
                                }
                                for p in &phases {
                                    if ui.button(&p.name).clicked() {
                                        run.push(
                                            Intent::new(VIEW_SET_PHASE)
                                                .with("view", id.clone())
                                                .with("phase", p.id.to_string()),
                                        );
                                    }
                                }
                            });
                        ui.label(say(localize, &VIEW_FILTER));
                        let filter = setting(FILTER_KEY)
                            .map(|f| PhaseFilter::parse(&f))
                            .unwrap_or_default();
                        let label = |f: PhaseFilter| {
                            PhaseFilter::ALL
                                .iter()
                                .zip(&FILTERS)
                                .find(|(k, _)| **k == f)
                                .map_or_else(String::new, |(_, m)| say(localize, m))
                        };
                        egui::ComboBox::from_id_salt("ab-phases-filter")
                            .selected_text(label(filter))
                            .show_ui(ui, |ui| {
                                for f in PhaseFilter::ALL {
                                    if ui.selectable_label(f == filter, label(f)).clicked() {
                                        run.push(
                                            Intent::new(VIEW_SET_PHASE)
                                                .with("view", id.clone())
                                                .with("filter", f.name()),
                                        );
                                    }
                                }
                            });
                    });
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(say(localize, &SELECTION));
                    egui::ComboBox::from_id_salt("ab-phases-built-in")
                        .selected_text(say(localize, &BUILT_IN))
                        .show_ui(ui, |ui| {
                            for p in &phases {
                                if ui.button(&p.name).clicked() {
                                    run.push(
                                        Intent::new(ELEMENT_SET_PHASE)
                                            .with("created", p.id.to_string()),
                                    );
                                }
                            }
                        });
                    if ui.button(say(localize, &DEMOLISH)).clicked() {
                        run.push(Intent::new(ELEMENT_DEMOLISH));
                    }
                    if ui.button(say(localize, &KEEP)).clicked() {
                        run.push(Intent::new(ELEMENT_SET_PHASE).with("keep", true));
                    }
                });
                options(ui, &snapshot, localize, &mut run);
            });
        cx.actions.extend(run.into_iter().map(Action::Intent));
    }
}
