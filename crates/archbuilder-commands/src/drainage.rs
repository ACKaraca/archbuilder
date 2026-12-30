//! Rain and waste water ([`archbuilder_model::drainage`]): `archbuilder.drainage.set` keeps what
//! the calculation goes by, `archbuilder.drainage.report` tells what the gutters, slabs, drains
//! and stacks carry and what is wrong with them, and `archbuilder.drainage.downpipes` gives the
//! gutters without downpipes theirs.

use arc_base::{Error, ObjectId, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{
    CommandSpec, Context, IdParam, Permission, QuantityParam, Registry, UndoBehavior,
};
use arc_doc::{FieldPath, Snapshot, Value};
use archbuilder_model::drainage::{self, Catchment, Rules};
use archbuilder_model::expr::{Evaluated, Stored};
use archbuilder_model::run::{Class, Domain, Run, Shape, System};
use archbuilder_model::site_drain::{self, Wanted};
use archbuilder_model::types::{RUN, SYSTEM};
use archbuilder_model::{defaults, drain_section, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::family_project::{LoadLibrary, load_library};
use crate::run::{free_name, project};
use crate::structure::{create, ensure_valid, language};

/// The identifier of the command that keeps the rules.
pub const DRAINAGE_SET: &str = "archbuilder.drainage.set";
/// The identifier of the query of the calculation.
pub const DRAINAGE_REPORT: &str = "archbuilder.drainage.report";
/// The identifier of the command that makes downpipes.
pub const DRAINAGE_DOWNPIPES: &str = "archbuilder.drainage.downpipes";

/// The identifier of the command that leads the stacks and downpipes to the sewer.
pub const DRAINAGE_SITE: &str = "archbuilder.drainage.site";

/// Parameters of `archbuilder.drainage.set`; what is absent stays.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SetDrainage {
    /// The rain, in litres per second and hectare; 300 at first.
    pub intensity: Option<f64>,
    /// How often sanitary fixtures are used at once: 0.5 in homes (at first), 0.7 in hotels and
    /// schools, 1.0 in public buildings.
    pub usage: Option<f64>,
    /// The least fall of a drain, in percent; 1 at first.
    pub fall: Option<f64>,
    /// The rain of a year in millimeters, for the size of a cistern.
    pub yearly: Option<f64>,
    /// The diameter of new downpipes; 100 mm at first.
    pub pipe: Option<QuantityParam>,
}

/// The rules as they are now.
#[derive(Debug, Serialize, JsonSchema)]
pub struct DrainageRules {
    /// The rain, in litres per second and hectare.
    pub intensity: f64,
    /// How often sanitary fixtures are used at once.
    pub usage: f64,
    /// The least fall of a drain, in percent.
    pub fall: f64,
    /// The rain of a year, in millimeters.
    pub yearly: f64,
    /// The diameter of new downpipes, in meters.
    pub pipe: f64,
}

impl From<Rules> for DrainageRules {
    fn from(r: Rules) -> Self {
        Self {
            intensity: r.intensity,
            usage: r.usage,
            fall: r.fall * 100.0,
            yearly: r.yearly,
            pipe: r.pipe,
        }
    }
}

/// No parameters.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct NoParams {}

/// The rain of a gutter, a slab, or eaves without a gutter.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RainReport {
    /// The gutter, the slab or the roof.
    pub element: IdParam,
    /// Its name.
    pub name: String,
    /// `gutter`, `slab` or `eaves` (without a gutter).
    pub kind: &'static str,
    /// The area that catches rain, in square meters.
    pub area: f64,
    /// Its flow, in litres per second.
    pub flow: f64,
    /// The most that runs to one outlet from one side, in litres per second.
    pub to_outlet: f64,
    /// What the gutter carries to an outlet, in litres per second; 0 for the others.
    pub capacity: f64,
    /// The rain pipes that take it.
    pub pipes: Vec<IdParam>,
    /// How many new downpipes it would need in all; absent when no number is enough.
    pub needed: Option<usize>,
    /// Whether it is drained well enough now.
    pub enough: bool,
}

/// A drain or stack.
#[derive(Debug, Serialize, JsonSchema)]
pub struct DrainReport {
    /// The pipe.
    pub run: IdParam,
    /// Its name.
    pub name: String,
    /// Whether it carries rain.
    pub rain: bool,
    /// The drainage units before it.
    pub units: f64,
    /// The flow, in litres per second.
    pub flow: f64,
    /// Its diameter, in meters.
    pub diameter: f64,
    /// What it carries, in litres per second.
    pub capacity: f64,
    /// Its fall toward the outlet, in percent; absent for an upright pipe.
    pub fall: Option<f64>,
    /// What is wrong: `small`, `flat`, `rising` or `no_vent`.
    pub findings: Vec<&'static str>,
}

