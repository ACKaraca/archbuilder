//! Door hardware ([`archbuilder_model::hardware`]): `archbuilder.hardware.save` and `.delete`
//! keep the sets of the project, `.assign` gives one to doors and windows, `.draft` starts the
//! project with sets for its doors, `.report` tells what is needed, and `.draw` and `.export`
//! put the list on a sheet and in a file.

use std::fmt::Write;
use std::path::Path;

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::{FieldPath, Value};
use archbuilder_model::hardware::{self, Item, Need, Set, kind_name};
use archbuilder_model::names::same;
use archbuilder_model::sheet_layout::BORDER;
use archbuilder_model::types::{DOOR, WINDOW};
use archbuilder_model::{defaults, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::programme::{NoParams, cell};
use crate::run::project;
use crate::set_drawings::sheet_of;
use crate::structure::{ensure_valid, language};

/// The identifier of the command that keeps a set.
pub const HARDWARE_SAVE: &str = "archbuilder.hardware.save";
/// The identifier of the command that deletes a set.
pub const HARDWARE_DELETE: &str = "archbuilder.hardware.delete";
/// The identifier of the command that gives a set to doors and windows.
pub const HARDWARE_ASSIGN: &str = "archbuilder.hardware.assign";
/// The identifier of the command that makes the first sets.
pub const HARDWARE_DRAFT: &str = "archbuilder.hardware.draft";
/// The identifier of the query of what is needed.
pub const HARDWARE_REPORT: &str = "archbuilder.hardware.report";
/// The identifier of the command that puts the list on a sheet.
pub const HARDWARE_DRAW: &str = "archbuilder.hardware.draw";
/// The identifier of the command that writes the list to a file.
pub const HARDWARE_EXPORT: &str = "archbuilder.hardware.export";

/// An item of a set.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ItemParam {
    /// `hinge`, `lock`, `cylinder`, `handle`, `pull`, `closer`, `panic_bar`, `bolt`, `threshold`,
    /// `seal`, `stop` or `other`.
    pub kind: String,
    /// How many of it one door takes.
    pub count: u32,
    /// The product, its size or its standard.
    #[serde(default)]
    pub product: String,
    /// The finish.
    #[serde(default)]
    pub finish: String,
}

impl From<ItemParam> for Item {
    fn from(p: ItemParam) -> Self {
        Self {
            kind: p.kind,
            count: p.count,
            product: p.product.trim().to_owned(),
            finish: p.finish.trim().to_owned(),
        }
    }
}

impl From<Item> for ItemParam {
    fn from(i: Item) -> Self {
        Self {
            kind: i.kind,
            count: i.count,
            product: i.product,
            finish: i.finish,
        }
    }
}

/// Parameters of `archbuilder.hardware.save`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveSet {
    /// The name.
    pub name: String,
    /// What a door gets.
    #[serde(default)]
    pub items: Vec<ItemParam>,
    /// The name of the set this one takes the place of, also on its doors; that of the same name
    /// when absent.
    #[serde(default)]
    pub replaces: Option<String>,
}

/// Parameters of `archbuilder.hardware.delete`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NamedSet {
    /// The name of the set.
    pub name: String,
}

/// Parameters of `archbuilder.hardware.assign`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AssignSet {
    /// The doors and windows; else the selection.
    #[serde(default)]
    pub objects: Vec<IdParam>,
    /// The name of the set; when absent they lose theirs.
    #[serde(default)]
    pub set: Option<String>,
}

/// Parameters of `archbuilder.hardware.export`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportHardware {
    /// The file (CSV).
    pub path: String,
}

/// What the commands of the sets return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Changed {
    /// The names of the sets of the project.
    pub sets: Vec<String>,
    /// How many doors and windows changed.
    pub doors: usize,
}

/// A set and where it is.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SetReport {
    /// Its name.
    pub name: String,
    /// Whether the project has a set of that name.
    pub known: bool,
    /// The doors and windows that have it.
    pub doors: Vec<IdParam>,
}

/// What is needed.
#[derive(Debug, Serialize, JsonSchema)]
pub struct HardwareReport {
    /// The sets.
    pub sets: Vec<SetReport>,
    /// The doors without a set.
    pub without: Vec<IdParam>,
    /// All items with their number.
    pub totals: Vec<ItemParam>,
}

/// What `archbuilder.hardware.draw` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct HardwareDrawn {
    /// The new sheet.
    pub sheet: IdParam,
}

fn keep(ctx: &mut Context<'_>, sets: &[Set], doors: usize) -> Result<Changed> {
    let text = hardware::sets_text(sets).ok_or_else(|| Error::new(codes::HARDWARE_UNSOUND))?;
    let id = project(ctx.snapshot())?;
    let value = (!sets.is_empty()).then_some(Value::String(text));
    ctx.txn()?.modify(id, FieldPath::new("hardware"), value)?;
    ensure_valid(ctx)?;
    Ok(Changed {
        sets: sets.iter().map(|s| s.name.clone()).collect(),
        doors,
    })
}

