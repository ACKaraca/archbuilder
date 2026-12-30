//! The family browser the Component button opens: a picture of each of the document's types and of
//! the starter library's families that are not loaded yet, filtered by kind and by what is typed,
//! with the size of the one under the pointer. A click sends `archbuilder.component.place` with its `type`; a
//! library family is named `library:<key>` there.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use arc_app::application::TabId;
use arc_app::shell::{Action, PanelContext};
use arc_base::{Limits, ObjectId, Tolerance};
use arc_doc::Snapshot;
use arc_mesh::TriMesh;
use arc_ui::Intent;
use arc_ui::egui::{self, Color32, ColorImage, Rect, Rgba, Sense, TextureHandle, Ui, Vec2};
use archbuilder_model::family::def::{Category, Definition, Detail, ViewKind};
use archbuilder_model::family::library;
use archbuilder_model::family::loaded::{self, family_types};
use archbuilder_model::names::fold;

/// The prefix of a library family in the `type` parameter.
pub const LIBRARY: &str = "library:";
/// The sides of a card and of the picture on it, in points, and the pixels of the picture.
const CARD: Vec2 = Vec2::new(112.0, 112.0);
const PICTURE: f32 = 78.0;
const PIXELS: usize = 156;
/// The cards beside each other, and the rows seen at once.
const COLUMNS: usize = 4;
const WIDTH: f32 = 4.0 * CARD.x + 12.0;
const ROWS: f32 = 3.5;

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
const NONE: Message = Message {
    message_id: "ab-components-none",
};

const KIND: Message = Message {
    message_id: "ab-components-kind",
};
const KIND_ALL: Message = Message {
    message_id: "ab-components-kind-all",
};
const KIND_PROJECT: Message = Message {
    message_id: "ab-components-kind-project",
};

/// The name of a kind of the library ([`library::GROUPS`]).
fn kind_name(group: &str) -> Message {
    let message_id = match group {
        "furniture" => {
            Message {
                message_id: "ab-components-kind-furniture",
            }
            .message_id
        }
        "sanitary" => {
            Message {
                message_id: "ab-components-kind-sanitary",
            }
            .message_id
        }
        "kitchen" => {
            Message {
                message_id: "ab-components-kind-kitchen",
            }
            .message_id
        }
        "door" => {
            Message {
                message_id: "ab-components-kind-door",
            }
            .message_id
        }
        "window" => {
            Message {
                message_id: "ab-components-kind-window",
            }
            .message_id
        }
        "planting" => {
            Message {
                message_id: "ab-components-kind-planting",
            }
            .message_id
        }
        "parking" => {
            Message {
                message_id: "ab-components-kind-parking",
            }
            .message_id
        }
        "vehicle" => {
            Message {
                message_id: "ab-components-kind-vehicle",
            }
            .message_id
        }
        "building_site" => {
            Message {
                message_id: "ab-components-kind-building-site",
            }
            .message_id
        }
        _ => {
            Message {
                message_id: "ab-components-kind-services",
            }
            .message_id
        }
    };
    Message { message_id }
}

/// Which families the browser shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    /// Every family.
    #[default]
    All,
    /// The types of the document.
    Project,
    /// One of [`library::GROUPS`]; `services` also holds what connects to a run or a circuit.
    Group(&'static str),
}

/// The picture of a family type and its size along x, y and z in meters.
type Preview = (Option<TextureHandle>, [f64; 3]);

#[derive(Default)]
struct Picker {
    /// The document the list was opened for.
    tab: Option<TabId>,
    search: String,
    kind: Kind,
    previews: BTreeMap<String, Preview>,
}

thread_local! {
    static OPEN: RefCell<Option<Picker>> = const { RefCell::new(None) };
}

