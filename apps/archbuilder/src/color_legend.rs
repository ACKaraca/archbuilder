//! The colour scheme of a plan's rooms and the map of the ground: the legend floating over the viewport, which can be dragged
//! aside, and the window that chooses what colours the rooms, the ranges of a measure and own
//! colours. Every change is a command.

use std::cell::RefCell;
use std::sync::Arc;

use arc_app::application::TabId;
use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Color32, Id, Sense, Ui, Vec2};
use archbuilder_commands::color_scheme::VIEW_COLOR_ROOMS;
use archbuilder_model::color_scheme::{self, By, Entry, Scheme};
use archbuilder_model::ground_map::{self, GroundMap};
use archbuilder_model::schedule::{self, Measure};
use archbuilder_model::{parameter, spatial, types, units};

use crate::performance_window::{Message, Say};
use crate::properties::kit;
use crate::schedule_panel::column_name;

const TITLE: Message = Message {
    message_id: "ab-color-title",
};
const BY: Message = Message {
    message_id: "ab-color-by",
};
const NONE: Message = Message {
    message_id: "ab-color-none",
};
const BANDS: Message = Message {
    message_id: "ab-color-bands",
};
const BANDS_HINT: Message = Message {
    message_id: "ab-color-bands-hint",
};
const BANDS_BAD: Message = Message {
    message_id: "ab-color-bands-bad",
};
const OWN: Message = Message {
    message_id: "ab-color-own",
};
const RESET: Message = Message {
    message_id: "ab-color-reset",
};
const EMPTY: Message = Message {
    message_id: "ab-color-empty",
};
const NO_PLAN: Message = Message {
    message_id: "ab-color-no-plan",
};
const SHEET_HINT: Message = Message {
    message_id: "ab-color-sheet-hint",
};

/// The legend of a plan as it was last worked out.
struct Kept {
    snapshot: Snapshot,
    view: ObjectId,
    separator: char,
    scheme: Option<Scheme>,
    entries: Arc<Vec<Entry>>,
}

/// A line of the floating legend: the color, what has it, and how many rooms or how much ground.
type Line = (arc_base::Color, String, String);

/// The legend of a map of the ground as it was last worked out.
struct Ground {
    snapshot: Snapshot,
    /// The plan, or none for a 3D view.
    view: Option<ObjectId>,
    separator: char,
    map: GroundMap,
    lines: Vec<Line>,
}

#[derive(Default)]
struct Window {
    open: bool,
    /// The text of the ranges while it is written, with the view and the scheme it belongs to.
    bands: Option<(ObjectId, By, String)>,
}

thread_local! {
    static GROUND: RefCell<Option<Ground>> = const { RefCell::new(None) };
    static KEPT: RefCell<Option<Kept>> = const { RefCell::new(None) };
    static WINDOW: RefCell<Window> = RefCell::new(Window::default());
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
}

/// The scheme and the legend of the plan `view`, worked out again only after a change.
fn legend(
    snapshot: &Snapshot,
    view: ObjectId,
    separator: char,
) -> (Option<Scheme>, Arc<Vec<Entry>>) {
    KEPT.with_borrow_mut(|kept| {
        if let Some(k) = kept
            .as_ref()
            .filter(|k| k.view == view && k.separator == separator && k.snapshot.ptr_eq(snapshot))
        {
            return (k.scheme.clone(), Arc::clone(&k.entries));
        }
        let scheme = color_scheme::of_view(snapshot, view);
        let storey = spatial::get(snapshot, view)
            .and_then(|v| archbuilder_model::view::levels_of(snapshot, &v))
            .map(|(storey, ..)| storey);
        let entries = scheme
            .as_ref()
            .zip(storey)
            .map(|(s, storey)| color_scheme::legend(snapshot, storey, s, separator))
            .unwrap_or_default();
        let entries = Arc::new(entries);
        *kept = Some(Kept {
            snapshot: snapshot.clone(),
            view,
            separator,
            scheme: scheme.clone(),
            entries: Arc::clone(&entries),
        });
        (scheme, entries)
    })
}

/// The legend of the map of the ground that the tab shows in the plan `view`, else in 3D.
fn ground(snapshot: &Snapshot, view: Option<ObjectId>, separator: char) -> Vec<Line> {
    let shown = match view {
        Some(view) => ground_map::of_view(snapshot, view),
        None => crate::view_tint::ground(),
    };
    let Some(map) = shown else {
        return Vec::new();
    };
    GROUND.with_borrow_mut(|kept| {
        if let Some(k) = kept.as_ref().filter(|k| {
            k.view == view
                && k.map == map
                && k.separator == separator
                && k.snapshot.ptr_eq(snapshot)
        }) {
            return k.lines.clone();
        }
        let record = view.and_then(|id| spatial::get(snapshot, id));
        let terrains = record.map_or_else(
            || {
                let all = spatial::objects(snapshot, types::TERRAIN);
                all.iter().map(|t| t.id).collect()
            },
            |v| ground_map::terrains(snapshot, &v),
        );
        let lines: Vec<Line> = ground_map::classes(snapshot, &terrains, &map, separator)
            .into_iter()
            .map(|c| (c.color, c.value, format!("{:.0} m²", c.area)))
            .collect();
        *kept = Some(Ground {
            snapshot: snapshot.clone(),
            view,
            separator,
            map,
            lines: lines.clone(),
        });
        lines
    })
}

