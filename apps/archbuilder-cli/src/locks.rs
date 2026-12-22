//! The edit locks of the projects a run saves. A program that was killed leaves its lock file
//! behind; nobody holds it, so it does not keep the next run out. A lock that is held does, and
//! the refusal names who holds it.

use std::ffi::OsString;
use std::path::Path;

use arc_base::{Error, Limits, Result};
use arc_command::headless::Product;
use arc_doc::package::{Access, Mode, Package, ReadOnlyCause, lock_path};

/// Clears the abandoned locks of the packages named in `args` when the run saves them. Whether a
/// lock is abandoned is the judgement of `arc-doc`: its host is this one and no process holds it.
///
/// # Errors
/// `doc.package.locked` for a package another program is editing, with the user, the host, the
/// process and the application of the holder.
pub fn clear_abandoned(args: &[OsString], product: &Product) -> Result<()> {
    let saves = args.iter().any(|a| a == "--save")
        || args
            .first()
            .is_some_and(|a| a == "import-ifc" || a == "generate");
    if !saves {
        return Ok(());
    }
    for path in args.iter().skip(1).map(Path::new) {
        if !(lock_path(path).is_file() && path.is_file()) {
            continue;
        }
        // An argument that is no package is for the run to refuse.
        let Ok(mut package) = Package::open(path, Mode::Edit(&product.owner), &Limits::DEFAULT)
        else {
            continue;
        };
        let Access::ReadOnly(cause) = package.access() else {
            continue;
        };
        match cause {
            // Taking the lock over and dropping the package removes the lock file.
            ReadOnlyCause::StaleLock(_) => package.take_over(&product.owner)?,
            ReadOnlyCause::Locked(holder) => {
                let mut error = Error::new(arc_doc::error::codes::PACKAGE_LOCKED)
                    .with_arg("user", holder.as_ref().map_or("", |h| &h.user).to_owned())
                    .with_arg("host", holder.as_ref().map_or("", |h| &h.host).to_owned())
                    .with_detail("lock", lock_path(path).display().to_string());
                if let Some(h) = holder {
                    error = error
                        .with_detail("process", i64::from(h.pid))
                        .with_detail("application", h.application.clone());
                }
                return Err(error);
            }
            _ => {}
        }
    }
    Ok(())
}
