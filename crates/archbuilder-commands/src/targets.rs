//! What the project is held against ([`archbuilder_model::targets`]).
//!
//! - `archbuilder.project.set_targets`: the plot, the limits of coverage, floor area and storeys,
//!   what counts, and the room program.
//! - `archbuilder.model.ratios`: the development ratios and the areas by storey and department.
//! - `archbuilder.model.program`: what the model has of every line of the room program.

use std::collections::BTreeMap;

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::{FieldPath, Value};
use archbuilder_model::code_needs::{self, Usage};
use archbuilder_model::land_shares::{self, Entry};
use archbuilder_model::targets::{self, Line, Targets};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::run::project;
use crate::structure::ensure_valid;

/// The identifier of the command that sets the targets.
pub const SET_TARGETS: &str = "archbuilder.project.set_targets";
/// The identifier of the report of the development ratios.
pub const RATIOS: &str = "archbuilder.model.ratios";
/// The identifier of the report of the room program.
pub const PROGRAM: &str = "archbuilder.model.program";
/// The identifier of the report of the shares of the plot.
pub const LAND_SHARES: &str = "archbuilder.model.land_shares";

/// The identifier of the report of the parking and the shelter the building needs.
pub const CODE_NEEDS: &str = "archbuilder.model.code_needs";

/// One line of the room program.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProgramLine {
    /// The name of the rooms; a room with a number behind the name counts too.
    pub room: String,
    /// The department they are in.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub department: String,
    /// How many are wanted.
    #[serde(default)]
    pub count: u32,
    /// The least area of each, in square meters.
    #[serde(default)]
    pub area: f64,
    /// The name of the rooms each must be beside.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub beside: String,
}

/// Parameters of `archbuilder.project.set_targets`; only what is given changes, and zero takes a
/// limit away.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetTargets {
    /// The area of the plot in square meters; zero takes the closed property lines.
    #[serde(default)]
    pub plot: Option<f64>,
    /// The largest share of the plot to stand on, 0 to 1.
    #[serde(default)]
    pub coverage: Option<f64>,
    /// The largest counted floor area over the plot.
    #[serde(default)]
    pub ratio: Option<f64>,
    /// The most storeys above the ground.
    #[serde(default)]
    pub storeys: Option<u32>,
    /// The name of the area scheme whose areas count; empty for the storeys themselves.
    #[serde(default)]
    pub scheme: Option<String>,
    /// The part of an area that counts by its use, in place of the factors before.
    #[serde(default)]
    pub factors: Option<BTreeMap<String, f64>>,
    /// Whether the storeys below the ground count as well.
    #[serde(default)]
    pub below: Option<bool>,
    /// The room program, in place of the one before.
    #[serde(default)]
    pub program: Option<Vec<ProgramLine>>,
    /// The town and the quarter of the plot in the land register.
    #[serde(default)]
    pub town: Option<String>,
    /// Its map sheet.
    #[serde(default)]
    pub map: Option<String>,
    /// Its block.
    #[serde(default)]
    pub block: Option<String>,
    /// Its parcel.
    #[serde(default)]
    pub parcel: Option<String>,
    /// The whole the shares of the plot are out of; zero for 1000.
    #[serde(default)]
    pub land_whole: Option<u32>,
    /// What is written down for the separately owned units, in place of what was before.
    #[serde(default)]
    pub land_units: Option<Vec<LandUnit>>,
}

/// A separately owned unit: the rooms of one department.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LandUnit {
    /// The department its rooms are in.
    pub department: String,
    /// Its number; its place in the list when empty.
    #[serde(default)]
    pub number: String,
    /// What it is, such as a dwelling or a shop.
    #[serde(default)]
    pub kind: String,
    /// What a square meter of it is worth beside the others, 0.01 to 100; 1 when absent.
    #[serde(default)]
    pub factor: Option<f64>,
    /// What belongs to it elsewhere, such as a cellar.
    #[serde(default)]
    pub extras: String,
    /// Whether it belongs to all owners together and has no share.
    #[serde(default)]
    pub common: bool,
    /// What it is used for, for the parking and the shelter it asks for: `dwelling`, `shop`,
    /// `market`, `office`, `restaurant`, `hall`, `school`, `dormitory`, `hospital`, `health`,
    /// `worship`, `public`, `industry`, or `auto`, which tells it from its name.
    #[serde(default)]
    #[schemars(with = "String")]
    pub usage: Usage,
}

