//! Rows of seats ([`archbuilder_model::seating`]): `archbuilder.seating.plan` works the heights of
//! the rows out from the lines of sight, and `archbuilder.seating.place` builds the rows with the
//! steps of their aisles and sets the seats on them.

use arc_base::{Error, ObjectId, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use archbuilder_model::seating::{self, Kind, Plan, Wanted};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use std::collections::BTreeMap;

use crate::error::codes;
use crate::family_project::{LoadLibrary, load_library};
use crate::fire_water::{against, place as put};
use crate::structure::{ensure_valid, language};

/// The identifier of the query that works the rows out.
pub const SEATING_PLAN: &str = "archbuilder.seating.plan";
/// The identifier of the command that builds the rows.
pub const SEATING_PLACE: &str = "archbuilder.seating.place";

/// The thickness of the slab of a stand that is open below, in meters.
const SLAB: f64 = 0.15;
/// The most seats placed at once.
const MOST: usize = 5000;

type P = [f64; 2];

/// What the rows are for.
#[derive(Debug, Default, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum KindParam {
    /// An auditorium.
    #[default]
    Hall,
    /// The stand of a sports ground.
    Stand,
}

/// What is asked of the rows. What is left out is usual for the kind.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct RowsParams {
    /// `hall` or `stand`; a hall when absent.
    pub kind: Option<KindParam>,
    /// The length of the front row, in meters.
    pub width: Option<f64>,
    /// The number of rows.
    pub rows: Option<usize>,
    /// The depth of a row, in meters.
    pub row_depth: Option<f64>,
    /// How far the point to be seen lies in front of the eyes of the first row, in meters.
    pub distance: Option<f64>,
    /// How high the point to be seen lies above the storey's level, in meters.
    pub focus: Option<f64>,
    /// How far a line of sight passes over the eyes in front, in meters.
    pub clearance: Option<f64>,
    /// How high the first row lies above the storey's level, in meters.
    pub first_level: Option<f64>,
    /// The width of an aisle, in meters.
    pub aisle: Option<f64>,
    /// The most seats between two aisles.
    pub between: Option<usize>,
    /// Whether an aisle runs along both ends of the rows.
    pub end_aisles: Option<bool>,
}

impl RowsParams {
    fn wanted(&self, width: Option<f64>) -> Result<Wanted> {
        let d = Wanted::of(match self.kind.unwrap_or_default() {
            KindParam::Hall => Kind::Hall,
            KindParam::Stand => Kind::Stand,
        });
        let wanted = Wanted {
            kind: d.kind,
            width: width.or(self.width).unwrap_or(d.width),
            rows: self.rows.unwrap_or(d.rows),
            depth: self.row_depth.unwrap_or(d.depth),
            distance: self.distance.unwrap_or(d.distance),
            focus: self.focus.unwrap_or(d.focus),
            clearance: self.clearance.unwrap_or(d.clearance),
            first: self.first_level.unwrap_or(d.first),
            aisle: self.aisle.unwrap_or(d.aisle),
            between: self.between.unwrap_or(d.between),
            ends: self.end_aisles.unwrap_or(d.ends),
        };
        if wanted.valid() {
            Ok(wanted)
        } else {
            Err(Error::new(PARAMS_INVALID))
        }
    }
}

/// Parameters of `archbuilder.seating.place`. The rows follow the line from `start` to `end` and
/// rise on its left.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlaceSeating {
    /// One end of the front edge of the first row, in meters.
    pub start: P,
    /// The other end.
    pub end: P,
    /// The storey; else the storey of the selection, else the lowest storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// Whether the rows rise on the right of the line.
    #[serde(default)]
    pub flip: bool,
    /// Whether the rows are a slab open below; solid when absent.
    #[serde(default)]
    pub open_below: bool,
    /// Whether guards stand at the sides, behind the last row and before a raised first row.
    #[serde(default)]
    pub guards: bool,
    /// What is asked of the rows; their length is that of the line.
    #[serde(default)]
    pub seating: Option<RowsParams>,
}

/// What the commands return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SeatingReport {
    /// The height of each row above the level, in meters.
    pub levels: Vec<f64>,
    /// The least distance of a line of sight over the eyes in front, in meters.
    pub clearance: Option<f64>,
    /// The seats.
    pub seats: usize,
    /// The places for wheelchairs in the first row.
    pub wheelchairs: usize,
    /// The aisles.
    pub aisles: usize,
    /// The steepest rake, in degrees.
    pub rake: f64,
    /// The free depth to pass a row, in meters.
    pub passage: f64,
    /// How long everyone takes to leave along the aisles toward one end, in minutes.
    pub leaving: f64,
    /// `too_steep`, `passage_narrow` or `no_seats`.
    pub findings: Vec<&'static str>,
    /// The body of the rows and the seats placed.
    pub placed: Vec<IdParam>,
}