/// Gives every door and window whose set is `from` the set `to`.
fn renamed(ctx: &mut Context<'_>, from: &str, to: Option<&str>) -> Result<usize> {
    let snapshot = ctx.snapshot().clone();
    let on: Vec<ObjectId> = [DOOR, WINDOW]
        .into_iter()
        .flat_map(|key| spatial::objects(&snapshot, key))
        .filter(|o| hardware::of(o).is_some_and(|n| same(n, from)))
        .map(|o| o.id)
        .collect();
    give(ctx, &on, to)
}

fn give(ctx: &mut Context<'_>, on: &[ObjectId], set: Option<&str>) -> Result<usize> {
    for id in on {
        ctx.checkpoint()?;
        let value = set.map(|s| Value::String(s.to_owned()));
        ctx.txn()?.modify(*id, FieldPath::new("hardware"), value)?;
    }
    Ok(on.len())
}

fn save(ctx: &mut Context<'_>, p: SaveSet) -> Result<Changed> {
    let set = Set {
        name: p.name.trim().to_owned(),
        items: p.items.into_iter().map(Item::from).collect(),
    };
    let mut sets = hardware::sets(ctx.snapshot());
    let before = p.replaces.unwrap_or_else(|| set.name.clone());
    let mut doors = 0;
    match sets.iter_mut().find(|s| same(&s.name, &before)) {
        Some(old) => {
            if old.name != set.name {
                doors = renamed(ctx, &before, Some(&set.name))?;
            }
            *old = set;
        }
        None => sets.push(set),
    }
    keep(ctx, &sets, doors)
}

fn delete(ctx: &mut Context<'_>, p: NamedSet) -> Result<Changed> {
    let mut sets = hardware::sets(ctx.snapshot());
    let before = sets.len();
    sets.retain(|s| !same(&s.name, &p.name));
    if sets.len() == before {
        return Err(Error::new(codes::HARDWARE_UNKNOWN));
    }
    let doors = renamed(ctx, &p.name, None)?;
    keep(ctx, &sets, doors)
}

fn assign(ctx: &mut Context<'_>, p: AssignSet) -> Result<Changed> {
    let sets = hardware::sets(ctx.snapshot());
    let name = match &p.set {
        Some(name) => Some(
            sets.iter()
                .find(|s| same(&s.name, name))
                .ok_or_else(|| Error::new(codes::HARDWARE_UNKNOWN))?
                .name
                .clone(),
        ),
        None => None,
    };
    let fits = |id: &ObjectId| {
        spatial::type_of(ctx.snapshot(), *id).is_some_and(|k| k == DOOR || k == WINDOW)
    };
    let on: Vec<ObjectId> = if p.objects.is_empty() {
        ctx.selection().iter().copied().filter(fits).collect()
    } else {
        let given: Vec<ObjectId> = p.objects.iter().map(|o| o.0).collect();
        if !given.iter().all(fits) {
            return Err(Error::new(codes::KIND_MISMATCH));
        }
        given
    };
    if on.is_empty() {
        return Err(Error::new(codes::HARDWARE_NO_DOOR));
    }
    let doors = give(ctx, &on, name.as_deref())?;
    ensure_valid(ctx)?;
    Ok(Changed {
        sets: sets.into_iter().map(|s| s.name).collect(),
        doors,
    })
}

fn draft(ctx: &mut Context<'_>, _: NoParams) -> Result<Changed> {
    let snapshot = ctx.snapshot().clone();
    let without = hardware::report(&snapshot).without;
    if without.is_empty() {
        return Err(Error::new(codes::HARDWARE_NO_DOOR));
    }
    let tongue = language(ctx);
    let mut sets = hardware::sets(&snapshot);
    for need in [Need::Inside, Need::Entrance, Need::Fire] {
        let on: Vec<ObjectId> = without
            .iter()
            .filter_map(|(id, _)| spatial::get(&snapshot, *id))
            .filter(|o| hardware::need(&snapshot, o) == need)
            .map(|o| o.id)
            .collect();
        if on.is_empty() {
            continue;
        }
        let set = hardware::starter(need, &tongue);
        give(ctx, &on, Some(&set.name))?;
        if !sets.iter().any(|s| same(&s.name, &set.name)) {
            sets.push(set);
        }
    }
    keep(ctx, &sets, without.len())
}

fn report(ctx: &mut Context<'_>, _: NoParams) -> Result<HardwareReport> {
    ctx.checkpoint()?;
    let found = hardware::report(ctx.snapshot());
    let ids = |on: &[(ObjectId, String)]| on.iter().map(|d| IdParam(d.0)).collect();
    Ok(HardwareReport {
        sets: found
            .groups
            .iter()
            .map(|g| SetReport {
                name: g.set.name.clone(),
                known: g.known,
                doors: ids(&g.on),
            })
            .collect(),
        without: ids(&found.without),
        totals: found.totals.into_iter().map(ItemParam::from).collect(),
    })
}

