//! `archbuilder`: the desktop application. Gathers the clock, the edit-lock owner, the data
//! directory with the user settings, recent files, window states and logs, and the files named
//! on the command line, builds the product and runs the event loop. A start-up failure is
//! reported on standard error with a non-zero exit code, on Windows in a message box too.

// Without this a release build opens a console window behind the application.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use arc_app::application::{AppConfig, Application};
use arc_app::locale::Localizer;
use arc_app::recent::RecentFiles;
use arc_app::shell::UserFiles;
use arc_app::shell::event_loop::{self, Startup};
use arc_app::shell::start_log::{START_LOG, StartLog};
use arc_base::id::{IdGenerator, RandomSource, TimeSource};
use arc_base::{Error, Limits};
use arc_command::Clock;
use arc_doc::package::LockOwner;

/// The most recent files kept.
const RECENT: usize = 20;

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The system clock.
struct SystemClock;

impl Clock for SystemClock {
    fn now_unix_millis(&self) -> u64 {
        now_millis()
    }
}

impl TimeSource for SystemClock {
    fn unix_millis(&mut self) -> u64 {
        now_millis()
    }
}

/// SplitMix64 over a seed from the clock, the process and a counter: the random field of
/// identifiers needs uniqueness, not secrecy.
struct Mix(u64);

impl RandomSource for Mix {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// Writes a start-up problem that does not stop the application to standard error, once.
fn report(error: &Error, localizer: &Localizer) {
    let _ = writeln!(
        std::io::stderr(),
        "{}",
        archbuilder::describe(error, Some(localizer))
    );
}

/// Runs the application; the error is the start-up failure as a line for standard error.
fn start() -> Result<(), String> {
    let fail = |e: Error| archbuilder::describe(&e, None);
    let owner = LockOwner {
        user: arc_app::user::system_user_name().unwrap_or_default(),
        host: archbuilder::env(&["HOSTNAME", "COMPUTERNAME"], "localhost"),
        application: format!("archbuilder {}", env!("CARGO_PKG_VERSION")),
        time_unix_ms: now_millis(),
    };
    let os_locales = archbuilder::os_locales();
    let mut localizer = archbuilder::localizer(&os_locales).map_err(fail)?;
    let with = |e: Error| archbuilder::describe(&e, archbuilder::localizer(&[]).ok().as_ref());
    let dir = archbuilder::data_dir();
    std::fs::create_dir_all(&dir).map_err(|e| {
        with(
            Error::new(arc_app::codes::FILE_WRITE_FAILED)
                .with_arg("path", dir.display().to_string())
                .with_source(e),
        )
    })?;
    let start_log = StartLog::begin(&dir.join("logs"), env!("CARGO_PKG_VERSION"));
    // Before the product, which has settings for it only then.
    if let Some(address) = archbuilder::USAGE_RECEIVER.filter(|a| !a.is_empty()) {
        arc_app::telemetry::begin(arc_app::telemetry::Receiver {
            address: address.trim_end_matches('/').to_owned(),
            app: "archbuilder".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            dir: dir.clone(),
        });
    }
    let notices = archbuilder::Notices::default();
    let product =
        archbuilder::product_with(Arc::new(SystemClock), owner, notices.clone()).map_err(with)?;
    let recent_path = dir.join("recent.toml");
    let (recent, _) =
        RecentFiles::load(&recent_path, RECENT).unwrap_or((RecentFiles::new(RECENT), None));
    let seed = now_millis() ^ (u64::from(std::process::id()) << 32);
    let counter = AtomicU64::new(0);
    let config = AppConfig {
        data_dir: dir.clone(),
        limits: Limits::DEFAULT,
        id_generators: Box::new(move || {
            let n = counter.fetch_add(1, Ordering::Relaxed);
            IdGenerator::new(
                SystemClock,
                Mix(seed ^ n.wrapping_mul(0xA24B_AED4_963E_E407)),
            )
        }),
        recent,
    };
    let mut app = Application::new(product, config);
    // Start-up reports are in the saved interface language, not the system's.
    match archbuilder::startup_language(
        &mut app,
        &dir.join("settings.toml"),
        &mut localizer,
        &os_locales,
    ) {
        Ok((_, Some(problem))) | Err(problem) => report(&problem, &localizer),
        Ok((_, None)) => {}
    }
    let mut problems = Vec::new();
    for file in std::env::args_os().skip(1).map(PathBuf::from) {
        // A file that cannot be opened is reported, in the window too, and the application still
        // starts.
        if let Err(e) = app.open(&file) {
            report(&e, &localizer);
            problems.push((file, e));
        }
    }
    // A document tells what did not open in its command line; without one the start screen shows,
    // and a notification tells it.
    if !app.tabs().is_empty()
        && let Ok(mut lines) = notices.lock()
    {
        let line = |(file, e): (PathBuf, Error)| archbuilder::not_opened(&file, &e, &localizer);
        lines.extend(problems.drain(..).map(line));
    }
    let gpu = start_log.gpu().map_err(with)?;
    let title = archbuilder::title(&localizer);
    let result = event_loop::run(Startup {
        app,
        config: archbuilder::config(seed.rotate_left(17)).map_err(with)?,
        localizer,
        gpu,
        title,
        window_states: Some(dir.join("windows.toml")),
        files: Some(UserFiles {
            settings: dir.join("settings.toml"),
            recent: recent_path,
        }),
        os_locales,
        problems: problems.into_iter().map(|(_, e)| e).collect(),
        log_dir: Some(dir.join("logs")),
        instance: None,
        automation_dir: None,
        start_log: Some(start_log),
    });
    result.map_err(with)
}

fn main() -> ExitCode {
    // A release build has no console of its own: the line shows when the output is piped.
    if std::env::args_os().nth(1).is_some_and(|a| a == "--version") {
        return match writeln!(
            std::io::stdout(),
            "archbuilder {}",
            env!("CARGO_PKG_VERSION")
        ) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        };
    }
    // A panic would end the process without a word; the start log has its place.
    let ended = std::panic::catch_unwind(start).unwrap_or_else(|_| {
        let log = archbuilder::data_dir().join("logs").join(START_LOG);
        Err(format!("ArchBuilder: {}", log.display()))
    });
    match ended {
        Ok(()) => ExitCode::SUCCESS,
        Err(line) => {
            let _ = writeln!(std::io::stderr(), "{line}");
            #[cfg(windows)]
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("ArchBuilder")
                .set_description(line)
                .show();
            ExitCode::FAILURE
        }
    }
}
