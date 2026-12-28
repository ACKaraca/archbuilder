//! Loads and the analytical model: `archbuilder.load_case.create`,
//! `archbuilder.load_combination.create` and `archbuilder.load.create` record what acts;
//! `archbuilder.analytical.check` selects members that float, `archbuilder.analytical.solve` runs a
//! linear frame analysis and `archbuilder.analytical.export` writes the model as JSON. Records are
//! edited through `archbuilder.property.set`.

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::{Snapshot, Value};
use archbuilder_model::analytical::{self, CaseCategory, Load, LoadKind, Model};
use archbuilder_model::frame::{self, Solution};
use archbuilder_model::spatial;
use archbuilder_model::types::{self, BEAM, COLUMN, FLOOR, LOAD, LOAD_CASE, LOAD_COMBINATION};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::structure::{create, ensure_valid, language};

/// The identifier of the create-load-case command.
pub const LOAD_CASE_CREATE: &str = "archbuilder.load_case.create";
/// The identifier of the create-combination command.
pub const LOAD_COMBINATION_CREATE: &str = "archbuilder.load_combination.create";
/// The identifier of the create-load command.
pub const LOAD_CREATE: &str = "archbuilder.load.create";
/// The identifier of the model check.
pub const ANALYTICAL_CHECK: &str = "archbuilder.analytical.check";
/// The identifier of the frame analysis.
pub const ANALYTICAL_SOLVE: &str = "archbuilder.analytical.solve";
/// The identifier of the JSON export.
pub const ANALYTICAL_EXPORT: &str = "archbuilder.analytical.export";

/// The most hosts one call loads.
const MAX_HOSTS: usize = 500;

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

/// The next free name `stem n` among the records of type `key`.
fn numbered(snapshot: &Snapshot, key: &str, stem: &str) -> String {
    let used: Vec<String> = spatial::objects(snapshot, key)
        .iter()
        .filter_map(|o| types::text(&o.values, 0).map(str::to_owned))
        .collect();
    (1..)
        .map(|n| format!("{stem} {n}"))
        .find(|name| !used.contains(name))
        .unwrap_or_else(|| stem.to_owned())
}

/// A record of type `key` by identifier or name.
fn find(snapshot: &Snapshot, key: &str, given: &str) -> Result<ObjectId> {
    spatial::objects(snapshot, key)
        .iter()
        .find(|o| o.id.to_string() == given || types::text(&o.values, 0) == Some(given))
        .map(|o| o.id)
        .ok_or_else(invalid)
}

fn stem(ctx: &Context<'_>, english: &str, turkish: &str) -> String {
    if language(ctx).starts_with("tr") {
        turkish.to_owned()
    } else {
        english.to_owned()
    }
}

/// Parameters of `archbuilder.load_case.create`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CaseParams {
    /// The name; else numbered.
    #[serde(default)]
    pub name: Option<String>,
    /// `dead` (default), `live`, `snow`, `wind` or `seismic`.
    #[serde(default)]
    pub category: Option<String>,
    /// Whether the members' own weight acts in this case.
    #[serde(default)]
    pub self_weight: bool,
}

/// Parameters of `archbuilder.load_combination.create`: a factor per case category.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CombinationParams {
    /// The name; else numbered.
    #[serde(default)]
    pub name: Option<String>,
    /// The factor on dead loads.
    #[serde(default)]
    pub dead: f64,
    /// The factor on live loads.
    #[serde(default)]
    pub live: f64,
    /// The factor on snow.
    #[serde(default)]
    pub snow: f64,
    /// The factor on wind.
    #[serde(default)]
    pub wind: f64,
    /// The factor on earthquake.
    #[serde(default)]
    pub seismic: f64,
}

/// Parameters of `archbuilder.load.create`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LoadParams {
    /// The columns, beams or floors; else the selected ones.
    #[serde(default)]
    pub hosts: Option<Vec<IdParam>>,
    /// The load case, by identifier or name; else the first one of `category`.
    #[serde(default)]
    pub case: Option<String>,
    /// Without `case`: `dead` (default), `live`, `snow`, `wind` or `seismic`; its case is made when
    /// there is none, the dead one with the members' own weight.
    #[serde(default)]
    pub category: Option<String>,
    /// `line` (default for members), `point` or `area` (floors).
    #[serde(default)]
    pub kind: Option<String>,
    /// Global x: N, N/m or N/m².
    #[serde(default)]
    pub fx: f64,
    /// Global y.
    #[serde(default)]
    pub fy: f64,
    /// Global z; gravity is negative.
    #[serde(default)]
    pub fz: f64,
    /// Where a point load sits, 0 at the start to 1 at the end.
    #[serde(default)]
    pub position: Option<f64>,
}

