//! Made-to-measure cabinets ([`archbuilder_model::casework`]): `archbuilder.cabinet.place` puts
//! one on the floor or against a wall, `archbuilder.cabinet.change` gives it another design,
//! `archbuilder.cabinet.cut_list` tells the panels, the boards and the fittings, and
//! `archbuilder.cabinet.export_cuts` writes them as a table. A cabinet is an ordinary family that
//! keeps its design as its source.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use arc_base::{Error, ObjectId, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{
    CommandSpec, Context, IdParam, Permission, QuantityParam, Registry, UndoBehavior,
};
use arc_doc::{FieldPath, Snapshot};
use archbuilder_model::casework::{
    self, Board, Cabinet, Cell, Column, Fittings, Inside, Kind, Piece, Sheet, Stock,
};
use archbuilder_model::family::def::{Axis, Definition, FormDef, PlaneDef, PlaneRole, limits};
use archbuilder_model::family::loaded::{self, Component, FamilyType, Loaded, families};
use archbuilder_model::spatial;
use archbuilder_model::types::{self, COMPONENT};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::family_project::{CommitFamily, commit};
use crate::fire_water::{against, place as put};
use crate::in_place::{empty, form, load, meters, number, profile, turkish};
use crate::lettering::face;
use crate::structure::ensure_valid;

/// The identifier of the command that places a cabinet.
pub const CABINET_PLACE: &str = "archbuilder.cabinet.place";
/// The identifier of the command that changes cabinets.
pub const CABINET_CHANGE: &str = "archbuilder.cabinet.change";
/// The identifier of the query of the panels and fittings.
pub const CABINET_CUT_LIST: &str = "archbuilder.cabinet.cut_list";
/// The identifier of the command that writes them to a file.
pub const CABINET_EXPORT: &str = "archbuilder.cabinet.export_cuts";

/// What the source of a family of a cabinet begins with.
const SOURCE: &str = "cabinet ";
/// The most cabinets of one list.
const MOST: usize = 500;

type P = [f64; 2];

/// What a cell holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InsideParam {
    /// Loose shelves; none leaves it empty.
    #[default]
    Shelves,
    /// Drawers over each other.
    Drawers,
    /// A rail to hang clothes on.
    Rail,
}

/// A cell of a column.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CellParam {
    /// Its share of the height of the column; 1 when absent.
    #[serde(default)]
    pub share: Option<f64>,
    /// What it holds.
    #[serde(default)]
    pub inside: InsideParam,
    /// The number of shelves or drawers, up to 12.
    #[serde(default)]
    pub count: u32,
    /// Its doors: 0, 1 or 2.
    #[serde(default)]
    pub doors: u32,
}

/// A column of a cabinet.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ColumnParam {
    /// Its share of the width; 1 when absent.
    #[serde(default)]
    pub share: Option<f64>,
    /// Its cells from the top down.
    pub cells: Vec<CellParam>,
}

/// A design. What is left out stays, or is that of a wardrobe.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Design {
    /// The width in meters, 0.2 to 6.
    pub width: Option<f64>,
    /// The depth with the doors in meters, 0.12 to 1.2.
    pub depth: Option<f64>,
    /// The height with the plinth in meters, 0.2 to 3.2.
    pub height: Option<f64>,
    /// The height of the plinth in meters; 0 for a cabinet that hangs.
    pub plinth: Option<f64>,
    /// The thickness of the boards in meters.
    pub board: Option<f64>,
    /// The columns from the left, up to 8 with 32 cells together.
    pub columns: Option<Vec<ColumnParam>>,
}