/// What `archbuilder.project.set_targets` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct TargetsSet {
    /// Whether anything changed.
    pub changed: bool,
}

fn set(ctx: &mut Context<'_>, p: SetTargets) -> Result<TargetsSet> {
    let before = Targets::of(ctx.snapshot());
    let mut new = before.clone();
    new.plot = p.plot.unwrap_or(new.plot);
    new.coverage = p.coverage.unwrap_or(new.coverage);
    new.ratio = p.ratio.unwrap_or(new.ratio);
    new.storeys = p.storeys.unwrap_or(new.storeys);
    new.below = p.below.unwrap_or(new.below);
    if let Some(scheme) = p.scheme {
        scheme.trim().clone_into(&mut new.scheme);
    }
    if let Some(factors) = p.factors {
        new.factors = factors
            .into_iter()
            .map(|(k, v)| (k.trim().to_owned(), v))
            .collect();
    }
    if let Some(program) = p.program {
        new.program = program
            .into_iter()
            .map(|l| Line {
                room: l.room.trim().to_owned(),
                department: l.department.trim().to_owned(),
                count: l.count,
                area: l.area,
                beside: l.beside.trim().to_owned(),
            })
            .collect();
    }
    for (field, given) in [
        (&mut new.entry.town, p.town),
        (&mut new.entry.map, p.map),
        (&mut new.entry.block, p.block),
        (&mut new.entry.parcel, p.parcel),
    ] {
        if let Some(given) = given {
            given.trim().clone_into(field);
        }
    }
    new.land.whole = p.land_whole.unwrap_or(new.land.whole);
    if let Some(units) = p.land_units {
        let of = |u: LandUnit| Entry {
            department: u.department.trim().to_owned(),
            number: u.number.trim().to_owned(),
            kind: u.kind.trim().to_owned(),
            factor: u.factor.unwrap_or(1.0),
            extras: u.extras.trim().to_owned(),
            common: u.common,
            usage: u.usage,
        };
        new.land.units = units.into_iter().map(of).collect();
    }
    let text = new
        .to_text()
        .filter(|t| new.valid() && t.len() as u64 <= targets::MAX_BYTES)
        .ok_or_else(|| Error::new(arc_command::error::codes::PARAMS_INVALID))?;
    let changed = new != before;
    if changed {
        let id = project(ctx.snapshot())?;
        let value = (new != Targets::default()).then_some(Value::String(text));
        ctx.txn()?.modify(id, FieldPath::new("targets"), value)?;
        ensure_valid(ctx)?;
    }
    Ok(TargetsSet { changed })
}

/// The reports take no parameters.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReportParams {}

/// One storey, in square meters.
#[derive(Debug, Serialize, JsonSchema)]
pub struct StoreyRow {
    /// The storey.
    pub storey: IdParam,
    /// Its name.
    pub name: String,
    /// Whether it is below the ground.
    pub below: bool,
    /// The area at the outer faces of the walls.
    pub built: f64,
    /// The part of it that counts.
    pub counted: f64,
    /// The rooms.
    pub net: f64,
}

/// The rooms of one department, in square meters.
#[derive(Debug, Serialize, JsonSchema)]
pub struct UnitRow {
    /// The department; empty for the rooms without one.
    pub name: String,
    /// The number of rooms.
    pub rooms: usize,
    /// Their area.
    pub net: f64,
    /// Their area to the center lines of the walls.
    pub gross: f64,
}

