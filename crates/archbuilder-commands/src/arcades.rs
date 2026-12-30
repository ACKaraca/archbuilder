//! Arcades and surrounds: `archbuilder.arcade.create` builds a row of columns with arches
//! ([`archbuilder_model::arcade`]) along a line, `archbuilder.arcade.change` gives it another
//! design, and `archbuilder.insert.surround` puts a surround around doors and windows
//! ([`archbuilder_model::surround`]) or takes it away. `archbuilder.insert.arch` gives doors and
//! windows an arched top.

use std::collections::BTreeMap;
use std::sync::Arc;

use arc_base::{Error, ObjectId, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::{FieldPath, Object, Snapshot, Value};
use archbuilder_model::arcade::{Arcade, Arch, Part};
use archbuilder_model::family::def::{Axis, Definition, FormDef, ProfileDef, origin_key};
use archbuilder_model::family::loaded::{self, Component, FamilyType, Loaded};
use archbuilder_model::insert::RISE_RANGE;
use archbuilder_model::surround::{Faces, Surround, Top};
use archbuilder_model::types::{self, DOOR, WINDOW};
use archbuilder_model::{element_type, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::family_project::{CommitFamily, commit};
use crate::fire_water::place as put;
use crate::hearth::{free_name, prism};
use crate::in_place::{empty, form, load, profile, turkish, vertices};
use crate::structure::ensure_valid;

/// The identifier of the command that builds an arcade.
pub const ARCADE_CREATE: &str = "archbuilder.arcade.create";
/// The identifier of the command that changes an arcade.
pub const ARCADE_CHANGE: &str = "archbuilder.arcade.change";
/// The identifier of the command that gives doors and windows a surround.
pub const SURROUND: &str = "archbuilder.insert.surround";
/// The identifier of the command that gives doors and windows an arched top.
pub const ARCH: &str = "archbuilder.insert.arch";

/// What the source of a family of an arcade begins with.
const SOURCE: &str = "arcade ";

type P = [f64; 2];

/// How the arches are formed.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ArchParam {
    /// Half circles.
    Round,
    /// Flat parts of a circle.
    Segment,
    /// Two parts of a circle that meet in a point.
    Pointed,
    /// Straight beams.
    Flat,
}

/// The design of an arcade. What is left out stays, or is usual.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ArcadeParams {
    /// The arches, up to 40.
    pub bays: Option<usize>,
    /// How they are formed.
    pub arch: Option<ArchParam>,
    /// Whether the columns are round with a base and a capital.
    pub round: Option<bool>,
    /// The width of the columns and the depth of the arches, in meters.
    pub size: Option<f64>,
    /// The height at which the arches begin, in meters.
    pub spring: Option<f64>,
    /// The masonry over the arches, in meters.
    pub crown: Option<f64>,
    /// The depth of a flat roof behind it, in meters; 0 for none.
    pub cover: Option<f64>,
    /// The radius of the circle the columns stand on, in meters, whose middle is on the open side,
    /// or on the side of the roof when negative; 0 for a straight one.
    pub curve: Option<f64>,
}

impl ArcadeParams {
    fn on(&self, old: &Arcade, length: f64) -> Result<Arcade> {
        let new = Arcade {
            length,
            bays: self.bays.unwrap_or(old.bays),
            arch: self.arch.map_or(old.arch, |a| match a {
                ArchParam::Round => Arch::Round,
                ArchParam::Segment => Arch::Segment,
                ArchParam::Pointed => Arch::Pointed,
                ArchParam::Flat => Arch::Flat,
            }),
            round: self.round.unwrap_or(old.round),
            size: self.size.unwrap_or(old.size),
            spring: self.spring.unwrap_or(old.spring),
            crown: self.crown.unwrap_or(old.crown),
            cover: self.cover.unwrap_or(old.cover),
            curve: self.curve.unwrap_or(old.curve),
        };
        if new.valid() {
            Ok(new)
        } else {
            Err(Error::new(codes::ARCADE_INVALID))
        }
    }
}

