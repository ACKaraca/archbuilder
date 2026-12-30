//! The buttons of commands that need more than a click, through the windowed shell: floor slope
//! and roof by extrusion ask for their points, floor edge works on the selected floor, the
//! selection set buttons ask for a name, and statistics says its report. Each button submits its
//! command's identifier as a line, as the command tabs do.

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests")]

mod common;

use arc_ui::{Intent, egui};
use archbuilder::shortcuts::ui;
use archbuilder_commands::elevator::ELEVATOR_CREATE;
use archbuilder_commands::floor::FLOOR_CREATE;
use archbuilder_commands::floor_edge::FLOOR_EDGE_CREATE;
use archbuilder_commands::floor_slope::FLOOR_SET_SLOPE;
use archbuilder_commands::roof_extrusion::ROOF_EXTRUSION_CREATE;
use archbuilder_commands::selection::{SET_CREATE, SET_SELECT};
use archbuilder_commands::stats::STATISTICS;
use archbuilder_model::types::{ELEVATOR, FLOOR, FLOOR_EDGE, ROOF_EXTRUSION, SELECTION_SET};
use archbuilder_model::{spatial, types};
use common::Ui;
use serde_json::json;

/// A rectangle of walls and a selected floor inside it.
fn with_floor(name: &str) -> Ui {
    let mut ui = Ui::new(name);
    ui.draw_walls();
    ui.invoke(
        FLOOR_CREATE,
        json!({"points": [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0]]}),
    );
    assert_eq!(ui.count(FLOOR), 1);
    // The walls and the floor: the commands take the floor of the selection.
    ui.menu(ui::SELECT_ALL);
    assert_eq!(ui.selected(), 5);
    ui
}

fn floor_slope(ui: &Ui) -> Option<f64> {
    let tab = ui.app.active().unwrap();
    let snapshot = ui.app.tab(tab).unwrap().document().snapshot();
    let floor = spatial::objects(&snapshot, FLOOR)[0].clone();
    archbuilder_model::ceiling::Arrow::read(&floor.values, archbuilder_model::types::floor::ARROW)
        .and_then(|a| match a.rise {
            archbuilder_model::ceiling::Rise::Angle(v) => Some(v),
            archbuilder_model::ceiling::Rise::EndHeight(_) => None,
        })
}

#[test]
fn the_floor_slope_button_asks_for_the_arrow_and_the_slope_of_the_selected_floor() {
    let mut ui = with_floor("slope");
    ui.line(FLOOR_SET_SLOPE);
    assert!(
        ui.prompt().contains("start of the arrow"),
        "{}",
        ui.prompt()
    );
    ui.line("0,1.5");
    assert!(ui.prompt().contains("end of the arrow"), "{}", ui.prompt());
    ui.line("4,1.5");
    // A slope that cannot be read is refused and the prompt stays.
    ui.line("steep");
    assert!(ui.labels().contains("cannot be used"), "{}", ui.labels());
    ui.line("2%");
    let slope = floor_slope(&ui).unwrap();
    assert!((slope - 0.02_f64.atan()).abs() < 1e-9, "{slope}");
    // The command ran once: the line is idle again.
    assert!(ui.prompt().starts_with("Command"), "{}", ui.prompt());
    // Without a floor selected the button says so.
    let mut bare = Ui::new("slope-bare");
    bare.line(FLOOR_SET_SLOPE);
    assert!(bare.labels().contains("No floor is named or selected"));
}

#[test]
fn the_floor_edge_button_runs_on_the_selected_floor() {
    let mut ui = with_floor("edge");
    ui.line(FLOOR_EDGE_CREATE);
    assert_eq!(ui.count(FLOOR_EDGE), 1);
}

