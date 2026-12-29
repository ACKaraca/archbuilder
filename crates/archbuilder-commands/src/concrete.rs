//! Concrete construction: retaining walls, capitals and drop panels of columns, the ribs of a
//! ribbed or waffle slab, lintels over the openings of walls and holes through beams.

use arc_base::{Error, ObjectId, Result};
use arc_command::prompt::{Accept, PointDims, PromptSequence, PromptStep};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use arc_doc::{FieldPath, Value};
use archbuilder_model::bodies::State;
use archbuilder_model::foundation::{self, Foundation, FoundationKind};
use archbuilder_model::framing::{BeamSystem, SpacingRule};
use archbuilder_model::insert::{self, Insert};
use archbuilder_model::structural::{
    self, Beam, BeamUsage, Column, Hole, LateralJustification, VerticalJustification,
};
use archbuilder_model::types::{self, BEAM, BEAM_SYSTEM, COLUMN, FLOOR, FOUNDATION};
use archbuilder_model::wall::Wall;
use archbuilder_model::{floor, spatial};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::structural::{MembersCreated, ensure_section, next_name};
use crate::structure::{create, ensure_valid, expect, language};
use crate::wall::storey_for;

/// The identifier of the command that builds a retaining wall.
pub const RETAINING_WALL_CREATE: &str = "archbuilder.retaining_wall.create";
/// The identifier of the command that widens columns under the slab.
pub const COLUMN_CAPITAL: &str = "archbuilder.column.capital";
/// The identifier of the command that puts ribs under a floor.
pub const FLOOR_RIBS: &str = "archbuilder.floor.ribs";
/// The identifier of the command that puts lintels over openings.
pub const LINTEL_CREATE: &str = "archbuilder.lintel.create";
/// The identifier of the command that makes a hole through a beam.
pub const BEAM_HOLE: &str = "archbuilder.beam.hole";

/// The most elements one call works on.
const MAX_MADE: usize = 2000;
/// How near a point must be to a beam in plan, in meters.
const REACH: f64 = 1.0;
/// The least height of a lintel, in meters.
const LEAST_LINTEL: f64 = 0.05;
/// The mark of a beam a command made over an opening: the places of two lintels that are one.
const SAME: f64 = 1.0e-3;

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

fn nothing() -> Error {
    Error::new(crate::error::codes::NOTHING_SELECTED)
}

fn meters(ctx: &Context<'_>, q: Option<&QuantityParam>, default: f64) -> Result<f64> {
    q.map_or(Ok(default), |q| crate::length(ctx, q).map(|q| q.value()))
}

/// The concrete section of `width` by `depth`, made when the project has none of its name.
fn rectangle(ctx: &mut Context<'_>, width: f64, depth: f64) -> Result<ObjectId> {
    // A designation is in centimeters below a meter and in millimeters from there.
    let unit = if width.max(depth) < 1.0 {
        100.0
    } else {
        1000.0
    };
    let n = |v: f64| insert::rounded(v * unit, 1);
    ensure_section(ctx, &format!("{}x{}", n(width), n(depth)))
}

/// The elements `given` names, else the selected ones, of the types `kinds`.
fn chosen(ctx: &Context<'_>, given: Option<Vec<IdParam>>, kinds: &[&str]) -> Result<Vec<ObjectId>> {
    let is = |id: &ObjectId| {
        spatial::type_of(ctx.snapshot(), *id).is_some_and(|k| kinds.contains(&k.as_str()))
    };
    let ids: Vec<ObjectId> = match given {
        Some(list) => {
            let ids: Vec<ObjectId> = list.into_iter().map(|IdParam(id)| id).collect();
            if !ids.iter().all(is) {
                return Err(Error::new(crate::error::codes::KIND_MISMATCH));
            }
            ids
        }
        None => ctx.selection().iter().copied().filter(is).collect(),
    };
    if ids.len() > MAX_MADE {
        return Err(invalid());
    }
    Ok(ids)
}

fn done(ctx: &mut Context<'_>, ids: Vec<ObjectId>) -> Result<MembersCreated> {
    ensure_valid(ctx)?;
    Ok(MembersCreated {
        members: ids.into_iter().map(IdParam).collect(),
    })
}

