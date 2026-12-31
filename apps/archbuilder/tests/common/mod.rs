//! The windowed shell driven headless, for tests: frames, typed lines, keys, menu commands and
//! the labels the window shows.

#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::panic,
    clippy::cast_possible_truncation,
    reason = "tests; not every test file uses every helper; pixel positions fit f32"
)]

use std::collections::BTreeMap;
use std::sync::Arc;

use arc_app::application::{AppConfig, Application};
use arc_app::recent::RecentFiles;
use arc_app::shell::{FrameInput, Shell};
use arc_base::{IdGenerator, Limits};
use arc_doc::package::LockOwner;
use arc_ui::Intent;
use arc_ui::egui::{self, accesskit};
use archbuilder_model::spatial;
use archbuilder_model::types::WALL;

fn texts(shape: &egui::Shape, found: &mut Vec<(String, egui::Rect)>) {
    match shape {
        egui::Shape::Text(t) => found.push((
            t.galley.text().to_owned(),
            egui::Rect::from_min_size(t.pos, t.galley.size()),
        )),
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| texts(s, found)),
        _ => {}
    }
}

/// The families of wall shapes and the ways of each, in the order a family goes through them.
const FAMILIES: [(&str, &[&str]); 4] = [
    ("Line", &["Chained lines", "Single lines", "Path"]),
    ("Polygon", &["Polygon", "Outer polygon"]),
    (
        "Arc shapes",
        &["Center arc", "Arc by ends", "Tangent arc", "Rounded corner"],
    ),
    ("Pick", &["Along a line", "Against a face"]),
];

pub struct Ui {
    pub app: Application,
    shell: Shell,
    ctx: egui::Context,
    pub localizer: arc_app::locale::Localizer,
    /// The texts of the last frame, the labels on the canvas among them.
    pub painted: Vec<String>,
    /// The same texts with where each stands, when it is not turned.
    pub placed: Vec<(String, egui::Rect)>,
    /// What the last frame painted: the drawing's overlays are not in the accessibility tree.
    pub shapes: Vec<egui::epaint::ClippedShape>,
    /// The pointer shape the last frame asked for.
    pub cursor: egui::CursorIcon,
    /// Whether another window has the focus.
    pub unfocused: bool,
    /// The interface language the frames are drawn in.
    pub language: &'static str,
    /// The height of the window: a test whose picks need the room the view tabs and the view bar
    /// take from the viewport makes it higher.
    pub height: f32,
    _dir: TempDir,
    /// What the window asked the platform for since it opened (dialogs among them).
    pub requests: Vec<arc_app::shell::Request>,
}

