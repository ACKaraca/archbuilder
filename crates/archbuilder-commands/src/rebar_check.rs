//! `archbuilder.rebar.check`: the bars of the concrete elements beside what the code and the
//! forces of the frame ask for, the safety of the retaining walls
//! ([`archbuilder_model::rebar_check`]), and the proofs of slabs, columns and joints
//! ([`archbuilder_model::rebar_proof`]).

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use archbuilder_model::rebar_check::{Options, Soil, check, stands};
use archbuilder_model::rebar_proof;
use archbuilder_model::types::{LOAD_CASE, LOAD_COMBINATION};
use archbuilder_model::{frame_diagram, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The identifier of the check.
pub const REBAR_CHECK: &str = "archbuilder.rebar.check";

/// Parameters of `archbuilder.rebar.check`. Without loads in the project only the least and the
/// most areas are checked.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckRebar {
    /// The load case whose forces count; all cases together without one and without a combination.
    #[serde(default)]
    pub case: Option<IdParam>,
    /// The load combination whose forces count.
    #[serde(default)]
    pub combination: Option<IdParam>,
    /// The least steel along a column in percent of its section; 1.
    #[serde(default)]
    pub column_least: Option<f64>,
    /// The weight of the soil behind retaining walls in kN/m³; 18.
    #[serde(default)]
    pub soil_weight: Option<f64>,
    /// Its angle of friction in degrees; 30.
    #[serde(default)]
    pub soil_friction: Option<f64>,
    /// The friction under the base of a retaining wall as a part of the weight; 0.5.
    #[serde(default)]
    pub base_friction: Option<f64>,
    /// The load on the ground behind the wall in kN/m²; 5.
    #[serde(default)]
    pub surcharge: Option<f64>,
    /// The pressure the ground under the base takes in kN/m²; 200.
    #[serde(default)]
    pub bearing: Option<f64>,
    /// The safety asked for against tipping over and sliding; 1.5.
    #[serde(default)]
    pub safety: Option<f64>,
    /// The load on slabs beside their own weight, multiplied for the design, in kN/m²; 6.
    #[serde(default)]
    pub slab_load: Option<f64>,
    /// The length a column buckles over as a part of its free length; 1.
    #[serde(default)]
    pub buckling: Option<f64>,
    /// How much stronger the columns of a joint are to be than its beams; 1.2.
    #[serde(default)]
    pub joint: Option<f64>,
    /// The minutes the concrete is to stand in a fire: 30, 60, 90, 120 or 180, or 0 for no proof;
    /// 60.
    #[serde(default)]
    pub fire: Option<u16>,
}

/// The bars at one place of an element. Areas in cm²; for a meter for `ties`, `mesh`, `upright`,
/// `level` and `stem`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RebarRow {
    /// The element.
    pub element: IdParam,
    /// Its name.
    pub name: String,
    /// `column`, `bottom`, `top`, `ties`, `mesh`, `upright`, `level` or `stem`.
    pub place: String,
    /// What is there.
    pub given: f64,
    /// The least.
    pub least: f64,
    /// The most.
    pub most: Option<f64>,
    /// What the forces need.
    pub needed: Option<f64>,
    /// `missing`, `section` (the concrete is too small), `forces`, `least`, `most` or `enough`.
    pub verdict: String,
}

/// How safe a retaining wall stands.
#[derive(Debug, Serialize, JsonSchema)]
pub struct WallStand {
    /// The wall.
    pub wall: IdParam,
    /// Its name.
    pub name: String,
    /// The safety against tipping over.
    pub tipping: f64,
    /// The safety against sliding.
    pub sliding: f64,
    /// The pressure under the base in kN/m²; absent when the weight stands outside the base.
    pub pressure: Option<f64>,
    /// Whether all of it holds.
    pub stands: bool,
}

/// One proof of an element.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ProofRow {
    /// The element.
    pub element: IdParam,
    /// Its name.
    pub name: String,
    /// `punching` (the stress in the slab around a column in MPa), `slender` (the slenderness of a
    /// column), `buckling` (the part of its strength that is used), `joint` (the strength of the
    /// columns as a part of that of the beams), `fire_size` or `fire_depth` (the size and the
    /// depth of the bars in mm).
    pub kind: String,
    /// What there is.
    pub value: f64,
    /// What it is held against: the least for `joint`, `fire_size` and `fire_depth`, else the most.
    pub limit: f64,
    /// Whether it holds.
    pub holds: bool,
}

/// What `archbuilder.rebar.check` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RebarReport {
    /// Whether the forces of a frame were used.
    pub forces: bool,
    /// The bars, those with a lack first.
    pub rows: Vec<RebarRow>,
    /// The retaining walls, those that do not hold first.
    pub walls: Vec<WallStand>,
    /// The proofs, those that do not hold first.
    pub proofs: Vec<ProofRow>,
}

