//! `archbuilder.bill.export_register`: the measurement book ([`archbuilder_model::register`]) as a
//! workbook, with a page of every entry and one of the sums.

use std::path::Path;

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, Permission, Registry, UndoBehavior};
use arc_doc::Snapshot;
use archbuilder_commands::export_file;
use archbuilder_commands::structure::language;
use archbuilder_model::register::{self, Kind, Page};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::xlsx::{Lines, workbook};

/// The identifier of the command.
pub const REGISTER_EXPORT: &str = "archbuilder.bill.export_register";

/// Parameters of `archbuilder.bill.export_register`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportRegister {
    /// The file to write (`.xlsx`).
    #[schemars(length(min = 1, max = 4095))]
    pub path: String,
}

/// What `archbuilder.bill.export_register` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RegisterExported {
    /// The work items in the book.
    pub items: usize,
    /// The entries in the book.
    pub entries: usize,
}

fn text(words: &str) -> (String, bool) {
    (words.to_owned(), false)
}

fn number(value: f64) -> (String, bool) {
    // Three decimals, as quantities are written; the last zeros go.
    let value = (value * 1000.0).round() / 1000.0;
    (value.to_string(), true)
}

/// The workbook of `pages` in `language`.
fn book(pages: &[Page], language: &str) -> Result<Vec<u8>> {
    let turkish = language.starts_with("tr");
    let say = |words: [&'static str; 2]| words[usize::from(turkish)];
    let (mut entries, mut sums) = (Lines::new(), Lines::new());
    sums.push(
        [
            ["Code", "Poz no"],
            ["Work", "İşin tanımı"],
            ["Unit", "Birim"],
            ["Quantity", "Miktar"],
        ]
        .map(|w| text(say(w)))
        .to_vec(),
    );
    for page in pages {
        let item = &page.line.item;
        let quantity = page.line.quantity.unwrap_or_default();
        sums.push(vec![
            text(&item.code),
            text(&item.description),
            text(&item.unit),
            number(quantity),
        ]);
        entries.push(vec![
            text(&item.code),
            text(&item.description),
            text(&item.unit),
        ]);
        entries.push(
            [
                ["Storey", "Kat"],
                ["Element", "Eleman"],
                ["Count", "Adet"],
                ["Size 1", "Ölçü 1"],
                ["Size 2", "Ölçü 2"],
                ["Size 3", "Ölçü 3"],
                ["Added", "Çoğu"],
                ["Taken off", "Azı (minha)"],
            ]
            .map(|w| text(say(w)))
            .to_vec(),
        );
        for e in &page.entries {
            let name = match e.kind {
                Kind::Element => e.name.clone(),
                Kind::Opening => format!("{}: {}", e.name, say(["opening", "boşluk"])),
                Kind::Shape => {
                    format!(
                        "{}: {}",
                        e.name,
                        say(["joints and shape", "birleşim ve biçim"])
                    )
                }
            };
            let mut row = vec![text(&e.storey), text(&name), number(e.count)];
            // A fourth factor, such as a weight, goes into the last column.
            let last = e.sizes.get(2..).filter(|s| !s.is_empty());
            let last = last.map(|s| s.iter().product::<f64>());
            for size in [e.sizes.first().copied(), e.sizes.get(1).copied(), last] {
                row.push(size.map_or_else(|| text(""), number));
            }
            row.extend(if e.amount < 0.0 {
                [text(""), number(-e.amount)]
            } else {
                [number(e.amount), text("")]
            });
            entries.push(row);
        }
        if page.entries.is_empty() && item.quantity.is_some() {
            entries.push(vec![text(""), text(say(["Typed by hand", "Elle yazıldı"]))]);
        } else if (item.factor - 1.0).abs() > 1e-9 {
            entries.push(vec![
                text(""),
                text(say(["Factor", "Çarpan"])),
                number(item.factor),
            ]);
        }
        let mut total = vec![text(""), text(say(["Total", "Toplam"]))];
        total.extend((0..4).map(|_| text("")));
        total.push(number(quantity));
        entries.push(total);
        entries.push(Vec::new());
    }
    workbook(&[
        (say(["Measurements", "Metraj cetveli"]), &entries),
        (say(["Summary", "İcmal"]), &sums),
    ])
}

/// The measurement book of `snapshot` as a workbook, with the number of its works and entries.
///
/// # Errors
/// `REGISTER_EMPTY` without a bill, and the limit errors of the archive writer.
pub fn write(snapshot: &Snapshot, language: &str) -> Result<(Vec<u8>, usize, usize)> {
    let pages = register::pages(snapshot);
    if pages.is_empty() {
        return Err(Error::new(codes::REGISTER_EMPTY));
    }
    let entries = pages.iter().map(|p| p.entries.len()).sum();
    Ok((book(&pages, language)?, pages.len(), entries))
}

fn export(ctx: &mut Context<'_>, p: ExportRegister) -> Result<RegisterExported> {
    ctx.checkpoint()?;
    let (bytes, items, entries) = write(ctx.snapshot(), &language(ctx))?;
    export_file::write(ctx, Path::new(&p.path), &bytes)?;
    Ok(RegisterExported { items, entries })
}

/// A message identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the command of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            REGISTER_EXPORT,
            Msg {
                message_id: "ab-cmd-bill-export-register-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-bill-export-register-description",
            }
            .message_id,
            export,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileWrite]),
    )
}