/// What a create command made.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Records {
    /// The new records.
    pub records: Vec<IdParam>,
}

fn record(
    ctx: &mut Context<'_>,
    key: &str,
    name: String,
    rest: Vec<Option<Value>>,
) -> Result<ObjectId> {
    let owner = crate::element_type::project(ctx.txn()?.snapshot())?;
    let mut values = vec![Some(Value::String(name))];
    values.extend(rest);
    create(ctx, key, Some(owner), values)
}

fn category_of(name: Option<&str>) -> Result<CaseCategory> {
    match name {
        None => Ok(CaseCategory::Dead),
        Some(t) => CaseCategory::ALL
            .iter()
            .find(|c| c.name() == t)
            .copied()
            .ok_or_else(invalid),
    }
}

/// The first case of the category `name`, made when there is none.
fn case_of(ctx: &mut Context<'_>, name: Option<&str>) -> Result<ObjectId> {
    let category = category_of(name)?;
    let found = spatial::objects(ctx.snapshot(), LOAD_CASE)
        .iter()
        .find(|o| CaseCategory::of_field(&o.values, types::load_case::CATEGORY) == category)
        .map(|o| o.id);
    if let Some(id) = found {
        return Ok(id);
    }
    let (en, tr) = match category {
        CaseCategory::Dead => ("Dead load", "Ölü yük"),
        CaseCategory::Live => ("Live load", "Hareketli yük"),
        CaseCategory::Snow => ("Snow", "Kar"),
        CaseCategory::Wind => ("Wind", "Rüzgâr"),
        CaseCategory::Seismic => ("Earthquake", "Deprem"),
    };
    let name = stem(ctx, en, tr);
    let rest = vec![
        Some(Value::Enum(category.code())),
        Some(Value::Bool(category == CaseCategory::Dead)),
    ];
    record(ctx, LOAD_CASE, name.to_string(), rest)
}

fn case(ctx: &mut Context<'_>, p: CaseParams) -> Result<Records> {
    let category = category_of(p.category.as_deref())?;
    let fallback = stem(ctx, "Load case", "Yük durumu");
    let name = p
        .name
        .unwrap_or_else(|| numbered(ctx.snapshot(), LOAD_CASE, &fallback));
    let rest = vec![
        Some(Value::Enum(category.code())),
        Some(Value::Bool(p.self_weight)),
    ];
    let id = record(ctx, LOAD_CASE, name, rest)?;
    ensure_valid(ctx)?;
    Ok(Records {
        records: vec![IdParam(id)],
    })
}

fn combination(ctx: &mut Context<'_>, p: CombinationParams) -> Result<Records> {
    let factors = [p.dead, p.live, p.snow, p.wind, p.seismic];
    let (lo, hi) = analytical::FACTOR_RANGE;
    if !factors.iter().all(|f| *f >= lo && *f <= hi) || factors.iter().all(|f| *f == 0.0) {
        return Err(invalid());
    }
    let fallback = stem(ctx, "Combination", "Kombinasyon");
    let name = p
        .name
        .unwrap_or_else(|| numbered(ctx.snapshot(), LOAD_COMBINATION, &fallback));
    let rest = factors.iter().map(|f| Some(Value::F64(*f))).collect();
    let id = record(ctx, LOAD_COMBINATION, name, rest)?;
    ensure_valid(ctx)?;
    Ok(Records {
        records: vec![IdParam(id)],
    })
}

fn load(ctx: &mut Context<'_>, p: &LoadParams) -> Result<Records> {
    let case = match &p.case {
        Some(name) => find(ctx.snapshot(), LOAD_CASE, name)?,
        None => case_of(ctx, p.category.as_deref())?,
    };
    let snapshot = ctx.snapshot();
    let ids: Vec<ObjectId> = match &p.hosts {
        Some(list) => list.iter().map(|IdParam(id)| *id).collect(),
        None => ctx.selection().to_vec(),
    };
    let kind = match p.kind.as_deref() {
        None => None,
        Some(t) => Some(
            *LoadKind::ALL
                .iter()
                .find(|k| k.name() == t)
                .ok_or_else(invalid)?,
        ),
    };
    let mut loads = Vec::new();
    for host in ids.into_iter().take(MAX_HOSTS) {
        let kind = match spatial::type_of(snapshot, host).as_deref() {
            Some(COLUMN | BEAM) => kind.unwrap_or(LoadKind::Line),
            Some(FLOOR) => kind.unwrap_or(LoadKind::Area),
            _ => continue,
        };
        let on_floor = spatial::type_of(snapshot, host).as_deref() == Some(FLOOR);
        if (kind == LoadKind::Area) != on_floor {
            return Err(invalid());
        }
        loads.push(Load {
            case,
            host,
            kind,
            force: [p.fx, p.fy, p.fz],
            position: p.position.unwrap_or(0.5),
        });
    }
    if loads.is_empty() {
        return Err(Error::new(crate::error::codes::NOTHING_SELECTED));
    }
    let fallback = stem(ctx, "Load", "Yük");
    let mut records = Vec::new();
    for load in loads {
        if !load.sizes_ok() || load.force == [0.0; 3] {
            return Err(invalid());
        }
        let name = numbered(ctx.txn()?.snapshot(), LOAD, &fallback);
        let owner = crate::element_type::project(ctx.txn()?.snapshot())?;
        records.push(IdParam(create(ctx, LOAD, Some(owner), load.values(&name))?));
    }
    ensure_valid(ctx)?;
    Ok(Records { records })
}

