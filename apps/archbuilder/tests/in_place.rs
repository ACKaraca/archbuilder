//! An element modeled in place through the window, headless: the dialog, forms drawn in the plan
//! and on a face in 3D, their handles, undo inside the session, Cancel and Finish.

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests")]

mod common;

use arc_ui::egui::{self, PointerButton};
use archbuilder::in_place::{self, Session, Tool};
use archbuilder::shortcuts::ui;
use archbuilder_model::family::def::FormKind;
use archbuilder_model::family::forming;
use archbuilder_model::family::loaded::{Component, families, place};
use archbuilder_model::spatial;
use archbuilder_model::types::{COMPONENT, MASS};
use common::{Ui, center, click_at};
use serde_json::json;

fn with<R>(ui: &Ui, f: impl FnOnce(&mut Session) -> R) -> R {
    in_place::with(ui.app.active().unwrap(), f).unwrap()
}

fn open(ui: &Ui) -> bool {
    in_place::active(ui.app.active().unwrap())
}

fn dump(ui: &Ui) -> Vec<String> {
    let snapshot = ui.snapshot();
    let mut all: Vec<String> = snapshot
        .iter()
        .map(|(_, o)| format!("{} {:?}", o.id, o.values))
        .collect();
    all.sort();
    all
}

fn click(ui: &mut Ui, at: [f64; 3]) {
    let at = ui.screen(at);
    ui.point(at);
    ui.button(at, PointerButton::Primary, true);
    ui.button(at, PointerButton::Primary, false);
    ui.frame(Vec::new(), Vec::new());
}

fn plan(ui: &mut Ui) {
    ui.invoke(ui::OPEN_VIEW, json!({"view": "plan"}));
}

fn look(ui: &mut Ui, eye: [f64; 3], target: [f64; 3]) {
    let view = ui.run(
        "archbuilder.view.create_3d",
        json!({"eye": eye, "target": target}),
    );
    let view = view["view"].as_str().unwrap().to_owned();
    ui.invoke(ui::OPEN_VIEW, json!({"view": view}));
}

/// The bodies of the session together have the volume `want`.
#[track_caller]
fn holds(ui: &Ui, want: f64, by: f64) {
    let (volume, state) = with(ui, |s| {
        let forms: Vec<_> = s
            .def
            .forms
            .iter()
            .map(|f| {
                (
                    &f.key,
                    f.kind,
                    forming::drawing(&s.def, &f.key, forming::Part::Base)
                        .unwrap()
                        .loops,
                )
            })
            .collect();
        (
            s.volume(),
            format!("{:?} {forms:?} {:?}", s.tool, s.problem()),
        )
    });
    assert!(
        (volume - want).abs() <= by,
        "{volume} instead of {want}: {state} {}",
        ui.painted.join("|")
    );
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1.0e-6
}