/// Parameters of `archbuilder.retaining_wall.create`. A size that is not given follows from the
/// height.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateRetainingWall {
    /// The start, `[x, y]` in meters.
    #[serde(default)]
    pub start: Option<[f64; 2]>,
    /// The end.
    #[serde(default)]
    pub end: Option<[f64; 2]>,
    /// The path, instead of `start` and `end`; the front is on its left.
    #[serde(default)]
    pub points: Option<Vec<[f64; 2]>>,
    /// The storey; else the lowest one or that of the selection.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The height of the stem; 3 m.
    #[serde(default)]
    pub height: Option<QuantityParam>,
    /// The width of the base; 0.6 of the height.
    #[serde(default)]
    pub width: Option<QuantityParam>,
    /// The thickness of the base; a tenth of the height, at least 0.3 m.
    #[serde(default)]
    pub thickness: Option<QuantityParam>,
    /// The thickness of the stem at its top; 0.25 m.
    #[serde(default)]
    pub stem_top: Option<QuantityParam>,
    /// The thickness of the stem at the base; a tenth of the height, at least that of the top.
    #[serde(default)]
    pub stem_bottom: Option<QuantityParam>,
    /// How far the base reaches in front of the stem; 0.15 of the height.
    #[serde(default)]
    pub toe: Option<QuantityParam>,
    /// The top of the base above the storey's level.
    #[serde(default)]
    pub top_offset: Option<QuantityParam>,
}

fn retaining_wall(ctx: &mut Context<'_>, p: CreateRetainingWall) -> Result<MembersCreated> {
    let path = match (p.points, p.start, p.end) {
        (Some(points), None, None) => points,
        (None, Some(start), Some(end)) => vec![start, end],
        _ => return Err(invalid()),
    };
    let storey = storey_for(ctx, p.storey)?.id;
    let height = meters(ctx, p.height.as_ref(), 3.0)?;
    let stem_top = meters(ctx, p.stem_top.as_ref(), 0.25)?;
    let wall = Foundation {
        kind: FoundationKind::RetainingWall,
        at: path.first().copied().ok_or_else(invalid)?,
        path,
        length: height,
        width: meters(ctx, p.width.as_ref(), (0.6 * height).max(0.8))?,
        thickness: meters(ctx, p.thickness.as_ref(), (0.1 * height).max(0.3))?,
        stem_top,
        stem_bottom: meters(ctx, p.stem_bottom.as_ref(), (0.1 * height).max(stem_top))?,
        toe: meters(ctx, p.toe.as_ref(), 0.15 * height)?,
        top_offset: meters(ctx, p.top_offset.as_ref(), 0.0)?,
        ..Foundation::default()
    };
    if !wall.sizes_ok() {
        return Err(invalid());
    }
    let name = next_name(ctx.snapshot(), FOUNDATION, storey, &language(ctx));
    let id = create(ctx, FOUNDATION, Some(storey), wall.values(&name))?;
    write(
        ctx,
        id,
        &[
            ("stem_top", wall.stem_top),
            ("stem_bottom", wall.stem_bottom),
            ("toe", wall.toe),
        ],
    )?;
    ctx.set_selection_after(vec![id]);
    done(ctx, vec![id])
}

fn write(ctx: &mut Context<'_>, id: ObjectId, fields: &[(&str, f64)]) -> Result<()> {
    for (field, length) in fields {
        ctx.txn()?
            .modify(id, FieldPath::new(*field), Some(types::length(*length)))?;
    }
    Ok(())
}

/// Parameters of `archbuilder.column.capital`. Without any size the columns get a capital twice as
/// wide as they are, at 45 degrees.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetCapital {
    /// The columns; else the selected ones.
    #[serde(default)]
    pub columns: Option<Vec<IdParam>>,
    /// The larger side of the capital at its top; 0 takes it off.
    #[serde(default)]
    pub size: Option<QuantityParam>,
    /// The height of the capital.
    #[serde(default)]
    pub depth: Option<QuantityParam>,
    /// The side of the square drop panel over it; 0 takes it off.
    #[serde(default)]
    pub drop_size: Option<QuantityParam>,
    /// The thickness of the drop panel; 0.15 m.
    #[serde(default)]
    pub drop_depth: Option<QuantityParam>,
}