impl Design {
    fn on(&self, old: &Cabinet) -> Result<Cabinet> {
        let cell = |c: &CellParam| Cell {
            share: c.share.unwrap_or(1.0),
            inside: match c.inside {
                InsideParam::Shelves => Inside::Shelves,
                InsideParam::Drawers => Inside::Drawers,
                InsideParam::Rail => Inside::Rail,
            },
            count: c.count,
            doors: c.doors,
        };
        let columns = self.columns.as_ref().map(|columns| {
            columns
                .iter()
                .map(|c| Column {
                    share: c.share.unwrap_or(1.0),
                    cells: c.cells.iter().map(cell).collect(),
                })
                .collect()
        });
        let new = Cabinet {
            width: self.width.unwrap_or(old.width),
            depth: self.depth.unwrap_or(old.depth),
            height: self.height.unwrap_or(old.height),
            plinth: self.plinth.unwrap_or(old.plinth),
            board: self.board.unwrap_or(old.board),
            columns: columns.unwrap_or_else(|| old.columns.clone()),
        };
        if new.valid() {
            Ok(new)
        } else {
            Err(Error::new(codes::CABINET_INVALID))
        }
    }
}

/// Parameters of `archbuilder.cabinet.place`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlaceCabinet {
    /// The middle in plan, in meters. A wall within 0.6 m takes the back of the cabinet on the face
    /// toward the point; else it stands free.
    pub point: P,
    /// The design; a wardrobe when absent.
    #[serde(default)]
    pub design: Design,
    /// The storey; else the storey of the selection, else the lowest storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The lower edge above the storey's level (a bare number is meters).
    #[serde(default)]
    pub offset: Option<QuantityParam>,
    /// The turn of a free cabinet, in degrees.
    #[serde(default)]
    pub angle: f64,
}

/// Parameters of `archbuilder.cabinet.change`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ChangeCabinet {
    /// The cabinet; else the selected one. Every cabinet of its design changes.
    pub component: Option<IdParam>,
    /// What changes.
    pub design: Design,
}

/// What the commands that place and change return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CabinetDone {
    /// The cabinet.
    pub component: IdParam,
}

/// Parameters of the cut list.
#[derive(Debug, Default, Clone, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct CutParams {
    /// The cabinets; else those of the selection, else all.
    pub objects: Option<Vec<IdParam>>,
    /// The length of the boards in meters; 2.8 without it.
    pub length: Option<f64>,
    /// The width of the boards in meters; 2.1 without it.
    pub width: Option<f64>,
    /// What the saw takes in meters; 0.004 without it.
    pub saw: Option<f64>,
    /// Keeps the grain along the length of the boards.
    pub grain: bool,
}

/// Parameters of `archbuilder.cabinet.export_cuts`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportCuts {
    /// The file to write; its usual extension is `.csv`.
    pub path: String,
    /// The cabinets; else those of the selection, else all.
    #[serde(default)]
    pub objects: Option<Vec<IdParam>>,
    /// The length of the boards in meters; 2.8 without it.
    #[serde(default)]
    pub length: Option<f64>,
    /// The width of the boards in meters; 2.1 without it.
    #[serde(default)]
    pub width: Option<f64>,
    /// What the saw takes in meters; 0.004 without it.
    #[serde(default)]
    pub saw: Option<f64>,
    /// Keeps the grain along the length of the boards.
    #[serde(default)]
    pub grain: bool,
}

/// Panels of one size.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PieceReport {
    /// `body`, `front` or `thin`.
    pub board: &'static str,
    /// What it is.
    pub part: &'static str,
    /// The thickness in meters.
    pub thickness: f64,
    /// The size along the grain in meters.
    pub length: f64,
    /// The size across the grain in meters.
    pub width: f64,
    /// How many there are.
    pub count: usize,
}

/// What `archbuilder.cabinet.cut_list` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CutList {
    /// The number of cabinets.
    pub cabinets: usize,
    /// The panels.
    pub pieces: Vec<PieceReport>,
    /// The number of boards.
    pub boards: usize,
    /// The panels larger than a board, by their place in `pieces`.
    pub too_large: Vec<usize>,
    /// The edge band in meters.
    pub band: f64,
    /// The hinges.
    pub hinges: u32,
    /// The handles.
    pub handles: u32,
    /// The pairs of drawer runners.
    pub runners: u32,
    /// The shelf pins.
    pub pins: u32,
    /// The hanging rails in meters.
    pub rail: f64,
}

/// What `archbuilder.cabinet.export_cuts` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CutsExported {
    /// The number of cabinets.
    pub cabinets: usize,
    /// The number of panels.
    pub panels: usize,
    /// The number of boards.
    pub boards: usize,
}

