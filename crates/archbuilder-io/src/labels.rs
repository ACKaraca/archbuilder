//! Labels for the equipment: a page to print with a QR code, the mark, the type, the room and the
//! serial number of each component. The code holds the same as text, or an address of the reader's
//! own maintenance system with the identifier of the component behind it.

use std::fmt::Write as _;
use std::path::Path;

use arc_base::{Error, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use archbuilder_model::maintenance::{Served, served};
use archbuilder_model::spatial;
use qrcodegen::{QrCode, QrCodeEcc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::issue::Msg;
use crate::presentation::escaped;

/// Writes the labels.
pub const EXPORT_LABELS: &str = "archbuilder.file.export_labels";

/// The most labels on one page.
const MAX_LABELS: usize = 5000;
/// The quiet zone a reader needs around a code, in modules.
const QUIET: i32 = 4;

/// Parameters of [`EXPORT_LABELS`].
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportLabels {
    /// The HTML file to write; it is printed from the browser.
    pub path: String,
    /// The components; else every one with known upkeep.
    #[serde(default)]
    #[schemars(length(max = 5000))]
    pub components: Option<Vec<IdParam>>,
    /// The start of an address: the code then holds it and the identifier of the component, not
    /// the text of the label.
    #[serde(default)]
    #[schemars(length(max = 512))]
    pub address: Option<String>,
}

/// What was written.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LabelsExported {
    /// How many labels.
    pub labels: usize,
}

const STYLE: &str = "\
@page{size:A4;margin:10mm}body{margin:0;font:9pt system-ui,sans-serif;color:#000}\
main{display:grid;grid-template-columns:repeat(3,62mm);gap:2mm}\
article{box-sizing:border-box;height:34mm;border:.2mm solid #999;padding:2mm;display:flex;gap:2mm;\
break-inside:avoid;overflow:hidden}\
svg{width:28mm;height:28mm;flex:none}div{min-width:0}\
b,span{display:block;overflow-wrap:anywhere}b{font-size:11pt}";

/// The lines of a label.
fn lines(part: &Served) -> Vec<&str> {
    [
        part.mark.as_str(),
        part.kind.as_str(),
        part.room.as_deref().unwrap_or_default(),
        part.upkeep.serial.as_str(),
    ]
    .into_iter()
    .filter(|t| !t.is_empty())
    .collect()
}

/// `text` as a QR code in SVG.
fn code(text: &str) -> Result<String> {
    let code = QrCode::encode_text(text, QrCodeEcc::Medium)
        .map_err(|_| Error::new(PARAMS_INVALID).with_arg("name", "address"))?;
    let size = code.size() + 2 * QUIET;
    let mut path = String::new();
    for y in 0..code.size() {
        for x in 0..code.size() {
            if code.get_module(x, y) {
                // Writing to a text does not fail.
                let _ = write!(path, "M{} {}h1v1h-1z", x + QUIET, y + QUIET);
            }
        }
    }
    Ok(format!(
        "<svg viewBox=\"0 0 {size} {size}\" shape-rendering=\"crispEdges\" aria-hidden=\"true\">\
         <path d=\"{path}\"/></svg>"
    ))
}

/// The page with the labels of `parts`.
fn page(title: &str, parts: &[Served], address: Option<&str>) -> Result<String> {
    let mut out = format!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>{}</title>\
         <style>{STYLE}</style></head><body><main>\n",
        escaped(title)
    );
    for part in parts {
        let lines = lines(part);
        let content = address.map_or_else(|| lines.join("\n"), |a| format!("{a}{}", part.id));
        let _ = write!(out, "<article>{}<div>", code(&content)?);
        for (k, line) in lines.iter().enumerate() {
            let tag = if k == 0 { "b" } else { "span" };
            let _ = write!(out, "<{tag}>{}</{tag}>", escaped(line));
        }
        out.push_str("</div></article>\n");
    }
    out.push_str("</main></body></html>\n");
    Ok(out)
}

fn export(ctx: &mut Context<'_>, p: ExportLabels) -> Result<LabelsExported> {
    let only: Option<Vec<_>> = p
        .components
        .map(|list| list.into_iter().map(|IdParam(id)| id).collect());
    let mut parts = served(ctx.snapshot(), only.as_deref());
    if parts.is_empty() || parts.len() > MAX_LABELS {
        return Err(Error::new(codes::NO_LABELS));
    }
    // In the order they are stuck on: room by room.
    parts.sort_by(|a, b| (&a.room, &a.mark, a.id).cmp(&(&b.room, &b.mark, b.id)));
    let title = spatial::project(ctx.snapshot())
        .and_then(|o| archbuilder_model::types::text(&o.values, 0).map(str::to_owned))
        .unwrap_or_default();
    let address = p
        .address
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty());
    let page = page(&title, &parts, address)?;
    archbuilder_commands::export_file::write(ctx, Path::new(&p.path), page.as_bytes())?;
    Ok(LabelsExported {
        labels: parts.len(),
    })
}

pub(crate) fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            EXPORT_LABELS,
            Msg {
                message_id: "ab-cmd-export-labels-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-export-labels-description",
            }
            .message_id,
            export,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileWrite]),
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;
    use arc_base::id::Identifier;
    use archbuilder_model::maintenance::Upkeep;

    #[test]
    fn a_label_shows_what_its_code_holds() {
        let part = Served {
            id: arc_base::ObjectId::from_u128(7),
            mark: "AHU <1>".to_owned(),
            kind: "Air handler".to_owned(),
            storey: None,
            room: None,
            upkeep: Upkeep::default(),
        };
        assert_eq!(lines(&part), ["AHU <1>", "Air handler"]);
        let made = page("P", std::slice::from_ref(&part), None).unwrap();
        assert!(made.contains("<b>AHU &lt;1&gt;</b><span>Air handler</span>"));
        let other = page("P", &[part], Some("https://example.org/")).unwrap();
        assert_ne!(made, other);
        // The least code has 21 modules and the quiet zone around it.
        assert!(code("A").unwrap().contains("0 0 29 29"));
        assert!(code(&"a".repeat(4000)).is_err());
    }
}
