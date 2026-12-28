//! The list of family types the Component button offers: the document's types and the starter
//! library's families that are not loaded yet, filtered by what is typed, with the footprint of
//! the one under the pointer. A click sends `archbuilder.component.place` with its `type`; a
//! library family is named `library:<key>` there.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use arc_app::application::TabId;
use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Color32, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use archbuilder_model::family::def::{Category, Definition};
use archbuilder_model::family::library;
use archbuilder_model::family::loaded::{self, family_types};
use archbuilder_model::names::fold;

/// The prefix of a library family in the `type` parameter.
pub const LIBRARY: &str = "library:";
const PREVIEW: f32 = 110.0;

use crate::properties::kit;

struct Message {
    message_id: &'static str,
}

const TITLE: Message = Message {
    message_id: "ab-components-title",
};
const SEARCH: Message = Message {
    message_id: "ab-components-search",
};
const SERVICES: Message = Message {
    message_id: "ab-components-services",
};
const NONE: Message = Message {
    message_id: "ab-components-none",
};

/// The footprint rectangles `[x0, y0, x1, y1]` of one entry, in the family's frame.
type Footprint = Vec<[f64; 4]>;

#[derive(Default)]
struct Picker {
    /// The document the list was opened for.
    tab: Option<TabId>,
    search: String,
    /// Only the families of building services.
    services: bool,
    preview: Option<(String, Footprint)>,
}

thread_local! {
    static OPEN: RefCell<Option<Picker>> = const { RefCell::new(None) };
}

/// Opens the list; with `services`, on what belongs to the building services.
pub fn open(services: bool) {
    OPEN.with_borrow_mut(|p| {
        *p = Some(Picker {
            services,
            ..Picker::default()
        });
    });
}

/// Closes the list.
pub fn close() {
    OPEN.with_borrow_mut(|p| *p = None);
}

/// One line of the list: what it says and the `type` it sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The text of the line.
    pub label: String,
    /// The value of the command's `type`.
    pub param: String,
}

/// The entries whose label contains `query`: the document's family types, then the library
/// families the document does not have. With `services` only what connects to a run or a circuit
/// or comes from the services part of the library.
#[must_use]
pub fn entries(snapshot: &Snapshot, turkish: bool, query: &str, services: bool) -> Vec<Entry> {
    let of_services = |family: ObjectId, connected: bool| {
        connected
            || library::FAMILIES
                .iter()
                .any(|(key, kind, ..)| *kind == "services" && library::family_id(key) == family)
    };
    let families = loaded::families(snapshot);
    let mut out: Vec<Entry> = family_types(snapshot)
        .iter()
        .filter_map(|t| {
            let f = families.iter().find(|f| f.record == t.family)?;
            let hidden = f.definition().is_ok_and(|d| {
                d.header.category == Category::Profile
                    || (services && !of_services(f.family, !d.connectors.is_empty()))
            });
            (!hidden).then(|| Entry {
                label: format!("{}: {}", f.name, t.name),
                param: t.id.to_string(),
            })
        })
        .collect();
    out.sort_by_key(|e| fold(&e.label));
    out.extend(
        library::FAMILIES
            .iter()
            .filter(|(_, kind, ..)| !services || *kind == "services")
            .filter(|(key, ..)| {
                let id = library::family_id(key);
                !families.iter().any(|f| f.family == id)
            })
            .map(|(key, _, en, tr)| Entry {
                label: (*if turkish { tr } else { en }).to_owned(),
                param: format!("{LIBRARY}{key}"),
            }),
    );
    let query = fold(query.trim());
    out.retain(|e| fold(&e.label).contains(&query));
    out
}

fn definition_of(snapshot: &Snapshot, param: &str) -> Option<(Arc<Definition>, Option<String>)> {
    if let Some(key) = param.strip_prefix(LIBRARY) {
        return Some((library::definition(key, false).ok()??.into(), None));
    }
    let types = family_types(snapshot);
    let ty = types.iter().find(|t| t.id.to_string() == param)?;
    let family = loaded::families(snapshot)
        .into_iter()
        .find(|f| f.record == ty.family)?;
    Some((family.definition().ok()?, Some(ty.name.clone())))
}

