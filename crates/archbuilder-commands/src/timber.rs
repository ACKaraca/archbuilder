//! Frames of roofs, walls and floors ([`archbuilder_model::timber`]): `archbuilder.frame.set` gives
//! roofs their rafters, purlins and posts, walls their studs, plates and headers and floors their
//! joists, slab units or profiled sheets, or lays an existing frame out again.

use arc_base::{Dimension, Error, ObjectId, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use arc_doc::{FieldPath, Object, Value};
use archbuilder_model::framing::{BeamSystem, MAX_CROSS, MAX_POINTS, SpacingRule};
use archbuilder_model::mass::Mass;
use archbuilder_model::timber::{self, Rules};
use archbuilder_model::types::{self, BEAM_SYSTEM, FLOOR, MASS, ROOF, WALL, beam_system as b};
use archbuilder_model::wall::Wall;
use archbuilder_model::{defaults, floor, roof, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::structural::ensure_section;
use crate::structure::{create, ensure_valid, language};

/// Identifier of the command that frames roofs, walls and floors.
pub const SET_FRAME: &str = "archbuilder.frame.set";

/// The section of rafters without one.
pub const RAFTER: &str = "T50x150";
/// The section of ridge, hip and valley beams and purlins without one.
pub const PURLIN: &str = "T100x150";
/// The section of joists under a floor without one.
pub const JOIST: &str = "T50x200";
/// The section of slab units under a floor without one.
pub const UNIT: &str = "HC200x1200";
/// The section of posts without one.
pub const POST: &str = "T100x100";

/// The section of the members under the panels of a mass without one.
pub const MULLION: &str = "T80x160";

struct Message {
    message_id: &'static str,
}

/// Parameters of `archbuilder.frame.set`: how the members of a frame lie. What is absent is as in
/// a new frame.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetFrame {
    /// The roofs, walls, floors and masses; the selected ones when absent.
    #[serde(default)]
    pub hosts: Option<Vec<IdParam>>,
    /// The most the rafters or studs stand apart, center to center; 0.6 m when absent.
    #[serde(default)]
    pub spacing: Option<QuantityParam>,
    /// The section of the rafters or studs: a name or a designation such as `T50x150` (timber)
    /// or `C100x50x1.5` (cold-formed steel), in millimeters. A floor with `tight` takes slab units
    /// (`HC200x1200`) or profiled sheets (`TR55x915x0.8x183`).
    #[serde(default)]
    pub section: Option<String>,
    /// The section of the beams and purlins of a roof, or of the plates of a wall.
    #[serde(default)]
    pub second_section: Option<String>,
    /// The section of the posts of a roof, or of the headers of a wall.
    #[serde(default)]
    pub third_section: Option<String>,
    /// A roof or floor: how far the tops of the members lie below its underside; below zero they
    /// lie in it.
    #[serde(default)]
    pub offset: Option<QuantityParam>,
    /// A roof: the most the purlins lie apart along the slope; none when absent.
    #[serde(default)]
    pub purlins: Option<QuantityParam>,
    /// A roof: the most the posts under the purlins stand apart; none when absent.
    #[serde(default)]
    pub posts: Option<QuantityParam>,
    /// A wall: the plates on the studs, 1 to 3; 2 when absent.
    #[serde(default)]
    pub plates: Option<u32>,
    /// A wall: the most the rows of noggings lie apart; none when absent.
    #[serde(default)]
    pub noggings: Option<QuantityParam>,
    /// A floor: lays the members side by side.
    #[serde(default)]
    pub tight: bool,
    /// A floor: the direction of the members; the short way when absent.
    #[serde(default)]
    pub angle: Option<QuantityParam>,
    /// A floor: the longest a member is made; longer ones are cut into even parts.
    #[serde(default)]
    pub longest: Option<QuantityParam>,
    /// Takes the frames away instead.
    #[serde(default)]
    pub remove: bool,
}

/// What `archbuilder.frame.set` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SetFrameResult {
    /// The frames, one for each roof, wall or floor; none when they were taken away.
    pub frames: Vec<IdParam>,
    /// The members of all of them.
    pub members: usize,
}