/// What `archbuilder.model.ratios` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RatioReport {
    /// The plot in square meters; zero when none is known.
    pub plot: f64,
    /// What the buildings stand on.
    pub footprint: f64,
    /// The counted floor area.
    pub counted: f64,
    /// The footprint over the plot.
    pub coverage: Option<f64>,
    /// The counted area over the plot.
    pub ratio: Option<f64>,
    /// The most storeys above the ground.
    pub storeys_above: usize,
    /// The parking stalls drawn on the site.
    pub stalls: usize,
    /// Which limits are passed: `coverage`, `ratio`, `storeys`.
    pub passed: Vec<&'static str>,
    /// The storeys.
    pub storeys: Vec<StoreyRow>,
    /// The departments.
    pub units: Vec<UnitRow>,
}

fn ratios(ctx: &Context<'_>) -> RatioReport {
    let snapshot = ctx.snapshot();
    let targets = Targets::of(snapshot);
    let found = targets::ratios(snapshot, &targets);
    RatioReport {
        plot: found.plot,
        footprint: found.footprint,
        counted: found.counted(),
        coverage: found.coverage(),
        ratio: found.ratio(),
        storeys_above: found.high,
        stalls: found.stalls,
        passed: found.passed(&targets),
        storeys: found
            .storeys
            .into_iter()
            .map(|s| StoreyRow {
                storey: IdParam(s.storey),
                name: s.name,
                below: s.below,
                built: s.built,
                counted: s.counted,
                net: s.net,
            })
            .collect(),
        units: targets::units(snapshot)
            .into_iter()
            .map(|u| UnitRow {
                name: u.name,
                rooms: u.rooms.len(),
                net: u.net,
                gross: u.gross,
            })
            .collect(),
    }
}

/// A unit with its share of the plot; areas in square meters.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ShareRow {
    /// Its number.
    pub number: String,
    /// The department its rooms are in.
    pub department: String,
    /// What it is.
    pub kind: String,
    /// Its storeys.
    pub storeys: String,
    /// Its area inside its walls.
    pub net: f64,
    /// Its area to the center lines of its walls.
    pub gross: f64,
    /// What a square meter of it is worth beside the others.
    pub factor: f64,
    /// What belongs to it elsewhere.
    pub extras: String,
    /// Whether it belongs to all owners together.
    pub common: bool,
    /// Its share out of the whole.
    pub share: u32,
}

/// What `archbuilder.model.land_shares` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ShareReport {
    /// The whole the shares are out of.
    pub whole: u32,
    /// The units.
    pub units: Vec<ShareRow>,
}

fn shares(ctx: &Context<'_>) -> ShareReport {
    let snapshot = ctx.snapshot();
    let (units, whole) = land_shares::shares(snapshot, &Targets::of(snapshot).land);
    let row = |s: land_shares::Share| ShareRow {
        number: s.entry.number,
        department: s.entry.department,
        kind: s.entry.kind,
        storeys: s.storeys,
        net: s.net,
        gross: s.gross,
        factor: s.entry.factor,
        extras: s.entry.extras,
        common: s.entry.common,
        share: s.part,
    };
    ShareReport {
        whole,
        units: units.into_iter().map(row).collect(),
    }
}

/// The units of one use.
#[derive(Debug, Serialize, JsonSchema)]
pub struct UsageRow {
    /// The use.
    #[schemars(with = "String")]
    pub usage: Usage,
    /// How many units.
    pub units: usize,
    /// Their gross area in square meters.
    pub gross: f64,
    /// The stalls they need.
    pub stalls: usize,
    /// The people the shelter counts for them.
    pub people: usize,
}

/// The shelter a building needs.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ShelterRow {
    /// The people it is for.
    pub people: usize,
    /// Its net area without toilets and kitchen, in square meters.
    pub area: f64,
    /// Its toilets, half of them for women.
    pub toilets: usize,
    /// Whether it needs a kitchen niche and a second way out.
    pub large: bool,
    /// The outside air of its ventilation, in cubic meters an hour.
    pub air: f64,
}

