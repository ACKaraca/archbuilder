//! Protection against lightning ([`archbuilder_model::lightning`]): `archbuilder.lightning.check`
//! says whether the buildings need it and `archbuilder.lightning.place` makes its conductors as
//! runs of one system.

use arc_base::{Error, ObjectId, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{
    CommandSpec, Context, IdParam, Permission, QuantityParam, Registry, UndoBehavior,
};
use archbuilder_model::lightning::{self, Layout, Level, Part, SOIL_RANGE, STRIKES_RANGE, Site};
use archbuilder_model::run::{Domain, Run};
use archbuilder_model::types::{RUN, SYSTEM};
use archbuilder_model::{names, spatial, types};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::run::{CreateRun, CreateSystem, create_run, create_system};
use crate::structure::ensure_valid;

/// Identifier of the check.
pub const CHECK: &str = "archbuilder.lightning.check";
/// Identifier of the command that makes the conductors.
pub const PLACE: &str = "archbuilder.lightning.place";

/// The diameter of a conductor drawn, in meters: that of a run at least.
const WIDE: f64 = 0.01;

struct Message {
    message_id: &'static str,
}

fn invalid() -> Error {
    Error::new(PARAMS_INVALID)
}

/// Parameters of `archbuilder.lightning.check`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckLightning {
    /// The strikes on a square kilometer in a year; 2 when absent.
    #[serde(default)]
    pub strikes: Option<f64>,
    /// What stands around: 0.25 among higher buildings, 0.5 among equal ones (default), 1 alone,
    /// 2 on a hilltop.
    #[serde(default)]
    pub around: Option<f64>,
    /// How the building burns: 0.5 metal, 1 usual (default), 2 wood or thatch.
    #[serde(default)]
    pub build: Option<f64>,
    /// What is inside: 0.5 little, 1 usual (default), 2 valuable, 3 irreplaceable.
    #[serde(default)]
    pub inside: Option<f64>,
    /// Who is inside: 0.5 nobody, 3 people as usual (default), 7 a crowd or people hard to bring
    /// out.
    #[serde(default)]
    pub people: Option<f64>,
    /// What a strike leads to: 1 nothing more (default), 5 a service must go on, 10 harm around.
    #[serde(default)]
    pub after: Option<f64>,
}

/// A building of the check.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LightningRow {
    /// Its roofs or open slabs.
    pub hosts: Vec<IdParam>,
    /// Its height in meters.
    pub height: f64,
    /// The area strikes are drawn from, in m².
    pub area: f64,
    /// The strikes it takes in a year.
    pub takes: f64,
    /// The strikes it may take.
    pub may: f64,
    /// The level it needs, 1 to 4; absent when it needs none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<u32>,
}

/// What `archbuilder.lightning.check` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LightningReport {
    /// The buildings.
    pub buildings: Vec<LightningRow>,
}

fn check(ctx: &Context<'_>, p: &CheckLightning) -> Result<LightningReport> {
    let usual = Site::default();
    let site = Site {
        strikes: p.strikes.unwrap_or(usual.strikes),
        around: p.around.unwrap_or(usual.around),
        build: p.build.unwrap_or(usual.build),
        inside: p.inside.unwrap_or(usual.inside),
        people: p.people.unwrap_or(usual.people),
        after: p.after.unwrap_or(usual.after),
    };
    let factors = [
        site.around,
        site.build,
        site.inside,
        site.people,
        site.after,
    ];
    if !(STRIKES_RANGE.0..=STRIKES_RANGE.1).contains(&site.strikes)
        || !factors.iter().all(|f| (0.1..=20.0).contains(f))
    {
        return Err(invalid());
    }
    let buildings = lightning::shapes(ctx.snapshot())
        .iter()
        .map(|s| {
            let need = s.need(&site);
            LightningRow {
                hosts: s.hosts.iter().map(|i| IdParam(*i)).collect(),
                height: s.high(),
                area: need.area,
                takes: need.takes,
                may: need.may,
                level: need.level.map(Level::code),
            }
        })
        .collect();
    Ok(LightningReport { buildings })
}

/// Parameters of `archbuilder.lightning.place`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlaceLightning {
    /// The level, 1 to 4; 3 when absent.
    #[serde(default)]
    pub level: Option<u32>,
    /// The resistivity of the ground in ohm meters; 100 when absent.
    #[serde(default)]
    pub soil: Option<f64>,
    /// Whether the conductors made before are only taken away.
    #[serde(default)]
    pub remove: bool,
}

/// What `archbuilder.lightning.place` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LightningPlaced {
    /// The new conductors.
    pub elements: Vec<IdParam>,
    /// The highest resistance to the ground of a building, in ohms.
    pub resistance: f64,
}

/// The names of the system of the conductors, in English and Turkish.
const SYSTEM_NAMES: [&str; 2] = ["Lightning protection", "Yıldırımdan korunma"];

