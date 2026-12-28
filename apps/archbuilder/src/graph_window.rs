//! The window of the node graphs: a canvas with nodes and wires, or only the values a graph asks
//! for, and the button that runs it. What is edited goes to the project as soon as the hand
//! leaves it, so it is undone like everything else.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use arc_app::shell::{Action, PanelContext};
use arc_base::error::Value;
use arc_base::{Error, ObjectId, Result};
use arc_command::Registry;
use arc_doc::Snapshot;
use arc_ui::egui::epaint::CubicBezierShape;
use arc_ui::egui::{
    self, Align2, FontId, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, Vec2, pos2, vec2,
};
use arc_ui::theme::tokens;
use arc_ui::{Intent, Localize};
use archbuilder_commands::graph::{self, CHANGES, GRAPH_DELETE, GRAPH_SAVE, MAKES, Results};
use archbuilder_model::graph::{
    COMMAND, Data, ELEMENTS, Given, Graph, KINDS, Node, Part, Port, Want, Wire,
};
use archbuilder_model::types::{self, node_graph as at};
use archbuilder_model::{element_type::TypeKind, schedule, sheet_layout, spatial, work_item};
use serde_json::{Value as Json, json};

use crate::properties::kit;
use crate::shortcuts::ui::GRAPH_RUN;

struct Message {
    message_id: &'static str,
}

const TITLE: Message = Message {
    message_id: "ab-graph-title",
};
const NEW: Message = Message {
    message_id: "ab-graph-new",
};
const EMPTY: Message = Message {
    message_id: "ab-graph-empty",
};
const COLUMNS: Message = Message {
    message_id: "ab-graph-example-columns",
};
const WALLS: Message = Message {
    message_id: "ab-graph-example-walls",
};
const NONE: Message = Message {
    message_id: "ab-graph-none",
};
const ADD: Message = Message {
    message_id: "ab-graph-add",
};
const RUN: Message = Message {
    message_id: "ab-graph-run",
};
const VALUES: Message = Message {
    message_id: "ab-graph-values",
};
const VALUES_HINT: Message = Message {
    message_id: "ab-graph-values-hint",
};
const NO_VALUES: Message = Message {
    message_id: "ab-graph-no-values",
};
const KEEP: Message = Message {
    message_id: "ab-graph-keep",
};
const KEEP_HINT: Message = Message {
    message_id: "ab-graph-keep-hint",
};
const FIT: Message = Message {
    message_id: "ab-graph-fit",
};
const DELETE: Message = Message {
    message_id: "ab-graph-delete",
};
const REMOVE: Message = Message {
    message_id: "ab-graph-remove",
};
const NAME: Message = Message {
    message_id: "ab-graph-name",
};
const LABEL: Message = Message {
    message_id: "ab-graph-label",
};
const ASK: Message = Message {
    message_id: "ab-graph-ask",
};
const MORE: Message = Message {
    message_id: "ab-graph-more",
};
const CHOOSE: Message = Message {
    message_id: "ab-graph-choose",
};
const AUTO: Message = Message {
    message_id: "ab-graph-auto",
};
const TAKE: Message = Message {
    message_id: "ab-graph-take",
};
const ELEMENT_COUNT: Message = Message {
    message_id: "ab-graph-elements",
};
const CALLS: Message = Message {
    message_id: "ab-graph-calls",
};
const FORMULA: Message = Message {
    message_id: "ab-graph-formula",
};
const NODE: Message = Message {
    message_id: "ab-graph-node",
};
const PART: Message = Message {
    message_id: "ab-graph-part",
};
const PARAM: Message = Message {
    message_id: "ab-macro-param",
};

/// The width of a node on the canvas.
const WIDTH: f32 = 232.0;
/// The height of its head and of each line.
const LINE: f32 = 26.0;
/// How far from an input a wire that is let go still finds it.
const REACH: f32 = 14.0;
/// The longest label and name in characters.
const MAX_NAME: usize = 64;

/// The properties a node of `property.set` proposes.
const PROPERTIES: [&str; 9] = [
    "height",
    "base_offset",
    "thickness",
    "type",
    "name",
    "start_x",
    "start_y",
    "end_x",
    "end_y",
];

/// Inputs that take whole numbers.
const WHOLE: [&str; 4] = ["count", "columns", "rows", "index"];

/// The node that ended a run, with the message why.
struct Failure {
    node: u32,
    message: String,
    arguments: BTreeMap<String, Value>,
}

/// What a graph gave at a revision of the model.
struct Worked {
    revision: u64,
    graph: Graph,
    results: Result<Results>,
}

struct Window {
    open: bool,
    /// The graph shown.
    id: Option<ObjectId>,
    /// The name of the graph that was just made and is shown once it is there.
    awaited: Option<String>,
    /// Its nodes as they are edited.
    edit: Graph,
    /// The nodes that were sent to the project last, or came from it.
    kept: Graph,
    /// The text of the record when it was last looked at.
    seen: String,
    /// The name as it is typed.
    name: String,
    /// The part of the canvas in sight.
    sight: Rect,
    selected: BTreeSet<u32>,
    /// The output a wire is drawn from.
    pulled: Option<(u32, String)>,
    /// What the commands gave in the last run.
    ran: BTreeMap<u32, Given>,
    /// The node that ended the last run and why.
    failed: Option<Failure>,
    worked: Option<Worked>,
    /// Whether only the values are shown that the graph asks for.
    values_only: bool,
}

impl Window {
    fn new() -> Self {
        Self {
            open: false,
            id: None,
            awaited: None,
            edit: Graph::new(),
            kept: Graph::new(),
            seen: String::new(),
            name: String::new(),
            sight: Rect::ZERO,
            selected: BTreeSet::new(),
            pulled: None,
            ran: BTreeMap::new(),
            failed: None,
            worked: None,
            values_only: false,
        }
    }

    fn choose(&mut self, id: Option<ObjectId>) {
        *self = Self {
            open: self.open,
            id,
            ..Self::new()
        };
    }
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window::new());
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
}

/// Shows how a run of the graph `id` ended.
pub fn ran(id: ObjectId, graph: &Graph, results: std::result::Result<&Results, &Error>) {
    WINDOW.with_borrow_mut(|w| {
        if w.id != Some(id) {
            return;
        }
        w.worked = None;
        match results {
            Ok(results) => {
                w.ran = results.made(graph);
                w.failed = None;
            }
            Err(error) => {
                let node = match error.details().get("node") {
                    Some(Value::Int(n)) => u32::try_from(*n).ok(),
                    _ => None,
                };
                w.failed = node.map(|node| Failure {
                    node,
                    message: error.message_id().to_owned(),
                    arguments: error
                        .arguments()
                        .iter()
                        .map(|(k, v)| ((*k).to_owned(), v.clone()))
                        .collect(),
                });
                // The run took its own save back.
                w.kept = Graph::new();
            }
        }
    });
}

