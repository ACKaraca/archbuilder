//! The project browser: the views by kind, the sheets, schedules, systems and families, then the
//! model as a tree: the project, its site, the buildings of the site, the storeys of each building
//! and what stands on each storey, with the doors and windows of each wall under it, the highest
//! storey at the top as in an elevation drawing. A row shows the name the user gave and, muted, its
//! type. Selecting a row runs `archbuilder.object.select`, which selects a storey with its level;
//! renaming a row runs `archbuilder.object.rename`. One filter field narrows every branch.

use std::collections::{BTreeMap, BTreeSet};

use arc_app::application::TabId;
use arc_app::shell::{Action, Panel, PanelContext, ShellAction};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Localize;
use arc_ui::egui::{self, Ui};
use arc_ui::{Intent, matches_filter};
use archbuilder_commands::structure::{OBJECT_RENAME, OBJECT_SELECT, PROJECT_NEW};
use archbuilder_model::model_view::{ModelView, ViewKind};
use archbuilder_model::plan::{BROWSER_GROUPS, GROUP_SETTING, browser_group};
use archbuilder_model::types::{self, BUILDING, SITE};
use archbuilder_model::{spatial, view_settings};

use crate::kept::Kept;
use crate::properties::kit::{self, Row};
use crate::sheet_panel::{Dragged, drop_on_sheet, placed_on};

/// A message of the application.
struct Message {
    message_id: &'static str,
}

const NO_PROJECT: Message = Message {
    message_id: "ab-outliner-no-project",
};
const NO_PROJECT_HINT: Message = Message {
    message_id: "ab-outliner-no-project-hint",
};
const CREATE_PROJECT: Message = Message {
    message_id: "ab-outliner-create-project",
};
const FILTER: Message = Message {
    message_id: "ab-outliner-filter",
};
const FILTER_CLEAR: Message = Message {
    message_id: "ab-outliner-filter-clear",
};
const VIEWS: Message = Message {
    message_id: "ab-outliner-views",
};
const VIEWS_3D: Message = Message {
    message_id: "ab-outliner-views-3d",
};
const PLANS: Message = Message {
    message_id: "ab-outliner-plans",
};
const SECTIONS: Message = Message {
    message_id: "ab-outliner-sections",
};
const ELEVATIONS: Message = Message {
    message_id: "ab-outliner-elevations",
};
const SCHEDULES: Message = Message {
    message_id: "ab-outliner-schedules",
};
const SETS: Message = Message {
    message_id: "ab-browser-sets",
};
const SET_DRAW: Message = Message {
    message_id: "ab-browser-set-draw",
};
const SET_ADD: Message = Message {
    message_id: "ab-browser-set-add",
};
const SET_REMOVE: Message = Message {
    message_id: "ab-browser-set-remove",
};
const SET_DELETE: Message = Message {
    message_id: "ab-browser-set-delete",
};
const SYSTEMS: Message = Message {
    message_id: "ab-group-systems",
};
const FAMILIES: Message = Message {
    message_id: "ab-group-families",
};
const VIEW_3D: Message = Message {
    message_id: "ab-outliner-view-3d",
};
const VIEW_OPEN: Message = Message {
    message_id: "ab-view-open",
};
const VIEW_RANGE: Message = Message {
    message_id: "ab-view-plan-range",
};
const VIEW_DUPLICATE: Message = Message {
    message_id: "ab-view-duplicate",
};
const VIEW_RENAME: Message = Message {
    message_id: "ab-view-rename",
};
const VIEW_PLACE: Message = Message {
    message_id: "ab-view-place-on-sheet",
};
const VIEW_DELETE: Message = Message {
    message_id: "ab-view-delete",
};

const MOVE_GROUP: Message = Message {
    message_id: "ab-browser-group-move",
};
const NEW_GROUP: Message = Message {
    message_id: "ab-browser-group-new",
};
const RENAME_GROUP: Message = Message {
    message_id: "ab-browser-group-rename",
};
const NOT_ON_SHEET: Message = Message {
    message_id: "ab-browser-not-on-sheet",
};
/// The labels of [`BROWSER_GROUPS`], in their order.
const GROUP_LABELS: [Message; 6] = [
    Message {
        message_id: "ab-browser-group-architecture",
    },
    Message {
        message_id: "ab-browser-group-structure",
    },
    Message {
        message_id: "ab-browser-group-mechanical",
    },
    Message {
        message_id: "ab-browser-group-electrical",
    },
    Message {
        message_id: "ab-browser-group-plumbing",
    },
    Message {
        message_id: "ab-browser-group-coordination",
    },
];

/// What a group of the browser is called.
fn group_label(localize: &dyn Localize, group: &str) -> String {
    BROWSER_GROUPS
        .iter()
        .position(|g| *g == group)
        .and_then(|i| GROUP_LABELS.get(i))
        .map_or_else(|| group.to_owned(), |m| say(localize, m))
}

/// The group a typed name stands for: a built-in one when it is its name.
fn typed_group(localize: &dyn Localize, name: &str) -> String {
    BROWSER_GROUPS
        .iter()
        .find(|g| {
            g.eq_ignore_ascii_case(name)
                || archbuilder_model::names::same(&group_label(localize, g), name)
        })
        .map_or_else(|| name.to_owned(), |g| (*g).to_owned())
}

/// The groups there are to move to: the built-in ones, then those typed, by name.
fn groups(snapshot: &Snapshot) -> Vec<String> {
    let custom: BTreeSet<String> = all_views(snapshot)
        .filter_map(|v| view_settings::of_view(snapshot, v, GROUP_SETTING))
        .filter(|g| !BROWSER_GROUPS.contains(&g.as_str()))
        .collect();
    BROWSER_GROUPS
        .iter()
        .map(|g| (*g).to_owned())
        .chain(custom)
        .collect()
}