struct TempDir(std::path::PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Ui {
    pub fn new(name: &str) -> Self {
        Self::with_notices(name, Vec::new())
    }

    /// The window of a start-up that left `notices` to show.
    pub fn with_notices(name: &str, notices: Vec<String>) -> Self {
        let dir =
            std::env::temp_dir().join(format!("archbuilder-enter-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let owner = LockOwner {
            user: "test".into(),
            host: "test".into(),
            application: "archbuilder tests".into(),
            time_unix_ms: 0,
        };
        let product = archbuilder::product_with(
            Arc::new(arc_command::FixedClock(0)),
            owner,
            Arc::new(std::sync::Mutex::new(notices)),
        )
        .unwrap();
        // Ids of their own for each test: temporary hides are kept by view id for the whole
        // process, and tests run beside each other.
        let mut next = name
            .bytes()
            .fold(90_u64, |h, b| h.wrapping_mul(31).wrapping_add(u64::from(b)));
        let mut app = Application::new(
            product,
            AppConfig {
                data_dir: dir.clone(),
                limits: Limits::DEFAULT,
                id_generators: Box::new(move || {
                    next = next.wrapping_add(1);
                    IdGenerator::seeded(next)
                }),
                recent: RecentFiles::new(4),
            },
        );
        app.new_document_in("en").unwrap();
        let shell = Shell::new(&app, archbuilder::config(1).unwrap(), None);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let localizer = archbuilder::localizer(&["en-US".to_owned()]).unwrap();
        let mut ui = Self {
            app,
            shell,
            ctx,
            localizer,
            shapes: Vec::new(),
            unfocused: false,
            cursor: egui::CursorIcon::Default,
            painted: Vec::new(),
            placed: Vec::new(),
            language: "en",
            height: 800.0,
            requests: Vec::new(),
            _dir: TempDir(dir),
        };
        ui.frame(Vec::new(), Vec::new());
        ui.frame(Vec::new(), Vec::new());
        ui
    }

    pub fn frame(&mut self, events: Vec<egui::Event>, menu: Vec<Intent>) -> Vec<accesskit::Node> {
        let images = BTreeMap::new();
        let mut out = self.shell.frame(
            &mut self.app,
            &self.ctx,
            FrameInput {
                raw: egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, self.height),
                    )),
                    events,
                    focused: !self.unfocused,
                    ..Default::default()
                },
                time: 1.0,
                localize: &self.localizer,
                language: self.language,
                images: &images,
                menu_intents: menu,
                native_menu: false,
            },
        );
        out.full.textures_delta.clear();
        self.requests.append(&mut out.requests);
        self.cursor = out.full.platform_output.cursor_icon;
        self.placed.clear();
        for clipped in &out.full.shapes {
            texts(&clipped.shape, &mut self.placed);
        }
        self.painted = self.placed.iter().map(|(text, _)| text.clone()).collect();
        self.shapes = std::mem::take(&mut out.full.shapes);
        out.full
            .platform_output
            .accesskit_update
            .map(|u| u.nodes.into_iter().map(|(_, n)| n).collect())
            .unwrap_or_default()
    }

    /// The control of the running tool named `label`, on its ribbon tab or in the options strip.
    /// A family of wall shapes stands for its way in use, else its first.
    pub fn offered(&mut self, label: &str) -> Option<accesskit::Node> {
        let nodes = self.frame(Vec::new(), Vec::new());
        let named = |name: &str| {
            nodes.iter().find(|n| {
                matches!(
                    n.role(),
                    accesskit::Role::Button | accesskit::Role::ComboBox
                ) && n
                    .label()
                    .is_some_and(|l| l == name || l.starts_with(&format!("{name} (")))
            })
        };
        let Some((_, ways)) = FAMILIES.iter().find(|(family, _)| *family == label) else {
            return named(label).cloned();
        };
        let used = |name: &&str| {
            named(name).is_some_and(|n| n.toggled() == Some(accesskit::Toggled::True))
        };
        let at = ways.iter().position(used).unwrap_or(0);
        ways.get(at).and_then(|name| named(name)).cloned()
    }

    /// Clicks the control named `label`. A family of wall shapes goes on to its next way while one
    /// of them is in use.
    pub fn choose(&mut self, label: &str) {
        let mut found = self.offered(label);
        if let Some((_, ways)) = FAMILIES.iter().find(|(family, _)| *family == label)
            && let Some(node) = &found
            && node.toggled() == Some(accesskit::Toggled::True)
        {
            let at = ways.iter().position(|w| node.label() == Some(w));
            let next = ways[at.map_or(0, |at| (at + 1) % ways.len())];
            found = self.offered(next);
        }
        let node = found.unwrap_or_else(|| panic!("no control {label}"));
        let b = node.bounds().unwrap();
        let at = egui::pos2(
            f64::midpoint(b.x0, b.x1) as f32,
            f64::midpoint(b.y0, b.y1) as f32,
        );
        self.frame(click_at(at), Vec::new());
        self.frame(Vec::new(), Vec::new());
    }

    /// Replaces the text of the field of the ribbon labelled `label` and presses Enter; false when
    /// the tab shows no such field.
    pub fn fill(&mut self, label: &str, value: &str) -> bool {
        let nodes = self.frame(Vec::new(), Vec::new());
        // The field just after a text that reads `label`, on its row.
        let fields: Vec<accesskit::Rect> = nodes
            .iter()
            .filter(|n| n.role() == accesskit::Role::TextInput)
            .filter_map(accesskit::Node::bounds)
            .collect();
        let beside = nodes
            .iter()
            .filter(|n| n.label().or_else(|| n.value()) == Some(label))
            .filter_map(accesskit::Node::bounds)
            .find_map(|c| {
                fields
                    .iter()
                    .find(|b| (b.y0 - c.y0).abs() < 12.0 && (0.0..40.0).contains(&(b.x0 - c.x1)))
            });
        let Some(b) = beside else {
            return false;
        };
        let at = egui::pos2(
            f64::midpoint(b.x0, b.x1) as f32,
            f64::midpoint(b.y0, b.y1) as f32,
        );
        self.frame(click_at(at), Vec::new());
        let select_all = egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        };
        self.frame(vec![select_all], Vec::new());
        self.frame(vec![egui::Event::Text(value.into())], Vec::new());
        self.key(egui::Key::Enter);
        true
    }

    /// Focuses the command line and types `text` into it, without Enter.
    pub fn type_text(&mut self, text: &str) {
        let nodes = self.frame(Vec::new(), Vec::new());
        let input = command_field(&nodes);
        self.frame(click_at(center(input)), Vec::new());
        self.frame(vec![egui::Event::Text(text.into())], Vec::new());
        self.frame(Vec::new(), Vec::new());
        self.frame(Vec::new(), Vec::new());
    }

    pub fn key(&mut self, key: egui::Key) {
        let press = |pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(vec![press(true), press(false)], Vec::new());
        self.frame(Vec::new(), Vec::new());
    }

    pub fn line(&mut self, text: &str) {
        self.type_text(text);
        self.key(egui::Key::Enter);
    }

    pub fn menu(&mut self, command: &str) {
        self.frame(Vec::new(), vec![Intent::new(command)]);
        self.frame(Vec::new(), Vec::new());
    }

    /// A primary click in the middle of the viewport.
    pub fn click_viewport(&mut self) {
        self.frame(click_at(egui::pos2(300.0, 420.0)), Vec::new());
        self.frame(Vec::new(), Vec::new());
    }

    pub fn walls(&self) -> usize {
        let tab = self.app.active().unwrap();
        let snapshot = self.app.tab(tab).unwrap().document().snapshot();
        spatial::objects(&snapshot, WALL).len()
    }

    /// The label beside the command line's input: the prompt asked, else `Command`.
    pub fn prompt(&mut self) -> String {
        let nodes = self.frame(Vec::new(), Vec::new());
        let input = command_field(&nodes).bounds().unwrap();
        nodes
            .iter()
            .filter(|n| n.role() == accesskit::Role::Label)
            .filter(|n| {
                n.bounds().is_some_and(|b| {
                    b.x1 <= input.x0 + 1.0 && b.y0 >= input.y0 - 8.0 && b.y0 <= input.y1
                })
            })
            .filter_map(|n| n.label().or_else(|| n.value()))
            .collect::<Vec<_>>()
            .join(" ")
            .replace(['\u{2068}', '\u{2069}'], "")
    }

    /// A rectangle of four walls, typed, ending the chain with Escape.
    /// Takes a panel out of the window.
    pub fn close_panel(&mut self, id: &str) {
        self.shell.layout_mut().close(id).unwrap();
    }

    pub fn draw_walls(&mut self) {
        self.line("wall");
        for point in ["0,0", "4,0", "4,3", "0,3", "0,0"] {
            self.line(point);
        }
        self.key(egui::Key::Escape);
        assert_eq!(self.walls(), 4);
    }
}