// One test: the sessions of a program are kept by tab, and the tabs of two windows of one test
// process have the same numbers.
#[test]
#[allow(clippy::too_many_lines, reason = "one session after the other")]
fn an_element_is_modeled_from_the_dialog_to_the_project() {
    let mut ui = Ui::new("in-place");
    plan(&mut ui);
    // The button opens the dialog; its own button starts the session.
    ui.line("inplace");
    // A window takes its size in its first frames.
    ui.frame(Vec::new(), Vec::new());
    ui.frame(Vec::new(), Vec::new());
    let nodes = ui.frame(Vec::new(), Vec::new());
    let start = nodes
        .iter()
        .find(|n| n.label() == Some("Start modeling"))
        .unwrap();
    let at = center(start);
    ui.frame(click_at(at), Vec::new());
    ui.frame(Vec::new(), Vec::new());
    assert!(open(&ui));
    let untouched = dump(&ui);
    // An extrusion by two clicked corners and Enter.
    ui.line("extrude");
    assert!(ui.prompt().contains("closed outlines"), "{}", ui.prompt());
    // The window of the session lies over the left of the plan.
    click(&mut ui, [9.0, 3.0, 0.0]);
    click(&mut ui, [13.0, 4.0, 0.0]);
    ui.key(egui::Key::Enter);
    let state = with(&ui, |s| {
        format!("{} {:?} {:?}", s.volume(), s.tool, s.def.profiles)
    });
    assert!(state.starts_with("12"), "{state} {}", ui.painted.join("|"));
    // A void typed: its first corner and its size, then through the whole height.
    ui.line("inplace void");
    ui.line("extrude");
    ui.line("10,2.5");
    with(&ui, |s| s.cursor = Some([15.0, 9.0]));
    ui.line("1,2");
    ui.key(egui::Key::Enter);
    holds(&ui, 9.0, 1.0e-6);
    // Undo and redo go through the session, form by form, and not through the document.
    ui.menu(arc_app::commands::EDIT_UNDO);
    holds(&ui, 12.0, 1.0e-6);
    ui.menu(arc_app::commands::EDIT_REDO);
    holds(&ui, 9.0, 1.0e-6);
    // What crosses itself is refused with a message, and what is drawn stays.
    ui.line("inplace solid");
    let forms = with(&ui, |s| s.def.forms.len());
    with(&ui, |s| s.selected.clear());
    ui.line("extrude");
    ui.line("line");
    for p in [[10.0, 6.0], [12.0, 8.0], [12.0, 6.0], [10.0, 8.0]] {
        with(&ui, |s| {
            if let Tool::Draw(d) = &mut s.tool {
                d.open.points.push(p);
                d.open.bulges.push(0.0);
            }
        });
    }
    ui.key(egui::Key::Enter);
    assert!(ui.labels().contains("cannot be built"), "{}", ui.labels());
    assert_eq!(with(&ui, |s| s.def.forms.len()), forms);
    ui.key(egui::Key::Escape);
    ui.key(egui::Key::Escape);
    // A tool of the model waits.
    ui.menu("archbuilder.wall.create");
    assert!(ui.labels().contains("Finish or cancel"));
    assert_eq!(dump(&ui), untouched);

    // In 3D the upper end is pulled by its arrow, and a face is taken as the work plane.
    look(&mut ui, [9.5, -6.0, 5.0], [9.5, 3.5, 1.5]);
    let first = with(&ui, |s| s.def.forms[0].key.clone());
    with(&ui, |s| s.selected = vec![first]);
    ui.frame(Vec::new(), Vec::new());
    let (from, to) = (ui.screen([11.0, 3.5, 3.0]), ui.screen([11.0, 3.5, 4.0]));
    ui.drag(from, to);
    ui.drop_at(to);
    // A meter higher; the void ends where it did.
    holds(&ui, 13.0, 0.2);
    ui.menu(arc_app::commands::EDIT_UNDO);
    holds(&ui, 9.0, 1.0e-6);
    // There is no active work plane; it says so and the level stays.
    ui.line("inplace workplane");
    assert!(with(&ui, |s| s.on_level));
    ui.line("inplace plane");
    click(&mut ui, [12.5, 3.0, 1.0]);
    let plane = with(&ui, |s| s.plane);
    assert!(
        near(plane.z[1], -1.0) && near(plane.at[1], 3.0),
        "{plane:?}"
    );
    // A niche in that face, drawn on it: 0.5 x 0.5 m, 0.2 m deep.
    with(&ui, |s| {
        s.selected.clear();
        s.void = true;
        s.numbers.start = -0.2;
        s.numbers.end = 0.5;
    });
    ui.line("extrude");
    click(&mut ui, [12.0, 3.0, 1.0]);
    click(&mut ui, [12.5, 3.0, 1.5]);
    ui.key(egui::Key::Enter);
    holds(&ui, 8.95, 1.0e-3);
    assert_eq!(
        with(&ui, |s| s.of_kind(FormKind::Void).len()),
        1,
        "the new form is selected"
    );

    // Cancel leaves the document as it was; the same forms finished are one step.
    let def = with(&ui, |s| s.def.clone());
    let clean = dump(&ui);
    ui.line("inplace cancel");
    assert!(!open(&ui));
    assert_eq!(dump(&ui), clean);
    ui.invoke(
        ui::IN_PLACE_START,
        json!({"name": "Niche wall", "category": "wall"}),
    );
    with(&ui, |s| {
        s.change(|d| {
            let header = d.header.clone();
            *d = def.clone();
            d.header = header;
            Ok(())
        })
    })
    .unwrap();
    ui.line("inplace finish");
    assert!(!open(&ui), "{}", ui.labels());
    let snapshot = ui.snapshot();
    let made = spatial::objects(&snapshot, COMPONENT);
    assert_eq!(made.len(), 1);
    let placed = place(&snapshot, &Component::of(&made[0]).unwrap()).unwrap();
    assert!((placed.evaluation.volume - 8.95).abs() < 1.0e-3);
    assert_eq!(families(&snapshot)[0].name, "Niche wall");
    assert_eq!(ui.selection(), [made[0].id]);
    let finished = dump(&ui);

    // Opened again without a change it leaves no trace; a change is one more step.
    ui.invoke(ui::IN_PLACE_EDIT, json!({}));
    assert!(open(&ui));
    ui.line("inplace finish");
    assert!(!open(&ui));
    assert_eq!(dump(&ui), finished);
    ui.menu(arc_app::commands::EDIT_UNDO);
    assert_eq!(dump(&ui), clean);

    // A ready start in a mass, placed by a click.
    plan(&mut ui);
    ui.invoke(
        ui::IN_PLACE_START,
        json!({"name": "Tower", "category": "mass"}),
    );
    ui.line("inplace start:twisted_tower");
    click(&mut ui, [12.0, 7.0, 0.0]);
    ui.line("inplace finish");
    assert_eq!(ui.count(MASS), 1, "{}", ui.labels());

    // The forms that ask for more than one outline, typed: a sweep with the section of the
    // window, a ring turned about a line beside it, and a blend.
    ui.invoke(ui::IN_PLACE_START, json!({"name": "Forms"}));
    let mut typed = |lines: &[&str]| {
        for line in lines {
            with(&ui, |s| s.cursor = None);
            if line.is_empty() {
                ui.key(egui::Key::Enter);
            } else {
                ui.line(line);
            }
        }
    };
    typed(&["inplace sweep", "9,8", "3,0", "", ""]);
    typed(&["inplace revolve", "11,5", "1,1", "", "10,5", "0,1"]);
    typed(&[
        "inplace blend",
        "14,5",
        "1,1",
        "",
        "14.25,5.25",
        "0.5,0.5",
        "",
    ]);
    let ring = 3.0 * 24.0 * (std::f64::consts::TAU / 48.0).sin();
    holds(&ui, 3.0 * 0.2 * 0.3 + ring + 1.75, 1.0e-6);
    ui.line("inplace cancel");
    assert!(!open(&ui));
}