/// Opens the browser on the families of `kind`.
pub fn open(kind: Kind) {
    OPEN.with_borrow_mut(|p| {
        *p = Some(Picker {
            kind,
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
/// families the document does not have; only those of `kind`.
#[must_use]
pub fn entries(snapshot: &Snapshot, turkish: bool, query: &str, kind: Kind) -> Vec<Entry> {
    let of_kind = |family: ObjectId, connected: bool| match kind {
        Kind::All | Kind::Project => true,
        Kind::Group(group) => {
            (connected && group == "services")
                || library::FAMILIES
                    .iter()
                    .any(|(key, of, ..)| *of == group && library::family_id(key) == family)
        }
    };
    let families = loaded::families(snapshot);
    let mut out: Vec<Entry> = family_types(snapshot)
        .iter()
        .filter_map(|t| {
            let f = families.iter().find(|f| f.record == t.family)?;
            let hidden = f.definition().is_ok_and(|d| {
                // One element's own family is not placed again.
                d.header.category == Category::Profile
                    || archbuilder_model::in_place::is_own(&d)
                    || !of_kind(f.family, !d.connectors.is_empty())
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
            .filter(|(_, of, ..)| match kind {
                Kind::All => true,
                Kind::Project => false,
                Kind::Group(group) => *of == group,
            })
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

/// The solids of a family type at its default values, seen from the front left and above: the
/// pixels of a picture `side` wide, and the size of the type. `None` for one that does not
/// evaluate or shows nothing in 3D.
fn picture(definition: &Definition, type_name: Option<&str>, side: usize) -> Option<Picture> {
    // To the right and up in the picture, and toward the eye; the front is at the least y.
    const RIGHT: [f64; 3] = [0.848, -0.530, 0.0];
    const UP: [f64; 3] = [0.265, 0.424, 0.866];
    const EYE: [f64; 3] = [-0.459, -0.735, 0.5];
    const LIGHT: [f64; 3] = [-0.2, -0.6, 0.775];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let made = definition.evaluate_with(type_name, &BTreeMap::new()).ok()?;
    let mut triangles: Vec<([[f64; 3]; 3], Color32)> = Vec::new();
    let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    let shown = made
        .solids
        .iter()
        .filter(|s| s.shown.at(Detail::High, ViewKind::ThreeD));
    for s in shown {
        let mesh =
            TriMesh::from_polyhedron(&s.solid, &Tolerance::DEFAULT, &Limits::DEFAULT).ok()?;
        let color = crate::extract_component::color(&s.material);
        for t in mesh.triangles() {
            let mut corners = [[0.0; 3]; 3];
            for (corner, i) in corners.iter_mut().zip(t) {
                let p = mesh.positions().get(usize::try_from(*i).ok()?)?;
                *corner = [p.x, p.y, p.z];
                for k in 0..3 {
                    low[k] = low[k].min(corner[k]);
                    high[k] = high[k].max(corner[k]);
                }
            }
            let [a, b, c] = corners;
            let (u, v) = (
                [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
                [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
            );
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            let length = dot(n, n).sqrt();
            if length <= 0.0 || dot(n, EYE) <= 0.0 {
                continue;
            }
            #[allow(clippy::cast_possible_truncation, reason = "a shade from 0 to 1")]
            let shade = (0.55 + 0.45 * (dot(n, LIGHT) / length).max(0.0)) as f32;
            let color = Rgba::from_rgb(color.r * shade, color.g * shade, color.b * shade);
            // Across, up and near, as the picture sees them.
            let seen = corners.map(|p| [dot(p, RIGHT), dot(p, UP), dot(p, EYE)]);
            triangles.push((seen, color.into()));
        }
    }
    if triangles.is_empty() {
        return None;
    }
    Some(Picture {
        pixels: rasterized(&triangles, side),
        size: [high[0] - low[0], high[1] - low[1], high[2] - low[2]],
    })
}

/// What [`picture`] makes.
struct Picture {
    pixels: Vec<Color32>,
    size: [f64; 3],
}

/// `triangles` (across, up and near of each corner) fitted into a square of `side` pixels, the
/// nearest in front.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "pixels of a small picture, clamped to it"
)]
fn rasterized(triangles: &[([[f64; 3]; 3], Color32)], side: usize) -> Vec<Color32> {
    let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in triangles.iter().flat_map(|t| t.0) {
        for k in 0..2 {
            low[k] = low[k].min(p[k]);
            high[k] = high[k].max(p[k]);
        }
    }
    let full = side as f64;
    let scale = (full - 6.0) / (high[0] - low[0]).max(high[1] - low[1]).max(1e-6);
    let at = |p: [f64; 3]| {
        [
            full / 2.0 + (p[0] - f64::midpoint(low[0], high[0])) * scale,
            full / 2.0 - (p[1] - f64::midpoint(low[1], high[1])) * scale,
            p[2],
        ]
    };
    let mut pixels = vec![Color32::TRANSPARENT; side * side];
    let mut near = vec![f64::NEG_INFINITY; side * side];
    for (corners, color) in triangles {
        let [a, b, c] = corners.map(at);
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if area.abs() < 1e-9 {
            continue;
        }
        let range = |k: usize| {
            let (l, h) = (a[k].min(b[k]).min(c[k]), a[k].max(b[k]).max(c[k]));
            (l.max(0.0) as usize)..(h.max(0.0).ceil() as usize + 1).min(side)
        };
        for y in range(1) {
            for x in range(0) {
                let p = [x as f64 + 0.5, y as f64 + 0.5];
                let edge = |s: [f64; 3], t: [f64; 3]| {
                    ((t[0] - s[0]) * (p[1] - s[1]) - (t[1] - s[1]) * (p[0] - s[0])) / area
                };
                let (wa, wb, wc) = (edge(b, c), edge(c, a), edge(a, b));
                if wa < 0.0 || wb < 0.0 || wc < 0.0 {
                    continue;
                }
                let depth = wa * a[2] + wb * b[2] + wc * c[2];
                let i = y * side + x;
                if depth > near[i] {
                    near[i] = depth;
                    pixels[i] = *color;
                }
            }
        }
    }
    pixels
}

fn preview(ui: &Ui, snapshot: &Snapshot, param: &str) -> Preview {
    let made = definition_of(snapshot, param)
        .and_then(|(definition, name)| picture(&definition, name.as_deref(), PIXELS));
    let Some(made) = made else {
        return (None, [0.0; 3]);
    };
    let image = ColorImage::new([PIXELS, PIXELS], made.pixels);
    let texture = ui.ctx().load_texture(
        format!("ab-component-{param}"),
        image,
        egui::TextureOptions::LINEAR,
    );
    (Some(texture), made.size)
}

/// One card: the picture over the name.
fn card(ui: &mut Ui, entry: &Entry, picture: Option<&TextureHandle>) -> egui::Response {
    let t = arc_ui::theme::tokens(ui);
    let (area, response) = ui.allocate_exact_size(CARD, Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, entry.label.as_str()));
    let area = area.shrink(2.0);
    let visuals = ui.style().interact(&response);
    if response.hovered() || response.has_focus() {
        ui.painter()
            .rect_filled(area, t.metrics.radius_control, visuals.bg_fill);
    }
    if let Some(texture) = picture {
        let place = Rect::from_center_size(
            egui::pos2(area.center().x, area.top() + 2.0 + PICTURE / 2.0),
            Vec2::splat(PICTURE),
        );
        let whole = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
        ui.painter()
            .image(texture.id(), place, whole, Color32::WHITE);
    }
    let mut job = egui::text::LayoutJob::simple(
        entry.label.clone(),
        egui::TextStyle::Small.resolve(ui.style()),
        t.colors.text,
        area.width() - 4.0,
    );
    job.wrap.max_rows = 2;
    job.halign = egui::Align::Center;
    let galley = ui.painter().layout_job(job);
    let at = egui::pos2(area.center().x, area.top() + PICTURE + 4.0);
    ui.painter().galley(at, galley, t.colors.text);
    response
}

/// The choice of the kind of families shown.
fn kinds(ui: &mut Ui, kind: &mut Kind, say: &dyn Fn(&Message) -> String) {
    let name = |k: Kind| match k {
        Kind::All => say(&KIND_ALL),
        Kind::Project => say(&KIND_PROJECT),
        Kind::Group(group) => say(&kind_name(group)),
    };
    kit::field(ui, &say(&KIND), |ui, id| {
        kit::combo("ab-components-kind")
            .selected_text(name(*kind))
            .show_ui(ui, |ui| {
                let groups = library::GROUPS.into_iter().map(Kind::Group);
                for k in [Kind::All, Kind::Project].into_iter().chain(groups) {
                    ui.selectable_value(kind, k, name(k));
                }
            })
            .response
            .labelled_by(id)
    });
}

/// The cards of `list`; the one under the pointer and the one that was clicked.
fn cards(
    ui: &mut Ui,
    snapshot: &Snapshot,
    list: &[Entry],
    previews: &mut BTreeMap<String, Preview>,
) -> (Option<String>, Option<String>) {
    let (mut hovered, mut chosen) = (None, None);
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    egui::ScrollArea::vertical()
        .id_salt("ab-components-list")
        .max_height(CARD.y * ROWS)
        .auto_shrink([false, true])
        .show_rows(ui, CARD.y, list.len().div_ceil(COLUMNS), |ui, rows| {
            // A new picture each frame, so that scrolling never waits for a screen of them.
            let mut made = false;
            for entries in list.chunks(COLUMNS).skip(rows.start).take(rows.len()) {
                ui.horizontal(|ui| {
                    for entry in entries {
                        if !made && !previews.contains_key(&entry.param) {
                            let picture = preview(ui, snapshot, &entry.param);
                            previews.insert(entry.param.clone(), picture);
                            made = true;
                            ui.ctx().request_repaint();
                        }
                        let picture = previews.get(&entry.param).and_then(|p| p.0.as_ref());
                        let response = card(ui, entry, picture);
                        if response.hovered() {
                            hovered = Some(entry.param.clone());
                        }
                        if response.clicked() {
                            chosen = Some(entry.param.clone());
                        }
                    }
                });
            }
        });
    (hovered, chosen)
}

/// The name and the size of the entry under the pointer.
fn about(snapshot: &Snapshot, entry: &Entry, size: [f64; 3], separator: char) -> String {
    let units = archbuilder_model::spatial::objects(snapshot, archbuilder_model::types::PROJECT)
        .first()
        .map(|p| archbuilder_model::units::UnitSettings::of(&p.values))
        .unwrap_or_default();
    if size == [0.0; 3] {
        return entry.label.clone();
    }
    let size = size.map(|v| units.length_text(v, separator)).join(" × ");
    format!("{}  {size}", entry.label)
}

/// Draws the browser while it is open.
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
                kinds(ui, &mut picker.kind, &say);
                let list = entries(&snapshot, turkish, &picker.search, picker.kind);
                if list.is_empty() {
                    kit::note(ui, &say(&NONE));
                    return;
                }
                ui.set_width(WIDTH);
                let hovered;
                (hovered, chosen) = cards(ui, &snapshot, &list, &mut picker.previews);
                let entry = list.iter().find(|e| Some(&e.param) == hovered.as_ref());
                let text = entry.map_or_else(String::new, |e| {
                    let size = picker.previews.get(&e.param).map_or([0.0; 3], |p| p.1);
                    let separator = archbuilder_model::units::decimal_separator(cx.language);
                    about(&snapshot, e, size, separator)
                });
                kit::note(ui, &text);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_library_family_has_a_picture() {
        for (key, ..) in library::FAMILIES {
            let made = library::definition(key, false).unwrap().unwrap();
            let shown = picture(&made, None, 96).unwrap_or_else(|| panic!("{key}"));
            let painted = shown.pixels.iter().filter(|p| **p != Color32::TRANSPARENT);
            assert!(painted.count() > 32, "{key}");
        }
    }
}