#[test]
fn the_roof_by_extrusion_button_asks_for_the_plane_the_typed_profile_and_the_depth() {
    let mut ui = Ui::new("roof-extrusion");
    ui.draw_walls();
    ui.line(ROOF_EXTRUSION_CREATE);
    assert!(ui.prompt().contains("first point of the vertical plane"));
    ui.line("0,0");
    ui.line("4,0");
    assert!(ui.prompt().contains("as u,z"), "{}", ui.prompt());
    // A click in plan is no profile point.
    ui.click_viewport();
    assert!(ui.prompt().contains("(0 points)"), "{}", ui.prompt());
    for point in ["-0.5,3", "2,4.5", "4.5,3"] {
        ui.line(point);
    }
    ui.key(egui::Key::Enter);
    assert!(ui.prompt().contains("depth"), "{}", ui.prompt());
    ui.line("3");
    assert_eq!(ui.count(ROOF_EXTRUSION), 1);
    assert!(ui.prompt().starts_with("Command"), "{}", ui.prompt());
}

#[test]
fn the_set_buttons_save_the_selection_under_a_name_and_select_it_again() {
    let mut ui = Ui::new("sets");
    ui.draw_walls();
    // Without a set, the select button says so.
    ui.line(SET_SELECT);
    assert!(ui.labels().contains("No selection set has that name"));
    ui.menu(ui::SELECT_ALL);
    assert_eq!(ui.selected(), 4);
    ui.line(SET_CREATE);
    assert!(ui.labels().contains("Name of the new selection set"));
    ui.line("Outer walls");
    assert_eq!(ui.count(SELECTION_SET), 1);
    ui.key(egui::Key::Escape);
    ui.key(egui::Key::Escape);
    assert_eq!(ui.selected(), 0);
    ui.line(SET_SELECT);
    assert!(ui.labels().contains("(1 sets"), "{}", ui.labels());
    ui.line("nothing like it");
    assert!(ui.labels().contains("No selection set has that name"));
    ui.line("outer WALLS");
    assert_eq!(ui.selected(), 4);
}

#[test]
fn the_statistics_button_says_the_report() {
    let mut ui = Ui::new("statistics");
    ui.draw_walls();
    ui.line(STATISTICS);
    let text = ui.labels();
    assert!(
        text.contains("Model statistics: 4 elements (Wall 4)"),
        "{text}"
    );
}

#[test]
fn the_section_button_takes_its_points_from_clicks_in_the_plan() {
    let mut ui = Ui::new("section-clicks");
    ui.draw_walls();
    ui.invoke(ui::OPEN_VIEW, serde_json::json!({"view": "plan"}));
    ui.line("archbuilder.view.create_section");
    assert!(
        ui.labels().contains("start of the cut line"),
        "{}",
        ui.labels()
    );
    ui.click_viewport();
    assert!(
        ui.labels().contains("end of the cut line"),
        "{}",
        ui.labels()
    );
}

/// The view says how it is displayed and changes it in place; a plan has no visual style.
#[test]
fn the_style_button_of_a_3d_view_opens_the_styles_and_sets_the_one_clicked() {
    let mut ui = Ui::new("style-menu");
    ui.draw_walls();
    // The lowest and leftmost one: the View tab names the styles too.
    let button = |ui: &mut Ui, name: &str| {
        ui.frame(Vec::new(), Vec::new());
        let rect = |r: &egui::Rect| (r.center().y, r.center().x);
        ui.placed
            .iter()
            .filter(|(text, _)| text == name)
            .map(|(_, r)| *r)
            .max_by(|a, b| rect(a).partial_cmp(&rect(b)).unwrap())
    };
    let at = button(&mut ui, "Shaded with edges")
        .expect("the button")
        .center();
    ui.frame(common::click_at(at), Vec::new());
    ui.frame(Vec::new(), Vec::new());
    let at = button(&mut ui, "Hidden line").expect("the menu").center();
    ui.frame(common::click_at(at), Vec::new());
    ui.frame(Vec::new(), Vec::new());
    assert!(button(&mut ui, "Hidden line").is_some());
    assert!(button(&mut ui, "Shaded with edges").is_none());
    assert!(button(&mut ui, "Wireframe").is_none(), "the menu is closed");
    ui.invoke(ui::OPEN_VIEW, serde_json::json!({"view": "plan"}));
    assert!(button(&mut ui, "Hidden line").is_none());
}