/// What the parts of the window need from outside.
struct Env<'a> {
    localize: &'a dyn Localize,
    registry: &'a Registry,
    snapshot: &'a Snapshot,
    language: &'a str,
    selection: &'a [ObjectId],
}

impl Env<'_> {
    fn say(&self, m: &Message, args: &[(&str, Value)]) -> String {
        self.localize
            .message(m.message_id, args)
            .unwrap_or_else(|| m.message_id.to_owned())
    }

    fn text(&self, m: &Message) -> String {
        self.say(m, &[])
    }

    fn param(&self, name: &str) -> String {
        param(self.localize, name)
    }

    fn command(&self, id: &str) -> String {
        self.registry
            .get(id)
            .and_then(|spec| self.localize.message(spec.label(), &[]))
            .unwrap_or_else(|| id.to_owned())
    }

    fn kind(&self, key: &str) -> String {
        self.say(&NODE, &[("kind", Value::Text(key.to_owned()))])
    }

    fn title(&self, node: &Node) -> String {
        if !node.label.is_empty() {
            node.label.clone()
        } else if node.kind == COMMAND {
            self.command(&node.what)
        } else {
            self.kind(&node.kind)
        }
    }

    fn error(&self, error: &Error) -> String {
        let arguments = error.arguments().iter().map(|(k, v)| (*k, v));
        self.problem(error.message_id(), arguments)
    }

    fn failure(&self, failure: &Failure) -> String {
        let arguments = failure.arguments.iter().map(|(k, v)| (k.as_str(), v));
        self.problem(&failure.message, arguments)
    }

    fn problem<'v>(
        &self,
        message: &str,
        arguments: impl Iterator<Item = (&'v str, &'v Value)>,
    ) -> String {
        let args: Vec<(&str, Value)> = arguments
            .map(|(k, v)| match (k, v) {
                ("name", Value::Text(name)) => (k, Value::Text(self.param(name))),
                _ => (k, v.clone()),
            })
            .collect();
        self.localize
            .message(message, &args)
            .unwrap_or_else(|| message.to_owned())
    }
}

/// The name of a parameter as words, for one that the catalogs do not have.
pub fn words(name: &str) -> String {
    let mut text = name.replace('_', " ");
    if let Some(first) = text.get(..1).map(str::to_uppercase) {
        text.replace_range(..1, &first);
    }
    text
}

/// The name of a parameter or of an input in the language of the interface.
fn param(localize: &dyn Localize, name: &str) -> String {
    let text = words(name);
    let args = [
        ("name", Value::Text(name.to_owned())),
        ("text", Value::Text(text.clone())),
    ];
    localize.message(PARAM.message_id, &args).unwrap_or(text)
}

/// Draws the window while it is open and a project is shown.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    WINDOW.with_borrow_mut(|w| {
        if !w.open {
            return;
        }
        let document = cx
            .tab
            .and_then(|t| cx.app.tab(t).ok())
            .map(|t| t.document());
        let Some(snapshot) = document.map(arc_doc::Document::snapshot) else {
            w.open = false;
            return;
        };
        let selection = cx.view.as_ref().map_or(&[][..], |v| v.selection());
        let env = Env {
            localize: cx.localize,
            registry: &cx.app.product().headless().registry,
            snapshot: &snapshot,
            language: spatial::language(&snapshot).unwrap_or("en"),
            selection,
        };
        let (mut done, mut stays) = (Vec::new(), true);
        follow(w, &snapshot);
        let room = ui.max_rect();
        egui::Window::new(env.text(&TITLE))
            .id(egui::Id::unique("ab-graphs"))
            .open(&mut stays)
            .default_size(vec2(
                (room.width() * 0.75).max(320.0),
                (room.height() * 0.7).max(240.0),
            ))
            .min_size(vec2(320.0, 200.0))
            .default_pos(room.left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                bar(ui, w, &env, &mut done);
                if w.id.is_none() {
                    kit::note(ui, &env.text(&NONE));
                    return;
                }
                work(w, &env);
                if w.values_only {
                    values(ui, w, &env);
                } else {
                    canvas(ui, w, &env, &mut done);
                }
            });
        w.open = stays;
        send(ui, w, &mut done);
        cx.actions.extend(done);
    });
}

/// Takes over what an undo, another command or another tab did to the graph that is shown.
fn follow(w: &mut Window, snapshot: &Snapshot) {
    let there = |id: ObjectId| {
        spatial::get(snapshot, id)
            .filter(|_| spatial::type_of(snapshot, id).as_deref() == Some(types::NODE_GRAPH))
    };
    if let Some(name) = &w.awaited
        && let Some(new) = archbuilder_model::graph::all(snapshot)
            .iter()
            .find(|g| types::text(&g.values, at::NAME) == Some(name.as_str()))
    {
        w.choose(Some(new.id));
    }
    let Some(object) = w.id.and_then(there) else {
        let first = archbuilder_model::graph::all(snapshot)
            .first()
            .map(|g| g.id);
        if first.is_some() || w.id.is_some() {
            w.choose(first);
        }
        if let Some(id) = first {
            follow_record(w, snapshot, id);
        }
        return;
    };
    follow_record(w, snapshot, object.id);
}

fn follow_record(w: &mut Window, snapshot: &Snapshot, id: ObjectId) {
    let Some(object) = spatial::get(snapshot, id) else {
        return;
    };
    let text = types::text(&object.values, at::TEXT).unwrap_or_default();
    if text != w.seen {
        text.clone_into(&mut w.seen);
        let graph = archbuilder_model::graph::of(&object);
        if graph != w.kept {
            w.edit = graph.clone();
            w.kept = graph;
        }
        types::text(&object.values, at::NAME)
            .unwrap_or_default()
            .clone_into(&mut w.name);
    }
}