/// The field of the command line: the widest one of the window. Its place tells nothing, since a
/// field scrolled out of a panel may lie below it.
pub fn command_field(nodes: &[accesskit::Node]) -> &accesskit::Node {
    let width = |n: &accesskit::Node| n.bounds().map_or(0.0, |b| b.x1 - b.x0);
    nodes
        .iter()
        .filter(|n| n.role() == accesskit::Role::TextInput)
        .max_by(|a, b| width(a).total_cmp(&width(b)))
        .unwrap()
}

pub fn center(node: &accesskit::Node) -> egui::Pos2 {
    let b = node.bounds().unwrap();
    egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)
}

pub fn click_at(at: egui::Pos2) -> Vec<egui::Event> {
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    vec![egui::Event::PointerMoved(at), button(true), button(false)]
}

impl Ui {
    /// Every label the window shows, joined.
    pub fn labels(&mut self) -> String {
        self.frame(Vec::new(), Vec::new())
            .iter()
            .filter(|n| n.role() == accesskit::Role::Label)
            .filter_map(|n| n.label().or_else(|| n.value()))
            .collect::<Vec<_>>()
            .join("\n")
            .replace(['\u{2068}', '\u{2069}'], "")
    }
}

impl Ui {
    /// Runs `command` with `params` as a menu would.
    pub fn invoke(&mut self, command: &str, params: serde_json::Value) {
        let mut intent = Intent::new(command);
        intent.params = params.as_object().cloned().unwrap_or_default();
        self.frame(Vec::new(), vec![intent]);
        self.frame(Vec::new(), Vec::new());
    }