#[test]
fn no_button_of_the_command_tabs_is_refused_for_missing_parameters() {
    let lines: Vec<String> = archbuilder::chrome::command_tabs()
        .into_iter()
        .flat_map(|tab| tab.groups.into_iter().flat_map(|g| g.items))
        .filter_map(|item| match item {
            arc_app::shell::ToolItem::IconButton { line, .. } => Some(line),
            _ => None,
        })
        .collect();
    // A window for each button takes long, so four go beside each other.
    let refused = &|part: usize| {
        let mut dead = Vec::new();
        for line in lines.iter().skip(part).step_by(4) {
            let mut ui = Ui::new(&format!("dead-buttons-{part}"));
            ui.draw_walls();
            ui.line(line);
            // A prompt derived from the parameters ("Enter center.") takes no click; a path is
            // typed.
            let prompt = ui.prompt();
            let derived = prompt.starts_with("Enter ") && prompt != "Enter path.";
            if derived || ui.labels().contains("parameter values are not valid") {
                dead.push(line.clone());
            }
        }
        dead
    };
    let dead: Vec<String> = std::thread::scope(|s| {
        let parts: Vec<_> = (0..4).map(|k| s.spawn(move || refused(k))).collect();
        parts.into_iter().flat_map(|p| p.join().unwrap()).collect()
    });
    assert!(dead.is_empty(), "buttons that are refused: {dead:?}");
}

#[test]
fn the_elevator_and_the_stair_sketch_buttons_place_with_points_only() {
    let mut ui = Ui::new("elevator-button");
    ui.draw_walls();
    ui.line(ELEVATOR_CREATE);
    ui.line("2,1.5");
    ui.line("3,1.5");
    assert_eq!(ui.count(ELEVATOR), 1, "{}", ui.labels());
    // The tool asks for the next one.
    assert!(ui.prompt().contains("middle of the car"), "{}", ui.prompt());
}

/// Where the comma is the decimal mark, `3,5` is a distance and `3,5;4,2` a point, and the prompt
/// says so.
#[test]
fn a_decimal_comma_is_not_a_point_in_turkish() {
    let mut ui = Ui::new("decimal-comma");
    ui.language = "tr-TR";
    ui.localizer = archbuilder::localizer(&["tr-TR".to_owned()]).unwrap();
    ui.line("wall");
    assert!(ui.prompt().contains("3,5;4,2"), "{}", ui.prompt());
    ui.line("0;0");
    ui.line("3,5;4,2");
    assert_eq!(ui.walls(), 1);
    ui.line("3,5");
    let tab = ui.app.active().unwrap();
    let s = ui.app.tab(tab).unwrap().document().snapshot();
    let walls: Vec<archbuilder_model::wall::Wall> =
        archbuilder_model::spatial::objects(&s, archbuilder_model::types::WALL)
            .iter()
            .map(|w| archbuilder_model::wall::Wall::from_values(&w.values).unwrap())
            .collect();
    assert!(walls.iter().any(|w| w.end == [3.5, 4.2]), "{walls:?}");
    // The bare number is a length along the direction of the pointer or refused, never (3, 5).
    assert!(walls.iter().all(|w| w.end != [3.0, 5.0]), "{walls:?}");
}

#[test]
fn sizing_with_no_flow_says_why_and_what_to_do() {
    let mut ui = Ui::new("size-nothing");
    ui.line(archbuilder_commands::sizing::SYSTEM_SIZE);
    assert!(
        ui.labels().contains("none carries a flow"),
        "{}",
        ui.labels()
    );
}

