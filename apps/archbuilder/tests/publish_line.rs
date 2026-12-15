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
