//! The phases panel: the phases of the project in the order of work (rename, reorder, delete,
//! choose the one new elements are created in), the phase and phase filter of the open view, and
//! demolition and creation phase of the selected elements.

use arc_app::shell::{Action, Panel, PanelContext};
use arc_base::ObjectId;
use arc_ui::egui::{self, Ui};
use arc_ui::{Intent, Localize};
use archbuilder_commands::options::{
    ACCEPT, ASSIGN, CREATE, DELETE as OPTION_DELETE, EDIT, MAKE_PRIMARY, SET_CREATE, SHOW,
    SHOW_IN_VIEW,
};
use archbuilder_commands::phase::{
    ELEMENT_DEMOLISH, ELEMENT_SET_PHASE, PHASE_CREATE, PHASE_DELETE, PHASE_PLANS, PHASE_SET,
    PHASE_SET_CURRENT, VIEW_SET_PHASE,
};
use archbuilder_model::design_option;
use archbuilder_model::phase::{self, FILTER_KEY, PHASE_KEY, PhaseFilter};
use archbuilder_model::{spatial, view_settings};

use crate::properties::kit::{self, Row};

/// A message of the application.
struct Message {
    message_id: &'static str,
}

const START: Message = Message {
    message_id: "ab-phases-start",
};
const TITLE: Message = Message {
    message_id: "ab-phases-title",
};
const VIEW: Message = Message {
    message_id: "ab-phases-view",
};
const VIEW_HINT: Message = Message {
    message_id: "ab-phases-view-hint",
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
const PLANS: Message = Message {
    message_id: "ab-phases-plans",
};
const KEEP: Message = Message {
    message_id: "ab-phases-keep",
};
const FILTERS: [Message; 6] = [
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
    Message {
        message_id: "ab-phases-filter-proposed",
    },
];

const OPTIONS: Message = Message {
    message_id: "ab-options-title",
};
const OPTIONS_HINT: Message = Message {
    message_id: "ab-options-hint",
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
const COPY_OPTION: Message = Message {
    message_id: "ab-options-copy",
};
const IN_VIEW: Message = Message {
    message_id: "ab-options-in-view",
};
const AS_MODEL: Message = Message {
    message_id: "ab-options-as-model",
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
    view: Option<ObjectId>,
    localize: &dyn Localize,
    run: &mut Vec<Intent>,
) {
    if kit::action(ui, "plus", &say(localize, &NEW_SET), true).clicked() {
        run.push(Intent::new(SET_CREATE));
    }
    let sets = design_option::sets(snapshot);
    if sets.is_empty() {
        kit::note(ui, &say(localize, &OPTIONS_HINT));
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
    ui.spacing_mut().item_spacing.y = 0.0;
    for set in &sets {
        let id = set.id.to_string();
        let shown = design_option::shown(snapshot, set);
        let head = Row {
            label: &name(set),
            icon: Some("types"),
            strong: true,
            ..Row::default()
        };
        kit::row(ui, &head, |ui| {
            if kit::tool(ui, "success", &say(localize, &ACCEPT_PRIMARY), true).clicked() {
                run.push(Intent::new(ACCEPT).with("set", id.clone()));
            }
            if kit::tool(ui, "plus", &say(localize, &NEW_OPTION), true).clicked() {
                run.push(Intent::new(CREATE).with("set", id.clone()));
            }
        });
        for option in design_option::of_set(snapshot, set.id) {
            let oid = option.id.to_string();
            let primary = design_option::is_primary(&option);
            let visible = shown == Some(option.id);
            let edited = editing == Some(option.id);
            let note = if primary {
                say(localize, &PRIMARY)
            } else {
                String::new()
            };
            let row = Row {
                label: &name(&option),
                note: &note,
                icon: Some(if visible { "eye" } else { "eye-off" }),
                depth: 1,
                selected: visible,
                ..Row::default()
            };
            let response = kit::row(ui, &row, |ui| {
                if !primary {
                    if kit::delete(ui, &say(localize, &DELETE), true).clicked() {
                        run.push(Intent::new(OPTION_DELETE).with("option", oid.clone()));
                    }
                    if kit::tool(ui, "check", &say(localize, &SET_PRIMARY), true).clicked() {
                        run.push(Intent::new(MAKE_PRIMARY).with("option", oid.clone()));
                    }
                }
                if kit::tool(ui, "copy", &say(localize, &COPY_OPTION), true).clicked() {
                    let copy = Intent::new(CREATE).with("set", id.clone());
                    run.push(copy.with("copy_of", oid.clone()));
                }
                if kit::tool(ui, "move", &say(localize, &MOVE_HERE), true).clicked() {
                    run.push(Intent::new(ASSIGN).with("option", oid.clone()));
                }
                let label = say(localize, &EDIT_OPTION);
                if kit::toggle(ui, "edit", &label, true, edited).clicked() {
                    run.push(Intent::new(EDIT).with("option", oid.clone()));
                }
            });
            if response.clicked() {
                run.push(Intent::new(SHOW).with("option", oid.clone()));
            }
        }
    }
    if let Some(view) = view.and_then(|v| crate::plan_state::resolve(snapshot, v)) {
        ui.add_space(6.0);
        kit::note(ui, &say(localize, &IN_VIEW));
        in_view(ui, snapshot, view, &sets, localize, run);
    }
}

/// Which option of each set the open view shows.
fn in_view(
    ui: &mut Ui,
    snapshot: &arc_doc::Snapshot,
    view: ObjectId,
    sets: &[std::sync::Arc<arc_doc::Object>],
    localize: &dyn Localize,
    run: &mut Vec<Intent>,
) {
    let name = |o: &arc_doc::Object| {
        archbuilder_model::types::text(&o.values, 0)
            .unwrap_or_default()
            .to_owned()
    };
    let own = design_option::of_view(snapshot, view);
    for set in sets {
        let options = design_option::of_set(snapshot, set.id);
        let chosen = options.iter().find(|o| own.contains(&o.id));
        let change = || {
            Intent::new(SHOW_IN_VIEW)
                .with("view", view.to_string())
                .with("set", set.id.to_string())
        };
        kit::field(ui, &name(set), |ui, label| {
            let text = chosen.map_or_else(|| say(localize, &AS_MODEL), |o| name(o));
            let _ = kit::combo(("ab-options-view", set.id))
                .width(ui.available_width())
                .selected_text(text)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(chosen.is_none(), say(localize, &AS_MODEL))
                        .clicked()
                    {
                        run.push(change());
                    }
                    for option in &options {
                        let on = chosen.is_some_and(|c| c.id == option.id);
                        if ui.selectable_label(on, name(option)).clicked() {
                            run.push(change().with("option", option.id.to_string()));
                        }
                    }
                })
                .response
                .labelled_by(label);
        });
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

/// The parts of the panel.
#[derive(Clone, Copy)]
enum Part {
    Phases,
    View,
    Options,
}

impl PhasePanel {
    /// The phases in the order of work.
    fn list(
        &mut self,
        ui: &mut Ui,
        snapshot: &arc_doc::Snapshot,
        phases: &[phase::Phase],
        localize: &dyn Localize,
        run: &mut Vec<Intent>,
    ) {
        if phases.is_empty() {
            kit::note(ui, &say(localize, &EMPTY));
            if kit::action(ui, "plus", &say(localize, &START), true).clicked() {
                run.push(Intent::new(PHASE_CREATE));
            }
            return;
        }
        let current = phase::current(snapshot);
        for (at, p) in phases.iter().enumerate() {
            let id = p.id.to_string();
            let now = current == Some(p.id);
            let mut ordered = Vec::new();
            kit::line_with(
                ui,
                |ui| {
                    if kit::delete(ui, &say(localize, &DELETE), true).clicked() {
                        ordered.push(Intent::new(PHASE_DELETE).with("phase", id.clone()));
                    }
                    for (label, icon, to, enabled) in [
                        (&LATER, "chevron-down", at + 2, at + 1 < phases.len()),
                        (&EARLIER, "chevron-up", at, at > 0),
                    ] {
                        if kit::tool(ui, icon, &say(localize, label), enabled).clicked() {
                            let intent = Intent::new(PHASE_SET).with("phase", id.clone());
                            ordered.push(intent.with("position", to));
                        }
                    }
                },
                |ui| {
                    let radio = ui.radio(now, "").on_hover_text(say(localize, &CURRENT));
                    radio.widget_info(|| {
                        let label = format!("{}: {}", say(localize, &CURRENT), p.name);
                        egui::WidgetInfo::selected(egui::Role::RadioButton, true, now, label)
                    });
                    if radio.clicked() {
                        run.push(Intent::new(PHASE_SET_CURRENT).with("phase", id.clone()));
                    }
                    let mut text = match &self.typing {
                        Some((typed, text)) if *typed == p.id => text.clone(),
                        _ => p.name.clone(),
                    };
                    let field = kit::edit(&mut text);
                    let edit = ui.add(field.desired_width(ui.available_width()));
                    if edit.changed() {
                        self.typing = Some((p.id, text.clone()));
                    }
                    if edit.lost_focus() && self.typing.take().is_some() && text != p.name {
                        let intent = Intent::new(PHASE_SET).with("phase", id.clone());
                        run.push(intent.with("name", text));
                    }
                },
            );
            run.extend(ordered);
        }
        if kit::action(ui, "plus", &say(localize, &NEW), true).clicked() {
            run.push(Intent::new(PHASE_CREATE));
        }
    }
}

/// The phase and the phase filter of the open view.
fn view_phase(
    ui: &mut Ui,
    snapshot: &arc_doc::Snapshot,
    view: ObjectId,
    phases: &[phase::Phase],
    localize: &dyn Localize,
    run: &mut Vec<Intent>,
) {
    let shown = crate::plan_state::resolve(snapshot, view);
    let setting = |key| shown.and_then(|v| view_settings::of_view(snapshot, v, key));
    let chosen = setting(PHASE_KEY);
    let name = chosen
        .as_deref()
        .and_then(|c| phases.iter().find(|p| p.id.to_string() == c))
        .map_or_else(|| say(localize, &LATEST), |p| p.name.clone());
    let set = || Intent::new(VIEW_SET_PHASE).with("view", view.to_string());
    kit::field(ui, &say(localize, &VIEW_PHASE), |ui, label| {
        let _ = kit::combo("ab-phases-view")
            .width(ui.available_width())
            .selected_text(name)
            .show_ui(ui, |ui| {
                if ui.button(say(localize, &LATEST)).clicked() {
                    run.push(set().with("latest", true));
                }
                for p in phases {
                    if ui.button(&p.name).clicked() {
                        run.push(set().with("phase", p.id.to_string()));
                    }
                }
            })
            .response
            .labelled_by(label);
    });
    let filter = setting(FILTER_KEY)
        .map(|f| PhaseFilter::parse(&f))
        .unwrap_or_default();
    let name = |f: PhaseFilter| {
        PhaseFilter::ALL
            .iter()
            .zip(&FILTERS)
            .find(|(k, _)| **k == f)
            .map_or_else(String::new, |(_, m)| say(localize, m))
    };
    kit::field(ui, &say(localize, &VIEW_FILTER), |ui, label| {
        let _ = kit::combo("ab-phases-filter")
            .width(ui.available_width())
            .selected_text(name(filter))
            .show_ui(ui, |ui| {
                for f in PhaseFilter::ALL {
                    if ui.selectable_label(f == filter, name(f)).clicked() {
                        run.push(set().with("filter", f.name()));
                    }
                }
            })
            .response
            .labelled_by(label);
    });
}

/// What the selected elements are given: the phase they are built in, or their demolition.
fn selection(ui: &mut Ui, phases: &[phase::Phase], localize: &dyn Localize, run: &mut Vec<Intent>) {
    kit::combo("ab-phases-built-in")
        .width(ui.available_width())
        .selected_text(say(localize, &BUILT_IN))
        .show_ui(ui, |ui| {
            for p in phases {
                if ui.button(&p.name).clicked() {
                    run.push(Intent::new(ELEMENT_SET_PHASE).with("created", p.id.to_string()));
                }
            }
        });
    ui.horizontal_wrapped(|ui| {
        if kit::action(ui, "delete", &say(localize, &DEMOLISH), true).clicked() {
            run.push(Intent::new(ELEMENT_DEMOLISH));
        }
        if kit::action(ui, "lock", &say(localize, &KEEP), true).clicked() {
            run.push(Intent::new(ELEMENT_SET_PHASE).with("keep", true));
        }
    });
}

impl Panel for PhasePanel {
    fn flush(&self) -> bool {
        true
    }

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
        let view =
            crate::plan_state::current(tab_id).filter(|v| spatial::get(&snapshot, *v).is_some());
        egui::ScrollArea::vertical()
            .id_salt("ab-phases")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // Without phases there is nothing to show or to assign.
                let parts: &[Part] = if phases.is_empty() {
                    &[Part::Phases, Part::Options]
                } else {
                    &[Part::Phases, Part::View, Part::Options]
                };
                kit::spread(ui, parts.len(), kit::FORM, |ui, at| match parts[at] {
                    Part::Phases => {
                        kit::section(ui, "phases", &say(localize, &TITLE), |ui| {
                            self.list(ui, &snapshot, &phases, localize, &mut run);
                        });
                    }
                    Part::View => {
                        kit::section(ui, "phases-view", &say(localize, &VIEW), |ui| match view {
                            Some(view) => {
                                view_phase(ui, &snapshot, view, &phases, localize, &mut run)
                            }
                            None => {
                                kit::note(ui, &say(localize, &VIEW_HINT));
                            }
                        });
                        if kit::action(ui, "plan-view", &say(localize, &PLANS), true).clicked() {
                            run.push(Intent::new(PHASE_PLANS));
                        }
                        kit::section(ui, "phases-selection", &say(localize, &SELECTION), |ui| {
                            selection(ui, &phases, localize, &mut run);
                        });
                    }
                    Part::Options => {
                        kit::section(ui, "options", &say(localize, &OPTIONS), |ui| {
                            options(ui, &snapshot, view, localize, &mut run);
                        });
                    }
                });
            });
        cx.actions.extend(run.into_iter().map(Action::Intent));
    }
}