/// Sends the nodes to the project once nothing is held and nothing is typed.
fn send(ui: &Ui, w: &mut Window, done: &mut Vec<Action>) {
    let Some(id) = w.id else { return };
    let busy = ui.input(|i| i.pointer.any_down()) || ui.ctx().text_edit_focused();
    if busy && w.open || w.edit == w.kept || w.pulled.is_some() {
        return;
    }
    // A run saves the graph itself.
    w.kept = w.edit.clone();
    if done
        .iter()
        .any(|a| matches!(a, Action::Start(i) if i.command == GRAPH_RUN))
    {
        return;
    }
    done.push(Action::Intent(
        Intent::new(GRAPH_SAVE)
            .with("graph", id.to_string())
            .with("text", w.edit.to_text()),
    ));
}

/// Works out the results again when the graph or the model changed.
fn work(w: &mut Window, env: &Env<'_>) {
    let revision = env.snapshot.revision();
    let same = |r: &Worked| r.revision == revision && r.graph == w.edit;
    if w.worked.as_ref().is_some_and(same) {
        return;
    }
    let made =
        w.id.and_then(|id| spatial::get(env.snapshot, id))
            .map(|o| archbuilder_model::graph::made(&o))
            .unwrap_or_default();
    w.failed = w
        .failed
        .take()
        .filter(|_| w.worked.as_ref().is_none_or(|r| r.graph == w.edit));
    w.worked = Some(Worked {
        revision,
        graph: w.edit.clone(),
        results: graph::preview(env.registry, env.snapshot, &w.edit, &made, &w.ran),
    });
}

/// The line with the graphs and the buttons.
fn bar(ui: &mut Ui, w: &mut Window, env: &Env<'_>, done: &mut Vec<Action>) {
    ui.horizontal_wrapped(|ui| {
        let all = archbuilder_model::graph::all(env.snapshot);
        let name = |o: &arc_doc::Object| {
            types::text(&o.values, at::NAME)
                .unwrap_or_default()
                .to_owned()
        };
        if !all.is_empty() {
            let shown = all.iter().find(|g| Some(g.id) == w.id);
            kit::combo("graph")
                .selected_text(shown.map(|o| name(o)).unwrap_or_default())
                .show_ui(ui, |ui| {
                    for g in &all {
                        let on = Some(g.id) == w.id;
                        if ui.selectable_label(on, name(g)).clicked() && !on {
                            w.choose(Some(g.id));
                            follow_record(w, env.snapshot, g.id);
                        }
                    }
                });
        }
        ui.menu_button(env.text(&NEW), |ui| {
            let make = [
                (&EMPTY, Graph::new as fn() -> Graph),
                (&COLUMNS, columns),
                (&WALLS, walls),
            ];
            for (message, graph) in make {
                if ui.button(env.text(message)).clicked() {
                    let name = free_name(&all, &env.text(message));
                    let intent = Intent::new(GRAPH_SAVE)
                        .with("name", name.clone())
                        .with("text", graph().to_text());
                    done.push(Action::Intent(intent));
                    w.awaited = Some(name);
                    ui.close();
                }
            }
        });
        let Some(id) = w.id else { return };
        if !w.values_only {
            ui.menu_button(env.text(&ADD), |ui| {
                add_menu(ui, w, env, None);
            });
        }
        if kit::primary(ui, &env.text(&RUN), !w.edit.nodes.is_empty()).clicked() {
            done.push(Action::Start(
                Intent::new(GRAPH_RUN)
                    .with("graph", id.to_string())
                    .with("text", w.edit.to_text()),
            ));
        }
        ui.toggle_value(&mut w.values_only, env.text(&VALUES))
            .on_hover_text(env.text(&VALUES_HINT));
        let made = spatial::get(env.snapshot, id).map(|o| archbuilder_model::graph::made(&o));
        if made.is_some_and(|m| !m.is_empty())
            && ui
                .button(env.text(&KEEP))
                .on_hover_text(env.text(&KEEP_HINT))
                .clicked()
        {
            done.push(Action::Intent(
                Intent::new(GRAPH_SAVE)
                    .with("graph", id.to_string())
                    .with("made", Json::Array(Vec::new())),
            ));
        }
        if !w.values_only && ui.button(env.text(&FIT)).clicked() {
            w.sight = Rect::ZERO;
        }
        if kit::delete(ui, &env.text(&DELETE), true).clicked() {
            done.push(Action::Intent(
                Intent::new(GRAPH_DELETE).with("graph", id.to_string()),
            ));
        }
        names(ui, w, env, (id, &all), done);
    });
}

/// The fields for the name of the graph and for the label of the one node that is selected.
fn names(
    ui: &mut Ui,
    w: &mut Window,
    env: &Env<'_>,
    (id, all): (ObjectId, &[std::sync::Arc<arc_doc::Object>]),
    done: &mut Vec<Action>,
) {
    if w.values_only {
        return;
    }
    let field = |ui: &mut Ui, text: &mut String, hint: &Message| {
        let hint = env.text(hint);
        ui.add(
            kit::edit(text)
                .char_limit(MAX_NAME)
                .hint_text(hint.clone())
                .desired_width(120.0),
        )
        .on_hover_text(hint)
    };
    if let (Some(one), 1) = (w.selected.first().copied(), w.selected.len())
        && let Some(node) = w.edit.nodes.iter_mut().find(|n| n.id == one)
    {
        field(ui, &mut node.label, &LABEL);
        return;
    }
    if field(ui, &mut w.name, &NAME).lost_focus() {
        let old = all.iter().find(|g| g.id == id);
        let old = old.and_then(|g| types::text(&g.values, at::NAME));
        let name = w.name.trim().to_owned();
        if name.is_empty() {
            old.unwrap_or_default().clone_into(&mut w.name);
        } else if old != Some(name.as_str()) {
            done.push(Action::Intent(
                Intent::new(GRAPH_SAVE)
                    .with("graph", id.to_string())
                    .with("name", name),
            ));
        }
    }
}

/// `name`, or with a number when a graph has it.
fn free_name(all: &[std::sync::Arc<arc_doc::Object>], name: &str) -> String {
    let taken = |n: &str| {
        all.iter()
            .any(|g| types::text(&g.values, at::NAME) == Some(n))
    };
    std::iter::once(name.to_owned())
        .chain((2..=all.len() + 2).map(|k| format!("{name} {k}")))
        .find(|n| !taken(n))
        .unwrap_or_else(|| name.to_owned())
}

