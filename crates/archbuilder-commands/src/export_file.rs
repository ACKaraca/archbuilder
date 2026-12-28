//! The one way a derived file (IFC, PDF, DXF, mesh, CSV and every other export) reaches the disk:
//! [`write()`] for a command, [`write_path`] for the headless subcommands. Both refuse to replace a
//! project: a target with the extension `.archb`, and an existing file that is a package under
//! whatever name, so a symlink, a hard link and another letter case of the open document are
//! refused too.

use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::path::Path;

use arc_base::{Error, Result};
use arc_command::Context;
use arc_command::error::codes::PATH_IO;

use crate::error::codes;

/// The extension of a project file.
const EXTENSION: &str = "archb";

fn io(error: std::io::Error) -> Error {
    Error::new(PATH_IO).with_source(error)
}

fn refused(path: &Path) -> Error {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    Error::new(codes::EXPORT_OVER_PROJECT).with_arg("file", name.into_owned())
}

fn named_as_project(path: &Path) -> Result<()> {
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
    {
        return Err(refused(path));
    }
    Ok(())
}

/// Refuses an existing file that is a package: the database header names the application, which no
/// link or letter case of the path changes.
fn holds_project(path: &Path) -> Result<()> {
    match std::fs::canonicalize(path) {
        Ok(real) => named_as_project(&real).map_err(|_| refused(path))?,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(io(error)),
    }
    if !std::fs::metadata(path).map_err(io)?.is_file() {
        return Ok(());
    }
    let mut header = Vec::with_capacity(100);
    File::open(path)
        .and_then(|f| f.take(100).read_to_end(&mut header))
        .map_err(io)?;
    let application = arc_doc::package::APPLICATION_ID.to_be_bytes();
    if header.starts_with(b"SQLite format 3\0") && header.get(68..72) == Some(&application[..]) {
        return Err(refused(path));
    }
    Ok(())
}

/// Writes `bytes` to `path` for a headless subcommand, whose paths the caller chose.
///
/// # Errors
/// `ab.cmd.export_over_project` when the target is a project; `cmd.path.io`.
pub fn write_path(path: &Path, bytes: &[u8]) -> Result<()> {
    named_as_project(path)?;
    holds_project(path)?;
    std::fs::write(path, bytes).map_err(io)
}

/// Creates the file `path` for an export that is written piece by piece, under the rules of
/// [`write_path`].
///
/// # Errors
/// `ab.cmd.export_over_project` when the target is a project; `cmd.path.io`.
pub fn create_path(path: &Path) -> Result<File> {
    named_as_project(path)?;
    holds_project(path)?;
    File::create(path).map_err(io)
}

/// Puts the finished file `from` in place of `path` under the rules of [`write_path`].
///
/// # Errors
/// `ab.cmd.export_over_project` when the target is a project; `cmd.path.io`.
pub fn move_to(from: &Path, path: &Path) -> Result<()> {
    named_as_project(path)?;
    holds_project(path)?;
    std::fs::rename(from, path).map_err(io)
}

/// Writes `bytes` to `path` for a command, inside the write roots of the session.
///
/// # Errors
/// `ab.cmd.export_over_project` when the target is a project, the errors of
/// [`Context::create_write`] and `cmd.path.io`.
pub fn write(ctx: &Context<'_>, path: &Path, bytes: &[u8]) -> Result<()> {
    named_as_project(path)?;
    // The exclusive create checks the roots before anything is told about an existing file.
    let mut target = match ctx.create_new(path) {
        Ok(file) => file,
        Err(error) if error.code() == PATH_IO.code => {
            holds_project(path)?;
            // shortcut: writes in place; an interrupted write leaves a partial file, upgrade to a
            // temporary file and `replace_file` as the application's save does.
            ctx.create_write(path)?
        }
        Err(error) => return Err(error),
    };
    target
        .write_all(bytes)
        .and_then(|()| target.flush())
        .map_err(io)
}