fn all_views(snapshot: &Snapshot) -> impl Iterator<Item = ObjectId> {
    let plans = archbuilder_model::view::all(snapshot).into_iter();
    let models = archbuilder_model::model_view::all(snapshot).into_iter();
    plans.chain(models).map(|v| v.id)
}

fn move_to(views: Vec<ObjectId>, group: &str) -> Action {
    Action::Intent(
        Intent::new(archbuilder_commands::view::VIEW_SET_GROUP)
            .with("views", arc_ui::object_list(&views))
            .with("group", group),
    )
}

/// The square that says whether a view or schedule is on a sheet: filled when it is.
fn mark(ui: &mut Ui, localize: &dyn Localize, on: Option<&Vec<String>>) {
    let t = arc_ui::theme::tokens(ui);
    let side = t.metrics.icon * 0.6;
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::hover());
    let color = if on.is_some() {
        t.colors.accent
    } else {
        t.colors.text_muted
    };
    if on.is_some() {
        ui.painter().rect_filled(rect, 1.0, color);
    }
    let stroke = egui::Stroke::new(1.0, color);
    ui.painter()
        .rect_stroke(rect, 1.0, stroke, egui::StrokeKind::Inside);
    let said = match on {
        Some(_) => crate::sheet_panel::marked(localize, "", on)
            .trim()
            .to_owned(),
        None => say(localize, &NOT_ON_SHEET),
    };
    response.on_hover_text(said);
}

/// The submenu that puts `dragged` on a sheet.
fn sheet_menu(ui: &mut Ui, cx: &mut PanelContext<'_>, snapshot: &Snapshot, dragged: Dragged) {
    ui.menu_button(say(cx.localize, &VIEW_PLACE), |ui| {
        for s in archbuilder_model::sheet::sheets(snapshot) {
            let label = archbuilder_model::sheet::Sheet::from_values(&s.values)
                .map(|p| p.label())
                .unwrap_or_default();
            if ui.button(label).clicked() {
                drop_on_sheet(ui.ctx(), cx, snapshot, s.id, dragged, None);
                ui.close();
            }
        }
    });
}

/// Makes `row` one that can be dragged onto a sheet or a group.
fn draggable(row: &egui::Response, dragged: Dragged) {
    row.interact(egui::Sense::click_and_drag())
        .dnd_set_drag_payload(dragged);
}

/// A name being typed for a group of the browser.
enum Grouping {
    /// The new group of a view.
    New(ObjectId, String),
    /// The new name of a group.
    /// The branch it was asked in (a group may stand in several), the group and the text.
    Rename(&'static str, String, String),
}

fn say(localize: &dyn Localize, message: &Message) -> String {
    localize
        .message(message.message_id, &[])
        .unwrap_or_else(|| message.message_id.to_owned())
}

fn name(object: &arc_doc::Object) -> String {
    types::text(&object.values, 0)
        .unwrap_or_default()
        .to_owned()
}

/// A row of the model tree.
struct Node {
    /// The name, which a rename starts from.
    name: String,
    /// What the row says before the name: the number of a room.
    number: String,
    /// The name of its type.
    note: String,
    icon: &'static str,
}

impl Node {
    fn of(snapshot: &Snapshot, object: &arc_doc::Object, key: &str) -> Self {
        Self {
            name: name(object),
            number: String::new(),
            note: archbuilder_model::element_type::type_of_object(snapshot, object)
                .map(|(_, t)| archbuilder_model::element_type::name(&t).to_owned())
                .unwrap_or_default(),
            icon: kit::element_icon(key),
        }
    }

    fn label(&self) -> String {
        format!("{} {}", self.number, self.name).trim().to_owned()
    }
}

/// What stands on a storey, in the order the tree lists it: rooms come last.
const ON_STOREY: [&str; 22] = [
    types::WALL,
    types::FLOOR,
    types::STAIR,
    types::ROOF,
    types::RAILING,
    types::RAMP,
    types::ROOF_EXTRUSION,
    types::CEILING,
    types::SHAFT,
    types::ELEVATOR,
    types::COLUMN,
    types::BEAM,
    types::FOUNDATION,
    types::BEAM_SYSTEM,
    types::TRUSS,
    types::REBAR,
    types::MASS,
    types::CONNECTION,
    types::SEPARATION,
    types::AREA,
    types::COMPONENT,
    types::RUN,
];

/// The model tree of one snapshot: every node, and the children of each in display order.
#[derive(Default)]
struct Structure {
    nodes: BTreeMap<ObjectId, Node>,
    children: BTreeMap<Option<ObjectId>, Vec<ObjectId>>,
}

impl Structure {
    fn new(snapshot: &Snapshot) -> Self {
        let mut out = Self::default();
        let Some(project) = spatial::project(snapshot) else {
            return out;
        };
        out.add(
            None,
            vec![(project.id, Node::of(snapshot, &project, types::PROJECT))],
        );
        out.of_kinds(snapshot, project.id, &[SITE]);
        for site in out.under(Some(project.id)) {
            // The buildings keep the order of the document.
            let buildings = spatial::children(snapshot, BUILDING, site);
            let rows = buildings
                .iter()
                .map(|b| (b.id, Node::of(snapshot, b, BUILDING)));
            out.add(Some(site), rows.collect());
            let around = [
                types::TERRAIN,
                types::PAD,
                types::PROPERTY_LINE,
                types::SITE_REGION,
                types::LINK,
                types::UNDERLAY,
            ];
            out.of_kinds(snapshot, site, &around);
            for building in buildings {
                // `storeys` lists from the lowest level up; the tree lists the highest first.
                let storeys = spatial::storeys(snapshot, building.id);
                let rows = storeys.iter().rev();
                let rows =
                    rows.map(|s| (s.storey.id, Node::of(snapshot, &s.storey, types::STOREY)));
                out.add(Some(building.id), rows.collect());
                // The grids and reference planes of the building follow its storeys.
                for key in [types::GRID, types::REFERENCE_PLANE] {
                    let datums = spatial::children(snapshot, key, building.id);
                    let rows = datums.iter().map(|d| (d.id, Node::of(snapshot, d, key)));
                    out.add(Some(building.id), rows.collect());
                }
                for storey in storeys {
                    out.storey(snapshot, storey.storey.id);
                }
            }
        }
        out
    }

