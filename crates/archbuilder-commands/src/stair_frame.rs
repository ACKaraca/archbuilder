//! `archbuilder.stair.build`: how stairs are built, as a cast slab or of beams and treads
//! ([`archbuilder_model::stair_frame`]), and whether their runs carry
//! ([`archbuilder_model::stair_check`]).

use arc_base::{Dimension, Error, ObjectId, Quantity, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use arc_doc::{FieldPath, Value};
use archbuilder_model::spatial;
use archbuilder_model::stair_check::{self, Load};
use archbuilder_model::stair_frame::{Build, Carriage};
use archbuilder_model::types::STAIR;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::structure::ensure_valid;

/// Builds stairs as a slab or of beams and treads.
pub const STAIR_BUILD: &str = "archbuilder.stair.build";

/// What carries the treads, as a command parameter.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CarriageParam {
    /// A cast slab with the steps on it.
    Slab,
    /// Two stepped beams under the treads.
    TwoBeams,
    /// One stepped beam in the middle.
    MiddleBeam,
    /// A cheek at each end of the treads.
    Cheeks,
}

impl From<CarriageParam> for Carriage {
    fn from(c: CarriageParam) -> Self {
        match c {
            CarriageParam::Slab => Self::Slab,
            CarriageParam::TwoBeams => Self::TwoBeams,
            CarriageParam::MiddleBeam => Self::MiddleBeam,
            CarriageParam::Cheeks => Self::Cheeks,
        }
    }
}

/// Parameters of [`STAIR_BUILD`].
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BuildStair {
    /// The stairs; the selected ones when absent.
    #[serde(default)]
    pub stairs: Option<Vec<IdParam>>,
    /// What carries the treads.
    pub carriage: CarriageParam,
    /// The width of a beam or cheek; the usual one when absent.
    #[serde(default)]
    pub beam_width: Option<QuantityParam>,
    /// Its depth square to the slope; the usual one when absent.
    #[serde(default)]
    pub beam_depth: Option<QuantityParam>,
    /// The thickness of the treads; 4 cm when absent.
    #[serde(default)]
    pub plate: Option<QuantityParam>,
    /// Whether there are no risers between the treads.
    #[serde(default)]
    pub open: bool,
    /// The material of the stair by name, such as timber or steel; it stays when absent.
    #[serde(default)]
    pub material: Option<String>,
    /// The material of the treads; the one of the stair when absent.
    #[serde(default)]
    pub tread_material: Option<String>,
}

/// What [`STAIR_BUILD`] returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct StairsBuilt {
    /// The stairs.
    pub stairs: Vec<IdParam>,
    /// Those whose runs do not carry the usual load, 3.5 kN on a square meter; a cast stair
    /// without bars is one of them.
    pub weak: Vec<IdParam>,
}

fn build(ctx: &mut Context<'_>, p: BuildStair) -> Result<StairsBuilt> {
    let is = |id: ObjectId| spatial::type_of(ctx.snapshot(), id).as_deref() == Some(STAIR);
    let stairs: Vec<ObjectId> = match &p.stairs {
        Some(ids) if ids.iter().all(|i| is(i.0)) => ids.iter().map(|i| i.0).collect(),
        Some(_) => return Err(Error::new(PARAMS_INVALID)),
        None => ctx.selection().iter().copied().filter(|i| is(*i)).collect(),
    };
    if stairs.is_empty() {
        return Err(Error::new(codes::NOTHING_SELECTED));
    }
    let usual = Build::usual(p.carriage.into());
    let of = |q: Option<&QuantityParam>, usual: f64| match q {
        Some(q) => ctx.quantity(q, Dimension::LENGTH).map(|q| q.value()),
        None => Ok(usual),
    };
    let made = Build {
        beam_width: of(p.beam_width.as_ref(), usual.beam_width)?,
        beam_depth: of(p.beam_depth.as_ref(), usual.beam_depth)?,
        plate: of(p.plate.as_ref(), usual.plate)?,
        open: p.open,
        ..usual
    };
    let framed = made.framed();
    let length = |v: f64| framed.then(|| Value::Quantity(Quantity::new(v, Dimension::LENGTH)));
    let text = |t: &str| Some(t.trim()).filter(|t| !t.is_empty()).map(str::to_owned);
    let mut fields = vec![
        ("carriage", Some(Value::Enum(made.carriage.code()))),
        ("string_width", length(made.beam_width)),
        ("string_depth", length(made.beam_depth)),
        ("tread_plate", length(made.plate)),
        ("open_risers", framed.then_some(Value::Bool(made.open))),
        (
            "tread_material",
            p.tread_material
                .as_deref()
                .filter(|_| framed)
                .and_then(text)
                .map(Value::String),
        ),
    ];
    if let Some(material) = &p.material {
        fields.push(("material", text(material).map(Value::String)));
    }
    for id in &stairs {
        for (field, value) in &fields {
            ctx.txn()?
                .modify(*id, FieldPath::new(*field), value.clone())?;
        }
    }
    ensure_valid(ctx)?;
    let snapshot = ctx.txn()?.snapshot();
    let weak = |id: &&ObjectId| {
        let found = spatial::get(snapshot, **id)
            .and_then(|o| stair_check::check(snapshot, &o, &Load::default()));
        found.is_some_and(|c| !c.holds())
    };
    Ok(StairsBuilt {
        weak: stairs.iter().filter(weak).copied().map(IdParam).collect(),
        stairs: stairs.into_iter().map(IdParam).collect(),
    })
}

struct Msg {
    message_id: &'static str,
}

/// Registers the command of this module.
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Msg {
        message_id: "ab-cmd-stair-build-label",
    };
    let description = Msg {
        message_id: "ab-cmd-stair-build-description",
    };
    registry.register(CommandSpec::new(
        STAIR_BUILD,
        label.message_id,
        description.message_id,
        build,
    ))
}
