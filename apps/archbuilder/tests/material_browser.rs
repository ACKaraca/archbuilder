//! The starter library, the browser over it and materials carried between projects.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use archbuilder_model::material::{Library, Material};
use archbuilder_model::types::MATERIAL;
use common::Ui;
use serde_json::{Value, json};

/// A picture of two by two pixels.
const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 2, 8, 2, 0,
    0, 0, 253, 212, 154, 115, 0, 0, 0, 17, 73, 68, 65, 84, 120, 156, 99, 56, 33, 32, 0, 68, 12, 2,
    96, 26, 0, 26, 222, 3, 161, 123, 9, 50, 219, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

/// Runs a command with the permissions of the file commands.
fn run(ui: &mut Ui, command: &str, params: Value) -> Result<Value, arc_base::Error> {
    use arc_command::{Invocation, Invoker, Permission, Session, Surface};
    let tab = ui.app.active().unwrap();
    let mut session = Session::new(
        Surface::Ui,
        [
            Permission::Read,
            Permission::Edit,
            Permission::FileRead,
            Permission::FileWrite,
        ],
    );
    let folder = std::env::temp_dir();
    session.roots = arc_command::Roots::new([&folder], [&folder]).unwrap();
    let invocation = Invocation {
        seed: 7,
        ..Invocation::new(command, params)
    };
    let out = Invoker::new(&ui.app.product().headless().registry).invoke(
        ui.app.tab(tab).unwrap().document(),
        &session,
        invocation,
    );
    ui.frame(Vec::new(), Vec::new());
    out.map(|o| o.value)
}

fn material(ui: &Ui, name: &str) -> Material {
    Library::of(&ui.snapshot()).get(name).unwrap().clone()
}

#[test]
fn library_materials_come_in_once_in_the_language_asked_and_undo_together() {
    let mut ui = Ui::new("materials-library");
    let add = json!({"keys": ["oak_natural", "c30_37_concrete"], "language": "tr"});
    let before = ui.count(MATERIAL);
    let made = run(
        &mut ui,
        "archbuilder.material.add_from_library",
        add.clone(),
    )
    .unwrap();
    assert_eq!(made["created"], 2);
    assert_eq!(material(&ui, "Meşe doğal").extra.library_key, "oak_natural");
    let again = run(&mut ui, "archbuilder.material.add_from_library", add).unwrap();
    assert_eq!(again["created"], 0);
    assert_eq!(ui.count(MATERIAL), before + 2);
    let tab = ui.app.active().unwrap();
    assert!(ui.app.undo(tab).unwrap());
    assert_eq!(ui.count(MATERIAL), before);
}

#[test]
fn materials_and_their_pictures_go_to_another_project_and_names_are_settled() {
    let folder = std::env::temp_dir().join(format!("ab-materials-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let picture = folder.join("p.png");
    std::fs::write(&picture, PNG).unwrap();
    let file = folder.join("m.archbmat").display().to_string();

    let mut from = Ui::new("materials-from");
    let values = json!({"name": "Own", "class": "stone", "manufacturer": "A maker",
        "surface_pattern": "tile", "shading_color": "#112233", "metallic": true,
        "strength": 40.0, "conductivity": 1.5});
    run(&mut from, "archbuilder.material.create", values).unwrap();
    run(
        &mut from,
        "archbuilder.material.set_picture",
        json!({"material": "Own", "path": picture.display().to_string()}),
    )
    .unwrap();
    run(
        &mut from,
        "archbuilder.material.export",
        json!({"path": file, "materials": ["Own"]}),
    )
    .unwrap();

    let mut to = Ui::new("materials-to");
    let before = to.count(MATERIAL);
    let take = |conflict: &str| json!({"path": file, "conflict": conflict});
    let done = run(&mut to, "archbuilder.material.import", take("keep")).unwrap();
    // The materials of a new project are there already under their names.
    assert_eq!(done["added"], 1);
    // Colors travel as `#rrggbb`, so the values are compared as the parameters that carry them.
    let values = |ui: &Ui| archbuilder_commands::material::params_of(&material(ui, "Own"));
    assert_eq!(values(&to), values(&from));
    let pictures = |ui: &Ui| {
        let s = ui.snapshot();
        let id = Library::of(&s).id("Own").unwrap();
        archbuilder_model::texture::covering(&s, id).map(|c| c.pixels.rgba().to_vec())
    };
    assert_eq!(pictures(&to), pictures(&from));
    assert!(pictures(&to).is_some());

    let set = json!({"material": "Own", "strength": 9.0});
    run(&mut to, "archbuilder.material.set", set).unwrap();
    let done = run(&mut to, "archbuilder.material.import", take("keep")).unwrap();
    assert_eq!(done["kept"], 1);
    assert!((material(&to, "Own").extra.strength - 9.0).abs() < 1e-9);
    run(&mut to, "archbuilder.material.import", take("overwrite")).unwrap();
    assert!((material(&to, "Own").extra.strength - 40.0).abs() < 1e-9);
    run(&mut to, "archbuilder.material.import", take("rename")).unwrap();
    assert_eq!(material(&to, "Own (2)").extra.manufacturer, "A maker");

    let hostile = json!({"text": r#"{"format":"archbuilder-materials","version":1,
        "materials":[{"name":"X","density":1e300}]}"#});
    assert!(run(&mut to, "archbuilder.material.paste", hostile).is_err());
    assert_eq!(to.count(MATERIAL), before + 2);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_used_material_is_deleted_only_with_another_in_its_place() {
    let mut ui = Ui::new("materials-delete");
    for name in ["Old", "New"] {
        run(
            &mut ui,
            "archbuilder.material.create",
            json!({"name": name}),
        )
        .unwrap();
    }
    ui.invoke(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [4.0, 0.0], "thickness": 0.2, "height": 3.0}),
    );
    let wall = archbuilder_model::spatial::objects(&ui.snapshot(), archbuilder_model::types::WALL)
        [0]
    .id
    .to_string();
    run(
        &mut ui,
        "archbuilder.face.paint",
        json!({"host": wall, "material": "Old"}),
    )
    .unwrap();
    let before = ui.count(MATERIAL);
    let delete = json!({"material": "Old"});
    assert!(run(&mut ui, "archbuilder.material.delete", delete).is_err());
    let delete = json!({"material": "Old", "replacement": "New"});
    run(&mut ui, "archbuilder.material.delete", delete).unwrap();
    assert_eq!(ui.count(MATERIAL), before - 1);
}

#[test]
fn the_browser_lists_the_library_and_the_form_of_a_project_material() {
    let mut ui = Ui::new("materials-browser");
    run(
        &mut ui,
        "archbuilder.material.create",
        json!({"name": "Mine"}),
    )
    .unwrap();
    ui.menu("archbuilder.materials.browser");

    for _ in 0..3 {
        ui.frame(Vec::new(), Vec::new());
    }
    let seen = |ui: &Ui, text: &str| ui.painted.iter().any(|t| t == text);
    assert!(seen(&ui, "Material Browser"), "{:?}", ui.painted);
    assert!(seen(&ui, "Project"));
    let search = ui.placed.iter().any(|(t, _)| t == "Search materials");
    assert!(search, "{:?}", ui.painted);
    let at = ui.placed.iter().find(|(t, _)| t == "Library").unwrap().1;
    ui.frame(common::click_at(at.center()), Vec::new());
    ui.frame(Vec::new(), Vec::new());
    ui.frame(Vec::new(), Vec::new());
    assert!(seen(&ui, "Add to project"));
    assert!(seen(&ui, "Acoustic ceiling tile 600x600 white"));
}
