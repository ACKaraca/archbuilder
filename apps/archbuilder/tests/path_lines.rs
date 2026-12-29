//! Every command that takes a `path`, typed in the command line, reads or writes its file in the
//! file's own folder, a folder outside the session's roots (the file dialogs do not open on every
//! system, and the window then tells a person to type these forms). The commands with an own branch
//! (`export_ifc`, `export_mesh`, `publish_pdf`, `publish_dxf`) are in `publish_line.rs`.

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests")]

mod common;

use archbuilder_commands::schedules::SCHEDULE_CREATE;
use common::Ui;
use serde_json::json;

const REFUSED: &str = "outside the allowed folders";

/// The labels after `line` was typed; the line must not have been refused for its folder.
fn typed(ui: &mut Ui, line: &str) -> String {
    ui.line(line);
    let said = ui.labels();
    assert!(!said.contains(REFUSED), "{line}: {said}");
    said
}

#[test]
fn typed_path_commands_work_in_the_folder_of_their_file() {
    let mut ui = Ui::new("path-lines");
    ui.draw_walls();
    let dir = std::env::temp_dir().join(format!("archbuilder-path-lines-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (ifc, project, csv, keys) = (
        dir.join("house.ifc"),
        dir.join("house.archb"),
        dir.join("doors.csv"),
        dir.join("keys.json"),
    );
    typed(
        &mut ui,
        &format!("archbuilder.file.export_ifc path={}", ifc.display()),
    );
    typed(
        &mut ui,
        &format!("app.file.save_as path={}", project.display()),
    );
    assert!(project.is_file(), "save_as wrote no file");

    // Writes: the schedule table as CSV, the shortcut table.
    ui.invoke(
        SCHEDULE_CREATE,
        json!({"name": "Doors", "category": "doors"}),
    );
    let said = typed(
        &mut ui,
        &format!(
            "archbuilder.schedule.export_csv schedule=Doors path={}",
            csv.display()
        ),
    );
    assert!(said.contains("doors.csv"), "{said}");
    assert!(csv.is_file(), "export_csv wrote no file: {said}");
    typed(&mut ui, &format!("exportkeys {}", keys.display()));
    assert!(keys.is_file(), "exportkeys wrote no file");

    // Reads: the IFC import (its walls are matched to the document's own by GlobalId), the
    // shortcut import and the loads of a project file.
    for line in [
        format!("archbuilder.file.import_ifc path={}", ifc.display()),
        format!("importkeys {}", keys.display()),
        format!(
            "archbuilder.file.new_from_template path={}",
            project.display()
        ),
        format!(
            "archbuilder.file.transfer_standards path={}",
            project.display()
        ),
        format!("archbuilder.family.load_preview path={}", project.display()),
    ] {
        let said = typed(&mut ui, &line);
        // The others may refuse this project for their own reasons (a template needs an empty
        // document), but never for the folder.
        if line.starts_with("archbuilder.file.import_ifc") {
            assert!(
                said.contains("Ran archbuilder.file.import_ifc on"),
                "{said}"
            );
        }
    }
    // Opening a project by its typed path is the shell's own line.
    typed(
        &mut ui,
        &format!("app.file.open path={}", project.display()),
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_word_of_another_tool_starts_it_and_the_zoom_keeps_the_tool() {
    let mut ui = Ui::new("tool-words");
    ui.line("wall");
    ui.line("0,0");
    ui.line("ZE");
    assert!(ui.prompt().contains("next point"), "{}", ui.prompt());
    ui.line("floor");
    assert!(ui.prompt().starts_with("Floor"), "{}", ui.prompt());
    ui.line("stair");
    assert!(ui.prompt().starts_with("Stair"), "{}", ui.prompt());
    ui.line("wall");
    assert!(ui.prompt().starts_with("Wall"), "{}", ui.prompt());
    ui.line("nothing");
    assert!(ui.prompt().starts_with("Wall"), "{}", ui.prompt());
}