/// Draws the legend of the map of the ground of a tab, and the legend of the plan the tab shows, when it has a colour scheme with rooms in it, and
/// the window while it is open.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    let shown = cx.tab.and_then(|tab| {
        let snapshot = cx.app.tab(tab).ok()?.document().snapshot();
        let id = crate::plan_state::current_in(tab, &snapshot);
        Some((tab, snapshot, id))
    });
    let plan = shown.clone().and_then(|(tab, s, id)| Some((tab, s, id?)));
    let separator = units::decimal_separator(cx.language);
    let (scheme, entries) = plan
        .as_ref()
        .map(|(_, snapshot, id)| legend(snapshot, *id, separator))
        .unwrap_or_default();
    if let Some((tab, snapshot, id)) = shown {
        let rooms = entries
            .iter()
            .map(|e| (e.color, e.value.clone(), e.rooms.len().to_string()));
        let lines: Vec<Line> = rooms.chain(ground(&snapshot, id, separator)).collect();
        if !lines.is_empty() {
            floating(ui, tab, &lines);
        }
    }
    let plan = plan.map(|(_, snapshot, id)| (snapshot, id));
    window(ui, cx, plan, scheme.as_ref(), &entries);
}

fn swatch(ui: &mut Ui, c: arc_base::Color) {
    let m = arc_ui::theme::tokens(ui).metrics;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(m.icon * 0.75), Sense::hover());
    let color = egui::Rgba::from_rgb(c.r, c.g, c.b);
    ui.painter()
        .rect_filled(rect, m.radius_small, Color32::from(color));
}

fn floating(ui: &Ui, tab: TabId, lines: &[Line]) {
    let area = ui.max_rect();
    let m = arc_ui::theme::tokens(ui).metrics;
    // In the lower right corner until it is dragged; each tab keeps the place of its own.
    egui::Area::new(Id::unique(("ab-color-legend", tab)))
        .pivot(egui::Align2::RIGHT_BOTTOM)
        .default_pos(area.right_bottom() - Vec2::splat(m.margin))
        .constrain_to(area)
        .movable(true)
        .show(ui.ctx(), |ui| {
            let frame = egui::Frame::popup(ui.style()).inner_margin(m.margin);
            frame.show(ui, |ui| {
                let grid = egui::Grid::new("ab-color-legend-rows").min_col_width(0.0);
                grid.spacing(egui::vec2(m.padding_x, m.spacing))
                    .show(ui, |ui| {
                        for (color, value, count) in lines {
                            swatch(ui, *color);
                            ui.label(value);
                            // The counts stand under each other at the end.
                            let end = egui::Layout::right_to_left(egui::Align::Center);
                            ui.with_layout(end, |ui| {
                                kit::muted(ui, count);
                            });
                            ui.end_row();
                        }
                    });
            });
        });
}

fn window(
    ui: &Ui,
    cx: &mut PanelContext<'_>,
    plan: Option<(Snapshot, ObjectId)>,
    scheme: Option<&Scheme>,
    entries: &[Entry],
) {
    WINDOW.with_borrow_mut(|w| {
        if !w.open {
            return;
        }
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        let mut stays = true;
        let mut changes = None;
        egui::Window::new(say.text(&TITLE))
            .id(Id::unique("ab-color-window"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 13.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                let Some((snapshot, view)) = &plan else {
                    kit::note(ui, &say.text(&NO_PLAN));
                    return;
                };
                let name = |by: &By| match by {
                    By::Parameter(id) => spatial::get(snapshot, *id)
                        .and_then(|p| types::text(&p.values, 0).map(str::to_owned))
                        .unwrap_or_default(),
                    _ => column_name(localize, &by.word()),
                };
                changes = choice(ui, snapshot, scheme, &name, &say);
                let Some(scheme) = scheme else {
                    return;
                };
                if !matches!(scheme.by.measure(), Measure::Text | Measure::Bool) {
                    let new = ranges(ui, w, snapshot, (*view, scheme), &say);
                    changes = changes.take().or(new);
                }
                if entries.is_empty() {
                    kit::note(ui, &say.text(&EMPTY));
                    return;
                }
                let own = own_colors(ui, scheme, entries, &say);
                changes = changes.take().or(own);
                kit::note(ui, &say.text(&SHEET_HINT));
            });
        w.open = stays;
        if let (Some(intent), Some((_, view))) = (changes, plan) {
            cx.actions
                .push(Action::Start(intent.with("view", view.to_string())));
        }
    });
}

