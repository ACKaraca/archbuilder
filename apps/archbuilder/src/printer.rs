//! The printers of the computer and a PDF file on its way to one of them.
//!
//! A system with CUPS takes the file as it is through `lp`. Windows has no such program: there the
//! pages go as pictures through the printing of the system, driven by its own `powershell.exe`.
//! Nothing of the project becomes part of a script: what differs from print to print goes through
//! the environment of the program.

use std::process::{Command, Stdio};

/// What a print can fail with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// The system has no program to print with, or no printer of the name.
    NoPrinter,
    /// A page could not be drawn, or the printer refused the pages: what the system said.
    Failed(String),
}

/// How a file is printed.
#[derive(Debug, Clone)]
pub struct Job {
    /// The printer.
    pub printer: String,
    /// The name of the job in the queue of the printer.
    pub title: String,
    /// How many of each page.
    pub copies: u16,
    /// Whether a page is made smaller or larger to fill the paper; else it keeps its true scale.
    pub fit: bool,
}

/// The printers, the usual one first.
#[must_use]
pub fn printers() -> Vec<String> {
    let (usual, all) = system::names();
    let mut out: Vec<String> = usual.into_iter().collect();
    for name in all {
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// Sends the PDF file `pdf` to a printer; it returns when the printer has taken the pages.
///
/// # Errors
/// When there is no such printer or it refuses the pages.
pub fn print(pdf: Vec<u8>, job: &Job) -> Result<(), Fault> {
    system::print(pdf, job)
}

/// The lines a program writes; none when it cannot run.
fn lines(command: &mut Command) -> Vec<String> {
    command
        .stdin(Stdio::null())
        .output()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(|l| l.trim().to_owned())
                .filter(|l| !l.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(not(windows))]
mod system {
    use super::{Command, Fault, Job, Stdio, lines};
    use std::io::Write as _;

    pub fn names() -> (Option<String>, Vec<String>) {
        // `system default destination: name`, in the language of the system without this.
        let usual = lines(Command::new("lpstat").arg("-d").env("LC_ALL", "C"))
            .iter()
            .find_map(|l| {
                Some(
                    l.strip_prefix("system default destination:")?
                        .trim()
                        .to_owned(),
                )
            });
        (usual, lines(Command::new("lpstat").arg("-e")))
    }

    pub fn print(pdf: Vec<u8>, job: &Job) -> Result<(), Fault> {
        let mut child = Command::new("lp")
            .args(["-d", &job.printer, "-n", &job.copies.to_string()])
            .args(["-t", &job.title, "-o"])
            .arg(if job.fit {
                "print-scaling=fit"
            } else {
                "print-scaling=none"
            })
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| Fault::NoPrinter)?;
        let sent = child
            .stdin
            .take()
            .is_some_and(|mut to| to.write_all(&pdf).is_ok());
        let done = child.wait().is_ok_and(|s| s.success());
        if sent && done {
            Ok(())
        } else {
            Err(Fault::Failed(String::new()))
        }
    }
}

#[cfg(windows)]
mod system {
    use super::{Command, Fault, Job, Stdio, lines};
    use std::os::windows::process::CommandExt as _;
    use std::path::Path;

    /// No console window flashes up.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    const LIST: &str = "
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
Add-Type -AssemblyName System.Drawing
(New-Object System.Drawing.Printing.PrinterSettings).PrinterName
[System.Drawing.Printing.PrinterSettings]::InstalledPrinters
";

    /// Prints the pictures of a folder in the order of their names, each on the paper of its size
    /// when the printer has it. Lengths are in hundredths of an inch, as the system counts them.
    const PRINT: &str = "
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$doc = New-Object System.Drawing.Printing.PrintDocument
$doc.PrinterSettings.PrinterName = $env:ARC_PRINT_NAME
if (-not $doc.PrinterSettings.IsValid) { exit 3 }
$doc.PrinterSettings.Copies = [int16]$env:ARC_PRINT_COPIES
$doc.DocumentName = $env:ARC_PRINT_TITLE
$doc.PrintController = New-Object System.Drawing.Printing.StandardPrintController
if ($env:ARC_PRINT_FILE) {
  $doc.PrinterSettings.PrintToFile = $true
  $doc.PrinterSettings.PrintFileName = $env:ARC_PRINT_FILE
}
$files = @(Get-ChildItem -LiteralPath $env:ARC_PRINT_DIR -Filter *.png | Sort-Object Name)
$sizes = @($env:ARC_PRINT_SIZES.Split(';') | ForEach-Object {
  ,@($_.Split('x') | ForEach-Object {
    [double]::Parse($_, [Globalization.CultureInfo]::InvariantCulture) / 0.254 })
})
$at = @{ page = 0 }
$doc.add_QueryPageSettings({ param($from, $e)
  $w = $sizes[$at.page][0]; $h = $sizes[$at.page][1]
  $short = [Math]::Min($w, $h); $long = [Math]::Max($w, $h)
  foreach ($paper in $doc.PrinterSettings.PaperSizes) {
    if ([Math]::Abs($paper.Width - $short) -lt 8 -and [Math]::Abs($paper.Height - $long) -lt 8) {
      $e.PageSettings.PaperSize = $paper
      break
    }
  }
  $e.PageSettings.Landscape = $w -gt $h
})
$doc.add_PrintPage({ param($from, $e)
  $w = $sizes[$at.page][0]; $h = $sizes[$at.page][1]
  $left = $e.PageSettings.HardMarginX; $top = $e.PageSettings.HardMarginY
  $paper = $e.PageBounds
  $k = 1.0
  if ($env:ARC_PRINT_FIT -eq '1') {
    $k = [Math]::Min(($paper.Width - 2 * $left) / $w, ($paper.Height - 2 * $top) / $h)
  }
  $x = ($paper.Width - $w * $k) / 2 - $left
  $y = ($paper.Height - $h * $k) / 2 - $top
  $picture = [System.Drawing.Image]::FromFile($files[$at.page].FullName)
  try {
    $e.Graphics.DrawImage($picture, [single]$x, [single]$y, [single]($w * $k), [single]($h * $k))
  } finally { $picture.Dispose() }
  $at.page++
  $e.HasMorePages = $at.page -lt $files.Count
})
$doc.Print()
";

    fn shell(script: &str) -> Command {
        let mut command = Command::new("powershell.exe");
        command
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .creation_flags(CREATE_NO_WINDOW);
        command
    }

    pub fn names() -> (Option<String>, Vec<String>) {
        (None, lines(&mut shell(LIST)))
    }

    pub fn print(pdf: Vec<u8>, job: &Job) -> Result<(), Fault> {
        print_to(pdf, job, None)
    }

    pub(super) fn print_to(pdf: Vec<u8>, job: &Job, file: Option<&Path>) -> Result<(), Fault> {
        let now = std::time::UNIX_EPOCH.elapsed().map_or(0, |t| t.as_nanos());
        let folder =
            std::env::temp_dir().join(format!("archbuilder-print-{}-{now}", std::process::id()));
        std::fs::create_dir(&folder).map_err(|e| Fault::Failed(e.to_string()))?;
        let done = send(pdf, job, (&folder, file));
        // What stays in the temporary folder of the user is taken away by the system.
        let _ = std::fs::remove_dir_all(&folder);
        done
    }

    fn send(pdf: Vec<u8>, job: &Job, (folder, file): (&Path, Option<&Path>)) -> Result<(), Fault> {
        let mut sizes = Vec::new();
        loop {
            let number = sizes.len() + 1;
            let page = archbuilder_io::pdf_page::print_page(pdf.clone(), number)
                .ok_or(Fault::Failed(String::new()))?;
            let picture = folder.join(format!("{number:05}.png"));
            archbuilder_commands::export_file::write_path(&picture, &page.png)
                .map_err(|e| Fault::Failed(e.to_string()))?;
            sizes.push(format!(
                "{:.2}x{:.2}",
                page.width * 1000.0,
                page.height * 1000.0
            ));
            if number >= page.pages {
                break;
            }
        }
        let mut command = shell(PRINT);
        command
            .env("ARC_PRINT_NAME", &job.printer)
            .env("ARC_PRINT_COPIES", job.copies.to_string())
            .env("ARC_PRINT_TITLE", &job.title)
            .env("ARC_PRINT_FIT", if job.fit { "1" } else { "0" })
            .env("ARC_PRINT_DIR", folder)
            .env("ARC_PRINT_SIZES", sizes.join(";"))
            .env_remove("ARC_PRINT_FILE")
            .stdin(Stdio::null())
            .stdout(Stdio::null());
        if let Some(file) = file {
            command.env("ARC_PRINT_FILE", file);
        }
        let done = command.output().map_err(|_| Fault::NoPrinter)?;
        match done.status.code() {
            Some(0) => Ok(()),
            Some(3) => Err(Fault::NoPrinter),
            _ => {
                let said = String::from_utf8_lossy(&done.stderr);
                Err(Fault::Failed(
                    said.lines().next().unwrap_or_default().to_owned(),
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_printer_that_is_not_there_is_refused() {
        let job = Job {
            printer: "arc-no-such-printer".to_owned(),
            title: "x".to_owned(),
            copies: 1,
            fit: false,
        };
        assert!(print(b"%PDF-1.7\n".to_vec(), &job).is_err());
    }

    /// Prints a page into a file through the printer every Windows has.
    #[cfg(windows)]
    #[test]
    fn windows_prints_a_page() {
        const PRINTER: &str = "Microsoft Print to PDF";
        if !printers().iter().any(|p| p == PRINTER) {
            eprintln!("skipped: no printer {PRINTER}");
            return;
        }
        let pdf = b"%PDF-1.7\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n2 0 obj\n\
            << /Type /Pages /Count 1 /Kids [3 0 R] >>\nendobj\n3 0 obj\n<< /Type /Page \
            /Parent 2 0 R /MediaBox [0 0 842 595] >>\nendobj\ntrailer\n<< /Root 1 0 R >>\n"
            .to_vec();
        let job = Job {
            printer: PRINTER.to_owned(),
            title: "page".to_owned(),
            copies: 1,
            fit: false,
        };
        let out =
            std::env::temp_dir().join(format!("archbuilder-printed-{}.pdf", std::process::id()));
        assert_eq!(system::print_to(pdf, &job, Some(&out)), Ok(()));
        assert!(std::fs::metadata(&out).is_ok_and(|m| m.len() > 500));
        let _ = std::fs::remove_file(out);
    }
}
