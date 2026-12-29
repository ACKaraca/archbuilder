//! `archbuilder.site.shore` holds back the sides of a pit: bored piles around it, a beam on their
//! heads and, for a deep pit, rows of anchors. The sides of the pit become upright.
//!
//! The depth of the piles under the pit follows from the pressure of dry ground without cohesion
//! by Rankine: a wall that stands free, or one that is held at its top row of anchors. It is a
//! size to start from and no design.

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::FieldPath;
use archbuilder_model::foundation::{Foundation, FoundationKind};
use archbuilder_model::site_region;
use archbuilder_model::structural::{Beam, BeamUsage, LateralJustification, VerticalJustification};
use archbuilder_model::topo::{self, Pad};
use archbuilder_model::types::{self, BEAM, FOUNDATION};
use archbuilder_model::{phase, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::site::{in_range, invalid};
use crate::structural::{ensure_section, next_name};
use crate::structure::{create, ensure_valid, language};
use crate::wall::storey_for;

/// The identifier of the command.
pub const SHORE: &str = "archbuilder.site.shore";

/// The ranges of the parameters, in meters and degrees.
const DIAMETER_RANGE: (f64, f64) = (0.2, 3.0);
const SPACING_RANGE: (f64, f64) = (0.2, 10.0);
const EMBED_RANGE: (f64, f64) = (0.0, 50.0);
const FRICTION_RANGE: (f64, f64) = (15.0, 45.0);
const MAX_ROWS: usize = 12;
/// The most piles and anchors made at once.
const MOST: usize = 1500;
/// A pit without anchors is no deeper than this, in meters.
const FREE: f64 = 4.0;
/// Where the first row of anchors lies under the top, the distance of the rows, and the least
/// height of a row over the bottom of the pit.
const FIRST_ROW: f64 = 1.5;
const ROWS: f64 = 2.5;
const LAST_ROW: f64 = 1.0;
/// The fall of the anchors, the length of the part that holds in the ground, and their section.
const FALL: f64 = 15.0;
const BOND: f64 = 6.0;
const ANCHOR: &str = "CHS114X8";
/// How much deeper than in balance the piles go.
const SAFETY: f64 = 1.2;

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Parameters of `archbuilder.site.shore`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Shore {
    /// The pit; else the selected one, else the deepest.
    #[serde(default)]
    pub pit: Option<IdParam>,
    /// The diameter of the piles in meters; 0.6 when absent.
    #[serde(default)]
    pub diameter: Option<f64>,
    /// The distance of the piles in meters; the diameter and 0.2 when absent.
    #[serde(default)]
    pub spacing: Option<f64>,
    /// How far the piles go under the bottom of the pit in meters; worked out when absent.
    #[serde(default)]
    pub embed: Option<f64>,
    /// The rows of anchors; by the depth of the pit when absent, 0 for none.
    #[serde(default)]
    #[schemars(range(max = 12))]
    pub anchor_rows: Option<usize>,
    /// The angle of friction of the ground in degrees; 30 when absent.
    #[serde(default)]
    pub friction: Option<f64>,
}

/// What `archbuilder.site.shore` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Shored {
    /// The pit, now with upright sides.
    pub pit: IdParam,
    /// The piles, the beams on them and the anchors.
    pub elements: Vec<IdParam>,
    /// How many piles there are.
    pub piles: usize,
    /// The length of a pile in meters.
    pub pile_length: f64,
    /// How far the piles go under the bottom of the pit.
    pub embed: f64,
    /// How many anchors there are.
    pub anchors: usize,
}

/// How far a wall that holds `high` meters of ground goes under the bottom to stand, held at
/// `anchor` meters under its top or free.
fn embed(high: f64, friction: f64, anchor: Option<f64>) -> f64 {
    let half = std::f64::consts::FRAC_PI_4 + friction / 2.0;
    let passive = half.tan().powi(2);
    let active = 1.0 / passive;
    // The moment of what presses less that of what holds, about the anchor or the foot of the
    // wall: it falls from above zero as the wall goes deeper.
    let missing = |d: f64| {
        let whole = high + d;
        match anchor {
            Some(a) => {
                active * whole * whole / 2.0 * (whole * 2.0 / 3.0 - a)
                    - passive * d * d / 2.0 * (high + d * 2.0 / 3.0 - a)
            }
            None => active * whole.powi(3) / 6.0 - passive * d.powi(3) / 6.0,
        }
    };
    let (mut low, mut deep) = (0.0, high * 10.0);
    for _ in 0..60 {
        let middle = f64::midpoint(low, deep);
        if missing(middle) > 0.0 {
            low = middle;
        } else {
            deep = middle;
        }
    }
    deep * SAFETY
}