/// The nodes that can be added; they come to `place`, or to the middle of what is in sight.
fn add_menu(ui: &mut Ui, w: &mut Window, env: &Env<'_>, place: Option<Pos2>) {
    let mut chosen: Option<(&str, &str)> = None;
    let part = |key: &str| env.say(&PART, &[("part", Value::Text(key.to_owned()))]);
    for (key, of) in [
        ("input", Part::Input),
        ("list", Part::List),
        ("point", Part::Point),
        ("element", Part::Element),
    ] {
        ui.menu_button(part(key), |ui| {
            for kind in KINDS.iter().filter(|k| k.part == of) {
                if ui.button(env.kind(kind.key)).clicked() {
                    chosen = Some((kind.key, ""));
                }
            }
        });
    }
    for (key, commands) in [("make", &MAKES[..]), ("change", &CHANGES[..])] {
        ui.menu_button(part(key), |ui| {
            let height = ui.ctx().content_rect().height() * 0.6;
            egui::ScrollArea::vertical()
                .max_height(height)
                .show(ui, |ui| {
                    for id in commands {
                        if ui.button(env.command(id)).clicked() {
                            chosen = Some((COMMAND, id));
                        }
                    }
                });
        });
    }
    if let Some((kind, what)) = chosen {
        let place = place.unwrap_or_else(|| {
            // Beside the last one, so that nodes added in a row do not cover each other.
            let last = w.edit.nodes.last().map(|n| spot(n) + vec2(40.0, 40.0));
            let middle = w.sight.center();
            last.filter(|p| w.sight.shrink(WIDTH / 2.0).contains(*p))
                .unwrap_or(if w.sight.is_positive() {
                    middle
                } else {
                    Pos2::ZERO
                })
        });
        let what = match kind {
            "category" => "walls",
            "formula" => "x * 2",
            _ => what,
        };
        let id = w
            .edit
            .add(kind, what, [f64::from(place.x), f64::from(place.y)]);
        w.selected = BTreeSet::from([id]);
        ui.close();
    }
}

#[allow(clippy::cast_possible_truncation, reason = "a place on the canvas")]
fn spot(node: &Node) -> Pos2 {
    pos2(node.at[0] as f32, node.at[1] as f32)
}