    fn storey(&mut self, snapshot: &Snapshot, storey: ObjectId) {
        self.of_kinds(snapshot, storey, &ON_STOREY);
        for host in self.under(Some(storey)) {
            // The doors and windows of a wall, by distance along it.
            let wall = spatial::type_of(snapshot, host).as_deref() == Some(types::WALL);
            let inserts = wall.then(|| archbuilder_model::insert::hosted(snapshot, host));
            let inserts = inserts.unwrap_or_default();
            let rows = inserts.iter().map(|(o, _)| {
                let key = spatial::type_of(snapshot, o.id).unwrap_or_default();
                (o.id, Node::of(snapshot, o, &key))
            });
            self.add(Some(host), rows.collect());
            // What cuts, edges or stands on a floor, a roof or a ceiling.
            for key in [
                types::VERTICAL_OPENING,
                types::FLOOR_EDGE,
                types::DORMER,
                types::ROOF_EDGE,
            ] {
                let parts = spatial::children(snapshot, key, host);
                let rows = parts.iter().map(|p| (p.id, Node::of(snapshot, p, key)));
                self.add(Some(host), rows.collect());
            }
        }
        let number = |r: &arc_doc::Object| {
            types::text(&r.values, types::room::NUMBER)
                .unwrap_or_default()
                .to_owned()
        };
        let mut rooms = spatial::children(snapshot, types::ROOM, storey);
        rooms.sort_by_key(|r| (number(r).len(), number(r)));
        let rows = rooms.iter().map(|r| {
            let node = Node {
                number: number(r),
                ..Node::of(snapshot, r, types::ROOM)
            };
            (r.id, node)
        });
        self.add(Some(storey), rows.collect());
    }

    /// The children of `parent` of each kind in `keys`, "Wall 2" before "Wall 10": by length of
    /// the name, then by name.
    fn of_kinds(&mut self, snapshot: &Snapshot, parent: ObjectId, keys: &[&str]) {
        for key in keys {
            let mut rows: Vec<_> = spatial::children(snapshot, key, parent)
                .iter()
                .map(|o| (o.id, Node::of(snapshot, o, key)))
                .collect();
            rows.sort_by(|(_, a), (_, b)| {
                (a.name.len(), &a.name, &a.note).cmp(&(b.name.len(), &b.name, &b.note))
            });
            self.add(Some(parent), rows);
        }
    }

    fn add(&mut self, parent: Option<ObjectId>, rows: Vec<(ObjectId, Node)>) {
        if rows.is_empty() {
            return;
        }
        let ids = rows.iter().map(|(id, _)| *id);
        self.children.entry(parent).or_default().extend(ids);
        self.nodes.extend(rows);
    }

    fn under(&self, parent: Option<ObjectId>) -> Vec<ObjectId> {
        self.children.get(&parent).cloned().unwrap_or_default()
    }

    /// The rows to show with their levels: those under an open node; with a filter, those that
    /// match it by name or type and the nodes above them.
    fn rows(
        &self,
        closed: &BTreeSet<ObjectId>,
        filter: &str,
        language: &str,
    ) -> Vec<(ObjectId, u8)> {
        let mut out = Vec::new();
        self.walk(None, 0, &mut out, &|id| {
            if filter.is_empty() {
                return (true, !closed.contains(&id));
            }
            let hit = self.nodes.get(&id).is_some_and(|n| {
                let text = format!("{} {}", n.label(), n.note);
                matches_filter(&text, filter, language)
            });
            (hit, true)
        });
        out
    }

    /// Adds the rows under `parent`; whether there is one. `judge` says of a node whether it is a
    /// row by itself and whether what is under it is looked at.
    fn walk(
        &self,
        parent: Option<ObjectId>,
        depth: u8,
        out: &mut Vec<(ObjectId, u8)>,
        judge: &dyn Fn(ObjectId) -> (bool, bool),
    ) -> bool {
        let mut any = false;
        for id in self.children.get(&parent).into_iter().flatten() {
            let (own, inside) = judge(*id);
            let at = out.len();
            out.push((*id, depth));
            // The levels of the document are few: a project, a site, a building, a storey, a host.
            let below = inside && depth < 16 && self.walk(Some(*id), depth + 1, out, judge);
            if own || below {
                any = true;
            } else {
                out.truncate(at);
            }
        }
        any
    }
}

/// The rows shown and what they were made for.
type Listed = ((BTreeSet<ObjectId>, String, String), Vec<(ObjectId, u8)>);

/// The outliner panel.
#[derive(Default)]
pub struct OutlinerPanel {
    /// The text typed in the filter field.
    filter: String,
    /// The model tree of the snapshot it was made from.
    model: Option<(Snapshot, Structure)>,
    /// The rows of that tree, with the closed nodes, the filter and the language they are for.
    rows: Option<Listed>,
    /// The nodes the user closed: the tree starts open.
    closed: BTreeSet<ObjectId>,
    /// The row a range of rows is chosen from.
    anchor: Option<ObjectId>,
    /// The object being renamed, with the text typed so far.
    renaming: Option<(ObjectId, String)>,
    /// The group name being typed.
    grouping: Option<Grouping>,
    /// The Sheets branch.
    sheets: crate::sheet_panel::SheetsBranch,
}

/// The field of a row being renamed, at the level `depth`. Whether the keyboard left it.
fn rename_field(ui: &mut Ui, depth: u8, text: &mut String) -> bool {
    let m = arc_ui::theme::tokens(ui).metrics;
    ui.horizontal(|ui| {
        ui.add_space(m.padding_x + f32::from(depth) * m.indent);
        let edit = ui.add(kit::edit(text).desired_width(f32::INFINITY));
        let left = edit.lost_focus();
        if !left && !edit.has_focus() {
            edit.request_focus();
        }
        left
    })
    .inner
}

/// The branch of the browser a view belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Branch {
    ThreeD,
    Plan,
    Section,
    Elevation,
}