/// The cut list of some cabinets.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cuts {
    /// The number of cabinets.
    pub cabinets: usize,
    /// The panels.
    pub pieces: Vec<Piece>,
    /// The boards.
    pub sheets: Vec<Sheet>,
    /// The panels larger than a board.
    pub too_large: Vec<usize>,
    /// The fittings.
    pub fittings: Fittings,
    /// The edge band in meters.
    pub band: f64,
}

/// The design of the component `id`, when it is a cabinet.
#[must_use]
pub fn design_of(snapshot: &Snapshot, id: ObjectId) -> Option<Cabinet> {
    let component = Component::of(&*spatial::get(snapshot, id)?)?;
    read(&family_of(snapshot, &component)?)
}

fn family_of(snapshot: &Snapshot, component: &Component) -> Option<Loaded> {
    let ty = FamilyType::of(&*spatial::get(snapshot, component.family_type)?)?;
    Loaded::of(&*spatial::get(snapshot, ty.family)?)
}

fn read(family: &Loaded) -> Option<Cabinet> {
    let def = family.definition().ok()?;
    let text = def.header.source.strip_prefix(SOURCE)?;
    serde_json::from_str::<Cabinet>(text)
        .ok()
        .filter(Cabinet::valid)
}

/// The cabinets of `snapshot`; of `only` when it is not empty.
#[must_use]
pub fn cabinets(snapshot: &Snapshot, only: &[ObjectId]) -> Vec<(ObjectId, Cabinet)> {
    let mut known: BTreeMap<ObjectId, Option<Cabinet>> = BTreeMap::new();
    spatial::objects(snapshot, COMPONENT)
        .iter()
        .filter(|o| only.is_empty() || only.contains(&o.id))
        .filter(|o| !archbuilder_model::phase::is_demolished(snapshot, o.id))
        .filter_map(|o| {
            let component = Component::of(o)?;
            let design = known
                .entry(component.family_type)
                .or_insert_with(|| read(&family_of(snapshot, &component)?));
            Some((o.id, design.clone()?))
        })
        .take(MOST)
        .collect()
}

/// The cut list of `cabinets` from boards of the size `board`.
#[must_use]
pub fn cuts<'a>(cabinets: impl IntoIterator<Item = &'a Cabinet>, board: &Board) -> Cuts {
    let mut out = Cuts::default();
    let mut panels = Vec::new();
    for c in cabinets {
        let made = c.made();
        out.cabinets += 1;
        out.fittings.add(&made.fittings);
        panels.extend(made.panels);
    }
    out.band = panels.iter().map(|p| p.kind.band(p.cut[0], p.cut[1])).sum();
    out.pieces = casework::pieces(&panels);
    (out.sheets, out.too_large) = casework::sheets(&out.pieces, board);
    out
}

/// Fills the shape of `def` with the panels of `cabinet`.
fn shape(cabinet: &Cabinet, def: &mut Definition) -> Result<()> {
    let text = serde_json::to_string(cabinet).map_err(|_| Error::new(PARAMS_INVALID))?;
    def.header.source = format!("{SOURCE}{text}");
    def.profiles.clear();
    def.forms.clear();
    def.planes.clear();
    let made = cabinet.made();
    let panels = made.panels.iter().filter(|p| p.shown).map(|p| {
        let slot = match p.kind.stock() {
            Stock::Front => "Fronts",
            Stock::Body | Stock::Thin => "Body",
        };
        (p.at, slot)
    });
    let metal = made.metal.iter().map(|at| (*at, "Metal"));
    let mut planes: Vec<f64> = Vec::new();
    for (k, ([x, y, z], slot)) in panels.chain(metal).enumerate() {
        let plane = planes
            .iter()
            .position(|p| (p - y.0).abs() < 1.0e-6)
            .unwrap_or_else(|| {
                planes.push(y.0);
                planes.len() - 1
            });
        let outline = format!("outline{}", k + 1);
        // The first coordinate of a plane across the depth goes up.
        let corners = vec![[z.0, x.0], [z.1, x.0], [z.1, x.1], [z.0, x.1]];
        def.profiles
            .push(profile(outline.clone(), Axis::Y, corners));
        def.forms.push(FormDef {
            depth: Some(number(y.1 - y.0)),
            material: slot.to_owned(),
            ..form(
                format!("body{}", k + 1),
                outline,
                &format!("depth{}", plane + 1),
            )
        });
    }
    for (k, offset) in planes.iter().enumerate() {
        let key = format!("depth{}", k + 1);
        def.planes.push(PlaneDef {
            name: key.clone(),
            key,
            axis: Axis::Y,
            offset: number(*offset),
            role: PlaneRole::None,
            strong: false,
        });
    }
    if def.profiles.len() > limits::PROFILES || def.header.source.len() > limits::STRING_BYTES {
        return Err(Error::new(codes::CABINET_INVALID));
    }
    Ok(())
}