/// A line of a node under its head.
enum Line {
    /// The formula, the category or the chosen elements.
    What,
    /// An input, with the texts it takes when they are listed.
    Input(Port, Vec<String>),
    /// An output.
    Output(&'static str),
    /// A value to set, which is the output.
    Value(Port, &'static str),
    /// Why it gives nothing.
    Error(String),
}

/// A node with the lines it shows.
struct Drawn {
    rect: Rect,
    lines: Vec<Line>,
    /// The parameters it can show besides.
    more: Vec<String>,
}

impl Drawn {
    fn line(&self, at: usize) -> Rect {
        let at = u16::try_from(at).map_or(0.0, f32::from);
        Rect::from_min_size(
            self.rect.left_top() + vec2(0.0, LINE * (at + 1.0)),
            vec2(WIDTH, LINE),
        )
    }

    fn input(&self, name: &str) -> Option<Pos2> {
        let at = |l: &Line| matches!(l, Line::Input(p, _) if p.name == name);
        Some(self.line(self.lines.iter().position(at)?).left_center())
    }

    fn output(&self, name: &str) -> Option<Pos2> {
        let at = |l: &Line| matches!(l, Line::Output(n) | Line::Value(_, n) if *n == name);
        Some(self.line(self.lines.iter().position(at)?).right_center())
    }
}

/// Whether a node is a value to type in.
fn is_value(node: &Node) -> bool {
    let kind = archbuilder_model::graph::kind_of(&node.kind);
    node.kind != ELEMENTS && kind.is_some_and(|k| k.part == Part::Input)
}

fn drawn(w: &Window, env: &Env<'_>, node: &Node) -> Drawn {
    let mut lines = Vec::new();
    let mut more = Vec::new();
    if ["formula", "category", ELEMENTS].contains(&node.kind.as_str()) {
        lines.push(Line::What);
    }
    if node.kind == COMMAND {
        let spec = env.registry.get(&node.what);
        for p in spec.map(|s| graph::params(s)).unwrap_or_default() {
            let used = node.values.contains_key(&p.port.name)
                || w.edit
                    .wires
                    .iter()
                    .any(|x| x.to == node.id && x.input == p.port.name);
            if p.shown || used {
                lines.push(Line::Input(p.port, p.choices));
            } else {
                more.push(p.port.name);
            }
        }
    } else {
        let ports = archbuilder_model::graph::ports(node);
        lines.extend(ports.into_iter().map(|p| Line::Input(p, Vec::new())));
    }
    let outputs = graph::outputs(node).iter();
    if is_value(node) {
        let ports = archbuilder_model::graph::ports(node);
        lines = ports
            .into_iter()
            .zip(outputs)
            .map(|(p, n)| Line::Value(p, n))
            .collect();
    } else {
        lines.extend(outputs.map(|n| Line::Output(n)));
    }
    let failed = w.failed.as_ref().filter(|f| f.node == node.id);
    let results = w.worked.as_ref().and_then(|r| r.results.as_ref().ok());
    let given = results.and_then(|r| r.given.get(&node.id));
    let waits = archbuilder_model::error::codes::GRAPH_WAITS.code;
    let error = failed.map(|f| env.failure(f)).or_else(|| {
        let error = given?.as_ref().err().filter(|e| e.code() != waits)?;
        Some(env.error(error))
    });
    lines.extend(error.map(Line::Error));
    let count = u16::try_from(lines.len()).map_or(1.0, f32::from);
    Drawn {
        rect: Rect::from_min_size(spot(node), vec2(WIDTH, LINE * (count + 1.0) + 4.0)),
        lines,
        more,
    }
}

/// The canvas with the nodes and the wires.
fn canvas(ui: &mut Ui, w: &mut Window, env: &Env<'_>, done: &mut Vec<Action>) {
    let colors = tokens(ui).colors;
    let mut sight = w.sight;
    egui::Frame::new().fill(colors.viewport).show(ui, |ui| {
        let scene = egui::Scene::new()
            .zoom_range(0.2..=1.5)
            .show(ui, &mut sight, |ui| {
                let all: BTreeMap<u32, Drawn> = w
                    .edit
                    .nodes
                    .iter()
                    .map(|n| (n.id, drawn(w, env, n)))
                    .collect();
                for wire in &w.edit.wires {
                    let from = all.get(&wire.from).and_then(|d| d.output(&wire.output));
                    let to = all.get(&wire.to).and_then(|d| d.input(&wire.input));
                    if let (Some(from), Some(to)) = (from, to) {
                        let on = w.selected.contains(&wire.from) || w.selected.contains(&wire.to);
                        let color = if on { colors.accent } else { colors.text_muted };
                        string(ui, from, to, Stroke::new(1.5, color));
                    }
                }
                let ids: Vec<u32> = w.edit.nodes.iter().map(|n| n.id).collect();
                for id in ids {
                    if let Some(d) = all.get(&id) {
                        node(ui, w, env, (id, d), done);
                    }
                }
                pull(ui, w, &all, done);
                // An empty canvas still has a size to fit.
                let whole = Rect::from_min_size(Pos2::ZERO, vec2(600.0, 320.0));
                let whole = all.values().fold(whole, |r, d| r.union(d.rect));
                ui.expand_to_include_rect(whole.expand(24.0));
            });
        if scene.response.clicked() {
            w.selected.clear();
        }
        let place = scene.response.interact_pointer_pos();
        scene.response.context_menu(|ui| {
            let id = ui.scope_id().with("place");
            if let Some(place) = place {
                ui.data_mut(|d| d.insert_temp(id, place));
            }
            let place = ui.data(|d| d.get_temp(id));
            add_menu(ui, w, env, place);
        });
    });
    w.sight = if w.sight.is_positive() || !w.edit.nodes.is_empty() {
        sight
    } else {
        Rect::ZERO
    };
}

fn string(ui: &Ui, from: Pos2, to: Pos2, stroke: Stroke) {
    let bend = vec2(((to.x - from.x).abs() / 2.0).clamp(24.0, 120.0), 0.0);
    ui.painter().add(CubicBezierShape::from_points_stroke(
        [from, from + bend, to - bend, to],
        false,
        egui::Color32::TRANSPARENT,
        stroke,
    ));
}

/// Draws the wire that is pulled and joins it where it is let go.
fn pull(ui: &Ui, w: &mut Window, all: &BTreeMap<u32, Drawn>, done: &mut Vec<Action>) {
    let Some((from, output)) = w.pulled.clone() else {
        return;
    };
    let start = all.get(&from).and_then(|d| d.output(&output));
    let pointer = ui.input(|i| i.pointer.latest_pos());
    let back = ui.ctx().layer_transform_from_global(ui.layer_id());
    let (Some(start), Some(pointer)) = (start, pointer) else {
        w.pulled = None;
        return;
    };
    let pointer = back.map_or(pointer, |t| t * pointer);
    string(
        ui,
        start,
        pointer,
        Stroke::new(2.0, tokens(ui).colors.accent),
    );
    if !ui.input(|i| i.pointer.any_released()) {
        return;
    }
    // A click on the output keeps the wire at the pointer until the next click.
    if start.distance(pointer) <= REACH {
        return;
    }
    w.pulled = None;
    let found = all.iter().rev().find_map(|(id, d)| {
        let line = d.lines.iter().enumerate().find(|(k, l)| {
            matches!(l, Line::Input(..)) && d.line(*k).expand2(vec2(REACH, 0.0)).contains(pointer)
        });
        match line {
            Some((_, Line::Input(port, _))) => Some((*id, port.name.clone())),
            _ => None,
        }
    });
    if let Some((to, input)) = found {
        let wire = Wire {
            from,
            output,
            to,
            input,
        };
        if let Err(e) = w.edit.connect(wire) {
            done.push(Action::Error(e));
        }
    }
}

/// Draws one node and takes what is done to it.
fn node(
    ui: &mut Ui,
    w: &mut Window,
    env: &Env<'_>,
    (id, d): (u32, &Drawn),
    done: &mut Vec<Action>,
) {
    let colors = tokens(ui).colors;
    let salt = egui::Id::unique(("ab-graph-node", id));
    let selected = w.selected.contains(&id);
    let bad = d.lines.iter().any(|l| matches!(l, Line::Error(_)));
    let edge = if bad {
        colors.error
    } else if selected {
        colors.accent
    } else {
        colors.border
    };
    let body = ui.interact(d.rect, salt.with("body"), Sense::click());
    let head_rect = Rect::from_min_size(d.rect.left_top(), vec2(WIDTH, LINE));
    let head = ui.interact(head_rect, salt.with("head"), Sense::click_and_drag());
    let painter = ui.painter();
    painter.rect_filled(d.rect, 6.0, colors.surface_raised);
    painter.rect_filled(
        head_rect,
        6.0,
        if selected {
            colors.accent_subtle
        } else {
            colors.control
        },
    );
    painter.rect_stroke(
        d.rect,
        6.0,
        Stroke::new(if selected { 2.0 } else { 1.0 }, edge),
        egui::StrokeKind::Outside,
    );
    if body.clicked() || head.clicked() || head.drag_started() && !selected {
        if ui.input(|i| i.modifiers.shift || i.modifiers.command) {
            if !w.selected.remove(&id) {
                w.selected.insert(id);
            }
        } else {
            w.selected = BTreeSet::from([id]);
        }
    }
    if head.dragged() {
        let by = head.drag_delta();
        for n in &mut w.edit.nodes {
            if w.selected.contains(&n.id) {
                n.at[0] += f64::from(by.x);
                n.at[1] += f64::from(by.y);
            }
        }
    }
    let Some(at) = w.edit.nodes.iter().position(|n| n.id == id) else {
        return;
    };
    if head_line(ui, w, env, (at, d, head_rect)) {
        w.edit.remove(&BTreeSet::from([id]));
        w.selected.remove(&id);
        return;
    }
    for (k, line) in d.lines.iter().enumerate() {
        let rect = d.line(k);
        let mut ui = ui.new_child(
            UiBuilder::new()
                .id_salt(salt.with(k))
                .max_rect(rect.shrink2(vec2(12.0, 2.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        match line {
            Line::What => what(&mut ui, w, env, at),
            Line::Input(port, choices) => {
                dot_in(&mut ui, w, (id, port), rect.left_center());
                input(&mut ui, w, env, (at, port, choices));
            }
            Line::Value(port, name) => {
                dot_out(&mut ui, w, (id, name), rect.right_center());
                if let Some(node) = w.edit.nodes.get_mut(at) {
                    value(&mut ui, env, (node, port, &[]));
                }
            }
            Line::Output(name) => {
                dot_out(&mut ui, w, (id, name), rect.right_center());
                output(&mut ui, w, env, (id, name), done);
            }
            Line::Error(text) => {
                let text = egui::RichText::new(text).color(colors.error);
                ui.add(egui::Label::new(text.clone()).truncate())
                    .on_hover_text(text);
            }
        }
    }
}

/// The name of a node with its buttons; whether it is to be removed.
fn head_line(
    ui: &mut Ui,
    w: &mut Window,
    env: &Env<'_>,
    (at, d, rect): (usize, &Drawn, Rect),
) -> bool {
    let Some(node) = w.edit.nodes.get_mut(at) else {
        return false;
    };
    let color = tokens(ui).colors.text;
    let mut right = ui.new_child(
        UiBuilder::new()
            .id_salt(("head", node.id))
            .max_rect(rect.shrink2(vec2(4.0, 1.0)))
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    let removed = kit::delete(&mut right, &env.text(&REMOVE), true).clicked();
    if archbuilder_model::graph::kind_of(&node.kind).is_some_and(|k| k.part == Part::Input) {
        let hint = env.text(&ASK);
        right.checkbox(&mut node.asked, "").on_hover_text(hint);
    }
    if !d.more.is_empty() {
        right
            .menu_button("+", |ui| {
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        for name in &d.more {
                            if ui.button(env.param(name)).clicked() {
                                node.values.insert(name.clone(), Json::Null);
                                ui.close();
                            }
                        }
                    });
            })
            .response
            .on_hover_text(env.text(&MORE));
    }
    let space = Rect::from_min_max(
        rect.left_top() + vec2(8.0, 0.0),
        pos2(right.min_rect().left() - 4.0, rect.bottom()),
    );
    ui.painter()
        .with_clip_rect(space.intersect(ui.clip_rect()))
        .text(
            space.left_center(),
            Align2::LEFT_CENTER,
            env.title(node),
            FontId::proportional(13.0),
            color,
        );
    removed
}

fn dot(ui: &Ui, at: Pos2, id: egui::Id, full: bool) -> egui::Response {
    let response = ui.interact(
        Rect::from_center_size(at, Vec2::splat(18.0)),
        id,
        Sense::click_and_drag(),
    );
    let colors = &tokens(ui).colors;
    let radius = if response.hovered() { 6.0 } else { 4.5 };
    let fill = if full { colors.accent } else { colors.surface };
    ui.painter()
        .circle(at, radius, fill, Stroke::new(1.5, colors.accent));
    response
}

/// The end of a wire at an input; pulled away, the wire comes off.
fn dot_in(ui: &mut Ui, w: &mut Window, (id, port): (u32, &Port), at: Pos2) {
    // The dot is on the edge, outside the clip of the line.
    ui.set_clip_rect(ui.clip_rect().expand(16.0));
    let wire = w
        .edit
        .wires
        .iter()
        .position(|x| x.to == id && x.input == port.name);
    let salt = egui::Id::unique(("ab-graph-in", id, &port.name));
    let response = dot(ui, at, salt, wire.is_some());
    if response.drag_started()
        && w.pulled.is_none()
        && let Some(wire) = wire
    {
        let wire = w.edit.wires.remove(wire);
        w.pulled = Some((wire.from, wire.output));
    }
}

fn dot_out(ui: &mut Ui, w: &mut Window, (id, name): (u32, &str), at: Pos2) {
    ui.set_clip_rect(ui.clip_rect().expand(16.0));
    let used = w
        .edit
        .wires
        .iter()
        .any(|x| x.from == id && x.output == name);
    let response = dot(ui, at, egui::Id::unique(("ab-graph-out", id, name)), used);
    if response.drag_started() || response.clicked() && w.pulled.is_none() {
        w.pulled = Some((id, name.to_owned()));
    }
}

/// The line that says what a node is about.
fn what(ui: &mut Ui, w: &mut Window, env: &Env<'_>, at: usize) {
    let Some(node) = w.edit.nodes.get_mut(at) else {
        return;
    };
    match node.kind.as_str() {
        "formula" => {
            let hint = env.text(&FORMULA);
            let width = ui.available_width() - 8.0;
            let edit = kit::edit(&mut node.what)
                .char_limit(1024)
                .desired_width(width);
            if ui.add(edit).on_hover_text(hint).changed() {
                // A wire to a name that is gone goes with it.
                let names: BTreeSet<String> = archbuilder_model::graph::ports(node)
                    .into_iter()
                    .map(|p| p.name)
                    .collect();
                let id = node.id;
                if !names.is_empty() {
                    w.edit
                        .wires
                        .retain(|x| x.to != id || names.contains(&x.input));
                }
            }
        }
        "category" => {
            let name = |key: &str| {
                work_item::source_of(key)
                    .map(|c| work_item::source_name(c, env.language))
                    .unwrap_or_default()
            };
            kit::combo(("category", node.id))
                .width(ui.available_width() - 8.0)
                .selected_text(name(&node.what))
                .show_ui(ui, |ui| {
                    for (category, ..) in work_item::SOURCES {
                        let key = category.name();
                        // A material is no element that a node could work on.
                        if category != schedule::Category::Materials {
                            ui.selectable_value(&mut node.what, key.to_owned(), name(key));
                        }
                    }
                });
        }
        _ => chosen(ui, node, env),
    }
}

/// The elements of a node and the button that takes the selection for them.
fn chosen(ui: &mut Ui, node: &mut Node, env: &Env<'_>) {
    let count = node
        .values
        .get(ELEMENTS)
        .and_then(Json::as_array)
        .map_or(0, Vec::len);
    let button = egui::Button::new(env.text(&TAKE));
    if ui.add_enabled(!env.selection.is_empty(), button).clicked() {
        let ids = env.selection.iter().map(|id| json!(id.to_string()));
        node.values.insert(ELEMENTS.to_owned(), ids.collect());
    }
    kit::line(ui, env.say(&ELEMENT_COUNT, &[("count", whole(count))]));
}

fn whole(n: usize) -> Value {
    Value::Int(i64::try_from(n).unwrap_or(i64::MAX))
}

/// An input: its name, and its value when no wire brings one.
fn input(
    ui: &mut Ui,
    w: &mut Window,
    env: &Env<'_>,
    (at, port, choices): (usize, &Port, &[String]),
) {
    let Some(node) = w.edit.nodes.get_mut(at) else {
        return;
    };
    let wired = w
        .edit
        .wires
        .iter()
        .any(|x| x.to == node.id && x.input == port.name);
    let label = env.param(&port.name);
    let full = ui.available_width();
    let space = if wired { full } else { full * 0.42 };
    ui.allocate_ui_with_layout(
        vec2(space, LINE - 4.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(space);
            kit::line(ui, label);
        },
    );
    if !wired {
        value(ui, env, (node, port, choices));
    }
}

/// The field for the value of an input without a wire.
fn value(ui: &mut Ui, env: &Env<'_>, (node, port, choices): (&mut Node, &Port, &[String])) {
    let command = node.kind == COMMAND;
    let mut now = node.values.get(&port.name).unwrap_or(&port.default).clone();
    let before = now.clone();
    match (port.want, &mut now) {
        (Want::Switch, v) if port.depth == 0 => {
            let mut on = v.as_bool().unwrap_or(false);
            if ui.checkbox(&mut on, "").changed() {
                *v = on.into();
            }
        }
        (Want::Point, Json::Array(items)) => {
            for item in items {
                drag(ui, item, false);
            }
        }
        (Want::Point, v) if port.depth == 0 => {
            let set = ui.button(env.text(&AUTO)).clicked();
            if set {
                *v = json!([0.0, 0.0]);
            }
        }
        (_, v @ Json::Number(_)) if !command => {
            drag(ui, v, WHOLE.contains(&port.name.as_str()));
        }
        (Want::Point | Want::Switch, _) => {}
        (_, v) if port.depth <= 1 => typed(ui, env, (node, port, choices), v),
        _ => {}
    }
    if now != before {
        if now.as_str() == Some("") && command {
            node.values.remove(&port.name);
            // The line stays while it is typed in.
            if !port.needed {
                node.values.insert(port.name.clone(), Json::Null);
            }
        } else {
            node.values.insert(port.name.clone(), now);
        }
    }
}

fn drag(ui: &mut Ui, value: &mut Json, whole: bool) {
    let mut v = value.as_f64().unwrap_or_default();
    let field = egui::DragValue::new(&mut v);
    let field = if whole {
        field.speed(0.05).max_decimals(0)
    } else {
        field.speed(0.05).max_decimals(4)
    };
    if ui.add(field).changed() {
        *value = v.into();
    }
}

/// A field to type in, with the texts it takes behind a button.
fn typed(
    ui: &mut Ui,
    env: &Env<'_>,
    (node, port, choices): (&Node, &Port, &[String]),
    value: &mut Json,
) {
    let mut text = match &*value {
        Json::String(t) => t.clone(),
        Json::Number(n) => n.to_string(),
        _ => String::new(),
    };
    let listed = !choices.is_empty() || has_names(node, port);
    let width = ui.available_width() - if listed { 32.0 } else { 8.0 };
    let hint = if port.needed || node.kind != COMMAND {
        String::new()
    } else {
        env.text(&AUTO)
    };
    let edit = kit::edit(&mut text)
        .char_limit(1024)
        .hint_text(hint)
        .desired_width(width.max(24.0));
    let mut changed = ui.add(edit).changed();
    if listed {
        ui.menu_button("…", |ui| {
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    let names = if choices.is_empty() {
                        names_for(env, node, port)
                    } else {
                        choices.iter().map(|c| (c.clone(), env.param(c))).collect()
                    };
                    for (key, name) in names {
                        if ui.button(name).clicked() {
                            text = key;
                            changed = true;
                            ui.close();
                        }
                    }
                });
        })
        .response
        .on_hover_text(env.text(&CHOOSE));
    }
    if changed {
        *value = text.into();
    }
}

/// Whether [`names_for`] has names for an input.
fn has_names(node: &Node, port: &Port) -> bool {
    match port.name.as_str() {
        "storey" | "material" => true,
        "field" => node.kind == COMMAND,
        "name" => node.kind == "value",
        "type" => type_kind(node).is_some(),
        name => port.want == Want::Element && name.contains("level"),
    }
}

fn type_kind(node: &Node) -> Option<TypeKind> {
    let (of, _) = node.what.rsplit_once('.')?;
    TypeKind::of_instance_key(of)
}

/// The texts an input can take from the project, with how they are shown.
fn names_for(env: &Env<'_>, node: &Node, port: &Port) -> Vec<(String, String)> {
    let named = |objects: Vec<std::sync::Arc<arc_doc::Object>>| -> Vec<(String, String)> {
        let mut out: Vec<String> = objects
            .iter()
            .filter_map(|o| types::text(&o.values, 0).map(str::to_owned))
            .collect();
        out.sort_by_key(|n| n.to_lowercase());
        out.dedup();
        out.into_iter().map(|n| (n.clone(), n)).collect()
    };
    match port.name.as_str() {
        "storey" => named(spatial::objects(env.snapshot, types::STOREY)),
        "material" => named(spatial::objects(env.snapshot, types::MATERIAL)),
        "type" => type_kind(node).map_or_else(Vec::new, |kind| {
            named(archbuilder_model::element_type::of_kind(env.snapshot, kind))
        }),
        "field" => PROPERTIES
            .iter()
            .map(|p| ((*p).to_owned(), env.param(p)))
            .collect(),
        "name" => {
            let keys: BTreeSet<&str> = work_item::SOURCES
                .iter()
                .flat_map(|(c, ..)| c.columns())
                .map(|c| c.key)
                .collect();
            let mut out: Vec<(String, String)> = keys
                .into_iter()
                .map(|k| (k.to_owned(), sheet_layout::header(k, env.language)))
                .collect();
            out.sort_by_key(|(_, name)| name.to_lowercase());
            out
        }
        _ => named(spatial::objects(env.snapshot, types::LEVEL)),
    }
}

/// An output with what it gives; a click selects the elements it gives.
fn output(ui: &mut Ui, w: &Window, env: &Env<'_>, (id, name): (u32, &str), done: &mut Vec<Action>) {
    let results = w.worked.as_ref().and_then(|r| r.results.as_ref().ok());
    let given = results
        .and_then(|r| r.given.get(&id))
        .and_then(|g| g.as_ref().ok())
        .and_then(|g| g.get(name));
    let calls = results.and_then(|r| r.calls.get(&id));
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        kit::line(ui, env.param(name));
        let text = match (given, calls) {
            (_, Some(calls)) => env.say(&CALLS, &[("count", whole(*calls))]),
            (Some(data), None) => brief(env, data),
            (None, None) => return,
        };
        let elements: Vec<ObjectId> = given
            .map(Data::flat)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|d| match d {
                Data::Element(id) => Some(id),
                _ => None,
            })
            .filter(|id| spatial::get(env.snapshot, *id).is_some())
            .collect();
        let color = tokens(ui).colors.text_muted;
        let text = egui::RichText::new(text).color(color);
        if elements.is_empty() {
            ui.add(egui::Label::new(text).truncate());
        } else if ui.link(text).clicked() {
            done.push(Action::Intent(
                Intent::new(archbuilder_commands::structure::OBJECT_SELECT)
                    .with("objects", arc_ui::object_list(&elements)),
            ));
        }
    });
}

