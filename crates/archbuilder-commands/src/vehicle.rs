//! Vehicles ([`archbuilder_model::vehicle`]): `archbuilder.vehicle.sweep` draws the ground a car or
//! a truck sweeps along a line of a plan, and `archbuilder.ramp.fit_vehicle` gives a ramp gentle
//! ends so that a car does not touch the ground.

use arc_base::{Error, ObjectId, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use archbuilder_model::annotation::{
    Anchor, Annotation, COORDINATE_RANGE, Hold, Kind as Drawn, MAX_ANCHORS, Style, TagShape,
};
use archbuilder_model::ramp::{Placed, Run};
use archbuilder_model::types::{ANNOTATION, RAMP, RAMP_TYPE};
use archbuilder_model::vehicle::{self, Gear, Kind};
use archbuilder_model::{annotation, defaults, spatial, view};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::annotation::view_of;
use crate::circulation::{DefineRampType, RampEdited, define_ramp_type, edit_ramp, named};
use crate::error::codes;
use crate::structure::{create, ensure_valid, expect, language};

/// Identifier of the command that draws the way of a vehicle.
pub const SWEEP: &str = "archbuilder.vehicle.sweep";
/// Identifier of the command that divides a ramp for a vehicle.
pub const FIT_RAMP: &str = "archbuilder.ramp.fit_vehicle";

/// The steepest ramp for vehicles, as rise over run.
pub const STEEPEST: f64 = 0.2;
/// The gentle stretch at each end when none is given, in meters.
pub const ENDS: f64 = 4.0;

struct Message {
    message_id: &'static str,
}

/// The kinds of vehicles.
#[derive(Debug, Clone, Copy, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VehicleParam {
    /// A large passenger car.
    #[default]
    Car,
    /// A van or a small bus.
    Van,
    /// A truck that collects refuse or delivers goods.
    Truck,
    /// A fire engine.
    FireEngine,
}

impl VehicleParam {
    fn kind(self) -> Kind {
        match self {
            Self::Car => Kind::Car,
            Self::Van => Kind::Van,
            Self::Truck => Kind::Truck,
            Self::FireEngine => Kind::FireEngine,
        }
    }
}

/// How the vehicle goes along the line.
#[derive(Debug, Clone, Copy, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GearParam {
    /// Forward.
    #[default]
    Forward,
    /// In reverse.
    Reverse,
    /// Forward past a parking bay and in reverse into it.
    BackIn,
}

/// Parameters of `archbuilder.vehicle.sweep`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sweep {
    /// The plan view; that of the line, else the open one.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// The detail line the middle of the front axle follows; the selected one when absent.
    #[serde(default)]
    pub line: Option<IdParam>,
    /// The way as points, in meters, in place of a line.
    #[serde(default)]
    #[schemars(length(min = 2, max = 64))]
    pub points: Option<Vec<[f64; 2]>>,
    /// `car` (default), `van`, `truck` or `fire_engine`.
    #[serde(default)]
    pub vehicle: VehicleParam,
    /// `forward` (default), `reverse`, or `back_in`: past a parking bay and in reverse into it.
    #[serde(default)]
    pub gear: GearParam,
    /// What stays free beside the vehicle, in meters (0 to 2); 0.3 when absent.
    #[serde(default)]
    pub margin: Option<f64>,
    /// Whether it is only checked and nothing is drawn.
    #[serde(default)]
    pub check: bool,
}

/// What `archbuilder.vehicle.sweep` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SweepMade {
    /// The lines drawn.
    pub annotations: Vec<IdParam>,
    /// The length of the way, in meters.
    pub length: f64,
    /// The corners too tight for the vehicle.
    pub tight: Vec<[f64; 2]>,
    /// Where something stands in its way.
    pub hits: Vec<[f64; 2]>,
}

fn invalid() -> Error {
    Error::new(PARAMS_INVALID)
}

fn sweep(ctx: &mut Context<'_>, p: Sweep) -> Result<SweepMade> {
    let margin = p.margin.unwrap_or(0.3);
    if !(0.0..=2.0).contains(&margin) {
        return Err(invalid());
    }
    let line = |id: ObjectId| {
        let o = spatial::get(ctx.snapshot(), id)?;
        let a = Annotation::from_values(&o.values).filter(|a| a.kind == Drawn::Line)?;
        Some((o.header.owner?, annotation::points(ctx.snapshot(), &a)))
    };
    let (view, points) = if let Some(points) = p.points {
        let inside = |v: &f64| v.is_finite() && v.abs() <= COORDINATE_RANGE.1;
        if !(2..=MAX_ANCHORS).contains(&points.len()) || !points.iter().flatten().all(inside) {
            return Err(invalid());
        }
        (view_of(ctx, p.view)?, points)
    } else {
        let found = match p.line {
            Some(IdParam(id)) => line(id),
            None => ctx.selection().iter().copied().find_map(line),
        };
        found.ok_or_else(|| Error::new(codes::VEHICLE_NO_LINE))?
    };
    let storey = spatial::get(ctx.snapshot(), view)
        .and_then(|v| view::levels_of(ctx.snapshot(), &v))
        .map(|(storey, ..)| storey)
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let body = p.vehicle.kind().vehicle();
    let gear = match p.gear {
        GearParam::Forward => Gear::Forward,
        GearParam::Reverse => Gear::Reverse,
        GearParam::BackIn => Gear::BackIn,
    };
    let swept = vehicle::on_storey(ctx.snapshot(), storey, &points, (&body, gear), margin)
        .ok_or_else(invalid)?;
    let mut annotations = Vec::new();
    if !p.check {
        let mut lines = swept.traces.clone();
        lines.extend(swept.bodies.iter().map(|b| {
            let mut ring = b.to_vec();
            ring.push(b[0]);
            ring
        }));
        for line in lines {
            let mut from = 0;
            while from + 1 < line.len() {
                let to = (from + MAX_ANCHORS).min(line.len());
                annotations.push(create(
                    ctx,
                    ANNOTATION,
                    Some(view),
                    drawn(&line[from..to]).values(),
                )?);
                from = to - 1;
            }
        }
        ensure_valid(ctx)?;
        ctx.set_selection_after(annotations.clone());
    }
    Ok(SweepMade {
        annotations: annotations.into_iter().map(IdParam).collect(),
        length: swept.length,
        tight: swept.tight,
        hits: swept.hits,
    })
}