fn number(v: Option<f64>, usual: f64, factor: f64, (low, high): (f64, f64)) -> Result<f64> {
    match v {
        None => Ok(usual),
        Some(v) if (low..=high).contains(&v) => Ok(v * factor),
        Some(_) => Err(Error::new(arc_command::error::codes::PARAMS_INVALID)),
    }
}

fn proof_options(p: &CheckRebar) -> Result<rebar_proof::Options> {
    let d = rebar_proof::Options::default();
    let fire = p.fire.unwrap_or(d.fire);
    if fire != 0 && !rebar_proof::FIRE.contains(&fire) {
        return Err(Error::new(arc_command::error::codes::PARAMS_INVALID));
    }
    Ok(rebar_proof::Options {
        slab_load: number(p.slab_load, d.slab_load, 1.0e3, (0.0, 1000.0))?,
        buckling: number(p.buckling, d.buckling, 1.0, (0.5, 5.0))?,
        joint: number(p.joint, d.joint, 1.0, (0.5, 5.0))?,
        fire,
    })
}

fn options(p: &CheckRebar) -> Result<Options> {
    let d = Options::default();
    let s = d.soil;
    Ok(Options {
        column_least: number(p.column_least, d.column_least, 0.01, (0.0, 4.0))?,
        soil: Soil {
            weight: number(p.soil_weight, s.weight, 1.0e3, (5.0, 30.0))?,
            friction: number(
                p.soil_friction,
                s.friction,
                1.0_f64.to_radians(),
                (0.0, 60.0),
            )?,
            base_friction: number(p.base_friction, s.base_friction, 1.0, (0.0, 1.5))?,
            surcharge: number(p.surcharge, s.surcharge, 1.0e3, (0.0, 1000.0))?,
            bearing: number(p.bearing, s.bearing, 1.0e3, (1.0, 10_000.0))?,
            safety: number(p.safety, s.safety, 1.0, (0.5, 10.0))?,
        },
    })
}

fn report(ctx: &Context<'_>, p: &CheckRebar) -> Result<RebarReport> {
    let snapshot = ctx.snapshot();
    let options = options(p)?;
    let proofs = proof_options(p)?;
    if p.case.is_some() && p.combination.is_some() {
        return Err(Error::new(arc_command::error::codes::PARAMS_INVALID));
    }
    for (id, key) in [(&p.case, LOAD_CASE), (&p.combination, LOAD_COMBINATION)] {
        if let Some(IdParam(id)) = id {
            crate::structure::expect(snapshot, *id, key)?;
        }
    }
    let solved = if spatial::objects(snapshot, LOAD_CASE).is_empty() {
        None
    } else {
        let id = |p: &Option<IdParam>| p.as_ref().map(|IdParam(id)| *id);
        frame_diagram::solve(snapshot, id(&p.case), id(&p.combination))
    };
    let square = |v: f64| v * 1.0e4;
    Ok(RebarReport {
        forces: solved.is_some(),
        rows: check(snapshot, solved.as_ref(), &options)
            .into_iter()
            .map(|r| RebarRow {
                element: IdParam(r.host),
                name: r.name,
                place: r.place.name().to_owned(),
                given: square(r.given),
                least: square(r.least),
                most: r.most.map(square),
                needed: r.needed.map(square),
                verdict: r.verdict.name().to_owned(),
            })
            .collect(),
        walls: stands(snapshot, &options.soil)
            .into_iter()
            .map(|s| WallStand {
                wall: IdParam(s.wall),
                name: s.name,
                tipping: s.tipping,
                sliding: s.sliding,
                pressure: s.pressure.is_finite().then_some(s.pressure / 1.0e3),
                stands: s.stands,
            })
            .collect(),
        proofs: rebar_proof::check(snapshot, solved.as_ref(), &proofs)
            .into_iter()
            .map(|r| {
                let unit = match r.kind {
                    rebar_proof::Kind::Punching => 1.0e-6,
                    rebar_proof::Kind::FireSize | rebar_proof::Kind::FireDepth => 1.0e3,
                    _ => 1.0,
                };
                ProofRow {
                    element: IdParam(r.host),
                    name: r.name,
                    kind: r.kind.name().to_owned(),
                    value: r.value * unit,
                    limit: r.limit * unit,
                    holds: r.holds,
                }
            })
            .collect(),
    })
}

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the command.
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            REBAR_CHECK,
            Msg {
                message_id: "ab-cmd-rebar-check-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-rebar-check-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, p: CheckRebar| report(ctx, &p),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