/// A view of the browser: its record (or the storey of a default plan view), whether it is a
/// record, and its branch.
type ViewRow = (std::sync::Arc<arc_doc::Object>, bool, Branch);

/// Makes `view` (the default 3D view for none) the view of the viewport. The controller carries
/// the switch out; it is no command of the document, so the history does not list it.
fn open_view(view: Option<ObjectId>) -> Action {
    Action::Line(arc_ui::LineAction::Invoke(
        Intent::new(crate::shortcuts::ui::OPEN_VIEW).with(
            "view",
            view.map_or_else(|| "3d".to_owned(), |i| i.to_string()),
        ),
    ))
}

const BRANCHES: [(Branch, Message, &str); 4] = [
    (Branch::ThreeD, VIEWS_3D, "view-3d"),
    (Branch::Plan, PLANS, "plan-view"),
    (Branch::Section, SECTIONS, "view-section"),
    (Branch::Elevation, ELEVATIONS, "view-elevation"),
];

impl OutlinerPanel {
    /// The Views branch: the 3D view, the plan views and the model views (saved 3D views,
    /// sections, elevations). Plans stand in groups by discipline; other views do when they are
    /// moved into one. A click, a double click or Open makes a view the view of the viewport; the
    /// property grid shows the settings of the open plan view while nothing is selected.
    #[allow(clippy::too_many_lines, reason = "the branches and their groups")]
    fn views(
        &mut self,
        ui: &mut Ui,
        cx: &mut PanelContext<'_>,
        tab: TabId,
        snapshot: &Snapshot,
        placed: &BTreeMap<ObjectId, Vec<String>>,
    ) {
        use crate::shortcuts::ui as cmd;
        let current = crate::plan_state::current_in(tab, snapshot)
            .or_else(|| crate::plan_state::model_in(tab, snapshot));
        let filter = self.filter.trim().to_owned();
        let matching = |text: &str| matches_filter(text, &filter, cx.language);
        // A storey without a view (a document from before plan views) is listed by its
        // name: its default view, which the document does not hold. Duplicate and rename
        // work on it (they make its view in the same step); delete does not.
        let defaults = spatial::objects(snapshot, archbuilder_model::types::STOREY)
            .into_iter()
            .filter(|s| archbuilder_model::view::of_storey(snapshot, s.id).is_empty())
            .take(archbuilder_model::view::MAX_VIEWS)
            .map(|s| (s, false, Branch::Plan));
        let plans = archbuilder_model::view::all(snapshot).into_iter();
        let models = archbuilder_model::model_view::all(snapshot).into_iter();
        // The plan views, then the saved 3D views, sections and elevations.
        let rows: Vec<ViewRow> = defaults
            .chain(plans.map(|v| (v, true, Branch::Plan)))
            .chain(models.map(|v| {
                let branch = match ModelView::from_values(&v.values).map(|m| m.kind) {
                    Some(ViewKind::Section) => Branch::Section,
                    Some(ViewKind::Elevation) => Branch::Elevation,
                    _ => Branch::ThreeD,
                };
                (v, true, branch)
            }))
            .filter(|(v, ..)| matching(&name(v)))
            .collect();
        let whole = say(cx.localize, &VIEW_3D);
        let whole = matching(&whole).then_some(whole);
        let count = rows.len() + usize::from(whole.is_some());
        if count == 0 {
            return;
        }
        let forced = !filter.is_empty();
        let head = Row {
            label: &say(cx.localize, &VIEWS),
            note: &count.to_string(),
            strong: true,
            tree: true,
            ..Row::default()
        };
        if !kit::group(ui, "views", head, forced, |_| {}).0 {
            return;
        }
        for (branch, message, icon) in &BRANCHES {
            let first = whole.as_ref().filter(|_| *branch == Branch::ThreeD);
            let inside = rows.iter().filter(|(.., b)| b == branch);
            let count = inside.clone().count() + usize::from(first.is_some());
            if count == 0 {
                continue;
            }
            let head = Row {
                label: &say(cx.localize, message),
                note: &count.to_string(),
                depth: 1,
                tree: true,
                ..Row::default()
            };
            if !kit::group(ui, message.message_id, head, forced, |_| {}).0 {
                continue;
            }
            if let Some(label) = first {
                let on = current.is_none();
                let row = Row {
                    label,
                    icon: Some(icon),
                    tint: on.then_some(cx.colors.accent),
                    depth: 3,
                    selected: on,
                    strong: on,
                    tree_item: true,
                    ..Row::default()
                };
                let r = kit::row(ui, &row, |ui| mark(ui, cx.localize, None));
                draggable(&r, Dragged::Default3d);
                if r.clicked() || r.double_clicked() {
                    cx.actions.push(open_view(None));
                }
                r.context_menu(|ui| {
                    if ui.button(say(cx.localize, &VIEW_OPEN)).clicked() {
                        cx.actions.push(open_view(None));
                        ui.close();
                    }
                    if ui.button(say(cx.localize, &VIEW_DUPLICATE)).clicked() {
                        // The camera shown is that of the default view only while it is open.
                        cx.actions.push(Action::Line(arc_ui::LineAction::Invoke(
                            Intent::new(cmd::DUPLICATE_DEFAULT_3D).with("shown", current.is_none()),
                        )));
                        ui.close();
                    }
                    sheet_menu(ui, cx, snapshot, Dragged::Default3d);
                });
            }
            // Plans always stand in a group; the other views when they were moved into one.
            let mut grouped: BTreeMap<String, Vec<&ViewRow>> = BTreeMap::new();
            for view in inside {
                let id = view.0.id;
                if *branch == Branch::Plan
                    || view_settings::of_view(snapshot, id, GROUP_SETTING).is_some()
                {
                    let group = browser_group(snapshot, id);
                    grouped.entry(group).or_default().push(view);
                } else {
                    self.view_row(ui, cx, snapshot, view, (icon, current), placed);
                }
            }
            let order = |g: &str| {
                let at = BROWSER_GROUPS.iter().position(|b| *b == g);
                (at.unwrap_or(BROWSER_GROUPS.len()), g.to_owned())
            };
            let mut grouped: Vec<_> = grouped.into_iter().collect();
            grouped.sort_by_key(|(g, _)| order(g));
            for (group, members) in grouped {
                let label = group_label(cx.localize, &group);
                let head = Row {
                    label: &label,
                    note: &members.len().to_string(),
                    depth: 2,
                    tree: true,
                    ..Row::default()
                };
                let salt = format!("{}-{group}", message.message_id);
                let (open, r) = kit::group(ui, &salt, head, forced, |_| {});
                if r.dnd_hover_payload::<Dragged>().is_some() {
                    let stroke = egui::Stroke::new(2.0, cx.colors.accent);
                    ui.painter()
                        .rect_stroke(r.rect, 0.0, stroke, egui::StrokeKind::Inside);
                }
                if let Some(dragged) = r.dnd_release_payload::<Dragged>()
                    && let Dragged::View(view) = *dragged
                {
                    cx.actions.push(move_to(vec![view], &group));
                }
                if !BROWSER_GROUPS.contains(&group.as_str()) {
                    r.context_menu(|ui| {
                        if ui.button(say(cx.localize, &RENAME_GROUP)).clicked() {
                            self.grouping = Some(Grouping::Rename(
                                message.message_id,
                                group.clone(),
                                group.clone(),
                            ));
                            ui.close();
                        }
                    });
                }
                if let Some(Grouping::Rename(branch, from, text)) = self.grouping.as_mut()
                    && *branch == message.message_id
                    && *from == group
                    && rename_field(ui, 2, text)
                {
                    let typed = text.trim();
                    if ui.input(|i| i.key_pressed(egui::Key::Enter)) && !typed.is_empty() {
                        let views = all_views(snapshot)
                            .filter(|v| {
                                view_settings::of_view(snapshot, *v, GROUP_SETTING).as_ref()
                                    == Some(from)
                            })
                            .collect();
                        cx.actions
                            .push(move_to(views, &typed_group(cx.localize, typed)));
                    }
                    self.grouping = None;
                }
                if open {
                    for view in members {
                        self.view_row(ui, cx, snapshot, view, (icon, current), placed);
                    }
                }
            }
        }
    }