#[test]
fn in_a_section_the_spot_elevation_button_takes_a_click_on_the_drawing() {
    let mut ui = Ui::new("section-spot");
    ui.draw_walls();
    ui.invoke(
        "archbuilder.view.create_section",
        json!({"start": [0.0, -3.0], "end": [6.0, -3.0]}),
    );
    let tab = ui.app.active().unwrap();
    let snapshot = ui.app.tab(tab).unwrap().document().snapshot();
    let view = spatial::objects(&snapshot, archbuilder_model::types::MODEL_VIEW)[0].id;
    ui.invoke(ui::OPEN_VIEW, json!({"view": view.to_string()}));
    ui.frame(Vec::new(), Vec::new());
    ui.line("archbuilder.annotation.spot_elevation");
    ui.click_viewport();
    assert_eq!(
        ui.count(archbuilder_model::types::ANNOTATION),
        1,
        "{}",
        ui.labels()
    );
}

/// A file named on the command line that could not be opened is said in the window, not only on
/// standard error.
#[test]
fn a_file_that_could_not_be_opened_at_the_start_is_said_in_the_history() {
    let localizer = archbuilder::localizer(&["en-US".to_owned()]).unwrap();
    let error = arc_base::Error::new(arc_command::error::codes::PATH_IO);
    let line =
        archbuilder::not_opened(std::path::Path::new("/new/house.archb"), &error, &localizer);
    let mut ui = Ui::with_notices("not-opened", vec![line]);
    let labels = ui.labels();
    assert!(
        labels.contains("\"/new/house.archb\" does not exist"),
        "{labels}"
    );
}

#[test]
fn the_round_dimension_buttons_ask_for_walls_and_find_and_replace_takes_two_lines() {
    use archbuilder_commands::annotation as a;
    for (command, asked) in [
        (a::ANGLE_DIMENSION, "first wall"),
        (a::RADIUS_DIMENSION, "curved wall"),
        (a::DIAMETER_DIMENSION, "curved wall"),
        (a::ARC_DIMENSION, "curved wall"),
    ] {
        let mut ui = Ui::new("round-dimension-buttons");
        ui.draw_walls();
        ui.line(command);
        assert!(ui.prompt().contains(asked), "{command}: {}", ui.prompt());
    }
    let mut ui = Ui::new("replace-button");
    ui.draw_walls();
    ui.invoke(a::TEXT, json!({"at": [1.0, 1.0], "text": "old sill"}));
    ui.line(a::REPLACE_TEXT);
    assert!(ui.prompt().contains("text to find"), "{}", ui.prompt());
    ui.line("old");
    ui.line("new");
    let tab = ui.app.active().unwrap();
    let snapshot = ui.app.tab(tab).unwrap().document().snapshot();
    let notes: Vec<String> = spatial::objects(&snapshot, archbuilder_model::types::ANNOTATION)
        .iter()
        .filter_map(|o| archbuilder_model::annotation::Annotation::from_values(&o.values)?.text)
        .collect();
    assert_eq!(notes, ["new sill"], "{}", ui.labels());
}

#[test]
fn the_curved_wall_button_asks_for_a_third_point_and_draws_an_arc() {
    let mut ui = Ui::new("curved-wall-button");
    ui.line(archbuilder_commands::wall::WALL_CREATE_ARC);
    ui.line("0,0");
    ui.line("4,0");
    assert!(ui.prompt().contains("point on the arc"), "{}", ui.prompt());
    ui.line("2,1");
    let tab = ui.app.active().unwrap();
    let snapshot = ui.app.tab(tab).unwrap().document().snapshot();
    let walls = spatial::objects(&snapshot, archbuilder_model::types::WALL);
    assert_eq!(walls.len(), 1, "{}", ui.labels());
    let wall = archbuilder_model::wall::Wall::from_values(&walls[0].values).unwrap();
    assert!(wall.bulge.abs() > 0.1, "{}", wall.bulge);
}