/// Parameters of the check.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckParams {}

/// What the check found.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Checked {
    /// The number of nodes.
    pub nodes: usize,
    /// The number of members.
    pub members: usize,
    /// The number of supports.
    pub supports: usize,
    /// The number of floor and wall panels.
    pub panels: usize,
    /// The elements with an end that meets nothing; they are selected.
    pub floating: Vec<IdParam>,
}

fn check(ctx: &mut Context<'_>, _: CheckParams) -> Result<Checked> {
    let model = analytical::model(ctx.snapshot());
    let mut floating: Vec<ObjectId> = model.floating.iter().map(|f| f.1).collect();
    floating.dedup();
    ctx.set_selection_after(floating.clone());
    Ok(Checked {
        nodes: model.nodes.len(),
        members: model.members.len(),
        supports: model.supports.len(),
        panels: model.panels.len(),
        floating: floating.into_iter().map(IdParam).collect(),
    })
}

/// Which loads act: a case, a combination, or every case at factor 1.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SolveParams {
    /// One load case, by identifier or name.
    #[serde(default)]
    pub case: Option<String>,
    /// A load combination, by identifier or name.
    #[serde(default)]
    pub combination: Option<String>,
    /// `export`: the file to write; without it the JSON text is returned.
    #[serde(default)]
    #[schemars(length(min = 1, max = 4095))]
    pub path: Option<String>,
}

/// A reaction of one support.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Reaction {
    /// Where the support is.
    pub at: [f64; 3],
    /// The force the support exerts, N.
    pub force: [f64; 3],
}

/// The largest forces of one member.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Forces {
    /// The element the member is part of.
    pub element: IdParam,
    /// Its name.
    pub name: String,
    /// Axial force, N; positive in tension.
    pub axial: f64,
    /// Shear, N.
    pub shear: f64,
    /// Bending moment, N m.
    pub moment: f64,
    /// Sag of the middle from the line between the ends, m.
    pub deflection: f64,
}

/// The result of an analysis.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Solved {
    /// The largest node translation, m.
    pub max_displacement: f64,
    /// The reactions.
    pub reactions: Vec<Reaction>,
    /// The member forces.
    pub members: Vec<Forces>,
    /// Loads that found nothing to act on.
    pub idle: Vec<IdParam>,
}

/// The model and, with any load, its solution.
fn run(snapshot: &Snapshot, p: &SolveParams) -> Result<(Model, Option<Solution>, Vec<ObjectId>)> {
    let case = p
        .case
        .as_deref()
        .map(|c| find(snapshot, LOAD_CASE, c))
        .transpose()?;
    let combination = p
        .combination
        .as_deref()
        .map(|c| find(snapshot, LOAD_COMBINATION, c))
        .transpose()?;
    let (model, frame, idle) = analytical::frame(snapshot, case, combination);
    Ok((model, frame::solve(&frame), idle))
}

fn solve(ctx: &mut Context<'_>, p: &SolveParams) -> Result<Solved> {
    ctx.checkpoint()?;
    let (model, solution, idle) = run(ctx.snapshot(), p)?;
    // No solution: no members, too many, or the frame can move.
    let solution =
        solution.ok_or_else(|| Error::new(archbuilder_model::error::codes::STRUCTURE_INVALID))?;
    let snapshot = ctx.snapshot();
    let name = |id| {
        let object = spatial::get(snapshot, id);
        object
            .and_then(|o| types::text(&o.values, 0).map(str::to_owned))
            .unwrap_or_default()
    };
    Ok(Solved {
        max_displacement: solution
            .displacements
            .iter()
            .map(|d| d.norm())
            .fold(0.0, f64::max),
        reactions: model
            .supports
            .iter()
            .zip(&solution.reactions)
            .filter_map(|(s, f)| {
                let at = model.nodes.get(s.node)?;
                Some(Reaction {
                    at: [at.x, at.y, at.z],
                    force: [f.x, f.y, f.z],
                })
            })
            .collect(),
        members: model
            .members
            .iter()
            .zip(&solution.members)
            .map(|(m, f)| Forces {
                element: IdParam(m.source),
                name: name(m.source),
                deflection: f.deflection,
                axial: f.axial,
                shear: f.shear,
                moment: f.moment,
            })
            .collect(),
        idle: idle.into_iter().map(IdParam).collect(),
    })
}