    /// One view of the Views branch with its menu.
    fn view_row(
        &mut self,
        ui: &mut Ui,
        cx: &mut PanelContext<'_>,
        snapshot: &Snapshot,
        (v, real, branch): &ViewRow,
        (icon, current): (&str, Option<ObjectId>),
        placed: &BTreeMap<ObjectId, Vec<String>>,
    ) {
        use archbuilder_commands::view as vc;
        let name = name(v);
        let (v_id, real_row) = (v.id, *real);
        let opening = || {
            if real_row {
                open_view(Some(v_id))
            } else {
                Action::Line(arc_ui::LineAction::Invoke(
                    Intent::new(crate::shortcuts::ui::OPEN_VIEW).with("storey", v_id.to_string()),
                ))
            }
        };
        if let Some((id, text)) = self.renaming.as_mut()
            && *id == v.id
        {
            if rename_field(ui, 3, text) {
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    cx.actions.push(Action::Intent(
                        Intent::new(vc::VIEW_RENAME)
                            .with("view", v.id.to_string())
                            .with("name", text.trim()),
                    ));
                }
                self.renaming = None;
            }
            return;
        }
        let on = current == Some(v.id);
        let row = Row {
            label: &name,
            icon: Some(icon),
            tint: on.then_some(cx.colors.accent),
            depth: 3,
            selected: on,
            strong: on,
            tree_item: true,
            ..Row::default()
        };
        let r = kit::row(ui, &row, |ui| mark(ui, cx.localize, placed.get(&v.id)));
        draggable(&r, Dragged::View(v.id));
        if r.clicked() || r.double_clicked() {
            cx.actions.push(opening());
        }
        r.context_menu(|ui| {
            let id = v.id.to_string();
            if ui.button(say(cx.localize, &VIEW_OPEN)).clicked() {
                cx.actions.push(opening());
                ui.close();
            }
            if ui.button(say(cx.localize, &VIEW_DUPLICATE)).clicked() {
                cx.actions.push(Action::Intent(
                    Intent::new(vc::VIEW_DUPLICATE).with("view", id.clone()),
                ));
                ui.close();
            }
            if ui.button(say(cx.localize, &VIEW_RENAME)).clicked() {
                self.renaming = Some((v.id, name.clone()));
                ui.close();
            }
            if *branch == Branch::Plan && ui.button(say(cx.localize, &VIEW_RANGE)).clicked() {
                cx.actions.push(Action::Intent(
                    Intent::new(crate::shortcuts::ui::PLAN_RANGE).with("view", id.clone()),
                ));
                ui.close();
            }
            sheet_menu(ui, cx, snapshot, Dragged::View(v.id));
            ui.menu_button(say(cx.localize, &MOVE_GROUP), |ui| {
                for group in groups(snapshot) {
                    if ui.button(group_label(cx.localize, &group)).clicked() {
                        cx.actions.push(move_to(vec![v.id], &group));
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button(say(cx.localize, &NEW_GROUP)).clicked() {
                    self.grouping = Some(Grouping::New(v.id, String::new()));
                    ui.close();
                }
            });
            // The last view of a storey stays; a default view is none to delete.
            if *real && ui.button(say(cx.localize, &VIEW_DELETE)).clicked() {
                cx.actions.push(Action::Intent(
                    Intent::new(vc::VIEW_DELETE).with("view", id),
                ));
                ui.close();
            }
        });
        if let Some(Grouping::New(of, text)) = self.grouping.as_mut()
            && *of == v.id
            && rename_field(ui, 3, text)
        {
            let typed = text.trim();
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) && !typed.is_empty() {
                let group = typed_group(cx.localize, typed);
                cx.actions.push(move_to(vec![v.id], &group));
            }
            self.grouping = None;
        }
    }