    /// How many objects of the kind `key` the active document holds.
    pub fn count(&self, key: &str) -> usize {
        let tab = self.app.active().unwrap();
        let snapshot = self.app.tab(tab).unwrap().document().snapshot();
        spatial::objects(&snapshot, key).len()
    }

    /// How many objects the active tab has selected, as the controller last published it.
    pub fn selected(&mut self) -> usize {
        self.frame(Vec::new(), Vec::new());
        archbuilder::chrome::selected(self.app.active().unwrap())
    }
}

impl Ui {
    /// Runs `command` on the active document, outside the window, and returns what it made.
    pub fn run(&mut self, command: &str, params: serde_json::Value) -> serde_json::Value {
        let tab = self.app.active().unwrap();
        let session = arc_command::Session::new(
            arc_command::Surface::Ui,
            [arc_command::Permission::Read, arc_command::Permission::Edit],
        );
        let invocation = arc_command::Invocation {
            seed: 11,
            ..arc_command::Invocation::new(command, params)
        };
        let value = arc_command::Invoker::new(&self.app.product().headless().registry)
            .invoke(self.app.tab(tab).unwrap().document(), &session, invocation)
            .unwrap()
            .value;
        self.frame(Vec::new(), Vec::new());
        value
    }

    /// The camera of the viewport.
    pub fn camera(&self) -> arc_geom::view::ViewFrame {
        let tab = self.app.active().unwrap();
        *self.shell.view(tab).unwrap().camera()
    }

    /// Where the model point `p` shows in the window.
    pub fn screen(&mut self, p: [f64; 3]) -> egui::Pos2 {
        let nodes = self.frame(Vec::new(), Vec::new());
        let canvas = nodes
            .iter()
            .find(|n| n.role() == accesskit::Role::Canvas)
            .and_then(accesskit::Node::bounds)
            .unwrap();
        let camera = self.camera();
        let (w, h) = (canvas.x1 - canvas.x0, canvas.y1 - canvas.y0);
        let ndc = camera
            .project(&arc_base::math::Point3::new(p[0], p[1], p[2]), w / h)
            .unwrap();
        egui::pos2(
            (canvas.x0 + (ndc.x + 1.0) / 2.0 * w) as f32,
            (canvas.y0 + (1.0 - ndc.y) / 2.0 * h) as f32,
        )
    }

    /// The pointer at `at`, one frame.
    pub fn point(&mut self, at: egui::Pos2) {
        self.frame(vec![egui::Event::PointerMoved(at)], Vec::new());
    }

    /// The window gains or loses the focus, one frame.
    pub fn focus(&mut self, focused: bool) {
        self.unfocused = !focused;
        self.frame(vec![egui::Event::WindowFocused(focused)], Vec::new());
    }

    /// A button pressed or let go at `at`, one frame.
    pub fn button(&mut self, at: egui::Pos2, button: egui::PointerButton, pressed: bool) {
        let event = egui::Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(vec![egui::Event::PointerMoved(at), event], Vec::new());
    }

    /// A press at `from` moved to `to`, the button still down.
    pub fn drag(&mut self, from: egui::Pos2, to: egui::Pos2) {
        self.point(from);
        self.button(from, egui::PointerButton::Primary, true);
        self.point(from + (to - from) * 0.5);
        self.point(to);
    }

    /// The button let go at `at`.
    pub fn drop_at(&mut self, at: egui::Pos2) {
        self.button(at, egui::PointerButton::Primary, false);
        self.frame(Vec::new(), Vec::new());
    }

    pub fn select(&mut self, ids: &[arc_base::ObjectId]) {
        let ids: Vec<String> = ids.iter().map(ToString::to_string).collect();
        self.invoke(
            arc_app::commands::SELECT_SET,
            serde_json::json!({ "objects": ids }),
        );
    }

    /// The selection of the active tab.
    pub fn selection(&mut self) -> Vec<arc_base::ObjectId> {
        self.frame(Vec::new(), Vec::new());
        let tab = self.app.active().unwrap();
        self.shell.view(tab).unwrap().selection().to_vec()
    }

    pub fn snapshot(&self) -> arc_doc::Snapshot {
        let tab = self.app.active().unwrap();
        self.app.tab(tab).unwrap().document().snapshot()
    }

    /// The context of the window, for what a test sets on it.
    pub fn ctx(&self) -> &egui::Context {
        &self.ctx
    }
}