fn place(ctx: &mut Context<'_>, p: PlaceCabinet) -> Result<CabinetDone> {
    let storey = crate::wall::storey_for(ctx, p.storey)?.id;
    let cabinet = p.design.on(&Cabinet::default())?;
    if !(p.angle.is_finite() && p.point.iter().all(|v| v.is_finite())) {
        return Err(Error::new(PARAMS_INVALID));
    }
    let offset = meters(ctx, p.offset.as_ref(), 0.0)?;
    // A cabinet of the same design is of the same family.
    let same = families(ctx.snapshot())
        .into_iter()
        .find(|f| read(f).as_ref() == Some(&cabinet))
        .and_then(|f| {
            loaded::family_types(ctx.snapshot())
                .into_iter()
                .find(|t| t.family == f.record)
        });
    let kind = if let Some(ty) = same {
        ty.id
    } else {
        let word = if turkish(ctx) { "Dolap" } else { "Cabinet" };
        let millimeters = |v: f64| (v * 1000.0).round();
        let base = format!(
            "{word} {}x{}x{}",
            millimeters(cabinet.width),
            millimeters(cabinet.depth),
            millimeters(cabinet.height)
        );
        let taken: BTreeSet<String> = families(ctx.snapshot())
            .into_iter()
            .map(|f| f.name)
            .collect();
        let name = (2..=u32::MAX)
            .map(|n| format!("{base} ({n})"))
            .find(|n| !taken.contains(n))
            .filter(|_| taken.contains(&base))
            .unwrap_or(base);
        let mut def = empty(ctx, Some("casework"), Some(name))?;
        shape(&cabinet, &mut def)?;
        load(ctx, &def)?.1
    };
    let (middle, turn) = match face(ctx.snapshot(), storey, p.point) {
        Some((at, out)) => against(at, out, cabinet.depth),
        None => (p.point, p.angle.to_radians()),
    };
    let id = put(
        ctx,
        storey,
        kind,
        (middle, turn, offset),
        [cabinet.width, cabinet.depth],
        BTreeMap::new(),
    )?;
    ensure_valid(ctx)?;
    ctx.set_selection_after(vec![id]);
    Ok(CabinetDone {
        component: IdParam(id),
    })
}