    /// The Schedules branch: a click selects the schedule and brings the schedule panel to the
    /// front; a drag puts it on a sheet.
    fn schedules(
        &mut self,
        ui: &mut Ui,
        cx: &mut PanelContext<'_>,
        snapshot: &Snapshot,
        placed: &BTreeMap<ObjectId, Vec<String>>,
    ) {
        use archbuilder_commands::schedules as sc;
        let filter = self.filter.trim();
        let mut rows = archbuilder_model::schedule::all(snapshot);
        rows.retain(|s| matches_filter(&s.name, filter, cx.language));
        if rows.is_empty() {
            return;
        }
        let head = Row {
            label: &say(cx.localize, &SCHEDULES),
            note: &rows.len().to_string(),
            strong: true,
            tree: true,
            ..Row::default()
        };
        if !kit::group(ui, SCHEDULES.message_id, head, !filter.is_empty(), |_| {}).0 {
            return;
        }
        let selected = cx.view.as_deref().map(|v| v.selection().to_vec());
        for schedule in rows {
            let id = schedule.id;
            if let Some((renamed, text)) = self.renaming.as_mut()
                && *renamed == id
            {
                if rename_field(ui, 2, text) {
                    if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        cx.actions.push(Action::Intent(
                            Intent::new(sc::SCHEDULE_UPDATE)
                                .with("schedule", id.to_string())
                                .with("name", text.trim()),
                        ));
                    }
                    self.renaming = None;
                }
                continue;
            }
            let row = Row {
                label: &schedule.name,
                icon: Some("schedule"),
                depth: 2,
                selected: selected.as_ref().is_some_and(|s| s.contains(&id)),
                tree_item: true,
                ..Row::default()
            };
            let r = kit::row(ui, &row, |ui| mark(ui, cx.localize, placed.get(&id)));
            draggable(&r, Dragged::Schedule(id));
            let open = |cx: &mut PanelContext<'_>| {
                cx.actions.push(Action::Intent(
                    Intent::new(OBJECT_SELECT).with("objects", vec![id.to_string()]),
                ));
                cx.actions.push(Action::Shell(ShellAction::ShowPanel(
                    crate::SCHEDULES.to_owned(),
                )));
            };
            if r.clicked() {
                open(cx);
            }
            r.context_menu(|ui| {
                if ui.button(say(cx.localize, &VIEW_OPEN)).clicked() {
                    open(cx);
                    ui.close();
                }
                if ui.button(say(cx.localize, &VIEW_RENAME)).clicked() {
                    self.renaming = Some((id, schedule.name.clone()));
                    ui.close();
                }
                sheet_menu(ui, cx, snapshot, Dragged::Schedule(id));
                if ui.button(say(cx.localize, &VIEW_DELETE)).clicked() {
                    cx.actions.push(Action::Intent(
                        Intent::new(sc::SCHEDULE_DELETE).with("schedule", id.to_string()),
                    ));
                    ui.close();
                }
            });
        }
    }

    /// The Selection sets branch: a click selects the members; the menu draws the set and changes
    /// what is in it.
    fn sets(&self, ui: &mut Ui, cx: &mut PanelContext<'_>, snapshot: &Snapshot) {
        use archbuilder_commands::selection as sc;
        let filter = self.filter.trim();
        let sets: Vec<_> = archbuilder_model::selection::all(snapshot)
            .into_iter()
            .map(|s| {
                let name = types::text(&s.values, 0).unwrap_or_default().to_owned();
                (
                    s.id,
                    name,
                    archbuilder_model::selection::members(&s.values).len(),
                )
            })
            .filter(|(_, name, _)| matches_filter(name, filter, cx.language))
            .collect();
        if sets.is_empty() {
            return;
        }
        let head = Row {
            label: &say(cx.localize, &SETS),
            note: &sets.len().to_string(),
            strong: true,
            tree: true,
            ..Row::default()
        };
        if !kit::group(ui, SETS.message_id, head, !filter.is_empty(), |_| {}).0 {
            return;
        }
        let selection: Vec<String> = cx.view.as_deref().map_or_else(Vec::new, |v| {
            let ids = v.selection().iter();
            ids.map(ToString::to_string).collect()
        });
        for (id, name, count) in sets {
            let row = Row {
                label: &name,
                note: &count.to_string(),
                icon: Some("set"),
                depth: 2,
                tree_item: true,
                ..Row::default()
            };
            let r = kit::row(ui, &row, |_| {});
            let of_set = |command: &str| Intent::new(command).with("set", id.to_string());
            if r.clicked() {
                cx.actions.push(Action::Intent(of_set(sc::SET_SELECT)));
            }
            r.context_menu(|ui| {
                let changes = !selection.is_empty();
                for (label, intent, enabled) in [
                    (
                        &SET_DRAW,
                        of_set(archbuilder_commands::set_drawings::SET_DRAW),
                        count > 0,
                    ),
                    (
                        &SET_ADD,
                        of_set(sc::SET_UPDATE).with("add", selection.clone()),
                        changes,
                    ),
                    (
                        &SET_REMOVE,
                        of_set(sc::SET_UPDATE).with("remove", selection.clone()),
                        changes,
                    ),
                    (&SET_DELETE, of_set(sc::SET_DELETE), true),
                ] {
                    let button = egui::Button::new(say(cx.localize, label));
                    if ui.add_enabled(enabled, button).clicked() {
                        cx.actions.push(Action::Intent(intent));
                        ui.close();
                    }
                }
            });
        }
    }

    /// The Systems branch: a click selects the runs of the system.
    fn systems(&self, ui: &mut Ui, cx: &mut PanelContext<'_>, snapshot: &Snapshot) {
        static ROWS: Kept<(), Vec<(String, Vec<String>)>> = Kept::new();
        let rows = ROWS.get(snapshot, (), || {
            let runs = archbuilder_model::run::all(snapshot);
            let row = |system: archbuilder_model::run::System| {
                let members = runs
                    .iter()
                    .filter(|d| d.run.system == Some(system.id))
                    .map(|d| d.id.to_string())
                    .collect();
                (system.name, members)
            };
            let systems = spatial::objects(snapshot, archbuilder_model::types::SYSTEM);
            let systems = systems
                .iter()
                .filter_map(|o| archbuilder_model::run::System::of(o));
            Some(std::sync::Arc::new(systems.map(row).collect()))
        });
        let rows = rows.iter().flat_map(|rows| rows.iter().cloned());
        let rows = rows.map(|(name, members)| (name, members.len().to_string(), false, members));
        self.branch(ui, cx, &SYSTEMS, "system", rows.collect());
    }

    /// The Families branch: a click selects the family, which the family editor then opens.
    fn families(&self, ui: &mut Ui, cx: &mut PanelContext<'_>, snapshot: &Snapshot) {
        let selected = cx.view.as_deref().map(|v| v.selection().to_vec());
        let families = archbuilder_model::family::loaded::families(snapshot).into_iter();
        let rows = families.map(|f| {
            let on = selected.as_ref().is_some_and(|sel| sel.contains(&f.record));
            let version = f.version.to_string();
            (f.name, version, on, vec![f.record.to_string()])
        });
        self.branch(ui, cx, &FAMILIES, "component", rows.collect());
    }

    /// A branch of rows (name, note, whether it is selected and what a click selects).
    fn branch(
        &self,
        ui: &mut Ui,
        cx: &mut PanelContext<'_>,
        title: &Message,
        icon: &str,
        mut rows: Vec<(String, String, bool, Vec<String>)>,
    ) {
        let filter = self.filter.trim();
        rows.retain(|(name, ..)| matches_filter(name, filter, cx.language));
        if rows.is_empty() {
            return;
        }
        let head = Row {
            label: &say(cx.localize, title),
            note: &rows.len().to_string(),
            strong: true,
            tree: true,
            ..Row::default()
        };
        if !kit::group(ui, title.message_id, head, !filter.is_empty(), |_| {}).0 {
            return;
        }
        for (label, note, selected, objects) in rows {
            let row = Row {
                label: &label,
                note: &note,
                icon: Some(icon),
                depth: 2,
                selected,
                tree_item: true,
                ..Row::default()
            };
            if kit::row(ui, &row, |_| {}).clicked() && !objects.is_empty() {
                cx.actions.push(Action::Intent(
                    Intent::new(OBJECT_SELECT).with("objects", objects),
                ));
            }
        }
    }

    /// The model tree; only the rows in sight are drawn.
    #[allow(
        clippy::too_many_lines,
        reason = "one row with its keys and its rename"
    )]
    fn model(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>, snapshot: &Snapshot) {
        let model = match &self.model {
            Some((of, model)) if of.ptr_eq(snapshot) => model,
            _ => {
                let model = Structure::new(snapshot);
                self.rows = None;
                &self.model.insert((snapshot.clone(), model)).1
            }
        };
        let filter = self.filter.trim();
        // Kept: the filter reads the text of every element of the project.
        let current = self
            .rows
            .take_if(|((closed, text, language), _)| {
                *closed == self.closed && text == filter && language == cx.language
            })
            .unwrap_or_else(|| {
                (
                    (
                        self.closed.clone(),
                        filter.to_owned(),
                        cx.language.to_owned(),
                    ),
                    model.rows(&self.closed, filter, cx.language),
                )
            });
        let rows = &self.rows.insert(current).1;
        let selection = cx
            .view
            .as_deref()
            .map(|v| v.selection())
            .unwrap_or_default();
        let height = ui.spacing().interact_size.y;
        let (top, clip) = (ui.cursor().top(), ui.clip_rect());
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "rows above and in the panel"
        )]
        let above = |y: f32| ((y - top) / height).max(0.0) as usize;
        let first = above(clip.top()).min(rows.len());
        let last = (above(clip.bottom()) + 1).clamp(first, rows.len());
        #[expect(clippy::cast_precision_loss, reason = "heights in points")]
        let space = |rows: usize| rows as f32 * height;
        ui.add_space(space(first));
        let mut intent = None;
        let mut turn = None;
        for (id, depth) in &rows[first..last] {
            let Some(node) = model.nodes.get(id) else {
                continue;
            };
            if let Some((renamed, text)) = self.renaming.as_mut()
                && renamed == id
            {
                if rename_field(ui, *depth, text) {
                    let escaped = ui.input(|i| i.key_pressed(egui::Key::Escape));
                    let text = text.trim();
                    if !escaped && !text.is_empty() && text != node.name {
                        intent = Some(
                            Intent::new(OBJECT_RENAME)
                                .with("object", id.to_string())
                                .with("name", text),
                        );
                    }
                    self.renaming = None;
                }
                continue;
            }
            let open = model
                .children
                .contains_key(&Some(*id))
                .then(|| !filter.is_empty() || !self.closed.contains(id));
            let label = node.label();
            let row = Row {
                label: &label,
                note: &node.note,
                icon: Some(node.icon),
                depth: *depth,
                open,
                tree: true,
                selected: selection.contains(id),
                ..Row::default()
            };
            let response = ui.push_id(id, |ui| kit::row(ui, &row, |_| {})).inner;
            let mut rename = response.double_clicked();
            let mut chosen = response.clicked();
            if let Some(open) = open
                && chosen
                && kit::on_mark(ui, &response, *depth)
            {
                turn = Some((*id, !open));
                continue;
            }
            if let Some(before) = open {
                let mut now = before;
                kit::turned_by_keys(ui, &response, &mut now);
                turn = turn.or((now != before).then_some((*id, now)));
            }
            rename |= response.has_focus()
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F2));
            if rename {
                self.renaming = Some((*id, node.name.clone()));
                chosen = false;
            }
            if chosen {
                let keys = ui.input(|i| i.modifiers);
                let at = |id: ObjectId| rows.iter().position(|(r, _)| *r == id);
                let range = self
                    .anchor
                    .filter(|_| keys.shift)
                    .and_then(at)
                    .zip(at(*id))
                    .and_then(|(a, b)| rows.get(a.min(b)..=a.max(b)));
                let (ids, mode) = match range {
                    Some(range) => (
                        range.iter().take(MAX_RANGE).map(|(r, _)| *r).collect(),
                        "replace",
                    ),
                    None => {
                        self.anchor = Some(*id);
                        (vec![*id], if keys.command { "toggle" } else { "replace" })
                    }
                };
                intent = Some(
                    Intent::new(OBJECT_SELECT)
                        .with("objects", arc_ui::object_list(&ids))
                        .with("mode", mode),
                );
            }
        }
        ui.add_space(space(rows.len() - last));
        match turn {
            Some((id, true)) => {
                self.closed.remove(&id);
            }
            Some((id, false)) => {
                self.closed.insert(id);
            }
            None => {}
        }
        cx.actions.extend(intent.map(Action::Intent));
    }
}