fn capital(ctx: &mut Context<'_>, p: SetCapital) -> Result<MembersCreated> {
    let ids = chosen(ctx, p.columns, &[COLUMN])?;
    if ids.is_empty() {
        return Err(nothing());
    }
    let usual = p.size.is_none() && p.drop_size.is_none();
    for id in &ids {
        let object = expect(ctx.snapshot(), *id, COLUMN)?;
        let column = Column::from_values(&object.values)
            .filter(|c| !c.leans())
            .ok_or_else(invalid)?;
        let side = structural::section(ctx.snapshot(), column.section)
            .map(|s| s.width.max(s.depth))
            .ok_or_else(invalid)?;
        let mut parts = Vec::new();
        if usual || p.size.is_some() {
            let size = meters(ctx, p.size.as_ref(), 2.0 * side)?;
            let depth = meters(ctx, p.depth.as_ref(), ((size - side) / 2.0).max(0.05))?;
            // A capital narrower than its column would be none.
            if size > 0.0 && size < side {
                return Err(invalid());
            }
            parts.push((["capital_size", "capital_depth"], size, depth));
        }
        if p.drop_size.is_some() {
            let size = meters(ctx, p.drop_size.as_ref(), 0.0)?;
            let depth = meters(ctx, p.drop_depth.as_ref(), 0.15)?;
            parts.push((["drop_size", "drop_depth"], size, depth));
        }
        for (fields, size, depth) in parts {
            let range = structural::CAPITAL_RANGE;
            let ok = |v: f64| (range.0..=range.1).contains(&v);
            if size != 0.0 && !(ok(size) && ok(depth)) {
                return Err(invalid());
            }
            for (field, v) in fields.into_iter().zip([size, depth]) {
                let value = (size != 0.0).then(|| types::length(v));
                ctx.txn()?.modify(*id, FieldPath::new(field), value)?;
            }
        }
        // A capital a column has no room for would not show.
        let object = expect(ctx.txn()?.snapshot(), *id, COLUMN)?;
        let made = Column::from_values(&object.values).ok_or_else(invalid)?;
        let body = structural::plain_body(ctx.txn()?.snapshot(), &object).ok_or_else(invalid)?;
        if made.capital.height() > 0.0 && !body.shaped {
            return Err(invalid());
        }
    }
    done(ctx, ids)
}

/// Parameters of `archbuilder.floor.ribs`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateRibs {
    /// The floors; else the selected ones.
    #[serde(default)]
    pub floors: Option<Vec<IdParam>>,
    /// The distance between the middles of the ribs; 0.7 m.
    #[serde(default)]
    pub spacing: Option<QuantityParam>,
    /// The width of a rib; 0.15 m.
    #[serde(default)]
    pub width: Option<QuantityParam>,
    /// The depth of a rib below the slab; 0.3 m.
    #[serde(default)]
    pub depth: Option<QuantityParam>,
    /// Whether ribs run in both directions, as in a waffle slab.
    #[serde(default)]
    pub both_ways: Option<bool>,
}