#[test]
fn a_clicked_schedule_cell_is_a_text_field_that_keeps_ctrl_a_and_the_typing() {
    use common::{center, click_at};
    use egui::accesskit;
    let mut ui = Ui::new("schedule-cell");
    ui.draw_walls();
    ui.invoke(
        "archbuilder.schedule.create",
        json!({"name": "Walls", "category": "walls", "fields": ["height"]}),
    );
    // The panel is a tab of the strip below the viewport; the table is a window of its own.
    let nodes = ui.frame(Vec::new(), Vec::new());
    let tab = nodes
        .iter()
        .find(|n| n.role() == accesskit::Role::Button && n.label() == Some("Schedules"))
        .unwrap_or_else(|| {
            let all: Vec<_> = nodes
                .iter()
                .filter_map(|n| n.label().map(|l| (n.role(), l.to_owned())))
                .collect();
            panic!("{all:?}")
        });
    ui.frame(click_at(center(tab)), Vec::new());
    ui.frame(Vec::new(), Vec::new());
    let nodes = ui.frame(Vec::new(), Vec::new());
    let cell = nodes
        .iter()
        .find(|n| n.role() == accesskit::Role::Cell && n.bounds().is_some())
        .unwrap_or_else(|| panic!("no cell: {}", ui.labels()));
    ui.frame(click_at(center(cell)), Vec::new());
    ui.frame(Vec::new(), Vec::new());
    ui.frame(Vec::new(), Vec::new());
    let ctrl_a = egui::Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    };
    ui.frame(vec![ctrl_a], Vec::new());
    ui.frame(vec![egui::Event::Text("2.8".into())], Vec::new());
    ui.key(egui::Key::Enter);
    let tab = ui.app.active().unwrap();
    let snapshot = ui.app.tab(tab).unwrap().document().snapshot();
    let heights: Vec<f64> = spatial::objects(&snapshot, archbuilder_model::types::WALL)
        .iter()
        .filter_map(|o| archbuilder_model::wall::Wall::from_values(&o.values))
        .map(|w| w.height)
        .collect();
    assert!(
        heights.iter().any(|h| (h - 2.8).abs() < 1.0e-9),
        "{heights:?} {}",
        ui.labels()
    );
}

