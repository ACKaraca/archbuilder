//! Two versions of a model in color: after a comparison ([`archbuilder_io::compare`]) what is new
//! and what changed is colored in every view, and what is gone or stood elsewhere is drawn as a
//! ghost. A window lists it all; closing the window ends the comparison. Nothing of it is saved.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use arc_app::shell::{Action, PanelContext};
use arc_base::math::Point3;
use arc_base::{Cancel, Color, Limits, ObjectId, Result, Tolerance};
use arc_doc::{Object, Snapshot};
use arc_gpu::{
    Extraction, LineItem, LinePath, LineStyle, LineWidth, MeshInstance, MeshItem, RenderItem,
};
use arc_ui::egui::{self, Color32, Id, Ui, Vec2};
use arc_ui::{Intent, LineAction};
use archbuilder_io::compare::{self, Before, Difference, Shown};
use archbuilder_io::issue::ISSUE_FROM_COMPARE;
use archbuilder_model::plan::Built;
use archbuilder_model::{spatial, types, units};

use crate::performance_window::{Message, Say};
use crate::properties::kit::{self, Row};
use crate::shortcuts::ui::ZOOM_TO;

const TITLE: Message = Message {
    message_id: "ab-versions-title",
};
const WITH: Message = Message {
    message_id: "ab-versions-with",
};
const SAME: Message = Message {
    message_id: "ab-versions-same",
};
const ADDED: Message = Message {
    message_id: "ab-versions-added",
};
const CHANGED: Message = Message {
    message_id: "ab-versions-changed",
};
const REMOVED: Message = Message {
    message_id: "ab-versions-removed",
};
const OTHER: Message = Message {
    message_id: "ab-versions-other",
};
const RECORD: Message = Message {
    message_id: "ab-versions-record",
};
const HINT: Message = Message {
    message_id: "ab-versions-hint",
};

/// What is new, what changed and what is gone, in sRGB.
const COLORS: [[u8; 4]; 3] = [[52, 168, 83, 255], [245, 158, 30, 255], [220, 50, 42, 255]];
/// How much of a ghost is seen.
const GHOST: f32 = 0.35;
/// The width of its lines in a plan, in pixels.
const GHOST_PX: f32 = 1.6;
/// The most rows of one part of the list.
const MAX_ROWS: usize = 500;

/// The comparison the views were asked to show last, with what they colored for it.
static ASKED: Mutex<(usize, Vec<ObjectId>)> = Mutex::new((0, Vec::new()));

/// Colors of elements, in sRGB.
pub type Colors = BTreeMap<ObjectId, [u8; 4]>;

thread_local! {
    /// The colors of the comparison worked out last.
    static KEPT: RefCell<Option<(usize, Colors)>> = const { RefCell::new(None) };
}

fn shown(snapshot: &Snapshot) -> Option<Arc<Shown>> {
    let project = spatial::project(snapshot)?.id;
    compare::last().filter(|s| s.project == project)
}

/// A number that differs between two comparisons; 0 without one for the document.
pub fn key(snapshot: &Snapshot) -> usize {
    shown(snapshot).map_or(0, |s| Arc::as_ptr(&s) as usize)
}

fn elements(list: &[Difference]) -> impl Iterator<Item = &Difference> {
    list.iter().filter(|d| types::is_element(&d.kind))
}

/// The color of each element that is new or changed.
pub fn colors(snapshot: &Snapshot) -> Colors {
    let Some(shown) = shown(snapshot) else {
        return BTreeMap::new();
    };
    let key = Arc::as_ptr(&shown) as usize;
    KEPT.with_borrow_mut(|kept| {
        if let Some((k, colors)) = kept.as_ref()
            && *k == key
        {
            return colors.clone();
        }
        let added = elements(&shown.found.added).map(|d| (d.element.0, COLORS[0]));
        let changed = elements(&shown.found.changed).map(|d| (d.element.0, COLORS[1]));
        let colors: Colors = added.chain(changed).collect();
        *kept = Some((key, colors.clone()));
        colors
    })
}

/// The objects to draw again when another comparison is shown than before: those it colors and
/// those the last one colored, and the project, which holds the ghosts.
pub fn changed(snapshot: &Snapshot) -> Vec<ObjectId> {
    let key = key(snapshot);
    let Ok(mut asked) = ASKED.lock() else {
        return Vec::new();
    };
    if asked.0 == key {
        return Vec::new();
    }
    let now: Vec<ObjectId> = colors(snapshot).into_keys().collect();
    let mut out = std::mem::replace(&mut asked.1, now.clone());
    asked.0 = key;
    out.extend(now);
    out.extend(spatial::project(snapshot).map(|p| p.id));
    out
}

/// The color of the ghost of `before`.
fn ghost(before: &Before) -> Color {
    Color::from_srgb8(COLORS[if before.stands { 1 } else { 2 }])
}

/// What the 3D views draw for the project: the ghosts of the comparison.
///
/// # Errors
/// None; the signature is that of an extractor.
pub fn extract(snapshot: &Snapshot, object: &Object, cancel: &Cancel) -> Result<Extraction> {
    let mut extraction = Extraction::default();
    // The element being modeled in place is no record yet: it is drawn with the project's.
    crate::in_place::draw(object.id, &mut extraction)?;
    let Some(shown) = shown(snapshot) else {
        return Ok(extraction);
    };
    for before in &shown.before {
        if cancel.is_cancelled() {
            break;
        }
        let color = Color {
            a: GHOST,
            ..ghost(before)
        };
        for mesh in &before.meshes {
            let origin = mesh
                .positions()
                .first()
                .map_or_else(Point3::origin, |p| Point3::new(p.x, p.y, p.z));
            let geometry = extraction.add_geometry(mesh.clone(), origin);
            extraction.items.push(RenderItem::Mesh(MeshItem {
                geometry,
                origin,
                instances: vec![MeshInstance::new(color)],
            }));
        }
    }
    Ok(extraction)
}