/// What the export wrote.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Exported {
    /// The file name, when a file was written.
    pub file: Option<String>,
    /// The JSON text, when none was asked for.
    pub json: Option<String>,
}

fn export(ctx: &mut Context<'_>, p: &SolveParams) -> Result<Exported> {
    use serde_json::json;
    ctx.checkpoint()?;
    let (model, solution, _) = run(ctx.snapshot(), p)?;
    let xyz = |p: &arc_base::math::Point3| [p.x, p.y, p.z];
    let text = json!({
        "format": "archbuilder-analytical",
        "version": 1,
        "units": {"length": "m", "force": "N"},
        "nodes": model.nodes.iter().map(&xyz).collect::<Vec<_>>(),
        "members": model.members.iter().map(|m| {
            let s = m.section.properties();
            json!({"element": m.source.to_string(), "nodes": [m.a, m.b],
                "section": m.section.name, "area": s.area, "iy": s.iy, "iz": s.iz,
                "torsion": s.torsion, "e": m.section.class.elastic_modulus()})
        }).collect::<Vec<_>>(),
        "supports": model.supports.iter()
            .map(|s| json!({"node": s.node, "fixed": s.fixed})).collect::<Vec<_>>(),
        "floating": model.floating.iter()
            .map(|(n, e)| json!({"node": n, "element": e.to_string()})).collect::<Vec<_>>(),
        "panels": model.panels.iter()
            .map(|(e, c)| json!({"element": e.to_string(),
                "corners": c.iter().map(&xyz).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "displacements": solution.map(|s| {
            s.displacements.iter().map(|d| [d.x, d.y, d.z]).collect::<Vec<_>>()
        }),
    })
    .to_string();
    let Some(path) = &p.path else {
        return Ok(Exported {
            file: None,
            json: Some(text),
        });
    };
    let path = std::path::Path::new(path);
    crate::export_file::write(ctx, path, text.as_bytes())?;
    Ok(Exported {
        file: path.file_name().and_then(|n| n.to_str()).map(str::to_owned),
        json: None,
    })
}

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let text = |m: Msg| m.message_id;
    registry.register(CommandSpec::new(
        LOAD_CASE_CREATE,
        text(Msg {
            message_id: "ab-cmd-load-case-create-label",
        }),
        text(Msg {
            message_id: "ab-cmd-load-case-create-description",
        }),
        |ctx: &mut Context<'_>, p: CaseParams| case(ctx, p),
    ))?;
    registry.register(CommandSpec::new(
        LOAD_COMBINATION_CREATE,
        text(Msg {
            message_id: "ab-cmd-load-combination-create-label",
        }),
        text(Msg {
            message_id: "ab-cmd-load-combination-create-description",
        }),
        |ctx: &mut Context<'_>, p: CombinationParams| combination(ctx, p),
    ))?;
    registry.register(CommandSpec::new(
        LOAD_CREATE,
        text(Msg {
            message_id: "ab-cmd-load-create-label",
        }),
        text(Msg {
            message_id: "ab-cmd-load-create-description",
        }),
        |ctx: &mut Context<'_>, p: LoadParams| load(ctx, &p),
    ))?;
    registry.register(CommandSpec::new(
        ANALYTICAL_CHECK,
        text(Msg {
            message_id: "ab-cmd-analytical-check-label",
        }),
        text(Msg {
            message_id: "ab-cmd-analytical-check-description",
        }),
        |ctx: &mut Context<'_>, p: CheckParams| check(ctx, p),
    ))?;
    registry.register(CommandSpec::new(
        ANALYTICAL_SOLVE,
        text(Msg {
            message_id: "ab-cmd-analytical-solve-label",
        }),
        text(Msg {
            message_id: "ab-cmd-analytical-solve-description",
        }),
        |ctx: &mut Context<'_>, p: SolveParams| solve(ctx, &p),
    ))?;
    registry.register(CommandSpec::new(
        ANALYTICAL_EXPORT,
        text(Msg {
            message_id: "ab-cmd-analytical-export-label",
        }),
        text(Msg {
            message_id: "ab-cmd-analytical-export-description",
        }),
        |ctx: &mut Context<'_>, p: SolveParams| export(ctx, &p),
    ))
}