fn draw(ctx: &mut Context<'_>, _: NoParams) -> Result<HardwareDrawn> {
    if hardware::report(ctx.snapshot()).totals.is_empty() {
        return Err(Error::new(codes::HARDWARE_NO_DOOR));
    }
    let tongue = language(ctx);
    let sheet = sheet_of(ctx, &tongue, defaults::hardware(&tongue), "A3")?;
    let item = crate::sheet::PlaceItem {
        sheet: IdParam(sheet),
        kind: "hardware".to_owned(),
        schedule: None,
        road: None,
        system: None,
        viewport: None,
        x: Some(BORDER + 5.0),
        y: Some(f64::from(u16::MAX)),
        size: None,
    };
    crate::sheet::place_item(ctx, item)?;
    ensure_valid(ctx)?;
    Ok(HardwareDrawn {
        sheet: IdParam(sheet),
    })
}

fn export(ctx: &mut Context<'_>, p: ExportHardware) -> Result<HardwareReport> {
    let found = hardware::report(ctx.snapshot());
    if found.totals.is_empty() {
        return Err(Error::new(codes::HARDWARE_NO_DOOR));
    }
    let tongue = language(ctx);
    let turkish = tongue.starts_with("tr");
    let t = |en: &'static str, own: &'static str| if turkish { own } else { en };
    // The mark tells spreadsheets that the text is Unicode.
    let mut out = String::from("\u{feff}");
    out.push_str(t(
        "Door;Set;Item;Product;Finish;Count\n",
        "Kapı;Takım;Parça;Ürün;Yüzey;Adet\n",
    ));
    let mut line = |door: &str, set: &str, item: &Item| {
        let _ = writeln!(
            out,
            "{};{};{};{};{};{}",
            cell(door),
            cell(set),
            cell(kind_name(&item.kind, &tongue)),
            cell(&item.product),
            cell(&item.finish),
            item.count
        );
    };
    for group in &found.groups {
        for (_, mark) in &group.on {
            for item in &group.set.items {
                line(mark, &group.set.name, item);
            }
        }
    }
    for item in &found.totals {
        line(t("Total", "Toplam"), "", item);
    }
    crate::export_file::write(ctx, Path::new(&p.path), out.as_bytes())?;
    report(ctx, NoParams {})
}

struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
#[allow(clippy::too_many_lines, reason = "one registration after the other")]
pub fn register(registry: &mut Registry) -> Result<()> {
    let edit = [Permission::Read, Permission::Edit];
    let words = [
        Msg {
            message_id: "ab-cmd-hardware-save-label",
        },
        Msg {
            message_id: "ab-cmd-hardware-save-description",
        },
        Msg {
            message_id: "ab-cmd-hardware-delete-label",
        },
        Msg {
            message_id: "ab-cmd-hardware-delete-description",
        },
        Msg {
            message_id: "ab-cmd-hardware-assign-label",
        },
        Msg {
            message_id: "ab-cmd-hardware-assign-description",
        },
        Msg {
            message_id: "ab-cmd-hardware-draft-label",
        },
        Msg {
            message_id: "ab-cmd-hardware-draft-description",
        },
        Msg {
            message_id: "ab-cmd-hardware-report-label",
        },
        Msg {
            message_id: "ab-cmd-hardware-report-description",
        },
        Msg {
            message_id: "ab-cmd-hardware-draw-label",
        },
        Msg {
            message_id: "ab-cmd-hardware-draw-description",
        },
        Msg {
            message_id: "ab-cmd-hardware-export-label",
        },
        Msg {
            message_id: "ab-cmd-hardware-export-description",
        },
    ]
    .map(|m| m.message_id);
    registry.register(
        CommandSpec::new(HARDWARE_SAVE, words[0], words[1], save).with_permissions(edit),
    )?;
    registry.register(
        CommandSpec::new(HARDWARE_DELETE, words[2], words[3], delete).with_permissions(edit),
    )?;
    registry.register(
        CommandSpec::new(HARDWARE_ASSIGN, words[4], words[5], assign).with_permissions(edit),
    )?;
    registry.register(
        CommandSpec::new(HARDWARE_DRAFT, words[6], words[7], draft).with_permissions(edit),
    )?;
    registry.register(
        CommandSpec::new(HARDWARE_REPORT, words[8], words[9], report)
            .with_undo(UndoBehavior::NotUndoable)
            .with_permissions([Permission::Read]),
    )?;
    registry.register(
        CommandSpec::new(HARDWARE_DRAW, words[10], words[11], draw).with_permissions(edit),
    )?;
    registry.register(
        CommandSpec::new(HARDWARE_EXPORT, words[12], words[13], export)
            .with_undo(UndoBehavior::NotUndoable)
            .with_permissions([Permission::Read, Permission::FileWrite]),
    )
}
