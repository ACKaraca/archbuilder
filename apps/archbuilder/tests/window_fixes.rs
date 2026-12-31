//! Controls of the window that did not do what they said, driven as a click drives them.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_ui::{Intent, egui};
use archbuilder::shortcuts::ui as window;
use archbuilder_model::element_type::{self as et, Layers, TypeKind};
use archbuilder_model::material::Library;
use archbuilder_model::{materials, sheet, spatial, types};
use common::{Ui, center, click_at};
use serde_json::json;

fn install(ui: &mut Ui) {
    arc_app::shell::platform::install_fonts(ui.ctx());
}

fn wheel(by: f32) -> egui::Event {
    egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        source: egui::MouseWheelSource::Wheel,
        delta: egui::vec2(0.0, by),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    }
}

/// Clicks the middle of the text `label` as painted.
fn click_text(ui: &mut Ui, label: &str) {
    ui.frame(Vec::new(), Vec::new());
    let at = ui
        .placed
        .iter()
        .find(|(t, _)| t == label)
        .unwrap_or_else(|| panic!("{label} not shown in {:?}", ui.painted))
        .1
        .center();
    ui.frame(click_at(at), Vec::new());
    ui.frame(Vec::new(), Vec::new());
}

#[test]
fn the_material_browser_button_opens_the_browser() {
    let mut ui = Ui::new("fix-browser-button");
    let line = archbuilder::chrome::command_tabs()
        .into_iter()
        .flat_map(|t| t.groups.into_iter().flat_map(|g| g.items))
        .find_map(|item| match item {
            arc_app::shell::ToolItem::IconButton { label, line, .. }
                if label == "ab-materials-browser" =>
            {
                Some(line)
            }
            _ => None,
        })
        .unwrap();
    ui.line(&line);
    ui.frame(Vec::new(), Vec::new());
    ui.frame(Vec::new(), Vec::new());
    assert!(
        ui.painted
            .iter()
            .any(|t| t.starts_with("From another project")),
        "{:?}",
        ui.painted
    );
}

#[test]
fn a_library_material_of_a_layer_comes_in_with_apply_and_not_with_cancel() {
    let mut ui = Ui::new("fix-layer-material");
    install(&mut ui);
    ui.draw_walls();
    let wall = spatial::objects(&ui.snapshot(), types::WALL)[0].id;
    ui.select(&[wall]);
    let project = Library::of(&ui.snapshot());
    let new = materials::starter()
        .iter()
        .map(|e| e.name("en"))
        .find(|n| project.get(n).is_none())
        .unwrap();
    let count = |ui: &Ui| ui.count(types::MATERIAL);
    let named = |ui: &Ui| {
        let snapshot = ui.snapshot();
        let object = spatial::get(&snapshot, wall).unwrap();
        let (_, kind) = et::type_of_object(&snapshot, &object).unwrap();
        assert!(
            et::of_kind(&snapshot, TypeKind::Wall)
                .iter()
                .any(|t| t.id == kind.id)
        );
        Layers::from_values(&kind.values)
            .unwrap()
            .layers
            .iter()
            .any(|l| l.material == new)
    };
    let before = count(&ui);
    let take = |ui: &mut Ui| {
        ui.choose("Edit type");
        ui.choose("Layers: Edit…");
        ui.choose("Choose a material");
        // The library stands under the materials of the project: scroll the list down to it.
        let at = ui.placed.iter().find(|(t, _)| t == "Edit...").unwrap().1;
        ui.point(at.center() + egui::vec2(0.0, 100.0));
        for _ in 0..40 {
            if ui.painted.iter().any(|t| t == new) {
                break;
            }
            ui.frame(vec![wheel(-40.0)], Vec::new());
        }
        click_text(ui, new);
        ui.choose("Back to the Type");
    };
    take(&mut ui);
    assert_eq!(count(&ui), before, "a draft adds nothing");
    ui.choose("Cancel");
    assert_eq!((count(&ui), named(&ui)), (before, false));
    take(&mut ui);
    ui.choose("Apply");
    assert_eq!((count(&ui), named(&ui)), (before + 1, true));
    ui.menu("app.edit.undo");
    assert_eq!((count(&ui), named(&ui)), (before, false), "one undo step");
}

