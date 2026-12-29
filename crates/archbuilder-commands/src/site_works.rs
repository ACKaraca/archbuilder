//! The building site ([`archbuilder_model::site_works`]): `archbuilder.site.check_cranes` says what
//! the tower cranes reach and lift, and `archbuilder.site.programme` puts the set-up and the
//! clearance of the site in the construction programme.

use arc_base::{Error, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use archbuilder_model::programme::{self, MAX_DAYS};
use archbuilder_model::site_works::{self, Lifts};
use archbuilder_model::spatial;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::programme::{ProgrammeReport, keep};

/// Identifier of the check.
pub const CHECK: &str = "archbuilder.site.check_cranes";
/// Identifier of the command that puts the site in the programme.
pub const PROGRAMME: &str = "archbuilder.site.programme";

struct Message {
    message_id: &'static str,
}

/// Parameters of `archbuilder.site.check_cranes`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckCranes {
    /// The heaviest load of a crane in kilograms; 6000 when absent.
    #[serde(default)]
    pub most: Option<f64>,
    /// The load at the end of its jib in kilograms; 1500 when absent.
    #[serde(default)]
    pub far: Option<f64>,
}

/// A crane.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CraneRow {
    /// The component.
    pub crane: IdParam,
    /// Its mast.
    pub at: [f64; 2],
    /// How far it reaches, in meters.
    pub reach: f64,
    /// The meters its hook is too low for the buildings under it.
    pub too_low: f64,
    /// The cranes it can touch.
    pub meets: Vec<IdParam>,
}

/// A load no crane lifts.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LoadRow {
    /// The element.
    pub element: IdParam,
    /// Its middle.
    pub at: [f64; 2],
    /// Its mass in kilograms.
    pub mass: f64,
    /// The most a crane lifts there; zero out of reach.
    pub lifts: f64,
}

/// What `archbuilder.site.check_cranes` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CranesReport {
    /// The cranes.
    pub cranes: Vec<CraneRow>,
    /// The part of the buildings' plan within reach, 0 to 1.
    pub covered: f64,
    /// The loads: panels, and columns and beams that are not poured in place.
    pub loads: usize,
    /// The heaviest, in kilograms.
    pub heaviest: f64,
    /// The loads no crane lifts, at most 500.
    pub lacks: Vec<LoadRow>,
}

fn check(ctx: &Context<'_>, p: &CheckCranes) -> Result<CranesReport> {
    let usual = Lifts::default();
    let lifts = Lifts {
        most: p.most.unwrap_or(usual.most),
        far: p.far.unwrap_or(usual.far),
    };
    if ![lifts.most, lifts.far]
        .iter()
        .all(|v| (1.0..=1.0e6).contains(v))
    {
        return Err(Error::new(PARAMS_INVALID));
    }
    let found = site_works::check(ctx.snapshot(), &lifts);
    let id = |k: usize| found.cranes.get(k).map(|c| IdParam(c.id));
    Ok(CranesReport {
        cranes: (found.cranes.iter().enumerate())
            .map(|(k, c)| CraneRow {
                crane: IdParam(c.id),
                at: c.at,
                reach: c.reach,
                too_low: (found.low.iter()).find(|l| l.0 == k).map_or(0.0, |l| l.1),
                meets: (found.meet.iter())
                    .filter(|m| m.contains(&k))
                    .filter_map(|[a, b]| id(if *a == k { *b } else { *a }))
                    .collect(),
            })
            .collect(),
        covered: found.covered,
        loads: found.loads,
        heaviest: found.heaviest,
        lacks: (found.lacks.iter().take(500))
            .map(|l| LoadRow {
                element: IdParam(l.id),
                at: l.at,
                mass: l.mass,
                lifts: l.lifts,
            })
            .collect(),
    })
}

/// Parameters of `archbuilder.site.programme`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SiteProgramme {
    /// The first day, such as `2027-03-01`, for a project without a programme: one is drafted.
    #[serde(default)]
    pub start: Option<String>,
    /// What stands only while the building is built; the cranes, offices, stores and site fences
    /// when absent.
    #[serde(default)]
    pub elements: Option<Vec<IdParam>>,
    /// The working days the set-up takes; 5 when absent.
    #[serde(default)]
    pub set_up: Option<u32>,
    /// The working days the clearance takes; 3 when absent.
    #[serde(default)]
    pub clearance: Option<u32>,
}

fn put(ctx: &mut Context<'_>, p: SiteProgramme) -> Result<ProgrammeReport> {
    let snapshot = ctx.snapshot();
    let elements: Vec<_> = match p.elements {
        Some(given) => (given.iter().map(|e| e.0))
            .filter(|e| spatial::get(snapshot, *e).is_some())
            .collect(),
        None => site_works::temporary(snapshot),
    };
    if elements.is_empty() {
        return Err(Error::new(codes::NOTHING_SELECTED));
    }
    let days = [p.set_up.unwrap_or(5), p.clearance.unwrap_or(3)];
    if days.iter().any(|d| *d > MAX_DAYS) {
        return Err(Error::new(PARAMS_INVALID));
    }
    let turkish = crate::structure::language(ctx).starts_with("tr");
    let mut made = programme::of(snapshot);
    if made.tasks.is_empty() {
        let start = p.start.ok_or_else(|| Error::new(PARAMS_INVALID))?;
        made = programme::draft(snapshot, start.trim(), turkish);
    }
    made.set_site(&elements, days, turkish);
    keep(ctx, &made)
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let messages = [
        Message {
            message_id: "ab-cmd-site-check-cranes-label",
        },
        Message {
            message_id: "ab-cmd-site-check-cranes-description",
        },
        Message {
            message_id: "ab-cmd-site-programme-label",
        },
        Message {
            message_id: "ab-cmd-site-programme-description",
        },
    ];
    let m = |k: usize| messages[k].message_id;
    registry.register(
        CommandSpec::new(
            CHECK,
            m(0),
            m(1),
            |ctx: &mut Context<'_>, p: CheckCranes| check(ctx, &p),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    registry.register(CommandSpec::new(PROGRAMME, m(2), m(3), put))
}