/// Parameters of `archbuilder.arcade.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateArcade {
    /// The middle of the first column, in meters.
    pub start: P,
    /// The middle of the last column.
    pub end: P,
    /// The storey; else the storey of the selection, else the lowest storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// Whether the roof lies on the right of the line; on the left without it.
    #[serde(default)]
    pub flip: bool,
    /// The design.
    #[serde(default)]
    pub design: ArcadeParams,
}

/// Parameters of `archbuilder.arcade.change`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ChangeArcade {
    /// The arcade; else the selected one.
    pub component: Option<IdParam>,
    /// What changes.
    pub design: ArcadeParams,
}

/// What the commands for arcades return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ArcadeDone {
    /// The arcade.
    pub component: IdParam,
    /// Its height in meters, without the roof.
    pub height: f64,
}

/// What stands over the head of a surround.
#[derive(Debug, Clone, Copy, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TopParam {
    /// Nothing.
    #[default]
    Plain,
    /// A ledge.
    Cornice,
    /// A ledge with a low gable on it.
    Pediment,
}

/// The faces of the wall a surround is on.
#[derive(Debug, Clone, Copy, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FacesParam {
    /// The exterior face.
    #[default]
    Outside,
    /// The interior face.
    Inside,
    /// Both faces.
    Both,
}

/// Parameters of `archbuilder.insert.surround`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SurroundParams {
    /// The doors and windows; else those of the selection.
    pub objects: Option<Vec<IdParam>>,
    /// Takes the surrounds away.
    pub remove: bool,
    /// Every door and window of the types of the given ones as well.
    pub same_type: bool,
    /// The width of the jambs and the head in meters; 0.12 without it.
    pub width: Option<f64>,
    /// How far it stands out in meters; 0.03 without it.
    pub depth: Option<f64>,
    /// What stands over the head.
    pub top: TopParam,
    /// Whether a window has a sill; it has one without it.
    pub sill: Option<bool>,
    /// Whether the head has a keystone.
    pub keystone: bool,
    /// The faces it is on.
    pub faces: FacesParam,
}

/// Parameters of `archbuilder.insert.arch`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ArchParams {
    /// The doors and windows; else those of the selection.
    pub objects: Option<Vec<IdParam>>,
    /// Every door and window of the types of the given ones as well.
    pub same_type: bool,
    /// How far the top rises over its ends in meters; half a circle without it, 0 for a straight
    /// top. The height of the door or window stays.
    pub rise: Option<f64>,
}

/// What `archbuilder.insert.surround` and `archbuilder.insert.arch` return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SurroundDone {
    /// The doors and windows that changed.
    pub changed: Vec<IdParam>,
}

fn read(family: &Loaded) -> Option<Arcade> {
    let def = family.definition().ok()?;
    let text = def.header.source.strip_prefix(SOURCE)?;
    serde_json::from_str::<Arcade>(text)
        .ok()
        .filter(Arcade::valid)
}

fn family_of(snapshot: &Snapshot, id: ObjectId) -> Option<Loaded> {
    let component = Component::of(&*spatial::get(snapshot, id)?)?;
    let ty = FamilyType::of(&*spatial::get(snapshot, component.family_type)?)?;
    Loaded::of(&*spatial::get(snapshot, ty.family)?)
}

/// The design of the component `id`, when it is an arcade.
#[must_use]
pub fn arcade_of(snapshot: &Snapshot, id: ObjectId) -> Option<Arcade> {
    read(&family_of(snapshot, id)?)
}

fn shape(arcade: &Arcade, def: &mut Definition) -> Result<()> {
    let text = serde_json::to_string(arcade).map_err(|_| Error::new(PARAMS_INVALID))?;
    def.header.source = format!("{SOURCE}{text}");
    def.profiles.clear();
    def.forms.clear();
    def.planes.clear();
    for body in arcade.bodies() {
        let slot = match body.part {
            Part::Column => "Columns",
            Part::Wall => "Masonry",
            Part::Roof => "Slab",
        };
        let Some((foot, along)) = body.stands else {
            prism(def, body.outline, body.span, slot);
            continue;
        };
        let k = def.forms.len() + 1;
        let key = format!("outline{k}");
        // It is carried back; what is on the right of that way is along the arcade.
        def.profiles
            .push(profile(key.clone(), Axis::X, body.outline));
        let back = body
            .span
            .map(|d| [foot[0] - along[1] * d, foot[1] + along[0] * d]);
        let path = format!("path{k}");
        def.profiles.push(ProfileDef {
            open: true,
            vertices: vertices(back.to_vec(), None),
            ..profile(path.clone(), Axis::Z, Vec::new())
        });
        def.forms.push(FormDef {
            path: Some(path),
            material: slot.to_owned(),
            ..form(format!("body{k}"), key, origin_key(Axis::Z))
        });
    }
    Ok(())
}