/// The most rows one range selects.
const MAX_RANGE: usize = 10_000;

impl Panel for OutlinerPanel {
    fn flush(&self) -> bool {
        true
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let (Some(_), Some(tab_id)) = (cx.view.as_deref(), cx.tab) else {
            return;
        };
        let Ok(tab) = cx.app.tab(tab_id) else {
            return;
        };
        let snapshot = tab.document().snapshot();
        if spatial::project(&snapshot).is_none() {
            let create = kit::empty(
                ui,
                &say(cx.localize, &NO_PROJECT),
                &say(cx.localize, &NO_PROJECT_HINT),
                Some(&say(cx.localize, &CREATE_PROJECT)),
            );
            if create {
                cx.actions.push(Action::Intent(Intent::new(PROJECT_NEW)));
            }
            return;
        }
        kit::filter(
            ui,
            &mut self.filter,
            &say(cx.localize, &FILTER),
            &say(cx.localize, &FILTER_CLEAR),
        );
        egui::ScrollArea::vertical()
            .id_salt("ab-outliner")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let placed = placed_on(&snapshot);
                self.views(ui, cx, tab_id, &snapshot, &placed);
                self.schedules(ui, cx, &snapshot, &placed);
                self.sheets.show(ui, cx, &snapshot, self.filter.trim());
                self.sets(ui, cx, &snapshot);
                self.systems(ui, cx, &snapshot);
                self.families(ui, cx, &snapshot);
                self.model(ui, cx, &snapshot);
            });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use arc_command::{Invocation, Invoker, Permission, Session, Surface};
    use arc_doc::graph::Evaluators;
    use arc_doc::{Document, DocumentConfig};

    use super::*;

    #[test]
    fn the_model_tree_names_the_type_beside_the_name_and_finds_by_both() {
        let document = Document::open(
            Snapshot::empty(Arc::new(archbuilder_commands::types().unwrap())),
            Arc::new(Evaluators::new()),
            DocumentConfig {
                workers: 0,
                ..DocumentConfig::default()
            },
        )
        .unwrap();
        let registry = archbuilder_commands::registry().unwrap();
        let session = Session::new(Surface::Ui, [Permission::Read, Permission::Edit]);
        let run = |command: &str, params: serde_json::Value| {
            Invoker::new(&registry)
                .invoke(&document, &session, Invocation::new(command, params))
                .unwrap()
        };
        run("archbuilder.project.new", serde_json::json!({}));
        let wall = run(
            "archbuilder.wall.create",
            serde_json::json!({"start": [0.0, 0.0], "end": [3.0, 0.0]}),
        )
        .value["wall"]
            .as_str()
            .unwrap()
            .to_owned();
        let snapshot = document.snapshot();
        let wall: ObjectId = wall.parse().unwrap();
        let structure = Structure::new(&snapshot);
        let node = &structure.nodes[&wall];
        assert_eq!(node.note, "Generic 200");
        assert!(
            !node.name.contains("Generic"),
            "a rename starts from the name alone"
        );
        // The filter keeps what matches and the nodes above it; a closed node hides its rows.
        let found = |closed: &BTreeSet<ObjectId>, filter: &str| -> Vec<ObjectId> {
            let rows = structure.rows(closed, filter, "en-US");
            rows.into_iter().map(|(id, _)| id).collect()
        };
        let open = BTreeSet::new();
        let hits = found(&open, "generic 200");
        assert!(hits.contains(&wall) && hits[0] == spatial::project(&snapshot).unwrap().id);
        assert!(found(&open, "no such name").is_empty());
        assert!(!found(&BTreeSet::from([hits[0]]), "").contains(&wall));
        // The building lists its grids and reference planes after its storeys.
        run(
            "archbuilder.grid.create",
            serde_json::json!({"start": [0.0, -2.0], "end": [0.0, 5.0]}),
        );
        run(
            "archbuilder.reference_plane.create",
            serde_json::json!({"start": [-2.0, 0.0], "end": [5.0, 0.0]}),
        );
        let snapshot = document.snapshot();
        let structure = Structure::new(&snapshot);
        let building = spatial::buildings(&snapshot)[0].id;
        let listed = structure.under(Some(building));
        for key in [
            archbuilder_model::types::GRID,
            archbuilder_model::types::REFERENCE_PLANE,
        ] {
            let datum = spatial::objects(&snapshot, key)[0].id;
            assert!(listed.contains(&datum), "{key} not listed");
        }
    }
}