fn invalid() -> Error {
    Error::new(PARAMS_INVALID)
}

/// The refusal of a roof or wall without a frame: a leaning wall, one with a drawn outline, or one
/// that takes too many members.
fn none(host: &Object) -> Error {
    let name = types::text(&host.values, 0).unwrap_or_default();
    Error::new(crate::error::codes::NO_FRAME).with_arg("name", name.to_owned())
}

fn hosts(ctx: &Context<'_>, given: Option<&Vec<IdParam>>) -> Result<Vec<ObjectId>> {
    let is = |id: &ObjectId| {
        matches!(
            spatial::type_of(ctx.snapshot(), *id).as_deref(),
            Some(ROOF | WALL | FLOOR | MASS)
        )
    };
    let ids: Vec<ObjectId> = match given {
        Some(ids) if ids.iter().all(|i| is(&i.0)) => ids.iter().map(|i| i.0).collect(),
        Some(_) => return Err(invalid()),
        // A selected frame stands for what it carries.
        None => ctx
            .selection()
            .iter()
            .filter_map(|id| {
                let object = spatial::get(ctx.snapshot(), *id)?;
                Some(timber::of(&object.values).map_or(*id, |(host, _)| host))
            })
            .filter(is)
            .collect(),
    };
    if ids.is_empty() {
        return Err(Error::new(crate::error::codes::NOTHING_SELECTED));
    }
    Ok(ids)
}

/// The outline of the roof or wall in plan, which stands for the frame where no member is drawn,
/// and the designations of the sections it takes without any.
fn outline(ctx: &Context<'_>, host: &Object, tight: bool) -> Option<(Vec<[f64; 2]>, [String; 3])> {
    if spatial::type_of(ctx.snapshot(), host.id).as_deref() == Some(ROOF) {
        let surface = roof::Derived::of(ctx.snapshot(), host).ok()?.surface;
        return Some((surface.outline, [RAFTER, PURLIN, POST].map(str::to_owned)));
    }
    if spatial::type_of(ctx.snapshot(), host.id).as_deref() == Some(FLOOR) {
        let slab = floor::Derived::of(ctx.snapshot(), host)?;
        let outline = slab
            .boundary
            .flattened(floor::FLAT_CHORD)
            .into_iter()
            .next()?;
        let joist = if tight { UNIT } else { JOIST };
        return Some((outline, [joist; 3].map(str::to_owned)));
    }
    if spatial::type_of(ctx.snapshot(), host.id).as_deref() == Some(MASS) {
        let mass = Mass::from_values(&host.values).filter(|m| !m.void)?;
        return Some((mass.points, [MULLION; 3].map(str::to_owned)));
    }
    let wall = Wall::of(ctx.snapshot(), host)?;
    let (low, high) = wall.core_extent();
    // As deep as the core of the wall, but no deeper than studs are cut.
    let deep = ((high - low) * 1000.0).round().clamp(40.0, 300.0);
    let stud = format!("T50x{deep:.0}");
    let sections = [stud.clone(), stud, format!("T{deep:.0}x200")];
    Some((wall.plain_footprint().to_vec(), sections))
}