fn create(ctx: &mut Context<'_>, p: CreateArcade) -> Result<ArcadeDone> {
    let storey = crate::wall::storey_for(ctx, p.storey)?.id;
    // The roof lies on the left of the way from one to the other.
    let (from, to) = if p.flip {
        (p.end, p.start)
    } else {
        (p.start, p.end)
    };
    let way = [to[0] - from[0], to[1] - from[1]];
    let length = way[0].hypot(way[1]);
    let arcade = p.design.on(&Arcade::default(), length)?;
    let word = if turkish(ctx) {
        "Kemer sırası"
    } else {
        "Arcade"
    };
    let name = free_name(ctx.snapshot(), word);
    let mut def = empty(ctx, None, name)?;
    shape(&arcade, &mut def)?;
    let (_, kind) = load(ctx, &def)?;
    let along = way.map(|v| v / length);
    let [w, d] = arcade.plan();
    let back = (d - arcade.size) / 2.0;
    let middle = [
        f64::midpoint(from[0], to[0]) - along[1] * back,
        f64::midpoint(from[1], to[1]) + along[0] * back,
    ];
    let turn = along[1].atan2(along[0]);
    let id = put(
        ctx,
        storey,
        kind,
        (middle, turn, 0.0),
        [w, d],
        BTreeMap::new(),
    )?;
    ensure_valid(ctx)?;
    ctx.set_selection_after(vec![id]);
    Ok(ArcadeDone {
        component: IdParam(id),
        height: arcade.height(),
    })
}

