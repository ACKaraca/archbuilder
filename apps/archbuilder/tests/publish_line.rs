//! Publishing from the command line: `archbuilder.file.publish_pdf path=<file>` is what the window
//! tells a person to type when no file dialog opens, so it must write the file.

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests")]

mod common;

use archbuilder_commands::sheet::SHEET_CREATE;
use common::Ui;
use serde_json::json;

#[test]
fn a_typed_publish_line_writes_the_pdf_in_its_folder() {
    let mut ui = Ui::new("publish-line");
    ui.draw_walls();
    ui.invoke(SHEET_CREATE, json!({"number": "A-101"}));
    let dir = std::env::temp_dir().join(format!("archbuilder-publish-line-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("set.pdf");
    ui.line(&format!(
        "archbuilder.file.publish_pdf path={}",
        file.display()
    ));
    let bytes = std::fs::read(&file).unwrap_or_default();
    let said = ui.labels();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(bytes.starts_with(b"%PDF"), "no PDF written: {said}");
    assert!(said.contains("Published"), "{said}");
}

/// The same for the exports that are written by typed lines: IFC and mesh files land where the line
/// says, in a folder outside the session's roots.
#[test]
fn a_typed_export_line_writes_the_file_in_its_folder() {
    let mut ui = Ui::new("export-line");
    ui.draw_walls();
    let dir = std::env::temp_dir().join(format!("archbuilder-export-line-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mesh = dir.join("house.obj");
    let ifc = dir.join("house.ifc");
    ui.line(&format!(
        "archbuilder.file.export_mesh path={}",
        mesh.display()
    ));
    let said_mesh = ui.labels();
    ui.line(&format!(
        "archbuilder.file.export_ifc path={}",
        ifc.display()
    ));
    let said = ui.labels();
    let (mesh_size, ifc_size) = (
        std::fs::metadata(&mesh).map_or(0, |m| m.len()),
        std::fs::metadata(&ifc).map_or(0, |m| m.len()),
    );
    let _ = std::fs::remove_dir_all(&dir);
    assert!(mesh_size > 0, "no mesh written: {said_mesh}");
    assert!(ifc_size > 0, "no IFC written: {said}");
}

/// The button without a file dialog asks for the path at a prompt: the answer works in its folder
/// like the typed line does.
#[test]
fn a_path_answered_at_the_prompt_is_written_in_its_folder() {
    let dir = std::env::temp_dir().join(format!("archbuilder-prompt-path-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (command, name) in [
        ("archbuilder.file.publish_pdf", "set.pdf"),
        ("archbuilder.file.publish_dxf", "set.dxf"),
    ] {
        let mut ui = Ui::new("prompt-path");
        ui.draw_walls();
        ui.invoke(SHEET_CREATE, json!({"number": "A-101"}));
        if command.ends_with("dxf") {
            // It writes a sheet or the open plan.
            ui.invoke(
                archbuilder::shortcuts::ui::OPEN_VIEW,
                json!({"view": "plan"}),
            );
        }
        let before = std::fs::read_dir(&dir).unwrap().count();
        ui.line(command);
        assert!(ui.labels().contains("Enter path"), "{command}");
        ui.line(&dir.join(name).display().to_string());
        let said = ui.labels();
        let after = std::fs::read_dir(&dir).unwrap().count();
        assert!(after > before, "{command} wrote nothing: {said}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