fn drawn(points: &[[f64; 2]]) -> Annotation {
    Annotation {
        kind: Drawn::Line,
        anchors: points.iter().copied().map(Anchor::free).collect(),
        style: Style::Aligned,
        rotation: 0.0,
        offset: 0.0,
        text: None,
        wrap: None,
        position: None,
        leader: false,
        shape: TagShape::Box,
        hold: Hold::Free,
        held: Vec::new(),
    }
}

/// Parameters of `archbuilder.ramp.fit_vehicle`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FitRamp {
    /// The ramp.
    pub ramp: IdParam,
    /// The slope of the middle stretch, as rise over run (0.02 to 0.2); 0.15 when absent.
    #[serde(default)]
    pub slope: Option<f64>,
    /// The length of the stretch of half that slope at each end; 4 m when absent.
    #[serde(default)]
    pub ends: Option<QuantityParam>,
    /// The width of the ramp; as it is when absent.
    #[serde(default)]
    pub width: Option<QuantityParam>,
}

fn fit(ctx: &mut Context<'_>, p: &FitRamp) -> Result<RampEdited> {
    let slope = p.slope.unwrap_or(0.15);
    if !(0.02..=STEEPEST).contains(&slope) {
        return Err(invalid());
    }
    let length = |q: Option<&QuantityParam>| {
        q.map(|q| {
            ctx.quantity(q, arc_base::Dimension::LENGTH)
                .map(|q| q.value())
        })
        .transpose()
    };
    let (ends, width) = (length(p.ends.as_ref())?, length(p.width.as_ref())?);
    let object = expect(ctx.snapshot(), p.ramp.0, RAMP)?;
    let placed = Placed::of(ctx.snapshot(), &object).ok_or_else(invalid)?;
    let layout = placed
        .layout
        .map_err(|_| Error::new(codes::KIND_MISMATCH))?;
    // A ramp by sketch and one that turns keep their shape.
    if !layout.ramp.boundary.is_empty() || layout.ramp.runs.iter().any(|r| r.turn != 0.0) {
        return Err(Error::new(codes::VEHICLE_RAMP_SHAPE));
    }
    let rise = layout.height - layout.top_off();
    let d = vehicle::divide(rise, slope, ends.unwrap_or(ENDS)).ok_or_else(invalid)?;
    let name = defaults::vehicle_ramp_type(&language(ctx));
    let ramp_type = match named(ctx.snapshot(), RAMP_TYPE, name) {
        Ok(id) => id,
        Err(_) => {
            define_ramp_type(
                ctx,
                DefineRampType {
                    type_ref: None,
                    name: Some(name.to_owned()),
                    max_slope: Some(STEEPEST),
                    thickness: None,
                },
            )?
            .type_id
            .0
        }
    };
    edit_ramp(ctx, p.ramp.0, |_, ramp| {
        let landing = ramp.runs.last().map_or(ramp.landing_end, |r| r.landing);
        ramp.ramp_type = Some(ramp_type);
        ramp.width = width.unwrap_or(ramp.width);
        ramp.length = d.end;
        ramp.slope = Some(slope / 2.0);
        ramp.landing_end = 0.0;
        let run = |length, slope, landing| Run {
            turn: 0.0,
            length,
            landing,
            slope: Some(slope),
        };
        ramp.runs = vec![run(d.main, slope, 0.0), run(d.end, slope / 2.0, landing)];
        Ok(())
    })
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Message {
        message_id: "ab-cmd-vehicle-sweep-label",
    };
    let description = Message {
        message_id: "ab-cmd-vehicle-sweep-description",
    };
    registry.register(CommandSpec::new(
        SWEEP,
        label.message_id,
        description.message_id,
        sweep,
    ))?;
    let label = Message {
        message_id: "ab-cmd-ramp-fit-vehicle-label",
    };
    let description = Message {
        message_id: "ab-cmd-ramp-fit-vehicle-description",
    };
    registry.register(CommandSpec::new(
        FIT_RAMP,
        label.message_id,
        description.message_id,
        |ctx: &mut Context<'_>, p: FitRamp| fit(ctx, &p),
    ))
}