fn ribs(ctx: &mut Context<'_>, p: CreateRibs) -> Result<MembersCreated> {
    let ids = chosen(ctx, p.floors, &[FLOOR])?;
    if ids.is_empty() {
        return Err(nothing());
    }
    let spacing = meters(ctx, p.spacing.as_ref(), 0.7)?;
    let width = meters(ctx, p.width.as_ref(), 0.15)?;
    let depth = meters(ctx, p.depth.as_ref(), 0.3)?;
    if spacing <= width {
        return Err(invalid());
    }
    let section = rectangle(ctx, width, depth)?;
    let tongue = language(ctx);
    let mut made = Vec::with_capacity(ids.len());
    for id in ids {
        let object = expect(ctx.snapshot(), id, FLOOR)?;
        let storey = object.header.owner.ok_or_else(invalid)?;
        let slab = floor::Derived::of(ctx.snapshot(), &object)
            .filter(|d| !d.sloped())
            .ok_or_else(invalid)?;
        let level = structural::level_of(ctx.snapshot(), &object).ok_or_else(invalid)?;
        // shortcut: the ribs pass under an opening of the slab; cut them when beam systems keep
        // holes.
        let points = slab
            .boundary
            .flattened(floor::FLAT_CHORD)
            .into_iter()
            .next()
            .ok_or_else(invalid)?;
        let span = |k: usize| {
            let (lo, hi) = points.iter().fold((f64::MAX, f64::MIN), |(lo, hi), q| {
                (lo.min(q[k]), hi.max(q[k]))
            });
            hi - lo
        };
        let system = BeamSystem {
            // Ribs carry over the short way.
            direction: if span(0) > span(1) {
                std::f64::consts::FRAC_PI_2
            } else {
                0.0
            },
            points,
            rule: SpacingRule::Distance,
            spacing,
            count: 1,
            z: slab.z_range().0 - level,
            section,
            both_ways: p.both_ways.unwrap_or(false),
        };
        if !system.sizes_ok() {
            return Err(invalid());
        }
        let name = next_name(ctx.txn()?.snapshot(), BEAM_SYSTEM, storey, &tongue);
        let id = create(ctx, BEAM_SYSTEM, Some(storey), system.values(&name))?;
        if system.both_ways {
            ctx.txn()?
                .modify(id, FieldPath::new("both_ways"), Some(Value::Bool(true)))?;
        }
        made.push(id);
    }
    ctx.set_selection_after(made.clone());
    done(ctx, made)
}

/// Parameters of `archbuilder.lintel.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateLintels {
    /// The doors, windows and openings; else the selected ones, else all of the storey.
    #[serde(default)]
    pub openings: Option<Vec<IdParam>>,
    /// The storey, when no opening is named or selected.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The height of the lintel; 0.2 m. Less where the wall ends sooner.
    #[serde(default)]
    pub depth: Option<QuantityParam>,
    /// How far it rests on the wall at each side; 0.2 m.
    #[serde(default)]
    pub bearing: Option<QuantityParam>,
}

fn lintels(ctx: &mut Context<'_>, p: CreateLintels) -> Result<MembersCreated> {
    let kinds = [
        types::DOOR,
        types::WINDOW,
        types::WALL_OPENING,
        types::FAMILY_INSERT,
    ];
    let given = p.openings.is_some();
    let mut ids = chosen(ctx, p.openings, &kinds)?;
    if ids.is_empty() && !given {
        let storey = storey_for(ctx, p.storey)?.id;
        ids = spatial::children(ctx.snapshot(), types::WALL, storey)
            .iter()
            .flat_map(|w| insert::hosted(ctx.snapshot(), w.id))
            .map(|(o, _)| o.id)
            .take(MAX_MADE)
            .collect();
    }
    let depth = meters(ctx, p.depth.as_ref(), 0.2)?;
    let bearing = meters(ctx, p.bearing.as_ref(), 0.2)?;
    if !(LEAST_LINTEL..=5.0).contains(&depth) || !(0.0..=2.0).contains(&bearing) {
        return Err(invalid());
    }
    let snapshot = ctx.snapshot().clone();
    let there: Vec<Beam> = spatial::objects(&snapshot, BEAM)
        .iter()
        .filter_map(|o| Beam::from_values(&o.values))
        .filter(|b| b.usage == BeamUsage::Lintel)
        .collect();
    let tongue = language(ctx);
    let mut made = Vec::new();
    for id in ids {
        let Some((host, storey, mut beam)) = over(&snapshot, id, bearing) else {
            continue;
        };
        let same = |b: &Beam| {
            [(b.start, beam.start), (b.end, beam.end)]
                .iter()
                .all(|(p, q)| (p[0] - q[0]).hypot(p[1] - q[1]) < SAME)
                && (b.start_z - beam.start_z).abs() < SAME
        };
        if there.iter().any(same) {
            continue;
        }
        beam.section = rectangle(ctx, host.1, depth.min(host.2))?;
        if !beam.sizes_ok() {
            return Err(invalid());
        }
        let name = next_name(ctx.txn()?.snapshot(), BEAM, storey, &tongue);
        let lintel = create(ctx, BEAM, Some(storey), beam.values(&name))?;
        // The lintel takes its space from the wall it rests in, so no volume counts twice.
        crate::bodies::set_state(ctx, lintel, host.0, State::Joined)?;
        made.push(lintel);
    }
    if made.is_empty() {
        return Err(nothing());
    }
    ctx.set_selection_after(made.clone());
    done(ctx, made)
}