#[test]
fn a_selection_has_the_tab_of_its_kind_and_its_commands_in_the_strip() {
    use archbuilder::chrome::{Picked, picked};
    let mut ui = Ui::new("picked-kind");
    arc_app::shell::platform::install_fonts(ui.ctx());
    ui.run(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [4.0, 0.0]}),
    );
    ui.run(
        "archbuilder.floor.create",
        json!({"points": [[0.0, 2.0], [4.0, 2.0], [4.0, 5.0]]}),
    );
    let wall = spatial::objects(&ui.snapshot(), archbuilder_model::types::WALL)[0].id;
    let floor = spatial::objects(&ui.snapshot(), archbuilder_model::types::FLOOR)[0].id;
    // The buttons called `name`: one in the strip, and one in the tab above it once it is open.
    let buttons = |ui: &mut Ui, name: &str| {
        let mut found: Vec<_> = ui
            .frame(Vec::new(), Vec::new())
            .into_iter()
            .filter(|n| n.role() == egui::accesskit::Role::Button && n.label() == Some(name))
            .filter_map(|n| n.bounds())
            .collect();
        found.sort_by(|a, b| a.y0.total_cmp(&b.y0));
        found
    };
    let open = |ui: &mut Ui, name: &str| {
        let at = ui
            .frame(Vec::new(), Vec::new())
            .iter()
            .find(|n| n.role() == egui::accesskit::Role::Tab && n.label() == Some(name))
            .map(common::center)
            .unwrap();
        ui.frame(common::click_at(at), Vec::new());
    };
    ui.select(&[floor]);
    let tab = ui.app.active().unwrap();
    assert_eq!(picked(tab), Some(Picked::Floors));
    // The tab is only offered: the one in use stays until the user opens it.
    assert_eq!(buttons(&mut ui, "Edit boundary").len(), 1);
    open(&mut ui, "Floors, ceilings and shafts");
    assert_eq!(buttons(&mut ui, "Edit boundary").len(), 2);
    ui.select(&[wall, floor]);
    open(&mut ui, "Selection");
    assert_eq!(picked(tab), Some(Picked::Other));
    // Only its tab has the walls' command; the strip keeps to what takes mixed elements.
    assert_eq!(buttons(&mut ui, "Attach top").len(), 1);
    ui.select(&[wall]);
    open(&mut ui, "Walls");
    assert_eq!(picked(tab), Some(Picked::Walls));
    assert!(buttons(&mut ui, "Flip hand").is_empty());
    // The strip and the tab of walls: the walls' tab has every tool of joins and paint.
    for name in ["Join bodies", "Cut body", "Corner", "Paint face"] {
        assert_eq!(buttons(&mut ui, name).len(), 1, "{name}");
    }
    // Move to Delete stand first in the strip, before the walls' own commands.
    let strip = |ui: &mut Ui, name: &str| buttons(ui, name)[1].x0;
    assert!(strip(&mut ui, "Move") < strip(&mut ui, "Delete"));
    assert!(strip(&mut ui, "Delete") < strip(&mut ui, "Attach top"));
    // A shaft takes Edit boundary; a type chosen in the browser is no element.
    ui.run(
        "archbuilder.shaft.create",
        json!({"points": [[6.0, 0.0], [7.0, 0.0], [7.0, 1.0]]}),
    );
    let shaft = spatial::objects(&ui.snapshot(), archbuilder_model::types::SHAFT)[0].id;
    ui.select(&[shaft]);
    open(&mut ui, "Floors, ceilings and shafts");
    assert_eq!(picked(tab), Some(Picked::Floors));
    assert_eq!(buttons(&mut ui, "Join bodies").len(), 1);
    assert!(buttons(&mut ui, "Paint face").is_empty());
    assert!(buttons(&mut ui, "Corner").is_empty());
    assert_eq!(buttons(&mut ui, "Edit boundary").len(), 2);
    let wall_type = spatial::objects(&ui.snapshot(), archbuilder_model::types::WALL_TYPE)[0].id;
    ui.select(&[wall_type]);
    assert_eq!(picked(tab), None);
    ui.select(&[wall]);
    open(&mut ui, "Walls");
    let delete = buttons(&mut ui, "Delete");
    assert_eq!(delete.len(), 2);
    #[allow(clippy::cast_possible_truncation, reason = "screen points")]
    let at = egui::pos2(
        f64::midpoint(delete[1].x0, delete[1].x1) as f32,
        f64::midpoint(delete[1].y0, delete[1].y1) as f32,
    );
    ui.frame(common::click_at(at), Vec::new());
    ui.frame(Vec::new(), Vec::new());
    assert_eq!(ui.walls(), 0);
}

#[test]
fn a_curved_wall_has_rows_for_its_circle_and_none_for_the_raw_arc_ratio() {
    let mut ui = Ui::new("curved-rows");
    ui.run(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [4.0, 0.0], "through": [2.0, -1.0]}),
    );
    let id = spatial::objects(&ui.snapshot(), archbuilder_model::types::WALL)[0].id;
    ui.select(&[id]);
    let rows = ui.frame(Vec::new(), Vec::new());
    let named = |part: &str| {
        rows.iter()
            .filter_map(|n| n.label().or_else(|| n.value()))
            .any(|t| t.contains(part))
    };
    assert!(named("Radius"));
    assert!(!named("Bulge"));
}