/// Adds the edges of the ghosts that stand in the range of the plan `built`.
pub fn draw_plan(snapshot: &Snapshot, built: &Built, extraction: &mut Extraction) {
    let Some(shown) = shown(snapshot) else {
        return;
    };
    let style = LineStyle::round(LineWidth::Screen(GHOST_PX));
    let (bottom, cut, _) = built.range;
    for before in &shown.before {
        for mesh in &before.meshes {
            let (low, high) = mesh
                .positions()
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), p| {
                    (l.min(p.z), h.max(p.z))
                });
            let Some(first) = mesh.positions().first() else {
                continue;
            };
            if low > cut || high < bottom + Tolerance::DEFAULT.linear {
                continue;
            }
            let Ok(edges) = arc_mesh::features::outline_edges(
                mesh,
                arc_gpu::FEATURE_EDGE_ANGLE,
                &Tolerance::DEFAULT,
                &Limits::DEFAULT,
            ) else {
                continue;
            };
            let at = |i: u32| {
                let p = mesh.positions().get(i as usize)?;
                #[allow(clippy::cast_possible_truncation, reason = "near the origin")]
                let near = [(p.x - first.x) as f32, (p.y - first.y) as f32, 0.0];
                Some(near)
            };
            let paths: Vec<LinePath> = edges
                .into_iter()
                .filter_map(|[a, b]| Some([at(a)?, at(b)?]))
                // An upright edge is a point in a plan.
                .filter(|[a, b]| (a[0] - b[0]).hypot(a[1] - b[1]) > 1.0e-4)
                .map(|points| LinePath {
                    points: points.to_vec(),
                    closed: false,
                })
                .collect();
            if !paths.is_empty() {
                extraction.items.push(RenderItem::Lines(LineItem {
                    origin: Point3::new(first.x, first.y, built.level),
                    paths,
                    style,
                    color: ghost(before),
                }));
            }
        }
    }
}

/// The window of the comparison, while there is one for the document of the tab.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    let Some(snapshot) = cx
        .tab
        .and_then(|tab| Some(cx.app.tab(tab).ok()?.document().snapshot()))
    else {
        return;
    };
    let Some(shown) = shown(&snapshot) else {
        return;
    };
    let localize = cx.localize;
    let say = Say {
        message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
        separator: units::decimal_separator(cx.language),
    };
    let row = arc_ui::theme::tokens(ui).metrics.row_height;
    let mut stays = true;
    let mut actions = Vec::new();
    egui::Window::new(say.text(&TITLE))
        .id(Id::unique("ab-versions-window"))
        .open(&mut stays)
        .default_width(row * 14.0)
        .default_height(row * 16.0)
        .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
        .show(ui.ctx(), |ui| {
            let file = std::path::Path::new(&shown.path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            kit::note(ui, &say.with(&WITH, &[("name", file)]));
            let found = &shown.found;
            let parts = [
                (&ADDED, &found.added),
                (&CHANGED, &found.changed),
                (&REMOVED, &found.removed),
            ];
            if parts.iter().all(|(_, list)| list.is_empty()) {
                kit::note(ui, &say.text(&SAME));
                return;
            }
            if ui.button(say.text(&RECORD)).clicked() {
                actions.push(Action::Start(
                    Intent::new(ISSUE_FROM_COMPARE).with("path", shown.path.clone()),
                ));
            }
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (k, (title, list)) in parts.into_iter().enumerate() {
                        part(ui, (title, COLORS[k]), list, k < 2, localize, &mut actions);
                    }
                    let other: usize = parts.iter().map(|(_, l)| l.len()).sum::<usize>()
                        - parts
                            .iter()
                            .map(|(_, l)| elements(l).count())
                            .sum::<usize>();
                    if other > 0 {
                        kit::note(ui, &say.with(&OTHER, &[("count", other.to_string())]));
                    }
                    kit::note(ui, &say.text(&HINT));
                });
        });
    if !stays {
        compare::forget();
    }
    cx.actions.extend(actions);
}

/// One part of the list; the elements that `stand` are gone to by a double click.
fn part(
    ui: &mut Ui,
    (title, [r, g, b, _]): (&Message, [u8; 4]),
    list: &[Difference],
    stand: bool,
    localize: &dyn arc_ui::Localize,
    actions: &mut Vec<Action>,
) {
    let count = elements(list).count();
    if count == 0 {
        return;
    }
    let tint = Color32::from_rgb(r, g, b);
    let label = localize
        .message(title.message_id, &[])
        .unwrap_or_else(|| title.message_id.to_owned());
    let head = Row {
        label: &label,
        icon: Some("compare"),
        tint: Some(tint),
        note: &count.to_string(),
        strong: true,
        ..Row::default()
    };
    let (open, _) = kit::group(ui, title.message_id, head, false, |_| {});
    if !open {
        return;
    }
    for d in elements(list).take(MAX_ROWS) {
        let fields: Vec<String> = d
            .fields
            .iter()
            .take(3)
            .map(|f| crate::properties::label_text(localize, f))
            .collect();
        let row = Row {
            label: &d.name,
            icon: Some(kit::element_icon(&d.kind)),
            tint: Some(tint),
            note: &fields.join(", "),
            depth: 1,
            ..Row::default()
        };
        let response = ui
            .push_id(d.element.0, |ui| kit::row(ui, &row, |_| {}))
            .inner;
        if stand && response.double_clicked() {
            actions.push(Action::Line(LineAction::Invoke(
                Intent::new(ZOOM_TO).with("objects", vec![d.element.0.to_string()]),
            )));
        }
    }
}