/// The wall of the opening `id` with its thickness and the height left above the opening, its
/// storey and the lintel on its head; `None` in a curved or leaning wall and where the head is
/// near the wall's top.
pub(crate) fn over(
    snapshot: &arc_doc::Snapshot,
    id: ObjectId,
    bearing: f64,
) -> Option<((ObjectId, f64, f64), ObjectId, Beam)> {
    let object = spatial::get(snapshot, id)?;
    let opening = Insert::of(snapshot, &object)?;
    let host = spatial::get(snapshot, object.header.owner?)?;
    let wall = Wall::from_values(&host.values)
        .filter(|w| w.bulge == 0.0 && w.lean == [0.0, 0.0])
        .filter(|w| w.height - opening.top() >= LEAST_LINTEL)?;
    let [a, b] = foundation::middle_line(&wall);
    let length = (b[0] - a[0]).hypot(b[1] - a[1]);
    let (lo, hi) = opening.extent();
    let at = |d: f64| {
        // It ends with its wall.
        let t = d.clamp(0.0, length) / length;
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
    };
    let z = wall.base_offset + opening.top();
    let beam = Beam {
        start: at(lo - bearing),
        end: at(hi + bearing),
        start_z: z,
        end_z: z,
        rotation: 0.0,
        justify_z: VerticalJustification::Bottom,
        justify_y: LateralJustification::Center,
        start_extension: 0.0,
        end_extension: 0.0,
        usage: BeamUsage::Lintel,
        section: id,
        cut_back: false,
        bend: 0.0,
        holes: Vec::new(),
        kinks: Vec::new(),
    };
    let room = wall.height - opening.top();
    Some(((host.id, wall.thickness, room), host.header.owner?, beam))
}

/// Parameters of `archbuilder.beam.hole`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MakeHole {
    /// Where the hole is, `[x, y]` in meters: it goes through the beam nearest to it.
    #[serde(default)]
    pub at: Option<[f64; 2]>,
    /// The beam; else the nearest of the storey.
    #[serde(default)]
    pub beam: Option<IdParam>,
    /// The storey the beam is looked for in.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The width, or the diameter of a round hole; a third of the beam's depth.
    #[serde(default)]
    pub width: Option<QuantityParam>,
    /// The height; without one the hole is round.
    #[serde(default)]
    pub height: Option<QuantityParam>,
    /// The height of its middle above the middle of the beam.
    #[serde(default)]
    pub up: Option<QuantityParam>,
    /// Takes every hole of the beam (else of the selected beams) away instead.
    #[serde(default)]
    pub remove: Option<bool>,
}

/// The distance of `p` from the plan line of `beam`, and how far along the beam's axis its foot is.
fn foot(beam: &Beam, p: [f64; 2]) -> Option<(f64, f64)> {
    let d = [beam.end[0] - beam.start[0], beam.end[1] - beam.start[1]];
    let plan = d[0].hypot(d[1]);
    if plan < SAME {
        return None;
    }
    let v = [p[0] - beam.start[0], p[1] - beam.start[1]];
    let t = ((v[0] * d[0] + v[1] * d[1]) / (plan * plan)).clamp(0.0, 1.0);
    let away = (v[0] - d[0] * t).hypot(v[1] - d[1] * t);
    Some((away, t * beam.axis_length()))
}

