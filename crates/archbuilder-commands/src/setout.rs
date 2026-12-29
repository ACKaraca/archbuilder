//! The setting-out points of a project: where the grid lines cross, the columns stand, the walls
//! of the lowest storey end and the property lines turn, in project and map coordinates.

use std::path::Path;

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, Permission, Registry, UndoBehavior};
use arc_doc::{Object, Snapshot};
use archbuilder_model::coordinates::{Coordinates, anchors};
use archbuilder_model::{datum, spatial, topo, types};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::programme::cell;
use crate::structure::language;

/// Writes the setting-out points to a file.
pub const EXPORT_SETOUT: &str = "archbuilder.file.export_setout";

/// Parameters of [`EXPORT_SETOUT`].
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportSetout {
    /// The CSV file to write.
    pub path: String,
}

/// The points written.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SetoutExported {
    /// How many points the file has.
    pub points: usize,
    /// Whether they have map coordinates: the project has a survey point with a map position.
    pub map: bool,
}

/// What a point sets out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Grid,
    Column,
    Wall,
    Property,
}

impl Kind {
    const fn word(self, turkish: bool) -> &'static str {
        match (self, turkish) {
            (Self::Grid, false) => "Grid",
            (Self::Grid, true) => "Aks",
            (Self::Column, false) => "Column",
            (Self::Column, true) => "Kolon",
            (Self::Wall, false) => "Wall",
            (Self::Wall, true) => "Duvar",
            (Self::Property, false) => "Property line",
            (Self::Property, true) => "Parsel",
        }
    }
}

struct Point {
    kind: Kind,
    name: String,
    at: [f64; 3],
}

fn name_of(object: &Object, at: usize) -> String {
    types::text(&object.values, at)
        .unwrap_or_default()
        .to_owned()
}

fn grid_points(snapshot: &Snapshot, building: ObjectId, z: f64, out: &mut Vec<Point>) {
    let grids: Vec<(String, Vec<[f64; 2]>)> = datum::grids(snapshot, building)
        .iter()
        .filter_map(|g| datum::Grid::from_values(&g.values))
        .map(|g| (g.label.clone(), g.polyline()))
        .collect();
    for (i, (a, first)) in grids.iter().enumerate() {
        for (b, second) in grids.iter().skip(i + 1) {
            for p in first.iter().zip(first.iter().skip(1)) {
                for q in second.iter().zip(second.iter().skip(1)) {
                    if let Some([x, y]) = datum::cross([*p.0, *p.1], [*q.0, *q.1]) {
                        out.push(Point {
                            kind: Kind::Grid,
                            name: format!("{a}/{b}"),
                            at: [x, y, z],
                        });
                    }
                }
            }
        }
    }
}

/// The setting-out points, those at one place only once for each kind.
fn points(snapshot: &Snapshot) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::new();
    for building in spatial::buildings(snapshot) {
        let storeys = spatial::storeys(snapshot, building.id);
        let lowest = storeys.first();
        let ground = lowest.map_or(0.0, spatial::StoreyLevel::elevation);
        grid_points(snapshot, building.id, ground, &mut out);
        for storey in &storeys {
            let z = storey.elevation();
            for column in spatial::children(snapshot, types::COLUMN, storey.storey.id) {
                let name = name_of(&column, types::column::NAME);
                out.extend(
                    anchors(&column, types::COLUMN)
                        .into_iter()
                        .take(1)
                        .map(|[x, y]| Point {
                            kind: Kind::Column,
                            name: name.clone(),
                            at: [x, y, z],
                        }),
                );
            }
        }
        let walls = lowest.map(|s| spatial::walls(snapshot, s.storey.id));
        for wall in walls.unwrap_or_default() {
            let name = name_of(&wall, types::wall::NAME);
            out.extend(anchors(&wall, types::WALL).into_iter().map(|[x, y]| Point {
                kind: Kind::Wall,
                name: name.clone(),
                at: [x, y, ground],
            }));
        }
    }
    for line in spatial::objects(snapshot, types::PROPERTY_LINE) {
        let name = name_of(&line, types::property_line::NAME);
        for [x, y] in topo::line_points(&line.values).unwrap_or_default() {
            out.push(Point {
                kind: Kind::Property,
                name: name.clone(),
                at: [x, y, 0.0],
            });
        }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|p| {
        // Two walls that meet have one corner.
        let place = p.at.map(|v| format!("{v:.3}"));
        seen.insert((p.kind.word(false), place))
    });
    out
}

fn export(ctx: &mut Context<'_>, p: ExportSetout) -> Result<SetoutExported> {
    let snapshot = ctx.snapshot();
    let found = points(snapshot);
    if found.is_empty() {
        return Err(Error::new(codes::SETOUT_EMPTY));
    }
    let coordinates = Coordinates::of(snapshot);
    let turkish = language(ctx).starts_with("tr");
    let map = coordinates.map.is_some();
    let mut text = String::from(if turkish {
        "\u{feff}No;Tür;Ad;X (m);Y (m);Z (m)"
    } else {
        "\u{feff}No;Kind;Name;X (m);Y (m);Z (m)"
    });
    if map {
        text.push_str(if turkish {
            ";Sağa (m);Yukarı (m);Kot (m)"
        } else {
            ";Easting (m);Northing (m);Height (m)"
        });
    }
    text.push_str("\r\n");
    for (i, point) in found.iter().enumerate() {
        let reading = coordinates.read(point.at);
        let numbers: Vec<String> = reading
            .project
            .into_iter()
            .chain(reading.map.into_iter().flatten())
            // No minus before a zero.
            .map(|v| format!("{:.3}", (v * 1000.0).round() / 1000.0 + 0.0))
            .collect();
        text.push_str(&format!(
            "{};{};{};{}\r\n",
            i + 1,
            point.kind.word(turkish),
            cell(&point.name),
            numbers.join(";"),
        ));
    }
    crate::export_file::write(ctx, Path::new(&p.path), text.as_bytes())?;
    Ok(SetoutExported {
        points: found.len(),
        map,
    })
}

/// A message identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the command of this module.
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Msg {
        message_id: "ab-cmd-export-setout-label",
    };
    let description = Msg {
        message_id: "ab-cmd-export-setout-description",
    };
    registry.register(
        CommandSpec::new(
            EXPORT_SETOUT,
            label.message_id,
            description.message_id,
            export,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileWrite]),
    )
}