/// The line `d` outside of the counterclockwise outline `ring`, with its corners.
fn around(ring: &[[f64; 2]], d: f64) -> Option<Vec<[f64; 2]>> {
    let out = site_region::inset(ring, &[-d])?;
    (out.len() >= 3).then_some(out)
}

/// Places at most `spacing` apart along the closed line `ring`, with its corners, each with the
/// direction out of the ring.
fn places(ring: &[[f64; 2]], spacing: f64) -> Vec<([f64; 2], [f64; 2])> {
    let mut out = Vec::new();
    for (k, a) in ring.iter().enumerate() {
        let Some(b) = ring.get((k + 1) % ring.len()) else {
            continue;
        };
        let (u, l) = ([b[0] - a[0], b[1] - a[1]], (b[0] - a[0]).hypot(b[1] - a[1]));
        if l < 1.0e-6 {
            continue;
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "at most the most piles"
        )]
        let count = (l / spacing - 1.0e-6).ceil().clamp(1.0, 2.0 * 1500.0) as u32;
        for i in 0..count {
            let t = f64::from(i) / f64::from(count);
            out.push(([a[0] + u[0] * t, a[1] + u[1] * t], [u[1] / l, -u[0] / l]));
        }
    }
    out
}

fn half_meters(v: f64) -> f64 {
    (v * 2.0 - 1.0e-6).ceil() / 2.0
}

/// The pit to shore.
fn pit_of(ctx: &Context<'_>, given: Option<IdParam>) -> Result<(ObjectId, Pad)> {
    let snapshot = ctx.snapshot();
    let pads = topo::pads(snapshot);
    let find = |id: ObjectId| pads.iter().find(|(p, _)| *p == id).cloned();
    match given {
        Some(IdParam(id)) => find(id).ok_or_else(|| Error::new(codes::KIND_MISMATCH)),
        None => ctx
            .selection()
            .iter()
            .find_map(|id| find(*id))
            .or_else(|| {
                pads.iter()
                    .min_by(|a, b| a.1.elevation.total_cmp(&b.1.elevation))
                    .cloned()
            })
            .ok_or_else(|| Error::new(codes::NOTHING_SELECTED)),
    }
}

/// The highest of the ground as it was along `ring`.
fn top_of(ctx: &Context<'_>, ring: &[[f64; 2]]) -> Option<f64> {
    let ground: Vec<_> = spatial::objects(ctx.snapshot(), types::TERRAIN)
        .iter()
        .filter(|t| !phase::is_demolished(ctx.snapshot(), t.id))
        .filter_map(|t| topo::Terrain::from_values(&t.values)?.surface().ok())
        .flatten()
        .collect();
    places(ring, 1.0)
        .iter()
        .filter_map(|(p, _)| {
            ground
                .iter()
                .find(|g| topo::contains(&g.points, *p))
                .map(|g| g.plane.z(*p))
        })
        .reduce(f64::max)
}