fn hole(ctx: &mut Context<'_>, p: MakeHole) -> Result<MembersCreated> {
    if p.remove == Some(true) {
        let ids = chosen(ctx, p.beam.map(|b| vec![b]), &[BEAM])?;
        if ids.is_empty() {
            return Err(nothing());
        }
        for id in &ids {
            ctx.txn()?.modify(*id, FieldPath::new("holes"), None)?;
        }
        return done(ctx, ids);
    }
    let at = p.at.ok_or_else(invalid)?;
    let ids: Vec<ObjectId> = match p.beam {
        Some(beam) => chosen(ctx, Some(vec![beam]), &[BEAM])?,
        None => {
            let storey = storey_for(ctx, p.storey)?.id;
            let beams = spatial::children(ctx.snapshot(), BEAM, storey);
            beams.iter().map(|o| o.id).collect()
        }
    };
    let nearest = ids
        .into_iter()
        .filter_map(|id| {
            let object = spatial::get(ctx.snapshot(), id)?;
            let (away, along) = foot(&Beam::from_values(&object.values)?, at)?;
            (away <= REACH).then_some((away, along, object))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let Some((_, along, object)) = nearest else {
        return Err(nothing());
    };
    let mut beam = Beam::from_values(&object.values).ok_or_else(invalid)?;
    let depth = structural::section(ctx.snapshot(), beam.section)
        .map(|s| s.depth)
        .ok_or_else(invalid)?;
    let width = meters(
        ctx,
        p.width.as_ref(),
        insert::rounded(depth / 3.0, 2).max(0.02),
    )?;
    let made = Hole {
        along,
        up: meters(ctx, p.up.as_ref(), 0.0)?,
        width,
        height: meters(ctx, p.height.as_ref(), width)?,
        round: p.height.is_none(),
    };
    let range = structural::HOLE_RANGE;
    let ok = |v: f64| (range.0..=range.1).contains(&v);
    if beam.holes.len() >= structural::MAX_HOLES
        || !ok(made.width)
        || !ok(made.height)
        || !structural::takes_hole(ctx.snapshot(), &object, &made)
    {
        return Err(Error::new(crate::error::codes::HOLE_OUTSIDE));
    }
    beam.holes.push(made);
    let value = structural::holes_value(&beam.holes);
    ctx.txn()?
        .modify(object.id, FieldPath::new("holes"), value)?;
    done(ctx, vec![object.id])
}

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

fn point(param: &'static str, message: &Msg) -> PromptStep {
    PromptStep::new(
        param,
        message.message_id,
        Accept::Point {
            dims: PointDims::Two,
        },
    )
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let text = |m: Msg| m.message_id;
    registry.register(
        CommandSpec::new(
            RETAINING_WALL_CREATE,
            text(Msg {
                message_id: "ab-cmd-retaining-wall-create-label",
            }),
            text(Msg {
                message_id: "ab-cmd-retaining-wall-create-description",
            }),
            retaining_wall,
        )
        .with_prompts(
            PromptSequence::new()
                .step(point(
                    "start",
                    &Msg {
                        message_id: "ab-prompt-retaining-wall-start",
                    },
                ))
                .step(point(
                    "end",
                    &Msg {
                        message_id: "ab-prompt-retaining-wall-end",
                    },
                )),
        ),
    )?;
    registry.register(CommandSpec::new(
        COLUMN_CAPITAL,
        text(Msg {
            message_id: "ab-cmd-column-capital-label",
        }),
        text(Msg {
            message_id: "ab-cmd-column-capital-description",
        }),
        capital,
    ))?;
    registry.register(CommandSpec::new(
        FLOOR_RIBS,
        text(Msg {
            message_id: "ab-cmd-floor-ribs-label",
        }),
        text(Msg {
            message_id: "ab-cmd-floor-ribs-description",
        }),
        ribs,
    ))?;
    registry.register(CommandSpec::new(
        LINTEL_CREATE,
        text(Msg {
            message_id: "ab-cmd-lintel-create-label",
        }),
        text(Msg {
            message_id: "ab-cmd-lintel-create-description",
        }),
        lintels,
    ))?;
    registry.register(
        CommandSpec::new(
            BEAM_HOLE,
            text(Msg {
                message_id: "ab-cmd-beam-hole-label",
            }),
            text(Msg {
                message_id: "ab-cmd-beam-hole-description",
            }),
            hole,
        )
        .with_prompts(PromptSequence::new().step(point(
            "at",
            &Msg {
                message_id: "ab-prompt-beam-hole-at",
            },
        ))),
    )
}
