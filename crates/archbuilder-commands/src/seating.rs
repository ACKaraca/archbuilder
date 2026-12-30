//! Rows of seats ([`archbuilder_model::seating`]): `archbuilder.seating.plan` works the heights of
//! the rows out from the lines of sight, and `archbuilder.seating.place` builds the rows with the
//! steps of their aisles and sets the seats on them.

use arc_base::{Error, ObjectId, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use archbuilder_model::bend::Bend;
use archbuilder_model::seating::{self, Kind, Plan, Wanted};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use std::collections::BTreeMap;

use crate::error::codes;
use crate::family_project::{LoadLibrary, load_library};
use crate::fire_water::{against, place as put};
use crate::in_place::carried;
use crate::structure::{ensure_valid, language};

/// The identifier of the query that works the rows out.
pub const SEATING_PLAN: &str = "archbuilder.seating.plan";
/// The identifier of the command that builds the rows.
pub const SEATING_PLACE: &str = "archbuilder.seating.place";

/// The thickness of the slab of a stand that is open below, in meters.
const SLAB: f64 = 0.15;
/// The most steps in one body.
const MOST_FORMS: usize = 200;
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
    /// The radius of the front row around the stage, in meters; 0, which it is when absent, for
    /// straight rows.
    pub curve: Option<f64>,
    /// The number of exit tunnels through the rows, each at an aisle; none when absent.
    pub tunnels: Option<usize>,
    /// The free width of a tunnel, in meters.
    pub tunnel_width: Option<f64>,
    /// The row the tunnels come out at, from 2 on; the first row is 1.
    pub tunnel_row: Option<usize>,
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
            curve: self.curve.unwrap_or(d.curve),
            tunnels: self.tunnels.unwrap_or(d.tunnels),
            tunnel: self.tunnel_width.unwrap_or(d.tunnel),
            tunnel_row: self
                .tunnel_row
                .map_or(d.tunnel_row, |row| row.saturating_sub(1)),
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
    /// What is asked of the rows; their length is that of the line, or of the part of a circle
    /// over it.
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
    /// The exit tunnels.
    pub tunnels: usize,
    /// The steepest rake, in degrees.
    pub rake: f64,
    /// The free depth to pass a row, in meters.
    pub passage: f64,
    /// How long everyone takes to leave, in minutes: through the tunnels, or without any along the
    /// aisles toward one end.
    pub leaving: f64,
    /// `too_steep`, `passage_narrow`, `no_seats` or `no_tunnel`.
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
            tunnels: p.tunnels.len(),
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
    let asked = p.seating.unwrap_or_default();
    // The stage and the middle of the circle lie on the right.
    let line = Bend::new(from, to, asked.curve.unwrap_or(0.0).max(0.0))
        .ok_or_else(|| Error::new(PARAMS_INVALID))?;
    let long = line.length();
    let wanted = asked.wanted(Some(long))?;
    let plan = seating::plan(&wanted);
    if plan.seats.is_empty() || plan.seats.len() > MOST {
        return Err(Error::new(PARAMS_INVALID));
    }
    let curved = wanted.curve > 0.0;
    let along = line.at(0.0).1;
    let mut report = SeatingReport::from(&plan);
    let bodies = seating::bodies(&wanted, &plan, p.open_below.then_some(SLAB), !curved);
    // The aisles of curved rows go straight up, as wide at the back as in front.
    let steps = seating::treads(&wanted, &plan, curved);
    if curved {
        let mut ways: Vec<(Vec<P>, Vec<P>)> = bodies
            .into_iter()
            .map(|([a, b], outline)| (line.way(a, b, 0.0), outline))
            .collect();
        if !ways.is_empty() {
            let name = name(ctx, wanted.kind);
            let body = carried(ctx, (storey, 0.0), from, &ways, name)?;
            report.placed.push(IdParam(body));
        }
        ways = steps
            .iter()
            .map(|t| {
                let (m, along) = line.at(t.middle);
                let half = wanted.aisle / 2.0;
                let ends = [-half, half].map(|u| [m[0] + along[0] * u, m[1] + along[1] * u]);
                (ends.to_vec(), step_outline(t))
            })
            .collect();
        let base = turkish_or(ctx, "Tribün basamakları", "Aisle steps");
        for some in ways.chunks(MOST_FORMS) {
            let name = free(ctx, base);
            let body = carried(ctx, (storey, 0.0), from, some, name)?;
            report.placed.push(IdParam(body));
        }
    } else if !bodies.is_empty() {
        let half = wanted.aisle / 2.0;
        let steps = steps
            .iter()
            .map(|t| ([t.middle - half, t.middle + half], step_outline(t)));
        let bodies: Vec<([f64; 2], Vec<P>)> = bodies.into_iter().chain(steps).collect();
        let name = name(ctx, wanted.kind);
        let body = crate::in_place::beside(ctx, (storey, 0.0), (from, along), &bodies, name)?;
        report.placed.push(IdParam(body));
    }
    if p.guards {
        let bodies = seating::guards(&wanted, &plan.levels);
        let base = turkish_or(ctx, "Tribün korkuluğu", "Stand guard");
        let name = free(ctx, base);
        let bodies: Vec<(Vec<P>, Vec<P>)> = bodies
            .into_iter()
            .map(|([a, b], outline)| (beside_line(&line, long, a, b), outline))
            .collect();
        let body = carried(ctx, (storey, 0.0), from, &bodies, name)?;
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
        let v =
            wanted.depth * f64::from(u32::try_from(row + 1).unwrap_or(u32::MAX)) - seating::BEHIND;
        let (on, along) = line.at(*u);
        let left = [-along[1], along[0]];
        let at = [0, 1].map(|i| on[i] + left[i] * v);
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

/// The outline of a step that lies on a row.
fn step_outline(t: &seating::Tread) -> Vec<P> {
    let (v, z) = (t.v, t.z);
    vec![[v[0], z[0]], [v[1], z[0]], [v[1], z[1]], [v[0], z[1]]]
}

/// The way of a guard from `a` to `b`: along the whole line, or beside one of its ends.
fn beside_line(line: &Bend, long: f64, a: f64, b: f64) -> Vec<P> {
    let whole = line.way(0.0, long, 0.0);
    let ends = match whole.as_slice() {
        [p, q, ..] if b <= 0.0 => (*p, *p, *q, 0.0),
        [.., p, q] if a >= long => (*q, *p, *q, long),
        _ => return whole,
    };
    // Square to the end of the rows, which is square to their last straight piece.
    let (at, p, q, zero) = ends;
    let d = [q[0] - p[0], q[1] - p[1]];
    let n = d[0].hypot(d[1]);
    [a, b]
        .map(|u| [0, 1].map(|i| at[i] + d[i] / n * (u - zero)))
        .to_vec()
}

fn turkish_or(ctx: &Context<'_>, tr: &'static str, en: &'static str) -> &'static str {
    if language(ctx).starts_with("tr") {
        tr
    } else {
        en
    }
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