fn change(ctx: &mut Context<'_>, p: ChangeCabinet) -> Result<CabinetDone> {
    let snapshot = ctx.snapshot().clone();
    let ids: Vec<ObjectId> = match p.component {
        Some(IdParam(id)) => vec![id],
        None => ctx.selection().to_vec(),
    };
    let found = ids.iter().find_map(|id| {
        let component = Component::of(&*spatial::get(&snapshot, *id)?)?;
        let family = family_of(&snapshot, &component)?;
        let old = read(&family)?;
        Some((*id, family, old))
    });
    let (id, family, old) = found.ok_or_else(|| Error::new(codes::NO_CABINET))?;
    let new = p.design.on(&old)?;
    let mut def = family.definition()?.as_ref().clone();
    shape(&new, &mut def)?;
    commit(
        ctx,
        CommitFamily {
            family: Some(family.record.to_string()),
            text: def.to_text()?,
            mapping: BTreeMap::new(),
            preview: false,
        },
    )?;
    // The middle of the back stays where it was.
    for c in loaded::components_of(&snapshot, family.record) {
        let (s, co) = c.rotation.sin_cos();
        let by = [(old.width - new.width) / 2.0, old.depth - new.depth];
        let by = if c.mirror { [-by[0], by[1]] } else { by };
        let to = [
            c.origin[0] + co * by[0] - s * by[1],
            c.origin[1] + s * by[0] + co * by[1],
        ];
        for (field, v) in ["x", "y"].into_iter().zip(to) {
            ctx.txn()?
                .modify(c.id, FieldPath::new(field), Some(types::length(v)))?;
        }
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(vec![id]);
    Ok(CabinetDone {
        component: IdParam(id),
    })
}

/// The cut list of what is asked for: the given cabinets, else the selected, else all.
fn asked(ctx: &Context<'_>, p: &CutParams) -> Result<Cuts> {
    let d = Board::default();
    let board = Board {
        length: p.length.unwrap_or(d.length),
        width: p.width.unwrap_or(d.width),
        saw: p.saw.unwrap_or(d.saw),
        turn: !p.grain,
    };
    if !board.valid() {
        return Err(Error::new(PARAMS_INVALID));
    }
    let snapshot = ctx.snapshot();
    let given = p.objects.as_ref().map(|list| {
        let ids: Vec<ObjectId> = list.iter().map(|i| i.0).collect();
        ids
    });
    let found = match given {
        Some(ids) if ids.is_empty() => Vec::new(),
        Some(ids) => cabinets(snapshot, &ids),
        None => {
            let selected = ctx.selection();
            let of = if selected.is_empty() {
                Vec::new()
            } else {
                cabinets(snapshot, selected)
            };
            if of.is_empty() {
                cabinets(snapshot, &[])
            } else {
                of
            }
        }
    };
    if found.is_empty() {
        return Err(Error::new(codes::NO_CABINET));
    }
    Ok(cuts(found.iter().map(|(_, c)| c), &board))
}

fn cut_list(ctx: &Context<'_>, p: &CutParams) -> Result<CutList> {
    let c = asked(ctx, p)?;
    Ok(CutList {
        cabinets: c.cabinets,
        pieces: c
            .pieces
            .iter()
            .map(|p| PieceReport {
                board: p.stock.name(),
                part: p.kind.name(),
                thickness: p.thick,
                length: p.cut[0],
                width: p.cut[1],
                count: p.count,
            })
            .collect(),
        boards: c.sheets.len(),
        too_large: c.too_large,
        band: c.band,
        hinges: c.fittings.hinges,
        handles: c.fittings.handles,
        runners: c.fittings.runners,
        pins: c.fittings.pins,
        rail: c.fittings.rail,
    })
}

/// What a panel is called in a file.
const fn part_name(kind: Kind, turkish: bool) -> &'static str {
    if !turkish {
        return match kind {
            Kind::Side => "Side",
            Kind::Top => "Top",
            Kind::Bottom => "Bottom",
            Kind::Divider => "Divider",
            Kind::Fixed => "Fixed shelf",
            Kind::Shelf => "Shelf",
            Kind::Back => "Back",
            Kind::Plinth => "Plinth",
            Kind::Door => "Door",
            Kind::DrawerFront => "Drawer front",
            Kind::DrawerSide => "Drawer side",
            Kind::DrawerEnd => "Drawer end",
            Kind::DrawerBottom => "Drawer bottom",
        };
    }
    match kind {
        Kind::Side => "Yan",
        Kind::Top => "Üst",
        Kind::Bottom => "Alt",
        Kind::Divider => "Dikme",
        Kind::Fixed => "Sabit raf",
        Kind::Shelf => "Raf",
        Kind::Back => "Arkalık",
        Kind::Plinth => "Baza",
        Kind::Door => "Kapak",
        Kind::DrawerFront => "Çekmece önü",
        Kind::DrawerSide => "Çekmece yanı",
        Kind::DrawerEnd => "Çekmece ön-arka kayıt",
        Kind::DrawerBottom => "Çekmece altı",
    }
}

