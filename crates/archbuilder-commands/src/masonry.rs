//! Masonry buildings ([`archbuilder_model::masonry`]): `archbuilder.masonry.check` holds the
//! bearing walls against the earthquake code, and `archbuilder.masonry.place_ties` puts the upright
//! ties and the bond beams of concrete that are missing.

use arc_base::{Error, ObjectId, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{
    CommandSpec, Context, IdParam, Permission, QuantityParam, Registry, UndoBehavior,
};
use archbuilder_model::bodies::State;
use archbuilder_model::masonry::{self, Build, Options, TIE, Unit};
use archbuilder_model::types::{STOREY, WALL};
use archbuilder_model::{spatial, wall::Wall};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::structural::{BeamParams, ColumnParams, create_beam, create_column};
use crate::structure::expect;

/// Identifier of the check.
pub const CHECK: &str = "archbuilder.masonry.check";
/// Identifier of the command that places ties and bond beams.
pub const PLACE: &str = "archbuilder.masonry.place_ties";

struct Message {
    message_id: &'static str,
}

/// Parameters of `archbuilder.masonry.check`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckMasonry {
    /// `plain`, `confined` (with ties of concrete, default) or `reinforced`.
    #[serde(default)]
    pub build: Option<String>,
    /// Whether the earthquake design class is 3 or 4 instead of 1 or 2.
    #[serde(default)]
    pub mild: bool,
    /// `brick` (default), `hollow_brick`, `concrete`, `aerated` or `stone`: what the walls are
    /// laid of.
    #[serde(default)]
    pub unit: Option<String>,
    /// The strength of a unit against pressure in MPa, instead of that of `unit`.
    #[serde(default)]
    pub unit_strength: Option<f64>,
    /// The characteristic strength of the wall against pressure in MPa, instead of that of `unit`.
    #[serde(default)]
    pub wall_strength: Option<f64>,
    /// Its characteristic strength against shear without a load in MPa, instead of that of `unit`.
    #[serde(default)]
    pub shear_strength: Option<f64>,
}

/// One line of the check.
#[derive(Debug, Serialize, JsonSchema)]
pub struct MasonryRow {
    /// The wall, floor or storey.
    pub element: IdParam,
    /// Its name.
    pub name: String,
    /// What is checked: `height`, `shear_x`, `shear_y` and `load` (parts of what the walls take),
    /// `thickness`, `slender`, `free_length`, `opening`, `openings` (a part of the length),
    /// `corner`, `between`, `crossing`, `ties` (the missing ones), `bond_beam` (the part of the
    /// wall with one), `slab`, `ratio_x` or `ratio_y` (meters of wall for a square meter). Lengths
    /// in meters.
    pub kind: String,
    /// What there is.
    pub value: f64,
    /// What it is held against.
    pub limit: f64,
    /// Whether it holds.
    pub holds: bool,
}

/// What `archbuilder.masonry.check` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct MasonryReport {
    /// The bearing walls of masonry.
    pub walls: usize,
    /// The lines, those that do not hold first.
    pub rows: Vec<MasonryRow>,
    /// The upright ties that are missing.
    pub ties: usize,
    /// The walls without a bond beam.
    pub bond_beams: usize,
}

fn options(p: &CheckMasonry) -> Result<Options> {
    let invalid = || Error::new(PARAMS_INVALID);
    let build = match p.build.as_deref() {
        None => Build::default(),
        Some(name) => *(Build::ALL.iter())
            .find(|b| b.name() == name)
            .ok_or_else(invalid)?,
    };
    let unit = match p.unit.as_deref() {
        None => Unit::default(),
        Some(name) => *(Unit::ALL.iter())
            .find(|u| u.name() == name)
            .ok_or_else(invalid)?,
    };
    let mut o = Options {
        build,
        mild: p.mild,
        ..Options::default()
    }
    .laid_of(unit);
    for (given, value, most) in [
        (p.unit_strength, &mut o.unit, 100.0),
        (p.wall_strength, &mut o.wall, 50.0),
        (p.shear_strength, &mut o.shear, 5.0),
    ] {
        match given {
            None => {}
            Some(v) if v > 0.01 && v <= most => *value = v * 1.0e6,
            Some(_) => return Err(invalid()),
        }
    }
    Ok(o)
}

fn check(ctx: &Context<'_>, p: &CheckMasonry) -> Result<MasonryReport> {
    let found = masonry::check(ctx.snapshot(), &options(p)?);
    Ok(MasonryReport {
        walls: found.walls,
        rows: (found.rows.into_iter())
            .map(|r| MasonryRow {
                element: IdParam(r.of),
                name: r.name,
                kind: r.kind.name().to_owned(),
                value: r.value,
                limit: r.limit,
                holds: r.holds,
            })
            .collect(),
        ties: found.ties.len(),
        bond_beams: found.bonds.len(),
    })
}