fn change(ctx: &mut Context<'_>, p: ChangeArcade) -> Result<ArcadeDone> {
    let snapshot = ctx.snapshot().clone();
    let ids: Vec<ObjectId> = match p.component {
        Some(IdParam(id)) => vec![id],
        None => ctx.selection().to_vec(),
    };
    let found = ids.iter().find_map(|id| {
        let family = family_of(&snapshot, *id)?;
        let old = read(&family)?;
        Some((*id, family, old))
    });
    let (id, family, old) = found.ok_or_else(|| Error::new(codes::NO_ARCADE))?;
    let new = p.design.on(&old, old.length)?;
    let mut def = family.definition()?.as_ref().clone();
    shape(&new, &mut def)?;
    commit(
        ctx,
        CommitFamily {
            family: Some(family.record.to_string()),
            text: def.to_text()?,
            mapping: BTreeMap::new(),
            preview: false,
        },
    )?;
    // The middles of the columns stay where they are.
    let by = (old.size - new.size) / 2.0;
    for c in loaded::components_of(&snapshot, family.record) {
        let (s, co) = c.rotation.sin_cos();
        let across = if c.mirror { -by } else { by };
        let to = [
            c.origin[0] + co * across - s * by,
            c.origin[1] + s * across + co * by,
        ];
        for (field, v) in ["x", "y"].into_iter().zip(to) {
            ctx.txn()?
                .modify(c.id, FieldPath::new(field), Some(types::length(v)))?;
        }
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(vec![id]);
    Ok(ArcadeDone {
        component: IdParam(id),
        height: new.height(),
    })
}

/// The doors and windows of `objects` or of the selection, with all others of their types when
/// `same_type`.
fn chosen(
    ctx: &Context<'_>,
    objects: Option<Vec<IdParam>>,
    same_type: bool,
) -> Result<Vec<Arc<Object>>> {
    let snapshot = ctx.snapshot().clone();
    let given: Vec<ObjectId> = match objects {
        Some(list) => list.iter().map(|i| i.0).collect(),
        None => ctx.selection().to_vec(),
    };
    let mut out = Vec::new();
    for (key, kind) in [
        (DOOR, element_type::TypeKind::Door),
        (WINDOW, element_type::TypeKind::Window),
    ] {
        let all = spatial::objects(&snapshot, key);
        let of =
            |values: &[Option<Value>]| element_type::type_of(&snapshot, kind, values).map(|t| t.id);
        let types: Vec<ObjectId> = all
            .iter()
            .filter(|o| same_type && given.contains(&o.id))
            .filter_map(|o| of(&o.values))
            .collect();
        out.extend(
            all.iter()
                .filter(|o| {
                    given.contains(&o.id) || of(&o.values).is_some_and(|t| types.contains(&t))
                })
                .cloned(),
        );
    }
    if out.is_empty() {
        return Err(Error::new(codes::SURROUND_CHOOSE));
    }
    Ok(out)
}

fn arch(ctx: &mut Context<'_>, p: ArchParams) -> Result<SurroundDone> {
    if p.rise
        .is_some_and(|r| r != 0.0 && !(RISE_RANGE.0..=RISE_RANGE.1).contains(&r))
    {
        return Err(Error::new(PARAMS_INVALID));
    }
    let mut changed = Vec::new();
    for o in chosen(ctx, p.objects, p.same_type)? {
        let width = types::meters(&o.values, types::insert::WIDTH).unwrap_or(0.0);
        let rise = p.rise.unwrap_or(RISE_RANGE.1).min(width / 2.0);
        let value = (rise > 0.0).then(|| types::length(rise));
        if o.values.get(types::insert::RISE).cloned().flatten() == value {
            continue;
        }
        ctx.txn()?.modify(o.id, FieldPath::new("rise"), value)?;
        changed.push(IdParam(o.id));
    }
    ensure_valid(ctx)?;
    Ok(SurroundDone { changed })
}

fn surround(ctx: &mut Context<'_>, p: SurroundParams) -> Result<SurroundDone> {
    let d = Surround::default();
    let new = Surround {
        width: p.width.unwrap_or(d.width),
        depth: p.depth.unwrap_or(d.depth),
        top: match p.top {
            TopParam::Plain => Top::Plain,
            TopParam::Cornice => Top::Cornice,
            TopParam::Pediment => Top::Pediment,
        },
        sill: p.sill.unwrap_or(d.sill),
        keystone: p.keystone,
        faces: match p.faces {
            FacesParam::Outside => Faces::Outside,
            FacesParam::Inside => Faces::Inside,
            FacesParam::Both => Faces::Both,
        },
    };
    if !new.valid() {
        return Err(Error::new(PARAMS_INVALID));
    }
    let text = (!p.remove).then(|| new.to_text());
    let mut changed = Vec::new();
    for o in chosen(ctx, p.objects, p.same_type)? {
        if types::text(&o.values, types::insert::SURROUND) == text.as_deref() {
            continue;
        }
        let value = text.clone().map(Value::String);
        ctx.txn()?.modify(o.id, FieldPath::new("surround"), value)?;
        changed.push(IdParam(o.id));
    }
    ensure_valid(ctx)?;
    Ok(SurroundDone { changed })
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
        message_id: "ab-cmd-arcade-create-label",
    };
    let description = Msg {
        message_id: "ab-cmd-arcade-create-description",
    };
    registry.register(CommandSpec::new(
        ARCADE_CREATE,
        label.message_id,
        description.message_id,
        create,
    ))?;
    let label = Msg {
        message_id: "ab-cmd-arcade-change-label",
    };
    let description = Msg {
        message_id: "ab-cmd-arcade-change-description",
    };
    registry.register(CommandSpec::new(
        ARCADE_CHANGE,
        label.message_id,
        description.message_id,
        change,
    ))?;
    let label = Msg {
        message_id: "ab-cmd-insert-surround-label",
    };
    let description = Msg {
        message_id: "ab-cmd-insert-surround-description",
    };
    registry.register(CommandSpec::new(
        SURROUND,
        label.message_id,
        description.message_id,
        surround,
    ))?;
    let label = Msg {
        message_id: "ab-cmd-insert-arch-label",
    };
    let description = Msg {
        message_id: "ab-cmd-insert-arch-description",
    };
    registry.register(CommandSpec::new(
        ARCH,
        label.message_id,
        description.message_id,
        arch,
    ))
}