impl From<&Plan> for SeatingReport {
    fn from(p: &Plan) -> Self {
        Self {
            levels: p.levels.clone(),
            clearance: p.clearances.iter().copied().reduce(f64::min),
            seats: p.seats.len(),
            wheelchairs: p.wheelchairs.len(),
            aisles: p.aisles.len(),
            rake: p.rake,
            passage: p.passage,
            leaving: p.leaving,
            findings: p.findings.iter().map(|f| f.name()).collect(),
            placed: Vec::new(),
        }
    }
}

fn place(ctx: &mut Context<'_>, p: PlaceSeating) -> Result<SeatingReport> {
    let storey = crate::wall::storey_for(ctx, p.storey)?.id;
    // The rows rise on the left of `along`.
    let (from, to) = if p.flip {
        (p.end, p.start)
    } else {
        (p.start, p.end)
    };
    let long = (to[0] - from[0]).hypot(to[1] - from[1]);
    let wanted = p.seating.unwrap_or_default().wanted(Some(long))?;
    let plan = seating::plan(&wanted);
    if plan.seats.is_empty() || plan.seats.len() > MOST {
        return Err(Error::new(PARAMS_INVALID));
    }
    let along = [(to[0] - from[0]) / long, (to[1] - from[1]) / long];
    let left = [-along[1], along[0]];
    let mut report = SeatingReport::from(&plan);
    let outline = |aisle| {
        seating::outline(
            &plan.levels,
            wanted.depth,
            p.open_below.then_some(SLAB),
            aisle,
        )
    };
    let (rows, steps) = (outline(false), outline(true));
    if !rows.is_empty() {
        let parts = [(&plan.blocks, &rows), (&plan.aisles, &steps)];
        let bodies: Vec<([f64; 2], Vec<P>)> = parts
            .into_iter()
            .flat_map(|(spans, outline)| spans.iter().map(|s| (*s, outline.clone())))
            .collect();
        let name = name(ctx, wanted.kind);
        let body = crate::in_place::beside(ctx, (storey, 0.0), (from, along), &bodies, name)?;
        report.placed.push(IdParam(body));
    }
    if p.guards {
        let bodies = seating::guards(&wanted, &plan.levels);
        let base = if language(ctx).starts_with("tr") {
            "Tribün korkuluğu"
        } else {
            "Stand guard"
        };
        let name = free(ctx, base);
        let body = crate::in_place::beside(ctx, (storey, 0.0), (from, along), &bodies, name)?;
        report.placed.push(IdParam(body));
    }
    let library = LoadLibrary {
        category: None,
        families: vec![wanted.kind.family().to_owned()],
    };
    let seat = load_library(ctx, library)?
        .families
        .first()
        .and_then(|f| Some(f.types.first()?.id.0))
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let [w, d] = wanted.kind.seat();
    for (row, u) in &plan.seats {
        let level = plan.levels.get(*row).copied().unwrap_or(0.0);
        // The back of a seat stands at the back of its row.
        let v = wanted.depth * f64::from(u32::try_from(row + 1).unwrap_or(u32::MAX)) - 0.02;
        let at = [0, 1].map(|i| from[i] + along[i] * u + left[i] * v);
        let (middle, turn) = against(at, left.map(|n| -n), d);
        let id = put(
            ctx,
            storey,
            seat,
            (middle, turn, level),
            [w, d],
            BTreeMap::new(),
        )?;
        report.placed.push(IdParam(id));
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(report.placed.iter().map(|p| p.0).collect::<Vec<ObjectId>>());
    Ok(report)
}

/// The name of the body: the first free one.
fn name(ctx: &Context<'_>, kind: Kind) -> String {
    let base = match (kind, language(ctx).starts_with("tr")) {
        (Kind::Hall, false) => "Raked floor",
        (Kind::Hall, true) => "Kademeli zemin",
        (Kind::Stand, false) => "Stand",
        (Kind::Stand, true) => "Tribün",
    };
    free(ctx, base)
}

fn free(ctx: &Context<'_>, base: &str) -> String {
    let families = archbuilder_model::family::loaded::families(ctx.snapshot());
    (1..=u32::MAX)
        .map(|n| format!("{base} {n}"))
        .find(|n| families.iter().all(|f| f.name != *n))
        .unwrap_or_else(|| base.to_owned())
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
        message_id: "ab-cmd-seating-plan-label",
    };
    let description = Msg {
        message_id: "ab-cmd-seating-plan-description",
    };
    registry.register(
        CommandSpec::new(
            SEATING_PLAN,
            label.message_id,
            description.message_id,
            |_: &mut Context<'_>, p: RowsParams| {
                Ok(SeatingReport::from(&seating::plan(&p.wanted(None)?)))
            },
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    let label = Msg {
        message_id: "ab-cmd-seating-place-label",
    };
    let description = Msg {
        message_id: "ab-cmd-seating-place-description",
    };
    registry.register(CommandSpec::new(
        SEATING_PLACE,
        label.message_id,
        description.message_id,
        place,
    ))
}