#[allow(clippy::too_many_lines, reason = "one step after the other")]
fn shore(ctx: &mut Context<'_>, p: Shore) -> Result<Shored> {
    let diameter = p.diameter.unwrap_or(0.6);
    let spacing = p.spacing.unwrap_or(diameter + 0.2);
    let friction = p.friction.unwrap_or(30.0);
    in_range(diameter, DIAMETER_RANGE)?;
    in_range(spacing, SPACING_RANGE)?;
    in_range(friction, FRICTION_RANGE)?;
    let friction = friction.to_radians();
    let (id, pad) = pit_of(ctx, p.pit)?;
    let mut ring = pad.boundary.clone();
    if topo::area(&ring) < 0.0 {
        ring.reverse();
    }
    // The piles stand behind the working space.
    let line = around(&ring, pad.space + diameter / 2.0).ok_or_else(invalid)?;
    let top = top_of(ctx, &line).ok_or_else(|| Error::new(codes::NOTHING_SUNK))?;
    let high = top - pad.elevation;
    if high < 0.5 {
        return Err(Error::new(codes::NOTHING_SUNK));
    }
    let mut rows = Vec::new();
    let mut depth = FIRST_ROW;
    let wanted = p
        .anchor_rows
        .unwrap_or(if high > FREE { MAX_ROWS } else { 0 });
    while rows.len() < wanted.min(MAX_ROWS) && (depth <= high - LAST_ROW || rows.is_empty()) {
        rows.push(depth.min(high / 2.0));
        depth += ROWS;
    }
    let under = match p.embed {
        Some(embed) => {
            in_range(embed, EMBED_RANGE)?;
            embed
        }
        None => embed(high, friction, rows.first().copied()),
    };
    let pile_length = half_meters(high + under);
    let piles = places(&line, spacing);
    // An anchor to every second pile.
    let holds: Vec<_> = piles.iter().skip(1).step_by(2).copied().collect();
    if piles.len() + holds.len() * rows.len() > MOST {
        return Err(invalid());
    }
    let storey = storey_for(ctx, None)?;
    let level = spatial::storey_elevation(ctx.snapshot(), &storey);
    let tongue = language(ctx);
    let mut made = Vec::new();
    for (at, _) in &piles {
        let pile = Foundation {
            kind: FoundationKind::Pile,
            at: *at,
            width: diameter,
            length: pile_length,
            top_offset: top - level,
            ..Foundation::default()
        };
        let name = next_name(ctx.txn()?.snapshot(), FOUNDATION, storey.id, &tongue);
        made.push(create(
            ctx,
            FOUNDATION,
            Some(storey.id),
            pile.values(&name),
        )?);
    }
    let heads = ensure_section(
        ctx,
        &format!("{:.0}X50", ((diameter + 0.1) * 100.0).min(99.0)),
    )?;
    let member = |section, start, end, z: [f64; 2], justify_z| Beam {
        start,
        end,
        start_z: z[0] - level,
        end_z: z[1] - level,
        rotation: 0.0,
        justify_z,
        justify_y: LateralJustification::Center,
        start_extension: 0.0,
        end_extension: 0.0,
        usage: BeamUsage::Shoring,
        section,
        cut_back: false,
        bend: 0.0,
        holes: Vec::new(),
        kinks: Vec::new(),
    };
    let mut members: Vec<Beam> = line
        .iter()
        .zip(line.iter().cycle().skip(1))
        .map(|(a, b)| member(heads, *a, *b, [top; 2], VerticalJustification::Top))
        .collect();
    let mut anchors = 0;
    if !rows.is_empty() {
        let section = ensure_section(ctx, ANCHOR)?;
        let (fall, run) = FALL.to_radians().sin_cos();
        for depth in &rows {
            // Past the ground that would slide, then the part that holds.
            let slides =
                (pile_length - depth) * (std::f64::consts::FRAC_PI_4 - friction / 2.0).tan() / run;
            let long = half_meters(slides + BOND);
            for (at, out) in &holds {
                let end = [at[0] + out[0] * run * long, at[1] + out[1] * run * long];
                let z = [top - depth, top - depth - fall * long];
                members.push(member(section, *at, end, z, VerticalJustification::Center));
                anchors += 1;
            }
        }
    }
    for beam in members {
        if !beam.sizes_ok() {
            return Err(invalid());
        }
        let name = next_name(ctx.txn()?.snapshot(), BEAM, storey.id, &tongue);
        made.push(create(ctx, BEAM, Some(storey.id), beam.values(&name))?);
    }
    // The piles hold the sides upright.
    for field in ["batter", "bench_height"] {
        let value = Some(match field {
            "batter" => arc_doc::Value::F64(0.0),
            _ => types::length(0.0),
        });
        ctx.txn()?.modify(id, FieldPath::new(field), value)?;
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(made.clone());
    Ok(Shored {
        pit: IdParam(id),
        elements: made.into_iter().map(IdParam).collect(),
        piles: piles.len(),
        pile_length,
        embed: pile_length - high,
        anchors,
    })
}

/// Registers the command.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        SHORE,
        Msg {
            message_id: "ab-cmd-shore-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-shore-description",
        }
        .message_id,
        shore,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_free_wall_goes_deeper_than_an_anchored_one() {
        let friction = 30.0_f64.to_radians();
        // By hand: the third root of Kp / Ka is that of 9, so d = h / 1.08.
        let free = embed(4.0, friction, None);
        assert!(
            (free - 1.2 * 4.0 / (9.0_f64.cbrt() - 1.0)).abs() < 0.01,
            "{free}"
        );
        let held = embed(4.0, friction, Some(1.5));
        assert!(held < free / 2.0 && held > 0.5, "{held}");
        assert!(embed(4.0, 35.0_f64.to_radians(), None) < free);
    }

    #[test]
    fn piles_stand_at_the_corners_and_between_them() {
        let ring = [[0.0, 0.0], [4.0, 0.0], [4.0, 2.0], [0.0, 2.0]];
        let line = around(&ring, 0.5);
        assert!(line.is_some_and(|l| (topo::area(&l) - 15.0).abs() < 1.0e-6));
        let all = places(&ring, 1.0);
        assert_eq!(all.len(), 12);
        assert_eq!(all.first(), Some(&([0.0, 0.0], [0.0, -1.0])));
    }
}