#[allow(clippy::too_many_lines, reason = "one step per value")]
fn set_frame(ctx: &mut Context<'_>, p: SetFrame) -> Result<SetFrameResult> {
    let hosts = hosts(ctx, p.hosts.as_ref())?;
    if p.remove {
        for host in hosts {
            if let Some(frame) = timber::frame_of(ctx.txn()?.snapshot(), host) {
                ctx.txn()?.delete(frame.id)?;
            }
        }
        ensure_valid(ctx)?;
        return Ok(SetFrameResult {
            frames: Vec::new(),
            members: 0,
        });
    }
    let usual = Rules::default();
    let meters = |q: Option<&QuantityParam>| -> Result<Option<f64>> {
        q.map(|q| crate::length(ctx, q).map(|q| q.value()))
            .transpose()
    };
    let rules = Rules {
        spacing: meters(p.spacing.as_ref())?.unwrap_or(usual.spacing),
        offset: meters(p.offset.as_ref())?.unwrap_or(usual.offset),
        purlins: meters(p.purlins.as_ref())?,
        posts: meters(p.posts.as_ref())?,
        plates: p.plates.unwrap_or(usual.plates),
        noggings: meters(p.noggings.as_ref())?,
        tight: p.tight,
        angle: p
            .angle
            .as_ref()
            .map(|q| ctx.quantity(q, Dimension::ANGLE).map(|q| q.value()))
            .transpose()?,
        longest: meters(p.longest.as_ref())?,
    };
    if !rules.valid() {
        return Err(invalid());
    }
    let given = [p.section, p.second_section, p.third_section];
    let mut frames = Vec::with_capacity(hosts.len());
    for host in hosts {
        let host = spatial::get(ctx.txn()?.snapshot(), host).ok_or_else(invalid)?;
        let storey = host.header.owner.ok_or_else(invalid)?;
        // The members of a mass lie under the joints of its panels when nothing else is said.
        let panels = Mass::from_values(&host.values)
            .filter(|_| spatial::type_of(ctx.snapshot(), host.id).as_deref() == Some(MASS))
            .and_then(|m| m.panels);
        let mut rules = rules.clone();
        if let Some(panels) = panels {
            if p.spacing.is_none() {
                rules.spacing = panels.width;
            }
            rules.purlins = rules.purlins.or(Some(panels.height));
            if p.offset.is_none() {
                rules.offset = panels.depth;
            }
        }
        let text = serde_json::to_string(&rules).map_err(|_| invalid())?;
        let (mut points, usual) = outline(ctx, &host, rules.tight).ok_or_else(|| none(&host))?;
        points.truncate(MAX_POINTS);
        let mut sections = Vec::with_capacity(3);
        for (given, usual) in given.iter().zip(usual) {
            sections.push(ensure_section(ctx, given.as_deref().unwrap_or(&usual))?);
        }
        let id = if let Some(frame) = timber::frame_of(ctx.txn()?.snapshot(), host.id) {
            frame.id
        } else {
            let system = BeamSystem {
                points,
                direction: 0.0,
                rule: SpacingRule::Distance,
                spacing: rules.spacing.max(0.1),
                count: 1,
                z: 0.0,
                section: sections[0],
                both_ways: false,
            };
            let of = types::text(&host.values, 0).unwrap_or_default();
            let name = defaults::frame(&language(ctx), of);
            create(ctx, BEAM_SYSTEM, Some(storey), system.values(&name))?
        };
        let fields = [
            ("section", Some(Value::Reference(sections[0])), b::SECTION),
            ("host", Some(Value::Reference(host.id)), b::HOST),
            ("frame", Some(Value::String(text.clone())), b::FRAME),
            (
                "second_section",
                Some(Value::Reference(sections[1])),
                b::SECOND_SECTION,
            ),
            (
                "third_section",
                Some(Value::Reference(sections[2])),
                b::THIRD_SECTION,
            ),
        ];
        for (name, value, slot) in fields {
            let now = spatial::get(ctx.txn()?.snapshot(), id);
            if now.is_none_or(|o| o.values.get(slot) != Some(&value)) {
                ctx.txn()?.modify(id, FieldPath::new(name), value)?;
            }
        }
        frames.push((id, host));
    }
    let mut members = 0;
    for (id, host) in &frames {
        let snapshot = ctx.txn()?.snapshot();
        let made = spatial::get(snapshot, *id).map_or(0, |o| timber::pieces(snapshot, &o).len());
        if made == 0 || made >= MAX_CROSS {
            return Err(none(host));
        }
        members += made;
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(frames.iter().map(|(id, _)| *id).collect());
    Ok(SetFrameResult {
        frames: frames.iter().map(|(id, _)| IdParam(*id)).collect(),
        members,
    })
}

/// Registers the command of this module.
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Message {
        message_id: "ab-cmd-frame-set-label",
    };
    let description = Message {
        message_id: "ab-cmd-frame-set-description",
    };
    registry.register(CommandSpec::new(
        SET_FRAME,
        label.message_id,
        description.message_id,
        set_frame,
    ))
}
