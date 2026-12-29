//! The steel parts for the workshop: `archbuilder.file.export_steel` writes a zip archive with
//! an NC file in the DSTV format for each part, a DXF drawing for each plate and the list of
//! parts and bolts.
//!
//! In an NC file x runs from the start of the part. On the web and on a plate y is measured from
//! the lower edge, on a flange from the edge on the front side.

use std::fmt::Write as _;
use std::path::Path;

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_io_common::zip::{Method, write_archive};
use archbuilder_commands::export_file;
use archbuilder_model::profile::Shape;
use archbuilder_model::steel::{self, Face, Part, Steel, Stock};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::issue::Msg;

/// Writes the steel parts for the workshop.
pub const EXPORT_STEEL: &str = "archbuilder.file.export_steel";

/// Parameters of [`EXPORT_STEEL`].
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportSteel {
    /// The zip file to write.
    pub path: String,
}

/// What was written.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SteelExported {
    /// How many different parts there are.
    pub parts: usize,
    /// How many pieces.
    pub pieces: usize,
    /// How many bolts.
    pub bolts: usize,
    /// The mass of the pieces, in kilograms.
    pub mass: f64,
    /// The members no part was made of: bent ones and leaning columns.
    pub skipped: Vec<IdParam>,
}

/// The code of a profile and whether its flange thickness is that of its wall.
const fn code(shape: Shape) -> (&'static str, bool) {
    match shape {
        Shape::I => ("I", false),
        Shape::Channel => ("U", false),
        Shape::Tee => ("T", false),
        Shape::Angle => ("L", true),
        Shape::Rhs => ("M", true),
        Shape::Chs => ("RO", true),
        Shape::Round => ("RU", false),
        Shape::Rect => ("B", false),
        Shape::Deck | Shape::Cored => ("SO", false),
    }
}

/// Text on one line in the characters every control reads.
pub(crate) fn plain(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            'ç' => 'c',
            'Ç' => 'C',
            'ğ' => 'g',
            'Ğ' => 'G',
            'ı' => 'i',
            'İ' => 'I',
            'ö' => 'o',
            'Ö' => 'O',
            'ş' => 's',
            'Ş' => 'S',
            'ü' => 'u',
            'Ü' => 'U',
            '×' => 'x',
            c if c.is_ascii_graphic() || c == ' ' => c,
            _ => '_',
        })
        .collect()
}

const fn letter(face: Face) -> char {
    match face {
        Face::Front => 'v',
        Face::Top => 'o',
        Face::Bottom => 'u',
        Face::Behind => 'h',
    }
}

/// Millimeters without a minus before a zero.
fn mm(v: f64) -> f64 {
    (v * 1.0e5).round() / 100.0 + 0.0
}

/// A closed contour as the lines of an `AK` or `IK` block.
fn contour(out: &mut String, block: &str, ring: &[[f64; 2]]) {
    out.push_str(block);
    out.push_str("\r\n");
    for (i, [x, y]) in ring.iter().chain(ring.first()).enumerate() {
        let face = if i == 0 { 'v' } else { ' ' };
        let _ = write!(
            out,
            "  {face}{:11.2}u{:11.2}{:11.2}\r\n",
            mm(*x),
            mm(*y),
            0.0
        );
    }
}

/// The NC file of a part.
fn nc(part: &Part, project: &str) -> String {
    let [length, wide] = part.size();
    // Name, code, height, width, flange, web, radius, mass and surface of a meter.
    let (name, code, sizes, mass, paint) = match &part.stock {
        Stock::Profile { section: s, .. } => {
            let (code, wall) = code(s.shape);
            let around = s.loops().first().map_or(0.0, |ring| {
                let edges = ring.iter().zip(ring.iter().cycle().skip(1));
                edges.map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).sum()
            });
            let (flange, web) = match s.shape {
                Shape::Rect => (0.0, s.width),
                Shape::Round => (0.0, 0.0),
                _ if wall => (s.web, s.web),
                _ => (s.flange, s.web),
            };
            let width = if s.shape == Shape::Rect { 0.0 } else { s.width };
            (
                s.name.clone(),
                code,
                [s.depth, width, flange, web, s.radius],
                s.properties().area * s.class.density(),
                around,
            )
        }
        Stock::Plate { thickness, .. } => (
            format!("PL{}", mm(*thickness)),
            "B",
            [wide, 0.0, 0.0, *thickness, 0.0],
            thickness * 7850.0,
            2.0,
        ),
    };
    let mut out = format!(
        "ST\r\n** {0}.nc1\r\n  {1}\r\n  {0}\r\n  1\r\n  {0}\r\n  {2}\r\n  {3}\r\n  {4}\r\n  {code}\r\n",
        part.mark,
        plain(project),
        plain(&part.grade),
        part.count,
        plain(&name),
    );
    let _ = write!(out, "  {0:11.2},{0:11.2}\r\n", mm(length));
    for v in sizes {
        let _ = write!(out, "  {:11.2}\r\n", mm(v));
    }
    let _ = write!(out, "  {mass:11.3}\r\n  {paint:11.3}\r\n");
    // Square ends, then four lines of text.
    for _ in 0..4 {
        out.push_str("        0.000\r\n");
    }
    out.push_str("  \r\n  \r\n  \r\n  \r\n");
    if !part.drills.is_empty() {
        out.push_str("BO\r\n");
        for d in &part.drills {
            let _ = write!(
                out,
                "  {}{:11.2}u{:11.2}{:11.2}{:11.2}\r\n",
                letter(d.face),
                mm(d.at[0]),
                mm(d.at[1]),
                mm(d.diameter),
                0.0,
            );
        }
    }
    match &part.stock {
        Stock::Profile { cuts, .. } => {
            for ring in cuts {
                contour(&mut out, "IK", ring);
            }
        }
        Stock::Plate { outline, .. } => contour(&mut out, "AK", outline),
    }
    out.push_str("EN\r\n");
    out
}