/// A part whose water goes too far to a stack without a vent.
#[derive(Debug, Serialize, JsonSchema)]
pub struct UnventedReport {
    /// The part.
    pub element: IdParam,
    /// Its name.
    pub name: String,
    /// The length of its branch, in meters.
    pub length: f64,
}

/// What `archbuilder.drainage.report` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct DrainageReport {
    /// What the calculation goes by.
    pub rules: DrainageRules,
    /// The gutters, slabs and eaves.
    pub rain: Vec<RainReport>,
    /// The size of a cistern in cubic meters, when the rain of a year is known.
    pub cistern: Option<f64>,
    /// The drains and stacks.
    pub drains: Vec<DrainReport>,
    /// The branches that are too long without a vent.
    pub unvented: Vec<UnventedReport>,
}

/// What `archbuilder.drainage.downpipes` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct DownpipesResult {
    /// The new pipes.
    pub runs: Vec<IdParam>,
}

fn set(ctx: &mut Context<'_>, p: SetDrainage) -> Result<DrainageRules> {
    let mut rules = drainage::of(ctx.snapshot());
    if let Some(pipe) = &p.pipe {
        rules.pipe = crate::length(ctx, pipe)?.value();
    }
    rules.intensity = p.intensity.unwrap_or(rules.intensity);
    rules.usage = p.usage.unwrap_or(rules.usage);
    rules.fall = p.fall.map_or(rules.fall, |f| f / 100.0);
    rules.yearly = p.yearly.unwrap_or(rules.yearly);
    if !rules.valid() {
        return Err(Error::new(PARAMS_INVALID));
    }
    let text = serde_json::to_string(&rules).map_err(|_| Error::new(PARAMS_INVALID))?;
    let id = project(ctx.snapshot())?;
    ctx.txn()?
        .modify(id, FieldPath::new("drainage"), Some(Value::String(text)))?;
    ensure_valid(ctx)?;
    Ok(rules.into())
}

fn report(snapshot: &Snapshot) -> DrainageReport {
    let rules = drainage::of(snapshot);
    let (rain, _) = drainage::rain(snapshot);
    let (drains, far) = drainage::drains(snapshot);
    DrainageReport {
        rules: rules.into(),
        cistern: drainage::cistern(&rules, &rain),
        rain: rain
            .into_iter()
            .map(|r| RainReport {
                element: IdParam(r.element),
                name: r.name,
                kind: match r.kind {
                    Catchment::Gutter => "gutter",
                    Catchment::Slab => "slab",
                    Catchment::Eaves => "eaves",
                },
                area: r.area,
                flow: r.flow,
                to_outlet: r.reach,
                capacity: r.capacity,
                pipes: r.pipes.into_iter().map(IdParam).collect(),
                needed: r.needed,
                enough: r.enough,
            })
            .collect(),
        drains: drains
            .into_iter()
            .map(|d| DrainReport {
                run: IdParam(d.run),
                name: d.name,
                rain: d.rain,
                units: d.units,
                flow: d.flow,
                diameter: d.diameter,
                capacity: d.capacity,
                fall: d.fall.map(|f| f * 100.0),
                findings: d.findings.iter().map(|f| f.name()).collect(),
            })
            .collect(),
        unvented: far
            .into_iter()
            .map(|(id, name, length)| UnventedReport {
                element: IdParam(id),
                name,
                length,
            })
            .collect(),
    }
}

/// The storey that owns pipes down to the ground: the highest at or below it, else the lowest.
fn ground_storey(snapshot: &Snapshot) -> Option<(ObjectId, f64)> {
    let all: Vec<(ObjectId, f64)> = spatial::objects(snapshot, archbuilder_model::types::STOREY)
        .iter()
        .map(|s| (s.id, spatial::storey_elevation(snapshot, s)))
        .collect();
    let below = all.iter().filter(|(_, z)| *z <= 0.01);
    below
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .or_else(|| all.iter().min_by(|a, b| a.1.total_cmp(&b.1)))
        .copied()
}