/// What a value is, in a few words.
fn brief(env: &Env<'_>, data: &Data) -> String {
    let number = |v: f64| schedule::plain((v * 1000.0).round() / 1000.0);
    match data {
        Data::Nothing => String::new(),
        Data::Number(v) => number(*v),
        Data::Text(t) => t.clone(),
        Data::Switch(b) => if *b { "✓" } else { "–" }.to_owned(),
        Data::Point([x, y]) => format!("{}; {}", number(*x), number(*y)),
        Data::Element(_) => env.say(&ELEMENT_COUNT, &[("count", whole(1))]),
        Data::List(_) => {
            let all = data.flat();
            match (all.first(), all.last()) {
                (Some(Data::Element(_)), _) => {
                    env.say(&ELEMENT_COUNT, &[("count", whole(all.len()))])
                }
                (Some(first), Some(last)) if all.len() > 1 => format!(
                    "{} × {} … {}",
                    all.len(),
                    brief(env, first),
                    brief(env, last)
                ),
                (Some(one), _) => brief(env, one),
                _ => "0".to_owned(),
            }
        }
    }
}

/// The values the graph asks for, for whoever only runs it.
fn values(ui: &mut Ui, w: &mut Window, env: &Env<'_>) {
    let mut any = false;
    egui::ScrollArea::vertical().show(ui, |ui| {
        for node in w.edit.nodes.iter_mut().filter(|n| n.asked) {
            any = true;
            let title = env.title(node);
            let ports = archbuilder_model::graph::ports(node);
            ui.push_id(node.id, |ui| {
                kit::field(ui, &title, |ui, _| match ports.first() {
                    Some(port) => value(ui, env, (node, port, &[])),
                    None => chosen(ui, node, env),
                });
            });
        }
        if !any {
            kit::note(ui, &env.text(&NO_VALUES));
        }
        if let Some(failure) = &w.failed {
            let color = tokens(ui).colors.error;
            ui.colored_label(color, env.failure(failure));
        }
    });
}

