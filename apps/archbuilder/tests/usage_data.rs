//! The usage data a person may allow, through the window: the question of the first start, what is
//! counted afterwards and that no text of the person is in it. One test, because the recording is
//! one per process.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_app::settings::SettingValue;
use arc_app::telemetry;
use common::{Ui, center, click_at};
use serde_json::{Value, json};

#[test]
fn the_question_comes_once_and_the_counts_hold_no_text_of_the_person() {
    let dir = std::env::temp_dir().join(format!("ab-usage-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    telemetry::begin(telemetry::Receiver {
        // Nobody listens there: what is to be sent waits.
        address: "http://127.0.0.1:9".into(),
        app: "archbuilder".into(),
        version: "0.0.0".into(),
        dir: dir.clone(),
    });
    let mut ui = Ui::new("usage");
    arc_app::shell::platform::install_fonts(ui.ctx());
    let on = |ui: &Ui, key| ui.app.settings().get(key).unwrap().value == SettingValue::Bool(true);
    let tick = |ui: &mut Ui, label: &str| {
        let nodes = ui.frame(Vec::new(), Vec::new());
        let node = nodes
            .iter()
            .find(|n| n.label() == Some(label) || n.value() == Some(label))
            .unwrap_or_else(|| panic!("no {label}"));
        ui.frame(click_at(center(node)), Vec::new());
    };
    assert!(!on(&ui, telemetry::BASIC) && !on(&ui, telemetry::ADVANCED));
    // The advanced part cannot be ticked alone.
    tick(&mut ui, "Advanced summary as well");
    tick(&mut ui, "Basic summary");
    tick(&mut ui, "Save My Choice");
    assert!(on(&ui, telemetry::BASIC) && !on(&ui, telemetry::ADVANCED));
    ui.frame(Vec::new(), Vec::new());
    assert!(
        !ui.painted.iter().any(|t| t == "Save My Choice"),
        "asked once"
    );
    ui.app
        .settings_mut()
        .set(
            arc_app::settings::Scope::User,
            telemetry::ADVANCED,
            SettingValue::Bool(true),
        )
        .unwrap();
    telemetry::apply(ui.app.settings());

    ui.draw_walls();
    ui.menu("app.edit.undo");
    ui.invoke(
        "archbuilder.level.create",
        json!({"name": "Ada's villa", "elevation": 9.0}),
    );
    ui.line("Ada's secret word");
    ui.menu(archbuilder::shortcuts::ui::OPEN_VIEW);
    telemetry::end();

    let text = std::fs::read_to_string(dir.join("usage.json")).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!text.contains("Ada") && !text.contains("secret"), "{text}");
    let kept: Value = serde_json::from_str(&text).unwrap();
    let counts = &kept["counts"];
    assert_eq!(counts["sessions"], 1);
    assert_eq!(
        counts["commands"]["archbuilder.wall.create"],
        json!([4, 1, 0, 0])
    );
    assert_eq!(counts["tables"]["views"]["three_d"], 1);
    assert!(
        counts["tables"]["origins"]["menu"].as_u64().unwrap() >= 2,
        "{counts}"
    );
}