/// The DXF drawing of a plate: its outline and its holes, each on a layer.
fn dxf(outline: &[[f64; 2]], part: &Part) -> String {
    let mut out = crate::flat_dxf::Drawing::new();
    out.ring("CUT", outline);
    for d in &part.drills {
        out.circle("HOLES", d.at, d.diameter);
    }
    out.finished()
}

/// The list of the parts and bolts.
fn list(steel: &Steel, turkish: bool) -> String {
    let mut out = String::from(if turkish {
        "\u{feff}Poz;Adet;Profil;Uzunluk (mm);Genişlik (mm);Malzeme;Delik;Birim ağırlık (kg);Toplam (kg)\r\n"
    } else {
        "\u{feff}Mark;Count;Profile;Length (mm);Width (mm);Grade;Holes;Mass each (kg);Total (kg)\r\n"
    });
    #[expect(clippy::cast_precision_loss, reason = "a count of parts")]
    let count = |n: usize| n as f64;
    for part in &steel.parts {
        let [length, wide] = part.size().map(mm);
        let (name, wide) = match &part.stock {
            Stock::Profile { section, .. } => (section.name.clone(), String::new()),
            Stock::Plate { thickness, .. } => {
                (format!("PL{}", mm(*thickness)), format!("{wide:.1}"))
            }
        };
        let _ = write!(
            out,
            "{};{};{};{length:.1};{wide};{};{};{:.2};{:.2}\r\n",
            part.mark,
            part.count,
            cell(&name),
            cell(&part.grade),
            part.drills.len(),
            part.mass,
            part.mass * count(part.count),
        );
    }
    for (tenths, n) in &steel.bolts {
        let _ = write!(out, ";{n};M{};;;;;;\r\n", f64::from(*tenths) / 10.0);
    }
    out
}

/// A cell that a separator, a quote or a formula in it does not break.
fn cell(text: &str) -> String {
    archbuilder_commands::programme::cell(text)
}

fn export(ctx: &mut Context<'_>, p: ExportSteel) -> Result<SteelExported> {
    let steel = steel::parts(ctx.snapshot());
    if steel.parts.is_empty() {
        return Err(Error::new(codes::STEEL_NONE));
    }
    let turkish = archbuilder_commands::structure::language(ctx).starts_with("tr");
    let project = Path::new(&p.path)
        .file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    let mut files = vec![("list.csv".to_owned(), list(&steel, turkish))];
    for part in &steel.parts {
        files.push((format!("nc/{}.nc1", part.mark), nc(part, &project)));
        if let Stock::Plate { outline, .. } = &part.stock {
            files.push((format!("dxf/{}.dxf", part.mark), dxf(outline, part)));
        }
    }
    let entries: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_bytes()))
        .collect();
    let bytes = write_archive(&entries, Method::Deflate)?;
    export_file::write(ctx, Path::new(&p.path), &bytes)?;
    #[expect(clippy::cast_precision_loss, reason = "a count of parts")]
    let mass = steel.parts.iter().map(|p| p.mass * p.count as f64).sum();
    Ok(SteelExported {
        parts: steel.parts.len(),
        pieces: steel.parts.iter().map(|p| p.count).sum(),
        bolts: steel.bolts.values().sum(),
        mass,
        skipped: steel.skipped.into_iter().map(IdParam).collect(),
    })
}

/// Registers the command of this module.
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub(crate) fn register(registry: &mut Registry) -> Result<()> {
    let label = Msg {
        message_id: "ab-cmd-export-steel-label",
    };
    let description = Msg {
        message_id: "ab-cmd-export-steel-description",
    };
    registry.register(
        CommandSpec::new(
            EXPORT_STEEL,
            label.message_id,
            description.message_id,
            export,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileWrite]),
    )
}
