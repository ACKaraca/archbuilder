//! Open items of the first QA rounds (#53): each check pins what the application does now.

#![allow(clippy::unwrap_used, reason = "tests")]

use std::sync::Arc;

use arc_app::application::{AppConfig, Application};
use arc_app::recent::RecentFiles;
use arc_base::{IdGenerator, Limits};
use arc_doc::package::LockOwner;

fn app_in(dir: &std::path::Path, seed: u64) -> Application {
    let owner = LockOwner {
        user: "test".into(),
        host: "test".into(),
        application: "archbuilder tests".into(),
        time_unix_ms: 0,
    };
    let product = archbuilder::product(Arc::new(arc_command::FixedClock(5)), owner).unwrap();
    let mut next = seed;
    Application::new(
        product,
        AppConfig {
            data_dir: dir.to_path_buf(),
            limits: Limits::DEFAULT,
            id_generators: Box::new(move || {
                next += 1;
                IdGenerator::seeded(next)
            }),
            recent: RecentFiles::new(4),
        },
    )
}

#[test]
fn recovery_does_not_offer_an_untouched_new_document() {
    let dir = std::env::temp_dir().join(format!("ab-qa-recovery-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut crashed = app_in(&dir, 10);
    crashed.new_document_in("en").unwrap();
    drop(crashed);
    // The foundation's recovery prompt drops a session that holds only its starting record.
    let next = app_in(&dir, 50);
    let offers = next.recovery_offers().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(offers.is_empty(), "{} offers", offers.len());
}

#[test]
fn recovery_keeps_a_new_document_with_an_edit() {
    let dir = std::env::temp_dir().join(format!("ab-qa-recovery-edit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut crashed = app_in(&dir, 10);
    let tab = crashed.new_document_in("en").unwrap();
    let by = arc_command::Session::new(
        arc_command::Surface::Ui,
        [arc_command::Permission::Read, arc_command::Permission::Edit],
    );
    let railing = arc_command::Invocation::new(
        "archbuilder.railing.create",
        serde_json::json!({"points": [[0.0, 0.0], [3.0, 0.0]]}),
    );
    crashed.invoke(tab, &by, railing).unwrap();
    drop(crashed);
    let next = app_in(&dir, 50);
    let offers = next.recovery_offers().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(offers.len(), 1);
}

#[test]
fn first_document_language_is_the_saved_setting_not_the_system_one() {
    let dir = std::env::temp_dir().join(format!("ab-qa-language-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.toml");
    let system = ["en_US.UTF-8".to_owned()];
    let mut localizer = archbuilder::localizer(&system).unwrap();
    let mut app = app_in(&dir, 10);
    let (language, problem) =
        archbuilder::startup_language(&mut app, &file, &mut localizer, &system).unwrap();
    assert_eq!((language.as_str(), problem.is_none()), ("en", true));

    std::fs::write(&file, "[ui]\nlanguage = \"tr\"\n").unwrap();
    let (language, _) =
        archbuilder::startup_language(&mut app, &file, &mut localizer, &system).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(language, "tr");
}

/// A platform with no dialog service: nothing can be picked or asked.
struct NoDialogs;

impl arc_app::shell::platform::FileDialogs for NoDialogs {
    fn pick_open(&mut self, _: &[arc_app::product::FileType]) -> Option<std::path::PathBuf> {
        None
    }
    fn pick_save(
        &mut self,
        _: &[arc_app::product::FileType],
        _: Option<&str>,
    ) -> Option<std::path::PathBuf> {
        None
    }
    fn pick_path(
        &mut self,
        _: &arc_app::product::PathDialog,
        _: Option<&str>,
    ) -> Option<std::path::PathBuf> {
        None
    }
    fn ask_close(&mut self, _: &str) -> arc_app::application::CloseAnswer {
        arc_app::application::CloseAnswer::Cancel
    }
    fn can_ask(&self) -> bool {
        false
    }
}

#[test]
fn a_dirty_document_is_asked_about_in_the_window_without_a_dialog_service() {
    use arc_app::shell::platform::{Done, carry_out};
    use arc_app::shell::{Request, Shell};
    let dir = std::env::temp_dir().join(format!("ab-qa-close-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = app_in(&dir, 10);
    let tab = app.new_document_in("en").unwrap();
    let mut shell = Shell::new(&app, archbuilder::config(1).unwrap(), None);
    let by = arc_command::Session::new(
        arc_command::Surface::Ui,
        [arc_command::Permission::Read, arc_command::Permission::Edit],
    );
    let railing = arc_command::Invocation::new(
        "archbuilder.railing.create",
        serde_json::json!({"points": [[0.0, 0.0], [3.0, 0.0]]}),
    );
    app.invoke(tab, &by, railing).unwrap();
    assert!(app.tab(tab).unwrap().is_dirty());
    let done = carry_out(
        &mut shell,
        &mut app,
        &mut NoDialogs,
        &Request::AskClose(tab),
    )
    .unwrap();
    let open = app.tab(tab).is_ok();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(done, Done::Asking);
    assert!(open, "the document stays open until the person answers");
}

#[test]
fn the_3d_extents_cover_the_elements_and_not_the_level_planes() {
    let dir = std::env::temp_dir().join(format!("ab-qa-extents-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = app_in(&dir, 10);
    let tab = app.new_document_in("en").unwrap();
    let snapshot = |app: &Application| app.tab(tab).unwrap().document().snapshot();
    // Levels and storeys only: no box, so the view frames the scene.
    assert!(archbuilder::selection::element_box(&snapshot(&app)).is_none());
    let by = arc_command::Session::new(
        arc_command::Surface::Ui,
        [arc_command::Permission::Read, arc_command::Permission::Edit],
    );
    let wall = arc_command::Invocation::new(
        "archbuilder.wall.create",
        serde_json::json!({"start": [0.0, 0.0], "end": [10.0, 0.0], "height": 3.0}),
    );
    app.invoke(tab, &by, wall).unwrap();
    let (lo, hi) = archbuilder::selection::element_box(&snapshot(&app)).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(lo[0] <= 0.0 && hi[0] >= 10.0, "{lo:?} {hi:?}");
    // One storey with an element: the box is that storey tall, not every level of the project.
    assert!((hi[2] - lo[2] - 3.0).abs() < 1e-9, "{lo:?} {hi:?}");
}