/// The table of a cut list: the panels, how they lie on the boards, and the fittings, in
/// millimeters.
fn table(c: &Cuts, turkish: bool) -> String {
    let mm = |v: f64| (v * 10_000.0).round() / 10.0;
    let head = |en: &'static str, tr: &'static str| if turkish { tr } else { en };
    // The mark tells spreadsheets that the text is Unicode.
    let mut out = String::from("\u{feff}");
    out.push_str(head(
        "No;Part;Count;Length;Width;Thickness;Edge band\n",
        "No;Parça;Adet;Boy;En;Kalınlık;Kenar bandı\n",
    ));
    for (k, p) in c.pieces.iter().enumerate() {
        let _ = writeln!(
            out,
            "{};{};{};{};{};{};{}",
            k + 1,
            part_name(p.kind, turkish),
            p.count,
            mm(p.cut[0]),
            mm(p.cut[1]),
            mm(p.thick),
            mm(p.kind.band(p.cut[0], p.cut[1])),
        );
    }
    out.push('\n');
    out.push_str(head(
        "Board;Thickness;No;From the left;From below;Along;Across\n",
        "Plaka;Kalınlık;No;Soldan;Alttan;Boyuna;Enine\n",
    ));
    for (k, s) in c.sheets.iter().enumerate() {
        for l in &s.laid {
            let _ = writeln!(
                out,
                "{};{};{};{};{};{};{}",
                k + 1,
                mm(s.thick),
                l.piece + 1,
                mm(l.at[0]),
                mm(l.at[1]),
                mm(l.size[0]),
                mm(l.size[1]),
            );
        }
    }
    out.push('\n');
    let f = &c.fittings;
    for (en, tr, value) in [
        ("Hinges", "Menteşe", f64::from(f.hinges)),
        ("Handles", "Kulp", f64::from(f.handles)),
        (
            "Pairs of runners",
            "Çekmece rayı (çift)",
            f64::from(f.runners),
        ),
        ("Shelf pins", "Raf pimi", f64::from(f.pins)),
        ("Hanging rail (mm)", "Askı borusu (mm)", mm(f.rail)),
        ("Edge band (mm)", "Kenar bandı (mm)", mm(c.band)),
    ] {
        let _ = writeln!(out, "{};{value}", head(en, tr));
    }
    out
}

fn export(ctx: &Context<'_>, p: ExportCuts) -> Result<CutsExported> {
    let c = asked(
        ctx,
        &CutParams {
            objects: p.objects,
            length: p.length,
            width: p.width,
            saw: p.saw,
            grain: p.grain,
        },
    )?;
    let text = table(&c, turkish(ctx));
    crate::export_file::write(ctx, Path::new(&p.path), text.as_bytes())?;
    Ok(CutsExported {
        cabinets: c.cabinets,
        panels: c.pieces.iter().map(|p| p.count).sum(),
        boards: c.sheets.len(),
    })
}

struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Msg {
        message_id: "ab-cmd-cabinet-place-label",
    };
    let description = Msg {
        message_id: "ab-cmd-cabinet-place-description",
    };
    registry.register(CommandSpec::new(
        CABINET_PLACE,
        label.message_id,
        description.message_id,
        place,
    ))?;
    let label = Msg {
        message_id: "ab-cmd-cabinet-change-label",
    };
    let description = Msg {
        message_id: "ab-cmd-cabinet-change-description",
    };
    registry.register(CommandSpec::new(
        CABINET_CHANGE,
        label.message_id,
        description.message_id,
        change,
    ))?;
    let label = Msg {
        message_id: "ab-cmd-cabinet-cut-list-label",
    };
    let description = Msg {
        message_id: "ab-cmd-cabinet-cut-list-description",
    };
    registry.register(
        CommandSpec::new(
            CABINET_CUT_LIST,
            label.message_id,
            description.message_id,
            |ctx: &mut Context<'_>, p: CutParams| cut_list(ctx, &p),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    let label = Msg {
        message_id: "ab-cmd-cabinet-export-cuts-label",
    };
    let description = Msg {
        message_id: "ab-cmd-cabinet-export-cuts-description",
    };
    registry.register(
        CommandSpec::new(
            CABINET_EXPORT,
            label.message_id,
            description.message_id,
            |ctx: &mut Context<'_>, p: ExportCuts| export(ctx, p),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileWrite]),
    )
}
