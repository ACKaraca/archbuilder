//! The precast panels for the factory and the site: `archbuilder.file.export_precast` writes a
//! zip archive with a DXF drawing of each different panel, a DXF plan of each storey with the
//! marks at their places, and the list of the panels with their masses and lifting anchors.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_io_common::zip::{Method, write_archive};
use archbuilder_commands::export_file;
use archbuilder_commands::programme::cell;
use archbuilder_model::precast::{self, Piece};
use archbuilder_model::{spatial, types};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::flat_dxf::Drawing;
use crate::issue::Msg;

/// Writes the precast panels.
pub const EXPORT_PRECAST: &str = "archbuilder.file.export_precast";

/// Parameters of [`EXPORT_PRECAST`].
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportPrecast {
    /// The zip file to write.
    pub path: String,
}

/// What was written.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PrecastExported {
    /// How many different panels there are.
    pub marks: usize,
    /// How many panels.
    pub panels: usize,
    /// Their mass, in kilograms.
    pub mass: f64,
    /// The walls and floors marked as precast that could not be divided.
    pub skipped: Vec<IdParam>,
}

/// The drawing of a panel: its outline, openings and anchors, each on a layer.
fn drawing(piece: &Piece) -> Option<String> {
    let panel = piece.panels.first()?;
    let mut out = Drawing::new();
    out.ring("PANEL", &panel.outline);
    for hole in &panel.holes {
        out.ring("OPENING", hole);
    }
    for at in &panel.lifts {
        out.circle("LIFTING", *at, 0.1);
    }
    let lamellas = if panel.lamellas.is_none() {
        String::new()
    } else {
        format!("  CLT {}", panel.lamellas)
    };
    let text = format!(
        "{} x{}  {:.0}x{:.0}x{:.0}{lamellas}  {:.0} kg",
        piece.mark,
        piece.panels.len(),
        panel.size[0] * 1000.0,
        panel.size[1] * 1000.0,
        panel.thickness * 1000.0,
        panel.mass
    );
    out.text("TEXT", [0.0, -0.3], 0.15, &text);
    Some(out.finished())
}

/// The plan of each storey by its name, with the panels and their marks.
fn plans(ctx: &Context<'_>, pieces: &[Piece]) -> Vec<(String, Drawing)> {
    let mut out: BTreeMap<Option<ObjectId>, (f64, String, Drawing)> = BTreeMap::new();
    for piece in pieces {
        for panel in &piece.panels {
            let (_, _, drawing) = out.entry(panel.storey).or_insert_with(|| {
                let storey = panel.storey.and_then(|s| spatial::get(ctx.snapshot(), s));
                let height = |s: &_| spatial::storey_elevation(ctx.snapshot(), s);
                (
                    storey.as_deref().map_or(0.0, height),
                    storey
                        .and_then(|s| types::text(&s.values, 0).map(str::to_owned))
                        .unwrap_or_default(),
                    Drawing::new(),
                )
            });
            let layer = if panel.wall { "WALLS" } else { "FLOORS" };
            drawing.ring(layer, &panel.plan);
            #[allow(clippy::cast_precision_loss, reason = "a count of corners")]
            let count = panel.plan.len().max(1) as f64;
            let sum = panel
                .plan
                .iter()
                .fold([0.0, 0.0], |m, p| [m[0] + p[0], m[1] + p[1]]);
            drawing.text("MARKS", [sum[0] / count, sum[1] / count], 0.2, &piece.mark);
        }
    }
    let mut out: Vec<_> = out.into_values().collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.into_iter()
        .map(|(_, name, drawing)| (name, drawing))
        .collect()
}

fn list(pieces: &[Piece], turkish: bool) -> String {
    let mut out = String::from(if turkish {
        "\u{feff}Poz;Adet;Uzunluk (mm);Yükseklik ya da genişlik (mm);Kalınlık (mm);Alan (m²);Malzeme;Lameller (mm);Birim ağırlık (kg);Toplam (kg);Kaldırma ankrajı;Ankraj sınıfı (t)\r\n"
    } else {
        "\u{feff}Mark;Count;Length (mm);Height or width (mm);Thickness (mm);Area (m²);Material;Lamellas (mm);Mass each (kg);Total (kg);Lifting anchors;Anchor class (t)\r\n"
    });
    #[allow(clippy::cast_precision_loss, reason = "a count of panels")]
    let count = |n: usize| n as f64;
    for piece in pieces {
        let Some(panel) = piece.panels.first() else {
            continue;
        };
        let _ = write!(
            out,
            "{};{};{:.0};{:.0};{:.0};{:.2};{};{};{:.0};{:.0};{};{}\r\n",
            piece.mark,
            piece.panels.len(),
            panel.size[0] * 1000.0,
            panel.size[1] * 1000.0,
            panel.thickness * 1000.0,
            panel.area,
            cell(&panel.concrete),
            // A formula or a date is what a spreadsheet reads from a dash between numbers.
            panel.lamellas.to_string().replace('-', " / "),
            panel.mass,
            panel.mass * count(piece.panels.len()),
            panel.lifts.len(),
            panel
                .anchor()
                .map_or_else(|| "> 20".to_owned(), |a| format!("{:.1}", a / 1000.0)),
        );
    }
    out
}

fn export(ctx: &mut Context<'_>, p: ExportPrecast) -> Result<PrecastExported> {
    let found = precast::of_project(ctx.snapshot());
    if found.pieces.is_empty() {
        return Err(Error::new(codes::PRECAST_NONE));
    }
    let turkish = archbuilder_commands::structure::language(ctx).starts_with("tr");
    let mut files = vec![("list.csv".to_owned(), list(&found.pieces, turkish))];
    for piece in &found.pieces {
        if let Some(text) = drawing(piece) {
            files.push((format!("panels/{}.dxf", piece.mark), text));
        }
    }
    for (k, (name, plan)) in plans(ctx, &found.pieces).into_iter().enumerate() {
        // A name of a storey may hold what a file name may not.
        let name: String = crate::steel_file::plain(&name)
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        files.push((format!("plans/{}-{name}.dxf", k + 1), plan.finished()));
    }
    let entries: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_bytes()))
        .collect();
    let bytes = write_archive(&entries, Method::Deflate)?;
    export_file::write(ctx, Path::new(&p.path), &bytes)?;
    let panels = || found.pieces.iter().flat_map(|p| &p.panels);
    Ok(PrecastExported {
        marks: found.pieces.len(),
        panels: panels().count(),
        mass: panels().map(|p| p.mass).sum(),
        skipped: found.skipped.iter().copied().map(IdParam).collect(),
    })
}

/// Registers the command of this module.
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub(crate) fn register(registry: &mut Registry) -> Result<()> {
    let label = Msg {
        message_id: "ab-cmd-export-precast-label",
    };
    let description = Msg {
        message_id: "ab-cmd-export-precast-description",
    };
    registry.register(
        CommandSpec::new(
            EXPORT_PRECAST,
            label.message_id,
            description.message_id,
            export,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileWrite]),
    )
}