/// What `archbuilder.model.code_needs` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct NeedsReport {
    /// The units by use.
    pub rows: Vec<UsageRow>,
    /// The stalls needed.
    pub stalls: usize,
    /// The stalls of the model.
    pub has_stalls: usize,
    /// How many of the stalls need a charging point.
    pub charging: usize,
    /// The floor area for the stalls with the room to turn, in square meters.
    pub parking_area: f64,
    /// The shelter; absent when none is needed.
    pub shelter: Option<ShelterRow>,
    /// The net area of the rooms called a shelter, in square meters.
    pub has_shelter: f64,
    /// The lowest clear height of these rooms when it is too low, in meters.
    pub low: Option<f64>,
}

fn needs(ctx: &Context<'_>) -> NeedsReport {
    let n = code_needs::needs(ctx.snapshot());
    NeedsReport {
        rows: (n.rows.into_iter())
            .map(|r| UsageRow {
                usage: r.usage,
                units: r.units,
                gross: r.gross,
                stalls: r.stalls,
                people: r.people,
            })
            .collect(),
        stalls: n.stalls,
        has_stalls: n.has_stalls,
        charging: n.charging,
        parking_area: n.parking_area,
        shelter: n.shelter.map(|s| ShelterRow {
            people: s.people,
            area: s.area,
            toilets: s.toilets,
            large: s.large,
            air: s.air,
        }),
        has_shelter: n.has_shelter,
        low: n.low,
    }
}

/// A line of the program with what the model has of it.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ProgramRow {
    /// What is wanted.
    pub wanted: ProgramLine,
    /// Whether the model has it.
    pub met: bool,
    /// The rooms of the name.
    pub rooms: Vec<IdParam>,
    /// Their area in square meters.
    pub area: f64,
    /// The people in them.
    pub people: i64,
    /// The rooms smaller than wanted.
    pub small: Vec<IdParam>,
    /// The rooms not beside the one they should be.
    pub apart: Vec<IdParam>,
}

/// What `archbuilder.model.program` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ProgramReport {
    /// The lines of the program.
    pub lines: Vec<ProgramRow>,
}

fn program(ctx: &Context<'_>) -> ProgramReport {
    let targets = Targets::of(ctx.snapshot());
    let ids = |list: Vec<_>| list.into_iter().map(IdParam).collect();
    let lines = targets::program(ctx.snapshot(), &targets)
        .into_iter()
        .zip(&targets.program)
        .map(|(found, line)| ProgramRow {
            met: found.meets(line),
            wanted: ProgramLine {
                room: line.room.clone(),
                department: line.department.clone(),
                count: line.count,
                area: line.area,
                beside: line.beside.clone(),
            },
            area: found.area,
            people: found.people,
            rooms: ids(found.rooms),
            small: ids(found.small),
            apart: ids(found.apart),
        })
        .collect();
    ProgramReport { lines }
}

/// A message identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        SET_TARGETS,
        Msg {
            message_id: "ab-cmd-project-set-targets-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-project-set-targets-description",
        }
        .message_id,
        set,
    ))?;
    registry.register(
        CommandSpec::new(
            RATIOS,
            Msg {
                message_id: "ab-cmd-model-ratios-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-model-ratios-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, _: ReportParams| Ok(ratios(ctx)),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    registry.register(
        CommandSpec::new(
            PROGRAM,
            Msg {
                message_id: "ab-cmd-model-program-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-model-program-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, _: ReportParams| Ok(program(ctx)),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    registry.register(
        CommandSpec::new(
            LAND_SHARES,
            Msg {
                message_id: "ab-cmd-model-land-shares-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-model-land-shares-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, _: ReportParams| Ok(shares(ctx)),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    registry.register(
        CommandSpec::new(
            CODE_NEEDS,
            Msg {
                message_id: "ab-cmd-model-code-needs-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-model-code-needs-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, _: ReportParams| Ok(needs(ctx)),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