/// The conductors that stand, with their system.
fn standing(ctx: &Context<'_>) -> (Option<ObjectId>, Vec<ObjectId>) {
    let snapshot = ctx.snapshot();
    let system = spatial::objects(snapshot, SYSTEM)
        .iter()
        .find(|s| {
            types::text(&s.values, 0)
                .is_some_and(|n| SYSTEM_NAMES.iter().any(|own| names::same(own, n)))
        })
        .map(|s| s.id);
    let runs = spatial::objects(snapshot, RUN)
        .iter()
        .filter(|r| {
            system.is_some() && Run::from_values(&r.values).is_some_and(|r| r.system == system)
        })
        .map(|r| r.id)
        .collect();
    (system, runs)
}

const fn word(part: Part, turkish: bool) -> &'static str {
    match (part, turkish) {
        (Part::Roof, false) => "Roof conductor",
        (Part::Roof, true) => "Çatı iletkeni",
        (Part::Terminal, false) => "Air terminal",
        (Part::Terminal, true) => "Yakalama ucu",
        (Part::Down, false) => "Down conductor",
        (Part::Down, true) => "İniş iletkeni",
        (Part::Ring, false) => "Ground ring",
        (Part::Ring, true) => "Temel çevre topraklaması",
        (Part::Rod, false) => "Ground rod",
        (Part::Rod, true) => "Topraklama çubuğu",
    }
}

fn place(ctx: &mut Context<'_>, p: PlaceLightning) -> Result<LightningPlaced> {
    let level = match p.level {
        None => Level::default(),
        Some(n) => *(Level::ALL.iter())
            .find(|l| l.code() == n)
            .ok_or_else(invalid)?,
    };
    let soil = p.soil.unwrap_or(100.0);
    if !(SOIL_RANGE.0..=SOIL_RANGE.1).contains(&soil) {
        return Err(invalid());
    }
    let (system, old) = standing(ctx);
    let mut out = LightningPlaced {
        elements: Vec::new(),
        resistance: 0.0,
    };
    let layouts: Vec<Layout> = if p.remove {
        Vec::new()
    } else {
        lightning::shapes(ctx.snapshot())
            .iter()
            .filter_map(|s| lightning::lay(ctx.snapshot(), s, level, soil))
            .collect()
    };
    if layouts.is_empty() && !p.remove || p.remove && old.is_empty() {
        return Err(Error::new(crate::error::codes::NOTHING_SELECTED));
    }
    for id in old {
        ctx.txn()?.delete(id)?;
    }
    if p.remove {
        ensure_valid(ctx)?;
        return Ok(out);
    }
    let turkish = spatial::language(ctx.snapshot()) == Some("tr");
    let system = match system {
        Some(system) => system,
        None => {
            create_system(
                ctx,
                CreateSystem {
                    class: Some("power".to_owned()),
                    name: Some(SYSTEM_NAMES[usize::from(turkish)].to_owned()),
                    objects: Some(Vec::new()),
                },
            )?
            .system
            .ok_or_else(invalid)?
            .0
        }
    };
    let storey = crate::wall::storey_for(ctx, None)?;
    let floor = spatial::storey_elevation(ctx.snapshot(), &storey);
    for layout in layouts {
        out.resistance = out.resistance.max(layout.resistance);
        let mut number = std::collections::BTreeMap::new();
        for (part, points) in layout.parts {
            let n: &mut usize = number.entry(part).or_default();
            *n += 1;
            let made = create_run(
                ctx,
                CreateRun {
                    storey: Some(IdParam(storey.id)),
                    points: points
                        .iter()
                        .map(|q| vec![q[0], q[1], q[2] - floor])
                        .collect(),
                    diameter: Some(QuantityParam::Si(WIDE)),
                    system: Some(system.to_string()),
                    name: Some(format!("{} {n}", word(part, turkish))),
                    ..CreateRun::default()
                },
                Domain::Conduit,
            )?;
            out.elements.push(made.run);
        }
    }
    ctx.set_selection_after(out.elements.iter().map(|IdParam(id)| *id).collect());
    Ok(out)
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let messages = [
        Message {
            message_id: "ab-cmd-lightning-check-label",
        },
        Message {
            message_id: "ab-cmd-lightning-check-description",
        },
        Message {
            message_id: "ab-cmd-lightning-place-label",
        },
        Message {
            message_id: "ab-cmd-lightning-place-description",
        },
    ];
    let m = |k: usize| messages[k].message_id;
    registry.register(
        CommandSpec::new(
            CHECK,
            m(0),
            m(1),
            |ctx: &mut Context<'_>, p: CheckLightning| check(ctx, &p),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    registry.register(CommandSpec::new(PLACE, m(2), m(3), place))
}