/// Puts a node on the canvas with values.
fn put(g: &mut Graph, (kind, what): (&str, &str), at: [f64; 2], values: Json, asked: bool) -> u32 {
    let id = g.add(kind, what, at);
    if let Some(node) = g.nodes.iter_mut().find(|n| n.id == id) {
        node.asked = asked;
        if let Json::Object(map) = values {
            node.values = map.into_iter().collect();
        }
    }
    id
}

fn join(g: &mut Graph, (from, output): (u32, &str), (to, input): (u32, &str)) {
    g.wires.push(Wire {
        from,
        output: output.to_owned(),
        to,
        input: input.to_owned(),
    });
}

/// Columns on a grid of points.
fn columns() -> Graph {
    let mut g = Graph::new();
    let origin = put(
        &mut g,
        ("point", ""),
        [0.0, 0.0],
        json!({"value": [0.0, 0.0]}),
        true,
    );
    let apart = put(
        &mut g,
        ("number", ""),
        [0.0, 120.0],
        json!({"value": 5.0}),
        true,
    );
    let grid = put(&mut g, ("grid", ""), [290.0, 0.0], json!({}), false);
    let make = put(
        &mut g,
        (COMMAND, "archbuilder.column.create"),
        [580.0, 0.0],
        json!({"height": "3"}),
        false,
    );
    join(&mut g, (origin, "point"), (grid, "origin"));
    join(&mut g, (apart, "number"), (grid, "x"));
    join(&mut g, (apart, "number"), (grid, "y"));
    join(&mut g, (grid, "points"), (make, "at"));
    g
}