/// Each tool of joins, cuts, corners and paint has a button in the Modify tab: the whole tab
/// fits the window in both languages, and a click starts the tool.
#[test]
fn the_join_cut_corner_and_paint_buttons_start_their_tools_and_fit_the_window() {
    for (language, tab, walls, buttons) in [
        (
            "en-US",
            "Modify",
            "Walls",
            [
                ("Join bodies", "Pick the first body"),
                ("Separate", "Pick the first body"),
                ("Swap priority", "Pick the first body"),
                ("Cut body", "Pick the body to cut"),
                ("Remove cut", "Pick the body to cut"),
                ("Corner", "click where the walls meet"),
                ("Paint face", "click a side of a wall"),
            ],
        ),
        (
            "tr-TR",
            "Değiştir",
            "Duvarlar",
            [
                ("Gövde birleştir", ""),
                ("Gövde ayır", ""),
                ("Öncelik değiştir", ""),
                ("Gövde kes", ""),
                ("Kesmeyi kaldır", ""),
                ("Köşe", ""),
                ("Yüzey boya", ""),
            ],
        ),
    ] {
        let mut ui = Ui::new("body-buttons");
        arc_app::shell::platform::install_fonts(ui.ctx());
        ui.draw_walls();
        ui.language = language;
        ui.localizer = archbuilder::localizer(&[language.to_owned()]).unwrap();
        let at = ui
            .frame(Vec::new(), Vec::new())
            .iter()
            .find(|n| n.role() == egui::accesskit::Role::Tab && n.label() == Some(tab))
            .map(common::center)
            .unwrap_or_else(|| panic!("no tab {tab}: {}", ui.labels()));
        ui.frame(common::click_at(at), Vec::new());
        for (name, asked) in buttons {
            let nodes = ui.frame(Vec::new(), Vec::new());
            let button = nodes
                .iter()
                .find(|n| n.role() == egui::accesskit::Role::Button && n.label() == Some(name))
                .unwrap_or_else(|| panic!("no button {name}: {}", ui.labels()));
            let bounds = button.bounds().unwrap();
            assert!(
                bounds.x1 <= 1280.0 && bounds.width() > 0.0,
                "{name}: {bounds:?}"
            );
            ui.frame(common::click_at(common::center(button)), Vec::new());
            ui.frame(Vec::new(), Vec::new());
            assert!(ui.prompt().contains(asked), "{name}: {}", ui.prompt());
            ui.key(egui::Key::Escape);
        }
        // Nothing of the tab, or of the tab of a selected wall, is past the window's edge.
        let widest = |ui: &mut Ui| {
            ui.frame(Vec::new(), Vec::new())
                .iter()
                .filter(|n| n.role() == egui::accesskit::Role::Button)
                .filter_map(|n| n.bounds())
                .filter(|b| b.y1 < 140.0)
                .fold(0.0_f64, |x, b| x.max(b.x1))
        };
        let x = widest(&mut ui);
        assert!(x <= 1280.0, "{language}: {x}");
        let wall = spatial::objects(&ui.snapshot(), archbuilder_model::types::WALL)[0].id;
        ui.select(&[wall]);
        let at = ui
            .frame(Vec::new(), Vec::new())
            .iter()
            .find(|n| n.role() == egui::accesskit::Role::Tab && n.label() == Some(walls))
            .map(common::center)
            .unwrap_or_else(|| panic!("no tab {walls}: {}", ui.labels()));
        ui.frame(common::click_at(at), Vec::new());
        assert!(widest(&mut ui) <= 1280.0, "{language}, walls");
    }
}

#[test]
fn the_detail_buttons_draw_through_points_in_the_plan() {
    use archbuilder_commands::{crop, detail, model_view};
    use archbuilder_model::types::{ANNOTATION, MODEL_VIEW};
    let mut ui = Ui::new("detail-buttons");
    ui.draw_walls();
    ui.invoke(ui::OPEN_VIEW, json!({"view": "plan"}));
    let before = ui.count(MODEL_VIEW);
    for (k, command) in [
        detail::DETAIL_LINE,
        detail::DETAIL_REGION,
        detail::DETAIL_MASK,
        detail::PLAN_REGION,
        detail::MATCHLINE,
        model_view::VIEW_CREATE_STEPPED,
    ]
    .into_iter()
    .enumerate()
    {
        ui.line(command);
        for point in ["-1,1", "4,1", "4,2", "5,8"] {
            ui.line(point);
        }
        ui.key(egui::Key::Enter);
        ui.key(egui::Key::Escape);
        ui.key(egui::Key::Escape);
        let made = ui.count(ANNOTATION) + ui.count(MODEL_VIEW) - before;
        assert_eq!(made, k + 1, "{command}: {}", ui.labels());
    }
    // The crop of the plan is drawn the same way, and makes no element.
    ui.line(crop::VIEW_DRAW_CROP);
    for point in ["-1,1", "4,1", "4,2", "-1,8"] {
        ui.line(point);
    }
    ui.key(egui::Key::Enter);
    let snapshot = ui.snapshot();
    let plan = archbuilder_model::spatial::objects(&snapshot, archbuilder_model::types::PLAN_VIEW);
    let cropped = plan
        .iter()
        .filter_map(|v| archbuilder_model::crop::of(&v.values));
    assert_eq!(cropped.map(|c| c.outline.len()).collect::<Vec<_>>(), [4]);
}