#[test]
fn create_similar_takes_the_type_of_the_element_not_the_one_chosen_earlier() {
    use archbuilder::running;
    let mut ui = Ui::new("fix-similar");
    for name in ["Glass", "Steel"] {
        ui.invoke("archbuilder.railing_type.define", json!({"name": name}));
    }
    ui.invoke(
        "archbuilder.railing.create",
        json!({"points": [[0.0, 5.0], [2.0, 5.0]], "railing_type": "Steel"}),
    );
    let first = spatial::objects(&ui.snapshot(), types::RAILING)[0].id;
    ui.menu("archbuilder.railing.create");
    let tab = ui.app.active().unwrap();
    running::change(tab, running::Change::Param("railing_type", "Glass".into()));
    ui.frame(Vec::new(), Vec::new());
    ui.key(egui::Key::Escape);
    ui.select(&[first]);
    ui.menu(window::CREATE_SIMILAR);
    ui.line("0,8");
    ui.line("2,8");
    ui.line("");
    let snapshot = ui.snapshot();
    let at = types::railing::RAILING_TYPE;
    let made = spatial::objects(&snapshot, types::RAILING);
    assert_eq!(made.len(), 2);
    assert_eq!(made[0].values[at], made[1].values[at]);
}

#[test]
fn the_storey_of_the_component_palette_takes_the_component() {
    use archbuilder::running;
    use archbuilder_commands::family_project::COMPONENT_PLACE;
    let mut ui = Ui::new("fix-component-storey");
    ui.invoke("archbuilder.storey.add", json!({}));
    let mut storeys = spatial::objects(&ui.snapshot(), types::STOREY);
    let snapshot = ui.snapshot();
    storeys.sort_by(|a, b| {
        spatial::storey_elevation(&snapshot, a).total_cmp(&spatial::storey_elevation(&snapshot, b))
    });
    let upper = storeys[1].id;
    ui.invoke(COMPONENT_PLACE, json!({"type": "library:bed_double"}));
    let found = archbuilder::component_picker::entries(
        &ui.snapshot(),
        false,
        "double bed",
        archbuilder::component_picker::Kind::All,
    );
    ui.line(&format!("{COMPONENT_PLACE} type={}", found[0].param));
    let tab = ui.app.active().unwrap();
    assert!(running::tool(tab).is_some(), "{}", ui.labels());
    running::change(tab, running::Change::Storey(upper));
    ui.frame(Vec::new(), Vec::new());
    ui.line("1,1");
    let made = spatial::objects(&ui.snapshot(), types::COMPONENT);
    assert!(made.iter().any(|c| c.header.owner == Some(upper)));
}

#[test]
fn a_copy_of_the_default_3d_view_keeps_shadows_that_are_off_in_realistic() {
    let mut ui = Ui::new("fix-3d-copy");
    ui.draw_walls();
    for intent in [
        Intent::new(window::VIEW_STYLE).with("style", "realistic"),
        Intent::new(window::VIEW_DISPLAY).with("shadows", false),
        Intent::new(window::DUPLICATE_DEFAULT_3D),
    ] {
        ui.frame(Vec::new(), vec![intent]);
        ui.frame(Vec::new(), Vec::new());
    }
    let made = spatial::objects(&ui.snapshot(), types::MODEL_VIEW)[0].id;
    let (_, look) = archbuilder_model::view_look::of(&ui.snapshot(), made).unwrap();
    assert!(!look.shadows);
}

#[test]
fn a_type_with_a_fire_rating_that_is_no_number_keeps_its_window() {
    let mut ui = Ui::new("fix-type-ok");
    install(&mut ui);
    ui.draw_walls();
    let wall = spatial::objects(&ui.snapshot(), types::WALL)[0].id;
    ui.select(&[wall]);
    ui.choose("Edit type");
    // Down the details of the window to the type data, then into the field of the fire rating.
    let shown = |ui: &Ui, text: &str| ui.placed.iter().find(|(t, _)| t == text).map(|p| p.1);
    let over = shown(&ui, "Exterior").unwrap().center();
    ui.point(over);
    for _ in 0..60 {
        ui.frame(Vec::new(), Vec::new());
        if shown(&ui, "Fire rating").is_some() {
            break;
        }
        ui.frame(vec![wheel(-40.0)], Vec::new());
    }
    // The field stands on the row of its label, before the unit.
    let label = shown(&ui, "Fire rating").unwrap();
    let unit = shown(&ui, "minutes").unwrap();
    let field = egui::pos2(unit.left() - 40.0, label.center().y);
    ui.frame(click_at(field), Vec::new());
    ui.frame(vec![egui::Event::Text("abc".into())], Vec::new());
    ui.frame(Vec::new(), Vec::new());
    assert!(
        ui.painted.iter().any(|t| t.contains("abc")),
        "{:?}",
        ui.painted
    );
    ui.choose("OK");
    assert!(ui.labels().contains("apply at once"), "{}", ui.labels());
}