/// The first system of `class`, made when the project has none.
fn system_of(ctx: &mut Context<'_>, class: Class, tongue: &str) -> Result<ObjectId> {
    let there = spatial::objects(ctx.snapshot(), SYSTEM)
        .iter()
        .find(|o| System::of(o).is_some_and(|s| s.class == class))
        .map(|o| o.id);
    if let Some(id) = there {
        return Ok(id);
    }
    let owner = project(ctx.snapshot())?;
    let snapshot = ctx.txn()?.snapshot().clone();
    let name = free_name(&snapshot, SYSTEM, None, |n| {
        defaults::system(tongue, class, n)
    });
    let values = vec![Some(Value::String(name)), Some(Value::Enum(class.code()))];
    create(ctx, SYSTEM, Some(owner), values)
}

/// A pipe of `system` on `storey`; the levels of its path are above the storey.
fn pipe_of(
    ctx: &mut Context<'_>,
    (storey, system): (ObjectId, ObjectId),
    path: Vec<[f64; 3]>,
    diameter: f64,
    tongue: &str,
) -> Result<ObjectId> {
    let run = Run {
        domain: Domain::Pipe,
        shape: Shape::Round,
        path,
        width: diameter,
        height: diameter,
        diameter,
        insulation: 0.0,
        lining: 0.0,
        system: Some(system),
        run_type: None,
        hanger_spacing: 0.0,
        hanger_group: None,
    };
    let snapshot = ctx.txn()?.snapshot().clone();
    let name = free_name(&snapshot, RUN, Some(storey), |n| {
        defaults::run(tongue, Domain::Pipe, n)
    });
    create(ctx, RUN, Some(storey), run.values(&name))
}

/// Parameters of `archbuilder.drainage.site`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SiteDrain {
    /// Where the waste pipe meets the sewer, in plan, in meters; the rain pipe ends 0.8 m beside it.
    pub to: [f64; 2],
    /// Whether waste water is led away.
    #[serde(default = "yes")]
    pub soil: bool,
    /// Whether rain is led away.
    #[serde(default = "yes")]
    pub rain: bool,
    /// The distance of the waste pipe from the building; 1.5 m when absent.
    #[serde(default)]
    pub offset: Option<QuantityParam>,
    /// The least cover over the pipes; 0.8 m when absent.
    #[serde(default)]
    pub cover: Option<QuantityParam>,
    /// A storey of the building; else every building.
    #[serde(default)]
    pub storey: Option<IdParam>,
}

const fn yes() -> bool {
    true
}

/// What `archbuilder.drainage.site` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SiteDrainResult {
    /// The new pipes.
    pub runs: Vec<IdParam>,
    /// The new manholes.
    pub manholes: Vec<IdParam>,
    /// How many stacks and downpipes are led away.
    pub outlets: usize,
    /// The elevation of the middle of the waste pipe at the sewer, in meters.
    pub soil_level: Option<f64>,
    /// The elevation of the middle of the rain pipe there.
    pub rain_level: Option<f64>,
}