/// A window sends what was set in it; the view asks for the place, and the command then runs.
#[test]
fn what_a_window_starts_asks_for_its_place_and_keeps_what_was_set() {
    let start = |ui: &mut Ui, intent: Intent| {
        ui.frame(Vec::new(), vec![intent]);
        ui.frame(Vec::new(), Vec::new());
    };
    let mut ui = Ui::new("window-places");
    ui.draw_walls();
    let before = ui.count(types::COMPONENT);
    start(
        &mut ui,
        Intent::new(archbuilder_commands::lettering::LETTERING_PLACE).with("text", "Otel"),
    );
    ui.line("20,20");
    assert_eq!(ui.count(types::COMPONENT), before + 1, "{}", ui.labels());
    let corners = ["20,0", "28,0", "28,4", "20,4"];
    let floors = ui.count(types::FLOOR);
    start(
        &mut ui,
        Intent::new(archbuilder_commands::hearth::POOL_CREATE).with("depth", 1.2),
    );
    corners.iter().for_each(|p| ui.line(p));
    ui.line("");
    assert_eq!(ui.count(types::FLOOR), floors + 1, "{}", ui.labels());
    let made = ui.count(types::COMPONENT) + ui.count(types::WALL) + ui.count(types::RAILING);
    start(
        &mut ui,
        Intent::new(archbuilder_commands::landscape::ENCLOSE).with("kind", "site"),
    );
    ["40,0", "50,0"].iter().for_each(|p| ui.line(p));
    ui.line("");
    let after = ui.count(types::COMPONENT) + ui.count(types::WALL) + ui.count(types::RAILING);
    assert!(after > made, "{}", ui.labels());
}

#[test]
fn a_pipe_is_drawn_with_its_size_and_goes_on_in_the_system_it_starts_on() {
    use archbuilder_model::run::{Derived, all};
    let mut ui = Ui::new("pipe");
    let system = Intent::new(archbuilder_commands::run::SYSTEM_CREATE)
        .with("name", "Cold 1")
        .with("class", "cold_water");
    ui.frame(Vec::new(), vec![system]);
    let draw = |ui: &mut Ui, lines: &[&str]| -> Option<Derived> {
        let before: Vec<_> = all(&ui.snapshot()).iter().map(|r| r.id).collect();
        let pipe = Intent::new(archbuilder_commands::run::PIPE_CREATE);
        ui.frame(Vec::new(), vec![pipe]);
        lines.iter().for_each(|l| ui.line(l));
        let after = all(&ui.snapshot());
        after.into_iter().find(|r| !before.contains(&r.id))
    };
    let first = draw(
        &mut ui,
        &[
            "s", "0.05", "y", "Cold 1", "30,30", "36,30", "e", "1", "36,34", "",
        ],
    );
    assert!(first.is_some(), "{}", ui.labels());
    let Some(first) = first else { return };
    // The selection is asked for and made in the frames after.
    ui.selected();
    assert_eq!(ui.selected(), 1);
    assert!((first.run.diameter - 0.05).abs() < 1.0e-9);
    assert!(
        first.run.path.len() == 4 && first.run.system.is_some(),
        "{first:?}"
    );
    let branch = draw(&mut ui, &["33,30", "33,34", ""]);
    assert_eq!(branch.map(|b| b.run.system), Some(first.run.system));
}
