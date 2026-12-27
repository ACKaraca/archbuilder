//! The assistance panel through the windowed shell: a building with one click and no input, and a
//! change asked of a model that a server on this machine plays.

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests")]

mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

use arc_app::settings::{Scope, SettingValue};
use arc_base::ObjectId;
use arc_base::id::Identifier as _;
use archbuilder_model::types;
use common::{Ui, center, click_at};
use serde_json::{Value, json};

/// How long a building may take on a busy machine.
const WAIT: Duration = Duration::from_secs(300);

/// Waits until a widget with this text is there and gives its place.
fn wait(ui: &mut Ui, text: &str) -> arc_ui::egui::Pos2 {
    let start = Instant::now();
    loop {
        let nodes = ui.frame(Vec::new(), Vec::new());
        let named = |n: &&arc_ui::egui::accesskit::Node| {
            n.label().is_some_and(|l| l == text) || n.value().is_some_and(|v| v == text)
        };
        // A request in the conversation can read like the button that sent it.
        let button = |n: &&arc_ui::egui::accesskit::Node| {
            named(n) && n.role() == arc_ui::egui::accesskit::Role::Button && n.bounds().is_some()
        };
        let node = nodes.iter().rfind(button);
        if let Some(node) =
            node.or_else(|| nodes.iter().rfind(|n| named(n) && n.bounds().is_some()))
        {
            return center(node);
        }
        let seen: Vec<_> = nodes
            .iter()
            .filter_map(|n| n.label().or(n.value()))
            .collect();
        assert!(start.elapsed() < WAIT, "{text}: {seen:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn click(ui: &mut Ui, text: &str) {
    // The panels take a frame to settle around a widget that is new.
    wait(ui, text);
    let at = wait(ui, text);
    ui.frame(click_at(at), Vec::new());
    ui.frame(Vec::new(), Vec::new());
}

/// Opens the window that describes a building and presses one of its buttons.
fn design(ui: &mut Ui, button: &str) {
    click(ui, "Design a building");
    click(ui, button);
}

/// Applies the proposal and waits for its end.
fn apply(ui: &mut Ui) {
    click(ui, "Apply");
    let start = Instant::now();
    let running = |ui: &mut Ui| {
        let nodes = ui.frame(Vec::new(), Vec::new());
        nodes.iter().any(|n| n.label() == Some("Discard"))
    };
    while running(ui) {
        assert!(start.elapsed() < WAIT);
    }
}

fn undo(ui: &Ui) {
    let tab = ui.app.active().unwrap();
    assert!(ui.app.undo(tab).unwrap());
}

#[test]
fn one_click_without_input_designs_a_building_and_one_undo_removes_it() {
    let mut ui = Ui::new("assist-design");
    ui.line("assistant");
    design(&mut ui, "Design");
    wait(&mut ui, "Apply");
    assert_eq!(ui.walls(), 0);
    apply(&mut ui);
    assert!(ui.walls() > 8, "{}", ui.walls());
    assert!(ui.count(types::ROOM) > 4 && ui.count(types::ROOF) > 0);
    undo(&ui);
    assert_eq!((ui.walls(), ui.count(types::ROOM)), (0, 0));

    design(&mut ui, "Design");
    click(&mut ui, "Discard");
    assert_eq!(ui.walls(), 0);
}

/// Four walls of a room of 6 by 4 meters on the layer `K1`, laid under every plan.
fn lay_room(ui: &Ui) {
    use archbuilder_model::types::underlay as field;
    use archbuilder_model::underlay::{Drawing, Path, drawing_value};

    let snapshot = ui.snapshot();
    let site = archbuilder_model::spatial::site(&snapshot).unwrap().id;
    let square = |d: f32| Path {
        layer: 0,
        color: [255; 3],
        weight: 0,
        filled: false,
        points: [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, 0.0)]
            .map(|(x, y): (f32, f32)| [d + x * (6.0 - 2.0 * d), d + y * (4.0 - 2.0 * d)])
            .to_vec(),
    };
    let drawing = Drawing {
        layers: vec!["K1".to_owned()],
        paths: vec![square(0.0), square(0.2)],
        ..Drawing::default()
    };
    let text = |v: &str| Some(arc_doc::Value::String(v.to_owned()));
    let kind = snapshot.registry().get(types::UNDERLAY).unwrap();
    let fields = kind.schema.fields.iter();
    let mut values: Vec<_> = fields.map(|f| f.default.clone()).collect();
    values[field::NAME] = text("Ground plan");
    values[field::PATH] = text("plan.dxf");
    values[field::KIND] = text("dxf");
    values[field::HASH] = text("0");
    values[field::X] = Some(types::length(0.0));
    values[field::Y] = Some(types::length(0.0));
    values[field::ROTATION] = Some(archbuilder_model::link::angle(0.0));
    values[field::SCALE] = Some(arc_doc::Value::F64(1.0));
    values[field::DRAWING] = Some(drawing_value(&drawing));
    let tab = ui.app.active().unwrap();
    let document = ui.app.tab(tab).unwrap().document();
    let made = document.submit(move |txn| {
        let header = arc_doc::Header {
            owner: Some(site),
            ..arc_doc::Header::default()
        };
        txn.create(types::UNDERLAY, ObjectId::from_u128(0xF2), header, values)
    });
    made.wait().unwrap();
}

#[test]
fn the_lines_of_an_underlay_become_walls_and_a_room_that_one_undo_removes() {
    let mut ui = Ui::new("assist-trace");
    ui.line("archbuilder.view.trace");
    wait(&mut ui, "Model from an underlay");
    let said = ui.labels();
    assert!(said.contains("no drawing under the plans"), "{said}");
    lay_room(&ui);
    // The button works again while the window is open.
    ui.line("archbuilder.view.trace");
    wait(&mut ui, "K1");
    click(&mut ui, "Make the model");
    wait(&mut ui, "Apply");
    assert_eq!(ui.walls(), 0);
    apply(&mut ui);
    assert_eq!((ui.walls(), ui.count(types::ROOM)), (4, 1));
    undo(&ui);
    assert_eq!((ui.walls(), ui.count(types::ROOM)), (0, 0));
}

#[test]
fn another_kind_of_building_has_layouts_to_choose_from_and_stop_takes_all_back() {
    let mut ui = Ui::new("assist-kinds");
    ui.line("assistant");
    click(&mut ui, "Design a building");
    click(&mut ui, "As described");
    click(&mut ui, "Health centre");
    click(&mut ui, "Design");
    wait(&mut ui, "Apply");
    let choice = |ui: &mut Ui, number: &str| {
        let nodes = ui.frame(Vec::new(), Vec::new());
        nodes
            .iter()
            .filter_map(|n| n.label())
            .find(|l| l.contains(number) && l.ends_with("usable"))
            .map(str::to_owned)
    };
    let second = choice(&mut ui, "\u{2068}2\u{2069}: ").unwrap();
    assert!(choice(&mut ui, "\u{2068}3\u{2069}: ").is_some());
    click(&mut ui, &second);
    wait(&mut ui, "Apply");

    click(&mut ui, "Apply");
    // The commands run between the frames.
    let mut frames = 0;
    while ui.walls() == 0 {
        ui.frame(Vec::new(), Vec::new());
        frames += 1;
        assert!(frames < 100);
    }
    click(&mut ui, "Stop");
    wait(&mut ui, "Apply");
    assert_eq!((ui.walls(), ui.count(types::ROOM)), (0, 0));

    apply(&mut ui);
    assert!(ui.count(types::ROOM) > 20, "{}", ui.count(types::ROOM));
    undo(&ui);
    assert_eq!((ui.walls(), ui.count(types::ROOM)), (0, 0));
}

/// Answers one request with each reply.
fn serve(replies: Vec<Value>) -> (String, std::thread::JoinHandle<Vec<Value>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/v1", listener.local_addr().unwrap());
    let served = std::thread::spawn(move || {
        let mut bodies = Vec::new();
        for reply in replies {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                if line.trim().is_empty() {
                    break;
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            bodies.push(serde_json::from_slice(&body).unwrap());
            let text = reply.to_string();
            let head = "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nconnection: close";
            write!(
                stream,
                "{head}\r\ncontent-length: {}\r\n\r\n{text}",
                text.len()
            )
            .unwrap();
        }
        bodies
    });
    (address, served)
}

fn call(name: &str, input: &Value) -> Value {
    json!({ "choices": [{ "finish_reason": "tool_calls", "message": { "content": null, "tool_calls": [
        { "id": "a", "type": "function", "function": { "name": name, "arguments": input.to_string() } }
    ] } }] })
}

/// Lets the assistant ask the model at `url`, without a log.
fn connect(ui: &mut Ui, url: &str) {
    for (key, value) in [("provider", "chat"), ("url", url), ("model", "m")] {
        let key = format!("archbuilder.assist.{key}");
        let value = SettingValue::Text(value.to_owned());
        ui.app.settings_mut().set(Scope::User, &key, value).unwrap();
    }
    let off = SettingValue::Bool(false);
    ui.app
        .settings_mut()
        .set(Scope::User, "archbuilder.assist.log", off)
        .unwrap();
}

#[test]
fn a_message_goes_on_from_the_open_proposal_and_a_failed_one_leaves_it_open() {
    let mut ui = Ui::new("assist-follow");
    ui.draw_walls();
    let set = |field: &str, value: f64| {
        let params = json!({ "objects": { "$found": "f1" }, "field": field, "value": value });
        json!({ "command": "archbuilder.property.set", "params": params })
    };
    let (url, served) = serve(vec![
        call("find_objects", &json!({ "kind": "wall" })),
        call("run_command", &set("height", 2.7)),
        call("finish", &json!({ "summary": "Four walls are lower." })),
        call("find_objects", &json!({ "kind": "wall" })),
        call("run_command", &set("base_offset", 0.1)),
        call("finish", &json!({ "summary": "They stand higher too." })),
    ]);
    connect(&mut ui, &url);
    ui.line("assistant");
    design(&mut ui, "Design with the model");
    wait(&mut ui, "Four walls are lower.");
    wait(&mut ui, "Apply");
    design(&mut ui, "Design with the model");
    wait(&mut ui, "They stand higher too.");
    assert_eq!(served.join().unwrap().len(), 6);
    // Nobody answers any more: the proposal stays.
    design(&mut ui, "Design with the model");
    apply(&mut ui);
    let tab = ui.app.active().unwrap();
    let snapshot = ui.app.tab(tab).unwrap().document().snapshot();
    let walls = archbuilder_model::spatial::objects(&snapshot, types::WALL);
    assert_eq!(walls.len(), 4);
    for wall in walls {
        let meters = |at| types::meters(&wall.values, at).unwrap();
        assert!((meters(types::wall::HEIGHT) - 2.7).abs() < 1e-9);
        assert!((meters(types::wall::BASE_OFFSET) - 0.1).abs() < 1e-9);
    }
    undo(&ui);
    assert_eq!(ui.count(types::SELECTION_SET), 0);
}

#[test]
fn a_connected_model_proposes_and_the_person_applies() {
    let mut ui = Ui::new("assist-ask");
    ui.draw_walls();
    let walls = json!({ "command": "archbuilder.property.set",
        "params": { "objects": { "$found": "f1" }, "field": "height", "value": 2.7 } });
    let (url, served) = serve(vec![
        call("find_objects", &json!({ "kind": "wall" })),
        call("run_command", &walls),
        call("finish", &json!({ "summary": "Four walls are lower." })),
    ]);
    connect(&mut ui, &url);
    ui.line("assistant");
    design(&mut ui, "Design with the model");
    wait(&mut ui, "Four walls are lower.");
    assert_eq!(served.join().unwrap().len(), 3);
    let heights = |ui: &Ui| -> Vec<f64> {
        let tab = ui.app.active().unwrap();
        let snapshot = ui.app.tab(tab).unwrap().document().snapshot();
        archbuilder_model::spatial::objects(&snapshot, types::WALL)
            .iter()
            .map(|w| types::meters(&w.values, types::wall::HEIGHT).unwrap())
            .collect()
    };
    assert!(heights(&ui).iter().all(|h| *h > 2.8));
    apply(&mut ui);
    assert!(heights(&ui).iter().all(|h| (*h - 2.7).abs() < 1e-9));
    assert_eq!(ui.count(types::SELECTION_SET), 1);
    undo(&ui);
    assert!(heights(&ui).iter().all(|h| *h > 2.8));
    assert_eq!(ui.count(types::SELECTION_SET), 0);
}