/// The combo box of what colours the rooms.
fn choice(
    ui: &mut Ui,
    snapshot: &Snapshot,
    scheme: Option<&Scheme>,
    name: &dyn Fn(&By) -> String,
    say: &Say<'_>,
) -> Option<Intent> {
    let now = scheme.map(|s| &s.by);
    let mut chosen = None;
    kit::field(ui, &say.text(&BY), |ui, label| {
        kit::combo("ab-color-by")
            .selected_text(now.map_or_else(|| say.text(&NONE), name))
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(now.is_none(), say.text(&NONE))
                    .clicked()
                {
                    chosen = Some("none".to_owned());
                }
                let parameters = parameter::all(snapshot);
                let parameters = parameters
                    .iter()
                    .filter(|p| p.categories.iter().any(|c| c == types::ROOM))
                    .map(|p| By::Parameter(p.id));
                for by in [By::Name, By::Department]
                    .into_iter()
                    .chain(color_scheme::fields().map(By::Field))
                    .chain(parameters)
                {
                    if ui.selectable_label(now == Some(&by), name(&by)).clicked() {
                        chosen = Some(by.word());
                    }
                }
            })
            .response
            .labelled_by(label);
    });
    chosen.map(|by| Intent::new(VIEW_COLOR_ROOMS).with("by", by))
}

/// The field of the numbers between the ranges, in the unit of the project.
fn ranges(
    ui: &mut Ui,
    w: &mut Window,
    snapshot: &Snapshot,
    (view, scheme): (ObjectId, &Scheme),
    say: &Say<'_>,
) -> Option<Intent> {
    let units = spatial::unit_settings(snapshot);
    let unit = schedule::unit_of(&units, scheme.by.measure());
    let scale = unit.map_or(1.0, |u| u.scale);
    let separator = say.separator.to_string();
    let written = || {
        let all: Vec<String> = scheme
            .bands
            .iter()
            .map(|v| schedule::plain(v / scale).replace('.', &separator))
            .collect();
        all.join("; ")
    };
    let mut text = w
        .bands
        .take()
        .filter(|(v, by, _)| *v == view && *by == scheme.by)
        .map_or_else(written, |(.., text)| text);
    let label = say.with(
        &BANDS,
        &[(
            "unit",
            unit.map_or_else(String::new, |u| format!(" ({})", u.symbol)),
        )],
    );
    let field = kit::field(ui, &label, |ui, label| {
        ui.add(kit::edit(&mut text).char_limit(300))
            .labelled_by(label)
            .on_hover_text(say.text(&BANDS_HINT))
    });
    let read = if text.trim().is_empty() {
        Some(Vec::new())
    } else {
        color_scheme::bands(&text.replace(',', "."))
    };
    if read.is_none() {
        kit::note(ui, &say.text(&BANDS_BAD));
    }
    if field.has_focus() || read.is_none() {
        w.bands = Some((view, scheme.by.clone(), text));
        return None;
    }
    let bands: Vec<f64> = read?.into_iter().map(|v| v * scale).collect();
    let same = bands.len() == scheme.bands.len()
        && bands
            .iter()
            .zip(&scheme.bands)
            .all(|(a, b)| schedule::plain(*a) == schedule::plain(*b));
    (field.lost_focus() && !same).then(|| Intent::new(VIEW_COLOR_ROOMS).with("bands", bands))
}

/// The colour of each line of the legend, to change.
fn own_colors(ui: &mut Ui, scheme: &Scheme, entries: &[Entry], say: &Say<'_>) -> Option<Intent> {
    let mut new = None;
    kit::muted(ui, say.text(&OWN));
    let height = arc_ui::theme::tokens(ui).metrics.row_height * 12.0;
    egui::ScrollArea::vertical()
        .max_height(height)
        .show(ui, |ui| {
            for entry in entries {
                let [r, g, b, _] = entry.color.to_srgb8();
                let color = format!("#{r:02x}{g:02x}{b:02x}");
                ui.push_id(&entry.key, |ui| {
                    ui.horizontal(|ui| {
                        if let Some(color) = crate::graphics_panel::color_button(ui, Some(&color)) {
                            new = Some(serde_json::json!([{"key": entry.key, "color": color}]));
                        }
                        ui.label(&entry.value);
                    });
                });
            }
        });
    if !scheme.colors.is_empty() && ui.button(say.text(&RESET)).clicked() {
        let all: Vec<_> = scheme
            .colors
            .keys()
            .map(|key| serde_json::json!({ "key": key }))
            .collect();
        new = Some(all.into());
    }
    new.map(|colors| Intent::new(VIEW_COLOR_ROOMS).with("colors", colors))
}