fn site(ctx: &mut Context<'_>, p: SiteDrain) -> Result<SiteDrainResult> {
    let measure = |given: &Option<QuantityParam>, default: f64| match given {
        Some(v) => crate::length(ctx, v).map(|l| l.value()),
        None => Ok(default),
    };
    let (offset, cover) = (measure(&p.offset, 1.5)?, measure(&p.cover, 0.8)?);
    let within = |v: f64, (low, high): (f64, f64)| (low..=high).contains(&v);
    if !(p.to.iter().all(|v| v.is_finite())
        && within(offset, site_drain::OFFSET_RANGE)
        && within(cover, site_drain::COVER_RANGE))
    {
        return Err(Error::new(PARAMS_INVALID));
    }
    let wanted = Wanted {
        to: p.to,
        soil: p.soil,
        rain: p.rain,
        offset,
        cover,
    };
    let snapshot = ctx.snapshot().clone();
    let plans: Vec<site_drain::Plan> = spatial::buildings(&snapshot)
        .iter()
        .filter(|b| {
            p.storey.as_ref().is_none_or(|s| {
                spatial::storeys(&snapshot, b.id)
                    .iter()
                    .any(|l| l.storey.id == s.0)
            })
        })
        .filter_map(|b| site_drain::plan(&snapshot, b.id, &wanted))
        .collect();
    if plans.is_empty() {
        return Err(Error::new(codes::NO_OUTLET));
    }
    let (storey, level) = ground_storey(&snapshot).ok_or_else(|| Error::new(PARAMS_INVALID))?;
    let library = load_library(
        ctx,
        LoadLibrary {
            category: None,
            families: vec!["manhole".to_owned()],
        },
    )?;
    let manhole = library.families.first().and_then(|f| f.types.first());
    let manhole = manhole
        .map(|t| t.id.0)
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let tongue = language(ctx);
    let mut done = SiteDrainResult {
        runs: Vec::new(),
        manholes: Vec::new(),
        outlets: 0,
        soil_level: None,
        rain_level: None,
    };
    let turkish = tongue.starts_with("tr");
    // The numbers go on where those of the drains already there end.
    let mut marks = drain_section::manholes(ctx.snapshot()).len();
    for plan in plans {
        ctx.checkpoint()?;
        done.outlets += plan.outlets;
        done.soil_level = plan.ends[0].or(done.soil_level);
        done.rain_level = plan.ends[1].or(done.rain_level);
        for pipe in &plan.pipes {
            let system = system_of(ctx, pipe.class, &tongue)?;
            let path = pipe.path.iter().map(|p| [p[0], p[1], p[2] - level]);
            let id = pipe_of(
                ctx,
                (storey, system),
                path.collect(),
                pipe.diameter,
                &tongue,
            )?;
            done.runs.push(IdParam(id));
        }
        for hole in &plan.manholes {
            let wide = hole.diameter();
            let number = |v: f64| Stored::Literal(Evaluated::Number(v));
            let sizes = [
                ("Width", wide),
                ("Depth", wide),
                ("Height", (hole.top - hole.bottom).clamp(0.4, 12.0)),
            ];
            let id = crate::fire_water::place(
                ctx,
                storey,
                manhole,
                (hole.at, 0.0, hole.bottom - level),
                [wide, wide],
                sizes.map(|(k, v)| (k.to_owned(), number(v))).into(),
            )?;
            marks += 1;
            let mark = format!("{} {marks}", if turkish { "Rögar" } else { "Manhole" });
            ctx.txn()?
                .modify(id, FieldPath::new("name"), Some(Value::String(mark)))?;
            done.manholes.push(IdParam(id));
        }
    }
    ensure_valid(ctx)?;
    let made = done.runs.iter().chain(&done.manholes).map(|i| i.0);
    ctx.set_selection_after(made.collect());
    Ok(done)
}

fn downpipes(ctx: &mut Context<'_>, _: NoParams) -> Result<DownpipesResult> {
    let made = drainage::downpipes(ctx.snapshot());
    if made.is_empty() {
        return Err(Error::new(codes::NO_DOWNPIPE));
    }
    let (storey, level) =
        ground_storey(ctx.snapshot()).ok_or_else(|| Error::new(PARAMS_INVALID))?;
    let tongue = language(ctx);
    let system = system_of(ctx, Class::Rain, &tongue)?;
    let diameter = drainage::of(ctx.snapshot()).pipe;
    let mut runs = Vec::new();
    for pipe in made {
        let path = pipe.path.iter().map(|p| [p[0], p[1], p[2] - level]);
        runs.push(pipe_of(
            ctx,
            (storey, system),
            path.collect(),
            diameter,
            &tongue,
        )?);
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(runs.clone());
    Ok(DownpipesResult {
        runs: runs.into_iter().map(IdParam).collect(),
    })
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
    let label = Msg {
        message_id: "ab-cmd-drainage-set-label",
    };
    let description = Msg {
        message_id: "ab-cmd-drainage-set-description",
    };
    registry.register(CommandSpec::new(
        DRAINAGE_SET,
        label.message_id,
        description.message_id,
        set,
    ))?;
    let label = Msg {
        message_id: "ab-cmd-drainage-report-label",
    };
    let description = Msg {
        message_id: "ab-cmd-drainage-report-description",
    };
    registry.register(
        CommandSpec::new(
            DRAINAGE_REPORT,
            label.message_id,
            description.message_id,
            |ctx: &mut Context<'_>, _: NoParams| Ok(report(ctx.snapshot())),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    let label = Msg {
        message_id: "ab-cmd-drainage-downpipes-label",
    };
    let description = Msg {
        message_id: "ab-cmd-drainage-downpipes-description",
    };
    registry.register(CommandSpec::new(
        DRAINAGE_DOWNPIPES,
        label.message_id,
        description.message_id,
        downpipes,
    ))?;
    let label = Msg {
        message_id: "ab-cmd-drainage-site-label",
    };
    let description = Msg {
        message_id: "ab-cmd-drainage-site-description",
    };
    registry.register(CommandSpec::new(
        DRAINAGE_SITE,
        label.message_id,
        description.message_id,
        site,
    ))
}