#[test]
fn a_group_in_two_branches_is_renamed_from_one_field() {
    use archbuilder_model::view_settings;
    let mut ui = Ui::new("fix-group-rename");
    install(&mut ui);
    ui.height = 1600.0;
    ui.draw_walls();
    ui.invoke(
        "archbuilder.view.create_section",
        json!({"start": [-1.0, 1.0], "end": [5.0, 1.0]}),
    );
    let snapshot = ui.snapshot();
    let views = [
        spatial::objects(&snapshot, types::PLAN_VIEW)[0].id,
        spatial::objects(&snapshot, types::MODEL_VIEW)[0].id,
    ];
    for view in views {
        ui.invoke(
            "archbuilder.view.set_setting",
            json!({"view": view.to_string(), "key": "browser.group", "value": "Phase A"}),
        );
    }
    ui.frame(Vec::new(), Vec::new());
    let at = ui
        .placed
        .iter()
        .find(|(t, _)| t == "Phase A")
        .unwrap_or_else(|| panic!("{:?}", ui.painted))
        .1
        .center();
    ui.point(at);
    ui.button(at, egui::PointerButton::Secondary, true);
    ui.button(at, egui::PointerButton::Secondary, false);
    click_text(&mut ui, "Rename group");
    ui.frame(Vec::new(), Vec::new());
    ui.frame(vec![egui::Event::Text(" 2".into())], Vec::new());
    ui.key(egui::Key::Enter);
    let group = |view| view_settings::of_view(&ui.snapshot(), view, "browser.group");
    assert!(
        group(views[0]).is_some_and(|g| g.contains('2')),
        "{:?}",
        group(views[0])
    );
}

/// Pictures of 2 by 2 and 4 by 2 pixels.
const SQUARE: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 2, 8, 2, 0,
    0, 0, 253, 212, 154, 115, 0, 0, 0, 16, 73, 68, 65, 84, 120, 156, 99, 104, 112, 80, 0, 34, 6, 8,
    5, 0, 26, 14, 3, 129, 156, 14, 57, 199, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];
const WIDE: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 2, 8, 2, 0,
    0, 0, 240, 202, 234, 52, 0, 0, 0, 16, 73, 68, 65, 84, 120, 156, 99, 104, 112, 80, 128, 35, 6,
    100, 14, 0, 94, 26, 7, 1, 205, 44, 112, 53, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

#[test]
fn reload_from_file_in_the_menu_of_a_picture_on_a_sheet_reads_the_file() {
    use arc_command::{Invocation, Invoker, Permission, Session, Surface};
    let mut ui = Ui::new("fix-reload-item");
    let folder = std::env::temp_dir().join(format!("ab-reload-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("p.png");
    std::fs::write(&file, SQUARE).unwrap();
    ui.invoke("archbuilder.sheet.create", json!({"number": "A-101"}));
    let on = sheet::sheets(&ui.snapshot())[0].id;
    let tab = ui.app.active().unwrap();
    let mut session = Session::new(
        Surface::Ui,
        [Permission::Read, Permission::Edit, Permission::FileRead],
    );
    session.roots = arc_command::Roots::new([&folder], [&folder]).unwrap();
    Invoker::new(&ui.app.product().headless().registry)
        .invoke(
            ui.app.tab(tab).unwrap().document(),
            &session,
            Invocation::new(
                "archbuilder.sheet.import",
                json!({"sheet": on.to_string(), "path": file.display().to_string()}),
            ),
        )
        .unwrap();
    let drawing = |ui: &Ui| {
        let item = sheet::items(&ui.snapshot(), on)[0].0.clone();
        item.values[types::sheet_item::DRAWING].clone()
    };
    let before = drawing(&ui);
    std::fs::write(&file, WIDE).unwrap();
    ui.frame(Vec::new(), Vec::new());
    click_text(&mut ui, "Open in the drawing area");
    // The picture lies in the middle of the page, which is in the middle of the drawing area.
    let nodes = ui.frame(Vec::new(), Vec::new());
    let input = common::command_field(&nodes);
    let below = center(input).y;
    let found = (100..1200).step_by(40).find_map(|x| {
        (100..600).step_by(40).find_map(|y| {
            let at = egui::pos2(x as f32, y as f32);
            if at.y >= below {
                return None;
            }
            ui.point(at);
            ui.button(at, egui::PointerButton::Secondary, true);
            ui.button(at, egui::PointerButton::Secondary, false);
            ui.frame(Vec::new(), Vec::new());
            let shown = ui.painted.iter().any(|t| t == "Reload from file");
            if !shown {
                ui.key(egui::Key::Escape);
            }
            shown.then_some(())
        })
    });
    assert!(found.is_some(), "{:?}", ui.painted);
    click_text(&mut ui, "Reload from file");
    assert_ne!(drawing(&ui), before, "{}", ui.labels());
    let _ = std::fs::remove_dir_all(&folder);
}