fn footprint(snapshot: &Snapshot, param: &str) -> Footprint {
    let Some((definition, type_name)) = definition_of(snapshot, param) else {
        return Vec::new();
    };
    let Ok(made) = definition.evaluate_with(type_name.as_deref(), &BTreeMap::new()) else {
        return Vec::new();
    };
    made.solids
        .iter()
        .map(|s| {
            let b = s.solid.bounding_box();
            [b.min()[0], b.min()[1], b.max()[0], b.max()[1]]
        })
        .collect()
}

/// Draws the footprint seen from above, the back (greatest y) at the top.
fn draw(ui: &mut Ui, rects: &[[f64; 4]]) {
    let t = arc_ui::theme::tokens(ui);
    let size = Vec2::new(ui.available_width(), PREVIEW + t.metrics.margin);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter()
        .rect_filled(area, t.metrics.radius_control, t.colors.viewport);
    let bounds = rects
        .iter()
        .fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, r| {
            [
                b[0].min(r[0]),
                b[1].min(r[1]),
                b[2].max(r[2]),
                b[3].max(r[3]),
            ]
        });
    let size = (bounds[2] - bounds[0]).max(bounds[3] - bounds[1]);
    if rects.is_empty() || size <= 0.0 {
        return;
    }
    let scale = f64::from(PREVIEW - 8.0) / size;
    #[allow(clippy::cast_possible_truncation, reason = "screen points")]
    let at = |x: f64, y: f64| {
        area.center()
            + Vec2::new(
                ((x - f64::midpoint(bounds[0], bounds[2])) * scale) as f32,
                ((f64::midpoint(bounds[1], bounds[3]) - y) * scale) as f32,
            )
    };
    let stroke = Stroke::new(t.metrics.stroke, t.colors.text);
    for r in rects {
        ui.painter().rect(
            Rect::from_two_pos(at(r[0], r[1]), at(r[2], r[3])),
            0.0,
            Color32::TRANSPARENT,
            stroke,
            StrokeKind::Middle,
        );
    }
}

/// Draws the list while it is open.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    OPEN.with_borrow_mut(|open| {
        let Some(picker) = open else {
            return;
        };
        // Another document, or Escape, closes the list.
        if picker.tab.is_some_and(|t| Some(t) != cx.tab)
            || ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            *open = None;
            return;
        }
        picker.tab = cx.tab;
        let Some(tab) = cx.tab.and_then(|t| cx.app.tab(t).ok()) else {
            return;
        };
        let snapshot = tab.document().snapshot();
        let localize = cx.localize;
        let say = |m: &Message| {
            localize
                .message(m.message_id, &[])
                .unwrap_or_else(|| m.message_id.to_owned())
        };
        let turkish = cx.language.to_ascii_lowercase().starts_with("tr");
        let mut shown = true;
        let mut chosen = None;
        egui::Window::new(say(&TITLE))
            .id(egui::Id::unique("ab-components"))
            .open(&mut shown)
            .collapsible(false)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                kit::search_field(ui, &mut picker.search, &say(&SEARCH));
                ui.checkbox(&mut picker.services, say(&SERVICES));
                let list = entries(&snapshot, turkish, &picker.search, picker.services);
                let mut hovered = None;
                if list.is_empty() {
                    kit::note(ui, &say(&NONE));
                }
                egui::ScrollArea::vertical()
                    .id_salt("ab-components-list")
                    .max_height(240.0)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for entry in &list {
                            let row = kit::Row {
                                label: &entry.label,
                                icon: Some("component"),
                                ..kit::Row::default()
                            };
                            let line = kit::row(ui, &row, |_| {});
                            if line.hovered() {
                                hovered = Some(entry.param.clone());
                            }
                            if line.clicked() {
                                chosen = Some(entry.param.clone());
                            }
                        }
                    });
                if let Some(param) = hovered.or_else(|| list.first().map(|e| e.param.clone())) {
                    if picker.preview.as_ref().is_none_or(|(p, _)| *p != param) {
                        let rects = footprint(&snapshot, &param);
                        picker.preview = Some((param, rects));
                    }
                    if let Some((_, rects)) = &picker.preview {
                        draw(ui, rects);
                    }
                }
            });
        if let Some(param) = chosen {
            let mut params = serde_json::Map::new();
            params.insert("type".to_owned(), param.into());
            cx.actions.push(Action::Start(Intent {
                command: archbuilder_commands::family_project::COMPONENT_PLACE.to_owned(),
                params,
            }));
            shown = false;
        }
        if !shown {
            *open = None;
        }
    });
}