/// Four walls around a rectangle.
fn walls() -> Graph {
    let mut g = Graph::new();
    let origin = put(
        &mut g,
        ("point", ""),
        [0.0, 0.0],
        json!({"value": [0.0, 0.0]}),
        true,
    );
    let width = put(
        &mut g,
        ("number", ""),
        [0.0, 120.0],
        json!({"value": 8.0}),
        true,
    );
    let outline = put(&mut g, ("rectangle", ""), [290.0, 0.0], json!({}), false);
    let sides = put(&mut g, ("segments", ""), [580.0, 0.0], json!({}), false);
    let make = put(
        &mut g,
        (COMMAND, "archbuilder.wall.create"),
        [870.0, 0.0],
        json!({"height": "3"}),
        false,
    );
    join(&mut g, (origin, "point"), (outline, "origin"));
    join(&mut g, (width, "number"), (outline, "width"));
    join(&mut g, (outline, "points"), (sides, "points"));
    join(&mut g, (sides, "starts"), (make, "start"));
    join(&mut g, (sides, "ends"), (make, "end"));
    g
}

/// What a run of [`GRAPH_RUN`] asks for: the graph's record and its nodes.
///
/// # Errors
/// `ab.model.graph_unreadable` when the parameters name no graph.
pub fn asked(intent: &Intent, snapshot: &Snapshot) -> Result<(ObjectId, Graph)> {
    let unreadable = || Error::new(archbuilder_model::error::codes::GRAPH_UNREADABLE);
    let text = |key: &str| intent.params.get(key).and_then(Json::as_str);
    let record = match (text("graph"), text("name")) {
        (Some(id), _) => id.parse().ok().and_then(|id| spatial::get(snapshot, id)),
        (_, Some(name)) => archbuilder_model::graph::all(snapshot)
            .into_iter()
            .find(|g| {
                types::text(&g.values, at::NAME)
                    .is_some_and(|n| archbuilder_model::names::same(n, name))
            }),
        _ => None,
    }
    .ok_or_else(unreadable)?;
    let graph = match text("text") {
        Some(text) => Graph::parse(text)?,
        None => archbuilder_model::graph::of(&record),
    };
    Ok((record.id, graph))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;

    #[test]
    fn the_examples_can_be_read_back_and_have_an_order() {
        for graph in [columns(), walls()] {
            assert_eq!(Graph::parse(&graph.to_text()).unwrap(), graph);
            assert_eq!(graph.order().unwrap().len(), graph.nodes.len());
        }
    }
}