/// Parameters of `archbuilder.masonry.place_ties`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlaceTies {
    /// The storey; every storey when absent.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// Whether the upright ties are placed; true when absent.
    #[serde(default)]
    pub ties: Option<bool>,
    /// Whether the bond beams are placed; true when absent.
    #[serde(default)]
    pub bond_beams: Option<bool>,
}

/// What `archbuilder.masonry.place_ties` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct TiesPlaced {
    /// The new columns.
    pub ties: Vec<IdParam>,
    /// The new beams.
    pub bond_beams: Vec<IdParam>,
}

/// The designation of a section `thickness` by [`TIE`].
fn section(thickness: f64) -> String {
    format!("{:.0}x{:.0}", thickness * 1.0e3, TIE * 1.0e3)
}

/// Lets the member `id` pass through the walls of `storey` that `touches` says it is in.
fn through(
    ctx: &mut Context<'_>,
    id: ObjectId,
    storey: ObjectId,
    touches: impl Fn(&Wall) -> bool,
) -> Result<()> {
    let walls: Vec<ObjectId> = spatial::children(ctx.snapshot(), WALL, storey)
        .iter()
        .filter(|o| Wall::of(ctx.snapshot(), o).is_some_and(|w| touches(&w)))
        .map(|o| o.id)
        .collect();
    for wall in walls {
        if crate::bodies::refusal(ctx.snapshot(), crate::bodies::BODY_JOIN_COMMAND, id, wall)
            .is_none()
        {
            crate::bodies::set_state(ctx, id, wall, State::Joined)?;
        }
    }
    Ok(())
}

fn place(ctx: &mut Context<'_>, p: &PlaceTies) -> Result<TiesPlaced> {
    if let Some(IdParam(id)) = p.storey {
        expect(ctx.snapshot(), id, STOREY)?;
    }
    let wanted = |s: ObjectId| p.storey.as_ref().is_none_or(|IdParam(id)| *id == s);
    let options = Options {
        build: Build::Confined,
        ..Options::default()
    };
    let found = masonry::check(ctx.snapshot(), &options);
    let number = |v: f64| Some(QuantityParam::Si(v));
    let (mut ties, mut beams) = (Vec::new(), Vec::new());
    for t in found.ties.iter().filter(|t| wanted(t.storey)) {
        if p.ties == Some(false) {
            break;
        }
        let made = create_column(
            ctx,
            ColumnParams {
                at: Some(t.at),
                storey: Some(IdParam(t.storey)),
                section: Some(section(t.thickness)),
                // The longer side runs along the wall.
                rotation: number(t.turn + std::f64::consts::FRAC_PI_2),
                base_offset: number(t.foot),
                height: number(t.height),
                ..ColumnParams::default()
            },
        )?;
        through(ctx, made.member.0, t.storey, |w| {
            w.nearest(t.at).2.abs() < w.thickness / 2.0 + 0.1
        })?;
        ties.push(made.member);
    }
    for b in found.bonds.iter().filter(|b| wanted(b.storey)) {
        if p.bond_beams == Some(false) {
            break;
        }
        let made = create_beam(
            ctx,
            BeamParams {
                start: Some(b.ends[0]),
                end: Some(b.ends[1]),
                storey: Some(IdParam(b.storey)),
                section: Some(section(b.thickness)),
                z: number(b.top),
                usage: Some("tie".to_owned()),
                cut_back: Some(false),
                ..BeamParams::default()
            },
            false,
        )?;
        let wall = b.wall;
        let own = spatial::get(ctx.snapshot(), wall).and_then(|o| Wall::of(ctx.snapshot(), &o));
        through(ctx, made.member.0, b.storey, |w| Some(w) == own.as_ref())?;
        beams.push(made.member);
    }
    ctx.set_selection_after(ties.iter().chain(&beams).map(|IdParam(id)| *id).collect());
    Ok(TiesPlaced {
        ties,
        bond_beams: beams,
    })
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Message {
        message_id: "ab-cmd-masonry-check-label",
    };
    let description = Message {
        message_id: "ab-cmd-masonry-check-description",
    };
    registry.register(
        CommandSpec::new(
            CHECK,
            label.message_id,
            description.message_id,
            |ctx: &mut Context<'_>, p: CheckMasonry| check(ctx, &p),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    let label = Message {
        message_id: "ab-cmd-masonry-place-ties-label",
    };
    let description = Message {
        message_id: "ab-cmd-masonry-place-ties-description",
    };
    registry.register(CommandSpec::new(
        PLACE,
        label.message_id,
        description.message_id,
        |ctx: &mut Context<'_>, p: PlaceTies| place(ctx, &p),
    ))
}
